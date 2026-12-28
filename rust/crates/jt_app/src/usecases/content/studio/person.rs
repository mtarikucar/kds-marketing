//! The person's side of the content studio (design 2026-11-29 "İçerik üretim stüdyosu" §7, §9.3,
//! §10.1, PR 4): the header's choices (`content.studio_set`: mode, kind, formats, the models of
//! this content), a step's text by hand (`content.step_edit`), an approval (`content.step_approve`)
//! and the workspace's default models (`content.models_default_set`). Every one is a person's in
//! person, on the panel. A hand change records the node's approval at its new output (§7.6) and,
//! on a delivered production, stands a redo of kind `edited` from that node (§7.7).
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use jt_studio::edit::{Aspect, JobKind, StudioKind, StudioMode};
use jt_studio::{SlotId, StudioModelId};
use jt_tenancy::{Permission, UserId};

use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        production_projects::{
            AREA_STEPS, AreaStep, MAX_STEP_OUTPUT_CHARS, MAX_STEP_TEXT_CHARS, NodeApproval,
            ProductionProject, RedoItem, RedoKind, RedoRequest, StepEdit,
        },
        studio_models::{ModelRow, ModelSettingsRecord, ModelStatus},
    },
    usecases::{
        Deps, ledger_entry,
        studio::{library, projects},
        wake,
    },
};

use super::{gates, models, nodes, nodes::Pipeline, refused};

fn invalid(field: &str, reason: &str) -> AppError {
    AppError::validation(
        format!("{field}: {reason}"),
        json!({"field": field, "reason": reason}),
    )
}

/// The person calling in person, else `FORBIDDEN`.
fn person(ctx: &Ctx) -> Result<UserId, AppError> {
    library::person(ctx).ok_or_else(|| AppError::forbidden("a person in person sets the studio"))
}

/// Takes back, at their platforms' schedulers, the posts of the area's current package before a
/// person's change of a delivered production goes on (as `content.area_redo` does): nothing
/// changes here while one may still go out there (`CONFLICT withdraw_unconfirmed`). A post taken
/// back there and not cancelled here (the change then changed nothing) is held again by the
/// publisher, as after any refused redo.
pub(crate) async fn withdraw_at_platforms(
    d: &Deps,
    ctx: &Ctx,
    project_id: Uuid,
) -> Result<(), AppError> {
    let slots: Vec<SlotId> = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        r.studio_projects()
            .get_project(project_id)
            .await?
            .and_then(|p| {
                p.packages
                    .last()
                    .map(|k| k.versions.iter().filter_map(|v| v.slot_id).collect())
            })
            .unwrap_or_default()
    };
    for slot in slots {
        crate::usecases::studio::publish::withdraw_for_person(
            d,
            ctx.workspace_id,
            slot,
            "content_redo",
        )
        .await?;
    }
    Ok(())
}

/// What a standing request from node `node` changes (§7.2): the steps from the node's first step
/// on are dropped but the person's (D21); the approvals of the node and of every later node are
/// cleared, with a guided completion's wait (`done`), so a node that is to be done again never
/// holds the area. Earlier steps and the edit document stay.
pub(crate) fn drop_from(p: &mut ProductionProject, pipeline: &Pipeline, node: &str) {
    let first = nodes::first_step(pipeline.kind, node);
    p.steps.retain(|s| s.step < first || s.edited.is_some());
    let from = pipeline.index(node);
    if let Some(studio) = p.studio.as_mut() {
        for (id, record) in studio.nodes.iter_mut() {
            if pipeline.index(id) >= from {
                record.approved = None;
                record.done = None;
            }
        }
    }
}

/// Stands request `item` on area `p` (§7.2, §7.7): the redo record keeps the latest note, every
/// standing request, the earliest node they reach and every post taken back (`withdrawn`, added
/// to what a standing redo took); what it changes is [`drop_from`] its node (the whole content's
/// steps and approvals for a request with none). As "Olmamış": the refused delivery is the
/// person's matter no more.
pub(crate) fn stand(
    p: &mut ProductionProject,
    pipeline: &Pipeline,
    item: RedoItem,
    withdrawn: Vec<SlotId>,
) {
    let (mut items, unknown, mut taken, previous_note) = p
        .redo
        .take()
        .map(|r| {
            let note = Some(r.note).filter(|n| !n.is_empty());
            (r.items, r.unknown, r.withdrawn, note)
        })
        .unwrap_or_default();
    for slot in withdrawn {
        if !taken.contains(&slot) {
            taken.push(slot);
        }
    }
    drop_from(p, pipeline, item.node.as_deref().unwrap_or("source"));
    // The redo's note is the person's latest own words: a hand change's request carries its
    // cause as data (`kind: edited`, its node), never a sentence in place of the person's note.
    let note = item.note.clone().or(previous_note).unwrap_or_default();
    let (by, at) = (item.by, item.at);
    items.push(item);
    p.redo = Some(RedoRequest {
        note,
        by,
        at,
        withdrawn: taken,
        node: gates::earliest(pipeline, &items),
        items,
        unknown,
    });
    p.refused = 0;
    p.refusal = None;
    p.given_back = None;
}

/// A person's hand change of a delivered production from node `node` (§7.7): a redo of kind
/// `edited` from that node, its unsent posts taken back (the caller took them back at their
/// platforms first). Nothing before delivery. Answers whether it stood one.
pub(crate) async fn redo_edited(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    p: &mut ProductionProject,
    pipeline: &Pipeline,
    node: &str,
    by: UserId,
) -> Result<bool, AppError> {
    if p.packages.is_empty() {
        return Ok(false);
    }
    let withdrawn = crate::usecases::social::schedule::withdraw_planned(r, ctx, p).await?;
    let item = RedoItem {
        id: d.ids.uuid(),
        node: Some(node.to_owned()),
        kind: RedoKind::Edited,
        note: None,
        by,
        at: ctx.now,
        answered_at: None,
    };
    stand(p, pipeline, item, withdrawn);
    Ok(true)
}

/// Whether `m` can be chosen for job kind `kind` (§9.5): live, of that kind, its key not revoked.
fn choosable(m: &ModelRow, kind: JobKind, revoked: &BTreeSet<jt_tenancy::ApiKeyId>) -> bool {
    m.status == ModelStatus::Live && m.kinds.contains(&kind) && !revoked.contains(&m.api_key_id)
}

// ---------------------------------------------------------------------------------------------
// content.studio_set
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudioSetInput {
    pub project_id: Uuid,
    /// The area's revision the person saw (the graph's `revision`).
    pub expected_revision: u64,
    #[serde(default)]
    pub mode: Option<StudioMode>,
    #[serde(default)]
    pub kind: Option<StudioKind>,
    #[serde(default)]
    pub aspects: Option<Vec<Aspect>>,
    /// By job kind, this content's model; `null` takes the workspace's default again.
    #[serde(default)]
    pub models: Option<BTreeMap<JobKind, Option<StudioModelId>>>,
}

/// `content.studio_set`'s answer: the area's new revision, and what a change of the production's
/// shape dropped (the person's standing requests at a node it no longer has, those nodes'
/// records), for the panel to say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioSetOut {
    pub revision: u64,
    pub dropped: gates::Dropped,
}

/// Applies `i`'s choices to `p` (every check of the call): `VALIDATION kind kind_fixed` against
/// the document's kind, `models model_unknown`.
fn set_on(
    p: &mut ProductionProject,
    doc: Option<&jt_studio::edit::EditDocument>,
    i: &StudioSetInput,
    declared: &[ModelRow],
    revoked: &BTreeSet<jt_tenancy::ApiKeyId>,
) -> Result<(), AppError> {
    if let Some(k) = i.kind {
        if doc.is_some_and(|doc| doc.kind != k) {
            return Err(invalid("kind", "kind_fixed"));
        }
        p.hints.kind = Some(k);
    }
    if let Some(a) = &i.aspects {
        p.hints.aspects = a.clone();
    }
    if let Some(m) = i.mode {
        p.studio.get_or_insert_with(Default::default).mode = m;
    }
    if let Some(choices) = &i.models {
        let studio = p.studio.get_or_insert_with(Default::default);
        for (kind, choice) in choices {
            match choice {
                Some(id) => {
                    if !declared
                        .iter()
                        .any(|m| m.id == *id && choosable(m, *kind, revoked))
                    {
                        return Err(invalid("models", "model_unknown"));
                    }
                    studio.models.insert(*kind, *id);
                }
                None => {
                    studio.models.remove(kind);
                }
            }
        }
    }
    Ok(())
}

/// The declared models and the revoked keys, read only for a call that chooses models.
async fn models_of(
    r: &mut dyn TenantRepos,
    i: &StudioSetInput,
) -> Result<(Vec<ModelRow>, BTreeSet<jt_tenancy::ApiKeyId>), AppError> {
    if i.models.is_none() {
        return Ok((Vec::new(), BTreeSet::new()));
    }
    Ok((r.studio_models().models().await?, models::revoked(r).await?))
}

/// The settings of the studio's header, as `AreaStudio::changed` keys them.
pub(crate) const MODE: &str = "mode";
pub(crate) const KIND: &str = "kind";
pub(crate) const ASPECTS: &str = "aspects";
pub(crate) const MODELS: &str = "models";

/// Records that the write about to save `p` changed `settings` (`AreaStudio::changed`).
pub(crate) fn settings_changed(p: &mut ProductionProject, settings: &[&str]) {
    if settings.is_empty() {
        return;
    }
    let at = p.revision.saturating_add(1);
    let studio = p.studio.get_or_insert_with(Default::default);
    for s in settings {
        studio.changed.insert((*s).to_owned(), at);
    }
}

/// `content.studio_set`'s precondition: none of the settings the call touches changed since the
/// area revision the person saw (`CONFLICT studio_changed {revision, settings}`, the area's
/// current revision and the settings that moved). A report of the agent's that changes none of
/// them (every step but a kind or formats at step 3) never refuses it.
fn settings_seen(p: &ProductionProject, i: &StudioSetInput) -> Result<(), AppError> {
    let touched = [
        (MODE, i.mode.is_some()),
        (KIND, i.kind.is_some()),
        (ASPECTS, i.aspects.is_some()),
        (MODELS, i.models.is_some()),
    ];
    let changed = p.studio.as_ref().map(|s| &s.changed);
    let moved: Vec<&str> = touched
        .iter()
        .filter(|(_, t)| *t)
        .map(|(s, _)| *s)
        .filter(|s| {
            i.expected_revision > p.revision
                || changed
                    .and_then(|c| c.get(*s))
                    .is_some_and(|at| *at > i.expected_revision)
        })
        .collect();
    if !moved.is_empty() {
        return Err(refused(
            "studio_changed",
            json!({"revision": p.revision, "settings": moved}),
        ));
    }
    Ok(())
}

/// `content.studio_set` (§10.1): the person sets how the content is carried (`mode`), what it
/// makes (`kind`, to the area's hints: the person's wins over the agent's), its formats
/// (`aspects`) and this content's models. A change of kind or formats drops what refers to a node
/// the production no longer has (said in `dropped`), wakes the agent (`content_edited`) and, on a
/// delivered production, stands a redo from `idea` (§7.7), its unsent posts taken back; switching
/// to `auto` while a guided step waited lets the work go on (`step_approved`). Every check runs
/// before any post is taken back, and only a change of shape takes them back.
pub async fn studio_set(d: &Deps, ctx: &Ctx, i: StudioSetInput) -> Result<StudioSetOut, AppError> {
    ctx.require(Permission::ContentManage)?;
    let by = person(ctx)?;
    if let Some(a) = &i.aspects {
        let distinct: BTreeSet<_> = a.iter().collect();
        if a.is_empty() || a.len() > jt_studio::edit::MAX_ASPECTS || distinct.len() != a.len() {
            return Err(invalid("aspects", "invalid"));
        }
    }
    // A first, unlocked look: every check, and whether the call reshapes a delivered production.
    let reshapes_delivered = {
        let mut r = library::open(d, ctx, Permission::ContentManage).await?;
        let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
        settings_seen(&p, &i)?;
        let loaded = super::load(r.as_mut(), &p).await?;
        let before = loaded.pipeline(&p, ctx.now);
        let (declared, revoked) = models_of(r.as_mut(), &i).await?;
        set_on(&mut p, loaded.doc(), &i, &declared, &revoked)?;
        let after = loaded.pipeline(&p, ctx.now);
        !p.packages.is_empty() && (before.kind != after.kind || before.aspects != after.aspects)
    };
    if reshapes_delivered {
        withdraw_at_platforms(d, ctx, i.project_id).await?;
    }
    let mut r = library::open(d, ctx, Permission::ContentManage).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
    settings_seen(&p, &i)?;
    let loaded = super::load(r.as_mut(), &p).await?;
    let before = loaded.pipeline(&p, ctx.now);
    let gate_before = p.studio.as_ref().and_then(|s| s.gate()).is_some();
    let mode_before = p.studio.as_ref().map(|s| s.mode).unwrap_or_default();
    let models_before = p
        .studio
        .as_ref()
        .map(|s| s.models.clone())
        .unwrap_or_default();
    let (declared, revoked) = models_of(r.as_mut(), &i).await?;
    set_on(&mut p, loaded.doc(), &i, &declared, &revoked)?;
    let after = loaded.pipeline(&p, ctx.now);
    let reshaped = before.kind != after.kind || before.aspects != after.aspects;
    let studio = p.studio.as_ref();
    let mut changed: Vec<&str> = Vec::new();
    if studio.map(|s| s.mode).unwrap_or_default() != mode_before {
        changed.push(MODE);
    }
    if before.kind != after.kind {
        changed.push(KIND);
    }
    if before.aspects != after.aspects {
        changed.push(ASPECTS);
    }
    if studio.map(|s| s.models.clone()).unwrap_or_default() != models_before {
        changed.push(MODELS);
    }
    settings_changed(&mut p, &changed);
    let mut dropped = gates::Dropped::default();
    if reshaped {
        dropped = gates::prune(&mut p, &after);
        redo_edited(d, r.as_mut(), ctx, &mut p, &after, "idea", by).await?;
    }
    let gate_after = p.studio.as_ref().and_then(|s| s.gate()).is_some();
    let p = projects::save(r.as_mut(), ctx, p, "content.studio.set").await?;
    // A change of shape is the agent's to redo; a gate lifted lets it go on.
    if p.needs_agent(ctx.now) && (reshaped || (gate_before && !gate_after)) {
        let reason = if reshaped {
            wake::WakeReason::ContentEdited
        } else {
            wake::WakeReason::StepApproved
        };
        wake::request(r.as_mut(), ctx, &[wake::CONTENT], reason).await?;
    }
    r.commit().await?;
    Ok(StudioSetOut {
        revision: p.revision,
        dropped,
    })
}

// ---------------------------------------------------------------------------------------------
// content.step_edit
// ---------------------------------------------------------------------------------------------

/// What `proposal` does with the agent's differing report of a locked step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalChoice {
    Accept,
    Dismiss,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepEditInput {
    pub project_id: Uuid,
    pub step: u8,
    /// The step's report time the person saw; absent: it was not reported (D24).
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expected_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub proposal: Option<ProposalChoice>,
    #[serde(default)]
    pub unlock: Option<bool>,
}

/// `content.step_edit`'s answer: the area's revision and the step as it now stands (`at` is the
/// next call's `expected_at`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StepEditOut {
    pub revision: u64,
    pub step: AreaStep,
    /// The change stood a redo of the delivered content from the step's node (§7.7).
    pub redo: bool,
}

fn one_line(output: &str) -> Result<String, AppError> {
    let line = output.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() || line.chars().count() > MAX_STEP_OUTPUT_CHARS {
        return Err(invalid("output", "invalid"));
    }
    Ok(line)
}

fn step_text(text: &str) -> Result<String, AppError> {
    let t = text.replace("\r\n", "\n");
    let t = t.trim();
    if t.is_empty()
        || t.chars().count() > MAX_STEP_TEXT_CHARS
        || t.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(invalid("text", "invalid"));
    }
    Ok(t.to_owned())
}

/// What a step edit does to step `current` (§7.3): the step as it then stands, whether that is a
/// hand change of its output (a set or edited value, a proposal taken), and whether there is
/// anything to write. A value equal to the stored one changes nothing and writes nothing; a
/// proposal equal to it is only closed.
fn edited_step(
    current: Option<AreaStep>,
    i: &StepEditInput,
    output: &Option<String>,
    text: &Option<String>,
    by: UserId,
    now: OffsetDateTime,
) -> Result<(AreaStep, bool, bool), AppError> {
    let none = || invalid("proposal", "none");
    let unlock = i.unlock == Some(true);
    Ok(match (current, i.proposal) {
        (Some(mut s), Some(ProposalChoice::Accept)) => {
            let proposal = s.proposal.take().ok_or_else(none)?;
            let output = proposal.output.or(s.output.clone());
            let text = proposal.text.or(s.text.clone());
            if output == s.output && text == s.text {
                (s, false, true)
            } else {
                s.output = output;
                s.text = text;
                s.edited = Some(StepEdit { by, at: now });
                s.at = now;
                (s, true, true)
            }
        }
        (Some(mut s), Some(ProposalChoice::Dismiss)) => {
            s.proposal.take().ok_or_else(none)?;
            (s, false, true)
        }
        (None, Some(_)) => return Err(none()),
        (Some(mut s), None) if unlock => {
            if s.edited.take().is_none() {
                return Err(invalid("unlock", "not_locked"));
            }
            (s, false, true)
        }
        (None, None) if unlock => return Err(invalid("unlock", "not_locked")),
        (Some(s), None)
            if output.as_ref().is_none_or(|o| s.output.as_ref() == Some(o))
                && text.as_ref().is_none_or(|t| s.text.as_ref() == Some(t)) =>
        {
            (s, false, false)
        }
        (current, None) => {
            let mut s = current.unwrap_or(AreaStep {
                step: i.step,
                note: String::new(),
                at: now,
                output: None,
                material_ids: Vec::new(),
                text: None,
                edited: None,
                proposal: None,
                unknown: Default::default(),
            });
            if output.is_some() {
                s.output = output.clone();
            }
            if text.is_some() {
                s.text = text.clone();
            }
            s.edited = Some(StepEdit { by, at: now });
            s.at = now;
            (s, true, true)
        }
    })
}

/// The step `i` names as it stands, checked against the time the person saw (`CONFLICT
/// step_changed`).
fn seen_step(p: &ProductionProject, i: &StepEditInput) -> Result<Option<AreaStep>, AppError> {
    let current = p.steps.iter().find(|s| s.step == i.step).cloned();
    let seen = current.as_ref().map(|s| projects::whole_micros(s.at));
    if seen != i.expected_at.map(projects::whole_micros) {
        return Err(refused(
            "step_changed",
            json!({"step": i.step, "at": current.as_ref().map(|s| s.at)}),
        ));
    }
    Ok(current)
}

/// `content.step_edit` (§7.3): the person sets or edits a step of the current attempt (its
/// `output`, and for steps 7, 8 and 12 its `text`), takes or leaves the agent's proposal for it,
/// or gives it back to the agent (`unlock`). The step's report time the person saw is the
/// precondition (`CONFLICT step_changed`), not the area's revision, which every agent report
/// moves (D24). A set or edited step is locked: the agent's reports keep it (D21). Every check
/// runs before any post is taken back; an edit that changes nothing writes nothing.
pub async fn step_edit(d: &Deps, ctx: &Ctx, i: StepEditInput) -> Result<StepEditOut, AppError> {
    ctx.require(Permission::ContentManage)?;
    let by = person(ctx)?;
    if !(1..=AREA_STEPS).contains(&i.step) {
        return Err(invalid("step", "invalid"));
    }
    let edits = i.output.is_some() || i.text.is_some();
    let unlock = i.unlock == Some(true);
    if usize::from(edits) + usize::from(i.proposal.is_some()) + usize::from(unlock) != 1 {
        return Err(invalid("step", "one_action"));
    }
    if i.text.is_some() && !matches!(i.step, 7 | 8 | 12) {
        return Err(invalid("text", "not_for_step"));
    }
    let output = i.output.as_deref().map(one_line).transpose()?;
    let text = i.text.as_deref().map(step_text).transpose()?;
    // A first, unlocked look: every check, and whether the edit changes a delivered production.
    let changes_delivered = {
        let mut r = library::open(d, ctx, Permission::ContentManage).await?;
        let p = projects::load(r.as_mut(), i.project_id, None, true).await?;
        let current = seen_step(&p, &i)?;
        let (_, changed, _) = edited_step(current, &i, &output, &text, by, ctx.now)?;
        changed && !p.packages.is_empty()
    };
    if changes_delivered {
        withdraw_at_platforms(d, ctx, i.project_id).await?;
    }
    let mut r = library::open(d, ctx, Permission::ContentManage).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
    let current = seen_step(&p, &i)?;
    let (step, changed, write) = edited_step(current, &i, &output, &text, by, ctx.now)?;
    if !write {
        return Ok(StepEditOut {
            revision: p.revision,
            step,
            redo: false,
        });
    }
    // In place: a person's step never drops the steps after it.
    p.steps.retain(|s| s.step != i.step);
    p.steps.push(step.clone());
    p.steps.sort_by_key(|s| s.step);
    let loaded = super::load(r.as_mut(), &p).await?;
    let after = loaded.pipeline(&p, ctx.now);
    let node = nodes::node_of_step(after.kind, i.step, &after);
    let mut redo = false;
    if changed {
        redo = redo_edited(d, r.as_mut(), ctx, &mut p, &after, &node, by).await?;
        let after = loaded.pipeline(&p, ctx.now);
        gates::person_changed(&mut p, &after, &node, by, ctx.now);
    }
    let now = loaded.pipeline(&p, ctx.now);
    gates::clear_incomplete(&mut p, &now);
    let p = projects::save(r.as_mut(), ctx, p, "content.step.edited").await?;
    if changed && p.needs_agent(ctx.now) {
        wake::request(
            r.as_mut(),
            ctx,
            &[wake::CONTENT],
            wake::WakeReason::ContentEdited,
        )
        .await?;
    }
    r.commit().await?;
    let step = p
        .steps
        .iter()
        .find(|s| s.step == i.step)
        .cloned()
        .unwrap_or(step);
    Ok(StepEditOut {
        revision: p.revision,
        step,
        redo,
    })
}

// ---------------------------------------------------------------------------------------------
// content.step_approve
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepApproveInput {
    pub project_id: Uuid,
    pub node_id: String,
    /// The node's fingerprint the person saw (`actions.approve.fingerprint`).
    pub fingerprint: String,
}

/// `content.step_approve`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepApproveOut {
    pub revision: u64,
    /// The node's waiting for the person ended: the agent goes on.
    pub released: bool,
}

/// `content.step_approve` (§7.6): the person approves a complete node at the output they saw
/// (`CONFLICT node_changed` when it moved since, `node_not_complete`). The approval pins the node
/// while its output stays (D23); in guided mode it lets the agent go on, waking it
/// (`step_approved`).
pub async fn step_approve(
    d: &Deps,
    ctx: &Ctx,
    i: StepApproveInput,
) -> Result<StepApproveOut, AppError> {
    ctx.require(Permission::ContentManage)?;
    let by = person(ctx)?;
    let mut r = library::open(d, ctx, Permission::ContentManage).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
    let loaded = super::load(r.as_mut(), &p).await?;
    let pipeline = loaded.pipeline(&p, ctx.now);
    let node = pipeline
        .node(&i.node_id)
        .ok_or_else(|| invalid("node_id", "node_unknown"))?;
    if !node.complete {
        return Err(refused("node_not_complete", json!({"node": i.node_id})));
    }
    if node.fingerprint != i.fingerprint {
        return Err(refused(
            "node_changed",
            json!({"node": i.node_id, "fingerprint": node.fingerprint}),
        ));
    }
    let gate_before = p.studio.as_ref().and_then(|s| s.gate()).is_some();
    let record = p
        .studio
        .get_or_insert_with(Default::default)
        .nodes
        .entry(i.node_id.clone())
        .or_default();
    record.approved = Some(NodeApproval {
        by,
        at: ctx.now,
        fingerprint: node.fingerprint.clone(),
    });
    // The person approves the node as it stands, which is the completion it lets go on (the
    // agent may have touched the node since it completed it).
    let completed_at = record.done.as_ref().map(|d| d.at);
    if let Some(done) = record.done.as_mut() {
        done.fingerprint = node.fingerprint.clone();
    }
    // The nodes one write completed wait as one (§7.5: a production with no document completes
    // `edit`, `voice` and `cover` with step 10): approving one approves the others that write
    // completed and that still wait, each as it stands.
    if let (Some(at), Some(studio)) = (completed_at, p.studio.as_mut()) {
        for (id, other) in studio.nodes.iter_mut() {
            let Some(n) = pipeline.node(id).filter(|n| n.awaits && *id != i.node_id) else {
                continue;
            };
            if other.done.as_ref().is_some_and(|d| d.at == at) {
                other.approved = Some(NodeApproval {
                    by,
                    at: ctx.now,
                    fingerprint: n.fingerprint.clone(),
                });
                if let Some(done) = other.done.as_mut() {
                    done.fingerprint = n.fingerprint.clone();
                }
            }
        }
    }
    let gate_after = p.studio.as_ref().and_then(|s| s.gate()).is_some();
    let released = gate_before && !gate_after;
    let p = projects::save(r.as_mut(), ctx, p, "content.step.approved").await?;
    if released && p.needs_agent(ctx.now) {
        wake::request(
            r.as_mut(),
            ctx,
            &[wake::CONTENT],
            wake::WakeReason::StepApproved,
        )
        .await?;
    }
    r.commit().await?;
    Ok(StepApproveOut {
        revision: p.revision,
        released,
    })
}

// ---------------------------------------------------------------------------------------------
// content.models_default_set
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultsSetInput {
    /// The settings' revision the person saw (`content.models_list`'s `revision`; 0 before
    /// anything set them).
    pub expected_revision: u64,
    /// By job kind, the workspace's default model; `null` takes it away (the agent chooses). A
    /// kind left out keeps its default.
    pub defaults: BTreeMap<JobKind, Option<StudioModelId>>,
}

/// `content.models_default_set` (§9.3): the owner or a manager, in person, sets the workspace's
/// default model per job kind (the choice spends the business's money in the agent's account).
/// `CONFLICT settings_changed {revision}` when the settings moved since (an agent's declaration
/// moves them too). Answers as `content.models_list`.
pub async fn models_default_set(
    d: &Deps,
    ctx: &Ctx,
    i: DefaultsSetInput,
) -> Result<models::ModelsOut, AppError> {
    ctx.require(Permission::ContentManage)?;
    library::decider(ctx).ok_or_else(|| {
        AppError::forbidden("the owner or a manager in person sets the default models")
    })?;
    let mut r = library::open(d, ctx, Permission::ContentManage).await?;
    r.studio_control().lock_control().await?;
    let stored = r.studio_models().model_settings().await?;
    let revision = stored.as_ref().map_or(0, |s| s.revision);
    if revision != i.expected_revision {
        return Err(refused("settings_changed", json!({"revision": revision})));
    }
    let declared = r.studio_models().models().await?;
    let revoked = models::revoked(r.as_mut()).await?;
    let mut settings = stored.map(|s| s.settings).unwrap_or_default();
    for (kind, choice) in &i.defaults {
        match choice {
            Some(id) => {
                if !declared
                    .iter()
                    .any(|m| m.id == *id && choosable(m, *kind, &revoked))
                {
                    return Err(invalid("defaults", "model_unknown"));
                }
                settings.defaults.insert(*kind, *id);
            }
            None => {
                settings.defaults.remove(kind);
            }
        }
    }
    r.studio_models()
        .save_model_settings(&ModelSettingsRecord {
            settings,
            revision: revision + 1,
            updated_at: ctx.now,
        })
        .await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "content.models.defaults_set",
            "studio_model_settings",
            ctx.workspace_id,
            json!({"revision": revision + 1, "kinds": i.defaults.keys().collect::<Vec<_>>()}),
        )?)
        .await?;
    r.commit().await?;
    models::models_list(d, ctx, models::ListInput {}).await
}

//! An agent's hold on a production area: taking it at its start time, reporting the step it is
//! at, giving it back; a person's "Düzenleme iste"; and the areas the system opens itself.
use super::studio;
use crate::usecases::social;
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{TenantRepos, production_projects::*},
    usecases::{
        Deps,
        content::projects,
        hash_token, ledger_entry,
        materials::{files, library},
        social::planner,
    },
};
use jt_studio::edit::{Aspect, StudioKind};
use jt_studio::{MaterialId, OlayId};
use jt_tenancy::{AgentConnectionId, Permission};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimInput {
    pub project_id: Uuid,
    pub expected_revision: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressInput {
    pub project_id: Uuid,
    pub claim_token: String,
    /// The step of the module's workflow the agent is at, 1 to 14.
    pub step: u8,
    pub note: String,
    /// What the step produced, in one line (design 2026-11-18 §4).
    #[serde(default)]
    pub output: Option<String>,
    /// The materials the step chose (steps 9 and 10: the files the content shows).
    #[serde(default)]
    pub material_ids: Vec<MaterialId>,
    /// Steps 7, 8 and 12: the step's text (the opening, the script, the caption), design
    /// 2026-11-29 §7.3.
    #[serde(default)]
    pub text: Option<String>,
    /// Step 3: the production's kind and formats (§2.4); the person's, when set, win.
    #[serde(default)]
    pub kind: Option<StudioKind>,
    #[serde(default)]
    pub aspects: Option<Vec<Aspect>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseInput {
    pub project_id: Uuid,
    pub claim_token: String,
    pub reason: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedoInput {
    pub project_id: Uuid,
    /// The revision of the current package as the person saw it; `None`: no package yet.
    #[serde(default)]
    pub package_revision: Option<u32>,
    pub note: String,
    /// The studio node the request is typed on (design 2026-11-29 §7.2); absent: the whole
    /// content, as "Düzenleme iste".
    #[serde(default)]
    pub node: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AreaOut {
    pub project: ProductionProject,
    /// What a delivery sent to be checked only still needs; nothing was stored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<DeliveryCheck>,
}

#[derive(Debug, Serialize)]
pub struct DeliveryCheck {
    /// Sent again as it is, without `check_only`, it is accepted.
    pub ready: bool,
    pub problems: Vec<AppError>,
}

/// `content.area_progress`'s answer (design 2026-11-29 §10.2): the area, and what the studio
/// says of the report.
#[derive(Debug, Serialize)]
pub struct ProgressOut {
    pub project: ProductionProject,
    /// What the person set that the report named otherwise, kept as theirs: the step's number
    /// (a locked step: the report is kept as its proposal), `kind`, `aspects`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<Value>,
    /// The person's standing requests after it (§7.2).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<studio::RequestOut>,
    /// Guided mode: the report completed a node and ended the claim (§7.5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released: Option<studio::Released>,
}

/// `content.area_claim`'s answer. The token is shown here once; the area keeps only its hash.
#[derive(Debug, Serialize)]
pub struct ClaimOut {
    pub project: ProductionProject,
    pub claim_token: String,
    /// The production as the studio holds it (`content.studio_get` without the runs).
    pub studio: studio::StudioOut,
    /// What feeds the production (the module graph): the trends recorded in the last
    /// [`TREND_WINDOW_DAYS`] days, newest first, and the records waiting for the content module
    /// from the workspace's own modules (trends, ideas, events, materials). Use what fits; mark a
    /// record with `jeeta_flow_ack` once used or skipped.
    pub inputs: ClaimInputs,
}

/// How far back a claim's trends reach.
pub const TREND_WINDOW_DAYS: i64 = 14;
/// At most this many trends and this many waiting records go with a claim.
pub const CLAIM_INPUTS: usize = 10;

#[derive(Debug, Serialize)]
pub struct ClaimInputs {
    pub trends: Vec<jt_studio::TrendSignal>,
    pub records: Vec<crate::usecases::flow::RecordOut>,
}

/// The inputs of a content claim (see [`ClaimOut::inputs`]).
pub(crate) async fn claim_inputs(
    r: &mut dyn crate::ports::TenantRepos,
    now: time::OffsetDateTime,
) -> Result<ClaimInputs, AppError> {
    let since = now - time::Duration::days(TREND_WINDOW_DAYS);
    let mut trends: Vec<_> = r
        .studio()
        .list_trends()
        .await?
        .into_iter()
        .filter(|t| t.observed_at >= since)
        .collect();
    trends.sort_by_key(|t| std::cmp::Reverse(t.observed_at));
    trends.truncate(CLAIM_INPUTS);
    let records = crate::usecases::flow::waiting_for(
        r,
        crate::usecases::modules::CONTENT,
        CLAIM_INPUTS as u32,
    )
    .await?;
    Ok(ClaimInputs { trends, records })
}

/// The agent connection calling: an area is worked by an agent, never by a person.
pub(crate) fn agent(ctx: &Ctx) -> Result<AgentConnectionId, AppError> {
    ctx.agent_connection_id
        .ok_or_else(|| AppError::forbidden("only an agent can work an area"))
}

/// The area's live claim when `token` is its bearer's and the caller is its agent: not archived,
/// not held, the lease not run out.
pub(crate) fn claim<'a>(
    p: &'a ProductionProject,
    ctx: &Ctx,
    token: &str,
) -> Result<&'a AreaClaim, AppError> {
    let agent = agent(ctx)?;
    p.claim
        .as_ref()
        .filter(|c| {
            !p.archived
                && !p.held()
                && c.agent == agent
                && c.lease_until > ctx.now
                && c.token_hash == hash_token(token)
        })
        .ok_or_else(|| AppError::conflict("area claim is no longer live"))
}

/// `content.area_claim`: an agent takes an area whose start time has come and that nobody is
/// working. One live claim per area: of two agents asking at once, one is refused.
pub async fn area_claim(d: &Deps, ctx: &Ctx, i: ClaimInput) -> Result<ClaimOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    let agent = agent(ctx)?;
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, Some(i.expected_revision), true).await?;
    if !p.needs_agent(ctx.now) {
        return Err(AppError::conflict("area is not ready to claim"));
    }
    let claim_token = d.tokens.token(32);
    p.claim = Some(AreaClaim {
        agent,
        token_hash: hash_token(&claim_token),
        at: ctx.now,
        lease_until: ctx.now + AREA_LEASE,
        redo_seen: p.redo.clone(),
    });
    p.progress = None;
    let project = projects::save(r.as_mut(), ctx, p, "content.area.claimed").await?;
    let loaded = studio::load_light(r.as_mut(), &project).await?;
    let studio = studio::state(r.as_mut(), ctx, &project, &loaded, false).await?;
    let inputs = claim_inputs(r.as_mut(), ctx.now).await?;
    r.commit().await?;
    Ok(ClaimOut {
        project,
        claim_token,
        studio,
        inputs,
    })
}

/// A step's text (§7.3): 1 to [`MAX_STEP_TEXT_CHARS`] characters, line ends kept, no other
/// control character.
fn step_text(text: &str) -> Result<String, AppError> {
    let t = text.replace("\r\n", "\n");
    let t = t.trim();
    if t.is_empty()
        || t.chars().count() > MAX_STEP_TEXT_CHARS
        || t.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(AppError::validation(
            "text is 1 to 5000 characters",
            json!({"field":"text"}),
        ));
    }
    Ok(t.to_owned())
}

/// The kind and formats a step-3 report says (§2.4), checked before anything is read.
fn shaped_studio(i: &ProgressInput) -> Result<(), AppError> {
    let not_for_step = |field: &str| {
        AppError::validation(
            format!("{field} is not for step {}", i.step),
            json!({"field": field, "reason": "not_for_step"}),
        )
    };
    if i.text.is_some() && !matches!(i.step, 7 | 8 | 12) {
        return Err(not_for_step("text"));
    }
    if i.step != 3 {
        if i.kind.is_some() {
            return Err(not_for_step("kind"));
        }
        if i.aspects.is_some() {
            return Err(not_for_step("aspects"));
        }
    }
    if let Some(a) = &i.aspects {
        let distinct: std::collections::BTreeSet<_> = a.iter().collect();
        if a.is_empty() || a.len() > jt_studio::edit::MAX_ASPECTS || distinct.len() != a.len() {
            return Err(AppError::validation(
                "aspects are 1 to 4 distinct formats",
                json!({"field":"aspects"}),
            ));
        }
    }
    Ok(())
}

/// A step's one-line result: whitespace collapsed to single spaces, 1 to
/// [`MAX_STEP_OUTPUT_CHARS`] characters, no control characters.
fn step_output(output: &str) -> Result<String, AppError> {
    let line = output.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty()
        || line.chars().count() > MAX_STEP_OUTPUT_CHARS
        || line.chars().any(char::is_control)
    {
        return Err(AppError::validation(
            "output is one line of 1 to 240 characters",
            json!({"field":"output"}),
        ));
    }
    Ok(line)
}

/// `content.area_progress`: the claim's agent says which step it is at, and optionally what the
/// step produced; the lease starts again. The report is the area's history for that step (design
/// 2026-11-18 §4): it replaces an earlier report of the same step and drops the later steps'.
///
/// The studio (design 2026-11-29 §7): a step the person set or edited is locked, so the report
/// keeps their output and text and is kept as its proposal, and a later locked step is never
/// dropped; step 3 takes the production's kind and formats unless the person chose them; the
/// person's state refuses the report by name (§10.3); a report in a request's node answers it;
/// in guided mode the report that completes a node ends the claim (`released`).
pub async fn area_progress(d: &Deps, ctx: &Ctx, i: ProgressInput) -> Result<ProgressOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    let by = agent(ctx)?;
    shaped_studio(&i)?;
    let text = i.text.as_deref().map(step_text).transpose()?;
    let note = projects::text(&i.note, "note", MAX_GOAL_CHARS, true)?;
    if !(1..=AREA_STEPS).contains(&i.step) {
        return Err(AppError::validation(
            "step must be 1 to 14",
            json!({"field":"step"}),
        ));
    }
    let output = i.output.as_deref().map(step_output).transpose()?;
    if i.material_ids.len() > MAX_STEP_MATERIALS
        || i.material_ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != i.material_ids.len()
    {
        return Err(AppError::validation(
            "a step names at most 20 distinct materials",
            json!({"field":"material_ids"}),
        ));
    }
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
    claim(&p, ctx, &i.claim_token)?;
    // A step names live, filed materials of the workspace.
    for id in &i.material_ids {
        projects::material(r.as_mut(), *id).await?;
    }
    if let Some(c) = &mut p.claim {
        c.lease_until = ctx.now + AREA_LEASE;
    }
    let loaded = studio::load_light(r.as_mut(), &p).await?;
    let shape = loaded.pipeline(&p, ctx.now);
    let mut locked: Vec<Value> = Vec::new();
    // Step 3: the agent's kind and formats, unless the person chose them (or the document's kind
    // is fixed).
    if let Some(k) = i.kind {
        let fixed = p.hints.kind.or(loaded.doc().map(|d| d.kind));
        if fixed.is_some_and(|f| f != k) {
            locked.push(json!("kind"));
        } else {
            p.studio.get_or_insert_with(Default::default).kind = Some(k);
        }
    }
    // The formats: the person's win, then a plan's (its renders are keyed by them: change them
    // with a plan); a step 3 naming others is kept aside and said.
    if let Some(a) = i.aspects {
        let fixed = (!p.hints.aspects.is_empty())
            .then(|| p.hints.aspects.clone())
            .or_else(|| studio::nodes::aspects_by_plan(loaded.doc()).map(<[_]>::to_vec));
        match fixed {
            Some(f) if f != a => locked.push(json!("aspects")),
            Some(_) => {}
            None => p.studio.get_or_insert_with(Default::default).aspects = a,
        }
    }
    let before = loaded.pipeline(&p, ctx.now);
    let nodes = studio::nodes::nodes_of_step(before.kind, i.step, &before);
    let node = studio::nodes::node_of_step(before.kind, i.step, &before);
    studio::gates::check(&p, &before, &node)?;
    let step = match p
        .steps
        .iter()
        .find(|s| s.step == i.step && s.edited.is_some())
        .cloned()
    {
        // A step the person set is theirs (D21): the report is kept as its proposal.
        Some(mine) => {
            locked.push(json!(i.step));
            let differs = output != mine.output || (text.is_some() && text != mine.text);
            AreaStep {
                note,
                material_ids: i.material_ids,
                proposal: differs.then_some(StepProposal {
                    output,
                    text,
                    by,
                    at: ctx.now,
                }),
                ..mine
            }
        }
        None => AreaStep {
            step: i.step,
            note,
            at: ctx.now,
            output,
            material_ids: i.material_ids,
            text,
            edited: None,
            proposal: None,
            unknown: Default::default(),
        },
    };
    p.record_step(step);
    let after = loaded.pipeline(&p, ctx.now);
    studio::gates::answer(&mut p, &after, &nodes, ctx.now);
    // A report of an earlier step that drops a waiting node's completion lets it go (§7.5).
    studio::gates::clear_incomplete(&mut p, &after);
    // The nodes the report completes (§7.5): its node at its completing step, and any node it
    // leaves complete that was not (a production with no edit document completes its document
    // nodes at step 10 and its format branches at step 14).
    let mut done: Vec<String> = after
        .nodes
        .iter()
        .filter(|n| n.complete && before.node(&n.id).is_some_and(|b| !b.complete))
        .map(|n| n.id.clone())
        .collect();
    if studio::nodes::completes(after.kind, i.step, &node) && !done.contains(&node) {
        done.push(node.clone());
    }
    let released = studio::gates::completed(&mut p, &after, &done, ctx.now);
    // A kind or formats the report changed keep no record at a node it removed; the person's
    // requests stay (they hold again if the node comes back).
    if shape.kind != after.kind || shape.aspects != after.aspects {
        studio::gates::settle(&mut p, &after);
    }
    let mut changed = Vec::new();
    if shape.kind != after.kind {
        changed.push(studio::person::KIND);
    }
    if shape.aspects != after.aspects {
        changed.push(studio::person::ASPECTS);
    }
    studio::person::settings_changed(&mut p, &changed);
    let project = projects::save(r.as_mut(), ctx, p, "content.area.progress").await?;
    r.commit().await?;
    Ok(ProgressOut {
        requests: studio::requests(&project),
        project,
        locked,
        released,
    })
}

/// `content.area_release`: the claim's agent gives the area back, because it stops or because it
/// waits for a capture it asked for. The area keeps the step it reached, with the reason as its
/// note, and is queued (or waiting for material) again; given back [`MAX_GIVE_BACKS`] times without
/// getting any further, it is held for a person.
pub async fn area_release(d: &Deps, ctx: &Ctx, i: ReleaseInput) -> Result<AreaOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    agent(ctx)?;
    let reason = projects::text(&i.reason, "reason", MAX_GOAL_CHARS, true)?;
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
    claim(&p, ctx, &i.claim_token)?;
    p.claim = None;
    p.progress = Some(AreaProgress {
        step: p.progress.as_ref().map_or(1, |g| g.step),
        note: reason,
        at: ctx.now,
    });
    p.count_give_back();
    let project = projects::save(r.as_mut(), ctx, p, "content.area.released").await?;
    r.commit().await?;
    Ok(AreaOut {
        project,
        check: None,
    })
}

/// `content.area_redo`: a person asks for a revision ("Düzenleme iste") with what should change
/// (design B7). Panel-only, and a person's in person: an agent's key does not carry it. The note
/// stands until a delivery answers it; an agent working the area keeps its claim; a held area is
/// released to the agent again. The note is about the package the person saw, so it is refused
/// (`CONFLICT`) once a newer one was delivered; an agent's progress reports in between do not
/// stand in its way. The package's planned posts that have not gone out are cancelled, and the
/// redo names them (`withdrawn`); a published one stays.
pub async fn area_redo(
    d: &Deps,
    ctx: &Ctx,
    i: RedoInput,
) -> Result<projects::ProjectDetail, AppError> {
    ctx.require(Permission::ContentManage)?;
    let by = library::person(ctx).ok_or_else(|| AppError::forbidden("redo requires a human"))?;
    let note = projects::text(&i.note, "note", MAX_GOAL_CHARS, true)?;
    // A version waiting at its platform's scheduler is taken back there first (design §7.3): if
    // the platform does not confirm, nothing changes and the person is told, here and now.
    {
        let mut r = library::open(d, ctx, Permission::ContentManage).await?;
        let p = projects::load(r.as_mut(), i.project_id, None, true).await?;
        if p.packages.last().map(|k| k.revision) != i.package_revision {
            return Err(AppError::conflict("the area's package changed"));
        }
        let slots: Vec<_> = p
            .packages
            .last()
            .map(|k| k.versions.iter().filter_map(|v| v.slot_id).collect())
            .unwrap_or_default();
        drop(r);
        for slot in slots {
            social::publish::withdraw_for_person(d, ctx.workspace_id, slot, "content_redo").await?;
        }
    }
    let mut r = library::open(d, ctx, Permission::ContentManage).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
    if p.packages.last().map(|k| k.revision) != i.package_revision {
        return Err(AppError::conflict("the area's package changed"));
    }
    // The node it is typed on is one of the production's (design 2026-11-29 §2.5); a publish
    // node's request is the whole content's (its panel is the post panel).
    let loaded = studio::load(r.as_mut(), &p).await?;
    let pipeline = loaded.pipeline(&p, ctx.now);
    if let Some(n) = &i.node
        && pipeline.node(n).is_none()
    {
        return Err(AppError::validation(
            "the production has no such node",
            json!({"field": "node", "reason": "node_unknown"}),
        ));
    }
    let held = p.state(ctx.now) == AreaState::Held;
    // What has not gone out yet does not go out as it is: its planned posts are taken back.
    let withdrawn =
        crate::usecases::social::schedule::withdraw_planned(r.as_mut(), ctx, &mut p).await?;
    // The request joins the standing ones (§7.2): a note written again keeps what the standing
    // redo took back and the fields a later release added; the steps from its node on are
    // dropped but the person's (the abandoned package keeps the steps that made it, design
    // 2026-11-18 §4), with the approvals of that node and every later one.
    studio::person::stand(
        &mut p,
        &pipeline,
        RedoItem {
            id: d.ids.uuid(),
            node: i.node.clone(),
            kind: RedoKind::Note,
            note: Some(note),
            by,
            at: ctx.now,
            answered_at: None,
        },
        withdrawn,
    );
    // A held area's claim is dead (its agent was told so): the area is free for the next
    // check-in, with the note. Otherwise an agent at work keeps its claim.
    // (`stand` read the state before it cleared the refusals.)
    if held {
        p.claim = None;
    }
    let p = projects::save(r.as_mut(), ctx, p, "content.area.redo").await?;
    // The agent is woken for the note, unless one still holds its claim and is on it already.
    if p.needs_agent(ctx.now) {
        crate::usecases::wake::request(
            r.as_mut(),
            ctx,
            &[crate::usecases::wake::CONTENT],
            crate::usecases::wake::WakeReason::ContentRevision,
        )
        .await?;
    }
    let out = projects::detail(r.as_mut(), p).await?;
    r.commit().await?;
    Ok(out)
}

/// The content a planned post was made of, as `studio.slot_get` shows it to a reader of the
/// production line (`content.work` or `content.manage`): what the social page needs to ask for a
/// revision from the post and to say what that does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotContent {
    pub project_id: Uuid,
    /// The area's title (its goal's opening).
    pub title: String,
    /// The revision of its current package, which `content.area_redo` names; `None`: none.
    pub package_revision: Option<u32>,
    /// The post is of the current package of an area not archived: a redo takes it back.
    pub current: bool,
    /// The redo standing, if a person asked for one.
    pub redo: Option<RedoRequest>,
    /// Every planned post of the current package, in its versions' order, this one among them.
    pub posts: Vec<ContentPost>,
    /// A person's cancel of this post leaves nothing of the content to go out (every other
    /// version of its package was cancelled, nothing went out): the content is archived with it.
    #[serde(default)]
    pub cancel_archives: bool,
}

/// One planned post of an area's current package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentPost {
    pub slot_id: jt_studio::SlotId,
    pub format: jt_studio::PostFormat,
    pub capability_id: jt_capability::CapabilityId,
    /// The account's name as the workspace calls it.
    pub account_name: Option<String>,
    #[serde(with = "jt_studio::time_compat")]
    pub scheduled_at: OffsetDateTime,
    pub state: jt_studio::SlotState,
    /// It went out; a redo leaves it as it is.
    pub published: bool,
    /// A redo now takes it back: still planned or ready, and no send under way.
    pub withdrawn_by_redo: bool,
}

/// [`SlotContent`] of the planned post `slot`; `None` when it was not made of a content version
/// (proposed directly by an agent, a weekly quota's) or its area is gone. The caller checks that
/// the session reads the production line.
pub(crate) async fn slot_content(
    r: &mut dyn TenantRepos,
    slot: jt_studio::SlotId,
) -> Result<Option<SlotContent>, AppError> {
    let Some(id) = crate::usecases::social::schedule::area_of(r, slot).await? else {
        return Ok(None);
    };
    let Some(p) = r.studio_projects().get_project(id).await? else {
        return Ok(None);
    };
    let package = p.packages.last();
    let mut posts = Vec::new();
    for v in package.map(|k| k.versions.as_slice()).unwrap_or_default() {
        let Some(slot_id) = v.slot_id else {
            continue;
        };
        let Some(s) = r.studio().get_slot(slot_id).await? else {
            continue;
        };
        // A post waiting at its platform's scheduler is taken back there first (`area_redo`):
        // its held attempt does not keep it on the calendar, unless the platform refuses.
        let attempts: Vec<_> = r
            .studio()
            .slot_evidence(slot_id)
            .await?
            .0
            .into_iter()
            .filter(|a| !a.is_held())
            .collect();
        let published = !r.studio().publications_of(&[slot_id]).await?.is_empty();
        let account_name = r
            .capabilities()
            .find(s.capability_id)
            .await?
            .map(|c| c.name);
        posts.push(ContentPost {
            slot_id,
            format: v.format,
            capability_id: s.capability_id,
            account_name,
            scheduled_at: s.scheduled_at,
            state: s.state,
            published,
            withdrawn_by_redo: crate::usecases::social::schedule::withdrawable(&s, &attempts),
        });
    }
    let cancel_archives = crate::usecases::social::schedule::cancel_archives(r, &p, slot).await?;
    Ok(Some(SlotContent {
        project_id: p.id,
        title: p.title.clone(),
        package_revision: package.map(|k| k.revision),
        current: !p.archived && posts.iter().any(|x| x.slot_id == slot),
        redo: p.redo.clone(),
        posts,
        cancel_archives,
    }))
}

/// Opens an area for the system (design §6.3) inside the caller's transaction, once per `key`:
/// its id is the workspace's stable id of the key, and a second call answers the area as it is.
/// `olay_id` is the olay its content is about: the olay trigger's olay, the calendar's (design
/// 2026-11-18 §2). Answers the area and whether this call opened it.
#[allow(clippy::too_many_arguments)]
pub async fn open_by_system(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    trigger: AreaTrigger,
    key: &str,
    goal: &str,
    sources: &[jt_studio::MaterialId],
    start_at: OffsetDateTime,
    hints: AreaHints,
    olay_id: Option<OlayId>,
    idea_id: Option<jt_studio::IdeaId>,
) -> Result<(ProductionProject, bool), AppError> {
    let goal = projects::text(goal, "brief", MAX_GOAL_CHARS, true)?;
    files::key(key)?;
    r.studio_control().lock_control().await?;
    let id = planner::stable_id(ctx.workspace_id, key);
    if let Some(p) = r.studio_projects().get_project(id).await? {
        return Ok((p.present(ctx.now), false));
    }
    if sources.len() > 100 || start_at > ctx.now + time::Duration::days(365) {
        return Err(AppError::validation(
            "invalid area",
            json!({"field":"sources"}),
        ));
    }
    let mut selected: Vec<ProjectSource> = Vec::new();
    for id in sources {
        if selected.iter().any(|s| s.material_id == *id) {
            continue;
        }
        let m = projects::material(r, *id).await?;
        selected.push(ProjectSource {
            material_id: *id,
            revision: m.revision,
        });
    }
    let p = ProductionProject {
        id,
        workspace_id: ctx.workspace_id,
        title: projects::goal_title(&goal),
        brief: goal,
        revision: 1,
        archived: false,
        sources: selected,
        requests: vec![],
        outputs: vec![],
        production_ids: vec![],
        invalidated_production_ids: vec![],
        pending_files: vec![],
        olay_id,
        steps: vec![],
        created_at: ctx.now,
        updated_at: ctx.now,
        start_at: Some(projects::whole_micros(start_at)),
        opened_by: OpenedBy::System {
            trigger,
            key: key.into(),
        },
        requested_by: None,
        hints,
        claim: None,
        progress: None,
        packages: vec![],
        redo: None,
        refused: 0,
        refusal: None,
        given_back: None,
        state: None,
        studio: None,
        unknown: Default::default(),
    };
    r.studio_projects().save_project(p.clone(), None).await?;
    // Every production starts from an idea: the planner's own is written from its goal.
    crate::usecases::ideas::for_new_area(
        r,
        ctx,
        &p,
        idea_id,
        jt_studio::IdeaId(planner::stable_id(ctx.workspace_id, &format!("idea:{key}"))),
    )
    .await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "content.area.opened",
            "production_project",
            id,
            json!({"trigger":trigger,"olay_id":olay_id}),
        )?)
        .await?;
    Ok((p.present(ctx.now), true))
}

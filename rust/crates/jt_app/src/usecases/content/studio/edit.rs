//! Writing a production's edit document (design 2026-11-29 "İçerik üretim stüdyosu" §4, §10.2):
//! `content.edit_plan`, the agent's whole base, and `content.edit_command`, single fields by
//! either actor (the actor decides the layer, D7). Each accepted call stores the document at its
//! next revision, one log row and one ledger entry, in one transaction (§4.9).
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use jt_studio::edit::{
    Aspect, Command, ConflictCause, CoverRef, Cue, EditActor, EditBase, EditDocument, EditRefusal,
    Item, LockedHit, Medium, Music, NodeKey, Overlay, SourceFacts, StudioKind, Voice,
};
use jt_studio::{EditId, MaterialId, StudioRunId};
use jt_tenancy::Permission;

use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{
        production_projects::{AREA_LEASE, ProductionProject},
        studio_edits::EditRecord,
    },
    usecases::{
        Deps,
        content::{areas, projects},
        hash_token,
        materials::{files, library},
    },
};

use super::{EditView, actor_of, from_edit, gates, nodes, refused, store};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanInput {
    pub project_id: Uuid,
    pub claim_token: String,
    pub request_key: String,
    /// The base number the plan replaces (`edit.base_number`); 0 for the first.
    pub expected_base: u32,
    pub kind: StudioKind,
    pub aspects: Vec<Aspect>,
    pub items: Vec<Item>,
    #[serde(default)]
    pub captions: Vec<Cue>,
    #[serde(default)]
    pub overlays: Vec<Overlay>,
    #[serde(default)]
    pub voice: Option<Voice>,
    #[serde(default)]
    pub music: Option<Music>,
    #[serde(default)]
    pub cover: Option<CoverRef>,
    /// The run whose work the plan is.
    #[serde(default)]
    pub run_id: Option<StudioRunId>,
}

/// A conflict a write caused: the override and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CausedConflict {
    #[serde(rename = "override")]
    pub override_id: String,
    pub cause: ConflictCause,
}

/// `content.edit_plan`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanOut {
    pub edit: EditView,
    /// The person's changes the plan turned into conflicts (§4.4).
    pub conflicts: Vec<CausedConflict>,
    /// The plan's values for fields the person locked, beside theirs.
    pub locked_hits: Vec<LockedHit>,
    /// The formats whose render the plan made stale.
    pub stale_aspects: Vec<Aspect>,
    /// What the person chose that the plan named otherwise and that was kept (`aspects`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<gates::Released>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandInput {
    pub edit_id: EditId,
    /// The document revision the caller read.
    pub expected_revision: u64,
    /// An agent's live claim on the production; a person sends none.
    #[serde(default)]
    pub claim_token: Option<String>,
    #[serde(default)]
    pub request_key: Option<String>,
    pub commands: Vec<Command>,
}

/// `content.edit_command`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandOut {
    pub edit: EditView,
    /// How many commands the call applied (all of them: a call is applied whole or not at all).
    pub applied: usize,
    pub stale_aspects: Vec<Aspect>,
}

/// The formats whose render is due among render keys `keys` (`9x16`, `9x16:p1`): a cover image
/// (`cover:9x16`) is not a format's render, and a stale one never makes its cut due.
pub(crate) fn aspects_of(keys: &[String]) -> Vec<Aspect> {
    let set: BTreeSet<Aspect> = keys
        .iter()
        .filter(|k| !k.starts_with("cover:"))
        .filter_map(|k| Aspect::parse(k.split(':').next().unwrap_or(k)))
        .collect();
    set.into_iter().collect()
}

/// The heads of the area's videos a plan names (its clips, candidates and a still cover) that the
/// production's document has read none of yet (§5.4), read with no transaction open and no lock
/// held (a head is a few reads of the file store each), as `render_add` reads its file's: `files`
/// are what the first, unlocked check of the call found. A head the store cannot read now stays
/// unknown (the clip is not checked against it).
async fn plan_heads(
    d: &Deps,
    files: Vec<(MaterialId, crate::ports::files::StoredFile)>,
) -> BTreeMap<MaterialId, SourceFacts> {
    let mut facts = BTreeMap::new();
    for (id, file) in files {
        if let Ok(head) = library::head_of(d, &file).await {
            facts.insert(
                id,
                SourceFacts {
                    duration_ms: head.duration_ms,
                    width: head.width,
                    height: head.height,
                },
            );
        }
    }
    facts
}

/// A plan's replay (§10.3): the receipt with the view read again.
async fn plan_replay(
    r: &mut dyn crate::ports::TenantRepos,
    i: &PlanInput,
    receipt: serde_json::Value,
) -> Result<PlanOut, AppError> {
    let p = projects::load(r, i.project_id, None, false).await?;
    let loaded = super::load(r, &p).await?;
    let record = loaded
        .record
        .as_ref()
        .ok_or_else(|| AppError::not_found("edit document"))?;
    // The receipt is the answer without its view (fields left out when empty stay out).
    let mut answer = receipt;
    answer["edit"] = json!(EditView::of(record, &loaded.media));
    files::decode(answer)
}

/// The production's kind a plan must have: the person's or the document's are fixed; the
/// agent's own (step 3) follows its plan.
fn plan_kind(
    p: &ProductionProject,
    doc: Option<&EditDocument>,
    kind: StudioKind,
) -> Result<(), AppError> {
    let fixed = p.hints.kind.or(doc.map(|d| d.kind));
    match fixed {
        Some(k) if k != kind => Err(AppError::validation(
            "the production's kind is not the plan's",
            json!({"field": "kind", "reason": "kind_fixed", "kind": k}),
        )),
        _ => Ok(()),
    }
}

/// The document node ids a write changed.
fn changed_nodes(nodes: &[NodeKey]) -> Vec<String> {
    nodes.iter().map(|n| n.key().to_owned()).collect()
}

/// `content.edit_plan`: the claim's agent writes its edit as a new base (§4.4). The person's
/// changes are re-applied over it, never refused (D9): one whose clip or line the plan no longer
/// has turns a conflict, the plan's values for locked fields come back as `locked_hits`, and the
/// person's formats win over the plan's. The first plan creates the document. Replayed by
/// `request_key`.
pub async fn edit_plan(d: &Deps, ctx: &Ctx, i: PlanInput) -> Result<PlanOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    let agent = areas::agent(ctx)?;
    files::key(&i.request_key)?;
    let payload = json!(hash_token(&files::encode(&i)?.to_string()));
    let action = format!("content.edit_plan:{agent}");
    // A first, unlocked look: a replay is answered, a call without the claim refused, before any
    // file is read; then the area's videos the plan names whose heads the document lacks.
    let files = {
        let mut r = library::open(d, ctx, Permission::ContentWork).await?;
        if let Some(receipt) = r
            .studio()
            .request_replay(&action, &i.request_key, &payload)
            .await?
        {
            return plan_replay(r.as_mut(), &i, receipt).await;
        }
        let p = projects::load(r.as_mut(), i.project_id, None, false).await?;
        if p.archived {
            return Err(refused("area_archived", json!({})));
        }
        areas::claim(&p, ctx, &i.claim_token)?;
        let loaded = super::load(r.as_mut(), &p).await?;
        let mut named: BTreeSet<MaterialId> = BTreeSet::new();
        for item in &i.items {
            named.extend(item.material_id);
            named.extend(item.candidates.iter().map(|c| c.material_id));
        }
        if let Some(CoverRef::Still { material_id }) = &i.cover {
            named.insert(*material_id);
        }
        let mut files = Vec::new();
        for id in named {
            if loaded.media.medium(id) != Some(Medium::Video)
                || loaded.doc().is_some_and(|d| d.sources.contains_key(&id))
            {
                continue;
            }
            if let Some(m) = r.studio_materials().get_material(id).await?
                && let Some(file) = r.studio().get_file(m.file_id).await?
            {
                files.push((id, file));
            }
        }
        files
    };
    let heads = plan_heads(d, files).await;
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    r.studio_control().lock_control().await?;
    // A call with the same key that ran meanwhile is answered as it was.
    if let Some(receipt) = r
        .studio()
        .request_replay(&action, &i.request_key, &payload)
        .await?
    {
        return plan_replay(r.as_mut(), &i, receipt).await;
    }
    let mut p = projects::load(r.as_mut(), i.project_id, None, false).await?;
    if p.archived {
        return Err(refused("area_archived", json!({})));
    }
    areas::claim(&p, ctx, &i.claim_token)?;
    let mut loaded = super::load(r.as_mut(), &p).await?;
    plan_kind(&p, loaded.doc(), i.kind)?;
    // The production keeps the studio's record from its first studio write on.
    let studio = p.studio.get_or_insert_with(Default::default);
    if p.hints.kind.is_none() {
        studio.kind = Some(i.kind);
    }
    let before = loaded.pipeline(&p, ctx.now);
    let (record, expected) = match loaded.record.take() {
        Some(r) => {
            let rev = r.document.revision;
            (r, Some(rev))
        }
        None => (
            EditRecord {
                id: EditId(d.ids.uuid()),
                project_id: p.id,
                document: EditDocument::new(i.kind),
                created_at: ctx.now,
                updated_at: ctx.now,
            },
            None,
        ),
    };
    // The person's formats win (§2.4): the plan's others are kept aside and said.
    let mut locked = Vec::new();
    let aspects = if nodes::aspects_by_person(&p) {
        if p.hints.aspects != i.aspects {
            locked.push("aspects".to_owned());
        }
        p.hints.aspects.clone()
    } else {
        i.aspects.clone()
    };
    let base = EditBase {
        number: 0,
        by: agent,
        at: ctx.now,
        run_id: i.run_id,
        aspects,
        items: i.items,
        captions: i.captions,
        overlays: i.overlays,
        voice: i.voice,
        music: i.music,
        cover: i.cover,
    };
    let mut doc = record.document.clone();
    // What the heads said of the area's videos, once each (§5.4): a clip is checked against them.
    for (id, facts) in heads {
        if loaded.media.medium(id) == Some(Medium::Video) && !doc.sources.contains_key(&id) {
            doc.sources.insert(id, facts);
        }
    }
    let written = doc
        .plan(base, i.expected_base, &loaded.media)
        .map_err(from_edit)?;
    let changed = changed_nodes(&written.nodes);
    gates::check_all(&p, &before, changed.iter().map(String::as_str))?;
    let stale_aspects = aspects_of(&doc.stale_renders(&written.fingerprints));
    let record = EditRecord {
        document: doc,
        updated_at: ctx.now,
        ..record
    };
    store(r.as_mut(), ctx, &record, expected, &written).await?;
    // The area: the lease starts again; the plan answers the requests at the nodes it changed.
    if let Some(c) = &mut p.claim {
        c.lease_until = ctx.now + AREA_LEASE;
    }
    gates::answer(&mut p, &before, &changed, ctx.now);
    // Formats or a kind the plan changed keep no record at a node it removed; the person's
    // requests stay (they hold again if the node comes back).
    loaded.record = Some(record.clone());
    let after = loaded.pipeline(&p, ctx.now);
    if before.kind != after.kind || before.aspects != after.aspects {
        gates::settle(&mut p, &after);
    }
    let mut changed = Vec::new();
    if before.kind != after.kind {
        changed.push(super::person::KIND);
    }
    if before.aspects != after.aspects {
        changed.push(super::person::ASPECTS);
    }
    super::person::settings_changed(&mut p, &changed);
    projects::save(r.as_mut(), ctx, p, "content.area.edit").await?;
    let out = PlanOut {
        edit: EditView::of(&record, &loaded.media),
        conflicts: written
            .conflicts
            .iter()
            .map(|(id, cause)| CausedConflict {
                override_id: id.clone(),
                cause: *cause,
            })
            .collect(),
        locked_hits: written.locked_hits.clone(),
        stale_aspects,
        locked,
        released: None,
    };
    let mut receipt = files::encode(&out)?;
    if let Some(m) = receipt.as_object_mut() {
        // The view is read again on a replay: the receipt keeps the rest.
        m.remove("edit");
    }
    r.studio()
        .request_receipt(&action, &i.request_key, &payload, &receipt)
        .await?;
    r.commit().await?;
    Ok(out)
}

/// A command's refusal as the caller is answered: `edit_changed` carries the current merged view
/// (§10.3), on every path that answers it.
fn refusal(e: EditRefusal, record: &EditRecord, loaded: &super::Loaded) -> AppError {
    let changed = matches!(
        e,
        EditRefusal::Conflict(jt_studio::edit::EditConflict::Changed { .. })
    );
    let mut e = from_edit(e);
    if changed && e.code == ErrorCode::Conflict {
        e.details["merged"] = json!(record.document.merged(&loaded.media));
    }
    e
}

/// `content.edit_command`: single changes of the document, from the panel by a person in person
/// (`content.manage`; an override, a lock) or from the claim's agent (`content.work`; the base),
/// applied whole as one revision (§4.6). On a moved revision each command's `expect` decides
/// (D9): `CONFLICT edit_changed` with the current merged view when one no longer holds. A
/// person's hand change records the node's approval at its new output (§7.6). Replayed by
/// `request_key` when one is sent.
pub async fn edit_command(d: &Deps, ctx: &Ctx, i: CommandInput) -> Result<CommandOut, AppError> {
    let actor = actor_of(ctx)?;
    let (permission, agent) = match actor {
        EditActor::Agent { connection_id } => (Permission::ContentWork, Some(connection_id)),
        EditActor::Person { .. } => (Permission::ContentManage, None),
    };
    ctx.require(permission)?;
    if let Some(k) = &i.request_key {
        files::key(k)?;
    }
    let payload = json!(hash_token(&files::encode(&i)?.to_string()));
    let who = match &actor {
        EditActor::Agent { connection_id } => connection_id.to_string(),
        EditActor::Person { user_id } => user_id.to_string(),
    };
    let action = format!("content.edit_command:{who}");
    // A person's change of a delivered production takes its posts back at their platforms first
    // (§7.7), as "Düzenleme iste" does: only once every check passed and the commands change the
    // merged view (a first, unlocked look applies them to a copy). A replay is answered below.
    if agent.is_none() {
        let delivered_change = {
            let mut r = library::open(d, ctx, permission).await?;
            let replay = match &i.request_key {
                Some(k) => r
                    .studio()
                    .request_replay(&action, k, &payload)
                    .await?
                    .is_some(),
                None => false,
            };
            match r.studio_edits().edit(i.edit_id).await?.filter(|_| !replay) {
                Some(record) => {
                    let p = projects::load(r.as_mut(), record.project_id, None, false).await?;
                    if p.archived {
                        return Err(refused("area_archived", json!({})));
                    }
                    let loaded = super::load(r.as_mut(), &p).await?;
                    let mut doc = record.document.clone();
                    let written = doc
                        .apply(
                            &actor,
                            ctx.now,
                            i.expected_revision,
                            i.commands.clone(),
                            &loaded.media,
                        )
                        .map_err(|e| refusal(e, &record, &loaded))?;
                    (!written.nodes.is_empty() && !p.packages.is_empty()).then_some(p.id)
                }
                None => None,
            }
        };
        if let Some(id) = delivered_change {
            super::person::withdraw_at_platforms(d, ctx, id).await?;
        }
    }
    let mut r = library::open(d, ctx, permission).await?;
    r.studio_control().lock_control().await?;
    if let Some(k) = &i.request_key
        && let Some(receipt) = r.studio().request_replay(&action, k, &payload).await?
    {
        let record = r
            .studio_edits()
            .edit(i.edit_id)
            .await?
            .ok_or_else(|| AppError::not_found("edit document"))?;
        let p = projects::load(r.as_mut(), record.project_id, None, false).await?;
        let loaded = super::load(r.as_mut(), &p).await?;
        return Ok(CommandOut {
            edit: EditView::of(&record, &loaded.media),
            applied: files::decode(receipt["applied"].clone())?,
            stale_aspects: files::decode(receipt["stale_aspects"].clone())?,
        });
    }
    let record = r
        .studio_edits()
        .lock_edit(i.edit_id)
        .await?
        .ok_or_else(|| AppError::not_found("edit document"))?;
    let mut p = projects::load(r.as_mut(), record.project_id, None, false).await?;
    if p.archived {
        return Err(refused("area_archived", json!({})));
    }
    if agent.is_some() {
        let token = i
            .claim_token
            .as_deref()
            .ok_or_else(|| AppError::conflict("area claim is no longer live"))?;
        areas::claim(&p, ctx, token)?;
    }
    let mut loaded = super::load(r.as_mut(), &p).await?;
    loaded.record = Some(record.clone());
    if agent.is_some() {
        p.studio.get_or_insert_with(Default::default);
    }
    let before = loaded.pipeline(&p, ctx.now);
    let applied = i.commands.len();
    let mut doc = record.document.clone();
    let written = doc
        .apply(
            &actor,
            ctx.now,
            i.expected_revision,
            i.commands,
            &loaded.media,
        )
        .map_err(|e| refusal(e, &record, &loaded))?;
    let changed = changed_nodes(&written.nodes);
    let stale_aspects = aspects_of(&doc.stale_renders(&written.fingerprints));
    let record = EditRecord {
        document: doc,
        updated_at: ctx.now,
        ..record
    };
    let mut area_changed = false;
    let mut edited = false;
    match &actor {
        EditActor::Agent { .. } => {
            gates::check_all(&p, &before, changed.iter().map(String::as_str))?;
            if let Some(c) = &mut p.claim {
                c.lease_until = ctx.now + AREA_LEASE;
            }
            gates::answer(&mut p, &before, &changed, ctx.now);
            area_changed = true;
        }
        EditActor::Person { user_id } if !changed.is_empty() => {
            // On a delivered production the change stands a redo from its earliest node (§7.7);
            // what the person did needs no approval of theirs (§7.6), and is the nodes' basis.
            loaded.record = Some(record.clone());
            let after = loaded.pipeline(&p, ctx.now);
            if let Some(first) = changed.iter().min_by_key(|n| after.index(n)) {
                super::person::redo_edited(d, r.as_mut(), ctx, &mut p, &after, first, *user_id)
                    .await?;
            }
            let after = loaded.pipeline(&p, ctx.now);
            for id in &changed {
                gates::person_changed(&mut p, &after, id, *user_id, ctx.now);
            }
            gates::clear_incomplete(&mut p, &after);
            area_changed = true;
            edited = true;
        }
        EditActor::Person { .. } => {}
    }
    store(
        r.as_mut(),
        ctx,
        &record,
        Some(record_revision(&written)),
        &written,
    )
    .await?;
    if area_changed {
        let p = projects::save(r.as_mut(), ctx, p, "content.area.edit").await?;
        if edited && p.needs_agent(ctx.now) {
            crate::usecases::wake::request(
                r.as_mut(),
                ctx,
                &[crate::usecases::wake::CONTENT],
                crate::usecases::wake::WakeReason::ContentEdited,
            )
            .await?;
        }
    }
    if let Some(k) = &i.request_key {
        r.studio()
            .request_receipt(
                &action,
                k,
                &payload,
                &json!({"applied": applied, "stale_aspects": stale_aspects}),
            )
            .await?;
    }
    r.commit().await?;
    Ok(CommandOut {
        edit: EditView::of(&record, &loaded.media),
        applied,
        stale_aspects,
    })
}

/// The stored revision a write follows.
fn record_revision(w: &jt_studio::edit::Written) -> u64 {
    w.revision - 1
}

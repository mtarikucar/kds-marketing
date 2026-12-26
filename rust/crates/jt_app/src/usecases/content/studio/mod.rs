//! The content studio's agent surface (design 2026-11-29 "İçerik üretim stüdyosu" §10, PR 2):
//! reading a production as the studio holds it (`content.studio_get`), writing its edit
//! document (`content.edit_plan`, `content.edit_command`), registering the agent's renders
//! (`content.render_add`), recording its work (`content.run_record`) and the models it calls
//! (`content.models_declare`, `content.models_list`). The server renders, analyses and generates
//! nothing (P1): it keeps the record, checks what it is given and refuses out-of-order moves by
//! name (P10).
//!
//! Additive: a production without an edit document claims, progresses and delivers as before;
//! the gates and locks fire only on state a person sets (PR 4).
pub(crate) mod deliver;
pub mod edit;
pub(crate) mod gates;
pub mod graph;
pub mod models;
pub(crate) mod nodes;
pub mod person;
pub mod renders;
pub mod runs;
pub(crate) mod upload;

pub use edit::{edit_command, edit_plan};
pub use gates::Released;
pub use models::{models_declare, models_list};
pub use nodes::{Because, KindBy, KindOut, Next};
pub use renders::render_add;
pub use runs::run_record;

use std::collections::BTreeMap;

use jt_studio::edit::{
    AreaMaterials, Aspect, ConflictCause, EditDocument, JobKind, Maker, Medium, Merged, Override,
    Proposal, SourceFacts, StudioKind, StudioMode, Written,
};
use jt_studio::{EditId, MaterialId, StudioModelId};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{
        TenantRepos,
        production_projects::ProductionProject,
        studio_edits::{EditLogRow, EditRecord},
        studio_runs::{MAX_RUN_PAGE, RunRow},
    },
    usecases::{
        Deps, ledger_entry,
        studio::{library, projects},
    },
};

use nodes::Pipeline;

/// Who may read a production's studio: its agents and its people.
pub const READ_PERMISSIONS: &[Permission] = &[Permission::ContentWork, Permission::ContentManage];

/// `CONFLICT` with `details.reason` and the given facts.
pub(crate) fn refused(reason: &str, facts: Value) -> AppError {
    let mut details = json!({ "reason": reason });
    if let (Some(d), Some(f)) = (details.as_object_mut(), facts.as_object()) {
        d.extend(f.clone());
    }
    AppError {
        code: ErrorCode::Conflict,
        message: reason.into(),
        details,
    }
}

/// The edit document's refusal as the transport says it (§10.3).
pub(crate) fn from_edit(e: jt_studio::edit::EditRefusal) -> AppError {
    use jt_studio::edit::EditRefusal;
    match e {
        EditRefusal::Invalid {
            field,
            index,
            reason,
        } => AppError::validation(
            format!("{field}: {reason}"),
            json!({"field": field, "index": index, "reason": reason}),
        ),
        EditRefusal::Conflict(c) => AppError {
            code: ErrorCode::Conflict,
            message: c.reason().into(),
            details: c.details(),
        },
        EditRefusal::Forbidden(reason) => AppError {
            code: ErrorCode::Forbidden,
            message: reason.into(),
            details: json!({ "reason": reason }),
        },
    }
}

/// What a material is to the document, by its type.
fn medium(mime: &str) -> Medium {
    if mime.starts_with("video/") {
        Medium::Video
    } else if mime.starts_with("image/") {
        Medium::Image
    } else {
        Medium::Other
    }
}

/// What a use case reads of a production to judge it, once per call.
pub(crate) struct Loaded {
    pub record: Option<EditRecord>,
    /// The area's live, filed materials (its sources, and the area's by derivation), by type.
    pub media: AreaMaterials,
    /// Its runs, newest first.
    pub runs: Vec<RunRow>,
    /// The area's materials (`projects::available_material_ids`), as `media` was read from.
    pub available: std::collections::BTreeSet<MaterialId>,
}

/// What judging any production reads of the workspace, read once per call however many it
/// judges (§14.1: no read per area of what every area shares): its materials and brand logo.
pub(crate) struct Shared {
    pub listed: Vec<crate::ports::materials::Material>,
    pub logo: Option<MaterialId>,
}

impl Shared {
    pub(crate) async fn read(r: &mut dyn TenantRepos) -> Result<Shared, AppError> {
        Ok(Shared {
            listed: r.studio_materials().list_materials().await?,
            logo: projects::brand_logo(r).await?,
        })
    }
}

impl Loaded {
    pub fn doc(&self) -> Option<&EditDocument> {
        self.record.as_ref().map(|r| &r.document)
    }

    pub fn merged(&self) -> Option<Merged> {
        self.doc().map(|d| d.merged(&self.media))
    }

    pub fn pipeline(&self, p: &ProductionProject, now: OffsetDateTime) -> Pipeline {
        let merged = self.merged();
        nodes::pipeline(&nodes::Facts {
            p,
            doc: self.doc(),
            merged: merged.as_ref(),
            runs: &self.runs,
            media: &self.media,
            now,
        })
    }
}

/// Reads [`Loaded`] for area `p`: its document, its materials and its runs.
pub(crate) async fn load(
    r: &mut dyn TenantRepos,
    p: &ProductionProject,
) -> Result<Loaded, AppError> {
    let shared = Shared::read(r).await?;
    load_among(r, &shared, p).await
}

/// [`Loaded`] for the agent's claim and step reports, which run many times per production: a
/// production no studio write touched reads its sources only (one material each, what its kind is
/// inferred from), never the library, and no document or run; a studio one reads as [`load`].
/// Its `available` is then the sources alone: a caller judging the area's materials (a delivery)
/// reads with [`load`].
pub(crate) async fn load_light(
    r: &mut dyn TenantRepos,
    p: &ProductionProject,
) -> Result<Loaded, AppError> {
    if p.studio.is_some() {
        return load(r, p).await;
    }
    let mut listed = Vec::new();
    for s in &p.sources {
        if let Some(m) = r.studio_materials().get_material(s.material_id).await? {
            listed.push(m);
        }
    }
    let available = p.sources.iter().map(|s| s.material_id).collect();
    Ok(Loaded {
        record: None,
        media: media_of(&listed, &available),
        runs: Vec::new(),
        available,
    })
}

/// The area's materials by type, from the workspace's listing.
fn media_of(
    listed: &[crate::ports::materials::Material],
    available: &std::collections::BTreeSet<MaterialId>,
) -> AreaMaterials {
    let materials: Vec<_> = listed
        .iter()
        .filter(|m| m.erased_at.is_none() && !m.is_unfiled() && available.contains(&m.id))
        .collect();
    AreaMaterials::new(materials.iter().map(|m| (m.id, medium(&m.mime))))
        .with_generated(materials.iter().filter(|m| m.is_ai()).map(|m| m.id))
}

/// [`gates::settle`] for a write that may have changed area `p`'s shape without reading its
/// pipeline (a source added or taken away moves an inferred kind): read only when the area keeps
/// node records.
pub(crate) async fn settle_records(
    r: &mut dyn TenantRepos,
    p: &mut ProductionProject,
    now: time::OffsetDateTime,
) -> Result<(), AppError> {
    if p.studio.as_ref().is_none_or(|s| s.nodes.is_empty()) {
        return Ok(());
    }
    let loaded = load(r, p).await?;
    let after = loaded.pipeline(p, now);
    gates::settle(p, &after);
    Ok(())
}

/// [`load`] over what the caller read once ([`Shared`]). A production no studio write touched
/// (no studio record: every write of a document or a run gives the area its record first) has
/// neither, and none is read.
pub(crate) async fn load_among(
    r: &mut dyn TenantRepos,
    shared: &Shared,
    p: &ProductionProject,
) -> Result<Loaded, AppError> {
    let available = projects::available_among(r, p, &shared.listed, shared.logo).await?;
    let media = media_of(&shared.listed, &available);
    if p.studio.is_none() {
        return Ok(Loaded {
            record: None,
            media,
            runs: Vec::new(),
            available,
        });
    }
    // Read as it stands now: a source's length learned or a material gone since the last write
    // moves the overrides' states (§4.4).
    let mut record = r.studio_edits().edit_of_area(p.id).await?;
    if let Some(rec) = record.as_mut() {
        rec.document.settle(&media);
    }
    Ok(Loaded {
        record,
        media,
        runs: r.studio_runs().runs_of_area(p.id, MAX_RUN_PAGE).await?,
        available,
    })
}

/// [`Loaded`] of a production no studio write touched, with no read at all: its sources (what a
/// kind is inferred from) by type, no document, no run.
fn untouched(shared: &Shared, p: &ProductionProject) -> Loaded {
    let available = p.sources.iter().map(|s| s.material_id).collect();
    Loaded {
        record: None,
        media: media_of(&shared.listed, &available),
        runs: Vec::new(),
        available,
    }
}

/// A render as an answer says it (§5.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderOut {
    pub material_id: MaterialId,
    pub edit_revision: u64,
    pub fresh: bool,
    pub by: Maker,
}

/// A conflicted override and why (§4.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictOut {
    #[serde(rename = "override")]
    pub override_: Override,
    pub cause: ConflictCause,
}

/// The edit document as the agent reads it (§10.2): the merged view, the person's locks
/// (overrides), the open proposals, the conflicts, the renders and whether each is fresh, the
/// fingerprints per render key, the proxies and the sources' facts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditView {
    pub edit_id: EditId,
    pub revision: u64,
    pub base_number: u32,
    pub kind: StudioKind,
    pub merged: Merged,
    pub overrides: Vec<Override>,
    pub proposals: Vec<Proposal>,
    pub conflicts: Vec<ConflictOut>,
    pub renders: BTreeMap<String, RenderOut>,
    pub proxies: BTreeMap<MaterialId, MaterialId>,
    pub sources: BTreeMap<MaterialId, SourceFacts>,
    pub fingerprints: BTreeMap<String, String>,
}

impl EditView {
    pub(crate) fn of(record: &EditRecord, media: &AreaMaterials) -> EditView {
        let doc = &record.document;
        let merged = doc.merged(media);
        let fingerprints = merged.fingerprints();
        let renders = doc
            .renders
            .iter()
            .map(|(k, r)| {
                (
                    k.clone(),
                    RenderOut {
                        material_id: r.material_id,
                        edit_revision: r.edit_revision,
                        fresh: r.by == Maker::Person || fingerprints.get(k) == Some(&r.fingerprint),
                        by: r.by,
                    },
                )
            })
            .collect();
        EditView {
            edit_id: record.id,
            revision: doc.revision,
            base_number: doc.base_number(),
            kind: doc.kind,
            overrides: doc
                .overrides
                .iter()
                .filter(|o| o.state == jt_studio::edit::OverrideState::Applied)
                .cloned()
                .collect(),
            proposals: doc.proposals.clone(),
            conflicts: doc
                .conflicts()
                .into_iter()
                .map(|(o, cause)| ConflictOut {
                    override_: o.clone(),
                    cause,
                })
                .collect(),
            renders,
            proxies: doc.proxies.clone(),
            sources: doc.sources.clone(),
            fingerprints,
            merged,
        }
    }
}

/// The ledger's name of an actor kind.
fn actor_kind(a: &jt_studio::edit::EditActor) -> &'static str {
    match a {
        jt_studio::edit::EditActor::Agent { .. } => "agent",
        jt_studio::edit::EditActor::Person { .. } => "person",
    }
}

/// Stores one revision of a document in the caller's bundle: the document at its new revision
/// (`expected`: the stored one; `None`: a new document), its log row, and the ledger entry
/// `content.edit.changed` (ops and targets, no texts). One transaction keeps the three together.
pub(crate) async fn store(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    record: &EditRecord,
    expected: Option<u64>,
    written: &Written,
) -> Result<(), AppError> {
    r.studio_edits().save_edit(record, expected).await?;
    r.studio_edits()
        .append_edit_log(&EditLogRow {
            edit_id: record.id,
            revision: written.revision,
            actor: written.actor.clone(),
            commands: written.log_commands(),
            base_number: written.base_number,
            fingerprints: written.fingerprints.clone(),
            duration_ms: written.merged.duration_ms,
            at: written.at,
            redacted_at: None,
        })
        .await?;
    let ops: Vec<&str> = written.commands.iter().map(|c| c.op()).collect();
    r.ledger()
        .append(ledger_entry(
            ctx,
            "content.edit.changed",
            "studio_edit",
            record.id,
            json!({"edit_id": record.id, "project_id": record.project_id,
                   "revision": written.revision, "actor": actor_kind(&written.actor),
                   "ops": ops, "nodes": written.nodes}),
        )?)
        .await?;
    Ok(())
}

/// Stores a bookkeeping revision of a document (a render, a proxy or a source's facts, which
/// change no field of the edit): the document at the next revision and a log row whose one
/// command is `op` (not an edit command: replay skips it), with the fingerprints and length of
/// the merged view as they stand.
pub(crate) async fn store_bookkeeping(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    mut record: EditRecord,
    media: &AreaMaterials,
    op: Value,
) -> Result<EditRecord, AppError> {
    let expected = record.document.revision;
    record.document.revision += 1;
    record.updated_at = ctx.now;
    record.document.settle(media);
    let merged = record.document.merged(media);
    r.studio_edits().save_edit(&record, Some(expected)).await?;
    r.studio_edits()
        .append_edit_log(&EditLogRow {
            edit_id: record.id,
            revision: record.document.revision,
            actor: actor_of(ctx)?,
            commands: vec![op],
            base_number: record.document.base_number(),
            fingerprints: merged.fingerprints(),
            duration_ms: merged.duration_ms,
            at: ctx.now,
            redacted_at: None,
        })
        .await?;
    Ok(record)
}

/// The edit document's actor for the caller: an agent's connection, or a person in person.
pub(crate) fn actor_of(ctx: &Ctx) -> Result<jt_studio::edit::EditActor, AppError> {
    if let Some(connection_id) = ctx.agent_connection_id {
        return Ok(jt_studio::edit::EditActor::Agent { connection_id });
    }
    library::person(ctx)
        .map(|user_id| jt_studio::edit::EditActor::Person { user_id })
        .ok_or_else(|| AppError::forbidden("an agent or a person in person writes the edit"))
}

/// The effective model of a job kind (§9.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveModel {
    pub model_id: StudioModelId,
    pub key: String,
    pub label: String,
    /// `production` (the content's own choice) or `workspace` (its default).
    pub by: ModelBy,
    /// Its model was retired or its key revoked: the choice stands but cannot be used.
    pub unavailable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelBy {
    Production,
    Workspace,
}

/// The standing request of a node (§7.2), as an agent reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestOut {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    pub kind: crate::ports::production_projects::RedoKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The standing (unanswered) requests of an area, oldest first.
pub(crate) fn requests(p: &ProductionProject) -> Vec<RequestOut> {
    p.redo
        .iter()
        .flat_map(|r| &r.items)
        .filter(|i| i.answered_at.is_none())
        .map(|i| RequestOut {
            id: i.id,
            node: i.node.clone(),
            kind: i.kind,
            note: i.note.clone(),
        })
        .collect()
}

/// One node as `studio_get` lists it (§10.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeOut {
    pub id: String,
    /// `todo`, `running`, `done` or `skipped`.
    pub state: String,
    pub approved: bool,
    pub stale: bool,
    pub locked: bool,
    /// Guided mode: done by you, waiting for the person's approval.
    pub awaits_person: bool,
}

/// A production as the studio holds it (§10.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioOut {
    pub project_id: Uuid,
    /// The area's revision.
    pub revision: u64,
    pub kind: KindOut,
    pub kind_by: KindBy,
    pub mode: StudioMode,
    pub aspects: Vec<Aspect>,
    /// The person chose the formats: yours are kept aside.
    pub aspects_by_person: bool,
    pub legacy: bool,
    pub next: Next,
    pub requests: Vec<RequestOut>,
    pub nodes: Vec<NodeOut>,
    pub edit: Option<EditView>,
    pub models: BTreeMap<JobKind, EffectiveModel>,
    /// The production's last runs, newest first (`studio_get` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs: Option<Vec<runs::RunOut>>,
}

/// The studio state of area `p` (`runs`: with its last 50 runs).
pub(crate) async fn state(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    p: &ProductionProject,
    loaded: &Loaded,
    with_runs: bool,
) -> Result<StudioOut, AppError> {
    let models = models::effective(r, p).await?;
    Ok(state_in(models, ctx, p, loaded, with_runs))
}

/// [`state`] with the effective models given: no read.
fn state_in(
    models: BTreeMap<JobKind, EffectiveModel>,
    ctx: &Ctx,
    p: &ProductionProject,
    loaded: &Loaded,
    with_runs: bool,
) -> StudioOut {
    let pipeline = loaded.pipeline(p, ctx.now);
    let requests = requests(p);
    let next = nodes::next(
        &pipeline,
        &requests.iter().map(|q| q.node.clone()).collect::<Vec<_>>(),
    );
    StudioOut {
        project_id: p.id,
        revision: p.revision,
        kind: pipeline.kind.into(),
        kind_by: pipeline.kind_by,
        mode: p.studio.as_ref().map(|s| s.mode).unwrap_or_default(),
        aspects: pipeline.aspects.clone(),
        aspects_by_person: nodes::aspects_by_person(p),
        legacy: pipeline.legacy,
        nodes: pipeline
            .nodes
            .iter()
            .map(|n| NodeOut {
                id: n.id.clone(),
                state: n.state().into(),
                approved: n.approved,
                stale: n.stale,
                locked: n.locked,
                awaits_person: n.awaits,
            })
            .collect(),
        next,
        requests,
        edit: loaded
            .record
            .as_ref()
            .map(|rec| EditView::of(rec, &loaded.media)),
        models,
        runs: with_runs.then(|| {
            loaded
                .runs
                .iter()
                .take(50)
                .map(runs::RunOut::from)
                .collect()
        }),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudioGetInput {
    pub project_id: Uuid,
}

/// `content.studio_get`: a production as the studio holds it (§10.2). Read by the production's
/// agents (`content.work`) and people (`content.manage`).
pub async fn studio_get(d: &Deps, ctx: &Ctx, i: StudioGetInput) -> Result<StudioOut, AppError> {
    ctx.require_any(READ_PERMISSIONS)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::studio::chain::active(r.as_mut()).await?;
    let p = projects::load(r.as_mut(), i.project_id, None, false).await?;
    let loaded = load(r.as_mut(), &p).await?;
    state(r.as_mut(), ctx, &p, &loaded, true).await
}

/// What `work.pending`'s `content_area` item says of the studio (§10.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioSummary {
    pub kind: KindOut,
    pub mode: StudioMode,
    pub next: Next,
    pub requests: Vec<RequestOut>,
    /// The stale nodes, by id.
    pub stale: Vec<String>,
    /// The formats whose render is missing or stale.
    pub renders_due: Vec<Aspect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<EditRef>,
    pub models: BTreeMap<JobKind, EffectiveModel>,
}

/// An edit document by id and revisions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRef {
    pub edit_id: EditId,
    pub revision: u64,
    pub base_number: u32,
}

impl StudioSummary {
    /// The summary of a studio state.
    pub(crate) fn of(s: &StudioOut) -> StudioSummary {
        StudioSummary {
            kind: s.kind,
            mode: s.mode,
            next: s.next.clone(),
            requests: s.requests.clone(),
            stale: s
                .nodes
                .iter()
                .filter(|n| n.stale && !n.id.starts_with("versions:"))
                .map(|n| n.id.clone())
                .collect(),
            renders_due: s
                .nodes
                .iter()
                .filter(|n| n.id.starts_with("versions:") && (n.stale || n.state != "done"))
                .filter_map(|n| Aspect::parse(n.id.trim_start_matches("versions:")))
                .collect(),
            edit: s.edit.as_ref().map(|e| EditRef {
                edit_id: e.edit_id,
                revision: e.revision,
                base_number: e.base_number,
            }),
            models: s.models.clone(),
        }
    }
}

/// What `work.pending` reads once for the summaries of every area it offers.
pub(crate) struct SummaryFacts {
    shared: Shared,
    models: models::ModelFacts,
}

impl SummaryFacts {
    pub(crate) async fn read(r: &mut dyn TenantRepos) -> Result<SummaryFacts, AppError> {
        Ok(SummaryFacts {
            shared: Shared::read(r).await?,
            models: models::ModelFacts::read(r).await?,
        })
    }
}

/// [`StudioSummary`] of area `p`, for `work.pending`, over what it read once: a production no
/// studio write touched is judged with no read; a studio one reads its document and runs.
pub(crate) async fn summary(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    facts: &SummaryFacts,
    p: &ProductionProject,
) -> Result<StudioSummary, AppError> {
    let loaded = if p.studio.is_none() {
        untouched(&facts.shared, p)
    } else {
        load_among(r, &facts.shared, p).await?
    };
    let models = models::effective_in(&facts.models, p);
    Ok(StudioSummary::of(&state_in(models, ctx, p, &loaded, false)))
}

/// The input schema of `content.<name>` for the studio's tools and routes.
pub fn schema(name: &str) -> Value {
    let uuid = json!({"type":"string","format":"uuid"});
    let token = json!({"type":"string","minLength":1,"maxLength":200});
    let key = json!({"type":"string","minLength":1,"maxLength":200,
        "description":"Your own key for this write: the same key with the same input replays its answer."});
    let aspect = json!({"enum":["9x16","16x9","1x1","4x5"]});
    let ms = json!({"type":"integer","minimum":0,"maximum":u32::MAX});
    let id = json!({"type":"string","pattern":"^[a-z0-9_-]{1,32}$"});
    let model_key = json!({"type":"string","pattern":"^[A-Za-z0-9._:/@+-]{1,80}$"});
    let crop = json!({"type":"object","additionalProperties":false,
        "properties":{"x":{"type":"integer","minimum":0,"maximum":1000},"y":{"type":"integer","minimum":0,"maximum":1000},
            "w":{"type":"integer","minimum":50,"maximum":1000},"h":{"type":"integer","minimum":50,"maximum":1000}},
        "required":["x","y","w","h"]});
    let target = json!({"type":"object","additionalProperties":false,
        "properties":{"kind":{"enum":["item","cue","overlay","voice","cover"]},"id":id},"required":["kind"],
        "description":"{kind: item|cue|overlay, id} or {kind: voice} or {kind: cover}."});
    let field = json!({"type":"string","pattern":"^(in_ms|out_ms|after|removed|material|pick|text|cover|insert|frame\\.(9x16|16x9|1x1|4x5))$"});
    let cover = json!({"description":"A frame of an item {item, at_ms}, or a still {material_id}.",
        "oneOf":[{"type":"object","additionalProperties":false,"properties":{"item":id,"at_ms":ms},"required":["item","at_ms"]},
                 {"type":"object","additionalProperties":false,"properties":{"material_id":uuid},"required":["material_id"]}]});
    let (properties, required): (Value, Vec<&str>) = match name {
        "studio_get" => (json!({"project_id":uuid}), vec!["project_id"]),
        "edit_plan" => {
            let item = json!({"type":"object","additionalProperties":false,"properties":{
                "id":id,"material_id":{"type":["string","null"],"format":"uuid",
                    "description":"A video's clip: its source (a material of the area). A photo item has none."},
                "in_ms":ms,"out_ms":ms,"label":{"type":"string","maxLength":80},
                "frames":{"type":"object","additionalProperties":crop,
                    "description":"Per format (9x16, 16x9, 1x1, 4x5): the part of the source frame shown, in permille."},
                "candidates":{"type":"array","maxItems":8,"items":{"type":"object","additionalProperties":false,
                    "properties":{"id":id,"material_id":uuid,"kind":{"enum":["original","corrected","generated","person"]},
                        "run_id":{"type":["string","null"],"format":"uuid"}},"required":["id","material_id","kind"]}},
                "pick":{"type":["string","null"],"pattern":"^[a-z0-9_-]{1,32}$"}},"required":["id"]});
            let cue = json!({"type":"object","additionalProperties":false,"properties":{
                "id":id,"start_ms":ms,"end_ms":ms,"text":{"type":"string","minLength":1,"maxLength":200}},
                "required":["id","start_ms","end_ms","text"]});
            let overlay = json!({"type":"object","additionalProperties":false,"properties":{
                "id":id,"start_ms":ms,"end_ms":ms,"text":{"type":"string","minLength":1,"maxLength":120},
                "place":{"enum":["top","center","bottom"]},"aspects":{"type":"array","items":aspect,"maxItems":4}},
                "required":["id","start_ms","end_ms","text","place"]});
            (
                json!({"project_id":uuid,"claim_token":token,"request_key":key,
                    "expected_base":{"type":"integer","minimum":0,
                        "description":"The base number you replace (edit.base_number of jeeta_content_studio_get); 0 for the first plan."},
                    "kind":{"enum":["video","photo"]},
                    "aspects":{"type":"array","minItems":1,"maxItems":4,"uniqueItems":true,"items":aspect},
                    "items":{"type":"array","maxItems":200,"items":item},
                    "captions":{"type":"array","maxItems":1000,"items":cue},
                    "overlays":{"type":"array","maxItems":30,"items":overlay},
                    "voice":{"type":["object","null"],"additionalProperties":false,"properties":{
                        "text":{"type":"string","minLength":1,"maxLength":5000},"model_key":model_key},"required":["text"]},
                    "music":{"type":["object","null"],"additionalProperties":false,"properties":{
                        "label":{"type":"string","maxLength":80},"start_ms":ms,"end_ms":ms,
                        "source":{"enum":["library","generated","none"]},"licence":{"type":"string","maxLength":200,
                            "description":"Where the track comes from and its licence (library and track name, or the contract). Needed to deliver."},
                        "rights":{"enum":["royalty_free","purchased","own","generated"],
                            "description":"What lets the business use the track. Needed to deliver; a trending or a commercial song without a licence is never used."},
                        "model_key":model_key},"required":["label","start_ms","source"]},
                    "cover":cover,
                    "run_id":{"type":["string","null"],"format":"uuid"}}),
                vec![
                    "project_id",
                    "claim_token",
                    "request_key",
                    "expected_base",
                    "kind",
                    "aspects",
                    "items",
                ],
            )
        }
        "edit_command" => {
            let command = json!({"type":"object","required":["op"],"properties":{
                "op":{"enum":["trim","move","remove","restore","replace","caption_edit","frame_set","cover_set",
                    "lock","unlock","propose","proposal_accept","proposal_dismiss","conflict_keep","conflict_drop"]},
                "item":id,"in_ms":ms,"out_ms":ms,"after":{"type":["string","null"]},"material_id":uuid,
                "candidate":id,"target":target,"field":field,"text":{"type":"string"},"aspect":aspect,"crop":crop,
                "cover":cover,"value":{},"reason":{"type":"string","minLength":1,"maxLength":240},
                "proposal":{"type":"string"},"override":{"type":"string"},
                "expect":{"description":"The merged value you saw of the field the command writes (required on a person's command)."}}});
            (
                json!({"edit_id":uuid,"expected_revision":{"type":"integer","minimum":0},
                    "claim_token":token,"request_key":key,
                    "commands":{"type":"array","minItems":1,"maxItems":20,"items":command}}),
                vec!["edit_id", "expected_revision", "commands"],
            )
        }
        "render_add" => (
            json!({"project_id":uuid,"claim_token":token,"request_key":key,
                "kind":{"enum":["cut","still","cover","proxy"]},"aspect":aspect,"item":id,
                "edit_revision":{"type":"integer","minimum":1},"source_material_id":uuid,
                "file_id":uuid,"run_id":uuid}),
            vec![
                "project_id",
                "claim_token",
                "request_key",
                "kind",
                "file_id",
            ],
        ),
        "run_record" => (
            json!({"project_id":uuid,"claim_token":token,"request_key":key,"run_id":uuid,
                "node":{"enum":["source","idea","script","material","edit","voice","cover","image","text","versions"]},
                "aspect":aspect,"step":{"type":"integer","minimum":1,"maximum":14},
                "status":{"enum":["running","done","failed","skipped"]},
                "tool":{"type":"string","minLength":1,"maxLength":60},
                "model_key":model_key,
                "job_kind":{"enum":["text","transcription","video_gen","image_gen","image_edit","voice","music"]},
                "cost":{"type":"object","additionalProperties":false,"properties":{
                    "amount_minor":{"type":"integer","minimum":0},"currency":{"type":"string","pattern":"^[A-Z]{3}$"},
                    "basis":{"enum":["declared","estimated"]}},"required":["amount_minor","currency","basis"]},
                "inputs":{"type":"object","additionalProperties":false,"properties":{
                    "material_ids":{"type":"array","maxItems":50,"items":uuid},
                    "file_ids":{"type":"array","maxItems":20,"items":uuid},
                    "edit_revision":{"type":"integer","minimum":1}}},
                "outputs":{"type":"object","additionalProperties":false,"properties":{
                    "material_ids":{"type":"array","maxItems":50,"items":uuid},
                    "edit_revision":{"type":"integer","minimum":1}}},
                "prompt":{"type":"string","maxLength":2000},"params":{"type":"object"},
                "summary":{"type":"string","maxLength":240},
                "error_code":{"type":"string","pattern":"^[a-z0-9_]{1,60}$"}}),
            vec![
                "project_id",
                "claim_token",
                "request_key",
                "node",
                "status",
                "tool",
            ],
        ),
        "models_declare" => {
            let model = json!({"type":"object","additionalProperties":false,"properties":{
                "key":model_key,"label":{"type":"string","minLength":1,"maxLength":60},
                "provider":{"type":"string","minLength":1,"maxLength":40},
                "kinds":{"type":"array","minItems":1,"maxItems":7,"uniqueItems":true,
                    "items":{"enum":["text","transcription","video_gen","image_gen","image_edit","voice","music"]}},
                "price":{"type":["object","null"],"additionalProperties":false,"properties":{
                    "amount_minor":{"type":"integer","minimum":0},"currency":{"type":"string","pattern":"^[A-Z]{3}$"},
                    "unit":{"enum":["second","image","request","minute","1k_chars","1m_tokens"]}},
                    "required":["amount_minor","currency","unit"]},
                "note":{"type":"string","maxLength":200}},"required":["key","label","provider","kinds"]});
            (
                json!({"models":{"type":"array","maxItems":50,"items":model}}),
                vec!["models"],
            )
        }
        "models_list" => (json!({}), vec![]),
        _ => panic!("unknown content studio schema"),
    };
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}

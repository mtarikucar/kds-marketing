//! A person's own file for a node (design 2026-11-29 "İçerik üretim stüdyosu" §7.4, D25):
//! `content.files_add` with the target `{kind: "node", project_id, node_id, item?}`. The files
//! become materials of the area by the person-upload rule (§3.4.4 of design 2026-11-19: analysed,
//! shared by rule unless a face, a name, a child or a mark is found) and the node's output: the
//! sources and `pending_files` for `source` and `material` (a phone's QuickTime video at
//! `source` only), the pick of a photo item for `image`, and for `cover` and `versions:{aspect}`
//! a render made by the person, always fresh and never replaced by the agent (`render_add`
//! refuses `render_locked`). Only `source` and `material` files join the sources: the others are
//! the area's own files (`AreaStudio::own_files`), so they move no source's fingerprint. Each
//! upload is a run `{actor: person, tool: "upload"}` and a hand change of the node (§7.6). An
//! unshared file holds the agent (`pending_files`) and its posting (the material gate) until
//! its share is set; on a delivered production its share is what takes the posts back and
//! stands the redo (§7.7, [`crate::usecases::content::pending::left`]).
use serde_json::json;

use jt_studio::edit::{
    Aspect, Command, EditActor, Field, ItemId, Maker, NodeKey, RenderRef, StudioKind, Target,
};
use jt_studio::{Material, MaterialId, SharePermission, StudioRunId};
use jt_tenancy::UserId;

use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        production_projects::{ProductionProject, ProjectSource},
        studio_edits::EditRecord,
        studio_runs::{MAX_RUN_PAGE, RunActor, RunInputs, RunOutputs, RunRow, RunStatus},
    },
    usecases::{Deps, content::projects, wake},
};

use super::{Loaded, gates, nodes::Pipeline, refused};

/// The most sources an area holds (as a capture answer keeps it).
const MAX_SOURCES: usize = 100;

fn invalid(field: &str, reason: &str) -> AppError {
    AppError::validation(
        format!("{field}: {reason}"),
        json!({"field": field, "reason": reason}),
    )
}

/// The nodes a person's own file goes to (§3.6).
pub(crate) fn uploadable(key: NodeKey) -> bool {
    matches!(
        key,
        NodeKey::Source | NodeKey::Material | NodeKey::Image | NodeKey::Cover | NodeKey::Versions
    )
}

/// Whether a node of `key` takes a person's file on this production: `source` and `material`
/// always, the document's nodes once there is a document (a composed production has none, §2.3).
pub(crate) fn takes_upload(key: NodeKey, loaded: &Loaded) -> bool {
    uploadable(key)
        && (matches!(key, NodeKey::Source | NodeKey::Material) || loaded.doc().is_some())
}

/// One upload to a node, checked before any file is attached or any post taken back.
#[derive(Clone, Debug)]
pub(crate) struct NodeUpload {
    pub node: String,
    key: NodeKey,
    aspect: Option<Aspect>,
    item: Option<ItemId>,
    photo: bool,
}

/// Checks an upload of files of types `mimes` to node `node_id` (and photo item `item`) of `p`:
/// `CONFLICT area_archived`, `VALIDATION node_id node_unknown | not_uploadable`, `CONFLICT
/// edit_missing` (a document node with no document), `VALIDATION file_ids one_file |
/// not_for_node`, `VALIDATION item required | not_for_node | item_unknown`. A QuickTime video is
/// refused before (`files_add`), anywhere but `source`.
pub(crate) fn check(
    p: &ProductionProject,
    loaded: &Loaded,
    pipeline: &Pipeline,
    node_id: &str,
    item: Option<&ItemId>,
    mimes: &[String],
) -> Result<NodeUpload, AppError> {
    if p.archived {
        return Err(refused("area_archived", json!({})));
    }
    let n = pipeline
        .node(node_id)
        .ok_or_else(|| invalid("node_id", "node_unknown"))?;
    if !uploadable(n.key) {
        return Err(invalid("node_id", "not_uploadable"));
    }
    if !takes_upload(n.key, loaded) {
        return Err(refused("edit_missing", json!({"node": node_id})));
    }
    let photo = pipeline.kind == Some(StudioKind::Photo);
    let one = matches!(n.key, NodeKey::Image | NodeKey::Cover | NodeKey::Versions);
    if one && mimes.len() != 1 {
        return Err(invalid("file_ids", "one_file"));
    }
    let image = |m: &String| m.starts_with("image/");
    let video = |m: &String| m == "video/mp4";
    let fits = match n.key {
        NodeKey::Source => true,
        NodeKey::Material => mimes.iter().all(|m| image(m) || video(m)),
        NodeKey::Image | NodeKey::Cover => mimes.iter().all(image),
        NodeKey::Versions if photo => mimes.iter().all(image),
        NodeKey::Versions => mimes.iter().all(video),
        _ => false,
    };
    if !fits {
        return Err(invalid("file_ids", "not_for_node"));
    }
    // A photo's item: the image node and a photo's branch name one of the merged items.
    let takes_item = n.key == NodeKey::Image || (n.key == NodeKey::Versions && photo);
    match (takes_item, item) {
        (true, None) => return Err(invalid("item", "required")),
        (false, Some(_)) => return Err(invalid("item", "not_for_node")),
        (true, Some(id)) => {
            if loaded.merged().is_none_or(|m| m.item(id).is_none()) {
                return Err(invalid("item", "item_unknown"));
            }
        }
        (false, None) => {}
    }
    Ok(NodeUpload {
        node: node_id.to_owned(),
        key: n.key,
        aspect: n.aspect,
        item: item.cloned(),
        photo,
    })
}

/// Makes the attached files `shown` node `up`'s output, in the caller's transaction: the area's
/// sources (`source`, `material`) or own files (the document's nodes), its pending files while
/// unshared, the document's pick or the person's renders, a run of the person's, the node's
/// approval once complete, and the agent's wake (`content_edited`) when the area needs it. On a
/// delivered production a file shared already stands the redo now (its posts were taken back at
/// their platforms before, `files_add`); an unshared one when its share is set.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn apply(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    mut p: ProductionProject,
    up: &NodeUpload,
    shown: &[Material],
    by: UserId,
) -> Result<(), AppError> {
    let sources = matches!(up.key, NodeKey::Source | NodeKey::Material);
    for m in shown {
        if sources {
            p.sources.retain(|s| s.material_id != m.id);
            p.sources.push(ProjectSource {
                material_id: m.id,
                revision: m.revision,
            });
        } else {
            let own = &mut p.studio.get_or_insert_with(Default::default).own_files;
            if !own.contains(&m.id) {
                own.push(m.id);
            }
        }
        if m.share.is_none() && !p.pending_files.contains(&m.id) {
            p.pending_files.push(m.id);
        }
    }
    if p.sources.len() > MAX_SOURCES {
        return Err(invalid("file_ids", "too_many"));
    }
    let ids: Vec<MaterialId> = shown.iter().map(|m| m.id).collect();
    let first = *ids.first().ok_or_else(|| invalid("file_ids", "too_many"))?;
    let loaded = super::load(r, &p).await?;
    let mut written_revision = None;
    if let Some(record) = loaded.record.clone() {
        match up.key {
            // The photo item's pick, the person's (a `replace` of theirs at the pick they saw).
            NodeKey::Image => {
                let item = up.item.clone().ok_or_else(|| invalid("item", "required"))?;
                let merged = record.document.merged(&loaded.media);
                let expect = merged.value(&Target::Item(item.clone()), Field::Pick);
                let expected = record.document.revision;
                let mut doc = record.document.clone();
                let written = doc
                    .apply(
                        &EditActor::Person { user_id: by },
                        ctx.now,
                        expected,
                        vec![Command::Replace {
                            item,
                            material_id: Some(first),
                            in_ms: None,
                            out_ms: None,
                            candidate: None,
                            expect: Some(expect),
                        }],
                        &loaded.media,
                    )
                    .map_err(super::from_edit)?;
                let record = EditRecord {
                    document: doc,
                    updated_at: ctx.now,
                    ..record
                };
                super::store(r, ctx, &record, Some(expected), &written).await?;
                written_revision = Some(record.document.revision);
            }
            // A render made by the person: a cut or a still of one format, or a cover of each.
            NodeKey::Versions | NodeKey::Cover => {
                let merged = record.document.merged(&loaded.media);
                let current = merged.fingerprints();
                let (kind, keys): (&str, Vec<String>) = if up.key == NodeKey::Cover {
                    (
                        "cover",
                        merged
                            .aspects
                            .iter()
                            .map(|a| format!("cover:{}", a.key()))
                            .collect(),
                    )
                } else {
                    let a = up
                        .aspect
                        .ok_or_else(|| invalid("node_id", "not_uploadable"))?;
                    match (&up.item, up.photo) {
                        (Some(item), true) => ("still", vec![format!("{}:{item}", a.key())]),
                        _ => ("cut", vec![a.key().to_owned()]),
                    }
                };
                let mut record = record;
                for k in &keys {
                    record.document.renders.insert(
                        k.clone(),
                        RenderRef {
                            material_id: first,
                            edit_revision: record.document.revision,
                            fingerprint: current.get(k).cloned().unwrap_or_default(),
                            by: Maker::Person,
                        },
                    );
                }
                let record = super::store_bookkeeping(
                    r,
                    ctx,
                    record,
                    &loaded.media,
                    json!({"op": "render_add", "kind": kind, "keys": keys,
                           "material_id": first, "by": "person"}),
                )
                .await?;
                written_revision = Some(record.document.revision);
            }
            _ => {}
        }
    }
    r.studio_runs()
        .insert_run(&RunRow {
            id: StudioRunId(d.ids.uuid()),
            project_id: p.id,
            node: up.key,
            aspect: up.aspect,
            step: None,
            actor: RunActor::Person,
            agent_connection_id: None,
            api_key_id: None,
            user_id: Some(by),
            tool: "upload".into(),
            model_id: None,
            model_key: None,
            job_kind: None,
            status: RunStatus::Done,
            cost: None,
            deviation: false,
            inputs: RunInputs {
                material_ids: Vec::new(),
                file_ids: shown.iter().map(|m| m.file_id).collect(),
                edit_revision: None,
            },
            outputs: RunOutputs {
                material_ids: ids,
                edit_revision: written_revision,
            },
            prompt: None,
            params: None,
            summary: None,
            error_code: None,
            request_key: format!("upload-{}", d.ids.uuid()),
            started_at: ctx.now,
            finished_at: Some(ctx.now),
            revision: 1,
            redacted_at: None,
        })
        .await?;
    // A hand change of the node (§7.6, §7.7): a file shared already stands the delivered
    // production's redo from the node now; once complete the node is the person's.
    let loaded = super::load(r, &p).await?;
    let after = loaded.pipeline(&p, ctx.now);
    if shown.iter().any(shared) {
        super::person::redo_edited(d, r, ctx, &mut p, &after, &up.node, by).await?;
    }
    let after = loaded.pipeline(&p, ctx.now);
    gates::settle(&mut p, &after);
    gates::person_changed(&mut p, &after, &up.node, by, ctx.now);
    gates::clear_incomplete(&mut p, &after);
    let p = projects::save(r, ctx, p, "content.area.edit").await?;
    if p.needs_agent(ctx.now) {
        wake::request(r, ctx, &[wake::CONTENT], wake::WakeReason::ContentEdited).await?;
    }
    Ok(())
}

/// Whether material `m` has a share that lets it be shown (as the pending lists judge it).
pub(crate) fn shared(m: &Material) -> bool {
    m.share.as_ref().is_some_and(|s| {
        matches!(
            s.permission,
            SharePermission::Shareable | SharePermission::ProductOnly
        )
    })
}

/// The node id of a run at `key` (and `aspect`, a format's branch).
fn node_id(key: NodeKey, aspect: Option<Aspect>) -> String {
    match (key, aspect) {
        (NodeKey::Versions, Some(a)) => format!("versions:{}", a.key()),
        (key, _) => key.key().to_owned(),
    }
}

/// The studio node a person's own file `id` was given for at area `project`: its upload run's.
pub(crate) async fn node_file(
    r: &mut dyn TenantRepos,
    project: uuid::Uuid,
    id: MaterialId,
) -> Result<Option<String>, AppError> {
    Ok(r.studio_runs()
        .runs_of_area(project, MAX_RUN_PAGE)
        .await?
        .iter()
        .find(|x| {
            x.actor == RunActor::Person
                && x.tool == "upload"
                && x.outputs.material_ids.contains(&id)
        })
        .map(|x| node_id(x.node, x.aspect)))
}

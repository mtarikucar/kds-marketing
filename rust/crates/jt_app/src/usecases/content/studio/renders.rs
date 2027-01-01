//! `content.render_add` (design 2026-11-29 "İçerik üretim stüdyosu" §5): the agent registers a
//! file it rendered and stored (`studio.file_upload`) as a cut of one format, a photo item's
//! still, a cover image or a source's preview proxy. The server reads the file's head and
//! refuses what does not match by cause; the material it creates is a composition of the merged
//! view's materials (D11), so every cascade of composed posts applies to it (erasure, permission,
//! people), and its origin is the server's (D12). The server renders nothing (P1).
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use jt_studio::compose::{Composition, Known, StudioRender};
use jt_studio::edit::{Aspect, CoverRef, ItemId, Maker, Medium, NodeKey, RenderRef, StudioKind};
use jt_studio::media_head::MediaHead;
use jt_studio::{FileId, MAX_MATERIAL_TITLE_CHARS, MaterialId, StudioRunId};
use jt_tenancy::Permission;

use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        files::StoredFile,
        materials::{Material, Origin},
        production_projects::AREA_LEASE,
        studio_runs::RunStatus,
    },
    usecases::{
        Deps,
        content::{areas, projects, render},
        hash_token, ledger_entry,
        materials::{files, library},
    },
};

use super::{gates, refused, store_bookkeeping};

/// What a registered file is (§5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderKind {
    /// The video of one format.
    Cut,
    /// A photo item's image for one format.
    Still,
    /// A cover image for one format.
    Cover,
    /// A low-resolution preview of one source.
    Proxy,
}

impl RenderKind {
    fn role(self) -> &'static str {
        match self {
            RenderKind::Cut => "studio_cut",
            RenderKind::Still => "studio_still",
            RenderKind::Cover => "studio_cover",
            RenderKind::Proxy => "studio_proxy",
        }
    }
}

/// The composition roles of the studio's renders, which `Role` does not know (§5.2).
pub(crate) const STUDIO_ROLES: [&str; 4] =
    ["studio_cut", "studio_still", "studio_cover", "studio_proxy"];

/// Whether `m` is a source's preview proxy: never a post medium (§5.5).
pub(crate) fn is_proxy(m: &Material) -> bool {
    m.composition
        .as_ref()
        .is_some_and(|c| matches!(&c.role, Known::Unknown(r) if r == "studio_proxy"))
}

/// Refuses a source's preview proxy among the materials a post shows (§5.5): `CONFLICT
/// proxy_not_postable {index}`, `index` the post's (or medium's) place in its call.
pub(crate) async fn refuse_proxies(
    r: &mut dyn crate::ports::TenantRepos,
    ids: impl IntoIterator<Item = MaterialId>,
    index: usize,
) -> Result<(), AppError> {
    for id in ids {
        if r.studio_materials()
            .get_material(id)
            .await?
            .is_some_and(|m| is_proxy(&m))
        {
            return Err(refused("proxy_not_postable", json!({"index": index})));
        }
    }
    Ok(())
}

/// [`refuse_proxies`] for the stored files a piece names: a file is a proxy when its material is.
pub(crate) async fn refuse_proxy_files(
    r: &mut dyn crate::ports::TenantRepos,
    files: impl IntoIterator<Item = FileId>,
    index: usize,
) -> Result<(), AppError> {
    for id in files {
        if r.studio_materials()
            .material_by_file(id)
            .await?
            .is_some_and(|m| is_proxy(&m))
        {
            return Err(refused("proxy_not_postable", json!({"index": index})));
        }
    }
    Ok(())
}

/// Whether `m` is a studio render of a document (a cut, a still or a cover).
pub(crate) fn render_of(m: &Material) -> Option<&StudioRender> {
    m.composition
        .as_ref()
        .filter(|c| matches!(&c.role, Known::Unknown(r) if STUDIO_ROLES.contains(&r.as_str())))
        .and_then(|c| c.studio.as_ref())
}

/// What a cut shows before it plays.
pub(crate) enum Cover {
    Picture(MaterialId, FileId),
    /// Milliseconds from the cut's start.
    At(u32),
}

/// The cover the edit behind `cut` chose: the picture registered for the cut's format while it is
/// the one the edit still names, else the still or the moment of the video the edit names. `None`:
/// `cut` is no cut of the studio, or its edit chose none.
pub(crate) async fn cover_of(
    r: &mut dyn crate::ports::TenantRepos,
    cut: &Material,
) -> Result<Option<Cover>, AppError> {
    let Some(render) = render_of(cut).filter(|s| s.item.is_none()) else {
        return Ok(None);
    };
    let (edit_id, aspect) = (render.edit_id, render.aspect.as_ref().and_then(|a| a.get()));
    let Some(record) = r.studio_edits().edit(edit_id).await? else {
        return Ok(None);
    };
    let Some(p) = r.studio_projects().get_project(record.project_id).await? else {
        return Ok(None);
    };
    let loaded = super::load(r, &p).await?;
    let merged = record.document.merged(&loaded.media);
    let current = merged.fingerprints();
    if let Some(a) = aspect {
        let key = format!("cover:{}", a.key());
        if let Some(x) = record.document.renders.get(&key)
            && (x.by == Maker::Person || current.get(&key) == Some(&x.fingerprint))
            && let Some(m) = r.studio_materials().get_material(x.material_id).await?
            && m.erased_at.is_none()
        {
            return Ok(Some(Cover::Picture(m.id, m.file_id)));
        }
    }
    Ok(match &merged.cover {
        Some(CoverRef::Still { material_id }) => r
            .studio_materials()
            .get_material(*material_id)
            .await?
            .filter(|m| m.erased_at.is_none())
            .map(|m| Cover::Picture(m.id, m.file_id)),
        Some(CoverRef::Frame { item, at_ms }) => {
            let before: u32 = merged
                .items
                .iter()
                .take_while(|i| i.id != *item)
                .map(|i| i.length_ms())
                .sum();
            Some(Cover::At(before.saturating_add(*at_ms)))
        }
        None => None,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderInput {
    pub project_id: Uuid,
    pub claim_token: String,
    pub request_key: String,
    pub kind: RenderKind,
    #[serde(default)]
    pub aspect: Option<Aspect>,
    /// A still's photo item.
    #[serde(default)]
    pub item: Option<ItemId>,
    /// The edit revision a cut or still was rendered from.
    #[serde(default)]
    pub edit_revision: Option<u64>,
    /// A proxy's source.
    #[serde(default)]
    pub source_material_id: Option<MaterialId>,
    pub file_id: FileId,
    #[serde(default)]
    pub run_id: Option<StudioRunId>,
}

/// The material a registration made, as its answer says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderMaterial {
    pub material_id: MaterialId,
    pub mime: String,
    pub ai_generated: bool,
    /// The same bytes were already this production's render: that material is answered.
    pub reused: bool,
}

/// `content.render_add`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderAddOut {
    pub material: RenderMaterial,
    /// Its key's fingerprint is the merged view's current one (a proxy: always).
    pub fresh: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// The formats whose render is stale or missing after it.
    pub stale_aspects: Vec<Aspect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<gates::Released>,
}

fn invalid(field: &str, reason: &str) -> AppError {
    AppError::validation(
        format!("{field}: {reason}"),
        json!({"field": field, "reason": reason}),
    )
}

/// `CONFLICT render_mismatch {cause}`.
fn mismatch(cause: &str) -> AppError {
    refused("render_mismatch", json!({"cause": cause}))
}

/// The input's shape (§5.1): what each kind needs.
fn shaped(i: &RenderInput) -> Result<(), AppError> {
    match i.kind {
        RenderKind::Cut => {
            i.aspect.ok_or_else(|| invalid("aspect", "required"))?;
            i.edit_revision
                .ok_or_else(|| invalid("edit_revision", "required"))?;
        }
        RenderKind::Still => {
            i.aspect.ok_or_else(|| invalid("aspect", "required"))?;
            i.item.as_ref().ok_or_else(|| invalid("item", "required"))?;
            i.edit_revision
                .ok_or_else(|| invalid("edit_revision", "required"))?;
        }
        RenderKind::Cover => {
            i.aspect.ok_or_else(|| invalid("aspect", "required"))?;
        }
        RenderKind::Proxy => {
            i.source_material_id
                .ok_or_else(|| invalid("source_material_id", "required"))?;
        }
    }
    Ok(())
}

/// The render key of a registration (§4.2): `{aspect}`, `{aspect}:{item}`, `cover:{aspect}`.
fn render_key(i: &RenderInput) -> Option<String> {
    let a = i.aspect?.key();
    Some(match i.kind {
        RenderKind::Cut => a.to_owned(),
        RenderKind::Still => format!("{a}:{}", i.item.as_ref()?),
        RenderKind::Cover => format!("cover:{a}"),
        RenderKind::Proxy => return None,
    })
}

/// A proxy's short side at most (§5.5).
pub const MAX_PROXY_SHORT_SIDE: u32 = 540;
/// A proxy's bytes per minute of its length at most (§5.5).
pub const MAX_PROXY_BYTES_PER_MINUTE: u64 = 25 * 1024 * 1024;

/// The head checks of §5.2: type, aspect (within 1 %), resolution (short side ≥ 720), a cut's
/// length against its revision's, fast start; a proxy's (§5.5) short side at most 540 px and its
/// size at most 25 MiB per minute of its length.
fn check_head(
    kind: RenderKind,
    file: &StoredFile,
    head: &MediaHead,
    aspect: Option<Aspect>,
    expected_ms: Option<u64>,
) -> Result<(), AppError> {
    let mime = file.mime.trim().to_ascii_lowercase();
    let type_ok = match kind {
        RenderKind::Cut | RenderKind::Proxy => mime == "video/mp4",
        RenderKind::Still | RenderKind::Cover => {
            matches!(mime.as_str(), "image/jpeg" | "image/png")
        }
    };
    if !type_ok {
        return Err(mismatch("type"));
    }
    if let Some(a) = aspect {
        let (Some(w), Some(h)) = (head.width, head.height) else {
            return Err(mismatch("aspect"));
        };
        let (rw, rh) = a.ratio();
        // |w/h − rw/rh| ≤ 1 % of rw/rh, in integers.
        let (lhs, rhs) = (u64::from(w) * u64::from(rh), u64::from(h) * u64::from(rw));
        if lhs.abs_diff(rhs) * 100 > rhs {
            return Err(mismatch("aspect"));
        }
        if w.min(h) < 720 {
            return Err(mismatch("resolution"));
        }
    }
    if let Some(expected) = expected_ms {
        let Some(got) = head.duration_ms else {
            return Err(mismatch("duration"));
        };
        let slack = match kind {
            RenderKind::Proxy => 100,
            _ => (expected / 100).max(250),
        };
        if got.abs_diff(expected) > slack {
            return Err(mismatch("duration"));
        }
    }
    if kind == RenderKind::Proxy {
        let (Some(w), Some(h)) = (head.width, head.height) else {
            return Err(mismatch("resolution"));
        };
        if w.min(h) > MAX_PROXY_SHORT_SIDE {
            return Err(mismatch("resolution"));
        }
        let Some(ms) = head.duration_ms else {
            return Err(mismatch("duration"));
        };
        if u128::from(file.size_bytes) * 60_000
            > u128::from(MAX_PROXY_BYTES_PER_MINUTE) * u128::from(ms.max(1))
        {
            return Err(mismatch("size"));
        }
    }
    if matches!(kind, RenderKind::Cut | RenderKind::Proxy) && head.fast_start != Some(true) {
        return Err(mismatch("not_fast_start"));
    }
    Ok(())
}

/// The generator name of a model key (D12): `[a-z0-9_.-]{1,40}`, else `agent-render`.
fn generator(model_key: Option<&str>) -> String {
    let reduced: String = model_key
        .unwrap_or_default()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    if jt_studio::valid_generator(&reduced) {
        reduced
    } else {
        "agent-render".into()
    }
}

/// The job kinds whose output is generated media (§5.2).
fn generates(kind: Option<jt_studio::edit::JobKind>) -> bool {
    use jt_studio::edit::JobKind::*;
    matches!(kind, Some(VideoGen | ImageGen | ImageEdit | Voice | Music))
}

/// `content.render_add`: the claim's agent registers a file it rendered (§5). Refused by the
/// person's state as every agent write is; `CONFLICT render_revision_unknown`,
/// `aspect_not_in_production`, `item_unknown`, `render_locked`, `render_stale` (the revision's
/// key is not the merged view's any more: render it again) and `render_mismatch {cause}`.
/// Byte-identical bytes already a render of this production answer that material
/// (`reused`). Replayed by `request_key`.
pub async fn render_add(d: &Deps, ctx: &Ctx, i: RenderInput) -> Result<RenderAddOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    let agent = areas::agent(ctx)?;
    files::key(&i.request_key)?;
    shaped(&i)?;
    let payload = json!(hash_token(&files::encode(&i)?.to_string()));
    let action = format!("content.render_add:{agent}");
    // The file and its head, read under no transaction (D41: the head only, never the whole).
    let file = {
        let mut r = library::open(d, ctx, Permission::ContentWork).await?;
        if let Some(receipt) = r
            .studio()
            .request_replay(&action, &i.request_key, &payload)
            .await?
        {
            return files::decode(receipt);
        }
        r.studio()
            .get_file(i.file_id)
            .await?
            .filter(|f| f.workspace_id == ctx.workspace_id && f.deleted_at.is_none())
            .ok_or_else(|| AppError::not_found("file"))?
    };
    let head = library::head_of(d, &file).await?;
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    r.studio_control().lock_control().await?;
    // A call with the same key that ran meanwhile is answered as it was.
    if let Some(receipt) = r
        .studio()
        .request_replay(&action, &i.request_key, &payload)
        .await?
    {
        return files::decode(receipt);
    }
    let mut p = projects::load(r.as_mut(), i.project_id, None, false).await?;
    if p.archived {
        return Err(refused("area_archived", json!({})));
    }
    areas::claim(&p, ctx, &i.claim_token)?;
    let mut loaded = super::load(r.as_mut(), &p).await?;
    let record = loaded
        .record
        .take()
        .ok_or_else(|| refused("edit_missing", json!({})))?;
    let doc = &record.document;
    let merged = doc.merged(&loaded.media);
    let current = merged.fingerprints();
    loaded.record = Some(record.clone());
    let before = loaded.pipeline(&p, ctx.now);
    let key = render_key(&i);
    // The node it is the work of: a format's branch, or the source's for a proxy.
    let node = match i.aspect {
        Some(a) if i.kind != RenderKind::Proxy => format!("versions:{}", a.key()),
        _ => NodeKey::Source.key().to_owned(),
    };
    if i.kind != RenderKind::Proxy {
        gates::check(&p, &before, &node)?;
    }
    // What the registration names must be the production's, at the revision it says.
    let (revision, fingerprint, expected_ms) = match i.kind {
        RenderKind::Cut | RenderKind::Still => {
            let rev = i.edit_revision.unwrap_or_default();
            let row = r
                .studio_edits()
                .edit_log_row(record.id, rev)
                .await?
                .filter(|_| rev <= doc.revision)
                .ok_or_else(|| refused("render_revision_unknown", json!({"edit_revision": rev})))?;
            let k = key.clone().unwrap_or_default();
            let Some(fp) = row.fingerprints.get(&k).cloned() else {
                let aspect_known = i
                    .aspect
                    .is_some_and(|a| row.fingerprints.contains_key(a.key()));
                return Err(if aspect_known {
                    refused("item_unknown", json!({"item": i.item}))
                } else {
                    refused("aspect_not_in_production", json!({"aspect": i.aspect}))
                });
            };
            if current.get(&k) != Some(&fp) {
                return Err(refused(
                    "render_stale",
                    json!({"aspect": i.aspect, "edit_revision": rev, "current_revision": doc.revision}),
                ));
            }
            let expected = (i.kind == RenderKind::Cut).then_some(row.duration_ms);
            (Some(rev), Some(fp), expected)
        }
        RenderKind::Cover => {
            let a = i.aspect.expect("a cover names its aspect");
            if !merged.aspects.contains(&a) {
                return Err(refused("aspect_not_in_production", json!({"aspect": a})));
            }
            let k = key.clone().unwrap_or_default();
            (Some(doc.revision), current.get(&k).cloned(), None)
        }
        RenderKind::Proxy => {
            let src = i.source_material_id.expect("a proxy names its source");
            if loaded.media.medium(src) != Some(Medium::Video)
                || doc.proxies.values().any(|x| *x == src)
            {
                return Err(refused(
                    "material_not_in_area",
                    json!({"source_material_id": src}),
                ));
            }
            let expected = doc.sources.get(&src).and_then(|f| f.duration_ms);
            (None, None, expected)
        }
    };
    if let Some(k) = &key
        && doc.renders.get(k).is_some_and(|x| x.by == Maker::Person)
    {
        return Err(refused("render_locked", json!({"key": k})));
    }
    check_head(
        i.kind,
        &file,
        &head,
        i.aspect.filter(|_| i.kind != RenderKind::Proxy),
        expected_ms,
    )?;
    // The materials it shows, from the merged view (§5.2): a cut the live clips and a still
    // cover; a still its item's pick; a cover its frame's clip or its still; a proxy its source.
    let mut sources: Vec<MaterialId> = Vec::new();
    match i.kind {
        RenderKind::Cut => {
            sources.extend(merged.items.iter().filter_map(|it| it.shows()));
            if let Some(CoverRef::Still { material_id }) = &merged.cover {
                sources.push(*material_id);
            }
        }
        RenderKind::Still => {
            let item = i.item.as_ref().and_then(|id| merged.item(id));
            sources.extend(item.and_then(|it| it.shows()));
        }
        RenderKind::Cover => match &merged.cover {
            Some(CoverRef::Frame { item, .. }) => {
                sources.extend(merged.item(item).and_then(|it| it.shows()));
            }
            Some(CoverRef::Still { material_id }) => sources.push(*material_id),
            // No cover chosen in the edit: the image stands for the whole cut.
            None => sources.extend(merged.items.iter().filter_map(|it| it.shows())),
        },
        RenderKind::Proxy => sources.extend(i.source_material_id),
    }
    let mut seen = BTreeSet::new();
    sources.retain(|m| seen.insert(*m));
    if sources.is_empty() {
        return Err(refused("render_mismatch", json!({"cause": "no_source"})));
    }
    // The same bytes already a material: this production's render is answered; anything else
    // is refused, as `studio.post_render` and `studio.material_add` refuse it.
    let existing = match r.studio_materials().material_by_file(file.id).await? {
        Some(m) => Some(m),
        None => {
            r.studio_materials()
                .material_by_sha256(&file.sha256)
                .await?
        }
    };
    let (material, reused) = match existing {
        Some(m)
            if m.erased_at.is_none()
                && (render_of(&m).is_some_and(|s| s.edit_id == record.id)
                    || (is_proxy(&m) && i.kind == RenderKind::Proxy)) =>
        {
            (m, true)
        }
        Some(m) => {
            return Err(AppError {
                details: json!({"reason": "duplicate_material_file", "material_id": m.id}),
                ..library::conflict("duplicate_material_file")
            });
        }
        None => (
            new_material(
                d,
                ctx,
                r.as_mut(),
                &i,
                &file,
                &loaded,
                &sources,
                revision,
                fingerprint.clone(),
                record.id,
                // The current attempt began with the last delivery, if any.
                p.packages.last().map(|k| k.delivered_at),
            )
            .await?,
            false,
        ),
    };
    // The document keeps the registration (a bookkeeping revision: no field of the edit moves).
    let mut record = record;
    match (i.kind, &key) {
        (RenderKind::Proxy, _) => {
            record.document.proxies.insert(
                i.source_material_id.expect("a proxy names its source"),
                material.id,
            );
        }
        (_, Some(k)) => {
            record.document.renders.insert(
                k.clone(),
                RenderRef {
                    material_id: material.id,
                    edit_revision: revision.unwrap_or(record.document.revision),
                    fingerprint: fingerprint.clone().unwrap_or_default(),
                    by: Maker::Agent,
                },
            );
        }
        _ => {}
    }
    let record = store_bookkeeping(
        r.as_mut(),
        ctx,
        record,
        &loaded.media,
        json!({"op": "render_add", "kind": i.kind, "key": key, "material_id": material.id,
               "source_material_id": i.source_material_id, "edit_revision": revision}),
    )
    .await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "content.render.added",
            "studio_material",
            material.id,
            json!({"material_id": material.id, "project_id": p.id, "edit_id": record.id,
                   "kind": i.kind, "key": key, "edit_revision": revision, "reused": reused,
                   "ai_generated": material.is_ai(), "run_id": i.run_id}),
        )?)
        .await?;
    // The area: the lease starts again; a version answers the requests at its branch; the
    // render that leaves every format fresh completes the branches (§7.5).
    if let Some(c) = &mut p.claim {
        c.lease_until = ctx.now + AREA_LEASE;
    }
    loaded.record = Some(record.clone());
    let after = loaded.pipeline(&p, ctx.now);
    let mut released = None;
    if i.kind != RenderKind::Proxy {
        gates::answer(&mut p, &after, std::slice::from_ref(&node), ctx.now);
        let branches: Vec<String> = after
            .nodes
            .iter()
            .filter(|n| n.key == NodeKey::Versions)
            .map(|n| n.id.clone())
            .collect();
        let all = !branches.is_empty()
            && branches
                .iter()
                .all(|b| after.node(b).is_some_and(|n| n.complete));
        let were = branches
            .iter()
            .all(|b| before.node(b).is_some_and(|n| n.complete));
        if all && !were {
            released = gates::completed(&mut p, &after, &branches, ctx.now);
        }
    }
    projects::save(r.as_mut(), ctx, p, "content.area.render").await?;
    let fresh_now = record.document.merged(&loaded.media).fingerprints();
    let stale: Vec<String> = record.document.stale_renders(&fresh_now);
    let mut stale_aspects = super::edit::aspects_of(&stale);
    // A format with no cut (video) yet is due too.
    if record.document.kind == StudioKind::Video {
        for a in &merged.aspects {
            if !record.document.renders.contains_key(a.key()) && !stale_aspects.contains(a) {
                stale_aspects.push(*a);
            }
        }
    }
    let out = RenderAddOut {
        material: RenderMaterial {
            material_id: material.id,
            mime: material.mime.clone(),
            ai_generated: material.is_ai(),
            reused,
        },
        fresh: true,
        fingerprint,
        stale_aspects,
        released,
    };
    r.studio()
        .request_receipt(&action, &i.request_key, &payload, &files::encode(&out)?)
        .await?;
    r.commit().await?;
    Ok(out)
}

/// The render's material (§5.2): a composition of `sources`, its binding, people, `depicts` and
/// share from them; AI-generated when anything it shows was generated (see the rule inside).
#[allow(clippy::too_many_arguments)]
async fn new_material(
    d: &Deps,
    ctx: &Ctx,
    r: &mut dyn crate::ports::TenantRepos,
    i: &RenderInput,
    file: &StoredFile,
    loaded: &super::Loaded,
    sources: &[MaterialId],
    revision: Option<u64>,
    fingerprint: Option<String>,
    edit_id: jt_studio::EditId,
    attempt: Option<time::OffsetDateTime>,
) -> Result<Material, AppError> {
    let mut shown = Vec::new();
    for id in sources {
        shown.push(projects::material(r, *id).await?);
    }
    let derived = render::derive(&shown, None)?;
    // Anything the render shows that was generated makes it AI-generated (§5.2, D12); when in
    // doubt, it is. (1) A source (a clip, a pick, a still cover) that is among the outputs of a
    // generation run, done or running, of any attempt (a source filed as AI is `derived.ai`).
    // (2) A generation run at a document node the render shows (`edit`, `voice`, `cover` for a
    // cut; `image` for a still; `cover`, `edit`, `image` for a cover image), done or running, of
    // the current attempt (begun after the last delivery), that names no outputs (a `voice` run
    // whatever it names), while that node's part of the merged document still has a value. (3)
    // below: the document's own word. A proxy re-encodes its source only.
    let merged = loaded.merged();
    let shows_part = |node: NodeKey| {
        let Some(m) = merged.as_ref() else {
            return false;
        };
        match node {
            NodeKey::Edit | NodeKey::Image => !m.items.is_empty(),
            NodeKey::Voice => {
                m.voice.is_some()
                    || m.music
                        .as_ref()
                        .is_some_and(|x| x.source != jt_studio::edit::MusicSource::Absent)
            }
            NodeKey::Cover => m.cover.is_some(),
            _ => false,
        }
    };
    let shown_nodes: &[NodeKey] = match i.kind {
        RenderKind::Cut => &[NodeKey::Edit, NodeKey::Voice, NodeKey::Cover],
        RenderKind::Still => &[NodeKey::Image],
        RenderKind::Cover => &[NodeKey::Cover, NodeKey::Edit, NodeKey::Image],
        RenderKind::Proxy => &[],
    };
    let carried = |run: &&crate::ports::studio_runs::RunRow| {
        let live = matches!(run.status, RunStatus::Done | RunStatus::Running);
        let made_a_source = run.outputs.material_ids.iter().any(|m| sources.contains(m));
        // What a run at `voice` makes (the narration, a track) is never one of the render's
        // sources, so its outputs say nothing; elsewhere an output may be a source, and (1)
        // judges it.
        let made_a_part = (run.node == NodeKey::Voice || run.outputs.material_ids.is_empty())
            && shown_nodes.contains(&run.node)
            && attempt.is_none_or(|since| run.started_at >= since)
            && shows_part(run.node);
        live && generates(run.job_kind) && (made_a_source || made_a_part)
    };
    let run = (i.kind != RenderKind::Proxy)
        .then(|| loaded.runs.iter().find(carried))
        .flatten();
    // (3) The document itself says a cut carries generated sound: a narration voiced by a
    // model, or generated music; no run is needed.
    let sound_model = (i.kind == RenderKind::Cut)
        .then_some(merged.as_ref())
        .flatten()
        .and_then(|m| {
            let voiced = m.voice.as_ref().and_then(|v| v.model_key.clone());
            let music = m.music.as_ref().and_then(|x| {
                (x.source == jt_studio::edit::MusicSource::Generated || x.model_key.is_some())
                    .then(|| x.model_key.clone().unwrap_or_default())
            });
            voiced.or(music)
        });
    let origin = if derived.ai || run.is_some() || sound_model.is_some() {
        let key = run
            .and_then(|x| x.model_key.clone())
            .or(sound_model.filter(|k| !k.is_empty()));
        Origin::AiGenerated {
            generator: generator(key.as_deref()),
        }
    } else {
        Origin::Real
    };
    let key = render_key(i);
    let frame = key
        .as_deref()
        .and_then(|k| k.strip_prefix("cover:").or(Some(k)))
        .and_then(|k| k.split(':').next())
        .unwrap_or("proxy")
        .to_owned();
    let title: String = format!("{} {}", i.kind.role(), key.as_deref().unwrap_or("proxy"))
        .chars()
        .take(MAX_MATERIAL_TITLE_CHARS)
        .collect();
    let mut material = Material {
        id: MaterialId(d.ids.uuid()),
        workspace_id: ctx.workspace_id,
        file_id: file.id,
        mime: file.mime.clone(),
        title,
        origin,
        binding: derived.binding,
        freed: derived.freed,
        share: derived.share,
        tags: derived.tags,
        tags_reviewed_by: None,
        people: derived.people,
        captured_at: None,
        created_by: ctx.actor.clone(),
        revision: 1,
        created_at: ctx.now,
        erased_at: None,
        upload_for: None,
        composition: Some(Composition {
            renderer: "agent".into(),
            role: Known::Unknown(i.kind.role().into()),
            variant: frame.clone(),
            frame: Known::Unknown(frame),
            sources: sources.to_vec(),
            logo: None,
            studio: Some(StudioRender {
                edit_id,
                edit_revision: revision,
                aspect: i.aspect.map(Known::Is),
                item: i.item.clone(),
                fingerprint,
            }),
            unknown: Default::default(),
        }),
        rights: jt_studio::UsageRights::of_sources(&shown),
        reference: None,
        brand_logo: false,
        kept_for: None,
        unknown: Default::default(),
    };
    if material.validate().is_err() {
        // A permission the composition cannot carry as its sources' (an agent's share of an AI
        // image that now names a person): a person decides it.
        material.share = None;
    }
    material.validate().map_err(library::invalid)?;
    if !material.people.is_empty() {
        r.people().lock_workspace().await?;
        library::check_people(r, material.people.iter().copied()).await?;
    }
    r.studio_materials()
        .insert_material(material.clone())
        .await?;
    // Created analysed: it shows what its analysed sources show, and no agent analyses it again.
    let mut rows = Vec::new();
    for id in sources {
        rows.push(r.studio_materials().get_intelligence(*id).await?);
    }
    r.studio_materials()
        .save_intelligence(library::composed_record(&material, &rows, ctx.now))
        .await?;
    Ok(material)
}

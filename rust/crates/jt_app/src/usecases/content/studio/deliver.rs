//! What the studio adds to `content.area_deliver` (design 2026-11-29 "İçerik üretim stüdyosu"
//! §5.3, §5.5, §7.3, §10.3, D38, D42, D43): refusals that name what to fix and are not counted as
//! refused deliveries (the agent fixes them as it would a malformed request), and the words a
//! studio render carries for the truth check.
use serde_json::json;

use jt_studio::edit::{Aspect, Maker};
use jt_studio::{MaterialId, PostFormat};

use crate::{
    error::AppError,
    ports::{
        TenantRepos,
        production_projects::{PackageVersion, ProductionProject},
    },
};

use super::{Loaded, gates, nodes, refused, renders};

/// The production's aspect a post format takes first, for `render_missing`.
fn aspect_for(format: PostFormat, aspects: &[Aspect]) -> Option<Aspect> {
    aspects
        .iter()
        .copied()
        .find(|a| nodes::aspect_fits(format, *a))
}

/// Refuses delivering `versions` of `p` (§10.3), in order: a proxy as a post medium
/// (`proxy_not_postable`, every production); the person's state (`request_unanswered`,
/// `node_awaits_person`); a person-edited caption that is not every version's text
/// (`caption_locked`); and, for a production with an edit, an open conflict
/// (`edit_conflict_open`), a version showing no render of it (`render_missing`), a render of
/// an aspect its format does not take (`aspect_not_for_format`) or one that is not fresh
/// (`render_stale`). A production without an edit document delivers as before.
pub(crate) async fn check(
    r: &mut dyn TenantRepos,
    p: &ProductionProject,
    loaded: &Loaded,
    versions: &[PackageVersion],
    now: time::OffsetDateTime,
) -> Result<(), AppError> {
    // Every material each version shows, read once.
    let mut shown: Vec<Vec<crate::ports::materials::Material>> = Vec::new();
    for v in versions {
        let mut ms = Vec::new();
        for id in &v.material_ids {
            if let Some(m) = r.studio_materials().get_material(*id).await? {
                ms.push(m);
            }
        }
        shown.push(ms);
    }
    for (index, ms) in shown.iter().enumerate() {
        if ms.iter().any(renders::is_proxy) {
            return Err(refused("proxy_not_postable", json!({"index": index})));
        }
    }
    let pipeline = loaded.pipeline(p, now);
    gates::check_delivery(p, &pipeline)?;
    // A caption the person wrote (step 12) is what goes out (D37).
    if let Some(text) = p
        .steps
        .iter()
        .find(|s| s.step == 12 && s.edited.is_some())
        .and_then(|s| s.text.as_deref())
        && let Some(index) = versions.iter().position(|v| v.text.trim() != text.trim())
    {
        return Err(refused(
            "caption_locked",
            json!({"index": index, "text": text}),
        ));
    }
    let Some(record) = loaded.record.as_ref().filter(|r| r.document.base.is_some()) else {
        return Ok(());
    };
    let doc = &record.document;
    let conflicts = doc.conflicts().len();
    if conflicts > 0 {
        return Err(refused("edit_conflict_open", json!({"count": conflicts})));
    }
    let merged = doc.merged(&loaded.media);
    let current = merged.fingerprints();
    for (index, (v, ms)) in versions.iter().zip(&shown).enumerate() {
        let renders: Vec<(MaterialId, Option<Aspect>, String)> = ms
            .iter()
            .filter_map(|m| {
                let s = renders::render_of(m).filter(|s| s.edit_id == record.id)?;
                let role = m.composition.as_ref().map(|c| &c.role);
                let is_cover = matches!(role, Some(jt_studio::compose::Known::Unknown(r)) if r == "studio_cover");
                if is_cover {
                    return None;
                }
                let aspect = s.aspect.as_ref().and_then(|a| a.get());
                let key = match (&aspect, &s.item) {
                    (Some(a), Some(item)) => format!("{}:{item}", a.key()),
                    (Some(a), None) => a.key().to_owned(),
                    _ => String::new(),
                };
                Some((m.id, aspect, key))
            })
            .collect();
        // The person's own file for a format is a render too (§7.4).
        let person_render = |id: MaterialId| {
            doc.renders
                .values()
                .any(|x| x.material_id == id && x.by == Maker::Person)
        };
        if renders.is_empty() && !v.material_ids.iter().any(|id| person_render(*id)) {
            return Err(refused(
                "render_missing",
                json!({"index": index, "aspect": aspect_for(v.format, &merged.aspects),
                       "edit_revision": null, "current_revision": doc.revision}),
            ));
        }
        for (id, aspect, key) in &renders {
            let Some(a) = aspect else {
                return Err(refused(
                    "render_stale",
                    json!({"index": index, "aspect": null, "edit_revision": null,
                           "current_revision": doc.revision}),
                ));
            };
            if !nodes::aspect_fits(v.format, *a) {
                return Err(refused(
                    "aspect_not_for_format",
                    json!({"index": index, "format": v.format, "aspect": a}),
                ));
            }
            let registered = doc.renders.get(key);
            let fresh = registered.is_some_and(|x| {
                x.material_id == *id
                    && (x.by == Maker::Person || current.get(key) == Some(&x.fingerprint))
            });
            if !fresh {
                return Err(refused(
                    "render_stale",
                    json!({"index": index, "aspect": a,
                           "edit_revision": registered.map(|x| x.edit_revision),
                           "current_revision": doc.revision}),
                ));
            }
        }
    }
    Ok(())
}

/// The words a studio render of `p`'s edit carries (D38): the merged view's captions, overlays
/// and narration, for the truth check of a version that shows one. `None`: no edit.
pub(crate) fn texts(loaded: &Loaded) -> Option<(jt_studio::EditId, Vec<String>)> {
    let record = loaded.record.as_ref()?;
    let merged = record.document.merged(&loaded.media);
    let mut out: Vec<String> = merged.captions.iter().map(|c| c.text.clone()).collect();
    out.extend(merged.overlays.iter().map(|o| o.text.clone()));
    out.extend(merged.voice.iter().map(|v| v.text.clone()));
    Some((record.id, out))
}

//! A person's erasure in the materials library (spec §9.2): in the erasure's transaction, every
//! material that shows the person is redacted, and every olay naming the person as its client
//! keeps only the organization. The caller deletes the redacted materials' bytes after commit.
use crate::usecases::materials;
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        materials::{Olay, OlayClient},
    },
    usecases::{
        Deps,
        content::pending::{self, Left},
        ledger_entry, modules, own_fields,
    },
};
use jt_inbox::PersonId;
use jt_studio::FileId;
use serde_json::json;
use uuid::Uuid;

/// The most merges followed from a linked person to the one erased.
const MAX_MERGE_HOPS: usize = 32;

/// Whether `linked` is `person` or was merged into it (directly or through others): erasing a
/// person erases what was merged into them.
async fn erased_with(
    r: &mut dyn TenantRepos,
    linked: Uuid,
    person: PersonId,
) -> Result<bool, AppError> {
    let mut id = PersonId(linked);
    for _ in 0..MAX_MERGE_HOPS {
        if id == person {
            return Ok(true);
        }
        match r.people().get(id).await?.and_then(|p| p.merged_into) {
            Some(next) => id = next,
            None => return Ok(false),
        }
    }
    Ok(false)
}

/// Redacts the materials that show `person` and unlinks the olays naming them, under the Studio
/// control lock, in the caller's transaction; the files of the materials redacted now, whose bytes
/// the caller deletes once it has committed. Idempotent: an erased material or an unlinked olay is
/// left as it is. A redacted file a person attached for a post no longer holds its content: it
/// leaves the pending lists, and a content left with nothing to wait for goes back to its agent.
pub(crate) async fn erase_person(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    person: PersonId,
) -> Result<Vec<FileId>, AppError> {
    r.studio_control().lock_control().await?;
    let mut files = Vec::new();
    for listed in r.studio_materials().list_materials().await? {
        // Redacting one source can also invalidate its derivatives. Re-read before using the
        // revision so those cascades do not conflict with this iteration's initial snapshot.
        let Some(m) = r.studio_materials().get_material(listed.id).await? else {
            continue;
        };
        if m.erased_at.is_some() {
            continue;
        }
        let mut shows = false;
        for p in &m.people {
            if erased_with(r, *p, person).await? {
                shows = true;
                break;
            }
        }
        if !shows {
            continue;
        }
        let erased = m.redacted(ctx.now);
        r.studio_materials()
            .update_material(erased.clone(), m.revision)
            .await?;
        r.studio_materials().delete_intelligence(m.id).await?;
        own_fields::forget(r, modules::MATERIALS, m.id.as_uuid()).await?;
        files.extend(
            materials::library::invalidate_material_productions(r, m.id, ctx.now, true).await?,
        );
        r.ledger()
            .append(ledger_entry(
                ctx,
                "studio.material.erased",
                "studio_material",
                erased.id,
                json!({"file_id":erased.file_id,"reason":"person_erased"}),
            )?)
            .await?;
        pending::left(d, r, ctx, &erased, Left::Erased).await?;
        files.push(erased.file_id);
    }
    for o in r.studio_materials().list_olays().await? {
        let Some(linked) = o.client.as_ref().and_then(|c| c.person_id) else {
            continue;
        };
        if !erased_with(r, linked, person).await? {
            continue;
        }
        let organization = o.client.as_ref().and_then(|c| c.organization.clone());
        let revision = o
            .revision
            .checked_add(1)
            .ok_or_else(|| AppError::conflict("revision overflow"))?;
        let unlinked = Olay {
            client: organization.map(|organization| OlayClient {
                person_id: None,
                organization: Some(organization),
            }),
            revision,
            ..o.clone()
        };
        r.studio_materials()
            .update_olay(unlinked.clone(), o.revision)
            .await?;
        r.ledger()
            .append(ledger_entry(
                ctx,
                "studio.olay.updated",
                "studio_olay",
                unlinked.id,
                json!({"olay_id":unlinked.id,"fields":["client"],"reason":"person_erased",
                    "revision":unlinked.revision}),
            )?)
            .await?;
    }
    Ok(files)
}

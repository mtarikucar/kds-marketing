//! The permission behind a material (`studio.material_rights`): who gave it, for what, in which
//! words or on which paper, and until when. An agent that reads a customer's "olur" in a
//! conversation records it here; whether the file may be posted stays the share permission, a
//! person's decision for whatever shows one ([`super::material_permission`]). Once its last day
//! has passed nothing may use the file, and the workspace is told beforehand
//! ([`mail_ending`], [`jt_studio::RIGHTS_WARNING_DAYS`]).
use super::{invalid, is_agent, items, open, refused};
use crate::usecases::plural;
use crate::usecases::{materials, social};
use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::materials::{Material, MaterialId},
    usecases::{Deps, inbox::notices::recipients, ledger_entry, modules},
};
use jt_studio::{FileId, UsageRights, day_words, istanbul_day};
use jt_tenancy::WorkspaceId;
use serde::Deserialize;
use serde_json::json;
use std::fmt::Write as _;
use time::{Date, OffsetDateTime};

/// `studio.material_rights`'s input: the whole record; without `given_by` it is taken back.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialRightsInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
    #[serde(default)]
    pub given_by: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub said: Option<String>,
    /// A PDF or picture stored with `studio.file_upload`.
    #[serde(default)]
    pub document: Option<FileId>,
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub until: Option<Date>,
}

fn words(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Records the permission behind a material, or takes the record back. An agent writes only where
/// no person has (`CONFLICT` `set_by_person`): a signed paper's terms are not an agent's to widen.
pub async fn material_rights(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialRightsInput,
) -> Result<Material, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_rights",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let mut m = items::next(items::live(r.as_mut(), i.material_id, i.expected_revision).await?)?;
    if is_agent(ctx)
        && m.rights
            .as_ref()
            .is_some_and(|held| matches!(held.by, jt_ledger::Actor::Human { .. }))
    {
        return Err(materials::library::conflict("set_by_person"));
    }
    let (scope, said) = (words(i.scope), words(i.said));
    m.rights = match words(i.given_by) {
        None => {
            if scope.is_some() || said.is_some() || i.document.is_some() || i.until.is_some() {
                return Err(refused(
                    "given_by",
                    "required",
                    "who gave the permission is always named",
                ));
            }
            None
        }
        Some(given_by) => {
            if let Some(id) = i.document {
                let file = items::stored_file(r.as_mut(), ctx, id).await?;
                if !(file.mime == "application/pdf" || file.mime.starts_with("image/")) {
                    return Err(refused("document", "type", "a PDF or a picture"));
                }
            }
            Some(UsageRights {
                given_by,
                scope,
                said,
                document: i.document,
                until: i.until,
                by: ctx.actor.clone(),
                at: ctx.now,
                warned: m
                    .rights
                    .as_ref()
                    .and_then(|held| held.warned)
                    .filter(|w| Some(*w) == i.until),
            })
        }
    };
    m.validate().map_err(invalid)?;
    r.studio_materials()
        .update_material(m.clone(), i.expected_revision)
        .await?;
    // Never the words: they are a customer's.
    items::append(
        r.as_mut(),
        ctx,
        "studio.material.rights_set",
        &m,
        json!({"rights": m.rights.is_some(),
            "document": m.rights.as_ref().is_some_and(|x| x.document.is_some()),
            "until": m.rights.as_ref().and_then(|x| x.until).map(|d| d.to_string())}),
    )
    .await?;
    r.commit().await?;
    Ok(m)
}

/// Keeps the permission a customer gave with the file they sent; one a person recorded stays.
pub(crate) async fn keep_given_rights(
    r: &mut dyn crate::ports::TenantRepos,
    ctx: &Ctx,
    id: MaterialId,
    rights: UsageRights,
) -> Result<(), AppError> {
    let held = items::load(r, id).await?;
    if held
        .rights
        .as_ref()
        .is_some_and(|x| matches!(x.by, jt_ledger::Actor::Human { .. }))
    {
        return Ok(());
    }
    let revision = held.revision;
    let mut m = items::next(items::live(r, id, revision).await?)?;
    m.rights = Some(rights);
    m.validate().map_err(invalid)?;
    r.studio_materials()
        .update_material(m.clone(), revision)
        .await?;
    items::append(
        r,
        ctx,
        "studio.material.rights_set",
        &m,
        json!({"rights": true, "document": false,
            "until": m.rights.as_ref().and_then(|x| x.until).map(|d| d.to_string())}),
    )
    .await
}

/// Tells the people who run the workspace of permissions that end within
/// [`jt_studio::RIGHTS_WARNING_DAYS`], once per end: `true` when an email went out.
pub(crate) async fn mail_ending(
    d: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    if d.apps.account_mailbox().is_none() {
        return Ok(false);
    }
    let today = istanbul_day(now);
    let due = |m: &Material| {
        m.erased_at.is_none() && m.rights.as_ref().is_some_and(|x| x.warning_due(today))
    };
    let mut r = d.uow.tenant(ws).await?;
    let registry = r.workspace().module_registry().await?;
    if !modules::installed_in(registry.as_ref(), modules::MATERIALS)?
        || !r.studio_materials().list_materials().await?.iter().any(due)
    {
        return Ok(false);
    }
    r.studio_control().lock_control().await?;
    let to = recipients(r.as_mut()).await?;
    if to.is_empty() {
        return Ok(false);
    }
    let mut ending: Vec<Material> = r
        .studio_materials()
        .list_materials()
        .await?
        .into_iter()
        .filter(due)
        .collect();
    ending.sort_by_key(|m| (m.rights.as_ref().and_then(|x| x.until), m.id));
    let system = Ctx {
        workspace_id: ws,
        actor: jt_ledger::Actor::System {
            component: "scheduler:studio_plan".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now,
        agent_connection_id: None,
    };
    for m in &ending {
        let mut told = items::next(m.clone())?;
        if let Some(x) = &mut told.rights {
            x.warned = x.until;
        }
        match r.studio_materials().update_material(told, m.revision).await {
            Err(e) if e.code != ErrorCode::Conflict => return Err(e),
            _ => {}
        }
    }
    r.ledger()
        .append(ledger_entry(
            &system,
            "studio.material.rights_ending",
            "workspace",
            ws,
            json!({"materials": ending.len()}),
        )?)
        .await?;
    let business = r.workspace().get().await?.business();
    r.commit().await?;

    let mut text = String::from("Files whose permission is about to end:\n\n");
    for m in ending.iter().take(30) {
        let Some((x, until)) = m.rights.as_ref().and_then(|x| Some((x, x.until?))) else {
            continue;
        };
        let title = if m.title.trim().is_empty() {
            "Untitled file"
        } else {
            m.title.trim()
        };
        let _ = writeln!(text, "• {title}: {} ({})", day_words(until), x.given_by);
    }
    text.push_str(
        "\nAfter these days the files are not used in new posts. If you extended a permission, write its new date on the file.\n",
    );
    if let Some(base) = d.apps.public_base_url() {
        let _ = writeln!(
            text,
            "\nMaterial library: {}/materials",
            base.as_str().trim_end_matches('/')
        );
    }
    let subject = format!(
        "{business}: permission is ending for {}",
        plural(ending.len(), "file")
    );
    Ok(
        social::weekly_report::mail_all(d, ws, to, (&subject, &text), &format!("rights.{today}"))
            .await,
    )
}

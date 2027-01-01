//! The versions of Jeeta's own modules: a change to what one module does is a version of it, and
//! the module goes back to the one before alone, without a new program and without the others.
//!
//! [`RELEASES`] lists them; the code of a module asks `on` whether a version is in force and
//! does what it did before when it is not. In force is the newest version, or the earlier one the
//! business chose or the showcase's reviewer holds the module at, whichever is lowest. Going back
//! touches no record (`usecases::records` does that), so what a newer version writes has to be
//! readable by the one before; a version that cannot promise it says why in `settled`.
use super::{Deps, ledger_entry, modules, showcase};
use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{ModuleHold, TenantRepos},
};
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

/// One version of a module after the first. The first is the module as it stood on 1 January 2027.
pub struct Release {
    pub module: &'static str,
    pub version: u32,
    /// The day it came out, `YYYY-MM-DD`.
    pub day: &'static str,
    pub name: &'static str,
    /// What is different, for whoever uses the module.
    pub what: &'static str,
    /// Once set, the module cannot go back to before this version, and the code from before goes.
    pub settled: Option<Settled>,
}
pub struct Settled {
    /// At least 30 days after the version came out, `YYYY-MM-DD`.
    pub day: &'static str,
    pub why: &'static str,
}

/// Every version, each module's in order.
pub const RELEASES: &[Release] = &[Release {
    module: modules::CONTENT,
    version: 2,
    day: "2027-01-01",
    name: "Everything to put right, at once",
    what: "A delivery that is turned down names everything to put right in one answer. Before, it named the first thing only.",
    settled: None,
}];

fn releases(module: &str) -> impl Iterator<Item = &'static Release> {
    RELEASES.iter().filter(move |r| r.module == module)
}
fn newest(module: &str) -> u32 {
    releases(module).map(|r| r.version).max().unwrap_or(1)
}
/// The lowest version the module can still be at.
fn lowest(module: &str) -> u32 {
    let settled = releases(module).filter(|r| r.settled.is_some());
    settled.map(|r| r.version).max().unwrap_or(1)
}

/// What the reviewer holds `module` at here: what they said for this business goes before what
/// they said for everywhere.
fn held<'a>(holds: &'a [ModuleHold], module: &str) -> Option<&'a ModuleHold> {
    let of = || holds.iter().filter(|h| h.module_id == module);
    of().find(|h| h.for_workspace_id.is_some())
        .or_else(|| of().next())
}

fn in_force(module: &str, chosen: Option<u32>, held: Option<&ModuleHold>) -> u32 {
    let newest = newest(module);
    newest
        .min(chosen.unwrap_or(newest))
        .min(held.map_or(newest, |h| h.version))
        .max(lowest(module))
}

/// What was said here about `module`: the version this business chose, and the reviewer's hold.
async fn said(
    r: &mut dyn TenantRepos,
    module: &str,
) -> Result<(Option<u32>, Option<ModuleHold>), AppError> {
    let chosen = modules::load(r).await?.versions.get(module).copied();
    let holds = r.workspace().module_holds().await?;
    Ok((chosen, held(&holds, module).cloned()))
}

/// Whether `version` of `module` is in force here.
pub(crate) async fn on(
    r: &mut dyn TenantRepos,
    module: &str,
    version: u32,
) -> Result<bool, AppError> {
    let (chosen, held) = said(r, module).await?;
    Ok(in_force(module, chosen, held.as_ref()) >= version)
}

#[derive(Debug, Serialize)]
pub struct VersionOut {
    pub version: u32,
    pub day: &'static str,
    pub name: &'static str,
    pub what: &'static str,
    /// Why the module cannot go back to before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled: Option<&'static str>,
}
/// The reviewer keeps the module from being at a newer version than this.
#[derive(Debug, Serialize)]
pub struct HeldOut {
    pub version: u32,
    pub why: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}
#[derive(Debug, Serialize)]
pub struct VersionsOut {
    pub module_id: String,
    /// The version in force here.
    pub version: u32,
    pub newest: u32,
    /// The lowest it can go back to.
    pub lowest: u32,
    /// The version this business chose to stay at.
    pub chosen: Option<u32>,
    pub held: Option<HeldOut>,
    /// The newest first; version 1 is the module as it stood before them.
    pub versions: Vec<VersionOut>,
}

fn built_in(id: &str) -> Result<(), AppError> {
    if modules::catalog().iter().any(|b| b.id == id) {
        return Ok(());
    }
    Err(AppError::not_found(
        "not one of Jeeta's own modules: a module of your own goes back with jeeta_code_undo, \
         one from the store with jeeta_showcase_keep",
    ))
}

async fn read(r: &mut dyn TenantRepos, module: &str) -> Result<VersionsOut, AppError> {
    let (chosen, held) = said(r, module).await?;
    let mut versions: Vec<VersionOut> = releases(module)
        .map(|r| VersionOut {
            version: r.version,
            day: r.day,
            name: r.name,
            what: r.what,
            settled: r.settled.as_ref().map(|s| s.why),
        })
        .collect();
    versions.reverse();
    Ok(VersionsOut {
        module_id: module.to_owned(),
        version: in_force(module, chosen, held.as_ref()),
        newest: newest(module),
        lowest: lowest(module),
        chosen,
        // A hold at the newest version lets this business try it first: it holds nothing back.
        held: held
            .filter(|h| h.version < newest(module))
            .map(|h| HeldOut {
                version: h.version,
                why: h.why,
                at: h.at,
            }),
        versions,
    })
}

/// `modules.versions`: the versions of module `id`, which one is in force here and why.
pub async fn versions(deps: &Deps, ctx: &Ctx, id: &str) -> Result<VersionsOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    built_in(id)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    read(r.as_mut(), id).await
}

fn fits(module: &str, version: u32) -> Result<(), AppError> {
    let (lowest, newest) = (lowest(module), newest(module));
    if (lowest..=newest).contains(&version) {
        return Ok(());
    }
    let settled = releases(module).find(|r| r.version > version && r.settled.is_some());
    let why = settled
        .and_then(|r| r.settled.as_ref())
        .map(|s| format!(": {}", s.why))
        .unwrap_or_default();
    Err(AppError::validation(
        format!("the module can be at version {lowest} to {newest}{why}"),
        json!({"field": "version", "lowest": lowest, "newest": newest}),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionInput {
    /// `null`: the newest, now and as new ones come. Left out, it is a mistake, not a choice.
    #[serde(deserialize_with = "Option::deserialize")]
    pub version: Option<u32>,
}
/// `modules.version_set`: this business's module `id` stays at a version, or follows the newest
/// again. No record changes.
pub async fn version_set(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    input: VersionInput,
) -> Result<VersionsOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    built_in(id)?;
    if let Some(version) = input.version {
        fits(id, version)?;
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    if r.versions.get(id).copied() != input.version {
        match input.version {
            Some(version) => r.versions.insert(id.to_owned(), version),
            None => r.versions.remove(id),
        };
        modules::save_quiet(repos.as_mut(), &r).await?;
        let said = json!({"module_id": id, "version": input.version});
        let entry = ledger_entry(ctx, "modules.version_set", "module", id, said)?;
        repos.ledger().append(entry).await?;
    }
    let out = read(repos.as_mut(), id).await?;
    repos.commit().await?;
    Ok(out)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldInput {
    /// `null`: what was said before for the same businesses goes. Left out, it is a mistake.
    #[serde(deserialize_with = "Option::deserialize")]
    pub version: Option<u32>,
    /// One business; `None`: everywhere.
    #[serde(default)]
    pub workspace_id: Option<WorkspaceId>,
    /// Required with a version; every business it holds reads it.
    #[serde(default)]
    pub reason: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct HoldOut {
    /// `None`: everywhere.
    pub workspace_id: Option<WorkspaceId>,
    #[serde(flatten)]
    pub held: HeldOut,
}
#[derive(Debug, Serialize)]
pub struct HoldsOut {
    pub module_id: String,
    pub newest: u32,
    pub holds: Vec<HoldOut>,
}
/// `modules.version_hold`: the showcase's reviewer keeps module `id` from being at a newer version
/// than this, everywhere or in one business, or lets it go on. What is said for one business goes
/// before what is said for everywhere, so a new version can be tried in a few of them first. Answers
/// every hold of the module, the newest first.
pub async fn version_hold(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    input: HoldInput,
) -> Result<HoldsOut, AppError> {
    if !showcase::reviews_here(deps, ctx).await? {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "only the showcase's reviewer holds a module in other businesses; for this \
                      one use the step modules.version_set"
                .into(),
            details: json!({"reason": "not_a_reviewer"}),
        });
    }
    super::knowledge::person(ctx)?;
    built_in(id)?;
    let mut platform = deps.uow.platform().await?;
    if let Some(ws) = input.workspace_id
        && platform.workspace_get(ws).await?.is_none()
    {
        return Err(AppError::not_found("no such business"));
    }
    match input.version {
        Some(version) => {
            fits(id, version)?;
            let why = input.reason.as_deref().unwrap_or("");
            let why = showcase::text("reason", why, 500, true)?;
            platform
                .module_hold(&ModuleHold {
                    module_id: id.to_owned(),
                    for_workspace_id: input.workspace_id,
                    version,
                    why,
                    at: ctx.now,
                })
                .await?;
        }
        None => platform.module_unhold(id, input.workspace_id).await?,
    }
    let said =
        json!({"module_id": id, "version": input.version, "workspace_id": input.workspace_id});
    platform
        .ledger_append(ledger_entry(
            ctx,
            "modules.version_held",
            "module",
            id,
            said,
        )?)
        .await?;
    let mut holds = platform.module_holds().await?;
    platform.commit().await?;
    holds.retain(|h| h.module_id == id);
    holds.sort_by_key(|h| std::cmp::Reverse(h.at));
    Ok(HoldsOut {
        module_id: id.to_owned(),
        newest: newest(id),
        holds: holds
            .into_iter()
            .map(|h| HoldOut {
                workspace_id: h.for_workspace_id,
                held: HeldOut {
                    version: h.version,
                    why: h.why,
                    at: h.at,
                },
            })
            .collect(),
    })
}

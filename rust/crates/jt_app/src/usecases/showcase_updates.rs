//! Newer versions of store modules that run their own code (migration `0104_kept_versions`).
//!
//! A version that may do no more than the one here arrives by itself: it is tried on a copy of the
//! records like every change, goes live when it holds, and the owner takes it back in one step
//! ([`own_code::undo`]). One that may do more, or that opens to more people, waits for the owner.
//! What a business changed itself, kept at its version, removed or took back is left as it is.

use jt_tenancy::{Permission, WorkspaceId};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use super::knowledge::conflict;
use super::showcase::ShowcaseOut;
use super::{Deps, ledger_entry, modules, own_code, showcase};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::own_code::{Code, ModuleInfo, Status, WAITING};
use crate::ports::showcase::{PackedCode, Taking};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeepInput {
    /// Whether to keep the version that is here.
    pub keep: bool,
}

/// `showcase.keep`: keeps the version of a taken module, or lets newer ones arrive again.
pub async fn keep(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: KeepInput,
) -> Result<ShowcaseOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let taking = showcase::standing(repos.as_mut(), id, false, ctx.now).await?;
    let mut taking = taking.ok_or_else(|| {
        conflict(
            "not_taken",
            "this module of the store is not here: take it first, its version can be kept then",
        )
    })?;
    if taking.keeps_version != input.keep {
        taking.keeps_version = input.keep;
        taking.updated_at = ctx.now;
        repos.showcase().save_taking(&taking).await?;
        let payload = serde_json::json!({ "keep": input.keep });
        let entry = ledger_entry(ctx, "showcase.kept", "offer", id, payload)?;
        repos.ledger().append(entry).await?;
        repos.commit().await?;
    }
    showcase::list(deps, ctx).await
}

/// Brings this workspace the newer versions that may arrive by themselves. Answers how many did.
pub async fn arrive(deps: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let ctx = own_code::itself(deps, ws, now, &[]);
    let mut repos = deps.uow.tenant(ws).await?;
    let mut takings = repos.showcase().takings().await?;
    takings.retain(|t| !t.ended && !t.keeps_version && t.trial_until.is_none());
    drop(repos);
    let mut came = 0;
    for taking in takings {
        let id = taking.offer_id;
        match bring_up_to_date(deps, &ctx, taking).await {
            Ok(true) => came += 1,
            Ok(false) => {}
            // It stays out: what runs here runs on, and the failed trial says why.
            Err(e) => tracing::info!(%id, error = %e, "a newer version did not arrive"),
        }
    }
    Ok(came)
}

/// Tries the listed version of the offer behind `taking` here, and puts it live when it may do no
/// more; otherwise it waits for the owner.
async fn bring_up_to_date(deps: &Deps, ctx: &Ctx, taking: Taking) -> Result<bool, AppError> {
    let (ws, id, key) = (ctx.workspace_id, taking.offer_id, taking.module_id);
    let mut repos = deps.uow.tenant(ws).await?;
    let offer = repos.showcase().offer(id).await?;
    let Some((offer, n)) = offer.and_then(|o| o.listed_version.map(|n| (o, n))) else {
        return Ok(false);
    };
    let Some(version) = repos.showcase().version(id, n).await? else {
        return Ok(false);
    };
    drop(repos);
    let Some(packed) = version.package.code.clone() else {
        return Ok(false);
    };
    // The business behind it changed hands: nothing comes by itself until the reviewer knows them.
    if !showcase::seller(deps, offer.workspace_id).await?.is_known() {
        return Ok(false);
    }
    let held = deps.own_code.held(ws).await?.modules;
    let Some(old) = held.into_iter().find(|m| m.key == key) else {
        return Ok(false);
    };
    let from = deps.own_code.source(ws, &key, None).await?.from;
    let unchanged = from.is_some_and(|o| o.offer == id.to_string() && o.version < i64::from(n));
    if !unchanged || !may_ask(deps, ws, &key, id, n, taking.version).await? {
        return Ok(false);
    }
    let no_more = may_do_no_more(&examine(deps, &key, &packed).await?, &old);
    let ctx = &own_code::agreed(deps, ctx, &packed.uses);
    let Some(proposal) = showcase::before_owner(deps, ctx, &offer, &version).await? else {
        return Ok(false);
    };
    // The trial took a while: the module may have been given back, removed or kept meanwhile.
    let mut repos = deps.uow.tenant(ws).await?;
    repos.workspace().lock().await?;
    let Some(taking) = wants_newer(repos.as_mut(), ctx, id).await? else {
        drop(repos);
        let why = "The module stays as it is here now";
        own_code::take_back(deps, ctx, proposal, why).await?;
        return Ok(false);
    };
    if no_more {
        drop(repos);
        let live = own_code::put_live(deps, ctx, proposal).await?;
        if live.proposal.status != Status::Live {
            return Ok(false);
        }
        repos = deps.uow.tenant(ws).await?;
        repos.workspace().lock().await?;
        if showcase::standing(repos.as_mut(), id, false, ctx.now)
            .await?
            .is_none()
        {
            return Ok(true);
        }
    }
    showcase::had_it(repos.as_mut(), ctx, &offer, n, key, Some(taking), None).await?;
    repos.commit().await?;
    Ok(no_more)
}

/// The taking of `offer`, when it stands here for good and does not keep its version.
async fn wants_newer(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    offer: Uuid,
) -> Result<Option<Taking>, AppError> {
    let taking = showcase::standing(repos, offer, false, ctx.now).await?;
    let installed = modules::installed_ids(repos).await?;
    Ok(taking.filter(|t| {
        !t.keeps_version && t.trial_until.is_none() && installed.contains(&t.module_id)
    }))
}

/// Whether version `n` was not asked for here yet, whatever the answer was, or a stop of the server
/// left it half way (`had`: the version noted as taken); and nothing else stands in its way: a change
/// of this module that waits for the owner, or as many proposals as may wait.
async fn may_ask(
    deps: &Deps,
    ws: WorkspaceId,
    key: &str,
    offer: Uuid,
    n: i32,
    had: i32,
) -> Result<bool, AppError> {
    if let Some(p) = own_code::brought(deps, ws, offer, i64::from(n)).await? {
        return Ok(p.status == Status::Waiting && had < n);
    }
    let all = deps.own_code.history(ws).await?.proposals;
    let mut waiting = all.iter().filter(|p| p.status == Status::Waiting);
    Ok(waiting.clone().count() < WAITING && !waiting.any(|p| p.module == key))
}

/// What a packed module says of itself.
async fn examine(deps: &Deps, key: &str, packed: &PackedCode) -> Result<ModuleInfo, AppError> {
    let code = Code {
        key: key.to_owned(),
        code: packed.code.clone(),
        tests: packed.tests.clone(),
        from: None,
        apart: None,
        base: None,
        stays: packed.health_records,
    };
    deps.own_code.examine(&code).await
}

/// Whether `new` would wait for the owner where `old` runs.
pub(super) async fn may_do_more(
    deps: &Deps,
    key: &str,
    new: &PackedCode,
    old: &PackedCode,
) -> Result<bool, AppError> {
    let (new, old) = (
        examine(deps, key, new).await?,
        examine(deps, key, old).await?,
    );
    Ok(!may_do_no_more(&new, &old))
}

/// Whether `new` asks for no tool, hears, gives, does and watches nothing that `old` does not, and
/// nobody may open or press in it what they could not: a function or screen of the same name needs
/// at least the same permissions, and one of a new name all that anything in `old` needs.
fn may_do_no_more(new: &ModuleInfo, old: &ModuleInfo) -> bool {
    let does = |m: &ModuleInfo| -> Vec<String> {
        let jobs = m.does.iter().map(|d| format!("{}: {}", d.name, d.about));
        jobs.collect()
    };
    covers(&old.uses, &new.uses)
        && covers(&old.on, &new.on)
        && covers(&old.gives, &new.gives)
        && covers(&old.watch, &new.watch)
        && covers(&does(old), &does(new))
        && doors(new).all(|(name, needs)| {
            let was = doors(old).find(|(o, _)| *o == name);
            let all = || doors(old).flat_map(|(_, n)| n).cloned().collect();
            covers(needs, &was.map_or_else(all, |(_, n)| n.to_vec()))
        })
        && new.functions.iter().filter(|f| !f.internal).all(|f| {
            let mut was = old.functions.iter();
            !was.any(|o| o.name == f.name && o.internal)
        })
}

/// What people and agents may open or press in `module`, with the permissions it needs.
fn doors(module: &ModuleInfo) -> impl Iterator<Item = ((bool, &str), &[String])> {
    let functions = module.functions.iter().filter(|f| !f.internal);
    let functions = functions.map(|f| ((true, f.name.as_str()), f.needs.as_slice()));
    let screens = module.screens.iter();
    functions.chain(screens.map(|s| ((false, s.name.as_str()), s.needs.as_slice())))
}

fn covers(all: &[String], some: &[String]) -> bool {
    some.iter().all(|x| all.contains(x))
}

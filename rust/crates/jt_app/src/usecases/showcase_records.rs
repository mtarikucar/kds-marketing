//! What modules from the store keep in a business (migration `0105_records_end`).
//!
//! The records are the business's own: they can be read out at any time, also of a module that is
//! gone. [`KEPT_FOR`] after a module was removed, given back or its trial ended, its records are
//! deleted with every copy of them; one that comes back before finds them as they were.

use std::collections::BTreeSet;

use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::{Deps, invalid, modules, own_code};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::own_code::{PageFrom, Proposal, Records};
use crate::ports::showcase::{OrderState, Taking};

/// How long the records of a module that is gone stay.
pub const KEPT_FOR: Duration = Duration::days(30);
/// How many rows a page has, unless asked otherwise, and at most.
const ROWS: u64 = 100;
const MOST_ROWS: u64 = 1_000;

/// The records one module from the store keeps here.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KeptRecords {
    pub offer_id: Uuid,
    pub title: String,
    /// When they are deleted; `None` while the module is in use.
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageInput {
    /// Left out: the names of the tables alone.
    pub table: Option<String>,
    #[serde(default)]
    pub after: u64,
    pub limit: Option<u64>,
}

/// `code.records`: a page of what the module of `offer` keeps here.
pub async fn page(
    deps: &Deps,
    ctx: &Ctx,
    offer: Uuid,
    input: PageInput,
) -> Result<Records, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let limit = input.limit.unwrap_or(ROWS);
    if limit == 0 || limit > MOST_ROWS {
        let message = format!("limit: a number of rows from 1 to {MOST_ROWS}");
        return Err(invalid("limit", &message));
    }
    let from = input.table.map(|table| PageFrom {
        table,
        after: input.after,
        limit,
    });
    let own = &deps.own_code;
    own.records(ctx.workspace_id, &offer.to_string(), from)
        .await
}

/// What is kept here, for whoever manages the modules; `proposals`: those of this workspace.
pub(super) async fn kept(
    deps: &Deps,
    ctx: &Ctx,
    proposals: &[Proposal],
) -> Result<Vec<KeptRecords>, AppError> {
    let with_records = deps.own_code.with_records(ctx.workspace_id).await?;
    if with_records.is_empty() {
        return Ok(vec![]);
    }
    let used = in_use(deps, ctx.workspace_id).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let takings = repos.showcase().takings().await?;
    let of = |t: Taking| {
        let offer = t.offer_id.to_string();
        let from = |p: &&Proposal| p.from.as_ref().is_some_and(|o| o.offer == offer);
        let named = proposals.iter().filter(from).max_by_key(|p| p.id);
        with_records.contains(&offer).then(|| KeptRecords {
            offer_id: t.offer_id,
            // The clock notes within a minute that a module is gone.
            deleted_at: gone_since(&t, &used, ctx.now).map(|at| at + KEPT_FOR),
            title: named.map_or(t.module_id, |p| p.report.title.clone()),
        })
    };
    Ok(takings.into_iter().filter_map(of).collect())
}

/// Since when the module of `taking` is gone; `None` while it is among those in use.
fn gone_since(
    taking: &Taking,
    used: &BTreeSet<Uuid>,
    now: OffsetDateTime,
) -> Option<OffsetDateTime> {
    (!used.contains(&taking.offer_id)).then(|| taking.gone_at.unwrap_or(now))
}

/// The offers whose module stands in `ws`, stopped by the reviewer or not, or is on its way there:
/// it waits for the owner's first yes, or was paid for just now.
pub(super) async fn in_use(deps: &Deps, ws: WorkspaceId) -> Result<BTreeSet<Uuid>, AppError> {
    let standing = own_code::from_offers(deps, ws).await?;
    let mut repos = deps.uow.tenant(ws).await?;
    let installed = modules::installed_ids(repos.as_mut()).await?;
    let takings = repos.showcase().takings().await?;
    let here = |t: &&Taking| {
        let code = standing.get(&t.offer_id.to_string());
        code.is_some_and(|code| {
            if code.runs {
                // Inside another module it has no line of its own that a person takes off.
                code.inside || installed.contains(&t.module_id)
            } else {
                code.waits.is_some()
            }
        })
    };
    let mut used: BTreeSet<Uuid> = takings.iter().filter(here).map(|t| t.offer_id).collect();
    let paid = repos.showcase().orders().await?.into_iter().filter(|o| {
        o.workspace_id == ws && o.state == OrderState::Paid && o.installed_at.is_none()
    });
    used.extend(paid.map(|o| o.offer_id));
    Ok(used)
}

/// Notes which modules from the store are gone from `ws`, and deletes the records of those that are
/// gone for [`KEPT_FOR`]. Answers of how many.
pub async fn clear_up(deps: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let with_records = deps.own_code.with_records(ws).await?;
    if with_records.is_empty() {
        return Ok(0);
    }
    let mut repos = deps.uow.tenant(ws).await?;
    repos.workspace().lock().await?;
    let used = in_use(deps, ws).await?;
    let mut over = vec![];
    for mut taking in repos.showcase().takings().await? {
        if !with_records.contains(&taking.offer_id.to_string()) {
            continue;
        }
        let gone = gone_since(&taking, &used, now);
        if gone.is_some_and(|at| at + KEPT_FOR <= now) {
            over.push(taking.offer_id);
        }
        if taking.gone_at != gone {
            taking.gone_at = gone;
            repos.showcase().save_taking(&taking).await?;
        }
    }
    repos.commit().await?;
    let ctx = own_code::itself(deps, ws, now, &[]);
    let mut deleted = 0;
    for offer in over {
        match own_code::erase(deps, &ctx, offer).await {
            Ok(done) => deleted += u64::from(done),
            Err(e) => {
                tracing::error!(
                    tags.module = crate::gate::CORE,
                    %offer,
                    error = %e,
                    "a module's records were not deleted"
                )
            }
        }
    }
    Ok(deleted)
}

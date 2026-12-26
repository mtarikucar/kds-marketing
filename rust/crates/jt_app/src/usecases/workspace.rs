//! The caller's workspace: `workspace.info`, and every workspace a person works in beside each
//! other: `workspace.customers`.

use std::collections::BTreeSet;

use jt_ledger::Actor;
use jt_tenancy::{MembershipStatus, Permission, WorkspaceId, WorkspaceStatus};
use serde::Serialize;
use time::{Duration, OffsetDateTime};

use super::Deps;
use super::auth::{Principal, ctx_for};
use super::results::{facts, watch};
use super::studio::posts as post_rules;
use crate::ctx::Ctx;
use crate::error::AppError;

/// The workspace as its members (and their agents) see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkspaceOut {
    pub id: WorkspaceId,
    pub name: String,
    pub slug: String,
    pub status: WorkspaceStatus,
    /// The key of the role behind the caller: their own, or for an agent, its issuer's.
    pub my_role: String,
    /// What the caller may do here (for an agent: its key's effective scopes).
    pub my_permissions: BTreeSet<Permission>,
}

/// The context's workspace with the caller's role and permissions there. Needs
/// `workspace.read`; a caller without an active membership behind them (the human, or the user
/// who issued the agent's key) is `FORBIDDEN`.
pub async fn info(deps: &Deps, ctx: &Ctx) -> Result<WorkspaceOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let user_id = match &ctx.actor {
        Actor::Human { user_id } | Actor::Agent { user_id, .. } => *user_id,
        Actor::System { .. } => return Err(not_a_member()),
    };
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let workspace = repos.workspace().get().await?;
    let membership = repos
        .memberships()
        .find_by_user(user_id)
        .await?
        .filter(|m| m.status == MembershipStatus::Active)
        .ok_or_else(not_a_member)?;
    let role = repos
        .roles()
        .find(membership.role_id)
        .await?
        .ok_or_else(|| AppError::internal("membership refers to a missing role"))?;
    Ok(WorkspaceOut {
        id: workspace.id,
        name: workspace.name,
        slug: workspace.slug,
        status: workspace.status,
        my_role: role.key,
        my_permissions: ctx.permissions.clone(),
    })
}

fn not_a_member() -> AppError {
    AppError::forbidden("not an active member of this workspace")
}

/// One of the workspaces a person works in, as their list of customers shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CustomerOut {
    pub id: WorkspaceId,
    pub name: String,
    pub status: WorkspaceStatus,
    /// Unset where the person's role does not see the numbers.
    pub week: Option<CustomerWeek>,
}

/// How a workspace's social media did in the last seven days, and what it waits for.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CustomerWeek {
    pub followers: Option<i64>,
    pub gained: Option<i64>,
    pub reach: Option<i64>,
    pub posts: usize,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_post_at: Option<OffsetDateTime>,
    /// The posts planned for the next seven days.
    pub planned: usize,
    pub orders: i64,
    /// What its people should know now (`results::watch`).
    pub notices: Vec<watch::NoticeOut>,
}

/// Every workspace `principal` works in, each with its last week, the ones with something to know
/// first. A workspace's numbers need `flow.work` there.
pub async fn customers(
    deps: &Deps,
    principal: &Principal,
    now: OffsetDateTime,
) -> Result<Vec<CustomerOut>, AppError> {
    let mut out = Vec::with_capacity(principal.memberships.len());
    for m in &principal.memberships {
        let ctx = ctx_for(principal, m.workspace_id, now)?;
        let week = if m.workspace_status == WorkspaceStatus::Active
            && ctx.permissions.contains(&Permission::FlowWork)
        {
            Some(customer_week(deps, &ctx).await?)
        } else {
            None
        };
        out.push(CustomerOut {
            id: m.workspace_id,
            name: m.workspace_name.clone(),
            status: m.workspace_status,
            week,
        });
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.week.as_ref().map(|w| w.notices.len())));
    Ok(out)
}

async fn customer_week(deps: &Deps, ctx: &Ctx) -> Result<CustomerWeek, AppError> {
    const WEEK: Duration = Duration::days(7);
    let now = ctx.now;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let r = r.as_mut();
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    let today = post_rules::local_day(tz, now);
    let accounts = facts::accounts(r, today - Duration::days(6), today).await?;
    let known = |of: fn(&facts::AccountFact) -> Option<i64>| {
        accounts
            .iter()
            .filter_map(of)
            .fold(None, |s, v| Some(s.unwrap_or(0) + v))
    };
    let published = r.studio().list_publications().await?;
    let posts = facts::posts_between(r, now - WEEK, now).await?;
    let out: BTreeSet<_> = published.iter().map(|p| p.slot_id).collect();
    let planned = r
        .studio_posts()
        .list_posts()
        .await?
        .into_iter()
        .filter(|p| {
            p.retired.is_none()
                && p.publish_at >= now
                && p.publish_at < now + WEEK
                && !out.contains(&p.slot_id)
        })
        .count();
    let orders = r
        .sales()
        .orders(false, crate::ports::sales::MAX_ORDER_PAGE)
        .await?
        .into_iter()
        .filter(|o| !o.cancelled && o.created_at >= now - WEEK)
        .count();
    Ok(CustomerWeek {
        followers: known(|a| a.followers),
        gained: known(|a| a.gained),
        reach: posts
            .iter()
            .filter_map(super::results::numbers::seen)
            .fold(None, |s, v| Some(s.unwrap_or(0) + v)),
        posts: posts.len(),
        last_post_at: published.iter().map(|p| p.published_at).max(),
        planned,
        orders: orders as i64,
        notices: watch::standing(r, now).await?,
    })
}

/// Registration defaults are written in the same transaction as the workspace and owner.
pub(crate) async fn initialize_lost_reasons(
    repos: &mut dyn crate::ports::UserRepos,
    ws: WorkspaceId,
) -> Result<(), AppError> {
    repos.lost_reasons_initialize(ws).await
}

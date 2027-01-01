//! The plan page: the coming posts, for someone who has no account in Jeeta.
//!
//! **Why.** Whoever has a say in what a business posts (a partner, the brand's owner, a client of
//! the business) is often not the one who signs in. An owner or manager opens one link
//! ([`plan_link_open`]) and passes it on; the page it leads to (`/plan/<token>`) shows the days
//! ahead ([`plan_page`]), a post's whole text and pictures ([`plan_page_post`]) and, when the link
//! says so ([`PlanLink::may_approve`]), takes the answer to a post that waits for approval: yes
//! ([`plan_page_approve`]) or what should change ([`plan_page_change`]).
//!
//! **On whose behalf.** An answer through the link is given for the person who opened it, through
//! the use cases they would use themselves (`studio.approve`, `content.area_redo`), so nothing
//! can be answered here that they could not answer in the panel. The ledger also says it came by
//! the link (`social.plan_link.approved`, `social.plan_link.change_asked`). The link ends with
//! that person's role.
//!
//! The address is made as every page link's is (`usecases::page_link`); a token that cannot be
//! used is answered alike whatever is wrong with it, `NOT_FOUND` ([`gone`]).
use jt_studio::{IdeaStatus, PlanLink, PostFormat, istanbul_day};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Date, OffsetDateTime};

use crate::catalog;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::gate::{StrategyGate, check_gate};
use crate::ports::studio::ApprovalTarget;
use crate::usecases::content::posts::{
    CancelRef, PostGetInput, PostRow, PostsQuery, RowKind, RowStatus, WaitCode,
};
use crate::usecases::studio::control::{ApprovalInput, approve, human_approver};
use crate::usecases::{Deps, content, ideas, ledger_entry, page_link};

/// The page's address, before its token.
pub const PAGE_PATH: &str = "/plan/";
const PURPOSE: &str = "social.plan_link";
/// The most rows of the posts list one page of it reads.
const ROWS_PER_READ: u32 = 100;

/// The open link, as the owner sees it; `path` is `null` while none is open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanLinkOut {
    /// The page's path on the panel's own origin.
    pub path: Option<String>,
    #[serde(with = "jt_studio::time_compat::option")]
    pub opened_at: Option<OffsetDateTime>,
    pub may_approve: bool,
}

/// `social.plan_link_open`'s input.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanLinkOpenInput {
    /// Opens a new address even when one is open: the old one stops working.
    #[serde(default)]
    pub renew: bool,
    /// Whether whoever holds it may answer a waiting post; absent: as it was, `false` at first.
    #[serde(default)]
    pub may_approve: Option<bool>,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanPageOut {
    /// The business's name.
    pub business: String,
    pub may_approve: bool,
    /// The coming posts, the nearest first.
    pub items: Vec<PlanPageItem>,
}

/// Where a coming post stands, in what matters to someone outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanPageState {
    /// Planned; its content is not made yet.
    Planned,
    /// Made, and it goes out at its time.
    Ready,
    /// Made, and it waits for an approval.
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanPageItem {
    /// Its post, for [`plan_page_post`]; `null` while it is only planned.
    pub row_id: Option<String>,
    #[serde(with = "jt_studio::time_compat::date")]
    pub day: Date,
    /// When it goes out; known once it is made.
    #[serde(with = "jt_studio::time_compat::option")]
    pub at: Option<OffsetDateTime>,
    pub title: String,
    pub format: Option<PostFormat>,
    /// The account it goes out on (`Instagram`).
    pub channel: Option<String>,
    /// A short-lived address of its first picture.
    pub cover_url: Option<String>,
    pub state: PlanPageState,
}

/// One post, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanPagePost {
    pub item: PlanPageItem,
    pub text: String,
    pub media: Vec<PlanPageMedia>,
    /// What an answer names, so that it is to the text shown; `null` when none can be given.
    pub revision: Option<u64>,
    pub can_ask_change: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanPageMedia {
    pub url: String,
    pub mime: String,
}

/// `plan.approve`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanPageApproveInput {
    pub revision: u64,
}

/// `plan.change`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanPageChangeInput {
    pub revision: u64,
    /// What should change, in the reader's words.
    pub note: String,
}

/// The answer to a token that cannot be used: malformed, closed, replaced, or opened by someone
/// who may no longer open one, alike.
pub fn gone() -> AppError {
    AppError::not_found("no such plan link (closed, replaced or mistyped)")
}

fn out(d: &Deps, ctx: &Ctx, link: Option<&PlanLink>) -> Result<PlanLinkOut, AppError> {
    Ok(PlanLinkOut {
        path: link
            .map(|l| {
                page_link::token(d, ctx.workspace_id, PURPOSE, l.nonce)
                    .map(|t| format!("{PAGE_PATH}{t}"))
            })
            .transpose()?,
        opened_at: link.map(|l| l.at),
        may_approve: link.is_some_and(|l| l.may_approve),
    })
}

/// `social.plan_link_get` (panel; an owner or manager in person): the open link, if any.
pub async fn plan_link_get(d: &Deps, ctx: &Ctx) -> Result<PlanLinkOut, AppError> {
    ctx.require(Permission::SocialManage)?;
    human_approver(ctx)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let link = r.studio_control().read_control().await?.plan_link;
    out(d, ctx, link.as_ref())
}

/// `social.plan_link_open` (panel; an owner or manager in person): opens the link, or answers the
/// open one unless `renew` asks for a new address. One opened by a person who has left the role is
/// opened anew by whoever asks, its address changed with it. Letting its holder answer keeps the
/// address and makes the person who let them the one it is answered for.
pub async fn plan_link_open(
    d: &Deps,
    ctx: &Ctx,
    i: PlanLinkOpenInput,
) -> Result<PlanLinkOut, AppError> {
    ctx.require(Permission::SocialManage)?;
    let by = human_approver(ctx)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::studio::chain::active(r.as_mut()).await?;
    let open = r.studio_control().lock_control().await?.plan_link;
    let was = open.as_ref().is_some_and(|l| l.may_approve);
    let may_approve = i.may_approve.unwrap_or(was);
    let mut nonce = d.ids.uuid();
    if let Some(link) = open.filter(|_| !i.renew)
        && page_link::issuer(r.as_mut(), ctx.workspace_id, link.by, ctx.now)
            .await?
            .is_some()
    {
        if link.may_approve == may_approve {
            return out(d, ctx, Some(&link));
        }
        nonce = link.nonce;
    }
    let link = PlanLink {
        nonce,
        by,
        at: ctx.now,
        may_approve,
    };
    r.studio_control().set_plan_link(Some(link.clone())).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "social.plan_link.opened",
            "workspace",
            ctx.workspace_id,
            json!({ "may_approve": may_approve }),
        )?)
        .await?;
    r.commit().await?;
    out(d, ctx, Some(&link))
}

/// `social.plan_link_close` (panel; an owner or manager in person): the open link's address stops
/// working. Nothing is open afterwards, and closing again is no change.
pub async fn plan_link_close(d: &Deps, ctx: &Ctx) -> Result<PlanLinkOut, AppError> {
    ctx.require(Permission::SocialManage)?;
    human_approver(ctx)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::studio::chain::active(r.as_mut()).await?;
    if r.studio_control().lock_control().await?.plan_link.is_some() {
        r.studio_control().set_plan_link(None).await?;
        r.ledger()
            .append(ledger_entry(
                ctx,
                "social.plan_link.closed",
                "workspace",
                ctx.workspace_id,
                json!({}),
            )?)
            .await?;
        r.commit().await?;
    }
    out(d, ctx, None)
}

/// Whoever holds `token` acts as: the person who opened its link, once the link is the open one
/// and `use_case` is one their workspace may run now. With whether they may answer.
async fn holder(
    d: &Deps,
    gate: &dyn StrategyGate,
    use_case: &str,
    token: &str,
) -> Result<(Ctx, bool), AppError> {
    let (ws, given) = page_link::read(token).ok_or_else(gone)?;
    let (ctx, may_approve, status) = {
        let mut r = d.uow.tenant(ws).await?;
        let link = r
            .studio_control()
            .read_control()
            .await?
            .plan_link
            .ok_or_else(gone)?;
        if !page_link::opens(d, ws, PURPOSE, link.nonce, &given)? {
            return Err(gone());
        }
        let ctx = page_link::issuer(r.as_mut(), ws, link.by, d.clock.now())
            .await?
            .filter(|ctx| ctx.require(Permission::SocialManage).is_ok())
            .ok_or_else(gone)?;
        let status = r.workspace().get().await?.status;
        (ctx, link.may_approve, status)
    };
    let use_case = catalog::find(use_case)
        .ok_or_else(|| AppError::internal("the plan page is not in the catalog"))?;
    check_gate(use_case, status, gate, ws).await?;
    Ok((ctx, may_approve))
}

/// The item of `row`; `None` unless it is a post still to go out.
fn item(row: &PostRow, now: OffsetDateTime) -> Option<PlanPageItem> {
    let at = row.publish_at.filter(|at| *at >= now)?;
    if row.kind != RowKind::Post
        || !matches!(
            row.status,
            RowStatus::WaitingYou | RowStatus::Scheduling | RowStatus::Scheduled
        )
    {
        return None;
    }
    let waiting = row.waits.iter().any(|w| w.code == WaitCode::Approval);
    Some(PlanPageItem {
        row_id: Some(row.id.clone()),
        day: istanbul_day(at),
        at: Some(at),
        title: row.title.clone(),
        format: row.format,
        channel: row.channel.as_ref().map(|c| c.label.clone()),
        cover_url: row
            .cover
            .as_ref()
            .and_then(|c| c.small_url.clone().or_else(|| c.preview_url.clone())),
        state: if waiting {
            PlanPageState::Waiting
        } else {
            PlanPageState::Ready
        },
    })
}

/// `plan.page` (no session: the link's token): the posts still to go out, and the ideas planned
/// for a day that have no post yet, the nearest first.
pub async fn plan_page(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
) -> Result<PlanPageOut, AppError> {
    let (ctx, may_approve) = holder(d, gate, "plan.page", token).await?;
    let business = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        r.workspace().get().await?.name
    };
    let mut items = Vec::new();
    let mut cursor = None;
    loop {
        let page = content::posts(
            d,
            &ctx,
            PostsQuery {
                filter: None,
                cursor,
                limit: Some(ROWS_PER_READ),
                module_id: None,
            },
        )
        .await?;
        items.extend(page.rows.iter().filter_map(|row| item(row, ctx.now)));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let today = istanbul_day(ctx.now);
    let planned = ideas::list(
        d,
        &ctx,
        ideas::ListInput {
            status: vec![
                IdeaStatus::New,
                IdeaStatus::Accepted,
                IdeaStatus::InProduction,
            ],
            limit: Some(ideas::MAX_IDEAS_PAGE),
            after: None,
        },
    )
    .await?;
    items.extend(planned.ideas.into_iter().filter_map(|i| {
        let day = i.idea.day.filter(|day| *day >= today)?;
        // Once its post has a time, the post itself is on the page.
        if i.trace
            .posts
            .iter()
            .any(|p| p.publish_at.is_some() || p.published_at.is_some())
        {
            return None;
        }
        Some(PlanPageItem {
            row_id: None,
            day,
            at: None,
            title: i.idea.title,
            format: i.idea.format,
            channel: None,
            cover_url: None,
            state: PlanPageState::Planned,
        })
    }));
    items.sort_by_key(|i| (i.day, i.at));
    Ok(PlanPageOut {
        business,
        may_approve,
        items,
    })
}

/// The post `row_id` as the page shows it, with its row; `NOT_FOUND` once it is no coming post.
async fn shown(d: &Deps, ctx: &Ctx, row_id: &str) -> Result<(PlanPagePost, PostRow), AppError> {
    let post = content::post_get(
        d,
        ctx,
        PostGetInput {
            row_id: row_id.to_owned(),
        },
    )
    .await?;
    let item = item(&post.row, ctx.now)
        .filter(|_| post.listed)
        .ok_or_else(|| AppError::not_found("no such coming post"))?;
    let revision = match (&post.row.actions.approve, &post.row.actions.cancel) {
        (Some(slot), _) => Some(slot.expected_revision),
        (
            None,
            Some(CancelRef::Post {
                expected_revision, ..
            }),
        ) => Some(*expected_revision),
        _ => None,
    };
    let page = PlanPagePost {
        item,
        text: post.text,
        media: post
            .materials
            .into_iter()
            .filter_map(|m| {
                Some(PlanPageMedia {
                    url: m.preview_url?,
                    mime: m.mime,
                })
            })
            .collect(),
        can_ask_change: revision.is_some() && post.row.actions.redo.is_some(),
        revision,
    };
    Ok((page, post.row))
}

/// `plan.post` (no session: the link's token): one coming post, whole. Without the right to
/// answer, no answer is offered.
pub async fn plan_page_post(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
    row_id: &str,
) -> Result<PlanPagePost, AppError> {
    let (ctx, may_approve) = holder(d, gate, "plan.post", token).await?;
    let (mut post, _) = shown(d, &ctx, row_id).await?;
    if !may_approve {
        post.revision = None;
        post.can_ask_change = false;
    }
    Ok(post)
}

/// The post an answer is to, unless the link takes none or the post changed since it was shown.
async fn answered(
    d: &Deps,
    (ctx, may_approve): &(Ctx, bool),
    row_id: &str,
    revision: u64,
) -> Result<PostRow, AppError> {
    if !may_approve {
        return Err(AppError::forbidden("this link only shows the plan"));
    }
    let (post, row) = shown(d, ctx, row_id).await?;
    if post.revision != Some(revision) {
        return Err(AppError::conflict("the post changed since it was shown"));
    }
    Ok(row)
}

/// The ledger's word that an answer came by the link.
async fn note(d: &Deps, ctx: &Ctx, action: &str, row_id: &str) -> Result<(), AppError> {
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    r.ledger()
        .append(ledger_entry(ctx, action, "post", row_id, json!({}))?)
        .await?;
    r.commit().await
}

/// `plan.approve` (no session: the link's token): the waiting post `row_id` is approved as it was
/// shown, as `studio.approve` does; the page as it is afterwards.
pub async fn plan_page_approve(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
    row_id: &str,
    i: PlanPageApproveInput,
) -> Result<PlanPageOut, AppError> {
    let who = holder(d, gate, "plan.approve", token).await?;
    let row = answered(d, &who, row_id, i.revision).await?;
    let slot = row
        .actions
        .approve
        .ok_or_else(|| AppError::conflict("the post waits for no approval"))?;
    approve(
        d,
        &who.0,
        ApprovalInput {
            target: ApprovalTarget::Slot(slot.slot_id),
            expected_revision: slot.expected_revision,
        },
    )
    .await?;
    note(d, &who.0, "social.plan_link.approved", row_id).await?;
    plan_page(d, gate, token).await
}

/// `plan.change` (no session: the link's token): the content of post `row_id` goes back to be
/// made again with the reader's words, as `content.area_redo` does; the page as it is afterwards.
pub async fn plan_page_change(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
    row_id: &str,
    i: PlanPageChangeInput,
) -> Result<PlanPageOut, AppError> {
    let who = holder(d, gate, "plan.change", token).await?;
    let row = answered(d, &who, row_id, i.revision).await?;
    let redo = row
        .actions
        .redo
        .ok_or_else(|| AppError::conflict("the post cannot be made again"))?;
    content::area_redo(
        d,
        &who.0,
        content::areas::RedoInput {
            project_id: redo.project_id,
            package_revision: redo.package_revision,
            note: i.note,
            node: None,
        },
    )
    .await?;
    note(d, &who.0, "social.plan_link.change_asked", row_id).await?;
    plan_page(d, gate, token).await
}

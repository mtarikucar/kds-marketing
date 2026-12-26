//! The shoot page: what has to be shot, on the phone of whoever is standing next to it.
//!
//! **Why.** A plan waits for footage that only the business has, and the person who can film it (in
//! the workshop, the kitchen, the shop) is rarely the one who signs in to Jeeta. An owner or
//! manager opens one link ([`shoot_link_open`]) and passes it on; the page it leads to
//! (`/cek/<token>`) needs no account, lists the open requests of the çekim listesi, the nearest day
//! first ([`shoot_page`]), and takes the videos and photos of one from the phone's camera roll
//! ([`shoot_page_file`], [`shoot_page_send`]).
//!
//! **On whose behalf.** What comes through the link is sent for the person who opened it, through
//! the very use cases they would use themselves (`studio.file_stream`, `content.files_add`), so its
//! checks, its analysis and its share are those of any file a person adds to a request: a face or
//! a client's logo still waits for a person's `İzin ver`. The ledger also says it came by the link
//! (`studio.shoot_link.received`). The link ends with that person's role, their membership or
//! their permission.
//!
//! **The address.** One link is open at a time ([`ShootLink`], in the Studio control). Its token
//! is the workspace's id and a MAC of the link's nonce under the workspace's key: the same link is
//! shown again whenever it is asked for though the address is stored nowhere, and closing it or
//! opening a new one ends the old. A token that cannot be used is answered alike whatever is wrong
//! with it, `NOT_FOUND` ([`gone`]). It never enters a ledger entry, a log line or an error.
use super::files::{AbortOut, FileStreamInput, StreamOut, file_stream, file_stream_abort};
use crate::{
    catalog,
    ctx::Ctx,
    error::{AppError, ErrorCode},
    gate::{StrategyGate, check_gate},
    ports::{files::ByteSource, materials::ShootRequestId},
    usecases::{
        Deps,
        content::{compose::FilesAddInput, posts::FilesTarget},
        ledger_entry,
        mcp_oauth::ct_eq,
    },
};
use hmac::{Hmac, KeyInit, Mac};
use jt_ledger::Actor;
use jt_studio::{FileId, PostFormat, ShootLink, ShootStatus};
use jt_tenancy::{MembershipStatus, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// The page's address, before its token.
pub const PAGE_PATH: &str = "/cek/";
const PURPOSE: &str = "studio.shoot_link";
/// Bytes of the MAC a token carries.
const MAC_BYTES: usize = 16;
/// The most files one request takes through the link: a whole shoot, not a store for anything.
pub const MAX_FILES_PER_REQUEST: usize = 20;

/// The open link, as the owner sees it; `path` is `null` while none is open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShootLinkOut {
    /// The page's path on the panel's own origin.
    pub path: Option<String>,
    #[serde(with = "jt_studio::time_compat::option")]
    pub opened_at: Option<OffsetDateTime>,
}

/// `studio.shoot_link_open`'s input.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShootLinkOpenInput {
    /// Opens a new address even when one is open: the old one stops working.
    #[serde(default)]
    pub renew: bool,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShootPageOut {
    /// The business's name.
    pub business: String,
    pub items: Vec<ShootPageItem>,
}

/// One thing to shoot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShootPageItem {
    pub id: ShootRequestId,
    /// What to shoot.
    pub text: String,
    /// The post it is for, when it is for a planned one.
    pub title: Option<String>,
    pub format: Option<PostFormat>,
    /// The Istanbul day that post goes out.
    #[serde(with = "jt_studio::time_compat::date_option")]
    pub day: Option<Date>,
    /// The last Istanbul day it can be filmed.
    #[serde(with = "jt_studio::time_compat::date_option")]
    pub by: Option<Date>,
    /// Who films it, when someone was named.
    pub person: Option<String>,
    /// How its post opens: the first words or seconds.
    pub hook: Option<String>,
    /// How many files came for it already.
    pub files: usize,
}

/// `shoot.send`'s input: the files sent for one request.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShootPageSendInput {
    pub request_key: String,
    pub file_ids: Vec<FileId>,
}

/// The answer to a token that cannot be used: malformed, closed, replaced, or opened by someone
/// who may no longer open one, alike.
pub fn gone() -> AppError {
    AppError::not_found("no such shoot link (closed, replaced or mistyped)")
}

fn mac(d: &Deps, ws: WorkspaceId, nonce: Uuid) -> Result<[u8; MAC_BYTES], AppError> {
    let key = d.seal.hmac_key(ws, PURPOSE)?;
    let mut m = Hmac::<Sha256>::new_from_slice(key.as_ref())
        .map_err(|_| AppError::internal("link key unavailable"))?;
    m.update(nonce.as_bytes());
    let mut out = [0; MAC_BYTES];
    out.copy_from_slice(&m.finalize().into_bytes()[..MAC_BYTES]);
    Ok(out)
}

/// The token of `link`: the workspace's id and the link's MAC, each 32 hex digits.
fn token(d: &Deps, ws: WorkspaceId, link: &ShootLink) -> Result<String, AppError> {
    let mac = Uuid::from_bytes(mac(d, ws, link.nonce)?);
    Ok(format!("{}{}", ws.0.simple(), mac.simple()))
}

/// The workspace and the MAC `token` carries; `None` when it has not the shape of one.
fn read_token(token: &str) -> Option<(WorkspaceId, [u8; MAC_BYTES])> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let ws = Uuid::try_parse(&token[..32]).ok()?;
    let mac = Uuid::try_parse(&token[32..]).ok()?;
    Some((WorkspaceId(ws), *mac.as_bytes()))
}

fn out(d: &Deps, ctx: &Ctx, link: Option<&ShootLink>) -> Result<ShootLinkOut, AppError> {
    Ok(ShootLinkOut {
        path: link
            .map(|l| token(d, ctx.workspace_id, l).map(|t| format!("{PAGE_PATH}{t}")))
            .transpose()?,
        opened_at: link.map(|l| l.at),
    })
}

/// `studio.shoot_link_get` (panel; an owner or manager in person): the open link, if any.
pub async fn shoot_link_get(d: &Deps, ctx: &Ctx) -> Result<ShootLinkOut, AppError> {
    ctx.require_any(super::permissions::for_use_case("studio.shoot_link_get"))?;
    super::control::human_approver(ctx)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let link = r.studio_control().read_control().await?.shoot_link;
    out(d, ctx, link.as_ref())
}

/// `studio.shoot_link_open` (panel; an owner or manager in person): opens the link, or answers the
/// open one unless `renew` asks for a new address. One opened by a person who has left the role is
/// opened anew by whoever asks, its address changed with it.
pub async fn shoot_link_open(
    d: &Deps,
    ctx: &Ctx,
    i: ShootLinkOpenInput,
) -> Result<ShootLinkOut, AppError> {
    ctx.require_any(super::permissions::for_use_case("studio.shoot_link_open"))?;
    let by = super::control::human_approver(ctx)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    super::chain::active(r.as_mut()).await?;
    let open = r.studio_control().lock_control().await?.shoot_link;
    if let Some(link) = open.filter(|_| !i.renew)
        && issuer(r.as_mut(), ctx.workspace_id, &link, ctx.now)
            .await?
            .is_some()
    {
        return out(d, ctx, Some(&link));
    }
    let link = ShootLink {
        nonce: d.ids.uuid(),
        by,
        at: ctx.now,
    };
    r.studio_control()
        .set_shoot_link(Some(link.clone()))
        .await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.shoot_link.opened",
            "workspace",
            ctx.workspace_id,
            json!({}),
        )?)
        .await?;
    r.commit().await?;
    out(d, ctx, Some(&link))
}

/// `studio.shoot_link_close` (panel; an owner or manager in person): the open link's address stops
/// working. Nothing is open afterwards, and closing again is no change.
pub async fn shoot_link_close(d: &Deps, ctx: &Ctx) -> Result<ShootLinkOut, AppError> {
    ctx.require_any(super::permissions::for_use_case("studio.shoot_link_close"))?;
    super::control::human_approver(ctx)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    super::chain::active(r.as_mut()).await?;
    if r.studio_control()
        .lock_control()
        .await?
        .shoot_link
        .is_some()
    {
        r.studio_control().set_shoot_link(None).await?;
        r.ledger()
            .append(ledger_entry(
                ctx,
                "studio.shoot_link.closed",
                "workspace",
                ctx.workspace_id,
                json!({}),
            )?)
            .await?;
        r.commit().await?;
    }
    out(d, ctx, None)
}

/// The context of the person who opened `link`, with what they may do now; `None` once they could
/// not open one themselves.
async fn issuer(
    r: &mut dyn crate::ports::TenantRepos,
    ws: WorkspaceId,
    link: &ShootLink,
    now: OffsetDateTime,
) -> Result<Option<Ctx>, AppError> {
    let Some(membership) = r
        .memberships()
        .find_by_user(link.by)
        .await?
        .filter(|m| m.status == MembershipStatus::Active)
    else {
        return Ok(None);
    };
    let role = r
        .roles()
        .find(membership.role_id)
        .await?
        .ok_or_else(|| AppError::internal("membership refers to a missing role"))?;
    let ctx = Ctx {
        workspace_id: ws,
        actor: Actor::Human { user_id: link.by },
        permissions: role.permissions,
        role_key: Some(role.key),
        now,
        agent_connection_id: None,
    };
    let may = ctx
        .require_any(super::permissions::for_use_case("studio.shoot_link_open"))
        .and_then(|()| super::control::human_approver(&ctx).map(|_| ()));
    Ok(may.is_ok().then_some(ctx))
}

/// The open link's path while it can be used, for the reminders of what has to be filmed.
pub(super) async fn open_path(
    d: &Deps,
    r: &mut dyn crate::ports::TenantRepos,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<Option<String>, AppError> {
    let Some(link) = r.studio_control().read_control().await?.shoot_link else {
        return Ok(None);
    };
    if issuer(r, ws, &link, now).await?.is_none() {
        return Ok(None);
    }
    Ok(Some(format!("{PAGE_PATH}{}", token(d, ws, &link)?)))
}

/// Whoever holds `token` acts as: the person who opened its link, once the link is the open one
/// and `use_case` is one their workspace may run now (its status, the module installed).
async fn holder(
    d: &Deps,
    gate: &dyn StrategyGate,
    use_case: &str,
    token: &str,
) -> Result<Ctx, AppError> {
    let (ws, given) = read_token(token).ok_or_else(gone)?;
    let (ctx, status) = {
        let mut r = d.uow.tenant(ws).await?;
        let link = r
            .studio_control()
            .read_control()
            .await?
            .shoot_link
            .ok_or_else(gone)?;
        if !ct_eq(&mac(d, ws, link.nonce)?, &given) {
            return Err(gone());
        }
        let ctx = issuer(r.as_mut(), ws, &link, d.clock.now())
            .await?
            .ok_or_else(gone)?;
        let status = r.workspace().get().await?.status;
        (ctx, status)
    };
    let use_case = catalog::find(use_case)
        .ok_or_else(|| AppError::internal("the shoot page is not in the catalog"))?;
    check_gate(use_case, status, gate, ws).await?;
    Ok(ctx)
}

/// `shoot.page` (no session: the link's token): what is still to be shot, the nearest day
/// first, what has no day last.
pub async fn shoot_page(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
) -> Result<ShootPageOut, AppError> {
    let ctx = holder(d, gate, "shoot.page", token).await?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let business = r.workspace().get().await?.name;
    let requests = super::library::to_film(r.as_mut()).await?;
    let materials = if requests.is_empty() {
        Vec::new()
    } else {
        r.studio_materials().list_materials().await?
    };
    let mut items = Vec::new();
    for (q, idea) in requests {
        items.push(ShootPageItem {
            id: q.request.id,
            files: sent_for(&materials, q.request.id),
            by: q.by,
            person: q.person.map(|p| p.name),
            text: q.request.text,
            title: idea.as_ref().map(|i| i.title.clone()),
            format: idea.as_ref().and_then(|i| i.format),
            day: idea.as_ref().and_then(|i| i.day),
            hook: idea.and_then(|i| i.hook).map(|h| h.text),
        });
    }
    items.sort_by_key(|i| (i.by.is_none(), i.by));
    Ok(ShootPageOut { business, items })
}

/// How many live files came for request `id`.
fn sent_for(materials: &[jt_studio::Material], id: ShootRequestId) -> usize {
    materials
        .iter()
        .filter(|m| {
            m.erased_at.is_none()
                && m.upload_for
                    .as_ref()
                    .is_some_and(|u| u.shoot_request_id == Some(id))
        })
        .count()
}

/// The request key a page's upload is kept under: apart from the person's own.
fn own_key(key: &str) -> String {
    format!("shoot-page:{key}")
}

/// `shoot.file` (no session: the link's token): one video or photo, streamed as
/// `studio.file_stream` takes one, whole or in parts. Only while something is asked for.
pub async fn shoot_page_file(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
    i: FileStreamInput,
    source: &mut dyn ByteSource,
) -> Result<StreamOut, AppError> {
    let ctx = holder(d, gate, "shoot.file", token).await?;
    let mime = i.content_type.as_deref().unwrap_or_default().trim();
    if !(mime.starts_with("image/") || mime.starts_with("video/")) {
        return Err(AppError::validation(
            "a shoot is sent as videos and photos",
            json!({"field": "media", "reason": "type"}),
        ));
    }
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        if !r
            .studio_materials()
            .list_shoot_requests()
            .await?
            .iter()
            .any(|q| q.status == ShootStatus::Open)
        {
            return Err(AppError::not_found("nothing is asked for now"));
        }
    }
    let i = FileStreamInput {
        request_key: own_key(&i.request_key),
        ..i
    };
    file_stream(d, &ctx, i, source).await
}

/// `shoot.file_abort` (no session: the link's token): the file being sent in parts
/// under `request_key` is given up, as `studio.file_stream_abort` does.
pub async fn shoot_page_file_abort(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
    request_key: &str,
) -> Result<AbortOut, AppError> {
    let ctx = holder(d, gate, "shoot.file_abort", token).await?;
    file_stream_abort(d, &ctx, &own_key(request_key)).await
}

/// `shoot.send` (no session: the link's token): the stored files are request `id`'s,
/// as `content.files_add` puts them there; the page as it is afterwards.
pub async fn shoot_page_send(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
    id: ShootRequestId,
    i: ShootPageSendInput,
) -> Result<ShootPageOut, AppError> {
    let ctx = holder(d, gate, "shoot.send", token).await?;
    let sent = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        sent_for(&r.studio_materials().list_materials().await?, id)
    };
    if sent + i.file_ids.len() > MAX_FILES_PER_REQUEST {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: format!("at most {MAX_FILES_PER_REQUEST} files for one shoot"),
            details: json!({"reason": "too_many_files", "max": MAX_FILES_PER_REQUEST}),
        });
    }
    let files = i.file_ids.len();
    crate::usecases::content::files_add(
        d,
        &ctx,
        FilesAddInput {
            request_key: own_key(&i.request_key),
            target: FilesTarget::Need {
                shoot_request_id: id,
            },
            file_ids: i.file_ids,
        },
    )
    .await?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    r.ledger()
        .append(ledger_entry(
            &ctx,
            "studio.shoot_link.received",
            "studio_shoot_request",
            id,
            json!({"files": files}),
        )?)
        .await?;
    r.commit().await?;
    shoot_page(d, gate, token).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_link_shaped_token_is_read() {
        let ws = Uuid::now_v7();
        let good = format!("{}{}", ws.simple(), Uuid::nil().simple());
        assert_eq!(read_token(&good), Some((WorkspaceId(ws), [0; MAC_BYTES])));
        for bad in [
            "",
            "abc",
            &good[1..],
            &format!("{good}0"),
            &good.replace('0', "g"),
        ] {
            assert_eq!(read_token(bad), None, "{bad}");
        }
    }
}

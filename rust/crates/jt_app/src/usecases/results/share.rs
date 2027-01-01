//! A report's own page: `/rapor/<token>` opens it without an account, for whoever its reader
//! passes it on to. It only shows; answering is for a person signed in.
//!
//! The token is the workspace's id, the report's and a MAC of the link's nonce under the
//! workspace's key. Nobody can make one, and closing the link or opening a new one ends the old.
//! One that cannot be used is answered alike whatever is wrong with it ([`gone`]); it never enters
//! a ledger entry, a log line or an error.
use hmac::{Hmac, KeyInit, Mac};
use jt_tenancy::{Permission, WorkspaceId, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::refused;
use super::reviews::kind;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::results::ReviewRow;
use crate::usecases::mcp_oauth::ct_eq;
use crate::usecases::{Deps, ledger_entry, modules};

/// The page's address, before its token.
pub const PAGE_PATH: &str = "/rapor/";
const PURPOSE: &str = "results.report_link";
/// Bytes of the MAC a token carries.
const MAC_BYTES: usize = 16;

/// A report's link; `path` is `null` while it is closed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReportLinkOut {
    /// The page's path on the panel's own origin.
    pub path: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportLinkInput {
    /// Whether the link is open.
    pub open: bool,
    /// Gives it a new address: the old one stops working.
    #[serde(default)]
    pub renew: bool,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReportPageOut {
    pub business: String,
    pub review: String,
    #[serde(with = "jt_studio::time_compat::date")]
    pub from: Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub to: Date,
    #[serde(with = "time::serde::rfc3339")]
    pub written_at: OffsetDateTime,
    pub facts: Value,
    pub words: Value,
    pub sections: Vec<&'static str>,
}

/// The answer to a token that cannot be used.
pub fn gone() -> AppError {
    AppError::not_found("no such report (closed, replaced or mistyped)")
}

fn mac(d: &Deps, ws: WorkspaceId, id: Uuid, nonce: Uuid) -> Result<[u8; MAC_BYTES], AppError> {
    let key = d.seal.hmac_key(ws, PURPOSE)?;
    let mut m = Hmac::<Sha256>::new_from_slice(key.as_ref())
        .map_err(|_| AppError::internal("link key unavailable"))?;
    m.update(id.as_bytes());
    m.update(nonce.as_bytes());
    let mut out = [0; MAC_BYTES];
    out.copy_from_slice(&m.finalize().into_bytes()[..MAC_BYTES]);
    Ok(out)
}

/// The path of `row`'s open link.
pub(crate) fn path(d: &Deps, ws: WorkspaceId, row: &ReviewRow) -> Result<String, AppError> {
    let nonce = row.link.ok_or_else(gone)?;
    let mac = Uuid::from_bytes(mac(d, ws, row.id, nonce)?);
    Ok(format!(
        "{PAGE_PATH}{}{}{}",
        ws.0.simple(),
        row.id.simple(),
        mac.simple()
    ))
}

fn read_token(token: &str) -> Option<(WorkspaceId, Uuid, [u8; MAC_BYTES])> {
    if token.len() != 96 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |n: usize| Uuid::try_parse(&token[n * 32..(n + 1) * 32]).ok();
    Some((WorkspaceId(part(0)?), part(1)?, *part(2)?.as_bytes()))
}

/// A report's link, opened, renewed or closed. Needs `team.manage` in person: who reads the
/// business's numbers is its own people's to say.
pub async fn report_link(
    d: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: ReportLinkInput,
) -> Result<ReportLinkOut, AppError> {
    ctx.require(Permission::TeamManage)?;
    if !matches!(ctx.actor, jt_ledger::Actor::Human { .. }) {
        return Err(AppError::forbidden("a person shares a report"));
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let mut row = r
        .results()
        .review(id)
        .await?
        .ok_or_else(|| AppError::not_found("review"))?;
    if !kind(&row.kind).is_some_and(|k| k.report) {
        return Err(refused(
            "not_a_report",
            "only a report is shared",
            json!({}),
        ));
    }
    let link = match (input.open, row.link) {
        (false, _) => None,
        (true, Some(nonce)) if !input.renew => Some(nonce),
        (true, _) => Some(d.ids.uuid()),
    };
    if link != row.link {
        row.link = link;
        r.results().save_review(&row).await?;
        r.ledger()
            .append(ledger_entry(
                ctx,
                if link.is_some() {
                    "results.report_link.opened"
                } else {
                    "results.report_link.closed"
                },
                "results_review",
                id,
                json!({}),
            )?)
            .await?;
        r.commit().await?;
    }
    Ok(ReportLinkOut {
        path: match row.link {
            Some(_) => Some(path(d, ctx.workspace_id, &row)?),
            None => None,
        },
    })
}

/// The report behind `token`.
pub async fn report_page(d: &Deps, token: &str) -> Result<ReportPageOut, AppError> {
    let (ws, id, given) = read_token(token).ok_or_else(gone)?;
    let mut r = d.uow.tenant(ws).await?;
    // An unknown workspace reads as a row that is not there.
    let Some(row) = r.results().review(id).await? else {
        return Err(gone());
    };
    let nonce = row.link.ok_or_else(gone)?;
    if !ct_eq(&mac(d, ws, id, nonce)?, &given) {
        return Err(gone());
    }
    let workspace = r.workspace().get().await?;
    if workspace.status == WorkspaceStatus::Suspended
        || !modules::installed(r.as_mut(), modules::RESULTS).await?
    {
        return Err(gone());
    }
    let k = kind(&row.kind).ok_or_else(gone)?;
    Ok(ReportPageOut {
        business: workspace.business(),
        review: row.kind,
        from: row.from,
        to: row.to,
        written_at: row.written_at,
        facts: row.facts,
        words: row.words,
        sections: k.sections.iter().map(|s| s.key).collect(),
    })
}

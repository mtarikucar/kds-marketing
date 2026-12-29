//! Won sales reported back to the ad platform that brought their customer (owner 2026-12-19,
//! money loop step 6): the inbox's won sales flow into Reklam along the drawn line (inbox → ads,
//! [`crate::usecases::flow::CUT_STOPS`]), and each one whose customer first wrote from an ad is
//! told to the platform once (Meta's Conversions API for business messaging,
//! [`ConversionReporter`]), so the platform learns which ads bring buyers, not only messages.
//!
//! Each sale is settled by Reklam's mark on its record ([`ReceiptOutcome`]): `used` once the
//! platform took it, `skipped` with the reason when it is not reported (`not_from_ad`, `too_old`,
//! `no_click_id`, …, or the platform's refusal). A sale stays unmarked, and is tried again on the
//! next run, while the connection's grant lacks the reporting permission or the platform is busy:
//! nothing is lost while the owner reconnects. An answer that may have been taken is never sent
//! again (`unknown_outcome`).
//!
//! Messenger and Instagram sales may go out with the workspace's Facebook Page connection when
//! the channel's own grant lacks the reporting permission: Messenger's with the same page's, an
//! Instagram account's (one connected by Instagram Login never holds it) with that of the page
//! the platform says it is linked to. The platform is never called with a transaction open.

use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_connector::{ConnectorError, Credential, provider_for_kind};
use jt_inbox::{ConversationId, JourneyId};
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::error::AppError;
use crate::ports::connectors::{ConversionReporter, SaleReport};
use crate::ports::flow::ReceiptOutcome;
use crate::ports::{CapabilityFilter, TenantRepos};
use crate::usecases::connector::{adapter_public, open_credential};
use crate::usecases::flow::{self, kind};
use crate::usecases::intake::retells;
use crate::usecases::modules::ADS;
use crate::usecases::{Deps, ledger_entry};

/// The oldest sale the platform still takes.
pub const REPORT_WITHIN: Duration = Duration::days(7);
/// The most sales one run looks at in a workspace.
pub const MAX_PER_RUN: u32 = 50;
/// The channels whose sales are reported.
pub const CHANNELS: &[&str] = &["whatsapp_cloud", "messenger", "instagram_dm"];

/// What one workspace's run did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunOut {
    /// Sales sent to the platform.
    pub sent: u64,
    /// Sales the platform took.
    pub reported: u64,
    /// Sales settled without reporting.
    pub skipped: u64,
    /// Sales left for a later run (permission, busy).
    pub held: u64,
}

/// A sale ready to go out.
struct Ready {
    record_id: Uuid,
    capability: Capability,
    credential: Credential,
    /// Page credentials that hold the permission the channel's own grant lacks.
    pages: Vec<Credential>,
    sale: SaleReport,
    reporter: std::sync::Arc<dyn ConversionReporter>,
}

enum Step {
    Skip(&'static str),
    Ready(Box<Ready>),
}

fn ctx(ws: WorkspaceId, now: OffsetDateTime) -> crate::ctx::Ctx {
    flow::system_ctx(ws, now, "scheduler:sale_report")
}

/// Reports workspace `ws`'s waiting sales.
pub async fn run_workspace(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<RunOut, AppError> {
    let ctx = ctx(ws, now);
    let mut out = RunOut::default();
    let mut ready = Vec::new();
    {
        let mut r = deps.uow.tenant(ws).await?;
        // Every sale that reaches advertising, whoever won it; those of a line taken off stay
        // where they are, unmarked.
        let waiting = flow::reaching(r.as_mut(), ADS, kind::SALE, MAX_PER_RUN).await?;
        let told_again: Vec<Uuid> = waiting.iter().filter_map(|w| retells(&w.data)).collect();
        for rec in waiting {
            // One sale, told by the module that made it and by the inbox: reported once.
            let twice = told_again.contains(&rec.id)
                || match retells(&rec.data) {
                    Some(first) => r
                        .flow()
                        .receipts(first)
                        .await?
                        .iter()
                        .any(|m| m.consumer == ADS && m.outcome == ReceiptOutcome::Used),
                    None => false,
                };
            if twice {
                let why = "told_twice";
                flow::mark(r.as_mut(), &ctx, ADS, rec.id, ReceiptOutcome::Skipped, why).await?;
                out.skipped += 1;
                continue;
            }
            match prepare(deps, r.as_mut(), &rec.data, rec.id, rec.created_at, now).await? {
                Step::Skip(reason) => {
                    flow::mark(
                        r.as_mut(),
                        &ctx,
                        ADS,
                        rec.id,
                        ReceiptOutcome::Skipped,
                        reason,
                    )
                    .await?;
                    out.skipped += 1;
                }
                Step::Ready(x) => ready.push(x),
            }
        }
        r.commit().await?;
    }
    for x in ready {
        out.sent += 1;
        let public = adapter_public(&x.capability);
        let credential = through(&x, &public).await;
        let result = x.reporter.report_sale(credential, &public, &x.sale).await;
        let settled = match &result {
            Ok(()) => Some((ReceiptOutcome::Used, "reported".to_owned())),
            Err(ConnectorError::Permission { .. } | ConnectorError::Auth { .. }) => None,
            Err(ConnectorError::Transient { .. } | ConnectorError::Throttle { .. }) => None,
            Err(ConnectorError::Unknown { .. }) => {
                Some((ReceiptOutcome::Skipped, "unknown_outcome".to_owned()))
            }
            Err(e) => Some((ReceiptOutcome::Skipped, format!("refused: {e}"))),
        };
        let Some((outcome, note)) = settled else {
            out.held += 1;
            tracing::info!(
                job = "sale_report",
                workspace_id = %ws,
                capability_id = %x.capability.id,
                error_kind = result.as_ref().err().map(ConnectorError::kind),
                "a sale waits to be reported"
            );
            continue;
        };
        let mut r = deps.uow.tenant(ws).await?;
        if flow::mark(r.as_mut(), &ctx, ADS, x.record_id, outcome, &note).await? {
            if outcome == ReceiptOutcome::Used {
                out.reported += 1;
            } else {
                out.skipped += 1;
            }
            r.ledger()
                .append(ledger_entry(
                    &ctx,
                    if outcome == ReceiptOutcome::Used {
                        "ads.sale.reported"
                    } else {
                        "ads.sale.not_reported"
                    },
                    "flow_record",
                    x.record_id,
                    json!({"channel": x.sale.channel, "capability_id": x.capability.id, "reason": if outcome == ReceiptOutcome::Used { Value::Null } else { json!(note.chars().take(200).collect::<String>()) }}),
                )?)
                .await?;
        }
        r.commit().await?;
    }
    Ok(out)
}

/// What becomes of the sale `data` (record `id`, put down at `at`).
async fn prepare(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    data: &Value,
    id: Uuid,
    at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<Step, AppError> {
    if now - at > REPORT_WITHIN {
        return Ok(Step::Skip("too_old"));
    }
    let value_minor = data
        .get("amount_minor")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let currency = data
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if value_minor <= 0 || currency.len() != 3 {
        return Ok(Step::Skip("no_value"));
    }
    let Some(journey) = data
        .get("journey_id")
        .and_then(|j| serde_json::from_value::<JourneyId>(j.clone()).ok())
    else {
        return Ok(Step::Skip("no_journey"));
    };
    let Some(touch) = r
        .touches()
        .for_journeys(&[journey])
        .await?
        .into_iter()
        .next()
    else {
        return Ok(Step::Skip("not_from_ad"));
    };
    if touch.kind != "ad" {
        return Ok(Step::Skip("not_from_ad"));
    }
    let Some(cap_id) = touch.capability_id else {
        return Ok(Step::Skip("no_connection"));
    };
    let Some(capability) = r.capabilities().find(cap_id).await? else {
        return Ok(Step::Skip("no_connection"));
    };
    if !CHANNELS.contains(&capability.kind_key.as_str()) {
        return Ok(Step::Skip("channel_not_reported"));
    }
    let Some(reporter) =
        provider_for_kind(&capability.kind_key).and_then(|p| deps.connectors.conversions(p))
    else {
        return Ok(Step::Skip("channel_not_reported"));
    };
    let recipient = if capability.kind_key == "whatsapp_cloud" {
        if touch
            .click_id
            .as_deref()
            .is_none_or(|c| c.trim().is_empty())
        {
            return Ok(Step::Skip("no_click_id"));
        }
        None
    } else {
        match customer(r, touch.conversation_id, &capability).await? {
            Some(c) => Some(c),
            None => return Ok(Step::Skip("no_customer_id")),
        }
    };
    let Some(sealed) = sealed(r, cap_id).await? else {
        return Ok(Step::Skip("no_connection"));
    };
    let credential = open_credential(deps, capability.workspace_id, &sealed)?;
    let pages = pages(deps, r, &capability).await?;
    Ok(Step::Ready(Box::new(Ready {
        record_id: id,
        sale: SaleReport {
            event_id: id.to_string(),
            event_time: at,
            channel: capability.kind_key.clone(),
            recipient,
            click_id: touch.click_id,
            value_minor,
            currency,
        },
        capability,
        credential,
        pages,
        reporter,
    })))
}

/// The permission a page's grant needs to report `kind`'s sales.
fn page_scope(kind: &str) -> Option<&'static str> {
    match kind {
        "messenger" => Some("page_events"),
        "instagram_dm" => Some("instagram_manage_events"),
        _ => None,
    }
}

fn granted(capability: &Capability, scope: &str) -> bool {
    capability.connector_public["access"]["scopes"]
        .as_array()
        .is_some_and(|s| s.iter().any(|s| s == scope))
}

/// The workspace's Facebook Page credentials that may report `capability`'s sales in its place:
/// none when its own grant holds the permission.
async fn pages(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    capability: &Capability,
) -> Result<Vec<Credential>, AppError> {
    let Some(scope) = page_scope(&capability.kind_key).filter(|s| !granted(capability, s)) else {
        return Ok(Vec::new());
    };
    let found = r
        .capabilities()
        .list(CapabilityFilter {
            kind: Some("facebook_page"),
            status: Some(StoredStatus::Verified),
            ..Default::default()
        })
        .await?;
    let mut out = Vec::new();
    for page in found.iter().filter(|p| granted(p, scope)) {
        if capability.kind_key == "messenger"
            && (page.external_id.is_none() || page.external_id != capability.external_id)
        {
            continue;
        }
        if let Some(sealed) = r.capabilities().read_sealed(page.id).await? {
            out.push(open_credential(deps, page.workspace_id, &sealed)?);
        }
    }
    Ok(out)
}

/// The credential the sale goes out with: a page's that stands for the channel's account, else
/// the channel's own (whose missing permission then holds the sale).
async fn through<'a>(x: &'a Ready, public: &Value) -> &'a Credential {
    for page in &x.pages {
        // A Messenger page was matched by its id already; an Instagram account's link is the
        // platform's to say.
        if x.capability.kind_key == "messenger"
            || matches!(x.reporter.page_speaks_for(page, public).await, Ok(true))
        {
            return page;
        }
    }
    &x.credential
}

/// The customer's id on `capability` in conversation `c`.
async fn customer(
    r: &mut dyn TenantRepos,
    c: Option<ConversationId>,
    capability: &Capability,
) -> Result<Option<String>, AppError> {
    let Some(c) = c else {
        return Ok(None);
    };
    let Some(conversation) = r.conversations().get(c).await? else {
        return Ok(None);
    };
    Ok(
        crate::usecases::inbox::replies::recipient(r, &conversation, capability)
            .await
            .ok(),
    )
}

async fn sealed(r: &mut dyn TenantRepos, id: CapabilityId) -> Result<Option<Vec<u8>>, AppError> {
    r.capabilities().read_sealed(id).await
}

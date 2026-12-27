//! A won sale reported back to Meta (Conversions API for business messaging): the account's
//! dataset (`POST /{WABA | PAGE | IG_USER}/dataset`, which answers the existing one when there is
//! one), then one `Purchase` event on it (`POST /{dataset}/events`, `action_source`
//! `business_messaging`). The customer is named only by the ids Meta gave the conversation: the
//! ad's click id on WhatsApp, the page-scoped id on Messenger, the Instagram-scoped id on
//! Instagram.
//!
//! The events call is a write Meta takes once ([`MetaConnector::graph_post_once`]): Meta does not
//! tell repeats apart, so an answer that neither took nor refused it is `Unknown` and the caller
//! never sends it again. A grant without the channel's events permission (`whatsapp_business_
//! manage_events`, `page_events`, `instagram_manage_events`) is `Permission`.

use jt_app::ports::connectors::SaleReport;
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};

use crate::MetaConnector;
use crate::credential::{MetaCred, account_of, granted_scopes, kind_of};
use crate::graph::{missing, node, text};

/// Who Meta is told sent the events.
const PARTNER_AGENT: &str = "jeeta";

/// The permission an Instagram account's sales are reported with.
const INSTAGRAM_EVENTS_SCOPE: &str = "instagram_manage_events";

/// The event's `messaging_channel`, the account node its dataset hangs on and the user data
/// naming the customer.
fn target<'a>(
    kind: &str,
    cred: MetaCred<'a>,
    public: &'a Value,
    sale: &SaleReport,
) -> Result<(&'static str, String, Value), ConnectorError> {
    match (kind, cred) {
        ("whatsapp_cloud", MetaCred::WhatsApp { waba_id, .. }) => {
            let waba = waba_id
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .ok_or_else(|| {
                    ConnectorError::permanent(
                        "the WhatsApp business account is not known: reconnect the number",
                    )
                })?;
            let click = sale
                .click_id
                .as_deref()
                .filter(|c| !c.trim().is_empty())
                .ok_or_else(|| ConnectorError::permanent("no click id from an ad"))?;
            Ok((
                "whatsapp",
                node(waba)?.to_owned(),
                json!({ "whatsapp_business_account_id": waba, "ctwa_clid": click }),
            ))
        }
        ("messenger", MetaCred::Page { .. } | MetaCred::User { .. }) => {
            let page = match cred {
                MetaCred::Page { page_id, .. } => Some(page_id),
                _ => None,
            }
            .or_else(|| account_of(public))
            .ok_or_else(|| ConnectorError::permanent("the page is not known"))?;
            let user = recipient(sale)?;
            Ok((
                "messenger",
                node(page)?.to_owned(),
                json!({ "page_id": page, "page_scoped_user_id": user }),
            ))
        }
        (
            "instagram_dm",
            MetaCred::Page { .. } | MetaCred::User { .. } | MetaCred::InstagramAccount { .. },
        ) => {
            let account = match cred {
                MetaCred::InstagramAccount { account_id, .. } => Some(account_id),
                _ => account_of(public),
            }
            .ok_or_else(|| ConnectorError::permanent("the Instagram account is not known"))?;
            let user = recipient(sale)?;
            Ok((
                "instagram",
                node(account)?.to_owned(),
                json!({ "instagram_business_account_id": account, "ig_sid": user }),
            ))
        }
        // Its own login never holds the permission: the sale waits for a Page that does
        // ([`page_speaks_for`]).
        ("instagram_dm", MetaCred::Instagram { .. }) => Err(ConnectorError::permission(
            "an account connected by Instagram Login reports sales through its Facebook Page",
        )),
        _ => Err(ConnectorError::permanent(
            "this capability does not report sales",
        )),
    }
}

fn recipient(sale: &SaleReport) -> Result<&str, ConnectorError> {
    sale.recipient
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .ok_or_else(|| ConnectorError::permanent("the customer is not known on this channel"))
}

/// The event Meta is sent for `sale`.
pub(crate) fn event(channel: &str, user_data: Value, sale: &SaleReport) -> Value {
    let value = sale.value_minor as f64 / 100.0;
    json!({
        "data": [{
            "event_name": "Purchase",
            "event_time": sale.event_time.unix_timestamp(),
            "event_id": sale.event_id,
            "action_source": "business_messaging",
            "messaging_channel": channel,
            "user_data": user_data,
            "custom_data": { "currency": sale.currency.to_uppercase(), "value": value },
        }],
        "partner_agent": PARTNER_AGENT,
    })
}

/// Whether the Instagram account in `public` is the one linked to the page of `cred`
/// (`GET /{page}?fields=instagram_business_account`).
pub(crate) async fn page_speaks_for(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
) -> Result<bool, ConnectorError> {
    let MetaCred::Page { page_id, token } = MetaCred::of(cred, "report sales")? else {
        return Ok(false);
    };
    let Some(account) = account_of(public).filter(|_| kind_of(public) == Ok("instagram_dm")) else {
        return Ok(false);
    };
    let app = connector.graph_app()?;
    let page = connector
        .graph_get(
            &app,
            token,
            &[node(page_id)?],
            &[("fields", "instagram_business_account")],
        )
        .await?;
    Ok(text(&page["instagram_business_account"]["id"]).as_deref() == Some(account))
}

pub(crate) async fn report_sale(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    sale: &SaleReport,
) -> Result<(), ConnectorError> {
    let kind = kind_of(public)?;
    if sale.value_minor <= 0 || sale.currency.trim().len() != 3 {
        return Err(ConnectorError::permanent(
            "a sale needs a value and its currency",
        ));
    }
    // A Unified Login grant holds the permission only when the login configuration lists it;
    // without it the sale waits for a Page that does ([`page_speaks_for`]).
    if matches!(cred, Credential::InstagramAccount { .. })
        && !granted_scopes(cred, public).contains(&INSTAGRAM_EVENTS_SCOPE)
    {
        return Err(ConnectorError::permission(
            "an account connected by Instagram Unified Login reports sales through its Facebook Page",
        ));
    }
    let cred = MetaCred::for_kind(cred, kind, "report sales")?;
    let (channel, account, user_data) = target(kind, cred, public, sale)?;
    let app = connector.graph_app()?;
    let token = cred.token();
    let dataset = connector
        .graph_post(&app, token, &[&account, "dataset"], &[], json!({}))
        .await?;
    let dataset = text(&dataset["id"]).ok_or_else(|| missing("dataset id"))?;
    let answer = connector
        .graph_post_once(
            &app,
            token,
            &[node(&dataset)?, "events"],
            &[],
            event(channel, user_data, sale),
        )
        .await?;
    match answer["events_received"].as_i64() {
        Some(n) if n >= 1 => Ok(()),
        _ => Err(ConnectorError::unknown("Meta did not say it took the sale")),
    }
}

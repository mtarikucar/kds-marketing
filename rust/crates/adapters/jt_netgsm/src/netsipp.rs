//! Netsipp, the cloud PBX NetGSM sells to new customers (Netsantral's successor): placing calls
//! (`originate`, `linkup`), ending and transferring them (`hangup`, `xfer`), the account's outside
//! lines (`/v1/trunks`: the probe, and the list a person picks from) and the call records
//! (`/v1/reports/conversation-details`).
//!
//! Calls are `POST {netsipp}/v1/crm/{service number}/{verb}` with a JSON body, everything over
//! https with the API user's key as a bearer token. The verbs and their fields keep Netsantral's
//! names; what the rep gave decides the verb as it does there (see [`crate::santral`]). `trunk`
//! is the line's **name** at Netsipp, not a number.
//!
//! `caller_record` and `called_record` are never sent: at Netsipp they name an announcement to
//! play, not a recording.
//!
//! An answer says `status` (`Success` or `Error`) and, for an error, a `code`:
//!
//! | Answer | Error |
//! |---|---|
//! | HTTP 401 | `Auth` |
//! | HTTP 403 | `Permission`: the API user lacks the permission, or the service number is another's |
//! | HTTP 429 | `Throttle` |
//! | code `30`, `70` | `Permanent`: a wrong parameter |
//! | code `50` | `Permanent`: İYS refused the recipient |
//! | code `90`, any other error | `Permanent`, quoting the PBX |
//! | HTTP 5xx, no answer | a read `Transient`; a placed call is left open (it may be ringing) |

use jt_app::ports::connectors::{CallReceipt, InboundEventDraft};
use jt_connector::{ConnectorError, Credential, EventKind};
use jt_outbound::{Method, StatusCode};
use serde_json::{Value, json};
use time::format_description::FormatItem;
use time::macros::format_description;
use time::{Date, OffsetDateTime, PrimitiveDateTime, Time};
use uuid::Uuid;

use crate::client::{Answer, Auth, Body, Retry, quoted, status_error, unreadable};
use crate::credential::NetsippCred;
use crate::json::{pick, pick_number};
use crate::santral::{CallMode, bare_unique_id, dialled, extension, live_call};
use crate::{NetgsmConnector, TR_OFFSET, webhook};

/// How long the first leg rings, in seconds.
const RING_TIMEOUT: u32 = 30;

/// Call records asked for at once.
const PAGE: usize = 100;

/// The most pages of call records read of one window.
const MAX_PAGES: usize = 20;

const DAY: &[FormatItem<'_>] = format_description!("[year]-[month]-[day]");
const CLOCK: &[FormatItem<'_>] = format_description!("[hour]:[minute]:[second]");

/// What a refused key says: where to look.
const KEY_HINT: &str = "Netsipp did not take the API key (made at Ayarlar, Organizasyon Bilgileri, \
     API Kullanıcıları; shown once)";

/// The error of an answer whose HTTP status says enough, `what` being the permission the call
/// needs.
fn refused(answer: &Answer, what: &str) -> Option<ConnectorError> {
    match answer.status {
        StatusCode::UNAUTHORIZED => Some(ConnectorError::auth(KEY_HINT)),
        StatusCode::FORBIDDEN => Some(ConnectorError::permission(format!(
            "Netsipp refused it: the API user needs the permission \"{what}\", and the service \
             number must be the account's own"
        ))),
        _ => None,
    }
}

/// The error an answer's `status` and `code` say, if it is one.
fn failure(answer: &Answer, verb: &str, key: &str) -> Option<ConnectorError> {
    let said = answer.json.as_ref()?;
    let status = said["status"].as_str().unwrap_or_default().to_lowercase();
    if !(status.contains("error") || said["status"] == Value::Bool(false)) {
        return None;
    }
    let message = quoted(&pick(said, &["message", "error"]).unwrap_or_default(), key);
    let code = pick(said, &["code"]).unwrap_or_default();
    Some(ConnectorError::permanent(match code.as_str() {
        "50" => "Netsipp code 50: İYS refused the recipient (no consent, or a refusal on record)"
            .to_owned(),
        "30" | "70" => format!("Netsipp code {code}: a wrong parameter in {verb}: {message}"),
        "" => format!("Netsipp refused {verb}: {message}"),
        _ => format!("Netsipp code {code}: {message}"),
    }))
}

/// `answer` to `verb` as its JSON, or the error it says.
fn read<'a>(
    answer: &'a Answer,
    verb: &str,
    permission: &str,
    key: &str,
) -> Result<&'a Value, ConnectorError> {
    if let Some(e) = refused(answer, permission)
        .or_else(|| failure(answer, verb, key))
        .or_else(|| status_error(answer))
    {
        return Err(e);
    }
    answer
        .json
        .as_ref()
        .filter(|_| answer.status.is_success())
        .ok_or_else(|| unreadable(answer, verb))
}

/// The permission the calls need at Netsipp.
const CRM: &str = "CRM Erişimi";
/// The permission the list of outside lines needs.
const TRUNKS: &str = "Telefon Hattı Görüntüleme";
/// The permission the call records need.
const RECORDS: &str = "report_conversation_detail_view";

/// The names of the outside lines of the account behind `cred`, as it lists them. Their list needs
/// no line named, so a person can pick from it.
pub(crate) async fn trunks(
    connector: &NetgsmConnector,
    cred: &NetsippCred<'_>,
) -> Result<Vec<String>, ConnectorError> {
    let answer = connector
        .call(
            Method::GET,
            connector.netsipp_url(&["v1", "trunks"], &[]),
            Auth::Bearer(cred.key),
            &Body::Empty,
            Retry::Reads,
        )
        .await?;
    let said = read(&answer, "the list of lines", TRUNKS, cred.key)?;
    let listed = said["data"]
        .as_array()
        .ok_or_else(|| unreadable(&answer, "the list of lines"))?;
    let mut names: Vec<String> = Vec::with_capacity(listed.len());
    for name in listed.iter().filter_map(|t| pick(t, &["name"])) {
        let name = name.trim().to_owned();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// The facts of a successful probe: the key is taken and the line is one of the account's.
pub(crate) async fn facts(
    connector: &NetgsmConnector,
    cred: &Credential,
) -> Result<Value, ConnectorError> {
    let held = NetsippCred::of(cred, "be probed")?;
    let trunk = held.trunk()?;
    if !trunks(connector, &held).await?.iter().any(|t| t == trunk) {
        return Err(ConnectorError::permanent(
            "the line is not among the account's lines at Netsipp",
        ));
    }
    Ok(json!({ "account_id": jt_connector::netsipp_account(held.service, trunk) }))
}

/// The address of `verb` for the account of `cred`.
fn crm_url(connector: &NetgsmConnector, cred: &NetsippCred<'_>, verb: &str) -> url::Url {
    connector.netsipp_url(&["v1", "crm", cred.service, verb], &[])
}

/// Places a call (see the module docs); the receipt's provider id is the call's `crm_id`.
pub(crate) async fn click_to_call(
    connector: &NetgsmConnector,
    cred: &Credential,
    public: &Value,
    from: &str,
    to: &str,
) -> Result<CallReceipt, ConnectorError> {
    let held = NetsippCred::of(cred, "place calls")?;
    let mode = CallMode::from_rep(from, CallMode::of(public)?);
    let called = dialled(to, "number to call")?;
    let crm_id = Uuid::now_v7().simple().to_string();
    let mut body = json!({
        "crm_id": crm_id,
        "trunk": held.trunk()?,
        "ring_timeout": RING_TIMEOUT,
        "wait_response": 1,
        "originate_order": "if",
    });
    let verb = match mode {
        CallMode::Originate => {
            body["customer_num"] = json!(called);
            body["internal_num"] = json!(extension(from)?);
            "originate"
        }
        CallMode::Linkup => {
            body["caller"] = json!(dialled(from, "rep's number")?);
            body["called"] = json!(called);
            "linkup"
        }
    };
    let open = |crm_id| CallReceipt {
        provider_id: crm_id,
        call_id: None,
    };
    let answer = connector
        .place(
            Method::POST,
            crm_url(connector, &held, verb),
            Auth::Bearer(held.key),
            &Body::Json(body),
            connector.place_timeout,
        )
        .await?;
    // A gateway that gave up waiting says nothing of the call: it may be ringing.
    let Some(answer) = answer.filter(|a| !a.status.is_server_error() || a.json.is_some()) else {
        tracing::warn!(verb, crm_id, "Netsipp did not say whether the call left");
        return Ok(open(crm_id));
    };
    let said = answer.json.as_ref().unwrap_or(&Value::Null);
    tracing::info!(
        verb,
        crm_id,
        http = answer.status.as_u16(),
        code = pick(said, &["code"]).unwrap_or_default(),
        message = quoted(&pick(said, &["message"]).unwrap_or_default(), held.key),
        "Netsipp answered a call"
    );
    let said = read(&answer, verb, CRM, held.key)?;
    Ok(CallReceipt {
        call_id: pick(said, &["unique_id"])
            .map(|id| bare_unique_id(&id).to_owned())
            .filter(|id| !id.is_empty()),
        ..open(crm_id)
    })
}

/// Does `verb` to the live call `call_id`, with `extra` in its body.
async fn act(
    connector: &NetgsmConnector,
    cred: &NetsippCred<'_>,
    verb: &str,
    call_id: &str,
    extra: Option<(&str, &str)>,
) -> Result<(), ConnectorError> {
    let mut body = json!({ "unique_id": live_call(call_id, verb)? });
    if let Some((name, value)) = extra {
        body[name] = json!(value);
    }
    let answer = connector
        .call(
            Method::POST,
            crm_url(connector, cred, verb),
            Auth::Bearer(cred.key),
            &Body::Json(body),
            Retry::Never,
        )
        .await?;
    read(&answer, verb, CRM, cred.key).map(|_| ())
}

/// Ends the live call `call_id`.
pub(crate) async fn hangup(
    connector: &NetgsmConnector,
    cred: &Credential,
    call_id: &str,
) -> Result<(), ConnectorError> {
    let held = NetsippCred::of(cred, "end calls")?;
    act(connector, &held, "hangup", call_id, None).await
}

/// Hands the live call `call_id` over to extension `to` at once.
pub(crate) async fn transfer(
    connector: &NetgsmConnector,
    cred: &Credential,
    call_id: &str,
    to: &str,
) -> Result<(), ConnectorError> {
    let held = NetsippCred::of(cred, "transfer calls")?;
    let to = extension(to)?;
    act(connector, &held, "xfer", call_id, Some(("exten", to))).await
}

/// The first and last days to ask for so that the records from `from` to `to` are all read, one
/// pair per calendar month (Netsipp reads one month at a time), in Turkish time.
fn months(from: OffsetDateTime, to: OffsetDateTime) -> Vec<(Date, Date)> {
    let (first, last) = (
        from.to_offset(TR_OFFSET).date(),
        to.to_offset(TR_OFFSET).date(),
    );
    let mut out = Vec::new();
    let mut start = first;
    while start <= last {
        let month_end = start
            .replace_day(start.month().length(start.year()))
            .unwrap_or(start);
        out.push((start, month_end.min(last)));
        let Some(next) = month_end.next_day() else {
            break;
        };
        start = next;
    }
    out
}

/// The call records of the account of `cred` from `from` to `to`, as `cdr` call events with the
/// ids the pushed ones have. Those of the account's other lines come too, each naming its own.
pub(crate) async fn call_records(
    connector: &NetgsmConnector,
    cred: &Credential,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<InboundEventDraft>, ConnectorError> {
    let held = NetsippCred::of(cred, "read call records")?;
    if to < from {
        return Err(ConnectorError::permanent(
            "the call-record window ends before it starts",
        ));
    }
    let what = "the call records";
    let limit = PAGE.to_string();
    let mut out = Vec::new();
    for (start, end) in months(from, to) {
        let day = |d: Date| {
            d.format(DAY)
                .map_err(|_| ConnectorError::permanent("not a date Netsipp takes"))
        };
        let (start, end) = (day(start)?, day(end)?);
        for page in 1..=MAX_PAGES {
            let page = page.to_string();
            let url = connector.netsipp_url(
                &["v1", "reports", "conversation-details"],
                &[
                    ("start_date", &start),
                    ("end_date", &end),
                    ("limit", &limit),
                    ("page", &page),
                ],
            );
            let answer = connector
                .call(
                    Method::GET,
                    url,
                    Auth::Bearer(held.key),
                    &Body::Empty,
                    Retry::Reads,
                )
                .await?;
            let said = read(&answer, what, RECORDS, held.key)?;
            let rows = said["data"]
                .as_array()
                .or_else(|| said["data"]["data"].as_array())
                .ok_or_else(|| unreadable(&answer, what))?;
            out.extend(
                rows.iter()
                    .cloned()
                    .filter_map(record)
                    .filter(|r| r.occurred_at.is_none_or(|at| at >= from && at <= to)),
            );
            if rows.len() < PAGE {
                break;
            }
        }
    }
    Ok(out)
}

/// One row of the call records as a `cdr` call event; `None` for one without a call id.
fn record(mut row: Value) -> Option<InboundEventDraft> {
    webhook::scrub_recordings(&mut row);
    let unique_id = bare_unique_id(&pick(&row, &["linkedid"])?).to_owned();
    if unique_id.is_empty() {
        return None;
    }
    let direction = match pick(&row, &["direction"]).as_deref() {
        Some("1") => Some("inbound"),
        Some("2") => Some("outbound"),
        Some("3") => Some("internal"),
        _ => None,
    };
    let status = match pick(&row, &["status"]).as_deref() {
        Some("unanswered") => Some("no_answer"),
        Some("busy") => Some("busy"),
        Some("congestion" | "failed") => Some("not_started"),
        _ => None,
    };
    let at = pick(&row, &["date"])
        .and_then(|d| Date::parse(d.trim(), DAY).ok())
        .zip(clock(&row["time"]))
        .map(|(day, clock)| PrimitiveDateTime::new(day, clock).assume_offset(TR_OFFSET));
    // As a Netsantral record that never started: an id of its own, so it ends its call even when a
    // plain record of it was stored before.
    let reading = if status == Some("not_started") {
        "not_started"
    } else {
        "cdr"
    };
    Some(InboundEventDraft {
        external_id: format!("netgsm-call:{unique_id}:{reading}"),
        kind: EventKind::CallEvent,
        payload: json!({
            "scenario": "cdr",
            "unique_id": unique_id,
            "source": pick(&row, &["caller"]),
            "destination": pick(&row, &["called"]),
            "direction": direction,
            "status": status,
            "duration_sec": talked(&row),
            // Its link opens only with the key, and for an hour: nothing to keep.
            "recording": Value::Null,
            "raw": row,
        }),
        occurred_at: at,
    })
}

/// A clock time in a record.
fn clock(value: &Value) -> Option<Time> {
    Time::parse(value.as_str()?.trim(), CLOCK).ok()
}

/// The seconds talked in a record: a number, or a clock (`00:01:20`).
fn talked(row: &Value) -> Option<i64> {
    let keys = ["duration", "billsec", "talk_time"];
    pick_number(row, &keys).or_else(|| {
        keys.iter().find_map(|k| {
            let (h, m, s) = clock(&row[*k])?.as_hms();
            Some(i64::from(h) * 3600 + i64::from(m) * 60 + i64::from(s))
        })
    })
}

#[cfg(test)]
mod tests {
    use time::macros::{date, datetime};

    use super::*;

    #[test]
    fn a_window_over_a_months_end_is_asked_month_by_month() {
        assert_eq!(
            months(
                datetime!(2026-12-31 20:30 UTC),
                datetime!(2026-12-31 22:30 UTC)
            ),
            [
                (date!(2026 - 12 - 31), date!(2026 - 12 - 31)),
                (date!(2027 - 01 - 01), date!(2027 - 01 - 01)),
            ]
        );
        assert_eq!(
            months(
                datetime!(2026-12-25 08:00 UTC),
                datetime!(2026-12-25 10:00 UTC)
            ),
            [(date!(2026 - 12 - 25), date!(2026 - 12 - 25))]
        );
    }

    #[test]
    fn a_record_reads_in_turkish_time_without_its_links_secret() {
        let draft = record(json!({
            "date": "2026-12-25", "time": "13:05:10", "called": "05000000021",
            "caller": "05000000022", "line": "Ana hat", "status": "answered", "direction": 2,
            "linkedid": "sip1-1700000000.9", "duration": "00:01:20",
            "recording_url": "https://api.netsipp.com/v1/x?token=GIZLI",
        }))
        .unwrap();
        assert_eq!(draft.external_id, "netgsm-call:1700000000.9:cdr");
        assert_eq!(draft.occurred_at, Some(datetime!(2026-12-25 10:05:10 UTC)));
        assert_eq!(draft.payload["duration_sec"], 80);
        assert_eq!(draft.payload["direction"], "outbound");
        assert_eq!(draft.payload["status"], Value::Null);
        assert!(!draft.payload.to_string().contains("GIZLI"));
        let failed = record(json!({ "linkedid": "1.2", "status": "failed" })).unwrap();
        assert_eq!(failed.external_id, "netgsm-call:1.2:not_started");
        assert_eq!(failed.payload["status"], "not_started");
        assert!(record(json!({ "status": "answered" })).is_none());
    }
}

//! Netsantral, NetGSM's cloud PBX: placing calls (`originate`, `linkup`), ending them (`hangup`),
//! the queue statistics the probe reads (`queuestats`), and the call records
//! (`/netsantral/report` on the API host).
//!
//! The PBX verbs are `GET {pbx}/{username}/{verb}?username&password&…` over plain http (the
//! provider serves them no other way, see `jt_outbound`), so their URL holds the password and is
//! never logged or quoted. Placing a call:
//!
//! | `from_ext` | Verb | Rings first | Parameters |
//! |---|---|---|---|
//! | an extension (up to 6 digits) | `originate` | the extension | `customer_num`, `internal_num`, `pbxnum` |
//! | a phone number (10 digits or more) | `linkup` | the rep's own phone (no extension or softphone needed) | `caller`, `called` |
//!
//! What the rep gave decides; `public["call_mode"]` (`"originate"`, the default, or `"linkup"`)
//! only settles 7 to 9 digits, which may be either.
//!
//! both with `trunk` (the number the person sees: the credential's, else the PBX's own number
//! `pbxnum`; one of them is required), `ring_timeout=30`, `wait_response=1`,
//! `originate_order=if` and a fresh `crm_id`, which is the receipt's provider id and which the
//! call events carry. `originate` passes `caller_record=1` and `called_record=1` only when
//! `public["recording_allowed"]` is the boolean `true` (the workspace's recording policy);
//! `linkup` never does, since there they name a sound file to play.
//!
//! **Numbers** go out as the PBX dials them: a Turkish one with its leading zero (`05…`, never
//! `905…`), another country's after `00`; the trunk is the bare number (`850…`).
//!
//! **Waiting.** With `wait_response=1` NetGSM answers once the rep's side picked up, with the
//! call's `unique_id`, or says why it did not. With `0` it answers "queued" at once, which says
//! nothing about whether a phone rang. An answer that does not come within [`PLACE_TIMEOUT`]
//! leaves the call open: its events or its record tell the rest.
//!
//! Placing a call and hanging up are actions: sent once, never retried by the adapter (a second
//! `originate` would ring the customer twice). `queuestats` and the call records are reads,
//! retried when no answer arrived. `hangup` takes the PBX's own call id (`unique_id`, from the call
//! events), never the `crm_id` a placed call's receipt carries: an id shaped like a `crm_id` (32
//! hex digits) is refused.
//!
//! An answer is a JSON object (`{status, message, code?}`, an error naming `"Error"`, a success
//! code `00` accepted) or, on a 2xx answer, plain text led by a code (`00`–`02` accepted); a
//! failure with a code maps by the crate's table, the answer "Kullanici dogrulanamadi" (user not
//! verified) is `Auth`, any other failure `Permanent`. A non-2xx answer in plain text is read by
//! its HTTP status (a proxy's `502 Bad Gateway` is `Transient`).
//!
//! Call records keep no recording link's query string (it carries the provider's token), in the
//! normalised fields and in the `raw` copy alike (see [`crate::webhook`]).

use std::time::Duration;

use jt_app::ports::connectors::{CallReceipt, InboundEventDraft};
use jt_connector::{ConnectorError, Credential, EventKind};
use jt_outbound::{Method, StatusCode};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::NetgsmConnector;
use crate::client::{
    AUTH_HINT, Answer, Auth, Body, Retry, code_error, is_success, quoted, status_error, unreadable,
};
use crate::credential::PbxCred;
use crate::json::{pick, pick_number};
use crate::sms::phone_digits;
use crate::tr_time::{fmt_tr, parse_tr};
use crate::webhook;

/// How long the first leg rings, in seconds.
const RING_TIMEOUT: &str = "30";

/// How long the PBX may take to say that the first leg picked up: its ringing, and the time to
/// set the call up.
pub(crate) const PLACE_TIMEOUT: Duration = Duration::from_secs(45);

/// The longest extension taken, in digits.
const MAX_EXTENSION_DIGITS: usize = 16;

/// How a call is placed (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallMode {
    Originate,
    Linkup,
}

impl CallMode {
    pub(crate) fn of(public: &Value) -> Result<CallMode, ConnectorError> {
        match &public["call_mode"] {
            Value::Null => Ok(CallMode::Originate),
            Value::String(mode) if mode == "originate" => Ok(CallMode::Originate),
            Value::String(mode) if mode == "linkup" => Ok(CallMode::Linkup),
            _ => Err(ConnectorError::permanent(
                "call_mode is neither originate nor linkup",
            )),
        }
    }

    /// How a call from `from` is placed: an extension rings through the PBX, a phone number is
    /// rung itself, and `set` decides for a length that may be either.
    pub(crate) fn from_rep(from: &str, set: CallMode) -> CallMode {
        match from.bytes().filter(u8::is_ascii_digit).count() {
            0..=6 => CallMode::Originate,
            7..=9 => set,
            _ => CallMode::Linkup,
        }
    }
}

/// Whether the workspace's policy lets calls be recorded: `public["recording_allowed"]` is the
/// boolean `true`, nothing else.
fn recording_allowed(public: &Value) -> bool {
    public["recording_allowed"] == Value::Bool(true)
}

/// `ext` when it is an extension: 1 to 16 ASCII digits.
pub(crate) fn extension(ext: &str) -> Result<&str, ConnectorError> {
    let ext = ext.trim();
    let valid = !ext.is_empty()
        && ext.len() <= MAX_EXTENSION_DIGITS
        && ext.bytes().all(|b| b.is_ascii_digit());
    if valid {
        Ok(ext)
    } else {
        Err(ConnectorError::permanent("not a PBX extension"))
    }
}

/// A call's PBX id without the `sip<digits>-` prefix some deliveries carry.
pub(crate) fn bare_unique_id(id: &str) -> &str {
    let id = id.trim();
    if let Some(rest) = id
        .get(..3)
        .filter(|p| p.eq_ignore_ascii_case("sip"))
        .map(|_| &id[3..])
    {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && rest.as_bytes().get(digits) == Some(&b'-') {
            return &rest[digits + 1..];
        }
    }
    id
}

/// `number` as the PBX dials it: a Turkish number with its leading zero, another country's after
/// `00`, a short one (such as 444 numbers) as it is.
pub(crate) fn dialled(number: &str, what: &str) -> Result<String, ConnectorError> {
    let digits = phone_digits(number, what)?;
    if let Some(national) = turkish(&digits) {
        return Ok(format!("0{national}"));
    }
    let foreign = number.trim().starts_with('+') || digits.len() > 11;
    Ok(if foreign && !digits.starts_with("00") {
        format!("00{digits}")
    } else {
        digits
    })
}

/// The ten national digits of a Turkish number, written with or without `90` or `0`.
fn turkish(digits: &str) -> Option<&str> {
    let national = match digits.len() {
        14 => digits.strip_prefix("0090")?,
        12 => digits.strip_prefix("90")?,
        11 => digits.strip_prefix('0')?,
        10 => digits,
        _ => return None,
    };
    (!national.starts_with('0')).then_some(national)
}

/// The number a call goes out from: the credential's trunk, else the PBX's own number (NetGSM asks
/// for "your PBX number" here, and `pbxnum` may also be the PBX's name, which is no number).
fn outgoing_number(pbx: &PbxCred<'_>) -> Result<String, ConnectorError> {
    let digits = match pbx.trunk {
        Some(trunk) => phone_digits(trunk, "trunk"),
        None => pbx
            .pbxnum
            .and_then(|p| phone_digits(p, "PBX number").ok())
            .ok_or_else(|| ConnectorError::permanent("the PBX trunk is not set")),
    }?;
    Ok(turkish(&digits).unwrap_or(&digits).to_owned())
}

/// Places a call (see the module docs); the receipt's provider id is the call's `crm_id`.
pub(crate) async fn click_to_call(
    connector: &NetgsmConnector,
    cred: &Credential,
    public: &Value,
    from: &str,
    to: &str,
) -> Result<CallReceipt, ConnectorError> {
    let pbx = PbxCred::of(cred, "place calls")?;
    let mode = CallMode::from_rep(from, CallMode::of(public)?);
    let trunk = outgoing_number(&pbx)?;
    let called = dialled(to, "number to call")?;
    let crm_id = Uuid::now_v7().simple().to_string();
    let mut query: Vec<(&str, String)> = vec![
        ("username", pbx.username.to_owned()),
        ("password", pbx.password.to_owned()),
    ];
    let verb = match mode {
        CallMode::Originate => {
            query.push(("customer_num", called));
            query.push(("pbxnum", pbx.pbxnum.unwrap_or_default().trim().to_owned()));
            query.push(("internal_num", extension(from)?.to_owned()));
            "originate"
        }
        CallMode::Linkup => {
            query.push(("caller", dialled(from, "rep's number")?));
            query.push(("called", called));
            "linkup"
        }
    };
    query.push(("ring_timeout", RING_TIMEOUT.to_owned()));
    query.push(("crm_id", crm_id.clone()));
    query.push(("wait_response", "1".to_owned()));
    query.push(("originate_order", "if".to_owned()));
    query.push(("trunk", trunk));
    if mode == CallMode::Originate && recording_allowed(public) {
        query.push(("caller_record", "1".to_owned()));
        query.push(("called_record", "1".to_owned()));
    }
    let pairs: Vec<(&str, &str)> = query.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let url = connector.pbx_url(&[pbx.username, verb], &pairs);
    let answer = match connector
        .place(
            Method::GET,
            url,
            Auth::InRequest,
            &Body::Empty,
            connector.place_timeout,
        )
        .await?
    {
        Some(answer) => answer,
        None => {
            tracing::warn!(
                verb,
                crm_id,
                "the PBX did not say whether the call was answered"
            );
            return Ok(CallReceipt {
                provider_id: crm_id,
                call_id: None,
            });
        }
    };
    let object = match &answer.json {
        Some(Value::Array(items)) => items.first().unwrap_or(&Value::Null),
        Some(other) => other,
        None => &Value::Null,
    };
    tracing::info!(
        verb,
        crm_id,
        http = answer.status.as_u16(),
        code = pick(object, &["code"]).unwrap_or_default(),
        status = quoted(&pick(object, &["status"]).unwrap_or_default(), pbx.password),
        message = quoted(
            &pick(object, &["message"]).unwrap_or_default(),
            pbx.password
        ),
        "the PBX answered a call"
    );
    santral_outcome(&answer, verb, pbx.password)?;
    Ok(CallReceipt {
        provider_id: crm_id,
        call_id: pick(object, &["unique_id", "uniqueid", "callid"])
            .map(|id| bare_unique_id(&id).to_owned())
            .filter(|id| !id.is_empty()),
    })
}

/// Ends the live call whose PBX id is `call_id` (the `unique_id` of its call events).
pub(crate) async fn hangup(
    connector: &NetgsmConnector,
    cred: &Credential,
    call_id: &str,
) -> Result<(), ConnectorError> {
    let pbx = PbxCred::of(cred, "end calls")?;
    let unique_id = live_call(call_id, "hangup")?;
    let query = [
        ("username", pbx.username.to_owned()),
        ("password", pbx.password.to_owned()),
        ("unique_id", unique_id.to_owned()),
    ];
    pbx_call(connector, &pbx, "hangup", &query, Retry::Never).await?;
    Ok(())
}

/// Hands the live call whose PBX id is `call_id` over to extension `to` at once (`xfer`, the blind
/// transfer: whoever held it is let go).
pub(crate) async fn transfer(
    connector: &NetgsmConnector,
    cred: &Credential,
    call_id: &str,
    to: &str,
) -> Result<(), ConnectorError> {
    let pbx = PbxCred::of(cred, "transfer calls")?;
    let unique_id = live_call(call_id, "xfer")?;
    let query = [
        ("username", pbx.username.to_owned()),
        ("password", pbx.password.to_owned()),
        ("unique_id", unique_id.to_owned()),
        ("exten", extension(to)?.to_owned()),
    ];
    pbx_call(connector, &pbx, "xfer", &query, Retry::Never).await
}

/// The PBX's own id of a live call, for `verb`: never empty, never the receipt's `crm_id`.
pub(crate) fn live_call<'a>(call_id: &'a str, verb: &str) -> Result<&'a str, ConnectorError> {
    let unique_id = bare_unique_id(call_id);
    if unique_id.is_empty() {
        return Err(ConnectorError::permanent(format!("no call id for {verb}")));
    }
    if looks_like_crm_id(unique_id) {
        return Err(ConnectorError::permanent(format!(
            "{verb} takes the PBX's call id from the call events, not the crm_id of the receipt"
        )));
    }
    Ok(unique_id)
}

/// Whether `id` has the shape of a `crm_id` this adapter generates: 32 hex digits.
fn looks_like_crm_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The queue statistics of the PBX account behind `pbx`: the probe's cheap authenticated call.
/// Netsantral checks the credentials before the request: refused ones answer HTTP 401
/// "Kullanici dogrulanamadi". An account without a call queue answers `queuestats` HTTP 400
/// after accepting them (seen live), so that answer still proves the credentials.
pub(crate) async fn queuestats(
    connector: &NetgsmConnector,
    pbx: &PbxCred<'_>,
) -> Result<(), ConnectorError> {
    let query = [("username", pbx.username), ("password", pbx.password)];
    let url = connector.pbx_url(&[pbx.username, "queuestats"], &query);
    let answer = connector
        .call(
            Method::GET,
            url,
            Auth::InRequest,
            &Body::Empty,
            Retry::Reads,
        )
        .await?;
    if answer.status == StatusCode::BAD_REQUEST && !unverified_user(&answer.text) {
        return Ok(());
    }
    santral_outcome(&answer, "queuestats", pbx.password)
}

/// Sends `verb` with `query` to the PBX of `pbx` and reads its answer (see the module docs).
async fn pbx_call(
    connector: &NetgsmConnector,
    pbx: &PbxCred<'_>,
    verb: &str,
    query: &[(&str, String)],
    retry: Retry,
) -> Result<(), ConnectorError> {
    let pairs: Vec<(&str, &str)> = query.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let url = connector.pbx_url(&[pbx.username, verb], &pairs);
    let answer = connector
        .call(Method::GET, url, Auth::InRequest, &Body::Empty, retry)
        .await?;
    santral_outcome(&answer, verb, pbx.password)
}

/// Whether provider text names missing or wrong parameters ("Eksik yada yanlis parametre").
fn parameter_error(text: &str) -> bool {
    text.to_lowercase().contains("parametre")
}

/// Whether provider text says the user could not be verified ("Kullanici dogrulanamadi").
fn unverified_user(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("dogrulanamad") || lower.contains("doğrulanamad")
}

/// The error a failed Netsantral object `object` maps to: its code by the table, an unverified
/// user `Auth`, anything else `Permanent` quoting its message (scrubbed of `secret`).
fn santral_failure(object: &Value, what: &str, secret: &str, answer: &Answer) -> ConnectorError {
    let message = pick(object, &["message", "error", "status"]).unwrap_or_default();
    if let Some(code) = pick(object, &["code"]).filter(|c| !is_success(c)) {
        // Netsantral also answers code 30 for a request it cannot read ("Eksik yada yanlis
        // parametre"), where the SMS API's 30 refuses the credentials.
        if code == "30" && parameter_error(&message) {
            return ConnectorError::permanent(format!(
                "Netsantral code 30: missing or wrong parameters in {what}"
            ));
        }
        return code_error(&code, answer.retry_after);
    }
    if unverified_user(&message) {
        return ConnectorError::auth(AUTH_HINT);
    }
    ConnectorError::permanent(format!(
        "Netsantral refused {what}: {}",
        quoted(&message, secret)
    ))
}

/// Whether a Netsantral object reports a failure: a status code other than success, or a status
/// naming an error.
fn is_failure(object: &Value) -> bool {
    let coded = pick(object, &["code"]).is_some_and(|c| !is_success(&c));
    let status = object["status"].as_str().unwrap_or_default().to_lowercase();
    coded || ["error", "fail", "hata"].iter().any(|w| status.contains(w))
}

/// Reads the answer of `verb` (see the module docs).
fn santral_outcome(answer: &Answer, verb: &str, secret: &str) -> Result<(), ConnectorError> {
    let what = format!("the {verb}");
    if let Some(json) = &answer.json {
        let object = match json {
            Value::Array(items) => items.first().unwrap_or(&Value::Null),
            other => other,
        };
        if is_failure(object) {
            return Err(santral_failure(object, &what, secret, answer));
        }
        if let Some(e) = status_error(answer) {
            return Err(e);
        }
        if !answer.status.is_success() {
            return Err(unreadable(answer, &what));
        }
        if verb == "queuestats" || accepted(object, verb) {
            return Ok(());
        }
        return Err(ConnectorError::permanent(format!(
            "Netsantral did not accept {what}"
        )));
    }
    if let Some(e) = status_error(answer) {
        return Err(e);
    }
    if !answer.status.is_success() {
        return Err(unreadable(answer, &what));
    }
    let first = answer.text.split_whitespace().next().unwrap_or_default();
    if matches!(first, "00" | "01" | "02") {
        return Ok(());
    }
    if (2..=3).contains(&first.len()) && first.bytes().all(|b| b.is_ascii_digit()) {
        return Err(code_error(first, answer.retry_after));
    }
    if unverified_user(&answer.text) {
        return Err(ConnectorError::auth(AUTH_HINT));
    }
    Err(unreadable(answer, &what))
}

/// Whether a Netsantral object accepts `verb`: a success code, a call id, a queued or successful
/// status or message, or the verb echoed back as `response`.
fn accepted(object: &Value, verb: &str) -> bool {
    let status = object["status"].as_str().unwrap_or_default().to_lowercase();
    let message = object["message"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    let response = object["response"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    pick(object, &["code"]).is_some_and(|c| is_success(&c))
        || pick(object, &["unique_id", "uniqueid", "callid"]).is_some()
        || ["success", "queued", "accepted"]
            .iter()
            .any(|w| status.contains(w))
        || matches!(status.as_str(), "ok" | "00" | "01" | "02")
        || message.trim() == "success"
        || response == verb
}

impl NetgsmConnector {
    /// The call records of the PBX account behind `cred` from `from` to `to`, a Netsipp account's
    /// from Netsipp, a Netsantral account's from NetGSM's API
    /// (`POST /netsantral/report {usercode, password, startdate, stopdate}`, the dates in
    /// Turkish time), as call events with the ids the callback gives a call's `cdr` event
    /// (`netgsm-call:<unique id>:cdr`), so a poll never duplicates a push. The credentials travel
    /// in the body (NetGSM's form for this call). NetGSM serves it only to the account's allowed
    /// IP addresses.
    pub async fn call_records(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        if matches!(cred, Credential::NetsippPbx { .. }) {
            return crate::netsipp::call_records(self, cred, from, to).await;
        }
        let pbx = PbxCred::of(cred, "read call records")?;
        if to < from {
            return Err(ConnectorError::permanent(
                "the call-record window ends before it starts",
            ));
        }
        let body = Body::Json(json!({
            "usercode": pbx.username,
            "password": pbx.password,
            "startdate": fmt_tr(from),
            "stopdate": fmt_tr(to),
        }));
        let answer = self
            .call(
                Method::POST,
                self.api_url(&["netsantral", "report"], &[]),
                Auth::InRequest,
                &body,
                Retry::Reads,
            )
            .await?;
        let what = "the call records";
        let Some(json) = &answer.json else {
            if let Some(code) = answer.code().filter(|c| !is_success(c)) {
                if let Some(answered) = report_code(&code, &answer) {
                    return answered;
                }
                return Err(code_error(&code, answer.retry_after));
            }
            return Err(status_error(&answer).unwrap_or_else(|| unreadable(&answer, what)));
        };
        let records: Vec<&Value> = match json {
            Value::Array(items) => items.iter().collect(),
            Value::Object(object) => {
                if let Some(Value::Array(items)) = object.get("data").or(object.get("values")) {
                    items.iter().collect()
                } else if is_failure(json) || object.contains_key("error") {
                    if let Some(code) = pick(json, &["code"]).filter(|c| !is_success(c))
                        && let Some(answered) = report_code(&code, &answer)
                    {
                        return answered;
                    }
                    return Err(santral_failure(json, what, pbx.password, &answer));
                } else {
                    object.values().filter(|v| v.is_object()).collect()
                }
            }
            _ => Vec::new(),
        };
        if let Some(e) = status_error(&answer) {
            return Err(e);
        }
        Ok(records
            .into_iter()
            .cloned()
            .filter_map(call_record)
            .collect())
    }
}

/// What the call records' own codes mean (the "Görüşme Detayı (CDR)" table of
/// <https://www.netgsm.com.tr/netsantraldokuman/>): `40` is no call in the window, so no record;
/// `50` a date not in `ddMMyyyyHHmm`, `60` a window longer than 24 hours, `100` and `101` NetGSM's
/// limit of two queries a minute. `None` for another code, which the general table maps.
fn report_code(
    code: &str,
    answer: &Answer,
) -> Option<Result<Vec<InboundEventDraft>, ConnectorError>> {
    let answered = match code {
        "40" => Ok(Vec::new()),
        "50" => Err(ConnectorError::permanent(
            "Netsantral code 50: the call-record window's date format was refused",
        )),
        "60" => Err(ConnectorError::permanent(
            "Netsantral code 60: the call-record window is longer than 24 hours",
        )),
        "100" | "101" => Err(ConnectorError::throttle(answer.retry_after)),
        _ => return None,
    };
    Some(answered)
}

/// The fields of a call record. NetGSM answers `{uniqueid, values: [{date, source, destination,
/// duration, direction, …}]}`, one item per leg: the longest talked one tells how the call went. An
/// object under `values`, or a flat record, is read as it is.
fn legs(record: &Value) -> &Value {
    match &record["values"] {
        Value::Array(items) => items
            .iter()
            .filter(|leg| leg.is_object())
            .rev()
            .max_by_key(|leg| pick_number(leg, &DURATION_KEYS).unwrap_or(0))
            .unwrap_or(record),
        object @ Value::Object(_) => object,
        _ => record,
    }
}

/// The keys a call record's talked seconds come under.
const DURATION_KEYS: [&str; 4] = ["duration", "billsec", "sure", "talktime"];

/// NetGSM's direction codes ("Yön Açıklamaları") as (direction, whether the call was missed).
fn direction_of(code: &str) -> (String, bool) {
    match code.trim() {
        "0" => ("outbound".into(), false),
        "1" => ("inbound".into(), false),
        "2" => ("inbound".into(), true),
        "3" => ("outbound".into(), true),
        "4" => ("internal".into(), false),
        "5" => ("internal".into(), true),
        other => (other.to_lowercase(), false),
    }
}

/// One call record as a `cdr` call event, its recording links without their query strings;
/// `None` for an item with neither a call id nor a destination.
fn call_record(mut record: Value) -> Option<InboundEventDraft> {
    webhook::scrub_recordings(&mut record);
    let record = &record;
    let fields = legs(record);
    let id_keys = ["uniqueid", "unique_id", "id"];
    let unique_id = pick(record, &id_keys)
        .or_else(|| pick(fields, &id_keys))
        .map(|id| bare_unique_id(&id).to_owned());
    let destination = pick(
        fields,
        &["destination", "called", "callee", "dest", "aranan", "to"],
    );
    if unique_id.is_none() && destination.is_none() {
        return None;
    }
    let id_part = unique_id
        .clone()
        .unwrap_or_else(|| format!("digest-{}", webhook::digest(record)));
    let duration = pick_number(fields, &DURATION_KEYS);
    let direction = pick(fields, &["direction", "yon", "type"]).map(|d| direction_of(&d));
    let date = pick(fields, &["date", "tarih", "datetime", "calldate", "start"]);
    // A call the PBX could not start has the word `failed` where the number called would be.
    let never_started = destination
        .as_deref()
        .is_some_and(|d| d.trim().eq_ignore_ascii_case("failed"));
    // Such a record has an id of its own: one stored as a plain record, before this was told, is
    // read again and ends its call.
    let reading = if never_started { "not_started" } else { "cdr" };
    Some(InboundEventDraft {
        external_id: format!("netgsm-call:{id_part}:{reading}"),
        kind: EventKind::CallEvent,
        payload: json!({
            "scenario": "cdr",
            "unique_id": unique_id,
            "source": pick(fields, &["source", "caller", "src", "arayan", "from"]),
            "destination": destination,
            "direction": direction.as_ref().map(|(name, _)| name),
            "status": if never_started {
                Some("not_started")
            } else {
                direction
                    .as_ref()
                    .and_then(|(_, missed)| missed.then_some("no_answer"))
            },
            "duration_sec": duration,
            "recording": pick(fields, &["recording", "kayit", "record", "recordingurl"]),
            "raw": record,
        }),
        occurred_at: date.as_deref().and_then(parse_tr),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sip_prefixes_are_dropped_from_call_ids() {
        assert_eq!(bare_unique_id("sip3-1700000000.9"), "1700000000.9");
        assert_eq!(bare_unique_id("SIP12-abc"), "abc");
        assert_eq!(bare_unique_id(" 1700000000.9 "), "1700000000.9");
        assert_eq!(bare_unique_id("sip-1"), "sip-1");
        assert_eq!(bare_unique_id("sipx-1"), "sipx-1");
        assert_eq!(bare_unique_id("si"), "si");
        assert_eq!(bare_unique_id("ş"), "ş");
    }

    #[test]
    fn recording_needs_the_boolean_true() {
        assert!(recording_allowed(&json!({ "recording_allowed": true })));
        for no in [
            json!({}),
            json!({ "recording_allowed": "true" }),
            json!(null),
        ] {
            assert!(!recording_allowed(&no), "{no}");
        }
    }

    #[test]
    fn crm_ids_are_told_from_pbx_call_ids() {
        assert!(looks_like_crm_id(&Uuid::now_v7().simple().to_string()));
        assert!(!looks_like_crm_id("1700000000.9"));
        assert!(!looks_like_crm_id(&"z".repeat(32)));
    }

    #[test]
    fn what_the_rep_gave_decides_what_rings() {
        use CallMode::{Linkup, Originate};
        for set in [Originate, Linkup] {
            assert_eq!(CallMode::from_rep("101", set), Originate);
            assert_eq!(CallMode::from_rep("05000000022", set), Linkup);
            assert_eq!(CallMode::from_rep("5000000022", set), Linkup);
            assert_eq!(CallMode::from_rep("2120000", set), set);
        }
    }

    #[test]
    fn modes_and_extensions_are_checked() {
        assert_eq!(CallMode::of(&json!({})).unwrap(), CallMode::Originate);
        assert_eq!(
            CallMode::of(&json!({ "call_mode": "linkup" })).unwrap(),
            CallMode::Linkup
        );
        assert!(CallMode::of(&json!({ "call_mode": 1 })).is_err());
        assert_eq!(extension(" 101 ").unwrap(), "101");
        for bad in ["", "10a", "1/0", &"1".repeat(17)] {
            assert!(extension(bad).is_err(), "{bad}");
        }
    }
}

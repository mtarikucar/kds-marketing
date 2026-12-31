//! The Verimor adapter: a workspace's cloud PBX ("Bulut Santralim") over its API, behind the use
//! cases' [`Connector`] and [`Telephony`] ports, and the pure parser of what the PBX tells of its
//! calls ([`event`]).
//!
//! **Connecting.** The credential is a [`Credential::VerimorPbx`]: the PBX's API key and the one
//! of its numbers the line calls from. Every call carries the key as a parameter (how the API
//! takes it), so no address is ever logged or quoted in an error, and the key, which Verimor
//! repeats in its refusals, is taken out of what is quoted.
//!
//! - **Numbers** ([`Telephony::numbers`]): `GET /caller_ids`.
//! - **Probe**: the same, and the line's number must be among them. Its facts are `account_id` (the
//!   number: the capability's external id). A refused key is `Auth`.
//! - **Connection step** ([`Connector::on_connected`]): `POST /crm_integrations` tells the PBX to
//!   post its call events to `<public base>/hooks/verimor/<workspace id>/<token>`
//!   ([`jt_connector::verimor_hook_token`]). A PBX has one such address: one the business already
//!   gave to another system is left as it is, and the fact `events_address` says so (`taken`, else
//!   `set`). Verimor tries the address with an empty delivery before it takes it.
//! - **Retirement**: nothing; another line may still hold the key.
//!
//! **Calls** ([`Telephony::click_to_call`]). A rep's phone number is rung, then the customer's, and
//! the two are joined (`GET /bridge`); an extension is rung through the PBX (`GET /originate` with
//! `manual_answer`, so that a person picks up). Both answer once the rep's side picked up, or could
//! not be reached. The number shown is the line's. A call between two outside numbers is recorded
//! only when `public["recording_allowed"]` is `true`; whether an extension's calls are recorded is
//! set at the PBX. The receipt's ids are the call's uuid; an answer that was lost leaves the call to
//! be matched by its number, never placed twice.
//!
//! **Errors.** Verimor answers a refusal with `400` and a sentence. `Gecersiz anahtar` is `Auth`;
//! `429` `Throttle`; `5xx` `Transient`; anything else `Permanent`, quoted, cut, without the key or
//! a phone number.

pub mod event;

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jt_app::ports::connectors::{
    CallReceipt, Connector, InboundEventDraft, PlatformAppConfig, Telephony,
};
use jt_app::usecases::webhook::VERIMOR_HOOK_PATH;
use jt_connector::{ConnectorError, Credential, ProbeResult, Provider, verimor_hook_token};
use jt_outbound::{Egress, EgressError, EgressScope, Method, StatusCode};
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::macros::format_description;
use url::Url;
use uuid::Uuid;

/// The hosts the adapter reaches, exactly the `verimor` entries of `jt_outbound::FIXED_HOSTS`.
pub const VERIMOR_HOSTS: &[&str] = &["api.bulutsantralim.com"];

/// How long one call may take, connect to end of answer.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// How long the first leg rings, in seconds.
const RING_TIMEOUT: &str = "30";

/// How long the PBX may take to say that the first leg picked up: its ringing, and the time to
/// set the call up.
const PLACE_TIMEOUT: Duration = Duration::from_secs(45);

/// The longest extension: more digits are a phone number.
const MAX_EXTENSION_DIGITS: usize = 6;

/// The records read in one page (the most the API gives), and the most pages read.
const PAGE: &str = "100";
const MAX_PAGES: u64 = 20;

/// The largest answer of a call read, in bytes.
const MAX_ANSWER_BYTES: usize = 1 << 20;

/// The longest piece of Verimor's sentence quoted in a reason, in characters.
const MAX_QUOTED_CHARS: usize = 120;

/// The egress scope of every call.
const SCOPE: EgressScope = EgressScope::Connector("verimor");

/// Where the adapter sends its calls: the real host by default ([`VerimorBases::production`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerimorBases {
    /// The PBX's API, `https://api.bulutsantralim.com`.
    pub api: Url,
}

impl VerimorBases {
    /// The real host.
    pub fn production() -> VerimorBases {
        VerimorBases {
            api: Url::parse("https://api.bulutsantralim.com").expect("a valid Verimor base URL"),
        }
    }
}

/// The Verimor adapter. Cheap to share behind an `Arc`; it holds the egress client, the bases and
/// the platform's apps (for its public base URL, where the events are told to). It holds no
/// credential: each call is given one.
pub struct VerimorConnector {
    egress: Arc<Egress>,
    bases: VerimorBases,
    apps: Arc<dyn PlatformAppConfig>,
}

impl fmt::Debug for VerimorConnector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerimorConnector")
            .field("bases", &self.bases)
            .finish_non_exhaustive()
    }
}

/// Whether a call may have changed something at Verimor: one that got no answer after its request
/// is then `Unknown`, never tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Read,
    Commit,
}

impl VerimorConnector {
    /// The adapter over `egress`, sending to `bases`, reading the public base URL from `apps`.
    pub fn new(
        egress: Arc<Egress>,
        bases: VerimorBases,
        apps: Arc<dyn PlatformAppConfig>,
    ) -> VerimorConnector {
        VerimorConnector {
            egress,
            bases,
            apps,
        }
    }

    /// `<api>/<segments>`; the key goes in the query or the form, so it is never logged.
    fn url(&self, segments: &[&str]) -> Result<Url, ConnectorError> {
        let mut url = self.bases.api.clone();
        url.path_segments_mut()
            .map_err(|()| ConnectorError::permanent("the Verimor base URL cannot take a path"))?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }

    /// Calls `segments` with `key` and `fields` (a query, or a form for a `POST`), answering the
    /// text of its `200`.
    async fn call(
        &self,
        method: Method,
        segments: &[&str],
        key: &str,
        fields: &[(&str, &str)],
        effect: Effect,
        timeout: Duration,
    ) -> Result<String, ConnectorError> {
        let mut fields = fields.to_vec();
        fields.push(("key", key));
        let mut url = self.url(segments)?;
        let request = if method == Method::POST {
            self.egress.prepare(method, url).form(&fields)
        } else {
            url.query_pairs_mut().extend_pairs(&fields);
            self.egress.prepare(method, url)
        };
        let mut response = request
            .timeout(timeout)
            .send(SCOPE)
            .await
            .map_err(|e| egress_error(e, effect))?;
        let status = response.status();
        let mut raw = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    if raw.len() + chunk.len() > MAX_ANSWER_BYTES {
                        return Err(ConnectorError::permanent("Verimor's answer is too large"));
                    }
                    raw.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(_) if effect == Effect::Commit => {
                    return Err(ConnectorError::unknown(
                        "Verimor's answer broke off: the outcome is unknown",
                    ));
                }
                Err(_) => return Err(ConnectorError::transient("Verimor's answer broke off")),
            }
        }
        answer(status, &String::from_utf8_lossy(&raw), key)
    }

    async fn read(
        &self,
        segments: &[&str],
        key: &str,
        fields: &[(&str, &str)],
    ) -> Result<Value, ConnectorError> {
        let text = self
            .call(
                Method::GET,
                segments,
                key,
                fields,
                Effect::Read,
                CALL_TIMEOUT,
            )
            .await?;
        serde_json::from_str(&text)
            .map_err(|_| ConnectorError::permanent("Verimor's answer cannot be read"))
    }

    /// Where the PBX of `ws` tells its calls to; and what every address of that workspace begins
    /// with.
    fn hook_url(&self, ws: WorkspaceId, key: &str) -> Result<(String, String), ConnectorError> {
        let mut url = self.apps.public_base_url().ok_or_else(|| {
            ConnectorError::permanent(
                "the server has no public base URL, so Verimor cannot deliver to it",
            )
        })?;
        url.path_segments_mut()
            .map_err(|()| ConnectorError::permanent("the public base URL cannot take a path"))?
            .pop_if_empty()
            .extend(VERIMOR_HOOK_PATH.trim_start_matches('/').split('/'))
            .push(&ws.to_string());
        let ours = format!("{url}/");
        Ok((format!("{ours}{}", verimor_hook_token(key, ws)), ours))
    }

    /// The numbers the PBX calls from, as it lists them.
    async fn caller_ids(&self, key: &str) -> Result<Vec<String>, ConnectorError> {
        let listed = self.read(&["caller_ids"], key, &[]).await?;
        let listed = listed
            .as_array()
            .ok_or_else(|| ConnectorError::permanent("Verimor's list of numbers cannot be read"))?;
        let mut numbers = Vec::with_capacity(listed.len());
        for number in listed.iter().filter_map(Value::as_str) {
            let digits = event::digits(number);
            let number = event::turkish(&digits).map_or(digits.clone(), |n| format!("90{n}"));
            if !number.is_empty() && !numbers.contains(&number) {
                numbers.push(number);
            }
        }
        Ok(numbers)
    }

    /// Does `segments` to the live call `call_id`.
    async fn act(
        &self,
        cred: &Credential,
        action: &str,
        call_id: &str,
        fields: &[(&str, &str)],
    ) -> Result<(), ConnectorError> {
        let (key, _) = pbx(cred)?;
        let id = call_id.trim();
        if !event::call_id_ok(id) {
            return Err(ConnectorError::permanent("not a Verimor call id"));
        }
        let said = self
            .call(
                Method::GET,
                &[action, id],
                key,
                fields,
                Effect::Commit,
                CALL_TIMEOUT,
            )
            .await?;
        if said.trim_start().starts_with("-ERR") {
            return Err(refusal(&said, key));
        }
        Ok(())
    }
}

/// The key and the number of `cred`; any other credential is refused, without a call.
fn pbx(cred: &Credential) -> Result<(&str, &str), ConnectorError> {
    match cred {
        Credential::VerimorPbx { key, number } if !key.trim().is_empty() => {
            Ok((key.trim(), number))
        }
        _ => Err(ConnectorError::auth(
            "a Verimor PBX connects with its API key",
        )),
    }
}

/// The workspace a capability's `public` names.
fn workspace_of(public: &Value) -> Result<WorkspaceId, ConnectorError> {
    public["workspace_id"]
        .as_str()
        .and_then(|s| s.parse::<WorkspaceId>().ok())
        .ok_or_else(|| ConnectorError::permanent("the capability names no workspace"))
}

/// `number` as Verimor dials it: a Turkish number after `90`, another country's after `00`, a short
/// one (such as 444 numbers) as it is.
fn dialled(number: &str) -> Result<String, ConnectorError> {
    let digits = event::digits(number);
    if !(3..=18).contains(&digits.len()) {
        return Err(ConnectorError::permanent("not a phone number"));
    }
    if let Some(national) = event::turkish(&digits) {
        return Ok(format!("90{national}"));
    }
    let foreign = number.trim().starts_with('+') || digits.len() > 11;
    Ok(if foreign && !digits.starts_with("00") {
        format!("00{digits}")
    } else {
        digits
    })
}

/// An egress failure as a [`ConnectorError`] (no URL in it).
fn egress_error(e: EgressError, effect: Effect) -> ConnectorError {
    match e {
        EgressError::Transport(err) if err.is_connect() => {
            ConnectorError::transient("the call to Verimor could not connect; nothing was sent")
        }
        EgressError::Transport(_) if effect == Effect::Commit => ConnectorError::unknown(
            "the call to Verimor got no answer after the request may have reached it: the \
             outcome is unknown, so it was not sent again",
        ),
        EgressError::Transport(err) if err.is_timeout() => {
            ConnectorError::transient("the call to Verimor timed out")
        }
        EgressError::Transport(_) => ConnectorError::transient("the call to Verimor got no answer"),
        EgressError::NotPublic { .. } => {
            ConnectorError::transient("the Verimor host resolved to no public address")
        }
        EgressError::HostNotAllowed { .. } => {
            ConnectorError::permanent("the Verimor host is not allowed for the verimor connector")
        }
        EgressError::Resting { wait, .. } => {
            ConnectorError::transient(jt_outbound::rests("Verimor", wait))
        }
        EgressError::Socket => ConnectorError::transient("outbound socket failed"),
        EgressError::Build(_) => {
            ConnectorError::permanent("the call to Verimor could not be built")
        }
    }
}

/// Verimor's answer `text` (with HTTP `status`) as it is, or the error it says.
fn answer(status: StatusCode, text: &str, key: &str) -> Result<String, ConnectorError> {
    if status.is_success() {
        return Ok(text.to_owned());
    }
    let said = quoted(text, key);
    Err(match status.as_u16() {
        429 => ConnectorError::throttle(None),
        401 | 403 => ConnectorError::auth(format!("Verimor refused the key: {said}")),
        500..=599 => ConnectorError::transient(format!("Verimor failed ({status}): {said}")),
        _ => refusal(text, key),
    })
}

/// Verimor's sentence as the error it says.
fn refusal(text: &str, key: &str) -> ConnectorError {
    let said = quoted(text, key);
    let plain = said.to_lowercase();
    if plain.contains("gecersiz anahtar") || plain.contains("geçersiz anahtar") {
        ConnectorError::auth("Verimor does not know this API key (Gecersiz anahtar)")
    } else {
        ConnectorError::permanent(format!("Verimor refused: {said}"))
    }
}

/// Verimor's text fit for a reason: one line, without the key, runs of seven digits or more (phone
/// numbers) masked, cut.
fn quoted(text: &str, key: &str) -> String {
    let text = text.replace(key, "***");
    let mut out = String::new();
    let mut run = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            run.push(c);
            continue;
        }
        out.push_str(if run.len() >= 7 { "***" } else { &run });
        run.clear();
        out.push(if c.is_control() { ' ' } else { c });
    }
    out.trim().chars().take(MAX_QUOTED_CHARS).collect()
}

#[async_trait]
impl Connector for VerimorConnector {
    fn provider(&self) -> Provider {
        Provider::Verimor
    }

    fn hosts(&self) -> &'static [&'static str] {
        VERIMOR_HOSTS
    }

    async fn probe(&self, cred: &Credential, _public: &Value) -> ProbeResult {
        let started = Instant::now();
        let elapsed = || u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        let (key, number) = match pbx(cred) {
            Ok(held) => held,
            Err(e) => return ProbeResult::failure(elapsed(), e),
        };
        match self.caller_ids(key).await {
            Ok(numbers) if numbers.iter().any(|n| n == number) => {
                ProbeResult::success(elapsed(), json!({ "account_id": number }))
            }
            Ok(_) => ProbeResult::failure(
                elapsed(),
                ConnectorError::permanent("the line's number is not among the PBX's numbers"),
            ),
            Err(e) => ProbeResult::failure(elapsed(), e),
        }
    }

    async fn on_connected(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Value, ConnectorError> {
        let (key, _) = pbx(cred)?;
        let (address, ours) = self.hook_url(workspace_of(public)?, key)?;
        let set = self.read(&["crm_integrations"], key, &[]).await?;
        let held = set["notification_url"].as_str().unwrap_or_default().trim();
        if !held.is_empty() && !held.starts_with(&ours) {
            return Ok(json!({ "events_address": "taken" }));
        }
        let told = ["ringing", "answered", "hangup"]
            .iter()
            .all(|event| set[event] == "on");
        if held != address || !told {
            self.call(
                Method::POST,
                &["crm_integrations"],
                key,
                &[
                    ("ringing", "on"),
                    ("answered", "on"),
                    ("hangup", "on"),
                    ("notification_url", &address),
                ],
                // Written again as it is, it changes nothing.
                Effect::Read,
                CALL_TIMEOUT,
            )
            .await?;
        }
        Ok(json!({ "events_address": "set" }))
    }

    async fn refresh(&self, _cred: &Credential) -> Result<Option<Credential>, ConnectorError> {
        // An API key does not expire.
        Ok(None)
    }

    async fn revoke(&self, _cred: &Credential) -> Result<(), ConnectorError> {
        Ok(())
    }
}

#[async_trait]
impl Telephony for VerimorConnector {
    async fn click_to_call(
        &self,
        cred: &Credential,
        public: &Value,
        from_ext: &str,
        to: &str,
    ) -> Result<CallReceipt, ConnectorError> {
        let (key, number) = pbx(cred)?;
        let destination = dialled(to)?;
        let from = event::digits(from_ext);
        if from.is_empty() {
            return Err(ConnectorError::permanent("not a PBX extension"));
        }
        let recorded = if public["recording_allowed"] == Value::Bool(true) {
            "true"
        } else {
            "false"
        };
        let common = [
            ("destination", destination.as_str()),
            ("caller_id", number),
            ("timeout", RING_TIMEOUT),
        ];
        let source;
        let (action, own) = if from.len() <= MAX_EXTENSION_DIGITS {
            (
                "originate",
                [("extension", from.as_str()), ("manual_answer", "true")],
            )
        } else {
            source = dialled(from_ext)?;
            (
                "bridge",
                [("source", source.as_str()), ("recording_enabled", recorded)],
            )
        };
        let fields: Vec<(&str, &str)> = own.into_iter().chain(common).collect();
        let said = self
            .call(
                Method::GET,
                &[action],
                key,
                &fields,
                Effect::Commit,
                PLACE_TIMEOUT,
            )
            .await;
        match said {
            Ok(id) if event::call_id_ok(id.trim()) => {
                let id = id.trim().to_owned();
                Ok(CallReceipt {
                    provider_id: id.clone(),
                    call_id: Some(id),
                })
            }
            Ok(said) => Err(refusal(&said, key)),
            // The phone may be ringing: the call is matched by its number once it is told of.
            Err(ConnectorError::Unknown { .. }) => Ok(CallReceipt {
                provider_id: Uuid::now_v7().to_string(),
                call_id: None,
            }),
            Err(e) => Err(e),
        }
    }

    async fn hangup(&self, cred: &Credential, call_id: &str) -> Result<(), ConnectorError> {
        self.act(cred, "hangup", call_id, &[]).await
    }

    async fn transfer(
        &self,
        cred: &Credential,
        call_id: &str,
        to_ext: &str,
    ) -> Result<(), ConnectorError> {
        let to = to_ext.trim();
        if to.is_empty()
            || to.len() > MAX_EXTENSION_DIGITS
            || !to.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(ConnectorError::permanent("not a PBX extension"));
        }
        self.act(cred, "transfer", call_id, &[("user_number", to)])
            .await
    }

    async fn call_records(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        let (key, number) = pbx(cred)?;
        let form = format_description!("[year]-[month]-[day] [hour]:[minute]:[second] UTC");
        let stamp = |at: OffsetDateTime| {
            at.to_offset(time::UtcOffset::UTC)
                .format(&form)
                .map_err(|_| ConnectorError::permanent("not a time Verimor takes"))
        };
        let (from, to) = (stamp(from)?, stamp(to)?);
        let mut out = Vec::new();
        for page in 1..=MAX_PAGES {
            let page_text = page.to_string();
            let read = self
                .read(
                    &["cdrs"],
                    key,
                    &[
                        ("start_stamp_from", &from),
                        ("start_stamp_to", &to),
                        ("limit", PAGE),
                        ("page", &page_text),
                    ],
                )
                .await?;
            let rows = read["cdrs"].as_array().ok_or_else(|| {
                ConnectorError::permanent("Verimor's call records cannot be read")
            })?;
            out.extend(rows.iter().filter_map(|row| event::record(row, number)));
            let pages = read["pagination"]["total_pages"].as_u64().unwrap_or(1);
            if rows.is_empty() || page >= pages {
                break;
            }
        }
        Ok(out)
    }

    async fn numbers(&self, cred: &Credential) -> Result<Vec<String>, ConnectorError> {
        let (key, _) = pbx(cred)?;
        self.caller_ids(key).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_dialled_as_verimor_takes_them() {
        for (given, dialled_as) in [
            ("0532 000 00 01", "905320000001"),
            ("+905320000001", "905320000001"),
            ("+49 30 27590915", "00493027590915"),
            ("00493027590915", "00493027590915"),
            ("4440000", "4440000"),
        ] {
            assert_eq!(dialled(given).unwrap(), dialled_as, "{given}");
        }
        assert!(dialled("x").is_err());
    }

    #[test]
    fn a_refusal_never_repeats_the_key_or_a_number() {
        let refused = answer(StatusCode::BAD_REQUEST, "Gecersiz anahtar: K1-2", "K1-2");
        let Err(e @ ConnectorError::Auth { .. }) = refused else {
            panic!("{refused:?}");
        };
        assert!(!e.to_string().contains("K1-2"));
        let e = answer(
            StatusCode::BAD_REQUEST,
            "invalid destination: 905320000001 K1-2\n",
            "K1-2",
        )
        .unwrap_err();
        assert!(matches!(e, ConnectorError::Permanent { .. }));
        assert!(
            e.to_string().contains("invalid destination: *** ***"),
            "{e}"
        );
        assert!(matches!(
            answer(StatusCode::BAD_GATEWAY, "<html>", "K"),
            Err(ConnectorError::Transient { .. })
        ));
    }
}

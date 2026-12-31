//! `GET /hooks/meta` (the verification handshake) and `POST /hooks/meta` (signed deliveries); see
//! the crate docs for the answers.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

use axum::body::Body;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use jt_app::ports::connectors::OAuthCallback;
use jt_app::usecases::webhook::{self, AccountEvent, AccountRoute, Delivery};
use jt_connector::{META_SIGNATURE_HEADER, Provider, meta_signature_ok, meta_verify_token_ok};
use jt_meta::webhook::{
    KIND_HINT_INSTAGRAM, KIND_HINT_WHATSAPP_ACCOUNT, Origin, ParseError, kinds_of_hint, parse,
    scoped_body,
};

use crate::{DISABLED_META, META_BODY_LIMIT, UNPARSEABLE_META, UNROUTED_META, WebhookState, raw};

/// What Meta is answered once a delivery is handled.
const RECEIVED: &str = "EVENT_RECEIVED";

/// The logged reason of an event dropped because no workspace holds its account connected.
const UNROUTED: &str = "unrouted";
/// The logged reason of an event dropped because the workspace holding its account is suspended.
const INACTIVE: &str = "inactive";
/// The logged reason of a comment dropped because its capability's comments are not enabled.
const DISABLED: &str = "comments_not_enabled";
/// The logged reason of an event of the login its Instagram account left behind.
const SUPERSEDED: &str = "superseded_login";

/// The longest `hub.challenge` echoed back.
const MAX_CHALLENGE_CHARS: usize = 256;

/// The verification handshake: the challenge, as `text/plain`, for the platform's verify token
/// and `hub.mode=subscribe`; `403` otherwise (a challenge that is not a plain token of at most
/// [`MAX_CHALLENGE_CHARS`] letters, digits, `-`, `_` or `.` included: Meta sends a number, and
/// nothing else is reflected); `404` while no Meta app is configured.
pub(crate) async fn verify(
    State(state): State<WebhookState>,
    RawQuery(query): RawQuery,
) -> Response {
    let Some(app) = state.deps.apps.meta_app() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (mut mode, mut token, mut challenge) = (None, None, None);
    for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match key.as_ref() {
            "hub.mode" => mode = Some(value.into_owned()),
            "hub.verify_token" => token = Some(value.into_owned()),
            "hub.challenge" => challenge = Some(value.into_owned()),
            _ => {}
        }
    }
    match (mode.as_deref(), token, challenge) {
        (Some("subscribe"), Some(token), Some(challenge))
            if meta_verify_token_ok(&app.verify_token, &token) && plain(&challenge) =>
        {
            (StatusCode::OK, challenge).into_response()
        }
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

/// Whether `challenge` may be echoed: 1 to [`MAX_CHALLENGE_CHARS`] letters, digits, `-`, `_` or
/// `.`.
fn plain(challenge: &str) -> bool {
    (1..=MAX_CHALLENGE_CHARS).contains(&challenge.len())
        && challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// A signed delivery (see the crate docs).
pub(crate) async fn receive(
    State(state): State<WebhookState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let deps = state.deps.as_ref();
    let Some(app) = deps.apps.meta_app() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(signature) = headers
        .get(META_SIGNATURE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let raw = match raw::read(body, META_BODY_LIMIT).await {
        Ok(raw) => raw,
        Err(e) => return e.status().into_response(),
    };
    // Both secrets are tried, every time: how long a refusal takes tells nothing.
    let instagram = deps.apps.instagram_app();
    let by_meta = meta_signature_ok(app.app_secret.as_bytes(), &raw, &signature);
    let by_instagram =
        instagram.is_some_and(|ig| meta_signature_ok(ig.app_secret.as_bytes(), &raw, &signature));
    // Which app's webhook it is, where that is certain (one secret may serve both).
    let signer = match (by_meta, by_instagram) {
        (false, false) => return StatusCode::UNAUTHORIZED.into_response(),
        (true, false) => Some(OAuthCallback::Meta),
        (false, true) => Some(OAuthCallback::Instagram),
        (true, true) => None,
    };
    let parsed = match parse(&raw) {
        Ok(parsed) => parsed,
        Err(e) => {
            UNPARSEABLE_META.fetch_add(1, Ordering::Relaxed);
            deps.ops_signals
                .webhook(jt_app::ports::ops::WebhookOutcome::Unresolved);
            tracing::warn!(
                provider = "meta",
                reason = parse_reason(&e),
                "signed webhook body is not a webhook the parser knows: acknowledged, nothing stored"
            );
            return received();
        }
    };
    if parsed.is_empty() {
        // A valid entry list can still lose every item to missing routing IDs or unknown
        // event shapes. Count the request once, regardless of how many entries it held.
        let has_entries = serde_json::from_slice::<serde_json::Value>(&raw)
            .ok()
            .and_then(|body| {
                body.get("entry")
                    .and_then(|v| v.as_array())
                    .map(|v| !v.is_empty())
            })
            .unwrap_or(false);
        if has_entries {
            deps.ops_signals
                .webhook(jt_app::ports::ops::WebhookOutcome::Unresolved);
            tracing::warn!(
                provider = "meta",
                reason = "no_routable_events",
                "signed webhook acknowledged, nothing stored"
            );
        }
        return received();
    }
    let hints: Vec<&'static str> = parsed.iter().map(|p| p.kind_hint).collect();
    let origins: Vec<Origin> = parsed.iter().map(|p| p.origin).collect();
    // Each workspace keeps only the part of the body its own events came from.
    let scoped = |own: &[usize]| {
        let keep: BTreeSet<Origin> = own
            .iter()
            .filter_map(|&i| origins.get(i).copied())
            .collect();
        scoped_body(&raw, &keep)
    };
    let events = parsed
        .into_iter()
        .map(|p| AccountEvent {
            kind_keys: kinds_of_hint(p.kind_hint),
            route: match (p.kind_hint, signer) {
                (KIND_HINT_WHATSAPP_ACCOUNT, _) => AccountRoute::WhatsappBusinessAccount,
                (KIND_HINT_INSTAGRAM, Some(signer)) => AccountRoute::SignedBy(signer),
                _ => AccountRoute::ExternalId,
            },
            external_account_id: p.external_account_id,
            draft: p.event,
        })
        .collect();
    match webhook::receive_for_accounts(deps, Provider::Meta, events, &scoped).await {
        Ok(deliveries) => {
            // One warning per reason and kind of account, however many events a delivery drops.
            let mut dropped: BTreeMap<(&'static str, &'static str), u64> = BTreeMap::new();
            let mut disabled = 0u64;
            let mut superseded = 0u64;
            for (delivery, kind_hint) in deliveries.iter().zip(hints) {
                let reason = match delivery {
                    Delivery::Unrouted => UNROUTED,
                    Delivery::Inactive => INACTIVE,
                    Delivery::Disabled => {
                        disabled += 1;
                        continue;
                    }
                    Delivery::Superseded => {
                        superseded += 1;
                        continue;
                    }
                    Delivery::Stored(_) | Delivery::Duplicate => continue,
                };
                *dropped.entry((reason, kind_hint)).or_default() += 1;
            }
            if disabled > 0 {
                DISABLED_META.fetch_add(disabled, Ordering::Relaxed);
                tracing::warn!(
                    provider = "meta",
                    reason = DISABLED,
                    events = disabled,
                    "comment events for an account whose comments are not enabled: dropped"
                );
            }
            if superseded > 0 {
                tracing::warn!(
                    provider = "meta",
                    reason = SUPERSEDED,
                    events = superseded,
                    "webhook events of the login an Instagram account left behind: dropped"
                );
            }
            for ((reason, kind_hint), events) in dropped {
                UNROUTED_META.fetch_add(events, Ordering::Relaxed);
                tracing::warn!(
                    provider = "meta",
                    reason,
                    kind_hint,
                    events,
                    "{}",
                    match reason {
                        INACTIVE =>
                            "webhook events for an account of a suspended workspace: dropped",
                        _ => "webhook events for an account no workspace holds connected: dropped",
                    }
                );
            }
            received()
        }
        Err(e) => {
            tracing::error!(
                tags.module = jt_app::usecases::modules::INBOX,
                provider = "meta",
                code = e.code.as_str(),
                "cannot store webhook events; the provider will redeliver"
            );
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `200 EVENT_RECEIVED`.
fn received() -> Response {
    (StatusCode::OK, RECEIVED).into_response()
}

/// Why a signed body was not parsed, without anything it said.
fn parse_reason(e: &ParseError) -> &'static str {
    match e {
        ParseError::NotJson => "not_json",
        ParseError::NoObject => "no_object",
        ParseError::UnknownObject(_) => "unknown_object",
        ParseError::NoEntries => "no_entries",
    }
}

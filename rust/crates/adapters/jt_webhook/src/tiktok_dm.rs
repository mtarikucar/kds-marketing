//! `POST /hooks/tiktok_dm`: TikTok's Business Messaging webhooks; see the crate docs for the
//! answers.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use jt_app::ports::ops::WebhookOutcome;
use jt_app::usecases::inbox::tiktok::{Hint, spawn_read_back};
use jt_app::usecases::webhook::{self, Delivery, TiktokDmRouted};
use jt_connector::{TIKTOK_SIGNATURE_HEADER, TIKTOK_SIGNATURE_TOLERANCE, tiktok_signature_check};
use jt_tiktok::webhook_dm::parse;

use crate::{
    BADLY_SIGNED_TIKTOK_DM, DROPPED_TIKTOK_DM, REJECTED_TIKTOK_DM, THROTTLED_TIKTOK_DM,
    TIKTOK_BODY_LIMIT, UNSIGNED_TIKTOK_DM, WebhookState, raw,
};

/// Whether a direct message delivery is taken only with a valid `TikTok-Signature` (see the crate
/// docs). Off: TikTok documents no signature for these webhooks, and a delivery is only a hint
/// (the conversation is read back with the account's own token, nothing of the delivery is
/// taken), so a missing, malformed, foreign or stale signature is counted and warned of, and the
/// delivery read all the same: real messages are never dropped for a secret rotated at TikTok or
/// a scheme it changed. On: such a delivery is `401` and nothing is read. Turn it on only once
/// TikTok signs every delivery with the messaging app's secret, as a capture shows.
pub const TIKTOK_DM_REQUIRE_SIGNATURE: bool = false;

/// The least time between two warnings of one kind, in seconds.
const WARNING_EVERY_S: i64 = 60;

/// When the last warning about a refused delivery was written (Unix seconds by the deps' clock).
static LAST_REFUSAL_WARNING: AtomicI64 = AtomicI64::new(i64::MIN);
/// When the last warning about an unsigned delivery was written.
static LAST_UNSIGNED_WARNING: AtomicI64 = AtomicI64::new(i64::MIN);
/// When the last warning about a badly signed delivery was written.
static LAST_BAD_SIGNATURE_WARNING: AtomicI64 = AtomicI64::new(i64::MIN);

/// What a delivery's `TikTok-Signature` header says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Signed {
    /// The messaging app's secret's, over this body, recent.
    Valid,
    /// No header.
    Absent,
    /// Malformed, not the body's, or stale (the check's reason).
    Bad(&'static str),
}

/// Whether a delivery signed as `signed` is taken (`Ok`) or refused with a reason (`Err`), with
/// signatures required (`require`, [`TIKTOK_DM_REQUIRE_SIGNATURE`]) or not.
fn admit(require: bool, signed: Signed) -> Result<(), &'static str> {
    match signed {
        Signed::Valid => Ok(()),
        Signed::Absent if require => Err("missing_header"),
        Signed::Bad(reason) if require => Err(reason),
        Signed::Absent | Signed::Bad(_) => Ok(()),
    }
}

/// Whether a warning guarded by `last` may be written at `now` (at most one a minute).
fn may_warn(last: &AtomicI64, now: i64) -> bool {
    let before = last.load(Ordering::Relaxed);
    now.saturating_sub(before) >= WARNING_EVERY_S
        && last
            .compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
}

/// A delivery refused before anything was read back, `401`: counted ([`REJECTED_TIKTOK_DM`]),
/// and a warning naming only `reason` (`no_app`; with signatures required `missing_header`,
/// `malformed`, `mismatch`, `stale`), at most once a minute.
fn refused(now: i64, reason: &'static str) -> Response {
    REJECTED_TIKTOK_DM.fetch_add(1, Ordering::Relaxed);
    if may_warn(&LAST_REFUSAL_WARNING, now) {
        tracing::warn!(
            provider = "tiktok",
            hook = "tiktok_dm",
            reason,
            refused = REJECTED_TIKTOK_DM.load(Ordering::Relaxed),
            "a direct message webhook delivery was refused: 401, nothing read (one warning a minute)"
        );
    }
    StatusCode::UNAUTHORIZED.into_response()
}

/// A delivery acknowledged and dropped: counted ([`DROPPED_TIKTOK_DM`]), `200`.
fn dropped(deps: &jt_app::usecases::Deps, reason: &'static str) -> Response {
    DROPPED_TIKTOK_DM.fetch_add(1, Ordering::Relaxed);
    deps.ops_signals.webhook(WebhookOutcome::Unrouted);
    tracing::debug!(
        provider = "tiktok",
        hook = "tiktok_dm",
        reason,
        "a direct message webhook delivery was acknowledged and dropped"
    );
    received()
}

/// A delivery (see the crate docs).
pub(crate) async fn receive(
    State(state): State<WebhookState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let deps = state.deps.as_ref();
    let now = deps.clock.now();
    let Some(app) = deps.apps.tiktok_dm_app() else {
        return refused(now.unix_timestamp(), "no_app");
    };
    let signature = headers
        .get(TIKTOK_SIGNATURE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let raw = match raw::read(body, TIKTOK_BODY_LIMIT).await {
        Ok(raw) => raw,
        Err(e) => return e.status().into_response(),
    };
    // A signature, when TikTok sends one, is checked over this body with the app's secret; TikTok
    // documents none for these webhooks, and a delivery is only ever a hint, so one missing or
    // failing is counted and the delivery read all the same unless signatures are required.
    let signed = match signature {
        Some(signature) => match tiktok_signature_check(
            app.secret.as_bytes(),
            &raw,
            &signature,
            now,
            TIKTOK_SIGNATURE_TOLERANCE,
        ) {
            Ok(()) => Signed::Valid,
            Err(e) => Signed::Bad(e.reason()),
        },
        None => Signed::Absent,
    };
    if let Err(reason) = admit(TIKTOK_DM_REQUIRE_SIGNATURE, signed) {
        return refused(now.unix_timestamp(), reason);
    }
    match signed {
        Signed::Valid => {}
        Signed::Absent => {
            UNSIGNED_TIKTOK_DM.fetch_add(1, Ordering::Relaxed);
            if may_warn(&LAST_UNSIGNED_WARNING, now.unix_timestamp()) {
                tracing::info!(
                    provider = "tiktok",
                    hook = "tiktok_dm",
                    unsigned = UNSIGNED_TIKTOK_DM.load(Ordering::Relaxed),
                    "direct message webhook deliveries come unsigned: each is only a hint to read \
                     the conversation back (one line a minute)"
                );
            }
        }
        Signed::Bad(reason) => {
            BADLY_SIGNED_TIKTOK_DM.fetch_add(1, Ordering::Relaxed);
            if may_warn(&LAST_BAD_SIGNATURE_WARNING, now.unix_timestamp()) {
                tracing::warn!(
                    provider = "tiktok",
                    hook = "tiktok_dm",
                    reason,
                    badly_signed = BADLY_SIGNED_TIKTOK_DM.load(Ordering::Relaxed),
                    "a direct message webhook delivery's signature failed its check; taken as an \
                     unsigned hint, read back with the account's own token (is the messaging \
                     app's secret current?) (one warning a minute)"
                );
            }
        }
    }
    let Ok(hook) = parse(&raw) else {
        return dropped(deps, "unparseable");
    };
    if hook.client_key != app.app_id {
        return dropped(deps, "client_key_mismatch");
    }
    let Some(conversation) = hook.conversation() else {
        return dropped(deps, "no_conversation");
    };
    match webhook::tiktok_dm_hint(deps, &hook.open_id, conversation).await {
        Ok(TiktokDmRouted::Read(reads)) => {
            for read in reads {
                // A hint past the account's minute, or past the read-backs waiting, is dropped
                // (warned of by the read-back's bounds; the poll reads its conversation).
                if matches!(
                    spawn_read_back(Arc::clone(&state.deps), read),
                    Hint::Throttled | Hint::QueueFull
                ) {
                    THROTTLED_TIKTOK_DM.fetch_add(1, Ordering::Relaxed);
                }
            }
            received()
        }
        Ok(TiktokDmRouted::Dropped(delivery)) => {
            DROPPED_TIKTOK_DM.fetch_add(1, Ordering::Relaxed);
            tracing::debug!(
                provider = "tiktok",
                hook = "tiktok_dm",
                reason = if delivery == Delivery::Inactive {
                    "inactive"
                } else {
                    "unrouted"
                },
                "a direct message webhook delivery for an account no active workspace holds \
                 connected: dropped"
            );
            received()
        }
        Err(e) => {
            tracing::error!(
                tags.module = jt_app::usecases::modules::INBOX,
                provider = "tiktok",
                hook = "tiktok_dm",
                code = e.code.as_str(),
                "cannot route a direct message webhook delivery; the provider will redeliver"
            );
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `200`, which is all TikTok reads.
fn received() -> Response {
    StatusCode::OK.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Off (this build), a delivery is read whatever its signature says; on, only a valid one.
    #[test]
    fn a_signature_is_required_only_when_switched_on() {
        for signed in [Signed::Valid, Signed::Absent, Signed::Bad("mismatch")] {
            assert_eq!(admit(false, signed), Ok(()), "{signed:?}");
        }
        assert_eq!(admit(true, Signed::Valid), Ok(()));
        assert_eq!(admit(true, Signed::Absent), Err("missing_header"));
        assert_eq!(admit(true, Signed::Bad("stale")), Err("stale"));
    }
}

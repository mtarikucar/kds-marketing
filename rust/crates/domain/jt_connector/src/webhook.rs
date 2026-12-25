//! Webhook authentication: Meta's and TikTok's body signatures and NetGSM's path tokens. Each is
//! checked before the body is parsed.

use jt_tenancy::WorkspaceId;
use time::{Duration, OffsetDateTime};

use crate::crypto::{ct_eq, from_hex, hmac_sha256, to_hex};

/// The header Meta signs webhook bodies in.
pub const META_SIGNATURE_HEADER: &str = "X-Hub-Signature-256";

/// Whether `header` (the value of [`META_SIGNATURE_HEADER`]) is `sha256=` followed by the 64
/// lowercase hex digits of HMAC-SHA256 over the raw body `raw` under the app secret. Compared in
/// constant time. A malformed header, and an empty (unset) app secret, verify nothing.
pub fn meta_signature_ok(app_secret: &[u8], raw: &[u8], header: &str) -> bool {
    if app_secret.is_empty() {
        return false;
    }
    let Some(given) = header.strip_prefix("sha256=").and_then(from_hex::<32>) else {
        return false;
    };
    ct_eq(&hmac_sha256(app_secret, raw), &given)
}

/// The header TikTok signs webhook bodies in (<https://developers.tiktok.com/doc/webhooks-verification>;
/// header names are case-insensitive, TikTok's own example writes `Tiktok-Signature`).
pub const TIKTOK_SIGNATURE_HEADER: &str = "TikTok-Signature";

/// How far from now a TikTok signature's timestamp may be, either way. The verification guide
/// names no window (a payload whose timestamp is too old "you can" reject); five minutes is the
/// example TikTok's in-app purchase webhook guide gives
/// (<https://developers.tiktok.com/docs/en/in-app-purchases>).
pub const TIKTOK_SIGNATURE_TOLERANCE: Duration = Duration::minutes(5);

/// The longest timestamp read from a TikTok signature header, in digits (Unix seconds: ten until
/// the year 2286).
const MAX_TIMESTAMP_DIGITS: usize = 12;

/// Why a TikTok signature was refused ([`tiktok_signature_check`]); its [`reason`] names it in a
/// log line without any value of the header.
///
/// [`reason`]: TiktokSignatureError::reason
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TiktokSignatureError {
    /// The header is not `t=<digits>,s=<64 lowercase hex digits>`.
    Malformed,
    /// No signature in it is the body's under the client secret (or no client secret is set).
    Mismatch,
    /// The signature is the body's, but its timestamp is too far from now: a replay.
    Stale,
}

impl TiktokSignatureError {
    /// `malformed`, `mismatch` or `stale`.
    pub fn reason(&self) -> &'static str {
        match self {
            TiktokSignatureError::Malformed => "malformed",
            TiktokSignatureError::Mismatch => "mismatch",
            TiktokSignatureError::Stale => "stale",
        }
    }
}

/// Whether `header` (the value of [`TIKTOK_SIGNATURE_HEADER`]) signs the raw body `raw` under the
/// client secret, as of `now` ([`tiktok_signature_check`]).
pub fn tiktok_signature_ok(
    client_secret: &[u8],
    raw: &[u8],
    header: &str,
    now: OffsetDateTime,
    tolerance: Duration,
) -> bool {
    tiktok_signature_check(client_secret, raw, header, now, tolerance).is_ok()
}

/// Checks that `header` (the value of [`TIKTOK_SIGNATURE_HEADER`]) signs the raw body `raw` under
/// the client secret, as of `now`: the header is comma-separated `prefix=value` elements (spaces
/// around them ignored), exactly one `t` (Unix seconds, decimal digits only) and at least one `s`
/// (64 lowercase hex digits), else [`TiktokSignatureError::Malformed`]; one of the `s` values is
/// HMAC-SHA256 under the client secret over `"{t}.{raw}"` (the timestamp as the header writes it,
/// a dot, the body as received), compared in constant time, else
/// [`TiktokSignatureError::Mismatch`]; and `t` is within `tolerance` of `now`, either way, else
/// [`TiktokSignatureError::Stale`] (an older signature is a replay; a stale timestamp is told
/// only of a signature that matched). Any other element is ignored. An empty (unset) client
/// secret verifies nothing (`Mismatch`).
pub fn tiktok_signature_check(
    client_secret: &[u8],
    raw: &[u8],
    header: &str,
    now: OffsetDateTime,
    tolerance: Duration,
) -> Result<(), TiktokSignatureError> {
    use TiktokSignatureError::{Malformed, Mismatch, Stale};
    let mut timestamp: Option<&str> = None;
    let mut signatures: Vec<[u8; 32]> = Vec::new();
    for element in header.split(',') {
        let Some((prefix, value)) = element.trim().split_once('=') else {
            return Err(Malformed);
        };
        match prefix {
            "t" if timestamp.is_none() => timestamp = Some(value),
            "t" => return Err(Malformed),
            "s" => match from_hex::<32>(value) {
                Some(signature) => signatures.push(signature),
                None => return Err(Malformed),
            },
            _ => {}
        }
    }
    let Some(timestamp) = timestamp.filter(|t| {
        (1..=MAX_TIMESTAMP_DIGITS).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit())
    }) else {
        return Err(Malformed);
    };
    if signatures.is_empty() {
        return Err(Malformed);
    }
    let Some(signed_at) = timestamp
        .parse::<i64>()
        .ok()
        .and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok())
    else {
        return Err(Malformed);
    };
    if client_secret.is_empty() {
        return Err(Mismatch);
    }
    let mut message = Vec::with_capacity(timestamp.len() + 1 + raw.len());
    message.extend_from_slice(timestamp.as_bytes());
    message.push(b'.');
    message.extend_from_slice(raw);
    let expected = hmac_sha256(client_secret, &message);
    // Every signature compared, whichever matches: the time taken tells nothing.
    let signed = signatures
        .iter()
        .fold(false, |any, given| any | ct_eq(&expected, given));
    if !signed {
        return Err(Mismatch);
    }
    if (now - signed_at).abs() > tolerance {
        return Err(Stale);
    }
    Ok(())
}

/// Whether `given`, the `hub.verify_token` of Meta's webhook verification request, is the
/// platform's verify token `expected`, compared in constant time. An unset (empty) `expected`
/// matches nothing.
pub fn meta_verify_token_ok(expected: &str, given: &str) -> bool {
    !expected.is_empty() && ct_eq(expected.as_bytes(), given.as_bytes())
}

/// What a NetGSM callback URL is for. NetGSM signs nothing, so each URL carries a token of its
/// own ([`netgsm_hook_token`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NetgsmPurpose {
    /// Incoming SMS (mobile originated).
    Mo,
    /// Netsantral call events.
    Events,
    /// İYS consent changes.
    Iys,
    /// Voice message reports.
    VoiceReport,
    /// Auto-call reports.
    AutocallReport,
    /// A Netsantral menu function asking where a call that came in goes; answered in the
    /// response, nothing is stored as an event.
    Ivr,
}

const ALL_PURPOSES: &[NetgsmPurpose] = &[
    NetgsmPurpose::Mo,
    NetgsmPurpose::Events,
    NetgsmPurpose::Iys,
    NetgsmPurpose::VoiceReport,
    NetgsmPurpose::AutocallReport,
    NetgsmPurpose::Ivr,
];

impl NetgsmPurpose {
    /// The stable key, e.g. `"voice-report"`: the last segment of the callback URL
    /// (`mo`, `events`, `iys`, `voice-report`, `autocall-report`, `ivr`) and the `<purpose>` of the
    /// token's HMAC input ([`netgsm_hook_token`]).
    pub fn key(&self) -> &'static str {
        match self {
            NetgsmPurpose::Mo => "mo",
            NetgsmPurpose::Events => "events",
            NetgsmPurpose::Iys => "iys",
            NetgsmPurpose::VoiceReport => "voice-report",
            NetgsmPurpose::AutocallReport => "autocall-report",
            NetgsmPurpose::Ivr => "ivr",
        }
    }

    /// The purpose with this key (exact, case-sensitive), if any.
    pub fn parse(key: &str) -> Option<NetgsmPurpose> {
        ALL_PURPOSES.iter().copied().find(|p| p.key() == key)
    }

    /// Every purpose, in a stable order.
    pub fn all() -> &'static [NetgsmPurpose] {
        ALL_PURPOSES
    }
}

/// The token in the URL of a workspace's NetGSM callback for `purpose`: the 64 lowercase hex
/// digits of HMAC-SHA256 under the workspace's hook key `seal_key` over
/// `"netgsm-hook:<workspace uuid>:<purpose>"` (the uuid hyphenated, lowercase), `purpose` being a
/// [`NetgsmPurpose::key`]. Deterministic, so it is computed again to check a request, never
/// stored.
pub fn netgsm_hook_token(seal_key: &[u8; 32], workspace: WorkspaceId, purpose: &str) -> String {
    let message = format!("netgsm-hook:{workspace}:{purpose}");
    to_hex(&hmac_sha256(seal_key, message.as_bytes()))
}

/// Whether the token `given` in a request equals `expected` exactly, compared in constant time.
/// An empty `expected` matches nothing.
pub fn netgsm_token_ok(expected: &str, given: &str) -> bool {
    !expected.is_empty() && ct_eq(expected.as_bytes(), given.as_bytes())
}

/// The header Telegram sends a webhook's secret token in (`setWebhook`'s `secret_token`).
pub const TELEGRAM_SECRET_HEADER: &str = "X-Telegram-Bot-Api-Secret-Token";

/// The secret token a workspace's Telegram bot's webhook is registered with, and that every
/// delivery must carry in [`TELEGRAM_SECRET_HEADER`]: the 64 lowercase hex digits of HMAC-SHA256
/// under the bot's own token over `"telegram-hook:<workspace uuid>:<bot id>"` (Telegram takes
/// 1 to 256 of `A-Z a-z 0-9 _ -`). Deterministic, so it is computed again from the sealed token
/// to check a delivery, never stored; a new token gives a new secret.
pub fn telegram_hook_secret(bot_token: &str, workspace: WorkspaceId, bot_id: &str) -> String {
    let message = format!("telegram-hook:{workspace}:{bot_id}");
    to_hex(&hmac_sha256(bot_token.as_bytes(), message.as_bytes()))
}

/// Whether the secret `given` with a Telegram delivery equals `expected`, in constant time. An
/// empty `expected` matches nothing.
pub fn telegram_secret_ok(expected: &str, given: &str) -> bool {
    !expected.is_empty() && ct_eq(expected.as_bytes(), given.as_bytes())
}

/// The token in the address a workspace's Verimor PBX tells its calls to: the 64 lowercase hex
/// digits of HMAC-SHA256 under the PBX's API key over `"verimor-hook:<workspace uuid>"`. Computed
/// again from the sealed key to check a delivery, never stored; a new key gives a new address.
pub fn verimor_hook_token(key: &str, workspace: WorkspaceId) -> String {
    let message = format!("verimor-hook:{workspace}");
    to_hex(&hmac_sha256(key.as_bytes(), message.as_bytes()))
}

/// Whether the token `given` in a Verimor delivery's address equals `expected`, in constant time.
/// An empty `expected` matches nothing.
pub fn verimor_token_ok(expected: &str, given: &str) -> bool {
    !expected.is_empty() && ct_eq(expected.as_bytes(), given.as_bytes())
}

#[cfg(test)]
mod verimor_tests {
    use super::*;

    #[test]
    fn the_verimor_address_is_the_keys_and_the_workspaces() {
        let ws = WorkspaceId(uuid::Uuid::nil());
        let token = verimor_hook_token("K1", ws);
        assert_eq!(token.len(), 64);
        assert_eq!(token, verimor_hook_token("K1", ws));
        assert_ne!(token, verimor_hook_token("K2", ws));
        assert_ne!(
            token,
            verimor_hook_token("K1", WorkspaceId(uuid::Uuid::max()))
        );
        assert!(verimor_token_ok(&token, &token));
        assert!(!verimor_token_ok(&token, ""));
        assert!(!verimor_token_ok("", ""));
    }
}

#[cfg(test)]
mod telegram_tests {
    use super::*;

    #[test]
    fn the_telegram_secret_is_the_tokens_and_the_bots() {
        let ws = WorkspaceId(uuid::Uuid::nil());
        let a = telegram_hook_secret("1:aaa", ws, "1");
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(a, telegram_hook_secret("1:aaa", ws, "1"));
        assert_ne!(a, telegram_hook_secret("1:bbb", ws, "1"));
        assert_ne!(a, telegram_hook_secret("1:aaa", ws, "2"));
        assert!(telegram_secret_ok(&a, &a));
        assert!(!telegram_secret_ok(&a, ""));
        assert!(!telegram_secret_ok("", ""));
    }
}

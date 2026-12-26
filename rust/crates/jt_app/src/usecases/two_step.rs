//! Two-step sign-in: after the password, a six-digit code from an app on the person's phone
//! (RFC 6238 TOTP: HMAC-SHA1, 30 seconds, six digits, what every such app speaks).
//!
//! A person turns it on themselves: [`start`] makes a secret, [`confirm`] proves with a first
//! code that their app holds it and hands out [`RECOVERY_CODES`] codes for the day the phone is
//! gone, each good once. From then on [`super::auth::login`] asks for a code. A code is taken
//! once, one step early or late, and [`MAX_FAILED`] wrong ones in a row close the door for
//! [`LOCKED_FOR`].
//!
//! The secret is stored sealed under the user's own id, a recovery code only as its hash; neither
//! enters a log line, a ledger entry or an error.

use hmac::{Hmac, KeyInit, Mac};
use jt_tenancy::{UserId, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha1::Sha1;
use time::{Duration, OffsetDateTime};

use super::auth::Principal;
use super::{Deps, hash_token, invalid};
use crate::error::AppError;
use crate::ports::setup::TwoStepRow;

/// Seconds one code stands for.
const STEP_SECONDS: i64 = 30;
/// How many steps a phone's clock may be off.
const STEPS_OFF: i64 = 1;
/// How many recovery codes are handed out.
pub const RECOVERY_CODES: usize = 10;
/// Wrong codes in a row before the door closes.
pub const MAX_FAILED: u32 = 5;
/// How long it stays closed.
pub const LOCKED_FOR: Duration = Duration::minutes(15);
/// Bytes of a secret: the 160 bits RFC 4226 recommends.
const SECRET_BYTES: usize = 20;
/// The name an app shows beside the codes.
const ISSUER: &str = "Jeeta";
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Whether the caller signs in in two steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TwoStepOut {
    pub on: bool,
    /// The recovery codes left.
    pub recovery_left: usize,
}

/// What the person's app needs, once.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct TwoStepStartOut {
    /// For typing in by hand.
    pub secret: String,
    /// For the square the app reads (`otpauth://`).
    pub uri: String,
}

/// The recovery codes, once.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct TwoStepCodesOut {
    pub recovery_codes: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeInput {
    pub code: String,
}

fn scope(user: UserId) -> WorkspaceId {
    // The sealing key is derived from an id; a user's row is sealed under the user's.
    WorkspaceId(user.0)
}

fn base32(bytes: &[u8]) -> String {
    let (mut out, mut acc, mut bits) = (String::new(), 0u32, 0);
    for b in bytes {
        acc = (acc << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(BASE32[(acc >> bits & 31) as usize]));
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(char::from(BASE32[(acc << (5 - bits) & 31) as usize]));
    }
    out
}

/// The code of time step `step`.
fn code_at(secret: &[u8], step: i64) -> Result<u32, AppError> {
    let mut m = Hmac::<Sha1>::new_from_slice(secret)
        .map_err(|_| AppError::internal("two-step secret unusable"))?;
    m.update(&step.to_be_bytes());
    let mac = m.finalize().into_bytes();
    let at = usize::from(mac[19] & 15);
    let word = u32::from_be_bytes([mac[at] & 0x7f, mac[at + 1], mac[at + 2], mac[at + 3]]);
    Ok(word % 1_000_000)
}

/// The step `code` is right for, after `last` and near `now`.
fn step_of(
    secret: &[u8],
    code: &str,
    last: i64,
    now: OffsetDateTime,
) -> Result<Option<i64>, AppError> {
    let Ok(given) = code.parse::<u32>() else {
        return Ok(None);
    };
    let here = now.unix_timestamp().div_euclid(STEP_SECONDS);
    let mut found = None;
    for step in here - STEPS_OFF..=here + STEPS_OFF {
        if code_at(secret, step)? == given && step > last {
            found = Some(step);
        }
    }
    Ok(found)
}

/// What a person typed, without the spaces and dashes the code was shown with.
fn typed(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .take(64)
        .collect()
}

/// Takes `code` from `row`: a code of the app, or a recovery code, which is spent. The row is
/// changed either way and the caller stores it. Answers whether the code was right.
fn take(
    deps: &Deps,
    row: &mut TwoStepRow,
    code: &str,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    let code = typed(code);
    let right = if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
        let secret = deps.seal.open(scope(row.user_id), &row.secret)?;
        match step_of(&secret, &code, row.last_step, now)? {
            Some(step) => {
                row.last_step = step;
                true
            }
            None => false,
        }
    } else {
        let hash = hash_token(&code);
        let before = row.recovery.len();
        row.recovery.retain(|h| *h != hash);
        before != row.recovery.len()
    };
    if right {
        row.failed = 0;
        row.locked_until = None;
    } else {
        row.failed += 1;
        if row.failed >= MAX_FAILED {
            row.failed = 0;
            row.locked_until = Some(now + LOCKED_FOR);
        }
    }
    Ok(right)
}

fn refused(reason: &str, message: &str) -> AppError {
    AppError::forbidden_with(message, json!({ "reason": reason }))
}

fn locked() -> AppError {
    refused(
        "two_step_locked",
        "too many wrong codes; try again in a quarter of an hour",
    )
}

/// The second step of signing in, after the password was right: nothing where the person did not
/// turn it on. Without a code the refusal is `FORBIDDEN` with `details.reason =
/// "two_step_required"`, a wrong one is `"two_step_wrong"`, and after [`MAX_FAILED`] of those
/// `"two_step_locked"`. What the code changed is committed whatever the answer.
pub(crate) async fn check(
    deps: &Deps,
    user: UserId,
    code: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let mut repos = deps.uow.user().await?;
    let Some(mut row) = repos
        .users()
        .two_step(user)
        .await?
        .filter(|r| r.confirmed_at.is_some())
    else {
        return Ok(());
    };
    if row.locked_until.is_some_and(|until| until > now) {
        return Err(locked());
    }
    let Some(code) = code.filter(|c| !c.trim().is_empty()) else {
        return Err(refused(
            "two_step_required",
            "a code from the app is needed",
        ));
    };
    let right = take(deps, &mut row, code, now)?;
    repos.users().save_two_step(&row).await?;
    repos.commit().await?;
    if right {
        Ok(())
    } else if row.locked_until.is_some() {
        Err(locked())
    } else {
        Err(refused("two_step_wrong", "the code is not right"))
    }
}

/// Whether the caller signs in in two steps.
pub async fn state(deps: &Deps, me: &Principal) -> Result<TwoStepOut, AppError> {
    let mut repos = deps.uow.user().await?;
    let row = repos
        .users()
        .two_step(me.user_id)
        .await?
        .filter(|r| r.confirmed_at.is_some());
    Ok(TwoStepOut {
        on: row.is_some(),
        recovery_left: row.map_or(0, |r| r.recovery.len()),
    })
}

/// Makes a secret for the caller's app. Nothing is asked at sign-in until [`confirm`]; starting
/// again replaces a secret nobody confirmed, and one in use is `CONFLICT`.
pub async fn start(deps: &Deps, me: &Principal) -> Result<TwoStepStartOut, AppError> {
    let mut repos = deps.uow.user().await?;
    if repos
        .users()
        .two_step(me.user_id)
        .await?
        .is_some_and(|r| r.confirmed_at.is_some())
    {
        return Err(AppError::conflict("two-step sign-in is already on"));
    }
    // A token is random bytes in base64url; its hash is as random and has a fixed length.
    let token = deps.tokens.token(32);
    let digest = <sha2::Sha256 as sha2::Digest>::digest(token.as_bytes());
    let secret = &digest[..SECRET_BYTES];
    repos
        .users()
        .save_two_step(&TwoStepRow {
            user_id: me.user_id,
            secret: deps.seal.seal(scope(me.user_id), secret)?,
            confirmed_at: None,
            recovery: Vec::new(),
            last_step: 0,
            failed: 0,
            locked_until: None,
        })
        .await?;
    repos.commit().await?;
    let secret = base32(secret);
    let label: String =
        url::form_urlencoded::byte_serialize(me.email.as_str().as_bytes()).collect();
    Ok(TwoStepStartOut {
        uri: format!("otpauth://totp/{ISSUER}:{label}?secret={secret}&issuer={ISSUER}"),
        secret,
    })
}

/// Turns it on with a first code from the app, and hands out the recovery codes.
pub async fn confirm(
    deps: &Deps,
    me: &Principal,
    input: CodeInput,
    now: OffsetDateTime,
) -> Result<TwoStepCodesOut, AppError> {
    let mut repos = deps.uow.user().await?;
    let Some(mut row) = repos.users().two_step(me.user_id).await? else {
        return Err(AppError::conflict("start two-step sign-in first"));
    };
    if row.confirmed_at.is_some() {
        return Err(AppError::conflict("two-step sign-in is already on"));
    }
    if row.locked_until.is_some_and(|until| until > now) {
        return Err(locked());
    }
    let right = take(deps, &mut row, &input.code, now)?;
    let mut codes = Vec::new();
    if right {
        row.confirmed_at = Some(now);
        for _ in 0..RECOVERY_CODES {
            let hash = hash_token(&deps.tokens.token(32));
            codes.push(format!("{}-{}", &hash[..5], &hash[5..10]));
        }
        row.recovery = codes.iter().map(|c| hash_token(&typed(c))).collect();
    }
    repos.users().save_two_step(&row).await?;
    repos.commit().await?;
    if !right {
        return Err(invalid("code", "the code is not right"));
    }
    tracing::info!("a person turned two-step sign-in on");
    Ok(TwoStepCodesOut {
        recovery_codes: codes,
    })
}

/// Turns it off, with a code: an open screen somebody else sits down at is not enough.
pub async fn off(
    deps: &Deps,
    me: &Principal,
    input: CodeInput,
    now: OffsetDateTime,
) -> Result<TwoStepOut, AppError> {
    let mut repos = deps.uow.user().await?;
    if let Some(mut row) = repos.users().two_step(me.user_id).await? {
        if row.locked_until.is_some_and(|until| until > now) {
            return Err(locked());
        }
        if row.confirmed_at.is_some() && !take(deps, &mut row, &input.code, now)? {
            repos.users().save_two_step(&row).await?;
            repos.commit().await?;
            return Err(invalid("code", "the code is not right"));
        }
        repos.users().delete_two_step(me.user_id).await?;
        repos.commit().await?;
        tracing::info!("a person turned two-step sign-in off");
    }
    Ok(TwoStepOut {
        on: false,
        recovery_left: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238, appendix B (SHA1), the last six digits.
    #[test]
    fn codes_are_the_standards() {
        let secret = b"12345678901234567890";
        for (at, code) in [
            (59, 287_082),
            (1_111_111_109, 81_804),
            (1_234_567_890, 5_924),
            (20_000_000_000, 353_130),
        ] {
            assert_eq!(code_at(secret, at / STEP_SECONDS).unwrap(), code);
        }
        assert_eq!(
            base32(b"12345678901234567890"),
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        );
        assert_eq!(base32(b"fo"), "MZXQ");
    }

    #[test]
    fn a_code_is_good_once_and_a_step_early_or_late() {
        let secret = b"12345678901234567890";
        let at = |s| OffsetDateTime::from_unix_timestamp(s).unwrap();
        assert_eq!(step_of(secret, "287082", 0, at(59)).unwrap(), Some(1));
        assert_eq!(step_of(secret, "287082", 0, at(80)).unwrap(), Some(1));
        assert_eq!(step_of(secret, "287082", 0, at(95)).unwrap(), None);
        assert_eq!(step_of(secret, "287082", 1, at(59)).unwrap(), None);
    }
}

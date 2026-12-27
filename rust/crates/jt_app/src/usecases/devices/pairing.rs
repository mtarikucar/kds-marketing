//! Pairing a device bridge with a code (owner, 2026-12-15: "müşteriler bunu kullanırken
//! zorlanmasın"): instead of issuing a key in the panel and copying it into a file on the PC, the
//! bridge makes its own API key, keeps it, and sends Jeeta only the key's hash and display prefix
//! ([`start`]). Jeeta answers with a short [`CODE_CHARS`]-character code, which the bridge shows.
//! A person who may manage the workspace's capabilities and use its phones types that code in the
//! panel, or an agent of theirs passes it ([`approve`]): the key is then stored in their workspace
//! with `devices.bridge` and nothing else, issued by that person, and the bridge, which asks
//! [`status`] every few seconds, starts working.
//!
//! The key's plaintext never leaves the PC: no answer, row or ledger entry carries it, and the
//! code is stored only as its hash too. An agent that approves a code never holds the key either,
//! so the rule that a connection never mints a key it could keep (`mcp_oauth::NOT_GRANTABLE`)
//! still holds for the key's plaintext; the key shows in the workspace's key list, where it is
//! revoked like any other.
//!
//! A pairing waits [`PAIRING_TTL`]; a bridge whose code expired starts again with a new one. The
//! two unauthenticated calls ([`start`], [`status`]) are capped together at [`START_CAP_PER_HOUR`]
//! new pairings an hour across the platform.

use jt_tenancy::{ApiKeyId, MembershipStatus, Permission};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::super::api_keys::{DISPLAY_PREFIX_CHARS, KEY_PREFIX, NAME_MAX};
use super::super::{Deps, acting_user, hash_token, invalid, ledger_entry};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::devices::DevicePairingRow;
use crate::ports::{ApiKeyRow, ApiKeyStatus};

/// Characters in a pairing code, shown as two groups of four (`K7QP-3MX2`).
pub const CODE_CHARS: usize = 8;
/// The characters a code is made of: no `0`/`O`, `1`/`I`/`L`, so it is read and typed right.
pub const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// How long a code can be approved.
pub const PAIRING_TTL: Duration = Duration::minutes(30);
/// New pairings the platform starts in one rolling hour, everybody's together.
pub const START_CAP_PER_HOUR: u64 = 600;
/// The longest bridge name, in characters (the bridge's own bound on `bridge_id`).
pub const BRIDGE_ID_MAX: usize = 128;
/// How often a waiting bridge should ask [`status`], in seconds.
pub const POLL_S: u32 = 3;

const NO_SUCH_CODE: &str = "no such pairing code: it may have expired; the bridge shows a new one";

/// What a bridge sends to be paired: its name and its own key's hash and display prefix.
#[derive(Clone, Debug, Deserialize)]
pub struct StartIn {
    pub bridge_id: String,
    /// The hex SHA-256 of the key the bridge made.
    pub key_hash: String,
    /// The key's first [`DISPLAY_PREFIX_CHARS`] characters.
    pub key_prefix: String,
}

/// Where a bridge's key stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PairingOut {
    /// The key is a workspace's active key: the bridge may start.
    Paired,
    /// The key was revoked: the bridge makes a new key and pairs again.
    Revoked,
    /// Waiting for the code to be approved. `code` is given by [`start`] only.
    Pending {
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        #[serde(with = "time::serde::rfc3339")]
        expires_at: OffsetDateTime,
        poll_s: u32,
    },
    /// No pairing waits with this key (never started, or expired): the bridge starts again.
    Unknown,
}

/// What approving a code asks for. `name` defaults to the bridge's own name.
#[derive(Clone, Debug, Deserialize)]
pub struct ApproveIn {
    pub code: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// The key a code was approved into: never its plaintext, which only the bridge holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApproveOut {
    pub key_id: ApiKeyId,
    pub name: String,
    pub prefix: String,
    pub bridge_id: String,
}

fn is_hex_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The code as stored and compared: upper case, without separators or spaces.
pub fn normalize_code(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t'))
        .flat_map(char::to_uppercase)
        .collect()
}

/// `normalized` as it is shown: `ABCD-EFGH`.
fn display_code(normalized: &str) -> String {
    let (a, b) = normalized.split_at(CODE_CHARS / 2);
    format!("{a}-{b}")
}

/// A fresh code from the token source: each character of a random token mapped into
/// [`CODE_ALPHABET`].
fn new_code(deps: &Deps) -> String {
    let token = deps.tokens.token(CODE_CHARS * 2);
    token
        .bytes()
        .take(CODE_CHARS)
        .map(|b| CODE_ALPHABET[b as usize % CODE_ALPHABET.len()] as char)
        .collect()
}

/// Where the key with `key_hash` stands, in the platform transaction `platform` at `now`.
async fn standing(
    platform: &mut dyn crate::ports::PlatformRepos,
    key_hash: &str,
    now: OffsetDateTime,
) -> Result<Option<PairingOut>, AppError> {
    if let Some(key) = platform.api_key_find_by_hash(key_hash).await? {
        return Ok(Some(match key.status {
            ApiKeyStatus::Active => PairingOut::Paired,
            ApiKeyStatus::Revoked => PairingOut::Revoked,
        }));
    }
    Ok(platform
        .device_pairing_by_key_hash(key_hash)
        .await?
        .filter(|p| p.expires_at > now)
        .map(|p| PairingOut::Pending {
            code: None,
            expires_at: p.expires_at,
            poll_s: POLL_S,
        }))
}

/// Starts pairing the bridge `input.bridge_id` with its key: answers `pending` with a fresh code
/// (replacing a code that still waited for the same key), or `paired`/`revoked` when the key is
/// already stored. Unauthenticated: the bridge has no key Jeeta knows yet.
///
/// `VALIDATION` (`details.field`) for a bridge name that is empty or over [`BRIDGE_ID_MAX`]
/// characters, a `key_hash` that is not 64 lower-case hex characters, or a `key_prefix` that is
/// not the first [`DISPLAY_PREFIX_CHARS`] characters of a key ([`KEY_PREFIX`]…). Past
/// [`START_CAP_PER_HOUR`] pairings in the rolling hour, `UPSTREAM_UNAVAILABLE` (retryable).
pub async fn start(deps: &Deps, input: StartIn) -> Result<PairingOut, AppError> {
    let bridge_id = input.bridge_id.trim().to_owned();
    if bridge_id.is_empty() || bridge_id.chars().count() > BRIDGE_ID_MAX {
        return Err(invalid(
            "bridge_id",
            &format!("bridge_id must be 1 to {BRIDGE_ID_MAX} characters"),
        ));
    }
    if !is_hex_sha256(&input.key_hash) {
        return Err(invalid("key_hash", "key_hash must be a hex SHA-256"));
    }
    if input.key_prefix.chars().count() != DISPLAY_PREFIX_CHARS
        || !input.key_prefix.starts_with(KEY_PREFIX)
    {
        return Err(invalid(
            "key_prefix",
            "key_prefix must be the key's first characters",
        ));
    }
    let now = deps.clock.now();
    let mut platform = deps.uow.platform().await?;
    if let Some(found @ (PairingOut::Paired | PairingOut::Revoked)) =
        standing(platform.as_mut(), &input.key_hash, now).await?
    {
        return Ok(found);
    }
    platform.device_pairings_purge(now).await?;
    if let Some(waiting) = platform.device_pairing_by_key_hash(&input.key_hash).await? {
        platform.device_pairing_delete(waiting.id).await?;
    }
    if platform
        .device_pairings_count_since(now - Duration::hours(1))
        .await?
        >= START_CAP_PER_HOUR
    {
        tracing::warn!("a device pairing was refused: the platform's hourly cap is reached");
        return Err(AppError::upstream_unavailable(
            "jeeta",
            "pairing_busy",
            Some(60),
        ));
    }
    let code = new_code(deps);
    let expires_at = now + PAIRING_TTL;
    platform
        .device_pairing_insert(DevicePairingRow {
            id: deps.ids.uuid(),
            code_hash: hash_token(&code),
            key_hash: input.key_hash,
            key_prefix: input.key_prefix,
            bridge_id,
            created_at: now,
            expires_at,
        })
        .await?;
    platform.commit().await?;
    Ok(PairingOut::Pending {
        code: Some(display_code(&code)),
        expires_at,
        poll_s: POLL_S,
    })
}

/// Where the bridge's key `key_hash` stands: `paired`, `revoked`, `pending` (without the code) or
/// `unknown`. Unauthenticated, as [`start`]; a malformed hash is `VALIDATION`.
pub async fn status(deps: &Deps, key_hash: &str) -> Result<PairingOut, AppError> {
    if !is_hex_sha256(key_hash) {
        return Err(invalid("key_hash", "key_hash must be a hex SHA-256"));
    }
    let now = deps.clock.now();
    let mut platform = deps.uow.platform().await?;
    let out = standing(platform.as_mut(), key_hash, now)
        .await?
        .unwrap_or(PairingOut::Unknown);
    platform.commit().await?;
    Ok(out)
}

/// Approves the pairing code `input.code`: stores the waiting bridge's key in the context's
/// workspace with `devices.bridge` only, issued by the user behind the caller (for an agent, the
/// person who connected it), named `input.name` or `Telefon köprüsü · <bridge>`. Needs
/// `devices.work` and `capabilities.manage`, and the issuing user's role must hold
/// `devices.bridge` (the owner's and the manager's do).
///
/// `VALIDATION` (`details.field = "code"`) for a code that is not [`CODE_CHARS`] characters of
/// [`CODE_ALPHABET`], or `"name"` for one over [`NAME_MAX`]; `NOT_FOUND`
/// (`details.reason = "pairing_code_unknown"`) for a code no bridge waits with (or that expired);
/// `FORBIDDEN` (`details.reason = "exceeds_own_authority"`) when the issuer's role lacks
/// `devices.bridge`. Writes `api_keys.create` (payload `name`, `prefix`, `scopes`, `bridge_id`,
/// `paired: true`).
pub async fn approve(deps: &Deps, ctx: &Ctx, input: ApproveIn) -> Result<ApproveOut, AppError> {
    ctx.require(Permission::DevicesWork)?;
    ctx.require(Permission::CapabilitiesManage)?;
    let code = normalize_code(&input.code);
    if code.chars().count() != CODE_CHARS || !code.bytes().all(|b| CODE_ALPHABET.contains(&b)) {
        return Err(invalid(
            "code",
            &format!("the code is {CODE_CHARS} letters and digits, e.g. K7QP-3MX2"),
        ));
    }
    let name_in = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if let Some(n) = name_in
        && n.chars().count() > NAME_MAX
    {
        return Err(invalid(
            "name",
            &format!("name must be at most {NAME_MAX} characters"),
        ));
    }
    let issued_by = acting_user(&ctx.actor)
        .ok_or_else(|| AppError::forbidden("only a user or an agent can approve a pairing"))?;

    let mut platform = deps.uow.platform().await?;
    let pairing = platform
        .device_pairing_lock_by_code_hash(&hash_token(&code))
        .await?
        .filter(|p| p.expires_at > ctx.now)
        .ok_or_else(|| {
            AppError::not_found_with(NO_SUCH_CODE, json!({ "reason": "pairing_code_unknown" }))
        })?;

    let name = match name_in {
        Some(n) => n.to_owned(),
        None => format!("Telefon köprüsü · {}", pairing.bridge_id)
            .chars()
            .take(NAME_MAX)
            .collect(),
    };
    let scopes: std::collections::BTreeSet<Permission> = [Permission::DevicesBridge].into();
    let id = ApiKeyId(deps.ids.uuid());

    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let membership = repos
        .memberships()
        .find_by_user(issued_by)
        .await?
        .filter(|m| m.status == MembershipStatus::Active)
        .ok_or_else(|| AppError::forbidden("the approving user is not an active member"))?;
    let role = repos
        .roles()
        .find(membership.role_id)
        .await?
        .ok_or_else(|| AppError::internal("membership refers to a missing role"))?;
    if !role.permissions.contains(&Permission::DevicesBridge) {
        return Err(AppError::forbidden_with(
            "the approving user's role cannot issue a bridge key",
            json!({ "reason": "exceeds_own_authority", "missing": ["devices.bridge"] }),
        ));
    }
    repos
        .api_keys()
        .insert(ApiKeyRow {
            id,
            workspace_id: ctx.workspace_id,
            name: name.clone(),
            prefix: pairing.key_prefix.clone(),
            key_hash: pairing.key_hash.clone(),
            scopes: scopes.clone(),
            issued_by,
            status: ApiKeyStatus::Active,
            created_at: ctx.now,
            scopes_at: None,
            last_used_at: None,
            revoked_at: None,
        })
        .await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "api_keys.create",
            "api_key",
            id,
            json!({
                "name": name,
                "prefix": pairing.key_prefix,
                "scopes": ["devices.bridge"],
                "bridge_id": pairing.bridge_id,
                "paired": true,
            }),
        )?)
        .await?;
    repos.commit().await?;
    platform.device_pairing_delete(pairing.id).await?;
    platform.commit().await?;
    tracing::info!(key_id = %id.0, "a device bridge was paired");
    Ok(ApproveOut {
        key_id: id,
        name,
        prefix: pairing.key_prefix,
        bridge_id: pairing.bridge_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_read_as_typed() {
        assert_eq!(normalize_code(" k7qp-3mx2 "), "K7QP3MX2");
        assert_eq!(display_code("K7QP3MX2"), "K7QP-3MX2");
        assert!(!CODE_ALPHABET.contains(&b'0'));
        assert!(!CODE_ALPHABET.contains(&b'O'));
        assert!(!CODE_ALPHABET.contains(&b'I'));
        assert!(!CODE_ALPHABET.contains(&b'1'));
    }

    #[test]
    fn only_a_hex_sha256_is_a_key_hash() {
        assert!(is_hex_sha256(&"a".repeat(64)));
        assert!(!is_hex_sha256(&"A".repeat(64)));
        assert!(!is_hex_sha256(&"a".repeat(63)));
    }
}

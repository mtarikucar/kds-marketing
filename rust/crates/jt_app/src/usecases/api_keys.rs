//! The workspace's API keys: `api_keys.create`, `api_keys.list`, `api_keys.set_scopes` and
//! `api_keys.revoke`, plus authenticating a bearer key into an [`AgentPrincipal`] and the [`Ctx`] of an agent acting
//! through it.
//!
//! A key is [`KEY_PREFIX`] followed by [`KEY_TOKEN_BYTES`] random bytes (base64url, no padding).
//! `create` hands the plaintext out once; only its [`hash_token`] is stored, with its first
//! [`DISPLAY_PREFIX_CHARS`] characters kept as a display prefix. Neither the plaintext nor the
//! hash ever enters the ledger or any other answer.
//!
//! A key's scopes are chosen when it is issued, among the issuer's own permissions, and may be
//! changed later without a new key ([`set_scopes`]), so an agent already at work keeps its key.
//! Each authentication then narrows them to what the issuer still holds: a key acts with
//! `scopes ∩ issuer's current permissions`, and only while the issuer is an active member of the
//! key's workspace, so demoting or removing the issuer takes effect at the key's next call.
//!
//! A connection a person approved over OAuth (`usecases::mcp_oauth`) is backed by a key row of
//! its own, which no bearer can present (its hash is of a value that never starts with
//! [`KEY_PREFIX`]): the list shows it with its grant ([`KeySummary::oauth`]), and revoking it
//! revokes the grant and every token of it.

use std::collections::BTreeSet;
use std::fmt;

use jt_ledger::Actor;
use jt_tenancy::{
    AgentConnectionId, ApiKeyId, MembershipStatus, Permission, TenancyError, UserId, WorkspaceId,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::{
    Deps, acting_user, hash_token, invalid, ledger_entry, parse_permissions, permission_keys,
    refusal, required,
};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::mcp_oauth::OAuthGrantId;
use crate::ports::{ApiKeyRow, ApiKeyStatus, TenantRepos};

/// What every API key starts with.
pub const KEY_PREFIX: &str = "jt_live_";
/// Random bytes in an API key, after [`KEY_PREFIX`].
pub const KEY_TOKEN_BYTES: usize = 32;
/// Characters of the plaintext kept, and shown, as the key's prefix.
pub const DISPLAY_PREFIX_CHARS: usize = 12;
/// The longest key name, in characters.
pub const NAME_MAX: usize = 64;
/// How long after a key's `last_used_at` authenticating it again leaves that unchanged, so a
/// busy agent does not write to its key on every request.
pub const LAST_USED_RESOLUTION: Duration = Duration::seconds(60);

/// The single answer to every bearer key that cannot be used, so it never tells why.
pub const INVALID_KEY: &str = "invalid api key";
const NO_SUCH_KEY: &str = "no such API key";

// ---------------------------------------------------------------------------------------------
// Inputs and outputs
// ---------------------------------------------------------------------------------------------

/// What issuing a key asks for. `scopes` are permission keys such as `"team.manage"`; duplicates
/// collapse, and none at all means every permission of the issuer.
#[derive(Clone, Debug, Deserialize)]
pub struct CreateKey {
    pub name: String,
    #[serde(default)]
    pub scopes: Vec<String>,
}

/// A newly issued key. `Debug` masks the plaintext.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct KeyOut {
    pub id: ApiKeyId,
    pub name: String,
    /// The first [`DISPLAY_PREFIX_CHARS`] characters of the plaintext.
    pub prefix: String,
    /// The key itself: handed out here once and never stored.
    pub plaintext: String,
    pub scopes: BTreeSet<Permission>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl fmt::Debug for KeyOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyOut")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("prefix", &self.prefix)
            .field("plaintext", &"***")
            .field("scopes", &self.scopes)
            .field("created_at", &self.created_at)
            .finish()
    }
}

/// A key as the key list shows it: never its plaintext or hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeySummary {
    pub id: ApiKeyId,
    pub name: String,
    pub prefix: String,
    /// What it may do ([`granted_scopes`]); it acts with those its issuer still holds.
    pub scopes: BTreeSet<Permission>,
    pub status: ApiKeyStatus,
    pub issued_by: UserId,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
    /// Set when the key backs a connection a person approved over OAuth (a Claude connector):
    /// which client, approved by whom and when.
    pub oauth: Option<OAuthKeyInfo>,
}

/// The OAuth grant behind a key, as the key list shows it (`usecases::mcp_oauth`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OAuthKeyInfo {
    pub grant_id: OAuthGrantId,
    /// The client's identity: the URL of its metadata document.
    pub client_id: String,
    /// The host serving that document, which vouches for the client's name.
    pub client_host: String,
    /// `false` for a client that registered itself (RFC 7591): nothing vouches for its name, and
    /// `client_host` is only its id.
    pub client_verified: bool,
    pub client_name: String,
    /// The MCP address the connection may use.
    pub resource: String,
    pub approved_by: UserId,
    /// The approver's display name (else email) while they are a member here; `None` after.
    pub approved_by_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub approved_at: OffsetDateTime,
}

impl From<ApiKeyRow> for KeySummary {
    fn from(row: ApiKeyRow) -> Self {
        let scopes = granted_scopes(&row);
        KeySummary {
            id: row.id,
            name: row.name,
            prefix: row.prefix,
            scopes,
            status: row.status,
            issued_by: row.issued_by,
            created_at: row.created_at,
            last_used_at: row.last_used_at,
            revoked_at: row.revoked_at,
            oauth: None,
        }
    }
}

/// The key behind a bearer token, resolved for one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPrincipal {
    pub workspace_id: WorkspaceId,
    pub api_key_id: ApiKeyId,
    /// The user who issued the key, on whose authority the agent acts.
    pub issued_by: UserId,
    /// The key of the issuer's current role in the workspace.
    pub issuer_role_key: String,
    /// The key's effective scopes: its scopes that the issuer still holds.
    pub permissions: BTreeSet<Permission>,
}

// ---------------------------------------------------------------------------------------------
// Use cases
// ---------------------------------------------------------------------------------------------

/// Issues a key in the context's workspace and returns it with its plaintext, the only time the
/// plaintext is ever shown. Needs `api_keys.manage`.
///
/// The name is trimmed and must be 1 to [`NAME_MAX`] characters, else `VALIDATION` with
/// `details.field = "name"`. Unknown scope keys are `VALIDATION` listing them in
/// `details.unknown`; scopes the caller does not hold are `FORBIDDEN` with
/// `details.reason = "exceeds_own_authority"` and the missing keys in `details.missing`. No
/// scopes at all means every permission the caller holds. The key is issued by the user behind
/// the caller (for an agent, its key's issuer). Writes `api_keys.create` (payload `name`,
/// `prefix`, `scopes`).
pub async fn create(deps: &Deps, ctx: &Ctx, input: CreateKey) -> Result<KeyOut, AppError> {
    ctx.require(Permission::ApiKeysManage)?;
    let name = required("name", &input.name)?;
    if name.chars().count() > NAME_MAX {
        return Err(invalid(
            "name",
            &format!("name must be at most {NAME_MAX} characters"),
        ));
    }
    let requested = parse_permissions(&input.scopes)?;
    let scopes = if requested.is_empty() {
        ctx.permissions.clone()
    } else {
        within_own_permissions(ctx, requested)?
    };
    let issued_by = acting_user(&ctx.actor)
        .ok_or_else(|| AppError::forbidden("only a user or an agent can issue an API key"))?;

    let plaintext = format!("{KEY_PREFIX}{}", deps.tokens.token(KEY_TOKEN_BYTES));
    let prefix: String = plaintext.chars().take(DISPLAY_PREFIX_CHARS).collect();
    let id = ApiKeyId(deps.ids.uuid());
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos
        .api_keys()
        .insert(ApiKeyRow {
            id,
            workspace_id: ctx.workspace_id,
            name: name.clone(),
            prefix: prefix.clone(),
            key_hash: hash_token(&plaintext),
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
            json!({ "name": name, "prefix": prefix, "scopes": permission_keys(&scopes) }),
        )?)
        .await?;
    repos.commit().await?;
    Ok(KeyOut {
        id,
        name,
        prefix,
        plaintext,
        scopes,
        created_at: ctx.now,
    })
}

/// The workspace's keys, active and revoked, oldest first; a key backing an OAuth grant names
/// it in `oauth`. Needs `api_keys.manage`.
pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<Vec<KeySummary>, AppError> {
    ctx.require(Permission::ApiKeysManage)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let keys = repos.api_keys().list().await?;
    let grants = repos.mcp_oauth().grants().await?;
    let members = if grants.is_empty() {
        Vec::new()
    } else {
        repos.memberships().list().await?
    };
    let name_of = |user: UserId| {
        members.iter().find(|m| m.user_id == Some(user)).map(|m| {
            m.display_name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| m.email.as_str().to_owned())
        })
    };
    Ok(keys
        .into_iter()
        .map(|key| {
            let oauth = grants
                .iter()
                .find(|g| g.api_key_id == key.id)
                .map(|g| OAuthKeyInfo {
                    grant_id: g.id,
                    client_host: super::mcp_oauth::host_of(&g.client_id),
                    client_verified: !super::mcp_oauth::is_registered(&g.client_id),
                    client_id: g.client_id.clone(),
                    client_name: g.client_name.clone(),
                    resource: g.resource.clone(),
                    approved_by: g.approved_by,
                    approved_by_name: name_of(g.approved_by),
                    approved_at: g.approved_at,
                });
            KeySummary {
                oauth,
                ..KeySummary::from(key)
            }
        })
        .collect())
}

/// Replaces what the key `key_id` may do with `scopes`, from its next call on; the key itself
/// stays, so its agent goes on with the one it has. Needs `api_keys.manage`.
///
/// Scopes are read as in [`create`], but none at all is `VALIDATION` with
/// `details.field = "scopes"`: a key that may do nothing is revoked instead. What is added must be
/// the caller's own (`FORBIDDEN` as in [`create`]); what the key already had may stay or go. A key
/// that is not this workspace's is `NOT_FOUND`; a revoked one, and one backing an OAuth grant
/// (`details.reason = "oauth_connection"`: its permissions are those its person approved, so it is
/// connected again instead), is `CONFLICT`. Writes `api_keys.set_scopes` (payload `name`, `prefix`,
/// `scopes`, `added`, `removed`); the same scopes again change and write nothing.
pub async fn set_scopes(
    deps: &Deps,
    ctx: &Ctx,
    key_id: ApiKeyId,
    scopes: &[String],
) -> Result<KeySummary, AppError> {
    ctx.require(Permission::ApiKeysManage)?;
    let wanted = parse_permissions(scopes)?;
    if wanted.is_empty() {
        return Err(invalid("scopes", "choose at least one permission"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut key = repos
        .api_keys()
        .find(key_id)
        .await?
        .ok_or_else(|| AppError::not_found(NO_SUCH_KEY))?;
    if key.status == ApiKeyStatus::Revoked {
        return Err(AppError::conflict("the API key is revoked"));
    }
    if repos.mcp_oauth().grant_by_key(key_id).await?.is_some() {
        return Err(AppError::conflict_with(
            "a connection's permissions are those its person approved: connect it again",
            json!({ "reason": "oauth_connection" }),
        ));
    }
    let had = granted_scopes(&key);
    let added: BTreeSet<Permission> = wanted.difference(&had).copied().collect();
    let removed: BTreeSet<Permission> = had.difference(&wanted).copied().collect();
    within_own_permissions(ctx, added.clone())?;
    if added.is_empty() && removed.is_empty() {
        return Ok(key.into());
    }
    repos
        .api_keys()
        .set_scopes(key_id, &wanted, ctx.now)
        .await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "api_keys.set_scopes",
            "api_key",
            key_id,
            json!({
                "name": key.name,
                "prefix": key.prefix,
                "scopes": permission_keys(&wanted),
                "added": permission_keys(&added),
                "removed": permission_keys(&removed),
            }),
        )?)
        .await?;
    repos.commit().await?;
    key.scopes = wanted;
    key.scopes_at = Some(ctx.now);
    Ok(key.into())
}

/// Revokes the key `key_id` at the context's time; it authenticates no more. Needs
/// `api_keys.manage`.
///
/// A key that is not this workspace's is `NOT_FOUND`; one already revoked is `CONFLICT`. Writes
/// `api_keys.revoke` (payload `name`, `prefix`). A key backing an OAuth grant also revokes the
/// grant, deletes its codes and tokens, and writes `oauth.revoke` (payload `client_id`,
/// `reason`).
pub async fn revoke(deps: &Deps, ctx: &Ctx, key_id: ApiKeyId) -> Result<(), AppError> {
    ctx.require(Permission::ApiKeysManage)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let key = repos
        .api_keys()
        .list()
        .await?
        .into_iter()
        .find(|k| k.id == key_id)
        .ok_or_else(|| AppError::not_found(NO_SUCH_KEY))?;
    if key.status == ApiKeyStatus::Revoked {
        return Err(AppError::conflict("the API key is already revoked"));
    }
    // A key backing an OAuth grant: the grant is locked first, then the key, then its tokens,
    // the order every OAuth path keeps.
    let grant = match repos.mcp_oauth().grant_by_key(key_id).await? {
        Some(g) => repos.mcp_oauth().grant_lock(g.id).await?,
        None => None,
    };
    repos.api_keys().revoke(key_id, ctx.now).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "api_keys.revoke",
            "api_key",
            key_id,
            json!({ "name": key.name, "prefix": key.prefix }),
        )?)
        .await?;
    if let Some(grant) = grant
        && grant.revoked_at.is_none()
    {
        super::mcp_oauth::revoke_grant(repos.as_mut(), ctx, &grant).await?;
    }
    repos.commit().await
}

/// The token of an `Authorization` header's value `Bearer <token>` (the scheme in any case), if it
/// names a non-empty one: how the MCP endpoint and the voice bridge's routes read their key.
pub fn bearer_of(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    match token.trim() {
        "" => None,
        token => Some(token),
    }
}

/// The principal behind a bearer key, at the clock's time.
///
/// The key must start with [`KEY_PREFIX`], be known by its hash, be active, and have been issued
/// by a user who is still an active member of its workspace; otherwise `UNAUTHENTICATED`, always
/// with the same message. The principal acts with the key's scopes that the issuer's current
/// role still grants, and under that role's key. The key's `last_used_at` is set to now unless
/// it is already less than [`LAST_USED_RESOLUTION`] old.
pub async fn authenticate(deps: &Deps, bearer: &str) -> Result<AgentPrincipal, AppError> {
    if !bearer.starts_with(KEY_PREFIX) {
        return Err(invalid_key());
    }
    // The key is found in a platform-wide transaction of its own: its workspace is not yet known.
    let found = {
        let mut platform = deps.uow.platform().await?;
        platform.api_key_find_by_hash(&hash_token(bearer)).await?
    };
    let key = found
        .filter(|k| k.status == ApiKeyStatus::Active)
        .ok_or_else(invalid_key)?;

    let now = deps.clock.now();
    let mut repos = deps.uow.tenant(key.workspace_id).await?;
    let principal = principal_of_key(repos.as_mut(), &key, now).await?;
    repos.commit().await?;
    Ok(principal)
}

/// The principal acting through the active key `key` at `now`, in the bundle of its workspace:
/// the issuer must still be an active member there, and the principal acts with the key's scopes
/// the issuer's current role still grants, under that role's key. The key's `last_used_at` is set
/// to `now` unless it is already less than [`LAST_USED_RESOLUTION`] old. A key that is not active,
/// or an issuer who is no longer an active member, is `UNAUTHENTICATED` ([`INVALID_KEY`]).
///
/// The one rule an API key and an OAuth access token (`usecases::mcp_oauth`, through the key
/// backing its grant) both resolve through.
pub(crate) async fn principal_of_key(
    repos: &mut dyn TenantRepos,
    key: &ApiKeyRow,
    now: OffsetDateTime,
) -> Result<AgentPrincipal, AppError> {
    if key.status != ApiKeyStatus::Active {
        return Err(invalid_key());
    }
    let membership = repos
        .memberships()
        .find_by_user(key.issued_by)
        .await?
        .filter(|m| m.status == MembershipStatus::Active)
        .ok_or_else(invalid_key)?;
    let role = repos
        .roles()
        .find(membership.role_id)
        .await?
        .ok_or_else(|| AppError::internal("membership refers to a missing role"))?;
    let permissions = effective_scopes(key, &role.permissions);
    if key
        .last_used_at
        .is_none_or(|last| now - last >= LAST_USED_RESOLUTION)
    {
        repos.api_keys().touch_last_used(key.id, now).await?;
    }
    Ok(AgentPrincipal {
        workspace_id: key.workspace_id,
        api_key_id: key.id,
        issued_by: key.issued_by,
        issuer_role_key: role.key,
        permissions,
    })
}

/// What key `key` was given: its scopes, and, for a key that held every permission there was when
/// they were chosen (the bridges' and the team's own aside, which a connection is never given:
/// `mcp_oauth::NOT_GRANTABLE`), the permissions added to Jeeta after that too: it was made to hold
/// everything. Without this a key or a connection made before a permission existed never gets it
/// (owner 2026-12-18: the agents connected before `flow.work` could not use the map's records).
pub fn granted_scopes(key: &ApiKeyRow) -> BTreeSet<Permission> {
    let withheld = super::mcp_oauth::NOT_GRANTABLE;
    let chosen_at = key.scopes_at.unwrap_or(key.created_at);
    let existed = |p: &Permission| p.since() <= chosen_at;
    let everything: Vec<&Permission> = Permission::all()
        .iter()
        .filter(|p| existed(p) && !withheld.contains(p))
        .collect();
    // While Jeeta's only permissions were reading ones, holding them all said nothing more than
    // a reader's key does.
    let reading = [Permission::WorkspaceRead, Permission::LedgerRead];
    let held_everything = everything.iter().any(|p| !reading.contains(p))
        && everything.iter().all(|p| key.scopes.contains(p));
    Permission::all()
        .iter()
        .copied()
        .filter(|p| {
            key.scopes.contains(p) || (held_everything && !existed(p) && !withheld.contains(p))
        })
        .collect()
}

/// What key `key` may do for an issuer whose role holds `held`: what it was given
/// ([`granted_scopes`]) within the role.
pub fn effective_scopes(key: &ApiKeyRow, held: &BTreeSet<Permission>) -> BTreeSet<Permission> {
    granted_scopes(key).intersection(held).copied().collect()
}

/// The context of a call an agent makes at `now` through connection `connection_id` with the
/// key behind `p`: an agent actor on the issuer's authority, with the key's effective scopes and
/// the issuer's role key (so an owner's agent counts as an owner, within its scopes).
pub fn ctx_for_agent(
    p: &AgentPrincipal,
    connection_id: AgentConnectionId,
    now: OffsetDateTime,
) -> Ctx {
    Ctx {
        workspace_id: p.workspace_id,
        actor: Actor::Agent {
            connection_id,
            user_id: p.issued_by,
        },
        permissions: p.permissions.clone(),
        role_key: Some(p.issuer_role_key.clone()),
        now,
        agent_connection_id: Some(connection_id),
    }
}

// ---------------------------------------------------------------------------------------------
// Rules
// ---------------------------------------------------------------------------------------------

/// `requested`, when the caller holds every permission in it; else `FORBIDDEN` as [`refusal`]
/// gives `ExceedsOwnAuthority`, naming the missing keys.
fn within_own_permissions(
    ctx: &Ctx,
    requested: BTreeSet<Permission>,
) -> Result<BTreeSet<Permission>, AppError> {
    let missing: BTreeSet<Permission> = requested.difference(&ctx.permissions).copied().collect();
    if missing.is_empty() {
        return Ok(requested);
    }
    let mut err = refusal(ctx, TenancyError::ExceedsOwnAuthority { missing });
    "the scopes include permissions the issuer does not hold".clone_into(&mut err.message);
    Err(err)
}

fn invalid_key() -> AppError {
    AppError::unauthenticated(INVALID_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_made(at: OffsetDateTime, scopes: &[Permission]) -> ApiKeyRow {
        ApiKeyRow {
            id: ApiKeyId::new_v7(),
            workspace_id: WorkspaceId::new_v7(),
            name: "agent".into(),
            prefix: "jt_live_abcd".into(),
            key_hash: String::new(),
            scopes: scopes.iter().copied().collect(),
            issued_by: UserId::new_v7(),
            status: ApiKeyStatus::Active,
            created_at: at,
            scopes_at: None,
            last_used_at: None,
            revoked_at: None,
        }
    }

    fn existing_at(at: OffsetDateTime, withheld: bool) -> Vec<Permission> {
        Permission::all()
            .iter()
            .copied()
            .filter(|p| p.since() <= at)
            .filter(|p| withheld || !super::super::mcp_oauth::NOT_GRANTABLE.contains(p))
            .collect()
    }

    #[test]
    fn a_key_made_to_hold_everything_gets_the_permissions_added_after_it() {
        let made = time::macros::datetime!(2026-12-04 13:00 UTC);
        let owner: BTreeSet<Permission> = Permission::all().iter().copied().collect();
        // A connection approved on 4 December: everything a connection may hold then.
        let connection = key_made(made, &existing_at(made, false));
        let got = effective_scopes(&connection, &owner);
        assert!(got.contains(&Permission::FlowWork));
        assert!(got.contains(&Permission::DesignWork));
        // Never what a connection is not given.
        for p in super::super::mcp_oauth::NOT_GRANTABLE {
            assert!(!got.contains(p), "{p:?}");
        }
        // A key made in the panel with every permission keeps its own, and gains the new ones.
        let panel = key_made(made, &existing_at(made, true));
        let got = effective_scopes(&panel, &owner);
        assert!(got.contains(&Permission::TeamManage) && got.contains(&Permission::FlowWork));
    }

    #[test]
    fn what_was_taken_from_a_key_later_does_not_come_back() {
        let made = time::macros::datetime!(2026-12-04 13:00 UTC);
        let owner: BTreeSet<Permission> = Permission::all().iter().copied().collect();
        let mut key = key_made(made, &existing_at(made, true));
        assert!(granted_scopes(&key).contains(&Permission::FlowWork));
        // Everything but a permission added after the key was made.
        key.scopes = owner
            .iter()
            .copied()
            .filter(|p| *p != Permission::FlowWork)
            .collect();
        key.scopes_at = Some(time::macros::datetime!(2026-12-27 13:00 UTC));
        assert!(!granted_scopes(&key).contains(&Permission::FlowWork));
        assert!(!effective_scopes(&key, &owner).contains(&Permission::FlowWork));
    }

    #[test]
    fn a_key_with_chosen_scopes_keeps_only_those_within_the_role() {
        let made = time::macros::datetime!(2026-12-04 13:00 UTC);
        let owner: BTreeSet<Permission> = Permission::all().iter().copied().collect();
        let chosen = key_made(
            made,
            &[Permission::WorkspaceRead, Permission::ProspectsWork],
        );
        assert_eq!(
            effective_scopes(&chosen, &owner),
            BTreeSet::from([Permission::WorkspaceRead, Permission::ProspectsWork])
        );
        // A bridge's key stays a bridge's key.
        let bridge = key_made(made, &[Permission::CallsBridge]);
        assert_eq!(
            effective_scopes(&bridge, &owner),
            BTreeSet::from([Permission::CallsBridge])
        );
        // A reader's key from the days when reading was all there was stays a reader's.
        let early = time::macros::datetime!(2026-10-22 09:00 UTC);
        let reader = key_made(early, &[Permission::WorkspaceRead, Permission::LedgerRead]);
        assert_eq!(
            effective_scopes(&reader, &owner),
            BTreeSet::from([Permission::WorkspaceRead, Permission::LedgerRead])
        );
        // The role still caps it: a rep's key never grows past the rep.
        let everything = key_made(made, &existing_at(made, false));
        let rep = jt_tenancy::SystemRole::Rep.permissions();
        assert_eq!(effective_scopes(&everything, &rep), rep);
    }

    #[test]
    fn the_plaintext_is_masked_in_debug_output() {
        let key = KeyOut {
            id: ApiKeyId::new_v7(),
            name: "CI".into(),
            prefix: "jt_live_abcd".into(),
            plaintext: "jt_live_abcdefs3cret".into(),
            scopes: BTreeSet::new(),
            created_at: OffsetDateTime::UNIX_EPOCH,
        };
        let text = format!("{key:?}");
        assert!(!text.contains("s3cret"), "{text}");
        assert!(text.contains("jt_live_abcd"), "{text}");
    }
}

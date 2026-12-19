//! The MCP endpoint's OAuth tables in memory (`0064_mcp_oauth`): the grants, codes and tokens of
//! the tenant bundle, and the platform-wide requests and lookups by hash, answering as
//! `jt_pg::repos::mcp_oauth` does.

use std::collections::BTreeSet;

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::mcp_oauth::{
    MAX_LIVE_ACCESS, MAX_LIVE_REFRESH, MAX_RETIRED_REFRESH, McpOAuthRepo, OAuthClientRow,
    OAuthCodeId, OAuthCodeRow, OAuthGrantId, OAuthGrantRow, OAuthRequestRow, OAuthTokenId,
    OAuthTokenKind, OAuthTokenRow,
};
use jt_tenancy::ApiKeyId;
use time::OffsetDateTime;

use super::state::{MemBundle, MemState, exists, same_workspace, unique};
use super::tenant::MemTenant;

/// The OAuth tables.
#[derive(Clone, Debug, Default)]
pub struct MemOAuth {
    pub requests: Vec<OAuthRequestRow>,
    pub grants: Vec<OAuthGrantRow>,
    pub codes: Vec<OAuthCodeRow>,
    pub tokens: Vec<OAuthTokenRow>,
    /// The dynamically registered clients (`0076_mcp_oauth_clients`).
    pub clients: Vec<OAuthClientRow>,
}

// ---------------------------------------------------------------------------------------------
// Platform-wide (called by the platform bundle)
// ---------------------------------------------------------------------------------------------

/// Whether a request with `row`'s id or handle hash is stored.
pub(super) fn request_taken(state: &MemState, row: &OAuthRequestRow) -> bool {
    state
        .mcp_oauth
        .requests
        .iter()
        .any(|r| r.id == row.id || r.handle_hash == row.handle_hash)
}

/// The request with this handle hash.
pub(super) fn request_by_hash(state: &MemState, handle_hash: &str) -> Option<OAuthRequestRow> {
    state
        .mcp_oauth
        .requests
        .iter()
        .find(|r| r.handle_hash == handle_hash)
        .cloned()
}

/// The code with this hash.
pub(super) fn code_by_hash(state: &MemState, code_hash: &str) -> Option<OAuthCodeRow> {
    state
        .mcp_oauth
        .codes
        .iter()
        .find(|c| c.code_hash == code_hash)
        .cloned()
}

/// The token with this hash.
pub(super) fn token_by_hash(state: &MemState, token_hash: &str) -> Option<OAuthTokenRow> {
    state
        .mcp_oauth
        .tokens
        .iter()
        .find(|t| t.token_hash == token_hash)
        .cloned()
}

// ---------------------------------------------------------------------------------------------
// Tenant
// ---------------------------------------------------------------------------------------------

impl MemTenant {
    /// `NOT_FOUND` unless token `id` is this workspace's.
    fn token_here(&self, id: OAuthTokenId) -> Result<(), AppError> {
        if self
            .state()
            .mcp_oauth
            .tokens
            .iter()
            .any(|t| t.workspace_id == self.ws && t.id == id)
        {
            Ok(())
        } else {
            Err(AppError::not_found("no such OAuth token"))
        }
    }

    fn grant_here(&self, id: OAuthGrantId) -> Option<&OAuthGrantRow> {
        self.state()
            .mcp_oauth
            .grants
            .iter()
            .find(|g| g.workspace_id == self.ws && g.id == id)
    }
}

#[async_trait]
impl McpOAuthRepo for MemTenant {
    async fn grant_insert(&mut self, row: OAuthGrantRow) -> Result<(), AppError> {
        self.call(|this| {
            same_workspace(this.ws, row.workspace_id)?;
            let ws = this.ws;
            let state = this.state();
            if !state
                .api_keys
                .iter()
                .any(|k| k.workspace_id == ws && k.id == row.api_key_id)
            {
                return Err(AppError::not_found("no such API key"));
            }
            exists(
                state.user(row.approved_by).is_some(),
                "mcp_oauth_grants.approved_by",
            )?;
            unique(
                !state
                    .mcp_oauth
                    .grants
                    .iter()
                    .any(|g| g.id == row.id || g.api_key_id == row.api_key_id),
                "OAuth grant is already taken",
            )?;
            this.tx.write(move |s| s.mcp_oauth.grants.push(row.clone()));
            Ok(())
        })
    }

    async fn grant_find(&mut self, id: OAuthGrantId) -> Result<Option<OAuthGrantRow>, AppError> {
        Ok(self.grant_here(id).cloned())
    }

    async fn grant_lock(&mut self, id: OAuthGrantId) -> Result<Option<OAuthGrantRow>, AppError> {
        self.tx.lock_oauth().await;
        Ok(self.grant_here(id).cloned())
    }

    async fn grant_by_key(&mut self, key: ApiKeyId) -> Result<Option<OAuthGrantRow>, AppError> {
        Ok(self
            .state()
            .mcp_oauth
            .grants
            .iter()
            .find(|g| g.workspace_id == self.ws && g.api_key_id == key)
            .cloned())
    }

    async fn grants(&mut self) -> Result<Vec<OAuthGrantRow>, AppError> {
        let mut grants: Vec<OAuthGrantRow> = self
            .state()
            .mcp_oauth
            .grants
            .iter()
            .filter(|g| g.workspace_id == self.ws)
            .cloned()
            .collect();
        grants.sort_by_key(|g| (g.approved_at, g.id));
        Ok(grants)
    }

    async fn grant_revoke(
        &mut self,
        id: OAuthGrantId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), AppError> {
        let reason = reason.to_owned();
        self.call(|this| {
            if this.grant_here(id).is_none() {
                return Err(AppError::not_found("no such OAuth grant"));
            }
            this.tx.write(move |s| {
                if let Some(g) = s.mcp_oauth.grants.iter_mut().find(|g| g.id == id) {
                    if g.revoked_at.is_none() {
                        g.revoked_at = Some(at);
                    }
                    if g.revoke_reason.is_none() {
                        g.revoke_reason = Some(reason.clone());
                    }
                }
                s.mcp_oauth.tokens.retain(|t| t.grant_id != id);
                s.mcp_oauth.codes.retain(|c| c.grant_id != id);
            });
            Ok(())
        })
    }

    async fn grant_redeemed(
        &mut self,
        id: OAuthGrantId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        self.call(|this| {
            if this.grant_here(id).is_none() {
                return Err(AppError::not_found("no such OAuth grant"));
            }
            this.tx.write(move |s| {
                if let Some(g) = s.mcp_oauth.grants.iter_mut().find(|g| g.id == id)
                    && g.redeemed_at.is_none()
                {
                    g.redeemed_at = Some(at);
                }
            });
            Ok(())
        })
    }

    async fn abandoned_delete(&mut self, before: OffsetDateTime) -> Result<u64, AppError> {
        let ws = self.ws;
        let keys: Vec<ApiKeyId> = self
            .state()
            .mcp_oauth
            .grants
            .iter()
            .filter(|g| g.workspace_id == ws && g.redeemed_at.is_none() && g.approved_at < before)
            .map(|g| g.api_key_id)
            .collect();
        let gone = keys.len() as u64;
        // As the foreign keys cascade in Postgres: the key, its grant, the grant's codes and
        // tokens, and anything else hanging off the key.
        self.tx.write(move |s| {
            let grants: Vec<OAuthGrantId> = s
                .mcp_oauth
                .grants
                .iter()
                .filter(|g| keys.contains(&g.api_key_id))
                .map(|g| g.id)
                .collect();
            s.api_keys.retain(|k| !keys.contains(&k.id));
            s.agent_connections
                .retain(|c| !keys.contains(&c.api_key_id));
            s.agent_wakes.retain(|w| !keys.contains(&w.row.api_key_id));
            s.mcp_oauth.grants.retain(|g| !grants.contains(&g.id));
            s.mcp_oauth.codes.retain(|c| !grants.contains(&c.grant_id));
            s.mcp_oauth.tokens.retain(|t| !grants.contains(&t.grant_id));
        });
        Ok(gone)
    }

    async fn codes_purge(&mut self, before: OffsetDateTime) -> Result<u64, AppError> {
        let ws = self.ws;
        let gone = self
            .state()
            .mcp_oauth
            .codes
            .iter()
            .filter(|c| c.workspace_id == ws && c.expires_at < before)
            .count() as u64;
        self.tx.write(move |s| {
            s.mcp_oauth
                .codes
                .retain(|c| !(c.workspace_id == ws && c.expires_at < before));
        });
        Ok(gone)
    }

    async fn code_insert(&mut self, row: OAuthCodeRow) -> Result<(), AppError> {
        self.call(|this| {
            same_workspace(this.ws, row.workspace_id)?;
            if this.grant_here(row.grant_id).is_none() {
                return Err(AppError::not_found("no such OAuth grant"));
            }
            unique(
                !this
                    .state()
                    .mcp_oauth
                    .codes
                    .iter()
                    .any(|c| c.id == row.id || c.code_hash == row.code_hash),
                "OAuth code is already taken",
            )?;
            this.tx.write(move |s| s.mcp_oauth.codes.push(row.clone()));
            Ok(())
        })
    }

    async fn code_lock(&mut self, id: OAuthCodeId) -> Result<Option<OAuthCodeRow>, AppError> {
        self.tx.lock_oauth().await;
        Ok(self
            .state()
            .mcp_oauth
            .codes
            .iter()
            .find(|c| c.workspace_id == self.ws && c.id == id)
            .cloned())
    }

    async fn code_mark_used(
        &mut self,
        id: OAuthCodeId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        self.call(|this| {
            let ws = this.ws;
            if !this
                .state()
                .mcp_oauth
                .codes
                .iter()
                .any(|c| c.workspace_id == ws && c.id == id)
            {
                return Err(AppError::not_found("no such OAuth code"));
            }
            this.tx.write(move |s| {
                if let Some(c) = s.mcp_oauth.codes.iter_mut().find(|c| c.id == id) {
                    c.used_at = Some(at);
                }
            });
            Ok(())
        })
    }

    async fn token_insert(&mut self, row: OAuthTokenRow) -> Result<(), AppError> {
        self.call(|this| {
            same_workspace(this.ws, row.workspace_id)?;
            if this.grant_here(row.grant_id).is_none() {
                return Err(AppError::not_found("no such OAuth grant"));
            }
            unique(
                !this
                    .state()
                    .mcp_oauth
                    .tokens
                    .iter()
                    .any(|t| t.id == row.id || t.token_hash == row.token_hash),
                "OAuth token is already taken",
            )?;
            this.tx.write(move |s| s.mcp_oauth.tokens.push(row.clone()));
            Ok(())
        })
    }

    async fn token_lock(&mut self, id: OAuthTokenId) -> Result<Option<OAuthTokenRow>, AppError> {
        self.tx.lock_oauth().await;
        Ok(self
            .state()
            .mcp_oauth
            .tokens
            .iter()
            .find(|t| t.workspace_id == self.ws && t.id == id)
            .cloned())
    }

    async fn token_rotate(&mut self, id: OAuthTokenId, at: OffsetDateTime) -> Result<(), AppError> {
        self.call(|this| {
            this.token_here(id)?;
            this.tx.write(move |s| {
                let Some(t) = s.mcp_oauth.tokens.iter_mut().find(|t| t.id == id) else {
                    return;
                };
                if t.retired_at.is_none() {
                    t.retired_at = Some(at);
                    t.rotated_at = Some(at);
                }
                let (grant, parent) = (t.grant_id, t.parent_id);
                // Its live siblings are superseded: retired, not by rotation.
                for sibling in s.mcp_oauth.tokens.iter_mut().filter(|o| {
                    o.id != id
                        && o.grant_id == grant
                        && o.kind == OAuthTokenKind::Refresh
                        && o.retired_at.is_none()
                        && o.parent_id == parent
                }) {
                    sibling.retired_at = Some(at);
                }
            });
            Ok(())
        })
    }

    async fn token_grace(&mut self, id: OAuthTokenId, max: u32) -> Result<bool, AppError> {
        self.call(|this| {
            this.token_here(id)?;
            let uses = this
                .state()
                .mcp_oauth
                .tokens
                .iter()
                .find(|t| t.id == id)
                .map_or(0, |t| t.grace_uses);
            if uses >= max {
                return Ok(false);
            }
            this.tx.write(move |s| {
                if let Some(t) = s.mcp_oauth.tokens.iter_mut().find(|t| t.id == id)
                    && t.grace_uses < max
                {
                    t.grace_uses += 1;
                }
            });
            Ok(true)
        })
    }

    async fn trim(
        &mut self,
        grant: OAuthGrantId,
        now: OffsetDateTime,
        keep: time::Duration,
    ) -> Result<u64, AppError> {
        let ws = self.ws;
        let old = now - keep;
        let mut tables = self.state().mcp_oauth.clone();
        let before = tables.tokens.len() + tables.codes.len();
        let mine = move |t: &OAuthTokenRow| t.workspace_id == ws && t.grant_id == grant;
        tables.tokens.retain(|t| {
            !(mine(t)
                && match t.kind {
                    OAuthTokenKind::Access => t.expires_at <= now,
                    OAuthTokenKind::Refresh => {
                        t.expires_at <= now || t.retired_at.is_some_and(|r| r < old)
                    }
                })
        });
        tables
            .codes
            .retain(|c| !(c.workspace_id == ws && c.grant_id == grant && c.expires_at < old));
        // Newest first: by creation, then id.
        let newest = |list: &mut Vec<&OAuthTokenRow>| {
            list.sort_by_key(|t| std::cmp::Reverse((t.created_at, t.id)));
        };
        let mut live: Vec<&OAuthTokenRow> = tables
            .tokens
            .iter()
            .filter(|t| mine(t) && t.kind == OAuthTokenKind::Refresh && t.retired_at.is_none())
            .collect();
        newest(&mut live);
        let surplus: Vec<OAuthTokenId> = live.iter().skip(MAX_LIVE_REFRESH).map(|t| t.id).collect();
        for t in tables.tokens.iter_mut().filter(|t| surplus.contains(&t.id)) {
            t.retired_at = Some(now);
        }
        let mut retired: Vec<&OAuthTokenRow> = tables
            .tokens
            .iter()
            .filter(|t| mine(t) && t.kind == OAuthTokenKind::Refresh && t.retired_at.is_some())
            .collect();
        retired.sort_by_key(|t| std::cmp::Reverse((t.retired_at, t.created_at, t.id)));
        let mut drop: Vec<OAuthTokenId> = retired
            .iter()
            .skip(MAX_RETIRED_REFRESH)
            .map(|t| t.id)
            .collect();
        let mut access: Vec<&OAuthTokenRow> = tables
            .tokens
            .iter()
            .filter(|t| mine(t) && t.kind == OAuthTokenKind::Access)
            .collect();
        newest(&mut access);
        drop.extend(access.iter().skip(MAX_LIVE_ACCESS).map(|t| t.id));
        tables.tokens.retain(|t| !drop.contains(&t.id));
        let after = tables.tokens.len() + tables.codes.len();
        let changed = (before - after + surplus.len()) as u64;
        // Written back as the rows to delete and retire, by id, as the Postgres statements touch
        // only the rows they name: a row another bundle commits meanwhile is left alone.
        let kept_tokens: BTreeSet<OAuthTokenId> = tables.tokens.iter().map(|t| t.id).collect();
        let kept_codes: BTreeSet<OAuthCodeId> = tables.codes.iter().map(|c| c.id).collect();
        let state = self.state();
        let gone_tokens: BTreeSet<OAuthTokenId> = state
            .mcp_oauth
            .tokens
            .iter()
            .filter(|t| mine(t) && !kept_tokens.contains(&t.id))
            .map(|t| t.id)
            .collect();
        let gone_codes: BTreeSet<OAuthCodeId> = state
            .mcp_oauth
            .codes
            .iter()
            .filter(|c| c.workspace_id == ws && c.grant_id == grant && !kept_codes.contains(&c.id))
            .map(|c| c.id)
            .collect();
        self.tx.write(move |s| {
            s.mcp_oauth.tokens.retain(|t| !gone_tokens.contains(&t.id));
            s.mcp_oauth.codes.retain(|c| !gone_codes.contains(&c.id));
            for t in s
                .mcp_oauth
                .tokens
                .iter_mut()
                .filter(|t| surplus.contains(&t.id))
            {
                if t.retired_at.is_none() {
                    t.retired_at = Some(now);
                }
            }
        });
        Ok(changed)
    }
}

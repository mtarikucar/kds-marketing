//! `mcp_oauth_*` (`0064_mcp_oauth`): the MCP endpoint's OAuth grants, codes and tokens of a
//! workspace, plus the platform-wide pending requests and lookups by hash, and the dynamically
//! registered clients (`0076_mcp_oauth_clients`).
//!
//! Every statement that deletes is part of the bound the port describes (`McpOAuthRepo`): rows
//! are removed in the transactions that make or end them, never by a sweeper.

use std::collections::BTreeSet;

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::mcp_oauth::{
    MAX_LIVE_ACCESS, MAX_LIVE_REFRESH, MAX_RETIRED_REFRESH, McpOAuthRepo, OAuthClientRow,
    OAuthCodeId, OAuthCodeRow, OAuthGrantId, OAuthGrantRow, OAuthRequestId, OAuthRequestRow,
    OAuthTokenId, OAuthTokenKind, OAuthTokenRow,
};
use jt_tenancy::{ApiKeyId, Permission, UserId, WorkspaceId};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_sqlx, permission_keys, permissions_from, same_workspace, stored};
use crate::tx::PlatformTx;
use crate::uow::PgTenantRepos;

const GRANT_COLUMNS: &str = "id, workspace_id, api_key_id, client_id, client_name, resource, \
                             approved_by, approved_at, redeemed_at, revoked_at, revoke_reason";
const CODE_COLUMNS: &str = "id, workspace_id, grant_id, code_hash, redirect_uri, code_challenge, \
                            resource, created_at, expires_at, used_at";
const TOKEN_COLUMNS: &str = "id, workspace_id, grant_id, kind, token_hash, created_at, \
                             expires_at, retired_at, rotated_at, grace_uses, parent_id";
const REQUEST_COLUMNS: &str = "id, handle_hash, client_id, client_name, redirect_uri, state, \
                               code_challenge, resource, locked_slug, requested, user_id, \
                               consent_hash, created_at, expires_at";

#[derive(sqlx::FromRow)]
struct GrantRecord {
    id: Uuid,
    workspace_id: Uuid,
    api_key_id: Uuid,
    client_id: String,
    client_name: String,
    resource: String,
    approved_by: Uuid,
    approved_at: OffsetDateTime,
    redeemed_at: Option<OffsetDateTime>,
    revoked_at: Option<OffsetDateTime>,
    revoke_reason: Option<String>,
}

impl From<GrantRecord> for OAuthGrantRow {
    fn from(r: GrantRecord) -> Self {
        OAuthGrantRow {
            id: OAuthGrantId(r.id),
            workspace_id: WorkspaceId(r.workspace_id),
            api_key_id: ApiKeyId(r.api_key_id),
            client_id: r.client_id,
            client_name: r.client_name,
            resource: r.resource,
            approved_by: UserId(r.approved_by),
            approved_at: r.approved_at,
            redeemed_at: r.redeemed_at,
            revoked_at: r.revoked_at,
            revoke_reason: r.revoke_reason,
        }
    }
}

#[derive(sqlx::FromRow)]
struct CodeRecord {
    id: Uuid,
    workspace_id: Uuid,
    grant_id: Uuid,
    code_hash: String,
    redirect_uri: String,
    code_challenge: String,
    resource: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    used_at: Option<OffsetDateTime>,
}

impl From<CodeRecord> for OAuthCodeRow {
    fn from(r: CodeRecord) -> Self {
        OAuthCodeRow {
            id: OAuthCodeId(r.id),
            workspace_id: WorkspaceId(r.workspace_id),
            grant_id: OAuthGrantId(r.grant_id),
            code_hash: r.code_hash,
            redirect_uri: r.redirect_uri,
            code_challenge: r.code_challenge,
            resource: r.resource,
            created_at: r.created_at,
            expires_at: r.expires_at,
            used_at: r.used_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct TokenRecord {
    id: Uuid,
    workspace_id: Uuid,
    grant_id: Uuid,
    kind: String,
    token_hash: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    retired_at: Option<OffsetDateTime>,
    rotated_at: Option<OffsetDateTime>,
    grace_uses: i32,
    parent_id: Option<Uuid>,
}

impl TokenRecord {
    fn into_row(self) -> Result<OAuthTokenRow, AppError> {
        Ok(OAuthTokenRow {
            id: OAuthTokenId(self.id),
            workspace_id: WorkspaceId(self.workspace_id),
            grant_id: OAuthGrantId(self.grant_id),
            kind: stored(OAuthTokenKind::parse(&self.kind), "mcp_oauth_tokens.kind")?,
            token_hash: self.token_hash,
            created_at: self.created_at,
            expires_at: self.expires_at,
            retired_at: self.retired_at,
            rotated_at: self.rotated_at,
            grace_uses: u32::try_from(self.grace_uses).unwrap_or(u32::MAX),
            parent_id: self.parent_id.map(OAuthTokenId),
        })
    }
}

#[derive(sqlx::FromRow)]
struct RequestRecord {
    id: Uuid,
    handle_hash: String,
    client_id: String,
    client_name: String,
    redirect_uri: String,
    state: Option<String>,
    code_challenge: String,
    resource: String,
    locked_slug: Option<String>,
    requested: Option<Vec<String>>,
    user_id: Option<Uuid>,
    consent_hash: Option<String>,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
}

impl From<RequestRecord> for OAuthRequestRow {
    fn from(r: RequestRecord) -> Self {
        OAuthRequestRow {
            id: OAuthRequestId(r.id),
            handle_hash: r.handle_hash,
            client_id: r.client_id,
            client_name: r.client_name,
            redirect_uri: r.redirect_uri,
            state: r.state,
            code_challenge: r.code_challenge,
            resource: r.resource,
            locked_slug: r.locked_slug,
            requested: r
                .requested
                .map(|keys| permissions_from(keys, "mcp_oauth_requests.requested")),
            user_id: r.user_id.map(UserId),
            consent_hash: r.consent_hash,
            created_at: r.created_at,
            expires_at: r.expires_at,
        }
    }
}

fn requested_keys(requested: Option<&BTreeSet<Permission>>) -> Option<Vec<&'static str>> {
    requested.map(permission_keys)
}

/// A bound as a SQL `offset`.
fn offset(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

// ---------------------------------------------------------------------------------------------
// Platform-wide
// ---------------------------------------------------------------------------------------------

/// Stores a pending request; a taken handle hash is `CONFLICT`.
pub(crate) async fn request_insert(
    tx: &mut PlatformTx<'_>,
    row: OAuthRequestRow,
) -> Result<(), AppError> {
    let done = sqlx::query(
        // archtest: platform-wide
        "insert into mcp_oauth_requests (id, handle_hash, client_id, client_name, redirect_uri, \
         state, code_challenge, resource, locked_slug, requested, user_id, consent_hash, \
         created_at, expires_at) \
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
         on conflict do nothing",
    )
    .bind(row.id.as_uuid())
    .bind(&row.handle_hash)
    .bind(&row.client_id)
    .bind(&row.client_name)
    .bind(&row.redirect_uri)
    .bind(&row.state)
    .bind(&row.code_challenge)
    .bind(&row.resource)
    .bind(&row.locked_slug)
    .bind(requested_keys(row.requested.as_ref()))
    .bind(row.user_id.map(|u| u.as_uuid()))
    .bind(&row.consent_hash)
    .bind(row.created_at)
    .bind(row.expires_at)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "insert OAuth request"))?;
    if done.rows_affected() == 0 {
        return Err(AppError::conflict("OAuth request is already taken"));
    }
    Ok(())
}

/// The request with this handle hash, locked.
pub(crate) async fn request_lock(
    tx: &mut PlatformTx<'_>,
    handle_hash: &str,
) -> Result<Option<OAuthRequestRow>, AppError> {
    let record: Option<RequestRecord> = sqlx::query_as(&format!(
        // archtest: platform-wide
        "select {REQUEST_COLUMNS} from mcp_oauth_requests where handle_hash = $1 for update"
    ))
    .bind(handle_hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "lock OAuth request"))?;
    Ok(record.map(OAuthRequestRow::from))
}

/// Stores the request's claiming user and consent hash.
pub(crate) async fn request_update(
    tx: &mut PlatformTx<'_>,
    row: &OAuthRequestRow,
) -> Result<(), AppError> {
    let done = sqlx::query(
        // archtest: platform-wide
        "update mcp_oauth_requests set user_id = $2, consent_hash = $3 where id = $1",
    )
    .bind(row.id.as_uuid())
    .bind(row.user_id.map(|u| u.as_uuid()))
    .bind(&row.consent_hash)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "update OAuth request"))?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found("no such authorization request"));
    }
    Ok(())
}

/// Deletes the request `id`.
pub(crate) async fn request_delete(
    tx: &mut PlatformTx<'_>,
    id: OAuthRequestId,
) -> Result<(), AppError> {
    let done = sqlx::query(
        // archtest: platform-wide
        "delete from mcp_oauth_requests where id = $1",
    )
    .bind(id.as_uuid())
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "delete OAuth request"))?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found("no such authorization request"));
    }
    Ok(())
}

/// Deletes the requests that expired before `before`.
pub(crate) async fn requests_purge(
    tx: &mut PlatformTx<'_>,
    before: OffsetDateTime,
) -> Result<u64, AppError> {
    let done = sqlx::query(
        // archtest: platform-wide
        "delete from mcp_oauth_requests where expires_at < $1",
    )
    .bind(before)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "purge OAuth requests"))?;
    Ok(done.rows_affected())
}

#[derive(sqlx::FromRow)]
struct ClientRecord {
    client_id: String,
    client_name: String,
    redirect_uris: Vec<String>,
    created_at: OffsetDateTime,
    last_used_at: Option<OffsetDateTime>,
}

impl From<ClientRecord> for OAuthClientRow {
    fn from(r: ClientRecord) -> Self {
        OAuthClientRow {
            client_id: r.client_id,
            client_name: r.client_name,
            redirect_uris: r.redirect_uris,
            created_at: r.created_at,
            last_used_at: r.last_used_at,
        }
    }
}

/// Stores a registered client; a taken `client_id` is `CONFLICT`.
pub(crate) async fn client_insert(
    tx: &mut PlatformTx<'_>,
    row: OAuthClientRow,
) -> Result<(), AppError> {
    let done = sqlx::query(
        // archtest: platform-wide
        "insert into mcp_oauth_clients (client_id, client_name, redirect_uris, created_at, \
         last_used_at) values ($1, $2, $3, $4, $5) on conflict do nothing",
    )
    .bind(&row.client_id)
    .bind(&row.client_name)
    .bind(&row.redirect_uris)
    .bind(row.created_at)
    .bind(row.last_used_at)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "insert OAuth client"))?;
    if done.rows_affected() == 0 {
        return Err(AppError::conflict("OAuth client is already registered"));
    }
    Ok(())
}

/// The registered client with this id.
pub(crate) async fn client_find(
    tx: &mut PlatformTx<'_>,
    client_id: &str,
) -> Result<Option<OAuthClientRow>, AppError> {
    let record: Option<ClientRecord> = sqlx::query_as(
        // archtest: platform-wide
        "select client_id, client_name, redirect_uris, created_at, last_used_at \
         from mcp_oauth_clients where client_id = $1",
    )
    .bind(client_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "read OAuth client"))?;
    Ok(record.map(Into::into))
}

/// Records that an authorization request named the client at `now`.
pub(crate) async fn client_touch(
    tx: &mut PlatformTx<'_>,
    client_id: &str,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    sqlx::query(
        // archtest: platform-wide
        "update mcp_oauth_clients set last_used_at = $2 where client_id = $1",
    )
    .bind(client_id)
    .bind(now)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "touch OAuth client"))?;
    Ok(())
}

/// Deletes the clients never used that registered before `unused_before`, and those last used
/// before `idle_before`.
pub(crate) async fn clients_purge(
    tx: &mut PlatformTx<'_>,
    unused_before: OffsetDateTime,
    idle_before: OffsetDateTime,
) -> Result<u64, AppError> {
    let done = sqlx::query(
        // archtest: platform-wide
        "delete from mcp_oauth_clients where (last_used_at is null and created_at < $1) \
         or last_used_at < $2",
    )
    .bind(unused_before)
    .bind(idle_before)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "purge OAuth clients"))?;
    Ok(done.rows_affected())
}

/// The code with this hash, in whichever workspace it belongs to.
pub(crate) async fn code_find_by_hash(
    tx: &mut PlatformTx<'_>,
    code_hash: &str,
) -> Result<Option<OAuthCodeRow>, AppError> {
    let record: Option<CodeRecord> = sqlx::query_as(&format!(
        // archtest: platform-wide
        "select {CODE_COLUMNS} from mcp_oauth_codes where code_hash = $1"
    ))
    .bind(code_hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "find OAuth code by hash"))?;
    Ok(record.map(OAuthCodeRow::from))
}

/// The token with this hash, in whichever workspace it belongs to.
pub(crate) async fn token_find_by_hash(
    tx: &mut PlatformTx<'_>,
    token_hash: &str,
) -> Result<Option<OAuthTokenRow>, AppError> {
    let record: Option<TokenRecord> = sqlx::query_as(&format!(
        // archtest: platform-wide
        "select {TOKEN_COLUMNS} from mcp_oauth_tokens where token_hash = $1"
    ))
    .bind(token_hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "find OAuth token by hash"))?;
    record.map(TokenRecord::into_row).transpose()
}

// ---------------------------------------------------------------------------------------------
// Tenant
// ---------------------------------------------------------------------------------------------

impl PgTenantRepos {
    /// `NOT_FOUND` unless grant `id` is this workspace's (a foreign key alone would accept
    /// another workspace's).
    async fn require_grant(&mut self, id: OAuthGrantId) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let found: Option<Uuid> = sqlx::query_scalar(
            "select id from mcp_oauth_grants where workspace_id = $1 and id = $2",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "check OAuth grant"))?;
        if found.is_none() {
            return Err(AppError::not_found("no such OAuth grant"));
        }
        Ok(())
    }

    /// Runs `sql` with the workspace as `$1`, `grant` as `$2` and `at` as `$3`, and returns how
    /// many rows it touched.
    async fn affect(
        &mut self,
        sql: &str,
        grant: OAuthGrantId,
        at: OffsetDateTime,
        what: &str,
    ) -> Result<u64, AppError> {
        let ws = self.workspace_id();
        let done = sqlx::query(sql)
            .bind(ws.as_uuid())
            .bind(grant.as_uuid())
            .bind(at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, what))?;
        Ok(done.rows_affected())
    }
}

#[async_trait]
impl McpOAuthRepo for PgTenantRepos {
    async fn grant_insert(&mut self, row: OAuthGrantRow) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        // The key must be this workspace's (a foreign key alone would accept another's).
        let key: Option<Uuid> =
            sqlx::query_scalar("select id from api_keys where workspace_id = $1 and id = $2")
                .bind(ws.as_uuid())
                .bind(row.api_key_id.as_uuid())
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "check OAuth grant key"))?;
        if key.is_none() {
            return Err(AppError::not_found("no such API key"));
        }
        let done = sqlx::query(
            "insert into mcp_oauth_grants (id, workspace_id, api_key_id, client_id, client_name, \
             resource, approved_by, approved_at, redeemed_at, revoked_at, revoke_reason) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) on conflict do nothing",
        )
        .bind(row.id.as_uuid())
        .bind(ws.as_uuid())
        .bind(row.api_key_id.as_uuid())
        .bind(&row.client_id)
        .bind(&row.client_name)
        .bind(&row.resource)
        .bind(row.approved_by.as_uuid())
        .bind(row.approved_at)
        .bind(row.redeemed_at)
        .bind(row.revoked_at)
        .bind(&row.revoke_reason)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert OAuth grant"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("OAuth grant is already taken"));
        }
        Ok(())
    }

    async fn grant_find(&mut self, id: OAuthGrantId) -> Result<Option<OAuthGrantRow>, AppError> {
        let ws = self.workspace_id();
        let record: Option<GrantRecord> = sqlx::query_as(&format!(
            "select {GRANT_COLUMNS} from mcp_oauth_grants where workspace_id = $1 and id = $2"
        ))
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find OAuth grant"))?;
        Ok(record.map(OAuthGrantRow::from))
    }

    async fn grant_lock(&mut self, id: OAuthGrantId) -> Result<Option<OAuthGrantRow>, AppError> {
        let ws = self.workspace_id();
        let record: Option<GrantRecord> = sqlx::query_as(&format!(
            "select {GRANT_COLUMNS} from mcp_oauth_grants \
             where workspace_id = $1 and id = $2 for update"
        ))
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock OAuth grant"))?;
        Ok(record.map(OAuthGrantRow::from))
    }

    async fn grant_by_key(&mut self, key: ApiKeyId) -> Result<Option<OAuthGrantRow>, AppError> {
        let ws = self.workspace_id();
        let record: Option<GrantRecord> = sqlx::query_as(&format!(
            "select {GRANT_COLUMNS} from mcp_oauth_grants \
             where workspace_id = $1 and api_key_id = $2"
        ))
        .bind(ws.as_uuid())
        .bind(key.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find OAuth grant by key"))?;
        Ok(record.map(OAuthGrantRow::from))
    }

    async fn grants(&mut self) -> Result<Vec<OAuthGrantRow>, AppError> {
        let ws = self.workspace_id();
        let records: Vec<GrantRecord> = sqlx::query_as(&format!(
            "select {GRANT_COLUMNS} from mcp_oauth_grants where workspace_id = $1 \
             order by approved_at, id"
        ))
        .bind(ws.as_uuid())
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list OAuth grants"))?;
        Ok(records.into_iter().map(OAuthGrantRow::from).collect())
    }

    async fn grant_revoke(
        &mut self,
        id: OAuthGrantId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let found: Option<Uuid> = sqlx::query_scalar(
            "update mcp_oauth_grants \
             set revoked_at = coalesce(revoked_at, $3), revoke_reason = coalesce(revoke_reason, $4) \
             where workspace_id = $1 and id = $2 returning id",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .bind(at)
        .bind(reason)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "revoke OAuth grant"))?;
        if found.is_none() {
            return Err(AppError::not_found("no such OAuth grant"));
        }
        for (sql, what) in [
            (
                "delete from mcp_oauth_tokens where workspace_id = $1 and grant_id = $2",
                "delete a revoked grant's tokens",
            ),
            (
                "delete from mcp_oauth_codes where workspace_id = $1 and grant_id = $2",
                "delete a revoked grant's codes",
            ),
        ] {
            sqlx::query(sql)
                .bind(ws.as_uuid())
                .bind(id.as_uuid())
                .execute(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, what))?;
        }
        Ok(())
    }

    async fn grant_redeemed(
        &mut self,
        id: OAuthGrantId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let n = self
            .affect(
                "update mcp_oauth_grants set redeemed_at = coalesce(redeemed_at, $3) \
                 where workspace_id = $1 and id = $2",
                id,
                at,
                "mark an OAuth grant redeemed",
            )
            .await?;
        if n == 0 {
            return Err(AppError::not_found("no such OAuth grant"));
        }
        Ok(())
    }

    async fn abandoned_delete(&mut self, before: OffsetDateTime) -> Result<u64, AppError> {
        let ws = self.workspace_id();
        // The key rows go, and their grants (and codes) with them by the foreign keys.
        let done = sqlx::query(
            "delete from api_keys where workspace_id = $1 and id in ( \
             select g.api_key_id from mcp_oauth_grants g \
             where g.workspace_id = $1 and g.redeemed_at is null and g.approved_at < $2)",
        )
        .bind(ws.as_uuid())
        .bind(before)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "delete abandoned OAuth grants"))?;
        Ok(done.rows_affected())
    }

    async fn codes_purge(&mut self, before: OffsetDateTime) -> Result<u64, AppError> {
        let ws = self.workspace_id();
        let done =
            sqlx::query("delete from mcp_oauth_codes where workspace_id = $1 and expires_at < $2")
                .bind(ws.as_uuid())
                .bind(before)
                .execute(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "purge OAuth codes"))?;
        Ok(done.rows_affected())
    }

    async fn code_insert(&mut self, row: OAuthCodeRow) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        self.require_grant(row.grant_id).await?;
        let done = sqlx::query(
            "insert into mcp_oauth_codes (id, workspace_id, grant_id, code_hash, redirect_uri, \
             code_challenge, resource, created_at, expires_at, used_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) on conflict do nothing",
        )
        .bind(row.id.as_uuid())
        .bind(ws.as_uuid())
        .bind(row.grant_id.as_uuid())
        .bind(&row.code_hash)
        .bind(&row.redirect_uri)
        .bind(&row.code_challenge)
        .bind(&row.resource)
        .bind(row.created_at)
        .bind(row.expires_at)
        .bind(row.used_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert OAuth code"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("OAuth code is already taken"));
        }
        Ok(())
    }

    async fn code_lock(&mut self, id: OAuthCodeId) -> Result<Option<OAuthCodeRow>, AppError> {
        let ws = self.workspace_id();
        let record: Option<CodeRecord> = sqlx::query_as(&format!(
            "select {CODE_COLUMNS} from mcp_oauth_codes \
             where workspace_id = $1 and id = $2 for update"
        ))
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock OAuth code"))?;
        Ok(record.map(OAuthCodeRow::from))
    }

    async fn code_mark_used(
        &mut self,
        id: OAuthCodeId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let done = sqlx::query(
            "update mcp_oauth_codes set used_at = $3 where workspace_id = $1 and id = $2",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "use OAuth code"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such OAuth code"));
        }
        Ok(())
    }

    async fn token_insert(&mut self, row: OAuthTokenRow) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        self.require_grant(row.grant_id).await?;
        let done = sqlx::query(
            "insert into mcp_oauth_tokens (id, workspace_id, grant_id, kind, token_hash, created_at, \
             expires_at, retired_at, rotated_at, grace_uses, parent_id) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) on conflict do nothing",
        )
        .bind(row.id.as_uuid())
        .bind(ws.as_uuid())
        .bind(row.grant_id.as_uuid())
        .bind(row.kind.key())
        .bind(&row.token_hash)
        .bind(row.created_at)
        .bind(row.expires_at)
        .bind(row.retired_at)
        .bind(row.rotated_at)
        .bind(i32::try_from(row.grace_uses).unwrap_or(i32::MAX))
        .bind(row.parent_id.map(|p| p.as_uuid()))
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert OAuth token"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("OAuth token is already taken"));
        }
        Ok(())
    }

    async fn token_lock(&mut self, id: OAuthTokenId) -> Result<Option<OAuthTokenRow>, AppError> {
        let ws = self.workspace_id();
        let record: Option<TokenRecord> = sqlx::query_as(&format!(
            "select {TOKEN_COLUMNS} from mcp_oauth_tokens \
             where workspace_id = $1 and id = $2 for update"
        ))
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock OAuth token"))?;
        record.map(TokenRecord::into_row).transpose()
    }

    async fn token_rotate(&mut self, id: OAuthTokenId, at: OffsetDateTime) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let rotated: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "update mcp_oauth_tokens \
             set rotated_at = case when retired_at is null then $3 else rotated_at end, \
                 retired_at = coalesce(retired_at, $3) \
             where workspace_id = $1 and id = $2 returning grant_id, parent_id",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .bind(at)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "rotate OAuth token"))?;
        let Some((grant, parent)) = rotated else {
            return Err(AppError::not_found("no such OAuth token"));
        };
        // Its live siblings are superseded: retired, not by rotation.
        sqlx::query(
            "update mcp_oauth_tokens set retired_at = $3 \
             where workspace_id = $1 and grant_id = $4 and kind = 'refresh' \
             and retired_at is null and id <> $2 and parent_id is not distinct from $5",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .bind(at)
        .bind(grant)
        .bind(parent)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "supersede OAuth refresh tokens"))?;
        Ok(())
    }

    async fn token_grace(&mut self, id: OAuthTokenId, max: u32) -> Result<bool, AppError> {
        let ws = self.workspace_id();
        let counted: Option<Uuid> = sqlx::query_scalar(
            "update mcp_oauth_tokens set grace_uses = grace_uses + 1 \
             where workspace_id = $1 and id = $2 and grace_uses < $3 returning id",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .bind(i32::try_from(max).unwrap_or(i32::MAX))
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count an OAuth token's grace"))?;
        if counted.is_some() {
            return Ok(true);
        }
        let exists: Option<Uuid> = sqlx::query_scalar(
            "select id from mcp_oauth_tokens where workspace_id = $1 and id = $2",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find an OAuth token"))?;
        if exists.is_none() {
            return Err(AppError::not_found("no such OAuth token"));
        }
        Ok(false)
    }

    async fn trim(
        &mut self,
        grant: OAuthGrantId,
        now: OffsetDateTime,
        keep: time::Duration,
    ) -> Result<u64, AppError> {
        let old = now - keep;
        let mut n = 0;
        n += self
            .affect(
                "delete from mcp_oauth_tokens where workspace_id = $1 and grant_id = $2 \
                 and kind = 'access' and expires_at <= $3",
                grant,
                now,
                "delete expired OAuth access tokens",
            )
            .await?;
        n += self
            .affect(
                "delete from mcp_oauth_codes where workspace_id = $1 and grant_id = $2 \
                 and expires_at < $3",
                grant,
                old,
                "delete old OAuth codes",
            )
            .await?;
        n += self
            .affect(
                "delete from mcp_oauth_tokens where workspace_id = $1 and grant_id = $2 \
                 and kind = 'refresh' and expires_at <= $3",
                grant,
                now,
                "delete expired OAuth refresh tokens",
            )
            .await?;
        n += self
            .affect(
                "delete from mcp_oauth_tokens where workspace_id = $1 and grant_id = $2 \
                 and kind = 'refresh' and retired_at < $3",
                grant,
                old,
                "delete retired OAuth refresh tokens",
            )
            .await?;
        let ws = self.workspace_id();
        let retire = format!(
            "update mcp_oauth_tokens set retired_at = $3 \
             where workspace_id = $1 and grant_id = $2 and id in ( \
             select id from mcp_oauth_tokens where workspace_id = $1 and grant_id = $2 \
             and kind = 'refresh' and retired_at is null \
             order by created_at desc, id desc offset {})",
            offset(MAX_LIVE_REFRESH)
        );
        n += self
            .affect(&retire, grant, now, "retire surplus OAuth refresh tokens")
            .await?;
        for (sql, what) in [
            (
                format!(
                    "delete from mcp_oauth_tokens where workspace_id = $1 and grant_id = $2 \
                     and id in (select id from mcp_oauth_tokens \
                     where workspace_id = $1 and grant_id = $2 \
                     and kind = 'refresh' and retired_at is not null \
                     order by retired_at desc, created_at desc, id desc offset {})",
                    offset(MAX_RETIRED_REFRESH)
                ),
                "delete surplus retired OAuth refresh tokens",
            ),
            (
                format!(
                    "delete from mcp_oauth_tokens where workspace_id = $1 and grant_id = $2 \
                     and id in (select id from mcp_oauth_tokens \
                     where workspace_id = $1 and grant_id = $2 and kind = 'access' \
                     order by created_at desc, id desc offset {})",
                    offset(MAX_LIVE_ACCESS)
                ),
                "delete surplus OAuth access tokens",
            ),
        ] {
            let done = sqlx::query(&sql)
                .bind(ws.as_uuid())
                .bind(grant.as_uuid())
                .execute(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, what))?;
            n += done.rows_affected();
        }
        Ok(n)
    }
}

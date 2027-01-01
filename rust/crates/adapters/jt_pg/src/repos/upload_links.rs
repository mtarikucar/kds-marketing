//! `studio_upload_links`: agents' short-lived, single-use upload links
//! (`usecases::materials::upload_links`), reached through the platform bundle: a link is found by
//! its token's hash before its workspace is known.

use jt_app::error::AppError;
use jt_app::ports::files::UploadLinkRow;
use jt_tenancy::{AgentConnectionId, ApiKeyId, WorkspaceId};
use time::OffsetDateTime;
use uuid::Uuid;

use super::map_sqlx;
use crate::tx::PlatformTx;

#[derive(sqlx::FromRow)]
struct LinkRecord {
    id: Uuid,
    workspace_id: Uuid,
    token_hash: String,
    api_key_id: Uuid,
    connection_id: Uuid,
    request_key: String,
    filename: String,
    mime: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
}

impl From<LinkRecord> for UploadLinkRow {
    fn from(r: LinkRecord) -> UploadLinkRow {
        UploadLinkRow {
            id: r.id,
            workspace_id: WorkspaceId(r.workspace_id),
            token_hash: r.token_hash,
            api_key_id: ApiKeyId(r.api_key_id),
            connection_id: AgentConnectionId(r.connection_id),
            request_key: r.request_key,
            filename: r.filename,
            mime: r.mime,
            created_at: r.created_at,
            expires_at: r.expires_at,
        }
    }
}

const COLUMNS: &str = "id, workspace_id, token_hash, api_key_id, connection_id, request_key, \
                       filename, mime, created_at, expires_at";

pub(crate) async fn insert(tx: &mut PlatformTx<'_>, row: UploadLinkRow) -> Result<(), AppError> {
    sqlx::query(
        // archtest: platform-wide
        "insert into studio_upload_links \
         (id, workspace_id, token_hash, api_key_id, connection_id, request_key, filename, mime, \
          created_at, expires_at) \
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(row.id)
    .bind(row.workspace_id.0)
    .bind(&row.token_hash)
    .bind(row.api_key_id.0)
    .bind(row.connection_id.0)
    .bind(&row.request_key)
    .bind(&row.filename)
    .bind(&row.mime)
    .bind(row.created_at)
    .bind(row.expires_at)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "insert upload link"))?;
    Ok(())
}

pub(crate) async fn take(
    tx: &mut PlatformTx<'_>,
    token_hash: &str,
) -> Result<Option<UploadLinkRow>, AppError> {
    let record: Option<LinkRecord> = sqlx::query_as(&format!(
        // archtest: platform-wide
        "delete from studio_upload_links where token_hash = $1 returning {COLUMNS}"
    ))
    .bind(token_hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "take upload link"))?;
    Ok(record.map(Into::into))
}

pub(crate) async fn purge(tx: &mut PlatformTx<'_>, now: OffsetDateTime) -> Result<u64, AppError> {
    // archtest: platform-wide
    let done = sqlx::query("delete from studio_upload_links where expires_at <= $1")
        .bind(now)
        .execute(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "purge upload links"))?;
    Ok(done.rows_affected())
}

pub(crate) async fn live(
    tx: &mut PlatformTx<'_>,
    key: ApiKeyId,
    now: OffsetDateTime,
) -> Result<u64, AppError> {
    let n: i64 = sqlx::query_scalar(
        // archtest: platform-wide
        "select count(*) from studio_upload_links where api_key_id = $1 and expires_at > $2",
    )
    .bind(key.0)
    .bind(now)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "count upload links"))?;
    Ok(u64::try_from(n).unwrap_or(0))
}

//! `device_pairings`: device bridges waiting for their pairing code to be approved
//! (`usecases::devices::pairing`), reached through the platform bundle. Not a tenant table: a
//! pairing's workspace is not known until it is approved, and the approved row is deleted.

use jt_app::error::AppError;
use jt_app::ports::devices::DevicePairingRow;
use time::OffsetDateTime;
use uuid::Uuid;

use super::map_sqlx;
use crate::tx::PlatformTx;

#[derive(sqlx::FromRow)]
struct PairingRecord {
    id: Uuid,
    code_hash: String,
    key_hash: String,
    key_prefix: String,
    bridge_id: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
}

impl From<PairingRecord> for DevicePairingRow {
    fn from(r: PairingRecord) -> DevicePairingRow {
        DevicePairingRow {
            id: r.id,
            code_hash: r.code_hash,
            key_hash: r.key_hash,
            key_prefix: r.key_prefix,
            bridge_id: r.bridge_id,
            created_at: r.created_at,
            expires_at: r.expires_at,
        }
    }
}

const COLUMNS: &str = "id, code_hash, key_hash, key_prefix, bridge_id, created_at, expires_at";

pub(crate) async fn insert(tx: &mut PlatformTx<'_>, row: DevicePairingRow) -> Result<(), AppError> {
    sqlx::query(
        // archtest: platform-wide
        "insert into device_pairings \
         (id, code_hash, key_hash, key_prefix, bridge_id, created_at, expires_at) \
         values ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(row.id)
    .bind(&row.code_hash)
    .bind(&row.key_hash)
    .bind(&row.key_prefix)
    .bind(&row.bridge_id)
    .bind(row.created_at)
    .bind(row.expires_at)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "insert device pairing"))?;
    Ok(())
}

pub(crate) async fn by_key_hash(
    tx: &mut PlatformTx<'_>,
    key_hash: &str,
) -> Result<Option<DevicePairingRow>, AppError> {
    let record: Option<PairingRecord> = sqlx::query_as(&format!(
        // archtest: platform-wide
        "select {COLUMNS} from device_pairings where key_hash = $1"
    ))
    .bind(key_hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "find device pairing by key"))?;
    Ok(record.map(Into::into))
}

pub(crate) async fn lock_by_code_hash(
    tx: &mut PlatformTx<'_>,
    code_hash: &str,
) -> Result<Option<DevicePairingRow>, AppError> {
    let record: Option<PairingRecord> = sqlx::query_as(&format!(
        // archtest: platform-wide
        "select {COLUMNS} from device_pairings where code_hash = $1 for update"
    ))
    .bind(code_hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "lock device pairing by code"))?;
    Ok(record.map(Into::into))
}

pub(crate) async fn delete(tx: &mut PlatformTx<'_>, id: Uuid) -> Result<(), AppError> {
    // archtest: platform-wide
    sqlx::query("delete from device_pairings where id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "delete device pairing"))?;
    Ok(())
}

pub(crate) async fn purge(tx: &mut PlatformTx<'_>, now: OffsetDateTime) -> Result<(), AppError> {
    // archtest: platform-wide
    sqlx::query("delete from device_pairings where expires_at <= $1")
        .bind(now)
        .execute(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "purge device pairings"))?;
    Ok(())
}

pub(crate) async fn count_since(
    tx: &mut PlatformTx<'_>,
    since: OffsetDateTime,
) -> Result<u64, AppError> {
    let n: i64 = sqlx::query_scalar(
        // archtest: platform-wide
        "select count(*) from device_pairings where created_at >= $1",
    )
    .bind(since)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "count device pairings"))?;
    Ok(u64::try_from(n).unwrap_or(0))
}

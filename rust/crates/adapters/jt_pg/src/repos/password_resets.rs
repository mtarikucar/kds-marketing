//! `password_resets`: the password reset links mailed to users, reached through the user bundle.
//! Not a tenant table.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::{PasswordResetRepo, PasswordResetRow};
use jt_tenancy::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgUserRepos;

#[derive(sqlx::FromRow)]
struct PasswordResetRecord {
    id: Uuid,
    user_id: Uuid,
    token_hash: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    used_at: Option<OffsetDateTime>,
}

impl From<PasswordResetRecord> for PasswordResetRow {
    fn from(r: PasswordResetRecord) -> PasswordResetRow {
        PasswordResetRow {
            id: r.id,
            user_id: UserId(r.user_id),
            token_hash: r.token_hash,
            created_at: r.created_at,
            expires_at: r.expires_at,
            used_at: r.used_at,
        }
    }
}

#[async_trait]
impl PasswordResetRepo for PgUserRepos {
    async fn insert(&mut self, row: PasswordResetRow) -> Result<(), AppError> {
        let done = sqlx::query(
            "insert into password_resets \
             (id, user_id, token_hash, created_at, expires_at, used_at) \
             values ($1, $2, $3, $4, $5, $6) on conflict do nothing",
        )
        .bind(row.id)
        .bind(row.user_id.as_uuid())
        .bind(&row.token_hash)
        .bind(row.created_at)
        .bind(row.expires_at)
        .bind(row.used_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert password reset"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("password reset token is already taken"));
        }
        Ok(())
    }

    async fn find_by_token_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<PasswordResetRow>, AppError> {
        let record: Option<PasswordResetRecord> = sqlx::query_as(
            "select id, user_id, token_hash, created_at, expires_at, used_at \
             from password_resets where token_hash = $1",
        )
        .bind(token_hash)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find password reset"))?;
        Ok(record.map(PasswordResetRow::from))
    }

    async fn count_created_since(
        &mut self,
        user_id: Option<UserId>,
        since: OffsetDateTime,
    ) -> Result<u64, AppError> {
        let count: i64 = sqlx::query_scalar(
            "select count(*) from password_resets \
             where created_at >= $2 and ($1::uuid is null or user_id = $1)",
        )
        .bind(user_id.map(|u| u.as_uuid()))
        .bind(since)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count password resets"))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    async fn spend_all_for_user(
        &mut self,
        user_id: UserId,
        at: OffsetDateTime,
    ) -> Result<u64, AppError> {
        let done = sqlx::query(
            "update password_resets set used_at = $2 where user_id = $1 and used_at is null",
        )
        .bind(user_id.as_uuid())
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "spend password resets"))?;
        Ok(done.rows_affected())
    }
}

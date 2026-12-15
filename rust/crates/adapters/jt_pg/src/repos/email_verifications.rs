//! `email_verifications`: each user's latest email verification link and whether they opened
//! one, reached through the user bundle. Not a tenant table.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::{EmailVerificationRepo, EmailVerificationRow};
use jt_tenancy::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgUserRepos;

#[derive(sqlx::FromRow)]
struct EmailVerificationRecord {
    user_id: Uuid,
    token_hash: String,
    sent_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    verified_at: Option<OffsetDateTime>,
}

impl From<EmailVerificationRecord> for EmailVerificationRow {
    fn from(r: EmailVerificationRecord) -> EmailVerificationRow {
        EmailVerificationRow {
            user_id: UserId(r.user_id),
            token_hash: r.token_hash,
            sent_at: r.sent_at,
            expires_at: r.expires_at,
            verified_at: r.verified_at,
        }
    }
}

const COLUMNS: &str = "user_id, token_hash, sent_at, expires_at, verified_at";

#[async_trait]
impl EmailVerificationRepo for PgUserRepos {
    async fn put(&mut self, row: EmailVerificationRow) -> Result<(), AppError> {
        sqlx::query(
            "insert into email_verifications \
             (user_id, token_hash, sent_at, expires_at, verified_at) \
             values ($1, $2, $3, $4, $5) \
             on conflict (user_id) do update set \
             token_hash = excluded.token_hash, sent_at = excluded.sent_at, \
             expires_at = excluded.expires_at \
             where email_verifications.verified_at is null",
        )
        .bind(row.user_id.as_uuid())
        .bind(&row.token_hash)
        .bind(row.sent_at)
        .bind(row.expires_at)
        .bind(row.verified_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "put email verification"))?;
        Ok(())
    }

    async fn find_by_user(
        &mut self,
        user_id: UserId,
    ) -> Result<Option<EmailVerificationRow>, AppError> {
        let record: Option<EmailVerificationRecord> = sqlx::query_as(&format!(
            "select {COLUMNS} from email_verifications where user_id = $1"
        ))
        .bind(user_id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find email verification"))?;
        Ok(record.map(EmailVerificationRow::from))
    }

    async fn find_by_token_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<EmailVerificationRow>, AppError> {
        let record: Option<EmailVerificationRecord> = sqlx::query_as(&format!(
            "select {COLUMNS} from email_verifications where token_hash = $1"
        ))
        .bind(token_hash)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find email verification"))?;
        Ok(record.map(EmailVerificationRow::from))
    }

    async fn mark_verified(
        &mut self,
        user_id: UserId,
        at: OffsetDateTime,
    ) -> Result<u64, AppError> {
        let done = sqlx::query(
            "update email_verifications set verified_at = $2 \
             where user_id = $1 and verified_at is null",
        )
        .bind(user_id.as_uuid())
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "mark email verified"))?;
        Ok(done.rows_affected())
    }

    async fn count_sent_since(&mut self, since: OffsetDateTime) -> Result<u64, AppError> {
        let count: i64 =
            sqlx::query_scalar("select count(*) from email_verifications where sent_at >= $1")
                .bind(since)
                .fetch_one(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "count email verifications"))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }
}

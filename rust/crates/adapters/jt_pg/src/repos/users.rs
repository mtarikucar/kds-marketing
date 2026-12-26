//! `users`: user accounts, reached through the user bundle. Not a tenant table.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::setup::TwoStepRow;
use jt_app::ports::{UserRepo, UserRow};
use jt_tenancy::{Email, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_sqlx, stored_email};
use crate::uow::PgUserRepos;

#[derive(sqlx::FromRow)]
struct UserRecord {
    id: Uuid,
    email: String,
    password_hash: String,
    display_name: String,
    created_at: OffsetDateTime,
}

impl UserRecord {
    fn into_row(self) -> Result<UserRow, AppError> {
        Ok(UserRow {
            id: UserId(self.id),
            email: stored_email(&self.email, "users.email")?,
            password_hash: self.password_hash,
            display_name: self.display_name,
            created_at: self.created_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct TwoStepRecord {
    user_id: Uuid,
    secret: Vec<u8>,
    confirmed_at: Option<OffsetDateTime>,
    recovery: Vec<String>,
    last_step: i64,
    failed: i32,
    locked_until: Option<OffsetDateTime>,
}

#[async_trait]
impl UserRepo for PgUserRepos {
    async fn find_by_email(&mut self, email: &Email) -> Result<Option<UserRow>, AppError> {
        let record: Option<UserRecord> = sqlx::query_as(
            "select id, email, password_hash, display_name, created_at \
             from users where lower(email) = lower($1)",
        )
        .bind(email.as_str())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find user by email"))?;
        record.map(UserRecord::into_row).transpose()
    }

    async fn find_by_id(&mut self, id: UserId) -> Result<Option<UserRow>, AppError> {
        let record: Option<UserRecord> = sqlx::query_as(
            "select id, email, password_hash, display_name, created_at from users where id = $1",
        )
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find user"))?;
        record.map(UserRecord::into_row).transpose()
    }

    async fn insert(&mut self, row: UserRow) -> Result<(), AppError> {
        let done = sqlx::query(
            "insert into users (id, email, password_hash, display_name, created_at) \
             values ($1, $2, $3, $4, $5) on conflict do nothing",
        )
        .bind(row.id.as_uuid())
        .bind(row.email.as_str())
        .bind(&row.password_hash)
        .bind(&row.display_name)
        .bind(row.created_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert user"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("email is already registered"));
        }
        Ok(())
    }

    async fn set_password_hash(&mut self, id: UserId, password_hash: &str) -> Result<(), AppError> {
        let done = sqlx::query("update users set password_hash = $2 where id = $1")
            .bind(id.as_uuid())
            .bind(password_hash)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "set password hash"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("user not found"));
        }
        Ok(())
    }

    async fn two_step(&mut self, id: UserId) -> Result<Option<TwoStepRow>, AppError> {
        let record: Option<TwoStepRecord> = sqlx::query_as(
            "select user_id, secret, confirmed_at, recovery, last_step, failed, locked_until \
             from user_two_step where user_id = $1 for update",
        )
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find two-step sign-in"))?;
        Ok(record.map(|r| TwoStepRow {
            user_id: UserId(r.user_id),
            secret: r.secret,
            confirmed_at: r.confirmed_at,
            recovery: r.recovery,
            last_step: r.last_step,
            failed: r.failed.unsigned_abs(),
            locked_until: r.locked_until,
        }))
    }

    async fn save_two_step(&mut self, row: &TwoStepRow) -> Result<(), AppError> {
        sqlx::query(
            "insert into user_two_step \
             (user_id, secret, confirmed_at, recovery, last_step, failed, locked_until) \
             values ($1, $2, $3, $4, $5, $6, $7) \
             on conflict (user_id) do update set secret = excluded.secret, \
             confirmed_at = excluded.confirmed_at, recovery = excluded.recovery, \
             last_step = excluded.last_step, failed = excluded.failed, \
             locked_until = excluded.locked_until",
        )
        .bind(row.user_id.as_uuid())
        .bind(&row.secret)
        .bind(row.confirmed_at)
        .bind(&row.recovery)
        .bind(row.last_step)
        .bind(i32::try_from(row.failed).unwrap_or(i32::MAX))
        .bind(row.locked_until)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save two-step sign-in"))?;
        Ok(())
    }

    async fn delete_two_step(&mut self, id: UserId) -> Result<(), AppError> {
        sqlx::query("delete from user_two_step where user_id = $1")
            .bind(id.as_uuid())
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "delete two-step sign-in"))?;
        Ok(())
    }
}

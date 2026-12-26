//! The past-results module (`ports::results`, migrations `0080_results` and
//! `0090_results_reviews`).
use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::results::{GoalRow, NoticeRow, ResultsRepo, ReviewRow, SiteDay};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgTenantRepos;

fn encode(row: &impl Serialize) -> Result<Value, AppError> {
    serde_json::to_value(row).map_err(|_| AppError::internal("a results row cannot be written"))
}
fn decode<T: DeserializeOwned>(data: Value) -> Result<T, AppError> {
    serde_json::from_value(data).map_err(|_| AppError::internal("a results row cannot be read"))
}

#[async_trait]
impl ResultsRepo for PgTenantRepos {
    async fn goal(&mut self) -> Result<Option<GoalRow>, AppError> {
        let row: Option<(String, i32, i32, OffsetDateTime)> = sqlx::query_as(
            "select goal,min_sample,window_days,updated_at from results_settings where workspace_id=$1",
        )
        .bind(self.workspace_id().as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read results goal"))?;
        Ok(
            row.map(|(goal, min_sample, window_days, updated_at)| GoalRow {
                goal,
                min_sample: min_sample.max(0) as u32,
                window_days: window_days.max(0) as u32,
                updated_at,
            }),
        )
    }
    async fn save_goal(&mut self, row: &GoalRow) -> Result<(), AppError> {
        sqlx::query("insert into results_settings (workspace_id,goal,min_sample,window_days,updated_at) values ($1,$2,$3,$4,$5) on conflict (workspace_id) do update set goal=excluded.goal,min_sample=excluded.min_sample,window_days=excluded.window_days,updated_at=excluded.updated_at")
            .bind(self.workspace_id().as_uuid())
            .bind(&row.goal)
            .bind(i32::try_from(row.min_sample).unwrap_or(i32::MAX))
            .bind(i32::try_from(row.window_days).unwrap_or(i32::MAX))
            .bind(row.updated_at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "save results goal"))?;
        Ok(())
    }

    async fn insert_review(&mut self, row: &ReviewRow) -> Result<bool, AppError> {
        let done = sqlx::query(
            "insert into results_reviews(workspace_id,id,kind,until_day,written_at,data) \
             values($1,$2,$3,$4,$5,$6) on conflict (workspace_id,kind,until_day) do nothing",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.id)
        .bind(&row.kind)
        .bind(row.to)
        .bind(row.written_at)
        .bind(encode(row)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert review"))?;
        Ok(done.rows_affected() == 1)
    }
    async fn reviews(&mut self, limit: u32) -> Result<Vec<ReviewRow>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from results_reviews where workspace_id=$1 \
             order by until_day desc, written_at desc, id limit $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list reviews"))?;
        rows.into_iter().map(decode).collect()
    }
    async fn review(&mut self, id: Uuid) -> Result<Option<ReviewRow>, AppError> {
        let row: Option<Value> =
            sqlx::query_scalar("select data from results_reviews where workspace_id=$1 and id=$2")
                .bind(self.workspace_id().as_uuid())
                .bind(id)
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read review"))?;
        row.map(decode).transpose()
    }
    async fn reviewed_until(&mut self) -> Result<Vec<(String, Date)>, AppError> {
        sqlx::query_as(
            "select kind,max(until_day) from results_reviews where workspace_id=$1 \
             group by kind order by kind",
        )
        .bind(self.workspace_id().as_uuid())
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read reviewed days"))
    }
    async fn save_review(&mut self, row: &ReviewRow) -> Result<(), AppError> {
        let done =
            sqlx::query("update results_reviews set data=$3 where workspace_id=$1 and id=$2")
                .bind(self.workspace_id().as_uuid())
                .bind(row.id)
                .bind(encode(row)?)
                .execute(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "save review"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("review"));
        }
        Ok(())
    }
    async fn save_notice(&mut self, row: &NoticeRow) -> Result<(), AppError> {
        sqlx::query(
            "insert into results_notices(workspace_id,key,at,cleared_at,data) \
             values($1,$2,$3,$4,$5) on conflict (workspace_id,key) do update \
             set at=excluded.at,cleared_at=excluded.cleared_at,data=excluded.data",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(&row.key)
        .bind(row.at)
        .bind(row.cleared_at)
        .bind(encode(row)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save notice"))?;
        Ok(())
    }
    async fn notices(&mut self, since: OffsetDateTime) -> Result<Vec<NoticeRow>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from results_notices where workspace_id=$1 \
             and (at>=$2 or cleared_at is null) order by at desc, key",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list notices"))?;
        rows.into_iter().map(decode).collect()
    }
    async fn work_seen(
        &mut self,
        keys: &[String],
        now: OffsetDateTime,
    ) -> Result<Vec<(String, OffsetDateTime)>, AppError> {
        let ws = self.workspace_id().as_uuid();
        sqlx::query("delete from results_work_seen where workspace_id=$1 and key <> all($2)")
            .bind(ws)
            .bind(keys)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "forget finished work"))?;
        sqlx::query(
            "insert into results_work_seen(workspace_id,key,first_at) \
             select $1,k,$3 from unnest($2::text[]) k on conflict do nothing",
        )
        .bind(ws)
        .bind(keys)
        .bind(now)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "see new work"))?;
        sqlx::query_as(
            "select key,first_at from results_work_seen where workspace_id=$1 order by first_at,key",
        )
        .bind(ws)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read work ages"))
    }

    async fn count_site(
        &mut self,
        day: Date,
        source: &str,
        cart: bool,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        sqlx::query(
            "insert into site_days(workspace_id,day,source,visits,carts,last_at) \
             values($1,$2,$3,$4,$5,$6) on conflict (workspace_id,day,source) do update set \
             visits=site_days.visits+excluded.visits,carts=site_days.carts+excluded.carts,\
             last_at=greatest(site_days.last_at,excluded.last_at)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(day)
        .bind(source)
        .bind(i64::from(!cart))
        .bind(i64::from(cart))
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count a site visit"))?;
        Ok(())
    }
    async fn site_days(&mut self, from: Date, to: Date) -> Result<Vec<SiteDay>, AppError> {
        let rows: Vec<(Date, String, i64, i64, OffsetDateTime)> = sqlx::query_as(
            "select day,source,visits,carts,last_at from site_days \
             where workspace_id=$1 and day between $2 and $3 order by day,source",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(from)
        .bind(to)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read the site's days"))?;
        Ok(rows
            .into_iter()
            .map(|(day, source, visits, carts, last_at)| SiteDay {
                day,
                source,
                visits,
                carts,
                last_at,
            })
            .collect())
    }
}

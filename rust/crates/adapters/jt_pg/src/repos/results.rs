//! The past-results module (`ports::results`, migration `0079_results`).
use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::results::{GoalRow, ResultsRepo};
use time::OffsetDateTime;

use super::map_sqlx;
use crate::uow::PgTenantRepos;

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
}

//! Where customers came from (`journey_touches`, `ports::inbox::TouchRepo`).
use super::{map_sqlx, reference, same_workspace};
use crate::uow::PgTenantRepos;
use async_trait::async_trait;
use jt_app::{
    error::AppError,
    ports::inbox::{TouchRepo, TouchRow},
};
use jt_inbox::JourneyId;
use uuid::Uuid;

#[async_trait]
impl TouchRepo for PgTenantRepos {
    async fn insert_if_new(&mut self, row: &TouchRow) -> Result<bool, AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        reference(self.tx.conn(), ws, "journeys", row.journey_id.as_uuid()).await?;
        Ok(sqlx::query("insert into journey_touches select * from jsonb_populate_record(null::journey_touches,$1) where workspace_id=$2 on conflict (workspace_id,event_key) do nothing")
            .bind(value!(row))
            .bind(ws.as_uuid())
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "insert touch"))?
            .rows_affected()
            == 1)
    }
    async fn for_journeys(&mut self, journeys: &[JourneyId]) -> Result<Vec<TouchRow>, AppError> {
        if journeys.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<Uuid> = journeys.iter().map(|j| j.as_uuid()).collect();
        many!(
            sqlx::query_scalar("select to_jsonb(t) from journey_touches t where workspace_id=$1 and journey_id=any($2) order by at,id")
                .bind(self.workspace_id().as_uuid())
                .bind(&ids),
            self,
            TouchRow
        )
    }
}

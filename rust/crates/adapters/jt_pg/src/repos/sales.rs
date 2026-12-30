//! The sales module (`ports::sales`, migration `0078_sales`): typed rows to and from JSON records.
use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::sales::{ApprovalRow, MAX_ORDER_PAGE, OrderRow, SalesRepo, StageRow};
use jt_inbox::JourneyId;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_sqlx, same_workspace};
use crate::uow::PgTenantRepos;

fn decode<T: DeserializeOwned>(v: Value) -> Result<T, AppError> {
    serde_json::from_value(v).map_err(|_| AppError::internal("invalid stored sales row"))
}
fn encode<T: Serialize>(v: &T) -> Result<Value, AppError> {
    serde_json::to_value(v).map_err(|_| AppError::internal("cannot encode sales row"))
}

impl PgTenantRepos {
    async fn sales_order(&mut self, id: Uuid, lock: bool) -> Result<Option<OrderRow>, AppError> {
        let sql = if lock {
            "select to_jsonb(o) from sales_orders o where workspace_id=$1 and id=$2 for update"
        } else {
            "select to_jsonb(o) from sales_orders o where workspace_id=$1 and id=$2"
        };
        let row: Option<Value> = sqlx::query_scalar(sql)
            .bind(self.workspace_id().as_uuid())
            .bind(id)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read order"))?;
        row.map(decode).transpose()
    }
}

#[async_trait]
impl SalesRepo for PgTenantRepos {
    async fn stages(&mut self) -> Result<Option<Vec<StageRow>>, AppError> {
        let row: Option<Value> =
            sqlx::query_scalar("select stages from sales_settings where workspace_id=$1")
                .bind(self.workspace_id().as_uuid())
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read sales stages"))?;
        row.map(decode).transpose()
    }
    async fn save_stages(
        &mut self,
        stages: &[StageRow],
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        sqlx::query("insert into sales_settings (workspace_id,stages,updated_at) values ($1,$2,$3) on conflict (workspace_id) do update set stages=excluded.stages,updated_at=excluded.updated_at")
            .bind(self.workspace_id().as_uuid())
            .bind(encode(&stages)?)
            .bind(at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "save sales stages"))?;
        Ok(())
    }
    async fn asks_customers(&mut self) -> Result<bool, AppError> {
        Ok(
            sqlx::query_scalar("select ask_customers from sales_settings where workspace_id=$1")
                .bind(self.workspace_id().as_uuid())
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read sales settings"))?
                .unwrap_or(false),
        )
    }
    async fn set_asks_customers(&mut self, on: bool, at: OffsetDateTime) -> Result<(), AppError> {
        let done = sqlx::query(
            "update sales_settings set ask_customers=$2,updated_at=$3 where workspace_id=$1",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(on)
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save sales settings"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no stages after the sale yet"));
        }
        Ok(())
    }
    async fn insert_order(&mut self, row: &OrderRow) -> Result<bool, AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        Ok(sqlx::query("insert into sales_orders select * from jsonb_populate_record(null::sales_orders,$1) where workspace_id=$2 on conflict (workspace_id,request_key) do nothing")
            .bind(encode(row)?)
            .bind(ws.as_uuid())
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "insert order"))?
            .rows_affected()
            == 1)
    }
    async fn order(&mut self, id: Uuid) -> Result<Option<OrderRow>, AppError> {
        self.sales_order(id, false).await
    }
    async fn lock_order(&mut self, id: Uuid) -> Result<Option<OrderRow>, AppError> {
        self.sales_order(id, true).await
    }
    async fn order_by_request(&mut self, key: &str) -> Result<Option<OrderRow>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select to_jsonb(o) from sales_orders o where workspace_id=$1 and request_key=$2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(key)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read order"))?;
        row.map(decode).transpose()
    }
    async fn save_order(&mut self, row: &OrderRow) -> Result<(), AppError> {
        let done = sqlx::query("update sales_orders set product=$3,amount_minor=$4,currency=$5,paid_minor=$6,stage=$7,history=$8,updated_at=$9,closed_at=$10,cancelled=$11,heard_from=$12,thanks=$13 where workspace_id=$1 and id=$2")
            .bind(self.workspace_id().as_uuid())
            .bind(row.id)
            .bind(&row.product)
            .bind(row.amount_minor)
            .bind(&row.currency)
            .bind(row.paid_minor)
            .bind(&row.stage)
            .bind(encode(&row.history)?)
            .bind(row.updated_at)
            .bind(row.closed_at)
            .bind(row.cancelled)
            .bind(&row.heard_from)
            .bind(row.thanks.as_ref().map(encode).transpose()?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "save order"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such order"));
        }
        Ok(())
    }
    async fn orders_after(
        &mut self,
        open: bool,
        limit: u32,
        after: Option<(OffsetDateTime, Uuid)>,
    ) -> Result<Vec<OrderRow>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(o) from sales_orders o where workspace_id=$1 and ($2 = false or closed_at is null) and ($4::timestamptz is null or updated_at < $4 or (updated_at = $4 and id > $5)) order by updated_at desc, id limit $3")
            .bind(self.workspace_id().as_uuid())
            .bind(open)
            .bind(i64::from(limit))
            .bind(after.map(|(at, _)| at))
            .bind(after.map(|(_, id)| id))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list orders"))?;
        rows.into_iter().map(decode).collect()
    }
    async fn quietest_orders(&mut self, limit: u32) -> Result<Vec<OrderRow>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(o) from sales_orders o where workspace_id=$1 and closed_at is null order by updated_at, id limit $2")
            .bind(self.workspace_id().as_uuid())
            .bind(i64::from(limit.min(MAX_ORDER_PAGE)))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list the quietest orders"))?;
        rows.into_iter().map(decode).collect()
    }
    async fn orders_for_journey(&mut self, journey: JourneyId) -> Result<Vec<OrderRow>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(o) from sales_orders o where workspace_id=$1 and journey_id=$2 order by created_at, id")
            .bind(self.workspace_id().as_uuid())
            .bind(journey.as_uuid())
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list orders"))?;
        rows.into_iter().map(decode).collect()
    }
    async fn insert_approval(&mut self, row: &ApprovalRow) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        let done = sqlx::query("insert into approvals select * from jsonb_populate_record(null::approvals,$1) where workspace_id=$2 on conflict do nothing")
            .bind(encode(row)?)
            .bind(ws.as_uuid())
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "insert approval"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("approval: the value is already taken"));
        }
        Ok(())
    }
    async fn approval(&mut self, id: Uuid) -> Result<Option<ApprovalRow>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select to_jsonb(a) from approvals a where workspace_id=$1 and id=$2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read approval"))?;
        row.map(decode).transpose()
    }
    async fn save_approval(&mut self, row: &ApprovalRow) -> Result<(), AppError> {
        let answer = row
            .answer
            .map(|a| encode(&a))
            .transpose()?
            .and_then(|v| v.as_str().map(str::to_owned));
        let approver = row.approver.as_ref().map(encode).transpose()?;
        let done = sqlx::query("update approvals set answer=$3,approver=$4,note=$5,answered_at=$6 where workspace_id=$1 and id=$2")
            .bind(self.workspace_id().as_uuid())
            .bind(row.id)
            .bind(answer)
            .bind(approver)
            .bind(&row.note)
            .bind(row.answered_at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "save approval"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such approval"));
        }
        Ok(())
    }
    async fn approvals_for(
        &mut self,
        subject_kind: &str,
        subject_id: &str,
    ) -> Result<Vec<ApprovalRow>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(a) from approvals a where workspace_id=$1 and subject_kind=$2 and subject_id=$3 order by asked_at, id")
            .bind(self.workspace_id().as_uuid())
            .bind(subject_kind)
            .bind(subject_id)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list approvals"))?;
        rows.into_iter().map(decode).collect()
    }
    async fn approvals_of(
        &mut self,
        subject_kind: &str,
        subject_ids: &[String],
    ) -> Result<Vec<ApprovalRow>, AppError> {
        if subject_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(a) from approvals a where workspace_id=$1 and subject_kind=$2 and subject_id = any($3) order by asked_at, id")
            .bind(self.workspace_id().as_uuid())
            .bind(subject_kind)
            .bind(subject_ids)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list the approvals of several subjects"))?;
        rows.into_iter().map(decode).collect()
    }
}

//! `service_calls` (migration `0101_service_calls`): the calls of the workspace's services. The
//! table's checks hold the rules of `jt_app::ports::services`; a write that breaks one is
//! `INTERNAL`, a taken id or request key `CONFLICT`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::services::{
    AskedCount, CallQuery, CallState, MAX_CALL_PAGE, ServiceCallRow, ServiceRepo, call_row_valid,
};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_sqlx, stored};
use crate::uow::PgTenantRepos;

const COLUMNS: &str = "id, service, asker, provider, worker, request, request_key, state, \
                       progress, note, response, asked_by, asked_at, updated_at, expires_at";
const OPEN: &str = "state in ('asked', 'accepted', 'cancelling')";

fn invalid() -> AppError {
    AppError::internal("invalid service call")
}

#[derive(sqlx::FromRow)]
struct CallRecord {
    id: Uuid,
    service: String,
    asker: String,
    provider: Option<String>,
    worker: Option<String>,
    request: Value,
    request_key: String,
    state: String,
    progress: i16,
    note: String,
    response: Option<Value>,
    asked_by: Value,
    asked_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    expires_at: OffsetDateTime,
}

impl CallRecord {
    fn into_row(self) -> Result<ServiceCallRow, AppError> {
        Ok(ServiceCallRow {
            id: self.id,
            service: self.service,
            asker: self.asker,
            provider: self.provider,
            worker: self.worker,
            request: self.request,
            request_key: self.request_key,
            state: stored(CallState::parse(&self.state), "service_calls.state")?,
            progress: stored(u8::try_from(self.progress).ok(), "service_calls.progress")?,
            note: self.note,
            response: self.response,
            asked_by: stored(
                serde_json::from_value(self.asked_by).ok(),
                "service_calls.asked_by",
            )?,
            asked_at: self.asked_at,
            updated_at: self.updated_at,
            expires_at: self.expires_at,
        })
    }
}

impl PgTenantRepos {
    async fn one_call(&mut self, id: Uuid, held: &str) -> Result<Option<ServiceCallRow>, AppError> {
        let sql = format!(
            "select {COLUMNS} from service_calls where workspace_id = $1 and id = $2 {held}"
        );
        let row: Option<CallRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(id)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read service call"))?;
        row.map(CallRecord::into_row).transpose()
    }
}

#[async_trait]
impl ServiceRepo for PgTenantRepos {
    async fn insert_call(&mut self, row: &ServiceCallRow) -> Result<(), AppError> {
        if !call_row_valid(row) {
            return Err(invalid());
        }
        let asked_by = serde_json::to_value(&row.asked_by).map_err(|_| invalid())?;
        sqlx::query(
            "insert into service_calls (workspace_id, id, service, asker, provider, worker, \
             request, request_key, state, progress, note, response, asked_by, asked_at, \
             updated_at, expires_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.id)
        .bind(&row.service)
        .bind(&row.asker)
        .bind(&row.provider)
        .bind(&row.worker)
        .bind(&row.request)
        .bind(&row.request_key)
        .bind(row.state.key())
        .bind(i16::from(row.progress))
        .bind(&row.note)
        .bind(&row.response)
        .bind(asked_by)
        .bind(row.asked_at)
        .bind(row.updated_at)
        .bind(row.expires_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "ask service"))?;
        Ok(())
    }

    async fn find_call(&mut self, id: Uuid) -> Result<Option<ServiceCallRow>, AppError> {
        self.one_call(id, "").await
    }

    async fn lock_call(&mut self, id: Uuid) -> Result<Option<ServiceCallRow>, AppError> {
        self.one_call(id, "for update").await
    }

    async fn find_asked(
        &mut self,
        asker: &str,
        request_key: &str,
    ) -> Result<Option<ServiceCallRow>, AppError> {
        let sql = format!(
            "select {COLUMNS} from service_calls where workspace_id = $1 and asker = $2 \
             and request_key = $3"
        );
        let row: Option<CallRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(asker)
            .bind(request_key)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read service call"))?;
        row.map(CallRecord::into_row).transpose()
    }

    async fn save_call(&mut self, row: &ServiceCallRow) -> Result<(), AppError> {
        if !call_row_valid(row) {
            return Err(invalid());
        }
        let done = sqlx::query(
            "update service_calls set provider = $3, worker = $4, state = $5, progress = $6, \
             note = $7, response = $8, updated_at = $9, expires_at = $10 \
             where workspace_id = $1 and id = $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.id)
        .bind(&row.provider)
        .bind(&row.worker)
        .bind(row.state.key())
        .bind(i16::from(row.progress))
        .bind(&row.note)
        .bind(&row.response)
        .bind(row.updated_at)
        .bind(row.expires_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save service call"))?;
        if done.rows_affected() == 1 {
            Ok(())
        } else {
            Err(AppError::internal("no such service call"))
        }
    }

    async fn list_calls(&mut self, query: &CallQuery) -> Result<Vec<ServiceCallRow>, AppError> {
        let sql = format!(
            "select {COLUMNS} from service_calls where workspace_id = $1 \
             and ($2::text is null or service = $2) and ($3::text[] is null or asker = any($3)) \
             and ($4::text is null or provider = $4) and ($5::text is null or worker = $5) \
             and ($6::timestamptz is null or ({OPEN} and expires_at > $6)) order by asked_at desc, id limit $7"
        );
        let rows: Vec<CallRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(&query.service)
            .bind(&query.askers)
            .bind(&query.provider)
            .bind(&query.worker)
            .bind(query.open_at)
            .bind(i64::from(query.limit.clamp(1, MAX_CALL_PAGE)))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list service calls"))?;
        rows.into_iter().map(CallRecord::into_row).collect()
    }

    async fn hand_over(&mut self, service: &str, provider: Option<&str>) -> Result<(), AppError> {
        sqlx::query(
            "update service_calls set provider = $3 \
             where workspace_id = $1 and service = $2 and state = 'asked'",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(service)
        .bind(provider)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "hand over service calls"))?;
        Ok(())
    }

    async fn asked_counts(&mut self, since: OffsetDateTime) -> Result<Vec<AskedCount>, AppError> {
        let rows: Vec<(String, String, i64)> = sqlx::query_as(
            "select service, asker, count(*) from service_calls where workspace_id = $1 \
             and asked_at >= $2 group by service, asker order by service, asker",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count service calls"))?;
        Ok(rows
            .into_iter()
            .map(|(service, asker, n)| AskedCount {
                service,
                asker,
                count: u64::try_from(n).unwrap_or(0),
            })
            .collect())
    }
}

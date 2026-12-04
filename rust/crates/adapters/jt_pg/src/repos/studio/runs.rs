//! `studio_runs` (migrations `0058_content_studio`, `0059_content_studio_redaction`): one row per
//! piece of work at a node of a
//! production. The table's checks, keys and trigger (`studio_runs_finished_fixed`) hold the
//! rules of `jt_app::ports::studio_runs`; a write that breaks one, or names an area the workspace
//! does not hold, is `INTERNAL`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::studio_runs::{
    CostBasis, MAX_RUN_PAGE, RunActor, RunCost, RunRow, RunStatus, RunTotal, StudioRunRepo,
    run_row_valid,
};
use jt_studio::edit::{Aspect, JobKind, NodeKey};
use jt_studio::{FileId, StudioModelId, StudioRunId};
use jt_tenancy::{AgentConnectionId, ApiKeyId, UserId};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{PgTenantRepos, decode, encode, map_sqlx, revision};
use crate::repos::stored;

const COLUMNS: &str = "id, project_id, node, aspect, step, actor, agent_connection_id, \
                       api_key_id, user_id, tool, model_id, model_key, job_kind, status, \
                       cost_minor, currency, cost_basis, deviation, inputs, outputs, prompt, \
                       params, summary, error_code, request_key, started_at, finished_at, \
                       revision, redacted_at";

#[derive(sqlx::FromRow)]
struct Record {
    id: Uuid,
    project_id: Uuid,
    node: String,
    aspect: Option<String>,
    step: Option<i16>,
    actor: String,
    agent_connection_id: Option<Uuid>,
    api_key_id: Option<Uuid>,
    user_id: Option<Uuid>,
    tool: String,
    model_id: Option<Uuid>,
    model_key: Option<String>,
    job_kind: Option<String>,
    status: String,
    cost_minor: Option<i64>,
    currency: Option<String>,
    cost_basis: Option<String>,
    deviation: bool,
    inputs: Value,
    outputs: Value,
    prompt: Option<String>,
    params: Option<Value>,
    summary: Option<String>,
    error_code: Option<String>,
    request_key: String,
    started_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    revision: i64,
    redacted_at: Option<OffsetDateTime>,
}

impl Record {
    fn into_row(self) -> Result<RunRow, AppError> {
        let cost = match (self.cost_minor, self.currency, self.cost_basis) {
            (Some(amount), Some(currency), Some(basis)) => Some(RunCost {
                amount_minor: stored(u64::try_from(amount).ok(), "studio_runs.cost_minor")?,
                currency,
                basis: stored(CostBasis::parse(&basis), "studio_runs.cost_basis")?,
            }),
            _ => None,
        };
        Ok(RunRow {
            id: StudioRunId(self.id),
            project_id: self.project_id,
            node: stored(NodeKey::parse(&self.node), "studio_runs.node")?,
            aspect: self
                .aspect
                .map(|a| stored(Aspect::parse(&a), "studio_runs.aspect"))
                .transpose()?,
            step: self
                .step
                .map(|s| stored(u8::try_from(s).ok(), "studio_runs.step"))
                .transpose()?,
            actor: stored(RunActor::parse(&self.actor), "studio_runs.actor")?,
            agent_connection_id: self.agent_connection_id.map(AgentConnectionId),
            api_key_id: self.api_key_id.map(ApiKeyId),
            user_id: self.user_id.map(UserId),
            tool: self.tool,
            model_id: self.model_id.map(StudioModelId),
            model_key: self.model_key,
            job_kind: self
                .job_kind
                .map(|k| stored(JobKind::parse(&k), "studio_runs.job_kind"))
                .transpose()?,
            status: stored(RunStatus::parse(&self.status), "studio_runs.status")?,
            cost,
            deviation: self.deviation,
            inputs: decode(self.inputs)?,
            outputs: decode(self.outputs)?,
            prompt: self.prompt,
            params: self.params,
            summary: self.summary,
            error_code: self.error_code,
            request_key: self.request_key,
            started_at: self.started_at,
            finished_at: self.finished_at,
            revision: stored(u64::try_from(self.revision).ok(), "studio_runs.revision")?,
            redacted_at: self.redacted_at,
        })
    }
}

/// `CONFLICT` for a taken id or request key, `INTERNAL` for a write a check, a foreign key or
/// the trigger refused; any other failure as `map_sqlx` maps it.
fn refused(e: sqlx::Error, what: &str) -> AppError {
    let code = e
        .as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.into_owned());
    match code.as_deref() {
        Some("23505") => AppError::conflict("studio run id or request key is already taken"),
        Some("23503") => AppError::internal("studio_runs references a row that does not exist"),
        Some("23514") => AppError::internal("invalid studio run row"),
        // The trigger's `raise exception`.
        Some("P0001") => AppError::conflict("a finished studio run never changes"),
        _ => map_sqlx(e, what),
    }
}

fn invalid() -> AppError {
    AppError::internal("invalid studio run row")
}

/// `cost_minor`, `currency` and `cost_basis`.
type CostColumns<'a> = (Option<i64>, Option<&'a str>, Option<&'a str>);

/// The cost's three columns.
fn cost_columns(row: &RunRow) -> Result<CostColumns<'_>, AppError> {
    Ok(match &row.cost {
        Some(c) => (
            Some(i64::try_from(c.amount_minor).map_err(|_| invalid())?),
            Some(c.currency.as_str()),
            Some(c.basis.key()),
        ),
        None => (None, None, None),
    })
}

#[async_trait]
impl StudioRunRepo for PgTenantRepos {
    async fn insert_run(&mut self, row: &RunRow) -> Result<(), AppError> {
        if !run_row_valid(row) {
            return Err(invalid());
        }
        let (cost_minor, currency, cost_basis) = cost_columns(row)?;
        sqlx::query(
            "insert into studio_runs (workspace_id, id, project_id, node, aspect, step, actor, \
             agent_connection_id, api_key_id, user_id, tool, model_id, model_key, job_kind, \
             status, cost_minor, currency, cost_basis, deviation, inputs, outputs, prompt, \
             params, summary, error_code, request_key, started_at, finished_at, revision) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, \
             $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29)",
        )
        .bind(self.workspace_id().0)
        .bind(row.id.0)
        .bind(row.project_id)
        .bind(row.node.key())
        .bind(row.aspect.map(Aspect::key))
        .bind(row.step.map(i16::from))
        .bind(row.actor.key())
        .bind(row.agent_connection_id.map(|c| c.0))
        .bind(row.api_key_id.map(|k| k.0))
        .bind(row.user_id.map(|u| u.0))
        .bind(&row.tool)
        .bind(row.model_id.map(|m| m.0))
        .bind(row.model_key.as_deref())
        .bind(row.job_kind.map(JobKind::key))
        .bind(row.status.key())
        .bind(cost_minor)
        .bind(currency)
        .bind(cost_basis)
        .bind(row.deviation)
        .bind(encode(&row.inputs)?)
        .bind(encode(&row.outputs)?)
        .bind(row.prompt.as_deref())
        .bind(row.params.clone())
        .bind(row.summary.as_deref())
        .bind(row.error_code.as_deref())
        .bind(&row.request_key)
        .bind(row.started_at)
        .bind(row.finished_at)
        .bind(revision(row.revision)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "insert studio run"))?;
        Ok(())
    }

    async fn run(&mut self, id: StudioRunId) -> Result<Option<RunRow>, AppError> {
        let row: Option<Record> = sqlx::query_as(&format!(
            "select {COLUMNS} from studio_runs where workspace_id = $1 and id = $2"
        ))
        .bind(self.workspace_id().0)
        .bind(id.0)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read studio run"))?;
        row.map(Record::into_row).transpose()
    }

    async fn run_by_request_key(&mut self, request_key: &str) -> Result<Option<RunRow>, AppError> {
        let row: Option<Record> = sqlx::query_as(&format!(
            "select {COLUMNS} from studio_runs where workspace_id = $1 and request_key = $2"
        ))
        .bind(self.workspace_id().0)
        .bind(request_key)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read studio run"))?;
        row.map(Record::into_row).transpose()
    }

    async fn finish_run(&mut self, row: &RunRow, expected_revision: u64) -> Result<(), AppError> {
        if !run_row_valid(row) || !row.status.finished() {
            return Err(invalid());
        }
        let Some(old) = self.run(row.id).await? else {
            return Err(AppError::not_found("no such studio run"));
        };
        if old.status.finished()
            || old.revision != expected_revision
            || row.revision != expected_revision.saturating_add(1)
        {
            return Err(AppError::conflict("studio run changed"));
        }
        let (cost_minor, currency, cost_basis) = cost_columns(row)?;
        // A run redacted while it ran stays redacted: its finish writes no prompt, settings or
        // summary (0059's check refuses them on a redacted row).
        let redacted = old.redacted_at.is_some();
        let (prompt, params, summary) = if redacted {
            (None, None, None)
        } else {
            (
                row.prompt.as_deref(),
                row.params.clone(),
                row.summary.as_deref(),
            )
        };
        // What a finish leaves as it was: the area, node, aspect, step, actor, request key and
        // start.
        let written = sqlx::query(
            "update studio_runs set tool = $3, model_id = $4, model_key = $5, job_kind = $6, \
             status = $7, cost_minor = $8, currency = $9, cost_basis = $10, deviation = $11, \
             inputs = $12, outputs = $13, prompt = $14, params = $15, summary = $16, \
             error_code = $17, finished_at = $18, revision = $19 \
             where workspace_id = $1 and id = $2 and status = 'running' and revision = $20",
        )
        .bind(self.workspace_id().0)
        .bind(row.id.0)
        .bind(&row.tool)
        .bind(row.model_id.map(|m| m.0))
        .bind(row.model_key.as_deref())
        .bind(row.job_kind.map(JobKind::key))
        .bind(row.status.key())
        .bind(cost_minor)
        .bind(currency)
        .bind(cost_basis)
        .bind(row.deviation)
        .bind(encode(&row.inputs)?)
        .bind(encode(&row.outputs)?)
        .bind(prompt)
        .bind(params)
        .bind(summary)
        .bind(row.error_code.as_deref())
        .bind(row.finished_at)
        .bind(revision(row.revision)?)
        .bind(revision(expected_revision)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "finish studio run"))?;
        if written.rows_affected() != 1 {
            return Err(AppError::conflict("studio run changed"));
        }
        Ok(())
    }

    async fn runs_of_area(
        &mut self,
        project_id: Uuid,
        limit: u32,
    ) -> Result<Vec<RunRow>, AppError> {
        let rows: Vec<Record> = sqlx::query_as(&format!(
            "select {COLUMNS} from studio_runs where workspace_id = $1 and project_id = $2 \
             order by started_at desc, id desc limit $3"
        ))
        .bind(self.workspace_id().0)
        .bind(project_id)
        .bind(i64::from(limit.min(MAX_RUN_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list studio runs"))?;
        rows.into_iter().map(Record::into_row).collect()
    }

    async fn run_totals(&mut self, project_id: Uuid) -> Result<Vec<RunTotal>, AppError> {
        // Each cost is at most `MAX_COST_MINOR`, so the sum fits; it is capped all the same, so
        // no read of a production ever fails on it.
        let rows: Vec<(String, String, i64, bool)> = sqlx::query_as(
            "select node, currency, least(sum(cost_minor), 9223372036854775807)::bigint, \
             bool_or(cost_basis = 'estimated') \
             from studio_runs \
             where workspace_id = $1 and project_id = $2 and cost_minor is not null \
             group by node, currency order by node, currency",
        )
        .bind(self.workspace_id().0)
        .bind(project_id)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "sum studio run costs"))?;
        rows.into_iter()
            .map(|(node, currency, amount, estimated)| {
                Ok(RunTotal {
                    node: stored(NodeKey::parse(&node), "studio_runs.node")?,
                    currency,
                    amount_minor: stored(u64::try_from(amount).ok(), "studio_runs.cost_minor")?,
                    estimated,
                })
            })
            .collect()
    }

    async fn redact_runs(&mut self, project_id: Uuid, at: OffsetDateTime) -> Result<u64, AppError> {
        let written = sqlx::query(
            "update studio_runs set prompt = null, params = null, summary = null, \
             redacted_at = $3 \
             where workspace_id = $1 and project_id = $2 and redacted_at is null",
        )
        .bind(self.workspace_id().0)
        .bind(project_id)
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "redact studio runs"))?;
        Ok(written.rows_affected())
    }

    async fn referenced_files(&mut self, ids: &[FileId]) -> Result<Vec<FileId>, AppError> {
        let ids: Vec<Uuid> = ids.iter().map(|f| f.0).collect();
        let found: Vec<Uuid> = sqlx::query_scalar(
            "select distinct f from unnest($2::uuid[]) as f where exists ( \
             select 1 from studio_runs r where r.workspace_id = $1 \
             and r.inputs -> 'file_ids' @> jsonb_build_array(f::text))",
        )
        .bind(self.workspace_id().0)
        .bind(ids)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| refused(e, "read the files studio runs worked from"))?;
        Ok(found.into_iter().map(FileId).collect())
    }
}

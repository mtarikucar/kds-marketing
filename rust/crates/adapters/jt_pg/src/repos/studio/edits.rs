//! `studio_edits` and `studio_edit_log` (migration `0058_content_studio`): the content studio's
//! edit documents, stored whole with their revision, kind and base number mirrored in columns,
//! and the append-only log of their revisions. The tables' keys, checks and trigger hold the
//! rules of `jt_app::ports::studio_edits`; a write that breaks one, or names an area or a
//! document the workspace does not hold, is `INTERNAL`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::studio_edits::{
    EditLogRow, EditRecord, MAX_EDIT_LOG_PAGE, MAX_EDITS_READ, MAX_STORED_EDIT_BYTES,
    StudioEditRepo, edit_log_row_valid,
};
use jt_studio::EditId;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{PgTenantRepos, decode, encode, map_sqlx, revision};

#[derive(sqlx::FromRow)]
struct EditRow {
    id: Uuid,
    project_id: Uuid,
    data: Value,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl EditRow {
    fn into_record(self) -> Result<EditRecord, AppError> {
        Ok(EditRecord {
            id: EditId(self.id),
            project_id: self.project_id,
            document: decode(self.data)?,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct LogRow {
    edit_id: Uuid,
    revision: i64,
    actor: Value,
    commands: Value,
    base_number: i64,
    fingerprints: Value,
    duration_ms: i64,
    at: OffsetDateTime,
    redacted_at: Option<OffsetDateTime>,
}

impl LogRow {
    fn into_row(self) -> Result<EditLogRow, AppError> {
        let number = |v: i64, column: &str| {
            u64::try_from(v).map_err(|_| AppError::internal(format!("stored {column} is negative")))
        };
        let Value::Array(commands) = self.commands else {
            return Err(AppError::internal(
                "stored studio_edit_log.commands is not a list",
            ));
        };
        Ok(EditLogRow {
            edit_id: EditId(self.edit_id),
            revision: number(self.revision, "studio_edit_log.revision")?,
            actor: decode(self.actor)?,
            commands,
            base_number: u32::try_from(self.base_number)
                .map_err(|_| AppError::internal("stored studio_edit_log.base_number"))?,
            fingerprints: decode(self.fingerprints)?,
            duration_ms: number(self.duration_ms, "studio_edit_log.duration_ms")?,
            at: self.at,
            redacted_at: self.redacted_at,
        })
    }
}

/// `CONFLICT` for a taken key, `INTERNAL` for a write a check or a foreign key refused; any other
/// failure as `map_sqlx` maps it.
fn refused(e: sqlx::Error, what: &str, taken: &str) -> AppError {
    let code = e
        .as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.into_owned());
    match code.as_deref() {
        Some("23505") => AppError::conflict(taken.to_owned()),
        Some("23503") => AppError::internal(format!("{what} references a row that does not exist")),
        Some("23514") => AppError::internal(format!("invalid {what} row")),
        _ => map_sqlx(e, what),
    }
}

const EDIT_COLUMNS: &str = "id, project_id, data, created_at, updated_at";
const LOG_COLUMNS: &str =
    "edit_id, revision, actor, commands, base_number, fingerprints, duration_ms, at, redacted_at";

impl PgTenantRepos {
    async fn edit_one(&mut self, id: EditId, lock: bool) -> Result<Option<EditRecord>, AppError> {
        let sql = format!(
            "select {EDIT_COLUMNS} from studio_edits where workspace_id = $1 and id = $2{}",
            if lock { " for update" } else { "" }
        );
        let row: Option<EditRow> = sqlx::query_as(&sql)
            .bind(self.workspace_id().0)
            .bind(id.0)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read edit document"))?;
        row.map(EditRow::into_record).transpose()
    }
}

#[async_trait]
impl StudioEditRepo for PgTenantRepos {
    async fn edit(&mut self, id: EditId) -> Result<Option<EditRecord>, AppError> {
        self.edit_one(id, false).await
    }

    async fn lock_edit(&mut self, id: EditId) -> Result<Option<EditRecord>, AppError> {
        self.edit_one(id, true).await
    }

    async fn edit_of_area(&mut self, project_id: Uuid) -> Result<Option<EditRecord>, AppError> {
        let row: Option<EditRow> = sqlx::query_as(&format!(
            "select {EDIT_COLUMNS} from studio_edits where workspace_id = $1 and project_id = $2"
        ))
        .bind(self.workspace_id().0)
        .bind(project_id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read an area's edit document"))?;
        row.map(EditRow::into_record).transpose()
    }

    async fn edits_of_areas(&mut self, projects: &[Uuid]) -> Result<Vec<EditRecord>, AppError> {
        if projects.len() > MAX_EDITS_READ {
            return Err(AppError::internal(
                "too many areas for one read of edit documents",
            ));
        }
        if projects.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<EditRow> = sqlx::query_as(&format!(
            "select {EDIT_COLUMNS} from studio_edits \
             where workspace_id = $1 and project_id = any($2) order by id"
        ))
        .bind(self.workspace_id().0)
        .bind(projects)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read the areas' edit documents"))?;
        rows.into_iter().map(EditRow::into_record).collect()
    }

    async fn conflict_counts(
        &mut self,
        projects: &[Uuid],
    ) -> Result<Vec<(Uuid, EditId, usize)>, AppError> {
        if projects.len() > MAX_EDITS_READ {
            return Err(AppError::internal(
                "too many areas for one count of conflicts",
            ));
        }
        if projects.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
            "select project_id, id, (select count(*) from jsonb_array_elements( \
                 case when jsonb_typeof(data -> 'overrides') = 'array' \
                      then data -> 'overrides' else '[]'::jsonb end) o \
                 where o ->> 'state' = 'conflict') \
             from studio_edits where workspace_id = $1 and project_id = any($2) order by id",
        )
        .bind(self.workspace_id().0)
        .bind(projects)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count the areas' edit conflicts"))?;
        Ok(rows
            .into_iter()
            .map(|(project, id, n)| (project, EditId(id), usize::try_from(n).unwrap_or(0)))
            .collect())
    }

    async fn save_edit(
        &mut self,
        record: &EditRecord,
        expected: Option<u64>,
    ) -> Result<(), AppError> {
        let doc = &record.document;
        if doc.revision != expected.unwrap_or(0).saturating_add(1) {
            return Err(AppError::conflict("edit document revision changed"));
        }
        let data = encode(doc)?;
        if data.to_string().len() > MAX_STORED_EDIT_BYTES {
            return Err(AppError::internal("invalid edit document row"));
        }
        let written = match expected {
            None => sqlx::query(
                "insert into studio_edits (workspace_id, id, project_id, kind, revision, \
                 base_number, data, created_at, updated_at) \
                 values ($1, $2, $3, $4, $5, $6, $7, $8, $9) on conflict do nothing",
            )
            .bind(self.workspace_id().0)
            .bind(record.id.0)
            .bind(record.project_id)
            .bind(doc.kind.key())
            .bind(revision(doc.revision)?)
            .bind(i64::from(doc.base_number()))
            .bind(&data)
            .bind(record.created_at)
            .bind(record.updated_at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| refused(e, "studio_edits", "edit document already stored"))?,
            // The kind is the document's for good: a write of another is no write.
            Some(expected) => sqlx::query(
                "update studio_edits set revision = $4, base_number = $5, data = $6, \
                 updated_at = $7 where workspace_id = $1 and id = $2 and revision = $8 \
                 and kind = $3",
            )
            .bind(self.workspace_id().0)
            .bind(record.id.0)
            .bind(doc.kind.key())
            .bind(revision(doc.revision)?)
            .bind(i64::from(doc.base_number()))
            .bind(&data)
            .bind(record.updated_at)
            .bind(revision(expected)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| refused(e, "studio_edits", "edit document already stored"))?,
        };
        if written.rows_affected() != 1 {
            return Err(AppError::conflict(match expected {
                // The id, or the area's one document, is taken.
                None => "edit document already stored",
                Some(_) => "edit document revision changed",
            }));
        }
        Ok(())
    }

    async fn append_edit_log(&mut self, row: &EditLogRow) -> Result<(), AppError> {
        if !edit_log_row_valid(row) {
            return Err(AppError::internal("invalid studio_edit_log row"));
        }
        sqlx::query(
            "insert into studio_edit_log (workspace_id, edit_id, revision, actor, commands, \
             base_number, fingerprints, duration_ms, at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(self.workspace_id().0)
        .bind(row.edit_id.0)
        .bind(revision(row.revision)?)
        .bind(encode(&row.actor)?)
        .bind(Value::Array(row.commands.clone()))
        .bind(i64::from(row.base_number))
        .bind(encode(&row.fingerprints)?)
        .bind(
            i64::try_from(row.duration_ms)
                .map_err(|_| AppError::internal("invalid studio_edit_log row"))?,
        )
        .bind(row.at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "studio_edit_log", "edit log revision already written"))?;
        Ok(())
    }

    async fn edit_log_row(
        &mut self,
        edit_id: EditId,
        rev: u64,
    ) -> Result<Option<EditLogRow>, AppError> {
        let row: Option<LogRow> = sqlx::query_as(&format!(
            "select {LOG_COLUMNS} from studio_edit_log \
             where workspace_id = $1 and edit_id = $2 and revision = $3"
        ))
        .bind(self.workspace_id().0)
        .bind(edit_id.0)
        .bind(revision(rev)?)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read edit log row"))?;
        row.map(LogRow::into_row).transpose()
    }

    async fn edit_log(
        &mut self,
        edit_id: EditId,
        before: Option<u64>,
        limit: u32,
    ) -> Result<Vec<EditLogRow>, AppError> {
        let before = before.map(revision).transpose()?;
        let rows: Vec<LogRow> = sqlx::query_as(&format!(
            "select {LOG_COLUMNS} from studio_edit_log \
             where workspace_id = $1 and edit_id = $2 and ($3::bigint is null or revision < $3) \
             order by revision desc limit $4"
        ))
        .bind(self.workspace_id().0)
        .bind(edit_id.0)
        .bind(before)
        .bind(i64::from(limit.min(MAX_EDIT_LOG_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read edit log"))?;
        rows.into_iter().map(LogRow::into_row).collect()
    }

    async fn redact_edit_log(
        &mut self,
        edit_id: EditId,
        at: OffsetDateTime,
    ) -> Result<u64, AppError> {
        let rows: Vec<LogRow> = sqlx::query_as(&format!(
            "select {LOG_COLUMNS} from studio_edit_log \
             where workspace_id = $1 and edit_id = $2 and redacted_at is null \
             order by revision for update"
        ))
        .bind(self.workspace_id().0)
        .bind(edit_id.0)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read edit log"))?;
        let mut redacted = 0;
        for row in rows {
            let row = row.into_row()?;
            // The one update the log's trigger lets through: the commands' texts, once, stamped.
            let written = sqlx::query(
                "update studio_edit_log set commands = $4, redacted_at = $5 \
                 where workspace_id = $1 and edit_id = $2 and revision = $3 \
                 and redacted_at is null",
            )
            .bind(self.workspace_id().0)
            .bind(edit_id.0)
            .bind(revision(row.revision)?)
            .bind(Value::Array(jt_studio::edit::redact_commands(
                &row.commands,
            )))
            .bind(at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "redact edit log"))?;
            redacted += written.rows_affected();
        }
        Ok(redacted)
    }
}

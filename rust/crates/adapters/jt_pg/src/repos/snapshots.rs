//! One module's records taken and put back (`ports::snapshots`, migration
//! `0108_module_snapshots`). A table's name is always one of `usecases::records::TABLES`, and a
//! column's always one the database itself names, so nothing a caller sends becomes SQL.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::snapshots::{Rows, Snapshot, SnapshotRepo, TakenFor, Written};
use serde_json::{Value, json};
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgTenantRepos;

const HEAD: &str = "jsonb_build_object('id',id,'module_id',module_id,'cause',cause,'taken_by',taken_by,\
     'taken_at',to_char(taken_at at time zone 'utc','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),\
     'expires_at',to_char(expires_at at time zone 'utc','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),\
     'seen_at',to_char(seen_at at time zone 'utc','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),\
     'rows',rows,'digest',digest)";

fn snapshot(value: Value) -> Result<Snapshot, AppError> {
    serde_json::from_value(value).map_err(|_| AppError::internal("invalid stored module snapshot"))
}

fn quoted(column: &str) -> String {
    format!("\"{}\"", column.replace('"', "\"\""))
}

impl PgTenantRepos {
    /// The columns of `table` that can be written, but the workspace; those of its key alone when `key`.
    async fn columns_of(&mut self, table: &str, key: bool) -> Result<Vec<String>, AppError> {
        sqlx::query_scalar(
            "select a.attname::text from pg_attribute a \
             left join pg_index i on i.indrelid = a.attrelid and i.indisprimary \
             where a.attrelid = to_regclass($1) and a.attnum > 0 and not a.attisdropped \
             and a.attgenerated = '' and a.attname <> 'workspace_id' \
             and (not $2 or a.attnum = any(i.indkey)) \
             order by array_position(i.indkey::int2[], a.attnum), a.attnum",
        )
        .bind(table)
        .bind(key)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a table's columns"))
    }

    /// Runs `sql` for `row`; one the table refuses leaves the transaction as it was.
    async fn write_one(&mut self, sql: &str, row: &Value) -> Result<Written, AppError> {
        let step = |e| map_sqlx(e, "put a record back");
        sqlx::query("savepoint jt_row")
            .execute(self.tx.conn())
            .await
            .map_err(step)?;
        let done = sqlx::query(sql)
            .bind(self.workspace_id().as_uuid())
            .bind(row)
            .execute(self.tx.conn())
            .await;
        let (written, end) = match done {
            Ok(d) if d.rows_affected() == 0 => (Written::PlaceTaken, "release savepoint jt_row"),
            Ok(_) => (Written::Yes, "release savepoint jt_row"),
            Err(e) => {
                let code = e.as_database_error().and_then(|d| d.code());
                let why = match code.as_deref() {
                    Some("23503") => Written::NeedsAnother,
                    Some("23505") => Written::PlaceTaken,
                    // A check, a missing value, or what the table's trigger says.
                    Some("23514" | "23502" | "P0001") => Written::Refused,
                    _ => return Err(step(e)),
                };
                (why, "rollback to savepoint jt_row")
            }
        };
        sqlx::query(end)
            .execute(self.tx.conn())
            .await
            .map_err(step)?;
        Ok(written)
    }

    /// The whole key of `table`, the workspace too where it is part of it.
    async fn key_of(&mut self, table: &str) -> Result<String, AppError> {
        sqlx::query_scalar(
            "select string_agg(quote_ident(a.attname), ', ') from pg_index i \
             join pg_attribute a on a.attrelid = i.indrelid and a.attnum = any(i.indkey) \
             where i.indrelid = to_regclass($1) and i.indisprimary",
        )
        .bind(table)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a table's key"))
    }
}

#[async_trait]
impl SnapshotRepo for PgTenantRepos {
    async fn insert(&mut self, p: &Snapshot, rows: &Rows) -> Result<(), AppError> {
        sqlx::query(
            "insert into module_snapshots (workspace_id, id, module_id, cause, taken_by, taken_at, \
             expires_at, rows, digest, data, seen_at) \
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(p.id)
        .bind(&p.module_id)
        .bind(p.cause.key())
        .bind(json!(p.taken_by))
        .bind(p.taken_at)
        .bind(p.expires_at)
        .bind(i64::try_from(p.rows).map_err(|_| AppError::internal("too many rows"))?)
        .bind(&p.digest)
        .bind(Json(rows))
        .bind(p.seen_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "keep a module's state"))?;
        Ok(())
    }

    async fn get(&mut self, id: Uuid) -> Result<Option<(Snapshot, Rows)>, AppError> {
        let found: Option<(Value, Json<Rows>)> = sqlx::query_as(&format!(
            "select {HEAD}, data from module_snapshots where workspace_id = $1 and id = $2"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a module's state"))?;
        found
            .map(|(head, rows)| Ok((snapshot(head)?, rows.0)))
            .transpose()
    }

    async fn list(&mut self, module: Option<&str>) -> Result<Vec<Snapshot>, AppError> {
        let found: Vec<Value> = sqlx::query_scalar(&format!(
            "select {HEAD} from module_snapshots \
             where workspace_id = $1 and ($2::text is null or module_id = $2) \
             order by taken_at desc, id desc"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list the modules' states"))?;
        found.into_iter().map(snapshot).collect()
    }

    async fn expire(&mut self, now: OffsetDateTime) -> Result<u64, AppError> {
        let done = sqlx::query(
            "delete from module_snapshots where workspace_id = $1 and expires_at <= $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(now)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "delete the modules' old states"))?;
        Ok(done.rows_affected())
    }

    async fn seen(&mut self, id: Uuid, now: OffsetDateTime) -> Result<(), AppError> {
        sqlx::query("update module_snapshots set seen_at = $3 where workspace_id = $1 and id = $2")
            .bind(self.workspace_id().as_uuid())
            .bind(id)
            .bind(now)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "mark a module's state as seen"))?;
        Ok(())
    }

    async fn keep_newest(
        &mut self,
        module: &str,
        cause: TakenFor,
        keep: u32,
    ) -> Result<(), AppError> {
        sqlx::query(
            "delete from module_snapshots where workspace_id = $1 and id in (\
             select id from module_snapshots where workspace_id = $1 and module_id = $2 \
             and cause = $3 order by taken_at desc, id desc offset $4)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(cause.key())
        .bind(i64::from(keep))
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "delete a module's older states"))?;
        Ok(())
    }

    async fn forget(
        &mut self,
        module: &str,
        table: &'static str,
        id: Uuid,
    ) -> Result<(), AppError> {
        sqlx::query(
            "update module_snapshots set data = jsonb_set(data, array[$3], coalesce((\
             select jsonb_agg(r) from jsonb_array_elements(data->$3) r where r->>'id' <> $4), '[]')) \
             where workspace_id = $1 and module_id = $2 \
             and data->$3 @> jsonb_build_array(jsonb_build_object('id', $4))",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(table)
        .bind(id.to_string())
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "forget a record in the modules' states"))?;
        Ok(())
    }

    async fn hold(&mut self, table: &'static str) -> Result<(), AppError> {
        sqlx::query(&format!(
            "select 1 from {table} where workspace_id = $1 for update"
        ))
        .bind(self.workspace_id().as_uuid())
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "hold a module's records"))?;
        Ok(())
    }

    async fn columns(&mut self, table: &'static str) -> Result<Vec<String>, AppError> {
        sqlx::query_scalar(
            "select attname::text from pg_attribute where attrelid = to_regclass($1) \
             and attnum > 0 and not attisdropped and attname <> 'workspace_id'",
        )
        .bind(table)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a table's columns"))
    }

    async fn count(&mut self, table: &'static str) -> Result<u64, AppError> {
        let found: i64 = sqlx::query_scalar(&format!(
            "select count(*) from {table} where workspace_id = $1"
        ))
        .bind(self.workspace_id().as_uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count a module's records"))?;
        Ok(found.unsigned_abs())
    }

    async fn rows(
        &mut self,
        table: &'static str,
        after: u64,
        limit: u64,
    ) -> Result<Vec<Value>, AppError> {
        let key = self.columns_of(table, true).await?;
        let order: Vec<String> = key.iter().map(|c| quoted(c)).collect();
        let order = if order.is_empty() {
            String::new()
        } else {
            format!("order by {}", order.join(", "))
        };
        let count = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        sqlx::query_scalar(&format!(
            "select to_jsonb(t) - 'workspace_id' from {table} t where workspace_id = $1 \
             {order} offset $2 limit $3"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(count(after))
        .bind(count(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a module's records"))
    }

    async fn under_keys_of(
        &mut self,
        table: &'static str,
        rows: &[Value],
    ) -> Result<Vec<Option<Value>>, AppError> {
        let key = self.columns_of(table, true).await?;
        let same: String = key
            .iter()
            .map(|c| format!(" and t.{0} = p.{0}", quoted(c)))
            .collect();
        sqlx::query_scalar(&format!(
            "select to_jsonb(t) - 'workspace_id' \
             from jsonb_array_elements($2) with ordinality r(row, n) \
             cross join lateral jsonb_populate_record(null::{table}, r.row) p \
             left join {table} t on t.workspace_id = $1{same} order by r.n"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(json!(rows))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "compare a module's records"))
    }

    async fn write(
        &mut self,
        table: &'static str,
        rows: &[Value],
        over: bool,
    ) -> Result<Vec<Written>, AppError> {
        let key = self.columns_of(table, true).await?;
        let all = self.columns_of(table, false).await?;
        let conflict = self.key_of(table).await?;
        let mut done = Vec::with_capacity(rows.len());
        for row in rows {
            let here: Vec<&String> = all.iter().filter(|c| row.get(c).is_some()).collect();
            let target: String = here.iter().map(|c| format!(", {}", quoted(c))).collect();
            let values: String = here.iter().map(|c| format!(", p.{}", quoted(c))).collect();
            let sets: Vec<String> = here
                .iter()
                .filter(|c| over && !key.contains(c))
                .map(|c| format!("{0} = excluded.{0}", quoted(c)))
                .collect();
            let then = if sets.is_empty() {
                "nothing".to_owned()
            } else {
                format!("update set {}", sets.join(", "))
            };
            let sql = format!(
                "insert into {table} (workspace_id{target}) select $1{values} \
                 from jsonb_populate_record(null::{table}, $2) p \
                 on conflict ({conflict}) do {then}"
            );
            done.push(self.write_one(&sql, row).await?);
        }
        Ok(done)
    }
}

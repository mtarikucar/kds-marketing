//! The fields businesses add to the modules' records (`ports::own_fields`, migration
//! `0111_own_fields`).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::own_fields::{Field, OwnFieldsRepo, Values};
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgTenantRepos;

#[async_trait]
impl OwnFieldsRepo for PgTenantRepos {
    async fn fields(&mut self, module: &str, hold: bool) -> Result<Vec<Field>, AppError> {
        if hold {
            // A row to hold, also before the first field.
            sqlx::query(
                "insert into module_fields (workspace_id, module_id, fields, updated_at) \
                 values ($1, $2, '[]', now()) on conflict do nothing",
            )
            .bind(self.workspace_id().as_uuid())
            .bind(module)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "hold a module's own fields"))?;
        }
        let lock = if hold { " for update" } else { "" };
        let found: Option<Json<Vec<Field>>> = sqlx::query_scalar(&format!(
            "select fields from module_fields where workspace_id = $1 and module_id = $2{lock}"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a module's own fields"))?;
        Ok(found.map(|f| f.0).unwrap_or_default())
    }

    async fn save_fields(
        &mut self,
        module: &str,
        fields: &[Field],
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        sqlx::query(
            "insert into module_fields (workspace_id, module_id, fields, updated_at) \
             values ($1, $2, $3, $4) on conflict (workspace_id, module_id) \
             do update set fields = excluded.fields, updated_at = excluded.updated_at",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(Json(fields))
        .bind(now)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save a module's own fields"))?;
        Ok(())
    }

    async fn values(
        &mut self,
        module: &str,
        records: &[Uuid],
    ) -> Result<Vec<(Uuid, Values)>, AppError> {
        let found: Vec<(Uuid, Json<Values>)> = sqlx::query_as(
            "select record_id, data from module_field_values \
             where workspace_id = $1 and module_id = $2 and record_id = any($3)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(records)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read records' own fields"))?;
        Ok(found.into_iter().map(|(id, v)| (id, v.0)).collect())
    }

    async fn count_values(&mut self, module: &str) -> Result<u64, AppError> {
        let found: i64 = sqlx::query_scalar(
            "select count(*) from module_field_values where workspace_id = $1 and module_id = $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count records' own fields"))?;
        Ok(found.unsigned_abs())
    }

    async fn page_of_values(
        &mut self,
        module: &str,
        after: u64,
        limit: u64,
    ) -> Result<Vec<(Uuid, Values)>, AppError> {
        let count = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        let found: Vec<(Uuid, Json<Values>)> = sqlx::query_as(
            "select record_id, data from module_field_values \
             where workspace_id = $1 and module_id = $2 order by record_id offset $3 limit $4",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(count(after))
        .bind(count(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a module's own field values"))?;
        Ok(found.into_iter().map(|(id, v)| (id, v.0)).collect())
    }

    async fn save_values(
        &mut self,
        module: &str,
        record: Uuid,
        values: &Values,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        if values.is_empty() {
            return self.forget(module, record).await;
        }
        sqlx::query(
            "insert into module_field_values (workspace_id, module_id, record_id, data, updated_at) \
             values ($1, $2, $3, $4, $5) on conflict (workspace_id, module_id, record_id) \
             do update set data = excluded.data, updated_at = excluded.updated_at",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(record)
        .bind(Json(values))
        .bind(now)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "save a record's own fields"))?;
        Ok(())
    }

    async fn forget(&mut self, module: &str, record: Uuid) -> Result<(), AppError> {
        sqlx::query(
            "delete from module_field_values \
             where workspace_id = $1 and module_id = $2 and record_id = $3",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(record)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "forget a record's own fields"))?;
        Ok(())
    }

    async fn stands(&mut self, table: &'static str, record: Uuid) -> Result<bool, AppError> {
        // A person and a file are marked when they are erased; a prospect not to be contacted
        // keeps nothing about the business.
        let found: Option<bool> = sqlx::query_scalar(&format!(
            "select to_jsonb(t) ->> 'erased_at' is null \
             and coalesce(to_jsonb(t) ->> 'status', '') <> 'do_not_contact' \
             from {table} t where workspace_id = $1 and id = $2 for share"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(record)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "look for a record"))?;
        Ok(found == Some(true))
    }
}

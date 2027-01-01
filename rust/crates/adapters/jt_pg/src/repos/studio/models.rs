//! `studio_models` and `studio_model_settings` (migration `0058_content_studio`): the generation
//! models agents declared, per API key, and the workspace's defaults. The tables' keys and checks
//! hold the rules of `jt_app::ports::studio_models`; a model naming no API key of the workspace,
//! or breaking a rule, is `INTERNAL`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::studio_models::{
    ModelPrice, ModelRow, ModelSettingsRecord, ModelStatus, PriceUnit, StudioModelRepo,
    model_row_valid,
};
use jt_studio::StudioModelId;
use jt_studio::edit::JobKind;
use jt_tenancy::ApiKeyId;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{PgTenantRepos, decode, encode, map_sqlx, revision};
use crate::repos::stored;

const COLUMNS: &str = "id, api_key_id, key, label, provider, kinds, price_minor, \
                       price_currency, price_unit, note, status, declared_at, updated_at";

#[derive(sqlx::FromRow)]
struct Record {
    id: Uuid,
    api_key_id: Uuid,
    key: String,
    label: String,
    provider: String,
    kinds: Vec<String>,
    price_minor: Option<i64>,
    price_currency: Option<String>,
    price_unit: Option<String>,
    note: String,
    status: String,
    declared_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl Record {
    fn into_row(self) -> Result<ModelRow, AppError> {
        let price = match (self.price_minor, self.price_currency, self.price_unit) {
            (Some(amount), Some(currency), Some(unit)) => Some(ModelPrice {
                amount_minor: stored(u64::try_from(amount).ok(), "studio_models.price_minor")?,
                currency,
                unit: stored(PriceUnit::parse(&unit), "studio_models.price_unit")?,
            }),
            _ => None,
        };
        Ok(ModelRow {
            id: StudioModelId(self.id),
            api_key_id: ApiKeyId(self.api_key_id),
            key: self.key,
            label: self.label,
            provider: self.provider,
            kinds: self
                .kinds
                .iter()
                .map(|k| stored(JobKind::parse(k), "studio_models.kinds"))
                .collect::<Result<_, _>>()?,
            price,
            note: self.note,
            status: stored(ModelStatus::parse(&self.status), "studio_models.status")?,
            declared_at: self.declared_at,
            updated_at: self.updated_at,
        })
    }
}

#[async_trait]
impl StudioModelRepo for PgTenantRepos {
    async fn models(&mut self) -> Result<Vec<ModelRow>, AppError> {
        let rows: Vec<Record> = sqlx::query_as(&format!(
            "select {COLUMNS} from studio_models where workspace_id = $1 \
             order by api_key_id, key"
        ))
        .bind(self.workspace_id().0)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list studio models"))?;
        rows.into_iter().map(Record::into_row).collect()
    }

    async fn save_model(&mut self, row: &ModelRow) -> Result<(), AppError> {
        if !model_row_valid(row) {
            return Err(AppError::internal("invalid studio model row"));
        }
        let kinds: Vec<&str> = row.kinds.iter().map(|k| k.key()).collect();
        let (price_minor, price_currency, price_unit) = match &row.price {
            Some(p) => (
                Some(
                    i64::try_from(p.amount_minor)
                        .map_err(|_| AppError::internal("invalid studio model row"))?,
                ),
                Some(p.currency.as_str()),
                Some(p.unit.key()),
            ),
            None => (None, None, None),
        };
        // A new id is inserted when its API key is the workspace's (a room's: its business's); a known one written over,
        // its API key and first declaration kept.
        let written = sqlx::query(
            "insert into studio_models (workspace_id, id, api_key_id, key, label, provider, \
             kinds, price_minor, price_currency, price_unit, note, status, declared_at, \
             updated_at) \
             select $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14 \
             where exists (select 1 from api_keys where workspace_id = home_of($1) and id = $3) \
             on conflict (workspace_id, id) do update set key = excluded.key, \
             label = excluded.label, provider = excluded.provider, kinds = excluded.kinds, \
             price_minor = excluded.price_minor, price_currency = excluded.price_currency, \
             price_unit = excluded.price_unit, note = excluded.note, status = excluded.status, \
             updated_at = excluded.updated_at \
             where studio_models.api_key_id = excluded.api_key_id",
        )
        .bind(self.workspace_id().0)
        .bind(row.id.0)
        .bind(row.api_key_id.0)
        .bind(&row.key)
        .bind(&row.label)
        .bind(&row.provider)
        .bind(&kinds)
        .bind(price_minor)
        .bind(price_currency)
        .bind(price_unit)
        .bind(&row.note)
        .bind(row.status.key())
        .bind(row.declared_at)
        .bind(row.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| {
            let code = e
                .as_database_error()
                .and_then(|d| d.code())
                .map(|c| c.into_owned());
            match code.as_deref() {
                Some("23505") => AppError::conflict("the key's model is already declared"),
                Some("23503") => {
                    AppError::internal("studio_models references a row that does not exist")
                }
                Some("23514") => AppError::internal("invalid studio model row"),
                _ => map_sqlx(e, "save studio model"),
            }
        })?;
        if written.rows_affected() != 1 {
            return Err(AppError::internal(
                "studio_models references a row that does not exist",
            ));
        }
        Ok(())
    }

    async fn model_settings(&mut self) -> Result<Option<ModelSettingsRecord>, AppError> {
        let row: Option<(Value, i64, OffsetDateTime)> = sqlx::query_as(
            "select data, revision, updated_at from studio_model_settings where workspace_id = $1",
        )
        .bind(self.workspace_id().0)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read studio model settings"))?;
        let Some((data, rev, updated_at)) = row else {
            return Ok(None);
        };
        Ok(Some(ModelSettingsRecord {
            settings: decode(data)?,
            revision: stored(u64::try_from(rev).ok(), "studio_model_settings.revision")?,
            updated_at,
        }))
    }

    async fn save_model_settings(&mut self, record: &ModelSettingsRecord) -> Result<(), AppError> {
        let rev = revision(record.revision)?;
        // The first set inserts revision 1; a later one replaces the row whose revision is one
        // less (the brand tokens' rule, 0053).
        let sql = if rev == 1 {
            "insert into studio_model_settings (workspace_id, data, revision, updated_at) \
             values ($1, $2, $3, $4) on conflict (workspace_id) do nothing"
        } else {
            "update studio_model_settings set data = $2, revision = $3, updated_at = $4 \
             where workspace_id = $1 and revision = $3 - 1"
        };
        let written = sqlx::query(sql)
            .bind(self.workspace_id().0)
            .bind(encode(&record.settings)?)
            .bind(rev)
            .bind(record.updated_at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "save studio model settings"))?;
        if written.rows_affected() != 1 {
            return Err(AppError::conflict("studio model settings revision changed"));
        }
        Ok(())
    }
}

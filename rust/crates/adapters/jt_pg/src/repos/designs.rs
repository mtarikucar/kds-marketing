//! `designs`, `design_versions`, `design_files` and `design_work_orders` (migration
//! `0067_designs`): the design module's parts, their versions, a version's files and the work
//! orders sent to the workshop. The tables' checks and composite foreign keys hold the rules of
//! `jt_app::ports::designs`; a write that breaks one, or names a part or a version of no row of
//! the workspace, is `INTERNAL`. A taken key, version, file id or work order is `CONFLICT`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::designs::{
    DesignFileRow, DesignRepo, DesignRow, DesignStatus, DesignVersionRow, FileRole, Process,
    VersionSummary, WorkOrderRow, design_row_valid, file_row_valid, version_row_valid,
    work_order_row_valid,
};
use jt_studio::FileId;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{map_sqlx, stored};
use crate::uow::PgTenantRepos;

const DESIGN_COLUMNS: &str = "id, key, name, request, process, material, status, latest_version, \
                              open_items, image_file_id, created_at, updated_at";
const VERSION_COLUMNS: &str =
    "design_id, version, note, record, open_items, created_by, created_at, checked_at";
const FILE_COLUMNS: &str =
    "id, design_id, version, role, filename, mime, size_bytes, sha256, created_at";
const ORDER_COLUMNS: &str = "design_id, version, number, quantity, due_date, note, \
                             manual_approval, sent_by, sent_at";

fn decode<T: DeserializeOwned>(v: Value, column: &str) -> Result<T, AppError> {
    serde_json::from_value(v).map_err(|_| AppError::internal(format!("invalid stored {column}")))
}

fn encode<T: Serialize>(v: &T, what: &str) -> Result<Value, AppError> {
    serde_json::to_value(v).map_err(|_| AppError::internal(format!("cannot encode {what}")))
}

fn positive(v: i32, column: &str) -> Result<u32, AppError> {
    stored(u32::try_from(v).ok(), column)
}

fn int(v: u32) -> Result<i32, AppError> {
    i32::try_from(v).map_err(|_| invalid())
}

fn invalid() -> AppError {
    AppError::internal("invalid design row")
}

/// `INTERNAL` for a write a check or a foreign key refused (the rules of the module docs),
/// `CONFLICT` for a taken key; any other failure as `map_sqlx` maps it.
fn refused(e: sqlx::Error, what: &str) -> AppError {
    let code = e
        .as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.into_owned());
    match code.as_deref() {
        Some("23503") => AppError::internal("a design row references a row that does not exist"),
        Some("23514") => invalid(),
        _ => map_sqlx(e, what),
    }
}

#[derive(sqlx::FromRow)]
struct DesignRecord {
    id: Uuid,
    key: String,
    name: String,
    request: String,
    process: String,
    material: String,
    status: String,
    latest_version: i32,
    open_items: i32,
    image_file_id: Option<Uuid>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl DesignRecord {
    fn into_row(self) -> Result<DesignRow, AppError> {
        Ok(DesignRow {
            id: self.id,
            key: self.key,
            name: self.name,
            request: self.request,
            process: stored(Process::parse(&self.process), "designs.process")?,
            material: self.material,
            status: stored(DesignStatus::parse(&self.status), "designs.status")?,
            latest_version: positive(self.latest_version, "designs.latest_version")?,
            open_items: positive(self.open_items, "designs.open_items")?,
            image_file_id: self.image_file_id.map(FileId),
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct VersionRecord {
    design_id: Uuid,
    version: i32,
    note: String,
    record: Value,
    open_items: Value,
    created_by: Value,
    created_at: OffsetDateTime,
    checked_at: OffsetDateTime,
}

impl VersionRecord {
    fn into_row(self) -> Result<DesignVersionRow, AppError> {
        Ok(DesignVersionRow {
            design_id: self.design_id,
            version: positive(self.version, "design_versions.version")?,
            note: self.note,
            record: self.record,
            open_items: self.open_items,
            created_by: decode(self.created_by, "design_versions.created_by")?,
            created_at: self.created_at,
            checked_at: self.checked_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct FileRecord {
    id: Uuid,
    design_id: Uuid,
    version: i32,
    role: String,
    filename: String,
    mime: String,
    size_bytes: i64,
    sha256: String,
    created_at: OffsetDateTime,
}

impl FileRecord {
    fn into_row(self) -> Result<DesignFileRow, AppError> {
        Ok(DesignFileRow {
            id: FileId(self.id),
            design_id: self.design_id,
            version: positive(self.version, "design_files.version")?,
            role: stored(FileRole::parse(&self.role), "design_files.role")?,
            filename: self.filename,
            mime: self.mime,
            size_bytes: stored(
                u64::try_from(self.size_bytes).ok(),
                "design_files.size_bytes",
            )?,
            sha256: self.sha256,
            created_at: self.created_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct OrderRecord {
    design_id: Uuid,
    version: i32,
    number: String,
    quantity: i32,
    due_date: Option<Date>,
    note: String,
    manual_approval: Option<Value>,
    sent_by: Value,
    sent_at: OffsetDateTime,
}

impl OrderRecord {
    fn into_row(self) -> Result<WorkOrderRow, AppError> {
        Ok(WorkOrderRow {
            design_id: self.design_id,
            version: positive(self.version, "design_work_orders.version")?,
            number: self.number,
            quantity: positive(self.quantity, "design_work_orders.quantity")?,
            due_date: self.due_date,
            note: self.note,
            manual_approval: self
                .manual_approval
                .map(|v| decode(v, "design_work_orders.manual_approval"))
                .transpose()?,
            sent_by: decode(self.sent_by, "design_work_orders.sent_by")?,
            sent_at: self.sent_at,
        })
    }
}

impl PgTenantRepos {
    async fn design_by_key(
        &mut self,
        key: &str,
        lock: bool,
    ) -> Result<Option<DesignRow>, AppError> {
        let sql = format!(
            "select {DESIGN_COLUMNS} from designs where workspace_id = $1 and key = $2{}",
            if lock { " for update" } else { "" }
        );
        let row: Option<DesignRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(key)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read design"))?;
        row.map(DesignRecord::into_row).transpose()
    }
}

#[async_trait]
impl DesignRepo for PgTenantRepos {
    async fn list(
        &mut self,
        limit: u32,
        after: Option<(OffsetDateTime, Uuid)>,
    ) -> Result<Vec<DesignRow>, AppError> {
        let sql = format!(
            "select {DESIGN_COLUMNS} from designs where workspace_id = $1 \
             and ($3::timestamptz is null or updated_at < $3 or (updated_at = $3 and id > $4)) \
             order by updated_at desc, id limit $2"
        );
        let rows: Vec<DesignRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(i64::from(limit))
            .bind(after.map(|(at, _)| at))
            .bind(after.map(|(_, id)| id))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list designs"))?;
        rows.into_iter().map(DesignRecord::into_row).collect()
    }

    async fn find_by_key(&mut self, key: &str) -> Result<Option<DesignRow>, AppError> {
        self.design_by_key(key, false).await
    }

    async fn lock_by_key(&mut self, key: &str) -> Result<Option<DesignRow>, AppError> {
        self.design_by_key(key, true).await
    }

    async fn insert(&mut self, row: &DesignRow) -> Result<(), AppError> {
        if !design_row_valid(row) {
            return Err(invalid());
        }
        sqlx::query(
            "insert into designs (workspace_id, id, key, name, request, process, material, \
             status, latest_version, open_items, image_file_id, created_at, updated_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.id)
        .bind(&row.key)
        .bind(&row.name)
        .bind(&row.request)
        .bind(row.process.key())
        .bind(&row.material)
        .bind(row.status.key())
        .bind(int(row.latest_version)?)
        .bind(int(row.open_items)?)
        .bind(row.image_file_id.map(|f| f.0))
        .bind(row.created_at)
        .bind(row.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "create design"))?;
        Ok(())
    }

    async fn save(&mut self, row: &DesignRow) -> Result<(), AppError> {
        if !design_row_valid(row) {
            return Err(invalid());
        }
        let done = sqlx::query(
            "update designs set name = $3, request = $4, process = $5, material = $6, \
             status = $7, latest_version = $8, open_items = $9, image_file_id = $10, \
             updated_at = $11 where workspace_id = $1 and id = $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.id)
        .bind(&row.name)
        .bind(&row.request)
        .bind(row.process.key())
        .bind(&row.material)
        .bind(row.status.key())
        .bind(int(row.latest_version)?)
        .bind(int(row.open_items)?)
        .bind(row.image_file_id.map(|f| f.0))
        .bind(row.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "save design"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such design"));
        }
        Ok(())
    }

    async fn insert_version(&mut self, row: &DesignVersionRow) -> Result<(), AppError> {
        if !version_row_valid(row) {
            return Err(invalid());
        }
        sqlx::query(
            "insert into design_versions (workspace_id, design_id, version, note, record, \
             open_items, created_by, created_at, checked_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.design_id)
        .bind(int(row.version)?)
        .bind(&row.note)
        .bind(&row.record)
        .bind(&row.open_items)
        .bind(encode(&row.created_by, "design version actor")?)
        .bind(row.created_at)
        .bind(row.checked_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "create design version"))?;
        Ok(())
    }

    async fn save_version(&mut self, row: &DesignVersionRow) -> Result<(), AppError> {
        if !version_row_valid(row) {
            return Err(invalid());
        }
        let done = sqlx::query(
            "update design_versions set record = $4, open_items = $5, checked_at = $6 \
             where workspace_id = $1 and design_id = $2 and version = $3",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.design_id)
        .bind(int(row.version)?)
        .bind(&row.record)
        .bind(&row.open_items)
        .bind(row.checked_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "save design version"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such version of the design"));
        }
        Ok(())
    }

    async fn version(
        &mut self,
        design: Uuid,
        version: u32,
    ) -> Result<Option<DesignVersionRow>, AppError> {
        let Ok(version) = i32::try_from(version) else {
            return Ok(None);
        };
        let sql = format!(
            "select {VERSION_COLUMNS} from design_versions \
             where workspace_id = $1 and design_id = $2 and version = $3"
        );
        let row: Option<VersionRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(design)
            .bind(version)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read design version"))?;
        row.map(VersionRecord::into_row).transpose()
    }

    async fn versions(&mut self, design: Uuid) -> Result<Vec<VersionSummary>, AppError> {
        let rows: Vec<(i32, String, OffsetDateTime)> = sqlx::query_as(
            "select version, note, created_at from design_versions \
             where workspace_id = $1 and design_id = $2 order by version desc",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(design)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list design versions"))?;
        rows.into_iter()
            .map(|(version, note, created_at)| {
                Ok(VersionSummary {
                    version: positive(version, "design_versions.version")?,
                    note,
                    created_at,
                })
            })
            .collect()
    }

    async fn insert_file(&mut self, row: &DesignFileRow) -> Result<(), AppError> {
        if !file_row_valid(row) {
            return Err(invalid());
        }
        sqlx::query(
            "insert into design_files (workspace_id, id, design_id, version, role, filename, \
             mime, size_bytes, sha256, created_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.id.0)
        .bind(row.design_id)
        .bind(int(row.version)?)
        .bind(row.role.key())
        .bind(&row.filename)
        .bind(&row.mime)
        .bind(i64::try_from(row.size_bytes).map_err(|_| invalid())?)
        .bind(&row.sha256)
        .bind(row.created_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "record design file"))?;
        Ok(())
    }

    async fn delete_file(&mut self, id: FileId) -> Result<bool, AppError> {
        let done = sqlx::query("delete from design_files where workspace_id = $1 and id = $2")
            .bind(self.workspace_id().as_uuid())
            .bind(id.0)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "delete design file"))?;
        Ok(done.rows_affected() > 0)
    }

    async fn file(&mut self, id: FileId) -> Result<Option<DesignFileRow>, AppError> {
        let sql =
            format!("select {FILE_COLUMNS} from design_files where workspace_id = $1 and id = $2");
        let row: Option<FileRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(id.0)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read design file"))?;
        row.map(FileRecord::into_row).transpose()
    }

    async fn files(&mut self, design: Uuid, version: u32) -> Result<Vec<DesignFileRow>, AppError> {
        let Ok(version) = i32::try_from(version) else {
            return Ok(Vec::new());
        };
        // By role in the order `FileRole::ALL` names them, then the oldest first.
        let sql = format!(
            "select {FILE_COLUMNS} from design_files \
             where workspace_id = $1 and design_id = $2 and version = $3 \
             order by array_position(array['step', 'glb', 'image', 'drawing', 'flat_pattern', \
             'source'], role), created_at, id"
        );
        let rows: Vec<FileRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(design)
            .bind(version)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list design files"))?;
        rows.into_iter().map(FileRecord::into_row).collect()
    }

    async fn insert_work_order(&mut self, row: &WorkOrderRow) -> Result<(), AppError> {
        if !work_order_row_valid(row) {
            return Err(invalid());
        }
        sqlx::query(
            "insert into design_work_orders (workspace_id, design_id, version, number, \
             quantity, due_date, note, manual_approval, sent_by, sent_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.design_id)
        .bind(int(row.version)?)
        .bind(&row.number)
        .bind(int(row.quantity)?)
        .bind(row.due_date)
        .bind(&row.note)
        .bind(
            row.manual_approval
                .as_ref()
                .map(|a| encode(a, "design manual approval"))
                .transpose()?,
        )
        .bind(encode(&row.sent_by, "design work order actor")?)
        .bind(row.sent_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "create design work order"))?;
        Ok(())
    }

    async fn work_orders(&mut self, design: Uuid) -> Result<Vec<WorkOrderRow>, AppError> {
        let sql = format!(
            "select {ORDER_COLUMNS} from design_work_orders \
             where workspace_id = $1 and design_id = $2 order by version desc"
        );
        let rows: Vec<OrderRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(design)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list design work orders"))?;
        rows.into_iter().map(OrderRecord::into_row).collect()
    }

    async fn kept(&mut self, ids: &[FileId]) -> Result<Vec<FileId>, AppError> {
        let ids: Vec<Uuid> = ids.iter().map(|f| f.0).collect();
        let found: Vec<Uuid> = sqlx::query_scalar(
            "select id from design_files where workspace_id = $1 and id = any($2) order by id",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(ids)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list kept design files"))?;
        Ok(found.into_iter().map(FileId).collect())
    }
}

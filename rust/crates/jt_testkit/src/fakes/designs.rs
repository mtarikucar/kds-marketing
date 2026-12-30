//! The in-memory design module, with the constraints migration `0067_designs` enforces: a part's
//! key is unique in its workspace, a version belongs to a part of the bundle's workspace, a file
//! and a work order to a version of it, a version is sent at most once, and a row keeps the rules
//! of `jt_app::ports::designs`. Locks are not modelled: races are tested on PostgreSQL.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::designs::{
    DesignFileRow, DesignRepo, DesignRow, DesignVersionRow, FileRole, VersionSummary, WorkOrderRow,
    design_row_valid, file_row_valid, version_row_valid, work_order_row_valid,
};
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::state::{MemBundle, MemState, unique};
use super::tenant::MemTenant;

/// The design module's rows, each with its workspace.
#[derive(Clone, Debug, Default)]
pub struct MemDesigns {
    pub designs: Vec<(WorkspaceId, DesignRow)>,
    pub versions: Vec<(WorkspaceId, DesignVersionRow)>,
    pub files: Vec<(WorkspaceId, DesignFileRow)>,
    pub work_orders: Vec<(WorkspaceId, WorkOrderRow)>,
}

fn invalid() -> AppError {
    AppError::internal("invalid design row")
}

fn dangling() -> AppError {
    AppError::internal("a design row references a row that does not exist")
}

impl MemTenant {
    fn design_rows(&self) -> impl Iterator<Item = &DesignRow> {
        let ws = self.ws;
        self.state()
            .designs
            .designs
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }

    fn design_versions(&self, design: Uuid) -> impl Iterator<Item = &DesignVersionRow> {
        let ws = self.ws;
        self.state()
            .designs
            .versions
            .iter()
            .filter(move |(w, r)| *w == ws && r.design_id == design)
            .map(|(_, r)| r)
    }

    fn design_files(&self) -> impl Iterator<Item = &DesignFileRow> {
        let ws = self.ws;
        self.state()
            .designs
            .files
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }

    fn design_orders(&self, design: Uuid) -> impl Iterator<Item = &WorkOrderRow> {
        let ws = self.ws;
        self.state()
            .designs
            .work_orders
            .iter()
            .filter(move |(w, r)| *w == ws && r.design_id == design)
            .map(|(_, r)| r)
    }

    fn design_has_version(&self, design: Uuid, version: u32) -> bool {
        self.design_versions(design).any(|v| v.version == version)
    }
}

#[async_trait]
impl DesignRepo for MemTenant {
    async fn list(
        &mut self,
        limit: u32,
        after: Option<(OffsetDateTime, Uuid)>,
    ) -> Result<Vec<DesignRow>, AppError> {
        let mut rows: Vec<DesignRow> = self.design_rows().cloned().collect();
        rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
        rows.retain(|r| {
            after.is_none_or(|(at, id)| r.updated_at < at || (r.updated_at == at && r.id > id))
        });
        rows.truncate(limit as usize);
        Ok(rows)
    }

    async fn find_by_key(&mut self, key: &str) -> Result<Option<DesignRow>, AppError> {
        Ok(self.design_rows().find(|d| d.key == key).cloned())
    }

    async fn lock_by_key(&mut self, key: &str) -> Result<Option<DesignRow>, AppError> {
        self.find_by_key(key).await
    }

    async fn insert(&mut self, row: &DesignRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !design_row_valid(&row) {
                return Err(invalid());
            }
            unique(
                !t.design_rows().any(|d| d.key == row.key)
                    && !t
                        .state()
                        .designs
                        .designs
                        .iter()
                        .any(|(_, d)| d.id == row.id),
                "create design: the value is already taken",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.designs.designs.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn save(&mut self, row: &DesignRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !design_row_valid(&row) {
                return Err(invalid());
            }
            if !t.design_rows().any(|d| d.id == row.id) {
                return Err(AppError::not_found("no such design"));
            }
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                for (w, d) in s.designs.designs.iter_mut() {
                    if *w == ws && d.id == row.id {
                        // A save leaves the key and the creation time as they were.
                        *d = DesignRow {
                            key: d.key.clone(),
                            created_at: d.created_at,
                            ..row.clone()
                        };
                    }
                }
            });
            Ok(())
        })
    }

    async fn insert_version(&mut self, row: &DesignVersionRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !version_row_valid(&row) {
                return Err(invalid());
            }
            if !t.design_rows().any(|d| d.id == row.design_id) {
                return Err(dangling());
            }
            unique(
                !t.design_has_version(row.design_id, row.version),
                "create design version: the value is already taken",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.designs.versions.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn save_version(&mut self, row: &DesignVersionRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !version_row_valid(&row) {
                return Err(invalid());
            }
            if !t.design_has_version(row.design_id, row.version) {
                return Err(AppError::not_found("no such version of the design"));
            }
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                for (w, v) in s.designs.versions.iter_mut() {
                    if *w == ws && v.design_id == row.design_id && v.version == row.version {
                        v.record = row.record.clone();
                        v.open_items = row.open_items.clone();
                        v.checked_at = row.checked_at;
                    }
                }
            });
            Ok(())
        })
    }

    async fn version(
        &mut self,
        design: Uuid,
        version: u32,
    ) -> Result<Option<DesignVersionRow>, AppError> {
        Ok(self
            .design_versions(design)
            .find(|v| v.version == version)
            .cloned())
    }

    async fn versions(&mut self, design: Uuid) -> Result<Vec<VersionSummary>, AppError> {
        let mut rows: Vec<VersionSummary> = self
            .design_versions(design)
            .map(|v| VersionSummary {
                version: v.version,
                note: v.note.clone(),
                created_at: v.created_at,
            })
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.version));
        Ok(rows)
    }

    async fn insert_file(&mut self, row: &DesignFileRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !file_row_valid(&row) {
                return Err(invalid());
            }
            if !t.design_has_version(row.design_id, row.version) {
                return Err(dangling());
            }
            unique(
                !t.state().designs.files.iter().any(|(_, f)| f.id == row.id),
                "record design file: the value is already taken",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.designs.files.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn delete_file(&mut self, id: FileId) -> Result<bool, AppError> {
        let found = self.design_files().any(|f| f.id == id);
        let ws = self.ws;
        self.tx.write(move |s: &mut MemState| {
            s.designs.files.retain(|(w, f)| !(*w == ws && f.id == id));
        });
        Ok(found)
    }

    async fn file(&mut self, id: FileId) -> Result<Option<DesignFileRow>, AppError> {
        Ok(self.design_files().find(|f| f.id == id).cloned())
    }

    async fn files(&mut self, design: Uuid, version: u32) -> Result<Vec<DesignFileRow>, AppError> {
        let mut rows: Vec<DesignFileRow> = self
            .design_files()
            .filter(|f| f.design_id == design && f.version == version)
            .cloned()
            .collect();
        let rank = |r: FileRole| FileRole::ALL.iter().position(|x| *x == r);
        rows.sort_by(|a, b| {
            rank(a.role)
                .cmp(&rank(b.role))
                .then(a.created_at.cmp(&b.created_at))
                .then(a.id.cmp(&b.id))
        });
        Ok(rows)
    }

    async fn insert_work_order(&mut self, row: &WorkOrderRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !work_order_row_valid(&row) {
                return Err(invalid());
            }
            if !t.design_has_version(row.design_id, row.version) {
                return Err(dangling());
            }
            let ws = t.ws;
            unique(
                !t.design_orders(row.design_id)
                    .any(|o| o.version == row.version)
                    && !t
                        .state()
                        .designs
                        .work_orders
                        .iter()
                        .any(|(w, o)| *w == ws && o.number == row.number),
                "create design work order: the value is already taken",
            )?;
            t.tx.write(move |s: &mut MemState| s.designs.work_orders.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn work_orders(&mut self, design: Uuid) -> Result<Vec<WorkOrderRow>, AppError> {
        let mut rows: Vec<WorkOrderRow> = self.design_orders(design).cloned().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.version));
        Ok(rows)
    }

    async fn kept(&mut self, ids: &[FileId]) -> Result<Vec<FileId>, AppError> {
        let mut found: Vec<FileId> = self
            .design_files()
            .map(|f| f.id)
            .filter(|f| ids.contains(f))
            .collect();
        found.sort();
        found.dedup();
        Ok(found)
    }
}

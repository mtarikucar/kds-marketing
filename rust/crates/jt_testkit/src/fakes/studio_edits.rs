//! The in-memory edit documents and their log, with the constraints migration
//! `0058_content_studio` enforces: a document names an area of the bundle's workspace, one per
//! area, at a revision that follows the stored one by one, of the kind it was stored with,
//! within its size; a log row names a document of the workspace, once per revision, and changes
//! only by a redaction. Times are kept to the microsecond, as PostgreSQL keeps them. Locks are
//! not modelled: races are tested on PostgreSQL.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::studio_edits::{
    EditLogRow, EditRecord, MAX_EDIT_LOG_PAGE, MAX_EDITS_READ, MAX_STORED_EDIT_BYTES,
    StudioEditRepo, edit_log_row_valid,
};
use jt_studio::EditId;
use jt_tenancy::WorkspaceId;
use time::OffsetDateTime;
use uuid::Uuid;

/// `at` to the microsecond, as a `timestamptz` keeps it.
pub(super) fn micros(at: OffsetDateTime) -> OffsetDateTime {
    at.replace_nanosecond(at.nanosecond() / 1_000 * 1_000)
        .unwrap_or(at)
}

use super::state::{MemBundle, MemState, unique};
use super::tenant::MemTenant;

/// The content studio's tables (`0058_content_studio`), each row with its workspace.
#[derive(Clone, Debug, Default)]
pub struct MemStudioStore {
    pub edits: Vec<(WorkspaceId, EditRecord)>,
    pub edit_log: Vec<(WorkspaceId, EditLogRow)>,
    pub runs: Vec<(WorkspaceId, jt_app::ports::studio_runs::RunRow)>,
    pub models: Vec<(WorkspaceId, jt_app::ports::studio_models::ModelRow)>,
    pub model_settings: Vec<(
        WorkspaceId,
        jt_app::ports::studio_models::ModelSettingsRecord,
    )>,
}

impl MemTenant {
    pub(super) fn studio_store(&self) -> &MemStudioStore {
        &self.state().studio_store
    }

    fn edit_rows(&self) -> impl Iterator<Item = &EditRecord> {
        let ws = self.ws;
        self.studio_store()
            .edits
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }

    fn log_rows(&self) -> impl Iterator<Item = &EditLogRow> {
        let ws = self.ws;
        self.studio_store()
            .edit_log
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }

    /// Whether the bundle's workspace holds area `project_id`, as the composite foreign keys
    /// to `studio_production_projects` check.
    pub(super) fn holds_area(&self, project_id: Uuid) -> bool {
        self.state()
            .production_projects
            .iter()
            .any(|p| p.workspace_id == self.ws && p.id == project_id)
    }
}

#[async_trait]
impl StudioEditRepo for MemTenant {
    async fn edit(&mut self, id: EditId) -> Result<Option<EditRecord>, AppError> {
        Ok(self.edit_rows().find(|r| r.id == id).cloned())
    }

    async fn lock_edit(&mut self, id: EditId) -> Result<Option<EditRecord>, AppError> {
        Ok(self.edit_rows().find(|r| r.id == id).cloned())
    }

    async fn edit_of_area(&mut self, project_id: Uuid) -> Result<Option<EditRecord>, AppError> {
        self.tx.count_studio_read();
        Ok(self
            .edit_rows()
            .find(|r| r.project_id == project_id)
            .cloned())
    }

    async fn edits_of_areas(&mut self, projects: &[Uuid]) -> Result<Vec<EditRecord>, AppError> {
        self.tx.count_studio_read();
        if projects.len() > MAX_EDITS_READ {
            return Err(AppError::internal(
                "too many areas for one read of edit documents",
            ));
        }
        let mut rows: Vec<EditRecord> = self
            .edit_rows()
            .filter(|r| projects.contains(&r.project_id))
            .cloned()
            .collect();
        rows.sort_by_key(|r| r.id);
        Ok(rows)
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
        let mut rows: Vec<(Uuid, EditId, usize)> = self
            .edit_rows()
            .filter(|r| projects.contains(&r.project_id))
            .map(|r| {
                let n = r
                    .document
                    .overrides
                    .iter()
                    .filter(|o| o.state == jt_studio::edit::OverrideState::Conflict)
                    .count();
                (r.project_id, r.id, n)
            })
            .collect();
        rows.sort_by_key(|r| r.1);
        Ok(rows)
    }

    async fn save_edit(
        &mut self,
        record: &EditRecord,
        expected: Option<u64>,
    ) -> Result<(), AppError> {
        let record = EditRecord {
            created_at: micros(record.created_at),
            updated_at: micros(record.updated_at),
            ..record.clone()
        };
        self.call(|t| {
            let doc = &record.document;
            if doc.revision != expected.unwrap_or(0).saturating_add(1) {
                return Err(AppError::conflict("edit document revision changed"));
            }
            let size = serde_json::to_string(doc).map_or(usize::MAX, |s| s.len());
            if size > MAX_STORED_EDIT_BYTES {
                return Err(AppError::internal("invalid edit document row"));
            }
            let ws = t.ws;
            match expected {
                None => {
                    if !t.holds_area(record.project_id) {
                        return Err(AppError::internal(
                            "studio_edits references a row that does not exist",
                        ));
                    }
                    unique(
                        !t.edit_rows()
                            .any(|r| r.id == record.id || r.project_id == record.project_id),
                        "edit document already stored",
                    )?;
                    t.tx.write(move |s: &mut MemState| {
                        s.studio_store.edits.push((ws, record.clone()))
                    });
                }
                Some(expected) => {
                    let Some(old) = t.edit_rows().find(|r| r.id == record.id).cloned() else {
                        return Err(AppError::conflict("edit document revision changed"));
                    };
                    if old.document.revision != expected || old.document.kind != doc.kind {
                        return Err(AppError::conflict("edit document revision or kind changed"));
                    }
                    t.tx.write(move |s: &mut MemState| {
                        for (w, r) in s.studio_store.edits.iter_mut() {
                            if *w == ws && r.id == record.id {
                                // Its area and creation time stay as they were.
                                *r = EditRecord {
                                    project_id: old.project_id,
                                    created_at: old.created_at,
                                    ..record.clone()
                                };
                            }
                        }
                    });
                }
            }
            Ok(())
        })
    }

    async fn append_edit_log(&mut self, row: &EditLogRow) -> Result<(), AppError> {
        let row = EditLogRow {
            at: micros(row.at),
            redacted_at: None,
            ..row.clone()
        };
        self.call(|t| {
            if !edit_log_row_valid(&row) {
                return Err(AppError::internal("invalid studio_edit_log row"));
            }
            if !t.edit_rows().any(|r| r.id == row.edit_id) {
                return Err(AppError::internal(
                    "studio_edit_log references a row that does not exist",
                ));
            }
            unique(
                !t.log_rows()
                    .any(|r| r.edit_id == row.edit_id && r.revision == row.revision),
                "edit log revision already written",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.studio_store.edit_log.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn edit_log_row(
        &mut self,
        edit_id: EditId,
        revision: u64,
    ) -> Result<Option<EditLogRow>, AppError> {
        Ok(self
            .log_rows()
            .find(|r| r.edit_id == edit_id && r.revision == revision)
            .cloned())
    }

    async fn edit_log(
        &mut self,
        edit_id: EditId,
        before: Option<u64>,
        limit: u32,
    ) -> Result<Vec<EditLogRow>, AppError> {
        let mut rows: Vec<EditLogRow> = self
            .log_rows()
            .filter(|r| r.edit_id == edit_id && before.is_none_or(|b| r.revision < b))
            .cloned()
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.revision));
        rows.truncate(limit.min(MAX_EDIT_LOG_PAGE) as usize);
        Ok(rows)
    }

    async fn redact_edit_log(
        &mut self,
        edit_id: EditId,
        at: OffsetDateTime,
    ) -> Result<u64, AppError> {
        self.call(|t| {
            let ws = t.ws;
            let count = t
                .log_rows()
                .filter(|r| r.edit_id == edit_id && r.redacted_at.is_none())
                .count() as u64;
            let at = micros(at);
            t.tx.write(move |s: &mut MemState| {
                for (w, r) in s.studio_store.edit_log.iter_mut() {
                    if *w == ws && r.edit_id == edit_id && r.redacted_at.is_none() {
                        r.commands = jt_studio::edit::redact_commands(&r.commands);
                        r.redacted_at = Some(at);
                    }
                }
            });
            Ok(count)
        })
    }
}

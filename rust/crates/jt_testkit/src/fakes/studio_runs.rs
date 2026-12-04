//! The in-memory runs, with the constraints migration `0058_content_studio` enforces: a run keeps
//! the rules of `jt_app::ports::studio_runs` (`run_row_valid`), names an area of the bundle's
//! workspace, and holds an id and a request key no other run of the workspace holds; a finished
//! run changes only by a redaction (the trigger `studio_runs_finished_fixed`). Times are kept to
//! the microsecond, as PostgreSQL keeps them.

use std::collections::BTreeMap;

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::studio_runs::{
    CostBasis, MAX_RUN_PAGE, RunRow, RunTotal, StudioRunRepo, run_row_valid,
};
use jt_studio::StudioRunId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::state::{MemBundle, MemState, unique};
use super::studio_edits::micros;
use super::tenant::MemTenant;

impl MemTenant {
    fn run_rows(&self) -> impl Iterator<Item = &RunRow> {
        let ws = self.ws;
        self.studio_store()
            .runs
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }
}

/// `row` as the table keeps it: its times to the microsecond.
fn stored(row: &RunRow) -> RunRow {
    RunRow {
        started_at: micros(row.started_at),
        finished_at: row.finished_at.map(micros),
        ..row.clone()
    }
}

#[async_trait]
impl StudioRunRepo for MemTenant {
    async fn insert_run(&mut self, row: &RunRow) -> Result<(), AppError> {
        let row = RunRow {
            redacted_at: None,
            ..stored(row)
        };
        self.call(|t| {
            if !run_row_valid(&row) {
                return Err(AppError::internal("invalid studio run row"));
            }
            if !t.holds_area(row.project_id) {
                return Err(AppError::internal(
                    "studio_runs references a row that does not exist",
                ));
            }
            unique(
                !t.run_rows()
                    .any(|r| r.id == row.id || r.request_key == row.request_key),
                "studio run id or request key is already taken",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.studio_store.runs.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn run(&mut self, id: StudioRunId) -> Result<Option<RunRow>, AppError> {
        Ok(self.run_rows().find(|r| r.id == id).cloned())
    }

    async fn run_by_request_key(&mut self, request_key: &str) -> Result<Option<RunRow>, AppError> {
        Ok(self
            .run_rows()
            .find(|r| r.request_key == request_key)
            .cloned())
    }

    async fn finish_run(&mut self, row: &RunRow, expected_revision: u64) -> Result<(), AppError> {
        let row = stored(row);
        self.call(|t| {
            if !run_row_valid(&row) || !row.status.finished() {
                return Err(AppError::internal("invalid studio run row"));
            }
            let Some(old) = t.run_rows().find(|r| r.id == row.id).cloned() else {
                return Err(AppError::not_found("no such studio run"));
            };
            if old.status.finished()
                || old.revision != expected_revision
                || row.revision != expected_revision.saturating_add(1)
            {
                return Err(AppError::conflict("studio run changed"));
            }
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                for (w, r) in s.studio_store.runs.iter_mut() {
                    if *w == ws && r.id == row.id {
                        // What a finish leaves as it was.
                        *r = RunRow {
                            project_id: old.project_id,
                            node: old.node,
                            aspect: old.aspect,
                            step: old.step,
                            actor: old.actor,
                            agent_connection_id: old.agent_connection_id,
                            api_key_id: old.api_key_id,
                            user_id: old.user_id,
                            request_key: old.request_key.clone(),
                            started_at: old.started_at,
                            redacted_at: old.redacted_at,
                            // A run redacted while it ran stays redacted.
                            prompt: row.prompt.clone().filter(|_| old.redacted_at.is_none()),
                            params: row.params.clone().filter(|_| old.redacted_at.is_none()),
                            summary: row.summary.clone().filter(|_| old.redacted_at.is_none()),
                            ..row.clone()
                        };
                    }
                }
            });
            Ok(())
        })
    }

    async fn runs_of_area(
        &mut self,
        project_id: Uuid,
        limit: u32,
    ) -> Result<Vec<RunRow>, AppError> {
        self.tx.count_studio_read();
        let mut rows: Vec<RunRow> = self
            .run_rows()
            .filter(|r| r.project_id == project_id)
            .cloned()
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse((r.started_at, r.id)));
        rows.truncate(limit.min(MAX_RUN_PAGE) as usize);
        Ok(rows)
    }

    async fn run_totals(&mut self, project_id: Uuid) -> Result<Vec<RunTotal>, AppError> {
        let mut sums: BTreeMap<(&'static str, String), (u64, bool)> = BTreeMap::new();
        for r in self.run_rows().filter(|r| r.project_id == project_id) {
            if let Some(c) = &r.cost {
                let sum = sums
                    .entry((r.node.key(), c.currency.clone()))
                    .or_insert((0, false));
                // Capped as the adapter caps it at the largest bigint.
                sum.0 = sum.0.saturating_add(c.amount_minor).min(i64::MAX as u64);
                sum.1 |= c.basis == CostBasis::Estimated;
            }
        }
        Ok(sums
            .into_iter()
            .map(|((node, currency), (amount_minor, estimated))| RunTotal {
                node: jt_studio::edit::NodeKey::parse(node).expect("a stored node key"),
                currency,
                amount_minor,
                estimated,
            })
            .collect())
    }

    async fn redact_runs(&mut self, project_id: Uuid, at: OffsetDateTime) -> Result<u64, AppError> {
        self.call(|t| {
            let ws = t.ws;
            let count = t
                .run_rows()
                .filter(|r| r.project_id == project_id && r.redacted_at.is_none())
                .count() as u64;
            let at = micros(at);
            t.tx.write(move |s: &mut MemState| {
                for (w, r) in s.studio_store.runs.iter_mut() {
                    if *w == ws && r.project_id == project_id && r.redacted_at.is_none() {
                        r.prompt = None;
                        r.params = None;
                        r.summary = None;
                        r.redacted_at = Some(at);
                    }
                }
            });
            Ok(count)
        })
    }

    async fn referenced_files(
        &mut self,
        ids: &[jt_studio::FileId],
    ) -> Result<Vec<jt_studio::FileId>, AppError> {
        let mut out = Vec::new();
        for id in ids {
            if self.run_rows().any(|r| r.inputs.file_ids.contains(id)) && !out.contains(id) {
                out.push(*id);
            }
        }
        Ok(out)
    }
}

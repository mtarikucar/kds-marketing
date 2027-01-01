//! The in-memory bundle keeps no rows by table, so it takes and puts back nothing
//! (`ports::snapshots`): that is tried against the database (`jt_pg/tests/records.rs`).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::snapshots::{Rows, Snapshot, SnapshotRepo, TakenFor, Written};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::tenant::MemTenant;

#[async_trait]
impl SnapshotRepo for MemTenant {
    async fn insert(&mut self, _: &Snapshot, _: &Rows) -> Result<(), AppError> {
        Ok(())
    }
    async fn get(&mut self, _: Uuid) -> Result<Option<(Snapshot, Rows)>, AppError> {
        Ok(None)
    }
    async fn list(&mut self, _: Option<&str>) -> Result<Vec<Snapshot>, AppError> {
        Ok(vec![])
    }
    async fn expire(&mut self, _: OffsetDateTime) -> Result<u64, AppError> {
        Ok(0)
    }
    async fn seen(&mut self, _: Uuid, _: OffsetDateTime) -> Result<(), AppError> {
        Ok(())
    }
    async fn keep_newest(&mut self, _: &str, _: TakenFor, _: u32) -> Result<(), AppError> {
        Ok(())
    }
    async fn forget(&mut self, _: &str, _: &'static str, _: Uuid) -> Result<(), AppError> {
        Ok(())
    }
    async fn hold(&mut self, _: &'static str) -> Result<(), AppError> {
        Ok(())
    }
    async fn columns(&mut self, _: &'static str) -> Result<Vec<String>, AppError> {
        Ok(vec![])
    }
    async fn count(&mut self, _: &'static str) -> Result<u64, AppError> {
        Ok(0)
    }
    async fn rows(&mut self, _: &'static str, _: u64, _: u64) -> Result<Vec<Value>, AppError> {
        Ok(vec![])
    }
    async fn under_keys_of(
        &mut self,
        _: &'static str,
        rows: &[Value],
    ) -> Result<Vec<Option<Value>>, AppError> {
        Ok(vec![None; rows.len()])
    }
    async fn write(
        &mut self,
        _: &'static str,
        rows: &[Value],
        _: bool,
    ) -> Result<Vec<Written>, AppError> {
        Ok(vec![Written::Refused; rows.len()])
    }
}

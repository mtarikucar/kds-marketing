//! One module's records taken as they are, and put back (`usecases::records`, migration
//! `0108_module_snapshots`).
//!
//! The rows of any tenant table are read and written here by the table's name, as the database's
//! own JSON of a row without its workspace. Which table belongs to which module, and what may be
//! put back, is said once, in `usecases::records::TABLES`: every name given here comes from there.
//!
//! Contracts every adapter keeps:
//! - Only the bundle's own workspace is read and written.
//! - A table's rows come in the order of its key, the same every time.
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use jt_ledger::Actor;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// Why a state was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakenFor {
    Asked,
    /// Every night, where something changed since the last one.
    Nightly,
    /// Just before records were put back, so that it can be undone.
    BeforePutBack,
}

impl TakenFor {
    /// The stored key, also what serde writes.
    pub fn key(self) -> &'static str {
        match self {
            Self::Asked => "asked",
            Self::Nightly => "nightly",
            Self::BeforePutBack => "before_put_back",
        }
    }
}

/// A module's state kept here, without its rows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: Uuid,
    pub module_id: String,
    pub cause: TakenFor,
    pub taken_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub taken_at: OffsetDateTime,
    /// When it is deleted.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    /// When the module was last seen to stand as this says.
    #[serde(with = "time::serde::rfc3339")]
    pub seen_at: OffsetDateTime,
    pub rows: u64,
    /// Equal for two states with the same rows.
    #[serde(skip_serializing, default)]
    pub digest: String,
}

/// A table's rows, by the table's name.
pub type Rows = Map<String, Value>;

/// What became of one row that was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    Yes,
    /// It names a record that is gone.
    NeedsAnother,
    /// Another record has taken its name or place since.
    PlaceTaken,
    /// The table's own rules refused it.
    Refused,
}

#[async_trait]
pub trait SnapshotRepo: Send + Sync {
    async fn insert(&mut self, snapshot: &Snapshot, rows: &Rows) -> Result<(), AppError>;
    async fn get(&mut self, id: Uuid) -> Result<Option<(Snapshot, Rows)>, AppError>;
    /// The newest first; those of `module` alone when one is given.
    async fn list(&mut self, module: Option<&str>) -> Result<Vec<Snapshot>, AppError>;
    /// Deletes those whose time is over and answers how many.
    async fn expire(&mut self, now: OffsetDateTime) -> Result<u64, AppError>;
    /// Snapshot `id` was found to be how its module still stands.
    async fn seen(&mut self, id: Uuid, now: OffsetDateTime) -> Result<(), AppError>;
    /// Deletes what was taken of `module` for `cause`, but for the newest `keep`.
    async fn keep_newest(
        &mut self,
        module: &str,
        cause: TakenFor,
        keep: u32,
    ) -> Result<(), AppError>;
    /// Takes the row `id` of `table` out of every snapshot of `module`: it was erased.
    async fn forget(&mut self, module: &str, table: &'static str, id: Uuid)
    -> Result<(), AppError>;
    /// Keeps the rows of `table` from changing until this bundle ends.
    async fn hold(&mut self, table: &'static str) -> Result<(), AppError>;
    /// The names a row of `table` has now, without the workspace.
    async fn columns(&mut self, table: &'static str) -> Result<Vec<String>, AppError>;
    async fn count(&mut self, table: &'static str) -> Result<u64, AppError>;
    /// At most `limit` rows of `table`, after the first `after`.
    async fn rows(
        &mut self,
        table: &'static str,
        after: u64,
        limit: u64,
    ) -> Result<Vec<Value>, AppError>;
    /// What stands now under the key of each of `rows`, in their order; `None`: nothing does.
    async fn under_keys_of(
        &mut self,
        table: &'static str,
        rows: &[Value],
    ) -> Result<Vec<Option<Value>>, AppError>;
    /// Writes each of `rows` as it is, and says what became of it. `over`: in place of what stands
    /// under its key; otherwise a key that is there is [`Written::PlaceTaken`]. A column the table
    /// has gained keeps its value, or takes its default. A row that is not written leaves the
    /// bundle usable.
    async fn write(
        &mut self,
        table: &'static str,
        rows: &[Value],
        over: bool,
    ) -> Result<Vec<Written>, AppError>;
}

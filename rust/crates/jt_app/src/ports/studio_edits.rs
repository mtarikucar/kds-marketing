//! The content studio's edit documents (design 2026-11-29 "İçerik üretim stüdyosu" §4,
//! `0058_content_studio`): one per production area (`studio_edits`), and the append-only log of
//! their revisions (`studio_edit_log`). The document and its rules are the domain's
//! (`jt_studio::edit`); this port stores it whole, its revision, kind and base number mirrored in
//! columns, as areas are stored (`0031`).
//!
//! Contracts every adapter keeps:
//! - An area holds at most one document: saving a second one for it is `CONFLICT`; a document
//!   naming an area the workspace does not hold is `INTERNAL`.
//! - [`StudioEditRepo::save_edit`] writes the record at its document's revision, which must follow
//!   `expected` by one (`None`: a new document, at revision 1); anything else, or a document
//!   changed meanwhile, or one whose kind differs from the stored one's, is `CONFLICT` and writes
//!   nothing. Its project, kind and creation time never change.
//! - The document's canonical JSON is at most [`MAX_STORED_EDIT_BYTES`] (the domain keeps it
//!   below, `jt_studio::edit::MAX_STORED_EDIT_BYTES`); a larger one is `INTERNAL`.
//! - A log row is written once per document and revision and never deleted: a second row for a
//!   revision is `CONFLICT`; one naming no document of the workspace is `INTERNAL`. Its one
//!   change is a person's erasure ([`StudioEditRepo::redact_edit_log`]); the table's trigger
//!   refuses every other update and every delete.
//! - The repositories never read a clock: every time comes from the caller.
//! - Times are kept to the microsecond (PostgreSQL's): a fake truncates what it stores.

use std::collections::BTreeMap;

use async_trait::async_trait;
use jt_studio::EditId;
use jt_studio::edit::{EditActor, EditDocument};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// The largest stored document, in bytes of its JSON (`studio_edits.data`).
pub const MAX_STORED_EDIT_BYTES: usize = 393_216;
/// The most log rows one read ([`StudioEditRepo::edit_log`]) returns.
pub const MAX_EDIT_LOG_PAGE: u32 = 200;
/// The most documents one read ([`StudioEditRepo::edits_of_areas`]) is asked for.
pub const MAX_EDITS_READ: usize = 500;

/// One production's edit document (`studio_edits`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditRecord {
    pub id: EditId,
    /// The production area it belongs to.
    pub project_id: Uuid,
    pub document: EditDocument,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// One revision of a document (`studio_edit_log`, §4.9): who wrote it, what it did, the base
/// number and the per-render fingerprints after it, and the merged length a cut of it must
/// have (§5.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditLogRow {
    pub edit_id: EditId,
    pub revision: u64,
    pub actor: EditActor,
    /// The commands of the call, or a plan's whole base (`jt_studio::edit::Command`), as JSON;
    /// a bookkeeping revision (a render, a proxy registered) holds one op of its own
    /// (`render_add`), which is no command and which a replay of the log passes over.
    pub commands: Vec<Value>,
    pub base_number: u32,
    /// By render key (`jt_studio::edit::Merged::fingerprints`).
    pub fingerprints: BTreeMap<String, String>,
    /// The merged video's length after it, in milliseconds (0 for photos).
    pub duration_ms: u64,
    pub at: OffsetDateTime,
    /// When a person's erasure took the texts out of its commands
    /// ([`StudioEditRepo::redact_edit_log`]); a write of a new row leaves it unset, whatever
    /// the row says.
    pub redacted_at: Option<OffsetDateTime>,
}

/// Whether `row` keeps the rules of the log's checks (the adapters refuse one that does not).
pub fn edit_log_row_valid(row: &EditLogRow) -> bool {
    row.revision > 0
        && i64::try_from(row.revision).is_ok()
        && i64::try_from(row.duration_ms).is_ok()
        && !row.commands.is_empty()
        && row.commands.len() <= jt_studio::edit::MAX_COMMANDS
}

#[async_trait]
pub trait StudioEditRepo: Send + Sync {
    async fn edit(&mut self, id: EditId) -> Result<Option<EditRecord>, AppError>;
    /// [`StudioEditRepo::edit`], with the row locked until the bundle ends.
    async fn lock_edit(&mut self, id: EditId) -> Result<Option<EditRecord>, AppError>;
    /// The document of the area `project_id`, when it has one.
    async fn edit_of_area(&mut self, project_id: Uuid) -> Result<Option<EditRecord>, AppError>;
    /// The documents of `projects` (at most [`MAX_EDITS_READ`]), by id, in one read: what a list
    /// of areas needs of them.
    async fn edits_of_areas(&mut self, projects: &[Uuid]) -> Result<Vec<EditRecord>, AppError>;
    /// For each of `projects` (at most [`MAX_EDITS_READ`]) with a document: its id and how many
    /// of the person's changes it holds in conflict, as stored (`overrides[].state =
    /// "conflict"`), with no document decoded: what a list of areas counts.
    async fn conflict_counts(
        &mut self,
        projects: &[Uuid],
    ) -> Result<Vec<(Uuid, EditId, usize)>, AppError>;
    /// Stores `record` at its document's revision, which follows `expected` (see the module
    /// docs).
    async fn save_edit(
        &mut self,
        record: &EditRecord,
        expected: Option<u64>,
    ) -> Result<(), AppError>;
    /// Appends one revision's row (see the module docs).
    async fn append_edit_log(&mut self, row: &EditLogRow) -> Result<(), AppError>;
    /// The row of revision `revision` of document `edit_id`.
    async fn edit_log_row(
        &mut self,
        edit_id: EditId,
        revision: u64,
    ) -> Result<Option<EditLogRow>, AppError>;
    /// At most `limit` (capped at [`MAX_EDIT_LOG_PAGE`]) rows of document `edit_id`, newest
    /// first, before revision `before` (exclusive) when given.
    async fn edit_log(
        &mut self,
        edit_id: EditId,
        before: Option<u64>,
        limit: u32,
    ) -> Result<Vec<EditLogRow>, AppError>;
    /// A person's erasure (§4.9): takes every written text out of the commands of each row of
    /// document `edit_id` not redacted yet (`jt_studio::edit::redact_commands`), stamping
    /// `redacted_at = at`, the one change the log takes. Answers how many rows it redacted; an
    /// unknown document has none.
    async fn redact_edit_log(
        &mut self,
        edit_id: EditId,
        at: OffsetDateTime,
    ) -> Result<u64, AppError>;
}

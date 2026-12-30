//! The design module's persistence (`usecases::design`, migration `0067_designs`): a part an
//! agent built for an engineer ([`DesignRow`]), its versions with their checks
//! ([`DesignVersionRow`]), a version's files ([`DesignFileRow`]) and the work orders sent to the
//! workshop ([`WorkOrderRow`]). A file's bytes live in the file store
//! (`ports::files::FileStore`) under its row's id.
//!
//! Contracts every adapter keeps:
//! - A part is named by its key in its workspace: a second part with a taken key is `CONFLICT`.
//! - A version belongs to a part of the workspace, a file and a work order to a version of it; a
//!   row that names none is `INTERNAL`. A version is sent at most once: a second work order of
//!   one is `CONFLICT`.
//! - A row that breaks [`design_row_valid`], [`version_row_valid`] or [`file_row_valid`] is
//!   `INTERNAL`.
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use jt_ledger::Actor;
use jt_studio::FileId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::error::AppError;

/// The most parts one [`DesignRepo::list`] returns.
pub const MAX_DESIGN_PAGE: u32 = 200;

/// How a part is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Process {
    /// Cut and bent from sheet metal.
    Sheet,
    /// Machined.
    Cnc,
    /// Printed.
    Printing,
    /// No process named: nothing of a workshop is checked by process.
    None,
}

impl Process {
    pub const ALL: [Process; 4] = [
        Process::Sheet,
        Process::Cnc,
        Process::Printing,
        Process::None,
    ];

    /// The stored key (`designs.process`).
    pub fn key(self) -> &'static str {
        match self {
            Process::Sheet => "sheet",
            Process::Cnc => "cnc",
            Process::Printing => "printing",
            Process::None => "none",
        }
    }

    pub fn parse(key: &str) -> Option<Process> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }
}

/// Where a part's latest version stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesignStatus {
    /// Nothing keeps it from the workshop.
    Ready,
    /// A check failed or was not made: it cannot be sent.
    OpenItems,
    /// Its work order was sent.
    Sent,
}

impl DesignStatus {
    pub const ALL: [DesignStatus; 3] = [
        DesignStatus::Ready,
        DesignStatus::OpenItems,
        DesignStatus::Sent,
    ];

    /// The stored key (`designs.status`).
    pub fn key(self) -> &'static str {
        match self {
            DesignStatus::Ready => "ready",
            DesignStatus::OpenItems => "open_items",
            DesignStatus::Sent => "sent",
        }
    }

    pub fn parse(key: &str) -> Option<DesignStatus> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// What a version's file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    /// The STEP model: what the workshop and other CAD programs read.
    Step,
    /// The GLB model the panel shows in three dimensions.
    Glb,
    /// A PNG picture of the part.
    Image,
    /// The engineering drawing, a PDF.
    Drawing,
    /// A sheet part's flat pattern, a DXF.
    FlatPattern,
    /// A source the part is built from: text.
    Source,
}

impl FileRole {
    pub const ALL: [FileRole; 6] = [
        FileRole::Step,
        FileRole::Glb,
        FileRole::Image,
        FileRole::Drawing,
        FileRole::FlatPattern,
        FileRole::Source,
    ];

    /// The stored key (`design_files.role`).
    pub fn key(self) -> &'static str {
        match self {
            FileRole::Step => "step",
            FileRole::Glb => "glb",
            FileRole::Image => "image",
            FileRole::Drawing => "drawing",
            FileRole::FlatPattern => "flat_pattern",
            FileRole::Source => "source",
        }
    }

    pub fn parse(key: &str) -> Option<FileRole> {
        Self::ALL.into_iter().find(|r| r.key() == key)
    }

    /// The type a file of this role is served as (`design_files.mime`).
    pub fn mime(self) -> &'static str {
        match self {
            FileRole::Step => "model/step",
            FileRole::Glb => "model/gltf-binary",
            FileRole::Image => "image/png",
            FileRole::Drawing => "application/pdf",
            FileRole::FlatPattern => "image/vnd.dxf",
            FileRole::Source => "text/plain",
        }
    }
}

/// One part (`designs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignRow {
    pub id: Uuid,
    /// Its name in the workspace: a lowercase letter, then 1 to 63 lowercase letters, digits
    /// and hyphens ([`design_key_valid`]).
    pub key: String,
    /// What people call it: 1 to 120 characters.
    pub name: String,
    /// The request it was built from, in the engineer's words: at most 4000 characters.
    pub request: String,
    pub process: Process,
    /// The material's name: at most 120 characters, blank when none was named.
    pub material: String,
    pub status: DesignStatus,
    /// Its newest version's number, counted from 1.
    pub latest_version: u32,
    /// How many items keep the latest version from the workshop.
    pub open_items: u32,
    /// The latest version's picture, once it was uploaded.
    pub image_file_id: Option<FileId>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// One version of a part (`design_versions`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignVersionRow {
    pub design_id: Uuid,
    pub version: u32,
    /// What changed, in a line: at most 500 characters.
    pub note: String,
    /// The version's record, as `usecases::design::VersionRecord` writes it: a JSON object.
    pub record: Value,
    /// The items that keep it from the workshop, as `usecases::design::OpenItem` writes them: a
    /// JSON array.
    pub open_items: Value,
    /// Who saved it.
    pub created_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When its checks were last written.
    #[serde(with = "time::serde::rfc3339")]
    pub checked_at: OffsetDateTime,
}

/// A version as a part's history lists it ([`DesignRepo::versions`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSummary {
    pub version: u32,
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// One file of a version (`design_files`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFileRow {
    /// The file store's id of the bytes.
    pub id: FileId,
    pub design_id: Uuid,
    pub version: u32,
    pub role: FileRole,
    /// The name it is downloaded under: 1 to 255 characters.
    pub filename: String,
    /// The type it is served as: its role's ([`FileRole::mime`]).
    pub mime: String,
    pub size_bytes: u64,
    /// The bytes' SHA-256 (lowercase hex).
    pub sha256: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Who made the checks no tool can make, and which ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualApproval {
    /// The person's name, as whoever sent the version gave it.
    pub by: String,
    /// The codes of the dimension checks they made.
    pub codes: Vec<String>,
}

/// A version sent to the workshop (`design_work_orders`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkOrderRow {
    pub design_id: Uuid,
    pub version: u32,
    /// The order's number, unique in the workspace.
    pub number: String,
    /// How many to make: 1 to 1 000 000.
    pub quantity: u32,
    /// The day the workshop is asked to finish by: `YYYY-MM-DD`.
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub due_date: Option<Date>,
    /// A note for the workshop: at most 1000 characters.
    pub note: String,
    pub manual_approval: Option<ManualApproval>,
    /// Who sent it.
    pub sent_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub sent_at: OffsetDateTime,
}

/// Whether `key` can name a part: a lowercase letter, then 1 to 63 lowercase letters, digits and
/// hyphens.
pub fn design_key_valid(key: &str) -> bool {
    let bytes = key.as_bytes();
    (2..=64).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// Whether `row` keeps the rules of `designs`' checks (the adapters refuse one that does not).
pub fn design_row_valid(row: &DesignRow) -> bool {
    design_key_valid(&row.key)
        && (1..=120).contains(&row.name.chars().count())
        && row.request.chars().count() <= 4000
        && row.material.chars().count() <= 120
        && row.latest_version >= 1
        && i32::try_from(row.latest_version).is_ok()
        && i32::try_from(row.open_items).is_ok()
        && (row.status == DesignStatus::OpenItems) == (row.open_items > 0)
}

/// Whether `row` keeps the rules of `design_versions`' checks.
pub fn version_row_valid(row: &DesignVersionRow) -> bool {
    row.version >= 1
        && i32::try_from(row.version).is_ok()
        && row.note.chars().count() <= 500
        && row.record.is_object()
        && row.open_items.is_array()
}

/// Whether `row` keeps the rules of `design_files`' checks.
pub fn file_row_valid(row: &DesignFileRow) -> bool {
    (1..=255).contains(&row.filename.chars().count())
        && row.mime == row.role.mime()
        && row.size_bytes > 0
        && i64::try_from(row.size_bytes).is_ok()
        && row.sha256.len() == 64
        && row
            .sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `row` keeps the rules of `design_work_orders`' checks.
pub fn work_order_row_valid(row: &WorkOrderRow) -> bool {
    (1..=96).contains(&row.number.chars().count())
        && (1..=1_000_000).contains(&row.quantity)
        && row.note.chars().count() <= 1000
}

#[async_trait]
pub trait DesignRepo: Send + Sync {
    /// At most `limit` parts, the one changed last first: those that follow the part changed at
    /// `after`'s time with its id, when it is given.
    async fn list(
        &mut self,
        limit: u32,
        after: Option<(OffsetDateTime, Uuid)>,
    ) -> Result<Vec<DesignRow>, AppError>;
    /// The part named `key`.
    async fn find_by_key(&mut self, key: &str) -> Result<Option<DesignRow>, AppError>;
    /// [`DesignRepo::find_by_key`], with the row locked until the bundle ends: what orders the
    /// writes of one part (a new version, its checks, its files, its work order).
    async fn lock_by_key(&mut self, key: &str) -> Result<Option<DesignRow>, AppError>;
    /// Stores a new part. `CONFLICT` when its key or its id is taken.
    async fn insert(&mut self, row: &DesignRow) -> Result<(), AppError>;
    /// Writes part `row.id` as `row` says (its key and its creation time stay). `NOT_FOUND` when
    /// the workspace has no such part.
    async fn save(&mut self, row: &DesignRow) -> Result<(), AppError>;
    /// Stores a new version of a part. `CONFLICT` when the part has that version already.
    async fn insert_version(&mut self, row: &DesignVersionRow) -> Result<(), AppError>;
    /// Writes the record, the open items and the check time of version `row.version` of part
    /// `row.design_id`. `NOT_FOUND` when there is none.
    async fn save_version(&mut self, row: &DesignVersionRow) -> Result<(), AppError>;
    async fn version(
        &mut self,
        design: Uuid,
        version: u32,
    ) -> Result<Option<DesignVersionRow>, AppError>;
    /// A part's versions, the newest first.
    async fn versions(&mut self, design: Uuid) -> Result<Vec<VersionSummary>, AppError>;
    /// Stores a file's row. `CONFLICT` when its id is taken.
    async fn insert_file(&mut self, row: &DesignFileRow) -> Result<(), AppError>;
    /// Removes a file's row; answers whether there was one.
    async fn delete_file(&mut self, id: FileId) -> Result<bool, AppError>;
    async fn file(&mut self, id: FileId) -> Result<Option<DesignFileRow>, AppError>;
    /// A version's files, by role, then the oldest first.
    async fn files(&mut self, design: Uuid, version: u32) -> Result<Vec<DesignFileRow>, AppError>;
    /// Stores a version's work order. `CONFLICT` when the version has one, or the number is taken.
    async fn insert_work_order(&mut self, row: &WorkOrderRow) -> Result<(), AppError>;
    /// A part's work orders, the newest version first.
    async fn work_orders(&mut self, design: Uuid) -> Result<Vec<WorkOrderRow>, AppError>;
    /// The ids among `ids` that are a design file's: the files the store keeps for this module.
    async fn kept(&mut self, ids: &[FileId]) -> Result<Vec<FileId>, AppError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_a_lowercase_letter_then_letters_digits_and_hyphens() {
        for key in ["ab", "motor-braketi", "p1", &format!("a{}", "b".repeat(63))] {
            assert!(design_key_valid(key), "{key}");
        }
        for key in [
            "",
            "a",
            "1a",
            "-a",
            "Motor",
            "motor_braketi",
            "motor braketi",
            "ça",
            &format!("a{}", "b".repeat(64)),
        ] {
            assert!(!design_key_valid(key), "{key}");
        }
    }

    #[test]
    fn every_stored_key_parses_back() {
        for p in Process::ALL {
            assert_eq!(Process::parse(p.key()), Some(p));
        }
        for s in DesignStatus::ALL {
            assert_eq!(DesignStatus::parse(s.key()), Some(s));
        }
        for r in FileRole::ALL {
            assert_eq!(FileRole::parse(r.key()), Some(r));
        }
        assert_eq!(Process::parse("laser"), None);
        assert_eq!(DesignStatus::parse("done"), None);
        assert_eq!(FileRole::parse("stl"), None);
    }
}

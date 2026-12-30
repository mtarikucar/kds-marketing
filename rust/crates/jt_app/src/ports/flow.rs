//! The module graph's shared records (`usecases::flow`, migration `0069_flow_records`): what a
//! module produced, of one of the graph's record kinds ([`FlowRecordRow`]), and a consuming
//! module's mark on one ([`FlowReceiptRow`]). A record does not belong to its producer: a module
//! removed leaves its records where they are.
//!
//! Contracts every adapter keeps:
//! - A record is named by its id, and by its producer's request key: a second record with a taken
//!   id or a taken (producer, request key) is `CONFLICT`.
//! - A receipt belongs to a record of the workspace (else `INTERNAL`); a consumer marks a record
//!   at most once (a second receipt is `CONFLICT`).
//! - A row that breaks [`record_row_valid`] or [`receipt_row_valid`] is `INTERNAL`.
//! - A record waits for a consumer while it has no receipt of that consumer. A module never
//!   waits for its own records.
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use jt_ledger::Actor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// The most records one page holds.
pub const MAX_FLOW_PAGE: u32 = 200;
/// How many of a kind's last records [`FlowRepo::find_about`] looks through.
pub const ABOUT_LAST: u32 = 2_000;
/// The most records one read of a span of time takes ([`FlowRepo::written`]).
pub const MAX_FLOW_SPAN: u32 = 1_000;
/// The most records one record names as its inputs, and one mark covers.
pub const MAX_FLOW_INPUTS: usize = 100;
/// The largest `data` object, as JSON text.
pub const MAX_FLOW_DATA_BYTES: usize = 32_768;

/// A record a module put down (`flow_records`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowRecordRow {
    pub id: Uuid,
    /// One of the graph's record kinds (`usecases::flow::KINDS`).
    pub kind: String,
    /// The producing module's id in the workspace's module registry.
    pub producer: String,
    pub title: String,
    pub summary: String,
    /// Where the record's own object can be opened (a panel path or an https URL), if anywhere.
    pub link: Option<String>,
    /// The kind's own fields, as the producer gave them.
    pub data: Value,
    /// The records this one was made from.
    pub inputs: Vec<Uuid>,
    /// The producer's idempotency key: the same key puts down the same record once.
    pub request_key: String,
    pub created_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// What a consumer did with a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptOutcome {
    /// It took the record into its work.
    Used,
    /// It looked and passed: the record does not wait for it any more.
    Skipped,
}

impl ReceiptOutcome {
    pub const ALL: [ReceiptOutcome; 2] = [ReceiptOutcome::Used, ReceiptOutcome::Skipped];

    /// The stored key (`flow_receipts.outcome`).
    pub fn key(self) -> &'static str {
        match self {
            ReceiptOutcome::Used => "used",
            ReceiptOutcome::Skipped => "skipped",
        }
    }

    pub fn parse(key: &str) -> Option<ReceiptOutcome> {
        Self::ALL.into_iter().find(|o| o.key() == key)
    }
}

/// A consumer's mark on a record (`flow_receipts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowReceiptRow {
    pub record_id: Uuid,
    /// The consuming module's id.
    pub consumer: String,
    pub outcome: ReceiptOutcome,
    pub note: String,
    pub acked_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub acked_at: OffsetDateTime,
}

/// How many records of `kind` from `producer` wait for a consumer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WaitingCount {
    pub producer: String,
    pub kind: String,
    pub count: u64,
}

/// What `producer` put down on topic `kind` since some moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenCount {
    pub producer: String,
    pub kind: String,
    pub count: u64,
    /// When the last of them was put down.
    pub last_at: OffsetDateTime,
}

/// What passed since `since`, for [`FlowRepo::last_written`] and [`FlowRepo::last_marked`].
#[derive(Clone, Copy, Debug)]
pub struct Passed<'a> {
    pub since: OffsetDateTime,
    /// Only on this topic.
    pub topic: Option<&'a str>,
    /// Only what one of these producers and consumers put down or marked; anyone's when `None`.
    pub ends: Option<&'a [String]>,
    /// With `ends`, for [`FlowRepo::last_written`]: also what anyone wrote to these topics, but
    /// not what was given straight to a module.
    pub heard: &'a [String],
}

/// One topic a consumer listens to: whoever writes to it is heard, known or not, except those
/// named. The consumer itself never is, and a record given straight to a module
/// ([`GIVEN`]) only by that module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Feed {
    /// The topic's name, a record's `kind`.
    pub kind: String,
    /// The producers not heard.
    pub not_from: Vec<String>,
    /// Only what was written at or after this moment.
    #[serde(with = "time::serde::rfc3339::option")]
    pub since: Option<OffsetDateTime>,
}

impl Feed {
    /// Whatever anyone writes to `kinds`, whenever it was.
    pub fn everyone(kinds: &[String]) -> Vec<Self> {
        kinds
            .iter()
            .map(|kind| Self {
                kind: kind.clone(),
                not_from: Vec::new(),
                since: None,
            })
            .collect()
    }
}

/// The start of the producer of a record given straight to a module; no module's id has it.
pub const GIVEN: &str = "given-";

/// What a consumer listens to.
#[derive(Clone, Debug)]
pub struct Listening<'a> {
    pub consumer: &'a str,
    /// The producer of what is given straight to it.
    pub given: &'a str,
    pub feeds: &'a [Feed],
}

/// A module id as the registry keeps it: `^[a-z][a-z0-9_-]{1,63}$`.
pub fn module_id_valid(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

/// A kind key's shape: `^[a-z][a-z_]{1,31}$`.
pub fn kind_key_valid(kind: &str) -> bool {
    (2..=32).contains(&kind.len())
        && kind.as_bytes()[0].is_ascii_lowercase()
        && kind.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
}

/// Whether `row` keeps the rules of `flow_records`' checks.
pub fn record_row_valid(row: &FlowRecordRow) -> bool {
    kind_key_valid(&row.kind)
        && module_id_valid(&row.producer)
        && (1..=200).contains(&row.title.chars().count())
        && row.summary.chars().count() <= 4000
        && row
            .link
            .as_ref()
            .is_none_or(|l| (1..=2000).contains(&l.chars().count()))
        && row.data.is_object()
        && serde_json::to_string(&row.data).is_ok_and(|s| s.len() <= MAX_FLOW_DATA_BYTES)
        && row.inputs.len() <= MAX_FLOW_INPUTS
        && (1..=200).contains(&row.request_key.chars().count())
}

/// Whether `row` keeps the rules of `flow_receipts`' checks.
pub fn receipt_row_valid(row: &FlowReceiptRow) -> bool {
    module_id_valid(&row.consumer) && row.note.chars().count() <= 500
}

#[async_trait]
pub trait FlowRepo: Send + Sync {
    /// Stores a new record. `CONFLICT` when its id or its producer's request key is taken.
    async fn insert_record(&mut self, row: &FlowRecordRow) -> Result<(), AppError>;
    /// The record `id`.
    async fn find_record(&mut self, id: Uuid) -> Result<Option<FlowRecordRow>, AppError>;
    /// The record `producer` put down under `request_key`.
    async fn find_by_request(
        &mut self,
        producer: &str,
        request_key: &str,
    ) -> Result<Option<FlowRecordRow>, AppError>;
    /// The latest record of `kind` whose data's `field` is the text `value`, among the last
    /// [`ABOUT_LAST`] of that kind: a workspace's size never slows the action that asks.
    async fn find_about(
        &mut self,
        kind: &str,
        field: &str,
        value: &str,
    ) -> Result<Option<FlowRecordRow>, AppError>;
    /// The records named, in no order; an unknown one is left out.
    async fn find_records(&mut self, ids: &[Uuid]) -> Result<Vec<FlowRecordRow>, AppError>;
    /// The records put down at or after `since` that were made from others, with what each was
    /// made from: at most `limit`, the oldest first.
    async fn made_since(
        &mut self,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<(Uuid, Vec<Uuid>)>, AppError>;
    /// Where the work stands: at most `limit` (capped) records put down at or after `since` that
    /// no other record was made from, which one of `ends` put down or used, the newest first.
    async fn tips(
        &mut self,
        ends: &[String],
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError>;
    /// At most `limit` (capped at [`MAX_FLOW_PAGE`]) records of what `to` listens to that wait
    /// for it, the oldest first.
    async fn inbox(
        &mut self,
        to: Listening<'_>,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError>;
    /// How many records of what `to` listens to wait for it, by producer and kind.
    async fn waiting_counts(&mut self, to: Listening<'_>) -> Result<Vec<WaitingCount>, AppError> {
        Ok(self
            .waiting_counts_each(&[to])
            .await?
            .pop()
            .unwrap_or_default())
    }
    /// [`FlowRepo::waiting_counts`] of each of `to`, in its order, read at once.
    async fn waiting_counts_each(
        &mut self,
        to: &[Listening<'_>],
    ) -> Result<Vec<Vec<WaitingCount>>, AppError>;
    /// How many records were put down at or after `since`, by producer and kind.
    async fn produced_counts(
        &mut self,
        since: time::OffsetDateTime,
    ) -> Result<Vec<WrittenCount>, AppError>;
    /// At most `limit` (capped) records put down, whoever by, the newest first.
    async fn last_written(
        &mut self,
        what: Passed<'_>,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError>;
    /// At most `limit` (capped) marks, whoever's, each with its record, the latest first; with
    /// `ends`, also the marks on what those put down.
    async fn last_marked(
        &mut self,
        what: Passed<'_>,
        limit: u32,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError>;
    /// At most `limit` (capped) records `producer` put down, the newest first.
    async fn produced(
        &mut self,
        producer: &str,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError>;
    /// The records `producer` wrote to topic `kind` at or after `span.0` and before `span.1`, at
    /// most `limit` (capped at [`MAX_FLOW_SPAN`]), the oldest (`oldest`) or the newest first.
    async fn written(
        &mut self,
        producer: &str,
        kind: &str,
        span: (OffsetDateTime, OffsetDateTime),
        oldest: bool,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError>;
    /// At most `limit` (capped) records `consumer` marked, with its mark, the latest mark first.
    async fn received(
        &mut self,
        consumer: &str,
        limit: u32,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError>;
    /// What `to`'s consumer marked as used of what its feeds bring, however many, each with its
    /// mark, the earliest mark first.
    async fn used(
        &mut self,
        to: Listening<'_>,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError>;
    /// Every mark on record `record_id`, the earliest first.
    async fn receipts(&mut self, record_id: Uuid) -> Result<Vec<FlowReceiptRow>, AppError>;
    /// Every mark on the records named, the earliest first.
    async fn receipts_on(&mut self, records: &[Uuid]) -> Result<Vec<FlowReceiptRow>, AppError>;
    /// Stores a consumer's mark. `CONFLICT` when that consumer marked the record already.
    async fn insert_receipt(&mut self, row: &FlowReceiptRow) -> Result<(), AppError>;
    /// Marks, as `mark` says of any one record, every record put down by `until` that waits for
    /// `to`, the mark's consumer.
    async fn mark_waiting(
        &mut self,
        to: Listening<'_>,
        until: time::OffsetDateTime,
        mark: &FlowReceiptRow,
    ) -> Result<(), AppError>;
}

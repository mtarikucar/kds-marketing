//! The past-results module's persistence (`usecases::results`, migrations `0080_results`,
//! `0090_results_reviews` and `0091_agency_numbers`): what the workspace
//! measures its sources by ([`GoalRow`]). The numbers it compares are not kept
//! here: they are the result and sale records that flow into the module, and what it learns
//! flows on as learning records.
//!
//! Contracts every adapter keeps:
//! - One goal per workspace; saving replaces it whole.
//! - One review ([`ReviewRow`]) per kind and last day; its numbers and words never change once
//!   written, only what happened to it after.
//! - One notice ([`NoticeRow`]) per key; work that waits is seen first once.
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use jt_ledger::Actor;
use jt_tenancy::UserId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::error::AppError;

/// What a workspace measures its sources by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalRow {
    /// `revenue`, `sales`, `leads` or `conversations`.
    pub goal: String,
    /// How many results (of the goal's own count) a source needs before it may be called better
    /// than another: 3 to 1000.
    pub min_sample: u32,
    /// Over how many days sources are compared: 7 to 180.
    pub window_days: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// A written review (`usecases::results::reviews`): a monthly report, an account audit, ….
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewRow {
    pub id: Uuid,
    /// Its key in the list of review kinds.
    pub kind: String,
    /// The first and the last day it looks at.
    #[serde(with = "jt_studio::time_compat::date")]
    pub from: Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub to: Date,
    /// The numbers as the system read them when it was written.
    pub facts: Value,
    /// What its writer said, by section.
    pub words: Value,
    pub written_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub written_at: OffsetDateTime,
    /// When it was mailed to the people who run the workspace.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub mailed_at: Option<OffsetDateTime>,
    /// The nonce of its open link; none while it is not shared.
    #[serde(default)]
    pub link: Option<Uuid>,
    /// What the person answered.
    #[serde(default)]
    pub answer: Option<ReviewAnswer>,
}

/// A person's answer to a review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewAnswer {
    #[serde(default)]
    pub text: String,
    /// How content they are, 1 to 5.
    #[serde(default)]
    pub satisfaction: Option<u8>,
    pub by: UserId,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// Something the people who run the workspace should know of the same day
/// (`usecases::results::watch`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoticeRow {
    /// What it is about, one row per key.
    pub key: String,
    pub kind: String,
    pub data: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub mailed_at: Option<OffsetDateTime>,
    /// When it stopped being so.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub cleared_at: Option<OffsetDateTime>,
}

/// What one source brought to the business's own site on one day
/// (`usecases::results::site`): counts, nothing of a visitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteDay {
    pub day: Date,
    /// One of `usecases::results::site::SOURCES`.
    pub source: String,
    pub visits: i64,
    pub carts: i64,
    pub last_at: OffsetDateTime,
}

#[async_trait]
pub trait ResultsRepo: Send + Sync {
    /// The workspace's goal; none before it set one.
    async fn goal(&mut self) -> Result<Option<GoalRow>, AppError>;
    /// Replaces the goal whole.
    async fn save_goal(&mut self, row: &GoalRow) -> Result<(), AppError>;
    /// Keeps `row` unless a review of its kind and last day is kept: `false` then.
    async fn insert_review(&mut self, row: &ReviewRow) -> Result<bool, AppError>;
    /// The latest reviews by their last day, then their writing, the newest first.
    async fn reviews(&mut self, limit: u32) -> Result<Vec<ReviewRow>, AppError>;
    async fn review(&mut self, id: Uuid) -> Result<Option<ReviewRow>, AppError>;
    /// The last day looked at by each kind written so far.
    async fn reviewed_until(&mut self) -> Result<Vec<(String, Date)>, AppError>;
    /// Keeps what happened to a review after it was written (its mail, its link, its answer);
    /// `NOT_FOUND` when there is none.
    async fn save_review(&mut self, row: &ReviewRow) -> Result<(), AppError>;
    /// Keeps `row`, replacing the one of its key.
    async fn save_notice(&mut self, row: &NoticeRow) -> Result<(), AppError>;
    /// The notices from `since` on and those that still hold, the newest first.
    async fn notices(&mut self, since: OffsetDateTime) -> Result<Vec<NoticeRow>, AppError>;
    /// Since when each of `keys` waits: those new are kept as seen at `now`, those gone are
    /// forgotten.
    async fn work_seen(
        &mut self,
        keys: &[String],
        now: OffsetDateTime,
    ) -> Result<Vec<(String, OffsetDateTime)>, AppError>;
    /// Counts one more visit from `source` on `day`, or one more cart.
    async fn count_site(
        &mut self,
        day: Date,
        source: &str,
        cart: bool,
        at: OffsetDateTime,
    ) -> Result<(), AppError>;
    /// The site's days from `from` to `to`, both counted, by day and then source.
    async fn site_days(&mut self, from: Date, to: Date) -> Result<Vec<SiteDay>, AppError>;
}

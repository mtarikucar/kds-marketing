//! The past-results module's persistence (`usecases::results`, migration `0079_results`): what
//! the workspace measures its sources by ([`GoalRow`]). The numbers it compares are not kept
//! here: they are the result and sale records that flow into the module, and what it learns
//! flows on as learning records.
//!
//! Contracts every adapter keeps:
//! - One goal per workspace; saving replaces it whole.
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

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

#[async_trait]
pub trait ResultsRepo: Send + Sync {
    /// The workspace's goal; none before it set one.
    async fn goal(&mut self) -> Result<Option<GoalRow>, AppError>;
    /// Replaces the goal whole.
    async fn save_goal(&mut self, row: &GoalRow) -> Result<(), AppError>;
}

//! What the ideas are planned from (`usecases::board`, migration `0092_board`): competitors,
//! trends, campaigns, series, collaborations, hashtag sets, searched words, examples, proofs, the writing rules
//! and each account's profile. One record shape for all ([`BoardRecord`]); what a kind's `data`
//! holds is said once, in `usecases::board::KINDS`.
//!
//! Contracts every adapter keeps:
//! - One record per `(kind, key)` where a key is given; a second insert answers `false`.
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use jt_ledger::Actor;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// What a record is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardKind {
    /// A business whose accounts are watched.
    Rival,
    /// Something many accounts do now, and whether to do it.
    Trend,
    /// A campaign, a launch, a sale day, a prize draw or an event: ideas told together between two days.
    Campaign,
    /// Posts that come back in the same shape.
    Series,
    /// A content creator or a brand the business works with, from candidate to result.
    Partner,
    /// A post the people of the business share on their own accounts, with its ready text.
    TeamPost,
    /// A place the business posts in or decided not to, with why and how often; one per place.
    Channel,
    /// A post a person puts out by hand, where Jeeta cannot publish.
    HandPost,
    /// The hashtags of one subject.
    TagSet,
    /// A word people look for.
    SearchWord,
    /// Someone else's post worth learning from.
    Example,
    /// What shows the business does what it says: a review, a number, a job done.
    Proof,
    /// How the business writes; one per workspace.
    Writing,
    /// How an account's profile reads and should read; one per account.
    Profile,
}

impl BoardKind {
    pub const ALL: [BoardKind; 14] = [
        Self::Rival,
        Self::Trend,
        Self::Campaign,
        Self::Series,
        Self::Partner,
        Self::TeamPost,
        Self::Channel,
        Self::HandPost,
        Self::TagSet,
        Self::SearchWord,
        Self::Example,
        Self::Proof,
        Self::Writing,
        Self::Profile,
    ];

    /// The stored key, also what serde writes.
    pub fn key(self) -> &'static str {
        match self {
            Self::Rival => "rival",
            Self::Trend => "trend",
            Self::Campaign => "campaign",
            Self::Series => "series",
            Self::Partner => "partner",
            Self::TeamPost => "team_post",
            Self::Channel => "channel",
            Self::HandPost => "hand_post",
            Self::TagSet => "tag_set",
            Self::SearchWord => "search_word",
            Self::Example => "example",
            Self::Proof => "proof",
            Self::Writing => "writing",
            Self::Profile => "profile",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }
}

/// Where a record stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardState {
    /// An agent wrote it and a person has not answered yet.
    Waiting,
    Active,
    /// Turned down, over or no longer true, with its reason.
    Closed,
}

impl BoardState {
    pub fn key(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Active => "active",
            Self::Closed => "closed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardRecord {
    pub id: Uuid,
    pub kind: BoardKind,
    /// What makes it one of its kind: a folded name, an address, an account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub state: BoardState,
    pub title: String,
    pub data: Map<String, Value>,
    /// Why it was closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Who wrote it last.
    pub written_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

impl BoardRecord {
    pub fn text(&self, field: &str) -> Option<&str> {
        self.data.get(field).and_then(Value::as_str)
    }

    pub fn lines(&self, field: &str) -> Vec<String> {
        self.data
            .get(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    }

    pub fn is_open(&self) -> bool {
        self.state != BoardState::Closed
    }
}

#[async_trait]
pub trait BoardRepo: Send + Sync {
    /// Adds the record; `false` when its `(kind, key)` is there already.
    async fn insert(&mut self, row: &BoardRecord) -> Result<bool, AppError>;
    /// The record, locked.
    async fn lock(&mut self, id: Uuid) -> Result<Option<BoardRecord>, AppError>;
    /// Writes the record (its kind and creation stay).
    async fn update(&mut self, row: &BoardRecord) -> Result<(), AppError>;
    /// The records of `kind` (every kind when none is given), the newest first; the closed ones
    /// only when asked for.
    async fn list(
        &mut self,
        kind: Option<BoardKind>,
        closed: bool,
    ) -> Result<Vec<BoardRecord>, AppError>;
}

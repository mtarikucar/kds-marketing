//! What a workspace keeps about its public side (`usecases::inbox::community`, migration
//! `0088_community`): complaints, crises, jobs to finish on a phone, comments and reviews read
//! where Jeeta has no connection, and the looks someone took ([`CommunityRecord`]); and its
//! settings, stored in the inbox policy ([`CommunitySettings`]).
//!
//! Contracts every adapter keeps:
//! - One record per `(kind, key)` where a key is given; a second insert answers `false`.
//! - A person's records go with the person (`ErasureRepo::scrub`).
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use jt_inbox::{ConversationId, PersonId, PublicItemId};
use jt_tenancy::UserId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// What a record is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    /// A complaint: it has an owner, a first answer due and an end a person writes.
    Case,
    /// A crisis at one of the three levels of the workspace's plan.
    Crisis,
    /// A job a person finishes on a phone: no platform lets Jeeta do it.
    Hand,
    /// A comment or a review read where Jeeta has no connection.
    Outside,
    /// A look someone took: at the comments, the reviews, a crisis.
    Check,
}

impl RecordKind {
    /// The stored key, also what serde writes.
    pub fn key(self) -> &'static str {
        match self {
            RecordKind::Case => "case",
            RecordKind::Crisis => "crisis",
            RecordKind::Hand => "hand",
            RecordKind::Outside => "outside",
            RecordKind::Check => "check",
        }
    }
}

/// What a record says; each kind uses its own part, and a missing field reads as nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordData {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// What it is about, in the workspace's own words: complaints are grouped by it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// The member who answers for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<UserId>,
    /// The comment a complaint came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<PublicItemId>,
    /// When the customer was first answered.
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub replied_at: Option<OffsetDateTime>,
    /// How it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// A hand job's kind: `pin`, `block`, `engage`, `hide`, `reply` or `other`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A review's stars, 1 to 5.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<jt_inbox::CommentLabel>,
    /// What was answered, or is to be answered by hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    /// A crisis's level, 1 to 3.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// How many negative voices were counted when a crisis was opened or raised.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signals: Option<u32>,
    /// Whether opening the crisis stopped the posts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub posts_stopped: bool,
    /// What was learned once it was over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// The level (a complaint: 1) the managers were last told of by email.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told: Option<u8>,
    /// How many things a look found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityRecord {
    pub id: Uuid,
    pub kind: RecordKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person_id: Option<PersonId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<ConversationId>,
    pub data: RecordData,
    #[serde(with = "time::serde::rfc3339")]
    pub opened_at: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub closed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// One time a customer wrote and waited: from the first message or comment after our last word to
/// our next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    pub conversation_id: ConversationId,
    pub kind_key: String,
    pub asked_at: OffsetDateTime,
    pub answered_at: Option<OffsetDateTime>,
}

/// Someone who writes and comments often.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Regular {
    pub person_id: PersonId,
    pub name: String,
    /// On how many different days they wrote.
    pub days: u32,
    pub messages: u32,
}

#[async_trait]
pub trait CommunityRepo: Send + Sync {
    /// Adds the record; `false` when its `(kind, key)` is there already.
    async fn insert(&mut self, row: &CommunityRecord) -> Result<bool, AppError>;
    /// The record, locked.
    async fn lock(&mut self, id: Uuid) -> Result<Option<CommunityRecord>, AppError>;
    async fn by_key(
        &mut self,
        kind: RecordKind,
        key: &str,
    ) -> Result<Option<CommunityRecord>, AppError>;
    /// Writes the record's facts (its kind and key stay).
    async fn update(&mut self, row: &CommunityRecord) -> Result<(), AppError>;
    /// The kind's records that are open, or were opened or closed at `since` or later, newest
    /// first.
    async fn list(
        &mut self,
        kind: RecordKind,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<CommunityRecord>, AppError>;
    /// The waits that began at `since` or later, oldest first.
    async fn waits(&mut self, since: OffsetDateTime) -> Result<Vec<Wait>, AppError>;
    /// Who wrote on most days since `since` on a social account or a messaging app, most first.
    async fn regulars(
        &mut self,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<Regular>, AppError>;
}

// ---------------------------------------------------------------------------------------------
// Settings (stored in `InboxPolicy::community`)
// ---------------------------------------------------------------------------------------------

/// How the workspace looks after its public side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommunitySettings {
    pub guard: Guard,
    pub replies: Vec<SavedReply>,
    pub crisis: CrisisPlan,
    pub away: Away,
    /// Where the business is reviewed; looked at once a day.
    pub review_places: Vec<ReviewPlace>,
    /// Who can bring an account back, per platform.
    pub recovery: Vec<RecoveryContact>,
    /// How many posts of others an agent proposes a comment for each day; 0 turns it off.
    pub engage_per_day: u8,
    /// After how many days an unanswered customer is reminded once; 0 turns it off.
    pub follow_up_days: u8,
    /// Whether the managers are told of a complaint and a crisis by email.
    pub mail: bool,
}

impl Default for CommunitySettings {
    fn default() -> Self {
        Self {
            guard: Guard::default(),
            replies: Vec::new(),
            crisis: CrisisPlan::default(),
            away: Away::default(),
            review_places: Vec::new(),
            recovery: Vec::new(),
            engage_per_day: 5,
            follow_up_days: 2,
            mail: true,
        }
    }
}

/// What the system hides by itself as a comment arrives, and the rule for blocking someone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Guard {
    /// Words and phrases, folded; matched as whole words.
    pub words: Vec<String>,
    /// Whether a comment with a link is hidden.
    pub links: bool,
    /// Whether a comment an agent or a person labels spam or abuse is hidden.
    pub hide_labelled: bool,
    /// The people whose comments are hidden.
    pub people: Vec<BlockedPerson>,
    /// When someone is blocked, in the business's own words.
    pub rule: String,
}

impl Default for Guard {
    fn default() -> Self {
        Self {
            words: Vec::new(),
            links: false,
            hide_labelled: true,
            people: Vec::new(),
            rule: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockedPerson {
    pub person_id: PersonId,
    #[serde(default)]
    pub reason: String,
}

/// An answer the business would give, for one kind of situation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedReply {
    pub key: String,
    /// One of `usecases::inbox::community::SITUATIONS`.
    pub situation: String,
    pub text: String,
    /// Whether a person approved these very words: a crisis statement is used only then.
    #[serde(default)]
    pub approved: bool,
}

/// From how many negative voices in a day each level begins, who decides, and from which level
/// the posts stop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CrisisPlan {
    /// The three levels' thresholds, rising.
    pub thresholds: [u32; 3],
    /// The level the posts stop at; 0 never stops them.
    pub stop_posts_from: u8,
    pub decides: Option<Contact>,
    pub backup: Option<Contact>,
}

impl Default for CrisisPlan {
    fn default() -> Self {
        Self {
            thresholds: [3, 8, 20],
            stop_posts_from: 2,
            decides: None,
            backup: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub name: String,
    #[serde(default)]
    pub phone: String,
}

/// What a customer who writes outside the working hours is told, with or without the automatic
/// replies (`inbox::community::tick`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Away {
    pub on: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewPlace {
    pub platform: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryContact {
    pub platform: String,
    /// The second person who can manage the account.
    pub backup: String,
    #[serde(default)]
    pub note: String,
    /// Whether two-step sign-in is on.
    #[serde(default)]
    pub two_step: bool,
}

//! Inbox persistence contracts. All reads and writes are tenant scoped. Missing mutation targets
//! return NOT_FOUND; duplicate keys return CONFLICT unless a method explicitly returns a boolean
//! or optional id. Locks last until the enclosing bundle commits or rolls back.

pub use super::compliance::*;
pub use super::public::*;

use async_trait::async_trait;
use jt_capability::CapabilityId;
use jt_connector::InboundEventId;
use jt_inbox::*;
use jt_tenancy::{UserId, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// Maximum page size for inbox reads; requested limits are clamped to 1..=500.
pub const MAX_INBOX_PAGE: u32 = 500;
/// Fixed reducer stage keys accepted by workspace display labels.
pub const INBOX_STATUS_KEYS: &[&str] = &[
    "new",
    "contacted",
    "unreachable",
    "appointment",
    "met",
    "quoted",
    "pending",
    "won",
    "lost",
];
/// Initial dictionary, shared by registration and the adapters. Migration 0006 backfills the same keys.
pub const LOST_REASON_DEFAULTS: &[(&str, &str)] = &[
    ("fiyat", "Price"),
    ("zaman", "Timing"),
    ("rakip", "Competitor"),
    ("ulasilamadi", "Unreachable"),
    ("ilgisiz", "Not interested"),
    ("diger", "Other"),
];

#[async_trait]
pub trait PersonRepo: Send + Sync {
    /// Supply the application clock for aggregate writes in this transaction.
    async fn set_write_time(&mut self, at: OffsetDateTime) -> Result<(), AppError>;
    /// Serialize inbox matching/dictionary/event writes in this workspace until commit.
    /// Acquire before any person/journey locks, including from the inbound consumer.
    async fn lock_workspace(&mut self) -> Result<(), AppError>;
    async fn insert(&mut self, person: Person) -> Result<(), AppError>;
    async fn get(&mut self, id: PersonId) -> Result<Option<Person>, AppError>;
    /// The names of these people, for a list that shows many of them at once; one that is not the
    /// workspace's, was erased or has no name is not in the answer.
    async fn names(&mut self, ids: &[PersonId]) -> Result<Vec<(PersonId, String)>, AppError>;
    /// The people who are no longer there to be worked on: erased, or merged into another. For a
    /// reader of many people, who would otherwise read them one by one.
    async fn gone(&mut self) -> Result<std::collections::BTreeSet<PersonId>, AppError>;
    async fn lock(&mut self, id: PersonId) -> Result<Option<Person>, AppError>;
    /// Only active identities on people that are neither merged nor erased match.
    async fn find_by_identity(
        &mut self,
        channel: IdentityChannel,
        normalized: &str,
    ) -> Result<Option<Person>, AppError>;
    /// Literal, case-insensitive substring of name/company, ordered by (created_at,id); `offset`
    /// rows are skipped first, so an empty query pages through every person.
    async fn search(
        &mut self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<Person>, AppError>;
    /// `None` clears the merge marker during an authorized undo.
    async fn mark_merged(
        &mut self,
        id: PersonId,
        target: Option<PersonId>,
        at: OffsetDateTime,
    ) -> Result<(), AppError>;
    async fn set_erased(&mut self, id: PersonId, at: OffsetDateTime) -> Result<(), AppError>;
    /// Sets whom a commercial message to the person reaches; `NOT_FOUND` for a person of
    /// another workspace.
    async fn set_recipient_kind(
        &mut self,
        id: PersonId,
        kind: jt_inbox::RecipientKind,
        at: OffsetDateTime,
    ) -> Result<(), AppError>;
}

#[async_trait]
pub trait IdentityRepo: Send + Sync {
    async fn insert(&mut self, identity: Identity) -> Result<(), AppError>;
    /// Active identities only, ordered by (first_seen_at,id).
    async fn list(&mut self, person: PersonId) -> Result<Vec<Identity>, AppError>;
    async fn deactivate_for(&mut self, person: PersonId) -> Result<(), AppError>;
    /// Move only active identities, leaving inactive tombstones with their original person.
    async fn move_to(&mut self, from: PersonId, to: PersonId) -> Result<(), AppError>;
}

/// Filter before applying the cursor and page limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationQueue {
    #[default]
    Ours,
    Unassigned,
    Snoozed,
    All,
}

/// The order of a conversation page, each with the conversation's id as the tie-breaker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationOrder {
    /// Oldest first by creation, `(created_at, id)` ascending: the order agents have always read.
    #[default]
    Created,
    /// Newest first by [`Conversation::activity_at`] (the latest inbound message, else the latest
    /// outbound one, else the creation), `(activity_at, id)` descending: the panel's inbox.
    Latest,
}

/// What a conversation page lists: a queue, optionally only conversations on some capability
/// kinds (a platform's, `jt_inbox::kinds_for_channel`), in an order. The cursor of a page is the
/// last row's key in that order: `(created_at, id)` or `(activity_at, id)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversationListing {
    /// The queue filter; `All` for every conversation.
    pub queue: ConversationQueue,
    /// Only conversations whose `kind_key` is one of these; `None` for every kind. An empty list
    /// matches nothing.
    pub kinds: Option<Vec<String>>,
    /// The page's order.
    pub order: ConversationOrder,
}

impl ConversationListing {
    /// Every conversation of `queue`, oldest first by creation.
    pub fn queue(queue: ConversationQueue) -> Self {
        Self {
            queue,
            ..Self::default()
        }
    }
}

/// The number of characters of a message's body [`MessageRepo::latest_for`] reads at most.
pub const LATEST_BODY_CHARS: usize = 400;

/// A conversation's latest message as a list row previews it: when, which way, the start of its
/// body (at most [`LATEST_BODY_CHARS`] characters) and whether the body went on past them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatestMessage {
    /// The conversation it is the latest message of.
    pub conversation_id: ConversationId,
    /// Whether the customer wrote it or the workspace did.
    pub direction: Direction,
    /// When it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The start of its body, as stored.
    pub body: String,
    /// Whether the stored body is longer than [`LATEST_BODY_CHARS`] characters, so `body` stops
    /// short of its end.
    pub cut: bool,
}

/// Send metadata deliberately separate from aggregate timestamps and public conversation DTOs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationSendState {
    pub last_inbound_identity_id: Option<IdentityId>,
    /// Inbound/operator state changes only; never outbound message bookkeeping.
    pub activity_revision: i64,
}

#[async_trait]
pub trait ConversationRepo: Send + Sync {
    /// Create an outbound-only conversation without inbound activity. Existing pair is a conflict.
    async fn insert_for_send(&mut self, conversation: Conversation) -> Result<(), AppError>;
    async fn send_state(&mut self, id: ConversationId) -> Result<ConversationSendState, AppError>;
    /// Set Theirs/clear snooze only when no newer inbound/operator activity occurred. Always
    /// record the greatest outbound time. Does not advance activity_revision.
    async fn record_outbound(
        &mut self,
        id: ConversationId,
        expected_activity_revision: i64,
        at: OffsetDateTime,
    ) -> Result<(), AppError>;

    /// Stable keyset page in `listing`'s order, after the row whose key in that order is `after`
    /// (`(created_at, id)` ascending, or `(activity_at, id)` descending); the queue and kind
    /// filters precede the limit.
    async fn page(
        &mut self,
        listing: &ConversationListing,
        after: Option<(OffsetDateTime, ConversationId)>,
        limit: u32,
    ) -> Result<Vec<Conversation>, AppError>;
    /// How many conversations the workspace has on each capability kind, in `kind_key` order;
    /// a kind without one is left out.
    async fn kind_counts(&mut self) -> Result<Vec<(String, u64)>, AppError>;
    /// All conversations for terminal/snooze effects, locked in id order; never page effects.
    async fn lock_for_person(&mut self, person: PersonId) -> Result<Vec<Conversation>, AppError>;
    /// The person's conversations, in id order, without locking them.
    async fn for_person(&mut self, person: PersonId) -> Result<Vec<Conversation>, AppError>;
    async fn get(&mut self, id: ConversationId) -> Result<Option<Conversation>, AppError>;
    async fn lock(&mut self, id: ConversationId) -> Result<Option<Conversation>, AppError>;
    async fn find(
        &mut self,
        person: PersonId,
        capability: CapabilityId,
    ) -> Result<Option<Conversation>, AppError>;
    /// Atomically create or reopen the person/capability conversation, preserving its existing
    /// executor and generation. The proposed id is used only for insertion. Requires
    /// last_inbound_at; clears snooze and returns the stored row.
    async fn upsert_on_inbound(
        &mut self,
        conversation: Conversation,
    ) -> Result<Conversation, AppError>;
    async fn update_state(
        &mut self,
        id: ConversationId,
        state: ConvState,
        outbound_at: Option<OffsetDateTime>,
    ) -> Result<(), AppError>;
    /// Every handover, even to the same executor, increments generation atomically.
    async fn update_executor(
        &mut self,
        id: ConversationId,
        executor: Executor,
    ) -> Result<u32, AppError>;
    async fn list(
        &mut self,
        person: Option<PersonId>,
        limit: u32,
    ) -> Result<Vec<Conversation>, AppError>;
}

#[async_trait]
pub trait MessageRepo: Send + Sync {
    /// Indexed workspace/capability lookup; provider ids are scoped to the messaging account.
    /// If historical duplicates exist across conversations, returns the earliest (at,id).
    async fn find_by_external_id(
        &mut self,
        capability: CapabilityId,
        external_id: &str,
    ) -> Result<Option<Message>, AppError>;
    /// At most two outbound messages with matching text, no external id and an outbox row
    /// in sending, or sent no earlier than five minutes before receipt. The recorded send_at
    /// must precede receipt; an earlier enqueue alone is not evidence that we sent the echo.
    /// Callers must defer ambiguous matches, never guess authorship. Hold the workspace lock.
    /// With `uncertain`, a row whose outcome is `unknown` (sent at or before receipt) is a
    /// candidate too: the echo is the evidence that settles it (a public reply's own comment).
    async fn echo_candidates(
        &mut self,
        conversation: ConversationId,
        body: &str,
        received_at: OffsetDateTime,
        uncertain: bool,
    ) -> Result<Vec<Message>, AppError>;

    /// Latest messages in chronological order.
    async fn recent(&mut self, id: ConversationId, limit: u32) -> Result<Vec<Message>, AppError>;
    /// The messages of conversation `id` at or after `since` that arrived or left us (inbound, or
    /// outbound and `Sent` or `Delivered`), in chronological order: the latest `limit` of them
    /// (clamped to `1..=`[`MAX_INBOX_PAGE`]). One indexed read newest first (the partial index
    /// `messages_conversation_latest` holds exactly those), bounded by the time as much as by the
    /// count.
    async fn sent_since(
        &mut self,
        id: ConversationId,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<Message>, AppError>;
    /// The outbound messages of conversation `id` at or after `since` that no provider id is bound
    /// to yet: the platform's own sends held, in flight, of unknown outcome, refused or failed
    /// (an echo always carries its provider id), in chronological order, the latest `limit` of
    /// them (clamped to `1..=`[`MAX_INBOX_PAGE`]). One indexed read newest first (the partial
    /// index `messages_echo_candidates` holds exactly those).
    async fn unbound_since(
        &mut self,
        id: ConversationId,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<Message>, AppError>;
    /// The latest message (by `(at, id)`) of each of `conversations` that arrived or left us, in
    /// one read, in no particular order: inbound, or outbound and `Sent` or `Delivered` (never a
    /// reply held for approval, a refused, failed or uncertain one, which the customer may never
    /// have received); nothing for a conversation without one, or of an erased person.
    async fn latest_for(
        &mut self,
        conversations: &[ConversationId],
    ) -> Result<Vec<LatestMessage>, AppError>;
    /// How long each turn of a customer waited for its first answer, in minutes (`None`: no answer
    /// yet): the first message of every run of inbound ones that begins at `from` or later and
    /// before `to`. An answer is an outbound message `Sent` or `Delivered`.
    async fn reply_waits(
        &mut self,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<Option<i64>>, AppError>;
    /// When a person last wrote in conversation `id`: the time of its latest message authored
    /// `Author::Human` (in the panel) or `Author::BusinessApp` (from the phone), an automatic
    /// reply a person approved (its outbox row's intent holds `auto_reply`) not counted, however
    /// many follow. One query, walking the partial index `messages_person_latest` newest first.
    async fn person_last_at(
        &mut self,
        id: ConversationId,
    ) -> Result<Option<OffsetDateTime>, AppError>;
    /// Consumer contract: after a NEW inbound insert, call in the SAME transaction with the
    /// normalized/scoped identity that matched its sender. Stores sender_identity_id on the
    /// message and updates the conversation's last_inbound_identity_id only for its latest
    /// inbound (at,id). Older messages cannot replace the latest sender; replays are immutable.
    async fn record_inbound_sender(
        &mut self,
        message: MessageId,
        sender: IdentityId,
    ) -> Result<(), AppError>;

    async fn get(&mut self, id: MessageId) -> Result<Option<Message>, AppError>;
    /// Stable ascending (at,id) keyset page.
    async fn page(
        &mut self,
        conversation: ConversationId,
        after: Option<(OffsetDateTime, MessageId)>,
        limit: u32,
    ) -> Result<Vec<Message>, AppError>;
    /// Stable descending (at,id) keyset page: the newest messages before `before` (the newest of
    /// the conversation when `None`), newest first.
    async fn page_before(
        &mut self,
        conversation: ConversationId,
        before: Option<(OffsetDateTime, MessageId)>,
        limit: u32,
    ) -> Result<Vec<Message>, AppError>;
    /// A replay of (conversation,external_id) returns None. A conflicting id is CONFLICT.
    async fn insert_if_new(&mut self, message: Message) -> Result<Option<MessageId>, AppError>;
    async fn list(
        &mut self,
        conversation: ConversationId,
        limit: u32,
    ) -> Result<Vec<Message>, AppError>;
    async fn set_status(
        &mut self,
        id: MessageId,
        status: MsgStatus,
        external_id: Option<String>,
        cost_minor: Option<i64>,
    ) -> Result<(), AppError>;
    /// Rewrites the author and body of outbound message `id` while it is still `Queued`, before
    /// any provider saw it: a held reply approved (the approver its author), its text maybe
    /// edited. `NOT_FOUND` for a message that is not an outbound queued one.
    async fn revise_queued(
        &mut self,
        id: MessageId,
        author: Author,
        body: &str,
    ) -> Result<(), AppError>;
    /// Gives message `id`, stored with no text at all (a body that is empty or only spaces), the
    /// text `body`, and answers `true`; a message that has text, or none of that id, is left as
    /// it is and answers `false`. For a chat message stored before what it carried was read
    /// (`usecases::inbox::media::backfill`): its file's marker in place of nothing. The
    /// conversation's revision and times stay: nothing happened in it.
    async fn fill_blank_body(&mut self, id: MessageId, body: &str) -> Result<bool, AppError>;
    /// Gives message `id`, one the provider knows (it has a provider id, `external_id`) whose
    /// body is exactly `expected`, the text `body`, and answers `true`; any other message (its
    /// body changed meanwhile, no provider id, another workspace's, none of that id) is left as
    /// it is and answers `false`. For what the provider says of a message after it was stored
    /// (`usecases::inbox::consumer`): its sender deleted it (its body `[deleted]`), the business
    /// edited it from the WhatsApp Business app; and for a shared post or reel stored before its
    /// page address was kept, which gains it on a page read (`usecases::inbox::media::backfill`).
    /// Nothing else of the message changes, and the
    /// conversation's revision, order and times stay.
    async fn replace_body(
        &mut self,
        id: MessageId,
        expected: &str,
        body: &str,
    ) -> Result<bool, AppError>;
    /// Gives message `id`, one the provider knows (it has a provider id), the body `deleted`
    /// whatever its body is now, and answers `true`; one whose body is `deleted` already, one
    /// without a provider id, another workspace's or none of that id is left as it is and answers
    /// `false`. For a message its sender deleted (`usecases::inbox::consumer`): a body filled in
    /// meanwhile (`MessageRepo::fill_blank_body`, by a page read) never survives the deletion.
    /// Nothing else of the message changes, and the conversation's revision, order and times stay.
    async fn delete_body(&mut self, id: MessageId, deleted: &str) -> Result<bool, AppError>;
}

#[async_trait]
pub trait JourneyRepo: Send + Sync {
    /// All open journeys of a departing owner, without a page cap.
    async fn open_owned_by(&mut self, user: UserId) -> Result<Vec<Journey>, AppError>;
    /// Open journeys (not closed) by id, those after `after`, at most `limit`; a read, no lock.
    async fn list_open(
        &mut self,
        after: Option<JourneyId>,
        limit: u32,
    ) -> Result<Vec<Journey>, AppError>;
    /// Advances only when a reducer transition is persisted, never for notes/tasks/owner edits
    /// or historical receipts. Read while holding the journey lock.
    async fn reducer_revision(&mut self, id: JourneyId) -> Result<i64, AppError>;

    /// Append a system Replied or QuoteSent receipt whose send predates newer journey changes.
    /// The legacy method name covers both evidenced outbound receipt kinds.
    /// Records current from/to status, preserving every reducer-owned field; unique event key.
    async fn append_historical_reply(&mut self, event: JourneyEvent) -> Result<(), AppError>;

    /// Durable workspace-wide key lookup, including events on other journeys.
    async fn event_by_key(&mut self, key: &str) -> Result<Option<JourneyEvent>, AppError>;
    /// Change only the journey owner, never reducer-owned fields.
    async fn assign_owner(&mut self, id: JourneyId, owner: Option<UserId>) -> Result<(), AppError>;
    async fn open_for(&mut self, person: PersonId) -> Result<Option<Journey>, AppError>;
    async fn latest_for(&mut self, person: PersonId) -> Result<Option<Journey>, AppError>;
    async fn lock(&mut self, id: JourneyId) -> Result<Option<Journey>, AppError>;
    /// Persist only a domain-created initial journey; arbitrary stored rows are not creation proofs.
    async fn insert_initial(&mut self, initial: InitialJourney) -> Result<(), AppError>;
    /// Consume a reducer transition and persist its full patch and event atomically. A duplicate
    /// workspace event key is CONFLICT and changes nothing. Call reduce after locking the journey.
    /// Pass exactly the event and locked journey used for reduction; this is a trusted internal
    /// port, not a boundary accepting client-supplied patches or transitions.
    async fn apply_transition(
        &mut self,
        id: JourneyId,
        transition: Transition,
        event: JourneyEvent,
    ) -> Result<(), AppError>;
    async fn get(&mut self, id: JourneyId) -> Result<Option<Journey>, AppError>;
    async fn events(&mut self, id: JourneyId, limit: u32) -> Result<Vec<JourneyEvent>, AppError>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskQueue {
    #[default]
    #[serde(rename = "due_24h")]
    Due24h,
    Overdue,
    All,
}

#[async_trait]
pub trait TaskRepo: Send + Sync {
    async fn get(&mut self, id: TaskId) -> Result<Option<Task>, AppError>;
    /// Open tasks, ordered by (due_at,id), without a hidden page cap.
    async fn query(
        &mut self,
        queue: TaskQueue,
        assignee: Option<UserId>,
        now: OffsetDateTime,
    ) -> Result<Vec<Task>, AppError>;
    async fn insert(&mut self, task: Task) -> Result<(), AppError>;
    async fn list(&mut self, journey: JourneyId) -> Result<Vec<Task>, AppError>;
    async fn set_status(&mut self, id: TaskId, status: TaskStatus) -> Result<(), AppError>;
}
#[async_trait]
pub trait NoteRepo: Send + Sync {
    async fn insert(&mut self, note: Note) -> Result<(), AppError>;
    async fn list(&mut self, journey: JourneyId) -> Result<Vec<Note>, AppError>;
}

/// Durable merge audit and the snapshot needed for guarded undo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeRow {
    pub id: MergeId,
    pub workspace_id: WorkspaceId,
    pub source_id: PersonId,
    pub target_id: PersonId,
    pub decision: MergeDecision,
    pub conflicts: Vec<MergeConflict>,
    pub status: String,
    pub moved_snapshot: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub applied_by: Option<UserId>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub undone_at: Option<OffsetDateTime>,
}
/// Private restoration data: no message, note or identity text is copied into the ledger.
///
/// Version 2 adds the public items of the snapshotted conversations (migration 0019); a version 1
/// snapshot reads with none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeSnapshot {
    /// Maximum timestamp of the locked aggregates; merge checkpoints must advance it.
    #[serde(with = "time::serde::rfc3339")]
    pub latest_write_at: OffsetDateTime,
    pub people: [PersonId; 2],
    pub version: u32,
    pub identities: Vec<IdentityParent>,
    pub journeys: Vec<JourneyParent>,
    pub conversations: Vec<Conversation>,
    pub messages: Vec<MessageParent>,
    pub tasks: Vec<TaskParent>,
    pub notes: Vec<NoteParent>,
    pub outbox: Vec<OutboxParent>,
    /// Missing (a version 1 snapshot) reads as none.
    #[serde(default)]
    pub public_items: Vec<PublicItemParent>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IdentityParent {
    pub id: IdentityId,
    pub person_id: PersonId,
    pub active: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JourneyParent {
    pub id: JourneyId,
    pub person_id: PersonId,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageParent {
    pub id: MessageId,
    pub conversation_id: ConversationId,
    pub external_id: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskParent {
    pub id: TaskId,
    pub journey_id: JourneyId,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteParent {
    pub id: NoteId,
    pub journey_id: JourneyId,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutboxParent {
    pub id: Uuid,
    pub conversation_id: ConversationId,
}
/// A public item and the conversation it belonged to before a merge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicItemParent {
    pub id: PublicItemId,
    pub conversation_id: ConversationId,
}

/// The snapshot version adapters write: 2, with the public items.
pub const MERGE_SNAPSHOT_VERSION: u32 = 2;

#[async_trait]
pub trait MergeRepo: Send + Sync {
    async fn list_all(&mut self) -> Result<Vec<MergeRow>, AppError>;
    /// Lock child aggregates in id order, after both people have been locked in id order.
    async fn snapshot(&mut self, a: PersonId, b: PersonId) -> Result<MergeSnapshot, AppError>;
    /// Move the snapshotted graph, preserving every message even when external IDs collide.
    /// Public items move to their survivor before a coalesced conversation is deleted.
    async fn apply_snapshot(
        &mut self,
        snapshot: &MergeSnapshot,
        keep: PersonId,
        at: OffsetDateTime,
    ) -> Result<(), AppError>;
    /// Called only after the app has checked time, confirmation and aggregate edit guards.
    async fn restore_snapshot(
        &mut self,
        snapshot: &MergeSnapshot,
        at: OffsetDateTime,
    ) -> Result<(), AppError>;
    async fn edited_since(
        &mut self,
        person: PersonId,
        at: OffsetDateTime,
    ) -> Result<bool, AppError>;
    async fn save(&mut self, row: MergeRow) -> Result<(), AppError>;
    async fn insert(&mut self, row: MergeRow) -> Result<(), AppError>;
    async fn get(&mut self, id: MergeId) -> Result<Option<MergeRow>, AppError>;
    async fn lock(&mut self, id: MergeId) -> Result<Option<MergeRow>, AppError>;
    async fn list(&mut self, person: PersonId) -> Result<Vec<MergeRow>, AppError>;
    async fn mark_undone(&mut self, id: MergeId, at: OffsetDateTime) -> Result<(), AppError>;
}

/// Where a customer came from (kaynak izi): one ad, post, lead form or link that brought them,
/// as the platform named it. Kept per journey, so a sale can be traced to what brought it.
/// Holds no customer content: the platform's ids, its own link and headline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TouchRow {
    pub id: uuid::Uuid,
    pub workspace_id: WorkspaceId,
    pub journey_id: JourneyId,
    #[serde(default)]
    pub conversation_id: Option<ConversationId>,
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    /// The channel's key (`whatsapp`, `instagram_dm`, `messenger`, `lead_form`, …).
    pub channel: String,
    /// What it was: `ad`, `post`, `lead_form`, or the platform's own word for another source.
    pub kind: String,
    #[serde(default)]
    pub ad_id: Option<String>,
    #[serde(default)]
    pub post_id: Option<String>,
    /// The platform's address of the ad or post, when it gave one.
    #[serde(default)]
    pub source_url: Option<String>,
    /// The ad's or post's headline, when the platform gave one.
    #[serde(default)]
    pub headline: Option<String>,
    /// The platform's click id (WhatsApp's `ctwa_clid`), which a sale reported back carries.
    #[serde(default)]
    pub click_id: Option<String>,
    /// A shortlink's or ad's own `ref` parameter.
    #[serde(default)]
    pub reference: Option<String>,
    /// What it was read from (an inbound event, a lead): a touch is kept once per key.
    pub event_key: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[async_trait]
pub trait TouchRepo: Send + Sync {
    /// Keeps `row` unless a touch of the same `event_key` is kept already (`false` then).
    async fn insert_if_new(&mut self, row: &TouchRow) -> Result<bool, AppError>;
    /// The touches of the given journeys, the earliest first.
    async fn for_journeys(&mut self, journeys: &[JourneyId]) -> Result<Vec<TouchRow>, AppError>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostReasonRow {
    pub workspace_id: WorkspaceId,
    pub key: String,
    pub label: String,
    pub active: bool,
    pub seeded: bool,
}
#[async_trait]
pub trait LostReasonRepo: Send + Sync {
    /// Idempotent registration-time initialization; never overwrites edited defaults.
    async fn initialize(&mut self) -> Result<(), AppError>;
    async fn list(&mut self) -> Result<Vec<LostReasonRow>, AppError>;
    /// Insert or edit a dictionary entry; a previously seeded entry retains its seeded marker.
    async fn set(&mut self, row: LostReasonRow) -> Result<(), AppError>;
}

/// Completion of a claimed event, including a namespaced consumer's deferred disposition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumptionOutcome {
    pub consumed_at: OffsetDateTime,
    pub outcome: String,
}
#[async_trait]
pub trait ConsumptionRepo: Send + Sync {
    /// Claim within the same transaction as the effects. False on a duplicate. Rollback removes
    /// the claim, permitting retry. Always record before committing; never commit an empty claim.
    /// Upgrade exception: inbox@2 may reclaim its deferred Meta LeadGen rows atomically.
    /// Rollback restores the deferral; other kinds/providers/outcomes/consumers stay final.
    async fn try_claim(
        &mut self,
        consumer: &str,
        event_id: InboundEventId,
    ) -> Result<bool, AppError>;
    /// Records the claim's outcome. A `deferred` outcome counts one more deferral and is due
    /// again an hour per deferral after `consumed_at`, at most a day later
    /// ([`ConsumptionRepo::release_due_deferrals`]).
    async fn record(
        &mut self,
        consumer: &str,
        event_id: InboundEventId,
        outcome: ConsumptionOutcome,
    ) -> Result<(), AppError>;
    /// Makes `consumer`'s deferred and failing events whose retry is due at `now` claimable and
    /// listable again (outcome `retry_due`), and gives up on those received more than
    /// [`DEFERRAL_GIVE_UP`] before `now` (outcome `abandoned`, `consumed_at` now), answering
    /// them: a deferred one on its age alone, a failing one once it has also failed
    /// [`FAILURE_GIVE_UP_ATTEMPTS`] times (an event already old when it first fails is tried a
    /// few times first). A deferral recorded before migration 0015 has no retry time and is due
    /// at once.
    async fn release_due_deferrals(
        &mut self,
        consumer: &str,
        now: OffsetDateTime,
    ) -> Result<Vec<Abandoned>, AppError>;
    /// Records that consuming `event_id` failed at `now` (its transaction rolled back, so no
    /// claim was left): outcome `failed`, one more attempt (for information: the schedule does
    /// not read it), due again at [`failure_due`] of its age. Written in a transaction of its
    /// own. Only an event with no outcome yet, one due again (`retry_due`) or one failing already
    /// is touched; a settled one is left as it is.
    async fn record_failure(
        &mut self,
        consumer: &str,
        event_id: InboundEventId,
        now: OffsetDateTime,
    ) -> Result<(), AppError>;
    /// Makes every failing event of `consumer` due at `now` (a new process may carry the fix),
    /// answering how many.
    async fn release_failures(
        &mut self,
        consumer: &str,
        now: OffsetDateTime,
    ) -> Result<u32, AppError>;
    /// How many customer messages (`message` events) `consumer` could not process at `now`: those
    /// failing and received more than [`UNPROCESSED_FAILING_AFTER`] ago, and those given up less
    /// than [`UNPROCESSED_ABANDONED_FOR`] ago.
    async fn unprocessed_messages(
        &mut self,
        consumer: &str,
        now: OffsetDateTime,
    ) -> Result<u32, AppError>;
}

/// An event [`ConsumptionRepo::release_due_deferrals`] gave up on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abandoned {
    pub event_id: InboundEventId,
    /// It was failing, not deferred.
    pub failing: bool,
    /// It is a `message` event: a customer's message.
    pub message: bool,
}

/// How long a customer message must have been failing before people are told.
pub const UNPROCESSED_FAILING_AFTER: time::Duration = time::Duration::minutes(15);

/// How long people are told of a customer message given up on (there is no way to dismiss it).
pub const UNPROCESSED_ABANDONED_FOR: time::Duration = time::Duration::hours(48);

/// The longest wait before a failing event is tried again.
pub const FAILURE_RETRY_MAX: time::Duration = time::Duration::minutes(15);

/// How many failures a failing event older than [`DEFERRAL_GIVE_UP`] needs before it is given up.
pub const FAILURE_GIVE_UP_ATTEMPTS: u32 = 3;

/// When an event received at `received_at` whose consumption failed at `failed_at` is due again,
/// by its age then (never by how often it failed): under [`RECONCILE_MAX_AGE`] five seconds
/// later, else after an eighth of its age, at most [`FAILURE_RETRY_MAX`].
///
/// The young bound is the late path's own (`RECONCILE_MAX_AGE`, the consumer's `sat_on`) on
/// purpose, so the two cannot drift apart: while an event is young enough that its customer
/// message would still take the normal path (reopen, answer), and while an owner's phone echo
/// may still keep an automatic reply from going out unseen, it is tried again at once.
///
/// [`RECONCILE_MAX_AGE`]: crate::ports::reply_model::RECONCILE_MAX_AGE
pub fn failure_due(failed_at: OffsetDateTime, received_at: OffsetDateTime) -> OffsetDateTime {
    let age = failed_at - received_at;
    failed_at
        + if age < crate::ports::reply_model::RECONCILE_MAX_AGE {
            time::Duration::seconds(5)
        } else {
            (age / 8_i32).min(FAILURE_RETRY_MAX)
        }
}

/// How long a deferred or failing event is retried before it is abandoned, from its receipt.
pub const DEFERRAL_GIVE_UP: time::Duration = time::Duration::days(7);

/// When a deferral recorded at `at`, the `attempts`-th, is due again: an hour per deferral, at
/// most a day.
pub fn deferral_due(at: OffsetDateTime, attempts: u32) -> OffsetDateTime {
    at + time::Duration::hours(i64::from(attempts.clamp(1, 24)))
}

#[async_trait]
pub trait RequestKeyRepo: Send + Sync {
    /// Replace only the matching response without extending the original 24-hour expiry.
    /// A completion for an expired/reused key cannot overwrite the new request's response.
    async fn complete(
        &mut self,
        key: &str,
        expected: Value,
        response: Value,
    ) -> Result<bool, AppError>;
    /// Live strictly before at+24h. The supplied time comes from the application's clock.
    async fn get(&mut self, key: &str, now: OffsetDateTime) -> Result<Option<Value>, AppError>;
    /// First writer wins until expiry; an expired entry is replaced atomically. False means
    /// the caller must roll back any effects and return the existing response.
    async fn store(
        &mut self,
        key: &str,
        response: Value,
        now: OffsetDateTime,
    ) -> Result<bool, AppError>;
    /// Deletes every request key, expired or not, whose key starts with `prefix` and whose
    /// stored response holds the string `value` under its top-level `field`; how many went. An
    /// erasure, a do-not-contact mark or a purge forgets the requests that recorded the row.
    async fn forget(&mut self, prefix: &str, field: &str, value: &str) -> Result<u64, AppError>;
    /// Deletes the workspace's request keys stored at `before` or earlier; how many went. With
    /// `before = now - REQUEST_KEY_TTL` these are exactly the keys [`RequestKeyRepo::get`] no
    /// longer answers at `now` (the `purge_request_keys` job).
    async fn purge_expired(&mut self, before: OffsetDateTime) -> Result<u64, AppError>;
}

/// How long a request key answers a replay after it was stored ([`RequestKeyRepo::get`]).
pub const REQUEST_KEY_TTL: time::Duration = time::Duration::hours(24);

/// Durable outbound intent. Sending/recovery state transitions belong to the send use cases.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutboxRow {
    pub id: Uuid,
    pub workspace_id: WorkspaceId,
    pub conversation_id: ConversationId,
    pub message_id: MessageId,
    pub capability_id: CapabilityId,
    pub intent: Value,
    pub expected_generation: u32,
    pub fence_snapshot: Option<Value>,
    /// Set by merge when an in-flight/uncertain send moves; persists across undo and recovery.
    /// Receipt reconciliation remains valid but must never affect a conversation.
    #[serde(default)]
    pub conversation_merged: bool,
    pub state: String,
    pub attempts: u32,
    pub last_error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}
#[async_trait]
pub trait OutboxRepo: Send + Sync {
    async fn insert(&mut self, row: OutboxRow) -> Result<(), AppError>;
    async fn get(&mut self, id: Uuid) -> Result<Option<OutboxRow>, AppError>;
    async fn lock(&mut self, id: Uuid) -> Result<Option<OutboxRow>, AppError>;
    async fn list_pending(
        &mut self,
        state: &str,
        before: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<OutboxRow>, AppError>;
    /// Update only processing state; identity, intent and relationships stay immutable.
    async fn update(&mut self, row: OutboxRow) -> Result<(), AppError>;
    /// Binds row `id` to executor generation `generation`: a held reply approved after its
    /// conversation changed hands is fenced, and sent, for the conversation as it now is. Nothing
    /// else of the row changes; `NOT_FOUND` when the workspace holds no such row.
    async fn set_expected_generation(&mut self, id: Uuid, generation: u32) -> Result<(), AppError>;
    /// The recorded `last_error` of the failed or uncertain outbound intents of `messages`
    /// (state `failed` or `unknown`), one per message that has one, in no particular order.
    async fn failure_reasons(
        &mut self,
        messages: &[MessageId],
    ) -> Result<Vec<(MessageId, String)>, AppError>;
    /// How many public replies the agent drafted on `capability` since `since`, as its
    /// `daily_ops_cap` counts them: outbox rows created at or after `since` whose intent is a
    /// public item's public reply (`intent.public.visibility` = `"public"`) drafted by an agent
    /// (`intent.public.drafted_by.kind` = `"agent"`), in any state but `refused` (held, queued,
    /// in flight, sent, failed or uncertain alike). The caller holds the capability's lock
    /// (`CapabilityRepo::lock`), so the count and the row it lets in are one reservation.
    async fn agent_public_replies_since(
        &mut self,
        capability: CapabilityId,
        since: OffsetDateTime,
    ) -> Result<u32, AppError>;
    /// The states of public item `item`'s replies of `visibility` that are not settled yet, row
    /// `except` left out (the one being claimed or approved): the outbox rows whose intent names
    /// the item (`intent.public.item_id`) with that visibility (`intent.public.visibility`), in
    /// state `held`, `queued`, `sending` or `unknown`, one state per row, in no particular order.
    /// What the reply fence refuses another reply for (`reply_in_flight`). The caller holds the
    /// workspace's inbox lock, so the answer and the row it lets in are one reservation.
    async fn public_replies_in_flight(
        &mut self,
        item: PublicItemId,
        visibility: Visibility,
        except: Option<Uuid>,
    ) -> Result<Vec<String>, AppError>;
    /// The outbox row that sends outbound message `message`, if any (the oldest, should there be
    /// more than one).
    async fn for_message(&mut self, message: MessageId) -> Result<Option<OutboxRow>, AppError>;
    /// [`OutboxRepo::for_message`] of each of `messages` that has a row, in one read (a page of a
    /// conversation's messages).
    async fn for_messages(&mut self, messages: &[MessageId]) -> Result<Vec<OutboxRow>, AppError>;
    /// Capability `capability`'s uncertain public replies: its outbox rows in state `unknown` whose
    /// intent names a public item (`intent.public.item_id`), the most recently updated first, at
    /// most `limit`. Only that capability's: uncertain rows of other capabilities or channels,
    /// which may never settle, never take their places.
    async fn uncertain_public_replies(
        &mut self,
        capability: CapabilityId,
        limit: u32,
    ) -> Result<Vec<OutboxRow>, AppError>;
}

impl MergeSnapshot {
    /// Stable original-to-survivor mapping; the oldest conversation keeps its state/executor.
    pub fn conversation_targets(
        &self,
    ) -> std::collections::BTreeMap<ConversationId, ConversationId> {
        self.conversations
            .iter()
            .map(|c| {
                let keep = self
                    .conversations
                    .iter()
                    .filter(|other| other.capability_id == c.capability_id)
                    .min_by_key(|other| (other.created_at, other.id))
                    .expect("conversation itself");
                (c.id, keep.id)
            })
            .collect()
    }
}

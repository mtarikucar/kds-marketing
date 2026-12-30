//! The sales module's persistence (`usecases::sales`, migration `0078_sales`): the workspace's
//! own stages after a sale ([`StageRow`], one list with the inbox's stages before it), the
//! orders that go through them ([`OrderRow`]) and the approvals a customer or a person gives on
//! anything shown to them ([`ApprovalRow`], shared by every module that asks for one).
//!
//! Contracts every adapter keeps:
//! - An order is named by its request key in its workspace: a second order of a taken key is
//!   not stored ([`SalesRepo::insert_order`] answers `false`).
//! - An order belongs to a journey of the workspace; an approval names its subject by kind and
//!   id only.
//! - The repositories never read a clock: every time comes from the caller.

use async_trait::async_trait;
use jt_inbox::JourneyId;
use jt_ledger::Actor;
use jt_tenancy::WorkspaceId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// The most stages a workspace's list after the sale holds.
pub const MAX_STAGES: usize = 20;
/// The most orders one list returns.
pub const MAX_ORDER_PAGE: u32 = 200;
/// The most steps one order's history keeps (the oldest go first).
pub const MAX_HISTORY: usize = 100;

/// One stage after the sale, as the workspace named it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageRow {
    /// Its key: `^[a-z][a-z0-9_]{1,31}$`, unique in the list.
    pub key: String,
    /// What the workspace calls it: 1 to 60 characters.
    pub label: String,
    /// An approval of the order must be given before the order leaves this stage.
    #[serde(default)]
    pub needs_approval: bool,
    /// Something must be paid before the order leaves this stage.
    #[serde(default)]
    pub needs_payment: bool,
    /// The whole amount must be paid before the order leaves this stage.
    #[serde(default)]
    pub needs_full_payment: bool,
}

/// A step an order took.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStep {
    /// `opened`, `moved`, `paid`, `cancelled`.
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_minor: Option<i64>,
    /// Why, in the words of whoever did it: up to 500 characters.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// An order: what was sold on a journey and where it stands after the sale.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderRow {
    pub id: Uuid,
    pub workspace_id: WorkspaceId,
    pub journey_id: JourneyId,
    pub request_key: String,
    pub product: String,
    pub amount_minor: i64,
    pub currency: String,
    pub paid_minor: i64,
    /// Its stage's key in the workspace's list.
    pub stage: String,
    pub history: Vec<OrderStep>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    /// When it reached the list's last stage or was cancelled.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub closed_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub cancelled: bool,
    /// Where the customer says they heard of the business, one of
    /// `usecases::sales::HEARD_FROM`; `None` until somebody asked.
    #[serde(default)]
    pub heard_from: Option<String>,
    /// The discount code it came with (`0092_board`), as the campaign writes it.
    #[serde(default)]
    pub code: Option<String>,
    /// What the customer was asked for once it was done, and what they answered.
    #[serde(default)]
    pub thanks: Option<Thanks>,
}

/// What became of asking a customer for a video or photo and a word about what they bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThanksState {
    /// Asked, no answer yet. Nobody is asked twice.
    Asked,
    Given,
    Refused,
    /// No channel would carry the message.
    Unreachable,
}

/// The asking after an order and its answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thanks {
    pub state: ThanksState,
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    /// The files of the library they sent; the permission stays with each file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material_ids: Vec<jt_studio::MaterialId>,
    /// What they said of it, in their own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// 1 to 5, when they gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stars: Option<u8>,
    /// Whether they allowed their words to be shown.
    #[serde(default)]
    pub may_share: bool,
    /// The answer that allowed it, word for word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// The last day their files and words may be used.
    #[serde(
        default,
        with = "jt_studio::time_compat::date_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<time::Date>,
    pub by: Actor,
}

/// What an approval's answer was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalAnswer {
    Approved,
    /// Changes asked for: a new version is shown again.
    Changes,
    Rejected,
}

/// Who gave an approval's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Approver {
    /// The customer, in a message the person or agent read (its id, when there is one).
    Customer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_id: Option<Uuid>,
    },
    /// A person of the workspace.
    Member { user_id: Uuid },
}

/// Something shown for approval (a proof, a contract, a design, a content) and its answer. One
/// record for every module that asks for one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRow {
    pub id: Uuid,
    pub workspace_id: WorkspaceId,
    /// What it is about: `order`, `design`, `content`, or another module's word.
    pub subject_kind: String,
    pub subject_id: String,
    /// Which version of it was shown: 1 to 60 characters.
    pub version: String,
    /// The file shown, as the module that keeps it names it.
    #[serde(default)]
    pub file_ref: Option<String>,
    /// What was asked: up to 1000 characters.
    #[serde(default)]
    pub question: String,
    pub asked_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    #[serde(default)]
    pub answer: Option<ApprovalAnswer>,
    #[serde(default)]
    pub approver: Option<Approver>,
    /// The answer's words: up to 1000 characters.
    #[serde(default)]
    pub note: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub answered_at: Option<OffsetDateTime>,
}

#[async_trait]
pub trait SalesRepo: Send + Sync {
    /// The workspace's stages after the sale; none before it set them.
    async fn stages(&mut self) -> Result<Option<Vec<StageRow>>, AppError>;
    /// Replaces the list whole.
    /// Whether customers are asked for a video and a word once their order is done; off until a
    /// person turns it on.
    async fn asks_customers(&mut self) -> Result<bool, AppError>;
    /// Turns the asking on or off. The stages come first: `NOT_FOUND` without them.
    async fn set_asks_customers(&mut self, on: bool, at: OffsetDateTime) -> Result<(), AppError>;
    async fn save_stages(
        &mut self,
        stages: &[StageRow],
        at: OffsetDateTime,
    ) -> Result<(), AppError>;
    /// Stores a new order; `false` when its request key is taken (nothing is written).
    async fn insert_order(&mut self, row: &OrderRow) -> Result<bool, AppError>;
    async fn order(&mut self, id: Uuid) -> Result<Option<OrderRow>, AppError>;
    /// [`SalesRepo::order`], locked until the bundle ends.
    async fn lock_order(&mut self, id: Uuid) -> Result<Option<OrderRow>, AppError>;
    async fn order_by_request(&mut self, key: &str) -> Result<Option<OrderRow>, AppError>;
    /// Writes order `row.id` as `row` says. `NOT_FOUND` when there is none.
    async fn save_order(&mut self, row: &OrderRow) -> Result<(), AppError>;
    /// At most `limit` orders, the one changed last first: open ones only when `open`.
    async fn orders(&mut self, open: bool, limit: u32) -> Result<Vec<OrderRow>, AppError> {
        self.orders_after(open, limit, None).await
    }
    /// [`SalesRepo::orders`], those that follow the order changed at `after`'s time with its id.
    async fn orders_after(
        &mut self,
        open: bool,
        limit: u32,
        after: Option<(OffsetDateTime, Uuid)>,
    ) -> Result<Vec<OrderRow>, AppError>;
    /// The open orders, the longest untouched first.
    async fn quietest_orders(&mut self, limit: u32) -> Result<Vec<OrderRow>, AppError>;
    async fn orders_for_journey(&mut self, journey: JourneyId) -> Result<Vec<OrderRow>, AppError>;
    async fn insert_approval(&mut self, row: &ApprovalRow) -> Result<(), AppError>;
    async fn approval(&mut self, id: Uuid) -> Result<Option<ApprovalRow>, AppError>;
    async fn save_approval(&mut self, row: &ApprovalRow) -> Result<(), AppError>;
    /// A subject's approvals, the oldest first.
    async fn approvals_for(
        &mut self,
        subject_kind: &str,
        subject_id: &str,
    ) -> Result<Vec<ApprovalRow>, AppError>;
    /// [`Self::approvals_for`] of several subjects of one kind; one read in the database.
    async fn approvals_of(
        &mut self,
        subject_kind: &str,
        subject_ids: &[String],
    ) -> Result<Vec<ApprovalRow>, AppError> {
        let mut out = Vec::new();
        for id in subject_ids {
            out.extend(self.approvals_for(subject_kind, id).await?);
        }
        Ok(out)
    }
}

//! The showcase: modules a business built and offers to other businesses (`usecases::showcase`,
//! migration `0099_showcase`).
//!
//! Contracts every adapter keeps:
//! - An offer belongs to its seller. Another workspace sees it, and only its listed version,
//!   while it is listed and not withdrawn.
//! - A quote is seen by its buyer and its seller alone; a taking by its buyer. The seller learns
//!   how many took an offer, never who.
//! - The repositories never read a clock: every time comes from the caller.

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use jt_tenancy::{UserId, WorkspaceId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;
use crate::usecases::modules::Blueprint;

/// How an offer is had.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Pricing {
    Free,
    /// A fixed price, in kuruş.
    Price {
        price_minor: i64,
    },
    /// The seller names a price to each business that asks.
    Quote,
}

/// Where a version stands with the showcase's reviewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionState {
    Pending,
    Listed,
    Refused,
}

impl VersionState {
    pub fn key(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Listed => "listed",
            Self::Refused => "refused",
        }
    }
}

/// What a version carries to the business that takes it. No record of the seller is in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub blueprint: Blueprint,
    /// For a module that runs its own code: the code, and what it said of itself when it was
    /// offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<PackedCode>,
    /// How it was made, in its maker's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub making: Option<Making>,
}

/// What the way of working leaves behind: the question asked and settled, the stories and what
/// proves each, the review. Its maker writes it; the inspection checks what a machine can.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Making {
    /// Whose problem it solves, and which.
    #[serde(default)]
    pub problem: String,
    #[serde(default)]
    pub decisions: Vec<Decision>,
    #[serde(default)]
    pub stories: Vec<Story>,
    /// What it does not do.
    #[serde(default)]
    pub out_of_scope: String,
    #[serde(default)]
    pub review: TwoReviews,
    /// How whoever takes it reaches its maker; they read it.
    #[serde(default)]
    pub support: String,
    /// What of it was written by others, with its licence; or that nothing was.
    #[serde(default)]
    pub sources: String,
}

/// A question settled before the work began.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub asked: String,
    pub decided: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Story {
    /// What somebody can do with it.
    pub wants: String,
    /// The name of the test that shows it; for a module without code, what was seen when it was tried.
    pub proof: String,
}

/// The two reviews, each with what it found and what became of that.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwoReviews {
    /// Against the rules modules are written by.
    #[serde(default)]
    pub rules: String,
    /// Against what was asked for.
    #[serde(default)]
    pub request: String,
}

/// What one look of the inspection came to, the gravest last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Passed,
    /// Not met, and the limit is Jeeta's own: nothing its maker could change.
    Jeetas,
    /// For the reviewer's eyes.
    Look,
    /// It does not go on.
    Failed,
}

/// Which of the four sets of criteria a check belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Criteria {
    /// The 22 questions every module answers.
    Standards,
    /// The way of working: settle, specify, test first, review.
    Method,
    /// Modules that stand alone and meet through topics.
    Architecture,
    /// What a software product is measured by elsewhere.
    Product,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub criteria: Criteria,
    pub asks: String,
    pub verdict: Verdict,
    /// What was found, and for a failure what to do about it.
    pub found: Vec<String>,
}

/// What the automatic inspection of a version came to ([`crate::usecases::showcase_gate`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inspection {
    /// The number of the rules it was held against.
    pub rules: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Whether nothing failed.
    pub passed: bool,
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackedCode {
    pub code: String,
    pub tests: String,
    /// The Jeeta tools it may ask for.
    pub uses: Vec<String>,
    /// What it does with nobody there, in the seller's words.
    pub does: Vec<String>,
    /// The titles of its screens.
    pub screens: Vec<String>,
    /// The seller says that it keeps records of people's health: it runs on Jeeta's own server only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub health_records: bool,
}

/// A module on offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: Uuid,
    /// The seller.
    pub workspace_id: WorkspaceId,
    /// The module its latest version was made from.
    pub module_id: String,
    pub latest_version: i32,
    /// The version other businesses see and take.
    pub listed_version: Option<i32>,
    pub withdrawn: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// One version of an offer; its words and its package never change after it was sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferVersion {
    pub workspace_id: WorkspaceId,
    pub offer_id: Uuid,
    pub version: i32,
    pub seller_name: String,
    pub title: String,
    pub summary: String,
    pub pricing: Pricing,
    /// What is new in it.
    pub note: String,
    pub package: Package,
    pub digest: String,
    /// What the automatic inspection found; `None` for one sent before there was one.
    #[serde(default)]
    pub inspection: Option<Inspection>,
    pub state: VersionState,
    /// Why it was refused.
    pub reason: Option<String>,
    pub decided_by: Option<UserId>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Where a request for a price stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteState {
    /// The buyer asked; the seller has not answered.
    Asked,
    /// The seller named a price.
    Answered,
    /// The buyer said yes; the money is still to be received.
    Accepted,
    /// The buyer may take the module.
    Open,
    /// One of the two said no.
    Closed,
}

impl QuoteState {
    pub fn key(self) -> &'static str {
        match self {
            Self::Asked => "asked",
            Self::Answered => "answered",
            Self::Accepted => "accepted",
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

/// A business asking the price of an offer, and what was agreed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub id: Uuid,
    /// The buyer.
    pub workspace_id: WorkspaceId,
    pub seller_workspace_id: WorkspaceId,
    pub offer_id: Uuid,
    pub title: String,
    pub buyer_name: String,
    /// What the buyer needs, in their words.
    pub message: String,
    pub state: QuoteState,
    /// The price named, in kuruş; 0 is free of charge.
    pub price_minor: Option<i64>,
    /// What the seller wrote beside the price, or why one of the two said no.
    pub answer: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// An offer a business took: which version stands in its workspace, under which module id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taking {
    /// The buyer.
    pub workspace_id: WorkspaceId,
    pub offer_id: Uuid,
    pub seller_workspace_id: WorkspaceId,
    pub version: i32,
    pub module_id: String,
    /// Set while the business tries the module before it buys it: when the trial ends.
    #[serde(with = "time::serde::rfc3339::option")]
    pub trial_until: Option<OffsetDateTime>,
    /// The module was taken out again: the trial was over, or the money went back. The row stays,
    /// so that an offer is tried once.
    pub ended: bool,
    /// The business keeps this version: newer ones do not arrive by themselves.
    #[serde(default)]
    pub keeps_version: bool,
    /// Since when it is not in use here, as far as its records count.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub gone_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub taken_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Who stands behind a business that sells, and what the reviewer checked of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seller {
    /// Its owners today.
    pub owners: Vec<SellerOwner>,
    pub check: Option<SellerCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SellerOwner {
    pub user_id: UserId,
    pub email: String,
}

/// The reviewer's word that they know who a seller is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SellerCheck {
    /// Who it is and how that was seen, in the reviewer's words.
    pub who: String,
    /// The owners it was given for.
    pub owners: Vec<UserId>,
    pub by_user: UserId,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

impl Seller {
    /// Whether the reviewer knows who everybody is that owns it now.
    pub fn is_known(&self) -> bool {
        let known = |c: &SellerCheck| self.owners.iter().all(|o| c.owners.contains(&o.user_id));
        !self.owners.is_empty() && self.check.as_ref().is_some_and(known)
    }
}

/// A version that runs nowhere any more: the showcase's reviewer stopped it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    pub offer_id: Uuid,
    pub version: i32,
    pub seller_workspace_id: WorkspaceId,
    pub why: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

impl Stop {
    /// Whether it is that version of the offer whose id is written `offer`.
    pub fn is_of(&self, offer: &str, version: i64) -> bool {
        self.offer_id.to_string() == offer && i64::from(self.version) == version
    }
}

/// What the active businesses have, for counting it.
#[derive(Clone, Debug, Default)]
pub struct Use {
    /// The stored module registry of each (`None`: it has no row).
    pub registries: Vec<(WorkspaceId, Option<serde_json::Value>)>,
    /// What each took of another's, or tries: nothing that ended.
    pub takings: Vec<Taking>,
    /// When each offer was first listed.
    pub first_listed: HashMap<Uuid, OffsetDateTime>,
}

/// Who is paid for a business's sold modules, and what a buyer reads of the seller before paying.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayoutAccount {
    pub workspace_id: WorkspaceId,
    /// The seller's legal name, which is also the bank account's holder.
    pub name: String,
    pub iban: String,
    pub address: String,
    /// The e-mail or telephone a buyer reaches the seller on.
    pub contact: String,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Where the buyer's money stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    /// The payer has not paid yet.
    Waiting,
    Paid,
    /// A refund was asked for and its answer never came: it may have been done.
    Refunding,
    Refunded,
}

/// Where the seller's share stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    /// Not asked for yet, or refused by the payment company (`transfer_reason`).
    None,
    /// Asked for; no answer yet, so it may have been done.
    Sending,
    Sent,
    /// The payment company says it is in the seller's account.
    Arrived,
}

/// A paid module being bought, once its money goes through the payment company
/// (`ports::payments`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub id: Uuid,
    /// The buyer.
    pub workspace_id: WorkspaceId,
    pub seller_workspace_id: WorkspaceId,
    pub offer_id: Uuid,
    pub title: String,
    /// The seller as [`PayoutAccount`] had it when the order was made.
    pub seller_name: String,
    pub seller_address: String,
    pub seller_contact: String,
    pub amount_minor: i64,
    /// What of `amount_minor` goes to the seller.
    pub seller_minor: i64,
    /// Who pays; the seller makes out the invoice to them.
    pub payer_name: String,
    pub payer_email: String,
    pub payer_phone: String,
    pub payer_address: String,
    pub state: OrderState,
    /// How many times the payment page was opened: each has its own number at the company.
    pub attempts: i32,
    /// The number the payment came in under.
    pub paid_no: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub paid_at: Option<OffsetDateTime>,
    /// When the module was put into the buyer's workspace.
    #[serde(with = "time::serde::rfc3339::option")]
    pub installed_at: Option<OffsetDateTime>,
    pub transfer: TransferState,
    pub transfer_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Who is paid and who pays stay out of logs.
impl fmt::Debug for PayoutAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PayoutAccount")
            .field("workspace_id", &self.workspace_id)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Order {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Order")
            .field("id", &self.id)
            .field("state", &self.state)
            .field("transfer", &self.transfer)
            .finish_non_exhaustive()
    }
}

#[async_trait]
pub trait ShowcaseRepo: Send + Sync {
    /// The other businesses' listed offers with their listed version, the newest first. One taken
    /// off the showcase is still listed for a workspace whose quote its seller opened, or that
    /// paid for it.
    async fn listed(&mut self) -> Result<Vec<(Offer, OfferVersion)>, AppError>;
    /// An offer this workspace may see: its own, or a listed one.
    async fn offer(&mut self, id: Uuid) -> Result<Option<Offer>, AppError>;
    /// The workspace's own offers, the newest first.
    async fn own(&mut self) -> Result<Vec<Offer>, AppError>;
    /// One of the workspace's own offers, locked.
    async fn lock_own(&mut self, id: Uuid) -> Result<Option<Offer>, AppError>;
    /// Adds or replaces the workspace's own offer.
    async fn save_offer(&mut self, offer: &Offer) -> Result<(), AppError>;
    /// Adds a version to the workspace's own offer.
    async fn add_version(&mut self, version: &OfferVersion) -> Result<(), AppError>;
    /// A version this workspace may see: of its own offer, or the listed one of another's.
    async fn version(
        &mut self,
        offer: Uuid,
        version: i32,
    ) -> Result<Option<OfferVersion>, AppError>;
    /// How many businesses have the workspace's own offer; one that only tries it does not count.
    async fn takers(&mut self, offer: Uuid) -> Result<i64, AppError>;
    /// What this workspace took.
    async fn takings(&mut self) -> Result<Vec<Taking>, AppError>;
    /// The stopped versions of what this workspace took or offers.
    async fn stops(&mut self) -> Result<Vec<Stop>, AppError>;
    /// Adds or replaces what this workspace took.
    async fn save_taking(&mut self, taking: &Taking) -> Result<(), AppError>;
    /// The quotes this workspace asked for or was asked for, the newest first.
    async fn quotes(&mut self) -> Result<Vec<Quote>, AppError>;
    /// One of them, locked.
    async fn lock_quote(&mut self, id: Uuid) -> Result<Option<Quote>, AppError>;
    /// Adds a quote; `false` when the buyer has one on the offer that is not closed.
    async fn add_quote(&mut self, quote: &Quote) -> Result<bool, AppError>;
    /// Writes a quote's state, price and answer.
    async fn save_quote(&mut self, quote: &Quote) -> Result<(), AppError>;
    /// Who is paid for what this workspace sells.
    async fn payout(&mut self) -> Result<Option<PayoutAccount>, AppError>;
    async fn save_payout(&mut self, account: &PayoutAccount) -> Result<(), AppError>;
    /// Adds an order of this workspace; the platform alone changes it afterwards.
    async fn add_order(&mut self, order: &Order) -> Result<(), AppError>;
    /// The orders this workspace gave or got, the newest first.
    async fn orders(&mut self) -> Result<Vec<Order>, AppError>;
}

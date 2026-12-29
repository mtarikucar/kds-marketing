//! The showcase: modules a business built and offers to other businesses (`usecases::showcase`,
//! migration `0100_showcase`).
//!
//! Contracts every adapter keeps:
//! - An offer belongs to its seller. Another workspace sees it, and only its listed version,
//!   while it is listed and not withdrawn.
//! - A quote is seen by its buyer and its seller alone; a taking by its buyer. The seller learns
//!   how many took an offer, never who.
//! - The repositories never read a clock: every time comes from the caller.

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

impl Offer {
    pub fn is_listed(&self) -> bool {
        self.listed_version.is_some() && !self.withdrawn
    }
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
    #[serde(with = "time::serde::rfc3339")]
    pub taken_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

#[async_trait]
pub trait ShowcaseRepo: Send + Sync {
    /// The other businesses' listed offers with their listed version, the newest first.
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
    /// How many businesses took the workspace's own offer.
    async fn takers(&mut self, offer: Uuid) -> Result<i64, AppError>;
    /// What this workspace took.
    async fn takings(&mut self) -> Result<Vec<Taking>, AppError>;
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
}

//! The showcase: a business offers a module it built to other businesses, free, for a price
//! or by quote
//! (migration `0099_showcase`).
//!
//! 1. The seller sends a version ([`offer`]); it waits for the showcase's reviewer ([`review`]).
//! 2. Once listed, every other business sees it ([`list`], [`get`]) and what it would do in its
//!    own workspace.
//! 3. A free one is taken at once ([`take`]). For one by quote the buyer asks ([`quote_ask`]),
//!    the seller names a price ([`quote_answer`]), the buyer says yes ([`quote_decide`]) and the
//!    seller opens it when the money is there ([`quote_open`]).
//!    One with a fixed price is bought in Jeeta ([`super::showcase_sales`]). Before that the
//!    buyer may try it for [`TRIAL`] ([`try_module`]).
//!    A module that runs its own code never runs on this alone: it is tried on a copy of the
//!    buyer's records and waits for their owner's yes ([`super::own_code::bring`]), with a box
//!    and a records file of its own. Whoever takes it can read its code.
//! 4. A newer version reaches the businesses that took the module when each of them takes it, or by
//!    itself when it runs its own code, once the owner agreed if it may do more ([`super::showcase_updates`]).
//!
//! What crosses from one business to another is the module's definition and the words of an offer
//! or a quote. No record crosses, in either direction, and a seller learns how many took a module,
//! not who, unless that business asked it for a price.
//!
//! Offering, asking, answering and reviewing speak for a business to another, so a person does
//! them (`human_required` for an agent, which then carries out the person's own answer).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use jt_ledger::{Actor, LedgerEntry, Subject};
use jt_tenancy::{Permission, WorkspaceId};

use super::knowledge::{conflict, person};
use super::modules::{self, Blueprint, InstallInput};
use super::own_code::{self, Touch};
use super::showcase_sales::{self, OrderOut, PayoutOut};
use super::showcase_scan::{self, Finding};
use super::showcase_updates;
use super::{Deps, action, hash_token, invalid, ledger_entry};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::own_code::{Code, Origin, Status};
use crate::ports::showcase::{
    Offer, OfferVersion, Order, OrderState, Package, PackedCode, Pricing, Quote, QuoteState,
    Seller, SellerCheck, Stop, Taking, VersionState,
};
use crate::ports::{PlatformRepos, TenantRepos};

/// The currency of every price on the showcase.
pub const CURRENCY: &str = "TRY";
/// The highest price, in minor units.
pub const MAX_PRICE_MINOR: i64 = 100_000_000;
/// The lowest fixed price, in minor units.
pub const MIN_PRICE_MINOR: i64 = 1_000;
/// How long a business tries a module it would pay for.
pub const TRIAL: Duration = Duration::days(7);
/// Over how long the reviewer sees how much a module ran.
pub const COUNTED: Duration = Duration::days(30);
/// The most characters of a step shown to a business that may not take the module yet.
const STEP_PREVIEW: usize = 80;

// ---------------------------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferInput {
    pub module_id: String,
    /// The offer this is the next version of, when the module has another id than the version
    /// before: a changed module is a new identity in its workspace (`modules::install`).
    #[serde(default)]
    pub offer_id: Option<Uuid>,
    pub title: String,
    pub summary: String,
    pub pricing: Pricing,
    #[serde(default)]
    pub note: String,
    /// The seller knows that whoever takes the module can read its code; needed for one that runs
    /// its own.
    #[serde(default)]
    pub code_is_read: bool,
    /// Whether it keeps records of people's health; needed for one that runs its own code.
    #[serde(default)]
    pub health_records: Option<bool>,
    /// What its maker answers for it (`usecases::quality`), over what the version before and the
    /// module itself said already.
    #[serde(default)]
    pub answers: super::quality::Answers,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckSellerInput {
    /// `false` takes the check back.
    pub known: bool,
    /// Who it is and how that was seen; needed with `known`.
    #[serde(default)]
    pub who: Option<String>,
    /// The owners the reviewer saw ([`SellerOut::owners`]); needed with `known`.
    #[serde(default)]
    pub owners: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeInput {
    /// The id the module gets here; left out, its own, or a free one like it when that is used.
    #[serde(default)]
    pub module_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskInput {
    pub message: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerInput {
    /// The price in minor units; 0 gives it free of charge.
    #[serde(default)]
    pub price_minor: Option<i64>,
    /// Says no to the request instead of naming a price.
    #[serde(default)]
    pub turn_down: bool,
    #[serde(default)]
    pub answer: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideInput {
    pub accept: bool,
    /// The price the buyer says yes to, as the quote shows it.
    #[serde(default)]
    pub price_minor: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewInput {
    pub version: i32,
    pub list: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopInput {
    pub version: i32,
    /// `false`: it may run again.
    pub stop: bool,
    /// Why, for the businesses that have it and for its seller.
    #[serde(default)]
    pub reason: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Outputs
// ---------------------------------------------------------------------------------------------

/// An offer as another business sees it.
#[derive(Clone, Debug, Serialize)]
pub struct CardOut {
    pub offer_id: Uuid,
    pub title: String,
    pub summary: String,
    pub seller: String,
    pub pricing: Pricing,
    pub version: i32,
    /// The kinds it takes in and puts out: what it would join in a workspace's flow.
    pub consumes: Vec<String>,
    pub produces: Vec<String>,
    /// The version this workspace has, and the module it is here.
    pub taken: Option<TakenOut>,
    /// Whether it runs its own code: then this workspace's owner says yes to it before it runs.
    pub runs_code: bool,
    /// Whether this workspace may take the listed version now.
    pub can_take: bool,
    /// Whether it may try the module first, for [`TRIAL`]; once per offer.
    pub can_try: bool,
    /// This workspace's own open request for a price.
    pub quote: Option<QuoteOut>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TakenOut {
    pub version: i32,
    pub module_id: String,
    /// Whether the listed version is newer.
    pub newer: bool,
    /// Whether it runs; one with its own code does so once the owner said yes to it.
    pub runs: bool,
    /// The proposal that waits for this workspace's owner (`code.decide`).
    pub waits: Option<i64>,
    /// While it is only tried: when the trial ends and the module is taken out again.
    #[serde(with = "time::serde::rfc3339::option")]
    pub trial_until: Option<OffsetDateTime>,
    /// It keeps this version; otherwise a newer one that may do no more arrives by itself.
    pub keeps_version: bool,
}

/// One of the workspace's own offers.
#[derive(Clone, Debug, Serialize)]
pub struct OwnOut {
    pub offer_id: Uuid,
    pub module_id: String,
    pub title: String,
    pub summary: String,
    pub pricing: Pricing,
    pub latest_version: i32,
    pub state: VersionState,
    pub reason: Option<String>,
    pub listed_version: Option<i32>,
    pub withdrawn: bool,
    /// How many businesses took it.
    pub takers: i64,
    /// Its versions that the reviewer stopped everywhere, with why.
    pub stopped: Vec<StoppedOut>,
    /// What its maker answered for the latest version; the next one starts from it.
    pub answers: super::quality::Answers,
}

#[derive(Clone, Debug, Serialize)]
pub struct StoppedOut {
    pub version: i32,
    pub why: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct QuoteOut {
    pub quote_id: Uuid,
    pub offer_id: Uuid,
    pub title: String,
    /// Whether this workspace is the one that sells.
    pub selling: bool,
    pub buyer: String,
    pub message: String,
    pub state: QuoteState,
    pub price_minor: Option<i64>,
    pub currency: &'static str,
    pub answer: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShowcaseOut {
    pub offers: Vec<CardOut>,
    pub own: Vec<OwnOut>,
    /// The modules here that came from another business; this one does not offer them.
    pub taken_modules: Vec<String>,
    /// The modules here that run their own code: whoever takes one can read it.
    pub code_modules: Vec<String>,
    /// The requests for a price, asked here and asked of here.
    pub quotes: Vec<QuoteOut>,
    /// The paid modules bought here and sold from here.
    pub orders: Vec<OrderOut>,
    /// Who is paid for what this workspace sells; only for who may change it.
    pub payout: Option<PayoutOut>,
    /// Whether Jeeta can charge a fixed price.
    pub prices_open: bool,
    /// Whether whoever asks answers for what goes on the showcase (`showcase.reviews`).
    pub reviewer: bool,
    /// Whether the reviewer knows who owns this business: before that no module of it that runs its
    /// own code is listed.
    pub seller_known: bool,
}

/// An offer in full: what is in it and what it would do in this workspace.
#[derive(Clone, Debug, Serialize)]
pub struct DetailOut {
    #[serde(flatten)]
    pub card: CardOut,
    /// The name the module has once it is taken.
    pub name: String,
    pub description: String,
    pub note: String,
    /// The steps of its work; only their headings until the module may be taken.
    pub steps: Vec<String>,
    pub requirements: Vec<String>,
    /// Which of the requirements this workspace has not connected.
    pub missing: Vec<String>,
    /// The module here it cannot stand beside: both bring the same kind of record in different
    /// formats.
    pub clashes_with: Option<String>,
    /// For a module that runs its own code: what it may do here.
    pub code: Option<CodeOut>,
    /// How it answers the questions every module answers.
    pub answers: Vec<super::quality::AnswerOut>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CodeOut {
    /// The Jeeta tools it may ask for, each as whoever uses the module.
    pub touches: Vec<Touch>,
    /// What it does with nobody there.
    pub does: Vec<String>,
    pub screens: Vec<String>,
    /// Its seller says it keeps records of people's health.
    pub health_records: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TakeOut {
    pub module_id: String,
    pub version: i32,
    /// Set for a trial: when it ends.
    #[serde(with = "time::serde::rfc3339::option")]
    pub trial_until: Option<OffsetDateTime>,
    /// For a module that runs its own code: the proposal that waits for this workspace's owner
    /// (`code.decide`). Nothing of it runs before their yes.
    pub proposal: Option<i64>,
}

/// A version the reviewer answers for, with everything in it.
#[derive(Clone, Debug, Serialize)]
pub struct ReviewOut {
    pub offer_id: Uuid,
    pub version: i32,
    pub seller: String,
    pub title: String,
    pub summary: String,
    pub pricing: Pricing,
    pub note: String,
    /// The version other businesses have now.
    pub listed_version: Option<i32>,
    pub blueprint: Blueprint,
    /// How it answers the questions every module answers.
    pub answers: Vec<super::quality::AnswerOut>,
    /// Its own code and tests, while it waits for the answer.
    pub code: Option<PackedCode>,
    /// What that code may do where it is taken.
    pub touches: Vec<Touch>,
    /// The seller says it keeps records of people's health.
    pub health_records: bool,
    /// Who sells it; for a module that runs its own code.
    pub seller_is: Option<SellerOut>,
    /// What a machine sees in its code and tests, while it waits.
    pub findings: Vec<Finding>,
    /// How many more it saw than `findings` tells.
    pub findings_left_out: usize,
    /// What it does not share with the version listed before it, while it waits.
    pub news: Option<NewsOut>,
}

/// The business behind a module that runs its own code, for the reviewer.
#[derive(Clone, Debug, Serialize)]
pub struct SellerOut {
    /// Whether everybody who owns it now was checked.
    pub known: bool,
    /// Who the reviewer said it is, also when somebody else owns it since.
    pub who: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub checked_at: Option<OffsetDateTime>,
    /// The addresses of its owners.
    pub owners: Vec<String>,
    /// Who is paid for what it sells, as it said itself.
    pub name: Option<String>,
    pub address: Option<String>,
    pub contact: Option<String>,
}

/// A version beside the one listed before it.
#[derive(Clone, Debug, Serialize)]
pub struct NewsOut {
    pub since: i32,
    /// Whether it may do more than that one in any way, also by letting more people press
    /// something: then every business that has it is asked before it arrives.
    pub may_do_more: bool,
    /// What it may do that the other may not.
    pub touches: Vec<Touch>,
    /// What it does with nobody there that the other does not.
    pub does: Vec<String>,
    pub consumes: Vec<String>,
    pub produces: Vec<String>,
    /// The lines of its code that differ, three around each: `+` new, `-` gone.
    pub code: String,
    pub tests: String,
}

/// A version with code of its own that is in the store, somewhere taken, or stopped, and how much
/// it ran over [`COUNTED`] in the businesses that have it.
#[derive(Clone, Debug, Serialize)]
pub struct RunningOut {
    pub offer_id: Uuid,
    /// `None`: nobody knows; whoever has it changed it before that was kept.
    pub version: Option<i32>,
    pub title: String,
    pub seller: String,
    /// In how many businesses it ran.
    pub businesses: usize,
    pub runs: i64,
    pub seconds: i64,
    /// The days it ran on, in all businesses together, the newest first.
    pub days: Vec<DayOut>,
    /// Why it was stopped; it runs nowhere then.
    pub stopped: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DayOut {
    /// `2026-12-30`, UTC.
    pub day: String,
    pub runs: i64,
    pub seconds: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReviewsOut {
    /// The versions that run their own code, the one that ran the longest first.
    pub running: Vec<RunningOut>,
    pub waiting: Vec<ReviewOut>,
    /// What is on the showcase now; the reviewer may take it off.
    pub listed: Vec<ReviewOut>,
    /// Every sale that was paid, the newest first; the reviewer may give the money back.
    pub sales: Vec<OrderOut>,
}

// ---------------------------------------------------------------------------------------------
// Shared pieces
// ---------------------------------------------------------------------------------------------

pub(super) fn text(field: &str, raw: &str, most: usize, needed: bool) -> Result<String, AppError> {
    let v = raw.trim();
    if (needed && v.is_empty())
        || v.chars().count() > most
        || v.chars().any(|c| c.is_control() && c != '\n')
    {
        let least = i32::from(needed);
        return Err(invalid(
            field,
            &format!("{field}: {least} to {most} characters"),
        ));
    }
    Ok(v.to_owned())
}

fn price(raw: i64) -> Result<i64, AppError> {
    if (0..=MAX_PRICE_MINOR).contains(&raw) {
        Ok(raw)
    } else {
        Err(invalid(
            "price_minor",
            &format!("price_minor: 0 to {MAX_PRICE_MINOR}, in minor units"),
        ))
    }
}

pub(super) fn gone() -> AppError {
    AppError::not_found("no such offer in the store")
}

/// Whoever speaks for the business to another one: `capabilities.manage`, in person.
pub(super) fn speaks(ctx: &Ctx) -> Result<jt_tenancy::UserId, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    person(ctx)
}

fn quote_out(ctx: &Ctx, q: Quote) -> QuoteOut {
    QuoteOut {
        quote_id: q.id,
        offer_id: q.offer_id,
        title: q.title,
        selling: q.seller_workspace_id == ctx.workspace_id,
        buyer: q.buyer_name,
        message: q.message,
        state: q.state,
        price_minor: q.price_minor,
        currency: CURRENCY,
        answer: q.answer,
    }
}

/// What a workspace has of the showcase: what it took, asked for and paid for.
pub(super) struct Had {
    takings: Vec<Taking>,
    quotes: Vec<Quote>,
    orders: Vec<Order>,
    /// What of the offers' own code stands here, where it was asked for ([`own_code::from_offers`]).
    code: BTreeMap<String, own_code::Standing>,
}

pub(super) async fn had(repos: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Had, AppError> {
    let mine = ctx.workspace_id;
    let mut had = Had {
        takings: repos.showcase().takings().await?,
        quotes: repos.showcase().quotes().await?,
        orders: repos.showcase().orders().await?,
        code: BTreeMap::new(),
    };
    had.quotes.retain(|q| q.workspace_id == mine);
    had.orders.retain(|o| o.workspace_id == mine);
    Ok(had)
}

impl Had {
    pub(super) fn taking(&self, offer: Uuid) -> Option<&Taking> {
        self.takings.iter().find(|t| t.offer_id == offer)
    }

    fn standing(&self, offer: Uuid) -> own_code::Standing {
        self.code
            .get(&offer.to_string())
            .cloned()
            .unwrap_or_default()
    }

    /// Whether the module of `offer` belongs here: taken or tried and not over, or paid.
    fn ours(&self, offer: &str) -> bool {
        self.takings
            .iter()
            .any(|t| t.offer_id.to_string() == offer && !t.ended)
            || self
                .orders
                .iter()
                .any(|o| o.offer_id.to_string() == offer && o.state == OrderState::Paid)
    }

    /// The running trial of an offer whose code neither runs nor waits: it may be asked for again.
    fn idle_trial(&self, offer: Uuid, now: OffsetDateTime) -> Option<&Taking> {
        let code = self.standing(offer);
        self.taking(offer).filter(|t| {
            !t.ended
                && t.trial_until.is_some_and(|until| until > now)
                && !code.runs
                && code.waits.is_none()
        })
    }

    pub(super) fn paid(&self, order: Uuid) -> bool {
        self.orders
            .iter()
            .any(|o| o.id == order && o.state == OrderState::Paid)
    }

    /// Whether the module of `offer`, at `pricing`, may be taken for good: it is free, it was
    /// taken before (its newer versions come with it), the seller opened it, or it is paid.
    pub(super) fn may_take(&self, offer: Uuid, pricing: &Pricing) -> bool {
        *pricing == Pricing::Free
            || self
                .taking(offer)
                .is_some_and(|t| t.trial_until.is_none() && !t.ended)
            || self
                .quotes
                .iter()
                .any(|q| q.offer_id == offer && q.state == QuoteState::Open)
            || self
                .orders
                .iter()
                .any(|o| o.offer_id == offer && o.state == OrderState::Paid)
    }
}

fn card(ctx: &Ctx, o: &Offer, v: &OfferVersion, had: &Had) -> CardOut {
    let taking = had.taking(o.id);
    let can_take = had.may_take(o.id, &v.pricing);
    let runs_code = v.package.code.is_some();
    let code = had.standing(o.id);
    // With code, what runs says which version is here: a newer one may wait or have been refused.
    let here = |t: &Taking| match code.version.and_then(|n| i32::try_from(n).ok()) {
        Some(n) if runs_code => n,
        _ => t.version,
    };
    CardOut {
        offer_id: o.id,
        title: v.title.clone(),
        summary: v.summary.clone(),
        seller: v.seller_name.clone(),
        pricing: v.pricing.clone(),
        version: v.version,
        consumes: v.package.blueprint.consumes.clone(),
        produces: v.package.blueprint.produces.clone(),
        runs_code,
        taken: taking.filter(|t| !t.ended).map(|t| TakenOut {
            version: here(t),
            module_id: t.module_id.clone(),
            newer: v.version > here(t),
            runs: !runs_code || code.runs,
            waits: code.waits,
            trial_until: t.trial_until,
            keeps_version: t.keeps_version,
        }),
        can_take,
        can_try: !can_take
            && (taking.is_none() || (runs_code && had.idle_trial(o.id, ctx.now).is_some())),
        quote: had
            .quotes
            .iter()
            .find(|q| q.offer_id == o.id && q.state != QuoteState::Closed)
            .map(|q| quote_out(ctx, q.clone())),
    }
}

/// Whether whoever acts answers for the showcase: their account is one of
/// `JEETA_SHOWCASE_REVIEWERS`.
pub(super) async fn reviews_here(deps: &Deps, ctx: &Ctx) -> Result<bool, AppError> {
    let reviewers = deps.apps.showcase_reviewers();
    let Some(user) = super::acting_user(&ctx.actor).filter(|_| !reviewers.is_empty()) else {
        return Ok(false);
    };
    let mut repos = deps.uow.user().await?;
    let user = repos.users().find_by_id(user).await?;
    Ok(user.is_some_and(|u| {
        reviewers
            .iter()
            .any(|r| r.eq_ignore_ascii_case(u.email.as_str()))
    }))
}

fn not_a_reviewer() -> AppError {
    AppError {
        code: ErrorCode::Forbidden,
        message: "only the showcase's reviewer answers for what goes on it; an offer sent \
                  there waits for them by itself"
            .into(),
        details: json!({ "reason": "not_a_reviewer" }),
    }
}

/// How much on the showcase waits for whoever acts: the prices asked of the business or named to
/// it, and the versions waiting for the reviewer.
pub(crate) async fn waiting(deps: &Deps, ctx: &Ctx) -> Result<(u32, u32), AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let asked = repos
        .showcase()
        .quotes()
        .await?
        .into_iter()
        .filter(|q| {
            if q.seller_workspace_id == ctx.workspace_id {
                matches!(q.state, QuoteState::Asked | QuoteState::Accepted)
            } else {
                q.state == QuoteState::Answered
            }
        })
        .count();
    drop(repos);
    let reviews = if reviews_here(deps, ctx).await? {
        deps.uow.platform().await?.showcase_pending().await?.len()
    } else {
        0
    };
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    Ok((count(asked), count(reviews)))
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

/// What anyone may read of an offer, signed in or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicOffer {
    pub title: String,
    pub summary: String,
    pub seller: String,
    pub pricing: Pricing,
}

/// The offers on show, for the public page of the site: only the words a seller sent to be read
/// ([`offer`]) and a reviewer listed. It speaks for no workspace, so it needs no permission.
pub async fn on_show(deps: &Deps) -> Result<Vec<PublicOffer>, AppError> {
    let listed = deps.uow.platform().await?.showcase_listed().await?;
    Ok(listed
        .into_iter()
        .map(|(_, v)| PublicOffer {
            title: v.title,
            summary: v.summary,
            seller: v.seller_name,
            pricing: v.pricing,
        })
        .collect())
}

pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<ShowcaseOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let code = own_code::from_offers(deps, ctx.workspace_id).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let had = Had {
        code,
        ..had(repos.as_mut(), ctx).await?
    };
    let quotes = repos.showcase().quotes().await?;
    // Who pays and who is paid is for who speaks for the business.
    let deals = ctx.require(Permission::CapabilitiesManage).is_ok();
    let orders = if deals {
        repos.showcase().orders().await?
    } else {
        Vec::new()
    };
    let payout = repos.showcase().payout().await?;
    let offers = repos
        .showcase()
        .listed()
        .await?
        .iter()
        .map(|(o, v)| card(ctx, o, v, &had))
        .collect();
    let held = deps.own_code.held(ctx.workspace_id).await?.modules;
    let mut own = Vec::new();
    for o in repos.showcase().own().await? {
        let v = latest(repos.as_mut(), &o).await?;
        own.push(own_out(repos.as_mut(), o, v).await?);
    }
    drop(repos);
    Ok(ShowcaseOut {
        seller_known: seller(deps, ctx.workspace_id).await?.is_known(),
        offers,
        own,
        taken_modules: had
            .takings
            .into_iter()
            .filter(|t| !t.ended)
            .map(|t| t.module_id)
            .collect(),
        code_modules: held.into_iter().map(|m| m.key).collect(),
        quotes: quotes.into_iter().map(|q| quote_out(ctx, q)).collect(),
        orders: orders
            .into_iter()
            .map(|o| showcase_sales::order_out(deps, ctx, o))
            .collect(),
        payout: payout.filter(|_| deals).map(showcase_sales::payout_out),
        prices_open: deps.connectors.payments().is_some(),
        reviewer: reviews_here(deps, ctx).await?,
    })
}

async fn latest(repos: &mut dyn TenantRepos, o: &Offer) -> Result<OfferVersion, AppError> {
    repos
        .showcase()
        .version(o.id, o.latest_version)
        .await?
        .ok_or_else(|| AppError::internal("an offer without its version"))
}

async fn own_out(
    repos: &mut dyn TenantRepos,
    o: Offer,
    v: OfferVersion,
) -> Result<OwnOut, AppError> {
    Ok(OwnOut {
        offer_id: o.id,
        takers: repos.showcase().takers(o.id).await?,
        stopped: {
            let stops = repos.showcase().stops().await?.into_iter();
            let ours = stops.filter(|s| s.offer_id == o.id);
            ours.map(|s| StoppedOut {
                version: s.version,
                why: s.why,
            })
            .collect()
        },
        module_id: o.module_id,
        answers: v.package.blueprint.answers,
        title: v.title,
        summary: v.summary,
        pricing: v.pricing,
        latest_version: o.latest_version,
        state: v.state,
        reason: v.reason,
        listed_version: o.listed_version,
        withdrawn: o.withdrawn,
    })
}

/// The listed version of another business's offer. One taken off the showcase is still there for a
/// business the seller opened it to: it may have paid.
pub(super) async fn seen(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: Uuid,
) -> Result<(Offer, OfferVersion), AppError> {
    let offer = repos
        .showcase()
        .offer(id)
        .await?
        .filter(|o| o.workspace_id != ctx.workspace_id)
        .ok_or_else(gone)?;
    let listed = offer.listed_version.ok_or_else(gone)?;
    let version = repos
        .showcase()
        .version(id, listed)
        .await?
        .ok_or_else(gone)?;
    Ok((offer, version))
}

fn step_heading(step: &str) -> String {
    let head = step.split(':').next().unwrap_or(step).trim();
    let mut out: String = head.chars().take(STEP_PREVIEW).collect();
    if out.chars().count() < step.trim().chars().count() {
        out.push('…');
    }
    out
}

pub async fn get(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<DetailOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let code = own_code::from_offers(deps, ctx.workspace_id).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let (offer, version) = seen(repos.as_mut(), ctx, id).await?;
    let had = Had {
        code,
        ..had(repos.as_mut(), ctx).await?
    };
    let card = card(ctx, &offer, &version, &had);
    let caps = modules::capability_states(repos.as_mut()).await?;
    let b = version.package.blueprint;
    let code = version.package.code.map(|c| CodeOut {
        touches: own_code::touches(&c.uses),
        does: c.does,
        screens: c.screens,
        health_records: c.health_records,
    });
    let here = card.taken.as_ref().map(|t| t.module_id.as_str());
    let registry = modules::load(repos.as_mut()).await?;
    drop(repos);
    let mut clash = modules::clash(&registry, &b, here);
    if clash.is_none() && code.is_some() {
        clash = own_code::in_the_way(deps, ctx, id, &b.id).await?;
    }
    Ok(DetailOut {
        clashes_with: clash,
        answers: super::quality::answers_of(&b, code.is_some()),
        name: b.name.clone(),
        description: b.description.clone(),
        note: version.note,
        steps: if card.can_take {
            b.workflow.clone()
        } else {
            b.workflow.iter().map(|s| step_heading(s)).collect()
        },
        missing: modules::availability(&b, &caps).missing,
        requirements: b.requirements,
        code,
        card,
    })
}

// ---------------------------------------------------------------------------------------------
// Selling
// ---------------------------------------------------------------------------------------------

/// Sends the module as it stands now to the showcase, or a new version of it. It is listed once
/// the reviewer says yes; the version listed before stays until then. A new price for the same
/// module and the same words needs no second look.
pub async fn offer(deps: &Deps, ctx: &Ctx, input: OfferInput) -> Result<OwnOut, AppError> {
    speaks(ctx)?;
    let mut problems = Vec::new();
    let mut words = |field, value: &str, max, needed| {
        AppError::aside(&mut problems, text(field, value, max, needed))
            .map(Option::unwrap_or_default)
    };
    let title = words("title", &input.title, 120, true)?;
    let summary = words("summary", &input.summary, 600, true)?;
    let note = words("note", &input.note, 500, false)?;
    if let Pricing::Price { price_minor } = input.pricing {
        match price(price_minor) {
            Ok(asked) if asked >= MIN_PRICE_MINOR => {}
            Ok(_) => problems.push(invalid(
                "price_minor",
                &format!(
                    "price_minor: at least {MIN_PRICE_MINOR}, in minor units, or offer it free"
                ),
            )),
            Err(e) => problems.push(e),
        }
        if deps.connectors.payments().is_none() {
            problems.push(conflict(
                "payments_not_open",
                "a fixed price cannot be charged on Jeeta yet: offer it free or by quote",
            ));
        }
    }
    let mut code = own_code::offered(deps, ctx, &input.module_id).await?;
    if code.is_some() && !input.code_is_read {
        problems.push(conflict(
            "code_is_read",
            "this module runs its own code, and whoever takes it can read that code: say so to \
             the person and send code_is_read when they agree",
        ));
    }
    if let Some(code) = &mut code {
        match input.health_records {
            Some(kept) => code.health_records = kept,
            None => problems.push(conflict(
                "health_records",
                "say whether this module keeps records of people's health: ask the person and send \
                 health_records, true or false",
            )),
        }
    }
    let known = code.is_none() || seller(deps, ctx.workspace_id).await?.is_known();
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let seller = repos.workspace().lock().await?;
    if matches!(input.pricing, Pricing::Price { .. }) && repos.showcase().payout().await?.is_none()
    {
        problems.push(conflict(
            "payout_needed",
            "say first who is paid for what this business sells: the name and the IBAN",
        ));
    }
    let mut registry = modules::load(repos.as_mut()).await?;
    let module = registry
        .modules
        .iter_mut()
        .find(|m| m.blueprint.id == input.module_id && m.installed)
        .ok_or_else(|| AppError::not_found("module is not installed"))?;
    if module.blueprint.builtin {
        return Err(conflict(
            "jeetas_own_module",
            "every business has Jeeta's own modules already: offer one you built",
        ));
    }
    if repos
        .showcase()
        .takings()
        .await?
        .iter()
        .any(|t| !t.ended && t.module_id == input.module_id)
    {
        return Err(conflict(
            "not_your_module",
            "this module came from another business: only who built it offers it",
        ));
    }
    let mut package = Package {
        blueprint: module.blueprint.clone(),
        code,
    };
    let own = repos.showcase().own().await?;
    let offered = own.iter().find(|o| o.module_id == input.module_id);
    let next_of = match (input.offer_id, offered) {
        (Some(id), _) if own.iter().all(|o| o.id != id) => return Err(gone()),
        (Some(id), Some(o)) if o.id != id => {
            return Err(conflict(
                "offered_already",
                "this module is in the store as another offer: send its version there",
            ));
        }
        (given, offered) => given.or(offered.map(|o| o.id)),
    };
    let before = match next_of {
        Some(id) => repos.showcase().lock_own(id).await?,
        None => None,
    };
    let listed = match before
        .as_ref()
        .and_then(|o| Some((o.id, o.listed_version?)))
    {
        Some((id, n)) => repos.showcase().version(id, n).await?,
        None => None,
    };
    let mut said = super::quality::Answers::new();
    if let Some(o) = &before {
        let last = latest(repos.as_mut(), o).await?.package;
        said = last.blueprint.answers.clone();
        // Whoever took it has its code, and its records, under the first name.
        let moved = o.module_id != input.module_id || last.code.is_some() != package.code.is_some();
        if moved && (last.code.is_some() || package.code.is_some()) {
            return Err(conflict(
                "another_module",
                "a module that runs its own code is followed only by versions of itself: withdraw \
                 this offer and send the other module as an offer of its own",
            ));
        }
        let keeps = |p: &Package| p.code.as_ref().is_some_and(|c| c.health_records);
        if keeps(&last) && !keeps(&package) {
            return Err(conflict(
                "keeps_health_records",
                "this module was offered as one that keeps records of people's health, and goes on \
                 as one: send health_records: true, or withdraw this offer and send the module as \
                 another one",
            ));
        }
    }
    said.extend(std::mem::take(&mut package.blueprint.answers));
    said.extend(input.answers);
    problems.extend(super::quality::problems(&said));
    problems.extend(super::quality::unanswered(&said));
    // Everything the offer lacks at once; nobody learns it one refusal at a time.
    AppError::all_of(problems)?;
    if module.blueprint.answers != said {
        // Its own page here says what its buyers read.
        module.blueprint.answers.clone_from(&said);
        modules::save(
            repos.as_mut(),
            ctx,
            &registry,
            "modules.answered",
            &input.module_id,
        )
        .await?;
    }
    package.blueprint.answers = said;
    let digest = hash_token(
        &serde_json::to_string(&package).map_err(|_| AppError::internal("encode a package"))?,
    );
    // What waits for the reviewer's look at the seller waits for them, also when it is not new.
    let same = known
        && listed.is_some_and(|l| {
            (&l.digest, &l.title, &l.summary, &l.seller_name)
                == (&digest, &title, &summary, &seller.name)
                && (note.is_empty() || note == l.note)
        });
    let mut offer = before.unwrap_or_else(|| Offer {
        id: deps.ids.uuid(),
        workspace_id: ctx.workspace_id,
        module_id: input.module_id.clone(),
        latest_version: 0,
        listed_version: None,
        withdrawn: false,
        created_at: ctx.now,
        updated_at: ctx.now,
    });
    offer.module_id.clone_from(&input.module_id);
    offer.latest_version += 1;
    if offer.withdrawn && !same {
        // What was taken off the showcase does not come back while the new version waits.
        offer.listed_version = None;
    }
    offer.withdrawn = false;
    offer.updated_at = ctx.now;
    if same {
        offer.listed_version = Some(offer.latest_version);
    }
    let version = OfferVersion {
        workspace_id: ctx.workspace_id,
        offer_id: offer.id,
        version: offer.latest_version,
        seller_name: seller.name,
        title,
        summary,
        pricing: input.pricing,
        note,
        package,
        digest,
        state: if same {
            VersionState::Listed
        } else {
            VersionState::Pending
        },
        reason: None,
        decided_by: None,
        decided_at: same.then_some(ctx.now),
        created_at: ctx.now,
    };
    repos.showcase().save_offer(&offer).await?;
    repos.showcase().add_version(&version).await?;
    let payload = json!({
        "module_id": offer.module_id, "version": version.version, "pricing": version.pricing,
    });
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "showcase.offered",
            "offer",
            offer.id,
            payload,
        )?)
        .await?;
    let out = own_out(repos.as_mut(), offer, version).await?;
    repos.commit().await?;
    Ok(out)
}

/// Takes the offer off the showcase. Whoever took the module keeps it.
pub async fn withdraw(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<OwnOut, AppError> {
    speaks(ctx)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut offer = repos.showcase().lock_own(id).await?.ok_or_else(gone)?;
    if !offer.withdrawn {
        offer.withdrawn = true;
        offer.updated_at = ctx.now;
        repos.showcase().save_offer(&offer).await?;
        repos
            .ledger()
            .append(ledger_entry(
                ctx,
                "showcase.withdrawn",
                "offer",
                offer.id,
                json!({ "module_id": offer.module_id }),
            )?)
            .await?;
    }
    let version = latest(repos.as_mut(), &offer).await?;
    let out = own_out(repos.as_mut(), offer, version).await?;
    repos.commit().await?;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Taking
// ---------------------------------------------------------------------------------------------

/// `id`, or the first of `id-2`, `id-3`… nobody `used`, within a module id's 64 characters.
fn free_id(id: &str, used: impl Fn(&str) -> bool) -> String {
    if !used(id) {
        return id.to_owned();
    }
    let base = &id[..id.len().min(60)];
    (2..=200)
        .map(|n| format!("{base}-{n}"))
        .find(|next| !used(next))
        .unwrap_or_else(|| id.to_owned())
}

/// Puts the listed version into this workspace, or moves the one taken before to it. What the
/// workspace set on its module (its brief, goal, owner, seat) stays.
pub async fn take(deps: &Deps, ctx: &Ctx, id: Uuid, input: TakeInput) -> Result<TakeOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    super::knowledge::settle::ready(deps, ctx).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let (offer, version) = seen(repos.as_mut(), ctx, id).await?;
    let had = had(repos.as_mut(), ctx).await?;
    if !had.may_take(id, &version.pricing) {
        return Err(if version.pricing == Pricing::Quote {
            conflict(
                "quote_needed",
                "the seller names a price for this module: ask for a quote first",
            )
        } else {
            conflict("not_paid", "this module has a price: buy it first")
        });
    }
    let taking = had.taking(id).cloned();
    if version.package.code.is_some() {
        drop(repos);
        return bring(deps, ctx, &offer, &version, taking, input.module_id, None).await;
    }
    let out = put(
        repos.as_mut(),
        ctx,
        &offer,
        version,
        taking,
        input.module_id,
        None,
    )
    .await?;
    repos.commit().await?;
    Ok(out)
}

/// Puts a module that must be paid for into this workspace for [`TRIAL`], once. It is taken out
/// again at the end unless it was bought by then.
pub async fn try_module(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: TakeInput,
) -> Result<TakeOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    super::knowledge::settle::ready(deps, ctx).await?;
    let code = own_code::from_offers(deps, ctx.workspace_id).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let (offer, version) = seen(repos.as_mut(), ctx, id).await?;
    let had = Had {
        code,
        ..had(repos.as_mut(), ctx).await?
    };
    if had.may_take(id, &version.pricing) {
        return Err(conflict(
            "no_trial_needed",
            "this module is open to you: take it",
        ));
    }
    // Asked again while its days run: the owner said no at first, or took it off.
    let again = had.idle_trial(id, ctx.now).cloned();
    let again = again.filter(|_| version.package.code.is_some());
    if had.taking(id).is_some() && again.is_none() {
        return Err(conflict(
            "tried_already",
            "this module was tried here already; a module is tried once",
        ));
    }
    let until = again.as_ref().and_then(|t| t.trial_until);
    let until = until.or(Some(ctx.now + TRIAL));
    if version.package.code.is_some() {
        drop(repos);
        return bring(deps, ctx, &offer, &version, again, input.module_id, until).await;
    }
    let out = put(
        repos.as_mut(),
        ctx,
        &offer,
        version,
        None,
        input.module_id,
        until,
    )
    .await?;
    repos.commit().await?;
    Ok(out)
}

/// Puts `version` into the locked workspace of `repos`, in place of what `taking` left there.
pub(super) async fn put(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    offer: &Offer,
    version: OfferVersion,
    taking: Option<Taking>,
    named: Option<String>,
    trial_until: Option<OffsetDateTime>,
) -> Result<TakeOut, AppError> {
    let mut blueprint = version.package.blueprint;
    let named = named.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
    let standing = taking.as_ref().filter(|t| !t.ended);
    blueprint.id = match (standing, named) {
        (Some(t), _) => t.module_id.clone(),
        (None, Some(id)) => id,
        (None, None) => {
            let registry = modules::load(repos).await?;
            free_id(&blueprint.id, |id| {
                registry.modules.iter().any(|m| m.blueprint.id == id)
            })
        }
    };
    let module_id = blueprint.id.clone();
    modules::place(repos, ctx, blueprint, standing.is_some()).await?;
    had_it(
        repos,
        ctx,
        offer,
        version.version,
        module_id,
        taking,
        trial_until,
    )
    .await
}

/// Notes that this workspace has `version` of the offer, as its module `module_id`.
pub(super) async fn had_it(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    offer: &Offer,
    version: i32,
    module_id: String,
    taking: Option<Taking>,
    trial_until: Option<OffsetDateTime>,
) -> Result<TakeOut, AppError> {
    // A newer version is the same taking; after a trial, or a return, it is had from now on.
    let keeps_version = taking.as_ref().is_some_and(|t| !t.ended && t.keeps_version);
    let since = taking.filter(|t| !t.ended && t.trial_until == trial_until);
    let taking = Taking {
        workspace_id: ctx.workspace_id,
        offer_id: offer.id,
        seller_workspace_id: offer.workspace_id,
        version,
        module_id: module_id.clone(),
        trial_until,
        ended: false,
        keeps_version,
        gone_at: None,
        taken_at: since.map_or(ctx.now, |t| t.taken_at),
        updated_at: ctx.now,
    };
    repos.showcase().save_taking(&taking).await?;
    let action = if trial_until.is_some() {
        "showcase.tried"
    } else {
        "showcase.taken"
    };
    let payload = json!({ "module_id": module_id, "version": version });
    repos
        .ledger()
        .append(ledger_entry(ctx, action, "offer", offer.id, payload)?)
        .await?;
    Ok(TakeOut {
        module_id,
        version,
        trial_until,
        proposal: None,
    })
}

/// Refuses what `offer` brought once it does not belong here any more: its trial is over, or its
/// money went back.
pub(super) async fn still_ours(deps: &Deps, ctx: &Ctx, offer: &str) -> Result<(), AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    if had(repos.as_mut(), ctx).await?.ours(offer) {
        return Ok(());
    }
    Err(conflict(
        "not_taken",
        "this module of the store is not yours to run now: take it, try it or buy it there first",
    ))
}

/// The code of `version`, before this workspace's owner: tried on a copy of the records here and
/// waiting for their yes. The number of the proposal that waits; `None` when it runs already.
pub(super) async fn before_owner(
    deps: &Deps,
    ctx: &Ctx,
    offer: &Offer,
    version: &OfferVersion,
) -> Result<Option<i64>, AppError> {
    let Some(code) = version.package.code.clone() else {
        return Ok(None);
    };
    let n = i64::from(version.version);
    if let Some(p) = own_code::brought(deps, ctx.workspace_id, offer.id, n).await? {
        let key = &version.package.blueprint.id;
        match p.status {
            Status::Waiting => return Ok(Some(p.id)),
            Status::Live if own_code::runs(deps, ctx.workspace_id, offer.id, key).await? => {
                return Ok(None);
            }
            _ => {}
        }
    }
    let key = &version.package.blueprint.id;
    if let Some(name) = own_code::in_the_way(deps, ctx, offer.id, key).await? {
        return Err(taken_name(&name));
    }
    let code = Code {
        key: version.package.blueprint.id.clone(),
        code: code.code,
        tests: code.tests,
        from: Some(Origin {
            offer: offer.id.to_string(),
            version: n,
            seller: version.seller_name.clone(),
            health_records: code.health_records,
        }),
        apart: None,
        base: None,
        stays: code.health_records,
    };
    let reason = format!("From the store: {}", version.title);
    let proposal = own_code::bring(deps, ctx, code, &reason).await?.proposal;
    if proposal.status != Status::Waiting {
        let failed = proposal.report.steps.into_iter().filter(|s| !s.ok);
        let failed: Vec<String> = failed
            .map(|s| format!("{}: {}", s.step, s.detail))
            .collect();
        let mut e = conflict(
            "does_not_hold",
            "the module did not hold on a copy of this workspace's records; nothing changed here",
        );
        e.details["failed"] = json!(failed);
        return Err(e);
    }
    Ok(Some(proposal.id))
}

/// A module with code keeps its own name, and `name` has it here already.
pub(super) fn taken_name(name: &str) -> AppError {
    conflict(
        "clashes",
        &format!("the module {name} here has the same name: take it out first"),
    )
}

/// Takes a module that runs its own code.
async fn bring(
    deps: &Deps,
    ctx: &Ctx,
    offer: &Offer,
    version: &OfferVersion,
    taking: Option<Taking>,
    named: Option<String>,
    trial_until: Option<OffsetDateTime>,
) -> Result<TakeOut, AppError> {
    let key = version.package.blueprint.id.clone();
    if named.is_some_and(|n| !n.trim().is_empty() && n.trim() != key) {
        return Err(conflict(
            "name_is_fixed",
            "a module that runs its own code keeps its own module_id: leave module_id out",
        ));
    }
    let proposal = before_owner(deps, ctx, offer, version).await?;
    if own_code::off_the_list(deps, ctx.workspace_id, offer.id, &key).await? {
        // Taken off the list by hand, and wanted again.
        modules::install(deps, ctx, &key, InstallInput { blueprint: None }).await?;
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let n = version.version;
    let out = had_it(repos.as_mut(), ctx, offer, n, key, taking, trial_until).await?;
    repos.commit().await?;
    Ok(TakeOut { proposal, ..out })
}

/// What of `offer` stands in the workspace of `repos`; `trial`: only when its trial is over.
pub(super) async fn standing(
    repos: &mut dyn TenantRepos,
    offer: Uuid,
    trial: bool,
    now: OffsetDateTime,
) -> Result<Option<Taking>, AppError> {
    let takings = repos.showcase().takings().await?.into_iter();
    Ok(takings
        .filter(|t| t.offer_id == offer && !t.ended)
        .find(|t| !trial || t.trial_until.is_some_and(|until| until <= now)))
}

/// Takes out of `ctx`'s workspace the module of `offer`: its trial is over (`trial`: only while it
/// is still tried), or its money went back.
pub(super) async fn take_out(
    deps: &Deps,
    ctx: &Ctx,
    offer: Uuid,
    trial: bool,
) -> Result<bool, AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let Some(taking) = standing(repos.as_mut(), offer, trial, ctx.now).await? else {
        drop(repos);
        if !trial {
            // What was paid for may have come here without having been noted yet.
            own_code::close(deps, ctx, offer).await?;
        }
        return Ok(false);
    };
    // Off the list first: from here on it does not run, whatever becomes of the rest.
    modules::take_out(repos.as_mut(), ctx, &taking.module_id).await?;
    repos.commit().await?;
    own_code::close(deps, ctx, offer).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let Some(mut taking) = standing(repos.as_mut(), offer, trial, ctx.now).await? else {
        return Ok(false);
    };
    taking.ended = true;
    taking.updated_at = ctx.now;
    repos.showcase().save_taking(&taking).await?;
    repos.commit().await?;
    Ok(true)
}

// ---------------------------------------------------------------------------------------------
// Quotes
// ---------------------------------------------------------------------------------------------

/// Asks the seller for a price. The seller sees this business's name and the message.
pub async fn quote_ask(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: AskInput,
) -> Result<QuoteOut, AppError> {
    speaks(ctx)?;
    let message = text("message", &input.message, 1000, true)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let (offer, version) = seen(repos.as_mut(), ctx, id).await?;
    if version.pricing != Pricing::Quote {
        return Err(conflict(
            "not_by_quote",
            "this module is not sold by quote: take it as it is",
        ));
    }
    let quote = Quote {
        id: deps.ids.uuid(),
        workspace_id: ctx.workspace_id,
        seller_workspace_id: offer.workspace_id,
        offer_id: id,
        title: version.title,
        buyer_name: repos.workspace().get().await?.name,
        message,
        state: QuoteState::Asked,
        price_minor: None,
        answer: None,
        created_at: ctx.now,
        updated_at: ctx.now,
    };
    if !repos.showcase().add_quote(&quote).await? {
        return Err(conflict(
            "quote_open",
            "you already asked the price of this module",
        ));
    }
    finish(repos, ctx, "showcase.quote_asked", quote).await
}

async fn finish(
    mut repos: Box<dyn TenantRepos>,
    ctx: &Ctx,
    name: &str,
    quote: Quote,
) -> Result<QuoteOut, AppError> {
    let payload = json!({ "offer_id": quote.offer_id, "price_minor": quote.price_minor });
    repos
        .ledger()
        .append(ledger_entry(ctx, name, "quote", quote.id, payload)?)
        .await?;
    repos.commit().await?;
    Ok(quote_out(ctx, quote))
}

/// The quote, locked, for its seller or its buyer, in one of `states`.
async fn quote_in(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: Uuid,
    selling: bool,
    states: &[QuoteState],
) -> Result<Quote, AppError> {
    let quote = repos
        .showcase()
        .lock_quote(id)
        .await?
        .filter(|q| (q.seller_workspace_id == ctx.workspace_id) == selling)
        .ok_or_else(|| AppError::not_found("no such quote"))?;
    if !states.contains(&quote.state) {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "the quote moved on; read it again".into(),
            details: json!({ "reason": "quote_moved_on", "state": quote.state }),
        });
    }
    Ok(quote)
}

/// The seller names the price, changes it before the buyer said yes, or says no, which also ends
/// a yes that was never paid.
pub async fn quote_answer(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: AnswerInput,
) -> Result<QuoteOut, AppError> {
    speaks(ctx)?;
    let answer = text("answer", input.answer.as_deref().unwrap_or(""), 1000, false)?;
    let price = input.price_minor.map(price).transpose()?;
    if price.is_some() == input.turn_down {
        return Err(invalid(
            "price_minor",
            "name a price (price_minor), or say no (turn_down: true)",
        ));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let states: &[QuoteState] = if input.turn_down {
        &[
            QuoteState::Asked,
            QuoteState::Answered,
            QuoteState::Accepted,
        ]
    } else {
        &[QuoteState::Asked, QuoteState::Answered]
    };
    let mut quote = quote_in(repos.as_mut(), ctx, id, true, states).await?;
    quote.state = if price.is_some() {
        QuoteState::Answered
    } else {
        QuoteState::Closed
    };
    if price.is_some() {
        quote.price_minor = price;
    }
    quote.answer = Some(answer).filter(|a| !a.is_empty());
    quote.updated_at = ctx.now;
    repos.showcase().save_quote(&quote).await?;
    finish(repos, ctx, "showcase.quote_answered", quote).await
}

/// The buyer says yes to the price, or no. A yes to 0 opens the module at once; one to a price
/// waits until the seller has the money, and only the seller ends it: it may be paid already.
pub async fn quote_decide(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: DecideInput,
) -> Result<QuoteOut, AppError> {
    speaks(ctx)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let states: &[QuoteState] = if input.accept {
        &[QuoteState::Answered]
    } else {
        &[QuoteState::Asked, QuoteState::Answered]
    };
    let mut quote = quote_in(repos.as_mut(), ctx, id, false, states).await?;
    quote.state = if !input.accept {
        QuoteState::Closed
    } else if input.price_minor != quote.price_minor {
        return Err(conflict(
            "price_changed",
            "the price is not the one you said yes to; read the quote again",
        ));
    } else if quote.price_minor == Some(0) {
        QuoteState::Open
    } else {
        QuoteState::Accepted
    };
    quote.updated_at = ctx.now;
    repos.showcase().save_quote(&quote).await?;
    finish(repos, ctx, "showcase.quote_decided", quote).await
}

/// The seller has the money: the buyer may take the module.
pub async fn quote_open(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<QuoteOut, AppError> {
    speaks(ctx)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut quote = quote_in(repos.as_mut(), ctx, id, true, &[QuoteState::Accepted]).await?;
    quote.state = QuoteState::Open;
    quote.updated_at = ctx.now;
    repos.showcase().save_quote(&quote).await?;
    finish(repos, ctx, "showcase.quote_opened", quote).await
}

// ---------------------------------------------------------------------------------------------
// Reviewing
// ---------------------------------------------------------------------------------------------

/// What waits for the reviewer and what is on the showcase, with everything in it.
pub async fn reviews(deps: &Deps, ctx: &Ctx) -> Result<ReviewsOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    if !reviews_here(deps, ctx).await? {
        return Err(not_a_reviewer());
    }
    let running = running(deps, ctx).await?;
    let mut platform = deps.uow.platform().await?;
    let (mut waiting, mut listed) = (vec![], vec![]);
    for (o, v) in platform.showcase_pending().await? {
        let (seller, before) = behind(platform.as_mut(), &v).await?;
        waiting.push((review_out(&o, &v, seller), v, before));
    }
    for (o, v) in platform.showcase_listed().await? {
        let (seller, _) = behind(platform.as_mut(), &v).await?;
        listed.push(review_out(&o, &v, seller));
    }
    let sales = platform.showcase_paid_orders().await?;
    // Nothing of the database is held while the box says what the versions are.
    drop(platform);
    let mut scanned = Vec::new();
    for (mut out, v, before) in waiting {
        if let Some(code) = &v.package.code {
            (out.findings, out.findings_left_out) = showcase_scan::findings(code);
            out.code = Some(code.clone());
        }
        if let Some(before) = before {
            out.news = news(deps, &before, &v.package).await?;
        }
        scanned.push(out);
    }
    Ok(ReviewsOut {
        running,
        waiting: scanned,
        listed,
        sales: sales
            .into_iter()
            .map(|o| showcase_sales::order_out(deps, ctx, o))
            .collect(),
    })
}

async fn running(deps: &Deps, ctx: &Ctx) -> Result<Vec<RunningOut>, AppError> {
    type Days = BTreeMap<String, (i64, i64)>;
    let mut sums = BTreeMap::<(Uuid, Option<i32>), (BTreeSet<_>, Days)>::new();
    for u in deps.own_code.used(ctx.now - COUNTED).await? {
        let Ok(offer) = u.offer.parse::<Uuid>() else {
            continue;
        };
        let version = u.version.and_then(|n| i32::try_from(n).ok());
        let sum = sums.entry((offer, version)).or_default();
        sum.0.insert(u.workspace_id.as_uuid());
        let day = sum.1.entry(u.day).or_default();
        day.0 += u.runs;
        day.1 += u.ms;
    }
    let mut platform = deps.uow.platform().await?;
    let stops = platform.showcase_stops().await?;
    // What has not run yet can be stopped as well.
    let taken = platform.showcase_use().await?.takings;
    let listed = platform.showcase_listed().await?;
    let there = stops.iter().map(|s| (s.offer_id, s.version));
    let there = there.chain(taken.iter().map(|t| (t.offer_id, t.version)));
    for (offer, version) in there.chain(listed.iter().map(|(o, v)| (o.id, v.version))) {
        sums.entry((offer, Some(version))).or_default();
    }
    let mut out = Vec::new();
    for ((offer_id, version), (businesses, days)) in sums {
        // Its words are those of its first version when nobody knows which one it was.
        let of = platform.showcase_version(offer_id, version.unwrap_or(1));
        let Some(v) = of.await?.filter(|v| v.package.code.is_some()) else {
            continue;
        };
        let stop = stops
            .iter()
            .find(|s| (s.offer_id, Some(s.version)) == (offer_id, version));
        out.push(RunningOut {
            offer_id,
            version,
            title: v.title,
            seller: v.seller_name,
            businesses: businesses.len(),
            runs: days.values().map(|d| d.0).sum(),
            seconds: days.values().map(|d| d.1).sum::<i64>() / 1_000,
            days: {
                let days = days.into_iter().rev();
                days.map(|(day, (runs, ms))| DayOut {
                    day,
                    runs,
                    seconds: ms / 1_000,
                })
                .collect()
            },
            stopped: stop.map(|s| s.why.clone()),
        });
    }
    out.sort_by_key(|r| std::cmp::Reverse((r.seconds, r.runs)));
    Ok(out)
}

/// `showcase.stop`: the reviewer stops a version that runs its own code in every business at once,
/// and takes it off the showcase; or lets it run again. Records stay.
pub async fn stop(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: StopInput,
) -> Result<ReviewsOut, AppError> {
    if !reviews_here(deps, ctx).await? {
        return Err(not_a_reviewer());
    }
    let user = person(ctx)?;
    let why = text(
        "reason",
        input.reason.as_deref().unwrap_or(""),
        500,
        input.stop,
    )?;
    let mut platform = deps.uow.platform().await?;
    let version = platform.showcase_version(id, input.version).await?;
    let version = version.ok_or_else(gone)?;
    if version.package.code.is_none() {
        return Err(conflict(
            "nothing_runs",
            "this module runs no code of its own: refuse it to take it off the store",
        ));
    }
    // The same code under another number of the offer is the same thing to stop.
    let mut alike = vec![version.clone()];
    let mut n = 0;
    while let Some(other) = platform.showcase_version(id, n + 1).await? {
        n = other.version;
        if n != version.version && other.package.code == version.package.code {
            alike.push(other);
        }
    }
    let was: Vec<_> = platform.showcase_stops().await?;
    let was = |v: &OfferVersion| {
        was.iter()
            .any(|s| (s.offer_id, s.version) == (id, v.version))
    };
    if !input.stop && !alike.iter().any(was) {
        return Err(conflict("not_stopped", "this version is not stopped"));
    }
    for mut v in alike.iter().cloned() {
        if !input.stop {
            platform.showcase_unstop(id, v.version).await?;
            continue;
        }
        let stop = Stop {
            offer_id: id,
            version: v.version,
            seller_workspace_id: v.workspace_id,
            why: why.clone(),
            at: ctx.now,
        };
        platform.showcase_stop(&stop).await?;
        if v.state != VersionState::Refused {
            v.state = VersionState::Refused;
            v.reason = Some(why.clone());
            v.decided_by = Some(user);
            v.decided_at = Some(ctx.now);
            platform.showcase_decide(&v).await?;
        }
    }
    // Whoever has it and its seller read it in their own records, not by which account.
    let takings = platform.showcase_use().await?.takings;
    let mut told: Vec<_> = takings
        .into_iter()
        .filter(|t| t.offer_id == id)
        .map(|t| t.workspace_id)
        .collect();
    told.push(version.workspace_id);
    for ws in told {
        let mut entry = LedgerEntry::new(
            ws,
            Actor::System {
                component: "showcase".into(),
            },
            action("showcase.stopped")?,
            json!({ "version": input.version, "stopped": input.stop,
                "reason": input.stop.then_some(&why) }),
            ctx.now,
        );
        entry.subject = Some(Subject {
            kind: "offer".into(),
            id: id.to_string(),
        });
        platform.ledger_append(entry).await?;
    }
    platform.commit().await?;
    reviews(deps, ctx).await
}

fn review_out(o: &Offer, v: &OfferVersion, seller_is: Option<SellerOut>) -> ReviewOut {
    let uses = v.package.code.as_ref().map(|c| c.uses.as_slice());
    ReviewOut {
        offer_id: o.id,
        version: v.version,
        seller: v.seller_name.clone(),
        title: v.title.clone(),
        summary: v.summary.clone(),
        pricing: v.pricing.clone(),
        note: v.note.clone(),
        listed_version: o.listed_version,
        touches: own_code::touches(uses.unwrap_or_default()),
        health_records: v.package.code.as_ref().is_some_and(|c| c.health_records),
        blueprint: v.package.blueprint.clone(),
        answers: super::quality::answers_of(&v.package.blueprint, v.package.code.is_some()),
        code: None,
        seller_is,
        findings: vec![],
        findings_left_out: 0,
        news: None,
    }
}

/// Who sells a version that runs its own code, and the version it would replace.
async fn behind(
    platform: &mut dyn PlatformRepos,
    v: &OfferVersion,
) -> Result<(Option<SellerOut>, Option<OfferVersion>), AppError> {
    if v.package.code.is_none() {
        return Ok((None, None));
    }
    let seller = seller_out(platform, v.workspace_id).await?;
    let before = match v.state {
        VersionState::Pending => listed_before(platform, v).await?,
        _ => None,
    };
    Ok((Some(seller), before))
}

/// The version of the same offer that the reviewer listed last before `v`.
async fn listed_before(
    platform: &mut dyn PlatformRepos,
    v: &OfferVersion,
) -> Result<Option<OfferVersion>, AppError> {
    for n in (1..v.version).rev() {
        let found = platform.showcase_version(v.offer_id, n).await?;
        if let Some(found) = found.filter(|f| f.state == VersionState::Listed) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

async fn news(
    deps: &Deps,
    before: &OfferVersion,
    new: &Package,
) -> Result<Option<NewsOut>, AppError> {
    fn only_new(new: &[String], old: &[String]) -> Vec<String> {
        new.iter().filter(|x| !old.contains(x)).cloned().collect()
    }
    let old = &before.package;
    let (Some(was), Some(is)) = (&old.code, &new.code) else {
        return Ok(None);
    };
    let more = showcase_updates::may_do_more(deps, &new.blueprint.id, is, was).await?;
    Ok(Some(NewsOut {
        since: before.version,
        may_do_more: more,
        touches: own_code::touches(&only_new(&is.uses, &was.uses)),
        does: only_new(&is.does, &was.does),
        consumes: only_new(&new.blueprint.consumes, &old.blueprint.consumes),
        produces: only_new(&new.blueprint.produces, &old.blueprint.produces),
        code: showcase_scan::changed_lines(&was.code, &is.code),
        tests: showcase_scan::changed_lines(&was.tests, &is.tests),
    }))
}

async fn seller_out(
    platform: &mut dyn PlatformRepos,
    ws: WorkspaceId,
) -> Result<SellerOut, AppError> {
    let seller = platform.showcase_seller(ws).await?;
    let paid = platform.showcase_payout(ws).await?;
    let known = seller.is_known();
    let (who, checked_at) = seller.check.map(|c| (c.who, c.at)).unzip();
    let (name, address, contact) = match paid {
        Some(p) => (Some(p.name), Some(p.address), Some(p.contact)),
        None => (None, None, None),
    };
    Ok(SellerOut {
        known,
        who,
        checked_at,
        owners: seller.owners.into_iter().map(|o| o.email).collect(),
        name,
        address,
        contact,
    })
}

/// Who stands behind the business `ws`.
pub(super) async fn seller(deps: &Deps, ws: WorkspaceId) -> Result<Seller, AppError> {
    deps.uow.platform().await?.showcase_seller(ws).await
}

/// `showcase.check_seller`: the reviewer says who the business behind an offer is, once for all it
/// sells, or takes that back. A new owner has to be checked anew.
pub async fn check_seller(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: CheckSellerInput,
) -> Result<ReviewsOut, AppError> {
    if !reviews_here(deps, ctx).await? {
        return Err(not_a_reviewer());
    }
    let user = person(ctx)?;
    let who = input.who.as_deref().unwrap_or("");
    let who = text("who", who, 500, input.known)?;
    let mut platform = deps.uow.platform().await?;
    let version = platform.showcase_version(id, 1).await?.ok_or_else(gone)?;
    let ws = version.workspace_id;
    let owners = platform.showcase_seller(ws).await?.owners;
    let same = owners.len() == input.owners.len()
        && owners.iter().all(|o| input.owners.contains(&o.email));
    if input.known && !same {
        return Err(conflict(
            "owners_changed",
            "the owners of this business are not the ones you sent: read seller_is again, look at \
             who they are, and send those owners",
        ));
    }
    let check = SellerCheck {
        who,
        owners: owners.into_iter().map(|o| o.user_id).collect(),
        by_user: user,
        at: ctx.now,
    };
    platform
        .showcase_check_seller(ws, Some(&check).filter(|_| input.known))
        .await?;
    let mut entry = LedgerEntry::new(
        ws,
        Actor::System {
            component: "showcase".into(),
        },
        action("showcase.seller_checked")?,
        json!({ "known": input.known }),
        ctx.now,
    );
    entry.subject = Some(Subject {
        kind: "offer".into(),
        id: id.to_string(),
    });
    platform.ledger_append(entry).await?;
    platform.commit().await?;
    reviews(deps, ctx).await
}

/// The reviewer lists the version, or refuses it with a reason the seller reads. Refusing the
/// listed one takes it off the showcase; whoever took it keeps it.
pub async fn review(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: ReviewInput,
) -> Result<ReviewsOut, AppError> {
    // First, so that nobody is asked for a yes that would not count.
    if !reviews_here(deps, ctx).await? {
        return Err(not_a_reviewer());
    }
    let user = person(ctx)?;
    let reason = text(
        "reason",
        input.reason.as_deref().unwrap_or(""),
        500,
        !input.list,
    )?;
    let mut platform = deps.uow.platform().await?;
    let (_, mut version) = platform
        .showcase_lock_version(id, input.version)
        .await?
        .filter(|(_, v)| v.state == VersionState::Pending || !input.list)
        .ok_or_else(|| {
            conflict(
                "review_moved_on",
                "this version was answered, withdrawn or replaced; read the list again",
            )
        })?;
    if input.list
        && version.package.code.is_some()
        && !platform
            .showcase_seller(version.workspace_id)
            .await?
            .is_known()
    {
        return Err(conflict(
            "seller_unknown",
            "say first who sells this: a module that runs its own code is listed only once you \
             checked who owns the business that sells it",
        ));
    }
    version.state = if input.list {
        VersionState::Listed
    } else {
        VersionState::Refused
    };
    version.reason = Some(reason).filter(|r| !r.is_empty());
    version.decided_by = Some(user);
    version.decided_at = Some(ctx.now);
    platform.showcase_decide(&version).await?;
    // The seller's ledger says what was decided, not by which account.
    let mut entry = LedgerEntry::new(
        version.workspace_id,
        Actor::System {
            component: "showcase".into(),
        },
        action("showcase.reviewed")?,
        json!({ "version": version.version, "listed": input.list, "reason": version.reason }),
        ctx.now,
    );
    entry.subject = Some(Subject {
        kind: "offer".into(),
        id: id.to_string(),
    });
    platform.ledger_append(entry).await?;
    platform.commit().await?;
    reviews(deps, ctx).await
}

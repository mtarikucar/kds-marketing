//! Paid modules on the showcase (migration `0100_module_sales`): a fixed price is paid through the
//! platform's store at a payment company ([`crate::ports::payments`]).
//!
//! 1. The seller says who is paid ([`payout_set`]) and offers the module with a price.
//! 2. The buyer orders it ([`buy`]) and gets a page to pay on. There the payer goes to the payment
//!    company's own form ([`pay_page`], [`pay_open`]); Jeeta never sees a card.
//! 3. The company's signed notice makes the order paid ([`payment_notice`]), and the module is put
//!    into the buyer's workspace at once. One that cannot be put there within
//!    [`DELIVER_WITHIN`] is paid back.
//! 4. The seller's share, all but [`JEETA_PERCENT`] of the price, waits for [`HOLD`], the time a
//!    buyer may complain in, and is then sent to the seller's account ([`tick`]). Until then the
//!    seller, or the showcase's reviewer, may give the money back ([`refund`]).
//!
//! Every step that moves money is written down before it is asked for, and one whose answer never
//! came is never asked for again by itself.

use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use jt_connector::ConnectorError;
use jt_tenancy::{Email, Permission, WorkspaceId};

use super::connector::public_url;
use super::flow::system_ctx;
use super::knowledge::conflict;
use super::showcase::{self, CURRENCY, gone, speaks, text};
use super::{Deps, invalid, ledger_entry};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::payments::{Charge, Payer, PaymentDesk, Transfer};
use crate::ports::showcase::{Order, OrderState, PayoutAccount, Pricing, TransferState};

/// What Jeeta keeps of a paid module, in percent of its price (tarik, 29 December 2026). The
/// payment company's commission comes out of it.
pub const JEETA_PERCENT: i64 = 20;
/// How long the seller's share waits after the payment: the buyer's 14 days to complain, and one.
pub const HOLD: Duration = Duration::days(15);
/// A paid module that could not be put into the buyer's workspace by then is paid back.
pub const DELIVER_WITHIN: Duration = Duration::hours(24);
/// How long an order may be paid.
pub const PAY_WITHIN: Duration = Duration::days(3);
/// How often the payment form of one order may be opened.
const MAX_ATTEMPTS: i32 = 50;
/// The page a buyer pays on, followed by the order's id.
pub const PAY_PATH: &str = "/hooks/paytr/pay";
/// Where the payment company says a payment was made.
pub const PAYMENT_HOOK_PATH: &str = "/hooks/paytr";
/// Where it says a seller's share arrived.
pub const TRANSFER_HOOK_PATH: &str = "/hooks/paytr/transfer";

// ---------------------------------------------------------------------------------------------
// Inputs and outputs
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PayoutInput {
    pub name: String,
    pub iban: String,
    pub address: String,
    pub contact: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuyInput {
    /// The price the buyer says yes to, as the offer shows it.
    pub price_minor: i64,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PayoutOut {
    pub name: String,
    pub iban: String,
    pub address: String,
    pub contact: String,
}

/// A paid module, as its buyer, its seller or the reviewer sees it.
#[derive(Clone, Debug, Serialize)]
pub struct OrderOut {
    pub order_id: Uuid,
    pub offer_id: Uuid,
    pub title: String,
    /// Whether this workspace is the one that sells.
    pub selling: bool,
    pub state: OrderState,
    pub amount_minor: i64,
    /// What of it goes to the seller.
    pub seller_minor: i64,
    pub currency: &'static str,
    pub seller: SellerOut,
    /// Who pays: the seller makes out the invoice to them.
    pub payer: PayerOut,
    /// Where it is paid, while it can be.
    pub pay_url: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub paid_at: Option<OffsetDateTime>,
    /// Whether the module is in the buyer's workspace.
    pub installed: bool,
    pub transfer: TransferState,
    /// When the seller's share is sent; the money can be given back until then.
    #[serde(with = "time::serde::rfc3339::option")]
    pub transfer_from: Option<OffsetDateTime>,
    /// Why the payment company refused to send it.
    pub transfer_reason: Option<String>,
    pub can_refund: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct SellerOut {
    pub name: String,
    pub address: String,
    pub contact: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PayerOut {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: String,
}

/// What the page of an order says to whoever holds its address.
#[derive(Clone, Debug)]
pub struct PayPage {
    pub title: String,
    pub amount_minor: i64,
    pub seller: SellerOut,
    pub state: PayState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayState {
    /// It can be paid.
    Open,
    Paid,
    PaidBack,
    /// Too late, or the module is not on the showcase any more.
    Over,
}

pub(super) fn payout_out(a: PayoutAccount) -> PayoutOut {
    PayoutOut {
        name: a.name,
        iban: a.iban,
        address: a.address,
        contact: a.contact,
    }
}

fn payable(o: &Order, now: OffsetDateTime) -> bool {
    o.state == OrderState::Waiting && now < o.created_at + PAY_WITHIN
}

fn refundable(o: &Order) -> bool {
    matches!(o.state, OrderState::Paid | OrderState::Refunding) && o.transfer == TransferState::None
}

pub(super) fn order_out(deps: &Deps, ctx: &Ctx, o: Order) -> OrderOut {
    let selling = o.seller_workspace_id == ctx.workspace_id;
    OrderOut {
        order_id: o.id,
        offer_id: o.offer_id,
        selling,
        state: o.state,
        amount_minor: o.amount_minor,
        seller_minor: o.seller_minor,
        currency: CURRENCY,
        pay_url: Some(&o)
            .filter(|o| !selling && payable(o, ctx.now))
            .and_then(|o| page_url(deps, o.id).ok())
            .map(String::from),
        paid_at: o.paid_at,
        installed: o.installed_at.is_some(),
        transfer: o.transfer,
        transfer_from: o
            .paid_at
            .filter(|_| o.state == OrderState::Paid)
            .map(|at| at + HOLD),
        can_refund: refundable(&o),
        seller: seller_of(&o),
        title: o.title,
        payer: PayerOut {
            name: o.payer_name,
            email: o.payer_email,
            phone: o.payer_phone,
            address: o.payer_address,
        },
        transfer_reason: o.transfer_reason,
    }
}

fn seller_of(o: &Order) -> SellerOut {
    SellerOut {
        name: o.seller_name.clone(),
        address: o.seller_address.clone(),
        contact: o.seller_contact.clone(),
    }
}

fn page_url(deps: &Deps, order: Uuid) -> Result<Url, AppError> {
    public_url(deps.apps.as_ref(), &format!("{PAY_PATH}/{order}"))
}

fn desk(deps: &Deps) -> Result<std::sync::Arc<dyn PaymentDesk>, AppError> {
    deps.connectors.payments().ok_or_else(|| {
        conflict(
            "payments_not_open",
            "Jeeta cannot take a payment at the moment",
        )
    })
}

// ---------------------------------------------------------------------------------------------
// The seller's account
// ---------------------------------------------------------------------------------------------

/// `raw` as a Turkish IBAN without spaces, its check digits holding.
fn iban(raw: &str) -> Result<String, AppError> {
    let v: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let digits = v.strip_prefix("TR").unwrap_or("");
    let right = digits.len() == 24
        && digits.bytes().all(|b| b.is_ascii_digit())
        // ISO 13616: the account, then the country as 2927, then the check digits, modulo 97.
        && format!("{}2927{}", &digits[2..], &digits[..2])
            .bytes()
            .fold(0u32, |rest, b| (rest * 10 + u32::from(b - b'0')) % 97)
            == 1;
    if right {
        Ok(v)
    } else {
        Err(invalid("iban", "iban: a Turkish IBAN, TR and 24 digits"))
    }
}

/// Says who is paid for what this business sells. A buyer reads the name, the address and the
/// contact before paying; the IBAN is never shown to one.
pub async fn payout_set(deps: &Deps, ctx: &Ctx, input: PayoutInput) -> Result<PayoutOut, AppError> {
    speaks(ctx)?;
    let account = PayoutAccount {
        workspace_id: ctx.workspace_id,
        name: text("name", &input.name, 120, true)?,
        iban: iban(&input.iban)?,
        address: text("address", &input.address, 400, true)?,
        contact: text("contact", &input.contact, 200, true)?,
        updated_at: ctx.now,
    };
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.showcase().save_payout(&account).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "showcase.payout_set",
            "workspace",
            ctx.workspace_id,
            json!({}),
        )?)
        .await?;
    repos.commit().await?;
    Ok(payout_out(account))
}

// ---------------------------------------------------------------------------------------------
// Buying
// ---------------------------------------------------------------------------------------------

/// Orders a module with a price. Nothing is paid yet: the answer names the page to pay on.
pub async fn buy(deps: &Deps, ctx: &Ctx, id: Uuid, input: BuyInput) -> Result<OrderOut, AppError> {
    speaks(ctx)?;
    desk(deps)?;
    page_url(deps, id)?;
    let phone: String = input.phone.chars().filter(char::is_ascii_digit).collect();
    if !(10..=15).contains(&phone.len()) {
        return Err(invalid("phone", "phone: 10 to 15 digits"));
    }
    let email =
        Email::parse(&input.email).map_err(|_| invalid("email", "email: not an address"))?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let (offer, version) = showcase::seen(repos.as_mut(), ctx, id).await?;
    let had = showcase::had(repos.as_mut(), ctx).await?;
    if had.may_take(id, &version.pricing) {
        return Err(conflict(
            "nothing_to_pay",
            "this module is open to you already: take it",
        ));
    }
    let Pricing::Price { price_minor } = version.pricing else {
        return Err(conflict(
            "not_for_a_price",
            "the seller names a price for this module: ask for a quote",
        ));
    };
    if input.price_minor != price_minor {
        return Err(conflict(
            "price_changed",
            "the price is not the one you said yes to; read the offer again",
        ));
    }
    let seller = deps
        .uow
        .platform()
        .await?
        .showcase_payout(offer.workspace_id)
        .await?
        .ok_or_else(gone)?;
    let order = Order {
        id: deps.ids.uuid(),
        workspace_id: ctx.workspace_id,
        seller_workspace_id: offer.workspace_id,
        offer_id: id,
        title: version.title,
        seller_name: seller.name,
        seller_address: seller.address,
        seller_contact: seller.contact,
        amount_minor: price_minor,
        seller_minor: price_minor - price_minor * JEETA_PERCENT / 100,
        payer_name: text("name", &input.name, 60, true)?,
        payer_email: email.as_str().to_owned(),
        payer_phone: phone,
        payer_address: text("address", &input.address, 400, true)?,
        state: OrderState::Waiting,
        attempts: 0,
        paid_no: None,
        paid_at: None,
        installed_at: None,
        transfer: TransferState::None,
        transfer_reason: None,
        created_at: ctx.now,
        updated_at: ctx.now,
    };
    repos.showcase().add_order(&order).await?;
    let payload = json!({ "offer_id": id, "amount_minor": price_minor });
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "showcase.ordered",
            "order",
            order.id,
            payload,
        )?)
        .await?;
    repos.commit().await?;
    Ok(order_out(deps, ctx, order))
}

/// The page of order `id`; `None` when there is no such order.
pub async fn pay_page(deps: &Deps, id: Uuid) -> Result<Option<PayPage>, AppError> {
    let mut platform = deps.uow.platform().await?;
    let Some(order) = platform.showcase_order(id).await? else {
        return Ok(None);
    };
    let state = match order.state {
        OrderState::Paid => PayState::Paid,
        OrderState::Refunding | OrderState::Refunded => PayState::PaidBack,
        OrderState::Waiting => {
            let on_show = payable(&order, deps.clock.now())
                && platform
                    .showcase_listed()
                    .await?
                    .iter()
                    .any(|(o, _)| o.id == order.offer_id);
            if on_show {
                PayState::Open
            } else {
                PayState::Over
            }
        }
    };
    Ok(Some(PayPage {
        seller: seller_of(&order),
        title: order.title,
        amount_minor: order.amount_minor,
        state,
    }))
}

/// The number attempt `attempt` of `order` has at the payment company.
fn order_no(order: Uuid, attempt: i32) -> String {
    format!("{}{attempt:02}", order.simple())
}

fn order_of(no: &str) -> Option<Uuid> {
    Uuid::try_parse(no.get(..32)?).ok()
}

/// Opens the payment company's form for order `id`, for a payer calling from `ip`. `None` when
/// the order cannot be paid (any more).
pub async fn pay_open(deps: &Deps, id: Uuid, ip: String) -> Result<Option<Url>, AppError> {
    let desk = desk(deps)?;
    if pay_page(deps, id).await?.map(|p| p.state) != Some(PayState::Open) {
        return Ok(None);
    }
    let page = page_url(deps, id)?;
    let now = deps.clock.now();
    let mut platform = deps.uow.platform().await?;
    let Some(mut order) = platform
        .showcase_order(id)
        .await?
        .filter(|o| payable(o, now) && o.attempts < MAX_ATTEMPTS)
    else {
        return Ok(None);
    };
    order.attempts += 1;
    order.updated_at = now;
    platform.showcase_save_order(&order).await?;
    platform.commit().await?;
    let charge = Charge {
        order_no: order_no(id, order.attempts),
        title: order.title,
        amount_minor: order.amount_minor,
        payer: Payer {
            name: order.payer_name,
            email: order.payer_email,
            phone: order.payer_phone,
            address: order.payer_address,
            ip,
        },
        paid_url: page.clone(),
        failed_url: page,
    };
    desk.open(&charge).await.map(Some).map_err(|e| {
        tracing::error!(kind = e.kind(), error = %e, "a payment form could not be opened");
        AppError::internal("the payment form could not be opened")
    })
}

// ---------------------------------------------------------------------------------------------
// What the payment company tells
// ---------------------------------------------------------------------------------------------

/// Takes in a payment's notice. `false` when it is not the company's; an error means it should be
/// sent again.
pub async fn payment_notice(deps: &Deps, body: &[u8]) -> Result<bool, AppError> {
    let desk = desk(deps)?;
    let Some(notice) = desk.payment_notice(body) else {
        return Ok(false);
    };
    if !notice.paid {
        return Ok(true);
    }
    let now = deps.clock.now();
    let mut platform = deps.uow.platform().await?;
    let order = match order_of(&notice.order_no) {
        Some(id) => platform.showcase_order(id).await?,
        None => None,
    };
    let Some(mut order) = order else {
        tracing::error!("a payment came in for no order of the showcase");
        return Ok(true);
    };
    // One payment at a time per buyer, so that the same module is not paid twice.
    platform.workspace_lock(order.workspace_id).await?;
    let repeated = order.paid_no.as_ref() == Some(&notice.order_no);
    if repeated && order.installed_at.is_some() {
        return Ok(true);
    }
    if !repeated {
        let bought = platform.showcase_paid_orders().await?.iter().any(|o| {
            (o.workspace_id, o.offer_id) == (order.workspace_id, order.offer_id)
                && o.state == OrderState::Paid
        });
        if bought
            || order.state != OrderState::Waiting
            || notice.collected_minor < order.amount_minor
        {
            drop(platform);
            return pay_back_extra(desk.as_ref(), &notice.order_no, notice.collected_minor).await;
        }
        order.state = OrderState::Paid;
        order.paid_no = Some(notice.order_no);
        order.paid_at = Some(now);
        order.updated_at = now;
        platform.showcase_save_order(&order).await?;
        for ws in [order.workspace_id, order.seller_workspace_id] {
            let payload = json!({ "offer_id": order.offer_id, "amount_minor": order.amount_minor });
            let ctx = acting(ws, now);
            platform
                .ledger_append(ledger_entry(
                    &ctx,
                    "showcase.paid",
                    "order",
                    order.id,
                    payload,
                )?)
                .await?;
        }
        platform.commit().await?;
    } else {
        drop(platform);
    }
    if order.state == OrderState::Paid
        && let Err(e) = deliver(deps, &order, now).await
    {
        // The scheduler tries again, and pays the order back when it cannot be done.
        tracing::warn!(order = %order.id, code = e.code.as_str(), "a paid module is not in place yet");
    }
    Ok(true)
}

/// Gives back a payment no order needs: a second one for the same module, or one that is short.
async fn pay_back_extra(
    desk: &dyn PaymentDesk,
    order_no: &str,
    amount_minor: i64,
) -> Result<bool, AppError> {
    match desk.refund(order_no, amount_minor).await {
        Ok(()) => {}
        Err(e) if e.is_retriable() => {
            return Err(AppError::internal(
                "an extra payment could not be given back",
            ));
        }
        Err(e) => {
            tracing::error!(kind = e.kind(), error = %e, order_no, "an extra payment needs a person at the payment company");
        }
    }
    Ok(true)
}

/// Takes in the notice that sellers' shares arrived. `false` when it is not the company's.
pub async fn transfer_notice(deps: &Deps, body: &[u8]) -> Result<bool, AppError> {
    let Some(arrived) = desk(deps)?.transfer_notice(body) else {
        return Ok(false);
    };
    for id in arrived.iter().filter_map(|no| order_of(no)) {
        let mut platform = deps.uow.platform().await?;
        let Some(mut order) = platform.showcase_order(id).await? else {
            continue;
        };
        order.transfer = TransferState::Arrived;
        order.transfer_reason = None;
        order.updated_at = deps.clock.now();
        platform.showcase_save_order(&order).await?;
        platform.commit().await?;
    }
    Ok(true)
}

fn acting(ws: WorkspaceId, now: OffsetDateTime) -> Ctx {
    system_ctx(ws, now, "showcase")
}

/// Puts a paid module into its buyer's workspace, once.
async fn deliver(deps: &Deps, order: &Order, now: OffsetDateTime) -> Result<(), AppError> {
    let ctx = acting(order.workspace_id, now);
    super::knowledge::settle::ready(deps, &ctx).await?;
    let mut repos = deps.uow.tenant(order.workspace_id).await?;
    repos.workspace().lock().await?;
    let (offer, version) = showcase::seen(repos.as_mut(), &ctx, order.offer_id).await?;
    let taking = showcase::had(repos.as_mut(), &ctx)
        .await?
        .taking(order.offer_id)
        .cloned();
    // One the buyer already took for good is there.
    if taking
        .as_ref()
        .is_none_or(|t| t.ended || t.trial_until.is_some())
    {
        showcase::put(repos.as_mut(), &ctx, &offer, version, taking, None, None).await?;
        repos.commit().await?;
    } else {
        drop(repos);
    }
    let mut platform = deps.uow.platform().await?;
    if let Some(mut order) = platform.showcase_order(order.id).await? {
        order.installed_at = Some(now);
        order.updated_at = now;
        platform.showcase_save_order(&order).await?;
        platform.commit().await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Giving the money back
// ---------------------------------------------------------------------------------------------

/// Gives the whole price back to the card it came from and takes the module out of the buyer's
/// workspace. Its seller or the showcase's reviewer does it, until the seller's share is sent.
pub async fn refund(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<OrderOut, AppError> {
    super::knowledge::person(ctx)?;
    let reviewer = showcase::reviews_here(deps, ctx).await?;
    let order = {
        let mut platform = deps.uow.platform().await?;
        platform.showcase_order(id).await?
    }
    .filter(|o| reviewer || o.seller_workspace_id == ctx.workspace_id)
    .ok_or_else(|| AppError::not_found("no such order"))?;
    if !reviewer {
        ctx.require(Permission::CapabilitiesManage)?;
    }
    let order = pay_back(deps, order.id, ctx.now).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let payload = json!({ "offer_id": order.offer_id, "amount_minor": order.amount_minor });
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "showcase.refunded",
            "order",
            id,
            payload,
        )?)
        .await?;
    repos.commit().await?;
    Ok(order_out(deps, ctx, order))
}

async fn pay_back(deps: &Deps, id: Uuid, now: OffsetDateTime) -> Result<Order, AppError> {
    let desk = desk(deps)?;
    let mut platform = deps.uow.platform().await?;
    let mut order = platform
        .showcase_order(id)
        .await?
        .filter(refundable)
        .ok_or_else(|| {
            conflict(
                "too_late_to_refund",
                "there is nothing to give back here: it is not paid, was given back already, or \
                 the seller's share is on its way",
            )
        })?;
    let first = order.state == OrderState::Paid;
    order.state = OrderState::Refunding;
    order.updated_at = now;
    platform.showcase_save_order(&order).await?;
    platform.commit().await?;
    let no = order.paid_no.clone().unwrap_or_default();
    match desk.refund(&no, order.amount_minor).await {
        Ok(()) => order.state = OrderState::Refunded,
        // Surely not done; an earlier try whose answer never came may still have been.
        Err(e) if e.kind() != "unknown" && first => {
            order.state = OrderState::Paid;
            save(deps, &order).await?;
            return Err(refused("refund_refused", &e));
        }
        Err(e) => return Err(refused("refund_unsure", &e)),
    }
    save(deps, &order).await?;
    showcase::take_out(
        deps,
        &acting(order.workspace_id, now),
        order.offer_id,
        false,
    )
    .await?;
    Ok(order)
}

fn refused(reason: &str, e: &ConnectorError) -> AppError {
    let message = if reason == "refund_unsure" {
        "the payment company did not say whether the money went back: look at the payment there \
         before you ask again"
    } else {
        "the payment company did not give the money back; the order stays as it was"
    };
    AppError {
        code: ErrorCode::Conflict,
        message: message.into(),
        details: json!({ "reason": reason, "provider": e.to_string() }),
    }
}

async fn save(deps: &Deps, order: &Order) -> Result<(), AppError> {
    let mut platform = deps.uow.platform().await?;
    platform.showcase_save_order(order).await?;
    platform.commit().await
}

// ---------------------------------------------------------------------------------------------
// The scheduler's part
// ---------------------------------------------------------------------------------------------

/// What one [`tick`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ticked {
    pub changed: u64,
    pub failed: u64,
}

/// Takes out the modules whose trial is over, puts in or pays back the paid ones that are not in
/// place, and sends the sellers' shares whose time has come.
pub async fn tick(deps: &Deps, now: OffsetDateTime) -> Result<Ticked, AppError> {
    let mut done = Ticked::default();
    let mut count = |what: &'static str, id: Uuid, r: Result<bool, AppError>| match r {
        Ok(changed) => done.changed += u64::from(changed),
        Err(e) => {
            done.failed += 1;
            tracing::error!(what, %id, code = e.code.as_str(), error = %e, "a showcase sale could not move on");
        }
    };
    let trials = deps.uow.platform().await?.showcase_trials_over(now).await?;
    for t in trials {
        let ctx = acting(t.workspace_id, now);
        let r = showcase::take_out(deps, &ctx, t.offer_id, true).await;
        count("trial", t.offer_id, r);
    }
    let paid = deps.uow.platform().await?.showcase_paid_orders().await?;
    for order in paid.iter().filter(|o| o.state == OrderState::Paid) {
        let Some(paid_at) = order.paid_at else {
            continue;
        };
        if order.installed_at.is_none() {
            let r = match deliver(deps, order, now).await {
                Err(_) if paid_at + DELIVER_WITHIN <= now => {
                    pay_back(deps, order.id, now).await.map(|_| true)
                }
                r => r.map(|()| true),
            };
            count("delivery", order.id, r);
        } else if order.transfer == TransferState::None && paid_at + HOLD <= now {
            count("transfer", order.id, send_share(deps, order.id, now).await);
        }
    }
    Ok(done)
}

/// Asks for the seller's share of order `id` to be sent. One the company refuses is asked for
/// again at the next run: the seller may have corrected the account.
async fn send_share(deps: &Deps, id: Uuid, now: OffsetDateTime) -> Result<bool, AppError> {
    let desk = desk(deps)?;
    let mut platform = deps.uow.platform().await?;
    let Some(mut order) = platform
        .showcase_order(id)
        .await?
        .filter(|o| o.state == OrderState::Paid && o.transfer == TransferState::None)
    else {
        return Ok(false);
    };
    let Some(account) = platform.showcase_payout(order.seller_workspace_id).await? else {
        return Ok(false);
    };
    order.transfer = TransferState::Sending;
    order.updated_at = now;
    platform.showcase_save_order(&order).await?;
    platform.commit().await?;
    let transfer = Transfer {
        order_no: order.paid_no.clone().unwrap_or_default(),
        transfer_no: order_no(id, 0),
        seller_minor: order.seller_minor,
        total_minor: order.amount_minor,
        name: account.name,
        iban: account.iban,
    };
    let sent = desk.transfer(&transfer).await;
    match &sent {
        Ok(()) => {
            order.transfer = TransferState::Sent;
            order.transfer_reason = None;
        }
        // It may have been done: it stays `Sending` until the company's notice, or a person.
        Err(e) if e.kind() == "unknown" => {}
        Err(e) => {
            order.transfer = TransferState::None;
            order.transfer_reason = Some(e.to_string().chars().take(300).collect());
        }
    }
    save(deps, &order).await?;
    match sent {
        Ok(()) => Ok(true),
        Err(e) => Err(AppError::internal(format!("the share was not sent: {e}"))),
    }
}

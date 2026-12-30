//! The sales and order module (`sales.*`, migration `0078_sales`): what happens after a sale.
//!
//! One stage list: the inbox's nine stages up to the sale (`new` … `won`, their labels the
//! inbox's own) and, after it, the stages the workspace names itself ([`stages_set`], or one of
//! the ready-made [`templates`]: custom product, service, shop, business to business). An order
//! is opened on a journey ([`order_open`]): the journey is reported won through the inbox's own
//! path first, so the inbox's sale record (with where the customer came from) stays the one
//! sale, and the order starts at the list's first stage after the sale.
//!
//! The rules live here, not in an agent's instructions, and the tools refuse what breaks them:
//! - an order's amount stays inside the knowledge base's price range less the largest discount
//!   (`out_of_range`), when the workspace has one;
//! - an order moves one stage at a time (`skipped_stage`), never back;
//! - a stage that needs an approval is left only once the order's latest approval is approved
//!   (`needs_approval`), one that needs a payment once something is paid (`needs_payment`), one
//!   that needs the whole amount once it is paid (`needs_full_payment`);
//! - more than the amount is never paid (`overpaid`).
//!
//! Approvals ([`approval_ask`], [`approval_answer`]) are one record for every module that shows
//! something for approval (a proof of an order, a design, a content): their subject is named by
//! kind and id. Each order step flows on as an `order` record (`usecases::flow`).
//!
//! The work needs `inbox.work`; the stage list and a cancellation need `inbox.manage`.

use std::collections::BTreeMap;

use jt_capability::BudgetItemId;
use jt_inbox::{IdentityChannel, JourneyId, JourneyStatus, PersonId, Source};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Deps, invalid, ledger_entry, pages};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::sales::{
    ApprovalAnswer, ApprovalRow, Approver, MAX_HISTORY, MAX_ORDER_PAGE, MAX_STAGES, OrderRow,
    OrderStep, StageRow,
};
use crate::usecases::budget;
use crate::usecases::inbox::{journeys, people};
use crate::usecases::modules::SALES;

/// The inbox's stages up to the sale, in their order: every list starts with them.
pub const BEFORE_SALE: &[&str] = &[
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

/// What a customer answers to "where did you hear about us?" (`0091_agency_numbers`): one word
/// for each way, so orders can be counted by it. `unknown`: asked, and they do not remember.
pub const HEARD_FROM: &[&str] = &[
    "instagram",
    "facebook",
    "tiktok",
    "google",
    "website",
    "marketplace",
    "friend",
    "returning",
    "other",
    "unknown",
];

fn heard_ok(from: &str) -> Result<(), AppError> {
    if HEARD_FROM.contains(&from) {
        Ok(())
    } else {
        Err(invalid(
            "heard_from",
            "heard_from is one of the listed ways",
        ))
    }
}

/// A ready-made list of stages after the sale.
#[derive(Clone, Debug, Serialize)]
pub struct Template {
    pub key: &'static str,
    pub label: &'static str,
    pub stages: Vec<StageRow>,
}

fn stage(key: &str, label: &str, approval: bool, payment: bool, full: bool) -> StageRow {
    StageRow {
        key: key.into(),
        label: label.into(),
        needs_approval: approval,
        needs_payment: payment,
        needs_full_payment: full,
    }
}

/// The ready-made lists: a workspace starts from one and changes it as it works.
pub fn templates() -> Vec<Template> {
    vec![
        Template {
            key: "custom_product",
            label: "Custom product",
            stages: vec![
                stage("deposit", "Deposit", false, true, false),
                stage("proof", "Preview approval", true, false, false),
                stage("production", "Production", false, false, false),
                stage("shipping", "Shipping", false, false, true),
                stage("delivered", "Delivered", false, false, false),
            ],
        },
        Template {
            key: "service",
            label: "Service",
            stages: vec![
                stage("scheduled", "Scheduled", false, false, false),
                stage("in_progress", "In progress", false, false, false),
                stage("review", "Customer approval", true, false, false),
                stage("done", "Done", false, false, true),
            ],
        },
        Template {
            key: "shop",
            label: "Shop order",
            stages: vec![
                stage("paid", "Paid", false, false, true),
                stage("packed", "Packed", false, false, false),
                stage("shipped", "Shipped", false, false, false),
                stage("delivered", "Delivered", false, false, false),
            ],
        },
        Template {
            key: "b2b",
            label: "Sale to a business",
            stages: vec![
                stage("contract", "Contract approval", true, false, false),
                stage("invoice", "Invoice", false, false, false),
                stage("delivery", "Delivery", false, true, false),
                stage("paid", "Collected", false, false, true),
            ],
        },
    ]
}

fn key_ok(field: &str, key: &str) -> Result<(), AppError> {
    let b = key.as_bytes();
    if !(2..=32).contains(&b.len())
        || !b[0].is_ascii_lowercase()
        || !b
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
    {
        return Err(invalid(
            field,
            "a key is 2 to 32 of a-z, 0-9 and _, a letter first",
        ));
    }
    Ok(())
}

fn text(field: &str, v: &str, min: usize, max: usize) -> Result<(), AppError> {
    let n = v.trim().chars().count();
    if n < min || v.chars().count() > max {
        return Err(invalid(
            field,
            &format!("{field} is {min} to {max} characters"),
        ));
    }
    if v.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(invalid(
            field,
            &format!("{field} holds a control character"),
        ));
    }
    Ok(())
}

fn refused(reason: &str, message: &str, details: Value) -> AppError {
    let mut d = json!({ "reason": reason });
    if let (Some(d), Value::Object(more)) = (d.as_object_mut(), details) {
        d.extend(more);
    }
    AppError::conflict_with(message, d)
}

/// One stage of the whole list.
#[derive(Clone, Debug, Serialize)]
pub struct ListedStage {
    pub key: String,
    pub label: String,
    /// One of the inbox's stages up to the sale: those move with the conversation, not here.
    pub inbox: bool,
    pub needs_approval: bool,
    pub needs_payment: bool,
    pub needs_full_payment: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct StagesOut {
    /// The whole list: the inbox's stages, then the workspace's own.
    pub stages: Vec<ListedStage>,
    /// Whether the workspace named its stages after the sale; until it does no order opens.
    pub set: bool,
    /// Whether customers are asked for a video and a word once their order is done.
    pub ask_customers: bool,
    pub templates: Vec<Template>,
}

pub(super) async fn after_sale(
    repos: &mut dyn TenantRepos,
) -> Result<Option<Vec<StageRow>>, AppError> {
    repos.sales().stages().await
}

async fn stages_out(repos: &mut dyn TenantRepos) -> Result<StagesOut, AppError> {
    let labels = crate::usecases::inbox::dictionaries::status_labels(repos)
        .await?
        .effective;
    let own = after_sale(repos).await?;
    let mut stages: Vec<ListedStage> = BEFORE_SALE
        .iter()
        .map(|k| ListedStage {
            key: (*k).into(),
            label: labels.get(*k).cloned().unwrap_or_else(|| (*k).into()),
            inbox: true,
            needs_approval: false,
            needs_payment: false,
            needs_full_payment: false,
        })
        .collect();
    stages.extend(own.iter().flatten().map(|s| ListedStage {
        key: s.key.clone(),
        label: s.label.clone(),
        inbox: false,
        needs_approval: s.needs_approval,
        needs_payment: s.needs_payment,
        needs_full_payment: s.needs_full_payment,
    }));
    Ok(StagesOut {
        stages,
        set: own.is_some(),
        ask_customers: repos.sales().asks_customers().await?,
        templates: templates(),
    })
}

/// The workspace's whole stage list and the ready-made lists.
pub async fn stages_get(deps: &Deps, ctx: &Ctx) -> Result<StagesOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    stages_out(repos.as_mut()).await
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StagesSetInput {
    /// The stages after the sale, in their order. Or leave out and name a template.
    #[serde(default)]
    pub stages: Option<Vec<StageRow>>,
    /// A ready-made list's key ([`templates`]).
    #[serde(default)]
    pub template: Option<String>,
    /// Ask customers for a video and a word once their order is done ([`super::aftercare`]).
    /// Alone, it leaves the stages as they are.
    #[serde(default)]
    pub ask_customers: Option<bool>,
}

fn check_stages(stages: &[StageRow]) -> Result<(), AppError> {
    if stages.is_empty() || stages.len() > MAX_STAGES {
        return Err(invalid(
            "stages",
            "a list has 1 to 20 stages after the sale",
        ));
    }
    for (i, s) in stages.iter().enumerate() {
        key_ok("stages.key", &s.key)?;
        if BEFORE_SALE.contains(&s.key.as_str()) {
            return Err(invalid(
                "stages.key",
                "the inbox's stages come before; name another",
            ));
        }
        if stages[..i].iter().any(|o| o.key == s.key) {
            return Err(invalid("stages.key", "each stage has its own key"));
        }
        text("stages.label", &s.label, 1, 60)?;
    }
    Ok(())
}

/// Turns asking customers on or off. It writes to customers, so an agent never turns it on.
async fn ask(repos: &mut dyn TenantRepos, ctx: &Ctx, on: bool) -> Result<(), AppError> {
    if on && !matches!(ctx.actor, jt_ledger::Actor::Human { .. }) {
        return Err(AppError::forbidden_with(
            "a person decides whether customers are written to",
            json!({ "reason": "human_required" }),
        ));
    }
    repos.sales().set_asks_customers(on, ctx.now).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.customers.ask_set",
            "workspace",
            ctx.workspace_id,
            json!({ "on": on }),
        )?)
        .await?;
    Ok(())
}

/// Sets the stages after the sale, whole: from `stages` or a template. An open order's stage
/// stays in the list: `CONFLICT stage_in_use` names the keys that would leave it.
pub async fn stages_set(
    deps: &Deps,
    ctx: &Ctx,
    input: StagesSetInput,
) -> Result<StagesOut, AppError> {
    ctx.require(Permission::InboxManage)?;
    if let (None, None, Some(on)) = (&input.stages, &input.template, input.ask_customers) {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        ask(repos.as_mut(), ctx, on).await?;
        let out = stages_out(repos.as_mut()).await?;
        repos.commit().await?;
        return Ok(out);
    }
    let stages = match (input.stages, input.template.as_deref()) {
        (Some(s), None) => s,
        (None, Some(t)) => {
            templates()
                .into_iter()
                .find(|x| x.key == t)
                .ok_or_else(|| invalid("template", "no such template"))?
                .stages
        }
        _ => return Err(invalid("stages", "give either stages or a template")),
    };
    let stages: Vec<StageRow> = stages
        .into_iter()
        .map(|mut s| {
            s.label = s.label.trim().to_owned();
            s
        })
        .collect();
    check_stages(&stages)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let open = repos.sales().orders(true, MAX_ORDER_PAGE).await?;
    let mut gone: Vec<String> = open
        .iter()
        .filter(|o| !stages.iter().any(|s| s.key == o.stage))
        .map(|o| o.stage.clone())
        .collect();
    gone.sort();
    gone.dedup();
    if !gone.is_empty() {
        return Err(refused(
            "stage_in_use",
            "open orders stand at stages the new list drops",
            json!({ "stages": gone }),
        ));
    }
    repos.sales().save_stages(&stages, ctx.now).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.stages.set",
            "workspace",
            ctx.workspace_id,
            json!({ "keys": stages.iter().map(|s| s.key.as_str()).collect::<Vec<_>>() }),
        )?)
        .await?;
    if let Some(on) = input.ask_customers {
        ask(repos.as_mut(), ctx, on).await?;
    }
    let out = stages_out(repos.as_mut()).await?;
    repos.commit().await?;
    Ok(out)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderOpenInput {
    /// Who buys: exactly one of the three. The journey of a conversation, a known person (their
    /// open journey, or a new one), or a customer written here (matched to a known person by the
    /// phone or email, else kept as a new one): a sale needs no conversation behind it.
    #[serde(default)]
    pub journey_id: Option<JourneyId>,
    #[serde(default)]
    pub person_id: Option<PersonId>,
    #[serde(default)]
    pub customer: Option<CustomerInput>,
    /// What was sold: 1 to 200 characters.
    pub product: String,
    /// How much, in the currency's smallest unit: more than 0.
    pub amount_minor: i64,
    /// Three capital letters; `TRY` when left out.
    #[serde(default)]
    pub currency: Option<String>,
    /// Paid already (a deposit taken with the sale).
    #[serde(default)]
    pub paid_minor: Option<i64>,
    /// The caller's own key for this order: a second call with it answers the same order.
    pub request_key: String,
    #[serde(default)]
    pub note: String,
    /// Where the customer says they heard of the business ([`HEARD_FROM`]).
    #[serde(default)]
    pub heard_from: Option<String>,
    /// The discount code the customer used (up to 40 characters): the campaign it belongs to
    /// counts the sale (`usecases::board`).
    #[serde(default)]
    pub code: Option<String>,
}

/// A customer as whoever opens the order knows them: a name and a phone or an email.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomerInput {
    pub name: String,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OrderOut {
    pub order: OrderRow,
    /// The stage's label, and the next stage's key and what keeps the order from it (none when
    /// nothing does).
    pub stage_label: String,
    pub next: Option<String>,
    pub blocked_by: Option<String>,
    pub approvals: Vec<ApprovalRow>,
    /// What brought the customer as the platform told it (`inbox::touches`): the ad, post or link
    /// their first message came through. Beside `order.heard_from`, the customer's own answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub came_by: Option<Value>,
}

/// The approval the order's current stage waits for: its latest one.
fn latest_answer(approvals: &[ApprovalRow]) -> Option<ApprovalAnswer> {
    approvals.last().and_then(|a| a.answer)
}

/// What keeps `order` from leaving its stage, as a refusal's reason.
pub(super) fn blocker(
    order: &OrderRow,
    here: &StageRow,
    approvals: &[ApprovalRow],
) -> Option<&'static str> {
    if here.needs_approval && latest_answer(approvals) != Some(ApprovalAnswer::Approved) {
        Some("needs_approval")
    } else if here.needs_payment && order.paid_minor <= 0 {
        Some("needs_payment")
    } else if here.needs_full_payment && order.paid_minor < order.amount_minor {
        Some("needs_full_payment")
    } else {
        None
    }
}

/// How many open orders something keeps from their next stage: an approval, a payment.
pub(crate) async fn held_orders(repos: &mut dyn TenantRepos) -> Result<u64, AppError> {
    let Some(stages) = after_sale(repos).await? else {
        return Ok(0);
    };
    let mut held = 0;
    for order in repos.sales().orders(true, MAX_ORDER_PAGE).await? {
        let Some(here) = stages.iter().find(|s| s.key == order.stage) else {
            continue;
        };
        // Its approvals are read only where the stage asks for one.
        let approvals = if here.needs_approval {
            repos
                .sales()
                .approvals_for("order", &order.id.to_string())
                .await?
        } else {
            Vec::new()
        };
        held += u64::from(blocker(&order, here, &approvals).is_some());
    }
    Ok(held)
}

pub(super) async fn order_out(
    repos: &mut dyn TenantRepos,
    order: OrderRow,
) -> Result<OrderOut, AppError> {
    let mut out = orders_out(repos, vec![order]).await?;
    out.pop()
        .ok_or_else(|| AppError::internal("an order was not answered"))
}

/// `orders` in their order, each with what [`OrderOut`] says of it; one read per kind.
async fn orders_out(
    repos: &mut dyn TenantRepos,
    orders: Vec<OrderRow>,
) -> Result<Vec<OrderOut>, AppError> {
    let stages = after_sale(repos).await?.unwrap_or_default();
    let mut approvals: BTreeMap<String, Vec<ApprovalRow>> = BTreeMap::new();
    let ids: Vec<String> = orders.iter().map(|o| o.id.to_string()).collect();
    for a in repos.sales().approvals_of("order", &ids).await? {
        approvals.entry(a.subject_id.clone()).or_default().push(a);
    }
    let journeys: Vec<_> = orders.iter().map(|o| o.journey_id).collect();
    let mut came_by = BTreeMap::new();
    // The earliest first: the one kept is what brought the customer.
    for t in repos.touches().for_journeys(&journeys).await? {
        came_by
            .entry(t.journey_id)
            .or_insert_with(|| crate::usecases::inbox::touches::as_record(&t));
    }
    let view = |order: OrderRow| {
        let approvals = approvals.remove(&order.id.to_string()).unwrap_or_default();
        let came_by = came_by.get(&order.journey_id).cloned();
        order_view(&stages, order, approvals, came_by)
    };
    Ok(orders.into_iter().map(view).collect())
}

fn order_view(
    stages: &[StageRow],
    order: OrderRow,
    approvals: Vec<ApprovalRow>,
    came_by: Option<Value>,
) -> OrderOut {
    let at = stages.iter().position(|s| s.key == order.stage);
    let here = at.map(|i| &stages[i]);
    let closed = order.closed_at.is_some();
    OrderOut {
        came_by,
        stage_label: here.map_or_else(|| order.stage.clone(), |s| s.label.clone()),
        next: if closed {
            None
        } else {
            at.and_then(|i| stages.get(i + 1)).map(|s| s.key.clone())
        },
        blocked_by: if closed {
            None
        } else {
            here.and_then(|h| blocker(&order, h, &approvals))
                .map(str::to_owned)
        },
        approvals,
        order,
    }
}

/// The amount an order may have: inside the knowledge base's price range less its largest
/// discount, when the workspace set one in the same currency.
async fn price_ok(
    repos: &mut dyn TenantRepos,
    amount: i64,
    currency: &str,
) -> Result<(), AppError> {
    let Some(auto) = repos
        .knowledge()
        .settings()
        .await?
        .and_then(|s| s.auto_reply)
    else {
        return Ok(());
    };
    let Some(range) = auto.price.clone() else {
        return Ok(());
    };
    if range.currency != currency {
        return Ok(());
    }
    let max_off = i64::from(auto.discount().1);
    let floor = range.min_minor * (100 - max_off) / 100;
    if amount < floor || amount > range.max_minor {
        return Err(refused(
            "out_of_range",
            "the amount is outside the price range the knowledge base sets",
            json!({ "min_minor": floor, "max_minor": range.max_minor, "currency": currency }),
        ));
    }
    Ok(())
}

fn step(ctx: &Ctx, what: &str, note: String) -> OrderStep {
    OrderStep {
        what: what.into(),
        from: None,
        to: None,
        amount_minor: None,
        note,
        by: ctx.actor.clone(),
        at: ctx.now,
    }
}

fn push(order: &mut OrderRow, s: OrderStep) {
    order.history.push(s);
    if order.history.len() > MAX_HISTORY {
        let extra = order.history.len() - MAX_HISTORY;
        order.history.drain(..extra);
    }
}

/// The order's step flows on as an `order` record to the modules that take orders.
async fn put_record(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    order: &OrderRow,
    label: &str,
    event: &str,
) -> Result<(), AppError> {
    use crate::usecases::flow::{Origin, kind};
    crate::usecases::flow::put_builtin(
        repos,
        ctx,
        SALES,
        crate::usecases::flow::kind::ORDER,
        &format!("order:{}:{event}", order.id),
        &format!("{} · {label}", order.product),
        &format!(
            "{}.{:02} {} · paid {}.{:02}",
            order.amount_minor / 100,
            order.amount_minor % 100,
            order.currency,
            order.paid_minor / 100,
            order.paid_minor % 100
        ),
        Some(format!("/sales?order={}", order.id)),
        json!({
            "order_id": order.id, "journey_id": order.journey_id, "product": order.product,
            "amount_minor": order.amount_minor, "currency": order.currency,
            "paid_minor": order.paid_minor, "stage": order.stage, "event": event,
            "closed": order.closed_at.is_some(), "cancelled": order.cancelled,
            "heard_from": order.heard_from,
        }),
        &[
            Origin::about(kind::ORDER, "order_id", order.id),
            Origin::about(kind::SALE, "journey_id", order.journey_id.0),
            Origin::lead_of(order.journey_id.0),
        ],
    )
    .await
}

/// The journey the order opens on, whichever way the buyer was named ([`OrderOpenInput`]).
async fn buyer(
    deps: &Deps,
    ctx: &Ctx,
    journey: Option<JourneyId>,
    person: Option<PersonId>,
    customer: Option<CustomerInput>,
    request_key: &str,
) -> Result<JourneyId, AppError> {
    {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        if let Some(won) = journeys::won_with(repos.as_mut(), request_key).await? {
            return Ok(won);
        }
    }
    let person = match (journey, person, customer) {
        (Some(id), None, None) => return Ok(id),
        (None, Some(id), None) => id,
        (None, None, Some(c)) => {
            let identities: Vec<people::IdentityInput> = [
                (IdentityChannel::Phone, c.phone),
                (IdentityChannel::Email, c.email),
            ]
            .into_iter()
            .filter_map(|(channel, value)| {
                let value = value.filter(|v| !v.trim().is_empty())?;
                Some(people::IdentityInput {
                    channel,
                    value,
                    capability_id: None,
                })
            })
            .collect();
            if identities.is_empty() {
                return Err(invalid(
                    "customer",
                    "a customer needs a phone number or an email address",
                ));
            }
            people::create(
                deps,
                ctx,
                people::CreateInput {
                    display_name: c.name,
                    identities,
                    source: Source::Form,
                },
            )
            .await?
            .person
            .id
        }
        _ => {
            return Err(invalid(
                "journey_id",
                "name exactly one of journey_id, person_id or customer",
            ));
        }
    };
    let latest = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let person = people::resolve(repos.as_mut(), person).await?;
        match repos.journeys().open_for(person.id).await? {
            Some(open) => return Ok(open.id),
            None => repos.journeys().latest_for(person.id).await?,
        }
    };
    match latest {
        // Opening the order answers `journey_lost`: a person decides whether it goes on.
        Some(j) if j.status == JourneyStatus::Lost => Ok(j.id),
        _ => Ok(
            journeys::open_for_order(deps, ctx, person, Some(request_key))
                .await?
                .id,
        ),
    }
}

/// Opens an order on journey `journey_id` at the first stage after the sale. A journey not won
/// yet is reported won first, through the inbox's own path (its sale record, with where the
/// customer came from, is the one sale). `CONFLICT no_stages` before the workspace set its
/// stages; `out_of_range` for an amount outside the price range. The same request key answers the
/// same order. Whether the inbox is installed or linked does not matter: an order is this
/// module's own work.
pub async fn order_open(
    deps: &Deps,
    ctx: &Ctx,
    input: OrderOpenInput,
) -> Result<OrderOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let product = input.product.trim().to_owned();
    text("product", &product, 1, 200)?;
    text("note", &input.note, 0, 500)?;
    text("request_key", &input.request_key, 1, 120)?;
    if let Some(from) = &input.heard_from {
        heard_ok(from)?;
    }
    let code = input
        .code
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty());
    text("code", code.as_deref().unwrap_or_default(), 0, 40)?;
    let currency = input.currency.unwrap_or_else(|| "TRY".into());
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(invalid("currency", "currency is three capital letters"));
    }
    if input.amount_minor <= 0 {
        return Err(invalid("amount_minor", "amount_minor is more than 0"));
    }
    let paid = input.paid_minor.unwrap_or(0);
    if !(0..=input.amount_minor).contains(&paid) {
        return Err(invalid("paid_minor", "paid_minor is 0 to the amount"));
    }
    {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        if let Some(o) = repos.sales().order_by_request(&input.request_key).await? {
            return order_out(repos.as_mut(), o).await;
        }
        if after_sale(repos.as_mut()).await?.is_none() {
            return Err(refused(
                "no_stages",
                "name the stages after the sale first (sales.stages_set)",
                json!({ "templates": templates().iter().map(|t| t.key).collect::<Vec<_>>() }),
            ));
        }
        price_ok(repos.as_mut(), input.amount_minor, &currency).await?;
    }
    let journey_id = buyer(
        deps,
        ctx,
        input.journey_id,
        input.person_id,
        input.customer,
        &input.request_key,
    )
    .await?;
    {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let journey = repos
            .journeys()
            .get(journey_id)
            .await?
            .ok_or_else(|| AppError::not_found("no such journey"))?;
        if journey.status == JourneyStatus::Lost {
            return Err(refused("journey_lost", "the journey was lost", json!({})));
        }
        if journey.status != JourneyStatus::Won {
            drop(repos);
            journeys::report(
                deps,
                ctx,
                journey_id,
                journeys::ReportInput {
                    kind: "won".into(),
                    idempotency_key: Some(format!(
                        "{}{}",
                        journeys::ORDER_EVENT,
                        input.request_key
                    )),
                    payload: json!({"product": product, "amount_minor": input.amount_minor,
                                    "currency": currency}),
                },
            )
            .await?;
        }
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let stages = after_sale(repos.as_mut()).await?.unwrap_or_default();
    let first = stages
        .first()
        .ok_or_else(|| AppError::internal("a stage list without stages"))?;
    let mut order = OrderRow {
        id: deps.ids.uuid(),
        workspace_id: ctx.workspace_id,
        journey_id,
        request_key: input.request_key.clone(),
        product,
        amount_minor: input.amount_minor,
        currency,
        paid_minor: paid,
        stage: first.key.clone(),
        history: Vec::new(),
        created_at: ctx.now,
        updated_at: ctx.now,
        closed_at: None,
        cancelled: false,
        heard_from: input.heard_from,
        code,
        thanks: None,
    };
    let mut opened = step(ctx, "opened", input.note);
    opened.to = Some(first.key.clone());
    opened.amount_minor = Some(paid).filter(|p| *p > 0);
    push(&mut order, opened);
    let label = first.label.clone();
    if !repos.sales().insert_order(&order).await? {
        let o = repos
            .sales()
            .order_by_request(&input.request_key)
            .await?
            .ok_or_else(|| AppError::internal("a taken request key without its order"))?;
        return order_out(repos.as_mut(), o).await;
    }
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.order.opened",
            "order",
            order.id,
            json!({"journey_id": order.journey_id, "stage": order.stage,
                   "amount_minor": order.amount_minor, "currency": order.currency}),
        )?)
        .await?;
    put_record(repos.as_mut(), ctx, &order, &label, "opened").await?;
    let out = order_out(repos.as_mut(), order).await?;
    repos.commit().await?;
    Ok(out)
}

async fn locked(repos: &mut dyn TenantRepos, id: Uuid) -> Result<OrderRow, AppError> {
    let o = repos
        .sales()
        .lock_order(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such order"))?;
    if o.closed_at.is_some() {
        return Err(refused("closed", "the order is closed", json!({})));
    }
    Ok(o)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderMoveInput {
    /// The next stage's key: one step at a time.
    pub to: String,
    #[serde(default)]
    pub note: String,
}

/// Moves order `id` to the next stage. `CONFLICT skipped_stage` for any other stage; the rule of
/// the stage it leaves (`needs_approval`, `needs_payment`, `needs_full_payment`) refuses until
/// it is kept. The list's last stage closes the order.
pub async fn order_move(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: OrderMoveInput,
) -> Result<OrderOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    text("note", &input.note, 0, 500)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut order = locked(repos.as_mut(), id).await?;
    let stages = after_sale(repos.as_mut()).await?.unwrap_or_default();
    let at = stages
        .iter()
        .position(|s| s.key == order.stage)
        .ok_or_else(|| AppError::internal("an order at a stage the list lacks"))?;
    let next = stages.get(at + 1);
    if next.map(|s| s.key.as_str()) != Some(input.to.as_str()) {
        return Err(refused(
            "skipped_stage",
            "an order moves to the next stage only",
            json!({ "next": next.map(|s| s.key.clone()) }),
        ));
    }
    let approvals = repos
        .sales()
        .approvals_for("order", &id.to_string())
        .await?;
    if let Some(reason) = blocker(&order, &stages[at], &approvals) {
        return Err(refused(
            reason,
            "the stage's rule is not kept yet",
            json!({ "stage": order.stage }),
        ));
    }
    let to = next
        .cloned()
        .ok_or_else(|| AppError::internal("no next stage"))?;
    let mut moved = step(ctx, "moved", input.note);
    moved.from = Some(order.stage.clone());
    moved.to = Some(to.key.clone());
    push(&mut order, moved);
    order.stage = to.key.clone();
    order.updated_at = ctx.now;
    let last = at + 2 == stages.len();
    if last {
        order.closed_at = Some(ctx.now);
    }
    repos.sales().save_order(&order).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.order.moved",
            "order",
            order.id,
            json!({"from": stages[at].key, "to": to.key, "closed": last}),
        )?)
        .await?;
    put_record(
        repos.as_mut(),
        ctx,
        &order,
        &to.label,
        &format!("stage:{}", to.key),
    )
    .await?;
    let out = order_out(repos.as_mut(), order).await?;
    repos.commit().await?;
    Ok(out)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderPayInput {
    /// What was paid now: more than 0.
    pub amount_minor: i64,
    #[serde(default)]
    pub note: String,
}

/// Records a payment on order `id`. `CONFLICT overpaid` past the amount.
pub async fn order_pay(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: OrderPayInput,
) -> Result<OrderOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    text("note", &input.note, 0, 500)?;
    if input.amount_minor <= 0 {
        return Err(invalid("amount_minor", "amount_minor is more than 0"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut order = locked(repos.as_mut(), id).await?;
    let paid = order.paid_minor.saturating_add(input.amount_minor);
    if paid > order.amount_minor {
        return Err(refused(
            "overpaid",
            "more than the order's amount would be paid",
            json!({ "left_minor": order.amount_minor - order.paid_minor }),
        ));
    }
    order.paid_minor = paid;
    order.updated_at = ctx.now;
    let mut s = step(ctx, "paid", input.note);
    s.amount_minor = Some(input.amount_minor);
    push(&mut order, s);
    repos.sales().save_order(&order).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.order.paid",
            "order",
            order.id,
            json!({"amount_minor": input.amount_minor, "paid_minor": paid}),
        )?)
        .await?;
    let n = order.history.len();
    put_record(
        repos.as_mut(),
        ctx,
        &order,
        "payment",
        &format!("paid:{n}:{paid}"),
    )
    .await?;
    let out = order_out(repos.as_mut(), order).await?;
    repos.commit().await?;
    Ok(out)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderCancelInput {
    /// Why: 1 to 500 characters.
    pub note: String,
}

/// Cancels order `id`: it closes where it stands. The sale on the journey stays as it was.
pub async fn order_cancel(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: OrderCancelInput,
) -> Result<OrderOut, AppError> {
    ctx.require(Permission::InboxManage)?;
    text("note", &input.note, 1, 500)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut order = locked(repos.as_mut(), id).await?;
    order.cancelled = true;
    order.closed_at = Some(ctx.now);
    order.updated_at = ctx.now;
    push(
        &mut order,
        step(ctx, "cancelled", input.note.trim().to_owned()),
    );
    repos.sales().save_order(&order).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.order.cancelled",
            "order",
            order.id,
            json!({"stage": order.stage}),
        )?)
        .await?;
    put_record(repos.as_mut(), ctx, &order, "cancelled", "cancelled").await?;
    let out = order_out(repos.as_mut(), order).await?;
    repos.commit().await?;
    Ok(out)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderHeardInput {
    /// One of [`HEARD_FROM`].
    pub heard_from: String,
}

/// Records where order `id`'s customer heard of the business, or corrects it; on a closed order
/// too, since it is often asked after the delivery.
pub async fn order_heard(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: OrderHeardInput,
) -> Result<OrderOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    heard_ok(&input.heard_from)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut order = repos
        .sales()
        .lock_order(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such order"))?;
    if order.heard_from.as_deref() == Some(input.heard_from.as_str()) {
        return order_out(repos.as_mut(), order).await;
    }
    order.heard_from = Some(input.heard_from);
    order.updated_at = ctx.now;
    repos.sales().save_order(&order).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.order.heard",
            "order",
            order.id,
            json!({"heard_from": order.heard_from}),
        )?)
        .await?;
    let out = order_out(repos.as_mut(), order).await?;
    repos.commit().await?;
    Ok(out)
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrdersListInput {
    /// Closed ones too; open ones only when left out.
    #[serde(default)]
    pub all: bool,
    /// Only this journey's.
    #[serde(default)]
    pub journey_id: Option<JourneyId>,
    /// 1 to 200; 200 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
    /// The `next_cursor` of the page before.
    #[serde(default)]
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OrdersOut {
    pub items: Vec<OrderOut>,
    /// While more follow: the next page's `cursor`. A journey's orders come at once.
    pub next_cursor: Option<String>,
    pub stages: StagesOut,
}

/// The orders, the one changed last first, each with what keeps it from its next stage.
pub async fn orders_list(
    deps: &Deps,
    ctx: &Ctx,
    input: OrdersListInput,
) -> Result<OrdersOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let limit = input.limit.unwrap_or(MAX_ORDER_PAGE);
    if !(1..=MAX_ORDER_PAGE).contains(&limit) {
        return Err(invalid("limit", "limit is 1 to 200"));
    }
    let after = pages::place(input.cursor.as_deref())?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut next_cursor = None;
    let rows = match input.journey_id {
        Some(j) => repos.sales().orders_for_journey(j).await?,
        None => {
            let mut rows = repos
                .sales()
                .orders_after(!input.all, limit + 1, after)
                .await?;
            let more = rows.len() > limit as usize;
            rows.truncate(limit as usize);
            let last = rows.last().filter(|_| more);
            next_cursor = last.map(|o| pages::cursor(o.updated_at, o.id));
            rows
        }
    };
    Ok(OrdersOut {
        next_cursor,
        items: orders_out(repos.as_mut(), rows).await?,
        stages: stages_out(repos.as_mut()).await?,
    })
}

/// Order `id` with its history and approvals.
pub async fn order_get(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<OrderOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let o = repos
        .sales()
        .order(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such order"))?;
    order_out(repos.as_mut(), o).await
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalAskInput {
    /// What it is about: `order`, `design`, `content`, or another module's word.
    pub subject_kind: String,
    pub subject_id: String,
    /// Which version is shown: 1 to 60 characters.
    pub version: String,
    /// The file shown, as the module that keeps it names it.
    #[serde(default)]
    pub file_ref: Option<String>,
    /// What is asked: up to 1000 characters.
    #[serde(default)]
    pub question: String,
}

/// What asking for an approval and reading it needs: an expense is anyone's who may record one.
fn asks_with(subject_kind: &str) -> Permission {
    if subject_kind == budget::EXPENSE {
        Permission::WorkspaceRead
    } else {
        Permission::InboxWork
    }
}

/// Records that something was shown for approval. An order must exist and be open.
pub async fn approval_ask(
    deps: &Deps,
    ctx: &Ctx,
    input: ApprovalAskInput,
) -> Result<ApprovalRow, AppError> {
    ctx.require(asks_with(&input.subject_kind))?;
    key_ok("subject_kind", &input.subject_kind)?;
    text("subject_id", &input.subject_id, 1, 120)?;
    text("version", &input.version, 1, 60)?;
    text("question", &input.question, 0, 1000)?;
    if let Some(f) = &input.file_ref {
        text("file_ref", f, 1, 300)?;
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    if input.subject_kind == "order" {
        let id: Uuid = input
            .subject_id
            .parse()
            .map_err(|_| invalid("subject_id", "an order's id"))?;
        locked(repos.as_mut(), id).await?;
    }
    if input.subject_kind == budget::EXPENSE {
        let id: Uuid = input
            .subject_id
            .parse()
            .map_err(|_| invalid("subject_id", "a budget item's id"))?;
        let item = budget::locked_item(repos.as_mut(), BudgetItemId(id)).await?;
        budget::item_not_retired(&item)?;
        if !budget::needs_approval(&item) {
            return Err(invalid(
                "subject_id",
                "only an expense from a production or tools budget is asked for",
            ));
        }
        if budget::expense_amount(&input.version).is_none() {
            return Err(invalid(
                "version",
                "an expense's version is its amount in the budget item's unit",
            ));
        }
        text("question", &input.question, 1, 1000)?;
    }
    let row = ApprovalRow {
        id: deps.ids.uuid(),
        workspace_id: ctx.workspace_id,
        subject_kind: input.subject_kind,
        subject_id: input.subject_id,
        version: input.version.trim().to_owned(),
        file_ref: input.file_ref,
        question: input.question,
        asked_by: ctx.actor.clone(),
        asked_at: ctx.now,
        answer: None,
        approver: None,
        note: String::new(),
        answered_at: None,
    };
    repos.sales().insert_approval(&row).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.approval.asked",
            "approval",
            row.id,
            json!({"subject_kind": row.subject_kind, "subject_id": row.subject_id,
                   "version": row.version}),
        )?)
        .await?;
    repos.commit().await?;
    Ok(row)
}

/// Who answered: the customer (in a message) or the person calling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnsweredBy {
    Customer,
    Member,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalAnswerInput {
    pub answer: ApprovalAnswer,
    pub by: AnsweredBy,
    /// The customer's message that answered, when there is one.
    #[serde(default)]
    pub message_id: Option<Uuid>,
    /// The answer's words: up to 1000 characters.
    #[serde(default)]
    pub note: String,
}

/// Records approval `id`'s answer, once. `by: member` is the person calling, never an agent;
/// `by: customer` is the customer's answer as a person or an agent read it. An expense
/// ([`budget::EXPENSE`]) is answered by a person who may manage the budget.
pub async fn approval_answer(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: ApprovalAnswerInput,
) -> Result<ApprovalRow, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    text("note", &input.note, 0, 1000)?;
    let approver = match input.by {
        AnsweredBy::Customer => Approver::Customer {
            message_id: input.message_id,
        },
        AnsweredBy::Member => match ctx.actor {
            Actor::Human { user_id } => Approver::Member { user_id: user_id.0 },
            _ => {
                return Err(AppError {
                    details: json!({"reason": "person_only"}),
                    ..AppError::forbidden("only a person approves as a member")
                });
            }
        },
    };
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut row = repos
        .sales()
        .approval(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such approval"))?;
    if row.subject_kind == budget::EXPENSE {
        ctx.require(Permission::BudgetManage)?;
        if !matches!(approver, Approver::Member { .. }) {
            return Err(refused(
                "person_only",
                "a person of the workspace approves an expense",
                json!({}),
            ));
        }
    } else {
        ctx.require(Permission::InboxWork)?;
    }
    if row.answer.is_some() {
        return Err(refused(
            "already_answered",
            "the approval was answered",
            json!({}),
        ));
    }
    row.answer = Some(input.answer);
    row.approver = Some(approver);
    row.note = input.note;
    row.answered_at = Some(ctx.now);
    repos.sales().save_approval(&row).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "sales.approval.answered",
            "approval",
            row.id,
            json!({"subject_kind": row.subject_kind, "subject_id": row.subject_id,
                   "answer": input.answer, "by": match input.by {
                       AnsweredBy::Customer => "customer", AnsweredBy::Member => "member" }}),
        )?)
        .await?;
    repos.commit().await?;
    Ok(row)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalsListInput {
    pub subject_kind: String,
    pub subject_id: String,
}

/// A subject's approvals, the oldest first.
pub async fn approvals_list(
    deps: &Deps,
    ctx: &Ctx,
    input: ApprovalsListInput,
) -> Result<Vec<ApprovalRow>, AppError> {
    ctx.require(asks_with(&input.subject_kind))?;
    key_ok("subject_kind", &input.subject_kind)?;
    text("subject_id", &input.subject_id, 1, 120)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos
        .sales()
        .approvals_for(&input.subject_kind, &input.subject_id)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_a_valid_list() {
        for t in templates() {
            check_stages(&t.stages).unwrap_or_else(|e| panic!("{}: {e:?}", t.key));
        }
    }

    #[test]
    fn an_inbox_stage_or_a_repeated_key_is_refused() {
        let won = vec![stage("won", "Won", false, false, false)];
        assert!(check_stages(&won).is_err());
        let twice = vec![
            stage("ship", "Shipping", false, false, false),
            stage("ship", "Kargo 2", false, false, false),
        ];
        assert!(check_stages(&twice).is_err());
        assert!(check_stages(&[]).is_err());
    }
}

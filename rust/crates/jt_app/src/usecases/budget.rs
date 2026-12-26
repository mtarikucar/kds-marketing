//! The workspace's budget items and their spend (spec §6.2 "Bütçe kalemi"): `budget.items.list`,
//! `budget.items.create`, `budget.items.update`, `budget.items.retire`, `budget.spend.record`
//! and `budget.spend.list`. The tenant's own money and caps, never the system's credit (K4).
//!
//! Creating, editing and retiring an item need `budget.manage`; everything else
//! `workspace.read`, so an agent (or a person) can report what it spent. Spend is append-only.
//! Recording over the cap is allowed: the spend is recorded, what remains goes negative, and a
//! `budget.over_cap` entry flags it (the hard cap applies to the spend connectors report, in M3).
//! An item's spend in its period is counted over the UTC window of `period_window` that holds the
//! time of the call.
//!
//! **Retired is final.** A retired item keeps its row and its spend history for the record, and
//! is still listed (with its `retired_at`), but takes no more links or spend and is not edited
//! (`CONFLICT` "budget item is retired"). Every change of an item, and every link to it or spend
//! from it, reads it through `BudgetRepo::lock_item` first, so a retirement and a link or a
//! spend take turns.
//!
//! Each change writes ledger entries about the item (`subject.kind = "budget_item"`) or the spend
//! (`"budget_spend"`) under the strategy version in force, if any.

use jt_capability::{
    BudgetItem, BudgetItemId, BudgetKind, BudgetSpend, BudgetSpendId, NewBudgetItem,
    NewBudgetSpend, Period, SpendSource, Unit, period_window, remaining, unit_fits, validate_cap,
    validate_name,
};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;

use super::capabilities::{append, capability_error, version_in_force};
use super::{Deps, invalid, keyset_cursor, nothing_to_change};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::sales::{ApprovalAnswer, ApprovalRow, Approver};
use crate::ports::{MAX_SPEND_PAGE, TenantRepos};

const NO_SUCH_BUDGET_ITEM: &str = "no such budget item";

/// How many spend entries a page holds when the caller names no limit.
pub const DEFAULT_SPEND_PAGE: u32 = 50;

/// What a budget item is created with. From JSON, an unknown field is refused.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetItemInput {
    pub name: String,
    pub kind: BudgetKind,
    /// `{"kind": "currency", "value": "TRY"}`, `{"kind": "count", "value": "spools"}` or
    /// `{"kind": "minutes"}`.
    pub unit: Unit,
    /// The most that may be spent per period, in `unit` (minor units of a currency); not
    /// negative.
    pub cap: i64,
    #[serde(default)]
    pub unit_cost_minor: Option<i64>,
    pub period: Period,
    /// Whether it is the workspace's general ad budget (design 2026-11-10 B37): only an
    /// `ad_budget` in a currency with a period that is not `total`, at most one per workspace,
    /// its cap within the ad budget of the owner's rules (Kurallar).
    #[serde(default)]
    pub general: bool,
}

/// What an edit of a budget item changes: each field given replaces the item's, each left out
/// (or `null`) stays. Its kind and unit never change. From JSON, an unknown field (`kind` and
/// `unit` among them) is refused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateBudgetItem {
    /// The new name, trimmed; 1 to 64 characters.
    #[serde(default)]
    pub name: Option<String>,
    /// The new cap per period, in the item's unit; not negative.
    #[serde(default)]
    pub cap: Option<i64>,
    /// Omitted keeps the price; null clears it to unknown.
    #[serde(default, deserialize_with = "nullable_price")]
    pub unit_cost_minor: Option<Option<i64>>,
    /// The new period.
    #[serde(default)]
    pub period: Option<Period>,
    /// Makes it the workspace's general ad budget, or stops it being one.
    #[serde(default)]
    pub general: Option<bool>,
}

/// A budget item with what was spent from it in its current period and what remains (negative
/// when over the cap).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BudgetItemOut {
    pub item: BudgetItem,
    pub spent_in_period: i64,
    pub remaining: i64,
    /// The expenses asked for from it that nobody has answered yet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<ApprovalRow>,
}

/// A spend just recorded, with what remains of its item's cap in the period (negative when over
/// the cap).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BudgetSpendOut {
    pub spend: BudgetSpend,
    pub remaining: i64,
}

/// Creates a budget item and returns it, nothing spent. Needs `budget.manage`.
///
/// The name is trimmed; a bad name, unit or a negative cap is `VALIDATION` naming `name`, `unit`
/// or `cap`. The unit must fit the kind (`unit_fits`: money in a currency, consumables and agent
/// quotas as a count, agent hours in minutes), else `VALIDATION` with
/// `details.reason = "unit_mismatch"`. The item carries the strategy version in force, if any.
/// Writes `budget.items.create` (payload `name`, `kind`, `unit`, `cap`, `period`).
pub async fn create_item(
    deps: &Deps,
    ctx: &Ctx,
    input: BudgetItemInput,
) -> Result<BudgetItemOut, AppError> {
    ctx.require(Permission::BudgetManage)?;
    let BudgetItemInput {
        name,
        kind,
        unit,
        cap,
        unit_cost_minor,
        period,
        general,
    } = input;
    validate_price(unit_cost_minor)?;
    let mut item = BudgetItem::new(
        BudgetItemId(deps.ids.uuid()),
        ctx.workspace_id,
        NewBudgetItem {
            name,
            kind,
            unit,
            cap,
            unit_cost_minor,
            period,
        },
        ctx.now,
    )
    .map_err(capability_error)?;
    if !unit_fits(item.kind, &item.unit) {
        return Err(AppError::validation(
            format!(
                "a {} budget item is not counted in {}",
                item.kind.key(),
                unit_kind(&item.unit)
            ),
            json!({ "reason": "unit_mismatch" }),
        ));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let in_force = version_in_force(repos.as_mut()).await?;
    item.strategy_version_id = in_force.map(|v| v.as_uuid());
    item.general = general;
    if general {
        check_general(repos.as_mut(), &item).await?;
    }
    repos.budget().insert_item(item.clone()).await?;
    append(
        repos.as_mut(),
        ctx,
        "budget.items.create",
        "budget_item",
        item.id,
        in_force,
        json!({
            "name": item.name,
            "kind": item.kind,
            "unit": item.unit,
            "cap": item.cap,
            "unit_cost_minor": item.unit_cost_minor,
            "period": item.period,
            "general": item.general,
        }),
    )
    .await?;
    repos.commit().await?;
    Ok(BudgetItemOut {
        spent_in_period: 0,
        remaining: item.cap,
        waiting: Vec::new(),
        item,
    })
}

/// Edits budget item `id`: each field `input` names replaces the item's. Needs `budget.manage`.
///
/// Checked before anything is read: an edit naming no field is `VALIDATION` (`details.fields`
/// lists the editable ones); a bad name or a negative cap is `VALIDATION` naming `name` or `cap`.
/// Then an item that is not this workspace's is `NOT_FOUND`, a retired one `CONFLICT` "budget
/// item is retired". A cap below what was already spent in the period is allowed: the spend
/// stays recorded and the item reads over its cap. A field given as it already is changes
/// nothing; when nothing changes, nothing is written and the item is answered as it stands.
///
/// Writes `budget.items.update` (payload: `name`, `cap` and `period` when they changed, and
/// `previous`, their values before).
pub async fn update_item(
    deps: &Deps,
    ctx: &Ctx,
    id: BudgetItemId,
    input: UpdateBudgetItem,
) -> Result<BudgetItemOut, AppError> {
    ctx.require(Permission::BudgetManage)?;
    let UpdateBudgetItem {
        name,
        cap,
        period,
        unit_cost_minor,
        general,
    } = input;
    if let Some(price) = unit_cost_minor {
        validate_price(price)?;
    }
    if name.is_none()
        && cap.is_none()
        && period.is_none()
        && unit_cost_minor.is_none()
        && general.is_none()
    {
        return Err(nothing_to_change(&[
            "name",
            "cap",
            "period",
            "unit_cost_minor",
            "general",
        ]));
    }
    let name = match name {
        Some(name) => {
            validate_name(&name).map_err(capability_error)?;
            Some(name.trim().to_owned())
        }
        None => None,
    };
    if let Some(cap) = cap {
        validate_cap(cap).map_err(capability_error)?;
    }

    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut item = locked_item(repos.as_mut(), id).await?;
    item_not_retired(&item)?;
    let (mut changed, mut previous) = (Map::new(), Map::new());
    if let Some(name) = name.filter(|n| *n != item.name) {
        previous.insert("name".into(), json!(item.name));
        changed.insert("name".into(), json!(name));
        item.name = name;
    }
    if let Some(cap) = cap.filter(|c| *c != item.cap) {
        previous.insert("cap".into(), json!(item.cap));
        changed.insert("cap".into(), json!(cap));
        item.cap = cap;
    }
    if let Some(period) = period.filter(|p| *p != item.period) {
        previous.insert("period".into(), json!(item.period));
        changed.insert("period".into(), json!(period));
        item.period = period;
    }
    if let Some(price) = unit_cost_minor.filter(|p| *p != item.unit_cost_minor) {
        previous.insert("unit_cost_minor".into(), json!(item.unit_cost_minor));
        changed.insert("unit_cost_minor".into(), json!(price));
        item.unit_cost_minor = price;
    }
    if let Some(general) = general.filter(|g| *g != item.general) {
        previous.insert("general".into(), json!(item.general));
        changed.insert("general".into(), json!(general));
        item.general = general;
    }
    if changed.is_empty() {
        return item_out(repos.as_mut(), item, ctx.now).await;
    }
    // The general ad budget keeps its rules through every edit of it.
    if item.general {
        check_general(repos.as_mut(), &item).await?;
    }
    repos.budget().update_item(item.clone()).await?;
    changed.insert("previous".into(), Value::Object(previous));
    let in_force = version_in_force(repos.as_mut()).await?;
    append(
        repos.as_mut(),
        ctx,
        "budget.items.update",
        "budget_item",
        id,
        in_force,
        Value::Object(changed),
    )
    .await?;
    let out = reread_item(repos.as_mut(), id, ctx.now).await?;
    repos.commit().await?;
    Ok(out)
}

/// Retires budget item `id` for good, at `ctx.now`, and returns it. Needs `budget.manage` and
/// `confirm` (else `VALIDATION` naming `confirm`).
///
/// An item that is not this workspace's is `NOT_FOUND`; one already retired `CONFLICT` "budget
/// item is already retired". In one transaction every capability's link to it is removed and it
/// becomes retired (`retired_at`): it takes no more links or spend and is not edited; its spend
/// history stays. Writes `budget.items.retire` (payload `links_removed`: how many links went).
pub async fn retire_item(
    deps: &Deps,
    ctx: &Ctx,
    id: BudgetItemId,
    confirm: bool,
) -> Result<BudgetItemOut, AppError> {
    ctx.require(Permission::BudgetManage)?;
    if !confirm {
        return Err(invalid(
            "confirm",
            "confirm must be true to retire a budget item",
        ));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut item = locked_item(repos.as_mut(), id).await?;
    if item.retired_at.is_some() {
        return Err(AppError::conflict("budget item is already retired"));
    }
    let links_removed = repos.budget().unlink_item(id).await?;
    item.retired_at = Some(ctx.now);
    repos.budget().update_item(item).await?;
    let in_force = version_in_force(repos.as_mut()).await?;
    append(
        repos.as_mut(),
        ctx,
        "budget.items.retire",
        "budget_item",
        id,
        in_force,
        json!({ "links_removed": links_removed }),
    )
    .await?;
    let out = reread_item(repos.as_mut(), id, ctx.now).await?;
    repos.commit().await?;
    Ok(out)
}

/// Every budget item, oldest first, with what was spent from it in its period at `ctx.now`.
/// Retired items are listed too, with their `retired_at`. Needs `workspace.read`.
pub async fn list_items(deps: &Deps, ctx: &Ctx) -> Result<Vec<BudgetItemOut>, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let items = repos.budget().list_items().await?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(item_out(repos.as_mut(), item, ctx.now).await?);
    }
    Ok(out)
}

/// Records that `amount` (in the item's unit) was spent from budget item `item`, at `ctx.now`,
/// and returns the spend with what remains. Needs `workspace.read`.
///
/// The source is the caller: an agent, a person, or a system component (recorded as the
/// connector named by its component). The reference is trimmed; blank is none. An amount that is
/// not positive is `VALIDATION` naming `amount`, a reference over 256 characters naming
/// `reference`; an item that is not this workspace's is `NOT_FOUND`, a retired one `CONFLICT`
/// "budget item is retired" (the item is locked first). Writes `budget.spend.record`
/// (payload `item_id`, `amount`, `source` and, when given, `reference`) and, when the spend takes
/// the item over its cap for the period, `budget.over_cap` about the item (payload `item_id`,
/// `remaining`).
///
/// An agent's expense from a production or tools budget is recorded only within what a person
/// approved for it ([`EXPENSE`]), else `CONFLICT` `needs_approval`.
pub async fn record_spend(
    deps: &Deps,
    ctx: &Ctx,
    item: BudgetItemId,
    amount: i64,
    reference: Option<String>,
) -> Result<BudgetSpendOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    if matches!(ctx.actor, Actor::Agent { .. }) {
        expense_approved(repos.as_mut(), item, amount).await?;
    }
    let out = spend_in(deps, ctx, repos.as_mut(), item, amount, reference).await?;
    repos.commit().await?;
    Ok(out)
}

/// The subject an expense is asked for under (`approvals.ask`): the budget item is the subject's
/// id, the amount in its unit the version, what it is for the question.
pub const EXPENSE: &str = "expense";

/// Whether an agent spends from `item` only what a person approved: money given for production or
/// tools. Advertising and messages have caps of their own that hold before anything is spent.
pub(crate) fn needs_approval(item: &BudgetItem) -> bool {
    matches!(item.kind, BudgetKind::Cash | BudgetKind::Tools)
        && matches!(item.unit, Unit::Currency(_))
}

/// The amount an expense's approval names.
pub(crate) fn expense_amount(version: &str) -> Option<i64> {
    version.trim().parse().ok().filter(|n| *n > 0)
}

/// The expenses asked for from `item` that nobody has answered.
pub(crate) async fn waiting_expenses(
    repos: &mut dyn TenantRepos,
    item: &BudgetItem,
) -> Result<Vec<ApprovalRow>, AppError> {
    if !needs_approval(item) {
        return Ok(Vec::new());
    }
    let mut rows = repos
        .sales()
        .approvals_for(EXPENSE, &item.id.to_string())
        .await?;
    rows.retain(|a| a.answer.is_none());
    Ok(rows)
}

/// `CONFLICT` `needs_approval` unless what people approved from the item, less what agents spent
/// from it since, covers `amount`.
async fn expense_approved(
    repos: &mut dyn TenantRepos,
    item: BudgetItemId,
    amount: i64,
) -> Result<(), AppError> {
    // The lock makes two spends take turns at what is left of an approval.
    let item = locked_item(repos, item).await?;
    item_not_retired(&item)?;
    if !needs_approval(&item) {
        return Ok(());
    }
    let approved: Vec<ApprovalRow> = repos
        .sales()
        .approvals_for(EXPENSE, &item.id.to_string())
        .await?
        .into_iter()
        .filter(|a| {
            a.answer == Some(ApprovalAnswer::Approved)
                && matches!(a.approver, Some(Approver::Member { .. }))
        })
        .collect();
    let given: i64 = approved
        .iter()
        .filter_map(|a| expense_amount(&a.version))
        .sum();
    let mut used = 0;
    if let Some(since) = approved.iter().filter_map(|a| a.answered_at).min() {
        let mut before = None;
        loop {
            let page = repos
                .budget()
                .list_spend(item.id, MAX_SPEND_PAGE, before)
                .await?;
            used += page
                .iter()
                .filter(|s| s.at >= since && s.source == SpendSource::Agent)
                .map(|s| s.amount)
                .sum::<i64>();
            match page.last() {
                Some(s) if s.at >= since && page.len() == MAX_SPEND_PAGE as usize => {
                    before = Some((s.at, s.id));
                }
                _ => break,
            }
        }
    }
    let left = (given - used).max(0);
    if amount <= left {
        return Ok(());
    }
    Err(AppError {
        details: json!({ "reason": "needs_approval", "approved_left": left }),
        ..AppError::conflict(
            "a person approves this expense first: ask with approvals.ask, subject_kind expense, \
             subject_id the budget item, version the amount in its unit, question what it is for",
        )
    })
}

/// [`record_spend`] inside the caller's bundle, which commits it (a call's spend is recorded in
/// the transaction that ends the call). The caller has checked the permission.
pub(crate) async fn spend_in(
    deps: &Deps,
    ctx: &Ctx,
    repos: &mut dyn TenantRepos,
    item: BudgetItemId,
    amount: i64,
    reference: Option<String>,
) -> Result<BudgetSpendOut, AppError> {
    spend_in_for(deps, ctx, repos, item, amount, reference, None, None).await
}

/// [`spend_in`] naming the module the spend belongs to (design 2026-11-10 S6) and, for
/// advertising, its ad campaign.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn spend_in_for(
    deps: &Deps,
    ctx: &Ctx,
    repos: &mut dyn TenantRepos,
    item: BudgetItemId,
    amount: i64,
    reference: Option<String>,
    module: Option<&str>,
    campaign_id: Option<uuid::Uuid>,
) -> Result<BudgetSpendOut, AppError> {
    let source = match &ctx.actor {
        Actor::Agent { .. } => SpendSource::Agent,
        Actor::Human { .. } => SpendSource::Human,
        Actor::System { component } => SpendSource::Connector(component.clone()),
    };
    let reference = reference
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty());
    let spend = BudgetSpend::new(
        BudgetSpendId(deps.ids.uuid()),
        ctx.workspace_id,
        item,
        NewBudgetSpend {
            module: module.map(str::to_owned),
            campaign_id,
            amount,
            source,
            reference,
        },
        ctx.now,
    )
    .map_err(capability_error)?;
    let budget_item = locked_item(repos, item).await?;
    item_not_retired(&budget_item)?;
    repos.budget().append_spend(spend.clone()).await?;
    let spent = spent_in_period(repos, &budget_item, ctx.now).await?;
    let remaining = remaining(budget_item.cap, spent);
    let in_force = version_in_force(repos).await?;
    let source_key = match &spend.source {
        SpendSource::Connector(_) => "connector",
        SpendSource::Agent => "agent",
        SpendSource::Human => "human",
    };
    let mut payload = json!({ "item_id": item, "amount": amount, "source": source_key });
    if let Some(reference) = &spend.reference {
        payload["reference"] = json!(reference);
    }
    append(
        repos,
        ctx,
        "budget.spend.record",
        "budget_spend",
        spend.id,
        in_force,
        payload,
    )
    .await?;
    if remaining < 0 {
        append(
            repos,
            ctx,
            "budget.over_cap",
            "budget_item",
            item,
            in_force,
            json!({ "item_id": item, "remaining": remaining }),
        )
        .await?;
    }
    Ok(BudgetSpendOut { spend, remaining })
}

/// One page of budget item `item`'s spend, newest first: at most `limit` entries (clamped to
/// `1..=MAX_SPEND_PAGE`) ordered before `before`, the `(at, id)` of the previous page's last
/// entry. Needs `workspace.read`; an item that is not this workspace's is `NOT_FOUND`.
pub async fn spend(
    deps: &Deps,
    ctx: &Ctx,
    item: BudgetItemId,
    limit: u32,
    before: Option<(OffsetDateTime, BudgetSpendId)>,
) -> Result<Vec<BudgetSpend>, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    if repos.budget().find_item(item).await?.is_none() {
        return Err(AppError::not_found(NO_SUCH_BUDGET_ITEM));
    }
    repos.budget().list_spend(item, limit, before).await
}

/// The `before` cursor of [`spend`] from the two halves a caller sends: `before_at`, an RFC 3339
/// time as a spend's `at` reads, and `before_id`, that spend's id. Both or neither, else
/// `VALIDATION` naming the missing one; a `before_at` that does not parse is `VALIDATION` naming
/// it. The panel and the MCP tool read their parameters through it alike.
pub fn spend_cursor(
    before_at: Option<&str>,
    before_id: Option<BudgetSpendId>,
) -> Result<Option<(OffsetDateTime, BudgetSpendId)>, AppError> {
    keyset_cursor(before_at, before_id)
}

/// Budget item `id`, locked until the bundle ends (see `BudgetRepo::lock_item`: every change of
/// an item, and every link to it or spend from it, reads it through it first), or `NOT_FOUND`
/// when it is not this workspace's.
pub(crate) async fn locked_item(
    repos: &mut dyn TenantRepos,
    id: BudgetItemId,
) -> Result<BudgetItem, AppError> {
    repos
        .budget()
        .lock_item(id)
        .await?
        .ok_or_else(|| AppError::not_found(NO_SUCH_BUDGET_ITEM))
}

/// `CONFLICT` "budget item is retired" for a retired item.
pub(crate) fn item_not_retired(item: &BudgetItem) -> Result<(), AppError> {
    if item.retired_at.is_some() {
        return Err(AppError::conflict("budget item is retired"));
    }
    Ok(())
}

/// `item` with what was spent from it in its period at `now`, and what remains.
async fn item_out(
    repos: &mut dyn TenantRepos,
    item: BudgetItem,
    now: OffsetDateTime,
) -> Result<BudgetItemOut, AppError> {
    let spent_in_period = spent_in_period(repos, &item, now).await?;
    Ok(BudgetItemOut {
        waiting: waiting_expenses(repos, &item).await?,
        remaining: remaining(item.cap, spent_in_period),
        spent_in_period,
        item,
    })
}

/// How many days a period counts as when two caps are compared (design 2026-11-10 B37: daily
/// × 7 = weekly, daily × 30 = monthly); `None` for `total`, which has no rate.
fn period_days(period: Period) -> Option<i128> {
    match period {
        Period::Daily => Some(1),
        Period::Weekly => Some(7),
        Period::Monthly => Some(30),
        Period::Total => None,
    }
}

/// The rules of the general ad budget for `item`, about to be stored as one (design 2026-11-10
/// B37): it is an `ad_budget` in a currency with a period that is not `total` (`VALIDATION`
/// naming `general`); the workspace has no other live one (`CONFLICT`, `general_exists`); and
/// its cap is within the ad budget of the owner's rules (Kurallar's `ad_cap`, design 2026-11-19
/// §4.6.2, D2) in its currency, both brought to the item's period (`VALIDATION` naming `cap`,
/// `above_rules_cap` with the most allowed), whoever writes it: an agent's key with
/// `budget.manage` may lower the item, or raise it back up to the ceiling, never above; only the
/// owner raises the ceiling, in Kurallar. `ad_cap` is read after the item's lock (an update locks
/// it first), without a lock of its own: Bütçe writes no frame (§4.10.13).
///
/// An ad budget in the rules in another currency than the item's is `VALIDATION` naming `unit`
/// (`rules_cap_currency`, with the rules' `currency`): the general ad budget is counted in the
/// owner's currency, so no general item sits outside the ceiling (an item made general in
/// another currency would have had none, and the owner's next Kurallar save would have taken
/// its currency). No ad budget in the rules (`Reklam yok`): nothing to compare with, and nothing
/// can be spent on ads (the frame has no paid lane). A workspace whose knowledge base is not
/// seeded yet is held to the approved strategy's paid lane, as before.
async fn check_general(repos: &mut dyn TenantRepos, item: &BudgetItem) -> Result<(), AppError> {
    let (Unit::Currency(currency), Some(days), true) =
        (&item.unit, period_days(item.period), item.can_be_general())
    else {
        return Err(AppError::validation(
            "the general ad budget is an ad budget in a currency, with a period other than total",
            json!({ "field": "general", "reason": "not_a_periodic_ad_budget" }),
        ));
    };
    if repos
        .budget()
        .list_items()
        .await?
        .iter()
        .any(|i| i.id != item.id && i.general && i.retired_at.is_none())
    {
        return Err(AppError {
            code: crate::error::ErrorCode::Conflict,
            message: "the workspace already has a general ad budget".into(),
            details: json!({ "field": "general", "reason": "general_exists" }),
        });
    }
    let ceiling = match repos.knowledge().settings().await? {
        Some(k) => match k.ad_cap {
            Some(c) if c.currency != *currency => {
                return Err(AppError::validation(
                    format!(
                        "the general ad budget is counted in the currency of the owner's ad \
                         budget (Kurallar): {}",
                        c.currency
                    ),
                    json!({ "field": "unit", "reason": "rules_cap_currency",
                        "currency": c.currency }),
                ));
            }
            Some(c) => Some((c.amount_minor, c.period)),
            None => None,
        },
        None => repos.strategy().current_approved().await?.and_then(|v| {
            v.sections
                .budget_frame
                .lanes
                .iter()
                .find(|l| l.lane == jt_strategy::LaneKind::Paid && l.currency == *currency)
                .map(|l| (l.cap_minor, l.period))
        }),
    };
    let Some((amount, period)) = ceiling else {
        return Ok(());
    };
    let lane_days: i128 = match period {
        jt_strategy::Period::Weekly => 7,
        jt_strategy::Period::Monthly => 30,
    };
    let allowed = i128::from(amount) * days / lane_days;
    if i128::from(item.cap) > allowed {
        return Err(AppError::validation(
            "the general ad budget may not exceed the ad budget of the owner's rules (Kurallar); \
             only the owner raises it there",
            json!({ "field": "cap", "reason": "above_rules_cap", "cap": allowed as i64 }),
        ));
    }
    Ok(())
}

/// Budget item `id` as it now stands in this bundle, as [`item_out`] answers it at `now`.
async fn reread_item(
    repos: &mut dyn TenantRepos,
    id: BudgetItemId,
    now: OffsetDateTime,
) -> Result<BudgetItemOut, AppError> {
    let item = repos.budget().find_item(id).await?.ok_or_else(|| {
        AppError::internal("a budget item written in this transaction is missing")
    })?;
    item_out(repos, item, now).await
}

/// What `unit` counts, in words, for a message.
fn unit_kind(unit: &Unit) -> &'static str {
    match unit {
        Unit::Currency(_) => "a currency",
        Unit::Count(_) => "a count",
        Unit::Minutes => "minutes",
    }
}

/// Budget item `id` and what it has left in the period holding `now`, when it is the
/// workspace's and not retired.
pub(crate) async fn left_in_period(
    repos: &mut dyn TenantRepos,
    id: BudgetItemId,
    now: OffsetDateTime,
) -> Result<Option<(BudgetItem, i64)>, AppError> {
    let Some(item) = repos.budget().find_item(id).await? else {
        return Ok(None);
    };
    if item.retired_at.is_some() {
        return Ok(None);
    }
    let spent = spent_in_period(repos, &item, now).await?;
    let left = remaining(item.cap, spent);
    Ok(Some((item, left)))
}

/// What was spent from `item` in the window of its period that holds `now`.
async fn spent_in_period(
    repos: &mut dyn TenantRepos,
    item: &BudgetItem,
    now: OffsetDateTime,
) -> Result<i64, AppError> {
    let (from, to) = period_window(item.period, now);
    repos.budget().spent_between(item.id, from, to).await
}

/// Preserve explicit null on a partial price update.
pub fn nullable_price<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}
fn validate_price(price: Option<i64>) -> Result<(), AppError> {
    if price.is_some_and(|p| p < 0) {
        return Err(invalid(
            "unit_cost_minor",
            "unit price must not be negative",
        ));
    }
    Ok(())
}

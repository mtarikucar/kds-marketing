//! `jeeta_budget_items_list`, `jeeta_budget_items_create`, `jeeta_budget_items_update`,
//! `jeeta_budget_items_retire`, `jeeta_budget_spend_record` and `jeeta_budget_spend_list`: the
//! workspace's own money and caps, never the system's credit.
//!
//! Creating, editing and retiring an item need `budget.manage`; reading and recording spend need
//! `workspace.read`, so an agent can report what it spent. A spend's source is the caller, never
//! an argument.

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::budget::{self, BudgetItemInput, DEFAULT_SPEND_PAGE, UpdateBudgetItem};
use jt_capability::{BudgetItemId, BudgetKind, BudgetSpendId, Period, Unit};
use jt_tenancy::Permission;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{NoArgs, ToolDef, args, listed, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "budget.items.list",
            description: "List the workspace's budget items, its own money and caps (cash, \
                          ad_budget, sms_budget, agent_quota, agent_hours, consumable, tools), \
                          oldest first, each with what was spent from it in its current period \
                          and what remains (negative when over the cap), and the expenses \
                          waiting for a person's yes. Returns {items: [...]}. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: items_list,
        },
        ToolDef {
            use_case: "budget.items.create",
            description: "Create a budget item: a name, a kind, a unit that fits the kind \
                          ({kind: currency, value: TRY} for cash (production), tools, ad and SMS budgets; {kind: \
                          count, value: a label such as spools} for consumables and agent \
                          quotas; {kind: minutes} for agent hours), a cap per period in that \
                          unit (minor units of a currency, so 100000 is 1000.00 TRY) and a \
                          period (daily, weekly, monthly or total). The general ad budget may \
                          not exceed the ad budget of the owner's rules (Kurallar, \
                          jeeta_strategy_knowledge_get rules.ad_cap): above it is refused \
                          (above_rules_cap). You may lower it; only the owner raises the \
                          ceiling, in Kurallar. Returns the item. [risk: WRITE]",
            permissions: &[Permission::BudgetManage],
            schema: schema_for::<ItemCreateArgs>,
            run: items_create,
        },
        ToolDef {
            use_case: "budget.items.update",
            description: "Edit a budget item's name, cap (in its unit, minor units of a \
                          currency) or period; a field left out stays, and at least one must be \
                          given. Its kind and unit never change. A cap below what was already \
                          spent in the period is allowed: the spend stays recorded and the item \
                          reads over its cap. A retired item is not edited. The general ad \
                          budget may not exceed the ad budget of the owner's rules (Kurallar, \
                          jeeta_strategy_knowledge_get rules.ad_cap): above it is refused \
                          (above_rules_cap). You may lower it; only the owner raises the \
                          ceiling, in Kurallar. Returns the item with what was spent and what \
                          remains in its period. [risk: WRITE]",
            permissions: &[Permission::BudgetManage],
            schema: schema_for::<ItemUpdateArgs>,
            run: items_update,
        },
        ToolDef {
            use_case: "budget.items.retire",
            description: "Retire a budget item for good, only with confirm: true: every \
                          capability is unlinked from it and it takes no more links or spend; \
                          its spend history stays, and it is still listed with its retired_at. \
                          Returns the item. [risk: DESTRUCTIVE]",
            permissions: &[Permission::BudgetManage],
            schema: schema_for::<ItemRetireArgs>,
            run: items_retire,
        },
        ToolDef {
            use_case: "budget.spend.record",
            description: "Record what you spent from a budget item, in its unit (minor units of \
                          a currency), with an optional reference (an invoice number, a \
                          campaign id). The spend is recorded as yours. Spending over the cap is \
                          recorded and flagged, not refused. From a cash or tools item only \
                          what a person approved is recorded (needs_approval, with \
                          approved_left): ask first with jeeta_approvals_ask, subject_kind \
                          expense. Returns the spend and what remains \
                          in the period. [risk: SPEND]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<SpendRecordArgs>,
            run: spend_record,
        },
        ToolDef {
            use_case: "budget.spend.list",
            description: "Read one page of a budget item's spend, newest first, each entry with \
                          its amount, source and reference. Page back with before_at and \
                          before_id set to the at and id of the previous page's last entry. \
                          Returns {spend: [...]}. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<SpendListArgs>,
            run: spend_list,
        },
        ToolDef {
            use_case: "budget.breakdown",
            description: "Read what each budget item spent in a period, by module (ads, inbox, \
                          outreach, calls, social) and, for ads, by ad campaign; and what a \
                          person stopped the spending of. Give from and until as RFC 3339 times \
                          (from included, until not; at most 366 days), or neither for this \
                          month so far. Spend nobody's module made (recorded by hand) is \
                          unattributed_minor. held_minor, on the general ad budget only, is what \
                          open ad campaigns still hold of it now (their unspent budgets) and no \
                          other campaign can take; it is left out when nothing is held. \
                          stop.modules lists the stopped modules: a spend \
                          for one is refused with spend_stopped until a person lets it go on in \
                          the budget page; no tool stops or releases spending. Returns {items: \
                          [...], stop: {...}}. [risk: READ]",
            permissions: &[
                Permission::BudgetManage,
                Permission::AdsWork,
                Permission::SocialWork,
                Permission::ContentWork,
                Permission::InboxWork,
                Permission::CallsWork,
            ],
            schema: schema_for::<BreakdownArgs>,
            run: breakdown,
        },
    ]
}

/// The period to read spend in.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BreakdownArgs {
    /// The period's start (RFC 3339), included; the first of this month when left out.
    #[serde(default)]
    from: Option<String>,
    /// The period's end (RFC 3339), not included; now when left out.
    #[serde(default)]
    until: Option<String>,
}

fn breakdown<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let BreakdownArgs { from, until } = args(raw)?;
        to_json(
            &jt_app::usecases::spending::breakdown(
                deps,
                ctx,
                jt_app::usecases::spending::BreakdownQuery { from, until },
            )
            .await?,
        )
    })
}

/// A new budget item.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ItemCreateArgs {
    /// 1 to 64 characters.
    name: String,
    /// What the item holds.
    #[schemars(schema_with = "budget_kind_schema")]
    kind: BudgetKind,
    /// What its cap and spend are counted in; it must fit the kind.
    #[schemars(schema_with = "unit_schema")]
    unit: Unit,
    /// The most that may be spent per period, in the unit; not negative.
    #[schemars(range(min = 0))]
    cap: i64,
    #[serde(default)]
    #[schemars(range(min = 0))]
    unit_cost_minor: Option<i64>,
    /// The period the cap applies to.
    #[schemars(schema_with = "period_schema")]
    period: Period,
    /// Whether it is the workspace's general ad budget: every paid spend counts against it and
    /// ad campaigns draw from it. Only an ad_budget in a currency with a period other than
    /// total; at most one per workspace; its cap within the ad budget of the owner's rules
    /// (Kurallar, knowledge_get rules.ad_cap): above it is refused (above_rules_cap); only the
    /// owner raises that ceiling.
    #[serde(default)]
    general: bool,
}

/// A budget item and what to change of it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ItemUpdateArgs {
    /// The budget item id, from jeeta_budget_items_list.
    budget_item_id: Uuid,
    /// The new name, 1 to 64 characters.
    #[serde(default)]
    name: Option<String>,
    /// The new cap per period, in the item's unit; not negative.
    #[serde(default)]
    #[schemars(range(min = 0))]
    cap: Option<i64>,
    #[serde(default, deserialize_with = "budget::nullable_price")]
    #[schemars(with = "Option<i64>", range(min = 0))]
    unit_cost_minor: Option<Option<i64>>,
    /// The new period.
    #[serde(default)]
    #[schemars(schema_with = "optional_period_schema")]
    period: Option<Period>,
    /// true makes it the workspace's general ad budget, false stops it being one.
    #[serde(default)]
    general: Option<bool>,
}

/// The budget item to retire.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ItemRetireArgs {
    /// The budget item id, from jeeta_budget_items_list.
    budget_item_id: Uuid,
    /// Must be true: retiring is final.
    #[serde(default)]
    confirm: bool,
}

/// A spend from an item.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SpendRecordArgs {
    /// The budget item id, from jeeta_budget_items_list.
    budget_item_id: Uuid,
    /// How much, in the item's unit; positive.
    #[schemars(range(min = 1))]
    amount: i64,
    /// An invoice number, a campaign id; at most 256 characters.
    #[serde(default)]
    reference: Option<String>,
}

/// Which item's spend, and which page of it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SpendListArgs {
    /// The budget item id, from jeeta_budget_items_list.
    budget_item_id: Uuid,
    /// At most this many entries: 1 to 500, default 50.
    #[schemars(range(min = 1, max = 500))]
    limit: Option<u32>,
    /// The at of the previous page's last entry; given together with before_id.
    #[serde(default)]
    #[schemars(schema_with = "super::optional_date_time_schema")]
    before_at: Option<String>,
    /// The id of the previous page's last entry; given together with before_at.
    before_id: Option<Uuid>,
}

/// The JSON Schema of a budget kind, naming every kind there is.
fn budget_kind_schema(_: &mut SchemaGenerator) -> Schema {
    let keys: Vec<&str> = BudgetKind::all().iter().map(BudgetKind::key).collect();
    json_schema!({ "type": "string", "enum": keys })
}

/// The JSON Schema of a period, naming every period there is.
fn period_schema(_: &mut SchemaGenerator) -> Schema {
    let keys: Vec<&str> = Period::all().iter().map(Period::key).collect();
    json_schema!({ "type": "string", "enum": keys })
}

/// [`period_schema`], or null.
fn optional_period_schema(_: &mut SchemaGenerator) -> Schema {
    let mut keys: Vec<Value> = Period::all().iter().map(|p| Value::from(p.key())).collect();
    keys.push(Value::Null);
    json_schema!({ "type": ["string", "null"], "enum": keys })
}

/// The JSON Schema of a unit: a currency, a count with its label, or minutes.
fn unit_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "oneOf": [
            {
                "type": "object",
                "properties": {
                    "kind": { "const": "currency" },
                    "value": {
                        "type": "string",
                        "pattern": "^[A-Z]{3}$",
                        "description": "An ISO 4217 code such as TRY.",
                    },
                },
                "required": ["kind", "value"],
                "additionalProperties": false,
            },
            {
                "type": "object",
                "properties": {
                    "kind": { "const": "count" },
                    "value": { "type": "string", "description": "What is counted, e.g. spools." },
                },
                "required": ["kind", "value"],
                "additionalProperties": false,
            },
            {
                "type": "object",
                "properties": { "kind": { "const": "minutes" } },
                "required": ["kind"],
                "additionalProperties": false,
            },
        ],
    })
}

fn items_list<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        listed("items", &budget::list_items(deps, ctx).await?)
    })
}

fn items_create<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let ItemCreateArgs {
            name,
            kind,
            unit,
            cap,
            unit_cost_minor,
            period,
            general,
        } = args(raw)?;
        let input = BudgetItemInput {
            name,
            kind,
            unit,
            cap,
            unit_cost_minor,
            period,
            general,
        };
        to_json(&budget::create_item(deps, ctx, input).await?)
    })
}

fn items_update<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let ItemUpdateArgs {
            budget_item_id,
            name,
            cap,
            unit_cost_minor,
            period,
            general,
        } = args(raw)?;
        let input = UpdateBudgetItem {
            name,
            cap,
            period,
            unit_cost_minor,
            general,
        };
        to_json(&budget::update_item(deps, ctx, BudgetItemId(budget_item_id), input).await?)
    })
}

fn items_retire<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let ItemRetireArgs {
            budget_item_id,
            confirm,
        } = args(raw)?;
        to_json(&budget::retire_item(deps, ctx, BudgetItemId(budget_item_id), confirm).await?)
    })
}

fn spend_record<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let SpendRecordArgs {
            budget_item_id,
            amount,
            reference,
        } = args(raw)?;
        let item = BudgetItemId(budget_item_id);
        to_json(&budget::record_spend(deps, ctx, item, amount, reference).await?)
    })
}

fn spend_list<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let SpendListArgs {
            budget_item_id,
            limit,
            before_at,
            before_id,
        } = args(raw)?;
        let before = budget::spend_cursor(before_at.as_deref(), before_id.map(BudgetSpendId))?;
        let limit = limit.unwrap_or(DEFAULT_SPEND_PAGE);
        let spend = budget::spend(deps, ctx, BudgetItemId(budget_item_id), limit, before).await?;
        listed("spend", &spend)
    })
}

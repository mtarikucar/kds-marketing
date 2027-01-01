//! One module's records alone: read out, kept as they stand, and put back (issue #773, migration
//! `0108_module_snapshots`).
//!
//! [`TABLES`] says of every table which module it belongs to and what may happen to its rows
//! ([`How`]). Three rules hold for all of them:
//! - Nothing that reached somebody, cost something or was decided about a person goes back to an
//!   earlier state: such a table can be read out, and no more.
//! - Putting back deletes nothing and queues nothing. What was added since stays as it is, and a
//!   row that went on or was decided on since (a work an agent holds, an idea somebody turned
//!   down) is left and said, so that no finished or refused work starts again.
//! - What a snapshot holds is never more than what can be put back, so no message and no person is
//!   copied into one. Keys and the like leave in no way (`secret`).
//!
//! [`snapshot_check`] and [`put_back`] are the same code; the check lets go of the transaction at the end.
//!
//! The modules a business wrote itself or took from the store keep their records in a file of
//! their own ([`crate::ports::own_code`]): they are read out here too, and only Jeeta's own modules
//! are put back.

use std::collections::BTreeSet;

use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::modules::{
    ADS, CALLS, CONTENT, DESIGN, IDEAS, INBOX, MATERIALS, OUTREACH, PROSPECTS, RESULTS, SALES,
    SOCIAL, STRATEGY,
};
use super::{Deps, ads, hash_token, invalid, knowledge, ledger_entry, setup};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::own_code::{OWN, PageFrom, Records, Table as Counted};
use crate::ports::snapshots::{Rows, Snapshot, TakenFor, Written};
use crate::ports::{TenantRepos, showcase::Taking};

/// How long a snapshot is kept. The nightly one is taken again when the last one is over, so a
/// module always has one.
pub const KEPT_FOR: Duration = Duration::days(30);
/// How many snapshots one module has at most, so that nobody fills the disk by asking.
const MOST_SNAPSHOTS: usize = 100;
/// How many rows a snapshot holds at most.
const MOST_PACKED: u64 = 50_000;
/// How many put-backs of one module can still be taken back.
const MOST_UNDOS: u32 = 20;
/// How many rows a page has, unless asked otherwise, and at most.
const ROWS: u64 = 100;
const MOST_ROWS: u64 = 1_000;
/// How many of the rows that were left are named.
const MOST_NAMED: usize = 50;

/// What may happen to a table's rows.
#[derive(Clone, Copy)]
pub enum How {
    /// A missing row is added and a changed one goes back to what it was, but for what `stays`
    /// names: these, in the row or in its `data`, are left as they stand now.
    Back {
        stays: &'static [&'static str],
        /// A person in it, who may ask to be forgotten: it stays too, and no snapshot holds it.
        never: &'static [&'static str],
        /// Why a row that stands now (the first) is not put back to the one of the snapshot, which
        /// it may change first: what was added to it since stays.
        unless: Option<Unless>,
        /// Whether one that is missing is added. Not where a missing one was erased.
        adds: bool,
    },
    /// Its rows are never changed: a missing one is added.
    Add,
    /// It can be read out, and no more.
    Out,
    /// It leaves in no way: a queue, a lock, what Jeeta keeps for itself.
    Stays,
}

/// A table and whose it is.
pub struct Table {
    pub name: &'static str,
    /// `None`: no module's own.
    pub module: Option<&'static str>,
    pub how: How,
    /// The fields a snapshot holds and putting back changes, `data.x` for one in its `data`; all of
    /// them when empty.
    pub only: &'static [&'static str],
}

const fn of(module: &'static str, name: &'static str, how: How) -> Table {
    Table {
        name,
        module: Some(module),
        how,
        only: &[],
    }
}
const fn part(
    module: &'static str,
    name: &'static str,
    only: &'static [&'static str],
    how: How,
) -> Table {
    Table {
        name,
        module: Some(module),
        how,
        only,
    }
}
const fn shared(name: &'static str) -> Table {
    Table {
        name,
        module: None,
        how: How::Stays,
        only: &[],
    }
}
const BACK: How = back(&[]);
const fn back(stays: &'static [&'static str]) -> How {
    How::Back {
        stays,
        never: &[],
        unless: None,
        adds: true,
    }
}
type Unless = fn(&Value, &mut Value) -> Option<Left>;
const fn back_unless(stays: &'static [&'static str], unless: Unless) -> How {
    How::Back {
        stays,
        never: &[],
        unless: Some(unless),
        adds: true,
    }
}
/// A missing one was erased, or is not there for a reason: it stays away.
const fn back_if_there(stays: &'static [&'static str], unless: Option<Unless>) -> How {
    How::Back {
        stays,
        never: &[],
        unless,
        adds: false,
    }
}

/// Every table with a workspace's rows, those another points at first: `tests/records_rule.rs`
/// fails for one that is missing. The shared ones are the members, the connections, the money and
/// what runs under every module.
#[rustfmt::skip]
pub const TABLES: &[Table] = &[
    // The knowledge base. Files hang on a card by their id, and may be gone since.
    of(STRATEGY, KNOWLEDGE_CARDS, back(&["attachments"])),
    of(STRATEGY, "knowledge_revisions", How::Out),
    of(STRATEGY, "knowledge_notes", How::Out),
    of(STRATEGY, "knowledge_card_checks", How::Out),
    of(STRATEGY, "knowledge_proposals", How::Out),
    // The gates and the caps are in it: what is allowed is never given back by an old state.
    of(STRATEGY, "knowledge_settings", How::Out),
    of(STRATEGY, "strategy_versions", How::Out),
    of(STRATEGY, "strategy_hypotheses", How::Out),
    of(STRATEGY, "consultation_entries", How::Out),
    // Ideas.
    of(IDEAS, BOARD, BACK),
    of(IDEAS, "ideas", back_unless(&[], idea_went_on)),
    of(IDEAS, "studio_trends", How::Out),
    // Materials: who agreed to be shown, and what was erased, is never undone.
    of(MATERIALS, "studio_material_policy", BACK),
    of(MATERIALS, OLAYS, How::Back { stays: &[], never: &["client"], unless: Some(day_decided), adds: true }),
    of(MATERIALS, MATERIAL_ROWS, How::Out),
    of(MATERIALS, "studio_material_intelligence", How::Out),
    of(MATERIALS, "studio_material_productions", How::Out),
    of(MATERIALS, "studio_shoot_requests", How::Out),
    of(MATERIALS, "studio_files", How::Out),
    // The studio.
    of(CONTENT, "studio_brand", BACK),
    of(CONTENT, "studio_model_settings", BACK),
    of(CONTENT, PROJECTS, back_unless(&[], work_went_on)),
    of(CONTENT, "studio_models", How::Out),
    of(CONTENT, "studio_edits", How::Out),
    of(CONTENT, "studio_edit_log", How::Out),
    of(CONTENT, "studio_runs", How::Out),
    of(CONTENT, "studio_package_requests", How::Out),
    // The calendar: what is planned or out is not moved, and a paused account stays paused.
    of(SOCIAL, "studio_calendar_entries", back_unless(&[], switched)),
    of(SOCIAL, "studio_posting_policy", back(&["paused_capability_ids", "provider_scheduling"])),
    of(SOCIAL, "studio_slots", How::Out),
    of(SOCIAL, "studio_posts", How::Out),
    of(SOCIAL, "studio_pieces", How::Out),
    of(SOCIAL, "studio_piece_materials", How::Out),
    of(SOCIAL, "studio_material_releases", How::Out),
    of(SOCIAL, "studio_publish_attempts", How::Out),
    of(SOCIAL, "studio_publications", How::Out),
    of(SOCIAL, "social_account_days", How::Out),
    // Ads: the tax and the bills people wrote down. The rest is money.
    of(ADS, "ads_books", back_unless(&["lists", "signals"], ads::book::put_back)),
    of(ADS, "ads_campaigns", How::Out),
    of(ADS, "studio_arms", How::Out),
    of(ADS, "studio_adset_bindings", How::Out),
    of(ADS, "studio_budget_moves", How::Out),
    of(ADS, "studio_spend_reservations", How::Out),
    // Past results.
    of(RESULTS, "results_settings", BACK),
    of(RESULTS, "results_reviews", BACK),
    of(RESULTS, "studio_measurements", How::Out),
    of(RESULTS, "studio_learning_applications", How::Out),
    of(RESULTS, "site_days", How::Out),
    of(RESULTS, "results_notices", How::Stays),
    of(RESULTS, "results_work_seen", How::Stays),
    // The inbox: conversations happened.
    of(INBOX, "lost_reasons", BACK),
    of(INBOX, "distribution_rules", How::Out),
    of(INBOX, "rep_profiles", How::Out),
    of(INBOX, "people", How::Out),
    of(INBOX, "identities", How::Out),
    of(INBOX, "consents", How::Out),
    of(INBOX, "suppressions", How::Out),
    of(INBOX, "ad_shares", How::Out),
    of(INBOX, "merges", How::Out),
    of(INBOX, "journeys", How::Out),
    of(INBOX, "journey_events", How::Out),
    of(INBOX, "journey_assignments", How::Out),
    of(INBOX, "journey_attribution", How::Out),
    of(INBOX, "journey_touches", How::Out),
    of(INBOX, "conversations", How::Out),
    of(INBOX, "messages", How::Out),
    of(INBOX, "message_media", How::Out),
    of(INBOX, "mail_files", How::Out),
    of(INBOX, "public_subjects", How::Out),
    of(INBOX, "public_items", How::Out),
    of(INBOX, "community_records", How::Out),
    of(INBOX, "notes", How::Out),
    of(INBOX, "tasks", How::Out),
    of(INBOX, "appointments", How::Out),
    of(INBOX, "quotes", How::Out),
    of(INBOX, "auto_reply_orders", How::Out),
    of(INBOX, "auto_reply_runs", How::Out),
    of(INBOX, "auto_reply_owner_items", How::Stays),
    of(INBOX, "auto_reply_queue", How::Stays),
    of(INBOX, "public_cursors", How::Stays),
    of(INBOX, "mail_cursors", How::Stays),
    // Calls.
    of(CALLS, "call_workers", back_if_there(&["kind", "state", "since", "days", "tested"], None)),
    of(CALLS, "call_queue_items", How::Out),
    of(CALLS, "call_sessions", How::Out),
    of(CALLS, "call_turns", How::Out),
    of(CALLS, "call_inbound", How::Out),
    of(CALLS, "call_recordings", How::Out),
    of(CALLS, "call_duty", How::Stays),
    of(CALLS, "call_commands", How::Stays),
    of(CALLS, "call_bridge_events", How::Stays),
    // Campaigns to businesses.
    of(OUTREACH, "outreach_templates", BACK),
    of(OUTREACH, "outreach_campaigns", How::Out),
    of(OUTREACH, "outreach_enrollments", How::Out),
    of(OUTREACH, "outreach_sends", How::Out),
    // The prospect pool.
    // What was written about a business. Who it is, how it is reached and what was decided on it
    // stay as they are, and one that was erased does not come back.
    part(PROSPECTS, "prospects", WRITTEN_OF_A_BUSINESS, back_if_there(&[], Some(business_decided))),
    of(PROSPECTS, "prospect_keys", How::Out),
    of(PROSPECTS, "prospect_scores", How::Out),
    of(PROSPECTS, "research_tasks", How::Out),
    of(PROSPECTS, "prospect_blocklist", How::Stays),
    // Designs: what the last version says of the part goes with the last version, and a file that
    // was replaced has lost its bytes.
    of(DESIGN, "designs", back(&["latest_version", "status", "open_items", "image_file_id"])),
    of(DESIGN, "design_versions", How::Add),
    of(DESIGN, "design_files", How::Out),
    of(DESIGN, "design_work_orders", How::Out),
    // Sales and orders.
    of(SALES, "sales_settings", back_unless(&["ask_customers"], stages_moved)),
    of(SALES, "sales_orders", How::Out),
    // No module's own.
    shared("activation_codes"),
    shared("agent_connections"),
    shared("agent_wakes"),
    shared("api_keys"),
    shared("approvals"),
    shared("budget_items"),
    shared("budget_spend_entries"),
    shared("capabilities"),
    shared("capability_budget_links"),
    shared("capability_group_members"),
    shared("capability_groups"),
    shared("device_commands"),
    shared("device_files"),
    shared("erased_identities"),
    shared("erasure_log"),
    shared("event_consumption"),
    shared("flow_receipts"),
    shared("flow_records"),
    shared("inbound_events"),
    shared("ledger_entries"),
    shared("mcp_oauth_codes"),
    shared("mcp_oauth_grants"),
    shared("mcp_oauth_tokens"),
    shared("memberships"),
    // Read out with the module each row is of (`read`).
    shared(OWN_FIELDS),
    shared(OWN_VALUES),
    shared("module_offer_versions"),
    shared("module_offers"),
    shared("module_orders"),
    shared("module_snapshots"),
    shared("module_payout_accounts"),
    shared("module_quotes"),
    shared("module_takings"),
    shared("oauth_pending"),
    shared("outbound_jobs"),
    shared("outbox"),
    shared("owner_notices"),
    shared("payment_notifications"),
    shared("probe_runs"),
    shared("request_keys"),
    shared("roles"),
    shared("service_calls"),
    shared("studio_control"),
    shared("studio_request_keys"),
    shared("studio_upload_links"),
    shared("workspace_billing"),
    shared("workspace_entitlements"),
    shared("workspace_modules"),
    shared("workspace_policies"),
    shared("workspace_setups"),
    shared("workspaces"),
];

/// What a module keeps in a table that is not its own, and may be read out and put back with it.
pub const PARTS: &[Table] = &[part(
    CALLS,
    POLICIES,
    &["calls"],
    back_if_there(&[], Some(call_settings)),
)];
const POLICIES: &str = "workspace_policies";
/// The city is not one: the pool finds a business by its name and city.
const WRITTEN_OF_A_BUSINESS: &[&str] = &[
    "id",
    "status",
    "sector",
    "district",
    "language",
    "segment_key",
    "icp_key",
    "labels",
    "data.size",
    "data.signals",
    "data.notes",
];

/// Put back by the knowledge base itself: a card's change moves the frame made from it.
const KNOWLEDGE_CARDS: &str = "knowledge_cards";
/// What the business added to the modules' records (`usecases::own_fields`).
const OWN_FIELDS: &str = "module_fields";
const OWN_VALUES: &str = "module_field_values";
const BOARD: &str = "board_records";
const MATERIAL_ROWS: &str = "studio_materials";
const OLAYS: &str = "studio_olays";
const PROJECTS: &str = "studio_production_projects";

/// The names a row calls another record by, and where that record is: most of these have no
/// foreign key, so the database does not say that one is gone.
const LINKS: &[(&str, &str)] = &[
    ("area_id", PROJECTS),
    ("campaign_id", BOARD),
    ("series_id", BOARD),
    ("olay_id", OLAYS),
    ("material_id", MATERIAL_ROWS),
    ("material_ids", MATERIAL_ROWS),
    ("pending_files", MATERIAL_ROWS),
];

/// The tables of `module` whose rows a snapshot holds, those others point at first.
fn packed(module: &str) -> impl Iterator<Item = &'static Table> {
    let back = |t: &&Table| matches!(t.how, How::Back { .. } | How::Add);
    of_module(module).filter(back)
}
fn of_module(module: &str) -> impl Iterator<Item = &'static Table> {
    TABLES
        .iter()
        .chain(PARTS)
        .filter(move |t| t.module == Some(module))
}

/// A production was opened from the idea, or it was chosen to be made, and was not then; or the
/// other way round.
fn idea_went_on(now: &Value, then: &mut Value) -> Option<Left> {
    let is = |idea: &Value, status: &str| idea["status"] == status;
    if is(now, "in_production") != is(then, "in_production") {
        return Some(Left::WentOn);
    }
    (is(now, "accepted") != is(then, "accepted")).then_some(Left::Decided)
}
/// Posts are asked for a day only once it is confirmed.
fn day_decided(now: &Value, then: &mut Value) -> Option<Left> {
    (now["status"] != then["status"]).then_some(Left::Decided)
}
/// What people wrote goes back into the call settings; what is allowed stays as it is now.
fn call_settings(now: &Value, then: &mut Value) -> Option<Left> {
    let read = |v: &Value| serde_json::from_value::<jt_calls::CallPolicy>(v["calls"].clone()).ok();
    let (Some(policy), Some(old)) = (read(now), read(then)) else {
        return Some(Left::Refused);
    };
    let Ok(back) = policy.put_back(&old) else {
        return Some(Left::Refused);
    };
    then["calls"] = if back == policy {
        now["calls"].clone()
    } else {
        json!(back)
    };
    None
}
/// It was qualified, turned down, moved to the inbox or put on the list since.
fn business_decided(now: &Value, then: &mut Value) -> Option<Left> {
    (now["status"] != then["status"]).then_some(Left::Decided)
}
/// Posts are asked for an occasion only while it is on.
fn switched(now: &Value, then: &mut Value) -> Option<Left> {
    (now["enabled"] != then["enabled"]).then_some(Left::Decided)
}
/// What says how far a work is: with one of these as it was, an agent would take it up again.
const HOW_FAR: &[&str] = &[
    "archived",
    "given_back",
    "packages",
    "pending_files",
    "production_ids",
    "progress",
    "redo",
    "refusal",
    "refused",
    "requests",
    "start_at",
    "steps",
    "studio",
];
/// The work moved since, an agent holds it, or some of it is planned or out.
fn work_went_on(now: &Value, then: &mut Value) -> Option<Left> {
    fn planned(v: &Value) -> bool {
        match v {
            Value::Object(o) => o
                .iter()
                .any(|(k, v)| (k == "slot_id" && !v.is_null()) || planned(v)),
            Value::Array(a) => a.iter().any(planned),
            _ => false,
        }
    }
    let (now, then) = (&now["data"], &then["data"]);
    let moved = HOW_FAR.iter().any(|k| now[*k] != then[*k]);
    (moved || !now["claim"].is_null() || planned(now)).then_some(Left::WentOn)
}
/// Orders stand in the stages by their key.
fn stages_moved(now: &Value, then: &mut Value) -> Option<Left> {
    let keys = |v: &Value| -> Vec<Value> {
        let stages = v["stages"].as_array();
        stages
            .into_iter()
            .flatten()
            .map(|s| s["key"].clone())
            .collect()
    };
    (keys(now) != keys(then)).then_some(Left::InUse)
}

/// Why a row was left as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Left {
    /// Work went on from it since: a production was opened, a post was planned or is out.
    WentOn,
    /// Somebody decided on it since.
    Decided,
    /// What it would change is in use.
    InUse,
    /// It was erased since.
    Erased,
    /// It names a record that is gone.
    NeedsAnother,
    /// Another record has taken its name or place since.
    PlaceTaken,
    /// The module holds as many of these as it can.
    NoRoom,
    /// The module's own rules refuse it as it was.
    Refused,
}

/// A table of a module and what putting back does to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableOut {
    pub table: &'static str,
    /// `back`: added and changed back; `add`: a missing row is added; `out`: read out only.
    pub how: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SnapshotsOut {
    pub module_id: String,
    pub tables: Vec<TableOut>,
    /// The newest first.
    pub snapshots: Vec<Snapshot>,
}

/// What putting back did, or would do, to one table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Did {
    pub table: &'static str,
    /// Rows that were missing.
    pub added: u64,
    /// Rows that went back to what they were.
    pub changed: u64,
    /// Rows that had not changed.
    pub same: u64,
    /// Rows left as they are ([`PutBackOut::left`]).
    pub left: u64,
}

/// A row that was left.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LeftOut {
    pub table: &'static str,
    /// What the row calls itself: its title, name or key; empty for one that has none.
    pub name: String,
    pub why: Left,
}

/// A field of a table that Jeeta no longer has: what the snapshot says of it is not put back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Gone {
    pub table: &'static str,
    pub field: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PutBackOut {
    pub snapshot: Snapshot,
    /// Whether it happened; `false`: this is what would.
    pub done: bool,
    pub tables: Vec<Did>,
    /// The first of the rows that were left.
    pub left: Vec<LeftOut>,
    pub gone: Vec<Gone>,
    /// The records that changed back, as they were just before: putting this snapshot back takes
    /// the change back. Records that came back stay. `None`: none changed.
    pub undo: Option<Uuid>,
}

/// The module the snapshots of `id` are of.
fn built_in(id: &str) -> Result<&'static str, AppError> {
    let found = TABLES.iter().filter_map(|t| t.module).find(|m| *m == id);
    found.ok_or_else(|| {
        AppError::not_found_with(
            "Only Jeeta's own modules are kept and put back alone. The records of a module this \
             business wrote or took from the store are read out with the step modules.records_read, \
             and its last change is undone with jeeta_code_undo",
            json!({ "module_id": id, "reason": "not_built_in" }),
        )
    })
}

/// `modules.snapshots`: what of module `id` is kept and can be put back.
pub async fn snapshots(deps: &Deps, ctx: &Ctx, id: &str) -> Result<SnapshotsOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let module = built_in(id)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let out = |t: &Table| {
        let how = match t.how {
            How::Back { .. } => "back",
            How::Add => "add",
            How::Out => "out",
            How::Stays => return None,
        };
        Some(TableOut { table: t.name, how })
    };
    Ok(SnapshotsOut {
        module_id: module.to_owned(),
        tables: of_module(module).filter_map(out).collect(),
        snapshots: r.snapshots().list(Some(module)).await?,
    })
}

/// `modules.snapshot_take`: keeps module `id` as it stands. One that has not changed since its
/// newest snapshot answers that one.
pub async fn snapshot_take(deps: &Deps, ctx: &Ctx, id: &str) -> Result<Snapshot, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let module = built_in(id)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let snapshot = take(deps, ctx, r.as_mut(), module, TakenFor::Asked).await?;
    r.commit().await?;
    Ok(snapshot)
}

async fn take(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    module: &str,
    cause: TakenFor,
) -> Result<Snapshot, AppError> {
    let rows = as_it_stands(r, module).await?;
    let mut held = r.snapshots().list(Some(module)).await?;
    // What is kept to take a change back holds the changed records alone.
    held.retain(|p| p.cause != TakenFor::BeforePutBack);
    let digest = digest_of(&rows);
    if let Some(newest) = held.first().filter(|p| p.digest == digest) {
        r.snapshots().seen(newest.id, ctx.now).await?;
        return Ok(Snapshot {
            seen_at: ctx.now,
            ..newest.clone()
        });
    }
    if held.len() >= MOST_SNAPSHOTS && cause == TakenFor::Asked {
        return Err(AppError::conflict_with(
            format!(
                "This module has {MOST_SNAPSHOTS} snapshots already. Put back one of them, or ask \
                 again when the oldest is over"
            ),
            json!({ "reason": "too_many_snapshots", "free_at": held.last().map(|p| p.expires_at.to_string()) }),
        ));
    }
    let snapshot = keep_rows(deps, ctx, r, module, cause, &rows).await?;
    if cause == TakenFor::Asked {
        let what = json!({ "module_id": module, "rows": snapshot.rows });
        let entry = ledger_entry(
            ctx,
            "modules.snapshot_taken",
            "module_snapshot",
            snapshot.id,
            what,
        )?;
        r.ledger().append(entry).await?;
    }
    Ok(snapshot)
}

fn digest_of(rows: &Rows) -> String {
    hash_token(&Value::Object(rows.clone()).to_string())
}

async fn keep_rows(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    module: &str,
    cause: TakenFor,
    rows: &Rows,
) -> Result<Snapshot, AppError> {
    let count = rows.values().filter_map(Value::as_array).map(Vec::len);
    let snapshot = Snapshot {
        id: deps.ids.uuid(),
        module_id: module.to_owned(),
        cause,
        taken_by: ctx.actor.clone(),
        taken_at: ctx.now,
        expires_at: ctx.now + KEPT_FOR,
        seen_at: ctx.now,
        rows: count.sum::<usize>() as u64,
        digest: digest_of(rows),
    };
    r.snapshots().insert(&snapshot, rows).await?;
    Ok(snapshot)
}

/// The rows of `module` a snapshot holds, as they stand.
async fn as_it_stands(r: &mut dyn TenantRepos, module: &str) -> Result<Rows, AppError> {
    let (mut all, mut count) = (Rows::new(), 0);
    for t in packed(module) {
        let mut rows = r.snapshots().rows(t.name, 0, MOST_PACKED + 1).await?;
        count += rows.len() as u64;
        if count > MOST_PACKED {
            return Err(AppError::conflict_with(
                format!(
                    "This module has more than {MOST_PACKED} records that can go back, too many \
                     for one snapshot. Keep a copy of them yourself: the step modules.records_read \
                     reads them out page by page"
                ),
                json!({ "module_id": module, "reason": "too_many_records" }),
            ));
        }
        rows.iter_mut().for_each(|row| bare(t, row));
        all.insert(t.name.to_owned(), Value::Array(rows));
    }
    Ok(all)
}

/// Takes out of `row` what no snapshot holds.
fn bare(t: &Table, row: &mut Value) {
    without_secrets(row);
    only(t.only, row);
    if let How::Back { never, .. } = t.how {
        never.iter().for_each(|name| without(row, name));
    }
    // The numbers that are turned away: people's, and they never go back.
    if let Some(blocked) = row.pointer_mut("/calls/desk/inbound/blocked") {
        *blocked = json!([]);
    }
}

/// Keeps of `row` the fields `names` says, all of them when it says none.
fn only(names: &[&str], row: &mut Value) {
    let Some(fields) = row.as_object_mut().filter(|_| !names.is_empty()) else {
        return;
    };
    let in_data = |name: &str| names.iter().any(|n| n.strip_prefix("data.") == Some(name));
    fields.retain(|k, _| {
        names.contains(&k.as_str()) || k == "data" && names.iter().any(|n| n.starts_with("data."))
    });
    if let Some(data) = fields.get_mut("data").and_then(Value::as_object_mut) {
        data.retain(|k, _| in_data(k));
    }
}

/// `modules.snapshot_check`: what putting snapshot `snapshot` back would do. It changes nothing.
pub async fn snapshot_check(
    deps: &Deps,
    ctx: &Ctx,
    snapshot: Uuid,
) -> Result<PutBackOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    // The bundle is let go of without a commit.
    Ok(put(deps, ctx, r.as_mut(), snapshot).await?.0)
}

/// `modules.put_back`: puts snapshot `snapshot` back, whole or not at all. A person decides.
pub async fn put_back(deps: &Deps, ctx: &Ctx, snapshot: Uuid) -> Result<PutBackOut, AppError> {
    setup::runs_it(ctx)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let (mut out, before) = put(deps, ctx, r.as_mut(), snapshot).await?;
    if !before.is_empty() {
        let (module, cause) = (&out.snapshot.module_id, TakenFor::BeforePutBack);
        let undo = keep_rows(deps, ctx, r.as_mut(), module, cause, &before).await?;
        r.snapshots().keep_newest(module, cause, MOST_UNDOS).await?;
        out.undo = Some(undo.id);
    }
    let sum = |of: fn(&Did) -> u64| out.tables.iter().map(of).sum::<u64>();
    let did = json!({
        "module_id": out.snapshot.module_id,
        "added": sum(|d| d.added),
        "changed": sum(|d| d.changed),
        "left": sum(|d| d.left),
        "undo": out.undo,
    });
    let entry = ledger_entry(ctx, "modules.put_back", "module_snapshot", snapshot, did)?;
    r.ledger().append(entry).await?;
    r.commit().await?;
    out.done = true;
    Ok(out)
}

async fn find(r: &mut dyn TenantRepos, snapshot: Uuid) -> Result<(Snapshot, Rows), AppError> {
    r.snapshots().get(snapshot).await?.ok_or_else(|| {
        AppError::not_found(
            "No such snapshot here: jeeta_modules_snapshots lists those of a module",
        )
    })
}

/// Puts snapshot `snapshot` back, and answers what it did and the rows it changed as they were.
async fn put(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    snapshot: Uuid,
) -> Result<(PutBackOut, Rows), AppError> {
    let (snapshot, mut held) = find(r, snapshot).await?;
    let mut out = PutBackOut {
        done: false,
        tables: vec![],
        left: vec![],
        gone: vec![],
        undo: None,
        snapshot,
    };
    let tables: Vec<&Table> = packed(&out.snapshot.module_id).collect();
    for t in &tables {
        if t.name == POLICIES {
            // Every edit of the policies takes turns under this lock.
            r.workspace_policy().get().await?;
        }
        r.snapshots().hold(t.name).await?;
    }
    let mut before = Rows::new();
    for t in tables {
        let Some(Value::Array(mut rows)) = held.remove(t.name) else {
            continue;
        };
        for field in no_longer_there(r, t.name, &mut rows).await? {
            out.gone.push(Gone {
                table: t.name,
                field,
            });
        }
        let changed = put_table(deps, ctx, r, t, rows, &mut out).await?;
        if !changed.is_empty() {
            before.insert(t.name.to_owned(), Value::Array(changed));
        }
    }
    Ok((out, before))
}

/// Takes the fields `table` has lost out of `rows`, and answers their names.
async fn no_longer_there(
    r: &mut dyn TenantRepos,
    table: &'static str,
    rows: &mut [Value],
) -> Result<BTreeSet<String>, AppError> {
    let has: BTreeSet<String> = r.snapshots().columns(table).await?.into_iter().collect();
    let mut gone = BTreeSet::new();
    for row in rows.iter_mut().filter_map(Value::as_object_mut) {
        gone.extend(row.keys().filter(|k| !has.contains(*k)).cloned());
        row.retain(|k, _| has.contains(k));
    }
    Ok(gone)
}

/// Puts the rows of one table back and adds to `out` what became of them. Answers those it
/// changed, as they were.
async fn put_table(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    t: &Table,
    rows: Vec<Value>,
    out: &mut PutBackOut,
) -> Result<Vec<Value>, AppError> {
    let mut did = Did {
        table: t.name,
        ..Did::default()
    };
    let mut left: Vec<(String, Left)> = vec![];
    // The rows to add, and those to change with what stands now.
    let (mut add, mut change, mut stood) = (vec![], vec![], vec![]);
    let now = r.snapshots().under_keys_of(t.name, &rows).await?;
    let gone = gone_links(r, &rows, &now).await?;
    for (then, now) in rows.into_iter().zip(now) {
        let name = name_of(&then);
        let needs = new_links(&then, now.as_ref())
            .iter()
            .any(|l| gone.contains(l));
        match step(t, then, now.as_ref(), ctx.now) {
            Step::Same => did.same += 1,
            Step::Leave(why) => left.push((name, why)),
            Step::Write(_) if needs => left.push((name, Left::NeedsAnother)),
            Step::Write(row) => match now {
                Some(now) => {
                    change.push(row);
                    stood.push(now);
                }
                None => add.push(row),
            },
        }
    }
    let changed = write(deps, ctx, r, t.name, &change, true).await?;
    let added = write(deps, ctx, r, t.name, &add, false).await?;
    let mut before = vec![];
    for ((why, row), mut stood) in changed.into_iter().zip(&change).zip(stood) {
        match why {
            Some(why) => left.push((name_of(row), why)),
            None => {
                did.changed += 1;
                bare(t, &mut stood);
                before.push(stood);
            }
        }
    }
    for (why, row) in added.into_iter().zip(&add) {
        match why {
            Some(why) => left.push((name_of(row), why)),
            None => did.added += 1,
        }
    }
    did.left = left.len() as u64;
    out.tables.push(did);
    let room = MOST_NAMED.saturating_sub(out.left.len());
    out.left
        .extend(left.into_iter().take(room).map(|(name, why)| LeftOut {
            table: t.name,
            name,
            why,
        }));
    Ok(before)
}

/// A record another one names: its table and its id.
type Link = (&'static str, String);

/// The records `then` names and `now` does not.
fn new_links(then: &Value, now: Option<&Value>) -> BTreeSet<Link> {
    fn of(v: &Value, all: &mut BTreeSet<Link>) {
        match v {
            Value::Object(o) => {
                for (k, v) in o {
                    if let Some((_, table)) = LINKS.iter().find(|(name, _)| name == k) {
                        let ids = v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice);
                        let ids = ids.iter().filter_map(Value::as_str);
                        all.extend(ids.map(|id| (*table, id.to_owned())));
                    }
                    of(v, all);
                }
            }
            Value::Array(a) => a.iter().for_each(|v| of(v, all)),
            _ => {}
        }
    }
    let (mut links, mut there) = (BTreeSet::new(), BTreeSet::new());
    of(then, &mut links);
    now.into_iter().for_each(|now| of(now, &mut there));
    links.difference(&there).cloned().collect()
}

/// Those of the records `rows` name anew that are not there, or were erased.
async fn gone_links(
    r: &mut dyn TenantRepos,
    rows: &[Value],
    now: &[Option<Value>],
) -> Result<BTreeSet<Link>, AppError> {
    let mut links: BTreeSet<Link> = BTreeSet::new();
    for (then, now) in rows.iter().zip(now) {
        links.extend(new_links(then, now.as_ref()));
    }
    for table in [PROJECTS, BOARD, OLAYS, MATERIAL_ROWS] {
        let named = links.iter().filter(|(t, _)| *t == table);
        let named: Vec<Link> = named.cloned().collect();
        if named.is_empty() {
            continue;
        }
        let keys: Vec<Value> = named.iter().map(|(_, id)| json!({ "id": id })).collect();
        let found = r.snapshots().under_keys_of(table, &keys).await?;
        for (link, row) in named.into_iter().zip(found) {
            if row.is_some_and(|row| row["erased_at"].is_null()) {
                links.remove(&link);
            }
        }
    }
    Ok(links)
}

/// Writes `rows`, and says why each that was left was.
async fn write(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    table: &'static str,
    rows: &[Value],
    over: bool,
) -> Result<Vec<Option<Left>>, AppError> {
    if table == KNOWLEDGE_CARDS {
        let mut done = vec![];
        for row in rows {
            done.push(knowledge::cards::put_back(deps, ctx, r, row).await?);
        }
        return Ok(done);
    }
    let done = r.snapshots().write(table, rows, over).await?;
    let why = |w| match w {
        Written::Yes => None,
        Written::NeedsAnother => Some(Left::NeedsAnother),
        Written::PlaceTaken => Some(Left::PlaceTaken),
        Written::Refused => Some(Left::Refused),
    };
    Ok(done.into_iter().map(why).collect())
}

/// What is to be done with one row of a snapshot.
#[derive(Debug, PartialEq)]
enum Step {
    Same,
    Leave(Left),
    Write(Value),
}

/// Who and when of the last change: a row that differs in nothing else did not change.
const MARKS: &[&str] = &[
    "revision",
    "updated_at",
    "updated_by_user",
    "updated_by_connection",
    "updated_by_component",
];

/// `then`: the row as the snapshot has it; `now`: as it stands.
fn step(t: &Table, mut then: Value, now: Option<&Value>, at: OffsetDateTime) -> Step {
    let Some(now) = now else {
        return match t.how {
            How::Back { adds: false, .. } => Step::Leave(Left::Erased),
            _ => Step::Write(then),
        };
    };
    let How::Back {
        stays,
        never,
        unless,
        ..
    } = t.how
    else {
        // Only [`How::Back`] changes a row that is there.
        return Step::Same;
    };
    for name in stays.iter().chain(never).chain(MARKS) {
        keep(&mut then, now, name);
    }
    if !t.only.is_empty() {
        rest_of(&mut then, now);
    }
    if same(&then, now) {
        return Step::Same;
    }
    if let Some(why) = unless.and_then(|u| u(now, &mut then)) {
        return Step::Leave(why);
    }
    if same(&then, now) {
        return Step::Same;
    }
    secrets_of(&mut then, now);
    moved_on(&mut then, at);
    Step::Write(then)
}

/// Whether `now` has all of `then`. A snapshot holds no keys, so a row that differs in them alone
/// did not change.
fn same(then: &Value, now: &Value) -> bool {
    let mut known = now.clone();
    without_secrets(&mut known);
    let has = |(k, v): (&String, &Value)| known.get(k) == Some(v);
    then.as_object().is_none_or(|o| o.iter().all(has))
}

/// Gives `then`, and its `data`, what it does not say from `now`: the table takes whole rows.
fn rest_of(then: &mut Value, now: &Value) {
    fn one(then: Option<&mut Value>, now: Option<&Value>) {
        let then = then.and_then(Value::as_object_mut);
        if let (Some(then), Some(now)) = (then, now.and_then(Value::as_object)) {
            for (k, v) in now {
                then.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    let mut now = now.clone();
    without_secrets(&mut now);
    one(then.get_mut("data"), now.get("data"));
    one(Some(then), Some(&now));
}

/// `name` in `row` and in its `data` as `now` has it.
fn keep(row: &mut Value, now: &Value, name: &str) {
    fn one(row: &mut Value, now: &Value, name: &str) {
        let Some(row) = row.as_object_mut() else {
            return;
        };
        match now.get(name) {
            Some(v) => row.insert(name.to_owned(), v.clone()),
            None => row.remove(name),
        };
    }
    one(row, now, name);
    if let Some(data) = row.get_mut("data") {
        one(data, &now["data"], name);
    }
}

fn without(row: &mut Value, name: &str) {
    keep(row, &Value::Null, name);
}

/// The next revision, where the row counts them: whoever has it open learns that it changed.
fn moved_on(row: &mut Value, at: OffsetDateTime) {
    fn one(row: &mut Value, next: Option<u64>, at: &Value) {
        if let (Some(next), Some(revision)) = (next, row.get_mut("revision")) {
            *revision = json!(next);
        }
        if let Some(updated) = row.get_mut("updated_at") {
            *updated = at.clone();
        }
    }
    let revision = |v: &Value| v["revision"].as_u64().map(|n| n + 1);
    let next = revision(row).or_else(|| row.get("data").and_then(revision));
    let at = at.format(&time::format_description::well_known::Rfc3339);
    let at = at.map_or(Value::Null, Value::from);
    one(row, next, &at);
    if let Some(data) = row.get_mut("data") {
        one(data, next, &at);
    }
}

/// Whether field `name` opens a door: the digests and sealed values of keys and links, the
/// address a payment is made at, and who holds a piece of work right now.
fn secret(name: &str) -> bool {
    name.ends_with("_hash")
        || name.ends_with("sealed")
        || ["pay_url", "lease", "claim"].contains(&name)
}

fn without_secrets(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.retain(|k, _| !secret(k));
            o.values_mut().for_each(without_secrets);
        }
        Value::Array(a) => a.iter_mut().for_each(without_secrets),
        _ => {}
    }
}

/// Gives `row` the secrets of `now`, which stay as they are.
fn secrets_of(row: &mut Value, now: &Value) {
    let (Some(row), Some(now)) = (row.as_object_mut(), now.as_object()) else {
        return;
    };
    for (k, v) in now {
        if secret(k) {
            row.insert(k.clone(), v.clone());
        } else if let Some(mine) = row.get_mut(k) {
            secrets_of(mine, v);
        }
    }
}

/// What a row calls itself, for whoever reads what was left.
fn name_of(row: &Value) -> String {
    let places = [row, &row["data"]];
    let text = |v: &'_ Value| {
        v.as_str()
            .filter(|t| !t.trim().is_empty())
            .map(str::to_owned)
    };
    let named = ["title", "name", "label", "key"]
        .iter()
        .find_map(|k| places.iter().find_map(|v| text(&v[*k])));
    named.unwrap_or_default().chars().take(120).collect()
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadInput {
    /// Left out: the names of the tables alone.
    pub table: Option<String>,
    #[serde(default)]
    pub after: u64,
    pub limit: Option<u64>,
}

/// `modules.records_read`: a page of what module `id` holds here, as it stands now. People and
/// messages are in it, so whoever runs the workspace asks for it.
pub async fn read(deps: &Deps, ctx: &Ctx, id: &str, input: ReadInput) -> Result<Records, AppError> {
    setup::runs_it(ctx)?;
    let limit = input.limit.unwrap_or(ROWS);
    if limit == 0 || limit > MOST_ROWS {
        let message = format!("limit: a number of rows from 1 to {MOST_ROWS}");
        return Err(invalid("limit", &message));
    }
    let Ok(module) = built_in(id) else {
        let from = input.table.map(|table| PageFrom {
            table,
            after: input.after,
            limit,
        });
        let whose = whose(deps, ctx, id).await?;
        return deps.own_code.records(ctx.workspace_id, &whose, from).await;
    };
    let read = |t: &&Table| !matches!(t.how, How::Stays);
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut out = Records {
        tables: vec![],
        rows: vec![],
        next: None,
    };
    let wanted = |t: &&Table| input.table.as_ref().is_none_or(|name| t.name == name);
    for t in of_module(module).filter(read).filter(wanted) {
        let name = t.name.to_owned();
        let rows = r.snapshots().count(t.name).await?;
        out.tables.push(Counted { name, rows });
    }
    let (own, said) = (
        r.own_fields().fields(module, false).await?,
        r.own_fields().count_values(module).await?,
    );
    for (name, rows) in [(OWN_FIELDS, own.len() as u64), (OWN_VALUES, said)] {
        if rows > 0 && input.table.as_ref().is_none_or(|t| t == name) {
            let name = name.to_owned();
            out.tables.push(Counted { name, rows });
        }
    }
    let Some(name) = input.table else {
        return Ok(out);
    };
    let more = |rows: &[Value]| (rows.len() as u64 == limit).then_some(input.after + limit);
    if name == OWN_FIELDS {
        let page = own.iter().skip(input.after as usize).take(limit as usize);
        out.rows = page.map(|f| json!(f)).collect();
        out.next = more(&out.rows);
        return Ok(out);
    }
    if name == OWN_VALUES {
        let page = r.own_fields().page_of_values(module, input.after, limit);
        let row = |(id, values)| json!({ "record_id": id, "values": values });
        out.rows = page.await?.into_iter().map(row).collect();
        out.next = more(&out.rows);
        return Ok(out);
    }
    let Some(table) = of_module(module).filter(read).find(|t| t.name == name) else {
        return Err(invalid(
            "table",
            "No such table in this module: leave table out to read their names",
        ));
    };
    out.rows = r.snapshots().rows(table.name, input.after, limit).await?;
    let part = PARTS.iter().any(|p| std::ptr::eq(p, table));
    for row in &mut out.rows {
        without_secrets(row);
        if part {
            only(table.only, row);
        }
    }
    out.next = more(&out.rows);
    Ok(out)
}

/// Whose file the records of a module that is not Jeeta's own are in.
async fn whose(deps: &Deps, ctx: &Ctx, id: &str) -> Result<String, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let taken = |t: &Taking| t.module_id == id;
    if let Some(t) = r.showcase().takings().await?.into_iter().find(taken) {
        return Ok(t.offer_id.to_string());
    }
    let held = deps.own_code.held(ctx.workspace_id).await?;
    if held.modules.iter().any(|m| m.key == id) || held.closed.iter().any(|m| m == id) {
        return Ok(OWN.to_owned());
    }
    Err(AppError::not_found_with(
        "This module keeps no records of its own: what it gave is read by topic with \
         jeeta_flow_records",
        json!({ "module_id": id, "reason": "no_records" }),
    ))
}

/// What one night kept and let go of.
#[derive(Debug, Default)]
pub struct Night {
    pub taken: u64,
    pub over: u64,
    /// The modules that could not be kept, and why.
    pub failed: Vec<(&'static str, AppError)>,
}

/// Keeps every module of the workspace that was not looked at for a day and changed since its newest
/// snapshot, and deletes the snapshots whose time is over. One module at a time: what fails for one
/// is said and the others are kept.
pub async fn nightly(deps: &Deps, ctx: &Ctx) -> Result<Night, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut night = Night {
        over: r.snapshots().expire(ctx.now).await?,
        ..Night::default()
    };
    let held = r.snapshots().list(None).await?;
    r.commit().await?;
    let fresh = |module: &str| {
        held.iter().any(|p| {
            p.module_id == module
                && p.cause != TakenFor::BeforePutBack
                && p.seen_at + Duration::DAY > ctx.now
        })
    };
    let modules: BTreeSet<&'static str> = TABLES.iter().filter_map(|t| t.module).collect();
    for module in modules {
        if fresh(module) {
            continue;
        }
        let one = async {
            let mut r = deps.uow.tenant(ctx.workspace_id).await?;
            let p = take(deps, ctx, r.as_mut(), module, TakenFor::Nightly).await?;
            r.commit().await?;
            Ok(p.taken_at == ctx.now)
        };
        match one.await {
            Ok(taken) => night.taken += u64::from(taken),
            Err(e) => night.failed.push((module, e)),
        }
    }
    Ok(night)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn back(stays: &'static [&'static str]) -> Table {
        of(IDEAS, "ideas", super::back(stays))
    }

    #[test]
    fn a_row_that_only_moved_on_did_not_change() {
        let then = json!({"id":"a","revision":1,"data":{"title":"x","revision":1}});
        let now = json!({"id":"a","revision":4,"new":true,"data":{"title":"x","revision":4}});
        assert_eq!(step(&back(&[]), then, Some(&now), AT), Step::Same);
    }

    #[test]
    fn a_changed_row_goes_back_at_the_next_revision_but_for_what_stays() {
        let then = json!({"id":"a","paused":[],"data":{"title":"x","revision":1}});
        let now = json!({"id":"a","paused":["b"],"data":{"title":"y","revision":4}});
        let want = json!({"id":"a","paused":["b"],"data":{"title":"x","revision":5}});
        assert_eq!(
            step(&back(&["paused"]), then, Some(&now), AT),
            Step::Write(want)
        );
    }

    #[test]
    fn a_work_that_is_planned_is_left() {
        let row =
            |title: &str, slot: Value| json!({"data":{"title":title,"posts":[{"slot_id":slot}]}});
        let how = of(CONTENT, PROJECTS, back_unless(&[], work_went_on));
        let free = row("y", Value::Null);
        let then = || row("x", Value::Null);
        assert!(matches!(
            step(&how, then(), Some(&free), AT),
            Step::Write(_)
        ));
        let planned = row("y", json!("s"));
        assert_eq!(
            step(&how, then(), Some(&planned), AT),
            Step::Leave(Left::WentOn)
        );
    }

    #[test]
    fn no_key_leaves() {
        let mut row = json!({"title":"x","token_hash":"a","pkce_verifier_sealed":"b","data":{"lease":{"token_hash":"c"},"x":1}});
        without_secrets(&mut row);
        assert_eq!(row, json!({"title":"x","data":{"x":1}}));
    }
}

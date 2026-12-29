//! What a builtin module does by itself with a record that came to it on a topic (spec #677,
//! tickets #679 and #680): a lead enters the prospect pool or the inbox, a sale opens an order.
//! The handler sees the topic's type and the record's fields, never who wrote it.
//!
//! - It takes what waits in the module's inbox (`flow::feeds`: whoever writes to its topics, cut
//!   lines and inputs added "from now on" respected). What builtin modules hand each other by
//!   their own paths does not wait there, so nothing is worked twice.
//! - It runs right after a record is put down ([`after`]) and, for records written inside
//!   another module's own transaction or left by a failure, on the flow job ([`run_workspace`]).
//! - A record is settled by one mark: used, or skipped with the reason. The module's own request
//!   keys carry the record's id, so a run cut short before the mark makes nothing twice.
//! - What the module cannot settle by itself (a type it has no handler for, a lead or sale
//!   without a contact, stages not set) waits for whoever sits in its place, as before.
//! - A sale the inbox wrote because an order was opened opens no other ([`ORDER_KEY`]).
//! - The module's own rules hold: duplicates, do-not-contact, erased people, daily caps, price
//!   range. Nothing here writes to or calls a customer.
//!
//! A module a connected tool works for (`usecases::flow_run`) is left to that tool.

use std::collections::BTreeSet;

use jt_inbox::{IdentityChannel, Person, PersonId, Source, Task, TaskId, TaskStatus};
use jt_prospects::{CreateInput, EntityKind, FieldInput, Recorder, SourceRefInput};
use jt_tenancy::{Permission, WorkspaceId};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::flow::{self, RecordOut, kind};
use super::inbox::{consumer, people};
use super::modules::{self, Registry, SALES};
use super::{Deps, flow_run, ledger_entry, prospects, sales, topics};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::flow::{GIVEN, ReceiptOutcome};
use crate::ports::{CapabilityFilter, TenantRepos};

/// On an input that is the module's own, records older than this stay for whoever sits in the
/// module: one installed today does not work through months. An input a person added takes what
/// they asked for (`topics::Port::since`), however old.
pub const WITHIN: Duration = Duration::days(30);
/// What was written before builtin modules worked records by themselves stays for whoever sits
/// there: they may have been worked by hand.
const FROM: OffsetDateTime = time::macros::datetime!(2026-12-29 15:00 UTC);
/// The records read at once, and how many times a run reads on past those it leaves.
const PAGE: u32 = 100;
const PAGES: usize = 10;
const PROSPECTS: &str = "prospects";
const INBOX: &str = "inbox";

/// Where the inbox's sale names the order it was won with (its request key).
pub(crate) const ORDER_KEY: &str = "order_key";

/// The request key of what `record` makes in the module's own tables.
fn request_key(record: Uuid) -> String {
    format!("flow:{record}")
}

/// The record this one tells again: the inbox's sale of an order that a sale on a topic opened.
/// Both stay readable; a reader counts one ([`flow::arrived`], `ads::conversions`).
pub(crate) fn retells(data: &Value) -> Option<Uuid> {
    text(data, ORDER_KEY)?.strip_prefix("flow:")?.parse().ok()
}

/// What one workspace's run did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntakeReport {
    pub used: u64,
    pub skipped: u64,
    /// Left waiting: for the seat, or for a later run.
    pub left: u64,
}

/// What became of a record.
enum Took {
    Used(String),
    Skipped(String),
    Left,
}

#[derive(Clone, Copy)]
enum Handler {
    PoolLead,
    InboxLead,
    Order,
}

/// The handler of `module` for the type `type_key`.
fn handler(module: &str, type_key: &str) -> Option<Handler> {
    match (module, type_key) {
        (PROSPECTS, kind::LEAD) => Some(Handler::PoolLead),
        (INBOX, kind::LEAD) => Some(Handler::InboxLead),
        (SALES, kind::SALE) => Some(Handler::Order),
        _ => None,
    }
}

/// The types `module` works by itself.
pub(crate) fn works(module: &str) -> Vec<&'static str> {
    [kind::LEAD, kind::SALE]
        .into_iter()
        .filter(|t| handler(module, t).is_some())
        .collect()
}

/// The modules with a handler.
const MODULES: &[&str] = &[PROSPECTS, INBOX, SALES];

/// Right after a record was put down for `consumers`: those with a handler take it now. A
/// failure is logged and left to the next run, never the writer's.
pub(crate) async fn after(deps: &Deps, ctx: &Ctx, consumers: &[String]) {
    for module in MODULES {
        if !consumers.iter().any(|c| c == module) {
            continue;
        }
        if let Err(e) = run_module(deps, ctx.workspace_id, ctx.now, module).await {
            tracing::warn!(module, code = e.code.as_str(), "a record was not taken in");
        }
    }
}

/// Takes in what waits for each builtin module with a handler.
pub async fn run_workspace(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<IntakeReport, AppError> {
    let mut report = IntakeReport::default();
    for module in MODULES {
        let r = run_module(deps, ws, now, module).await?;
        report.used += r.used;
        report.skipped += r.skipped;
        report.left += r.left;
    }
    Ok(report)
}

async fn run_module(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
    module: &str,
) -> Result<IntakeReport, AppError> {
    let mut report = IntakeReport::default();
    let ctx = Ctx {
        // What the handlers' own use cases ask for; a person's permissions are never borrowed.
        permissions: BTreeSet::from([Permission::ProspectsWork, Permission::InboxWork]),
        ..flow::system_ctx(ws, now, "flow:intake")
    };
    let registry = {
        let mut repos = deps.uow.tenant(ws).await?;
        let registry = modules::resolve(repos.workspace().module_registry().await?)?;
        if worked_by_a_tool(repos.as_mut(), module).await? {
            return Ok(report);
        }
        registry
    };
    // The oldest first; what is left waiting is read past, so it never holds up what came later.
    let own = Some(FROM)
        .filter(|f| *f <= now)
        .max(Some(now - WITHIN))
        .unwrap_or(now);
    let mut seen = BTreeSet::new();
    let mut after = None;
    for _ in 0..PAGES {
        let page = {
            let mut repos = deps.uow.tenant(ws).await?;
            let topics = |t: &str| handler(module, topics::type_of(&registry, t)).is_some();
            flow::to_take_in(repos.as_mut(), &registry, module, topics, own, after, PAGE).await?
        };
        let full = page.len() == PAGE as usize;
        let last = page.last().map(|r| r.created_at);
        let fresh: Vec<_> = page.into_iter().filter(|r| seen.insert(r.id)).collect();
        if fresh.is_empty() {
            break;
        }
        work(deps, &ctx, &registry, module, fresh, &mut report).await?;
        if !full {
            break;
        }
        after = last;
    }
    Ok(report)
}

/// Works `records` one by one, and marks each that is settled.
async fn work(
    deps: &Deps,
    ctx: &Ctx,
    registry: &Registry,
    module: &str,
    records: Vec<RecordOut>,
    report: &mut IntakeReport,
) -> Result<(), AppError> {
    for record in records {
        let Some(h) = handler(module, topics::type_of(registry, &record.kind)) else {
            report.left += 1;
            continue;
        };
        let took = match h {
            Handler::PoolLead => pool_lead(deps, ctx, registry, &record).await,
            Handler::InboxLead => inbox_lead(deps, ctx, &record).await,
            Handler::Order => order(deps, ctx, &record).await,
        };
        let took = took.or_else(refusal).unwrap_or_else(|e| {
            // One record that fails does not hold up the others; the next run tries it again.
            tracing::warn!(module, code = e.code.as_str(), "a record was not taken in");
            Took::Left
        });
        let (outcome, note) = match took {
            Took::Used(note) => (ReceiptOutcome::Used, note),
            Took::Skipped(reason) => (ReceiptOutcome::Skipped, reason),
            Took::Left => {
                report.left += 1;
                continue;
            }
        };
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        if flow::mark(repos.as_mut(), ctx, module, record.id, outcome, &note).await? {
            repos
                .ledger()
                .append(ledger_entry(
                    ctx,
                    "flow.records_marked",
                    "module",
                    module,
                    json!({"record_ids": [record.id], "outcome": outcome.key(), "marked": 1}),
                )?)
                .await?;
            repos.commit().await?;
            match outcome {
                ReceiptOutcome::Used => report.used += 1,
                ReceiptOutcome::Skipped => report.skipped += 1,
            }
        }
    }
    Ok(())
}

/// Whether a connected tool is set to work for `module`.
async fn worked_by_a_tool(repos: &mut dyn TenantRepos, module: &str) -> Result<bool, AppError> {
    Ok(repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .iter()
        .filter_map(flow_run::runner_of)
        .any(|r| r.enabled && r.module_id == module))
}

/// A refusal of the module's own rules settles the record with its reason; one that may pass
/// later leaves it, and anything else is a failure.
fn refusal(e: AppError) -> Result<Took, AppError> {
    let reason = e.details["reason"].as_str().unwrap_or_default();
    // Tomorrow's cap, stages not named yet: the record waits.
    if ["daily_cap", "no_stages"].contains(&reason) {
        return Ok(Took::Left);
    }
    match e.code {
        ErrorCode::Validation
        | ErrorCode::Conflict
        | ErrorCode::Forbidden
        | ErrorCode::NotFound => {
            let said = match (e.details["field"].as_str(), reason) {
                (Some(field), "") => field.to_owned(),
                (Some(field), reason) => format!("{field}: {reason}"),
                // A clash without a reason of the module's own is a race: tried again.
                (None, "") if e.code == ErrorCode::Conflict => return Ok(Took::Left),
                (None, "") => e.message.clone(),
                (None, reason) => reason.to_owned(),
            };
            Ok(Took::Skipped(said))
        }
        _ => Err(e),
    }
}

fn text<'a>(data: &'a Value, field: &str) -> Option<&'a str> {
    data[field]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// How a lead can be reached: its own fields, else what `contact` holds.
#[derive(Default)]
struct Reach {
    phone: Option<String>,
    email: Option<String>,
    website: Option<String>,
    instagram: Option<String>,
    /// What `contact` said that is none of these.
    other: Vec<String>,
}

fn reach(data: &Value) -> Reach {
    let own = |f: &str| text(data, f).map(str::to_owned);
    let mut r = Reach {
        phone: own("phone"),
        email: own("email"),
        website: own("website"),
        instagram: own("instagram"),
        other: vec![],
    };
    for part in text(data, "contact")
        .unwrap_or_default()
        .split([',', ';', '|', '\n'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let digits = part.chars().filter(char::is_ascii_digit).count();
        let words = part.contains(char::is_whitespace);
        let slot = if let Some(handle) = part.strip_prefix('@').filter(|_| !words) {
            Some((&mut r.instagram, handle))
        } else if part.contains('@') && !words {
            Some((&mut r.email, part))
        } else if part.starts_with("http://") || part.starts_with("https://") {
            Some((&mut r.website, part))
        } else if digits >= 7
            && part
                .chars()
                .all(|c| c.is_ascii_digit() || " +()-./".contains(c))
        {
            Some((&mut r.phone, part))
        } else {
            None
        };
        match slot {
            Some((slot @ None, value)) => *slot = Some(value.to_owned()),
            _ => r.other.push(part.to_owned()),
        }
    }
    r
}

/// The inbox person a record names, and how they are reached there.
async fn named_person(
    repos: &mut dyn TenantRepos,
    data: &Value,
) -> Result<Option<Person>, AppError> {
    let Some(id) = text(data, "person_id").and_then(|id| id.parse::<PersonId>().ok()) else {
        return Ok(None);
    };
    people::resolve(repos, id).await.map(Some)
}

/// Who wrote `record`, for a person to read: the module's name, or that it was given directly.
fn written_by(r: &Registry, record: &RecordOut) -> String {
    r.modules
        .iter()
        .find(|m| m.blueprint.id == record.producer)
        .map_or_else(
            || {
                if record.producer.starts_with(GIVEN) {
                    "Doğrudan verildi".to_owned()
                } else {
                    record.producer.clone()
                }
            },
            |m| m.blueprint.name.clone(),
        )
}

/// A lead into the prospect pool, by the pool's own path and checks. A lead that already is a
/// prospect goes nowhere.
async fn pool_lead(
    deps: &Deps,
    ctx: &Ctx,
    registry: &Registry,
    record: &RecordOut,
) -> Result<Took, AppError> {
    let d = &record.data;
    if text(d, "prospect_id").is_some() {
        return Ok(Took::Skipped("already_a_prospect".into()));
    }
    let mut contact = reach(d);
    let mut name = text(d, "name").unwrap_or(&record.title).to_owned();
    let mut known = None;
    {
        // A lead that names an inbox person (advertising's form lead) carries no contact: it is
        // read where erasure reaches, and only for what Jeeta wrote itself. Who may write to a
        // topic may not read the inbox's people by it.
        let builtin = registry
            .modules
            .iter()
            .any(|m| m.blueprint.builtin && m.blueprint.id == record.producer);
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        if let Some(person) = named_person(repos.as_mut(), d).await?.filter(|_| builtin) {
            for i in repos.identities().list(person.id).await? {
                let slot = match i.channel {
                    IdentityChannel::Phone => &mut contact.phone,
                    IdentityChannel::Email => &mut contact.email,
                    _ => continue,
                };
                slot.get_or_insert(i.value_normalized);
            }
            if !person.display_name.trim().is_empty() {
                name = person.display_name.clone();
            }
            known = Some(person.id);
        }
    }
    let clip = |s: &str, n: usize| s.trim().chars().take(n).collect::<String>();
    // Nothing but a name and a city to know it by: one that is there already is not added again.
    let unreachable = [
        &contact.phone,
        &contact.email,
        &contact.website,
        &contact.instagram,
    ]
    .iter()
    .all(|c| c.is_none());
    if unreachable && let Some(city) = text(d, "city") {
        let same = prospects::pool::CheckInput {
            business_name: Some(clip(&name, 200)),
            city: Some(clip(city, 80)),
            ..Default::default()
        };
        if !prospects::pool::check(deps, ctx, same)
            .await?
            .flags
            .is_empty()
        {
            return Ok(Took::Skipped("duplicate".into()));
        }
    }
    let source = SourceRefInput::Record {
        id: record.id.to_string(),
        note: clip(
            &format!("{}: {}", written_by(registry, record), record.title),
            200,
        ),
    };
    let seen = |value: Option<String>| {
        value.map(|value| FieldInput {
            value,
            sources: vec![source.clone()],
            captured_at: record.created_at,
        })
    };
    let notes = [text(d, "reason").unwrap_or_default(), &record.summary]
        .into_iter()
        .map(str::to_owned)
        .chain(contact.other)
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let input = CreateInput {
        business_name: clip(&name, 200),
        entity_kind: EntityKind::UnknownBusiness,
        sector: text(d, "sector").map(|s| clip(s, 80)),
        city: text(d, "city").map(|s| clip(s, 80)),
        district: None,
        language: None,
        segment_key: None,
        icp_key: None,
        country: None,
        labels: vec![],
        phone: seen(contact.phone),
        email: seen(contact.email),
        website: seen(contact.website),
        instagram: seen(contact.instagram),
        tiktok: None,
        address: None,
        contact_person: None,
        size: None,
        signals: vec![],
        notes: clip(&notes, 2_000),
        research_task_id: None,
        discovered_at: vec![source.clone()],
        distinct_from: vec![],
        request_key: Some(request_key(record.id)),
    };
    let recorder = Recorder::System { job: "flow".into() };
    let out = prospects::pool::create_by(deps, ctx, input, recorder, known).await?;
    Ok(Took::Used(format!("prospect:{}", out.prospect.id)))
}

/// A lead into the inbox: its person, their open journey and a task to follow it up. Nobody is
/// written to.
async fn inbox_lead(deps: &Deps, ctx: &Ctx, record: &RecordOut) -> Result<Took, AppError> {
    let d = &record.data;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = repos.as_mut();
    let person = match named_person(r, d).await? {
        Some(p) => p,
        None => {
            let contact = reach(d);
            let identities: Vec<_> = [
                (IdentityChannel::Phone, contact.phone),
                (IdentityChannel::Email, contact.email),
            ]
            .into_iter()
            .filter_map(|(channel, value)| {
                Some(people::IdentityInput {
                    channel,
                    value: value?,
                    capability_id: None,
                })
            })
            .collect();
            if identities.is_empty() {
                return Ok(Took::Left);
            }
            let input = people::CreateInput {
                display_name: text(d, "name").unwrap_or(&record.title).to_owned(),
                identities,
                source: Source::Import,
            };
            people::match_or_create(deps, ctx, r, input, None)
                .await?
                .person
        }
    };
    let journey = consumer::journey(deps, ctx, r, &person).await?;
    let task = Task {
        // The record's own id: a run cut short before the mark opens no second task.
        id: TaskId::from(record.id),
        workspace_id: ctx.workspace_id,
        journey_id: journey.id,
        title: format!("Yeni adayı takip et: {}", record.title)
            .chars()
            .take(200)
            .collect(),
        due_at: ctx.now + Duration::hours(1),
        assignee: journey.owner,
        status: TaskStatus::Open,
    };
    if r.tasks().get(task.id).await?.is_none() {
        r.tasks().insert(task).await?;
    }
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "inbox.lead.taken",
            "journey",
            journey.id,
            json!({"person_id": person.id, "record_id": record.id}),
        )?)
        .await?;
    repos.commit().await?;
    Ok(Took::Used(format!("journey:{}", journey.id)))
}

/// A sale into the sales module: an order at its first stage, by the module's own path.
async fn order(deps: &Deps, ctx: &Ctx, record: &RecordOut) -> Result<Took, AppError> {
    let d = &record.data;
    if text(d, ORDER_KEY).is_some() {
        return Ok(Took::Skipped("already_an_order".into()));
    }
    let contact = reach(d);
    let journey_id = text(d, "journey_id").and_then(|j| j.parse().ok());
    let person_id = text(d, "person_id").and_then(|p| p.parse().ok());
    let customer =
        (contact.phone.is_some() || contact.email.is_some()).then(|| sales::CustomerInput {
            name: text(d, "name").unwrap_or(&record.title).to_owned(),
            phone: contact.phone,
            email: contact.email,
        });
    let (person_id, customer) = match (&journey_id, person_id) {
        (Some(_), _) => (None, None),
        (None, Some(p)) => (Some(p), None),
        (None, None) if customer.is_none() => return Ok(Took::Left),
        (None, None) => (None, customer),
    };
    let input = sales::OrderOpenInput {
        journey_id,
        person_id,
        customer,
        product: text(d, "product")
            .unwrap_or(&record.title)
            .chars()
            .take(200)
            .collect(),
        amount_minor: d["amount_minor"].as_f64().map_or(0, |a| a as i64),
        currency: text(d, "currency").map(str::to_uppercase),
        paid_minor: None,
        request_key: request_key(record.id),
        note: record.summary.chars().take(500).collect(),
        heard_from: None,
        code: text(d, "code").map(str::to_owned),
    };
    let out = sales::order_open(deps, ctx, input).await?;
    Ok(Took::Used(format!("order:{}", out.order.id)))
}

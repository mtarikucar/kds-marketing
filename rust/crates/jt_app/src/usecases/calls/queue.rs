//! The call queues (`jt_calls::queue`): the lists of people to call, the workers who take them,
//! and how a list's item moves as its calls are placed and ended. Jeeta keeps the list and its
//! rules and never dials: a worker (a person or an agent) asks for the next item
//! ([`next`]), places its call (`calls.place` with `queue_item`), and records how it went
//! (`calls.end`), which settles the item by the queue's retry rule.

use jt_calls::line::REP_LINES;
use jt_calls::{
    CallDirection, CallId, CallOutcome, CallSession, Desk, ItemState, MAX_ADD, OpenHours, Queue,
    QueueItem, QueueItemId, REFUSED_RETRY_MINUTES, RefusalReason, Scenario, Worker, WorkerKind,
    WorkerState, check_hours, check_skills, item_note, mask_e164,
};
use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_inbox::{IdentityChannel, PersonId};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::{PlaceInput, desk_invalid, desk_refused, ledger};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::calls::{CallFilter, MAX_CALL_PAGE, QueueCount};
use crate::usecases::bridges::kernel::FALLBACK_TICK;
use crate::usecases::{Deps, invalid};

/// A queue rule's refusal: `CONFLICT` with `details.reason`.
fn conflict(reason: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: format!("the queue refuses: {reason}"),
        details: json!({ "reason": reason }),
    }
}

/// Who `actor` is as a worker: `user:<id>` or `agent:<connection id>`; the system is none.
pub fn worker_key(actor: &Actor) -> Option<(String, WorkerKind)> {
    match actor {
        Actor::Human { user_id } => Some((format!("user:{user_id}"), WorkerKind::Human)),
        Actor::Agent { connection_id, .. } => {
            Some((format!("agent:{connection_id}"), WorkerKind::Agent))
        }
        Actor::System { .. } => None,
    }
}

fn own_key(ctx: &Ctx) -> Result<(String, WorkerKind), AppError> {
    worker_key(&ctx.actor).ok_or_else(|| AppError::forbidden("the system is not a call worker"))
}

/// `given`, else the extension on the caller's own worker record; `VALIDATION` naming
/// `to_extension` when there is neither or it is none.
pub(super) async fn extension_or_own(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    given: Option<String>,
) -> Result<String, AppError> {
    let to = match given {
        Some(to) => Some(to),
        None => own_worker(r, ctx).await?.extension,
    };
    to.filter(|to| super::extension_is_valid(to))
        .ok_or_else(|| invalid("to_extension", "name your extension, 1 to 16 digits"))
}

/// The caller's worker record, made (available, without skills) on its first use.
pub(super) async fn own_worker(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Worker, AppError> {
    let (key, kind) = own_key(ctx)?;
    Ok(match r.calls().worker(&key).await? {
        Some(worker) => worker,
        None => new_worker(key, kind, ctx.now),
    })
}

/// A worker nobody set anything for: available, whatever the hour.
fn new_worker(key: String, kind: WorkerKind, now: OffsetDateTime) -> Worker {
    Worker {
        key,
        kind,
        state: WorkerState::Available,
        skills: vec![],
        extension: None,
        since: now,
        days: Default::default(),
        hours: vec![],
        tested: None,
    }
}

// ---------------------------------------------------------------------------------------------
// Queues and their items
// ---------------------------------------------------------------------------------------------

/// Writes one queue by its key (a new key is added, a known one replaced; `active: false` pauses
/// it: it hands out no item). Its scenario must be one of the desk's that may be used for the
/// queue's purpose, and its line one of the workspace's phone lines. Writes `calls.queue_set`. Returns the queue. Needs `calls.manage`.
pub async fn queue_set(deps: &Deps, ctx: &Ctx, input: Queue) -> Result<Queue, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    if let Some(line) = input.line {
        let known = r.capabilities().find(line).await?.is_some_and(|c| {
            REP_LINES.contains(&c.kind_key.as_str()) || c.kind_key == super::VOICE_BRIDGE_KIND
        });
        if !known {
            return Err(desk_invalid("line", "unknown_line"));
        }
    }
    let mut policy = r.calls().policy().await?;
    policy.desk.put_queue(input.clone()).map_err(|e| {
        let field = e
            .field
            .strip_prefix("queues.")
            .and_then(|rest| rest.split_once('.'))
            .map_or(e.field.clone(), |(_, tail)| tail.to_owned());
        desk_invalid(&field, e.reason)
    })?;
    r.calls().set_policy(policy, ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.queue_set",
        ctx.workspace_id,
        json!({ "key": input.key, "active": input.active }),
    )
    .await?;
    r.commit().await?;
    Ok(input)
}

/// `calls.queue_add`: the people to put on a queue, when they are due, and a note for the caller.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddInput {
    pub queue: String,
    pub person_ids: Vec<PersonId>,
    /// When the items are due (a callback's time); now when left out.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Skipped {
    pub person_id: PersonId,
    /// `no_such_person`, `person_erased`, `person_merged` or `already_queued`.
    pub reason: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct AddOut {
    pub added: Vec<QueueItem>,
    pub skipped: Vec<Skipped>,
}

/// Puts people on a queue (at most 200 a call). A person who is unknown, erased or merged, or who
/// already has an open item on the queue, is skipped and named with the reason; whether a person
/// may be called at all is the fence's to say when the call is placed. Writes `calls.queue_added`
/// (the queue and the counts). Needs `calls.work`.
pub async fn queue_add(deps: &Deps, ctx: &Ctx, input: AddInput) -> Result<AddOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    if input.person_ids.is_empty() || input.person_ids.len() > MAX_ADD {
        return Err(invalid("person_ids", "name 1 to 200 people"));
    }
    let note = item_note(input.note.as_deref()).map_err(desk_refused)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let policy = r.calls().policy().await?;
    let queue = policy
        .desk
        .queue(&input.queue)
        .ok_or_else(|| desk_invalid("queue", "unknown_queue"))?
        .clone();
    let mut out = AddOut {
        added: vec![],
        skipped: vec![],
    };
    for person_id in input.person_ids {
        let skip = |reason| Skipped { person_id, reason };
        if out
            .added
            .iter()
            .any(|i: &QueueItem| i.person_id == person_id)
        {
            out.skipped.push(skip("already_queued"));
            continue;
        }
        let Some(person) = r.people().get(person_id).await? else {
            out.skipped.push(skip("no_such_person"));
            continue;
        };
        if person.erased_at.is_some() {
            out.skipped.push(skip("person_erased"));
            continue;
        }
        if person.merged_into.is_some() {
            out.skipped.push(skip("person_merged"));
            continue;
        }
        if r.calls().queue_has_open(&queue.key, person_id).await? {
            out.skipped.push(skip("already_queued"));
            continue;
        }
        let item = QueueItem {
            id: QueueItemId(deps.ids.uuid()),
            workspace_id: ctx.workspace_id,
            queue: queue.key.clone(),
            person_id,
            state: ItemState::Waiting,
            due_at: input.due_at.unwrap_or(ctx.now),
            priority: queue.priority,
            attempts: 0,
            note: note.clone(),
            taken_by: None,
            taken_until: None,
            last_call: None,
            closed_reason: None,
            assigned_to: None,
            created_at: ctx.now,
        };
        r.calls().queue_put(item.clone(), ctx.now).await?;
        out.added.push(item);
    }
    ledger(
        r.as_mut(),
        ctx,
        "calls.queue_added",
        ctx.workspace_id,
        json!({ "queue": queue.key, "added": out.added.len(), "skipped": out.skipped.len() }),
    )
    .await?;
    r.commit().await?;
    Ok(out)
}

/// `calls.queue_items`: which items to list.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemsQuery {
    #[serde(default)]
    pub queue: Option<String>,
    #[serde(default)]
    pub state: Option<ItemState>,
    #[serde(default)]
    pub limit: Option<u32>,
}

/// An item with its person's name (absent once the person is gone).
#[derive(Clone, Debug, Serialize)]
pub struct ItemRow {
    #[serde(flatten)]
    pub item: QueueItem,
    pub person_name: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ItemsOut {
    /// Per queue: due now, waiting for later, taken, done, dropped.
    pub counts: Vec<QueueCount>,
    /// The soonest due first.
    pub items: Vec<ItemRow>,
}

/// The queues' counts and their items (of one queue or state when named; at most 200, 50 when
/// left out). Needs `calls.work`.
pub async fn queue_items(deps: &Deps, ctx: &Ctx, query: ItemsQuery) -> Result<ItemsOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let counts = r.calls().queue_counts(ctx.now).await?;
    let items = r
        .calls()
        .queue_list(
            query.queue.as_deref(),
            query.state,
            query.limit.unwrap_or(50).clamp(1, MAX_CALL_PAGE),
        )
        .await?;
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        let person_name = r
            .people()
            .get(item.person_id)
            .await?
            .filter(|p| p.erased_at.is_none())
            .map(|p| p.display_name);
        rows.push(ItemRow { item, person_name });
    }
    Ok(ItemsOut {
        counts,
        items: rows,
    })
}

/// `calls.next`: the queue to take from; every queue the worker fits when left out.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NextInput {
    #[serde(default)]
    pub queue: Option<String>,
    /// How long to wait for a call or an item when there is none, in seconds (at most 25; 0 or
    /// left out answers at once).
    #[serde(default)]
    pub wait_s: Option<u32>,
}

/// The next item with what its call needs: the queue, its scenario, who the person is and how the
/// last calls to them went. `item` is `null` when nothing is due.
#[derive(Clone, Debug, Serialize)]
pub struct NextOut {
    /// A call that came in and is the caller's to hold right now (an agent on duty): it is
    /// handed before any item, until it ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call: Option<Value>,
    pub item: Option<QueueItem>,
    pub queue: Option<Queue>,
    pub scenario: Option<Scenario>,
    /// `{id, name, company, phone}` (the number masked).
    pub person: Option<Value>,
    /// The person's last calls, newest first: `{id, started_at, outcome, result, topic, summary}`.
    pub history: Vec<Value>,
    /// What the reviews of the caller's own latest calls told them, newest first (at most three).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub coaching: Vec<super::review::Coaching>,
}

/// Hands the caller the next due item of the live queues their skills fit (of `queue` alone when
/// named): the highest priority first, then the soonest due. The item is theirs for 15 minutes
/// (`taken_until`); placing its call (`calls.place` with `queue_item`) keeps it until the call's
/// outcome settles it, and an item left untouched returns to the queue. A worker on a break or
/// offline is handed nothing (`CONFLICT`, `worker_not_available`); a queue the worker's skills do
/// not fit is `CONFLICT` `skill_missing`. Nothing is dialled here. An agent on duty is first
/// handed the live call that came in for it (`call`; it then listens and speaks on it as on a
/// call it placed), and with `wait_s` the answer waits that long for a call or an item. Needs
/// `calls.work`.
pub async fn next(deps: &Deps, ctx: &Ctx, input: NextInput) -> Result<NextOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let wait =
        std::time::Duration::from_secs(u64::from(input.wait_s.unwrap_or(0).min(super::MAX_WAIT_S)));
    let started = tokio::time::Instant::now();
    loop {
        // Watching before reading: a call that rings after the read still wakes the wait.
        let watch = deps
            .bridge_signals
            .watch(super::signal_key(ctx.workspace_id));
        let out = next_now(deps, ctx, &input).await?;
        let waited = started.elapsed();
        if out.call.is_some() || out.item.is_some() || waited >= wait {
            return Ok(out);
        }
        let _ = tokio::time::timeout(FALLBACK_TICK.min(wait - waited), watch).await;
    }
}

/// The live call that came in for the caller's agent connection, as `calls.get` shows a call.
async fn ringing_for(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Option<Value>, AppError> {
    let Some(connection) = ctx.agent_connection_id else {
        return Ok(None);
    };
    Ok(r.calls()
        .live()
        .await?
        .into_iter()
        .filter(|s| {
            s.direction == CallDirection::Inbound && s.agent_connection_id == Some(connection)
        })
        .min_by_key(|s| s.started_at)
        .map(|s| super::view(&s, super::reveals(ctx))))
}

/// [`next`], answered at once.
async fn next_now(deps: &Deps, ctx: &Ctx, input: &NextInput) -> Result<NextOut, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    if let Some(call) = ringing_for(r.as_mut(), ctx).await? {
        return Ok(NextOut {
            call: Some(call),
            item: None,
            queue: None,
            scenario: None,
            person: None,
            history: vec![],
            coaching: vec![],
        });
    }
    let desk = r.calls().policy().await?.desk;
    let worker = own_worker(r.as_mut(), ctx).await?;
    if let Some(reason) = off_duty(&desk, &worker, ctx.now)? {
        return Err(conflict(reason));
    }
    // Asking for work is being on duty: the worker is kept from its first ask, so a call that
    // comes in finds it.
    if r.calls().worker(&worker.key).await?.is_none() {
        r.calls().worker_put(worker.clone(), ctx.now).await?;
    }
    let queues: Vec<&Queue> = match &input.queue {
        Some(key) => {
            let queue = desk
                .queue(key)
                .ok_or_else(|| desk_invalid("queue", "unknown_queue"))?;
            if !queue.active {
                return Err(conflict("queue_paused"));
            }
            if !worker.fits(queue) {
                return Err(conflict("skill_missing"));
            }
            vec![queue]
        }
        None => desk
            .queues
            .iter()
            .filter(|q| q.active && worker.fits(q))
            .collect(),
    };
    let keys: Vec<String> = queues.iter().map(|q| q.key.clone()).collect();
    let nothing = NextOut {
        call: None,
        item: None,
        queue: None,
        scenario: None,
        person: None,
        history: vec![],
        coaching: vec![],
    };
    if keys.is_empty() {
        r.commit().await?;
        return Ok(nothing);
    }
    // A person gone since they were queued closes the item and the next one is looked at.
    for _ in 0..20 {
        let Some(mut item) = r.calls().queue_next(&keys, &worker.key, ctx.now).await? else {
            r.commit().await?;
            return Ok(nothing);
        };
        let person = r
            .people()
            .get(item.person_id)
            .await?
            .filter(|p| p.erased_at.is_none() && p.merged_into.is_none());
        let Some(person) = person else {
            item.close(ItemState::Dropped, "person_gone");
            r.calls().queue_put(item, ctx.now).await?;
            continue;
        };
        item.take(&worker.key, ctx.now);
        r.calls().queue_put(item.clone(), ctx.now).await?;
        r.calls().worker_put(worker.clone(), ctx.now).await?;
        let phone = r
            .identities()
            .list(person.id)
            .await?
            .into_iter()
            .find(|i| i.channel == IdentityChannel::Phone)
            .map(|i| mask_e164(&i.value_normalized));
        let history = r
            .calls()
            .list(CallFilter {
                person_id: Some(person.id),
                limit: 5,
                ..CallFilter::default()
            })
            .await?
            .iter()
            .map(history_row)
            .collect();
        let queue = queues
            .iter()
            .find(|q| q.key == item.queue)
            .copied()
            .cloned();
        let scenario = queue
            .as_ref()
            .and_then(|q| q.scenario.as_deref())
            .and_then(|key| desk.scenario(key))
            .cloned();
        let coaching = super::review::coaching(r.as_mut(), ctx, &worker.key).await?;
        r.commit().await?;
        return Ok(NextOut {
            call: None,
            item: Some(item),
            queue,
            scenario,
            person: Some(json!({
                "id": person.id,
                "name": person.display_name,
                "company": person.company,
                "phone": phone,
            })),
            history,
            coaching,
        });
    }
    r.commit().await?;
    Ok(nothing)
}

/// How many items [`next`] could hand the calling agent now, and the queues they are on; nothing
/// is taken and nobody is put on duty. Only what a call could be placed for: a queue whose own
/// line is none of `bridges` is left out (a rep's line, or a bridge that cannot dial now), and a
/// bridge counts while it is within its hours and has a line free for this agent. None while the
/// spending on calls is stopped or no strategy is approved: every call would be refused.
pub(crate) async fn due_for(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    bridges: &[&Capability],
) -> Result<(u32, Vec<String>), AppError> {
    let desk = r.calls().policy().await?.desk;
    if desk.queues.is_empty()
        || r.studio_control().spend_stop().await?.stops("calls")
        || r.strategy().current_approved().await?.is_none()
    {
        return Ok((0, vec![]));
    }
    // Read without the lock a taking holds: this only looks.
    let (key, kind) = own_key(ctx)?;
    let known = r.calls().workers().await?;
    let worker = known
        .into_iter()
        .find(|w| w.key == key)
        .unwrap_or_else(|| new_worker(key, kind, ctx.now));
    if off_duty(&desk, &worker, ctx.now)?.is_some() {
        return Ok((0, vec![]));
    }
    let mut free = Vec::new();
    for bridge in bridges {
        if super::within_hours(bridge, ctx.now)?
            && !super::agent_line_busy(r, bridge, ctx.agent_connection_id, None).await?
        {
            free.push(bridge.id);
        }
    }
    if free.is_empty() {
        return Ok((0, vec![]));
    }
    let mut count = 0;
    let mut queues = Vec::new();
    for q in &desk.queues {
        if !q.active || !worker.fits(q) || q.line.is_some_and(|l| !free.contains(&l)) {
            continue;
        }
        let mut here = 0;
        for state in [ItemState::Waiting, ItemState::Taken] {
            let items = r
                .calls()
                .queue_list(Some(&q.key), Some(state), MAX_CALL_PAGE)
                .await?;
            here += items
                .iter()
                .filter(|i| i.is_due(ctx.now) && i.is_for(&worker.key))
                .count() as u32;
        }
        if here > 0 {
            count += here;
            queues.push(q.key.clone());
        }
    }
    Ok((count, queues))
}

/// Why `worker` is handed no work at `now`: on a break or offline, or outside its shift.
fn off_duty(
    desk: &Desk,
    worker: &Worker,
    now: OffsetDateTime,
) -> Result<Option<&'static str>, AppError> {
    if matches!(worker.state, WorkerState::Break | WorkerState::Offline) {
        return Ok(Some("worker_not_available"));
    }
    if worker.hours.is_empty() {
        return Ok(None);
    }
    let zone = super::inbound::zone(&desk.inbound.tz)?;
    let on_shift = worker.on_shift(&super::inbound::local(zone, now)?);
    Ok((!on_shift).then_some("outside_shift"))
}

fn history_row(call: &CallSession) -> Value {
    json!({
        "id": call.id,
        "started_at": call.started_at.format(&time::format_description::well_known::Rfc3339).ok(),
        "outcome": call.outcome,
        "result": call.result,
        "topic": call.topic,
        "summary": call.summary,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseAction {
    /// Back to the queue, due at `due_at` (now when left out).
    Requeue,
    /// Closed without a call being owed.
    Drop,
    /// Closed as dealt with.
    Done,
    /// Back to the queue for `worker` alone, due at `due_at` (now when left out).
    Assign,
}

/// `calls.item_release`: what to do with an item without calling.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseInput {
    pub action: ReleaseAction,
    /// With `assign`: the worker's key.
    #[serde(default)]
    pub worker: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    /// Why (kept as the item's `closed_reason`; `released` when left out).
    #[serde(default)]
    pub reason: Option<String>,
}

/// Puts an open item back, or closes it, without a call: the worker holding it, or anyone holding
/// `calls.manage` (an item another worker holds is `FORBIDDEN` otherwise). A closed item is
/// `CONFLICT` `item_closed`. `assign` hands it to one worker, who alone is handed it from then on:
/// `calls.manage` only (`FORBIDDEN`), `skill_missing` when the queue asks a skill they lack; a
/// requeue makes it anybody's again. Writes `calls.item_released`. Needs `calls.work`.
pub async fn item_release(
    deps: &Deps,
    ctx: &Ctx,
    id: QueueItemId,
    input: ReleaseInput,
) -> Result<QueueItem, AppError> {
    ctx.require(Permission::CallsWork)?;
    let reason = item_note(input.reason.as_deref())
        .map_err(|_| desk_invalid("reason", "bad_text"))?
        .unwrap_or_else(|| "released".into());
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut item = r
        .calls()
        .queue_lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such queue item"))?;
    if !item.state.is_open() {
        return Err(conflict("item_closed"));
    }
    let own = worker_key(&ctx.actor).map(|(key, _)| key);
    let held_by_other = item.state == ItemState::Taken
        && !item.is_due(ctx.now)
        && item.taken_by.is_some()
        && item.taken_by != own;
    if held_by_other && !ctx.permissions.contains(&Permission::CallsManage) {
        return Err(AppError::forbidden("another worker holds this item"));
    }
    match input.action {
        ReleaseAction::Requeue => {
            item.requeue(input.due_at.unwrap_or(ctx.now));
            item.assigned_to = None;
        }
        ReleaseAction::Assign => {
            ctx.require(Permission::CallsManage)?;
            let key = input
                .worker
                .as_deref()
                .ok_or_else(|| desk_invalid("worker", "required"))?;
            let worker = r
                .calls()
                .worker(key)
                .await?
                .ok_or_else(|| AppError::not_found("no such worker"))?;
            let desk = r.calls().policy().await?.desk;
            let queue = desk
                .queue(&item.queue)
                .ok_or_else(|| conflict("queue_removed"))?;
            if !worker.fits(queue) {
                return Err(conflict("skill_missing"));
            }
            item.assign(key, input.due_at.unwrap_or(ctx.now));
        }
        ReleaseAction::Drop => item.close(ItemState::Dropped, &reason),
        ReleaseAction::Done => item.close(ItemState::Done, &reason),
    }
    r.calls().queue_put(item.clone(), ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.item_released",
        ctx.workspace_id,
        json!({ "item": item.id, "queue": item.queue, "state": item.state }),
    )
    .await?;
    r.commit().await?;
    Ok(item)
}

// ---------------------------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------------------------

/// `calls.worker_set`: a worker's state, skills and extension; the caller's own when `worker` is
/// left out.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerInput {
    #[serde(default)]
    pub worker: Option<String>,
    /// `available`, `break` or `offline` (`on_call` is the calls' to set).
    #[serde(default)]
    pub state: Option<WorkerState>,
    #[serde(default)]
    pub skills: Option<Vec<String>>,
    #[serde(default)]
    pub extension: Option<String>,
    /// The shift; an empty list is always on duty.
    #[serde(default)]
    pub hours: Option<Vec<OpenHours>>,
}

/// Sets a worker's state (available, on a break, offline), PBX extension, skills or shift. A
/// worker sets their own state and extension; skills, shifts, and another worker's record, are for `calls.manage`
/// (`FORBIDDEN` otherwise): skills decide which queues a worker is handed. Writes
/// `calls.worker_set`. Returns the worker. Needs `calls.work`.
pub async fn worker_set(deps: &Deps, ctx: &Ctx, input: WorkerInput) -> Result<Worker, AppError> {
    ctx.require(Permission::CallsWork)?;
    let manages = ctx.permissions.contains(&Permission::CallsManage);
    let own = worker_key(&ctx.actor).map(|(key, _)| key);
    let other = input.worker.is_some() && input.worker != own;
    if (other || input.skills.is_some() || input.hours.is_some()) && !manages {
        return Err(AppError::forbidden(
            "skills, shifts and other workers are set with calls.manage",
        ));
    }
    if input.state == Some(WorkerState::OnCall) {
        return Err(desk_invalid("state", "set_by_calls"));
    }
    if let Some(skills) = &input.skills {
        check_skills(skills).map_err(desk_refused)?;
    }
    if let Some(hours) = &input.hours {
        check_hours(hours, "hours").map_err(desk_refused)?;
    }
    if input
        .extension
        .as_deref()
        .is_some_and(|e| e.is_empty() || e.len() > 16 || !e.chars().all(|c| c.is_ascii_digit()))
    {
        return Err(desk_invalid("extension", "bad_extension"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut worker = match (&input.worker, other) {
        (Some(key), true) => r
            .calls()
            .worker(key)
            .await?
            .ok_or_else(|| AppError::not_found("no such worker"))?,
        _ => own_worker(r.as_mut(), ctx).await?,
    };
    if let Some(state) = input.state {
        worker.set_state(state, ctx.now);
    }
    if let Some(skills) = input.skills {
        worker.skills = skills;
    }
    if let Some(extension) = input.extension {
        worker.extension = Some(extension);
    }
    if let Some(hours) = input.hours {
        worker.hours = hours;
    }
    r.calls().worker_put(worker.clone(), ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.worker_set",
        ctx.workspace_id,
        json!({ "worker": worker.key, "state": worker.state, "skills": worker.skills.len() }),
    )
    .await?;
    r.commit().await?;
    Ok(shown(worker))
}

/// A worker as an output shows it: its time by day is the measures' to read.
fn shown(mut worker: Worker) -> Worker {
    worker.days.clear();
    worker
}

/// A worker with the name of the member or the agent connection it is.
#[derive(Clone, Debug, Serialize)]
pub struct WorkerRow {
    #[serde(flatten)]
    pub worker: Worker,
    pub name: Option<String>,
    /// Whether it is the caller's own record.
    pub own: bool,
}

/// The workspace's call workers with their names, states and skills. Needs `calls.work`.
pub async fn workers_list(deps: &Deps, ctx: &Ctx) -> Result<Vec<WorkerRow>, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    named_workers(r.as_mut(), ctx).await
}

/// See [`workers_list`].
pub(super) async fn named_workers(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
) -> Result<Vec<WorkerRow>, AppError> {
    let workers = r.calls().workers().await?;
    let members = r.memberships().list().await?;
    let agents = r.agent_connections().list().await?;
    let own = worker_key(&ctx.actor).map(|(key, _)| key);
    Ok(workers
        .into_iter()
        .map(|worker| {
            let name = match worker.kind {
                WorkerKind::Human => members
                    .iter()
                    .find(|m| m.user_id.is_some_and(|u| format!("user:{u}") == worker.key))
                    .and_then(|m| m.display_name.clone()),
                WorkerKind::Agent => agents
                    .iter()
                    .find(|a| format!("agent:{}", a.id) == worker.key)
                    .map(|a| a.client_name.clone()),
            };
            WorkerRow {
                own: own.as_deref() == Some(worker.key.as_str()),
                worker: shown(worker),
                name,
            }
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------
// What `calls.place` and `calls.end` do with an item
// ---------------------------------------------------------------------------------------------

/// `calls.place` with `queue_item`: the item must be the caller's (`CONFLICT` `item_not_taken`),
/// the call's purpose the queue's (`VALIDATION` `queue_purpose`) and its person the item's
/// (`VALIDATION` `queue_person`). The input takes the item's person and, when it names none, the
/// queue's scenario.
pub(super) async fn claim(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    input: &mut PlaceInput,
) -> Result<(), AppError> {
    let Some(id) = input.queue_item else {
        return Ok(());
    };
    let item = r
        .calls()
        .queue_lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such queue item"))?;
    let own = worker_key(&ctx.actor).map(|(key, _)| key);
    if item.state != ItemState::Taken || item.taken_by != own || item.is_due(ctx.now) {
        return Err(conflict("item_not_taken"));
    }
    let desk = r.calls().policy().await?.desk;
    let queue = desk
        .queue(&item.queue)
        .ok_or_else(|| conflict("queue_removed"))?;
    if queue.purpose != input.purpose {
        return Err(desk_invalid("purpose", "queue_purpose"));
    }
    if input.phone.is_some() || input.person_id.is_some_and(|p| p != item.person_id) {
        return Err(desk_invalid("person_id", "queue_person"));
    }
    input.person_id = Some(item.person_id);
    if input.scenario.is_none() {
        input.scenario = queue.scenario.clone();
    }
    if input.capability_id.is_none() {
        input.capability_id = own_line(r, queue.line, input.mode).await?;
    }
    Ok(())
}

/// The queue's own line for a call of `mode`, while it still carries one.
async fn own_line(
    r: &mut dyn TenantRepos,
    line: Option<CapabilityId>,
    mode: super::PlaceMode,
) -> Result<Option<CapabilityId>, AppError> {
    let kinds: &[&str] = match mode {
        super::PlaceMode::Agent => &[super::VOICE_BRIDGE_KIND],
        super::PlaceMode::Human => REP_LINES,
    };
    let Some(line) = line else { return Ok(None) };
    Ok(r.capabilities()
        .find(line)
        .await?
        .filter(|c| kinds.contains(&c.kind_key.as_str()) && c.status != StoredStatus::Retired)
        .map(|c| c.id))
}

/// `calls.check` with `queue_item`: the item's person, and the line its call would take.
pub(super) async fn target(
    r: &mut dyn TenantRepos,
    input: &mut super::CheckInput,
) -> Result<(), AppError> {
    let Some(id) = input.queue_item else {
        return Ok(());
    };
    let item = r
        .calls()
        .queue_lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such queue item"))?;
    if input.phone.is_some() || input.person_id.is_some_and(|p| p != item.person_id) {
        return Err(desk_invalid("person_id", "queue_person"));
    }
    input.person_id = Some(item.person_id);
    if input.capability_id.is_none() {
        let desk = r.calls().policy().await?.desk;
        let line = desk.queue(&item.queue).and_then(|q| q.line);
        input.capability_id =
            own_line(r, line, input.mode.unwrap_or(super::PlaceMode::Human)).await?;
    }
    Ok(())
}

/// The fence refused the item's call: the item waits or closes by the refusal
/// (`QueueItem::after_refusal`).
pub(super) async fn refused(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: QueueItemId,
    reason: RefusalReason,
) -> Result<(), AppError> {
    if let Some(mut item) = r.calls().queue_lock(id).await? {
        item.after_refusal(reason, ctx.now);
        r.calls().queue_put(item, ctx.now).await?;
    }
    Ok(())
}

/// The item's call has its session: the worker keeps the item until the call's outcome.
pub(super) async fn called(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: QueueItemId,
    call: CallId,
) -> Result<(), AppError> {
    if let Some(mut item) = r.calls().queue_lock(id).await? {
        item.called(call, ctx.now);
        r.calls().queue_put(item, ctx.now).await?;
    }
    Ok(())
}

/// The item's call could not be dialled (the provider failed): the item waits an hour, the
/// attempt not counted.
pub(super) async fn undialled(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: QueueItemId,
) -> Result<(), AppError> {
    if let Some(mut item) = r.calls().queue_lock(id).await?
        && item.state.is_open()
    {
        item.requeue(ctx.now + time::Duration::minutes(REFUSED_RETRY_MINUTES));
        r.calls().queue_put(item, ctx.now).await?;
    }
    Ok(())
}

/// The caller's worker record, when there is one, moves to `state`.
pub(super) async fn worker_state(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    state: WorkerState,
) -> Result<(), AppError> {
    let Some((key, _)) = worker_key(&ctx.actor) else {
        return Ok(());
    };
    if let Some(mut worker) = r.calls().worker(&key).await? {
        // A break or an offline worker chose that state; a call's end does not undo it.
        if state == WorkerState::Available && worker.state != WorkerState::OnCall {
            return Ok(());
        }
        worker.set_state(state, ctx.now);
        r.calls().worker_put(worker, ctx.now).await?;
    }
    Ok(())
}

/// The call's outcome settles its item by the queue's retry rule (`QueueItem::after_call`); the
/// follow-up's time is when a requested callback is due. An item whose queue is gone is closed.
pub(super) async fn settled(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    session: &CallSession,
    outcome: CallOutcome,
    callback_at: Option<OffsetDateTime>,
) -> Result<(), AppError> {
    let Some(id) = session.queue_item else {
        return Ok(());
    };
    let Some(mut item) = r.calls().queue_lock(id).await? else {
        return Ok(());
    };
    if !item.state.is_open() {
        return Ok(());
    }
    let desk = r.calls().policy().await?.desk;
    match desk.queue(&item.queue) {
        Some(queue) => item.after_call(queue, outcome, callback_at, ctx.now),
        None => item.close(ItemState::Done, "queue_removed"),
    }
    r.calls().queue_put(item, ctx.now).await
}

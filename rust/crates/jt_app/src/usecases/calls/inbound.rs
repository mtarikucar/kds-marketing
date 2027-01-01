//! The calls that come in (`jt_calls::Inbound`): the workspace's rules for them, the one question
//! any line may ask about a call it holds ([`inbound_route`]: where does this call go?), and the record
//! of what was answered. Jeeta answers no call itself: the line (a PBX's menu function, a bridge,
//! an agent) asks and carries the answer out. A caller who reaches nobody is put on the
//! workspace's missed-call queue, to be called back like any other item of a queue.

use jt_calls::{
    Arrival, CallCommandId, CallDirection, CallId, CallMode, CallPlan, CallPurpose, CallSession,
    CallState, Command, Decision, EndCause, Inbound, InboundCall, ItemState, QueueItem,
    QueueItemId, Reason, RecordingState, Scenario, TurnClock, WorkerState, decide_inbound,
    local_moment, mask_e164,
};
use jt_capability::Capability;
use jt_inbox::{Channel, IdentityChannel, PersonId, Source, normalise};
use jt_tenancy::{AgentConnectionId, Permission};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

use super::{desk_invalid, desk_refused, ledger, pbx_policy_of};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::calls::MAX_CALL_PAGE;
use crate::usecases::inbox::people;
use crate::usecases::{Deps, invalid};

/// The zone the rules name, as the clock knows it.
pub(super) fn zone(name: &str) -> Result<chrono_tz::Tz, AppError> {
    name.parse()
        .map_err(|_| desk_invalid("inbound.tz", "unknown_tz"))
}

/// `now` as the rules' zone reads it.
pub(super) fn local(
    tz: chrono_tz::Tz,
    now: OffsetDateTime,
) -> Result<jt_calls::LocalMoment, AppError> {
    use chrono::Offset;
    let utc = chrono::DateTime::from_timestamp(now.unix_timestamp(), 0)
        .ok_or_else(|| AppError::internal("a time outside the calendar"))?;
    let offset = utc.with_timezone(&tz).offset().fix().local_minus_utc();
    Ok(local_moment(now, offset))
}

/// Replaces the workspace's rules for the calls that come in: the hours and the closed days in
/// their own time zone, the numbers not taken, the menu's keys, and where a call goes when the
/// workspace is closed, when no key fits, when the caller is known, and when no worker is
/// available. The zone must be one the clock knows (`VALIDATION`, `unknown_tz`) and the
/// missed-call queue one of the desk's. Writes `calls.inbound_set`. Returns the rules. Needs
/// `calls.manage`.
pub async fn inbound_set(deps: &Deps, ctx: &Ctx, input: Inbound) -> Result<Inbound, AppError> {
    ctx.require(Permission::CallsManage)?;
    zone(&input.tz)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut policy = r.calls().policy().await?;
    policy.desk.inbound = input.clone();
    policy.desk.validate().map_err(desk_refused)?;
    r.calls().set_policy(policy, ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.inbound_set",
        ctx.workspace_id,
        json!({
            "active": input.active,
            "hours": input.hours.len(),
            "holidays": input.holidays.len(),
            "blocked": input.blocked.len(),
            "menu": input.menu.len(),
            "missed_queue": input.missed_queue,
        }),
    )
    .await?;
    r.commit().await?;
    Ok(input)
}

/// `calls.inbound_route`: one call asking where to go.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteInput {
    /// The caller's number as the line has it.
    pub from: String,
    /// The key the caller pressed.
    #[serde(default)]
    pub key: Option<String>,
    /// The line's own id for the call; asking again with it replaces the earlier answer's record.
    #[serde(default)]
    pub call_ref: Option<String>,
    /// Only asks what would happen: nothing is recorded and nobody is queued.
    #[serde(default)]
    pub dry_run: bool,
    /// The moment to ask about (a dry run only); now when left out.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Caller {
    pub id: PersonId,
    pub name: String,
}

/// What a line is told about a call.
#[derive(Clone, Debug, Serialize)]
pub struct RouteOut {
    /// `false`: the workspace keeps no inbound rules in force; the line does what it would do by
    /// itself and nothing else is told.
    pub active: bool,
    #[serde(flatten)]
    pub decision: Option<Decision>,
    /// The decision in one word the line can act on: its own route code, the number, the
    /// worker's extension, or `voicemail`, `callback`, `hang_up`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The caller, when Jeeta has a person for the number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<Caller>,
    /// The item the caller was put on the missed-call queue with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_item: Option<QueueItemId>,
}

/// Where the call goes by the workspace's rules ([`jt_calls::decide_inbound`]). Unless it is a
/// dry run, the answer is recorded (the number masked), and a caller who reaches nobody is put
/// on the missed-call queue when the rules name one (a caller Jeeta did not know becomes a
/// person first). Writes `calls.inbound_routed`. Needs `calls.work`.
pub async fn inbound_route(
    deps: &Deps,
    ctx: &Ctx,
    input: RouteInput,
) -> Result<RouteOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let out = route(deps, ctx, r.as_mut(), input).await?;
    r.commit().await?;
    Ok(out)
}

fn short(text: Option<String>, max: usize, field: &str) -> Result<Option<String>, AppError> {
    let Some(text) = text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > max || text.chars().any(char::is_control) {
        return Err(invalid(field, "too long or not plain text"));
    }
    Ok(Some(text))
}

/// [`inbound_route`] inside the caller's bundle and without the permission check: what a line's
/// own hook asks with.
pub(crate) async fn route(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    input: RouteInput,
) -> Result<RouteOut, AppError> {
    Ok(route_as(deps, ctx, r, input, false).await?.out)
}

/// What [`route_as`] found besides its answer: the caller's number as Jeeta keeps numbers, and
/// the person it belongs to (or became).
struct Routed {
    out: RouteOut,
    from: Option<String>,
    person: Option<PersonId>,
}

/// [`route`], for a call a PBX asks about or (`agent_line`) one that rings on an agent's own
/// line, where a step that reaches no agent reaches nobody.
async fn route_as(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    input: RouteInput,
    agent_line: bool,
) -> Result<Routed, AppError> {
    let key = short(input.key, 1, "key")?;
    let call_ref = short(input.call_ref, 120, "call_ref")?;
    if input.at.is_some() && !input.dry_run {
        return Err(invalid("at", "only a dry run asks about another moment"));
    }
    let policy = r.calls().policy().await?;
    let rules = &policy.desk.inbound;
    if !rules.active {
        return Ok(Routed {
            out: RouteOut {
                active: false,
                decision: None,
                code: None,
                caller: None,
                queue_item: None,
            },
            from: None,
            person: None,
        });
    }
    // A number that does not read as one (withheld, a short code) is still a call to route.
    let from = normalise(IdentityChannel::Phone, &input.from).ok();
    let person = match &from {
        Some(number) => {
            r.people()
                .find_by_identity(IdentityChannel::Phone, number)
                .await?
        }
        None => None,
    };
    let moment = local(zone(&rules.tz)?, input.at.unwrap_or(ctx.now))?;
    let workers = r.calls().workers().await?;
    let decision = decide_inbound(
        rules,
        &Arrival {
            from: from.as_deref(),
            key: key.as_deref(),
            known: person.is_some(),
            local: moment,
            agent_line,
        },
        &workers,
    );
    let mut out = RouteOut {
        active: true,
        code: Some(decision.code().to_owned()),
        caller: person.as_ref().map(|p| Caller {
            id: p.id,
            name: p.display_name.clone(),
        }),
        decision: Some(decision.clone()),
        queue_item: None,
    };
    if input.dry_run {
        return Ok(Routed {
            out,
            from,
            person: person.map(|p| p.id),
        });
    }
    let earlier = match &call_ref {
        Some(reference) => r.calls().inbound_by_ref(reference).await?,
        None => None,
    };
    let mut person_id = person.as_ref().map(|p| p.id);
    let mut queue_item = earlier.as_ref().and_then(|e| e.queue_item);
    let missed = decision.missed()
        || (agent_line && decision.reason != Reason::Blocked && decision.worker.is_none());
    if missed
        && queue_item.is_none()
        && let Some(queue) = rules
            .missed_queue
            .as_deref()
            .and_then(|key| policy.desk.queue(key))
        && let Some(number) = &from
    {
        if person_id.is_none() {
            person_id = new_caller(deps, ctx, r, number).await?;
        }
        if let Some(person) = person_id
            && !r.calls().queue_has_open(&queue.key, person).await?
        {
            let item = QueueItem {
                id: QueueItemId(deps.ids.uuid()),
                workspace_id: ctx.workspace_id,
                queue: queue.key.clone(),
                person_id: person,
                state: ItemState::Waiting,
                due_at: ctx.now,
                priority: queue.priority,
                attempts: 0,
                note: Some(format!("inbound:{}", decision.reason.key())),
                taken_by: None,
                taken_until: None,
                last_call: None,
                closed_reason: None,
                assigned_to: None,
                created_at: ctx.now,
            };
            queue_item = Some(item.id);
            r.calls().queue_put(item, ctx.now).await?;
        }
    }
    let record = InboundCall {
        id: earlier.as_ref().map_or_else(|| deps.ids.uuid(), |e| e.id),
        workspace_id: ctx.workspace_id,
        at: earlier.as_ref().map_or(ctx.now, |e| e.at),
        call_ref,
        person_id,
        from: from.as_deref().map(mask_e164).unwrap_or_default(),
        key,
        reason: decision.reason,
        to: decision.to.clone(),
        worker: decision.worker.clone(),
        queue_item,
        answered: earlier.as_ref().and_then(|e| e.answered),
        answered_at: earlier.and_then(|e| e.answered_at),
    };
    ledger(
        r,
        ctx,
        "calls.inbound_routed",
        record.id,
        json!({
            "reason": decision.reason.key(),
            "to": decision.to.kind(),
            "queued": queue_item.is_some(),
        }),
    )
    .await?;
    r.calls().inbound_put(record).await?;
    out.queue_item = queue_item;
    Ok(Routed {
        out,
        from,
        person: person_id,
    })
}

// ---------------------------------------------------------------------------------------------
// A call that rings on an agent's own line
// ---------------------------------------------------------------------------------------------

/// The worker key of an agent, as its connection.
fn connection_of(worker: &str) -> Option<AgentConnectionId> {
    worker
        .strip_prefix("agent:")
        .and_then(|id| id.parse().ok())
        .map(AgentConnectionId)
}

/// A call rings on voice bridge `bridge`, which knows it as `bridge_call_id`: the rules decide
/// ([`route_as`], recorded like any call that comes in). An available agent takes it: the bridge
/// is told to answer with the workspace's inbound greeting, its transcript notice and the inbound
/// scenario's opening, and the agent finds the call with `calls.next`. With no agent, the caller
/// hears the step's sentence and the line closes. `None` (the bridge then lets the call go
/// unanswered) while the rules are off, for a number not taken, and when there is neither an
/// agent nor a sentence.
pub(crate) async fn rang(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    bridge: &Capability,
    bridge_call_id: &str,
    from: &str,
) -> Result<Option<CallSession>, AppError> {
    let input = RouteInput {
        from: from.to_owned(),
        key: None,
        call_ref: Some(bridge_call_id.to_owned()),
        dry_run: false,
        at: None,
    };
    let routed = route_as(deps, ctx, r, input, true).await?;
    let Some(decision) = routed.out.decision else {
        return Ok(None);
    };
    if decision.reason == Reason::Blocked {
        return Ok(None);
    }
    let policy = super::policy_of(r).await?;
    let scenario = policy
        .desk
        .inbound
        .scenario
        .as_deref()
        .and_then(|key| policy.desk.scenario(key))
        .filter(|s| s.active);
    let closing = policy
        .closing
        .clone()
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| jt_calls::CLOSING.to_owned());
    let language = scenario
        .map(|s| s.language.clone())
        .or_else(|| policy.languages.first().cloned())
        .unwrap_or_else(|| "tr".to_owned());
    let agent = decision.worker.as_deref().and_then(connection_of);
    let opening = policy.inbound_opening(scenario.map(|s| s.opening.as_str()));
    let plan = match agent {
        Some(_) if !opening.is_empty() => {
            let mut plan = match scenario {
                Some(s) => super::plan_from(s, &policy),
                None => CallPlan {
                    opening: String::new(),
                    goal: String::new(),
                    holding: policy.holding_default.clone(),
                    fallback: vec![],
                    closing: String::new(),
                    max_duration_s: policy.max_duration_s,
                    language,
                    disclose_assistant: true,
                    hotwords: vec![],
                },
            };
            plan.opening = opening;
            if plan.closing.trim().is_empty() {
                plan.closing = closing;
            }
            plan.max_duration_s = policy.max_duration(Some(plan.max_duration_s));
            plan
        }
        _ if decision.say.trim().is_empty() => return Ok(None),
        // Nobody takes it: the step's sentence is all the caller hears.
        _ => CallPlan {
            opening: String::new(),
            goal: String::new(),
            holding: policy.holding_default.clone(),
            fallback: vec![],
            closing: decision.say.trim().to_owned(),
            max_duration_s: policy.max_duration(None),
            language,
            disclose_assistant: false,
            hotwords: vec![],
        },
    };
    let taken = !plan.opening.is_empty();
    let business = r.workspace().get().await?.business();
    let script = super::dial_script(&policy, &plan.hotwords, &business);
    let recording = if taken && pbx_policy_of(bridge).recording_allowed && policy.may_record() {
        RecordingState::Pending
    } else {
        RecordingState::Off
    };
    let id = CallId(deps.ids.uuid());
    let session = CallSession {
        id,
        workspace_id: ctx.workspace_id,
        capability_id: bridge.id,
        direction: CallDirection::Inbound,
        purpose: CallPurpose::Service,
        person_id: routed.person,
        journey_id: None,
        mode: CallMode::Agent,
        state: CallState::Ringing,
        plan: Some(plan.clone()),
        counterpart_e164: routed.from.unwrap_or_default(),
        bridge_call_id: Some(bridge_call_id.to_owned()),
        pbx_unique_id: None,
        crm_id: None,
        agent_connection_id: agent.filter(|_| taken),
        placed_by: ctx.actor.clone(),
        started_at: ctx.now,
        answered_at: None,
        ended_at: None,
        wrapped_at: None,
        review: None,
        end_cause: None,
        outcome: None,
        summary: None,
        duration_s: None,
        cost_minor: None,
        recording,
        metrics: Default::default(),
        clock: TurnClock::default(),
        phrases: script.phrases.clone(),
        scenario: scenario.filter(|_| taken).map(Scenario::reference),
        result: None,
        topic: None,
        fields: Default::default(),
        queue_item: None,
        incall: jt_calls::InCall::default(),
    };
    r.calls().insert(session.clone(), ctx.now).await?;
    r.calls()
        .enqueue_commands(
            id,
            vec![(
                CallCommandId(deps.ids.uuid()),
                Command::Answer { plan, script },
            )],
            ctx.now,
        )
        .await?;
    if taken
        && let Some(key) = decision.worker.as_deref()
        && let Some(mut worker) = r.calls().worker(key).await?
    {
        worker.set_state(WorkerState::OnCall, ctx.now);
        r.calls().worker_put(worker, ctx.now).await?;
    }
    ledger(
        r,
        ctx,
        "calls.inbound_taken",
        id,
        json!({
            "call_id": id,
            "by": if taken { "agent" } else { "announcement" },
            "capability_id": bridge.id,
        }),
    )
    .await?;
    Ok(Some(session))
}

/// An agent's call that came in has ended: its agent is free again, its record keeps whether the
/// agent held it, and a caller the agent never served is put on the missed-call queue.
pub(crate) async fn agent_call_ended(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    session: &CallSession,
) -> Result<(), AppError> {
    if let Some(connection) = session.agent_connection_id {
        let key = format!("agent:{}", connection.0);
        if let Some(mut worker) = r.calls().worker(&key).await?
            && worker.state == WorkerState::OnCall
        {
            worker.set_state(WorkerState::Available, ctx.now);
            r.calls().worker_put(worker, ctx.now).await?;
        }
    }
    let Some(call_ref) = session.bridge_call_id.as_deref() else {
        return Ok(());
    };
    let served = session.agent_connection_id.is_some()
        && session.answered_at.is_some()
        && !matches!(
            session.end_cause,
            Some(
                EndCause::AgentTimeout
                    | EndCause::BridgeOffline
                    | EndCause::Failed(_)
                    | EndCause::NoAnswer
                    | EndCause::Announced
            )
        );
    let answered_at = session.answered_at.filter(|_| served);
    match session.person_id {
        Some(person) => ended(deps, ctx, r, person, call_ref, served, answered_at).await,
        None => {
            if let Some(mut call) = r.calls().inbound_by_ref(call_ref).await? {
                call.answered = Some(served);
                call.answered_at = answered_at;
                r.calls().inbound_put(call).await?;
            }
            Ok(())
        }
    }
}

/// The person a caller Jeeta did not know becomes, so they can be called back. `None` when the
/// number may not be kept (an erased person's).
async fn new_caller(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    number: &str,
) -> Result<Option<PersonId>, AppError> {
    let made = people::match_or_create(
        deps,
        ctx,
        r,
        people::CreateInput {
            display_name: String::new(),
            identities: vec![people::IdentityInput {
                channel: IdentityChannel::Phone,
                value: number.to_owned(),
                capability_id: None,
            }],
            source: Source::Channel(Channel::Phone),
        },
        Some(0),
    )
    .await;
    match made {
        Ok(out) => Ok(Some(out.person.id)),
        Err(e) if matches!(e.code, ErrorCode::Conflict | ErrorCode::Validation) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The line said how a call that came in ended: its record, when the line's id names one, keeps
/// whether somebody answered, and when; and an unanswered caller is put on the missed-call queue when the
/// rules name one and they are not on it already.
pub(crate) async fn ended(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    person: PersonId,
    call_ref: &str,
    answered: bool,
    answered_at: Option<OffsetDateTime>,
) -> Result<(), AppError> {
    let policy = r.calls().policy().await?;
    let rules = &policy.desk.inbound;
    if !rules.active {
        return Ok(());
    }
    let mut record = r.calls().inbound_by_ref(call_ref).await?;
    let mut queue_item = record.as_ref().and_then(|c| c.queue_item);
    if !answered
        && queue_item.is_none()
        && let Some(queue) = rules
            .missed_queue
            .as_deref()
            .and_then(|key| policy.desk.queue(key))
        && !r.calls().queue_has_open(&queue.key, person).await?
    {
        let item = QueueItem {
            id: QueueItemId(deps.ids.uuid()),
            workspace_id: ctx.workspace_id,
            queue: queue.key.clone(),
            person_id: person,
            state: ItemState::Waiting,
            due_at: ctx.now,
            priority: queue.priority,
            attempts: 0,
            note: Some("inbound:unanswered".into()),
            taken_by: None,
            taken_until: None,
            last_call: None,
            closed_reason: None,
            assigned_to: None,
            created_at: ctx.now,
        };
        queue_item = Some(item.id);
        r.calls().queue_put(item, ctx.now).await?;
    }
    if let Some(call) = record.as_mut() {
        call.answered = Some(answered);
        call.answered_at = answered_at.filter(|_| answered);
        call.queue_item = queue_item;
        call.person_id.get_or_insert(person);
        r.calls().inbound_put(call.clone()).await?;
    }
    Ok(())
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InboundRow {
    #[serde(flatten)]
    pub call: InboundCall,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_name: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ListOut {
    pub rules: Inbound,
    /// Whether calls are taken right now by the rules' hours and closed days.
    pub open_now: bool,
    pub calls: Vec<InboundRow>,
}

/// The workspace's inbound rules, whether it is open right now, and the calls that came in, the
/// newest first (50 unless `limit` says otherwise, at most 200), each with its person's name.
/// Needs `calls.work`.
pub async fn inbound_list(deps: &Deps, ctx: &Ctx, input: ListInput) -> Result<ListOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let rules = r.calls().policy().await?.desk.inbound;
    let open_now = match rules.tz.parse::<chrono_tz::Tz>() {
        Ok(tz) => rules.open_at(&local(tz, ctx.now)?) == jt_calls::Openness::Open,
        Err(_) => false,
    };
    let limit = input.limit.unwrap_or(50).clamp(1, MAX_CALL_PAGE);
    let mut calls = Vec::new();
    for call in r.calls().inbound_list(limit).await? {
        let person_name = match call.person_id {
            Some(id) => r
                .people()
                .get(id)
                .await?
                .filter(|p| p.erased_at.is_none())
                .map(|p| p.display_name),
            None => None,
        };
        calls.push(InboundRow { call, person_name });
    }
    Ok(ListOut {
        rules,
        open_now,
        calls,
    })
}

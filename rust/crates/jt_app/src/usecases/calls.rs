//! The workspace's phone calls (spec `2026-10-27-agent-voice-calls-design.md`): a rep's
//! click-to-call through the NetGSM PBX (phase V0), an agent-driven call through the workspace's
//! voice bridge (phase V1: [`bridge`] is the bridge's own surface, [`listen`] and [`say`] the
//! agent's turns, [`session`] the timers and the scripted ending), the call log, and the call
//! policy. Every placed call passes the fence of `jt_calls::fence_call` twice: once when the
//! session is created and again, re-reading every fact, in the transaction that dials (review
//! focus 1): for a rep's call the transaction right before the PBX is asked (the provider call
//! itself runs outside any transaction), for an agent's call the one that queues the bridge's
//! `dial`.
//!
//! **The agent's loop.** `calls.place{mode: "agent", plan}` → `calls.listen` → think →
//! `calls.say` → `calls.listen` … → `calls.end` (or `calls.transfer`). The server never composes
//! a sentence: every text the bridge plays is the plan's (opening, holding phrases, fallback
//! lines, closing), the policy's (the workspace's opening and the transcript notice before the
//! plan's opening, the closing of a plan that brings none, the recording announcement) or one the
//! agent passed to `calls.say`. A slow agent hears holding phrases covering for it, a silent or disconnected one
//! its fallback lines and then the closing: the call always ends by script
//! (`jobs::run_call_timers`).
//!
//! Phone numbers never leave unmasked (`jt_calls::mask_e164`): not in outputs, not in ledger
//! payloads; only `calls.get` shows a human holding `calls.manage` the number itself, and the
//! voice bridge ([`bridge`]) is handed the number it dials.

pub mod board;
pub mod bridge;
pub mod inbound;
pub mod incall;
pub mod line;
pub mod listen;
pub mod queue;
pub mod recording;
pub mod review;
pub mod say;
pub mod session;

use std::collections::BTreeSet;

use jt_calls::line::{OWN_PHONE, REP_LINES};
use jt_calls::{
    CallCommandId, CallDirection, CallId, CallMode, CallOutcome, CallPlan, CallPolicy, CallPurpose,
    CallSession, CallState, Command, Desk, DeskError, DialScript, EndCause, FenceInput,
    MAX_SUMMARY_CHARS, OutcomeDef, QueueItemId, RecordingState, RefusalReason,
    RelationshipEvidence, Scenario, Turn, TurnClock, WorkerState, fence_call, mask_e164,
};
use jt_capability::{
    Capability, CapabilityId, EffectiveStatus, StoredStatus, Unit, effective_status,
};
use jt_connector::provider_for_kind;
use jt_inbox::{
    AppointmentState, Channel, Consent, ConsentId, ConsentKind, ConsentSource, EventSource,
    IdentityChannel, Journey, JourneyEventKind, JourneyId, JourneyStatus, Note, NoteId, PersonId,
    Suppression, SuppressionReason, SyncState, Task, TaskId, TaskStatus, effective_consent,
};
use jt_ledger::Actor;
use jt_tenancy::{AgentConnectionId, Permission, WorkspaceId, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use super::capabilities::{append, version_in_force};
use super::connector::{adapter_public, open_credential, pbx_policy_of};
use super::failure::{failure_kind, failure_reason};
use super::{Deps, invalid};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::bridges::SignalKey;
use crate::ports::calls::{CallFilter, MAX_CALL_PAGE};
use crate::ports::{CapabilityFilter, TenantRepos};
use bridge::VOICE_BRIDGE_KIND;

/// The longest a long-poll (`calls.listen`, the voice bridge's commands) waits, in seconds.
pub const MAX_WAIT_S: u32 = 25;
/// The topic of the calls' signals ([`signal_key`]).
const SIGNAL_TOPIC: &str = "calls";

/// The longest extension, in digits.
const MAX_EXTENSION_DIGITS: usize = 16;
/// How far back an appointment or a quote counts as an existing relationship (spec §8.4).
const RELATIONSHIP_DAYS: i64 = 180;
/// How far back an inbound call allows a callback (spec §8.4).
const CALLBACK_DAYS: i64 = 7;
/// The time zone a day's call count is taken in when the capability names none.
const DEFAULT_TZ: &str = "Europe/Istanbul";

/// What the long-polls on workspace `ws`'s calls watch (`calls.listen`, the voice bridge's
/// commands), signalled once a turn or a command they wait for was committed.
fn signal_key(ws: WorkspaceId) -> SignalKey {
    SignalKey {
        workspace_id: ws,
        topic: SIGNAL_TOPIC,
    }
}

// ---------------------------------------------------------------------------------------------
// Inputs and outputs
// ---------------------------------------------------------------------------------------------

/// Who talks on a placed call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceMode {
    Human,
    Agent,
}

/// `calls.place`: whom to call (a person, or a phone number one of them holds), why, and who
/// talks. A rep's call names the rep's PBX extension; an agent's call brings its plan (and no
/// extension).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceInput {
    #[serde(default)]
    pub person_id: Option<PersonId>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub journey_id: Option<JourneyId>,
    pub purpose: CallPurpose,
    pub mode: PlaceMode,
    #[serde(default)]
    pub rep_extension: Option<String>,
    /// Read strictly: a field the plan does not have is refused (``unknown field `plan.<key>` ``).
    #[serde(default, deserialize_with = "strict_plan")]
    pub plan: Option<CallPlan>,
    /// The capability the call goes through: one of the rep lines (`jt_calls::line::REP_LINES`)
    /// for a rep's call, a `voice_bridge` for an agent's; the workspace's own when left out.
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    /// The key of the workspace's scenario the call follows. An agent's call that names one may
    /// leave its plan out: the scenario's opening, goal, closing and language make it.
    #[serde(default)]
    pub scenario: Option<String>,
    /// The queue item this call is for (one the caller took with `calls.next`): the call takes
    /// the item's person and its queue's scenario, and its outcome settles the item.
    #[serde(default)]
    pub queue_item: Option<QueueItemId>,
}

/// The plan as `calls.place` takes it: a field the plan does not have is refused (``unknown field
/// `plan.<key>` ``), though a stored plan reads tolerantly (`CallPlan::FIELDS`).
fn strict_plan<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<CallPlan>, D::Error> {
    let Some(raw) = Option::<Value>::deserialize(d)?.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    if let Some(unknown) = raw
        .as_object()
        .and_then(|o| o.keys().find(|k| !CallPlan::FIELDS.contains(&k.as_str())))
    {
        return Err(serde::de::Error::custom(format!(
            "unknown field `plan.{unknown}`"
        )));
    }
    serde_json::from_value(raw)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

/// A follow-up task `calls.end` opens on the journey.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowUp {
    pub title: String,
    #[serde(with = "time::serde::rfc3339")]
    pub due_at: OffsetDateTime,
}

/// `calls.end`: how the call went, what was said (at most 2000 characters), and a follow-up.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndInput {
    /// One of the built-in outcomes. Left out when `result` names one of the workspace's own.
    #[serde(default)]
    pub outcome: Option<CallOutcome>,
    /// The key of one of the workspace's outcomes; owed once the workspace has a list.
    #[serde(default)]
    pub result: Option<String>,
    /// What the call was about: one of the workspace's topics.
    #[serde(default)]
    pub topic: Option<String>,
    /// What the call brought back, by its scenario's fields.
    #[serde(default)]
    pub fields: Option<serde_json::Map<String, Value>>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub follow_up_task: Option<FollowUp>,
}

/// `calls.outcomes_set`: the workspace's outcome list and its topics, each replaced as a whole
/// when named.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomesInput {
    #[serde(default)]
    pub outcomes: Option<Vec<OutcomeDef>>,
    #[serde(default)]
    pub topics: Option<Vec<String>>,
}

/// `calls.list`: newest first, filtered.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    #[serde(default)]
    pub person_id: Option<PersonId>,
    #[serde(default)]
    pub state: Option<CallState>,
    #[serde(default)]
    pub direction: Option<CallDirection>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub since: Option<OffsetDateTime>,
    #[serde(default)]
    pub limit: Option<u32>,
    /// The last call of the previous page: only older ones than it.
    #[serde(default)]
    pub before: Option<CallId>,
}

/// A call as it is shown: the session with its number masked (`counterpart`), the number itself
/// (`counterpart_e164`) only for a human holding `calls.manage`, and its turns.
#[derive(Clone, Debug, Serialize)]
pub struct CallOut {
    pub call: Value,
    pub turns: Vec<Turn>,
    /// The number to dial, for the person who makes this call from their own phone
    /// (`own_phone`), while it is on. Never for an agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dial: Option<String>,
}

/// `calls.policy_set`'s body: a whole policy, read strictly (an unknown key is refused at any
/// depth, `phrases.filler` included), and the top-level keys it named.
#[derive(Clone, Debug)]
pub struct PolicyInput {
    pub policy: CallPolicy,
    /// The keys the body named; `None` for a policy built in code, which names every key.
    pub given: Option<BTreeSet<String>>,
}

impl From<CallPolicy> for PolicyInput {
    fn from(policy: CallPolicy) -> Self {
        PolicyInput {
            policy,
            given: None,
        }
    }
}

/// The first key of `given`, at any depth, that `known` (the default policy's encoding) lacks,
/// as a dotted path. Only objects are compared: a list or a scalar is its field's type to check.
fn unknown_key(given: &Value, known: &Value, prefix: &str) -> Option<String> {
    let (Some(given), Some(known)) = (given.as_object(), known.as_object()) else {
        return None;
    };
    given.iter().find_map(|(k, v)| {
        let path = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        match known.get(k) {
            None => Some(path),
            Some(inner) => unknown_key(v, inner, &path),
        }
    })
}

impl<'de> Deserialize<'de> for PolicyInput {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(d)?;
        let known =
            serde_json::to_value(CallPolicy::default()).map_err(serde::de::Error::custom)?;
        if let Some(unknown) = unknown_key(&raw, &known, "") {
            return Err(serde::de::Error::custom(format!(
                "unknown field `{unknown}`"
            )));
        }
        let given = raw.as_object().map(|o| o.keys().cloned().collect());
        serde_json::from_value(raw)
            .map(|policy| PolicyInput { policy, given })
            .map_err(serde::de::Error::custom)
    }
}

/// The call as an output shows it (see [`CallOut`]): without its timers' clock and the phrases
/// dialled with it (the turn log's source, about ten sentences a call), with its turns' latency
/// summed up (`latency`: p50/p95 per measure, the transport overhead and the alerts).
fn view(session: &CallSession, reveal: bool) -> Value {
    let mut value = serde_json::to_value(session).unwrap_or_else(|_| json!({}));
    if let Some(fields) = value.as_object_mut() {
        fields.remove("clock");
        fields.remove("phrases");
        fields.remove("counterpart_e164");
        fields.insert(
            "counterpart".into(),
            json!(mask_e164(&session.counterpart_e164)),
        );
        // A rep who gave their own phone in place of an extension keeps the number to themselves.
        if let CallMode::Human { rep_extension } = &session.mode
            && rep_extension.len() >= 10
        {
            fields["mode"]["rep_extension"] = json!(mask_e164(rep_extension));
        }
        fields.insert(
            "latency".into(),
            json!(jt_calls::summarize(
                &session.metrics.traces,
                &session.metrics.agent_latency_ms,
                &session.metrics.agent_replies,
            )),
        );
        if reveal {
            fields.insert("counterpart_e164".into(), json!(session.counterpart_e164));
        }
    }
    value
}

/// A call as `calls.list` shows it: its [`view`], numbers masked, without the turn traces (up to
/// 200 a call), which its `latency` sums up; `calls.get` keeps them.
fn listed(session: &CallSession) -> Value {
    let mut value = view(session, false);
    if let Some(metrics) = value.get_mut("metrics").and_then(Value::as_object_mut) {
        metrics.remove("traces");
    }
    value
}

/// Whether `ctx` may see a call's number: a person (never an agent: MCP outputs stay masked)
/// holding `calls.manage`.
fn reveals(ctx: &Ctx) -> bool {
    matches!(ctx.actor, Actor::Human { .. }) && ctx.permissions.contains(&Permission::CallsManage)
}

/// `CONFLICT` for a refused call, its reason in `details.reason`.
fn refusal(reason: RefusalReason) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: format!("the call is refused: {}", reason.key()),
        details: json!({ "reason": reason.key() }),
    }
}

async fn ledger(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    action: &str,
    id: impl std::fmt::Display,
    payload: Value,
) -> Result<(), AppError> {
    let in_force = version_in_force(r).await?;
    append(r, ctx, action, "call", id, in_force, payload).await
}

// ---------------------------------------------------------------------------------------------
// Policy
// ---------------------------------------------------------------------------------------------

/// The call policy as calls use it: the stored one (the defaults while none is stored) with the
/// workspace's own opening, notice, closing, disclosure and greeting where the owner wrote none
/// (`CallPolicy::with_workspace`, the owner-approved templates with the workspace's name).
pub(crate) async fn policy_of(r: &mut dyn TenantRepos) -> Result<CallPolicy, AppError> {
    let name = r.workspace().get().await?.business();
    Ok(r.calls().policy().await?.with_workspace(&name))
}

/// The workspace's call policy (the defaults while none is stored), with the workspace's own
/// sentences where the owner wrote none (`CallPolicy::with_workspace`): the sentences a call
/// plays, as it plays them. Needs `calls.work`.
pub async fn policy_get(deps: &Deps, ctx: &Ctx) -> Result<CallPolicy, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    policy_of(r.as_mut()).await
}

/// The call policy's texts only a person changes (owner decision 2026-10-29): the owner approved
/// them word for word (the notice is legal text), the fence's disclosure check looks for the
/// disclosure sentence, and the inbound greeting is the outbound opening's twin. An agent reads
/// them.
pub const PERSON_ONLY: [&str; 6] = [
    "opening_outbound",
    "transcript_notice",
    "closing",
    "phrases",
    "disclosure_sentence",
    "greeting_inbound",
];

/// The person-only texts ([`PERSON_ONLY`]) of a policy body, against the stored ones. A text sent
/// exactly as `calls.policy_get` shows it (`shown`, the workspace's templates filled in) keeps the
/// stored value, a person's (`person`) as an agent's: a read sent back changes nothing and freezes
/// no template, so a template the owner left unwritten keeps following the workspace's name. A
/// person's other values are stored as sent (one the body left out takes its default, as every
/// field does). An agent's text left out, or sent as stored, keeps the stored value too, and any
/// other value is `FORBIDDEN` with `details.reason = "person_only"` and `details.field` naming it.
fn keep_person_only(
    policy: &mut CallPolicy,
    stored: &CallPolicy,
    shown: &CallPolicy,
    given: Option<&BTreeSet<String>>,
    person: bool,
) -> Result<(), AppError> {
    fn keep<T: PartialEq + Clone>(
        field: &'static str,
        sent: &mut T,
        stored: &T,
        shown: &T,
        named: bool,
        person: bool,
    ) -> Result<(), AppError> {
        // Sent as shown, by anyone; or an agent's left out or sent as stored: the stored value.
        if (named && sent == shown) || (!person && (!named || sent == stored)) {
            *sent = stored.clone();
            return Ok(());
        }
        // A person's other value (or default) is stored as sent.
        if person {
            return Ok(());
        }
        Err(AppError {
            code: ErrorCode::Forbidden,
            message: format!("only a person changes the call policy's {field}"),
            details: json!({ "reason": "person_only", "field": field }),
        })
    }
    let named = |k: &str| given.is_none_or(|g| g.contains(k));
    keep(
        "opening_outbound",
        &mut policy.opening_outbound,
        &stored.opening_outbound,
        &shown.opening_outbound,
        named("opening_outbound"),
        person,
    )?;
    keep(
        "transcript_notice",
        &mut policy.transcript_notice,
        &stored.transcript_notice,
        &shown.transcript_notice,
        named("transcript_notice"),
        person,
    )?;
    keep(
        "closing",
        &mut policy.closing,
        &stored.closing,
        &shown.closing,
        named("closing"),
        person,
    )?;
    keep(
        "phrases",
        &mut policy.phrases,
        &stored.phrases,
        &shown.phrases,
        named("phrases"),
        person,
    )?;
    keep(
        "disclosure_sentence",
        &mut policy.disclosure_sentence,
        &stored.disclosure_sentence,
        &shown.disclosure_sentence,
        named("disclosure_sentence"),
        person,
    )?;
    keep(
        "greeting_inbound",
        &mut policy.greeting_inbound,
        &stored.greeting_inbound,
        &shown.greeting_inbound,
        named("greeting_inbound"),
        person,
    )
}

/// Replaces the call policy with `input` once it validates (`VALIDATION` naming the field).
/// The approved texts ([`PERSON_ONLY`]) are a person's to change: an agent's body keeps their
/// stored values where it leaves them out or sends them as read, and any other value of one is
/// `FORBIDDEN` (`details.reason = "person_only"`, `details.field` naming it). A text sent exactly
/// as `calls.policy_get` shows it keeps its stored value for a person too, so the panel's save of
/// an untouched template leaves it following the workspace's name. Turning the assistant
/// disclosure off is a person's decision too: an agent asking for it is `FORBIDDEN`.
/// Writes `calls.policy_set` (payload: which fields changed). Returns the stored policy (the
/// workspace's templates not filled in). Needs `calls.manage`.
pub async fn policy_set(
    deps: &Deps,
    ctx: &Ctx,
    input: PolicyInput,
) -> Result<CallPolicy, AppError> {
    ctx.require(Permission::CallsManage)?;
    let PolicyInput { mut policy, given } = input;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let before = r.calls().policy().await?;
    let name = r.workspace().get().await?.business();
    let shown = before.clone().with_workspace(&name);
    let person = matches!(ctx.actor, Actor::Human { .. });
    keep_person_only(&mut policy, &before, &shown, given.as_ref(), person)?;
    // The desk has its own doors (`calls.outcomes_set`, `calls.scenario_set`).
    policy.desk = before.desk.clone();
    policy
        .validate()
        .map_err(|e| invalid(e.field, &format!("{} {}", e.field, e.message)))?;
    if !policy.disclose_assistant
        && before.disclose_assistant
        && !matches!(ctx.actor, Actor::Human { .. })
    {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "only a person turns the assistant disclosure off".into(),
            details: json!({ "reason": "disclosure_human_only" }),
        });
    }
    if policy.business_lines && !before.business_lines && !person {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "only a person lets business lines be called without consent".into(),
            details: json!({ "reason": "person_only", "field": "business_lines" }),
        });
    }
    let (old, new) = (
        serde_json::to_value(&before).unwrap_or_default(),
        serde_json::to_value(&policy).unwrap_or_default(),
    );
    let changed: Vec<&String> = new
        .as_object()
        .map(|n| n.keys().filter(|k| old.get(*k) != n.get(*k)).collect())
        .unwrap_or_default();
    r.calls().set_policy(policy.clone(), ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.policy_set",
        ctx.workspace_id,
        json!({ "fields": changed }),
    )
    .await?;
    r.commit().await?;
    Ok(policy)
}

// ---------------------------------------------------------------------------------------------
// The desk: outcomes, topics, scenarios
// ---------------------------------------------------------------------------------------------

/// A desk rule's refusal: `VALIDATION` with `details.field` (the dotted path) and
/// `details.reason` (a stable key).
fn desk_invalid(field: &str, reason: &str) -> AppError {
    AppError {
        code: ErrorCode::Validation,
        message: format!("{field}: {reason}"),
        details: json!({ "field": field, "reason": reason }),
    }
}

fn desk_refused(e: DeskError) -> AppError {
    desk_invalid(&e.field, e.reason)
}

/// Replaces the workspace's outcome list, its topics, or both (the one left out stays). An
/// outcome a live scenario names cannot be dropped (`VALIDATION`, `unknown_outcome`). Writes
/// `calls.outcomes_set` (the counts). Returns the desk. Needs `calls.manage`.
pub async fn outcomes_set(deps: &Deps, ctx: &Ctx, input: OutcomesInput) -> Result<Desk, AppError> {
    ctx.require(Permission::CallsManage)?;
    if input.outcomes.is_none() && input.topics.is_none() {
        return Err(invalid(
            "outcomes",
            "name the outcomes, the topics, or both",
        ));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut policy = r.calls().policy().await?;
    if let Some(outcomes) = input.outcomes {
        policy.desk.outcomes = outcomes;
    }
    if let Some(topics) = input.topics {
        policy.desk.topics = topics;
    }
    policy.desk.validate().map_err(desk_refused)?;
    r.calls().set_policy(policy.clone(), ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.outcomes_set",
        ctx.workspace_id,
        json!({ "outcomes": policy.desk.outcomes.len(), "topics": policy.desk.topics.len() }),
    )
    .await?;
    r.commit().await?;
    Ok(policy.desk)
}

/// Writes one scenario by its key: a new key enters at version 1, a changed content gets the next
/// version, the same content keeps its version (`active: false` retires it: no new call is placed
/// by it, calls made by it keep it). The version sent is ignored. Writes `calls.scenario_set`
/// (key, version, active). Returns the stored scenario. Needs `calls.manage`.
pub async fn scenario_set(deps: &Deps, ctx: &Ctx, input: Scenario) -> Result<Scenario, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut policy = r.calls().policy().await?;
    let stored = policy.desk.put_scenario(input).map_err(|e| {
        // The path a caller sees is the scenario's own, not its place in the list.
        let field = e
            .field
            .strip_prefix("scenarios.")
            .and_then(|rest| rest.split_once('.'))
            .map_or(e.field.clone(), |(_, tail)| tail.to_owned());
        desk_invalid(&field, e.reason)
    })?;
    r.calls().set_policy(policy, ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.scenario_set",
        ctx.workspace_id,
        json!({ "key": stored.key, "version": stored.version, "active": stored.active }),
    )
    .await?;
    r.commit().await?;
    Ok(stored)
}

/// The scenario `calls.place` named, when it may place this call: known (`unknown_scenario`), not
/// retired (`scenario_retired`), and for this purpose (`scenario_purpose`).
fn scenario_of<'a>(
    policy: &'a CallPolicy,
    input: &PlaceInput,
) -> Result<Option<&'a Scenario>, AppError> {
    let Some(key) = input.scenario.as_deref() else {
        return Ok(None);
    };
    let scenario = policy
        .desk
        .scenario(key)
        .ok_or_else(|| desk_invalid("scenario", "unknown_scenario"))?;
    if !scenario.active {
        return Err(desk_invalid("scenario", "scenario_retired"));
    }
    if scenario.purpose.is_some_and(|p| p != input.purpose) {
        return Err(desk_invalid("scenario", "scenario_purpose"));
    }
    Ok(Some(scenario))
}

/// The plan a scenario makes for an agent's call that brought none: its opening, goal (with the
/// points to cover), closing and language, and the policy's holding phrases and longest call.
fn plan_from(scenario: &Scenario, policy: &CallPolicy) -> CallPlan {
    let mut goal = scenario.goal.clone();
    for point in &scenario.guide {
        if goal.chars().count() + point.chars().count() + 2 > jt_calls::MAX_LINE_CHARS {
            break;
        }
        goal.push_str("; ");
        goal.push_str(point);
    }
    CallPlan {
        opening: scenario.opening.clone(),
        goal,
        holding: policy.holding_default.clone(),
        fallback: vec![],
        closing: scenario.closing.clone(),
        max_duration_s: policy.max_duration_s,
        language: scenario.language.clone(),
        disclose_assistant: true,
        hotwords: vec![],
    }
}

// ---------------------------------------------------------------------------------------------
// The fence's facts
// ---------------------------------------------------------------------------------------------

/// Whether `c`'s working hours allow an operation at `now` (no hours: always).
pub(crate) fn within_hours(c: &Capability, now: OffsetDateTime) -> Result<bool, AppError> {
    match &c.policy.active_hours {
        None => Ok(true),
        Some(h) => super::hours::within(h, now),
    }
}

/// The local day holding `now` in the capability's working-hours time zone (else Istanbul).
pub(crate) fn local_day(c: &Capability, now: OffsetDateTime) -> (OffsetDateTime, OffsetDateTime) {
    let name = c
        .policy
        .active_hours
        .as_ref()
        .map_or(DEFAULT_TZ, |h| h.tz.as_str());
    super::hours::local_day(name, now).unwrap_or((now, now + Duration::days(1)))
}

/// What the fence needs to know about one call, read in the caller's bundle.
struct Facts {
    capability: Capability,
    person_id: PersonId,
    journey_id: Option<JourneyId>,
    e164: String,
    verdict: Result<(), RefusalReason>,
    /// When the policy's gap after the person's latest call is over, while it is not.
    again_at: Option<OffsetDateTime>,
}

/// Who talks on the call the fence decides on: a rep at a PBX extension, or the agent through a
/// voice bridge with its opening, which must disclose the assistant when the policy asks. The
/// opening is the plan's own (`spoken: false`), which the fence reads after the policy's opening
/// lines as the answer will play them, or the whole spoken opening a placed call stores
/// (`spoken: true`), read as it is.
#[derive(Clone, Copy)]
enum Line<'a> {
    Rep {
        extension: &'a str,
    },
    Agent {
        opening: &'a str,
        spoken: bool,
        language: &'a str,
    },
}

/// The workspace's line for the call: the one named (it must be of one of `kinds`), or the only
/// live one. `None` when there is none to use. Several voice bridges and none named is
/// `VALIDATION` naming `capability_id`; of several rep lines the verified one is taken, a
/// provider's before one's own phone, and several of a provider's are `VALIDATION` too: which
/// number the person sees is the caller's to say.
async fn line_capability(
    r: &mut dyn TenantRepos,
    kinds: &[&str],
    named: Option<CapabilityId>,
    now: OffsetDateTime,
) -> Result<Option<Capability>, AppError> {
    if let Some(id) = named {
        let c = r
            .capabilities()
            .find(id)
            .await?
            .ok_or_else(|| AppError::not_found("no such capability"))?;
        if !kinds.contains(&c.kind_key.as_str()) {
            return Err(invalid(
                "capability_id",
                &format!(
                    "this call goes through a capability of kind {}",
                    kinds.join(" or ")
                ),
            ));
        }
        return Ok(Some(c));
    }
    let live: Vec<Capability> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired && kinds.contains(&c.kind_key.as_str()))
        .collect();
    if live.len() > 1 {
        if kinds == [VOICE_BRIDGE_KIND] {
            return Err(invalid(
                "capability_id",
                "the workspace has several voice bridges: name capability_id",
            ));
        }
        let mut usable = line::usable(live, now);
        if usable.len() > 1 && usable[1].kind_key != OWN_PHONE {
            return Err(invalid(
                "capability_id",
                "the workspace has several phone lines: name capability_id",
            ));
        }
        return Ok((!usable.is_empty()).then(|| usable.swap_remove(0)));
    }
    Ok(match <[Capability; 1]>::try_from(live) {
        Ok([only]) => Some(only),
        Err(_) => None,
    })
}

/// The person called: `person_id`, or the person holding `phone`. Neither is `VALIDATION`; an
/// unknown person or number `NOT_FOUND`.
async fn person_of(
    r: &mut dyn TenantRepos,
    person_id: Option<PersonId>,
    phone: Option<&str>,
) -> Result<jt_inbox::Person, AppError> {
    if let Some(id) = person_id {
        return r
            .people()
            .get(id)
            .await?
            .ok_or_else(|| AppError::not_found("no such person"));
    }
    let phone = phone.ok_or_else(|| invalid("person_id", "give person_id or phone"))?;
    let normalized = jt_inbox::normalise(IdentityChannel::Phone, phone)
        .map_err(|_| invalid("phone", "not a phone number"))?;
    r.people()
        .find_by_identity(IdentityChannel::Phone, &normalized)
        .await?
        .ok_or_else(|| AppError::not_found("no person holds this phone number"))
}

/// The most calls a voice bridge carries at once by its registration (`max_calls`), one when it
/// did not say.
fn bridge_lines(bridge: &Capability) -> u64 {
    bridge.connector_public["bridge"]["max_calls"]
        .as_u64()
        .unwrap_or(1)
        .max(1)
}

/// Whether an agent's call through `bridge` finds the line busy: the bridge carries as many live
/// agent calls as it has lines, or `connection` (the agent placing it) already has one on the
/// line (spec §8.7: one live agent call per agent connection). `own` is the session being
/// dialed, which counts for neither.
async fn agent_line_busy(
    r: &mut dyn TenantRepos,
    bridge: &Capability,
    connection: Option<AgentConnectionId>,
    own: Option<CallId>,
) -> Result<bool, AppError> {
    let live: Vec<CallSession> = r
        .calls()
        .live()
        .await?
        .into_iter()
        .filter(|s| s.mode == CallMode::Agent && Some(s.id) != own)
        .collect();
    let on_bridge = live.iter().filter(|s| s.capability_id == bridge.id).count();
    let mine = connection.is_some_and(|c| live.iter().any(|s| s.agent_connection_id == Some(c)));
    Ok(u64::try_from(on_bridge).unwrap_or(u64::MAX) >= bridge_lines(bridge) || mine)
}

/// Gathers the fence's facts for a call to `person_id` (or `phone`) for `purpose` on `line`
/// through `capability` (a rep line, a `voice_bridge` for the agent), and decides.
/// `own` is the session being dialed: it is not counted against the day's cap and does not make
/// its own line busy.
#[allow(clippy::too_many_arguments)]
async fn facts(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    capability: Option<CapabilityId>,
    person_id: Option<PersonId>,
    phone: Option<&str>,
    journey_id: Option<JourneyId>,
    purpose: CallPurpose,
    line: Line<'_>,
    own: Option<CallId>,
) -> Result<Result<Facts, RefusalReason>, AppError> {
    let now = ctx.now;
    let kinds: &[&str] = match line {
        Line::Rep { .. } => REP_LINES,
        Line::Agent { .. } => &[VOICE_BRIDGE_KIND],
    };
    let Some(capability) = line_capability(r, kinds, capability, now).await? else {
        return Ok(Err(RefusalReason::BridgeOffline));
    };
    let person = person_of(r, person_id, phone).await?;
    let identities = r.identities().list(person.id).await?;
    let wanted = phone.and_then(|p| jt_inbox::normalise(IdentityChannel::Phone, p).ok());
    let identity = identities
        .iter()
        .filter(|i| i.active && i.channel == IdentityChannel::Phone)
        .filter(|i| i.value_normalized.starts_with('+'))
        .find(|i| wanted.as_deref().is_none_or(|w| w == i.value_normalized));
    let e164 = identity
        .map(|i| i.value_normalized.clone())
        .unwrap_or_default();
    let consents = r.consents().list(person.id).await?;
    let suppressions = r.suppressions().list(person.id).await?;
    let latest = r.journeys().latest_for(person.id).await?;
    let journey = match journey_id {
        Some(id) => {
            let j = r
                .journeys()
                .get(id)
                .await?
                .ok_or_else(|| AppError::not_found("no such journey"))?;
            if j.person_id != person.id {
                return Err(invalid("journey_id", "the journey is another person's"));
            }
            Some(j)
        }
        None => latest.clone(),
    };
    let mut relationship = RelationshipEvidence {
        won: latest
            .as_ref()
            .is_some_and(|j| j.status == JourneyStatus::Won),
        inbound_call_within_7d: r
            .calls()
            .inbound_since(person.id, now - Duration::days(CALLBACK_DAYS))
            .await?,
        ..RelationshipEvidence::default()
    };
    if let Some(j) = &latest {
        let since = now - Duration::days(RELATIONSHIP_DAYS);
        relationship.recent_appointment_or_quote =
            r.journeys().events(j.id, 200).await?.iter().any(|e| {
                e.at >= since
                    && matches!(
                        e.kind,
                        JourneyEventKind::AppointmentBooked | JourneyEventKind::QuoteSent
                    )
            });
        relationship.open_appointment = r
            .appointments()
            .list(j.id)
            .await?
            .iter()
            .any(|a| a.appointment.state == AppointmentState::Booked);
    }
    let policy = policy_of(r).await?;
    let (from, to) = local_day(&capability, now);
    let calls_today = r
        .calls()
        .count_started(capability.id, from, to, own)
        .await?;
    // One's own phone costs the workspace nothing, and rings nothing of its own first.
    let own_phone = capability.kind_key == OWN_PHONE;
    let (remaining, per_minute) = if own_phone {
        (None, 0)
    } else {
        budget_left(r, &capability, &policy, now).await?
    };
    let (busy, disclosure_present) = match line {
        Line::Rep { extension } => (
            !own_phone && r.calls().extension_busy(extension, own).await?,
            true,
        ),
        Line::Agent {
            opening, spoken, ..
        } => (
            agent_line_busy(r, &capability, ctx.agent_connection_id, own).await?,
            if spoken {
                policy.discloses(opening)
            } else {
                policy.discloses(&policy.spoken_opening(opening))
            },
        ),
    };
    let language_ok = match line {
        Line::Rep { .. } => true,
        Line::Agent { language, .. } => {
            policy.speaks(language) && bridge_speaks(&capability, language)
        }
    };
    // The calls already placed to the person inside the policy's window (one that never left was
    // never placed, one waiting for approval not yet), newest first.
    let window = now - Duration::days(i64::from(policy.attempt_days.max(1)));
    let earlier: Vec<CallSession> = r
        .calls()
        .list(CallFilter {
            person_id: Some(person.id),
            state: None,
            direction: Some(CallDirection::Outbound),
            since: Some(window),
            before: None,
            limit: MAX_CALL_PAGE,
        })
        .await?
        .into_iter()
        .filter(|s| Some(s.id) != own && s.state != CallState::Planned)
        .filter(|s| !never_left(s))
        .collect();
    let gap = Duration::minutes(i64::from(policy.attempt_gap_minutes));
    let again_at = earlier
        .iter()
        .map(|s| s.started_at + gap)
        .max()
        .filter(|at| *at > now);
    let callee_hours_ok = callee_hours(&policy, &capability, &e164, now);
    let business_basis = policy.business_lines && jt_calls::callee::business_line_allowed(&e164);
    let verdict = fence_call(&FenceInput {
        purpose,
        workspace_active: r.workspace().get().await?.status == WorkspaceStatus::Active,
        strategy_approved: r.strategy().current_approved().await?.is_some(),
        bridge_online: effective_status(&capability, now) == EffectiveStatus::Verified,
        bridge_busy: busy,
        person_erased: person.erased_at.is_some(),
        person_merged: person.merged_into.is_some(),
        has_phone_identity: !e164.is_empty(),
        consents: &consents,
        suppressions: &suppressions,
        latest_journey_status: latest.as_ref().map(|j| j.status),
        relationship,
        hours_ok: within_hours(&capability, now)?,
        calls_today,
        daily_cap: capability.policy.daily_ops_cap,
        budget_remaining_minor: remaining,
        per_minute_minor: per_minute,
        disclosure_present,
        recipient: person.recipient_kind,
        business_basis,
        attempts: u32::try_from(earlier.len()).unwrap_or(u32::MAX),
        attempt_cap: (policy.attempt_cap > 0).then_some(u32::from(policy.attempt_cap)),
        gap_ok: again_at.is_none(),
        callee_hours_ok,
        language_ok,
    });
    Ok(Ok(Facts {
        capability,
        person_id: person.id,
        journey_id: journey.map(|j| j.id),
        e164,
        verdict,
        again_at,
    }))
}

/// Whether `session` ended before anyone was dialled, so the person was not called: the fence
/// refused it, a person declined it, or the PBX turned the rep's call down outright. A failure
/// that leaves it open (no answer from the PBX, a broken connection) counts as a call: the phone
/// may have rung. So does any failure of an agent's call, which can come mid-call.
fn never_left(session: &CallSession) -> bool {
    match &session.end_cause {
        Some(EndCause::Refused(_)) => true,
        Some(EndCause::Failed(line)) => {
            line.starts_with("approval: ")
                || line == jt_calls::NOT_STARTED
                || (matches!(session.mode, CallMode::Human { .. })
                    && session.crm_id.is_none()
                    && matches!(
                        failure_kind(line),
                        "auth" | "permission" | "throttle" | "permanent"
                    ))
        }
        _ => false,
    }
}

/// Whether the voice bridge `bridge` speaks `language`: one that reported its languages
/// (`bridge.languages` of its registration) speaks those; one that did not speaks Turkish, as
/// every bridge built before it reported them does.
fn bridge_speaks(bridge: &Capability, language: &str) -> bool {
    match bridge.connector_public["bridge"]["languages"].as_array() {
        Some(list) => list.iter().any(|l| l.as_str() == Some(language)),
        None => language == "tr",
    }
}

/// Whether `now` is inside the policy's calling hours where the number `e164` is: in every time
/// zone of its calling code (`jt_calls::callee::zones_of`), or, when the code tells none, in the
/// capability's working-hours zone (else the default zone).
fn callee_hours(
    policy: &CallPolicy,
    capability: &Capability,
    e164: &str,
    now: OffsetDateTime,
) -> bool {
    use chrono::Timelike;
    let Some(utc) = chrono::DateTime::from_timestamp(now.unix_timestamp(), 0) else {
        return false;
    };
    let own = [capability
        .policy
        .active_hours
        .as_ref()
        .map_or(DEFAULT_TZ, |h| h.tz.as_str())];
    let known = jt_calls::callee::zones_of(e164);
    let zones: &[&str] = if known.is_empty() { &own } else { known };
    zones.iter().all(|name| {
        let zone: chrono_tz::Tz = name.parse().unwrap_or(chrono_tz::Europe::Istanbul);
        let hour = utc.with_timezone(&zone).hour();
        hour >= u32::from(policy.callee_from) && hour < u32::from(policy.callee_to)
    })
}

/// What the capability's first live budget item has left this period and what one minute takes
/// from it, in its unit: the tariff estimate for a currency item, one for a minutes or count
/// item. Without a linked item, nothing is left and a minute takes the estimate.
async fn budget_left(
    r: &mut dyn TenantRepos,
    capability: &Capability,
    policy: &CallPolicy,
    now: OffsetDateTime,
) -> Result<(Option<i64>, i64), AppError> {
    for id in &capability.budget_item_ids {
        if let Some((item, left)) = super::budget::left_in_period(r, *id, now).await? {
            let minute = match item.unit {
                Unit::Currency(_) => policy.estimated_minor_per_minute,
                Unit::Minutes | Unit::Count(_) => 1,
            };
            return Ok((Some(left), minute));
        }
    }
    Ok((None, policy.estimated_minor_per_minute))
}

// ---------------------------------------------------------------------------------------------
// Place
// ---------------------------------------------------------------------------------------------

/// Whether `ext` is a PBX extension: 1 to 16 digits.
fn extension_is_valid(ext: &str) -> bool {
    !ext.is_empty() && ext.len() <= MAX_EXTENSION_DIGITS && ext.bytes().all(|b| b.is_ascii_digit())
}

fn extension(input: &PlaceInput) -> Result<String, AppError> {
    let ext = input
        .rep_extension
        .as_deref()
        .map(str::trim)
        .ok_or_else(|| {
            invalid(
                "rep_extension",
                "a rep's call names the rep's PBX extension",
            )
        })?;
    if !extension_is_valid(ext) {
        return Err(invalid("rep_extension", "an extension is 1 to 16 digits"));
    }
    Ok(ext.to_owned())
}

/// The `calls.refused` payload of a refusal for `reason` of a call for `purpose` on a line of
/// `mode` (`human`, `agent`), naming the session when one existed.
fn refused_payload(
    reason: RefusalReason,
    purpose: CallPurpose,
    mode: &str,
    call: Option<CallId>,
) -> Value {
    let mut payload = json!({
        "reason": reason.key(),
        "purpose": purpose,
        "mode": mode,
    });
    if let Some(call) = call {
        payload["call_id"] = json!(call);
    }
    payload
}

/// The first fence's verdict on a call not yet made: the facts when it may be made; otherwise
/// `calls.refused` is written and committed, and the refusal returned.
async fn first_fence(
    mut r: Box<dyn TenantRepos>,
    ctx: &Ctx,
    gathered: Result<Facts, RefusalReason>,
    item: Option<QueueItemId>,
    refused: impl Fn(RefusalReason) -> Value,
) -> Result<(Box<dyn TenantRepos>, Facts), AppError> {
    let reason = match gathered {
        Ok(facts) => match facts.verdict {
            Ok(()) => return Ok((r, facts)),
            Err(reason) => reason,
        },
        Err(reason) => reason,
    };
    if let Some(item) = item {
        queue::refused(r.as_mut(), ctx, item, reason).await?;
    }
    ledger(
        r.as_mut(),
        ctx,
        "calls.refused",
        ctx.workspace_id,
        refused(reason),
    )
    .await?;
    r.commit().await?;
    Err(refusal(reason))
}

/// `calls.check`: whom a call would reach, and who would talk.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    #[serde(default)]
    pub person_id: Option<PersonId>,
    #[serde(default)]
    pub phone: Option<String>,
    /// Who talks: `human` when left out.
    #[serde(default)]
    pub mode: Option<PlaceMode>,
    /// The line the call would go through, as `calls.place` takes it.
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    /// The queue item the call would be for, as `calls.place` takes it: its person and its line.
    #[serde(default)]
    pub queue_item: Option<QueueItemId>,
}

/// Whether a call for one purpose would be placed now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PurposeCheck {
    pub purpose: CallPurpose,
    pub open: bool,
    /// The reason `calls.place` would refuse with (`details.reason`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// When the person may be called again, for `attempt_gap`.
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub from: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckOut {
    pub person_id: PersonId,
    pub purposes: Vec<PurposeCheck>,
}

/// What the fence would say of a call now, for every purpose, so it is known before the call is
/// placed: nothing is written and nobody is rung. An agent's call is judged on the person, the
/// line and the policy; its plan's own words and language are the plan's to get right. A person or
/// number nobody holds is `NOT_FOUND`, as when placing. Needs `calls.work`.
pub async fn check(deps: &Deps, ctx: &Ctx, mut input: CheckInput) -> Result<CheckOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    queue::target(r.as_mut(), &mut input).await?;
    let person = person_of(r.as_mut(), input.person_id, input.phone.as_deref()).await?;
    let stopped = super::spending::refuse_if_stopped(r.as_mut(), "calls")
        .await
        .is_err();
    let policy = policy_of(r.as_mut()).await?;
    let agent = input.mode == Some(PlaceMode::Agent);
    let kinds: &[&str] = if agent {
        &[VOICE_BRIDGE_KIND]
    } else {
        REP_LINES
    };
    let line = line_capability(r.as_mut(), kinds, input.capability_id, ctx.now).await?;
    let language = policy
        .languages
        .iter()
        .find(|l| line.as_ref().is_some_and(|c| bridge_speaks(c, l)))
        .or(policy.languages.first())
        .cloned()
        .unwrap_or_default();
    // A person's own phone is theirs to dial.
    let theirs = !agent
        && !matches!(ctx.actor, Actor::Human { .. })
        && line.as_ref().is_some_and(|l| l.kind_key == OWN_PHONE);
    let mut purposes = Vec::new();
    for purpose in [
        CallPurpose::Service,
        CallPurpose::Callback,
        CallPurpose::Commercial,
    ] {
        let talks = if agent {
            Line::Agent {
                opening: &policy.disclosure_sentence,
                spoken: true,
                language: &language,
            }
        } else {
            Line::Rep { extension: "" }
        };
        let gathered = facts(
            r.as_mut(),
            ctx,
            line.as_ref().map(|l| l.id).or(input.capability_id),
            input.person_id,
            input.phone.as_deref(),
            None,
            purpose,
            talks,
            None,
        )
        .await?;
        let (refused, again_at) = match gathered {
            Ok(facts) => (facts.verdict.err(), facts.again_at),
            Err(reason) => (Some(reason), None),
        };
        let reason = if stopped {
            Some("spend_stopped".to_owned())
        } else if theirs {
            Some("person_only".to_owned())
        } else {
            refused.map(|reason| reason.key().to_owned())
        };
        purposes.push(PurposeCheck {
            purpose,
            open: reason.is_none(),
            from: again_at
                .filter(|_| refused == Some(RefusalReason::AttemptGap) && !stopped && !theirs),
            reason,
        });
    }
    Ok(CheckOut {
        person_id: person.id,
        purposes,
    })
}

/// Places a call (see the module docs).
///
/// A rep's call (`mode: "human"`) rings the rep's extension or own phone, then the person, through
/// the workspace's verified line; on an `own_phone` line nothing rings: the person who placed it
/// dials the number answered in [`CallOut::dial`] and writes how it went. A provider failure ends the session `failed` with the
/// failure line and writes `calls.failed`; success keeps the PBX's correlation id (`crm_id`).
///
/// An agent's call (`mode: "agent"`) brings its plan (`VALIDATION` naming the plan's field when a
/// sentence, a count or the duration is out of bounds) and no extension, and goes through the
/// workspace's voice bridge: verified (a heartbeat within the minute), with a free line (it
/// carries fewer agent calls than its `max_calls`, and the agent placing it has none on the line:
/// else `bridge_busy`), its spoken opening containing the policy's disclosure sentence while the
/// policy asks for one (`disclosure_missing`; the plan's `disclose_assistant` is forced on with
/// it). The spoken opening is what the answer plays, as one text: the policy's `opening_outbound`
/// and `transcript_notice`, then the plan's opening; the session's plan keeps it as its opening. A
/// plan that brings no closing takes the policy's (`VALIDATION` naming `plan.closing` when the
/// policy has none either). The session's bridge call id is its own id; the transaction that
/// passes the second fence queues the bridge's `dial` (the number and the plan, for the bridge to
/// pre-synthesise). Recording is
/// asked for only when the bridge's capability allows it (`recording_allowed`) and the policy has
/// an announcement to play first.
///
/// The fence runs when the session is created and again, every fact read afresh, right before
/// dialing; a refusal is `CONFLICT` with the stable reason in `details.reason`, and writes
/// `calls.refused` once (payload: reason, purpose, mode, and the call when a session existed).
/// A dialed call writes `calls.placed` (call, purpose, mode, capability). Needs `calls.work`; the
/// catalog marks it SPEND.
pub async fn place(deps: &Deps, ctx: &Ctx, mut input: PlaceInput) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    if input.queue_item.is_some() {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        queue::claim(r.as_mut(), ctx, &mut input).await?;
    }
    if input.mode == PlaceMode::Agent {
        return place_agent(deps, ctx, input).await;
    }
    if input.plan.is_some() {
        return Err(invalid("plan", "a rep's call has no plan"));
    }
    let refused = |reason: RefusalReason, call: Option<CallId>| {
        refused_payload(reason, input.purpose, "human", call)
    };

    // 1. The first fence, and the session.
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    super::spending::refuse_if_stopped(r.as_mut(), "calls").await?;
    let scenario = {
        let policy = r.calls().policy().await?;
        scenario_of(&policy, &input)?.map(Scenario::reference)
    };
    let line = line_capability(r.as_mut(), REP_LINES, input.capability_id, ctx.now).await?;
    // A call from one's own phone rings no extension first: the person dials it.
    let ext = if line.as_ref().is_some_and(|l| l.kind_key == OWN_PHONE) {
        if !matches!(ctx.actor, Actor::Human { .. }) {
            return Err(AppError {
                code: ErrorCode::Forbidden,
                message: "a call from a person's own phone is the person's to start".into(),
                details: json!({ "reason": "person_only", "field": "capability_id" }),
            });
        }
        String::new()
    } else {
        extension(&input)?
    };
    let gathered = facts(
        r.as_mut(),
        ctx,
        line.map(|l| l.id).or(input.capability_id),
        input.person_id,
        input.phone.as_deref(),
        input.journey_id,
        input.purpose,
        Line::Rep { extension: &ext },
        None,
    )
    .await?;
    let (mut r, facts) = first_fence(r, ctx, gathered, input.queue_item, |reason| {
        refused(reason, None)
    })
    .await?;
    let id = CallId(deps.ids.uuid());
    let pbx_policy = pbx_policy_of(&facts.capability);
    let session = CallSession {
        id,
        workspace_id: ctx.workspace_id,
        capability_id: facts.capability.id,
        direction: CallDirection::Outbound,
        purpose: input.purpose,
        person_id: Some(facts.person_id),
        journey_id: facts.journey_id,
        mode: CallMode::Human {
            rep_extension: ext.clone(),
        },
        state: CallState::Dialing,
        plan: None,
        counterpart_e164: facts.e164.clone(),
        bridge_call_id: None,
        pbx_unique_id: None,
        crm_id: None,
        agent_connection_id: ctx.agent_connection_id,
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
        // A rep's call is recorded only when the PBX is known to announce it first: the core
        // plays nothing on a rep's line.
        recording: if pbx_policy.recording_allowed && pbx_policy.recording_announced {
            RecordingState::Recording { file_ref: None }
        } else {
            RecordingState::Off
        },
        metrics: Default::default(),
        clock: TurnClock::default(),
        phrases: Default::default(),
        scenario,
        result: None,
        topic: None,
        fields: Default::default(),
        queue_item: input.queue_item,
        incall: jt_calls::InCall::default(),
    };
    r.calls().insert(session, ctx.now).await?;
    if let Some(item) = input.queue_item {
        queue::called(r.as_mut(), ctx, item, id).await?;
    }
    if let Some(journey) = facts.journey_id {
        super::distribution::touch(r.as_mut(), ctx, journey).await?;
    }
    r.commit().await?;

    // 2. The fence again, every fact read afresh, right before dialing.
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = r
        .calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::internal("the call session vanished"))?;
    let again = facts_for(r.as_mut(), ctx, &session).await?;
    if let Err(reason) = again {
        jt_calls::end(&mut session, EndCause::Refused(reason), ctx.now);
        if let Some(item) = session.queue_item {
            queue::refused(r.as_mut(), ctx, item, reason).await?;
        }
        r.calls().update(session, ctx.now).await?;
        ledger(
            r.as_mut(),
            ctx,
            "calls.refused",
            id,
            refused(reason, Some(id)),
        )
        .await?;
        r.commit().await?;
        return Err(refusal(reason));
    }
    let capability = r
        .capabilities()
        .find(session.capability_id)
        .await?
        .ok_or_else(|| AppError::internal("the call's capability vanished"))?;
    if capability.kind_key == OWN_PHONE {
        // The person dials it themselves: there is no line to ask.
        queue::worker_state(r.as_mut(), ctx, WorkerState::OnCall).await?;
        placed(r.as_mut(), ctx, &session).await?;
        r.commit().await?;
        return Ok(CallOut {
            call: view(&session, reveals(ctx)),
            turns: vec![],
            dial: dial_of(ctx, &session, &capability),
        });
    }
    let sealed = r
        .capabilities()
        .read_sealed(capability.id)
        .await?
        .ok_or_else(|| AppError::conflict("the PBX has no credentials"))?;
    let mut public = adapter_public(&capability);
    // The PBX is asked to record only what the session records (see above): its adapter reads
    // this flag.
    if session.recording == RecordingState::Off
        && let Some(o) = public.as_object_mut()
    {
        o.insert("recording_allowed".to_owned(), json!(false));
    }
    r.commit().await?;

    // 3. The PBX, outside any transaction.
    let provider = provider_for_kind(&capability.kind_key)
        .ok_or_else(|| AppError::internal("a phone line without a provider"))?;
    let telephony = deps
        .connectors
        .telephony(provider)
        .ok_or_else(|| AppError::conflict("no telephony adapter is configured"))?;
    let credential = open_credential(deps, ctx.workspace_id, &sealed)?;
    let answer = telephony
        .click_to_call(&credential, &public, &ext, &session.counterpart_e164)
        .await;
    drop(credential);

    // 4. The receipt or the failure. The phone rang meanwhile, so the call's events or its record
    // may already have ended it; what they said stands.
    let now = deps.clock.now().max(ctx.now);
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = r
        .calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::internal("the call session vanished"))?;
    match answer {
        Ok(receipt) => {
            session.crm_id = Some(receipt.provider_id);
            session.pbx_unique_id = session.pbx_unique_id.take().or(receipt.call_id);
            r.calls().update(session.clone(), ctx.now).await?;
            if session.state != CallState::Ended {
                queue::worker_state(r.as_mut(), ctx, WorkerState::OnCall).await?;
            }
            placed(r.as_mut(), ctx, &session).await?;
        }
        Err(e) => {
            let line = failure_reason(Some(provider), &e);
            jt_calls::end(&mut session, EndCause::Failed(line), now);
            r.calls().update(session.clone(), now).await?;
            if let Some(item) = session.queue_item {
                queue::undialled(r.as_mut(), ctx, item).await?;
            }
            ledger(
                r.as_mut(),
                ctx,
                "calls.failed",
                id,
                json!({ "call_id": id, "error_kind": e.kind() }),
            )
            .await?;
        }
    }
    r.commit().await?;
    Ok(CallOut {
        call: view(&session, reveals(ctx)),
        turns: vec![],
        dial: None,
    })
}

/// `calls.placed` of a rep's call.
async fn placed(r: &mut dyn TenantRepos, ctx: &Ctx, session: &CallSession) -> Result<(), AppError> {
    ledger(
        r,
        ctx,
        "calls.placed",
        session.id,
        json!({
            "call_id": session.id,
            "purpose": session.purpose,
            "mode": "human",
            "capability_id": session.capability_id,
        }),
    )
    .await
}

/// The number `ctx` dials for `session` on `line` (see [`CallOut::dial`]).
fn dial_of(ctx: &Ctx, session: &CallSession, line: &Capability) -> Option<String> {
    let mine = matches!(
        (&ctx.actor, &session.placed_by),
        (Actor::Human { user_id: me }, Actor::Human { user_id: by }) if me == by
    );
    (mine && line.kind_key == OWN_PHONE && session.state.is_live())
        .then(|| session.counterpart_e164.clone())
}

/// Places an agent's call (see [`place`]).
async fn place_agent(deps: &Deps, ctx: &Ctx, input: PlaceInput) -> Result<CallOut, AppError> {
    if input.rep_extension.is_some() {
        return Err(invalid(
            "rep_extension",
            "an agent's call has no rep extension",
        ));
    }
    // The scenario, read before anything is written: it may be what makes the plan.
    let (scenario, from_scenario) = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let policy = r.calls().policy().await?;
        let scenario = scenario_of(&policy, &input)?;
        (
            scenario.map(Scenario::reference),
            scenario.map(|s| plan_from(s, &policy)),
        )
    };
    let mut plan = input.plan.clone().or(from_scenario).ok_or_else(|| {
        invalid(
            "plan",
            "an agent's call brings its plan, or names a scenario",
        )
    })?;
    plan.validate()
        .map_err(|e| invalid(e.field(), &e.to_string()))?;
    let refused = |reason: RefusalReason, call: Option<CallId>| {
        refused_payload(reason, input.purpose, "agent", call)
    };

    // 1. The first fence, and the session.
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    super::spending::refuse_if_stopped(r.as_mut(), "calls").await?;
    let gathered = facts(
        r.as_mut(),
        ctx,
        input.capability_id,
        input.person_id,
        input.phone.as_deref(),
        input.journey_id,
        input.purpose,
        Line::Agent {
            opening: &plan.opening,
            spoken: false,
            language: &plan.language,
        },
        None,
    )
    .await?;
    let (mut r, facts) = first_fence(r, ctx, gathered, input.queue_item, |reason| {
        refused(reason, None)
    })
    .await?;
    let policy = policy_of(r.as_mut()).await?;
    plan.disclose_assistant |= policy.disclose_assistant;
    // The longest the call may last is the shorter of the plan's ask and the policy's: the core's
    // timers close it then, and the bridge, which reads the dial's plan, closes it itself a minute
    // after (its backstop).
    plan.max_duration_s = policy.max_duration(Some(plan.max_duration_s));
    // What the bridge is told besides the plan, from the policy that writes the opening below: its
    // lines (the workspace's opening and the notice, synthesised while the line rings) are the
    // opening's first sentences; its phrases are kept with the call, so the phrases the bridge is
    // told are the phrases the log shows (the reducer logs a `phrase` event with
    // `session.phrases`, not with whatever the policy says by then); its hotwords are the plan's
    // and the workspace's name.
    let business = r.workspace().get().await?.business();
    let script = dial_script(&policy, &plan.hotwords, &business);
    // The answer plays the workspace's opening and the transcript notice before the plan's own
    // opening, as one text: the bridge splits it into sentences, plays the cached ones at once, and
    // plays it to its end (the caller's speech does not cut it: the disclosure and the notice are
    // always heard).
    plan.opening = policy.spoken_opening(&plan.opening);
    // A plan that brings no closing plays the policy's.
    if plan.closing.is_empty() {
        plan.closing = policy
            .closing
            .clone()
            .filter(|c| !c.trim().is_empty())
            .ok_or_else(|| {
                invalid(
                    "plan.closing",
                    "plan.closing is empty and the call policy has no closing",
                )
            })?;
    }
    let id = CallId(deps.ids.uuid());
    // A line that asks for a person's approval keeps an agent's call planned until a person
    // approves it (`approve`); a person's own call needs none.
    let waits = facts.capability.policy.requires_human_approval
        && !matches!(ctx.actor, Actor::Human { .. });
    let recording = if pbx_policy_of(&facts.capability).recording_allowed && policy.may_record() {
        RecordingState::Pending
    } else {
        RecordingState::Off
    };
    let session = CallSession {
        id,
        workspace_id: ctx.workspace_id,
        capability_id: facts.capability.id,
        direction: CallDirection::Outbound,
        purpose: input.purpose,
        person_id: Some(facts.person_id),
        journey_id: facts.journey_id,
        mode: CallMode::Agent,
        state: if waits {
            CallState::Planned
        } else {
            CallState::Dialing
        },
        plan: Some(plan),
        counterpart_e164: facts.e164.clone(),
        bridge_call_id: Some(id.to_string()),
        pbx_unique_id: None,
        crm_id: None,
        agent_connection_id: ctx.agent_connection_id,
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
        scenario,
        result: None,
        topic: None,
        fields: Default::default(),
        queue_item: input.queue_item,
        incall: jt_calls::InCall::default(),
    };
    if let Some(item) = input.queue_item {
        queue::called(r.as_mut(), ctx, item, id).await?;
    }
    if waits {
        ledger(
            r.as_mut(),
            ctx,
            "calls.awaiting_approval",
            id,
            json!({
                "call_id": id,
                "purpose": session.purpose,
                "capability_id": session.capability_id,
            }),
        )
        .await?;
        let out = view(&session, reveals(ctx));
        r.calls().insert(session, ctx.now).await?;
        r.commit().await?;
        return Ok(CallOut {
            call: out,
            turns: vec![],
            dial: None,
        });
    }
    r.calls().insert(session, ctx.now).await?;
    r.commit().await?;
    dial_agent(deps, ctx, id, script, refused).await
}

/// What the bridge is told of a dialled call besides its plan (see [`place_agent`]).
fn dial_script(policy: &CallPolicy, plan_hotwords: &[String], business: &str) -> DialScript {
    DialScript {
        lines: policy
            .opening_lines(None)
            .into_iter()
            .map(str::to_owned)
            .collect(),
        phrases: policy.phrases.clone(),
        hotwords: jt_calls::call_hotwords(plan_hotwords, business),
    }
}

/// How long a planned call waits for a person's approval.
const APPROVAL_HOURS: i64 = 24;

/// A person's answer to an agent's call that waits for approval (`state: planned`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApproveInput {
    pub approve: bool,
}

/// A person approves or declines the planned call `id` (an agent's call on a line that asks for
/// a person's approval). Approved, it is dialled now: the fence runs again with every fact read
/// afresh, as before every dial (`CONFLICT` with the reason when it refuses). Declined, or
/// approved more than a day after it was planned, it ends without being placed (`failed`,
/// `approval: declined` or `approval: expired`). Only a person answers (an agent's answer is
/// `FORBIDDEN`, `details.reason = "person_only"`); a call that is not planned is `CONFLICT`.
/// Writes `calls.approval` (the call and the answer). Needs `calls.work`.
pub async fn approve(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: ApproveInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    if !matches!(ctx.actor, Actor::Human { .. }) {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "only a person approves a planned call".into(),
            details: json!({ "reason": "person_only" }),
        });
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    super::spending::refuse_if_stopped(r.as_mut(), "calls").await?;
    let mut session = r
        .calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    if session.state != CallState::Planned {
        return Err(AppError::conflict("the call is not waiting for approval"));
    }
    let expired = session.started_at + Duration::hours(APPROVAL_HOURS) < ctx.now;
    let answer = match (input.approve, expired) {
        (false, _) => "declined",
        (true, true) => "expired",
        (true, false) => "approved",
    };
    ledger(
        r.as_mut(),
        ctx,
        "calls.approval",
        id,
        json!({ "call_id": id, "answer": answer }),
    )
    .await?;
    if answer != "approved" {
        jt_calls::end(
            &mut session,
            EndCause::Failed(format!("approval: {answer}")),
            ctx.now,
        );
        r.calls().update(session.clone(), ctx.now).await?;
        r.commit().await?;
        return Ok(CallOut {
            call: view(&session, reveals(ctx)),
            turns: vec![],
            dial: None,
        });
    }
    let policy = policy_of(r.as_mut()).await?;
    let business = r.workspace().get().await?.business();
    let hotwords = session
        .plan
        .as_ref()
        .map(|p| p.hotwords.clone())
        .unwrap_or_default();
    let mut script = dial_script(&policy, &hotwords, &business);
    // The phrases the call was planned with are the phrases its log shows.
    script.phrases = session.phrases.clone();
    session.state = CallState::Dialing;
    session.started_at = ctx.now;
    let purpose = session.purpose;
    r.calls().update(session, ctx.now).await?;
    r.commit().await?;
    dial_agent(deps, ctx, id, script, move |reason, call| {
        refused_payload(reason, purpose, "agent", call)
    })
    .await
}

/// The second fence and the dial of the agent's call `id` (see [`place`]): every fact read
/// afresh, in the transaction that queues the bridge's `dial`.
async fn dial_agent(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    script: DialScript,
    refused: impl Fn(RefusalReason, Option<CallId>) -> Value,
) -> Result<CallOut, AppError> {
    // 2. The fence again, every fact read afresh, in the transaction that dials.
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = r
        .calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::internal("the call session vanished"))?;
    if let Err(reason) = facts_for(r.as_mut(), ctx, &session).await? {
        jt_calls::end(&mut session, EndCause::Refused(reason), ctx.now);
        if let Some(item) = session.queue_item {
            queue::refused(r.as_mut(), ctx, item, reason).await?;
        }
        r.calls().update(session, ctx.now).await?;
        ledger(
            r.as_mut(),
            ctx,
            "calls.refused",
            id,
            refused(reason, Some(id)),
        )
        .await?;
        r.commit().await?;
        return Err(refusal(reason));
    }
    let plan = session
        .plan
        .clone()
        .ok_or_else(|| AppError::internal("an agent's call lost its plan"))?;
    let dial = Command::Dial {
        to_e164: session.counterpart_e164.clone(),
        plan,
        script,
    };
    r.calls()
        .enqueue_commands(id, vec![(CallCommandId(deps.ids.uuid()), dial)], ctx.now)
        .await?;
    if session.placed_by == ctx.actor {
        queue::worker_state(r.as_mut(), ctx, WorkerState::OnCall).await?;
    }
    ledger(
        r.as_mut(),
        ctx,
        "calls.placed",
        id,
        json!({
            "call_id": id,
            "purpose": session.purpose,
            "mode": "agent",
            "capability_id": session.capability_id,
        }),
    )
    .await?;
    r.commit().await?;
    deps.bridge_signals.notify(signal_key(ctx.workspace_id));
    Ok(CallOut {
        call: view(&session, reveals(ctx)),
        turns: vec![],
        dial: None,
    })
}

/// The fence's verdict on `session`, every fact read again.
async fn facts_for(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    session: &CallSession,
) -> Result<Result<(), RefusalReason>, AppError> {
    let phone = (!session.counterpart_e164.is_empty()).then_some(session.counterpart_e164.as_str());
    let line = match (&session.mode, &session.plan) {
        (CallMode::Human { rep_extension }, _) => Line::Rep {
            extension: rep_extension,
        },
        // A placed call stores its whole spoken opening (`place_agent`).
        (CallMode::Agent, Some(plan)) => Line::Agent {
            opening: &plan.opening,
            spoken: true,
            language: &plan.language,
        },
        (CallMode::Agent, None) => return Err(AppError::internal("an agent's call has no plan")),
    };
    Ok(
        match facts(
            r,
            ctx,
            Some(session.capability_id),
            session.person_id,
            phone,
            session.journey_id,
            session.purpose,
            line,
            Some(session.id),
        )
        .await?
        {
            Ok(facts) => facts.verdict,
            Err(reason) => Err(reason),
        },
    )
}

// ---------------------------------------------------------------------------------------------
// Read
// ---------------------------------------------------------------------------------------------

/// Call `id` with its turns. Needs `calls.work`.
pub async fn get(deps: &Deps, ctx: &Ctx, id: CallId) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let session = r
        .calls()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    let turns = r.calls().turns(id, None, MAX_CALL_PAGE).await?;
    let mut call = view(&session, reveals(ctx));
    // Whether there is a recording to listen to (`calls.recording`).
    call["recording_stored"] = r.calls().recording(id).await?.is_some().into();
    let line = r.capabilities().find(session.capability_id).await?;
    let dial = line.and_then(|line| dial_of(ctx, &session, &line));
    Ok(CallOut { call, turns, dial })
}

/// The workspace's calls, newest first, numbers masked. Needs `calls.work`.
pub async fn list(deps: &Deps, ctx: &Ctx, query: ListQuery) -> Result<Vec<Value>, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let before = match query.before {
        Some(id) => match r.calls().get(id).await? {
            Some(c) => Some((c.started_at, id)),
            None => {
                return Err(AppError::validation(
                    "before is the id of the last call you read; leave it out to start from the newest",
                    json!({ "field": "before" }),
                ));
            }
        },
        None => None,
    };
    let calls = r
        .calls()
        .list(CallFilter {
            person_id: query.person_id,
            state: query.state,
            direction: query.direction,
            since: query.since,
            before,
            limit: query.limit.unwrap_or(50).clamp(1, MAX_CALL_PAGE),
        })
        .await?;
    let ids: Vec<CallId> = calls.iter().map(|c| c.id).collect();
    let recorded = r.calls().recorded(&ids).await?;
    Ok(calls
        .iter()
        .map(|c| {
            let mut call = listed(c);
            call["recording_stored"] = recorded.contains(&c.id).into();
            call
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------
// End
// ---------------------------------------------------------------------------------------------

/// Who reported a call's journey event: the person, an agent, or the system (the voice bridge,
/// the timers).
fn event_source(ctx: &Ctx) -> EventSource {
    match &ctx.actor {
        Actor::Human { user_id } => EventSource::Human(*user_id),
        Actor::Agent { .. } => EventSource::Agent,
        Actor::System { .. } => EventSource::System,
    }
}

/// Records how call `id` went (see [`EndInput`]): a call still on the line is ended
/// (`agent_ended`; an agent's answered call hears its plan's closing, then the bridge hangs up);
/// the journey gets `CallMade{connected}` (connected as the outcome says, else whether the call
/// was answered) unless the call's end already wrote it or the journey is lost; the summary
/// becomes a note and the follow-up a task on the journey; with a known duration and a tariff,
/// the spend is recorded once on the capability's budget item. Ending a call twice changes
/// nothing and answers the call. Writes `calls.ended` (cause, outcome, duration, turns), unless
/// the call is an agent's that had already ended (its end wrote `calls.ended`), when it writes
/// `calls.outcome_recorded` (the outcome). Needs `calls.work`.
pub async fn end(deps: &Deps, ctx: &Ctx, id: CallId, input: EndInput) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let summary = input
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if summary
        .as_ref()
        .is_some_and(|s| s.chars().count() > MAX_SUMMARY_CHARS)
    {
        return Err(invalid("summary", "a summary is at most 2000 characters"));
    }
    if let Some(task) = &input.follow_up_task
        && (task.title.trim().is_empty() || task.title.chars().count() > 200)
    {
        return Err(invalid(
            "follow_up_task.title",
            "a task title is 1 to 200 characters",
        ));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = r
        .calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    if session.outcome.is_some() {
        let turns = r.calls().turns(id, None, MAX_CALL_PAGE).await?;
        return Ok(CallOut {
            call: view(&session, reveals(ctx)),
            turns,
            dial: None,
        });
    }
    if matches!(session.end_cause, Some(EndCause::Refused(_))) {
        return Err(AppError::conflict("a refused call was never placed"));
    }
    // The desk's rules, before anything is written: a refused wrap-up leaves the call as it was.
    let desk = r.calls().policy().await?.desk;
    let wrap = wrap_up(&desk, &session, &input, summary.is_some())?;
    let outcome = wrap.outcome;
    // An agent's call that ended on its own (the line, the timers, a transfer) was settled then.
    let settled = session.mode == CallMode::Agent && session.state == CallState::Ended;
    let mut pending = session::Pending::default();
    if session.state != CallState::Ended {
        pending.add(jt_calls::end(&mut session, EndCause::AgentEnded, ctx.now));
        // The closing still plays; the call's record ends now.
        jt_calls::close(&mut session, EndCause::AgentEnded, ctx.now);
    }
    let queued = pending.store(deps, r.as_mut(), id, ctx.now).await?;
    session.outcome = Some(outcome);
    session.wrapped_at = Some(ctx.now);
    session.result = wrap.result;
    session.topic = wrap.topic;
    session.fields = wrap.fields;
    session.summary = summary.clone();
    if session.person_id.is_some() {
        journey_effects(
            deps,
            ctx,
            r.as_mut(),
            &mut session,
            summary,
            &input,
            outcome,
        )
        .await?;
    }
    if outcome == CallOutcome::RefusedByCustomer
        && let Some(person) = session.person_id
    {
        opt_out(deps, ctx, r.as_mut(), id, person).await?;
    }
    charge(deps, ctx, r.as_mut(), &mut session).await?;
    r.calls().update(session.clone(), ctx.now).await?;
    queue::settled(
        r.as_mut(),
        ctx,
        &session,
        outcome,
        input.follow_up_task.as_ref().map(|t| t.due_at),
    )
    .await?;
    queue::worker_state(r.as_mut(), ctx, WorkerState::Available).await?;
    // The module graph: a call with its outcome is an engagement for the workspace's own modules
    // that take engagements (written only when one does).
    let outcome_key = serde_json::to_value(outcome)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let called_from = crate::usecases::flow::Origin::of_person(session.person_id.map(|p| p.0));
    crate::usecases::flow::put_builtin(
        r.as_mut(),
        ctx,
        "calls",
        crate::usecases::flow::kind::ENGAGEMENT,
        &format!("call:{id}"),
        &format!("Call: {outcome_key}"),
        session.summary.as_deref().unwrap_or_default(),
        Some(format!("/calls/{id}")),
        json!({
            "type": "call",
            "call_id": id,
            "outcome": outcome,
            "result": session.result,
            "topic": session.topic,
            "scenario": session.scenario.as_ref().map(|s| &s.key),
            "person_id": session.person_id,
            "duration_s": session.duration_s,
        }),
        &called_from,
    )
    .await?;
    if settled {
        ledger(
            r.as_mut(),
            ctx,
            "calls.outcome_recorded",
            id,
            with_result(json!({ "call_id": id, "outcome": outcome }), &session),
        )
        .await?;
    } else {
        ledger(
            r.as_mut(),
            ctx,
            "calls.ended",
            id,
            with_result(
                json!({
                    "call_id": id,
                    "cause": session.end_cause.as_ref().map(EndCause::key),
                    "outcome": outcome,
                    "duration_s": session.duration_s,
                    "turns": session.metrics.turns,
                }),
                &session,
            ),
        )
        .await?;
    }
    r.commit().await?;
    if queued {
        deps.bridge_signals.notify(signal_key(ctx.workspace_id));
    }
    let turns = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        r.calls().turns(id, None, MAX_CALL_PAGE).await?
    };
    Ok(CallOut {
        call: view(&session, reveals(ctx)),
        turns,
        dial: None,
    })
}

/// `payload` with the call's own outcome key (`result`) when it ended with one.
fn with_result(mut payload: Value, session: &CallSession) -> Value {
    if let Some(result) = &session.result {
        payload["result"] = json!(result);
    }
    payload
}

/// What a call's wrap-up settles (see [`wrap_up`]).
struct WrapUp {
    outcome: CallOutcome,
    result: Option<String>,
    topic: Option<String>,
    fields: serde_json::Map<String, Value>,
}

/// The desk's rules on `calls.end`, each a `VALIDATION` with `details.field` and
/// `details.reason`:
/// - a workspace with its own outcome list is owed one of them (`result_required`,
///   `unknown_result`); one the call's scenario does not allow is `result_not_in_scenario`; the
///   built-in outcome, when also sent, must be the result's class (`outcome_mismatch`); a
///   workspace without a list takes the built-in outcome (`outcome_required`);
/// - an outcome that asks for a summary or a follow-up task is refused without it
///   (`note_required`, `follow_up_required`);
/// - the topic is one of the workspace's (`unknown_topic`);
/// - the fields are the scenario's (`unknown_field`, `wrong_kind`), and a call that reached the
///   person owes the required ones (`required`).
fn wrap_up(
    desk: &Desk,
    session: &CallSession,
    input: &EndInput,
    has_summary: bool,
) -> Result<WrapUp, AppError> {
    let (outcome, result) = match (&input.result, input.outcome) {
        (Some(key), sent) => {
            let def = desk
                .outcome(key)
                .ok_or_else(|| desk_invalid("result", "unknown_result"))?;
            if sent.is_some_and(|o| o != def.base) {
                return Err(desk_invalid("outcome", "outcome_mismatch"));
            }
            if let Some(scenario) = &session.scenario
                && !scenario.outcomes.is_empty()
                && !scenario.outcomes.contains(key)
            {
                return Err(desk_invalid("result", "result_not_in_scenario"));
            }
            if def.note_required && !has_summary {
                return Err(desk_invalid("summary", "note_required"));
            }
            if def.follow_up_required && input.follow_up_task.is_none() {
                return Err(desk_invalid("follow_up_task", "follow_up_required"));
            }
            (def.base, Some(key.clone()))
        }
        (None, _) if !desk.outcomes.is_empty() => {
            return Err(desk_invalid("result", "result_required"));
        }
        (None, Some(outcome)) => (outcome, None),
        (None, None) => return Err(desk_invalid("outcome", "outcome_required")),
    };
    if let Some(topic) = &input.topic
        && !desk.topics.contains(topic)
    {
        return Err(desk_invalid("topic", "unknown_topic"));
    }
    let defs = session
        .scenario
        .as_ref()
        .map_or(&[][..], |s| s.fields.as_slice());
    let reached = outcome.reached().unwrap_or(session.answered_at.is_some());
    let fields = jt_calls::check_fields(
        defs,
        input.fields.as_ref().unwrap_or(&serde_json::Map::new()),
        reached,
    )
    .map_err(desk_refused)?;
    Ok(WrapUp {
        outcome,
        result,
        topic: input.topic.clone(),
        fields,
    })
}

/// The journey a call's effects go to: the session's, else the person's open one (opened when
/// there is none; a lost one is kept); `None` for a call without a person, or whose person is
/// gone or erased. The session is pointed at it.
async fn call_journey(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    session: &mut CallSession,
) -> Result<Option<Journey>, AppError> {
    let Some(person_id) = session.person_id else {
        return Ok(None);
    };
    let Some(person) = r.people().get(person_id).await? else {
        return Ok(None);
    };
    if person.erased_at.is_some() {
        return Ok(None);
    }
    let journey = match session.journey_id {
        Some(id) => r.journeys().get(id).await?,
        None => None,
    };
    let journey = match journey {
        Some(j) => j,
        None => super::inbox::consumer::journey(deps, ctx, r, &person).await?,
    };
    session.journey_id = Some(journey.id);
    Ok(Some(journey))
}

/// Writes `CallMade{connected}` for `session` on `journey` as `source` reported it, once per
/// call (keyed by the PBX's call id when it has one, else by the session), and never on a lost
/// journey.
async fn call_made(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    session: &CallSession,
    journey: &Journey,
    connected: bool,
    source: EventSource,
) -> Result<(), AppError> {
    let key = session
        .pbx_unique_id
        .as_ref()
        .map_or_else(|| format!("calls:{}", session.id), |u| format!("call:{u}"));
    if journey.status == JourneyStatus::Lost || r.journeys().event_by_key(&key).await?.is_some() {
        return Ok(());
    }
    super::inbox::consumer::apply_from(
        deps,
        ctx,
        r,
        journey.clone(),
        key,
        JourneyEventKind::CallMade { connected },
        source,
    )
    .await
}

/// The journey event, note and task of an ended call (see [`end`]).
async fn journey_effects(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    session: &mut CallSession,
    summary: Option<String>,
    input: &EndInput,
    outcome: CallOutcome,
) -> Result<(), AppError> {
    let source = event_source(ctx);
    let Some(journey) = call_journey(deps, ctx, r, session).await? else {
        return Ok(());
    };
    let connected = outcome.reached().unwrap_or(session.answered_at.is_some());
    call_made(deps, ctx, r, session, &journey, connected, source).await?;
    if let Some(text) = summary {
        r.notes()
            .insert(Note {
                id: NoteId::from(deps.ids.uuid()),
                workspace_id: ctx.workspace_id,
                journey_id: journey.id,
                author: source,
                text,
                at: ctx.now,
            })
            .await?;
    }
    if let Some(task) = &input.follow_up_task {
        r.tasks()
            .insert(Task {
                id: TaskId::from(deps.ids.uuid()),
                workspace_id: ctx.workspace_id,
                journey_id: journey.id,
                title: task.title.trim().to_owned(),
                due_at: task.due_at,
                assignee: match ctx.actor {
                    Actor::Human { user_id } => Some(user_id),
                    _ => None,
                },
                status: TaskStatus::Open,
            })
            .await?;
    }
    Ok(())
}

/// The person said on call `call` not to be called again (`refused_by_customer`): the phone
/// channel is suppressed, so the fence refuses every later call (`suppressed`), and a withdrawal
/// of the phone consent is recorded from the customer, which the consent sync reports to the
/// registry. Each is written once; an erased or merged person gets neither. Writes
/// `calls.opt_out` (the call and the person).
async fn opt_out(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    call: CallId,
    person: PersonId,
) -> Result<(), AppError> {
    let Some(p) = r.people().get(person).await? else {
        return Ok(());
    };
    if p.erased_at.is_some() || p.merged_into.is_some() {
        return Ok(());
    }
    r.people().set_write_time(ctx.now).await?;
    let suppressed = r
        .suppressions()
        .list(person)
        .await?
        .iter()
        .any(|s| s.channel == Channel::Phone && s.reason == SuppressionReason::Unsubscribe);
    if !suppressed {
        r.suppressions()
            .insert(Suppression {
                person_id: person,
                channel: Channel::Phone,
                reason: SuppressionReason::Unsubscribe,
            })
            .await?;
        super::outreach::hooks::on_suppressed(r, ctx, person, Channel::Phone).await?;
    }
    let consents = r.consents().list(person).await?;
    let withdrawn = effective_consent(&consents, person, Channel::Phone)
        .is_some_and(|c| c.kind == ConsentKind::Withdrawn);
    if !withdrawn {
        r.consents()
            .insert(Consent {
                id: ConsentId::from(deps.ids.uuid()),
                person_id: person,
                channel: Channel::Phone,
                kind: ConsentKind::Withdrawn,
                source: ConsentSource::Customer,
                at: ctx.now,
                sync_state: SyncState::Pending,
                attempts: 0,
            })
            .await?;
        super::outreach::hooks::on_withdrawn(r, ctx, person, Channel::Phone).await?;
    }
    ledger(
        r,
        ctx,
        "calls.opt_out",
        call,
        json!({ "call_id": call, "person_id": person }),
    )
    .await
}

/// What an agent's call that has just ended leaves behind, whichever way it ended (the bridge's
/// hangup or error, the timers' closing, a transfer; spec §7, §8.6, §12): the person's journey
/// gets `CallMade{connected: answered}` (not for a call refused before dialing or failed at the
/// bridge, nor on a lost journey or an erased person), the spend is recorded on the bridge's
/// budget item, and `calls.ended` (cause, duration, turns) is written. `calls.end` records the
/// outcome later without writing either again.
pub(crate) async fn settle(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    session: &mut CallSession,
) -> Result<(), AppError> {
    if matches!(session.end_cause, Some(EndCause::Refused(_))) {
        return Ok(());
    }
    if !matches!(session.end_cause, Some(EndCause::Failed(_)))
        && let Some(journey) = call_journey(deps, ctx, r, session).await?
    {
        let connected = session.answered_at.is_some();
        call_made(
            deps,
            ctx,
            r,
            session,
            &journey,
            connected,
            event_source(ctx),
        )
        .await?;
    }
    charge(deps, ctx, r, session).await?;
    if session.direction == CallDirection::Inbound {
        inbound::agent_call_ended(deps, ctx, r, session).await?;
    }
    ledger(
        r,
        ctx,
        "calls.ended",
        session.id,
        json!({
            "call_id": session.id,
            "cause": session.end_cause.as_ref().map(EndCause::key),
            "duration_s": session.duration_s,
            "turns": session.metrics.turns,
        }),
    )
    .await
}

/// What a call of `duration_s` costs on `item_unit`: started minutes times the tariff for a
/// currency item, the started minutes for a minutes item, one for a count item.
fn cost(duration_s: u32, unit: &Unit, per_minute: i64) -> i64 {
    let minutes = i64::from(duration_s.div_ceil(60).max(1));
    match unit {
        Unit::Currency(_) => minutes.saturating_mul(per_minute),
        Unit::Minutes => minutes,
        Unit::Count(_) => 1,
    }
}

/// Records the call's spend on the capability's first live budget item, once its duration is
/// known: the full cost the first time, and later (a call record correcting the duration) only
/// what it adds. Nothing without a linked item, a duration, or a positive cost.
pub(crate) async fn charge(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    session: &mut CallSession,
) -> Result<(), AppError> {
    let Some(duration) = session.duration_s.filter(|d| *d > 0) else {
        return Ok(());
    };
    let Some(capability) = r.capabilities().find(session.capability_id).await? else {
        return Ok(());
    };
    let policy = policy_of(r).await?;
    for item_id in &capability.budget_item_ids {
        let Some((item, _)) = super::budget::left_in_period(r, *item_id, ctx.now).await? else {
            continue;
        };
        let total = cost(duration, &item.unit, policy.estimated_minor_per_minute);
        let already = session.cost_minor.unwrap_or(0);
        let add = total - already;
        if total > 0 && add > 0 {
            super::budget::spend_in_for(
                deps,
                ctx,
                r,
                item.id,
                add,
                Some(format!("call:{}", session.id)),
                Some("calls"),
                None,
            )
            .await?;
            session.cost_minor = Some(total);
        }
        return Ok(());
    }
    Ok(())
}

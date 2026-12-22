//! A call session, its turn log entries and its state machine (spec §5, §10): [`reduce`] applies
//! what the voice bridge (or the PBX's call events) reported, [`say`] what the agent asked to be
//! said, [`transfer`] a hand-over to a rep, and [`end`] the scripted ending ([`close`] when the
//! line cannot be waited for). Each returns the [`Step`]: the commands for the bridge and the
//! turns to append. No text is composed here: a command carries the plan's, the policy's or the
//! agent's own sentence.

use jt_capability::CapabilityId;
use jt_inbox::{JourneyId, PersonId};
use jt_ledger::Actor;
use jt_tenancy::{AgentConnectionId, WorkspaceId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::phrases::{BridgePhrases, PhraseSet};
use crate::plan::{CallPlan, MAX_LINE_CHARS};
use crate::policy::{CallPolicy, MachineThen};
use crate::trace::{AgentReply, MAX_TRACES, TurnTrace};
use crate::{CallCommandId, CallId};

/// The longest failure line a session keeps (the `kind: provider: reason` line).
const MAX_FAILURE_CHARS: usize = 300;

/// Who called whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallDirection {
    Inbound,
    Outbound,
}

/// Why a call is placed (spec §8.4): a commercial call needs İYS consent on the phone channel; a
/// service call an existing relationship; a callback a recent inbound call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallPurpose {
    Service,
    Commercial,
    Callback,
}

/// Who talks to the counterpart: the connected agent through the voice bridge, or a human rep
/// whose PBX extension rings first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallMode {
    Agent,
    Human { rep_extension: String },
}

impl CallMode {
    pub fn key(&self) -> &'static str {
        match self {
            CallMode::Agent => "agent",
            CallMode::Human { .. } => "human",
        }
    }
}

/// Where a session stands. `Planned` waits for a human approval; `Ending` has its closing queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    Planned,
    Dialing,
    Ringing,
    Live,
    Holding,
    Ending,
    Ended,
}

impl CallState {
    pub const ALL: [CallState; 7] = [
        CallState::Planned,
        CallState::Dialing,
        CallState::Ringing,
        CallState::Live,
        CallState::Holding,
        CallState::Ending,
        CallState::Ended,
    ];

    /// The stored and wire name, e.g. `"live"`.
    pub fn key(self) -> &'static str {
        match self {
            CallState::Planned => "planned",
            CallState::Dialing => "dialing",
            CallState::Ringing => "ringing",
            CallState::Live => "live",
            CallState::Holding => "holding",
            CallState::Ending => "ending",
            CallState::Ended => "ended",
        }
    }

    /// The state named `key`.
    pub fn from_key(key: &str) -> Option<CallState> {
        CallState::ALL.into_iter().find(|s| s.key() == key)
    }

    /// A line is (or is being) used: dialing through ending.
    pub fn is_live(self) -> bool {
        !matches!(self, CallState::Planned | CallState::Ended)
    }
}

/// Why a call was not placed (spec §8), each a stable key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    WorkspaceInactive,
    StrategyRequired,
    BridgeOffline,
    BridgeBusy,
    PersonErased,
    PersonMerged,
    NoPhoneIdentity,
    Suppressed,
    JourneyLost,
    ConsentMissing,
    NoRelationship,
    NoRecentInbound,
    OutsideWorkHours,
    DailyOpsCap,
    BudgetExhausted,
    DisclosureMissing,
    /// The person was already called as often as the policy allows in its window.
    AttemptLimit,
    /// The last call to the person is closer than the policy's gap.
    AttemptGap,
    /// It is outside the calling hours where the person called is.
    OutsideCalleeHours,
    /// The plan's language is not one the policy enabled (or the line speaks).
    LanguageNotEnabled,
}

impl RefusalReason {
    pub const ALL: [RefusalReason; 20] = [
        RefusalReason::WorkspaceInactive,
        RefusalReason::StrategyRequired,
        RefusalReason::BridgeOffline,
        RefusalReason::BridgeBusy,
        RefusalReason::PersonErased,
        RefusalReason::PersonMerged,
        RefusalReason::NoPhoneIdentity,
        RefusalReason::Suppressed,
        RefusalReason::JourneyLost,
        RefusalReason::ConsentMissing,
        RefusalReason::NoRelationship,
        RefusalReason::NoRecentInbound,
        RefusalReason::OutsideWorkHours,
        RefusalReason::DailyOpsCap,
        RefusalReason::BudgetExhausted,
        RefusalReason::DisclosureMissing,
        RefusalReason::AttemptLimit,
        RefusalReason::AttemptGap,
        RefusalReason::OutsideCalleeHours,
        RefusalReason::LanguageNotEnabled,
    ];

    /// The stable key, e.g. `"consent_missing"` (what `details.reason` carries).
    pub fn key(self) -> &'static str {
        match self {
            RefusalReason::WorkspaceInactive => "workspace_inactive",
            RefusalReason::StrategyRequired => "strategy_required",
            RefusalReason::BridgeOffline => "bridge_offline",
            RefusalReason::BridgeBusy => "bridge_busy",
            RefusalReason::PersonErased => "person_erased",
            RefusalReason::PersonMerged => "person_merged",
            RefusalReason::NoPhoneIdentity => "no_phone_identity",
            RefusalReason::Suppressed => "suppressed",
            RefusalReason::JourneyLost => "journey_lost",
            RefusalReason::ConsentMissing => "consent_missing",
            RefusalReason::NoRelationship => "no_relationship",
            RefusalReason::NoRecentInbound => "no_recent_inbound",
            RefusalReason::OutsideWorkHours => "outside_work_hours",
            RefusalReason::DailyOpsCap => "daily_ops_cap",
            RefusalReason::BudgetExhausted => "budget_exhausted",
            RefusalReason::DisclosureMissing => "disclosure_missing",
            RefusalReason::AttemptLimit => "attempt_limit",
            RefusalReason::AttemptGap => "attempt_gap",
            RefusalReason::OutsideCalleeHours => "outside_callee_hours",
            RefusalReason::LanguageNotEnabled => "language_not_enabled",
        }
    }

    pub fn from_key(key: &str) -> Option<RefusalReason> {
        RefusalReason::ALL.into_iter().find(|r| r.key() == key)
    }
}

/// Why a session ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cause", content = "detail", rename_all = "snake_case")]
pub enum EndCause {
    CallerHangup,
    AgentEnded,
    /// The agent stayed silent through every fallback line: closed by script.
    AgentTimeout,
    MaxDuration,
    NoAnswer,
    Busy,
    /// The failure line (`kind: provider: reason`).
    Failed(String),
    Transferred,
    BridgeOffline,
    Refused(RefusalReason),
    /// The caller stayed silent after the agent spoke: closed by script.
    CallerSilent,
    /// A call that came in when nobody could take it: it heard the step's sentence and was closed.
    Announced,
    /// An answering machine picked up a dialled call: closed by the policy's machine rule.
    Machine,
}

impl EndCause {
    /// The stored name, e.g. `"agent_timeout"`.
    pub fn key(&self) -> &'static str {
        match self {
            EndCause::CallerHangup => "caller_hangup",
            EndCause::AgentEnded => "agent_ended",
            EndCause::AgentTimeout => "agent_timeout",
            EndCause::MaxDuration => "max_duration",
            EndCause::NoAnswer => "no_answer",
            EndCause::Busy => "busy",
            EndCause::Failed(_) => "failed",
            EndCause::Transferred => "transferred",
            EndCause::BridgeOffline => "bridge_offline",
            EndCause::Refused(_) => "refused",
            EndCause::CallerSilent => "caller_silent",
            EndCause::Announced => "announced",
            EndCause::Machine => "machine",
        }
    }

    /// The failure line or the refusal's key, for the two causes that carry one.
    pub fn detail(&self) -> Option<String> {
        match self {
            EndCause::Failed(line) => Some(line.clone()),
            EndCause::Refused(reason) => Some(reason.key().to_owned()),
            _ => None,
        }
    }

    /// The cause stored as `key` and `detail`.
    pub fn from_parts(key: &str, detail: Option<&str>) -> Option<EndCause> {
        Some(match key {
            "caller_hangup" => EndCause::CallerHangup,
            "agent_ended" => EndCause::AgentEnded,
            "agent_timeout" => EndCause::AgentTimeout,
            "max_duration" => EndCause::MaxDuration,
            "no_answer" => EndCause::NoAnswer,
            "busy" => EndCause::Busy,
            "failed" => EndCause::Failed(detail.unwrap_or_default().to_owned()),
            "transferred" => EndCause::Transferred,
            "bridge_offline" => EndCause::BridgeOffline,
            "refused" => EndCause::Refused(RefusalReason::from_key(detail?)?),
            "caller_silent" => EndCause::CallerSilent,
            "announced" => EndCause::Announced,
            "machine" => EndCause::Machine,
            _ => return None,
        })
    }

    /// Every cause a session can end with, one of each (the refusal and failure with a sample).
    pub fn samples() -> Vec<EndCause> {
        vec![
            EndCause::CallerHangup,
            EndCause::AgentEnded,
            EndCause::AgentTimeout,
            EndCause::MaxDuration,
            EndCause::NoAnswer,
            EndCause::Busy,
            EndCause::Failed("permanent: netgsm: refused".into()),
            EndCause::Transferred,
            EndCause::BridgeOffline,
            EndCause::Refused(RefusalReason::ConsentMissing),
            EndCause::CallerSilent,
            EndCause::Announced,
            EndCause::Machine,
        ]
    }
}

/// How the caller (agent or rep) says a finished call went (`calls.end`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallOutcome {
    Connected,
    NoAnswer,
    Voicemail,
    RefusedByCustomer,
    Appointment,
    CallbackRequested,
    Other,
}

impl CallOutcome {
    pub fn key(self) -> &'static str {
        match self {
            CallOutcome::Connected => "connected",
            CallOutcome::NoAnswer => "no_answer",
            CallOutcome::Voicemail => "voicemail",
            CallOutcome::RefusedByCustomer => "refused_by_customer",
            CallOutcome::Appointment => "appointment",
            CallOutcome::CallbackRequested => "callback_requested",
            CallOutcome::Other => "other",
        }
    }

    pub fn from_key(key: &str) -> Option<CallOutcome> {
        [
            CallOutcome::Connected,
            CallOutcome::NoAnswer,
            CallOutcome::Voicemail,
            CallOutcome::RefusedByCustomer,
            CallOutcome::Appointment,
            CallOutcome::CallbackRequested,
            CallOutcome::Other,
        ]
        .into_iter()
        .find(|o| o.key() == key)
    }

    /// Whether the person was reached, when the outcome says (`Other` does not).
    pub fn reached(self) -> Option<bool> {
        match self {
            CallOutcome::NoAnswer | CallOutcome::Voicemail => Some(false),
            CallOutcome::Connected
            | CallOutcome::RefusedByCustomer
            | CallOutcome::Appointment
            | CallOutcome::CallbackRequested => Some(true),
            CallOutcome::Other => None,
        }
    }
}

/// Whether, and where, the call is recorded. `Pending`: the announcement is to be played first,
/// and recording starts only once it was heard to its end; `Recording`: it started (the file once
/// known; for a rep's call the PBX records, and its call record names the file).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RecordingState {
    #[default]
    Off,
    Pending,
    Recording {
        #[serde(default)]
        file_ref: Option<String>,
    },
}

impl RecordingState {
    pub fn key(&self) -> &'static str {
        match self {
            RecordingState::Off => "off",
            RecordingState::Pending => "pending",
            RecordingState::Recording { .. } => "recording",
        }
    }
}

/// Per-call measurements (spec §12): turn count, the agent's reply latencies (caller's final
/// utterance to the agent's `say`), the bridge's STT and TTS times, and how often the script
/// covered for the agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallMetrics {
    pub turns: u32,
    pub agent_latency_ms: Vec<u32>,
    pub stt_ms: Vec<u32>,
    pub tts_ms: Vec<u32>,
    pub holding_played: u8,
    pub fallback_played: u8,
    /// The bridge's timings of the call's turns (at most [`MAX_TRACES`]).
    pub traces: Vec<TurnTrace>,
    /// Each agent `say` that ended a wait, by its `seq`, with that wait (at most [`MAX_TRACES`]):
    /// what `summarize` matches a trace's `reply_seq` against to measure the transport overhead.
    pub agent_replies: Vec<AgentReply>,
}

/// What the timers read (see [`crate::next_timer`]): since when the agent owes a reply (the
/// caller's last final utterance, the last fallback line, or the end of an agent's sentence that
/// expected no reply), how many holding phrases this wait already played, since when the caller
/// is waited for (the agent's last sentence finished), and whether the caller's silence was
/// already reported. Also the next turn number, the turn of the recording announcement, the turn
/// of the agent's sentence after which the agent speaks again, and since when the closing plays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TurnClock {
    #[serde(with = "time::serde::rfc3339::option")]
    pub owed_since: Option<OffsetDateTime>,
    pub holding_in_turn: u8,
    #[serde(with = "time::serde::rfc3339::option")]
    pub awaiting_caller_since: Option<OffsetDateTime>,
    pub silence_noted: bool,
    pub next_seq: u32,
    pub announcement_seq: Option<u32>,
    /// The agent's sentence (`say` with `expect_reply: false`) once played, the agent owes the
    /// next one.
    pub agent_continues_after: Option<u32>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub closing_since: Option<OffsetDateTime>,
}

/// One call, inbound or outbound, agent-driven or a rep's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallSession {
    pub id: CallId,
    pub workspace_id: WorkspaceId,
    /// The `netgsm_pbx` (rep calls) or `voice_bridge` (agent calls) capability the call uses.
    pub capability_id: CapabilityId,
    pub direction: CallDirection,
    pub purpose: CallPurpose,
    pub person_id: Option<PersonId>,
    pub journey_id: Option<JourneyId>,
    pub mode: CallMode,
    pub state: CallState,
    /// The agent's script; a rep's call has none.
    pub plan: Option<CallPlan>,
    /// The counterpart's number; masked in every output ([`crate::mask_e164`]).
    pub counterpart_e164: String,
    pub bridge_call_id: Option<String>,
    pub pbx_unique_id: Option<String>,
    /// The PBX's correlation id of a rep's call (NetGSM's `crm_id`).
    pub crm_id: Option<String>,
    pub agent_connection_id: Option<AgentConnectionId>,
    pub placed_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub answered_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub ended_at: Option<OffsetDateTime>,
    /// When its outcome was recorded: the wrap-up's end.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub wrapped_at: Option<OffsetDateTime>,
    pub end_cause: Option<EndCause>,
    pub outcome: Option<CallOutcome>,
    pub summary: Option<String>,
    pub duration_s: Option<u32>,
    pub cost_minor: Option<i64>,
    pub recording: RecordingState,
    pub metrics: CallMetrics,
    pub clock: TurnClock,
    /// The phrases dialled with this call (the dial's `DialScript.phrases`): what a `phrase` event
    /// is logged with, whatever the policy says by the time the event arrives, so an owner who edits
    /// the phrases during a live call cannot make the log record a sentence that was never played.
    /// The approved set in a session stored without one.
    #[serde(default)]
    pub phrases: BridgePhrases,
    /// The scenario the call was placed with, as it was then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario: Option<crate::desk::ScenarioRef>,
    /// The workspace's own outcome the call ended with (`outcome` is its class).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// What the call was about, one of the workspace's topics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// What the call brought back, by the scenario's fields. Erased with the person.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub fields: serde_json::Map<String, serde_json::Value>,
    /// The queue item the call was placed for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_item: Option<crate::queue::QueueItemId>,
    /// What happened on the call besides its turns: hold, a paused recording, the rating, a machine.
    #[serde(default, skip_serializing_if = "InCall::is_empty")]
    pub incall: InCall,
    /// How the call was judged against the workspace's quality card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<crate::review::Review>,
}

/// What happened on a call besides its turns.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InCall {
    /// The caller waits on hold: nothing is said to them or heard from them until it is lifted.
    pub held: bool,
    /// The recording is paused (a card number, a password is being said).
    pub recording_paused: bool,
    /// The caller was asked to rate the call by key: the next key from 1 to 5 is the score.
    pub csat_asked: bool,
    /// What the caller thought of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub csat: Option<Csat>,
    /// An answering machine picked up.
    pub machine: bool,
    /// The agent consults a rep while the caller waits, or the three of them talk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consult: Option<Consult>,
    /// A supervisor listens in, or their phone rings to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitor: Option<Monitor>,
}

/// A supervisor listening in on a call: at which extension, and whether they answered yet.
/// Nobody on the call hears them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    pub to_extension: String,
    pub listening: bool,
}

/// A rep the agent brought onto its call: whom, and how far it got.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consult {
    pub to_extension: String,
    pub state: ConsultState,
}

/// `dialing`: the rep's phone rings and the caller waits with music; `talking`: the agent and the
/// rep talk, the caller still waits; `joined`: the caller is back, the three of them talk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsultState {
    Dialing,
    Talking,
    Joined,
}

/// What the bridge reports of a consultation's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsultLine {
    /// The rep answered.
    Answered,
    /// The rep did not answer or hung up: the caller is back with the agent.
    Ended,
}

impl InCall {
    pub fn is_empty(&self) -> bool {
        *self == InCall::default()
    }
}

/// The caller's rating of a call: 1 (worst) to 5 (best), how it was given, and a remark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Csat {
    pub score: u8,
    pub by: CsatBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// How a rating was given: a key pressed on the call, said in words, or a form or message after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CsatBy {
    Key,
    Said,
    Form,
}

pub const MAX_CSAT_COMMENT_CHARS: usize = 500;

/// Who said a sentence that was played: the agent, or the script (plan or policy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    Agent,
    Script,
    /// The workspace's own person on a rep's call (a transcript written after the call).
    Rep,
}

/// What a turn of the log is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TurnKind {
    /// The counterpart's final utterance (the bridge's transcript).
    Utterance,
    /// A sentence played to the counterpart.
    Say {
        by: Speaker,
    },
    Holding,
    Fallback,
    Dtmf,
    /// Something that happened on the line: `answered`, `hangup`, `silence`, `caller_silence`.
    Event {
        name: String,
    },
}

impl TurnKind {
    pub fn key(&self) -> &'static str {
        match self {
            TurnKind::Utterance => "utterance",
            TurnKind::Say { .. } => "say",
            TurnKind::Holding => "holding",
            TurnKind::Fallback => "fallback",
            TurnKind::Dtmf => "dtmf",
            TurnKind::Event { .. } => "event",
        }
    }
}

/// What a turn measured.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TurnMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    /// The agent's reply time: the caller's final utterance (or the last fallback) to `say`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interrupted_at_char: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stt_ms: Option<u32>,
}

/// One entry of a call's turn log; `seq` orders it within the call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub seq: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub kind: TurnKind,
    pub text: String,
    #[serde(default)]
    pub meta: TurnMeta,
}

/// What the voice bridge (or, for a rep's call, the PBX's call events) reports about a call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BridgeEvent {
    /// A call rings on the bridge's line: who calls (as the line tells it), the number called,
    /// and the bridge's extension.
    Inbound {
        from_e164: String,
        to_e164: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        extension: Option<String>,
    },
    Ringing,
    Answered,
    Utterance {
        text: String,
        is_final: bool,
        #[serde(default)]
        confidence: Option<f32>,
        #[serde(default)]
        stt_ms: Option<u32>,
    },
    Dtmf {
        digit: String,
    },
    /// A queued sentence finished playing, or was cut by the caller at a character.
    Said {
        seq: u32,
        #[serde(default)]
        interrupted_at_char: Option<u32>,
        #[serde(default)]
        tts_ms: Option<u32>,
    },
    Silence {
        ms: u32,
    },
    Recording {
        file_ref: String,
    },
    /// The line closed; `cause` is the bridge's or PBX's word for why (`busy`, `no_answer`, ...).
    Hangup {
        cause: String,
    },
    Error {
        failure_line: String,
    },
    /// The line of a consultation changed (`Command::Consult`).
    Consult {
        state: ConsultLine,
    },
    /// The line of a supervisor listening in changed (`Command::Monitor`).
    Monitor {
        state: ConsultLine,
    },
    /// The bridge played phrase `index` of `set` of the policy on its own.
    Phrase {
        set: PhraseSet,
        index: u8,
    },
    /// What one of the caller's turns took, as the bridge measured it.
    Trace {
        trace: TurnTrace,
    },
    CommandDone {
        id: CallCommandId,
    },
}

/// A sentence of the plan or the policy played without the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayKind {
    Opening,
    Holding,
    Fallback,
    Closing,
    Announcement,
}

/// What the voice bridge is told of a dialled call besides its plan: the policy's sentences the
/// core may queue on it (the workspace opening, the transcript notice), the phrases it may play on
/// its own, and the words its speech-to-text is biased toward. Absent from an older dial: the
/// approved phrases, nothing else.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DialScript {
    pub lines: Vec<String>,
    pub phrases: BridgePhrases,
    pub hotwords: Vec<String>,
}

/// What the voice bridge is asked to do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Command {
    /// Take the call that rings (`BridgeEvent::Inbound`) and run it by `plan`, as a dialled call
    /// once it is answered.
    Answer {
        plan: CallPlan,
        #[serde(default)]
        script: DialScript,
    },
    Dial {
        to_e164: String,
        plan: CallPlan,
        #[serde(default)]
        script: DialScript,
    },
    Say {
        seq: u32,
        text: String,
        allow_barge_in: bool,
    },
    Play {
        seq: u32,
        clip: PlayKind,
        index: u8,
        text: String,
    },
    Record {
        start: bool,
    },
    Transfer {
        to: String,
    },
    /// Puts the caller on hold (music, nothing heard) or takes them off it.
    Hold {
        on: bool,
    },
    /// Sets the caller aside with music and rings the rep's extension `to` onto the call; `None`
    /// ends the consultation (the rep's line is hung up, the caller is back).
    Consult {
        to: Option<String>,
    },
    /// Presses `keys` towards the person called (a menu on their side).
    Keys {
        keys: String,
    },
    /// Rings the supervisor's extension `to` and lets them hear the call, unheard; `None` ends it.
    Monitor {
        to: Option<String>,
    },
    /// Brings the caller back while the rep stays: the three of them talk.
    Join,
    /// The agent leaves a call a rep was brought onto: the caller and the rep go on without it.
    Leave,
    Hangup,
}

impl Command {
    /// The sentence the command has played, if it plays one.
    pub fn text(&self) -> Option<&str> {
        match self {
            Command::Answer { plan, .. } => Some(&plan.opening),
            Command::Say { text, .. } | Command::Play { text, .. } => Some(text),
            _ => None,
        }
    }
}

/// The outcome of applying one event or action: the commands for the bridge, the turns to
/// append, and a played sentence the caller cut (its turn and the character), if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub commands: Vec<Command>,
    pub turns: Vec<Turn>,
    pub interrupted: Option<(u32, u32)>,
}

/// Why an agent's action is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    #[error("the call is not live")]
    NotLive,
    #[error("the sentence is empty")]
    EmptyText,
    #[error("the sentence is longer than 600 characters")]
    TextTooLong,
    #[error("only an agent-driven call takes sentences")]
    NotAgentCall,
    #[error("the caller is on hold")]
    OnHold,
    #[error("the call is not recorded")]
    NotRecorded,
    #[error("the call policy has no csat_question")]
    NoQuestion,
    #[error("a score is 1 to 5")]
    BadScore,
    #[error("the remark is longer than 500 characters")]
    CommentTooLong,
    #[error("an agent's call keeps its own log")]
    AgentCall,
    #[error("the call has not ended")]
    NotEnded,
    #[error("a transcript is 1 to 500 lines of 1 to 2000 characters")]
    BadTranscript,
    #[error("a rep is already on the call")]
    Consulting,
    #[error("no rep is on the call")]
    NoConsult,
    #[error("the rep has not answered")]
    RepNotAnswered,
    #[error("1 to 32 keys: 0 to 9, * and #")]
    BadKeys,
    #[error("somebody already listens in on the call")]
    Monitored,
}

impl CallSession {
    /// The next turn number, consumed.
    pub(crate) fn seq(&mut self) -> u32 {
        let seq = self.clock.next_seq;
        self.clock.next_seq += 1;
        seq
    }

    pub(crate) fn turn(
        &mut self,
        at: OffsetDateTime,
        kind: TurnKind,
        text: impl Into<String>,
        meta: TurnMeta,
    ) -> Turn {
        Turn {
            seq: self.seq(),
            at,
            kind,
            text: text.into(),
            meta,
        }
    }

    /// Marks the session ended now with `cause` (keeping a cause already set by a scripted
    /// ending), and its duration from the answer.
    pub(crate) fn finish(&mut self, cause: EndCause, now: OffsetDateTime) {
        self.state = CallState::Ended;
        self.ended_at.get_or_insert(now);
        self.end_cause.get_or_insert(cause);
        if let (Some(answered), Some(ended)) = (self.answered_at, self.ended_at) {
            let secs = (ended - answered).whole_seconds().max(0);
            self.duration_s = Some(u32::try_from(secs).unwrap_or(u32::MAX));
        }
        self.clock.owed_since = None;
        self.clock.awaiting_caller_since = None;
        self.incall.monitor = None;
    }

    fn is_agent(&self) -> bool {
        self.mode == CallMode::Agent
    }
}

fn ms(d: time::Duration) -> u32 {
    u32::try_from(d.whole_milliseconds().max(0)).unwrap_or(u32::MAX)
}

/// The failure line of a call the PBX took and then could not start: nobody's phone rang.
pub const NOT_STARTED: &str = "permanent: pbx: the call was not started";

/// The end cause of a hangup the counterpart's side reported with `cause`, before or after the
/// call was answered.
fn hangup_cause(cause: &str, answered: bool) -> EndCause {
    let cause = cause.trim().to_ascii_lowercase();
    if answered {
        return EndCause::CallerHangup;
    }
    match cause.as_str() {
        "busy" | "user_busy" => EndCause::Busy,
        "not_started" => EndCause::Failed(NOT_STARTED.into()),
        "failed" | "error" | "congestion" | "unavailable" => {
            EndCause::Failed(format!("transient: bridge: {cause}"))
        }
        _ => EndCause::NoAnswer,
    }
}

/// Applies `event`, reported at `now`, to `session` (see the module docs). An ended session takes
/// nothing more but a turn's trace; a partial utterance is not logged.
pub fn reduce(
    session: &mut CallSession,
    event: &BridgeEvent,
    now: OffsetDateTime,
    policy: &CallPolicy,
) -> Step {
    let mut step = Step::default();
    // A turn's trace is kept whenever it arrives: the bridge times the last turn to its end and
    // reports it after the line closed, and the core may have ended the call before that. It
    // changes nothing else.
    if let BridgeEvent::Trace { trace } = event {
        if session.metrics.traces.len() < MAX_TRACES {
            session.metrics.traces.push(trace.clone());
        }
        return step;
    }
    if session.state == CallState::Ended {
        return step;
    }
    match event {
        BridgeEvent::Inbound { .. } | BridgeEvent::Ringing => {
            if matches!(session.state, CallState::Planned | CallState::Dialing) {
                session.state = CallState::Ringing;
            }
        }
        BridgeEvent::Answered => {
            if session.answered_at.is_some() {
                return step;
            }
            session.answered_at = Some(now);
            session.state = CallState::Live;
            step.turns.push(session.turn(
                now,
                TurnKind::Event {
                    name: "answered".into(),
                },
                "",
                TurnMeta::default(),
            ));
            if !session.is_agent() {
                return step;
            }
            // A call taken only to say why nobody takes it: its plan has no opening, the closing
            // is the sentence, and the line closes after it.
            if session
                .plan
                .as_ref()
                .is_some_and(|p| p.opening.trim().is_empty())
            {
                let closing = end(session, EndCause::Announced, now);
                step.turns.extend(closing.turns);
                step.commands.extend(closing.commands);
                return step;
            }
            if session.recording == RecordingState::Pending && policy.may_record() {
                let text = policy.recording_announcement.clone();
                let turn = session.turn(
                    now,
                    TurnKind::Say {
                        by: Speaker::Script,
                    },
                    text.clone(),
                    TurnMeta::default(),
                );
                session.clock.announcement_seq = Some(turn.seq);
                step.commands.push(Command::Play {
                    seq: turn.seq,
                    clip: PlayKind::Announcement,
                    index: 0,
                    text,
                });
                step.turns.push(turn);
            }
            if let Some(opening) = session.plan.as_ref().map(|p| p.opening.clone()) {
                let turn = session.turn(
                    now,
                    TurnKind::Say {
                        by: Speaker::Script,
                    },
                    opening.clone(),
                    TurnMeta::default(),
                );
                step.commands.push(Command::Play {
                    seq: turn.seq,
                    clip: PlayKind::Opening,
                    index: 0,
                    text: opening,
                });
                step.turns.push(turn);
                session.clock.awaiting_caller_since = Some(now);
            }
        }
        BridgeEvent::Utterance {
            text,
            is_final,
            confidence,
            stt_ms,
        } => {
            if !is_final || text.trim().is_empty() || session.incall.held {
                return step;
            }
            if is_machine(session, text, now, policy) {
                session.incall.machine = true;
                step.turns.push(session.turn(
                    now,
                    TurnKind::Utterance,
                    text.clone(),
                    TurnMeta::default(),
                ));
                step.turns.push(session.turn(
                    now,
                    TurnKind::Event {
                        name: "machine".into(),
                    },
                    "",
                    TurnMeta::default(),
                ));
                session.outcome.get_or_insert(CallOutcome::Voicemail);
                // Hung up without a word, or the rule's message is left in place of the closing.
                let message = match policy.machine.then {
                    MachineThen::LeaveMessage => policy.machine.message.clone(),
                    MachineThen::HangUp => String::new(),
                };
                let closing = end_saying(session, EndCause::Machine, now, Some(message));
                step.turns.extend(closing.turns);
                step.commands.extend(closing.commands);
                return step;
            }
            if let Some(stt) = stt_ms {
                session.metrics.stt_ms.push(*stt);
            }
            session.metrics.turns += 1;
            step.turns.push(session.turn(
                now,
                TurnKind::Utterance,
                text.clone(),
                TurnMeta {
                    confidence: *confidence,
                    stt_ms: *stt_ms,
                    ..TurnMeta::default()
                },
            ));
            session.clock.owed_since = Some(now);
            session.clock.holding_in_turn = 0;
            session.clock.awaiting_caller_since = None;
            session.clock.silence_noted = false;
            session.clock.agent_continues_after = None;
            if session.state == CallState::Holding {
                session.state = CallState::Live;
            }
        }
        BridgeEvent::Dtmf { digit } => {
            step.turns
                .push(session.turn(now, TurnKind::Dtmf, digit.clone(), TurnMeta::default()));
            if session.incall.csat_asked
                && session.incall.csat.is_none()
                && let Some(score) = score_of(digit)
            {
                session.incall.csat = Some(Csat {
                    score,
                    by: CsatBy::Key,
                    comment: None,
                    at: now,
                });
                step.turns.push(session.turn(
                    now,
                    TurnKind::Event {
                        name: "csat".into(),
                    },
                    digit.clone(),
                    TurnMeta::default(),
                ));
            }
            session.clock.owed_since = Some(now);
            session.clock.holding_in_turn = 0;
            session.clock.awaiting_caller_since = None;
            session.clock.agent_continues_after = None;
        }
        BridgeEvent::Said {
            seq,
            interrupted_at_char,
            tts_ms,
        } => {
            if let Some(tts) = tts_ms {
                session.metrics.tts_ms.push(*tts);
            }
            if let Some(at) = interrupted_at_char {
                step.interrupted = Some((*seq, *at));
            }
            if session.clock.announcement_seq == Some(*seq)
                && session.recording == RecordingState::Pending
                && interrupted_at_char.is_none()
            {
                // The announcement was heard to its end: recording starts only now.
                step.commands.push(Command::Record { start: true });
                session.recording = RecordingState::Recording { file_ref: None };
            }
            if session.clock.agent_continues_after == Some(*seq) {
                // The agent said it would go on: its next sentence is owed from here.
                session.clock.agent_continues_after = None;
                session.clock.owed_since = Some(now);
                session.clock.holding_in_turn = 0;
            } else if session.clock.owed_since.is_none() {
                session.clock.awaiting_caller_since = Some(now);
                session.clock.silence_noted = false;
            }
        }
        BridgeEvent::Silence { .. } => {
            step.turns.push(session.turn(
                now,
                TurnKind::Event {
                    name: "silence".into(),
                },
                "",
                TurnMeta::default(),
            ));
        }
        BridgeEvent::Recording { file_ref } => {
            session.recording = RecordingState::Recording {
                file_ref: Some(file_ref.clone()),
            };
        }
        BridgeEvent::Hangup { cause } => {
            let cause = hangup_cause(cause, session.answered_at.is_some());
            step.turns.push(session.turn(
                now,
                TurnKind::Event {
                    name: "hangup".into(),
                },
                "",
                TurnMeta::default(),
            ));
            session.finish(cause, now);
        }
        BridgeEvent::Error { failure_line } => {
            let line: String = failure_line
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(MAX_FAILURE_CHARS)
                .collect();
            step.commands.push(Command::Hangup);
            session.finish(EndCause::Failed(line), now);
        }
        BridgeEvent::Phrase { set, index } => {
            // The text dialled with this call is logged, not the policy as it stands now (the owner
            // may have edited it since); the bridge sends none.
            if let Some(text) = session.phrases.text(*set, *index).map(str::to_owned) {
                step.turns
                    .push(session.turn(now, TurnKind::Holding, text, TurnMeta::default()));
            }
            // A filler or the long wait is this wait's holding phrase: the core does not play its
            // own over it.
            let covers = match set {
                PhraseSet::Filler => 1,
                PhraseSet::LongWait => 2,
                _ => 0,
            };
            if covers > 0 && session.clock.owed_since.is_some() {
                session.clock.holding_in_turn = session.clock.holding_in_turn.max(covers);
                session.metrics.holding_played = session.metrics.holding_played.saturating_add(1);
            }
        }
        BridgeEvent::Consult { state } => {
            let Some(consult) = session.incall.consult.as_mut() else {
                return step;
            };
            let name = match state {
                ConsultLine::Answered => {
                    if consult.state == ConsultState::Dialing {
                        consult.state = ConsultState::Talking;
                    }
                    "consult_answered"
                }
                ConsultLine::Ended => {
                    session.incall.consult = None;
                    // The caller is back with the agent, who owes them the next sentence.
                    session.clock.owed_since = Some(now);
                    session.clock.holding_in_turn = 0;
                    "consult_ended"
                }
            };
            step.turns.push(event_turn(session, name, now));
        }
        // Not in the call's log: the agent on the call has nothing to do about it.
        BridgeEvent::Monitor { state } => match state {
            ConsultLine::Answered => {
                if let Some(monitor) = session.incall.monitor.as_mut() {
                    monitor.listening = true;
                }
            }
            ConsultLine::Ended => session.incall.monitor = None,
        },
        // Kept above, whatever the session's state.
        BridgeEvent::Trace { .. } => {}
        BridgeEvent::CommandDone { .. } => {}
    }
    step
}

/// The agent's sentence `text`, played now: refused unless the call is agent-driven and live (or
/// holding), and the sentence 1 to 600 characters. The turn records the agent's reply latency.
/// With `expect_reply` the caller is waited for once it has been played; without, the agent owes
/// its next sentence from then on (the holding and fallback timers count again).
pub fn say(
    session: &mut CallSession,
    text: &str,
    allow_barge_in: bool,
    expect_reply: bool,
    now: OffsetDateTime,
) -> Result<Step, CallError> {
    if !session.is_agent() {
        return Err(CallError::NotAgentCall);
    }
    if !matches!(session.state, CallState::Live | CallState::Holding) {
        return Err(CallError::NotLive);
    }
    if session.incall.held {
        return Err(CallError::OnHold);
    }
    if text.trim().is_empty() {
        return Err(CallError::EmptyText);
    }
    if text.chars().count() > MAX_LINE_CHARS {
        return Err(CallError::TextTooLong);
    }
    let latency = session.clock.owed_since.map(|owed| ms(now - owed));
    if let Some(latency) = latency {
        session.metrics.agent_latency_ms.push(latency);
    }
    let turn = session.turn(
        now,
        TurnKind::Say { by: Speaker::Agent },
        text,
        TurnMeta {
            latency_ms: latency,
            ..TurnMeta::default()
        },
    );
    if let Some(latency_ms) = latency
        && session.metrics.agent_replies.len() < MAX_TRACES
    {
        session.metrics.agent_replies.push(AgentReply {
            seq: turn.seq,
            latency_ms,
        });
    }
    session.clock.owed_since = None;
    session.clock.holding_in_turn = 0;
    session.clock.awaiting_caller_since = None;
    session.clock.agent_continues_after = (!expect_reply).then_some(turn.seq);
    session.state = CallState::Live;
    Ok(Step {
        commands: vec![Command::Say {
            seq: turn.seq,
            text: text.to_owned(),
            allow_barge_in,
        }],
        turns: vec![turn],
        interrupted: None,
    })
}

/// Hands the caller over to PBX extension `to`: refused unless the call is agent-driven and live
/// (or holding). The bridge is asked to transfer the line, and the agent's part ends at once
/// (`transferred`), with no closing: the line goes on without the agent.
pub fn transfer(
    session: &mut CallSession,
    to: &str,
    now: OffsetDateTime,
) -> Result<Step, CallError> {
    if !session.is_agent() {
        return Err(CallError::NotAgentCall);
    }
    if !matches!(session.state, CallState::Live | CallState::Holding) {
        return Err(CallError::NotLive);
    }
    let turn = session.turn(
        now,
        TurnKind::Event {
            name: "transferred".into(),
        },
        "",
        TurnMeta::default(),
    );
    // A rep the agent already brought onto the call keeps it: the agent only leaves.
    let last = match session.incall.consult.take() {
        Some(c) if c.state == ConsultState::Dialing => {
            session.incall.consult = Some(c);
            return Err(CallError::RepNotAnswered);
        }
        Some(_) => Command::Leave,
        None => Command::Transfer { to: to.to_owned() },
    };
    // A supervisor's phone is let go first: the call may be on its way to it.
    let mut commands = vec![];
    if session.incall.monitor.is_some() {
        commands.push(Command::Monitor { to: None });
    }
    commands.push(last);
    session.incall.held = false;
    session.finish(EndCause::Transferred, now);
    Ok(Step {
        commands,
        turns: vec![turn],
        interrupted: None,
    })
}

/// The score a pressed key gives: `1` to `5`.
fn score_of(digit: &str) -> Option<u8> {
    digit
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|d| (1..=5).contains(d))
}

/// Whether the first thing the line said after the answer is an answering machine's greeting, by
/// the policy's machine rule: an agent's dialled call, nothing heard before, within 15 s of the
/// answer, and `words` words or more.
fn is_machine(session: &CallSession, text: &str, now: OffsetDateTime, policy: &CallPolicy) -> bool {
    policy.machine.detect
        && session.is_agent()
        && session.direction == CallDirection::Outbound
        && !session.incall.machine
        && session.metrics.turns == 0
        && session
            .answered_at
            .is_some_and(|a| now - a <= time::Duration::seconds(15))
        && text.split_whitespace().count() >= usize::from(policy.machine.words)
}

fn live_agent(session: &CallSession) -> Result<(), CallError> {
    if !session.is_agent() {
        return Err(CallError::NotAgentCall);
    }
    if !matches!(session.state, CallState::Live | CallState::Holding) {
        return Err(CallError::NotLive);
    }
    Ok(())
}

fn event_turn(session: &mut CallSession, name: &str, now: OffsetDateTime) -> Turn {
    session.turn(
        now,
        TurnKind::Event { name: name.into() },
        "",
        TurnMeta::default(),
    )
}

/// Puts the caller of a live agent's call on hold (`on`) or takes them off it: on hold nothing is
/// said to them (`say` is refused) or heard from them, and the agent's and the caller's silence
/// timers rest; off it, the agent owes its next sentence from `now`. Asking for the state the call
/// is already in changes nothing.
pub fn hold(session: &mut CallSession, on: bool, now: OffsetDateTime) -> Result<Step, CallError> {
    live_agent(session)?;
    if session.incall.consult.is_some() {
        return Err(CallError::Consulting);
    }
    if session.incall.held == on {
        return Ok(Step::default());
    }
    session.incall.held = on;
    session.clock.holding_in_turn = 0;
    session.clock.awaiting_caller_since = None;
    session.clock.agent_continues_after = None;
    session.clock.owed_since = (!on).then_some(now);
    session.state = CallState::Live;
    let turn = event_turn(session, if on { "hold" } else { "resumed" }, now);
    Ok(Step {
        commands: vec![Command::Hold { on }],
        turns: vec![turn],
        interrupted: None,
    })
}

/// Sets the caller of a live agent's call aside (music) and rings the rep's extension `to` onto
/// it: once the rep answers the agent talks with them alone, then brings the caller back
/// ([`join`]), leaves the two together ([`transfer`]) or sends the rep away ([`consult_end`]).
/// Refused while a rep is already on the call or the caller is on hold.
pub fn consult(
    session: &mut CallSession,
    to: &str,
    now: OffsetDateTime,
) -> Result<Step, CallError> {
    live_agent(session)?;
    if session.incall.consult.is_some() {
        return Err(CallError::Consulting);
    }
    if session.incall.held {
        return Err(CallError::OnHold);
    }
    session.incall.consult = Some(Consult {
        to_extension: to.to_owned(),
        state: ConsultState::Dialing,
    });
    session.clock.owed_since = None;
    session.clock.holding_in_turn = 0;
    session.clock.awaiting_caller_since = None;
    session.clock.agent_continues_after = None;
    session.state = CallState::Live;
    let turn = event_turn(session, "consult", now);
    Ok(Step {
        commands: vec![Command::Consult {
            to: Some(to.to_owned()),
        }],
        turns: vec![turn],
        interrupted: None,
    })
}

/// Sends the rep away: their line is hung up and the caller is back with the agent (the bridge
/// reports the consultation ended).
pub fn consult_end(session: &mut CallSession, _now: OffsetDateTime) -> Result<Step, CallError> {
    live_agent(session)?;
    if session.incall.consult.is_none() {
        return Err(CallError::NoConsult);
    }
    Ok(Step {
        commands: vec![Command::Consult { to: None }],
        ..Step::default()
    })
}

/// Brings the caller back while the rep stays: the three of them talk. Refused before the rep
/// answered.
pub fn join(session: &mut CallSession, now: OffsetDateTime) -> Result<Step, CallError> {
    live_agent(session)?;
    let Some(consult) = session.incall.consult.as_mut() else {
        return Err(CallError::NoConsult);
    };
    match consult.state {
        ConsultState::Dialing => return Err(CallError::RepNotAnswered),
        ConsultState::Joined => return Ok(Step::default()),
        ConsultState::Talking => consult.state = ConsultState::Joined,
    }
    session.clock.owed_since = Some(now);
    let turn = event_turn(session, "joined", now);
    Ok(Step {
        commands: vec![Command::Join],
        turns: vec![turn],
        interrupted: None,
    })
}

/// Presses `keys` (1 to 32 of `0` to `9`, `*` and `#`) towards the person on a live agent's call: a
/// menu that answered it. The log says that keys were pressed, never which.
pub fn keys(session: &mut CallSession, keys: &str, now: OffsetDateTime) -> Result<Step, CallError> {
    live_agent(session)?;
    let fits = (1..=32).contains(&keys.len())
        && keys
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'*' | b'#'));
    if !fits {
        return Err(CallError::BadKeys);
    }
    Ok(Step {
        commands: vec![Command::Keys {
            keys: keys.to_owned(),
        }],
        turns: vec![event_turn(session, "keys_pressed", now)],
        ..Step::default()
    })
}

/// Rings the supervisor's extension `to` and lets them hear a live agent's call, unheard; `None`
/// ends it. Refused while somebody already listens in; ending what nobody does changes nothing.
pub fn monitor(session: &mut CallSession, to: Option<&str>) -> Result<Step, CallError> {
    live_agent(session)?;
    match (to, &session.incall.monitor) {
        (Some(_), Some(_)) => return Err(CallError::Monitored),
        (None, None) => return Ok(Step::default()),
        _ => {}
    }
    session.incall.monitor = to.map(|to| Monitor {
        to_extension: to.to_owned(),
        listening: false,
    });
    Ok(Step {
        commands: vec![Command::Monitor {
            to: to.map(str::to_owned),
        }],
        ..Step::default()
    })
}

/// A supervisor's note to the agent on a live call: a turn of the call's log (`whisper`) the agent
/// reads as it listens, never said to the caller. The agent's and the caller's clocks go on.
pub fn whisper(
    session: &mut CallSession,
    text: &str,
    now: OffsetDateTime,
) -> Result<Step, CallError> {
    live_agent(session)?;
    let text = text.trim();
    if text.is_empty() {
        return Err(CallError::EmptyText);
    }
    if text.chars().count() > crate::plan::MAX_LINE_CHARS {
        return Err(CallError::TextTooLong);
    }
    let kind = TurnKind::Event {
        name: "whisper".into(),
    };
    let turn = session.turn(now, kind, text, TurnMeta::default());
    Ok(Step {
        turns: vec![turn],
        ..Step::default()
    })
}

/// Pauses (`on = false`) or resumes the recording of a live agent's call that is recorded: what
/// is said in between is not kept. Refused on a call that is not recorded.
pub fn record(session: &mut CallSession, on: bool, now: OffsetDateTime) -> Result<Step, CallError> {
    live_agent(session)?;
    if !matches!(session.recording, RecordingState::Recording { .. }) {
        return Err(CallError::NotRecorded);
    }
    if session.incall.recording_paused != on {
        return Ok(Step::default());
    }
    session.incall.recording_paused = !on;
    let name = if on {
        "recording_resumed"
    } else {
        "recording_paused"
    };
    let turn = event_turn(session, name, now);
    Ok(Step {
        commands: vec![Command::Record { start: on }],
        turns: vec![turn],
        interrupted: None,
    })
}

/// Asks the caller of a live agent's call to rate it by key: `question` (the policy's
/// `csat_question`) is played, and the next key from 1 to 5 is the score.
pub fn ask_csat(
    session: &mut CallSession,
    question: &str,
    now: OffsetDateTime,
) -> Result<Step, CallError> {
    live_agent(session)?;
    if session.incall.held {
        return Err(CallError::OnHold);
    }
    if question.trim().is_empty() {
        return Err(CallError::NoQuestion);
    }
    session.incall.csat_asked = true;
    let turn = session.turn(
        now,
        TurnKind::Say {
            by: Speaker::Script,
        },
        question,
        TurnMeta::default(),
    );
    session.clock.owed_since = None;
    session.clock.holding_in_turn = 0;
    session.clock.agent_continues_after = None;
    Ok(Step {
        commands: vec![Command::Play {
            seq: turn.seq,
            clip: PlayKind::Announcement,
            index: 0,
            text: question.to_owned(),
        }],
        turns: vec![turn],
        interrupted: None,
    })
}

/// Records the caller's rating of the call, whatever its state: `score` 1 to 5, a remark of at
/// most 500 characters. A later rating replaces an earlier one.
pub fn rate(
    session: &mut CallSession,
    score: u8,
    by: CsatBy,
    comment: Option<String>,
    now: OffsetDateTime,
) -> Result<(), CallError> {
    if !(1..=5).contains(&score) {
        return Err(CallError::BadScore);
    }
    let comment = comment
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty());
    if comment
        .as_ref()
        .is_some_and(|c| c.chars().count() > MAX_CSAT_COMMENT_CHARS)
    {
        return Err(CallError::CommentTooLong);
    }
    session.incall.csat = Some(Csat {
        score,
        by,
        comment,
        at: now,
    });
    Ok(())
}

/// Who spoke a line of a transcript written after a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Rep,
    Caller,
}

/// One line of a transcript written after a call: who said it, the words, and how many seconds
/// into the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpokenLine {
    pub who: Who,
    pub text: String,
    #[serde(default)]
    pub at_s: Option<u32>,
}

pub const MAX_TRANSCRIPT_LINES: usize = 500;
pub const MAX_TRANSCRIPT_LINE_CHARS: usize = 2000;

/// The turns of a transcript written after a rep's call (whoever transcribed its recording): each
/// line a turn, the rep's a sentence said, the caller's an utterance, timed from the answer (else
/// the start). Refused for an agent's call (its log is written as it is spoken) and before the
/// call ended.
pub fn transcribe(session: &mut CallSession, lines: &[SpokenLine]) -> Result<Vec<Turn>, CallError> {
    if session.is_agent() {
        return Err(CallError::AgentCall);
    }
    if session.state != CallState::Ended {
        return Err(CallError::NotEnded);
    }
    let fits = |l: &SpokenLine| {
        let n = l.text.trim().chars().count();
        (1..=MAX_TRANSCRIPT_LINE_CHARS).contains(&n)
    };
    if lines.is_empty() || lines.len() > MAX_TRANSCRIPT_LINES || !lines.iter().all(fits) {
        return Err(CallError::BadTranscript);
    }
    let from = session.answered_at.unwrap_or(session.started_at);
    let mut turns = Vec::with_capacity(lines.len());
    for l in lines {
        let at = from + time::Duration::seconds(i64::from(l.at_s.unwrap_or(0)));
        let kind = match l.who {
            Who::Rep => TurnKind::Say { by: Speaker::Rep },
            Who::Caller => TurnKind::Utterance,
        };
        turns.push(session.turn(at, kind, l.text.trim(), TurnMeta::default()));
    }
    Ok(turns)
}

/// Ends the session at `now` without waiting for the line: the bridge stopped reporting, or never
/// reported the end of a closing, or the caller recorded the call's outcome while its closing
/// plays. A cause a scripted ending already set is kept; nothing is sent to the bridge. An ended
/// session is left as it is.
pub fn close(session: &mut CallSession, cause: EndCause, now: OffsetDateTime) {
    if session.state != CallState::Ended {
        session.finish(cause, now);
    }
}

/// Ends the call with `cause`: an answered agent-driven call hears its plan's closing and is hung
/// up (the session is `Ending` until the bridge reports the hangup); any other live call is hung
/// up at once and ended; a planned one is ended without a command. An ended session is left as
/// it is.
pub fn end(session: &mut CallSession, cause: EndCause, now: OffsetDateTime) -> Step {
    end_saying(session, cause, now, None)
}

/// [`end`], with `instead` played in place of the plan's closing (`None`: the closing; an empty
/// sentence: nothing is played).
fn end_saying(
    session: &mut CallSession,
    cause: EndCause,
    now: OffsetDateTime,
    instead: Option<String>,
) -> Step {
    let mut step = Step::default();
    match session.state {
        CallState::Ended | CallState::Ending => return step,
        CallState::Planned => {
            session.finish(cause, now);
            return step;
        }
        _ => {}
    }
    let closing = session
        .plan
        .as_ref()
        .filter(|_| session.is_agent() && session.answered_at.is_some())
        .map(|p| instead.unwrap_or_else(|| p.closing.clone()))
        .filter(|text| !text.trim().is_empty());
    match closing {
        Some(text) => {
            let turn = session.turn(
                now,
                TurnKind::Say {
                    by: Speaker::Script,
                },
                text.clone(),
                TurnMeta::default(),
            );
            step.commands.push(Command::Play {
                seq: turn.seq,
                clip: PlayKind::Closing,
                index: 0,
                text,
            });
            step.turns.push(turn);
            step.commands.push(Command::Hangup);
            session.state = CallState::Ending;
            session.end_cause = Some(cause);
            session.clock.owed_since = None;
            session.clock.awaiting_caller_since = None;
            session.clock.closing_since = Some(now);
        }
        None => {
            if session.is_agent() {
                step.commands.push(Command::Hangup);
            }
            session.finish(cause, now);
        }
    }
    step
}

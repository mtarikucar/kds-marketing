//! Phone calls of a workspace (spec `2026-10-27-agent-voice-calls-design.md` §5): a call session
//! and its state machine, the plan the caller authored before dialing, the workspace's call
//! policy, the fence every placed call passes, and the timers that keep a slow or silent agent
//! from leaving a caller hanging. Pure rules: no provider, database or clock I/O; every function
//! takes the time it needs.
//!
//! The server never composes a sentence: every text a [`Command`] carries is the plan's, the
//! policy's, or one the agent passed to [`say`].

pub mod callee;
mod desk;
mod fence;
mod ids;
mod inbound;
pub mod line;
mod mask;
mod measures;
mod opening;
mod phrases;
mod plan;
mod policy;
mod put_back;
mod queue;
mod review;
mod session;
mod timers;
mod trace;
pub mod wire;

pub use desk::{
    Desk, DeskError, FieldDef, FieldKind, MAX_FIELDS, MAX_OUTCOMES, MAX_SCENARIOS, MAX_TOPICS,
    OutcomeDef, Scenario, ScenarioRef, check_fields,
};
pub use fence::{FenceInput, RelationshipEvidence, fence_call};
pub use ids::{CallCommandId, CallId};
pub use inbound::{
    Arrival, Decision, Holiday, Inbound, InboundCall, LocalMoment, MenuKey, OpenHours, Openness,
    Reason, Step as InboundStep, Target, check_hours, decide as decide_inbound, is_e164,
    local_moment, pick_worker,
};
pub use mask::mask_e164;
pub use measures::{
    CallFact, CameIn, LINE_SAMPLE, LineMeasure, MeasureInput, Measures, Placed, REPEAT_DAYS,
    SHORT_CALL_S, Slice, WorkerMeasure, measure, worker_of,
};
pub use opening::{
    CLOSING, TRANSCRIPT_NOTICE, disclosure, genitive, inbound_greeting, outbound_opening,
};
pub use phrases::{BridgePhrases, PhraseSet};
pub use plan::{
    CallPlan, MAX_CALL_DURATION_S, MAX_FALLBACK_LINES, MAX_HOLDING_LINES, MAX_HOTWORD_CHARS,
    MAX_HOTWORDS, MAX_LINE_CHARS, MAX_PLAN_HOTWORDS, PlanError, call_hotwords, is_language_code,
};
pub use policy::{
    CallPolicy, MAX_LANGUAGES, MAX_SUMMARY_CHARS, MachineRule, MachineThen, PolicyError, Targets,
};
pub use queue::{
    CALL_HOLD_MINUTES, DayTime, ItemState, MAX_ADD, MAX_QUEUES, MAX_SKILLS, Queue, QueueItem,
    QueueItemId, REFUSED_RETRY_MINUTES, TAKE_MINUTES, Worker, WorkerKind, WorkerState,
    check_skills, item_note,
};
pub use review::{Criterion, MAX_CRITERIA, Mark, Marked, Review, review};
pub use session::{
    BridgeEvent, CallDirection, CallError, CallMetrics, CallMode, CallOutcome, CallPurpose,
    CallSession, CallState, Command, Consult, ConsultLine, ConsultState, Csat, CsatBy, DialScript,
    EndCause, InCall, MAX_CSAT_COMMENT_CHARS, MAX_TRANSCRIPT_LINES, Monitor, NOT_STARTED, PlayKind,
    RecordingState, RefusalReason, Speaker, SpokenLine, Step, Turn, TurnClock, TurnKind, TurnMeta,
    Who, ask_csat, close, consult, consult_end, end, hold, join, keys, monitor, rate, record,
    reduce, say, transcribe, transfer, whisper,
};
pub use timers::{CLOSING_GRACE_S, MAX_RING_S, TimerAction, apply_timer, next_timer};
pub use trace::{
    AgentReply, BARGE_IN_P95_ALERT_MS, CONTENT_P95_ALERT_MS, EndpointBy, LatencySummary,
    MAX_TRACES, PERCEIVED_P95_ALERT_MS, Percentiles, TurnTrace, percentiles, summarize,
};

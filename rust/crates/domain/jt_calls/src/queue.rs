//! The call queues: lists of people to call, the workers who take them, and what becomes of an
//! item once its call ended. Jeeta keeps the list and its rules and never dials: a worker (a
//! person or an agent) asks for the next item, calls, and records how it went.
//!
//! A queue is one of the desk's records (`Desk::queues`); its items and the workers are rows of
//! their own.

use jt_capability::CapabilityId;
use jt_inbox::PersonId;
use jt_tenancy::WorkspaceId;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::desk::{DeskError, is_key};
use crate::ids::CallId;
use crate::inbound::{LocalMoment, OpenHours, within};
use crate::session::{CallOutcome, CallPurpose, RefusalReason};

pub const MAX_QUEUES: usize = 30;
pub const MAX_SKILLS: usize = 20;
/// The most people one `calls.queue_add` takes.
pub const MAX_ADD: usize = 200;
/// How long a taken item is the worker's before it returns to the queue untouched.
pub const TAKE_MINUTES: i64 = 15;
/// How long an item stays the worker's once its call was placed.
pub const CALL_HOLD_MINUTES: i64 = 120;
/// When an item whose call was refused for now (hours, attempts, the day's cap) is due again.
pub const REFUSED_RETRY_MINUTES: i64 = 60;
const MAX_NOTE_CHARS: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QueueItemId(pub Uuid);

/// A list of people to call for one purpose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Queue {
    pub key: String,
    pub name: String,
    pub purpose: CallPurpose,
    /// The scenario its calls follow.
    #[serde(default)]
    pub scenario: Option<String>,
    /// Only a worker holding this skill is handed its items; any worker when left out.
    #[serde(default)]
    pub skill: Option<String>,
    /// 0 to 9; a higher queue is served first.
    #[serde(default)]
    pub priority: u8,
    /// How many unanswered calls an item gets before it is closed (1 to 20).
    #[serde(default = "three")]
    pub max_attempts: u8,
    /// How long after an unanswered call the item is due again (1 minute to 30 days).
    #[serde(default = "four_hours")]
    pub retry_minutes: u32,
    /// A paused queue hands out no item.
    #[serde(default = "yes")]
    pub active: bool,
    /// The line its calls go over when the call names none, so a number is used for one purpose;
    /// a call the line cannot carry (an agent's on a PBX, a rep's on a voice bridge) goes as if
    /// none were set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<CapabilityId>,
}

fn three() -> u8 {
    3
}
fn four_hours() -> u32 {
    240
}
fn yes() -> bool {
    true
}

fn refuse(field: impl Into<String>, reason: &'static str) -> DeskError {
    DeskError {
        field: field.into(),
        reason,
    }
}

/// A skill's name: 1 to 40 characters, trimmed, no control character.
pub fn is_skill(skill: &str) -> bool {
    let n = skill.chars().count();
    (1..=40).contains(&n) && skill.trim() == skill && !skill.chars().any(char::is_control)
}

impl Queue {
    pub fn validate(&self, at: &str) -> Result<(), DeskError> {
        if !is_key(&self.key) {
            return Err(refuse(format!("{at}.key"), "bad_key"));
        }
        let n = self.name.trim().chars().count();
        if n == 0 || n > 60 || self.name.trim() != self.name {
            return Err(refuse(format!("{at}.name"), "bad_label"));
        }
        if self.skill.as_deref().is_some_and(|s| !is_skill(s)) {
            return Err(refuse(format!("{at}.skill"), "bad_skill"));
        }
        if self.priority > 9 {
            return Err(refuse(format!("{at}.priority"), "out_of_range"));
        }
        if !(1..=20).contains(&self.max_attempts) {
            return Err(refuse(format!("{at}.max_attempts"), "out_of_range"));
        }
        if !(1..=43_200).contains(&self.retry_minutes) {
            return Err(refuse(format!("{at}.retry_minutes"), "out_of_range"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    /// Due at `due_at`, nobody's.
    Waiting,
    /// A worker's until `taken_until`.
    Taken,
    /// Closed: the person was reached, or the attempts ran out (`closed_reason`).
    Done,
    /// Closed without a call being owed: the person refused, cannot be called, or was taken off.
    Dropped,
}

impl ItemState {
    pub fn key(self) -> &'static str {
        match self {
            ItemState::Waiting => "waiting",
            ItemState::Taken => "taken",
            ItemState::Done => "done",
            ItemState::Dropped => "dropped",
        }
    }

    pub fn from_key(key: &str) -> Option<ItemState> {
        [
            ItemState::Waiting,
            ItemState::Taken,
            ItemState::Done,
            ItemState::Dropped,
        ]
        .into_iter()
        .find(|s| s.key() == key)
    }

    pub fn is_open(self) -> bool {
        matches!(self, ItemState::Waiting | ItemState::Taken)
    }
}

/// One person on a queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueItem {
    pub id: QueueItemId,
    pub workspace_id: WorkspaceId,
    /// The queue's key.
    pub queue: String,
    pub person_id: PersonId,
    pub state: ItemState,
    #[serde(with = "time::serde::rfc3339")]
    pub due_at: OffsetDateTime,
    /// The queue's priority when the item was added.
    pub priority: u8,
    /// Calls made for it that reached nobody.
    pub attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The worker holding it ([`Worker::key`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_by: Option<String>,
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub taken_until: Option<OffsetDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_call: Option<CallId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_reason: Option<String>,
    /// The only worker it is handed to, once a manager gave it to somebody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_to: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// A note as it is kept: trimmed, `None` when blank; refused when too long.
pub fn item_note(note: Option<&str>) -> Result<Option<String>, DeskError> {
    let Some(text) = note.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > MAX_NOTE_CHARS || text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(refuse("note", "bad_text"));
    }
    Ok(Some(text.to_owned()))
}

impl QueueItem {
    /// Whether a worker may be handed it at `now`: waiting and due, or taken and left untouched
    /// past its hold.
    pub fn is_due(&self, now: OffsetDateTime) -> bool {
        match self.state {
            ItemState::Waiting => self.due_at <= now,
            ItemState::Taken => self.taken_until.is_some_and(|until| until <= now),
            ItemState::Done | ItemState::Dropped => false,
        }
    }

    /// Hands the item to `worker` for [`TAKE_MINUTES`].
    pub fn take(&mut self, worker: &str, now: OffsetDateTime) {
        self.state = ItemState::Taken;
        self.taken_by = Some(worker.to_owned());
        self.taken_until = Some(now + Duration::minutes(TAKE_MINUTES));
    }

    /// Gives the item to `worker` alone, due at `due_at`.
    pub fn assign(&mut self, worker: &str, due_at: OffsetDateTime) {
        self.requeue(due_at);
        self.assigned_to = Some(worker.to_owned());
    }

    /// Whether `worker` may be handed it: anybody, unless it was given to one.
    pub fn is_for(&self, worker: &str) -> bool {
        self.assigned_to.as_deref().is_none_or(|to| to == worker)
    }

    fn free(&mut self) {
        self.taken_by = None;
        self.taken_until = None;
    }

    /// Back to the queue, due at `due_at`.
    pub fn requeue(&mut self, due_at: OffsetDateTime) {
        self.state = ItemState::Waiting;
        self.due_at = due_at;
        self.free();
    }

    pub fn close(&mut self, state: ItemState, reason: &str) {
        self.state = state;
        self.closed_reason = Some(reason.to_owned());
        self.free();
    }

    /// Its call was placed: the worker keeps it for [`CALL_HOLD_MINUTES`].
    pub fn called(&mut self, call: CallId, now: OffsetDateTime) {
        self.last_call = Some(call);
        self.taken_until = Some(now + Duration::minutes(CALL_HOLD_MINUTES));
    }

    /// What becomes of the item once its call ended with `outcome`:
    /// - the person refused to be called: dropped (`refused`);
    /// - a callback was asked for: waiting again, due at `callback_at` (the follow-up's time) or
    ///   after the queue's retry time, the attempt not counted;
    /// - the person was reached: done (`reached`);
    /// - nobody was reached: one more attempt; done (`exhausted`) at the queue's limit, else
    ///   waiting again after the queue's retry time.
    pub fn after_call(
        &mut self,
        queue: &Queue,
        outcome: CallOutcome,
        callback_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) {
        let retry = now + Duration::minutes(i64::from(queue.retry_minutes));
        match outcome {
            CallOutcome::RefusedByCustomer => self.close(ItemState::Dropped, "refused"),
            CallOutcome::CallbackRequested => {
                self.requeue(callback_at.filter(|at| *at > now).unwrap_or(retry));
            }
            CallOutcome::Connected | CallOutcome::Appointment => {
                self.close(ItemState::Done, "reached");
            }
            CallOutcome::NoAnswer | CallOutcome::Voicemail | CallOutcome::Other => {
                self.attempts += 1;
                if self.attempts >= u32::from(queue.max_attempts) {
                    self.close(ItemState::Done, "exhausted");
                } else {
                    self.requeue(retry);
                }
            }
        }
    }

    /// What becomes of the item when the fence refused its call: a refusal that passes with time
    /// (the hours, the attempt rules, the day's cap, a busy or offline line, the budget) puts it
    /// back for [`REFUSED_RETRY_MINUTES`]; any other closes it with the refusal's key.
    pub fn after_refusal(&mut self, reason: RefusalReason, now: OffsetDateTime) {
        match reason {
            RefusalReason::OutsideWorkHours
            | RefusalReason::OutsideCalleeHours
            | RefusalReason::AttemptGap
            | RefusalReason::AttemptLimit
            | RefusalReason::DailyOpsCap
            | RefusalReason::BridgeOffline
            | RefusalReason::BridgeBusy
            | RefusalReason::BudgetExhausted
            | RefusalReason::WorkspaceInactive
            | RefusalReason::StrategyRequired => {
                self.requeue(now + Duration::minutes(REFUSED_RETRY_MINUTES));
            }
            other => self.close(ItemState::Dropped, other.key()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerState {
    Available,
    OnCall,
    Break,
    Offline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerKind {
    Human,
    Agent,
}

/// Who takes calls: a person or an agent, with what they can do and whether they are free.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worker {
    /// `user:<id>` or `agent:<connection id>`.
    pub key: String,
    pub kind: WorkerKind,
    pub state: WorkerState,
    #[serde(default)]
    pub skills: Vec<String>,
    /// A rep's PBX extension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// Since when the worker is in this state.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// How the worker's time went by UTC day (`YYYY-MM-DD`), up to `since`; the last
    /// `KEPT_DAYS` days. What the occupancy is read from.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub days: BTreeMap<String, DayTime>,
    /// The worker's shift, in the time zone of the desk's opening hours; always on duty when
    /// empty. Outside it the worker is handed neither an item nor a call that came in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hours: Vec<OpenHours>,
    /// The last time a line rang the worker's own phone to prove it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tested: Option<crate::line::LineTest>,
}

/// The days of a worker's time that are kept.
const KEPT_DAYS: i64 = 200;

/// Seconds a worker spent in each state on one day (offline time is not kept).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DayTime {
    pub available_s: u32,
    pub on_call_s: u32,
    pub break_s: u32,
}

/// The UTC day `at` falls on, as [`Worker::days`] names it.
pub(crate) fn day_key(at: OffsetDateTime) -> String {
    let d = at.to_offset(time::UtcOffset::UTC).date();
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

impl Worker {
    /// The worker's time by day up to `now`, the state it is in included.
    pub fn times(&self, now: OffsetDateTime) -> BTreeMap<String, DayTime> {
        let mut days = self.days.clone();
        let mut from = self
            .since
            .max(now - Duration::days(KEPT_DAYS))
            .to_offset(time::UtcOffset::UTC);
        while self.state != WorkerState::Offline && from < now {
            let midnight = from.replace_time(time::Time::MIDNIGHT) + Duration::days(1);
            let until = midnight.min(now);
            let seconds = u32::try_from((until - from).whole_seconds()).unwrap_or(0);
            let day = days.entry(day_key(from)).or_default();
            match self.state {
                WorkerState::Available => day.available_s += seconds,
                WorkerState::OnCall => day.on_call_s += seconds,
                WorkerState::Break => day.break_s += seconds,
                WorkerState::Offline => {}
            }
            from = until.to_offset(time::UtcOffset::UTC);
        }
        let oldest = day_key(now - Duration::days(KEPT_DAYS));
        days.retain(|day, _| *day >= oldest);
        days
    }

    pub fn on_shift(&self, local: &LocalMoment) -> bool {
        self.hours.is_empty() || within(&self.hours, local)
    }

    /// Whether the worker may be handed an item of `queue`.
    pub fn fits(&self, queue: &Queue) -> bool {
        queue
            .skill
            .as_ref()
            .is_none_or(|skill| self.skills.contains(skill))
    }

    pub fn set_state(&mut self, state: WorkerState, now: OffsetDateTime) {
        if self.state != state {
            self.days = self.times(now);
            self.state = state;
            self.since = now;
        }
    }
}

/// The skills as they are kept: each a skill's name, no two alike, at most [`MAX_SKILLS`].
pub fn check_skills(skills: &[String]) -> Result<(), DeskError> {
    let mut seen = std::collections::BTreeSet::new();
    if skills.len() > MAX_SKILLS || !skills.iter().all(|s| is_skill(s) && seen.insert(s)) {
        return Err(refuse("skills", "bad_skill"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn queue() -> Queue {
        Queue {
            key: "renewals".into(),
            name: "Renewals".into(),
            purpose: CallPurpose::Service,
            scenario: None,
            skill: Some("sales".into()),
            priority: 5,
            max_attempts: 2,
            retry_minutes: 30,
            active: true,
            line: None,
        }
    }

    fn item(now: OffsetDateTime) -> QueueItem {
        QueueItem {
            id: QueueItemId(Uuid::nil()),
            workspace_id: WorkspaceId::from(Uuid::nil()),
            queue: "renewals".into(),
            person_id: PersonId::from(Uuid::nil()),
            state: ItemState::Waiting,
            due_at: now,
            priority: 5,
            attempts: 0,
            note: None,
            taken_by: None,
            taken_until: None,
            last_call: None,
            closed_reason: None,
            assigned_to: None,
            created_at: now,
        }
    }

    #[test]
    fn an_item_is_handed_out_when_due_and_again_when_left_untouched() {
        let now = datetime!(2026-12-20 10:00 UTC);
        let mut it = item(now + Duration::minutes(5));
        assert!(!it.is_due(now));
        assert!(it.is_due(now + Duration::minutes(5)));
        it.take("user:a", now);
        assert!(!it.is_due(now + Duration::minutes(TAKE_MINUTES - 1)));
        assert!(it.is_due(now + Duration::minutes(TAKE_MINUTES)));
    }

    #[test]
    fn an_item_given_to_a_worker_stays_theirs() {
        let now = datetime!(2026-12-20 10:00 UTC);
        let mut it = item(now);
        assert!(it.is_for("user:a") && it.is_for("user:b"));
        it.take("user:a", now);
        it.assign("user:b", now);
        assert!(it.is_due(now) && it.is_for("user:b") && !it.is_for("user:a"));
        // Also after a call that reached nobody.
        it.take("user:b", now);
        it.after_call(&queue(), CallOutcome::NoAnswer, None, now);
        assert!(!it.is_for("user:a"));
    }

    #[test]
    fn what_a_call_makes_of_its_item() {
        let now = datetime!(2026-12-20 10:00 UTC);
        let q = queue();
        let taken = || {
            let mut it = item(now);
            it.take("user:a", now);
            it
        };
        // Nobody reached: again after the retry time, closed at the limit.
        let mut it = taken();
        it.after_call(&q, CallOutcome::NoAnswer, None, now);
        assert_eq!(
            (it.state, it.attempts, it.due_at, it.taken_by.clone()),
            (ItemState::Waiting, 1, now + Duration::minutes(30), None)
        );
        it.take("user:a", now);
        it.after_call(&q, CallOutcome::Voicemail, None, now);
        assert_eq!(
            (it.state, it.closed_reason.as_deref()),
            (ItemState::Done, Some("exhausted"))
        );
        // Reached, refused, asked to be called back.
        let mut it = taken();
        it.after_call(&q, CallOutcome::Appointment, None, now);
        assert_eq!(
            (it.state, it.closed_reason.as_deref()),
            (ItemState::Done, Some("reached"))
        );
        let mut it = taken();
        it.after_call(&q, CallOutcome::RefusedByCustomer, None, now);
        assert_eq!(
            (it.state, it.closed_reason.as_deref()),
            (ItemState::Dropped, Some("refused"))
        );
        let mut it = taken();
        let at = now + Duration::days(2);
        it.after_call(&q, CallOutcome::CallbackRequested, Some(at), now);
        assert_eq!(
            (it.state, it.due_at, it.attempts),
            (ItemState::Waiting, at, 0)
        );
    }

    #[test]
    fn a_refused_call_waits_when_time_helps_and_closes_when_it_does_not() {
        let now = datetime!(2026-12-20 10:00 UTC);
        let mut it = item(now);
        it.take("user:a", now);
        it.after_refusal(RefusalReason::OutsideCalleeHours, now);
        assert_eq!(
            (it.state, it.due_at),
            (ItemState::Waiting, now + Duration::minutes(60))
        );
        it.take("user:a", now);
        it.after_refusal(RefusalReason::Suppressed, now);
        assert_eq!(
            (it.state, it.closed_reason.as_deref()),
            (ItemState::Dropped, Some("suppressed"))
        );
    }

    #[test]
    fn a_worker_is_handed_only_what_their_skills_fit() {
        let now = datetime!(2026-12-20 10:00 UTC);
        let mut worker = Worker {
            tested: None,
            key: "user:a".into(),
            kind: WorkerKind::Human,
            state: WorkerState::Available,
            skills: vec![],
            extension: None,
            since: now,
            days: BTreeMap::new(),
            hours: vec![],
        };
        assert!(!worker.fits(&queue()));
        worker.skills.push("sales".into());
        assert!(worker.fits(&queue()));
        assert!(check_skills(&["a".into(), "a".into()]).is_err());
    }
}

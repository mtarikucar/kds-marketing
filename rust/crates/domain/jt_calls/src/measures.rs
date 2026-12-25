//! How the workspace's calls went over a period: the measures a call centre is run by, read from
//! what each call left behind. A share is a percentage with one decimal; a measure nothing was
//! there to measure is left out (`None`), never zero. Which targets were missed is told with the
//! rest ([`Measures::missed`]), so every reader, a person or an agent, sees the same verdict.

use std::collections::{BTreeMap, BTreeSet};

use jt_capability::CapabilityId;
use jt_inbox::PersonId;
use jt_ledger::Actor;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::ids::CallId;
use crate::inbound::{InboundCall, LocalMoment, Reason};
use crate::policy::Targets;
use crate::queue::{DayTime, Worker};
use crate::review::Review;
use crate::session::{CallDirection, CallOutcome, CallSession, EndCause, InCall};

/// A caller who calls again inside this many days was not served the first time.
pub const REPEAT_DAYS: i64 = 7;
/// A dialled call hung up on inside this many seconds after the answer counts as short: a number
/// people take for spam gets many of them.
pub const SHORT_CALL_S: i64 = 10;
/// A line is judged once it has placed this many calls in the period, and in the one before.
pub const LINE_SAMPLE: u32 = 20;
/// The longest wrap-up counted: an outcome written days later is not work done meanwhile.
const MAX_WRAP_S: i64 = 3600;

/// What a measure reads of a call: [`CallSession`]'s own encoding without its turns' traces, its
/// plan and its texts.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CallFact {
    pub id: CallId,
    pub capability_id: CapabilityId,
    pub direction: CallDirection,
    #[serde(default)]
    pub person_id: Option<PersonId>,
    #[serde(default)]
    pub agent_connection_id: Option<jt_tenancy::AgentConnectionId>,
    pub placed_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub answered_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub ended_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub wrapped_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub end_cause: Option<EndCause>,
    #[serde(default)]
    pub outcome: Option<CallOutcome>,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub duration_s: Option<u32>,
    #[serde(default)]
    pub cost_minor: Option<i64>,
    #[serde(default)]
    pub incall: InCall,
    #[serde(default)]
    pub review: Option<Review>,
}

impl From<&CallSession> for CallFact {
    fn from(s: &CallSession) -> Self {
        CallFact {
            id: s.id,
            capability_id: s.capability_id,
            direction: s.direction,
            person_id: s.person_id,
            agent_connection_id: s.agent_connection_id,
            placed_by: s.placed_by.clone(),
            started_at: s.started_at,
            answered_at: s.answered_at,
            ended_at: s.ended_at,
            wrapped_at: s.wrapped_at,
            end_cause: s.end_cause.clone(),
            outcome: s.outcome,
            result: s.result.clone(),
            topic: s.topic.clone(),
            duration_s: s.duration_s,
            cost_minor: s.cost_minor,
            incall: s.incall.clone(),
            review: s.review.clone(),
        }
    }
}

/// Who held a call, as a worker's key: the agent connection it runs on, else whoever placed it.
/// A call that came in and no agent took is nobody's.
pub fn worker_of(
    direction: CallDirection,
    agent: Option<jt_tenancy::AgentConnectionId>,
    placed_by: &Actor,
) -> Option<String> {
    match (agent, direction, placed_by) {
        (Some(id), _, _) => Some(format!("agent:{id}")),
        (None, CallDirection::Inbound, _) => None,
        (None, _, Actor::Human { user_id }) => Some(format!("user:{user_id}")),
        (None, _, Actor::Agent { connection_id, .. }) => Some(format!("agent:{connection_id}")),
        (None, _, Actor::System { .. }) => None,
    }
}

impl CallFact {
    fn worker(&self) -> Option<String> {
        worker_of(self.direction, self.agent_connection_id, &self.placed_by)
    }

    /// Whether the line was really dialled: not refused by the fence, not failed on the way.
    fn dialled(&self) -> bool {
        !matches!(
            self.end_cause,
            Some(EndCause::Refused(_) | EndCause::Failed(_) | EndCause::BridgeOffline)
        )
    }

    fn reached(&self) -> bool {
        self.outcome
            .and_then(CallOutcome::reached)
            .unwrap_or(self.answered_at.is_some() && !self.incall.machine)
    }

    fn talk_s(&self) -> Option<i64> {
        let answered = self.answered_at?;
        self.duration_s
            .map(i64::from)
            .or_else(|| Some((self.ended_at? - answered).whole_seconds().max(0)))
    }

    fn wrap_s(&self) -> Option<i64> {
        self.answered_at?;
        Some(
            (self.wrapped_at? - self.ended_at?)
                .whole_seconds()
                .clamp(0, MAX_WRAP_S),
        )
    }
}

/// A running mean of whole numbers.
#[derive(Clone, Copy, Default)]
struct Mean {
    sum: i64,
    n: u32,
}

impl Mean {
    fn add(&mut self, value: Option<i64>) {
        if let Some(v) = value {
            self.sum += v;
            self.n += 1;
        }
    }

    fn seconds(self) -> Option<u32> {
        (self.n > 0)
            .then(|| u32::try_from((self.sum + i64::from(self.n) / 2) / i64::from(self.n)).ok())?
    }

    fn one_decimal(self) -> Option<f64> {
        (self.n > 0).then(|| round(self.sum as f64 / f64::from(self.n)))
    }
}

fn round(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn percent(part: u32, whole: u32) -> Option<f64> {
    (whole > 0).then(|| round(f64::from(part) * 100.0 / f64::from(whole)))
}

/// The calls placed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Placed {
    pub placed: u32,
    /// The person was reached (by the call's outcome, else because somebody answered).
    pub reached: u32,
    pub reached_percent: Option<f64>,
}

/// The calls that came in.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CameIn {
    /// Calls that came in while open and were not blocked, whose end is known.
    pub offered: u32,
    pub answered: u32,
    pub abandoned: u32,
    pub abandoned_percent: Option<f64>,
    /// Mean seconds until somebody answered.
    pub answer_s: Option<u32>,
    /// The service level: the share of the offered calls answered inside the target's seconds.
    pub service_percent: Option<f64>,
    /// Calls outside the hours or from a blocked number.
    pub turned_away: u32,
}

/// How many calls carry `key`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Slice {
    pub key: String,
    pub count: u32,
}

/// One worker's part.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkerMeasure {
    pub worker: String,
    pub calls: u32,
    pub reached: u32,
    pub handle_s: Option<u32>,
    pub csat: Option<f64>,
    /// The mean score of their reviewed calls.
    pub quality: Option<f64>,
    /// The share of the worker's ready time spent on calls.
    pub occupancy_percent: Option<f64>,
}

/// How one line's calls are taken: what a number's reputation shows in.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LineMeasure {
    pub capability_id: CapabilityId,
    pub placed: u32,
    pub answered_percent: Option<f64>,
    /// The same in the period before.
    pub before_percent: Option<f64>,
    /// The share of the answered calls hung up on inside [`SHORT_CALL_S`] seconds.
    pub short_percent: Option<f64>,
    /// People answer the line a third less than in the period before (both with at least
    /// [`LINE_SAMPLE`] calls): the number may be marked as spam.
    pub falling: bool,
}

/// See the module.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Measures {
    #[serde(with = "time::serde::rfc3339")]
    pub from: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub to: OffsetDateTime,
    pub targets: Targets,
    /// The targets missed: `service`, `abandoned`, `csat`, `quality`.
    pub missed: Vec<&'static str>,
    pub placed: Placed,
    pub came_in: CameIn,
    /// Mean seconds of talk, of wrap-up, and of both.
    pub talk_s: Option<u32>,
    pub wrap_s: Option<u32>,
    pub handle_s: Option<u32>,
    /// The share of the answered callers who did not call again inside [`REPEAT_DAYS`] days.
    pub first_contact_percent: Option<f64>,
    pub csat: Option<f64>,
    pub csat_answers: u32,
    /// The mean score of the reviewed calls, and how many were.
    pub quality: Option<f64>,
    pub reviewed: u32,
    pub cost_minor: i64,
    pub cost_per_reached_minor: Option<i64>,
    /// By the workspace's own outcome where the call has one, else by the built-in one.
    pub outcomes: Vec<Slice>,
    pub topics: Vec<Slice>,
    pub workers: Vec<WorkerMeasure>,
    pub lines: Vec<LineMeasure>,
    /// Calls by local weekday (Monday first) and hour.
    pub heat: Vec<Vec<u32>>,
}

/// What [`measure`] reads.
pub struct MeasureInput<'a> {
    pub from: OffsetDateTime,
    pub to: OffsetDateTime,
    pub targets: &'a Targets,
    /// The calls started in the period and in the one of the same length before it.
    pub calls: &'a [CallFact],
    /// The calls that came in during the period.
    pub arrivals: &'a [InboundCall],
    pub workers: &'a [Worker],
    /// A moment as the workspace's clock reads it.
    pub local: &'a dyn Fn(OffsetDateTime) -> LocalMoment,
}

fn slices(keys: impl Iterator<Item = String>) -> Vec<Slice> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for key in keys {
        *counts.entry(key).or_default() += 1;
    }
    let mut out: Vec<Slice> = counts
        .into_iter()
        .map(|(key, count)| Slice { key, count })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    out
}

fn came_in(arrivals: &[InboundCall], targets: &Targets) -> CameIn {
    let mut out = CameIn::default();
    let mut wait = Mean::default();
    let mut in_time = 0;
    for call in arrivals {
        if matches!(
            call.reason,
            Reason::Blocked | Reason::Holiday | Reason::Closed
        ) {
            out.turned_away += 1;
            continue;
        }
        let Some(answered) = call.answered else {
            continue;
        };
        out.offered += 1;
        if !answered {
            out.abandoned += 1;
            continue;
        }
        out.answered += 1;
        let waited = call
            .answered_at
            .map(|at| (at - call.at).whole_seconds().max(0));
        wait.add(waited);
        if waited.is_some_and(|s| s <= i64::from(targets.answer_within_s)) {
            in_time += 1;
        }
    }
    out.abandoned_percent = percent(out.abandoned, out.offered);
    out.answer_s = wait.seconds();
    // An answered call whose wait nobody told is neither in time nor late.
    out.service_percent = percent(in_time, wait.n + out.abandoned);
    out
}

fn first_contact(arrivals: &[InboundCall]) -> Option<f64> {
    let mut by_person: BTreeMap<PersonId, Vec<&InboundCall>> = BTreeMap::new();
    for call in arrivals {
        if let Some(person) = call.person_id {
            by_person.entry(person).or_default().push(call);
        }
    }
    let (mut served, mut once) = (0, 0);
    for calls in by_person.values() {
        for call in calls.iter().filter(|c| c.answered == Some(true)) {
            served += 1;
            let again = calls
                .iter()
                .any(|c| c.at > call.at && c.at - call.at <= Duration::days(REPEAT_DAYS));
            if !again {
                once += 1;
            }
        }
    }
    percent(once, served)
}

fn lines(now: &[&CallFact], before: &[&CallFact]) -> Vec<LineMeasure> {
    let taken = |calls: &[&CallFact], line: CapabilityId| {
        let mine: Vec<&CallFact> = calls
            .iter()
            .copied()
            .filter(|c| c.capability_id == line)
            .collect();
        let answered = mine.iter().filter(|c| c.answered_at.is_some()).count() as u32;
        let short = mine
            .iter()
            .filter(|c| c.talk_s().is_some_and(|s| s < SHORT_CALL_S))
            .count() as u32;
        (mine.len() as u32, answered, short)
    };
    let ids: BTreeSet<CapabilityId> = now.iter().map(|c| c.capability_id).collect();
    ids.into_iter()
        .map(|line| {
            let (placed, answered, short) = taken(now, line);
            let (placed_before, answered_before, _) = taken(before, line);
            let share = |a: u32, p: u32| f64::from(a) / f64::from(p.max(1));
            LineMeasure {
                capability_id: line,
                placed,
                answered_percent: percent(answered, placed),
                before_percent: percent(answered_before, placed_before),
                short_percent: percent(short, answered),
                falling: placed >= LINE_SAMPLE
                    && placed_before >= LINE_SAMPLE
                    && share(answered, placed) * 3.0 < share(answered_before, placed_before) * 2.0,
            }
        })
        .collect()
}

/// The share of `worker`'s ready time in the period spent on calls, by whole UTC days.
fn occupancy(worker: &Worker, from: OffsetDateTime, to: OffsetDateTime) -> Option<f64> {
    let first = crate::queue::day_key(from);
    let mut busy = DayTime::default();
    for (day, time) in worker.times(to) {
        if day >= first {
            busy.available_s += time.available_s;
            busy.on_call_s += time.on_call_s;
        }
    }
    percent(busy.on_call_s, busy.on_call_s + busy.available_s)
}

/// The period's measures.
pub fn measure(input: &MeasureInput<'_>) -> Measures {
    let of = |c: &&CallFact| c.direction == CallDirection::Outbound && c.dialled();
    let period: Vec<&CallFact> = input
        .calls
        .iter()
        .filter(|c| c.started_at >= input.from && c.started_at < input.to)
        .collect();
    let earlier: Vec<&CallFact> = input
        .calls
        .iter()
        .filter(|c| c.started_at < input.from)
        .filter(of)
        .collect();
    let out: Vec<&CallFact> = period.iter().copied().filter(of).collect();
    let reached = out.iter().filter(|c| c.reached()).count() as u32;
    let came = came_in(input.arrivals, input.targets);

    let (mut talk, mut wrap, mut handle, mut csat, mut quality) = (
        Mean::default(),
        Mean::default(),
        Mean::default(),
        Mean::default(),
        Mean::default(),
    );
    let handled = |c: &CallFact| c.talk_s().map(|t| t + c.wrap_s().unwrap_or(0));
    let score = |c: &CallFact| c.incall.csat.as_ref().map(|r| i64::from(r.score));
    let judged = |c: &CallFact| c.review.as_ref().map(|r| i64::from(r.score));
    for call in &period {
        quality.add(judged(call));
        talk.add(call.talk_s());
        wrap.add(call.wrap_s());
        handle.add(handled(call));
        csat.add(score(call));
    }

    let mut workers: BTreeMap<String, Vec<&CallFact>> = input
        .workers
        .iter()
        .map(|w| (w.key.clone(), vec![]))
        .collect();
    for call in period.iter().filter(|c| c.dialled()) {
        if let Some(key) = call.worker() {
            workers.entry(key).or_default().push(call);
        }
    }
    let workers = workers
        .into_iter()
        .map(|(key, calls)| {
            let (mut handle, mut csat, mut quality) =
                (Mean::default(), Mean::default(), Mean::default());
            for call in &calls {
                handle.add(handled(call));
                csat.add(score(call));
                quality.add(judged(call));
            }
            WorkerMeasure {
                calls: calls.len() as u32,
                reached: calls.iter().filter(|c| c.reached()).count() as u32,
                handle_s: handle.seconds(),
                csat: csat.one_decimal(),
                quality: quality.one_decimal(),
                occupancy_percent: input
                    .workers
                    .iter()
                    .find(|w| w.key == key)
                    .and_then(|w| occupancy(w, input.from, input.to)),
                worker: key,
            }
        })
        .collect();

    let mut heat = vec![vec![0u32; 24]; 7];
    let moments = out
        .iter()
        .map(|c| c.started_at)
        .chain(input.arrivals.iter().map(|a| a.at));
    for at in moments {
        let local = (input.local)(at);
        let day = usize::from(local.date.weekday().number_days_from_monday());
        let hour = usize::from(local.minute / 60).min(23);
        heat[day][hour] += 1;
    }

    let cost_minor: i64 = period.iter().filter_map(|c| c.cost_minor).sum();
    let csat_mean = csat.one_decimal();
    let mut missed = vec![];
    if came
        .service_percent
        .is_some_and(|p| p < f64::from(input.targets.service_percent))
    {
        missed.push("service");
    }
    if came
        .abandoned_percent
        .is_some_and(|p| p > f64::from(input.targets.abandoned_percent))
    {
        missed.push("abandoned");
    }
    if csat_mean.is_some_and(|c| c < f64::from(input.targets.csat)) {
        missed.push("csat");
    }
    let quality_mean = quality.one_decimal();
    if quality_mean.is_some_and(|q| q < f64::from(input.targets.quality)) {
        missed.push("quality");
    }
    Measures {
        from: input.from,
        to: input.to,
        targets: input.targets.clone(),
        missed,
        placed: Placed {
            placed: out.len() as u32,
            reached,
            reached_percent: percent(reached, out.len() as u32),
        },
        first_contact_percent: first_contact(input.arrivals),
        came_in: came,
        talk_s: talk.seconds(),
        wrap_s: wrap.seconds(),
        handle_s: handle.seconds(),
        csat: csat_mean,
        csat_answers: csat.n,
        quality: quality_mean,
        reviewed: quality.n,
        cost_minor,
        cost_per_reached_minor: (reached > 0 && cost_minor > 0)
            .then(|| cost_minor / i64::from(reached)),
        outcomes: slices(period.iter().filter_map(|c| {
            c.result
                .clone()
                .or_else(|| c.outcome.map(|o| o.key().to_owned()))
        })),
        topics: slices(period.iter().filter_map(|c| c.topic.clone())),
        workers,
        lines: lines(&out, &earlier),
        heat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inbound::{Target, local_moment};
    use crate::queue::{WorkerKind, WorkerState};
    use crate::session::{Csat, CsatBy};
    use time::macros::datetime;
    use uuid::Uuid;

    const T: OffsetDateTime = datetime!(2026-12-21 09:00 UTC);

    fn call(n: u128, at: OffsetDateTime, talk_s: Option<i64>) -> CallFact {
        CallFact {
            id: CallId(Uuid::from_u128(n)),
            capability_id: CapabilityId::from(Uuid::from_u128(1)),
            direction: CallDirection::Outbound,
            person_id: None,
            agent_connection_id: None,
            placed_by: Actor::Human {
                user_id: Uuid::from_u128(9).into(),
            },
            started_at: at,
            answered_at: talk_s.map(|_| at),
            ended_at: Some(at + Duration::seconds(talk_s.unwrap_or(0))),
            wrapped_at: None,
            review: None,
            end_cause: None,
            outcome: None,
            result: None,
            topic: None,
            duration_s: None,
            cost_minor: None,
            incall: InCall::default(),
        }
    }

    fn arrival(person: u128, at: OffsetDateTime, answered: Option<i64>) -> InboundCall {
        InboundCall {
            id: Uuid::nil(),
            workspace_id: jt_tenancy::WorkspaceId::from(Uuid::nil()),
            at,
            call_ref: None,
            person_id: Some(PersonId::from(Uuid::from_u128(person))),
            from: String::new(),
            key: None,
            reason: Reason::Otherwise,
            to: Target::HangUp,
            worker: None,
            queue_item: None,
            answered: Some(answered.is_some()),
            answered_at: answered.map(|s| at + Duration::seconds(s)),
        }
    }

    fn run(calls: &[CallFact], arrivals: &[InboundCall], workers: &[Worker]) -> Measures {
        measure(&MeasureInput {
            from: T,
            to: T + Duration::days(7),
            targets: &Targets::default(),
            calls,
            arrivals,
            workers,
            local: &|at| local_moment(at, 3 * 3600),
        })
    }

    #[test]
    fn nothing_to_measure_is_left_out_and_misses_no_target() {
        let m = run(&[], &[], &[]);
        assert_eq!(m.placed, Placed::default());
        assert_eq!(m.came_in, CameIn::default());
        assert_eq!(
            (m.handle_s, m.csat, m.first_contact_percent),
            (None, None, None)
        );
        assert!(m.missed.is_empty());
        assert_eq!(m.heat.iter().flatten().sum::<u32>(), 0);
    }

    #[test]
    fn a_call_is_measured_by_its_outcome_its_talk_and_its_wrap_up() {
        let mut talked = call(1, T, Some(100));
        talked.wrapped_at = Some(T + Duration::seconds(140));
        talked.cost_minor = Some(300);
        talked.topic = Some("Price".into());
        talked.result = Some("interested".into());
        talked.outcome = Some(CallOutcome::Connected);
        talked.incall.csat = Some(Csat {
            score: 3,
            by: CsatBy::Key,
            comment: None,
            at: T,
        });
        // A machine answered: the line was answered, the person not reached.
        let mut machine = call(2, T, Some(20));
        machine.outcome = Some(CallOutcome::Voicemail);
        // The fence refused it: never dialled.
        let mut refused = call(3, T, None);
        refused.end_cause = Some(EndCause::Refused(
            crate::session::RefusalReason::OutsideWorkHours,
        ));
        let m = run(&[talked, machine, refused], &[], &[]);
        assert_eq!((m.placed.placed, m.placed.reached), (2, 1));
        assert_eq!(m.placed.reached_percent, Some(50.0));
        assert_eq!(
            (m.talk_s, m.wrap_s, m.handle_s),
            (Some(60), Some(40), Some(80))
        );
        assert_eq!((m.cost_minor, m.cost_per_reached_minor), (300, Some(300)));
        assert_eq!((m.csat, m.csat_answers), (Some(3.0), 1));
        assert_eq!(m.missed, ["csat"]);
        assert_eq!(
            m.outcomes
                .iter()
                .map(|s| s.key.as_str())
                .collect::<Vec<_>>(),
            ["interested", "voicemail"]
        );
        assert_eq!(
            m.topics,
            [Slice {
                key: "Price".into(),
                count: 1
            }]
        );
        assert_eq!((m.workers.len(), m.workers[0].calls), (1, 2));
        // 09:00 UTC on a Monday is 12:00 three hours east.
        assert_eq!(m.heat[0][12], 2);
    }

    #[test]
    fn the_calls_that_came_in_give_service_level_abandonment_and_first_contact() {
        let mut closed = arrival(9, T, None);
        closed.reason = Reason::Closed;
        let mut unknown = arrival(8, T, None);
        unknown.answered = None;
        let m = run(
            &[],
            &[
                arrival(1, T, Some(10)),
                arrival(1, T + Duration::days(2), Some(30)),
                arrival(2, T, Some(20)),
                arrival(3, T, None),
                closed,
                unknown,
            ],
            &[],
        );
        let c = &m.came_in;
        assert_eq!(
            (c.offered, c.answered, c.abandoned, c.turned_away),
            (4, 3, 1, 1)
        );
        assert_eq!((c.answer_s, c.service_percent), (Some(20), Some(50.0)));
        assert_eq!(c.abandoned_percent, Some(25.0));
        // The first caller called again two days later.
        assert_eq!(m.first_contact_percent, Some(66.7));
        assert_eq!(m.missed, ["service", "abandoned"]);
    }

    #[test]
    fn a_line_people_stopped_answering_is_told() {
        let line = |from: OffsetDateTime, answered: u128| {
            (0..20).map(move |n| call(n, from, (n < answered).then_some(5)))
        };
        let calls: Vec<CallFact> = line(T - Duration::days(3), 12).chain(line(T, 7)).collect();
        let m = run(&calls, &[], &[]);
        let l = &m.lines[0];
        assert_eq!(
            (l.answered_percent, l.before_percent),
            (Some(35.0), Some(60.0))
        );
        assert_eq!(l.short_percent, Some(100.0));
        assert!(l.falling);
        // Too few calls say nothing about a number.
        assert!(!run(&calls[5..], &[], &[]).lines[0].falling);
    }

    #[test]
    fn a_worker_s_occupancy_is_the_share_of_ready_time_on_calls() {
        let mut worker = Worker {
            tested: None,
            key: "user:a".into(),
            kind: WorkerKind::Human,
            state: WorkerState::Available,
            skills: vec![],
            extension: None,
            since: T,
            days: BTreeMap::new(),
            hours: vec![],
        };
        worker.set_state(WorkerState::OnCall, T + Duration::hours(3));
        worker.set_state(WorkerState::Break, T + Duration::hours(4));
        worker.set_state(WorkerState::Offline, T + Duration::hours(5));
        let m = run(&[], &[], &[worker]);
        assert_eq!(m.workers[0].occupancy_percent, Some(25.0));
    }

    #[test]
    fn a_stored_session_is_read_as_a_fact() {
        let json = serde_json::json!({
            "id": Uuid::nil(), "capability_id": Uuid::nil(), "direction": "outbound",
            "person_id": null, "agent_connection_id": null,
            "placed_by": serde_json::to_value(Actor::Human { user_id: Uuid::nil().into() }).unwrap(),
            "started_at": "2026-12-21T09:00:00Z", "ended_at": null, "end_cause": null,
            "outcome": "connected", "duration_s": 5, "cost_minor": null, "state": "ended",
        });
        let fact: CallFact = serde_json::from_value(json).unwrap();
        assert!(fact.reached());
        assert_eq!(fact.worker(), Some(format!("user:{}", Uuid::nil())));
    }
}

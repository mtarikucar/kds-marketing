//! What happens to a call that comes in: the workspace's own rules (when it is open, the days it
//! is closed, the numbers it does not take, what each key of its menu leads to, where a caller
//! goes when nobody can answer) and the one function that reads them for one call.
//!
//! Jeeta answers no call here. The line that holds the call (a PBX, a bridge, an agent, anything
//! that can ask) asks what to do with it and carries the answer out; the answer names a route in
//! the line's own words (`code`), a number, a worker's extension, or one of the few things every
//! line knows (voicemail, a promise to call back, hanging up). Nothing here is a business's or a
//! country's: the rules start empty and a workspace without them is asked nothing.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};

use crate::desk::{DeskError, is_key};
use crate::queue::{Worker, WorkerState};

pub const MAX_HOURS: usize = 14;
pub const MAX_HOLIDAYS: usize = 60;
pub const MAX_BLOCKED: usize = 500;
pub const MAX_MENU: usize = 12;
const MAX_SAY_CHARS: usize = 300;
const MAX_LABEL_CHARS: usize = 60;
const MAX_CODE_CHARS: usize = 40;
const DAY_MINUTES: u16 = 24 * 60;

fn refuse(field: impl Into<String>, reason: &'static str) -> DeskError {
    DeskError {
        field: field.into(),
        reason,
    }
}

/// Where a call is sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    /// A route the line itself has (a group, an extension, an announcement), by the line's name
    /// for it.
    Line {
        code: String,
    },
    /// Another number, in E.164.
    Number {
        to: String,
    },
    /// A worker who is available now, the one waiting longest; only one holding `skill` when it
    /// is named. The answer carries the worker's extension.
    Worker {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skill: Option<String>,
    },
    /// The caller leaves a message.
    Voicemail,
    /// The caller is told they will be called back, and is put on the missed-call queue.
    Callback,
    HangUp,
}

impl Target {
    /// The stable name of the kind, e.g. `"voicemail"`.
    pub fn kind(&self) -> &'static str {
        match self {
            Target::Line { .. } => "line",
            Target::Number { .. } => "number",
            Target::Worker { .. } => "worker",
            Target::Voicemail => "voicemail",
            Target::Callback => "callback",
            Target::HangUp => "hang_up",
        }
    }

    /// Whether a call sent here reaches nobody: the caller is owed a call back when the
    /// workspace keeps a missed-call queue.
    pub fn reaches_nobody(&self) -> bool {
        matches!(self, Target::Voicemail | Target::Callback | Target::HangUp)
    }

    /// What the line is told: its own code for a route, the number, or the kind's name (a
    /// worker's extension is the decision's to tell).
    pub fn code(&self) -> &str {
        match self {
            Target::Line { code } => code,
            Target::Number { to } => to,
            other => other.kind(),
        }
    }

    fn validate(&self, at: &str) -> Result<(), DeskError> {
        match self {
            Target::Line { code } => {
                let n = code.chars().count();
                if n == 0
                    || n > MAX_CODE_CHARS
                    || code.trim() != code
                    || code.chars().any(char::is_control)
                {
                    return Err(refuse(format!("{at}.code"), "bad_code"));
                }
            }
            Target::Number { to } => {
                if !is_e164(to) {
                    return Err(refuse(format!("{at}.to"), "bad_number"));
                }
            }
            Target::Worker { skill } => {
                if skill.as_deref().is_some_and(|s| !is_key(s)) {
                    return Err(refuse(format!("{at}.skill"), "bad_key"));
                }
            }
            Target::Voicemail | Target::Callback | Target::HangUp => {}
        }
        Ok(())
    }
}

/// `+` and 7 to 15 digits.
pub fn is_e164(number: &str) -> bool {
    number.strip_prefix('+').is_some_and(|d| {
        (7..=15).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()) && !d.starts_with('0')
    })
}

/// What the caller hears and where the call goes next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Read to the caller first. May be empty.
    #[serde(default)]
    pub say: String,
    pub to: Target,
}

impl Step {
    fn validate(&self, at: &str) -> Result<(), DeskError> {
        if self.say.chars().count() > MAX_SAY_CHARS
            || self.say.trim() != self.say
            || self.say.chars().any(char::is_control)
        {
            return Err(refuse(format!("{at}.say"), "bad_text"));
        }
        self.to.validate(&format!("{at}.to"))
    }
}

impl Default for Step {
    fn default() -> Self {
        Step {
            say: String::new(),
            to: Target::Voicemail,
        }
    }
}

/// One key of the menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MenuKey {
    /// `0` to `9`, `*` or `#`.
    pub key: String,
    pub label: String,
    pub step: Step,
}

/// Hours the workspace takes calls on some days of the week.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenHours {
    /// 1 (Monday) to 7 (Sunday).
    pub days: Vec<u8>,
    /// `HH:MM`, local.
    pub from: String,
    /// `HH:MM`, local, after `from`; `24:00` is the end of the day.
    pub to: String,
}

/// A day the workspace is closed whatever its hours say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holiday {
    /// `YYYY-MM-DD`, local.
    pub date: String,
    #[serde(default)]
    pub name: String,
}

/// Minutes since midnight of an `HH:MM`.
fn minutes(text: &str) -> Option<u16> {
    let (h, m) = text.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (m < 60 && h * 60 + m <= DAY_MINUTES).then_some(h * 60 + m)
}

/// Hours as they are kept: at most 14, each on named days and ending after it begins.
pub fn check_hours(hours: &[OpenHours], at: &str) -> Result<(), DeskError> {
    if hours.len() > MAX_HOURS {
        return Err(refuse(at.to_owned(), "too_many"));
    }
    for (i, h) in hours.iter().enumerate() {
        let days: BTreeSet<u8> = h.days.iter().copied().collect();
        if days.is_empty()
            || days.len() != h.days.len()
            || days.iter().any(|d| !(1..=7).contains(d))
        {
            return Err(refuse(format!("{at}.{i}.days"), "bad_days"));
        }
        match (minutes(&h.from), minutes(&h.to)) {
            (Some(from), Some(to)) if from < to => {}
            _ => return Err(refuse(format!("{at}.{i}"), "bad_hours")),
        }
    }
    Ok(())
}

/// Whether `local` falls in one of `hours`.
pub(crate) fn within(hours: &[OpenHours], local: &LocalMoment) -> bool {
    let weekday = local.date.weekday().number_from_monday();
    hours.iter().any(|h| {
        h.days.contains(&weekday)
            && minutes(&h.from).is_some_and(|from| local.minute >= from)
            && minutes(&h.to).is_some_and(|to| local.minute < to)
    })
}

/// A `YYYY-MM-DD` as a date.
pub fn day(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let month = time::Month::try_from(m.parse::<u8>().ok()?).ok()?;
    Date::from_calendar_date(y.parse().ok()?, month, d.parse().ok()?).ok()
}

/// The workspace's rules for the calls that come in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Inbound {
    /// While off, a line that asks is told nothing and does what it would do by itself.
    pub active: bool,
    /// The IANA time zone the hours and holidays are read in.
    pub tz: String,
    /// When calls are taken; always when empty.
    pub hours: Vec<OpenHours>,
    pub holidays: Vec<Holiday>,
    /// Numbers that are not taken: a whole number in E.164, or its beginning ending with `*`.
    pub blocked: Vec<String>,
    /// What a caller is sent to when the workspace is closed.
    pub closed: Step,
    /// The keys of the menu.
    pub menu: Vec<MenuKey>,
    /// Where a call goes that pressed no key, or one the menu does not have.
    pub otherwise: Step,
    /// Where a caller Jeeta already knows goes without the menu; the menu when left out.
    pub known: Option<Step>,
    /// Where a call goes when its step asks for a worker and none is available.
    pub overflow: Step,
    /// The queue (one of the desk's) a caller who reached nobody is put on to be called back.
    pub missed_queue: Option<String>,
    /// The scenario (one of the desk's) an agent answers with on its own line; without one no
    /// agent answers a call that comes in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario: Option<String>,
}

impl Default for Inbound {
    fn default() -> Self {
        Inbound {
            active: false,
            tz: "UTC".into(),
            hours: vec![],
            holidays: vec![],
            blocked: vec![],
            closed: Step::default(),
            menu: vec![],
            otherwise: Step::default(),
            known: None,
            overflow: Step::default(),
            missed_queue: None,
            scenario: None,
        }
    }
}

impl Inbound {
    /// The rules' own shape. That the missed-call queue is one of the desk's is the desk's to
    /// check, and that the zone is one the clock knows is the caller's.
    pub fn validate(&self, at: &str) -> Result<(), DeskError> {
        let tz_ok = !self.tz.is_empty()
            && self.tz.len() <= 64
            && self
                .tz
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'));
        if !tz_ok {
            return Err(refuse(format!("{at}.tz"), "bad_tz"));
        }
        check_hours(&self.hours, &format!("{at}.hours"))?;
        if self.holidays.len() > MAX_HOLIDAYS {
            return Err(refuse(format!("{at}.holidays"), "too_many"));
        }
        let mut dates = BTreeSet::new();
        for (i, h) in self.holidays.iter().enumerate() {
            if day(&h.date).is_none() || !dates.insert(h.date.as_str()) {
                return Err(refuse(format!("{at}.holidays.{i}.date"), "bad_date"));
            }
            if h.name.chars().count() > MAX_LABEL_CHARS || h.name.chars().any(char::is_control) {
                return Err(refuse(format!("{at}.holidays.{i}.name"), "bad_label"));
            }
        }
        if self.blocked.len() > MAX_BLOCKED {
            return Err(refuse(format!("{at}.blocked"), "too_many"));
        }
        let mut seen = BTreeSet::new();
        for (i, b) in self.blocked.iter().enumerate() {
            let ok = match b.strip_suffix('*') {
                Some(head) => head.strip_prefix('+').is_some_and(|d| {
                    (1..=14).contains(&d.len()) && d.bytes().all(|c| c.is_ascii_digit())
                }),
                None => is_e164(b),
            };
            if !ok || !seen.insert(b.as_str()) {
                return Err(refuse(format!("{at}.blocked.{i}"), "bad_number"));
            }
        }
        if self.menu.len() > MAX_MENU {
            return Err(refuse(format!("{at}.menu"), "too_many"));
        }
        let mut keys = BTreeSet::new();
        for (i, m) in self.menu.iter().enumerate() {
            let key_ok = m.key.len() == 1
                && m.key
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'*' | b'#'));
            if !key_ok || !keys.insert(m.key.as_str()) {
                return Err(refuse(format!("{at}.menu.{i}.key"), "bad_menu_key"));
            }
            let n = m.label.trim().chars().count();
            if n == 0
                || n > MAX_LABEL_CHARS
                || m.label.trim() != m.label
                || m.label.chars().any(char::is_control)
            {
                return Err(refuse(format!("{at}.menu.{i}.label"), "bad_label"));
            }
            m.step.validate(&format!("{at}.menu.{i}"))?;
        }
        self.closed.validate(&format!("{at}.closed"))?;
        self.otherwise.validate(&format!("{at}.otherwise"))?;
        if let Some(known) = &self.known {
            known.validate(&format!("{at}.known"))?;
        }
        self.overflow.validate(&format!("{at}.overflow"))?;
        // What is fallen back to must not itself wait for a worker.
        if matches!(self.overflow.to, Target::Worker { .. }) {
            return Err(refuse(format!("{at}.overflow.to"), "overflow_needs_worker"));
        }
        if self.missed_queue.as_deref().is_some_and(|q| !is_key(q)) {
            return Err(refuse(format!("{at}.missed_queue"), "bad_key"));
        }
        if self.scenario.as_deref().is_some_and(|s| !is_key(s)) {
            return Err(refuse(format!("{at}.scenario"), "bad_key"));
        }
        Ok(())
    }

    /// Whether `number` is one the workspace does not take.
    pub fn blocks(&self, number: &str) -> bool {
        self.blocked.iter().any(|b| match b.strip_suffix('*') {
            Some(head) => number.starts_with(head),
            None => b == number,
        })
    }

    /// Whether calls are taken at this local moment.
    pub fn open_at(&self, local: &LocalMoment) -> Openness {
        let date = local.date.to_string();
        if self.holidays.iter().any(|h| h.date == date) {
            return Openness::Holiday;
        }
        if self.hours.is_empty() {
            return Openness::Open;
        }
        if within(&self.hours, local) {
            Openness::Open
        } else {
            Openness::Closed
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Openness {
    Open,
    Closed,
    Holiday,
}

/// A moment in the rules' own time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalMoment {
    pub date: Date,
    /// Minutes since local midnight.
    pub minute: u16,
}

/// One call asking where to go.
#[derive(Clone, Debug)]
pub struct Arrival<'a> {
    /// The caller's number in E.164, when the line told one that reads as a number.
    pub from: Option<&'a str>,
    /// The key the caller pressed, if any.
    pub key: Option<&'a str>,
    /// Whether the caller is a person Jeeta already has.
    pub known: bool,
    pub local: LocalMoment,
    /// Whether the call rings on an agent's own line (the voice bridge): an agent answers it
    /// there, and no extension is needed.
    pub agent_line: bool,
}

/// Why a call is sent where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Blocked,
    Holiday,
    Closed,
    Known,
    Menu,
    Otherwise,
    /// The step asked for a worker and none was available.
    Overflow,
}

impl Reason {
    pub fn key(self) -> &'static str {
        match self {
            Reason::Blocked => "blocked",
            Reason::Holiday => "holiday",
            Reason::Closed => "closed",
            Reason::Known => "known",
            Reason::Menu => "menu",
            Reason::Otherwise => "otherwise",
            Reason::Overflow => "overflow",
        }
    }

    pub fn from_key(key: &str) -> Option<Reason> {
        [
            Reason::Blocked,
            Reason::Holiday,
            Reason::Closed,
            Reason::Known,
            Reason::Menu,
            Reason::Otherwise,
            Reason::Overflow,
        ]
        .into_iter()
        .find(|r| r.key() == key)
    }
}

/// What the line is told to do with the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Decision {
    pub reason: Reason,
    /// Read to the caller first; empty when nothing is.
    pub say: String,
    pub to: Target,
    /// The worker the call is for, when the target is a worker: its key and its extension.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
}

impl Decision {
    /// Whether the caller reached nobody and was not turned away on purpose.
    pub fn missed(&self) -> bool {
        self.reason != Reason::Blocked && self.to.reaches_nobody()
    }

    /// What the line is told to do, in one word of its own: the worker's extension, else the
    /// target's code.
    pub fn code(&self) -> &str {
        self.extension.as_deref().unwrap_or_else(|| self.to.code())
    }

    fn of(reason: Reason, step: &Step) -> Decision {
        Decision {
            reason,
            say: step.say.clone(),
            to: step.to.clone(),
            worker: None,
            extension: None,
        }
    }
}

/// One call that came in, as the rules sent it: kept so the missed ones can be called back and
/// the hours, the menu and the overflow can be measured. The caller's number is kept masked; the
/// person, when Jeeta has one for the number, is kept by id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboundCall {
    pub id: uuid::Uuid,
    pub workspace_id: jt_tenancy::WorkspaceId,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The line's own id for the call, when it told one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person_id: Option<jt_inbox::PersonId>,
    /// The caller's number, masked.
    pub from: String,
    /// The pressed key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub reason: Reason,
    pub to: Target,
    /// The worker the call was for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    /// The item on the missed-call queue the call left behind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_item: Option<crate::queue::QueueItemId>,
    /// Whether somebody answered, once the line has said how the call ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<bool>,
    /// When somebody answered.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub answered_at: Option<OffsetDateTime>,
}

/// The available worker a call for `skill` goes to, holding the skill when one is asked, the one
/// available longest and on shift at `local`: one with an extension, or on an agent's own line an
/// agent.
pub fn pick_worker<'a>(
    workers: &'a [Worker],
    skill: Option<&str>,
    agent_line: bool,
    local: &LocalMoment,
) -> Option<&'a Worker> {
    workers
        .iter()
        .filter(|w| w.state == WorkerState::Available && w.on_shift(local))
        .filter(|w| {
            if agent_line {
                w.kind == crate::queue::WorkerKind::Agent
            } else {
                w.extension.is_some()
            }
        })
        .filter(|w| skill.is_none_or(|s| w.skills.iter().any(|have| have == s)))
        .min_by_key(|w| (w.since, w.key.clone()))
}

/// Where one call goes by the rules: a blocked number is hung up on; a closed day or hour sends
/// it to the closed step; a known caller goes to the known step when there is one; otherwise the
/// pressed key's step, or the `otherwise` step. A step that asks for a worker gets the one
/// available longest, and the overflow step when there is none. On an agent's own line every
/// call taken in open hours is for an agent, whatever line or number its step names.
pub fn decide(rules: &Inbound, arrival: &Arrival<'_>, workers: &[Worker]) -> Decision {
    if arrival.from.is_some_and(|n| rules.blocks(n)) {
        return Decision {
            reason: Reason::Blocked,
            say: String::new(),
            to: Target::HangUp,
            worker: None,
            extension: None,
        };
    }
    let first = match rules.open_at(&arrival.local) {
        Openness::Holiday => Decision::of(Reason::Holiday, &rules.closed),
        Openness::Closed => Decision::of(Reason::Closed, &rules.closed),
        Openness::Open => {
            let pressed = arrival
                .key
                .and_then(|k| rules.menu.iter().find(|m| m.key == k));
            match (pressed, &rules.known) {
                (Some(m), _) => Decision::of(Reason::Menu, &m.step),
                (None, Some(known)) if arrival.known && arrival.key.is_none() => {
                    Decision::of(Reason::Known, known)
                }
                _ => Decision::of(Reason::Otherwise, &rules.otherwise),
            }
        }
    };
    let open = matches!(
        first.reason,
        Reason::Menu | Reason::Known | Reason::Otherwise
    );
    let skill = match &first.to {
        Target::Worker { skill } => skill.clone(),
        _ if arrival.agent_line && open => None,
        _ => return first,
    };
    match pick_worker(
        workers,
        skill.as_deref(),
        arrival.agent_line,
        &arrival.local,
    ) {
        Some(worker) => Decision {
            worker: Some(worker.key.clone()),
            extension: worker.extension.clone(),
            to: Target::Worker { skill },
            ..first
        },
        None => Decision::of(Reason::Overflow, &rules.overflow),
    }
}

/// The local moment of `now` at a fixed offset from UTC (the caller resolves the zone).
pub fn local_moment(now: OffsetDateTime, offset_seconds: i32) -> LocalMoment {
    let local =
        now.to_offset(time::UtcOffset::UTC) + time::Duration::seconds(offset_seconds.into());
    LocalMoment {
        date: local.date(),
        minute: u16::from(local.hour()) * 60 + u16::from(local.minute()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::WorkerKind;
    use time::macros::datetime;

    fn rules() -> Inbound {
        Inbound {
            active: true,
            tz: "Europe/Berlin".into(),
            hours: vec![OpenHours {
                days: vec![1, 2, 3, 4, 5],
                from: "09:00".into(),
                to: "18:00".into(),
            }],
            holidays: vec![Holiday {
                date: "2026-12-25".into(),
                name: "Closed".into(),
            }],
            blocked: vec!["+4915100000000".into(), "+1900*".into()],
            closed: Step {
                say: "We are closed.".into(),
                to: Target::Voicemail,
            },
            menu: vec![
                MenuKey {
                    key: "1".into(),
                    label: "Sales".into(),
                    step: Step {
                        say: String::new(),
                        to: Target::Worker {
                            skill: Some("sales".into()),
                        },
                    },
                },
                MenuKey {
                    key: "2".into(),
                    label: "Support".into(),
                    step: Step {
                        say: String::new(),
                        to: Target::Line { code: "7".into() },
                    },
                },
            ],
            otherwise: Step {
                say: String::new(),
                to: Target::Line { code: "0".into() },
            },
            known: Some(Step {
                say: "Welcome back.".into(),
                to: Target::Worker { skill: None },
            }),
            overflow: Step {
                say: "We will call you back.".into(),
                to: Target::Callback,
            },
            missed_queue: Some("missed".into()),
            scenario: None,
        }
    }

    fn worker(key: &str, state: WorkerState, skills: &[&str], minute: u8) -> Worker {
        Worker {
            tested: None,
            key: key.into(),
            kind: WorkerKind::Human,
            state,
            skills: skills.iter().map(|s| (*s).to_owned()).collect(),
            extension: Some(format!("10{minute}")),
            since: datetime!(2026-12-21 08:00 UTC) + time::Duration::minutes(minute.into()),
            days: Default::default(),
            hours: vec![],
        }
    }

    /// Monday 2026-12-21, 10:00 local.
    fn monday() -> LocalMoment {
        local_moment(datetime!(2026-12-21 09:00 UTC), 3600)
    }

    fn arrival<'a>(from: &'a str, key: Option<&'a str>, known: bool) -> Arrival<'a> {
        Arrival {
            from: Some(from),
            key,
            known,
            local: monday(),
            agent_line: false,
        }
    }

    #[test]
    fn the_rules_read_their_own_shape() {
        assert!(rules().validate("inbound").is_ok());
        let mut r = rules();
        r.hours[0].to = "08:00".into();
        assert_eq!(r.validate("inbound").unwrap_err().reason, "bad_hours");
        let mut r = rules();
        r.hours[0].days = vec![0];
        assert_eq!(r.validate("inbound").unwrap_err().reason, "bad_days");
        let mut r = rules();
        r.holidays[0].date = "2026-02-30".into();
        assert_eq!(r.validate("inbound").unwrap_err().reason, "bad_date");
        let mut r = rules();
        r.blocked.push("0532".into());
        assert_eq!(r.validate("inbound").unwrap_err().reason, "bad_number");
        let mut r = rules();
        r.menu[1].key = "1".into();
        assert_eq!(r.validate("inbound").unwrap_err().reason, "bad_menu_key");
        let mut r = rules();
        r.overflow.to = Target::Worker { skill: None };
        assert_eq!(
            r.validate("inbound").unwrap_err().reason,
            "overflow_needs_worker"
        );
        let mut r = rules();
        r.otherwise.to = Target::Number { to: "12".into() };
        assert_eq!(
            r.validate("inbound").unwrap_err().field,
            "inbound.otherwise.to.to"
        );
        assert!(Inbound::default().validate("inbound").is_ok());
        // What is written is read back, and an unknown field anywhere is refused.
        let json = serde_json::to_value(rules()).unwrap();
        assert_eq!(
            serde_json::from_value::<Inbound>(json.clone()).unwrap(),
            rules()
        );
        assert_eq!(json["menu"][0]["step"]["to"]["kind"], "worker");
        let mut odd = json;
        odd["menu"][0]["step"]["extra"] = 1.into();
        assert!(serde_json::from_value::<Inbound>(odd).is_err());
    }

    #[test]
    fn a_blocked_number_is_hung_up_on_whole_or_by_its_beginning() {
        let r = rules();
        for from in ["+4915100000000", "+19005550100"] {
            let d = decide(&r, &arrival(from, Some("2"), false), &[]);
            assert_eq!((d.reason, d.to), (Reason::Blocked, Target::HangUp));
        }
        assert_eq!(
            decide(&r, &arrival("+4915111111111", Some("2"), false), &[]).reason,
            Reason::Menu
        );
    }

    #[test]
    fn closed_hours_and_holidays_send_the_call_to_the_closed_step() {
        let r = rules();
        let at = |now, offset| Arrival {
            from: Some("+4915111111111"),
            key: Some("2"),
            known: true,
            local: local_moment(now, offset),
            agent_line: false,
        };
        // Monday 18:00 local is already closed; 17:59 is open.
        let late = decide(&r, &at(datetime!(2026-12-21 17:00 UTC), 3600), &[]);
        assert_eq!(
            (late.reason, late.say.as_str()),
            (Reason::Closed, "We are closed.")
        );
        let open = decide(&r, &at(datetime!(2026-12-21 16:59 UTC), 3600), &[]);
        assert_eq!(open.reason, Reason::Menu);
        // Saturday.
        let weekend = decide(&r, &at(datetime!(2026-12-19 10:00 UTC), 3600), &[]);
        assert_eq!(weekend.reason, Reason::Closed);
        // The holiday is a Friday inside the hours; the local date decides, not the UTC one.
        let holiday = decide(&r, &at(datetime!(2026-12-25 10:00 UTC), 3600), &[]);
        assert_eq!(
            (holiday.reason, holiday.to),
            (Reason::Holiday, Target::Voicemail)
        );
        let eve = decide(&r, &at(datetime!(2026-12-24 23:30 UTC), 3600), &[]);
        assert_eq!(eve.reason, Reason::Holiday);
        // No hours at all: always open.
        let mut always = rules();
        always.hours.clear();
        assert_eq!(
            decide(&always, &at(datetime!(2026-12-19 02:00 UTC), 3600), &[]).reason,
            Reason::Menu
        );
    }

    #[test]
    fn a_key_leads_to_its_step_and_a_known_caller_skips_the_menu_only_without_a_key() {
        let r = rules();
        let support = decide(&r, &arrival("+4915111111111", Some("2"), true), &[]);
        assert_eq!(support.to, Target::Line { code: "7".into() });
        let unknown_key = decide(&r, &arrival("+4915111111111", Some("9"), true), &[]);
        assert_eq!(unknown_key.reason, Reason::Otherwise);
        let stranger = decide(&r, &arrival("+4915111111111", None, false), &[]);
        assert_eq!(stranger.to, Target::Line { code: "0".into() });
        let workers = [worker("user:a", WorkerState::Available, &[], 5)];
        let known = decide(&r, &arrival("+4915111111111", None, true), &workers);
        assert_eq!(
            (known.reason, known.say.as_str()),
            (Reason::Known, "Welcome back.")
        );
        assert_eq!(known.worker.as_deref(), Some("user:a"));
    }

    #[test]
    fn a_worker_step_takes_the_fitting_worker_available_longest_or_overflows() {
        let r = rules();
        let workers = [
            worker("user:late", WorkerState::Available, &["sales"], 9),
            worker("user:early", WorkerState::Available, &["sales"], 2),
            worker("user:other", WorkerState::Available, &["support"], 1),
            worker("user:busy", WorkerState::OnCall, &["sales"], 0),
        ];
        let d = decide(&r, &arrival("+4915111111111", Some("1"), false), &workers);
        assert_eq!(d.reason, Reason::Menu);
        assert_eq!(d.worker.as_deref(), Some("user:early"));
        assert_eq!(d.extension.as_deref(), Some("102"));

        let none = decide(
            &r,
            &arrival("+4915111111111", Some("1"), false),
            &workers[2..],
        );
        assert_eq!(
            (none.reason, none.to.clone()),
            (Reason::Overflow, Target::Callback)
        );
        assert_eq!(none.say, "We will call you back.");
        assert!(none.missed() && none.code() == "callback");
        assert_eq!(d.code(), "102");

        // A worker without an extension cannot be rung.
        let mut silent = worker("user:silent", WorkerState::Available, &["sales"], 0);
        silent.extension = None;
        assert_eq!(
            decide(&r, &arrival("+4915111111111", Some("1"), false), &[silent]).reason,
            Reason::Overflow
        );
    }

    #[test]
    fn on_an_agents_own_line_an_agent_takes_the_call_in_open_hours() {
        let mut agent = worker("agent:a", WorkerState::Available, &[], 5);
        agent.kind = WorkerKind::Agent;
        agent.extension = None;
        let rep = worker("user:r", WorkerState::Available, &[], 1);
        let workers = [rep, agent];
        let mut on_bridge = arrival("+4915111111111", None, false);
        on_bridge.agent_line = true;
        // The step names a line of the PBX; on the agent's line the agent answers, not the rep.
        let d = decide(&rules(), &on_bridge, &workers);
        assert_eq!(d.reason, Reason::Otherwise);
        assert_eq!(d.to, Target::Worker { skill: None });
        assert_eq!(d.worker.as_deref(), Some("agent:a"));
        // The same call asked by the PBX keeps its line.
        let d = decide(&rules(), &arrival("+4915111111111", None, false), &workers);
        assert_eq!(d.to, Target::Line { code: "0".into() });
        // No agent free: the overflow step.
        let d = decide(&rules(), &on_bridge, &workers[..1]);
        assert_eq!(d.reason, Reason::Overflow);
        // A blocked number is not taken on any line.
        let mut blocked = arrival("+4915100000000", None, false);
        blocked.agent_line = true;
        assert_eq!(decide(&rules(), &blocked, &workers).reason, Reason::Blocked);
    }
}

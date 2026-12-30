//! The çekim listesi: what Studio asks the owner to shoot or upload when it wants content but has
//! no eligible material (spec 2026-11-03 §4.6, D1, D11). Studio never borrows another olay's
//! material instead.
use crate::{IdeaId, OlayId, ShootRequestId, StudioError, olay::label_ok};
use jt_ledger::Actor;
use jt_strategy::HypothesisId;
use jt_tenancy::WorkspaceId;
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};

/// The longest request text, in characters.
pub const MAX_SHOOT_TEXT_CHARS: usize = 500;

/// Why the request exists. The system's reasons close themselves once their condition holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShootReason {
    /// A planned position found no anchor.
    SlotUnfilled {
        hypothesis_id: HypothesisId,
        content_type: String,
    },
    /// An occasion's window opens within its lead (or is open) and nothing of it is eligible.
    SeasonAhead { occasion: String, year: i32 },
    /// An occasion of the year has no dates yet.
    SeasonDatesMissing { occasion: String, year: i32 },
    /// A confirmed olay starts within the lead and has no anchor.
    OlayUpcoming { olay_id: OlayId },
    /// A planned idea is made from what the owner shoots for it.
    Idea { idea_id: IdeaId },
    /// Asked by a person or an agent.
    Requested,
}

impl ShootReason {
    pub fn is_system(&self) -> bool {
        !matches!(self, Self::Requested)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShootStatus {
    Open,
    Done,
    Dismissed,
}

impl ShootStatus {
    pub fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Done => "done",
            Self::Dismissed => "dismissed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShootRequest {
    pub id: ShootRequestId,
    pub workspace_id: WorkspaceId,
    /// Unique per workspace: the same need asks once.
    pub key: String,
    pub reason: ShootReason,
    /// What to shoot or upload, in Turkish, for the owner.
    pub text: String,
    /// The Istanbul Monday of the week it belongs to.
    #[serde(with = "crate::time_compat::date")]
    pub week_start: Date,
    pub status: ShootStatus,
    pub created_by: Actor,
    #[serde(with = "crate::time_compat")]
    pub created_at: OffsetDateTime,
    pub resolved_by: Option<Actor>,
    #[serde(default, with = "crate::time_compat::option")]
    pub resolved_at: Option<OffsetDateTime>,
    /// Who films it and when, and which reminder went out.
    #[serde(default, skip_serializing_if = "ShootPlan::is_empty")]
    pub plan: ShootPlan,
}

/// The longest name of who films, in characters.
pub const MAX_SHOOT_PERSON_CHARS: usize = 80;
/// How many days before the last day to film the reminders go out, the earliest first.
pub const SHOOT_REMINDER_DAYS: [i64; 2] = [7, 2];
/// How far ahead one filming day gathers what has to be shot.
pub const SHOOT_BATCH_DAYS: i64 = 28;

/// Who films: anyone at the business, with an account or without.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShootPerson {
    pub name: String,
    /// Where the reminders go; the people who run the workspace get them when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

/// The last reminder sent for a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShootReminder {
    /// The last day to film it told; another day is reminded of anew.
    #[serde(with = "crate::time_compat::date")]
    pub by: Date,
    /// Which of [`SHOOT_REMINDER_DAYS`] it was.
    pub days: i64,
}

/// What was settled about a request besides what to shoot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShootPlan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<ShootPerson>,
    /// The Istanbul day it is filmed on, when one was chosen.
    #[serde(
        default,
        with = "crate::time_compat::date_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub day: Option<Date>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminded: Option<ShootReminder>,
}

impl ShootPlan {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The plan once the last day to film is `last`: a chosen day after it is taken back.
    pub fn fitting(mut self, last: Date) -> Self {
        self.day = self.day.filter(|d| *d <= last);
        self
    }

    /// The reminder due on `today` for a shoot that has to be done by `by`; `None` when none is
    /// (too early, too late, or already sent for that day).
    pub fn reminder(&self, by: Date, today: Date) -> Option<ShootReminder> {
        let left = (by - today).whole_days();
        if left < 0 {
            return None;
        }
        let days = SHOOT_REMINDER_DAYS.into_iter().rev().find(|d| left <= *d)?;
        let sent = self.reminded.is_some_and(|r| r.by == by && r.days <= days);
        (!sent).then_some(ShootReminder { by, days })
    }
}

impl ShootRequest {
    pub fn validate(&self) -> Result<(), StudioError> {
        crate::require_id(self.id.0, "shoot_request_id")?;
        crate::require_id(self.workspace_id.0, "workspace_id")?;
        if self.key.is_empty() || self.key.len() > 240 || self.key.chars().any(char::is_control) {
            return Err(StudioError::InvalidMaterial("key"));
        }
        if !label_ok(&self.text, MAX_SHOOT_TEXT_CHARS, true) {
            return Err(StudioError::InvalidMaterial("text"));
        }
        if (self.status == ShootStatus::Open) != self.resolved_at.is_none()
            || self.resolved_at.is_some() != self.resolved_by.is_some()
        {
            return Err(StudioError::InvalidMaterial("status"));
        }
        if let Some(p) = &self.plan.person
            && !label_ok(&p.name, MAX_SHOOT_PERSON_CHARS, true)
        {
            return Err(StudioError::InvalidMaterial("person"));
        }
        Ok(())
    }
}

/// The key of a planned position's request, once per week.
pub fn slot_request_key(h: HypothesisId, content_type: &str, week_start: Date) -> String {
    format!("slot:{h}:{content_type}:{week_start}")
}

/// The key of an occasion's request, once per year.
pub fn season_request_key(occasion: &str, year: i32) -> String {
    format!("season:{occasion}:{year}")
}

/// The key of an upcoming olay's request.
pub fn olay_request_key(id: OlayId) -> String {
    format!("olay:{id}")
}

/// The key of an idea's request.
pub fn idea_request_key(id: IdeaId) -> String {
    format!("idea:{id}")
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `day` as text, e.g. "16 November".
pub fn day_words(day: Date) -> String {
    format!(
        "{} {}",
        day.day(),
        MONTHS[usize::from(u8::from(day.month())) - 1]
    )
}

/// The request text for a position with no anchor: the hypothesis title and what it needs.
pub fn slot_request_text(hypothesis_title: &str, content_type: &str, need: &str) -> String {
    let need = if need.is_empty() {
        String::new()
    } else {
        format!(" ({need})")
    };
    cut(format!(
        "No suitable material for “{hypothesis_title}”: upload a photo or video for {content_type}{need}."
    ))
}

/// The request text for an occasion opening on `start` with nothing eligible.
pub fn season_request_text(name: &str, start: Date) -> String {
    cut(format!(
        "The window for {name} opens on {}: upload product photos or video for this season.",
        day_words(start)
    ))
}

/// The request text for an occasion of `year` with no dates.
pub fn season_dates_text(name: &str, year: i32) -> String {
    cut(format!("Enter the {year} dates of {name} in the calendar."))
}

/// The request text for an olay starting on `start` with no anchor.
pub fn olay_request_text(title: &str, start: Date) -> String {
    cut(format!(
        "Upload a poster or a preparation photo for {title} on {}.",
        day_words(start)
    ))
}

fn cut(text: String) -> String {
    text.chars().take(MAX_SHOOT_TEXT_CHARS).collect()
}

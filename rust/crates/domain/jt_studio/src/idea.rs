//! The ideas module's own record (review 2026-12-19, "iş izi"): an idea is what a piece of content
//! will say, before anything is made. Every production starts from one: an agent or a person
//! proposes it, the system writes one for its own triggers (an account gone quiet, new materials,
//! a special day), and a production opened by hand writes its own. What happened to it after
//! (made, posted, measured) is read from the production it started, never stored twice.

use std::collections::BTreeMap;

use jt_strategy::HypothesisId;
use jt_tenancy::{AgentConnectionId, UserId, WorkspaceId};
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::{MAX_SHOOT_TEXT_CHARS, MaterialId, PostFormat, ids::IdeaId};

/// The most characters of an idea's title.
pub const MAX_IDEA_TITLE: usize = 160;
/// The most characters of its angle (what it says, how).
pub const MAX_IDEA_ANGLE: usize = 1_000;
/// The most characters of a short field: audience, goal metric, channel, reason.
pub const MAX_IDEA_SHORT: usize = 300;
/// The most records an idea names as its sources.
pub const MAX_IDEA_SOURCES: usize = 20;
/// The most materials an idea names to be made from.
pub const MAX_IDEA_MATERIALS: usize = 20;
/// How many days before its day a planned idea's production opens: time to make it, and the
/// longest lead a format needs before it goes out.
pub const IDEA_PREP_DAYS: i64 = 5;
/// How many days before its day what was shot for an idea has to be there: later, it cannot be
/// made in time (a reel alone goes out two days after it is finished).
pub const IDEA_SHOOT_DAYS: i64 = 3;
/// The most characters of a hook's pattern name.
pub const MAX_HOOK_PATTERN: usize = 60;
/// The most criteria a hook's score is split into.
pub const MAX_HOOK_CRITERIA: usize = 10;
/// The most openings an idea weighs beside the one it takes.
pub const MAX_HOOK_OPTIONS: usize = 10;
/// The highest score a hook, or one of its criteria, gets.
pub const MAX_HOOK_SCORE: u8 = 100;
/// How long an idea with the same title on the same topic counts as the same idea.
pub const IDEA_REPEAT_DAYS: i64 = 30;

/// Where an idea is in its life. Made, posted and measured are not states: they are read from the
/// production it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum IdeaStatus {
    /// Proposed, waiting for a decision.
    New,
    /// Chosen to be made.
    Accepted,
    /// A production was opened from it.
    InProduction,
    /// Put aside for later, with a reason.
    Parked,
    /// Turned down, with a reason.
    Rejected,
}

impl IdeaStatus {
    pub const ALL: [IdeaStatus; 5] = [
        Self::New,
        Self::Accepted,
        Self::InProduction,
        Self::Parked,
        Self::Rejected,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Accepted => "accepted",
            Self::InProduction => "in_production",
            Self::Parked => "parked",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// What a post is for: a month's plan holds all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdeaPurpose {
    /// Someone who never heard of the business learns what it does.
    Introduce,
    /// Someone who knows it is given something worth their time.
    Interest,
    /// Someone who is interested is asked to buy.
    Sell,
}

impl IdeaPurpose {
    pub const ALL: [IdeaPurpose; 3] = [Self::Introduce, Self::Interest, Self::Sell];
}

/// Who wrote an idea down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IdeaAuthor {
    Person {
        user_id: UserId,
    },
    Agent {
        connection_id: AgentConnectionId,
        user_id: UserId,
    },
    /// The system: the planner for one of its own triggers (floor, olay, …), or another part.
    System {
        component: String,
    },
}

/// How good a hook was judged before anything was made: a total out of 100, split by the
/// scorer's own criteria (clarity, curiosity, fit to the audience, …).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookScore {
    pub total: u8,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub criteria: BTreeMap<String, u8>,
    /// Why, in the scorer's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub by: IdeaAuthor,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The opening of a piece of content: the first words or seconds that make someone stay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdeaHook {
    pub text: String,
    /// The kind of opening it is (question, bold claim, before/after, …), in the workspace's own
    /// words: what the hook library groups by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// Its score; a hook whose text changed has none until it is scored again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<HookScore>,
}

/// An idea.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Idea {
    pub id: IdeaId,
    pub workspace_id: WorkspaceId,
    pub title: String,
    /// What it says and how: the angle, the hook, the reason it may work.
    #[serde(default)]
    pub angle: String,
    /// The knowledge base's topic it tests, when it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hypothesis_id: Option<HypothesisId>,
    /// Who it speaks to (a segment's key or a few words).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<String>,
    /// The format it is meant for, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<PostFormat>,
    /// The channel kind it is meant for (instagram, tiktok, …), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// What would show it worked (sales, messages, saves, …), in the proposer's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_metric: Option<String>,
    /// The records it came from (a trend, a learning, a customer's question, …).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Uuid>,
    /// Its hook, when it was written apart from the angle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<IdeaHook>,
    /// The Istanbul day it is planned to go out on: its place in the calendar's plan.
    #[serde(
        default,
        with = "crate::time_compat::date_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub day: Option<Date>,
    /// What has to be shot or uploaded before it can be made, for the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoot: Option<String>,
    /// What it is for, when it was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<IdeaPurpose>,
    /// The theme its month is told under, in a few words the ideas of that month share.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// The campaign it belongs to (`usecases::board`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign_id: Option<Uuid>,
    /// The series it is a part of (`usecases::board`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_id: Option<Uuid>,
    /// The other openings that were weighed against its hook.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hook_options: Vec<String>,
    /// What it rests on: a number that was measured, a question customers asked, a trend seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// The materials it is made from: named when it was planned, or uploaded for its shoot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material_ids: Vec<MaterialId>,
    pub status: IdeaStatus,
    /// Why it was parked or rejected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The production opened from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_id: Option<Uuid>,
    pub created_by: IdeaAuthor,
    pub revision: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Why an idea is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IdeaRefusal {
    #[error("title_required")]
    TitleRequired,
    #[error("too_long")]
    TooLong,
    #[error("too_many_sources")]
    TooManySources,
    #[error("reason_required")]
    ReasonRequired,
    #[error("status_change_not_allowed")]
    NotAllowed,
    #[error("hook_required")]
    HookRequired,
    #[error("hook_score_out_of_range")]
    ScoreOutOfRange,
    #[error("too_many_materials")]
    TooManyMaterials,
    #[error("hook_options")]
    HookOptions,
}

impl IdeaRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::TitleRequired => "title_required",
            Self::TooLong => "too_long",
            Self::TooManySources => "too_many_sources",
            Self::ReasonRequired => "reason_required",
            Self::NotAllowed => "status_change_not_allowed",
            Self::HookRequired => "hook_required",
            Self::ScoreOutOfRange => "hook_score_out_of_range",
            Self::TooManyMaterials => "too_many_materials",
            Self::HookOptions => "hook_options",
        }
    }
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

impl Idea {
    /// The rules every stored idea keeps.
    pub fn validate(&self) -> Result<(), IdeaRefusal> {
        if self.title.trim().is_empty() {
            return Err(IdeaRefusal::TitleRequired);
        }
        let short = [
            self.audience.as_deref(),
            self.goal_metric.as_deref(),
            self.channel.as_deref(),
            self.theme.as_deref(),
            self.basis.as_deref(),
            self.reason.as_deref(),
        ];
        if chars(&self.title) > MAX_IDEA_TITLE
            || chars(&self.angle) > MAX_IDEA_ANGLE
            || short
                .into_iter()
                .flatten()
                .any(|s| chars(s) > MAX_IDEA_SHORT)
        {
            return Err(IdeaRefusal::TooLong);
        }
        if self.sources.len() > MAX_IDEA_SOURCES {
            return Err(IdeaRefusal::TooManySources);
        }
        if self
            .shoot
            .as_deref()
            .is_some_and(|s| chars(s) > MAX_SHOOT_TEXT_CHARS)
        {
            return Err(IdeaRefusal::TooLong);
        }
        if self.material_ids.len() > MAX_IDEA_MATERIALS {
            return Err(IdeaRefusal::TooManyMaterials);
        }
        if self.hook_options.len() > MAX_HOOK_OPTIONS
            || self
                .hook_options
                .iter()
                .any(|h| h.trim().is_empty() || chars(h) > MAX_IDEA_SHORT)
        {
            return Err(IdeaRefusal::HookOptions);
        }
        if let Some(h) = &self.hook {
            if h.text.trim().is_empty() {
                return Err(IdeaRefusal::HookRequired);
            }
            if chars(&h.text) > MAX_IDEA_SHORT
                || h.pattern
                    .as_deref()
                    .is_some_and(|p| chars(p) > MAX_HOOK_PATTERN)
            {
                return Err(IdeaRefusal::TooLong);
            }
            if let Some(s) = &h.score {
                if s.total > MAX_HOOK_SCORE || s.criteria.values().any(|v| *v > MAX_HOOK_SCORE) {
                    return Err(IdeaRefusal::ScoreOutOfRange);
                }
                if s.criteria.len() > MAX_HOOK_CRITERIA
                    || s.criteria.keys().any(|k| chars(k) > MAX_HOOK_PATTERN)
                    || s.note.as_deref().is_some_and(|n| chars(n) > MAX_IDEA_SHORT)
                {
                    return Err(IdeaRefusal::TooLong);
                }
            }
        }
        if matches!(self.status, IdeaStatus::Parked | IdeaStatus::Rejected)
            && self.reason.as_deref().is_none_or(|r| r.trim().is_empty())
        {
            return Err(IdeaRefusal::ReasonRequired);
        }
        Ok(())
    }

    /// The key two ideas share when they are the same idea: the topic and the title's words,
    /// folded (case, Turkish letters, punctuation and spacing ignored).
    pub fn repeat_key(&self) -> String {
        let words = fold(&self.title);
        match self.hypothesis_id {
            Some(h) => format!("{}|{words}", h.0),
            None => format!("-|{words}"),
        }
    }

    /// Whether `other`, written before, makes this one a repeat: the same key within
    /// [`IDEA_REPEAT_DAYS`], and not turned down.
    pub fn repeats(&self, other: &Idea) -> bool {
        other.id != self.id
            && other.status != IdeaStatus::Rejected
            && other.repeat_key() == self.repeat_key()
            && self.created_at - other.created_at < time::Duration::days(IDEA_REPEAT_DAYS)
    }

    /// Moves it to `to` with `reason` (needed to park or reject): accept a new or parked idea,
    /// park or reject one not yet in production, bring a parked one back as new. Production is
    /// opened by [`Idea::started`], never here.
    pub fn decide(
        &mut self,
        to: IdeaStatus,
        reason: Option<String>,
        now: OffsetDateTime,
    ) -> Result<(), IdeaRefusal> {
        use IdeaStatus::*;
        let allowed = matches!(
            (self.status, to),
            (New | Parked, Accepted)
                | (New | Accepted, Parked)
                | (New | Accepted | Parked, Rejected)
                | (Parked, New)
        );
        if !allowed {
            return Err(IdeaRefusal::NotAllowed);
        }
        let mut next = self.clone();
        next.status = to;
        next.reason = reason.filter(|r| !r.trim().is_empty());
        next.updated_at = now;
        next.revision += 1;
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Whether nothing was made of it yet and it may still be: a new or accepted idea.
    pub fn is_open(&self) -> bool {
        matches!(self.status, IdeaStatus::New | IdeaStatus::Accepted)
    }

    /// Whether it is meant for an account of `kind`: its channel names that kind (`facebook` names
    /// a `facebook_page`), or it names none.
    pub fn is_for(&self, kind: &str) -> bool {
        channel_is(self.channel.as_deref(), kind)
    }

    /// Whether it waits for its shoot: something has to be shot, and nothing was uploaded yet.
    pub fn awaits_shoot(&self) -> bool {
        self.is_open() && self.shoot.is_some() && self.material_ids.is_empty()
    }

    /// Plans it: the day it goes out, what has to be shot for it, the materials it is made from.
    /// Once its production is open only its day moves; a parked or rejected idea is not planned.
    pub fn plan(
        &mut self,
        day: Option<Date>,
        shoot: Option<String>,
        material_ids: Vec<MaterialId>,
        now: OffsetDateTime,
    ) -> Result<(), IdeaRefusal> {
        let made_of_changes = shoot != self.shoot || material_ids != self.material_ids;
        let allowed =
            self.is_open() || (self.status == IdeaStatus::InProduction && !made_of_changes);
        if !allowed {
            return Err(IdeaRefusal::NotAllowed);
        }
        let mut next = self.clone();
        next.day = day;
        next.shoot = shoot;
        next.material_ids = material_ids;
        next.updated_at = now;
        next.revision += 1;
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Writes its hook (`text`, `pattern`) and, when `score` is given, how it was judged. A hook
    /// whose words changed loses the score it had: that score judged other words. Not once it is
    /// rejected.
    pub fn set_hook(
        &mut self,
        text: Option<String>,
        pattern: Option<String>,
        score: Option<HookScore>,
        now: OffsetDateTime,
    ) -> Result<(), IdeaRefusal> {
        if self.status == IdeaStatus::Rejected {
            return Err(IdeaRefusal::NotAllowed);
        }
        let mut next = self.clone();
        let old = next.hook.take();
        let text = match (text, &old) {
            (Some(t), _) => t.trim().to_owned(),
            (None, Some(o)) => o.text.clone(),
            (None, None) => return Err(IdeaRefusal::HookRequired),
        };
        let kept = old.filter(|o| o.text == text);
        next.hook = Some(IdeaHook {
            pattern: pattern
                .map(|p| fold(&p))
                .filter(|p| !p.is_empty())
                .or_else(|| kept.as_ref().and_then(|o| o.pattern.clone())),
            score: score.or_else(|| kept.and_then(|o| o.score)),
            text,
        });
        next.updated_at = now;
        next.revision += 1;
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// The hook's score, when it has one.
    pub fn hook_score(&self) -> Option<u8> {
        self.hook.as_ref()?.score.as_ref().map(|s| s.total)
    }

    /// Its making began outside the workspace's own production: a new or accepted idea only,
    /// once.
    pub fn started_elsewhere(&mut self, now: OffsetDateTime) -> Result<(), IdeaRefusal> {
        if !matches!(self.status, IdeaStatus::New | IdeaStatus::Accepted) || self.area_id.is_some()
        {
            return Err(IdeaRefusal::NotAllowed);
        }
        self.status = IdeaStatus::InProduction;
        self.reason = None;
        self.updated_at = now;
        self.revision += 1;
        Ok(())
    }

    /// A production was opened from it (`area_id`): a new or accepted idea only, once.
    pub fn started(&mut self, area_id: Uuid, now: OffsetDateTime) -> Result<(), IdeaRefusal> {
        if !matches!(self.status, IdeaStatus::New | IdeaStatus::Accepted) || self.area_id.is_some()
        {
            return Err(IdeaRefusal::NotAllowed);
        }
        self.status = IdeaStatus::InProduction;
        self.area_id = Some(area_id);
        self.reason = None;
        self.updated_at = now;
        self.revision += 1;
        Ok(())
    }
}

/// Whether `channel`, as an idea names it, is an account of `kind`: `facebook` names a
/// `facebook_page`; none named is any.
pub fn channel_is(channel: Option<&str>, kind: &str) -> bool {
    let Some(channel) = channel.map(fold).filter(|c| !c.is_empty()) else {
        return true;
    };
    fold(kind)
        .strip_prefix(&channel)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// `s` folded for comparing: lower case, Turkish letters to their Latin base, every run of other
/// characters one space.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    // 'İ' lowers to 'i' and a combining dot, which is dropped.
    for c in s
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| *c != '\u{307}')
    {
        let c = match c {
            'ı' | 'î' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' | 'û' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            'â' => 'a',
            c => c,
        };
        if c.is_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        } else {
            space = true;
        }
    }
    out
}

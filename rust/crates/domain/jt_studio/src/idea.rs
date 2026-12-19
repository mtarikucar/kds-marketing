//! The ideas module's own record (review 2026-12-19, "iş izi"): an idea is what a piece of content
//! will say, before anything is made. Every production starts from one: an agent or a person
//! proposes it, the system writes one for its own triggers (an account gone quiet, new materials,
//! a special day), and a production opened by hand writes its own. What happened to it after
//! (made, posted, measured) is read from the production it started, never stored twice.

use jt_strategy::HypothesisId;
use jt_tenancy::{AgentConnectionId, UserId, WorkspaceId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{PostFormat, ids::IdeaId};

/// The most characters of an idea's title.
pub const MAX_IDEA_TITLE: usize = 160;
/// The most characters of its angle (what it says, how).
pub const MAX_IDEA_ANGLE: usize = 1_000;
/// The most characters of a short field: audience, goal metric, channel, reason.
pub const MAX_IDEA_SHORT: usize = 300;
/// The most records an idea names as its sources.
pub const MAX_IDEA_SOURCES: usize = 20;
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
}

impl IdeaRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::TitleRequired => "title_required",
            Self::TooLong => "too_long",
            Self::TooManySources => "too_many_sources",
            Self::ReasonRequired => "reason_required",
            Self::NotAllowed => "status_change_not_allowed",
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

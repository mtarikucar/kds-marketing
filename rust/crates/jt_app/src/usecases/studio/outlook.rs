//! How the plan stands over the weeks ahead (the owner, 26 December 2026: the calendar is filled
//! weeks ahead without them). Read, never stored: `work.pending` offers it to an agent as one item
//! (`ideas_plan_ahead`) while a week has fewer than [`POSTING_DAYS`] posting days, or while an
//! idea's shoot did not come in time to make it. The agent plans what is missing
//! (`ideas.propose`) and moves what cannot be made (`ideas.plan`); the item goes away by itself.

use std::collections::{BTreeMap, BTreeSet};

use jt_strategy::{LaneKind, StrategyVersion};
use jt_studio::{
    IDEA_PREP_DAYS, IDEA_SHOOT_DAYS, Idea, IdeaId, IdeaStatus, PostFormat, SlotId, SlotState, istanbul_day,
    supported_formats,
};
use serde::Serialize;
use time::{Date, Duration, OffsetDateTime};

use super::posts as post_rules;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::studio::SlotQuery;
use crate::usecases::{Deps, modules};

/// The weeks kept filled ahead, from the first Monday a new idea can still be made for.
pub const WEEKS: i64 = 4;
/// The days of a week something goes out on.
pub const POSTING_DAYS: usize = 3;
/// How long an idea whose day passed without its shoot is still worth a new day.
const LATE_FOR: Duration = Duration::days(14);

/// A week with fewer than [`POSTING_DAYS`] posting days.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WeekGap {
    #[serde(with = "jt_studio::time_compat::date")]
    pub monday: Date,
    /// The days something already goes out on.
    pub days: Vec<String>,
    /// The formats planned for them, as far as they are known.
    pub formats: Vec<PostFormat>,
    /// How many more days need an idea.
    pub missing: usize,
}

/// An idea that cannot be made for its day: what had to be shot for it has not come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LateIdea {
    pub idea_id: IdeaId,
    pub title: String,
    #[serde(with = "jt_studio::time_compat::date")]
    pub day: Date,
}

/// What the plan lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Outlook {
    pub weeks: Vec<WeekGap>,
    pub late: Vec<LateIdea>,
}

impl Outlook {
    pub fn is_empty(&self) -> bool {
        self.weeks.is_empty() && self.late.is_empty()
    }
}

/// The plan of `ideas` and the `posts` already scheduled (day and format), as it stands on `today`.
fn outlook_of(today: Date, ideas: &[Idea], posts: &[(Date, PostFormat)]) -> Outlook {
    let ready = today + Duration::days(IDEA_PREP_DAYS);
    let late = |i: &Idea, day: Date| {
        i.awaits_shoot() && day < today + Duration::days(IDEA_SHOOT_DAYS)
    };
    let mut held: BTreeMap<Date, BTreeSet<PostFormat>> = BTreeMap::new();
    for (day, format) in posts {
        held.entry(*day).or_default().insert(*format);
    }
    let mut out = Outlook::default();
    for i in ideas {
        let Some(day) = i.day else { continue };
        if late(i, day) {
            if day >= today - LATE_FOR {
                out.late.push(LateIdea {
                    idea_id: i.id,
                    title: i.title.clone(),
                    day,
                });
            }
        } else if i.is_open() || i.status == IdeaStatus::InProduction {
            held.entry(day).or_default().extend(i.format);
        }
    }
    out.late.sort_by_key(|l| (l.day, l.idea_id));
    let first = {
        let monday = post_rules::monday(ready);
        if monday < ready {
            monday + Duration::days(7)
        } else {
            monday
        }
    };
    for w in 0..WEEKS {
        let monday = first + Duration::days(7 * w);
        let week: Vec<_> = held.range(monday..monday + Duration::days(7)).collect();
        if week.len() >= POSTING_DAYS {
            continue;
        }
        out.weeks.push(WeekGap {
            monday,
            days: week.iter().map(|(d, _)| d.to_string()).collect(),
            formats: week.iter().flat_map(|(_, f)| f.iter().copied()).collect(),
            missing: POSTING_DAYS - week.len(),
        });
    }
    out
}

/// What the workspace's plan lacks at `now`. Nothing without an account to post on, while a person
/// stopped the organic posts, or where the plan's own modules or lines are not there to make it.
pub(crate) async fn read(
    d: &Deps,
    r: &mut dyn TenantRepos,
    frame: &StrategyVersion,
    now: OffsetDateTime,
) -> Result<Outlook, AppError> {
    let registry = r.workspace().module_registry().await?;
    let there = [modules::IDEAS, modules::CONTENT, modules::SOCIAL]
        .into_iter()
        .map(|m| modules::installed_in(registry.as_ref(), m))
        .collect::<Result<Vec<_>, _>>()?;
    if there.contains(&false)
        || modules::cut_in(registry.as_ref(), modules::IDEAS, modules::CONTENT)?
        || modules::cut_in(registry.as_ref(), modules::MATERIALS, modules::CONTENT)?
        || r.studio_control()
            .read_control()
            .await?
            .brake_engaged_for(LaneKind::Organic)
    {
        return Ok(Outlook::default());
    }
    let feed = |kind: &str| supported_formats(kind).iter().any(|f| f.is_feed());
    if !post_rules::channels(d, r, frame, now)
        .await?
        .iter()
        .any(|c| feed(&c.capability.kind_key))
    {
        return Ok(Outlook::default());
    }
    let state_of: BTreeMap<SlotId, SlotState> = r
        .studio()
        .list_slots(SlotQuery {
            from: now,
            until: now + Duration::days(60),
            hypothesis_id: None,
            lane: None,
        })
        .await?
        .into_iter()
        .map(|s| (s.id, s.state))
        .collect();
    let posts: Vec<(Date, PostFormat)> = r
        .studio_posts()
        .list_posts()
        .await?
        .into_iter()
        .filter(|p| {
            p.retired.is_none()
                && p.format.is_feed()
                && state_of
                    .get(&p.slot_id)
                    .is_some_and(|s| matches!(s, SlotState::Planned | SlotState::Ready))
        })
        .map(|p| (istanbul_day(p.publish_at), p.format))
        .collect();
    let ideas = r.ideas().list_ideas().await?;
    Ok(outlook_of(istanbul_day(now), &ideas, &posts))
}

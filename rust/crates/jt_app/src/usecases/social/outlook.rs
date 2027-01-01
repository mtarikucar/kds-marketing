//! How the plan stands over the weeks ahead (the owner, 26 December 2026: the calendar is filled
//! weeks ahead without them). Read, never stored: `work.pending` offers it to an agent
//! (`ideas_plan_ahead`) while a week has fewer posting or story days than the workspace's rhythm
//! asks for (`PostingPolicy`), or no reel where an account takes them, or while an idea's shoot
//! did not come in time to make it, or while a planned idea does not say what it is for and which
//! theme its month has. The agent plans what is missing
//! (`ideas.propose`) and moves what cannot be made (`ideas.plan`); the item goes away by itself.
//!
//! The plan is offered in small jobs (`jobs`): one empty day, with the photos that can fill it,
//! is work an agent finishes in one go, while the whole plan as one item was passed over for
//! smaller ones (seen live, 27 December 2026).
//!
//! The week under way and the next are kept filled too, from the files that are there: a business
//! that starts today posts this week, and a post that fell through leaves no hole.

use std::collections::{BTreeMap, BTreeSet};

use jt_strategy::{HypothesisId, LaneKind, StrategyVersion};
use jt_studio::{
    IDEA_PREP_DAYS, IDEA_SHOOT_DAYS, Idea, IdeaId, IdeaPurpose, IdeaStatus, MaterialId, PostFormat,
    Quality, SharePermission, SlotId, SlotState, istanbul_day, supported_formats,
};
use serde::Serialize;
use time::{Date, Duration, OffsetDateTime};

use super::posts as post_rules;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::studio::SlotQuery;
use crate::usecases::flow::{self, kind};
use crate::usecases::{Deps, modules};

/// The weeks kept filled ahead, from the first Monday a shoot can still be made for. The days before
/// it are filled from what is there (`SOONEST`).
pub const WEEKS: i64 = 4;
/// The weeks of posts kept written without a day, to fill a day whose post fell through.
const SPARE_WEEKS: usize = 2;
/// How long a file shown counts as just shown.
const SHOWN_LATELY: Duration = Duration::days(21);
/// How long an idea whose day passed without its shoot is still worth a new day.
const LATE_FOR: Duration = Duration::days(14);
/// The nearest day still offered: two days are enough to make a post of a photo in hand.
const SOONEST: Duration = Duration::days(2);
/// The most empty days offered at a time, the nearest first: the next ones follow as they fill.
const DAYS_AT_ONCE: usize = 3;
/// How far ahead an idea has to be planned to be brought forward: the day it leaves still has time
/// for a shoot.
const BROUGHT_FORWARD_FROM: Duration = Duration::days(14);
/// The most weeks whose stories are offered at a time.
const STORY_WEEKS_AT_ONCE: usize = 2;
/// The photos named for one empty day.
const FILES_A_DAY: usize = 4;
/// The most ideas an agent is asked to complete at a time.
const SAY_AT_ONCE: usize = 8;

/// What a week is meant to hold.
#[derive(Clone, Copy, Debug)]
struct Rhythm {
    /// The days a feed post goes out on.
    posts: usize,
    /// The days a story goes out on: none where no account takes stories.
    stories: usize,
    /// Whether one of its posts is a reel.
    reel: bool,
}

/// A week that holds less than its rhythm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WeekGap {
    #[serde(with = "jt_studio::time_compat::date")]
    pub monday: Date,
    /// The days a feed post already goes out on.
    pub days: Vec<String>,
    /// The formats planned for them, as far as they are known.
    pub formats: Vec<PostFormat>,
    /// How many more days need an idea for a feed post.
    pub missing: usize,
    /// The days a story already goes out on.
    pub story_days: Vec<String>,
    /// How many more days need an idea for a story.
    pub stories_missing: usize,
    /// None of its posts is a reel, where an account takes them.
    pub reel_missing: bool,
    /// The days to fill with a feed post, away from the posts around them.
    #[serde(skip)]
    pub free: Vec<Date>,
    /// The days to tell a story on: first those a post goes out on without one.
    #[serde(skip)]
    pub story_free: Vec<Date>,
}

/// An idea that cannot be made for its day: what had to be shot for it has not come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LateIdea {
    pub idea_id: IdeaId,
    pub title: String,
    #[serde(with = "jt_studio::time_compat::date")]
    pub day: Date,
}

/// What a month of the plan is made of, its stories left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MonthMix {
    /// `YYYY-MM`.
    pub month: String,
    /// The theme most of its ideas share, once one was chosen.
    pub theme: Option<String>,
    pub ideas: usize,
    /// How many of them are for what.
    pub purposes: BTreeMap<IdeaPurpose, usize>,
    /// What none of them is for.
    pub missing: Vec<IdeaPurpose>,
    /// How many of them each topic of the knowledge base has.
    pub topics: BTreeMap<HypothesisId, usize>,
    /// The ideas still ahead that do not say what they are for, or name no theme.
    pub unsaid: Vec<IdeaId>,
}

/// What the plan lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Outlook {
    pub weeks: Vec<WeekGap>,
    pub late: Vec<LateIdea>,
    /// This month and the next ones the plan reaches, as far as they hold ideas.
    pub months: Vec<MonthMix>,
    /// The ideas ready to take a day whose post fell through: made from files there are, no day.
    pub spare: Vec<IdeaId>,
    /// The ideas of days well ahead that are made from files there are, the last day first: one of
    /// them fills a near day nothing else can.
    #[serde(skip)]
    pub forward: Vec<IdeaId>,
    /// How many more of them the good files left can carry, up to two weeks of posts.
    pub spare_missing: usize,
    /// The good files no post showed lately and no idea is made from.
    pub fresh_files: usize,
    #[serde(skip)]
    pub files: Vec<MaterialId>,
}

/// One piece of the plan an agent does in one go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "task", rename_all = "snake_case")]
pub enum PlanJob {
    /// The shoot of these did not come in time: each needs another day.
    Move { ideas: Vec<LateIdea> },
    /// A day no feed post goes out on.
    Day(DayJob),
    /// Days of one week that need a story.
    Stories {
        #[serde(with = "jt_studio::time_compat::date")]
        monday: Date,
        days: Vec<String>,
        /// Which of them a post goes out on.
        post_days: Vec<String>,
    },
    /// Planned ideas of one month that do not say what they are for or name no theme.
    Say {
        month: String,
        theme: Option<String>,
        missing: Vec<IdeaPurpose>,
        ideas: Vec<IdeaId>,
    },
    /// Ideas without a day, for a day whose post falls through.
    Spare {
        missing: usize,
        files: Vec<MaterialId>,
    },
}

/// One empty day, and what its idea is to be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DayJob {
    #[serde(with = "jt_studio::time_compat::date")]
    pub day: Date,
    /// It is too near for a shoot: only a file that is there can fill it.
    pub soon: bool,
    /// Its week has no reel yet: this one is it.
    pub reel: bool,
    /// The formats its week already holds.
    pub week_formats: Vec<PostFormat>,
    /// The theme of its month, once one was chosen.
    pub theme: Option<String>,
    /// What the ideas of its month are not for yet.
    pub purposes_missing: Vec<IdeaPurpose>,
    /// How many ideas each topic already has that month.
    pub topics: BTreeMap<HypothesisId, usize>,
    /// Good photos nothing shows yet; empty when none is left, and for a reel.
    pub files: Vec<MaterialId>,
    /// The ideas kept without a day, for a day less than a week away; without one and without a
    /// photo, for a day too near for a shoot, those of later days that are ready to be made.
    pub spare: Vec<IdeaId>,
}

/// The plan's jobs, the most pressing first.
pub(crate) fn jobs(today: Date, o: Outlook) -> Vec<PlanJob> {
    let mut out = Vec::new();
    if !o.late.is_empty() {
        out.push(PlanJob::Move { ideas: o.late });
    }
    // The spares keep the last files; the days ahead choose among the rest.
    let mut files = o.files;
    let kept = files.split_off(files.len() - o.spare_missing.min(files.len()));
    let mut files = files.into_iter();
    for w in &o.weeks {
        for (n, day) in w.free.iter().enumerate() {
            // No shoot comes in time for a near day: it is made of what is there, or stays empty.
            let soon = *day < today + Duration::days(IDEA_PREP_DAYS);
            if soon && files.len() == 0 && o.spare.is_empty() && o.forward.is_empty() {
                continue;
            }
            if out.iter().filter(|j| matches!(j, PlanJob::Day(_))).count() == DAYS_AT_ONCE {
                break;
            }
            let of_day = format!("{}-{:02}", day.year(), u8::from(day.month()));
            let month = o.months.iter().find(|m| m.month == of_day);
            let reel = w.reel_missing && n == 0;
            out.push(PlanJob::Day(DayJob {
                day: *day,
                soon,
                reel,
                week_formats: w.formats.clone(),
                theme: month.and_then(|m| m.theme.clone()),
                purposes_missing: month.map_or(IdeaPurpose::ALL.to_vec(), |m| m.missing.clone()),
                topics: month.map(|m| m.topics.clone()).unwrap_or_default(),
                spare: if soon && files.len() == 0 && o.spare.is_empty() {
                    o.forward.clone()
                } else if *day < today + Duration::days(7) {
                    o.spare.clone()
                } else {
                    Vec::new()
                },
                files: files
                    .by_ref()
                    .take(if reel { 0 } else { FILES_A_DAY })
                    .collect(),
            }));
        }
    }
    let untold = o.weeks.iter().filter(|w| !w.story_free.is_empty());
    for w in untold.take(STORY_WEEKS_AT_ONCE) {
        let days: Vec<_> = w.story_free.iter().map(Date::to_string).collect();
        out.push(PlanJob::Stories {
            monday: w.monday,
            post_days: days
                .iter()
                .filter(|d| w.days.contains(d))
                .cloned()
                .collect(),
            days,
        });
    }
    if let Some(m) = o.months.iter().find(|m| !m.unsaid.is_empty()) {
        out.push(PlanJob::Say {
            month: m.month.clone(),
            theme: m.theme.clone(),
            missing: m.missing.clone(),
            ideas: m.unsaid.iter().copied().take(SAY_AT_ONCE).collect(),
        });
    }
    if o.spare_missing > 0 {
        out.push(PlanJob::Spare {
            missing: o.spare_missing,
            files: kept,
        });
    }
    out
}

/// `n` more days of the week from `monday`, none before `soonest`, spread as evenly as the days
/// `held` and the week's own ends allow, the later ones when two choices are as even; fewer when
/// the week has no room.
fn spread(monday: Date, soonest: Date, held: &BTreeSet<Date>, n: usize) -> Vec<Date> {
    let week: Vec<Date> = (0..7).map(|k| monday + Duration::days(k)).collect();
    let free: Vec<Date> = week
        .iter()
        .copied()
        .filter(|d| *d >= soonest && !held.contains(d))
        .collect();
    let n = n.min(free.len());
    let mut fixed = vec![monday - Duration::days(1), monday + Duration::days(7)];
    fixed.extend(week.iter().filter(|d| held.contains(d)));
    // At most 2^7 choices: the shortest gap decides, then the next shortest.
    (0..1_u32 << free.len())
        .filter(|pick| pick.count_ones() as usize == n)
        .map(|pick| {
            let days: Vec<Date> = (0..free.len())
                .filter(|k| pick & (1 << k) != 0)
                .map(|k| free[k])
                .collect();
            let mut all = [&fixed[..], &days].concat();
            all.sort_unstable();
            let mut gaps: Vec<i64> = all.windows(2).map(|p| (p[1] - p[0]).whole_days()).collect();
            gaps.sort_unstable();
            (gaps, days)
        })
        .max()
        .map(|(_, days)| days)
        .unwrap_or_default()
}

/// The months from `today`'s on, by the ideas planned in them.
fn months_of(today: Date, ideas: &[Idea]) -> Vec<MonthMix> {
    let mut by_month: BTreeMap<(i32, u8), Vec<&Idea>> = BTreeMap::new();
    for i in ideas {
        let Some(day) = i.day else { continue };
        let month = (day.year(), u8::from(day.month()));
        if month >= (today.year(), u8::from(today.month()))
            && i.format != Some(PostFormat::Story)
            && (i.is_open() || i.status == IdeaStatus::InProduction)
        {
            by_month.entry(month).or_default().push(i);
        }
    }
    by_month
        .into_iter()
        .map(|((year, month), ideas)| {
            let mut themes: BTreeMap<&str, usize> = BTreeMap::new();
            let mut purposes: BTreeMap<IdeaPurpose, usize> = BTreeMap::new();
            let mut topics: BTreeMap<HypothesisId, usize> = BTreeMap::new();
            for i in &ideas {
                if let Some(t) = i.theme.as_deref() {
                    *themes.entry(t).or_default() += 1;
                }
                if let Some(p) = i.purpose {
                    *purposes.entry(p).or_default() += 1;
                }
                if let Some(h) = i.hypothesis_id {
                    *topics.entry(h).or_default() += 1;
                }
            }
            MonthMix {
                month: format!("{year}-{month:02}"),
                theme: themes
                    .into_iter()
                    .max_by_key(|(_, n)| *n)
                    .map(|(t, _)| t.to_owned()),
                ideas: ideas.len(),
                missing: IdeaPurpose::ALL
                    .into_iter()
                    .filter(|p| !purposes.contains_key(p))
                    .collect(),
                purposes,
                topics,
                unsaid: ideas
                    .iter()
                    .filter(|i| {
                        i.day.is_some_and(|d| d > today)
                            && (i.purpose.is_none() || i.theme.is_none())
                    })
                    .map(|i| i.id)
                    .collect(),
            }
        })
        .collect()
}

/// The ideas that can fill a day at once: open, without a day, made from files there are.
fn spares(ideas: &[Idea]) -> Vec<IdeaId> {
    ideas
        .iter()
        .filter(|i| {
            i.is_open()
                && i.day.is_none()
                && !i.material_ids.is_empty()
                && i.format != Some(PostFormat::Story)
        })
        .map(|i| i.id)
        .collect()
}

/// The ideas a near day can take from a later one: open, made from files there are, and part of no
/// campaign or series, whose days are chosen.
fn forward(today: Date, ideas: &[Idea]) -> Vec<IdeaId> {
    let mut out: Vec<_> = ideas
        .iter()
        .filter(|i| {
            i.is_open()
                && !i.material_ids.is_empty()
                && i.format != Some(PostFormat::Story)
                && i.campaign_id.is_none()
                && i.series_id.is_none()
        })
        .filter_map(|i| Some((i.day.filter(|d| *d >= today + BROUGHT_FORWARD_FROM)?, i.id)))
        .collect();
    out.sort_unstable_by(|a, b| b.cmp(a));
    out.into_iter().map(|(_, id)| id).collect()
}

/// The good files left to plan a post on: analysed as good, shared, not drawn for a
/// post, named by no idea still ahead, shown by no post in the last [`SHOWN_LATELY`] or
/// scheduled.
pub(crate) async fn fresh_files(
    r: &mut dyn TenantRepos,
    ideas: &[Idea],
    now: OffsetDateTime,
) -> Result<Vec<MaterialId>, AppError> {
    let today = istanbul_day(now);
    let named: BTreeSet<_> = ideas
        .iter()
        .filter(|i| {
            (i.is_open() || i.status == IdeaStatus::InProduction)
                && i.day.is_none_or(|d| d >= today - SHOWN_LATELY)
        })
        .flat_map(|i| i.material_ids.iter().copied())
        .collect();
    let library = r.studio_materials().list_materials().await?;
    let mut drawn: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for m in &library {
        for source in m.composition.iter().flat_map(|c| &c.sources) {
            drawn.entry(*source).or_default().push(m.id);
        }
    }
    // Every slot that shows something from a while ago on, whatever became of it.
    let slots: BTreeSet<SlotId> = r
        .studio()
        .list_slots(SlotQuery {
            from: now - SHOWN_LATELY,
            until: now + Duration::days(60),
            hypothesis_id: None,
            lane: None,
        })
        .await?
        .into_iter()
        .filter(|s| s.state != SlotState::Retired)
        .map(|s| s.id)
        .collect();
    let mut left = Vec::new();
    for m in library.iter().filter(|m| {
        m.erased_at.is_none()
            && m.composition.is_none()
            && m.tags.quality == Some(Quality::Publishable)
            && m.share.as_ref().is_some_and(|s| {
                matches!(
                    s.permission,
                    SharePermission::Shareable | SharePermission::ProductOnly
                )
            })
            && !named.contains(&m.id)
    }) {
        let mut shown = false;
        for id in std::iter::once(&m.id).chain(drawn.get(&m.id).into_iter().flatten()) {
            shown = r
                .studio_materials()
                .uses_of(*id)
                .await?
                .iter()
                .any(|u| slots.contains(&u.slot_id));
            if shown {
                break;
            }
        }
        if !shown {
            left.push(m.id);
        }
    }
    Ok(left)
}

/// The plan of `ideas` and the `posts` already scheduled (day and format), as it stands on `today`.
fn outlook_of(
    today: Date,
    ideas: &[Idea],
    posts: &[(Date, PostFormat)],
    rhythm: Rhythm,
) -> Outlook {
    let ready = today + Duration::days(IDEA_PREP_DAYS);
    let late =
        |i: &Idea, day: Date| i.awaits_shoot() && day < today + Duration::days(IDEA_SHOOT_DAYS);
    let mut held: BTreeMap<Date, BTreeSet<PostFormat>> = BTreeMap::new();
    let mut stories: BTreeSet<Date> = BTreeSet::new();
    let mut hold = |day: Date, format: Option<PostFormat>| {
        if format == Some(PostFormat::Story) {
            stories.insert(day);
        } else {
            // An idea that names no format is one for the feed.
            held.entry(day).or_default().extend(format);
        }
    };
    for (day, format) in posts {
        hold(*day, Some(*format));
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
            hold(day, i.format);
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
    let soonest = today + SOONEST;
    let begun = post_rules::monday(soonest);
    for w in 0..(first - begun).whole_weeks() + WEEKS {
        let monday = begun + Duration::days(7 * w);
        let next = monday + Duration::days(7);
        let week: Vec<_> = held.range(monday..next).collect();
        let told: Vec<_> = stories.range(monday..next).collect();
        // The days that are left of a week that has begun hold their share of its posts.
        let left = (next - soonest).whole_days().clamp(0, 7) as usize;
        let share = |of: usize, held: usize| of.saturating_sub(held).min((of * left).div_ceil(7));
        let missing = share(rhythm.posts, week.len());
        let stories_missing = share(rhythm.stories, told.len());
        // A reel is filmed: none is asked for in a week too near for it.
        let reel_missing = rhythm.reel
            && monday >= first
            && !week.iter().any(|(_, f)| f.contains(&PostFormat::Reel));
        if missing == 0 && stories_missing == 0 && !reel_missing {
            continue;
        }
        let days: BTreeSet<Date> = held.keys().copied().collect();
        // A week whose days are all taken by other formats gets its reel on one more day.
        let free = spread(monday, soonest, &days, missing.max(reel_missing.into()));
        // A post's own day first; then days of their own.
        let mut story_free: Vec<Date> = week
            .iter()
            .map(|(d, _)| **d)
            .filter(|d| *d >= soonest && !stories.contains(d))
            .take(stories_missing)
            .collect();
        let told_days: BTreeSet<Date> = stories.iter().chain(&story_free).copied().collect();
        story_free.extend(spread(
            monday,
            soonest,
            &told_days,
            stories_missing - story_free.len(),
        ));
        story_free.sort_unstable();
        out.weeks.push(WeekGap {
            free,
            story_free,
            monday,
            days: week.iter().map(|(d, _)| d.to_string()).collect(),
            formats: week.iter().flat_map(|(_, f)| f.iter().copied()).collect(),
            missing,
            story_days: told.iter().map(|d| d.to_string()).collect(),
            stories_missing,
            reel_missing,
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
        || !flow::hears(registry.as_ref(), modules::CONTENT, kind::IDEA)?
        || !flow::hears(registry.as_ref(), modules::CONTENT, kind::MATERIAL)?
        || r.studio_control()
            .read_control()
            .await?
            .brake_engaged_for(LaneKind::Organic)
    {
        return Ok(Outlook::default());
    }
    let takes: BTreeSet<PostFormat> = post_rules::channels(d, r, frame, now)
        .await?
        .iter()
        .flat_map(|c| supported_formats(&c.capability.kind_key))
        .copied()
        .collect();
    if !takes.iter().any(|f| f.is_feed()) {
        return Ok(Outlook::default());
    }
    let policy = r.studio_posts().posting_settings().await?.policy;
    let rhythm = Rhythm {
        posts: policy.post_days_per_week.into(),
        stories: if takes.contains(&PostFormat::Story) {
            policy.story_days_per_week.into()
        } else {
            0
        },
        reel: takes.contains(&PostFormat::Reel),
    };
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
    let ids: Vec<SlotId> = state_of.keys().copied().collect();
    let posts: Vec<(Date, PostFormat)> = r
        .studio_posts()
        .get_posts(&ids)
        .await?
        .into_iter()
        .filter(|p| {
            p.retired.is_none()
                && (p.format.is_feed() || p.format == PostFormat::Story)
                && state_of
                    .get(&p.slot_id)
                    .is_some_and(|s| matches!(s, SlotState::Planned | SlotState::Ready))
        })
        .map(|p| (istanbul_day(p.publish_at), p.format))
        .collect();
    let ideas = r.ideas().list_ideas().await?;
    let mut out = outlook_of(istanbul_day(now), &ideas, &posts, rhythm);
    out.files = fresh_files(r, &ideas, now).await?;
    out.fresh_files = out.files.len();
    out.spare = spares(&ideas);
    out.forward = forward(istanbul_day(now), &ideas);
    out.months = months_of(istanbul_day(now), &ideas);
    // Files the missing days need first are not kept back for spares.
    let first: usize = out.weeks.iter().map(|w| w.missing).sum();
    out.spare_missing = (SPARE_WEEKS * rhythm.posts)
        .saturating_sub(out.spare.len())
        .min(out.fresh_files.saturating_sub(first));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    const TODAY: Date = date!(2026 - 12 - 26);

    /// The first week planned for: Monday 4 January 2027.
    fn first_week(posts: &[(Date, PostFormat)], rhythm: Rhythm) -> Option<WeekGap> {
        outlook_of(TODAY, &[], posts, rhythm)
            .weeks
            .into_iter()
            .find(|w| w.monday == date!(2027 - 01 - 04))
    }

    #[test]
    fn a_week_holds_its_posts_its_stories_and_a_reel() {
        let full = Rhythm {
            posts: 3,
            stories: 2,
            reel: true,
        };
        let w = first_week(&[], full).unwrap();
        assert_eq!((w.missing, w.stories_missing, w.reel_missing), (3, 2, true));

        // A story is no posting day, and two on one day are one day.
        let mut posts = vec![
            (date!(2027 - 01 - 04), PostFormat::FeedPost),
            (date!(2027 - 01 - 04), PostFormat::Story),
            (date!(2027 - 01 - 04), PostFormat::Story),
            (date!(2027 - 01 - 06), PostFormat::Carousel),
        ];
        let w = first_week(&posts, full).unwrap();
        assert_eq!((w.missing, w.stories_missing, w.reel_missing), (1, 1, true));
        assert_eq!(w.days, ["2027-01-04", "2027-01-06"]);
        assert_eq!(w.story_days, ["2027-01-04"]);

        posts.push((date!(2027 - 01 - 09), PostFormat::Reel));
        posts.push((date!(2027 - 01 - 07), PostFormat::Story));
        assert_eq!(first_week(&posts, full), None);

        // The days to fill keep away from the ones taken, over the week's ends too.
        let days = |held: &[Date], n| {
            spread(
                date!(2027 - 01 - 04),
                TODAY,
                &held.iter().copied().collect(),
                n,
            )
        };
        assert_eq!(
            days(&[], 3),
            [
                date!(2027 - 01 - 05),
                date!(2027 - 01 - 07),
                date!(2027 - 01 - 09)
            ]
        );
        assert_eq!(
            days(&[date!(2027 - 01 - 05), date!(2027 - 01 - 09)], 1),
            [date!(2027 - 01 - 07)]
        );

        // The week two days away is filled from Tuesday on, without a reel nobody can film in time.
        let near = |today: Date| {
            let posts = [(date!(2026 - 12 - 30), PostFormat::FeedPost)];
            outlook_of(today, &[], &posts, full).weeks.remove(0)
        };
        let w = near(date!(2026 - 12 - 27));
        assert_eq!((w.monday, w.reel_missing), (date!(2026 - 12 - 28), false));
        assert_eq!(w.free, [date!(2027 - 01 - 01), date!(2027 - 01 - 03)]);
        assert_eq!(w.story_free, [date!(2026 - 12 - 30), date!(2027 - 01 - 02)]);
        // On Thursday the two days that are left take one post, not the whole week's.
        let w = near(date!(2026 - 12 - 31));
        assert_eq!((w.missing, w.free.len(), w.story_free.len()), (1, 1, 1));
        assert!(w.free[0] >= date!(2027 - 01 - 02));

        // Where no account takes stories or reels, neither is missed.
        let feed = Rhythm {
            posts: 1,
            stories: 0,
            reel: false,
        };
        assert_eq!(first_week(&posts[..1], feed), None);
    }
}

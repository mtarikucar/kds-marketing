//! The numbers a review stands on, read by the system for its period and the one before: nobody
//! who writes a review types a number of these.
use std::collections::{BTreeMap, BTreeSet};

use jt_capability::{BudgetKind, StoredStatus, Unit};
use jt_studio::{IdeaStatus, Publication, ShootStatus, supported_formats};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::numbers::{self, FormatRow};
use super::site::{self, SiteCount};
use super::{SourceRow, goal_of, others, tally};
use crate::error::AppError;
use crate::ports::flow::MAX_FLOW_PAGE;
use crate::ports::sales::MAX_ORDER_PAGE;
use crate::ports::{CapabilityFilter, LedgerFilter, TenantRepos};
use crate::usecases::flow::{self, kind};
use crate::usecases::modules::{self, RESULTS};
use crate::usecases::studio::posts as post_rules;

/// How many of the best and of the least reaching posts are set apart.
pub const EDGE_POSTS: usize = 5;
/// The most posts and sources a review keeps.
const MAX_POSTS: usize = 60;
const MAX_SOURCES: usize = 15;
/// How far before a period its first posts are held against earlier ones.
const EARLIER: Duration = Duration::days(120);
/// The most ledger entries read for the sample of finished work, and how many it holds.
const LEDGER_READ: u32 = 2_000;
pub const SAMPLE: usize = 20;

/// A period's numbers in one row. What no platform counted is unset, never zero.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sums {
    pub posts: usize,
    pub stories: usize,
    pub reach: Option<i64>,
    pub engagements: Option<i64>,
    /// Followers at the end of the period on every account, and how many more than at its start.
    pub followers: Option<i64>,
    pub gained: Option<i64>,
    pub profile_visits: Option<i64>,
    pub link_clicks: Option<i64>,
    pub sales: i64,
    pub revenue_minor: i64,
    pub spent_minor: i64,
    pub currency: Option<String>,
    /// The orders opened, and what their customers answered to where they heard of the business
    /// (`usecases::sales::HEARD_FROM`); an order nobody asked about is in no answer.
    pub orders: i64,
    pub heard: BTreeMap<String, i64>,
    /// What was spent on the work itself, advertising and messages left out, and that by post.
    pub work_minor: Option<i64>,
    pub post_minor: Option<i64>,
    /// How long the work took, the middle one of each: an idea until its post, a shoot request
    /// until its footage, a customer's message until its first answer; and how many messages have
    /// no answer.
    pub idea_days: Option<i64>,
    pub shoot_days: Option<i64>,
    pub reply_minutes: Option<i64>,
    pub unanswered: i64,
    /// What came to the business's own site, by where it came from (`results::site`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub site: BTreeMap<String, SiteCount>,
}

/// The middle one of `v`.
fn middle(mut v: Vec<i64>) -> Option<i64> {
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

/// What `period` counts of the orders, the money spent on the work and how long it took.
async fn work(
    r: &mut dyn TenantRepos,
    tz: chrono_tz::Tz,
    (start, end): (OffsetDateTime, OffsetDateTime),
    posts: usize,
    sums: &mut Sums,
) -> Result<(), AppError> {
    let within = |at: OffsetDateTime| at >= start && at < end;
    for o in r.sales().orders(false, MAX_ORDER_PAGE).await? {
        if o.cancelled || !within(o.created_at) {
            continue;
        }
        sums.orders += 1;
        if let Some(from) = o.heard_from {
            *sums.heard.entry(from).or_default() += 1;
        }
    }

    // Money given for the work: the spend of a production or tools budget that is no module's own
    // cost.
    let cash: BTreeMap<_, _> = r
        .budget()
        .list_items()
        .await?
        .into_iter()
        .filter_map(|i| match (i.kind, i.unit) {
            (BudgetKind::Cash | BudgetKind::Tools, Unit::Currency(c)) => Some((i.id, c)),
            _ => None,
        })
        .collect();
    let currency = sums.currency.clone().unwrap_or_else(|| "TRY".into());
    let spent = sum(r
        .budget()
        .spend_slices(start, end)
        .await?
        .into_iter()
        .filter(|s| {
            cash.get(&s.budget_item_id) == Some(&currency)
                && s.module.as_deref().is_none_or(|m| m == modules::SOCIAL)
        })
        .map(|s| Some(s.amount)));
    sums.work_minor = spent;
    sums.post_minor = spent
        .zip(i64::try_from(posts).ok().filter(|n| *n > 0))
        .map(|(spent, n)| spent / n);

    // An idea and its post meet on the idea's day.
    let out: BTreeSet<Date> = r
        .studio()
        .list_publications()
        .await?
        .into_iter()
        .filter(|p| within(p.published_at))
        .map(|p| post_rules::local_day(tz, p.published_at))
        .collect();
    sums.idea_days = middle(
        r.ideas()
            .list_ideas()
            .await?
            .into_iter()
            .filter(|i| i.status == IdeaStatus::InProduction)
            .filter_map(|i| {
                let day = i.day.filter(|d| out.contains(d))?;
                Some((day - post_rules::local_day(tz, i.created_at)).whole_days())
            })
            .collect(),
    );
    sums.shoot_days = middle(
        r.studio_materials()
            .list_shoot_requests()
            .await?
            .into_iter()
            .filter(|q| q.status == ShootStatus::Done)
            .filter_map(|q| {
                let at = q.resolved_at.filter(|at| within(*at))?;
                Some((at - q.created_at).whole_days())
            })
            .collect(),
    );
    let waits = r.messages().reply_waits(start, end).await?;
    sums.unanswered = waits.iter().filter(|w| w.is_none()).count() as i64;
    sums.reply_minutes = middle(waits.into_iter().flatten().collect());
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountFact {
    pub capability_id: Uuid,
    pub name: String,
    pub channel: String,
    pub followers: Option<i64>,
    pub gained: Option<i64>,
    pub profile_visits: Option<i64>,
    pub link_clicks: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PostFact {
    /// As `results.compare` names it.
    pub source: String,
    pub title: String,
    pub url: Option<String>,
    #[serde(with = "jt_studio::time_compat::date_option")]
    pub day: Option<Date>,
    pub channel: String,
    pub format: Option<String>,
    pub reach: Option<i64>,
    pub engagements: Option<i64>,
    pub engagement_rate: Option<f64>,
    pub save_rate: Option<f64>,
    pub share_rate: Option<f64>,
    /// Against the middle of the account's posts before it, in percent.
    pub against_own: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceFact {
    pub source: String,
    pub kind: String,
    pub label: String,
    pub spent_minor: Option<i64>,
    pub reach: Option<i64>,
    pub results: Option<i64>,
    pub sales: i64,
    pub revenue_minor: i64,
    pub currency: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub now: Sums,
    pub before: Sums,
    pub accounts: Vec<AccountFact>,
    /// The posts that reached furthest against their account's own middle, and the least.
    pub best: Vec<PostFact>,
    pub worst: Vec<PostFact>,
    pub posts: Vec<PostFact>,
    pub formats: Vec<FormatRow>,
    /// Advertising and posts in one table, the most valuable first.
    pub sources: Vec<SourceFact>,
    /// The workspace's goals, as its people wrote them.
    pub goals: Vec<String>,
    /// What the module learned in the period.
    pub learned: Vec<String>,
}

/// The posts published from `from` on and before `until`, each as counted last and held against
/// the ones before it.
pub(crate) async fn posts_between(
    r: &mut dyn TenantRepos,
    from: OffsetDateTime,
    until: OffsetDateTime,
) -> Result<Vec<SourceRow>, AppError> {
    let published: Vec<Publication> = r
        .studio()
        .list_publications()
        .await?
        .into_iter()
        .filter(|p| p.published_at >= from - EARLIER && p.published_at < until)
        .collect();
    let slots: Vec<_> = published.iter().map(|p| p.slot_id).collect();
    let (_, measurements) = r.studio().slots_evidence(&slots).await?;
    let mut rows: Vec<SourceRow> = published
        .iter()
        .map(|p| {
            let last = measurements
                .iter()
                .filter(|m| m.publication_id == Some(p.id) && !m.raw_metrics.is_empty())
                .max_by_key(|m| m.measured_at);
            let n = |keys: &[&str]| {
                let raw = &last?.raw_metrics;
                keys.iter().find_map(|k| raw.get(*k).copied().flatten())
            };
            SourceRow {
                source: format!("post:{}", p.id.0),
                kind: "post".into(),
                impressions: n(&["impressions"]),
                reach: n(&["reach", "post_total_media_view_unique"]),
                engagements: n(&["engagements", "total_interactions"]),
                comments: n(&["comments"]),
                saves: n(&["saved"]),
                shares: n(&["shares"]),
                follows: n(&["follows"]),
                profile_visits: n(&["profile_visits"]),
                exits: n(&["exits"]),
                ..SourceRow::default()
            }
        })
        .collect();
    super::named_posts(r, &mut rows).await?;
    let followers = super::followers(r).await?;
    numbers::judge(&mut rows, &followers);
    rows.retain(|p| p.published_at.is_some_and(|at| at >= from));
    Ok(rows)
}

fn post_fact(r: &SourceRow, tz: chrono_tz::Tz) -> PostFact {
    let view = r.post.clone().unwrap_or_default();
    PostFact {
        source: r.source.clone(),
        title: r.label.clone(),
        url: r.url.clone(),
        day: r.published_at.map(|at| post_rules::local_day(tz, at)),
        channel: view.channel,
        format: view.format,
        reach: numbers::seen(r),
        engagements: r.engagements,
        engagement_rate: view.engagement_rate,
        save_rate: view.save_rate,
        share_rate: view.share_rate,
        against_own: view.against_own,
    }
}

fn story(r: &SourceRow) -> bool {
    r.post.as_ref().is_some_and(numbers::is_story)
}

/// The sum of what is known; unset when nothing is.
fn sum(values: impl Iterator<Item = Option<i64>>) -> Option<i64> {
    values.flatten().fold(None, |s, v| Some(s.unwrap_or(0) + v))
}

/// Every account that posts, over the days `from` to `to`.
pub(crate) async fn accounts(
    r: &mut dyn TenantRepos,
    from: Date,
    to: Date,
) -> Result<Vec<AccountFact>, AppError> {
    let mut out = Vec::new();
    for c in r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired && !supported_formats(&c.kind_key).is_empty())
    {
        // The day before the period is where it starts from.
        let days = r
            .studio_posts()
            .account_days(c.id, from - Duration::days(1), to)
            .await?;
        if days.is_empty() {
            continue;
        }
        let known: Vec<i64> = days.iter().filter_map(|d| d.numbers.followers).collect();
        let inside = || days.iter().filter(|d| d.day >= from);
        out.push(AccountFact {
            capability_id: c.id.0,
            name: c.name.clone(),
            channel: c.kind_key.clone(),
            followers: known.last().copied(),
            gained: (known.len() > 1).then(|| known[known.len() - 1] - known[0]),
            profile_visits: sum(inside().map(|d| d.numbers.profile_visits)),
            link_clicks: sum(inside().map(|d| d.raw.get("website_clicks").copied())),
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.followers));
    Ok(out)
}

/// How many weeks an account's growth is shown over.
const WEEKS: i64 = 13;

/// One week of an account, from its Monday.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Week {
    pub from: String,
    /// Followers as last counted in the week, and how many more than at the end of the last
    /// counted week before it.
    pub followers: Option<i64>,
    pub gained: Option<i64>,
    pub reach: Option<i64>,
    pub profile_visits: Option<i64>,
    pub link_clicks: Option<i64>,
}

/// An account week by week.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Growth {
    pub capability_id: Uuid,
    pub name: String,
    pub channel: String,
    pub weeks: Vec<Week>,
    /// How much its followers grew in percent a year at the pace of these weeks; unset below
    /// four weeks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yearly_percent: Option<i64>,
    /// What accounts of its size grow in a year, in percent, where that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_yearly_percent: Option<i64>,
}

/// Instagram accounts of 1,000 to 5,000 followers grow about this much a year (Socialinsider's
/// benchmark); for other sizes nothing dependable is published.
const USUAL_YEARLY_PERCENT: i64 = 22;

/// `days` (by day) in weeks from `first`, a Monday.
fn weeks(days: &[crate::ports::posts::AccountDay], first: Date) -> Vec<Week> {
    let mut out: Vec<Week> = Vec::new();
    let mut last: Option<i64> = days
        .iter()
        .filter(|d| d.day < first)
        .filter_map(|d| d.numbers.followers)
        .next_back();
    for n in 0..WEEKS {
        let from = first + Duration::days(7 * n);
        let inside = || {
            days.iter()
                .filter(move |d| d.day >= from && d.day < from + Duration::days(7))
        };
        if inside().next().is_none() {
            continue;
        }
        let followers = inside().filter_map(|d| d.numbers.followers).next_back();
        out.push(Week {
            from: from.to_string(),
            followers,
            gained: followers.zip(last).map(|(is, was)| is - was),
            reach: sum(inside().map(|d| d.numbers.reach)),
            profile_visits: sum(inside().map(|d| d.numbers.profile_visits)),
            link_clicks: sum(inside().map(|d| d.raw.get("website_clicks").copied())),
        });
        last = followers.or(last);
    }
    out
}

/// The pace of `weeks` in percent a year.
fn yearly(weeks: &[Week]) -> Option<i64> {
    let known: Vec<(Date, i64)> = weeks
        .iter()
        .filter_map(|w| {
            let day = Date::parse(
                &w.from,
                time::macros::format_description!("[year]-[month]-[day]"),
            )
            .ok()?;
            Some((day, w.followers?))
        })
        .collect();
    let ((first, was), (last, is)) = (*known.first()?, *known.last()?);
    let days = (last - first).whole_days();
    (days >= 28 && was > 0)
        .then(|| ((is - was) as f64 / was as f64 * 100.0 * 365.0 / days as f64).round() as i64)
}

/// Every account that posts, week by week until `today`.
pub(crate) async fn growth(r: &mut dyn TenantRepos, today: Date) -> Result<Vec<Growth>, AppError> {
    let monday = today - Duration::days(i64::from(today.weekday().number_days_from_monday()));
    let first = monday - Duration::days(7 * (WEEKS - 1));
    let mut out = Vec::new();
    for c in r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired && !supported_formats(&c.kind_key).is_empty())
    {
        let days = r
            .studio_posts()
            .account_days(c.id, first - Duration::days(7), today)
            .await?;
        let weeks = weeks(&days, first);
        if weeks.is_empty() {
            continue;
        }
        let size = weeks.iter().filter_map(|w| w.followers).next_back();
        out.push(Growth {
            capability_id: c.id.0,
            name: c.name.clone(),
            yearly_percent: yearly(&weeks),
            usual_yearly_percent: (c.kind_key == "instagram"
                && size.is_some_and(|n| (1_000..5_000).contains(&n)))
            .then_some(USUAL_YEARLY_PERCENT),
            channel: c.kind_key,
            weeks,
        });
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.weeks.last().and_then(|w| w.followers)));
    Ok(out)
}

struct Period {
    sums: Sums,
    posts: Vec<SourceRow>,
    accounts: Vec<AccountFact>,
    sources: Vec<SourceFact>,
}

async fn period(
    r: &mut dyn TenantRepos,
    tz: chrono_tz::Tz,
    from: Date,
    to: Date,
) -> Result<Period, AppError> {
    let (start, end) = (
        post_rules::day_start(tz, from),
        post_rules::day_start(tz, to + Duration::days(1)),
    );
    let mut posts = posts_between(r, start, end).await?;
    let accounts = accounts(r, from, to).await?;
    let (goal, _) = goal_of(r).await?;
    let records: Vec<_> = flow::arrived(
        r,
        RESULTS,
        &[kind::RESULT, kind::SALE],
        start,
        MAX_FLOW_PAGE as usize,
    )
    .await?
    .into_iter()
    .filter(|x| x.created_at < end)
    .collect();
    let (mut rows, totals) = tally(&records, &goal);
    super::named_posts(r, &mut rows).await?;
    // The posts other modules measured stand beside Jeeta's own, in the period they came up in.
    let own_posts = posts.len();
    let measured = others::results(r, (start - EARLIER, end)).await?;
    let mut measured = others::posts(r, &measured, &goal).await?;
    measured.retain(|p| p.published_at.is_some_and(|at| at >= start));
    posts.extend(measured);
    let feed = || posts.iter().filter(|p| !story(p));
    let mut sums = Sums {
        posts: feed().count(),
        stories: posts.iter().filter(|p| story(p)).count(),
        reach: sum(feed().map(numbers::seen)),
        engagements: sum(feed().map(|p| p.engagements)),
        followers: sum(accounts.iter().map(|a| a.followers)),
        gained: sum(accounts.iter().map(|a| a.gained)),
        profile_visits: sum(accounts.iter().map(|a| a.profile_visits)),
        link_clicks: sum(accounts.iter().map(|a| a.link_clicks)),
        sales: totals.sales,
        revenue_minor: totals.revenue_minor,
        spent_minor: totals.spent_minor,
        currency: rows.iter().find_map(|x| x.currency.clone()),
        ..Sums::default()
    };
    sums.site = site::by_source(&r.results().site_days(from, to).await?);
    work(r, tz, (start, end), own_posts, &mut sums).await?;
    Ok(Period {
        sums,
        sources: rows
            .into_iter()
            .take(MAX_SOURCES)
            .map(|x| SourceFact {
                reach: numbers::seen(&x),
                source: x.source,
                kind: x.kind,
                label: x.label,
                spent_minor: x.spent_minor,
                results: x.results,
                sales: x.sales,
                revenue_minor: x.revenue_minor,
                currency: x.currency,
            })
            .collect(),
        posts,
        accounts,
    })
}

/// The numbers of `from` to `to` (both counted) beside the same number of days before.
pub(crate) async fn read(
    r: &mut dyn TenantRepos,
    tz: chrono_tz::Tz,
    from: Date,
    to: Date,
) -> Result<Facts, AppError> {
    let days = to - from + Duration::days(1);
    // A whole month is held against the whole month before it, whatever their lengths.
    let before_from = if from.day() == 1 && (to + Duration::days(1)).day() == 1 {
        months_back(from, months_in(from, to))
    } else {
        from - days
    };
    let now = period(r, tz, from, to).await?;
    let before = period(r, tz, before_from, from - Duration::days(1)).await?;
    let mut ranked: Vec<&SourceRow> = now
        .posts
        .iter()
        .filter(|p| !story(p) && numbers::seen(p).is_some())
        .collect();
    let standing = |p: &SourceRow| {
        (
            p.post.as_ref().and_then(|v| v.against_own),
            numbers::seen(p),
        )
    };
    ranked.sort_by_key(|p| std::cmp::Reverse(standing(p)));
    // Few posts are never both among the best and among the least.
    let edge = EDGE_POSTS.min(ranked.len().div_ceil(2));
    let least = EDGE_POSTS.min(ranked.len() / 2);
    let start = post_rules::day_start(tz, from);
    let end = post_rules::day_start(tz, to + Duration::days(1));
    let learned = flow::recent_from(r, RESULTS, &[kind::LEARNING], start, 50)
        .await?
        .into_iter()
        .filter(|l| l.created_at < end && l.data.get("statement").is_some())
        .map(|l| l.title)
        .collect();
    Ok(Facts {
        best: ranked[..edge].iter().map(|p| post_fact(p, tz)).collect(),
        worst: ranked[ranked.len() - least..]
            .iter()
            .rev()
            .map(|p| post_fact(p, tz))
            .collect(),
        formats: numbers::formats(&now.posts),
        posts: now
            .posts
            .iter()
            .rev()
            .take(MAX_POSTS)
            .map(|p| post_fact(p, tz))
            .collect(),
        now: now.sums,
        before: before.sums,
        accounts: now.accounts,
        sources: now.sources,
        goals: r
            .knowledge()
            .settings()
            .await?
            .map(|s| s.goals)
            .unwrap_or_default(),
        learned,
    })
}

/// The first day `n` months before the first day `day`.
pub(crate) fn months_back(day: Date, n: i32) -> Date {
    let month = day.year() * 12 + i32::from(u8::from(day.month())) - 1 - n;
    let (year, month) = (month.div_euclid(12), month.rem_euclid(12) + 1);
    time::Month::try_from(month as u8)
        .ok()
        .and_then(|m| Date::from_calendar_date(year, m, 1).ok())
        .unwrap_or(day)
}

fn months_in(from: Date, to: Date) -> i32 {
    (to.year() - from.year()) * 12 + i32::from(u8::from(to.month()))
        - i32::from(u8::from(from.month()))
        + 1
}

/// The knowledge base's cards with their age, the oldest first: what may have gone stale.
pub(crate) async fn cards(r: &mut dyn TenantRepos, now: OffsetDateTime) -> Result<Value, AppError> {
    let mut cards: Vec<_> = r
        .knowledge()
        .cards()
        .await?
        .into_iter()
        .filter(|c| c.is_live() && c.has_text())
        .collect();
    cards.sort_by_key(|c| c.updated_at);
    Ok(json!({
        "cards": cards
            .iter()
            .map(|c| json!({
                "card_id": c.id,
                "title": c.title,
                "days_since_change": (now - c.updated_at).whole_days(),
                "changed_by": c.updated_by,
            }))
            .collect::<Vec<_>>(),
    }))
}

/// Finished work whose maker is an agent, spread over the period: what a second agent looks at
/// again. A tool call, a check-in or a claim is not a piece of work.
pub(crate) async fn sample(
    r: &mut dyn TenantRepos,
    from: OffsetDateTime,
    until: OffsetDateTime,
) -> Result<Value, AppError> {
    /// Work with a result someone reads: a post's words, an answer, an idea, a person found.
    const WORK: &[&str] = &[
        "studio.piece",
        "inbox.reply.queued",
        "inbox.autoreply.replied",
        "ideas.proposed",
        "content.area.delivered",
        "prospects.created",
        "ads.campaign.proposed",
        "strategy.note_filed",
        "results.insight.written",
    ];
    let mut entries = Vec::new();
    for prefix in WORK {
        entries.extend(
            r.ledger()
                .list(LedgerFilter {
                    action_prefix: Some((*prefix).to_owned()),
                    actor_kind: Some("agent".into()),
                    agent_connection_id: None,
                    limit: LEDGER_READ / WORK.len() as u32,
                    before_id: None,
                })
                .await?
                .into_iter()
                .filter(|e| e.entry.at >= from && e.entry.at < until),
        );
    }
    entries.sort_by_key(|e| e.id);
    // Evenly spread, not the latest twenty.
    let step = entries.len().div_ceil(SAMPLE).max(1);
    let rows: Vec<Value> = entries
        .iter()
        .step_by(step)
        .map(|e| {
            json!({
                "work": e.id.to_string(),
                "action": e.entry.action,
                "subject": e.entry.subject,
                "at": super::day_text(e.entry.at),
                "made_by": e.entry.actor,
            })
        })
        .collect();
    Ok(json!({ "sample": rows, "of": entries.len() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn months_are_counted_back_over_the_year() {
        assert_eq!(months_back(date!(2027 - 01 - 01), 1), date!(2026 - 12 - 01));
        assert_eq!(
            months_back(date!(2027 - 01 - 01), 13),
            date!(2025 - 12 - 01)
        );
        assert_eq!(months_in(date!(2026 - 10 - 01), date!(2026 - 12 - 31)), 3);
    }

    #[test]
    fn an_account_grows_week_by_week() {
        let day = |day: Date, followers: Option<i64>| crate::ports::posts::AccountDay {
            workspace_id: jt_tenancy::WorkspaceId(Uuid::nil()),
            capability_id: jt_capability::CapabilityId(Uuid::nil()),
            day,
            numbers: crate::ports::posts::AccountNumbers {
                followers,
                reach: Some(10),
                ..Default::default()
            },
            raw: [("website_clicks".to_owned(), 1)].into(),
            read_at: OffsetDateTime::UNIX_EPOCH,
        };
        let first = date!(2026 - 10 - 05);
        let days = [
            day(date!(2026 - 10 - 04), Some(100)),
            day(date!(2026 - 10 - 05), Some(101)),
            day(date!(2026 - 10 - 11), Some(103)),
            day(date!(2026 - 10 - 13), None),
            day(date!(2026 - 11 - 04), Some(113)),
        ];
        let w = weeks(&days, first);
        assert_eq!(
            w.iter()
                .map(|w| (w.from.as_str(), w.followers, w.gained, w.reach))
                .collect::<Vec<_>>(),
            [
                ("2026-10-05", Some(103), Some(3), Some(20)),
                ("2026-10-12", None, None, Some(10)),
                ("2026-11-02", Some(113), Some(10), Some(10)),
            ]
        );
        assert_eq!(w[0].link_clicks, Some(2));
        // 10 on 103 in 28 days.
        assert_eq!(yearly(&w), Some(127));
        assert_eq!(yearly(&w[..1]), None);
    }

    #[test]
    fn what_nobody_counted_is_no_zero() {
        assert_eq!(sum([None, None].into_iter()), None);
        assert_eq!(sum([None, Some(0), Some(3)].into_iter()), Some(3));
    }
}

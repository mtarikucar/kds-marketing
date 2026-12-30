//! What modules that are not Jeeta's own measured (and what was given to the results by hand):
//! posts and channels Jeeta has no account of. They come in as `result` records, by type and
//! never by a module's name, and stand in the reviews (`super::facts`) and in the notices
//! (`super::watch`) beside Jeeta's own.
use std::collections::BTreeMap;

use time::format_description::well_known::{Iso8601, Rfc3339};
use time::{Date, OffsetDateTime};

use super::{GoalRow, SourceRow, named_posts, numbers, result_source, tally, txt};
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::flow::MAX_FLOW_SPAN;
use crate::usecases::flow::{self, RecordOut, kind};
use crate::usecases::modules::RESULTS;
use crate::usecases::studio::posts as post_rules;

/// The results that came in from `span.0` to `span.1` and no module of Jeeta's own measured,
/// each writer's newest first.
pub(crate) async fn results(
    r: &mut dyn TenantRepos,
    span: (OffsetDateTime, OffsetDateTime),
) -> Result<Vec<RecordOut>, AppError> {
    flow::arrived_from_others(r, RESULTS, kind::RESULT, span, false, MAX_FLOW_SPAN).await
}

/// When the first such result since `since` came in.
pub(crate) async fn first_at(
    r: &mut dyn TenantRepos,
    since: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, AppError> {
    let firsts = flow::arrived_from_others(r, RESULTS, kind::RESULT, (since, now), true, 1).await?;
    Ok(firsts.iter().map(|x| x.created_at).min())
}

/// The day a result is about: the one it names, else the day it came in.
fn day_of(record: &RecordOut, tz: chrono_tz::Tz) -> Date {
    let named = txt(&record.data, "measured_at").and_then(|v| {
        OffsetDateTime::parse(v, &Rfc3339)
            .map(|at| post_rules::local_day(tz, at))
            .or_else(|_| Date::parse(v, &Iso8601::DATE))
            .ok()
    });
    named.unwrap_or_else(|| post_rules::local_day(tz, record.created_at))
}

fn reached(record: &RecordOut) -> Option<i64> {
    let m = &record.data["metrics"];
    m["reach"].as_i64().or_else(|| m["impressions"].as_i64())
}

/// The posts among `records`, each once by its highest count (a post is counted again as it
/// ages), out on the day its first result came in, and held against the median of the other posts
/// the same writer measured. A post Jeeta itself put out is left to its own numbers, whether it
/// is named by Jeeta's id or the platform's.
pub(crate) async fn posts(
    r: &mut dyn TenantRepos,
    records: &[RecordOut],
    goal: &GoalRow,
) -> Result<Vec<SourceRow>, AppError> {
    let mut seen: BTreeMap<String, (&RecordOut, OffsetDateTime)> = BTreeMap::new();
    for x in records {
        if let Some((source, "post", _)) = result_source(x) {
            let (held, first) = seen.entry(source).or_insert((x, x.created_at));
            *first = x.created_at.min(*first);
            if reached(x) > reached(held) {
                *held = x;
            }
        }
    }
    if seen.is_empty() {
        return Ok(Vec::new());
    }
    for p in r.studio().list_publications().await? {
        seen.remove(&format!("post:{}", p.external_id));
    }
    let kept: Vec<RecordOut> = seen.values().map(|(x, _)| (*x).clone()).collect();
    let (mut rows, _) = tally(&kept, goal);
    named_posts(r, &mut rows).await?;
    rows.retain(|p| p.post.is_none());
    for p in &mut rows {
        if let Some((x, first)) = seen.get(&p.source) {
            p.url = x.link.clone();
            p.published_at = Some(*first);
        }
    }
    let feed: Vec<_> = rows
        .iter()
        .map(|p| (p.source.clone(), p.measured_by.clone(), numbers::seen(p)))
        .collect();
    for p in &mut rows {
        let reach = numbers::seen(p);
        let beside: Vec<f64> = feed
            .iter()
            .filter(|(source, by, _)| *source != p.source && *by == p.measured_by)
            .filter_map(|(.., n)| n.map(|n| n as f64))
            .collect();
        let own_posts = beside.len();
        let own_median = (own_posts >= numbers::OWN_POSTS_MIN)
            .then(|| numbers::median(beside).map(numbers::whole))
            .flatten();
        p.post = Some(numbers::PostView {
            engagement_rate: numbers::rate(p.engagements, reach),
            save_rate: numbers::rate(p.saves, reach),
            share_rate: numbers::rate(p.shares, reach),
            against_own: numbers::against(reach, own_median),
            own_median,
            own_posts,
            ..numbers::PostView::default()
        });
    }
    Ok(rows)
}

/// A channel another module measured.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Channel {
    pub measured_by: String,
    pub name: String,
}

/// How many each channel among `records` reached day by day; the newest result of a day counts.
pub(crate) fn channels(
    records: &[RecordOut],
    tz: chrono_tz::Tz,
) -> BTreeMap<Channel, BTreeMap<Date, i64>> {
    let mut out: BTreeMap<_, BTreeMap<Date, i64>> = BTreeMap::new();
    for x in records {
        if let (Some((_, "channel", name)), Some(n)) = (result_source(x), reached(x)) {
            out.entry(Channel {
                measured_by: x.producer.clone(),
                name,
            })
            .or_default()
            .entry(day_of(x, tz))
            .or_insert(n);
        }
    }
    out
}

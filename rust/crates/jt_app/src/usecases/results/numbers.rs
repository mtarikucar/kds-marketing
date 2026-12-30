//! What a post's counters say beside something: the people it reached, the account's own recent
//! posts and accounts of its size. Pure: everything is read by the caller.
use super::SourceRow;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use time::OffsetDateTime;
use uuid::Uuid;

/// How many of the account's posts before a post its reach is held against.
pub const OWN_POSTS: usize = 10;
/// Fewer earlier posts than this say nothing yet.
pub(super) const OWN_POSTS_MIN: usize = 3;

/// Median reach of an Instagram post by the account's followers: the tier's upper bound (not
/// included), and the reach. Buffer's public benchmarks (27 million posts, 273,000 accounts; the
/// first tier read in December 2026, the others from its August 2026 edition). Changing them is
/// changing this list.
const REACH_BY_FOLLOWERS: &[(i64, i64)] = &[
    (1_000, 33),
    (5_000, 186),
    (10_000, 499),
    (50_000, 1_223),
    (100_000, 3_488),
    (500_000, 7_817),
    (1_000_000, 17_065),
    (i64::MAX, 73_557),
];

/// The median reach of a post on an Instagram account with `followers`.
pub fn usual_reach(followers: i64) -> i64 {
    REACH_BY_FOLLOWERS
        .iter()
        .find(|(below, _)| followers < *below)
        .map_or(0, |(_, reach)| *reach)
}

/// A post beside the people it reached, its account's recent posts and accounts of its size.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PostView {
    /// `story`, `feed_post`, `carousel`, `reel` or `tiktok_video`; unset for a post made outside
    /// Jeeta's own formats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The account it went out on.
    pub capability_id: Uuid,
    /// The account's kind (`instagram`, `facebook_page`, …).
    pub channel: String,
    /// Of 100 people reached, how many did something with it, saved it, shared it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engagement_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_rate: Option<f64>,
    /// A story's: of 100 people who saw it, how many left the stories there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_rate: Option<f64>,
    /// The median reach of the account's posts before it (at most [`OWN_POSTS`]), and of how
    /// many; unset below three.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_median: Option<i64>,
    pub own_posts: usize,
    /// Its reach against that median, in percent: 40 is 40% more, -25 a quarter less.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub against_own: Option<i64>,
    /// The median reach on accounts of its size (Instagram only), and its reach against it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub against_usual: Option<i64>,
}

/// One format's posts on one account over the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormatRow {
    pub capability_id: Uuid,
    pub channel: String,
    pub format: String,
    pub posts: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_reach: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_engagement_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_save_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_share_rate: Option<f64>,
}

/// `part` of `whole` in percent, one decimal; nothing of nobody is not a rate.
pub fn rate(part: Option<i64>, whole: Option<i64>) -> Option<f64> {
    let (part, whole) = (part?, whole.filter(|w| *w > 0)?);
    Some((part as f64 * 1000.0 / whole as f64).round() / 10.0)
}

/// How far `value` is from `other`, in percent.
pub fn against(value: Option<i64>, other: Option<i64>) -> Option<i64> {
    let (value, other) = (value?, other.filter(|o| *o > 0)?);
    Some(((value - other) as f64 * 100.0 / other as f64).round() as i64)
}

/// The middle of `values`; of an even count, the mean of the two in the middle.
pub fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    match n {
        0 => None,
        n if n % 2 == 1 => Some(values[n / 2]),
        n => Some((values[n / 2 - 1] + values[n / 2]) / 2.0),
    }
}

pub(super) fn whole(v: f64) -> i64 {
    v.round() as i64
}
fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Fills each post's view (its account and format known already) out of the posts' own counters
/// and their accounts' `followers`.
pub fn judge(rows: &mut [SourceRow], followers: &BTreeMap<Uuid, i64>) {
    // A story reaches other people for other reasons: it is held against nothing here.
    let feed: Vec<(Uuid, OffsetDateTime, i64)> = rows
        .iter()
        .filter_map(|r| {
            let post = r.post.as_ref().filter(|p| !is_story(p))?;
            Some((post.capability_id, r.published_at?, seen(r)?))
        })
        .collect();
    for r in rows {
        let (reach, engagements) = (seen(r), r.engagements);
        let (saves, shares, exits, at) = (r.saves, r.shares, r.exits, r.published_at);
        let Some(post) = r.post.as_mut() else {
            continue;
        };
        post.engagement_rate = rate(engagements, reach);
        post.save_rate = rate(saves, reach);
        post.share_rate = rate(shares, reach);
        post.exit_rate = rate(exits, reach);
        if is_story(post) {
            continue;
        }
        let mut before: Vec<_> = feed
            .iter()
            .filter(|(account, on, _)| {
                *account == post.capability_id && at.is_some_and(|at| *on < at)
            })
            .collect();
        before.sort_by_key(|(_, on, _)| std::cmp::Reverse(*on));
        before.truncate(OWN_POSTS);
        post.own_posts = before.len();
        if before.len() >= OWN_POSTS_MIN {
            post.own_median = median(before.iter().map(|(_, _, n)| *n as f64).collect()).map(whole);
        }
        post.against_own = against(reach, post.own_median);
        if post.channel == "instagram" {
            post.usual = followers.get(&post.capability_id).map(|f| usual_reach(*f));
        }
        post.against_usual = against(reach, post.usual);
    }
}

/// How many a post reached; on a platform that counts views alone, those.
pub fn seen(r: &SourceRow) -> Option<i64> {
    r.reach.or(r.impressions)
}

pub fn is_story(post: &PostView) -> bool {
    post.format.as_deref() == Some("story")
}

/// The window's posts by account and format, each in the middle of its own kind: the most
/// reaching format of an account first.
pub fn formats(rows: &[SourceRow]) -> Vec<FormatRow> {
    let mut by: BTreeMap<(Uuid, String), Vec<(&SourceRow, &PostView)>> = BTreeMap::new();
    for r in rows {
        if let Some(p) = &r.post
            && let Some(f) = &p.format
        {
            by.entry((p.capability_id, f.clone()))
                .or_default()
                .push((r, p));
        }
    }
    let mut out: Vec<FormatRow> = by
        .into_iter()
        .map(|((capability_id, format), posts)| {
            let of = |pick: fn(&PostView) -> Option<f64>| {
                median(posts.iter().filter_map(|(_, p)| pick(p)).collect()).map(tenth)
            };
            FormatRow {
                capability_id,
                channel: posts[0].1.channel.clone(),
                format,
                posts: posts.len(),
                median_reach: median(
                    posts
                        .iter()
                        .filter_map(|(r, _)| seen(r).map(|n| n as f64))
                        .collect(),
                )
                .map(whole),
                median_engagement_rate: of(|p| p.engagement_rate),
                median_save_rate: of(|p| p.save_rate),
                median_share_rate: of(|p| p.share_rate),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        a.capability_id
            .cmp(&b.capability_id)
            .then(b.median_reach.cmp(&a.median_reach))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn post(day: i64, format: &str, reach: i64) -> SourceRow {
        SourceRow {
            source: format!("post:{day}"),
            kind: "post".into(),
            reach: Some(reach),
            engagements: Some(5),
            saves: Some(1),
            exits: (format == "story").then_some(6),
            published_at: Some(OffsetDateTime::UNIX_EPOCH + Duration::days(day)),
            post: Some(PostView {
                format: Some(format.into()),
                channel: "instagram".into(),
                ..PostView::default()
            }),
            ..SourceRow::default()
        }
    }

    #[test]
    fn a_post_is_held_against_the_ones_before_it_and_accounts_of_its_size() {
        let mut rows = vec![
            post(4, "reel", 80),
            post(3, "feed_post", 60),
            post(2, "story", 500),
            post(1, "feed_post", 40),
            post(0, "carousel", 20),
        ];
        judge(&mut rows, &[(Uuid::nil(), 68)].into());
        let view = |i: usize| rows[i].post.clone().unwrap();
        // Three posts before it (the story is none of them): 20, 40, 60.
        assert_eq!((view(0).own_posts, view(0).own_median), (3, Some(40)));
        assert_eq!(view(0).against_own, Some(100));
        assert_eq!(
            (view(0).usual, view(0).against_usual),
            (Some(33), Some(142))
        );
        assert_eq!(view(0).engagement_rate, Some(6.3));
        assert_eq!(view(0).save_rate, Some(1.3));
        // Two are too few to say.
        assert_eq!((view(1).own_posts, view(1).against_own), (2, None));
        // A story is held against nothing; how many left there is its own number.
        assert_eq!((view(2).usual, view(2).own_median), (None, None));
        assert_eq!(view(2).exit_rate, Some(1.2));

        let f = formats(&rows);
        assert_eq!(
            f.iter()
                .map(|f| (f.format.as_str(), f.posts, f.median_reach))
                .collect::<Vec<_>>(),
            [
                ("story", 1, Some(500)),
                ("reel", 1, Some(80)),
                ("feed_post", 2, Some(50)),
                ("carousel", 1, Some(20)),
            ]
        );
    }

    #[test]
    fn a_rate_of_nobody_is_no_rate() {
        assert_eq!(rate(Some(3), Some(0)), None);
        assert_eq!(rate(None, Some(10)), None);
        assert_eq!(rate(Some(0), Some(10)), Some(0.0));
        assert_eq!(against(Some(30), Some(40)), Some(-25));
        assert_eq!((usual_reach(999), usual_reach(1_000)), (33, 186));
    }
}

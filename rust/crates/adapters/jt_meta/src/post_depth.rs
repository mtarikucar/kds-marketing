//! One of an Instagram account's own posts in depth, and who the account's audience is; both
//! read on demand and never stored.
//!
//! **A post** ([`own_post`]): `GET /{media}?fields=…` ([`POST_FIELDS`]; its owner must be the
//! connected account, as for a post's image), then `GET /{media}/insights?metric=…` with the
//! metrics Meta gives for its kind ([`REEL_METRICS`] for a reel, [`FEED_METRICS`] for anything
//! else). Meta refuses a whole read for one metric it does not give this post: each metric is
//! then read on its own, and every counter still missing is named with why, never zeroed. A
//! video's file address is given as Meta signs it now, with the file's first bytes
//! ([`VIDEO_HEAD_BYTES`], from Meta's media CDN without a token) so a length can be read from
//! them: Graph states none.
//!
//! **The audience** ([`audience`]): `GET /{ig}/insights` for `follower_demographics` and
//! `engaged_audience_demographics` (one breakdown a call: Meta takes no two together),
//! `online_followers`, and `follows_and_unfollows` over the last 30 days. Meta gives the
//! demographics only to an account with at least 100 followers (or engaged people); a part it
//! refuses is absent and named, the rest still answers.

use std::collections::BTreeMap;

use jt_app::ports::connectors::{
    AccountAudience, AudienceCut, AudienceRow, OWN_POST_DEEP_METRICS, OwnPostDeep, OwnPostKind,
    OwnPostRead, Unavailable,
};
use jt_connector::{ConnectorError, Credential};
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use url::Url;

use crate::MetaConnector;
use crate::credential::account_of;
use crate::graph::{integer, node};
use crate::insights::too_few_viewers;
use crate::own_posts::{Identity, MEDIA_FIELDS, Via, identity, ownership, post, via};

/// The fields one post is read with: those of a listed post, where its file is and whose it is.
pub(crate) const POST_FIELDS: &str = "media_url,owner{id},username";

/// The insights metrics Meta gives for a reel.
pub(crate) const REEL_METRICS: &[&str] = &[
    "reach",
    "saved",
    "shares",
    "views",
    "total_interactions",
    "reposts",
    "ig_reels_avg_watch_time",
    "ig_reels_video_view_total_time",
    "reels_skip_rate",
];

/// The insights metrics Meta gives for a post in the feed (an image, a carousel, a video).
pub(crate) const FEED_METRICS: &[&str] = &[
    "reach",
    "saved",
    "shares",
    "views",
    "total_interactions",
    "reposts",
    "follows",
    "profile_visits",
];

/// The insights metrics by Meta's name and the port's name for each. Meta states the two watch
/// times in milliseconds and the skip rate as a percentage.
const NAMES: &[(&str, &str)] = &[
    ("reach", "reach"),
    ("saved", "saves"),
    ("shares", "shares"),
    ("views", "views"),
    ("total_interactions", "interactions"),
    ("reposts", "reposts"),
    ("follows", "follows"),
    ("profile_visits", "profile_visits"),
    ("ig_reels_avg_watch_time", "avg_watch_ms"),
    ("ig_reels_video_view_total_time", "total_watch_ms"),
    ("reels_skip_rate", "skip_rate_bp"),
];

/// The counters that come with the post itself, without the insights permission.
const BASIC: &[&str] = &["likes", "comments"];

/// How much of a video's file is read for its length: where a file made for streaming keeps it.
pub(crate) const VIDEO_HEAD_BYTES: usize = 512 * 1024;

/// The ways an audience is cut, by Meta's breakdown name (the port's name is the same).
const CUTS: &[&str] = &["age", "gender", "city", "country"];

/// The timeframes the engaged audience is asked over, best first (Meta dropped some of them
/// in some versions: the next is tried when one is refused).
const ENGAGED_TIMEFRAMES: &[&str] = &["this_month", "last_30_days"];

/// The value of one metric row: its last value, or its total.
fn value_of(row: &Value) -> Option<&Value> {
    row["values"]
        .as_array()
        .and_then(|values| values.last())
        .map(|v| &v["value"])
        .or_else(|| row.get("total_value").map(|t| &t["value"]))
}

/// `{port name: value}` of an insights answer: whole numbers as they are; the skip rate, a
/// percentage that may carry a fraction, in hundredths of a percent.
pub(crate) fn counters(answer: &Value) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for row in answer["data"].as_array().into_iter().flatten() {
        let Some((_, name)) = row["name"]
            .as_str()
            .and_then(|meta| NAMES.iter().find(|(m, _)| *m == meta))
        else {
            continue;
        };
        let Some(value) = value_of(row) else {
            continue;
        };
        let value = if *name == "skip_rate_bp" {
            value
                .as_f64()
                .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
                .filter(|p| p.is_finite() && (0.0..=100.0).contains(p))
                .map(|p| (p * 100.0).round() as i64)
        } else {
            integer(value)
        };
        if let Some(value) = value {
            out.insert((*name).to_owned(), value);
        }
    }
    out
}

/// Why a part Meta refused with `e` is missing; `None` for a refusal that is not about the
/// part (a throttle, a dead login, a failure in transit), which the caller answers with.
fn reason(e: &ConnectorError) -> Option<Unavailable> {
    match e {
        e if too_few_viewers(e) => Some(Unavailable::NotGiven),
        ConnectorError::Permission { .. } => Some(Unavailable::PermissionNotGranted),
        ConnectorError::Permanent { .. } => Some(Unavailable::NotGiven),
        _ => None,
    }
}

/// The post `post_id` in depth (see the module docs); `None` for a kind that is not Instagram.
pub(crate) async fn own_post(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    post_id: &str,
    insights: bool,
) -> Result<Option<OwnPostRead>, ConnectorError> {
    let Some(via) = via(cred, public)? else {
        return Ok(None);
    };
    let id = node(post_id)?;
    let fields = format!("{MEDIA_FIELDS},{POST_FIELDS}");
    let answer = via.get(connector, &[id], &[("fields", &fields)]).await?;
    if ownership(&answer, &Identity::stored(public)).is_err() {
        let live = identity(connector, via, public).await?;
        if let Err(check) = ownership(&answer, &live) {
            return Ok(Some(OwnPostRead::NotTheAccounts(check)));
        }
    }
    let mut found =
        post(&answer).ok_or_else(|| ConnectorError::permanent("not a post this port reads"))?;
    let asked: &[&str] = if found.kind == OwnPostKind::Reel {
        REEL_METRICS
    } else {
        FEED_METRICS
    };
    let mut unavailable = BTreeMap::new();
    if insights {
        let read = read_insights(connector, via, id, asked).await?;
        for (name, value) in read.counters {
            found.metrics.entry(name).or_insert(value);
        }
        unavailable = read.unavailable;
    }
    for name in OWN_POST_DEEP_METRICS {
        if found.metrics.contains_key(*name) || unavailable.contains_key(*name) {
            continue;
        }
        let why = if !insights && !BASIC.contains(name) {
            Unavailable::PermissionNotGranted
        } else {
            Unavailable::NotGiven
        };
        unavailable.insert((*name).to_owned(), why);
    }
    let video = matches!(found.kind, OwnPostKind::Reel | OwnPostKind::Video);
    let video_url = answer["media_url"]
        .as_str()
        .filter(|_| video)
        .and_then(|u| Url::parse(u).ok());
    // A file whose head cannot be read (an address off Meta's hosts, a file gone) leaves the
    // post without a length; its counters still answer.
    let video_head = match &video_url {
        Some(url) => connector
            .download_head(url.clone(), VIDEO_HEAD_BYTES)
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    Ok(Some(OwnPostRead::Post(Box::new(OwnPostDeep {
        post: found,
        unavailable,
        duration_ms: None,
        video_url: video_url.filter(|u| u.scheme() == "https"),
        video_head,
    }))))
}

/// What the insights of one post gave, and what they did not with why.
struct Insights {
    counters: BTreeMap<String, i64>,
    unavailable: BTreeMap<String, Unavailable>,
}

/// The `asked` metrics of post `id`: together, and one by one when Meta refuses them together
/// for something other than the permission.
async fn read_insights(
    connector: &MetaConnector,
    via: Via<'_>,
    id: &str,
    asked: &[&str],
) -> Result<Insights, ConnectorError> {
    let port = |meta: &str| {
        NAMES
            .iter()
            .find(|(m, _)| *m == meta)
            .map(|(_, name)| (*name).to_owned())
    };
    let path = [id, "insights"];
    let mut out = Insights {
        counters: BTreeMap::new(),
        unavailable: BTreeMap::new(),
    };
    match via
        .get(connector, &path, &[("metric", &asked.join(","))])
        .await
    {
        Ok(answer) => out.counters = counters(&answer),
        Err(e @ ConnectorError::Permission { .. }) => {
            let why = reason(&e).unwrap_or(Unavailable::PermissionNotGranted);
            for name in asked.iter().filter_map(|m| port(m)) {
                out.unavailable.insert(name, why);
            }
        }
        Err(ConnectorError::Permanent { .. }) => {
            for metric in asked {
                match via.get(connector, &path, &[("metric", metric)]).await {
                    Ok(answer) => out.counters.extend(counters(&answer)),
                    Err(e) => match (reason(&e), port(metric)) {
                        (Some(why), Some(name)) => {
                            out.unavailable.insert(name, why);
                        }
                        _ => return Err(e),
                    },
                }
            }
        }
        Err(e) => return Err(e),
    }
    Ok(out)
}

/// The rows of a demographics answer cut one way: `data[0].total_value.breakdowns[0].results`,
/// each `{dimension_values: [key], value}`; the largest first.
fn cut_rows(answer: &Value) -> Vec<AudienceRow> {
    let results = &answer["data"][0]["total_value"]["breakdowns"][0]["results"];
    let mut rows: Vec<AudienceRow> = results
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(AudienceRow {
                key: r["dimension_values"][0].as_str()?.to_owned(),
                people: integer(&r["value"])?,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.people.cmp(&a.people).then_with(|| a.key.cmp(&b.key)));
    rows
}

/// One demographics metric cut every way of [`CUTS`]. `Err` carries why it is missing as a
/// whole (the first cut refused); a later cut refused is only left out.
async fn demographics(
    connector: &MetaConnector,
    via: Via<'_>,
    account: &str,
    metric: &str,
    timeframes: &[Option<&str>],
) -> Result<Result<Vec<AudienceCut>, Unavailable>, ConnectorError> {
    let path = [account, "insights"];
    let mut cuts = Vec::new();
    let mut timeframe = None;
    for by in CUTS {
        let tries: Vec<Option<&str>> = match timeframe {
            Some(chosen) => vec![chosen],
            None => timeframes.to_vec(),
        };
        let mut refused = None;
        let mut rows = None;
        for candidate in tries {
            let mut query = vec![
                ("metric", metric),
                ("period", "lifetime"),
                ("metric_type", "total_value"),
                ("breakdown", *by),
            ];
            if let Some(t) = candidate {
                query.push(("timeframe", t));
            }
            match via.get(connector, &path, &query).await {
                Ok(answer) => {
                    timeframe = Some(candidate);
                    rows = Some(cut_rows(&answer));
                    break;
                }
                Err(e) => match reason(&e) {
                    Some(why) => refused = Some(why),
                    None => return Err(e),
                },
            }
        }
        match (rows, refused) {
            (Some(rows), _) if !rows.is_empty() => cuts.push(AudienceCut {
                by: (*by).to_owned(),
                rows,
            }),
            (Some(_), _) => {}
            (None, why) if cuts.is_empty() && *by == CUTS[0] => {
                return Ok(Err(why.unwrap_or(Unavailable::NotGiven)));
            }
            (None, _) => {}
        }
    }
    if cuts.is_empty() {
        return Ok(Err(Unavailable::NotGiven));
    }
    Ok(Ok(cuts))
}

/// The hours the followers are online, from an `online_followers` answer: the last day that
/// has any, as `{hour: people}` in the hour's order.
fn online_rows(answer: &Value) -> Vec<AudienceRow> {
    let days = answer["data"][0]["values"].as_array();
    let Some(day) = days
        .into_iter()
        .flatten()
        .rev()
        .filter_map(|v| v["value"].as_object())
        .find(|hours| !hours.is_empty())
    else {
        return Vec::new();
    };
    let mut rows: Vec<(u8, i64)> = day
        .iter()
        .filter_map(|(hour, people)| Some((hour.parse().ok()?, integer(people)?)))
        .filter(|(hour, _)| *hour < 24)
        .collect();
    rows.sort_unstable();
    rows.into_iter()
        .map(|(hour, people)| AudienceRow {
            key: hour.to_string(),
            people,
        })
        .collect()
}

/// Who followed and who unfollowed, from a `follows_and_unfollows` answer cut by
/// `follow_type`: Meta counts those who followed under `FOLLOWER` and those who left under
/// `NON_FOLLOWER`.
fn follow_counts(answer: &Value) -> (Option<i64>, Option<i64>) {
    let results = &answer["data"][0]["total_value"]["breakdowns"][0]["results"];
    let of = |kind: &str| {
        results
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["dimension_values"][0].as_str() == Some(kind))
            .and_then(|r| integer(&r["value"]))
    };
    (of("FOLLOWER"), of("NON_FOLLOWER"))
}

/// Who the account's audience is at `now` (see the module docs); `None` for a kind that is not
/// Instagram.
pub(crate) async fn audience(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    now: OffsetDateTime,
) -> Result<Option<AccountAudience>, ConnectorError> {
    let Some(via) = via(cred, public)? else {
        return Ok(None);
    };
    let account = node(account_of(public).unwrap_or("me"))?;
    let path = [account, "insights"];
    let mut out = AccountAudience::default();

    match demographics(connector, via, account, "follower_demographics", &[None]).await? {
        Ok(cuts) => out.followers = cuts,
        Err(why) => {
            out.unavailable.insert("followers".to_owned(), why);
        }
    }
    let timeframes: Vec<Option<&str>> = ENGAGED_TIMEFRAMES.iter().map(|t| Some(*t)).collect();
    match demographics(
        connector,
        via,
        account,
        "engaged_audience_demographics",
        &timeframes,
    )
    .await?
    {
        Ok(cuts) => out.engaged = cuts,
        Err(why) => {
            out.unavailable.insert("engaged".to_owned(), why);
        }
    }

    let online = via
        .get(
            connector,
            &path,
            &[("metric", "online_followers"), ("period", "lifetime")],
        )
        .await;
    match online {
        Ok(answer) => {
            out.online_hours = online_rows(&answer);
            if out.online_hours.is_empty() {
                out.unavailable
                    .insert("online_hours".to_owned(), Unavailable::NotGiven);
            }
        }
        Err(e) => match reason(&e) {
            Some(why) => {
                out.unavailable.insert("online_hours".to_owned(), why);
            }
            None => return Err(e),
        },
    }

    let until = now.unix_timestamp().to_string();
    let since = (now - Duration::days(30)).unix_timestamp().to_string();
    let follows = via
        .get(
            connector,
            &path,
            &[
                ("metric", "follows_and_unfollows"),
                ("period", "day"),
                ("metric_type", "total_value"),
                ("breakdown", "follow_type"),
                ("since", &since),
                ("until", &until),
            ],
        )
        .await;
    match follows {
        Ok(answer) => {
            (out.follows, out.unfollows) = follow_counts(&answer);
            if out.follows.is_none() && out.unfollows.is_none() {
                out.unavailable
                    .insert("follows".to_owned(), Unavailable::NotGiven);
            }
        }
        Err(e) => match reason(&e) {
            Some(why) => {
                out.unavailable.insert("follows".to_owned(), why);
            }
            None => return Err(e),
        },
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counters_take_the_ports_names_and_the_skip_rate_in_hundredths() {
        let got = counters(&json!({"data": [
            {"name": "saved", "values": [{"value": 4}]},
            {"name": "ig_reels_avg_watch_time", "values": [{"value": 5321}]},
            {"name": "reels_skip_rate", "values": [{"value": 37.25}]},
            {"name": "profile_visits", "total_value": {"value": 9}},
            {"name": "navigation", "values": [{"value": {"a": 1}}]},
        ]}));
        assert_eq!(got["saves"], 4);
        assert_eq!(got["avg_watch_ms"], 5321);
        assert_eq!(got["skip_rate_bp"], 3725);
        assert_eq!(got["profile_visits"], 9);
        assert_eq!(got.len(), 4);
    }

    #[test]
    fn a_cut_is_read_largest_first() {
        let rows = cut_rows(
            &json!({"data": [{"total_value": {"breakdowns": [{"results": [
                {"dimension_values": ["18-24"], "value": 10},
                {"dimension_values": ["25-34"], "value": 40},
            ]}]}}]}),
        );
        assert_eq!(rows[0].key, "25-34");
        assert_eq!(rows[1].people, 10);
    }

    #[test]
    fn online_hours_are_the_last_day_that_has_any() {
        let rows = online_rows(&json!({"data": [{"values": [
            {"value": {"0": 3, "13": 20, "9": 7}},
            {"value": {}},
        ]}]}));
        let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["0", "9", "13"]);
    }

    #[test]
    fn follows_and_unfollows_by_follow_type() {
        let answer = json!({"data": [{"total_value": {"breakdowns": [{"results": [
            {"dimension_values": ["FOLLOWER"], "value": 12},
            {"dimension_values": ["NON_FOLLOWER"], "value": 5},
        ]}]}}]});
        assert_eq!(follow_counts(&answer), (Some(12), Some(5)));
    }
}

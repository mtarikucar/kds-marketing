//! Organic counters of posts and accounts.
//!
//! - Facebook post: `GET /{post}/insights?metric=…` ([`FACEBOOK_POST_METRICS`]);
//! - Facebook Page: `GET /{page}?fields=followers_count,fan_count`;
//! - Instagram media: `GET /{media}/insights?metric=…` ([`INSTAGRAM_MEDIA_METRICS`]),
//!   and of a reel [`INSTAGRAM_REEL_METRICS`];
//! - Instagram story: `GET /{media}/insights?metric=…` ([`INSTAGRAM_STORY_METRICS`]), then its
//!   `navigation` broken down by how people moved, both only while the story is up (24 hours);
//! - Instagram account: `GET /{ig}?fields=followers_count,follows_count,media_count`, then the
//!   last day's `GET /{ig}/insights?metric=…` ([`INSTAGRAM_DAY_METRICS`]).
//!
//! Instagram goes through the Graph API with a Page or a Unified Login token, or `graph.instagram.com` with an
//! Instagram Login token. Counters are kept under the provider's own names; a metric whose value
//! is not a whole number (Meta answers some with objects) is left out. Meta retires metrics from
//! time to time (2025-04, 2025-11 and 2026-06 so far): the lists below are where to follow it.

use std::fmt;

use jt_app::ports::connectors::{AccountMetrics, PostMetrics, StoryMetrics};
use jt_connector::{ConnectorError, Credential};
use serde_json::Value;

use crate::credential::{MetaCred, account_of, kind_of};
use crate::graph::{integer, node};
use crate::{Masked, MetaConnector};

/// The metrics read for a Facebook post: views (`post_media_view`, which replaced
/// `post_impressions` in 2025-11), unique viewers (`post_total_media_view_unique`, which replaced
/// `post_impressions_unique` in 2026-06) and likes. `post_clicks` answers with an object, never a
/// whole number, so it is not asked for.
pub(crate) const FACEBOOK_POST_METRICS: &str =
    "post_media_view,post_total_media_view_unique,post_reactions_like_total";

/// The metrics read for an Instagram media.
pub(crate) const INSTAGRAM_MEDIA_METRICS: &str =
    "reach,likes,comments,saved,shares,total_interactions";

/// The metrics read for an Instagram story. Likes, comments and saves are not a story's.
pub(crate) const INSTAGRAM_STORY_METRICS: &str =
    "reach,views,replies,shares,total_interactions,follows,profile_visits";

/// How people moved through a story: Instagram's action, and the name it is kept under.
const STORY_MOVES: &[(&str, &str)] = &[
    ("tap_forward", "taps_forward"),
    ("tap_back", "taps_back"),
    ("tap_exit", "exits"),
    ("swipe_forward", "swipes_forward"),
];

/// What Instagram answers for a story fewer than five people saw (its error has the code of a
/// missing permission, so only the text tells them apart).
const TOO_FEW_VIEWERS: &str = "not enough viewers";

/// Whether `e` is Instagram keeping back a story's counters for want of viewers.
pub(crate) fn too_few_viewers(e: &ConnectorError) -> bool {
    e.to_string().to_lowercase().contains(TOO_FEW_VIEWERS)
}

/// The metrics read for an Instagram account: the 24 hours before the reading.
pub(crate) const INSTAGRAM_DAY_METRICS: &str =
    "reach,views,accounts_engaged,total_interactions,profile_views,website_clicks";

/// How a reel was watched: the average play time and the share that left in the first three
/// seconds. Meta gives them for reels alone and refuses them of any other post, so they are asked
/// for on their own and kept only when they come, under the port's names.
pub(crate) const INSTAGRAM_REEL_METRICS: &str = "ig_reels_avg_watch_time,reels_skip_rate";

/// The fields read for a Facebook Page.
const FACEBOOK_PAGE_FIELDS: &str = "followers_count,fan_count";

/// The fields read for an Instagram account.
const INSTAGRAM_ACCOUNT_FIELDS: &str = "followers_count,follows_count,media_count";

/// Where a read goes, with which token. `Debug` masks the token.
enum Reader<'a> {
    Graph(&'a str),
    Instagram(&'a str),
}

impl fmt::Debug for Reader<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reader::Graph(_) => f.debug_tuple("Graph").field(&Masked).finish(),
            Reader::Instagram(_) => f.debug_tuple("Instagram").field(&Masked).finish(),
        }
    }
}

impl Reader<'_> {
    async fn get(
        &self,
        connector: &MetaConnector,
        segments: &[&str],
        query: &[(&str, &str)],
    ) -> Result<Value, ConnectorError> {
        match self {
            Reader::Graph(token) => {
                let app = connector.graph_app()?;
                connector.graph_get(&app, token, segments, query).await
            }
            Reader::Instagram(token) => connector.instagram_get(token, segments, query).await,
        }
    }
}

/// Whether the capability is an Instagram one, and how to read it: by its kind (never guessed:
/// without a Meta kind, `Permanent` "kind_key missing").
fn reader<'a>(cred: &MetaCred<'a>, public: &Value) -> Result<(bool, Reader<'a>), ConnectorError> {
    match (kind_of(public)?, *cred) {
        ("instagram", MetaCred::Instagram { token }) => Ok((true, Reader::Instagram(token))),
        (
            "instagram",
            MetaCred::Page { token, .. }
            | MetaCred::User { token }
            | MetaCred::InstagramAccount { token, .. },
        ) => Ok((true, Reader::Graph(token))),
        ("facebook_page", MetaCred::Page { token, .. } | MetaCred::User { token }) => {
            Ok((false, Reader::Graph(token)))
        }
        _ => Err(ConnectorError::permanent(
            "this capability has no post or account counters",
        )),
    }
}

/// `{name: value}` of an insights answer's `data` (each metric's last whole-number value).
pub(crate) fn metrics_of(answer: &Value) -> PostMetrics {
    let mut out = PostMetrics::default();
    for row in answer["data"].as_array().into_iter().flatten() {
        let Some(name) = row["name"].as_str() else {
            continue;
        };
        let value = row["values"]
            .as_array()
            .and_then(|values| values.last())
            .map(|v| &v["value"])
            .or_else(|| row.get("total_value").map(|t| &t["value"]));
        if let Some(value) = value.and_then(integer) {
            out.metrics.insert(name.to_owned(), value);
        }
    }
    out
}

/// The counters of post `post_id`.
pub(crate) async fn post_metrics(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    post_id: &str,
) -> Result<PostMetrics, ConnectorError> {
    let cred = MetaCred::of(cred, "read counters")?;
    let (instagram, reader) = reader(&cred, public)?;
    let metrics = if instagram {
        INSTAGRAM_MEDIA_METRICS
    } else {
        FACEBOOK_POST_METRICS
    };
    let path = [node(post_id)?, "insights"];
    let mut out = metrics_each(connector, &reader, &path, metrics, &[]).await?;
    if instagram
        && let Ok(answer) = reader
            .get(connector, &path, &[("metric", INSTAGRAM_REEL_METRICS)])
            .await
    {
        out.metrics.extend(
            crate::post_depth::counters(&answer)
                .into_iter()
                .filter(|(name, _)| matches!(name.as_str(), "avg_watch_ms" | "skip_rate_bp")),
        );
    }
    Ok(out)
}

/// The metrics of the list `metrics` at `path`, asked for together with `query`.
async fn metrics_each(
    connector: &MetaConnector,
    reader: &Reader<'_>,
    path: &[&str],
    metrics: &str,
    query: &[(&str, &str)],
) -> Result<PostMetrics, ConnectorError> {
    let ask = |metric| {
        let mut all = vec![("metric", metric)];
        all.extend_from_slice(query);
        async move { reader.get(connector, path, &all).await }
    };
    match ask(metrics).await {
        Ok(answer) => Ok(metrics_of(&answer)),
        // Meta refuses the whole read when one metric of the list was retired: each metric is
        // then read on its own, and those still served are kept. Nothing served, the first
        // refusal stands.
        Err(first @ ConnectorError::Permanent { .. }) if metrics.contains(',') => {
            let mut out = PostMetrics::default();
            for metric in metrics.split(',') {
                if let Ok(answer) = ask(metric).await {
                    out.metrics.extend(metrics_of(&answer).metrics);
                }
            }
            if out.metrics.is_empty() {
                Err(first)
            } else {
                Ok(out)
            }
        }
        Err(e) => Err(e),
    }
}

/// The counters of the story `post_id`; `None` on a kind without stories' counters.
pub(crate) async fn story_metrics(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    post_id: &str,
) -> Result<Option<StoryMetrics>, ConnectorError> {
    let cred = MetaCred::of(cred, "read counters")?;
    let (instagram, reader) = reader(&cred, public)?;
    if !instagram {
        return Ok(None);
    }
    let path = [node(post_id)?, "insights"];
    let mut out = match metrics_each(connector, &reader, &path, INSTAGRAM_STORY_METRICS, &[]).await
    {
        Err(e) if too_few_viewers(&e) => {
            return Ok(Some(StoryMetrics::TooFewViewers));
        }
        read => read?,
    };
    // How it was left is worth having, never worth losing the counters above for.
    if let Ok(answer) = reader
        .get(
            connector,
            &path,
            &[
                ("metric", "navigation"),
                ("breakdown", "story_navigation_action_type"),
            ],
        )
        .await
    {
        out.metrics.extend(moves_of(&answer));
    }
    Ok(Some(StoryMetrics::Counted(out)))
}

/// How people moved through a story, out of `navigation` broken down by action.
fn moves_of(answer: &Value) -> impl Iterator<Item = (String, i64)> {
    answer["data"][0]["total_value"]["breakdowns"][0]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let action = row["dimension_values"][0].as_str()?;
            let (_, name) = STORY_MOVES
                .iter()
                .find(|(theirs, _)| theirs.eq_ignore_ascii_case(action))?;
            Some(((*name).to_owned(), integer(&row["value"])?))
        })
}

/// The counters of the account itself.
pub(crate) async fn account_metrics(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
) -> Result<AccountMetrics, ConnectorError> {
    let meta = MetaCred::of(cred, "read counters")?;
    let (instagram, reader) = reader(&meta, public)?;
    let (account, fields) = if instagram {
        let account = match meta {
            MetaCred::InstagramAccount { account_id, .. } => account_id,
            _ => account_of(public).unwrap_or("me"),
        };
        (account, INSTAGRAM_ACCOUNT_FIELDS)
    } else {
        let page = match meta {
            MetaCred::Page { page_id, .. } => page_id,
            _ => "me",
        };
        (page, FACEBOOK_PAGE_FIELDS)
    };
    let answer = reader
        .get(connector, &[node(account)?], &[("fields", fields)])
        .await?;
    let mut out = AccountMetrics::default();
    for field in fields.split(',') {
        if let Some(value) = integer(&answer[field]) {
            out.metrics.insert(field.to_owned(), value);
        }
    }
    // The day's reach, visits and clicks need the insights permission; without them the
    // follower count above still stands.
    if instagram
        && let Ok(day) = metrics_each(
            connector,
            &reader,
            &[node(account)?, "insights"],
            INSTAGRAM_DAY_METRICS,
            &[("period", "day"), ("metric_type", "total_value")],
        )
        .await
    {
        out.metrics.extend(day.metrics);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_masks_the_token() {
        for reader in [
            Reader::Graph("EAAB-SECRET"),
            Reader::Instagram("IGAA-SECRET"),
        ] {
            let printed = format!("{reader:?}");
            assert!(!printed.contains("SECRET"), "{printed}");
            assert!(printed.contains("***"), "{printed}");
        }
    }
}

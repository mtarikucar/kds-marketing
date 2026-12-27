//! An Instagram account's own posts as Instagram published them, whoever posted them and when
//! (before the account was connected included), read on demand and never stored:
//!
//! - the list: `GET /{ig}/media?fields=…&limit&after` ([`MEDIA_FIELDS`], and with the insights
//!   permission [`MEDIA_INSIGHTS`] as a field expansion, so one call reads a page and its
//!   counters);
//! - one post's image: `GET /{media}?fields=media_type,media_url,thumbnail_url,owner{id},username,
//!   children{…}`, whose owner must be the connected account ([`ownership`]: a post that is not
//!   is `PostImage::NotTheAccounts`, before any image is read), then
//!   the image itself from Meta's media CDN (`*.cdninstagram.com`, `*.fbcdn.net`), without a
//!   token (its addresses are signed and expire, which is why it is read again each time).
//!
//! Instagram goes through the Graph API with a Page token, or `graph.instagram.com` with an
//! Instagram Login token, as every other Instagram read. A Facebook Page (or another kind) lists
//! nothing here (`None`).
//!
//! **Counters.** `like_count` and `comments_count` come with the post (the basic permission);
//! `reach`, `saved`, `shares` and `views` need the insights permission. A page read without it,
//! or whose insights Meta refuses (`Permission`, or `Permanent` naming the insights or a metric
//! it does not give for these posts, as it does for posts made before the account became a
//! professional one), is read again without them; any other refusal (a cursor Graph does not
//! take, say) is answered at once, and the page says which counters it lacks and why
//! ([`OwnPostsPage::unavailable`]): a missing counter is never a zero.

use std::collections::BTreeMap;

use jt_app::ports::connectors::{
    Media, OWN_POST_METRICS, OwnPost, OwnPostKind, OwnPostsPage, OwnPostsQuery, Unavailable,
};
use jt_app::ports::connectors::{OwnershipCheck, PostImage, SourceVideo};
use jt_connector::{ConnectorError, Credential};
use serde_json::Value;
use url::Url;

use crate::MetaConnector;
use crate::comments::graph_time;
use crate::credential::{MetaCred, account_of, kind_of};
use crate::graph::{integer, missing, node, text};
use crate::insights::metrics_of;

/// The fields every listed post is read with.
pub(crate) const MEDIA_FIELDS: &str = "id,caption,media_type,media_product_type,permalink,timestamp,like_count,comments_count,children{id}";

/// The insights metrics asked for with the list, as a field expansion.
pub(crate) const MEDIA_INSIGHTS: &str = "insights.metric(reach,saved,shares,views)";

/// The same without `views`, which Meta does not give for every post: the second try.
pub(crate) const MEDIA_INSIGHTS_NO_VIEWS: &str = "insights.metric(reach,saved,shares)";

/// The fields one post's image is found with.
pub(crate) const IMAGE_FIELDS: &str = "media_type,media_url,thumbnail_url,owner{id},username,children{media_type,media_url,thumbnail_url}";

/// The most posts one page asks for (Graph's own maximum for media is higher).
pub const MAX_OWN_POSTS_PAGE: u32 = 50;

/// The insights metrics, by Meta's name, and the port's name for each.
const INSIGHT_NAMES: &[(&str, &str)] = &[
    ("reach", "reach"),
    ("saved", "saves"),
    ("shares", "shares"),
    ("views", "views"),
    ("plays", "views"),
];

/// The port's counters that only the insights read gives.
const INSIGHT_METRICS: &[&str] = &["reach", "saves", "shares", "views"];

/// Where a read goes, with which token.
#[derive(Clone, Copy)]
pub(crate) enum Via<'a> {
    Graph(&'a str),
    Instagram(&'a str),
}

impl Via<'_> {
    pub(crate) async fn get(
        &self,
        connector: &MetaConnector,
        segments: &[&str],
        query: &[(&str, &str)],
    ) -> Result<Value, ConnectorError> {
        match self {
            Via::Graph(token) => {
                let app = connector.graph_app()?;
                connector.graph_get(&app, token, segments, query).await
            }
            Via::Instagram(token) => connector.instagram_get(token, segments, query).await,
        }
    }
}

/// How an Instagram capability is read; `None` for another kind.
pub(crate) fn via<'a>(
    cred: &'a Credential,
    public: &Value,
) -> Result<Option<Via<'a>>, ConnectorError> {
    if kind_of(public)? != "instagram" {
        return Ok(None);
    }
    match MetaCred::of(cred, "list an account's posts")? {
        MetaCred::Instagram { token } => Ok(Some(Via::Instagram(token))),
        MetaCred::Page { token, .. }
        | MetaCred::User { token }
        | MetaCred::InstagramAccount { token, .. } => Ok(Some(Via::Graph(token))),
        MetaCred::WhatsApp { .. } => Err(ConnectorError::permanent(
            "a WhatsApp credential cannot list an account's posts on Meta",
        )),
    }
}

/// Whether Graph's refusal `e` of a read with the insights expansion is about the insights: a
/// permission it lacks, or an insights field or metric it does not take. Any other refusal is
/// not tried again without them.
fn about_insights(e: &ConnectorError) -> bool {
    match e {
        ConnectorError::Permission { .. } => true,
        ConnectorError::Permanent { reason, .. } => {
            let reason = reason.to_ascii_lowercase();
            reason.contains("insight") || reason.contains("metric")
        }
        _ => false,
    }
}

/// A username, trimmed; `None` when there is none.
fn name(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|n| !n.is_empty())
}

/// The connected account as Graph names it: every id it has (the stored account id, and the
/// ids read live: an Instagram Login account's app-scoped `id` and professional `user_id`, a
/// Page-linked account's `id`) and its username.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) ids: Vec<String>,
    pub(crate) username: Option<String>,
    pub(crate) read: bool,
}

impl Identity {
    /// What the connection stored: its account id (`external_id`) and username.
    pub(crate) fn stored(public: &Value) -> Identity {
        Identity {
            ids: account_of(public).map(str::to_owned).into_iter().collect(),
            username: name(&public["username"]).map(str::to_owned),
            read: false,
        }
    }

    /// `self` with what a live read of the account (`me`) adds.
    fn with_live(mut self, me: &Value) -> Identity {
        for field in ["id", "user_id"] {
            if let Some(id) = text(&me[field])
                && !self.ids.contains(&id)
            {
                self.ids.push(id);
            }
        }
        if let Some(username) = name(&me["username"]) {
            self.username = Some(username.to_owned());
        }
        self.read = true;
        self
    }
}

/// Whether the post `answer` is the connected account's (`account`): its owner id is one of the
/// account's ids, or the username Graph gives for the post's owner is the account's
/// (case-insensitively). Both are what Graph says about the post's owner, never anything the
/// caller sent; a post of another account matches neither. `Err` says what was compared.
pub(crate) fn ownership(answer: &Value, account: &Identity) -> Result<(), OwnershipCheck> {
    let owner = text(&answer["owner"]["id"]);
    let username = name(&answer["username"]);
    let by_id = owner.as_ref().is_some_and(|o| account.ids.contains(o));
    let by_name = matches!((username, account.username.as_deref()),
        (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
    if by_id || by_name {
        return Ok(());
    }
    Err(OwnershipCheck {
        owner_id_present: owner.is_some(),
        username_present: username.is_some(),
        account_ids: account.ids.len() as u32,
        account_username_present: account.username.is_some(),
        identity_read: account.read,
    })
}

/// The connected account's live identity, read with the same token: `GET /me?fields=id,user_id,
/// username` with an Instagram Login token, `GET /{account}?fields=id,username` through a Page
/// or with a Unified Login token. A read Meta refuses leaves what the connection stored.
pub(crate) async fn identity(
    connector: &MetaConnector,
    via: Via<'_>,
    public: &Value,
) -> Result<Identity, ConnectorError> {
    let stored = Identity::stored(public);
    let read = match via {
        Via::Instagram(_) => {
            via.get(connector, &["me"], &[("fields", "id,user_id,username")])
                .await
        }
        Via::Graph(_) => match account_of(public) {
            Some(account) => {
                via.get(connector, &[node(account)?], &[("fields", "id,username")])
                    .await
            }
            None => return Ok(stored),
        },
    };
    match read {
        Ok(me) => Ok(stored.with_live(&me)),
        Err(ConnectorError::Permission { .. } | ConnectorError::Permanent { .. }) => Ok(stored),
        Err(e) => Err(e),
    }
}

/// Whether `cursor` is one Graph could have given: 1 to 512 characters of the URL-safe base64
/// alphabet (and `=`), so nothing else ever reaches the query.
fn valid_cursor(cursor: &str) -> bool {
    !cursor.is_empty()
        && cursor.len() <= 512
        && cursor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=' | b'.'))
}

/// What a listed post is: a carousel, a reel (a video Instagram shows as a reel), a video or an
/// image; `None` for a kind this port does not name.
fn kind(item: &Value) -> Option<OwnPostKind> {
    match item["media_type"].as_str()? {
        "IMAGE" => Some(OwnPostKind::Image),
        "CAROUSEL_ALBUM" => Some(OwnPostKind::Carousel),
        "VIDEO" if item["media_product_type"].as_str() == Some("REELS") => Some(OwnPostKind::Reel),
        "VIDEO" => Some(OwnPostKind::Video),
        _ => None,
    }
}

/// One listed post, or `None` without an id or a known kind.
pub(crate) fn post(item: &Value) -> Option<OwnPost> {
    let id = text(&item["id"]).filter(|id| node(id).is_ok())?;
    let kind = kind(item)?;
    let mut metrics = BTreeMap::new();
    for (field, name) in [("like_count", "likes"), ("comments_count", "comments")] {
        if let Some(value) = integer(&item[field]) {
            metrics.insert(name.to_owned(), value);
        }
    }
    if let Some(insights) = item.get("insights") {
        for (meta, value) in metrics_of(insights).metrics {
            if let Some((_, name)) = INSIGHT_NAMES.iter().find(|(m, _)| *m == meta) {
                metrics.entry((*name).to_owned()).or_insert(value);
            }
        }
    }
    Some(OwnPost {
        id,
        permalink: item["permalink"]
            .as_str()
            .and_then(|p| Url::parse(p).ok())
            .filter(|u| u.scheme() == "https"),
        kind,
        caption: item["caption"]
            .as_str()
            .filter(|c| !c.trim().is_empty())
            .map(str::to_owned),
        published_at: graph_time(&item["timestamp"]),
        items: (kind == OwnPostKind::Carousel)
            .then(|| item["children"]["data"].as_array().map(|c| c.len() as u32))
            .flatten(),
        metrics,
    })
}

/// One page of the account's own posts (see the module docs); `None` for a kind that is not
/// Instagram.
pub(crate) async fn own_posts(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    query: &OwnPostsQuery,
) -> Result<Option<OwnPostsPage>, ConnectorError> {
    let Some(via) = via(cred, public)? else {
        return Ok(None);
    };
    let account = node(account_of(public).unwrap_or("me"))?;
    let limit = query.limit.clamp(1, MAX_OWN_POSTS_PAGE).to_string();
    if let Some(cursor) = &query.cursor
        && !valid_cursor(cursor)
    {
        return Err(ConnectorError::permanent("not a valid page cursor"));
    }
    // The tries, best first: with every counter, without views, without insights.
    let tries: &[Option<&str>] = if query.insights {
        &[Some(MEDIA_INSIGHTS), Some(MEDIA_INSIGHTS_NO_VIEWS), None]
    } else {
        &[None]
    };
    // Whether Meta refused the insights for the permission (then no other insights read is
    // tried), rather than for a metric.
    let mut refused_by = None;
    let mut last_error = None;
    for expansion in tries {
        if expansion.is_some() && refused_by == Some(true) {
            continue;
        }
        let fields = match expansion {
            Some(insights) => format!("{MEDIA_FIELDS},{insights}"),
            None => MEDIA_FIELDS.to_owned(),
        };
        let mut params: Vec<(&str, &str)> = vec![("fields", &fields), ("limit", &limit)];
        if let Some(cursor) = &query.cursor {
            params.push(("after", cursor));
        }
        let answer = match via.get(connector, &[account, "media"], &params).await {
            Ok(answer) => answer,
            Err(e) if expansion.is_some() && about_insights(&e) => {
                let permission = matches!(e, ConnectorError::Permission { .. });
                refused_by = Some(refused_by == Some(true) || permission);
                last_error = Some(e);
                continue;
            }
            Err(e) => return Err(e),
        };
        let data = answer["data"]
            .as_array()
            .ok_or_else(|| missing("media list"))?;
        let posts: Vec<OwnPost> = data.iter().filter_map(post).collect();
        let next_cursor = answer["paging"]["next"]
            .as_str()
            .and_then(|_| text(&answer["paging"]["cursors"]["after"]))
            .filter(|c| valid_cursor(c));
        let insights_reason = match (query.insights, expansion, refused_by) {
            (false, _, _) => Some(Unavailable::PermissionNotGranted),
            (true, None, Some(true)) => Some(Unavailable::PermissionNotGranted),
            (true, None, _) => Some(Unavailable::NotGiven),
            (true, Some(_), _) => None,
        };
        let mut unavailable = BTreeMap::new();
        for name in OWN_POST_METRICS {
            let insight = INSIGHT_METRICS.contains(name);
            if insight && let Some(reason) = insights_reason {
                unavailable.insert((*name).to_owned(), reason);
            } else if !posts.is_empty() && posts.iter().all(|p| !p.metrics.contains_key(*name)) {
                unavailable.insert((*name).to_owned(), Unavailable::NotGiven);
            }
        }
        return Ok(Some(OwnPostsPage {
            posts,
            next_cursor,
            unavailable,
        }));
    }
    Err(last_error.unwrap_or_else(|| missing("media list")))
}

/// The address of the image of `item` (a post or a carousel's item): an image's own, a video's
/// cover. Where it may lead is the egress allowlist's to say (`https` to Meta's hosts only).
fn image_url(item: &Value) -> Option<Url> {
    let field = match item["media_type"].as_str()? {
        "IMAGE" => "media_url",
        "VIDEO" => "thumbnail_url",
        _ => return None,
    };
    item[field].as_str().and_then(|u| Url::parse(u).ok())
}

/// Whether `data` starts as a JPEG, PNG, WebP or GIF does, and its type.
pub(crate) fn sniff_image(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

/// The image of post `post_id` (of a carousel, item `index`), read now (see the module docs);
/// `None` for a kind that is not Instagram.
pub(crate) async fn own_post_image(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    post_id: &str,
    index: u32,
    max_bytes: usize,
) -> Result<Option<PostImage>, ConnectorError> {
    let Some(via) = via(cred, public)? else {
        return Ok(None);
    };
    let answer = via
        .get(connector, &[node(post_id)?], &[("fields", IMAGE_FIELDS)])
        .await?;
    // The post itself is checked, before its item is chosen: a carousel's items and a video's
    // cover are the post's own. What the connection stored decides at once when it matches;
    // otherwise the account's live identity is read and compared.
    if ownership(&answer, &Identity::stored(public)).is_err() {
        let live = identity(connector, via, public).await?;
        if let Err(check) = ownership(&answer, &live) {
            return Ok(Some(PostImage::NotTheAccounts(check)));
        }
    }
    let item = if answer["media_type"].as_str() == Some("CAROUSEL_ALBUM") {
        answer["children"]["data"]
            .as_array()
            .and_then(|children| children.get(index as usize))
            .ok_or_else(|| ConnectorError::permanent("the carousel has no item of that index"))?
    } else if index == 0 {
        &answer
    } else {
        return Err(ConnectorError::permanent(
            "only a carousel has items past the first",
        ));
    };
    let url = image_url(item).ok_or_else(|| ConnectorError::permanent("the post has no image"))?;
    let (_, data) = connector.download(url, None, max_bytes).await?;
    let mime = sniff_image(&data)
        .ok_or_else(|| ConnectorError::permanent("the post's image is not an image"))?;
    Ok(Some(PostImage::Image(Media {
        mime: mime.to_owned(),
        data,
    })))
}

/// The fields read for a post's video.
const VIDEO_FIELDS: &str = "media_type,media_url,caption,owner{id},username";

/// The video of post `post_id` and its caption, read now; `None` for a kind that is not
/// Instagram, a post that is not a video or one that is not the account's own.
pub(crate) async fn own_post_video(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    post_id: &str,
) -> Result<Option<SourceVideo>, ConnectorError> {
    let Some(via) = via(cred, public)? else {
        return Ok(None);
    };
    let answer = via
        .get(connector, &[node(post_id)?], &[("fields", VIDEO_FIELDS)])
        .await?;
    if ownership(&answer, &Identity::stored(public)).is_err() {
        let live = identity(connector, via, public).await?;
        if ownership(&answer, &live).is_err() {
            return Ok(None);
        }
    }
    if answer["media_type"].as_str() != Some("VIDEO") {
        return Ok(None);
    }
    let Some(url) = answer["media_url"]
        .as_str()
        .and_then(|u| Url::parse(u).ok())
        .filter(|u| u.scheme() == "https")
    else {
        return Ok(None);
    };
    Ok(Some(SourceVideo {
        url,
        caption: answer["caption"].as_str().unwrap_or_default().to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cursors_are_graph_shaped_or_refused() {
        assert!(valid_cursor("QVFIUmFh-_b3c="));
        for bad in ["", "a b", "a&b=c", "a/b", &"x".repeat(513)] {
            assert!(!valid_cursor(bad), "{bad:?}");
        }
    }

    #[test]
    fn kinds_follow_media_type_and_product() {
        let k = |t: &str, p: &str| kind(&json!({"media_type": t, "media_product_type": p}));
        assert_eq!(k("IMAGE", "FEED"), Some(OwnPostKind::Image));
        assert_eq!(k("CAROUSEL_ALBUM", "FEED"), Some(OwnPostKind::Carousel));
        assert_eq!(k("VIDEO", "REELS"), Some(OwnPostKind::Reel));
        assert_eq!(k("VIDEO", "FEED"), Some(OwnPostKind::Video));
        assert_eq!(k("STORY", "STORY"), None);
    }

    #[test]
    fn images_are_sniffed_by_their_bytes() {
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"<html>"), None);
    }
}

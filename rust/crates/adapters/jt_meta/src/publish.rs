//! Publishing: Facebook Page posts and Instagram media.
//!
//! - **Facebook** (`facebook_page`, with a Page token): text (and link) only →
//!   `POST /{page}/feed {message, link}`; one image → `POST /{page}/photos {url, caption}`; 2 to
//!   10 images → each `POST /{page}/photos {url, published: false}`, then
//!   `POST /{page}/feed {message, attached_media: [{media_fbid}]}`; one video →
//!   `POST /{page}/videos {file_url, description}` (Meta fetches the file; no resumable upload in
//!   M1b). A video goes alone. With media, a link is appended to the text.
//! - **Instagram** (`instagram`): a container per post (`POST /{ig}/media`: an image
//!   `{image_url, caption}`, a video as a reel `{media_type: REELS, video_url, caption}`, or 2 to
//!   10 items as a carousel of child containers), read until its `status_code` is `FINISHED`
//!   ([`crate::ContainerPoll`], by default 30 reads 3 s apart; `ERROR` or `EXPIRED` is
//!   `Permanent`, never finishing `Transient`), then `POST /{ig}/media_publish {creation_id}`.
//!   A story (the request's `format` is `story`) is one `STORIES` container of one image or one
//!   video, `{media_type: STORIES, image_url | video_url}` without a caption (the Content
//!   Publishing API documents none for stories: <https://developers.facebook.com/docs/instagram-platform/content-publishing>,
//!   <https://developers.facebook.com/docs/instagram-platform/instagram-graph-api/reference/ig-user/media>),
//!   read until `FINISHED` and published the same way, on either login path.
//!   With a Page token on the Graph API (the Instagram account is `public["external_id"]`, else
//!   the page's linked account); with an Instagram Login token on `graph.instagram.com`, without
//!   `appsecret_proof` (the account is `public["external_id"]`, else `me`). A link is appended to
//!   the caption (Instagram does not link captions).
//!
//! What a post names beside its text ([`jt_app::ports::connectors::PublishExtras`]) goes on the
//! container that is published: `user_tags` (on a carousel's first image), `collaborators` (not on
//! a story) and `location_id`, a Page with an address. A container Instagram refuses with them is
//! made once more without any: nothing is public yet, and the post is worth more.
//!
//! The call that makes a post public is one Meta takes once ([`MetaConnector::graph_post_once`]):
//! an answer that neither took nor refused it is `Unknown`. A lost answer to a step before it is
//! `Transient`: nothing was posted.
//!
//! The kind is `public["kind_key"]`, never guessed: without a Meta kind the post is refused
//! (`Permanent`, "kind_key missing") before anything is sent, so a Page token of an Instagram
//! capability can never post to the Page by default.
//!
//! Media are public URLs handed to Meta as they are (M3 supplies them); nothing is fetched here,
//! and the request's `media` (file bytes, for providers that take uploads only) is ignored.
//! A medium is a video when its type (`media_mimes`, the file store's) is a `video/` one: a Studio
//! file's signed URL names no file type. Only for a request that names no types is a URL a video
//! by its path's ending (`.mp4`, `.mov`, `.m4v`, `.webm` or `.avi`).

use std::fmt;

use jt_app::ports::connectors::{PostFormat, PublishReceipt, PublishRequest, ReelCover};
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use url::Url;

use crate::credential::{MetaCred, account_of, kind_of};
use crate::graph::{GraphApp, join, missing, node, strip_secrets, text};
use crate::{Masked, MetaConnector};

/// The most media one post carries.
const MAX_MEDIA: usize = 10;

/// The path endings of a video URL.
const VIDEO_ENDINGS: &[&str] = &[".mp4", ".mov", ".m4v", ".webm", ".avi"];

/// Whether `url` is a video by its path's ending: only for a request that names no types.
fn ends_as_video(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    VIDEO_ENDINGS.iter().any(|ending| path.ends_with(ending))
}

/// Whether the `index`-th medium of `request` is a video: by its type when the request names
/// the types of its media, else by its URL's ending.
pub(crate) fn is_video(request: &PublishRequest, index: usize) -> bool {
    match request.media_mimes.get(index) {
        Some(mime) if request.media_mimes.len() == request.media_urls.len() => {
            mime.trim().to_ascii_lowercase().starts_with("video/")
        }
        _ => request.media_urls.get(index).is_some_and(ends_as_video),
    }
}

/// `text`, and `link` on a line of its own after it when given.
pub(crate) fn with_link(text: &str, link: Option<&Url>) -> String {
    match link {
        Some(link) if text.trim().is_empty() => link.to_string(),
        Some(link) if names_link(text, link) => text.to_owned(),
        Some(link) => format!("{text}\n\n{link}"),
        None => text.to_owned(),
    }
}

/// Whether `text` already carries `link` as a word of its own.
fn names_link(text: &str, link: &Url) -> bool {
    text.split_whitespace().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '/');
        Url::parse(w).is_ok_and(|u| u == *link)
    })
}

/// Publishes `request` for the capability `public` describes (see the module docs).
pub(crate) async fn publish(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    request: &PublishRequest,
) -> Result<PublishReceipt, ConnectorError> {
    let kind = kind_of(public)?;
    if request.media_urls.len() > MAX_MEDIA {
        return Err(ConnectorError::permanent(format!(
            "a post carries at most {MAX_MEDIA} media"
        )));
    }
    let cred = MetaCred::for_kind(cred, kind, "publish")?;
    match (kind, cred) {
        ("instagram", MetaCred::Instagram { token }) => {
            let account = account_of(public).unwrap_or("me");
            instagram(connector, &Ig::Login { token }, node(account)?, request).await
        }
        ("instagram", MetaCred::Page { token, .. } | MetaCred::User { token }) => {
            let app = connector.graph_app()?;
            let account = match account_of(public) {
                Some(account) => account.to_owned(),
                None => linked_instagram(connector, &app, token).await?,
            };
            let ig = Ig::Graph { app: &app, token };
            instagram(connector, &ig, node(&account)?, request).await
        }
        ("instagram", MetaCred::InstagramAccount { account_id, token }) => {
            let app = connector.graph_app()?;
            let ig = Ig::Graph { app: &app, token };
            instagram(connector, &ig, node(account_id)?, request).await
        }
        ("facebook_page", MetaCred::Page { page_id, token }) => {
            facebook(connector, node(page_id)?, token, request).await
        }
        ("facebook_page", MetaCred::User { token }) => {
            facebook(connector, "me", token, request).await
        }
        _ => Err(ConnectorError::permanent(
            "this capability does not publish posts",
        )),
    }
}

/// Reads the post `id` back by its id alone (`GET /{id}?fields=id`), with the token a publish of
/// `public`'s kind uses: `Ok` when the answer names that id.
pub(crate) async fn read_back(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    id: &str,
) -> Result<(), ConnectorError> {
    let kind = kind_of(public)?;
    let cred = MetaCred::for_kind(cred, kind, "read back")?;
    let answer = match (kind, cred) {
        ("instagram", MetaCred::Instagram { token }) => {
            Ig::Login { token }
                .get(connector, &[node(id)?], &[("fields", "id")])
                .await?
        }
        (
            "instagram" | "facebook_page",
            MetaCred::Page { token, .. }
            | MetaCred::User { token }
            | MetaCred::InstagramAccount { token, .. },
        ) => {
            let app = connector.graph_app()?;
            connector
                .graph_get(&app, token, &[node(id)?], &[("fields", "id")])
                .await?
        }
        _ => {
            return Err(ConnectorError::permanent(
                "this capability does not publish posts",
            ));
        }
    };
    if text(&answer["id"]).as_deref() == Some(id) {
        Ok(())
    } else {
        Err(ConnectorError::permanent(
            "the read-back names another post",
        ))
    }
}

/// The Instagram account linked to the page behind `token`.
async fn linked_instagram(
    connector: &MetaConnector,
    app: &GraphApp,
    token: &str,
) -> Result<String, ConnectorError> {
    let me = connector
        .graph_get(
            app,
            token,
            &["me"],
            &[("fields", "instagram_business_account")],
        )
        .await?;
    text(&me["instagram_business_account"]["id"])
        .ok_or_else(|| ConnectorError::permanent("no Instagram account is linked to the page"))
}

// ---------------------------------------------------------------------------------------------
// Facebook
// ---------------------------------------------------------------------------------------------

/// A post on `page` (an id, or `me`). A Page's stories are not built: a story is refused.
async fn facebook(
    connector: &MetaConnector,
    page: &str,
    token: &str,
    request: &PublishRequest,
) -> Result<PublishReceipt, ConnectorError> {
    if request.format == Some(PostFormat::Story) {
        return Err(ConnectorError::permanent(
            "a Facebook Page story is not published",
        ));
    }
    let app = connector.graph_app()?;
    let media = &request.media_urls;
    let videos = (0..media.len()).filter(|i| is_video(request, *i)).count();
    let answer = match (media.len(), videos) {
        (0, _) => {
            let mut body = json!({ "message": request.text });
            if let Some(link) = &request.link {
                body["link"] = json!(link.as_str());
            }
            connector
                .graph_post_once(&app, token, &[page, "feed"], &[], body)
                .await?
        }
        (1, 1) => {
            let body = json!({
                "file_url": media[0].as_str(),
                "description": with_link(&request.text, request.link.as_ref()),
            });
            connector
                .graph_post_once(&app, token, &[page, "videos"], &[], body)
                .await?
        }
        (_, 0) if media.len() == 1 => {
            let mut body = json!({
                "url": media[0].as_str(),
                "caption": with_link(&request.text, request.link.as_ref()),
            });
            if let Some(alt) = request.alt_text(0) {
                body["alt_text_custom"] = json!(alt);
            }
            connector
                .graph_post_once(&app, token, &[page, "photos"], &[], body)
                .await?
        }
        (_, 0) => {
            let mut attached = Vec::with_capacity(media.len());
            for (index, url) in media.iter().enumerate() {
                let mut body = json!({ "url": url.as_str(), "published": false });
                if let Some(alt) = request.alt_text(index) {
                    body["alt_text_custom"] = json!(alt);
                }
                let photo = connector
                    .graph_post(&app, token, &[page, "photos"], &[], body)
                    .await
                    .map_err(nothing_posted)?;
                let id = text(&photo["id"]).ok_or_else(|| missing("photo id"))?;
                attached.push(json!({ "media_fbid": id }));
            }
            let body = json!({
                "message": with_link(&request.text, request.link.as_ref()),
                "attached_media": attached,
            });
            connector
                .graph_post_once(&app, token, &[page, "feed"], &[], body)
                .await?
        }
        _ => {
            return Err(ConnectorError::permanent(
                "a Facebook post carries one video, alone",
            ));
        }
    };
    let id = text(&answer["post_id"])
        .or_else(|| text(&answer["id"]))
        .ok_or_else(|| ConnectorError::unknown("accepted response lacks post id"))?;
    let url = node(&id)
        .ok()
        .map(|id| join(&connector.bases().facebook_dialog, &[id], &[]));
    Ok(PublishReceipt {
        external_id: id,
        url,
    })
}

// ---------------------------------------------------------------------------------------------
// Instagram
// ---------------------------------------------------------------------------------------------

/// Where Instagram calls go: the Graph API with a Page or a Unified Login token (and the proof), or the Instagram
/// Graph API with an Instagram Login token (no proof). `Debug` masks the token.
enum Ig<'a> {
    Graph { app: &'a GraphApp, token: &'a str },
    Login { token: &'a str },
}

impl fmt::Debug for Ig<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ig::Graph { app, .. } => f
                .debug_struct("Graph")
                .field("app", app)
                .field("token", &Masked)
                .finish(),
            Ig::Login { .. } => f.debug_struct("Login").field("token", &Masked).finish(),
        }
    }
}

impl Ig<'_> {
    /// The secrets its calls carry: the token, and on the Graph API the app secret.
    fn secrets(&self) -> Vec<String> {
        match self {
            Ig::Graph { app, token } => vec![(*token).to_owned(), app.secret.clone()],
            Ig::Login { token } => vec![(*token).to_owned()],
        }
    }

    async fn get(
        &self,
        connector: &MetaConnector,
        segments: &[&str],
        query: &[(&str, &str)],
    ) -> Result<Value, ConnectorError> {
        match self {
            Ig::Graph { app, token } => connector.graph_get(app, token, segments, query).await,
            Ig::Login { token } => connector.instagram_get(token, segments, query).await,
        }
    }

    async fn post(
        &self,
        connector: &MetaConnector,
        segments: &[&str],
        body: Value,
    ) -> Result<Value, ConnectorError> {
        match self {
            Ig::Graph { app, token } => connector.graph_post(app, token, segments, &[], body).await,
            Ig::Login { token } => connector.instagram_post(token, segments, body).await,
        }
    }

    /// [`Ig::post`] for the call that makes a post public, which Meta takes once.
    async fn post_once(
        &self,
        connector: &MetaConnector,
        segments: &[&str],
        body: Value,
    ) -> Result<Value, ConnectorError> {
        match self {
            Ig::Graph { app, token } => {
                connector
                    .graph_post_once(app, token, segments, &[], body)
                    .await
            }
            Ig::Login { token } => connector.instagram_post_once(token, segments, body).await,
        }
    }
}

/// A step before anything is public (a container, an unpublished photo) whose answer was lost: the
/// post is not out, so the failure is a passing one and the post may be sent again.
fn nothing_posted(e: ConnectorError) -> ConnectorError {
    match e {
        ConnectorError::Unknown { .. } => ConnectorError::transient(
            "a step before the post was not confirmed; nothing was posted",
        ),
        e => e,
    }
}

/// A post on the Instagram account `account`.
async fn instagram(
    connector: &MetaConnector,
    ig: &Ig<'_>,
    account: &str,
    request: &PublishRequest,
) -> Result<PublishReceipt, ConnectorError> {
    let media = &request.media_urls;
    if request.format == Some(PostFormat::Story) {
        // One medium and no caption: the text and the link of a story never go out.
        let [only] = media.as_slice() else {
            return Err(ConnectorError::permanent(
                "an Instagram story is one image or one video",
            ));
        };
        let mut body = if is_video(request, 0) {
            json!({ "media_type": "STORIES", "video_url": only.as_str() })
        } else {
            json!({ "media_type": "STORIES", "image_url": only.as_str() })
        };
        label_ai(&mut body, request);
        let named = tags(request, !is_video(request, 0));
        let container = create_naming(connector, ig, account, body, named).await?;
        return published(connector, ig, account, &container, is_video(request, 0)).await;
    }
    let caption = with_link(&request.text, request.link.as_ref());
    let container = match media.as_slice() {
        [] => {
            return Err(ConnectorError::permanent(
                "an Instagram post needs an image or a video",
            ));
        }
        [only] => {
            let mut body = if is_video(request, 0) {
                reel(only, &caption, request)
            } else {
                image(only, request.alt_text(0), json!({ "caption": caption }))
            };
            label_ai(&mut body, request);
            let mut named = tags(request, !is_video(request, 0));
            named.extend(named_on_post(request));
            create_naming(connector, ig, account, body, named).await?
        }
        items => {
            let mut children = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                let body = if is_video(request, index) {
                    json!({ "media_type": "VIDEO", "video_url": item.as_str(), "is_carousel_item": true })
                } else {
                    let alt = request.alt_text(index);
                    image(item, alt, json!({ "is_carousel_item": true }))
                };
                let named = if index == 0 && !is_video(request, 0) {
                    tags(request, true)
                } else {
                    Vec::new()
                };
                let child = create_naming(connector, ig, account, body, named).await?;
                wait_finished(connector, ig, &child, is_video(request, index)).await?;
                children.push(child);
            }
            let mut body = json!({
                "media_type": "CAROUSEL",
                "children": children.join(","),
                "caption": caption,
            });
            label_ai(&mut body, request);
            create_naming(connector, ig, account, body, named_on_post(request)).await?
        }
    };
    let video = (0..media.len()).any(|i| is_video(request, i));
    published(connector, ig, account, &container, video).await
}

/// The container of the reel `url`: its cover, and whether it is tried on non-followers first
/// (Instagram then shows it to the followers by itself when it does well).
fn reel(url: &Url, caption: &str, request: &PublishRequest) -> Value {
    let mut body = json!({ "media_type": "REELS", "video_url": url.as_str(), "caption": caption });
    match &request.cover {
        Some(ReelCover::Picture(cover)) => body["cover_url"] = json!(cover.as_str()),
        Some(ReelCover::At(ms)) => body["thumb_offset"] = json!(ms),
        None => {}
    }
    if request.trial {
        body["trial_params"] = json!({ "graduation_strategy": "SS_PERFORMANCE" });
    }
    body
}

/// The container of image `url` with `rest` and its alternative text, which Instagram takes for an
/// image alone (not for a reel, a story or a carousel as a whole).
fn image(url: &Url, alt: Option<&str>, mut rest: Value) -> Value {
    rest["image_url"] = json!(url.as_str());
    if let Some(alt) = alt {
        rest["alt_text"] = json!(alt);
    }
    rest
}

/// Instagram's own AI label, on the container that is published (it takes none on a carousel's
/// items), when a material of the post was made by AI.
fn label_ai(body: &mut Value, request: &PublishRequest) {
    if request.ai_generated {
        body["is_ai_generated"] = json!(true);
    }
}

/// The accounts tagged on a medium; an image takes where on it (`placed`): a row along its foot.
fn tags(request: &PublishRequest, placed: bool) -> Vec<(&'static str, Value)> {
    let names = &request.extras.tagged;
    if names.is_empty() {
        return Vec::new();
    }
    let step = 1.0 / (names.len() + 1) as f64;
    let users: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(i, name)| match placed {
            true => json!({ "username": name, "x": step * (i + 1) as f64, "y": 0.9 }),
            false => json!({ "username": name }),
        })
        .collect();
    vec![("user_tags", json!(users))]
}

/// What a feed post names as a whole: who shares it, and the place it is from.
fn named_on_post(request: &PublishRequest) -> Vec<(&'static str, Value)> {
    let extras = &request.extras;
    let mut named = Vec::new();
    if !extras.collaborators.is_empty() {
        named.push(("collaborators", json!(extras.collaborators)));
    }
    if let Some(place) = &extras.place {
        named.push(("location_id", json!(place)));
    }
    named
}

/// [`create`] with `named` on it, or without any of it when Instagram refuses them.
async fn create_naming(
    connector: &MetaConnector,
    ig: &Ig<'_>,
    account: &str,
    body: Value,
    named: Vec<(&'static str, Value)>,
) -> Result<String, ConnectorError> {
    if named.is_empty() {
        return create(connector, ig, account, body).await;
    }
    let mut full = body.clone();
    for (key, value) in named {
        full[key] = value;
    }
    match create(connector, ig, account, full).await {
        Err(ConnectorError::Permanent { .. }) => {
            tracing::warn!("Instagram refused what the post names; it goes out without");
            create(connector, ig, account, body).await
        }
        made => made,
    }
}

/// Writes `message` under the account's own post `id`.
pub(crate) async fn first_comment(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    id: &str,
    message: &str,
) -> Result<(), ConnectorError> {
    let kind = kind_of(public)?;
    let path = [node(id)?, "comments"];
    let body = json!({ "message": message });
    match (kind, MetaCred::for_kind(cred, kind, "comment")?) {
        ("instagram", MetaCred::Instagram { token }) => {
            connector.instagram_post_once(token, &path, body).await?
        }
        (
            "instagram" | "facebook_page",
            MetaCred::Page { token, .. }
            | MetaCred::User { token }
            | MetaCred::InstagramAccount { token, .. },
        ) => {
            let app = connector.graph_app()?;
            connector
                .graph_post_once(&app, token, &path, &[], body)
                .await?
        }
        _ => {
            return Err(ConnectorError::permanent(
                "this capability does not publish posts",
            ));
        }
    };
    Ok(())
}

/// Reads `container` (holding a video when `video`) until it is `FINISHED`, publishes it on
/// `account` and answers the media's id and, best effort, its permalink.
async fn published(
    connector: &MetaConnector,
    ig: &Ig<'_>,
    account: &str,
    container: &str,
    video: bool,
) -> Result<PublishReceipt, ConnectorError> {
    wait_finished(connector, ig, container, video).await?;
    let published = ig
        .post_once(
            connector,
            &[account, "media_publish"],
            json!({ "creation_id": container }),
        )
        .await?;
    let id = text(&published["id"])
        .ok_or_else(|| ConnectorError::unknown("accepted response lacks media id"))?;
    // The permalink, best effort: the post stands without it.
    let url = match ig
        .get(connector, &[node(&id)?], &[("fields", "permalink")])
        .await
    {
        Ok(media) => media["permalink"].as_str().and_then(|p| Url::parse(p).ok()),
        Err(e) => {
            tracing::warn!(
                error_kind = e.kind(),
                "the Instagram permalink could not be read"
            );
            None
        }
    };
    Ok(PublishReceipt {
        external_id: id,
        url,
    })
}

/// A media container on `account`, its id.
async fn create(
    connector: &MetaConnector,
    ig: &Ig<'_>,
    account: &str,
    body: Value,
) -> Result<String, ConnectorError> {
    let answer = ig
        .post(connector, &[account, "media"], body)
        .await
        .map_err(nothing_posted)?;
    text(&answer["id"]).ok_or_else(|| missing("container id"))
}

/// Reads container `id` until it is `FINISHED` (see the module docs): a video container longer
/// ([`crate::ContainerPoll`]'s further reads).
async fn wait_finished(
    connector: &MetaConnector,
    ig: &Ig<'_>,
    id: &str,
    video: bool,
) -> Result<(), ConnectorError> {
    let poll = connector.poll;
    let quick = poll.attempts.max(1);
    let attempts = quick + if video { poll.video_attempts } else { 0 };
    for attempt in 0..attempts {
        let pause = if attempt >= quick {
            poll.video_interval
        } else {
            poll.interval
        };
        if attempt > 0 && !pause.is_zero() {
            tokio::time::sleep(pause).await;
        }
        let status = ig
            .get(connector, &[node(id)?], &[("fields", "status_code,status")])
            .await?;
        match status["status_code"].as_str() {
            Some("FINISHED" | "PUBLISHED") => return Ok(()),
            Some(code @ ("ERROR" | "EXPIRED")) => {
                // The provider's words, without a secret of the call (see `graph`).
                let detail =
                    strip_secrets(status["status"].as_str().unwrap_or_default(), &ig.secrets());
                return Err(ConnectorError::permanent(format!(
                    "the media container ended {code}: {detail}"
                )));
            }
            _ => {}
        }
    }
    Err(ConnectorError::transient(format!(
        "the media container did not finish after {attempts} reads"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_the_text_already_carries_is_not_written_again() {
        let link = Url::parse("https://ornek.test/urun").unwrap();
        for text in ["Bak: https://ornek.test/urun", "(https://ornek.test/urun)."] {
            assert_eq!(with_link(text, Some(&link)), text);
        }
        assert_eq!(
            with_link("Bak: https://ornek.test/urunler", Some(&link)),
            "Bak: https://ornek.test/urunler\n\nhttps://ornek.test/urun"
        );
    }

    #[test]
    fn debug_masks_the_token() {
        let app = GraphApp {
            secret: "app-SECRET".into(),
            version: "v19.0".into(),
        };
        for ig in [
            Ig::Graph {
                app: &app,
                token: "EAAB-page-SECRET",
            },
            Ig::Login {
                token: "IGAA-login-SECRET",
            },
        ] {
            let printed = format!("{ig:?}");
            assert!(!printed.contains("SECRET"), "{printed}");
            assert!(printed.contains("***"), "{printed}");
        }
    }
}

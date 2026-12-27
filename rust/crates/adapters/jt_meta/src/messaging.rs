//! Direct messages: Messenger and Instagram through the Page (`POST /me/messages`, Page token,
//! `messaging_type: RESPONSE`), and WhatsApp Cloud (`POST /{phone_number_id}/messages`, a text
//! message). The sender's name: `GET /{psid}?fields=name` (Messenger), `GET /{igsid}?fields=
//! name,username` (Instagram, on `graph.instagram.com` for an Instagram Login token). The
//! one-time sharing of a WhatsApp Business app's contacts or history:
//! `POST /{phone_number_id}/smb_app_data` ([`request_app_sync`]). A media file a person sent to a
//! WhatsApp number: `GET /{media-id}`, then its address ([`fetch_media`]). A file an Instagram or
//! Messenger webhook named by its address: that address on Meta's media CDN, without a token,
//! else a fresh one read from the message (`GET /{message-id}?fields=attachments`,
//! [`fetch_webhook_media`]). A file sent to a person ([`send_file`]): named by an address of the
//! file store signed for that one send, which Meta fetches (WhatsApp's `link`, Instagram's and
//! Messenger's `attachment.payload.url`).
//!
//! An Instagram account reached without a Page answers under its own node, `POST
//! /{account}/messages`, with the same bodies on both hosts: `graph.instagram.com` with an
//! Instagram Login token, `graph.facebook.com` with a Unified Login one (Meta's migration page:
//! "request bodies are mostly unchanged",
//! <https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-unified-login/migration>).
//! Meta names no text limit for Unified Login: Instagram's own of 1000 bytes is held to.
//! Unverified until a live account answers: that limit, and a message's attachments read again
//! by its Unified Login id.

use jt_app::ports::connectors::{
    AppSync, Media, OutboundFile, OutboundFileKind, SendReceipt, StoryImage, WebhookMedia,
};
use jt_app::ports::message_media::MediaKind;
use jt_connector::{ConnectorError, Credential};
use jt_outbound::Method;
use serde_json::{Value, json};
use url::Url;

use crate::MetaConnector;
use crate::credential::{AccountApi, MetaCred, granted_scopes, kind_of};
use crate::graph::{Body, missing, node, text};

/// The longest WhatsApp text body, in characters.
const MAX_WHATSAPP_TEXT: usize = 4096;
/// The longest text Instagram Login's messages take, in UTF-8 bytes (Meta's messaging reference,
/// <https://developers.facebook.com/docs/instagram-platform/instagram-api-with-instagram-login/messaging-api/>;
/// the inbox's automatic replies hold every text to it, `jt_inbox::autoreply::
/// INSTAGRAM_MAX_TEXT_BYTES`, pinned equal by a test).
pub const MAX_INSTAGRAM_LOGIN_TEXT_BYTES: usize = 1000;

/// The permission an Instagram Login account's direct messages need.
pub const INSTAGRAM_MESSAGES_SCOPE: &str = "instagram_business_manage_messages";

/// The permission a Unified Login account's direct messages need (Facebook Login's name for it
/// too).
pub const UNIFIED_MESSAGES_SCOPE: &str = "instagram_manage_messages";

/// The longest Messenger text, in characters (a Facebook private reply's bound too:
/// `jt_inbox::public::FACEBOOK_PRIVATE_MAX`, pinned equal by a test).
pub const MAX_MESSENGER_TEXT: usize = 2000;

/// Sends `text` to `recipient` (see the module docs), by the capability's kind: `whatsapp_cloud`
/// through its number (a WhatsApp credential), `messenger`, `instagram_dm` and `facebook_page`
/// through Messenger (a Page token, or a pasted one); `instagram_dm` with an Instagram Login
/// token on `graph.instagram.com` (`POST /{account}/messages`, `{recipient: {id}, message:
/// {text}}`, at most 1000 bytes) or a Unified Login one (the same on `graph.facebook.com`), refused (`Permission`) before anything is sent when its grant
/// lacks the login's message permission. Without a Meta kind, `Permanent` ("kind_key
/// missing") before anything is sent.
/// The Messages API field a WhatsApp send names its customer in: `recipient` for a
/// business-scoped user id (a customer known without their number, supported since July 2026),
/// `to` for a phone number. A user id holds a dot after its country code; a number never does.
pub fn whatsapp_address(recipient: &str) -> &'static str {
    if jt_app::ports::connectors::is_whatsapp_user_id(recipient.trim()) {
        "recipient"
    } else {
        "to"
    }
}

/// Sends `message` to `recipient` as the Instagram account of `cred`, one reached without a Page
/// ([`AccountApi`]); `Permission` before anything is sent when its grant (`scopes`) lacks the
/// login's message permission. `None` for any other credential.
async fn send_as_account(
    connector: &MetaConnector,
    cred: MetaCred<'_>,
    public: &Value,
    scopes: &[&str],
    recipient: &str,
    message: Value,
) -> Result<Option<SendReceipt>, ConnectorError> {
    let Some((api, account)) = AccountApi::of(connector, cred, public)? else {
        return Ok(None);
    };
    if !scopes.contains(&api.messages_scope()) {
        return Err(ConnectorError::permission(
            "the Instagram account's grant does not allow direct messages: reconnect it",
        ));
    }
    if message["text"]
        .as_str()
        .is_some_and(|text| text.len() > MAX_INSTAGRAM_LOGIN_TEXT_BYTES)
    {
        return Err(ConnectorError::permanent(format!(
            "an Instagram message is at most {MAX_INSTAGRAM_LOGIN_TEXT_BYTES} bytes"
        )));
    }
    let url = api.url(connector, &[account, "messages"], &[]);
    let body = json!({ "recipient": { "id": recipient }, "message": message });
    let answer = connector
        .call(Method::POST, url, api.auth(), Body::Json(body))
        .await?;
    let id = text(&answer["message_id"]).ok_or_else(|| missing("message id"))?;
    Ok(Some(SendReceipt {
        provider_id: id,
        cost_minor: None,
    }))
}

pub(crate) async fn send_text(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    recipient: &str,
    text_body: &str,
) -> Result<SendReceipt, ConnectorError> {
    let kind = kind_of(public)?;
    if recipient.trim().is_empty() {
        return Err(ConnectorError::permanent("no recipient"));
    }
    if text_body.trim().is_empty() {
        return Err(ConnectorError::permanent("no text to send"));
    }
    let scopes = granted_scopes(cred, public);
    let cred = MetaCred::for_kind(cred, kind, "send messages")?;
    if kind == "instagram_dm"
        && let Some(sent) = send_as_account(
            connector,
            cred,
            public,
            &scopes,
            recipient,
            json!({ "text": text_body }),
        )
        .await?
    {
        return Ok(sent);
    }
    let app = connector.graph_app()?;
    match (kind, cred) {
        (
            "whatsapp_cloud",
            MetaCred::WhatsApp {
                phone_number_id,
                token,
                ..
            },
        ) => {
            if text_body.chars().count() > MAX_WHATSAPP_TEXT {
                return Err(ConnectorError::permanent(format!(
                    "a WhatsApp text is at most {MAX_WHATSAPP_TEXT} characters"
                )));
            }
            let mut body = json!({
                "messaging_product": "whatsapp",
                "recipient_type": "individual",
                "type": "text",
                "text": { "preview_url": false, "body": text_body },
            });
            body[whatsapp_address(recipient)] = json!(recipient);
            let answer = connector
                .graph_post(
                    &app,
                    token,
                    &[node(phone_number_id)?, "messages"],
                    &[],
                    body,
                )
                .await?;
            let id = answer["messages"]
                .as_array()
                .and_then(|m| m.first())
                .and_then(|m| text(&m["id"]))
                .ok_or_else(|| missing("message id"))?;
            Ok(SendReceipt {
                provider_id: id,
                cost_minor: None,
            })
        }
        (
            "messenger" | "instagram_dm" | "facebook_page",
            MetaCred::Page { token, .. } | MetaCred::User { token },
        ) => {
            if text_body.chars().count() > MAX_MESSENGER_TEXT {
                return Err(ConnectorError::permanent(format!(
                    "a Messenger text is at most {MAX_MESSENGER_TEXT} characters"
                )));
            }
            let answer = connector
                .graph_post(
                    &app,
                    token,
                    &["me", "messages"],
                    &[],
                    json!({
                        "recipient": { "id": recipient },
                        "messaging_type": "RESPONSE",
                        "message": { "text": text_body },
                    }),
                )
                .await?;
            let id = text(&answer["message_id"]).ok_or_else(|| missing("message id"))?;
            Ok(SendReceipt {
                provider_id: id,
                cost_minor: None,
            })
        }
        _ => Err(ConnectorError::permanent(
            "this capability does not send direct messages",
        )),
    }
}

/// The name Meta shows for `sender`, who wrote to the capability (see the module docs): its
/// `name`, else (Instagram) its `username`. `None` for a WhatsApp number (its name comes with
/// the webhook) or another kind, without a call.
pub(crate) async fn sender_name(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    sender: &str,
) -> Result<Option<String>, ConnectorError> {
    let kind = kind_of(public)?;
    let instagram = match kind {
        "messenger" | "facebook_page" => false,
        "instagram_dm" | "instagram" => true,
        _ => return Ok(None),
    };
    let fields = if instagram { "name,username" } else { "name" };
    let answer = match MetaCred::for_kind(cred, kind, "read a sender's name")? {
        MetaCred::Page { token, .. }
        | MetaCred::User { token }
        | MetaCred::InstagramAccount { token, .. } => {
            let app = connector.graph_app()?;
            connector
                .graph_get(&app, token, &[node(sender)?], &[("fields", fields)])
                .await?
        }
        MetaCred::Instagram { token } if instagram => {
            connector
                .instagram_get(token, &[node(sender)?], &[("fields", fields)])
                .await?
        }
        _ => return Ok(None),
    };
    Ok(text(&answer["name"])
        .or_else(|| instagram.then(|| text(&answer["username"])).flatten())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty()))
}

/// The longest caption of a WhatsApp image, in characters.
pub(crate) const MAX_WHATSAPP_CAPTION: usize = 1024;

/// Sends an image to a person on a `whatsapp_cloud` number: `POST /{phone_number_id}/messages`
/// with `type: image` and `image: {link, caption}`, Meta fetching the image from `image.url`
/// (<https://developers.facebook.com/docs/whatsapp/cloud-api/messages/image-messages>). Only
/// JPEG and PNG are WhatsApp images; another type, another kind of capability, or a caption over
/// [`MAX_WHATSAPP_CAPTION`] characters is refused before any call (`Permanent`).
pub(crate) async fn send_image(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    recipient: &str,
    image: &jt_app::ports::connectors::OutboundImage,
    caption: &str,
) -> Result<SendReceipt, ConnectorError> {
    if kind_of(public)? != "whatsapp_cloud" {
        return Err(ConnectorError::permanent(
            "images are sent on WhatsApp numbers only",
        ));
    }
    if recipient.trim().is_empty() {
        return Err(ConnectorError::permanent("no recipient"));
    }
    if !matches!(image.mime.as_str(), "image/jpeg" | "image/png") {
        return Err(ConnectorError::permanent(
            "a WhatsApp image is a JPEG or a PNG",
        ));
    }
    if caption.chars().count() > MAX_WHATSAPP_CAPTION {
        return Err(ConnectorError::permanent(format!(
            "a WhatsApp image caption is at most {MAX_WHATSAPP_CAPTION} characters"
        )));
    }
    let MetaCred::WhatsApp {
        phone_number_id,
        token,
        ..
    } = MetaCred::of(cred, "send messages")?
    else {
        return Err(ConnectorError::permanent(
            "images are sent on WhatsApp numbers only",
        ));
    };
    let app = connector.graph_app()?;
    let mut body = json!({ "link": image.url });
    if !caption.trim().is_empty() {
        body["caption"] = json!(caption);
    }
    let mut message = json!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "type": "image",
        "image": body,
    });
    message[whatsapp_address(recipient)] = json!(recipient);
    let answer = connector
        .graph_post(
            &app,
            token,
            &[node(phone_number_id)?, "messages"],
            &[],
            message,
        )
        .await?;
    let id = answer["messages"]
        .as_array()
        .and_then(|m| m.first())
        .and_then(|m| text(&m["id"]))
        .ok_or_else(|| missing("message id"))?;
    Ok(SendReceipt {
        provider_id: id,
        cost_minor: None,
    })
}

/// The types each kind of file goes out as on WhatsApp (its media reference): an image JPEG or
/// PNG; a video MP4 or 3GP; an audio AAC, AMR, MP3, M4A or Ogg (Opus); a document PDF, Office or
/// plain text; a sticker WebP.
fn whatsapp_takes(kind: OutboundFileKind, mime: &str) -> bool {
    match kind {
        OutboundFileKind::Image => matches!(mime, "image/jpeg" | "image/png" | "image/webp"),
        OutboundFileKind::Video => matches!(mime, "video/mp4" | "video/3gpp"),
        OutboundFileKind::Audio => matches!(
            mime,
            "audio/aac" | "audio/amr" | "audio/mpeg" | "audio/mp4" | "audio/ogg"
        ),
        OutboundFileKind::Document => {
            mime == "application/pdf"
                || mime == "text/plain"
                || mime.starts_with("application/vnd.openxmlformats-officedocument.")
                || matches!(
                    mime,
                    "application/msword"
                        | "application/vnd.ms-excel"
                        | "application/vnd.ms-powerpoint"
                )
        }
        OutboundFileKind::Sticker => mime == "image/webp",
    }
}

/// The attachment type a file goes out as on Instagram and Messenger (`image`, `video`, `audio`,
/// `file`); `None` for a sticker, which neither takes.
fn attachment_type(kind: OutboundFileKind) -> Option<&'static str> {
    match kind {
        OutboundFileKind::Image => Some("image"),
        OutboundFileKind::Video => Some("video"),
        OutboundFileKind::Audio => Some("audio"),
        OutboundFileKind::Document => Some("file"),
        OutboundFileKind::Sticker => None,
    }
}

/// Sends a file to `recipient`, Meta fetching it from `file.url` (an address of the file store
/// signed for this send):
///
/// - `whatsapp_cloud`: `POST /{phone_number_id}/messages` with `type` the file's kind and
///   `{link}` (and `caption` for an image, a video or a document; `filename` for a document;
///   `voice: true` for a voice message), as Meta's media messages reference gives them
///   (<https://developers.facebook.com/docs/whatsapp/cloud-api/messages/>); a caption over
///   [`MAX_WHATSAPP_CAPTION`] characters, a caption on an audio or a sticker, or a type WhatsApp
///   does not take for the kind is refused before any call.
/// - `instagram_dm` with an Instagram Login token: `POST graph.instagram.com/{account}/messages`
///   with `{recipient: {id}, message: {attachment: {type, payload: {url}}}}`
///   (<https://developers.facebook.com/docs/instagram-platform/instagram-api-with-instagram-login/messaging-api/>),
///   refused (`Permission`) before anything is sent when its grant lacks
///   `instagram_business_manage_messages`; with a Unified Login token the same on
///   `graph.facebook.com`, refused without `instagram_manage_messages`.
/// - `messenger`, `instagram_dm` through a Page: `POST /me/messages` with `messaging_type:
///   RESPONSE` and the same attachment, `is_reusable: false`
///   (<https://developers.facebook.com/docs/messenger-platform/send-messages>).
///
/// Instagram and Messenger carry no text with an attachment: a caption there is refused before
/// any call (the inbox sends the text as a message of its own). A sticker goes on WhatsApp only.
pub(crate) async fn send_file(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    recipient: &str,
    file: &OutboundFile,
    caption: &str,
) -> Result<SendReceipt, ConnectorError> {
    let kind = kind_of(public)?;
    if recipient.trim().is_empty() {
        return Err(ConnectorError::permanent("no recipient"));
    }
    if file.url.trim().is_empty() {
        return Err(ConnectorError::permanent("no file to send"));
    }
    if kind == "whatsapp_cloud" {
        return send_whatsapp_file(connector, cred, recipient, file, caption).await;
    }
    if !matches!(kind, "messenger" | "instagram_dm") {
        return Err(ConnectorError::permanent(
            "this capability does not send direct messages",
        ));
    }
    let Some(kind_name) = attachment_type(file.kind) else {
        return Err(ConnectorError::permanent(
            "Instagram and Messenger send no stickers",
        ));
    };
    if !caption.trim().is_empty() {
        return Err(ConnectorError::permanent(
            "an Instagram or Messenger file carries no text",
        ));
    }
    let scopes = granted_scopes(cred, public);
    let cred = MetaCred::for_kind(cred, kind, "send messages")?;
    if kind == "instagram_dm"
        && let Some(sent) = send_as_account(
            connector,
            cred,
            public,
            &scopes,
            recipient,
            json!({ "attachment": { "type": kind_name, "payload": { "url": file.url } } }),
        )
        .await?
    {
        return Ok(sent);
    }
    let (MetaCred::Page { token, .. } | MetaCred::User { token }) = cred else {
        return Err(ConnectorError::permanent(
            "this capability does not send direct messages",
        ));
    };
    let app = connector.graph_app()?;
    let answer = connector
        .graph_post(
            &app,
            token,
            &["me", "messages"],
            &[],
            json!({
                "recipient": { "id": recipient },
                "messaging_type": "RESPONSE",
                "message": { "attachment": {
                    "type": kind_name,
                    "payload": { "url": file.url, "is_reusable": false },
                } },
            }),
        )
        .await?;
    let id = text(&answer["message_id"]).ok_or_else(|| missing("message id"))?;
    Ok(SendReceipt {
        provider_id: id,
        cost_minor: None,
    })
}

/// [`send_file`] on a `whatsapp_cloud` number.
async fn send_whatsapp_file(
    connector: &MetaConnector,
    cred: &Credential,
    recipient: &str,
    file: &OutboundFile,
    caption: &str,
) -> Result<SendReceipt, ConnectorError> {
    if !whatsapp_takes(file.kind, &file.mime) {
        return Err(ConnectorError::permanent(
            "WhatsApp does not take this type for this kind of file",
        ));
    }
    let captioned = matches!(
        file.kind,
        OutboundFileKind::Image | OutboundFileKind::Video | OutboundFileKind::Document
    );
    if !caption.trim().is_empty() && !captioned {
        return Err(ConnectorError::permanent(
            "a WhatsApp audio or sticker carries no caption",
        ));
    }
    if caption.chars().count() > MAX_WHATSAPP_CAPTION {
        return Err(ConnectorError::permanent(format!(
            "a WhatsApp caption is at most {MAX_WHATSAPP_CAPTION} characters"
        )));
    }
    let MetaCred::WhatsApp {
        phone_number_id,
        token,
        ..
    } = MetaCred::of(cred, "send messages")?
    else {
        return Err(ConnectorError::permanent(
            "this capability does not send direct messages",
        ));
    };
    let mut body = json!({ "link": file.url });
    if captioned && !caption.trim().is_empty() {
        body["caption"] = json!(caption);
    }
    if file.kind == OutboundFileKind::Document && !file.filename.trim().is_empty() {
        body["filename"] = json!(file.filename);
    }
    if file.kind == OutboundFileKind::Audio && file.voice {
        body["voice"] = json!(true);
    }
    let kind_name = file.kind.key();
    let mut message = json!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "type": kind_name,
    });
    message[kind_name] = body;
    message[whatsapp_address(recipient)] = json!(recipient);
    let app = connector.graph_app()?;
    let answer = connector
        .graph_post(
            &app,
            token,
            &[node(phone_number_id)?, "messages"],
            &[],
            message,
        )
        .await?;
    let id = answer["messages"]
        .as_array()
        .and_then(|m| m.first())
        .and_then(|m| text(&m["id"]))
        .ok_or_else(|| missing("message id"))?;
    Ok(SendReceipt {
        provider_id: id,
        cost_minor: None,
    })
}

/// Asks Meta, once, to share what the WhatsApp Business app behind a `whatsapp_cloud` number
/// holds: `POST /{phone_number_id}/smb_app_data` with `messaging_product: whatsapp` and
/// `sync_type` `smb_app_state_sync` (contacts) or `history`, as Meta's onboarding page gives it
/// (<https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-business-app-users>);
/// the receipt's id is the answer's `request_id`, empty when a success names none (the request
/// was taken all the same). Meta takes each request once, so it is sent as a one-time write
/// ([`MetaConnector::graph_post_once`]): an answer that neither took nor refused it is `Unknown`.
/// Another kind, or a credential that is not a WhatsApp one, asks nothing (`None`).
pub(crate) async fn request_app_sync(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    sync: AppSync,
) -> Result<Option<SendReceipt>, ConnectorError> {
    if kind_of(public)? != "whatsapp_cloud" {
        return Ok(None);
    }
    let MetaCred::WhatsApp {
        phone_number_id,
        token,
        ..
    } = MetaCred::of(cred, "share a WhatsApp Business app's data")?
    else {
        return Ok(None);
    };
    let sync_type = match sync {
        AppSync::Contacts => "smb_app_state_sync",
        AppSync::History => "history",
    };
    let app = connector.graph_app()?;
    let answer = connector
        .graph_post_once(
            &app,
            token,
            &[node(phone_number_id)?, "smb_app_data"],
            &[],
            json!({ "messaging_product": "whatsapp", "sync_type": sync_type }),
        )
        .await?;
    let id = text(&answer["request_id"]).unwrap_or_default();
    Ok(Some(SendReceipt {
        provider_id: id,
        cost_minor: None,
    }))
}

/// The hosts a media file's address may name, and their subdomains: where Meta serves WhatsApp
/// media (`lookaside.fbsbx.com`) and its content hosts. The number's token is sent to no other.
pub(crate) const MEDIA_HOSTS: [&str; 4] =
    ["fbsbx.com", "whatsapp.net", "fbcdn.net", "facebook.com"];

/// Whether `url` may be read with a number's token: HTTPS on one of [`MEDIA_HOSTS`] (or a
/// subdomain), or on the Graph API's own configured host (a test double's). An address that names
/// a user, a password or another port is refused.
fn media_host(connector: &MetaConnector, url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let graph = &connector.bases().graph;
    if graph.host_str() == Some(host)
        && graph.port_or_known_default() == url.port_or_known_default()
    {
        return url.scheme() == graph.scheme();
    }
    let host = host.to_ascii_lowercase();
    url.scheme() == "https"
        && url.port().is_none_or(|p| p == 443)
        && MEDIA_HOSTS
            .iter()
            .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}

/// The media file `media_id` names, one a person sent to a `whatsapp_cloud` number: `GET
/// /{media-id}` names its address (`url`, on `lookaside.fbsbx.com`), its `mime_type` and its
/// `file_size`; the address is then read with the number's token as the bearer
/// (<https://developers.facebook.com/docs/whatsapp/cloud-api/reference/media>). A file larger than
/// `max_bytes` (by its `file_size`, or as it is read) is `Permanent`. The type is Graph's, else
/// the download's. The address must be on a Meta media host ([`media_host`]): the token goes to no
/// other. `None` for another kind, without a call.
pub(crate) async fn fetch_media(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    media_id: &str,
    max_bytes: usize,
) -> Result<Option<Media>, ConnectorError> {
    if kind_of(public)? != "whatsapp_cloud" {
        return Ok(None);
    }
    let MetaCred::WhatsApp { token, .. } = MetaCred::of(cred, "read a media file")? else {
        return Ok(None);
    };
    let app = connector.graph_app()?;
    let answer = connector
        .graph_get(&app, token, &[node(media_id)?], &[])
        .await?;
    let size = answer["file_size"]
        .as_u64()
        .or_else(|| answer["file_size"].as_str().and_then(|s| s.parse().ok()));
    if size.is_some_and(|size| size > max_bytes as u64) {
        return Err(ConnectorError::permanent("the media file is too large"));
    }
    let url = text(&answer["url"]).ok_or_else(|| missing("media address"))?;
    let url = Url::parse(&url)
        .map_err(|_| ConnectorError::permanent("the media file's address is unreadable"))?;
    if !media_host(connector, &url) {
        return Err(ConnectorError::permanent(
            "the media file's address is not on a Meta media host",
        ));
    }
    let (kind, data) = connector.download(url, Some(token), max_bytes).await?;
    let mime = text(&answer["mime_type"]).or(kind).unwrap_or_default();
    Ok(Some(Media { mime, data }))
}

/// The hosts an address a webhook named may be on, an exact name or (with a leading dot) any
/// name under it: where Meta serves Instagram's and Messenger's attachments. Each is on the
/// egress client's fixed tier for the `meta` connector (`jt_outbound::FIXED_HOSTS`).
pub(crate) use jt_app::ports::connectors::WEBHOOK_MEDIA_HOSTS;

/// Whether `url`, an address a webhook (or Graph's answer about a message) named, may be read:
/// HTTPS on port 443 to one of [`WEBHOOK_MEDIA_HOSTS`], without a user or a password. A test
/// double's Graph host is taken too, only while the Graph base is not HTTPS (a production base
/// always is). Nothing is sent to an address that is not one.
fn webhook_media_host(connector: &MetaConnector, url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let graph = &connector.bases().graph;
    if graph.scheme() != "https"
        && graph.host_str() == Some(host)
        && graph.port_or_known_default() == url.port_or_known_default()
        && url.scheme() == graph.scheme()
    {
        return true;
    }
    let host = host.to_ascii_lowercase();
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && WEBHOOK_MEDIA_HOSTS
            .iter()
            .any(|allowed| match allowed.strip_prefix('.') {
                Some(domain) => host.ends_with(allowed) && host.len() > domain.len() + 1,
                None => host == *allowed,
            })
}

/// `id` when it can be a message's id in a Graph path: 1 to 512 letters, digits, `_`, `-`, `=`
/// or `.`, not starting with a dot (Instagram's ids are base64, with `=`).
fn message_node(id: &str) -> Result<&str, ConnectorError> {
    let ok = !id.is_empty()
        && id.len() <= 512
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'=' | b'.'));
    if ok {
        Ok(id)
    } else {
        Err(ConnectorError::permanent("not a valid message id"))
    }
}

/// The address Graph's answer gives for message attachment `a` when it is a file of `kind`, by
/// what the answer says it is: an image's `image_data.url`; a video's `video_data.url`; an
/// audio's or a document's `file_url`, an audio's only with an `audio/` type, a document's only
/// when the answer names neither an image nor a video. `None` when it is not that kind or names
/// no address: nothing is guessed.
fn fresh_address(a: &Value, kind: MediaKind) -> Option<String> {
    let mime = a["mime_type"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let image = !a["image_data"].is_null();
    let video = !a["video_data"].is_null();
    match kind {
        MediaKind::Image if image && !video => text(&a["image_data"]["url"]),
        MediaKind::Video if video && !image => text(&a["video_data"]["url"]),
        MediaKind::Audio if !image && !video && mime.starts_with("audio/") => text(&a["file_url"]),
        MediaKind::Document if !image && !video && !mime.starts_with("audio/") => {
            text(&a["file_url"])
        }
        _ => None,
    }
}

/// `Permanent`: no address serves the file any more.
fn not_served() -> ConnectorError {
    ConnectorError::permanent("the media file is no longer served")
}

/// The file `file` names, one a person sent to an `instagram_dm` or `messenger` capability or the
/// business sent from its phone (see the module docs):
///
/// 1. the webhook's address, when it is on one of [`WEBHOOK_MEDIA_HOSTS`]
///    ([`webhook_media_host`]), read without a token (Meta's media addresses are signed);
/// 2. once it no longer serves the file (any answer but a success, a server's error or a throttle;
///    a redirect is never followed) or when it is not such an address: the message read again with
///    the capability's own token, `GET /{message-id}?fields=attachments` (Graph with a Page or a
///    Unified Login token,
///    `graph.instagram.com` with an Instagram Login token), and its attachment at `file.index`'s
///    fresh address ([`fresh_address`]), taken only when the answer names exactly as many
///    attachments as the webhook did (`file.attachments`) and that one is of the row's kind;
///    held to the same hosts and read without a token. Graph keeps only a conversation's latest messages readable this way;
///    an answer without a usable address is `Permanent`.
///
/// At most `max_bytes` (by the answer's `size`, or as it is read), else `Permanent` "too large".
/// The type is the download's. `None` for another kind, or a credential that is not a Page's, a
/// user's, an Instagram Login or a Unified Login one, without a call.
pub(crate) async fn fetch_webhook_media(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    file: &WebhookMedia,
    max_bytes: usize,
) -> Result<Option<Media>, ConnectorError> {
    let kind = kind_of(public)?;
    if !matches!(kind, "instagram_dm" | "messenger") {
        return Ok(None);
    }
    let cred = match MetaCred::for_kind(cred, kind, "read a message's file")? {
        cred @ (MetaCred::Page { .. }
        | MetaCred::User { .. }
        | MetaCred::Instagram { .. }
        | MetaCred::InstagramAccount { .. }) => cred,
        MetaCred::WhatsApp { .. } => return Ok(None),
    };
    if let Some(url) = Url::parse(file.url.trim())
        .ok()
        .filter(|url| webhook_media_host(connector, url))
    {
        match connector.download(url, None, max_bytes).await {
            Ok((kind, data)) => {
                return Ok(Some(Media {
                    mime: kind.unwrap_or_default(),
                    data,
                }));
            }
            Err(ConnectorError::Permanent { reason, .. }) if !reason.contains("too large") => {}
            Err(e) => return Err(e),
        }
    }
    let id = message_node(file.message_id.trim())?;
    let query = [("fields", "attachments")];
    let answer = match cred {
        MetaCred::Instagram { token } => connector.instagram_get(token, &[id], &query).await?,
        MetaCred::Page { token, .. }
        | MetaCred::User { token }
        | MetaCred::InstagramAccount { token, .. } => {
            let app = connector.graph_app()?;
            connector.graph_get(&app, token, &[id], &query).await?
        }
        MetaCred::WhatsApp { .. } => return Ok(None),
    };
    // The answer's attachments must be the webhook's, one for one: an answer that names more or
    // fewer (it may leave out what is no file) is not taken, so no file is mistaken for another.
    let all = answer["attachments"]["data"]
        .as_array()
        .filter(|all| all.len() == usize::from(file.attachments))
        .ok_or_else(not_served)?;
    let attachment = all.get(usize::from(file.index)).ok_or_else(not_served)?;
    let size = attachment["size"]
        .as_u64()
        .or_else(|| attachment["size"].as_str().and_then(|s| s.parse().ok()));
    if size.is_some_and(|size| size > max_bytes as u64) {
        return Err(ConnectorError::permanent("the media file is too large"));
    }
    let url = fresh_address(attachment, file.kind)
        .and_then(|url| Url::parse(&url).ok())
        .filter(|url| webhook_media_host(connector, url))
        .ok_or_else(not_served)?;
    let (kind, data) = connector.download(url, None, max_bytes).await?;
    Ok(Some(Media {
        mime: kind.unwrap_or_default(),
        data,
    }))
}

/// The story `url` names (an Instagram story mention's or story reply's address, from the stored
/// event of a signature-verified webhook), for one person to look at, on an `instagram_dm` or
/// `messenger` capability: read without a token and without following a redirect, only when it is
/// on one of [`WEBHOOK_MEDIA_HOSTS`] ([`webhook_media_host`]), at most `max_bytes`. Meta lets no
/// one keep a story's media and asks for a placeholder once it no longer renders: no fresh address
/// is asked for, and an address that no longer serves it (or is not on such a host) is
/// `Permanent`. The type is the download's. `None` for another kind, without a call.
pub(crate) async fn fetch_story(
    connector: &MetaConnector,
    public: &Value,
    url: &str,
    max_bytes: usize,
) -> Result<Option<Media>, ConnectorError> {
    if !matches!(kind_of(public)?, "instagram_dm" | "messenger") {
        return Ok(None);
    }
    let url = Url::parse(url.trim())
        .ok()
        .filter(|url| webhook_media_host(connector, url))
        .ok_or_else(not_served)?;
    let (kind, data) = connector.download(url, None, max_bytes).await?;
    Ok(Some(Media {
        mime: kind.unwrap_or_default(),
        data,
    }))
}

/// The story `url` names on the capability (`public`), read as [`fetch_story`] reads it, for the
/// automatic replies' model: an image of at most `max_bytes`, else only what it is (a video by its
/// response's type, none of its bytes read; too large as soon as that is known).
pub(crate) async fn fetch_story_image(
    connector: &MetaConnector,
    public: &Value,
    url: &str,
    max_bytes: usize,
) -> Result<Option<StoryImage>, ConnectorError> {
    if !matches!(kind_of(public)?, "instagram_dm" | "messenger") {
        return Ok(None);
    }
    let url = Url::parse(url.trim())
        .ok()
        .filter(|url| webhook_media_host(connector, url))
        .ok_or_else(not_served)?;
    connector.download_image(url, max_bytes).await.map(Some)
}

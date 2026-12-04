//! A TikTok business account's direct messages (`tiktok_dm`), through TikTok's Business
//! Messaging API (`business-api.tiktok.com/open_api/v1.3`) and the platform's TikTok Business
//! Messaging app ([`TiktokDmApp`]): another app and another sign-in than the posting account's
//! (Login Kit) and the ad account's (advertiser authorization). Every call below was written from
//! TikTok's own pages (read 2026-12-04, saved beside the research notes): "Authentication",
//! "Get a list of conversations", "Get a list of messages", "Send a message to a conversation",
//! "Upload an image", "Check the capability of a TikTok account", "Messaging limits for Business
//! Messaging API", "Business Messaging API return codes"; the authorize URL, the scopes and the
//! media download call come from an open-source integration's code (Chatwoot), the official pages
//! that describe them not having been found. **Nothing here has been run against TikTok.**
//!
//! **Sign-in.** The business is sent to
//! `{authorize}/v2/auth/authorize/?client_key=<app id>&scope=<DM_SCOPES>&response_type=code&redirect_uri&state`
//! and comes back with a code, exchanged by `POST tt_user/oauth2/token/ {client_id, client_secret,
//! grant_type: "authorization_code", auth_code, redirect_uri}` for an access token (one day), a
//! refresh token (one year) and the account's `open_id`, the `business_id` of every call. The
//! credential is a [`Credential::OAuth`] whose scopes are TikTok's, each behind `DM_SCOPE`, and
//! one more, `DM_ACCOUNT` followed by the open id: what tells a messaging credential from the
//! posting and the ad ones, and the account it is. Renewed near its expiry (the hourly
//! `refresh_tokens` job, within [`crate::REFRESH_AHEAD`]) by `POST tt_user/oauth2/refresh_token/
//! {client_id, client_secret, grant_type: "refresh_token", refresh_token}`; a refused renewal
//! (40105 and the like) is `Auth`: the owner signs in again, as after a year. TikTok documents no
//! revocation of such a token: disconnecting forgets it, and the owner removes the app in TikTok.
//!
//! **Calls** (the token in an `Access-Token` header; the answer's `code` decides, `crate::business`):
//!
//! | Operation | Call |
//! |---|---|
//! | the account's name, best effort (`list_assets`) | `GET business/get/?business_id&fields=["username","display_name"]` |
//! | the probe (`probe`) | `GET business/message/conversation/list/?business_id&conversation_type=SINGLE&limit=1` |
//! | the conversations active lately (`recent_conversations`) | `GET business/message/conversation/list/?business_id&conversation_type=SINGLE|STRANGER&limit=100` (one page of each type; one type failing leaves the other's) |
//! | a conversation's messages (`read_conversation`) | `GET business/message/content/list/?business_id&conversation_id` (the 20 most recent; told apart by the account's open id, never by role: a message of neither side or naming another conversation is left out and counted) |
//! | whether images go (`images_allowed`, `conversation_takes_images`) | `GET business/message/capabilities/get/?business_id&conversation_id&conversation_type&capability_types=["IMAGE_SEND"]`, `SINGLE` then `STRANGER`: before an image is uploaded, and when the read-back asks (`jt_app::usecases::inbox::tiktok`) |
//! | a text (`send_text`) | `POST business/message/send/ {business_id, recipient_type: "CONVERSATION", recipient, message_type: "TEXT", text: {body}}` |
//! | an image (`send_upload`) | `POST business/message/media/upload/` (multipart `business_id`, `media_type=IMAGE`, `file`), then `send/` with `message_type: "IMAGE", image: {media_id}` |
//! | a received file (`fetch_media`) | `POST business/message/media/download/ {business_id, conversation_id, message_id, media_id, media_type}` → `download_url`, then `GET` it (no token) |
//!
//! **Errors.** As the ad calls' (`crate::business`), with the messaging API's own codes: `40001`
//! (no permission: the account or the app lacks Business Messaging) `Permission`; `40100` too
//! many requests `Throttle`; `40105` an invalid token `Auth`; `51065` a system error `Transient`;
//! `40002`, `40007`, `40908` (an unsupported file type) and `40064` (a message blocked by
//! TikTok's direct message rules: never sent again) `Permanent`. A send whose answer was lost is
//! `Unknown` and never sent again.
//!
//! **What is checked before a send.** A text of more than [`MAX_TEXT_CHARS`] characters, a file
//! that is not a JPEG or a PNG image of at most 3 MB, and an image in a conversation TikTok says
//! takes none (`tiktok_media_unavailable`) are refused, `Permanent`, before anything is sent.

use std::time::Instant;

use jt_app::ports::connectors::{
    Asset, ChatConversation, ChatRead, ConversationMedia, InboundEventDraft, Media, OAuthApp,
    OutboundFileKind, OutboundUpload, SendReceipt, TiktokDmApp,
};
use jt_app::ports::message_media::MediaKind;
use jt_app::usecases::inbox::tiktok::{DM_EVENT_PREFIX, MAX_TEXT_CHARS, SURFACE, id_ok, post_link};
use jt_connector::{Cause, ConnectorError, Credential, EventKind, ProbeResult};
use jt_outbound::{EgressError, EgressScope, Method, StatusCode, header};
use serde_json::{Map, Value, json};
use time::{Duration, OffsetDateTime};
use url::Url;

use crate::TiktokConnector;
use crate::business::{Family, Payload};
use crate::client::{Effect, join, text};

/// The capability kind this module serves.
pub(crate) const DM_KIND: &str = "tiktok_dm";

/// What marks a scope of a messaging credential: each scope TikTok granted, behind it.
pub(crate) const DM_SCOPE: &str = "tiktok_dm:";

/// What marks the scope holding the account's open id in a messaging credential.
pub(crate) const DM_ACCOUNT: &str = "tiktok_dm:open_id:";

/// The scopes the authorize URL asks for (an open-source integration's list, less the stats and
/// insights it does not need here): the account's profile and its direct messages.
pub const DM_SCOPES: &[&str] = &[
    "user.info.basic",
    "user.info.username",
    "user.info.profile",
    "message.list.read",
    "message.list.send",
    "message.list.manage",
];

/// The most bytes of an image TikTok takes ("Upload an image": 3 MB).
pub const MAX_UPLOAD_BYTES: usize = 3 * 1024 * 1024;

/// The most conversations one page of TikTok's list holds.
const MAX_LISTED: &str = "100";

/// The egress scope of every call.
const SCOPE: EgressScope = EgressScope::Connector("tiktok");

/// TikTok's two conversation types: before and after the business first answered.
const CONVERSATION_TYPES: [&str; 2] = ["SINGLE", "STRANGER"];

/// Whether `scopes` are those of a messaging credential.
pub(crate) fn is_dm(scopes: &[String]) -> bool {
    scopes.iter().any(|s| s.starts_with(DM_SCOPE))
}

/// The open id a messaging credential's scopes name.
fn open_id_of(scopes: &[String]) -> Option<&str> {
    scopes
        .iter()
        .find_map(|s| s.strip_prefix(DM_ACCOUNT))
        .filter(|id| !id.is_empty())
}

/// The access token and the open id of a messaging credential; `Permanent` for any other.
fn account(cred: &Credential) -> Result<(&str, &str), ConnectorError> {
    match cred {
        Credential::OAuth {
            access_token,
            scopes,
            ..
        } if !access_token.is_empty() && is_dm(scopes) => {
            let open_id = open_id_of(scopes).ok_or_else(|| {
                ConnectorError::permanent("the TikTok messaging credential names no account")
            })?;
            Ok((access_token, open_id))
        }
        _ => Err(ConnectorError::permanent(
            "not a TikTok Business Messaging credential",
        )),
    }
}

/// The business id of the capability `public` names, which must be the credential's own account
/// (`Permanent` "account mismatch" otherwise), and the access token.
fn business<'a>(
    cred: &'a Credential,
    public: &Value,
) -> Result<(&'a str, &'a str), ConnectorError> {
    match public["kind_key"].as_str() {
        Some(DM_KIND) => {}
        _ => {
            return Err(ConnectorError::permanent(
                "not a TikTok direct message account",
            ));
        }
    }
    let (token, open_id) = account(cred)?;
    if let Some(held) = public["external_id"].as_str()
        && held != open_id
    {
        return Err(ConnectorError::permission("account mismatch"));
    }
    Ok((token, open_id))
}

/// `pairs` as a query string, each value percent-encoded, a space as `%20` and a comma kept.
fn query(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
        .replace('+', "%20")
        .replace("%2C", ",")
}

/// The authorize URL for the business's browser (see the module docs). Holds no secret.
pub(crate) fn authorize_url(
    connector: &TiktokConnector,
    app: &TiktokDmApp,
    redirect: &Url,
    state: &str,
) -> Url {
    let scope = DM_SCOPES.join(",");
    let mut url = join(
        &connector.bases().authorize,
        &["v2", "auth", "authorize", ""],
        &[],
    );
    url.set_query(Some(&query(&[
        ("client_key", &app.app_id),
        ("scope", &scope),
        ("response_type", "code"),
        ("redirect_uri", redirect.as_str()),
        ("state", state),
    ])));
    url
}

/// The credential a token answer `data` makes as of `now` (see the module docs); `held_refresh`
/// and `held_open_id` stand in for what a refresh answer leaves out.
fn credential_of(
    data: &Value,
    held_refresh: Option<&str>,
    held_open_id: Option<&str>,
    now: OffsetDateTime,
) -> Result<Credential, ConnectorError> {
    let access_token = text(&data["access_token"])
        .ok_or_else(|| ConnectorError::unknown("accepted response lacks an access token"))?;
    let open_id = text(&data["open_id"])
        .or_else(|| held_open_id.map(str::to_owned))
        .ok_or_else(|| ConnectorError::unknown("accepted response lacks the account's open id"))?;
    let refresh_token = text(&data["refresh_token"]).or_else(|| held_refresh.map(str::to_owned));
    let expires_at = data["expires_in"]
        .as_i64()
        .filter(|s| *s > 0)
        .and_then(|s| now.checked_add(Duration::seconds(s)));
    let mut scopes: Vec<String> = data["scope"]
        .as_str()
        .unwrap_or_default()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(|s| format!("{DM_SCOPE}{s}"))
        .collect();
    scopes.push(format!("{DM_ACCOUNT}{open_id}"));
    Ok(Credential::OAuth {
        access_token,
        refresh_token,
        expires_at,
        scopes,
    })
}

/// The credential the authorization code `code` is exchanged for (see the module docs).
pub(crate) async fn exchange(
    connector: &TiktokConnector,
    app: &TiktokDmApp,
    redirect: &Url,
    code: &str,
) -> Result<Credential, ConnectorError> {
    let code = code.trim();
    if code.is_empty() {
        return Err(ConnectorError::permanent(
            "no authorization code to exchange",
        ));
    }
    let data = connector
        .business_in(
            Family::Messaging,
            Method::POST,
            connector.business_url(&["tt_user", "oauth2", "token"], &[]),
            None,
            &Payload::Json(json!({
                "client_id": app.app_id,
                "client_secret": app.secret,
                "grant_type": "authorization_code",
                "auth_code": code,
                "redirect_uri": redirect.as_str(),
            })),
            Effect::Commit,
            &[&app.secret, code],
        )
        .await?;
    credential_of(&data, None, None, OffsetDateTime::now_utc())
}

/// A renewed messaging credential when `cred` expires within [`crate::REFRESH_AHEAD`] (or has
/// expired, or names no expiry), else `None`. One without a refresh token is `Auth`.
pub(crate) async fn refresh(
    connector: &TiktokConnector,
    cred: &Credential,
) -> Result<Option<Credential>, ConnectorError> {
    let Credential::OAuth {
        refresh_token,
        expires_at,
        scopes,
        ..
    } = cred
    else {
        return Err(ConnectorError::permanent(
            "not a TikTok Business Messaging credential",
        ));
    };
    let now = OffsetDateTime::now_utc();
    if expires_at.is_some_and(|at| at > now.saturating_add(crate::REFRESH_AHEAD)) {
        return Ok(None);
    }
    let Some(refresh_token) = refresh_token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return Err(ConnectorError::auth(
            "the TikTok messaging credential has no refresh token: reconnect the account",
        ));
    };
    let app = connector.tiktok_dm_app()?;
    let data = connector
        .business_in(
            Family::Messaging,
            Method::POST,
            connector.business_url(&["tt_user", "oauth2", "refresh_token"], &[]),
            None,
            &Payload::Json(json!({
                "client_id": app.app_id,
                "client_secret": app.secret,
                "grant_type": "refresh_token",
                "refresh_token": refresh_token,
            })),
            Effect::Commit,
            &[&app.secret, refresh_token],
        )
        .await?;
    credential_of(&data, Some(refresh_token), open_id_of(scopes), now).map(Some)
}

/// The one business account a messaging credential reaches, as the asset kind `tiktok_dm`: its
/// open id, its display name (else `@username`, else the open id) and, as public facts, its
/// display name and username when TikTok tells them (best effort: a failure only leaves them
/// out).
pub(crate) async fn list_assets(
    connector: &TiktokConnector,
    cred: &Credential,
) -> Result<Vec<Asset>, ConnectorError> {
    let (token, open_id) = account(cred)?;
    let fields = r#"["username","display_name"]"#;
    let profile = connector
        .business_in(
            Family::Messaging,
            Method::GET,
            connector.business_url(
                &["business", "get"],
                &[("business_id", open_id), ("fields", fields)],
            ),
            Some(token),
            &Payload::None,
            Effect::Read,
            &[],
        )
        .await
        .unwrap_or_else(|e| {
            tracing::debug!(
                kind = e.kind(),
                "the TikTok business profile is unavailable; the name is left out"
            );
            Value::Null
        });
    let username = text(&profile["username"]);
    let display = text(&profile["display_name"]);
    let mut public = Map::new();
    if let Some(username) = &username {
        public.insert("username".to_owned(), json!(username));
    }
    if let Some(display) = &display {
        public.insert("display_name".to_owned(), json!(display));
    }
    let name = display
        .clone()
        .or_else(|| username.as_ref().map(|u| format!("@{u}")))
        .unwrap_or_else(|| open_id.to_owned());
    Ok(vec![Asset {
        kind_key: DM_KIND.to_owned(),
        external_id: open_id.to_owned(),
        name,
        credential: cred.clone(),
        public: Value::Object(public),
    }])
}

/// One page of the account's conversations of `kind` (`SINGLE` or `STRANGER`), at most `limit`.
async fn conversations(
    connector: &TiktokConnector,
    token: &str,
    open_id: &str,
    kind: &str,
    limit: &str,
) -> Result<Vec<Value>, ConnectorError> {
    let data = connector
        .business_in(
            Family::Messaging,
            Method::GET,
            connector.business_url(
                &["business", "message", "conversation", "list"],
                &[
                    ("business_id", open_id),
                    ("conversation_type", kind),
                    ("limit", limit),
                ],
            ),
            Some(token),
            &Payload::None,
            Effect::Read,
            &[],
        )
        .await?;
    Ok(data["conversations"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

/// The probe: the account's own conversations, one of them, read with its token. A success proves
/// the token reaches the account's direct messages; `facts.account_id` is the credential's own
/// account. `40001` (the account, or the app, lacks Business Messaging) is `Permission`.
pub(crate) async fn probe(
    connector: &TiktokConnector,
    cred: &Credential,
    public: &Value,
) -> ProbeResult {
    let started = Instant::now();
    let outcome = async {
        let (token, open_id) = business(cred, public)?;
        conversations(connector, token, open_id, "SINGLE", "1").await?;
        Ok::<_, ConnectorError>(json!({ "account_id": open_id, "messaging": true }))
    }
    .await;
    let latency_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    match outcome {
        Ok(facts) => ProbeResult::success(latency_ms, facts),
        Err(e) => ProbeResult::failure(latency_ms, e),
    }
}

/// The account's conversations TikTok lists as active at or after `since`: one page of each type,
/// newest first, at most `limit`. A type whose list fails leaves the other's listed (logged with
/// the type and the error's kind); both failing is the first one's error.
pub(crate) async fn recent_conversations(
    connector: &TiktokConnector,
    cred: &Credential,
    public: &Value,
    since: OffsetDateTime,
    limit: usize,
) -> Result<Vec<ChatConversation>, ConnectorError> {
    let (token, open_id) = business(cred, public)?;
    let mut out = Vec::new();
    let mut failure = None;
    let mut answered = false;
    for kind in CONVERSATION_TYPES {
        let listed = match conversations(connector, token, open_id, kind, MAX_LISTED).await {
            Ok(listed) => listed,
            Err(e) => {
                tracing::warn!(
                    provider = "tiktok",
                    conversation_type = kind,
                    error_kind = e.kind(),
                    "one of TikTok's conversation lists could not be read; the other is"
                );
                failure.get_or_insert(e);
                continue;
            }
        };
        answered = true;
        for c in listed {
            let Some(id) = c["conversation_id"].as_str().filter(|id| id_ok(id)) else {
                continue;
            };
            let Some(updated_at) = c["update_time"].as_i64().and_then(millis) else {
                continue;
            };
            if updated_at >= since && !out.iter().any(|o: &ChatConversation| o.id == id) {
                out.push(ChatConversation {
                    id: id.to_owned(),
                    updated_at,
                });
            }
        }
    }
    if !answered && let Some(e) = failure {
        return Err(e);
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
    out.truncate(limit);
    Ok(out)
}

/// The time `ms` milliseconds after the epoch names.
fn millis(ms: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok()
}

/// Whether TikTok lets the business send images in conversation `conversation_id` of the
/// capability (`public`), asked with its credential ([`images_allowed`]).
pub(crate) async fn conversation_takes_images(
    connector: &TiktokConnector,
    cred: &Credential,
    public: &Value,
    conversation_id: &str,
) -> Result<bool, ConnectorError> {
    if !id_ok(conversation_id) {
        return Err(ConnectorError::permanent("not a TikTok conversation id"));
    }
    let (token, open_id) = business(cred, public)?;
    images_allowed(connector, token, open_id, conversation_id).await
}

/// Whether TikTok lets the business send images in conversation `conversation_id`: the
/// capability `IMAGE_SEND`, asked as a `SINGLE` conversation and, refused as one (`Permanent`, a
/// conversation of the other type), as a `STRANGER` one.
pub(crate) async fn images_allowed(
    connector: &TiktokConnector,
    token: &str,
    open_id: &str,
    conversation_id: &str,
) -> Result<bool, ConnectorError> {
    let mut last = None;
    for kind in CONVERSATION_TYPES {
        let answer = connector
            .business_in(
                Family::Messaging,
                Method::GET,
                connector.business_url(
                    &["business", "message", "capabilities", "get"],
                    &[
                        ("business_id", open_id),
                        ("conversation_id", conversation_id),
                        ("conversation_type", kind),
                        ("capability_types", r#"["IMAGE_SEND"]"#),
                    ],
                ),
                Some(token),
                &Payload::None,
                Effect::Read,
                &[],
            )
            .await;
        match answer {
            Ok(data) => {
                return Ok(data["capability_infos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|c| {
                        c["capability_type"] == "IMAGE_SEND" && c["capability_result"] == true
                    }));
            }
            Err(e @ ConnectorError::Permanent { .. }) => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| ConnectorError::permanent("no capability answer")))
}

/// A participant's or a user's TikTok id and role (`None` when TikTok names none), as it names
/// them.
fn user(value: &Value) -> Option<(String, Option<String>)> {
    let id = text(&value["id"]).filter(|id| id_ok(id))?;
    let role = value["role"].as_str().map(str::to_ascii_uppercase);
    Some((id, role))
}

/// What one message of TikTok's answer becomes ([`draft`]).
#[derive(Debug)]
enum Drafted {
    /// A customer's message to the account, or the account's own to a customer.
    Draft(InboundEventDraft),
    /// A message written neither by nor to the account, or one naming another conversation than
    /// the one asked for: left out, and counted.
    Foreign,
    /// A message without a readable id, writer or reader: left out.
    Unreadable,
}

/// The inbound event draft of one message `m` of conversation `conversation_id` of the account
/// `open_id` (see `jt_app::usecases::inbox::tiktok`), told apart by the account's own id, never by
/// the role TikTok gives (a customer may be a business account too): written by the account, its
/// `MessageEcho` to the reader; written to it, the writer's `Message`. `names` are the display
/// names of the conversation's other participants, by id.
fn draft(m: &Value, conversation_id: &str, open_id: &str, names: &[(String, String)]) -> Drafted {
    match &m["conversation_id"] {
        Value::Null => {}
        Value::String(c) if c == conversation_id => {}
        _ => return Drafted::Foreign,
    }
    let Some(message_id) = m["message_id"].as_str().filter(|id| id_ok(id)) else {
        return Drafted::Unreadable;
    };
    let (Some((from, from_role)), Some((to, to_role))) =
        (user(&m["from_user"]), user(&m["to_user"]))
    else {
        return Drafted::Unreadable;
    };
    let (kind, customer) = match (from == open_id, to == open_id) {
        (true, false) => (EventKind::MessageEcho, &to),
        (false, true) => (EventKind::Message, &from),
        _ => return Drafted::Foreign,
    };
    let kind_of_message = m["message_type"].as_str().unwrap_or("OTHER");
    let mut p = Map::new();
    p.insert("surface".to_owned(), json!(SURFACE));
    p.insert("message_id".to_owned(), json!(message_id));
    p.insert("tiktok_conversation".to_owned(), json!(conversation_id));
    p.insert("sender".to_owned(), json!({"id": from, "role": from_role}));
    p.insert("recipient".to_owned(), json!({"id": to, "role": to_role}));
    p.insert("type".to_owned(), json!(kind_of_message));
    match kind_of_message {
        "TEXT" => {
            if let Some(body) = m["text"]["body"].as_str() {
                p.insert("text".to_owned(), json!(body));
            }
        }
        "IMAGE" | "VIDEO" => {
            let key = if kind_of_message == "IMAGE" {
                "image"
            } else {
                "video"
            };
            if let Some(media) = m[key]["media_id"].as_str().filter(|id| id_ok(id)) {
                p.insert(key.to_owned(), json!({"media_id": media}));
            }
        }
        "SHARE_POST" => {
            if let Some(link) = m["share_post"]["embed_url"].as_str().and_then(post_link) {
                p.insert("link".to_owned(), json!(link));
            }
        }
        _ => {}
    }
    if let Some(origin) = m["message_tag"]["source"].as_str() {
        p.insert("origin".to_owned(), json!(origin));
    }
    if let Some(auto) = m["auto_message_type"].as_str() {
        p.insert("auto_message_type".to_owned(), json!(auto));
    }
    if let Some((_, name)) = names.iter().find(|(id, _)| id == customer) {
        p.insert("name".to_owned(), json!(name));
    }
    Drafted::Draft(InboundEventDraft {
        external_id: format!("{DM_EVENT_PREFIX}{message_id}"),
        kind,
        payload: Value::Object(p),
        occurred_at: m["timestamp"].as_i64().and_then(millis),
    })
}

/// The most recent messages of conversation `conversation_id` (TikTok's 20), as inbound event
/// drafts oldest first, and how many of TikTok's answer were left out as another's ([`draft`]).
/// Whether images go there is not asked here (`conversation_takes_images`).
pub(crate) async fn read_conversation(
    connector: &TiktokConnector,
    cred: &Credential,
    public: &Value,
    conversation_id: &str,
) -> Result<ChatRead, ConnectorError> {
    if !id_ok(conversation_id) {
        return Err(ConnectorError::permanent("not a TikTok conversation id"));
    }
    let (token, open_id) = business(cred, public)?;
    let data = connector
        .business_in(
            Family::Messaging,
            Method::GET,
            connector.business_url(
                &["business", "message", "content", "list"],
                &[
                    ("business_id", open_id),
                    ("conversation_id", conversation_id),
                ],
            ),
            Some(token),
            &Payload::None,
            Effect::Read,
            &[],
        )
        .await?;
    // The display names of the conversation's other participants, whatever role TikTok gives
    // them; the account's own is never kept.
    let names: Vec<(String, String)> = data["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let (id, _) = user(p)?;
            let name = text(&p["display_name"])?;
            (id != open_id).then_some((id, name))
        })
        .collect();
    let mut read = ChatRead::default();
    for m in data["messages"].as_array().into_iter().flatten() {
        match draft(m, conversation_id, open_id, &names) {
            Drafted::Draft(d) => read.drafts.push(d),
            Drafted::Foreign => read.foreign += 1,
            Drafted::Unreadable => {}
        }
    }
    read.drafts.sort_by_key(|d| d.occurred_at);
    Ok(read)
}

/// The receipt of a send's answer: `data.message.message_id`; a success without it is `Unknown`
/// (the message may have gone).
fn receipt(data: &Value) -> Result<SendReceipt, ConnectorError> {
    let id = text(&data["message"]["message_id"])
        .ok_or_else(|| ConnectorError::unknown("TikTok accepted the message but named no id"))?;
    Ok(SendReceipt {
        provider_id: id,
        cost_minor: None,
    })
}

/// Sends message `body` (`message_type` and its part) to conversation `recipient`, once.
async fn send(
    connector: &TiktokConnector,
    token: &str,
    open_id: &str,
    recipient: &str,
    body: Value,
) -> Result<SendReceipt, ConnectorError> {
    let mut payload = json!({
        "business_id": open_id,
        "recipient_type": "CONVERSATION",
        "recipient": recipient,
    });
    if let (Value::Object(p), Value::Object(b)) = (&mut payload, body) {
        p.extend(b);
    }
    let data = connector
        .business_in(
            Family::Messaging,
            Method::POST,
            connector.business_url(&["business", "message", "send"], &[]),
            Some(token),
            &Payload::Json(payload),
            Effect::Commit,
            &[],
        )
        .await?;
    receipt(&data)
}

/// Sends `text` to TikTok conversation `recipient` (see the module docs).
pub(crate) async fn send_text(
    connector: &TiktokConnector,
    cred: &Credential,
    public: &Value,
    recipient: &str,
    text_body: &str,
) -> Result<SendReceipt, ConnectorError> {
    let (token, open_id) = business(cred, public)?;
    if !id_ok(recipient) {
        return Err(ConnectorError::permanent("not a TikTok conversation id"));
    }
    if text_body.trim().is_empty() {
        return Err(ConnectorError::permanent("no text to send"));
    }
    if text_body.chars().count() > MAX_TEXT_CHARS {
        return Err(ConnectorError::permanent(
            "text_too_long_for_channel: TikTok takes at most 6000 characters",
        ));
    }
    send(
        connector,
        token,
        open_id,
        recipient,
        json!({"message_type": "TEXT", "text": {"body": text_body}}),
    )
    .await
}

/// Sends image `file` to TikTok conversation `recipient` (see the module docs): checked, then
/// TikTok asked whether the conversation takes images, then uploaded, then sent by its media id.
pub(crate) async fn send_upload(
    connector: &TiktokConnector,
    cred: &Credential,
    public: &Value,
    recipient: &str,
    file: &OutboundUpload,
) -> Result<SendReceipt, ConnectorError> {
    let (token, open_id) = business(cred, public)?;
    if !id_ok(recipient) {
        return Err(ConnectorError::permanent("not a TikTok conversation id"));
    }
    let mime = match (file.kind, file.mime.as_str()) {
        (OutboundFileKind::Image, mime @ ("image/jpeg" | "image/png")) => mime,
        _ => {
            return Err(ConnectorError::permanent(
                "file_type_not_supported_on_channel: TikTok takes a JPEG or PNG image only",
            ));
        }
    };
    if file.bytes.is_empty() || file.bytes.len() > MAX_UPLOAD_BYTES {
        return Err(ConnectorError::permanent(
            "file_too_large: TikTok takes an image of at most 3 MB",
        ));
    }
    if !images_allowed(connector, token, open_id, recipient).await? {
        return Err(ConnectorError::permanent(
            "tiktok_media_unavailable: TikTok takes no image in this conversation",
        ));
    }
    let name = if mime == "image/png" {
        "image.png"
    } else {
        "image.jpg"
    };
    let uploaded = connector
        .business_in(
            Family::Messaging,
            Method::POST,
            connector.business_url(&["business", "message", "media", "upload"], &[]),
            Some(token),
            &Payload::File {
                fields: vec![
                    ("business_id", open_id.to_owned()),
                    ("media_type", "IMAGE".to_owned()),
                ],
                part: "file",
                bytes: &file.bytes,
                file_name: name.to_owned(),
                mime: if mime == "image/png" {
                    "image/png"
                } else {
                    "image/jpeg"
                },
            },
            // An upload sends nothing to anyone: tried again when no answer arrived.
            Effect::Read,
            &[],
        )
        .await?;
    let media_id = text(&uploaded["media_id"])
        .filter(|id| id_ok(id))
        .ok_or_else(|| ConnectorError::permanent("TikTok's upload answer names no media id"))?;
    send(
        connector,
        token,
        open_id,
        recipient,
        json!({"message_type": "IMAGE", "image": {"media_id": media_id}}),
    )
    .await
}

/// The file `file` names (see the module docs): its download address asked for, then read without
/// a token, at most `max_bytes`; `None` for a capability that is not a TikTok direct message
/// account. The address is never logged or quoted in an error.
pub(crate) async fn fetch_media(
    connector: &TiktokConnector,
    cred: &Credential,
    public: &Value,
    file: &ConversationMedia,
    max_bytes: usize,
) -> Result<Option<Media>, ConnectorError> {
    if public["kind_key"].as_str() != Some(DM_KIND) {
        return Ok(None);
    }
    let (token, open_id) = business(cred, public)?;
    let media_type = match file.kind {
        MediaKind::Image => "IMAGE",
        MediaKind::Video => "VIDEO",
        MediaKind::Audio | MediaKind::Document => {
            return Err(ConnectorError::permanent("TikTok names no such file"));
        }
    };
    let data = connector
        .business_in(
            Family::Messaging,
            Method::POST,
            connector.business_url(&["business", "message", "media", "download"], &[]),
            Some(token),
            &Payload::Json(json!({
                "business_id": open_id,
                "conversation_id": file.conversation_id,
                "message_id": file.message_id,
                "media_id": file.media_id,
                "media_type": media_type,
            })),
            Effect::Read,
            &[],
        )
        .await?;
    let address = data["download_url"]
        .as_str()
        .ok_or_else(|| ConnectorError::permanent("TikTok's answer names no download address"))?;
    let url = Url::parse(address)
        .map_err(|_| ConnectorError::permanent("TikTok's download address is unreadable"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ConnectorError::permanent(
            "TikTok's download address carries a login",
        ));
    }
    let (mime, data) = download(connector, url, max_bytes).await?;
    Ok(Some(Media {
        mime: mime.unwrap_or_default(),
        data,
    }))
}

/// Reads `url` (TikTok's download address, on a host of the `tiktok` tier: any other is refused by
/// the egress client, `Permanent` with `Cause::MediaUnfetched`, which the media job records as
/// unavailable, never as expired), at most `max_bytes`, without a token; its type as served and
/// its bytes.
async fn download(
    connector: &TiktokConnector,
    url: Url,
    max_bytes: usize,
) -> Result<(Option<String>, Vec<u8>), ConnectorError> {
    let too_large = || ConnectorError::permanent("the media file is too large");
    let mut response = connector
        .egress
        .prepare(Method::GET, url)
        .timeout(connector.upload_timeout)
        .send(SCOPE)
        .await
        .map_err(|e| match e {
            // Not the file's age: this server may not reach the host (see `crate::TIKTOK_HOSTS`),
            // so the file stays unavailable until the operator allows it.
            EgressError::HostNotAllowed { .. } => ConnectorError::permanent_because(
                Cause::MediaUnfetched,
                "TikTok's download host is not allowed for the tiktok connector",
            ),
            EgressError::Build(_) => {
                ConnectorError::permanent("the download from TikTok could not be built")
            }
            _ => ConnectorError::transient("the download from TikTok got no answer"),
        })?;
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(ConnectorError::throttle(None));
    }
    if !status.is_success() {
        let reason = format!("HTTP {} for the media file", status.as_u16());
        return Err(if status.is_server_error() {
            ConnectorError::transient(reason)
        } else {
            ConnectorError::permanent(reason)
        });
    }
    if response
        .content_length()
        .is_some_and(|len| len > max_bytes as u64)
    {
        return Err(too_large());
    }
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or_default().trim().to_owned());
    let mut data = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if data.len() + chunk.len() > max_bytes {
                    return Err(too_large());
                }
                data.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(_) => {
                return Err(ConnectorError::transient(
                    "the media file broke off in transit",
                ));
            }
        }
    }
    Ok((kind, data))
}

impl TiktokConnector {
    /// The TikTok Business Messaging app, read now; `Permanent` when the platform has none.
    pub(crate) fn tiktok_dm_app(&self) -> Result<TiktokDmApp, ConnectorError> {
        self.apps.tiktok_dm_app().ok_or_else(|| {
            ConnectorError::permanent("the TikTok Business Messaging app is not configured")
        })
    }
}

/// The messaging app of an OAuth flow, when it is one.
pub(crate) fn dm_app_of(app: &OAuthApp) -> Option<&TiktokDmApp> {
    match app {
        OAuthApp::TiktokDm(dm) => Some(dm),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    const NOW: OffsetDateTime = datetime!(2026-12-04 12:00:00 UTC);

    /// The token answer of the official page "Authentication" (its example, the scope list cut).
    #[test]
    fn a_token_answer_becomes_a_messaging_credential_naming_its_account() {
        let data = json!({
            "access_token": "act.example",
            "expires_in": 86400,
            "open_id": "b1d2f34d-5b6c-78fb-91c2-cd345678912b",
            "refresh_token": "rft.example",
            "refresh_token_expires_in": 31536000,
            "scope": "message.list.manage,user.info.basic,message.list.send,message.list.read",
            "token_type": "Bearer"
        });
        let cred = credential_of(&data, None, None, NOW).unwrap();
        let Credential::OAuth {
            access_token,
            refresh_token,
            expires_at,
            scopes,
        } = &cred
        else {
            unreachable!()
        };
        assert_eq!(access_token, "act.example");
        assert_eq!(refresh_token.as_deref(), Some("rft.example"));
        assert_eq!(*expires_at, Some(datetime!(2026-12-05 12:00:00 UTC)));
        assert!(is_dm(scopes));
        assert!(!crate::ads::is_business(scopes));
        assert!(scopes.contains(&"tiktok_dm:message.list.send".to_owned()));
        assert_eq!(
            account(&cred).unwrap(),
            ("act.example", "b1d2f34d-5b6c-78fb-91c2-cd345678912b")
        );
        // A refresh answer that leaves out the open id keeps the held one.
        let renewed = credential_of(
            &json!({"access_token": "act.new", "expires_in": 86400, "scope": ""}),
            Some("rft.example"),
            Some("held-open-id"),
            NOW,
        )
        .unwrap();
        assert_eq!(account(&renewed).unwrap(), ("act.new", "held-open-id"));
        assert_eq!(
            credential_of(&json!({"access_token": "a"}), None, None, NOW)
                .unwrap_err()
                .kind(),
            "unknown"
        );
    }

    /// The draft `d` is, or a panic.
    fn drafted(d: Drafted) -> InboundEventDraft {
        match d {
            Drafted::Draft(d) => d,
            other => panic!("{other:?}"),
        }
    }

    /// The message of the official page "Get a list of messages" (its example's first message),
    /// with an image and a shared post beside it.
    #[test]
    fn a_listed_message_becomes_a_draft_of_its_writer() {
        let names = vec![("user-1".to_owned(), "Ayşe".to_owned())];
        let customer = json!({
            "text": {"body": "Merhaba"},
            "sender": "abc.abc.test",
            "recipient": "abc_x_def",
            "message_id": "msg-1==",
            "conversation_id": "conv-1",
            "timestamp": 1705089513995_i64,
            "message_type": "TEXT",
            "from_user": {"id": "user-1", "role": "PERSONAL_ACCOUNT"},
            "to_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"},
            "message_tag": {"source": "APP"}
        });
        let d = drafted(draft(&customer, "conv-1", "biz-1", &names));
        assert_eq!(d.external_id, "tiktok-dm:msg-1==");
        assert_eq!(d.kind, EventKind::Message);
        assert_eq!(d.payload["sender"]["id"], "user-1");
        assert_eq!(d.payload["recipient"]["id"], "biz-1");
        assert_eq!(d.payload["text"], "Merhaba");
        assert_eq!(d.payload["name"], "Ayşe");
        assert_eq!(d.payload["tiktok_conversation"], "conv-1");
        assert_eq!(d.payload["origin"], "APP");
        // Whether images go is not the adapter's to stamp (the read-back asks when it must).
        assert!(d.payload.get("image_send").is_none());
        // The usernames TikTok sends beside the ids are not kept.
        assert!(!d.payload.to_string().contains("abc.abc.test"));
        assert_eq!(d.occurred_at, Some(datetime!(2024-01-12 19:58:33.995 UTC)));
        let ours = json!({
            "message_id": "msg-2", "timestamp": 1705089514000_i64, "message_type": "IMAGE",
            "image": {"media_id": "v09044g40000"},
            "from_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"},
            "to_user": {"id": "user-1", "role": "PERSONAL_ACCOUNT"},
            "auto_message_type": "WELCOME_MESSAGE"
        });
        let d = drafted(draft(&ours, "conv-1", "biz-1", &names));
        assert_eq!(d.kind, EventKind::MessageEcho);
        assert_eq!(d.payload["image"]["media_id"], "v09044g40000");
        assert_eq!(d.payload["name"], "Ayşe");
        assert_eq!(d.payload["auto_message_type"], "WELCOME_MESSAGE");
        let share = json!({
            "message_id": "msg-3", "message_type": "SHARE_POST",
            "share_post": {"embed_url": "https://www.tiktok.com/player/v1/1234567891234567891?music_info=1"},
            "from_user": {"id": "user-1", "role": "PERSONAL_ACCOUNT"},
            "to_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"}
        });
        assert_eq!(
            drafted(draft(&share, "conv-1", "biz-1", &names)).payload["link"],
            "https://www.tiktok.com/player/v1/1234567891234567891"
        );
        for broken in [
            json!({"message_type": "TEXT", "from_user": {"id": "u", "role": "PERSONAL_ACCOUNT"},
                "to_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"}}),
            json!({"message_id": "m", "to_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"}}),
            json!({"message_id": "m a", "from_user": {"id": "u", "role": "PERSONAL_ACCOUNT"},
                "to_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"}}),
        ] {
            assert!(
                matches!(draft(&broken, "c", "biz-1", &names), Drafted::Unreadable),
                "{broken}"
            );
        }
    }

    /// A customer is whoever is not the account, whatever role TikTok gives them: another
    /// business writing to the account is a customer, and the account's answer to it its echo.
    #[test]
    fn a_business_account_writing_to_the_account_is_a_customer() {
        let names = vec![("shop-2".to_owned(), "Başka Dükkan".to_owned())];
        let theirs = json!({
            "message_id": "msg-b1", "conversation_id": "conv-1", "message_type": "TEXT",
            "text": {"body": "Toptan fiyat?"},
            "from_user": {"id": "shop-2", "role": "BUSINESS_ACCOUNT"},
            "to_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"}
        });
        let d = drafted(draft(&theirs, "conv-1", "biz-1", &names));
        assert_eq!(d.kind, EventKind::Message);
        assert_eq!(d.payload["sender"]["id"], "shop-2");
        assert_eq!(d.payload["name"], "Başka Dükkan");
        let ours = json!({
            "message_id": "msg-b2", "conversation_id": "conv-1", "message_type": "TEXT",
            "text": {"body": "Yazıyorum"},
            "from_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"},
            "to_user": {"id": "shop-2", "role": "BUSINESS_ACCOUNT"}
        });
        let d = drafted(draft(&ours, "conv-1", "biz-1", &names));
        assert_eq!(d.kind, EventKind::MessageEcho);
        assert_eq!(d.payload["recipient"]["id"], "shop-2");
        assert_eq!(d.payload["name"], "Başka Dükkan");
        // Roles TikTok leaves out change nothing: the ids decide.
        let bare = json!({
            "message_id": "msg-b3", "message_type": "TEXT", "text": {"body": "x"},
            "from_user": {"id": "user-9"}, "to_user": {"id": "biz-1"}
        });
        let d = drafted(draft(&bare, "conv-1", "biz-1", &[]));
        assert_eq!(d.kind, EventKind::Message);
        assert_eq!(d.payload["sender"]["role"], Value::Null);
    }

    /// A message the account neither wrote nor received, or one naming another conversation (the
    /// conversation id came from an untrusted hint), is left out as another's.
    #[test]
    fn a_message_of_neither_side_or_of_another_conversation_is_foreign() {
        let between_others = json!({
            "message_id": "msg-f1", "conversation_id": "conv-1", "message_type": "TEXT",
            "text": {"body": "x"},
            "from_user": {"id": "user-1", "role": "PERSONAL_ACCOUNT"},
            "to_user": {"id": "user-2", "role": "PERSONAL_ACCOUNT"}
        });
        assert!(matches!(
            draft(&between_others, "conv-1", "biz-1", &[]),
            Drafted::Foreign
        ));
        let to_itself = json!({
            "message_id": "msg-f2", "message_type": "TEXT", "text": {"body": "x"},
            "from_user": {"id": "biz-1"}, "to_user": {"id": "biz-1"}
        });
        assert!(matches!(
            draft(&to_itself, "conv-1", "biz-1", &[]),
            Drafted::Foreign
        ));
        let elsewhere = json!({
            "message_id": "msg-f3", "conversation_id": "conv-2", "message_type": "TEXT",
            "text": {"body": "x"},
            "from_user": {"id": "user-1", "role": "PERSONAL_ACCOUNT"},
            "to_user": {"id": "biz-1", "role": "BUSINESS_ACCOUNT"}
        });
        assert!(matches!(
            draft(&elsewhere, "conv-1", "biz-1", &[]),
            Drafted::Foreign
        ));
        let not_text = json!({
            "message_id": "msg-f4", "conversation_id": 7, "message_type": "TEXT",
            "from_user": {"id": "user-1"}, "to_user": {"id": "biz-1"}
        });
        assert!(matches!(
            draft(&not_text, "conv-1", "biz-1", &[]),
            Drafted::Foreign
        ));
    }

    #[test]
    fn only_a_messaging_credential_for_its_own_account_reaches_the_api() {
        let cred = credential_of(
            &json!({"access_token": "t", "open_id": "biz-1", "scope": "message.list.read"}),
            None,
            None,
            NOW,
        )
        .unwrap();
        let public = json!({"kind_key": "tiktok_dm", "external_id": "biz-1"});
        assert_eq!(business(&cred, &public).unwrap(), ("t", "biz-1"));
        let other = json!({"kind_key": "tiktok_dm", "external_id": "biz-2"});
        assert_eq!(business(&cred, &other).unwrap_err().kind(), "permission");
        let posting = json!({"kind_key": "tiktok", "external_id": "biz-1"});
        assert_eq!(business(&cred, &posting).unwrap_err().kind(), "permanent");
        let login_kit = Credential::OAuth {
            access_token: "t".into(),
            refresh_token: None,
            expires_at: None,
            scopes: vec!["user.info.basic".into()],
        };
        assert_eq!(
            business(&login_kit, &public).unwrap_err().kind(),
            "permanent"
        );
    }
}

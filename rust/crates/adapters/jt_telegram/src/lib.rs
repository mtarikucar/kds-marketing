//! The Telegram adapter: a workspace's own bot over Telegram's Bot API, behind the use cases'
//! [`Connector`] and [`MessagingSender`] ports, and the pure parser of the updates its webhook
//! delivers ([`update`]).
//!
//! **Connecting.** A person makes a bot with BotFather and pastes its token: the credential is a
//! [`Credential::Bearer`] holding it (`jt_app::usecases::connector`, credential shape
//! `telegram_bot`). Any other credential is refused without a call. The token is part of every
//! call's path (`/bot<token>/<method>`, how the Bot API takes it), so no address is ever logged or
//! quoted in an error.
//!
//! - **Probe**: `getMe`. Its facts are `account_id` (the bot's id, as a string: the capability's
//!   external id), `username` and `name`. A `401` is `Auth` (the token was revoked or mistyped:
//!   the capability asks to be reconnected).
//! - **Connection step** ([`Connector::on_connected`]): `setWebhook` to
//!   `<public base>/hooks/telegram/<workspace id>/<bot id>` with the secret token
//!   [`jt_connector::telegram_hook_secret`] (computed from the bot's token, so a new token gives
//!   a new secret and no secret is stored), `allowed_updates: ["message"]`, and pending updates
//!   kept. Its facts are `webhook: "set"`. Without a public base URL the step fails (recorded in
//!   the capability's health) and the bot receives nothing until it is connected again.
//! - **Retirement** ([`Connector::revoke`]): `deleteWebhook`, best effort.
//!
//! **Sending** ([`MessagingSender`]): `sendMessage` (at most [`MAX_TEXT_CHARS`] characters, no
//! formatting mode: the text goes as written), and a file by the address of the platform's file
//! store, which Telegram fetches: `sendPhoto` (JPEG, PNG, WebP; Telegram fetches at most 5 MB of a
//! photo by address), `sendVideo` (MP4), `sendAudio` or `sendVoice` (an Ogg/Opus voice message),
//! `sendDocument` (anything else; 20 MB by address), with the caption under it (at most
//! [`MAX_CAPTION_CHARS`]). The recipient is the person's Telegram id, which is their private
//! chat's id with the bot. A bot writes only to someone who wrote to it first: Telegram refuses
//! anyone else (`403`, `Permanent`). The receipt's id is `<chat id>:<message id>`.
//!
//! **Files a person sent** ([`MessagingSender::fetch_media`]): `getFile` names the file's path,
//! then it is read from `/file/bot<token>/<path>` on the same host, at most `max_bytes` (Telegram
//! serves bots files of up to 20 MB).
//!
//! **Errors.** Telegram answers `{ok, result}` or `{ok: false, error_code, description,
//! parameters}`: `401` is `Auth`; `403` (blocked by the user, never written to) `Permanent`;
//! `429` `Throttle` with its `retry_after`; `5xx` `Transient`; any other refusal `Permanent`, its
//! description quoted, cut. A send that got no answer after its request may have gone is
//! `Unknown` and never tried again.

pub mod update;

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jt_app::ports::connectors::{
    Connector, Media, MessagingSender, OutboundFile, OutboundFileKind, OutboundImage,
    PlatformAppConfig, SendReceipt,
};
use jt_app::usecases::webhook::TELEGRAM_HOOK_PATH;
use jt_connector::{ConnectorError, Credential, ProbeResult, Provider, telegram_hook_secret};
use jt_outbound::{Egress, EgressError, EgressScope, Method, StatusCode, header};
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use url::Url;

/// The hosts the adapter reaches, exactly the `telegram` entries of `jt_outbound::FIXED_HOSTS`.
pub const TELEGRAM_HOSTS: &[&str] = &["api.telegram.org"];

/// The capability kind the adapter serves.
pub const KIND: &str = "telegram";

/// The longest text Telegram takes in one message, in characters.
pub const MAX_TEXT_CHARS: usize = 4096;

/// The longest caption Telegram takes under a file, in characters.
pub const MAX_CAPTION_CHARS: usize = 1024;

/// How long one call may take, connect to end of answer.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a file's download may take.
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// The largest answer of a call read, in bytes.
const MAX_ANSWER_BYTES: usize = 1 << 20;

/// The longest piece of Telegram's description quoted in a reason, in characters.
const MAX_QUOTED_CHARS: usize = 120;

/// The longest wait a throttle asks for.
const MAX_RETRY_AFTER: i64 = 3600;

/// The egress scope of every call.
const SCOPE: EgressScope = EgressScope::Connector("telegram");

/// Where the adapter sends its calls: the real host by default ([`TelegramBases::production`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelegramBases {
    /// The Bot API, `https://api.telegram.org`.
    pub api: Url,
}

impl TelegramBases {
    /// The real host.
    pub fn production() -> TelegramBases {
        TelegramBases {
            api: Url::parse("https://api.telegram.org").expect("a valid Telegram base URL"),
        }
    }
}

/// The Telegram adapter. Cheap to share behind an `Arc`; it holds the egress client, the bases
/// and the platform's apps (for its public base URL, where the webhook points). It holds no
/// credential: each call is given one.
pub struct TelegramConnector {
    egress: Arc<Egress>,
    bases: TelegramBases,
    apps: Arc<dyn PlatformAppConfig>,
}

impl fmt::Debug for TelegramConnector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramConnector")
            .field("bases", &self.bases)
            .finish_non_exhaustive()
    }
}

/// Whether a call may have changed something at Telegram (a send): one that got no answer after
/// its request is then `Unknown`, never tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Read,
    Commit,
}

impl TelegramConnector {
    /// The adapter over `egress`, sending to `bases`, reading the public base URL from `apps`.
    pub fn new(
        egress: Arc<Egress>,
        bases: TelegramBases,
        apps: Arc<dyn PlatformAppConfig>,
    ) -> TelegramConnector {
        TelegramConnector {
            egress,
            bases,
            apps,
        }
    }

    /// `<api>/bot<token>/<method>`; never logged.
    fn method_url(&self, token: &str, method: &str) -> Result<Url, ConnectorError> {
        let mut url = self.bases.api.clone();
        url.path_segments_mut()
            .map_err(|()| ConnectorError::permanent("the Telegram base URL cannot take a path"))?
            .pop_if_empty()
            .push(&format!("bot{token}"))
            .push(method);
        Ok(url)
    }

    /// Calls `method` with `body` (JSON), answering its `result`.
    async fn call(
        &self,
        token: &str,
        method: &str,
        body: &Value,
        effect: Effect,
    ) -> Result<Value, ConnectorError> {
        let url = self.method_url(token, method)?;
        let mut response = self
            .egress
            .prepare(Method::POST, url)
            .json(body)
            .timeout(CALL_TIMEOUT)
            .send(SCOPE)
            .await
            .map_err(|e| egress_error(e, effect))?;
        let status = response.status();
        let mut raw = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    if raw.len() + chunk.len() > MAX_ANSWER_BYTES {
                        return Err(ConnectorError::permanent("Telegram's answer is too large"));
                    }
                    raw.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(_) if effect == Effect::Commit => {
                    return Err(ConnectorError::unknown(
                        "Telegram's answer broke off: the outcome is unknown",
                    ));
                }
                Err(_) => return Err(ConnectorError::transient("Telegram's answer broke off")),
            }
        }
        answer(status, &raw)
    }

    /// The public base URL's webhook address for bot `bot_id` of workspace `ws`.
    fn hook_url(&self, ws: WorkspaceId, bot_id: &str) -> Result<Url, ConnectorError> {
        let base = self.apps.public_base_url().ok_or_else(|| {
            ConnectorError::permanent(
                "the server has no public base URL, so Telegram cannot deliver to it",
            )
        })?;
        let mut url = base;
        url.path_segments_mut()
            .map_err(|()| ConnectorError::permanent("the public base URL cannot take a path"))?
            .pop_if_empty()
            .extend(TELEGRAM_HOOK_PATH.trim_start_matches('/').split('/'))
            .push(&ws.to_string())
            .push(bot_id);
        Ok(url)
    }

    /// Reads `url` (a file on the API host) at most `max_bytes`: its type as served and its bytes.
    async fn download(
        &self,
        url: Url,
        max_bytes: usize,
    ) -> Result<(Option<String>, Vec<u8>), ConnectorError> {
        let too_large = || ConnectorError::permanent("the media file is too large");
        let mut response = self
            .egress
            .prepare(Method::GET, url)
            .timeout(DOWNLOAD_TIMEOUT)
            .send(SCOPE)
            .await
            .map_err(|e| egress_error(e, Effect::Read))?;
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
            .map(|v| v.split(';').next().unwrap_or_default().trim().to_owned())
            .filter(|v| !v.is_empty() && v != "application/octet-stream");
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
}

/// The bot's token of `cred`; any other credential is refused, without a call.
fn token(cred: &Credential) -> Result<&str, ConnectorError> {
    match cred {
        Credential::Bearer { token } if token_ok(token) => Ok(token),
        Credential::Bearer { .. } => Err(ConnectorError::auth(
            "this is not a Telegram bot token (BotFather gives one as <bot id>:<secret>)",
        )),
        _ => Err(ConnectorError::auth(
            "a Telegram bot connects with its token",
        )),
    }
}

/// Whether `token` reads as a bot token: the bot's id (digits), `:`, then letters, digits, `_`
/// and `-` (no `/`, `?` or `#` that would change the address it is put in).
pub fn token_ok(token: &str) -> bool {
    match token.split_once(':') {
        Some((id, secret)) => {
            !id.is_empty()
                && id.len() <= 20
                && id.bytes().all(|b| b.is_ascii_digit())
                && !secret.is_empty()
                && secret.len() <= 200
                && secret
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        }
        None => false,
    }
}

/// The bot's id a token names (its digits before `:`).
pub fn bot_id_of(token: &str) -> Option<&str> {
    token_ok(token).then(|| token.split_once(':').map(|(id, _)| id))?
}

/// Whether `id` reads as a Telegram chat or user id (an optional `-` and digits).
fn chat_id_ok(id: &str) -> bool {
    let digits = id.strip_prefix('-').unwrap_or(id);
    !digits.is_empty() && digits.len() <= 20 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// The workspace a capability's `public` names.
fn workspace_of(public: &Value) -> Result<WorkspaceId, ConnectorError> {
    public["workspace_id"]
        .as_str()
        .and_then(|s| s.parse::<WorkspaceId>().ok())
        .ok_or_else(|| ConnectorError::permanent("the capability names no workspace"))
}

/// An egress failure as a [`ConnectorError`] (no URL in it).
fn egress_error(e: EgressError, effect: Effect) -> ConnectorError {
    match e {
        EgressError::Transport(err) if err.is_connect() => {
            ConnectorError::transient("the call to Telegram could not connect; nothing was sent")
        }
        EgressError::Transport(_) if effect == Effect::Commit => ConnectorError::unknown(
            "the call to Telegram got no answer after the request may have reached it: the \
             outcome is unknown, so it was not sent again",
        ),
        EgressError::Transport(err) if err.is_timeout() => {
            ConnectorError::transient("the call to Telegram timed out")
        }
        EgressError::Transport(_) => {
            ConnectorError::transient("the call to Telegram got no answer")
        }
        EgressError::NotPublic { .. } => {
            ConnectorError::transient("the Telegram host resolved to no public address")
        }
        EgressError::HostNotAllowed { .. } => {
            ConnectorError::permanent("the Telegram host is not allowed for the telegram connector")
        }
        EgressError::Resting { wait, .. } => {
            ConnectorError::transient(jt_outbound::rests("Telegram", wait))
        }
        EgressError::Socket => ConnectorError::transient("outbound socket failed"),
        EgressError::Build(_) => {
            ConnectorError::permanent("the call to Telegram could not be built")
        }
    }
}

/// Telegram's answer `raw` (with HTTP `status`) as its `result`, or the error it says.
fn answer(status: StatusCode, raw: &[u8]) -> Result<Value, ConnectorError> {
    let body: Value = serde_json::from_slice(raw).unwrap_or(Value::Null);
    if body["ok"] == true && status.is_success() {
        return Ok(body["result"].clone());
    }
    let code = body["error_code"]
        .as_u64()
        .unwrap_or_else(|| u64::from(status.as_u16()));
    let description: String = body["description"]
        .as_str()
        .unwrap_or("no description")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_QUOTED_CHARS)
        .collect();
    let reason = format!("Telegram refused the call ({code}): {description}");
    Err(match code {
        401 | 404 => ConnectorError::auth(reason),
        403 => ConnectorError::permanent(reason),
        429 => ConnectorError::throttle(
            body["parameters"]["retry_after"]
                .as_i64()
                .map(|s| time::Duration::seconds(s.clamp(1, MAX_RETRY_AFTER))),
        ),
        500..=599 => ConnectorError::transient(reason),
        _ if status.is_server_error() => ConnectorError::transient(reason),
        _ => ConnectorError::permanent(reason),
    })
}

/// A sent message's receipt: `<chat id>:<message id>`.
fn receipt(result: &Value) -> Result<SendReceipt, ConnectorError> {
    let chat = result["chat"]["id"].as_i64();
    let message = result["message_id"].as_i64();
    match (chat, message) {
        (Some(chat), Some(message)) => Ok(SendReceipt {
            provider_id: format!("{chat}:{message}"),
            cost_minor: None,
        }),
        _ => Err(ConnectorError::unknown(
            "Telegram's answer names no sent message: the outcome is unknown",
        )),
    }
}

#[async_trait]
impl Connector for TelegramConnector {
    fn provider(&self) -> Provider {
        Provider::Telegram
    }

    fn hosts(&self) -> &'static [&'static str] {
        TELEGRAM_HOSTS
    }

    async fn probe(&self, cred: &Credential, _public: &Value) -> ProbeResult {
        let started = Instant::now();
        let elapsed = || u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        let token = match token(cred) {
            Ok(token) => token,
            Err(e) => return ProbeResult::failure(elapsed(), e),
        };
        match self.call(token, "getMe", &json!({}), Effect::Read).await {
            Ok(me) => match me["id"].as_i64() {
                Some(id) if me["is_bot"] == true => {
                    let name = me["first_name"].as_str().unwrap_or_default();
                    ProbeResult::success(
                        elapsed(),
                        json!({
                            "account_id": id.to_string(),
                            "username": me["username"],
                            "name": name,
                        }),
                    )
                }
                _ => ProbeResult::failure(
                    elapsed(),
                    ConnectorError::permanent("Telegram's getMe names no bot"),
                ),
            },
            Err(e) => ProbeResult::failure(elapsed(), e),
        }
    }

    async fn refresh(&self, _cred: &Credential) -> Result<Option<Credential>, ConnectorError> {
        Ok(None)
    }

    async fn on_connected(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Value, ConnectorError> {
        let token = token(cred)?;
        let bot_id = bot_id_of(token)
            .ok_or_else(|| ConnectorError::auth("this is not a Telegram bot token"))?;
        let ws = workspace_of(public)?;
        let url = self.hook_url(ws, bot_id)?;
        self.call(
            token,
            "setWebhook",
            &json!({
                "url": url.as_str(),
                "secret_token": telegram_hook_secret(token, ws, bot_id),
                "allowed_updates": ["message"],
                "drop_pending_updates": false,
            }),
            Effect::Read,
        )
        .await?;
        Ok(json!({"webhook": "set"}))
    }

    async fn revoke(&self, cred: &Credential) -> Result<(), ConnectorError> {
        let token = token(cred)?;
        self.call(token, "deleteWebhook", &json!({}), Effect::Read)
            .await
            .map(|_| ())
    }
}

#[async_trait]
impl MessagingSender for TelegramConnector {
    async fn send_text(
        &self,
        cred: &Credential,
        _public: &Value,
        recipient_id: &str,
        text: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        let token = token(cred)?;
        if !chat_id_ok(recipient_id) {
            return Err(ConnectorError::permanent("not a Telegram chat id"));
        }
        if text.trim().is_empty() {
            return Err(ConnectorError::permanent("no text to send"));
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(ConnectorError::permanent(
                "text_too_long_for_channel: Telegram takes at most 4096 characters",
            ));
        }
        let sent = self
            .call(
                token,
                "sendMessage",
                &json!({"chat_id": recipient_id, "text": text}),
                Effect::Commit,
            )
            .await?;
        receipt(&sent)
    }

    async fn send_image(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        image: &OutboundImage,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        let file = OutboundFile {
            url: image.url.clone(),
            kind: OutboundFileKind::Image,
            mime: image.mime.clone(),
            filename: String::new(),
            voice: false,
        };
        self.send_file(cred, public, recipient_id, &file, caption)
            .await
    }

    async fn send_file(
        &self,
        cred: &Credential,
        _public: &Value,
        recipient_id: &str,
        file: &OutboundFile,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        let token = token(cred)?;
        if !chat_id_ok(recipient_id) {
            return Err(ConnectorError::permanent("not a Telegram chat id"));
        }
        if caption.chars().count() > MAX_CAPTION_CHARS {
            return Err(ConnectorError::permanent(
                "caption_too_long: Telegram takes a caption of at most 1024 characters",
            ));
        }
        let (method, field) = match file.kind {
            OutboundFileKind::Image => ("sendPhoto", "photo"),
            OutboundFileKind::Video => ("sendVideo", "video"),
            OutboundFileKind::Audio if file.voice => ("sendVoice", "voice"),
            OutboundFileKind::Audio => ("sendAudio", "audio"),
            OutboundFileKind::Document => ("sendDocument", "document"),
            OutboundFileKind::Sticker => ("sendSticker", "sticker"),
        };
        let mut body = json!({"chat_id": recipient_id, field: file.url});
        if !caption.is_empty() && file.kind != OutboundFileKind::Sticker {
            body["caption"] = json!(caption);
        }
        let sent = self.call(token, method, &body, Effect::Commit).await?;
        receipt(&sent)
    }

    async fn fetch_media(
        &self,
        cred: &Credential,
        public: &Value,
        media_id: &str,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        if public["kind_key"].as_str().is_some_and(|k| k != KIND) {
            return Ok(None);
        }
        let token = token(cred)?;
        if !update::file_id_ok(media_id) {
            return Err(ConnectorError::permanent("not a Telegram file id"));
        }
        let file = self
            .call(
                token,
                "getFile",
                &json!({"file_id": media_id}),
                Effect::Read,
            )
            .await?;
        if file["file_size"]
            .as_u64()
            .is_some_and(|size| size > max_bytes as u64)
        {
            return Err(ConnectorError::permanent("the media file is too large"));
        }
        let path = file["file_path"]
            .as_str()
            .filter(|p| !p.is_empty() && !p.contains("..") && !p.contains(['?', '#', '\\']))
            .ok_or_else(|| {
                ConnectorError::permanent("Telegram names no path for the file (it may be gone)")
            })?;
        let mut url = self.bases.api.clone();
        {
            let mut segments = url.path_segments_mut().map_err(|()| {
                ConnectorError::permanent("the Telegram base URL cannot take a path")
            })?;
            segments
                .pop_if_empty()
                .push("file")
                .push(&format!("bot{token}"));
            for part in path.split('/').filter(|p| !p.is_empty()) {
                segments.push(part);
            }
        }
        let (mime, data) = self.download(url, max_bytes).await?;
        Ok(Some(Media {
            mime: mime.unwrap_or_default(),
            data,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_read_as_botfathers() {
        assert!(token_ok("123456:ABC-def_GHI"));
        assert_eq!(bot_id_of("123456:ABC-def_GHI"), Some("123456"));
        for bad in [
            "", "123456", ":abc", "12a:abc", "1:ab/c", "1:a?b", "1:", "1:a b",
        ] {
            assert!(!token_ok(bad), "{bad:?}");
            assert_eq!(bot_id_of(bad), None);
        }
    }

    #[test]
    fn chat_ids_are_digits() {
        assert!(chat_id_ok("12345"));
        assert!(chat_id_ok("-100123"));
        assert!(!chat_id_ok(""));
        assert!(!chat_id_ok("-"));
        assert!(!chat_id_ok("12a"));
    }

    #[test]
    fn answers_map_to_errors() {
        let ok = answer(StatusCode::OK, br#"{"ok":true,"result":{"id":1}}"#).unwrap();
        assert_eq!(ok["id"], 1);
        let auth = answer(
            StatusCode::UNAUTHORIZED,
            br#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#,
        )
        .unwrap_err();
        assert!(matches!(auth, ConnectorError::Auth { .. }));
        let blocked = answer(
            StatusCode::FORBIDDEN,
            br#"{"ok":false,"error_code":403,"description":"Forbidden: bot was blocked by the user"}"#,
        )
        .unwrap_err();
        assert!(matches!(blocked, ConnectorError::Permanent { .. }));
        let slow = answer(
            StatusCode::TOO_MANY_REQUESTS,
            br#"{"ok":false,"error_code":429,"description":"Too Many Requests","parameters":{"retry_after":7}}"#,
        )
        .unwrap_err();
        assert!(matches!(
            slow,
            ConnectorError::Throttle { retry_after: Some(d) } if d.whole_seconds() == 7
        ));
        let down = answer(StatusCode::BAD_GATEWAY, b"<html>").unwrap_err();
        assert!(matches!(down, ConnectorError::Transient { .. }));
        let bad = answer(
            StatusCode::BAD_REQUEST,
            br#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#,
        )
        .unwrap_err();
        assert!(matches!(bad, ConnectorError::Permanent { .. }));
    }
}

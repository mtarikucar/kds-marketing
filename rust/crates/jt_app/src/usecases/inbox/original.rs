//! What a message was in full, for whoever may read its conversation: an email's own fields
//! (who it was to, cc, bcc, where a reply goes, what it answers) beside every listed message
//! ([`MailFields`]), and the original behind any message ([`open`]).
//!
//! - **An email** is read again from its mailbox (without marking it read): every header, its
//!   text and its HTML, its files' names, or the whole message as a file. An email that is no
//!   longer there, or whose mailbox does not answer, is given as the poll stored it, saying why.
//! - **A chat message, an SMS or a comment** is given as the provider sent it: the stored event's
//!   payload. A story's address is left out: a story is seen by the person asking, in the panel,
//!   and by nobody else (`super::story`).
//! - Nothing is kept by reading. An erased person's message, and one its sender deleted, has no
//!   original here. Each reading writes `inbox.original.opened`.
use jt_connector::{EventKind, Provider, provider_for_kind};
use jt_inbox::{Direction, Message, MessageId};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::media::{FilePart, Form, TEXT_CHARS, cut_bytes};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::connectors::MailOriginal;
use crate::ports::inbox::OutboxRow;
use crate::usecases::Deps;
use crate::usecases::connector::{adapter_public, open_credential};

/// The capability kind whose messages are emails.
const MAILBOX: &str = "mailbox";
/// The longest header an answer lists beside a message, in characters; [`open`] gives it whole.
const MAX_FIELD_CHARS: usize = 10_000;

/// An email's own fields, as its headers say them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MailFields {
    pub subject: Option<String>,
    pub from: Option<String>,
    pub from_name: Option<String>,
    pub to: Option<String>,
    pub cc: Option<String>,
    pub bcc: Option<String>,
    pub reply_to: Option<String>,
    pub date: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    /// Whether `cc`, `bcc`, `reply_to` and `references` were kept when the email arrived: `false`
    /// for one received before they were, whose original (`inbox.message_original`) says them.
    pub complete: bool,
}

fn field(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.chars().take(MAX_FIELD_CHARS).collect())
}

/// The fields of a received email, from its stored event's payload.
fn received(p: &Value) -> MailFields {
    let more = &p["raw"];
    MailFields {
        subject: field(&p["subject"]),
        from: field(&p["from"]),
        from_name: field(&p["name"]),
        to: field(&p["to"]),
        cc: field(&more["cc"]),
        bcc: field(&more["bcc"]),
        reply_to: field(&more["reply_to"]),
        date: field(&p["date"]),
        in_reply_to: field(&p["in_reply_to"]),
        references: field(&more["references"]),
        complete: more.is_object(),
    }
}

/// The fields of an email this workspace sent, from its outbox intent.
fn sent(row: &OutboxRow) -> Option<MailFields> {
    let mail = row.intent.get("mail").filter(|m| m.is_object())?;
    let joined = |key: &str, by: &str| {
        let all: Vec<&str> = mail[key]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        field(&json!(all.join(by)))
    };
    Some(MailFields {
        subject: field(&mail["subject"]),
        from: field(&row.intent["mail_account"]),
        from_name: field(&mail["from_name"]),
        to: field(&mail["to"]),
        in_reply_to: field(&mail["in_reply_to"]),
        references: joined("references", " "),
        cc: joined("cc", ", "),
        bcc: joined("bcc", ", "),
        complete: true,
        ..MailFields::default()
    })
}

/// The mail fields of `messages`, all of conversation `conversation`, by message; none for a
/// conversation that is not an email's, and none for an email whose event is gone or masked.
pub(crate) async fn mail_fields(
    r: &mut dyn TenantRepos,
    conversation: &jt_inbox::Conversation,
    messages: &[Message],
    outbox: &[OutboxRow],
) -> Result<Vec<(MessageId, MailFields)>, AppError> {
    if conversation.kind_key != MAILBOX {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = messages
        .iter()
        .filter_map(|m| m.external_id.clone())
        .collect();
    let events = if ids.is_empty() {
        Vec::new()
    } else {
        r.inbound_events()
            .mail_events(conversation.capability_id, &ids)
            .await?
    };
    Ok(messages
        .iter()
        .filter_map(|m| {
            let fields = match m.direction {
                Direction::Outbound
                    if let Some(fields) = outbox
                        .iter()
                        .find(|row| row.message_id == m.id)
                        .and_then(sent) =>
                {
                    fields
                }
                // Received, or sent from another mail program.
                Direction::Inbound | Direction::Outbound => {
                    let id = m.external_id.as_deref()?;
                    // The first delivery is the one filed: the oldest of the newest-first list.
                    let event = events.iter().rev().find(|e| is_of(e, m.direction, id))?;
                    if super::consumer::masked_by_erasure(&event.payload) {
                        return None;
                    }
                    received(&event.payload)
                }
            };
            Some((m.id, fields))
        })
        .collect())
}

/// Whether polled mail `event` is the one message `id`, going in `direction`, was filed from: the
/// inbox's email, or the sent folder's copy.
fn is_of(event: &jt_connector::InboundEvent, direction: Direction, id: &str) -> bool {
    let kind = match direction {
        Direction::Inbound => EventKind::Message,
        Direction::Outbound => EventKind::Status,
    };
    event.kind == kind
        && (event.payload["message_id"].as_str() == Some(id) || event.external_id == id)
}

/// `inbox.message_original`'s input, besides the message's id.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginalInput {
    /// `content` (the default): the original to be read. `file`: an email's own bytes (`.eml`).
    #[serde(default, rename = "as")]
    pub form: Option<Form>,
    /// Where to start: characters of an email's text and HTML, bytes of the file.
    #[serde(default)]
    pub offset: Option<u64>,
    /// How much to hand over at most, in the same unit.
    #[serde(default)]
    pub length: Option<u64>,
}

/// Where an original was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginalSource {
    /// The mailbox, just now.
    Mailbox,
    /// The event stored when the message arrived.
    Stored,
    /// This workspace wrote the message: what was sent is the message itself.
    Sent,
}

#[derive(Debug, Serialize)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// A file named by an original email.
#[derive(Debug, Serialize)]
pub struct OriginalFile {
    pub filename: String,
    pub declared_mime: String,
    pub size_bytes: u64,
}

/// An email as its mailbox holds it.
#[derive(Debug, Default, Serialize)]
pub struct OriginalMail {
    pub size_bytes: u64,
    /// Too large to be read whole: this is its start.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    pub headers: Vec<Header>,
    pub text: String,
    pub html: String,
    pub text_chars: u64,
    pub html_chars: u64,
    pub offset: u64,
    /// Where the rest of the text or the HTML starts; absent when both ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u64>,
    pub files: Vec<OriginalFile>,
}

/// A message's original.
#[derive(Debug, Serialize)]
pub struct Original {
    pub message_id: MessageId,
    pub channel: String,
    pub source: OriginalSource,
    /// Why an email was not read from its mailbox: `gone` (deleted or moved there) or
    /// `unavailable` (the mailbox is not connected or did not answer).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mailbox: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mail: Option<MailFields>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<OriginalMail>,
    /// The stored event's payload, as the provider sent it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    /// Which bytes of the email are beside this answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<FilePart>,
    /// Those bytes.
    #[serde(skip)]
    pub bytes: Option<Vec<u8>>,
}

impl Original {
    /// Takes the bytes out, base64, for an answer that carries text alone.
    pub fn take_base64(&mut self) -> Option<String> {
        self.bytes.take().map(|b| super::media::base64(&b))
    }
}

/// `CONFLICT` `original_unavailable`, and why.
fn unavailable(why: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "the original is not available".into(),
        details: json!({ "reason": "original_unavailable", "why": why }),
    }
}

/// The original of message `message`, for a caller who may read its conversation (`inbox.work`);
/// see the module docs. Writes `inbox.original.opened`.
pub async fn open(
    deps: &Deps,
    ctx: &Ctx,
    message: MessageId,
    input: OriginalInput,
) -> Result<Original, AppError> {
    ctx.require(Permission::InboxWork)?;
    if input.length == Some(0) {
        return Err(AppError::validation(
            "at least 1",
            json!({ "field": "length" }),
        ));
    }
    let not_found = || AppError::not_found("no such message");
    let form = input.form.unwrap_or_default();
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let found = r.messages().get(message).await?.ok_or_else(not_found)?;
    let conversation = r
        .conversations()
        .get(found.conversation_id)
        .await?
        .ok_or_else(not_found)?;
    if r.erasure().get(conversation.person_id).await?.is_some() {
        return Err(unavailable("erased"));
    }
    let is_mail = conversation.kind_key == MAILBOX;
    if form == Form::File && !is_mail {
        return Err(AppError::validation(
            "only an email is a file of its own",
            json!({ "field": "as" }),
        ));
    }
    let event = stored_event(r.as_mut(), &conversation, &found).await?;
    if let Some(event) = &event
        && super::consumer::masked_by_erasure(&event.payload)
    {
        return Err(unavailable("unsent"));
    }
    let outbox = r.outbox().for_messages(&[message]).await?;
    let source = match (&event, found.direction) {
        (Some(_), _) => OriginalSource::Stored,
        (None, Direction::Outbound) => OriginalSource::Sent,
        (None, Direction::Inbound) => return Err(unavailable("not_kept")),
    };
    // An email this workspace sent says its own fields: the sent folder's copy names no blind copy.
    let mail = outbox.iter().find_map(sent).or_else(|| {
        event
            .as_ref()
            .filter(|_| is_mail)
            .map(|event| received(&event.payload))
    });
    // The mailbox the email arrived in, to read it again once this transaction is over.
    let mailbox = match &event {
        Some(event) if is_mail => {
            let capability = r.capabilities().find(conversation.capability_id).await?;
            let sealed = r
                .capabilities()
                .read_sealed(conversation.capability_id)
                .await?;
            Some((event.external_id.clone(), capability.zip(sealed)))
        }
        _ => None,
    };
    super::record(
        r.as_mut(),
        ctx,
        "inbox.original.opened",
        "message",
        message,
        json!({
            "message_id": message,
            "channel": conversation.kind_key,
            "as": match form { Form::Content => "content", Form::File => "file" },
        }),
    )
    .await?;
    r.commit().await?;

    let mut out = Original {
        message_id: message,
        channel: conversation.kind_key,
        source,
        mailbox: None,
        mail,
        original: None,
        payload: None,
        file: None,
        bytes: None,
    };
    if let Some((external_id, account)) = mailbox {
        let read = match account {
            Some((capability, sealed)) => {
                read_mailbox(deps, ctx, &capability, &sealed, &external_id).await
            }
            None => Err("unavailable"),
        };
        match read {
            Ok(original) => {
                out.source = OriginalSource::Mailbox;
                if let Some(mail) = out.mail.as_mut() {
                    complete(mail, &original);
                }
                match form {
                    Form::File => {
                        let (part, bytes) = cut_bytes(&original.raw, input.offset, input.length)?;
                        out.file = Some(part);
                        out.bytes = Some(bytes);
                    }
                    Form::Content => out.original = Some(content(original, &input)?),
                }
                return Ok(out);
            }
            Err(why) if form == Form::File => return Err(unavailable(why)),
            Err(why) => out.mailbox = Some(why),
        }
    } else if form == Form::File {
        return Err(unavailable("sent"));
    }
    out.payload = event.map(|e| {
        let mut payload = e.payload;
        without_stories(&mut payload);
        payload
    });
    Ok(out)
}

/// The stored event message `m` was filed from; `None` when there is none (one this workspace
/// wrote).
async fn stored_event(
    r: &mut dyn TenantRepos,
    conversation: &jt_inbox::Conversation,
    m: &Message,
) -> Result<Option<jt_connector::InboundEvent>, AppError> {
    let Some(external) = m.external_id.clone() else {
        return Ok(None);
    };
    let kind = conversation.kind_key.as_str();
    if kind == MAILBOX {
        return Ok(r
            .inbound_events()
            .mail_events(conversation.capability_id, std::slice::from_ref(&external))
            .await?
            .into_iter()
            .rfind(|e| is_of(e, m.direction, &external)));
    }
    // A comment's conversation is of a surface no provider serves by that kind: Meta's.
    let provider = provider_for_kind(kind).unwrap_or(Provider::Meta);
    // The message's own event, else the one it was filed from as part of a shared history, else
    // a comment's.
    for key in [
        super::tiktok::event_external_id(kind, &external),
        format!("history:{external}"),
        format!("comment:{external}:open"),
    ] {
        if let Some(event) = r.inbound_events().find_external(provider, &key).await? {
            return Ok(Some(event));
        }
    }
    Ok(None)
}

/// The email of event `external_id`, from its mailbox; else why not (`gone`, `unavailable`).
async fn read_mailbox(
    deps: &Deps,
    ctx: &Ctx,
    capability: &jt_capability::Capability,
    sealed: &[u8],
    external_id: &str,
) -> Result<MailOriginal, &'static str> {
    let read = async {
        let poller = deps
            .connectors
            .mailbox_poller(Provider::Mail)
            .ok_or("unavailable")?;
        crate::usecases::connector::refresh_tenant_hosts(deps, ctx.workspace_id)
            .await
            .map_err(|_| "unavailable")?;
        let credential =
            open_credential(deps, ctx.workspace_id, sealed).map_err(|_| "unavailable")?;
        poller
            .original(
                ctx.workspace_id,
                &credential,
                &adapter_public(capability),
                external_id,
            )
            .await
            .map_err(|_| "unavailable")?
            .ok_or("gone")
    };
    let answer = read.await;
    if let Err(why) = &answer {
        tracing::warn!(workspace_id = %ctx.workspace_id, code = "original_mail_not_read", why, "an original email could not be read");
    }
    answer
}

/// Fills what the stored event did not keep from the original's headers.
fn complete(mail: &mut MailFields, original: &MailOriginal) {
    let all = |name: &str| {
        let values: Vec<&str> = original
            .headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect();
        field(&json!(values.join(", ")))
    };
    if original.headers.is_empty() {
        return;
    }
    mail.cc = all("Cc");
    mail.bcc = all("Bcc").or(mail.bcc.take());
    mail.reply_to = all("Reply-To");
    mail.references = all("References");
    mail.complete = true;
}

fn content(original: MailOriginal, input: &OriginalInput) -> Result<OriginalMail, AppError> {
    let offset = input.offset.unwrap_or(0);
    let length = input
        .length
        .unwrap_or(TEXT_CHARS)
        .min(super::media::MAX_TEXT_SLICE);
    let (text_chars, html_chars) = (
        original.text.chars().count() as u64,
        original.html.chars().count() as u64,
    );
    let longest = text_chars.max(html_chars);
    if offset > longest {
        return Err(AppError::validation(
            "past the end of the email",
            json!({ "field": "offset" }),
        ));
    }
    let part = |s: &str| -> String {
        s.chars()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(usize::try_from(length).unwrap_or(usize::MAX))
            .collect()
    };
    let end = offset.saturating_add(length);
    Ok(OriginalMail {
        size_bytes: original.size,
        truncated: original.truncated,
        text: part(&original.text),
        html: part(&original.html),
        text_chars,
        html_chars,
        offset,
        next_offset: (end < longest).then_some(end),
        headers: original
            .headers
            .into_iter()
            .map(|(name, value)| Header { name, value })
            .collect(),
        files: original
            .files
            .into_iter()
            .map(|(filename, declared_mime, size_bytes)| OriginalFile {
                filename,
                declared_mime,
                size_bytes,
            })
            .collect(),
    })
}

/// Takes the address out of every story `v` names (see the module docs).
fn without_stories(v: &mut Value) {
    match v {
        Value::Object(map) => {
            let story = matches!(
                map.get("type").and_then(Value::as_str),
                Some("story_mention" | "ig_story")
            );
            for (key, value) in map.iter_mut() {
                if (story && key == "payload") || key == "story" {
                    if let Some(named) = value.as_object_mut() {
                        named.remove("url");
                    }
                } else {
                    without_stories(value);
                }
            }
        }
        Value::Array(all) => all.iter_mut().for_each(without_stories),
        _ => {}
    }
}

/// The lowercase hex SHA-256 of `bytes`.
pub(super) fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_storys_address_is_left_out_and_nothing_else() {
        let mut payload = json!({"messaging": {"message": {
            "text": "x",
            "reply_to": {"story": {"url": "https://a", "id": "1"}},
            "attachments": [
                {"type": "story_mention", "payload": {"url": "https://b"}},
                {"type": "image", "payload": {"url": "https://c"}}
            ]
        }}});
        without_stories(&mut payload);
        let message = &payload["messaging"]["message"];
        assert_eq!(message["reply_to"]["story"], json!({"id": "1"}));
        assert_eq!(message["attachments"][0]["payload"], json!({}));
        assert_eq!(message["attachments"][1]["payload"]["url"], "https://c");
    }

    #[test]
    fn an_email_stored_before_its_copies_were_kept_says_so() {
        let old = received(&json!({"from": "a@x", "to": "b@x", "subject": " "}));
        assert!(!old.complete && old.cc.is_none() && old.subject.is_none());
        let new = received(&json!({"from": "a@x", "raw": {"cc": "c@x"}}));
        assert!(new.complete);
        assert_eq!(new.cc.as_deref(), Some("c@x"));
    }
}

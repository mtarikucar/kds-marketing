//! TikTok direct messages (`tiktok_dm`): a TikTok business account's conversations, reached
//! through TikTok's Business Messaging API with the account's own token
//! (`docs/operations/tiktok-messaging.md`).
//!
//! **Read back, never taken from a webhook.** TikTok's Business Messaging webhooks may be signed
//! (the gate checks a `Tiktok-Signature` when one comes) but TikTok documents no signature for
//! them, so a delivery is only a hint: it names an account and a conversation, and the
//! conversation's messages are then read from TikTok's API with the account's token
//! ([`read_back`], spawned by the gate through [`spawn_read_back`]). Nothing of a delivery is
//! stored: no event and no raw body. What the read finds is stored as inbound events of the
//! capability (`webhook::store_polled`: once per message id, so a delivery seen twice, a poll and
//! a webhook reading the same messages, and a read racing another all store each message once;
//! no raw body), and the inbox consumer files them as for any channel. A poll of the conversations
//! active lately ([`poll_capability`], the `tiktok_dm_poll` job) is the safety net for deliveries
//! that never come.
//!
//! **The stored event** (the adapter writes it, `jt_tiktok`): `external_id`
//! `tiktok-dm:<message id>` ([`DM_EVENT_PREFIX`]), kind `message` for a customer's message and
//! `message_echo` for one the business sent (through this system, the TikTok app, or TikTok's own
//! automatic messages), and a payload of these keys only:
//!
//! | key | what |
//! |---|---|
//! | `surface` | `tiktok_dm` ([`SURFACE`]): what tells these events from the posting app's |
//! | `message_id` | TikTok's message id |
//! | `tiktok_conversation` | TikTok's conversation id: what a reply is sent to |
//! | `sender`, `recipient` | `{id, role}`: TikTok's ids of the writer and the reader (a customer's is their `unique_identifier`, the business's its `open_id`) |
//! | `type` | TikTok's `message_type` as it names it (`TEXT`, `IMAGE`, `VIDEO`, `STICKER`, `EMOJI`, `SHARE_POST`, `TEMPLATE`, `OTHER`) |
//! | `text` | a text message's words |
//! | `image`, `video` | `{media_id}` of an image or a video |
//! | `link` | a shared post's page, `https://www.tiktok.com/...` without its query ([`post_link`]) |
//! | `origin` | where TikTok says the message was written (`APP`, `WEB`, `API`, `OTHERS`, ...) |
//! | `auto_message_type` | TikTok's automatic message's type, when it is one |
//! | `name` | the customer's display name, as the conversation's participants name it (whatever role TikTok gives them) |
//! | `image_send`, `image_send_at` | whether TikTok lets the business send images in the conversation, and when it said so (stamped by the read-back, [`read_back`]: absent while TikTok was never asked) |
//!
//! A message is the customer's or the business's by the account's own id (its `open_id`), never
//! by the role TikTok gives (another business may write to the account): one written neither by
//! nor to the account, or naming another conversation than the one read, is left out and counted
//! ([`foreign_messages`]).
//!
//! Every key that names the person (`sender`, `recipient`, `text`, `image`, `video`, `link`,
//! `name`, `tiktok_conversation`) is one the person's erasure masks
//! (`erasure::mask_personal`, migration `0066_tiktok_direct_messages`).
//!
//! **Whether images go** is TikTok's `IMAGE_SEND` capability of the conversation, asked by the
//! adapter right before it uploads an image, and by the read-back only when it stores a new
//! message and the answer its stored messages carry (those of the latest messages TikTok returns
//! that are stored already) is missing or older than [`IMAGE_ANSWER_TTL`]: the new messages carry
//! the answer (fresh, or the one already known), so the latest message of a conversation always
//! says what TikTok last said.
//!
//! **What a message reads as** ([`body`]): a text its words; an image `[image]` and a video
//! `[video]`, each with its file recorded to be fetched by the media job (`files`: TikTok's
//! download call, by the conversation, the message and the media id); a sticker or a large emoji
//! `[sticker]` (no file: TikTok names it by an address on a host it does not document); a shared
//! post `[shared post]` with its page on the next line when it has one; a template (a question
//! card) and any other type `[unsupported]`.
//!
//! **Sending** (`window`). TikTok lets a business write only to who wrote to it first, and
//! within limits (official pages "Send a message to a conversation" and "Messaging limits for
//! Business Messaging API"): up to 10 messages within the 48 hours after the customer's last
//! message (the send page's rule; the limits page allows more once the customer answered the
//! business, and the stricter one is kept), then at most 3 more until the customer writes again.
//! A send outside them is refused before anything is sent (`tiktok_no_customer_message`,
//! `tiktok_message_limit`), at queueing (a file with its text as a message of its own counts two)
//! and again when each message is claimed (counting only what was written before it). Images go
//! only where TikTok said it takes them (`media_refused`, what the conversation's latest stored
//! message says): elsewhere a file is refused at queueing (`tiktok_media_unavailable`); the
//! adapter asks TikTok again right before it uploads one.
//!
//! No log line, ledger entry or error names a conversation, a message, a person or a token.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_connector::{ConnectorError, Provider};
use jt_inbox::{Author, Conversation, Direction, Message, MessageId, MsgStatus};
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use super::media::InboundFile;
use crate::error::{AppError, ErrorCode};
use crate::ports::connectors::{ChatConversation, InboundEventDraft};
use crate::ports::message_media::MediaKind;
use crate::ports::{EventOrder, EventQuery, MAX_EVENT_PAGE, TenantRepos};
use crate::usecases::Deps;
use crate::usecases::connector::{adapter_public, open_credential};
use crate::usecases::files::OCTET_STREAM;
use crate::usecases::jobs::JobReport;
use crate::usecases::webhook::{self, Delivery};

/// The capability kind of a TikTok business account's direct messages.
pub const KIND: &str = "tiktok_dm";

/// What a TikTok direct message's stored payload names as its `surface`.
pub const SURFACE: &str = "tiktok_dm";

/// What a TikTok direct message's event id starts with, before TikTok's message id.
pub const DM_EVENT_PREFIX: &str = "tiktok-dm:";

/// The longest text TikTok takes in one message, in characters (the send page's 6,000, spaces
/// and emojis included).
pub const MAX_TEXT_CHARS: usize = 6_000;

/// How long after the customer's last message the business may write freely (TikTok's 48-hour
/// window).
pub const WINDOW: Duration = Duration::hours(48);

/// The most messages the business may send within [`WINDOW`] of the customer's last message.
pub const MAX_IN_WINDOW: usize = 10;

/// The most messages the business may send once [`WINDOW`] has passed, until the customer writes
/// again.
pub const MAX_AFTER_WINDOW: usize = 3;

/// How far back the poll looks for conversations TikTok lists as active: a run considers those
/// whose last message is at most this old. A conversation already read since it last changed
/// costs nothing (see [`poll_capability`]), so the window can be wide: a day.
pub const POLL_WINDOW: Duration = Duration::hours(24);

/// The most conversations one capability's poll reads in one run: half of them the newest that
/// changed since they were last read, half the oldest (see [`poll_capability`]).
pub const MAX_POLLED_CONVERSATIONS: usize = 10;

/// The most conversations the poll asks TikTok to list (its two lists give at most 100 each).
pub const MAX_LISTED_CONVERSATIONS: usize = 200;

/// The most read-backs a webhook's hints run at once in this process; the others wait their turn.
pub const READ_BACK_CONCURRENCY: usize = 4;

/// The most read-backs waiting or running at once in this process: a hint past it is dropped (the
/// poll reads the conversation), so a flood of deliveries naming made-up conversations costs a
/// bounded number of calls to TikTok.
pub const MAX_PENDING_READS: usize = 64;

/// The most read-backs the webhook hints of one capability start in one minute: a hint past it
/// is dropped (counted, a warning a minute; the poll reads the conversation), so deliveries that
/// name an account and made-up conversations cost that account a bounded number of calls.
pub const MAX_HINT_READS_PER_MINUTE: u32 = 30;

/// How long TikTok's answer on images in a conversation (`IMAGE_SEND`) is taken as it was: an
/// older one is asked again by the next read-back that stores a message.
pub const IMAGE_ANSWER_TTL: Duration = Duration::days(1);

/// The least time between two warnings of one kind, in seconds.
const WARNING_EVERY_S: i64 = 60;

/// The longest TikTok id taken from a delivery or a stored event (a conversation's, a message's,
/// a media's), in bytes.
pub const MAX_ID_BYTES: usize = 256;

/// The longest shared post link kept, in bytes.
pub const MAX_POST_LINK: usize = 200;

/// Whether `id` can be a TikTok id: 1 to [`MAX_ID_BYTES`] bytes of letters, digits and the
/// characters TikTok's base64-like ids use (`+`, `/`, `=`, `-`, `_`, `.`).
pub fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_BYTES
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=-_.".contains(&b))
}

/// The id of the stored event of a message whose provider id is `external`, in a conversation of
/// kind `kind_key`: a TikTok direct message's carries [`DM_EVENT_PREFIX`], any other's is the
/// provider id itself.
pub fn event_external_id(kind_key: &str, external: &str) -> String {
    if kind_key == KIND {
        format!("{DM_EVENT_PREFIX}{external}")
    } else {
        external.to_owned()
    }
}

/// Whether stored event payload `payload` is a TikTok direct message's (see the module docs).
pub fn is_dm(payload: &Value) -> bool {
    payload["surface"] == SURFACE
}

/// The page a shared post's link names, as a message keeps it: `https://www.tiktok.com/` and a
/// path of letters, digits and `-._~/`, without its query or fragment, at most [`MAX_POST_LINK`]
/// bytes; `None` for any other address, which is never kept. TikTok's `embed_url` is such a page
/// (`https://www.tiktok.com/player/v1/<id>?...`).
pub fn post_link(address: &str) -> Option<String> {
    let rest = address.trim().strip_prefix("https://www.tiktok.com/")?;
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = &rest[..end];
    if path.is_empty()
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~/".contains(&b))
    {
        return None;
    }
    let link = format!("https://www.tiktok.com/{path}");
    (link.len() <= MAX_POST_LINK).then_some(link)
}

/// The text a stored TikTok direct message reads as (see the module docs); `None` once its sender
/// was erased (`consumer::masked_by_erasure`) or for a text without words.
pub fn body(payload: &Value) -> Option<String> {
    use super::consumer::{
        IMAGE_MARKER, SHARED_POST_MARKER, STICKER_MARKER, UNSUPPORTED_MARKER, VIDEO_MARKER,
    };
    if super::consumer::masked_by_erasure(payload) {
        return None;
    }
    let body = match payload["type"].as_str().unwrap_or_default() {
        "TEXT" => payload["text"].as_str().map(str::to_owned),
        "IMAGE" => Some(IMAGE_MARKER.to_owned()),
        "VIDEO" => Some(VIDEO_MARKER.to_owned()),
        "STICKER" | "EMOJI" => Some(STICKER_MARKER.to_owned()),
        "SHARE_POST" => {
            let marker = format!("{SHARED_POST_MARKER}]");
            Some(match payload["link"].as_str().and_then(post_link) {
                Some(link) => format!("{marker}\n{link}"),
                None => marker,
            })
        }
        _ => Some(UNSUPPORTED_MARKER.to_owned()),
    };
    body.filter(|b| !b.trim().is_empty())
}

/// The files a stored TikTok direct message carries: its image, or its video, at position 0,
/// found by its event (the download call takes the conversation, the message and the media id
/// together, read from the event when it is fetched). None once its sender was erased, nor for a
/// media id that cannot be one.
pub(crate) fn files(payload: &Value) -> Vec<InboundFile> {
    if super::consumer::masked_by_erasure(payload) || !is_dm(payload) {
        return Vec::new();
    }
    let (kind, key) = match payload["type"].as_str() {
        Some("IMAGE") => (MediaKind::Image, "image"),
        Some("VIDEO") => (MediaKind::Video, "video"),
        _ => return Vec::new(),
    };
    if !payload[key]["media_id"].as_str().is_some_and(id_ok) {
        return Vec::new();
    }
    vec![InboundFile {
        kind,
        position: 0,
        media_id: None,
        declared_mime: OCTET_STREAM.to_owned(),
        filename: String::new(),
    }]
}

/// The file at position 0 of TikTok message `external` as its stored event `payload` names it,
/// for `MessagingSender::fetch_conversation_media`; `None` when the event no longer names it
/// (masked by an erasure, or of another kind than `kind`).
pub(crate) fn conversation_media(
    payload: &Value,
    external: &str,
    kind: MediaKind,
) -> Option<crate::ports::connectors::ConversationMedia> {
    if super::consumer::masked_by_erasure(payload) || !is_dm(payload) {
        return None;
    }
    let key = match kind {
        MediaKind::Image => "image",
        MediaKind::Video => "video",
        MediaKind::Audio | MediaKind::Document => return None,
    };
    let media_id = payload[key]["media_id"].as_str().filter(|id| id_ok(id))?;
    let conversation = payload["tiktok_conversation"]
        .as_str()
        .filter(|id| id_ok(id))?;
    Some(crate::ports::connectors::ConversationMedia {
        conversation_id: conversation.to_owned(),
        message_id: external.to_owned(),
        media_id: media_id.to_owned(),
        kind,
    })
}

/// What the latest stored TikTok event of conversation `c` says: TikTok's conversation id and
/// whether it takes images (`None` when TikTok could not be asked). `None` when none of its
/// latest messages has a stored, unmasked event naming the conversation.
async fn latest(
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<Option<(String, Option<bool>)>, AppError> {
    let messages = r.messages().recent(c.id, 50).await?;
    for m in messages.iter().rev() {
        let Some(external) = m.external_id.as_deref() else {
            continue;
        };
        let Some(event) = r
            .inbound_events()
            .find_external(Provider::Tiktok, &format!("{DM_EVENT_PREFIX}{external}"))
            .await?
        else {
            continue;
        };
        if super::consumer::masked_by_erasure(&event.payload) || !is_dm(&event.payload) {
            continue;
        }
        let Some(conversation) = event.payload["tiktok_conversation"]
            .as_str()
            .filter(|id| id_ok(id))
        else {
            continue;
        };
        return Ok(Some((
            conversation.to_owned(),
            event.payload["image_send"].as_bool(),
        )));
    }
    Ok(None)
}

/// Where a reply in TikTok conversation `c` goes: TikTok's conversation id, as the latest stored
/// event of its messages names it; `VALIDATION` `reply_recipient_unavailable` when none does (no
/// message of the customer's was read, or the person was erased).
pub(crate) async fn recipient(
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<String, AppError> {
    latest(r, c).await?.map(|(id, _)| id).ok_or_else(|| {
        AppError::validation(
            "reply recipient cannot be determined",
            json!({"reason": "reply_recipient_unavailable"}),
        )
    })
}

/// Whether TikTok refuses images in conversation `c`, as it answered when its latest messages
/// were read: `true` only when it said so; unknown is not a refusal (the adapter asks again before
/// it uploads).
pub(crate) async fn media_refused(
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<bool, AppError> {
    Ok(matches!(latest(r, c).await?, Some((_, Some(false)))))
}

/// Whether stored event payload `payload` is one of TikTok's own automatic messages (a welcome
/// message, an automatic reply: its `auto_message_type`), which no person of the business wrote.
/// `false` for any other event, of any provider.
pub(crate) fn is_automatic(payload: &Value) -> bool {
    is_dm(payload)
        && payload["auto_message_type"]
            .as_str()
            .is_some_and(|t| !t.is_empty())
}

/// Which of `messages` (of a conversation of kind `kind_key`) TikTok wrote on the business's
/// behalf: its automatic messages (a welcome message, an automatic reply: `auto_message_type`, as
/// their stored events say), which no person of the business wrote. None for another kind.
pub(crate) async fn automatic(
    r: &mut dyn TenantRepos,
    kind_key: &str,
    messages: &[Message],
) -> Result<Vec<MessageId>, AppError> {
    let mut out = Vec::new();
    if kind_key != KIND {
        return Ok(out);
    }
    for m in messages {
        if m.direction != Direction::Outbound || m.author != Author::System {
            continue;
        }
        let Some(external) = m.external_id.as_deref() else {
            continue;
        };
        let Some(event) = r
            .inbound_events()
            .find_external(Provider::Tiktok, &format!("{DM_EVENT_PREFIX}{external}"))
            .await?
        else {
            continue;
        };
        if is_automatic(&event.payload) {
            out.push(m.id);
        }
    }
    Ok(out)
}

/// `FORBIDDEN` with `reason`, as a send fence refuses.
fn refused(reason: &str) -> AppError {
    AppError {
        code: ErrorCode::Forbidden,
        message: reason.to_owned(),
        details: json!({"reason": reason}),
    }
}

/// Why TikTok's limits refuse `adding` more messages now, by the time of the customer's last
/// message (`last`) and those of the messages the business sent or will send since (`sent`):
/// none from the customer (`tiktok_no_customer_message`), or more than [`MAX_IN_WINDOW`] within
/// [`WINDOW`] of their last one, or more than [`MAX_AFTER_WINDOW`] after it
/// (`tiktok_message_limit`); `None` when they may go.
pub fn limit_refusal(
    last: Option<OffsetDateTime>,
    sent: &[OffsetDateTime],
    now: OffsetDateTime,
    adding: usize,
) -> Option<&'static str> {
    let Some(last) = last else {
        return Some("tiktok_no_customer_message");
    };
    let since = |from: OffsetDateTime| sent.iter().filter(|at| **at > from).count();
    let allowed = if now - last <= WINDOW {
        since(last) + adding <= MAX_IN_WINDOW
    } else {
        since(last + WINDOW) + adding <= MAX_AFTER_WINDOW
    };
    (!allowed).then_some("tiktok_message_limit")
}

/// Whether `adding` more messages may be sent now in TikTok conversation `c` ([`limit_refusal`]):
/// every message the business sent or will send since the customer's last one counts (queued,
/// going, sent, uncertain), whoever wrote it; not one refused or failed, nor one held for approval
/// (an automatic reply's draft counts once approved). At a claim or an approval, `claimed` is the
/// message going, never counted against itself; a message still queued behind it (written after
/// it) is not counted either, being checked at its own claim, while one sent or going counts
/// whenever it was written. `FORBIDDEN` with the refusal's reason otherwise.
pub(crate) async fn window(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    now: OffsetDateTime,
    claimed: Option<MessageId>,
    adding: usize,
) -> Result<(), AppError> {
    let mut sent = Vec::new();
    if c.last_inbound_at.is_some() {
        let recent = r.messages().recent(c.id, 200).await?;
        let claimed_at = match claimed {
            Some(id) => match recent.iter().find(|m| m.id == id) {
                Some(m) => Some(m.at),
                None => r.messages().get(id).await?.map(|m| m.at),
            },
            None => None,
        };
        for m in recent {
            if m.direction != Direction::Outbound
                || Some(m.id) == claimed
                || matches!(m.status, MsgStatus::Failed | MsgStatus::Refused { .. })
            {
                continue;
            }
            if m.status == MsgStatus::Queued {
                let state = r.outbox().for_message(m.id).await?.map(|row| row.state);
                match state.as_deref() {
                    Some("held") => continue,
                    Some("sending") => {}
                    _ if claimed_at.is_some_and(|at| m.at > at) => continue,
                    _ => {}
                }
            }
            sent.push(m.at);
        }
    }
    match limit_refusal(c.last_inbound_at, &sent, now, adding) {
        Some(reason) => Err(refused(reason)),
        None => Ok(()),
    }
}

/// The capability `id` of workspace `ws` and its opened credential, when it is a live
/// `tiktok_dm` capability with sealed credentials; `None` otherwise.
async fn live(
    deps: &Deps,
    ws: WorkspaceId,
    id: CapabilityId,
) -> Result<Option<(Capability, jt_connector::Credential)>, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let Some(cap) = r.capabilities().find(id).await? else {
        return Ok(None);
    };
    if cap.kind_key != KIND || cap.status == StoredStatus::Retired {
        return Ok(None);
    }
    let Some(sealed) = r.capabilities().read_sealed(id).await? else {
        return Ok(None);
    };
    let credential = open_credential(deps, ws, &sealed)?;
    Ok(Some((cap, credential)))
}

/// Why a read-back could not be done.
#[derive(Debug)]
pub enum ReadFailure {
    /// The database or the store.
    App(AppError),
    /// TikTok refused or could not be reached.
    Provider(ConnectorError),
}

impl From<AppError> for ReadFailure {
    fn from(e: AppError) -> Self {
        ReadFailure::App(e)
    }
}

/// What TikTok said of images in a conversation (`IMAGE_SEND`), and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ImageAnswer {
    allowed: bool,
    at: OffsetDateTime,
}

/// What stored event payload `payload` says TikTok last answered on images, when it says.
fn image_answer(payload: &Value) -> Option<ImageAnswer> {
    let allowed = payload["image_send"].as_bool()?;
    let at = OffsetDateTime::parse(payload["image_send_at"].as_str()?, &Rfc3339).ok()?;
    Some(ImageAnswer { allowed, at })
}

/// Writes `answer` into draft `draft`'s payload.
fn stamp(draft: &mut InboundEventDraft, answer: ImageAnswer) {
    if let Value::Object(p) = &mut draft.payload {
        p.insert("image_send".to_owned(), json!(answer.allowed));
        if let Ok(at) = answer.at.format(&Rfc3339) {
            p.insert("image_send_at".to_owned(), json!(at));
        }
    }
}

/// Of `drafts` (oldest first): whether any is not stored yet, and the latest answer on images
/// the stored ones carry.
async fn stored_answer(
    r: &mut dyn TenantRepos,
    drafts: &[InboundEventDraft],
) -> Result<(bool, Option<ImageAnswer>), AppError> {
    let mut fresh = false;
    let mut known: Option<ImageAnswer> = None;
    for draft in drafts.iter().rev() {
        match r
            .inbound_events()
            .find_external(Provider::Tiktok, &draft.external_id)
            .await?
        {
            None => fresh = true,
            Some(event) => {
                if let Some(answer) = image_answer(&event.payload)
                    && known.is_none_or(|k| answer.at > k.at)
                {
                    known = Some(answer);
                }
            }
        }
    }
    Ok((fresh, known))
}

/// Messages of TikTok's answers left out as another's ([`foreign_messages`]).
static FOREIGN: AtomicU64 = AtomicU64::new(0);
/// When the last warning about them was written (Unix seconds by the deps' clock).
static LAST_FOREIGN_WARNING: AtomicI64 = AtomicI64::new(i64::MIN);

/// The messages TikTok's answers named that were left out since the process started: written
/// neither by nor to the account read, or naming another conversation than the one asked for
/// (process metrics, never stored).
pub fn foreign_messages() -> u64 {
    FOREIGN.load(Ordering::Relaxed)
}

/// Whether a warning guarded by `last` may be written at `now` (Unix seconds): one a minute.
fn may_warn(last: &AtomicI64, now: i64) -> bool {
    let before = last.load(Ordering::Relaxed);
    now.saturating_sub(before) >= WARNING_EVERY_S
        && last
            .compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
}

/// Reads conversation `conversation_id` of capability `capability` (workspace `ws`) back from
/// TikTok with the account's own token and stores what it finds (see the module docs): the
/// provider is asked with no transaction open, then each message is stored once, a new one
/// carrying what TikTok last said of images there (asked again only when no stored message
/// carries an answer younger than [`IMAGE_ANSWER_TTL`]). Answers what became of each message;
/// nothing when the capability is not a live `tiktok_dm` one or no reader is wired. Messages TikTok
/// gave of another conversation, or of neither side, are counted ([`foreign_messages`]) and
/// warned of once a minute, never stored.
pub async fn read_back(
    deps: &Deps,
    ws: WorkspaceId,
    capability: CapabilityId,
    conversation_id: &str,
) -> Result<Vec<Delivery>, ReadFailure> {
    if !id_ok(conversation_id) {
        return Ok(Vec::new());
    }
    let Some(reader) = deps.connectors.chat_reader(Provider::Tiktok) else {
        return Ok(Vec::new());
    };
    let Some((cap, credential)) = live(deps, ws, capability).await? else {
        return Ok(Vec::new());
    };
    let public = adapter_public(&cap);
    let read = reader
        .read_conversation(&credential, &public, conversation_id)
        .await
        .map_err(ReadFailure::Provider)?;
    let now = deps.clock.now();
    if read.foreign > 0 {
        FOREIGN.fetch_add(read.foreign as u64, Ordering::Relaxed);
        if may_warn(&LAST_FOREIGN_WARNING, now.unix_timestamp()) {
            tracing::warn!(
                provider = "tiktok",
                workspace_id = %ws,
                foreign = foreign_messages(),
                "TikTok named messages of another conversation, or of neither side, in a \
                 conversation read back: left out (one warning a minute)"
            );
        }
    }
    let mut drafts = read.drafts;
    // Stored in the order they were written, a microsecond apart: the consumer files events by
    // their time of receipt, so the customer's first message makes the person before the
    // business's answer to it is filed. Two reads of the same messages take their locks in this
    // same order.
    drafts.sort_by(|a, b| (a.occurred_at, &a.external_id).cmp(&(b.occurred_at, &b.external_id)));
    let (fresh, known) = {
        let mut repos = deps.uow.tenant(ws).await?;
        stored_answer(repos.as_mut(), &drafts).await?
    };
    let answer = match known {
        Some(known) if now - known.at < IMAGE_ANSWER_TTL => Some(known),
        _ if !fresh => known,
        _ => match reader
            .images_allowed(&credential, &public, conversation_id)
            .await
        {
            Ok(allowed) => Some(ImageAnswer { allowed, at: now }),
            Err(e) => {
                tracing::debug!(
                    provider = "tiktok",
                    workspace_id = %ws,
                    error_kind = e.kind(),
                    "TikTok's image capability of a conversation is unknown"
                );
                known
            }
        },
    };
    drop(credential);
    if let Some(answer) = answer {
        for draft in &mut drafts {
            stamp(draft, answer);
        }
    }
    let mut repos = deps.uow.tenant(ws).await?;
    let mut out = Vec::with_capacity(drafts.len());
    for (i, draft) in (0i64..).zip(drafts) {
        out.extend(
            webhook::store_polled(
                deps,
                repos.as_mut(),
                ws,
                Provider::Tiktok,
                Some(capability),
                vec![draft],
                now + Duration::microseconds(i),
            )
            .await?,
        );
    }
    repos.commit().await?;
    Ok(out)
}

/// The read-backs waiting or running in this process, by capability and conversation: a second
/// hint for one already there joins it (the read finds its messages).
static IN_FLIGHT: Mutex<BTreeSet<(CapabilityId, String)>> = Mutex::new(BTreeSet::new());

/// The places of the read-backs that run at once ([`READ_BACK_CONCURRENCY`]); the others wait.
static RUNNING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(READ_BACK_CONCURRENCY);

/// Each capability's read-backs started by hints in the current minute: the minute (Unix
/// seconds over 60) and how many were asked for ([`MAX_HINT_READS_PER_MINUTE`]).
static HINT_READS: Mutex<BTreeMap<CapabilityId, (i64, u32)>> = Mutex::new(BTreeMap::new());

/// The most capabilities [`HINT_READS`] keeps before it forgets those of past minutes.
const MAX_HINT_BUDGETS: usize = 4096;

/// When the last warning about a full read-back queue was written.
static LAST_QUEUE_WARNING: AtomicI64 = AtomicI64::new(i64::MIN);

/// What became of a webhook's hint ([`spawn_read_back`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    /// Its conversation is read back in a task of its own.
    Reading,
    /// A read of the same conversation is waiting or running already: it finds the messages.
    Joined,
    /// Dropped: the capability's hints asked for [`MAX_HINT_READS_PER_MINUTE`] read-backs this
    /// minute already (the poll reads the conversation).
    Throttled,
    /// Dropped: [`MAX_PENDING_READS`] read-backs are waiting or running (the poll reads it).
    QueueFull,
}

/// Takes a place for a read-back of `key`: `Reading` when none for it is waiting or running and
/// fewer than [`MAX_PENDING_READS`] are.
fn take(key: &(CapabilityId, String)) -> Hint {
    let mut in_flight = IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
    if in_flight.contains(key) {
        return Hint::Joined;
    }
    if in_flight.len() >= MAX_PENDING_READS {
        return Hint::QueueFull;
    }
    in_flight.insert(key.clone());
    Hint::Reading
}

/// Gives back the place [`take`] took for `key`.
fn give_back(key: &(CapabilityId, String)) {
    IN_FLIGHT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(key);
}

/// Spends one of capability `capability`'s hint read-backs of minute `minute`: `Err(first)` past
/// [`MAX_HINT_READS_PER_MINUTE`], `first` when it is the first refused that minute.
fn spend(capability: CapabilityId, minute: i64) -> Result<(), bool> {
    let mut budgets = HINT_READS.lock().unwrap_or_else(|e| e.into_inner());
    if budgets.len() >= MAX_HINT_BUDGETS && !budgets.contains_key(&capability) {
        budgets.retain(|_, (m, _)| *m == minute);
    }
    let budget = budgets.entry(capability).or_insert((minute, 0));
    if budget.0 != minute {
        *budget = (minute, 0);
    }
    if budget.1 < MAX_HINT_READS_PER_MINUTE {
        budget.1 += 1;
        return Ok(());
    }
    let first = budget.1 == MAX_HINT_READS_PER_MINUTE;
    budget.1 = budget.1.saturating_add(1);
    Err(first)
}

/// Reads `read` back ([`read_back`]) in a task of its own, so that TikTok's delivery is answered
/// first: at most [`READ_BACK_CONCURRENCY`] at once, the others waiting their turn. Not started
/// when a read of that conversation is waiting or running already ([`Hint::Joined`]), when the
/// capability's hints asked for [`MAX_HINT_READS_PER_MINUTE`] reads this minute
/// ([`Hint::Throttled`], a warning naming the workspace and the capability at most once a minute
/// each), or when [`MAX_PENDING_READS`] are waiting or running ([`Hint::QueueFull`], a warning at
/// most once a minute); the poll reads what a dropped hint named. A read that fails is logged with
/// the workspace and the error's kind or code, never an id.
pub fn spawn_read_back(deps: Arc<Deps>, read: webhook::TiktokDmRead) -> Hint {
    let key = (read.capability_id, read.conversation_id.clone());
    let now = deps.clock.now().unix_timestamp();
    match take(&key) {
        Hint::Reading => {}
        Hint::QueueFull => {
            if may_warn(&LAST_QUEUE_WARNING, now) {
                tracing::warn!(
                    provider = "tiktok",
                    workspace_id = %read.workspace_id,
                    pending = MAX_PENDING_READS,
                    "direct message read-backs are full: a webhook's hint was dropped, the poll \
                     reads its conversation (one warning a minute)"
                );
            }
            return Hint::QueueFull;
        }
        other => return other,
    }
    if let Err(first) = spend(read.capability_id, now.div_euclid(60)) {
        give_back(&key);
        if first {
            tracing::warn!(
                provider = "tiktok",
                workspace_id = %read.workspace_id,
                capability_id = %read.capability_id,
                per_minute = MAX_HINT_READS_PER_MINUTE,
                "a TikTok account's webhook hints asked for more read-backs than a minute allows: \
                 the others are dropped this minute, the poll reads their conversations"
            );
        }
        return Hint::Throttled;
    }
    tokio::spawn(async move {
        let outcome = match RUNNING.acquire().await {
            Ok(_permit) => {
                read_back(
                    &deps,
                    read.workspace_id,
                    read.capability_id,
                    &read.conversation_id,
                )
                .await
            }
            Err(_) => Ok(Vec::new()),
        };
        give_back(&key);
        match outcome {
            Ok(stored) => tracing::debug!(
                provider = "tiktok",
                workspace_id = %read.workspace_id,
                stored = stored
                    .iter()
                    .filter(|d| matches!(d, Delivery::Stored(_)))
                    .count(),
                "a TikTok conversation a webhook named was read back"
            ),
            Err(ReadFailure::Provider(e)) => tracing::warn!(
                provider = "tiktok",
                workspace_id = %read.workspace_id,
                error_kind = e.kind(),
                "a TikTok conversation a webhook named could not be read back; the poll reads it"
            ),
            Err(ReadFailure::App(e)) => tracing::warn!(
                provider = "tiktok",
                workspace_id = %read.workspace_id,
                code = e.code.as_str(),
                "a TikTok conversation a webhook named could not be stored; the poll reads it"
            ),
        }
    });
    Hint::Reading
}

/// The conversations each capability's poll read in this process, and TikTok's time of their
/// last change then: one not changed since is not read again.
static LAST_READ: Mutex<BTreeMap<(CapabilityId, String), OffsetDateTime>> =
    Mutex::new(BTreeMap::new());

/// The time of the newest message stored of each TikTok conversation of capability `capability`
/// (workspace `ws`), among the workspace's [`MAX_EVENT_PAGE`] newest TikTok events; a
/// conversation masked by an erasure is not among them.
async fn newest_stored(
    deps: &Deps,
    ws: WorkspaceId,
    capability: CapabilityId,
) -> Result<BTreeMap<String, OffsetDateTime>, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let events = r
        .inbound_events()
        .list(EventQuery {
            pending_only: false,
            unprocessed: false,
            provider: Some(Provider::Tiktok),
            kind: None,
            order: EventOrder::NewestFirst { before: None },
            limit: MAX_EVENT_PAGE,
        })
        .await?;
    let mut out: BTreeMap<String, OffsetDateTime> = BTreeMap::new();
    for e in events {
        if e.capability_id != Some(capability)
            || !is_dm(&e.payload)
            || super::consumer::masked_by_erasure(&e.payload)
        {
            continue;
        }
        let Some(conversation) = e.payload["tiktok_conversation"]
            .as_str()
            .filter(|id| id_ok(id))
        else {
            continue;
        };
        let Some(at) = e.payload["occurred_at"]
            .as_str()
            .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok())
        else {
            continue;
        };
        let newest = out.entry(conversation.to_owned()).or_insert(at);
        if at > *newest {
            *newest = at;
        }
    }
    Ok(out)
}

/// Of `pending` (the conversations to read), those one run reads: all of them up to
/// [`MAX_POLLED_CONVERSATIONS`]; past it, half the newest and half the oldest, so neither a burst
/// of new conversations nor a backlog of older ones keeps the other waiting.
fn pick(mut pending: Vec<ChatConversation>) -> Vec<ChatConversation> {
    pending.sort_by_key(|c| Reverse(c.updated_at));
    if pending.len() <= MAX_POLLED_CONVERSATIONS {
        return pending;
    }
    let newest = MAX_POLLED_CONVERSATIONS / 2;
    let oldest = pending.split_off(pending.len() - (MAX_POLLED_CONVERSATIONS - newest));
    pending.truncate(newest);
    pending.extend(oldest);
    pending
}

/// Polls capability `capability` of workspace `ws` (see the module docs): of the conversations
/// TikTok lists as active within [`POLL_WINDOW`] of `now`, those that changed since they were
/// last read (TikTok's time of their last change after both the newest message stored of them
/// and the change this process last read them at), at most [`MAX_POLLED_CONVERSATIONS`] a run
/// (half the newest, half the oldest), each read back ([`read_back`]) and its messages stored once. A conversation left
/// for a later run is read then: those read are not read again until they change, so a backlog
/// is worked through [`MAX_POLLED_CONVERSATIONS`] a run. Adds to `report`: `touched` the
/// conversations read, `changed` the messages newly stored, `skipped` the conversations not
/// changed since and the messages already there, `failed` the conversations (or the listing)
/// that could not be read.
pub async fn poll_capability(
    deps: &Deps,
    ws: WorkspaceId,
    capability: CapabilityId,
    now: OffsetDateTime,
    report: &mut JobReport,
) {
    let Some(reader) = deps.connectors.chat_reader(Provider::Tiktok) else {
        return;
    };
    let since = now - POLL_WINDOW;
    let listed = async {
        let Some((cap, credential)) = live(deps, ws, capability).await? else {
            return Ok::<_, ReadFailure>(Vec::new());
        };
        reader
            .recent_conversations(
                &credential,
                &adapter_public(&cap),
                since,
                MAX_LISTED_CONVERSATIONS,
            )
            .await
            .map_err(ReadFailure::Provider)
    }
    .await;
    let conversations = match listed {
        Ok(conversations) => conversations,
        Err(e) => {
            report.failed += 1;
            warn_poll(ws, &e);
            return;
        }
    };
    let stored = match newest_stored(deps, ws, capability).await {
        Ok(stored) => stored,
        Err(e) => {
            report.failed += 1;
            warn_poll(ws, &ReadFailure::App(e));
            return;
        }
    };
    let pending: Vec<ChatConversation> = {
        let mut last_read = LAST_READ.lock().unwrap_or_else(|e| e.into_inner());
        last_read.retain(|_, at| *at >= since);
        conversations
            .into_iter()
            .filter(|c| c.updated_at >= since)
            .filter(|c| {
                let read = stored.get(&c.id).is_some_and(|at| c.updated_at <= *at)
                    || last_read
                        .get(&(capability, c.id.clone()))
                        .is_some_and(|at| c.updated_at <= *at);
                if read {
                    report.skipped += 1;
                }
                !read
            })
            .collect()
    };
    for conversation in pick(pending) {
        report.touched += 1;
        match read_back(deps, ws, capability, &conversation.id).await {
            Ok(stored) => {
                LAST_READ
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert((capability, conversation.id), conversation.updated_at);
                for delivery in stored {
                    match delivery {
                        Delivery::Stored(_) => report.changed += 1,
                        _ => report.skipped += 1,
                    }
                }
            }
            Err(e) => {
                report.failed += 1;
                warn_poll(ws, &e);
            }
        }
    }
}

/// Logs a poll step that failed: the workspace and the error's kind or code, never an id.
fn warn_poll(ws: WorkspaceId, e: &ReadFailure) {
    match e {
        ReadFailure::Provider(e) => tracing::warn!(
            job = "tiktok_dm_poll",
            workspace_id = %ws,
            error_kind = e.kind(),
            "a TikTok poll step failed"
        ),
        ReadFailure::App(e) => tracing::warn!(
            job = "tiktok_dm_poll",
            workspace_id = %ws,
            code = e.code.as_str(),
            "a TikTok poll step failed"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_post_keeps_only_a_tiktok_page() {
        assert_eq!(
            post_link(
                "https://www.tiktok.com/player/v1/1234567891234567891?music_info=1&utm_source=dm"
            )
            .as_deref(),
            Some("https://www.tiktok.com/player/v1/1234567891234567891")
        );
        for no in [
            "http://www.tiktok.com/player/v1/1",
            "https://tiktok.com/player/v1/1",
            "https://www.tiktok.com.evil.example/x",
            "https://www.tiktok.com/",
            "https://www.tiktok.com/a b",
            "https://www.tiktok.com/a%2F",
            "",
        ] {
            assert_eq!(post_link(no), None, "{no}");
        }
    }

    #[test]
    fn every_tiktok_message_type_reads_as_its_marker() {
        let p = |t: &str, extra: Value| {
            let mut v = json!({"surface": "tiktok_dm", "type": t});
            if let (Value::Object(v), Value::Object(e)) = (&mut v, extra) {
                v.extend(e);
            }
            v
        };
        assert_eq!(
            body(&p("TEXT", json!({"text": "Merhaba"}))).as_deref(),
            Some("Merhaba")
        );
        assert_eq!(body(&p("TEXT", json!({"text": "  "}))), None);
        assert_eq!(body(&p("IMAGE", json!({}))).as_deref(), Some("[image]"));
        assert_eq!(body(&p("VIDEO", json!({}))).as_deref(), Some("[video]"));
        assert_eq!(body(&p("STICKER", json!({}))).as_deref(), Some("[sticker]"));
        assert_eq!(body(&p("EMOJI", json!({}))).as_deref(), Some("[sticker]"));
        assert_eq!(
            body(&p(
                "SHARE_POST",
                json!({"link": "https://www.tiktok.com/player/v1/42"})
            ))
            .as_deref(),
            Some("[shared post]\nhttps://www.tiktok.com/player/v1/42")
        );
        assert_eq!(
            body(&p("SHARE_POST", json!({}))).as_deref(),
            Some("[shared post]")
        );
        for other in ["TEMPLATE", "OTHER", "SOMETHING_NEW", ""] {
            assert_eq!(
                body(&p(other, json!({}))).as_deref(),
                Some("[unsupported]"),
                "{other}"
            );
        }
        // Once masked by an erasure, nothing reads.
        let mut masked = p("TEXT", json!({"text": "x"}));
        masked["erased_identity"] = json!(true);
        assert_eq!(body(&masked), None);
    }

    #[test]
    fn an_image_or_a_video_is_a_file_found_by_its_event() {
        let image = json!({"surface": "tiktok_dm", "type": "IMAGE",
            "image": {"media_id": "v09044g40000abc="}, "tiktok_conversation": "c1"});
        let files = files(&image);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].kind, MediaKind::Image);
        assert_eq!(files[0].media_id, None);
        let video = json!({"surface": "tiktok_dm", "type": "VIDEO",
            "video": {"media_id": "v1"}, "tiktok_conversation": "c1"});
        assert_eq!(super::files(&video)[0].kind, MediaKind::Video);
        for none in [
            json!({"surface": "tiktok_dm", "type": "STICKER"}),
            json!({"surface": "tiktok_dm", "type": "IMAGE", "image": {"media_id": "a b"}}),
            json!({"type": "IMAGE", "image": {"media_id": "v1"}}),
            json!({"surface": "tiktok_dm", "type": "IMAGE", "image": {"media_id": "v1"},
                "person_id": "x"}),
        ] {
            assert!(super::files(&none).is_empty(), "{none}");
        }
        let media = conversation_media(&image, "m1", MediaKind::Image).unwrap();
        assert_eq!(
            (
                media.conversation_id.as_str(),
                media.message_id.as_str(),
                media.media_id.as_str()
            ),
            ("c1", "m1", "v09044g40000abc=")
        );
        assert_eq!(conversation_media(&image, "m1", MediaKind::Video), None);
    }

    /// TikTok's limits (official pages "Messaging limits for Business Messaging API" and "Send a
    /// message to a conversation"): ten messages within 48 hours of the customer's last one, then
    /// three until they write again; nothing to one who never wrote.
    #[test]
    fn tiktoks_messaging_limits_refuse_a_send_outside_them() {
        let now = time::macros::datetime!(2026-12-04 12:00 UTC);
        let last = now - Duration::hours(1);
        let after = |n: usize, from: OffsetDateTime| -> Vec<OffsetDateTime> {
            (1..=n)
                .map(|i| from + Duration::minutes(i as i64))
                .collect()
        };
        assert_eq!(
            limit_refusal(None, &[], now, 1),
            Some("tiktok_no_customer_message")
        );
        assert_eq!(limit_refusal(Some(last), &after(9, last), now, 1), None);
        assert_eq!(
            limit_refusal(Some(last), &after(10, last), now, 1),
            Some("tiktok_message_limit")
        );
        // A file with its text as a message of its own counts two: the ninth and tenth go
        // together, never the tenth and eleventh.
        assert_eq!(limit_refusal(Some(last), &after(8, last), now, 2), None);
        assert_eq!(
            limit_refusal(Some(last), &after(9, last), now, 2),
            Some("tiktok_message_limit")
        );
        // What was sent before the customer's last message does not count.
        assert_eq!(
            limit_refusal(Some(last), &after(10, last - Duration::hours(2)), now, 1),
            None
        );
        // Past the window: three more, counted from its end.
        let old = now - Duration::hours(50);
        assert_eq!(limit_refusal(Some(old), &after(10, old), now, 1), None);
        assert_eq!(
            limit_refusal(Some(old), &after(2, old + WINDOW), now, 1),
            None
        );
        assert_eq!(
            limit_refusal(Some(old), &after(3, old + WINDOW), now, 1),
            Some("tiktok_message_limit")
        );
        assert_eq!(
            limit_refusal(Some(old), &after(2, old + WINDOW), now, 2),
            Some("tiktok_message_limit")
        );
    }

    /// A capability's hints start at most [`MAX_HINT_READS_PER_MINUTE`] read-backs a minute;
    /// the first one refused is the one warned of, and the next minute starts afresh.
    #[test]
    fn a_capabilitys_hints_are_bounded_each_minute() {
        let capability = CapabilityId::new_v7();
        let other = CapabilityId::new_v7();
        for _ in 0..MAX_HINT_READS_PER_MINUTE {
            assert_eq!(spend(capability, 100), Ok(()));
        }
        assert_eq!(spend(capability, 100), Err(true));
        assert_eq!(spend(capability, 100), Err(false));
        // Another account's budget is its own.
        assert_eq!(spend(other, 100), Ok(()));
        assert_eq!(spend(capability, 101), Ok(()));
    }

    /// Past the cap, half the newest and half the oldest conversations to read are read.
    #[test]
    fn a_poll_past_its_cap_reads_the_newest_and_the_oldest() {
        let now = time::macros::datetime!(2026-12-04 12:00 UTC);
        let pending: Vec<ChatConversation> = (0..25)
            .map(|i| ChatConversation {
                id: format!("c{i}"),
                updated_at: now - Duration::minutes(i),
            })
            .collect();
        let picked: Vec<String> = pick(pending).into_iter().map(|c| c.id).collect();
        assert_eq!(
            picked,
            [
                "c0", "c1", "c2", "c3", "c4", "c20", "c21", "c22", "c23", "c24"
            ]
        );
        let few = vec![ChatConversation {
            id: "c".into(),
            updated_at: now,
        }];
        assert_eq!(pick(few).len(), 1);
    }

    #[test]
    fn a_tiktok_id_is_bounded_and_plain() {
        assert!(id_ok("a1AbcBdeCfghDijkEF2b3+lmGn=="));
        assert!(!id_ok(""));
        assert!(!id_ok("a b"));
        assert!(!id_ok(&"a".repeat(MAX_ID_BYTES + 1)));
        assert!(!id_ok("https://x"));
    }
}

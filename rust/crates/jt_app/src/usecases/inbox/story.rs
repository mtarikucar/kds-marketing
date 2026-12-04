//! Looking at the story a message is about (`inbox.message_story`, for the panel): an Instagram
//! customer's story that mentioned the business (`[story mention]`), the business's story a
//! customer replied to (`[story reply]`), or a story shared in the chat, the business's own from
//! its Instagram app or one a customer shared (`[shared story]`).
//!
//! Meta lets no one store or cache a story's media, lets the address be kept, and asks for a
//! placeholder once the story no longer renders (deleted, or past its 24 hours). So a story is
//! never fetched by the media job and never kept: when a person who may read the conversation
//! asks to see it, its address is read from the message's stored inbound event
//! (`attachments[].payload.url` of a `story_mention` or an `ig_story`, `reply_to.story.url` of a
//! reply), the
//! provider's adapter reads it in memory (`MessagingSender::fetch_story`: on Meta's media hosts
//! only, over HTTPS, with no token, no redirect and no fresh address asked for, at most
//! [`MAX_STORY_BYTES`]), and the bytes go to that person alone, with the type their bytes are (an
//! image or a video), never written to the file store or cached. Each opening writes
//! `inbox.story.opened`. A story that is no longer there to see (the address no longer serves
//! it, the event was masked by an erasure or a deletion, the bytes are neither an image nor a
//! video) is `CONFLICT` `story_unavailable`. At most [`MAX_CONCURRENT_STORIES`] stories are read
//! at once in the process; a look beyond them is `UPSTREAM_UNAVAILABLE` `story_busy`.
//!
//! An agent over MCP is never shown a story. The automatic replies' model is shown a story a
//! customer replied to or one shared in the chat, read the same way ([`story_address`],
//! `MessagingSender::fetch_story`) in memory for one answer and never kept (`autoreply`).
//!
//! No log line, ledger entry or error names an address or a story's bytes: codes only.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration as StdDuration;

use jt_connector::Provider;
use jt_inbox::{Direction, MessageId};
use jt_tenancy::Permission;
use serde_json::{Value, json};

use super::consumer::{
    SHARED_STORY_MARKER, STORY_MENTION_MARKER, STORY_REPLY_MARKER, masked_by_erasure,
};
use super::media::{MAX_CHAT_IMAGE_BYTES, MAX_VIDEO_BYTES, video_type};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::reply_model::ImageType;
use crate::usecases::Deps;
use crate::usecases::connector::adapter_public;

/// The most bytes of a story read: a video's limit (an image's is lower,
/// [`MAX_CHAT_IMAGE_BYTES`]).
pub const MAX_STORY_BYTES: u64 = MAX_VIDEO_BYTES;
/// How long reading a story may take.
pub const STORY_TIMEOUT: StdDuration = StdDuration::from_secs(20);
/// The most stories this process reads at once (each up to [`MAX_STORY_BYTES`] in memory); a
/// look asked for beyond them is `UPSTREAM_UNAVAILABLE` `story_busy`, to be tried again shortly.
pub const MAX_CONCURRENT_STORIES: usize = 4;
/// How many stories this process is reading now.
static READING: AtomicUsize = AtomicUsize::new(0);

/// A place among the [`MAX_CONCURRENT_STORIES`] stories read at once, given back when dropped.
pub(crate) struct StoryPermit(());

impl StoryPermit {
    /// A place, when one is free.
    pub(crate) fn try_take() -> Option<StoryPermit> {
        READING
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_CONCURRENT_STORIES).then_some(n + 1)
            })
            .ok()
            .map(|_| StoryPermit(()))
    }
}

impl Drop for StoryPermit {
    fn drop(&mut self) {
        READING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `UPSTREAM_UNAVAILABLE` `story_busy`: too many stories are being read now; try again shortly.
fn busy() -> AppError {
    AppError {
        code: ErrorCode::UpstreamUnavailable,
        message: "too many stories are being read; try again shortly".into(),
        details: json!({ "reason": "story_busy", "retryable": true }),
    }
}

/// The conversation kinds whose messages may be about a story.
const STORY_KINDS: [&str; 2] = ["instagram_dm", "messenger"];

/// A story read for one person: its bytes and the type they are.
pub struct Story {
    /// `image/jpeg`, `image/png`, `image/webp`, `image/gif`, or a video type
    /// (`media::video_type`).
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Story {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Story")
            .field("mime", &self.mime)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// `CONFLICT` `story_unavailable`: the story is no longer there to see.
fn unavailable() -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "the story is no longer available".into(),
        details: json!({ "reason": "story_unavailable" }),
    }
}

/// Which story a message is about, by its marker: `mention`, `reply` or `shared`; `None` for any
/// other.
fn story_kind(body: &str) -> Option<&'static str> {
    let first = body.split('\n').next().unwrap_or_default().trim_end();
    if first == STORY_MENTION_MARKER {
        Some("mention")
    } else if first == STORY_REPLY_MARKER {
        Some("reply")
    } else if first == SHARED_STORY_MARKER {
        Some("shared")
    } else {
        None
    }
}

/// The address the stored event `payload` of a message about a story names for it: a story
/// mention's first `story_mention` attachment's `payload.url`, a shared story's first `ig_story`
/// attachment's, a reply's `reply_to.story.url`; `None` once the event was masked or when it
/// names none.
pub(crate) fn story_address(payload: &Value) -> Option<String> {
    if masked_by_erasure(payload) {
        return None;
    }
    let message = &payload["messaging"]["message"];
    let mention = message["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["type"] == "story_mention" || a["type"] == "ig_story")
        .and_then(|a| a["payload"]["url"].as_str());
    mention
        .or_else(|| message["reply_to"]["story"]["url"].as_str())
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
}

/// The story message `message` is about, read now for the caller, who may read its conversation
/// (`inbox.work`); see the module docs. Writes `inbox.story.opened`. A message that is not about
/// a story (or not of an Instagram or Messenger conversation) is `NOT_FOUND`.
pub async fn open(deps: &Deps, ctx: &Ctx, message: MessageId) -> Result<Story, AppError> {
    ctx.require(Permission::InboxWork)?;
    let not_found = || AppError::not_found("no such story");
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let found = r.messages().get(message).await?.ok_or_else(not_found)?;
    let conversation = r
        .conversations()
        .get(found.conversation_id)
        .await?
        .ok_or_else(not_found)?;
    if !STORY_KINDS.contains(&conversation.kind_key.as_str()) {
        return Err(not_found());
    }
    let kind = story_kind(&found.body).ok_or_else(not_found)?;
    // Nothing of an erased person's is read again.
    let erased = r.erasure().get(conversation.person_id).await?.is_some();
    let address = match (&found.external_id, erased) {
        (Some(external), false) => r
            .inbound_events()
            .find_external(Provider::Meta, external)
            .await?
            .and_then(|event| story_address(&event.payload)),
        _ => None,
    };
    let capability = r.capabilities().find(conversation.capability_id).await?;
    super::record(
        r.as_mut(),
        ctx,
        "inbox.story.opened",
        "message",
        message,
        json!({
            "message_id": message,
            "story": kind,
            "own": found.direction == Direction::Outbound,
        }),
    )
    .await?;
    r.commit().await?;
    let (Some(address), Some(capability)) = (address, capability) else {
        return Err(unavailable());
    };
    let Some(sender) = deps.connectors.messaging(Provider::Meta) else {
        return Err(unavailable());
    };
    let Some(_permit) = StoryPermit::try_take() else {
        return Err(busy());
    };
    let public = adapter_public(&capability);
    let read = tokio::time::timeout(
        STORY_TIMEOUT,
        sender.fetch_story(&public, &address, MAX_STORY_BYTES as usize),
    )
    .await;
    let media = match read {
        Ok(Ok(Some(media))) => media,
        Ok(Ok(None)) | Ok(Err(_)) | Err(_) => {
            tracing::warn!(workspace_id = %ctx.workspace_id, code = "story_unavailable", "a story could not be read");
            return Err(unavailable());
        }
    };
    let mime = match ImageType::sniff(&media.data) {
        Some(image) if media.data.len() as u64 <= MAX_CHAT_IMAGE_BYTES => image.mime().to_owned(),
        Some(_) => return Err(unavailable()),
        None => video_type(&media.data).ok_or_else(unavailable)?.to_owned(),
    };
    Ok(Story {
        mime,
        bytes: media.data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_few_stories_are_read_at_once() {
        let held: Vec<StoryPermit> = (0..MAX_CONCURRENT_STORIES)
            .map(|_| StoryPermit::try_take().expect("a free place"))
            .collect();
        assert!(StoryPermit::try_take().is_none(), "every place is taken");
        drop(held);
        let again = StoryPermit::try_take();
        assert!(again.is_some(), "places are given back");
        assert_eq!(busy().code, ErrorCode::UpstreamUnavailable);
        assert_eq!(busy().details["reason"], "story_busy");
    }

    #[test]
    fn a_story_is_named_by_its_marker_and_its_event() {
        assert_eq!(story_kind("[story mention]"), Some("mention"));
        assert_eq!(story_kind("[story reply]\nÇok güzel"), Some("reply"));
        assert_eq!(story_kind("[shared story]\nBuna bak"), Some("shared"));
        assert_eq!(story_kind("[image]"), None);
        assert_eq!(story_kind("[story mention] x"), None);
        let shared = json!({"messaging": {"message": {"is_echo": true, "attachments": [
            {"type": "ig_story", "payload": {"url": "https://lookaside.fbsbx.com/shared"}}
        ]}}});
        assert_eq!(
            story_address(&shared).as_deref(),
            Some("https://lookaside.fbsbx.com/shared")
        );
        let mention = json!({"messaging": {"message": {"attachments": [
            {"type": "image", "payload": {"url": "https://lookaside.fbsbx.com/a"}},
            {"type": "story_mention", "payload": {"url": " https://lookaside.fbsbx.com/s "}}
        ]}}});
        assert_eq!(
            story_address(&mention).as_deref(),
            Some("https://lookaside.fbsbx.com/s")
        );
        let reply = json!({"messaging": {"message": {"text": "x", "reply_to": {"story": {"url": "https://x.cdninstagram.com/r", "id": "1"}}}}});
        assert_eq!(
            story_address(&reply).as_deref(),
            Some("https://x.cdninstagram.com/r")
        );
        // A masked event names no story.
        for mark in [
            json!({"erased_identity": true}),
            json!({"unsent": true}),
            json!({"person_id": "p"}),
        ] {
            let mut masked = reply.clone();
            for (k, v) in mark.as_object().unwrap() {
                masked[k] = v.clone();
            }
            assert_eq!(story_address(&masked), None);
        }
        assert_eq!(
            story_address(&json!({"messaging": {"message": {"text": "x"}}})),
            None
        );
    }
}

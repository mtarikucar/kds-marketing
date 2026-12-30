//! Conversation reads, executor handovers and snooze actions shared by both surfaces.
use super::record;
use super::reply_state::{self, Capabilities, ReplyState};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        inbox::{
            ConversationListing, ConversationOrder, ConversationQueue, LatestMessage, OutboxRow,
        },
    },
    usecases::{Deps, invalid},
};
use jt_inbox::{
    Channel, ConvState, Conversation, ConversationId, Direction, Executor, Message, MsgStatus,
    PublicItemId, PublicKind, Visibility, conversation_channel, public_channel_for_kind,
};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

/// What `inbox.conversations.list` takes: a queue (default `ours`), optionally a platform
/// (`super::platforms`: a channel's key or `comments`), an order (default `created`, oldest
/// first; `latest`, newest inbound message first), and the opaque cursor of the page before.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    #[serde(default)]
    pub queue: ConversationQueue,
    /// Only the conversations on this platform; every platform when absent.
    #[serde(default)]
    pub platform: Option<String>,
    /// The page's order.
    #[serde(default)]
    pub order: ConversationOrder,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessagesInput {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    /// The page's order: oldest first (the default, as agents have always read), or `latest`,
    /// newest first, so a long conversation opens on its latest messages and the next pages go
    /// back in time (the panel).
    #[serde(default)]
    pub order: MessageOrder,
}
/// The order of a message page, each with the message's id as the tie-breaker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageOrder {
    /// `(at, id)` ascending.
    #[default]
    Oldest,
    /// `(at, id)` descending.
    Latest,
}
#[derive(Debug, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}
/// A message as the inbox lists it: the stored message and, for an outbound one that failed or
/// whose outcome is unknown, the failure line its send recorded (`kind: provider: reason`,
/// [`crate::usecases::failure`]), else `null`.
///
/// On a public conversation, `item` names the comment the message is (an inbound
/// one) or answers (ours, with its visibility); absent on a direct conversation.
///
/// `attachments` are the files the message carries: an email's (spec
/// 2026-10-30-leads-pool-outreach-design.md §3.15), oldest first, or a chat message's images and
/// documents (`super::media`), each with its index (what `inbox.message_media` opens), its kind,
/// type, size and state, and why it is not there to open; empty for a message without any.
#[derive(Debug, Serialize)]
pub struct MessageView {
    #[serde(flatten)]
    pub message: Message,
    pub failure_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<MessageItem>,
    pub attachments: Vec<super::attachments::AttachmentView>,
    /// An email's own fields: subject, to, cc and the rest; left out for any other message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mail: Option<super::original::MailFields>,
    /// An outbound message the automatic replies wrote (`auto_reply` in its outbox intent),
    /// whoever approved it; left out otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    /// For a reply held for approval, its outbox row: what `approve` and `discard` take; left
    /// out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<uuid::Uuid>,
    /// Whether the conversation moved on since `held` was written: it can only be discarded.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub held_stale: bool,
}

/// The public item a message is or answers.
#[derive(Debug, Serialize)]
pub struct MessageItem {
    pub item_id: PublicItemId,
    pub kind: PublicKind,
    /// The item's answer state key (`awaiting`, `pending`, `answered`, …).
    pub answer_state: &'static str,
    /// For our reply, in front of everyone or privately; `None` for the item's own message.
    pub visibility: Option<Visibility>,
}

/// A conversation as the inbox lists it (spec §6.8): the stored conversation and what its
/// items and replies say, computed (nothing of it is stored). `surface` is `public` for a
/// comment conversation, `relay` for buyer mail relayed by Amazon, else
/// `private`; `owed_items` and `next_deadline` count the owed items of a public one; and
/// `held_replies` the replies waiting for a human. `owner_items` counts the open items the
/// automatic replies left the owner on it while the agent keeps the conversation
/// (`autoreply::keep`); left out when there is none.
#[derive(Debug, Serialize)]
pub struct ConversationView {
    #[serde(flatten)]
    pub conversation: Conversation,
    pub surface: &'static str,
    pub channel: Option<Channel>,
    pub owed_items: u32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_deadline: Option<OffsetDateTime>,
    pub held_replies: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub owner_items: u32,
    /// The conversation's latest message, as a list row previews it (`inbox.conversations.list`
    /// only); left out elsewhere, for a conversation without a message, and for an erased person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<Preview>,
    /// Why a file cannot be sent in the conversation now, when the channel itself says so
    /// (`inbox.conversations.get` only): `tiktok_media_unavailable` when TikTok answered, at the
    /// conversation's latest read, that it takes no image there (`super::tiktok::media_refused`).
    /// Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_refused: Option<&'static str>,
    /// Whether an answer can go now, and what still works when it cannot
    /// ([`super::reply_state`]); left out on a public conversation, answered item by item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyState>,
}

/// The number of characters a preview's text keeps at most, an ellipsis included.
pub const PREVIEW_CHARS: usize = 120;

/// The number of characters a preview's marker title (a document's name, a place's, a reel's
/// title, …) keeps at most, an ellipsis included.
pub const MARKER_TITLE_CHARS: usize = 60;

/// A conversation's latest message as a list row shows it, on one line: who wrote it, when, the
/// marker line it starts with when it is one (`[image]`, `[document: teklif.pdf]`, …, as stored,
/// its title on one line and at most [`MARKER_TITLE_CHARS`] characters; the panel words it), and
/// the person's own words in it (`consumer::written_text`), whitespace collapsed and at most
/// [`PREVIEW_CHARS`] characters. Either ends with an ellipsis when it was shortened, here or by the
/// repo's bounded read of the body.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Preview {
    /// Whether the customer wrote it or the workspace did.
    pub direction: Direction,
    /// When it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The marker line it starts with, its title bounded; left out for a plain message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
    /// The words in it on one line; empty when it has none of its own (a photo without a caption).
    pub text: String,
}

impl Preview {
    /// The preview of `latest`. A first line the bounded read cut inside a titled marker (a
    /// document's name longer than the read) is still that marker, its title shortened.
    pub fn of(latest: &LatestMessage) -> Self {
        let body = latest.body.as_str();
        let (first, rest) = match body.split_once('\n') {
            Some((first, rest)) => (first.trim_end(), Some(rest)),
            None => (body.trim_end(), None),
        };
        // The read stopped inside the first line: it has no end of its own.
        let first_cut = latest.cut && rest.is_none();
        let (marker, words) = if let Some(marker) = super::consumer::marker_of(first) {
            let whole = match rest {
                Some(rest) => format!("{first}\n{rest}"),
                None => first.to_owned(),
            };
            let words = one_line(
                super::consumer::written_text(&whole),
                PREVIEW_CHARS,
                latest.cut,
            );
            (Some(bounded_marker(marker, first, false)), words)
        } else if let Some(marker) =
            super::consumer::titled_marker_start(first).filter(|_| first_cut)
        {
            (Some(bounded_marker(marker, first, true)), String::new())
        } else {
            (None, one_line(body, PREVIEW_CHARS, latest.cut))
        };
        Self {
            direction: latest.direction,
            at: latest.at,
            marker,
            text: words,
        }
    }
}

/// The marker line `first` (of `marker`) with its title on one line and at most
/// [`MARKER_TITLE_CHARS`] characters; `cut` when the read stopped inside the title, which then
/// has no closing bracket and ends with an ellipsis.
fn bounded_marker(marker: &str, first: &str, cut: bool) -> String {
    if marker.ends_with(']') {
        return marker.to_owned();
    }
    let tail = &first[marker.len()..];
    let title = tail.strip_prefix(": ").unwrap_or(tail);
    let title = if cut {
        title
    } else {
        title.strip_suffix(']').unwrap_or(title)
    };
    format!("{marker}: {}]", one_line(title, MARKER_TITLE_CHARS, cut))
}

/// `text` on one line (every run of whitespace one space), at most `max` characters. A longer
/// one is cut and ends with an ellipsis; so does one that was already cut before it came here
/// (`cut`), however short what is left of it.
fn one_line(text: &str, max: usize, cut: bool) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = line.chars().count();
    if count <= max && !cut {
        return line;
    }
    let mut short: String = line
        .chars()
        .take(max.saturating_sub(1).min(count))
        .collect();
    short.truncate(short.trim_end().len());
    short.push('…');
    short
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl std::ops::Deref for ConversationView {
    type Target = Conversation;
    fn deref(&self) -> &Conversation {
        &self.conversation
    }
}

/// `conversation`'s view, its held replies among `held` and its open owner items among
/// `owner_items` (one read for the whole page, `AutoReplyRepo::owner_items_open_counts`).
pub(crate) async fn view(
    r: &mut dyn TenantRepos,
    conversation: Conversation,
    held: &[OutboxRow],
    owner_items: &[(ConversationId, u32)],
) -> Result<ConversationView, AppError> {
    let (surface, owed_items, next_deadline) =
        if public_channel_for_kind(&conversation.kind_key).is_some() {
            let items = r.public_items().for_conversation(conversation.id).await?;
            let owed: Vec<_> = items.iter().filter(|i| i.awaiting()).collect();
            (
                "public",
                u32::try_from(owed.len()).unwrap_or(u32::MAX),
                owed.iter().filter_map(|i| i.deadline).min(),
            )
        } else if super::public::relay_of(r, &conversation).await?.is_some() {
            ("relay", 0, None)
        } else {
            ("private", 0, None)
        };
    let held_replies = held
        .iter()
        .filter(|row| row.conversation_id == conversation.id)
        .count();
    let owner_items = owner_items
        .iter()
        .find(|(id, _)| *id == conversation.id)
        .map_or(0, |(_, n)| *n);
    Ok(ConversationView {
        surface,
        channel: conversation_channel(&conversation.kind_key),
        owed_items,
        next_deadline,
        held_replies: u32::try_from(held_replies).unwrap_or(u32::MAX),
        owner_items,
        preview: None,
        files_refused: None,
        reply: None,
        conversation,
    })
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnoozeInput {
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
}
fn cursor(raw: Option<&str>) -> Result<Option<(OffsetDateTime, Uuid)>, AppError> {
    raw.map(|v| {
        let (at, id) = v
            .split_once('/')
            .ok_or_else(|| invalid("cursor", "invalid cursor"))?;
        let at = at
            .parse::<i128>()
            .ok()
            .and_then(|v| OffsetDateTime::from_unix_timestamp_nanos(v).ok())
            .ok_or_else(|| invalid("cursor", "invalid cursor"))?;
        let id = Uuid::parse_str(id).map_err(|_| invalid("cursor", "invalid cursor"))?;
        Ok((at, id))
    })
    .transpose()
}
fn encode(at: OffsetDateTime, id: impl std::fmt::Display) -> String {
    format!("{}/{id}", at.unix_timestamp_nanos())
}
/// The prefix of a newest-first page's cursor, so a cursor is never read in the other order.
const LATEST_CURSOR: char = 'l';
/// A conversation page's cursor in `order`: `encode(created_at, id)` as always, or, newest
/// first, [`LATEST_CURSOR`] and `encode(activity_at, id)`.
fn listing_cursor(
    order: ConversationOrder,
    raw: Option<&str>,
) -> Result<Option<(OffsetDateTime, Uuid)>, AppError> {
    match order {
        ConversationOrder::Created => cursor(raw),
        ConversationOrder::Latest => cursor(
            raw.map(|v| {
                v.strip_prefix(LATEST_CURSOR)
                    .ok_or_else(|| invalid("cursor", "invalid cursor"))
            })
            .transpose()?,
        ),
    }
}
fn limit(n: Option<u32>) -> u32 {
    n.unwrap_or(50).clamp(1, 499)
}
/// A page of conversations (`inbox.conversations.list`): `input`'s queue, platform and order
/// (`ConversationRepo::page`), each with its view and its latest message's preview (one read for
/// the page, `MessageRepo::latest_for`).
///
/// Newest first, a conversation that moves up between two pages (a new message) is not on the
/// later pages (its key is now above the cursor) and shows at the top on the next read of the
/// first page. Its key can also go down (a first inbound message whose provider time is older
/// than our earlier outbound one, a merge undone writing an older `last_inbound_at` back, a state
/// change that keeps an older `last_outbound_at`): such a row, already read on one page, can come
/// again on the next. A reader keys the rows by id.
pub async fn list(
    deps: &Deps,
    ctx: &Ctx,
    input: ListInput,
) -> Result<Page<ConversationView>, AppError> {
    ctx.require(Permission::InboxWork)?;
    let listing = ConversationListing {
        queue: input.queue,
        kinds: input
            .platform
            .as_deref()
            .map(super::platforms::parse)
            .transpose()?
            .map(super::platforms::Platform::kinds),
        order: input.order,
    };
    let after =
        listing_cursor(listing.order, input.cursor.as_deref())?.map(|(t, id)| (t, id.into()));
    let limit = limit(input.limit);
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut items = r.conversations().page(&listing, after, limit + 1).await?;
    let more = items.len() > limit as usize;
    items.truncate(limit as usize);
    let next_cursor = if more {
        items.last().map(|r| match listing.order {
            ConversationOrder::Created => encode(r.created_at, r.id),
            ConversationOrder::Latest => {
                format!("{LATEST_CURSOR}{}", encode(r.activity_at(), r.id))
            }
        })
    } else {
        None
    };
    let held = super::context::held_replies(r.as_mut(), ctx.now).await?;
    let ids: Vec<ConversationId> = items.iter().map(|c| c.id).collect();
    let owner_items = r.auto_reply().owner_items_open_counts(&ids).await?;
    let latest = r.messages().latest_for(&ids).await?;
    let mut capabilities = Capabilities::default();
    let mut views = Vec::with_capacity(items.len());
    for c in items {
        let reply = reply_state::at_a_glance(r.as_mut(), ctx, &mut capabilities, &c).await?;
        let preview = latest
            .iter()
            .find(|m| m.conversation_id == c.id)
            .map(Preview::of);
        let mut view = view(r.as_mut(), c, &held, &owner_items).await?;
        view.preview = preview;
        view.reply = reply;
        views.push(view);
    }
    Ok(Page {
        items: views,
        next_cursor,
    })
}
pub async fn get(deps: &Deps, ctx: &Ctx, id: ConversationId) -> Result<ConversationView, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let conversation = r
        .conversations()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such conversation"))?;
    let held = super::context::held_replies(r.as_mut(), ctx.now).await?;
    let owner_items = r
        .auto_reply()
        .owner_items_open_counts(&[conversation.id])
        .await?;
    let refused = conversation.kind_key == super::tiktok::KIND
        && super::tiktok::media_refused(r.as_mut(), &conversation).await?;
    let reply = reply_state::of(deps, r.as_mut(), ctx, &conversation).await?;
    let mut out = view(r.as_mut(), conversation, &held, &owner_items).await?;
    out.reply = reply;
    if refused {
        out.files_refused = Some("tiktok_media_unavailable");
    }
    Ok(out)
}
pub async fn messages(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
    input: MessagesInput,
) -> Result<Page<MessageView>, AppError> {
    ctx.require(Permission::InboxWork)?;
    let latest = input.order == MessageOrder::Latest;
    // A newest-first cursor carries [`LATEST_CURSOR`], so a cursor is never read in the other order.
    let raw = input.cursor.as_deref();
    let key = if latest {
        cursor(
            raw.map(|v| {
                v.strip_prefix(LATEST_CURSOR)
                    .ok_or_else(|| invalid("cursor", "invalid cursor"))
            })
            .transpose()?,
        )?
    } else {
        cursor(raw)?
    }
    .map(|(t, id)| (t, id.into()));
    let limit = limit(input.limit);
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let conversation = r
        .conversations()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such conversation"))?;
    let public = public_channel_for_kind(&conversation.kind_key).is_some();
    let mut items = if latest {
        r.messages().page_before(id, key, limit + 1).await?
    } else {
        r.messages().page(id, key, limit + 1).await?
    };
    let more = items.len() > limit as usize;
    items.truncate(limit as usize);
    let next_cursor = if more {
        items.last().map(|r| {
            if latest {
                format!("{LATEST_CURSOR}{}", encode(r.at, r.id))
            } else {
                encode(r.at, r.id)
            }
        })
    } else {
        None
    };
    let failed: Vec<_> = items
        .iter()
        .filter(|m| {
            m.direction == Direction::Outbound
                && matches!(m.status, MsgStatus::Failed | MsgStatus::Unknown)
        })
        .map(|m| m.id)
        .collect();
    let reasons = r.outbox().failure_reasons(&failed).await?;
    let ids: Vec<_> = items.iter().map(|m| m.id).collect();
    let files = r.mail_files().for_messages(&ids).await?;
    let mut media = r.message_media().for_messages(&ids).await?;
    // A file stored before its channel's files were kept gets its row on the first read of its
    // page, and the media job fetches it while the provider still serves it; a message stored
    // then with no text reads as what it carried.
    if !public {
        let filled =
            super::media::backfill(deps, r.as_mut(), &conversation, &items, &media, ctx.now)
                .await?;
        if filled.recorded > 0 || filled.removed > 0 || !filled.bodies.is_empty() {
            media = r.message_media().for_messages(&ids).await?;
            r.commit().await?;
            r = deps.uow.tenant(ctx.workspace_id).await?;
            for (id, body) in filled.bodies {
                if let Some(m) = items.iter_mut().find(|m| m.id == id) {
                    m.body = body;
                }
            }
        }
    }
    // The page's outbox rows in one read: which messages the automatic replies wrote, and which
    // of those wait for approval.
    let outbound: Vec<_> = items
        .iter()
        .filter(|m| m.direction == Direction::Outbound)
        .map(|m| m.id)
        .collect();
    let rows = r.outbox().for_messages(&outbound).await?;
    let mut mail = super::original::mail_fields(r.as_mut(), &conversation, &items, &rows).await?;
    let mut views = Vec::with_capacity(items.len());
    for message in items {
        let item = if public {
            message_item(r.as_mut(), &message).await?
        } else {
            None
        };
        let row = rows.iter().find(|row| row.message_id == message.id);
        let automatic = row.is_some_and(|row| row.intent.get("auto_reply").is_some());
        // Only a held automatic reply of a private conversation is handled in the thread; any
        // other held reply keeps its own place (the approvals list, the public card).
        let held = row.filter(|row| {
            automatic && !public && row.state == "held" && message.status == MsgStatus::Queued
        });
        let held_stale = match held {
            Some(row) => super::autoreply::still_current(r.as_mut(), &conversation, row)
                .await?
                .is_err(),
            None => false,
        };
        views.push(MessageView {
            automatic,
            held: held.map(|row| row.id),
            held_stale,
            failure_reason: reasons
                .iter()
                .find(|(id, _)| *id == message.id)
                .map(|(_, reason)| reason.clone()),
            item,
            attachments: super::media::views(message.id, &files, &media),
            mail: mail
                .iter()
                .position(|(id, _)| *id == message.id)
                .map(|at| mail.swap_remove(at).1),
            message,
        });
    }
    Ok(Page {
        items: views,
        next_cursor,
    })
}
async fn mutate(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
    state: Option<ConvState>,
    executor: Option<Executor>,
    action: &str,
) -> Result<Conversation, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    r.conversations()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such conversation"))?;
    if let Some(state) = state {
        r.conversations().update_state(id, state, None).await?;
    }
    if let Some(executor) = executor {
        r.conversations().update_executor(id, executor).await?;
    }
    let row = r
        .conversations()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such conversation"))?;
    record(
        r.as_mut(),
        ctx,
        action,
        "conversation",
        id,
        json!({"state":row.state,"executor":row.executor,"generation":row.executor_generation}),
    )
    .await?;
    // A person giving the conversation to the agent (or back from a snooze) wakes it.
    if matches!(
        action,
        "inbox.conversation.handed_to_agent" | "inbox.conversation.unsnoozed"
    ) {
        crate::usecases::wake::request(
            r.as_mut(),
            ctx,
            &[crate::usecases::wake::INBOX],
            crate::usecases::wake::WakeReason::ConversationHanded,
        )
        .await?;
    }
    // A person's own act on the conversation answers what the owner was asked about it without
    // a task to finish (the person had no journey); a task stays until it is done.
    if matches!(
        action,
        "inbox.conversation.taken_over"
            | "inbox.conversation.handed_to_agent"
            | "inbox.conversation.closed"
    ) {
        r.auto_reply().owner_items_close_untasked(id).await?;
    }
    if action == "inbox.conversation.handed_to_agent" {
        // A person's earlier message no longer keeps the automatic replies out, from this very
        // commit on; nothing at all while the replies are off.
        super::autoreply::handed_back(deps, r.as_mut(), id, ctx.now).await?;
    }
    r.commit().await?;
    Ok(row)
}
pub async fn take_over(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
) -> Result<Conversation, AppError> {
    ctx.require(Permission::InboxWork)?;
    let Actor::Human { user_id } = ctx.actor else {
        return Err(AppError::forbidden_with(
            "executor must be a person",
            serde_json::json!({ "reason": "human_required" }),
        ));
    };
    mutate(
        deps,
        ctx,
        id,
        None,
        Some(Executor::Human {
            user_id: Some(user_id),
        }),
        "inbox.conversation.taken_over",
    )
    .await
}
pub async fn hand_to_agent(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
) -> Result<Conversation, AppError> {
    mutate(
        deps,
        ctx,
        id,
        None,
        Some(Executor::Agent),
        "inbox.conversation.handed_to_agent",
    )
    .await
}
pub async fn snooze(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
    input: SnoozeInput,
) -> Result<Conversation, AppError> {
    ctx.require(Permission::InboxWork)?;
    if input.until <= ctx.now {
        return Err(invalid("until", "snooze must end in the future"));
    }
    mutate(
        deps,
        ctx,
        id,
        Some(ConvState::Snoozed { until: input.until }),
        None,
        "inbox.conversation.snoozed",
    )
    .await
}
pub async fn unsnooze(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
) -> Result<Conversation, AppError> {
    mutate(
        deps,
        ctx,
        id,
        Some(ConvState::Ours),
        None,
        "inbox.conversation.unsnoozed",
    )
    .await
}
pub async fn close(deps: &Deps, ctx: &Ctx, id: ConversationId) -> Result<Conversation, AppError> {
    mutate(
        deps,
        ctx,
        id,
        Some(ConvState::Closed),
        None,
        "inbox.conversation.closed",
    )
    .await
}

/// The public item `message` is (an inbound one: `PublicItemRepo::item_for_message`) or answers
/// (ours: its outbox intent's item, with the reply's visibility).
async fn message_item(
    r: &mut dyn TenantRepos,
    message: &Message,
) -> Result<Option<MessageItem>, AppError> {
    let (item, visibility) = match message.direction {
        Direction::Inbound => (r.public_items().item_for_message(message.id).await?, None),
        Direction::Outbound => {
            let Some(row) = r.outbox().for_message(message.id).await? else {
                return Ok(None);
            };
            let Some(intent) = super::public::intent_of(&row.intent)? else {
                return Ok(None);
            };
            (
                r.public_items().get(intent.item_id).await?,
                Some(intent.visibility),
            )
        }
    };
    Ok(item.map(|item| MessageItem {
        item_id: item.id,
        kind: item.kind,
        answer_state: item.answer.key(),
        visibility,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::inbox::LATEST_BODY_CHARS;

    /// A latest message of `body` as the repo reads it: at most `LATEST_BODY_CHARS` characters,
    /// `cut` when it was longer.
    fn read(body: &str) -> LatestMessage {
        LatestMessage {
            conversation_id: ConversationId::new_v7(),
            direction: Direction::Inbound,
            at: OffsetDateTime::UNIX_EPOCH,
            body: body.chars().take(LATEST_BODY_CHARS).collect(),
            cut: body.chars().count() > LATEST_BODY_CHARS,
        }
    }

    #[test]
    fn a_marker_keeps_a_short_title_and_the_words_after_it() {
        let p = Preview::of(&read("[document: teklif.pdf]\n  Ekte   teklif"));
        assert_eq!(p.marker.as_deref(), Some("[document: teklif.pdf]"));
        assert_eq!(p.text, "Ekte teklif");
        let p = Preview::of(&read("[image]"));
        assert_eq!(p.marker.as_deref(), Some("[image]"));
        assert_eq!(p.text, "");
    }

    #[test]
    fn a_long_marker_title_is_bounded_on_one_line() {
        let title = "çok uzun bir dosya adı ".repeat(10);
        let p = Preview::of(&read(&format!("[document: {title}]\nMerhaba")));
        let marker = p.marker.unwrap();
        let shown = marker
            .strip_prefix("[document: ")
            .and_then(|m| m.strip_suffix(']'))
            .unwrap();
        assert!(shown.chars().count() <= MARKER_TITLE_CHARS, "{shown}");
        assert!(shown.chars().count() > MARKER_TITLE_CHARS - 3, "{shown}");
        assert!(shown.ends_with('…'), "{shown}");
        assert!(!shown.contains("  "));
        assert_eq!(p.text, "Merhaba");
    }

    #[test]
    fn a_first_line_the_read_cut_inside_its_marker_is_still_that_marker() {
        let p = Preview::of(&read(&format!(
            "[document: {}].pdf]\nsonrası",
            "a".repeat(LATEST_BODY_CHARS)
        )));
        let marker = p.marker.unwrap();
        assert!(marker.starts_with("[document: aaa"), "{marker}");
        assert!(marker.ends_with("…]"), "{marker}");
        assert_eq!(p.text, "");
        // Not a marker at all: a bracket the read cut stays as words.
        let p = Preview::of(&read(&format!(
            "[not a marker {}",
            "b".repeat(LATEST_BODY_CHARS)
        )));
        assert_eq!(p.marker, None);
        assert!(p.text.starts_with("[not a marker bbb"));
    }

    #[test]
    fn the_ellipsis_says_the_read_cut_the_text_even_when_what_is_left_is_short() {
        // Words, then a long run of spaces past the read's bound: the collapsed rest is short.
        let body = format!("Merhaba{}dünya", " ".repeat(LATEST_BODY_CHARS));
        let p = Preview::of(&read(&body));
        assert_eq!(p.text, "Merhaba…");
        let whole = Preview::of(&read("Merhaba"));
        assert_eq!(whole.text, "Merhaba");
        let long = Preview::of(&read(&"kelime ".repeat(100)));
        assert!(long.text.chars().count() <= PREVIEW_CHARS);
        assert!(long.text.chars().count() > PREVIEW_CHARS - 3);
        assert!(long.text.ends_with('…'));
    }
}

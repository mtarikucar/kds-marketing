//! The files of a message that came in, and the rows they wait in.

use super::*;

/// A file a message's event names: what it is, its place among the message's files, how it is
/// found, and what the provider called it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InboundFile {
    pub kind: MediaKind,
    pub position: u8,
    /// The provider's media id (WhatsApp); `None` for a file found by its event's address.
    pub media_id: Option<String>,
    pub declared_mime: String,
    pub filename: String,
}

/// Whether `id` can be a provider's media id: 1 to [`MAX_PROVIDER_MEDIA_ID`] letters, digits,
/// `_`, `-` or `.` (never an address).
pub(super) fn media_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_PROVIDER_MEDIA_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// The file a WhatsApp message object `m` carries (a customer's `message`, or the business
/// app's `echo`): an `image`, a `sticker` (an image), an `audio` (a voice message among them), a
/// `video` or a `document`, by its `id`, `mime_type` and a document's `filename`, at position 0;
/// `None` for any other message or a media id that is not one.
pub(crate) fn whatsapp_file(m: &Value) -> Option<InboundFile> {
    let key = m["type"].as_str()?;
    let kind = match key {
        "image" | "sticker" => MediaKind::Image,
        "document" => MediaKind::Document,
        "audio" => MediaKind::Audio,
        "video" => MediaKind::Video,
        _ => return None,
    };
    let body = &m[key];
    let media_id = body["id"].as_str()?.trim();
    if !media_id_ok(media_id) {
        return None;
    }
    let declared_mime =
        super::super::attachments::record_mime(body["mime_type"].as_str().unwrap_or(""));
    let filename = match kind {
        MediaKind::Document => {
            super::super::attachments::record_name(body["filename"].as_str().unwrap_or(""))
        }
        _ => String::new(),
    };
    Some(InboundFile {
        kind,
        position: 0,
        media_id: Some(media_id.to_owned()),
        declared_mime,
        filename,
    })
}

/// The kind of file an Instagram or Messenger attachment `a` is kept as, when it carries one to
/// keep: a photo, a sticker (Messenger's, whether typed `sticker` or an `image` with a
/// `sticker_id`) and a shared post (`share`, `ig_post`: its image) an image; a video and a reel
/// (`reel`, `ig_reel`) a video; an audio (a voice message) an audio; a `file` a document. A story
/// mention or a shared story (`ig_story`) is never kept (Meta lets no one store a story's media),
/// nor a link, a template, a view-once message or a type not known. Whatever its type, an attachment is a file only when its address
/// is one a file is fetched from ([`direct_files`]).
pub(super) fn attachment_kind(a: &Value) -> Option<MediaKind> {
    Some(match a["type"].as_str()? {
        "image" | "sticker" | "share" | "ig_post" => MediaKind::Image,
        "video" | "reel" | "ig_reel" => MediaKind::Video,
        "audio" => MediaKind::Audio,
        "file" => MediaKind::Document,
        _ => return None,
    })
}

/// The address Instagram or Messenger attachment `a` names (`payload.url`), when it names one.
pub(super) fn attachment_url(a: &Value) -> Option<&str> {
    a["payload"]["url"]
        .as_str()
        .map(str::trim)
        .filter(|url| !url.is_empty())
}

/// The files an Instagram or Messenger message's event payload (`{messaging}`, a customer's
/// message or the echo of one the business sent) carries: each of its first
/// [`MAX_MEDIA_PER_MESSAGE`] `message.attachments` that is a file to keep ([`attachment_kind`])
/// and names an address on one of Meta's media hosts
/// (`ports::connectors::is_webhook_media_address`, the rule the fetch keeps), at its place among
/// them, found by that address. A shared reel or post whose address is a page
/// (`https://www.instagram.com/reel/…`) is a link, not a file: no row (its message keeps the
/// link, `consumer::page_link`). None once the sender was erased.
pub(crate) fn direct_files(payload: &Value) -> Vec<InboundFile> {
    if super::super::consumer::masked_by_erasure(payload) {
        return Vec::new();
    }
    let Some(all) = payload["messaging"]["message"]["attachments"].as_array() else {
        return Vec::new();
    };
    all.iter()
        .take(usize::from(MAX_MEDIA_PER_MESSAGE))
        .enumerate()
        .filter_map(|(position, a)| {
            attachment_url(a)
                .filter(|url| crate::ports::connectors::is_webhook_media_address(url))?;
            Some(InboundFile {
                kind: attachment_kind(a)?,
                position: u8::try_from(position).ok()?,
                media_id: None,
                declared_mime: OCTET_STREAM.to_owned(),
                filename: String::new(),
            })
        })
        .collect()
}

/// The address the stored event `payload` names for the file at `position` of its message
/// (`messaging.message.attachments[position].payload.url`); `None` once the sender was erased
/// (the address masked) or when it names none.
pub(crate) fn event_address(payload: &Value, position: u8) -> Option<String> {
    if super::super::consumer::masked_by_erasure(payload) {
        return None;
    }
    attachment_url(&payload["messaging"]["message"]["attachments"][usize::from(position)])
        .map(str::to_owned)
}

/// The files the event `payload` of a chat message names, whatever its channel: a customer's
/// WhatsApp message (`message`), the WhatsApp Business app's echo (`echo`), an Instagram or
/// Messenger message or echo (`messaging`), or a TikTok direct message (`super::super::tiktok::files`).
/// None once the sender was erased.
pub(crate) fn event_files(payload: &Value) -> Vec<InboundFile> {
    if super::super::consumer::masked_by_erasure(payload) {
        return Vec::new();
    }
    if super::super::tiktok::is_dm(payload) {
        return super::super::tiktok::files(payload);
    }
    if super::super::telegram::is_message(payload) {
        return super::super::telegram::files(payload);
    }
    if payload.get("messaging").is_some() {
        return direct_files(payload);
    }
    let m = if payload.get("echo").is_some() {
        &payload["echo"]
    } else {
        &payload["message"]
    };
    whatsapp_file(m).into_iter().collect()
}

/// Records, in the consumer's transaction, `files` of message `message` (on capability
/// `capability`, `direction` its own: a customer's files inbound, an echo's outbound), each
/// `pending` at its position, to be fetched by the job. A position the message holds a row at
/// already keeps it. Answers how many rows were written.
pub(crate) async fn record(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    capability: CapabilityId,
    message: MessageId,
    direction: MediaDirection,
    files: Vec<InboundFile>,
    now: OffsetDateTime,
) -> Result<u32, AppError> {
    let mut written = 0;
    for file in files {
        let row = pending_row(deps.ids.uuid(), capability, message, direction, file, now);
        if r.message_media().insert_if_new(&row).await? {
            written += 1;
        }
    }
    Ok(written)
}

pub(super) fn pending_row(
    id: Uuid,
    capability: CapabilityId,
    message: MessageId,
    direction: MediaDirection,
    file: InboundFile,
    now: OffsetDateTime,
) -> MessageMediaRow {
    MessageMediaRow {
        id,
        message_id: message,
        position: file.position,
        capability_id: capability,
        direction,
        kind: file.kind,
        source: MediaSource::Provider,
        locator: if file.media_id.is_some() {
            MediaLocator::MediaId
        } else {
            MediaLocator::Event
        },
        material_id: None,
        file_id: None,
        provider_media_id: file.media_id,
        declared_mime: file.declared_mime,
        mime: None,
        filename: file.filename,
        size_bytes: None,
        sha256: None,
        width: None,
        height: None,
        state: MediaState::Pending,
        reason: None,
        attempts: 0,
        next_attempt_at: None,
        created_at: now,
        stored_at: None,
        deleted_at: None,
    }
}

/// What [`backfill`] did to a page of messages.
#[derive(Debug, Default)]
pub(crate) struct Backfilled {
    /// The rows it recorded.
    pub recorded: u32,
    /// The messages that had no text and now read as what they carried, with that text (and the
    /// shared posts and reels that gained their page address, with their new text).
    pub bodies: Vec<(MessageId, String)>,
    /// The given-up file rows it removed: a shared post's or reel's page, never a file.
    pub removed: u32,
}

/// The kinds of conversation whose messages' events may name files: the Meta chat channels.
pub const CHAT_KINDS: [&str; 3] = ["whatsapp_cloud", "messenger", "instagram_dm"];

/// Whether a message stored with `body` in a conversation of kind `kind` may name in its event a
/// file or content it has no row for: one that starts with a file's marker; or one of a Meta chat
/// channel ([`CHAT_KINDS`]) with no text at all, stored so before what it carried was read (an
/// Instagram or Messenger attachment; a WhatsApp place, contact card, order, form reply or the
/// like, which then reads as its marker).
pub(super) fn may_carry_files(body: &str, kind: &str) -> bool {
    [
        IMAGE_MARKER,
        DOCUMENT_MARKER,
        AUDIO_MARKER,
        VIDEO_MARKER,
        STICKER_MARKER,
    ]
    .iter()
    .any(|marker| body.starts_with(marker))
        || (body.trim().is_empty() && CHAT_KINDS.contains(&kind))
}

/// The capability a file of message event `event` is fetched with: the event's own, when it is
/// a chat capability; else, for an event that came to a Page or an account (`facebook_page`,
/// `instagram`), its direct-message capability of the same account (as the consumer routes it);
/// else the conversation's, `conversation`.
pub(super) async fn file_capability(
    r: &mut dyn TenantRepos,
    event: Option<CapabilityId>,
    conversation: CapabilityId,
) -> Result<CapabilityId, AppError> {
    let Some(id) = event else {
        return Ok(conversation);
    };
    let Some(cap) = r.capabilities().find(id).await? else {
        return Ok(conversation);
    };
    if CHAT_KINDS.contains(&cap.kind_key.as_str()) {
        return Ok(cap.id);
    }
    let sibling = match cap.kind_key.as_str() {
        "facebook_page" => "messenger",
        "instagram" => "instagram_dm",
        _ => return Ok(conversation),
    };
    let Some(account) = cap.external_id.filter(|a| !a.is_empty()) else {
        return Ok(conversation);
    };
    Ok(r.capabilities()
        .list(crate::ports::CapabilityFilter {
            kind: Some(sibling),
            ..Default::default()
        })
        .await?
        .into_iter()
        .find(|c| c.status != StoredStatus::Retired && c.external_id.as_deref() == Some(&account))
        .map_or(conversation, |c| c.id))
}

/// For the messages among `messages` of conversation `conversation` (a Meta chat one,
/// [`CHAT_KINDS`], whose person is not erased) that hold no row in `held` and may carry files
/// ([`may_carry_files`]: a message stored before its channel's files were kept): records their
/// files `pending` from their stored event, when it is still there, names them and was not
/// masked by an erasure, on the capability that fetches them ([`file_capability`]: the event's,
/// as the consumer records them); and gives a message stored with no text the text its event reads
/// as (`consumer::event_body`: its markers), through `MessageRepo::fill_blank_body`, which changes
/// no message that has text; and gives a shared post or reel stored before its page address was
/// kept that address, on the line after its marker, when its event still names it
/// (`consumer::page_link`), removing the file row given up on for its page
/// (`MessageMediaRepo::remove_given_up`): only a shared post or reel that holds such a row and no
/// stored or pending one is looked up for it. Nothing is looked up for any other conversation. The
/// caller commits.
pub(crate) async fn backfill(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    conversation: &jt_inbox::Conversation,
    messages: &[Message],
    held: &[MessageMediaRow],
    now: OffsetDateTime,
) -> Result<Backfilled, AppError> {
    let mut out = Backfilled::default();
    if !CHAT_KINDS.contains(&conversation.kind_key.as_str())
        || r.erasure().get(conversation.person_id).await?.is_some()
    {
        return Ok(out);
    }
    for m in messages {
        if !may_carry_files(&m.body, &conversation.kind_key)
            || held.iter().any(|row| row.message_id == m.id)
        {
            continue;
        }
        let Some(external) = m.external_id.as_deref() else {
            continue;
        };
        let Some(event) = r
            .inbound_events()
            .find_external(jt_connector::Provider::Meta, external)
            .await?
        else {
            continue;
        };
        if super::super::consumer::masked_by_erasure(&event.payload) {
            continue;
        }
        let direction = match m.direction {
            Direction::Inbound => MediaDirection::Inbound,
            Direction::Outbound => MediaDirection::Outbound,
        };
        let files = event_files(&event.payload);
        if !files.is_empty() {
            let capability =
                file_capability(r, event.capability_id, conversation.capability_id).await?;
            out.recorded += record(deps, r, capability, m.id, direction, files, now).await?;
        }
        if m.body.trim().is_empty()
            && let Some(body) = super::super::consumer::event_body(&event.payload)
            && r.messages().fill_blank_body(m.id, &body).await?
        {
            out.bodies.push((m.id, body));
        }
    }
    // A shared post or reel the release before stored recorded a file row for its address, which
    // its media job gave up on (`failed`, `expired`, found by its event) when the address was a
    // page. Such a message, and only such a one (it holds no stored or pending row: a real file),
    // is looked up: a given-up row whose event's address at its position is not on one of Meta's
    // media hosts goes (a page, never a file), and the message gains the page's address on the
    // line after its marker when its event still names it (only that line is added,
    // `MessageRepo::replace_body`, from the body it has now). After that read nothing of it is
    // left to look up. A message stored by this release has its address already and no such
    // row; one whose given-up row is a real file on a media host (its address expired) is looked
    // up again on each read, as is one whose event is gone or masked: nothing on the page tells
    // those apart from a page's without the event.
    for m in messages {
        let (first, rest) = m.body.split_once('\n').unwrap_or((&m.body, ""));
        if !matches!(
            super::super::consumer::marker_of(first),
            Some(super::super::consumer::SHARED_POST_MARKER | super::super::consumer::REEL_MARKER)
        ) {
            continue;
        }
        let linked = rest.lines().next().is_some_and(|second| {
            super::super::consumer::page_link(second).as_deref() == Some(second)
        });
        let given_up: Vec<&MessageMediaRow> = held
            .iter()
            .filter(|row| {
                row.message_id == m.id
                    && row.state == MediaState::Failed
                    && row.reason == Some(MediaReason::Expired)
                    && row.locator == MediaLocator::Event
            })
            .collect();
        let holds_a_file = held.iter().any(|row| {
            row.message_id == m.id && matches!(row.state, MediaState::Stored | MediaState::Pending)
        });
        if given_up.is_empty() || holds_a_file {
            continue;
        }
        let Some(external) = m.external_id.as_deref() else {
            continue;
        };
        let Some(event) = r
            .inbound_events()
            .find_external(jt_connector::Provider::Meta, external)
            .await?
        else {
            continue;
        };
        if super::super::consumer::masked_by_erasure(&event.payload) {
            continue;
        }
        for row in given_up {
            if event_address(&event.payload, row.position).is_some_and(|address| {
                !crate::ports::connectors::is_webhook_media_address(&address)
            }) && r.message_media().remove_given_up(row.id).await?
            {
                out.removed += 1;
            }
        }
        if linked {
            continue;
        }
        let Some(read) = super::super::consumer::event_body(&event.payload) else {
            continue;
        };
        let Some((marker, after)) = read.split_once('\n') else {
            continue;
        };
        let (link, _) = after.split_once('\n').unwrap_or((after, ""));
        if marker != first || super::super::consumer::page_link(link).as_deref() != Some(link) {
            continue;
        }
        let body = if rest.is_empty() {
            format!("{first}\n{link}")
        } else {
            format!("{first}\n{link}\n{rest}")
        };
        if r.messages().replace_body(m.id, &m.body, &body).await? {
            out.bodies.push((m.id, body));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// What the inbox shows
// ---------------------------------------------------------------------------------------------

/// What the inbox lists of the files of message `message`: its email's files (oldest first),
/// then its chat files (by position), each with its index among them.
pub(crate) fn views(
    message: MessageId,
    mail: &[MailFileRow],
    media: &[MessageMediaRow],
) -> Vec<AttachmentView> {
    let mail = mail
        .iter()
        .filter(|f| f.message_id == Some(message))
        .map(super::super::attachments::mail_view);
    let media = media
        .iter()
        .filter(|f| f.message_id == message)
        .map(media_view);
    mail.chain(media)
        .enumerate()
        .map(|(index, mut view)| {
            view.index = u32::try_from(index).unwrap_or(u32::MAX);
            view
        })
        .collect()
}

/// A chat file as the inbox lists it.
pub(super) fn media_view(row: &MessageMediaRow) -> AttachmentView {
    AttachmentView {
        index: 0,
        kind: match row.kind {
            MediaKind::Image => AttachmentKind::Image,
            MediaKind::Document => AttachmentKind::Document,
            MediaKind::Audio => AttachmentKind::Audio,
            MediaKind::Video => AttachmentKind::Video,
        },
        file_id: row.file_id.filter(|_| row.state == MediaState::Stored),
        filename: row.filename.clone(),
        declared_mime: row.declared_mime.clone(),
        mime: row.mime.clone(),
        size_bytes: row.size_bytes,
        width: row.width,
        height: row.height,
        state: match row.state {
            MediaState::Pending => AttachmentState::Pending,
            MediaState::Stored => AttachmentState::Stored,
            MediaState::Failed => AttachmentState::Failed,
            MediaState::Deleted => AttachmentState::Deleted,
        },
        reason: row.reason.map(|r| r.key().to_owned()),
        skip_reason: None,
    }
}

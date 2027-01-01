//! The conversation as the model reads it: who wrote what, with its files and notes.

use super::*;

/// What a story read for the model came to ([`see`]): an image is shown; a video (told by its
/// content type, never downloaded whole) is told as one; a picture past the run's bytes is told
/// as one that could not be shown; nothing served, or a refusal (deleted, or past its day), is
/// gone; anything else (a failure, bytes neither an image nor a video) as unread.
pub(super) fn story_read(
    read: Result<Option<crate::ports::connectors::StoryImage>, jt_connector::ConnectorError>,
) -> Seen {
    use crate::ports::connectors::StoryImage;
    match read {
        Ok(Some(StoryImage::Image(media))) => match ImageType::sniff(&media.data) {
            Some(kind) => Seen::Story(Image {
                kind,
                data: media.data,
            }),
            None if media.mime.starts_with("video/")
                || super::super::media::video_type(&media.data).is_some() =>
            {
                Seen::StoryVideo
            }
            None => Seen::StoryUnread,
        },
        Ok(Some(StoryImage::Video)) => Seen::StoryVideo,
        Ok(Some(StoryImage::TooLarge)) => Seen::StoryTooLarge,
        Ok(None) | Err(jt_connector::ConnectorError::Permanent { .. }) => Seen::StoryGone,
        Err(_) => Seen::StoryUnread,
    }
}

/// The conversation's messages as the model reads them: the customer's and the business's turns,
/// consecutive messages of one speaker in one turn, from the first customer message on. Of the
/// business's messages only those that went out (sent, delivered) are read: queued, held,
/// refused, failed and uncertain ones never reached the customer. Each of the business's
/// messages opens with a line saying who of the business sent it ([`sender_label`], by
/// `senders`), and an item the business sent that cannot be shown is told as the business's own
/// ([`business_message`]); a story the business shared that was read is shown at the start of
/// the customer's next turn, marked as the business's (an image goes only in a customer's turn).
/// A customer's image is shown before its marker and caption when it was fetched (`seen`; each of
/// a message's photos, in order); otherwise the model is told it cannot see it. A story a
/// customer replied to or shared is shown the same way when it was read, or told plainly as a
/// video or no longer there ([`story_parts`]). A customer's PDF read from the store is shown
/// before its marker as a document, a plain-text or CSV file's text quoted after it, framed as
/// the file's content; a document not read is told why. Any other file or content (a document,
/// an audio, a video, a sticker, a story not read, a shared post or link) stays its marker, with
/// a note of what the model cannot do with it ([`note`]).
pub(crate) fn history(
    messages: &[Message],
    seen: &HashMap<MessageId, Vec<Seen>>,
    reactions: &HashMap<MessageId, (Speaker, String)>,
    senders: &Senders,
) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    // The business's shared stories that were read, waiting for the customer's next turn.
    let mut context: Vec<Part> = Vec::new();
    for m in messages {
        let speaker = match m.direction {
            Direction::Inbound => Speaker::Customer,
            Direction::Outbound => {
                if !matches!(m.status, MsgStatus::Sent | MsgStatus::Delivered) {
                    continue;
                }
                Speaker::Business
            }
        };
        let body = m.body.trim();
        let text = |text: String| Part::Text { text };
        let files = seen.get(&m.id).map(Vec::as_slice).unwrap_or_default();
        let mut parts = match (speaker, body.is_empty()) {
            (Speaker::Customer, true) => vec![text(NO_TEXT.to_owned())],
            (Speaker::Business, true) => continue,
            // A deleted message is told as deleted, with nothing of what it said.
            (Speaker::Customer, false) if body == DELETED_MARKER => {
                vec![text(CUSTOMER_DELETED.to_owned())]
            }
            (Speaker::Business, false) if body == DELETED_MARKER => {
                vec![text(BUSINESS_DELETED.to_owned())]
            }
            (Speaker::Customer, false) if body.starts_with(REACTION_MARKER) => vec![text(format!(
                "{body}\n{}",
                reaction_note(reactions.get(&m.id))
            ))],
            (Speaker::Customer, false) if body.starts_with(IMAGE_MARKER) => {
                image_parts(body, files)
            }
            (Speaker::Customer, false) if body.starts_with(DOCUMENT_MARKER) => {
                match seen.get(&m.id).filter(|files| !files.is_empty()) {
                    Some(files) => document_parts(body, files),
                    None => vec![text(format!("{body}\n{DOCUMENT_NOTE}"))],
                }
            }
            (Speaker::Customer, false) if shows_story(m) => story_parts(body, files),
            (Speaker::Customer, false) => match note(body) {
                Some(note) => vec![text(format!("{body}\n{note}"))],
                None => vec![text(body.to_owned())],
            },
            (Speaker::Business, false) => {
                let (told, shown) = business_message(body, files);
                if let Some(image) = shown {
                    context = vec![
                        Part::Image { image },
                        text(BUSINESS_STORY_CONTEXT.to_owned()),
                    ];
                }
                vec![text(format!("{}\n{told}", sender_label(m, senders)))]
            }
        };
        if turns.is_empty() && speaker == Speaker::Business {
            continue;
        }
        if speaker == Speaker::Customer && !context.is_empty() {
            context.append(&mut parts);
            parts = std::mem::take(&mut context);
        }
        match turns.last_mut() {
            Some(last) if last.speaker == speaker => last.parts.extend(parts),
            _ => turns.push(Turn { speaker, parts }),
        }
    }
    turns
}

/// Who of the business wrote its messages, as the model's history tells them ([`sender_label`]),
/// by `presence`'s rule ([`Senders::of`]).
#[derive(Default)]
pub(crate) struct Senders {
    writers: HashMap<MessageId, super::super::presence::Writer>,
}

impl Senders {
    /// Who wrote each of the business's `messages`, as `around` (which holds them) tells.
    pub(super) fn of(around: &super::super::presence::Around, messages: &[Message]) -> Senders {
        let ids: Vec<MessageId> = messages.iter().map(|m| m.id).collect();
        Senders {
            writers: around
                .messages()
                .iter()
                .filter(|m| ids.contains(&m.id))
                .filter_map(|m| around.writer(m).map(|w| (m.id, w)))
                .collect(),
        }
    }
}

/// The line each of the business's messages opens with in the model's history ([`history`]): who
/// of the business sent message `m` (`senders`, by `presence`'s rule). The automatic replies' own
/// messages, one a person approved, and an agent's are the assistant's; an automation's echo on
/// the business's behalf (TikTok's automatic messages, an instant answer) an automation's; a
/// person's in the panel and a person's echo from the business's own app a person's.
pub(super) fn sender_label(m: &Message, senders: &Senders) -> &'static str {
    use super::super::presence::Writer;
    match senders.writers.get(&m.id) {
        Some(Writer::Assistant) => BY_ASSISTANT,
        Some(Writer::Person) => BY_PERSON,
        Some(Writer::Automation) => BY_AUTOMATION,
        Some(Writer::Business) => BY_BUSINESS,
        None if m.author == Author::Agent => BY_ASSISTANT,
        None => BY_BUSINESS,
    }
}

/// The line that opens the automatic replies' (or an agent's) own messages.
pub(super) const BY_ASSISTANT: &str = "[The business's message, sent by its automatic assistant]";
/// The line that opens a message a person of the business wrote.
pub(super) const BY_PERSON: &str = "[The business's message, written by a person of the business]";
/// The line that opens a message an automation sent on the business's behalf (TikTok's automatic
/// messages, an instant answer of the platform's or of a tool).
pub(super) const BY_AUTOMATION: &str = "[The business's message, sent automatically on the business's \
behalf]";
/// The line that opens any other message of the business's.
pub(super) const BY_BUSINESS: &str = "[The business's message]";

/// What the model is told after the marker of an item the business itself sent that it cannot
/// be shown: a photo, a video, a file, a post, a story, or one that cannot be read here.
pub(super) const BUSINESS_ITEM: &str = "[An item the business itself sent, which cannot be shown here: the \
customer sees it. It is the business's own: never apologise that you cannot see it, and never ask \
the customer to send it.]";
/// What the model is told after the marker of a story the business shared that was read: it is
/// shown at the start of the customer's next turn ([`BUSINESS_STORY_CONTEXT`]).
pub(super) const BUSINESS_STORY_SHOWN: &str = "[A story the business itself shared here: it is shown to you \
at the start of the customer's next turn. It is the business's own: never ask the customer to send \
it.]";
/// What the model is told after the picture of a story the business shared, at the start of the
/// customer's next turn.
pub(super) const BUSINESS_STORY_CONTEXT: &str = "[The image above is the story the business itself shared in \
its message before this turn, shown to you for context: it is not a photo the customer sent.]";

/// The markers of the items the business may send that the model is not shown: told with
/// [`BUSINESS_ITEM`].
pub(super) const BUSINESS_ITEMS: [&str; 12] = [
    IMAGE_MARKER,
    VIDEO_MARKER,
    AUDIO_MARKER,
    STICKER_MARKER,
    DOCUMENT_MARKER,
    SHARED_POST_MARKER,
    REEL_MARKER,
    LINK_MARKER,
    STORY_MENTION_MARKER,
    STORY_REPLY_MARKER,
    SHARED_STORY_MARKER,
    UNSUPPORTED_MARKER,
];

/// What the model is told after the server's own holding line ([`SAFE_LINE`]) in the history:
/// it is no answer to imitate.
pub(super) const SAFE_LINE_TOLD: &str = "[The server's holding line, sent when an answer could not be \
sent: never repeat it, and never promise again to look into something or write back. Answer the \
customer instead.]";

/// A business's message `body` as the model reads it after its sender's line, and the picture of
/// a story it shared when that was read (`files`): an item the model is not shown keeps its
/// marker and any text, then [`BUSINESS_ITEM`] (or [`BUSINESS_STORY_SHOWN`] for a story read);
/// the server's holding line is told as such ([`SAFE_LINE_TOLD`]); anything else as it is.
pub(super) fn business_message(body: &str, files: &[Seen]) -> (String, Option<Image>) {
    if body == SAFE_LINE {
        return (format!("{body}\n{SAFE_LINE_TOLD}"), None);
    }
    let first = body.split('\n').next().unwrap_or_default().trim_end();
    let item =
        super::super::consumer::marker_of(first).is_some_and(|m| BUSINESS_ITEMS.contains(&m));
    if !item {
        return (body.to_owned(), None);
    }
    match files.first() {
        Some(Seen::Story(image)) if first == SHARED_STORY_MARKER => (
            format!("{body}\n{BUSINESS_STORY_SHOWN}"),
            Some(image.clone()),
        ),
        _ => (format!("{body}\n{BUSINESS_ITEM}"), None),
    }
}

/// What the model is told of a story a customer's message `body` is about ([`shows_story`]),
/// after its line: whose it is and how it came, then how it was read (`files`): shown above the
/// line, a video, no longer there, refused by the provider, or not read.
pub(super) fn story_note(body: &str, files: &[Seen]) -> String {
    let lead = if body.starts_with(SHARED_STORY_MARKER) {
        "The customer shared an Instagram story"
    } else {
        "The customer replied to the business's Instagram story"
    };
    let how = match files.first() {
        Some(Seen::Story(_)) if body.starts_with(SHARED_STORY_MARKER) => {
            "it is shown to you above this line"
        }
        Some(Seen::Story(_)) => "the story is shown to you above this line",
        Some(Seen::StoryVideo) => "the story is a video, which you cannot watch",
        Some(Seen::StoryGone) => {
            "the story is no longer available (deleted, or past its day), so you cannot see it"
        }
        Some(Seen::StoryTooLarge) => "the story could not be shown to you: it is too large to show",
        _ => "the story could not be loaded, so you cannot see it",
    };
    format!("[{lead}: {how}.]")
}

/// The parts of a customer's message about a story (`body`, [`shows_story`]) the run came to as
/// `files`: the story's picture first when it was read, then the line and its note
/// ([`story_note`]); a story the run did not read (beyond [`MAX_STORIES`]) is told with its plain
/// note ([`note`]).
pub(super) fn story_parts(body: &str, files: &[Seen]) -> Vec<Part> {
    let Some(read) = files.first() else {
        let told = note(body).unwrap_or(STORY_REPLY_NOTE);
        return vec![Part::Text {
            text: format!("{body}\n{told}"),
        }];
    };
    let mut parts = Vec::new();
    if let Seen::Story(image) = read {
        parts.push(Part::Image {
            image: image.clone(),
        });
    }
    parts.push(Part::Text {
        text: format!("{body}\n{}", story_note(body, files)),
    });
    parts
}

/// The parts of a customer's photo message `body` whose photos the run came to as `files`: each
/// photo shown, in order, then the marker and caption, with a note when one could not be shown
/// or was left out as earlier; with none at all, the note that it is an earlier one.
pub(super) fn image_parts(body: &str, files: &[Seen]) -> Vec<Part> {
    let mut parts: Vec<Part> = files
        .iter()
        .filter_map(|file| match file {
            Seen::Image(image) => Some(Part::Image {
                image: image.clone(),
            }),
            _ => None,
        })
        .collect();
    let unseen = files.iter().any(|f| matches!(f, Seen::Unseen));
    let earlier = files.iter().any(|f| matches!(f, Seen::Earlier));
    let mut text = body.to_owned();
    if files.is_empty() {
        text.push('\n');
        text.push_str(IMAGE_EARLIER);
    } else if files.len() == 1 && unseen {
        text.push('\n');
        text.push_str(IMAGE_UNSEEN);
    } else {
        if unseen {
            text.push('\n');
            text.push_str(IMAGES_UNSEEN);
        }
        if earlier {
            text.push('\n');
            text.push_str(IMAGES_EARLIER);
        }
    }
    parts.push(Part::Text { text });
    parts
}

/// The parts of a customer's document message `body` whose documents the run came to as
/// `files`: each PDF shown before the marker, then the marker with, for each file in order, the
/// note that its PDF is shown, its quoted text (every `<<<` and `>>>` in it taken out,
/// [`unframed`], so it cannot open or end its own frame), or why it is not shown.
pub(super) fn document_parts(body: &str, files: &[Seen]) -> Vec<Part> {
    let mut parts: Vec<Part> = files
        .iter()
        .filter_map(|file| match file {
            Seen::Pdf(document) => Some(Part::Document {
                document: document.clone(),
            }),
            _ => None,
        })
        .collect();
    let mut text = body.to_owned();
    for file in files {
        text.push('\n');
        match file {
            Seen::Pdf(_) => text.push_str(DOCUMENT_SHOWN),
            Seen::Text(content, cut) => {
                let content = unframed(content);
                text.push_str(TEXT_FILE_LEAD);
                text.push_str("\n<<<FILE\n");
                text.push_str(content.trim_end());
                text.push_str("\nFILE>>>");
                if *cut {
                    text.push('\n');
                    text.push_str(TEXT_FILE_CUT);
                }
            }
            Seen::Told(note) => text.push_str(note),
            Seen::Image(_)
            | Seen::Unseen
            | Seen::Earlier
            | Seen::Story(_)
            | Seen::StoryVideo
            | Seen::StoryGone
            | Seen::StoryTooLarge
            | Seen::StoryUnread => text.push_str(DOCUMENT_NOTE),
        }
    }
    parts.push(Part::Text { text });
    parts
}

/// Whether the files the run came to (`seen`) hold a PDF to show.
pub(super) fn carries_pdf(seen: &HashMap<MessageId, Vec<Seen>>) -> bool {
    seen.values().flatten().any(|v| matches!(v, Seen::Pdf(_)))
}

/// Takes every PDF out of `seen`, each told to the model with `note` instead.
pub(super) fn without_pdfs(seen: &mut HashMap<MessageId, Vec<Seen>>, note: &'static str) {
    for v in seen.values_mut().flatten() {
        if matches!(v, Seen::Pdf(_)) {
            *v = Seen::Told(note);
        }
    }
}

/// `content` with every `<<<` and `>>>` taken out, again until none is left (so no nesting such as
/// `FILEFILE>>>>>>` leaves one behind): a text file's content can neither open nor close the
/// frame it is quoted in.
pub(super) fn unframed(content: &str) -> String {
    let mut out = content.to_owned();
    loop {
        let next = out.replace("<<<", "").replace(">>>", "");
        if next == out {
            return out;
        }
        out = next;
    }
}

/// What the model is told after the marker a customer's message `body` starts with, when it
/// carries what the model cannot see, hear or open: a document, an audio, a video, a sticker, a
/// story mention or reply, a shared post, reel or link, or content that cannot be read here.
/// `None` for a text (and a photo, which [`history`] shows or explains itself).
pub(super) fn note(body: &str) -> Option<&'static str> {
    [
        (DOCUMENT_MARKER, DOCUMENT_NOTE),
        (AUDIO_MARKER, AUDIO_NOTE),
        (VIDEO_MARKER, VIDEO_NOTE),
        (STICKER_MARKER, STICKER_NOTE),
        (STORY_MENTION_MARKER, STORY_MENTION_NOTE),
        (STORY_REPLY_MARKER, STORY_REPLY_NOTE),
        (SHARED_STORY_MARKER, SHARED_STORY_NOTE),
        (SHARED_POST_MARKER, SHARED_NOTE),
        (REEL_MARKER, SHARED_NOTE),
        (LINK_MARKER, LINK_NOTE),
        (UNSUPPORTED_MARKER, UNSUPPORTED_NOTE),
        (LOCATION_MARKER, LOCATION_NOTE),
        (CONTACT_MARKER, CONTACT_NOTE),
        (ORDER_MARKER, ORDER_NOTE),
        (FORM_REPLY_MARKER, FORM_REPLY_NOTE),
    ]
    .into_iter()
    .find(|(marker, _)| {
        body.strip_prefix(marker)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([']', ':', '\n']))
    })
    .map(|(_, note)| note)
}

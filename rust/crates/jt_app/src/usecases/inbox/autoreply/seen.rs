//! The pictures, documents and stories of a conversation, read for the model.

use super::*;

/// The latest [`MAX_STORIES`] stories among `messages` ([`shows_story`]), newest first, each by
/// the address its stored event names (`story::story_address`). Nothing is fetched here.
pub(super) async fn stories(
    r: &mut dyn TenantRepos,
    messages: &[Message],
) -> Result<Vec<StoryPlan>, AppError> {
    let mut out = Vec::new();
    for m in messages
        .iter()
        .rev()
        .filter(|m| shows_story(m))
        .take(MAX_STORIES)
    {
        let address = match &m.external_id {
            Some(external) => r
                .inbound_events()
                .find_external(jt_connector::Provider::Meta, external)
                .await?
                .and_then(|event| super::super::story::story_address(&event.payload)),
            None => None,
        };
        out.push(StoryPlan {
            message: m.id,
            address,
        });
    }
    Ok(out)
}

/// The types of a document the model reads as text, quoted: plain text and CSV (never a vCard,
/// which names other people).
pub(super) const TEXT_DOCUMENTS: [&str; 2] = ["text/plain", "text/csv"];

/// What is done with each document of the customer's messages among `messages` (stored with
/// [`DOCUMENT_MARKER`]), newest message first: each the store keeps as a PDF within
/// [`MAX_DOCUMENT_BYTES`] or as plain text or CSV is one to read ([`see`] shows the latest
/// [`MAX_DOCUMENTS`] of them that turn out showable, and tells the rest as earlier); a larger PDF
/// is told as too large, one the media job has not kept yet as still arriving, any other (an
/// Office file, a vCard, one given up on or gone) as one the model cannot open. Only the customer's own files: their messages' rows (inbound), never the business's.
/// Nothing is read here.
pub(super) async fn documents(
    r: &mut dyn TenantRepos,
    messages: &[Message],
) -> Result<Vec<(MessageId, Vec<DocumentPlan>)>, AppError> {
    let with_documents: Vec<&Message> = messages
        .iter()
        .rev()
        .filter(|m| m.direction == Direction::Inbound && m.body.starts_with(DOCUMENT_MARKER))
        .collect();
    if with_documents.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<MessageId> = with_documents.iter().map(|m| m.id).collect();
    let rows = r.message_media().for_messages(&ids).await?;
    let mut out = Vec::new();
    for m in with_documents {
        let mut own: Vec<&MessageMediaRow> = rows
            .iter()
            .filter(|row| {
                row.message_id == m.id
                    && row.kind == MediaKind::Document
                    && row.direction == MediaDirection::Inbound
            })
            .collect();
        own.sort_by_key(|row| row.position);
        let mut plans = Vec::new();
        for row in own {
            let mime = row.mime.as_deref().unwrap_or_default();
            let readable = mime == Document::MIME || TEXT_DOCUMENTS.contains(&mime);
            let plan = match (row.state, row.file_id) {
                (MediaState::Pending, _) => DocumentPlan::Told(DOCUMENT_ARRIVING),
                (MediaState::Stored, Some(file)) if readable => {
                    if mime == Document::MIME
                        && row
                            .size_bytes
                            .is_none_or(|size| size > MAX_DOCUMENT_BYTES as u64)
                    {
                        DocumentPlan::Told(DOCUMENT_TOO_LONG)
                    } else {
                        if mime == Document::MIME {
                            DocumentPlan::Pdf(file)
                        } else {
                            DocumentPlan::Text(file)
                        }
                    }
                }
                _ => DocumentPlan::Told(DOCUMENT_NOTE),
            };
            plans.push(plan);
        }
        if !plans.is_empty() {
            out.push((m.id, plans));
        }
    }
    Ok(out)
}

/// The most stored documents [`see`] reads to find the latest [`MAX_DOCUMENTS`] it can show.
pub(super) const MAX_DOCUMENT_READS: usize = 4;

/// Whether a PDF's bytes `data` name an encryption dictionary (`/Encrypt`): the provider cannot
/// read such a PDF and refuses the whole request, so it is never sent.
pub(crate) fn pdf_encrypted(data: &[u8]) -> bool {
    data.windows(8).any(|w| w == b"/Encrypt")
}

/// Whether a PDF's bytes `data` write one of the names the page count reads (`/Type`, `/Page`,
/// `/Pages`, `/Count`) with a `#` escape (`/P#61ge`): a reader takes it for that name, the
/// counter would not see it.
pub(super) fn escaped_page_names(data: &[u8]) -> bool {
    let delimiter = |b: u8| b.is_ascii_whitespace() || b"()<>[]{}/%".contains(&b);
    let mut i = 0;
    while i < data.len() {
        if data[i] != b'/' {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while end < data.len() && !delimiter(data[end]) {
            end += 1;
        }
        let name = &data[start..end];
        if name.contains(&b'#') {
            let mut decoded = Vec::with_capacity(name.len());
            let mut j = 0;
            while j < name.len() {
                if name[j] == b'#'
                    && let Some(byte) = name
                        .get(j + 1..j + 3)
                        .and_then(|h| std::str::from_utf8(h).ok())
                        .and_then(|h| u8::from_str_radix(h, 16).ok())
                {
                    decoded.push(byte);
                    j += 3;
                } else {
                    decoded.push(name[j]);
                    j += 1;
                }
            }
            if matches!(decoded.as_slice(), b"Type" | b"Page" | b"Pages" | b"Count") {
                return true;
            }
        }
        i = end.max(start);
    }
    false
}

/// The number of pages a PDF's bytes `data` name, read without a PDF library: the larger of the
/// page objects it shows (`/Type /Page`, not `/Pages`) and the largest `/Count` it shows (a page
/// tree's). `None` when it shows neither (its objects are compressed in object streams), or
/// writes one of those names with a `#` escape ([`escaped_page_names`]): the caller then does not
/// show it, since its length is not known. A cheap first filter only: a PDF can still hide pages
/// from it (a page tree in object streams beside one plain page), so what bounds a request's
/// cost is its token count ([`MAX_DOCUMENT_REQUEST_TOKENS`]).
pub(crate) fn pdf_pages(data: &[u8]) -> Option<usize> {
    if escaped_page_names(data) {
        return None;
    }
    let mut pages = 0usize;
    let mut count = 0usize;
    let mut at = 0;
    while let Some(found) = data[at..].windows(5).position(|w| w == b"/Type") {
        let mut i = at + found + 5;
        while data.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
            i += 1;
        }
        if data[i..].starts_with(b"/Page")
            && !data.get(i + 5).is_some_and(|b| b.is_ascii_alphanumeric())
        {
            pages += 1;
        }
        at = i.max(at + found + 1);
    }
    let mut at = 0;
    while let Some(found) = data[at..].windows(6).position(|w| w == b"/Count") {
        let mut i = at + found + 6;
        while data.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
            i += 1;
        }
        let digits: Vec<u8> = data[i..]
            .iter()
            .take(7)
            .take_while(|b| b.is_ascii_digit())
            .copied()
            .collect();
        if let Some(n) = std::str::from_utf8(&digits)
            .ok()
            .and_then(|d| d.parse::<usize>().ok())
        {
            count = count.max(n);
        }
        at = i.max(at + found + 1);
    }
    let n = pages.max(count);
    (n > 0).then_some(n)
}

/// The messages the customer's WhatsApp reactions among `messages` answer (a message stored with
/// [`REACTION_MARKER`]): the one its event names (`reaction.message_id`, found among `messages`
/// by its provider id), by the reaction's id, with who wrote it and the start of what it says
/// (at most [`REACTION_QUOTE_CHARS`], on one line). A reaction whose message is not among them,
/// or whose event was masked, answers none.
pub(super) async fn reactions(
    r: &mut dyn TenantRepos,
    messages: &[Message],
) -> Result<HashMap<MessageId, (Speaker, String)>, AppError> {
    let mut out = HashMap::new();
    for m in messages
        .iter()
        .filter(|m| m.direction == Direction::Inbound && m.body.starts_with(REACTION_MARKER))
    {
        let Some(external) = &m.external_id else {
            continue;
        };
        let Some(event) = r
            .inbound_events()
            .find_external(jt_connector::Provider::Meta, external)
            .await?
            .filter(|e| !super::super::consumer::masked_by_erasure(&e.payload))
        else {
            continue;
        };
        let Some(target) = event.payload["message"]["reaction"]["message_id"]
            .as_str()
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let Some(answered) = messages
            .iter()
            .find(|o| o.id != m.id && o.external_id.as_deref() == Some(target))
        else {
            continue;
        };
        let speaker = match answered.direction {
            Direction::Inbound => Speaker::Customer,
            Direction::Outbound => Speaker::Business,
        };
        let line = answered
            .body
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut start: String = line.chars().take(REACTION_QUOTE_CHARS).collect();
        if line.chars().count() > REACTION_QUOTE_CHARS {
            start.push('…');
        }
        out.insert(m.id, (speaker, start.replace('"', "'")));
    }
    Ok(out)
}

/// Where the provider serves each photo a customer's message's event `payload` names
/// (`external`, the message's provider id), with its position among the event's files, in their
/// order: a WhatsApp image's media id, or an Instagram or Messenger image attachment's address;
/// none for anything else, or once the sender was erased.
pub(super) fn provider_images(
    payload: &serde_json::Value,
    external: &str,
) -> Vec<(u8, ImageSource)> {
    super::super::media::event_files(payload)
        .into_iter()
        .filter(|file| file.kind == MediaKind::Image)
        .filter_map(|file| match file.media_id {
            Some(id) => Some((file.position, ImageSource::MediaId(id))),
            None => {
                let found = super::super::media::webhook_media(
                    payload,
                    external.to_owned(),
                    file.position,
                    MediaKind::Image,
                );
                (!found.url.is_empty()).then_some((file.position, ImageSource::Address(found)))
            }
        })
        .collect()
}

/// How long one image may take to fetch; one that takes longer is not shown.
pub(super) const IMAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);
/// How long fetching a run's images may take in all; those left are not shown.
pub(super) const IMAGES_BUDGET: std::time::Duration = std::time::Duration::from_secs(15);
/// No fetch starts with less time than this left (of the images' budget or the job's tick).
pub(super) const IMAGE_MIN_LEFT: std::time::Duration = std::time::Duration::from_secs(2);

/// Reads the files `looking` names, outside any lock, into memory for one model call; never
/// written anywhere, never logged. First the documents, from the inbox's store only (never the
/// provider): a PDF of at most [`MAX_DOCUMENT_BYTES`] and [`MAX_DOCUMENT_PAGES`] pages
/// ([`pdf_pages`]; one whose pages cannot be counted is not shown), a plain-text or CSV file's
/// first [`MAX_TEXT_FILE_READ`] bytes, as UTF-8, cut to [`MAX_TEXT_FILE_CHARS`]. Then the images,
/// newest message first: from the store, or from the provider (by media id, or by the address the
/// event names). Each read gets only the time left of [`IMAGES_BUDGET`] (at most
/// [`IMAGE_TIMEOUT`]), and none starts with less than [`IMAGE_MIN_LEFT`] left of it or before
/// `deadline` (the job's tick). Each image is at most [`MAX_IMAGE_BYTES`], and the documents and
/// images together at most [`MAX_IMAGES_BYTES`]. An image that fails, takes too long, is over a
/// size or is not a JPEG, PNG, WebP or GIF by its bytes, or is skipped, is [`Seen::Unseen`]; a
/// document that cannot be read is told as one the model cannot open (a log line with a code
/// only). Last the stories ([`StoryPlan`]): each by the address its event names, through the
/// provider with no credential (`MessagingSender::fetch_story_image`), within the same time, at most
/// [`MAX_IMAGE_BYTES`] and among the stories the process reads at once (`story::StoryPermit`),
/// never kept ([`story_read`]).
pub(super) async fn see(
    deps: &Deps,
    ws: WorkspaceId,
    looking: &Looking,
    deadline: tokio::time::Instant,
) -> HashMap<MessageId, Vec<Seen>> {
    let mut seen: HashMap<MessageId, Vec<Seen>> = HashMap::new();
    let sender = deps.connectors.messaging(jt_connector::Provider::Meta);
    let stop = (tokio::time::Instant::now() + IMAGES_BUDGET).min(deadline);
    let mut total = 0usize;
    // Only what is shown counts towards the latest [`MAX_DOCUMENTS`]; at most
    // [`MAX_DOCUMENT_READS`] are read to find them.
    let mut shown = 0usize;
    let mut reads = 0usize;
    for (message, plans) in &looking.documents {
        let mut out = Vec::with_capacity(plans.len());
        for plan in plans {
            let left = stop.saturating_duration_since(tokio::time::Instant::now());
            let room = MAX_IMAGES_BYTES.saturating_sub(total);
            let read = match plan {
                DocumentPlan::Told(note) => Seen::Told(note),
                _ if shown >= MAX_DOCUMENTS || reads >= MAX_DOCUMENT_READS => {
                    Seen::Told(DOCUMENT_EARLIER)
                }
                _ if left < IMAGE_MIN_LEFT => Seen::Told(DOCUMENT_NOTE),
                DocumentPlan::Pdf(file) => {
                    reads += 1;
                    let data = match tokio::time::timeout(
                        left.min(IMAGE_TIMEOUT),
                        deps.files.read(ws, *file),
                    )
                    .await
                    {
                        Ok(Ok(upload)) => Some(upload.bytes),
                        _ => None,
                    };
                    match data {
                        // An encrypted PDF is never sent: the provider cannot read it.
                        Some(data) if data.starts_with(b"%PDF-") && !pdf_encrypted(&data) => {
                            if data.len() > MAX_DOCUMENT_BYTES.min(room)
                                || pdf_pages(&data).is_none_or(|n| n > MAX_DOCUMENT_PAGES)
                            {
                                Seen::Told(DOCUMENT_TOO_LONG)
                            } else {
                                total += data.len();
                                Seen::Pdf(Document { data })
                            }
                        }
                        _ => Seen::Told(DOCUMENT_NOTE),
                    }
                }
                DocumentPlan::Text(file) => {
                    reads += 1;
                    let part = deps.files.read_range(ws, *file, 0, MAX_TEXT_FILE_READ);
                    match tokio::time::timeout(left.min(IMAGE_TIMEOUT), part).await {
                        Ok(Ok(bytes)) => {
                            let valid = match std::str::from_utf8(&bytes) {
                                Ok(text) => text,
                                Err(e) => std::str::from_utf8(&bytes[..e.valid_up_to()])
                                    .unwrap_or_default(),
                            };
                            let valid = valid.trim_start_matches('\u{feff}');
                            let text: String = valid.chars().take(MAX_TEXT_FILE_CHARS).collect();
                            // Cut: past the characters shown, or read only in part.
                            let cut = text.len() < valid.len() || bytes.len() >= MAX_TEXT_FILE_READ;
                            Seen::Text(text, cut)
                        }
                        _ => Seen::Told(DOCUMENT_NOTE),
                    }
                }
            };
            if matches!(read, Seen::Told(DOCUMENT_NOTE)) && !matches!(plan, DocumentPlan::Told(_)) {
                warn(Some(ws), "document_unread");
            }
            if matches!(read, Seen::Pdf(_) | Seen::Text(..)) {
                shown += 1;
            }
            out.push(read);
        }
        seen.insert(*message, out);
    }
    for plan in &looking.images {
        let mut out = Vec::with_capacity(plan.earlier + plan.sources.len());
        out.extend((0..plan.earlier).map(|_| Seen::Earlier));
        for source in &plan.sources {
            let left = stop.saturating_duration_since(tokio::time::Instant::now());
            let room = MAX_IMAGES_BYTES.saturating_sub(total).min(MAX_IMAGE_BYTES);
            let data = match (source, &looking.access, &sender) {
                _ if left < IMAGE_MIN_LEFT || room == 0 => None,
                (Some(ImageSource::Stored(file)), _, _) => {
                    match tokio::time::timeout(left.min(IMAGE_TIMEOUT), deps.files.read(ws, *file))
                        .await
                    {
                        Ok(Ok(upload)) => Some(upload.bytes),
                        _ => None,
                    }
                }
                (Some(ImageSource::MediaId(media)), Some((credential, public)), Some(sender)) => {
                    let fetch = sender.fetch_media(credential, public, media, room);
                    match tokio::time::timeout(left.min(IMAGE_TIMEOUT), fetch).await {
                        Ok(Ok(Some(file))) => Some(file.data),
                        _ => None,
                    }
                }
                (Some(ImageSource::Address(file)), Some((credential, public)), Some(sender)) => {
                    let fetch = sender.fetch_webhook_media(credential, public, file, room);
                    match tokio::time::timeout(left.min(IMAGE_TIMEOUT), fetch).await {
                        Ok(Ok(Some(file))) => Some(file.data),
                        _ => None,
                    }
                }
                _ => None,
            };
            let image = data
                .filter(|data| data.len() <= room)
                .and_then(|data| ImageType::sniff(&data).map(|kind| Image { kind, data }));
            match image {
                Some(image) => {
                    total += image.data.len();
                    out.push(Seen::Image(image));
                }
                None => {
                    warn(Some(ws), "image_unseen");
                    out.push(Seen::Unseen);
                }
            }
        }
        seen.insert(plan.message, out);
    }
    // The stories last, each read in memory for this one answer and never kept, within what is
    // left of the images' time and bytes, and among the stories this process reads at once.
    for plan in &looking.stories {
        let left = stop.saturating_duration_since(tokio::time::Instant::now());
        let room = MAX_IMAGES_BYTES.saturating_sub(total).min(MAX_IMAGE_BYTES);
        let read = match (&plan.address, &looking.public, &sender) {
            (None, _, _) => Seen::StoryGone,
            _ if left < IMAGE_MIN_LEFT || room == 0 => Seen::StoryUnread,
            (Some(url), Some(public), Some(sender)) => {
                match super::super::story::StoryPermit::try_take() {
                    Some(_permit) => {
                        let fetch = sender.fetch_story_image(public, url, room);
                        match tokio::time::timeout(left.min(IMAGE_TIMEOUT), fetch).await {
                            Ok(read) => story_read(read),
                            Err(_) => Seen::StoryUnread,
                        }
                    }
                    None => Seen::StoryUnread,
                }
            }
            _ => Seen::StoryUnread,
        };
        match &read {
            Seen::Story(image) => total += image.data.len(),
            Seen::StoryUnread => warn(Some(ws), "story_unread"),
            _ => {}
        }
        seen.insert(plan.message, vec![read]);
    }
    seen
}

//! A file opened for a person or an agent, whole or a part at a time.

use super::*;

/// The characters of a document's text one answer holds unless `length` says otherwise, and the
/// most it may say.
pub const TEXT_CHARS: u64 = 30_000;
pub const MAX_TEXT_SLICE: u64 = 100_000;
/// The bytes of a file one answer holds at most (and unless `length` says fewer): a larger file
/// is read in slices.
pub const MAX_FILE_SLICE: u64 = 4 * 1024 * 1024;

/// `inbox.message_media`'s input (besides the message's id): which of its files, from 0, and, for
/// an agent, how it is handed over. The panel is always handed an address, whatever the rest says.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaInput {
    #[serde(default)]
    pub index: Option<u32>,
    /// What to hand over: the content (the default) or the file's own bytes.
    #[serde(default, rename = "as")]
    pub form: Option<Form>,
    /// Page of a PDF, from 1, to hand over as an image.
    #[serde(default)]
    pub page: Option<u32>,
    /// Where to start: characters of a document's text, bytes of a file.
    #[serde(default)]
    pub offset: Option<u64>,
    /// How much to hand over at most, in the same unit.
    #[serde(default)]
    pub length: Option<u64>,
}

/// How an agent is handed a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// To be read: an image as an image, a document as its text.
    #[default]
    Content,
    /// The file itself, of any kind, in slices.
    File,
}

/// Whether the caller is handed an address (the panel) or the file's content (an agent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Address,
    Content,
}

/// A file [`open`] hands out.
#[derive(Debug, Serialize)]
pub struct Opened {
    pub message_id: MessageId,
    #[serde(flatten)]
    pub attachment: AttachmentView,
    /// A short-lived address of the workspace's own: inline for an image, an audio or a video (an
    /// audio's and a video's served by byte range, so a player can seek), a download for a
    /// document or an email's other file. Absent when the image itself is handed over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub expires_at: Option<OffsetDateTime>,
    /// A document's text, for an agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<DocumentPart>,
    /// Which page of a PDF the image beside this answer is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<PagePart>,
    /// Which bytes of the file are beside this answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<FilePart>,
    /// Why the file's content could not be read as text (`unsupported`, `password_protected`,
    /// `damaged`, `busy`): its bytes are still there with `as: "file"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<&'static str>,
    /// The image, base64 and its type, for an agent (taken out of the answer and handed over as
    /// image content).
    #[serde(skip)]
    pub image: Option<(String, String)>,
    /// The file's bytes, base64 and its type, for an agent (taken out of the answer and handed
    /// over as an embedded resource).
    #[serde(skip)]
    pub blob: Option<(String, String)>,
}

/// A slice of a document's text.
#[derive(Debug, Serialize)]
pub struct DocumentPart {
    /// `pdf`, `word`, `spreadsheet`, `presentation` or `text`.
    pub format: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<u32>,
    /// It has no text of its own (a scan): its pages are to be looked at one by one, with `page`.
    pub scanned: bool,
    pub text: String,
    pub offset: u64,
    pub total_chars: u64,
    /// Where the rest starts; absent when this is the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u64>,
    /// The document goes on past the most text that is read of one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

/// A page of a PDF, handed over as an image.
#[derive(Debug, Serialize)]
pub struct PagePart {
    pub number: u32,
    pub pages: u32,
    pub width: u32,
    pub height: u32,
}

/// A slice of a file's bytes.
#[derive(Debug, Serialize)]
pub struct FilePart {
    pub offset: u64,
    pub length: u64,
    pub total_bytes: u64,
    /// Of the whole file, lowercase hex: what the joined slices must come to.
    pub sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u64>,
}

/// The file at `index` (0 when absent) of message `message`, for a caller who may read its
/// conversation (`inbox.work`); see `media`'s docs. Writes `inbox.media.opened`.
pub async fn open(
    deps: &Deps,
    ctx: &Ctx,
    message: MessageId,
    input: MediaInput,
    hand: Hand,
) -> Result<Opened, AppError> {
    ctx.require(Permission::InboxWork)?;
    let index = input.index.unwrap_or(0);
    let form = input.form.unwrap_or_default();
    if form == Form::File && input.page.is_some() {
        return Err(refused_input(
            "page",
            "a page is content: leave out as, or say as: content",
        ));
    }
    if input.length == Some(0) {
        return Err(refused_input("length", "at least 1"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let found = r
        .messages()
        .get(message)
        .await?
        .ok_or_else(|| AppError::not_found("no such message"))?;
    r.conversations()
        .get(found.conversation_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such message"))?;
    let mail = r.mail_files().for_messages(&[message]).await?;
    let media = r.message_media().for_messages(&[message]).await?;
    let listed = views(message, &mail, &media);
    let attachment = listed
        .into_iter()
        .find(|a| a.index == index)
        .ok_or_else(|| AppError::not_found("no such file"))?;
    let file = match (attachment.state, attachment.file_id) {
        (
            AttachmentState::Stored | AttachmentState::Attached | AttachmentState::Staged,
            Some(f),
        ) => f,
        _ => return Err(unavailable(&attachment)),
    };
    // What an agent is handed: the file's bytes when it asks for them; an image within the size
    // it may be handed; a document to read. A sound, a video and a larger image are an address
    // (and their bytes, when asked for).
    let given = match (hand, form, attachment.kind) {
        (Hand::Address, ..) => "address",
        (Hand::Content, Form::File, _) => "file",
        (_, _, AttachmentKind::Image)
            if attachment
                .size_bytes
                .is_some_and(|size| size <= MAX_IMAGE_BYTES) =>
        {
            "content"
        }
        (_, _, AttachmentKind::Document | AttachmentKind::File) => "content",
        _ => "address",
    };
    super::super::record(
        r.as_mut(),
        ctx,
        "inbox.media.opened",
        "message",
        message,
        json!({
            "message_id": message,
            "index": index,
            "kind": attachment.kind,
            "as": given,
        }),
    )
    .await?;
    r.commit().await?;
    let mut opened = Opened {
        message_id: message,
        attachment,
        url: None,
        expires_at: None,
        document: None,
        page: None,
        file: None,
        unreadable: None,
        image: None,
        blob: None,
    };
    if given != "address" {
        let bytes = deps.files.read(ctx.workspace_id, file).await?.bytes;
        if given == "file" {
            slice(&mut opened, &bytes, &input)?;
        } else if let Some(kind) = ImageType::sniff(&bytes)
            .filter(|_| bytes.len() as u64 <= MAX_IMAGE_BYTES && input.page.is_none())
        {
            opened.image = Some((base64(&bytes), kind.mime().to_owned()));
            return Ok(opened);
        } else if opened.attachment.kind == AttachmentKind::Image {
            return Err(AppError::internal("a stored image is not one"));
        } else {
            read_document(deps, &mut opened, bytes, &input).await?;
        }
    } else if hand == Hand::Content && input.page.is_some() {
        return Err(unreadable(DocumentError::Unsupported));
    }
    let expires = ctx.now + Duration::minutes(URL_MINUTES);
    let url = match opened.attachment.kind {
        AttachmentKind::Image => {
            deps.files
                .device_url(ctx.workspace_id, file, expires)
                .await?
        }
        AttachmentKind::Audio | AttachmentKind::Video => {
            deps.files
                .preview_url(ctx.workspace_id, file, expires)
                .await?
        }
        AttachmentKind::Document | AttachmentKind::File => {
            deps.files
                .attachment_url(ctx.workspace_id, file, expires)
                .await?
        }
    };
    opened.url = Some(url.to_string());
    opened.expires_at = Some(expires);
    Ok(opened)
}

pub(super) fn refused_input(field: &str, message: &str) -> AppError {
    AppError::validation(message, json!({ "field": field }))
}

pub(in crate::usecases::inbox) fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The asked slice of a file's bytes ([`MAX_FILE_SLICE`] at most), and what it is of.
pub(in crate::usecases::inbox) fn cut_bytes(
    bytes: &[u8],
    offset: Option<u64>,
    length: Option<u64>,
) -> Result<(FilePart, Vec<u8>), AppError> {
    let total = bytes.len() as u64;
    let start = offset.unwrap_or(0);
    if start > total || (start == total && total > 0) {
        return Err(refused_input("offset", "past the end of the file"));
    }
    let length = length.unwrap_or(MAX_FILE_SLICE).min(MAX_FILE_SLICE);
    let end = start.saturating_add(length).min(total);
    let part = usize::try_from(start)
        .ok()
        .zip(usize::try_from(end).ok())
        .and_then(|(a, b)| bytes.get(a..b))
        .ok_or_else(|| AppError::internal("a slice outside its file"))?;
    Ok((
        FilePart {
            offset: start,
            length: end - start,
            total_bytes: total,
            sha256: super::super::original::sha256(bytes),
            next_offset: (end < total).then_some(end),
        },
        part.to_vec(),
    ))
}

/// Puts the asked slice of the file's bytes in `opened`.
pub(super) fn slice(opened: &mut Opened, bytes: &[u8], input: &MediaInput) -> Result<(), AppError> {
    let (part, data) = cut_bytes(bytes, input.offset, input.length)?;
    opened.file = Some(part);
    let mime = opened
        .attachment
        .mime
        .clone()
        .or_else(|| ImageType::sniff(bytes).map(|t| t.mime().to_owned()))
        .or_else(|| {
            bytes
                .starts_with(b"%PDF-")
                .then(|| "application/pdf".to_owned())
        })
        .unwrap_or_else(|| OCTET_STREAM.to_owned());
    opened.blob = Some((base64(&data), mime));
    Ok(())
}

/// Puts the document's text in `opened`, or one of its pages as an image: the page asked for, and
/// a scan's first, which has no text to read. A file that is no document says why it was not
/// read; a page that cannot be drawn is an error.
pub(super) async fn read_document(
    deps: &Deps,
    opened: &mut Opened,
    bytes: Vec<u8>,
    input: &MediaInput,
) -> Result<(), AppError> {
    let mut page = input.page;
    let mut scan = None;
    if page.is_none() {
        let read = match deps.documents.text(bytes.clone()).await {
            Ok(read) => read,
            Err(e) => {
                opened.unreadable = Some(e.key());
                return Ok(());
            }
        };
        let total = read.text.chars().count() as u64;
        let offset = input.offset.unwrap_or(0);
        if offset > total {
            return Err(refused_input("offset", "past the end of the text"));
        }
        let length = input.length.unwrap_or(TEXT_CHARS).min(MAX_TEXT_SLICE);
        let end = offset.saturating_add(length).min(total);
        let text = read
            .text
            .chars()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(usize::try_from(end - offset).unwrap_or(usize::MAX))
            .collect();
        opened.document = Some(DocumentPart {
            format: read.format.key(),
            pages: read.pages,
            scanned: read.scanned,
            text,
            offset,
            total_chars: total,
            next_offset: (end < total).then_some(end),
            cut: read.cut,
        });
        if !read.scanned {
            return Ok(());
        }
        page = Some(1);
        scan = Some(());
    }
    let number = page.unwrap_or(1);
    let limit = usize::try_from(MAX_IMAGE_BYTES).unwrap_or(usize::MAX);
    match deps.documents.page(bytes, number, limit).await {
        Ok(drawn) => {
            opened.page = Some(PagePart {
                number,
                pages: drawn.pages,
                width: drawn.width,
                height: drawn.height,
            });
            opened.image = Some((base64(&drawn.png), "image/png".to_owned()));
            Ok(())
        }
        Err(e) if scan.is_some() => {
            opened.unreadable = Some(e.key());
            Ok(())
        }
        Err(e) => Err(unreadable(e)),
    }
}

/// `CONFLICT` `unreadable`: the page asked for cannot be drawn, and why.
pub(super) fn unreadable(e: DocumentError) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "the page cannot be shown".into(),
        details: json!({
            "reason": "unreadable",
            "why": e.key(),
            "pages": match e {
                DocumentError::NoSuchPage { pages } => Some(pages),
                _ => None,
            },
        }),
    }
}

/// `CONFLICT` `media_unavailable` for a file that is not there to open: its state and why.
pub(super) fn unavailable(a: &AttachmentView) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "the file is not available".into(),
        details: json!({
            "reason": "media_unavailable",
            "state": a.state,
            "why": a.reason,
        }),
    }
}

//! Chat media (migrations `0055_message_media`, `0061_chat_files_every_channel`): the files
//! (images, stickers and GIFs among them; voice messages and other audio; videos; documents)
//! people send on the Meta chat channels (WhatsApp Cloud, Instagram, Messenger), kept so the
//! people and agents who read a conversation see them: a customer's, and the provider's echo of
//! one the business sent from its phone (the WhatsApp Business app, the Instagram and Messenger
//! apps).
//!
//! - **Recorded with the message, fetched apart.** When the consumer stores a message that
//!   carries files it records each `pending` (`record`), in the message's own transaction and
//!   without calling the provider: a message is never held up by its file. A WhatsApp file is
//!   found by the provider's media id; an Instagram or Messenger one by the address its inbound
//!   event names (`messaging.message.attachments[].payload.url`), which is never copied onto the
//!   row: the job reads it from the stored event, so the person's erasure (which masks the event)
//!   removes it too. The `inbox_media` job ([`run_workspace`]) fetches each outside any
//!   transaction, retrying a failure after a backoff ([`BACKOFF_MINUTES`], at most
//!   [`MAX_ATTEMPTS`] attempts): by media id through the provider's media API with the
//!   capability's own credential (`MessagingSender::fetch_media`), or by the event's address
//!   (`MessagingSender::fetch_webhook_media`). An address is followed only because it came in a
//!   signature-verified Meta webhook (the only way a Meta event is stored), and the adapter
//!   follows it only on one of Meta's media hosts, over HTTPS, with no credential; when it no
//!   longer serves the file the adapter may ask Meta for the message again for a fresh one.
//!   A story mention, a reply to the business's story and a story shared in the chat (`ig_story`,
//!   the business's or a customer's) are never fetched: Meta lets no one keep a story's media.
//!   Its message says what it was (`story` reads it on demand).
//! - **Checked by its bytes.** The declared type is never trusted ([`check`]): an image must be a
//!   JPEG, PNG, WebP or GIF by its first bytes, at most [`MAX_CHAT_IMAGE_BYTES`], at most
//!   [`MAX_SIDE`] pixels on a side and [`MAX_PIXELS`] in all (read from its header, never
//!   decoded); an audio an Ogg, MP3, MP4/M4A, AAC, AMR or WAV file, at most [`MAX_AUDIO_BYTES`];
//!   a video an MP4, QuickTime, 3GP or WebM file, at most [`MAX_VIDEO_BYTES`]; a document a PDF,
//!   an image, an Office file (a ZIP or a legacy Office file the provider names as one), or plain
//!   UTF-8 text the provider names as text, CSV or a vCard (never markup), at most
//!   [`MAX_DOCUMENT_BYTES`]. A workspace keeps at most [`MAX_DAILY_BYTES`] of chat files from the
//!   provider a day (a file past it waits, its media id kept). What is refused is recorded
//!   `failed` with why, never stored.
//! - **Kept, then let go.** A stored image, audio or video keeps its type in the file store
//!   (shown or played inline, through a short-lived signed address of the workspace's own; an
//!   audio or a video by byte range, so it can be sought); a document is kept as
//!   `application/octet-stream` and only ever handed out as a download. A file from the provider
//!   (a customer's or an echo's) goes [`RETENTION`] after it was stored (the inbound attachments'
//!   retention, design 2026-10-30 D21/D26: an echo is the conversation's file as much as the
//!   customer's), with the person's erasure, or with the store's sweep once no row keeps it. The
//!   row stays `deleted`, so the thread says the file was there and why it is gone.
//! - **Opened under the conversation's permission, recorded.** [`open`] answers a file of a
//!   message to whoever may read the conversation (`inbox.work`): to the panel a signed address
//!   that lives [`URL_MINUTES`] minutes; to an agent, which may not reach that address, the
//!   content: an image itself (at most [`MAX_IMAGE_BYTES`]), a document's text in slices, a PDF's
//!   page as an image (a scan's, which has no text), and any file's own bytes when it asks for
//!   them ([`Form::File`]). Each opening writes `inbox.media.opened`.
//!   A file that is not there to open is `CONFLICT` `media_unavailable`, saying why.
//! - **Older messages.** A message stored before its channel's files were kept has no row; the
//!   first read of its page records them when its event still names them (`backfill`), and the
//!   job fetches them if the provider still serves them (`failed` `expired` when it does not). A
//!   chat message stored then with no text at all (an Instagram or Messenger attachment, a
//!   WhatsApp place, contact card, order or form reply) is given its marker then too
//!   (`MessageRepo::fill_blank_body`), so the thread says what it carried.
//! - **Deleted by its sender.** A message its sender deleted after it was sent (`consumer`) keeps
//!   no file: its rows end `deleted` (`unsent`) and their bytes go.
//! - **Sent.** A reply or a send may carry the team's own files, studio uploads or library
//!   materials of any kind (`sendable_file`): what a file is comes from its bytes
//!   ([`sniff_sent`]), the channel's table decides whether and as what it goes
//!   ([`channel_takes`]), nothing is transcoded. A chat file is fetched by the provider from an
//!   address of the file store signed for that one send and that one file ([`SEND_URL_MINUTES`]);
//!   an email carries its files as attachments. What went is an outbound row of its message
//!   (`upload` or `material`, `stored`, of the kind its bytes are), on an email's message too, so
//!   the person's erasure follows one rule for both: an upload sent only to them goes, a library
//!   material stays under the library's rules.
//!
//! No log line, ledger entry or error names a file, an address, a token or a media id: codes only.

use std::time::Duration as StdDuration;

use base64::Engine as _;
use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_connector::ConnectorError;
use jt_inbox::{Direction, Message, MessageId};
use jt_studio::FileId;
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::attachments::{AttachmentKind, AttachmentState, AttachmentView};
use super::consumer::{AUDIO_MARKER, DOCUMENT_MARKER, IMAGE_MARKER, STICKER_MARKER, VIDEO_MARKER};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::connectors::{MediaUpload, OutboundFileKind, WebhookMedia};
use crate::ports::documents::DocumentError;
use crate::ports::mail_files::MailFileRow;
use crate::ports::message_media::{
    MAX_MEDIA_PER_MESSAGE, MAX_PROVIDER_MEDIA_ID, MediaDirection, MediaKind, MediaLocator,
    MediaReason, MediaSource, MediaState, MessageMediaRow,
};
use crate::ports::reply_model::ImageType;
use crate::usecases::Deps;
use crate::usecases::connector::{adapter_public, open_credential};
use crate::usecases::files::OCTET_STREAM;

/// The most bytes of an image an agent is handed as image content, and of an image sent to a
/// customer: WhatsApp's own limit for an image.
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
/// The most bytes a chat image (a sticker, a GIF) may hold here: Instagram's limit for an image
/// in a direct message (WhatsApp's is 5 MB, a WhatsApp sticker's 500 KB).
pub const MAX_CHAT_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
/// The most bytes a chat audio (a voice message) may hold here: WhatsApp's limit for an audio.
pub const MAX_AUDIO_BYTES: u64 = 16 * 1024 * 1024;
/// The most bytes a chat video may hold here: Instagram's limit for a video in a direct message
/// (WhatsApp's is 16 MB). The file store keeps no chat file larger
/// (`usecases::files::CHAT_LIMIT`).
pub const MAX_VIDEO_BYTES: u64 = crate::usecases::files::CHAT_LIMIT;
/// The most bytes a chat document may hold here: an email attachment's limit.
pub const MAX_DOCUMENT_BYTES: u64 = super::attachments::MAX_INBOUND_FILE_BYTES;
/// The longest side an image may have, in pixels.
pub const MAX_SIDE: u32 = 12_000;
/// The most pixels an image may have in all (width times height).
pub const MAX_PIXELS: u64 = 40_000_000;
/// The most bytes of customers' chat files a workspace keeps in a day (the 24 hours before).
pub const MAX_DAILY_BYTES: u64 = super::attachments::MAX_INBOUND_DAILY_BYTES;
/// How long a customer's file is kept once stored (design 2026-10-30 D21/D26: inbound
/// attachments are kept 180 days). The owner may shorten it; nothing keeps a file longer.
pub const RETENTION: Duration = Duration::days(180);
/// How long a file waits when the workspace's day of chat files is spent ([`MAX_DAILY_BYTES`]).
pub const DAILY_LIMIT_WAIT: Duration = Duration::hours(1);
/// The most fetches of one file; then it is `failed` `unavailable`.
pub const MAX_ATTEMPTS: u32 = 5;
/// The wait after each failed fetch, in minutes (the last repeats).
pub const BACKOFF_MINUTES: [i64; 4] = [1, 10, 60, 360];
/// The most files one workspace's turn of the job fetches.
pub const RUN_PER_WORKSPACE: u32 = 20;
/// The most stored files one workspace's turn of the job lets go of past their retention.
pub const PURGE_PER_WORKSPACE: u32 = 200;
/// How long one fetch may take.
pub const FETCH_TIMEOUT: StdDuration = StdDuration::from_secs(30);
/// How long an address [`open`] hands out lives.
pub const URL_MINUTES: i64 = 10;
/// The Office types a document may be (a ZIP by its bytes, named as one of these).
pub const OFFICE_TYPES: [&str; 3] = [
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
];
/// The legacy Office types a document may be (a compound file by its bytes, named as one of
/// these): `.doc`, `.xls`, `.ppt`.
pub const LEGACY_OFFICE_TYPES: [&str; 3] = [
    "application/msword",
    "application/vnd.ms-excel",
    "application/vnd.ms-powerpoint",
];
/// The text types a document may be (plain UTF-8 text by its bytes, never markup, named as one
/// of these; a vCard must also begin as one): plain text, CSV, a contact card.
pub const TEXT_TYPES: [&str; 4] = ["text/plain", "text/csv", "text/vcard", "text/x-vcard"];

/// The most bytes a chat file of `kind` may hold here.
pub fn max_bytes(kind: MediaKind) -> u64 {
    match kind {
        MediaKind::Image => MAX_CHAT_IMAGE_BYTES,
        MediaKind::Audio => MAX_AUDIO_BYTES,
        MediaKind::Video => MAX_VIDEO_BYTES,
        MediaKind::Document => MAX_DOCUMENT_BYTES,
    }
}

// ---------------------------------------------------------------------------------------------
// The checks
// ---------------------------------------------------------------------------------------------

/// What [`check`] found a file to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The type its bytes are.
    pub mime: String,
    /// An image's size in pixels.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// The type `data` is, for a file of `kind` the provider named `declared` (see the module docs
/// for what each kind may be): never what it is called, always what its bytes are, within
/// [`max_bytes`] of its kind. What does not pass answers why.
pub fn check(kind: MediaKind, declared: &str, data: &[u8]) -> Result<Checked, MediaReason> {
    if data.len() as u64 > max_bytes(kind) {
        return Err(MediaReason::TooLarge);
    }
    let found = |mime: &str| Checked {
        mime: mime.to_owned(),
        width: None,
        height: None,
    };
    match kind {
        MediaKind::Audio => return audio_type(data).map(found).ok_or(MediaReason::NotAllowed),
        MediaKind::Video => return video_type(data).map(found).ok_or(MediaReason::NotAllowed),
        MediaKind::Image | MediaKind::Document => {}
    }
    if let Some(image) = ImageType::sniff(data) {
        let (width, height) = image_size(data).ok_or(MediaReason::NotAllowed)?;
        if width > MAX_SIDE
            || height > MAX_SIDE
            || u64::from(width) * u64::from(height) > MAX_PIXELS
        {
            return Err(MediaReason::TooManyPixels);
        }
        return Ok(Checked {
            mime: image.mime().to_owned(),
            width: Some(width),
            height: Some(height),
        });
    }
    if kind == MediaKind::Image {
        return Err(MediaReason::NotAllowed);
    }
    if data.starts_with(b"%PDF-") {
        return Ok(found("application/pdf"));
    }
    let declared = declared.trim().to_ascii_lowercase();
    if data.starts_with(b"PK\x03\x04") && OFFICE_TYPES.contains(&declared.as_str()) {
        return Ok(found(&declared));
    }
    if data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
        && LEGACY_OFFICE_TYPES.contains(&declared.as_str())
    {
        return Ok(found(&declared));
    }
    if TEXT_TYPES.contains(&declared.as_str()) && plain_text(data) {
        let vcard = declared.ends_with("vcard");
        if !vcard {
            return Ok(found(&declared));
        }
        let start = String::from_utf8_lossy(&data[..data.len().min(32)]).to_ascii_uppercase();
        if start
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with("BEGIN:VCARD")
        {
            return Ok(found("text/vcard"));
        }
    }
    Err(MediaReason::NotAllowed)
}

/// What an email's file is by its bytes, when it is one the inbox shows or plays: an image, an
/// audio or a video exactly as [`check`] takes a chat file of that kind (the same types, the same
/// bounds of bytes and pixels; the name and the declared type count for nothing). `None` for
/// every other file, which stays a download (an HTML page, an SVG drawing, a PDF among them).
pub fn shown_type(data: &[u8]) -> Option<Checked> {
    let kind = if ImageType::sniff(data).is_some() {
        MediaKind::Image
    } else if audio_type(data).is_some() {
        MediaKind::Audio
    } else if video_type(data).is_some() {
        MediaKind::Video
    } else {
        return None;
    };
    check(kind, "", data).ok()
}

/// Whether `data` is plain text: UTF-8 (a byte order mark allowed), not empty, with no control
/// character but a tab, a line's end or a page break, and not markup (its first character that
/// is not a space is not `<`), so neither HTML nor SVG nor XML passes as text.
fn plain_text(data: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}');
    !text.trim().is_empty()
        && !text.trim_start().starts_with('<')
        && text
            .chars()
            .all(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r' | '\u{c}'))
}

/// The major brand of `data`'s `ftyp` box (an ISO base media file: MP4, M4A, QuickTime, 3GP),
/// and every brand it names; `None` for a file that does not start with one.
fn ftyp(data: &[u8]) -> Option<([u8; 4], Vec<[u8; 4]>)> {
    if data.get(4..8)? != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
    let end = if size >= 16 { size.min(data.len()) } else { 16 };
    let payload = data.get(8..end)?;
    let major: [u8; 4] = payload.get(..4)?.try_into().ok()?;
    let brands = std::iter::once(major)
        .chain(
            payload
                .get(8..)
                .unwrap_or_default()
                .chunks_exact(4)
                .filter_map(|b| b.try_into().ok()),
        )
        .collect();
    Some((major, brands))
}

/// The brands an `ftyp` box of an audio file names (its major brand or a compatible one): M4A and
/// M4B, and the ISO and MP4 brands Messenger's voice clips (an MP4 holding sound alone) and
/// WhatsApp's audio carry. An image's (HEIC, AVIF) or QuickTime's never makes it an audio.
pub const AUDIO_BRANDS: [&[u8; 4]; 10] = [
    b"M4A ", b"M4B ", b"M4P ", b"isom", b"iso2", b"mp41", b"mp42", b"dash", b"3gp4", b"3gp5",
];

/// The length of the MPEG audio frame (Layer III, MPEG 1, 2 or 2.5) whose header starts `b`;
/// `None` for a header that is not one (a reserved version, layer, bit rate or sample rate).
fn mp3_frame(b: &[u8]) -> Option<usize> {
    const MPEG1: [u32; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const MPEG2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let (h1, h2) = (*b.get(1)?, *b.get(2)?);
    if *b.first()? != 0xFF || h1 & 0xE0 != 0xE0 || (h1 >> 1) & 0x03 != 0x01 {
        return None;
    }
    let version = (h1 >> 3) & 0x03;
    let rate = usize::from(h2 >> 4);
    let sample = usize::from((h2 >> 2) & 0x03);
    if version == 1 || rate == 0 || rate == 15 || sample == 3 {
        return None;
    }
    let base = [44_100u32, 48_000, 32_000][sample];
    let (kbps, hz, factor) = match version {
        3 => (MPEG1[rate], base, 144),
        2 => (MPEG2[rate], base / 2, 72),
        _ => (MPEG2[rate], base / 4, 72),
    };
    let padding = u32::from((h2 >> 1) & 0x01);
    usize::try_from(factor * kbps * 1000 / hz + padding).ok()
}

/// The length of the ADTS frame (an AAC stream's) whose header starts `b`; `None` for a header
/// that is not one.
fn adts_frame(b: &[u8]) -> Option<usize> {
    if *b.first()? != 0xFF || *b.get(1)? & 0xF6 != 0xF0 {
        return None;
    }
    let len = (usize::from(*b.get(3)? & 0x03) << 11)
        | (usize::from(*b.get(4)?) << 3)
        | (usize::from(*b.get(5)?) >> 5);
    (len >= 7).then_some(len)
}

/// Whether `data` starts with two frames of a stream `frame` reads, the second right after the
/// first: one frame header alone is two bytes any file may hold.
fn two_frames(data: &[u8], frame: fn(&[u8]) -> Option<usize>) -> bool {
    frame(data).is_some_and(|len| data.get(len..).and_then(frame).is_some())
}

/// The audio type `data` is by its first bytes: Ogg (Opus or Vorbis, WhatsApp's voice
/// messages), AMR, WAV, MP3 (with its ID3 tag, or two Layer III frames one after the other), AAC
/// (two ADTS frames), or MP4/M4A (an `ftyp` box naming one of [`AUDIO_BRANDS`]: Messenger's voice
/// clips are MP4); `None` for anything else.
pub fn audio_type(data: &[u8]) -> Option<&'static str> {
    let b = data;
    if b.starts_with(b"OggS") {
        Some("audio/ogg")
    } else if b.starts_with(b"#!AMR") {
        Some("audio/amr")
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE") {
        Some("audio/wav")
    } else if b.starts_with(b"ID3") || two_frames(b, mp3_frame) {
        Some("audio/mpeg")
    } else if two_frames(b, adts_frame) {
        Some("audio/aac")
    } else if mp4_audio(b) {
        Some("audio/mp4")
    } else {
        None
    }
}

/// Whether `data` starts with an `ftyp` box naming one of [`AUDIO_BRANDS`].
fn mp4_audio(data: &[u8]) -> bool {
    ftyp(data).is_some_and(|(_, brands)| brands.iter().any(|b| AUDIO_BRANDS.contains(&b)))
}

/// Whether `data` starts with an EBML header whose document type is WebM (`webm`, within its
/// first bytes).
fn webm(data: &[u8]) -> bool {
    data.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
        && data[..data.len().min(64)].windows(4).any(|w| w == b"webm")
}

/// The video type `data` is by its first bytes: QuickTime (an `ftyp` box whose major brand is
/// `qt  `), 3GP (one whose major brand is a 3GPP one), MP4 (one the file store takes as an MP4:
/// studio's own check, `studio::files::validate_head`), or WebM (an EBML header of the `webm`
/// document type); `None` for anything else.
pub fn video_type(data: &[u8]) -> Option<&'static str> {
    use crate::usecases::studio::files::{QUICKTIME, validate_head};
    if webm(data) {
        return Some("video/webm");
    }
    let (major, brands) = ftyp(data)?;
    let size = data.len() as u64;
    if &major == b"qt  " {
        return validate_head(QUICKTIME, "video.mov", size, data)
            .is_ok()
            .then_some(QUICKTIME);
    }
    if major.starts_with(b"3g") {
        return Some("video/3gpp");
    }
    if validate_head("video/mp4", "video.mp4", size, data).is_ok() {
        return Some("video/mp4");
    }
    (brands.iter().any(|b| b == b"qt  ")
        && validate_head(QUICKTIME, "video.mov", size, data).is_ok())
    .then_some(QUICKTIME)
}

/// Whether `data` is of the chat type `mime` (one of `usecases::files::CHAT_TYPES`) by its
/// first bytes, as [`audio_type`] and [`video_type`] find it: what the file store checks a chat
/// file it is given by.
pub fn bytes_are(mime: &str, data: &[u8]) -> bool {
    match mime {
        "video/3gpp" | "video/webm" => video_type(data) == Some(mime),
        "audio/mp4" => mp4_audio(data),
        _ => audio_type(data) == Some(mime),
    }
}

/// The width and height a JPEG, PNG, WebP or GIF image declares in its header (nothing is
/// decoded); `None` for another type, a header that is cut short, or a side of zero.
pub fn image_size(data: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| -> Option<u32> {
        Some(u32::from(u16::from_be_bytes(
            data.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let le16 = |at: usize| -> Option<u32> {
        Some(u32::from(u16::from_le_bytes(
            data.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let le24 = |at: usize| -> Option<u32> {
        let b = data.get(at..at + 3)?;
        Some(u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16))
    };
    let size = match ImageType::sniff(data)? {
        // A GIF's logical screen: its width, then its height.
        ImageType::Gif => (le16(6)?, le16(8)?),
        ImageType::Png => {
            if data.get(12..16)? != b"IHDR" {
                return None;
            }
            let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
            let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
            (w, h)
        }
        ImageType::Webp => match data.get(12..16)? {
            b"VP8 " => {
                if data.get(23..26)? != [0x9d, 0x01, 0x2a] {
                    return None;
                }
                (le16(26)? & 0x3fff, le16(28)? & 0x3fff)
            }
            b"VP8L" => {
                if *data.get(20)? != 0x2f {
                    return None;
                }
                let bits = u32::from_le_bytes(data.get(21..25)?.try_into().ok()?);
                ((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
            }
            b"VP8X" => (le24(24)? + 1, le24(27)? + 1),
            _ => return None,
        },
        ImageType::Jpeg => {
            let mut at = 2;
            loop {
                // A marker: one or more 0xFF, then its code.
                if *data.get(at)? != 0xFF {
                    return None;
                }
                while *data.get(at)? == 0xFF {
                    at += 1;
                }
                let marker = *data.get(at)?;
                at += 1;
                match marker {
                    // Markers without a length.
                    0x01 | 0xD0..=0xD8 => continue,
                    // The start of the scan or the image's end before any frame: no size.
                    0xD9 | 0xDA => return None,
                    // A start of frame (not DHT, JPG or DAC): precision, height, width.
                    0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                        break (be16(at + 5)?, be16(at + 3)?);
                    }
                    _ => {
                        let len = be16(at)? as usize;
                        if len < 2 {
                            return None;
                        }
                        at += len;
                    }
                }
            }
        }
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

// ---------------------------------------------------------------------------------------------
// Recording
// ---------------------------------------------------------------------------------------------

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
fn media_id_ok(id: &str) -> bool {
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
    let declared_mime = super::attachments::record_mime(body["mime_type"].as_str().unwrap_or(""));
    let filename = match kind {
        MediaKind::Document => {
            super::attachments::record_name(body["filename"].as_str().unwrap_or(""))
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
fn attachment_kind(a: &Value) -> Option<MediaKind> {
    Some(match a["type"].as_str()? {
        "image" | "sticker" | "share" | "ig_post" => MediaKind::Image,
        "video" | "reel" | "ig_reel" => MediaKind::Video,
        "audio" => MediaKind::Audio,
        "file" => MediaKind::Document,
        _ => return None,
    })
}

/// The address Instagram or Messenger attachment `a` names (`payload.url`), when it names one.
fn attachment_url(a: &Value) -> Option<&str> {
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
    if super::consumer::masked_by_erasure(payload) {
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
    if super::consumer::masked_by_erasure(payload) {
        return None;
    }
    attachment_url(&payload["messaging"]["message"]["attachments"][usize::from(position)])
        .map(str::to_owned)
}

/// The files the event `payload` of a chat message names, whatever its channel: a customer's
/// WhatsApp message (`message`), the WhatsApp Business app's echo (`echo`), an Instagram or
/// Messenger message or echo (`messaging`), or a TikTok direct message (`super::tiktok::files`).
/// None once the sender was erased.
pub(crate) fn event_files(payload: &Value) -> Vec<InboundFile> {
    if super::consumer::masked_by_erasure(payload) {
        return Vec::new();
    }
    if super::tiktok::is_dm(payload) {
        return super::tiktok::files(payload);
    }
    if super::telegram::is_message(payload) {
        return super::telegram::files(payload);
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

fn pending_row(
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
fn may_carry_files(body: &str, kind: &str) -> bool {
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
async fn file_capability(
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
        if super::consumer::masked_by_erasure(&event.payload) {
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
            && let Some(body) = super::consumer::event_body(&event.payload)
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
            super::consumer::marker_of(first),
            Some(super::consumer::SHARED_POST_MARKER | super::consumer::REEL_MARKER)
        ) {
            continue;
        }
        let linked = rest
            .lines()
            .next()
            .is_some_and(|second| super::consumer::page_link(second).as_deref() == Some(second));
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
        if super::consumer::masked_by_erasure(&event.payload) {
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
        let Some(read) = super::consumer::event_body(&event.payload) else {
            continue;
        };
        let Some((marker, after)) = read.split_once('\n') else {
            continue;
        };
        let (link, _) = after.split_once('\n').unwrap_or((after, ""));
        if marker != first || super::consumer::page_link(link).as_deref() != Some(link) {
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
        .map(super::attachments::mail_view);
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
fn media_view(row: &MessageMediaRow) -> AttachmentView {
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

// ---------------------------------------------------------------------------------------------
// Opening a file
// ---------------------------------------------------------------------------------------------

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
/// conversation (`inbox.work`); see the module docs. Writes `inbox.media.opened`.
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
    super::record(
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

fn refused_input(field: &str, message: &str) -> AppError {
    AppError::validation(message, json!({ "field": field }))
}

pub(super) fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The asked slice of a file's bytes ([`MAX_FILE_SLICE`] at most), and what it is of.
pub(super) fn cut_bytes(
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
            sha256: super::original::sha256(bytes),
            next_offset: (end < total).then_some(end),
        },
        part.to_vec(),
    ))
}

/// Puts the asked slice of the file's bytes in `opened`.
fn slice(opened: &mut Opened, bytes: &[u8], input: &MediaInput) -> Result<(), AppError> {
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
async fn read_document(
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
fn unreadable(e: DocumentError) -> AppError {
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
fn unavailable(a: &AttachmentView) -> AppError {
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

// ---------------------------------------------------------------------------------------------
// Sending files
// ---------------------------------------------------------------------------------------------
//
// A reply or a send (`inbox.reply`, `inbox.send`) may carry files: studio uploads or library
// materials. What a file is comes from its bytes alone ([`sniff_sent`], the sniffers reading
// uses), and the channel's table ([`channel_takes`]) decides whether and as what it goes; nothing
// is transcoded. The provider fetches a chat file from an address of the file store signed for
// that one send and that one file (`FileStore::send_url`, [`SEND_URL_MINUTES`]); an email carries
// its files as MIME attachments read from the store when it goes out.

/// The chat channels a file is sent on (`MessagingSender::send_file`); email carries files as
/// attachments ([`MAIL_FILES_KIND`]). Every other channel (SMS, a public conversation) takes none.
pub const FILE_CHANNELS: [&str; 4] = ["whatsapp_cloud", "instagram_dm", "messenger", "telegram"];
/// The chat channels a file is sent on by handing the provider its bytes
/// (`MessagingSender::send_upload`, read from the file store at the moment of the send): TikTok,
/// whose image is uploaded first and then sent by the media id the upload answers. No address is
/// minted for them.
pub const UPLOAD_CHANNELS: [&str; 1] = ["tiktok_dm"];
/// The most bytes of a TikTok image (TikTok's upload limit, 3 MB).
pub const MAX_TIKTOK_IMAGE_BYTES: u64 = 3 * 1024 * 1024;
/// The capability kind whose sends carry files as email attachments.
pub const MAIL_FILES_KIND: &str = "mailbox";
/// The chat channels an image named with `image` is sent on: every chat channel that sends files
/// (WhatsApp, and since files, Instagram and Messenger too); an email carries it as an attachment
/// as well ([`MAIL_FILES_KIND`]). Before files it went on WhatsApp alone and was refused
/// elsewhere (`images_not_supported_on_channel`, still the answer on SMS and comments).
pub const IMAGE_CHANNELS: [&str; 4] = FILE_CHANNELS;
/// The longest caption a file is sent with, in characters (WhatsApp's own limit for an image's,
/// a video's and a document's).
pub const MAX_CAPTION_CHARS: usize = 1024;
/// The image types an image named with `image` is sent as on WhatsApp: JPEG, PNG and a static
/// WebP.
pub const SENT_IMAGE_TYPES: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];
/// How long the address the provider fetches a sent file from lives, in minutes: Meta fetches it
/// while it takes the send (Instagram, Messenger) or within moments of it (WhatsApp, which keeps
/// its own copy), and a fetch that fails is a failed send, never retried on this address. A
/// quarter of an hour leaves room for the provider's slowest fetch and its own retries, and no
/// more: the address is minted at the moment of the send, for that send and that file, and the
/// file store refuses one that lives longer than `ports::files::MAX_SEND_URL_LIFETIME`.
pub const SEND_URL_MINUTES: i64 = 15;
/// The most files one send carries: one on a chat channel (each provider message carries one
/// file), up to this many in one email.
pub const MAX_FILES_PER_SEND: usize = 5;
/// The most bytes the files of one email may hold together: its MIME form (base64, a third
/// larger) and its text must stay within the mail sender's 10 MiB for a whole message, which
/// [`mail_wire_bound`] checks too, with the email's text.
pub const MAX_MAIL_FILES_BYTES: u64 = 7 * 1024 * 1024;
/// The most bytes of a PDF sent on any channel (WhatsApp's own limit is 100 MB, Instagram's and
/// Messenger's 25 MB): the most studio's upload keeps of a PDF
/// (`studio::files::PDF_LIMIT`), so nothing is promised that cannot be uploaded.
pub const MAX_SENT_PDF_BYTES: u64 = crate::usecases::studio::files::PDF_LIMIT;
/// The most bytes of an Office document or a plain text sent on any channel: the most the file
/// store keeps of one (`usecases::files::SEND_DOCUMENT_LIMIT`).
pub const MAX_SENT_OFFICE_BYTES: u64 = crate::usecases::files::SEND_DOCUMENT_LIMIT;
/// The most bytes of a Messenger image: the most studio's upload keeps of an image
/// (`studio::files::IMAGE_LIMIT`, under Messenger's 25 MB, unverified).
pub const MAX_MESSENGER_IMAGE_BYTES: u64 = crate::usecases::studio::files::IMAGE_LIMIT;
/// The most bytes of a photo Telegram fetches by its address (Telegram's limit, 5 MB).
pub const MAX_TELEGRAM_PHOTO_BYTES: u64 = 5 * 1024 * 1024;
/// The most bytes of any other file Telegram fetches by its address (Telegram's limit, 20 MB).
pub const MAX_TELEGRAM_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The side, in pixels, of a WhatsApp sticker (512 × 512, WhatsApp's rule).
pub const STICKER_SIDE: u32 = 512;
/// The most bytes of a WhatsApp video or audio (WhatsApp's limit, 16 MB).
pub const MAX_WHATSAPP_MEDIA_BYTES: u64 = 16 * 1024 * 1024;
/// The most bytes of a static WhatsApp sticker (WhatsApp's limit, 100 KB).
pub const MAX_STICKER_BYTES: u64 = 100 * 1024;
/// The most bytes of an animated WhatsApp sticker (WhatsApp's limit, 500 KB).
pub const MAX_ANIMATED_STICKER_BYTES: u64 = 500 * 1024;
/// The most bytes of an Instagram image (Instagram's limit, 8 MB).
pub const MAX_INSTAGRAM_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
/// The most bytes of an Instagram or Messenger video or audio: the most the file store keeps of a
/// chat file (`usecases::files::CHAT_LIMIT`, Instagram's 25 MB; Messenger's own table could not
/// be read, so its bound is Instagram's, unverified).
pub const MAX_META_FILE_BYTES: u64 = crate::usecases::files::CHAT_LIMIT;
/// The most bytes of a whole email as the mail sender writes it (`jt_mail`'s own bound, which it
/// refuses past: pinned equal by its tests).
pub const MAX_MAIL_MESSAGE_BYTES: usize = 10 * 1024 * 1024;
/// The room [`mail_wire_bound`] leaves for an email's headers (its addresses, subject, ids,
/// references, unsubscribe headers and MIME boundaries).
pub const MAIL_HEADERS_ROOM: usize = 64 * 1024;
/// The room [`mail_wire_bound`] leaves for each part's own headers (its type, name, encoding).
pub const MAIL_PART_ROOM: usize = 2 * 1024;

/// The bytes `n` bytes take in base64 broken into lines of 76 characters, each ended by CRLF:
/// the most any body takes as the mail sender writes it (it chooses 7bit, 8bit, quoted-printable
/// or base64, whichever is shortest for text; base64 for a file).
fn base64_wire(n: usize) -> usize {
    let encoded = n.div_ceil(3).saturating_mul(4);
    encoded.saturating_add(encoded.div_ceil(76).saturating_mul(2))
}

/// At least as many bytes as an email of a text of `text` bytes and attachments of `parts` bytes
/// each takes as the mail sender writes it: each body base64 with its line breaks, each part's
/// headers, and the message's ([`MAIL_HEADERS_ROOM`]). A send whose bound is over
/// [`MAX_MAIL_MESSAGE_BYTES`] would be refused by the sender for good, so it is refused before
/// it is queued.
pub fn mail_wire_bound(text: usize, parts: impl IntoIterator<Item = usize>) -> usize {
    parts
        .into_iter()
        .fold(MAIL_HEADERS_ROOM + base64_wire(text), |n, part| {
            n.saturating_add(MAIL_PART_ROOM)
                .saturating_add(base64_wire(part))
        })
}

/// How many first bytes of a file are read to find what it is ([`sniff_sent`]).
pub const SNIFF_BYTES: usize = 256 * 1024;

/// Every type a file is sent as (what [`sniff_sent`] finds and a channel may take): the types
/// the file store serves a send's address as (`FileStore::send_url`).
pub const SENT_TYPES: [&str; 24] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/gif",
    "audio/ogg",
    "audio/amr",
    "audio/wav",
    "audio/mpeg",
    "audio/aac",
    "audio/mp4",
    "video/mp4",
    "video/quicktime",
    "video/3gpp",
    "video/webm",
    "application/pdf",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/msword",
    "application/vnd.ms-excel",
    "application/vnd.ms-powerpoint",
    "text/plain",
    "text/csv",
    "text/vcard",
];

/// A file a reply or a send carries (`inbox.reply`, `inbox.send`): exactly one of a stored file
/// (`jeeta_studio_file_upload`'s id) or a library material.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FileInput {
    #[serde(default)]
    pub file_id: Option<FileId>,
    #[serde(default)]
    pub material_id: Option<jt_studio::MaterialId>,
}

/// The image a reply or a send names with `image` (the form agents in the field use): a
/// [`FileInput`] that must be an image.
pub type ImageInput = FileInput;

/// How a send names its files: `image` (one image, its refusals on field `image` with the
/// image's reasons, as before files) or `files` (any kind, on field `files`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Image,
    Files,
}

impl Named {
    /// The request's field its refusals name.
    pub fn field(self) -> &'static str {
        match self {
            Named::Image => "image",
            Named::Files => "files",
        }
    }

    /// The reason a refusal gives for the general `reason`: an image's own name of it when the
    /// file was named with `image`.
    fn reason(self, reason: &'static str) -> &'static str {
        if self == Named::Files {
            return reason;
        }
        match reason {
            "file_not_found" => "image_not_found",
            "file_one_of_file_or_material" => "image_one_of_file_or_material",
            "file_type_not_supported" | "file_type_not_supported_on_channel" => {
                "image_type_not_supported"
            }
            "file_too_large" => "image_too_large",
            "files_not_supported_on_channel" => "images_not_supported_on_channel",
            other => other,
        }
    }
}

/// `VALIDATION` on the field `named` names, with `reason` (the image's own name of it for an
/// `image`): what the panel shows.
pub(crate) fn file_refused(named: Named, reason: &'static str) -> AppError {
    let reason = named.reason(reason);
    AppError::validation(
        match named {
            Named::Image => "the image cannot be sent",
            Named::Files => "the file cannot be sent",
        },
        json!({"field": named.field(), "reason": reason}),
    )
}

/// What a file to send was found to be by its first bytes ([`sniff_sent`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sniffed {
    pub kind: MediaKind,
    /// The type its bytes are: one of [`SENT_TYPES`].
    pub mime: String,
    /// A WebP image that is animated (its `VP8X` header says so).
    pub animated: bool,
    /// An Ogg audio's Opus channel count (its `OpusHead`), when it is Opus.
    pub opus_channels: Option<u8>,
    /// An image's size in pixels, as its header declares it ([`image_size`]).
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// What file `head` (its first bytes, [`SNIFF_BYTES`] at most) is, as reading checks a file of
/// each kind ([`check`]): an image (JPEG, PNG, WebP, GIF, within its bounds of pixels), an audio
/// or a video by its container, else a document (a PDF; an Office or legacy Office file, or plain
/// text, as `declared`, the type the file store keeps it as, names it, its bytes agreeing). An
/// ISO base media file that is both an audio's and a video's container (an MP4 names brands of
/// both) is the one `declared` names, the store having checked its bytes for that type. `None`
/// for what is none of them (an HTML page, an SVG drawing, an archive).
pub fn sniff_sent(declared: &str, head: &[u8]) -> Option<Sniffed> {
    let declared = declared.trim().to_ascii_lowercase();
    let found = |kind, mime: &str| Sniffed {
        kind,
        mime: mime.to_owned(),
        animated: false,
        opus_channels: None,
        width: None,
        height: None,
    };
    if ImageType::sniff(head).is_some() {
        let checked = check(MediaKind::Image, "", head).ok()?;
        let animated = checked.mime == "image/webp"
            && head.get(12..16) == Some(b"VP8X")
            && head.get(20).is_some_and(|flags| flags & 0x02 != 0);
        let mut out = found(MediaKind::Image, &checked.mime);
        out.animated = animated;
        out.width = checked.width;
        out.height = checked.height;
        return Some(out);
    }
    let audio = audio_type(head);
    let video = video_type(head);
    match (audio, video) {
        (Some(a), Some(v)) => {
            return Some(if declared.starts_with("audio/") {
                found(MediaKind::Audio, a)
            } else {
                found(MediaKind::Video, v)
            });
        }
        (Some(a), None) => {
            let mut out = found(MediaKind::Audio, a);
            if a == "audio/ogg" {
                out.opus_channels = opus_channels(head);
            }
            return Some(out);
        }
        (None, Some(v)) => return Some(found(MediaKind::Video, v)),
        (None, None) => {}
    }
    // A document's text is read only as far as its head ends whole (a character cut by the end of
    // the head is not text gone wrong).
    let whole = match std::str::from_utf8(head) {
        Err(e) if e.error_len().is_none() => &head[..e.valid_up_to()],
        _ => head,
    };
    let checked = check(MediaKind::Document, &declared, whole).ok()?;
    Some(found(MediaKind::Document, &checked.mime))
}

/// The channel count of an Ogg file's Opus stream: the byte after its `OpusHead` magic and
/// version, in its first page; `None` for an Ogg file that is not Opus.
fn opus_channels(head: &[u8]) -> Option<u8> {
    let first = &head[..head.len().min(512)];
    let at = first.windows(8).position(|w| w == b"OpusHead")?;
    first.get(at + 9).copied()
}

/// How a file goes out on a channel ([`channel_takes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendAs {
    pub kind: OutboundFileKind,
    /// Whether the provider message carrying the file carries text under it too (a caption).
    /// Where it does not, a send's text goes as a message of its own after the file.
    pub caption: bool,
    /// A WhatsApp audio that shows as a voice message (Ogg/Opus mono).
    pub voice: bool,
}

/// How a file `s` of `size` bytes goes out on a capability of kind `kind_key`, per the
/// providers' own tables (docs/operations/whatsapp.md, instagram.md):
///
/// | channel | takes | bound | caption |
/// |---|---|---|---|
/// | WhatsApp | image JPEG, PNG, a static WebP that is no sticker | 5 MiB | yes |
/// | | sticker: a WebP of 512 × 512 | 100 KiB, animated 500 KiB | no |
/// | | video MP4, 3GP | 16 MiB | yes |
/// | | audio AAC, AMR, MP3, M4A, Ogg/Opus mono (a voice message) | 16 MiB | no |
/// | | document PDF; DOC(X), XLS(X), PPT(X), TXT | [`MAX_SENT_PDF_BYTES`]; [`MAX_SENT_OFFICE_BYTES`] | yes |
/// | Instagram | image JPEG, PNG | 8 MiB | no |
/// | | video MP4, MOV, WebM; audio AAC, M4A, WAV | 25 MiB | no |
/// | | file PDF | [`MAX_SENT_PDF_BYTES`] | no |
/// | TikTok | image JPEG, PNG, where TikTok takes images in the conversation | [`MAX_TIKTOK_IMAGE_BYTES`] | no |
/// | Telegram | image JPEG, PNG | [`MAX_TELEGRAM_PHOTO_BYTES`] | yes |
/// | | video MP4; audio MP3, M4A, Ogg/Opus (a voice message) | [`MAX_TELEGRAM_FILE_BYTES`] | yes |
/// | | document PDF; Office, TXT | the least of [`MAX_TELEGRAM_FILE_BYTES`] and its type's | yes |
/// | Messenger (unverified) | image JPEG, PNG, GIF | [`MAX_MESSENGER_IMAGE_BYTES`] | no |
/// | | video MP4; audio MP3, AAC, M4A, WAV | 25 MiB | no |
/// | | file PDF; Office, TXT | [`MAX_SENT_PDF_BYTES`]; [`MAX_SENT_OFFICE_BYTES`] | no |
/// | email | every kind | [`MAX_MAIL_FILES_BYTES`] for all, and [`mail_wire_bound`] | n/a |
///
/// Else why not: `files_not_supported_on_channel`, `file_type_not_supported_on_channel` (an Ogg
/// audio that is not Opus mono among them), `animated_webp_not_a_sticker` (WhatsApp: an animated
/// WebP that is not 512 × 512), `file_too_large`.
pub fn channel_takes(kind_key: &str, s: &Sniffed, size: u64) -> Result<SendAs, &'static str> {
    use OutboundFileKind as K;
    let mime = s.mime.as_str();
    let goes = |kind, caption, max: u64| {
        if size == 0 || size > max {
            Err("file_too_large")
        } else {
            Ok(SendAs {
                kind,
                caption,
                voice: false,
            })
        }
    };
    let not_taken = Err("file_type_not_supported_on_channel");
    // A document's bound is its type's: a PDF's, or an Office file's and a text's.
    let document_max = if mime == "application/pdf" {
        MAX_SENT_PDF_BYTES
    } else {
        MAX_SENT_OFFICE_BYTES
    };
    match kind_key {
        "whatsapp_cloud" => match (s.kind, mime) {
            (MediaKind::Image, "image/jpeg" | "image/png") => goes(K::Image, true, MAX_IMAGE_BYTES),
            // A WebP of 512 × 512 within a sticker's bytes is a sticker; any other static WebP
            // is an image; an animated one goes only as a sticker, so one that is not is refused.
            (MediaKind::Image, "image/webp") => {
                let square = s.width == Some(STICKER_SIDE) && s.height == Some(STICKER_SIDE);
                match (s.animated, square) {
                    (true, true) => goes(K::Sticker, false, MAX_ANIMATED_STICKER_BYTES),
                    (true, false) => Err("animated_webp_not_a_sticker"),
                    (false, true) if size <= MAX_STICKER_BYTES => {
                        goes(K::Sticker, false, MAX_STICKER_BYTES)
                    }
                    (false, _) => goes(K::Image, true, MAX_IMAGE_BYTES),
                }
            }
            (MediaKind::Video, "video/mp4" | "video/3gpp") => {
                goes(K::Video, true, MAX_WHATSAPP_MEDIA_BYTES)
            }
            (MediaKind::Audio, "audio/ogg") if s.opus_channels == Some(1) => {
                goes(K::Audio, false, MAX_WHATSAPP_MEDIA_BYTES).map(|a| SendAs { voice: true, ..a })
            }
            (MediaKind::Audio, "audio/aac" | "audio/amr" | "audio/mpeg" | "audio/mp4") => {
                goes(K::Audio, false, MAX_WHATSAPP_MEDIA_BYTES)
            }
            (MediaKind::Document, m)
                if m == "application/pdf"
                    || m == "text/plain"
                    || OFFICE_TYPES.contains(&m)
                    || LEGACY_OFFICE_TYPES.contains(&m) =>
            {
                goes(K::Document, true, document_max)
            }
            _ => not_taken,
        },
        "instagram_dm" => match (s.kind, mime) {
            (MediaKind::Image, "image/jpeg" | "image/png") => {
                goes(K::Image, false, MAX_INSTAGRAM_IMAGE_BYTES)
            }
            (MediaKind::Video, "video/mp4" | "video/quicktime" | "video/webm") => {
                goes(K::Video, false, MAX_META_FILE_BYTES)
            }
            (MediaKind::Audio, "audio/aac" | "audio/mp4" | "audio/wav") => {
                goes(K::Audio, false, MAX_META_FILE_BYTES)
            }
            (MediaKind::Document, "application/pdf") => {
                goes(K::Document, false, MAX_SENT_PDF_BYTES)
            }
            _ => not_taken,
        },
        "tiktok_dm" => match (s.kind, mime) {
            (MediaKind::Image, "image/jpeg" | "image/png") => {
                goes(K::Image, false, MAX_TIKTOK_IMAGE_BYTES)
            }
            _ => not_taken,
        },
        "telegram" => match (s.kind, mime) {
            (MediaKind::Image, "image/jpeg" | "image/png") => {
                goes(K::Image, true, MAX_TELEGRAM_PHOTO_BYTES)
            }
            (MediaKind::Video, "video/mp4") => goes(K::Video, true, MAX_TELEGRAM_FILE_BYTES),
            (MediaKind::Audio, "audio/ogg") if s.opus_channels.is_some() => {
                goes(K::Audio, true, MAX_TELEGRAM_FILE_BYTES).map(|a| SendAs { voice: true, ..a })
            }
            (MediaKind::Audio, "audio/mpeg" | "audio/mp4") => {
                goes(K::Audio, true, MAX_TELEGRAM_FILE_BYTES)
            }
            (MediaKind::Document, m)
                if m == "application/pdf"
                    || m == "text/plain"
                    || OFFICE_TYPES.contains(&m)
                    || LEGACY_OFFICE_TYPES.contains(&m) =>
            {
                goes(K::Document, true, document_max.min(MAX_TELEGRAM_FILE_BYTES))
            }
            _ => not_taken,
        },
        "messenger" => match (s.kind, mime) {
            (MediaKind::Image, "image/jpeg" | "image/png" | "image/gif") => {
                goes(K::Image, false, MAX_MESSENGER_IMAGE_BYTES)
            }
            (MediaKind::Video, "video/mp4") => goes(K::Video, false, MAX_META_FILE_BYTES),
            (MediaKind::Audio, "audio/mpeg" | "audio/aac" | "audio/mp4" | "audio/wav") => {
                goes(K::Audio, false, MAX_META_FILE_BYTES)
            }
            (MediaKind::Document, m)
                if m == "application/pdf"
                    || m == "text/plain"
                    || OFFICE_TYPES.contains(&m)
                    || LEGACY_OFFICE_TYPES.contains(&m) =>
            {
                goes(K::Document, false, document_max)
            }
            _ => not_taken,
        },
        MAIL_FILES_KIND => goes(
            match s.kind {
                MediaKind::Image => K::Image,
                MediaKind::Video => K::Video,
                MediaKind::Audio => K::Audio,
                MediaKind::Document => K::Document,
            },
            true,
            MAX_MAIL_FILES_BYTES,
        ),
        _ => Err("files_not_supported_on_channel"),
    }
}

/// The marker line a message carrying file `kind` (sent as `send_as`, named `filename`) starts
/// with on a capability of kind `kind_key`: the marker the channel's own inbound message of that
/// file is stored with (`consumer`), so the thread reads the business's file as it reads a
/// customer's, and the provider's echo of an Instagram or Messenger send (which names no file
/// name: `[document]`) binds to it by its body. An email's body is its text alone (its files are
/// listed apart): `None`.
pub(crate) fn sent_marker(
    kind_key: &str,
    send_as: OutboundFileKind,
    filename: &str,
) -> Option<String> {
    use super::consumer::titled;
    Some(match send_as {
        _ if kind_key == MAIL_FILES_KIND => return None,
        OutboundFileKind::Image => IMAGE_MARKER.to_owned(),
        OutboundFileKind::Video => VIDEO_MARKER.to_owned(),
        OutboundFileKind::Audio => AUDIO_MARKER.to_owned(),
        OutboundFileKind::Sticker => STICKER_MARKER.to_owned(),
        OutboundFileKind::Document if matches!(kind_key, "whatsapp_cloud" | "telegram") => {
            titled(DOCUMENT_MARKER, Some(filename))
        }
        OutboundFileKind::Document => titled(DOCUMENT_MARKER, None),
    })
}

/// What the rules of a library material read besides the material: the workspace's materials
/// policy (`ai_standalone`), its olays and the time of sending.
pub struct SendContext<'a> {
    pub ai_standalone: bool,
    pub olays: &'a [jt_studio::Olay],
    pub at: OffsetDateTime,
}

/// Why material `m` may not be sent to a customer, if it may not: erased, its share permission
/// unset or refused, a person on it whose sharing only a human may allow and none did, a
/// `product_only` share of a material that shows a person; and, for an AI image, the AI rules
/// publishing holds it to (`jt_studio::check_use`): never unfiled (`ai_image_unfiled`), standing
/// alone only where the materials policy lets an agent's visual do so (`ai_image_not_allowed`),
/// and an olay's AI poster only while its olay is confirmed (`ai_olay_unconfirmed`) and not over
/// (`ai_olay_past`). Whatever the material's kind (a photo, a video, a document).
///
/// Deliberately not applied: publishing's "quality must be publishable" rule, and the olay and
/// season rules of a real photo. A person sending a customer a plain working photo of their own
/// order in a one-to-one chat is not publishing; the share and person rules cover it.
pub fn material_refusal(m: &jt_studio::Material, cx: &SendContext<'_>) -> Option<&'static str> {
    use jt_studio::{Binding, SharePermission};
    if m.erased_at.is_some() {
        return Some("material_erased");
    }
    match m.share.as_ref().map(|s| s.permission) {
        None => return Some("material_share_unset"),
        Some(SharePermission::NotShareable) => return Some("material_not_shareable"),
        Some(SharePermission::Shareable | SharePermission::ProductOnly) => {}
    }
    if m.needs_human_permission() && m.share.as_ref().is_some_and(|s| s.by.is_none()) {
        return Some("material_needs_human");
    }
    if m.share
        .as_ref()
        .is_some_and(|s| s.permission == SharePermission::ProductOnly)
        && m.is_personal_data()
    {
        return Some("material_shows_person");
    }
    if m.is_ai() {
        match m.binding {
            Binding::Unfiled => return Some("ai_image_unfiled"),
            Binding::Genel if !cx.ai_standalone => return Some("ai_image_not_allowed"),
            Binding::Genel => {}
            Binding::Olay { olay_id } => {
                let Some(o) = cx.olays.iter().find(|o| o.id == olay_id) else {
                    return Some("ai_olay_unconfirmed");
                };
                if !o.is_confirmed() {
                    return Some("ai_olay_unconfirmed");
                }
                if o.has_ended(jt_studio::istanbul_day(cx.at)) {
                    return Some("ai_olay_past");
                }
            }
        }
    }
    None
}

/// Why material `m` may not be sent at `at`, if it may not: [`material_refusal`], then the
/// publication fence (`studio::library::blocked_derivatives`, `material_source_restricted`): a
/// derivative whose source is restricted, erased or unfiled, whatever its own share says.
async fn material_refused(
    r: &mut dyn TenantRepos,
    m: &jt_studio::Material,
    at: OffsetDateTime,
) -> Result<Option<&'static str>, AppError> {
    let ai_standalone = r.studio_materials().material_policy().await?.ai_standalone;
    let olays = r.studio_materials().list_olays().await?;
    let cx = SendContext {
        ai_standalone,
        olays: &olays,
        at,
    };
    if let Some(reason) = material_refusal(m, &cx) {
        return Ok(Some(reason));
    }
    if crate::usecases::studio::library::blocked_derivatives(r)
        .await?
        .contains(&m.id)
    {
        return Ok(Some("material_source_restricted"));
    }
    Ok(None)
}

/// A file checked to be sent: its file, what its bytes were found to be and how it goes out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SendableFile {
    pub file_id: FileId,
    pub material_id: Option<jt_studio::MaterialId>,
    pub kind: MediaKind,
    /// The type its bytes are ([`sniff_sent`]).
    pub mime: String,
    /// The name it is stored with: a document is sent and shown with it.
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub send_as: SendAs,
}

impl SendableFile {
    /// The file as a queued send's intent records it (`intent.files[]`): ids, what it is and how
    /// it goes, never its bytes nor an address.
    pub fn intent(&self) -> Value {
        json!({
            "file_id": self.file_id,
            "material_id": self.material_id,
            "kind": self.kind,
            "mime": self.mime,
            "filename": self.filename,
            "size_bytes": self.size_bytes,
            "sha256": self.sha256,
            "send_as": self.send_as.kind,
            "caption": self.send_as.caption,
            "voice": self.send_as.voice,
        })
    }
}

/// Checks `input` (named as `named` says) for sending at `at` on a capability of kind
/// `kind_key`: exactly one of a file and a material; a material that may be sent
/// (`material_refused`); a file the workspace's store keeps (not deleted), whose first bytes say
/// what it is ([`sniff_sent`], read from the store: never its name nor its declared type) and that
/// the channel takes as it is ([`channel_takes`]; an `image` must be an image). A file that is a
/// material's is held to the material's rules, and so is a file whose bytes are a refused
/// material's (studio's upload gives the same bytes a new id each time, so they are matched by
/// their SHA-256). Each refusal is `VALIDATION` `{field, reason}`.
pub(crate) async fn sendable_file(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ws: WorkspaceId,
    input: &FileInput,
    named: Named,
    kind_key: &str,
    at: OffsetDateTime,
) -> Result<SendableFile, AppError> {
    let refused = |reason| file_refused(named, reason);
    let (material, file_id) = match (input.material_id, input.file_id) {
        (Some(id), None) => {
            let m = r
                .studio_materials()
                .get_material(id)
                .await?
                .ok_or_else(|| refused("file_not_found"))?;
            let file = m.file_id;
            (Some(m), file)
        }
        (None, Some(file)) => {
            let m = r
                .studio_materials()
                .list_materials()
                .await?
                .into_iter()
                .find(|m| m.file_id == file);
            (m, file)
        }
        _ => return Err(refused("file_one_of_file_or_material")),
    };
    if let Some(m) = &material
        && let Some(reason) = material_refused(r, m, at).await?
    {
        return Err(refused(reason));
    }
    let file = r
        .studio()
        .get_file(file_id)
        .await?
        .filter(|f| f.deleted_at.is_none())
        .ok_or_else(|| refused("file_not_found"))?;
    if material.is_none() {
        // The same bytes uploaded again: held to the rules of every material they are.
        let same: Vec<FileId> = r
            .studio()
            .file_usage()
            .await?
            .files
            .into_iter()
            .filter(|f| f.sha256 == file.sha256 && f.id != file.id)
            .map(|f| f.id)
            .collect();
        if !same.is_empty() {
            let twins: Vec<jt_studio::Material> = r
                .studio_materials()
                .list_materials()
                .await?
                .into_iter()
                .filter(|m| same.contains(&m.file_id))
                .collect();
            for m in &twins {
                if let Some(reason) = material_refused(r, m, at).await? {
                    return Err(refused(reason));
                }
            }
        }
    }
    let head = match deps.files.read_range(ws, file.id, 0, SNIFF_BYTES).await {
        Ok(head) => head,
        Err(e) if e.code == ErrorCode::NotFound => return Err(refused("file_not_found")),
        Err(e) => return Err(e),
    };
    let sniffed =
        sniff_sent(&file.mime, &head).ok_or_else(|| refused("file_type_not_supported"))?;
    if named == Named::Image && sniffed.kind != MediaKind::Image {
        return Err(refused("file_type_not_supported"));
    }
    let mut send_as = channel_takes(kind_key, &sniffed, file.size_bytes).map_err(refused)?;
    // An image named with `image` goes as an image: a static WebP sticker as a photo.
    if named == Named::Image && send_as.kind == OutboundFileKind::Sticker && !sniffed.animated {
        send_as = SendAs {
            kind: OutboundFileKind::Image,
            caption: true,
            voice: false,
        };
    }
    if named == Named::Image && send_as.kind != OutboundFileKind::Image {
        return Err(refused("file_type_not_supported"));
    }
    Ok(SendableFile {
        file_id: file.id,
        material_id: material.map(|m| m.id),
        kind: sniffed.kind,
        mime: sniffed.mime,
        filename: file.filename,
        size_bytes: file.size_bytes,
        sha256: file.sha256,
        send_as,
    })
}

/// The row that shows file `file`, sent at `position` with outbound message `message` on
/// `capability`, in its thread: stored (the bytes are the library's or the upload's own), of the
/// kind its bytes are, a document with its name.
pub(crate) fn outbound_row(
    id: Uuid,
    capability: CapabilityId,
    message: MessageId,
    position: u8,
    file: &SendableFile,
    now: OffsetDateTime,
) -> MessageMediaRow {
    MessageMediaRow {
        id,
        message_id: message,
        position,
        capability_id: capability,
        direction: MediaDirection::Outbound,
        kind: file.kind,
        source: if file.material_id.is_some() {
            MediaSource::Material
        } else {
            MediaSource::Upload
        },
        locator: MediaLocator::MediaId,
        material_id: file.material_id.map(|m| m.0),
        file_id: Some(file.file_id),
        provider_media_id: None,
        declared_mime: file.mime.clone(),
        mime: Some(file.mime.clone()),
        filename: if file.kind == MediaKind::Document {
            file.filename.chars().take(255).collect()
        } else {
            String::new()
        },
        size_bytes: Some(file.size_bytes),
        sha256: Some(file.sha256.clone()),
        width: None,
        height: None,
        state: MediaState::Stored,
        reason: None,
        attempts: 0,
        next_attempt_at: None,
        created_at: now,
        stored_at: Some(now),
        deleted_at: None,
    }
}

// ---------------------------------------------------------------------------------------------
// The job
// ---------------------------------------------------------------------------------------------

/// What one workspace's turn of the job did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaRun {
    /// Files tried.
    pub fetched: u64,
    /// Files stored.
    pub stored: u64,
    /// Files refused or given up on (`failed`).
    pub refused: u64,
    /// Fetches that failed and wait to be tried again.
    pub retried: u64,
    /// Files past their retention let go of.
    pub purged: u64,
}

fn warn(ws: WorkspaceId, code: &str) {
    tracing::warn!(job = "inbox_media", workspace_id = %ws, code, "a chat file failed");
}

/// Workspace `ws`'s turn of the `inbox_media` job at `now`, until `deadline`: the customers'
/// files past [`RETENTION`] go first, then at most [`RUN_PER_WORKSPACE`] due files are fetched,
/// one after the other.
pub async fn run_workspace(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
    deadline: std::time::Instant,
) -> Result<MediaRun, AppError> {
    let mut run = MediaRun {
        purged: purge(deps, ws, now).await?,
        ..MediaRun::default()
    };
    let due = {
        let mut r = deps.uow.tenant(ws).await?;
        r.message_media().due(now, RUN_PER_WORKSPACE).await?
    };
    for id in due {
        if std::time::Instant::now() >= deadline {
            break;
        }
        match fetch_one(deps, ws, id, now).await {
            Ok(Fetched::Stored) => {
                run.fetched += 1;
                run.stored += 1;
            }
            Ok(Fetched::Refused) => {
                run.fetched += 1;
                run.refused += 1;
            }
            Ok(Fetched::Retry) => {
                run.fetched += 1;
                run.retried += 1;
            }
            Ok(Fetched::NotDue) => {}
            Err(e) => {
                run.retried += 1;
                warn(ws, e.code.as_str());
            }
        }
    }
    Ok(run)
}

/// Lets go of the customers' files stored before `now - RETENTION`: marked `deleted`
/// (`retention`) in one transaction, their bytes deleted once it is committed (best effort: the
/// store's sweep deletes what is left). How many.
async fn purge(deps: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let due = r
        .message_media()
        .due_for_purge(now - RETENTION, PURGE_PER_WORKSPACE)
        .await?;
    if due.is_empty() {
        return Ok(0);
    }
    let mut gone = Vec::with_capacity(due.len());
    for mut row in due {
        if let Some(file) = row.file_id.filter(|_| row.owns_bytes()) {
            gone.push(file);
        }
        row.state = MediaState::Deleted;
        row.reason = Some(MediaReason::Retention);
        row.deleted_at = Some(now);
        row.file_id = None;
        row.provider_media_id = None;
        row.filename = String::new();
        r.message_media().save(&row).await?;
    }
    r.commit().await?;
    let purged = gone.len() as u64;
    for file in gone {
        if deps.files.delete(ws, file).await.is_err() {
            warn(ws, "purge_delete_failed");
        }
    }
    Ok(purged)
}

enum Fetched {
    Stored,
    Refused,
    Retry,
    NotDue,
}

/// When a file that failed its `attempts`th fetch is tried again: `None` once they are spent.
fn next_attempt(attempts: u32, now: OffsetDateTime) -> Option<OffsetDateTime> {
    if attempts >= MAX_ATTEMPTS {
        return None;
    }
    let wait = BACKOFF_MINUTES[(attempts.max(1) as usize - 1).min(BACKOFF_MINUTES.len() - 1)];
    Some(now + Duration::minutes(wait))
}

/// What a failed fetch makes of a file: `Ok(reason)` to give up with, `Err(())` to try again.
fn classify(e: &ConnectorError) -> Result<MediaReason, ()> {
    match e {
        ConnectorError::Permanent { reason, .. } if reason.contains("too large") => {
            Ok(MediaReason::TooLarge)
        }
        // The file's host is not one this server may reach (TikTok's download host before the
        // operator allows it): unavailable, not expired.
        ConnectorError::Permanent {
            cause: Some(jt_connector::Cause::MediaUnfetched),
            ..
        } => Ok(MediaReason::Unavailable),
        ConnectorError::Permanent { .. } => Ok(MediaReason::Expired),
        _ => Err(()),
    }
}

/// Fetches pending file `id`: the attempt is counted (and the next one timed) before the provider
/// is called, so a crash never turns into a fetch loop; the fetch runs outside any transaction;
/// what it brought is checked, stored, and recorded under the row's lock.
async fn fetch_one(
    deps: &Deps,
    ws: WorkspaceId,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<Fetched, AppError> {
    let (row, access, target) = {
        let mut r = deps.uow.tenant(ws).await?;
        let Some(mut row) = r.message_media().lock(id).await? else {
            return Ok(Fetched::NotDue);
        };
        if row.state != MediaState::Pending || row.next_attempt_at.is_some_and(|at| at > now) {
            return Ok(Fetched::NotDue);
        }
        // Its attempts spent and still pending: the last one failed past the point where it is
        // settled (the store refused the bytes, the record could not be written, the process
        // stopped). Given up, never fetched again.
        if row.attempts >= MAX_ATTEMPTS {
            give_up(&mut row, MediaReason::Unavailable);
            r.message_media().save(&row).await?;
            r.commit().await?;
            return Ok(Fetched::Refused);
        }
        if r.message_media()
            .provider_bytes_since(now - Duration::hours(24))
            .await?
            >= MAX_DAILY_BYTES
        {
            // Past the day's bytes: the file waits (its media id kept, no attempt counted) and is
            // fetched once the day's window lets it, while the provider still serves it.
            row.next_attempt_at = Some(now + DAILY_LIMIT_WAIT);
            r.message_media().save(&row).await?;
            r.commit().await?;
            return Ok(Fetched::Retry);
        }
        let capability = r.capabilities().find(row.capability_id).await?;
        let access = match capability.filter(|c| c.status != StoredStatus::Retired) {
            Some(c) => r
                .capabilities()
                .read_sealed(c.id)
                .await?
                .and_then(|sealed| open_credential(deps, ws, &sealed).ok())
                .map(|credential| (credential, c)),
            None => None,
        };
        let target = match target(r.as_mut(), &row).await? {
            Some(target) => target,
            None => {
                // Nothing names the file any more (its event erased or gone): given up at once.
                give_up(&mut row, MediaReason::Expired);
                r.message_media().save(&row).await?;
                r.commit().await?;
                return Ok(Fetched::Refused);
            }
        };
        row.attempts += 1;
        row.next_attempt_at = next_attempt(row.attempts, now);
        if access.is_none() {
            // No credential to fetch with (yet): tried again after the backoff, then given up.
            if row.next_attempt_at.is_none() {
                give_up(&mut row, MediaReason::Unavailable);
                r.message_media().save(&row).await?;
                r.commit().await?;
                return Ok(Fetched::Refused);
            }
            r.message_media().save(&row).await?;
            r.commit().await?;
            warn(ws, "no_credential");
            return Ok(Fetched::Retry);
        }
        r.message_media().save(&row).await?;
        r.commit().await?;
        (row, access, target)
    };
    let Some((credential, capability)) = access else {
        return Ok(Fetched::Retry);
    };
    let fetched = fetch(deps, &capability, &credential, row.kind, &target).await;
    // A file found by its event's address was named no type: the download's is taken as its
    // declared one (never trusted either).
    let declared = match fetched.as_ref() {
        Ok(media) if row.declared_mime == OCTET_STREAM && !media.mime.trim().is_empty() => {
            super::attachments::record_mime(&media.mime)
        }
        _ => row.declared_mime.clone(),
    };
    let outcome = match fetched {
        Ok(media) => match check(row.kind, &declared, &media.data) {
            Ok(checked) => Ok((media.data, checked)),
            Err(reason) => Err(Some(reason)),
        },
        Err(e) => match classify(&e) {
            Ok(reason) => Err(Some(reason)),
            Err(()) => Err(None),
        },
    };
    let (bytes, checked) = match outcome {
        Ok(found) => found,
        Err(reason) => {
            let mut r = deps.uow.tenant(ws).await?;
            let Some(mut current) = r.message_media().lock(id).await? else {
                return Ok(Fetched::NotDue);
            };
            if current.state != MediaState::Pending {
                return Ok(Fetched::NotDue);
            }
            let reason = reason.or_else(|| {
                current
                    .next_attempt_at
                    .is_none()
                    .then_some(MediaReason::Unavailable)
            });
            let fetched = match reason {
                Some(reason) => {
                    give_up(&mut current, reason);
                    Fetched::Refused
                }
                None => Fetched::Retry,
            };
            r.message_media().save(&current).await?;
            r.commit().await?;
            if matches!(fetched, Fetched::Retry) {
                warn(ws, "fetch_failed");
            }
            return Ok(fetched);
        }
    };
    let file = FileId(deps.ids.uuid());
    let (mime, name) = match row.kind {
        MediaKind::Image | MediaKind::Audio | MediaKind::Video => {
            (checked.mime.clone(), stored_name(&checked.mime))
        }
        MediaKind::Document => (
            OCTET_STREAM.to_owned(),
            super::attachments::store_name(&row.filename),
        ),
    };
    let size = bytes.len() as u64;
    let kept = deps
        .files
        .put(
            ws,
            file,
            MediaUpload {
                bytes,
                mime,
                filename: name,
            },
        )
        .await?;
    let saved = async {
        let mut r = deps.uow.tenant(ws).await?;
        let Some(mut current) = r.message_media().lock(id).await? else {
            return Ok(false);
        };
        // Erased (or settled) while it was fetched: the bytes are not kept.
        if current.state != MediaState::Pending {
            return Ok(false);
        }
        current.state = MediaState::Stored;
        current.declared_mime = declared;
        current.file_id = Some(file);
        current.provider_media_id = None;
        current.mime = Some(checked.mime.clone());
        current.size_bytes = Some(size);
        current.sha256 = Some(kept.sha256.clone());
        current.width = checked.width;
        current.height = checked.height;
        current.next_attempt_at = None;
        current.stored_at = Some(now);
        r.message_media().save(&current).await?;
        r.commit().await?;
        Ok::<bool, AppError>(true)
    }
    .await;
    match saved {
        Ok(true) => Ok(Fetched::Stored),
        other => {
            let _ = deps.files.delete(ws, file).await;
            other.map(|_| Fetched::NotDue)
        }
    }
}

/// The name a stored image, audio or video of type `mime` is kept under (the store takes a name;
/// never a customer's).
pub(crate) fn stored_name(mime: &str) -> String {
    match mime {
        "image/png" => "image.png",
        "image/webp" => "image.webp",
        "image/gif" => "image.gif",
        "audio/ogg" => "audio.ogg",
        "audio/mpeg" => "audio.mp3",
        "audio/mp4" => "audio.m4a",
        "audio/aac" => "audio.aac",
        "audio/amr" => "audio.amr",
        "audio/wav" => "audio.wav",
        "video/mp4" => "video.mp4",
        "video/quicktime" => "video.mov",
        "video/3gpp" => "video.3gp",
        "video/webm" => "video.webm",
        _ => "image.jpg",
    }
    .into()
}

/// A file given up on with `reason`: `failed`, its media id gone, nothing left to try.
fn give_up(row: &mut MessageMediaRow, reason: MediaReason) {
    row.state = MediaState::Failed;
    row.reason = Some(reason);
    row.provider_media_id = None;
    row.next_attempt_at = None;
}

/// What a pending file is fetched by: its media id, the address its event names (with the
/// message's provider id, for a fresh one), or the conversation, message and media ids its event
/// names (TikTok).
enum Target {
    MediaId(String),
    Address(WebhookMedia),
    Conversation(crate::ports::connectors::ConversationMedia),
}

/// What pending `row` is fetched by: its media id; or, for a file found by its event's address,
/// that address as the message's stored event names it (empty once the event no longer names
/// it: the adapter may still ask for a fresh one by the message's id). `None` when nothing names
/// it any more: no media id, no message's id, no stored event, or an event masked because its
/// sender was erased (`consumer::masked_by_erasure`).
async fn target(
    r: &mut dyn TenantRepos,
    row: &MessageMediaRow,
) -> Result<Option<Target>, AppError> {
    if row.locator == MediaLocator::MediaId {
        return Ok(row.provider_media_id.clone().map(Target::MediaId));
    }
    let Some(external) = r
        .messages()
        .get(row.message_id)
        .await?
        .and_then(|m| m.external_id)
    else {
        return Ok(None);
    };
    let Some(event) = r
        .inbound_events()
        .find_external(jt_connector::Provider::Meta, &external)
        .await?
    else {
        // A TikTok message's file: its event is TikTok's, keyed by the message's id.
        let Some(event) = r
            .inbound_events()
            .find_external(
                jt_connector::Provider::Tiktok,
                &format!("{}{external}", super::tiktok::DM_EVENT_PREFIX),
            )
            .await?
        else {
            return Ok(None);
        };
        return Ok(
            super::tiktok::conversation_media(&event.payload, &external, row.kind)
                .map(Target::Conversation),
        );
    };
    if super::consumer::masked_by_erasure(&event.payload) {
        return Ok(None);
    }
    Ok(Some(Target::Address(webhook_media(
        &event.payload,
        external,
        row.position,
        row.kind,
    ))))
}

/// The file at `position` (of `kind`) of message `external` as its stored event `payload` names
/// it, for `MessagingSender::fetch_webhook_media`: its address (empty when the event no longer
/// names one), and how many attachments the event names, so a fresh address is taken only for
/// the very file the row is.
pub(crate) fn webhook_media(
    payload: &Value,
    external: String,
    position: u8,
    kind: MediaKind,
) -> WebhookMedia {
    let attachments = payload["messaging"]["message"]["attachments"]
        .as_array()
        .map_or(0, |all| u8::try_from(all.len()).unwrap_or(u8::MAX));
    WebhookMedia {
        url: event_address(payload, position).unwrap_or_default(),
        message_id: external,
        index: position,
        kind,
        attachments,
    }
}

/// Fetches a file of `kind` from capability `capability`'s provider by `target`, within
/// [`FETCH_TIMEOUT`] and its kind's size limit ([`max_bytes`]). A provider that gives no media is
/// a permanent refusal (`expired`).
async fn fetch(
    deps: &Deps,
    capability: &Capability,
    credential: &jt_connector::Credential,
    kind: MediaKind,
    target: &Target,
) -> Result<crate::ports::connectors::Media, ConnectorError> {
    let provider = jt_connector::provider_for_kind(&capability.kind_key)
        .ok_or_else(|| ConnectorError::permanent("the capability has no provider"))?;
    let sender = deps
        .connectors
        .messaging(provider)
        .ok_or_else(|| ConnectorError::transient("no messaging adapter"))?;
    let limit = max_bytes(kind) as usize;
    let public = adapter_public(capability);
    let fetched = match target {
        Target::MediaId(media_id) => {
            tokio::time::timeout(
                FETCH_TIMEOUT,
                sender.fetch_media(credential, &public, media_id, limit),
            )
            .await
        }
        Target::Address(file) => {
            tokio::time::timeout(
                FETCH_TIMEOUT,
                sender.fetch_webhook_media(credential, &public, file, limit),
            )
            .await
        }
        Target::Conversation(file) => {
            tokio::time::timeout(
                FETCH_TIMEOUT,
                sender.fetch_conversation_media(credential, &public, file, limit),
            )
            .await
        }
    };
    match fetched {
        Ok(Ok(Some(media))) => Ok(media),
        Ok(Ok(None)) => Err(ConnectorError::permanent("the provider gives no media")),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(ConnectorError::transient("the media fetch timed out")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        out.extend_from_slice(&w.to_be_bytes());
        out.extend_from_slice(&h.to_be_bytes());
        out.extend_from_slice(&[8, 6, 0, 0, 0]);
        out
    }

    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, b'J', b'F'];
        // A DHT segment before the frame, skipped by its length.
        out.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x03, 0x00]);
        out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08]);
        out.extend_from_slice(&h.to_be_bytes());
        out.extend_from_slice(&w.to_be_bytes());
        out.extend_from_slice(&[0x03, 0x01, 0x22, 0x00]);
        out
    }

    fn webp_vp8x(w: u32, h: u32) -> Vec<u8> {
        let mut out = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        out.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
        out.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
        out
    }

    fn webp_vp8(w: u16, h: u16) -> Vec<u8> {
        let mut out = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a".to_vec();
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out
    }

    fn webp_vp8l(w: u32, h: u32) -> Vec<u8> {
        let mut out = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        let bits = (w - 1) | ((h - 1) << 14);
        out.extend_from_slice(&bits.to_le_bytes());
        out
    }

    #[test]
    fn image_sizes_are_read_from_the_header() {
        assert_eq!(image_size(&png(640, 480)), Some((640, 480)));
        assert_eq!(image_size(&jpeg(1024, 768)), Some((1024, 768)));
        assert_eq!(image_size(&webp_vp8x(4000, 3000)), Some((4000, 3000)));
        assert_eq!(image_size(&webp_vp8(320, 200)), Some((320, 200)));
        assert_eq!(image_size(&webp_vp8l(17, 9)), Some((17, 9)));
        // Cut short, zero-sized, or not an image: no size.
        assert_eq!(image_size(&png(640, 480)[..18]), None);
        assert_eq!(image_size(&png(0, 480)), None);
        assert_eq!(image_size(&jpeg(1024, 768)[..12]), None);
        assert_eq!(image_size(b"%PDF-1.7"), None);
        assert_eq!(image_size(&[0xFF, 0xD8, 0xFF, 0xD9]), None);
    }

    #[test]
    fn an_image_is_what_its_bytes_are_never_what_it_is_called() {
        let ok = check(MediaKind::Image, "application/pdf", &png(10, 10)).unwrap();
        assert_eq!(ok.mime, "image/png");
        assert_eq!((ok.width, ok.height), (Some(10), Some(10)));
        assert_eq!(
            check(MediaKind::Image, "image/jpeg", b"%PDF-1.7 hello"),
            Err(MediaReason::NotAllowed)
        );
        assert_eq!(
            check(MediaKind::Image, "image/jpeg", b"<html><script>"),
            Err(MediaReason::NotAllowed)
        );
        // A header the size cannot be read from is refused too.
        assert_eq!(
            check(MediaKind::Image, "image/png", b"\x89PNG\r\n\x1a\n"),
            Err(MediaReason::NotAllowed)
        );
    }

    #[test]
    fn sizes_and_pixels_are_bounded() {
        let mut big = png(10, 10);
        big.resize(MAX_CHAT_IMAGE_BYTES as usize + 1, 0);
        assert_eq!(
            check(MediaKind::Image, "image/png", &big),
            Err(MediaReason::TooLarge)
        );
        let mut at_limit = png(10, 10);
        at_limit.resize(MAX_CHAT_IMAGE_BYTES as usize, 0);
        assert!(check(MediaKind::Image, "image/png", &at_limit).is_ok());
        assert_eq!(
            check(MediaKind::Image, "image/png", &png(MAX_SIDE + 1, 10)),
            Err(MediaReason::TooManyPixels)
        );
        // Within the side, over the pixels.
        assert_eq!(
            check(MediaKind::Image, "image/png", &png(8000, 8000)),
            Err(MediaReason::TooManyPixels)
        );
        assert!(check(MediaKind::Image, "image/png", &png(8000, 5000)).is_ok());
        let mut doc = b"%PDF-1.7".to_vec();
        doc.resize(MAX_DOCUMENT_BYTES as usize + 1, b' ');
        assert_eq!(
            check(MediaKind::Document, "application/pdf", &doc),
            Err(MediaReason::TooLarge)
        );
    }

    #[test]
    fn documents_are_pdfs_images_or_named_office_files() {
        let pdf = check(MediaKind::Document, "text/html", b"%PDF-1.4 x").unwrap();
        assert_eq!(pdf.mime, "application/pdf");
        let image = check(MediaKind::Document, "", &jpeg(20, 30)).unwrap();
        assert_eq!(image.mime, "image/jpeg");
        let office = check(MediaKind::Document, OFFICE_TYPES[0], b"PK\x03\x04rest").unwrap();
        assert_eq!(office.mime, OFFICE_TYPES[0]);
        // A ZIP not named as an Office file, HTML, an executable, markup named as text: refused.
        for (declared, data) in [
            ("application/zip", &b"PK\x03\x04rest"[..]),
            ("text/html", b"<html>"),
            ("application/pdf", b"MZ\x90\x00"),
            ("text/plain", b"<p>hello</p>"),
            ("application/pdf", b""),
        ] {
            assert_eq!(
                check(MediaKind::Document, declared, data),
                Err(MediaReason::NotAllowed),
                "{declared}"
            );
        }
    }

    #[test]
    fn the_payload_names_the_file() {
        let image = json!({"message": {"type": "image", "image": {"id": "1500000000000001", "mime_type": "image/jpeg", "sha256": "x"}}});
        assert_eq!(
            event_files(&image),
            [InboundFile {
                kind: MediaKind::Image,
                position: 0,
                media_id: Some("1500000000000001".into()),
                declared_mime: "image/jpeg".into(),
                filename: String::new(),
            }]
        );
        let doc = json!({"message": {"type": "document", "document": {"id": "77", "mime_type": "Application/PDF", "filename": "teklif\u{0}.pdf"}}});
        let file = event_files(&doc).remove(0);
        assert_eq!(file.kind, MediaKind::Document);
        assert_eq!(file.declared_mime, "application/pdf");
        assert_eq!(file.filename, "teklif.pdf");
        // A voice message, a video, a sticker; and the business app's echo of a video.
        for (kind, expected) in [
            ("audio", MediaKind::Audio),
            ("video", MediaKind::Video),
            ("sticker", MediaKind::Image),
        ] {
            let m = json!({"message": {"type": kind, kind: {"id": "88", "mime_type": "x/y"}}});
            assert_eq!(event_files(&m)[0].kind, expected, "{kind}");
        }
        let echo = json!({"echo": {"type": "video", "video": {"id": "99", "caption": "Hazır"}}});
        assert_eq!(event_files(&echo)[0].media_id.as_deref(), Some("99"));
        // Text, an erased sender, an id that is not one: nothing.
        assert!(
            event_files(&json!({"message": {"type": "text", "text": {"body": "x"}}})).is_empty()
        );
        let mut erased = image.clone();
        erased["erased_identity"] = json!(true);
        assert!(event_files(&erased).is_empty());
        let bad = json!({"message": {"type": "image", "image": {"id": "../me"}}});
        assert!(event_files(&bad).is_empty());
        let url = json!({"message": {"type": "image", "image": {"id": "https://evil.example/x"}}});
        assert!(event_files(&url).is_empty());
    }

    /// A story shared in the chat (`ig_story`), the business's own or a customer's, is never a
    /// file to keep, whatever address it names.
    #[test]
    fn a_shared_story_is_never_a_file_to_keep() {
        for echo in [true, false] {
            let payload = json!({"messaging": {"message": {"mid": "m", "is_echo": echo, "attachments": [
                {"type": "ig_story", "payload": {"url": "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1"}}
            ]}}});
            assert!(direct_files(&payload).is_empty(), "{echo}");
        }
    }

    #[test]
    fn a_direct_messages_attachments_are_files_by_their_place() {
        let at = |kind: &str| json!({"type": kind, "payload": {"url": "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1"}});
        let payload = json!({"messaging": {"message": {"mid": "m_1", "attachments": [
            at("image"),
            {"type": "story_mention", "payload": {"url": "https://lookaside.fbsbx.com/story"}},
            at("audio"),
            {"type": "ephemeral"},
            at("video"),
            at("file"),
            {"type": "image", "payload": {"url": "https://scontent.xx.fbcdn.net/s.png", "sticker_id": 369239263222822u64}},
            at("ig_reel"),
            {"type": "fallback", "title": "Bir sayfa", "url": "https://l.facebook.com/l.php"},
            at("share"),
            at("image"),
        ]}}});
        let files = direct_files(&payload);
        let got: Vec<(u8, MediaKind)> = files.iter().map(|f| (f.position, f.kind)).collect();
        assert_eq!(
            got,
            [
                (0, MediaKind::Image),
                (2, MediaKind::Audio),
                (4, MediaKind::Video),
                (5, MediaKind::Document),
                (6, MediaKind::Image),
                (7, MediaKind::Video),
                (9, MediaKind::Image),
            ],
            "a story mention, a view-once message and a link are no file; the eleventh is past the cap"
        );
        assert!(
            files
                .iter()
                .all(|f| f.media_id.is_none() && f.filename.is_empty())
        );
        assert_eq!(
            event_address(&payload, 2).as_deref(),
            Some("https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1")
        );
        assert_eq!(event_address(&payload, 3), None);
        let mut erased = payload.clone();
        erased["erased_identity"] = json!(true);
        assert!(direct_files(&erased).is_empty());
        assert_eq!(event_address(&erased, 0), None);
        // An attachment without an address keeps no file.
        let bare =
            json!({"messaging": {"message": {"attachments": [{"type": "image", "payload": {}}]}}});
        assert!(direct_files(&bare).is_empty());
    }

    fn ftyp_box(major: &[u8; 4], brands: &[&[u8; 4]]) -> Vec<u8> {
        let size = 16 + 4 * brands.len() as u32;
        let mut out = size.to_be_bytes().to_vec();
        out.extend_from_slice(b"ftyp");
        out.extend_from_slice(major);
        out.extend_from_slice(&[0, 0, 2, 0]);
        for b in brands {
            out.extend_from_slice(*b);
        }
        out.extend_from_slice(b"\0\0\0\x08free");
        out
    }

    #[test]
    fn audio_and_video_are_what_their_bytes_are() {
        // Two MPEG 1 Layer III frames (128 kbit/s, 44.1 kHz: 417 bytes each), two ADTS frames.
        let mut mp3 = vec![0xFF, 0xFB, 0x90, 0x64];
        mp3.resize(417, 0);
        mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
        let adts_header = [0xFF, 0xF1, 0x50, 0x80, 0x01, 0x1F, 0xFC];
        let mut adts = adts_header.to_vec();
        adts.resize(8, 0);
        adts.extend_from_slice(&adts_header);
        // One frame header alone, a frame whose next is not one, an image's `ftyp`: not audio.
        for data in [
            &[0xFF, 0xFB, 0x90, 0x64][..],
            &mp3[..419],
            &[0xFF, 0xF1, 0x50, 0x80, 0x01, 0x1F, 0xFC, 0],
            &ftyp_box(b"heic", &[b"mif1", b"heic"]),
            &ftyp_box(b"qt  ", &[b"qt  "]),
        ] {
            assert_eq!(audio_type(data), None, "{data:?}");
        }
        // An EBML header of another document type is no WebM.
        assert_eq!(
            video_type(&[0x1A, 0x45, 0xDF, 0xA3, 0x42, 0x82, 0x88, b'm', b'a', b't']),
            None
        );
        for (data, mime) in [
            (&b"OggS\0\x02rest"[..], "audio/ogg"),
            (b"#!AMR\nrest", "audio/amr"),
            (b"RIFF\0\0\0\0WAVEfmt ", "audio/wav"),
            (b"ID3\x04\0rest", "audio/mpeg"),
            (&mp3, "audio/mpeg"),
            (&adts, "audio/aac"),
        ] {
            let ok = check(MediaKind::Audio, "application/pdf", data).unwrap();
            assert_eq!(ok.mime, mime);
            assert!(bytes_are(mime, data), "{mime}");
        }
        let m4a = ftyp_box(b"M4A ", &[b"M4A ", b"isom"]);
        assert_eq!(check(MediaKind::Audio, "", &m4a).unwrap().mime, "audio/mp4");
        let mp4 = ftyp_box(b"isom", &[b"isom", b"mp42"]);
        assert_eq!(check(MediaKind::Video, "", &mp4).unwrap().mime, "video/mp4");
        let mov = ftyp_box(b"qt  ", &[b"qt  "]);
        assert_eq!(
            check(MediaKind::Video, "", &mov).unwrap().mime,
            "video/quicktime"
        );
        let three = ftyp_box(b"3gp4", &[b"3gp4", b"isom"]);
        assert_eq!(
            check(MediaKind::Video, "", &three).unwrap().mime,
            "video/3gpp"
        );
        assert!(bytes_are("video/3gpp", &three));
        let webm = [
            0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x84, b'w', b'e', b'b', b'm',
        ];
        assert_eq!(
            check(MediaKind::Video, "", &webm).unwrap().mime,
            "video/webm"
        );
        // A declared type is never taken for the bytes: markup, a PDF, an executable, an image.
        for kind in [MediaKind::Audio, MediaKind::Video] {
            for data in [
                &b"<html><script>"[..],
                b"%PDF-1.7",
                b"MZ\x90\0",
                &png(10, 10),
                b"",
            ] {
                assert_eq!(
                    check(kind, "audio/ogg", data),
                    Err(MediaReason::NotAllowed),
                    "{kind:?}"
                );
            }
        }
        // An MP4 is no audio for the store unless it is named one; a WebM is no audio at all.
        assert!(!bytes_are("audio/ogg", &mp4));
        assert_eq!(
            check(MediaKind::Audio, "", &webm),
            Err(MediaReason::NotAllowed)
        );
        // The caps.
        let mut long = b"OggS".to_vec();
        long.resize(MAX_AUDIO_BYTES as usize + 1, 0);
        assert_eq!(
            check(MediaKind::Audio, "", &long),
            Err(MediaReason::TooLarge)
        );
        let mut long = mp4.clone();
        long.resize(MAX_VIDEO_BYTES as usize + 1, 0);
        assert_eq!(
            check(MediaKind::Video, "", &long),
            Err(MediaReason::TooLarge)
        );
    }

    #[test]
    fn a_gif_is_an_image_by_its_header() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&320u16.to_le_bytes());
        gif.extend_from_slice(&200u16.to_le_bytes());
        gif.extend_from_slice(&[0xF7, 0, 0]);
        let ok = check(MediaKind::Image, "image/jpeg", &gif).unwrap();
        assert_eq!(
            (ok.mime.as_str(), ok.width, ok.height),
            ("image/gif", Some(320), Some(200))
        );
        assert_eq!(
            check(MediaKind::Image, "", &gif[..8]),
            Err(MediaReason::NotAllowed)
        );
    }

    #[test]
    fn ordinary_business_files_pass_by_their_bytes_and_name() {
        let ole = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
        for declared in LEGACY_OFFICE_TYPES {
            assert_eq!(
                check(MediaKind::Document, declared, &ole).unwrap().mime,
                declared
            );
        }
        let text = "Ad;Adet\r\nVazo;2\n".as_bytes();
        assert_eq!(
            check(MediaKind::Document, "text/csv", text).unwrap().mime,
            "text/csv"
        );
        assert_eq!(
            check(
                MediaKind::Document,
                "TEXT/PLAIN",
                "Merhaba, ölçü 30 cm\t✓".as_bytes()
            )
            .unwrap()
            .mime,
            "text/plain"
        );
        let card = b"\xEF\xBB\xBFBEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ornek\r\nEND:VCARD\r\n";
        assert_eq!(
            check(MediaKind::Document, "text/x-vcard", card)
                .unwrap()
                .mime,
            "text/vcard"
        );
        for (declared, data) in [
            // A compound file not named as an Office one (an Outlook message, an installer).
            ("application/octet-stream", &ole[..]),
            // Markup is never text, whatever it is called.
            ("text/plain", b"<svg onload=alert(1)>"),
            ("text/csv", b"  <html><body>"),
            // Not UTF-8, a NUL, an escape.
            ("text/plain", b"\xff\xfe\x00h"),
            ("text/plain", b"a\x00b"),
            ("text/plain", b"a\x1b[31m"),
            ("text/plain", b"   \n"),
            // A vCard that does not begin as one; text that is not named text.
            ("text/vcard", b"FN:Ornek"),
            ("application/pdf", b"hello"),
            ("text/html", b"hello"),
        ] {
            assert_eq!(
                check(MediaKind::Document, declared, data),
                Err(MediaReason::NotAllowed),
                "{declared}"
            );
        }
    }

    #[test]
    fn failures_back_off_then_give_up() {
        let now = OffsetDateTime::UNIX_EPOCH;
        assert_eq!(next_attempt(1, now), Some(now + Duration::minutes(1)));
        assert_eq!(next_attempt(2, now), Some(now + Duration::minutes(10)));
        assert_eq!(next_attempt(4, now), Some(now + Duration::minutes(360)));
        assert_eq!(next_attempt(MAX_ATTEMPTS, now), None);
        assert_eq!(
            classify(&ConnectorError::permanent("the media file is too large")),
            Ok(MediaReason::TooLarge)
        );
        assert_eq!(
            classify(&ConnectorError::permanent("HTTP 404")),
            Ok(MediaReason::Expired)
        );
        assert_eq!(classify(&ConnectorError::transient("down")), Err(()));
        assert_eq!(classify(&ConnectorError::throttle(None)), Err(()));
        assert_eq!(classify(&ConnectorError::auth("revoked")), Err(()));
    }
}

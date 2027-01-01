//! Sending files.
//!
//! A reply or a send (`inbox.reply`, `inbox.send`) may carry files: studio uploads or library
//! materials. What a file is comes from its bytes alone ([`sniff_sent`], the sniffers reading
//! uses), and the channel's table ([`channel_takes`]) decides whether and as what it goes; nothing
//! is transcoded. The provider fetches a chat file from an address of the file store signed for
//! that one send and that one file (`FileStore::send_url`, [`SEND_URL_MINUTES`]); an email carries
//! its files as MIME attachments read from the store when it goes out.

use super::*;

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
/// The longest caption a file is sent with, in characters (WhatsApp's own limit for an image's,
/// a video's and a document's).
pub const MAX_CAPTION_CHARS: usize = 1024;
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
/// (`materials::files::PDF_LIMIT`), so nothing is promised that cannot be uploaded.
pub const MAX_SENT_PDF_BYTES: u64 = materials::files::PDF_LIMIT;
/// The most bytes of an Office document or a plain text sent on any channel: the most the file
/// store keeps of one (`usecases::files::SEND_DOCUMENT_LIMIT`).
pub const MAX_SENT_OFFICE_BYTES: u64 = crate::usecases::files::SEND_DOCUMENT_LIMIT;
/// The most bytes of a Messenger image: the most studio's upload keeps of an image
/// (`materials::files::IMAGE_LIMIT`, under Messenger's 25 MB, unverified).
pub const MAX_MESSENGER_IMAGE_BYTES: u64 = materials::files::IMAGE_LIMIT;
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
pub(super) fn base64_wire(n: usize) -> usize {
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
    pub(super) fn reason(self, reason: &'static str) -> &'static str {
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
pub(super) fn opus_channels(head: &[u8]) -> Option<u8> {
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
    use super::super::consumer::titled;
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
/// publication fence (`materials::library::blocked_derivatives`, `material_source_restricted`): a
/// derivative whose source is restricted, erased or unfiled, whatever its own share says.
pub(super) async fn material_refused(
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
    if materials::library::blocked_derivatives(r)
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

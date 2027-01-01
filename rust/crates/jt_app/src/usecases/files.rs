//! What the workspace's file store (`ports::files::FileStore`) keeps: studio's media, checked by
//! studio's own rules (`materials::files::validate_upload`), and the files a device bridge uploads
//! (`devices::bridge`): a screenshot, which is a PNG image and so passes studio's rules, and a
//! file pulled off a phone, which can be anything; and the audio and video files of chat messages
//! (`usecases::inbox::media`, [`CHAT_TYPES`]) beside the images, MP4 and QuickTime videos studio
//! keeps too. Studio's flows check its own rules on every file they take, so a pulled file or a
//! chat's audio never becomes studio media.

use crate::error::AppError;
use crate::ports::connectors::MediaUpload;
use crate::usecases::materials::files::{
    VIDEO_LIMIT, invalid, limit, validate_intake, validate_upload,
};

/// The type of a file a device bridge pulled off a phone: any bytes.
pub const OCTET_STREAM: &str = "application/octet-stream";
/// The type of a screenshot.
pub const PNG: &str = "image/png";
/// The first bytes of every PNG image.
pub const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// How many first bytes of a streamed file [`validate_stored_head`] is given: enough for a
/// video's `ftyp` box, which names its brands.
pub const HEAD_BYTES: usize = 4096;
/// The most bytes of a file a device bridge uploads (a pulled file): 95 MiB. The servers the bridge
/// reaches sit behind Cloudflare, whose Free and Pro plans refuse a request body over 100 MB
/// (`413` at the edge, before this server sees it); 95 MiB stays under it. The bridge program
/// holds `pull_file` and its uploads to the same bound (`jeeta-device-bridge`'s
/// `MAX_UPLOAD_BYTES`).
pub const DEVICE_FILE_LIMIT: u64 = 95 * 1024 * 1024;
/// The most bytes the file store keeps in one file: the largest of studio's video limit and
/// [`DEVICE_FILE_LIMIT`].
pub const STORED_LIMIT: u64 = if DEVICE_FILE_LIMIT > VIDEO_LIMIT {
    DEVICE_FILE_LIMIT
} else {
    VIDEO_LIMIT
};

/// The types the store keeps for chat files beside studio's: audio (a voice message among them)
/// and the video containers studio does not take. The inbox's media job stores a file of one only
/// once its bytes were found to be it (`usecases::inbox::media::check`), and the store checks
/// them again ([`validate_stored`]). Studio's own rules (`materials::files::limit`) refuse every one,
/// so none becomes studio media.
pub const CHAT_TYPES: [&str; 8] = [
    "audio/ogg",
    "audio/mpeg",
    "audio/mp4",
    "audio/aac",
    "audio/amr",
    "audio/wav",
    "video/3gpp",
    "video/webm",
];
/// The most bytes of a file of one of [`CHAT_TYPES`] the store keeps: the inbox's largest chat
/// video (`usecases::inbox::media::MAX_VIDEO_BYTES`).
pub const CHAT_LIMIT: u64 = 25 * 1024 * 1024;
/// The most bytes of a file of one of [`SEND_DOCUMENT_TYPES`] the store keeps: a chat document's
/// (`usecases::inbox::media::MAX_DOCUMENT_BYTES`), the bound its check reads it within.
pub const SEND_DOCUMENT_LIMIT: u64 = crate::usecases::inbox::media::MAX_DOCUMENT_BYTES;
/// The document types the store keeps for a file the team sends a customer
/// (`usecases::inbox::media`) beside studio's PDF: Office and legacy Office files and plain text,
/// each only once its bytes were found to be it (`usecases::inbox::media::check`, a document: a
/// ZIP or a compound file named as one of these, or plain UTF-8 text that is not markup). Studio's
/// own rules (`materials::files::limit`) refuse every one, so none becomes studio media.
pub const SEND_DOCUMENT_TYPES: [&str; 7] = [
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/msword",
    "application/vnd.ms-excel",
    "application/vnd.ms-powerpoint",
    "text/plain",
];

/// Whether a file of type `mime` is kept for sending only ([`CHAT_TYPES`],
/// [`SEND_DOCUMENT_TYPES`]): studio's upload takes it as a file to send a customer, never as a
/// medium (`materials::files::is_media` refuses it).
pub fn send_only(mime: &str) -> bool {
    CHAT_TYPES.contains(&mime) || SEND_DOCUMENT_TYPES.contains(&mime)
}

/// The largest stored file of type `mime` the store serves: a pulled file's, studio's limit of
/// its type, or a chat file's ([`CHAT_LIMIT`]); `None` for a type the store does not keep.
pub fn stored_limit(mime: &str) -> Option<u64> {
    if mime == OCTET_STREAM {
        Some(DEVICE_FILE_LIMIT)
    } else if CHAT_TYPES.contains(&mime) {
        Some(CHAT_LIMIT)
    } else if SEND_DOCUMENT_TYPES.contains(&mime) {
        Some(SEND_DOCUMENT_LIMIT)
    } else {
        limit(mime).ok()
    }
}

/// Whether `name` can be a stored file's name: 1 to 255 bytes, no path separator, no control
/// character, neither `.` nor `..`.
pub fn filename_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
        && !matches!(name, "." | "..")
}

/// `Ok` for a file the store keeps: a pulled file ([`OCTET_STREAM`], at most
/// [`DEVICE_FILE_LIMIT`] bytes, empty too, with a [`filename_ok`] name), a chat file of one of
/// [`CHAT_TYPES`] (1 to [`CHAT_LIMIT`] bytes that are that type by their first bytes,
/// `usecases::inbox::media::bytes_are`, with a [`filename_ok`] name), a document to send of one
/// of [`SEND_DOCUMENT_TYPES`] (1 to [`SEND_DOCUMENT_LIMIT`] bytes its bytes are, as a chat document is
/// checked, with a [`filename_ok`] name), or what studio's `validate_upload` takes. Else studio's
/// `VALIDATION` "invalid media".
pub fn validate_stored(u: &MediaUpload) -> Result<(), AppError> {
    if CHAT_TYPES.contains(&u.mime.as_str()) {
        let size = u.bytes.len() as u64;
        if size == 0
            || size > CHAT_LIMIT
            || !filename_ok(&u.filename)
            || !crate::usecases::inbox::media::bytes_are(&u.mime, &u.bytes)
        {
            return Err(invalid());
        }
        return Ok(());
    }
    if SEND_DOCUMENT_TYPES.contains(&u.mime.as_str()) {
        use crate::ports::message_media::MediaKind;
        let size = u.bytes.len() as u64;
        let checked =
            crate::usecases::inbox::media::check(MediaKind::Document, &u.mime, &u.bytes).ok();
        if size == 0
            || size > SEND_DOCUMENT_LIMIT
            || !filename_ok(&u.filename)
            || checked.is_none_or(|c| c.mime != u.mime)
        {
            return Err(invalid());
        }
        return Ok(());
    }
    if u.mime != OCTET_STREAM {
        return validate_upload(u);
    }
    if u.bytes.len() as u64 > DEVICE_FILE_LIMIT || !filename_ok(&u.filename) {
        return Err(invalid());
    }
    Ok(())
}

/// Whether the file store can take a file of type `mime` as a stream: one whose check needs no
/// more than its first bytes ([`validate_stored_head`]): a pulled file, or any type studio keeps
/// (its first bytes say its type: a PNG image, a screenshot's type, among them).
pub fn streams(mime: &str) -> bool {
    mime == OCTET_STREAM || limit(mime).is_ok()
}

/// `Ok` for a streamed file the store keeps: of type `mime` (one that [`streams`]), named
/// `filename`, `size` bytes long, whose first [`HEAD_BYTES`] bytes (or all, when it is shorter)
/// are `head`. The same check [`validate_stored`] makes of the whole file (studio's
/// `validate_head`, which refuses a video whose `ftyp` box does not fit in the head).
pub fn validate_stored_head(
    mime: &str,
    filename: &str,
    size: u64,
    head: &[u8],
) -> Result<(), AppError> {
    if mime != OCTET_STREAM {
        return validate_intake(mime, filename, size, head);
    }
    if size > DEVICE_FILE_LIMIT || !filename_ok(filename) {
        return Err(invalid());
    }
    Ok(())
}

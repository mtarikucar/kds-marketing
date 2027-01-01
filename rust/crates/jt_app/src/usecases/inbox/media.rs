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

use crate::usecases::materials;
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

mod fetch;
mod inbound;
mod outbound;
mod read;
mod types;

pub use fetch::*;
pub use inbound::*;
pub use outbound::*;
pub use read::*;
pub use types::*;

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
pub const MAX_DOCUMENT_BYTES: u64 = 10 * 1024 * 1024;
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

#[cfg(test)]
mod tests;

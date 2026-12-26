//! Durable tenant media ingestion and evidence-based retention. Payloads are never logged.
use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{
        connectors::MediaUpload,
        files::{ByteSource, Staged, StagedUpload, StoredFile},
    },
    usecases::{Deps, ledger_entry},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use jt_studio::*;
use jt_tenancy::WorkspaceId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Duration;
use url::Url;

pub const IMAGE_LIMIT: u64 = 25_000_000;
pub const VIDEO_LIMIT: u64 = 200_000_000;
/// A PDF (a price list, a catalogue) is stored as knowledge only: a card's or a note's
/// attachment, never a material or a post's medium (design 2026-11-19 D17, [`is_media`]).
pub const PDF_LIMIT: u64 = 20_000_000;
/// `application/pdf`.
pub const PDF: &str = "application/pdf";
/// `video/quicktime`, as a phone records a video: stored for a production's source only, never a
/// post's medium (design 2026-11-29 §5.6.6, D17; [`source_only`]). Only a person's streamed
/// upload (`studio.file_stream`) takes one; the agent renders an MP4 from it.
pub const QUICKTIME: &str = "video/quicktime";
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum UploadContent {
    BytesBase64 { data: String },
    SourceUrl { url: Url },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileUploadInput {
    pub request_key: String,
    pub filename: String,
    pub mime: String,
    pub content: UploadContent,
}
pub fn invalid() -> AppError {
    AppError::validation("invalid media", json!({"field":"media"}))
}
/// The largest stored file of type `mime`: an image, an MP4 or QuickTime video or a PDF; any other
/// type is `VALIDATION` "invalid media".
pub fn limit(mime: &str) -> Result<u64, AppError> {
    match mime {
        "image/jpeg" | "image/png" | "image/webp" | "image/gif" => Ok(IMAGE_LIMIT),
        "video/mp4" | QUICKTIME => Ok(VIDEO_LIMIT),
        PDF => Ok(PDF_LIMIT),
        _ => Err(invalid()),
    }
}
/// Whether a stored file of type `mime` can be a medium: a material, or what a post shows. A PDF
/// is stored for the knowledge base only; a QuickTime video for a production's source only
/// ([`source_only`]).
pub fn is_media(mime: &str) -> bool {
    limit(mime).is_ok() && mime != PDF && mime != QUICKTIME
}
/// Whether a stored file of type `mime` may be a production's source but is never what a post
/// shows: a QuickTime video (design 2026-11-29 §5.6.6). A delivery, a proposal and a piece that
/// would show one are refused `media_not_postable`; the agent renders an MP4 from it instead.
pub fn source_only(mime: &str) -> bool {
    mime.trim().eq_ignore_ascii_case(QUICKTIME)
}
/// The `reason` a delivery, a proposal or a piece is refused for when it would show a stored
/// file that is a production's source only ([`source_only`]).
pub const MEDIA_NOT_POSTABLE: &str = "media_not_postable";
/// [`limit`] for a medium ([`is_media`]): a PDF is `VALIDATION` "invalid media" too.
pub fn media_limit(mime: &str) -> Result<u64, AppError> {
    if is_media(mime) {
        limit(mime)
    } else {
        Err(invalid())
    }
}
pub fn validate_upload(u: &MediaUpload) -> Result<(), AppError> {
    validate_head(&u.mime, &u.filename, u.bytes.len() as u64, &u.bytes)
}
/// `Ok` for a file of type `mime` named `filename`, `size` bytes long, whose first bytes are
/// `head` (all of them when `head` is `size` bytes long), as [`validate_upload`] judges a file
/// held whole: a type the store keeps, `1..=` its limit, a name it takes, and first bytes that are
/// that type's. What a streamed upload is checked by (`usecases::files::validate_stored_head`),
/// given the first [`crate::usecases::files::HEAD_BYTES`] bytes: the same answer as for the whole
/// file, except that a video whose `ftyp` box does not fit in them is refused.
pub fn validate_head(mime: &str, filename: &str, size: u64, head: &[u8]) -> Result<(), AppError> {
    let max = limit(mime)?;
    if size == 0 || size > max || !crate::usecases::files::filename_ok(filename) {
        return Err(invalid());
    }
    let whole = head.len() as u64 == size;
    let b = head;
    let matches = match mime {
        "image/jpeg" => b.starts_with(&[0xff, 0xd8, 0xff]),
        "image/png" => b.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/gif" => b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a"),
        "image/webp" => b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"),
        "video/mp4" => mp4_file_type(b, whole).is_some_and(|ftyp| brands(ftyp).any(mp4_brand)),
        // A QuickTime movie names the `qt  ` brand (Apple's QuickTime File Format, `ftyp`).
        QUICKTIME => {
            mp4_file_type(b, whole).is_some_and(|ftyp| brands(ftyp).any(|brand| brand == b"qt  "))
        }
        PDF => b.starts_with(b"%PDF-"),
        _ => false,
    };
    if !matches {
        return Err(invalid());
    }
    Ok(())
}
/// [`validate_head`] for a file coming in (an upload, a streamed file, a piece's bytes): also
/// refuses an MP4 whose major brand is QuickTime's (`qt  `), whatever else it lists, so a
/// QuickTime movie is never stored as a postable MP4. Files stored before are read as they were
/// ([`validate_upload`]).
pub fn validate_intake(mime: &str, filename: &str, size: u64, head: &[u8]) -> Result<(), AppError> {
    validate_head(mime, filename, size, head)?;
    let whole = head.len() as u64 == size;
    if mime == "video/mp4" && mp4_file_type(head, whole).is_some_and(|ftyp| &ftyp[..4] == b"qt  ") {
        return Err(invalid());
    }
    Ok(())
}
/// The brands an `ftyp` payload names: its major brand, then its compatible brands (never its
/// minor version).
fn brands(ftyp: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::once(&ftyp[..4]).chain(ftyp[8..].chunks_exact(4))
}
/// Read only the declared ftyp box: major brand, minor version, then four-byte
/// compatible brands. Never interpret following boxes or the minor version as brands. `bytes` is
/// the whole file when `whole`, else its first bytes: a box that runs to the end of the file
/// (size 0) is then not known.
fn mp4_file_type(bytes: &[u8], whole: bool) -> Option<&[u8]> {
    if bytes.get(4..8)? != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
    let (size, header) = match size {
        0 if !whole => return None,
        0 => (bytes.len(), 8),
        1 => (
            usize::try_from(u64::from_be_bytes(bytes.get(8..16)?.try_into().ok()?)).ok()?,
            16,
        ),
        size => (usize::try_from(size).ok()?, 8),
    };
    let payload = bytes.get(..size)?.get(header..)?;
    if payload.len() < 8 || !(payload.len() - 8).is_multiple_of(4) {
        return None;
    }
    Some(payload)
}

fn mp4_brand(brand: &[u8]) -> bool {
    matches!(
        brand,
        b"isom"
            | b"iso2"
            | b"iso3"
            | b"iso4"
            | b"iso5"
            | b"iso6"
            | b"mp41"
            | b"mp42"
            | b"avc1"
            | b"dash"
            | b"M4V "
    )
}

pub(crate) fn key(key: &str) -> Result<(), AppError> {
    if key.trim().is_empty() || key.len() > 200 {
        Err(AppError::validation(
            "request key required (max 200 bytes)",
            json!({"field":"request_key"}),
        ))
    } else {
        Ok(())
    }
}
pub(crate) fn encode<T: Serialize>(i: &T) -> Result<Value, AppError> {
    serde_json::to_value(i).map_err(|_| invalid())
}
pub(crate) fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, AppError> {
    serde_json::from_value(v).map_err(|_| AppError::internal("invalid receipt"))
}
/// Physical reads and metadata checks run under the caller's control fence when adopting a file.
pub(crate) async fn available(
    d: &Deps,
    ws: WorkspaceId,
    f: &StoredFile,
) -> Result<MediaUpload, AppError> {
    use sha2::{Digest, Sha256};
    if f.workspace_id != ws || f.deleted_at.is_some() {
        return Err(AppError::not_found("file"));
    }
    let u = d.files.read(ws, f.id).await?;
    validate_upload(&u)?;
    let hash: String = Sha256::digest(&u.bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if u.bytes.len() as u64 != f.size_bytes
        || u.mime != f.mime
        || u.filename != f.filename
        || hash != f.sha256
    {
        return Err(invalid());
    }
    Ok(u)
}
/// [`available`] for a file kept to send a customer (`usecases::files::send_only`): there, whole,
/// and still what the store takes of its type (`usecases::files::validate_stored`).
async fn sendable_available(d: &Deps, ws: WorkspaceId, f: &StoredFile) -> Result<(), AppError> {
    use sha2::{Digest, Sha256};
    if f.workspace_id != ws || f.deleted_at.is_some() {
        return Err(AppError::not_found("file"));
    }
    let u = d.files.read(ws, f.id).await?;
    crate::usecases::files::validate_stored(&u)?;
    let hash: String = Sha256::digest(&u.bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if u.bytes.len() as u64 != f.size_bytes
        || u.mime != f.mime
        || u.filename != f.filename
        || hash != f.sha256
    {
        return Err(invalid());
    }
    Ok(())
}
pub async fn upload_bytes(
    d: &Deps,
    ws: WorkspaceId,
    id: FileId,
    u: MediaUpload,
) -> Result<StoredFile, AppError> {
    validate_intake(&u.mime, &u.filename, u.bytes.len() as u64, &u.bytes)?;
    d.files.put(ws, id, u).await
}
#[derive(Default)]
pub(crate) struct Staging {
    pub files: Vec<StoredFile>,
    ids: Vec<FileId>,
    pub commit_started: bool,
}
impl Staging {
    pub fn new() -> Self {
        Self {
            files: vec![],
            ids: vec![],
            commit_started: false,
        }
    }
    pub async fn put(
        &mut self,
        d: &Deps,
        ws: WorkspaceId,
        u: MediaUpload,
    ) -> Result<StoredFile, AppError> {
        let id = FileId(d.ids.uuid());
        self.ids.push(id);
        let f = upload_bytes(d, ws, id, u).await?;
        self.files.push(f.clone());
        Ok(f)
    }
    pub async fn compensate(&self, d: &Deps, ws: WorkspaceId) {
        if !self.commit_started {
            for id in &self.ids {
                let _ = d.files.delete(ws, *id).await;
            }
        }
    }
}
/// Stores a medium for Studio (or a PDF, which only the knowledge base takes, design 2026-11-19
/// D17; or a file to send a customer from the inbox, `usecases::files::send_only`: an audio, a
/// 3GP or WebM video, an Office document or plain text, checked by its bytes, never a medium),
/// replayed by `request_key`. Needs `materials.work` and an active
/// workspace, not an approved strategy (spec 2026-11-03 D35): the owner gathers materials before
/// and while the strategy is worked out.
pub async fn file_upload(d: &Deps, ctx: &Ctx, i: FileUploadInput) -> Result<StoredFile, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.file_upload",
    ))?;
    let mut stage = Staging::new();
    let result = file_upload_in(d, ctx, i, &mut stage).await;
    stage.compensate(d, ctx.workspace_id).await;
    result
}
/// What [`file_upload`] takes a file of type `mime` as: whether it is a file to send a customer
/// only (`usecases::files::send_only`), and the most bytes it may be. A type the store does not
/// keep, and a phone's QuickTime video (which comes as a person's stream only,
/// `studio.file_stream`), are `VALIDATION` "invalid media".
pub(crate) fn upload_rules(mime: &str) -> Result<(bool, u64), AppError> {
    // A file to send a customer (an audio, a 3GP or WebM video, an Office document, plain text)
    // is kept within its own bound and checked as the store checks it; never a medium.
    let send_only = crate::usecases::files::send_only(mime);
    let max = if send_only {
        crate::usecases::files::stored_limit(mime).ok_or_else(invalid)?
    } else {
        limit(mime)?
    };
    if source_only(mime) {
        return Err(invalid());
    }
    Ok((send_only, max))
}
async fn file_upload_in(
    d: &Deps,
    ctx: &Ctx,
    i: FileUploadInput,
    stage: &mut Staging,
) -> Result<StoredFile, AppError> {
    key(&i.request_key)?;
    let (send_only, max) = upload_rules(&i.mime)?;
    // Only a digest of bytes/URLs reaches request storage.
    let payload = json!(crate::usecases::hash_token(&encode(&i)?.to_string()));
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        super::chain::active(r.as_mut()).await?;
        if let Some(v) = r
            .studio()
            .request_replay("studio.file_upload", &i.request_key, &payload)
            .await?
        {
            return decode(v);
        }
    }
    let upload = match i.content {
        UploadContent::BytesBase64 { data } => {
            if data.len() as u64 > 4 * max.div_ceil(3) {
                return Err(invalid());
            }
            MediaUpload {
                bytes: STANDARD.decode(data).map_err(|_| invalid())?,
                mime: i.mime,
                filename: i.filename,
            }
        }
        UploadContent::SourceUrl { url } => {
            d.media_fetch
                .fetch(ctx.workspace_id, &url, &i.mime, &i.filename)
                .await?
        }
    };
    store_upload(
        d,
        ctx,
        &i.request_key,
        &payload,
        upload,
        send_only,
        None,
        stage,
    )
    .await
}
/// The second half of [`file_upload`], for a file whose bytes are in hand, `upload`: checked by
/// its bytes against its type, written to the file store under a fresh id, read back whole and
/// compared, then recorded, ledgered (`studio.file_upload`, with `via` when given) and kept as the
/// receipt of `request_key` (replayed with `payload`) in one transaction.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn store_upload(
    d: &Deps,
    ctx: &Ctx,
    request_key: &str,
    payload: &Value,
    upload: MediaUpload,
    send_only: bool,
    via: Option<&str>,
    stage: &mut Staging,
) -> Result<StoredFile, AppError> {
    if send_only {
        crate::usecases::files::validate_stored(&upload)?;
    } else {
        validate_intake(
            &upload.mime,
            &upload.filename,
            upload.bytes.len() as u64,
            &upload.bytes,
        )?;
    }
    // Fresh IDs make failed or competing uploads independent. No byte write occurs under a DB lock.
    let file = if send_only {
        let id = FileId(d.ids.uuid());
        stage.ids.push(id);
        let f = d.files.put(ctx.workspace_id, id, upload).await?;
        stage.files.push(f.clone());
        f
    } else {
        stage.put(d, ctx.workspace_id, upload).await?
    };
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    super::chain::active(r.as_mut()).await?;
    if let Some(v) = r
        .studio()
        .request_replay("studio.file_upload", request_key, payload)
        .await?
    {
        return decode(v);
    }
    if send_only {
        sendable_available(d, ctx.workspace_id, &file).await?;
    } else {
        available(d, ctx.workspace_id, &file).await?;
    }
    r.studio().save_file(file.clone()).await?;
    let mut evidence = json!({"sha256":file.sha256,"size_bytes":file.size_bytes,"mime":file.mime});
    if let Some(via) = via {
        evidence["via"] = json!(via);
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.file_upload",
            "studio_file",
            file.id,
            evidence,
        )?)
        .await?;
    r.studio()
        .request_receipt("studio.file_upload", request_key, payload, &encode(&file)?)
        .await?;
    stage.commit_started = true;
    r.commit().await?;
    Ok(file)
}

/// How long a streamed upload ([`file_stream`]) may go without its client sending a byte before
/// it is refused and nothing of it is kept.
pub const STREAM_IDLE: std::time::Duration = std::time::Duration::from_secs(60);
/// The longest one streamed request (a whole file or one part) may take, however steadily its
/// client sends: a 200 MB file in one request at about 111 KB/s, a part at a twentieth of that.
pub const STREAM_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// The slowest a streamed request's body may come, on average since it began, once
/// [`STREAM_RATE_GRACE`] has passed: 16 KiB/s. Any part that can land within [`STREAM_DEADLINE`]
/// comes faster than that (a part of [`PART_LIMIT`] needs about 27 KiB/s, the panel's 32 MB parts
/// about 17.4 KiB/s), and a slow home uplink of 256 kbit/s sends about 31 KiB/s: so the floor
/// never refuses a part that could land, while a body that only trickles, to hold one of the
/// workspace's stream turns, is cut off within a few minutes instead of half an hour.
pub const STREAM_RATE_FLOOR: u64 = 16 * 1024;
/// How long a streamed request's body may come slower than [`STREAM_RATE_FLOOR`] before the floor
/// applies: a connection's slow start, a phone waking its radio.
pub const STREAM_RATE_GRACE: std::time::Duration = std::time::Duration::from_secs(120);

/// `studio.file_stream`'s request, as its route reads it off the request's headers; the body is
/// the file itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileStreamInput {
    /// `X-Jeeta-Request-Key`: a retry with the same key answers the file stored the first time.
    pub request_key: String,
    /// `X-Jeeta-Filename`, decoded.
    pub filename: String,
    /// `Content-Type`, as sent: the file's type.
    pub content_type: Option<String>,
    /// `Content-Length`, when sent: a length over the type's limit is refused before the body is
    /// read.
    pub declared_len: Option<u64>,
    /// `Content-Range`, when sent: the body is one part of the file (`bytes a-b/total`), or, with
    /// no body, a question of how much of it the server holds (`bytes */total`). Absent: the body
    /// is the whole file.
    pub content_range: Option<String>,
}

/// `studio.file_stream`'s answer: the stored file once the whole file, or its last part, is in,
/// as [`file_upload`] answers it; else how much of the file the server holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum StreamOut {
    Stored(StoredFile),
    Received(Received),
}

/// How many bytes of a file sent in parts the server holds, from its first byte, of `total`: the
/// next part starts at `received`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Received {
    pub received: u64,
    pub total: u64,
}

/// The longest part of a file sent in parts: well under the 100 MB a request body may be on its
/// way to the server (Cloudflare refuses a longer one with a `413` of its own); the panel sends
/// parts of about 32 MB.
pub const PART_LIMIT: u64 = 50_000_000;
/// How many files one person may have half sent at once.
pub const MAX_OPEN_UPLOADS_PER_PERSON: usize = 5;
/// How many files a workspace's people may have half sent at once.
pub const MAX_OPEN_UPLOADS_PER_WORKSPACE: usize = 10;
/// How long a half-sent file is kept after its last part: then its bytes go (at its next part,
/// another's first, or the file cleanup job, which runs daily: so within a day more).
pub const STAGE_TTL: Duration = Duration::hours(24);

/// The namespace of the ids of uploads sent in parts ([`upload_id`]).
const UPLOAD_NAMESPACE: uuid::Uuid =
    uuid::Uuid::from_u128(0x6a65_6574_615f_7374_7265_616d_5f75_706c);

/// The id of the upload person `by` of workspace `ws` sends in parts under `request_key`: one
/// upload per person and key, never another person's or workspace's, and never a file's id.
pub fn upload_id(ws: WorkspaceId, by: jt_tenancy::UserId, request_key: &str) -> uuid::Uuid {
    uuid::Uuid::new_v5(
        &UPLOAD_NAMESPACE,
        format!("{ws}\n{by}\n{request_key}").as_bytes(),
    )
}

/// The id of the file upload `upload` becomes ([`upload_id`]): derived from it, so the last step
/// can be repeated and finds the file an earlier one stored.
pub fn promoted_id(upload: uuid::Uuid) -> FileId {
    FileId(uuid::Uuid::new_v5(&upload, b"file"))
}

/// What a `Content-Range` request header says of the body ([`FileStreamInput::content_range`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartRange {
    /// Bytes `start` through `end` (inclusive) of a file of `total` bytes.
    Bytes { start: u64, end: u64, total: u64 },
    /// No bytes: how many of a file of `total` bytes the server holds.
    Ask { total: u64 },
}

/// `bytes a-b/total` (`a <= b < total`) or `bytes */total`, the unit in any case; anything else
/// is `VALIDATION` naming `content_range`.
fn part_range(value: &str) -> Result<PartRange, AppError> {
    let malformed = || {
        AppError::validation(
            "Content-Range is `bytes a-b/total` or `bytes */total`",
            json!({"field":"content_range"}),
        )
    };
    let digits = |s: &str| -> Result<u64, AppError> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(malformed());
        }
        s.parse().map_err(|_| malformed())
    };
    let (unit, spec) = value.trim().split_once(' ').ok_or_else(malformed)?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return Err(malformed());
    }
    let (range, total) = spec.trim().split_once('/').ok_or_else(malformed)?;
    let total = digits(total)?;
    if range == "*" {
        return Ok(PartRange::Ask { total });
    }
    let (start, end) = range.split_once('-').ok_or_else(malformed)?;
    let (start, end) = (digits(start)?, digits(end)?);
    if start > end || end >= total {
        return Err(malformed());
    }
    Ok(PartRange::Bytes { start, end, total })
}

/// `CONFLICT` with `reason` about an upload sent in parts, saying how much of it the server holds
/// (`received`, where the next part must start) and of what length.
fn upload_conflict(reason: &str, received: u64, total: u64) -> AppError {
    let message = match reason {
        "upload_busy" => "another request is sending a part of this upload: ask how much is held",
        "upload_changed" => {
            "a part names another file than the upload's first part: send it under another \
             request key"
        }
        _ => "a part continues exactly where the held bytes end: send the one from `received`",
    };
    AppError {
        code: ErrorCode::Conflict,
        message: message.into(),
        details: json!({"reason":reason,"received":received,"total":total}),
    }
}

/// `CONFLICT` `upload_changed`: a part names another length, type or name than the upload's first
/// part did, which `s` is.
fn upload_changed(s: &Staged) -> AppError {
    let mut e = upload_conflict("upload_changed", s.received, s.upload.total);
    e.details["mime"] = json!(s.upload.mime);
    e.details["filename"] = json!(s.upload.filename);
    e
}

/// A store's `CONFLICT` about staged upload `id` (`FileStore::stage_append`) as this route answers
/// it: `upload_busy` says where the part it is a retry of started (`start`, the other writer's
/// bytes still coming), the others what the store holds; and of what length (`total`); any other
/// error, and a conflict of another reason (`file_exists`), as it is.
async fn store_conflict(
    d: &Deps,
    ws: WorkspaceId,
    id: uuid::Uuid,
    e: AppError,
    start: u64,
    total: u64,
) -> AppError {
    if e.code != ErrorCode::Conflict {
        return e;
    }
    let held = e.details["received"].as_u64().unwrap_or_default();
    match e.details["reason"].as_str() {
        Some("upload_busy") => upload_conflict("upload_busy", start, total),
        Some("upload_changed") => match d.files.stage(ws, id).await {
            Ok(Some(s)) => upload_changed(&s),
            _ => upload_conflict("upload_changed", held, total),
        },
        Some("upload_offset") => upload_conflict("upload_offset", held, total),
        _ => e,
    }
}

/// `VALIDATION` naming `body`: a part whose body is not `len` bytes, as its range says.
fn part_length(len: u64) -> AppError {
    AppError::validation(
        format!("the part's body is not the {len} bytes its range names"),
        json!({"field":"body","reason":"part_length","expected":len}),
    )
}

/// `VALIDATION` "invalid media" naming a file over its type's limit of `max` bytes.
pub(crate) fn too_large(max: u64) -> AppError {
    AppError::validation(
        format!("a file of this type is at most {max} bytes"),
        json!({"field":"media","reason":"too_large","max_bytes":max}),
    )
}

/// `VALIDATION` naming `body`: a body that sent nothing for `idle`.
fn stalled(idle: std::time::Duration) -> AppError {
    AppError::validation(
        format!("the body sent nothing for {} seconds", idle.as_secs()),
        json!({"field":"body","reason":"idle"}),
    )
}

/// `VALIDATION` naming `body`: a request that ran past [`STREAM_DEADLINE`].
fn past_deadline() -> AppError {
    AppError::validation(
        format!(
            "one request may take at most {} minutes: send smaller parts",
            STREAM_DEADLINE.as_secs() / 60
        ),
        json!({"field":"body","reason":"deadline"}),
    )
}

/// `VALIDATION` naming `body`: a body that came slower than [`STREAM_RATE_FLOOR`] on average.
fn too_slow() -> AppError {
    AppError::validation(
        format!(
            "the body came at under {} KiB/s: send smaller parts, or on a faster connection",
            STREAM_RATE_FLOOR / 1024
        ),
        json!({"field":"body","reason":"too_slow","min_bytes_per_second":STREAM_RATE_FLOOR}),
    )
}

/// What the first part's first bytes must be: those of a file of `mime` named `filename`,
/// `total` bytes long.
struct HeadCheck {
    mime: String,
    filename: String,
    total: u64,
}

/// A request's body as the store takes it: at most `max` bytes (exactly `max` when `exact`, a
/// part), something every [`STREAM_IDLE`], at [`STREAM_RATE_FLOOR`] or faster on average once
/// [`STREAM_RATE_GRACE`] has passed, all of it within [`STREAM_DEADLINE`]; with `head`,
/// held back until its first [`crate::usecases::files::HEAD_BYTES`] bytes are of the type named,
/// so nothing of a file of another type is kept. What it was refused for is kept in `fault`, which
/// the caller answers instead of the store's own error.
struct Body<'a> {
    source: &'a mut dyn ByteSource,
    read: u64,
    max: u64,
    exact: bool,
    started: tokio::time::Instant,
    head: Option<HeadCheck>,
    pending: Vec<u8>,
    fault: Option<AppError>,
}

impl<'a> Body<'a> {
    fn new(source: &'a mut dyn ByteSource, max: u64, exact: bool, head: Option<HeadCheck>) -> Self {
        Body {
            source,
            read: 0,
            max,
            exact,
            started: tokio::time::Instant::now(),
            head,
            pending: Vec::new(),
            fault: None,
        }
    }

    /// The source's next chunk, within its bounds.
    async fn pull(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        let left = STREAM_DEADLINE.saturating_sub(self.started.elapsed());
        if left.is_zero() {
            return Err(past_deadline());
        }
        let Ok(next) = tokio::time::timeout(STREAM_IDLE.min(left), self.source.next_chunk()).await
        else {
            return Err(if self.started.elapsed() >= STREAM_DEADLINE {
                past_deadline()
            } else {
                stalled(STREAM_IDLE)
            });
        };
        if self.slow() {
            return Err(too_slow());
        }
        let Some(chunk) = next? else {
            if self.exact && self.read != self.max {
                return Err(part_length(self.max));
            }
            return Ok(None);
        };
        self.read += chunk.len() as u64;
        if self.read > self.max {
            return Err(if self.exact {
                part_length(self.max)
            } else {
                too_large(self.max)
            });
        }
        Ok(Some(chunk))
    }

    /// Whether the body, past [`STREAM_RATE_GRACE`], came slower than [`STREAM_RATE_FLOOR`] on
    /// average since it began.
    fn slow(&self) -> bool {
        let elapsed = self.started.elapsed();
        if elapsed < STREAM_RATE_GRACE {
            return false;
        }
        let owed = u128::from(STREAM_RATE_FLOOR) * elapsed.as_millis() / 1000;
        u128::from(self.read) < owed
    }

    async fn next(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        loop {
            let chunk = self.pull().await?;
            let Some(check) = &self.head else {
                return Ok(chunk);
            };
            let ended = chunk.is_none();
            if let Some(chunk) = chunk {
                self.pending.extend_from_slice(&chunk);
            }
            let head_bytes = crate::usecases::files::HEAD_BYTES;
            if !ended && self.pending.len() < head_bytes {
                continue;
            }
            let head = &self.pending[..self.pending.len().min(head_bytes)];
            validate_intake(&check.mime, &check.filename, check.total, head)?;
            self.head = None;
            let first = std::mem::take(&mut self.pending);
            return Ok((!first.is_empty()).then_some(first));
        }
    }
}

#[async_trait::async_trait]
impl ByteSource for Body<'_> {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        let next = self.next().await;
        if let Err(e) = &next {
            self.fault = Some(e.clone());
        }
        next
    }
}

/// The whole body `source` yields, bounded as a streamed request's is ([`STREAM_IDLE`],
/// [`STREAM_RATE_FLOOR`], [`STREAM_DEADLINE`]) and to at most `max` bytes (else `VALIDATION`
/// `too_large`), held in memory: for a file then stored as [`file_upload`] stores one.
pub(crate) async fn read_whole(source: &mut dyn ByteSource, max: u64) -> Result<Vec<u8>, AppError> {
    let mut body = Body::new(source, max, false, None);
    let mut bytes = Vec::new();
    while let Some(chunk) = body.next().await? {
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Staged upload `s`, unless it went stale (nothing came for [`STAGE_TTL`] by `now`), when its
/// bytes go.
async fn live(
    d: &Deps,
    ws: WorkspaceId,
    s: Option<Staged>,
    now: time::OffsetDateTime,
) -> Result<Option<Staged>, AppError> {
    match s {
        Some(s) if s.upload.updated_at + STAGE_TTL <= now => {
            d.files.stage_discard(ws, s.upload.id).await?;
            Ok(None)
        }
        s => Ok(s),
    }
}

/// The person in person sending a file, the file's type and its type's limit, and what a replay
/// of the request key must match ([`file_stream`]).
struct Sender {
    by: jt_tenancy::UserId,
    mime: String,
    max: u64,
    payload: Value,
}

/// What every `studio.file_stream` request is checked for before anything else: the permission,
/// a person in person, a request key, a type the store keeps and a name it takes.
fn sender(ctx: &Ctx, i: &FileStreamInput) -> Result<Sender, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.file_stream",
    ))?;
    let Some(by) = super::library::person(ctx) else {
        return Err(super::library::person_required("body"));
    };
    key(&i.request_key)?;
    let mime = i
        .content_type
        .as_deref()
        .and_then(|t| t.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let max = limit(&mime)?;
    if !crate::usecases::files::filename_ok(&i.filename) {
        return Err(invalid());
    }
    // What a replay must match: the key's file is the one this person named so, of this type.
    let payload = json!(crate::usecases::hash_token(
        &json!({"filename": i.filename, "mime": mime, "by": by}).to_string()
    ));
    Ok(Sender {
        by,
        mime,
        max,
        payload,
    })
}

/// The stored file `request_key` answers, when it was stored already.
async fn replay(
    d: &Deps,
    ctx: &Ctx,
    request_key: &str,
    payload: &Value,
) -> Result<Option<StoredFile>, AppError> {
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    super::chain::active(r.as_mut()).await?;
    r.studio()
        .request_replay("studio.file_stream", request_key, payload)
        .await?
        .map(decode)
        .transpose()
}

/// `studio.file_stream` (panel; `materials.work`, a person in person; design 2026-11-29 §5.6.5,
/// D17): stores the file `source` yields, the request's raw body, as [`file_upload`] stores one
/// and with its checks (an image, an MP4 video or a PDF up to its type's limit, a name the store
/// takes, first bytes of the type the request names), and also a phone's QuickTime video
/// ([`QUICKTIME`], up to [`VIDEO_LIMIT`]), which only a production's source takes. The body is
/// written to the file store as it comes (`FileStore::put_stream`: the disk store holds a chunk
/// at a time), never decoded from base64 nor held whole; a declared length over the limit is
/// refused before it is read, and so is a body that grows past it, sends nothing for
/// [`STREAM_IDLE`], comes slower than [`STREAM_RATE_FLOOR`] or runs past [`STREAM_DEADLINE`]. A
/// request takes one of its workspace's stream turns (`UploadKind::Stream`, at most
/// `STREAM_TURNS_PER_PERSON` of them a person's) while its body is read. Replayed by `request_key`: a retry by the
/// same person answers the file stored the first time without reading its body again. Answers the
/// stored file as [`file_upload`] does; the ledger records it as `studio.file_upload`
/// (`via: stream`).
///
/// A file longer than a request body may be (Cloudflare refuses one over 100 MB on its way) is
/// sent in parts, each its own request naming its bytes in `Content-Range`
/// ([`FileStreamInput::content_range`], [`StreamOut`]); one without it is the whole file, as
/// above.
pub async fn file_stream(
    d: &Deps,
    ctx: &Ctx,
    i: FileStreamInput,
    source: &mut dyn ByteSource,
) -> Result<StreamOut, AppError> {
    let who = sender(ctx, &i)?;
    if let Some(range) = i.content_range.as_deref() {
        let range = part_range(range)?;
        return file_part(d, ctx, &i, &who, range, source).await;
    }
    if i.declared_len.is_some_and(|len| len > who.max) {
        return Err(too_large(who.max));
    }
    if let Some(file) = replay(d, ctx, &i.request_key, &who.payload).await? {
        return Ok(StreamOut::Stored(file));
    }
    let _turn = d
        .device_uploads
        .take_stream(ctx.workspace_id, who.by)
        .await?;
    let id = FileId(d.ids.uuid());
    let mut body = Body::new(source, who.max, false, None);
    // No byte write occurs under a DB lock; a fresh id keeps competing uploads apart.
    let stored = d
        .files
        .put_stream(ctx.workspace_id, id, &who.mime, &i.filename, &mut body)
        .await;
    let file = match stored {
        Ok(file) => file,
        // A stream that fails leaves nothing stored (`ByteSource`).
        Err(e) => return Err(body.fault.take().unwrap_or(e)),
    };
    let mut stage = Staging::new();
    stage.ids.push(file.id);
    stage.files.push(file.clone());
    let result = file_stream_in(d, ctx, &i.request_key, &who.payload, file, &mut stage).await;
    stage.compensate(d, ctx.workspace_id).await;
    result.map(StreamOut::Stored)
}

/// The file upload `id` became, promoted (`FileStore::stage_finish`) and recorded as
/// [`file_stream`] records one. A promoted file whose record fails stays for the next try, which
/// finds it (its id is [`promoted_id`]); one never recorded goes with the orphan sweep. `at` is
/// what an `upload_busy` says is held: where this request's part started.
async fn finish(
    d: &Deps,
    ctx: &Ctx,
    i: &FileStreamInput,
    who: &Sender,
    id: uuid::Uuid,
    (at, total): (u64, u64),
) -> Result<StreamOut, AppError> {
    let ws = ctx.workspace_id;
    let file = match d.files.stage_finish(ws, id, promoted_id(id)).await {
        Ok(file) => file,
        Err(e) => return Err(store_conflict(d, ws, id, e, at, total).await),
    };
    adopt(d, ctx, i, who, file, total).await
}

/// Promoted file `file` of the request's upload, recorded as [`file_stream`] records one: only
/// when it is the file the request names (its type, name and length). Another is `CONFLICT`
/// `upload_changed` naming the file the key holds, recorded by no one, left to the orphan sweep: a
/// promoted file whose record failed is never bound to another file's name.
async fn adopt(
    d: &Deps,
    ctx: &Ctx,
    i: &FileStreamInput,
    who: &Sender,
    file: StoredFile,
    total: u64,
) -> Result<StreamOut, AppError> {
    if file.mime != who.mime || file.filename != i.filename || file.size_bytes != total {
        let mut e = upload_conflict("upload_changed", file.size_bytes, file.size_bytes);
        e.details["mime"] = json!(file.mime);
        e.details["filename"] = json!(file.filename);
        return Err(e);
    }
    let mut kept = Staging::new();
    file_stream_in(d, ctx, &i.request_key, &who.payload, file, &mut kept)
        .await
        .map(StreamOut::Stored)
}

/// One part of a file sent in parts (`Content-Range: bytes a-b/total`, `file_stream`), or the
/// question of how much of it the server holds (`bytes */total`, no body). One upload is the
/// person's under its request key in its workspace, staged apart from the files
/// (`FileStore::stage_append`, never readable or signable as a file):
///
/// - Before any byte is kept: the total within the type's limit (`VALIDATION` `too_large`), a
///   part of at most [`PART_LIMIT`] bytes (`part_too_large`), a declared length that is the
///   part's (`part_length`); the first part's first 4 KiB (`HEAD_BYTES`, when it holds them) of
///   the type named (invalid media), so nothing of a file of another type is staged.
/// - A part continues exactly where the held bytes end, of the file the first part named:
///   another start (a gap, an overlap, a part sent again, a part of another person's upload) is
///   `CONFLICT` `upload_offset`, another total, type or name `upload_changed`, a part another
///   request is writing `upload_busy`; each says `received` and `total`. A first part beyond
///   [`MAX_OPEN_UPLOADS_PER_PERSON`] or [`MAX_OPEN_UPLOADS_PER_WORKSPACE`] open ones is
///   `too_many_uploads`, counted under the workspace's begin lock (`UploadTurns::begin`).
/// - A part that fails is taken back; its body must be exactly its range (`part_length`). A first
///   part that fails leaves nothing staged.
/// - The part that completes the file promotes it: checked as a whole one is (its type by its
///   bytes, its size, its hash), recorded and answered as one; a type its bytes are not drops
///   what was staged. Until then each part answers `{received, total}`. The last step can be
///   repeated: any part or question of an upload holding all its bytes, or whose file was
///   promoted but not recorded, finishes it, when that file is the one the request names (its
///   type, name and length; else `upload_changed`). After it, the key answers the stored file.
async fn file_part(
    d: &Deps,
    ctx: &Ctx,
    i: &FileStreamInput,
    who: &Sender,
    range: PartRange,
    source: &mut dyn ByteSource,
) -> Result<StreamOut, AppError> {
    let ws = ctx.workspace_id;
    let (total, bytes) = match range {
        PartRange::Bytes { start, end, total } => (total, Some((start, end - start + 1))),
        PartRange::Ask { total } => (total, None),
    };
    if total > who.max {
        return Err(too_large(who.max));
    }
    if let Some((_, len)) = bytes {
        if len > PART_LIMIT {
            return Err(AppError::validation(
                format!("a part is at most {PART_LIMIT} bytes"),
                json!({"field":"body","reason":"part_too_large","max_bytes":PART_LIMIT}),
            ));
        }
        if i.declared_len.is_some_and(|declared| declared != len) {
            return Err(part_length(len));
        }
    }
    if let Some(file) = replay(d, ctx, &i.request_key, &who.payload).await? {
        return Ok(StreamOut::Stored(file));
    }
    let id = upload_id(ws, who.by, &i.request_key);
    let start = bytes.map_or(0, |(start, _)| start);
    let staged = match d.files.stage(ws, id).await {
        Ok(s) => live(d, ws, s, ctx.now).await,
        Err(e) => Err(e),
    };
    let staged = match staged {
        Ok(s) => s,
        Err(e) => return Err(store_conflict(d, ws, id, e, start, total).await),
    };
    let changed = |s: &Staged| {
        s.upload.total != total || s.upload.mime != who.mime || s.upload.filename != i.filename
    };
    match &staged {
        Some(s) if changed(s) => return Err(upload_changed(s)),
        // All its bytes in, not yet a file: finish it now, whatever this request is.
        Some(s) if s.received == s.upload.total => {
            let at = bytes.map_or(total, |(start, _)| start);
            return finish(d, ctx, i, who, id, (at, total)).await;
        }
        Some(_) => {}
        // Promoted already but not recorded (its record failed, or it stopped in between).
        None => match d.files.stage_finish(ws, id, promoted_id(id)).await {
            Ok(file) => return adopt(d, ctx, i, who, file, total).await,
            Err(e) if e.code == ErrorCode::NotFound => {}
            Err(e) => return Err(store_conflict(d, ws, id, e, start, total).await),
        },
    }
    let Some((start, len)) = bytes else {
        return Ok(StreamOut::Received(Received {
            received: staged.map_or(0, |s| s.received),
            total,
        }));
    };
    let _turn = d.device_uploads.take_stream(ws, who.by).await?;
    let upload = match staged {
        Some(s) if s.received != start => {
            return Err(upload_conflict("upload_offset", s.received, total));
        }
        Some(s) => StagedUpload {
            updated_at: ctx.now,
            ..s.upload
        },
        None if start != 0 => return Err(upload_conflict("upload_offset", 0, total)),
        None => begin(d, ctx, i, who, id, total).await?,
    };
    // A first part that holds the file's first bytes (all the store checks a file's type by) is
    // refused by them before a byte is kept; the last part checks the whole file again.
    let head_bytes = crate::usecases::files::HEAD_BYTES as u64;
    let head = (start == 0 && len >= head_bytes.min(total)).then(|| HeadCheck {
        mime: who.mime.clone(),
        filename: i.filename.clone(),
        total,
    });
    let mut body = Body::new(source, len, true, head);
    let received = match d.files.stage_append(&upload, start, &mut body).await {
        Ok(received) => received,
        Err(e) => {
            // A first part that failed leaves nothing staged; one refused for another request's
            // (busy, changed) leaves that request's upload alone.
            if start == 0
                && e.code != ErrorCode::Conflict
                && let Ok(Some(s)) = d.files.stage(ws, id).await
                && s.received == 0
            {
                let _ = d.files.stage_discard(ws, id).await;
            }
            return Err(match body.fault.take() {
                Some(fault) => fault,
                None => store_conflict(d, ws, id, e, start, total).await,
            });
        }
    };
    if received < total {
        return Ok(StreamOut::Received(Received { received, total }));
    }
    finish(d, ctx, i, who, id, (start, total)).await
}

/// Begins upload `id`, the person's first part of a file of `total` bytes, under the
/// workspace's begin lock (`UploadTurns::begin`): another first part of the key may have begun it
/// meanwhile (the same file goes on; another is `upload_changed`), stale uploads go, and at most
/// [`MAX_OPEN_UPLOADS_PER_PERSON`] of the person's and [`MAX_OPEN_UPLOADS_PER_WORKSPACE`] of the
/// workspace's are open, else `CONFLICT` `too_many_uploads`.
async fn begin(
    d: &Deps,
    ctx: &Ctx,
    i: &FileStreamInput,
    who: &Sender,
    id: uuid::Uuid,
    total: u64,
) -> Result<StagedUpload, AppError> {
    let ws = ctx.workspace_id;
    let upload = StagedUpload {
        id,
        workspace_id: ws,
        by: who.by,
        mime: who.mime.clone(),
        filename: i.filename.clone(),
        total,
        created_at: ctx.now,
        updated_at: ctx.now,
    };
    let _begin = d.device_uploads.begin(ws).await?;
    let mut open = Vec::new();
    for s in d.files.stages(ws).await? {
        match live(d, ws, Some(s.clone()), ctx.now).await {
            Ok(Some(s)) => open.push(s),
            Ok(None) => {}
            // A stale one that cannot go now still counts.
            Err(_) => open.push(s),
        }
    }
    if let Some(s) = open.iter().find(|s| s.upload.id == id) {
        if s.upload.total != total || s.upload.mime != who.mime || s.upload.filename != i.filename {
            return Err(upload_changed(s));
        }
        if s.received != 0 {
            return Err(upload_conflict("upload_offset", s.received, total));
        }
        return Ok(StagedUpload {
            updated_at: ctx.now,
            ..s.upload.clone()
        });
    }
    let mine = open.iter().filter(|s| s.upload.by == who.by).count();
    let full = |per: &str, open: usize, max: usize| AppError {
        code: ErrorCode::Conflict,
        message: format!("at most {max} files are sent in parts at once"),
        details: json!({"reason":"too_many_uploads","per":per,"open":open,"max":max}),
    };
    if mine >= MAX_OPEN_UPLOADS_PER_PERSON {
        return Err(full("person", mine, MAX_OPEN_UPLOADS_PER_PERSON));
    }
    if open.len() >= MAX_OPEN_UPLOADS_PER_WORKSPACE {
        return Err(full(
            "workspace",
            open.len(),
            MAX_OPEN_UPLOADS_PER_WORKSPACE,
        ));
    }
    if let Err(e) = d.files.stage_begin(&upload).await {
        return Err(store_conflict(d, ws, id, e, 0, total).await);
    }
    Ok(upload)
}

/// `studio.file_stream_abort`'s answer: whether something staged under the key was discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct AbortOut {
    pub discarded: bool,
}

/// `studio.file_stream_abort` (panel; `materials.work`, a person in person): the person gives up
/// the file they were sending in parts under `request_key` (`DELETE /api/studio/files/stream`
/// with `X-Jeeta-Request-Key`): its staged bytes go and it no longer counts against the open
/// uploads. A file the key finished stays; nothing staged answers `discarded: false`; a part
/// being written is `CONFLICT` `upload_busy`.
pub async fn file_stream_abort(
    d: &Deps,
    ctx: &Ctx,
    request_key: &str,
) -> Result<AbortOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.file_stream_abort",
    ))?;
    let Some(by) = super::library::person(ctx) else {
        return Err(super::library::person_required("request_key"));
    };
    key(request_key)?;
    let ws = ctx.workspace_id;
    let id = upload_id(ws, by, request_key);
    let Some(staged) = d.files.stage(ws, id).await? else {
        return Ok(AbortOut { discarded: false });
    };
    if let Err(e) = d.files.stage_discard(ws, id).await {
        return Err(store_conflict(d, ws, id, e, staged.received, staged.upload.total).await);
    }
    Ok(AbortOut { discarded: true })
}
async fn file_stream_in(
    d: &Deps,
    ctx: &Ctx,
    request_key: &str,
    payload: &Value,
    file: StoredFile,
    stage: &mut Staging,
) -> Result<StoredFile, AppError> {
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    super::chain::active(r.as_mut()).await?;
    if let Some(v) = r
        .studio()
        .request_replay("studio.file_stream", request_key, payload)
        .await?
    {
        return decode(v);
    }
    // The bytes were checked as they were stored; what the store keeps of the file says it is
    // there, under the same fence as cleanup, without reading it whole again.
    if file.workspace_id != ctx.workspace_id || !d.files.exists(ctx.workspace_id, file.id).await? {
        return Err(AppError::not_found("file"));
    }
    r.studio().save_file(file.clone()).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.file_upload",
            "studio_file",
            file.id,
            json!({"sha256":file.sha256,"size_bytes":file.size_bytes,"mime":file.mime,
                   "via":"stream"}),
        )?)
        .await?;
    r.studio()
        .request_receipt("studio.file_stream", request_key, payload, &encode(&file)?)
        .await?;
    stage.commit_started = true;
    r.commit().await?;
    Ok(file)
}
pub(crate) fn uses(p: &Piece, id: FileId) -> bool {
    p.media
        .iter()
        .chain(p.adaptations.values().flat_map(|a| a.media.iter()))
        .any(|m| matches!(m,MediaAsset::File{id:i} if *i==id))
}
pub async fn cleanup_files(d: &Deps, ws: WorkspaceId) -> Result<u32, AppError> {
    let now = d.clock.now();
    // A file half sent in parts and left: its staged bytes go once nothing came for STAGE_TTL.
    // Best effort: a staged file that cannot go is tried again next time, and never keeps the
    // retention below from running.
    match d.files.stages(ws).await {
        Ok(stages) => {
            for s in stages {
                if let Err(e) = live(d, ws, Some(s), now).await {
                    tracing::warn!(workspace = %ws, code = %e.code, "a stale staged upload stays");
                }
            }
        }
        Err(e) => tracing::warn!(workspace = %ws, code = %e.code, "staged uploads unread"),
    }
    let mut r = d.uow.tenant(ws).await?;
    // Maintenance remains valid without a live strategy. Lock excludes new references until deletion is marked.
    r.studio_control().lock_control().await?;
    let usage = r.studio().file_usage().await?;
    let mut count = 0;
    // A 24-hour grace separates abandoned submissions from writes still in progress.
    // The shared control lock prevents a delayed metadata commit from racing reconciliation.
    let known: std::collections::HashSet<_> = usage.files.iter().map(|f| f.id).collect();
    let candidates: Vec<FileId> = d
        .file_maintenance
        .orphan_candidates(ws, now - Duration::hours(24))
        .await?
        .into_iter()
        .filter(|id| !known.contains(id))
        .collect();
    // A device bridge's files are recorded apart (`ports::devices::DeviceFile`): not orphans.
    let ids: Vec<uuid::Uuid> = candidates.iter().map(|id| id.0).collect();
    let device: std::collections::HashSet<uuid::Uuid> = r
        .device_commands()
        .files(&ids)
        .await?
        .into_iter()
        .map(|f| f.id)
        .collect();
    // An email's file is recorded apart too (`ports::mail_files`): kept while its row holds it.
    // A deleted row's bytes (an erasure or a purge that committed before they went) go here.
    let mail: std::collections::HashSet<FileId> = r
        .mail_files()
        .kept(&candidates)
        .await?
        .into_iter()
        .collect();
    // A chat message's image or document too (`ports::message_media`): kept while a stored row
    // names it; an erased or purged one's bytes go here when its own delete did not.
    let chat: std::collections::HashSet<FileId> = r
        .message_media()
        .kept(&candidates)
        .await?
        .into_iter()
        .collect();
    // A design's file too (`ports::designs`): kept while a version's row names it; a replaced
    // one's bytes go here when their own delete did not.
    let design: std::collections::HashSet<FileId> =
        r.designs().kept(&candidates).await?.into_iter().collect();
    // A call's recording too (`ports::calls::CallRecording`): kept while its row names it; an
    // erased person's, whose row went with them, goes here.
    let calls: std::collections::HashSet<FileId> = r
        .calls()
        .recordings_kept(&candidates)
        .await?
        .into_iter()
        .collect();
    for id in candidates {
        if !device.contains(&id.0)
            && !mail.contains(&id)
            && !chat.contains(&id)
            && !design.contains(&id)
            && !calls.contains(&id)
        {
            d.files.delete(ws, id).await?;
        }
    }
    // A material's file is the owner's library, not a publication's leftover (spec 2026-11-03
    // D14): kept while the material lives; an erased (or deleted) material's file goes as soon as no
    // queued, sending or uncertain publication still needs it, after this transaction (D43).
    let materials = r.studio_materials().list_materials().await?;
    // Retention (spec D16, §9.3): a material that shows people is erased 24 months after its
    // olay's last day (a genel one after it was added); its file goes below, as any erased one's.
    // What was made of it goes with it (a production's output, a composed slide or story, and
    // theirs in turn): a derivative never outlives a source the retention rule erased.
    let olays = r.studio_materials().list_olays().await?;
    let system = Ctx {
        workspace_id: ws,
        actor: jt_ledger::Actor::System {
            component: "scheduler:studio_files_cleanup".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now,
        agent_connection_id: None,
    };
    let due: Vec<_> = materials
        .iter()
        .filter(|m| {
            let end = m
                .olay_id()
                .and_then(|id| olays.iter().find(|o| o.id == id))
                .map(|o| o.ends_on);
            m.retention_due(end, now)
        })
        .map(|m| m.id)
        .collect();
    for id in due {
        // Re-read: an earlier cascade may have redacted it already.
        let Some(m) = r.studio_materials().get_material(id).await? else {
            continue;
        };
        if m.erased_at.is_some() {
            continue;
        }
        let erased = m.redacted(now);
        r.studio_materials()
            .update_material(erased.clone(), m.revision)
            .await?;
        r.ledger()
            .append(ledger_entry(
                &system,
                "studio.material.erased",
                "studio_material",
                erased.id,
                json!({"file_id":erased.file_id,"reason":"retention"}),
            )?)
            .await?;
        crate::usecases::studio::library::invalidate_material_productions(
            r.as_mut(),
            erased.id,
            now,
            true,
        )
        .await?;
    }
    let materials = r.studio_materials().list_materials().await?;
    // An erased material's file: its bytes go once this transaction is committed (D43), so a
    // crash before leaves an erased material whose file the next run deletes, never a live one
    // without bytes.
    let mut after_commit = Vec::new();
    for mut f in usage.files {
        if f.deleted_at.is_some() {
            continue;
        }
        let material = materials.iter().find(|m| m.file_id == f.id);
        // The paper behind a live material's permission stays as long as the material does.
        let document = materials.iter().any(|m| {
            m.erased_at.is_none()
                && m.rights.as_ref().and_then(|x| x.document) == Some(f.id)
        });
        if document || material.is_some_and(|m| m.erased_at.is_none()) {
            if f.cleanup_due_at.is_some() {
                f.cleanup_due_at = None;
                r.studio().save_file(f).await?;
            }
            continue;
        }
        let pending = usage.pieces.iter().any(|(id, p)| {
            uses(p, f.id)
                && usage.slots.iter().any(|s| {
                    s.id == *id
                        && matches!(s.state, SlotState::Planned | SlotState::Ready)
                        && s.revision == p.revision
                })
        });
        let unknown = usage.attempts.iter().any(|a| {
            uses(a.piece(), f.id)
                && matches!(
                    a.state(),
                    PublishState::Queued | PublishState::Sending | PublishState::Unknown
                )
        });
        let last = usage
            .publications
            .iter()
            .filter(|p| {
                usage
                    .pieces
                    .iter()
                    .any(|(_, piece)| piece.id == p.piece_id && uses(piece, f.id))
            })
            .map(|p| p.published_at)
            .max();
        let erased = material.and_then(|m| m.erased_at);
        f.cleanup_due_at = match erased {
            Some(erased) => Some(erased),
            None => last.map(|at| at + Duration::days(30)),
        };
        // A piece showing an erased material is held by the material gate and never sent
        // (`materials::publish_check`): only an attempt in flight still needs its bytes.
        let waits = unknown || (pending && erased.is_none());
        if !waits && f.cleanup_due_at.is_some_and(|at| now >= at) {
            if erased.is_some() {
                after_commit.push(f.id);
            } else {
                d.files.delete(ws, f.id).await?;
                f.deleted_at = Some(now);
                count += 1;
            }
        }
        r.studio().save_file(f).await?;
    }
    r.commit().await?;
    if after_commit.is_empty() {
        return Ok(count);
    }
    for id in &after_commit {
        d.files.delete(ws, *id).await?;
    }
    // Marked deleted once their bytes are gone; a crash between leaves them to the next run, whose
    // delete finds nothing to remove.
    let mut r = d.uow.tenant(ws).await?;
    r.studio_control().lock_control().await?;
    for id in after_commit {
        if let Some(mut f) = r.studio().get_file(id).await?
            && f.deleted_at.is_none()
        {
            f.deleted_at = Some(now);
            r.studio().save_file(f).await?;
            count += 1;
        }
    }
    r.commit().await?;
    Ok(count)
}
/// How long a signed file-store URL handed to a provider stays valid: the longest the file store
/// signs. A provider fetches it when the post is sent, right after it is signed; TikTok gives up
/// on a `PULL_FROM_URL` download one hour after it starts
/// (<https://developers.tiktok.com/doc/content-posting-api-media-transfer-guide>), well within.
pub const PROVIDER_URL_LIFETIME: Duration = Duration::hours(24);

/// How long TikTok keeps downloading a `PULL_FROM_URL` medium before it gives up
/// (`video_pull_failed`): a provider URL must outlive it ([`PROVIDER_URL_LIFETIME`]).
pub const TIKTOK_PULL_WINDOW: Duration = Duration::hours(1);

/// How a capability's provider takes a medium: its bytes, uploaded by the adapter, or a URL the
/// provider fetches itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaDelivery {
    /// The bytes, read from the file store (or fetched once from a hosted URL): the provider
    /// takes uploads (X, LinkedIn, a TikTok video while the platform uploads them).
    Bytes,
    /// A URL: a signed file-store URL, or the hosted URL as is (Instagram, Facebook Pages, a
    /// TikTok photo, which TikTok pulls from a verified domain, and a TikTok video once the
    /// platform switch `JEETA_TIKTOK_VIDEO_PULL` is on).
    SignedUrl,
}

impl MediaDelivery {
    /// How a capability of kind `kind_key` takes a medium of type `mime`, a TikTok video
    /// uploaded ([`MediaDelivery::with`] with the switch off).
    pub fn of(kind_key: &str, mime: &str) -> MediaDelivery {
        MediaDelivery::with(kind_key, mime, false)
    }

    /// How a capability of kind `kind_key` takes a medium of type `mime`, a TikTok video pulled
    /// by TikTok from its URL when `tiktok_video_pull` (the platform switch
    /// `JEETA_TIKTOK_VIDEO_PULL`, `PlatformAppConfig::tiktok_video_pull`) is on, else uploaded.
    pub fn with(kind_key: &str, mime: &str, tiktok_video_pull: bool) -> MediaDelivery {
        match kind_key {
            "x" | "linkedin_member" | "linkedin_page" => MediaDelivery::Bytes,
            "tiktok" if !tiktok_video_pull && mime.trim().eq_ignore_ascii_case("video/mp4") => {
                MediaDelivery::Bytes
            }
            _ => MediaDelivery::SignedUrl,
        }
    }
}

/// Build provider transport at dispatch time for a capability of kind `kind_key`: each medium as
/// [`MediaDelivery::with`] says under the platform's switches, durable bytes reloaded from the
/// file store.
pub async fn resolve_media(
    d: &Deps,
    ws: WorkspaceId,
    media: &[MediaAsset],
    kind_key: &str,
) -> Result<(Vec<Url>, Vec<MediaUpload>), AppError> {
    let (urls, _, bytes) = resolve_typed_media(d, ws, media, kind_key).await?;
    Ok((urls, bytes))
}

/// The bytes of each medium a capability of kind `kind_key` takes as an upload when no medium is
/// pulled from its URL ([`MediaDelivery::of`]): what a check reads from the file itself (a TikTok
/// video's length), however the post is then sent.
pub async fn resolve_uploads(
    d: &Deps,
    ws: WorkspaceId,
    media: &[MediaAsset],
    kind_key: &str,
) -> Result<Vec<MediaUpload>, AppError> {
    let (_, _, bytes) = resolve_as(d, ws, media, kind_key, false).await?;
    Ok(bytes)
}

/// [`resolve_media`], with the type of each URL, in order, as the file store (`StoredFile::mime`)
/// or the hosted asset names it: a signed file-store URL names no file type, so a provider is
/// told an image from a video by it.
pub async fn resolve_typed_media(
    d: &Deps,
    ws: WorkspaceId,
    media: &[MediaAsset],
    kind_key: &str,
) -> Result<(Vec<Url>, Vec<String>, Vec<MediaUpload>), AppError> {
    resolve_as(d, ws, media, kind_key, d.apps.tiktok_video_pull()).await
}

const JPEG: &str = "image/jpeg";

/// The JPEG copy of `f` a post on an account of `kind_key` shows, when `f` is an image the
/// platform does not take as it is: Instagram's Content Publishing takes JPEG only, while a phone
/// or an image tool often gives PNG or WebP. The copy is stored for this post and recorded
/// nowhere, so [`cleanup_files`] takes it as an orphan a day later, long after the provider
/// fetched it. `None`: `f` goes as it is (it is a JPEG or no image, the platform takes it, or it
/// could not be drawn, which the platform then answers for). Too many renders at once is
/// `UPSTREAM_UNAVAILABLE`: the post is tried again.
async fn jpeg_copy(
    d: &Deps,
    ws: WorkspaceId,
    f: &StoredFile,
    kind_key: &str,
) -> Result<Option<FileId>, AppError> {
    use crate::ports::compose::ComposeError;
    let mime = f.mime.trim().to_ascii_lowercase();
    if kind_key != "instagram" || !matches!(mime.as_str(), "image/png" | "image/webp") {
        return Ok(None);
    }
    let drawn = match d.compositor.reserve().await {
        Ok(ticket) => {
            let u = d.files.read(ws, f.id).await?;
            validate_upload(&u)?;
            d.compositor.as_jpeg(ticket, u.bytes, &mime).await
        }
        Err(e) => Err(e),
    };
    let bytes = match drawn {
        Ok(bytes) => bytes,
        Err(ComposeError::Busy) => {
            return Err(AppError {
                code: ErrorCode::UpstreamUnavailable,
                message: "too many images are being prepared; try again shortly".into(),
                details: json!({"reason":"render_busy"}),
            });
        }
        Err(e) => {
            tracing::warn!(workspace = %ws, file = %f.id.0, error = ?e, "no JPEG copy; the image goes as it is");
            return Ok(None);
        }
    };
    let id = FileId(d.ids.uuid());
    let copy = MediaUpload {
        bytes,
        mime: JPEG.into(),
        filename: "post.jpg".into(),
    };
    upload_bytes(d, ws, id, copy).await?;
    Ok(Some(id))
}

/// [`resolve_typed_media`] with the switch `tiktok_video_pull` given.
async fn resolve_as(
    d: &Deps,
    ws: WorkspaceId,
    media: &[MediaAsset],
    kind_key: &str,
    tiktok_video_pull: bool,
) -> Result<(Vec<Url>, Vec<String>, Vec<MediaUpload>), AppError> {
    let delivery = |mime: &str| MediaDelivery::with(kind_key, mime, tiktok_video_pull);
    let mut urls = vec![];
    let mut mimes = vec![];
    let mut bytes = vec![];
    for m in media {
        match m {
            MediaAsset::File { id } => {
                let mut r = d.uow.tenant(ws).await?;
                let f = r
                    .studio()
                    .get_file(*id)
                    .await?
                    .ok_or_else(|| AppError::not_found("file"))?;
                if f.deleted_at.is_some() {
                    return Err(AppError::not_found("file"));
                }
                drop(r);
                if delivery(&f.mime) == MediaDelivery::Bytes {
                    let u = d.files.read(ws, *id).await?;
                    validate_upload(&u)?;
                    bytes.push(u)
                } else {
                    let (id, mime) = match jpeg_copy(d, ws, &f, kind_key).await? {
                        Some(copy) => (copy, JPEG.to_owned()),
                        None => (*id, f.mime.trim().to_ascii_lowercase()),
                    };
                    urls.push(
                        d.files
                            .provider_url(ws, id, d.clock.now() + PROVIDER_URL_LIFETIME)
                            .await?,
                    );
                    mimes.push(mime);
                }
            }
            MediaAsset::HostedUrl {
                url,
                mime,
                size_bytes,
            } => {
                let u = d.media_fetch.fetch(ws, url, mime, "asset").await?;
                validate_intake(&u.mime, &u.filename, u.bytes.len() as u64, &u.bytes)?;
                if u.bytes.len() as u64 != *size_bytes {
                    return Err(invalid());
                }
                if delivery(mime) == MediaDelivery::Bytes {
                    bytes.push(u)
                } else {
                    urls.push(url.clone());
                    mimes.push(mime.trim().to_ascii_lowercase());
                }
            }
            MediaAsset::Bytes { .. } => return Err(invalid()),
        }
    }
    Ok((urls, mimes, bytes))
}

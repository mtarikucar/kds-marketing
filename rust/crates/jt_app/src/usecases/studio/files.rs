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
pub async fn upload_bytes(
    d: &Deps,
    ws: WorkspaceId,
    id: FileId,
    u: MediaUpload,
) -> Result<StoredFile, AppError> {
    validate_upload(&u)?;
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
/// D17), replayed by `request_key`. Needs `materials.work` and an active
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
async fn file_upload_in(
    d: &Deps,
    ctx: &Ctx,
    i: FileUploadInput,
    stage: &mut Staging,
) -> Result<StoredFile, AppError> {
    key(&i.request_key)?;
    limit(&i.mime)?;
    // A phone's QuickTime video comes as a person's stream only (`studio.file_stream`).
    if source_only(&i.mime) {
        return Err(invalid());
    }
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
            if data.len() as u64 > 4 * limit(&i.mime)?.div_ceil(3) {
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
    validate_upload(&upload)?;
    // Fresh IDs make failed or competing uploads independent. No byte write occurs under a DB lock.
    let file = stage.put(d, ctx.workspace_id, upload).await?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    super::chain::active(r.as_mut()).await?;
    if let Some(v) = r
        .studio()
        .request_replay("studio.file_upload", &i.request_key, &payload)
        .await?
    {
        return decode(v);
    }
    available(d, ctx.workspace_id, &file).await?;
    r.studio().save_file(file.clone()).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.file_upload",
            "studio_file",
            file.id,
            json!({"sha256":file.sha256,"size_bytes":file.size_bytes,"mime":file.mime}),
        )?)
        .await?;
    r.studio()
        .request_receipt(
            "studio.file_upload",
            &i.request_key,
            &payload,
            &encode(&file)?,
        )
        .await?;
    stage.commit_started = true;
    r.commit().await?;
    Ok(file)
}

/// How long a streamed upload ([`file_stream`]) may go without its client sending a byte before
/// it is refused and nothing is stored.
pub const STREAM_IDLE: std::time::Duration = std::time::Duration::from_secs(60);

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
/// another's first, or the file cleanup job).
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
fn upload_conflict(reason: &str, message: &str, received: u64, total: u64) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.into(),
        details: json!({"reason":reason,"received":received,"total":total}),
    }
}

/// `CONFLICT` `upload_changed`: a part names another length, type or name than the upload's first
/// part did.
fn upload_changed(s: &Staged) -> AppError {
    let mut e = upload_conflict(
        "upload_changed",
        "a part names another file than the upload's first part: send it under another request \
         key",
        s.received,
        s.upload.total,
    );
    e.details["mime"] = json!(s.upload.mime);
    e.details["filename"] = json!(s.upload.filename);
    e
}

/// `VALIDATION` naming `body`: a part whose body is not `len` bytes, as its range says.
fn part_length(len: u64) -> AppError {
    AppError::validation(
        format!("the part's body is not the {len} bytes its range names"),
        json!({"field":"body","reason":"part_length","expected":len}),
    )
}

/// `source`, which must yield exactly `len` bytes (more, or fewer by its end, is refused,
/// [`part_length`]) and send something every `idle`.
struct Exact<'a> {
    source: &'a mut dyn ByteSource,
    read: u64,
    len: u64,
    idle: std::time::Duration,
    wrong: bool,
    stalled: bool,
}

#[async_trait::async_trait]
impl ByteSource for Exact<'_> {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        let Ok(next) = tokio::time::timeout(self.idle, self.source.next_chunk()).await else {
            self.stalled = true;
            return Err(stalled(self.idle));
        };
        let Some(chunk) = next? else {
            if self.read != self.len {
                self.wrong = true;
                return Err(part_length(self.len));
            }
            return Ok(None);
        };
        self.read += chunk.len() as u64;
        if self.read > self.len {
            self.wrong = true;
            return Err(part_length(self.len));
        }
        Ok(Some(chunk))
    }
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

/// `VALIDATION` "invalid media" naming a file over its type's limit of `max` bytes.
fn too_large(max: u64) -> AppError {
    AppError::validation(
        format!("a file of this type is at most {max} bytes"),
        json!({"field":"media","reason":"too_large","max_bytes":max}),
    )
}

/// `source`, refused once it yields more than `limit` bytes or sends nothing for `idle`.
struct Bounded<'a> {
    source: &'a mut dyn ByteSource,
    read: u64,
    limit: u64,
    idle: std::time::Duration,
    over: bool,
    stalled: bool,
}

#[async_trait::async_trait]
impl ByteSource for Bounded<'_> {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        let Ok(next) = tokio::time::timeout(self.idle, self.source.next_chunk()).await else {
            self.stalled = true;
            return Err(stalled(self.idle));
        };
        let Some(chunk) = next? else {
            return Ok(None);
        };
        self.read += chunk.len() as u64;
        if self.read > self.limit {
            self.over = true;
            return Err(too_large(self.limit));
        }
        Ok(Some(chunk))
    }
}

/// `VALIDATION` naming `body`: a body that sent nothing for `idle`.
fn stalled(idle: std::time::Duration) -> AppError {
    AppError::validation(
        format!("the body sent nothing for {} seconds", idle.as_secs()),
        json!({"field":"body"}),
    )
}

/// `studio.file_stream` (panel; `materials.work`, a person in person; design 2026-11-29 §5.6.5,
/// D17): stores the file `source` yields, the request's raw body, as [`file_upload`] stores one
/// and with its checks (an image, an MP4 video or a PDF up to its type's limit, a name the store
/// takes, first bytes of the type the request names), and also a phone's QuickTime video
/// ([`QUICKTIME`], up to [`VIDEO_LIMIT`]), which only a production's source takes. The body is
/// written to the file store as it comes (`FileStore::put_stream`: the disk store holds a chunk
/// at a time), never decoded from base64 nor held whole; a declared length over the limit is
/// refused before it is read, and so is a body that grows past it or sends nothing for
/// [`STREAM_IDLE`]. Replayed by `request_key`: a retry answers the file stored the first time
/// without reading its body again. Answers the stored file as [`file_upload`] does; the ledger
/// records it as `studio.file_upload` (`via: stream`).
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
    // What a replay must match: the key's file is the one named so, of this type.
    let payload = json!(crate::usecases::hash_token(
        &json!({"filename": i.filename, "mime": mime}).to_string()
    ));
    if let Some(range) = i.content_range.as_deref() {
        let range = part_range(range)?;
        let part = Part {
            by,
            mime: &mime,
            max,
            payload: &payload,
            range,
        };
        return file_part(d, ctx, &i, part, source).await;
    }
    if i.declared_len.is_some_and(|len| len > max) {
        return Err(too_large(max));
    }
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        super::chain::active(r.as_mut()).await?;
        if let Some(v) = r
            .studio()
            .request_replay("studio.file_stream", &i.request_key, &payload)
            .await?
        {
            return decode(v).map(StreamOut::Stored);
        }
    }
    let id = FileId(d.ids.uuid());
    let mut bounded = Bounded {
        source,
        read: 0,
        limit: max,
        idle: STREAM_IDLE,
        over: false,
        stalled: false,
    };
    // No byte write occurs under a DB lock; a fresh id keeps competing uploads apart.
    let stored = d
        .files
        .put_stream(ctx.workspace_id, id, &mime, &i.filename, &mut bounded)
        .await;
    let file = match stored {
        Ok(file) => file,
        Err(_) if bounded.over => return Err(too_large(max)),
        Err(_) if bounded.stalled => return Err(stalled(STREAM_IDLE)),
        // A stream that fails leaves nothing stored (`ByteSource`).
        Err(e) => return Err(e),
    };
    adopt(d, ctx, &i.request_key, &payload, file).await
}

/// File `file`, just stored for `request_key`, recorded as [`file_stream`] records one, or its
/// bytes deleted again when it cannot be.
async fn adopt(
    d: &Deps,
    ctx: &Ctx,
    request_key: &str,
    payload: &Value,
    file: StoredFile,
) -> Result<StreamOut, AppError> {
    let mut stage = Staging::new();
    stage.ids.push(file.id);
    stage.files.push(file.clone());
    let result = file_stream_in(d, ctx, request_key, payload, file, &mut stage).await;
    stage.compensate(d, ctx.workspace_id).await;
    result.map(StreamOut::Stored)
}

/// A part of a file sent in parts, as [`file_stream`] read its request.
struct Part<'a> {
    by: jt_tenancy::UserId,
    mime: &'a str,
    max: u64,
    payload: &'a Value,
    range: PartRange,
}

/// One part of a file sent in parts (`Content-Range: bytes a-b/total`, `file_stream`), or the
/// question of how much of it the server holds (`bytes */total`, no body). One upload is the
/// person's under its request key in its workspace, staged apart from the files
/// (`FileStore::stage_append`, never readable or signable as a file):
///
/// - Before any byte is kept: the total within the type's limit (`VALIDATION` `too_large`), a
///   part of at most [`PART_LIMIT`] bytes (`part_too_large`), a declared length that is the
///   part's (`part_length`).
/// - A part continues exactly where the held bytes end, of the file the first part named:
///   another start (a gap, an overlap, a part sent again, a part of another person's upload) is
///   `CONFLICT` `upload_offset`, another total, type or name `upload_changed`, a part another
///   request is writing `upload_busy`; each says `received`, where the next part starts. A first
///   part beyond [`MAX_OPEN_UPLOADS_PER_PERSON`] or [`MAX_OPEN_UPLOADS_PER_WORKSPACE`] open ones
///   is `too_many_uploads`.
/// - A part lands whole or not at all; its body must be exactly its range (`part_length`).
/// - The part that completes the file promotes it: checked as a whole one is (its type by its
///   bytes, its size, its hash), recorded and answered as one; a type its bytes are not drops
///   what was staged. Until then each part answers `{received, total}`. After it, the key
///   answers the stored file, whatever part or question comes.
async fn file_part(
    d: &Deps,
    ctx: &Ctx,
    i: &FileStreamInput,
    part: Part<'_>,
    source: &mut dyn ByteSource,
) -> Result<StreamOut, AppError> {
    let ws = ctx.workspace_id;
    let (total, bytes) = match part.range {
        PartRange::Bytes { start, end, total } => (total, Some((start, end - start + 1))),
        PartRange::Ask { total } => (total, None),
    };
    if total > part.max {
        return Err(too_large(part.max));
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
    {
        let mut r = d.uow.tenant(ws).await?;
        super::chain::active(r.as_mut()).await?;
        if let Some(v) = r
            .studio()
            .request_replay("studio.file_stream", &i.request_key, part.payload)
            .await?
        {
            return decode(v).map(StreamOut::Stored);
        }
    }
    let id = upload_id(ws, part.by, &i.request_key);
    let staged = live(d, ws, d.files.stage(ws, id).await?, ctx.now).await?;
    let changed = |s: &Staged| {
        s.upload.total != total || s.upload.mime != part.mime || s.upload.filename != i.filename
    };
    let Some((start, len)) = bytes else {
        return match staged {
            Some(s) if changed(&s) => Err(upload_changed(&s)),
            s => Ok(StreamOut::Received(Received {
                received: s.map_or(0, |s| s.received),
                total,
            })),
        };
    };
    let offset = |received: u64| {
        upload_conflict(
            "upload_offset",
            "a part continues exactly where the held bytes end: send the one from `received`",
            received,
            total,
        )
    };
    let upload = match staged {
        Some(s) if changed(&s) => return Err(upload_changed(&s)),
        Some(s) if s.received != start => return Err(offset(s.received)),
        Some(s) => StagedUpload {
            updated_at: ctx.now,
            ..s.upload
        },
        None if start != 0 => return Err(offset(0)),
        None => {
            open_slot(d, ctx, part.by).await?;
            StagedUpload {
                id,
                workspace_id: ws,
                by: part.by,
                mime: part.mime.to_owned(),
                filename: i.filename.clone(),
                total,
                created_at: ctx.now,
                updated_at: ctx.now,
            }
        }
    };
    let mut exact = Exact {
        source,
        read: 0,
        len,
        idle: STREAM_IDLE,
        wrong: false,
        stalled: false,
    };
    let received = match d.files.stage_append(&upload, start, &mut exact).await {
        Ok(received) => received,
        Err(_) if exact.wrong => return Err(part_length(len)),
        Err(_) if exact.stalled => return Err(stalled(STREAM_IDLE)),
        // Another request got there first, or is writing now: what is held says which.
        Err(e) if e.code == ErrorCode::Conflict => {
            let held = d.files.stage(ws, id).await?.map_or(0, |s| s.received);
            if held != start {
                return Err(offset(held));
            }
            return Err(upload_conflict(
                "upload_busy",
                "another request is sending a part of this upload: ask how much is held",
                held,
                total,
            ));
        }
        Err(e) => return Err(e),
    };
    if received < total {
        return Ok(StreamOut::Received(Received { received, total }));
    }
    let file = d.files.stage_finish(ws, id, FileId(d.ids.uuid())).await?;
    adopt(d, ctx, &i.request_key, part.payload, file).await
}

/// `Ok` when person `by` may begin one more upload in parts: stale ones go first
/// ([`STAGE_TTL`]); then at most [`MAX_OPEN_UPLOADS_PER_PERSON`] of theirs and
/// [`MAX_OPEN_UPLOADS_PER_WORKSPACE`] of the workspace's are open, else `CONFLICT`
/// `too_many_uploads`.
async fn open_slot(d: &Deps, ctx: &Ctx, by: jt_tenancy::UserId) -> Result<(), AppError> {
    let ws = ctx.workspace_id;
    let mut open = Vec::new();
    for s in d.files.stages(ws).await? {
        if let Some(s) = live(d, ws, Some(s), ctx.now).await? {
            open.push(s);
        }
    }
    let mine = open.iter().filter(|s| s.upload.by == by).count();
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
    Ok(())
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
    for s in d.files.stages(ws).await? {
        live(d, ws, Some(s), now).await?;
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
    for id in candidates {
        if !device.contains(&id.0) && !mail.contains(&id) && !chat.contains(&id) {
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
        if material.is_some_and(|m| m.erased_at.is_none()) {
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
                    urls.push(
                        d.files
                            .provider_url(ws, *id, d.clock.now() + PROVIDER_URL_LIFETIME)
                            .await?,
                    );
                    mimes.push(f.mime.trim().to_ascii_lowercase());
                }
            }
            MediaAsset::HostedUrl {
                url,
                mime,
                size_bytes,
            } => {
                let u = d.media_fetch.fetch(ws, url, mime, "asset").await?;
                validate_upload(&u)?;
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

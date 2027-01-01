//! Workspace-scoped binary storage, separate from provider publishing.
use super::{connectors::MediaUpload, studio::FileId};
use crate::error::{AppError, ErrorCode};
use async_trait::async_trait;
use jt_tenancy::{AgentConnectionId, ApiKeyId, WorkspaceId};
use time::OffsetDateTime;
use url::Url;
/// An agent's upload link (`0075_studio_upload_links`, `usecases::materials::upload_links`): who
/// issued it and the file it takes. Only the token's hash is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadLinkRow {
    pub id: uuid::Uuid,
    pub workspace_id: WorkspaceId,
    pub token_hash: String,
    /// The key that issued it: an API key, or the key backing an OAuth grant.
    pub api_key_id: ApiKeyId,
    /// That key's agent connection, the actor the stored file is ledgered for.
    pub connection_id: AgentConnectionId,
    pub request_key: String,
    pub filename: String,
    pub mime: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StoredFile {
    pub id: FileId,
    pub workspace_id: WorkspaceId,
    pub mime: String,
    pub filename: String,
    pub sha256: String,
    #[serde(with = "jt_studio::time_compat")]
    pub created_at: OffsetDateTime,
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub cleanup_due_at: Option<OffsetDateTime>,
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub deleted_at: Option<OffsetDateTime>,
    pub size_bytes: u64,
}
/// Where the bytes of a file stored as a stream come from ([`FileStore::put_stream`]): chunk
/// after chunk, then `None`. Its error ends the upload, and nothing is stored.
#[async_trait]
pub trait ByteSource: Send {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError>;
}

/// A stored file opened to be read as a stream ([`FileStore::read_stream`]): its type and length,
/// and its bytes, chunk after chunk. A store checks what it read once it has read it all: a file
/// that does not pass (its bytes are not the ones it stored) ends with an error before its last
/// chunk, so a reader that counts the bytes against `size_bytes` never takes it for whole.
pub struct StreamedFile {
    pub mime: String,
    /// The name the file was stored with (a download's `Content-Disposition` names it).
    pub filename: String,
    pub size_bytes: u64,
    pub bytes: Box<dyn ByteSource>,
}

/// Bytes held whole, yielded as one chunk: [`FileStore::read_stream`]'s default.
struct Whole(Option<Vec<u8>>);

#[async_trait]
impl ByteSource for Whole {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        Ok(self.0.take())
    }
}

/// A file a person uploads in parts ([`FileStore::stage_append`]), as its first part named it:
/// staged apart from the store's files, never readable or signable as one, until its last part
/// promotes it ([`FileStore::stage_finish`]).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StagedUpload {
    /// The upload's own id (`usecases::materials::files::upload_id`): never a file's.
    pub id: uuid::Uuid,
    pub workspace_id: WorkspaceId,
    /// The person sending it.
    pub by: jt_tenancy::UserId,
    pub mime: String,
    pub filename: String,
    /// The file's whole length, as every part names it.
    pub total: u64,
    #[serde(with = "jt_studio::time_compat")]
    pub created_at: OffsetDateTime,
    /// When its last part came.
    #[serde(with = "jt_studio::time_compat")]
    pub updated_at: OffsetDateTime,
}

/// A staged upload and how many of its bytes the store holds ([`FileStore::stage`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    pub upload: StagedUpload,
    pub received: u64,
}

fn not_staging() -> AppError {
    AppError::internal("file storage does not stage uploads")
}

/// `CONFLICT` of a staged upload, as a store answers one ([`FileStore::stage_append`]):
/// `details.reason` (`upload_offset`, `upload_changed` or `upload_busy`) and `details.received`,
/// how many bytes it holds.
pub fn stage_conflict(reason: &str, received: u64) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: match reason {
            "upload_busy" => "another request is writing the staged upload",
            "upload_changed" => "the staged upload is another file",
            _ => "the staged upload holds other bytes",
        }
        .into(),
        details: serde_json::json!({"reason": reason, "received": received}),
    }
}

/// A range of a file's bytes as a client names one (RFC 9110 §14.1.2): `a-b`, `a-` or `-n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteRange {
    /// From byte `start` through byte `end` (inclusive), or through the file's last byte when
    /// `end` is `None`.
    From { start: u64, end: Option<u64> },
    /// The file's last `len` bytes.
    Last { len: u64 },
}

impl ByteRange {
    /// The part of a file of `size` bytes this range names, as its first byte and its length,
    /// its end held to the file's; `None` when it names no byte of it (it starts at or past the
    /// end, ends before it starts, or is the last 0 bytes): the range cannot be satisfied.
    pub fn within(self, size: u64) -> Option<(u64, u64)> {
        let last = size.checked_sub(1)?;
        match self {
            ByteRange::From { start, end } => {
                let end = end.map_or(last, |end| end.min(last));
                (start <= end).then(|| (start, end - start + 1))
            }
            ByteRange::Last { len } => {
                let len = len.min(size);
                (len > 0).then(|| (size - len, len))
            }
        }
    }
}

/// A part of a stored file opened to be read as a stream ([`FileStore::read_range_stream`]).
pub struct StreamedPart {
    pub mime: String,
    /// The name the file was stored with.
    pub filename: String,
    /// The whole file's length.
    pub size_bytes: u64,
    /// The part the range names, as its first byte and its length ([`ByteRange::within`]);
    /// `None` when it names none, and then `bytes` yields nothing.
    pub part: Option<(u64, u64)>,
    /// The part's bytes, chunk after chunk, unchecked: a part cannot be checked against the
    /// file's hash.
    pub bytes: Box<dyn ByteSource>,
}

/// The bytes of a stream from byte `skip` on, `left` of them at most:
/// [`FileStore::read_range_stream`]'s default.
struct Skip {
    inner: Box<dyn ByteSource>,
    skip: u64,
    left: u64,
}

#[async_trait]
impl ByteSource for Skip {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        while self.left > 0 {
            let Some(mut chunk) = self.inner.next_chunk().await? else {
                return Ok(None);
            };
            let len = chunk.len() as u64;
            if len <= self.skip {
                self.skip -= len;
                continue;
            }
            let from = usize::try_from(self.skip).unwrap_or(usize::MAX);
            self.skip = 0;
            chunk.drain(..from);
            chunk.truncate(usize::try_from(self.left).unwrap_or(usize::MAX));
            self.left -= chunk.len() as u64;
            return Ok(Some(chunk));
        }
        Ok(None)
    }
}

/// The longest a send's address ([`FileStore::send_url`]) may live: the store refuses to sign,
/// and its route to serve, one that lives longer.
pub const MAX_SEND_URL_LIFETIME: time::Duration = time::Duration::minutes(30);

/// The types a small copy is made of ([`FileStore::small_picture`]).
pub const SMALL_PICTURE_TYPES: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];
/// The longest side of a small copy, in pixels: a list's tile at twice its size on the screen.
pub const SMALL_PICTURE_SIDE: u32 = 640;

/// Makes the small copies: decoding images is the renderer's alone, so a store asks for them.
pub trait SmallPictures: Send + Sync {
    /// Picture `bytes` of type `mime` as a JPEG of at most [`SMALL_PICTURE_SIDE`] on a side,
    /// upright, what is see-through on white, on the calling thread. `None` when it cannot be read
    /// or is too large to decode here.
    fn shrink(&self, bytes: &[u8], mime: &str) -> Option<Vec<u8>>;
}

#[async_trait]
pub trait FileStore: Send + Sync {
    /// Verify active storage with a nonempty write, sync, readback and cleanup outside tenants.
    /// Callers must bound the probe with a timeout.
    async fn probe(&self) -> Result<(), AppError>;
    async fn put(
        &self,
        ws: WorkspaceId,
        id: FileId,
        upload: MediaUpload,
    ) -> Result<StoredFile, AppError>;
    async fn read(&self, ws: WorkspaceId, id: FileId) -> Result<MediaUpload, AppError>;
    /// File `id`, as [`FileStore::read`] reads it, opened to be read as a stream: a store that can
    /// holds a chunk of it in memory at a time (the disk store reads it in chunks, hashing them,
    /// and checks the hash before the last one); this default reads it whole first. What serves
    /// files to the outside (the signed retrieval route) reads them this way, so a large file, or
    /// many reads of one at once, are never held whole.
    async fn read_stream(&self, ws: WorkspaceId, id: FileId) -> Result<StreamedFile, AppError> {
        let upload = self.read(ws, id).await?;
        Ok(StreamedFile {
            mime: upload.mime,
            filename: upload.filename,
            size_bytes: upload.bytes.len() as u64,
            bytes: Box::new(Whole(Some(upload.bytes))),
        })
    }
    /// At most `len` bytes of file `id` from its byte `offset` (fewer where it ends, none past its
    /// end), as [`FileStore::read`] would give them but unchecked: a part of a file cannot be
    /// checked against its hash, so a part is for reading what a file says of itself (a photo's
    /// capture time), never for serving or publishing it. A store that can reads that part alone
    /// (the disk store seeks to it); this default streams the file ([`FileStore::read_stream`],
    /// whose own default reads it whole) and keeps only the part. The caller bounds `len`.
    async fn read_range(
        &self,
        ws: WorkspaceId,
        id: FileId,
        offset: u64,
        len: usize,
    ) -> Result<Vec<u8>, AppError> {
        let mut file = self.read_stream(ws, id).await?;
        let end = offset.saturating_add(len as u64);
        let (mut at, mut part) = (0u64, Vec::new());
        while at < end {
            let Some(chunk) = file.bytes.next_chunk().await? else {
                break;
            };
            let start = at;
            at = at.saturating_add(chunk.len() as u64);
            if at > offset {
                let from = usize::try_from(offset.saturating_sub(start)).unwrap_or(usize::MAX);
                let to = usize::try_from(end.min(at) - start).unwrap_or(usize::MAX);
                part.extend_from_slice(chunk.get(from..to).unwrap_or_default());
            }
        }
        Ok(part)
    }
    /// The part `range` names of file `id`, opened to be read as a stream ([`StreamedPart`]): for
    /// a person's preview of a video, which a browser seeks with byte ranges (design 2026-11-29
    /// §5.6). A part cannot be checked against the file's hash, so it is read unchecked and is
    /// never served to a provider nor published (spec 2026-11-03 D41, as design 2026-11-29 D16
    /// amends it). A store that can reads that part alone (the disk store checks the file's
    /// header, seeks to the part and reads it a chunk at a time); this default streams the file
    /// ([`FileStore::read_stream`]) and skips what comes before the part.
    async fn read_range_stream(
        &self,
        ws: WorkspaceId,
        id: FileId,
        range: ByteRange,
    ) -> Result<StreamedPart, AppError> {
        let file = self.read_stream(ws, id).await?;
        let part = range.within(file.size_bytes);
        let (skip, left) = part.unwrap_or((file.size_bytes, 0));
        Ok(StreamedPart {
            mime: file.mime,
            filename: file.filename,
            size_bytes: file.size_bytes,
            part,
            bytes: Box::new(Skip {
                inner: file.bytes,
                skip,
                left,
            }),
        })
    }
    /// Whether file `id` is stored: from what the store keeps of it alone where it can (the disk
    /// store reads its header); this default reads it ([`FileStore::read`], `NOT_FOUND` read as
    /// `false`). Another workspace's file is not this one's.
    async fn exists(&self, ws: WorkspaceId, id: FileId) -> Result<bool, AppError> {
        match self.read(ws, id).await {
            Ok(_) => Ok(true),
            Err(e) if e.code == ErrorCode::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// Stores, as [`FileStore::put`] does and with the same checks, the file of type `mime` named
    /// `filename` whose bytes `source` yields. A store that can keeps at most a chunk in memory
    /// (the disk store writes the chunks to a temporary file, hashing them as they come); this
    /// default reads them all, then puts them. The caller bounds what `source` yields.
    async fn put_stream(
        &self,
        ws: WorkspaceId,
        id: FileId,
        mime: &str,
        filename: &str,
        source: &mut dyn ByteSource,
    ) -> Result<StoredFile, AppError> {
        let mut bytes = Vec::new();
        while let Some(chunk) = source.next_chunk().await? {
            bytes.extend_from_slice(&chunk);
        }
        let upload = MediaUpload {
            bytes,
            mime: mime.to_owned(),
            filename: filename.to_owned(),
        };
        self.put(ws, id, upload).await
    }
    /// Staged upload `id` of workspace `ws` ([`StagedUpload`]) and how many bytes it holds;
    /// `None` when there is none. This default stages nothing.
    async fn stage(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<Option<Staged>, AppError> {
        let _ = (ws, id);
        Ok(None)
    }
    /// Every staged upload of workspace `ws`. This default stages nothing.
    async fn stages(&self, ws: WorkspaceId) -> Result<Vec<Staged>, AppError> {
        let _ = ws;
        Ok(Vec::new())
    }
    /// Begins staged upload `upload.id`, holding no bytes, as `upload` says; nothing when it is
    /// staged already as `upload` says (another first part got there first). `CONFLICT`
    /// `upload_changed` when it is staged as another file (another total, type, name or person),
    /// with `details.received`. This default refuses: a store that cannot stage takes whole files
    /// only ([`FileStore::put_stream`]).
    async fn stage_begin(&self, upload: &StagedUpload) -> Result<(), AppError> {
        let _ = upload;
        Err(not_staging())
    }
    /// Appends the bytes `source` yields to staged upload `upload.id`, begun as `upload` says
    /// ([`FileStore::stage_begin`]) and holding exactly `offset` bytes, and marks it as changed at
    /// `upload.updated_at` (the disk store: its file's own time); answers how many bytes it holds
    /// after. When `source` fails, what it appended is taken back. A store that can keeps a chunk
    /// in memory at a time, and one staged file per upload (the disk store appends to it, one
    /// writer at a time). `CONFLICT` with `details.reason` and `details.received` (what it holds):
    /// `upload_offset` when it holds another number of bytes or none is staged, `upload_changed`
    /// when it is staged as another file, `upload_busy` while another request writes it. The
    /// caller bounds what `source` yields. This default refuses.
    async fn stage_append(
        &self,
        upload: &StagedUpload,
        offset: u64,
        source: &mut dyn ByteSource,
    ) -> Result<u64, AppError> {
        let _ = (upload, offset, source);
        Err(not_staging())
    }
    /// Promotes staged upload `id`, which holds all its bytes, to the stored file `file`, checked
    /// as [`FileStore::put_stream`] checks one (its type by its first bytes, its size, its name)
    /// and hashed; refused for its bytes, it is gone. The disk store writes the file's header in
    /// place and links the staged file under the file's name: no second copy of its bytes. Done
    /// already (nothing staged, file `file` stored: an earlier promotion whose record did not
    /// follow), it answers that file again, so the last step can be repeated. `NOT_FOUND` when
    /// neither is there; `CONFLICT` as [`FileStore::stage_append`] (`upload_busy`, or
    /// `upload_offset` when it does not hold all its bytes). This default refuses.
    async fn stage_finish(
        &self,
        ws: WorkspaceId,
        id: uuid::Uuid,
        file: FileId,
    ) -> Result<StoredFile, AppError> {
        let _ = (ws, id, file);
        Err(not_staging())
    }
    /// Removes staged upload `id` and its bytes; nothing when there is none. `CONFLICT`
    /// `upload_busy` while another request writes it.
    async fn stage_discard(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<(), AppError> {
        let _ = (ws, id);
        Ok(())
    }
    async fn provider_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
    ) -> Result<Url, AppError>;
    /// An address, as [`FileStore::provider_url`] signs one, for a device's download (a
    /// `push_file`) or an agent's look at a file (a result's `file_url`): the store serves it from a
    /// pool apart from its providers' fetches, so a phone's downloads never hold up a publish. This
    /// default is the provider's address.
    async fn device_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
    ) -> Result<Url, AppError> {
        self.provider_url(ws, id, expires_at).await
    }
    /// An address, as [`FileStore::device_url`] signs one, for a person's preview of a file in the
    /// panel (design 2026-11-29 §5.6): the store serves it from a pool of its own, so previews
    /// never wait on, or hold up, a provider fetching media to publish, and answers a byte range
    /// of it ([`FileStore::read_range_stream`]), as a browser seeking a video asks. This default
    /// is the device's address.
    async fn preview_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
    ) -> Result<Url, AppError> {
        self.device_url(ws, id, expires_at).await
    }
    /// An address, as [`FileStore::preview_url`] signs one, of a small copy of picture `id` for a
    /// list ([`FileStore::small_picture`]). The file is not looked for: an address of one that is
    /// not there reads nothing. This default is the preview's address.
    async fn small_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
    ) -> Result<Url, AppError> {
        self.preview_url(ws, id, expires_at).await
    }
    /// Picture `id` as a small JPEG, made once and kept with the file. `NOT_FOUND` for a file that
    /// is not there or is none of [`SMALL_PICTURE_TYPES`]. This default has none.
    async fn small_picture(&self, ws: WorkspaceId, id: FileId) -> Result<Vec<u8>, AppError> {
        let _ = (ws, id);
        Err(AppError::not_found("small picture"))
    }
    /// An address, signed as [`FileStore::provider_url`] signs one but for a person's download of
    /// a mail attachment (spec 2026-10-30-leads-pool-outreach-design.md §3.15): served only as a
    /// download (`Content-Disposition: attachment`, `application/octet-stream`, `nosniff`, a
    /// sandboxing `Content-Security-Policy`), never shown inline in the panel's origin, and from a
    /// pool of its own. This default refuses: a store that cannot serve a file as a download gives
    /// no address for one.
    async fn attachment_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
    ) -> Result<Url, AppError> {
        let _ = (ws, id, expires_at);
        Err(AppError::internal("file downloads are not configured"))
    }
    /// An address for a provider's fetch of file `id` as one file sent to a customer
    /// (`usecases::inbox::media`, design 2026-12-04): signed for this one send (`send`, its outbox
    /// entry) and this one file, served whole and checked, as `mime` (the type its bytes were found
    /// to be when the send was queued), until `expires_at`, at most
    /// [`MAX_SEND_URL_LIFETIME`] ahead. An address of one send never serves another file, nor the
    /// same file under another type. This default refuses: a store without a public address
    /// hands out none.
    async fn send_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
        send: uuid::Uuid,
        mime: &str,
    ) -> Result<Url, AppError> {
        let _ = (ws, id, expires_at, send, mime);
        Err(AppError::internal("file sends are not configured"))
    }
    async fn delete(&self, ws: WorkspaceId, id: FileId) -> Result<(), AppError>;
}
/// Before T5 wires a disk adapter, every operation refuses explicitly.
pub struct UnavailableFileStore;
#[async_trait]
impl FileStore for UnavailableFileStore {
    async fn probe(&self) -> Result<(), AppError> {
        Err(AppError::internal("file storage is not configured"))
    }
    async fn put(
        &self,
        _ws: WorkspaceId,
        _id: FileId,
        _upload: MediaUpload,
    ) -> Result<StoredFile, AppError> {
        Err(AppError::internal("file storage is not configured"))
    }
    async fn read(&self, _ws: WorkspaceId, _id: FileId) -> Result<MediaUpload, AppError> {
        Err(AppError::internal("file storage is not configured"))
    }
    async fn provider_url(
        &self,
        _ws: WorkspaceId,
        _id: FileId,
        _expires_at: OffsetDateTime,
    ) -> Result<Url, AppError> {
        Err(AppError::internal("file storage is not configured"))
    }
    async fn delete(&self, _ws: WorkspaceId, _id: FileId) -> Result<(), AppError> {
        Err(AppError::internal("file storage is not configured"))
    }
}

/// Checked, bounded tenant HTTP ingestion; the adapter uses the shared egress client.
#[async_trait]
pub trait MediaFetcher: Send + Sync {
    async fn fetch(
        &self,
        ws: WorkspaceId,
        url: &Url,
        mime: &str,
        filename: &str,
    ) -> Result<MediaUpload, AppError>;
    /// Opens the public page at `url` as a visitor would, following its redirects. An error is
    /// a page nobody could be asked about; a page that answers with a failure is a [`PageLook`].
    async fn look(&self, ws: WorkspaceId, url: &Url) -> Result<PageLook, AppError> {
        let _ = (ws, url);
        Err(AppError::internal("media fetch is not configured"))
    }
}
/// How a public page answered ([`MediaFetcher::look`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageLook {
    pub status: u16,
    /// How long it took until the whole page was here.
    pub millis: u32,
    pub title: Option<String>,
}
pub struct UnavailableMediaFetcher;
#[async_trait]
impl MediaFetcher for UnavailableMediaFetcher {
    async fn fetch(
        &self,
        _: WorkspaceId,
        _: &Url,
        _: &str,
        _: &str,
    ) -> Result<MediaUpload, AppError> {
        Err(AppError::internal("media fetch is not configured"))
    }
}

/// Permanent evidence used to derive retention under the Studio control lock.
#[derive(Default)]
pub struct FileUsage {
    pub files: Vec<StoredFile>,
    pub pieces: Vec<(super::studio::SlotId, super::studio::Piece)>,
    pub slots: Vec<super::studio::Slot>,
    pub attempts: Vec<super::studio::PublishAttempt>,
    pub publications: Vec<super::studio::Publication>,
}

/// Enumerates old physical objects so a crash before metadata commit can be repaired.
/// It never decides whether a file is referenced; the application holds the tenant fence.
#[async_trait]
pub trait FileMaintenance: Send + Sync {
    async fn orphan_candidates(
        &self,
        ws: WorkspaceId,
        older_than: OffsetDateTime,
    ) -> Result<Vec<FileId>, AppError>;
}
pub struct NoFileMaintenance;
#[async_trait]
impl FileMaintenance for NoFileMaintenance {
    async fn orphan_candidates(
        &self,
        _: WorkspaceId,
        _: OffsetDateTime,
    ) -> Result<Vec<FileId>, AppError> {
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_names_its_part_of_a_file_or_none() {
        let from = |start, end| ByteRange::From { start, end };
        let last = |len| ByteRange::Last { len };
        // `a-b`, its end held to the file's.
        assert_eq!(from(0, Some(0)).within(10), Some((0, 1)));
        assert_eq!(from(2, Some(5)).within(10), Some((2, 4)));
        assert_eq!(from(2, Some(99)).within(10), Some((2, 8)));
        // `a-`.
        assert_eq!(from(0, None).within(10), Some((0, 10)));
        assert_eq!(from(9, None).within(10), Some((9, 1)));
        // `-n`, all of a shorter file.
        assert_eq!(last(3).within(10), Some((7, 3)));
        assert_eq!(last(99).within(10), Some((0, 10)));
        // Past the end, backwards, the last nothing, any range of an empty file: none.
        assert_eq!(from(10, None).within(10), None);
        assert_eq!(from(12, Some(20)).within(10), None);
        assert_eq!(from(5, Some(4)).within(10), None);
        assert_eq!(last(0).within(10), None);
        assert_eq!(from(0, None).within(0), None);
        assert_eq!(last(5).within(0), None);
        assert_eq!(from(u64::MAX, None).within(u64::MAX), None);
    }

    /// Chunks of a test's own, one by one.
    struct Parts(std::collections::VecDeque<Vec<u8>>);

    #[async_trait]
    impl ByteSource for Parts {
        async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
            Ok(self.0.pop_front())
        }
    }

    async fn skipped(chunks: &[&[u8]], skip: u64, left: u64) -> Vec<u8> {
        let mut source = Skip {
            inner: Box::new(Parts(chunks.iter().map(|c| c.to_vec()).collect())),
            skip,
            left,
        };
        let mut out = Vec::new();
        while let Some(chunk) = source.next_chunk().await.unwrap() {
            assert!(!chunk.is_empty());
            out.extend(chunk);
        }
        out
    }

    #[tokio::test]
    async fn the_default_part_skips_what_comes_before_it_and_stops_at_its_end() {
        let chunks: &[&[u8]] = &[b"abc", b"defg", b"hi"];
        assert_eq!(skipped(chunks, 0, 9).await, b"abcdefghi");
        assert_eq!(skipped(chunks, 2, 3).await, b"cde");
        assert_eq!(skipped(chunks, 3, 4).await, b"defg");
        assert_eq!(skipped(chunks, 8, 1).await, b"i");
        assert_eq!(skipped(chunks, 4, 100).await, b"efghi");
        assert!(skipped(chunks, 0, 0).await.is_empty());
        assert!(skipped(chunks, 9, 5).await.is_empty());
    }
}

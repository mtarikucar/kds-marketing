//! Linux local storage: descriptor-anchored tenant roots, immutable atomic files and signed transport.
//! A file is its metadata header (length, then JSON) and its bytes; a streamed upload
//! ([`FileStore::put_stream`]) is written chunk by chunk to a temporary file, hashed as it comes,
//! and only then given its header and linked into place, so memory holds a chunk at a time. The
//! signed retrieval route ([`router`]) serves a file the same way: read [`READ_CHUNK`] bytes at a
//! time ([`FileStore::read_stream`]), hashed as they are read, the last chunk given out only once
//! the hash is the header's; a few files at a time ([`MAX_CONCURRENT_READS`]), and never held by
//! a client that stopped reading ([`READ_IDLE`], [`READ_DEADLINE`]). A person's preview may ask
//! for a part of a file ([`FileStore::read_range_stream`]): its header is checked, the part is
//! sought and read a chunk at a time, unchecked, since a part has no hash of its own.
mod fetch;
mod serve;
use async_trait::async_trait;
pub use fetch::CheckedMediaFetcher;
use hmac::{Hmac, KeyInit, Mac};
use jt_app::{
    error::{AppError, ErrorCode},
    ports::{
        Clock,
        connectors::MediaUpload,
        files::{
            ByteRange, ByteSource, FileStore, MAX_SEND_URL_LIFETIME, SmallPictures, Staged,
            StagedUpload, StoredFile, StreamedFile, StreamedPart, stage_conflict,
        },
    },
    usecases::{
        files::{
            DEVICE_FILE_LIMIT, HEAD_BYTES, OCTET_STREAM, STORED_LIMIT, filename_ok, stored_limit,
            streams, validate_stored, validate_stored_head,
        },
        inbox::media::SENT_TYPES,
        materials::files::invalid,
    },
};
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
pub use serve::{
    ATTACHMENT_POLICY, ATTACHMENT_PURPOSE, DEVICE_PURPOSE, MAX_CONCURRENT_PREVIEWS,
    MAX_CONCURRENT_READS, PREVIEW_MAX_AGE, PREVIEW_PURPOSE, PREVIEWS_PER_WORKSPACE, READ_DEADLINE,
    READ_IDLE, READ_TURN_WAIT, READS_PER_FILE, READS_PER_WORKSPACE, RangeAsk, ReadLimits,
    SEND_PURPOSE, SMALL_PER_WORKSPACE, SMALL_PURPOSE, range_ask, router, router_with_limits,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use time::{Duration, OffsetDateTime};
use url::Url;
fn storage() -> AppError {
    AppError::internal("file storage unavailable or integrity check failed")
}
/// The most bytes one read of a file being served takes ([`FileStore::read_stream`]): what memory
/// holds of it at a time, whatever its size and however many read it at once.
pub const READ_CHUNK: usize = 64 * 1024;
fn io<T>(r: std::io::Result<T>) -> Result<T, AppError> {
    r.map_err(|_| storage())
}
fn dir(p: &Path) -> Result<File, AppError> {
    io(OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(p))
}
fn anchored(f: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", f.as_raw_fd()))
}
/// A temporary file in a tenant directory, removed when dropped (a stream that failed part way, or
/// the parts of one that was linked into place). It holds its directory open, so its path stays
/// valid.
struct Temp {
    path: PathBuf,
    _dir: Arc<File>,
}
impl Temp {
    fn new(dir: &Arc<File>) -> Self {
        Self {
            path: anchored(dir).join(format!(".{}.tmp", uuid::Uuid::new_v4())),
            _dir: dir.clone(),
        }
    }
    fn create(&self) -> Result<File, AppError> {
        io(OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.path))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
fn root(path: &Path) -> Result<File, AppError> {
    if !path.is_absolute() {
        return Err(storage());
    }
    let mut at = dir(Path::new("/"))?;
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(p) => at = dir(&anchored(&at).join(p))?,
            _ => return Err(storage()),
        }
    }
    Ok(at)
}
/// Existing absolute private directory; no symlink is followed in any component.
#[derive(Clone)]
pub struct DiskFiles {
    root: Arc<File>,
    root_path: PathBuf,
    base: Url,
    key: [u8; 32],
    clock: Arc<dyn Clock>,
    small: Option<Arc<dyn SmallPictures>>,
    small_makers: Arc<tokio::sync::Semaphore>,
}
/// How many small pictures are made at once, process-wide: each holds a decoded picture.
const SMALL_MAKERS: usize = 2;
/// The largest small picture read back; one is a few tens of kilobytes.
const SMALL_MAX_BYTES: u64 = 2 * 1024 * 1024;
impl DiskFiles {
    pub fn new(
        path: &Path,
        base: Url,
        key: [u8; 32],
        clock: Arc<dyn Clock>,
    ) -> Result<Self, AppError> {
        if base.scheme() != "https"
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || base.path() != "/"
        {
            return Err(AppError::internal(
                "JEETA_PUBLIC_BASE_URL must be a public HTTPS origin",
            ));
        }
        jt_outbound::validate_public_host(base.host_str().unwrap_or_default())
            .map_err(|_| storage())?;
        Ok(Self {
            root: Arc::new(root(path)?),
            root_path: path.to_owned(),
            base,
            key,
            clock,
            small: None,
            small_makers: Arc::new(tokio::sync::Semaphore::new(SMALL_MAKERS)),
        })
    }
    fn check_root_identity(&self) -> Result<(), AppError> {
        let active = io(self.root.metadata())?;
        let configured = io(root(&self.root_path)?.metadata())?;
        if active.dev() != configured.dev() || active.ino() != configured.ino() {
            return Err(storage());
        }
        Ok(())
    }
    fn probe_inner(&self) -> Result<(), AppError> {
        self.check_root_identity()?;
        // Reserved non-tenant namespace. Exclusive creation means cleanup can remove only
        // this invocation's file; concurrent probes never share a name.
        let path = anchored(&self.root).join(format!(".readiness-{}", uuid::Uuid::new_v4()));
        let mut file = io(OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path))?;
        let result = (|| {
            let payload = [0xa5; 4096];
            io(file.write_all(&payload))?;
            io(file.sync_all())?;
            io(file.rewind())?;
            let mut readback = [0; 4096];
            io(file.read_exact(&mut readback))?;
            if readback != payload {
                return Err(storage());
            }
            self.check_root_identity()
        })();
        drop(file);
        // Try cleanup even on write/sync/read failure; all errors stay in a fixed category.
        let removed = io(std::fs::remove_file(&path));
        let synced = io(self.root.sync_all());
        result.and(removed).and(synced)
    }
    fn repair_temps(&self, parent: &File) -> Result<(), AppError> {
        for entry in io(std::fs::read_dir(anchored(parent)))? {
            let entry = io(entry)?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name.starts_with('.')
                || !name.ends_with(".tmp")
                || uuid::Uuid::parse_str(&name[1..name.len() - 4]).is_err()
            {
                continue;
            }
            let meta = io(entry.path().symlink_metadata())?;
            if meta.is_file()
                && io(meta.modified())?
                    .elapsed()
                    .is_ok_and(|age| age.as_secs() > 86400)
            {
                io(std::fs::remove_file(entry.path()))?;
            }
        }
        io(parent.sync_all())
    }
    fn tenant(&self, ws: WorkspaceId, create: bool) -> Result<File, AppError> {
        if ws.0.is_nil() {
            return Err(storage());
        }
        let p = anchored(&self.root).join(ws.to_string());
        if create {
            match std::fs::create_dir(&p) {
                Ok(()) => io(self.root.sync_all())?,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(storage()),
            }
        }
        dir(&p)
    }
    /// File `id`'s metadata, read from its header alone, with the file's length checked against
    /// it: no byte of the file is read. `NOT_FOUND` when there is no such file.
    fn load_meta(&self, ws: WorkspaceId, id: FileId) -> Result<StoredFile, AppError> {
        self.open_checked(ws, id).map(|(f, _)| f)
    }
    /// File `id` opened to be served a chunk at a time ([`FileStore::read_stream`]): its header
    /// checked as [`DiskFiles::load_meta`] checks it, and its metadata as [`validate_stored`]
    /// would (a type the store keeps, a size within that type's limit, a name it takes); the file
    /// positioned at its first byte, whose bytes [`Serving`] checks as they are read.
    fn stream_inner(&self, ws: WorkspaceId, id: FileId) -> Result<(StoredFile, File), AppError> {
        let (f, file) = self.open_checked(ws, id)?;
        let fits = match f.mime.as_str() {
            OCTET_STREAM => f.size_bytes <= DEVICE_FILE_LIMIT,
            mime => stored_limit(mime).is_some_and(|max| f.size_bytes > 0 && f.size_bytes <= max),
        };
        if !fits || !filename_ok(&f.filename) {
            return Err(storage());
        }
        Ok((f, file))
    }
    /// File `id` opened, its metadata read from its header alone and the file's length checked
    /// against it, positioned at its first byte: no byte of the file is read. `NOT_FOUND` when
    /// there is no such file.
    fn open_checked(&self, ws: WorkspaceId, id: FileId) -> Result<(StoredFile, File), AppError> {
        let tenant = anchored(&self.root).join(ws.to_string());
        if !tenant.try_exists().map_err(|_| storage())? {
            return Err(AppError::not_found("file"));
        }
        let parent = self.tenant(ws, false)?;
        let opened = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(anchored(&parent).join(id.to_string()));
        let mut file = match opened {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(AppError::not_found("file"));
            }
            Err(_) => return Err(storage()),
        };
        let meta = io(file.metadata())?;
        if !meta.is_file() {
            return Err(storage());
        }
        let mut len = [0u8; 4];
        io(file.read_exact(&mut len))?;
        let n = u32::from_be_bytes(len) as usize;
        if n > 4096 {
            return Err(storage());
        }
        let mut metadata = vec![0; n];
        io(file.read_exact(&mut metadata))?;
        let f: StoredFile = serde_json::from_slice(&metadata).map_err(|_| storage())?;
        if f.id != id
            || f.workspace_id != ws
            || f.size_bytes > STORED_LIMIT
            || meta.len() != 4 + n as u64 + f.size_bytes
        {
            return Err(storage());
        }
        Ok((f, file))
    }
    fn load(&self, ws: WorkspaceId, id: FileId) -> Result<(StoredFile, MediaUpload), AppError> {
        let parent = self.tenant(ws, false)?;
        let path = anchored(&parent).join(id.to_string());
        let mut file = io(OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path))?;
        if !io(file.metadata())?.is_file() {
            return Err(storage());
        }
        let mut len = [0u8; 4];
        io(file.read_exact(&mut len))?;
        let n = u32::from_be_bytes(len) as usize;
        if n > 4096 {
            return Err(storage());
        }
        let mut metadata = vec![0; n];
        io(file.read_exact(&mut metadata))?;
        let f: StoredFile = serde_json::from_slice(&metadata).map_err(|_| storage())?;
        if f.id != id || f.workspace_id != ws || f.size_bytes > STORED_LIMIT {
            return Err(storage());
        }
        let mut bytes = vec![];
        io(file.take(f.size_bytes + 1).read_to_end(&mut bytes))?;
        if bytes.len() as u64 != f.size_bytes || hex::encode(Sha256::digest(&bytes)) != f.sha256 {
            return Err(storage());
        }
        let u = MediaUpload {
            bytes,
            mime: f.mime.clone(),
            filename: f.filename.clone(),
        };
        validate_stored(&u)?;
        Ok((f, u))
    }
}
impl DiskFiles {
    fn put_inner(
        &self,
        ws: WorkspaceId,
        id: FileId,
        u: MediaUpload,
    ) -> Result<StoredFile, AppError> {
        validate_stored(&u)?;
        if id.0.is_nil() {
            return Err(storage());
        }
        let parent = self.tenant(ws, true)?;
        self.repair_temps(&parent)?;
        let final_path = anchored(&parent).join(id.to_string());
        if final_path.symlink_metadata().is_ok() {
            let (f, old) = self.load(ws, id)?;
            if old == u {
                return Ok(f);
            }
            return Err(AppError::conflict("file identity is immutable"));
        }
        let f = StoredFile {
            id,
            workspace_id: ws,
            mime: u.mime.clone(),
            filename: u.filename.clone(),
            size_bytes: u.bytes.len() as u64,
            sha256: hex::encode(Sha256::digest(&u.bytes)),
            created_at: self.clock.now(),
            cleanup_due_at: None,
            deleted_at: None,
        };
        let header = serde_json::to_vec(&f).map_err(|_| storage())?;
        let tmp = anchored(&parent).join(format!(".{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut out = io(OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&tmp))?;
            io(out.write_all(&(header.len() as u32).to_be_bytes()))?;
            io(out.write_all(&header))?;
            io(out.write_all(&u.bytes))?;
            io(out.sync_all())?;
            // link is an atomic no-replace commit. A crash leaves either no asset or a complete one.
            match std::fs::hard_link(&tmp, &final_path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let (_, old) = self.load(ws, id)?;
                    if old != u {
                        return Err(AppError::conflict("file identity is immutable"));
                    }
                }
                Err(_) => return Err(storage()),
            }
            io(parent.sync_all())?;
            Ok(())
        })();
        let _ = std::fs::remove_file(&tmp);
        result?;
        io(parent.sync_all())?;
        self.load_meta(ws, id)
    }
    /// The first half of a streamed put: the tenant directory, and the temporary file the bytes
    /// are written to. A file that is already there is `CONFLICT`: a streamed file is new.
    fn stream_open(
        &self,
        ws: WorkspaceId,
        id: FileId,
    ) -> Result<(Arc<File>, Temp, File), AppError> {
        if id.0.is_nil() {
            return Err(storage());
        }
        let parent = Arc::new(self.tenant(ws, true)?);
        self.repair_temps(&parent)?;
        if anchored(&parent)
            .join(id.to_string())
            .symlink_metadata()
            .is_ok()
        {
            return Err(AppError::conflict("file identity is immutable"));
        }
        let data = Temp::new(&parent);
        let file = data.create()?;
        Ok((parent, data, file))
    }
    /// The second half of a streamed put: the header of `f` and the bytes of `data` written to a
    /// second temporary file, which is synced and linked into place as file `f.id` (no-replace, as
    /// [`DiskFiles::put_inner`] commits). Both temporary files go.
    fn stream_commit(
        &self,
        parent: &Arc<File>,
        data: &Temp,
        f: StoredFile,
    ) -> Result<StoredFile, AppError> {
        let header = serde_json::to_vec(&f).map_err(|_| storage())?;
        let whole = Temp::new(parent);
        let mut out = whole.create()?;
        io(out.write_all(&(header.len() as u32).to_be_bytes()))?;
        io(out.write_all(&header))?;
        let mut bytes = io(OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&data.path))?;
        if io(std::io::copy(&mut bytes, &mut out))? != f.size_bytes {
            return Err(storage());
        }
        io(out.sync_all())?;
        drop(out);
        match std::fs::hard_link(&whole.path, anchored(parent).join(f.id.to_string())) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(AppError::conflict("file identity is immutable"));
            }
            Err(_) => return Err(storage()),
        }
        io(parent.sync_all())?;
        Ok(f)
    }
    fn read_inner(&self, ws: WorkspaceId, id: FileId) -> Result<MediaUpload, AppError> {
        self.load(ws, id).map(|(_, u)| u)
    }
    /// At most `len` bytes of file `id` from its byte `offset` ([`FileStore::read_range`]): its
    /// header checked as [`DiskFiles::stream_inner`] checks it, then only that part read, after a
    /// seek past what comes before it. A part is not checked against the file's hash.
    fn range_inner(
        &self,
        ws: WorkspaceId,
        id: FileId,
        offset: u64,
        len: usize,
    ) -> Result<Vec<u8>, AppError> {
        let (f, mut file) = self.stream_inner(ws, id)?;
        let start = offset.min(f.size_bytes);
        let n = (f.size_bytes - start).min(len as u64);
        let skip = i64::try_from(start).map_err(|_| storage())?;
        io(file.seek(std::io::SeekFrom::Current(skip)))?;
        let mut part = vec![0; usize::try_from(n).map_err(|_| storage())?];
        io(file.read_exact(&mut part))?;
        Ok(part)
    }
    /// The part `range` names of file `id` ([`FileStore::read_range_stream`]): its header checked
    /// as [`DiskFiles::stream_inner`] checks it, the file positioned at the part's first byte (a
    /// seek past what comes before), its length and whether the range names any byte of it.
    fn range_stream_inner(
        &self,
        ws: WorkspaceId,
        id: FileId,
        range: ByteRange,
    ) -> Result<OpenedPart, AppError> {
        let (f, mut file) = self.stream_inner(ws, id)?;
        let part = range.within(f.size_bytes);
        if let Some((start, _)) = part {
            let skip = i64::try_from(start).map_err(|_| storage())?;
            io(file.seek(std::io::SeekFrom::Current(skip)))?;
        }
        Ok(OpenedPart { f, file, part })
    }
    /// The staged upload `id` (`.{id}.part`) in tenant directory `parent`, opened read and write
    /// (not locked), and what its area says of it, its `updated_at` the time its file last
    /// changed; `None` when there is none. A staged file whose area does not read as this upload
    /// (a crash between writing a file's header and linking it) is removed and is none, unless a
    /// writer holds it (`CONFLICT`). A staged file is only ever linked into place whole (begun
    /// under a temporary name), so a reader never meets one half begun.
    fn stage_open(
        &self,
        ws: WorkspaceId,
        parent: &File,
        id: uuid::Uuid,
    ) -> Result<Option<(File, Staged)>, AppError> {
        let path = stage_path(parent, id);
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path);
        let mut file = match opened {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(storage()),
        };
        let meta = io(file.metadata())?;
        if !meta.is_file() {
            return Err(storage());
        }
        let mut area = vec![0u8; 4 + STAGE_AREA];
        let upload = (meta.len() >= area.len() as u64)
            .then(|| file.read_exact(&mut area).ok())
            .flatten()
            .filter(|_| area[..4] == (STAGE_AREA as u32).to_be_bytes())
            .and_then(|_| serde_json::from_slice::<StagedUpload>(&area[4..]).ok())
            .filter(|u| u.id == id && u.workspace_id == ws);
        let Some(mut upload) = upload else {
            if file.try_lock().is_err() {
                return Err(busy());
            }
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Ok(None);
        };
        upload.updated_at = OffsetDateTime::from(io(meta.modified())?);
        let received = meta.len() - area.len() as u64;
        Ok(Some((file, Staged { upload, received })))
    }
    fn stage_inner(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<Option<Staged>, AppError> {
        if !anchored(&self.root)
            .join(ws.to_string())
            .try_exists()
            .map_err(|_| storage())?
        {
            return Ok(None);
        }
        let parent = self.tenant(ws, false)?;
        Ok(self.stage_open(ws, &parent, id)?.map(|(_, s)| s))
    }
    fn stages_inner(&self, ws: WorkspaceId) -> Result<Vec<Staged>, AppError> {
        if !anchored(&self.root)
            .join(ws.to_string())
            .try_exists()
            .map_err(|_| storage())?
        {
            return Ok(Vec::new());
        }
        let parent = self.tenant(ws, false)?;
        let mut out = Vec::new();
        for entry in io(std::fs::read_dir(anchored(&parent)))? {
            let name = io(entry)?.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|n| n.strip_prefix('.')?.strip_suffix(".part"))
                .and_then(|n| uuid::Uuid::parse_str(n).ok())
            else {
                continue;
            };
            // One a writer holds as it is begun or finished is counted by the next look.
            if let Ok(Some((_, staged))) = self.stage_open(ws, &parent, id) {
                out.push(staged);
            }
        }
        Ok(out)
    }
    /// [`FileStore::stage_begin`]: staged upload `upload.id` begun, holding no bytes, under a
    /// temporary name and then linked whole (no-replace), so a reader never meets one half begun;
    /// staged already, it must be the same file.
    fn begin_inner(&self, upload: &StagedUpload) -> Result<(), AppError> {
        let ws = upload.workspace_id;
        if ws.0.is_nil() || upload.id.is_nil() {
            return Err(storage());
        }
        let parent = Arc::new(self.tenant(ws, true)?);
        self.repair_temps(&parent)?;
        if self.stage_open(ws, &parent, upload.id)?.is_none() {
            let begun = Temp::new(&parent);
            let mut file = begun.create()?;
            io(file.write_all(&stage_area(upload)?))?;
            io(file.sync_all())?;
            drop(file);
            match std::fs::hard_link(&begun.path, stage_path(&parent, upload.id)) {
                Ok(()) => return io(parent.sync_all()),
                // Begun by another request meanwhile: it must be the same file.
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(storage()),
            }
        }
        match self.stage_open(ws, &parent, upload.id)? {
            Some((_, staged)) if same_file(&staged.upload, upload) => Ok(()),
            Some((_, staged)) => Err(stage_conflict("upload_changed", staged.received)),
            None => Err(stage_conflict("upload_offset", 0)),
        }
    }
    /// The first half of a part ([`FileStore::stage_append`]): staged upload `upload.id` opened,
    /// the same file as `upload`, locked against any other writer, checked to hold `offset` bytes
    /// and positioned after them.
    fn append_open(&self, upload: &StagedUpload, offset: u64) -> Result<File, AppError> {
        let ws = upload.workspace_id;
        if ws.0.is_nil() || upload.id.is_nil() {
            return Err(storage());
        }
        if !anchored(&self.root)
            .join(ws.to_string())
            .try_exists()
            .map_err(|_| storage())?
        {
            return Err(stage_conflict("upload_offset", 0));
        }
        let parent = self.tenant(ws, false)?;
        let Some((mut file, staged)) = self.stage_open(ws, &parent, upload.id)? else {
            return Err(stage_conflict("upload_offset", 0));
        };
        if !same_file(&staged.upload, upload) {
            return Err(stage_conflict("upload_changed", staged.received));
        }
        if file.try_lock().is_err() {
            return Err(busy());
        }
        // Read again under the lock: another writer may have appended before it let go.
        let received = io(file.metadata())?.len() - (4 + STAGE_AREA) as u64;
        if received != offset {
            return Err(stage_conflict("upload_offset", received));
        }
        io(file.seek(std::io::SeekFrom::End(0)))?;
        Ok(file)
    }
    /// [`FileStore::stage_finish`]: the staged upload, holding all its bytes, read once to hash
    /// it and check its first bytes, its area overwritten with the stored file's header (padded
    /// to the same length, which the header's length field already names), linked as the file
    /// (no-replace) and its staged name removed. Refused for its bytes, it is removed. Nothing
    /// staged but the file there: that file.
    fn finish_inner(
        &self,
        ws: WorkspaceId,
        id: uuid::Uuid,
        file_id: FileId,
    ) -> Result<StoredFile, AppError> {
        if file_id.0.is_nil() {
            return Err(storage());
        }
        if !anchored(&self.root)
            .join(ws.to_string())
            .try_exists()
            .map_err(|_| storage())?
        {
            return Err(AppError::not_found("staged upload"));
        }
        let parent = self.tenant(ws, false)?;
        let Some((mut file, staged)) = self.stage_open(ws, &parent, id)? else {
            // Promoted already, its record not yet made: the same file again.
            return self.load_meta(ws, file_id);
        };
        if file.try_lock().is_err() {
            return Err(busy());
        }
        let path = stage_path(&parent, id);
        let refused = |e: AppError| {
            let _ = std::fs::remove_file(&path);
            e
        };
        let upload = staged.upload;
        // Read again under the lock: a writer may have appended before it let go.
        let meta = io(file.metadata())?;
        let received = meta.len() - (4 + STAGE_AREA) as u64;
        if received != upload.total {
            return Err(stage_conflict("upload_offset", received));
        }
        // Another file under the id is never replaced: the staged upload stays as it is.
        let dest = anchored(&parent).join(file_id.to_string());
        let staged_inode = (meta.dev(), meta.ino());
        let linked = |dest: &Path| -> Result<Option<bool>, AppError> {
            match std::fs::symlink_metadata(dest) {
                Ok(m) => Ok(Some((m.dev(), m.ino()) == staged_inode)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(storage()),
            }
        };
        if linked(&dest)? == Some(false) {
            return Err(id_taken());
        }
        let begun = upload.clone();
        let mut hasher = Sha256::new();
        let mut head = Vec::with_capacity(HEAD_BYTES);
        let mut chunk = vec![0u8; READ_CHUNK];
        let mut read = 0u64;
        loop {
            let n = io(file.read(&mut chunk))?;
            if n == 0 {
                break;
            }
            let wanted = (HEAD_BYTES - head.len()).min(n);
            head.extend_from_slice(&chunk[..wanted]);
            hasher.update(&chunk[..n]);
            read += n as u64;
        }
        if read != upload.total {
            return Err(refused(storage()));
        }
        validate_stored_head(&upload.mime, &upload.filename, read, &head).map_err(refused)?;
        let f = StoredFile {
            id: file_id,
            workspace_id: ws,
            mime: upload.mime,
            filename: upload.filename,
            size_bytes: read,
            sha256: hex::encode(hasher.finalize()),
            created_at: self.clock.now(),
            cleanup_due_at: None,
            deleted_at: None,
        };
        let mut header = serde_json::to_vec(&f).map_err(|_| storage())?;
        if header.len() > STAGE_AREA {
            return Err(refused(storage()));
        }
        header.resize(STAGE_AREA, b' ');
        io(file.seek(std::io::SeekFrom::Start(4)))?;
        io(file.write_all(&header))?;
        io(file.sync_all())?;
        match std::fs::hard_link(&path, &dest) {
            Ok(()) => {}
            // Linked already: this staged file itself (an earlier finish stopped before its staged
            // name went), or another file that took the id meanwhile, which is never replaced:
            // the staged upload is put back as it was begun, and kept.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if linked(&dest)? != Some(true) {
                    io(file.seek(std::io::SeekFrom::Start(0)))?;
                    io(file.write_all(&stage_area(&begun)?))?;
                    io(file.sync_all())?;
                    return Err(id_taken());
                }
            }
            Err(_) => return Err(storage()),
        }
        // The staged name goes while the lock is held, so no reader meets its header as a broken
        // upload's; one already gone is fine.
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(storage()),
        }
        drop(file);
        io(parent.sync_all())?;
        self.load_meta(ws, file_id)
    }
    fn discard_inner(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<(), AppError> {
        if !anchored(&self.root)
            .join(ws.to_string())
            .try_exists()
            .map_err(|_| storage())?
        {
            return Ok(());
        }
        let parent = self.tenant(ws, false)?;
        let Some((file, _)) = self.stage_open(ws, &parent, id)? else {
            return Ok(());
        };
        if file.try_lock().is_err() {
            return Err(busy());
        }
        match std::fs::remove_file(stage_path(&parent, id)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(storage()),
        }
        drop(file);
        io(parent.sync_all())
    }
    fn delete_inner(&self, ws: WorkspaceId, id: FileId) -> Result<(), AppError> {
        let p = anchored(&self.root).join(ws.to_string());
        if !p.try_exists().map_err(|_| storage())? {
            return Ok(());
        }
        let parent = self.tenant(ws, false)?;
        // The file first: whoever makes its small picture looks for the file once it is written.
        for path in [
            anchored(&parent).join(id.to_string()),
            small_path(&parent, id),
        ] {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(storage()),
            }
        }
        io(parent.sync_all())
    }
    /// This store, making small pictures with `maker`; without one it has none.
    #[must_use]
    pub fn with_small_pictures(mut self, maker: Arc<dyn SmallPictures>) -> Self {
        self.small = Some(maker);
        self
    }
    /// The small picture of file `id` when one is kept; `None` when it is still to be made.
    /// `NOT_FOUND` when the file itself is not there.
    fn small_kept(&self, ws: WorkspaceId, id: FileId) -> Result<Option<Vec<u8>>, AppError> {
        self.load_meta(ws, id)?;
        let parent = self.tenant(ws, false)?;
        let opened = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(small_path(&parent, id));
        let file = match opened {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(storage()),
        };
        let mut bytes = vec![];
        io(file.take(SMALL_MAX_BYTES).read_to_end(&mut bytes))?;
        // One a crash cut short is made again.
        Ok(bytes.ends_with(&[0xff, 0xd9]).then_some(bytes))
    }
    /// The small picture of file `id`, made from it and kept beside it.
    fn small_make(&self, ws: WorkspaceId, id: FileId) -> Result<Vec<u8>, AppError> {
        let (_, file) = self.load(ws, id)?;
        let maker = self.small.as_ref();
        let bytes = maker
            .and_then(|m| m.shrink(&file.bytes, &file.mime))
            .ok_or_else(|| AppError::not_found("small picture"))?;
        let parent = Arc::new(self.tenant(ws, false)?);
        let temp = Temp::new(&parent);
        io(temp.create()?.write_all(&bytes))?;
        let path = small_path(&parent, id);
        io(std::fs::rename(&temp.path, &path))?;
        // Deleted while it was made: nothing of it stays.
        if self.load_meta(ws, id).is_err() {
            let _ = std::fs::remove_file(&path);
            return Err(AppError::not_found("file"));
        }
        Ok(bytes)
    }
    /// A URL that reads file `id` until `expires_at`: after now and at most 24 hours (and a
    /// second's grace) ahead, the longest [`verify_for`] accepts, signed for `purpose` (`None`: a
    /// provider's, as studio hands its media out for 24 hours; [`DEVICE_PURPOSE`]: a device's
    /// download or an agent's file address, served from a pool of its own;
    /// [`ATTACHMENT_PURPOSE`]: a person's download of a mail attachment, served as a download
    /// only, from a pool of its own; [`PREVIEW_PURPOSE`]: a person's preview in the panel, served
    /// from a pool of its own and by byte range).
    fn signed_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
        purpose: Option<&str>,
    ) -> Result<Url, AppError> {
        self.load_meta(ws, id)?;
        self.sign_url(ws, id, expires_at, purpose)
    }
    /// [`DiskFiles::signed_url`] without looking for the file: a list signs many at once, and an
    /// address of a file that is not there reads nothing.
    fn sign_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
        purpose: Option<&str>,
    ) -> Result<Url, AppError> {
        let now = self.clock.now();
        if expires_at <= now || expires_at - now > Duration::hours(24) + Duration::seconds(1) {
            return Err(AppError::validation(
                "a file URL lives at most 24 hours",
                serde_json::json!({}),
            ));
        }
        let expires = expires_at
            .unix_timestamp()
            .min((now + Duration::hours(24)).unix_timestamp());
        let sig = sign(&self.key, ws, id, expires, purpose);
        let mut url = self
            .base
            .join(&format!("files/{id}"))
            .map_err(|_| storage())?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("workspace", &ws.to_string())
                .append_pair("expires", &expires.to_string())
                .append_pair("signature", &sig);
            if let Some(purpose) = purpose {
                query.append_pair("purpose", purpose);
            }
        }
        Ok(url)
    }
    /// A URL that reads file `id` for one send (`send`, its outbox entry) as `mime`, until
    /// `expires_at`: after now and at most [`MAX_SEND_URL_LIFETIME`] (and a second's grace)
    /// ahead, `mime` one of the types a file is sent as ([`SENT_TYPES`]). Signed with
    /// [`send_mac`], so it verifies for nothing else ([`verify_send`]).
    fn signed_send_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
        send: uuid::Uuid,
        mime: &str,
    ) -> Result<Url, AppError> {
        let now = self.clock.now();
        if expires_at <= now || expires_at - now > MAX_SEND_URL_LIFETIME + Duration::seconds(1) {
            return Err(AppError::validation(
                "a send's file URL lives at most 30 minutes",
                serde_json::json!({}),
            ));
        }
        if !SENT_TYPES.contains(&mime) {
            return Err(AppError::validation(
                "not a type a file is sent as",
                serde_json::json!({}),
            ));
        }
        self.load_meta(ws, id)?;
        let expires = expires_at
            .unix_timestamp()
            .min((now + MAX_SEND_URL_LIFETIME).unix_timestamp());
        let sig = hex::encode(
            send_mac(&self.key, ws, id, expires, send, mime)
                .finalize()
                .into_bytes(),
        );
        let mut url = self
            .base
            .join(&format!("files/{id}"))
            .map_err(|_| storage())?;
        url.query_pairs_mut()
            .append_pair("workspace", &ws.to_string())
            .append_pair("expires", &expires.to_string())
            .append_pair("signature", &sig)
            .append_pair("purpose", SEND_PURPOSE)
            .append_pair("send", &send.to_string())
            .append_pair("type", mime);
        Ok(url)
    }
}
/// The signature of a send's address ([`DiskFiles::signed_send_url`]): `jeeta.files.send.v1`,
/// the workspace, the file, the expiry, the send and the type it is served as, so it never
/// verifies as another purpose's address, another send's, another file's or another type's.
fn send_mac(
    key: &[u8; 32],
    ws: WorkspaceId,
    id: FileId,
    expires: i64,
    send: uuid::Uuid,
    mime: &str,
) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC key");
    mac.update(format!("jeeta.files.send.v1\n{ws}\n{id}\n{expires}\n{send}\n{mime}").as_bytes());
    mac
}
/// `Ok` when `signature` signs file `id` of workspace `ws` for send `send` served as `mime` until
/// `expires`, `expires` is after `now` and at most [`MAX_SEND_URL_LIFETIME`] ahead, and `mime` is
/// one of [`SENT_TYPES`]; else `NOT_FOUND`.
#[allow(clippy::too_many_arguments)]
pub fn verify_send(
    key: &[u8; 32],
    ws: WorkspaceId,
    id: FileId,
    expires: i64,
    send: uuid::Uuid,
    mime: &str,
    signature: &str,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if expires <= now.unix_timestamp()
        || expires > (now + MAX_SEND_URL_LIFETIME).unix_timestamp()
        || !SENT_TYPES.contains(&mime)
    {
        return Err(AppError::not_found("file"));
    }
    let bytes = hex::decode(signature).map_err(|_| AppError::not_found("file"))?;
    send_mac(key, ws, id, expires, send, mime)
        .verify_slice(&bytes)
        .map_err(|_| AppError::not_found("file"))
}
/// The signature of an address: `jeeta.files.v1` for a provider's (no purpose, as every address
/// was before purposes), `jeeta.files.v2` with the purpose for any other, so an address of one
/// purpose never verifies as another's.
fn mac(
    key: &[u8; 32],
    ws: WorkspaceId,
    id: FileId,
    expires: i64,
    purpose: Option<&str>,
) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC key");
    let text = match purpose {
        None => format!("jeeta.files.v1\n{ws}\n{id}\n{expires}"),
        Some(purpose) => format!("jeeta.files.v2\n{ws}\n{id}\n{expires}\n{purpose}"),
    };
    mac.update(text.as_bytes());
    mac
}
fn sign(
    key: &[u8; 32],
    ws: WorkspaceId,
    id: FileId,
    expires: i64,
    purpose: Option<&str>,
) -> String {
    hex::encode(mac(key, ws, id, expires, purpose).finalize().into_bytes())
}
/// [`verify_for`] a provider's address (signed without a purpose).
pub fn verify(
    key: &[u8; 32],
    ws: WorkspaceId,
    id: FileId,
    expires: i64,
    signature: &str,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    verify_for(key, ws, id, expires, None, signature, now)
}
/// `Ok` when `signature` signs file `id` of workspace `ws` until `expires` for `purpose`, and
/// `expires` is after `now` and at most 24 hours ahead; else `NOT_FOUND`.
pub fn verify_for(
    key: &[u8; 32],
    ws: WorkspaceId,
    id: FileId,
    expires: i64,
    purpose: Option<&str>,
    signature: &str,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if expires <= now.unix_timestamp() || expires > (now + Duration::hours(24)).unix_timestamp() {
        return Err(AppError::not_found("file"));
    }
    let bytes = hex::decode(signature).map_err(|_| AppError::not_found("file"))?;
    mac(key, ws, id, expires, purpose)
        .verify_slice(&bytes)
        .map_err(|_| AppError::not_found("file"))
}
/// A stored file's bytes as they are served ([`FileStore::read_stream`]): read at most
/// [`READ_CHUNK`] bytes at a time, hashed as they come. The chunk that completes the file is given
/// out only once nothing follows it and the hash of all of them is the header's; else, as when the
/// file ends short of its header's length, the read ends with an error, so the reader never
/// receives the file whole.
struct Serving {
    file: tokio::fs::File,
    /// The bytes still to read.
    left: u64,
    hasher: Sha256,
    /// The header's hash.
    sha256: String,
    done: bool,
}
impl Serving {
    /// `Ok` when what was read is the stored file: nothing follows it, and its hash is the
    /// header's. The read is over either way.
    async fn check_end(&mut self) -> Result<(), AppError> {
        use tokio::io::AsyncReadExt as _;
        self.done = true;
        let mut extra = [0u8; 1];
        let more = self.file.read(&mut extra).await.map_err(|_| storage())?;
        let hash = hex::encode(std::mem::replace(&mut self.hasher, Sha256::new()).finalize());
        if more != 0 || hash != self.sha256 {
            return Err(storage());
        }
        Ok(())
    }
}
#[async_trait]
impl ByteSource for Serving {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        use tokio::io::AsyncReadExt as _;
        if self.done {
            return Ok(None);
        }
        if self.left == 0 {
            // An empty file: there is only its hash to check.
            self.check_end().await?;
            return Ok(None);
        }
        let want = usize::try_from(self.left).map_or(READ_CHUNK, |left| left.min(READ_CHUNK));
        let mut chunk = vec![0; want];
        let n = match self.file.read(&mut chunk).await {
            Ok(n) if n > 0 => n,
            // Shorter than its header says, or unreadable.
            _ => {
                self.done = true;
                return Err(storage());
            }
        };
        chunk.truncate(n);
        self.left -= n as u64;
        self.hasher.update(&chunk);
        if self.left == 0 {
            self.check_end().await?;
        }
        Ok(Some(chunk))
    }
}

/// The bytes a staged upload's file (`.{id}.part` in its tenant's directory) keeps before the
/// upload's own, after a 4-byte length that names exactly this many: the upload's metadata
/// ([`StagedUpload`]) as JSON padded with spaces. A staged file is never a file's name, so
/// nothing reads, signs or lists it as one. Its last part overwrites the area with the stored
/// file's header, padded the same (a header of this length is one `load` reads), and links it
/// as the file: the bytes are never copied.
const STAGE_AREA: usize = 4096;

/// `CONFLICT`: another request is writing the staged upload.
fn busy() -> AppError {
    stage_conflict("upload_busy", 0)
}

/// Whether staged upload `a` is the file `b` names: the same total, type, name and person.
fn same_file(a: &StagedUpload, b: &StagedUpload) -> bool {
    a.total == b.total && a.mime == b.mime && a.filename == b.filename && a.by == b.by
}

/// The staged file of upload `id` in tenant directory `parent`.
fn stage_path(parent: &File, id: uuid::Uuid) -> PathBuf {
    anchored(parent).join(format!(".{id}.part"))
}

/// Where the small picture of file `id` is kept in tenant directory `parent`.
fn small_path(parent: &File, id: FileId) -> PathBuf {
    anchored(parent).join(format!("{id}.small"))
}

/// `CONFLICT` `file_exists`: a staged upload is never promoted over another file of its id.
fn id_taken() -> AppError {
    AppError {
        code: jt_app::error::ErrorCode::Conflict,
        message: "another file has that id; the staged upload is kept".into(),
        details: serde_json::json!({"reason":"file_exists"}),
    }
}

/// The length and area a staged file of `upload` begins with ([`STAGE_AREA`]).
fn stage_area(upload: &StagedUpload) -> Result<Vec<u8>, AppError> {
    let mut json = serde_json::to_vec(upload).map_err(|_| storage())?;
    if json.len() > STAGE_AREA {
        return Err(storage());
    }
    json.resize(STAGE_AREA, b' ');
    let mut area = (STAGE_AREA as u32).to_be_bytes().to_vec();
    area.extend_from_slice(&json);
    Ok(area)
}

/// A stored file opened at the part a range names ([`DiskFiles::range_stream_inner`]): its
/// metadata, the file positioned at the part's first byte, and the part (none when the range
/// names no byte of it).
struct OpenedPart {
    f: StoredFile,
    file: File,
    part: Option<(u64, u64)>,
}
/// A part of a stored file as it is served to a person's preview
/// ([`FileStore::read_range_stream`]): read from where the file was sought to, at most
/// [`READ_CHUNK`] bytes at a time, until `left` bytes are read. Unchecked: a part has no hash of
/// its own. A file that ends before the part does ends the read with an error.
struct Part {
    file: tokio::fs::File,
    /// The bytes of the part still to read.
    left: u64,
}
#[async_trait]
impl ByteSource for Part {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        use tokio::io::AsyncReadExt as _;
        if self.left == 0 {
            return Ok(None);
        }
        let want = usize::try_from(self.left).map_or(READ_CHUNK, |left| left.min(READ_CHUNK));
        let mut chunk = vec![0; want];
        let n = match self.file.read(&mut chunk).await {
            Ok(n) if n > 0 => n,
            // Shorter than its header says, or unreadable.
            _ => {
                self.left = 0;
                return Err(storage());
            }
        };
        chunk.truncate(n);
        self.left -= n as u64;
        Ok(Some(chunk))
    }
}

#[async_trait]
impl FileStore for DiskFiles {
    async fn probe(&self) -> Result<(), AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.probe_inner())
            .await
            .map_err(|_| storage())?
    }
    async fn put(
        &self,
        ws: WorkspaceId,
        id: FileId,
        u: MediaUpload,
    ) -> Result<StoredFile, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.put_inner(ws, id, u))
            .await
            .map_err(|_| storage())?
    }
    async fn read(&self, ws: WorkspaceId, id: FileId) -> Result<MediaUpload, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.read_inner(ws, id))
            .await
            .map_err(|_| storage())?
    }
    async fn exists(&self, ws: WorkspaceId, id: FileId) -> Result<bool, AppError> {
        let this = self.clone();
        let header = tokio::task::spawn_blocking(move || this.load_meta(ws, id))
            .await
            .map_err(|_| storage())?;
        match header {
            Ok(_) => Ok(true),
            Err(e) if e.code == ErrorCode::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    async fn read_range(
        &self,
        ws: WorkspaceId,
        id: FileId,
        offset: u64,
        len: usize,
    ) -> Result<Vec<u8>, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.range_inner(ws, id, offset, len))
            .await
            .map_err(|_| storage())?
    }
    async fn read_stream(&self, ws: WorkspaceId, id: FileId) -> Result<StreamedFile, AppError> {
        let this = self.clone();
        let (f, file) = tokio::task::spawn_blocking(move || this.stream_inner(ws, id))
            .await
            .map_err(|_| storage())??;
        Ok(StreamedFile {
            mime: f.mime,
            filename: f.filename,
            size_bytes: f.size_bytes,
            bytes: Box::new(Serving {
                file: tokio::fs::File::from_std(file),
                left: f.size_bytes,
                hasher: Sha256::new(),
                sha256: f.sha256,
                done: false,
            }),
        })
    }
    async fn read_range_stream(
        &self,
        ws: WorkspaceId,
        id: FileId,
        range: ByteRange,
    ) -> Result<StreamedPart, AppError> {
        let this = self.clone();
        let OpenedPart { f, file, part } =
            tokio::task::spawn_blocking(move || this.range_stream_inner(ws, id, range))
                .await
                .map_err(|_| storage())??;
        Ok(StreamedPart {
            mime: f.mime,
            filename: f.filename,
            size_bytes: f.size_bytes,
            part,
            bytes: Box::new(Part {
                file: tokio::fs::File::from_std(file),
                left: part.map_or(0, |(_, len)| len),
            }),
        })
    }
    async fn put_stream(
        &self,
        ws: WorkspaceId,
        id: FileId,
        mime: &str,
        filename: &str,
        source: &mut dyn ByteSource,
    ) -> Result<StoredFile, AppError> {
        use tokio::io::AsyncWriteExt as _;
        if !streams(mime) {
            // A type whose check reads the whole file: put whole.
            let mut bytes = Vec::new();
            while let Some(chunk) = source.next_chunk().await? {
                if (bytes.len() + chunk.len()) as u64 > STORED_LIMIT {
                    return Err(invalid());
                }
                bytes.extend_from_slice(&chunk);
            }
            let upload = MediaUpload {
                bytes,
                mime: mime.to_owned(),
                filename: filename.to_owned(),
            };
            return self.put(ws, id, upload).await;
        }
        if !filename_ok(filename) {
            return Err(invalid());
        }
        let this = self.clone();
        let (parent, data, file) = tokio::task::spawn_blocking(move || this.stream_open(ws, id))
            .await
            .map_err(|_| storage())??;
        let mut out = tokio::fs::File::from_std(file);
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        let mut head = Vec::with_capacity(HEAD_BYTES);
        while let Some(chunk) = source.next_chunk().await? {
            size += chunk.len() as u64;
            if size > STORED_LIMIT {
                return Err(invalid());
            }
            let wanted = (HEAD_BYTES - head.len()).min(chunk.len());
            head.extend_from_slice(&chunk[..wanted]);
            hasher.update(&chunk);
            out.write_all(&chunk).await.map_err(|_| storage())?;
        }
        out.flush().await.map_err(|_| storage())?;
        out.sync_all().await.map_err(|_| storage())?;
        drop(out);
        validate_stored_head(mime, filename, size, &head)?;
        let f = StoredFile {
            id,
            workspace_id: ws,
            mime: mime.to_owned(),
            filename: filename.to_owned(),
            size_bytes: size,
            sha256: hex::encode(hasher.finalize()),
            created_at: self.clock.now(),
            cleanup_due_at: None,
            deleted_at: None,
        };
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.stream_commit(&parent, &data, f))
            .await
            .map_err(|_| storage())?
    }
    async fn delete(&self, ws: WorkspaceId, id: FileId) -> Result<(), AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.delete_inner(ws, id))
            .await
            .map_err(|_| storage())?
    }
    async fn stage(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<Option<Staged>, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.stage_inner(ws, id))
            .await
            .map_err(|_| storage())?
    }
    async fn stages(&self, ws: WorkspaceId) -> Result<Vec<Staged>, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.stages_inner(ws))
            .await
            .map_err(|_| storage())?
    }
    async fn stage_begin(&self, upload: &StagedUpload) -> Result<(), AppError> {
        let this = self.clone();
        let upload = upload.clone();
        tokio::task::spawn_blocking(move || this.begin_inner(&upload))
            .await
            .map_err(|_| storage())?
    }
    async fn stage_append(
        &self,
        upload: &StagedUpload,
        offset: u64,
        source: &mut dyn ByteSource,
    ) -> Result<u64, AppError> {
        use tokio::io::AsyncWriteExt as _;
        let this = self.clone();
        let opened = upload.clone();
        let file = tokio::task::spawn_blocking(move || this.append_open(&opened, offset))
            .await
            .map_err(|_| storage())??;
        // Locked until it is dropped: no other request appends meanwhile.
        let mut out = tokio::fs::File::from_std(file);
        let before = (4 + STAGE_AREA) as u64 + offset;
        let mut written = 0u64;
        let appended: Result<(), AppError> = async {
            while let Some(chunk) = source.next_chunk().await? {
                out.write_all(&chunk).await.map_err(|_| storage())?;
                written += chunk.len() as u64;
            }
            out.flush().await.map_err(|_| storage())?;
            out.sync_data().await.map_err(|_| storage())?;
            Ok(())
        }
        .await;
        if let Err(e) = appended {
            // The part whole or nothing: what came of it is taken back.
            let _ = out.set_len(before).await;
            let _ = out.sync_all().await;
            return Err(e);
        }
        // When it last grew is its file's own time (`stage_open`).
        Ok(offset + written)
    }
    async fn stage_finish(
        &self,
        ws: WorkspaceId,
        id: uuid::Uuid,
        file: FileId,
    ) -> Result<StoredFile, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.finish_inner(ws, id, file))
            .await
            .map_err(|_| storage())?
    }
    async fn stage_discard(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<(), AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.discard_inner(ws, id))
            .await
            .map_err(|_| storage())?
    }
    async fn provider_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        e: OffsetDateTime,
    ) -> Result<Url, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.signed_url(ws, id, e, None))
            .await
            .map_err(|_| storage())?
    }
    async fn device_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        e: OffsetDateTime,
    ) -> Result<Url, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.signed_url(ws, id, e, Some(DEVICE_PURPOSE)))
            .await
            .map_err(|_| storage())?
    }
    async fn preview_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        e: OffsetDateTime,
    ) -> Result<Url, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.signed_url(ws, id, e, Some(PREVIEW_PURPOSE)))
            .await
            .map_err(|_| storage())?
    }
    async fn small_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        e: OffsetDateTime,
    ) -> Result<Url, AppError> {
        self.sign_url(ws, id, e, Some(SMALL_PURPOSE))
    }
    async fn small_picture(&self, ws: WorkspaceId, id: FileId) -> Result<Vec<u8>, AppError> {
        let kept = {
            let this = self.clone();
            move || this.small_kept(ws, id)
        };
        if let Some(bytes) = tokio::task::spawn_blocking(kept.clone())
            .await
            .map_err(|_| storage())??
        {
            return Ok(bytes);
        }
        let turn = self.small_makers.clone().acquire_owned().await;
        let turn = turn.map_err(|_| storage())?;
        let this = self.clone();
        // The turn goes with the work: a client that leaves does not start another beside it.
        tokio::task::spawn_blocking(move || {
            let _turn = turn;
            match kept()? {
                Some(bytes) => Ok(bytes),
                None => this.small_make(ws, id),
            }
        })
        .await
        .map_err(|_| storage())?
    }
    async fn attachment_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        e: OffsetDateTime,
    ) -> Result<Url, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.signed_url(ws, id, e, Some(ATTACHMENT_PURPOSE)))
            .await
            .map_err(|_| storage())?
    }
    async fn send_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        e: OffsetDateTime,
        send: uuid::Uuid,
        mime: &str,
    ) -> Result<Url, AppError> {
        let this = self.clone();
        let mime = mime.to_owned();
        tokio::task::spawn_blocking(move || this.signed_send_url(ws, id, e, send, &mime))
            .await
            .map_err(|_| storage())?
    }
}

#[async_trait]
impl jt_app::ports::files::FileMaintenance for DiskFiles {
    async fn orphan_candidates(
        &self,
        ws: WorkspaceId,
        older_than: OffsetDateTime,
    ) -> Result<Vec<FileId>, AppError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let path = anchored(&this.root).join(ws.to_string());
            if !path.try_exists().map_err(|_| storage())? {
                return Ok(vec![]);
            }
            let parent = this.tenant(ws, false)?;
            this.repair_temps(&parent)?;
            let mut ids = vec![];
            for entry in io(std::fs::read_dir(anchored(&parent)))? {
                let e = io(entry)?;
                let Some(name) = e.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                // A small copy whose file is gone: a crash came between making it and looking.
                if let Some(of) = name.strip_suffix(".small")
                    && uuid::Uuid::parse_str(of).is_ok()
                    && !anchored(&parent).join(of).try_exists().unwrap_or(true)
                {
                    let _ = std::fs::remove_file(e.path());
                }
                let Ok(id) = uuid::Uuid::parse_str(&name) else {
                    continue;
                };
                let meta = io(e.path().symlink_metadata())?;
                if meta.is_file() && OffsetDateTime::from(io(meta.modified())?) < older_than {
                    ids.push(FileId(id));
                }
            }
            Ok(ids)
        })
        .await
        .map_err(|_| storage())?
    }
}

//! Restartable in-memory media fixture; production uses the disk adapter.
use async_trait::async_trait;
use jt_app::ports::connectors::Url;
use jt_app::{
    error::AppError,
    ports::{
        connectors::MediaUpload,
        files::{ByteSource, FileStore, Staged, StagedUpload, StoredFile, stage_conflict},
    },
};
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};
use time::OffsetDateTime;
/// Uploads sent in parts, apart from the files, by workspace and upload: what the first part
/// named, and the bytes held.
pub type StagedUploads = HashMap<(WorkspaceId, uuid::Uuid), (StagedUpload, Vec<u8>)>;

#[derive(Default)]
pub struct MemoryFiles {
    pub probe_hangs: std::sync::atomic::AtomicBool,
    pub probe_write_fails: std::sync::atomic::AtomicBool,
    pub files: Mutex<HashMap<(WorkspaceId, FileId), MediaUpload>>,
    pub staged: Mutex<StagedUploads>,
    /// The staged uploads a part is being written to: one writer at a time, as on disk.
    pub writing: Mutex<HashSet<(WorkspaceId, uuid::Uuid)>>,
    /// Set, the next `exists` fails (a database or disk fault after a file was stored).
    pub fail_next_exists: std::sync::atomic::AtomicBool,
    /// How many reads of a part of a file were made (`FileStore::read_range`): what reading
    /// heads costs.
    pub range_reads: std::sync::atomic::AtomicUsize,
    /// How many of the next reads (`read`, `read_range`, `send_url`) fail as a disk fault would
    /// (`INTERNAL`), before reads work again.
    pub failing_reads: std::sync::atomic::AtomicUsize,
    /// The time a send's address is signed at (`FileStore::send_url` refuses one that lives past
    /// `MAX_SEND_URL_LIFETIME` from it, as the disk store does from its clock); the fixed time
    /// unless a test sets another.
    pub now: Mutex<Option<time::OffsetDateTime>>,
    /// Every send's address signed: its file, send, type and expiry.
    pub send_urls: Mutex<Vec<(FileId, uuid::Uuid, String, time::OffsetDateTime)>>,
}

impl MemoryFiles {
    /// `INTERNAL` while [`MemoryFiles::failing_reads`] counts down.
    fn read_fault(&self) -> Result<(), AppError> {
        use std::sync::atomic::Ordering;
        let failed = self
            .failing_reads
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        if failed {
            return Err(AppError::internal("file storage unavailable"));
        }
        Ok(())
    }
}

/// Whether staged upload `a` is the file `b` names: the same total, type, name and person.
fn same_file(a: &StagedUpload, b: &StagedUpload) -> bool {
    a.total == b.total && a.mime == b.mime && a.filename == b.filename && a.by == b.by
}
#[async_trait]
impl FileStore for MemoryFiles {
    async fn probe(&self) -> Result<(), AppError> {
        if self.probe_hangs.load(std::sync::atomic::Ordering::Acquire) {
            std::future::pending::<()>().await;
        }
        if self
            .probe_write_fails
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Err(AppError::internal("file probe payload write failed"))
        } else {
            Ok(())
        }
    }
    async fn put(
        &self,
        ws: WorkspaceId,
        id: FileId,
        u: MediaUpload,
    ) -> Result<StoredFile, AppError> {
        jt_app::usecases::files::validate_stored(&u)?;
        let f = StoredFile {
            id,
            workspace_id: ws,
            mime: u.mime.clone(),
            filename: u.filename.clone(),
            size_bytes: u.bytes.len() as u64,
            sha256: hex::encode(Sha256::digest(&u.bytes)),
            created_at: super::FIXED_NOW,
            cleanup_due_at: None,
            deleted_at: None,
        };
        let mut files = self.files.lock().unwrap();
        if files.get(&(ws, id)).is_some_and(|old| old != &u) {
            return Err(AppError::conflict("file identity is immutable"));
        }
        files.insert((ws, id), u);
        Ok(f)
    }
    /// As the disk store takes a stream: checked as a file coming in
    /// (`validate_stored_head`, over all its bytes), then kept as [`FileStore::put`] keeps one.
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
        jt_app::usecases::files::validate_stored_head(mime, filename, bytes.len() as u64, &bytes)?;
        let upload = MediaUpload {
            bytes,
            mime: mime.to_owned(),
            filename: filename.to_owned(),
        };
        self.put(ws, id, upload).await
    }
    async fn exists(&self, ws: WorkspaceId, id: FileId) -> Result<bool, AppError> {
        if self
            .fail_next_exists
            .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            return Err(AppError::internal("file storage unavailable"));
        }
        Ok(self.files.lock().unwrap().contains_key(&(ws, id)))
    }
    async fn read(&self, ws: WorkspaceId, id: FileId) -> Result<MediaUpload, AppError> {
        self.read_fault()?;
        self.files
            .lock()
            .unwrap()
            .get(&(ws, id))
            .cloned()
            .ok_or_else(|| AppError::not_found("file"))
    }
    async fn read_range(
        &self,
        ws: WorkspaceId,
        id: FileId,
        offset: u64,
        len: usize,
    ) -> Result<Vec<u8>, AppError> {
        self.range_reads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.read_fault()?;
        let files = self.files.lock().unwrap();
        let bytes = &files
            .get(&(ws, id))
            .ok_or_else(|| AppError::not_found("file"))?
            .bytes;
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(bytes.len());
        let end = start.saturating_add(len).min(bytes.len());
        Ok(bytes[start..end].to_vec())
    }
    async fn delete(&self, ws: WorkspaceId, id: FileId) -> Result<(), AppError> {
        self.files.lock().unwrap().remove(&(ws, id));
        Ok(())
    }
    async fn stage(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<Option<Staged>, AppError> {
        Ok(self
            .staged
            .lock()
            .unwrap()
            .get(&(ws, id))
            .map(|(upload, bytes)| Staged {
                upload: upload.clone(),
                received: bytes.len() as u64,
            }))
    }
    async fn stages(&self, ws: WorkspaceId) -> Result<Vec<Staged>, AppError> {
        Ok(self
            .staged
            .lock()
            .unwrap()
            .iter()
            .filter(|((w, _), _)| *w == ws)
            .map(|(_, (upload, bytes))| Staged {
                upload: upload.clone(),
                received: bytes.len() as u64,
            })
            .collect())
    }
    async fn stage_begin(&self, upload: &StagedUpload) -> Result<(), AppError> {
        let mut staged = self.staged.lock().unwrap();
        match staged.get(&(upload.workspace_id, upload.id)) {
            Some((held, bytes)) if !same_file(held, upload) => {
                Err(stage_conflict("upload_changed", bytes.len() as u64))
            }
            Some(_) => Ok(()),
            None => {
                staged.insert(
                    (upload.workspace_id, upload.id),
                    (upload.clone(), Vec::new()),
                );
                Ok(())
            }
        }
    }
    async fn stage_append(
        &self,
        upload: &StagedUpload,
        offset: u64,
        source: &mut dyn ByteSource,
    ) -> Result<u64, AppError> {
        let key = (upload.workspace_id, upload.id);
        {
            let staged = self.staged.lock().unwrap();
            let Some((held, bytes)) = staged.get(&key) else {
                return Err(stage_conflict("upload_offset", 0));
            };
            if !same_file(held, upload) {
                return Err(stage_conflict("upload_changed", bytes.len() as u64));
            }
            if !self.writing.lock().unwrap().insert(key) {
                return Err(stage_conflict("upload_busy", bytes.len() as u64));
            }
            if bytes.len() as u64 != offset {
                self.writing.lock().unwrap().remove(&key);
                return Err(stage_conflict("upload_offset", bytes.len() as u64));
            }
        }
        // One writer at a time, as the disk store's lock; the part whole, or nothing of it.
        let mut part = Vec::new();
        let read = async {
            while let Some(chunk) = source.next_chunk().await? {
                part.extend_from_slice(&chunk);
            }
            Ok::<_, AppError>(())
        }
        .await;
        self.writing.lock().unwrap().remove(&key);
        read?;
        let mut staged = self.staged.lock().unwrap();
        let Some(entry) = staged.get_mut(&key) else {
            return Err(stage_conflict("upload_offset", 0));
        };
        entry.0.updated_at = upload.updated_at;
        entry.1.extend_from_slice(&part);
        Ok(entry.1.len() as u64)
    }
    async fn stage_finish(
        &self,
        ws: WorkspaceId,
        id: uuid::Uuid,
        file: FileId,
    ) -> Result<StoredFile, AppError> {
        if self.writing.lock().unwrap().contains(&(ws, id)) {
            return Err(stage_conflict("upload_busy", 0));
        }
        let taken = {
            let mut staged = self.staged.lock().unwrap();
            match staged.get(&(ws, id)) {
                Some((upload, bytes)) if bytes.len() as u64 != upload.total => {
                    return Err(stage_conflict("upload_offset", bytes.len() as u64));
                }
                // Another file under the id is never replaced; the staged upload is kept.
                Some((_, bytes))
                    if self
                        .files
                        .lock()
                        .unwrap()
                        .get(&(ws, file))
                        .is_some_and(|other| &other.bytes != bytes) =>
                {
                    return Err(AppError {
                        code: jt_app::error::ErrorCode::Conflict,
                        message: "another file has that id; the staged upload is kept".into(),
                        details: serde_json::json!({"reason":"file_exists"}),
                    });
                }
                Some(_) => staged.remove(&(ws, id)),
                None => None,
            }
        };
        let Some((upload, bytes)) = taken else {
            // Promoted already, its record not yet made: the same file again.
            let stored = self.files.lock().unwrap().get(&(ws, file)).cloned();
            let Some(u) = stored else {
                return Err(AppError::not_found("staged upload"));
            };
            return Ok(StoredFile {
                id: file,
                workspace_id: ws,
                mime: u.mime.clone(),
                filename: u.filename.clone(),
                size_bytes: u.bytes.len() as u64,
                sha256: hex::encode(Sha256::digest(&u.bytes)),
                created_at: super::FIXED_NOW,
                cleanup_due_at: None,
                deleted_at: None,
            });
        };
        // Checked as a file coming in, as the disk store checks it; refused, it is gone.
        jt_app::usecases::files::validate_stored_head(
            &upload.mime,
            &upload.filename,
            bytes.len() as u64,
            &bytes,
        )?;
        self.put(
            ws,
            file,
            MediaUpload {
                bytes,
                mime: upload.mime,
                filename: upload.filename,
            },
        )
        .await
    }
    async fn stage_discard(&self, ws: WorkspaceId, id: uuid::Uuid) -> Result<(), AppError> {
        if self.writing.lock().unwrap().contains(&(ws, id)) {
            return Err(stage_conflict("upload_busy", 0));
        }
        self.staged.lock().unwrap().remove(&(ws, id));
        Ok(())
    }
    async fn provider_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        _: OffsetDateTime,
    ) -> Result<Url, AppError> {
        self.read(ws, id).await?;
        Ok(format!("https://files.example.com/files/{id}")
            .parse()
            .unwrap())
    }
    /// A person's preview (byte ranges served), apart from a provider's address by its purpose.
    async fn preview_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        _: OffsetDateTime,
    ) -> Result<Url, AppError> {
        self.read(ws, id).await?;
        Ok(
            format!("https://files.example.com/files/{id}?purpose=preview")
                .parse()
                .unwrap(),
        )
    }
    /// Signed without looking for the file, as the disk store does; its expiry shows in it.
    async fn small_url(
        &self,
        _: WorkspaceId,
        id: FileId,
        e: OffsetDateTime,
    ) -> Result<Url, AppError> {
        let ends = e.unix_timestamp();
        Ok(
            format!("https://files.example.com/files/{id}?purpose=small&expires={ends}")
                .parse()
                .unwrap(),
        )
    }
    async fn attachment_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        _: OffsetDateTime,
    ) -> Result<Url, AppError> {
        self.read(ws, id).await?;
        Ok(
            format!("https://files.example.com/files/{id}?purpose=attachment")
                .parse()
                .unwrap(),
        )
    }
    /// A send's address: its send and type in it, as the disk store signs them, and refused as
    /// the disk store refuses one (expired or living past `MAX_SEND_URL_LIFETIME` from
    /// [`MemoryFiles::now`], or of a type no file is sent as).
    async fn send_url(
        &self,
        ws: WorkspaceId,
        id: FileId,
        expires_at: OffsetDateTime,
        send: uuid::Uuid,
        mime: &str,
    ) -> Result<Url, AppError> {
        let now = self.now.lock().unwrap().unwrap_or(crate::fakes::FIXED_NOW);
        if expires_at <= now
            || expires_at - now
                > jt_app::ports::files::MAX_SEND_URL_LIFETIME + time::Duration::seconds(1)
        {
            return Err(AppError::validation(
                "a send's file URL lives at most 30 minutes",
                serde_json::json!({}),
            ));
        }
        if !jt_app::usecases::inbox::media::SENT_TYPES.contains(&mime) {
            return Err(AppError::validation(
                "not a type a file is sent as",
                serde_json::json!({}),
            ));
        }
        self.read(ws, id).await?;
        self.send_urls
            .lock()
            .unwrap()
            .push((id, send, mime.to_owned(), expires_at));
        let mut url: Url = format!("https://files.example.com/files/{id}")
            .parse()
            .unwrap();
        url.query_pairs_mut()
            .append_pair("purpose", "send")
            .append_pair("send", &send.to_string())
            .append_pair("type", mime);
        Ok(url)
    }
}

/// A [`ByteSource`] over chunks held in memory: a test's upload.
pub struct Chunks(pub std::collections::VecDeque<Vec<u8>>);

impl Chunks {
    /// `bytes` in one chunk.
    pub fn of(bytes: &[u8]) -> Chunks {
        Chunks([bytes.to_vec()].into())
    }
}

#[async_trait]
impl ByteSource for Chunks {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        Ok(self.0.pop_front())
    }
}

//! Restartable in-memory media fixture; production uses the disk adapter.
use async_trait::async_trait;
use jt_app::ports::connectors::Url;
use jt_app::{
    error::AppError,
    ports::{
        connectors::MediaUpload,
        files::{ByteSource, FileStore, Staged, StagedUpload, StoredFile},
    },
};
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Mutex};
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
    async fn read(&self, ws: WorkspaceId, id: FileId) -> Result<MediaUpload, AppError> {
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
    async fn stage_append(
        &self,
        upload: &StagedUpload,
        offset: u64,
        source: &mut dyn ByteSource,
    ) -> Result<u64, AppError> {
        let key = (upload.workspace_id, upload.id);
        let held =
            |staged: &StagedUploads| staged.get(&key).map_or(0, |entry| entry.1.len() as u64);
        if held(&self.staged.lock().unwrap()) != offset {
            return Err(AppError::conflict("the staged upload holds other bytes"));
        }
        // The part whole, or nothing of it.
        let mut part = Vec::new();
        while let Some(chunk) = source.next_chunk().await? {
            part.extend_from_slice(&chunk);
        }
        let mut staged = self.staged.lock().unwrap();
        if held(&staged) != offset {
            return Err(AppError::conflict("the staged upload holds other bytes"));
        }
        let entry = staged
            .entry(key)
            .or_insert_with(|| (upload.clone(), Vec::new()));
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
        let Some((upload, bytes)) = self.staged.lock().unwrap().remove(&(ws, id)) else {
            return Err(AppError::not_found("staged upload"));
        };
        if bytes.len() as u64 != upload.total {
            return Err(AppError::conflict("the staged upload is not complete"));
        }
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

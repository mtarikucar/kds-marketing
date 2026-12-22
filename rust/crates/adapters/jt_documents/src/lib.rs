//! The document reader ([`jt_app::ports::documents`]): the text of a PDF, a Word, Excel or
//! PowerPoint file, an OpenDocument sheet or any plain text, and a PDF's page drawn as an image
//! (a scanned contract has no text to read).
//!
//! The files come from strangers. Pure Rust, no unsafe of our own, nothing in a file is run or
//! fetched; what a compressed file may unpack to is bounded ([`office`]); reading runs on tokio's
//! blocking pool, at most [`CONCURRENCY`] at once, and is given up after [`TIMEOUT`] (its place is
//! given back only when it really ends); a reader that panics answers `Damaged`. No log line holds
//! a file's name or content.
mod office;
mod pdf;
mod text;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use jt_app::ports::documents::{
    DocumentError, DocumentPage, DocumentReader, DocumentText, MAX_TEXT_CHARS,
};
use tokio::sync::Semaphore;

/// How many documents are read at once; the rest wait, up to [`TIMEOUT`].
pub const CONCURRENCY: usize = 2;
/// How long a document may wait for its turn, and how long reading it may take.
pub const TIMEOUT: Duration = Duration::from_secs(20);

/// The reader, shared by every request.
pub struct Documents {
    permits: Arc<Semaphore>,
}

impl Default for Documents {
    fn default() -> Self {
        Self {
            permits: Arc::new(Semaphore::new(CONCURRENCY)),
        }
    }
}

impl Documents {
    async fn run<T: Send + 'static>(
        &self,
        read: impl FnOnce() -> Result<T, DocumentError> + Send + 'static,
    ) -> Result<T, DocumentError> {
        let permit = tokio::time::timeout(TIMEOUT, Arc::clone(&self.permits).acquire_owned())
            .await
            .map_err(|_| DocumentError::Busy)?
            .map_err(|_| DocumentError::Busy)?;
        let task = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            read()
        });
        match tokio::time::timeout(TIMEOUT, task).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => {
                tracing::warn!(
                    code = "document_reader_failed",
                    "a document broke its reader"
                );
                Err(DocumentError::Damaged)
            }
            Err(_) => {
                tracing::warn!(
                    code = "document_reader_slow",
                    "a document took too long to read"
                );
                Err(DocumentError::Busy)
            }
        }
    }
}

/// The text of `bytes`, on the calling thread.
fn read_text(bytes: Vec<u8>) -> Result<DocumentText, DocumentError> {
    // A PDF may start with a few bytes of something else: readers look for its mark in the first
    // kilobyte.
    if pdf::is_pdf(&bytes) {
        return pdf::text(bytes);
    }
    let mut found = if office::is_container(&bytes) {
        office::text(bytes)?
    } else {
        text::text(&bytes)?
    };
    if let Some((at, _)) = found.text.char_indices().nth(MAX_TEXT_CHARS) {
        found.text.truncate(at);
        found.cut = true;
    }
    Ok(found)
}

#[async_trait]
impl DocumentReader for Documents {
    async fn text(&self, bytes: Vec<u8>) -> Result<DocumentText, DocumentError> {
        self.run(move || read_text(bytes)).await
    }

    async fn page(
        &self,
        bytes: Vec<u8>,
        page: u32,
        max_bytes: usize,
    ) -> Result<DocumentPage, DocumentError> {
        self.run(move || pdf::page(bytes, page, max_bytes)).await
    }
}

//! The upload turns: how many uploads a workspace stores at once, in pools of their own. A device
//! bridge's (`bridge::files`) screenshots and pulled files, and a person's streamed files and
//! parts (`materials::files::file_stream`): a workspace's slow pulls never hold up another
//! workspace's uploads, nor its own screenshots, and a person's large videos never hold up a
//! bridge. An upload that gets no turn within [`UploadLimits::turn_wait`] is answered at once with
//! a status the client tries again (`503`), not held; a body that sends nothing for
//! [`UploadLimits::chunk_idle`] is refused (a streamed file has its own, longer bound).
//!
//! The turns are this server instance's own (like the bridges' signals): `Deps::device_uploads`
//! holds them, and a test makes its own with the limits it needs. They also hold, per workspace,
//! the lock under which a person's upload in parts is begun ([`UploadTurns::begin`]), so the
//! caps on open uploads are counted and kept by one request at a time.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use jt_tenancy::{UserId, WorkspaceId};
use serde_json::json;
use tokio::sync::{OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

use crate::error::{AppError, ErrorCode};

/// How many screenshots one workspace's bridges upload at once.
pub const SCREENSHOT_TURNS: usize = 2;
/// How many pulled files one workspace's bridges upload at once.
pub const PULLED_FILE_TURNS: usize = 2;
/// How many files or parts one workspace's people stream at once (`studio.file_stream`).
pub const STREAM_TURNS: usize = 4;
/// How many files or parts every workspace's people stream at once, together: a ceiling under
/// the workspaces' pools, since each holds a connection and an open file while it lasts.
pub const STREAM_GLOBAL_TURNS: usize = 32;
/// How many of its workspace's stream turns one person holds at once: so no one person's
/// uploads take all of them.
pub const STREAM_TURNS_PER_PERSON: usize = 2;
/// The longest an upload waits for its turn before it is answered `503`.
pub const TURN_WAIT: StdDuration = StdDuration::from_secs(10);
/// The longest an upload's body may send nothing before it is refused.
pub const CHUNK_IDLE: StdDuration = StdDuration::from_secs(30);
/// What a `503` for a turn tells the bridge to wait before it tries again, in seconds.
pub const RETRY_AFTER_S: i64 = 5;

/// Which pool an upload takes its turn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UploadKind {
    /// A screenshot (`image/png`): small, and what an agent waits on while it looks at a phone.
    Screenshot,
    /// A file pulled off a phone (`application/octet-stream`): up to `DEVICE_FILE_LIMIT`.
    PulledFile,
    /// A person's streamed file, or one part of a file sent in parts.
    Stream,
}

/// The limits of the upload turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadLimits {
    /// Per workspace, [`UploadKind::Screenshot`].
    pub screenshot_turns: usize,
    /// Per workspace, [`UploadKind::PulledFile`].
    pub pulled_file_turns: usize,
    /// Per workspace, [`UploadKind::Stream`].
    pub stream_turns: usize,
    /// Every workspace together, [`UploadKind::Stream`].
    pub stream_global_turns: usize,
    /// Per person, of their workspace's [`UploadKind::Stream`] turns.
    pub stream_turns_per_person: usize,
    /// The longest an upload waits for its turn.
    pub turn_wait: StdDuration,
    /// The longest a body may send nothing.
    pub chunk_idle: StdDuration,
}

impl Default for UploadLimits {
    /// [`SCREENSHOT_TURNS`], [`PULLED_FILE_TURNS`], [`STREAM_TURNS`], [`STREAM_GLOBAL_TURNS`],
    /// [`STREAM_TURNS_PER_PERSON`], [`TURN_WAIT`] and [`CHUNK_IDLE`].
    fn default() -> Self {
        UploadLimits {
            screenshot_turns: SCREENSHOT_TURNS,
            pulled_file_turns: PULLED_FILE_TURNS,
            stream_turns: STREAM_TURNS,
            stream_global_turns: STREAM_GLOBAL_TURNS,
            stream_turns_per_person: STREAM_TURNS_PER_PERSON,
            turn_wait: TURN_WAIT,
            chunk_idle: CHUNK_IDLE,
        }
    }
}

/// The upload turns of every workspace, one pool per workspace and [`UploadKind`], made when the
/// workspace's first upload of that kind asks; the streams' ceiling and each person's share of
/// them; the workspaces' begin locks.
#[derive(Debug, Default)]
pub struct UploadTurns {
    limits: UploadLimits,
    pools: Mutex<HashMap<(WorkspaceId, UploadKind), Arc<Semaphore>>>,
    streams: Mutex<Option<Arc<Semaphore>>>,
    persons: Mutex<HashMap<(WorkspaceId, UserId), Arc<Semaphore>>>,
    begins: Mutex<HashMap<WorkspaceId, Arc<tokio::sync::Mutex<()>>>>,
}

/// A turn: the upload holds it until it is dropped.
#[derive(Debug)]
pub struct UploadTurn {
    _person: Option<OwnedSemaphorePermit>,
    _permit: OwnedSemaphorePermit,
    _global: Option<OwnedSemaphorePermit>,
}

impl UploadTurns {
    /// Turns with `limits`.
    pub fn new(limits: UploadLimits) -> Self {
        UploadTurns {
            limits,
            ..UploadTurns::default()
        }
    }

    pub fn limits(&self) -> UploadLimits {
        self.limits
    }

    /// A turn of workspace `ws` for an upload of `kind` (and, for a stream, of the streams'
    /// ceiling), waited for at most [`UploadLimits::turn_wait`]. When none comes in time,
    /// `UPSTREAM_UNAVAILABLE` (`503`), retryable, with `details.retry_after_s`.
    pub async fn take(&self, ws: WorkspaceId, kind: UploadKind) -> Result<UploadTurn, AppError> {
        self.take_as(ws, kind, None).await
    }

    /// A stream turn of workspace `ws` for person `by` ([`UploadKind::Stream`], as [`Self::take`]
    /// takes one), of whom at most [`UploadLimits::stream_turns_per_person`] are held at once.
    pub async fn take_stream(&self, ws: WorkspaceId, by: UserId) -> Result<UploadTurn, AppError> {
        let person = {
            let mut persons = self
                .persons
                .lock()
                .map_err(|_| AppError::internal("the upload turns are poisoned"))?;
            // A person's semaphore nobody holds or waits for goes, so the map stays small.
            persons.retain(|_, s| Arc::strong_count(s) > 1);
            persons
                .entry((ws, by))
                .or_insert_with(|| Arc::new(Semaphore::new(self.limits.stream_turns_per_person)))
                .clone()
        };
        self.take_as(ws, UploadKind::Stream, Some(person)).await
    }

    async fn take_as(
        &self,
        ws: WorkspaceId,
        kind: UploadKind,
        person: Option<Arc<Semaphore>>,
    ) -> Result<UploadTurn, AppError> {
        let poisoned = || AppError::internal("the upload turns are poisoned");
        let pool = {
            let mut pools = self.pools.lock().map_err(|_| poisoned())?;
            let turns = match kind {
                UploadKind::Screenshot => self.limits.screenshot_turns,
                UploadKind::PulledFile => self.limits.pulled_file_turns,
                UploadKind::Stream => self.limits.stream_turns,
            };
            pools
                .entry((ws, kind))
                .or_insert_with(|| Arc::new(Semaphore::new(turns)))
                .clone()
        };
        let global = match kind {
            UploadKind::Stream => Some(
                self.streams
                    .lock()
                    .map_err(|_| poisoned())?
                    .get_or_insert_with(|| {
                        Arc::new(Semaphore::new(self.limits.stream_global_turns))
                    })
                    .clone(),
            ),
            UploadKind::Screenshot | UploadKind::PulledFile => None,
        };
        let both = async move {
            let person = match person {
                Some(person) => Some(person.acquire_owned().await.ok()?),
                None => None,
            };
            let permit = pool.acquire_owned().await.ok()?;
            let global = match global {
                Some(global) => Some(global.acquire_owned().await.ok()?),
                None => None,
            };
            Some(UploadTurn {
                _person: person,
                _permit: permit,
                _global: global,
            })
        };
        match tokio::time::timeout(self.limits.turn_wait, both).await {
            Ok(Some(turn)) => Ok(turn),
            _ => Err(AppError {
                code: ErrorCode::UpstreamUnavailable,
                message: "every upload turn of the workspace is taken; try again later".into(),
                details: json!({
                    "reason": "upload_turns_taken",
                    "retryable": true,
                    "retry_after_s": RETRY_AFTER_S,
                }),
            }),
        }
    }

    /// Workspace `ws`'s lock for beginning an upload in parts: held while the open uploads are
    /// counted and the new one is staged, so concurrent first parts cannot pass a cap together.
    pub async fn begin(&self, ws: WorkspaceId) -> Result<OwnedMutexGuard<()>, AppError> {
        let lock = self
            .begins
            .lock()
            .map_err(|_| AppError::internal("the upload turns are poisoned"))?
            .entry(ws)
            .or_default()
            .clone();
        Ok(lock.lock_owned().await)
    }
}

//! A business's own modules ([`jt_app::ports::own_code`]): kept in files, one directory per
//! workspace ([`room`]), tried on a copy before the owner says yes, and run in a process that has
//! closed itself in ([`inside`], started by [`closed`]). ADR 0004 says why.

mod cage;
pub mod closed;
mod engine;
pub mod inside;
mod job;
mod manifest;
pub mod room;
mod rules;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::own_code::{
    Alone, Caller, Change, Code, Held, History, ModuleInfo, Moved, OwnCode, Proposal, Ran, Screen,
    Source, Status, Then,
};
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;

use closed::Closed;
use room::{For, Res, Room};

const GUIDE: &str = include_str!("guide.md");
/// How many workspaces' code runs at once on this server, and how many calls of one workspace
/// may stand in line.
const AT_ONCE: usize = 4;
const LINE: usize = 20;

/// The modules of every workspace, under one directory.
pub struct FileOwnCode {
    dir: PathBuf,
    closed: Closed,
    turns: Semaphore,
    lines: Mutex<HashMap<WorkspaceId, Arc<Line>>>,
}

/// One thing at a time in a workspace.
struct Line {
    places: Semaphore,
    turn: tokio::sync::Mutex<()>,
}

fn refuse(message: impl Into<String>) -> AppError {
    AppError::validation(message, json!({ "own_code": true }))
}
fn text(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

impl FileOwnCode {
    /// Keeps the modules in `dir`. Fails when the box does not close on this machine: then no
    /// business's code runs here.
    pub fn new(dir: PathBuf, closed: Closed) -> Result<FileOwnCode, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let check = job::Job {
            data: 0,
            modules: vec![],
            work: job::Work::Check,
        };
        closed.run(check, &[], &mut closed::nobody)?;
        Ok(FileOwnCode {
            dir,
            closed,
            turns: Semaphore::new(AT_ONCE),
            lines: Mutex::default(),
        })
    }

    /// Runs `work` in the workspace's room, alone, off the async threads.
    async fn room<T: Send + 'static>(
        &self,
        ws: WorkspaceId,
        now: OffsetDateTime,
        work: impl FnOnce(&Room) -> Res<T> + Send + 'static,
    ) -> Result<T, AppError> {
        let line = {
            let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
            let line = lines.entry(ws).or_insert_with(|| {
                Arc::new(Line {
                    places: Semaphore::new(LINE),
                    turn: tokio::sync::Mutex::default(),
                })
            });
            Arc::clone(line)
        };
        let _place = line.places.try_acquire().map_err(|_| {
            let busy = "too many calls wait for this workspace's modules";
            AppError::upstream_unavailable("own_code", busy, Some(5))
        })?;
        let _alone = line.turn.lock().await;
        let _turn = self.turns.acquire().await.map_err(|_| stopped())?;
        let (dir, closed, now) = (
            self.dir.join(ws.to_string()),
            self.closed.clone(),
            text(now),
        );
        tokio::task::spawn_blocking(move || work(&Room::open(&dir, closed, now)?))
            .await
            .map_err(|_| stopped())?
            .map_err(refuse)
    }

    /// [`FileOwnCode::room`] for what runs code on somebody's behalf.
    async fn with<T: Send + 'static>(
        &self,
        caller: &Caller,
        work: impl FnOnce(&Room, For<'_>) -> Res<T> + Send + 'static,
    ) -> Result<T, AppError> {
        let (person, ask, handle) = (
            caller.person.clone(),
            Arc::clone(&caller.ask),
            Handle::current(),
        );
        self.room(caller.workspace_id, caller.now, move |r| {
            let ask = |tool: &str, args: Value| handle.block_on(ask(tool.to_owned(), args));
            work(
                r,
                For {
                    person: &person,
                    ask: &ask,
                },
            )
        })
        .await
    }

    /// Whether the workspace has anything here; looking must not make a room for it.
    fn has(&self, ws: WorkspaceId) -> bool {
        self.dir.join(ws.to_string()).is_dir()
    }
}

fn stopped() -> AppError {
    AppError::internal("the workspace's own modules stopped")
}

#[async_trait]
impl OwnCode for FileOwnCode {
    fn guide(&self) -> &'static str {
        GUIDE
    }
    async fn held(&self, ws: WorkspaceId) -> Result<Held, AppError> {
        if !self.has(ws) {
            return Ok(Held::default());
        }
        self.room(ws, OffsetDateTime::UNIX_EPOCH, |r| {
            let live = r.live()?;
            Ok(Held {
                version: live.n,
                alerts: r.alerts()?,
                closed: r.closed()?.into_iter().collect(),
                modules: live.manifest,
            })
        })
        .await
    }
    async fn history(&self, ws: WorkspaceId) -> Result<History, AppError> {
        if !self.has(ws) {
            return Ok(History::default());
        }
        self.room(ws, OffsetDateTime::UNIX_EPOCH, |r| {
            Ok(History {
                proposals: r.proposals()?,
                versions: r.versions()?,
                faults: r.faults()?,
            })
        })
        .await
    }
    async fn source(
        &self,
        ws: WorkspaceId,
        module: &str,
        proposal: Option<i64>,
    ) -> Result<Source, AppError> {
        let module = module.to_owned();
        self.room(ws, OffsetDateTime::UNIX_EPOCH, move |r| {
            r.source(&module, proposal)
        })
        .await
    }
    async fn examine(&self, code: &Code) -> Result<ModuleInfo, AppError> {
        let _turn = self.turns.acquire().await.map_err(|_| stopped())?;
        let (closed, code) = (self.closed.clone(), code.clone());
        tokio::task::spawn_blocking(move || Room::bare(closed)?.examine(&code))
            .await
            .map_err(|_| stopped())?
            .map_err(refuse)
    }
    async fn propose(
        &self,
        caller: &Caller,
        change: Change,
        reason: &str,
        replaces: Option<i64>,
    ) -> Result<Proposal, AppError> {
        let reason = reason.to_owned();
        self.with(caller, move |r, who| {
            r.propose(change, &reason, replaces, who)
        })
        .await
    }
    async fn settle(
        &self,
        caller: &Caller,
        id: i64,
        status: Status,
        note: &str,
    ) -> Result<Proposal, AppError> {
        let note = note.to_owned();
        self.with(caller, move |r, who| {
            r.settle(id, status, &who.person.name, &note)
        })
        .await
    }
    async fn accept(
        &self,
        caller: &Caller,
        id: i64,
    ) -> Result<(Proposal, Option<Moved>), AppError> {
        self.with(caller, move |r, who| r.accept(id, who)).await
    }
    async fn withdraw(
        &self,
        caller: &Caller,
        n: i64,
        proposal: i64,
        why: &str,
    ) -> Result<(), AppError> {
        let why = why.to_owned();
        self.with(caller, move |r, who| {
            r.withdraw(n, proposal, &who.person.name, &why)
        })
        .await
    }
    async fn undo(&self, caller: &Caller, n: i64) -> Result<Moved, AppError> {
        self.with(caller, move |r, who| r.undo(n, &who.person.name))
            .await
    }
    async fn screen(
        &self,
        caller: &Caller,
        proposal: Option<i64>,
        module: &str,
        name: &str,
    ) -> Result<Screen, AppError> {
        let (module, name) = (module.to_owned(), name.to_owned());
        self.with(caller, move |r, who| {
            r.screen(proposal, &module, &name, who.person)
        })
        .await
    }
    async fn run(
        &self,
        caller: &Caller,
        proposal: Option<i64>,
        module: &str,
        name: &str,
        input: Value,
    ) -> Result<Ran, AppError> {
        let (module, name) = (module.to_owned(), name.to_owned());
        self.with(caller, move |r, who| match proposal {
            Some(id) => r.try_run(id, &module, &name, &input, who),
            None => r.run(&module, &name, &input, who),
        })
        .await
    }
    async fn follow(&self, caller: &Caller, then: &Then, input: Value) -> Result<Ran, AppError> {
        let (module, name) = (then.module.clone(), then.function.clone());
        self.with(caller, move |r, who| r.follow(&module, &name, &input, who))
            .await
    }
    async fn alone(&self, caller: &Caller, module: &str, what: Alone) -> Result<Ran, AppError> {
        let module = module.to_owned();
        self.with(caller, move |r, who| r.alone(&module, &what, who))
            .await
    }
    async fn fault(
        &self,
        caller: &Caller,
        module: &str,
        what: &str,
        error: &str,
    ) -> Result<(), AppError> {
        let (module, what, error) = (module.to_owned(), what.to_owned(), error.to_owned());
        self.with(caller, move |r, _| r.fault(&module, &what, error))
            .await
    }
    async fn watch(&self, caller: &Caller) -> Result<(), AppError> {
        self.with(caller, |r, who| r.watch(who)).await
    }
    async fn due(
        &self,
        ws: WorkspaceId,
        what: &str,
        now: OffsetDateTime,
        every: Duration,
    ) -> Result<bool, AppError> {
        let what = what.to_owned();
        self.room(ws, now, move |r| {
            let last = r.get(&what)?;
            let last = last.and_then(|l| OffsetDateTime::parse(&l, &Rfc3339).ok());
            let due = last.is_none_or(|l| now - l >= every);
            if due {
                r.set(&what, &r.now)?;
            }
            Ok(due)
        })
        .await
    }
    async fn since(
        &self,
        ws: WorkspaceId,
        module: &str,
        now: OffsetDateTime,
    ) -> Result<OffsetDateTime, AppError> {
        let key = room::since(module);
        self.room(ws, now, move |r| {
            let kept = r.get(&key)?;
            let kept = kept.and_then(|l| OffsetDateTime::parse(&l, &Rfc3339).ok());
            if kept.is_none() {
                r.set(&key, &r.now)?;
            }
            Ok(kept.unwrap_or(now))
        })
        .await
    }
    async fn workspaces(&self) -> Result<Vec<WorkspaceId>, AppError> {
        let entries = std::fs::read_dir(&self.dir);
        let entries = entries.map_err(|e| AppError::internal(e.to_string()))?;
        Ok(entries
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect())
    }
}

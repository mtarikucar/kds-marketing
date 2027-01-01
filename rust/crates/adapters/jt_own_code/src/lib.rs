//! A business's own modules ([`jt_app::ports::own_code`]): kept in files, one directory per
//! workspace ([`room`]), tried on a copy before the owner says yes, and run in a process that has
//! closed itself in (`jt_own_box`, started by [`closed`]) or, for what came from the showcase, in
//! the same box at Cloudflare ([`away`]). ADR 0004 and ADR 0006 say why.

pub mod away;
mod bad;
pub mod boxes;
pub mod closed;
mod manifest;
pub mod room;
mod rules;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::own_code::{
    Alone, Caller, Change, Code, Held, History, Left, ModuleInfo, Moved, OwnCode, PageFrom,
    Proposal, Ran, Records, Screen, Source, Status, Then, Used, Weighed,
};
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;

pub use bad::{Bad, Kind, Res};
use boxes::Boxes;
use room::{For, Room};

const GUIDE: &str = include_str!("guide.md");
/// How many workspaces' code runs at once on this server, and how many calls of one workspace
/// may stand in line.
const AT_ONCE: usize = 4;
const LINE: usize = 20;

/// The modules of every workspace, under one directory.
pub struct FileOwnCode {
    dir: PathBuf,
    boxes: Boxes,
    /// This run of the server: what an earlier one began and did not end was cut off.
    boot: String,
    turns: Arc<Semaphore>,
    lines: Mutex<HashMap<WorkspaceId, Line>>,
}

/// One thing at a time in a workspace.
#[derive(Clone)]
struct Line {
    places: Arc<Semaphore>,
    turn: Arc<tokio::sync::Mutex<()>>,
}

fn text(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

impl FileOwnCode {
    /// Keeps the modules in `dir`. Fails when the box does not close on this machine: then no
    /// business's code runs here.
    pub fn new(dir: PathBuf, boxes: Boxes) -> Result<FileOwnCode, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let check = jt_own_box::job::Job {
            data: 0,
            modules: vec![],
            work: jt_own_box::job::Work::Check,
        };
        boxes
            .run(None, check, &[], &mut closed::nobody)
            .map_err(|e| e.message)?;
        Ok(FileOwnCode {
            dir,
            boxes,
            boot: format!(
                "{}-{}",
                std::process::id(),
                OffsetDateTime::now_utc().unix_timestamp_nanos()
            ),
            turns: Arc::new(Semaphore::new(AT_ONCE)),
            lines: Mutex::default(),
        })
    }

    /// The workspace's room, for `work` that begins at `now`.
    fn door(
        &self,
        ws: WorkspaceId,
        now: OffsetDateTime,
    ) -> impl FnOnce() -> Res<Room> + Send + 'static {
        let (dir, boxes) = (self.dir.join(ws.to_string()), self.boxes.clone());
        let (now, boot) = (text(now), self.boot.clone());
        move || Room::open(&dir, boxes, now, boot)
    }

    /// Runs `work` in the workspace's room, alone, off the async threads. A person whose
    /// workspace has too much waiting is told so; the clock (`patient`) waits.
    async fn room<T: Send + 'static>(
        &self,
        ws: WorkspaceId,
        now: OffsetDateTime,
        patient: bool,
        work: impl FnOnce(&Room) -> Res<T> + Send + 'static,
    ) -> Result<T, AppError> {
        let line = {
            let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
            let line = lines.entry(ws).or_insert_with(|| Line {
                places: Arc::new(Semaphore::new(LINE)),
                turn: Arc::default(),
            });
            line.clone()
        };
        let place = if patient {
            None
        } else {
            let place = line.places.try_acquire_owned().map_err(|_| {
                let busy = "too many calls wait for this workspace's modules";
                AppError::upstream_unavailable("own_code", busy, Some(5))
            })?;
            Some(place)
        };
        let alone = line.turn.lock_owned().await;
        let turn = Arc::clone(&self.turns);
        let turn = turn.acquire_owned().await.map_err(|_| stopped())?;
        let open = self.door(ws, now);
        // They go with the work: a caller that leaves does not let the next one in beside it.
        let held = (place, alone, turn);
        off(move || {
            let _held = held;
            work(&open()?)
        })
        .await
    }

    /// [`FileOwnCode::room`] for what runs code on somebody's behalf.
    async fn with<T: Send + 'static>(
        &self,
        caller: &Caller,
        work: impl FnOnce(&Room, For<'_>) -> Res<T> + Send + 'static,
    ) -> Result<T, AppError> {
        self.on_behalf(caller, caller.person.id.is_none(), work)
            .await
    }
    async fn on_behalf<T: Send + 'static>(
        &self,
        caller: &Caller,
        patient: bool,
        work: impl FnOnce(&Room, For<'_>) -> Res<T> + Send + 'static,
    ) -> Result<T, AppError> {
        let (person, ask, handle) = (
            caller.person.clone(),
            Arc::clone(&caller.ask),
            Handle::current(),
        );
        self.room(caller.workspace_id, caller.now, patient, move |r| {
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

    /// For what only reads or marks a line in `state.sqlite`: it runs no code, so it waits for
    /// none. `None` for a workspace that has nothing here; looking makes no room for it.
    async fn look<T: Send + 'static>(
        &self,
        ws: WorkspaceId,
        now: OffsetDateTime,
        work: impl FnOnce(&Room) -> Res<T> + Send + 'static,
    ) -> Result<Option<T>, AppError> {
        if !self.dir.join(ws.to_string()).is_dir() {
            return Ok(None);
        }
        let open = self.door(ws, now);
        off(move || work(&open()?)).await.map(Some)
    }
}

/// Runs what blocks beside the async threads.
async fn off<T: Send + 'static>(
    work: impl FnOnce() -> Res<T> + Send + 'static,
) -> Result<T, AppError> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|_| stopped())?.map_err(AppError::from)
}

fn stopped() -> AppError {
    AppError::internal("the workspace's own modules stopped")
}

const EPOCH: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

#[async_trait]
impl OwnCode for FileOwnCode {
    fn guide(&self) -> &'static str {
        GUIDE
    }
    async fn held(&self, ws: WorkspaceId) -> Result<Held, AppError> {
        let held = self.look(ws, EPOCH, Room::held).await?;
        Ok(held.unwrap_or_default())
    }
    async fn history(&self, ws: WorkspaceId) -> Result<History, AppError> {
        let history = self.look(ws, EPOCH, |r| {
            Ok(History {
                proposals: r.proposals()?,
                versions: r.versions()?,
                faults: r.faults()?,
            })
        });
        Ok(history.await?.unwrap_or_default())
    }
    async fn source(
        &self,
        ws: WorkspaceId,
        module: &str,
        proposal: Option<i64>,
    ) -> Result<Source, AppError> {
        let module = module.to_owned();
        let source = self.look(ws, EPOCH, move |r| r.source(&module, proposal));
        let none = || Bad::new(Kind::Missing, "This business has no module of its own").into();
        source.await?.ok_or_else(none)
    }
    async fn examine(&self, code: &Code) -> Result<ModuleInfo, AppError> {
        let turn = Arc::clone(&self.turns);
        let turn = turn.acquire_owned().await.map_err(|_| stopped())?;
        let (boxes, code) = (self.boxes.clone(), code.clone());
        off(move || {
            let _turn = turn;
            Room::bare(boxes)?.examine(&code)
        })
        .await
    }
    async fn weigh(&self, code: &Code) -> Result<Weighed, AppError> {
        let turn = Arc::clone(&self.turns);
        let turn = turn.acquire_owned().await.map_err(|_| stopped())?;
        let (boxes, code) = (self.boxes.clone(), code.clone());
        off(move || {
            let _turn = turn;
            Room::bare(boxes)?.weigh(&code)
        })
        .await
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
        offer: &str,
        why: &str,
    ) -> Result<Option<Moved>, AppError> {
        if !self.dir.join(caller.workspace_id.to_string()).is_dir() {
            return Ok(None);
        }
        let (offer, why) = (offer.to_owned(), why.to_owned());
        self.on_behalf(caller, true, move |r, who| {
            r.withdraw(&offer, &who.person.name, &why)
        })
        .await
    }
    async fn with_records(&self, ws: WorkspaceId) -> Result<Vec<String>, AppError> {
        Ok(self
            .look(ws, EPOCH, Room::with_records)
            .await?
            .unwrap_or_default())
    }
    async fn records(
        &self,
        ws: WorkspaceId,
        offer: &str,
        from: Option<PageFrom>,
    ) -> Result<Records, AppError> {
        let offer = offer.to_owned();
        let page = move |r: &Room| r.records_page(&offer, from.as_ref());
        let page = self.look(ws, EPOCH, page).await?;
        page.ok_or_else(|| room::no_records().into())
    }
    async fn erase(
        &self,
        caller: &Caller,
        offer: &str,
        why: &str,
    ) -> Result<Option<Moved>, AppError> {
        let (offer, why) = (offer.to_owned(), why.to_owned());
        self.on_behalf(caller, true, move |r, who| {
            r.erase(&offer, &who.person.name, &why)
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
    async fn follow(
        &self,
        caller: &Caller,
        then: &Then,
        input: Value,
        most: usize,
    ) -> Result<Ran, AppError> {
        let (module, name) = (then.module.clone(), then.function.clone());
        // What was done in Jeeta must reach the module, however many wait.
        self.on_behalf(caller, true, move |r, who| {
            r.follow(&module, &name, &input, most, who)
        })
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
        let kept = self.look(caller.workspace_id, caller.now, move |r| {
            r.fault(&module, &what, &error)
        });
        kept.await.map(drop)
    }
    async fn watch(&self, caller: &Caller, module: &str) -> Result<(), AppError> {
        let module = module.to_owned();
        self.with(caller, move |r, who| r.watch(&module, who)).await
    }
    async fn due(
        &self,
        ws: WorkspaceId,
        what: &str,
        now: OffsetDateTime,
        every: Duration,
    ) -> Result<bool, AppError> {
        let what = what.to_owned();
        let due = self.look(ws, now, move |r| {
            let last = r.get(&what)?;
            let last = last.and_then(|l| OffsetDateTime::parse(&l, &Rfc3339).ok());
            let due = last.is_none_or(|l| now - l >= every);
            if due {
                r.set(&what, &r.now)?;
            }
            Ok(due)
        });
        Ok(due.await?.unwrap_or(false))
    }
    async fn began(&self, ws: WorkspaceId, write: i64) -> Result<(), AppError> {
        let done = self.look(ws, EPOCH, move |r| r.began(write));
        done.await.map(drop)
    }
    async fn ended(&self, ws: WorkspaceId, write: i64) -> Result<(), AppError> {
        let done = self.look(ws, EPOCH, move |r| r.ended(write));
        done.await.map(drop)
    }
    async fn left(&self, ws: WorkspaceId, now: OffsetDateTime) -> Result<Left, AppError> {
        let left = self.look(ws, now, Room::left).await?;
        Ok(left.unwrap_or_default())
    }
    async fn moved(&self, ws: WorkspaceId, n: i64) -> Result<(), AppError> {
        let done = self.look(ws, EPOCH, move |r| r.moved(n));
        done.await.map(drop)
    }
    async fn rests(
        &self,
        ws: WorkspaceId,
        module: &str,
        now: OffsetDateTime,
    ) -> Result<bool, AppError> {
        let module = module.to_owned();
        let rests = self.look(ws, now, move |r| r.rests(&module)).await?;
        Ok(rests.unwrap_or(false))
    }
    async fn used(&self, since: OffsetDateTime) -> Result<Vec<Used>, AppError> {
        let day = since.to_offset(time::UtcOffset::UTC).date().to_string();
        let mut all = Vec::new();
        for ws in self.workspaces().await? {
            let day = day.clone();
            // One workspace that cannot be read does not hide the others.
            let used = self.look(ws, EPOCH, move |r| r.used(&day)).await;
            let used = used.unwrap_or_else(|e| {
                tracing::warn!(error = %e, "how much a workspace's modules ran was not read");
                None
            });
            for u in used.into_iter().flatten() {
                all.push(Used {
                    workspace_id: ws,
                    offer: u.offer,
                    version: Some(u.version).filter(|n| *n > 0),
                    day: u.day,
                    runs: u.runs,
                    ms: u.ms,
                });
            }
        }
        Ok(all)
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

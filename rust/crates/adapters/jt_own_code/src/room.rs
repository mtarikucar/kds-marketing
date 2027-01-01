//! One workspace's own modules on disk: what they are and were (`state.sqlite`), what they keep
//! (`data.sqlite`; `from-<offer>.sqlite` for one that came from another business), that from
//! before the last changes (`kept/`), and a copy for each change that waits (`try-*.sqlite`).
//!
//! `state.sqlite` is ours and never leaves this process. The others are written by a business's
//! code, so they are only moved here, as bytes; opening one is the closed box's work
//! ([`crate::boxes`]). Everything is synchronous and runs with the workspace to itself (`lib.rs`).

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jt_app::ports::own_code::{
    AT, Alert, Alone, Change, Code, Fault, FunctionInfo, Held, JeetaWrite, Left, ModuleInfo, Moved,
    OWN, Origin, PageFrom, Person, Proposal, Ran, Reach, Records, Report, Screen, ScreenName,
    Source, Status, TrialStep, Version, WRITES, Weighed,
};
use jt_app::usecases::own_code::{PRESSED, reach};
use jt_own_box::Module;
use jt_own_box::job::{self, Job, Prepared, Tested, Work};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use time::format_description::well_known::Rfc3339;

use crate::bad::{Bad, Kind, Res};
use crate::boxes::Boxes;
use crate::closed::nobody;
use crate::{manifest, rules};

const STATE: &str = "
create table if not exists versions(n integer primary key, at text not null, by text not null, title text not null, reason text not null, back integer not null, modules text not null, manifest text not null);
create table if not exists proposals(id integer primary key autoincrement, at text not null, by text not null, module text not null, title text not null, reason text not null, closes integer not null, origin text, payload text not null, report text not null, status text not null, decided_at text, decided_by text, note text);
create table if not exists faults(module text not null, what text not null, error text not null, times integer not null, at text not null, primary key(module, what));
create table if not exists writes(id integer primary key autoincrement, boot text not null, begun integer not null default 0, what text not null);
create table if not exists used(day text not null, offer text not null, version integer not null, runs integer not null, ms integer not null, primary key(day, offer, version));
create table if not exists kv(key text primary key, value text not null);";
/// The records the business's own modules share.
const DATA: &str = "data.sqlite";
/// Where a change stands until Jeeta's own list of modules has followed it.
const MOVING: &str = "moving";
/// How many versions stay, and how many of them with the records from before them.
const VERSIONS: i64 = 20;
const KEPT: i64 = 3;
/// How many decided or failed proposals stay, and how many may wait at once.
const PROPOSALS: i64 = 50;
use jt_app::ports::own_code::WAITING;
const MAX_MODULES: usize = 30;
/// The longest a module's code or its tests may be, and all modules of a workspace together.
const MAX_CODE: usize = 200_000;
const MAX_ALL: usize = 2_000_000;
/// How many alerts one module may keep standing.
const MAX_ALERTS: usize = 50;
/// How long all that is asked of the box in one visit to a room may take.
const VISIT: Duration = Duration::from_secs(120);
/// The most a module from another business runs in one day here, and for how long.
const DAY_RUNS: i64 = 20_000;
const DAY_TIME: Duration = Duration::from_secs(3_600);
/// What is said then.
const RESTS: &str = jt_app::ports::own_code::RESTS;
/// How long is kept how much it ran.
const USED: time::Duration = time::Duration::days(62);
/// How long what went wrong once is told.
const OLD: time::Duration = time::Duration::WEEK;
/// After this long whoever made a change is not still telling Jeeta's list of it.
const FOLLOWED: time::Duration = time::Duration::MINUTE;

fn broken(e: impl std::fmt::Display) -> Bad {
    Bad::new(Kind::Broken, e.to_string())
}
fn sql<T>(r: rusqlite::Result<T>) -> Res<T> {
    r.map_err(broken)
}
fn file<T>(r: std::io::Result<T>) -> Res<T> {
    r.map_err(broken)
}
fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Res<T> {
    serde_json::from_str(text).map_err(broken)
}
fn told<T: serde::de::DeserializeOwned>(out: Value) -> Res<T> {
    serde_json::from_value(out)
        .map_err(|e| format!("The code gave an unexpected answer: {e}").into())
}
fn boxed(modules: &[Code]) -> Vec<Module> {
    let of = |m: &Code| Module {
        key: m.key.clone(),
        code: m.code.clone(),
        tests: m.tests.clone(),
    };
    modules.iter().map(of).collect()
}
fn missing(what: impl Into<String>) -> Bad {
    Bad::new(Kind::Missing, what)
}
fn clash(what: impl Into<String>) -> Bad {
    Bad::new(Kind::Clash, what)
}

/// The modules of one moment: their code and what they say of themselves.
#[derive(Clone, Debug, Default)]
pub struct Set {
    /// The version; 0 before the first.
    pub n: i64,
    pub modules: Vec<Code>,
    pub manifest: Vec<ModuleInfo>,
    /// Whose box they run in ([`Code::apart`]), also when no module is left in it. Set for a set
    /// that runs ([`Set::beside`]), never for a whole version.
    apart: Option<String>,
}

impl Set {
    pub fn info(&self, key: &str) -> Res<&ModuleInfo> {
        let found = self.manifest.iter().find(|m| m.key == key);
        found.ok_or_else(|| missing(format!("No such module: {key}")))
    }
    /// The version of the offer that runs here, also when it was changed here; 0 when unknown.
    fn version(&self) -> i64 {
        self.modules.iter().find_map(base).unwrap_or(0)
    }
    fn code(&self, key: &str) -> Option<&Code> {
        self.modules.iter().find(|m| m.key == key)
    }
    /// The modules that share a box and their records with those of `apart` ([`Code::apart`]).
    fn beside(&self, apart: Option<&str>) -> Set {
        let here = |key: &str| self.code(key).is_some_and(|m| m.apart.as_deref() == apart);
        let modules = self.modules.iter().filter(|m| here(&m.key));
        let manifest = self.manifest.iter().filter(|m| here(&m.key));
        Set {
            n: self.n,
            modules: modules.cloned().collect(),
            manifest: manifest.cloned().collect(),
            apart: apart.map(str::to_owned),
        }
    }
    /// This version without what `offer` brought.
    fn without(&self, offer: &str) -> Set {
        let ours = |key: &str| {
            self.code(key)
                .is_some_and(|m| m.apart.as_deref() == Some(offer))
        };
        let modules = self.modules.iter().filter(|m| !ours(&m.key));
        let manifest = self.manifest.iter().filter(|m| !ours(&m.key));
        Set {
            n: self.n,
            modules: modules.cloned().collect(),
            manifest: manifest.cloned().collect(),
            apart: None,
        }
    }
    /// What runs when `key` does: the modules in its box, and the file of their records.
    fn around(&self, key: &str) -> Res<(Set, String)> {
        self.info(key)?;
        let apart = self.code(key).and_then(|m| m.apart.as_deref());
        Ok((self.beside(apart), records(apart)))
    }
}

/// The version of the offer that `m` is or was made from.
fn base(m: &Code) -> Option<i64> {
    m.base.or(m.from.as_ref().map(|o| o.version))
}

/// The name of the box `offer` runs in for the business of `dir`; it says nothing of either.
fn place(dir: &Path, offer: &str) -> String {
    let ws = dir.file_name().unwrap_or_default().to_string_lossy();
    let hash = Sha256::digest(format!("{ws}/{offer}"));
    hash.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The file of what the modules of `apart` keep. It stays when the module closes, for the same
/// offer only: another one under the same name finds nothing.
fn records(apart: Option<&str>) -> String {
    apart.map_or_else(|| DATA.into(), |offer| format!("from-{offer}.sqlite"))
}

/// What a proposal brings, as it is kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Payload {
    change: Change,
    /// What the new code says of itself; `None` when the module closes or the trial failed.
    info: Option<ModuleInfo>,
    /// The module as it was when the change was written: a yes holds only while it still is.
    old: Option<Code>,
}

#[derive(Serialize, Deserialize)]
struct Moving {
    boot: String,
    at: String,
    moved: Moved,
}

/// What a trial left behind.
struct Tried {
    report: Report,
    set: Set,
}

/// How the running code reads Jeeta: the tool and its arguments.
pub type Asking<'a> = &'a dyn Fn(&str, Value) -> Result<Value, String>;

/// For whom something runs.
#[derive(Clone, Copy)]
pub struct For<'a> {
    pub person: &'a Person,
    pub ask: Asking<'a>,
}

/// How much one version of an offer ran on one day; `version` 0: nobody knows which.
#[derive(Clone, Debug)]
pub struct Use {
    pub day: String,
    pub offer: String,
    pub version: i64,
    pub runs: i64,
    pub ms: i64,
}

pub struct Room {
    dir: PathBuf,
    state: Connection,
    boxes: Boxes,
    pub now: String,
    /// This run of the server.
    boot: String,
    begun: Instant,
}

impl Room {
    pub fn open(dir: &Path, boxes: Boxes, now: String, boot: String) -> Res<Room> {
        file(std::fs::create_dir_all(dir.join("kept")))?;
        let state = sql(Connection::open(dir.join("state.sqlite")))?;
        sql(state.execute_batch(STATE))?;
        Ok(Room {
            dir: dir.to_owned(),
            state,
            boxes,
            now,
            boot,
            begun: Instant::now(),
        })
    }

    /// A room of nobody, that keeps nothing: only for [`Room::examine`].
    pub fn bare(boxes: Boxes) -> Res<Room> {
        let state = sql(Connection::open_in_memory())?;
        sql(state.execute_batch(STATE))?;
        Ok(Room {
            dir: PathBuf::new(),
            state,
            boxes,
            now: "2026-01-01T09:00:00Z".into(),
            boot: String::new(),
            begun: Instant::now(),
        })
    }

    /// Hands the box of `set` one job over `data`.
    fn hand(
        &self,
        set: &Set,
        job: Job,
        data: &[u8],
        answer: crate::closed::Answer<'_>,
    ) -> crate::closed::Out {
        if self.begun.elapsed() > VISIT {
            return Err("All of it together took too long and was stopped".into());
        }
        let place = match set.apart.as_deref() {
            Some(offer) if !self.stays(set, offer)? => Some(place(&self.dir, offer)),
            _ => None,
        };
        self.boxes.run(place.as_deref(), job, data, answer)
    }

    /// Whether the records of `offer` may not leave this server: a module of `set` keeps some of
    /// people's health, or a version before it did.
    fn stays(&self, set: &Set, offer: &str) -> Result<bool, String> {
        let kept = self.get(&stays_of(offer)).map_err(|e| e.to_string())?;
        Ok(kept.is_some() || set.modules.iter().any(|m| m.stays))
    }

    /// `work` of what runs live from `set`, counted when that came from another business. Trials
    /// are not counted.
    fn counted<T>(&self, set: &Set, work: impl FnOnce() -> Res<T>) -> Res<T> {
        let Some(offer) = set.apart.as_deref() else {
            return work();
        };
        let begun = Instant::now();
        let out = work();
        self.count(offer, set.version(), begun.elapsed())?;
        out
    }

    fn day(&self) -> &str {
        self.now.get(..10).unwrap_or_default()
    }
    /// Whether what `set` runs from another business ran as much as it may today.
    fn spent(&self, set: &Set) -> Res<bool> {
        let Some(offer) = set.apart.as_deref() else {
            return Ok(false);
        };
        let one = "select ifnull(sum(runs),0),ifnull(sum(ms),0) from used where day=? and offer=?";
        let (runs, ms): (i64, i64) = sql(self
            .state
            .query_row(one, [self.day(), offer], |r| Ok((r.get(0)?, r.get(1)?))))?;
        Ok(runs >= DAY_RUNS || u128::try_from(ms).unwrap_or(0) >= DAY_TIME.as_millis())
    }
    pub fn rests(&self, module: &str) -> Res<bool> {
        self.spent(&self.live()?.around(module)?.0)
    }
    fn within_day(&self, set: &Set) -> Res<()> {
        if self.spent(set)? {
            return Err(clash(RESTS));
        }
        Ok(())
    }
    fn count(&self, offer: &str, version: i64, took: Duration) -> Res<()> {
        let ms = i64::try_from(took.as_millis()).unwrap_or(i64::MAX);
        let add = "insert into used values(?1,?2,?3,1,?4) on conflict(day,offer,version) do update set runs=runs+1, ms=ms+?4";
        let new = sql(self
            .state
            .execute(add, params![self.day(), offer, version, ms]));
        new.map(drop)
    }
    /// How much each version of an offer ran on each day since `day`.
    pub fn used(&self, day: &str) -> Res<Vec<Use>> {
        let text = "select day,offer,version,runs,ms from used where day>=? order by day";
        let mut statement = sql(self.state.prepare(text))?;
        let rows = sql(statement.query_map([day], |r| {
            Ok(Use {
                day: r.get(0)?,
                offer: r.get(1)?,
                version: r.get(2)?,
                runs: r.get(3)?,
                ms: r.get(4)?,
            })
        }))?;
        sql(rows.collect())
    }

    /// Everything `work` writes in `state.sqlite`, or nothing of it.
    fn whole<T>(&self, work: impl FnOnce() -> Res<T>) -> Res<T> {
        sql(self.state.execute_batch("begin immediate"))?;
        let out = work();
        let end = if out.is_ok() { "commit" } else { "rollback" };
        sql(self.state.execute_batch(end))?;
        out
    }

    // ---- files ----

    /// The records kept under `name`; empty before anything was written.
    fn load(&self, name: &str) -> Res<Vec<u8>> {
        match std::fs::read(self.dir.join(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            read => file(read),
        }
    }
    /// Whole or not at all: a power cut leaves the old records.
    fn save(&self, name: &str, data: &[u8]) -> Res<()> {
        let (to, new) = (self.dir.join(name), self.dir.join("writing.tmp"));
        let write = || {
            let mut f = std::fs::File::create(&new)?;
            f.write_all(data)?;
            f.sync_all()?;
            std::fs::rename(&new, &to)
        };
        file(write())
    }
    fn forget(&self, name: &str) {
        let _ = std::fs::remove_file(self.dir.join(name));
    }
    /// The copies on which proposal `id` was tried.
    fn forget_copies(&self, id: i64) {
        let (ours, files) = (format!("try-{id}-"), std::fs::read_dir(&self.dir));
        for f in files.into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with(&ours) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }

    // ---- small stores ----

    pub fn get(&self, key: &str) -> Res<Option<String>> {
        let one = "select value from kv where key=?";
        sql(self.state.query_row(one, [key], |r| r.get(0)).optional())
    }
    pub fn set(&self, key: &str, value: &str) -> Res<()> {
        let put = "insert or replace into kv values(?,?)";
        sql(self.state.execute(put, [key, value])).map(drop)
    }
    fn rows<T>(
        &self,
        text: &str,
        read: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    ) -> Res<Vec<T>> {
        let mut statement = sql(self.state.prepare(text))?;
        let rows = sql(statement.query_map([], read))?;
        sql(rows.collect())
    }

    /// Keeps how something a module does went: its last error and how often in a row, until it
    /// goes well again.
    fn went<T>(&self, module: &str, what: &str, out: Res<T>) -> Res<T> {
        match &out {
            Ok(_) => sql(self.state.execute(
                "delete from faults where module=? and what=?",
                [module, what],
            ))?,
            Err(e) => sql(self.state.execute(
                "insert into faults values(?1,?2,?3,1,?4) on conflict(module,what) do update set error=?3, times=times+1, at=?4",
                params![module, what, short(&e.message, 1_000), self.now],
            ))?,
        };
        out
    }
    pub fn fault(&self, module: &str, what: &str, error: &str) -> Res<()> {
        let _ = self.went::<()>(module, what, Err(error.into()));
        Ok(())
    }
    pub fn faults(&self) -> Res<Vec<Fault>> {
        self.rows(
            "select module,what,error,times,at from faults order by at desc limit 50",
            |r| {
                Ok(Fault {
                    module: r.get(0)?,
                    what: r.get(1)?,
                    error: r.get(2)?,
                    times: r.get(3)?,
                    at: r.get(4)?,
                })
            },
        )
    }

    // ---- what was asked of Jeeta and is not done yet ----

    /// Keeps `data` in `file` and what the run that wrote it asks for, together.
    fn keep(&self, file: &str, data: Option<&[u8]>, writes: &mut [JeetaWrite]) -> Res<()> {
        if writes.is_empty() {
            return data.map_or(Ok(()), |d| self.save(file, d));
        }
        self.whole(|| {
            for w in writes {
                let put = "insert into writes(boot,what) values(?,?)";
                sql(self.state.execute(put, [&self.boot, &json!(w).to_string()]))?;
                w.id = self.state.last_insert_rowid();
            }
            data.map_or(Ok(()), |d| self.save(file, d))
        })
    }
    pub fn began(&self, id: i64) -> Res<()> {
        let mark = "update writes set begun=1 where id=?";
        sql(self.state.execute(mark, [id])).map(drop)
    }
    pub fn ended(&self, id: i64) -> Res<()> {
        sql(self.state.execute("delete from writes where id=?", [id])).map(drop)
    }
    /// What an earlier run of the server did not end.
    pub fn left(&self) -> Res<Left> {
        if let Ok(now) = time::OffsetDateTime::parse(&self.now, &Rfc3339) {
            // One that still goes wrong is written again each time.
            let old = (now - OLD).format(&Rfc3339).map_err(broken)?;
            sql(self.state.execute("delete from faults where at<?", [old]))?;
            let old = (now - USED).date().to_string();
            sql(self.state.execute("delete from used where day<?", [old]))?;
        }
        let mut writes = Vec::new();
        for (id, boot, begun, what) in self.rows(
            "select id,boot,begun,what from writes order by id limit 50",
            |r| {
                let (boot, what): (String, String) = (r.get(1)?, r.get(3)?);
                Ok((r.get(0)?, boot, r.get(2)?, what))
            },
        )? {
            if boot != self.boot {
                writes.push((
                    JeetaWrite {
                        id,
                        ..parse(&what)?
                    },
                    begun,
                ));
            }
        }
        let moving = self.get(MOVING)?.map(|m| parse::<Moving>(&m)).transpose()?;
        let moved = moving.filter(|m| m.boot != self.boot || self.after(&m.at) > FOLLOWED);
        Ok(Left {
            moved: moved.map(|m| m.moved),
            writes,
        })
    }
    /// How long after `at` it is now.
    fn after(&self, at: &str) -> time::Duration {
        let read = |t: &str| time::OffsetDateTime::parse(t, &Rfc3339);
        match (read(&self.now), read(at)) {
            (Ok(now), Ok(at)) => now - at,
            _ => time::Duration::MAX,
        }
    }
    pub fn moved(&self, n: i64) -> Res<()> {
        let moving = self.get(MOVING)?.map(|m| parse::<Moving>(&m)).transpose()?;
        if moving.is_some_and(|m| m.moved.n == n) {
            sql(self.state.execute("delete from kv where key=?", [MOVING]))?;
        }
        Ok(())
    }

    // ---- versions ----

    pub fn held(&self) -> Res<Held> {
        let (version, modules) = self.shown()?;
        Ok(Held {
            version,
            alerts: self.alerts(&modules)?,
            closed: self.closed()?.into_iter().collect(),
            modules,
        })
    }
    /// The version that runs and what its modules say of themselves, without their code.
    fn shown(&self) -> Res<(i64, Vec<ModuleInfo>)> {
        let last = "select n,manifest from versions order by n desc limit 1";
        let last = self
            .state
            .query_row(last, [], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)));
        match sql(last.optional())? {
            Some((n, manifest)) => Ok((n, parse(&manifest)?)),
            None => Ok((0, vec![])),
        }
    }

    pub fn live(&self) -> Res<Set> {
        self.version(None).map(|v| v.unwrap_or_default().0)
    }
    /// Version `n`, or the one that runs, with the one undoing it leads to.
    fn version(&self, n: Option<i64>) -> Res<Option<(Set, i64)>> {
        let found = sql(self
            .state
            .query_row(
                "select n,modules,manifest,back from versions where n=ifnull(?,(select max(n) from versions))",
                [n],
                |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get(3)?)),
            )
            .optional())?;
        found
            .map(|(n, modules, manifest, back)| {
                let (modules, manifest) = (parse(&modules)?, parse(&manifest)?);
                Ok((
                    Set {
                        n,
                        modules,
                        manifest,
                        apart: None,
                    },
                    back,
                ))
            })
            .transpose()
    }
    pub fn versions(&self) -> Res<Vec<Version>> {
        self.rows(
            "select n,at,by,title,reason from versions order by n desc",
            |r| {
                Ok(Version {
                    n: r.get(0)?,
                    at: r.get(1)?,
                    by: r.get(2)?,
                    title: r.get(3)?,
                    reason: r.get(4)?,
                })
            },
        )
    }

    // ---- proposals ----

    pub fn proposals(&self) -> Res<Vec<Proposal>> {
        self.found("true")
    }
    fn found(&self, filter: &str) -> Res<Vec<Proposal>> {
        let text = format!(
            "select id,at,by,module,title,reason,closes,origin,report,status,decided_at,decided_by,note from proposals where {filter} order by id desc"
        );
        self.rows(&text, |r| {
            let text = |i| r.get::<_, String>(i);
            Ok((
                Proposal {
                    id: r.get(0)?,
                    at: text(1)?,
                    by: text(2)?,
                    module: text(3)?,
                    closes: r.get(6)?,
                    from: None,
                    title: text(4)?,
                    reason: text(5)?,
                    report: Report::default(),
                    status: Status::Failed,
                    decided_at: r.get(10)?,
                    decided_by: r.get(11)?,
                    note: r.get(12)?,
                },
                (r.get::<_, Option<String>>(7)?, text(8)?, text(9)?),
            ))
        })?
        .into_iter()
        .map(|(mut p, (origin, report, status))| {
            p.from = origin.map(|o| parse::<Origin>(&o)).transpose()?;
            (p.report, p.status) = (parse(&report)?, told(json!(status))?);
            Ok(p)
        })
        .collect()
    }
    fn proposal(&self, id: i64) -> Res<Proposal> {
        let found = self.found(&format!("id={id}"))?.pop();
        found.ok_or_else(|| missing(format!("No such proposal: {id}")))
    }
    fn payload(&self, id: i64) -> Res<Payload> {
        let one = "select payload from proposals where id=?";
        let found = sql(self
            .state
            .query_row(one, [id], |r| r.get::<_, String>(0))
            .optional())?;
        parse(&found.ok_or_else(|| missing(format!("No such proposal: {id}")))?)
    }
    fn waiting(&self, id: i64) -> Res<Proposal> {
        let found = self.proposal(id)?;
        if found.status == Status::Waiting {
            Ok(found)
        } else {
            Err(clash("This proposal is already settled"))
        }
    }
    /// Ends a waiting proposal.
    pub fn settle(&self, id: i64, status: Status, by: &str, note: &str) -> Res<Proposal> {
        self.waiting(id)?;
        self.mark(id, status, by, note, None)
    }
    fn mark(
        &self,
        id: i64,
        status: Status,
        by: &str,
        note: &str,
        report: Option<&Report>,
    ) -> Res<Proposal> {
        let status = json!(status);
        sql(self.state.execute(
            "update proposals set status=?, decided_at=?, decided_by=?, note=?, report=ifnull(?,report) where id=?",
            params![status.as_str(), self.now, by, note, report.map(|r| json!(r).to_string()), id],
        ))?;
        self.forget_copies(id);
        self.proposal(id)
    }

    /// Tries a change and, when it holds, puts it before the owner.
    pub fn propose(
        &self,
        change: Change,
        reason: &str,
        replaces: Option<i64>,
        who: For<'_>,
    ) -> Res<Proposal> {
        manifest::key_ok(&change.key)?;
        if let Some(from) = &change.from {
            manifest::offer_ok(&from.offer)?;
        }
        let waiting = self.found("status='waiting'")?;
        if let Some(id) = replaces {
            self.waiting(id)?;
        } else if waiting.len() >= WAITING {
            return Err(clash(format!(
                "{WAITING} proposals wait for the owner's decision; let those be settled first or take one back"
            )));
        }
        let live = self.live()?;
        let old = live.code(&change.key).cloned();
        if let (Some(new), Some(old)) = (&change.from, &old)
            && old.from.as_ref().map(|o| &o.offer) != Some(&new.offer)
        {
            return Err(clash(format!(
                "There is another module with this name: {}; close that one first",
                change.key
            )));
        }
        let verb = match (&change.code, &old) {
            (None, _) => "Close",
            (_, Some(_)) => "Change",
            _ => "Add",
        };
        let tried = self.attempt(&live, &change, who)?;
        let ok = tried.report.ok;
        let info = tried.set.info(&change.key).ok().filter(|_| ok).cloned();
        let payload = Payload { info, change, old };
        let status = if ok { Status::Waiting } else { Status::Failed };
        sql(self.state.execute(
            "insert into proposals(at,by,module,title,reason,closes,origin,payload,report,status) values(?,?,?,?,?,?,?,?,?,?)",
            params![
                self.now,
                who.person.name,
                payload.change.key,
                format!("{verb} {}", tried.report.title),
                reason,
                payload.change.code.is_none(),
                payload.change.from.as_ref().map(|o| json!(o).to_string()),
                json!(payload).to_string(),
                json!(tried.report).to_string(),
                json!(status).as_str()
            ],
        ))?;
        let id = self.state.last_insert_rowid();
        if ok && let Some(old) = replaces {
            let why = format!("Replaced by a corrected one: {id}");
            self.mark(old, Status::TakenBack, &who.person.name, &why, None)?;
        }
        sql(self.state.execute(
            "delete from proposals where status<>'waiting' and id<=?-?",
            [id, PROPOSALS],
        ))?;
        self.proposal(id)
    }

    pub fn source(&self, key: &str, proposal: Option<i64>) -> Res<Source> {
        if let Some(id) = proposal {
            let change = self.payload(id)?.change;
            return Ok(Source {
                module: change.key,
                code: change.code,
                tests: change.tests,
                apart: change.from.as_ref().map(|o| o.offer.clone()),
                base: change.from.as_ref().map(|o| o.version),
                from: change.from,
                version: None,
                proposal,
            });
        }
        let live = self.live()?;
        let m = live.code(key);
        let m = m.ok_or_else(|| missing(format!("No such module: {key}")))?;
        Ok(Source {
            module: key.into(),
            code: Some(m.code.clone()),
            tests: m.tests.clone(),
            from: m.from.clone(),
            apart: m.apart.clone(),
            base: base(m),
            version: Some(live.n),
            proposal: None,
        })
    }

    // ---- running ----

    /// One operation of the runner over `data`; what it wrote replaces `data` with `keep`.
    fn operate(
        &self,
        set: &Set,
        data: &mut Vec<u8>,
        (op, args): (&str, Value),
        keep: bool,
        ask: Asking<'_>,
    ) -> Res<Value> {
        let job = Job {
            data: 0,
            modules: boxed(&set.modules),
            work: Work::Op {
                op: op.into(),
                args,
                keep,
            },
        };
        let mut answer = |module: &str, tool: &str, args: Value| {
            // The owner approved the tools a module names, and saw them by its name.
            names(set, module, tool)?;
            if reach(tool) != Some(Reach::Read) {
                return Err(format!("{tool} is not a reading tool"));
            }
            ask(tool, args)
        };
        let (out, changed) = self.hand(set, job, data, &mut answer)?;
        if let Some(new) = changed.filter(|_| keep) {
            *data = new;
        }
        Ok(out)
    }

    /// An operation of `module` over the live records, kept with `keep`, that may ask for `most`
    /// things.
    fn live_run(
        &self,
        live: &Set,
        module: &str,
        op: (&str, Value),
        keep: bool,
        most: usize,
        who: For<'_>,
    ) -> Res<Ran> {
        let (set, file) = live.around(module)?;
        let mut data = self.load(&file)?;
        let before = data.clone();
        let out = self.counted(&set, || self.operate(&set, &mut data, op, keep, who.ask));
        let mut ran: Ran = told(out?)?;
        asked(&set, &ran, most)?;
        self.keep(&file, (data != before).then_some(&data), &mut ran.writes)?;
        Ok(ran)
    }

    fn call(&self, module: &str, f: &str, input: &Value, person: &Person) -> (&'static str, Value) {
        let args =
            json!({"module": module, "fn": f, "input": input, "person": person, "now": self.now});
        ("call", args)
    }

    /// Runs a function a person or an agent may call.
    pub fn run(&self, module: &str, name: &str, input: &Value, who: For<'_>) -> Res<Ran> {
        let live = self.live()?;
        let f = admit(&live, module, name, input, who.person)?;
        self.within_day(&live.around(module)?.0)?;
        let op = self.call(module, name, input, who.person);
        let out = self.live_run(&live, module, op, f.write, WRITES, who);
        self.went(module, name, out)
    }

    /// Tells a module's own function how something it asked of Jeeta went.
    pub fn follow(
        &self,
        module: &str,
        name: &str,
        input: &Value,
        most: usize,
        who: For<'_>,
    ) -> Res<Ran> {
        let live = self.live()?;
        let there = || {
            let f = live.info(module)?.function(name);
            f.ok_or_else(|| missing(format!("No such action: {module}.{name}")))
        };
        let out = there().and_then(|f| {
            let op = self.call(module, name, input, who.person);
            self.live_run(&live, module, op, f.write, most, who)
        });
        self.went(module, name, out)
    }

    /// Something a module does with nobody there.
    pub fn alone(&self, module: &str, what: &Alone, who: For<'_>) -> Res<Ran> {
        let live = self.live()?;
        let info = live.info(module)?;
        let there = match what {
            Alone::Does(name) => info.does.iter().any(|d| d.name == *name),
            Alone::On(kind, _) => info.on.contains(kind),
        };
        if !there {
            return Ok(Ran::default());
        }
        self.within_day(&live.around(module)?.0)?;
        let (name, op) = match what {
            Alone::Does(name) => (name, self.does(module, name, who.person)),
            Alone::On(kind, data) => (
                kind,
                (
                    "event",
                    json!({"module": module, "event": kind, "data": data, "person": who.person, "now": self.now}),
                ),
            ),
        };
        let out = self.live_run(&live, module, op, true, WRITES, who);
        self.went(module, name, out)
    }
    fn does(&self, module: &str, name: &str, person: &Person) -> (&'static str, Value) {
        let args = json!({"module": module, "name": name, "person": person, "now": self.now});
        ("does", args)
    }

    pub fn screen(
        &self,
        proposal: Option<i64>,
        module: &str,
        name: &str,
        person: &Person,
    ) -> Res<Screen> {
        let set = match proposal {
            Some(id) => self.proposed(id)?.0,
            None => self.live()?,
        };
        let s = set.info(module)?.screens.iter().find(|s| s.name == name);
        let s = s.ok_or_else(|| missing("There is no such screen"))?;
        holds(&s.needs, person)?;
        let op = ("screen", json!({"module": module, "name": name}));
        let (set, _) = set.around(module)?;
        let show = || self.operate(&set, &mut Vec::new(), op, false, &nothing);
        let html = if proposal.is_some() {
            show()?
        } else {
            self.within_day(&set)?;
            self.counted(&set, show)?
        };
        Ok(Screen {
            title: s.title.clone(),
            html: told(html)?,
        })
    }

    // ---- what the modules look out for ----

    pub fn watch(&self, module: &str, who: For<'_>) -> Res<()> {
        let live = self.live()?;
        let (set, file) = live.around(module)?;
        let mut data = self.load(&file)?;
        let (mut others, before): (Vec<Alert>, Vec<Alert>) = self
            .alerts(&live.manifest)?
            .into_iter()
            .partition(|a| a.module != module);
        let mut mine = Vec::new();
        for name in &set.info(module)?.watch {
            let look = || self.look(&set, &mut data, module, name, who);
            let seen = self.counted(&set, look);
            match self.went(module, name, seen) {
                // Since when it is so, however often it is seen.
                Ok(found) => mine.extend(found.into_iter().map(|mut a| {
                    let same = |b: &&Alert| (&b.watch, &b.key) == (&a.watch, &a.key);
                    if let Some(old) = before.iter().find(same) {
                        a.at.clone_from(&old.at);
                    }
                    a
                })),
                // Not seen is not over.
                Err(_) => mine.extend(before.iter().filter(|a| a.watch == *name).cloned()),
            }
        }
        mine.truncate(MAX_ALERTS);
        others.extend(mine);
        self.set("alerts", &json!(others).to_string())
    }
    fn look(
        &self,
        set: &Set,
        data: &mut Vec<u8>,
        module: &str,
        name: &str,
        who: For<'_>,
    ) -> Res<Vec<Alert>> {
        #[derive(Deserialize)]
        struct Found {
            key: String,
            title: String,
            detail: String,
            open: Option<String>,
        }
        let args = json!({"module": module, "name": name, "person": who.person, "now": self.now});
        let found: Vec<Found> = told(self.operate(set, data, ("watch", args), false, who.ask)?)?;
        let alert = |f: Found| Alert {
            module: module.into(),
            watch: name.into(),
            key: short(&f.key, 200),
            title: short(&f.title, 200),
            detail: short(&f.detail, 500),
            // A page of Jeeta, never another site.
            open: f
                .open
                .filter(|o| o.starts_with('/') && !o.starts_with("//")),
            at: self.now.clone(),
        };
        Ok(found.into_iter().map(alert).collect())
    }
    /// What the watches of `running` saw last.
    fn alerts(&self, running: &[ModuleInfo]) -> Res<Vec<Alert>> {
        let mut alerts: Vec<Alert> = self.get("alerts")?.map_or(Ok(vec![]), |a| parse(&a))?;
        alerts.retain(|a| {
            let m = running.iter().find(|m| m.key == a.module);
            m.is_some_and(|m| m.watch.contains(&a.watch))
        });
        Ok(alerts)
    }

    // ---- changing ----

    /// `set` with what its modules say of themselves.
    fn describe(&self, set: Set) -> Res<Set> {
        let codes: Map<String, Value> = set
            .modules
            .iter()
            .map(|m| (m.key.clone(), json!(m.code)))
            .collect();
        let op = ("describe", json!({ "codes": codes }));
        let manifest = told(self.operate(&set, &mut Vec::new(), op, false, &nothing)?)?;
        Ok(Set { manifest, ..set })
    }

    /// Runs the steps of the modules of `set` that `data` has not had.
    fn prepare(&self, set: &Set, data: &mut Vec<u8>) -> Res<Prepared> {
        let steps = set.manifest.iter().map(|m| {
            let steps = m.migrations.iter().map(|s| jt_own_box::Step {
                id: s.id.clone(),
                sql: s.sql.clone(),
            });
            (m.key.clone(), steps.collect())
        });
        let job = Job {
            data: 0,
            modules: vec![],
            work: Work::Prepare {
                steps: steps.collect(),
            },
        };
        let (out, changed) = self.hand(set, job, data, &mut nobody)?;
        if let Some(new) = changed {
            *data = new;
        }
        told(out)
    }

    /// Every test of `set` over `data`; at least one must be of `needs`.
    fn tests(&self, set: &Set, data: &[u8], needs: Option<&str>) -> Res<String> {
        let job = Job {
            data: 0,
            modules: boxed(&set.modules),
            work: Work::Tests {
                now: self.now.clone(),
            },
        };
        let out: Tested = told(self.hand(set, job, data, &mut nobody)?.0)?;
        if needs.is_some_and(|key| !out.of.iter().any(|m| m == key)) {
            return Err("The module needs at least one test".into());
        }
        if out.bad.is_empty() {
            Ok(format!("{} tests passed", out.of.len()))
        } else {
            Err(out.bad.join("\n").into())
        }
    }

    /// Opens a module by itself, with no records and no Jeeta, and runs its tests: where whoever
    /// takes it will run it, in a place of its own.
    pub fn examine(&self, code: &Code) -> Res<ModuleInfo> {
        manifest::key_ok(&code.key)?;
        fits(&code.code, &code.tests)?;
        let mut set = self.describe(Set {
            modules: vec![code.clone()],
            apart: Some(format!("examined:{}", code.code)),
            ..Set::default()
        })?;
        let info = set.manifest.first();
        manifest::check(info.ok_or("The module could not be opened")?)?;
        let mut blank = Vec::new();
        self.prepare(&set, &mut blank)?;
        self.tests(&set, &blank, Some(&code.key))?;
        Ok(set.manifest.remove(0))
    }

    /// What the tests of a module that [`Room::examine`] let through are worth. It runs here and
    /// nowhere else: only for whoever decides about the module, not for a business that has it.
    pub fn weigh(&self, code: &Code) -> Res<Weighed> {
        let set = self.describe(Set {
            modules: vec![code.clone()],
            ..Set::default()
        })?;
        let mut blank = Vec::new();
        self.prepare(&set, &mut blank)?;
        let job = Job {
            data: 0,
            modules: boxed(&set.modules),
            work: Work::Weigh {
                key: code.key.clone(),
                now: self.now.clone(),
            },
        };
        let out: job::Weighed = told(self.hand(&set, job, &blank, &mut nobody)?.0)?;
        if !out.bad.is_empty() {
            return Err(out.bad.join("\n").into());
        }
        Ok(Weighed {
            tests: out.tests,
            unnoticed: out.unnoticed,
            untried: out.untried,
            asked: out.asked,
            slowest_ms: out.slowest_ms,
        })
    }

    /// Tries `change` on a copy of everything it could touch; nothing of the workspace's own is
    /// touched.
    fn attempt(&self, all: &Set, change: &Change, who: For<'_>) -> Res<Tried> {
        let key = change.key.as_str();
        fits(change.code.as_deref().unwrap_or_default(), &change.tests)?;
        let mut modules = all.modules.clone();
        let offer = change.from.as_ref().map(|o| o.offer.as_str());
        let apart = offer.or_else(|| all.code(key)?.apart.as_deref());
        let new = change.code.clone().map(|code| Code {
            key: key.into(),
            code,
            tests: change.tests.clone(),
            from: change.from.clone(),
            apart: apart.map(str::to_owned),
            base: match &change.from {
                Some(from) => Some(from.version),
                None => all.code(key).and_then(base),
            },
            stays: stays_after(change, all.code(key)),
        });
        match (new, modules.iter_mut().find(|m| m.key == key)) {
            (Some(new), Some(m)) => *m = new,
            (Some(new), None) => modules.push(new),
            (None, Some(_)) => modules.retain(|m| m.key != key),
            (None, None) => return Err(missing(format!("No such module: {key}"))),
        }
        if modules.len() > MAX_MODULES {
            return Err(format!("A business has at most {MAX_MODULES} modules").into());
        }
        if modules
            .iter()
            .map(|m| m.code.len() + m.tests.len())
            .sum::<usize>()
            > MAX_ALL
        {
            return Err("The code of all modules together is too large".into());
        }

        let mut whole = Set {
            modules,
            ..Set::default()
        };
        let live = &all.beside(apart);
        let mut set = whole.beside(apart);
        let (mut blank, mut trial) = (Vec::new(), self.load(&records(apart))?);
        let mut report = Report::default();
        let old = live.info(key).ok();
        let mut step = |name: &str, run: &mut dyn FnMut() -> Res<String>| {
            if report.steps.iter().all(|s| s.ok) {
                let (ok, detail) = match run() {
                    Ok(d) => (true, d),
                    Err(e) => (false, short(&e.message, 1_500)),
                };
                report.steps.push(TrialStep {
                    step: name.into(),
                    ok,
                    detail,
                });
            }
        };
        step("The code opens", &mut || {
            set = self.describe(set.clone())?;
            set.manifest.iter().try_for_each(manifest::check)?;
            Ok(format!("{} modules opened together", set.manifest.len()))
        });
        step("All tests", &mut || {
            self.prepare(&set, &mut blank)?;
            let needs = change.code.is_some().then_some(key);
            self.tests(&set, &blank, needs)
        });
        step("On a copy of the records", &mut || {
            unharmed(&self.prepare(&set, &mut trial)?)
        });
        let new = set.info(key).ok();
        step("Reading with real data", &mut || {
            let Some(m) = new else {
                return Ok("There is nothing to read".into());
            };
            let mut n = 0;
            for f in m.functions.iter().filter(|f| {
                !f.write && !f.internal && rules::check_input(&json!({}), &f.input).is_ok()
            }) {
                let op = self.call(key, &f.name, &json!({}), who.person);
                self.operate(&set, &mut trial, op, false, who.ask)
                    .map_err(|e| format!("{}: {e}", f.name))?;
                n += 1;
            }
            Ok(if n == 0 {
                "Nothing is read by itself".into()
            } else {
                format!("{n} reads ran")
            })
        });
        step("What it does by itself", &mut || {
            let mut told_ = Vec::new();
            for d in new.iter().flat_map(|m| &m.does) {
                let mut once = || -> Res<Vec<JeetaWrite>> {
                    let op = self.does(key, &d.name, who.person);
                    let ran: Ran = self
                        .operate(&set, &mut trial, op, true, who.ask)
                        .and_then(told)
                        .map_err(|e| format!("{}: {e}", d.name))?;
                    asked(&set, &ran, WRITES).map_err(|e| format!("{}: {e}", d.name))?;
                    let mut writes = ran.writes.iter();
                    if let Some(w) = writes.find(|w| reach(&w.tool) == Some(Reach::Contact)) {
                        return Err(format!("{}: {PRESSED}{AT}{}", d.name, w.tool).into());
                    }
                    Ok(ran.writes)
                };
                let (first, again) = (once()?, once()?);
                // It runs every few minutes: what it asked for once it must remember.
                let same =
                    |a: &JeetaWrite, b: &JeetaWrite| (&a.tool, &a.args) == (&b.tool, &b.args);
                if again.iter().any(|w| first.iter().any(|f| same(f, w))) {
                    return Err(format!(
                        "{}: the second run asked for the same work again; it must write what it asked for in its own records and not repeat it",
                        d.name
                    )
                    .into());
                }
                told_.push(match first.len() {
                    0 => format!("{}: ran", d.about.trim()),
                    n => format!("{}: would start {n} actions in Jeeta today", d.about.trim()),
                });
            }
            Ok(if told_.is_empty() {
                "It does nothing by itself".into()
            } else {
                told_.join("\n")
            })
        });
        // After what it does by itself, as once it is live.
        step("What it would tell you", &mut || {
            let watches = new.map_or(&[][..], |m| &m.watch);
            let mut alerts = 0;
            for name in watches {
                let seen = self.look(&set, &mut trial, key, name, who);
                alerts += seen.map_err(|e| format!("{name}: {e}"))?.len();
            }
            // Only how many: the report stays, and a title may name a person.
            Ok(match (watches.len(), alerts.min(MAX_ALERTS)) {
                (0, _) => "It tells you about nothing".into(),
                (_, 0) => "It has nothing to tell you today".into(),
                (_, 1) => "It would tell you 1 thing today".into(),
                (_, n) => format!("It would tell you {n} things today"),
            })
        });
        if live.n > 0 {
            step("A trial of undoing it", &mut || {
                // The old code must live with the records as the change leaves them.
                let mut both = Vec::new();
                self.prepare(live, &mut both)?;
                self.prepare(&set, &mut both)?;
                self.tests(live, &both, None)
                    .map(|_| "The old version works with the new records".into())
            });
        }
        describe_for_owner(&mut report, key, change.code.is_none(), old, new);
        let here = |m: &Code| set.info(&m.key).or_else(|_| all.info(&m.key)).ok();
        whole.manifest = whole.modules.iter().filter_map(here).cloned().collect();
        Ok(Tried { report, set: whole })
    }

    /// Tries a waiting proposal on today's records and puts it live. Without [`Moved`] it did not
    /// go live and the proposal says why.
    pub fn accept(&self, id: i64, who: For<'_>) -> Res<(Proposal, Option<Moved>)> {
        let (q, payload) = (self.waiting(id)?, self.payload(id)?);
        let by = who.person.name.as_str();
        let live = self.live()?;
        if live.code(&q.module) != payload.old.as_ref() {
            let why = "This module changed in the meantime; the proposal has to be prepared again";
            let q = self.mark(id, Status::Stale, by, why, None)?;
            return Ok((q, None));
        }
        let tried = self.attempt(&live, &payload.change, who)?;
        if !tried.report.ok {
            let why = "Tried again with today's records and did not pass";
            let q = self.mark(id, Status::Failed, by, why, Some(&tried.report))?;
            return Ok((q, None));
        }
        let title = &tried.report.title;
        self.switch(&live, &tried.set, live.n, by, title, &q.reason, |moved| {
            let q = self.mark(id, Status::Live, by, "", Some(&tried.report))?;
            Ok((q, Some(moved)))
        })
    }

    /// What ran before the version that runs now, live again. Records stay as they are.
    pub fn undo(&self, n: i64, by: &str) -> Res<Moved> {
        let Some((live, back)) = self.version(None)? else {
            return Err(clash("There is no change to undo"));
        };
        if live.n != n {
            return Err(clash(
                "Something else changed in the meantime; look at the latest version first",
            ));
        }
        let title: String =
            sql(self
                .state
                .query_row("select title from versions where n=?", [n], |r| r.get(0)))?;
        let (to, back) = if back == 0 {
            if live.modules.is_empty() {
                return Err(clash("There is no change to undo"));
            }
            (Set::default(), 0)
        } else {
            let to = self.version(Some(back))?;
            to.ok_or_else(|| clash("Nothing older is kept, so it cannot be undone"))?
        };
        self.switch(&live, &to, back, by, &title, "Undone", Ok)
    }

    /// Takes out what `offer` brought, out of every version kept too, so that no step back brings
    /// it here again, and takes back what of it waits. Runs nothing of it: neither its tests nor
    /// its code can stop this. Its records stay.
    pub fn withdraw(&self, offer: &str, by: &str, why: &str) -> Res<Option<Moved>> {
        let found = self.version(None)?;
        let forget = || {
            for q in self.found("status='waiting'")? {
                let from = q.from.as_ref().is_some_and(|o| o.offer == offer);
                let on = found.as_ref().and_then(|(live, _)| live.code(&q.module));
                if from || on.is_some_and(|m| m.apart.as_deref() == Some(offer)) {
                    self.mark(q.id, Status::TakenBack, by, why, None)?;
                }
            }
            for v in self.versions()? {
                let Some((set, _)) = self.version(Some(v.n))? else {
                    continue;
                };
                let left = set.without(offer);
                if left.modules.len() != set.modules.len() {
                    sql(self.state.execute(
                        "update versions set modules=?, manifest=? where n=?",
                        params![
                            json!(left.modules).to_string(),
                            json!(left.manifest).to_string(),
                            v.n
                        ],
                    ))?;
                }
            }
            Ok(())
        };
        let gone = found.as_ref().and_then(|(live, back)| {
            let to = live.without(offer);
            (to.modules.len() != live.modules.len()).then_some((live, to, *back))
        });
        let Some((live, to, mut back)) = gone else {
            return self.whole(forget).map(|()| None);
        };
        // A step back leads to the last version that differs from this one.
        while let Some((set, before)) = self.version(Some(back))?.filter(|_| back > 0) {
            if set.without(offer).modules != to.modules {
                break;
            }
            back = before;
        }
        let title = live
            .modules
            .iter()
            .find(|m| m.apart.as_deref() == Some(offer));
        let title = title.and_then(|m| live.info(&m.key).ok());
        let title = title.map_or_else(String::new, |m| m.title.clone());
        self.switch(live, &to, back, by, &title, why, |moved| {
            forget()?;
            Ok(Some(moved))
        })
    }

    /// The offers whose records are here.
    pub fn with_records(&self) -> Res<Vec<String>> {
        let files = file(std::fs::read_dir(&self.dir))?.flatten();
        let names = files.filter_map(|f| f.file_name().into_string().ok());
        let offer = |n: String| Some(n.strip_prefix("from-")?.strip_suffix(".sqlite")?.to_owned());
        Ok(names.filter_map(offer).collect())
    }

    /// A page of what the modules of `offer` keep, read out in their box: no other place opens what
    /// they wrote.
    pub fn records_page(&self, offer: &str, from: Option<&PageFrom>) -> Res<Records> {
        let apart = (offer != OWN).then_some(offer);
        if !self.dir.join(records(apart)).exists() {
            return Err(no_records());
        }
        let set = Set {
            modules: vec![Code {
                key: "records".into(),
                code: include_str!("records.js").into(),
                tests: String::new(),
                from: None,
                apart: None,
                base: None,
                stays: false,
            }],
            apart: apart.map(str::to_owned),
            ..Set::default()
        };
        let mut data = self.load(&records(apart))?;
        let nobody_there = Person {
            id: None,
            name: "Jeeta".into(),
            role: None,
            permissions: vec![],
            agent: false,
        };
        let op = self.call("records", "page", &json!({ "from": from }), &nobody_there);
        let ran: Ran = told(self.operate(&set, &mut data, op, false, &nothing)?)?;
        told(ran.result)
    }

    /// [`Room::withdraw`], then deletes the records of `offer` and every copy of them. Refused while
    /// `offer` is only about to come: the owner has not answered yet.
    pub fn erase(&self, offer: &str, by: &str, why: &str) -> Res<Option<Moved>> {
        let ours = |m: &Code| m.apart.as_deref() == Some(offer);
        let runs = self.live()?.modules.iter().any(ours);
        let waiting = self.found("status='waiting'")?;
        let from = |p: &Proposal| p.from.as_ref().is_some_and(|o| o.offer == offer);
        if !runs && waiting.iter().any(from) {
            return Err(clash(
                "This module waits for the owner's answer: answer it first",
            ));
        }
        // Before withdrawing, which takes the offer out of the versions they are told by.
        for n in self.copies()? {
            if self.whose_copy(n)?.is_none_or(|of| of == offer) {
                self.forget_copy(n)?;
            }
        }
        let moved = self.withdraw(offer, by, why)?;
        if let Some(moved) = &moved {
            self.forget_copy(moved.n)?;
        }
        // What its watches said was read from its records.
        let live = self.live()?;
        let alerts: Option<Vec<Alert>> = self.get("alerts")?.map(|a| parse(&a)).transpose()?;
        if let Some(mut alerts) = alerts {
            alerts.retain(|a| live.info(&a.module).is_ok());
            self.set("alerts", &json!(alerts).to_string())?;
        }
        // Last: while it is there, a run that was cut off is done again.
        file(std::fs::remove_file(self.dir.join(records(Some(offer)))))?;
        Ok(moved)
    }
    /// The versions a copy of the records from before is kept of.
    fn copies(&self) -> Res<Vec<i64>> {
        let dir = self.dir.join("kept");
        if !dir.is_dir() {
            return Ok(vec![]);
        }
        let files = file(std::fs::read_dir(dir))?.flatten();
        let names = files.filter_map(|f| f.file_name().into_string().ok());
        Ok(names
            .filter_map(|n| n.strip_suffix(".sqlite")?.parse().ok())
            .collect())
    }
    /// Whose records the copy from before version `n` holds: an offer, or `""` for the business's
    /// own. A copy from before this was noted is told by what `n` changed; `None` when that is an
    /// offer taken out of the versions since, so that no step back leads to the copy.
    fn whose_copy(&self, n: i64) -> Res<Option<String>> {
        if let Some(of) = self.get(&copy_of(n))? {
            return Ok(Some(of));
        }
        let set = |n| -> Res<Set> {
            Ok(self
                .version(Some(n))?
                .map(|(set, _)| set)
                .unwrap_or_default())
        };
        let (before, after): (Set, Set) = (set(n - 1)?, set(n)?);
        Ok(changed(&after, &before).map(|m| m.apart.unwrap_or_default()))
    }
    /// Deletes the copy of the records from before version `n`.
    fn forget_copy(&self, n: i64) -> Res<()> {
        self.forget(&kept(n));
        sql(self
            .state
            .execute("delete from kv where key=?", [copy_of(n)]))
        .map(drop)
    }

    /// Puts `to` live: keeps a copy of the records, prepares them, remembers the version, all of
    /// it with what `also` writes or none of it.
    #[allow(clippy::too_many_arguments)]
    fn switch<T>(
        &self,
        live: &Set,
        to: &Set,
        back: i64,
        by: &str,
        title: &str,
        reason: &str,
        also: impl FnOnce(Moved) -> Res<T>,
    ) -> Res<T> {
        let n = live.n + 1;
        let apart = changed(to, live).and_then(|m| m.apart);
        for m in to.modules.iter().filter(|m| m.stays) {
            if let Some(offer) = &m.apart {
                self.set(&stays_of(offer), "1")?;
            }
        }
        let file = records(apart.as_deref());
        let old = self.load(&file)?;
        let mut data = old.clone();
        self.prepare(&to.beside(apart.as_deref()), &mut data)?;
        self.save(&kept(n), &old)?;
        self.set(&copy_of(n), apart.as_deref().unwrap_or_default())?;
        let moved = Moved {
            n,
            at: self.now.clone(),
            before: live.manifest.clone(),
            after: to.manifest.clone(),
        };
        let run = |text: &str, with: &[&dyn rusqlite::ToSql]| {
            sql(self.state.execute(text, with)).map(drop)
        };
        let done = self.whole(|| {
            run(
                "insert into versions values(?,?,?,?,?,?,?,?)",
                params![
                    n,
                    self.now,
                    by,
                    title,
                    reason,
                    back,
                    json!(to.modules).to_string(),
                    json!(to.manifest).to_string()
                ],
            )?;
            run("delete from versions where n<=?", params![n - VERSIONS])?;
            // What is done by itself begins with the next turn of the clock, and an error of the
            // old code says nothing of the new.
            run(
                "delete from kv where key like 'did:%' or key like 'looked:%'",
                &[],
            )?;
            run("delete from faults", &[])?;
            let mut closed = self.closed()?;
            closed.extend(live.manifest.iter().map(|m| m.key.clone()));
            closed.retain(|key| to.info(key).is_err());
            self.set("closed", &json!(closed).to_string())?;
            let moving = Moving {
                boot: self.boot.clone(),
                at: self.now.clone(),
                moved: moved.clone(),
            };
            self.set(MOVING, &json!(moving).to_string())?;
            let out = also(moved)?;
            if data != old {
                self.save(&file, &data)?;
            }
            Ok(out)
        });
        if done.is_ok() {
            self.forget_copy(n - KEPT)?;
        }
        done
    }

    /// The modules that ran once and were closed.
    pub fn closed(&self) -> Res<BTreeSet<String>> {
        self.get("closed")?
            .map_or(Ok(BTreeSet::new()), |c| parse(&c))
    }

    // ---- looking before saying yes ----

    /// The box of the module a waiting proposal changes, as the proposal would leave it, and the
    /// file of its records.
    fn proposed(&self, id: i64) -> Res<(Set, String)> {
        self.waiting(id)?;
        let payload = self.payload(id)?;
        let stays = stays_after(&payload.change, payload.old.as_ref());
        let key = payload.change.key;
        let mut set = self.live()?;
        let apart = match &payload.change.from {
            Some(o) => Some(o.offer.clone()),
            None => payload.old.and_then(|m| m.apart),
        };
        let (Some(code), Some(info)) = (payload.change.code, payload.info) else {
            return Err("A module that closes has no preview".into());
        };
        set.modules.retain(|m| m.key != key);
        set.manifest.retain(|m| m.key != key);
        set.modules.push(Code {
            key: key.clone(),
            code,
            tests: String::new(),
            from: payload.change.from,
            apart,
            base: None,
            stays,
        });
        set.manifest.push(info);
        set.around(&key)
    }

    /// Runs a function of a waiting change over its own copy of the records, on which it has done
    /// what it does by itself; or tells what one of its `does` would ask for now, or what one of its
    /// `watch` sees on that copy. What it asks of Jeeta is only told, never done.
    pub fn try_run(
        &self,
        id: i64,
        module: &str,
        name: &str,
        input: &Value,
        who: For<'_>,
    ) -> Res<Ran> {
        let (set, file) = self.proposed(id)?;
        let info = set.info(module)?;
        let copy = copy(id, who.person);
        let mut data = self.load(&copy)?;
        if data.is_empty() {
            data = self.load(&file)?;
            self.prepare(&set, &mut data)?;
            for d in &info.does {
                let op = self.does(module, &d.name, who.person);
                self.operate(&set, &mut data, op, true, who.ask)?;
            }
            self.save(&copy, &data)?;
        }
        if info.function(name).is_none() && info.does.iter().any(|d| d.name == name) {
            let mut fresh = self.load(&file)?;
            self.prepare(&set, &mut fresh)?;
            let op = self.does(module, name, who.person);
            return told(self.operate(&set, &mut fresh, op, false, who.ask)?);
        }
        if info.function(name).is_none() && info.watch.iter().any(|w| w == name) {
            let seen = self.look(&set, &mut data, module, name, who)?;
            return Ok(Ran {
                result: json!(seen),
                ..Ran::default()
            });
        }
        let f = admit(&set, module, name, input, who.person)?;
        let op = self.call(module, name, input, who.person);
        let before = data.clone();
        let ran = told(self.operate(&set, &mut data, op, f.write, who.ask)?)?;
        if data != before {
            self.save(&copy, &data)?;
        }
        Ok(ran)
    }
}

/// The copy of the records on which `person` tries waiting proposal `id`: what an agent writes
/// there does not stand before the owner who looks.
fn copy(id: i64, person: &Person) -> String {
    let who = person.id.as_deref().unwrap_or("-");
    let agent = if person.agent { "-agent" } else { "" };
    format!("try-{id}-{who}{agent}.sqlite")
}
/// The records from before version `n`.
/// The module that differs between `to` and `from`: one change is one module, so one file of records.
fn changed(to: &Set, from: &Set) -> Option<Code> {
    let new = |a: &Set, b: &Set| {
        let mut all = a.modules.iter();
        all.find(|m| b.code(&m.key) != Some(m)).cloned()
    };
    new(to, from).or_else(|| new(from, to))
}

/// The answer about an offer without records here.
pub(crate) fn no_records() -> Bad {
    missing(
        "No records of this module are kept here: records in jeeta_code_state lists those that are",
    )
}

/// Whether a module keeps records of people's health once `change` is made to `old`: its seller says
/// so of a version, and what is changed here goes on as it was.
fn stays_after(change: &Change, old: Option<&Code>) -> bool {
    match &change.from {
        Some(from) => from.health_records,
        None => old.is_some_and(|m| m.stays),
    }
}

/// Where it is noted that the records of `offer` stay on this server.
fn stays_of(offer: &str) -> String {
    format!("stays:{offer}")
}

/// Where it is noted whose records the copy from before version `n` holds.
fn copy_of(n: i64) -> String {
    format!("copy:{n}")
}

fn kept(n: i64) -> String {
    format!("kept/{n}.sqlite")
}

/// Whether `module` said it uses `tool`: the owner approved the tools it names, and saw them by
/// its name.
fn names(set: &Set, module: &str, tool: &str) -> Result<(), String> {
    let info = set.info(module).map_err(|e| e.message)?;
    if info.uses.iter().any(|t| t == tool) {
        Ok(())
    } else {
        Err(format!(
            "This module did not say that it uses {tool} (uses)"
        ))
    }
}
/// Refuses a run that asks Jeeta for more than it may.
fn asked(set: &Set, ran: &Ran, most: usize) -> Res<()> {
    if ran.writes.len() > most {
        return Err(format!("At most {WRITES} actions can be started in Jeeta at a time").into());
    }
    for w in &ran.writes {
        names(set, &w.module, &w.tool)?;
        // Who is told the outcome shares the box as well.
        w.then
            .iter()
            .try_for_each(|t| set.info(&t.module).map(drop))?;
    }
    Ok(())
}

/// No Jeeta behind the box.
fn nothing(_: &str, _: Value) -> Result<Value, String> {
    Err("Jeeta cannot be read here".into())
}

pub fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn fits(code: &str, tests: &str) -> Res<()> {
    if code.len().max(tests.len()) > MAX_CODE {
        return Err("The module is too large, split it into parts".into());
    }
    Ok(())
}

fn holds(needs: &[String], person: &Person) -> Res<()> {
    if person.may(needs) {
        Ok(())
    } else {
        let what = format!(
            "You do not have permission for this{AT}{}",
            needs.join(", ")
        );
        Err(Bad::new(Kind::Forbidden, what))
    }
}

/// The function `person` asks for, when it is there for them and the input fits it.
fn admit<'a>(
    set: &'a Set,
    module: &str,
    name: &str,
    input: &Value,
    person: &Person,
) -> Res<&'a FunctionInfo> {
    let f = set.info(module)?.function(name).filter(|f| !f.internal);
    let f = f.ok_or_else(|| missing(format!("No such action: {module}.{name}")))?;
    holds(&f.needs, person)?;
    rules::check_input(input, &f.input)?;
    Ok(f)
}

/// Refuses steps that take a table, a column or a record away, or change what a record says.
fn unharmed(p: &Prepared) -> Res<String> {
    let mut lost = Vec::new();
    for (table, columns, rows) in &p.before {
        match p.after.iter().find(|(t, ..)| t == table) {
            None => lost.push(format!("the table {table} is deleted")),
            Some((_, now, n)) => {
                let gone = columns.iter().filter(|c| !now.contains(c));
                lost.extend(gone.map(|c| format!("the field {table}.{c} is deleted")));
                if n < rows {
                    lost.push(format!("{table}: {} records are lost", rows - n));
                } else if let Some((_, n)) = p.changed.iter().find(|(t, _)| t == table) {
                    lost.push(format!("{table}: {n} old records change"));
                }
            }
        }
    }
    if lost.is_empty() {
        let all: i64 = p.before.iter().map(|t| t.2).sum();
        Ok(format!("all {all} records are in place"))
    } else {
        Err(lost.join("\n").into())
    }
}

/// What the owner reads beside the steps.
fn describe_for_owner(
    report: &mut Report,
    key: &str,
    closes: bool,
    old: Option<&ModuleInfo>,
    new: Option<&ModuleInfo>,
) {
    report.ok = report.steps.iter().all(|s| s.ok);
    let shown = new.or(old);
    report.title = shown.map_or_else(|| key.to_owned(), |m| m.title.clone());
    report.place = shown.and_then(|m| m.place.clone());
    if closes || new.is_some() {
        report.changes = manifest::changes(old, new);
    }
    let Some(m) = new else {
        return;
    };
    for tool in &m.uses {
        match reach(tool) {
            Some(Reach::Read) => report.reads.push(tool.clone()),
            _ => report.writes.push(tool.clone()),
        }
    }
    report.does = m.does.iter().map(|d| d.about.trim().to_owned()).collect();
    let changes = m.uses.iter().any(|t| reach(t) == Some(Reach::Write));
    if changes && !(m.on.is_empty() && m.does.is_empty()) {
        let warning = "It can also do these by itself, without anyone pressing a button";
        report.warnings.push(warning.into());
    }
    if m.uses.iter().any(|t| reach(t) == Some(Reach::Contact)) {
        let warning = "It can reach a customer when someone presses a button";
        report.warnings.push(warning.into());
    }
    for f in &m.functions {
        if let Some(o) = old.and_then(|o| o.function(&f.name))
            && o.needs.iter().any(|n| !f.needs.contains(n))
        {
            let warning = format!("More people will be able to do this: {}", f.about);
            report.warnings.push(warning);
        }
    }
    let screens = m.screens.iter().map(|s| ScreenName {
        name: s.name.clone(),
        title: s.title.clone(),
    });
    report.screens = screens.collect();
}

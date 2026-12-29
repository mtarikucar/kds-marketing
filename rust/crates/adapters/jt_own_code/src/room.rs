//! One workspace's own modules on disk: what they are and were (`state.sqlite`), what they keep
//! (`data.sqlite`), that from before the last changes (`kept/`), and a copy for each change that
//! waits (`try-*.sqlite`).
//!
//! `state.sqlite` is ours and never leaves this process. The others are written by a business's
//! code, so they are only moved here, as bytes; opening one is the closed box's work
//! ([`crate::closed`]). Everything is synchronous and runs with the workspace to itself (`lib.rs`).

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use jt_app::ports::own_code::{
    Alert, Alone, Change, Code, Fault, FunctionInfo, JeetaWrite, ModuleInfo, Moved, Person,
    Proposal, Ran, Reach, Report, Screen, ScreenName, Source, Status, TrialStep, Version,
};
use jt_app::usecases::own_code::reach;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::closed::{Closed, nobody};
use crate::job::{Job, Prepared, Tested, Work};
use crate::{manifest, rules};

const STATE: &str = "
create table if not exists versions(n integer primary key, at text not null, by text not null, title text not null, reason text not null, back integer not null, modules text not null, manifest text not null);
create table if not exists proposals(id integer primary key autoincrement, at text not null, by text not null, module text not null, title text not null, reason text not null, payload text not null, report text not null, status text not null, decided_at text, decided_by text, note text);
create table if not exists faults(module text not null, what text not null, error text not null, times integer not null, at text not null, primary key(module, what));
create table if not exists kv(key text primary key, value text not null);";
const DATA: &str = "data.sqlite";
/// How many versions stay, and how many of them with the records from before them.
const VERSIONS: i64 = 20;
const KEPT: i64 = 3;
/// How many decided or failed proposals stay, and how many may wait at once.
const PROPOSALS: i64 = 50;
const WAITING: usize = 5;
const MAX_MODULES: usize = 30;
/// The longest a module's code or its tests may be, and all modules of a workspace together.
const MAX_CODE: usize = 200_000;
const MAX_ALL: usize = 2_000_000;
const MAX_ALERTS: usize = 200;

pub type Res<T> = Result<T, String>;
fn sql<T>(r: rusqlite::Result<T>) -> Res<T> {
    r.map_err(|e| format!("Modül kaydı okunamadı: {e}"))
}
fn file<T>(r: std::io::Result<T>) -> Res<T> {
    r.map_err(|e| format!("Modül dosyası yazılamadı: {e}"))
}
fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Res<T> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}
fn told<T: serde::de::DeserializeOwned>(out: Value) -> Res<T> {
    serde_json::from_value(out).map_err(|e| format!("Kod beklenmeyen bir cevap verdi: {e}"))
}

/// The modules of one moment: their code and what they say of themselves.
#[derive(Clone, Debug, Default)]
pub struct Set {
    /// The version; 0 before the first.
    pub n: i64,
    pub modules: Vec<Code>,
    pub manifest: Vec<ModuleInfo>,
}

impl Set {
    pub fn info(&self, key: &str) -> Res<&ModuleInfo> {
        let found = self.manifest.iter().find(|m| m.key == key);
        found.ok_or_else(|| format!("Modül yok: {key}"))
    }
    fn code(&self, key: &str) -> Option<&Code> {
        self.modules.iter().find(|m| m.key == key)
    }
}

/// A proposal as it is kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Payload {
    change: Change,
    /// What the new code says of itself; `None` when the module closes or did not open.
    info: Option<ModuleInfo>,
    /// The module as it was when the change was written: a yes holds only while it still is.
    old: Option<Code>,
}

/// What a trial left behind.
struct Tried {
    report: Report,
    set: Set,
}

/// How the running code reads Jeeta: the tool and its arguments.
pub type Asking<'a> = &'a dyn Fn(&str, Value) -> Res<Value>;

/// For whom something runs.
#[derive(Clone, Copy)]
pub struct For<'a> {
    pub person: &'a Person,
    pub ask: Asking<'a>,
}

pub struct Room {
    dir: PathBuf,
    state: Connection,
    cage: Closed,
    pub now: String,
}

impl Room {
    pub fn open(dir: &Path, cage: Closed, now: String) -> Res<Room> {
        file(std::fs::create_dir_all(dir.join("kept")))?;
        let state = sql(Connection::open(dir.join("state.sqlite")))?;
        sql(state.execute_batch(STATE))?;
        Ok(Room {
            dir: dir.to_owned(),
            state,
            cage,
            now,
        })
    }

    /// A room of nobody, that keeps nothing: only for [`Room::examine`].
    pub fn bare(cage: Closed) -> Res<Room> {
        Ok(Room {
            dir: PathBuf::new(),
            state: sql(Connection::open_in_memory())?,
            cage,
            now: "2026-01-01T09:00:00Z".into(),
        })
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
                params![module, what, short(e, 1_000), self.now],
            ))?,
        };
        out
    }
    pub fn fault(&self, module: &str, what: &str, error: String) -> Res<()> {
        let _ = self.went::<()>(module, what, Err(error));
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

    // ---- versions ----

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

    fn found(&self, filter: &str) -> Res<Vec<(Proposal, Payload)>> {
        let text = format!(
            "select id,at,by,module,title,reason,payload,report,status,decided_at,decided_by,note from proposals where {filter} order by id desc"
        );
        self.rows(&text, |r| {
            let text = |i| r.get::<_, String>(i);
            Ok((
                Proposal {
                    id: r.get(0)?,
                    at: text(1)?,
                    by: text(2)?,
                    module: text(3)?,
                    closes: false,
                    from: None,
                    title: text(4)?,
                    reason: text(5)?,
                    report: Report::default(),
                    status: Status::Failed,
                    decided_at: r.get(9)?,
                    decided_by: r.get(10)?,
                    note: r.get(11)?,
                },
                (text(6)?, text(7)?, text(8)?),
            ))
        })?
        .into_iter()
        .map(|(mut p, (payload, report, status))| {
            let payload: Payload = parse(&payload)?;
            p.closes = payload.change.code.is_none();
            p.from.clone_from(&payload.change.from);
            (p.report, p.status) = (parse(&report)?, told(json!(status))?);
            Ok((p, payload))
        })
        .collect()
    }
    pub fn proposals(&self) -> Res<Vec<Proposal>> {
        Ok(self.found("true")?.into_iter().map(|(p, _)| p).collect())
    }
    fn proposal(&self, id: i64) -> Res<(Proposal, Payload)> {
        let found = self.found(&format!("id={id}"))?.pop();
        found.ok_or_else(|| format!("Öneri yok: {id}"))
    }
    fn waiting(&self, id: i64) -> Res<(Proposal, Payload)> {
        let found = self.proposal(id)?;
        if found.0.status == Status::Waiting {
            Ok(found)
        } else {
            Err("Bu öneri zaten sonuçlanmış".into())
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
        self.forget(&copy(id));
        self.proposal(id).map(|(p, _)| p)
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
        let waiting = self.found("status='waiting'")?;
        if let Some(id) = replaces {
            self.waiting(id)?;
        } else if waiting.len() >= WAITING {
            return Err(format!(
                "{WAITING} öneri sahibinin kararını bekliyor; önce onlar sonuçlansın ya da birini geri al"
            ));
        }
        let live = self.live()?;
        let old = live.code(&change.key).cloned();
        if let (Some(new), Some(old)) = (&change.from, &old)
            && old.from.as_ref().map(|o| &o.offer) != Some(&new.offer)
        {
            return Err(format!(
                "Bu adla başka bir modül var: {}; önce onu kapat",
                change.key
            ));
        }
        let verb = match (&change.code, &old) {
            (None, _) => "kapansın",
            (_, Some(_)) => "değişsin",
            _ => "eklensin",
        };
        let tried = self.attempt(&live, &change, who)?;
        let payload = Payload {
            info: tried.set.info(&change.key).ok().cloned(),
            change,
            old,
        };
        let status = if tried.report.ok {
            Status::Waiting
        } else {
            Status::Failed
        };
        sql(self.state.execute(
            "insert into proposals(at,by,module,title,reason,payload,report,status) values(?,?,?,?,?,?,?,?)",
            params![
                self.now,
                who.person.name,
                payload.change.key,
                format!("{} {verb}", tried.report.title),
                reason,
                json!(payload).to_string(),
                json!(tried.report).to_string(),
                json!(status).as_str()
            ],
        ))?;
        let id = self.state.last_insert_rowid();
        if tried.report.ok
            && let Some(old) = replaces
        {
            let why = format!("Yerini düzeltilmişi aldı: {id}");
            self.mark(old, Status::TakenBack, &who.person.name, &why, None)?;
        }
        sql(self.state.execute(
            "delete from proposals where status<>'waiting' and id<=?-?",
            [id, PROPOSALS],
        ))?;
        self.proposal(id).map(|(p, _)| p)
    }

    pub fn source(&self, key: &str, proposal: Option<i64>) -> Res<Source> {
        if let Some(id) = proposal {
            let change = self.proposal(id)?.1.change;
            return Ok(Source {
                module: change.key,
                code: change.code,
                tests: change.tests,
                from: change.from,
                version: None,
                proposal,
            });
        }
        let live = self.live()?;
        let m = live.code(key).ok_or_else(|| format!("Modül yok: {key}"))?;
        Ok(Source {
            module: key.into(),
            code: Some(m.code.clone()),
            tests: m.tests.clone(),
            from: m.from.clone(),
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
            modules: set.modules.clone(),
            work: Work::Op {
                op: op.into(),
                args,
                keep,
            },
        };
        let mut answer = |module: &str, tool: &str, args: Value| {
            // The owner approved the tools a module names, and saw them by its name.
            if !set.info(module)?.uses.iter().any(|t| t == tool) {
                return Err(format!(
                    "Bu modül {tool} aracını kullanacağını söylemedi (uses)"
                ));
            }
            if reach(tool) != Some(Reach::Read) {
                return Err(format!("{tool} bir okuma aracı değil"));
            }
            ask(tool, args)
        };
        let (out, changed) = self.cage.run(job, data, &mut answer)?;
        if let Some(new) = changed.filter(|_| keep) {
            *data = new;
        }
        Ok(out)
    }

    /// An operation over the live records, kept with `keep`.
    fn live_run(&self, set: &Set, op: (&str, Value), keep: bool, who: For<'_>) -> Res<Ran> {
        let mut data = self.load(DATA)?;
        let before = data.clone();
        let ran = told(self.operate(set, &mut data, op, keep, who.ask)?)?;
        if data != before {
            self.save(DATA, &data)?;
        }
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
        let op = self.call(module, name, input, who.person);
        let out = self.live_run(&live, op, f.write, who);
        self.went(module, name, out)
    }

    /// Tells a module's own function how something it asked of Jeeta went.
    pub fn follow(&self, module: &str, name: &str, input: &Value, who: For<'_>) -> Res<Ran> {
        let live = self.live()?;
        let f = live.info(module)?.function(name);
        let f = f.ok_or_else(|| format!("Böyle bir iş yok: {module}.{name}"))?;
        let op = self.call(module, name, input, who.person);
        let out = self.live_run(&live, op, f.write, who);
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
        let out = self.live_run(&live, op, true, who);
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
            Some(id) => self.proposed(id)?,
            None => self.live()?,
        };
        let s = set.info(module)?.screens.iter().find(|s| s.name == name);
        let s = s.ok_or("Bu ekran yok")?;
        holds(&s.needs, person)?;
        let op = ("screen", json!({"module": module, "name": name}));
        let html = self.operate(&set, &mut Vec::new(), op, false, &nothing)?;
        Ok(Screen {
            title: s.title.clone(),
            html: told(html)?,
        })
    }

    // ---- what the modules look out for ----

    pub fn watch(&self, who: For<'_>) -> Res<()> {
        let live = self.live()?;
        let mut data = self.load(DATA)?;
        let (before, mut alerts) = (self.alerts()?, Vec::new());
        for m in &live.manifest {
            for name in &m.watch {
                let seen = self.look(&live, &mut data, &m.key, name, who);
                match self.went(&m.key, name, seen) {
                    // Since when it is so, however often it is seen.
                    Ok(found) => alerts.extend(found.into_iter().map(|mut a| {
                        let same = |b: &&Alert| {
                            (&b.module, &b.watch, &b.key) == (&a.module, &a.watch, &a.key)
                        };
                        if let Some(old) = before.iter().find(same) {
                            a.at.clone_from(&old.at);
                        }
                        a
                    })),
                    // Not seen is not over.
                    Err(_) => alerts.extend(
                        before
                            .iter()
                            .filter(|a| (&a.module, &a.watch) == (&m.key, name))
                            .cloned(),
                    ),
                }
            }
        }
        alerts.truncate(MAX_ALERTS);
        self.set("alerts", &json!(alerts).to_string())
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
    /// What the watches of the modules that run saw last.
    pub fn alerts(&self) -> Res<Vec<Alert>> {
        let live = self.live()?;
        let mut alerts: Vec<Alert> = self.get("alerts")?.map_or(Ok(vec![]), |a| parse(&a))?;
        alerts.retain(|a| {
            live.info(&a.module)
                .is_ok_and(|m| m.watch.contains(&a.watch))
        });
        Ok(alerts)
    }

    // ---- changing ----

    fn describe(&self, modules: Vec<Code>) -> Res<Set> {
        let set = Set {
            n: 0,
            modules,
            manifest: vec![],
        };
        let op = ("describe", json!({}));
        let manifest = told(self.operate(&set, &mut Vec::new(), op, false, &nothing)?)?;
        Ok(Set { manifest, ..set })
    }

    /// Runs the steps of `manifest` that `data` has not had.
    fn prepare(&self, manifest: &[ModuleInfo], data: &mut Vec<u8>) -> Res<Prepared> {
        let steps = manifest
            .iter()
            .map(|m| (m.key.clone(), m.migrations.clone()));
        let job = Job {
            data: 0,
            modules: vec![],
            work: Work::Prepare {
                steps: steps.collect(),
            },
        };
        let (out, changed) = self.cage.run(job, data, &mut nobody)?;
        if let Some(new) = changed {
            *data = new;
        }
        told(out)
    }

    /// Every test of `modules` over `data`; at least one must be of `needs`.
    fn tests(&self, modules: &[Code], data: &[u8], needs: Option<&str>) -> Res<String> {
        let job = Job {
            data: 0,
            modules: modules.to_vec(),
            work: Work::Tests {
                now: self.now.clone(),
            },
        };
        let out: Tested = told(self.cage.run(job, data, &mut nobody)?.0)?;
        if needs.is_some_and(|key| !out.of.iter().any(|m| m == key)) {
            return Err("Modülün en az bir testi olmalı".into());
        }
        if out.bad.is_empty() {
            Ok(format!("{} test geçti", out.of.len()))
        } else {
            Err(out.bad.join("\n"))
        }
    }

    /// Opens a module by itself, with no records and no Jeeta, and runs its tests.
    pub fn examine(&self, code: &Code) -> Res<ModuleInfo> {
        manifest::key_ok(&code.key)?;
        fits(&code.code, &code.tests)?;
        let mut set = self.describe(vec![code.clone()])?;
        let info = set.manifest.pop().ok_or("Modül açılamadı")?;
        manifest::check(&info)?;
        let mut blank = Vec::new();
        self.prepare(std::slice::from_ref(&info), &mut blank)?;
        self.tests(&set.modules, &blank, Some(&code.key))?;
        Ok(info)
    }

    /// Tries `change` on a copy of everything; nothing of the workspace's own is touched.
    fn attempt(&self, live: &Set, change: &Change, who: For<'_>) -> Res<Tried> {
        let key = change.key.as_str();
        fits(change.code.as_deref().unwrap_or_default(), &change.tests)?;
        let mut modules = live.modules.clone();
        let new = change.code.clone().map(|code| Code {
            key: key.into(),
            code,
            tests: change.tests.clone(),
            from: change.from.clone(),
        });
        match (new, modules.iter_mut().find(|m| m.key == key)) {
            (Some(new), Some(m)) => *m = new,
            (Some(new), None) => modules.push(new),
            (None, Some(_)) => modules.retain(|m| m.key != key),
            (None, None) => return Err(format!("Modül yok: {key}")),
        }
        if modules.len() > MAX_MODULES {
            return Err(format!("Bir işletmenin en çok {MAX_MODULES} modülü olur"));
        }
        if modules
            .iter()
            .map(|m| m.code.len() + m.tests.len())
            .sum::<usize>()
            > MAX_ALL
        {
            return Err("Bütün modüllerin kodu birlikte çok büyük".into());
        }

        let mut set = Set {
            modules,
            ..Set::default()
        };
        let (mut blank, mut trial) = (Vec::new(), self.load(DATA)?);
        let mut report = Report::default();
        let old = live.info(key).ok();
        let mut step = |name: &str, run: &mut dyn FnMut() -> Res<String>| {
            if report.steps.iter().all(|s| s.ok) {
                let (ok, detail) = match run() {
                    Ok(d) => (true, d),
                    Err(e) => (false, short(&e, 1_500)),
                };
                report.steps.push(TrialStep {
                    step: name.into(),
                    ok,
                    detail,
                });
            }
        };
        step("Kod açılıyor", &mut || {
            set = self.describe(set.modules.clone())?;
            set.manifest.iter().try_for_each(manifest::check)?;
            Ok(format!("{} modül birlikte açıldı", set.manifest.len()))
        });
        step("Bütün testler", &mut || {
            self.prepare(&set.manifest, &mut blank)?;
            let needs = change.code.is_some().then_some(key);
            self.tests(&set.modules, &blank, needs)
        });
        step("Kayıtların kopyasında", &mut || {
            unharmed(&self.prepare(&set.manifest, &mut trial)?)
        });
        let new = set.info(key).ok();
        step("Gerçek verilerle okuma", &mut || {
            let Some(m) = new else {
                return Ok("Okunacak bir şey yok".into());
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
            for name in &m.watch {
                self.look(&set, &mut trial, key, name, who)
                    .map_err(|e| format!("{name}: {e}"))?;
                n += 1;
            }
            Ok(if n == 0 {
                "Kendiliğinden okunan bir şey yok".into()
            } else {
                format!("{n} okuma çalıştı")
            })
        });
        step("Kendiliğinden yaptıkları", &mut || {
            let mut told_ = Vec::new();
            for d in new.iter().flat_map(|m| &m.does) {
                let mut once = || -> Res<Vec<JeetaWrite>> {
                    let op = self.does(key, &d.name, who.person);
                    let ran: Ran = self
                        .operate(&set, &mut trial, op, true, who.ask)
                        .and_then(told)
                        .map_err(|e| format!("{}: {e}", d.name))?;
                    if let Some(w) = ran
                        .writes
                        .iter()
                        .find(|w| reach(&w.tool) == Some(Reach::Contact))
                    {
                        return Err(format!(
                            "{}: {} müşteriye ulaşır; bunu ancak bir insan basınca yapabilir",
                            d.name, w.tool
                        ));
                    }
                    Ok(ran.writes)
                };
                let (first, again) = (once()?, once()?);
                // It runs every few minutes: what it asked for once it must remember.
                let same =
                    |a: &JeetaWrite, b: &JeetaWrite| (&a.tool, &a.args) == (&b.tool, &b.args);
                if again.iter().any(|w| first.iter().any(|f| same(f, w))) {
                    return Err(format!(
                        "{}: ikinci çalışmada aynı işi bir daha istedi; istediğini kendi kaydına yazıp tekrarlamamalı",
                        d.name
                    ));
                }
                told_.push(match first.len() {
                    0 => format!("{}: çalıştı", d.about.trim()),
                    n => format!("{}: bugün Jeeta'da {n} iş başlatırdı", d.about.trim()),
                });
            }
            Ok(if told_.is_empty() {
                "Kendiliğinden yaptığı bir iş yok".into()
            } else {
                told_.join("\n")
            })
        });
        if live.n > 0 {
            step("Geri alma provası", &mut || {
                // The old code must live with the records as the change leaves them.
                let mut both = Vec::new();
                self.prepare(&live.manifest, &mut both)?;
                self.prepare(&set.manifest, &mut both)?;
                self.tests(&live.modules, &both, None)
                    .map(|_| "Eski hali yeni kayıtlarla çalışıyor".into())
            });
        }
        describe_for_owner(&mut report, key, change.code.is_none(), old, new);
        Ok(Tried { report, set })
    }

    /// Tries a waiting proposal on today's records and puts it live. Without [`Moved`] it did not
    /// go live and the proposal says why.
    pub fn accept(&self, id: i64, who: For<'_>) -> Res<(Proposal, Option<Moved>)> {
        let (q, payload) = self.waiting(id)?;
        let by = who.person.name.as_str();
        let live = self.live()?;
        if live.code(&q.module) != payload.old.as_ref() {
            let why = "Bu modül arada değişti; öneri yeniden hazırlanmalı";
            let q = self.mark(id, Status::Stale, by, why, None)?;
            return Ok((q, None));
        }
        let tried = self.attempt(&live, &payload.change, who)?;
        if !tried.report.ok {
            let why = "Bugünkü kayıtlarla yeniden denendi ve geçmedi";
            let q = self.mark(id, Status::Failed, by, why, Some(&tried.report))?;
            return Ok((q, None));
        }
        let moved = self.switch(
            &live,
            &tried.set,
            live.n,
            by,
            &tried.report.title,
            &q.reason,
        )?;
        let q = self.mark(id, Status::Live, by, "", Some(&tried.report))?;
        Ok((q, Some(moved)))
    }

    /// What ran before the version that runs now, live again. Records stay as they are.
    pub fn undo(&self, n: i64, by: &str) -> Res<Moved> {
        let Some((live, back)) = self.version(None)? else {
            return Err("Geri alınacak bir değişiklik yok".into());
        };
        if live.n != n {
            return Err("Bu arada başka bir değişiklik oldu; önce son haline bak".into());
        }
        let title: String =
            sql(self
                .state
                .query_row("select title from versions where n=?", [n], |r| r.get(0)))?;
        let (to, back) = if back == 0 {
            if live.modules.is_empty() {
                return Err("Geri alınacak bir değişiklik yok".into());
            }
            (Set::default(), 0)
        } else {
            let to = self.version(Some(back))?;
            to.ok_or("Daha eskisi saklanmıyor, geri alınamaz")?
        };
        self.switch(&live, &to, back, by, &title, "Geri alındı")
    }

    /// Puts `to` live: keeps a copy of the records, prepares them, remembers the version.
    fn switch(
        &self,
        live: &Set,
        to: &Set,
        back: i64,
        by: &str,
        title: &str,
        reason: &str,
    ) -> Res<Moved> {
        let n = live.n + 1;
        let old = self.load(DATA)?;
        let mut data = old.clone();
        self.prepare(&to.manifest, &mut data)?;
        self.save(&kept(n), &old)?;
        if data != old {
            self.save(DATA, &data)?;
        }
        let put = sql(self.state.execute(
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
        ));
        if let Err(e) = put {
            self.save(DATA, &old)?;
            return Err(e);
        }
        self.forget(&kept(n - KEPT));
        sql(self
            .state
            .execute("delete from versions where n<=?", [n - VERSIONS]))?;
        // What is done by itself begins with the next turn of the clock, and an error of the old
        // code says nothing of the new.
        sql(self
            .state
            .execute("delete from kv where key in ('did','looked')", []))?;
        sql(self.state.execute("delete from faults", []))?;
        let mut closed = self.closed()?;
        closed.extend(live.manifest.iter().map(|m| m.key.clone()));
        closed.retain(|key| to.info(key).is_err());
        self.set("closed", &json!(closed).to_string())?;
        // One that comes back is given what is new from then on, not what it missed.
        for key in &closed {
            sql(self
                .state
                .execute("delete from kv where key=?", [since(key)]))?;
        }
        Ok(Moved {
            n,
            before: live.manifest.clone(),
            after: to.manifest.clone(),
        })
    }

    /// The modules that ran once and were closed.
    pub fn closed(&self) -> Res<BTreeSet<String>> {
        self.get("closed")?
            .map_or(Ok(BTreeSet::new()), |c| parse(&c))
    }

    /// Takes version `n` back as if it never was, records included: for a change whose last step,
    /// outside this file, failed.
    pub fn withdraw(&self, n: i64, proposal: i64, by: &str, why: &str) -> Res<()> {
        if self.live()?.n != n {
            return Err("Bu arada başka bir değişiklik oldu".into());
        }
        let old = self.load(&kept(n))?;
        self.save(DATA, &old)?;
        sql(self.state.execute("delete from versions where n=?", [n]))?;
        self.mark(proposal, Status::Failed, by, why, None).map(drop)
    }

    // ---- looking before saying yes ----

    /// The workspace's modules as a waiting proposal would leave them.
    fn proposed(&self, id: i64) -> Res<Set> {
        let payload = self.waiting(id)?.1;
        let mut set = self.live()?;
        let (Some(code), Some(info)) = (payload.change.code, payload.info) else {
            return Err("Kapanan bir modülün önizlemesi yok".into());
        };
        set.modules.retain(|m| m.key != payload.change.key);
        set.manifest.retain(|m| m.key != payload.change.key);
        set.modules.push(Code {
            key: payload.change.key,
            code,
            tests: String::new(),
            from: payload.change.from,
        });
        set.manifest.push(info);
        Ok(set)
    }

    /// Runs a function of a waiting change over its own copy of the records, on which it has done
    /// what it does by itself; or tells what one of its `does` would ask for now. What it asks of
    /// Jeeta is only told, never done.
    pub fn try_run(
        &self,
        id: i64,
        module: &str,
        name: &str,
        input: &Value,
        who: For<'_>,
    ) -> Res<Ran> {
        let set = self.proposed(id)?;
        let info = set.info(module)?;
        let mut data = self.load(&copy(id))?;
        if data.is_empty() {
            data = self.load(DATA)?;
            self.prepare(&set.manifest, &mut data)?;
            for d in &info.does {
                let op = self.does(module, &d.name, who.person);
                self.operate(&set, &mut data, op, true, who.ask)?;
            }
            self.save(&copy(id), &data)?;
        }
        if info.function(name).is_none() && info.does.iter().any(|d| d.name == name) {
            let mut fresh = self.load(DATA)?;
            self.prepare(&set.manifest, &mut fresh)?;
            let op = self.does(module, name, who.person);
            return told(self.operate(&set, &mut fresh, op, false, who.ask)?);
        }
        let f = admit(&set, module, name, input, who.person)?;
        let op = self.call(module, name, input, who.person);
        let before = data.clone();
        let ran = told(self.operate(&set, &mut data, op, f.write, who.ask)?)?;
        if data != before {
            self.save(&copy(id), &data)?;
        }
        Ok(ran)
    }
}

/// Where it stands since when module `key` is given records.
pub fn since(key: &str) -> String {
    format!("since:{key}")
}
/// The copy of the records on which waiting proposal `id` is tried.
fn copy(id: i64) -> String {
    format!("try-{id}.sqlite")
}
/// The records from before version `n`.
fn kept(n: i64) -> String {
    format!("kept/{n}.sqlite")
}

/// No Jeeta behind the box.
fn nothing(_: &str, _: Value) -> Res<Value> {
    Err("Burada Jeeta okunamaz".into())
}

pub fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn fits(code: &str, tests: &str) -> Res<()> {
    if code.len().max(tests.len()) > MAX_CODE {
        return Err("Modül çok büyük, parçalara böl".into());
    }
    Ok(())
}

fn holds(needs: &[String], person: &Person) -> Res<()> {
    if person.may(needs) {
        Ok(())
    } else {
        Err(format!("Bunun için iznin yok: {}", needs.join(", ")))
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
    let f = f.ok_or_else(|| format!("Böyle bir iş yok: {module}.{name}"))?;
    holds(&f.needs, person)?;
    rules::check_input(input, &f.input)?;
    Ok(f)
}

/// Refuses steps that take a table, a column or a record away.
fn unharmed(p: &Prepared) -> Res<String> {
    let mut lost = Vec::new();
    for (table, columns, rows) in &p.before {
        match p.after.iter().find(|(t, ..)| t == table) {
            None => lost.push(format!("{table} tablosu siliniyor")),
            Some((_, now, n)) => {
                let gone = columns.iter().filter(|c| !now.contains(c));
                lost.extend(gone.map(|c| format!("{table}.{c} alanı siliniyor")));
                if n < rows {
                    lost.push(format!("{table}: {} kayıt kayboluyor", rows - n));
                }
            }
        }
    }
    if lost.is_empty() {
        let all: i64 = p.before.iter().map(|t| t.2).sum();
        Ok(format!("{all} kaydın hepsi yerinde"))
    } else {
        Err(lost.join("\n"))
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
        let warning = "Bunları kimse basmadan, kendiliğinden de yapabilir";
        report.warnings.push(warning.into());
    }
    if m.uses.iter().any(|t| reach(t) == Some(Reach::Contact)) {
        let warning = "Biri bastığında müşteriye ulaşabilir";
        report.warnings.push(warning.into());
    }
    for f in &m.functions {
        if let Some(o) = old.and_then(|o| o.function(&f.name))
            && o.needs.iter().any(|n| !f.needs.contains(n))
        {
            let warning = format!("Daha çok kişi yapabilecek: {}", f.about);
            report.warnings.push(warning);
        }
    }
    let screens = m.screens.iter().map(|s| ScreenName {
        name: s.name.clone(),
        title: s.title.clone(),
    });
    report.screens = screens.collect();
}

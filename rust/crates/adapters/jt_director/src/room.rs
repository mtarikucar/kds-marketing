//! One workspace's director on disk: what its modules are and were (`state.sqlite`), what they
//! keep (`data.sqlite`), a copy of that from before each change (`kept/`), and one per preview.
//! Everything here is synchronous and runs under the workspace's lock (`lib.rs`).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use jt_app::ports::flow::module_id_valid;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::engine::{Code, JeetaWrite, Ran, Reader, Records, Then, no_reader, operate};
use crate::manifest::{FunctionInfo, ModuleInfo};
use crate::rules;
use crate::{MIND, Reach};

const STATE: &str = "
create table if not exists versions(n integer primary key, at text not null, by text not null, title text not null, reason text not null, modules text not null, manifest text not null);
create table if not exists requests(id integer primary key, at text not null, by text not null, kind text not null, title text not null, reason text not null, payload text not null, report text, status text not null, decided_at text, decided_by text, note text);
create table if not exists findings(id integer primary key, key text unique not null, kind text not null, title text not null, detail text not null, count integer not null, seen integer not null, at text not null, status text not null);
create table if not exists learned(topic text primary key, text text not null, at text not null);
create table if not exists calls(id integer primary key, at text not null, person text not null, module text not null, fn text not null, input text not null, error text);
create table if not exists talk(id integer primary key, at text not null, by text not null, mine integer not null, text text not null, answers integer);
create table if not exists map(n integer primary key, key text unique not null, title text not null, how text not null, state text not null, count integer, gap text not null);
create table if not exists told(key text primary key, at text not null);
create table if not exists thoughts(id integer primary key, at text not null, title text not null, task text not null, follow text not null, proposal integer, done_at text);
create table if not exists kv(key text primary key, value text not null);";
const DATA: &str = "data.sqlite";
/// How many changes keep a copy of the records from before them.
const KEPT: i64 = 5;
/// The copies of the records on which a waiting change is tried: by the owner, and by an agent.
pub const PREVIEW: &str = "preview";
pub const LOOK: &str = "look";
/// How the director's own taking back of a proposal is written.
pub const TAKEN_BACK: &str = "taken_back";
/// How often a proposal and what corrects it are looked at before the owner speaks. What the look
/// before the last finds makes it smaller; what the last one finds the owner reads on the proposal.
const LOOKS: u8 = 3;
/// After so many things that happened the map is held against the records again.
const PASSED: usize = 50;
const MAX_CODE: usize = 200_000;
/// How many things the modules may give Claude to think about in a day, and how many of a proposal's
/// are thought about before the owner answers, so that its screens show what would come of it.
const THOUGHTS: i64 = 60;
const SAMPLES: usize = 3;
/// With this many proposals before the owner, the director brings no more by itself.
const ENOUGH: usize = 3;
/// How much of each a round begins with, in letters: Claude Code hands over at most 50,000 at once,
/// and of a longer answer nothing.
const LESSONS: usize = 14_000;
const SAID: usize = 700;
const TOLD: usize = 200;

pub type Res<T> = Result<T, String>;
fn sql<T>(r: rusqlite::Result<T>) -> Res<T> {
    r.map_err(|e| format!("Direktör kaydı okunamadı: {e}"))
}
fn file<T>(r: std::io::Result<T>) -> Res<T> {
    r.map_err(|e| format!("Direktör dosyası yazılamadı: {e}"))
}
fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Res<T> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

/// Who a module's code sees as its caller.
#[derive(Clone, Debug, Serialize)]
pub struct Person {
    pub id: Option<String>,
    pub name: String,
    pub role: Option<String>,
    #[serde(skip)]
    pub permissions: Vec<&'static str>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Version {
    pub n: i64,
    pub at: String,
    pub by: String,
    pub title: String,
    pub reason: String,
    #[serde(skip)]
    pub modules: Vec<Code>,
    #[serde(skip)]
    pub manifest: Vec<ModuleInfo>,
}

impl Version {
    pub fn info(&self, key: &str) -> Res<&ModuleInfo> {
        self.manifest
            .iter()
            .find(|m| m.key == key)
            .ok_or_else(|| format!("Modül yok: {key}"))
    }
    pub fn code(&self, key: &str) -> Option<&Code> {
        self.modules.iter().find(|m| m.key == key)
    }
}

/// A module an agent asks to add, change or (`code` empty) close.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Change {
    pub key: String,
    pub code: Option<String>,
    #[serde(default)]
    pub tests: String,
    #[serde(default)]
    pub findings: Vec<i64>,
    /// The step of the business's map it closes.
    #[serde(default)]
    pub step: Option<String>,
    /// The module as it was when the change was written: a yes holds only while it still is.
    #[serde(default)]
    pub old: Option<Code>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub ok: bool,
    pub title: String,
    pub place: Option<String>,
    pub steps: Vec<TrialStep>,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    pub screens: Vec<(String, String)>,
    /// What it does by itself, in the owner's words.
    #[serde(default)]
    pub does: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrialStep {
    pub step: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Request {
    pub id: i64,
    pub at: String,
    pub by: String,
    pub kind: String,
    pub title: String,
    pub reason: String,
    pub payload: Value,
    pub report: Option<Value>,
    pub status: String,
    pub decided_at: Option<String>,
    pub decided_by: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub count: i64,
    pub at: String,
    pub status: String,
}

/// Something said between the business and its director.
#[derive(Clone, Debug, Serialize)]
pub struct Said {
    pub id: i64,
    pub at: String,
    pub by: String,
    pub mine: bool,
    pub text: String,
}

/// How far the system carries one step of the business.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cover {
    /// It runs in Jeeta.
    Covered,
    /// Part of it is done by hand or somewhere else.
    Partial,
    /// Jeeta knows nothing of it.
    Missing,
    /// The director cannot see how it is done.
    Unseen,
}

/// One step of how the business really runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub key: String,
    pub title: String,
    /// Who or what does it, and where.
    pub how: String,
    pub state: Cover,
    /// How much work stands at this step now, when a record says so.
    #[serde(default)]
    pub count: Option<i64>,
    /// What the system does not carry; empty only for a covered step.
    #[serde(default)]
    pub gap: String,
}

impl Step {
    fn check(&self) -> Res<()> {
        let len = |t: &str| t.trim().chars().count();
        if !module_id_valid(&self.key) {
            return Err(format!(
                "{}: key küçük harf, rakam, tire ve alt çizgiden oluşmalı",
                self.key
            ));
        }
        if !(1..=40).contains(&len(&self.title)) || !(1..=160).contains(&len(&self.how)) {
            return Err(format!("{}: title 1-40, how 1-160 harf olmalı", self.key));
        }
        if len(&self.gap) > 200 || (self.state != Cover::Covered && len(&self.gap) == 0) {
            return Err(format!(
                "{}: gap en çok 200 harfle neyin eksik olduğunu söylemeli",
                self.key
            ));
        }
        Ok(())
    }
}

/// What a trial left behind when it went well.
pub struct Tried {
    pub report: Report,
    pub modules: Vec<Code>,
    pub manifest: Vec<ModuleInfo>,
}

pub struct Room {
    dir: PathBuf,
    state: Connection,
    pub now: String,
}

impl Room {
    pub fn open(dir: &Path, now: String) -> Res<Room> {
        file(std::fs::create_dir_all(dir.join("kept")))?;
        let state = sql(Connection::open(dir.join("state.sqlite")))?;
        sql(state.execute_batch(STATE))?;
        Ok(Room {
            dir: dir.to_owned(),
            state,
            now,
        })
    }

    fn records(&self, name: &str) -> Res<Records> {
        sql(Records::open(&self.dir.join(name)))
    }
    fn copy(&self, from: &str, to: &str) -> Res<()> {
        drop(self.records(from)?);
        file(std::fs::copy(self.dir.join(from), self.dir.join(to))).map(|_| ())
    }
    fn forget(&self, name: &str) {
        let _ = std::fs::remove_file(self.dir.join(name));
    }

    // ---- small stores ----
    pub fn get(&self, key: &str) -> Res<Option<String>> {
        sql(self
            .state
            .query_row("select value from kv where key=?", [key], |r| r.get(0))
            .optional())
    }
    pub fn set(&self, key: &str, value: &str) -> Res<()> {
        sql(self
            .state
            .execute("insert or replace into kv values(?,?)", [key, value]))
        .map(|_| ())
    }
    /// What the director understood about this business. It outlives every conversation.
    pub fn learn(&self, topic: &str, text: &str) -> Res<()> {
        let topic: String = topic.trim().chars().take(200).collect();
        if topic.is_empty() {
            return Err("Konu boş olamaz".into());
        }
        if text.trim().is_empty() {
            return sql(self
                .state
                .execute("delete from learned where topic=?", [topic]))
            .map(|_| ());
        }
        let others: i64 = sql(self.state.query_row(
            "select count(*) from learned where topic<>?",
            [&topic],
            |r| r.get(0),
        ))?;
        if others >= 100 {
            return Err("100 konu dolu; benzer konuları birleştir".into());
        }
        let text: String = text.chars().take(3_000).collect();
        sql(self.state.execute(
            "insert or replace into learned values(?,?,?)",
            [&topic, &text, &self.now],
        ))
        .map(|_| ())
    }
    pub fn learned(&self) -> Res<Vec<Value>> {
        self.rows("select topic, text, at from learned order by at desc", |r| {
            Ok(json!({"topic": r.get::<_, String>(0)?, "text": r.get::<_, String>(1)?, "at": r.get::<_, String>(2)?}))
        })
    }
    /// Where things stand, short enough to be read at once: the newest lessons whole, of the others
    /// the topic, and the end of what was said and noticed.
    pub fn stands(&self) -> Res<Value> {
        let mut room = LESSONS;
        let mut learned = self.learned()?;
        for l in &mut learned {
            let long = l["text"].as_str().unwrap_or_default().chars().count();
            if long > room {
                (room, l["text"]) = (0, Value::Null);
            }
            room = room.saturating_sub(long);
        }
        let mut talk = self.talk(12)?;
        talk.iter_mut().for_each(|t| t.text = short(&t.text, SAID));
        let mut findings = self.findings("status='open'")?;
        let open = findings.len();
        findings.truncate(20);
        for f in &mut findings {
            (f.title, f.detail) = (short(&f.title, TOLD), short(&f.detail, TOLD));
        }
        let briefs = |filter: &str, n: usize| -> Res<Vec<Value>> {
            Ok(self
                .requests(filter)?
                .iter()
                .take(n)
                .map(crate::brief)
                .collect())
        };
        Ok(json!({
            "now": self.now, "map": self.map()?, "map_first": self.first()?, "map_at": self.get("map_at")?,
            "learned": learned, "findings": findings, "findings_open": open, "talk": talk,
            "waiting": briefs("status='waiting'", 10)?,
            "decided": briefs("status in ('live','accepted','refused')", 10)?,
        }))
    }
    /// What the last look at a proposal found; `None` before one was finished.
    pub fn faults(&self, id: i64) -> Res<Option<String>> {
        self.get(&format!("goz:{id}"))
    }
    pub fn looked(&self, id: i64, faults: &str) -> Res<()> {
        // What that look tried stays out of the next one.
        self.forget(&format!("{LOOK}-{id}.sqlite"));
        self.set(&format!("goz:{id}"), &short(faults.trim(), 6_000))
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

    /// Something worth the director's thought. One that was handled opens again only when what is
    /// behind it (`seen`) moved on.
    pub fn find(
        &self,
        key: &str,
        kind: &str,
        title: &str,
        detail: &str,
        count: usize,
        seen: i64,
    ) -> Res<()> {
        let cut = |s: &str, n| s.chars().take(n).collect::<String>();
        sql(self.state.execute(
            "insert into findings(key,kind,title,detail,count,seen,at,status) values(?1,?2,?3,?4,?5,?6,?7,'open')
             on conflict(key) do update set title=?3, detail=?4, count=?5, seen=?6, at=?7,
               status=case when status='closed' or status='live' then 'open' else status end
             where ?6 > seen",
            params![cut(key, 300), kind, cut(title, 300), cut(detail, 2_000), count as i64, seen, self.now],
        )).map(|_| ())
    }
    pub fn findings(&self, filter: &str) -> Res<Vec<Finding>> {
        self.rows(&format!("select id,kind,title,detail,count,at,status from findings where {filter} order by id desc limit 60"), |r| {
            Ok(Finding { id: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, detail: r.get(3)?, count: r.get(4)?, at: r.get(5)?, status: r.get(6)? })
        })
    }
    pub fn mark(&self, ids: &[i64], status: &str) -> Res<()> {
        for id in ids {
            sql(self.state.execute(
                "update findings set status=? where id=?",
                params![status, id],
            ))?;
        }
        Ok(())
    }

    // ---- versions ----
    pub fn version(&self, n: Option<i64>) -> Res<Version> {
        let found = sql(self.state.query_row(
            "select n,at,by,title,reason,modules,manifest from versions where n=ifnull(?,(select max(n) from versions))",
            [n],
            |r| Ok((Version { n: r.get(0)?, at: r.get(1)?, by: r.get(2)?, title: r.get(3)?, reason: r.get(4)?, ..Version::default() }, r.get::<_, String>(5)?, r.get::<_, String>(6)?)),
        ).optional())?;
        let Some((mut v, modules, manifest)) = found else {
            return Ok(Version::default());
        };
        (v.modules, v.manifest) = (parse(&modules)?, parse(&manifest)?);
        Ok(v)
    }
    pub fn versions(&self) -> Res<Vec<Version>> {
        self.rows(
            "select n,at,by,title,reason from versions order by n desc limit 50",
            |r| {
                Ok(Version {
                    n: r.get(0)?,
                    at: r.get(1)?,
                    by: r.get(2)?,
                    title: r.get(3)?,
                    reason: r.get(4)?,
                    ..Version::default()
                })
            },
        )
    }

    /// Modules of their own that stood here once and were taken back.
    pub fn gone(&self) -> Res<Vec<String>> {
        let now = self.version(None)?;
        let all: Vec<String> = self.rows("select manifest from versions", |r| r.get(0))?;
        let mut keys: Vec<String> = all
            .iter()
            .flat_map(|m| serde_json::from_str::<Vec<ModuleInfo>>(m).unwrap_or_default())
            .filter(|m| m.place.is_none() && now.info(&m.key).is_err())
            .map(|m| m.key)
            .collect();
        keys.sort();
        keys.dedup();
        Ok(keys)
    }

    // ---- how the business runs ----

    /// The steps of the business as the director found them, in the order the work goes.
    pub fn map(&self) -> Res<Vec<Step>> {
        self.rows(
            "select key,title,how,state,count,gap from map order by n",
            |r| {
                Ok(Step {
                    key: r.get(0)?,
                    title: r.get(1)?,
                    how: r.get(2)?,
                    state: parse(&format!("\"{}\"", r.get::<_, String>(3)?))
                        .unwrap_or(Cover::Unseen),
                    count: r.get(4)?,
                    gap: r.get(5)?,
                })
            },
        )
    }
    /// The steps to close, the one that hurts the business most first, by the director's own judgement.
    pub fn first(&self) -> Res<Vec<String>> {
        Ok(self
            .get("map_first")?
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default())
    }
    /// Replaces the whole map. `sees` is what could be read when it was drawn.
    pub fn draw(&self, steps: &[Step], first: &[String], sees: &str) -> Res<()> {
        for (i, s) in steps.iter().enumerate() {
            s.check()?;
            if steps[..i].iter().any(|o| o.key == s.key) {
                return Err(format!("{} iki kez yazılmış", s.key));
            }
        }
        if !(2..=20).contains(&steps.len()) {
            return Err("Harita 2 ile 20 adım arasında olmalı".into());
        }
        let open = |s: &&Step| s.state != Cover::Covered;
        let (named, lacking) = (
            first.iter().collect::<BTreeSet<_>>(),
            steps.iter().filter(open).map(|s| &s.key).collect(),
        );
        if named != lacking || first.len() != lacking.len() {
            return Err(
                "first, covered olmayan bütün adımların key değerini bir kez saymalı".into(),
            );
        }
        let all = sql(self.state.unchecked_transaction())?;
        sql(all.execute("delete from map", []))?;
        for s in steps {
            let state = json!(s.state);
            sql(all.execute(
                "insert into map(key,title,how,state,count,gap) values(?,?,?,?,?,?)",
                params![
                    s.key,
                    s.title.trim(),
                    s.how.trim(),
                    state.as_str(),
                    s.count,
                    s.gap.trim()
                ],
            ))?;
        }
        sql(all.commit())?;
        self.set("map_first", &json!(first).to_string())?;
        self.set("map_sees", sees)?;
        self.set("passed", "0")?;
        self.set("map_at", &self.now)
    }
    /// What the director owes the business although nobody asked and nothing happened: to have what
    /// it put before the owner looked at by other eyes than those that wrote it and to correct what
    /// those find, to find out how it runs, then to close each step the system does not carry, the one that hurts most
    /// first. Each is given once, a step again when its state changes. While enough waits for the owner
    /// only that first one is given: lesser things must not stand in its way.
    pub fn duty(&self, sees: &str) -> Res<Option<Value>> {
        let (map, order) = (self.map()?, self.first()?);
        let take = |key: String| -> Res<bool> {
            let new = self.untold(std::slice::from_ref(&key))?[0];
            if new {
                self.tell(std::slice::from_ref(&key))?;
                self.set("duty", &key)?;
            }
            Ok(new)
        };
        let waiting = self.requests("status='waiting'")?;
        for q in waiting.iter().rev() {
            let looks: u8 = self
                .get(&checks(q))?
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            if looks >= LOOKS {
                continue;
            }
            let idea = q.kind == "idea";
            let told = json!({
                "id": q.id, "kind": q.kind, "title": q.title, "reason": q.reason, "module": q.payload["key"],
                "first_step": q.payload["first_step"], "measure": q.payload["measure"],
                "does": if idea { Value::Null } else { q.report.as_ref().map_or(Value::Null, |r| r["does"].clone()) },
            });
            // Its screens are not complete before Claude has done what it gave it.
            if self.thinks(&format!("proposal={}", q.id))?.is_some() {
                continue;
            }
            if take(format!("bak:{}", q.id))? {
                self.set(&checks(q), &(looks + 1).to_string())?;
                self.forget(&format!("{LOOK}-{}.sqlite", q.id));
                return Ok(Some(json!({ "check": told })));
            }
            let faults = self.faults(q.id)?.unwrap_or_default();
            if !faults.is_empty() && take(format!("duzelt:{}", q.id))? {
                return Ok(Some(
                    json!({"fix": told, "faults": faults, "smaller": looks + 1 == LOOKS}),
                ));
            }
        }
        if (self.get("map_first")?.is_none() || self.get("map_sees")?.as_deref() != Some(sees))
            && take(format!("harita:{sees}"))?
        {
            return Ok(Some(json!({"learn": true, "again": !map.is_empty()})));
        }
        // Once for each time so much happened, until the map is written anew.
        let (passed, at) = (self.passed()?, self.get("map_at")?.unwrap_or_default());
        if passed >= PASSED && take(format!("gecti:{at}:{}", passed / PASSED))? {
            return Ok(Some(json!({ "passed": passed })));
        }
        let many = if waiting.len() >= ENOUGH {
            1
        } else {
            order.len()
        };
        for key in &order[..many.min(order.len())] {
            let Some(s) = map.iter().find(|s| s.key == *key) else {
                continue;
            };
            if !waiting.iter().any(|q| q.payload["step"] == s.key.as_str())
                && take(format!("adim:{}:{}", s.key, json!(s.state)))?
            {
                // What closes it now is a new attempt, looked at as often as any.
                self.set(&format!("bakis:{}", s.key), "0")?;
                let before = self.before(2, |q| q.payload["step"] == s.key.as_str())?;
                return Ok(Some(json!({ "close": s, "before": before })));
            }
        }
        if waiting.is_empty() && !order.is_empty() && self.whole(&take)? {
            for key in &order {
                self.set(&format!("bakis:{key}"), "0")?;
            }
            let open: Vec<_> = map.iter().filter(|s| order.contains(&s.key)).collect();
            return Ok(Some(
                json!({ "open": open, "before": self.before(6, |_| true)? }),
            ));
        }
        Ok(None)
    }
    /// Every step had its turn and some stand open: what holds them back together is owed after
    /// each word or no of the owner and each version, and again after what came of it was taken
    /// back, a few times.
    fn whole(&self, take: &impl Fn(String) -> Res<bool>) -> Res<bool> {
        let n = |text: &str| sql(self.state.query_row(text, [], |r| r.get::<_, i64>(0)));
        let since = format!(
            "kok:{}:{}:{}:",
            n("select ifnull(max(n),0) from versions")?,
            n("select ifnull(max(id),0) from talk where mine=0")?,
            n("select count(*) from requests where status='refused'")?,
        );
        let given = sql(self.state.query_row(
            "select count(*) from told where key like ?||'%'",
            [&since],
            |r| r.get::<_, i64>(0),
        ))?;
        let back = n(&format!(
            "select count(*) from requests where status='{TAKEN_BACK}'"
        ))?;
        Ok(given < i64::from(LOOKS) && take(format!("{since}{back}"))?)
    }
    /// What the director itself tried and took back, the last first: a new attempt goes on from
    /// there. The owner's own no is not among them; it stands in the decisions.
    fn before(&self, n: usize, about: impl Fn(&Request) -> bool) -> Res<Vec<Value>> {
        let tried = self.requests(&format!("status='{TAKEN_BACK}' and kind='module'"))?;
        Ok(tried
            .iter()
            .filter(|q| about(q))
            .take(n)
            .map(|q| json!({"id": q.id, "step": q.payload["step"], "module": q.payload["key"], "title": q.title, "why": q.note}))
            .collect())
    }
    fn passed(&self) -> Res<usize> {
        Ok(self
            .get("passed")?
            .and_then(|n| n.parse().ok())
            .unwrap_or(0))
    }
    /// So many more things happened since the map was drawn.
    pub fn pass(&self, n: usize) -> Res<()> {
        self.set("passed", &(self.passed()? + n).to_string())
    }
    /// The last duty was not done: it is given again.
    pub fn undone(&self) -> Res<()> {
        let key = self.get("duty")?.unwrap_or_default();
        // A look that did not take place does not count.
        if let Some(id) = key.strip_prefix("bak:") {
            for q in self.requests(&format!("id={}", id.parse::<i64>().unwrap_or_default()))? {
                let looks = self.get(&checks(&q))?.and_then(|n| n.parse::<u8>().ok());
                self.set(
                    &checks(&q),
                    &looks.unwrap_or(1).saturating_sub(1).to_string(),
                )?;
            }
        }
        sql(self.state.execute("delete from told where key=?", [key])).map(drop)
    }

    // ---- requests ----
    #[allow(clippy::too_many_arguments)]
    pub fn ask(
        &self,
        by: &str,
        kind: &str,
        title: &str,
        reason: &str,
        payload: &Value,
        report: Option<&Report>,
        status: &str,
    ) -> Res<i64> {
        let report = report.map(|r| json!(r).to_string());
        sql(self.state.execute(
            "insert into requests(at,by,kind,title,reason,payload,report,status) values(?,?,?,?,?,?,?,?)",
            params![self.now, by, kind, title, reason, payload.to_string(), report, status],
        ))?;
        Ok(self.state.last_insert_rowid())
    }
    pub fn requests(&self, filter: &str) -> Res<Vec<Request>> {
        self.rows(&format!("select id,at,by,kind,title,reason,payload,report,status,decided_at,decided_by,note from requests where {filter} order by id desc limit 50"), |r| {
            let json = |i| r.get::<_, Option<String>>(i).map(|t| t.and_then(|t| serde_json::from_str(&t).ok()));
            Ok(Request {
                id: r.get(0)?, at: r.get(1)?, by: r.get(2)?, kind: r.get(3)?, title: r.get(4)?, reason: r.get(5)?,
                payload: json(6)?.unwrap_or(Value::Null), report: json(7)?, status: r.get(8)?,
                decided_at: r.get(9)?, decided_by: r.get(10)?, note: r.get(11)?,
            })
        })
    }
    pub fn waiting(&self, id: i64) -> Res<Request> {
        let r = self
            .requests(&format!("id={id}"))?
            .pop()
            .ok_or_else(|| format!("Öneri yok: {id}"))?;
        if r.status != "waiting" {
            return Err("Bu öneri zaten sonuçlanmış".into());
        }
        Ok(r)
    }
    pub fn settle(
        &self,
        id: i64,
        status: &str,
        by: &str,
        note: &str,
        report: Option<&Report>,
    ) -> Res<()> {
        sql(self.state.execute(
            "update requests set status=?, decided_at=?, decided_by=?, note=?, report=ifnull(?,report) where id=?",
            params![status, self.now, by, note, report.map(|r| json!(r).to_string()), id],
        ))?;
        for copy in [PREVIEW, LOOK] {
            self.forget(&format!("{copy}-{id}.sqlite"));
        }
        // Nobody waits for these any more; their numbers are never given to others.
        sql(self.state.execute(
            "update thoughts set done_at=? where proposal=? and done_at is null",
            params![self.now, id],
        ))?;
        // The owner has spoken, so what comes next about it is looked at anew.
        if status != TAKEN_BACK {
            let q = self.requests(&format!("id={id}"))?;
            for q in &q {
                self.set(&checks(q), "0")?;
            }
        }
        Ok(())
    }

    // ---- running ----
    /// Runs a function of `modules` over the records in `data`.
    #[allow(clippy::too_many_arguments)]
    fn call(
        &self,
        data: &str,
        modules: &[Code],
        info: &ModuleInfo,
        f: &FunctionInfo,
        input: &Value,
        person: &Person,
        reader: &Reader,
    ) -> Res<Ran> {
        let args = json!({"module": info.key, "fn": f.name, "input": input, "person": person, "now": self.now});
        self.records(data)?.within(f.write, |r| {
            parse(&operate(r, modules, false, "call", &args, reader)?.to_string())
        })
    }

    fn admit<'a>(
        v: &'a Version,
        module: &str,
        name: &str,
        input: &Value,
        person: &Person,
    ) -> Res<(&'a ModuleInfo, &'a FunctionInfo)> {
        let info = v.info(module)?;
        let f = info
            .function(name)
            .filter(|f| !f.internal)
            .ok_or_else(|| format!("Böyle bir iş yok: {module}.{name}"))?;
        holds(&f.needs, person)?;
        rules::check_input(input, &f.input)?;
        Ok((info, f))
    }

    pub fn run(
        &self,
        module: &str,
        name: &str,
        input: &Value,
        person: &Person,
        reader: &Reader,
    ) -> Res<Ran> {
        let v = self.version(None)?;
        let out = Self::admit(&v, module, name, input, person)
            .and_then(|(info, f)| self.call(DATA, &v.modules, info, f, input, person, reader));
        let line: String = input.to_string().chars().take(2_000).collect();
        sql(self.state.execute(
            "insert into calls(at,person,module,fn,input,error) values(?,?,?,?,?,?)",
            params![
                self.now,
                person.name,
                module,
                name,
                line,
                out.as_ref().err()
            ],
        ))?;
        if let Err(e) = &out {
            let n: i64 = sql(self.state.query_row(
                "select count(*) from calls where module=? and fn=? and error=?",
                params![module, name, e],
                |r| r.get(0),
            ))?;
            if n >= 2 {
                self.find(
                    &format!("hata:{module}.{name}:{e}"),
                    "hata",
                    &format!("Hata tekrarlıyor: {module}.{name}"),
                    e,
                    n as usize,
                    self.state.last_insert_rowid(),
                )?;
            }
        }
        out
    }

    /// A module's own follow-up step, told how something it asked of Jeeta went.
    pub fn follow(
        &self,
        module: &str,
        name: &str,
        input: &Value,
        person: &Person,
        reader: &Reader,
    ) -> Res<Ran> {
        let v = self.version(None)?;
        let info = v.info(module)?;
        let f = info
            .function(name)
            .ok_or_else(|| format!("Böyle bir iş yok: {module}.{name}"))?;
        self.call(DATA, &v.modules, info, f, input, person, reader)
    }

    pub fn screen(&self, module: &str, name: &str, person: &Person) -> Res<Value> {
        show(&self.version(None)?, module, name, person)
    }

    /// One record or event given to a module that acts on its kind.
    pub fn event(
        &self,
        module: &str,
        kind: &str,
        data: &Value,
        person: &Person,
        reader: &Reader,
    ) -> Res<Ran> {
        let v = self.version(None)?;
        let args = json!({"module": module, "event": kind, "data": data, "person": person, "now": self.now});
        self.records(DATA)?.within(true, |r| {
            parse(&operate(r, &v.modules, false, "event", &args, reader)?.to_string())
        })
    }

    /// One of the things a module does by itself. Unless `keep`, nothing of it stays: only what it
    /// would ask of Jeeta is told.
    #[allow(clippy::too_many_arguments)]
    fn by_itself(
        &self,
        data: &str,
        modules: &[Code],
        m: &ModuleInfo,
        name: &str,
        person: &Person,
        reader: &Reader,
        keep: bool,
    ) -> Res<Ran> {
        let args = json!({"module": m.key, "name": name, "person": person, "now": self.now});
        self.records(data)?.within(keep, |r| {
            parse(&operate(r, modules, false, "does", &args, reader)?.to_string())
        })
    }
    pub fn does(&self, module: &str, name: &str, person: &Person, reader: &Reader) -> Res<Ran> {
        let v = self.version(None)?;
        self.by_itself(
            DATA,
            &v.modules,
            v.info(module)?,
            name,
            person,
            reader,
            true,
        )
    }
    /// What a proposed module would ask of Jeeta by itself today.
    pub fn would_do(
        &self,
        id: i64,
        module: &str,
        name: &str,
        person: &Person,
        reader: &dyn Fn(&ModuleInfo) -> Reader,
    ) -> Res<Ran> {
        const WOULD: &str = "would.sqlite";
        let v = self.proposed(id)?;
        let m = v.info(module)?;
        self.ready(&v, WOULD)?;
        let ran = self.by_itself(WOULD, &v.modules, m, name, person, &reader(m), false);
        self.forget(WOULD);
        ran
    }

    /// What the modules' own watches see right now.
    pub fn watch(&self, person: &Person, reader: &dyn Fn(&ModuleInfo) -> Reader) -> Res<()> {
        let v = self.version(None)?;
        let before = self.alerts()?;
        let mut alerts = Vec::new();
        for m in &v.manifest {
            for name in &m.watch {
                let of = |a: &&Value| a["module"] == m.key && a["watch"] == *name;
                match self.look(DATA, &v.modules, m, name, person, &reader(m)) {
                    Ok(found) => {
                        for f in found {
                            // Since when it is so, however often it is seen.
                            let old = before.iter().filter(of).find(|a| a["key"] == f["key"]);
                            let at = old.map_or_else(|| json!(self.now), |a| a["at"].clone());
                            alerts.push(json!({
                                "module": m.key, "watch": name, "key": f["key"], "title": f["title"],
                                "detail": f["detail"], "open": f["open"], "at": at,
                            }));
                            let text = |k: &str| f[k].as_str().unwrap_or_default().to_owned();
                            let mark = text("detail")
                                .bytes()
                                .fold(5381_i64, |h, b| h.wrapping_mul(33) ^ i64::from(b))
                                .unsigned_abs()
                                >> 2;
                            let key = format!("izleme:{}.{name}:{}", m.key, text("key"));
                            // Its words are what moves such a finding on, not a count.
                            let seen = match self.get(&key)? {
                                Some(old) if old == mark.to_string() => continue,
                                Some(_) | None => self.version_of_words()?,
                            };
                            self.set(&key, &mark.to_string())?;
                            self.find(&key, "izleme", &text("title"), &text("detail"), 1, seen)?;
                        }
                    }
                    Err(e) => {
                        // Not seen is not over.
                        alerts.extend(before.iter().filter(of).cloned());
                        self.find(
                            &format!("hata:{}.{name}", m.key),
                            "hata",
                            &format!("{} kendi izlemesinde takılıyor", m.title),
                            &e,
                            1,
                            self.version_of_words()?,
                        )?;
                    }
                }
            }
        }
        self.set("alerts", &json!(alerts).to_string())
    }
    /// What the modules' watches see right now, for the owner: gone as soon as it is over, whatever
    /// the director made of it.
    pub fn alerts(&self) -> Res<Vec<Value>> {
        self.get("alerts")?
            .map_or(Ok(Vec::new()), |a| parse(&a))
            .map(first_of_each)
    }
    /// A number that only grows, for findings that have no ledger entry behind them.
    fn version_of_words(&self) -> Res<i64> {
        let n = self
            .get("words")?
            .and_then(|n| n.parse::<i64>().ok())
            .unwrap_or(0)
            + 1;
        self.set("words", &n.to_string())?;
        Ok(n)
    }
    fn look(
        &self,
        data: &str,
        modules: &[Code],
        m: &ModuleInfo,
        name: &str,
        person: &Person,
        reader: &Reader,
    ) -> Res<Vec<Value>> {
        let args = json!({"module": m.key, "name": name, "person": person, "now": self.now});
        self.records(data)?.within(false, |r| {
            parse(&operate(r, modules, false, "watch", &args, reader)?.to_string())
        })
    }

    // ---- what a module gives Claude to think about ----

    /// Keeps what a run asked of Claude until it is answered; `proposal`: one that only waits.
    pub fn think(&self, title: &str, w: &JeetaWrite, proposal: Option<i64>) -> Res<()> {
        let task = w.args["is"].as_str().unwrap_or_default().trim();
        if task.is_empty() || task.chars().count() > 6_000 {
            return Err("Claude'a verilen iş (is) 1 ile 6000 harf arasında olmalı".into());
        }
        let Some(then) = &w.then else {
            return Err("Claude'un cevabını alacak işlevi de yaz: { module, fn, with }".into());
        };
        let day = self.now.get(..10).unwrap_or_default();
        let today: i64 = sql(self.state.query_row(
            "select count(*) from thoughts where proposal is null and substr(at,1,10)=?",
            [day],
            |r| r.get(0),
        ))?;
        if proposal.is_none() && today >= THOUGHTS {
            return Err(format!(
                "Claude'a bir günde en çok {THOUGHTS} iş verilebilir"
            ));
        }
        sql(self.state.execute(
            "insert into thoughts(at,title,task,follow,proposal) values(?,?,?,?,?)",
            params![self.now, title, task, json!(then).to_string(), proposal],
        ))
        .map(drop)
    }
    /// The oldest of `filter` that Claude has not answered. It is given until it is answered: one
    /// that was cut off is begun again.
    pub fn thinks(&self, filter: &str) -> Res<Option<Value>> {
        let text = format!(
            "select id,title,task from thoughts where done_at is null and {filter} order by id limit 1"
        );
        Ok(self
            .rows(&text, |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "module": r.get::<_, String>(1)?, "task": r.get::<_, String>(2)?}))
            })?
            .pop())
    }
    /// Gives the module Claude's answer. What it then asks for is told, with its name, unless it is
    /// only proposed: there the answer stays in the copy the owner tries.
    pub fn thought(
        &self,
        id: i64,
        answer: Result<String, String>,
        person: &Person,
        reader: &dyn Fn(&ModuleInfo) -> Reader,
    ) -> Res<Option<(String, Ran)>> {
        let found = sql(self
            .state
            .query_row(
                "select follow,proposal from thoughts where id=? and done_at is null",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)),
            )
            .optional())?;
        let Some((follow, proposal)) = found else {
            return Ok(None);
        };
        sql(self.state.execute(
            "update thoughts set done_at=? where id=?",
            params![self.now, id],
        ))?;
        let then: Then = parse(&follow)?;
        let input = then.told(answer.map(Value::String));
        let Some(proposal) = proposal else {
            let v = self.version(None)?;
            let reader = reader(v.info(&then.module)?);
            let ran = self.follow(&then.module, &then.function, &input, person, &reader)?;
            return Ok(Some((then.module, ran)));
        };
        let v = self.proposed(proposal)?;
        let info = v.info(&then.module)?;
        let f = info
            .function(&then.function)
            .ok_or_else(|| format!("Böyle bir iş yok: {}.{}", then.module, then.function))?;
        let data = format!("{PREVIEW}-{proposal}.sqlite");
        self.call(&data, &v.modules, info, f, &input, person, &reader(info))?;
        self.forget(&format!("{LOOK}-{proposal}.sqlite"));
        Ok(None)
    }
    /// Has Claude do the first few things a proposed module would give it, for the owner's trial.
    pub fn sample(
        &self,
        id: i64,
        module: &str,
        person: &Person,
        reader: &dyn Fn(&ModuleInfo) -> Reader,
    ) -> Res<()> {
        let v = self.proposed(id)?;
        let m = v.info(module)?;
        if !m.thinks() {
            return Ok(());
        }
        let data = format!("{PREVIEW}-{id}.sqlite");
        self.ready(&v, &data)?;
        let mut given = 0;
        for d in &m.does {
            let ran = self.by_itself(&data, &v.modules, m, &d.name, person, &reader(m), true)?;
            for w in ran.writes.iter().filter(|w| w.tool == MIND) {
                if given < SAMPLES {
                    self.think(&m.title, w, Some(id))?;
                    given += 1;
                }
            }
        }
        Ok(())
    }

    // ---- the conversation, and what happened meanwhile ----

    /// Keeps something said: by the owner, or (`mine`) by the director, up to which message it
    /// answers.
    pub fn say(&self, by: &str, mine: bool, text: &str, answers: Option<i64>) -> Res<i64> {
        sql(self.state.execute(
            "insert into talk(at,by,mine,text,answers) values(?,?,?,?,?)",
            params![self.now, by, mine, text, answers],
        ))?;
        Ok(self.state.last_insert_rowid())
    }
    /// The last `n` things said, the oldest first.
    pub fn talk(&self, n: usize) -> Res<Vec<Said>> {
        self.said(&format!(
            "id in (select id from talk order by id desc limit {n})"
        ))
    }
    /// How much of what the director said the owner has not seen; before the first time, what it
    /// said in the last day.
    pub fn unread(&self) -> Res<i64> {
        let seen = self.get("read")?.and_then(|n| n.parse::<i64>().ok());
        sql(self.state.query_row(
            "select count(*) from talk where mine=1 and id>ifnull(?1,0)
             and (?1 is not null or julianday(at)>julianday(?2)-1)",
            params![seen, self.now],
            |r| r.get(0),
        ))
    }
    /// The owner has seen what was said up to now.
    pub fn read_all(&self) -> Res<()> {
        let last: i64 = sql(self
            .state
            .query_row("select ifnull(max(id),0) from talk", [], |r| r.get(0)))?;
        self.set("read", &last.to_string())
    }
    /// What the director has not answered yet.
    pub fn unanswered(&self) -> Res<Vec<Said>> {
        self.said("mine=0 and id>(select ifnull(max(answers),0) from talk)")
    }
    fn said(&self, filter: &str) -> Res<Vec<Said>> {
        self.rows(
            &format!("select id,at,by,mine,text from talk where {filter} order by id"),
            |r| {
                Ok(Said {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    by: r.get(2)?,
                    mine: r.get(3)?,
                    text: r.get(4)?,
                })
            },
        )
    }

    /// Of `keys`, those the director was not told of. Told once, a thing stays told.
    pub fn untold(&self, keys: &[String]) -> Res<Vec<bool>> {
        let mut told = sql(self.state.prepare("select 1 from told where key=?"))?;
        keys.iter()
            .map(|k| sql(told.exists([k])).map(|t| !t))
            .collect()
    }
    pub fn tell(&self, keys: &[String]) -> Res<()> {
        for key in keys {
            sql(self
                .state
                .execute("insert or replace into told values(?,?)", [key, &self.now]))?;
        }
        Ok(())
    }

    // ---- changing ----
    pub fn read(&self, key: &str, proposal: Option<i64>) -> Res<Value> {
        if let Some(id) = proposal {
            let q = self.requests(&format!("id={id}"))?.pop();
            let q = q.ok_or_else(|| format!("Öneri yok: {id}"))?.payload;
            return Ok(
                json!({"key": q["key"], "code": q["code"], "tests": q["tests"], "proposal": id}),
            );
        }
        let v = self.version(None)?;
        let m = v.code(key).ok_or_else(|| format!("Modül yok: {key}"))?;
        Ok(json!({"key": key, "code": m.code, "tests": m.tests, "version": v.n}))
    }

    /// Tries `change` on a copy of everything; nothing of the workspace's own is touched.
    pub fn attempt(
        &self,
        change: &Change,
        person: &Person,
        reach: &dyn Fn(&str) -> Option<Reach>,
        reader: &dyn Fn(&ModuleInfo) -> Reader,
    ) -> Res<Tried> {
        if change
            .code
            .as_deref()
            .unwrap_or_default()
            .len()
            .max(change.tests.len())
            > MAX_CODE
        {
            return Err("Modül çok büyük, parçalara böl".into());
        }
        let now = self.version(None)?;
        let mut modules = now.modules.clone();
        match (
            &change.code,
            modules.iter_mut().find(|m| m.key == change.key),
        ) {
            (Some(code), Some(m)) => (m.code, m.tests) = (code.clone(), change.tests.clone()),
            (Some(code), None) => modules.push(Code {
                key: change.key.clone(),
                code: code.clone(),
                tests: change.tests.clone(),
            }),
            (None, Some(_)) => modules.retain(|m| m.key != change.key),
            (None, None) => return Err(format!("Modül yok: {}", change.key)),
        }
        const TRIAL: &str = "trial.sqlite";
        const BLANK: &str = "trial-blank.sqlite";
        self.copy(DATA, TRIAL)?;
        self.forget(BLANK);
        let mut manifest: Vec<ModuleInfo> = Vec::new();
        let mut report = Report::default();
        let old = now.manifest.iter().find(|m| m.key == change.key);
        {
            let mut step = |name: &str, run: &mut dyn FnMut() -> Res<String>| {
                if report.steps.iter().all(|s| s.ok) {
                    let (ok, detail) = match run() {
                        Ok(d) => (true, d),
                        Err(e) => (false, e.chars().take(1_500).collect()),
                    };
                    report.steps.push(TrialStep {
                        step: name.into(),
                        ok,
                        detail,
                    });
                }
            };
            step("Kod açılıyor", &mut || {
                manifest = describe(&modules)?;
                for m in &manifest {
                    m.check(reach)?;
                }
                if change.code.is_some() && self.list_tests(&modules, &change.key)? == 0 {
                    return Err("Modülün en az bir testi olmalı".into());
                }
                Ok(format!("{} bölüm birlikte açıldı", manifest.len()))
            });
            step("Bütün testler", &mut || {
                migrate(&self.records(BLANK)?, &manifest)?;
                self.tests(BLANK, &modules)
            });
            step("Kayıtların kopyasında", &mut || {
                let records = self.records(TRIAL)?;
                let before = records.shape()?;
                migrate(&records, &manifest)?;
                let after = records.shape()?;
                let mut lost = Vec::new();
                for (table, columns, rows) in &before {
                    match after.iter().find(|(t, ..)| t == table) {
                        None => lost.push(format!("{table} tablosu siliniyor")),
                        Some((_, now, n)) => {
                            lost.extend(
                                columns
                                    .iter()
                                    .filter(|c| !now.contains(c))
                                    .map(|c| format!("{table}.{c} alanı siliniyor")),
                            );
                            if n < rows {
                                lost.push(format!("{table}: {} kayıt kayboluyor", rows - n));
                            }
                        }
                    }
                }
                if !lost.is_empty() {
                    return Err(lost.join("\n"));
                }
                Ok(format!(
                    "{} kaydın hepsi yerinde",
                    before.iter().map(|t| t.2).sum::<i64>()
                ))
            });
            step("Gerçek verilerle okuma", &mut || {
                let mut n = 0;
                for m in manifest.iter().filter(|m| m.key == change.key) {
                    let reader = reader(m);
                    for f in m.functions.iter().filter(|f| {
                        !f.write && !f.internal && rules::check_input(&json!({}), &f.input).is_ok()
                    }) {
                        self.call(TRIAL, &modules, m, f, &json!({}), person, &reader)
                            .map_err(|e| format!("{}: {e}", f.name))?;
                        n += 1;
                    }
                    for name in &m.watch {
                        self.look(TRIAL, &modules, m, name, person, &reader)
                            .map_err(|e| format!("{name}: {e}"))?;
                        n += 1;
                    }
                }
                Ok(if n == 0 {
                    "Kendiliğinden okunan bir şey yok".into()
                } else {
                    format!("{n} okuma çalıştı")
                })
            });
            step("Kendiliğinden yaptıkları", &mut || {
                let mut told = Vec::new();
                for m in manifest.iter().filter(|m| m.key == change.key) {
                    let reader = reader(m);
                    for d in &m.does {
                        let once = || {
                            self.by_itself(TRIAL, &modules, m, &d.name, person, &reader, true)
                                .map_err(|e| format!("{}: {e}", d.name))
                        };
                        let (first, again) = (once()?.writes, once()?.writes);
                        // It runs every few minutes: what it asked for once it must remember.
                        if again.iter().any(|w| {
                            first
                                .iter()
                                .any(|f| (&f.tool, &f.args) == (&w.tool, &w.args))
                        }) {
                            return Err(format!(
                                "{}: ikinci çalışmada aynı işi bir daha istedi; istediğini kendi kaydına yazıp tekrarlamamalı",
                                d.name
                            ));
                        }
                        let about = d.about.trim();
                        told.push(match first.len() {
                            0 => format!("{about}: çalıştı"),
                            n => format!("{about}: bugün Jeeta'da {n} iş başlatırdı"),
                        });
                    }
                }
                Ok(if told.is_empty() {
                    "Kendiliğinden yaptığı bir iş yok".into()
                } else {
                    told.join("\n")
                })
            });
            if now.n > 0 {
                step("Geri alma provası", &mut || {
                    // The old code must live with the records as the change leaves them.
                    self.tests(BLANK, &now.modules)
                        .map(|_| "Eski hali yeni kayıtlarla çalışıyor".into())
                });
            }
        }
        self.forget(TRIAL);
        self.forget(BLANK);
        let new = manifest.iter().find(|m| m.key == change.key);
        report.ok = report.steps.iter().all(|s| s.ok);
        report.title = new
            .or(old)
            .map_or_else(|| change.key.clone(), |m| m.title.clone());
        report.place = new.or(old).and_then(|m| m.place.clone());
        if change.code.is_none() || new.is_some() {
            report.changes = ModuleInfo::changes(old, new);
        }
        if let Some(m) = new {
            for tool in &m.uses {
                match reach(tool) {
                    Some(Reach::Read) => report.reads.push(tool.clone()),
                    _ => report.writes.push(tool.clone()),
                }
            }
            report.does = m.does.iter().map(|d| d.about.trim().to_owned()).collect();
            if !m.on.is_empty() && !report.writes.is_empty() {
                report.warnings.push(
                    "Yeni bir kayıt geldiğinde bunları kendiliğinden, kimse basmadan yapabilir"
                        .into(),
                );
            }
            for f in &m.functions {
                if let Some(o) = old.and_then(|o| o.function(&f.name))
                    && o.needs.iter().any(|n| !f.needs.contains(n))
                {
                    report
                        .warnings
                        .push(format!("Daha çok kişi yapabilecek: {}", f.about));
                }
            }
            report.screens = m
                .screens
                .iter()
                .map(|s| (s.name.clone(), s.title.clone()))
                .collect();
        }
        Ok(Tried {
            report,
            modules,
            manifest,
        })
    }

    fn list_tests(&self, modules: &[Code], key: &str) -> Res<usize> {
        let records = Records::blank()?;
        let list = operate(&records, modules, true, "tests", &json!({}), &no_reader())?;
        Ok(list
            .as_array()
            .map_or(0, |l| l.iter().filter(|t| t["module"] == key).count()))
    }

    /// Every test of `modules`, each over `data` as it is and leaving nothing in it.
    fn tests(&self, data: &str, modules: &[Code]) -> Res<String> {
        let records = self.records(data)?;
        let list = operate(&records, modules, true, "tests", &json!({}), &no_reader())?;
        let list = list.as_array().cloned().unwrap_or_default();
        let mut bad = Vec::new();
        for (index, t) in list.iter().enumerate() {
            let args = json!({"index": index, "now": self.now});
            if let Err(e) = records.within(false, |r| {
                operate(r, modules, true, "test", &args, &no_reader())
            }) {
                bad.push(format!(
                    "{} / {}: {e}",
                    t["module"].as_str().unwrap_or("?"),
                    t["name"].as_str().unwrap_or("?")
                ));
            }
        }
        if bad.is_empty() {
            Ok(format!("{} test geçti", list.len()))
        } else {
            Err(bad.join("\n"))
        }
    }

    /// Puts a tried change live: keeps a copy of the records, prepares them, remembers the version.
    pub fn apply(&self, tried: &Tried, by: &str, reason: &str) -> Res<i64> {
        self.switch(
            &tried.modules,
            &tried.manifest,
            by,
            &tried.report.title,
            reason,
        )
    }
    /// The version before the last one, live again. Records stay as they are.
    pub fn undo(&self, by: &str) -> Res<i64> {
        let now = self.version(None)?;
        if now.n == 0 {
            return Err("Geri alınacak bir değişiklik yok".into());
        }
        let back = if now.n > 1 {
            self.version(Some(now.n - 1))?
        } else {
            Version::default()
        };
        self.switch(&back.modules, &back.manifest, by, &now.title, "Geri alındı")
    }
    fn switch(
        &self,
        modules: &[Code],
        manifest: &[ModuleInfo],
        by: &str,
        title: &str,
        reason: &str,
    ) -> Res<i64> {
        let n = self.version(None)?.n + 1;
        let kept = format!("kept/{n}.sqlite");
        self.copy(DATA, &kept)?;
        let done = migrate(&self.records(DATA)?, manifest).and_then(|()| {
            sql(self.state.execute(
                "insert into versions values(?,?,?,?,?,?,?)",
                params![
                    n,
                    self.now,
                    by,
                    title,
                    reason,
                    json!(modules).to_string(),
                    json!(manifest).to_string()
                ],
            ))
        });
        if let Err(e) = done {
            self.copy(&kept, DATA)?;
            return Err(e);
        }
        self.forget(&format!("kept/{}.sqlite", n - KEPT));
        Ok(n)
    }
    /// Takes back version `n` as if it never was, records included: for a change whose last step,
    /// outside this file, failed.
    pub fn withdraw(&self, n: i64) -> Res<()> {
        self.copy(&format!("kept/{n}.sqlite"), DATA)?;
        sql(self.state.execute("delete from versions where n=?", [n])).map(|_| ())
    }

    // ---- looking before saying yes ----
    pub(crate) fn proposed(&self, id: i64) -> Res<Version> {
        let r = self.waiting(id)?;
        let change: Change = serde_json::from_value(r.payload)
            .map_err(|_| "Bu önerinin önizlemesi yok".to_owned())?;
        let mut v = self.version(None)?;
        v.modules.retain(|m| m.key != change.key);
        let code = change.code.ok_or("Kapanan bir bölümün önizlemesi yok")?;
        v.modules.push(Code {
            key: change.key,
            code,
            tests: String::new(),
        });
        v.manifest = describe(&v.modules)?;
        Ok(v)
    }
    /// A copy of the records as the version would find them.
    fn ready(&self, v: &Version, data: &str) -> Res<()> {
        self.copy(DATA, data)?;
        migrate(&self.records(data)?, &v.manifest)
    }
    pub fn preview_screen(&self, id: i64, module: &str, name: &str, person: &Person) -> Res<Value> {
        show(&self.proposed(id)?, module, name, person)
    }
    /// Runs a function of a waiting change over a copy of the records of its own (one for the owner's
    /// trial, one for an agent's look: `copy`), on which it has done
    /// what it does by itself. What it asks of Jeeta is only told, never done.
    #[allow(clippy::too_many_arguments)]
    pub fn preview_run(
        &self,
        copy: &str,
        id: i64,
        module: &str,
        name: &str,
        input: &Value,
        person: &Person,
        reader: &dyn Fn(&ModuleInfo) -> Reader,
    ) -> Res<Ran> {
        let v = self.proposed(id)?;
        let data = format!("{copy}-{id}.sqlite");
        let tried = format!("{PREVIEW}-{id}.sqlite");
        if copy == LOOK && v.info(module)?.thinks() && self.dir.join(&tried).exists() {
            // With what Claude answered there.
            if !self.dir.join(&data).exists() {
                self.copy(&tried, &data)?;
            }
        } else if !self.dir.join(&data).exists() {
            self.ready(&v, &data)?;
            let m = v.info(module)?;
            for d in &m.does {
                self.by_itself(&data, &v.modules, m, &d.name, person, &reader(m), true)?;
            }
        }
        let (info, f) = Self::admit(&v, module, name, input, person)?;
        self.call(&data, &v.modules, info, f, input, person, &reader(info))
    }
}

fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Under which key it is counted how often a proposal and its corrections were looked at: a
/// corrected one may have another name, but it closes the same step.
fn checks(q: &Request) -> String {
    let about = ["step", "key"].iter().find_map(|k| q.payload[k].as_str());
    let about = about.unwrap_or(&q.title);
    format!("bakis:{about}")
}

fn holds(needs: &[String], person: &Person) -> Res<()> {
    match needs
        .iter()
        .find(|n| !person.permissions.contains(&n.as_str()))
    {
        Some(n) => Err(format!("Bunun için iznin yok: {n}")),
        None => Ok(()),
    }
}
/// Whether `person` may open or run something that needs `needs`.
pub fn may(needs: &[String], person: &Person) -> bool {
    holds(needs, person).is_ok()
}

fn show(v: &Version, module: &str, name: &str, person: &Person) -> Res<Value> {
    let s = v
        .info(module)?
        .screens
        .iter()
        .find(|s| s.name == name)
        .ok_or("Bu ekran yok")?;
    holds(&s.needs, person)?;
    let html = operate(
        &Records::blank()?,
        &v.modules,
        false,
        "screen",
        &json!({"module": module, "name": name}),
        &no_reader(),
    )?;
    Ok(json!({"title": s.title, "html": html}))
}

fn describe(modules: &[Code]) -> Res<Vec<ModuleInfo>> {
    parse(
        &operate(
            &Records::blank()?,
            modules,
            false,
            "describe",
            &json!({}),
            &no_reader(),
        )?
        .to_string(),
    )
}

fn migrate(records: &Records, manifest: &[ModuleInfo]) -> Res<()> {
    records.within(true, |r| {
        for m in manifest {
            r.migrate(&m.key, &m.migrations)?;
        }
        Ok(())
    })
}

/// Asks Jeeta one thing: the tool and its arguments.
type Ask = Rc<dyn Fn(&str, Value) -> Res<Value>>;

/// A reader for a module's code: only the read tools its owner approved.
pub fn reader(uses: Vec<String>, ask: Ask) -> Reader {
    Rc::new(move |tool, args| {
        if uses.iter().any(|u| u == tool) {
            ask(tool, args)
        } else {
            Err(format!(
                "Bu modül {tool} aracını kullanacağını söylemedi (uses)"
            ))
        }
    })
}

/// The first of every watch, then the second of every watch: a long list of one module does not
/// push another's most urgent one out of sight. Among equals the one that began last is first.
fn first_of_each(alerts: Vec<Value>) -> Vec<Value> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut ranked: Vec<_> = alerts
        .into_iter()
        .map(|a| {
            let place = seen
                .entry(format!("{}.{}", a["module"], a["watch"]))
                .or_default();
            *place += 1;
            (*place, Reverse(a["at"].as_str().map(str::to_owned)), a)
        })
        .collect();
    ranked.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    ranked.into_iter().map(|(_, _, a)| a).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_does_not_hide_what_another_module_calls_for() {
        let one = |module: &str, key: &str, at: &str| json!({"module": module, "watch": "w", "key": key, "at": at});
        let sorted = first_of_each(vec![
            one("cevap", "1", "2026-12-25"),
            one("cevap", "2", "2026-12-29"),
            one("cevap", "3", "2026-12-29"),
            one("kargo", "a", "2026-12-27"),
            one("kargo", "b", "2026-12-27"),
        ]);
        let keys: Vec<_> = sorted.iter().filter_map(|a| a["key"].as_str()).collect();
        assert_eq!(keys, ["a", "1", "2", "b", "3"]);
    }
}

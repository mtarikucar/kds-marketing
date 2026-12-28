//! The operations director's part of Jeeta: modules an agent writes for one business, tried on a
//! copy of its records before the owner says yes, and undone in one step.
//!
//! The agent comes from outside, as every agent of Jeeta does (ADR 0002); this crate gives it
//! what it needs to do the job: what was noticed ([`watch`]), what was learned, a place to put a
//! change ([`Director::propose`]) and a closed box its code runs in ([`engine`]). A module meets
//! the rest of Jeeta through its tools and its records, as the caller, never around them.
//!
//! State is files, one directory per workspace ([`room`]): taking the feature away is deleting
//! the directory, and nothing in Jeeta's own database knows of it but the modules of a
//! workspace's own that stand in its registry.

pub mod attend;
pub mod engine;
pub mod manifest;
pub mod room;
pub mod rules;
pub mod watch;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::ports::LedgerFilter;
use jt_app::ports::flow::{FlowReceiptRow, FromProducers, ReceiptOutcome};
use jt_app::usecases::Deps;
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_ledger::Actor;
use jt_tenancy::{Permission, WorkspaceId};
use serde::Deserialize;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::runtime::Handle;

use engine::{JeetaWrite, Ran, Reader, Then};
use manifest::ModuleInfo;
use room::{Change, Person, Report, Res, Room, Version};

/// What the director needs to know to write a module; the agent reads it at the start of a round.
pub const GUIDE: &str = include_str!("guide.md");
/// Under this name a module gives Claude something to think about; its answer comes later.
pub const MIND: &str = "claude";
/// How many things one press may set off in Jeeta, follow-ups included.
const WRITES: usize = 20;
/// Records given to one module in one tick.
const RECORDS: u32 = 10;
const LEDGER_PAGES: usize = 6;
/// How much of the conversation the page and the director read back.
const TALK: usize = 40;
const LOOK_EVERY: Duration = Duration::hours(1);
/// How often the modules do what they do by themselves.
const DO_EVERY: Duration = Duration::minutes(10);

/// What a module may do with one of Jeeta's tools. Those that spend money or cannot be undone are
/// neither: a person presses those in Jeeta itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Read,
    Write,
}

/// Jeeta's own tools, as the modules' code reaches them: with the caller's permissions, through
/// the same gate as any agent.
#[async_trait]
pub trait Jeeta: Send + Sync {
    /// `None` for a tool modules may not use.
    fn reach(&self, tool: &str) -> Option<Reach>;
    async fn call(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Value, AppError>;
    /// The business's other systems that may be read, each with its tools as it describes them
    /// (`{name, tools}`). One of their tools is called as `<name>:<tool>`.
    async fn others(&self, _ctx: &Ctx) -> Vec<Value> {
        vec![]
    }
    /// The names of those systems.
    fn other_names(&self) -> Vec<String> {
        vec![]
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub module: String,
    /// The whole module; left out to close it.
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub tests: String,
    /// For the owner, in their words: what gets better and why.
    pub reason: String,
    #[serde(default)]
    pub findings: Vec<i64>,
    /// The step of the business's map it closes.
    #[serde(default)]
    pub step: Option<String>,
    /// The waiting proposal it corrects: taken back only when this one takes its place.
    #[serde(default)]
    pub replaces: Option<i64>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Idea {
    pub title: String,
    pub evidence: String,
    pub first_step: String,
    pub measure: String,
    #[serde(default)]
    pub findings: Vec<i64>,
    #[serde(default)]
    pub step: Option<String>,
}

#[derive(Clone)]
pub struct Director(Arc<Inner>);

struct Inner {
    dir: PathBuf,
    deps: Deps,
    jeeta: Arc<dyn Jeeta>,
    /// One thing at a time in a workspace.
    rooms: Mutex<HashMap<WorkspaceId, Arc<Mutex<()>>>>,
}

fn refuse(message: impl Into<String>) -> AppError {
    AppError::validation(message, json!({ "director": true }))
}
fn said(words: &str) -> Result<String, AppError> {
    let words = words.trim();
    if words.is_empty() || words.chars().count() > 4_000 {
        return Err(refuse("Yazı 1 ile 4000 harf arasında olmalı"));
    }
    Ok(words.to_owned())
}
fn text(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

impl Director {
    pub fn new(dir: PathBuf, deps: Deps, jeeta: Arc<dyn Jeeta>) -> Director {
        Director(Arc::new(Inner {
            dir,
            deps,
            jeeta,
            rooms: Mutex::default(),
        }))
    }

    /// Runs `work` in the workspace's room, alone, off the async threads.
    async fn room<T: Send + 'static>(
        &self,
        ctx: &Ctx,
        work: impl FnOnce(&Room) -> Res<T> + Send + 'static,
    ) -> Result<T, AppError> {
        let ws = ctx.workspace_id;
        let lock = Arc::clone(
            self.0
                .rooms
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(ws)
                .or_default(),
        );
        let (dir, now) = (self.0.dir.join(ws.to_string()), text(ctx.now));
        tokio::task::spawn_blocking(move || {
            let _alone = lock.lock().unwrap_or_else(PoisonError::into_inner);
            work(&Room::open(&dir, now)?)
        })
        .await
        .map_err(|_| AppError::internal("the director's room stopped"))?
        .map_err(refuse)
    }

    /// Reads Jeeta as the caller, for the code of a module that may.
    fn readers(&self, ctx: &Ctx) -> impl Fn(&ModuleInfo) -> Reader + Send + 'static {
        let (me, ctx, handle) = (self.clone(), ctx.clone(), Handle::current());
        move |m: &ModuleInfo| {
            let (me, ctx, handle) = (me.clone(), ctx.clone(), handle.clone());
            room::reader(
                m.uses.clone(),
                Rc::new(move |tool, args| {
                    if me.0.jeeta.reach(tool) != Some(Reach::Read) {
                        return Err(format!("{tool} bir okuma aracı değil"));
                    }
                    handle
                        .block_on(me.0.jeeta.call(&ctx, tool, args))
                        .map_err(|e| format!("{tool}: {}", e.message))
                }),
            )
        }
    }

    /// What a module may do with `tool`.
    fn reach(&self, tool: &str) -> Option<Reach> {
        if tool == MIND {
            Some(Reach::Write)
        } else {
            self.0.jeeta.reach(tool)
        }
    }

    async fn person(&self, ctx: &Ctx) -> Result<Person, AppError> {
        let id = match &ctx.actor {
            Actor::Human { user_id } | Actor::Agent { user_id, .. } => Some(*user_id),
            Actor::System { .. } => None,
        };
        let name = match id {
            Some(id) => self
                .0
                .deps
                .uow
                .user()
                .await?
                .users()
                .find_by_id(id)
                .await?
                .map_or_else(|| "?".into(), |u| u.display_name),
            None => "Jeeta".into(),
        };
        Ok(Person {
            id: id.map(|id| id.to_string()),
            name: if matches!(ctx.actor, Actor::Agent { .. }) {
                format!("{name} adına ajan")
            } else {
                name
            },
            role: ctx.role_key.clone(),
            permissions: ctx.permissions.iter().map(Permission::key).collect(),
        })
    }

    // ---- the agent's side ----

    /// Where things stand: what a round begins with. Looks around first, so that it is about now.
    pub async fn start(&self, ctx: &Ctx) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        self.look(ctx).await?;
        self.room(ctx, |r| {
            r.set("visited", &r.now)?;
            r.stands()
        })
        .await
    }

    /// How the work is done and with what.
    pub async fn guide(&self, ctx: &Ctx) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let builtin: Vec<Value> = modules::list(&self.0.deps, ctx).await?.modules.iter()
            .map(|m| json!({"id": m.blueprint.id, "name": m.blueprint.name, "installed": m.installed, "own": !m.blueprint.builtin, "brief": m.config.brief, "goal": m.config.goal}))
            .collect();
        let others = self.0.jeeta.others(ctx).await;
        self.room(ctx, move |r| {
            let v = r.version(None)?;
            Ok(json!({"guide": GUIDE, "systems": others, "jeeta_modules": builtin, "modules": v.manifest, "version": v.n}))
        })
        .await
    }

    pub async fn learned(&self, ctx: &Ctx, topic: String) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        self.room(ctx, move |r| {
            r.learned()?
                .into_iter()
                .find(|l| l["topic"] == topic.as_str())
                .ok_or_else(|| format!("Böyle bir konu yok: {topic}"))
        })
        .await
    }

    /// What the one that did not write proposal `id` found wrong with it; nothing: it found nothing.
    pub async fn looked(&self, ctx: &Ctx, id: i64, faults: String) -> Result<(), AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        self.room(ctx, move |r| r.looked(id, &faults)).await
    }

    pub async fn read(
        &self,
        ctx: &Ctx,
        key: String,
        proposal: Option<i64>,
    ) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        self.room(ctx, move |r| r.read(&key, proposal)).await
    }

    /// Tries a change and, when it holds, puts it before the owner.
    pub async fn propose(&self, ctx: &Ctx, p: Proposal) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        manifest::key_ok(&p.module).map_err(refuse)?;
        if p.reason.trim().is_empty() || p.reason.chars().count() > 400 {
            return Err(refuse("reason 1 ile 400 harf arasında olmalı"));
        }
        let (person, readers, me) = (self.person(ctx).await?, self.readers(ctx), self.clone());
        self.room(ctx, move |r| {
            if let Some(id) = p.replaces {
                r.waiting(id)?;
            }
            let old = r.version(None)?.code(&p.module).cloned();
            let verb = match (&p.code, &old) {
                (None, _) => "kapansın",
                (_, Some(_)) => "değişsin",
                _ => "eklensin",
            };
            let change = Change {
                key: p.module,
                code: p.code,
                tests: p.tests,
                findings: p.findings,
                step: p.step,
                old,
            };
            let tried = r.attempt(&change, &person, &|t| me.reach(t), &readers)?;
            let status = if tried.report.ok { "waiting" } else { "failed" };
            let title = format!("{} {verb}", tried.report.title);
            let id = r.ask(
                &person.name,
                "module",
                &title,
                &p.reason,
                &json!(change),
                Some(&tried.report),
                status,
            )?;
            if tried.report.ok {
                if let Some(old) = p.replaces {
                    let why = format!("Yerini düzeltilmişi aldı: {id}");
                    r.settle(old, room::TAKEN_BACK, &person.name, &why, None)?;
                }
                r.mark(&change.findings, "proposed")?;
                if change.code.is_some() {
                    r.sample(id, &change.key, &person, &readers)?;
                }
            }
            Ok(json!({"id": id, "status": status, "report": tried.report}))
        })
        .await
    }

    pub async fn idea(&self, ctx: &Ctx, idea: Idea) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        for (part, most) in [
            (&idea.title, 80),
            (&idea.evidence, 300),
            (&idea.first_step, 300),
            (&idea.measure, 300),
        ] {
            if part.trim().is_empty() || part.chars().count() > most {
                return Err(refuse(
                    "title en çok 80, evidence, first_step ve measure en çok 300 harf olmalı",
                ));
            }
        }
        let person = self.person(ctx).await?;
        self.room(ctx, move |r| {
            let id = r.ask(
                &person.name,
                "idea",
                &idea.title,
                &idea.evidence,
                &json!(idea),
                None,
                "waiting",
            )?;
            r.mark(&idea.findings, "proposed")?;
            Ok(json!({"id": id, "status": "waiting"}))
        })
        .await
    }

    /// The director takes back a proposal of its own that the owner has not answered.
    pub async fn take_back(&self, ctx: &Ctx, id: i64, why: String) -> Result<(), AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        if why.trim().is_empty() {
            return Err(refuse("Neden geri alındığını yaz"));
        }
        let person = self.person(ctx).await?;
        self.room(ctx, move |r| {
            r.waiting(id)?;
            r.settle(id, room::TAKEN_BACK, &person.name, why.trim(), None)
        })
        .await
    }

    /// The director's own words: an answer up to the message `answers`, or something the owner
    /// should know.
    pub async fn say(
        &self,
        ctx: &Ctx,
        words: String,
        answers: Option<i64>,
    ) -> Result<(), AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let words = said(&words)?;
        self.room(ctx, move |r| r.say("", true, &words, answers))
            .await
            .map(|_| ())
    }

    /// Reads one of the workspace's own modules: a function that writes nothing, here or in Jeeta. Of
    /// one that `proposal` would bring any function may be run, over a copy kept for that.
    pub async fn ask_module(
        &self,
        ctx: &Ctx,
        module: String,
        name: String,
        input: Value,
        proposal: Option<i64>,
    ) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let (person, readers) = (self.person(ctx).await?, self.readers(ctx));
        self.room(ctx, move |r| {
            let v = match proposal {
                Some(id) => r.proposed(id)?,
                None => r.version(None)?,
            };
            let info = v.info(&module)?;
            if let Some(id) = proposal
                && info.does.iter().any(|d| d.name == name)
            {
                let ran = r.would_do(id, &module, &name, &person, &readers)?;
                return Ok(json!({ "would_ask": ran.writes }));
            }
            if let Some(id) = proposal {
                let ran =
                    r.preview_run(room::LOOK, id, &module, &name, &input, &person, &readers)?;
                return Ok(json!({ "result": ran.result, "would_ask": ran.writes }));
            }
            if info.function(&name).is_some_and(|f| f.write) {
                return Err(format!(
                    "{module}.{name} kayıt değiştirir; buradan yalnız okunur"
                ));
            }
            let ran = r.run(&module, &name, &input, &person, &readers(info))?;
            if !ran.writes.is_empty() {
                return Err(format!(
                    "{module}.{name} Jeeta'da değişiklik ister; buradan yalnız okunur"
                ));
            }
            Ok(ran.result)
        })
        .await
    }

    /// What the director can see, as one word that changes when it can see more.
    pub(crate) fn sees(&self) -> String {
        self.0.jeeta.other_names().join(",")
    }

    /// How the business runs, step by step, as the director found it; the owner sees it.
    /// `first` is the order in which the steps it does not carry are to be closed.
    pub async fn map(
        &self,
        ctx: &Ctx,
        steps: Vec<room::Step>,
        first: Vec<String>,
    ) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let sees = self.sees();
        self.room(ctx, move |r| {
            r.draw(&steps, &first, &sees)?;
            Ok(json!({ "steps": steps.len() }))
        })
        .await
    }

    /// Reads one of the business's other systems.
    pub async fn look_at(
        &self,
        ctx: &Ctx,
        system: String,
        tool: String,
        input: Value,
    ) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let tool = format!("{system}:{tool}");
        if self.0.jeeta.reach(&tool) != Some(Reach::Read) {
            return Err(refuse(format!("{system} adında okunabilen bir sistem yok")));
        }
        self.0.jeeta.call(ctx, &tool, input).await
    }

    pub async fn learn(&self, ctx: &Ctx, topic: String, words: String) -> Result<(), AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        self.room(ctx, move |r| r.learn(&topic, &words)).await
    }

    pub async fn close_finding(&self, ctx: &Ctx, id: i64) -> Result<(), AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        self.room(ctx, move |r| r.mark(&[id], "closed")).await
    }

    // ---- everybody's side ----

    /// The modules whose screens and jobs the caller may use.
    pub async fn modules(&self, ctx: &Ctx) -> Result<Value, AppError> {
        ctx.require(Permission::WorkspaceRead)?;
        let person = self.person(ctx).await?;
        self.room(ctx, move |r| Ok(open_to(&r.version(None)?, &person)))
            .await
    }

    /// The modules taken back: Jeeta's own list keeps their names, but there is nothing to add.
    pub async fn gone(&self, ctx: &Ctx) -> Result<Vec<String>, AppError> {
        ctx.require(Permission::WorkspaceRead)?;
        self.room(ctx, |r| r.gone()).await
    }

    pub async fn screen(
        &self,
        ctx: &Ctx,
        preview: Option<i64>,
        module: String,
        name: String,
    ) -> Result<Value, AppError> {
        ctx.require(Permission::WorkspaceRead)?;
        let person = self.person(ctx).await?;
        if preview.is_some() {
            owner(ctx)?;
        }
        self.room(ctx, move |r| match preview {
            Some(id) => r.preview_screen(id, &module, &name, &person),
            None => r.screen(&module, &name, &person),
        })
        .await
    }

    /// Runs a module's function, then does in Jeeta what it asked for, as the caller.
    pub async fn run(
        &self,
        ctx: &Ctx,
        preview: Option<i64>,
        module: String,
        name: String,
        input: Value,
    ) -> Result<Value, AppError> {
        ctx.require(Permission::WorkspaceRead)?;
        let (person, readers) = (self.person(ctx).await?, self.readers(ctx));
        if let Some(id) = preview {
            owner(ctx)?;
            let ran = self
                .room(ctx, move |r| {
                    r.preview_run(room::PREVIEW, id, &module, &name, &input, &person, &readers)
                })
                .await?;
            let would: Vec<Value> = ran
                .writes
                .iter()
                .map(|w| json!({"tool": w.tool, "ok": true, "preview": true}))
                .collect();
            return Ok(json!({"result": ran.result, "done": would}));
        }
        let m = module.clone();
        let (ran, uses) = self
            .room(ctx, move |r| {
                let v = r.version(None)?;
                let ran = r.run(&m, &name, &input, &person, &readers(v.info(&m)?))?;
                Ok((ran, uses(&v)))
            })
            .await?;
        let (result, done) = self.carry(ctx, &module, ran, &uses).await?;
        Ok(json!({"result": result, "done": done}))
    }

    /// Does what a run asked of Jeeta. Its records are kept already: a refusal here is told to
    /// the module's follow-up step and to the caller, it does not take them back.
    async fn carry(
        &self,
        ctx: &Ctx,
        module: &str,
        ran: Ran,
        uses: &[String],
    ) -> Result<(Value, Vec<Value>), AppError> {
        let (person, readers) = (
            self.person(ctx).await?,
            Arc::new(Mutex::new(self.readers(ctx))),
        );
        let mut queue: std::collections::VecDeque<JeetaWrite> = ran.writes.into();
        let mut done = Vec::new();
        while let Some(w) = queue.pop_front() {
            let out = if done.len() >= WRITES {
                Err(format!("Bir basışta en çok {WRITES} iş yapılabilir"))
            } else if !uses.contains(&w.tool) || self.reach(&w.tool) != Some(Reach::Write) {
                Err(format!("{module} bölümünün {} için izni yok", w.tool))
            } else if w.tool == MIND {
                let (title, given) = (module.to_owned(), w.clone());
                let kept = self.room(ctx, move |r| {
                    let v = r.version(None)?;
                    let title = v.info(&title).map_or(title.clone(), |m| m.title.clone());
                    r.think(&title, &given, None)
                });
                match kept.await {
                    Ok(()) => {
                        done.push(json!({"tool": w.tool, "ok": true, "error": Value::Null}));
                        continue;
                    }
                    Err(e) => Err(e.message),
                }
            } else {
                self.0
                    .jeeta
                    .call(ctx, &w.tool, w.args.clone())
                    .await
                    .map_err(|e| e.message)
            };
            done.push(json!({"tool": w.tool, "ok": out.is_ok(), "error": out.as_ref().err()}));
            let Some(then) = w.then else {
                continue;
            };
            let input = then.told(out);
            let Then {
                module, function, ..
            } = then;
            let (person, readers) = (person.clone(), Arc::clone(&readers));
            let more = self
                .room(ctx, move |r| {
                    let v = r.version(None)?;
                    let readers = readers.lock().unwrap_or_else(PoisonError::into_inner);
                    r.follow(
                        &module,
                        &function,
                        &input,
                        &person,
                        &readers(v.info(&module)?),
                    )
                })
                .await;
            match more {
                Ok(more) if done.len() < WRITES => queue.extend(more.writes),
                Ok(_) => {}
                Err(e) => done.push(json!({"tool": Value::Null, "ok": false, "error": e.message})),
            }
        }
        Ok((ran.result, done))
    }

    /// Something a person says to the director; it answers in the same place.
    pub async fn write(&self, ctx: &Ctx, words: String) -> Result<(), AppError> {
        owner(ctx)?;
        let words = said(&words)?;
        let person = self.person(ctx).await?;
        self.room(ctx, move |r| r.say(&person.name, false, &words, None))
            .await
            .map(|_| ())
    }

    // ---- the owner's side ----

    /// The owner has the director's page open, so its words are no longer news.
    pub async fn seen(&self, ctx: &Ctx) -> Result<(), AppError> {
        owner(ctx)?;
        self.room(ctx, |r| r.read_all()).await
    }

    /// The director's page: what waits, what was done, what was learned.
    pub async fn page(&self, ctx: &Ctx) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let (person, may_decide, now) = (self.person(ctx).await?, owner(ctx).is_ok(), ctx.now);
        let me = self.clone();
        self.room(ctx, move |r| {
            let v = r.version(None)?;
            let touches = |report: &Option<Value>| -> Vec<Value> {
                let report: Report = report.clone().and_then(|r| serde_json::from_value(r).ok()).unwrap_or_default();
                let of = |tools: &[String], write: bool| tools.iter()
                    .map(|t| json!({"tool": t, "module": jt_app::usecases::flow::tool_module(t), "system": if t == MIND { Some("Claude") } else { t.split_once(':').map(|(name, _)| name) }, "write": write && t != MIND})).collect::<Vec<_>>();
                [of(&report.reads, false), of(&report.writes, true)].concat()
            };
            Ok(json!({
                "may_decide": may_decide, "map": r.map()?, "map_first": r.first()?, "map_at": r.get("map_at")?, "modules": open_to(&v, &person), "learned": r.learned()?, "versions": r.versions()?,
                "waiting": r.requests("status='waiting'")?.iter().map(|q| {
                    let mut out = json!(q);
                    out["touches"] = json!(touches(&q.report));
                    out["step"] = q.payload["step"].clone();
                    out["faults"] = json!(r.faults(q.id)?);
                    if q.kind == "module" {
                        out["module"] = q.payload["key"].clone();
                        out["payload"] = Value::Null;
                    }
                    Ok(out)
                }).collect::<Result<Vec<_>, String>>()?,
                "decided": r.requests("status in ('live','accepted','refused','stale','failed') and decided_at is not null")?.iter().map(brief).collect::<Vec<_>>(),
                "talk": r.talk(TALK)?, "owes": !r.unanswered()?.is_empty(), "unread": r.unread()?,
                "alerts": r.alerts()?.into_iter().filter(|a| v.manifest.iter().any(|m| a["module"] == m.key)).collect::<Vec<_>>(), "noticed": r.findings("status='open'")?.len(),
                "open": attend::open(&r.get(attend::HERE)?, now), "busy": r.get(attend::BUSY)?.unwrap_or_default(),
                "visited": r.get("visited")?, "reach": v.manifest.iter().flat_map(|m| &m.uses).filter(|t| me.reach(t).is_some()).count(),
            }))
        }).await
    }

    /// The owner's yes or no. Only a signed-in owner reaches it: an agent's key never does.
    pub async fn decide(
        &self,
        ctx: &Ctx,
        id: i64,
        yes: bool,
        why: String,
    ) -> Result<Value, AppError> {
        owner(ctx)?;
        let (person, readers, me) = (self.person(ctx).await?, self.readers(ctx), self.clone());
        let by = person.name.clone();
        let (status, moved) = self
            .room(ctx, move |r| {
                let q = r.waiting(id)?;
                let findings: Vec<i64> = q.payload["findings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                    .collect();
                if !yes {
                    r.mark(&findings, "closed")?;
                    let because = if why.trim().is_empty() {
                        String::new()
                    } else {
                        format!("\nNedeni: {}", why.trim())
                    };
                    r.learn(
                        &format!("İstenmedi: {}", q.title),
                        &format!("{}{because}", q.reason),
                    )?;
                    r.settle(id, "refused", &person.name, why.trim(), None)?;
                    return Ok(("refused", None));
                }
                if q.kind == "idea" {
                    let part = |k: &str| q.payload[k].as_str().unwrap_or_default().to_owned();
                    let plan = format!(
                        "Dayanağı: {}\nİlk adım: {}\nNasıl ölçülür: {}",
                        part("evidence"),
                        part("first_step"),
                        part("measure")
                    );
                    r.learn(&format!("Kabul edildi: {}", q.title), &plan)?;
                    r.find(
                        &format!("fikir:{id}"),
                        "fikir",
                        &format!("Sahibi bu fikri kabul etti: {}", q.title),
                        &plan,
                        1,
                        1,
                    )?;
                    r.mark(&findings, "live")?;
                    r.settle(id, "accepted", &person.name, "", None)?;
                    return Ok(("accepted", None));
                }
                let change: Change =
                    serde_json::from_value(q.payload).map_err(|e| e.to_string())?;
                let before = r.version(None)?;
                if before.code(&change.key) != change.old.as_ref() {
                    r.settle(
                        id,
                        "stale",
                        &person.name,
                        "Bu bölüm arada değişti; direktör yeniden hazırlamalı",
                        None,
                    )?;
                    return Ok(("stale", None));
                }
                // Things moved since it was tried: once more, on today's records.
                let tried = r.attempt(&change, &person, &|t| me.reach(t), &readers)?;
                if !tried.report.ok {
                    r.settle(
                        id,
                        "failed",
                        &person.name,
                        "Bugünkü kayıtlarla yeniden denendi ve geçmedi",
                        Some(&tried.report),
                    )?;
                    return Ok(("failed", None));
                }
                let n = r.apply(&tried, &person.name, &q.reason)?;
                r.mark(&findings, "live")?;
                r.settle(id, "live", &person.name, "", Some(&tried.report))?;
                // What it does by itself begins with the next turn of the clock.
                r.set("did", "")?;
                Ok(("live", Some((n, before))))
            })
            .await?;
        if let Some((n, before)) = moved
            && let Err(e) = self.register(ctx, &before).await
        {
            self.room(ctx, move |r| {
                r.withdraw(n)?;
                r.settle(id, "failed", &by, &e.message, None)
            })
            .await?;
            return Ok(json!({"status": "failed"}));
        }
        Ok(json!({"status": status}))
    }

    /// The last change taken back, by the owner. Records stay.
    pub async fn undo(&self, ctx: &Ctx, n: i64) -> Result<Value, AppError> {
        owner(ctx)?;
        let person = self.person(ctx).await?;
        let before = self
            .room(ctx, move |r| {
                let before = r.version(None)?;
                if before.n != n {
                    return Err("Bu arada başka bir değişiklik oldu; sayfayı yenile".into());
                }
                r.undo(&person.name)?;
                Ok(before)
            })
            .await?;
        self.register(ctx, &before).await?;
        Ok(json!({"status": "live"}))
    }

    /// Brings Jeeta's own list of modules in line: a module without a `place` stands there by
    /// itself, linked by the records it takes and gives.
    async fn register(&self, ctx: &Ctx, before: &Version) -> Result<(), AppError> {
        let now = self.room(ctx, |r| r.version(None)).await?;
        let own = |v: &Version| -> Vec<ModuleInfo> {
            v.manifest
                .iter()
                .filter(|m| m.place.is_none())
                .cloned()
                .collect()
        };
        let deps = &self.0.deps;
        let listed = modules::list(deps, ctx).await?.modules;
        for m in own(&now) {
            // A module's name in the list is the one it first came with.
            let mut blueprint = listed.iter().find(|l| l.blueprint.id == m.key).map_or_else(
                || Blueprint {
                    id: m.key.clone(),
                    name: m.title.clone(),
                    description: m.about.clone(),
                    version: "1".into(),
                    requirements: vec![],
                    workflow: vec![],
                    builtin: false,
                    consumes: vec![],
                    produces: vec![],
                    formats: vec![],
                },
                |l| l.blueprint.clone(),
            );
            blueprint.consumes = m.on.iter().filter(|k| !k.contains('.')).cloned().collect();
            blueprint.produces = m.gives.clone();
            modules::install(
                deps,
                ctx,
                &m.key,
                InstallInput {
                    blueprint: Some(blueprint),
                },
            )
            .await?;
        }
        for m in own(before)
            .iter()
            .filter(|m| !own(&now).iter().any(|n| n.key == m.key))
        {
            if listed
                .iter()
                .any(|l| l.blueprint.id == m.key && l.installed)
            {
                modules::remove(deps, ctx, &m.key).await?;
            }
        }
        Ok(())
    }

    // ---- by itself ----

    /// The workspaces that have a director's room.
    pub fn workspaces(&self) -> Vec<WorkspaceId> {
        std::fs::read_dir(&self.0.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect()
    }

    /// Jeeta itself, for what no person presses.
    fn itself(&self, ws: WorkspaceId) -> Ctx {
        Ctx {
            workspace_id: ws,
            actor: Actor::System {
                component: "director".into(),
            },
            permissions: Permission::all().iter().copied().collect(),
            role_key: None,
            now: self.0.deps.clock.now(),
            agent_connection_id: None,
        }
    }

    /// Claude's answer to what a module gave it, or why there is none: the module goes on with it.
    pub async fn thought(
        &self,
        ctx: &Ctx,
        id: i64,
        answer: Result<String, String>,
    ) -> Result<(), AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let ctx = self.itself(ctx.workspace_id);
        let (person, readers) = (self.person(&ctx).await?, self.readers(&ctx));
        let next = self
            .room(&ctx, move |r| {
                let next = r.thought(id, answer, &person, &readers).or_else(|e| {
                    let seen = OffsetDateTime::now_utc().unix_timestamp();
                    let title = "Bir bölüm Claude'un cevabını kullanamadı";
                    r.find(&format!("hata:claude:{e}"), "hata", title, &e, 1, seen)?;
                    Ok::<_, String>(None)
                })?;
                Ok(next.map(|(module, ran)| (module, ran, r.version(None).map(|v| uses(&v)))))
            })
            .await?;
        if let Some((module, ran, uses)) = next {
            self.carry(&ctx, &module, ran, &uses.map_err(refuse)?)
                .await?;
        }
        Ok(())
    }

    /// One turn of the clock for one workspace: new records go to the modules that act on them,
    /// and once an hour the director's findings are brought up to date.
    pub async fn tick(&self, ws: WorkspaceId) -> Result<(), AppError> {
        let ctx = self.itself(ws);
        let v = self.room(&ctx, |r| r.version(None)).await?;
        for m in &v.manifest {
            let kinds: Vec<String> = m.on.iter().filter(|k| !k.contains('.')).cloned().collect();
            if !kinds.is_empty() {
                self.feed(&ctx, &v, m, &kinds).await?;
            }
        }
        if self.due(&ctx, "did", DO_EVERY).await? {
            // Marked first, so that two clocks never do the same thing twice.
            self.room(&ctx, |r| r.set("did", &r.now)).await?;
            for m in &v.manifest {
                for d in &m.does {
                    self.does(&ctx, &v, m, &d.name).await?;
                }
            }
        }
        if self.due(&ctx, "looked", LOOK_EVERY).await? {
            self.look(&ctx).await?;
        }
        Ok(())
    }

    /// Whether `every` has passed since the moment kept under `key`.
    async fn due(&self, ctx: &Ctx, key: &'static str, every: Duration) -> Result<bool, AppError> {
        let last = self.room(ctx, move |r| r.get(key)).await?;
        Ok(last
            .and_then(|l| OffsetDateTime::parse(&l, &Rfc3339).ok())
            .is_none_or(|l| ctx.now - l >= every))
    }

    async fn does(
        &self,
        ctx: &Ctx,
        v: &Version,
        m: &ModuleInfo,
        name: &str,
    ) -> Result<(), AppError> {
        let (person, readers) = (self.person(ctx).await?, self.readers(ctx));
        let (module, name) = (m.clone(), name.to_owned());
        let ran = self
            .room(ctx, move |r| {
                r.does(&module.key, &name, &person, &readers(&module))
                    .inspect_err(|e| {
                        let _ = r.find(
                            &format!("hata:{}.{name}", module.key),
                            "hata",
                            &format!("{} kendi işini yapamadı", module.title),
                            e,
                            1,
                            OffsetDateTime::now_utc().unix_timestamp(),
                        );
                    })
            })
            .await;
        // One module that fails does not stop the others.
        if let Ok(ran) = ran {
            self.carry(ctx, &m.key, ran, &uses(v)).await?;
        }
        Ok(())
    }

    async fn feed(
        &self,
        ctx: &Ctx,
        v: &Version,
        m: &ModuleInfo,
        kinds: &[String],
    ) -> Result<(), AppError> {
        let waiting = {
            let mut repos = self.0.deps.uow.tenant(ctx.workspace_id).await?;
            repos
                .flow()
                .inbox(&m.key, kinds, FromProducers::Any, RECORDS)
                .await?
        };
        let key = format!("since:{}", m.key);
        let since = self
            .room(ctx, move |r| match r.get(&key)? {
                Some(at) => Ok(at),
                None => {
                    r.set(&key, &r.now)?;
                    Ok(r.now.clone())
                }
            })
            .await?;
        let since = OffsetDateTime::parse(&since, &Rfc3339).unwrap_or(ctx.now);
        for record in waiting {
            // Marked first: a record that breaks the module is not given to it for ever.
            let old = record.created_at < since;
            let mut repos = self.0.deps.uow.tenant(ctx.workspace_id).await?;
            repos
                .flow()
                .insert_receipt(&FlowReceiptRow {
                    record_id: record.id,
                    consumer: m.key.clone(),
                    note: String::new(),
                    acked_by: ctx.actor.clone(),
                    acked_at: ctx.now,
                    outcome: if old {
                        ReceiptOutcome::Skipped
                    } else {
                        ReceiptOutcome::Used
                    },
                })
                .await?;
            repos.commit().await?;
            if old {
                continue;
            }
            let (person, readers, module, kind) = (
                self.person(ctx).await?,
                self.readers(ctx),
                m.clone(),
                record.kind.clone(),
            );
            let data = json!(record);
            let ran = self
                .room(ctx, move |r| {
                    r.event(&module.key, &kind, &data, &person, &readers(&module))
                        .inspect_err(|e| {
                            let _ = r.find(
                                &format!("hata:{}:{kind}", module.key),
                                "hata",
                                &format!("{} gelen kaydı işleyemedi", module.title),
                                e,
                                1,
                                OffsetDateTime::now_utc().unix_timestamp(),
                            );
                        })
                })
                .await;
            if let Ok(ran) = ran {
                self.carry(ctx, &m.key, ran, &uses(v)).await?;
            }
        }
        Ok(())
    }

    /// Counts what is worth a thought: in the ledger, and through the modules' own watches.
    async fn look(&self, ctx: &Ctx) -> Result<(), AppError> {
        let mut rows = Vec::new();
        {
            let mut repos = self.0.deps.uow.tenant(ctx.workspace_id).await?;
            let mut before_id = None;
            for _ in 0..LEDGER_PAGES {
                let page = repos
                    .ledger()
                    .list(LedgerFilter {
                        action_prefix: None,
                        actor_kind: None,
                        agent_connection_id: None,
                        limit: 500,
                        before_id,
                    })
                    .await?;
                before_id = page.last().map(|r| r.id);
                let full = page.len() == 500;
                rows.extend(
                    page.into_iter()
                        .filter(|r| ctx.now - r.entry.at < Duration::days(7))
                        .map(|mut r| {
                            r.entry = r.entry.redacted();
                            r
                        }),
                );
                if !full {
                    break;
                }
            }
        }
        let found = watch::look(&rows);
        let (person, readers) = (self.person(ctx).await?, self.readers(ctx));
        self.room(ctx, move |r| {
            for f in &found {
                r.find(&f.key, f.kind, &f.title, &f.detail, f.count, f.last)?;
            }
            r.watch(&person, &readers)?;
            r.set("looked", &r.now)
        })
        .await
    }
}

/// Only the owner, signed in to the panel.
fn owner(ctx: &Ctx) -> Result<(), AppError> {
    if ctx.authority().is_owner && matches!(ctx.actor, Actor::Human { .. }) {
        Ok(())
    } else {
        Err(AppError::forbidden(
            "Buna yalnızca işin sahibi, panelden karar verir",
        ))
    }
}

fn uses(v: &Version) -> Vec<String> {
    v.manifest.iter().flat_map(|m| m.uses.clone()).collect()
}

fn open_to(v: &Version, person: &Person) -> Value {
    json!(v.manifest.iter().map(|m| json!({
        "key": m.key, "title": m.title, "about": m.about, "place": m.place,
        "functions": m.functions.iter().filter(|f| !f.internal && room::may(&f.needs, person))
            .map(|f| json!({"name": f.name, "about": f.about, "write": f.write, "input": f.input})).collect::<Vec<_>>(),
        "screens": m.screens.iter().filter(|s| room::may(&s.needs, person))
            .map(|s| json!({"name": s.name, "title": s.title})).collect::<Vec<_>>(),
    })).collect::<Vec<_>>())
}

/// A request without the code in it.
pub(crate) fn brief(q: &room::Request) -> Value {
    json!({"id": q.id, "at": q.at, "by": q.by, "kind": q.kind, "title": q.title, "reason": q.reason, "status": q.status, "note": q.note, "decided_at": q.decided_at})
}

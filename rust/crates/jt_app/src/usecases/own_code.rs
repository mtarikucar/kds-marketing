//! A business's own modules: its agent writes them, Jeeta tries them on a copy of the business's
//! records, its owner says yes, and one step takes them back (ADR 0004).
//!
//! The code itself runs in a closed box ([`OwnCode`]) and changes nothing outside its own records.
//! What it wants done in Jeeta comes back from the run and is done here, as the caller, with the
//! tools the owner approved (`carry`). What it does with nobody there ([`turn`]) is done with
//! the permissions of those tools and no other, and never reaches a customer.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use jt_ledger::Actor;
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tracing::Instrument;
use uuid::Uuid;

use super::knowledge::conflict;
use super::modules::{self, Blueprint, InstallInput};
use super::showcase_records::{self, KeptRecords};
use super::{Deps, flow, ledger_entry};
use crate::catalog::{self, Risk};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::flow::{Feed, FlowReceiptRow, Listening, ReceiptOutcome};
use crate::ports::own_code::{
    AT, Alert, Alone, Caller, Change, Code, Fault, JeetaWrite, ModuleInfo, Moved, Origin, OwnCode,
    Person, Proposal, RESTS, Reach, Screen, ScreenName, Source, Status, Undone, Version, WRITES,
};
use crate::ports::showcase::PackedCode;

/// Records given to one module in one turn.
const RECORDS: u32 = 10;
/// How often the modules do what they do by themselves and look out for what they watch.
const EVERY: Duration = Duration::minutes(10);
/// After this long a turn begins nothing more; the rest is still due at the next one.
const TURN: std::time::Duration = std::time::Duration::from_secs(60);
/// How long a module's code waits for one answer of Jeeta.
const ANSWER: std::time::Duration = std::time::Duration::from_secs(30);

/// The use cases no module may ask for: they run the account, its people, its connections and
/// other modules, or hand work to somebody who would act beyond what the owner approved.
pub const CLOSED: &[&str] = &[
    "agents.",
    "api_keys.",
    "approvals.",
    "billing.",
    "capability.",
    "code.",
    "connector.",
    "devices.",
    "flow.service_provide",
    "flow.service_save",
    "flow.source_call",
    "flow.wire",
    "flow.runner_set",
    "modules.",
    "panel.",
    "roles.",
    "showcase.",
    "team.",
    "workspace.",
];

/// The use cases a module may ask for with nobody there: they change Jeeta's records and no
/// customer, no public page and no rule somebody set. Every other one that writes needs a person
/// who pressed ([`Reach::Contact`]), so a use case not thought about here is not open.
pub const ALONE: &[&str] = &[
    "content.area_claim",
    "content.area_progress",
    "content.area_release",
    "content.edit_command",
    "content.edit_plan",
    "content.render_add",
    "content.run_record",
    "design.file_upload",
    "design.recheck",
    "design.version_save",
    "events.ack",
    "flow.ack",
    "flow.emit",
    "flow.give",
    "ideas.board_put",
    "ideas.hook_score",
    "ideas.plan",
    "ideas.propose",
    "inbox.identities.add",
    "inbox.journeys.assign_owner",
    "inbox.journeys.open",
    "inbox.notes.add",
    "inbox.people.create",
    "inbox.people.set_kind",
    "inbox.snooze",
    "inbox.suppressions.add",
    "inbox.tasks.complete",
    "inbox.tasks.create",
    "inbox.unsnooze",
    "prospects.create",
    "prospects.score",
    "prospects.update",
    "research.tasks_claim",
    "research.tasks_close",
    "research.tasks_create",
    "results.insight_write",
    "results.review_write",
    "sales.order_heard",
    "sales.order_move",
    "sales.order_pay",
    "strategy.note_claim",
    "strategy.note_file",
    "strategy.note_release",
    "strategy.proposal_create",
    "studio.file_upload",
    "studio.file_upload_link",
    "studio.hypothesis_propose",
    "studio.judgment_record",
    "studio.material_add",
    "studio.material_analysis_claim",
    "studio.material_analysis_complete",
    "studio.material_analysis_fail",
    "studio.material_analysis_retry",
    "studio.material_production_claim",
    "studio.material_production_complete",
    "studio.material_production_fail",
    "studio.material_tag",
    "studio.olay_create",
    "studio.olay_update",
    "studio.post_render",
    "studio.project_create",
    "studio.project_materials",
    "studio.project_request",
    "studio.project_request_update",
    "studio.project_update",
    "studio.shoot_plan",
    "studio.shoot_request",
    "studio.shoot_resolve",
    "studio.trend_record",
];

/// What a module is told when it asks by itself for what only a press may set off.
pub const PRESSED: &str = "It does nothing by itself that can reach a customer: that happens only when a person presses the button";

/// What a module may do with `tool`; `None`: nothing.
pub fn reach(tool: &str) -> Option<Reach> {
    let case = catalog::by_mcp_tool(tool)?;
    let named = |id: &&str| case.id == *id || (id.ends_with('.') && case.id.starts_with(*id));
    if CLOSED.iter().any(named) {
        return None;
    }
    match case.risk {
        Risk::Read => Some(Reach::Read),
        Risk::Write if ALONE.contains(&case.id) => Some(Reach::Write),
        Risk::Write => Some(Reach::Contact),
        Risk::Spend | Risk::Destructive => None,
    }
}

// ---- what is told ----

#[derive(Clone, Debug, Serialize)]
pub struct OwnFunction {
    pub name: String,
    pub about: String,
    pub write: bool,
    pub input: Value,
}

/// A module as the caller may use it.
#[derive(Clone, Debug, Serialize)]
pub struct OwnModule {
    pub key: String,
    pub title: String,
    pub about: String,
    /// The built-in module whose page it opens in; `None`: a page of its own.
    pub place: Option<String>,
    pub functions: Vec<OwnFunction>,
    pub screens: Vec<ScreenName>,
}

/// A module that runs nowhere: the showcase's reviewer stopped it.
#[derive(Clone, Debug, Serialize)]
pub struct StoppedModule {
    pub key: String,
    pub title: String,
    pub why: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ListOut {
    pub modules: Vec<OwnModule>,
    pub stopped: Vec<StoppedModule>,
    /// What the modules look out for that is so now, the first of every module first.
    pub alerts: Vec<Alert>,
    /// The modules that were closed: Jeeta's list keeps their names, but there is nothing to add.
    pub closed: Vec<String>,
}

/// A tool a proposal names, with the module of Jeeta it belongs to.
#[derive(Clone, Debug, Serialize)]
pub struct Touch {
    pub tool: String,
    pub module: Option<&'static str>,
    pub reach: Option<Reach>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProposalOut {
    #[serde(flatten)]
    pub proposal: Proposal,
    pub touches: Vec<Touch>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StateOut {
    /// Whether the caller is who decides.
    pub may_decide: bool,
    pub version: i64,
    pub modules: Vec<ModuleInfo>,
    /// Those of them that do not run: a person removed them, or their place, from Jeeta's list.
    pub removed: Vec<String>,
    /// Those that do not run because the showcase's reviewer stopped them everywhere, with why.
    pub stopped: BTreeMap<String, String>,
    pub waiting: Vec<ProposalOut>,
    pub decided: Vec<ProposalOut>,
    pub versions: Vec<Version>,
    /// What the modules could not do lately.
    pub faults: Vec<Fault>,
    /// What modules from the store keep here, also those not in use any more.
    pub records: Vec<KeptRecords>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GuideOut {
    pub guide: &'static str,
    /// The modules of Jeeta a module may take its `place` in.
    pub places: Vec<Place>,
    pub modules: Vec<ModuleInfo>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub installed: bool,
}

/// One thing done in Jeeta because a run asked for it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Done {
    /// `None`: a follow-up of the module itself.
    pub tool: Option<String>,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunOut {
    pub result: Value,
    pub done: Vec<Done>,
    /// What it would have asked of Jeeta: only for a proposal that is tried.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub would: Vec<Would>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Would {
    pub tool: String,
    pub args: Value,
}

// ---- who ----

fn refuse(field: &str, message: impl Into<String>) -> AppError {
    AppError::validation(message, json!({ "field": field }))
}

/// Only the workspace's owner, in person: an agent brings their yes through
/// `jeeta_panel_do`, never its own.
pub(super) fn owner(ctx: &Ctx) -> Result<(), AppError> {
    if !matches!(ctx.actor, Actor::Human { .. }) {
        return Err(AppError::forbidden_with(
            "only a person decides what runs in their business",
            json!({ "reason": "human_required" }),
        ));
    }
    if !ctx.authority().is_owner {
        return Err(AppError::forbidden_with(
            "only the workspace's owner decides what runs in it",
            json!({ "reason": "owner_only" }),
        ));
    }
    Ok(())
}

/// How the code of `ctx`'s workspace meets its caller, and reads Jeeta as them.
async fn caller(deps: &Deps, ctx: &Ctx) -> Result<Caller, AppError> {
    let id = match &ctx.actor {
        Actor::Human { user_id } | Actor::Agent { user_id, .. } => Some(*user_id),
        Actor::System { .. } => None,
    };
    let name = match id {
        Some(id) => {
            let mut user = deps.uow.user().await?;
            let found = user.users().find_by_id(id).await?;
            found.map_or_else(|| "?".into(), |u| u.display_name)
        }
        None => "Jeeta".into(),
    };
    let person = Person {
        id: id.map(|id| id.to_string()),
        name: if matches!(ctx.actor, Actor::Agent { .. }) {
            format!("an agent for {name}")
        } else {
            name
        },
        role: ctx.role_key.clone(),
        permissions: ctx.permissions.iter().map(Permission::key).collect(),
        agent: matches!(ctx.actor, Actor::Agent { .. }),
    };
    let (tools, who) = (Arc::clone(&deps.jeeta_tools), ctx.clone());
    Ok(Caller {
        workspace_id: ctx.workspace_id,
        now: ctx.now,
        person,
        ask: Arc::new(move |tool, args| {
            let (tools, who) = (Arc::clone(&tools), who.clone());
            Box::pin(async move {
                let read = tools.call(&who, &tool, args);
                match tokio::time::timeout(ANSWER, read).await {
                    Ok(read) => read.map_err(|e| format!("{}{AT}{tool}", e.message)),
                    Err(_) => Err(format!("Jeeta did not answer in time{AT}{tool}")),
                }
            })
        }),
    })
}

/// The workspace's modules that stand in Jeeta's own list: one a person removed there, or whose
/// place was removed, neither shows nor runs.
async fn standing(deps: &Deps, ws: WorkspaceId) -> Result<Vec<ModuleInfo>, AppError> {
    let held = deps.own_code.held(ws).await?;
    if held.modules.is_empty() {
        return Ok(vec![]);
    }
    let mut repos = deps.uow.tenant(ws).await?;
    let installed = modules::installed_ids(repos.as_mut()).await?;
    drop(repos);
    let stopped = stopped(deps, ws, &held.modules).await?;
    let stands = |m: &ModuleInfo| {
        installed.contains(m.place.as_ref().unwrap_or(&m.key)) && !stopped.contains_key(&m.key)
    };
    let today = |mut m: ModuleInfo| {
        m.place = m.place.map(modules::today);
        m
    };
    Ok(held.modules.into_iter().map(today).filter(stands).collect())
}

/// Those of `modules` that the showcase's reviewer stopped, with why. One that was changed here is
/// still the version it was taken as.
async fn stopped(
    deps: &Deps,
    ws: WorkspaceId,
    modules: &[ModuleInfo],
) -> Result<BTreeMap<String, String>, AppError> {
    let mut repos = deps.uow.tenant(ws).await?;
    let stops = repos.showcase().stops().await?;
    if stops.is_empty() {
        return Ok(BTreeMap::new());
    }
    let takings = repos.showcase().takings().await?;
    drop(repos);
    let mut out = BTreeMap::new();
    for m in modules {
        let source = deps.own_code.source(ws, &m.key, None).await?;
        let Some(offer) = source.apart else { continue };
        let taken = takings.iter().find(|t| t.offer_id.to_string() == offer);
        let version = source.base.or(taken.map(|t| i64::from(t.version)));
        let stop = stops
            .iter()
            .find(|s| version.is_some_and(|v| s.is_of(&offer, v)));
        if let Some(s) = stop {
            out.insert(m.key.clone(), s.why.clone());
        }
    }
    Ok(out)
}

fn is_stopped(why: &str) -> AppError {
    AppError::conflict_with(
        format!(
            "Jeeta stopped this module everywhere: {why}. Its records are kept. It runs again once \
             Jeeta lets it, or with a newer version from the store; or close it"
        ),
        json!({ "reason": "stopped", "why": why }),
    )
}

/// Refuses a proposal that brings a stopped version, or a change to one that runs here.
async fn may_come(
    deps: &Deps,
    ws: WorkspaceId,
    module: &str,
    from: Option<&Origin>,
) -> Result<(), AppError> {
    let why = if let Some(from) = from {
        let mut repos = deps.uow.tenant(ws).await?;
        let mut stops = repos.showcase().stops().await?.into_iter();
        let stop = stops.find(|s| s.is_of(&from.offer, from.version));
        stop.map(|s| s.why)
    } else {
        let mut held = deps.own_code.held(ws).await?.modules;
        held.retain(|m| m.key == module);
        stopped(deps, ws, &held).await?.remove(module)
    };
    why.map_or(Ok(()), |why| Err(is_stopped(&why)))
}

async fn note(deps: &Deps, ctx: &Ctx, what: &str, payload: Value) -> Result<(), AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let entry = ledger_entry(ctx, what, "workspace", ctx.workspace_id, payload)?;
    repos.ledger().append(entry).await?;
    repos.commit().await
}

// ---- everybody's side ----

/// `code.list`: the modules whose screens and jobs the caller may use.
pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<ListOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let person = caller(deps, ctx).await?.person;
    let standing = standing(deps, ctx.workspace_id).await?;
    let held = deps.own_code.held(ctx.workspace_id).await?;
    let stopped = stopped(deps, ctx.workspace_id, &held.modules).await?;
    let stopped = held.modules.iter().filter_map(|m| {
        Some(StoppedModule {
            key: m.key.clone(),
            title: m.title.clone(),
            why: stopped.get(&m.key)?.clone(),
        })
    });
    let mut alerts = held.alerts;
    alerts.retain(|a| {
        let m = standing.iter().find(|m| m.key == a.module);
        m.is_some_and(|m| reads_all(deps, ctx, m))
    });
    Ok(ListOut {
        modules: standing.iter().map(|m| open_to(m, &person)).collect(),
        stopped: stopped.collect(),
        alerts: first_of_each(alerts),
        closed: held.closed,
    })
}

/// Whether the caller may read all that `m` reads: what its watches say was read with nobody's
/// permissions but its own.
fn reads_all(deps: &Deps, ctx: &Ctx, m: &ModuleInfo) -> bool {
    let mut reads = m.uses.iter().filter(|t| reach(t) == Some(Reach::Read));
    reads.all(|t| {
        let any = deps.jeeta_tools.permissions(t);
        any.is_some_and(|any| any.iter().any(|p| ctx.permissions.contains(p)))
    })
}

fn open_to(m: &ModuleInfo, person: &Person) -> OwnModule {
    let functions = m
        .functions
        .iter()
        .filter(|f| !f.internal && person.may(&f.needs));
    let screens = m.screens.iter().filter(|s| person.may(&s.needs));
    OwnModule {
        key: m.key.clone(),
        title: m.title.clone(),
        about: m.about.clone(),
        place: m.place.clone(),
        functions: functions
            .map(|f| OwnFunction {
                name: f.name.clone(),
                about: f.about.clone(),
                write: f.write,
                input: f.input.clone(),
            })
            .collect(),
        screens: screens
            .map(|s| ScreenName {
                name: s.name.clone(),
                title: s.title.clone(),
            })
            .collect(),
    }
}

/// The first of every watch, then the second of every watch: a long list of one module does not
/// push another's most urgent one out of sight.
fn first_of_each(alerts: Vec<Alert>) -> Vec<Alert> {
    let mut seen = std::collections::BTreeMap::<(String, String), usize>::new();
    let mut ranked: Vec<_> = alerts
        .into_iter()
        .map(|a| {
            let place = seen.entry((a.module.clone(), a.watch.clone())).or_default();
            *place += 1;
            (*place, a)
        })
        .collect();
    ranked.sort_by_key(|(place, _)| *place);
    ranked.into_iter().map(|(_, a)| a).collect()
}

/// `code.screen`: a screen of a module; with `proposal`, as that proposal would bring it.
pub async fn screen(
    deps: &Deps,
    ctx: &Ctx,
    proposal: Option<i64>,
    module: &str,
    name: &str,
) -> Result<Screen, AppError> {
    admit(deps, ctx, proposal, module).await?;
    let caller = caller(deps, ctx).await?;
    deps.own_code.screen(&caller, proposal, module, name).await
}

async fn admit(
    deps: &Deps,
    ctx: &Ctx,
    proposal: Option<i64>,
    module: &str,
) -> Result<(), AppError> {
    if let Some(id) = proposal {
        ctx.require(Permission::CapabilitiesManage)?;
        let all = deps.own_code.history(ctx.workspace_id).await?.proposals;
        return match all.iter().find(|p| p.id == id) {
            Some(p) => may_come(deps, ctx.workspace_id, &p.module, p.from.as_ref()).await,
            None => Ok(()),
        };
    }
    ctx.require(Permission::WorkspaceRead)?;
    let standing = standing(deps, ctx.workspace_id).await?;
    if standing.iter().any(|m| m.key == module) {
        return Ok(());
    }
    let held = deps.own_code.held(ctx.workspace_id).await?.modules;
    let stopped = stopped(deps, ctx.workspace_id, &held).await?;
    Err(stopped.get(module).map_or_else(
        || AppError::module_not_installed(module),
        |why| is_stopped(why),
    ))
}

/// `code.run`: runs a module's function, then does in Jeeta what it asked for, as the caller.
/// With `proposal`, over that proposal's own copy of the records, and nothing is done in Jeeta.
pub async fn run(
    deps: &Deps,
    ctx: &Ctx,
    proposal: Option<i64>,
    module: &str,
    name: &str,
    input: Value,
) -> Result<RunOut, AppError> {
    admit(deps, ctx, proposal, module).await?;
    let (deps, ctx) = (deps.clone(), ctx.clone());
    let (module, name) = (module.to_owned(), name.to_owned());
    uncut(async move { press(&deps, &ctx, proposal, &module, &name, input).await }).await
}

/// Runs `work` to its end also when whoever asked for it has gone.
async fn uncut<T: Send + 'static>(
    work: impl Future<Output = Result<T, AppError>> + Send + 'static,
) -> Result<T, AppError> {
    let work = tokio::spawn(crate::work::beside(
        work.instrument(tracing::Span::current()),
    ));
    work.await
        .map_err(|_| AppError::internal("the workspace's own modules stopped"))?
}

async fn press(
    deps: &Deps,
    ctx: &Ctx,
    proposal: Option<i64>,
    module: &str,
    name: &str,
    input: Value,
) -> Result<RunOut, AppError> {
    let caller = caller(deps, ctx).await?;
    let own = &deps.own_code;
    let ran = own.run(&caller, proposal, module, name, input).await?;
    if proposal.is_some() {
        let would = ran.writes.into_iter().map(|w| Would {
            tool: w.tool,
            args: w.args,
        });
        return Ok(RunOut {
            result: ran.result,
            done: vec![],
            would: would.collect(),
        });
    }
    Ok(RunOut {
        done: carry(deps, ctx, &caller, ran.writes).await,
        result: ran.result,
        would: vec![],
    })
}

/// Does what a run asked of Jeeta. Its records are kept already: a refusal here is told to the
/// module's follow-up and to the caller, it does not take them back.
async fn carry(deps: &Deps, ctx: &Ctx, caller: &Caller, writes: Vec<JeetaWrite>) -> Vec<Done> {
    let mut queue = VecDeque::from(writes);
    let (mut done, mut asked) = (Vec::new(), queue.len());
    while let Some(w) = queue.pop_front() {
        let out = ask(deps, ctx, &w).await;
        done.push(Done {
            tool: Some(w.tool.clone()),
            ok: out.is_ok(),
            error: out.as_ref().err().map(|e| e.message.clone()),
        });
        match tell(deps, caller, &w, out, WRITES.saturating_sub(asked)).await {
            Ok(more) => {
                asked += more.len();
                queue.extend(more);
            }
            Err(e) => done.push(Done {
                tool: None,
                ok: false,
                error: Some(e.message),
            }),
        }
    }
    done
}

/// One thing a run asked for, done in Jeeta as `ctx`. That its module may ask for the tool at all
/// was seen when it did ([`OwnCode::run`]).
async fn ask(deps: &Deps, ctx: &Ctx, w: &JeetaWrite) -> Result<Value, Undone> {
    let alone = matches!(ctx.actor, Actor::System { .. });
    match reach(&w.tool) {
        Some(Reach::Write | Reach::Contact) if !alone => {}
        Some(Reach::Write) => {}
        _ => {
            let why = format!("{PRESSED}{AT}{}", w.tool);
            return Err(AppError::forbidden(why).into());
        }
    }
    deps.own_code.began(ctx.workspace_id, w.id).await?;
    let done = deps.jeeta_tools.call(ctx, &w.tool, w.args.clone()).await;
    done.map_err(Undone::from)
}

/// Tells the module how something it asked for went, and forgets it. Answers what the module asks
/// for because of it, `most` things at the most.
async fn tell(
    deps: &Deps,
    caller: &Caller,
    w: &JeetaWrite,
    out: Result<Value, Undone>,
    most: usize,
) -> Result<Vec<JeetaWrite>, AppError> {
    let told = match &w.then {
        Some(then) => {
            let input = then.told(out);
            let ran = deps.own_code.follow(caller, then, input, most).await;
            ran.map(|r| r.writes)
        }
        None => Ok(vec![]),
    };
    deps.own_code.ended(caller.workspace_id, w.id).await?;
    told
}

// ---- the agent's side ----

/// `code.guide`: how a module is written, and what there is already.
pub async fn guide(deps: &Deps, ctx: &Ctx) -> Result<GuideOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let listed = modules::list(deps, ctx).await?.modules;
    let places = listed.into_iter().filter(|m| m.blueprint.builtin);
    Ok(GuideOut {
        guide: deps.own_code.guide(),
        places: places
            .map(|m| Place {
                id: m.blueprint.id,
                name: m.blueprint.name,
                installed: m.installed,
            })
            .collect(),
        modules: deps.own_code.held(ctx.workspace_id).await?.modules,
    })
}

/// `code.state`: what waits, what was decided, what runs and what does not go well.
pub async fn state(deps: &Deps, ctx: &Ctx) -> Result<StateOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let held = deps.own_code.held(ctx.workspace_id).await?;
    let history = deps.own_code.history(ctx.workspace_id).await?;
    let runs = standing(deps, ctx.workspace_id).await?;
    let stopped = stopped(deps, ctx.workspace_id, &held.modules).await?;
    let off =
        |m: &&ModuleInfo| !runs.iter().any(|r| r.key == m.key) && !stopped.contains_key(&m.key);
    let removed = held.modules.iter().filter(off);
    let records = showcase_records::kept(deps, ctx, &history.proposals).await?;
    let (waiting, decided) = history
        .proposals
        .into_iter()
        .map(told)
        .partition(|p| p.proposal.status == Status::Waiting);
    Ok(StateOut {
        records,
        may_decide: ctx.authority().is_owner,
        version: held.version,
        removed: removed.map(|m| m.key.clone()).collect(),
        stopped,
        modules: held.modules,
        waiting,
        decided,
        versions: history.versions,
        faults: history.faults,
    })
}

fn told(proposal: Proposal) -> ProposalOut {
    let tools = proposal.report.reads.iter().chain(&proposal.report.writes);
    ProposalOut {
        touches: touches(tools),
        proposal,
    }
}

pub(super) fn touches<'a>(tools: impl IntoIterator<Item = &'a String>) -> Vec<Touch> {
    let touch = |tool: &String| Touch {
        tool: tool.clone(),
        module: flow::tool_module(tool),
        reach: reach(tool),
    };
    tools.into_iter().map(touch).collect()
}

/// `code.read`: a module's code and tests; with `proposal`, those it would bring.
pub async fn read(
    deps: &Deps,
    ctx: &Ctx,
    module: &str,
    proposal: Option<i64>,
) -> Result<Source, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    deps.own_code
        .source(ctx.workspace_id, module, proposal)
        .await
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposeInput {
    pub module: String,
    /// The whole module; left out to close it.
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub tests: String,
    /// For the owner, in their words: what gets better and why.
    pub reason: String,
    /// The waiting proposal it corrects: taken back only when this one takes its place.
    #[serde(default)]
    pub replaces: Option<i64>,
}

/// `code.propose`: tries a change on a copy and, when it holds, puts it before the owner.
pub async fn propose(deps: &Deps, ctx: &Ctx, input: ProposeInput) -> Result<ProposalOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let change = Change {
        key: input.module,
        code: input.code,
        tests: input.tests,
        from: None,
    };
    if change.code.is_some() {
        may_come(deps, ctx.workspace_id, &change.key, None).await?;
    }
    put(deps, ctx, change, &input.reason, input.replaces).await
}

/// Puts a module another business offers before the owner, tried like the business's own. Its key
/// must be free here, or held by an earlier version of the same offer.
pub async fn bring(
    deps: &Deps,
    ctx: &Ctx,
    code: Code,
    reason: &str,
) -> Result<ProposalOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let change = Change {
        key: code.key,
        code: Some(code.code),
        tests: code.tests,
        from: code.from,
    };
    put(deps, ctx, change, reason, None).await
}

/// Module `m` as it first comes into the list of modules.
fn as_listed(m: &ModuleInfo) -> Blueprint {
    Blueprint {
        id: m.key.clone(),
        name: m.title.clone(),
        description: m.about.clone(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec![],
        builtin: false,
        consumes: m.takes(),
        produces: m.gives.clone(),
        formats: vec![],
        answers: Default::default(),
    }
}

/// A module of this workspace with code of its own, as it may be offered.
#[derive(Clone)]
pub(super) struct Offered {
    pub(super) packed: PackedCode,
    /// What it is, for one inside a page of Jeeta's, which has no place in the list of modules.
    pub(super) in_a_page: Option<Blueprint>,
}

/// Module `key` as this workspace may offer it: `None` when no code of its own runs under that
/// name. It is opened alone, as it will be at whoever takes it.
pub(super) async fn offered(
    deps: &Deps,
    ctx: &Ctx,
    key: &str,
) -> Result<Option<Offered>, AppError> {
    let own = &deps.own_code;
    let held = own.held(ctx.workspace_id).await?;
    if held.modules.iter().all(|m| m.key != key) {
        return Ok(None);
    }
    let source = own.source(ctx.workspace_id, key, None).await?;
    if source.apart.is_some() {
        return Err(conflict(
            "not_your_module",
            "this module came from another business: only who built it offers it",
        ));
    }
    let code = Code {
        key: key.to_owned(),
        code: source.code.unwrap_or_default(),
        tests: source.tests,
        from: None,
        apart: None,
        base: None,
        stays: false,
    };
    let info = own.examine(&code).await?;
    let in_a_page = info.place.is_some().then(|| as_listed(&info));
    let packed = PackedCode {
        code: code.code,
        tests: code.tests,
        uses: info.uses,
        does: info.does.into_iter().map(|d| d.about).collect(),
        screens: info.screens.into_iter().map(|s| s.title).collect(),
        health_records: false,
    };
    Ok(Some(Offered { packed, in_a_page }))
}

/// Whether the module `offer` brought here runs, also after a change made here.
pub(super) async fn runs(
    deps: &Deps,
    ws: WorkspaceId,
    offer: Uuid,
    key: &str,
) -> Result<bool, AppError> {
    let held = deps.own_code.held(ws).await?;
    if held.modules.iter().all(|m| m.key != key) {
        return Ok(false);
    }
    let source = deps.own_code.source(ws, key, None).await?;
    Ok(source.apart == Some(offer.to_string()))
}

/// Whether the module `key` that `offer` brought still runs code here, but a person took it off the
/// list of modules.
pub(super) async fn off_the_list(
    deps: &Deps,
    ws: WorkspaceId,
    offer: Uuid,
    key: &str,
) -> Result<bool, AppError> {
    let mut repos = deps.uow.tenant(ws).await?;
    let listed = modules::load(repos.as_mut()).await?.modules;
    drop(repos);
    let off = listed.iter().any(|m| m.blueprint.id == key && !m.installed);
    Ok(off && runs(deps, ws, offer, key).await?)
}

/// The last proposal that brings `version` of `offer`.
pub(super) async fn brought(
    deps: &Deps,
    ws: WorkspaceId,
    offer: Uuid,
    version: i64,
) -> Result<Option<Proposal>, AppError> {
    let from = |p: &Proposal| {
        let o = p.from.as_ref();
        o.is_some_and(|o| o.offer == offer.to_string() && o.version == version)
    };
    let all = deps.own_code.history(ws).await?.proposals;
    Ok(all.into_iter().filter(from).max_by_key(|p| p.id))
}

/// Jeeta carrying out what the owner already agreed to: it may manage the modules here, and do what
/// the tools `uses` need, so that a module is tried with what it will read.
pub(super) fn agreed(deps: &Deps, ctx: &Ctx, uses: &[String]) -> Ctx {
    let needed = uses.iter().filter_map(|t| deps.jeeta_tools.permissions(t));
    let mut ctx = ctx.clone();
    ctx.permissions.extend(needed.flatten().copied());
    ctx.permissions
        .extend([Permission::CapabilitiesManage, Permission::WorkspaceRead]);
    ctx
}

/// Puts a waiting proposal live without its being asked again: the owner's yes was given when
/// they bought it ([`super::showcase_sales::buy`]), or covers all this version may do
/// ([`super::showcase_updates`]).
pub(super) async fn put_live(deps: &Deps, ctx: &Ctx, id: i64) -> Result<ProposalOut, AppError> {
    let (deps, ctx) = (deps.clone(), ctx.clone());
    uncut(async move { answer(&deps, &ctx, id, true, "").await }).await
}

/// Takes out for good what `offer` brought here, and what of it waits for the owner. Its records
/// stay for the same offer, for `showcase_records::KEPT_FOR`.
pub(super) async fn close(deps: &Deps, ctx: &Ctx, offer: Uuid) -> Result<(), AppError> {
    let ctx = &agreed(deps, ctx, &[]);
    let caller = caller(deps, ctx).await?;
    let why = "The module from the store has run out or was refunded";
    let moved = deps
        .own_code
        .withdraw(&caller, &offer.to_string(), why)
        .await?;
    withdrawn(deps, ctx, offer, moved).await
}

/// [`close`], and its records are deleted with every copy of them. `false`: it is in use again.
pub(super) async fn erase(deps: &Deps, ctx: &Ctx, offer: Uuid) -> Result<bool, AppError> {
    let ctx = &agreed(deps, ctx, &[]);
    let caller = caller(deps, ctx).await?;
    // Nobody puts it back on the list while it is deleted.
    let mut list = deps.uow.tenant(ctx.workspace_id).await?;
    list.workspace().lock().await?;
    if showcase_records::in_use(deps, ctx.workspace_id)
        .await?
        .contains(&offer)
    {
        return Ok(false);
    }
    let days = showcase_records::KEPT_FOR.whole_days();
    let why = format!("The module from the store was not in use for {days} days");
    let erased = deps.own_code.erase(&caller, &offer.to_string(), &why).await;
    drop(list);
    withdrawn(deps, ctx, offer, erased?).await?;
    note(deps, ctx, "code.erased", json!({ "offer": offer })).await?;
    Ok(true)
}

async fn withdrawn(
    deps: &Deps,
    ctx: &Ctx,
    offer: Uuid,
    moved: Option<Moved>,
) -> Result<(), AppError> {
    if let Some(moved) = moved {
        list_follows(deps, ctx, &moved).await;
        let what = json!({"offer": offer, "version": moved.n});
        note(deps, ctx, "code.withdrawn", what).await?;
    }
    Ok(())
}

/// What of an offer's code stands in a workspace.
#[derive(Clone, Debug, Default)]
pub(super) struct Standing {
    pub(super) runs: bool,
    /// The version that runs; `None` when it was changed here since.
    pub(super) version: Option<i64>,
    /// Whether it stands inside one of the list's modules instead of by itself.
    pub(super) inside: bool,
    /// The proposal of it that waits for the owner.
    pub(super) waits: Option<i64>,
}

/// What the offers of the showcase brought to `ws`, by offer.
pub(super) async fn from_offers(
    deps: &Deps,
    ws: WorkspaceId,
) -> Result<BTreeMap<String, Standing>, AppError> {
    let own = &deps.own_code;
    let mut all = BTreeMap::<String, Standing>::new();
    for m in own.held(ws).await?.modules {
        let source = own.source(ws, &m.key, None).await?;
        if let Some(offer) = source.apart {
            let one = all.entry(offer).or_default();
            one.runs = true;
            one.inside = m.place.is_some();
            one.version = source.from.map(|o| o.version);
        }
    }
    for p in own.history(ws).await?.proposals {
        if let Some(from) = p.from.filter(|_| p.status == Status::Waiting) {
            let one = all.entry(from.offer).or_default();
            one.waits = one.waits.max(Some(p.id));
        }
    }
    Ok(all)
}

/// The module here that has the name `key` already, so that `offer` cannot bring one.
pub(super) async fn in_the_way(
    deps: &Deps,
    ctx: &Ctx,
    offer: Uuid,
    key: &str,
) -> Result<Option<String>, AppError> {
    let held = deps.own_code.held(ctx.workspace_id).await?;
    if let Some(m) = held.modules.iter().find(|m| m.key == key) {
        let ours = runs(deps, ctx.workspace_id, offer, key).await?;
        return Ok((!ours).then(|| m.title.clone()));
    }
    Ok(free(deps, ctx, key).await.is_err().then(|| key.to_owned()))
}

async fn put(
    deps: &Deps,
    ctx: &Ctx,
    change: Change,
    reason: &str,
    replaces: Option<i64>,
) -> Result<ProposalOut, AppError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 400 {
        return Err(refuse("reason", "reason has 1 to 400 characters"));
    }
    if change.code.is_some() {
        free(deps, ctx, &change.key).await?;
    }
    let caller = caller(deps, ctx).await?;
    let mut proposal = deps
        .own_code
        .propose(&caller, change, reason, replaces)
        .await?;
    if proposal.status == Status::Waiting {
        let closed = closed_place(deps, ctx, &proposal).await?;
        proposal.report.warnings.extend(closed);
        let what = json!({"proposal": proposal.id, "module": proposal.module});
        note(deps, ctx, "code.proposed", what).await?;
    }
    Ok(told(proposal))
}

/// Refuses a key under which something else already stands in Jeeta's list of modules.
async fn free(deps: &Deps, ctx: &Ctx, key: &str) -> Result<(), AppError> {
    let held = deps.own_code.held(ctx.workspace_id).await?;
    if held.modules.iter().any(|m| m.key == key) || held.closed.iter().any(|k| k == key) {
        return Ok(());
    }
    let listed = modules::list(deps, ctx).await?.modules;
    let mut brought = listed.iter().filter(|m| !m.blueprint.builtin);
    if brought.any(|m| m.blueprint.id == key) {
        return Err(AppError::conflict_with(
            "another module of this workspace has this name",
            json!({ "module": key }),
        ));
    }
    Ok(())
}

/// What to say when `proposal` joins a module of Jeeta that is not installed: it would run where
/// nobody can see it.
async fn closed_place(
    deps: &Deps,
    ctx: &Ctx,
    proposal: &Proposal,
) -> Result<Option<String>, AppError> {
    let Some(place) = proposal.report.place.as_ref().filter(|_| !proposal.closes) else {
        return Ok(None);
    };
    let listed = modules::list(deps, ctx).await?.modules;
    let home = listed.iter().find(|m| m.blueprint.id == *place);
    Ok(home.filter(|m| !m.installed).map(|m| {
        let name = &m.blueprint.name;
        format!("Open the \"{name}\" module first: this module works on its page")
    }))
}

/// `code.take_back`: takes back a proposal the owner has not answered.
pub async fn take_back(
    deps: &Deps,
    ctx: &Ctx,
    id: i64,
    why: &str,
) -> Result<ProposalOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let why = why.trim();
    if why.is_empty() || why.chars().count() > 400 {
        return Err(refuse("why", "why has 1 to 400 characters"));
    }
    let caller = caller(deps, ctx).await?;
    let proposal = deps
        .own_code
        .settle(&caller, id, Status::TakenBack, why)
        .await?;
    let what = json!({"proposal": id, "module": proposal.module});
    note(deps, ctx, "code.taken_back", what).await?;
    Ok(told(proposal))
}

// ---- the owner's side ----

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideInput {
    pub yes: bool,
    #[serde(default)]
    pub why: String,
}

/// `code.decide`: the owner's yes or no to a waiting proposal. A yes tries it once more on
/// today's records; the answer's status says whether it went live.
pub async fn decide(
    deps: &Deps,
    ctx: &Ctx,
    id: i64,
    input: DecideInput,
) -> Result<ProposalOut, AppError> {
    owner(ctx)?;
    let why = input.why.trim();
    if why.chars().count() > 1_000 {
        return Err(refuse("why", "why has at most 1000 characters"));
    }
    let (deps, ctx, why) = (deps.clone(), ctx.clone(), why.to_owned());
    uncut(async move { answer(&deps, &ctx, id, input.yes, &why).await }).await
}

async fn answer(
    deps: &Deps,
    ctx: &Ctx,
    id: i64,
    yes: bool,
    why: &str,
) -> Result<ProposalOut, AppError> {
    let caller = caller(deps, ctx).await?;
    let own = &deps.own_code;
    let mut proposal = if yes {
        let proposals = own.history(ctx.workspace_id).await?.proposals;
        if let Some(p) = proposals.iter().find(|p| p.id == id && !p.closes) {
            free(deps, ctx, &p.module).await?;
            may_come(deps, ctx.workspace_id, &p.module, p.from.as_ref()).await?;
            if let Some(from) = &p.from {
                super::showcase::still_ours(deps, ctx, &from.offer).await?;
            }
            if let Some(why) = closed_place(deps, ctx, p).await? {
                let details = json!({"own_code": true, "module": p.report.place});
                return Err(AppError::conflict_with(why, details));
            }
        }
        let (proposal, moved) = own.accept(&caller, id).await?;
        if let Some(moved) = moved {
            list_follows(deps, ctx, &moved).await;
        }
        proposal
    } else {
        own.settle(&caller, id, Status::Refused, why).await?
    };
    let what = json!({"proposal": id, "module": proposal.module});
    match proposal.status {
        Status::Live => note(deps, ctx, "code.went_live", what).await?,
        Status::Refused => note(deps, ctx, "code.refused", what).await?,
        _ => {}
    }
    proposal.report.warnings.dedup();
    Ok(told(proposal))
}

/// `code.undo`: the last change taken back, by the owner. Records stay.
pub async fn undo(deps: &Deps, ctx: &Ctx, version: i64) -> Result<StateOut, AppError> {
    owner(ctx)?;
    let (deps, ctx) = (deps.clone(), ctx.clone());
    uncut(async move {
        let caller = caller(&deps, &ctx).await?;
        let moved = deps.own_code.undo(&caller, version).await?;
        list_follows(&deps, &ctx, &moved).await;
        note(&deps, &ctx, "code.undone", json!({ "version": version })).await?;
        state(&deps, &ctx).await
    })
    .await
}

/// Brings Jeeta's own list in line with what went live. When it cannot now, the clock does
/// ([`turn`]): what went live stays so.
async fn list_follows(deps: &Deps, ctx: &Ctx, moved: &Moved) {
    let followed = match register(deps, ctx, moved).await {
        Ok(()) => deps.own_code.moved(ctx.workspace_id, moved.n).await,
        failed => failed,
    };
    if let Err(e) = followed {
        tracing::error!(
            tags.module = crate::gate::OWN_CODE,
            error = %e,
            "the list of modules did not follow a business's own yet"
        );
    }
}

/// Brings Jeeta's own list of modules in line: a module without a `place` stands there by itself,
/// linked by the records it takes and gives.
async fn register(deps: &Deps, ctx: &Ctx, moved: &Moved) -> Result<(), AppError> {
    let own = |all: &[ModuleInfo]| -> Vec<ModuleInfo> {
        let own = all.iter().filter(|m| m.place.is_none());
        own.cloned().collect()
    };
    let (before, after) = (own(&moved.before), own(&moved.after));
    let listed = modules::list(deps, ctx).await?.modules;
    let row = |key: &str| listed.iter().find(|l| l.blueprint.id == key);
    for m in &after {
        // One a person removed from the list stays removed while something else changes.
        let same = before.iter().any(|b| b == m);
        if same && row(&m.key).is_some_and(|l| !l.installed) {
            continue;
        }
        // A module's name in the list is the one it first came with.
        let mut blueprint = row(&m.key).map_or_else(|| as_listed(m), |l| l.blueprint.clone());
        blueprint.consumes = m.takes();
        blueprint.produces.clone_from(&m.gives);
        let input = InstallInput {
            blueprint: Some(blueprint),
        };
        modules::install(deps, ctx, &m.key, input).await?;
    }
    for m in &before {
        if !after.iter().any(|a| a.key == m.key) && row(&m.key).is_some_and(|l| l.installed) {
            modules::remove(deps, ctx, &m.key).await?;
        }
    }
    begin(deps, ctx, moved).await
}

/// A module is given the records that come from now on: those already there when it began to act
/// on their kind are marked as skipped.
async fn begin(deps: &Deps, ctx: &Ctx, moved: &Moved) -> Result<(), AppError> {
    let at = OffsetDateTime::parse(&moved.at, &Rfc3339).unwrap_or(ctx.now);
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    for m in &moved.after {
        let old = moved.before.iter().find(|b| b.key == m.key);
        let old = old.map(ModuleInfo::takes).unwrap_or_default();
        let mut kinds = m.takes();
        kinds.retain(|k| !old.contains(k));
        if !kinds.is_empty() {
            let mark = mark(ctx, m, Uuid::nil(), ReceiptOutcome::Skipped);
            let to = Listening {
                consumer: &m.key,
                given: &flow::given_to(&m.key),
                feeds: &Feed::everyone(&kinds),
            };
            repos.flow().mark_waiting(to, at, &mark).await?;
        }
    }
    repos.commit().await
}

fn mark(ctx: &Ctx, m: &ModuleInfo, record: Uuid, outcome: ReceiptOutcome) -> FlowReceiptRow {
    FlowReceiptRow {
        record_id: record,
        consumer: m.key.clone(),
        note: String::new(),
        acked_by: ctx.actor.clone(),
        acked_at: ctx.now,
        outcome,
    }
}

// ---- by itself ----

/// Jeeta itself, for what no person presses: it may do what the tools the owner approved need,
/// and nothing else.
pub(super) fn itself(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
    modules: &[ModuleInfo],
) -> Ctx {
    let tools: BTreeSet<&String> = modules.iter().flat_map(|m| &m.uses).collect();
    let needed = tools
        .into_iter()
        .filter_map(|t| deps.jeeta_tools.permissions(t))
        .flatten();
    Ctx {
        workspace_id: ws,
        actor: Actor::System {
            component: "own_code".into(),
        },
        permissions: needed.copied().collect(),
        role_key: None,
        now,
        agent_connection_id: None,
    }
}

/// One turn of the clock for one workspace: what a stopped server left is ended, new records go to
/// the modules that act on them, and every few minutes the modules do what they do by themselves
/// and look out for what they watch. Answers how many things ran; one that fails is kept with the
/// module and stops no other.
pub async fn turn(deps: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let begun = Instant::now();
    let own: &dyn OwnCode = deps.own_code.as_ref();
    let left = own.left(ws, now).await?;
    if let Some(moved) = left.moved {
        let ctx = agreed(deps, &itself(deps, ws, now, &[]), &[]);
        list_follows(deps, &ctx, &moved).await;
    }
    let mut modules = standing(deps, ws).await?;
    if modules.is_empty() {
        return Ok(0);
    }
    let held = own.held(ws).await?.modules;
    let stopped = stopped(deps, ws, &held).await?;
    let ctx = itself(deps, ws, now, &modules);
    let caller = caller(deps, &ctx).await?;
    for (w, begun) in left.writes {
        // It is told once it runs again.
        if stopped.contains_key(&w.module) {
            continue;
        }
        end(deps, &ctx, &caller, &w, begun).await;
    }
    // Every module is once the first, so that a slow one does not stand before the others for ever.
    let first = usize::from(now.minute()) % modules.len();
    modules.rotate_left(first);
    let mut ran = 0;
    for m in &modules {
        ran += feed(deps, &ctx, &caller, m, begun).await?;
    }
    for m in &modules {
        for d in &m.does {
            let key = format!("did:{}/{}", m.key, d.name);
            if begun.elapsed() < TURN
                && own.due(ws, &key, now, EVERY).await?
                && may_work(deps, &caller, m, now).await?
            {
                alone(deps, &ctx, &caller, m, Alone::Does(d.name.clone())).await;
                ran += 1;
            }
        }
        let key = format!("looked:{}", m.key);
        if !m.watch.is_empty()
            && begun.elapsed() < TURN
            && own.due(ws, &key, now, EVERY).await?
            && may_work(deps, &caller, m, now).await?
        {
            own.watch(&caller, &m.key).await?;
            ran += 1;
        }
    }
    Ok(ran)
}

/// Whether a module may do something by itself now. Asked right before, since a turn is long: it may
/// have been stopped, or have run as much as it may today, which is then kept as a fault.
async fn may_work(
    deps: &Deps,
    caller: &Caller,
    m: &ModuleInfo,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    let ws = caller.workspace_id;
    let stopped = stopped(deps, ws, std::slice::from_ref(m)).await?;
    if !stopped.is_empty() {
        return Ok(false);
    }
    if !deps.own_code.rests(ws, &m.key, now).await? {
        return Ok(true);
    }
    let key = format!("rests:{}", m.key);
    if deps.own_code.due(ws, &key, now, Duration::hours(6)).await? {
        fault(deps, caller, &m.key, "", RESTS).await;
    }
    Ok(false)
}

/// Ends what a server that stopped had begun, or had not come to: the module is told, and what it
/// does not listen for is kept as a fault. It is not done again; whether to is the module's to say.
async fn end(deps: &Deps, ctx: &Ctx, caller: &Caller, w: &JeetaWrite, begun: bool) {
    let (code, message) = if begun {
        let why = "Jeeta stopped while this was under way; nobody knows whether it was done";
        (Undone::UNKNOWN, why)
    } else {
        (
            Undone::NOT_BEGUN,
            "Jeeta stopped before starting this; it was not done",
        )
    };
    let out = Err(Undone {
        code: code.into(),
        message: message.into(),
    });
    let told = match tell(deps, caller, w, out, WRITES).await {
        Ok(more) => {
            carry(deps, ctx, caller, more).await;
            Ok(())
        }
        Err(e) => Err(e),
    };
    if w.then.is_none() || told.is_err() {
        let why = format!("{message}{AT}{}", w.tool);
        fault(deps, caller, &w.module, &w.tool, &why).await;
    }
}

async fn fault(deps: &Deps, caller: &Caller, module: &str, what: &str, error: &str) {
    let kept = deps.own_code.fault(caller, module, what, error).await;
    if let Err(e) = kept {
        tracing::warn!(error = %e, "a fault of a business's own module was not kept");
    }
}

async fn alone(deps: &Deps, ctx: &Ctx, caller: &Caller, m: &ModuleInfo, what: Alone) {
    let name = match &what {
        Alone::Does(name) | Alone::On(name, _) => name.clone(),
    };
    let error = match deps.own_code.alone(caller, &m.key, what).await {
        Ok(ran) => {
            let done = carry(deps, ctx, caller, ran.writes).await;
            done.into_iter().find_map(|d| d.error)
        }
        // What the code itself did wrong is kept with the module already.
        Err(e) if matches!(e.code, ErrorCode::Internal | ErrorCode::UpstreamUnavailable) => {
            Some(e.message)
        }
        Err(_) => None,
    };
    if let Some(error) = error {
        fault(deps, caller, &m.key, &name, &error).await;
    }
}

/// Gives a module the records of the flow it acts on: whoever wrote them, along the lines the map
/// has. A topic a person gave the module as an input is acted on as its type.
async fn feed(
    deps: &Deps,
    ctx: &Ctx,
    caller: &Caller,
    m: &ModuleInfo,
    begun: Instant,
) -> Result<u64, AppError> {
    let kinds = m.takes();
    if kinds.is_empty() {
        return Ok(0);
    }
    let waiting = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        flow::waiting_of(repos.as_mut(), &m.key, &kinds, RECORDS).await?
    };
    let mut ran = 0;
    for (type_key, record) in waiting {
        // What it cannot take now waits for it.
        if begun.elapsed() >= TURN || !may_work(deps, caller, m, ctx.now).await? {
            break;
        }
        // Marked first: a record that breaks the module is not given to it for ever.
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let mark = mark(ctx, m, record.id, ReceiptOutcome::Used);
        repos.flow().insert_receipt(&mark).await?;
        repos.commit().await?;
        let what = Alone::On(type_key, json!(record));
        alone(deps, ctx, caller, m, what).await;
        ran += 1;
    }
    Ok(ran)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name here that is in no catalog row guards or opens nothing.
    #[test]
    fn every_name_here_is_a_use_case() {
        for id in CLOSED.iter().chain(ALONE) {
            let there = catalog::CATALOG
                .iter()
                .any(|c| c.id == *id || (id.ends_with('.') && c.id.starts_with(id)));
            assert!(there, "{id} is no use case");
        }
    }

    #[test]
    fn a_module_reaches_records_but_neither_money_nor_the_account() {
        assert_eq!(reach("jeeta_sales_orders_list"), Some(Reach::Read));
        assert_eq!(reach("jeeta_inbox_notes_add"), Some(Reach::Write));
        for pressed in [
            "jeeta_inbox_reply",
            "jeeta_inbox_community_set",
            "jeeta_inbox_consent_record",
            "jeeta_inbox_suppressions_remove",
            "jeeta_inbox_email_settings_set",
        ] {
            assert_eq!(reach(pressed), Some(Reach::Contact), "{pressed}");
        }
        for closed in [
            "jeeta_ads_plan_submit",
            "jeeta_inbox_people_erase",
            "jeeta_api_keys_create",
            "jeeta_connector_set_credentials",
            "jeeta_modules_install",
            "jeeta_code_propose",
            "jeeta_no_such_tool",
        ] {
            assert_eq!(reach(closed), None, "{closed}");
        }
    }
}

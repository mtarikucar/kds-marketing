//! A business's own modules: its agent writes them, Jeeta tries them on a copy of the business's
//! records, its owner says yes, and one step takes them back (ADR 0003).
//!
//! The code itself runs in a closed box ([`OwnCode`]) and changes nothing outside its own records.
//! What it wants done in Jeeta comes back from the run and is done here, as the caller, with the
//! tools the owner approved ([`carry`]). What it does with nobody there ([`turn`]) is done with
//! the permissions of those tools and no other, and never reaches a customer.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use jt_ledger::Actor;
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use super::modules::{self, Blueprint, InstallInput};
use super::{Deps, ledger_entry};
use crate::catalog::{self, Risk};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::flow::{FlowReceiptRow, FromProducers, ReceiptOutcome};
use crate::ports::own_code::{
    Alert, Alone, Caller, Change, Code, Fault, ModuleInfo, Moved, OwnCode, Person, Proposal, Ran,
    Reach, Screen, ScreenName, Source, Status, Then, Version,
};

/// How many things one press may set off in Jeeta, follow-ups included.
const WRITES: usize = 20;
/// Records given to one module in one turn.
const RECORDS: u32 = 10;
/// How often the modules do what they do by themselves, and how often their watches look.
const DO_EVERY: Duration = Duration::minutes(10);
const LOOK_EVERY: Duration = Duration::minutes(10);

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
    "flow.source_call",
    "flow.wire",
    "flow.runner_set",
    "modules.",
    "panel.",
    "roles.",
    "team.",
    "workspace.",
];

/// The use cases a customer hears of, or the public sees: a person must have pressed.
pub const CONTACT: &[&str] = &[
    "ads.",
    "calls.",
    "content.area_deliver",
    "design.send",
    "inbox.appointments.",
    "inbox.comment_rules.",
    "inbox.hand_to_agent",
    "inbox.public.",
    "inbox.quotes.",
    "inbox.reply",
    "inbox.send",
    "outreach.",
    "prospects.promote",
    "sales.order_open",
    "sales.order_thanks",
    "social.",
    "studio.adset_bind",
    "studio.approve",
    "studio.brake",
    "studio.piece_submit",
    "studio.posts_propose",
    "studio.project_publication",
    "studio.project_schedule",
];

/// What a module may do with `tool`; `None`: nothing.
pub fn reach(tool: &str) -> Option<Reach> {
    let case = catalog::by_mcp_tool(tool)?;
    let one_of = |ids: &[&str]| {
        ids.iter()
            .any(|id| case.id == *id || (id.ends_with('.') && case.id.starts_with(id)))
    };
    if one_of(CLOSED) {
        return None;
    }
    match case.risk {
        Risk::Read => Some(Reach::Read),
        Risk::Write if one_of(CONTACT) => Some(Reach::Contact),
        Risk::Write => Some(Reach::Write),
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

#[derive(Clone, Debug, Serialize)]
pub struct ListOut {
    pub modules: Vec<OwnModule>,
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
    pub waiting: Vec<ProposalOut>,
    pub decided: Vec<ProposalOut>,
    pub versions: Vec<Version>,
    /// What the modules could not do lately.
    pub faults: Vec<Fault>,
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
fn owner(ctx: &Ctx) -> Result<(), AppError> {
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
            format!("{name} adına ajan")
        } else {
            name
        },
        role: ctx.role_key.clone(),
        permissions: ctx.permissions.iter().map(Permission::key).collect(),
    };
    let (tools, who) = (Arc::clone(&deps.jeeta_tools), ctx.clone());
    Ok(Caller {
        workspace_id: ctx.workspace_id,
        now: ctx.now,
        person,
        ask: Arc::new(move |tool, args| {
            let (tools, who) = (Arc::clone(&tools), who.clone());
            Box::pin(async move {
                let read = tools.call(&who, &tool, args).await;
                read.map_err(|e| format!("{tool}: {}", e.message))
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
    let stands = |m: &ModuleInfo| installed.contains(m.place.as_ref().unwrap_or(&m.key));
    Ok(held.modules.into_iter().filter(stands).collect())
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
    let mut alerts = held.alerts;
    alerts.retain(|a| standing.iter().any(|m| m.key == a.module));
    Ok(ListOut {
        modules: standing.iter().map(|m| open_to(m, &person)).collect(),
        alerts: first_of_each(alerts),
        closed: held.closed,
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
    if proposal.is_some() {
        return ctx.require(Permission::CapabilitiesManage);
    }
    ctx.require(Permission::WorkspaceRead)?;
    let standing = standing(deps, ctx.workspace_id).await?;
    if standing.iter().any(|m| m.key == module) {
        Ok(())
    } else {
        Err(AppError::module_not_installed(module))
    }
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
    let caller = caller(deps, ctx).await?;
    let ran = deps
        .own_code
        .run(&caller, proposal, module, name, input)
        .await?;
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
    let (result, done) = carry(deps, ctx, &caller, ran).await?;
    Ok(RunOut {
        result,
        done,
        would: vec![],
    })
}

/// Does what a run asked of Jeeta. Its records are kept already: a refusal here is told to the
/// module's follow-up and to the caller, it does not take them back.
async fn carry(
    deps: &Deps,
    ctx: &Ctx,
    caller: &Caller,
    ran: Ran,
) -> Result<(Value, Vec<Done>), AppError> {
    let mut queue: VecDeque<_> = ran.writes.into();
    let mut done = Vec::new();
    if queue.is_empty() {
        return Ok((ran.result, done));
    }
    let approved = deps.own_code.held(ctx.workspace_id).await?.modules;
    let alone = matches!(ctx.actor, Actor::System { .. });
    while let Some(w) = queue.pop_front() {
        let named = approved
            .iter()
            .any(|m| m.key == w.module && m.uses.contains(&w.tool));
        let out = match reach(&w.tool) {
            _ if done.len() >= WRITES => Err(format!("Bir seferde en çok {WRITES} iş yapılabilir")),
            Some(Reach::Contact) if alone => Err(format!(
                "{} müşteriye ulaşır; bunu ancak bir insan basınca yapabilir",
                w.tool
            )),
            Some(Reach::Write | Reach::Contact) if named => deps
                .jeeta_tools
                .call(ctx, &w.tool, w.args.clone())
                .await
                .map_err(|e| e.message),
            _ => Err(format!("{} modülünün {} için izni yok", w.module, w.tool)),
        };
        done.push(Done {
            tool: Some(w.tool),
            ok: out.is_ok(),
            error: out.as_ref().err().cloned(),
        });
        let Some(then) = w.then else {
            continue;
        };
        match follow(deps, caller, &then, out).await {
            Ok(more) if done.len() < WRITES => queue.extend(more.writes),
            Ok(_) => {}
            Err(e) => done.push(Done {
                tool: None,
                ok: false,
                error: Some(e.message),
            }),
        }
    }
    Ok((ran.result, done))
}

async fn follow(
    deps: &Deps,
    caller: &Caller,
    then: &Then,
    out: Result<Value, String>,
) -> Result<Ran, AppError> {
    let input = then.told(out);
    deps.own_code.follow(caller, then, input).await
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
    let (waiting, decided) = history
        .proposals
        .into_iter()
        .map(told)
        .partition(|p| p.proposal.status == Status::Waiting);
    Ok(StateOut {
        may_decide: ctx.authority().is_owner,
        version: held.version,
        modules: held.modules,
        waiting,
        decided,
        versions: history.versions,
        faults: history.faults,
    })
}

fn told(proposal: Proposal) -> ProposalOut {
    let tools = proposal.report.reads.iter().chain(&proposal.report.writes);
    let touches = tools.map(|tool| Touch {
        tool: tool.clone(),
        module: super::flow::tool_module(tool),
        reach: reach(tool),
    });
    ProposalOut {
        touches: touches.collect(),
        proposal,
    }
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
    let caller = caller(deps, ctx).await?;
    let proposal = deps
        .own_code
        .propose(&caller, change, reason, replaces)
        .await?;
    if proposal.status == Status::Waiting {
        let what = json!({"proposal": proposal.id, "module": proposal.module});
        note(deps, ctx, "code.proposed", what).await?;
    }
    Ok(told(proposal))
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
    let caller = caller(deps, ctx).await?;
    let own = &deps.own_code;
    let mut proposal = if input.yes {
        let (proposal, moved) = own.accept(&caller, id).await?;
        if let Some(moved) = moved
            && let Err(e) = register(deps, ctx, &moved).await
        {
            own.withdraw(&caller, moved.n, id, &e.message).await?;
            return Err(e);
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
    let caller = caller(deps, ctx).await?;
    let moved = deps.own_code.undo(&caller, version).await?;
    register(deps, ctx, &moved).await?;
    note(deps, ctx, "code.undone", json!({ "version": version })).await?;
    state(deps, ctx).await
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
        let mut blueprint = row(&m.key).map_or_else(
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
    Ok(())
}

// ---- by itself ----

/// Jeeta itself, for what no person presses: it may do what the tools the owner approved need,
/// and nothing else.
fn itself(deps: &Deps, ws: WorkspaceId, now: OffsetDateTime, modules: &[ModuleInfo]) -> Ctx {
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

/// One turn of the clock for one workspace: new records go to the modules that act on them, and
/// every few minutes the modules do what they do by themselves and look out for what they watch.
/// Answers how many things ran; one that fails is kept with the module and stops no other.
pub async fn turn(deps: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let modules = standing(deps, ws).await?;
    if modules.is_empty() {
        return Ok(0);
    }
    let ctx = itself(deps, ws, now, &modules);
    let caller = caller(deps, &ctx).await?;
    let own: &dyn OwnCode = deps.own_code.as_ref();
    let mut ran = 0;
    for m in &modules {
        ran += feed(deps, &ctx, &caller, m).await?;
    }
    let does = modules.iter().any(|m| !m.does.is_empty());
    if does && own.due(ws, "did", now, DO_EVERY).await? {
        for m in &modules {
            for d in &m.does {
                let what = Alone::Does(d.name.clone());
                ran += alone(deps, &ctx, &caller, m, what).await?;
            }
        }
    }
    let watches = modules.iter().any(|m| !m.watch.is_empty());
    if watches && own.due(ws, "looked", now, LOOK_EVERY).await? {
        own.watch(&caller).await?;
        ran += 1;
    }
    Ok(ran)
}

async fn alone(
    deps: &Deps,
    ctx: &Ctx,
    caller: &Caller,
    m: &ModuleInfo,
    what: Alone,
) -> Result<u64, AppError> {
    let name = match &what {
        Alone::Does(name) | Alone::On(name, _) => name.clone(),
    };
    // Its failure is kept with the module, where the agent and the owner read it.
    if let Ok(ran) = deps.own_code.alone(caller, &m.key, what).await {
        let done = carry(deps, ctx, caller, ran).await?.1;
        if let Some(error) = done.into_iter().find_map(|d| d.error) {
            deps.own_code.fault(caller, &m.key, &name, &error).await?;
        }
    }
    Ok(1)
}

/// Gives a module the records of the flow it acts on, from the moment it came.
async fn feed(deps: &Deps, ctx: &Ctx, caller: &Caller, m: &ModuleInfo) -> Result<u64, AppError> {
    let kinds = m.takes();
    if kinds.is_empty() {
        return Ok(0);
    }
    let waiting = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let from = FromProducers::Any;
        repos.flow().inbox(&m.key, &kinds, from, RECORDS).await?
    };
    let own = &deps.own_code;
    let since = own.since(ctx.workspace_id, &m.key, ctx.now).await?;
    let mut ran = 0;
    for record in waiting {
        let old = record.created_at < since;
        // Marked first: a record that breaks the module is not given to it for ever.
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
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
        if !old {
            let what = Alone::On(record.kind.clone(), json!(record));
            ran += alone(deps, ctx, caller, m, what).await?;
        }
    }
    Ok(ran)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name here that is in no catalog row guards nothing.
    #[test]
    fn every_closed_and_every_contact_name_is_a_use_case() {
        for id in CLOSED.iter().chain(CONTACT) {
            // `panel.` comes with the tool that brings a person's yes.
            let there = catalog::CATALOG
                .iter()
                .any(|c| c.id == *id || (id.ends_with('.') && c.id.starts_with(id)));
            assert!(there || *id == "panel.", "{id} is no use case");
        }
    }

    #[test]
    fn a_module_reaches_records_but_neither_money_nor_the_account() {
        assert_eq!(reach("jeeta_sales_orders_list"), Some(Reach::Read));
        assert_eq!(reach("jeeta_inbox_notes_add"), Some(Reach::Write));
        assert_eq!(reach("jeeta_inbox_reply"), Some(Reach::Contact));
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

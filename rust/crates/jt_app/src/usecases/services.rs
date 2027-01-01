//! Services and jobs (spec #677, after ROS 2's services and actions): asking whoever does a job,
//! without knowing who that is, and getting the answer back.
//!
//! - A **service** is a name with two types of the catalog (`usecases::topics`): what is asked and
//!   what is answered ([`ServiceDef`], kept in the module registry). It belongs to no module.
//! - Its **provider** is whoever answers it now: an installed module (whoever works it), an agent
//!   with no module, or a connected tool Jeeta calls itself (`usecases::outside`'s names). It can
//!   be changed at any time; whoever asks neither names it nor notices. What nobody took yet goes
//!   to the next one.
//! - A **call** is one question ([`ServiceCallRow`]). With no provider it is refused
//!   (`no_provider`); not answered within the service's time it reads `timed_out`, and a late
//!   answer is refused. An open call always ends; one whose provider is gone meanwhile reads
//!   with no provider until somebody takes its place.
//! - A **long** service is a job: each sign of progress gives it its time again, and it can be
//!   called off. A call somebody took is `cancelling` until they say they stopped or its time
//!   ends.
//! - [`jobs`] lists the calls together with the workspace's other long jobs (research tasks,
//!   material productions) in one shape, and [`job_cancel`] calls any of them off. While the
//!   agent that worked on one has not let go of it, its calls to connected sources and its asks
//!   are refused (`not_called_off`): what they would spend is not wanted any more.

use crate::usecases::social;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use jt_capability::StoredStatus;
use jt_ledger::Actor;
use jt_prospects::{ResearchTask, ResearchTaskId, TaskKind, TaskStatus};
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use tracing::Instrument;
use url::Url;
use uuid::Uuid;

use super::flow_run::{self, CALL_BOUND};
use super::modules::{self, Registry};
use super::outside::{self, Who};
use super::{Deps, flow, formats, ledger_entry, research, topics};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::material_productions::{MaterialProduction, ProductionStatus};
use crate::ports::services::{CallQuery, CallState, MAX_CALL_PAGE, ServiceCallRow};
use crate::ports::shop::{ShopCall, ShopClient, ShopError};
use crate::ports::{CapabilityFilter, TenantRepos};
use crate::usecases::materials::library::productions;

/// How long a call waits for its answer unless the service says otherwise.
pub const DEFAULT_TIMEOUT_S: u32 = 900;
/// The least and the most a service may say.
pub const TIMEOUT_S: std::ops::RangeInclusive<u32> = 10..=604_800;
/// The most an ask stays on the line for the answer.
pub const MAX_WAIT_S: u32 = 25;
/// Why a call to a connected tool ended without an answer, as its note says it: it could not be
/// reached, it is not connected any more, it refused, it reported an error without a word, its
/// answer does not fit the service's type, or no answer is known (it is not asked again).
pub const TOOL_ENDS: [&str; 6] = [
    "tool_unreachable",
    "tool_disconnected",
    "tool_refused",
    "tool_error",
    "tool_answer_unfit",
    "tool_no_answer",
];
/// The start of a person's name as an asker or a worker.
const USER: &str = "user-";

/// A service of the workspace, as its registry keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceDef {
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The type of what is asked.
    pub request: String,
    /// The type of the answer.
    pub response: String,
    /// A job: it reports progress and each report gives it its time again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub long: bool,
    pub timeout_s: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
}

/// Who answers a service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    /// A module's id or an outside node's (`usecases::outside`).
    pub node: String,
    /// The tool to call, when it is a connected tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
}

/// A service as the map shows it.
#[derive(Clone, Debug, Serialize)]
pub struct ServiceOut {
    #[serde(flatten)]
    pub service: ServiceDef,
    /// The provider's name; `null` when nobody answers the service now.
    pub provider_name: Option<String>,
    /// Who asked it in the last seven days, people aside.
    pub askers: Vec<String>,
    /// How many of its calls are open.
    pub open: u64,
}

/// Where a job stands, whatever it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Asked,
    Accepted,
    Cancelling,
    Done,
    Refused,
    Failed,
    Cancelled,
    /// Nobody answered in time.
    TimedOut,
}

impl JobState {
    pub(crate) fn open(self) -> bool {
        matches!(
            self,
            JobState::Asked | JobState::Accepted | JobState::Cancelling
        )
    }
}

impl From<CallState> for JobState {
    fn from(s: CallState) -> Self {
        match s {
            CallState::Asked => JobState::Asked,
            CallState::Accepted => JobState::Accepted,
            CallState::Cancelling => JobState::Cancelling,
            CallState::Done => JobState::Done,
            CallState::Refused => JobState::Refused,
            CallState::Failed => JobState::Failed,
            CallState::Cancelled => JobState::Cancelled,
        }
    }
}

/// What kind of job it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobSource {
    /// A call of a service.
    Service,
    /// A research task (`usecases::research`).
    Research,
    /// A material production (`usecases::materials::library::productions`).
    Production,
}

/// A job in the one shape every long job is shown in.
#[derive(Clone, Debug, Serialize)]
pub struct JobOut {
    pub id: Uuid,
    pub source: JobSource,
    /// The service's key; `null` for the others.
    pub service: Option<String>,
    pub title: String,
    pub state: JobState,
    /// 0 to 100; `null` when the job does not say.
    pub progress: Option<u8>,
    /// What whoever does it said, or why it ended: for a connected tool one of [`TOOL_ENDS`] or
    /// the tool's own words.
    pub note: String,
    pub asker: Option<String>,
    /// Who does it; `null` while nobody is there to.
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<Value>,
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub can_cancel: bool,
}

/// Where `row` stands at `now`: an open call past its time is over.
fn state_at(row: &ServiceCallRow, now: OffsetDateTime) -> JobState {
    match row.state {
        CallState::Cancelling if row.expires_at <= now => JobState::Cancelled,
        s if s.open() && row.expires_at <= now => JobState::TimedOut,
        s => s.into(),
    }
}

fn job_of(r: &Registry, row: ServiceCallRow, now: OffsetDateTime) -> JobOut {
    let state = state_at(&row, now);
    let title = r
        .services
        .iter()
        .find(|s| s.key == row.service && !s.label.is_empty())
        .map_or_else(|| row.service.clone(), |s| s.label.clone());
    JobOut {
        id: row.id,
        source: JobSource::Service,
        title,
        state,
        progress: Some(row.progress),
        note: row.note,
        asker: Some(row.asker),
        provider: row.provider,
        request: Some(row.request),
        response: row.response,
        asked_at: row.asked_at,
        updated_at: row.updated_at,
        expires_at: Some(row.expires_at),
        can_cancel: matches!(state, JobState::Asked | JobState::Accepted),
        service: Some(row.service),
    }
}

/// `job`, with no provider when it still waits for one that is not `there` any more.
fn seen(mut job: JobOut, there: &[(String, String)]) -> JobOut {
    if job.state == JobState::Asked
        && let Some(p) = &job.provider
        && !there.iter().any(|(id, _)| id == p)
    {
        job.provider = None;
    }
    job
}

fn refused(field: &str, reason: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field": field, "reason": reason}))
}

fn conflict(reason: &str, message: &str) -> AppError {
    AppError::conflict_with(message, json!({ "reason": reason }))
}

/// `CONFLICT`: the job ended before this came.
pub(crate) fn over(reason: &str) -> AppError {
    AppError::conflict_with(
        "this job is over: nothing changes it any more; ask again if it is still wanted",
        json!({ "reason": reason }),
    )
}

fn said(field: &str, v: Option<String>, max: usize) -> Result<Option<String>, AppError> {
    let v = v.map(|v| v.trim().to_owned());
    if v.as_deref()
        .is_some_and(|v| v.chars().count() > max || v.chars().any(|c| c.is_control() && c != '\n'))
    {
        return Err(refused(field, "bounds", "too long"));
    }
    Ok(v)
}

/// The caller as an asker or a worker: an agent's own node, else the person.
async fn caller(repos: &mut dyn TenantRepos, ctx: &Ctx) -> Result<String, AppError> {
    if let Some(node) = outside::own(repos, ctx).await? {
        return Ok(node);
    }
    match &ctx.actor {
        Actor::Human { user_id } | Actor::Agent { user_id, .. } => {
            Ok(format!("{USER}{}", user_id.as_uuid()))
        }
        Actor::System { .. } => Err(AppError::forbidden("a service is asked by somebody")),
    }
}

fn find<'a>(r: &'a Registry, key: &str) -> Result<&'a ServiceDef, AppError> {
    r.services
        .iter()
        .find(|s| s.key == key)
        .ok_or_else(|| AppError::not_found_with("no such service", json!({"service": key})))
}

/// The names of the nodes that may answer now: the installed modules, the agents whose key is
/// active and the connected tools.
async fn standing(
    repos: &mut dyn TenantRepos,
    r: &Registry,
) -> Result<Vec<(String, String)>, AppError> {
    let mut out: Vec<(String, String)> = r
        .modules
        .iter()
        .filter(|m| m.installed)
        .map(|m| (m.blueprint.id.clone(), m.blueprint.name.clone()))
        .collect();
    let named = r.services.iter().filter_map(|s| s.provider.as_ref());
    if named.clone().any(|p| outside::who(&p.node).is_some()) {
        let keys = repos.api_keys().list().await?;
        out.extend(
            keys.into_iter()
                .filter(|k| k.status == crate::ports::ApiKeyStatus::Active)
                .map(|k| (Who::Agent(k.id).node(), k.name)),
        );
        let tools = repos
            .capabilities()
            .list(CapabilityFilter::default())
            .await?;
        out.extend(
            tools
                .into_iter()
                .filter(|c| c.status == StoredStatus::Verified)
                .map(|c| (Who::Source(c.id).node(), c.name)),
        );
    }
    Ok(out)
}

/// The workspace's services with who answers and who asks them, for the map.
pub(crate) async fn listed(
    repos: &mut dyn TenantRepos,
    r: &Registry,
    now: OffsetDateTime,
) -> Result<Vec<ServiceOut>, AppError> {
    if r.services.is_empty() {
        return Ok(Vec::new());
    }
    let there = standing(repos, r).await?;
    let asked = repos
        .services()
        .asked_counts(now - Duration::days(flow::MOVED_DAYS))
        .await?;
    let open = repos
        .services()
        .list_calls(&CallQuery {
            open_at: Some(now),
            limit: MAX_CALL_PAGE,
            ..CallQuery::default()
        })
        .await?;
    Ok(r.services
        .iter()
        .map(|s| ServiceOut {
            provider_name: s
                .provider
                .as_ref()
                .and_then(|p| there.iter().find(|(id, _)| *id == p.node))
                .map(|(_, name)| name.clone()),
            askers: asked
                .iter()
                .filter(|c| c.service == s.key && !c.asker.starts_with(USER))
                .map(|c| c.asker.clone())
                .collect(),
            open: open.iter().filter(|c| c.service == s.key).count() as u64,
            service: s.clone(),
        })
        .collect())
}

async fn one(repos: &mut dyn TenantRepos, ctx: &Ctx, key: &str) -> Result<ServiceOut, AppError> {
    let r = modules::load(repos).await?;
    listed(repos, &r, ctx.now)
        .await?
        .into_iter()
        .find(|s| s.service.key == key)
        .ok_or_else(|| AppError::not_found("no such service"))
}

/// `flow.service_save`: opens a service, changes its words and its time, or takes it away.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceInput {
    /// The service's name (`^[a-z][a-z_]{1,31}$`).
    pub service: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// The type of what is asked, and of the answer: needed for a new service, kept after.
    #[serde(default)]
    pub request: Option<String>,
    #[serde(default)]
    pub response: Option<String>,
    #[serde(default)]
    pub long: Option<bool>,
    /// How long a call waits for its answer, a long one for its next sign of progress.
    #[serde(default)]
    pub timeout_s: Option<u32>,
    /// Takes the service away.
    #[serde(default)]
    pub remove: bool,
}

/// Saves a service; answers it, or `None` once it is taken away. Needs `capabilities.manage`.
pub async fn service_save(
    deps: &Deps,
    ctx: &Ctx,
    input: ServiceInput,
) -> Result<Option<ServiceOut>, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let key = input.service.trim().to_owned();
    if !flow::kind_ok(&key) {
        return Err(refused(
            "service",
            "bad_name",
            "2 to 32 lowercase letters and _, starting with a letter",
        ));
    }
    let label = said("label", input.label, 60)?;
    let description = said("description", input.description, 500)?;
    if input.timeout_s.is_some_and(|t| !TIMEOUT_S.contains(&t)) {
        return Err(refused(
            "timeout_s",
            "bounds",
            "10 seconds to 7 days (604800)",
        ));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let at = r.services.iter().position(|s| s.key == key);
    if input.remove {
        let Some(at) = at else {
            return Err(AppError::not_found("no such service"));
        };
        let open = repos
            .services()
            .list_calls(&CallQuery {
                service: Some(key.clone()),
                open_at: Some(ctx.now),
                limit: 1,
                ..CallQuery::default()
            })
            .await?;
        if !open.is_empty() {
            return Err(conflict(
                "open_calls",
                "calls of this service are open: wait for them or call them off first",
            ));
        }
        r.services.remove(at);
        modules::save(repos.as_mut(), ctx, &r, "flow.service_removed", &key).await?;
        repos.commit().await?;
        return Ok(None);
    }
    for (field, named) in [("request", &input.request), ("response", &input.response)] {
        let Some(t) = named else { continue };
        if formats::of(&r, t).is_none() || topics::type_of(&r, t) != t {
            return Err(refused(
                field,
                "unknown_type",
                "no such type with fields: define it first (flow.topic_save)",
            ));
        }
        let now = at.map(|i| &r.services[i]).map(|s| match field {
            "request" => &s.request,
            _ => &s.response,
        });
        if now.is_some_and(|now| now != t) {
            return Err(AppError::conflict_with(
                "a service keeps its types: open another one",
                json!({"field": field, "reason": "service_type", "type": now}),
            ));
        }
    }
    match at {
        Some(i) => {
            let s = &mut r.services[i];
            s.label = label.unwrap_or(std::mem::take(&mut s.label));
            s.description = description.unwrap_or(std::mem::take(&mut s.description));
            s.long = input.long.unwrap_or(s.long);
            s.timeout_s = input.timeout_s.unwrap_or(s.timeout_s);
        }
        None => {
            let (Some(request), Some(response)) = (input.request, input.response) else {
                return Err(refused(
                    "request",
                    "required",
                    "a new service needs the types of its request and its response",
                ));
            };
            if r.services.len() >= topics::MAX_DEFINED {
                return Err(refused("service", "too_many", "too many services"));
            }
            r.services.push(ServiceDef {
                key: key.clone(),
                label: label.unwrap_or_default(),
                description: description.unwrap_or_default(),
                request,
                response,
                long: input.long.unwrap_or(false),
                timeout_s: input.timeout_s.unwrap_or(DEFAULT_TIMEOUT_S),
                provider: None,
            });
        }
    }
    modules::save(repos.as_mut(), ctx, &r, "flow.service_saved", &key).await?;
    let out = one(repos.as_mut(), ctx, &key).await?;
    repos.commit().await?;
    Ok(Some(out))
}

/// `flow.service_provide`: who answers a service.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvideInput {
    pub service: String,
    /// A module's id, `agent-<key id>` or `src-<capability id>`; empty: the calling agent.
    #[serde(default)]
    pub provider: String,
    /// The tool to call with what is asked, when the provider is a connected tool.
    #[serde(default)]
    pub tool: Option<String>,
    /// `false` lets the service go: nobody answers it.
    pub connected: bool,
}

/// Puts `input.provider` in the service's place, whoever stood there, or takes it off. An agent
/// takes a free place for itself and leaves its own; the rest needs `capabilities.manage`, and a
/// connected tool a person (it decides what leaves the workspace).
pub async fn service_provide(
    deps: &Deps,
    ctx: &Ctx,
    input: ProvideInput,
) -> Result<ServiceOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let node = outside::named(repos.as_mut(), ctx, input.provider.trim().to_owned()).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let key = input.service.trim().to_owned();
    let now = find(&r, &key)?.provider.clone();
    let there = standing_with(repos.as_mut(), &r, &node).await?;
    let held = now
        .as_ref()
        .is_some_and(|p| p.node != node && there.contains(&p.node));
    let itself = outside::own(repos.as_mut(), ctx).await?.as_deref() == Some(node.as_str());
    if itself && !held {
        ctx.require(Permission::FlowWork)?;
    } else {
        ctx.require(Permission::CapabilitiesManage)?;
    }
    let next = if input.connected {
        if !there.contains(&node) {
            return Err(AppError::not_found_with(
                "nobody by this name can answer: an installed module, an agent with an active \
                 key or a verified connection",
                json!({"field": "provider"}),
            ));
        }
        let source = matches!(outside::who(&node), Some(Who::Source(_)));
        if source && !matches!(ctx.actor, Actor::Human { .. }) {
            return Err(AppError {
                code: ErrorCode::Forbidden,
                message: "a person decides what a connected tool is sent: ask them, then pass \
                          their answer on (panel_do, step flow.service_provide)"
                    .into(),
                details: json!({ "reason": "human_required" }),
            });
        }
        let tool = input.tool.map(|t| t.trim().to_owned());
        if source != tool.as_deref().is_some_and(flow_run::tool_name_ok) {
            return Err(refused(
                "tool",
                "tool",
                "a connected tool needs the name of the tool to call, the others none",
            ));
        }
        Some(Provider { node, tool })
    } else {
        if now.as_ref().is_none_or(|p| p.node != node) {
            return Err(conflict(
                "not_provider",
                "somebody else answers this service: name them to let it go, or read who it is \
                 in flow.graph",
            ));
        }
        None
    };
    if next != now {
        repos
            .services()
            .hand_over(&key, next.as_ref().map(|p| p.node.as_str()))
            .await?;
        if let Some(s) = r.services.iter_mut().find(|s| s.key == key) {
            s.provider = next;
        }
        modules::save(repos.as_mut(), ctx, &r, "flow.service_provided", &key).await?;
    }
    let out = one(repos.as_mut(), ctx, &key).await?;
    repos.commit().await?;
    Ok(out)
}

/// The ids of [`standing`], `node`'s among them whatever the services name.
async fn standing_with(
    repos: &mut dyn TenantRepos,
    r: &Registry,
    node: &str,
) -> Result<Vec<String>, AppError> {
    let mut there: Vec<String> = standing(repos, r)
        .await?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let stands = match outside::who(node) {
        Some(Who::Agent(id)) => repos
            .api_keys()
            .find(id)
            .await?
            .is_some_and(|k| k.status == crate::ports::ApiKeyStatus::Active),
        Some(Who::Source(id)) => repos.capabilities().find(id).await?.is_some_and(|c| {
            c.status == StoredStatus::Verified && c.kind_key == flow_run::TOOL_KIND
        }),
        None => false,
    };
    if outside::who(node).is_some() {
        there.retain(|id| id != node);
        if stands {
            there.push(node.to_owned());
        }
    }
    Ok(there)
}

/// `flow.service_ask`: one question.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskInput {
    pub service: String,
    /// What is asked, an object of the service's request type.
    #[serde(default = "empty")]
    pub request: Value,
    /// The same key asks once and answers the same call.
    pub request_key: String,
    /// Asks as this module, for one the caller works; left out: as the caller.
    #[serde(default)]
    pub module_id: Option<String>,
    /// How long to stay on the line for the answer, 0 to 25; left out: 20, for a long job 0.
    #[serde(default)]
    pub wait_s: Option<u32>,
}

fn empty() -> Value {
    json!({})
}

/// Whether `data` fits type `type_key`; the refusal names what does not.
fn fits(r: &Registry, type_key: &str, field: &str, data: &Value) -> Result<(), AppError> {
    let size = serde_json::to_string(data).map_or(usize::MAX, |s| s.len());
    if !data.is_object() || size > crate::ports::flow::MAX_FLOW_DATA_BYTES {
        return Err(refused(field, "bounds", "an object of at most 32 KiB"));
    }
    let fields = formats::of(r, type_key).unwrap_or_default();
    let wrong = formats::check(&fields, data);
    if wrong.is_empty() {
        return Ok(());
    }
    Err(AppError::validation(
        "it does not fit the service's type",
        json!({"field": field, "reason": "type", "type": type_key, "wrong": wrong, "format": fields}),
    ))
}

/// Asks `input.service` and waits for the answer a while. Needs `flow.work`; `CONFLICT`
/// `no_provider` when nobody answers the service. What comes back is the call as it stands: read
/// it again with [`jobs`] while it is open.
pub async fn service_ask(deps: &Deps, ctx: &Ctx, input: AskInput) -> Result<JobOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let request_key = input.request_key.trim().to_owned();
    if !(1..=200).contains(&request_key.chars().count()) {
        return Err(refused("request_key", "bounds", "1 to 200 characters"));
    }
    if input.wait_s.is_some_and(|w| w > MAX_WAIT_S) {
        return Err(refused("wait_s", "bounds", "0 to 25 seconds"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    // Whoever changes the provider or takes the service away waits, so no call is left behind.
    repos.workspace().lock().await?;
    let r = modules::load(repos.as_mut()).await?;
    let def = find(&r, input.service.trim())?.clone();
    let asker = match input.module_id.as_deref() {
        Some(id) => {
            let m = flow::installed(&r, id)?;
            flow::assigned(repos.as_mut(), &m, ctx).await?;
            id.to_owned()
        }
        None => caller(repos.as_mut(), ctx).await?,
    };
    fits(&r, &def.request, "request", &input.request)?;
    let wait_s = input.wait_s.unwrap_or(if def.long { 0 } else { 20 });
    if let Some(old) = repos.services().find_asked(&asker, &request_key).await? {
        if old.service != def.key || old.request != input.request {
            return Err(AppError::conflict("request key payload mismatch"));
        }
        drop(repos);
        return settled(deps, ctx, old.id, wait_s).await;
    }
    not_called_off(repos.as_mut(), ctx).await?;
    let there = standing(repos.as_mut(), &r).await?;
    let Some(provider) = def
        .provider
        .clone()
        .filter(|p| there.iter().any(|(id, _)| *id == p.node))
    else {
        return Err(AppError::conflict_with(
            "nobody answers this service now: name who does (flow.service_provide), then ask \
             again with the same key",
            json!({"reason": "no_provider", "service": def.key}),
        ));
    };
    let row = ServiceCallRow {
        id: social::planner::stable_id(
            ctx.workspace_id,
            &format!("flow.service:{asker}:{request_key}"),
        ),
        service: def.key.clone(),
        asker,
        provider: Some(provider.node.clone()),
        worker: None,
        request: input.request,
        request_key,
        state: CallState::Asked,
        progress: 0,
        note: String::new(),
        response: None,
        asked_by: ctx.actor.clone(),
        asked_at: ctx.now,
        updated_at: ctx.now,
        expires_at: ctx.now + Duration::seconds(i64::from(def.timeout_s)),
    };
    repos.services().insert_call(&row).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "flow.service_asked",
            "service_call",
            row.id,
            json!({"service": row.service, "asker": row.asker, "provider": row.provider}),
        )?)
        .await?;
    repos.commit().await?;
    if provider.tool.is_none() {
        return settled(deps, ctx, row.id, wait_s).await;
    }
    // The tool is asked on, however long the asker stays on the line.
    let (own, ws, id) = (deps.clone(), ctx.workspace_id, row.id);
    let answer = tokio::spawn(crate::work::beside(
        async move {
            if let Err(e) = answer_by_tool(&own, ws, id).await {
                tracing::warn!(code = e.code.as_str(), "a service call was not answered");
            }
        }
        .instrument(tracing::Span::current()),
    ));
    let on_the_line = StdDuration::from_secs(u64::from(wait_s));
    let _ = tokio::time::timeout(on_the_line, answer).await;
    settled(deps, ctx, row.id, 0).await
}

/// Call `id` once it is over, or as it stands after `wait_s` seconds. No transaction is held
/// while it waits.
async fn settled(deps: &Deps, ctx: &Ctx, id: Uuid, wait_s: u32) -> Result<JobOut, AppError> {
    let mut left = wait_s;
    loop {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let r = modules::load(repos.as_mut()).await?;
        let row = repos
            .services()
            .find_call(id)
            .await?
            .ok_or_else(|| AppError::not_found("no such call"))?;
        let there = standing(repos.as_mut(), &r).await?;
        drop(repos);
        let job = seen(job_of(&r, row, deps.clock.now()), &there);
        if left == 0 || !job.state.open() {
            return Ok(job);
        }
        left -= 1;
        tokio::time::sleep(StdDuration::from_secs(1)).await;
    }
}

/// Holds call `id` for a tool Jeeta calls: `None` when somebody took it, it is over or its
/// provider is no tool.
async fn take(
    deps: &Deps,
    ws: WorkspaceId,
    id: Uuid,
) -> Result<Option<(ServiceCallRow, Provider, Registry)>, AppError> {
    let now = deps.clock.now();
    let mut repos = deps.uow.tenant(ws).await?;
    let r = modules::load(repos.as_mut()).await?;
    let Some(mut row) = repos.services().lock_call(id).await? else {
        return Ok(None);
    };
    let provider = r
        .services
        .iter()
        .find(|s| s.key == row.service)
        .and_then(|s| s.provider.clone())
        .filter(|p| p.tool.is_some() && Some(&p.node) == row.provider.as_ref());
    let Some(provider) = provider else {
        return Ok(None);
    };
    if state_at(&row, now) != JobState::Asked {
        return Ok(None);
    }
    row.state = CallState::Accepted;
    row.worker = Some(provider.node.clone());
    row.updated_at = now;
    repos.services().save_call(&row).await?;
    repos.commit().await?;
    Ok(Some((row, provider, r)))
}

/// Answers call `id` with the connected tool that provides its service, once: the request is the
/// tool's arguments, its structured content the answer. Whatever goes wrong ends the call.
async fn answer_by_tool(deps: &Deps, ws: WorkspaceId, id: Uuid) -> Result<(), AppError> {
    let Some((row, provider, r)) = take(deps, ws, id).await? else {
        return Ok(());
    };
    let (state, note, response) = match ask_tool(deps, ws, &row, &provider, &r).await {
        Ok(answer) => (CallState::Done, String::new(), Some(answer)),
        Err(End::Refused) => (CallState::Refused, "tool_refused".to_owned(), None),
        Err(End::Failed(why)) => (CallState::Failed, why, None),
    };
    let ctx = flow::system_ctx(ws, deps.clock.now(), "service_tool");
    let mut repos = deps.uow.tenant(ws).await?;
    let Some(mut row) = repos.services().lock_call(id).await? else {
        return Ok(());
    };
    match state_at(&row, ctx.now) {
        JobState::Accepted => {
            row.state = state;
            row.response = response;
            row.note = note.chars().take(500).collect();
            if state == CallState::Done {
                row.progress = 100;
            }
        }
        // Called off meanwhile: the tool is done with it, whatever it said.
        JobState::Cancelling => row.state = CallState::Cancelled,
        // Its time ended first: a late answer is no answer, whoever gives it.
        _ => return Ok(()),
    }
    row.updated_at = ctx.now;
    move_on(repos.as_mut(), &ctx, &row).await?;
    repos.commit().await
}

/// Why a tool gave no answer: it would not, or it could not, with the note ([`TOOL_ENDS`] or its
/// own words).
enum End {
    Refused,
    Failed(String),
}

impl From<&str> for End {
    fn from(why: &str) -> Self {
        End::Failed(why.to_owned())
    }
}

async fn ask_tool(
    deps: &Deps,
    ws: WorkspaceId,
    row: &ServiceCallRow,
    provider: &Provider,
    r: &Registry,
) -> Result<Value, End> {
    let failed = |e: AppError| {
        tracing::warn!(code = e.code.as_str(), "a service's tool was not reached");
        End::from("tool_unreachable")
    };
    let (client, endpoint, sealed) = reach(deps, ws, provider).await.map_err(failed)??;
    let credential = super::connector::open_credential(deps, ws, &sealed).map_err(failed)?;
    let call = ShopCall {
        tool: provider.tool.clone().unwrap_or_default(),
        arguments: row.request.clone(),
    };
    let answered = tokio::time::timeout(
        CALL_BOUND,
        client.call_tool(ws, &endpoint, &credential, &call),
    )
    .await;
    drop(credential);
    let result = match answered {
        Ok(Ok(result)) => result,
        Ok(Err(ShopError::Auth | ShopError::Unavailable)) => return Err("tool_unreachable".into()),
        Ok(Err(ShopError::Rejected { .. })) => return Err(End::Refused),
        Ok(Err(ShopError::Unknown | ShopError::Malformed)) | Err(_) => {
            return Err("tool_no_answer".into());
        }
    };
    let a = flow_run::read_answer(&result);
    if a.error {
        let word = a.text.trim();
        return Err(if word.is_empty() { "tool_error" } else { word }.into());
    }
    find(r, &row.service)
        .and_then(|s| fits(r, &s.response, "response", &a.data))
        .map_err(|_| End::from("tool_answer_unfit"))?;
    Ok(a.data)
}

type Line = (Arc<dyn ShopClient>, Url, Vec<u8>);

/// The way to the tool behind `provider`, or why there is none.
async fn reach(
    deps: &Deps,
    ws: WorkspaceId,
    provider: &Provider,
) -> Result<Result<Line, End>, AppError> {
    let (Some(client), Some(Who::Source(id))) =
        (deps.connectors.tools(), outside::who(&provider.node))
    else {
        return Ok(Err("tool_unreachable".into()));
    };
    let mut repos = deps.uow.tenant(ws).await?;
    let endpoint = repos
        .capabilities()
        .find(id)
        .await?
        .filter(|c| c.status == StoredStatus::Verified)
        .and_then(|c| Url::parse(c.connector_public["endpoint"].as_str()?).ok());
    let sealed = repos.capabilities().read_sealed(id).await?;
    drop(repos);
    let (Some(endpoint), Some(sealed)) = (endpoint, sealed) else {
        return Ok(Err("tool_disconnected".into()));
    };
    super::connector::refresh_tenant_hosts(deps, ws).await?;
    Ok(Ok((client, endpoint, sealed)))
}

/// Answers the calls that wait for a connected tool: those handed over to one after they were
/// asked. The flow job's (`usecases::flow_run`).
pub(crate) async fn run_waiting(deps: &Deps, ws: WorkspaceId) -> Result<(), AppError> {
    let mut repos = deps.uow.tenant(ws).await?;
    let r = modules::load(repos.as_mut()).await?;
    let mut ids = Vec::new();
    for s in &r.services {
        let Some(p) = s.provider.as_ref().filter(|p| p.tool.is_some()) else {
            continue;
        };
        let open = repos
            .services()
            .list_calls(&CallQuery {
                service: Some(s.key.clone()),
                provider: Some(p.node.clone()),
                open_at: Some(deps.clock.now()),
                limit: MAX_CALL_PAGE,
                ..CallQuery::default()
            })
            .await?;
        ids.extend(
            open.into_iter()
                .filter(|c| c.state == CallState::Asked)
                .take(flow_run::MAX_PER_RUN as usize)
                .map(|c| c.id),
        );
    }
    drop(repos);
    for id in ids {
        // One that fails does not hold up the others: the next run tries it again.
        if let Err(e) = answer_by_tool(deps, ws, id).await {
            tracing::warn!(code = e.code.as_str(), "a service call was not answered");
        }
    }
    Ok(())
}

/// Stores a call that moved on and writes it down.
async fn move_on(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    row: &ServiceCallRow,
) -> Result<(), AppError> {
    repos.services().save_call(row).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "flow.service_moved",
            "service_call",
            row.id,
            json!({"service": row.service, "state": row.state.key(), "progress": row.progress}),
        )?)
        .await?;
    Ok(())
}

/// What a provider says of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    /// It works on it.
    Accepted,
    /// How far it is.
    Progress,
    /// The answer.
    Done,
    /// It will not do it.
    Refused,
    /// It could not.
    Failed,
    /// It stopped, as the asker wanted.
    Stopped,
}

/// `flow.service_answer`: a provider's word on a call.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerInput {
    pub call_id: Uuid,
    pub said: Said,
    /// 0 to 100, with `progress`.
    #[serde(default)]
    pub progress: Option<u8>,
    /// Why, for a refusal or a failure; what is going on, for the rest.
    #[serde(default)]
    pub note: Option<String>,
    /// With `done`: an object of the service's response type.
    #[serde(default)]
    pub response: Option<Value>,
}

/// Moves a call on for whoever provides its service. Needs `flow.work` and the provider's place;
/// once somebody took a call only they go on with it (`taken`). A call that is over is `CONFLICT`
/// (`closed`, `timed_out`). While the asker wants it stopped, progress is answered with state
/// `cancelling` and moves nothing: say `stopped`.
pub async fn service_answer(
    deps: &Deps,
    ctx: &Ctx,
    input: AnswerInput,
) -> Result<JobOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let note = said("note", input.note, 500)?;
    if input.progress.is_some_and(|p| p > 100) {
        return Err(refused("progress", "bounds", "0 to 100"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = modules::load(repos.as_mut()).await?;
    let mut row = repos
        .services()
        .lock_call(input.call_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    let me = caller(repos.as_mut(), ctx).await?;
    may_answer(repos.as_mut(), ctx, &r, &row, &me).await?;
    let state = state_at(&row, ctx.now);
    if !state.open() {
        return Err(over(if state == JobState::TimedOut {
            "timed_out"
        } else {
            "closed"
        }));
    }
    let calling_off = state == JobState::Cancelling;
    match input.said {
        Said::Accepted | Said::Progress if calling_off => {
            drop(repos);
            return Ok(job_of(&r, row, ctx.now));
        }
        Said::Accepted | Said::Progress => {
            row.state = CallState::Accepted;
            row.progress = input.progress.unwrap_or(row.progress);
            if let Some(s) = r.services.iter().find(|s| s.key == row.service)
                && s.long
            {
                row.expires_at = ctx.now + Duration::seconds(i64::from(s.timeout_s));
            }
        }
        Said::Stopped if !calling_off => {
            return Err(refused(
                "said",
                "not_called_off",
                "nobody called this off: say done, refused or failed",
            ));
        }
        // It ended before it could stop: called off all the same.
        _ if calling_off => row.state = CallState::Cancelled,
        Said::Done => {
            let response = input.response.unwrap_or_else(empty);
            let def = find(&r, &row.service)?;
            fits(&r, &def.response, "response", &response)?;
            row.response = Some(response);
            row.state = CallState::Done;
            row.progress = 100;
        }
        Said::Refused | Said::Failed | Said::Stopped => {
            if note.as_deref().is_none_or(str::is_empty) {
                return Err(refused("note", "required", "say why"));
            }
            row.state = if input.said == Said::Refused {
                CallState::Refused
            } else {
                CallState::Failed
            };
        }
    }
    row.worker = Some(me);
    row.note = note.unwrap_or(row.note);
    row.updated_at = ctx.now;
    move_on(repos.as_mut(), ctx, &row).await?;
    repos.commit().await?;
    Ok(job_of(&r, row, ctx.now))
}

/// Refuses a caller that does not stand in the call's provider's place, or comes after another.
async fn may_answer(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    r: &Registry,
    row: &ServiceCallRow,
    me: &str,
) -> Result<(), AppError> {
    let taken = row.worker.as_deref().is_some_and(|w| w != me);
    if taken {
        return Err(conflict(
            "taken",
            "somebody else works on this call: take another one (flow.jobs, view for_me)",
        ));
    }
    // Whoever took it goes on, though the service has another provider by now.
    if row.worker.is_some() {
        return Ok(());
    }
    let not_yours = || {
        AppError::forbidden_with(
            "this call waits for another provider: yours are in flow.jobs, view for_me",
            json!({"reason": "not_provider"}),
        )
    };
    let provider = row.provider.as_deref().ok_or_else(not_yours)?;
    if outside::who(provider).is_some() {
        return if provider == me {
            Ok(())
        } else {
            Err(not_yours())
        };
    }
    let m = flow::installed(r, provider)?;
    flow::assigned(repos, &m, ctx).await
}

/// How many calls wait for each provider or want to be stopped, with their services: the
/// pending work of whoever answers.
pub(crate) async fn waiting(
    repos: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<(String, Vec<String>, u64)>, AppError> {
    let open = repos
        .services()
        .list_calls(&CallQuery {
            open_at: Some(now),
            limit: MAX_CALL_PAGE,
            ..CallQuery::default()
        })
        .await?;
    let mut out: std::collections::BTreeMap<String, (Vec<String>, u64)> =
        std::collections::BTreeMap::new();
    for c in open {
        let waits = matches!(c.state, CallState::Asked | CallState::Cancelling);
        let Some(provider) = c.provider.filter(|_| waits) else {
            continue;
        };
        let (services, n) = out.entry(provider).or_default();
        if !services.contains(&c.service) {
            services.push(c.service);
        }
        *n += 1;
    }
    Ok(out.into_iter().map(|(p, (s, n))| (p, s, n)).collect())
}

/// `CONFLICT` `called_off` while the calling agent has not let go of a job somebody called off:
/// what it would spend at a connected source, or have another spend, is not wanted any more. It
/// lets go by saying so, or when its hold on the job ends (the call's time, the claim's).
pub(crate) async fn not_called_off(repos: &mut dyn TenantRepos, ctx: &Ctx) -> Result<(), AppError> {
    if ctx.agent_connection_id.is_none() {
        return Ok(());
    }
    let mine = match outside::own(repos, ctx).await? {
        Some(me) => {
            let query = CallQuery {
                worker: Some(me),
                open_at: Some(ctx.now),
                limit: MAX_CALL_PAGE,
                ..CallQuery::default()
            };
            repos.services().list_calls(&query).await?
        }
        None => Vec::new(),
    };
    let calling_off = mine.iter().find(|c| c.state == CallState::Cancelling);
    let (source, id) = if let Some(c) = calling_off {
        (JobSource::Service, c.id)
    } else if let Some(id) = research::called_off(repos, ctx).await? {
        (JobSource::Research, id.0)
    } else if let Some(id) = productions::called_off(repos, ctx).await? {
        (JobSource::Production, id)
    } else {
        return Ok(());
    };
    let next = match source {
        JobSource::Service => "flow.service_answer, said stopped",
        _ => "flow.job_cancel with its id and source",
    };
    Err(AppError::conflict_with(
        format!("a job of yours was called off: stop it, then say so ({next})"),
        json!({"reason": "called_off", "id": id, "source": source}),
    ))
}

/// Every name the caller asks under: its own, and for an agent the modules it works.
async fn asks_as(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    r: &Registry,
    me: &str,
) -> Result<Vec<String>, AppError> {
    let mut names = vec![me.to_owned()];
    if ctx.agent_connection_id.is_some() {
        for m in r.modules.iter().filter(|m| m.installed) {
            if flow::assigned(repos, m, ctx).await.is_ok() {
                names.push(m.blueprint.id.clone());
            }
        }
    }
    Ok(names)
}

/// Which jobs to list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobsView {
    /// Every job.
    #[default]
    All,
    /// The calls the caller made, for itself or for a module it works.
    Asked,
    /// The open calls that wait for the caller, or that it works on.
    ForMe,
}

/// `flow.jobs`'s input.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobsInput {
    /// One call by its id, alone.
    #[serde(default)]
    pub call_id: Option<Uuid>,
    /// With `call_id`: how long to wait for its answer, 0 to 25.
    #[serde(default)]
    pub wait_s: Option<u32>,
    #[serde(default)]
    pub view: JobsView,
    #[serde(default)]
    pub service: Option<String>,
    /// Only what is still going on.
    #[serde(default)]
    pub open: bool,
    /// 1 to 200, 50 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct JobsOut {
    pub jobs: Vec<JobOut>,
}

/// The jobs, the newest first: the services' calls, and in the whole view the research tasks and
/// the material productions the caller may see. Needs `workspace.read`.
pub async fn jobs(deps: &Deps, ctx: &Ctx, input: JobsInput) -> Result<JobsOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    if let Some(id) = input.call_id {
        let job = settled(deps, ctx, id, input.wait_s.unwrap_or(0).min(MAX_WAIT_S)).await?;
        return Ok(JobsOut { jobs: vec![job] });
    }
    let limit = input.limit.unwrap_or(50).clamp(1, MAX_CALL_PAGE);
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = modules::load(repos.as_mut()).await?;
    let me = caller(repos.as_mut(), ctx).await?;
    let askers = match input.view {
        JobsView::Asked => Some(asks_as(repos.as_mut(), ctx, &r, &me).await?),
        _ => None,
    };
    let open = input.open || input.view == JobsView::ForMe;
    let mut rows = repos
        .services()
        .list_calls(&CallQuery {
            service: input.service.clone(),
            askers,
            open_at: open.then_some(ctx.now),
            limit: if input.view == JobsView::ForMe {
                MAX_CALL_PAGE
            } else {
                limit
            },
            ..CallQuery::default()
        })
        .await?;
    if input.view == JobsView::ForMe {
        let mut mine = Vec::new();
        for row in rows {
            if may_answer(repos.as_mut(), ctx, &r, &row, &me).await.is_ok() {
                mine.push(row);
            }
        }
        rows = mine;
    }
    let there = standing(repos.as_mut(), &r).await?;
    drop(repos);
    let mut jobs: Vec<JobOut> = rows
        .into_iter()
        .map(|row| seen(job_of(&r, row, ctx.now), &there))
        .collect();
    if input.view == JobsView::All && input.service.is_none() {
        jobs.extend(research_jobs(deps, ctx, input.open, limit).await?);
        jobs.extend(production_jobs(deps, ctx, input.open, limit).await?);
    }
    if open {
        jobs.retain(|j| j.state.open());
    }
    jobs.sort_by(|a, b| b.asked_at.cmp(&a.asked_at).then(a.id.cmp(&b.id)));
    jobs.truncate(limit as usize);
    Ok(JobsOut { jobs })
}

async fn research_jobs(
    deps: &Deps,
    ctx: &Ctx,
    open: bool,
    limit: u32,
) -> Result<Vec<JobOut>, AppError> {
    if !ctx.permissions.contains(&Permission::ProspectsWork) {
        return Ok(Vec::new());
    }
    let input = research::ListInput {
        status: open.then_some(TaskStatus::Open),
        limit: Some(limit),
        before_at: None,
        before_id: None,
    };
    let items = research::tasks_list(deps, ctx, input).await?.items;
    Ok(items
        .into_iter()
        .filter_map(|t| research_job(t.task, t.found, t.last_found_at, ctx.now))
        .collect())
}

/// A research task asked for by hand as a job. A standing one never ends: it is the pool's work,
/// not a job.
fn research_job(
    task: ResearchTask,
    found: u32,
    last_found_at: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Option<JobOut> {
    let TaskKind::AdHoc { target_count, .. } = task.kind else {
        return None;
    };
    let claimed = task.claim.as_ref().is_some_and(|c| c.until > now);
    let state = match task.status {
        TaskStatus::Open if claimed || found > 0 => JobState::Accepted,
        TaskStatus::Open => JobState::Asked,
        TaskStatus::Done => JobState::Done,
        TaskStatus::Canceled | TaskStatus::Superseded => JobState::Cancelled,
    };
    let progress = (u64::from(found) * 100 / u64::from(target_count).max(1)).min(100);
    Some(JobOut {
        id: task.id.0,
        source: JobSource::Research,
        service: None,
        title: task.brief.sectors.join(", "),
        state,
        progress: u8::try_from(progress).ok(),
        note: task.close_note,
        asker: None,
        provider: Some("prospects".to_owned()),
        request: None,
        response: (state == JobState::Done).then(|| json!({ "found": found })),
        asked_at: task.created_at,
        updated_at: task.closed_at.or(last_found_at).unwrap_or(task.created_at),
        expires_at: None,
        can_cancel: state.open(),
    })
}

async fn production_jobs(
    deps: &Deps,
    ctx: &Ctx,
    open: bool,
    limit: u32,
) -> Result<Vec<JobOut>, AppError> {
    if !ctx.permissions.contains(&Permission::ContentWork) {
        return Ok(Vec::new());
    }
    let rows = productions::recent(deps, ctx, open, limit).await?;
    Ok(rows.into_iter().map(production_job).collect())
}

fn production_job(p: MaterialProduction) -> JobOut {
    let state = match p.status {
        ProductionStatus::Pending => JobState::Asked,
        ProductionStatus::Running => JobState::Accepted,
        ProductionStatus::Completed => JobState::Done,
        ProductionStatus::Failed => JobState::Failed,
        ProductionStatus::Cancelled => JobState::Cancelled,
    };
    JobOut {
        id: p.id,
        source: JobSource::Production,
        service: None,
        title: p.instructions.chars().take(80).collect(),
        state,
        progress: (state == JobState::Done).then_some(100),
        note: p.last_error_code.unwrap_or_default(),
        asker: None,
        provider: Some(modules::MATERIALS.to_owned()),
        request: None,
        response: p
            .output_material_id
            .filter(|_| state == JobState::Done)
            .map(|id| json!({ "material_id": id })),
        asked_at: p.created_at,
        updated_at: p.updated_at,
        expires_at: None,
        can_cancel: state.open(),
    }
}

/// `flow.job_cancel`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelInput {
    pub id: Uuid,
    /// A service's call when left out.
    #[serde(default)]
    pub source: Option<JobSource>,
}

/// Calls a job off. A call nobody took is over at once; one somebody works on is `cancelling`
/// until they say they stopped. Its asker needs `flow.work`, another agent `capabilities.manage`;
/// a research task and a material production need what working on them does, and the agent that
/// worked on one says it stopped by calling it off itself (`not_called_off`).
pub async fn job_cancel(deps: &Deps, ctx: &Ctx, input: CancelInput) -> Result<JobsOut, AppError> {
    match input.source.unwrap_or(JobSource::Service) {
        JobSource::Service => {}
        JobSource::Research => {
            let id = ResearchTaskId(input.id);
            if !research::let_go(deps, ctx, id).await? {
                let close = research::CloseInput {
                    outcome: research::CloseOutcome::Canceled,
                    note: None,
                };
                research::tasks_close(deps, ctx, id, close).await?;
            }
            let t = research::tasks_get(deps, ctx, id).await?;
            let job = research_job(t.task, t.found, None, ctx.now);
            return Ok(JobsOut {
                jobs: job.into_iter().collect(),
            });
        }
        JobSource::Production => {
            let p = productions::cancel(deps, ctx, input.id).await?;
            return Ok(JobsOut {
                jobs: vec![production_job(p)],
            });
        }
    }
    ctx.require(Permission::FlowWork)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = modules::load(repos.as_mut()).await?;
    let mut row = repos
        .services()
        .lock_call(input.id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    let me = caller(repos.as_mut(), ctx).await?;
    let agent = ctx.agent_connection_id.is_some();
    if agent
        && !asks_as(repos.as_mut(), ctx, &r, &me)
            .await?
            .contains(&row.asker)
    {
        ctx.require(Permission::CapabilitiesManage)?;
    }
    row.state = match state_at(&row, ctx.now) {
        JobState::Asked => CallState::Cancelled,
        JobState::Accepted => CallState::Cancelling,
        JobState::Cancelling => {
            drop(repos);
            let jobs = vec![job_of(&r, row, ctx.now)];
            return Ok(JobsOut { jobs });
        }
        _ => return Err(over("closed")),
    };
    // What it was doing is over. Whoever stops may still say how far it came.
    row.note.clear();
    row.updated_at = ctx.now;
    move_on(repos.as_mut(), ctx, &row).await?;
    repos.commit().await?;
    Ok(JobsOut {
        jobs: vec![job_of(&r, row, ctx.now)],
    })
}

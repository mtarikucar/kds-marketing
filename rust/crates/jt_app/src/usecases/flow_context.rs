//! What is attached to a module, read and used by the agent that works it (owner 2026-12-15:
//! "as an MCP connected to Claude gives it an ability, what is connected to a module gives the
//! module's work that ability; I must be able to swap Firecrawl for another API without a code
//! change").
//!
//! The map (`usecases::flow`) is the only place a module's attachments are decided: a person
//! links a source to a module (`flow.wire` from `src:<id>`) or takes it off, and links modules to
//! each other. This module turns that into the agent's working context, with nothing specific to
//! any source kind, module or pairing:
//!
//! - [`module_context`] (`flow.module_context`): the module's job, every source the map attaches
//!   to it (whatever its kind: an account, an MCP server, a tool the agent holds itself, a
//!   scheduler, a database), each with what the person wrote about how to use it and, for one
//!   Jeeta can reach over MCP, the tools it lists live; what flows in from other modules and what
//!   flows out. What is not listed is not attached.
//! - [`source_call`] (`flow.source_call`): calls one tool of an MCP source attached to the module,
//!   with Jeeta's sealed credentials, on the agent's behalf. A source that is not attached to the
//!   module (never linked, or taken off the map) is refused: taking a link off stops its use at
//!   once.

use std::time::Duration as StdDuration;

use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use super::flow::{self, Input};
use super::{Deps, ledger_entry, modules};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::CapabilityFilter;
use crate::ports::shop::{ShopCall, ShopError};

/// The capability kinds Jeeta reaches over MCP: what [`source_call`] can call.
pub const MCP_KINDS: &[&str] = &["tool_mcp", "shop_mcp"];
/// How long listing one source's tools may take in [`module_context`].
pub const LIST_BOUND: StdDuration = StdDuration::from_secs(20);
/// How long one [`source_call`] may take.
pub const CALL_BOUND: StdDuration = StdDuration::from_secs(150);
/// At most this many bytes of arguments per call.
pub const MAX_ARGUMENTS: usize = 64 * 1024;

/// `flow.module_context`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextInput {
    pub module_id: String,
    /// `false` leaves the live tool lists out (quicker); listed by default.
    #[serde(default)]
    pub tools: Option<bool>,
}

/// The module itself.
#[derive(Clone, Debug, Serialize)]
pub struct ModuleOut {
    pub id: String,
    pub name: String,
    /// The module this one is a second installation of (`usecases::copies`): it works like it,
    /// with the accounts named in `sources` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<String>,
    /// Its job, in one line.
    pub description: String,
    /// What the person wrote for whoever works it; empty when nothing.
    pub brief: String,
    /// What the module must achieve here and the number it is judged by, in the person's words;
    /// absent when the person set none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<modules::Goal>,
    /// The member who answers for this module's work, yours included: who to leave a question
    /// or a problem to. Absent when the person named none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<OwnerOut>,
    /// The documents that say how this job is done here; open the ones your work needs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<modules::DocLink>,
}

/// The member who answers for a module.
#[derive(Clone, Debug, Serialize)]
pub struct OwnerOut {
    pub user_id: jt_tenancy::UserId,
    /// Their name; absent when they have none or are no longer a member.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// One source attached to the module.
#[derive(Clone, Debug, Serialize)]
pub struct AttachedSource {
    pub capability_id: CapabilityId,
    pub name: String,
    /// Its kind (`tool_mcp`, `firecrawl`, `instagram`, `other`, ...) and, for `other`, the tool's
    /// own name in `key_detail`.
    pub kind_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_detail: Option<String>,
    pub group: Option<&'static str>,
    /// `connector` (Jeeta reaches it), `agent` (the agent holds it itself) or `device`.
    pub reach: &'static str,
    pub status: StoredStatus,
    /// What the person wrote about it: what it is for and how to use it.
    pub description: String,
    /// `person`: linked on the map, a person may take it off; `module`: the module's own
    /// requirement or work admits it.
    pub attached_by: &'static str,
    /// What it is to this module (`connection`: act through it both ways; `source`: it feeds or
    /// takes `topic`; `worker`), and the topic it stands on.
    #[serde(flatten)]
    pub stand: Option<super::places::Stand>,
    /// Jeeta calls it on the agent's behalf with `jeeta_flow_source_call`.
    pub callable: bool,
    /// Its tools as it lists them now (name, description, input schema), for a callable source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Value>>,
    /// Why its tools could not be listed (`auth`, `unavailable`, `rejected`, `malformed`,
    /// `timeout`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools_error: Option<String>,
}

/// One kind the module passes on, and to whom.
#[derive(Clone, Debug, Serialize)]
pub struct Output {
    pub kind: String,
    pub to: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContextOut {
    pub module: ModuleOut,
    pub sources: Vec<AttachedSource>,
    /// The topics between it and the accounts it acts through: what they bring, what they carry.
    pub connection: super::places::Connection,
    /// What flows in from other modules, by kind (read with `jeeta_flow_records`, view inbox).
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
    /// The format of each kind it takes and gives: the fields a record carries. Anything that
    /// gives a kind's fields can feed it; what it gives carries its kinds' fields.
    pub formats: Vec<super::formats::Format>,
    /// What came in along its connections in the last [`ARRIVED_DAYS`] days, from whichever
    /// modules feed it, at most [`ARRIVED_PER_KIND`] of each kind, newest first.
    pub arrived: Vec<flow::RecordOut>,
    /// How to use this answer.
    pub how: &'static str,
}

const HOW: &str = "Work this module with what is attached to it here and nothing else: these \
                   sources are the person's choice on the map, and one that is not listed is not \
                   attached (taken off, or never linked): do not use it for this module, even \
                   if you hold it; when nothing attached serves a step, skip that step and say \
                   so. A \
                   callable source is used through jeeta_flow_source_call with this module_id; \
                   another source is held by you (reach agent) or reached by Jeeta's own tools \
                   (reach connector): follow its description. A source stands on a topic: put \
                   what it gives you down on that topic (side input), or hand it what the \
                   module gives on it (side output). Inputs wait in \
                   jeeta_flow_records (view inbox); arrived holds what came in lately from \
                   whatever the map connects; formats give the fields of each kind it takes \
                   and gives; outputs go to the modules named.";

fn reach_key(c: &Capability) -> &'static str {
    c.reach.key()
}

fn endpoint_of(c: &Capability) -> Option<Url> {
    c.connector_public["endpoint"]
        .as_str()
        .and_then(|e| Url::parse(e).ok())
        .filter(|u| u.host_str().is_some())
}

fn callable(c: &Capability) -> bool {
    MCP_KINDS.contains(&c.kind_key.as_str())
        && c.status == StoredStatus::Verified
        && endpoint_of(c).is_some()
}

/// The installed module `id` and the agent's right to work it.
async fn working(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
) -> Result<(modules::WorkspaceModule, Vec<Capability>), AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let registry = modules::resolve(repos.workspace().module_registry().await?)?;
    let m = registry
        .standing(id)
        .ok_or_else(|| AppError::module_not_installed(id))?;
    flow::assigned(repos.as_mut(), &m, ctx).await?;
    let caps = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?;
    Ok((m, caps))
}

/// How far back [`ContextOut::arrived`] reaches, in days.
pub const ARRIVED_DAYS: i64 = 14;
/// At most this many records of each kind in [`ContextOut::arrived`].
pub const ARRIVED_PER_KIND: usize = 5;

/// Everything attached to module `input.module_id` (see the module docs). Needs
/// `workspace.read`; an agent assigned to other modules only is FORBIDDEN.
pub async fn module_context(
    deps: &Deps,
    ctx: &Ctx,
    input: ContextInput,
) -> Result<ContextOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let (m, caps) = working(deps, ctx, &input.module_id).await?;
    let g = flow::graph(deps, ctx).await?;
    // A copy's lines on the map are its module's; its accounts are its own.
    let on_map = m.blueprint.id.clone();
    let scope = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let of = super::copies::COPYABLE
            .contains(&on_map.as_str())
            .then_some(input.module_id.as_str());
        super::copies::Scope::read(repos.as_mut(), of).await?
    };
    let node = g
        .nodes
        .iter()
        .find(|n| n.id == on_map)
        .ok_or_else(|| AppError::module_not_installed(&input.module_id))?;
    let mut outputs: Vec<Output> = Vec::new();
    for e in g.edges.iter().filter(|e| e.from == on_map) {
        match outputs.iter_mut().find(|o| o.kind == e.kind) {
            Some(o) if !o.to.contains(&e.to) => o.to.push(e.to.clone()),
            Some(_) => {}
            None => outputs.push(Output {
                kind: e.kind.clone(),
                to: vec![e.to.clone()],
            }),
        }
    }
    let (formats, arrived, owner) = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let owner = match m.config.owner {
            Some(user_id) => Some(OwnerOut {
                user_id,
                name: repos
                    .memberships()
                    .list()
                    .await?
                    .into_iter()
                    .find(|x| x.user_id == Some(user_id))
                    .and_then(|x| x.display_name),
            }),
            None => None,
        };
        let r = modules::resolve(repos.workspace().module_registry().await?)?;
        let mut kinds: Vec<&str> = m
            .blueprint
            .consumes
            .iter()
            .chain(&m.blueprint.produces)
            .map(String::as_str)
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        let formats = kinds
            .iter()
            .filter_map(|k| {
                super::formats::of(&r, k).map(|fields| super::formats::Format {
                    kind: (*k).to_owned(),
                    fields,
                })
            })
            .collect();
        let takes: Vec<&str> = m.blueprint.consumes.iter().map(String::as_str).collect();
        let arrived = flow::arrived(
            repos.as_mut(),
            &on_map,
            &takes,
            ctx.now - time::Duration::days(ARRIVED_DAYS),
            ARRIVED_PER_KIND,
        )
        .await?;
        (formats, arrived, owner)
    };
    let list_tools = input.tools.unwrap_or(true);
    let client = deps.connectors.tools();
    let mut hosts_ready = false;
    let mut sources = Vec::new();
    for s in g.sources.iter().filter(|s| s.feeds.contains(&on_map)) {
        let Some(c) = caps.iter().find(|c| c.id == s.capability_id) else {
            continue;
        };
        if super::studio::chain::ORGANIC_KINDS.contains(&c.kind_key.as_str()) && !scope.has(c.id) {
            continue;
        }
        let can = callable(c);
        let (mut tools, mut tools_error) = (None, None);
        if let Some(client) = client.as_ref().filter(|_| can && list_tools) {
            if !hosts_ready {
                super::connector::refresh_tenant_hosts(deps, ctx.workspace_id).await?;
                hosts_ready = true;
            }
            match describe(deps, ctx, client.as_ref(), c).await {
                Ok(list) => tools = Some(list),
                Err(e) => tools_error = Some(e),
            }
        }
        sources.push(AttachedSource {
            capability_id: c.id,
            name: c.name.clone(),
            kind_key: c.kind_key.clone(),
            key_detail: c.key_detail.clone(),
            group: s.group,
            reach: reach_key(c),
            status: c.status,
            description: c.description.clone(),
            attached_by: if s.linked.contains(&on_map) {
                "person"
            } else {
                "module"
            },
            stand: s.stands.iter().find(|x| x.module == on_map).cloned(),
            callable: can,
            tools,
            tools_error,
        });
    }
    Ok(ContextOut {
        module: ModuleOut {
            copy_of: (on_map != input.module_id).then_some(on_map),
            id: input.module_id,
            name: m.blueprint.name.clone(),
            description: node.description.clone(),
            brief: m.config.brief.clone(),
            goal: m.config.goal.clone(),
            owner,
            links: m.config.links.clone(),
        },
        sources,
        connection: node.connection.clone(),
        inputs: node.inputs.clone(),
        outputs,
        formats,
        arrived,
        how: HOW,
    })
}

async fn describe(
    deps: &Deps,
    ctx: &Ctx,
    client: &dyn crate::ports::shop::ShopClient,
    c: &Capability,
) -> Result<Vec<Value>, String> {
    let endpoint = endpoint_of(c).ok_or("malformed")?;
    let sealed = {
        let mut repos = deps
            .uow
            .tenant(ctx.workspace_id)
            .await
            .map_err(|_| "unavailable")?;
        repos
            .capabilities()
            .read_sealed(c.id)
            .await
            .map_err(|_| "unavailable")?
            .ok_or("auth")?
    };
    let cred =
        super::connector::open_credential(deps, ctx.workspace_id, &sealed).map_err(|_| "auth")?;
    match tokio::time::timeout(
        LIST_BOUND,
        client.describe_tools(ctx.workspace_id, &endpoint, &cred),
    )
    .await
    {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(e)) => Err(e.key().to_owned()),
        Err(_) => Err("timeout".to_owned()),
    }
}

/// `flow.source_call`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceCallInput {
    /// The module whose work the call is for.
    pub module_id: String,
    /// A source attached to it on the map.
    pub capability_id: CapabilityId,
    /// One of the tools the source lists.
    pub tool: String,
    #[serde(default)]
    pub arguments: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SourceCallOut {
    pub capability_id: CapabilityId,
    pub tool: String,
    /// The tool reported an error (its own answer, in `result`).
    pub is_error: bool,
    /// The tool's result as the source gave it (`content`, `structuredContent`, ...).
    pub result: Value,
}

fn refused(reason: &str, message: &str) -> AppError {
    AppError {
        details: json!({ "reason": reason }),
        ..AppError::forbidden(message)
    }
}

/// Calls `input.tool` of the MCP source `input.capability_id` for module `input.module_id`, once
/// (never retried), with the source's sealed credentials. Needs `workspace.read`; refused unless
/// the source is attached to the module on the map now (`not_attached`), reachable over MCP and
/// verified (`not_callable`), the agent may work the module, and no job of its was called off
/// (`called_off`, `usecases::services`). Each call is on the ledger (the
/// tool's name, never its arguments or answer).
pub async fn source_call(
    deps: &Deps,
    ctx: &Ctx,
    input: SourceCallInput,
) -> Result<SourceCallOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let tool = input.tool.trim().to_owned();
    if tool.is_empty() || tool.len() > 128 {
        return Err(AppError::validation(
            "tool must be 1 to 128 characters",
            json!({"field": "tool"}),
        ));
    }
    let arguments = input.arguments.unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err(AppError::validation(
            "arguments must be an object",
            json!({"field": "arguments"}),
        ));
    }
    if serde_json::to_vec(&arguments).map_or(0, |b| b.len()) > MAX_ARGUMENTS {
        return Err(AppError::validation(
            "arguments exceed 64 KiB",
            json!({"field": "arguments"}),
        ));
    }
    let (_, caps) = working(deps, ctx, &input.module_id).await?;
    {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        super::services::not_called_off(repos.as_mut(), ctx).await?;
    }
    let g = flow::graph(deps, ctx).await?;
    let attached = g
        .sources
        .iter()
        .any(|s| s.capability_id == input.capability_id && s.feeds.contains(&input.module_id));
    if !attached {
        return Err(refused(
            "not_attached",
            "this source is not attached to the module on the map",
        ));
    }
    let c = caps
        .into_iter()
        .find(|c| c.id == input.capability_id)
        .ok_or_else(|| AppError::not_found("unknown source"))?;
    if !callable(&c) {
        return Err(refused(
            "not_callable",
            "Jeeta does not reach this source over MCP; use it as its description says",
        ));
    }
    let client = deps
        .connectors
        .tools()
        .ok_or_else(|| AppError::upstream_unavailable("mcp", "no_client", None))?;
    let endpoint = endpoint_of(&c).ok_or_else(|| refused("not_callable", "no endpoint"))?;
    let sealed = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        repos
            .capabilities()
            .read_sealed(c.id)
            .await?
            .ok_or_else(|| refused("not_callable", "the source has no credentials"))?
    };
    super::connector::refresh_tenant_hosts(deps, ctx.workspace_id).await?;
    let cred = super::connector::open_credential(deps, ctx.workspace_id, &sealed)?;
    let call = ShopCall {
        tool: tool.clone(),
        arguments,
    };
    let answered = tokio::time::timeout(
        CALL_BOUND,
        client.call_tool(ctx.workspace_id, &endpoint, &cred, &call),
    )
    .await;
    drop(cred);
    let outcome = match &answered {
        Ok(Ok(r)) if r["isError"].as_bool() == Some(true) => "tool_error",
        Ok(Ok(_)) => "answered",
        Ok(Err(e)) => e.key(),
        Err(_) => "timeout",
    };
    {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        repos
            .ledger()
            .append(ledger_entry(
                ctx,
                "flow.source_called",
                "capability",
                c.id,
                json!({"module_id": input.module_id, "tool": tool, "outcome": outcome}),
            )?)
            .await?;
        repos.commit().await?;
    }
    match answered {
        Ok(Ok(result)) => Ok(SourceCallOut {
            capability_id: c.id,
            tool,
            is_error: result["isError"].as_bool() == Some(true),
            result,
        }),
        Ok(Err(ShopError::Rejected { code })) => Err(AppError {
            details: json!({"reason": "rejected", "code": code}),
            ..AppError::conflict("the source refused the call")
        }),
        Ok(Err(ShopError::Auth)) => Err(AppError::upstream_unavailable("mcp", "auth", None)),
        Ok(Err(e)) => Err(AppError::upstream_unavailable("mcp", e.key(), None)),
        Err(_) => Err(AppError::upstream_unavailable("mcp", "timeout", None)),
    }
}

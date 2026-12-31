//! An agent, a program with an API key or a connected tool on a topic by itself, with no module
//! between (docs/adr/0005): a node of the map like any other. Whoever listens to what it writes
//! does not know it, and it does not know who writes what it hears.
//!
//! Its name is `agent-<key id>` (an API key or an approved connection, whichever program holds
//! it) or `src-<capability id>` (a connected tool Jeeta calls, `usecases::flow_run`). What it
//! writes and listens to are its ports ([`Port`]), kept with the modules'; `nodes` puts them
//! in a module's shape, so the map, the inboxes and the lines treat both alike.
//!
//! An agent opens its own ports: writing to a topic opens its output there. One a person took
//! off stays off until somebody who may arrange the map opens it.

use jt_capability::{CapabilityId, StoredStatus};
use jt_tenancy::{ApiKeyId, Permission};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use super::flow::Side;
use super::modules::{self, Blueprint, ModuleConfig, Registry, WorkspaceModule};
use super::seats::{AGENT_PREFIX, SOURCE_PREFIX};
use super::topics::{self, Port, PortInput};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::{ApiKeyStatus, CapabilityFilter, TenantRepos};

const AGENT: &str = "agent-";
const SOURCE: &str = "src-";

/// Who stands behind an outside node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Who {
    Agent(ApiKeyId),
    Source(CapabilityId),
}

impl Who {
    /// Its name on the map: what it writes under and marks as.
    pub(crate) fn node(self) -> String {
        match self {
            Who::Agent(k) => format!("{AGENT}{}", k.as_uuid()),
            Who::Source(c) => format!("{SOURCE}{}", c.0),
        }
    }

    /// Its name in a module's worker place (`usecases::seats`).
    fn holder(self) -> String {
        match self {
            Who::Agent(k) => format!("{AGENT_PREFIX}{}", k.as_uuid()),
            Who::Source(c) => format!("{SOURCE_PREFIX}{}", c.0),
        }
    }
}

/// Who `id` names, when it is an outside node's.
pub(crate) fn who(id: &str) -> Option<Who> {
    let of = |prefix: &str| {
        id.strip_prefix(prefix)
            .and_then(|u| Uuid::parse_str(u).ok())
    };
    of(AGENT)
        .map(|u| Who::Agent(ApiKeyId(u)))
        .or_else(|| of(SOURCE).map(|u| Who::Source(CapabilityId(u))))
}

/// The outside node `id` as its open ports make it; `None` for a module's id.
pub(crate) fn node(r: &Registry, id: &str) -> Option<WorkspaceModule> {
    let holder = who(id)?.holder();
    let on = |side: Side| {
        r.ports
            .iter()
            .filter(|p| p.module == id && p.side == side && !p.closed)
            .map(|p| p.topic.clone())
            .collect()
    };
    Some(WorkspaceModule {
        blueprint: Blueprint {
            id: id.to_owned(),
            name: id.to_owned(),
            description: String::new(),
            version: "1".into(),
            requirements: Vec::new(),
            workflow: Vec::new(),
            builtin: false,
            consumes: on(Side::Input),
            produces: on(Side::Output),
            formats: Vec::new(),
            answers: Default::default(),
        },
        installed: true,
        required: false,
        // Its inbox is its own.
        config: ModuleConfig {
            seat: vec![holder],
            ..ModuleConfig::default()
        },
        revision: 1,
    })
}

/// Every outside node with an open port.
pub(crate) fn nodes(r: &Registry) -> Vec<WorkspaceModule> {
    let mut ids: Vec<&str> = r
        .ports
        .iter()
        .filter(|p| !p.closed && who(&p.module).is_some())
        .map(|p| p.module.as_str())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().filter_map(|id| node(r, id)).collect()
}

/// The calling agent's own node; a person has none.
pub(crate) async fn own(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
) -> Result<Option<String>, AppError> {
    let key = super::seats::key_of(repos, ctx).await?;
    Ok(key.map(|k| Who::Agent(k).node()))
}

/// The node an input names: a module or an outside node by its id, the calling agent when it
/// names none.
pub(crate) async fn named(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    module_id: String,
) -> Result<String, AppError> {
    if !module_id.is_empty() {
        return Ok(module_id);
    }
    own(repos, ctx).await?.ok_or_else(|| {
        AppError::validation(
            "name the module: only an agent writes and listens by itself",
            json!({"field": "module_id"}),
        )
    })
}

/// An outside node on the map.
#[derive(Clone, Debug, Serialize)]
pub struct Outside {
    /// `agent-<key id>` or `src-<capability id>`: what the lines are drawn to and from.
    pub id: String,
    pub name: String,
    /// The topics it listens to, with what waits for it.
    pub inputs: Vec<super::flow::Input>,
    /// The topics it writes to.
    pub outputs: Vec<String>,
}

/// The outside nodes still there (their key or connection not taken away), with their names.
pub(crate) async fn standing(
    repos: &mut dyn TenantRepos,
    r: &Registry,
) -> Result<Vec<WorkspaceModule>, AppError> {
    let mut out = nodes(r);
    if out.is_empty() {
        return Ok(out);
    }
    let keys = repos.api_keys().list().await?;
    let sources = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?;
    out.retain_mut(|n| {
        let name = match who(&n.blueprint.id) {
            Some(Who::Agent(id)) => keys
                .iter()
                .find(|k| k.id == id && k.status == ApiKeyStatus::Active)
                .map(|k| k.name.clone()),
            Some(Who::Source(id)) => sources
                .iter()
                .find(|c| c.id == id && c.status != StoredStatus::Retired)
                .map(|c| c.name.clone()),
            None => None,
        };
        name.map(|name| n.blueprint.name = name).is_some()
    });
    Ok(out)
}

/// Drops from `ids` the outside nodes whose key or connection was taken away.
pub(crate) async fn keep_standing(
    repos: &mut dyn TenantRepos,
    r: &Registry,
    ids: &mut Vec<String>,
) -> Result<(), AppError> {
    if ids.iter().any(|id| who(id).is_some()) {
        let there = standing(repos, r).await?;
        ids.retain(|id| who(id).is_none() || there.iter().any(|n| n.blueprint.id == *id));
    }
    Ok(())
}

fn refused(reason: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field": "topic", "reason": reason}))
}

/// `flow.port_set` for outside node `id`: opens `input.topic` for it, or takes it off. An agent
/// arranges its own; anybody else, and an agent a person took off, needs `capabilities.manage`.
/// `false` when it stood so already.
pub(crate) async fn port_set(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    r: &mut Registry,
    id: &str,
    input: &PortInput,
) -> Result<bool, AppError> {
    let (topic, side) = (input.topic.trim(), input.side);
    let itself = own(repos, ctx).await?.as_deref() == Some(id);
    let at = r
        .ports
        .iter()
        .position(|p| p.module == id && p.topic == topic && p.side == side);
    let closed = at.is_some_and(|i| r.ports[i].closed);
    if itself && closed && input.connected {
        ctx.require(Permission::CapabilitiesManage)
            .map_err(|e| AppError {
                message: "a person took this off the map: ask them to open it".into(),
                details: json!({"field": "topic", "reason": "taken_off", "topic": topic}),
                ..e
            })?;
    } else if !itself {
        ctx.require(Permission::CapabilitiesManage)?;
    } else {
        ctx.require(Permission::FlowWork)?;
    }
    if at.is_some() && closed != input.connected {
        return Ok(false);
    }
    if !input.connected {
        let Some(i) = at else { return Ok(false) };
        // One a person takes off stays off; one the agent leaves it may open again.
        if itself {
            r.ports.remove(i);
        } else {
            r.ports[i].closed = true;
        }
        return Ok(true);
    }
    if !topics::known(r, topic) {
        return Err(refused(
            "unknown_topic",
            "no such topic: open it first (flow.topic_save)",
        ));
    }
    there(repos, id).await?;
    let on = r
        .ports
        .iter()
        .filter(|p| p.module == id && p.side == side && !p.closed)
        .count();
    if on >= modules::MAX_KINDS {
        return Err(refused("too_many", "too many inputs or outputs"));
    }
    let port = Port {
        module: id.to_owned(),
        topic: topic.to_owned(),
        side,
        since: (side == Side::Input && !input.waiting).then_some(ctx.now),
        closed: false,
    };
    match at {
        Some(i) => r.ports[i] = port,
        None => r.ports.push(port),
    }
    Ok(true)
}

/// `NOT_FOUND` unless the key or connection behind `id` is there.
async fn there(repos: &mut dyn TenantRepos, id: &str) -> Result<(), AppError> {
    let stands = match who(id) {
        Some(Who::Agent(key)) => repos
            .api_keys()
            .find(key)
            .await?
            .is_some_and(|k| k.status == ApiKeyStatus::Active),
        Some(Who::Source(c)) => repos
            .capabilities()
            .find(c)
            .await?
            .is_some_and(|c| c.status != StoredStatus::Retired),
        None => false,
    };
    if stands {
        Ok(())
    } else {
        Err(AppError::not_found("unknown agent or source"))
    }
}

/// Opens the calling agent's output on `kind` when it writes there for the first time; refused
/// `taken_off` when a person took it off. Nobody writes under another's name, a person included.
pub(crate) async fn writes(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: &str,
    kind: &str,
) -> Result<(), AppError> {
    if own(repos, ctx).await?.as_deref() != Some(id) {
        return Err(refused(
            "not_writing",
            "an agent or a tool writes only under its own name",
        ));
    }
    let r = modules::load(repos).await?;
    if r.port(id, kind, Side::Output).is_some() {
        return Ok(());
    }
    if r.ports
        .iter()
        .any(|p| p.module == id && p.topic == kind && p.side == Side::Output)
    {
        return Err(refused(
            "taken_off",
            "a person took this output off the map: ask them to open it (flow.port_set)",
        ));
    }
    repos.workspace().lock().await?;
    let mut r = modules::load(repos).await?;
    let input = PortInput {
        module_id: id.to_owned(),
        topic: kind.to_owned(),
        side: Side::Output,
        connected: true,
        waiting: false,
    };
    if port_set(repos, ctx, &mut r, id, &input).await? {
        modules::save(repos, ctx, &r, "flow.port_added", id).await?;
    }
    Ok(())
}

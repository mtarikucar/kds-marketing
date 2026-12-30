//! Types, topics and ports (spec #677, after ROS 2): modules do not know each other. A module
//! writes to a **topic** and listens to one; whoever writes to a topic reaches whoever listens to
//! it.
//!
//! - A **type** is a set of fields (`usecases::formats`): Jeeta's own in code, a workspace's in
//!   its module registry ([`TypeDef`]). It lives outside every module, and changes only by
//!   addition ([`super::formats::widens`]): what is written to it already stays readable.
//! - A **topic** is a name with a type. Every type has a default topic of its own name, so a
//!   record's kind, a module's `consumes` and `produces` are topic names; further topics of a
//!   type keep what is raw apart from what is worked ([`TopicDef`]).
//! - A **port** is one end of a module on a topic: what a person or an agent added to a module on
//!   top of its own work ([`Port`]). An input may start from now on, so that what was written
//!   before does not flood in. A builtin module's own inputs and outputs are its catalog's and
//!   are not taken off here (one line is, by `flow.wire`).
//!
//! Use cases: `flow.topic_save` and `flow.port_set`; both answer the map after (`flow.graph`) and
//! need `capabilities.manage`, but for an agent's own ends (`usecases::outside`).

use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

use super::Deps;
use super::flow::{self, GraphOut, Side, kind};
use super::formats::{self, Field, Format};
use super::modules::{self, Registry, WorkspaceModule};
use super::outside;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use jt_tenancy::Permission;

/// At most this many types, and as many topics, a workspace defines.
pub const MAX_DEFINED: usize = 200;

/// Found, not yet judged: a lead as whoever found it wrote it.
pub const RAW_LEAD: &str = "raw_lead";

/// Jeeta's own topics beside each type's default one: name, type, what is written to it.
pub const TOPICS: &[(&str, &str, &str)] = &[(
    RAW_LEAD,
    kind::LEAD,
    "A lead as it was found, before the prospect pool checked it. data as a lead's.",
)];

/// A type a workspace defined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeDef {
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub fields: Vec<Field>,
}

/// A topic a workspace opened on a type whose default topic has another name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicDef {
    pub name: String,
    #[serde(rename = "type")]
    pub type_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// An input or output added to a module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub module: String,
    pub topic: String,
    pub side: Side,
    /// An input takes what was written at or after this moment; `None`: what waits already too.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub since: Option<OffsetDateTime>,
    /// An outside node's (`usecases::outside`) a person took off: it stays off until one who may
    /// arrange the map opens it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

impl Registry {
    /// The input or output on `topic` a person added to `module`.
    pub(crate) fn port(&self, module: &str, topic: &str, side: Side) -> Option<&Port> {
        self.ports
            .iter()
            .find(|p| p.module == module && p.topic == topic && p.side == side && !p.closed)
    }
}

/// The type of what is written to `topic`: its own name unless it was opened on another type.
pub(crate) fn type_of<'a>(r: &'a Registry, topic: &'a str) -> &'a str {
    TOPICS
        .iter()
        .find(|(name, ..)| *name == topic)
        .map(|(_, t, _)| *t)
        .or_else(|| {
            r.topics
                .iter()
                .find(|t| t.name == topic)
                .map(|t| t.type_key.as_str())
        })
        .unwrap_or(topic)
}

/// Whether anything knows `topic`: Jeeta, the workspace's own types and topics, or a module's
/// declaration.
pub(crate) fn known(r: &Registry, topic: &str) -> bool {
    flow::find_kind(topic).is_some()
        || TOPICS.iter().any(|(name, ..)| *name == topic)
        || r.topics.iter().any(|t| t.name == topic)
        || r.types.iter().any(|t| t.key == topic)
        || r.modules.iter().any(|m| {
            m.blueprint
                .consumes
                .iter()
                .chain(&m.blueprint.produces)
                .any(|k| k == topic)
        })
}

/// What a person added to `m` on `side` and may take off again: a builtin module's added ports
/// and links; everything a workspace's own module declares.
pub(crate) fn added(r: &Registry, m: &WorkspaceModule, side: Side) -> Vec<String> {
    let b = &m.blueprint;
    let declared = match side {
        Side::Input => &b.consumes,
        Side::Output => &b.produces,
    };
    declared
        .iter()
        .filter(|k| {
            !b.builtin
                || r.port(&b.id, k, side).is_some()
                || (side == Side::Input
                    && r.links.iter().any(|l| l.to == b.id && l.kind == **k)
                    && !own_work(&b.id, k, side))
        })
        .cloned()
        .collect()
}

/// Whether `topic` is one a builtin module's own work reads or writes.
fn own_work(module: &str, topic: &str, side: Side) -> bool {
    if side == Side::Output && modules::stands_in(module, topic) {
        return true;
    }
    modules::catalog()
        .into_iter()
        .find(|c| c.id == module)
        .is_some_and(|c| {
            match side {
                Side::Input => c.consumes,
                Side::Output => c.produces,
            }
            .iter()
            .any(|k| k == topic)
        })
}

fn refused(field: &str, reason: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field": field, "reason": reason}))
}

fn text_ok(v: &str, max: usize) -> bool {
    v.chars().count() <= max && !v.chars().any(|c| c.is_control() && c != '\n')
}

/// `flow.topic_save`: opens a topic, or defines or widens the type it carries.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicInput {
    /// The topic's name (`^[a-z][a-z_]{1,31}$`).
    pub topic: String,
    /// The type it carries; left out: the topic is the default one of the type of its own name.
    #[serde(default, rename = "type")]
    pub type_key: Option<String>,
    /// What a person reads for it.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// The type's fields, all of them: a new type is defined, an existing one of the workspace's
    /// is widened (fields may be added, optional ones only; none removed or changed).
    #[serde(default)]
    pub fields: Option<Vec<Field>>,
}

/// Opens a topic on a type, defining or widening the type when its fields are given. Needs
/// `capabilities.manage`; answers the map after.
pub async fn topic_save(deps: &Deps, ctx: &Ctx, input: TopicInput) -> Result<GraphOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let topic = input.topic.trim().to_owned();
    let type_key = input
        .type_key
        .as_deref()
        .map_or(topic.as_str(), str::trim)
        .to_owned();
    for (field, key) in [("topic", &topic), ("type", &type_key)] {
        if !flow::kind_ok(key) {
            return Err(refused(
                field,
                "bad_name",
                "2 to 32 lowercase letters and _, starting with a letter",
            ));
        }
    }
    let label = input.label.map(|l| l.trim().to_owned());
    let description = input.description.map(|d| d.trim().to_owned());
    if label
        .as_deref()
        .is_some_and(|l| !text_ok(l, 60) || l.contains('\n'))
    {
        return Err(refused("label", "bounds", "at most 60 characters"));
    }
    if description.as_deref().is_some_and(|d| !text_ok(d, 500)) {
        return Err(refused("description", "bounds", "at most 500 characters"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let own_topic = topic != type_key;
    if own_topic && type_of(&r, &type_key) != type_key {
        return Err(refused(
            "type",
            "not_a_type",
            "this is a topic, not a type: name the type it carries",
        ));
    }
    if known(&r, &topic) && type_of(&r, &topic) != type_key {
        return Err(AppError::conflict_with(
            "a topic keeps its type",
            json!({"field": "type", "reason": "topic_type", "type": type_of(&r, &topic)}),
        ));
    }
    if flow::find_kind(&topic).is_some() || TOPICS.iter().any(|(n, ..)| *n == topic) {
        return Err(refused("topic", "builtin", "this topic is Jeeta's own"));
    }
    match input.fields {
        Some(fields) => save_type(
            &mut r,
            &type_key,
            fields,
            // The words are the type's when the topic is its default one.
            (!own_topic).then_some((label.clone(), description.clone())),
        )?,
        None if !known(&r, &type_key) => {
            return Err(refused(
                "fields",
                "unknown_type",
                "no such type: give its fields to define it",
            ));
        }
        None if !own_topic => {
            let fields = formats::of(&r, &type_key)
                .ok_or_else(|| refused("fields", "unknown_type", "give the type's fields"))?;
            save_type(
                &mut r,
                &type_key,
                fields,
                Some((label.clone(), description.clone())),
            )?;
        }
        None => {}
    }
    if own_topic {
        match r.topics.iter_mut().find(|t| t.name == topic) {
            Some(t) => {
                t.label = label.unwrap_or(std::mem::take(&mut t.label));
                t.description = description.unwrap_or(std::mem::take(&mut t.description));
            }
            None => {
                if r.topics.len() >= MAX_DEFINED {
                    return Err(refused("topic", "too_many", "too many topics"));
                }
                r.topics.push(TopicDef {
                    name: topic.clone(),
                    type_key,
                    label: label.unwrap_or_default(),
                    description: description.unwrap_or_default(),
                });
            }
        }
    }
    modules::save(repos.as_mut(), ctx, &r, "flow.topic_saved", &topic).await?;
    repos.commit().await?;
    flow::graph(deps, ctx).await
}

/// Defines type `key` or widens it with `fields`; `words` are its label and description.
fn save_type(
    r: &mut Registry,
    key: &str,
    fields: Vec<Field>,
    words: Option<(Option<String>, Option<String>)>,
) -> Result<(), AppError> {
    if formats::builtin(key).is_some() {
        return Err(refused(
            "fields",
            "builtin",
            "Jeeta's own types have their fields already",
        ));
    }
    let format = Format {
        kind: key.to_owned(),
        fields,
    };
    formats::valid(&format).map_err(|why| {
        AppError::validation("invalid fields", json!({"field":"fields","reason":why}))
    })?;
    if let Some(now) = formats::of(r, key)
        && let Err(broken) = formats::widens(&now, &format.fields)
    {
        return Err(AppError::validation(
            "a type changes only by addition: records written to it already must stay readable",
            json!({"field":"fields","reason":"breaks_type","broken":broken,"fields":now}),
        ));
    }
    let (label, description) = words.unwrap_or_default();
    match r.types.iter_mut().find(|t| t.key == key) {
        Some(t) => {
            t.fields = format.fields;
            t.label = label.unwrap_or(std::mem::take(&mut t.label));
            t.description = description.unwrap_or(std::mem::take(&mut t.description));
        }
        None => {
            if r.types.len() >= MAX_DEFINED {
                return Err(refused("type", "too_many", "too many types"));
            }
            r.types.push(TypeDef {
                key: key.to_owned(),
                label: label.unwrap_or_default(),
                description: description.unwrap_or_default(),
                fields: format.fields,
            });
        }
    }
    Ok(())
}

/// `flow.port_set`: adds an input or an output to a module, or takes one off.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortInput {
    /// Empty: the calling agent itself, with no module (`usecases::outside`).
    #[serde(default)]
    pub module_id: String,
    pub topic: String,
    pub side: Side,
    /// `true` adds it, `false` takes it off.
    pub connected: bool,
    /// For a new input: take what waits on the topic already too, not only what is written from
    /// now on.
    #[serde(default)]
    pub waiting: bool,
}

/// Makes installed module `module_id`, an agent or a source (`usecases::outside`) listen to
/// `topic` or write to it, or stops it. Needs `capabilities.manage`, except for an agent's own;
/// answers the map after.
pub async fn port_set(deps: &Deps, ctx: &Ctx, input: PortInput) -> Result<GraphOut, AppError> {
    // The map it answers needs it: asked first, so that nothing changes behind a refusal.
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let id = outside::named(repos.as_mut(), ctx, input.module_id.clone()).await?;
    let input = PortInput {
        module_id: id,
        ..input
    };
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let action = if input.connected {
        "flow.port_added"
    } else {
        "flow.port_removed"
    };
    if set(repos.as_mut(), ctx, &mut r, &input).await? {
        modules::save(repos.as_mut(), ctx, &r, action, &input.module_id).await?;
        repos.commit().await?;
    } else {
        drop(repos);
    }
    flow::graph(deps, ctx).await
}

/// [`port_set`] on the registry `r` alone, for the module or outside node `input` names; the
/// caller holds the lock and saves. `false` when it stood so already.
pub(crate) async fn set(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    r: &mut Registry,
    input: &PortInput,
) -> Result<bool, AppError> {
    if outside::who(&input.module_id).is_some() {
        return outside::port_set(repos, ctx, r, &input.module_id, input).await;
    }
    ctx.require(Permission::CapabilitiesManage)?;
    let (side, topic) = (input.side, input.topic.trim().to_owned());
    let at = r
        .modules
        .iter()
        .position(|m| m.blueprint.id == input.module_id && m.installed)
        .ok_or_else(|| AppError::module_not_installed(&input.module_id))?;
    if input.connected && !known(r, &topic) {
        return Err(refused(
            "topic",
            "unknown_topic",
            "no such topic: open it first (flow.topic_save)",
        ));
    }
    let builtin = r.modules[at].blueprint.builtin;
    let b = &mut r.modules[at].blueprint;
    let list = side.of(b);
    let has = list.contains(&topic);
    if has == input.connected {
        return Ok(false);
    }
    if input.connected {
        if list.len() >= modules::MAX_KINDS {
            return Err(refused("topic", "too_many", "too many inputs or outputs"));
        }
        list.push(topic.clone());
        r.ports.push(Port {
            module: input.module_id.clone(),
            topic: topic.clone(),
            side,
            since: (side == Side::Input && !input.waiting).then_some(ctx.now),
            closed: false,
        });
    } else {
        if builtin && own_work(&input.module_id, &topic, side) {
            return Err(refused(
                "topic",
                "builtin_port",
                "the module's own work reads or writes this: take one line off instead",
            ));
        }
        list.retain(|k| *k != topic);
        r.ports
            .retain(|p| !(p.module == input.module_id && p.topic == topic && p.side == side));
        if side == Side::Input {
            r.links
                .retain(|l| !(l.to == input.module_id && l.kind == topic));
        }
        keep_type(r, at, &topic);
    }
    if !builtin {
        r.modules[at].revision += 1;
        modules::validate_blueprint(&r.modules[at].blueprint, &input.module_id)?;
    }
    Ok(true)
}

/// Module `id` may not change a type others here write or read, or the workspace keeps, except by
/// an added optional field: its next blueprint `b` brings the same formats, or wider ones.
pub(crate) fn keeps_shared(r: &Registry, id: &str, b: &modules::Blueprint) -> Result<(), AppError> {
    let Some(now) = r.modules.iter().find(|m| m.blueprint.id == id) else {
        return Ok(());
    };
    for f in &now.blueprint.formats {
        let shared = r.types.iter().any(|t| t.key == f.kind)
            || r.modules.iter().any(|m| {
                let o = &m.blueprint;
                m.installed
                    && o.id != id
                    && o.consumes.iter().chain(&o.produces).any(|k| *k == f.kind)
            });
        let Some(next) = b
            .formats
            .iter()
            .find(|n| n.kind == f.kind)
            .filter(|_| shared)
        else {
            continue;
        };
        if let Err(broken) = super::formats::widens(&f.fields, &next.fields) {
            return Err(AppError::validation(
                "other modules use this type: add an optional field, or open another topic",
                json!({"field": "blueprint.formats", "reason": "type_in_use", "kind": f.kind,
                       "broken": broken}),
            ));
        }
    }
    Ok(())
}

/// A module that lets go of the type it brought leaves it to the workspace: whoever else writes
/// or reads it goes on as before.
fn keep_type(r: &mut Registry, at: usize, topic: &str) {
    let b = &mut r.modules[at].blueprint;
    if b.consumes.iter().chain(&b.produces).any(|k| k == topic) {
        return;
    }
    let Some(i) = b.formats.iter().position(|f| f.kind == topic) else {
        return;
    };
    let format = b.formats.remove(i);
    if !r.types.iter().any(|t| t.key == topic) {
        r.types.push(TypeDef {
            key: format.kind,
            label: String::new(),
            description: String::new(),
            fields: format.fields,
        });
    }
}

//! The views of the map (spec #698): one line of work alone, out of the whole map.
//!
//! - A **found** view follows what really went along the lines in the last
//!   [`super::flow::MOVED_DAYS`] days, from a module nothing reaches to every module its records
//!   reach. It names no module: it reads the map only.
//! - A **saved** view is a name and the modules somebody chose, kept in the module registry, the
//!   same for everybody and on every device.
//!
//! Use case: `flow.view_save`; it answers the map after (`flow.graph`), whose `views` carry both.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Deps;
use super::flow::{self, Edge, GraphOut, Node};
use super::modules::{self, Registry};
use crate::ctx::Ctx;
use crate::error::AppError;
use jt_tenancy::Permission;

/// At most this many views a workspace keeps.
pub const MAX_VIEWS: usize = 30;
/// The longest name of a view.
const NAME_MAX: usize = 60;

/// A view somebody saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDef {
    pub name: String,
    pub module_ids: Vec<String>,
}

/// One line of work on the map.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ViewOut {
    /// What a found one is called by is its first module's name.
    pub name: String,
    /// The installed modules in it: a found one's in the order the work goes.
    pub module_ids: Vec<String>,
    /// Somebody saved it; else it was found from what really passes.
    pub saved: bool,
}

/// The views of the map: the found ones, then the saved ones. A found one somebody saved is
/// listed once, under the name they gave it.
pub(crate) fn listed(r: &Registry, nodes: &[Node], edges: &[Edge]) -> Vec<ViewOut> {
    let installed: BTreeSet<&str> = nodes
        .iter()
        .filter(|n| n.installed)
        .map(|n| n.id.as_str())
        .collect();
    let saved: Vec<ViewOut> = r
        .views
        .iter()
        .map(|v| ViewOut {
            name: v.name.clone(),
            module_ids: v
                .module_ids
                .iter()
                .filter(|id| installed.contains(id.as_str()))
                .cloned()
                .collect(),
            saved: true,
        })
        .collect();
    let set = |v: &ViewOut| v.module_ids.iter().cloned().collect::<BTreeSet<_>>();
    let mut views = found(nodes, edges);
    // Kept under its own name, it stays one entry also once its work reaches further.
    let grown =
        |s: &ViewOut, f: &ViewOut| s.name == f.name && s.module_ids.first() == f.module_ids.first();
    views.retain(|f| !saved.iter().any(|s| set(s) == set(f) || grown(s, f)));
    views.extend(saved);
    views
}

/// The lines of work records really went along.
fn found(nodes: &[Node], edges: &[Edge]) -> Vec<ViewOut> {
    let here: Vec<&Node> = nodes
        .iter()
        .filter(|n| n.installed && !n.required)
        .collect();
    let is_here = |id: &str| here.iter().any(|n| n.id == id);
    let passed: Vec<&Edge> = edges
        .iter()
        .filter(|e| e.moved.unwrap_or(0) > 0 && e.from != e.to)
        .filter(|e| is_here(&e.from) && is_here(&e.to))
        .collect();
    // What only takes back what came of the work (a report of the results) starts no line of it.
    let closes = |id: &str| {
        let mut fed = passed.iter().filter(|e| e.to == id).peekable();
        fed.peek().is_some() && fed.all(|e| e.feedback)
    };
    let on: Vec<&Edge> = passed
        .iter()
        .copied()
        .filter(|e| !e.feedback && !closes(&e.from))
        .collect();
    let walk = |start: &str| {
        let mut ids = vec![start.to_owned()];
        let mut i = 0;
        while let Some(at) = ids.get(i).cloned() {
            for e in on.iter().filter(|e| e.from == at) {
                if !ids.contains(&e.to) {
                    ids.push(e.to.clone());
                }
            }
            i += 1;
        }
        ids
    };
    let mut views = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut take = |n: &Node, seen: &mut BTreeSet<String>| {
        let module_ids = walk(&n.id);
        seen.extend(module_ids.iter().cloned());
        views.push(ViewOut {
            name: n.name.clone(),
            module_ids,
            saved: false,
        });
    };
    let gives = |id: &str| on.iter().any(|e| e.from == id);
    for n in &here {
        if gives(&n.id) && !on.iter().any(|e| e.to == n.id) {
            take(n, &mut seen);
        }
    }
    // Work that goes round has no first module: the map's first one of them stands for it.
    for n in &here {
        if gives(&n.id) && !seen.contains(&n.id) {
            take(n, &mut seen);
        }
    }
    views
}

/// `flow.view_save`: keeps a view, changes one, or takes it away.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewInput {
    /// The view's name; a name not kept yet opens a new one.
    pub name: String,
    /// The name it has from now on.
    #[serde(default)]
    pub new_name: Option<String>,
    /// Its modules, installed ones; needed for a new one. A module of it that is not installed
    /// now keeps its place and is seen again once it is.
    #[serde(default)]
    pub module_ids: Option<Vec<String>>,
    /// Takes the view away; the modules stay as they are.
    #[serde(default)]
    pub remove: bool,
}

fn refused(field: &str, reason: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field": field, "reason": reason}))
}

fn named(field: &str, v: &str) -> Result<String, AppError> {
    let v = v.trim();
    if v.is_empty() || v.chars().count() > NAME_MAX || v.chars().any(char::is_control) {
        return Err(refused(field, "bad_name", "1 to 60 characters on one line"));
    }
    Ok(v.to_owned())
}

fn gone() -> AppError {
    AppError::not_found("no such view: flow.graph lists them under views")
}

fn here(r: &Registry, id: &str) -> bool {
    r.modules
        .iter()
        .any(|m| m.installed && m.blueprint.id == *id)
}

/// The modules of a view as they are kept: installed ones, each once.
fn chosen(r: &Registry, ids: Vec<String>) -> Result<Vec<String>, AppError> {
    if ids.is_empty() {
        return Err(refused(
            "module_ids",
            "required",
            "name at least one module",
        ));
    }
    let mut seen = BTreeSet::new();
    for id in &ids {
        if !here(r, id) {
            return Err(refused(
                "module_ids",
                "not_installed",
                &format!("{id} is not installed here: install it first or leave it out"),
            ));
        }
        if !seen.insert(id) {
            return Err(refused(
                "module_ids",
                "twice",
                &format!("{id} is in the list twice: name each module once"),
            ));
        }
    }
    Ok(ids)
}

/// Saves a view, the same for everybody; answers the map after. Needs `capabilities.manage`.
pub async fn view_save(deps: &Deps, ctx: &Ctx, input: ViewInput) -> Result<GraphOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let name = named("name", &input.name)?;
    let new_name = input
        .new_name
        .as_deref()
        .map(|n| named("new_name", n))
        .transpose()?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let at = r.views.iter().position(|v| v.name == name);
    if input.remove {
        let at = at.ok_or_else(gone)?;
        r.views.remove(at);
        modules::save(repos.as_mut(), ctx, &r, "flow.view_removed", &name).await?;
        repos.commit().await?;
        return flow::graph(deps, ctx).await;
    }
    let ids = input.module_ids.map(|ids| chosen(&r, ids)).transpose()?;
    if let Some(n) = new_name.as_ref().filter(|n| **n != name)
        && r.views.iter().any(|v| v.name == *n)
    {
        return Err(refused(
            "new_name",
            "taken",
            "another view has this name: choose another, or change that view instead",
        ));
    }
    if new_name.is_some() && at.is_none() {
        return Err(gone());
    }
    let kept = new_name.unwrap_or_else(|| name.clone());
    let away: BTreeSet<String> = r
        .views
        .iter()
        .flat_map(|v| &v.module_ids)
        .filter(|id| !here(&r, id))
        .cloned()
        .collect();
    match at {
        Some(i) => {
            let v = &mut r.views[i];
            v.name = kept.clone();
            if let Some(mut ids) = ids {
                ids.extend(v.module_ids.iter().filter(|id| away.contains(*id)).cloned());
                v.module_ids = ids;
            }
        }
        None => {
            let ids = ids
                .ok_or_else(|| refused("module_ids", "required", "a new view needs its modules"))?;
            if r.views.len() >= MAX_VIEWS {
                return Err(refused("name", "too_many", "too many views: take one away"));
            }
            r.views.push(ViewDef {
                name: kept.clone(),
                module_ids: ids,
            });
        }
    }
    modules::save(repos.as_mut(), ctx, &r, "flow.view_saved", &kept).await?;
    repos.commit().await?;
    flow::graph(deps, ctx).await
}

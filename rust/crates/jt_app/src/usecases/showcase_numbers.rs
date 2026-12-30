//! How the showcase grows, in numbers (spec #708): in how many businesses each module of it is,
//! and when it came. Counted over every active business and told to every business, so only counts
//! leave here: never who has a module.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use jt_tenancy::{Permission, WorkspaceId};

use super::connector::public_url;
use super::modules::{self, Blueprint};
use super::{Deps, outside};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::showcase::Taking;

/// What counts as lately.
pub const LATELY: Duration = Duration::days(7);

/// How many weeks of growth are told.
pub const WEEKS: i32 = 8;

/// A module of the showcase: Jeeta's own (`module_id`) or one a business offers (`offer_id`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Counted {
    pub module_id: Option<String>,
    pub offer_id: Option<Uuid>,
    pub name: String,
    /// The business that offers it; `None` for Jeeta's own.
    pub maker: Option<String>,
    /// In how many active businesses it is. One that only tries it, that gave it back, or that
    /// made it does not count.
    pub businesses: i64,
    /// How many of them took it in the last [`LATELY`]; `None` for Jeeta's own, whose day of
    /// installation is not kept.
    pub lately: Option<i64>,
    /// When it was first listed; `None` for Jeeta's own.
    #[serde(with = "time::serde::rfc3339::option")]
    pub since: Option<OffsetDateTime>,
    /// How it grew, told to its maker only: how many of the businesses that have it had it at the
    /// end of each of the last [`WEEKS`], this one last. Empty for everything else.
    pub weeks: Vec<i64>,
    /// The address of its page, to send to someone; they read it once signed in.
    pub link: Option<String>,
}

/// Work that flows wait for and nobody has made a module for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Wanted {
    /// The topic they listen to: one of a module on the showcase, never a business's own.
    pub kind: String,
    /// In how many active businesses a module listens to it and nothing writes it. What a
    /// business only tries does not wait; what it made itself does.
    pub businesses: i64,
    /// The modules on the showcase that listen to it, by name, wherever they are installed.
    pub waited_by: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct NumbersOut {
    /// The one in the most businesses first.
    pub modules: Vec<Counted>,
    /// The one most businesses wait for first.
    pub wanted: Vec<Wanted>,
}

/// The numbers of everything on the showcase. Needs `workspace.read`.
pub async fn numbers(deps: &Deps, ctx: &Ctx) -> Result<NumbersOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut platform = deps.uow.platform().await?;
    let listed = platform.showcase_listed().await?;
    let used = platform.showcase_use().await?;
    drop(platform);

    let link = |id: &str| {
        public_url(deps.apps.as_ref(), &format!("/showcase/{id}"))
            .ok()
            .map(String::from)
    };
    let jeetas = modules::resolve(None)?.modules;
    let mut wanted = open_work(
        jeetas
            .iter()
            .map(|m| &m.blueprint)
            .chain(listed.iter().map(|(_, v)| &v.package.blueprint)),
    );
    let mut installed: HashMap<String, i64> = HashMap::new();
    let mut runs: HashSet<(WorkspaceId, String)> = HashSet::new();
    for (workspace, registry) in used.registries {
        // One business's registry that cannot be read never hides the numbers from all of them.
        let registry = match modules::resolve(registry) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(%workspace, error = %e, "module registry left out of the numbers");
                continue;
            }
        };
        let outside = outside::nodes(&registry);
        let here: Vec<&Blueprint> = (registry.modules.iter().filter(|m| m.installed))
            .chain(&outside)
            .map(|m| &m.blueprint)
            .collect();
        let tries = |id: &str| {
            (used.takings.iter()).any(|t| {
                t.workspace_id == workspace && t.module_id == id && t.trial_until.is_some()
            })
        };
        runs.extend(here.iter().map(|b| (workspace, b.id.clone())));
        for w in &mut wanted {
            let waits = (here.iter()).any(|b| b.consumes.contains(&w.kind) && !tries(&b.id));
            let comes = here.iter().any(|b| b.produces.contains(&w.kind));
            w.businesses += i64::from(waits && !comes);
        }
        for b in here.iter().filter(|b| b.builtin) {
            *installed.entry(b.id.clone()).or_default() += 1;
        }
    }
    wanted.retain(|w| w.businesses > 0);
    wanted.sort_by(|a, b| (b.businesses, &a.kind).cmp(&(a.businesses, &b.kind)));
    let mut out: Vec<Counted> = jeetas
        .into_iter()
        // Every business has a required one: it is not the showcase's to add.
        .filter(|m| !m.required)
        .map(|m| Counted {
            businesses: installed.get(&m.blueprint.id).copied().unwrap_or(0),
            name: m.blueprint.name,
            link: link(&m.blueprint.id),
            weeks: Vec::new(),
            module_id: Some(m.blueprint.id),
            offer_id: None,
            maker: None,
            lately: None,
            since: None,
        })
        .collect();
    for (offer, version) in listed {
        // Taken out of the flow, or its code not started yet, it is not there.
        let has = |t: &&Taking| {
            t.offer_id == offer.id
                && t.trial_until.is_none()
                && runs.contains(&(t.workspace_id, t.module_id.clone()))
        };
        let taken = || used.takings.iter().filter(has);
        let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        out.push(Counted {
            module_id: None,
            offer_id: Some(offer.id),
            name: version.title,
            maker: Some(version.seller_name),
            businesses: count(taken().count()),
            lately: Some(count(
                taken().filter(|t| t.taken_at > ctx.now - LATELY).count(),
            )),
            weeks: (0..WEEKS)
                .rev()
                .filter(|_| offer.workspace_id == ctx.workspace_id)
                .map(|ago| ctx.now - Duration::weeks(i64::from(ago)))
                .map(|end| count(taken().filter(|t| t.taken_at <= end).count()))
                .collect(),
            link: link(&offer.id.to_string()),
            since: used.first_listed.get(&offer.id).copied(),
        });
    }
    out.sort_by(|a, b| (b.businesses, &a.name).cmp(&(a.businesses, &b.name)));
    Ok(NumbersOut {
        modules: out,
        wanted,
    })
}

/// The topics a module on the showcase listens to and none of them writes, nobody counted yet.
fn open_work<'a>(shown: impl Iterator<Item = &'a Blueprint> + Clone) -> Vec<Wanted> {
    let mut open: Vec<Wanted> = Vec::new();
    for b in shown.clone() {
        for kind in &b.consumes {
            if shown.clone().any(|b| b.produces.contains(kind)) {
                continue;
            }
            match open.iter_mut().find(|w| w.kind == *kind) {
                Some(w) => w.waited_by.push(b.name.clone()),
                None => open.push(Wanted {
                    kind: kind.clone(),
                    businesses: 0,
                    waited_by: vec![b.name.clone()],
                }),
            }
        }
    }
    open
}

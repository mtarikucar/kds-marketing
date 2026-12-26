//! What a person does first in a module, one step at a time (owner 2026-12-25: "in every module
//! people don't know what to do"). Each module declares its steps and what proves each one done;
//! the proof is always a record the module keeps, never a box somebody ticked, so a step done
//! another way (by an agent, on another screen) is skipped by itself and a person who left halfway
//! goes on where they stopped.
//!
//! One answer ([`guide`]) is read by the module's screen, the side menu and the agents. A module
//! already in use, or one whose steps a person closed ([`close`]), has no first steps left.

use super::modules::{self, CONTENT, IDEAS, MATERIALS, RESULTS, SALES, SOCIAL, STRATEGY};
use super::{Deps, ledger_entry, results};
use crate::{ctx::Ctx, error::AppError, ports::GuideFacts};
use jt_capability::missing_requirements;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The module rule ([`modules::ModuleConfig::rules`]) that keeps a person's choice to open the
/// module without its first steps.
const CLOSED: &str = "guide_closed";

/// The step that connects an account, in every module that works through one.
const CONNECT: &str = "connect";

/// One step: its key (the panel's words and form go by it) and the records that prove it.
struct Step {
    key: &'static str,
    done: fn(&GuideFacts) -> bool,
}

const fn step(key: &'static str, done: fn(&GuideFacts) -> bool) -> Step {
    Step { key, done }
}

/// A module's way to its first result.
struct Path {
    module: &'static str,
    /// The account the module works through, as a requirement line. None for a module that works without one.
    account: Option<&'static str>,
    /// Who can take the steps: a member without all of them is not sent through them.
    needs: &'static [Permission],
    /// At most four.
    steps: &'static [Step],
    /// Whether the module works already, whatever its steps say: the steps are for starting, and
    /// nobody who works in a module is taken back to its start.
    in_use: fn(&GuideFacts) -> bool,
}

fn enough(n: u32) -> bool {
    n >= GuideFacts::ENOUGH
}

const PATHS: &[Path] = &[
    Path {
        module: STRATEGY,
        account: None,
        needs: &[Permission::TeamManage],
        steps: &[
            step("about", |f| f.card_about > 0),
            step("products", |f| f.card_products > 0),
        ],
        in_use: |f| enough(f.cards),
    },
    Path {
        module: IDEAS,
        account: None,
        needs: &[Permission::ContentManage],
        steps: &[
            step("write", |f| f.ideas > 0),
            step("start", |f| f.ideas_started > 0),
        ],
        in_use: |f| enough(f.ideas),
    },
    Path {
        module: MATERIALS,
        account: None,
        needs: &[Permission::MaterialsWork],
        steps: &[
            step("upload", |f| f.materials > 0),
            step("permit", |f| f.materials_shareable > 0),
        ],
        in_use: |f| enough(f.materials),
    },
    Path {
        module: CONTENT,
        account: None,
        needs: &[Permission::ContentManage, Permission::MaterialsWork],
        steps: &[
            step("tell", |f| f.contents > 0),
            step("make", |f| f.contents_made > 0),
        ],
        in_use: |f| enough(f.contents),
    },
    Path {
        module: "prospects",
        account: None,
        needs: &[Permission::ProspectsWork],
        steps: &[
            step("seek", |f| f.prospects > 0 || f.research_tasks > 0),
            step("find", |f| f.prospects > 0),
            step("decide", |f| f.prospects_decided > 0),
        ],
        in_use: |f| enough(f.prospects),
    },
    Path {
        module: SALES,
        account: None,
        needs: &[Permission::InboxManage, Permission::InboxWork],
        steps: &[
            step("stages", |f| f.sales_stages > 0),
            step("order", |f| f.orders > 0),
            step("pay", |f| f.orders_paid > 0),
        ],
        in_use: |f| enough(f.orders),
    },
    Path {
        module: RESULTS,
        account: None,
        needs: &[Permission::FlowWork],
        steps: &[
            step("goal", |f| f.results_goal > 0),
            step("add", |f| f.results > 0),
        ],
        in_use: |f| enough(f.results),
    },
    Path {
        module: SOCIAL,
        account: Some("social_account"),
        needs: &[
            Permission::CapabilitiesManage,
            Permission::SocialWork,
            Permission::MaterialsWork,
        ],
        steps: &[
            step(CONNECT, |f| f.account > 0),
            step("compose", |f| f.posts_planned > 0 || f.posts_published > 0),
            step("day", |f| f.posts_published > 0),
        ],
        // An agent's plan counts as well: the calendar has something to show, so it opens on it.
        in_use: |f| enough(f.posts_planned) || (f.account > 0 && enough(f.ideas)),
    },
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StepOut {
    pub key: &'static str,
    pub done: bool,
}

/// How far a module is on its way to its first result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModuleGuide {
    pub module: &'static str,
    /// What its account may be, as a requirement line (kinds and groups joined by `|`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<&'static str>,
    pub steps: Vec<StepOut>,
    /// The step to take now; none once the first steps are over.
    pub next: Option<&'static str>,
    /// A person chose to work without the steps left.
    pub closed: bool,
    /// Whether the caller may take the steps.
    pub yours: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuideOut {
    /// The installed modules that have first steps.
    pub modules: Vec<ModuleGuide>,
}

fn walk(path: &Path, facts: &GuideFacts, closed: bool, yours: bool) -> ModuleGuide {
    let steps: Vec<StepOut> = path
        .steps
        .iter()
        .map(|s| StepOut {
            key: s.key,
            done: (s.done)(facts),
        })
        .collect();
    let next = if closed || (path.in_use)(facts) {
        None
    } else {
        steps.iter().find(|s| !s.done).map(|s| s.key)
    };
    ModuleGuide {
        module: path.module,
        account: path.account,
        steps,
        next,
        closed,
        yours,
    }
}

/// `modules.guide`: each installed module's first steps, what is done and what comes next.
pub async fn guide(deps: &Deps, ctx: &Ctx) -> Result<GuideOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let registry = modules::load(repos.as_mut()).await?;
    let mut facts = repos.workspace().guide_facts().await?;
    facts.results = results::named_sources(repos.as_mut(), ctx.now).await?;
    let caps = modules::capability_states(repos.as_mut()).await?;
    let caps: Vec<_> = caps.iter().map(|(k, s)| (k.as_str(), *s)).collect();
    Ok(GuideOut {
        modules: PATHS
            .iter()
            .filter_map(|path| {
                let m = registry
                    .modules
                    .iter()
                    .find(|m| m.installed && m.blueprint.id == path.module)?;
                let closed = m.config.rules.contains_key(CLOSED);
                let yours = path.needs.iter().all(|p| ctx.require(*p).is_ok());
                let mut facts = facts.clone();
                facts.account = path
                    .account
                    .is_some_and(|line| missing_requirements([line], &caps).is_empty())
                    .into();
                Some(walk(path, &facts, closed, yours))
            })
            .collect(),
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseInput {
    /// `false` brings the steps back.
    pub closed: bool,
}

/// `modules.guide_close`: a person opens a module without the steps left, or takes them back.
/// Whoever may take the steps may leave them: it changes what the screen opens on, nothing else.
pub async fn close(
    deps: &Deps,
    ctx: &Ctx,
    module: &str,
    input: CloseInput,
) -> Result<GuideOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let path = PATHS
        .iter()
        .find(|p| p.module == module)
        .ok_or_else(|| AppError::not_found("the module has no first steps"))?;
    for p in path.needs {
        ctx.require(*p)?;
    }
    {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        repos.workspace().lock().await?;
        let mut registry = modules::load(repos.as_mut()).await?;
        let m = registry
            .modules
            .iter_mut()
            .find(|m| m.installed && m.blueprint.id == module)
            .ok_or_else(|| AppError::not_found("module is not installed"))?;
        if m.config.rules.contains_key(CLOSED) != input.closed {
            if input.closed {
                m.config.rules.insert(CLOSED.into(), 1);
            } else {
                m.config.rules.remove(CLOSED);
            }
            // The module's revision stays: an open settings form is not made stale by it.
            modules::save_quiet(repos.as_mut(), &registry).await?;
            repos
                .ledger()
                .append(ledger_entry(
                    ctx,
                    "modules.guide_closed",
                    "workspace",
                    ctx.workspace_id,
                    json!({"module_id": module, "closed": input.closed}),
                )?)
                .await?;
            repos.commit().await?;
        }
    }
    guide(deps, ctx).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(module: &str) -> &'static Path {
        PATHS.iter().find(|p| p.module == module).unwrap()
    }

    #[test]
    fn a_path_is_short_and_belongs_to_a_module_of_the_catalog() {
        let catalog = modules::catalog();
        for p in PATHS {
            assert!((1..=4).contains(&p.steps.len()), "{}", p.module);
            assert!(catalog.iter().any(|b| b.id == p.module), "{}", p.module);
            // Nothing recorded: the first step is next.
            let g = walk(p, &GuideFacts::default(), false, true);
            assert_eq!(g.next, Some(p.steps[0].key), "{}", p.module);
            assert!(walk(p, &GuideFacts::default(), true, true).next.is_none());
        }
    }

    #[test]
    fn the_calendar_opens_on_an_agents_plan() {
        let mut f = GuideFacts {
            account: 1,
            ideas: GuideFacts::ENOUGH,
            ..Default::default()
        };
        assert_eq!(walk(path(SOCIAL), &f, false, true).next, None);
        // Without an account nothing can go out: that is still the first thing asked.
        f.account = 0;
        assert_eq!(walk(path(SOCIAL), &f, false, true).next, Some(CONNECT));
    }

    #[test]
    fn a_step_done_another_way_is_skipped() {
        // An agent put the prospect in: nobody is asked whom they seek.
        let f = GuideFacts {
            prospects: 1,
            ..Default::default()
        };
        assert_eq!(
            walk(path("prospects"), &f, false, true).next,
            Some("decide")
        );
        // The last is done, the first is not: the first is still asked.
        let f = GuideFacts {
            card_products: 1,
            cards: 1,
            ..Default::default()
        };
        assert_eq!(walk(path(STRATEGY), &f, false, true).next, Some("about"));
    }

    #[test]
    fn a_module_in_use_has_no_first_steps() {
        let f = GuideFacts {
            ideas: GuideFacts::ENOUGH,
            ..Default::default()
        };
        let g = walk(path(IDEAS), &f, false, true);
        assert!(g.next.is_none());
        assert!(!g.steps[1].done, "what was never done is not said to be");
    }
}

//! The agents' prospecting playbook (spec §3.8, Appendix A; §7.1 `prospects.playbook`) and the
//! pool's pending work (spec §3.17: `research_due`, `prospects_to_score`,
//! `prospects_to_promote`).

use jt_prospects::{KeyKind, ResearchTaskId};
use jt_strategy::{IcpEntry, Rubric, StrategyVersion};
use jt_tenancy::Permission;
use serde::Serialize;
use time::format_description::well_known::Rfc3339;

use super::{leads_policy, rubric_digest};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::usecases::research::{open_tasks, prospecting_on, remaining};
use crate::usecases::{Deps, hours};

/// The workspace's daily numbers, in its local day.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Caps {
    /// The IANA time zone the day counts in.
    pub timezone: String,
    /// The most prospects the workspace records a local day.
    pub daily_prospects: u32,
    /// Prospects recorded today.
    pub recorded_today: u32,
    /// The most prospects promoted a local day.
    pub max_promotions_per_day: u16,
    /// When the day's counts start again.
    pub resets_at: String,
}

/// What an open task may still record today.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TaskRemaining {
    pub task_id: ResearchTaskId,
    /// The ICP entry the task serves: a standing task's, the one an ad-hoc task names.
    pub icp_key: Option<String>,
    pub remaining: u32,
}

/// The pool's retention, in days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Retention {
    pub rejected: u16,
    pub unpromoted: u16,
    pub rejected_memory: u16,
}

/// Which values the do-not-contact list holds and which only flag (spec D28).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BlocklistRules {
    /// Hashed onto the list; a hit refuses a write.
    pub listed: Vec<KeyKind>,
    /// Never listed; a match with a live prospect is a flag, never a refusal.
    pub flagged: Vec<KeyKind>,
}

/// The playbook's workspace section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlaybookWorkspace {
    /// Whether the knowledge base says whom to seek (ICP entries): standing tasks come from it.
    /// Without it an ad-hoc task's brief says whom, and the basic rubric scores.
    pub prospecting_on: bool,
    pub icp: Vec<IcpEntry>,
    pub rubric: Rubric,
    /// The digest scores are sent with.
    pub rubric_digest: Option<String>,
    pub caps: Caps,
    pub remaining_today: Vec<TaskRemaining>,
    pub retention_days: Retention,
    pub blocklist_rules: BlocklistRules,
}

/// What `prospects.playbook` answers (spec §3.8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlaybookOut {
    pub version: u32,
    pub text: &'static str,
    pub workspace: PlaybookWorkspace,
    /// What the person attached to the prospect pool on the map (`jeeta_flow_module_context`
    /// of `prospects`, without tool lists): the sources this work may use, and only those.
    /// `None` when the caller may not read it.
    pub attached: Option<serde_json::Value>,
}

/// `jeeta_prospects_playbook`: the playbook's text (Appendix A, versioned) and the workspace's
/// section: the approved ICP and rubric with its digest, today's caps and every open task's
/// remaining count, the retention and the blocklist's rules.
pub async fn playbook(deps: &Deps, ctx: &Ctx) -> Result<PlaybookOut, AppError> {
    ctx.require(Permission::ProspectsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let policy = leads_policy(r.as_mut()).await?;
    let version = r.strategy().current_approved().await?;
    let on = version.as_ref().is_some_and(prospecting_on);
    let (from, to) = hours::local_day(&policy.timezone, ctx.now)?;
    let recorded_today = r.prospects().created_between(None, from, to).await?;
    let mut tasks = Vec::new();
    for t in open_tasks(r.as_mut()).await? {
        let left = remaining(r.as_mut(), &policy.timezone, &t, version.as_ref(), ctx.now).await?;
        tasks.push(TaskRemaining {
            task_id: t.id,
            icp_key: t.kind.icp_key().map(str::to_owned),
            remaining: left,
        });
    }
    let rubric = version
        .as_ref()
        .map_or_else(Rubric::basic, super::rubric_in_force);
    let prospecting = version.map(|v| v.sections.prospecting).unwrap_or_default();
    let p = &policy.prospects;
    drop(r);
    let attached = crate::usecases::flow_context::module_context(
        deps,
        ctx,
        crate::usecases::flow_context::ContextInput {
            module_id: "prospects".to_owned(),
            tools: Some(false),
        },
    )
    .await
    .ok()
    .and_then(|c| serde_json::to_value(c).ok());
    Ok(PlaybookOut {
        version: jt_prospects::playbook::PLAYBOOK_VERSION,
        text: jt_prospects::playbook::TEXT,
        workspace: PlaybookWorkspace {
            prospecting_on: on,
            rubric_digest: Some(rubric_digest(&rubric)),
            icp: prospecting.icp,
            rubric,
            caps: Caps {
                timezone: policy.timezone.clone(),
                daily_prospects: jt_prospects::MAX_DAILY_PROSPECTS,
                recorded_today,
                max_promotions_per_day: p.max_promotions_per_day,
                resets_at: to.format(&Rfc3339).unwrap_or_default(),
            },
            remaining_today: tasks,
            retention_days: Retention {
                rejected: p.rejected_retention_days,
                unpromoted: p.unpromoted_retention_days,
                rejected_memory: p.rejected_memory_days,
            },
            blocklist_rules: BlocklistRules {
                listed: KeyKind::ALL.iter().copied().filter(|k| k.hard()).collect(),
                flagged: KeyKind::ALL.iter().copied().filter(|k| !k.hard()).collect(),
            },
        },
        attached,
    })
}

/// The pool's pending work for a caller holding `prospects.work`, under the approved `version`
/// (its rubric, or the basic one): each open task that may still record today, and how many
/// `new` prospects have no score under the current rubric, and how many qualified ones wait for
/// promotion.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PoolPending {
    pub research_due: Vec<(ResearchTaskId, u32)>,
    pub to_score: u32,
    pub to_promote: u32,
}

/// [`PoolPending`] in the caller's bundle.
pub async fn pending_in(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    version: &StrategyVersion,
) -> Result<PoolPending, AppError> {
    let policy = leads_policy(r).await?;
    let mut research_due = Vec::new();
    for t in open_tasks(r).await? {
        let left = remaining(r, &policy.timezone, &t, Some(version), ctx.now).await?;
        if left > 0 {
            research_due.push((t.id, left));
        }
    }
    let digest = rubric_digest(&super::rubric_in_force(version));
    Ok(PoolPending {
        research_due,
        to_score: r.prospects().count_unscored(&digest).await?,
        to_promote: r.prospects().count_qualified_unpromoted().await?,
    })
}

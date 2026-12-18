//! A module as a unit an agent sits in (owner 2026-12-17: "when I connect Codex to the
//! materials library it must understand from there that it is a photo content agent and that it
//! can take photos from there, and carry on"; any agent or any source, no code per agent).
//!
//! Three things make a module a unit rather than a label:
//!
//! - **Its tools.** Each builtin module declares the MCP tools that do its job
//!   ([`MODULE_TOOLS`]); a few tools every agent needs wherever it sits ([`SHARED_TOOLS`]); the
//!   rest run the workspace itself ([`ADMIN_TOOLS`]: keys, roles, connections, the map) and are
//!   no module's work. Every tool of the catalog is in at least one of the three (a test holds
//!   it), so a new tool cannot be added without saying whose it is. [`modules_of_tool`] answers
//!   from this declaration; nothing guesses a module from a tool's name any more.
//! - **Its seat.** The module's worker place, defined by the module's contract and not by what
//!   fills it (owner 2026-12-17: "later I may swap that agent for an API"): a person puts a
//!   holder in it by linking the holder's box to the module's box on the map (`flow.wire`;
//!   [`ModuleConfig::seat`]). A holder is any box the map draws as a worker or a source:
//!   `agent:<key id>` (an API key or an OAuth connection) or `src:<capability id>` (an API, an
//!   MCP server, any source). A seated agent is that
//!   module's worker: the module's work is offered to its seated agents only, the agent is told
//!   where it sits the moment it connects ([`instructions`]), its tool list holds the shared
//!   tools and its modules' tools only, and its pending work only its modules' items.
//!   An agent seated nowhere keeps working as before: every tool its permissions allow.
//! - **Its contract**, read in one call ([`seat`], `agent.seat`): for each module the agent sits
//!   in, its job (description, the steps, the person's note), what is attached to it (sources),
//!   what flows in and where its output goes, its tools, and its pending work.
//!
//! [`ModuleConfig::seat`]: super::modules::ModuleConfig::seat

use std::collections::BTreeSet;

use jt_tenancy::{AgentConnectionId, ApiKeyId, Permission};
use serde::Serialize;

use super::Deps;
use super::flow_context::{self, ContextInput, ContextOut};
use super::modules::{self, WorkspaceModule};
use super::work::{self, WorkItem, WorkKind};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;

/// Tools every agent uses wherever it sits: who it is, where it sits, what waits, the knowledge
/// base, the map's records and attached sources, and the uploads every producing module needs.
pub const SHARED_TOOLS: &[&str] = &[
    "jeeta.agent.whoami",
    "jeeta.agent.seat",
    "jeeta.workspace.info",
    "jeeta.work.pending",
    "jeeta.work.checkin",
    "jeeta.work.set_checkin_interval",
    "jeeta.modules.list",
    "jeeta.flow.graph",
    "jeeta.flow.module_context",
    "jeeta.flow.records",
    "jeeta.flow.emit",
    "jeeta.flow.ack",
    "jeeta.flow.source_call",
    "jeeta.strategy.get",
    "jeeta.strategy.knowledge_get",
    "jeeta.strategy.note_claim",
    "jeeta.strategy.note_file",
    "jeeta.strategy.note_release",
    "jeeta.strategy.proposal_create",
    "jeeta.capability.list",
    "jeeta.capability.get",
    "jeeta.capability.declare",
    "jeeta.capability.verify",
    "jeeta.studio.file_upload",
    "jeeta.studio.file_upload_link",
];

/// Tools that run the workspace itself rather than a module's job: keys, roles and the team,
/// billing, the connections and the map. An agent seated on a module does not list them.
pub const ADMIN_TOOLS: &[&str] = &[
    "jeeta.agents.*",
    "jeeta.api_keys.*",
    "jeeta.roles.*",
    "jeeta.team.*",
    "jeeta.billing.*",
    "jeeta.ledger.*",
    "jeeta.connector.*",
    "jeeta.capability.*",
    "jeeta.modules.*",
    "jeeta.flow.wire",
    "jeeta.flow.runner_set",
    "jeeta.devices.pair_approve",
];

/// Each builtin module's own tools. An entry ending in `.*` is a whole namespace; the others
/// are exact names. A tool may serve more than one module.
pub const MODULE_TOOLS: &[(&str, &[&str])] = &[
    (modules::STRATEGY, &["jeeta.strategy.*"]),
    (
        "inbox",
        &[
            "jeeta.inbox.*",
            "jeeta.events.*",
            "jeeta.distribution.*",
            "jeeta.devices.*",
        ],
    ),
    (
        modules::REPLIES,
        &[
            "jeeta.inbox.context",
            "jeeta.inbox.public_approve",
            "jeeta.inbox.public_delete",
            "jeeta.inbox.public_discard",
            "jeeta.inbox.public_hide",
            "jeeta.inbox.public_mark_handled",
            "jeeta.inbox.reply",
            "jeeta.inbox.hand_to_agent",
            "jeeta.social.own_posts",
            "jeeta.social.own_post_image",
        ],
    ),
    (
        "people",
        &[
            "jeeta.inbox.people_create",
            "jeeta.inbox.people_erase",
            "jeeta.inbox.people_get",
            "jeeta.inbox.people_search",
            "jeeta.inbox.people_set_kind",
            "jeeta.inbox.identities_add",
            "jeeta.inbox.merges_apply",
            "jeeta.inbox.merges_list",
            "jeeta.inbox.merges_refuse",
            "jeeta.inbox.merges_undo",
        ],
    ),
    (
        modules::MATERIALS,
        &[
            "jeeta.studio.material_add",
            "jeeta.studio.material_analysis_claim",
            "jeeta.studio.material_analysis_complete",
            "jeeta.studio.material_analysis_fail",
            "jeeta.studio.material_analysis_retry",
            "jeeta.studio.material_get",
            "jeeta.studio.material_intelligence_get",
            "jeeta.studio.material_intelligence_list",
            "jeeta.studio.material_preview",
            "jeeta.studio.material_production_claim",
            "jeeta.studio.material_production_complete",
            "jeeta.studio.material_production_fail",
            "jeeta.studio.material_production_list",
            "jeeta.studio.material_tag",
            "jeeta.studio.materials_list",
            "jeeta.studio.olay_create",
            "jeeta.studio.olay_get",
            "jeeta.studio.olay_update",
            "jeeta.studio.olays_list",
            "jeeta.studio.shoot_list",
            "jeeta.studio.shoot_request",
            "jeeta.studio.shoot_resolve",
            "jeeta.studio.brand_get",
        ],
    ),
    (
        modules::IDEAS,
        &[
            "jeeta.studio.posts_propose",
            "jeeta.studio.post_requests",
            "jeeta.studio.trend_record",
            "jeeta.studio.hypothesis_propose",
            "jeeta.studio.learned",
            "jeeta.studio.calendar_list",
            "jeeta.studio.olays_list",
            "jeeta.studio.shoot_request",
        ],
    ),
    (
        modules::CONTENT,
        &[
            "jeeta.content.*",
            "jeeta.studio.project_*",
            "jeeta.studio.post_render",
            "jeeta.studio.post_templates",
            "jeeta.studio.posts_list",
            "jeeta.studio.brand_get",
            "jeeta.studio.brand_set",
            "jeeta.studio.materials_list",
            "jeeta.studio.material_get",
            "jeeta.studio.material_preview",
            "jeeta.studio.material_add",
            "jeeta.studio.material_production_claim",
            "jeeta.studio.material_production_complete",
            "jeeta.studio.material_production_fail",
            "jeeta.studio.material_production_list",
            "jeeta.studio.olay_get",
            "jeeta.studio.olays_list",
        ],
    ),
    (
        modules::SOCIAL,
        &[
            "jeeta.social.*",
            "jeeta.studio.calendar_list",
            "jeeta.studio.slot_*",
            "jeeta.studio.piece_submit",
            "jeeta.studio.pending",
            "jeeta.studio.approve",
            "jeeta.studio.brake",
            "jeeta.studio.overview",
            "jeeta.studio.posts_list",
        ],
    ),
    (
        modules::ADS,
        &[
            "jeeta.ads.*",
            "jeeta.budget.*",
            "jeeta.studio.adset_bind",
            "jeeta.studio.adsets_list",
            "jeeta.studio.budget_move",
            "jeeta.social.own_posts",
        ],
    ),
    (
        modules::RESULTS,
        &[
            "jeeta.studio.learned",
            "jeeta.studio.weekly_summary",
            "jeeta.studio.judgment_record",
            "jeeta.studio.ledger",
            "jeeta.studio.ledger_export",
            "jeeta.social.own_posts",
        ],
    ),
    (
        modules::DAILY,
        &["jeeta.inbox.conversations_list", "jeeta.social.own_posts"],
    ),
    ("prospects", &["jeeta.prospects.*", "jeeta.research.*"]),
    (
        "outreach",
        &[
            "jeeta.outreach.*",
            "jeeta.prospects.list",
            "jeeta.prospects.get",
        ],
    ),
    ("calls", &["jeeta.calls.*"]),
    (modules::DESIGN, &["jeeta.design.*"]),
];

/// Whether `tool` matches `pattern`: the same name, or a name under a `prefix*` pattern.
fn matches(pattern: &str, tool: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => tool.starts_with(prefix),
        None => pattern == tool,
    }
}

/// `tool` as the catalog names it: `jeeta.<area>.<action>`. Some clients send the names with
/// underscores for dots (`jeeta_inbox_reply`); those are read back through the catalog.
pub fn canonical(tool: &str) -> Option<&'static str> {
    if let Some(uc) = crate::catalog::by_mcp_tool(tool) {
        return uc.mcp_tool;
    }
    crate::catalog::CATALOG
        .iter()
        .filter_map(|uc| uc.mcp_tool)
        .find(|name| name.replace('.', "_") == tool)
}

/// The modules whose own tools hold `tool`, in [`MODULE_TOOLS`] order. Empty for a shared or an
/// admin tool, and for a name the catalog does not know.
pub fn modules_of_tool(tool: &str) -> Vec<&'static str> {
    let Some(name) = canonical(tool) else {
        return Vec::new();
    };
    if SHARED_TOOLS.contains(&name) {
        return Vec::new();
    }
    MODULE_TOOLS
        .iter()
        .filter(|(_, tools)| tools.iter().any(|p| matches(p, name)))
        .map(|(m, _)| *m)
        .collect()
}

/// The catalog's tools that belong to `module` ([`MODULE_TOOLS`]), in catalog order.
pub fn tools_of_module(module: &str) -> Vec<&'static str> {
    let Some((_, patterns)) = MODULE_TOOLS.iter().find(|(m, _)| *m == module) else {
        return Vec::new();
    };
    crate::catalog::CATALOG
        .iter()
        .filter_map(|uc| uc.mcp_tool)
        .filter(|name| patterns.iter().any(|p| matches(p, name)))
        .collect()
}

/// The tools of `module` under the module's own name, as its own MCP address lists them:
/// `(jeeta.<module>.<action>, catalog name)`, the action being the catalog name's last part, or
/// `<area>_<action>` where two of the module's tools end alike. The catalog names keep working.
pub fn module_names(module: &str) -> Vec<(String, &'static str)> {
    let tools = tools_of_module(module);
    let action = |t: &str| t.rsplit('.').next().unwrap_or(t).to_owned();
    tools
        .iter()
        .map(|t| {
            let a = action(t);
            let alone = tools.iter().filter(|o| action(o) == a).count() == 1;
            let name = if alone {
                a
            } else {
                let area = t.split('.').nth(1).unwrap_or_default();
                format!("{area}_{a}")
            };
            (format!("jeeta.{module}.{name}"), *t)
        })
        .collect()
}

/// The catalog name of `name` on `module`'s own address: one of its module-named tools
/// ([`module_names`]), a shared tool, or one of its tools under the catalog name. `None` for a
/// tool that is not this module's.
pub fn on_module(module: &str, name: &str) -> Option<&'static str> {
    let names = module_names(module);
    if let Some((_, t)) = names
        .iter()
        .find(|(alias, _)| alias == name || alias.replace('.', "_") == name)
    {
        return Some(t);
    }
    let t = canonical(name)?;
    (SHARED_TOOLS.contains(&t) || names.iter().any(|(_, own)| *own == t)).then_some(t)
}

/// Whether an agent sitting in `seats` lists `tool`: a shared tool, or one of its modules'.
pub fn lists(seats: &[String], tool: &str) -> bool {
    SHARED_TOOLS.contains(&tool) || seats.iter().any(|m| tools_of_module(m).contains(&tool))
}

/// The seat holder id of the agent made with `key`: the id the map draws it under.
pub fn agent_holder(key: ApiKeyId) -> String {
    format!("{AGENT_PREFIX}{}", key.as_uuid())
}

/// A seat holder that is an agent: `agent:<key id>`.
pub const AGENT_PREFIX: &str = "agent:";
/// A seat holder that is a source: `src:<capability id>`.
pub const SOURCE_PREFIX: &str = "src:";

/// Whether anyone is seated on `m`: then its work is theirs alone.
pub fn has_seats(m: &WorkspaceModule) -> bool {
    !m.config.agent_ids.is_empty() || !m.config.seat.is_empty()
}

/// Whether the agent of `connection` (made with `key`) sits on `m`.
pub fn seated(m: &WorkspaceModule, connection: AgentConnectionId, key: Option<ApiKeyId>) -> bool {
    m.config.agent_ids.contains(&connection)
        || key.is_some_and(|k| m.config.seat.contains(&agent_holder(k)))
}

/// Whether the agent of `connection` works `m`: it sits there, or nobody does.
pub fn works(m: &WorkspaceModule, connection: AgentConnectionId, key: Option<ApiKeyId>) -> bool {
    !has_seats(m) || seated(m, connection, key)
}

/// The key behind the calling agent's connection; `None` for a person or a connection gone.
pub async fn key_of(repos: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Option<ApiKeyId>, AppError> {
    match ctx.agent_connection_id {
        Some(id) => Ok(repos
            .agent_connections()
            .find(id)
            .await?
            .map(|c| c.api_key_id)),
        None => Ok(None),
    }
}

/// The installed modules the calling agent sits on, in registry order; empty for a person or an
/// agent seated nowhere.
pub async fn seats_of(repos: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Vec<String>, AppError> {
    let Some(connection) = ctx.agent_connection_id else {
        return Ok(Vec::new());
    };
    let key = key_of(repos, ctx).await?;
    seats_for(repos, connection, key).await
}

/// The installed modules the agent of `connection` (made with `key`) sits on.
pub async fn seats_for(
    repos: &mut dyn TenantRepos,
    connection: AgentConnectionId,
    key: Option<ApiKeyId>,
) -> Result<Vec<String>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    Ok(r.modules
        .iter()
        .filter(|m| m.installed && seated(m, connection, key))
        .map(|m| m.blueprint.id.clone())
        .collect())
}

/// The installed modules the key `key` sits on, whichever of its connections asks: for the
/// moment an agent connects, before it has a connection of its own in the request.
pub async fn seats_of_key(
    repos: &mut dyn TenantRepos,
    key: ApiKeyId,
) -> Result<Vec<(String, String, String)>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    Ok(r.modules
        .iter()
        .filter(|m| m.installed && m.config.seat.contains(&agent_holder(key)))
        .map(|m| {
            (
                m.blueprint.id.clone(),
                m.blueprint.name.clone(),
                m.blueprint.description.clone(),
            )
        })
        .collect())
}

/// The modules a work item is work of: an agent seated elsewhere does not see it. Empty for an
/// item that is no module's (the workspace's own connections, say).
pub fn item_modules(kind: &WorkKind) -> Vec<&'static str> {
    use crate::ports::studio::ApprovalTarget;
    use jt_knowledge::frame::DerivePart;
    match kind {
        WorkKind::StudioSlot { .. }
        | WorkKind::SocialSchedule { .. }
        | WorkKind::StudioApproval {
            target: ApprovalTarget::Slot(_),
        } => vec![modules::SOCIAL],
        WorkKind::StudioPostRequest { .. } => vec![modules::IDEAS, modules::SOCIAL],
        WorkKind::StudioBudgetMove { .. }
        | WorkKind::AdsCampaignPlan { .. }
        | WorkKind::AdsCampaignReview { .. }
        | WorkKind::AdsCampaignProposal { .. }
        | WorkKind::AdsCampaignHeld { .. }
        | WorkKind::StudioApproval {
            target: ApprovalTarget::BudgetMove(_),
        } => vec![modules::ADS],
        WorkKind::StudioShootRequest { .. } | WorkKind::StudioMaterialAnalysis { .. } => {
            vec![modules::MATERIALS]
        }
        WorkKind::StudioMaterialProduction { .. } => vec![modules::MATERIALS, modules::CONTENT],
        WorkKind::ContentArea { .. }
        | WorkKind::StudioModelsDeclare
        | WorkKind::ContentStepApproval { .. }
        | WorkKind::ContentEditConflict { .. }
        | WorkKind::ContentMaterialRequest { .. }
        | WorkKind::ContentAreaHeld { .. } => vec![modules::CONTENT],
        WorkKind::ApproveReply { .. } | WorkKind::EnableComments { .. } => {
            vec!["inbox", modules::REPLIES]
        }
        WorkKind::ReplyDue { .. }
        | WorkKind::ReopenQuestion { .. }
        | WorkKind::MergeSuggested { .. }
        | WorkKind::AnswerDeadline { .. }
        | WorkKind::TaskDue { .. }
        | WorkKind::InboundEvents { .. }
        | WorkKind::UnprocessedMessages { .. }
        | WorkKind::OwnerlessJourneys { .. }
        | WorkKind::AssignmentStalled { .. } => vec!["inbox"],
        WorkKind::KnowledgeEmpty | WorkKind::KnowledgeProposal { .. } => vec![modules::STRATEGY],
        WorkKind::KnowledgeDerive { part, .. } => match part {
            DerivePart::Posting => vec![modules::STRATEGY, modules::CONTENT, modules::IDEAS],
            DerivePart::Prospecting => vec![modules::STRATEGY, "prospects"],
        },
        WorkKind::ResearchDue { .. }
        | WorkKind::ProspectsToScore { .. }
        | WorkKind::ProspectsToPromote { .. } => vec!["prospects"],
        WorkKind::PersonalizationDue { .. }
        | WorkKind::CampaignBlocked { .. }
        | WorkKind::CampaignApproval { .. }
        | WorkKind::PromotedNotContacted { .. } => vec!["outreach"],
        WorkKind::FlowInbox { module_id, .. } => modules::catalog()
            .iter()
            .chain(std::iter::empty())
            .find(|b| &b.id == module_id)
            .map(|b| vec![static_id(&b.id)])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// A builtin module's id as a `'static` string (the ids are the constants of [`MODULE_TOOLS`]).
fn static_id(id: &str) -> &'static str {
    MODULE_TOOLS
        .iter()
        .map(|(m, _)| *m)
        .find(|m| *m == id)
        .unwrap_or("")
}

/// Whether an agent sitting in `seats` keeps `item` in its pending work: an item of one of its
/// modules, a note the owner left for any agent, or a module of its own's records.
pub fn keeps(seats: &[String], item: &WorkItem) -> bool {
    if let WorkKind::FlowInbox { module_id, .. } = &item.kind {
        return seats.contains(module_id);
    }
    if matches!(item.kind, WorkKind::KnowledgeNote { .. }) {
        return true;
    }
    item_modules(&item.kind)
        .iter()
        .any(|m| seats.iter().any(|s| s == m))
}

/// One module the agent sits on, as `agent.seat` answers it.
#[derive(Clone, Debug, Serialize)]
pub struct SeatOut {
    /// The module's job, what is attached to it, what flows in and out
    /// (`flow.module_context`, without the sources' live tool lists).
    #[serde(flatten)]
    pub context: ContextOut,
    /// The steps of the job, in order.
    pub steps: Vec<String>,
    /// The Jeeta tools that do this module's job (besides the shared ones every agent has).
    pub tools: Vec<&'static str>,
    /// What waits for this module now, most urgent first.
    pub work: Vec<WorkItem>,
}

/// An installed module, named for an agent that sits nowhere yet.
#[derive(Clone, Debug, Serialize)]
pub struct ModuleBrief {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// `agent.seat`'s answer.
#[derive(Clone, Debug, Serialize)]
pub struct SeatsOut {
    /// Whether a person seated this agent on any module.
    pub seated: bool,
    /// The modules it sits on, each with its contract and its work.
    pub seats: Vec<SeatOut>,
    /// For an agent seated nowhere: the installed modules, so it can say where it could help.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<ModuleBrief>,
    /// The tools every agent has, wherever it sits.
    pub shared_tools: &'static [&'static str],
    /// How to work, in English, for the agent.
    pub how: &'static str,
}

const HOW_SEATED: &str = "You are seated on the modules in seats: each is your job. For each, \
    read its description, steps and brief (the person's words) and do that work, using its \
    tools, its attached sources (and no other source for this module), the records in its \
    inputs (jeeta.flow.records, view inbox), and sending what you make to its outputs. Its work \
    lists what waits now; take items most urgent first. Work you cannot do (a source is out of \
    credit, a real photo is needed): say so in your answer and leave the item. Call \
    jeeta.agent.seat again at the start of every run: the person may move you.";

const HOW_UNSEATED: &str = "No person has seated you on a module yet, so you see every tool your \
    permissions allow and the workspace's whole pending work (jeeta.work.pending). A person \
    seats an agent by linking it to a module's box on the Jeeta map; then this call gives you \
    that module's job, tools, sources, inputs, outputs and work.";

/// Where the calling agent sits, and for each seat the module's job, attachments, tools and
/// pending work (`agent.seat`). Needs `workspace.read`.
pub async fn seat(deps: &Deps, ctx: &Ctx) -> Result<SeatsOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let (seats, installed) = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let seats = seats_of(repos.as_mut(), ctx).await?;
        let r = modules::resolve(repos.workspace().module_registry().await?)?;
        let installed: Vec<(String, String, String, Vec<String>)> = r
            .modules
            .iter()
            .filter(|m| m.installed)
            .map(|m| {
                (
                    m.blueprint.id.clone(),
                    m.blueprint.name.clone(),
                    m.blueprint.description.clone(),
                    m.blueprint.workflow.clone(),
                )
            })
            .collect();
        (seats, installed)
    };
    if seats.is_empty() {
        return Ok(SeatsOut {
            seated: false,
            seats: Vec::new(),
            modules: installed
                .into_iter()
                .filter(|(id, ..)| !HIDDEN.contains(&id.as_str()))
                .map(|(id, name, description, _)| ModuleBrief {
                    id,
                    name,
                    description,
                })
                .collect(),
            shared_tools: SHARED_TOOLS,
            how: HOW_UNSEATED,
        });
    }
    let pending = work::pending(deps, ctx).await?;
    let mut out = Vec::with_capacity(seats.len());
    for id in &seats {
        let steps = installed
            .iter()
            .find(|(m, ..)| m == id)
            .map(|(.., w)| w.clone())
            .unwrap_or_default();
        out.push(contract(deps, ctx, id, steps, &pending.items).await?);
    }
    Ok(SeatsOut {
        seated: true,
        seats: out,
        modules: Vec::new(),
        shared_tools: SHARED_TOOLS,
        how: HOW_SEATED,
    })
}

/// One module's contract, as whoever sits in it reads it.
async fn contract(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    steps: Vec<String>,
    pending: &[WorkItem],
) -> Result<SeatOut, AppError> {
    let context = flow_context::module_context(
        deps,
        ctx,
        ContextInput {
            module_id: id.to_owned(),
            tools: Some(false),
        },
    )
    .await?;
    let one = [id.to_owned()];
    Ok(SeatOut {
        context,
        steps,
        tools: tools_of_module(id),
        work: pending
            .iter()
            .filter(|i| keeps(&one, i) && !matches!(i.kind, WorkKind::KnowledgeNote { .. }))
            .cloned()
            .collect(),
    })
}

/// Who sits in a module's worker place, as a person sees it.
#[derive(Clone, Debug, Serialize)]
pub struct HolderOut {
    /// `agent:<key id>` or `src:<capability id>`, as the map names it.
    pub id: String,
    pub name: String,
    /// `agent` or `source`.
    pub kind: &'static str,
}

/// A module's seat for a person (`flow.module_seat`): exactly the contract an agent sitting
/// there reads from `jeeta.agent.seat`, and who sits there now.
#[derive(Clone, Debug, Serialize)]
pub struct ModuleSeatOut {
    #[serde(flatten)]
    pub seat: SeatOut,
    pub holders: Vec<HolderOut>,
    /// The tools every agent has, wherever it sits.
    pub shared_tools: &'static [&'static str],
}

/// The contract of installed module `module_id` and who sits in it, for the module's own screen
/// (`flow.module_seat`). Needs `workspace.read`.
pub async fn module_seat(
    deps: &Deps,
    ctx: &Ctx,
    module_id: &str,
) -> Result<ModuleSeatOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let (m, keys, caps) = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let r = modules::resolve(repos.workspace().module_registry().await?)?;
        let m = r
            .modules
            .into_iter()
            .find(|m| m.blueprint.id == module_id && m.installed)
            .ok_or_else(|| AppError::module_not_installed(module_id))?;
        let keys = repos.api_keys().list().await?;
        let caps = repos
            .capabilities()
            .list(crate::ports::CapabilityFilter::default())
            .await?;
        (m, keys, caps)
    };
    let pending = work::pending(deps, ctx).await?;
    let seat = contract(
        deps,
        ctx,
        module_id,
        m.blueprint.workflow.clone(),
        &pending.items,
    )
    .await?;
    let holders = m
        .config
        .seat
        .iter()
        .map(|h| {
            let (name, kind) = if let Some(k) = h.strip_prefix(AGENT_PREFIX) {
                (
                    keys.iter()
                        .find(|x| x.id.0.to_string() == k)
                        .map(|x| x.name.clone()),
                    "agent",
                )
            } else {
                let c = h.strip_prefix(SOURCE_PREFIX).unwrap_or(h);
                (
                    caps.iter()
                        .find(|x| x.id.0.to_string() == c)
                        .map(|x| x.name.clone()),
                    "source",
                )
            };
            HolderOut {
                id: h.clone(),
                name: name.unwrap_or_else(|| h.clone()),
                kind,
            }
        })
        .collect();
    Ok(ModuleSeatOut {
        seat,
        holders,
        shared_tools: SHARED_TOOLS,
    })
}

/// Modules that are no box of their own on the map.
const HIDDEN: &[&str] = &["people", modules::DAILY];

/// What the MCP server tells an agent the moment it connects with `key`: where it sits and what
/// to call first. Generic for every agent and module.
pub async fn instructions(
    deps: &Deps,
    workspace: jt_tenancy::WorkspaceId,
    key: ApiKeyId,
) -> Result<String, AppError> {
    let mut repos = deps.uow.tenant(workspace).await?;
    let seats = seats_of_key(repos.as_mut(), key).await?;
    let base = "Jeeta workspace tools. Every tool acts in the workspace of the credential (an \
                API key, or a connection a person approved over OAuth), with its permissions; \
                each description ends with the tool's risk.";
    if seats.is_empty() {
        return Ok(format!(
            "{base} No person has seated you on a module yet: call jeeta.agent.seat to see the \
             modules, and jeeta.work.pending for what waits."
        ));
    }
    let names: BTreeSet<String> = seats
        .iter()
        .map(|(id, name, description)| format!("{name} ({id}): {description}"))
        .collect();
    Ok(format!(
        "{base} You are this workspace's worker on: {}. Start every run with jeeta.agent.seat: \
         it gives each module's job and steps, the person's note, the sources attached to it, \
         what flows in and where your output goes, its tools and the work waiting now. Do that \
         work with those tools and sources.",
        names.into_iter().collect::<Vec<_>>().join("; ")
    ))
}

/// The installed modules the agent made with `key` sits on, by its connection when known (for
/// the MCP server, which has the key from the credential and the connection from the session).
pub async fn seat_ids(
    deps: &Deps,
    workspace: jt_tenancy::WorkspaceId,
    key: ApiKeyId,
    connection: Option<AgentConnectionId>,
) -> Result<Vec<String>, AppError> {
    let mut repos = deps.uow.tenant(workspace).await?;
    match connection {
        Some(c) => seats_for(repos.as_mut(), c, Some(key)).await,
        None => Ok(seats_of_key(repos.as_mut(), key)
            .await?
            .into_iter()
            .map(|(id, ..)| id)
            .collect()),
    }
}

/// What an agent connecting at module `module`'s own MCP address is told: this address is that
/// module, its job and steps, and that it lists the module's tools under the module's name.
/// `NOT_FOUND` when no such module is installed.
pub async fn module_instructions(
    deps: &Deps,
    workspace: jt_tenancy::WorkspaceId,
    module: &str,
) -> Result<String, AppError> {
    let mut repos = deps.uow.tenant(workspace).await?;
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let m = r
        .modules
        .iter()
        .find(|m| m.blueprint.id == module && m.installed)
        .ok_or_else(|| AppError::module_not_installed(module))?;
    let steps = m.blueprint.workflow.join(" / ");
    Ok(format!(
        "Jeeta module {name} ({id}): {description} This address is this module only: it lists \
         the module's own tools under its name (jeeta.{id}.*) and the tools every agent shares. \
         Steps: {steps}. Start every run with jeeta.flow.module_context (module_id {id}): it \
         gives the person's note, the sources attached, the format of what it takes and gives, \
         what came in along its connections and where its output goes. Every tool acts in the \
         workspace of the credential, with its permissions; each description ends with the \
         tool's risk.",
        name = m.blueprint.name,
        id = m.blueprint.id,
        description = m.blueprint.description,
    ))
}

/// Whether `module` names an installed module of `workspace`: its own MCP address answers.
pub async fn module_installed(
    deps: &Deps,
    workspace: jt_tenancy::WorkspaceId,
    module: &str,
) -> Result<bool, AppError> {
    let mut repos = deps.uow.tenant(workspace).await?;
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    Ok(r.modules
        .iter()
        .any(|m| m.blueprint.id == module && m.installed))
}

/// The shared tools that read the knowledge base: on a module's own address they are there only
/// while the knowledge base's line to the module is on the map.
pub const KNOWLEDGE_TOOLS: &[&str] = &["jeeta.strategy.get", "jeeta.strategy.knowledge_get"];

/// Whether `module`'s own address reads the knowledge base ([`KNOWLEDGE_TOOLS`]): the knowledge
/// base itself always, any other module along its line.
pub async fn module_takes_knowledge(
    deps: &Deps,
    workspace: jt_tenancy::WorkspaceId,
    module: &str,
) -> Result<bool, AppError> {
    if module == modules::STRATEGY {
        return Ok(true);
    }
    let mut repos = deps.uow.tenant(workspace).await?;
    crate::usecases::flow::knowledge_on(repos.as_mut(), module).await
}

#[cfg(test)]
mod module_address_tests {
    use super::*;

    /// On a module's own address every one of its tools has one module-named name, and the
    /// catalog names keep working there; another module's tool is not there.
    #[test]
    fn a_module_lists_its_tools_under_its_own_name_one_name_each() {
        for (module, _) in MODULE_TOOLS {
            let names = module_names(module);
            let mut seen = BTreeSet::new();
            for (alias, tool) in &names {
                assert!(alias.starts_with(&format!("jeeta.{module}.")), "{alias}");
                assert!(seen.insert(alias.clone()), "{module}: {alias} twice");
                assert_eq!(on_module(module, alias), Some(*tool));
                assert_eq!(on_module(module, tool), Some(*tool));
            }
        }
        assert_eq!(
            on_module(modules::MATERIALS, "jeeta.materials.material_add"),
            Some("jeeta.studio.material_add")
        );
        assert_eq!(
            on_module(modules::MATERIALS, "jeeta.agent.seat"),
            Some("jeeta.agent.seat")
        );
        assert_eq!(on_module(modules::MATERIALS, "jeeta.inbox.reply"), None);
    }
}

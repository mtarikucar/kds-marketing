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
//!   A seat holds a module's work only while someone sits in it: when none of the seated agents
//!   has come for [`AWAY_AFTER`] (longer for one that comes rarely), the work is offered to every
//!   permitted agent again until one of them returns (`release_absent`); the seat itself stays.
//! - **Its contract**, read in one call ([`seat`], `agent.seat`): for each module the agent sits
//!   in, its job (description, the steps, the person's note), what is attached to it (sources),
//!   what flows in and where its output goes, its tools, and its pending work.
//!
//! [`ModuleConfig::seat`]: super::modules::ModuleConfig::seat

use std::collections::BTreeSet;

use jt_tenancy::{AgentConnectionId, ApiKeyId, Permission};
use serde::Serialize;
use time::{Duration, OffsetDateTime};

use super::Deps;
use super::flow_context::{self, ContextInput, ContextOut};
use super::modules::{self, WorkspaceModule};
use super::work::{self, WorkItem, WorkKind};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::{ApiKeyStatus, TenantRepos};

/// Tools every agent uses wherever it sits: who it is, where it sits, what waits, the knowledge
/// base, the map's records and attached sources, the uploads every producing module needs, and
/// the business's own modules, one of which may stand on the page the agent works in.
pub const SHARED_TOOLS: &[&str] = &[
    "jeeta_agent_whoami",
    "jeeta_agent_seat",
    "jeeta_workspace_info",
    "jeeta_workspace_setup",
    "jeeta_workspace_request_open",
    "jeeta_work_pending",
    "jeeta_work_checkin",
    "jeeta_work_set_checkin_interval",
    "jeeta_modules_list",
    "jeeta_modules_guide",
    "jeeta_flow_graph",
    "jeeta_flow_module_context",
    "jeeta_flow_records",
    "jeeta_flow_emit",
    "jeeta_flow_give",
    "jeeta_flow_ack",
    "jeeta_flow_source_call",
    "jeeta_flow_service_ask",
    "jeeta_flow_service_answer",
    "jeeta_flow_jobs",
    "jeeta_flow_job_cancel",
    "jeeta_strategy_get",
    "jeeta_strategy_knowledge_get",
    "jeeta_strategy_note_claim",
    "jeeta_strategy_note_file",
    "jeeta_strategy_note_release",
    "jeeta_strategy_proposal_create",
    "jeeta_capability_list",
    "jeeta_capability_get",
    "jeeta_capability_declare",
    "jeeta_capability_verify",
    "jeeta_studio_file_upload",
    "jeeta_studio_file_upload_link",
    "jeeta_panel_steps",
    "jeeta_panel_read",
    "jeeta_panel_do",
    "jeeta_code_list",
    "jeeta_code_run",
    "jeeta_code_screen",
];

/// Tools that run the workspace itself rather than a module's job: keys, roles and the team,
/// billing, the connections and the map. An agent seated on a module does not list them.
pub const ADMIN_TOOLS: &[&str] = &[
    "jeeta_agents_*",
    "jeeta_api_keys_*",
    "jeeta_roles_*",
    "jeeta_team_*",
    "jeeta_billing_*",
    "jeeta_ledger_*",
    "jeeta_connector_*",
    "jeeta_capability_*",
    "jeeta_modules_*",
    "jeeta_code_*",
    "jeeta_showcase_*",
    "jeeta_flow_wire",
    "jeeta_flow_port_set",
    "jeeta_flow_topic_save",
    "jeeta_flow_service_save",
    "jeeta_flow_service_provide",
    "jeeta_flow_runner_set",
    "jeeta_devices_pair_approve",
];

/// Each builtin module's own tools. An entry ending in `.*` is a whole namespace; the others
/// are exact names. A tool may serve more than one module.
pub const MODULE_TOOLS: &[(&str, &[&str])] = &[
    (modules::STRATEGY, &["jeeta_strategy_*"]),
    (
        "inbox",
        &[
            "jeeta_inbox_*",
            "jeeta_events_*",
            "jeeta_distribution_*",
            "jeeta_devices_*",
        ],
    ),
    (
        modules::REPLIES,
        &[
            "jeeta_inbox_context",
            "jeeta_inbox_public_approve",
            "jeeta_inbox_public_delete",
            "jeeta_inbox_public_discard",
            "jeeta_inbox_public_hide",
            "jeeta_inbox_public_mark_handled",
            "jeeta_inbox_reply",
            "jeeta_inbox_hand_to_agent",
            "jeeta_inbox_take_over",
            "jeeta_inbox_close",
            "jeeta_inbox_conversations_list",
            "jeeta_inbox_conversations_get",
            "jeeta_inbox_messages_list",
            "jeeta_inbox_message_media",
            // The rules that answer a kind of comment, and the price a customer is told: a
            // commenter who buys is served here when there is no inbox.
            "jeeta_inbox_comment_rules_due",
            "jeeta_inbox_comment_rules_list",
            "jeeta_inbox_comment_rules_set",
            "jeeta_inbox_public_label",
            "jeeta_inbox_community_*",
            "jeeta_inbox_quotes_accept",
            "jeeta_inbox_quotes_list",
            "jeeta_inbox_quotes_send",
            "jeeta_inbox_events_report",
            "jeeta_social_own_posts",
            "jeeta_social_own_post_image",
            "jeeta_social_own_post",
            "jeeta_social_audience",
        ],
    ),
    (
        modules::MATERIALS,
        &[
            "jeeta_studio_material_add",
            "jeeta_studio_material_analysis_claim",
            "jeeta_studio_material_analysis_complete",
            "jeeta_studio_material_analysis_fail",
            "jeeta_studio_material_analysis_retry",
            "jeeta_studio_material_get",
            "jeeta_studio_material_intelligence_get",
            "jeeta_studio_material_intelligence_list",
            "jeeta_studio_material_preview",
            "jeeta_studio_material_production_claim",
            "jeeta_studio_material_production_complete",
            "jeeta_studio_material_production_fail",
            "jeeta_studio_material_production_list",
            "jeeta_studio_material_tag",
            "jeeta_studio_material_rights",
            "jeeta_studio_materials_list",
            "jeeta_studio_olay_create",
            "jeeta_studio_olay_get",
            "jeeta_studio_olay_update",
            "jeeta_studio_olays_list",
            "jeeta_studio_shoot_list",
            "jeeta_studio_shoot_request",
            "jeeta_studio_shoot_resolve",
            "jeeta_studio_shoot_plan",
            "jeeta_studio_brand_get",
        ],
    ),
    (
        modules::IDEAS,
        &[
            "jeeta_ideas_*",
            "jeeta_studio_posts_propose",
            "jeeta_studio_post_requests",
            "jeeta_studio_trend_record",
            "jeeta_studio_hypothesis_propose",
            "jeeta_studio_learned",
            "jeeta_studio_calendar_list",
            "jeeta_studio_olays_list",
            "jeeta_studio_shoot_request",
        ],
    ),
    (
        modules::CONTENT,
        &[
            "jeeta_content_*",
            "jeeta_studio_project_*",
            "jeeta_studio_post_render",
            "jeeta_studio_post_templates",
            "jeeta_studio_posts_list",
            "jeeta_studio_brand_get",
            "jeeta_studio_brand_set",
            "jeeta_studio_materials_list",
            "jeeta_studio_material_get",
            "jeeta_studio_material_preview",
            "jeeta_studio_material_add",
            // Files at hand, when no library holds them ready: put in, looked at, told apart.
            "jeeta_studio_material_tag",
            "jeeta_studio_material_analysis_claim",
            "jeeta_studio_material_analysis_complete",
            "jeeta_studio_material_analysis_fail",
            "jeeta_studio_material_production_claim",
            "jeeta_studio_material_production_complete",
            "jeeta_studio_material_production_fail",
            "jeeta_studio_material_production_list",
            "jeeta_studio_olay_get",
            "jeeta_studio_olays_list",
        ],
    ),
    (
        modules::SOCIAL,
        &[
            "jeeta_social_*",
            "jeeta_studio_calendar_list",
            "jeeta_studio_slot_*",
            "jeeta_studio_piece_submit",
            "jeeta_studio_pending",
            "jeeta_studio_approve",
            "jeeta_studio_brake",
            "jeeta_studio_overview",
            "jeeta_studio_posts_list",
            // A post planned from files at hand (`social.post_plan`) needs them in the library.
            "jeeta_studio_material_add",
            "jeeta_studio_material_get",
            "jeeta_studio_material_preview",
            "jeeta_studio_materials_list",
            // Files at hand, when no library holds them ready: put in, looked at, told apart.
            "jeeta_studio_material_tag",
            "jeeta_studio_material_analysis_claim",
            "jeeta_studio_material_analysis_complete",
            "jeeta_studio_material_analysis_fail",
        ],
    ),
    (
        modules::ADS,
        &[
            "jeeta_ads_*",
            "jeeta_studio_material_add",
            "jeeta_studio_material_get",
            "jeeta_studio_material_preview",
            "jeeta_studio_materials_list",
            // Files at hand, when no library holds them ready: put in, looked at, told apart.
            "jeeta_studio_material_tag",
            "jeeta_studio_material_analysis_claim",
            "jeeta_studio_material_analysis_complete",
            "jeeta_studio_material_analysis_fail",
            "jeeta_budget_*",
            "jeeta_studio_adset_bind",
            "jeeta_studio_adsets_list",
            "jeeta_studio_budget_move",
            "jeeta_social_own_posts",
            "jeeta_social_own_post",
            "jeeta_social_audience",
            // Who filled in an ad's form: the lead's record names the person, not how to reach them.
            "jeeta_inbox_people_get",
        ],
    ),
    (
        modules::RESULTS,
        &[
            "jeeta_results_*",
            "jeeta_studio_learned",
            "jeeta_studio_weekly_summary",
            "jeeta_studio_judgment_record",
            "jeeta_studio_ledger",
            "jeeta_studio_ledger_export",
            "jeeta_social_own_posts",
            "jeeta_social_own_post",
            "jeeta_social_audience",
        ],
    ),
    (
        "prospects",
        &[
            "jeeta_prospects_*",
            "jeeta_research_*",
            // A prospect's first message goes out from here, so its answer is read and answered here.
            "jeeta_inbox_context",
            "jeeta_inbox_conversations_list",
            "jeeta_inbox_conversations_get",
            "jeeta_inbox_messages_list",
            "jeeta_inbox_message_media",
            "jeeta_inbox_send",
            "jeeta_inbox_reply",
            "jeeta_inbox_take_over",
            "jeeta_inbox_hand_to_agent",
            "jeeta_inbox_close",
            "jeeta_inbox_events_report",
            "jeeta_inbox_people_search",
            "jeeta_inbox_people_get",
            "jeeta_inbox_consent_record",
            "jeeta_inbox_consent_list",
        ],
    ),
    (
        "outreach",
        &[
            "jeeta_outreach_*",
            // What a campaign's mail is answered with is read and answered here too.
            "jeeta_inbox_context",
            "jeeta_inbox_conversations_list",
            "jeeta_inbox_conversations_get",
            "jeeta_inbox_messages_list",
            "jeeta_inbox_message_media",
            "jeeta_inbox_reply",
            "jeeta_inbox_take_over",
            "jeeta_inbox_hand_to_agent",
            "jeeta_inbox_close",
            "jeeta_inbox_events_report",
            "jeeta_inbox_quotes_accept",
            "jeeta_inbox_quotes_list",
            "jeeta_inbox_quotes_send",
            "jeeta_prospects_list",
            "jeeta_prospects_get",
            "jeeta_inbox_people_search",
            "jeeta_inbox_people_get",
            "jeeta_inbox_people_create",
            "jeeta_inbox_consent_record",
            "jeeta_inbox_consent_list",
        ],
    ),
    // The people a module writes to, calls or sells to are the workspace's, not the inbox's.
    (
        "calls",
        &[
            "jeeta_calls_*",
            "jeeta_inbox_people_search",
            "jeeta_inbox_people_get",
            "jeeta_inbox_people_create",
            "jeeta_inbox_consent_record",
            "jeeta_inbox_consent_list",
        ],
    ),
    (modules::DESIGN, &["jeeta_design_*", "jeeta_approvals_*"]),
    (
        modules::SALES,
        &[
            "jeeta_sales_*",
            "jeeta_approvals_*",
            "jeeta_inbox_people_search",
            "jeeta_inbox_people_get",
        ],
    ),
];

/// Whether `tool` matches `pattern`: the same name, or a name under a `prefix*` pattern.
fn matches(pattern: &str, tool: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => tool.starts_with(prefix),
        None => pattern == tool,
    }
}

/// `tool` as the catalog names it: `jeeta_<area>_<action>`. The dotted spelling of old
/// (`jeeta.inbox.reply`), which agents and the ledger's older entries still hold, is read back
/// through the catalog as the same tool ([`crate::catalog::portable_tool_name`]).
pub fn canonical(tool: &str) -> Option<&'static str> {
    crate::catalog::by_mcp_tool(tool).and_then(|uc| uc.mcp_tool)
}

/// The shared tools that work one module's records and sources: they name it in `module_id`.
const FOR_A_MODULE: &[&str] = &[
    "jeeta_flow_module_context",
    "jeeta_flow_records",
    "jeeta_flow_emit",
    "jeeta_flow_ack",
    "jeeta_flow_source_call",
];

/// The module a call of `tool` is made for, when the call says so: the module whose own address
/// it came to (`at`), else the one it names in `module_id`.
pub fn called_for(tool: &str, at: Option<&str>, arguments: &serde_json::Value) -> Option<String> {
    at.or_else(|| {
        arguments["module_id"]
            .as_str()
            .filter(|m| !m.is_empty() && FOR_A_MODULE.contains(&tool))
    })
    .map(str::to_owned)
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
/// `(jeeta_<module>_<action>, catalog name)`, the action being the catalog name's action
/// ([`crate::catalog::tool_parts`]), or `<area>_<action>` where two of the module's tools have
/// the same action. The catalog names keep working, and so does each alias's old dotted spelling
/// (`jeeta.<module>.<action>`).
pub fn module_names(module: &str) -> Vec<(String, &'static str)> {
    let tools = tools_of_module(module);
    let parts = |t: &str| crate::catalog::tool_parts(t).unwrap_or(("", t.to_owned()));
    tools
        .iter()
        .map(|t| {
            let (area, a) = parts(t);
            let alone = tools.iter().filter(|o| parts(o).1 == a).count() == 1;
            let name = if alone { a } else { format!("{area}_{a}") };
            (format!("jeeta_{module}_{name}"), *t)
        })
        .collect()
}

/// The catalog name of `name` on `module`'s own address: one of its module-named tools
/// ([`module_names`]), a shared tool, or one of its tools under the catalog name. `None` for a
/// tool that is not this module's.
pub fn on_module(module: &str, name: &str) -> Option<&'static str> {
    let names = module_names(module);
    let portable = crate::catalog::portable_tool_name(name);
    if let Some((_, t)) = names.iter().find(|(alias, _)| *alias == *portable) {
        return Some(t);
    }
    let t = canonical(name)?;
    (SHARED_TOOLS.contains(&t) || names.iter().any(|(_, own)| *own == t)).then_some(t)
}

/// Whether the panel step `id` (`usecases::panel_steps`) is taken on `module`'s own address: one of
/// an area the module's own tools work in.
pub fn step_on_module(module: &str, id: &str) -> bool {
    let area = format!("jeeta_{}_", id.split('.').next().unwrap_or_default());
    tools_of_module(module).iter().any(|t| t.starts_with(&area))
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

/// How long none of a module's seated agents may stay unseen before its work is offered to others.
/// An agent whose check-in interval is long gets twice that interval instead.
pub const AWAY_AFTER: Duration = Duration::days(2);

/// Empties, in `modules` as read (nothing is stored), the seats of each module whose every holder
/// is an agent that stopped coming, so the module's work is offered to others instead of waiting
/// for it for ever. A source in the seat never counts as absent; an agent that never connected
/// counts from its key's creation; one whose key is gone or revoked is absent.
pub(crate) async fn release_absent<'a>(
    repos: &mut dyn TenantRepos,
    modules: impl IntoIterator<Item = &'a mut WorkspaceModule>,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let mut held: Vec<&mut WorkspaceModule> = modules
        .into_iter()
        .filter(|m| m.installed && has_seats(m))
        .filter(|m| m.config.seat.iter().all(|h| h.starts_with(AGENT_PREFIX)))
        .collect();
    if held.is_empty() {
        return Ok(());
    }
    let fallback = repos
        .workspace_policy()
        .get()
        .await?
        .agent_checkin_interval_minutes;
    let intervals = super::wake::intervals(repos, fallback).await?;
    let connections = repos.agent_connections().list().await?;
    let mut here = BTreeSet::new();
    for key in repos.api_keys().list().await? {
        if key.status != ApiKeyStatus::Active {
            continue;
        }
        let seen = connections
            .iter()
            .filter(|c| c.api_key_id == key.id)
            .map(|c| c.last_seen_at)
            .fold(key.created_at, OffsetDateTime::max);
        let interval = intervals.get(&key.id).copied().unwrap_or(fallback);
        let away = AWAY_AFTER.max(Duration::minutes(2 * i64::from(interval)));
        if now - seen <= away {
            here.insert(key.id);
        }
    }
    for m in &mut held {
        let present = here
            .iter()
            .any(|k| m.config.seat.contains(&agent_holder(*k)))
            || connections
                .iter()
                .any(|c| here.contains(&c.api_key_id) && m.config.agent_ids.contains(&c.id));
        if !present {
            m.config.seat.clear();
            m.config.agent_ids.clear();
        }
    }
    Ok(())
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
/// item that is no module's (the workspace's own connections, say). `installed` names the
/// workspace's modules: the work of one that is not there falls to those that need it done.
pub fn item_modules(kind: &WorkKind, installed: &[String]) -> Vec<&'static str> {
    let has = |id: &str| installed.iter().any(|m| m == id);
    use crate::ports::studio::ApprovalTarget;
    use jt_knowledge::frame::DerivePart;
    match kind {
        WorkKind::StudioSlot { .. }
        | WorkKind::SocialSchedule { .. }
        | WorkKind::SocialFinalCheck(_)
        | WorkKind::StudioApproval {
            target: ApprovalTarget::Slot(_),
        } => vec![modules::SOCIAL],
        WorkKind::StudioPostRequest { .. } => vec![modules::IDEAS, modules::SOCIAL],
        // Whoever makes the content plans it too: without an agent of its own the ideas module's
        // plan would stay empty.
        WorkKind::IdeasPlanAhead(_)
        | WorkKind::IdeasBoard(_)
        | WorkKind::IdeasHookScore { .. }
        | WorkKind::IdeasOffer { .. } => vec![modules::IDEAS, modules::CONTENT],
        // Whoever makes the content also accounts for it: without an agent of its own nobody
        // would write the reports.
        WorkKind::ReviewDue(_) => vec![modules::RESULTS, modules::CONTENT],
        WorkKind::StudioBudgetMove { .. }
        | WorkKind::AdsCampaignPlan { .. }
        | WorkKind::AdsBoost(_)
        | WorkKind::AdsCampaignReview { .. }
        | WorkKind::AdsCampaignProposal { .. }
        | WorkKind::AdsCampaignHeld { .. }
        | WorkKind::StudioApproval {
            target: ApprovalTarget::BudgetMove(_),
        } => vec![modules::ADS],
        WorkKind::StudioShootRequest { .. } if has(modules::MATERIALS) => vec![modules::MATERIALS],
        WorkKind::StudioShootRequest { .. } => {
            vec![modules::MATERIALS, modules::IDEAS, modules::CONTENT]
        }
        WorkKind::StudioMaterialAnalysis { .. } if has(modules::MATERIALS) => {
            vec![modules::MATERIALS]
        }
        // Without the library, whoever holds the files looks at them.
        WorkKind::StudioMaterialAnalysis { .. } => vec![
            modules::MATERIALS,
            modules::CONTENT,
            modules::SOCIAL,
            modules::ADS,
        ],
        WorkKind::StudioMaterialProduction { .. } => vec![modules::MATERIALS, modules::CONTENT],
        WorkKind::ContentArea { .. }
        | WorkKind::StudioModelsDeclare
        | WorkKind::ContentStepApproval { .. }
        | WorkKind::ContentEditConflict { .. }
        | WorkKind::ContentMaterialRequest { .. }
        | WorkKind::ContentAreaHeld { .. } => vec![modules::CONTENT],
        WorkKind::ApproveReply { .. }
        | WorkKind::EnableComments { .. }
        | WorkKind::ReplyDue { comment: true, .. }
        | WorkKind::AnswerDeadline { .. } => vec!["inbox", modules::REPLIES],
        WorkKind::Community(w) if w.task.about_comments() => vec!["inbox", modules::REPLIES],
        WorkKind::Community(_) if has("inbox") => vec!["inbox"],
        WorkKind::Community(_) => vec!["inbox", modules::REPLIES],
        // Without the inbox a message is answered where the comments are.
        WorkKind::ReplyDue { .. } | WorkKind::ReopenQuestion { .. }
            if !has("inbox") && has(modules::REPLIES) =>
        {
            vec!["inbox", modules::REPLIES]
        }
        // Without either, what a customer writes back answers a campaign's mail or a prospect's
        // first message.
        WorkKind::ReplyDue { .. } | WorkKind::ReopenQuestion { .. } if !has("inbox") => {
            vec!["inbox", "outreach", "prospects"]
        }
        // Whoever writes to customers asks them; the sales module alone does it itself.
        WorkKind::SalesThanks { .. } if has("inbox") => vec!["inbox"],
        WorkKind::SalesThanks { .. } => vec![modules::SALES],
        WorkKind::ReplyDue { .. }
        | WorkKind::ReopenQuestion { .. }
        | WorkKind::MergeSuggested { .. }
        | WorkKind::TaskDue { .. }
        | WorkKind::InboundEvents { .. }
        | WorkKind::UnprocessedMessages { .. }
        | WorkKind::OwnerlessJourneys { .. }
        | WorkKind::AssignmentStalled { .. } => vec!["inbox"],
        // Whoever plans or writes for the business asks first who it is.
        WorkKind::KnowledgeEmpty => vec![
            modules::STRATEGY,
            modules::IDEAS,
            modules::CONTENT,
            modules::SOCIAL,
        ],
        WorkKind::KnowledgeProposal { .. } => vec![modules::STRATEGY],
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
        WorkKind::FlowInbox { module_id, .. } | WorkKind::ServiceCalls { module_id, .. } => {
            modules::catalog()
                .iter()
                .chain(std::iter::empty())
                .find(|b| &b.id == module_id)
                .map(|b| vec![static_id(&b.id)])
                .unwrap_or_default()
        }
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
/// modules (of the workspace's `installed` ones), a note the owner left for any agent, or a module
/// of its own's records.
pub fn keeps(seats: &[String], item: &WorkItem, installed: &[String]) -> bool {
    if let WorkKind::FlowInbox { module_id, .. } | WorkKind::ServiceCalls { module_id, .. } =
        &item.kind
    {
        return seats.contains(module_id) || super::outside::who(module_id).is_some();
    }
    if matches!(item.kind, WorkKind::KnowledgeNote { .. }) {
        return true;
    }
    item_modules(&item.kind, installed)
        .iter()
        .any(|m| seats.iter().any(|s| s == m))
}

/// Whether a module whose work `item` is stands in the workspace: the work of a module nobody
/// added is no work. An item of no module of its own is everybody's, and what a customer or
/// another system sent is never hidden.
pub fn has_a_module(item: &WorkItem, installed: &[String]) -> bool {
    let of = item_modules(&item.kind, installed);
    of.is_empty() || of.contains(&"inbox") || of.iter().any(|m| installed.iter().any(|i| i == m))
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
    read its description, steps, brief and goal (the person's words; the goal names the number \
    the work is judged by) and do that work, opening the documents in links that it needs and \
    leaving what you cannot decide to its owner (the member who answers for it), using its \
    tools, its attached sources (and no other source for this module), the records in its \
    inputs (jeeta_flow_records, view inbox), and sending what you make to its outputs. Its work \
    lists what waits now; take items most urgent first. Work you cannot do (a source is out of \
    credit, a real photo is needed): say so in your answer and leave the item. Call \
    jeeta_agent_seat again at the start of every run: the person may move you.";

const HOW_UNSEATED: &str = "No person has seated you on a module yet, so you see every tool your \
    permissions allow and the workspace's whole pending work (jeeta_work_pending). A person \
    seats an agent by linking it to a module's box on the Jeeta map; then this call gives you \
    that module's job, tools, sources, inputs, outputs and work.";

const HOW_ADDRESS: &str = "You are on this module's own address: the module in seats is your \
    job, and its tools, sources, inputs, outputs and work are all here. It does its job without \
    any other module: what it works on may come along a connection, from a source, or straight \
    from you or the person (jeeta_flow_give puts it in the module's inbox). Work you cannot do \
    (a source is out of credit, a real photo is needed): say so in your answer and leave the \
    item. Call jeeta_agent_seat again at the start of every run.";

/// What `agent.seat` answers on module `id`'s own address: that module's contract, whether or
/// not a person seated the agent on the map.
pub async fn seat_at(deps: &Deps, ctx: &Ctx, id: &str) -> Result<SeatsOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let steps = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let r = modules::resolve(repos.workspace().module_registry().await?)?;
        r.modules
            .into_iter()
            .find(|m| m.installed && m.blueprint.id == id)
            .map(|m| m.blueprint.workflow)
            .ok_or_else(|| AppError::module_not_installed(id))?
    };
    let pending = work::pending(deps, ctx).await?;
    Ok(SeatsOut {
        seated: true,
        seats: vec![contract(deps, ctx, id, steps, &pending.items).await?],
        modules: Vec::new(),
        shared_tools: SHARED_TOOLS,
        how: HOW_ADDRESS,
    })
}

/// The ids of the workspace's installed modules.
pub async fn installed_ids(repos: &mut dyn TenantRepos) -> Result<Vec<String>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    Ok(r.modules
        .into_iter()
        .filter(|m| m.installed)
        .map(|m| m.blueprint.id)
        .collect())
}

/// Keeps of `out` what is work of module `id`, on that module's own address.
pub async fn only_of(
    deps: &Deps,
    workspace: jt_tenancy::WorkspaceId,
    id: &str,
    out: &mut work::PendingOut,
) -> Result<(), AppError> {
    let installed = installed_ids(deps.uow.tenant(workspace).await?.as_mut()).await?;
    let one = [id.to_owned()];
    out.items.retain(|i| keeps(&one, i, &installed));
    Ok(())
}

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
    let installed = installed_ids(deps.uow.tenant(ctx.workspace_id).await?.as_mut()).await?;
    Ok(SeatOut {
        context,
        steps,
        tools: tools_of_module(id),
        work: pending
            .iter()
            .filter(|i| {
                keeps(&one, i, &installed) && !matches!(i.kind, WorkKind::KnowledgeNote { .. })
            })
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
/// there reads from `jeeta_agent_seat`, and who sits there now.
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
            "{base} No person has seated you on a module yet: call jeeta_agent_seat to see the \
             modules, and jeeta_work_pending for what waits."
        ));
    }
    let names: BTreeSet<String> = seats
        .iter()
        .map(|(id, name, description)| format!("{name} ({id}): {description}"))
        .collect();
    Ok(format!(
        "{base} You are this workspace's worker on: {}. Start every run with jeeta_agent_seat: \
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
         the module's own tools under its name (jeeta_{id}_*) and the tools every agent shares. \
         Steps: {steps}. Start every run with jeeta_flow_module_context (module_id {id}): it \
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
pub const KNOWLEDGE_TOOLS: &[&str] = &["jeeta_strategy_get", "jeeta_strategy_knowledge_get"];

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
                assert!(alias.starts_with(&format!("jeeta_{module}_")), "{alias}");
                assert!(crate::catalog::is_portable_tool_name(alias), "{alias}");
                assert!(seen.insert(alias.clone()), "{module}: {alias} twice");
                assert_eq!(on_module(module, alias), Some(*tool));
                assert_eq!(on_module(module, tool), Some(*tool));
            }
        }
        assert_eq!(
            on_module(modules::MATERIALS, "jeeta_materials_material_add"),
            Some("jeeta_studio_material_add")
        );
        assert_eq!(
            on_module(modules::MATERIALS, "jeeta_agent_seat"),
            Some("jeeta_agent_seat")
        );
        assert_eq!(on_module(modules::MATERIALS, "jeeta_inbox_reply"), None);
        // The dotted spellings of old are the same tools, alias and catalog name alike.
        assert_eq!(
            on_module(modules::MATERIALS, "jeeta.materials.material_add"),
            Some("jeeta_studio_material_add")
        );
        assert_eq!(
            on_module(modules::MATERIALS, "jeeta.studio.material_add"),
            Some("jeeta_studio_material_add")
        );
        assert_eq!(on_module(modules::MATERIALS, "jeeta.inbox.reply"), None);
    }
}

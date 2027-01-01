//! The gate in front of every use case: the workspace-status check, the strategy gate, then the
//! use case's module (its capability requirements, and whether it is installed).

use async_trait::async_trait;
use jt_tenancy::{WorkspaceId, WorkspaceStatus};

use crate::catalog::{GateMode, UseCase};
use crate::error::AppError;
use crate::usecases::modules::{
    ADS, CONTENT, DESIGN, MATERIALS, SOCIAL, STRATEGY, stops_when_removed,
};
use crate::usecases::seats;

/// Answers whether a workspace has an approved strategy, and which capability requirements of a
/// module it leaves unmet.
#[async_trait]
pub trait StrategyGate: Send + Sync {
    async fn has_approved_strategy(&self, ws: WorkspaceId) -> Result<bool, AppError>;

    /// The unmet capability requirements of `module` in `ws` (spec
    /// 2026-11-10-module-capability-gating-design.md); empty when it is ready. The default holds
    /// every module ready, for gates over in-memory ports; the binary's gate answers from the
    /// database (`jt_pg::PgStrategyGate`).
    async fn missing_capabilities(
        &self,
        _ws: WorkspaceId,
        _module: &str,
    ) -> Result<Vec<String>, AppError> {
        Ok(Vec::new())
    }

    /// Whether `module` is installed in `ws`. Asked only for the modules whose removal stops them
    /// ([`stops_when_removed`]). The default holds every module installed, for gates over in-memory
    /// ports; the binary's gate answers from the database (`jt_pg::PgStrategyGate`).
    async fn module_installed(&self, _ws: WorkspaceId, _module: &str) -> Result<bool, AppError> {
        Ok(true)
    }

    /// [`Self::module_installed`] (of a module whose removal stops it; any other stands) and
    /// [`Self::missing_capabilities`] of each of `modules`, in their order. The binary's gate reads
    /// them at once: every call of a module's use case asks.
    async fn module_states(
        &self,
        ws: WorkspaceId,
        modules: &[&str],
    ) -> Result<Vec<ModuleState>, AppError> {
        let mut out = Vec::with_capacity(modules.len());
        for module in modules {
            out.push(ModuleState {
                installed: !stops_when_removed(module) || self.module_installed(ws, module).await?,
                missing: self.missing_capabilities(ws, module).await?,
            });
        }
        Ok(out)
    }
}

/// What the gate asks about a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleState {
    pub installed: bool,
    pub missing: Vec<String>,
}

/// Use cases that stay open while their module is locked or removed: legal duties (erasure, consent and
/// opt-out records) and stopping what is already running (the studio brake, pausing or stopping
/// a campaign, ending or transferring a live call).
/// Settings a module keeps that another module's work reads too, open while it is removed: the
/// sender identity and business basis every email uses, a one-to-one email from the inbox
/// included (owner report 2026-11-21). They still need what the module needs connected.
pub const SHARED_SETTINGS: &[&str] = &["outreach.settings_get", "outreach.settings_set"];

pub const CAPABILITY_EXEMPT: &[&str] = &[
    "inbox.people.erase",
    "inbox.consent.list",
    "inbox.consent.record",
    "inbox.suppressions.add",
    "inbox.suppressions.remove",
    "studio.brake",
    "outreach.campaigns_control",
    "outreach.enrollments_stop",
    "calls.end",
    "calls.transfer",
    // Erasing a prospect and keeping one from being contacted stay possible with the pool removed.
    "prospects.erase",
    "prospects.do_not_contact",
];

/// What gets a module the connection it needs, so it runs while that is missing (the module
/// itself has to be installed): the phone calls' line.
pub const SETUP: &[&str] = &[
    "calls.line_get",
    "calls.line_setup",
    "calls.line_test",
    "calls.line_confirm",
];

/// The inbox's work that needs no connected account: a complaint heard on the phone, a crisis, the
/// saved replies and the rules are written and read whatever is connected, and the conversations
/// and comments of an account since taken off stay open to be read and finished.
pub const NEEDS_NO_ACCOUNT: &[&str] = &[
    "inbox.community.get",
    "inbox.community.set",
    "inbox.community.open",
    "inbox.community.update",
    "inbox.community.report",
    "inbox.community.check",
    "inbox.comment_rules.list",
    "inbox.comment_rules.set",
    "inbox.comment_rules.due",
    "inbox.pending",
    "inbox.platforms",
    "inbox.people.search",
    "inbox.people.get",
    "inbox.tasks.list",
    "inbox.context",
    "inbox.conversations.list",
    "inbox.conversations.get",
    "inbox.messages.list",
    "inbox.message_media",
    "inbox.reply",
    "inbox.close",
    "inbox.take_over",
    "inbox.hand_to_agent",
    "inbox.public.label",
    "inbox.public.mark_handled",
    "inbox.public.hide",
    "inbox.public.delete",
    "inbox.public.approve",
    "inbox.public.discard",
    "inbox.quotes.list",
    "inbox.quotes.send",
    "inbox.quotes.accept",
    "inbox.events.report",
];

/// The module of a `studio.*` use case, since the Growth Studio became four modules (design
/// `2026-11-10-uc-modul-ve-panel-iskeleti-design.md` Ek A): the shared materials library, content
/// creation, social media, advertising. `None` for the use cases that belong to no single module:
/// the shared reads (`overview`, `pending`, `learned`, the ledger), what feeds the strategy
/// (judgments, trends, hypothesis proposals) and the controls that span lanes (`brake`,
/// `approve`).
pub fn studio_module(id: &str) -> Option<&'static str> {
    let action = id.strip_prefix("studio.")?;
    Some(match action {
        "file_upload"
        | "file_upload_link"
        | "file_stream"
        | "file_stream_abort"
        | "material_add"
        | "material_get"
        | "materials_list"
        | "material_preview"
        | "material_tag"
        | "material_bind"
        | "material_free"
        | "material_permission"
        | "material_delete"
        | "material_intelligence_get"
        | "material_intelligence_list"
        | "material_intelligence_update"
        | "material_analysis_claim"
        | "material_analysis_complete"
        | "material_analysis_fail"
        | "material_analysis_retry"
        | "olay_create"
        | "olay_update"
        | "olay_get"
        | "olays_list"
        | "olay_confirm"
        | "shoot_list"
        | "shoot_request"
        | "shoot_resolve"
        | "shoot_plan"
        | "material_rights"
        | "shoot_link_get"
        | "shoot_link_open"
        | "shoot_link_close"
        // Delivering a piece, finding its materials and releasing a check are what all three
        // modules do with the library, so they belong to it and not to one of them.
        | "piece_submit"
        | "slot_materials"
        | "material_check_release" => MATERIALS,
        "project_create"
        | "project_get"
        | "project_list"
        | "project_update"
        | "project_materials"
        | "project_request"
        | "project_request_update"
        | "project_production"
        | "material_production_request"
        | "material_production_list"
        | "material_production_claim"
        | "material_production_complete"
        | "material_production_fail"
        | "calendar_list"
        | "calendar_set"
        | "material_policy_set"
        | "post_templates"
        | "post_render"
        | "brand_get"
        | "brand_set" => CONTENT,
        "project_publication"
        | "project_schedule"
        | "post_requests"
        | "posts_propose"
        | "posts_list"
        | "posting_policy_set"
        | "weekly_summary"
        | "slot_get"
        | "slot_cancel"
        | "tiktok_posting"
        | "tiktok_post"
        | "tiktok_metrics" => SOCIAL,
        "adsets_list" | "adset_bind" | "budget_move" => ADS,
        _ => return None,
    })
}

/// The page use cases that a library, social or content worker needs alike, gated by the library
/// module, which comes with the content, social and ads modules and has no requirement: the
/// content page's reads (design 2026-11-18 §5), and Paylaşımlar's read and file writes (design
/// 2026-11-19 "Paylaşımlar and Bilgi bankası" §3.1, D33), so a workspace with social but not the
/// content module has the page. The production line (`content.areas`), the composer
/// (`content.post_request`) and the version cancel stay the content module's.
pub const SHARED_PAGE_USE_CASES: &[&str] = &[
    "content.tree",
    "content.olay_view",
    "content.analysis_queue",
    "content.posts",
    "content.post_get",
    "content.files_add",
    "content.special_day_skip",
    "content.post_dismiss",
];

/// The module that gates use case `id`, if any: `inbox.*` (people records excepted: a person's
/// record, its erasure included, stays reachable whatever is installed), each `studio.*` use
/// case's own module ([`studio_module`]), `outreach.*`, `prospects.*` and `research.*` (the
/// prospect pool's), `calls.*` (the device bridge's `calls.bridge.*` plumbing excepted) and
/// `design.*`, less [`CAPABILITY_EXEMPT`]; the shared page use cases
/// ([`SHARED_PAGE_USE_CASES`]) are the library's.
pub fn gating_module(id: &str) -> Option<&'static str> {
    if CAPABILITY_EXEMPT.contains(&id)
        || id.starts_with("calls.bridge.")
        || id.starts_with("inbox.people.")
    {
        return None;
    }
    if SHARED_PAGE_USE_CASES.contains(&id) {
        return Some(MATERIALS);
    }
    match id.split('.').next()? {
        "inbox" => Some("inbox"),
        "studio" => studio_module(id),
        "content" => Some("content"),
        // The plan page is the calendar, for someone outside.
        "social" | "plan" => Some("social"),
        "ads" => Some("ads"),
        "materials" => Some("materials"),
        // The shoot page answers the library's çekim listesi.
        "shoot" => Some(MATERIALS),
        "outreach" => Some("outreach"),
        "prospects" | "research" => Some("prospects"),
        "calls" => Some("calls"),
        "design" => Some(DESIGN),
        "sales" => Some(crate::usecases::modules::SALES),
        "ideas" => Some(crate::usecases::modules::IDEAS),
        // A report's own page shows what the module wrote.
        "results" | "report" => Some(crate::usecases::modules::RESULTS),
        _ => None,
    }
}

/// What stands for a module in errors, counts and the ledger when the work is Jeeta's own: accounts,
/// team, connections, the flow.
pub const CORE: &str = "jeeta";
/// The same for what runs a business's own and Store modules.
pub const OWN_CODE: &str = "own_code";

/// The one module use case `id` is reported under: errors, counts and the ledger name it, so a
/// module that breaks is told from the others. Unlike [`gating_module`] it gates nothing and
/// always has an answer: what stays open while its module is removed is still that module's work,
/// and what is no module's is [`CORE`]'s.
pub fn module_of(id: &str) -> &'static str {
    if let Some(module) = gating_module(id) {
        return module;
    }
    match id.split('.').next().unwrap_or_default() {
        "inbox" => INBOX,
        "calls" => "calls",
        "outreach" => "outreach",
        "prospects" => "prospects",
        "strategy" => "strategy",
        "code" => OWN_CODE,
        _ => CORE,
    }
}

/// [`module_of`] for a step an agent does through the panel's tools, named as `jeeta_panel_steps`
/// names it or by the tool that sent it there. `None` for a name nothing has.
pub fn module_of_step(step: &str) -> Option<&'static str> {
    let tool = crate::catalog::portable_tool_name(step);
    crate::catalog::CATALOG
        .iter()
        .find(|uc| uc.id == step || uc.mcp_tool == Some(tool.as_ref()))
        .map(|uc| module_of(uc.id))
}

/// The module a ledger line is about, read from the line itself so that every line ever written
/// has one, whoever did the step: what the line names (an agent's call, a module that was set up),
/// else what its action is ([`CORE`] for Jeeta's own work).
pub fn module_of_line(action: &str, payload: &serde_json::Value) -> String {
    let said = |key: &str| payload.get(key).and_then(serde_json::Value::as_str);
    if action == crate::ports::TOOL_CALL_ACTION {
        let owner = said("owner_module").or_else(|| module_of_step(said("tool")?));
        return owner.unwrap_or(CORE).to_owned();
    }
    if action == "person.said" {
        let step = said("step").and_then(module_of_step);
        return step.unwrap_or(CORE).to_owned();
    }
    let mut parts = action.split('.');
    let (area, what) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    if matches!(area, "modules" | "module_copy" | "module")
        && let Some(id) = said("module_id").or_else(|| said("module"))
    {
        return crate::usecases::modules::today(id.to_owned());
    }
    if area == "studio" {
        return studio_line(what).unwrap_or(CORE).to_owned();
    }
    module_of(action).to_owned()
}

/// The module of a `studio.*` ledger line by its second word: the lines are named after what they
/// are about (`studio.material.tagged`), the use cases after what they do (`studio.material_tag`).
/// `None`: what spans the modules of the Studio, and a word nobody gave a module (a test looks that
/// the code writes none).
fn studio_line(what: &str) -> Option<&'static str> {
    Some(match what {
        "material" | "olay" | "shoot" | "shoot_link" => MATERIALS,
        "project" | "piece" | "brand" | "calendar" | "post" | "package" => CONTENT,
        "publish" | "slot" | "posting_policy" | "replan" => SOCIAL,
        "adset_bind" | "binding_refused" | "binding_status" | "budget_rollover"
        | "external_drift" | "paid" | "reweight" => ADS,
        "measurement" => crate::usecases::modules::RESULTS,
        "hypothesis_propose" | "judgment_record" | "trend_record" => STRATEGY,
        _ => return studio_module(&format!("studio.{what}")),
    })
}

/// Every name [`module_of`] and `Job::reported_under` answer with.
pub fn is_reported_module(name: &str) -> bool {
    name == CORE
        || name == OWN_CODE
        || crate::usecases::jobs::Job::ALL
            .iter()
            .any(|j| j.reported_under() == name)
        || crate::catalog::CATALOG
            .iter()
            .any(|uc| module_of(uc.id) == name)
}

/// The panel's own half of a tool every module shares: a person's file reaches Jeeta in parts
/// (`studio.file_stream`) where an agent's comes whole (`studio.file_upload`), and like that one
/// it belongs to no module.
pub const SHARED_PANEL: &[&str] = &["studio.file_stream", "studio.file_stream_abort"];

/// Page use cases a module's own screen or work needs besides its tools ([`seats::MODULE_TOOLS`]),
/// when another module owns them. The posts page and the files behind it serve the studio, the
/// calendar, the ideas and the ads alike.
pub const ALSO: &[(&str, &[&str])] = &[
    (
        CONTENT,
        &[
            "content.tree",
            "content.olay_view",
            "content.analysis_queue",
            "content.posts",
            "content.post_get",
            "content.files_add",
            "content.special_day_skip",
            "content.post_dismiss",
            "studio.olay_create",
            "studio.olay_update",
            "studio.olay_confirm",
            "studio.material_tag",
            "studio.material_bind",
            "studio.material_free",
            "studio.material_permission",
            "studio.material_delete",
            "studio.material_intelligence_get",
            "studio.material_intelligence_list",
            "studio.material_intelligence_update",
            "studio.material_analysis_retry",
            "studio.material_check_release",
            "social.accounts_list",
        ],
    ),
    (
        SOCIAL,
        &[
            "content.tree",
            "content.olay_view",
            "content.analysis_queue",
            "content.posts",
            "content.post_get",
            "content.files_add",
            "content.special_day_skip",
            "content.post_dismiss",
            "studio.calendar_set",
            "studio.olays_list",
            "studio.olay_get",
            "studio.olay_create",
            "studio.olay_update",
            "studio.olay_confirm",
            "studio.material_tag",
            "studio.material_bind",
            "studio.material_free",
            "studio.material_permission",
            "studio.material_delete",
            "studio.material_intelligence_get",
            "studio.material_intelligence_list",
            "studio.material_intelligence_update",
            "studio.material_analysis_retry",
            "studio.material_check_release",
        ],
    ),
    (
        crate::usecases::modules::IDEAS,
        &[
            "content.tree",
            "content.posts",
            "content.post_get",
            "content.special_day_skip",
            "studio.calendar_set",
            // A special day's photo is added, permitted and judged where the day is planned.
            "content.files_add",
            "studio.material_permission",
            "studio.material_tag",
        ],
    ),
    (
        MATERIALS,
        &[
            "studio.material_production_request",
            "studio.brand_set",
            // Its file-use settings read the calendar's policy and save it.
            "studio.calendar_list",
            "studio.material_policy_set",
        ],
    ),
    (
        crate::usecases::modules::ADS,
        &[
            "studio.material_permission",
            "studio.material_free",
            "content.files_add",
        ],
    ),
];

/// The modules a customer answers besides the inbox: a campaign's mail, a prospect's first
/// message. Each opens the conversation it started, its person and its journey,
/// without the inbox.
pub const ANSWERING: [&str; 2] = ["outreach", "prospects"];
const INBOX: &str = "inbox";

/// Every module that does use case `id` as part of its own job: the one that owns it
/// ([`gating_module`]), each whose tools hold it ([`seats::MODULE_TOOLS`]), each whose screen
/// needs it ([`ALSO`]), and for the inbox's each module a customer answers ([`ANSWERING`]). Any one of them installed is enough (owner 2026-12-22: every module works
/// without another). Empty for a use case no module gates: the shared tools every agent has
/// ([`seats::SHARED_TOOLS`]) among them.
pub fn gating_modules(id: &str) -> Vec<&'static str> {
    let Some(owner) = gating_module(id) else {
        return Vec::new();
    };
    let tool = crate::catalog::find(id).and_then(|uc| uc.mcp_tool);
    if tool.is_some_and(|t| seats::SHARED_TOOLS.contains(&t)) || SHARED_PANEL.contains(&id) {
        return Vec::new();
    }
    let mut modules = vec![owner];
    if owner == INBOX {
        // Whoever writes to customers reads and answers what they write back.
        modules.extend(ANSWERING);
    }
    modules.extend(tool.map(seats::modules_of_tool).unwrap_or_default());
    modules.extend(
        ALSO.iter()
            .filter(|(_, needs)| needs.contains(&id))
            .map(|(module, _)| *module),
    );
    let mut seen = std::collections::BTreeSet::new();
    modules.retain(|m| seen.insert(*m));
    modules
}

/// A gate under which no workspace has an approved strategy, for tests over in-memory ports; the
/// binary serves the gate answered from the database (`jt_pg::PgStrategyGate`).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoStrategyYet;

#[async_trait]
impl StrategyGate for NoStrategyYet {
    async fn has_approved_strategy(&self, _ws: WorkspaceId) -> Result<bool, AppError> {
        Ok(false)
    }
}

/// Lets `uc` run in workspace `ws` (whose status is `ws_status`) or refuses it. The caller must
/// already have been authenticated.
///
/// Two independent checks, in this order:
/// 1. The workspace must be `Active`, unless `uc`'s status exemption lets it run in `ws_status`
///    (`auth.*`, `workspace.*`, `platform.*` in every status; `strategy.*` and `work.*` while
///    `PendingPayment` too, never while `Suspended`); else `WORKSPACE_INACTIVE`
///    (`details.status`), whatever the strategy.
/// 2. A `Gated` use case needs an approved strategy, else `STRATEGY_REQUIRED`; `gate` is asked
///    only then.
/// 3. A use case that is some module's work ([`gating_modules`]) needs one of its modules
///    installed ([`stops_when_removed`]: every module but the knowledge base always is), else
///    `MODULE_NOT_INSTALLED` (`details.module`: its owner).
/// 4. Of those installed, one needs its capability requirements met, else `CAPABILITY_REQUIRED`
///    (`details.module`, `details.missing`); not for what gets it that capability ([`SETUP`]) or
///    needs none ([`NEEDS_NO_ACCOUNT`]).
pub async fn check_gate(
    uc: &UseCase,
    ws_status: WorkspaceStatus,
    gate: &dyn StrategyGate,
    ws: WorkspaceId,
) -> Result<(), AppError> {
    if !uc.status_exemption.allows(ws_status) {
        return Err(AppError::workspace_inactive(ws_status));
    }
    if uc.gate == GateMode::Gated && !gate.has_approved_strategy(ws).await? {
        return Err(AppError::strategy_required());
    }
    let modules = gating_modules(uc.id);
    let Some(owner) = modules.first() else {
        return Ok(());
    };
    let mut unmet = None;
    let states = gate.module_states(ws, &modules).await?;
    for (module, state) in modules.iter().zip(states) {
        if !state.installed && !SHARED_SETTINGS.contains(&uc.id) {
            continue;
        }
        if state.missing.is_empty() || SETUP.contains(&uc.id) || NEEDS_NO_ACCOUNT.contains(&uc.id) {
            return Ok(());
        }
        unmet.get_or_insert((*module, state.missing));
    }
    Err(match unmet {
        Some((module, missing)) => AppError::capability_required(module, missing),
        None => AppError::module_not_installed(owner),
    })
}

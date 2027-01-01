//! The use-case catalog: every use case with its gate mode, its two surfaces and its risk.
//!
//! The twin rule: a use case has both an MCP tool and a panel route unless it is `panel_only`
//! (no MCP tool) or `mcp_only` (no panel route), never both.
//!
//! Two independent checks guard a use case ([`crate::gate::check_gate`]): the workspace-status
//! check (the workspace must be `active`), which every use case meets unless its
//! [`UseCase::status_exemption`] lets it run in the workspace's status, and the strategy gate,
//! which only [`GateMode::Gated`] use cases meet.

use jt_tenancy::WorkspaceStatus;
use serde::Serialize;

use GateMode::Exempt;
use Risk::{Destructive, Read, Spend, Write};

/// Whether the strategy gate applies to a use case. The workspace-status check is separate
/// ([`UseCase::status_exemption`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GateMode {
    /// Runs without an approved strategy; the caller must still be authenticated.
    Exempt,
    /// Needs an approved strategy.
    Gated,
}

/// Which workspace statuses besides `active` a use case runs in: the workspace-status check of
/// [`crate::gate::check_gate`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusExemption {
    /// Only while the workspace is `active`: every use case but those below.
    Never,
    /// While it is `active` or `pending_payment`, never while it is `suspended`: the strategy
    /// (`strategy.*`) and the pending work (`work.*`), which may be prepared before payment.
    PendingPayment,
    /// Whatever its status: identity, the workspace itself and the platform (`auth.*`,
    /// `workspace.*`, `platform.*`).
    Always,
}

impl StatusExemption {
    /// Whether a use case with this exemption runs in a workspace whose status is `status`.
    pub const fn allows(self, status: WorkspaceStatus) -> bool {
        matches!(
            (self, status),
            (_, WorkspaceStatus::Active)
                | (StatusExemption::Always, _)
                | (
                    StatusExemption::PendingPayment,
                    WorkspaceStatus::PendingPayment
                )
        )
    }
}

/// How much harm a call can do; shown to agents with every tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Read,
    Write,
    Spend,
    Destructive,
}

/// One use case and how it is exposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseCase {
    /// Dotted id, e.g. `team.invite`.
    pub id: &'static str,
    pub gate: GateMode,
    /// The MCP tool name, `jeeta_<domain>_<action>` ([`portable_tool_name`]); the old dotted
    /// spelling `jeeta.<domain>.<action>` is still accepted as an alias ([`by_mcp_tool`]).
    pub mcp_tool: Option<&'static str>,
    /// HTTP method and path of the panel route, e.g. `("GET", "/api/team")`.
    pub panel_route: Option<(&'static str, &'static str)>,
    /// Reachable from the panel only; then `mcp_tool` is `None`.
    pub panel_only: bool,
    /// Reachable from the MCP gate only, for a call only an agent makes (its check-in); then
    /// `panel_route` is `None`. Never set together with `panel_only`.
    pub mcp_only: bool,
    /// Which statuses besides `active` it runs in. Identity, workspace and platform use cases
    /// (`auth.*`, `workspace.*`, `platform.*`) run in every status; the strategy and the pending
    /// work (`strategy.*`, `work.*`) also while the workspace is `pending_payment`, so the
    /// strategy may be worked out before payment and an agent may ask what is pending meanwhile,
    /// but not while it is `suspended`. Every other use case answers `WORKSPACE_INACTIVE` unless
    /// its workspace is `active`, whatever its [`GateMode`].
    pub status_exemption: StatusExemption,
    pub risk: Risk,
}

/// The id prefixes whose use cases run whatever the workspace's status
/// ([`StatusExemption::Always`]).
pub const STATUS_EXEMPT_PREFIXES: &[&str] = &["auth.", "workspace.", "platform."];

/// The id prefixes whose use cases also run while the workspace is `pending_payment`
/// ([`StatusExemption::PendingPayment`]), but not while it is `suspended`.
pub const PENDING_PAYMENT_EXEMPT_PREFIXES: &[&str] = &["strategy.", "work."];

/// The use cases that record a business's objection or erase its data: an objection must always
/// be recordable, so they run whatever the workspace's status ([`StatusExemption::Always`]) and
/// without an approved strategy ([`GateMode::Exempt`]).
pub const OBJECTION_USE_CASES: &[&str] = &["prospects.do_not_contact", "prospects.erase"];

/// A device bridge waiting to be paired (`usecases::devices::pairing`): it has no key Jeeta knows
/// and so no workspace yet, so no workspace's status can bind it ([`StatusExemption::Always`]).
pub const UNPAIRED_BRIDGE_USE_CASES: &[&str] = &["devices.pair.start", "devices.pair.status"];

/// The status exemption of use case `id`. The exact `billing.status` row is Always and
/// `billing.report_payment` and `billing.activate` are PendingPayment; no other billing name is exempt.
/// The agents' way to the panel's steps (`panel.*`) is Always: the step it runs answers for itself.
/// The [`OBJECTION_USE_CASES`], the [`UNPAIRED_BRIDGE_USE_CASES`] and the navigation registry
/// `modules.list` are Always.
/// For other rows: [`StatusExemption::Always`] for one of
/// [`STATUS_EXEMPT_PREFIXES`], [`StatusExemption::PendingPayment`] for one of
/// [`PENDING_PAYMENT_EXEMPT_PREFIXES`], else [`StatusExemption::Never`].
pub const fn status_exemption(id: &str) -> StatusExemption {
    if equals(id, "modules.list")
        || equals(id, "ops.health")
        || equals(id, "billing.status")
        || equals_any(id, OBJECTION_USE_CASES)
        || equals_any(id, UNPAIRED_BRIDGE_USE_CASES)
        || starts_with(id, "panel.")
        || starts_with_any(id, STATUS_EXEMPT_PREFIXES)
    {
        StatusExemption::Always
    } else if equals(id, "billing.activate")
        || equals(id, "billing.report_payment")
        || starts_with_any(id, PENDING_PAYMENT_EXEMPT_PREFIXES)
    {
        StatusExemption::PendingPayment
    } else {
        StatusExemption::Never
    }
}

/// Whether `id` starts with one of `prefixes`, usable in a constant.
const fn equals(a: &str, b: &str) -> bool {
    a.len() == b.len() && starts_with(a, b)
}

/// Whether `id` is one of `ids`, usable in a constant.
const fn equals_any(id: &str, ids: &[&str]) -> bool {
    let mut i = 0;
    while i < ids.len() {
        if equals(id, ids[i]) {
            return true;
        }
        i += 1;
    }
    false
}

const fn starts_with_any(id: &str, prefixes: &[&str]) -> bool {
    let mut i = 0;
    while i < prefixes.len() {
        if starts_with(id, prefixes[i]) {
            return true;
        }
        i += 1;
    }
    false
}

/// `str::starts_with`, usable in a constant.
const fn starts_with(text: &str, prefix: &str) -> bool {
    let (text, prefix) = (text.as_bytes(), prefix.as_bytes());
    if text.len() < prefix.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if text[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// A use case reachable from both the MCP gate and the panel.
const fn twin(
    id: &'static str,
    gate: GateMode,
    mcp_tool: &'static str,
    route: (&'static str, &'static str),
    risk: Risk,
) -> UseCase {
    UseCase {
        id,
        gate,
        mcp_tool: Some(mcp_tool),
        panel_route: Some(route),
        panel_only: false,
        mcp_only: false,
        status_exemption: status_exemption(id),
        risk,
    }
}

/// A use case reachable from the panel only.
const fn panel_only(
    id: &'static str,
    gate: GateMode,
    route: (&'static str, &'static str),
    risk: Risk,
) -> UseCase {
    UseCase {
        id,
        gate,
        mcp_tool: None,
        panel_route: Some(route),
        panel_only: true,
        mcp_only: false,
        status_exemption: status_exemption(id),
        risk,
    }
}

/// A use case reachable from the MCP gate only: a call no person makes.
const fn mcp_only(id: &'static str, gate: GateMode, mcp_tool: &'static str, risk: Risk) -> UseCase {
    UseCase {
        id,
        gate,
        mcp_tool: Some(mcp_tool),
        panel_route: None,
        panel_only: false,
        mcp_only: true,
        status_exemption: status_exemption(id),
        risk,
    }
}

/// Every use case of this release. The inbox answers customers without an approved strategy;
/// only `inbox.send`, which starts commercial contact, needs one.
#[rustfmt::skip]
pub static CATALOG: &[UseCase] = &[
    twin("studio.overview", GateMode::Gated, "jeeta_studio_overview", ("GET", "/api/studio/overview"), Read),
    twin("studio.ledger", Exempt, "jeeta_studio_ledger", ("GET", "/api/studio/ledger"), Read),
    twin("studio.ledger_export", Exempt, "jeeta_studio_ledger_export", ("POST", "/api/studio/ledger/export"), Read),
    twin("studio.adsets_list", GateMode::Gated, "jeeta_studio_adsets_list", ("GET", "/api/studio/adsets"), Read),
    twin("studio.adset_bind", GateMode::Gated, "jeeta_studio_adset_bind", ("POST", "/api/studio/adsets/bind"), Write),
    twin("studio.budget_move", GateMode::Gated, "jeeta_studio_budget_move", ("POST", "/api/studio/budget-moves"), Spend),

    twin("studio.learned", GateMode::Gated, "jeeta_studio_learned", ("GET", "/api/studio/learned"), Read),
    twin("studio.judgment_record", GateMode::Gated, "jeeta_studio_judgment_record", ("POST", "/api/studio/judgments"), Write),
    // The materials library needs no approved strategy (spec 2026-11-03 D35), nor its uploads.
    twin("studio.file_upload", Exempt, "jeeta_studio_file_upload", ("POST", "/api/studio/files"), Write),
    // A person's upload as a raw stream (design 2026-11-29 §5.6.5): a phone holding a 200 MB file
    // as base64 text fails; agents keep `studio.file_upload`.
    panel_only("studio.file_stream", Exempt, ("POST", "/api/studio/files/stream"), Write),
    // An agent's file on its own machine, sent by its shell to a single-use link (`PUT
    // /mcp/upload/<token>`) instead of base64 in a tool argument; a person streams instead.
    mcp_only("studio.file_upload_link", Exempt, "jeeta_studio_file_upload_link", Write),
    // Giving up a file half sent in parts: its staged bytes go.
    panel_only("studio.file_stream_abort", Exempt, ("DELETE", "/api/studio/files/stream"), Write),
    twin("studio.piece_submit", GateMode::Gated, "jeeta_studio_piece_submit", ("POST", "/api/studio/slots/{slot_id}/piece"), Write),
    twin("studio.pending", GateMode::Gated, "jeeta_studio_pending", ("GET", "/api/studio/pending"), Read),
    twin("studio.slot_get", GateMode::Gated, "jeeta_studio_slot_get", ("GET", "/api/studio/slots/{slot_id}"), Read),
    twin("studio.slot_cancel", GateMode::Gated, "jeeta_studio_slot_cancel", ("POST", "/api/studio/slots/{slot_id}/cancel"), Write),
    twin("studio.trend_record", GateMode::Gated, "jeeta_studio_trend_record", ("POST", "/api/studio/trends"), Write),
    twin("studio.hypothesis_propose", GateMode::Gated, "jeeta_studio_hypothesis_propose", ("POST", "/api/studio/hypotheses/proposals"), Write),
    twin("studio.brake", Exempt, "jeeta_studio_brake", ("POST", "/api/studio/brake"), Write),
    twin("studio.approve", GateMode::Gated, "jeeta_studio_approve", ("POST", "/api/studio/approvals"), Write),
    // The TikTok posting screen: a human's alone (TikTok's Content Sharing Guidelines), so no agent tool.
    panel_only("studio.tiktok_posting", GateMode::Gated, ("GET", "/api/studio/slots/{slot_id}/tiktok"), Read),
    panel_only("studio.tiktok_post", GateMode::Gated, ("POST", "/api/studio/slots/{slot_id}/tiktok"), Write),
    // A published TikTok post's counters, beside the screen in the slot's detail.
    panel_only("studio.tiktok_metrics", GateMode::Gated, ("GET", "/api/studio/slots/{slot_id}/tiktok/metrics"), Read),
    // The materials library (spec 2026-11-03 §5.2): exempt from the strategy gate (D35), never
    // from the workspace-status check.
    // Production projects prepare media before strategy approval; only scheduling is gated.
    // The content page's read model (design 2026-11-18 §5): one module, the olay at its root.
    panel_only("content.tree", Exempt, ("GET", "/api/content/tree"), Read),
    panel_only("content.analysis_queue", Exempt, ("GET", "/api/content/analysis-queue"), Read),
    panel_only("content.areas", Exempt, ("GET", "/api/content/areas"), Read),
    twin("content.olay_view", Exempt, "jeeta_content_olay_view", ("GET", "/api/content/olays/{olay_id}"), Read),
    twin("content.area_claim", Exempt, "jeeta_content_area_claim", ("POST", "/api/content/areas/{project_id}/claim"), Write),
    twin("content.area_progress", Exempt, "jeeta_content_area_progress", ("POST", "/api/content/areas/{project_id}/progress"), Write),
    twin("content.area_release", Exempt, "jeeta_content_area_release", ("POST", "/api/content/areas/{project_id}/release"), Write),
    twin("content.area_deliver", GateMode::Gated, "jeeta_content_area_deliver", ("POST", "/api/content/areas/{project_id}/delivery"), Write),
    panel_only("content.area_redo", Exempt, ("POST", "/api/content/areas/{project_id}/redo"), Write),
    panel_only("content.delivery_accept", GateMode::Gated, ("POST", "/api/content/areas/{project_id}/delivery/accept"), Write),
    // The content studio's agent surface (design 2026-11-29 "İçerik üretim stüdyosu" §10.1):
    // preparation, exempt from the strategy gate as the content steps are.
    twin("content.studio_get", Exempt, "jeeta_content_studio_get", ("GET", "/api/content/areas/{project_id}/studio/state"), Read),
    mcp_only("content.edit_plan", Exempt, "jeeta_content_edit_plan", Write),
    twin("content.edit_command", Exempt, "jeeta_content_edit_command", ("POST", "/api/content/edits/{edit_id}/commands"), Write),
    mcp_only("content.render_add", Exempt, "jeeta_content_render_add", Write),
    mcp_only("content.run_record", Exempt, "jeeta_content_run_record", Write),
    mcp_only("content.models_declare", Exempt, "jeeta_content_models_declare", Write),
    twin("content.models_list", Exempt, "jeeta_content_models_list", ("GET", "/api/content/models"), Read),
    // The person's side of the studio (§10.1, PR 4): panel only, a person in person writes.
    panel_only("content.studio_graph", Exempt, ("GET", "/api/content/areas/{project_id}/studio"), Read),
    panel_only("content.studio_node", Exempt, ("GET", "/api/content/areas/{project_id}/studio/nodes/{node_id}"), Read),
    panel_only("content.studio_set", Exempt, ("PUT", "/api/content/areas/{project_id}/studio"), Write),
    panel_only("content.step_edit", Exempt, ("PUT", "/api/content/areas/{project_id}/steps/{step}"), Write),
    panel_only("content.step_approve", Exempt, ("POST", "/api/content/areas/{project_id}/studio/nodes/{node_id}/approve"), Write),
    panel_only("content.models_default_set", Exempt, ("PUT", "/api/content/models/defaults"), Write),
    // Paylaşımlar (design 2026-11-19 "Paylaşımlar and Bilgi bankası" §3.1): a person's page, open
    // before any frame exists.
    panel_only("content.posts", Exempt, ("GET", "/api/content/posts"), Read),
    panel_only("content.post_get", Exempt, ("GET", "/api/content/posts/{row_id}"), Read),
    panel_only("content.post_request", Exempt, ("POST", "/api/content/post-requests"), Write),
    // A person's own finished content: their words and files, no agent in between.
    panel_only("content.own_make", GateMode::Gated, ("POST", "/api/content/own"), Write),
    panel_only("content.files_add", Exempt, ("POST", "/api/content/files"), Write),
    panel_only("content.special_day_skip", Exempt, ("POST", "/api/content/special-days/{key}/{year}/skip"), Write),
    panel_only("content.version_cancel", Exempt, ("POST", "/api/content/areas/{project_id}/versions/{version_id}/cancel"), Write),
    panel_only("content.post_dismiss", Exempt, ("POST", "/api/content/posts/{row_id}/dismiss"), Write),
    twin("social.version_schedule", GateMode::Gated, "jeeta_social_version_schedule", ("POST", "/api/social/versions/schedule"), Write),
    twin("social.post_plan", GateMode::Gated, "jeeta_social_post_plan", ("POST", "/api/social/posts"), Write),
    twin("social.time_check", GateMode::Gated, "jeeta_social_time_check", ("GET", "/api/social/time-check"), Read),
    twin("social.versions_waiting", Exempt, "jeeta_social_versions_waiting", ("GET", "/api/social/packages"), Read),
    twin("social.accounts_list", Exempt, "jeeta_social_accounts_list", ("GET", "/api/social/accounts"), Read),
    twin("social.account_get", Exempt, "jeeta_social_account_get", ("GET", "/api/social/accounts/{capability_id}"), Read),
    panel_only("social.account_pause", Exempt, ("POST", "/api/social/accounts/{capability_id}/pause"), Write),
    // The plan page (`usecases::social::plan_page`): a person opens its link; whoever holds the
    // link sees the coming posts and answers those that wait, with no account and no agent.
    panel_only("social.plan_link_get", Exempt, ("GET", "/api/social/plan-link"), Read),
    panel_only("social.plan_link_open", Exempt, ("POST", "/api/social/plan-link"), Write),
    panel_only("social.plan_link_close", Exempt, ("DELETE", "/api/social/plan-link"), Write),
    panel_only("plan.page", Exempt, ("GET", "/api/plan/{token}"), Read),
    panel_only("plan.post", Exempt, ("GET", "/api/plan/{token}/posts/{row_id}"), Read),
    panel_only("plan.approve", Exempt, ("POST", "/api/plan/{token}/posts/{row_id}/approve"), Write),
    panel_only("plan.change", Exempt, ("POST", "/api/plan/{token}/posts/{row_id}/change"), Write),
    // A connected account's own posts as its platform published them, read on demand for the
    // brand scan (docs/operations/brand-scan.md); nothing is stored. Agent reads: no panel route.
    // An agent's second look at a scheduled post; a person reads and cancels it in the calendar.
    mcp_only("social.post_check", GateMode::Gated, "jeeta_social_post_check", Write),
    mcp_only("social.own_posts", Exempt, "jeeta_social_own_posts", Read),
    mcp_only("social.own_post_image", Exempt, "jeeta_social_own_post_image", Read),
    mcp_only("social.own_post", Exempt, "jeeta_social_own_post", Read),
    mcp_only("social.audience", Exempt, "jeeta_social_audience", Read),
    // Reklam yönetimi (design 2026-11-10 §8). A person's decisions are panel-only; an agent
    // proposes through its tool alone.
    twin("ads.campaigns_list", Exempt, "jeeta_ads_campaigns_list", ("GET", "/api/ads/campaigns"), Read),
    panel_only("ads.campaign_open", Exempt, ("POST", "/api/ads/campaigns"), Spend),
    twin("ads.campaign_get", Exempt, "jeeta_ads_campaign_get", ("GET", "/api/ads/campaigns/{campaign_id}"), Read),
    panel_only("ads.campaign_update", GateMode::Gated, ("PATCH", "/api/ads/campaigns/{campaign_id}"), Write),
    mcp_only("ads.campaign_propose", GateMode::Gated, "jeeta_ads_campaign_propose", Write),
    panel_only("ads.campaign_approve", GateMode::Gated, ("POST", "/api/ads/campaigns/{campaign_id}/approve"), Spend),
    panel_only("ads.campaign_decline", Exempt, ("POST", "/api/ads/campaigns/{campaign_id}/decline"), Write),
    twin("ads.campaign_claim", Exempt, "jeeta_ads_campaign_claim", ("POST", "/api/ads/campaigns/{campaign_id}/claim"), Write),
    twin("ads.campaign_release", Exempt, "jeeta_ads_campaign_release", ("POST", "/api/ads/campaigns/{campaign_id}/release"), Write),
    twin("ads.plan_submit", GateMode::Gated, "jeeta_ads_plan_submit", ("POST", "/api/ads/campaigns/{campaign_id}/plan"), Spend),
    twin("ads.campaign_move", GateMode::Gated, "jeeta_ads_campaign_move", ("POST", "/api/ads/campaigns/{campaign_id}/moves"), Write),
    twin("ads.campaign_pause", Exempt, "jeeta_ads_campaign_pause", ("POST", "/api/ads/campaigns/{campaign_id}/pause"), Write),
    panel_only("ads.campaign_resume", GateMode::Gated, ("POST", "/api/ads/campaigns/{campaign_id}/resume"), Spend),
    panel_only("ads.campaign_end", Exempt, ("POST", "/api/ads/campaigns/{campaign_id}/end"), Write),
    twin("ads.ad_preview", Exempt, "jeeta_ads_ad_preview", ("GET", "/api/ads/campaigns/{campaign_id}/ads/{index}/preview"), Read),
    mcp_only("ads.breakdown", Exempt, "jeeta_ads_breakdown", Read),
    mcp_only("ads.placement_check", Exempt, "jeeta_ads_placement_check", Read),
    mcp_only("ads.placement_controls_get", Exempt, "jeeta_ads_placement_controls_get", Read),
    mcp_only("ads.placement_controls_set", Exempt, "jeeta_ads_placement_controls_set", Write),
    mcp_only("ads.audiences_list", Exempt, "jeeta_ads_audiences_list", Read),
    mcp_only("ads.audience_create", Exempt, "jeeta_ads_audience_create", Write),
    // What the advertising really cost, its bills, and the website's signals.
    twin("ads.book_get", Exempt, "jeeta_ads_book_get", ("GET", "/api/ads/book"), Read),
    twin("ads.invoice_save", Exempt, "jeeta_ads_invoice_save", ("POST", "/api/ads/invoices"), Write),
    panel_only("ads.tax_set", Exempt, ("PUT", "/api/ads/tax"), Write),
    mcp_only("ads.signals_check", Exempt, "jeeta_ads_signals_check", Read),
    // A test between a campaign's own ads: the record, where it stands, and its end.
    mcp_only("ads.test_set", Exempt, "jeeta_ads_test_set", Write),
    mcp_only("ads.test_read", Exempt, "jeeta_ads_test_read", Read),
    mcp_only("ads.test_close", Exempt, "jeeta_ads_test_close", Write),
    twin("studio.project_list", Exempt, "jeeta_studio_project_list", ("GET", "/api/studio/projects"), Read),
    twin("studio.project_create", Exempt, "jeeta_studio_project_create", ("POST", "/api/studio/projects"), Write),
    twin("studio.project_get", Exempt, "jeeta_studio_project_get", ("GET", "/api/studio/projects/{project_id}"), Read),
    twin("studio.project_update", Exempt, "jeeta_studio_project_update", ("PATCH", "/api/studio/projects/{project_id}"), Write),
    twin("studio.project_materials", Exempt, "jeeta_studio_project_materials", ("POST", "/api/studio/projects/{project_id}/materials"), Write),
    twin("studio.project_request", Exempt, "jeeta_studio_project_request", ("POST", "/api/studio/projects/{project_id}/requests"), Write),
    twin("studio.project_request_update", Exempt, "jeeta_studio_project_request_update", ("PATCH", "/api/studio/projects/{project_id}/requests/{request_id}"), Write),
    panel_only("studio.project_production", Exempt, ("POST", "/api/studio/projects/{project_id}/productions"), Write),
    twin("studio.project_publication", Exempt, "jeeta_studio_project_publication", ("POST", "/api/studio/projects/{project_id}/publications"), Write),
    twin("studio.project_schedule", GateMode::Gated, "jeeta_studio_project_schedule", ("POST", "/api/studio/projects/{project_id}/outputs/{output_id}/schedule"), Write),
    twin("studio.olays_list", Exempt, "jeeta_studio_olays_list", ("GET", "/api/studio/olays"), Read),
    twin("studio.olay_get", Exempt, "jeeta_studio_olay_get", ("GET", "/api/studio/olays/{olay_id}"), Read),
    twin("studio.olay_create", Exempt, "jeeta_studio_olay_create", ("POST", "/api/studio/olays"), Write),
    twin("studio.olay_update", Exempt, "jeeta_studio_olay_update", ("PATCH", "/api/studio/olays/{olay_id}"), Write),
    twin("studio.materials_list", Exempt, "jeeta_studio_materials_list", ("GET", "/api/studio/materials"), Read),
    twin("studio.material_get", Exempt, "jeeta_studio_material_get", ("GET", "/api/studio/materials/{material_id}"), Read),
    twin("studio.material_intelligence_list", Exempt, "jeeta_studio_material_intelligence_list", ("GET", "/api/studio/material-intelligence"), Read),
    panel_only("studio.material_production_request", Exempt, ("POST", "/api/studio/material-productions"), Write),
    twin("studio.material_production_list", Exempt, "jeeta_studio_material_production_list", ("GET", "/api/studio/material-productions"), Read),
    mcp_only("studio.material_production_claim", Exempt, "jeeta_studio_material_production_claim", Write),
    mcp_only("studio.material_production_complete", Exempt, "jeeta_studio_material_production_complete", Write),
    mcp_only("studio.material_production_fail", Exempt, "jeeta_studio_material_production_fail", Write),
    twin("studio.material_intelligence_get", Exempt, "jeeta_studio_material_intelligence_get", ("GET", "/api/studio/materials/{material_id}/intelligence"), Read),
    twin("studio.material_preview", Exempt, "jeeta_studio_material_preview", ("GET", "/api/studio/materials/{material_id}/preview"), Read),
    twin("studio.material_analysis_retry", Exempt, "jeeta_studio_material_analysis_retry", ("POST", "/api/studio/materials/{material_id}/analysis/retry"), Write),
    panel_only("studio.material_intelligence_update", Exempt, ("PATCH", "/api/studio/materials/{material_id}/intelligence"), Write),
    mcp_only("studio.material_analysis_claim", Exempt, "jeeta_studio_material_analysis_claim", Write),
    mcp_only("studio.material_analysis_complete", Exempt, "jeeta_studio_material_analysis_complete", Write),
    mcp_only("studio.material_analysis_fail", Exempt, "jeeta_studio_material_analysis_fail", Write),
    twin("studio.material_add", Exempt, "jeeta_studio_material_add", ("POST", "/api/studio/materials"), Write),
    twin("studio.material_tag", Exempt, "jeeta_studio_material_tag", ("PATCH", "/api/studio/materials/{material_id}/tags"), Write),
    twin("studio.material_rights", Exempt, "jeeta_studio_material_rights", ("PUT", "/api/studio/materials/{material_id}/rights"), Write),
    twin("studio.slot_materials", Exempt, "jeeta_studio_slot_materials", ("GET", "/api/studio/slots/{slot_id}/materials"), Read),
    twin("studio.calendar_list", Exempt, "jeeta_studio_calendar_list", ("GET", "/api/studio/calendar"), Read),
    twin("studio.shoot_list", Exempt, "jeeta_studio_shoot_list", ("GET", "/api/studio/shoot-requests"), Read),
    twin("studio.shoot_request", Exempt, "jeeta_studio_shoot_request", ("POST", "/api/studio/shoot-requests"), Write),
    twin("studio.shoot_resolve", Exempt, "jeeta_studio_shoot_resolve", ("POST", "/api/studio/shoot-requests/{request_id}/resolve"), Write),
    twin("studio.shoot_plan", Exempt, "jeeta_studio_shoot_plan", ("POST", "/api/studio/shoot-plan"), Write),
    // The shoot page (`usecases::materials::shoot_page`): a person opens its link; whoever holds the
    // link sees what is to be shot and sends it, with no account and no agent.
    panel_only("studio.shoot_link_get", Exempt, ("GET", "/api/studio/shoot-link"), Read),
    panel_only("studio.shoot_link_open", Exempt, ("POST", "/api/studio/shoot-link"), Write),
    panel_only("studio.shoot_link_close", Exempt, ("DELETE", "/api/studio/shoot-link"), Write),
    panel_only("shoot.page", Exempt, ("GET", "/api/shoot/{token}"), Read),
    panel_only("shoot.file", Exempt, ("POST", "/api/shoot/{token}/files"), Write),
    panel_only("shoot.file_abort", Exempt, ("DELETE", "/api/shoot/{token}/files"), Write),
    panel_only("shoot.send", Exempt, ("POST", "/api/shoot/{token}/requests/{request_id}"), Write),
    // A human's decisions (D4): an owner or manager in the panel, never an agent.
    panel_only("studio.olay_confirm", Exempt, ("POST", "/api/studio/olays/{olay_id}/confirm"), Write),
    panel_only("studio.material_permission", Exempt, ("PUT", "/api/studio/materials/{material_id}/permission"), Write),
    panel_only("studio.material_free", Exempt, ("POST", "/api/studio/materials/{material_id}/free"), Write),
    panel_only("studio.material_bind", Exempt, ("POST", "/api/studio/materials/{material_id}/bind"), Write),
    panel_only("studio.material_delete", Exempt, ("POST", "/api/studio/materials/{material_id}/delete"), Destructive),
    panel_only("studio.calendar_set", Exempt, ("PUT", "/api/studio/calendar/{key}/{year}"), Write),
    panel_only("studio.material_policy_set", Exempt, ("PUT", "/api/studio/materials/policy"), Write),
    // Composed posts (an agent renders slides and story frames from the library's photos; the
    // brand tokens have no panel form yet).
    mcp_only("studio.post_templates", Exempt, "jeeta_studio_post_templates", Read),
    mcp_only("studio.post_render", Exempt, "jeeta_studio_post_render", Write),
    mcp_only("studio.brand_get", Exempt, "jeeta_studio_brand_get", Read),
    mcp_only("studio.brand_set", Exempt, "jeeta_studio_brand_set", Write),
    // Releasing a slot's caption findings (spec 2026-11-03 §7, D19): a human's, behind the
    // strategy gate as the slot's other writes are.
    panel_only("studio.material_check_release", GateMode::Gated, ("POST", "/api/studio/slots/{slot_id}/material-check/release"), Write),
    // Olay-driven publishing (spec 2026-11-03 §14): they plan content, so behind the strategy
    // gate; the posting policy is a human's.
    twin("studio.post_requests", GateMode::Gated, "jeeta_studio_post_requests", ("GET", "/api/studio/post-requests"), Read),
    twin("studio.posts_propose", GateMode::Gated, "jeeta_studio_posts_propose", ("POST", "/api/studio/post-requests/{request_id}/proposal"), Write),
    twin("studio.posts_list", GateMode::Gated, "jeeta_studio_posts_list", ("GET", "/api/studio/posts"), Read),
    twin("studio.weekly_summary", GateMode::Gated, "jeeta_studio_weekly_summary", ("GET", "/api/studio/summary"), Read),
    panel_only("studio.posting_policy_set", Exempt, ("PUT", "/api/studio/posting-policy"), Write),
    // The inbox: reading and answering the workspace's own customers never waits for a marketing
    // strategy (owner decision of 2026-11-03), so every row is exempt from the strategy gate but
    // `inbox.send`, which writes to a person with commercial intent and may open a conversation
    // no customer started: outreach. None is exempt from the status check. A new row is gated
    // until it is named in the gate rule's EXEMPT_INBOX; the send fence still holds outreach and
    // metered sends from exempt rows to the strategy.
    twin("inbox.pending", Exempt, "jeeta_inbox_pending", ("GET", "/api/inbox/pending"), Read),
    twin("inbox.context", Exempt, "jeeta_inbox_context", ("GET", "/api/inbox/conversations/{conversation_id}/context"), Read),
    twin("inbox.conversations.list", Exempt, "jeeta_inbox_conversations_list", ("GET", "/api/inbox/conversations"), Read),
    // The platforms the panel's inbox is browsed by (`usecases::inbox::platforms`); an agent
    // names a platform to `conversations_list` directly.
    panel_only("inbox.platforms", Exempt, ("GET", "/api/inbox/platforms"), Read),
    twin("inbox.conversations.get", Exempt, "jeeta_inbox_conversations_get", ("GET", "/api/inbox/conversations/{conversation_id}"), Read),
    twin("inbox.messages.list", Exempt, "jeeta_inbox_messages_list", ("GET", "/api/inbox/conversations/{conversation_id}/messages"), Read),
    twin("inbox.message_media", Exempt, "jeeta_inbox_message_media", ("GET", "/api/inbox/messages/{message_id}/media"), Read),
    twin("inbox.message_original", Exempt, "jeeta_inbox_message_original", ("GET", "/api/inbox/messages/{message_id}/original"), Read),
    // The story a message is about, read in memory for the person looking (never kept, never an
    // agent's): `usecases::inbox::story`.
    panel_only("inbox.message_story", Exempt, ("GET", "/api/inbox/messages/{message_id}/story"), Read),
    twin("inbox.take_over", Exempt, "jeeta_inbox_take_over", ("POST", "/api/inbox/conversations/{conversation_id}/take-over"), Write),
    twin("inbox.hand_to_agent", Exempt, "jeeta_inbox_hand_to_agent", ("POST", "/api/inbox/conversations/{conversation_id}/hand-to-agent"), Write),
    twin("inbox.snooze", Exempt, "jeeta_inbox_snooze", ("POST", "/api/inbox/conversations/{conversation_id}/snooze"), Write),
    twin("inbox.unsnooze", Exempt, "jeeta_inbox_unsnooze", ("POST", "/api/inbox/conversations/{conversation_id}/unsnooze"), Write),
    twin("inbox.close", Exempt, "jeeta_inbox_close", ("POST", "/api/inbox/conversations/{conversation_id}/close"), Write),
    twin("inbox.reply", Exempt, "jeeta_inbox_reply", ("POST", "/api/inbox/conversations/{conversation_id}/reply"), Write),
    twin("inbox.people.search", Exempt, "jeeta_inbox_people_search", ("GET", "/api/inbox/people"), Read),
    twin("inbox.people.get", Exempt, "jeeta_inbox_people_get", ("GET", "/api/inbox/people/{person_id}"), Read),
    twin("inbox.people.erase", Exempt, "jeeta_inbox_people_erase", ("POST", "/api/inbox/people/{person_id}/erase"), Destructive),
    twin("inbox.people.create", Exempt, "jeeta_inbox_people_create", ("POST", "/api/inbox/people"), Write),
    twin("inbox.people.set_kind", Exempt, "jeeta_inbox_people_set_kind", ("POST", "/api/inbox/people/{person_id}/kind"), Write),
    twin("inbox.identities.add", Exempt, "jeeta_inbox_identities_add", ("POST", "/api/inbox/people/{person_id}/identities"), Write),
    twin("inbox.journeys.open", Exempt, "jeeta_inbox_journeys_open", ("POST", "/api/inbox/people/{person_id}/journeys"), Write),
    twin("inbox.events.report", Exempt, "jeeta_inbox_events_report", ("POST", "/api/inbox/journeys/{journey_id}/events"), Write),
    twin("inbox.lost_reasons.list", Exempt, "jeeta_inbox_lost_reasons_list", ("GET", "/api/inbox/lost-reasons"), Read),
    twin("inbox.lost_reasons.set", Exempt, "jeeta_inbox_lost_reasons_set", ("PUT", "/api/inbox/lost-reasons"), Write),
    twin("inbox.journeys.get", Exempt, "jeeta_inbox_journeys_get", ("GET", "/api/inbox/journeys/{journey_id}"), Read),
    twin("inbox.journeys.assign_owner", Exempt, "jeeta_inbox_journeys_assign_owner", ("POST", "/api/inbox/journeys/{journey_id}/owner"), Write),
    twin("inbox.status_labels.set", Exempt, "jeeta_inbox_status_labels_set", ("PUT", "/api/inbox/status-labels"), Write),
    twin("inbox.merges.list", Exempt, "jeeta_inbox_merges_list", ("GET", "/api/inbox/merges"), Read),
    twin("inbox.merges.apply", Exempt, "jeeta_inbox_merges_apply", ("POST", "/api/inbox/merges/{merge_id}/apply"), Write),
    twin("inbox.merges.undo", Exempt, "jeeta_inbox_merges_undo", ("POST", "/api/inbox/merges/{merge_id}/undo"), Destructive),
    twin("inbox.merges.refuse", Exempt, "jeeta_inbox_merges_refuse", ("POST", "/api/inbox/merges/{merge_id}/refuse"), Write),
    twin("inbox.tasks.create", Exempt, "jeeta_inbox_tasks_create", ("POST", "/api/inbox/journeys/{journey_id}/tasks"), Write),
    twin("inbox.tasks.complete", Exempt, "jeeta_inbox_tasks_complete", ("POST", "/api/inbox/tasks/{task_id}/complete"), Write),
    twin("inbox.tasks.list", Exempt, "jeeta_inbox_tasks_list", ("GET", "/api/inbox/tasks"), Read),
    twin("inbox.notes.add", Exempt, "jeeta_inbox_notes_add", ("POST", "/api/inbox/journeys/{journey_id}/notes"), Write),
    twin("inbox.consent.record", Exempt, "jeeta_inbox_consent_record", ("POST", "/api/inbox/people/{person_id}/consents"), Write),
    twin("inbox.consent.list", Exempt, "jeeta_inbox_consent_list", ("GET", "/api/inbox/people/{person_id}/consents"), Read),
    twin("inbox.suppressions.add", Exempt, "jeeta_inbox_suppressions_add", ("POST", "/api/inbox/people/{person_id}/suppressions"), Write),
    twin("inbox.suppressions.remove", Exempt, "jeeta_inbox_suppressions_remove", ("DELETE", "/api/inbox/people/{person_id}/suppressions/{channel}/{reason}"), Write),
    twin("inbox.send", GateMode::Gated, "jeeta_inbox_send", ("POST", "/api/inbox/people/{person_id}/send"), Write),
    // The email facts a one-to-one email needs (sender identity, the business basis): the same
    // store the campaigns read, without the campaigns module or an outreach permission.
    twin("inbox.email_settings_get", Exempt, "jeeta_inbox_email_settings_get", ("GET", "/api/inbox/email-settings"), Read),
    twin("inbox.email_settings_set", Exempt, "jeeta_inbox_email_settings_set", ("PUT", "/api/inbox/email-settings"), Write),
    twin("inbox.quotes.send", Exempt, "jeeta_inbox_quotes_send", ("POST", "/api/inbox/journeys/{journey_id}/quotes"), Write),
    twin("inbox.quotes.accept", Exempt, "jeeta_inbox_quotes_accept", ("POST", "/api/inbox/quotes/{id}/accept"), Write),
    twin("inbox.quotes.list", Exempt, "jeeta_inbox_quotes_list", ("GET", "/api/inbox/journeys/{journey_id}/quotes"), Read),
    twin("inbox.appointments.book", Exempt, "jeeta_inbox_appointments_book", ("POST", "/api/inbox/journeys/{journey_id}/appointments"), Write),
    twin("inbox.appointments.cancel", Exempt, "jeeta_inbox_appointments_cancel", ("POST", "/api/inbox/appointments/{id}/cancel"), Write),
    twin("inbox.appointments.held", Exempt, "jeeta_inbox_appointments_held", ("POST", "/api/inbox/appointments/{id}/held"), Write),
    // Comments (spec 2026-10-30 §7.1): answering customers is not planned growth work, so no
    // strategy is needed (owner decision 2026-11-03).
    twin("inbox.public.hide", Exempt, "jeeta_inbox_public_hide", ("POST", "/api/inbox/items/{item_id}/hide"), Write),
    twin("inbox.public.delete", Exempt, "jeeta_inbox_public_delete", ("POST", "/api/inbox/items/{item_id}/delete"), Destructive),
    twin("inbox.public.mark_handled", Exempt, "jeeta_inbox_public_mark_handled", ("POST", "/api/inbox/items/handled"), Write),
    twin("inbox.public.approve", Exempt, "jeeta_inbox_public_approve", ("POST", "/api/inbox/replies/{outbox_id}/approve"), Write),
    twin("inbox.public.discard", Exempt, "jeeta_inbox_public_discard", ("POST", "/api/inbox/replies/{outbox_id}/discard"), Write),
    twin("inbox.public.label", Exempt, "jeeta_inbox_public_label", ("POST", "/api/inbox/items/labels"), Write),
    // Comment rules: a comment that carries a keyword is owed a private reply.
    twin("inbox.comment_rules.list", Exempt, "jeeta_inbox_comment_rules_list", ("GET", "/api/inbox/comment-rules"), Read),
    twin("inbox.comment_rules.set", Exempt, "jeeta_inbox_comment_rules_set", ("PUT", "/api/inbox/comment-rules"), Write),
    mcp_only("inbox.comment_rules.due", Exempt, "jeeta_inbox_comment_rules_due", Read),
    // WhatsApp message templates: what Meta approved to be sent outside the 24-hour window.
    twin("inbox.whatsapp_templates.list", Exempt, "jeeta_inbox_whatsapp_templates_list", ("GET", "/api/inbox/whatsapp-templates"), Read),
    twin("inbox.whatsapp_templates.create", Exempt, "jeeta_inbox_whatsapp_templates_create", ("POST", "/api/inbox/whatsapp-templates"), Write),
    twin("inbox.whatsapp_templates.delete", Exempt, "jeeta_inbox_whatsapp_templates_delete", ("DELETE", "/api/inbox/whatsapp-templates"), Destructive),
    // The public side: complaints, crises, ready answers, jobs for a phone.
    twin("inbox.community.get", Exempt, "jeeta_inbox_community_get", ("GET", "/api/inbox/community"), Read),
    twin("inbox.community.set", Exempt, "jeeta_inbox_community_set", ("PUT", "/api/inbox/community"), Write),
    twin("inbox.community.open", Exempt, "jeeta_inbox_community_open", ("POST", "/api/inbox/community/records"), Write),
    twin("inbox.community.update", Exempt, "jeeta_inbox_community_update", ("POST", "/api/inbox/community/records/{id}"), Write),
    twin("inbox.community.report", Exempt, "jeeta_inbox_community_report", ("GET", "/api/inbox/community/report"), Read),
    mcp_only("inbox.community.check", Exempt, "jeeta_inbox_community_check", Write),
    mcp_only("inbox.ad_share.record", Exempt, "jeeta_inbox_ad_share_record", Write),

    panel_only("auth.register", Exempt, ("POST", "/api/auth/register"), Write),
    panel_only("auth.login", Exempt, ("POST", "/api/auth/login"), Write),
    panel_only("auth.logout", Exempt, ("POST", "/api/auth/logout"), Write),
    panel_only("auth.me", Exempt, ("GET", "/api/auth/me"), Read),
    // A person's own second step (`usecases::two_step`).
    panel_only("auth.two_step", Exempt, ("GET", "/api/auth/two-step"), Read),
    panel_only("auth.two_step_start", Exempt, ("POST", "/api/auth/two-step"), Write),
    panel_only("auth.two_step_confirm", Exempt, ("POST", "/api/auth/two-step/confirm"), Write),
    panel_only("auth.two_step_off", Exempt, ("POST", "/api/auth/two-step/off"), Write),
    // Self-service password recovery (`usecases::auth::request_password_reset`, `reset_password`):
    // asked for before anyone is signed in.
    panel_only("auth.forgot_password", Exempt, ("POST", "/api/auth/forgot-password"), Write),
    panel_only("auth.reset_password", Exempt, ("POST", "/api/auth/reset-password"), Write),
    // Verifying a new account's email (`usecases::auth::verify_email`, `resend_verification`):
    // asked for before anyone is signed in.
    panel_only("auth.verify_email", Exempt, ("POST", "/api/auth/verify-email"), Write),
    panel_only("auth.resend_verification", Exempt, ("POST", "/api/auth/resend-verification"), Write),
    // The MCP endpoint's OAuth consent page (`usecases::mcp_oauth`): a person's, never an agent's.
    panel_only("auth.oauth_request", Exempt, ("GET", "/api/oauth/requests/{handle}"), Read),
    panel_only("auth.oauth_decide", Exempt, ("POST", "/api/oauth/requests/{handle}/decision"), Write),
    panel_only("billing.status", Exempt, ("GET", "/api/billing"), Read),
    panel_only("billing.activate", Exempt, ("POST", "/api/billing/activate"), Write),
    twin("billing.report_payment", Exempt, "jeeta_billing_report_payment", ("POST", "/api/billing/payments"), Write),
    twin("modules.list", Exempt, "jeeta_modules_list", ("GET", "/api/workspace/modules"), Read),
    twin("modules.install", Exempt, "jeeta_modules_install", ("PUT", "/api/workspace/modules/{module_id}"), Write),
    // Each module's first steps, read from its records (`usecases::guide`), and a person's choice
    // to open the module without them.
    twin("modules.guide", Exempt, "jeeta_modules_guide", ("GET", "/api/workspace/guide"), Read),
    panel_only("modules.guide_close", Exempt, ("PUT", "/api/workspace/guide/{module_id}"), Write),
    // How each module answers the questions every module answers (`usecases::quality`).
    twin("modules.quality", Exempt, "jeeta_modules_quality", ("GET", "/api/workspace/quality"), Read),
    twin("modules.update", Exempt, "jeeta_modules_update", ("PATCH", "/api/workspace/modules/{module_id}"), Write),
    twin("modules.pin", Exempt, "jeeta_modules_pin", ("PUT", "/api/workspace/pins"), Write),
    twin("modules.remove", Exempt, "jeeta_modules_remove", ("DELETE", "/api/workspace/modules/{module_id}"), Write),
    twin("modules.copy_save", Exempt, "jeeta_modules_copy_save", ("POST", "/api/workspace/modules/{module_id}/copies"), Write),
    twin("modules.copies", Exempt, "jeeta_modules_copies", ("GET", "/api/workspace/copies"), Read),
    twin("modules.snapshots", Exempt, "jeeta_modules_snapshots", ("GET", "/api/workspace/modules/{module_id}/snapshots"), Read),
    twin("modules.snapshot_take", Exempt, "jeeta_modules_snapshot_take", ("POST", "/api/workspace/modules/{module_id}/snapshots"), Write),
    twin("modules.snapshot_check", Exempt, "jeeta_modules_snapshot_check", ("GET", "/api/workspace/snapshots/{snapshot_id}"), Read),
    // The fields a business adds to a module's record (`usecases::own_fields`).
    twin("modules.fields", Exempt, "jeeta_modules_fields", ("GET", "/api/workspace/modules/{module_id}/fields"), Read),
    twin("modules.fields_save", Exempt, "jeeta_modules_fields_save", ("PUT", "/api/workspace/modules/{module_id}/fields"), Write),
    twin("modules.field_values_save", Exempt, "jeeta_modules_field_values_save", ("PUT", "/api/workspace/modules/{module_id}/fields/{record_id}"), Write),
    twin("modules.versions", Exempt, "jeeta_modules_versions", ("GET", "/api/workspace/modules/{module_id}/version"), Read),
    panel_only("modules.version_set", Exempt, ("PUT", "/api/workspace/modules/{module_id}/version"), Write),
    panel_only("modules.version_hold", Exempt, ("PUT", "/api/workspace/modules/{module_id}/hold"), Write),
    panel_only("modules.put_back", Exempt, ("PUT", "/api/workspace/snapshots/{snapshot_id}"), Write),
    panel_only("modules.records_read", Exempt, ("GET", "/api/workspace/modules/{module_id}/records"), Read),
    twin("modules.copy_remove", Exempt, "jeeta_modules_copy_remove", ("DELETE", "/api/workspace/copies/{copy_id}"), Write),
    twin("modules.copy_restore", Exempt, "jeeta_modules_copy_restore", ("PUT", "/api/workspace/copies/{copy_id}"), Write),
    // A tab of the panel stands in the copy itself; an agent reaches into one with this.
    mcp_only("modules.copy_do", Exempt, "jeeta_modules_copy_do", Destructive),
    // A business's own modules (`usecases::own_code`, ADR 0004): its agent writes one, Jeeta tries
    // it on a copy of the records, the owner decides and may take it back. An agent brings the
    // owner's yes as every person's step (`jeeta_panel_do`).
    twin("code.list", Exempt, "jeeta_code_list", ("GET", "/api/code"), Read),
    twin("code.state", Exempt, "jeeta_code_state", ("GET", "/api/code/state"), Read),
    twin("code.guide", Exempt, "jeeta_code_guide", ("GET", "/api/code/guide"), Read),
    twin("code.records", Exempt, "jeeta_code_records", ("GET", "/api/code/records/{offer_id}"), Read),
    twin("code.read", Exempt, "jeeta_code_read", ("GET", "/api/code/modules/{module}"), Read),
    twin("code.propose", Exempt, "jeeta_code_propose", ("POST", "/api/code/proposals"), Write),
    twin("code.take_back", Exempt, "jeeta_code_take_back", ("POST", "/api/code/proposals/{id}/take-back"), Write),
    twin("code.decide", Exempt, "jeeta_code_decide", ("POST", "/api/code/proposals/{id}/decision"), Write),
    twin("code.undo", Exempt, "jeeta_code_undo", ("POST", "/api/code/versions/{version}/undo"), Write),
    twin("code.screen", Exempt, "jeeta_code_screen", ("GET", "/api/code/modules/{module}/screens/{screen}"), Read),
    twin("code.run", Exempt, "jeeta_code_run", ("POST", "/api/code/modules/{module}/functions/{function}"), Write),
    twin("workspace.info", Exempt, "jeeta_workspace_info", ("GET", "/api/workspace"), Read),
    panel_only("workspace.customers", Exempt, ("GET", "/api/workspace/customers"), Read),
    // Starting a new business and keeping its accounts in order (`usecases::setup`): agents read
    // where it stands and write down what a customer asks about their data; the rest is a
    // person's. Whoever holds the welcome form's link fills it in with no account.
    twin("workspace.setup", Exempt, "jeeta_workspace_setup", ("GET", "/api/workspace/setup"), Read),
    panel_only("workspace.setup_save", Exempt, ("PATCH", "/api/workspace/setup"), Write),
    twin("workspace.request_open", Exempt, "jeeta_workspace_request_open", ("POST", "/api/workspace/requests"), Write),
    panel_only("workspace.request_close", Exempt, ("POST", "/api/workspace/requests/{request_id}/close"), Destructive),
    panel_only("workspace.forget_idle", Exempt, ("POST", "/api/workspace/forget"), Destructive),
    panel_only("workspace.handover", Exempt, ("GET", "/api/workspace/handover"), Read),
    panel_only("workspace.handover_file", Exempt, ("GET", "/api/workspace/handover/{part}"), Read),
    panel_only("workspace.intake", Exempt, ("GET", "/api/intake/{token}"), Read),
    panel_only("workspace.intake_send", Exempt, ("POST", "/api/intake/{token}"), Write),
    panel_only("workspace.switch", Exempt, ("POST", "/api/auth/switch-workspace"), Write),
    twin("team.list", Exempt, "jeeta_team_list", ("GET", "/api/team"), Read),
    twin("team.invite", Exempt, "jeeta_team_invite", ("POST", "/api/team/invites"), Write),
    panel_only("team.accept_invite", Exempt, ("POST", "/api/team/invites/accept"), Write),
    twin("team.set_role", Exempt, "jeeta_team_set_role", ("PATCH", "/api/team/{membership_id}/role"), Write),
    twin("team.remove", Exempt, "jeeta_team_remove", ("DELETE", "/api/team/{membership_id}"), Destructive),
    twin("roles.list", Exempt, "jeeta_roles_list", ("GET", "/api/roles"), Read),
    twin("roles.create", Exempt, "jeeta_roles_create", ("POST", "/api/roles"), Write),
    twin("roles.update", Exempt, "jeeta_roles_update", ("PATCH", "/api/roles/{role_id}"), Write),
    twin("roles.delete", Exempt, "jeeta_roles_delete", ("DELETE", "/api/roles/{role_id}"), Destructive),
    twin("api_keys.create", Exempt, "jeeta_api_keys_create", ("POST", "/api/api-keys"), Write),
    twin("api_keys.list", Exempt, "jeeta_api_keys_list", ("GET", "/api/api-keys"), Read),
    twin("api_keys.set_scopes", Exempt, "jeeta_api_keys_set_scopes", ("PATCH", "/api/api-keys/{key_id}"), Write),
    twin("api_keys.revoke", Exempt, "jeeta_api_keys_revoke", ("DELETE", "/api/api-keys/{key_id}"), Destructive),
    twin("agents.list", Exempt, "jeeta_agents_list", ("GET", "/api/agents"), Read),
    twin("agents.whoami", Exempt, "jeeta_agent_whoami", ("GET", "/api/whoami"), Read),
    mcp_only("agents.seat", Exempt, "jeeta_agent_seat", Read),
    // An agent's wake address is a person's to read and set: no MCP tool (`usecases::wake`).
    panel_only("agents.wakes", Exempt, ("GET", "/api/agents/wakes"), Read),
    panel_only("agents.wake_set", Exempt, ("PUT", "/api/agents/{api_key_id}/wake"), Write),
    panel_only("agents.wake_remove", Exempt, ("DELETE", "/api/agents/{api_key_id}/wake"), Write),
    panel_only("agents.wake_now", Exempt, ("POST", "/api/agents/{api_key_id}/wake/run"), Write),
    twin("ledger.list", Exempt, "jeeta_ledger_list", ("GET", "/api/ledger"), Read),
    twin("strategy.get", Exempt, "jeeta_strategy_get", ("GET", "/api/strategy"), Read),
    twin("strategy.list_versions", Exempt, "jeeta_strategy_list_versions", ("GET", "/api/strategy/versions"), Read),
    twin("strategy.consultation", Exempt, "jeeta_strategy_consultation", ("GET", "/api/strategy/versions/{version_id}/consultation"), Read),
    // The knowledge base (design 2026-11-19 §4): read by every member and key; the owner's page
    // writes are a person's (agents write only by filing notes and through accepted proposals).
    twin("strategy.knowledge_get", Exempt, "jeeta_strategy_knowledge_get", ("GET", "/api/knowledge"), Read),
    panel_only("strategy.card_create", Exempt, ("POST", "/api/knowledge/cards"), Write),
    panel_only("strategy.card_update", Exempt, ("PATCH", "/api/knowledge/cards/{card_id}"), Write),
    panel_only("strategy.card_check", Exempt, ("PUT", "/api/knowledge/cards/{card_id}/check"), Write),
    panel_only("strategy.card_archive", Exempt, ("POST", "/api/knowledge/cards/{card_id}/archive"), Write),
    panel_only("strategy.card_history", Exempt, ("GET", "/api/knowledge/cards/{card_id}/history"), Read),
    // The ad budget's ceiling and the paid-message limit are spend (design §4.6).
    panel_only("strategy.rules_save", Exempt, ("PUT", "/api/knowledge/rules"), Spend),
    panel_only("strategy.goals_save", Exempt, ("PUT", "/api/knowledge/goals"), Write),
    panel_only("strategy.post_approval_set", Exempt, ("POST", "/api/knowledge/post-approval"), Write),
    panel_only("strategy.note_add", Exempt, ("POST", "/api/knowledge/notes"), Write),
    panel_only("strategy.note_withdraw", Exempt, ("POST", "/api/knowledge/notes/{note_id}/withdraw"), Write),
    panel_only("strategy.proposal_accept", Exempt, ("POST", "/api/knowledge/proposals/{proposal_id}/accept"), Write),
    panel_only("strategy.proposal_skip", Exempt, ("POST", "/api/knowledge/proposals/{proposal_id}/skip"), Write),
    // The agents' side of the knowledge base (design 2026-11-19 §5.1): a derivation applied to
    // the frame, the owner's notes filed, the agents' proposals. Agent workflows: no panel route.
    mcp_only("strategy.frame_apply", Exempt, "jeeta_strategy_frame_apply", Write),
    mcp_only("strategy.note_claim", Exempt, "jeeta_strategy_note_claim", Write),
    mcp_only("strategy.note_file", Exempt, "jeeta_strategy_note_file", Write),
    mcp_only("strategy.note_release", Exempt, "jeeta_strategy_note_release", Write),
    mcp_only("strategy.proposal_create", Exempt, "jeeta_strategy_proposal_create", Write),
    // Capabilities, their groups and the budget are exempt from the strategy gate (the
    // consultation needs to know what the workspace has), but not from the status check.
    twin("capability.list", Exempt, "jeeta_capability_list", ("GET", "/api/capabilities"), Read),
    twin("capability.get", Exempt, "jeeta_capability_get", ("GET", "/api/capabilities/{capability_id}"), Read),
    twin("capability.declare", Exempt, "jeeta_capability_declare", ("POST", "/api/capabilities"), Write),
    // Body and arguments `{ name?, description?, external_id? }`: at least one.
    twin("capability.update", Exempt, "jeeta_capability_update", ("PATCH", "/api/capabilities/{capability_id}"), Write),
    twin("capability.verify", Exempt, "jeeta_capability_verify", ("POST", "/api/capabilities/{capability_id}/verify"), Write),
    twin("capability.mark_unreachable", Exempt, "jeeta_capability_mark_unreachable", ("POST", "/api/capabilities/{capability_id}/unreachable"), Write),
    twin("capability.set_policy", Exempt, "jeeta_capability_set_policy", ("PUT", "/api/capabilities/{capability_id}/policy"), Write),
    // Body and arguments `{ confirm }`.
    twin("capability.retire", Exempt, "jeeta_capability_retire", ("POST", "/api/capabilities/{capability_id}/retire"), Destructive),
    twin("capability.link_budget", Exempt, "jeeta_capability_link_budget", ("POST", "/api/capabilities/{capability_id}/budget-links"), Write),
    twin("capability.unlink_budget", Exempt, "jeeta_capability_unlink_budget", ("DELETE", "/api/capabilities/{capability_id}/budget-links/{budget_item_id}"), Write),
    twin("capability.groups.list", Exempt, "jeeta_capability_groups_list", ("GET", "/api/capability-groups"), Read),
    twin("capability.groups.create", Exempt, "jeeta_capability_groups_create", ("POST", "/api/capability-groups"), Write),
    twin("capability.groups.rename", Exempt, "jeeta_capability_groups_rename", ("PATCH", "/api/capability-groups/{group_id}"), Write),
    twin("capability.groups.delete", Exempt, "jeeta_capability_groups_delete", ("DELETE", "/api/capability-groups/{group_id}"), Destructive),
    twin("capability.groups.add_member", Exempt, "jeeta_capability_groups_add_member", ("POST", "/api/capability-groups/{group_id}/members"), Write),
    twin("capability.groups.remove_member", Exempt, "jeeta_capability_groups_remove_member", ("DELETE", "/api/capability-groups/{group_id}/members/{capability_id}"), Write),
    twin("budget.items.list", Exempt, "jeeta_budget_items_list", ("GET", "/api/budget/items"), Read),
    twin("budget.items.create", Exempt, "jeeta_budget_items_create", ("POST", "/api/budget/items"), Write),
    // Body and arguments `{ name?, cap?, period? }`: at least one; the kind and unit never change.
    twin("budget.items.update", Exempt, "jeeta_budget_items_update", ("PATCH", "/api/budget/items/{budget_item_id}"), Write),
    // Body and arguments `{ confirm }`.
    twin("budget.items.retire", Exempt, "jeeta_budget_items_retire", ("POST", "/api/budget/items/{budget_item_id}/retire"), Destructive),
    twin("budget.spend.record", Exempt, "jeeta_budget_spend_record", ("POST", "/api/budget/items/{budget_item_id}/spend"), Spend),
    twin("budget.spend.list", Exempt, "jeeta_budget_spend_list", ("GET", "/api/budget/items/{budget_item_id}/spend"), Read),
    // Bütçe's spend by module and its stop switches (design 2026-11-10 §9). Stopping is a
    // person's decision: it has no tool.
    twin("budget.breakdown", Exempt, "jeeta_budget_breakdown", ("GET", "/api/budget/breakdown"), Read),
    panel_only("budget.stop", Exempt, ("POST", "/api/budget/stop"), Write),
    // Connecting accounts: exempt from the strategy gate (the consultation needs the accounts),
    // not from the status check (a workspace awaiting payment connects nothing). The provider's
    // OAuth callback is the signed-in owner's browser coming back: panel only.
    twin("connector.start_oauth", Exempt, "jeeta_connector_start_oauth", ("POST", "/api/connectors/oauth/start"), Write),
    panel_only("connector.complete_oauth", Exempt, ("GET", "/api/connectors/oauth/callback/{provider}"), Write),
    twin("connector.confirm_assets", Exempt, "jeeta_connector_confirm_assets", ("POST", "/api/connectors/oauth/{pending_id}/confirm"), Write),
    twin("connector.set_credentials", Exempt, "jeeta_connector_set_credentials", ("POST", "/api/connectors/credentials"), Write),
    twin("connector.probe", Exempt, "jeeta_connector_probe", ("POST", "/api/connectors/{capability_id}/probe"), Write),
    twin("connector.health", Exempt, "jeeta_connector_health", ("GET", "/api/connectors/health"), Read),
    twin("connector.reconnect", Exempt, "jeeta_connector_reconnect", ("POST", "/api/connectors/{capability_id}/reconnect"), Write),
    // The webhook addresses to register at the providers; the NetGSM ones carry the workspace's
    // hook tokens, so `capabilities.manage` reads them.
    twin("connector.hooks", Exempt, "jeeta_connector_hooks", ("GET", "/api/connectors/hooks"), Read),
    // Which sign-ins the platform has open, for the connect page's tiles; an agent learns it from
    // the refusal of `connector.start_oauth`.
    panel_only("connector.sign_ins", Exempt, ("GET", "/api/connectors/sign-ins"), Read),
    // A PBX's call policy (call mode, whether calls are recorded): reserved public keys only this
    // writes, with a ledger entry.
    twin("connector.set_pbx_policy", Exempt, "jeeta_connector_set_pbx_policy", ("PUT", "/api/connectors/{capability_id}/pbx-policy"), Write),
    // A shop's order template (the automatic replies' orders): a reserved public key only this
    // writes, with a ledger entry.
    twin("connector.set_shop_order", Exempt, "jeeta_connector_set_shop_order", ("PUT", "/api/connectors/{capability_id}/shop-order"), Write),
    // Phone calls (voice V0, V1): gated by the strategy, except reading the policy. Placing a
    // call spends the line's tariff; an agent's call is then driven turn by turn (listen, say,
    // transfer).
    twin("calls.policy_get", Exempt, "jeeta_calls_policy_get", ("GET", "/api/calls/policy"), Read),
    twin("calls.policy_set", GateMode::Gated, "jeeta_calls_policy_set", ("PUT", "/api/calls/policy"), Write),
    // The desk: the workspace's own outcomes and topics, and its scenarios (read with the policy).
    twin("calls.outcomes_set", GateMode::Gated, "jeeta_calls_outcomes_set", ("PUT", "/api/calls/outcomes"), Write),
    twin("calls.scenario_set", GateMode::Gated, "jeeta_calls_scenario_set", ("PUT", "/api/calls/scenarios"), Write),
    twin("calls.scorecard_set", GateMode::Gated, "jeeta_calls_scorecard_set", ("PUT", "/api/calls/scorecard"), Write),
    // The queues (`usecases::calls::queue`): the lists of people to call, the workers who take
    // them, and the next item with what its call needs. Nothing here dials.
    twin("calls.queue_set", GateMode::Gated, "jeeta_calls_queue_set", ("PUT", "/api/calls/queues"), Write),
    twin("calls.queue_add", GateMode::Gated, "jeeta_calls_queue_add", ("POST", "/api/calls/queue-items"), Write),
    twin("calls.queue_items", GateMode::Gated, "jeeta_calls_queue_items", ("GET", "/api/calls/queue-items"), Read),
    twin("calls.next", GateMode::Gated, "jeeta_calls_next", ("POST", "/api/calls/next"), Write),
    twin("calls.item_release", GateMode::Gated, "jeeta_calls_item_release", ("POST", "/api/calls/queue-items/{item_id}/release"), Write),
    twin("calls.worker_set", GateMode::Gated, "jeeta_calls_worker_set", ("PUT", "/api/calls/worker"), Write),
    twin("calls.workers_list", GateMode::Gated, "jeeta_calls_workers_list", ("GET", "/api/calls/workers"), Read),
    // What a supervisor reads: the calls right now, and how a period went against the targets.
    // The line itself (`usecases::calls::line`): whether a call can be made and what stands in the
    // way, the way to a line, and one's own phone rung to prove it. Before any strategy or line.
    twin("calls.line_get", Exempt, "jeeta_calls_line_get", ("GET", "/api/calls/line"), Read),
    twin("calls.line_setup", Exempt, "jeeta_calls_line_setup", ("PUT", "/api/calls/line"), Write),
    twin("calls.board", GateMode::Gated, "jeeta_calls_board", ("GET", "/api/calls/board"), Read),
    twin("calls.measures", GateMode::Gated, "jeeta_calls_measures", ("GET", "/api/calls/measures"), Read),
    // The calls that come in (`usecases::calls::inbound`): the rules, the one question a line
    // asks about a call it holds, and the record of what was answered. Nothing here answers a call.
    twin("calls.inbound_set", GateMode::Gated, "jeeta_calls_inbound_set", ("PUT", "/api/calls/inbound"), Write),
    twin("calls.inbound_route", GateMode::Gated, "jeeta_calls_inbound_route", ("POST", "/api/calls/inbound/route"), Write),
    twin("calls.inbound_list", GateMode::Gated, "jeeta_calls_inbound_list", ("GET", "/api/calls/inbound"), Read),
    twin("calls.check", GateMode::Gated, "jeeta_calls_check", ("GET", "/api/calls/check"), Read),
    twin("calls.place", GateMode::Gated, "jeeta_calls_place", ("POST", "/api/calls"), Spend),
    twin("calls.get", GateMode::Gated, "jeeta_calls_get", ("GET", "/api/calls/{call_id}"), Read),
    twin("calls.list", GateMode::Gated, "jeeta_calls_list", ("GET", "/api/calls"), Read),
    twin("calls.end", Exempt, "jeeta_calls_end", ("POST", "/api/calls/{call_id}/end"), Write),
    // A long-poll of at most 25 seconds: `?after_seq&wait_s`.
    twin("calls.listen", GateMode::Gated, "jeeta_calls_listen", ("GET", "/api/calls/{call_id}/events"), Read),
    twin("calls.say", GateMode::Gated, "jeeta_calls_say", ("POST", "/api/calls/{call_id}/say"), Write),
    twin("calls.transfer", Exempt, "jeeta_calls_transfer", ("POST", "/api/calls/{call_id}/transfer"), Write),
    twin("calls.consult", GateMode::Gated, "jeeta_calls_consult", ("POST", "/api/calls/{call_id}/consult"), Write),
    twin("calls.join", GateMode::Gated, "jeeta_calls_join", ("POST", "/api/calls/{call_id}/join"), Write),
    twin("calls.keys", GateMode::Gated, "jeeta_calls_keys", ("POST", "/api/calls/{call_id}/keys"), Write),
    twin("calls.monitor", GateMode::Gated, "jeeta_calls_monitor", ("POST", "/api/calls/{call_id}/monitor"), Write),
    twin("calls.whisper", GateMode::Gated, "jeeta_calls_whisper", ("POST", "/api/calls/{call_id}/whisper"), Write),
    twin("calls.hold", GateMode::Gated, "jeeta_calls_hold", ("POST", "/api/calls/{call_id}/hold"), Write),
    twin("calls.record", GateMode::Gated, "jeeta_calls_record", ("POST", "/api/calls/{call_id}/recording"), Write),
    twin("calls.csat", GateMode::Gated, "jeeta_calls_csat", ("POST", "/api/calls/{call_id}/csat"), Write),
    twin("calls.transcript_set", GateMode::Gated, "jeeta_calls_transcript_set", ("PUT", "/api/calls/{call_id}/transcript"), Write),
    // A call's stored recording: where to listen (each listen is ledgered), and deleting it early.
    twin("calls.recording", GateMode::Gated, "jeeta_calls_recording", ("GET", "/api/calls/{call_id}/recording"), Read),
    twin("calls.recording_delete", GateMode::Gated, "jeeta_calls_recording_delete", ("DELETE", "/api/calls/{call_id}/recording"), Write),
    twin("calls.review", GateMode::Gated, "jeeta_calls_review", ("POST", "/api/calls/{call_id}/review"), Write),
    // A person's own phone rings, and only they can say whether it did.
    panel_only("calls.line_test", Exempt, ("POST", "/api/calls/line/test"), Spend),
    panel_only("calls.line_confirm", Exempt, ("POST", "/api/calls/line/confirm"), Write),
    // A person's answer to an agent's call that waits for approval: no agent gives it.
    panel_only("calls.approve", GateMode::Gated, ("POST", "/api/calls/{call_id}/approval"), Spend),
    // The voice bridge's own surface (voice V1): served under /api/voice/bridge/* to the bridge's
    // API key alone (`calls.bridge`, nothing else), never to a panel session and never as an MCP
    // tool; exempt from the strategy gate, since the line is set up before any strategy.
    panel_only("calls.bridge.register", Exempt, ("POST", "/api/voice/bridge/register"), Write),
    panel_only("calls.bridge.commands", Exempt, ("GET", "/api/voice/bridge/commands"), Read),
    panel_only("calls.bridge.events", Exempt, ("POST", "/api/voice/bridge/events"), Write),
    // A finished call's recording, handed over as the request's body: `?call=<bridge call id>`.
    panel_only("calls.bridge.recording", Exempt, ("POST", "/api/voice/bridge/recordings"), Write),
    // The device bridge's own surface (spec 2026-10-28-device-bridge-design.md §5.4): served
    // under /api/devices/bridge/* to the bridge's API key alone (`devices.bridge`, nothing else),
    // never to a panel session and never as an MCP tool; exempt from the strategy gate, since
    // phones are set up before any strategy. `commands` is a long-poll of at most 25 seconds;
    // `files` takes the file's own bytes as its body.
    panel_only("devices.bridge.register", Exempt, ("POST", "/api/devices/bridge/register"), Write),
    panel_only("devices.bridge.commands", Exempt, ("GET", "/api/devices/bridge/commands"), Read),
    panel_only("devices.bridge.results", Exempt, ("POST", "/api/devices/bridge/results"), Write),
    panel_only("devices.bridge.files", Exempt, ("POST", "/api/devices/bridge/files"), Write),
    // Pairing a bridge with a code (`usecases::devices::pairing`): `start` and `status` are the
    // bridge's own, before it has a key Jeeta knows, so they take no credential at all; `approve`
    // is the person's (or their agent's) side, typing the code the bridge shows.
    panel_only("devices.pair.start", Exempt, ("POST", "/api/devices/pair/start"), Write),
    panel_only("devices.pair.status", Exempt, ("POST", "/api/devices/pair/status"), Read),
    // The workspace's phones, for an agent or a person holding `devices.work` (spec §5.4):
    // exempt from the strategy gate like the bridge, not from the status check. `observe` and
    // `act` queue a command for a phone and wait up to 20 seconds for its result; `command_get`
    // waits the same way for one command.
    twin("devices.list", Exempt, "jeeta_devices_list", ("GET", "/api/devices"), Read),
    twin("devices.observe", Exempt, "jeeta_devices_observe", ("POST", "/api/devices/{capability_id}/observe"), Write),
    twin("devices.act", Exempt, "jeeta_devices_act", ("POST", "/api/devices/{capability_id}/act"), Write),
    twin("devices.command_get", Exempt, "jeeta_devices_command_get", ("GET", "/api/devices/commands/{command_id}"), Read),
    twin("devices.commands", Exempt, "jeeta_devices_commands", ("GET", "/api/devices/{capability_id}/commands"), Read),
    // One message sent from the workspace's own phone through a chat app (`devices::chat_send`,
    // owner 2026-12-15): the steps go through `devices.act`, each on the phone's log.
    twin("devices.chat_send", Exempt, "jeeta_devices_chat_send", ("POST", "/api/devices/chat-send"), Write),
    twin("devices.pair_approve", Exempt, "jeeta_devices_pair_approve", ("POST", "/api/devices/pair/approve"), Write),
    // The prospect pool (spec 2026-10-30-leads-pool-outreach-design.md §7.1), for an agent or a
    // person holding `prospects.work` (`prospects.manage` for the settings, lifting and erasing).
    // `check` and the do-not-contact lift are `POST`: their bodies carry contact values, which never
    // go into a URL. Do-not-contact and erasure record an objection, which must always be
    // recordable: they are `OBJECTION_USE_CASES`, exempt from the strategy gate and from the
    // workspace status. `prospects.promote` came with distribution and `prospects.report` with
    // outreach's stop hooks and reports (leads L4-T6).
    twin("prospects.playbook", GateMode::Gated, "jeeta_prospects_playbook", ("GET", "/api/prospects/playbook"), Read),
    twin("prospects.check", GateMode::Gated, "jeeta_prospects_check", ("POST", "/api/prospects/check"), Read),
    twin("prospects.create", GateMode::Gated, "jeeta_prospects_create", ("POST", "/api/prospects"), Write),
    twin("prospects.update", GateMode::Gated, "jeeta_prospects_update", ("PATCH", "/api/prospects/{prospect_id}"), Write),
    twin("prospects.list", GateMode::Gated, "jeeta_prospects_list", ("GET", "/api/prospects"), Read),
    twin("prospects.get", GateMode::Gated, "jeeta_prospects_get", ("GET", "/api/prospects/{prospect_id}"), Read),
    twin("prospects.score", GateMode::Gated, "jeeta_prospects_score", ("POST", "/api/prospects/{prospect_id}/scores"), Write),
    twin("prospects.decide", GateMode::Gated, "jeeta_prospects_decide", ("POST", "/api/prospects/{prospect_id}/decision"), Write),
    twin("prospects.do_not_contact", Exempt, "jeeta_prospects_do_not_contact", ("POST", "/api/prospects/do-not-contact"), Destructive),
    twin("prospects.dnc_lift", GateMode::Gated, "jeeta_prospects_dnc_lift", ("POST", "/api/prospects/do-not-contact/lift"), Write),
    twin("prospects.erase", Exempt, "jeeta_prospects_erase", ("POST", "/api/prospects/{prospect_id}/erase"), Destructive),
    twin("prospects.settings_get", GateMode::Gated, "jeeta_prospects_settings_get", ("GET", "/api/prospects/settings"), Read),
    twin("prospects.settings_set", GateMode::Gated, "jeeta_prospects_settings_set", ("PUT", "/api/prospects/settings"), Write),
    twin("prospects.promote", GateMode::Gated, "jeeta_prospects_promote", ("POST", "/api/prospects/promote"), Write),
    twin("prospects.report", GateMode::Gated, "jeeta_prospects_report", ("GET", "/api/prospects/report"), Read),
    // A draft of the first message, for the person who sends it (panel only: an agent writes its own).
    panel_only("prospects.message_draft", GateMode::Gated, ("POST", "/api/prospects/{prospect_id}/draft"), Write),
    // Research tasks (leads spec §3.7): the briefs agents fill the pool from, for `prospects.work`.
    twin("research.tasks_list", GateMode::Gated, "jeeta_research_tasks_list", ("GET", "/api/research/tasks"), Read),
    twin("research.tasks_get", GateMode::Gated, "jeeta_research_tasks_get", ("GET", "/api/research/tasks/{task_id}"), Read),
    twin("research.tasks_create", GateMode::Gated, "jeeta_research_tasks_create", ("POST", "/api/research/tasks"), Write),
    twin("research.tasks_claim", GateMode::Gated, "jeeta_research_tasks_claim", ("POST", "/api/research/tasks/{task_id}/claim"), Write),
    twin("research.tasks_close", GateMode::Gated, "jeeta_research_tasks_close", ("POST", "/api/research/tasks/{task_id}/close"), Write),
    // The showcase (`usecases::showcase`): modules businesses offer one another.
    twin("showcase.list", Exempt, "jeeta_showcase_list", ("GET", "/api/showcase"), Read),
    twin("showcase.numbers", Exempt, "jeeta_showcase_numbers", ("GET", "/api/showcase/numbers"), Read),
    twin("showcase.get", Exempt, "jeeta_showcase_get", ("GET", "/api/showcase/offers/{offer_id}"), Read),
    twin("showcase.check", Exempt, "jeeta_showcase_check", ("POST", "/api/showcase/check"), Read),
    twin("showcase.offer", Exempt, "jeeta_showcase_offer", ("POST", "/api/showcase/offers"), Write),
    twin("showcase.withdraw", Exempt, "jeeta_showcase_withdraw", ("POST", "/api/showcase/offers/{offer_id}/withdraw"), Write),
    twin("showcase.take", Exempt, "jeeta_showcase_take", ("POST", "/api/showcase/offers/{offer_id}/take"), Write),
    twin("showcase.try", Exempt, "jeeta_showcase_try", ("POST", "/api/showcase/offers/{offer_id}/try"), Write),
    twin("showcase.buy", Exempt, "jeeta_showcase_buy", ("POST", "/api/showcase/offers/{offer_id}/buy"), Write),
    twin("showcase.refund", Exempt, "jeeta_showcase_refund", ("POST", "/api/showcase/orders/{order_id}/refund"), Write),
    twin("showcase.payout_set", Exempt, "jeeta_showcase_payout_set", ("PUT", "/api/showcase/payout"), Write),
    twin("showcase.quote_ask", Exempt, "jeeta_showcase_quote_ask", ("POST", "/api/showcase/offers/{offer_id}/quotes"), Write),
    twin("showcase.quote_answer", Exempt, "jeeta_showcase_quote_answer", ("POST", "/api/showcase/quotes/{quote_id}/answer"), Write),
    twin("showcase.quote_decide", Exempt, "jeeta_showcase_quote_decide", ("POST", "/api/showcase/quotes/{quote_id}/decide"), Write),
    twin("showcase.quote_open", Exempt, "jeeta_showcase_quote_open", ("POST", "/api/showcase/quotes/{quote_id}/open"), Write),
    twin("showcase.reviews", Exempt, "jeeta_showcase_reviews", ("GET", "/api/showcase/reviews"), Read),
    twin("showcase.review", Exempt, "jeeta_showcase_review", ("POST", "/api/showcase/offers/{offer_id}/review"), Write),
    twin("showcase.keep", Exempt, "jeeta_showcase_keep", ("POST", "/api/showcase/offers/{offer_id}/keep"), Write),
    twin("showcase.check_seller", Exempt, "jeeta_showcase_check_seller", ("POST", "/api/showcase/offers/{offer_id}/seller"), Write),
    twin("showcase.stop", Exempt, "jeeta_showcase_stop", ("POST", "/api/showcase/offers/{offer_id}/stop"), Write),
    // The design module (`usecases::design`): the parts an agent builds with a CAD engine of its
    // own, kept with their checks and files. No approved strategy is needed: a workshop designs
    // parts whether or not it markets them. A file's bytes are read by a person in the panel only.
    twin("design.list", Exempt, "jeeta_design_list", ("GET", "/api/designs"), Read),
    twin("design.get", Exempt, "jeeta_design_get", ("GET", "/api/designs/{key}"), Read),
    twin("design.version_save", Exempt, "jeeta_design_version_save", ("POST", "/api/designs/{key}/versions"), Write),
    twin("design.recheck", Exempt, "jeeta_design_recheck", ("POST", "/api/designs/{key}/recheck"), Write),
    twin("design.file_upload", Exempt, "jeeta_design_file_upload", ("POST", "/api/designs/{key}/files"), Write),
    panel_only("design.file", Exempt, ("GET", "/api/design-files/{file_id}"), Read),
    twin("design.send", Exempt, "jeeta_design_send", ("POST", "/api/designs/{key}/send"), Write),
    // The sales and order module (`usecases::sales`): orders after a sale through the
    // workspace's own stages, and the approvals every module records. No approved strategy is
    // needed: a sale is a sale.
    twin("sales.stages_get", Exempt, "jeeta_sales_stages_get", ("GET", "/api/sales/stages"), Read),
    twin("sales.stages_set", Exempt, "jeeta_sales_stages_set", ("PUT", "/api/sales/stages"), Write),
    twin("sales.orders_list", Exempt, "jeeta_sales_orders_list", ("GET", "/api/sales/orders"), Read),
    twin("sales.order_get", Exempt, "jeeta_sales_order_get", ("GET", "/api/sales/orders/{order_id}"), Read),
    twin("sales.order_open", Exempt, "jeeta_sales_order_open", ("POST", "/api/sales/orders"), Write),
    twin("sales.order_move", Exempt, "jeeta_sales_order_move", ("POST", "/api/sales/orders/{order_id}/move"), Write),
    twin("sales.order_pay", Exempt, "jeeta_sales_order_pay", ("POST", "/api/sales/orders/{order_id}/payments"), Write),
    twin("sales.order_heard", Exempt, "jeeta_sales_order_heard", ("PUT", "/api/sales/orders/{order_id}/heard"), Write),
    twin("sales.order_cancel", Exempt, "jeeta_sales_order_cancel", ("POST", "/api/sales/orders/{order_id}/cancel"), Write),
    twin("sales.order_thanks", Exempt, "jeeta_sales_order_thanks", ("PUT", "/api/sales/orders/{order_id}/thanks"), Write),
    twin("approvals.ask", Exempt, "jeeta_approvals_ask", ("POST", "/api/approvals"), Write),
    twin("approvals.answer", Exempt, "jeeta_approvals_answer", ("POST", "/api/approvals/{approval_id}/answer"), Write),
    twin("approvals.list", Exempt, "jeeta_approvals_list", ("GET", "/api/approvals"), Read),
    // The ideas module's own records (`usecases::ideas`): every production starts from an idea,
    // and an idea's trace reads what came of it. No approved strategy is needed, as opening a
    // production needs none.
    twin("ideas.list", Exempt, "jeeta_ideas_list", ("GET", "/api/ideas"), Read),
    twin("ideas.get", Exempt, "jeeta_ideas_get", ("GET", "/api/ideas/{idea_id}"), Read),
    twin("ideas.propose", Exempt, "jeeta_ideas_propose", ("POST", "/api/ideas"), Write),
    twin("ideas.decide", Exempt, "jeeta_ideas_decide", ("POST", "/api/ideas/{idea_id}/decide"), Write),
    twin("ideas.plan", Exempt, "jeeta_ideas_plan", ("POST", "/api/ideas/{idea_id}/plan"), Write),
    twin("ideas.board", Exempt, "jeeta_ideas_board", ("GET", "/api/ideas/board"), Read),
    twin("ideas.board_put", Exempt, "jeeta_ideas_board_put", ("POST", "/api/ideas/board"), Write),
    twin("ideas.board_decide", Exempt, "jeeta_ideas_board_decide", ("POST", "/api/ideas/board/decide"), Write),
    twin("ideas.start", Exempt, "jeeta_ideas_start", ("POST", "/api/ideas/{idea_id}/start"), Write),
    // An idea's hook: scored before anything is made, read back with what came of it, and the
    // workspace's lowest score before production. An agent's work; the panel has no form yet.
    mcp_only("ideas.hook_score", Exempt, "jeeta_ideas_hook_score", Write),
    mcp_only("ideas.hooks", Exempt, "jeeta_ideas_hooks", Read),
    mcp_only("ideas.hook_rule_set", Exempt, "jeeta_ideas_hook_rule_set", Write),
    // The past-results module (`usecases::results`): sources side by side by what they brought,
    // measured by the workspace's goal, and what was learned. No approved strategy is needed.
    twin("results.goal_get", Exempt, "jeeta_results_goal_get", ("GET", "/api/results/goal"), Read),
    twin("results.goal_set", Exempt, "jeeta_results_goal_set", ("PUT", "/api/results/goal"), Write),
    twin("results.pending", Exempt, "jeeta_results_pending", ("GET", "/api/results/pending"), Read),
    twin("results.compare", Exempt, "jeeta_results_compare", ("GET", "/api/results/compare"), Read),
    twin("results.insight_write", Exempt, "jeeta_results_insight_write", ("POST", "/api/results/insights"), Write),
    twin("results.site", Exempt, "jeeta_results_site", ("GET", "/api/results/site"), Read),
    twin("results.reviews", Exempt, "jeeta_results_reviews", ("GET", "/api/results/reviews"), Read),
    twin("results.review_get", Exempt, "jeeta_results_review_get", ("GET", "/api/results/reviews/{review_id}"), Read),
    // An agent writes a review; a person reads it, answers it and shares it.
    mcp_only("results.review_open", Exempt, "jeeta_results_review_open", Read),
    mcp_only("results.review_write", Exempt, "jeeta_results_review_write", Write),
    panel_only("results.review_answer", Exempt, ("PUT", "/api/results/reviews/{review_id}/answer"), Write),
    panel_only("results.report_link", Exempt, ("PUT", "/api/results/reviews/{review_id}/link"), Write),
    panel_only("report.page", Exempt, ("GET", "/api/report/{token}"), Read),
    // The module graph (`usecases::flow`): the map of what each module consumes and produces,
    // and the shared records a workspace's own modules take and put down. No approved strategy is
    // needed: the graph is any module's, marketing or not.
    twin("flow.graph", Exempt, "jeeta_flow_graph", ("GET", "/api/flow"), Read),
    twin("flow.records", Exempt, "jeeta_flow_records", ("GET", "/api/flow/modules/{module_id}/records"), Read),
    twin("flow.emit", Exempt, "jeeta_flow_emit", ("POST", "/api/flow/records"), Write),
    twin("flow.give", Exempt, "jeeta_flow_give", ("POST", "/api/flow/inbox"), Write),
    twin("flow.ack", Exempt, "jeeta_flow_ack", ("POST", "/api/flow/receipts"), Write),
    twin("flow.runner_set", Exempt, "jeeta_flow_runner_set", ("POST", "/api/flow/runners"), Write),
    twin("flow.wire", Exempt, "jeeta_flow_wire", ("POST", "/api/flow/wires"), Write),
    twin("flow.port_set", Exempt, "jeeta_flow_port_set", ("POST", "/api/flow/ports"), Write),
    twin("flow.topic_save", Exempt, "jeeta_flow_topic_save", ("POST", "/api/flow/topics"), Write),
    twin("flow.pieces", Exempt, "jeeta_flow_pieces", ("GET", "/api/flow/pieces"), Read),
    twin("flow.live", Exempt, "jeeta_flow_live", ("GET", "/api/flow/live"), Read),
    twin("flow.view_save", Exempt, "jeeta_flow_view_save", ("POST", "/api/flow/views"), Write),
    // Services and jobs (`usecases::services`): asking whoever does a job without knowing who.
    twin("flow.service_save", Exempt, "jeeta_flow_service_save", ("POST", "/api/flow/services"), Write),
    twin("flow.service_provide", Exempt, "jeeta_flow_service_provide", ("POST", "/api/flow/services/provider"), Write),
    twin("flow.service_ask", Exempt, "jeeta_flow_service_ask", ("POST", "/api/flow/calls"), Write),
    twin("flow.service_answer", Exempt, "jeeta_flow_service_answer", ("POST", "/api/flow/calls/answer"), Write),
    twin("flow.jobs", Exempt, "jeeta_flow_jobs", ("GET", "/api/flow/jobs"), Read),
    twin("flow.job_cancel", Exempt, "jeeta_flow_job_cancel", ("POST", "/api/flow/jobs/cancel"), Write),
    // What the map attaches to a module, as its agent reads and uses it (`usecases::flow_context`).
    mcp_only("flow.module_context", Exempt, "jeeta_flow_module_context", Read),
    mcp_only("flow.source_call", Exempt, "jeeta_flow_source_call", Write),
    // How a person arranged the map: the panel's own document, read with the graph.
    panel_only("flow.canvas_set", Exempt, ("PUT", "/api/flow/canvas"), Write),
    // A module's seat as a person sees it: the contract its agent reads from jeeta_agent_seat.
    panel_only("flow.module_seat", Exempt, ("GET", "/api/flow/modules/{module_id}/seat"), Read),
    // Lead distribution (leads spec §3.9): rules, rep profiles and the assignment log, for
    // `inbox.work` (`inbox.manage` for the rules, another member's profile and the backfill).
    twin("distribution.get", GateMode::Gated, "jeeta_distribution_get", ("GET", "/api/distribution"), Read),
    twin("distribution.rules_set", GateMode::Gated, "jeeta_distribution_rules_set", ("PUT", "/api/distribution/rules"), Write),
    twin("distribution.rep_set", GateMode::Gated, "jeeta_distribution_rep_set", ("PUT", "/api/distribution/reps/{user_id}"), Write),
    twin("distribution.assignments_list", GateMode::Gated, "jeeta_distribution_assignments_list", ("GET", "/api/distribution/assignments"), Read),
    twin("distribution.backfill", GateMode::Gated, "jeeta_distribution_backfill", ("POST", "/api/distribution/backfill"), Write),
    // Email outreach (leads spec §3.10-§3.16): templates, campaigns, enrollments, a test email,
    // the report and the settings, for `outreach.work` (`outreach.manage` for an approval, a
    // cancel and the settings). All gated; nothing is sent while the platform switch
    // `JEETA_OUTREACH_ENABLED` is off. `audience-preview` is `POST`: its body carries filters.
    twin("outreach.templates_list", GateMode::Gated, "jeeta_outreach_templates_list", ("GET", "/api/outreach/templates"), Read),
    twin("outreach.templates_save", GateMode::Gated, "jeeta_outreach_templates_save", ("POST", "/api/outreach/templates"), Write),
    twin("outreach.templates_archive", GateMode::Gated, "jeeta_outreach_templates_archive", ("POST", "/api/outreach/templates/{template_id}/archive"), Write),
    twin("outreach.campaigns_list", GateMode::Gated, "jeeta_outreach_campaigns_list", ("GET", "/api/outreach/campaigns"), Read),
    twin("outreach.campaigns_get", GateMode::Gated, "jeeta_outreach_campaigns_get", ("GET", "/api/outreach/campaigns/{campaign_id}"), Read),
    twin("outreach.campaigns_save", GateMode::Gated, "jeeta_outreach_campaigns_save", ("POST", "/api/outreach/campaigns"), Write),
    twin("outreach.audience_preview", GateMode::Gated, "jeeta_outreach_audience_preview", ("POST", "/api/outreach/audience-preview"), Read),
    twin("outreach.campaigns_launch", GateMode::Gated, "jeeta_outreach_campaigns_launch", ("POST", "/api/outreach/campaigns/{campaign_id}/launch"), Write),
    twin("outreach.campaigns_approve", GateMode::Gated, "jeeta_outreach_campaigns_approve", ("POST", "/api/outreach/campaigns/{campaign_id}/approve"), Write),
    twin("outreach.campaigns_control", Exempt, "jeeta_outreach_campaigns_control", ("POST", "/api/outreach/campaigns/{campaign_id}/control"), Write),
    twin("outreach.enroll", GateMode::Gated, "jeeta_outreach_enroll", ("POST", "/api/outreach/campaigns/{campaign_id}/enrollments"), Write),
    twin("outreach.enrollments_list", GateMode::Gated, "jeeta_outreach_enrollments_list", ("GET", "/api/outreach/campaigns/{campaign_id}/enrollments"), Read),
    twin("outreach.enrollments_stop", Exempt, "jeeta_outreach_enrollments_stop", ("POST", "/api/outreach/enrollments/{enrollment_id}/stop"), Write),
    twin("outreach.personalize", GateMode::Gated, "jeeta_outreach_personalize", ("POST", "/api/outreach/enrollments/personalization"), Write),
    twin("outreach.test_send", GateMode::Gated, "jeeta_outreach_test_send", ("POST", "/api/outreach/campaigns/{campaign_id}/test"), Write),
    twin("outreach.report", GateMode::Gated, "jeeta_outreach_report", ("GET", "/api/outreach/report"), Read),
    twin("outreach.settings_get", GateMode::Gated, "jeeta_outreach_settings_get", ("GET", "/api/outreach/settings"), Read),
    twin("outreach.settings_set", GateMode::Gated, "jeeta_outreach_settings_set", ("PUT", "/api/outreach/settings"), Write),
    // What the connections brought in: observation, not planned work, so exempt from the
    // strategy gate; not from the status check. Acknowledging needs `capabilities.manage`.
    twin("events.pending", Exempt, "jeeta_events_pending", ("GET", "/api/events/pending"), Read),
    twin("events.ack", Exempt, "jeeta_events_ack", ("POST", "/api/events/ack"), Write),
    twin("events.list", Exempt, "jeeta_events_list", ("GET", "/api/events"), Read),
    // What is pending (B11): exempt from the strategy gate, and from the status check while the
    // workspace awaits payment, since an agent asks it before any strategy exists. Checking in is
    // an agent's call only.
    twin("work.pending", Exempt, "jeeta_work_pending", ("GET", "/api/work/pending"), Read),
    mcp_only("work.checkin", Exempt, "jeeta_work_checkin", Write),
    twin("work.set_checkin_interval", Exempt, "jeeta_work_set_checkin_interval", ("PUT", "/api/work/checkin-interval"), Write),
    panel_only("platform.login", Exempt, ("POST", "/api/platform/login"), Write),
    panel_only("platform.workspaces.list", Exempt, ("GET", "/api/platform/workspaces"), Read),
    panel_only("platform.payments.list", Exempt, ("GET", "/api/platform/payments"), Read),
    panel_only("platform.billing.confirm", Exempt, ("POST", "/api/platform/workspaces/{workspace_id}/payments/{payment_id}/confirm"), Write),
    panel_only("platform.billing.reissue", Exempt, ("POST", "/api/platform/workspaces/{workspace_id}/payments/{payment_id}/reissue"), Write),
    panel_only("platform.billing.revoke_activation", Exempt, ("POST", "/api/platform/workspaces/{workspace_id}/revoke-activation"), Write),
    panel_only("platform.workspaces.suspend", Exempt, ("POST", "/api/platform/workspaces/{workspace_id}/suspend"), Write),
    panel_only("platform.operators.reset_password", Exempt, ("POST", "/api/platform/operators/{operator_id}/reset-password"), Write),
    panel_only("ops.health", Exempt, ("GET", "/api/platform/health"), Read),
    panel_only("platform.workspaces.resume", Exempt, ("POST", "/api/platform/workspaces/{workspace_id}/resume"), Write),

    // Whatever the panel does and no tool of its own does, for a connected agent
    // (`usecases::panel_steps`, docs/adr/0003): list the steps, read, and do.
    mcp_only("panel.steps", Exempt, "jeeta_panel_steps", Read),
    mcp_only("panel.read", Exempt, "jeeta_panel_read", Read),
    mcp_only("panel.do", Exempt, "jeeta_panel_do", Destructive),
];

/// The use case with this id.
pub fn find(id: &str) -> Option<&'static UseCase> {
    CATALOG.iter().find(|uc| uc.id == id)
}

/// What every MCP tool name starts with.
pub const TOOL_PREFIX: &str = "jeeta_";
/// The longest MCP tool name: well under the 64 characters many clients allow, so a client that
/// prefixes the names with its server's (`mcp_<server>_<tool>`) still fits.
pub const TOOL_NAME_MAX: usize = 48;

/// Whether `name` is a portable tool name: 1 to [`TOOL_NAME_MAX`] ASCII letters, digits or `_`,
/// the names every MCP client and function-calling API accepts (`^[a-zA-Z0-9_]{1,48}$`).
pub fn is_portable_tool_name(name: &str) -> bool {
    (1..=TOOL_NAME_MAX).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `name` in the portable spelling: the dotted names of old (`jeeta.<domain>.<action>`, which
/// agents, routines and notes written before may still send) with `_` for every dot; any other
/// name as it is. Old and new spellings are one tool: everything that keys by a tool's name
/// compares this.
pub fn portable_tool_name(name: &str) -> std::borrow::Cow<'_, str> {
    if name.starts_with("jeeta.") {
        std::borrow::Cow::Owned(name.replace('.', "_"))
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}

/// The areas MCP tools are named under: `jeeta_<area>_<action>`. No area is another one followed
/// by `_` and more, so a tool name splits into its area and action one way only ([`tool_parts`]).
pub const TOOL_AREAS: &[&str] = &[
    "ads",
    "agent",
    "agents",
    "api_keys",
    "approvals",
    "billing",
    "budget",
    "calls",
    "capability",
    "connector",
    "content",
    "design",
    "devices",
    "distribution",
    "events",
    "flow",
    "ideas",
    "inbox",
    "ledger",
    "modules",
    "outreach",
    "panel",
    "prospects",
    "research",
    "results",
    "roles",
    "sales",
    "social",
    "strategy",
    "studio",
    "team",
    "work",
    "workspace",
];

/// A tool name (either spelling, [`portable_tool_name`]) split into its area ([`TOOL_AREAS`])
/// and its action: `jeeta_inbox_tasks_create` is `("inbox", "tasks_create")`. `None` for a name
/// under no known area.
pub fn tool_parts(name: &str) -> Option<(&'static str, String)> {
    let name = portable_tool_name(name);
    let rest = name.strip_prefix(TOOL_PREFIX)?;
    TOOL_AREAS.iter().find_map(|area| {
        let action = rest.strip_prefix(area)?.strip_prefix('_')?;
        (!action.is_empty()).then(|| (*area, action.to_owned()))
    })
}

/// The use case exposed as this MCP tool, by its name or its old dotted spelling
/// ([`portable_tool_name`]).
pub fn by_mcp_tool(name: &str) -> Option<&'static UseCase> {
    let name = portable_tool_name(name);
    CATALOG.iter().find(|uc| uc.mcp_tool == Some(&*name))
}

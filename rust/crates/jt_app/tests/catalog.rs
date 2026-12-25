use std::collections::BTreeSet;

use jt_app::catalog::{CATALOG, GateMode, Risk, StatusExemption, by_mcp_tool, find};

#[test]
fn ids_are_unique() {
    let mut seen = BTreeSet::new();
    for uc in CATALOG {
        assert!(seen.insert(uc.id), "duplicate use case id {}", uc.id);
    }
}

#[test]
fn every_use_case_but_the_one_surface_ones_has_both_surfaces() {
    for uc in CATALOG.iter().filter(|uc| !uc.panel_only && !uc.mcp_only) {
        assert!(uc.mcp_tool.is_some(), "{} has no MCP tool", uc.id);
        assert!(uc.panel_route.is_some(), "{} has no panel route", uc.id);
    }
}

#[test]
fn no_use_case_is_both_panel_only_and_mcp_only() {
    for uc in CATALOG {
        assert!(
            !(uc.panel_only && uc.mcp_only),
            "{} is both panel-only and MCP-only",
            uc.id
        );
    }
}

#[test]
fn mcp_only_use_cases_have_no_panel_route() {
    for uc in CATALOG.iter().filter(|uc| uc.mcp_only) {
        assert!(
            uc.panel_route.is_none(),
            "{} is MCP-only but has a panel route",
            uc.id
        );
        assert!(
            uc.mcp_tool.is_some(),
            "{} is MCP-only but has no MCP tool",
            uc.id
        );
    }
    // Agent-only tools have no human caller.
    let mcp_only: Vec<&str> = CATALOG
        .iter()
        .filter(|uc| uc.mcp_only)
        .map(|uc| uc.id)
        .collect();
    assert_eq!(
        mcp_only,
        [
            "studio.file_upload_link",
            "content.edit_plan",
            "content.render_add",
            "content.run_record",
            "content.models_declare",
            "social.own_posts",
            "social.own_post_image",
            "social.own_post",
            "social.audience",
            "ads.campaign_propose",
            "ads.breakdown",
            "ads.placement_check",
            "ads.placement_controls_get",
            "ads.placement_controls_set",
            "ads.audiences_list",
            "ads.audience_create",
            "ads.test_set",
            "ads.test_read",
            "ads.test_close",
            "studio.material_production_claim",
            "studio.material_production_complete",
            "studio.material_production_fail",
            "studio.material_analysis_claim",
            "studio.material_analysis_complete",
            "studio.material_analysis_fail",
            "studio.post_templates",
            "studio.post_render",
            "studio.brand_get",
            "studio.brand_set",
            "inbox.comment_rules.list",
            "inbox.comment_rules.set",
            "inbox.comment_rules.due",
            "inbox.ad_share.record",
            "agents.seat",
            "strategy.frame_apply",
            "strategy.note_claim",
            "strategy.note_file",
            "strategy.note_release",
            "strategy.proposal_create",
            "ideas.hook_score",
            "ideas.hooks",
            "ideas.hook_rule_set",
            "flow.module_context",
            "flow.source_call",
            "work.checkin",
        ]
    );
}

#[test]
fn panel_only_use_cases_have_no_mcp_tool() {
    for uc in CATALOG.iter().filter(|uc| uc.panel_only) {
        assert!(
            uc.mcp_tool.is_none(),
            "{} is panel-only but has an MCP tool",
            uc.id
        );
        assert!(
            uc.panel_route.is_some(),
            "{} is panel-only but has no panel route",
            uc.id
        );
    }
}

#[test]
fn mcp_tool_names_follow_prefix() {
    for (id, tool) in CATALOG
        .iter()
        .filter_map(|uc| uc.mcp_tool.map(|t| (uc.id, t)))
    {
        assert!(
            tool.starts_with("jeeta_"),
            "{id}: {tool} lacks the jeeta_ prefix"
        );
        let parts: Vec<&str> = tool.split('_').collect();
        assert!(
            parts.len() >= 3 && parts.iter().all(|p| !p.is_empty()),
            "{id}: {tool} is not jeeta_<domain>_<action>"
        );
    }
}

#[test]
fn panel_routes_are_unique() {
    let mut seen = BTreeSet::new();
    for (id, route) in CATALOG
        .iter()
        .filter_map(|uc| uc.panel_route.map(|r| (uc.id, r)))
    {
        assert!(seen.insert(route), "{id}: duplicate panel route {route:?}");
    }
}

// Beyond the brief: pins the details later crates rely on.

/// The materials library and its uploads: exempt from the strategy gate (spec 2026-11-03 D35).
const STUDIO_LIBRARY: &[&str] = &[
    "studio.project_list",
    "studio.project_create",
    "studio.project_get",
    "studio.project_update",
    "studio.project_materials",
    "studio.project_request",
    "studio.project_request_update",
    "studio.project_production",
    "studio.project_publication",
    "studio.file_upload",
    "studio.file_stream",
    "studio.file_stream_abort",
    "studio.file_upload_link",
    "studio.olays_list",
    "studio.olay_get",
    "studio.olay_create",
    "studio.olay_update",
    "studio.materials_list",
    "studio.material_get",
    "studio.material_intelligence_list",
    "studio.material_production_request",
    "studio.material_production_list",
    "studio.material_production_claim",
    "studio.material_production_complete",
    "studio.material_production_fail",
    "studio.material_intelligence_get",
    "studio.material_preview",
    "studio.material_analysis_retry",
    "studio.material_intelligence_update",
    "studio.material_analysis_claim",
    "studio.material_analysis_complete",
    "studio.material_analysis_fail",
    "studio.material_add",
    "studio.material_tag",
    "studio.slot_materials",
    "studio.calendar_list",
    "studio.shoot_list",
    "studio.shoot_request",
    "studio.shoot_resolve",
    "studio.olay_confirm",
    "studio.material_permission",
    "studio.material_free",
    "studio.material_bind",
    "studio.material_delete",
    "studio.calendar_set",
    "studio.material_policy_set",
    "studio.post_templates",
    "studio.post_render",
    "studio.brand_get",
    "studio.brand_set",
];

#[test]
#[rustfmt::skip]
fn catalog_is_the_release_table() {
    let rows: Vec<_> = CATALOG
        .iter()
        .map(|uc| (uc.id, uc.mcp_tool, uc.panel_route, uc.panel_only, uc.risk))
        .collect();
    let expected = [
        ("studio.overview", Some("jeeta_studio_overview"), Some(("GET", "/api/studio/overview")), false, Risk::Read),
        ("studio.ledger", Some("jeeta_studio_ledger"), Some(("GET", "/api/studio/ledger")), false, Risk::Read),
        ("studio.ledger_export", Some("jeeta_studio_ledger_export"), Some(("POST", "/api/studio/ledger/export")), false, Risk::Read),
        ("studio.adsets_list", Some("jeeta_studio_adsets_list"), Some(("GET", "/api/studio/adsets")), false, Risk::Read),
        ("studio.adset_bind", Some("jeeta_studio_adset_bind"), Some(("POST", "/api/studio/adsets/bind")), false, Risk::Write),
        ("studio.budget_move", Some("jeeta_studio_budget_move"), Some(("POST", "/api/studio/budget-moves")), false, Risk::Spend),
        ("studio.learned", Some("jeeta_studio_learned"), Some(("GET", "/api/studio/learned")), false, Risk::Read),
        ("studio.judgment_record", Some("jeeta_studio_judgment_record"), Some(("POST", "/api/studio/judgments")), false, Risk::Write),
        ("studio.file_upload", Some("jeeta_studio_file_upload"), Some(("POST", "/api/studio/files")), false, Risk::Write),
        ("studio.file_stream", None, Some(("POST", "/api/studio/files/stream")), true, Risk::Write),
        ("studio.file_upload_link", Some("jeeta_studio_file_upload_link"), None, false, Risk::Write),
        ("studio.file_stream_abort", None, Some(("DELETE", "/api/studio/files/stream")), true, Risk::Write),
        ("studio.piece_submit", Some("jeeta_studio_piece_submit"), Some(("POST", "/api/studio/slots/{slot_id}/piece")), false, Risk::Write),
        ("studio.pending", Some("jeeta_studio_pending"), Some(("GET", "/api/studio/pending")), false, Risk::Read),
        ("studio.slot_get", Some("jeeta_studio_slot_get"), Some(("GET", "/api/studio/slots/{slot_id}")), false, Risk::Read),
        ("studio.slot_cancel", Some("jeeta_studio_slot_cancel"), Some(("POST", "/api/studio/slots/{slot_id}/cancel")), false, Risk::Write),
        ("studio.trend_record", Some("jeeta_studio_trend_record"), Some(("POST", "/api/studio/trends")), false, Risk::Write),
        ("studio.hypothesis_propose", Some("jeeta_studio_hypothesis_propose"), Some(("POST", "/api/studio/hypotheses/proposals")), false, Risk::Write),
        ("studio.brake", Some("jeeta_studio_brake"), Some(("POST", "/api/studio/brake")), false, Risk::Write),
        ("studio.approve", Some("jeeta_studio_approve"), Some(("POST", "/api/studio/approvals")), false, Risk::Write),
        ("studio.tiktok_posting", None, Some(("GET", "/api/studio/slots/{slot_id}/tiktok")), true, Risk::Read),
        ("studio.tiktok_post", None, Some(("POST", "/api/studio/slots/{slot_id}/tiktok")), true, Risk::Write),
        ("studio.tiktok_metrics", None, Some(("GET", "/api/studio/slots/{slot_id}/tiktok/metrics")), true, Risk::Read),
        ("content.tree", None, Some(("GET", "/api/content/tree")), true, Risk::Read),
        ("content.analysis_queue", None, Some(("GET", "/api/content/analysis-queue")), true, Risk::Read),
        ("content.areas", None, Some(("GET", "/api/content/areas")), true, Risk::Read),
        ("content.olay_view", Some("jeeta_content_olay_view"), Some(("GET", "/api/content/olays/{olay_id}")), false, Risk::Read),
        ("content.area_claim", Some("jeeta_content_area_claim"), Some(("POST", "/api/content/areas/{project_id}/claim")), false, Risk::Write),
        ("content.area_progress", Some("jeeta_content_area_progress"), Some(("POST", "/api/content/areas/{project_id}/progress")), false, Risk::Write),
        ("content.area_release", Some("jeeta_content_area_release"), Some(("POST", "/api/content/areas/{project_id}/release")), false, Risk::Write),
        ("content.area_deliver", Some("jeeta_content_area_deliver"), Some(("POST", "/api/content/areas/{project_id}/delivery")), false, Risk::Write),
        ("content.area_redo", None, Some(("POST", "/api/content/areas/{project_id}/redo")), true, Risk::Write),
        ("content.delivery_accept", None, Some(("POST", "/api/content/areas/{project_id}/delivery/accept")), true, Risk::Write),
        ("content.studio_get", Some("jeeta_content_studio_get"), Some(("GET", "/api/content/areas/{project_id}/studio/state")), false, Risk::Read),
        ("content.edit_plan", Some("jeeta_content_edit_plan"), None, false, Risk::Write),
        ("content.edit_command", Some("jeeta_content_edit_command"), Some(("POST", "/api/content/edits/{edit_id}/commands")), false, Risk::Write),
        ("content.render_add", Some("jeeta_content_render_add"), None, false, Risk::Write),
        ("content.run_record", Some("jeeta_content_run_record"), None, false, Risk::Write),
        ("content.models_declare", Some("jeeta_content_models_declare"), None, false, Risk::Write),
        ("content.models_list", Some("jeeta_content_models_list"), Some(("GET", "/api/content/models")), false, Risk::Read),
        ("content.studio_graph", None, Some(("GET", "/api/content/areas/{project_id}/studio")), true, Risk::Read),
        ("content.studio_node", None, Some(("GET", "/api/content/areas/{project_id}/studio/nodes/{node_id}")), true, Risk::Read),
        ("content.studio_set", None, Some(("PUT", "/api/content/areas/{project_id}/studio")), true, Risk::Write),
        ("content.step_edit", None, Some(("PUT", "/api/content/areas/{project_id}/steps/{step}")), true, Risk::Write),
        ("content.step_approve", None, Some(("POST", "/api/content/areas/{project_id}/studio/nodes/{node_id}/approve")), true, Risk::Write),
        ("content.models_default_set", None, Some(("PUT", "/api/content/models/defaults")), true, Risk::Write),
        ("content.posts", None, Some(("GET", "/api/content/posts")), true, Risk::Read),
        ("content.post_get", None, Some(("GET", "/api/content/posts/{row_id}")), true, Risk::Read),
        ("content.post_request", None, Some(("POST", "/api/content/post-requests")), true, Risk::Write),
        ("content.own_make", None, Some(("POST", "/api/content/own")), true, Risk::Write),
        ("content.files_add", None, Some(("POST", "/api/content/files")), true, Risk::Write),
        ("content.special_day_skip", None, Some(("POST", "/api/content/special-days/{key}/{year}/skip")), true, Risk::Write),
        ("content.version_cancel", None, Some(("POST", "/api/content/areas/{project_id}/versions/{version_id}/cancel")), true, Risk::Write),
        ("content.post_dismiss", None, Some(("POST", "/api/content/posts/{row_id}/dismiss")), true, Risk::Write),
        ("social.version_schedule", Some("jeeta_social_version_schedule"), Some(("POST", "/api/social/versions/schedule")), false, Risk::Write),
        ("social.post_plan", Some("jeeta_social_post_plan"), Some(("POST", "/api/social/posts")), false, Risk::Write),
        ("social.versions_waiting", Some("jeeta_social_versions_waiting"), Some(("GET", "/api/social/packages")), false, Risk::Read),
        ("social.accounts_list", Some("jeeta_social_accounts_list"), Some(("GET", "/api/social/accounts")), false, Risk::Read),
        ("social.account_get", Some("jeeta_social_account_get"), Some(("GET", "/api/social/accounts/{capability_id}")), false, Risk::Read),
        ("social.account_pause", None, Some(("POST", "/api/social/accounts/{capability_id}/pause")), true, Risk::Write),
        ("social.own_posts", Some("jeeta_social_own_posts"), None, false, Risk::Read),
        ("social.own_post_image", Some("jeeta_social_own_post_image"), None, false, Risk::Read),
        ("social.own_post", Some("jeeta_social_own_post"), None, false, Risk::Read),
        ("social.audience", Some("jeeta_social_audience"), None, false, Risk::Read),
        ("ads.campaigns_list", Some("jeeta_ads_campaigns_list"), Some(("GET", "/api/ads/campaigns")), false, Risk::Read),
        ("ads.campaign_open", None, Some(("POST", "/api/ads/campaigns")), true, Risk::Spend),
        ("ads.campaign_get", Some("jeeta_ads_campaign_get"), Some(("GET", "/api/ads/campaigns/{campaign_id}")), false, Risk::Read),
        ("ads.campaign_update", None, Some(("PATCH", "/api/ads/campaigns/{campaign_id}")), true, Risk::Write),
        ("ads.campaign_propose", Some("jeeta_ads_campaign_propose"), None, false, Risk::Write),
        ("ads.campaign_approve", None, Some(("POST", "/api/ads/campaigns/{campaign_id}/approve")), true, Risk::Spend),
        ("ads.campaign_decline", None, Some(("POST", "/api/ads/campaigns/{campaign_id}/decline")), true, Risk::Write),
        ("ads.campaign_claim", Some("jeeta_ads_campaign_claim"), Some(("POST", "/api/ads/campaigns/{campaign_id}/claim")), false, Risk::Write),
        ("ads.campaign_release", Some("jeeta_ads_campaign_release"), Some(("POST", "/api/ads/campaigns/{campaign_id}/release")), false, Risk::Write),
        ("ads.plan_submit", Some("jeeta_ads_plan_submit"), Some(("POST", "/api/ads/campaigns/{campaign_id}/plan")), false, Risk::Spend),
        ("ads.campaign_move", Some("jeeta_ads_campaign_move"), Some(("POST", "/api/ads/campaigns/{campaign_id}/moves")), false, Risk::Write),
        ("ads.campaign_pause", Some("jeeta_ads_campaign_pause"), Some(("POST", "/api/ads/campaigns/{campaign_id}/pause")), false, Risk::Write),
        ("ads.campaign_resume", None, Some(("POST", "/api/ads/campaigns/{campaign_id}/resume")), true, Risk::Spend),
        ("ads.campaign_end", None, Some(("POST", "/api/ads/campaigns/{campaign_id}/end")), true, Risk::Write),
        ("ads.ad_preview", Some("jeeta_ads_ad_preview"), Some(("GET", "/api/ads/campaigns/{campaign_id}/ads/{index}/preview")), false, Risk::Read),
        ("ads.breakdown", Some("jeeta_ads_breakdown"), None, false, Risk::Read),
        ("ads.placement_check", Some("jeeta_ads_placement_check"), None, false, Risk::Read),
        ("ads.placement_controls_get", Some("jeeta_ads_placement_controls_get"), None, false, Risk::Read),
        ("ads.placement_controls_set", Some("jeeta_ads_placement_controls_set"), None, false, Risk::Write),
        ("ads.audiences_list", Some("jeeta_ads_audiences_list"), None, false, Risk::Read),
        ("ads.audience_create", Some("jeeta_ads_audience_create"), None, false, Risk::Write),
        ("ads.test_set", Some("jeeta_ads_test_set"), None, false, Risk::Write),
        ("ads.test_read", Some("jeeta_ads_test_read"), None, false, Risk::Read),
        ("ads.test_close", Some("jeeta_ads_test_close"), None, false, Risk::Write),
        ("studio.project_list", Some("jeeta_studio_project_list"), Some(("GET", "/api/studio/projects")), false, Risk::Read),
        ("studio.project_create", Some("jeeta_studio_project_create"), Some(("POST", "/api/studio/projects")), false, Risk::Write),
        ("studio.project_get", Some("jeeta_studio_project_get"), Some(("GET", "/api/studio/projects/{project_id}")), false, Risk::Read),
        ("studio.project_update", Some("jeeta_studio_project_update"), Some(("PATCH", "/api/studio/projects/{project_id}")), false, Risk::Write),
        ("studio.project_materials", Some("jeeta_studio_project_materials"), Some(("POST", "/api/studio/projects/{project_id}/materials")), false, Risk::Write),
        ("studio.project_request", Some("jeeta_studio_project_request"), Some(("POST", "/api/studio/projects/{project_id}/requests")), false, Risk::Write),
        ("studio.project_request_update", Some("jeeta_studio_project_request_update"), Some(("PATCH", "/api/studio/projects/{project_id}/requests/{request_id}")), false, Risk::Write),
        ("studio.project_production", None, Some(("POST", "/api/studio/projects/{project_id}/productions")), true, Risk::Write),
        ("studio.project_publication", Some("jeeta_studio_project_publication"), Some(("POST", "/api/studio/projects/{project_id}/publications")), false, Risk::Write),
        ("studio.project_schedule", Some("jeeta_studio_project_schedule"), Some(("POST", "/api/studio/projects/{project_id}/outputs/{output_id}/schedule")), false, Risk::Write),
        ("studio.olays_list", Some("jeeta_studio_olays_list"), Some(("GET", "/api/studio/olays")), false, Risk::Read),
        ("studio.olay_get", Some("jeeta_studio_olay_get"), Some(("GET", "/api/studio/olays/{olay_id}")), false, Risk::Read),
        ("studio.olay_create", Some("jeeta_studio_olay_create"), Some(("POST", "/api/studio/olays")), false, Risk::Write),
        ("studio.olay_update", Some("jeeta_studio_olay_update"), Some(("PATCH", "/api/studio/olays/{olay_id}")), false, Risk::Write),
        ("studio.materials_list", Some("jeeta_studio_materials_list"), Some(("GET", "/api/studio/materials")), false, Risk::Read),
        ("studio.material_get", Some("jeeta_studio_material_get"), Some(("GET", "/api/studio/materials/{material_id}")), false, Risk::Read),
        ("studio.material_intelligence_list", Some("jeeta_studio_material_intelligence_list"), Some(("GET", "/api/studio/material-intelligence")), false, Risk::Read),
        ("studio.material_production_request", None, Some(("POST", "/api/studio/material-productions")), true, Risk::Write),
        ("studio.material_production_list", Some("jeeta_studio_material_production_list"), Some(("GET", "/api/studio/material-productions")), false, Risk::Read),
        ("studio.material_production_claim", Some("jeeta_studio_material_production_claim"), None, false, Risk::Write),
        ("studio.material_production_complete", Some("jeeta_studio_material_production_complete"), None, false, Risk::Write),
        ("studio.material_production_fail", Some("jeeta_studio_material_production_fail"), None, false, Risk::Write),
        ("studio.material_intelligence_get", Some("jeeta_studio_material_intelligence_get"), Some(("GET", "/api/studio/materials/{material_id}/intelligence")), false, Risk::Read),
        ("studio.material_preview", Some("jeeta_studio_material_preview"), Some(("GET", "/api/studio/materials/{material_id}/preview")), false, Risk::Read),
        ("studio.material_analysis_retry", Some("jeeta_studio_material_analysis_retry"), Some(("POST", "/api/studio/materials/{material_id}/analysis/retry")), false, Risk::Write),
        ("studio.material_intelligence_update", None, Some(("PATCH", "/api/studio/materials/{material_id}/intelligence")), true, Risk::Write),
        ("studio.material_analysis_claim", Some("jeeta_studio_material_analysis_claim"), None, false, Risk::Write),
        ("studio.material_analysis_complete", Some("jeeta_studio_material_analysis_complete"), None, false, Risk::Write),
        ("studio.material_analysis_fail", Some("jeeta_studio_material_analysis_fail"), None, false, Risk::Write),
        ("studio.material_add", Some("jeeta_studio_material_add"), Some(("POST", "/api/studio/materials")), false, Risk::Write),
        ("studio.material_tag", Some("jeeta_studio_material_tag"), Some(("PATCH", "/api/studio/materials/{material_id}/tags")), false, Risk::Write),
        ("studio.slot_materials", Some("jeeta_studio_slot_materials"), Some(("GET", "/api/studio/slots/{slot_id}/materials")), false, Risk::Read),
        ("studio.calendar_list", Some("jeeta_studio_calendar_list"), Some(("GET", "/api/studio/calendar")), false, Risk::Read),
        ("studio.shoot_list", Some("jeeta_studio_shoot_list"), Some(("GET", "/api/studio/shoot-requests")), false, Risk::Read),
        ("studio.shoot_request", Some("jeeta_studio_shoot_request"), Some(("POST", "/api/studio/shoot-requests")), false, Risk::Write),
        ("studio.shoot_resolve", Some("jeeta_studio_shoot_resolve"), Some(("POST", "/api/studio/shoot-requests/{request_id}/resolve")), false, Risk::Write),
        ("studio.olay_confirm", None, Some(("POST", "/api/studio/olays/{olay_id}/confirm")), true, Risk::Write),
        ("studio.material_permission", None, Some(("PUT", "/api/studio/materials/{material_id}/permission")), true, Risk::Write),
        ("studio.material_free", None, Some(("POST", "/api/studio/materials/{material_id}/free")), true, Risk::Write),
        ("studio.material_bind", None, Some(("POST", "/api/studio/materials/{material_id}/bind")), true, Risk::Write),
        ("studio.material_delete", None, Some(("POST", "/api/studio/materials/{material_id}/delete")), true, Risk::Destructive),
        ("studio.calendar_set", None, Some(("PUT", "/api/studio/calendar/{key}/{year}")), true, Risk::Write),
        ("studio.material_policy_set", None, Some(("PUT", "/api/studio/materials/policy")), true, Risk::Write),
        ("studio.post_templates", Some("jeeta_studio_post_templates"), None, false, Risk::Read),
        ("studio.post_render", Some("jeeta_studio_post_render"), None, false, Risk::Write),
        ("studio.brand_get", Some("jeeta_studio_brand_get"), None, false, Risk::Read),
        ("studio.brand_set", Some("jeeta_studio_brand_set"), None, false, Risk::Write),
        ("studio.material_check_release", None, Some(("POST", "/api/studio/slots/{slot_id}/material-check/release")), true, Risk::Write),
        ("studio.post_requests", Some("jeeta_studio_post_requests"), Some(("GET", "/api/studio/post-requests")), false, Risk::Read),
        ("studio.posts_propose", Some("jeeta_studio_posts_propose"), Some(("POST", "/api/studio/post-requests/{request_id}/proposal")), false, Risk::Write),
        ("studio.posts_list", Some("jeeta_studio_posts_list"), Some(("GET", "/api/studio/posts")), false, Risk::Read),
        ("studio.weekly_summary", Some("jeeta_studio_weekly_summary"), Some(("GET", "/api/studio/summary")), false, Risk::Read),
        ("studio.posting_policy_set", None, Some(("PUT", "/api/studio/posting-policy")), true, Risk::Write),
        ("inbox.pending", Some("jeeta_inbox_pending"), Some(("GET", "/api/inbox/pending")), false, Risk::Read),
        ("inbox.context", Some("jeeta_inbox_context"), Some(("GET", "/api/inbox/conversations/{conversation_id}/context")), false, Risk::Read),
        ("inbox.conversations.list", Some("jeeta_inbox_conversations_list"), Some(("GET", "/api/inbox/conversations")), false, Risk::Read),
        ("inbox.platforms", None, Some(("GET", "/api/inbox/platforms")), true, Risk::Read),
        ("inbox.conversations.get", Some("jeeta_inbox_conversations_get"), Some(("GET", "/api/inbox/conversations/{conversation_id}")), false, Risk::Read),
        ("inbox.messages.list", Some("jeeta_inbox_messages_list"), Some(("GET", "/api/inbox/conversations/{conversation_id}/messages")), false, Risk::Read),
        ("inbox.message_media", Some("jeeta_inbox_message_media"), Some(("GET", "/api/inbox/messages/{message_id}/media")), false, Risk::Read),
        ("inbox.message_original", Some("jeeta_inbox_message_original"), Some(("GET", "/api/inbox/messages/{message_id}/original")), false, Risk::Read),
        ("inbox.message_story", None, Some(("GET", "/api/inbox/messages/{message_id}/story")), true, Risk::Read),
        ("inbox.take_over", Some("jeeta_inbox_take_over"), Some(("POST", "/api/inbox/conversations/{conversation_id}/take-over")), false, Risk::Write),
        ("inbox.hand_to_agent", Some("jeeta_inbox_hand_to_agent"), Some(("POST", "/api/inbox/conversations/{conversation_id}/hand-to-agent")), false, Risk::Write),
        ("inbox.snooze", Some("jeeta_inbox_snooze"), Some(("POST", "/api/inbox/conversations/{conversation_id}/snooze")), false, Risk::Write),
        ("inbox.unsnooze", Some("jeeta_inbox_unsnooze"), Some(("POST", "/api/inbox/conversations/{conversation_id}/unsnooze")), false, Risk::Write),
        ("inbox.close", Some("jeeta_inbox_close"), Some(("POST", "/api/inbox/conversations/{conversation_id}/close")), false, Risk::Write),
        ("inbox.reply", Some("jeeta_inbox_reply"), Some(("POST", "/api/inbox/conversations/{conversation_id}/reply")), false, Risk::Write),
        ("inbox.people.search", Some("jeeta_inbox_people_search"), Some(("GET", "/api/inbox/people")), false, Risk::Read),
        ("inbox.people.get", Some("jeeta_inbox_people_get"), Some(("GET", "/api/inbox/people/{person_id}")), false, Risk::Read),
        ("inbox.people.erase", Some("jeeta_inbox_people_erase"), Some(("POST", "/api/inbox/people/{person_id}/erase")), false, Risk::Destructive),
        ("inbox.people.create", Some("jeeta_inbox_people_create"), Some(("POST", "/api/inbox/people")), false, Risk::Write),
        ("inbox.people.set_kind", Some("jeeta_inbox_people_set_kind"), Some(("POST", "/api/inbox/people/{person_id}/kind")), false, Risk::Write),
        ("inbox.identities.add", Some("jeeta_inbox_identities_add"), Some(("POST", "/api/inbox/people/{person_id}/identities")), false, Risk::Write),
        ("inbox.journeys.open", Some("jeeta_inbox_journeys_open"), Some(("POST", "/api/inbox/people/{person_id}/journeys")), false, Risk::Write),
        ("inbox.events.report", Some("jeeta_inbox_events_report"), Some(("POST", "/api/inbox/journeys/{journey_id}/events")), false, Risk::Write),
        ("inbox.lost_reasons.list", Some("jeeta_inbox_lost_reasons_list"), Some(("GET", "/api/inbox/lost-reasons")), false, Risk::Read),
        ("inbox.lost_reasons.set", Some("jeeta_inbox_lost_reasons_set"), Some(("PUT", "/api/inbox/lost-reasons")), false, Risk::Write),
        ("inbox.journeys.get", Some("jeeta_inbox_journeys_get"), Some(("GET", "/api/inbox/journeys/{journey_id}")), false, Risk::Read),
        ("inbox.journeys.assign_owner", Some("jeeta_inbox_journeys_assign_owner"), Some(("POST", "/api/inbox/journeys/{journey_id}/owner")), false, Risk::Write),
        ("inbox.status_labels.set", Some("jeeta_inbox_status_labels_set"), Some(("PUT", "/api/inbox/status-labels")), false, Risk::Write),
        ("inbox.merges.list", Some("jeeta_inbox_merges_list"), Some(("GET", "/api/inbox/merges")), false, Risk::Read),
        ("inbox.merges.apply", Some("jeeta_inbox_merges_apply"), Some(("POST", "/api/inbox/merges/{merge_id}/apply")), false, Risk::Write),
        ("inbox.merges.undo", Some("jeeta_inbox_merges_undo"), Some(("POST", "/api/inbox/merges/{merge_id}/undo")), false, Risk::Destructive),
        ("inbox.merges.refuse", Some("jeeta_inbox_merges_refuse"), Some(("POST", "/api/inbox/merges/{merge_id}/refuse")), false, Risk::Write),
        ("inbox.tasks.create", Some("jeeta_inbox_tasks_create"), Some(("POST", "/api/inbox/journeys/{journey_id}/tasks")), false, Risk::Write),
        ("inbox.tasks.complete", Some("jeeta_inbox_tasks_complete"), Some(("POST", "/api/inbox/tasks/{task_id}/complete")), false, Risk::Write),
        ("inbox.tasks.list", Some("jeeta_inbox_tasks_list"), Some(("GET", "/api/inbox/tasks")), false, Risk::Read),
        ("inbox.notes.add", Some("jeeta_inbox_notes_add"), Some(("POST", "/api/inbox/journeys/{journey_id}/notes")), false, Risk::Write),
        ("inbox.consent.record", Some("jeeta_inbox_consent_record"), Some(("POST", "/api/inbox/people/{person_id}/consents")), false, Risk::Write),
        ("inbox.consent.list", Some("jeeta_inbox_consent_list"), Some(("GET", "/api/inbox/people/{person_id}/consents")), false, Risk::Read),
        ("inbox.suppressions.add", Some("jeeta_inbox_suppressions_add"), Some(("POST", "/api/inbox/people/{person_id}/suppressions")), false, Risk::Write),
        ("inbox.suppressions.remove", Some("jeeta_inbox_suppressions_remove"), Some(("DELETE", "/api/inbox/people/{person_id}/suppressions/{channel}/{reason}")), false, Risk::Write),
        ("inbox.send", Some("jeeta_inbox_send"), Some(("POST", "/api/inbox/people/{person_id}/send")), false, Risk::Write),
        ("inbox.email_settings_get", Some("jeeta_inbox_email_settings_get"), Some(("GET", "/api/inbox/email-settings")), false, Risk::Read),
        ("inbox.email_settings_set", Some("jeeta_inbox_email_settings_set"), Some(("PUT", "/api/inbox/email-settings")), false, Risk::Write),
        ("inbox.quotes.send", Some("jeeta_inbox_quotes_send"), Some(("POST", "/api/inbox/journeys/{journey_id}/quotes")), false, Risk::Write),
        ("inbox.quotes.accept", Some("jeeta_inbox_quotes_accept"), Some(("POST", "/api/inbox/quotes/{id}/accept")), false, Risk::Write),
        ("inbox.quotes.list", Some("jeeta_inbox_quotes_list"), Some(("GET", "/api/inbox/journeys/{journey_id}/quotes")), false, Risk::Read),
        ("inbox.appointments.book", Some("jeeta_inbox_appointments_book"), Some(("POST", "/api/inbox/journeys/{journey_id}/appointments")), false, Risk::Write),
        ("inbox.appointments.cancel", Some("jeeta_inbox_appointments_cancel"), Some(("POST", "/api/inbox/appointments/{id}/cancel")), false, Risk::Write),
        ("inbox.appointments.held", Some("jeeta_inbox_appointments_held"), Some(("POST", "/api/inbox/appointments/{id}/held")), false, Risk::Write),
        ("inbox.public.hide", Some("jeeta_inbox_public_hide"), Some(("POST", "/api/inbox/items/{item_id}/hide")), false, Risk::Write),
        ("inbox.public.delete", Some("jeeta_inbox_public_delete"), Some(("POST", "/api/inbox/items/{item_id}/delete")), false, Risk::Destructive),
        ("inbox.public.mark_handled", Some("jeeta_inbox_public_mark_handled"), Some(("POST", "/api/inbox/items/handled")), false, Risk::Write),
        ("inbox.public.approve", Some("jeeta_inbox_public_approve"), Some(("POST", "/api/inbox/replies/{outbox_id}/approve")), false, Risk::Write),
        ("inbox.public.discard", Some("jeeta_inbox_public_discard"), Some(("POST", "/api/inbox/replies/{outbox_id}/discard")), false, Risk::Write),
        ("inbox.comment_rules.list", Some("jeeta_inbox_comment_rules_list"), None, false, Risk::Read),
        ("inbox.comment_rules.set", Some("jeeta_inbox_comment_rules_set"), None, false, Risk::Write),
        ("inbox.comment_rules.due", Some("jeeta_inbox_comment_rules_due"), None, false, Risk::Read),
        ("inbox.ad_share.record", Some("jeeta_inbox_ad_share_record"), None, false, Risk::Write),
        ("auth.register", None, Some(("POST", "/api/auth/register")), true, Risk::Write),
        ("auth.login", None, Some(("POST", "/api/auth/login")), true, Risk::Write),
        ("auth.logout", None, Some(("POST", "/api/auth/logout")), true, Risk::Write),
        ("auth.me", None, Some(("GET", "/api/auth/me")), true, Risk::Read),
        ("auth.forgot_password", None, Some(("POST", "/api/auth/forgot-password")), true, Risk::Write),
        ("auth.reset_password", None, Some(("POST", "/api/auth/reset-password")), true, Risk::Write),
        ("auth.verify_email", None, Some(("POST", "/api/auth/verify-email")), true, Risk::Write),
        ("auth.resend_verification", None, Some(("POST", "/api/auth/resend-verification")), true, Risk::Write),
        ("auth.oauth_request", None, Some(("GET", "/api/oauth/requests/{handle}")), true, Risk::Read),
        ("auth.oauth_decide", None, Some(("POST", "/api/oauth/requests/{handle}/decision")), true, Risk::Write),
        ("billing.status", None, Some(("GET", "/api/billing")), true, Risk::Read),
        ("billing.activate", None, Some(("POST", "/api/billing/activate")), true, Risk::Write),
        ("billing.report_payment", Some("jeeta_billing_report_payment"), Some(("POST", "/api/billing/payments")), false, Risk::Write),
        ("modules.list", Some("jeeta_modules_list"), Some(("GET", "/api/workspace/modules")), false, Risk::Read),
        ("modules.install", Some("jeeta_modules_install"), Some(("PUT", "/api/workspace/modules/{module_id}")), false, Risk::Write),
        ("modules.guide", Some("jeeta_modules_guide"), Some(("GET", "/api/workspace/guide")), false, Risk::Read),
        ("modules.guide_close", None, Some(("PUT", "/api/workspace/guide/{module_id}")), true, Risk::Write),
        ("modules.update", Some("jeeta_modules_update"), Some(("PATCH", "/api/workspace/modules/{module_id}")), false, Risk::Write),
        ("modules.remove", Some("jeeta_modules_remove"), Some(("DELETE", "/api/workspace/modules/{module_id}")), false, Risk::Write),
        ("workspace.info", Some("jeeta_workspace_info"), Some(("GET", "/api/workspace")), false, Risk::Read),
        ("workspace.switch", None, Some(("POST", "/api/auth/switch-workspace")), true, Risk::Write),
        ("team.list", Some("jeeta_team_list"), Some(("GET", "/api/team")), false, Risk::Read),
        ("team.invite", Some("jeeta_team_invite"), Some(("POST", "/api/team/invites")), false, Risk::Write),
        ("team.accept_invite", None, Some(("POST", "/api/team/invites/accept")), true, Risk::Write),
        ("team.set_role", Some("jeeta_team_set_role"), Some(("PATCH", "/api/team/{membership_id}/role")), false, Risk::Write),
        ("team.remove", Some("jeeta_team_remove"), Some(("DELETE", "/api/team/{membership_id}")), false, Risk::Destructive),
        ("roles.list", Some("jeeta_roles_list"), Some(("GET", "/api/roles")), false, Risk::Read),
        ("roles.create", Some("jeeta_roles_create"), Some(("POST", "/api/roles")), false, Risk::Write),
        ("roles.update", Some("jeeta_roles_update"), Some(("PATCH", "/api/roles/{role_id}")), false, Risk::Write),
        ("roles.delete", Some("jeeta_roles_delete"), Some(("DELETE", "/api/roles/{role_id}")), false, Risk::Destructive),
        ("api_keys.create", Some("jeeta_api_keys_create"), Some(("POST", "/api/api-keys")), false, Risk::Write),
        ("api_keys.list", Some("jeeta_api_keys_list"), Some(("GET", "/api/api-keys")), false, Risk::Read),
        ("api_keys.revoke", Some("jeeta_api_keys_revoke"), Some(("DELETE", "/api/api-keys/{key_id}")), false, Risk::Destructive),
        ("agents.list", Some("jeeta_agents_list"), Some(("GET", "/api/agents")), false, Risk::Read),
        ("agents.whoami", Some("jeeta_agent_whoami"), Some(("GET", "/api/whoami")), false, Risk::Read),
        ("agents.seat", Some("jeeta_agent_seat"), None, false, Risk::Read),
        ("agents.wakes", None, Some(("GET", "/api/agents/wakes")), true, Risk::Read),
        ("agents.wake_set", None, Some(("PUT", "/api/agents/{api_key_id}/wake")), true, Risk::Write),
        ("agents.wake_remove", None, Some(("DELETE", "/api/agents/{api_key_id}/wake")), true, Risk::Write),
        ("agents.wake_now", None, Some(("POST", "/api/agents/{api_key_id}/wake/run")), true, Risk::Write),
        ("ledger.list", Some("jeeta_ledger_list"), Some(("GET", "/api/ledger")), false, Risk::Read),
        ("strategy.get", Some("jeeta_strategy_get"), Some(("GET", "/api/strategy")), false, Risk::Read),
        ("strategy.list_versions", Some("jeeta_strategy_list_versions"), Some(("GET", "/api/strategy/versions")), false, Risk::Read),
        ("strategy.consultation", Some("jeeta_strategy_consultation"), Some(("GET", "/api/strategy/versions/{version_id}/consultation")), false, Risk::Read),
        ("strategy.knowledge_get", Some("jeeta_strategy_knowledge_get"), Some(("GET", "/api/knowledge")), false, Risk::Read),
        ("strategy.card_create", None, Some(("POST", "/api/knowledge/cards")), true, Risk::Write),
        ("strategy.card_update", None, Some(("PATCH", "/api/knowledge/cards/{card_id}")), true, Risk::Write),
        ("strategy.card_archive", None, Some(("POST", "/api/knowledge/cards/{card_id}/archive")), true, Risk::Write),
        ("strategy.card_history", None, Some(("GET", "/api/knowledge/cards/{card_id}/history")), true, Risk::Read),
        ("strategy.rules_save", None, Some(("PUT", "/api/knowledge/rules")), true, Risk::Spend),
        ("strategy.goals_save", None, Some(("PUT", "/api/knowledge/goals")), true, Risk::Write),
        ("strategy.post_approval_set", None, Some(("POST", "/api/knowledge/post-approval")), true, Risk::Write),
        ("strategy.note_add", None, Some(("POST", "/api/knowledge/notes")), true, Risk::Write),
        ("strategy.note_withdraw", None, Some(("POST", "/api/knowledge/notes/{note_id}/withdraw")), true, Risk::Write),
        ("strategy.proposal_accept", None, Some(("POST", "/api/knowledge/proposals/{proposal_id}/accept")), true, Risk::Write),
        ("strategy.proposal_skip", None, Some(("POST", "/api/knowledge/proposals/{proposal_id}/skip")), true, Risk::Write),
        ("strategy.frame_apply", Some("jeeta_strategy_frame_apply"), None, false, Risk::Write),
        ("strategy.note_claim", Some("jeeta_strategy_note_claim"), None, false, Risk::Write),
        ("strategy.note_file", Some("jeeta_strategy_note_file"), None, false, Risk::Write),
        ("strategy.note_release", Some("jeeta_strategy_note_release"), None, false, Risk::Write),
        ("strategy.proposal_create", Some("jeeta_strategy_proposal_create"), None, false, Risk::Write),
        ("capability.list", Some("jeeta_capability_list"), Some(("GET", "/api/capabilities")), false, Risk::Read),
        ("capability.get", Some("jeeta_capability_get"), Some(("GET", "/api/capabilities/{capability_id}")), false, Risk::Read),
        ("capability.declare", Some("jeeta_capability_declare"), Some(("POST", "/api/capabilities")), false, Risk::Write),
        ("capability.update", Some("jeeta_capability_update"), Some(("PATCH", "/api/capabilities/{capability_id}")), false, Risk::Write),
        ("capability.verify", Some("jeeta_capability_verify"), Some(("POST", "/api/capabilities/{capability_id}/verify")), false, Risk::Write),
        ("capability.mark_unreachable", Some("jeeta_capability_mark_unreachable"), Some(("POST", "/api/capabilities/{capability_id}/unreachable")), false, Risk::Write),
        ("capability.set_policy", Some("jeeta_capability_set_policy"), Some(("PUT", "/api/capabilities/{capability_id}/policy")), false, Risk::Write),
        ("capability.retire", Some("jeeta_capability_retire"), Some(("POST", "/api/capabilities/{capability_id}/retire")), false, Risk::Destructive),
        ("capability.link_budget", Some("jeeta_capability_link_budget"), Some(("POST", "/api/capabilities/{capability_id}/budget-links")), false, Risk::Write),
        ("capability.unlink_budget", Some("jeeta_capability_unlink_budget"), Some(("DELETE", "/api/capabilities/{capability_id}/budget-links/{budget_item_id}")), false, Risk::Write),
        ("capability.groups.list", Some("jeeta_capability_groups_list"), Some(("GET", "/api/capability-groups")), false, Risk::Read),
        ("capability.groups.create", Some("jeeta_capability_groups_create"), Some(("POST", "/api/capability-groups")), false, Risk::Write),
        ("capability.groups.rename", Some("jeeta_capability_groups_rename"), Some(("PATCH", "/api/capability-groups/{group_id}")), false, Risk::Write),
        ("capability.groups.delete", Some("jeeta_capability_groups_delete"), Some(("DELETE", "/api/capability-groups/{group_id}")), false, Risk::Destructive),
        ("capability.groups.add_member", Some("jeeta_capability_groups_add_member"), Some(("POST", "/api/capability-groups/{group_id}/members")), false, Risk::Write),
        ("capability.groups.remove_member", Some("jeeta_capability_groups_remove_member"), Some(("DELETE", "/api/capability-groups/{group_id}/members/{capability_id}")), false, Risk::Write),
        ("budget.items.list", Some("jeeta_budget_items_list"), Some(("GET", "/api/budget/items")), false, Risk::Read),
        ("budget.items.create", Some("jeeta_budget_items_create"), Some(("POST", "/api/budget/items")), false, Risk::Write),
        ("budget.items.update", Some("jeeta_budget_items_update"), Some(("PATCH", "/api/budget/items/{budget_item_id}")), false, Risk::Write),
        ("budget.items.retire", Some("jeeta_budget_items_retire"), Some(("POST", "/api/budget/items/{budget_item_id}/retire")), false, Risk::Destructive),
        ("budget.spend.record", Some("jeeta_budget_spend_record"), Some(("POST", "/api/budget/items/{budget_item_id}/spend")), false, Risk::Spend),
        ("budget.spend.list", Some("jeeta_budget_spend_list"), Some(("GET", "/api/budget/items/{budget_item_id}/spend")), false, Risk::Read),
        ("budget.breakdown", Some("jeeta_budget_breakdown"), Some(("GET", "/api/budget/breakdown")), false, Risk::Read),
        ("budget.stop", None, Some(("POST", "/api/budget/stop")), true, Risk::Write),
        ("connector.start_oauth", Some("jeeta_connector_start_oauth"), Some(("POST", "/api/connectors/oauth/start")), false, Risk::Write),
        ("connector.complete_oauth", None, Some(("GET", "/api/connectors/oauth/callback/{provider}")), true, Risk::Write),
        ("connector.confirm_assets", Some("jeeta_connector_confirm_assets"), Some(("POST", "/api/connectors/oauth/{pending_id}/confirm")), false, Risk::Write),
        ("connector.set_credentials", Some("jeeta_connector_set_credentials"), Some(("POST", "/api/connectors/credentials")), false, Risk::Write),
        ("connector.probe", Some("jeeta_connector_probe"), Some(("POST", "/api/connectors/{capability_id}/probe")), false, Risk::Write),
        ("connector.health", Some("jeeta_connector_health"), Some(("GET", "/api/connectors/health")), false, Risk::Read),
        ("connector.reconnect", Some("jeeta_connector_reconnect"), Some(("POST", "/api/connectors/{capability_id}/reconnect")), false, Risk::Write),
        ("connector.hooks", Some("jeeta_connector_hooks"), Some(("GET", "/api/connectors/hooks")), false, Risk::Read),
        ("connector.set_pbx_policy", Some("jeeta_connector_set_pbx_policy"), Some(("PUT", "/api/connectors/{capability_id}/pbx-policy")), false, Risk::Write),
        ("connector.set_shop_order", Some("jeeta_connector_set_shop_order"), Some(("PUT", "/api/connectors/{capability_id}/shop-order")), false, Risk::Write),
        ("calls.policy_get", Some("jeeta_calls_policy_get"), Some(("GET", "/api/calls/policy")), false, Risk::Read),
        ("calls.policy_set", Some("jeeta_calls_policy_set"), Some(("PUT", "/api/calls/policy")), false, Risk::Write),
        ("calls.outcomes_set", Some("jeeta_calls_outcomes_set"), Some(("PUT", "/api/calls/outcomes")), false, Risk::Write),
        ("calls.scenario_set", Some("jeeta_calls_scenario_set"), Some(("PUT", "/api/calls/scenarios")), false, Risk::Write),
        ("calls.scorecard_set", Some("jeeta_calls_scorecard_set"), Some(("PUT", "/api/calls/scorecard")), false, Risk::Write),
        ("calls.queue_set", Some("jeeta_calls_queue_set"), Some(("PUT", "/api/calls/queues")), false, Risk::Write),
        ("calls.queue_add", Some("jeeta_calls_queue_add"), Some(("POST", "/api/calls/queue-items")), false, Risk::Write),
        ("calls.queue_items", Some("jeeta_calls_queue_items"), Some(("GET", "/api/calls/queue-items")), false, Risk::Read),
        ("calls.next", Some("jeeta_calls_next"), Some(("POST", "/api/calls/next")), false, Risk::Write),
        ("calls.item_release", Some("jeeta_calls_item_release"), Some(("POST", "/api/calls/queue-items/{item_id}/release")), false, Risk::Write),
        ("calls.worker_set", Some("jeeta_calls_worker_set"), Some(("PUT", "/api/calls/worker")), false, Risk::Write),
        ("calls.workers_list", Some("jeeta_calls_workers_list"), Some(("GET", "/api/calls/workers")), false, Risk::Read),
        ("calls.line_get", Some("jeeta_calls_line_get"), Some(("GET", "/api/calls/line")), false, Risk::Read),
        ("calls.line_setup", Some("jeeta_calls_line_setup"), Some(("PUT", "/api/calls/line")), false, Risk::Write),
        ("calls.board", Some("jeeta_calls_board"), Some(("GET", "/api/calls/board")), false, Risk::Read),
        ("calls.measures", Some("jeeta_calls_measures"), Some(("GET", "/api/calls/measures")), false, Risk::Read),
        ("calls.inbound_set", Some("jeeta_calls_inbound_set"), Some(("PUT", "/api/calls/inbound")), false, Risk::Write),
        ("calls.inbound_route", Some("jeeta_calls_inbound_route"), Some(("POST", "/api/calls/inbound/route")), false, Risk::Write),
        ("calls.inbound_list", Some("jeeta_calls_inbound_list"), Some(("GET", "/api/calls/inbound")), false, Risk::Read),
        ("calls.place", Some("jeeta_calls_place"), Some(("POST", "/api/calls")), false, Risk::Spend),
        ("calls.get", Some("jeeta_calls_get"), Some(("GET", "/api/calls/{call_id}")), false, Risk::Read),
        ("calls.list", Some("jeeta_calls_list"), Some(("GET", "/api/calls")), false, Risk::Read),
        ("calls.end", Some("jeeta_calls_end"), Some(("POST", "/api/calls/{call_id}/end")), false, Risk::Write),
        ("calls.listen", Some("jeeta_calls_listen"), Some(("GET", "/api/calls/{call_id}/events")), false, Risk::Read),
        ("calls.say", Some("jeeta_calls_say"), Some(("POST", "/api/calls/{call_id}/say")), false, Risk::Write),
        ("calls.transfer", Some("jeeta_calls_transfer"), Some(("POST", "/api/calls/{call_id}/transfer")), false, Risk::Write),
        ("calls.consult", Some("jeeta_calls_consult"), Some(("POST", "/api/calls/{call_id}/consult")), false, Risk::Write),
        ("calls.join", Some("jeeta_calls_join"), Some(("POST", "/api/calls/{call_id}/join")), false, Risk::Write),
        ("calls.keys", Some("jeeta_calls_keys"), Some(("POST", "/api/calls/{call_id}/keys")), false, Risk::Write),
        ("calls.monitor", Some("jeeta_calls_monitor"), Some(("POST", "/api/calls/{call_id}/monitor")), false, Risk::Write),
        ("calls.whisper", Some("jeeta_calls_whisper"), Some(("POST", "/api/calls/{call_id}/whisper")), false, Risk::Write),
        ("calls.hold", Some("jeeta_calls_hold"), Some(("POST", "/api/calls/{call_id}/hold")), false, Risk::Write),
        ("calls.record", Some("jeeta_calls_record"), Some(("POST", "/api/calls/{call_id}/recording")), false, Risk::Write),
        ("calls.csat", Some("jeeta_calls_csat"), Some(("POST", "/api/calls/{call_id}/csat")), false, Risk::Write),
        ("calls.transcript_set", Some("jeeta_calls_transcript_set"), Some(("PUT", "/api/calls/{call_id}/transcript")), false, Risk::Write),
        ("calls.recording", Some("jeeta_calls_recording"), Some(("GET", "/api/calls/{call_id}/recording")), false, Risk::Read),
        ("calls.recording_delete", Some("jeeta_calls_recording_delete"), Some(("DELETE", "/api/calls/{call_id}/recording")), false, Risk::Write),
        ("calls.review", Some("jeeta_calls_review"), Some(("POST", "/api/calls/{call_id}/review")), false, Risk::Write),
        ("calls.line_test", None, Some(("POST", "/api/calls/line/test")), true, Risk::Spend),
        ("calls.line_confirm", None, Some(("POST", "/api/calls/line/confirm")), true, Risk::Write),
        ("calls.approve", None, Some(("POST", "/api/calls/{call_id}/approval")), true, Risk::Spend),
        ("calls.bridge.register", None, Some(("POST", "/api/voice/bridge/register")), true, Risk::Write),
        ("calls.bridge.commands", None, Some(("GET", "/api/voice/bridge/commands")), true, Risk::Read),
        ("calls.bridge.events", None, Some(("POST", "/api/voice/bridge/events")), true, Risk::Write),
        ("calls.bridge.recording", None, Some(("POST", "/api/voice/bridge/recordings")), true, Risk::Write),
        ("devices.bridge.register", None, Some(("POST", "/api/devices/bridge/register")), true, Risk::Write),
        ("devices.bridge.commands", None, Some(("GET", "/api/devices/bridge/commands")), true, Risk::Read),
        ("devices.bridge.results", None, Some(("POST", "/api/devices/bridge/results")), true, Risk::Write),
        ("devices.bridge.files", None, Some(("POST", "/api/devices/bridge/files")), true, Risk::Write),
        ("devices.pair.start", None, Some(("POST", "/api/devices/pair/start")), true, Risk::Write),
        ("devices.pair.status", None, Some(("POST", "/api/devices/pair/status")), true, Risk::Read),
        ("devices.list", Some("jeeta_devices_list"), Some(("GET", "/api/devices")), false, Risk::Read),
        ("devices.observe", Some("jeeta_devices_observe"), Some(("POST", "/api/devices/{capability_id}/observe")), false, Risk::Write),
        ("devices.act", Some("jeeta_devices_act"), Some(("POST", "/api/devices/{capability_id}/act")), false, Risk::Write),
        ("devices.command_get", Some("jeeta_devices_command_get"), Some(("GET", "/api/devices/commands/{command_id}")), false, Risk::Read),
        ("devices.commands", Some("jeeta_devices_commands"), Some(("GET", "/api/devices/{capability_id}/commands")), false, Risk::Read),
        ("devices.chat_send", Some("jeeta_devices_chat_send"), Some(("POST", "/api/devices/chat-send")), false, Risk::Write),
        ("devices.pair_approve", Some("jeeta_devices_pair_approve"), Some(("POST", "/api/devices/pair/approve")), false, Risk::Write),
        ("prospects.playbook", Some("jeeta_prospects_playbook"), Some(("GET", "/api/prospects/playbook")), false, Risk::Read),
        ("prospects.check", Some("jeeta_prospects_check"), Some(("POST", "/api/prospects/check")), false, Risk::Read),
        ("prospects.create", Some("jeeta_prospects_create"), Some(("POST", "/api/prospects")), false, Risk::Write),
        ("prospects.update", Some("jeeta_prospects_update"), Some(("PATCH", "/api/prospects/{prospect_id}")), false, Risk::Write),
        ("prospects.list", Some("jeeta_prospects_list"), Some(("GET", "/api/prospects")), false, Risk::Read),
        ("prospects.get", Some("jeeta_prospects_get"), Some(("GET", "/api/prospects/{prospect_id}")), false, Risk::Read),
        ("prospects.score", Some("jeeta_prospects_score"), Some(("POST", "/api/prospects/{prospect_id}/scores")), false, Risk::Write),
        ("prospects.decide", Some("jeeta_prospects_decide"), Some(("POST", "/api/prospects/{prospect_id}/decision")), false, Risk::Write),
        ("prospects.do_not_contact", Some("jeeta_prospects_do_not_contact"), Some(("POST", "/api/prospects/do-not-contact")), false, Risk::Destructive),
        ("prospects.dnc_lift", Some("jeeta_prospects_dnc_lift"), Some(("POST", "/api/prospects/do-not-contact/lift")), false, Risk::Write),
        ("prospects.erase", Some("jeeta_prospects_erase"), Some(("POST", "/api/prospects/{prospect_id}/erase")), false, Risk::Destructive),
        ("prospects.settings_get", Some("jeeta_prospects_settings_get"), Some(("GET", "/api/prospects/settings")), false, Risk::Read),
        ("prospects.settings_set", Some("jeeta_prospects_settings_set"), Some(("PUT", "/api/prospects/settings")), false, Risk::Write),
        ("prospects.promote", Some("jeeta_prospects_promote"), Some(("POST", "/api/prospects/promote")), false, Risk::Write),
        ("prospects.report", Some("jeeta_prospects_report"), Some(("GET", "/api/prospects/report")), false, Risk::Read),
        ("prospects.message_draft", None, Some(("POST", "/api/prospects/{prospect_id}/draft")), true, Risk::Write),
        ("research.tasks_list", Some("jeeta_research_tasks_list"), Some(("GET", "/api/research/tasks")), false, Risk::Read),
        ("research.tasks_get", Some("jeeta_research_tasks_get"), Some(("GET", "/api/research/tasks/{task_id}")), false, Risk::Read),
        ("research.tasks_create", Some("jeeta_research_tasks_create"), Some(("POST", "/api/research/tasks")), false, Risk::Write),
        ("research.tasks_claim", Some("jeeta_research_tasks_claim"), Some(("POST", "/api/research/tasks/{task_id}/claim")), false, Risk::Write),
        ("research.tasks_close", Some("jeeta_research_tasks_close"), Some(("POST", "/api/research/tasks/{task_id}/close")), false, Risk::Write),
        ("design.list", Some("jeeta_design_list"), Some(("GET", "/api/designs")), false, Risk::Read),
        ("design.get", Some("jeeta_design_get"), Some(("GET", "/api/designs/{key}")), false, Risk::Read),
        ("design.version_save", Some("jeeta_design_version_save"), Some(("POST", "/api/designs/{key}/versions")), false, Risk::Write),
        ("design.recheck", Some("jeeta_design_recheck"), Some(("POST", "/api/designs/{key}/recheck")), false, Risk::Write),
        ("design.file_upload", Some("jeeta_design_file_upload"), Some(("POST", "/api/designs/{key}/files")), false, Risk::Write),
        ("design.file", None, Some(("GET", "/api/design-files/{file_id}")), true, Risk::Read),
        ("design.send", Some("jeeta_design_send"), Some(("POST", "/api/designs/{key}/send")), false, Risk::Write),
        ("sales.stages_get", Some("jeeta_sales_stages_get"), Some(("GET", "/api/sales/stages")), false, Risk::Read),
        ("sales.stages_set", Some("jeeta_sales_stages_set"), Some(("PUT", "/api/sales/stages")), false, Risk::Write),
        ("sales.orders_list", Some("jeeta_sales_orders_list"), Some(("GET", "/api/sales/orders")), false, Risk::Read),
        ("sales.order_get", Some("jeeta_sales_order_get"), Some(("GET", "/api/sales/orders/{order_id}")), false, Risk::Read),
        ("sales.order_open", Some("jeeta_sales_order_open"), Some(("POST", "/api/sales/orders")), false, Risk::Write),
        ("sales.order_move", Some("jeeta_sales_order_move"), Some(("POST", "/api/sales/orders/{order_id}/move")), false, Risk::Write),
        ("sales.order_pay", Some("jeeta_sales_order_pay"), Some(("POST", "/api/sales/orders/{order_id}/payments")), false, Risk::Write),
        ("sales.order_cancel", Some("jeeta_sales_order_cancel"), Some(("POST", "/api/sales/orders/{order_id}/cancel")), false, Risk::Write),
        ("approvals.ask", Some("jeeta_approvals_ask"), Some(("POST", "/api/approvals")), false, Risk::Write),
        ("approvals.answer", Some("jeeta_approvals_answer"), Some(("POST", "/api/approvals/{approval_id}/answer")), false, Risk::Write),
        ("approvals.list", Some("jeeta_approvals_list"), Some(("GET", "/api/approvals")), false, Risk::Read),
        ("ideas.list", Some("jeeta_ideas_list"), Some(("GET", "/api/ideas")), false, Risk::Read),
        ("ideas.get", Some("jeeta_ideas_get"), Some(("GET", "/api/ideas/{idea_id}")), false, Risk::Read),
        ("ideas.propose", Some("jeeta_ideas_propose"), Some(("POST", "/api/ideas")), false, Risk::Write),
        ("ideas.decide", Some("jeeta_ideas_decide"), Some(("POST", "/api/ideas/{idea_id}/decide")), false, Risk::Write),
        ("ideas.start", Some("jeeta_ideas_start"), Some(("POST", "/api/ideas/{idea_id}/start")), false, Risk::Write),
        ("ideas.hook_score", Some("jeeta_ideas_hook_score"), None, false, Risk::Write),
        ("ideas.hooks", Some("jeeta_ideas_hooks"), None, false, Risk::Read),
        ("ideas.hook_rule_set", Some("jeeta_ideas_hook_rule_set"), None, false, Risk::Write),
        ("results.goal_get", Some("jeeta_results_goal_get"), Some(("GET", "/api/results/goal")), false, Risk::Read),
        ("results.goal_set", Some("jeeta_results_goal_set"), Some(("PUT", "/api/results/goal")), false, Risk::Write),
        ("results.pending", Some("jeeta_results_pending"), Some(("GET", "/api/results/pending")), false, Risk::Read),
        ("results.compare", Some("jeeta_results_compare"), Some(("GET", "/api/results/compare")), false, Risk::Read),
        ("results.insight_write", Some("jeeta_results_insight_write"), Some(("POST", "/api/results/insights")), false, Risk::Write),
        ("flow.graph", Some("jeeta_flow_graph"), Some(("GET", "/api/flow")), false, Risk::Read),
        ("flow.records", Some("jeeta_flow_records"), Some(("GET", "/api/flow/modules/{module_id}/records")), false, Risk::Read),
        ("flow.emit", Some("jeeta_flow_emit"), Some(("POST", "/api/flow/records")), false, Risk::Write),
        ("flow.give", Some("jeeta_flow_give"), Some(("POST", "/api/flow/inbox")), false, Risk::Write),
        ("flow.ack", Some("jeeta_flow_ack"), Some(("POST", "/api/flow/receipts")), false, Risk::Write),
        ("flow.runner_set", Some("jeeta_flow_runner_set"), Some(("POST", "/api/flow/runners")), false, Risk::Write),
        ("flow.wire", Some("jeeta_flow_wire"), Some(("POST", "/api/flow/wires")), false, Risk::Write),
        ("flow.module_context", Some("jeeta_flow_module_context"), None, false, Risk::Read),
        ("flow.source_call", Some("jeeta_flow_source_call"), None, false, Risk::Write),
        ("flow.canvas_set", None, Some(("PUT", "/api/flow/canvas")), true, Risk::Write),
        ("flow.module_seat", None, Some(("GET", "/api/flow/modules/{module_id}/seat")), true, Risk::Read),
        ("distribution.get", Some("jeeta_distribution_get"), Some(("GET", "/api/distribution")), false, Risk::Read),
        ("distribution.rules_set", Some("jeeta_distribution_rules_set"), Some(("PUT", "/api/distribution/rules")), false, Risk::Write),
        ("distribution.rep_set", Some("jeeta_distribution_rep_set"), Some(("PUT", "/api/distribution/reps/{user_id}")), false, Risk::Write),
        ("distribution.assignments_list", Some("jeeta_distribution_assignments_list"), Some(("GET", "/api/distribution/assignments")), false, Risk::Read),
        ("distribution.backfill", Some("jeeta_distribution_backfill"), Some(("POST", "/api/distribution/backfill")), false, Risk::Write),
        ("outreach.templates_list", Some("jeeta_outreach_templates_list"), Some(("GET", "/api/outreach/templates")), false, Risk::Read),
        ("outreach.templates_save", Some("jeeta_outreach_templates_save"), Some(("POST", "/api/outreach/templates")), false, Risk::Write),
        ("outreach.templates_archive", Some("jeeta_outreach_templates_archive"), Some(("POST", "/api/outreach/templates/{template_id}/archive")), false, Risk::Write),
        ("outreach.campaigns_list", Some("jeeta_outreach_campaigns_list"), Some(("GET", "/api/outreach/campaigns")), false, Risk::Read),
        ("outreach.campaigns_get", Some("jeeta_outreach_campaigns_get"), Some(("GET", "/api/outreach/campaigns/{campaign_id}")), false, Risk::Read),
        ("outreach.campaigns_save", Some("jeeta_outreach_campaigns_save"), Some(("POST", "/api/outreach/campaigns")), false, Risk::Write),
        ("outreach.audience_preview", Some("jeeta_outreach_audience_preview"), Some(("POST", "/api/outreach/audience-preview")), false, Risk::Read),
        ("outreach.campaigns_launch", Some("jeeta_outreach_campaigns_launch"), Some(("POST", "/api/outreach/campaigns/{campaign_id}/launch")), false, Risk::Write),
        ("outreach.campaigns_approve", Some("jeeta_outreach_campaigns_approve"), Some(("POST", "/api/outreach/campaigns/{campaign_id}/approve")), false, Risk::Write),
        ("outreach.campaigns_control", Some("jeeta_outreach_campaigns_control"), Some(("POST", "/api/outreach/campaigns/{campaign_id}/control")), false, Risk::Write),
        ("outreach.enroll", Some("jeeta_outreach_enroll"), Some(("POST", "/api/outreach/campaigns/{campaign_id}/enrollments")), false, Risk::Write),
        ("outreach.enrollments_list", Some("jeeta_outreach_enrollments_list"), Some(("GET", "/api/outreach/campaigns/{campaign_id}/enrollments")), false, Risk::Read),
        ("outreach.enrollments_stop", Some("jeeta_outreach_enrollments_stop"), Some(("POST", "/api/outreach/enrollments/{enrollment_id}/stop")), false, Risk::Write),
        ("outreach.personalize", Some("jeeta_outreach_personalize"), Some(("POST", "/api/outreach/enrollments/personalization")), false, Risk::Write),
        ("outreach.test_send", Some("jeeta_outreach_test_send"), Some(("POST", "/api/outreach/campaigns/{campaign_id}/test")), false, Risk::Write),
        ("outreach.report", Some("jeeta_outreach_report"), Some(("GET", "/api/outreach/report")), false, Risk::Read),
        ("outreach.settings_get", Some("jeeta_outreach_settings_get"), Some(("GET", "/api/outreach/settings")), false, Risk::Read),
        ("outreach.settings_set", Some("jeeta_outreach_settings_set"), Some(("PUT", "/api/outreach/settings")), false, Risk::Write),
        ("events.pending", Some("jeeta_events_pending"), Some(("GET", "/api/events/pending")), false, Risk::Read),
        ("events.ack", Some("jeeta_events_ack"), Some(("POST", "/api/events/ack")), false, Risk::Write),
        ("events.list", Some("jeeta_events_list"), Some(("GET", "/api/events")), false, Risk::Read),
        ("work.pending", Some("jeeta_work_pending"), Some(("GET", "/api/work/pending")), false, Risk::Read),
        ("work.checkin", Some("jeeta_work_checkin"), None, false, Risk::Write),
        ("work.set_checkin_interval", Some("jeeta_work_set_checkin_interval"), Some(("PUT", "/api/work/checkin-interval")), false, Risk::Write),
        ("platform.login", None, Some(("POST", "/api/platform/login")), true, Risk::Write),
        ("platform.workspaces.list", None, Some(("GET", "/api/platform/workspaces")), true, Risk::Read),
        ("platform.payments.list", None, Some(("GET", "/api/platform/payments")), true, Risk::Read),
        ("platform.billing.confirm", None, Some(("POST", "/api/platform/workspaces/{workspace_id}/payments/{payment_id}/confirm")), true, Risk::Write),
        ("platform.billing.reissue", None, Some(("POST", "/api/platform/workspaces/{workspace_id}/payments/{payment_id}/reissue")), true, Risk::Write),
        ("platform.billing.revoke_activation", None, Some(("POST", "/api/platform/workspaces/{workspace_id}/revoke-activation")), true, Risk::Write),
        ("platform.workspaces.suspend", None, Some(("POST", "/api/platform/workspaces/{workspace_id}/suspend")), true, Risk::Write),
        ("platform.operators.reset_password", None, Some(("POST", "/api/platform/operators/{operator_id}/reset-password")), true, Risk::Write),
        ("ops.health", None, Some(("GET", "/api/platform/health")), true, Risk::Read),
        ("platform.workspaces.resume", None, Some(("POST", "/api/platform/workspaces/{workspace_id}/resume")), true, Risk::Write),
    ];
    assert_eq!(rows, expected);
    assert_eq!(CATALOG.len(), 454);
    for uc in CATALOG {
        assert_eq!(uc.gate, if ["ads.campaign_update", "ads.campaign_propose", "ads.campaign_approve", "ads.plan_submit", "ads.campaign_move", "ads.campaign_resume"].contains(&uc.id) || uc.id == "content.area_deliver" || uc.id == "content.delivery_accept" || uc.id == "content.own_make" || uc.id == "social.version_schedule" || uc.id == "social.post_plan" || uc.id == "inbox.send" || (uc.id.starts_with("studio.") && !["studio.brake", "studio.ledger", "studio.ledger_export", "studio.posting_policy_set"].contains(&uc.id) && !STUDIO_LIBRARY.contains(&uc.id)) || (uc.id.starts_with("calls.") && !["calls.policy_get", "calls.end", "calls.transfer"].contains(&uc.id) && !uc.id.starts_with("calls.bridge.") && !uc.id.starts_with("calls.line_")) || (uc.id.starts_with("prospects.") && !jt_app::catalog::OBJECTION_USE_CASES.contains(&uc.id)) || uc.id.starts_with("research.") || uc.id.starts_with("distribution.") || (uc.id.starts_with("outreach.") && !["outreach.campaigns_control", "outreach.enrollments_stop"].contains(&uc.id)) { GateMode::Gated } else { GateMode::Exempt }, "{}", uc.id);
    }
    let exempt = |e: StatusExemption| -> Vec<&str> {
        CATALOG
            .iter()
            .filter(|uc| uc.status_exemption == e)
            .map(|uc| uc.id)
            .collect()
    };
    assert_eq!(
        exempt(StatusExemption::Always),
        [
            "auth.register",
            "auth.login",
            "auth.logout",
            "auth.me",
            "auth.forgot_password",
            "auth.reset_password",
            "auth.verify_email",
            "auth.resend_verification",
            "auth.oauth_request",
            "auth.oauth_decide",
            "billing.status",
            "modules.list",
            "workspace.info",
            "workspace.switch",
            "devices.pair.start",
            "devices.pair.status",
            "prospects.do_not_contact",
            "prospects.erase",
            "platform.login",
            "platform.workspaces.list",
            "platform.payments.list",
            "platform.billing.confirm",
            "platform.billing.reissue",
            "platform.billing.revoke_activation",
            "platform.workspaces.suspend",
            "platform.operators.reset_password",
            "ops.health",
            "platform.workspaces.resume",
        ]
    );
    assert_eq!(
        exempt(StatusExemption::PendingPayment),
        [
            "billing.activate",
            "billing.report_payment",
            "strategy.get",
            "strategy.list_versions",
            "strategy.consultation",
            "strategy.knowledge_get",
            "strategy.card_create",
            "strategy.card_update",
            "strategy.card_archive",
            "strategy.card_history",
            "strategy.rules_save",
            "strategy.goals_save",
            "strategy.post_approval_set",
            "strategy.note_add",
            "strategy.note_withdraw",
            "strategy.proposal_accept",
            "strategy.proposal_skip",
            "strategy.frame_apply",
            "strategy.note_claim",
            "strategy.note_file",
            "strategy.note_release",
            "strategy.proposal_create",
            "work.pending",
            "work.checkin",
            "work.set_checkin_interval",
        ]
    );
}

#[test]
fn lookups_by_id_and_mcp_tool() {
    assert_eq!(
        find("team.invite").map(|uc| uc.mcp_tool),
        Some(Some("jeeta_team_invite"))
    );
    assert!(find("team.nope").is_none());
    assert_eq!(
        by_mcp_tool("jeeta_agent_whoami").map(|uc| uc.id),
        Some("agents.whoami")
    );
    assert!(by_mcp_tool("agents.whoami").is_none());
    assert_eq!(find("auth.me").map(|uc| uc.mcp_tool), Some(None));
    assert_eq!(
        by_mcp_tool("jeeta_work_checkin").map(|uc| (uc.id, uc.panel_route)),
        Some(("work.checkin", None))
    );
}

#[test]
fn gate_mode_and_risk_serialise_snake_case() {
    assert_eq!(serde_json::to_value(GateMode::Exempt).unwrap(), "exempt");
    assert_eq!(serde_json::to_value(GateMode::Gated).unwrap(), "gated");
    for (risk, name) in [
        (Risk::Read, "read"),
        (Risk::Write, "write"),
        (Risk::Spend, "spend"),
        (Risk::Destructive, "destructive"),
    ] {
        assert_eq!(serde_json::to_value(risk).unwrap(), name);
    }
}

#[path = "studio_contracts.rs"]
mod studio_contracts;

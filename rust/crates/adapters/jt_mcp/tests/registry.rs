//! The tool registry against the use-case catalog: one tool per catalog row with an MCP tool,
//! named and described as the catalog says.

use std::collections::BTreeSet;

use jt_app::catalog::{CATALOG, Risk};
use jt_mcp::{NOT_YET_DEFINED, ToolSpec, registry, registry_with, risk_tag};
use jt_tenancy::Permission;
use serde_json::Value;

const TOOLS: &[&str] = &[
    "jeeta_content_olay_view",
    "jeeta_content_area_claim",
    "jeeta_content_area_progress",
    "jeeta_content_area_release",
    "jeeta_content_area_deliver",
    "jeeta_content_studio_get",
    "jeeta_content_edit_plan",
    "jeeta_content_edit_command",
    "jeeta_content_render_add",
    "jeeta_content_run_record",
    "jeeta_content_models_declare",
    "jeeta_content_models_list",
    "jeeta_social_version_schedule",
    "jeeta_social_time_check",
    "jeeta_social_post_plan",
    "jeeta_social_versions_waiting",
    "jeeta_social_accounts_list",
    "jeeta_social_account_get",
    "jeeta_social_post_check",
    "jeeta_social_own_posts",
    "jeeta_social_own_post_image",
    "jeeta_social_own_post",
    "jeeta_social_audience",
    "jeeta_studio_adsets_list",
    "jeeta_studio_adset_bind",
    "jeeta_studio_budget_move",
    "jeeta_studio_learned",
    "jeeta_studio_judgment_record",
    "jeeta_studio_file_upload",
    "jeeta_studio_file_upload_link",
    "jeeta_studio_piece_submit",
    "jeeta_studio_pending",
    "jeeta_studio_slot_get",
    "jeeta_studio_slot_cancel",
    "jeeta_studio_trend_record",
    "jeeta_studio_hypothesis_propose",
    "jeeta_studio_overview",
    "jeeta_studio_ledger",
    "jeeta_studio_ledger_export",
    "jeeta_studio_brake",
    "jeeta_studio_approve",
    "jeeta_studio_project_schedule",
    "jeeta_studio_project_list",
    "jeeta_studio_project_create",
    "jeeta_studio_project_get",
    "jeeta_studio_project_update",
    "jeeta_studio_project_materials",
    "jeeta_studio_project_request",
    "jeeta_studio_project_request_update",
    "jeeta_studio_project_publication",
    "jeeta_studio_olays_list",
    "jeeta_studio_olay_get",
    "jeeta_studio_olay_create",
    "jeeta_studio_olay_update",
    "jeeta_studio_materials_list",
    "jeeta_studio_material_get",
    "jeeta_studio_material_intelligence_list",
    "jeeta_studio_material_production_list",
    "jeeta_studio_material_production_claim",
    "jeeta_studio_post_templates",
    "jeeta_studio_post_render",
    "jeeta_studio_brand_get",
    "jeeta_studio_brand_set",
    "jeeta_studio_material_production_complete",
    "jeeta_studio_material_production_fail",
    "jeeta_studio_material_intelligence_get",
    "jeeta_studio_material_preview",
    "jeeta_studio_material_analysis_retry",
    "jeeta_studio_material_analysis_claim",
    "jeeta_studio_material_analysis_complete",
    "jeeta_studio_material_analysis_fail",
    "jeeta_studio_material_add",
    "jeeta_studio_material_tag",
    "jeeta_studio_material_rights",
    "jeeta_studio_slot_materials",
    "jeeta_studio_calendar_list",
    "jeeta_studio_shoot_list",
    "jeeta_studio_shoot_request",
    "jeeta_studio_shoot_resolve",
    "jeeta_studio_shoot_plan",
    "jeeta_studio_post_requests",
    "jeeta_studio_posts_propose",
    "jeeta_studio_posts_list",
    "jeeta_studio_weekly_summary",
    "jeeta_inbox_pending",
    "jeeta_inbox_context",
    "jeeta_inbox_conversations_list",
    "jeeta_inbox_conversations_get",
    "jeeta_inbox_messages_list",
    "jeeta_inbox_message_media",
    "jeeta_inbox_message_original",
    "jeeta_inbox_take_over",
    "jeeta_inbox_hand_to_agent",
    "jeeta_inbox_snooze",
    "jeeta_inbox_unsnooze",
    "jeeta_inbox_close",
    "jeeta_inbox_reply",
    "jeeta_inbox_consent_record",
    "jeeta_inbox_consent_list",
    "jeeta_inbox_suppressions_add",
    "jeeta_inbox_suppressions_remove",
    "jeeta_inbox_send",
    "jeeta_inbox_email_settings_get",
    "jeeta_inbox_email_settings_set",
    "jeeta_inbox_quotes_send",
    "jeeta_inbox_quotes_accept",
    "jeeta_inbox_quotes_list",
    "jeeta_inbox_appointments_book",
    "jeeta_inbox_appointments_cancel",
    "jeeta_inbox_appointments_held",
    "jeeta_inbox_public_hide",
    "jeeta_inbox_public_delete",
    "jeeta_inbox_public_mark_handled",
    "jeeta_inbox_public_approve",
    "jeeta_inbox_public_discard",
    "jeeta_inbox_comment_rules_list",
    "jeeta_inbox_comment_rules_set",
    "jeeta_inbox_comment_rules_due",
    "jeeta_inbox_whatsapp_templates_list",
    "jeeta_inbox_whatsapp_templates_create",
    "jeeta_inbox_whatsapp_templates_delete",
    "jeeta_inbox_public_label",
    "jeeta_inbox_community_get",
    "jeeta_inbox_community_set",
    "jeeta_inbox_community_open",
    "jeeta_inbox_community_update",
    "jeeta_inbox_community_report",
    "jeeta_inbox_community_check",
    "jeeta_inbox_ad_share_record",
    "jeeta_inbox_people_search",
    "jeeta_inbox_people_get",
    "jeeta_inbox_people_create",
    "jeeta_inbox_people_set_kind",
    "jeeta_inbox_people_erase",
    "jeeta_inbox_identities_add",
    "jeeta_inbox_journeys_open",
    "jeeta_inbox_events_report",
    "jeeta_inbox_lost_reasons_list",
    "jeeta_inbox_lost_reasons_set",
    "jeeta_inbox_journeys_get",
    "jeeta_inbox_journeys_assign_owner",
    "jeeta_inbox_status_labels_set",
    "jeeta_inbox_merges_list",
    "jeeta_inbox_merges_apply",
    "jeeta_inbox_merges_undo",
    "jeeta_inbox_merges_refuse",
    "jeeta_inbox_tasks_create",
    "jeeta_inbox_tasks_complete",
    "jeeta_inbox_tasks_list",
    "jeeta_inbox_notes_add",
    "jeeta_agent_whoami",
    "jeeta_agent_seat",
    "jeeta_billing_report_payment",
    "jeeta_modules_list",
    "jeeta_modules_guide",
    "jeeta_modules_quality",
    "jeeta_modules_install",
    "jeeta_modules_update",
    "jeeta_modules_pin",
    "jeeta_modules_remove",
    "jeeta_modules_copy_save",
    "jeeta_modules_copies",
    "jeeta_modules_snapshots",
    "jeeta_modules_snapshot_take",
    "jeeta_modules_snapshot_check",
    "jeeta_modules_fields",
    "jeeta_modules_fields_save",
    "jeeta_modules_field_values_save",
    "jeeta_modules_versions",
    "jeeta_modules_copy_remove",
    "jeeta_modules_copy_restore",
    "jeeta_modules_copy_do",
    "jeeta_code_list",
    "jeeta_code_state",
    "jeeta_code_guide",
    "jeeta_code_records",
    "jeeta_code_read",
    "jeeta_code_propose",
    "jeeta_code_take_back",
    "jeeta_code_decide",
    "jeeta_code_undo",
    "jeeta_code_screen",
    "jeeta_code_run",
    "jeeta_workspace_info",
    "jeeta_workspace_setup",
    "jeeta_workspace_request_open",
    "jeeta_team_list",
    "jeeta_team_invite",
    "jeeta_team_set_role",
    "jeeta_team_remove",
    "jeeta_roles_list",
    "jeeta_roles_create",
    "jeeta_roles_update",
    "jeeta_roles_delete",
    "jeeta_api_keys_create",
    "jeeta_api_keys_list",
    "jeeta_api_keys_set_scopes",
    "jeeta_api_keys_revoke",
    "jeeta_agents_list",
    "jeeta_ledger_list",
    "jeeta_strategy_get",
    "jeeta_strategy_knowledge_get",
    "jeeta_strategy_frame_apply",
    "jeeta_strategy_note_claim",
    "jeeta_strategy_note_file",
    "jeeta_strategy_note_release",
    "jeeta_strategy_proposal_create",
    "jeeta_strategy_list_versions",
    "jeeta_strategy_consultation",
    "jeeta_capability_list",
    "jeeta_capability_get",
    "jeeta_capability_declare",
    "jeeta_capability_update",
    "jeeta_capability_verify",
    "jeeta_capability_mark_unreachable",
    "jeeta_capability_set_policy",
    "jeeta_capability_retire",
    "jeeta_capability_link_budget",
    "jeeta_capability_unlink_budget",
    "jeeta_capability_groups_list",
    "jeeta_capability_groups_create",
    "jeeta_capability_groups_rename",
    "jeeta_capability_groups_delete",
    "jeeta_capability_groups_add_member",
    "jeeta_capability_groups_remove_member",
    "jeeta_budget_items_list",
    "jeeta_budget_items_create",
    "jeeta_budget_items_update",
    "jeeta_budget_items_retire",
    "jeeta_budget_spend_record",
    "jeeta_budget_spend_list",
    "jeeta_budget_breakdown",
    "jeeta_ads_campaigns_list",
    "jeeta_ads_campaign_get",
    "jeeta_ads_campaign_propose",
    "jeeta_ads_campaign_claim",
    "jeeta_ads_campaign_release",
    "jeeta_ads_plan_submit",
    "jeeta_ads_campaign_move",
    "jeeta_ads_campaign_pause",
    "jeeta_ads_ad_preview",
    "jeeta_ads_breakdown",
    "jeeta_ads_placement_check",
    "jeeta_ads_placement_controls_get",
    "jeeta_ads_placement_controls_set",
    "jeeta_ads_audiences_list",
    "jeeta_ads_audience_create",
    "jeeta_ads_signals_check",
    "jeeta_ads_book_get",
    "jeeta_ads_invoice_save",
    "jeeta_ads_test_set",
    "jeeta_ads_test_read",
    "jeeta_ads_test_close",
    "jeeta_work_pending",
    "jeeta_work_checkin",
    "jeeta_work_set_checkin_interval",
    "jeeta_connector_start_oauth",
    "jeeta_connector_confirm_assets",
    "jeeta_connector_set_credentials",
    "jeeta_connector_probe",
    "jeeta_connector_health",
    "jeeta_connector_reconnect",
    "jeeta_connector_hooks",
    "jeeta_connector_set_pbx_policy",
    "jeeta_connector_set_shop_order",
    "jeeta_calls_policy_get",
    "jeeta_calls_policy_set",
    "jeeta_calls_outcomes_set",
    "jeeta_calls_scenario_set",
    "jeeta_calls_scorecard_set",
    "jeeta_calls_queue_set",
    "jeeta_calls_queue_add",
    "jeeta_calls_queue_items",
    "jeeta_calls_next",
    "jeeta_calls_item_release",
    "jeeta_calls_worker_set",
    "jeeta_calls_workers_list",
    "jeeta_calls_line_get",
    "jeeta_calls_line_setup",
    "jeeta_calls_board",
    "jeeta_calls_measures",
    "jeeta_calls_inbound_set",
    "jeeta_calls_inbound_route",
    "jeeta_calls_inbound_list",
    "jeeta_calls_check",
    "jeeta_calls_place",
    "jeeta_calls_get",
    "jeeta_calls_list",
    "jeeta_calls_end",
    "jeeta_calls_listen",
    "jeeta_calls_say",
    "jeeta_calls_transfer",
    "jeeta_calls_consult",
    "jeeta_calls_join",
    "jeeta_calls_keys",
    "jeeta_calls_monitor",
    "jeeta_calls_whisper",
    "jeeta_calls_hold",
    "jeeta_calls_record",
    "jeeta_calls_csat",
    "jeeta_calls_transcript_set",
    "jeeta_calls_recording",
    "jeeta_calls_recording_delete",
    "jeeta_calls_review",
    "jeeta_devices_list",
    "jeeta_devices_observe",
    "jeeta_devices_act",
    "jeeta_devices_command_get",
    "jeeta_devices_commands",
    "jeeta_devices_chat_send",
    "jeeta_devices_pair_approve",
    "jeeta_prospects_playbook",
    "jeeta_prospects_check",
    "jeeta_prospects_create",
    "jeeta_prospects_update",
    "jeeta_prospects_list",
    "jeeta_prospects_get",
    "jeeta_prospects_score",
    "jeeta_prospects_decide",
    "jeeta_prospects_do_not_contact",
    "jeeta_prospects_dnc_lift",
    "jeeta_prospects_erase",
    "jeeta_prospects_settings_get",
    "jeeta_prospects_settings_set",
    "jeeta_prospects_promote",
    "jeeta_prospects_report",
    "jeeta_research_tasks_list",
    "jeeta_research_tasks_get",
    "jeeta_research_tasks_create",
    "jeeta_research_tasks_claim",
    "jeeta_research_tasks_close",
    "jeeta_design_list",
    "jeeta_design_get",
    "jeeta_design_version_save",
    "jeeta_design_recheck",
    "jeeta_design_file_upload",
    "jeeta_design_send",
    "jeeta_showcase_list",
    "jeeta_showcase_numbers",
    "jeeta_showcase_get",
    "jeeta_showcase_check",
    "jeeta_showcase_offer",
    "jeeta_showcase_withdraw",
    "jeeta_showcase_take",
    "jeeta_showcase_try",
    "jeeta_showcase_buy",
    "jeeta_showcase_refund",
    "jeeta_showcase_payout_set",
    "jeeta_showcase_quote_ask",
    "jeeta_showcase_quote_answer",
    "jeeta_showcase_quote_decide",
    "jeeta_showcase_quote_open",
    "jeeta_showcase_reviews",
    "jeeta_showcase_review",
    "jeeta_showcase_keep",
    "jeeta_showcase_check_seller",
    "jeeta_showcase_stop",
    "jeeta_sales_stages_get",
    "jeeta_sales_stages_set",
    "jeeta_sales_orders_list",
    "jeeta_sales_order_get",
    "jeeta_sales_order_open",
    "jeeta_sales_order_move",
    "jeeta_sales_order_pay",
    "jeeta_sales_order_heard",
    "jeeta_sales_order_cancel",
    "jeeta_sales_order_thanks",
    "jeeta_approvals_ask",
    "jeeta_approvals_answer",
    "jeeta_approvals_list",
    "jeeta_ideas_list",
    "jeeta_ideas_get",
    "jeeta_ideas_propose",
    "jeeta_ideas_decide",
    "jeeta_ideas_plan",
    "jeeta_ideas_start",
    "jeeta_ideas_hook_score",
    "jeeta_ideas_hooks",
    "jeeta_ideas_hook_rule_set",
    "jeeta_ideas_board",
    "jeeta_ideas_board_put",
    "jeeta_ideas_board_decide",
    "jeeta_results_goal_get",
    "jeeta_results_goal_set",
    "jeeta_results_pending",
    "jeeta_results_compare",
    "jeeta_results_insight_write",
    "jeeta_results_reviews",
    "jeeta_results_review_get",
    "jeeta_results_site",
    "jeeta_results_review_open",
    "jeeta_results_review_write",
    "jeeta_flow_graph",
    "jeeta_flow_records",
    "jeeta_flow_emit",
    "jeeta_flow_give",
    "jeeta_flow_ack",
    "jeeta_flow_runner_set",
    "jeeta_flow_wire",
    "jeeta_flow_port_set",
    "jeeta_flow_topic_save",
    "jeeta_flow_pieces",
    "jeeta_flow_live",
    "jeeta_flow_view_save",
    "jeeta_flow_service_save",
    "jeeta_flow_service_provide",
    "jeeta_flow_service_ask",
    "jeeta_flow_service_answer",
    "jeeta_flow_jobs",
    "jeeta_flow_job_cancel",
    "jeeta_flow_module_context",
    "jeeta_flow_source_call",
    "jeeta_distribution_get",
    "jeeta_distribution_rules_set",
    "jeeta_distribution_rep_set",
    "jeeta_distribution_assignments_list",
    "jeeta_distribution_backfill",
    "jeeta_outreach_templates_list",
    "jeeta_outreach_templates_save",
    "jeeta_outreach_templates_archive",
    "jeeta_outreach_campaigns_list",
    "jeeta_outreach_campaigns_get",
    "jeeta_outreach_campaigns_save",
    "jeeta_outreach_audience_preview",
    "jeeta_outreach_campaigns_launch",
    "jeeta_outreach_campaigns_approve",
    "jeeta_outreach_campaigns_control",
    "jeeta_outreach_enroll",
    "jeeta_outreach_enrollments_list",
    "jeeta_outreach_enrollments_stop",
    "jeeta_outreach_personalize",
    "jeeta_outreach_test_send",
    "jeeta_outreach_report",
    "jeeta_outreach_settings_get",
    "jeeta_outreach_settings_set",
    "jeeta_events_pending",
    "jeeta_events_ack",
    "jeeta_events_list",
    "jeeta_panel_steps",
    "jeeta_panel_read",
    "jeeta_panel_do",
];

#[test]
fn every_catalog_mcp_tool_is_registered_and_nothing_else() {
    // Every catalog tool is defined (M1b Task 8 defined the connection tools, Task 9 the hook
    // addresses and the inbound events).
    assert!(NOT_YET_DEFINED.is_empty());
    assert_eq!(TOOLS.len(), 441);
    let catalog: BTreeSet<&str> = CATALOG
        .iter()
        .filter_map(|uc| uc.mcp_tool)
        .filter(|tool| !NOT_YET_DEFINED.contains(tool))
        .collect();
    let registered: BTreeSet<&str> = registry().iter().map(|t| t.name).collect();
    assert_eq!(registered, catalog);
    assert_eq!(registered, TOOLS.iter().copied().collect());

    for spec in registry() {
        let uc = CATALOG
            .iter()
            .find(|uc| uc.mcp_tool == Some(spec.name))
            .unwrap();
        assert_eq!(spec.use_case, uc.id, "{}", spec.name);
        assert_eq!(spec.risk, uc.risk, "{}", spec.name);
        assert!(!uc.panel_only, "{}", spec.name);
    }
}

#[test]
fn registry_names_are_unique_and_prefixed() {
    let specs = registry();
    let names: BTreeSet<&str> = specs.iter().map(|t| t.name).collect();
    assert_eq!(names.len(), specs.len(), "duplicate tool names");
    for name in names {
        assert!(
            name.starts_with("jeeta_"),
            "{name} is jeeta_<domain>_<action>"
        );
        assert!(
            name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{name}"
        );
    }
}

#[test]
fn descriptions_end_with_the_catalog_risk() {
    assert_eq!(risk_tag(Risk::Read), " [risk: READ]");
    assert_eq!(risk_tag(Risk::Write), " [risk: WRITE]");
    assert_eq!(risk_tag(Risk::Spend), " [risk: SPEND]");
    assert_eq!(risk_tag(Risk::Destructive), " [risk: DESTRUCTIVE]");
    for spec in registry() {
        assert!(
            spec.description.ends_with(risk_tag(spec.risk)),
            "{}: {}",
            spec.name,
            spec.description
        );
        let text = spec.description.trim_end_matches(risk_tag(spec.risk));
        assert!(text.len() > 20 && text.is_ascii(), "{}", spec.name);
    }
}

#[test]
fn input_schemas_are_objects() {
    for spec in registry() {
        let schema: Value = spec.input_schema.clone().to_value();
        assert_eq!(schema["type"], "object", "{}", spec.name);
        // Self-contained: no references for a client to resolve.
        assert!(!schema.to_string().contains("$ref"), "{}", spec.name);
    }
    let invite = registry()
        .into_iter()
        .find(|t| t.name == "jeeta_team_invite")
        .unwrap();
    let schema = invite.input_schema.to_value();
    let required: BTreeSet<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(required, BTreeSet::from(["email", "role_key"]));
}

#[test]
fn registry_with_appends_extra_tools_and_refuses_a_taken_name() {
    let whoami = registry()
        .into_iter()
        .find(|t| t.name == "jeeta_agent_whoami")
        .unwrap();
    let extra = ToolSpec {
        name: "jeeta_demo_read",
        use_case: "demo.read",
        ..whoami.clone()
    };
    let all = registry_with(vec![extra]);
    assert_eq!(all.len(), TOOLS.len() + 1);
    assert_eq!(all.last().unwrap().name, "jeeta_demo_read");

    let taken = std::panic::catch_unwind(|| registry_with(vec![whoami]));
    assert!(taken.is_err(), "a duplicate tool name must be refused");
}

#[test]
fn strategy_tools_read_with_workspace_read_and_change_with_team_manage() {
    // Design 2026-11-19 §5.1: reading with workspace.read; the agents' side of the knowledge
    // base with a work permission (frame_apply with the one of each part, which its use case
    // checks). The consultation's writing tools are retired.
    for spec in registry()
        .iter()
        .filter(|s| s.use_case.starts_with("strategy."))
    {
        let expected: &[Permission] = match spec.name {
            "jeeta_strategy_get"
            | "jeeta_strategy_knowledge_get"
            | "jeeta_strategy_list_versions"
            | "jeeta_strategy_consultation" => &[Permission::WorkspaceRead],
            "jeeta_strategy_frame_apply" => &[
                Permission::ContentWork,
                Permission::ProspectsWork,
                Permission::AdsWork,
            ],
            "jeeta_strategy_note_claim"
            | "jeeta_strategy_note_file"
            | "jeeta_strategy_note_release"
            | "jeeta_strategy_proposal_create" => jt_app::usecases::knowledge::WORK_PERMISSIONS,
            other => panic!("{other} is not a strategy tool there is"),
        };
        assert_eq!(spec.permissions, expected, "{}", spec.name);
        // The consultation's tools say they go (§5.1), first.
        if matches!(
            spec.name,
            "jeeta_strategy_list_versions" | "jeeta_strategy_consultation"
        ) {
            assert!(
                spec.description.starts_with(
                    "Retired soon: the strategy is the knowledge base now; read \
                     jeeta_strategy_knowledge_get and apply with jeeta_strategy_frame_apply."
                ),
                "{}",
                spec.description
            );
        }
    }
    let get = registry()
        .into_iter()
        .find(|t| t.name == "jeeta_strategy_get")
        .unwrap();
    // The old entry point is the knowledge base's compatibility projection (design 2026-11-19
    // §5.4): it says where the owner's words are and sends agents to knowledge_get.
    assert!(
        get.description
            .contains("Read the knowledge base in the shape older routines read the strategy")
            && get
                .description
                .contains("Prefer jeeta_strategy_knowledge_get."),
        "{}",
        get.description
    );
    let read = registry()
        .into_iter()
        .find(|t| t.name == "jeeta_strategy_knowledge_get")
        .unwrap();
    assert_eq!(read.risk, Risk::Read);
    assert!(
        read.description
            .contains("read this at the start of every run"),
        "{}",
        read.description
    );
}

#[test]
fn capability_tools_need_the_permissions_their_use_cases_check() {
    let specs: Vec<ToolSpec> = registry()
        .into_iter()
        .filter(|s| s.use_case.starts_with("capability.") || s.use_case.starts_with("budget."))
        .collect();
    assert_eq!(specs.len(), 23);
    for spec in &specs {
        // Spend by module is read by whoever manages the budget or works in a module.
        if spec.name == "jeeta_budget_breakdown" {
            assert_eq!(
                spec.permissions,
                &[
                    Permission::BudgetManage,
                    Permission::AdsWork,
                    Permission::SocialWork,
                    Permission::ContentWork,
                    Permission::InboxWork,
                    Permission::CallsWork
                ]
            );
            continue;
        }
        let expected = match spec.name {
            // Reading, and what an agent reports about its own hands and spend: the use cases
            // decide per actor (a person verifies only with capabilities.manage).
            "jeeta_capability_list"
            | "jeeta_capability_get"
            | "jeeta_capability_verify"
            | "jeeta_capability_groups_list"
            | "jeeta_budget_items_list"
            | "jeeta_budget_spend_record"
            | "jeeta_budget_spend_list" => Permission::WorkspaceRead,
            "jeeta_budget_items_create"
            | "jeeta_budget_items_update"
            | "jeeta_budget_items_retire" => Permission::BudgetManage,
            _ => Permission::CapabilitiesManage,
        };
        assert_eq!(spec.permissions, &[expected], "{}", spec.name);
    }
    let destructive: BTreeSet<&str> = specs
        .iter()
        .filter(|s| s.risk == Risk::Destructive)
        .map(|s| s.name)
        .collect();
    assert_eq!(
        destructive,
        BTreeSet::from([
            "jeeta_capability_retire",
            "jeeta_capability_groups_delete",
            "jeeta_budget_items_retire",
        ])
    );

    let find = |name: &str| specs.iter().find(|s| s.name == name).unwrap();
    let declare = find("jeeta_capability_declare");
    for group in jt_capability::KindGroup::all() {
        assert!(
            declare.description.contains(group.key()),
            "the declare description names the kind group {}",
            group.key()
        );
    }
    assert!(
        declare
            .description
            .contains("key_detail only for third_party.other"),
        "{}",
        declare.description
    );
    let schema = declare.input_schema.clone().to_value();
    let kinds = schema["properties"]["kind_key"]["enum"].as_array().unwrap();
    assert_eq!(kinds.len(), jt_capability::KINDS.len());
    assert_eq!(required(&schema), BTreeSet::from(["kind_key", "name"]));

    let verify = find("jeeta_capability_verify");
    assert!(
        verify.description.contains(
            "for your own agent/device capabilities; connectors are verified by their probe"
        ),
        "{}",
        verify.description
    );
    let schema = verify.input_schema.clone().to_value();
    assert_eq!(
        required(&schema["properties"]["evidence"]),
        BTreeSet::from(["text"])
    );
    let retire = find("jeeta_capability_retire")
        .input_schema
        .clone()
        .to_value();
    assert_eq!(retire["properties"]["confirm"]["type"], "boolean");
    let create = find("jeeta_budget_items_create")
        .input_schema
        .clone()
        .to_value();
    assert_eq!(
        required(&create),
        BTreeSet::from(["name", "kind", "unit", "cap", "period"])
    );

    // The edits: only the id is required, every other field is optional, nothing else is
    // allowed; the kind and the unit of a budget item, and a capability's public fields, are not
    // fields of an edit.
    for (name, id, fields) in [
        (
            "jeeta_capability_update",
            "capability_id",
            &["name", "description", "external_id"][..],
        ),
        (
            "jeeta_budget_items_update",
            "budget_item_id",
            &["name", "cap", "period", "unit_cost_minor", "general"][..],
        ),
    ] {
        let schema = find(name).input_schema.clone().to_value();
        assert_eq!(required(&schema), BTreeSet::from([id]), "{name}");
        let keys: BTreeSet<&str> = schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut expected: BTreeSet<&str> = fields.iter().copied().collect();
        expected.insert(id);
        assert_eq!(keys, expected, "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
    }
    let update = find("jeeta_capability_update");
    assert!(
        update
            .description
            .contains("resets its verification and drops its stored credentials"),
        "{}",
        update.description
    );
    let retire = find("jeeta_budget_items_retire")
        .input_schema
        .clone()
        .to_value();
    assert_eq!(retire["properties"]["confirm"]["type"], "boolean");
    assert_eq!(required(&retire), BTreeSet::from(["budget_item_id"]));
}

/// Whether an object schema requires no property: no `required` list, or an empty one.
fn requires_nothing(schema: &Value) -> bool {
    schema
        .get("required")
        .is_none_or(|r| r.as_array().is_some_and(Vec::is_empty))
}

/// The `required` property names of an object schema.
#[test]
fn start_oauth_offers_every_kind_an_oauth_provider_serves() {
    let specs = registry();
    let start = specs
        .iter()
        .find(|s| s.name == "jeeta_connector_start_oauth")
        .unwrap();
    let schema = start.input_schema.clone().to_value();
    let kinds: BTreeSet<&str> = schema["properties"]["kind_key"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    let expected: BTreeSet<&str> = [
        jt_connector::Provider::Meta,
        jt_connector::Provider::X,
        jt_connector::Provider::Tiktok,
        jt_connector::Provider::Linkedin,
        jt_connector::Provider::Google,
    ]
    .iter()
    .flat_map(|p| p.kinds().iter().copied())
    .chain(["mailbox"])
    .collect();
    assert_eq!(kinds, expected);
    for kind in [
        "tiktok",
        "linkedin_member",
        "linkedin_page",
        "x",
        "instagram",
    ] {
        assert!(kinds.contains(kind), "{kind}");
        assert!(start.description.contains(kind), "{kind}");
    }
    assert!(!kinds.contains("sms_line"));
    // The sign-in variants: a number already in the WhatsApp Business app, and a mailbox
    // signed in with Google or Microsoft.
    assert_eq!(
        schema["properties"]["flow"]["enum"],
        serde_json::json!(["whatsapp_business_app", "google_mail", "microsoft_mail"])
    );
    for flow in ["whatsapp_business_app", "google_mail", "microsoft_mail"] {
        assert!(start.description.contains(flow), "{flow}");
    }
}

fn required(schema: &Value) -> BTreeSet<&str> {
    schema["required"]
        .as_array()
        .unwrap_or_else(|| panic!("no required list in {schema}"))
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect()
}

#[test]
fn work_tools_read_and_check_in_with_workspace_read_and_set_the_interval_with_team_manage() {
    let specs: Vec<ToolSpec> = registry()
        .into_iter()
        .filter(|s| s.use_case.starts_with("work."))
        .collect();
    let permissions: Vec<(&str, &[Permission], Risk)> = specs
        .iter()
        .map(|s| (s.name, s.permissions, s.risk))
        .collect();
    assert_eq!(
        permissions,
        [
            (
                "jeeta_work_pending",
                &[Permission::WorkspaceRead][..],
                Risk::Read
            ),
            (
                "jeeta_work_checkin",
                &[Permission::WorkspaceRead][..],
                Risk::Write
            ),
            (
                "jeeta_work_set_checkin_interval",
                &[Permission::TeamManage][..],
                Risk::Write
            ),
        ]
    );
    let find = |name: &str| specs.iter().find(|s| s.name == name).unwrap();
    // The check-in tells the agent that waking up is its own job (spec §4.2 rule 3).
    let checkin = find("jeeta_work_checkin");
    assert!(
        checkin.description.contains("on your own schedule"),
        "{}",
        checkin.description
    );
    let interval = find("jeeta_work_set_checkin_interval")
        .input_schema
        .clone()
        .to_value();
    assert_eq!(required(&interval), BTreeSet::from(["minutes"]));
    assert_eq!(interval["properties"]["minutes"]["minimum"], 15);
    assert_eq!(interval["properties"]["minutes"]["maximum"], 10_080);
}

#[test]
fn connector_tools_change_with_capabilities_manage_and_probe_and_read_with_workspace_read() {
    let specs: Vec<ToolSpec> = registry()
        .into_iter()
        .filter(|s| s.use_case.starts_with("connector."))
        .collect();
    let permissions: Vec<(&str, &[Permission], Risk)> = specs
        .iter()
        .map(|s| (s.name, s.permissions, s.risk))
        .collect();
    assert_eq!(
        permissions,
        [
            (
                "jeeta_connector_start_oauth",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta_connector_confirm_assets",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta_connector_set_credentials",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta_connector_probe",
                &[Permission::WorkspaceRead][..],
                Risk::Write
            ),
            (
                "jeeta_connector_health",
                &[Permission::WorkspaceRead][..],
                Risk::Read
            ),
            (
                "jeeta_connector_reconnect",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta_connector_hooks",
                &[Permission::CapabilitiesManage][..],
                Risk::Read
            ),
            (
                "jeeta_connector_set_pbx_policy",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta_connector_set_shop_order",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
        ]
    );
    // No tool completes an OAuth flow: only the owner's browser, on the panel, does.
    assert!(
        registry()
            .iter()
            .all(|s| s.use_case != "connector.complete_oauth")
    );
    let find = |name: &str| specs.iter().find(|s| s.name == name).unwrap();
    let start = find("jeeta_connector_start_oauth");
    assert!(
        start
            .description
            .contains("hand the authorize_url to the owner"),
        "{}",
        start.description
    );
    let schema = start.input_schema.clone().to_value();
    assert_eq!(required(&schema), BTreeSet::from(["kind_key"]));
    assert_eq!(schema["additionalProperties"], false);

    let confirm = find("jeeta_connector_confirm_assets")
        .input_schema
        .clone()
        .to_value();
    assert_eq!(
        required(&confirm),
        BTreeSet::from(["pending_id", "selected"])
    );

    // The credentials' shapes are named in the schema; X takes none.
    let set = find("jeeta_connector_set_credentials");
    let schema = set.input_schema.clone().to_value();
    assert_eq!(required(&schema), BTreeSet::from(["credential"]));
    assert_eq!(schema["additionalProperties"], false);
    let shapes: BTreeSet<&str> = schema["properties"]["credential"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["properties"]["kind"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(
        shapes,
        BTreeSet::from([
            "mailbox",
            "netgsm_sms",
            "netgsm_iys",
            "netgsm_pbx",
            "netsipp_pbx",
            "verimor_pbx",
            "meta_token",
            "mcp_bearer",
            "telegram_bot"
        ])
    );
    assert_eq!(
        schema["allOf"][0]["then"]["required"],
        serde_json::json!(["capability_id"])
    );
    for name in ["jeeta_connector_probe", "jeeta_connector_reconnect"] {
        let schema = find(name).input_schema.clone().to_value();
        assert_eq!(
            required(&schema),
            BTreeSet::from(["capability_id"]),
            "{name}"
        );
    }
    // The hook addresses take no argument and say the tokens are the workspace's.
    let hooks = find("jeeta_connector_hooks");
    let schema = hooks.input_schema.clone().to_value();
    assert!(requires_nothing(&schema), "{schema}");
    assert!(
        hooks.description.contains("NetGSM"),
        "{}",
        hooks.description
    );
}

#[test]
fn event_tools_read_with_workspace_read_and_acknowledge_with_capabilities_manage() {
    let specs: Vec<ToolSpec> = registry()
        .into_iter()
        .filter(|s| s.use_case.starts_with("events."))
        .collect();
    let permissions: Vec<(&str, &[Permission], Risk)> = specs
        .iter()
        .map(|s| (s.name, s.permissions, s.risk))
        .collect();
    assert_eq!(
        permissions,
        [
            (
                "jeeta_events_pending",
                &[Permission::WorkspaceRead][..],
                Risk::Read
            ),
            (
                "jeeta_events_ack",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta_events_list",
                &[Permission::WorkspaceRead][..],
                Risk::Read
            ),
        ]
    );
    let find = |name: &str| {
        specs
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .input_schema
            .clone()
            .to_value()
    };
    let properties = |schema: &Value| -> BTreeSet<String> {
        schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    };
    let pending = find("jeeta_events_pending");
    assert!(requires_nothing(&pending), "{pending}");
    assert_eq!(pending["additionalProperties"], false);
    assert_eq!(
        properties(&pending),
        ["after_at", "after_id", "limit"].map(String::from).into()
    );
    assert_eq!(pending["properties"]["limit"]["maximum"], 200);
    let list = find("jeeta_events_list");
    assert!(requires_nothing(&list), "{list}");
    assert_eq!(
        properties(&list),
        [
            "before_at",
            "before_id",
            "include_processed",
            "kind",
            "limit",
            "provider",
            "unprocessed"
        ]
        .map(String::from)
        .into()
    );
    let ack = find("jeeta_events_ack");
    assert_eq!(required(&ack), BTreeSet::from(["ids"]));
    assert_eq!(ack["properties"]["ids"]["minItems"], 1);
    assert_eq!(ack["properties"]["ids"]["maxItems"], 200);
}

/// Every advertised name is portable: `^[a-zA-Z0-9_]{1,48}$` (OpenAI's and Gemini's function
/// names, and the IDEs'), and the mapping from the older dotted spelling is one to one, so an
/// alias never reaches two tools.
#[test]
fn tool_names_are_portable_and_their_dotted_aliases_unique() {
    use jt_app::catalog::{by_mcp_tool, is_portable_tool_name, portable_tool_name};
    let specs = registry();
    let mut dotted = BTreeSet::new();
    for spec in &specs {
        assert!(is_portable_tool_name(spec.name), "{}", spec.name);
        assert!(
            (1..=48).contains(&spec.name.len())
                && spec
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "{}",
            spec.name
        );
        assert_eq!(portable_tool_name(spec.name), spec.name);
    }
    for uc in CATALOG {
        let Some(name) = uc.mcp_tool else { continue };
        // The dotted spelling is the catalog id behind `jeeta.`, as the names were before.
        let old = format!("jeeta.{}", uc.id);
        if portable_tool_name(&old) == name {
            assert!(dotted.insert(old.clone()), "{old}");
            assert_eq!(by_mcp_tool(&old).and_then(|u| u.mcp_tool), Some(name));
        }
        assert_eq!(by_mcp_tool(name).and_then(|u| u.mcp_tool), Some(name));
    }
    assert!(!dotted.is_empty());
    for name in ["jeeta.team.list", "jeeta.inbox.reply", "jeeta.agent.whoami"] {
        let portable = portable_tool_name(name);
        assert!(
            specs.iter().any(|s| s.name == portable),
            "{name} → {portable}"
        );
    }
    assert!(!is_portable_tool_name("jeeta.team.list"));
    assert!(!is_portable_tool_name(&"a".repeat(49)));
    assert!(!is_portable_tool_name(""));
}

/// What a description tells an agent to call is a tool that exists, by its portable name: no
/// description still names a dotted one.
#[test]
fn descriptions_name_tools_by_their_portable_names() {
    let specs = registry();
    let names: BTreeSet<&str> = specs.iter().map(|t| t.name).collect();
    for spec in &specs {
        assert!(
            !spec.description.contains("jeeta."),
            "{}: {}",
            spec.name,
            spec.description
        );
        for (at, _) in spec.description.match_indices("jeeta_") {
            let named: String = spec.description[at..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let named = named.trim_end_matches('_');
            // A family (`jeeta_inbox_*`) is named by its prefix.
            assert!(
                names.contains(named) || names.iter().any(|n| n.starts_with(named)),
                "{}: names {named}",
                spec.name
            );
        }
    }
}

//! Ratified M3 baseline plus the explicit M4 amendment, independent of the live catalog.
use std::collections::{BTreeMap, BTreeSet};

use jt_app::catalog::{CATALOG, StatusExemption};
use jt_archtest::workspace_dir;
use serde_json::{Value, json};
use syn::visit::Visit;

const ADDED: [&str; 11] = [
    "billing.status",
    "billing.report_payment",
    "billing.activate",
    "platform.payments.list",
    "platform.billing.confirm",
    "platform.billing.reissue",
    "platform.billing.revoke_activation",
    "platform.workspaces.suspend",
    "platform.workspaces.resume",
    "ops.health",
    "platform.operators.reset_password",
];

/// Rows added after the M4 amendment, each with its MCP tool (cleanup-and-voice plan; the
/// device bridge's agent tools, D1-T6; the comment rows, F7; the prospect
/// pool, leads L1-T6; the playbook and the research tasks, leads L2; promotion, distribution and
/// the recipient kind, leads L3; the materials library's twins; olay-driven publishing's; the
/// pool's report, leads L4-T6; outreach, leads L4-T7).
const POST_M4_ADDED: [(&str, &str); 328] = [
    ("panel.steps", "jeeta_panel_steps"),
    ("panel.read", "jeeta_panel_read"),
    ("panel.do", "jeeta_panel_do"),
    ("api_keys.set_scopes", "jeeta_api_keys_set_scopes"),
    ("workspace.setup", "jeeta_workspace_setup"),
    ("workspace.request_open", "jeeta_workspace_request_open"),
    ("code.list", "jeeta_code_list"),
    ("code.state", "jeeta_code_state"),
    ("code.guide", "jeeta_code_guide"),
    ("code.records", "jeeta_code_records"),
    ("code.read", "jeeta_code_read"),
    ("code.propose", "jeeta_code_propose"),
    ("code.take_back", "jeeta_code_take_back"),
    ("code.decide", "jeeta_code_decide"),
    ("code.undo", "jeeta_code_undo"),
    ("code.screen", "jeeta_code_screen"),
    ("code.run", "jeeta_code_run"),
    ("modules.list", "jeeta_modules_list"),
    ("modules.guide", "jeeta_modules_guide"),
    ("modules.quality", "jeeta_modules_quality"),
    ("modules.install", "jeeta_modules_install"),
    ("modules.update", "jeeta_modules_update"),
    ("modules.pin", "jeeta_modules_pin"),
    ("modules.remove", "jeeta_modules_remove"),
    ("modules.copy_save", "jeeta_modules_copy_save"),
    ("modules.copy_remove", "jeeta_modules_copy_remove"),
    ("modules.copies", "jeeta_modules_copies"),
    ("modules.copy_restore", "jeeta_modules_copy_restore"),
    ("modules.copy_do", "jeeta_modules_copy_do"),
    ("modules.fields", "jeeta_modules_fields"),
    ("modules.fields_save", "jeeta_modules_fields_save"),
    (
        "modules.field_values_save",
        "jeeta_modules_field_values_save",
    ),
    ("modules.versions", "jeeta_modules_versions"),
    ("modules.snapshots", "jeeta_modules_snapshots"),
    ("modules.snapshot_take", "jeeta_modules_snapshot_take"),
    ("modules.snapshot_check", "jeeta_modules_snapshot_check"),
    ("studio.project_list", "jeeta_studio_project_list"),
    ("studio.project_create", "jeeta_studio_project_create"),
    ("studio.project_get", "jeeta_studio_project_get"),
    ("studio.project_update", "jeeta_studio_project_update"),
    ("studio.project_materials", "jeeta_studio_project_materials"),
    ("studio.project_request", "jeeta_studio_project_request"),
    (
        "studio.project_request_update",
        "jeeta_studio_project_request_update",
    ),
    (
        "studio.project_publication",
        "jeeta_studio_project_publication",
    ),
    ("studio.project_schedule", "jeeta_studio_project_schedule"),
    ("connector.set_pbx_policy", "jeeta_connector_set_pbx_policy"),
    ("connector.set_shop_order", "jeeta_connector_set_shop_order"),
    ("calls.policy_get", "jeeta_calls_policy_get"),
    ("calls.policy_set", "jeeta_calls_policy_set"),
    ("calls.outcomes_set", "jeeta_calls_outcomes_set"),
    ("calls.scenario_set", "jeeta_calls_scenario_set"),
    ("calls.scorecard_set", "jeeta_calls_scorecard_set"),
    ("calls.queue_set", "jeeta_calls_queue_set"),
    ("calls.queue_add", "jeeta_calls_queue_add"),
    ("calls.queue_items", "jeeta_calls_queue_items"),
    ("calls.next", "jeeta_calls_next"),
    ("calls.item_release", "jeeta_calls_item_release"),
    ("calls.worker_set", "jeeta_calls_worker_set"),
    ("calls.workers_list", "jeeta_calls_workers_list"),
    ("calls.line_get", "jeeta_calls_line_get"),
    ("calls.line_setup", "jeeta_calls_line_setup"),
    ("calls.board", "jeeta_calls_board"),
    ("calls.measures", "jeeta_calls_measures"),
    ("calls.inbound_set", "jeeta_calls_inbound_set"),
    ("calls.inbound_route", "jeeta_calls_inbound_route"),
    ("calls.inbound_list", "jeeta_calls_inbound_list"),
    ("calls.check", "jeeta_calls_check"),
    ("calls.place", "jeeta_calls_place"),
    ("calls.get", "jeeta_calls_get"),
    ("calls.list", "jeeta_calls_list"),
    ("calls.end", "jeeta_calls_end"),
    ("calls.listen", "jeeta_calls_listen"),
    ("calls.say", "jeeta_calls_say"),
    ("calls.transfer", "jeeta_calls_transfer"),
    ("calls.consult", "jeeta_calls_consult"),
    ("calls.join", "jeeta_calls_join"),
    ("calls.keys", "jeeta_calls_keys"),
    ("calls.monitor", "jeeta_calls_monitor"),
    ("calls.whisper", "jeeta_calls_whisper"),
    ("calls.hold", "jeeta_calls_hold"),
    ("calls.record", "jeeta_calls_record"),
    ("calls.csat", "jeeta_calls_csat"),
    ("calls.transcript_set", "jeeta_calls_transcript_set"),
    ("calls.recording", "jeeta_calls_recording"),
    ("calls.recording_delete", "jeeta_calls_recording_delete"),
    ("calls.review", "jeeta_calls_review"),
    ("devices.list", "jeeta_devices_list"),
    ("devices.observe", "jeeta_devices_observe"),
    ("devices.act", "jeeta_devices_act"),
    ("devices.command_get", "jeeta_devices_command_get"),
    ("devices.commands", "jeeta_devices_commands"),
    ("devices.chat_send", "jeeta_devices_chat_send"),
    ("devices.pair_approve", "jeeta_devices_pair_approve"),
    ("prospects.playbook", "jeeta_prospects_playbook"),
    ("prospects.check", "jeeta_prospects_check"),
    ("prospects.create", "jeeta_prospects_create"),
    ("prospects.update", "jeeta_prospects_update"),
    ("prospects.list", "jeeta_prospects_list"),
    ("prospects.get", "jeeta_prospects_get"),
    ("prospects.score", "jeeta_prospects_score"),
    ("prospects.decide", "jeeta_prospects_decide"),
    ("prospects.do_not_contact", "jeeta_prospects_do_not_contact"),
    ("prospects.dnc_lift", "jeeta_prospects_dnc_lift"),
    ("prospects.erase", "jeeta_prospects_erase"),
    ("prospects.settings_get", "jeeta_prospects_settings_get"),
    ("prospects.settings_set", "jeeta_prospects_settings_set"),
    ("research.tasks_list", "jeeta_research_tasks_list"),
    ("research.tasks_get", "jeeta_research_tasks_get"),
    ("research.tasks_create", "jeeta_research_tasks_create"),
    ("research.tasks_claim", "jeeta_research_tasks_claim"),
    ("research.tasks_close", "jeeta_research_tasks_close"),
    ("design.list", "jeeta_design_list"),
    ("design.get", "jeeta_design_get"),
    ("design.version_save", "jeeta_design_version_save"),
    ("design.recheck", "jeeta_design_recheck"),
    ("design.file_upload", "jeeta_design_file_upload"),
    ("design.send", "jeeta_design_send"),
    ("showcase.list", "jeeta_showcase_list"),
    ("showcase.numbers", "jeeta_showcase_numbers"),
    ("showcase.get", "jeeta_showcase_get"),
    ("showcase.check", "jeeta_showcase_check"),
    ("showcase.offer", "jeeta_showcase_offer"),
    ("showcase.withdraw", "jeeta_showcase_withdraw"),
    ("showcase.take", "jeeta_showcase_take"),
    ("showcase.try", "jeeta_showcase_try"),
    ("showcase.buy", "jeeta_showcase_buy"),
    ("showcase.refund", "jeeta_showcase_refund"),
    ("showcase.payout_set", "jeeta_showcase_payout_set"),
    ("showcase.quote_ask", "jeeta_showcase_quote_ask"),
    ("showcase.quote_answer", "jeeta_showcase_quote_answer"),
    ("showcase.quote_decide", "jeeta_showcase_quote_decide"),
    ("showcase.quote_open", "jeeta_showcase_quote_open"),
    ("showcase.reviews", "jeeta_showcase_reviews"),
    ("showcase.review", "jeeta_showcase_review"),
    ("showcase.keep", "jeeta_showcase_keep"),
    ("showcase.check_seller", "jeeta_showcase_check_seller"),
    ("showcase.stop", "jeeta_showcase_stop"),
    ("sales.stages_get", "jeeta_sales_stages_get"),
    ("sales.stages_set", "jeeta_sales_stages_set"),
    ("sales.orders_list", "jeeta_sales_orders_list"),
    ("sales.order_get", "jeeta_sales_order_get"),
    ("sales.order_open", "jeeta_sales_order_open"),
    ("sales.order_move", "jeeta_sales_order_move"),
    ("sales.order_pay", "jeeta_sales_order_pay"),
    ("sales.order_heard", "jeeta_sales_order_heard"),
    ("sales.order_thanks", "jeeta_sales_order_thanks"),
    ("sales.order_cancel", "jeeta_sales_order_cancel"),
    ("approvals.ask", "jeeta_approvals_ask"),
    ("approvals.answer", "jeeta_approvals_answer"),
    ("approvals.list", "jeeta_approvals_list"),
    ("ideas.list", "jeeta_ideas_list"),
    ("ideas.get", "jeeta_ideas_get"),
    ("ideas.propose", "jeeta_ideas_propose"),
    ("ideas.decide", "jeeta_ideas_decide"),
    ("ideas.start", "jeeta_ideas_start"),
    ("ideas.plan", "jeeta_ideas_plan"),
    ("ideas.hook_score", "jeeta_ideas_hook_score"),
    ("ideas.hooks", "jeeta_ideas_hooks"),
    ("ideas.hook_rule_set", "jeeta_ideas_hook_rule_set"),
    ("ideas.board", "jeeta_ideas_board"),
    ("ideas.board_put", "jeeta_ideas_board_put"),
    ("ideas.board_decide", "jeeta_ideas_board_decide"),
    ("results.goal_get", "jeeta_results_goal_get"),
    ("results.goal_set", "jeeta_results_goal_set"),
    ("results.pending", "jeeta_results_pending"),
    ("results.compare", "jeeta_results_compare"),
    ("results.insight_write", "jeeta_results_insight_write"),
    ("results.review_open", "jeeta_results_review_open"),
    ("results.review_write", "jeeta_results_review_write"),
    ("results.reviews", "jeeta_results_reviews"),
    ("results.review_get", "jeeta_results_review_get"),
    ("results.site", "jeeta_results_site"),
    ("flow.graph", "jeeta_flow_graph"),
    ("flow.records", "jeeta_flow_records"),
    ("flow.emit", "jeeta_flow_emit"),
    ("flow.give", "jeeta_flow_give"),
    ("social.time_check", "jeeta_social_time_check"),
    ("social.post_plan", "jeeta_social_post_plan"),
    ("flow.ack", "jeeta_flow_ack"),
    ("flow.runner_set", "jeeta_flow_runner_set"),
    ("flow.wire", "jeeta_flow_wire"),
    ("flow.port_set", "jeeta_flow_port_set"),
    ("flow.topic_save", "jeeta_flow_topic_save"),
    ("flow.pieces", "jeeta_flow_pieces"),
    ("flow.live", "jeeta_flow_live"),
    ("flow.view_save", "jeeta_flow_view_save"),
    ("flow.service_save", "jeeta_flow_service_save"),
    ("flow.service_provide", "jeeta_flow_service_provide"),
    ("flow.service_ask", "jeeta_flow_service_ask"),
    ("flow.service_answer", "jeeta_flow_service_answer"),
    ("flow.jobs", "jeeta_flow_jobs"),
    ("flow.job_cancel", "jeeta_flow_job_cancel"),
    ("flow.module_context", "jeeta_flow_module_context"),
    ("flow.source_call", "jeeta_flow_source_call"),
    ("agents.seat", "jeeta_agent_seat"),
    ("prospects.promote", "jeeta_prospects_promote"),
    ("distribution.get", "jeeta_distribution_get"),
    ("distribution.rules_set", "jeeta_distribution_rules_set"),
    ("distribution.rep_set", "jeeta_distribution_rep_set"),
    (
        "distribution.assignments_list",
        "jeeta_distribution_assignments_list",
    ),
    ("distribution.backfill", "jeeta_distribution_backfill"),
    ("inbox.people.set_kind", "jeeta_inbox_people_set_kind"),
    ("inbox.public.hide", "jeeta_inbox_public_hide"),
    ("inbox.public.delete", "jeeta_inbox_public_delete"),
    (
        "inbox.public.mark_handled",
        "jeeta_inbox_public_mark_handled",
    ),
    ("inbox.public.approve", "jeeta_inbox_public_approve"),
    ("inbox.public.discard", "jeeta_inbox_public_discard"),
    // The Growth Studio materials library (spec 2026-11-03 §5.2).
    ("studio.olays_list", "jeeta_studio_olays_list"),
    ("studio.olay_get", "jeeta_studio_olay_get"),
    ("studio.olay_create", "jeeta_studio_olay_create"),
    ("studio.olay_update", "jeeta_studio_olay_update"),
    ("studio.materials_list", "jeeta_studio_materials_list"),
    ("studio.material_get", "jeeta_studio_material_get"),
    (
        "studio.material_intelligence_list",
        "jeeta_studio_material_intelligence_list",
    ),
    (
        "studio.material_production_list",
        "jeeta_studio_material_production_list",
    ),
    (
        "studio.material_production_claim",
        "jeeta_studio_material_production_claim",
    ),
    ("studio.post_templates", "jeeta_studio_post_templates"),
    ("studio.post_render", "jeeta_studio_post_render"),
    ("studio.brand_get", "jeeta_studio_brand_get"),
    ("studio.brand_set", "jeeta_studio_brand_set"),
    // An agent's single-use link for a library file (`PUT /mcp/upload/<token>`).
    ("studio.file_upload_link", "jeeta_studio_file_upload_link"),
    (
        "studio.material_production_complete",
        "jeeta_studio_material_production_complete",
    ),
    (
        "studio.material_production_fail",
        "jeeta_studio_material_production_fail",
    ),
    (
        "studio.material_intelligence_get",
        "jeeta_studio_material_intelligence_get",
    ),
    ("studio.material_preview", "jeeta_studio_material_preview"),
    (
        "studio.material_analysis_retry",
        "jeeta_studio_material_analysis_retry",
    ),
    (
        "studio.material_analysis_claim",
        "jeeta_studio_material_analysis_claim",
    ),
    (
        "studio.material_analysis_complete",
        "jeeta_studio_material_analysis_complete",
    ),
    (
        "studio.material_analysis_fail",
        "jeeta_studio_material_analysis_fail",
    ),
    ("studio.material_add", "jeeta_studio_material_add"),
    ("studio.material_tag", "jeeta_studio_material_tag"),
    ("studio.material_rights", "jeeta_studio_material_rights"),
    ("studio.slot_materials", "jeeta_studio_slot_materials"),
    ("studio.calendar_list", "jeeta_studio_calendar_list"),
    ("studio.shoot_list", "jeeta_studio_shoot_list"),
    ("studio.shoot_request", "jeeta_studio_shoot_request"),
    ("studio.shoot_resolve", "jeeta_studio_shoot_resolve"),
    ("studio.shoot_plan", "jeeta_studio_shoot_plan"),
    // Olay-driven publishing (spec 2026-11-03 §14.3).
    ("studio.post_requests", "jeeta_studio_post_requests"),
    ("studio.posts_propose", "jeeta_studio_posts_propose"),
    ("studio.posts_list", "jeeta_studio_posts_list"),
    ("studio.weekly_summary", "jeeta_studio_weekly_summary"),
    // The pool's report (leads L4-T6).
    ("prospects.report", "jeeta_prospects_report"),
    // Email outreach (leads L4-T7).
    ("outreach.templates_list", "jeeta_outreach_templates_list"),
    ("outreach.templates_save", "jeeta_outreach_templates_save"),
    (
        "outreach.templates_archive",
        "jeeta_outreach_templates_archive",
    ),
    ("outreach.campaigns_list", "jeeta_outreach_campaigns_list"),
    ("outreach.campaigns_get", "jeeta_outreach_campaigns_get"),
    ("outreach.campaigns_save", "jeeta_outreach_campaigns_save"),
    (
        "outreach.audience_preview",
        "jeeta_outreach_audience_preview",
    ),
    (
        "outreach.campaigns_launch",
        "jeeta_outreach_campaigns_launch",
    ),
    (
        "outreach.campaigns_approve",
        "jeeta_outreach_campaigns_approve",
    ),
    (
        "outreach.campaigns_control",
        "jeeta_outreach_campaigns_control",
    ),
    ("outreach.enroll", "jeeta_outreach_enroll"),
    (
        "outreach.enrollments_list",
        "jeeta_outreach_enrollments_list",
    ),
    (
        "outreach.enrollments_stop",
        "jeeta_outreach_enrollments_stop",
    ),
    ("outreach.personalize", "jeeta_outreach_personalize"),
    ("outreach.test_send", "jeeta_outreach_test_send"),
    ("outreach.report", "jeeta_outreach_report"),
    ("outreach.settings_get", "jeeta_outreach_settings_get"),
    ("outreach.settings_set", "jeeta_outreach_settings_set"),
    // The email facts from the inbox side (owner report 2026-11-21).
    ("inbox.email_settings_get", "jeeta_inbox_email_settings_get"),
    ("inbox.email_settings_set", "jeeta_inbox_email_settings_set"),
    // Content creation (design 2026-11-10 §6): an agent's hold on a production area and its
    // checked delivery.
    ("content.area_claim", "jeeta_content_area_claim"),
    ("content.area_progress", "jeeta_content_area_progress"),
    ("content.area_release", "jeeta_content_area_release"),
    ("content.area_deliver", "jeeta_content_area_deliver"),
    // The content studio's agent surface (design 2026-11-29 §10.1).
    ("content.studio_get", "jeeta_content_studio_get"),
    ("content.edit_plan", "jeeta_content_edit_plan"),
    ("content.edit_command", "jeeta_content_edit_command"),
    ("content.render_add", "jeeta_content_render_add"),
    ("content.run_record", "jeeta_content_run_record"),
    ("content.models_declare", "jeeta_content_models_declare"),
    ("content.models_list", "jeeta_content_models_list"),
    // One module with the olay at its root (design 2026-11-18 §5): an olay as the page reads it.
    ("content.olay_view", "jeeta_content_olay_view"),
    // Social media management (design 2026-11-10 §7): a finished version gets its time.
    ("social.version_schedule", "jeeta_social_version_schedule"),
    ("social.versions_waiting", "jeeta_social_versions_waiting"),
    ("social.accounts_list", "jeeta_social_accounts_list"),
    ("social.account_get", "jeeta_social_account_get"),
    // Bütçe (design 2026-11-10 §9): spend by module, and what is stopped.
    ("budget.breakdown", "jeeta_budget_breakdown"),
    // Reklam yönetimi (design 2026-11-10 §8): the agent's side of an ad campaign.
    ("ads.campaigns_list", "jeeta_ads_campaigns_list"),
    ("ads.campaign_get", "jeeta_ads_campaign_get"),
    ("ads.campaign_propose", "jeeta_ads_campaign_propose"),
    ("ads.campaign_claim", "jeeta_ads_campaign_claim"),
    ("ads.campaign_release", "jeeta_ads_campaign_release"),
    ("ads.plan_submit", "jeeta_ads_plan_submit"),
    ("ads.campaign_move", "jeeta_ads_campaign_move"),
    ("ads.campaign_pause", "jeeta_ads_campaign_pause"),
    ("ads.ad_preview", "jeeta_ads_ad_preview"),
    ("ads.breakdown", "jeeta_ads_breakdown"),
    ("ads.placement_check", "jeeta_ads_placement_check"),
    (
        "ads.placement_controls_get",
        "jeeta_ads_placement_controls_get",
    ),
    (
        "ads.placement_controls_set",
        "jeeta_ads_placement_controls_set",
    ),
    ("ads.audiences_list", "jeeta_ads_audiences_list"),
    ("ads.audience_create", "jeeta_ads_audience_create"),
    ("ads.book_get", "jeeta_ads_book_get"),
    ("ads.invoice_save", "jeeta_ads_invoice_save"),
    ("ads.signals_check", "jeeta_ads_signals_check"),
    ("ads.test_set", "jeeta_ads_test_set"),
    ("ads.test_read", "jeeta_ads_test_read"),
    ("ads.test_close", "jeeta_ads_test_close"),
    ("inbox.comment_rules.list", "jeeta_inbox_comment_rules_list"),
    ("inbox.comment_rules.set", "jeeta_inbox_comment_rules_set"),
    ("inbox.comment_rules.due", "jeeta_inbox_comment_rules_due"),
    (
        "inbox.whatsapp_templates.list",
        "jeeta_inbox_whatsapp_templates_list",
    ),
    (
        "inbox.whatsapp_templates.create",
        "jeeta_inbox_whatsapp_templates_create",
    ),
    (
        "inbox.whatsapp_templates.delete",
        "jeeta_inbox_whatsapp_templates_delete",
    ),
    ("inbox.public.label", "jeeta_inbox_public_label"),
    ("inbox.community.get", "jeeta_inbox_community_get"),
    ("inbox.community.set", "jeeta_inbox_community_set"),
    ("inbox.community.open", "jeeta_inbox_community_open"),
    ("inbox.community.update", "jeeta_inbox_community_update"),
    ("inbox.community.report", "jeeta_inbox_community_report"),
    ("inbox.community.check", "jeeta_inbox_community_check"),
    ("inbox.ad_share.record", "jeeta_inbox_ad_share_record"),
    // The knowledge base's read (design 2026-11-19 §4.11.1).
    ("strategy.knowledge_get", "jeeta_strategy_knowledge_get"),
    // The agents' side of the knowledge base (design 2026-11-19 §5.1).
    ("strategy.frame_apply", "jeeta_strategy_frame_apply"),
    ("strategy.note_claim", "jeeta_strategy_note_claim"),
    ("strategy.note_file", "jeeta_strategy_note_file"),
    ("strategy.note_release", "jeeta_strategy_note_release"),
    ("strategy.proposal_create", "jeeta_strategy_proposal_create"),
    // An agent's second look at a scheduled post.
    ("social.post_check", "jeeta_social_post_check"),
    // A connected account's own posts, for the brand scan (docs/operations/brand-scan.md).
    ("social.own_posts", "jeeta_social_own_posts"),
    ("social.own_post_image", "jeeta_social_own_post_image"),
    ("social.own_post", "jeeta_social_own_post"),
    ("social.audience", "jeeta_social_audience"),
    // A message's file, opened under the conversation's permission (inbox chat media).
    ("inbox.message_media", "jeeta_inbox_message_media"),
    ("inbox.message_original", "jeeta_inbox_message_original"),
];

/// Panel-only rows added after the M4 amendment: the TikTok posting screen, which only a human
/// passes (TikTok's Content Sharing Guidelines), so no MCP tool, and its published post's
/// counters; and the voice and device bridges' own surfaces, each served to its bridge's key,
/// never as an MCP tool; and the materials library's human decisions (spec 2026-11-03 D4),
/// releasing a slot's caption findings among them (§7), and the posting policy (§14.3); and a
/// person's two decisions about a production area (design 2026-11-10 B7, B9): "Olmamış", and
/// accepting a delivery the text check alone holds.
/// Rows of the ratified baseline removed after M4: commissions left the product on 2026-11-10,
/// and the lane-level approval with the split of Growth Studio the same day.
const POST_M4_REMOVED: [(&str, &str); 12] = [
    ("inbox.commissions.list", "jeeta_inbox_commissions_list"),
    (
        "inbox.commissions.approve",
        "jeeta_inbox_commissions_approve",
    ),
    ("inbox.commissions.pay", "jeeta_inbox_commissions_pay"),
    (
        "inbox.commission_rates.set",
        "jeeta_inbox_commission_rates_set",
    ),
    // The lane's approval switch (design 2026-11-10 S18, B35): each connection's own flag stays.
    ("studio.policy_set", "jeeta_studio_policy_set"),
    // The old strategy consultation's writes (2026-12-18): the knowledge base replaced them.
    (
        "strategy.start_consultation",
        "jeeta_strategy_start_consultation",
    ),
    ("strategy.record", "jeeta_strategy_record"),
    ("strategy.write_section", "jeeta_strategy_write_section"),
    ("strategy.set_hypotheses", "jeeta_strategy_set_hypotheses"),
    ("strategy.submit", "jeeta_strategy_submit"),
    ("strategy.approve", "jeeta_strategy_approve"),
    ("strategy.archive", "jeeta_strategy_archive"),
];

const POST_M4_PANEL_ONLY: [&str; 121] = [
    // Putting a module back writes over its records: a person's own answer, asked of them over MCP
    // (`panel_steps`), and a module's records page by page, one by one for a person's download.
    "modules.put_back",
    // Which version a module is at changes what it does: a person's own answer too.
    "modules.version_set",
    "modules.version_hold",
    "modules.records_read",
    // The tax on the ad platforms' bills is the business's own to say.
    "ads.tax_set",
    // Which sign-ins the connect page may offer: an agent learns it from connector.start_oauth.
    "connector.sign_ins",
    // A person's choice to open a module without its first steps.
    "modules.guide_close",
    // The caller's own phone rings, and only the person holding it says whether it did.
    "calls.line_test",
    "calls.line_confirm",
    // Saying yes or no to a call that waits for a person: the approval is a human's, never an agent's.
    "calls.approve",
    // The map's own layout, kept per workspace (owner 2026-12-11).
    "flow.canvas_set",
    // A module's seat on its own screen: an agent reads the same from jeeta_agent_seat.
    "flow.module_seat",
    // Self-service password recovery: asked for before anyone is signed in, never an agent's.
    "auth.forgot_password",
    "auth.reset_password",
    // Verifying a new account's email: asked for before anyone is signed in, never an agent's.
    "auth.verify_email",
    "auth.resend_verification",
    // A design file's bytes, for the page's 3D view and its downloads: an agent has them already.
    "design.file",
    // The MCP endpoint's OAuth consent page (`usecases::mcp_oauth`): a person's, never an agent's.
    "auth.oauth_request",
    "auth.oauth_decide",
    // The first-message draft (owner request 2026-11-21).
    "prospects.message_draft",
    // A person's streamed upload (design 2026-11-29 §5.6.5).
    "studio.file_stream",
    "studio.file_stream_abort",
    // The shoot page's link is an owner's to give away; the page is for whoever holds it.
    "studio.shoot_link_get",
    "studio.shoot_link_open",
    "studio.shoot_link_close",
    "shoot.page",
    "shoot.file",
    "shoot.file_abort",
    "shoot.send",
    // A report is its readers' to answer and to pass on; its page is for whoever holds the link.
    "results.review_answer",
    "results.report_link",
    "report.page",
    // A person's own workspaces side by side: an agent is of one workspace.
    "workspace.customers",
    "studio.project_production",
    "studio.tiktok_posting",
    "studio.tiktok_post",
    "studio.tiktok_metrics",
    "calls.bridge.register",
    "calls.bridge.commands",
    "calls.bridge.events",
    "calls.bridge.recording",
    "devices.bridge.register",
    "devices.bridge.commands",
    "devices.bridge.results",
    "devices.bridge.files",
    "devices.pair.start",
    "devices.pair.status",
    "studio.olay_confirm",
    "studio.material_permission",
    "studio.material_free",
    "studio.material_bind",
    "studio.material_delete",
    "studio.calendar_set",
    "studio.material_policy_set",
    "studio.material_check_release",
    "studio.posting_policy_set",
    "studio.material_intelligence_update",
    "studio.material_production_request",
    "content.area_redo",
    "content.delivery_accept",
    // The content page's tree, analysis queue and production line (design 2026-11-18 §5).
    "content.tree",
    "content.analysis_queue",
    "content.areas",
    "social.account_pause",
    // The plan page's link is an owner's to give away; the page is for whoever holds it.
    "social.plan_link_get",
    "social.plan_link_open",
    "social.plan_link_close",
    "plan.page",
    "plan.post",
    "plan.approve",
    "plan.change",
    // A second step at sign-in is the person's own; how a business is started, kept in order and
    // handed over is its managers', and the welcome form is for whoever holds its link.
    "auth.two_step",
    "auth.two_step_start",
    "auth.two_step_confirm",
    "auth.two_step_off",
    "workspace.setup_save",
    "workspace.request_close",
    "workspace.forget_idle",
    "workspace.handover",
    "workspace.handover_file",
    "workspace.intake",
    "workspace.intake_send",
    "budget.stop",
    "ads.campaign_open",
    "ads.campaign_update",
    "ads.campaign_approve",
    "ads.campaign_decline",
    "ads.campaign_resume",
    "ads.campaign_end",
    // An agent's wake address is a person's alone (`usecases::wake`).
    "agents.wakes",
    "agents.wake_set",
    "agents.wake_remove",
    "agents.wake_now",
    // The owner's knowledge base page (design 2026-11-19 §4.4-§4.9): a person's writes.
    "strategy.card_create",
    "strategy.card_update",
    "strategy.card_archive",
    "strategy.card_check",
    "strategy.card_history",
    "strategy.rules_save",
    "strategy.goals_save",
    "strategy.post_approval_set",
    "strategy.note_add",
    "strategy.note_withdraw",
    "strategy.proposal_accept",
    "strategy.proposal_skip",
    // Paylaşımlar (design 2026-11-19 §3.1): the page's read and a person's writes.
    "content.posts",
    "content.post_get",
    "content.post_request",
    // A person's own content, finished by them; an agent delivers through a claimed area.
    "content.own_make",
    "content.files_add",
    "content.special_day_skip",
    "content.version_cancel",
    "content.post_dismiss",
    // The content studio's person side (design 2026-11-29 §10.1, PR 4).
    "content.studio_graph",
    "content.studio_node",
    "content.studio_set",
    "content.step_edit",
    "content.step_approve",
    "content.models_default_set",
    // A story read for one person's look, never kept and never an agent's
    // (`usecases::inbox::story`).
    "inbox.message_story",
    // The platforms the panel's inbox is browsed by; an agent names one to
    // `jeeta_inbox_conversations_list` (`usecases::inbox::platforms`).
    "inbox.platforms",
];

fn baseline(key: &str) -> BTreeSet<String> {
    let baseline: Value = serde_json::from_str(include_str!("fixtures/m3_surface.json")).unwrap();
    baseline[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().into())
        .collect()
}

#[derive(Default)]
struct Routes(BTreeMap<String, (String, String, syn::Path)>);
fn literal(expr: &syn::Expr) -> String {
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(s),
        ..
    }) = expr
    else {
        panic!("route argument must be literal")
    };
    s.value()
}
impl<'ast> Visit<'ast> for Routes {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("vec") {
            use syn::parse::Parser;
            let entries =
                syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                    .parse2(mac.tokens.clone())
                    .unwrap();
            for expr in &entries {
                self.visit_expr(expr);
            }
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = &*call.func
            && p.path.is_ident("api_route")
        {
            let args: Vec<_> = call.args.iter().collect();
            let syn::Expr::Path(handler) = args[3] else {
                panic!("named handler")
            };
            assert!(
                self.0
                    .insert(
                        literal(args[2]),
                        (
                            literal(args[0]),
                            format!("/api{}", literal(args[1])),
                            handler.path.clone()
                        )
                    )
                    .is_none()
            );
        }
        syn::visit::visit_expr_call(self, call);
    }
}
fn source(path: &str) -> syn::File {
    syn::parse_file(&std::fs::read_to_string(workspace_dir().join(path)).unwrap()).unwrap()
}

#[derive(Default)]
struct Calls(BTreeSet<String>);
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func {
            self.0.insert(
                path.path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::"),
            );
        }
        syn::visit::visit_expr_call(self, call);
    }
}

fn handler_calls(file: &syn::File, name: &str) -> BTreeSet<String> {
    let function = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Fn(f) if f.sig.ident == name => Some(f),
            _ => None,
        })
        .expect("implemented handler");
    let mut calls = Calls::default();
    calls.visit_block(&function.block);
    calls.0
}

#[test]
fn catalog_and_handlers_match_ratified_m4_surface_set() {
    let mut expected = baseline("rows");
    assert_eq!(expected.len(), 134);
    assert!(expected.remove("platform.workspaces.set_status"));
    for id in ADDED {
        assert!(expected.insert(id.into()));
    }
    for (id, _) in POST_M4_ADDED {
        assert!(expected.insert(id.into()));
    }
    for id in POST_M4_PANEL_ONLY {
        assert!(expected.insert(id.into()));
        let row = jt_app::catalog::find(id).unwrap();
        assert!(row.panel_only && row.mcp_tool.is_none(), "{id}");
    }
    for (id, _) in POST_M4_REMOVED {
        assert!(expected.remove(id), "{id}");
        assert!(jt_app::catalog::find(id).is_none(), "{id}");
    }
    assert_eq!(
        CATALOG.len(),
        144 + POST_M4_ADDED.len() + POST_M4_PANEL_ONLY.len() - POST_M4_REMOVED.len()
    );
    assert_eq!(
        CATALOG
            .iter()
            .map(|r| r.id.to_owned())
            .collect::<BTreeSet<_>>(),
        expected
    );
    let mut tools = baseline("tools");
    assert_eq!(tools.len(), 124);
    assert!(tools.insert("jeeta_billing_report_payment".into()));
    for (_, tool) in POST_M4_ADDED {
        assert!(tools.insert(tool.into()));
    }
    for (_, tool) in POST_M4_REMOVED {
        assert!(tools.remove(tool), "{tool}");
    }
    let registry = jt_mcp::registry();
    assert_eq!(
        registry.len(),
        125 + POST_M4_ADDED.len() - POST_M4_REMOVED.len()
    );
    assert_eq!(
        registry
            .iter()
            .map(|t| t.name.to_owned())
            .collect::<BTreeSet<_>>(),
        tools
    );
    assert_eq!(
        CATALOG
            .iter()
            .filter_map(|r| r.mcp_tool.map(str::to_owned))
            .collect::<BTreeSet<_>>(),
        tools
    );
    assert!(jt_mcp::NOT_YET_DEFINED.is_empty());
    let mut routes = Routes::default();
    routes.visit_file(&source("crates/adapters/jt_panel_http/src/routes/mod.rs"));
    assert_eq!(
        routes.0.keys().cloned().collect::<BTreeSet<_>>(),
        CATALOG
            .iter()
            .filter(|r| r.panel_route.is_some())
            .map(|r| r.id.to_owned())
            .collect()
    );
    for row in CATALOG {
        if let Some((method, path)) = row.panel_route {
            let (actual_method, actual_path, handler) = &routes.0[row.id];
            assert_eq!(
                (actual_method.as_str(), actual_path.as_str()),
                (method, path),
                "{}",
                row.id
            );
            assert!(jt_panel_http::ROUTES.contains(&(method, path)));
            let module = &handler.segments[0].ident;
            let function = &handler.segments.last().unwrap().ident;
            let file = source(&format!(
                "crates/adapters/jt_panel_http/src/routes/{module}.rs"
            ));
            assert!(
                file.items
                    .iter()
                    .any(|i| matches!(i, syn::Item::Fn(f) if f.sig.ident == *function)),
                "missing handler for {}",
                row.id
            );
        }
    }
    for path in ["/healthz", "/readyz", "/metrics"] {
        assert!(
            CATALOG
                .iter()
                .all(|r| r.panel_route.is_none_or(|(_, p)| p != path))
        );
    }
    // Check actual M4 handler dispatches, not just the advertised route table.
    for id in ADDED {
        let row = jt_app::catalog::find(id).unwrap();
        assert_eq!(row.gate, jt_app::catalog::GateMode::Exempt, "{id}");
        assert_eq!(row.panel_only, id != "billing.report_payment", "{id}");
        assert!(!row.mcp_only, "{id}");
        assert_eq!(
            row.risk,
            if ["billing.status", "platform.payments.list", "ops.health"].contains(&id) {
                jt_app::catalog::Risk::Read
            } else {
                jt_app::catalog::Risk::Write
            },
            "{id}"
        );
        let handler = &routes.0[id].2;
        let module = handler.segments[0].ident.to_string();
        let name = handler.segments.last().unwrap().ident.to_string();
        let expected = match id {
            "billing.status" => "billing::status",
            "billing.report_payment" => "billing::report_payment",
            "billing.activate" => "billing::activate",
            "platform.payments.list" => "platform_payments::list",
            "platform.billing.confirm" => "platform_payments::confirm",
            "platform.billing.reissue" => "platform_payments::reissue",
            "platform.billing.revoke_activation" => "platform_payments::revoke_activation",
            "platform.workspaces.suspend" => "platform::suspend",
            "platform.workspaces.resume" => "platform::resume",
            "platform.operators.reset_password" => "platform::reset_password",
            "ops.health" => "ops::health",
            _ => unreachable!("unratified M4 row"),
        };
        assert_eq!(format!("{module}::{name}"), expected, "{id}");
        let file = source(&format!(
            "crates/adapters/jt_panel_http/src/routes/{module}.rs"
        ));
        assert!(
            handler_calls(&file, &name).contains(expected),
            "{id} must call its application service"
        );
    }
    assert!(
        handler_calls(
            &source("crates/adapters/jt_mcp/src/tools/billing.rs"),
            "report"
        )
        .contains("billing::report_payment")
    );
}

#[test]
fn billing_source_and_debug_never_expose_secret_canaries() {
    // Keep secret-bearing ingress outside tracing, including future instrumentation attributes.
    struct NoSecretTracing;
    impl<'ast> Visit<'ast> for NoSecretTracing {
        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            if mac
                .path
                .segments
                .first()
                .is_some_and(|s| s.ident == "tracing")
            {
                panic!("billing ingress must use the centralized redacted operational logger");
            }
            syn::visit::visit_macro(self, mac);
        }
        fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
            assert!(
                !attr.path().segments.iter().any(|s| s.ident == "instrument"),
                "automatic argument tracing can expose billing secrets"
            );
            syn::visit::visit_attribute(self, attr);
        }
    }
    for path in [
        "crates/jt_app/src/usecases/billing/payments.rs",
        "crates/jt_app/src/usecases/billing/codes.rs",
        "crates/jt_app/src/usecases/platform_payments.rs",
        "crates/adapters/jt_panel_http/src/routes/billing.rs",
        "crates/adapters/jt_panel_http/src/routes/platform_payments.rs",
        "crates/adapters/jt_mcp/src/tools/billing.rs",
    ] {
        NoSecretTracing.visit_file(&source(path));
    }
    let input = jt_app::usecases::billing::ReportPaymentInput {
        reference: "CANARY_PAYMENT".into(),
        amount_minor: 123,
        paid_at: jt_testkit::fakes::FIXED_NOW,
        request_key: "CANARY_REQUEST".into(),
    };
    let code = jt_app::usecases::billing::ActivateInput {
        code: "CANARY_CODE".into(),
    };
    assert!(!format!("{input:?} {code:?}").contains("CANARY"));
    // Reuse the ledger's redaction contract used by operational canary coverage.
    let payload = jt_ledger::REDACTED_KEYS
        .iter()
        .map(|key| (key.to_string(), json!("CANARY_SECRET")))
        .collect::<serde_json::Map<_, _>>();
    let entry = jt_ledger::LedgerEntry::new(
        jt_tenancy::WorkspaceId::new_v7(),
        jt_ledger::Actor::System {
            component: "source-check".into(),
        },
        jt_ledger::Action::new("canary.check").unwrap(),
        Value::Object(payload),
        jt_testkit::fakes::FIXED_NOW,
    );
    assert!(
        !serde_json::to_string(&entry.redacted())
            .unwrap()
            .contains("CANARY")
    );
}

#[test]
fn platform_and_ops_have_no_mcp_tools() {
    let rows: Vec<_> = CATALOG
        .iter()
        .filter(|r| r.id.starts_with("platform.") || r.id.starts_with("ops."))
        .collect();
    assert_eq!(rows.len(), 10);
    for row in rows {
        assert!(row.panel_only && row.mcp_tool.is_none(), "{}", row.id);
    }
    assert!(
        jt_mcp::registry()
            .iter()
            .all(|t| !t.name.starts_with("jeeta_platform_") && !t.name.starts_with("jeeta_ops_"))
    );
}

#[test]
fn only_named_billing_rows_bypass_pending_status() {
    use StatusExemption::{Always, Never, PendingPayment};
    let expected = BTreeMap::from([
        ("billing.status", Always),
        ("billing.report_payment", PendingPayment),
        ("billing.activate", PendingPayment),
    ]);
    assert_eq!(
        CATALOG
            .iter()
            .filter(|r| r.id.starts_with("billing."))
            .map(|r| (r.id, r.status_exemption))
            .collect::<BTreeMap<_, _>>(),
        expected
    );
    for row in CATALOG {
        let exemption = if let Some(value) = expected.get(row.id) {
            *value
        } else if ["auth.", "workspace.", "platform."]
            .iter()
            .any(|p| row.id.starts_with(p))
            || [
                "ops.health",
                "modules.list",
                "prospects.do_not_contact",
                "prospects.erase",
                "devices.pair.start",
                "devices.pair.status",
                "panel.steps",
                "panel.read",
                "panel.do",
            ]
            .contains(&row.id)
        {
            Always
        } else if ["strategy.", "work."].iter().any(|p| row.id.starts_with(p)) {
            PendingPayment
        } else {
            Never
        };
        assert_eq!(row.status_exemption, exemption, "{}", row.id);
    }
    for id in ["billing.credit", "billing.subscription", "billing.future"] {
        assert_eq!(jt_app::catalog::status_exemption(id), Never);
    }
}

#[test]
fn payment_does_not_add_credit_or_subscription_dependency() {
    let excluded = [
        "credit",
        "credits",
        "subscription",
        "subscriptions",
        "quota",
        "package",
        "packages",
        "topup",
        "coupon",
        "trial",
        "reseller",
    ];
    for row in CATALOG {
        for name in std::iter::once(row.id).chain(row.mcp_tool) {
            assert!(
                !name
                    .split(['.', '_', '-'])
                    .any(|word| excluded.contains(&word)),
                "excluded concept: {name}"
            );
        }
    }
    // Cargo.lock includes the entire resolved graph, including transitive payment SDKs.
    let lock = std::fs::read_to_string(workspace_dir().join("Cargo.lock")).unwrap();
    let names: Vec<_> = lock
        .lines()
        .filter_map(|l| {
            l.strip_prefix("name = \"")
                .and_then(|s| s.strip_suffix('"'))
        })
        .collect();
    assert!(!names.is_empty());
    // Businesses sell modules to one another through the platform's own PayTR store (tarik,
    // 29 December 2026); it is no plan, credit or subscription of Jeeta's.
    for name in names.into_iter().filter(|n| *n != "jt_paytr") {
        assert!(
            !name.split(['-', '_']).any(|word| excluded.contains(&word)
                || [
                    "stripe",
                    "paypal",
                    "adyen",
                    "braintree",
                    "iyzico",
                    "paytr",
                    "paddle",
                    "chargebee"
                ]
                .contains(&word)),
            "excluded dependency: {name}"
        );
    }
}

#[tokio::test]
async fn m4_surface_schema_and_effect_parity() {
    use axum::http::Method;
    use jt_testkit::panel::{Panel, ok_json, workspace_of};
    let registry = jt_mcp::registry();
    let tool = registry
        .iter()
        .find(|t| t.name == "jeeta_billing_report_payment")
        .unwrap();
    assert_eq!(tool.permissions, &[jt_tenancy::Permission::TeamManage]);
    assert_eq!(tool.risk, jt_app::catalog::Risk::Write);
    let schema = tool.input_schema.as_value();
    let fields = BTreeSet::from(["reference", "amount_minor", "paid_at", "request_key"]);
    assert_eq!(
        schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        fields
    );
    assert_eq!(
        schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<BTreeSet<_>>(),
        fields
    );
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["paid_at"]["format"], "date-time");
    let p = Panel::new().await;
    let (owner, me) = p.register_pending("parity@product.test", "Parity").await;
    let principal = jt_app::usecases::auth::resolve_session(
        &p.deps,
        owner.strip_prefix("jt_session=").unwrap(),
    )
    .await
    .unwrap();
    let ctx =
        jt_app::usecases::auth::ctx_for(&principal, workspace_of(&me), p.deps.clock.now()).unwrap();
    let status = ok_json(p.get("/api/billing", &owner).await).await;
    let input = json!({"reference":status["payment_reference"],"amount_minor":123,"paid_at":"2026-01-01T00:00:00Z","request_key":"parity"});
    let panel = ok_json(
        p.send(
            Method::POST,
            "/api/billing/payments",
            Some(&owner),
            Some(input.clone()),
        )
        .await,
    )
    .await;
    assert_eq!(
        (tool.run)(&p.deps, &ctx, input.clone()).await.unwrap(),
        panel
    );
    let mut other = input.clone();
    other["request_key"] = json!("mcp-first");
    let mcp = (tool.run)(&p.deps, &ctx, other.clone()).await.unwrap();
    assert_eq!(
        ok_json(
            p.send(
                Method::POST,
                "/api/billing/payments",
                Some(&owner),
                Some(other)
            )
            .await
        )
        .await,
        mcp
    );
    let after = ok_json(p.get("/api/billing", &owner).await).await;
    assert_eq!(after["workspace_status"], "pending_payment");
    assert!(after["entitlement"].is_null());
    let mut r = p.deps.uow.tenant(ctx.workspace_id).await.unwrap();
    let events = r
        .ledger()
        .list(jt_app::ports::LedgerFilter {
            action_prefix: None,
            actor_kind: None,
            agent_connection_id: None,
            limit: 200,
            before_id: None,
        })
        .await
        .unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e.entry.action.as_str() == "billing.payment_reported")
            .count(),
        2
    );
    assert!(
        !serde_json::to_string(&events)
            .unwrap()
            .contains(status["payment_reference"].as_str().unwrap())
    );
}

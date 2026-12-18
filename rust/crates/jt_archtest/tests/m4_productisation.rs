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
const POST_M4_ADDED: [(&str, &str); 165] = [
    ("modules.list", "jeeta.modules.list"),
    ("modules.install", "jeeta.modules.install"),
    ("modules.update", "jeeta.modules.update"),
    ("modules.remove", "jeeta.modules.remove"),
    ("studio.project_list", "jeeta.studio.project_list"),
    ("studio.project_create", "jeeta.studio.project_create"),
    ("studio.project_get", "jeeta.studio.project_get"),
    ("studio.project_update", "jeeta.studio.project_update"),
    ("studio.project_materials", "jeeta.studio.project_materials"),
    ("studio.project_request", "jeeta.studio.project_request"),
    (
        "studio.project_request_update",
        "jeeta.studio.project_request_update",
    ),
    (
        "studio.project_publication",
        "jeeta.studio.project_publication",
    ),
    ("studio.project_schedule", "jeeta.studio.project_schedule"),
    ("connector.set_pbx_policy", "jeeta.connector.set_pbx_policy"),
    ("connector.set_shop_order", "jeeta.connector.set_shop_order"),
    ("calls.policy_get", "jeeta.calls.policy_get"),
    ("calls.policy_set", "jeeta.calls.policy_set"),
    ("calls.place", "jeeta.calls.place"),
    ("calls.get", "jeeta.calls.get"),
    ("calls.list", "jeeta.calls.list"),
    ("calls.end", "jeeta.calls.end"),
    ("calls.listen", "jeeta.calls.listen"),
    ("calls.say", "jeeta.calls.say"),
    ("calls.transfer", "jeeta.calls.transfer"),
    ("devices.list", "jeeta.devices.list"),
    ("devices.observe", "jeeta.devices.observe"),
    ("devices.act", "jeeta.devices.act"),
    ("devices.command_get", "jeeta.devices.command_get"),
    ("devices.commands", "jeeta.devices.commands"),
    ("devices.chat_send", "jeeta.devices.chat_send"),
    ("devices.pair_approve", "jeeta.devices.pair_approve"),
    ("prospects.playbook", "jeeta.prospects.playbook"),
    ("prospects.check", "jeeta.prospects.check"),
    ("prospects.create", "jeeta.prospects.create"),
    ("prospects.update", "jeeta.prospects.update"),
    ("prospects.list", "jeeta.prospects.list"),
    ("prospects.get", "jeeta.prospects.get"),
    ("prospects.score", "jeeta.prospects.score"),
    ("prospects.decide", "jeeta.prospects.decide"),
    ("prospects.do_not_contact", "jeeta.prospects.do_not_contact"),
    ("prospects.dnc_lift", "jeeta.prospects.dnc_lift"),
    ("prospects.erase", "jeeta.prospects.erase"),
    ("prospects.settings_get", "jeeta.prospects.settings_get"),
    ("prospects.settings_set", "jeeta.prospects.settings_set"),
    ("research.tasks_list", "jeeta.research.tasks_list"),
    ("research.tasks_get", "jeeta.research.tasks_get"),
    ("research.tasks_create", "jeeta.research.tasks_create"),
    ("research.tasks_claim", "jeeta.research.tasks_claim"),
    ("research.tasks_close", "jeeta.research.tasks_close"),
    ("design.list", "jeeta.design.list"),
    ("design.get", "jeeta.design.get"),
    ("design.version_save", "jeeta.design.version_save"),
    ("design.recheck", "jeeta.design.recheck"),
    ("design.file_upload", "jeeta.design.file_upload"),
    ("design.send", "jeeta.design.send"),
    ("flow.graph", "jeeta.flow.graph"),
    ("flow.records", "jeeta.flow.records"),
    ("flow.emit", "jeeta.flow.emit"),
    ("flow.ack", "jeeta.flow.ack"),
    ("flow.runner_set", "jeeta.flow.runner_set"),
    ("flow.wire", "jeeta.flow.wire"),
    ("flow.module_context", "jeeta.flow.module_context"),
    ("flow.source_call", "jeeta.flow.source_call"),
    ("agents.seat", "jeeta.agent.seat"),
    ("prospects.promote", "jeeta.prospects.promote"),
    ("distribution.get", "jeeta.distribution.get"),
    ("distribution.rules_set", "jeeta.distribution.rules_set"),
    ("distribution.rep_set", "jeeta.distribution.rep_set"),
    (
        "distribution.assignments_list",
        "jeeta.distribution.assignments_list",
    ),
    ("distribution.backfill", "jeeta.distribution.backfill"),
    ("inbox.people.set_kind", "jeeta.inbox.people_set_kind"),
    ("inbox.public.hide", "jeeta.inbox.public_hide"),
    ("inbox.public.delete", "jeeta.inbox.public_delete"),
    (
        "inbox.public.mark_handled",
        "jeeta.inbox.public_mark_handled",
    ),
    ("inbox.public.approve", "jeeta.inbox.public_approve"),
    ("inbox.public.discard", "jeeta.inbox.public_discard"),
    // The Growth Studio materials library (spec 2026-11-03 §5.2).
    ("studio.olays_list", "jeeta.studio.olays_list"),
    ("studio.olay_get", "jeeta.studio.olay_get"),
    ("studio.olay_create", "jeeta.studio.olay_create"),
    ("studio.olay_update", "jeeta.studio.olay_update"),
    ("studio.materials_list", "jeeta.studio.materials_list"),
    ("studio.material_get", "jeeta.studio.material_get"),
    (
        "studio.material_intelligence_list",
        "jeeta.studio.material_intelligence_list",
    ),
    (
        "studio.material_production_list",
        "jeeta.studio.material_production_list",
    ),
    (
        "studio.material_production_claim",
        "jeeta.studio.material_production_claim",
    ),
    ("studio.post_templates", "jeeta.studio.post_templates"),
    ("studio.post_render", "jeeta.studio.post_render"),
    ("studio.brand_get", "jeeta.studio.brand_get"),
    ("studio.brand_set", "jeeta.studio.brand_set"),
    // An agent's single-use link for a library file (`PUT /mcp/upload/<token>`).
    ("studio.file_upload_link", "jeeta.studio.file_upload_link"),
    (
        "studio.material_production_complete",
        "jeeta.studio.material_production_complete",
    ),
    (
        "studio.material_production_fail",
        "jeeta.studio.material_production_fail",
    ),
    (
        "studio.material_intelligence_get",
        "jeeta.studio.material_intelligence_get",
    ),
    ("studio.material_preview", "jeeta.studio.material_preview"),
    (
        "studio.material_analysis_retry",
        "jeeta.studio.material_analysis_retry",
    ),
    (
        "studio.material_analysis_claim",
        "jeeta.studio.material_analysis_claim",
    ),
    (
        "studio.material_analysis_complete",
        "jeeta.studio.material_analysis_complete",
    ),
    (
        "studio.material_analysis_fail",
        "jeeta.studio.material_analysis_fail",
    ),
    ("studio.material_add", "jeeta.studio.material_add"),
    ("studio.material_tag", "jeeta.studio.material_tag"),
    ("studio.slot_materials", "jeeta.studio.slot_materials"),
    ("studio.calendar_list", "jeeta.studio.calendar_list"),
    ("studio.shoot_list", "jeeta.studio.shoot_list"),
    ("studio.shoot_request", "jeeta.studio.shoot_request"),
    ("studio.shoot_resolve", "jeeta.studio.shoot_resolve"),
    // Olay-driven publishing (spec 2026-11-03 §14.3).
    ("studio.post_requests", "jeeta.studio.post_requests"),
    ("studio.posts_propose", "jeeta.studio.posts_propose"),
    ("studio.posts_list", "jeeta.studio.posts_list"),
    ("studio.weekly_summary", "jeeta.studio.weekly_summary"),
    // The pool's report (leads L4-T6).
    ("prospects.report", "jeeta.prospects.report"),
    // Email outreach (leads L4-T7).
    ("outreach.templates_list", "jeeta.outreach.templates_list"),
    ("outreach.templates_save", "jeeta.outreach.templates_save"),
    (
        "outreach.templates_archive",
        "jeeta.outreach.templates_archive",
    ),
    ("outreach.campaigns_list", "jeeta.outreach.campaigns_list"),
    ("outreach.campaigns_get", "jeeta.outreach.campaigns_get"),
    ("outreach.campaigns_save", "jeeta.outreach.campaigns_save"),
    (
        "outreach.audience_preview",
        "jeeta.outreach.audience_preview",
    ),
    (
        "outreach.campaigns_launch",
        "jeeta.outreach.campaigns_launch",
    ),
    (
        "outreach.campaigns_approve",
        "jeeta.outreach.campaigns_approve",
    ),
    (
        "outreach.campaigns_control",
        "jeeta.outreach.campaigns_control",
    ),
    ("outreach.enroll", "jeeta.outreach.enroll"),
    (
        "outreach.enrollments_list",
        "jeeta.outreach.enrollments_list",
    ),
    (
        "outreach.enrollments_stop",
        "jeeta.outreach.enrollments_stop",
    ),
    ("outreach.personalize", "jeeta.outreach.personalize"),
    ("outreach.test_send", "jeeta.outreach.test_send"),
    ("outreach.report", "jeeta.outreach.report"),
    ("outreach.settings_get", "jeeta.outreach.settings_get"),
    ("outreach.settings_set", "jeeta.outreach.settings_set"),
    // The email facts from the inbox side (owner report 2026-11-21).
    ("inbox.email_settings_get", "jeeta.inbox.email_settings_get"),
    ("inbox.email_settings_set", "jeeta.inbox.email_settings_set"),
    // Content creation (design 2026-11-10 §6): an agent's hold on a production area and its
    // checked delivery.
    ("content.area_claim", "jeeta.content.area_claim"),
    ("content.area_progress", "jeeta.content.area_progress"),
    ("content.area_release", "jeeta.content.area_release"),
    ("content.area_deliver", "jeeta.content.area_deliver"),
    // The content studio's agent surface (design 2026-11-29 §10.1).
    ("content.studio_get", "jeeta.content.studio_get"),
    ("content.edit_plan", "jeeta.content.edit_plan"),
    ("content.edit_command", "jeeta.content.edit_command"),
    ("content.render_add", "jeeta.content.render_add"),
    ("content.run_record", "jeeta.content.run_record"),
    ("content.models_declare", "jeeta.content.models_declare"),
    ("content.models_list", "jeeta.content.models_list"),
    // One module with the olay at its root (design 2026-11-18 §5): an olay as the page reads it.
    ("content.olay_view", "jeeta.content.olay_view"),
    // Social media management (design 2026-11-10 §7): a finished version gets its time.
    ("social.version_schedule", "jeeta.social.version_schedule"),
    ("social.versions_waiting", "jeeta.social.versions_waiting"),
    ("social.accounts_list", "jeeta.social.accounts_list"),
    ("social.account_get", "jeeta.social.account_get"),
    // Bütçe (design 2026-11-10 §9): spend by module, and what is stopped.
    ("budget.breakdown", "jeeta.budget.breakdown"),
    // Reklam yönetimi (design 2026-11-10 §8): the agent's side of an ad campaign.
    ("ads.campaigns_list", "jeeta.ads.campaigns_list"),
    ("ads.campaign_get", "jeeta.ads.campaign_get"),
    ("ads.campaign_propose", "jeeta.ads.campaign_propose"),
    ("ads.campaign_claim", "jeeta.ads.campaign_claim"),
    ("ads.campaign_release", "jeeta.ads.campaign_release"),
    ("ads.plan_submit", "jeeta.ads.plan_submit"),
    ("ads.campaign_move", "jeeta.ads.campaign_move"),
    ("ads.campaign_pause", "jeeta.ads.campaign_pause"),
    ("ads.ad_preview", "jeeta.ads.ad_preview"),
    // The knowledge base's read (design 2026-11-19 §4.11.1).
    ("strategy.knowledge_get", "jeeta.strategy.knowledge_get"),
    // The agents' side of the knowledge base (design 2026-11-19 §5.1).
    ("strategy.frame_apply", "jeeta.strategy.frame_apply"),
    ("strategy.note_claim", "jeeta.strategy.note_claim"),
    ("strategy.note_file", "jeeta.strategy.note_file"),
    ("strategy.note_release", "jeeta.strategy.note_release"),
    ("strategy.proposal_create", "jeeta.strategy.proposal_create"),
    // A connected account's own posts, for the brand scan (docs/operations/brand-scan.md).
    ("social.own_posts", "jeeta.social.own_posts"),
    ("social.own_post_image", "jeeta.social.own_post_image"),
    // A message's file, opened under the conversation's permission (inbox chat media).
    ("inbox.message_media", "jeeta.inbox.message_media"),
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
    ("inbox.commissions.list", "jeeta.inbox.commissions_list"),
    (
        "inbox.commissions.approve",
        "jeeta.inbox.commissions_approve",
    ),
    ("inbox.commissions.pay", "jeeta.inbox.commissions_pay"),
    (
        "inbox.commission_rates.set",
        "jeeta.inbox.commission_rates_set",
    ),
    // The lane's approval switch (design 2026-11-10 S18, B35): each connection's own flag stays.
    ("studio.policy_set", "jeeta.studio.policy_set"),
    // The old strategy consultation's writes (2026-12-18): the knowledge base replaced them.
    (
        "strategy.start_consultation",
        "jeeta.strategy.start_consultation",
    ),
    ("strategy.record", "jeeta.strategy.record"),
    ("strategy.write_section", "jeeta.strategy.write_section"),
    ("strategy.set_hypotheses", "jeeta.strategy.set_hypotheses"),
    ("strategy.submit", "jeeta.strategy.submit"),
    ("strategy.approve", "jeeta.strategy.approve"),
    ("strategy.archive", "jeeta.strategy.archive"),
];

const POST_M4_PANEL_ONLY: [&str; 79] = [
    // The map's own layout, kept per workspace (owner 2026-12-11).
    "flow.canvas_set",
    // A module's seat on its own screen: an agent reads the same from jeeta.agent.seat.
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
    "studio.project_production",
    "studio.tiktok_posting",
    "studio.tiktok_post",
    "studio.tiktok_metrics",
    "calls.bridge.register",
    "calls.bridge.commands",
    "calls.bridge.events",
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
    // `jeeta.inbox.conversations_list` (`usecases::inbox::platforms`).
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
    assert!(tools.insert("jeeta.billing.report_payment".into()));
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
            .all(|t| !t.name.starts_with("jeeta.platform.") && !t.name.starts_with("jeeta.ops."))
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
    for name in names {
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
        .find(|t| t.name == "jeeta.billing.report_payment")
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

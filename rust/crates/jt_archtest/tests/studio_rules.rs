//! M3 invariants: runtime bypass attempts plus syntax-tree boundary checks.
#[path = "../../jt_app/tests/support/studio_acceptance.rs"]
mod scenarios;
use jt_app::usecases::{materials, results, social};
use jt_app::{
    catalog::{CATALOG, GateMode, Risk, StatusExemption},
    error::ErrorCode,
    gate::{NoStrategyYet, check_gate},
    ports::UnitOfWork,
    usecases::{
        ads::sets,
        jobs::Job,
        social::{publish, tiktok},
        studio::chain::dispatch_execution,
    },
};
use jt_archtest::{direct_deps, rust_sources_in, workspace_dir};
use jt_tenancy::{WorkspaceId, WorkspaceStatus};
use jt_testkit::fakes::{ConnectorCall, FIXED_NOW};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, sync::Arc};
use syn::visit::Visit;

const ACTIONS: &[&str] = &[
    "post_templates",
    "post_render",
    "brand_get",
    "brand_set",
    "project_list",
    "project_create",
    "project_get",
    "project_update",
    "project_materials",
    "project_request",
    "project_request_update",
    "project_publication",
    "project_schedule",
    "brake",
    "approve",
    "pending",
    "slot_get",
    "slot_cancel",
    "trend_record",
    "hypothesis_propose",
    "file_upload",
    "file_upload_link",
    "piece_submit",
    "learned",
    "judgment_record",
    "adsets_list",
    "adset_bind",
    "budget_move",
    "overview",
    "ledger",
    "ledger_export",
    "olays_list",
    "olay_get",
    "olay_create",
    "olay_update",
    "materials_list",
    "material_get",
    "material_intelligence_list",
    "material_intelligence_get",
    "material_preview",
    "material_analysis_retry",
    "material_analysis_claim",
    "material_analysis_complete",
    "material_analysis_fail",
    "material_production_list",
    "material_production_claim",
    "material_production_complete",
    "material_production_fail",
    "material_add",
    "material_tag",
    "material_rights",
    "slot_materials",
    "calendar_list",
    "shoot_list",
    "shoot_request",
    "shoot_resolve",
    "shoot_plan",
    "post_requests",
    "posts_propose",
    "posts_list",
    "weekly_summary",
];
/// The materials library and its uploads need no approved strategy (spec 2026-11-03 D35).
const EXEMPT: &[&str] = &[
    "project_list",
    "project_create",
    "project_get",
    "project_update",
    "project_materials",
    "project_request",
    "project_request_update",
    "project_publication",
    "project_production",
    "brake",
    // The posting policy is not the strategy (design 2026-11-19 D12).
    "posting_policy_set",
    "ledger",
    "ledger_export",
    "file_upload",
    "file_stream",
    "file_stream_abort",
    "file_upload_link",
    "olays_list",
    "olay_get",
    "olay_create",
    "olay_update",
    "materials_list",
    "material_get",
    "material_intelligence_list",
    "material_intelligence_get",
    "material_preview",
    "material_analysis_retry",
    "material_analysis_claim",
    "material_analysis_complete",
    "material_analysis_fail",
    "material_production_list",
    "material_production_claim",
    "material_production_complete",
    "material_production_fail",
    "material_add",
    "material_tag",
    "material_rights",
    "slot_materials",
    "calendar_list",
    "shoot_list",
    "shoot_request",
    "shoot_resolve",
    "shoot_plan",
    "shoot_link_get",
    "shoot_link_open",
    "shoot_link_close",
    "olay_confirm",
    "material_permission",
    "material_free",
    "material_bind",
    "material_delete",
    "calendar_set",
    "material_policy_set",
    "material_intelligence_update",
    // Composed posts: rendering the library's photos publishes nothing.
    "post_templates",
    "post_render",
    "brand_get",
    "brand_set",
    "material_production_request",
];
/// The TikTok posting screen: panel routes without an MCP tool, since only a human passes it
/// (TikTok's Content Sharing Guidelines), and its published post's counters.
/// The materials library's human decisions (D4), releasing a slot's caption findings (§7) among
/// them, are panel routes without a tool too.
const PANEL_ONLY: &[&str] = &[
    "project_production",
    "tiktok_posting",
    "tiktok_post",
    "tiktok_metrics",
    "olay_confirm",
    "material_permission",
    "material_free",
    "material_bind",
    "material_delete",
    "calendar_set",
    "material_policy_set",
    "material_check_release",
    "posting_policy_set",
    "material_intelligence_update",
    "material_production_request",
    // A person's streamed upload (design 2026-11-29 §5.6.5); agents upload with `file_upload`.
    "file_stream",
    "file_stream_abort",
    // The link to the shoot page.
    "shoot_link_get",
    "shoot_link_open",
    "shoot_link_close",
];
fn set<'a>(values: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    values.into_iter().collect()
}

#[tokio::test]
async fn studio_exact_catalog_and_gate_set() {
    let rows: Vec<_> = CATALOG
        .iter()
        .filter(|r| r.id.starts_with("studio."))
        .collect();
    assert_eq!(rows.len(), 81);
    assert_eq!(
        set(rows.iter().map(|r| r.id.strip_prefix("studio.").unwrap())),
        set(ACTIONS.iter().chain(PANEL_ONLY).copied())
    );
    for row in &rows {
        let panel_only = PANEL_ONLY.contains(&row.id.strip_prefix("studio.").unwrap());
        assert_eq!(row.panel_only, panel_only, "{}", row.id);
        assert_eq!(row.mcp_tool.is_none(), panel_only, "{}", row.id);
    }
    assert_eq!(
        set(rows
            .iter()
            .filter(|r| r.gate == GateMode::Exempt)
            .map(|r| r.id.strip_prefix("studio.").unwrap())),
        set(EXEMPT.iter().copied())
    );
    for row in rows {
        assert_eq!(row.status_exemption, StatusExemption::Never);
        for status in [WorkspaceStatus::Suspended, WorkspaceStatus::PendingPayment] {
            assert_eq!(
                check_gate(row, status, &NoStrategyYet, WorkspaceId::new_v7())
                    .await
                    .unwrap_err()
                    .code,
                ErrorCode::WorkspaceInactive
            );
        }
        let result = check_gate(
            row,
            WorkspaceStatus::Active,
            &NoStrategyYet,
            WorkspaceId::new_v7(),
        )
        .await;
        if row.gate == GateMode::Exempt {
            result.unwrap();
        } else {
            assert_eq!(result.unwrap_err().code, ErrorCode::StrategyRequired);
        }
    }
    assert_eq!(jt_mcp::registry().len(), 434);
    let tables = jt_archtest::tenant_tables();
    let mut all_tables = BTreeSet::new();
    for (_, sql) in jt_archtest::up_migrations() {
        let lower = sql.to_ascii_lowercase();
        for part in lower.split("create table").skip(1) {
            let part = part
                .trim_start()
                .strip_prefix("if not exists")
                .unwrap_or(part)
                .trim_start();
            let name = part
                .split(|c: char| c.is_whitespace() || c == '(')
                .next()
                .unwrap();
            all_tables.insert(name.to_owned());
        }
    }
    // 67 through M4, the four call tables of 0015_voice_calls, the bridge's event notes of
    // 0016_voice_bridge, the device commands and device files of 0017_device_bridge, the public
    // items, subjects and cursors of 0019_inbox_public, the five pool tables of 0020_prospects,
    // the materials library's seven of 0021_studio_materials, the planned posts, package requests
    // and posting policy of 0022_studio_posts, the four outreach tables of 0026_outreach, the
    // three distribution tables of 0027_distribution, mail files of 0028_mail_files, and
    // material intelligence and productions of 0029 and 0030, production projects of 0031,
    // the workspace module registry of 0032, the account snapshots of 0037_social_accounts and
    // the ad campaigns of 0040_ads_campaigns, the agents' wake rows of 0045_agent_wake, and the
    // five knowledge base tables of 0046_knowledge_base, and the automatic replies' queue and runs
    // of 0047_inbox_auto_reply, and the owner's notices of 0049_owner_notices, and the automatic
    // replies' orders of 0050_auto_reply_orders, and the brand tokens of 0053_studio_brand, and
    // the chat files of 0055_message_media, and the owner items of 0056_auto_reply_owner_items,
    // and the content studio's edit documents, their log, runs, models and model settings of
    // 0058_content_studio, and the MCP endpoint's OAuth requests, grants, codes and tokens of
    // 0064_mcp_oauth, and the design module's parts, versions, files and work orders of
    // 0067_designs, and the password reset links of 0068_password_resets, and the module graph's
    // shared records and their receipts of 0069_flow_records, and the email verifications of
    // 0070_email_verifications, and the device bridge pairings of 0073_device_pairings, and the
    // agents' upload links of 0075_studio_upload_links, and the registered MCP clients of
    // 0076_mcp_oauth_clients, and the journeys' touches (where a customer came from) of
    // 0077_journey_touches, and the sales module's stage list, orders and approvals of 0078_sales, and the ideas
    // module's ideas of 0079_ideas, and the past-results module's goal of 0080_results,
    // and the ad-sharing decisions of 0082_ad_sharing, and the call queues' items and workers of
    // 0083_call_queues, and the record of the calls that came in of 0084_call_inbound,
    // and the stored call recordings of 0085_call_recordings, and the records of comments,
    // complaints and crises of 0088_community, and the past-results module's reviews, notices and
    // work ages of 0090_results_reviews, and the site counts and the knowledge cards'
    // checks of 0091_agency_numbers, and what the ideas are planned from of 0092_board, and the people's second step at sign-in and how each business
    // was started of 0093_business_setup, and what is kept about the advertising of 0094_ads_book, and the
    // modules businesses offer one another of 0099_showcase, and who is paid for them and their orders of 0100_module_sales, and the services' calls
    // of 0101_service_calls, and the stopped versions of 0103_module_stops, and the checked sellers of
    // 0106_seller_checks, and the kept modules of 0108_module_snapshots, and the held ones of 0109_module_holds.
    assert_eq!(all_tables.len(), 171);

    // All 34 Studio tables are tenant-scoped, including intelligence, productions, the brand
    // tokens, the content studio's and the agents' upload links.
    assert_eq!(
        set(tables
            .iter()
            .filter(|t| t.starts_with("studio_"))
            .map(String::as_str)),
        set([
            "studio_arms",
            "studio_slots",
            "studio_pieces",
            "studio_files",
            "studio_production_projects",
            "studio_publications",
            "studio_publish_attempts",
            "studio_measurements",
            "studio_learning_applications",
            "studio_trends",
            "studio_adset_bindings",
            "studio_budget_moves",
            "studio_spend_reservations",
            "studio_control",
            "studio_request_keys",
            "studio_olays",
            "studio_materials",
            "studio_material_intelligence",
            "studio_material_productions",
            "studio_piece_materials",
            "studio_calendar_entries",
            "studio_shoot_requests",
            "studio_material_policy",
            "studio_material_releases",
            "studio_package_requests",
            "studio_posts",
            "studio_posting_policy",
            "studio_brand",
            "studio_edits",
            "studio_edit_log",
            "studio_runs",
            "studio_models",
            "studio_model_settings",
            "studio_upload_links"
        ])
    );
}

fn syntax(path: &str) -> syn::File {
    syn::parse_file(&fs::read_to_string(workspace_dir().join(path)).unwrap()).unwrap()
}
fn functions(file: &syn::File) -> Vec<&syn::ItemFn> {
    file.items
        .iter()
        .filter_map(|i| {
            if let syn::Item::Fn(f) = i {
                Some(f)
            } else {
                None
            }
        })
        .collect()
}
#[derive(Default)]
struct Calls {
    names: Vec<String>,
}
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = e.func.as_ref() {
            self.names
                .push(p.path.segments.last().unwrap().ident.to_string());
        }
        syn::visit::visit_expr_call(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        self.names.push(e.method.to_string());
        syn::visit::visit_expr_method_call(self, e);
    }
}
fn calls(f: &syn::ItemFn) -> Vec<String> {
    let mut c = Calls::default();
    c.visit_block(&f.block);
    c.names
}

#[test]
fn all_studio_rows_have_handler_tool_and_schema_parity() {
    let http = syntax("crates/adapters/jt_panel_http/src/routes/studio.rs");
    let mcp = syntax("crates/adapters/jt_mcp/src/tools/studio.rs");
    let project_mcp = syntax("crates/adapters/jt_mcp/src/tools/projects.rs");
    let registry = jt_mcp::registry();
    for action in ACTIONS {
        let row = CATALOG
            .iter()
            .find(|r| r.id == format!("studio.{action}"))
            .unwrap();
        if let Some(route) = row.panel_route {
            assert!(jt_panel_http::ROUTES.contains(&route));
        } else {
            assert!(row.mcp_only, "{action}");
        }
        let tool = registry
            .iter()
            .find(|t| Some(t.name) == row.mcp_tool)
            .unwrap();
        let expected = jt_app::usecases::studio::schema::input(action);
        assert_eq!(tool.input_schema.as_value(), &expected);
        assert_eq!(expected["additionalProperties"], false);
        assert_eq!(
            tool.permissions,
            match *action {
                "file_upload" => &[jt_tenancy::Permission::MaterialsWork][..],
                "file_upload_link" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_add" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_get" => &[jt_tenancy::Permission::MaterialsWork][..],
                "materials_list" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_preview" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_tag" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_rights" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_bind" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_free" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_permission" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_delete" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_intelligence_get" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_intelligence_list" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_intelligence_update" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_analysis_claim" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_analysis_complete" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_analysis_fail" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_analysis_retry" => &[jt_tenancy::Permission::MaterialsWork][..],
                "olay_create" => &[jt_tenancy::Permission::MaterialsWork][..],
                "olay_update" => &[jt_tenancy::Permission::MaterialsWork][..],
                "olay_get" => &[jt_tenancy::Permission::MaterialsWork][..],
                "olays_list" => &[jt_tenancy::Permission::MaterialsWork][..],
                "olay_confirm" => &[jt_tenancy::Permission::MaterialsWork][..],
                "shoot_list" => &[jt_tenancy::Permission::MaterialsWork][..],
                "shoot_request" => &[jt_tenancy::Permission::MaterialsWork][..],
                "shoot_resolve" => &[jt_tenancy::Permission::MaterialsWork][..],
                "shoot_plan" => &[jt_tenancy::Permission::MaterialsWork][..],
                "shoot_link_get" => &[jt_tenancy::Permission::MaterialsWork][..],
                "shoot_link_open" => &[jt_tenancy::Permission::MaterialsWork][..],
                "shoot_link_close" => &[jt_tenancy::Permission::MaterialsWork][..],
                "piece_submit" => &[jt_tenancy::Permission::MaterialsWork][..],
                "slot_materials" => &[jt_tenancy::Permission::MaterialsWork][..],
                "material_check_release" => &[jt_tenancy::Permission::MaterialsWork][..],
                "project_create" => &[jt_tenancy::Permission::ContentManage][..],
                "project_get" => &[jt_tenancy::Permission::ContentWork][..],
                "project_list" => &[jt_tenancy::Permission::ContentWork][..],
                "project_update" => &[jt_tenancy::Permission::ContentManage][..],
                "project_materials" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::ContentManage,
                ][..],
                "project_request" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::ContentManage,
                ][..],
                "project_request_update" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::ContentManage,
                ][..],
                "project_production" => &[jt_tenancy::Permission::ContentManage][..],
                "material_production_request" => &[jt_tenancy::Permission::ContentWork][..],
                "material_production_list" => &[jt_tenancy::Permission::ContentWork][..],
                "material_production_claim" => &[jt_tenancy::Permission::ContentWork][..],
                "material_production_complete" => &[jt_tenancy::Permission::ContentWork][..],
                "material_production_fail" => &[jt_tenancy::Permission::ContentWork][..],
                "calendar_list" => &[jt_tenancy::Permission::ContentWork][..],
                "calendar_set" => &[jt_tenancy::Permission::ContentWork][..],
                "material_policy_set" => &[jt_tenancy::Permission::ContentWork][..],
                "post_templates" => &[jt_tenancy::Permission::ContentWork][..],
                "post_render" => &[jt_tenancy::Permission::ContentWork][..],
                "brand_get" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::ContentManage,
                ][..],
                "brand_set" => &[jt_tenancy::Permission::ContentManage][..],
                "project_publication" => &[jt_tenancy::Permission::SocialWork][..],
                "post_requests" => &[jt_tenancy::Permission::SocialWork][..],
                "posts_propose" => &[jt_tenancy::Permission::SocialWork][..],
                "posts_list" => &[jt_tenancy::Permission::SocialWork][..],
                "posting_policy_set" => &[jt_tenancy::Permission::SocialWork][..],
                "weekly_summary" => &[jt_tenancy::Permission::SocialWork][..],
                "slot_get" => &[jt_tenancy::Permission::SocialWork][..],
                "slot_cancel" => &[jt_tenancy::Permission::SocialWork][..],
                "tiktok_metrics" => &[jt_tenancy::Permission::SocialWork][..],
                "project_schedule" => &[jt_tenancy::Permission::SocialManage][..],
                "tiktok_posting" => &[jt_tenancy::Permission::SocialManage][..],
                "tiktok_post" => &[jt_tenancy::Permission::SocialManage][..],
                "adsets_list" => &[jt_tenancy::Permission::AdsWork][..],
                "adset_bind" => &[jt_tenancy::Permission::AdsWork][..],
                "budget_move" => &[jt_tenancy::Permission::AdsManage][..],
                "overview" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork,
                    jt_tenancy::Permission::MaterialsWork,
                    jt_tenancy::Permission::SocialManage,
                    jt_tenancy::Permission::AdsManage,
                    jt_tenancy::Permission::BudgetManage
                ][..],
                "pending" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork,
                    jt_tenancy::Permission::MaterialsWork,
                    jt_tenancy::Permission::SocialManage,
                    jt_tenancy::Permission::AdsManage,
                    jt_tenancy::Permission::BudgetManage
                ][..],
                "learned" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork,
                    jt_tenancy::Permission::MaterialsWork
                ][..],
                "ledger" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork,
                    jt_tenancy::Permission::MaterialsWork
                ][..],
                "ledger_export" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork,
                    jt_tenancy::Permission::MaterialsWork
                ][..],
                "judgment_record" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork
                ][..],
                "trend_record" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork
                ][..],
                "hypothesis_propose" => &[
                    jt_tenancy::Permission::ContentWork,
                    jt_tenancy::Permission::SocialWork,
                    jt_tenancy::Permission::AdsWork
                ][..],
                "brake" => &[
                    jt_tenancy::Permission::SocialManage,
                    jt_tenancy::Permission::AdsManage,
                    jt_tenancy::Permission::BudgetManage
                ][..],
                "approve" => &[
                    jt_tenancy::Permission::SocialManage,
                    jt_tenancy::Permission::AdsManage
                ][..],
                _ => panic!("unexpected Studio tool {action}"),
            }
        );
        // Parse both real implementations: a route-table entry alone is insufficient.
        // The same application function must be called by each actual handler.
        let tool_source = if action.starts_with("project_") {
            &project_mcp
        } else {
            &mcp
        };
        for file in if row.mcp_only {
            vec![tool_source]
        } else {
            vec![&http, tool_source]
        } {
            let handlers = functions(file);
            let handler = handlers.iter().find(|f| f.sig.ident == *action).unwrap();
            // `<action>_of` is the same read, narrowed to one calendar.
            let narrowed = format!("{action}_of");
            assert!(
                calls(handler).iter().any(|n| n == action || *n == narrowed),
                "missing service dispatch: {action}"
            );
        }
    }
    // The panel's own rows: a route whose handler calls the service, and no tool at all.
    for action in PANEL_ONLY {
        let row = CATALOG
            .iter()
            .find(|r| r.id == format!("studio.{action}"))
            .unwrap();
        assert!(jt_panel_http::ROUTES.contains(&row.panel_route.unwrap()));
        let handlers = functions(&http);
        let handler = handlers.iter().find(|f| f.sig.ident == *action).unwrap();
        assert!(
            calls(handler).iter().any(|n| n == action),
            "missing service dispatch: {action}"
        );
        assert!(functions(&mcp).iter().all(|f| f.sig.ident != *action));
        assert!(registry.iter().all(|t| t.use_case != row.id));
    }
}
fn write_args(w: &scenarios::world::World) -> Vec<(&'static str, Value)> {
    let id = w.f.slot.id;
    let h = w.f.arm.key.hypothesis_id;
    vec![
        (
            "project_create",
            json!({"request_key":"project","title":"Production","brief":"Prepare real material"}),
        ),
        (
            "project_update",
            json!({"project_id":id,"expected_revision":1,"brief":"Revised"}),
        ),
        (
            "project_materials",
            json!({"project_id":id,"expected_revision":1,"add":[w.material().id]}),
        ),
        (
            "project_request",
            json!({"project_id":id,"expected_revision":1,"request_key":"project-request","text":"Upload a source"}),
        ),
        (
            "project_request_update",
            json!({"project_id":id,"request_id":id,"expected_revision":1,"status":"dismissed"}),
        ),
        (
            "project_publication",
            json!({"project_id":id,"output_id":id,"slot_id":id,"expected_revision":1}),
        ),
        (
            "project_schedule",
            json!({"project_id":id,"output_id":id,"expected_revision":1,"request_key":"project-schedule","hypothesis_id":h,"material_ids":[w.material().id]}),
        ),
        (
            "brake",
            json!({"engaged":true,"lane":null,"expected_revision":0}),
        ),
        (
            "approve",
            json!({"target":{"slot":id},"expected_revision":1}),
        ),
        (
            "slot_cancel",
            json!({"slot_id":id,"expected_revision":1,"reason":"test"}),
        ),
        (
            "trend_record",
            json!({"hypothesis_id":h,"channel":"x","summary":"observed","source_url":null,"observed_at":"2026-01-01T00:00:00Z","request_key":"trend"}),
        ),
        (
            "hypothesis_propose",
            json!({"title":"new","segment_key":"all","angle":"help","channel":"x","metric":"reply","prior_confidence":0.5,"cadence":{}}),
        ),
        (
            "file_upload",
            json!({"filename":"a.png","mime":"image/png","request_key":"file","content":{"kind":"bytes_base64","data":"iVBORw0KGgpzbW9rZQ=="}}),
        ),
        (
            "file_upload_link",
            json!({"filename":"a.png","mime":"image/png","request_key":"link"}),
        ),
        (
            "piece_submit",
            json!({"slot_id":id,"expected_revision":1,"request_key":"piece","text":"test","media":[],"adaptations":{},"subject":{"kind":"generic"}}),
        ),
        (
            "judgment_record",
            json!({"hypothesis_id":h,"evidence_ids":[jt_studio::MeasurementId::new_v7()],"text":"observed","request_key":"judgment"}),
        ),
        (
            "adset_bind",
            json!({"hypothesis_id":h,"arm_id":w.f.arm.id,"capability_id":w.f.slot.capability_id,"adset_id":"external","request_key":"bind"}),
        ),
        (
            "budget_move",
            json!({"binding_id":jt_studio::AdSetBindingId::new_v7(),"daily_budget_minor":1,"currency":"TRY","request_key":"budget"}),
        ),
        (
            "olay_create",
            json!({"request_key":"olay","kind":"workshop","title":"Atölye","starts_on":"2026-11-16","ends_on":"2026-11-16"}),
        ),
        (
            "olay_update",
            json!({"olay_id":w.material().olay_id(),"expected_revision":1,"title":"Atölye"}),
        ),
        (
            "material_add",
            json!({"request_key":"material","file_id":w.material().file_id,"origin":{"kind":"real"},"genel":true}),
        ),
        (
            "material_tag",
            json!({"material_id":w.material().id,"expected_revision":1,"doors":[]}),
        ),
        (
            "material_rights",
            json!({"material_id":w.material().id,"expected_revision":1,"given_by":"Test"}),
        ),
        (
            "material_analysis_retry",
            json!({"material_id":w.material().id,"expected_revision":1}),
        ),
        (
            "material_analysis_claim",
            json!({"material_id":w.material().id,"expected_revision":1}),
        ),
        (
            "material_analysis_complete",
            json!({"material_id":w.material().id,"expected_revision":1,"claim_token":"test","description":"test","labels":[],"date_source":"unknown"}),
        ),
        (
            "material_analysis_fail",
            json!({"material_id":w.material().id,"expected_revision":1,"claim_token":"test","error_code":"test"}),
        ),
        (
            "material_production_claim",
            json!({"production_id":id,"expected_revision":1}),
        ),
        (
            "material_production_complete",
            json!({"production_id":id,"expected_revision":1,"claim_token":"test","output_material_id":w.material().id}),
        ),
        (
            "material_production_fail",
            json!({"production_id":id,"expected_revision":1,"claim_token":"test","error_code":"test"}),
        ),
        (
            "shoot_request",
            json!({"request_key":"shoot","text":"Ürün fotoğrafı yükle"}),
        ),
        (
            "shoot_resolve",
            json!({"request_id":jt_studio::ShootRequestId::new_v7(),"status":"done"}),
        ),
        ("shoot_plan", json!({"day":"2026-11-02"})),
        (
            "post_render",
            json!({"request_key":"render","role":"cover","variant":"full_bottom",
                "texts":{"heading":"Örnek başlık"},"photos":{"photo":{"material_id":w.material().id}}}),
        ),
        (
            "brand_set",
            json!({"tokens":{"background":"#f5f5f3","ink":"#171a1f","accent":"#f2b83c",
                "muted":"#555b66","heading_font":"figtree","body_font":"figtree"},
                "expected_revision":0}),
        ),
        (
            "posts_propose",
            json!({"request_id":jt_studio::PackageRequestId::new_v7(),"request_key":"package",
                "posts":[{"format":"feed_post","capability_id":w.f.slot.capability_id,
                    "publish_at":"2026-11-01T09:00:00Z","material_ids":[w.material().id],
                    "subject":{"kind":"generic"},"hypothesis_id":h}]}),
        ),
    ]
}
#[tokio::test]
async fn every_studio_write_reaches_shared_execution_gate() {
    let registry = jt_mcp::registry();
    for inactive in [false, true] {
        let w = scenarios::world::world().await;
        if inactive {
            let mut r = w.uow.platform().await.unwrap();
            r.workspace_set_status(
                w.f.ws,
                WorkspaceStatus::Suspended,
                "test status transition",
                &jt_ledger::Actor::System {
                    component: "test".into(),
                },
            )
            .await
            .unwrap();
            r.commit().await.unwrap();
        } else {
            w.archive().await;
        }
        let before = w.uow.snapshot();
        let args = write_args(&w);
        let actual = set(args.iter().map(|(a, _)| *a));
        let expected = set(registry
            .iter()
            .filter(|t| t.use_case.starts_with("studio.") && t.risk != Risk::Read)
            .map(|t| t.use_case.strip_prefix("studio.").unwrap()));
        assert_eq!(actual, expected, "exercise every write, including new rows");
        for (action, args) in args {
            // An exempt write runs without a strategy: only the status check refuses it.
            if !inactive && EXEMPT.contains(&action) {
                continue;
            }
            let tool = registry
                .iter()
                .find(|t| t.use_case == format!("studio.{action}"))
                .unwrap();
            // Call the dispatcher directly: deliberately bypass the MCP middleware gate.
            let mut agent_ctx = w.ctx.clone();
            if (action.starts_with("material_analysis_") && action != "material_analysis_retry")
                || action.starts_with("material_production_")
            {
                let connection_id = jt_tenancy::AgentConnectionId::new_v7();
                let user_id = match w.ctx.actor {
                    jt_ledger::Actor::Human { user_id } => user_id,
                    _ => panic!("fixture expects a human"),
                };
                agent_ctx.actor = jt_ledger::Actor::Agent {
                    connection_id,
                    user_id,
                };
                agent_ctx.agent_connection_id = Some(connection_id);
            }
            let e = (tool.run)(&w.d, &agent_ctx, args).await.unwrap_err();
            assert_eq!(
                e.code,
                if inactive {
                    ErrorCode::WorkspaceInactive
                } else {
                    ErrorCode::StrategyRequired
                },
                "{action}: {e:?}"
            );
        }
        // The panel-only write, the TikTok posting screen's publish button, meets the same gate.
        let e = tiktok::tiktok_post(
            &w.d,
            &w.ctx,
            tiktok::TiktokPostInput {
                slot_id: w.f.slot.id,
                expected_revision: 1,
                post: serde_json::from_value(json!({
                    "title": "test",
                    "privacy_level": "SELF_ONLY",
                    "allow_comment": false,
                    "allow_duet": false,
                    "allow_stitch": false,
                    "disclose_commercial": false,
                    "your_brand": false,
                    "branded_content": false,
                }))
                .unwrap(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(
            e.code,
            if inactive {
                ErrorCode::WorkspaceInactive
            } else {
                ErrorCode::StrategyRequired
            },
            "tiktok_post: {e:?}"
        );
        // So does releasing a slot's caption findings, a human's decision on the slot.
        let e = materials::gate::material_check_release(
            &w.d,
            &w.ctx,
            serde_json::from_value(json!({
                "slot_id": w.f.slot.id, "expected_revision": 1, "digest": "0".repeat(64),
            }))
            .unwrap(),
        )
        .await
        .unwrap_err();
        assert_eq!(
            e.code,
            if inactive {
                ErrorCode::WorkspaceInactive
            } else {
                ErrorCode::StrategyRequired
            },
            "material_check_release: {e:?}"
        );
        // The posting policy, a human's, is not strategy (design 2026-11-19 D12): it is set
        // without a frame, and only an inactive workspace refuses it.
        let saved = social::posts::posting_policy_set(&w.d, &w.ctx, Default::default()).await;
        if inactive {
            assert_eq!(
                saved.unwrap_err().code,
                ErrorCode::WorkspaceInactive,
                "posting_policy_set"
            );
        } else {
            saved.expect("posting_policy_set needs no frame");
        }
        // The library's panel-only writes, a human's decisions, meet the status check alone.
        if inactive {
            use jt_app::usecases::materials::library;
            let m = w.material();
            let at = |extra: Value| {
                let mut v = json!({"material_id":m.id,"expected_revision":1});
                v.as_object_mut()
                    .unwrap()
                    .extend(extra.as_object().unwrap().clone());
                v
            };
            fn parse<T: serde::de::DeserializeOwned>(v: Value) -> T {
                serde_json::from_value(v).unwrap()
            }
            let refusals = [
                library::olay_confirm(
                    &w.d,
                    &w.ctx,
                    parse(json!({"olay_id":m.olay_id(),"expected_revision":1})),
                )
                .await
                .map(|_| ()),
                library::material_permission(
                    &w.d,
                    &w.ctx,
                    parse(at(json!({"permission":"shareable"}))),
                )
                .await
                .map(|_| ()),
                library::material_free(&w.d, &w.ctx, parse(at(json!({"free":true}))))
                    .await
                    .map(|_| ()),
                library::material_bind(
                    &w.d,
                    &w.ctx,
                    parse(at(json!({"binding":{"kind":"genel"}}))),
                )
                .await
                .map(|_| ()),
                library::material_delete(&w.d, &w.ctx, parse(at(json!({"confirm":true}))))
                    .await
                    .map(|_| ()),
                library::calendar_set(
                    &w.d,
                    &w.ctx,
                    parse(json!({"key":"yilbasi","year":2026,"name":"New Year","kind":"season","enabled":false})),
                )
                .await
                .map(|_| ()),
                library::material_policy_set(&w.d, &w.ctx, Default::default())
                    .await
                    .map(|_| ()),
            ];
            for e in refusals {
                assert_eq!(e.unwrap_err().code, ErrorCode::WorkspaceInactive);
            }
        }
        // Nothing else is written: only the posting policy, saved without a frame.
        let after = w.uow.snapshot();
        let written: Vec<&str> = after.ledger[before.ledger.len()..]
            .iter()
            .map(|e| e.entry.action.as_str())
            .collect();
        let expected: &[&str] = if inactive {
            &[]
        } else {
            &["studio.posting_policy.set"]
        };
        assert_eq!(written, expected);
        assert_eq!(after.studio.slots, before.studio.slots);
        assert!(after.studio.approvals.is_empty());
        assert!(w.ads.calls().is_empty());
    }
}
#[tokio::test]
async fn no_publication_or_budget_move_without_chain() {
    let w = scenarios::world::world().await;
    let (b, m) = w.paid().await;
    for input in [
        w.execution(),
        jt_app::usecases::studio::chain::ExecutionInput {
            chain: m.chain,
            capability_id: b.capability_id,
            target: jt_app::ports::studio::ApprovalTarget::BudgetMove(m.id),
            expected_revision: 1,
        },
    ] {
        for field in 0..4 {
            let mut forged = input.clone();
            match field {
                0 => forged.chain.workspace_id = WorkspaceId::new_v7(),
                1 => forged.chain.born_version_id = jt_strategy::StrategyVersionId::new_v7(),
                2 => forged.chain.hypothesis_id = jt_strategy::HypothesisId::new_v7(),
                _ => forged.chain.arm_id = jt_studio::ArmId::new_v7(),
            }
            assert!(
                dispatch_execution::<(), _, _>(&w.d, forged, |_| async {
                    panic!("forged chain reached provider")
                })
                .await
                .is_err()
            );
        }
    }
}
#[tokio::test]
async fn studio_execution_jobs_enforce_status_strategy_and_brake() {
    for blocked in ["status", "strategy", "brake"] {
        let (w, x) = scenarios::publishing_world().await;
        w.paid().await;
        match blocked {
            "status" => {
                let mut r = w.uow.platform().await.unwrap();
                r.workspace_set_status(
                    w.f.ws,
                    WorkspaceStatus::Suspended,
                    "test status transition",
                    &jt_ledger::Actor::System {
                        component: "test".into(),
                    },
                )
                .await
                .unwrap();
                r.commit().await.unwrap();
            }
            "strategy" => w.archive().await,
            _ => {
                w.brake(true, None, 0).await;
            }
        }
        let before = w.uow.snapshot().studio.slots.len();
        for job in [Job::StudioPlan, Job::StudioPublish, Job::StudioControl] {
            job.run(&w.d, FIXED_NOW).await;
        }
        assert_eq!(scenarios::sends(&x), 0, "{blocked}");
        assert!(
            w.ads.calls().iter().all(|c| !matches!(
                c,
                ConnectorCall::SetDailyBudget { .. }
                    | ConnectorCall::SetAdStatus {
                        status: jt_app::ports::connectors::AdStatus::Active,
                        ..
                    }
            )),
            "{blocked}"
        );
        assert_eq!(w.uow.snapshot().studio.slots.len(), before);
    }
    // Positive control: default policy permits publication, without human consent (K8).
    let (w, x) = scenarios::publishing_world().await;
    x.push_publish(Ok(scenarios::receipt()));
    assert_eq!(Job::StudioPublish.run(&w.d, FIXED_NOW).await.changed, 1);
    assert!(w.uow.snapshot().studio.approvals.is_empty());
}
#[tokio::test]
async fn studio_historical_jobs_use_evidence_authorization() {
    scenarios::historical_jobs().await;
}
#[tokio::test]
async fn studio_cleanup_job_keeps_evidence_after_archive() {
    scenarios::cleanup_after_archive().await;
}

/// The growth studio's own code: the ground in `studio/`, and the modules that stand on it. Of
/// advertising only the sets and the budget: the campaign book reserves in its own way.
fn of_the_growth_studio(path: &std::path::Path) -> bool {
    let path = path.to_string_lossy();
    [
        "studio/",
        "materials/",
        "content/",
        "social/",
        "results",
        "ads/sets.rs",
        "ads/budget.rs",
    ]
    .iter()
    .any(|own| path.contains(&format!("/usecases/{own}")))
}

#[test]
fn studio_has_no_ai_media_or_trend_provider() {
    // Positive dependency allowlist: an unknown SDK fails, regardless of its marketing name.
    // `sha2` fingerprints the content studio's edit documents (design 2026-11-29 §3.4, §5.3).
    assert_eq!(
        direct_deps("jt_studio"),
        set([
            "jt_strategy",
            "jt_capability",
            "jt_tenancy",
            "jt_ledger",
            "serde",
            "serde_json",
            "sha2",
            "thiserror",
            "time",
            "uuid",
            "url"
        ])
        .into_iter()
        .map(str::to_owned)
        .collect()
    );
    let connector = syntax("crates/jt_app/src/ports/connectors.rs");
    let traits: BTreeSet<_> = connector
        .items
        .iter()
        .filter_map(|i| {
            if let syn::Item::Trait(t) = i {
                Some(t.ident.to_string())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        traits,
        [
            "Connector",
            "Publisher",
            "PlatformAppConfig",
            "SmsSender",
            "MessagingSender",
            "MailSender",
            "MailboxPoller",
            "DeliveryReports",
            "Telephony",
            "ConsentSync",
            "InsightsReader",
            "AdBudgetWriter",
            "AdCampaignWriter",
            "LeadGenFetcher",
            "OAuthProvider",
            // Replies, moderation and polls on public items (comments):
            // plan 2026-10-30-inbox-comments-marketplace-plan.md, task F4.
            "PublicSurface",
            "PublicPoller",
            // The read-back of TikTok's direct message conversations (`inbox::tiktok`).
            "ChatReader",
            // Won sales reported back to the ad platform (`ads::conversions`).
            "ConversionReporter",
            "ConnectorRegistry"
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    );
    for (file, source) in rust_sources_in(&workspace_dir().join("crates/jt_app"))
        .into_iter()
        .filter(|(p, _)| of_the_growth_studio(p))
    {
        let ast = syn::parse_file(&source).unwrap();
        for f in functions(&ast) {
            for call in calls(f) {
                assert!(
                    !["fetch_lead", "installations", "generate", "scrape_trends"]
                        .contains(&call.as_str()),
                    "{}: {call}",
                    file.display()
                );
            }
        }
    }
}
#[test]
fn no_paid_creation_api() {
    let ast = syntax("crates/jt_app/src/ports/connectors.rs");
    let ad = ast
        .items
        .iter()
        .find_map(|i| {
            if let syn::Item::Trait(t) = i {
                (t.ident == "AdBudgetWriter").then_some(t)
            } else {
                None
            }
        })
        .unwrap();
    let methods: BTreeSet<_> = ad
        .items
        .iter()
        .filter_map(|i| {
            if let syn::TraitItem::Fn(f) = i {
                Some(f.sig.ident.to_string())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        methods,
        [
            "list_adsets",
            "set_daily_budget",
            "insights",
            "set_status",
            "account_context",
            "adset_insights",
            "resolve_adset"
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    );
    // Product catalog's exhaustive 41-name assertion above precludes creation/setup tools.
}
/// Jeeta builds ad campaigns itself (design 2026-11-10 B11), in one place: only the campaign
/// builder calls the provider's creation port, and what it builds is activated only after the
/// campaign's budget was held against every limit.
#[test]
fn only_the_campaign_builder_creates_at_the_ad_platform() {
    const CREATION: [&str; 6] = [
        "create_campaign",
        "create_adset",
        "create_creative",
        "create_ad",
        "create_lead_form",
        "upload_image",
    ];
    let mut sites = BTreeSet::new();
    for (file, source) in rust_sources_in(&workspace_dir().join("crates/jt_app"))
        .into_iter()
        .filter(|(p, _)| p.to_string_lossy().contains("/src/"))
    {
        let ast = syn::parse_file(&source).unwrap();
        for f in functions(&ast) {
            for call in calls(f) {
                if CREATION.contains(&call.as_str()) {
                    sites.insert(
                        file.strip_prefix(workspace_dir())
                            .unwrap()
                            .to_string_lossy()
                            .to_string(),
                    );
                }
            }
        }
    }
    assert_eq!(
        sites,
        BTreeSet::from(["crates/jt_app/src/usecases/ads/build.rs".to_owned()]),
        "a provider object is created by the campaign builder alone"
    );
    let ast = syntax("crates/jt_app/src/usecases/ads/build.rs");
    let funcs = functions(&ast);
    let activate = funcs
        .iter()
        .find(|f| f.sig.ident == "activate")
        .expect("the builder activates what it built");
    assert!(
        calls(activate).iter().any(|c| c == "check_money"),
        "activation holds the campaign's budget against every limit first"
    );
    // Opening, approving and planning commit money: each asks the same gate.
    let ast = syntax("crates/jt_app/src/usecases/ads/mod.rs");
    let funcs = functions(&ast);
    for name in ["campaign_open", "campaign_approve", "campaign_resume"] {
        let f = funcs
            .iter()
            .find(|f| f.sig.ident == name)
            .unwrap_or_else(|| panic!("missing ads::{name}"));
        assert!(
            calls(f).iter().any(|c| c == "check_money"),
            "ads::{name} commits money without the gate"
        );
    }
    let ast = syntax("crates/jt_app/src/usecases/ads/plan.rs");
    let funcs = functions(&ast);
    let submit = funcs
        .iter()
        .find(|f| f.sig.ident == "plan_submit")
        .expect("ads::plan::plan_submit");
    assert!(calls(submit).iter().any(|c| c == "check_money"));
}
#[tokio::test]
async fn only_learning_updates_derived_confidence() {
    let mut writers = BTreeSet::new();
    for (file, source) in rust_sources_in(&workspace_dir().join("crates/jt_app"))
        .into_iter()
        .filter(|(p, _)| p.to_string_lossy().contains("/usecases/"))
    {
        let ast = syn::parse_file(&source).unwrap();
        for f in functions(&ast) {
            for call in calls(f) {
                if ["apply_learning", "set_derived_confidence"].contains(&call.as_str()) {
                    writers.insert((
                        file.strip_prefix(workspace_dir()).unwrap().to_path_buf(),
                        f.sig.ident.to_string(),
                        call,
                    ));
                }
            }
        }
    }
    assert_eq!(
        writers,
        BTreeSet::from([(
            "crates/jt_app/src/usecases/results/measure.rs".into(),
            "record".into(),
            "apply_learning".into()
        )])
    );
    let (mut w, x) = scenarios::publishing_world().await;
    x.push_publish(Ok(scenarios::receipt()));
    publish::publish_due(&w.d, w.f.ws).await.unwrap();
    w.d.clock = Arc::new(jt_testkit::fakes::FixedClock(
        FIXED_NOW + time::Duration::days(1),
    ));
    scenarios::metrics(&x);
    results::measure::measure_due(&w.d, w.f.ws).await.unwrap();
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut h = r.hypotheses().list(w.current).await.unwrap().remove(0);
    assert_eq!(h.derived_confidence, Some(0.4));
    h.derived_confidence = Some(0.99);
    h.prior_confidence = 0.8;
    r.hypotheses().upsert(w.current, h).await.unwrap();
    r.commit().await.unwrap();
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let h = r.hypotheses().list(w.current).await.unwrap().remove(0);
    assert_eq!(h.derived_confidence, Some(0.4));
    assert_eq!(h.prior_confidence, 0.8);
}
#[tokio::test]
async fn connector_spend_cannot_bypass_hard_caps() {
    let (w, x) = scenarios::publishing_world().await;
    let (b, _) = w.paid().await;
    let error = sets::budget_move(
        &w.d,
        &w.ctx,
        sets::BudgetMoveInput {
            binding_id: b.id,
            daily_budget_minor: 100001,
            currency: "TRY".into(),
            request_key: "over-cap".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::BudgetCap);
    assert!(
        w.ads
            .calls()
            .iter()
            .all(|c| !matches!(c, ConnectorCall::SetDailyBudget { .. }))
    );
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut c = r
        .capabilities()
        .find(w.f.slot.capability_id)
        .await
        .unwrap()
        .unwrap();
    c.policy.spend_cap_minor = Some(0);
    r.capabilities().update(c).await.unwrap();
    r.commit().await.unwrap();
    assert_eq!(
        publish::publish_due(&w.d, w.f.ws)
            .await
            .unwrap_err()
            .details["reason"],
        "unknown_unit_price"
    );
    assert_eq!(scenarios::sends(&x), 0);
    jt_testkit::studio_contract::reservations_are_atomic_and_settlement_is_idempotent(&w.uow).await;
}

// Supporting structural rule: every production connector write site has an explicitly audited
// owner and a reservation path. Runtime cap/refusal/concurrency tests above check behavior.
fn spend_sites(source: &str) -> BTreeSet<(String, String)> {
    let ast = syn::parse_file(source).unwrap();
    let mut sites = BTreeSet::new();
    for f in functions(&ast) {
        for name in calls(f) {
            // `schedule` leaves a post with its platform's own scheduler (design 2026-11-10
            // §7.3): a write that publishes, as `publish` is. `call_tool` creates an order in a
            // workspace's own shop (the automatic replies' orders).
            if [
                "publish",
                "schedule",
                "set_daily_budget",
                "send",
                "send_text",
                "call_tool",
            ]
            .contains(&name.as_str())
            {
                sites.insert((f.sig.ident.to_string(), name));
            }
        }
    }
    sites
}
#[test]
fn all_connector_write_sites_have_reservation_paths() {
    let mut found = BTreeSet::new();
    for (file, source) in rust_sources_in(&workspace_dir().join("crates/jt_app")) {
        for (owner, operation) in spend_sites(&source) {
            found.insert((
                file.strip_prefix(workspace_dir())
                    .unwrap()
                    .to_string_lossy()
                    .to_string(),
                owner,
                operation,
            ));
        }
    }
    let mut status_sites = BTreeSet::new();
    for (file, source) in rust_sources_in(&workspace_dir().join("crates/jt_app"))
        .into_iter()
        .filter(|(p, _)| of_the_growth_studio(p))
    {
        let ast = syn::parse_file(&source).unwrap();
        for f in functions(&ast) {
            if calls(f).iter().any(|n| n == "set_status") {
                status_sites.insert((
                    file.file_name().unwrap().to_string_lossy().to_string(),
                    f.sig.ident.to_string(),
                ));
            }
        }
    }
    assert_eq!(
        status_sites,
        BTreeSet::from([("control.rs".into(), "reconcile_one".into())]),
        "ad activation is a spend path; only the reserved resume/safety-pause path may write status"
    );
    let expected = BTreeSet::from([
        (
            "crates/jt_app/src/usecases/social/publish.rs".into(),
            "publish_due".into(),
            "publish".into(),
        ),
        (
            "crates/jt_app/src/usecases/social/publish.rs".into(),
            "hold_ahead".into(),
            "schedule".into(),
        ),
        (
            "crates/jt_app/src/usecases/ads/sets.rs".into(),
            "dispatch_move".into(),
            "set_daily_budget".into(),
        ),
        (
            "crates/jt_app/src/usecases/inbox/replies/dispatch.rs".into(),
            "send_step".into(),
            "send".into(),
        ),
        (
            "crates/jt_app/src/usecases/inbox/replies/dispatch.rs".into(),
            "send_step".into(),
            "send_text".into(),
        ),
        // The owner's email notices: free mail through the workspace's own mailbox, capped per
        // rolling day where they are queued (`queue_in` counts them, below).
        (
            "crates/jt_app/src/usecases/inbox/notices.rs".into(),
            "send_one".into(),
            "send".into(),
        ),
        // The weekly account: free mail through the platform's account mailbox, one week's to at
        // most `MAX_RECIPIENTS` people, claimed on the studio control record before it is sent;
        // and a published post's problem, once per post, claimed in the ledger.
        (
            "crates/jt_app/src/usecases/social/weekly_report.rs".into(),
            "mail_all".into(),
            "send".into(),
        ),
        // The automatic replies' orders: an order draft in the workspace's own shop, capped per
        // shop and local day where the order is decided (`decide` counts them, below), and by
        // the one order per journey.
        (
            "crates/jt_app/src/usecases/inbox/autoreply/orders.rs".into(),
            "ask_shop".into(),
            "call_tool".into(),
        ),
        // A password reset link: free mail through the platform's own account mailbox, capped
        // per user and in total per rolling hour where it is asked for (`count_created_since`,
        // below).
        (
            "crates/jt_app/src/usecases/auth.rs".into(),
            "request_password_reset".into(),
            "send".into(),
        ),
        // An email verification link: free mail through the platform's own account mailbox, at
        // most one per user per cooldown and capped in total per rolling hour where it is stored
        // (`count_sent_since` in `register_once` and `resend_verification`, below).
        (
            "crates/jt_app/src/usecases/auth.rs".into(),
            "mail_verification_link".into(),
            "send".into(),
        ),
        // A module's runner: a call to the workspace's own MCP tool, at most `MAX_PER_RUN` of
        // the records waiting for the module per run (`waiting_for`), each sent once: it is
        // marked in the same step (`mark`), and an unknown outcome is marked too.
        (
            "crates/jt_app/src/usecases/flow_run.rs".into(),
            "run_workspace".into(),
            "call_tool".into(),
        ),
        // A module's attached source: one call of a tool of the workspace's own MCP source per
        // agent request, never retried, only while a person keeps it attached to the module the
        // agent may work (`working`, then the map's own `graph`).
        (
            "crates/jt_app/src/usecases/flow_context.rs".into(),
            "source_call".into(),
            "call_tool".into(),
        ),
        // A service a connected tool provides: one call of the tool a person named, per call
        // asked, never retried: `answer_by_tool` takes the call under its lock (`take`) before it
        // is made, so a second run finds it taken.
        (
            "crates/jt_app/src/usecases/services.rs".into(),
            "ask_tool".into(),
            "call_tool".into(),
        ),
    ]);
    assert_eq!(
        found, expected,
        "a new connector spend site needs a hard-cap proof"
    );
    for (file, function, required) in [
        ("social/publish.rs", "publish_due", "reserve_metered"),
        ("social/publish.rs", "hold_ahead", "reserve_metered"),
        ("ads/sets.rs", "dispatch_move", "reserve_connector_spend"),
        (
            "studio/control.rs",
            "reconcile_one",
            "reserve_connector_spend",
        ),
        ("inbox/replies/dispatch.rs", "send_step", "claim"),
        // The inbox names the module that spends (a campaign's step, else the inbox).
        ("inbox/replies/dispatch.rs", "claim", "reserve_metered_for"),
        ("inbox/notices.rs", "queue_in", "count_since"),
        ("inbox/autoreply/orders.rs", "decide", "orders_since"),
        ("inbox/autoreply/orders.rs", "decide", "order_insert"),
        ("auth.rs", "request_password_reset", "count_created_since"),
        ("auth.rs", "register_once", "count_sent_since"),
        ("auth.rs", "resend_verification", "count_sent_since"),
        ("flow_run.rs", "run_workspace", "waiting_for"),
        ("flow_run.rs", "run_workspace", "mark"),
        ("flow_context.rs", "source_call", "working"),
        ("flow_context.rs", "source_call", "graph"),
        ("flow_context.rs", "source_call", "not_called_off"),
        ("services.rs", "answer_by_tool", "take"),
    ] {
        let ast = syntax(&format!("crates/jt_app/src/usecases/{file}"));
        let funcs = functions(&ast);
        let f = funcs
            .iter()
            .find(|f| f.sig.ident == function)
            .unwrap_or_else(|| panic!("missing {file}::{function}"));
        assert!(
            calls(f).iter().any(|c| c == required),
            "{file}::{function} bypasses {required}"
        );
    }
}
#[test]
fn structural_spend_rule_detects_injected_helpers_and_ignores_comments() {
    assert!(
        spend_sites("// fn fake() { x.publish(); }\nfn safe() { let s = \"x.publish()\"; }")
            .is_empty()
    );
    let injected = spend_sites(
        "async fn helper(c: &Connector) { c.publish().await; c.set_daily_budget().await; }",
    );
    assert_eq!(
        injected,
        BTreeSet::from([
            ("helper".into(), "publish".into()),
            ("helper".into(), "set_daily_budget".into())
        ])
    );
}

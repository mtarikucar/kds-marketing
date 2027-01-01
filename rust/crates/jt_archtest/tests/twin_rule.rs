//! The twin rule (spec §4.5, B8): every use case in the catalog has a panel route unless it is
//! `mcp_only`, and an MCP tool unless it is `panel_only` (never both: a use case has at least one
//! surface); the panel's route table and the MCP registry expose exactly the catalog, no more and
//! no less.

use std::collections::BTreeSet;

use jt_app::catalog::{CATALOG, by_mcp_tool};

/// Routes the panel serves that are not use cases: the health check, and the site's public page of
/// modules, which speaks for no workspace (agents read the same offers with `showcase.list`).
const INFRASTRUCTURE_ROUTES: &[(&str, &str)] = &[("GET", "/healthz"), ("GET", "/blog/modules/")];

/// Catalog panel routes not served yet: a use case may enter the catalog before its route, while
/// a plan lands it in steps. Each entry must still be unserved, so serving one fails this test
/// until it is dropped from here. Empty: every catalog route is served (M1b Task 8 served the
/// connection routes).
const NOT_YET_SERVED: &[(&str, &str)] = &[];

#[test]
fn panel_routes_table_matches_catalog() {
    for uc in CATALOG {
        assert_eq!(
            uc.panel_route.is_some(),
            !uc.mcp_only,
            "use case `{}`: a panel route exactly when it is not MCP-only",
            uc.id
        );
    }
    for route in INFRASTRUCTURE_ROUTES {
        assert!(
            jt_panel_http::ROUTES.contains(route),
            "infrastructure route {route:?} is no longer served; drop it from the exclusions"
        );
    }
    for route in NOT_YET_SERVED {
        assert!(
            !jt_panel_http::ROUTES.contains(route),
            "{route:?} is served now; drop it from NOT_YET_SERVED"
        );
        assert!(
            CATALOG.iter().any(|uc| uc.panel_route == Some(*route)),
            "{route:?} is in NOT_YET_SERVED but not in the catalog"
        );
    }

    let served: BTreeSet<(&str, &str)> = jt_panel_http::ROUTES
        .iter()
        .copied()
        .filter(|route| !INFRASTRUCTURE_ROUTES.contains(route))
        .collect();
    let catalog: BTreeSet<(&str, &str)> = CATALOG
        .iter()
        .filter_map(|uc| uc.panel_route)
        .filter(|route| !NOT_YET_SERVED.contains(route))
        .collect();

    let unserved: Vec<_> = catalog.difference(&served).collect();
    let undescribed: Vec<_> = served.difference(&catalog).collect();
    assert!(
        unserved.is_empty(),
        "catalog panel routes missing from jt_panel_http::ROUTES: {unserved:?}"
    );
    assert!(
        undescribed.is_empty(),
        "jt_panel_http::ROUTES entries no catalog use case describes: {undescribed:?}"
    );
}

#[test]
fn mcp_registry_matches_catalog() {
    for uc in CATALOG {
        assert_eq!(
            uc.mcp_tool.is_some(),
            !uc.panel_only,
            "use case `{}`: an MCP tool exactly when it is not panel-only",
            uc.id
        );
        assert!(
            !(uc.panel_only && uc.mcp_only),
            "use case `{}` is both panel-only and MCP-only: it has no surface",
            uc.id
        );
    }

    let specs = jt_mcp::registry();
    let registered: BTreeSet<&str> = specs.iter().map(|s| s.name).collect();
    assert_eq!(registered.len(), specs.len(), "no tool is registered twice");
    // Tools the registry does not define yet; it checks each is still undefined.
    let catalog: BTreeSet<&str> = CATALOG
        .iter()
        .filter_map(|uc| uc.mcp_tool)
        .filter(|tool| !jt_mcp::NOT_YET_DEFINED.contains(tool))
        .collect();
    assert_eq!(registered, catalog, "MCP registry and catalog tools differ");

    for spec in &specs {
        let uc = by_mcp_tool(spec.name)
            .unwrap_or_else(|| panic!("tool `{}` is not in the catalog", spec.name));
        assert_eq!(
            spec.use_case, uc.id,
            "tool `{}` runs `{}`, but the catalog gives it to `{}`",
            spec.name, spec.use_case, uc.id
        );
    }
}

/// The MCP tools the registry defines, by domain: 15 from M0 (`agent`, `workspace`, `team`,
/// `roles`, `api_keys`, `agents`, `ledger`), 10 `strategy`, 19 `capability` and `budget` from
/// M1a, 3 `work`: 47; then M1b adds the three edits of Task 4b (`jeeta_capability_update`,
/// capability +1; `jeeta_budget_items_update` and `jeeta_budget_items_retire`, budget +2), the 7
/// `connector` tools (six from Task 8 and `jeeta_connector_hooks` from Task 9; the eighth
/// connection use case, completing an OAuth flow, is the panel's callback only) and the 3
/// `events` tools: 60. Inbox adds 46 and Studio operations add 18, giving 124; billing evidence adds one (125);
/// the PBX call policy (`jeeta_connector_set_pbx_policy`, connector +1) gives 126; the six
/// `calls` tools of voice V0 give 132; the agent's turns on a call of voice V1 (`listen`, `say`,
/// `transfer`) give 135; the five `devices` tools of the device bridge (D1-T6: `list`, `observe`,
/// `act`, `command_get`, `commands`) give 140; the six `inbox.public` tools of public items
/// (F7: `public_hide`, `public_delete`, `public_mark_handled`,
/// `public_report`, `public_approve`, `public_discard`, inbox +6) give 146; the thirteen twins
/// of the Studio materials library (spec 2026-11-03 §5.2: olays, materials, a slot's
/// materials, the calendar, the shoot list) give 159; olay-driven publishing's four twins
/// (spec 2026-11-03 §14.3: the post requests, a request's proposal, the posts, the weekly
/// summary) give 163; the 12 `prospects` tools of the pool (leads L1-T6) give 175; the playbook
/// (`prospects` +1) and the five `research` tools of leads L2 give 181; promotion (`prospects`
/// +1), the five `distribution` tools and `jeeta_inbox_people_set_kind` (`inbox` +1) of leads L3
/// give 188; the pool's report (`prospects` +1, leads L4-T6) gives 189; the 18 `outreach` tools
/// of leads L4-T7 give 207; eleven material intelligence and production tools give 218;
/// nine production-project tools give 231; four declarative module tools give 231; dropping the
/// four commission tools (2026-11-10, `inbox` -4) gives 231; the two `social` tools that give
/// a finished content version its time (design 2026-11-10 §7) give 233, the two that read the
/// social accounts 235, and dropping the lane approval's `jeeta_studio_policy_set` (`studio`
/// -1: the approval that remains is each connection's own, design B35) gives 234. The count
/// stood at 244 when `jeeta_inbox_public_report` left with the marketplace module (owner
/// decision 2026-11-12, `inbox` -1: no surface takes reports): 243. The knowledge base's read
/// (`jeeta_strategy_knowledge_get`, design 2026-11-19 §5.1, `strategy` +1) gives 245, and the
/// agents' side of it (`frame_apply`, `note_claim`, `note_file`, `note_release`,
/// `proposal_create`, §5.1, `strategy` +5) 250. A shop's order template for the automatic
/// replies' orders (`jeeta_connector_set_shop_order`, `connector` +1) adds one, and the two that
/// read a connected account's own posts for the brand scan (`jeeta_social_own_posts`,
/// `own_post_image`, `social` +2) give 255. Opening a message's file (`jeeta_inbox_message_media`,
/// `inbox` +1) gives 260. The content studio's seven agent tools (design 2026-11-29 §10.1,
/// `content` +7) give 267. The design module's six (`design` +6: a part's versions, checks,
/// files and the way to the workshop) give 273. The module graph's four (`flow` +4: the map, a
/// module's records, putting one down and marking one) give 277; setting a runner (a connected
/// MCP tool called with a module's inbox, `flow` +1) gives 278. The sales and order module's
/// eight (`sales` +8) and the one approval record's three (`approvals` +3) give 289; the
/// ideas module's five (`ideas` +5) and the past-results module's five (`results` +5) give 299.
/// One own post in depth and the account's audience (`jeeta_social_own_post`, `audience`,
/// `social` +2) give 301. What an ad agent reads and sets beyond a campaign (a breakdown, the
/// placement check, the account's placement controls and its audiences, `ads` +6) gives 307.
/// A message's original (`jeeta_inbox_message_original`, `inbox` +1) and the second look at a
/// scheduled post (`jeeta_social_post_check`, `social` +1) came next, then the reviews and the
/// reports (`jeeta_results_reviews`, `review_get`, `review_open`, `review_write`, `results` +4),
/// and what the ideas are planned from (`jeeta_ideas_board` and its `_put` and `_decide`, +3).
/// The modules businesses offer one another (`showcase` +15) came after them.
/// The services and the jobs (`flow` +6: `service_save`, `_provide`, `_ask`, `_answer`, `jobs`,
/// `job_cancel`) came next.
/// Then the saved views of the map (`flow` +1: `view_save`).
/// Then what passes through the map (`flow` +1: `pieces`).
/// Then how the showcase grows (`showcase` +1: `numbers`).
/// The panel's own steps for an agent (`jeeta_panel_steps`, `_read` and `_do`, `panel` +3).
/// Written out, so a tool added or dropped without updating the
/// documentation (the README lists them) fails here.
const MCP_TOOLS_BY_DOMAIN: &[(&str, usize)] = &[
    ("agent", 2),
    ("workspace", 3),
    ("modules", 16),
    ("code", 11),
    ("billing", 1),
    ("team", 4),
    ("roles", 4),
    ("api_keys", 4),
    ("agents", 1),
    ("ledger", 1),
    ("strategy", 9),
    ("capability", 16),
    ("budget", 7),
    ("work", 3),
    ("connector", 9),
    ("calls", 39),
    ("devices", 7),
    ("prospects", 15),
    ("research", 5),
    ("design", 6),
    ("sales", 10),
    ("showcase", 19),
    ("approvals", 3),
    ("ideas", 12),
    ("results", 10),
    ("flow", 20),
    ("distribution", 5),
    ("outreach", 18),
    ("events", 3),
    ("inbox", 66),
    ("studio", 61),
    ("content", 12),
    ("social", 11),
    ("ads", 21),
    ("panel", 3),
];

#[test]
fn the_registry_holds_exactly_the_documented_tools() {
    let specs = jt_mcp::registry();
    assert_eq!(specs.len(), 437);
    let total: usize = MCP_TOOLS_BY_DOMAIN.iter().map(|(_, n)| n).sum();
    assert_eq!(total, 437);
    for (domain, expected) in MCP_TOOLS_BY_DOMAIN {
        let prefix = format!("jeeta_{domain}_");
        let found = specs.iter().filter(|s| s.name.starts_with(&prefix)).count();
        assert_eq!(found, *expected, "tools named {prefix}*");
    }
    // Every catalog tool is defined.
    assert!(jt_mcp::NOT_YET_DEFINED.is_empty());
    let catalog = CATALOG.iter().filter(|uc| uc.mcp_tool.is_some()).count();
    assert_eq!(catalog, 437);
}

/// These MCP-only use cases are agent workflows without a panel route.
#[test]
fn agent_workflows_are_mcp_only() {
    let mcp_only: Vec<&str> = CATALOG
        .iter()
        .filter(|uc| uc.mcp_only)
        .map(|uc| uc.id)
        .collect();
    assert_eq!(
        mcp_only.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            // A person opens the copy itself in the panel.
            "modules.copy_do",
            // An agent proposes an ad campaign; a person opens one in the panel.
            "ads.campaign_propose",
            "work.checkin",
            // An agent reads a due review's numbers and writes its words; people read it.
            "results.review_open",
            "results.review_write",
            // What the map attaches to a module, for the agent that works it.
            "flow.module_context",
            "flow.source_call",
            // Where an agent sits and what its seat holds.
            "agents.seat",
            "studio.material_analysis_claim",
            "studio.material_analysis_complete",
            "studio.material_analysis_fail",
            // An agent sends a file on its own machine to a single-use link.
            "studio.file_upload_link",
            "studio.material_production_claim",
            "studio.material_production_complete",
            "studio.material_production_fail",
            // The agents' side of the knowledge base (design 2026-11-19 §5.1).
            "strategy.frame_apply",
            "strategy.note_claim",
            "strategy.note_file",
            "strategy.note_release",
            "strategy.proposal_create",
            // An agent's second look at a scheduled post; a person reads it in the calendar.
            "social.post_check",
            // A connected account's own posts, read for the brand scan.
            "social.own_posts",
            "social.own_post_image",
            "social.own_post",
            "social.audience",
            "ads.breakdown",
            "ads.placement_check",
            "ads.placement_controls_get",
            "ads.placement_controls_set",
            "ads.audiences_list",
            "ads.audience_create",
            "ads.signals_check",
            "ads.test_set",
            "ads.test_read",
            "ads.test_close",
            // Comment rules: keyword, private reply, funnel.
            "inbox.comment_rules.due",
            "inbox.community.check",
            "inbox.ad_share.record",
            // An idea's hook, its library and the lowest score before production.
            "ideas.hook_score",
            "ideas.hooks",
            "ideas.hook_rule_set",
            // Composed posts: an agent renders; the brand tokens have no panel form yet.
            "studio.post_templates",
            "studio.post_render",
            "studio.brand_get",
            "studio.brand_set",
            // The content studio's agent writes (design 2026-11-29 §10.1).
            "content.edit_plan",
            "content.render_add",
            "content.run_record",
            "content.models_declare",
            // The panel's own steps, for an agent (docs/adr/0003).
            "panel.steps",
            "panel.read",
            "panel.do",
        ])
    );
}

/// These operations explicitly demand confirmation in addition to permission checks.
#[test]
fn destructive_confirmation_tools_are_explicitly_listed() {
    let tools = jt_mcp::registry();
    let confirmed: BTreeSet<_> = tools
        .iter()
        .filter(|tool| {
            tool.input_schema.as_value()["properties"]
                .get("confirm")
                .is_some()
        })
        .map(|tool| {
            assert_eq!(
                tool.risk,
                jt_app::catalog::Risk::Destructive,
                "{}",
                tool.name
            );
            assert_eq!(
                tool.input_schema.as_value()["properties"]["confirm"]["type"],
                "boolean"
            );
            tool.name
        })
        .collect();
    assert_eq!(
        confirmed,
        BTreeSet::from([
            "jeeta_capability_retire",
            "jeeta_budget_items_retire",
            "jeeta_inbox_merges_undo",
            "jeeta_inbox_people_erase",
            "jeeta_prospects_do_not_contact",
            "jeeta_prospects_erase",
            "jeeta_inbox_public_delete",
        ])
    );
}

#[test]
fn activation_is_panel_only_without_mcp_schema_or_handler() {
    let row = jt_app::catalog::find("billing.activate").unwrap();
    assert!(row.panel_only);
    assert_eq!(row.panel_route, Some(("POST", "/api/billing/activate")));
    assert!(row.mcp_tool.is_none());
    assert!(by_mcp_tool("jeeta_billing_activate").is_none());
    assert!(
        !jt_mcp::registry().iter().any(
            |tool| tool.name == "jeeta_billing_activate" || tool.use_case == "billing.activate"
        )
    );
}

#[test]
fn the_voice_bridge_surface_has_no_mcp_tool() {
    for id in [
        "calls.bridge.register",
        "calls.bridge.commands",
        "calls.bridge.events",
        "calls.bridge.recording",
    ] {
        let row = jt_app::catalog::find(id).unwrap();
        assert!(row.panel_only && row.mcp_tool.is_none(), "{id}");
        assert!(
            row.panel_route
                .is_some_and(|(_, path)| path.starts_with("/api/voice/bridge/")),
            "{id}"
        );
    }
    assert!(
        jt_mcp::registry().iter().all(
            |tool| !tool.use_case.starts_with("calls.bridge.") && !tool.name.contains("bridge")
        )
    );
}

#[test]
fn the_device_bridge_surface_has_no_mcp_tool() {
    let ids = [
        "devices.bridge.register",
        "devices.bridge.commands",
        "devices.bridge.results",
        "devices.bridge.files",
    ];
    for id in ids {
        let row = jt_app::catalog::find(id).unwrap();
        assert!(row.panel_only && row.mcp_tool.is_none(), "{id}");
        assert!(
            row.panel_route
                .is_some_and(|(_, path)| path.starts_with("/api/devices/bridge/")),
            "{id}"
        );
    }
    // Those four are the whole of it.
    let surface: Vec<&str> = CATALOG
        .iter()
        .filter(|row| row.id.starts_with("devices.bridge."))
        .map(|row| row.id)
        .collect();
    assert_eq!(surface, ids);
    assert!(
        jt_mcp::registry()
            .iter()
            .all(|tool| !tool.use_case.starts_with("devices.bridge."))
    );
}

#[test]
fn operational_health_is_operator_only_and_process_probes_have_no_catalog_rows() {
    let row = jt_app::catalog::find("ops.health").unwrap();
    assert!(row.panel_only && row.mcp_tool.is_none());
    assert_eq!(row.panel_route, Some(("GET", "/api/platform/health")));
    assert_eq!(CATALOG.len(), 577);
    for path in ["/readyz", "/metrics"] {
        assert!(
            CATALOG
                .iter()
                .all(|r| r.panel_route.is_none_or(|(_, p)| p != path))
        );
        assert!(jt_panel_http::static_files::is_reserved(path));
    }
    assert!(
        jt_mcp::registry()
            .iter()
            .all(|r| !r.name.starts_with("jeeta_ops_"))
    );
}

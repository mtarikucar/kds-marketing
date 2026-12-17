//! The tool registry against the use-case catalog: one tool per catalog row with an MCP tool,
//! named and described as the catalog says.

use std::collections::BTreeSet;

use jt_app::catalog::{CATALOG, Risk};
use jt_mcp::{NOT_YET_DEFINED, ToolSpec, registry, registry_with, risk_tag};
use jt_tenancy::Permission;
use serde_json::Value;

const TOOLS: &[&str] = &[
    "jeeta.content.olay_view",
    "jeeta.content.area_claim",
    "jeeta.content.area_progress",
    "jeeta.content.area_release",
    "jeeta.content.area_deliver",
    "jeeta.content.studio_get",
    "jeeta.content.edit_plan",
    "jeeta.content.edit_command",
    "jeeta.content.render_add",
    "jeeta.content.run_record",
    "jeeta.content.models_declare",
    "jeeta.content.models_list",
    "jeeta.social.version_schedule",
    "jeeta.social.versions_waiting",
    "jeeta.social.accounts_list",
    "jeeta.social.account_get",
    "jeeta.social.own_posts",
    "jeeta.social.own_post_image",
    "jeeta.studio.adsets_list",
    "jeeta.studio.adset_bind",
    "jeeta.studio.budget_move",
    "jeeta.studio.learned",
    "jeeta.studio.judgment_record",
    "jeeta.studio.file_upload",
    "jeeta.studio.file_upload_link",
    "jeeta.studio.piece_submit",
    "jeeta.studio.pending",
    "jeeta.studio.slot_get",
    "jeeta.studio.slot_cancel",
    "jeeta.studio.trend_record",
    "jeeta.studio.hypothesis_propose",
    "jeeta.studio.overview",
    "jeeta.studio.ledger",
    "jeeta.studio.ledger_export",
    "jeeta.studio.brake",
    "jeeta.studio.approve",
    "jeeta.studio.project_schedule",
    "jeeta.studio.project_list",
    "jeeta.studio.project_create",
    "jeeta.studio.project_get",
    "jeeta.studio.project_update",
    "jeeta.studio.project_materials",
    "jeeta.studio.project_request",
    "jeeta.studio.project_request_update",
    "jeeta.studio.project_publication",
    "jeeta.studio.olays_list",
    "jeeta.studio.olay_get",
    "jeeta.studio.olay_create",
    "jeeta.studio.olay_update",
    "jeeta.studio.materials_list",
    "jeeta.studio.material_get",
    "jeeta.studio.material_intelligence_list",
    "jeeta.studio.material_production_list",
    "jeeta.studio.material_production_claim",
    "jeeta.studio.post_templates",
    "jeeta.studio.post_render",
    "jeeta.studio.brand_get",
    "jeeta.studio.brand_set",
    "jeeta.studio.material_production_complete",
    "jeeta.studio.material_production_fail",
    "jeeta.studio.material_intelligence_get",
    "jeeta.studio.material_preview",
    "jeeta.studio.material_analysis_retry",
    "jeeta.studio.material_analysis_claim",
    "jeeta.studio.material_analysis_complete",
    "jeeta.studio.material_analysis_fail",
    "jeeta.studio.material_add",
    "jeeta.studio.material_tag",
    "jeeta.studio.slot_materials",
    "jeeta.studio.calendar_list",
    "jeeta.studio.shoot_list",
    "jeeta.studio.shoot_request",
    "jeeta.studio.shoot_resolve",
    "jeeta.studio.post_requests",
    "jeeta.studio.posts_propose",
    "jeeta.studio.posts_list",
    "jeeta.studio.weekly_summary",
    "jeeta.inbox.pending",
    "jeeta.inbox.context",
    "jeeta.inbox.conversations_list",
    "jeeta.inbox.conversations_get",
    "jeeta.inbox.messages_list",
    "jeeta.inbox.message_media",
    "jeeta.inbox.take_over",
    "jeeta.inbox.hand_to_agent",
    "jeeta.inbox.snooze",
    "jeeta.inbox.unsnooze",
    "jeeta.inbox.close",
    "jeeta.inbox.reply",
    "jeeta.inbox.consent_record",
    "jeeta.inbox.consent_list",
    "jeeta.inbox.suppressions_add",
    "jeeta.inbox.suppressions_remove",
    "jeeta.inbox.send",
    "jeeta.inbox.email_settings_get",
    "jeeta.inbox.email_settings_set",
    "jeeta.inbox.quotes_send",
    "jeeta.inbox.quotes_accept",
    "jeeta.inbox.quotes_list",
    "jeeta.inbox.appointments_book",
    "jeeta.inbox.appointments_cancel",
    "jeeta.inbox.appointments_held",
    "jeeta.inbox.public_hide",
    "jeeta.inbox.public_delete",
    "jeeta.inbox.public_mark_handled",
    "jeeta.inbox.public_approve",
    "jeeta.inbox.public_discard",
    "jeeta.inbox.people_search",
    "jeeta.inbox.people_get",
    "jeeta.inbox.people_create",
    "jeeta.inbox.people_set_kind",
    "jeeta.inbox.people_erase",
    "jeeta.inbox.identities_add",
    "jeeta.inbox.journeys_open",
    "jeeta.inbox.events_report",
    "jeeta.inbox.lost_reasons_list",
    "jeeta.inbox.lost_reasons_set",
    "jeeta.inbox.journeys_get",
    "jeeta.inbox.journeys_assign_owner",
    "jeeta.inbox.status_labels_set",
    "jeeta.inbox.merges_list",
    "jeeta.inbox.merges_apply",
    "jeeta.inbox.merges_undo",
    "jeeta.inbox.merges_refuse",
    "jeeta.inbox.tasks_create",
    "jeeta.inbox.tasks_complete",
    "jeeta.inbox.tasks_list",
    "jeeta.inbox.notes_add",
    "jeeta.agent.whoami",
    "jeeta.agent.seat",
    "jeeta.billing.report_payment",
    "jeeta.modules.list",
    "jeeta.modules.install",
    "jeeta.modules.update",
    "jeeta.modules.remove",
    "jeeta.workspace.info",
    "jeeta.team.list",
    "jeeta.team.invite",
    "jeeta.team.set_role",
    "jeeta.team.remove",
    "jeeta.roles.list",
    "jeeta.roles.create",
    "jeeta.roles.update",
    "jeeta.roles.delete",
    "jeeta.api_keys.create",
    "jeeta.api_keys.list",
    "jeeta.api_keys.revoke",
    "jeeta.agents.list",
    "jeeta.ledger.list",
    "jeeta.strategy.get",
    "jeeta.strategy.knowledge_get",
    "jeeta.strategy.frame_apply",
    "jeeta.strategy.note_claim",
    "jeeta.strategy.note_file",
    "jeeta.strategy.note_release",
    "jeeta.strategy.proposal_create",
    "jeeta.strategy.start_consultation",
    "jeeta.strategy.record",
    "jeeta.strategy.write_section",
    "jeeta.strategy.set_hypotheses",
    "jeeta.strategy.submit",
    "jeeta.strategy.approve",
    "jeeta.strategy.archive",
    "jeeta.strategy.list_versions",
    "jeeta.strategy.consultation",
    "jeeta.capability.list",
    "jeeta.capability.get",
    "jeeta.capability.declare",
    "jeeta.capability.update",
    "jeeta.capability.verify",
    "jeeta.capability.mark_unreachable",
    "jeeta.capability.set_policy",
    "jeeta.capability.retire",
    "jeeta.capability.link_budget",
    "jeeta.capability.unlink_budget",
    "jeeta.capability.groups_list",
    "jeeta.capability.groups_create",
    "jeeta.capability.groups_rename",
    "jeeta.capability.groups_delete",
    "jeeta.capability.groups_add_member",
    "jeeta.capability.groups_remove_member",
    "jeeta.budget.items_list",
    "jeeta.budget.items_create",
    "jeeta.budget.items_update",
    "jeeta.budget.items_retire",
    "jeeta.budget.spend_record",
    "jeeta.budget.spend_list",
    "jeeta.budget.breakdown",
    "jeeta.ads.campaigns_list",
    "jeeta.ads.campaign_get",
    "jeeta.ads.campaign_propose",
    "jeeta.ads.campaign_claim",
    "jeeta.ads.campaign_release",
    "jeeta.ads.plan_submit",
    "jeeta.ads.campaign_move",
    "jeeta.ads.campaign_pause",
    "jeeta.ads.ad_preview",
    "jeeta.work.pending",
    "jeeta.work.checkin",
    "jeeta.work.set_checkin_interval",
    "jeeta.connector.start_oauth",
    "jeeta.connector.confirm_assets",
    "jeeta.connector.set_credentials",
    "jeeta.connector.probe",
    "jeeta.connector.health",
    "jeeta.connector.reconnect",
    "jeeta.connector.hooks",
    "jeeta.connector.set_pbx_policy",
    "jeeta.connector.set_shop_order",
    "jeeta.calls.policy_get",
    "jeeta.calls.policy_set",
    "jeeta.calls.place",
    "jeeta.calls.get",
    "jeeta.calls.list",
    "jeeta.calls.end",
    "jeeta.calls.listen",
    "jeeta.calls.say",
    "jeeta.calls.transfer",
    "jeeta.devices.list",
    "jeeta.devices.observe",
    "jeeta.devices.act",
    "jeeta.devices.command_get",
    "jeeta.devices.commands",
    "jeeta.devices.chat_send",
    "jeeta.devices.pair_approve",
    "jeeta.prospects.playbook",
    "jeeta.prospects.check",
    "jeeta.prospects.create",
    "jeeta.prospects.update",
    "jeeta.prospects.list",
    "jeeta.prospects.get",
    "jeeta.prospects.score",
    "jeeta.prospects.decide",
    "jeeta.prospects.do_not_contact",
    "jeeta.prospects.dnc_lift",
    "jeeta.prospects.erase",
    "jeeta.prospects.settings_get",
    "jeeta.prospects.settings_set",
    "jeeta.prospects.promote",
    "jeeta.prospects.report",
    "jeeta.research.tasks_list",
    "jeeta.research.tasks_get",
    "jeeta.research.tasks_create",
    "jeeta.research.tasks_claim",
    "jeeta.research.tasks_close",
    "jeeta.design.list",
    "jeeta.design.get",
    "jeeta.design.version_save",
    "jeeta.design.recheck",
    "jeeta.design.file_upload",
    "jeeta.design.send",
    "jeeta.flow.graph",
    "jeeta.flow.records",
    "jeeta.flow.emit",
    "jeeta.flow.ack",
    "jeeta.flow.runner_set",
    "jeeta.flow.wire",
    "jeeta.flow.module_context",
    "jeeta.flow.source_call",
    "jeeta.distribution.get",
    "jeeta.distribution.rules_set",
    "jeeta.distribution.rep_set",
    "jeeta.distribution.assignments_list",
    "jeeta.distribution.backfill",
    "jeeta.outreach.templates_list",
    "jeeta.outreach.templates_save",
    "jeeta.outreach.templates_archive",
    "jeeta.outreach.campaigns_list",
    "jeeta.outreach.campaigns_get",
    "jeeta.outreach.campaigns_save",
    "jeeta.outreach.audience_preview",
    "jeeta.outreach.campaigns_launch",
    "jeeta.outreach.campaigns_approve",
    "jeeta.outreach.campaigns_control",
    "jeeta.outreach.enroll",
    "jeeta.outreach.enrollments_list",
    "jeeta.outreach.enrollments_stop",
    "jeeta.outreach.personalize",
    "jeeta.outreach.test_send",
    "jeeta.outreach.report",
    "jeeta.outreach.settings_get",
    "jeeta.outreach.settings_set",
    "jeeta.events.pending",
    "jeeta.events.ack",
    "jeeta.events.list",
];

#[test]
fn every_catalog_mcp_tool_is_registered_and_nothing_else() {
    // Every catalog tool is defined (M1b Task 8 defined the connection tools, Task 9 the hook
    // addresses and the inbound events).
    assert!(NOT_YET_DEFINED.is_empty());
    assert_eq!(TOOLS.len(), 285);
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
        let parts: Vec<&str> = name.split('.').collect();
        assert_eq!(parts.len(), 3, "{name} is jeeta.<domain>.<action>");
        assert_eq!(parts[0], "jeeta", "{name}");
        assert!(
            parts[1..]
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c == '_')),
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
        .find(|t| t.name == "jeeta.team.invite")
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
        .find(|t| t.name == "jeeta.agent.whoami")
        .unwrap();
    let extra = ToolSpec {
        name: "jeeta.demo.read",
        use_case: "demo.read",
        ..whoami.clone()
    };
    let all = registry_with(vec![extra]);
    assert_eq!(all.len(), TOOLS.len() + 1);
    assert_eq!(all.last().unwrap().name, "jeeta.demo.read");

    let taken = std::panic::catch_unwind(|| registry_with(vec![whoami]));
    assert!(taken.is_err(), "a duplicate tool name must be refused");
}

#[test]
fn strategy_tools_read_with_workspace_read_and_change_with_team_manage() {
    // Design 2026-11-19 §5.1: reading with workspace.read; the agents' side of the knowledge
    // base with a work permission (frame_apply with the one of each part, which its use case
    // checks); the consultation's changes, kept until the routines move, with team.manage.
    for spec in registry()
        .iter()
        .filter(|s| s.use_case.starts_with("strategy."))
    {
        let expected: &[Permission] = match spec.name {
            "jeeta.strategy.get"
            | "jeeta.strategy.knowledge_get"
            | "jeeta.strategy.list_versions"
            | "jeeta.strategy.consultation" => &[Permission::WorkspaceRead],
            "jeeta.strategy.frame_apply" => &[
                Permission::ContentWork,
                Permission::ProspectsWork,
                Permission::AdsWork,
            ],
            "jeeta.strategy.note_claim"
            | "jeeta.strategy.note_file"
            | "jeeta.strategy.note_release"
            | "jeeta.strategy.proposal_create" => jt_app::usecases::knowledge::WORK_PERMISSIONS,
            _ => &[Permission::TeamManage],
        };
        assert_eq!(spec.permissions, expected, "{}", spec.name);
        // The consultation's tools say they go (§5.1), first.
        if spec.permissions == [Permission::TeamManage]
            || matches!(
                spec.name,
                "jeeta.strategy.list_versions" | "jeeta.strategy.consultation"
            )
        {
            assert!(
                spec.description.starts_with(
                    "Retired soon: the strategy is the knowledge base now; read \
                     jeeta.strategy.knowledge_get and apply with jeeta.strategy.frame_apply."
                ),
                "{}",
                spec.description
            );
        }
    }
    let get = registry()
        .into_iter()
        .find(|t| t.name == "jeeta.strategy.get")
        .unwrap();
    // The old entry point is the knowledge base's compatibility projection (design 2026-11-19
    // §5.4): it says where the owner's words are and sends agents to knowledge_get.
    assert!(
        get.description
            .contains("Read the knowledge base in the shape older routines read the strategy")
            && get
                .description
                .contains("Prefer jeeta.strategy.knowledge_get."),
        "{}",
        get.description
    );
    let read = registry()
        .into_iter()
        .find(|t| t.name == "jeeta.strategy.knowledge_get")
        .unwrap();
    assert_eq!(read.risk, Risk::Read);
    assert!(
        read.description
            .contains("read this at the start of every run"),
        "{}",
        read.description
    );
    let archive = registry()
        .into_iter()
        .find(|t| t.name == "jeeta.strategy.archive")
        .unwrap();
    assert_eq!(archive.risk, Risk::Destructive);
    let schema = archive.input_schema.to_value();
    assert_eq!(schema["properties"]["confirm"]["type"], "boolean");
    assert_eq!(schema["required"], serde_json::json!(["version_id"]));
}

/// A hypothesis is read as `HypothesisInput`, whose every field has a default and whose `id` may
/// be null (a new hypothesis): the schema asks for no field and allows a null id, so a client
/// that validates against it sends what the use case accepts. The use case itself reports what a
/// hypothesis lacks as gaps.
#[test]
fn the_hypotheses_schema_requires_no_field_and_allows_a_null_id() {
    let set = registry()
        .into_iter()
        .find(|t| t.name == "jeeta.strategy.set_hypotheses")
        .unwrap();
    let schema = set.input_schema.to_value();
    assert_eq!(schema["required"], serde_json::json!(["hypotheses"]));
    let item = &schema["properties"]["hypotheses"]["items"];
    assert_eq!(item["type"], "object");
    assert!(item.get("required").is_none(), "{item}");
    assert_eq!(item["additionalProperties"], false);
    assert_eq!(
        item["properties"]["id"]["type"],
        serde_json::json!(["string", "null"])
    );
    let keys: BTreeSet<&str> = item["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        jt_strategy::HypothesisInput::KEYS.iter().copied().collect()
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
        if spec.name == "jeeta.budget.breakdown" {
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
            "jeeta.capability.list"
            | "jeeta.capability.get"
            | "jeeta.capability.verify"
            | "jeeta.capability.groups_list"
            | "jeeta.budget.items_list"
            | "jeeta.budget.spend_record"
            | "jeeta.budget.spend_list" => Permission::WorkspaceRead,
            "jeeta.budget.items_create"
            | "jeeta.budget.items_update"
            | "jeeta.budget.items_retire" => Permission::BudgetManage,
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
            "jeeta.capability.retire",
            "jeeta.capability.groups_delete",
            "jeeta.budget.items_retire",
        ])
    );

    let find = |name: &str| specs.iter().find(|s| s.name == name).unwrap();
    let declare = find("jeeta.capability.declare");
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

    let verify = find("jeeta.capability.verify");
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
    let retire = find("jeeta.capability.retire")
        .input_schema
        .clone()
        .to_value();
    assert_eq!(retire["properties"]["confirm"]["type"], "boolean");
    let create = find("jeeta.budget.items_create")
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
            "jeeta.capability.update",
            "capability_id",
            &["name", "description", "external_id"][..],
        ),
        (
            "jeeta.budget.items_update",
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
    let update = find("jeeta.capability.update");
    assert!(
        update
            .description
            .contains("resets its verification and drops its stored credentials"),
        "{}",
        update.description
    );
    let retire = find("jeeta.budget.items_retire")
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
        .find(|s| s.name == "jeeta.connector.start_oauth")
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
                "jeeta.work.pending",
                &[Permission::WorkspaceRead][..],
                Risk::Read
            ),
            (
                "jeeta.work.checkin",
                &[Permission::WorkspaceRead][..],
                Risk::Write
            ),
            (
                "jeeta.work.set_checkin_interval",
                &[Permission::TeamManage][..],
                Risk::Write
            ),
        ]
    );
    let find = |name: &str| specs.iter().find(|s| s.name == name).unwrap();
    // The check-in tells the agent that waking up is its own job (spec §4.2 rule 3).
    let checkin = find("jeeta.work.checkin");
    assert!(
        checkin.description.contains("on your own schedule"),
        "{}",
        checkin.description
    );
    let interval = find("jeeta.work.set_checkin_interval")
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
                "jeeta.connector.start_oauth",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta.connector.confirm_assets",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta.connector.set_credentials",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta.connector.probe",
                &[Permission::WorkspaceRead][..],
                Risk::Write
            ),
            (
                "jeeta.connector.health",
                &[Permission::WorkspaceRead][..],
                Risk::Read
            ),
            (
                "jeeta.connector.reconnect",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta.connector.hooks",
                &[Permission::CapabilitiesManage][..],
                Risk::Read
            ),
            (
                "jeeta.connector.set_pbx_policy",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta.connector.set_shop_order",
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
    let start = find("jeeta.connector.start_oauth");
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

    let confirm = find("jeeta.connector.confirm_assets")
        .input_schema
        .clone()
        .to_value();
    assert_eq!(
        required(&confirm),
        BTreeSet::from(["pending_id", "selected"])
    );

    // The credentials' shapes are named in the schema; X takes none.
    let set = find("jeeta.connector.set_credentials");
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
            "meta_token",
            "mcp_bearer"
        ])
    );
    assert_eq!(
        schema["allOf"][0]["then"]["required"],
        serde_json::json!(["capability_id"])
    );
    for name in ["jeeta.connector.probe", "jeeta.connector.reconnect"] {
        let schema = find(name).input_schema.clone().to_value();
        assert_eq!(
            required(&schema),
            BTreeSet::from(["capability_id"]),
            "{name}"
        );
    }
    // The hook addresses take no argument and say the tokens are the workspace's.
    let hooks = find("jeeta.connector.hooks");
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
                "jeeta.events.pending",
                &[Permission::WorkspaceRead][..],
                Risk::Read
            ),
            (
                "jeeta.events.ack",
                &[Permission::CapabilitiesManage][..],
                Risk::Write
            ),
            (
                "jeeta.events.list",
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
    let pending = find("jeeta.events.pending");
    assert!(requires_nothing(&pending), "{pending}");
    assert_eq!(pending["additionalProperties"], false);
    assert_eq!(
        properties(&pending),
        ["after_at", "after_id", "limit"].map(String::from).into()
    );
    assert_eq!(pending["properties"]["limit"]["maximum"], 200);
    let list = find("jeeta.events.list");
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
    let ack = find("jeeta.events.ack");
    assert_eq!(required(&ack), BTreeSet::from(["ids"]));
    assert_eq!(ack["properties"]["ids"]["minItems"], 1);
    assert_eq!(ack["properties"]["ids"]["maxItems"], 200);
}

//! The materials library's tools (spec 2026-11-03 §5.2, §8): their permissions, risks and
//! schemas, what they tell an agent about a human's decisions, that the human decisions have no
//! tool, and a round trip through them by an agent in a workspace with no approved strategy (D35).

use std::collections::BTreeMap;
use std::sync::Arc;

use jt_app::catalog::{CATALOG, GateMode, Risk};
use jt_app::ctx::Ctx;
use jt_app::gate::{NoStrategyYet, check_gate};
use jt_ledger::Actor;
use jt_tenancy::{Permission, SystemRole, WorkspaceStatus};
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{FIXED_NOW, InMemoryUow};
use serde_json::{Value, json};

/// Every library twin, with its risk and required arguments.
const TWINS: &[(&str, Risk, &[&str])] = &[
    ("olays_list", Risk::Read, &[]),
    ("olay_get", Risk::Read, &["olay_id"]),
    (
        "olay_create",
        Risk::Write,
        &["request_key", "kind", "title", "starts_on", "ends_on"],
    ),
    (
        "olay_update",
        Risk::Write,
        &["olay_id", "expected_revision"],
    ),
    ("materials_list", Risk::Read, &[]),
    ("material_get", Risk::Read, &["material_id"]),
    ("material_intelligence_list", Risk::Read, &[]),
    ("material_intelligence_get", Risk::Read, &["material_id"]),
    ("material_preview", Risk::Read, &["material_id"]),
    (
        "material_analysis_claim",
        Risk::Write,
        &["material_id", "expected_revision"],
    ),
    (
        "material_analysis_complete",
        Risk::Write,
        &[
            "material_id",
            "claim_token",
            "expected_revision",
            "description",
            "labels",
            "date_source",
        ],
    ),
    (
        "material_analysis_fail",
        Risk::Write,
        &[
            "material_id",
            "claim_token",
            "expected_revision",
            "error_code",
        ],
    ),
    (
        "material_analysis_retry",
        Risk::Write,
        &["material_id", "expected_revision"],
    ),
    ("material_production_list", Risk::Read, &[]),
    (
        "material_production_claim",
        Risk::Write,
        &["production_id", "expected_revision"],
    ),
    (
        "material_production_complete",
        Risk::Write,
        &[
            "production_id",
            "expected_revision",
            "claim_token",
            "output_material_id",
        ],
    ),
    (
        "material_production_fail",
        Risk::Write,
        &[
            "production_id",
            "expected_revision",
            "claim_token",
            "error_code",
        ],
    ),
    (
        "material_add",
        Risk::Write,
        &["request_key", "file_id", "origin"],
    ),
    (
        "material_tag",
        "material_rights",
        Risk::Write,
        &["material_id", "expected_revision"],
    ),
    ("slot_materials", Risk::Read, &["slot_id"]),
    ("calendar_list", Risk::Read, &[]),
    ("shoot_list", Risk::Read, &[]),
    ("shoot_request", Risk::Write, &["request_key", "text"]),
    ("shoot_resolve", Risk::Write, &["request_id", "status"]),
    ("shoot_plan", Risk::Write, &[]),
];

/// A human's decisions (D4): panel routes, never a tool.
const HUMAN_ONLY: &[&str] = &[
    "project_production",
    "olay_confirm",
    "material_permission",
    "material_intelligence_update",
    "material_production_request",
    "material_free",
    "material_bind",
    "material_delete",
    "calendar_set",
    "material_policy_set",
    "material_check_release",
    // Olay-driven publishing's posting policy (spec 2026-11-03 §14.3).
    "posting_policy_set",
    // A person's streamed upload (design 2026-11-29 §5.6.5); agents upload with `file_upload`.
    "file_stream",
    "file_stream_abort",
    // The link to the shoot page: an owner's or a manager's to give away.
    "shoot_link_get",
    "shoot_link_open",
    "shoot_link_close",
];

fn tools() -> BTreeMap<&'static str, jt_mcp::ToolSpec> {
    jt_mcp::registry()
        .into_iter()
        .filter(|t| t.name.starts_with("jeeta_studio_"))
        .map(|t| (t.name, t))
        .collect()
}

#[tokio::test]
async fn library_tools_listed_with_schemas_and_no_tool_for_a_humans_decision() {
    let tools = tools();
    for (action, risk, required) in TWINS {
        let name = format!("jeeta_studio_{action}");
        let tool = &tools[name.as_str()];
        assert_eq!(tool.use_case, format!("studio.{action}"), "{name}");
        assert_eq!(
            tool.permissions,
            if action.starts_with("material_production_") || *action == "calendar_list" {
                &[Permission::ContentWork][..]
            } else {
                &[Permission::MaterialsWork][..]
            },
            "{name}"
        );
        assert_eq!(tool.risk, *risk, "{name}");
        assert!(
            tool.description.ends_with(jt_mcp::risk_tag(*risk)),
            "{name}"
        );
        let schema = tool.input_schema.as_value();
        assert_eq!(schema["type"], "object", "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
        assert!(!schema.to_string().contains("$ref"), "{name}");
        assert_eq!(schema["required"], json!(required), "{name}");
        // Exempt from the strategy gate, not from the status check.
        let row = jt_app::catalog::find(&format!("studio.{action}")).unwrap();
        assert_eq!(row.gate, GateMode::Exempt, "{name}");
        let ws = jt_tenancy::WorkspaceId::new_v7();
        check_gate(row, WorkspaceStatus::Active, &NoStrategyYet, ws)
            .await
            .unwrap();
        assert!(
            check_gate(row, WorkspaceStatus::Suspended, &NoStrategyYet, ws)
                .await
                .is_err()
        );
    }
    for action in HUMAN_ONLY {
        let row = jt_app::catalog::find(&format!("studio.{action}")).unwrap();
        assert!(row.panel_only && row.mcp_tool.is_none(), "{action}");
        assert!(
            !tools.contains_key(format!("jeeta_studio_{action}").as_str()),
            "{action}"
        );
    }
    assert_eq!(
        CATALOG
            .iter()
            .filter(|r| r.id.starts_with("studio.") && r.panel_only)
            .count(),
        3 + HUMAN_ONLY.len()
    );
    // The schemas name the closed vocabularies.
    let add = tools["jeeta_studio_material_add"].input_schema.as_value();
    assert_eq!(
        add["properties"]["depicts"]["items"]["enum"],
        json!(["face", "name", "child", "client_logo", "corporate_ref"])
    );
    assert_eq!(
        add["properties"]["share"]["enum"],
        json!(["shareable", "not_shareable", "product_only", null])
    );
    let tag = tools["jeeta_studio_material_tag"].input_schema.as_value();
    assert_eq!(
        tag["properties"]["quality"]["enum"],
        json!(["publishable", "needs_crop", "unusable", null])
    );
    let complete = tools["jeeta_studio_material_analysis_complete"]
        .input_schema
        .as_value();
    assert_eq!(complete["properties"]["labels"]["maxItems"], 32);
    assert_eq!(
        complete["properties"]["date_source"]["enum"],
        json!(["unknown", "exif", "file_modified", "agent_inferred"])
    );
    for action in [
        "material_analysis_claim",
        "material_analysis_complete",
        "material_analysis_fail",
        "material_production_claim",
        "material_production_complete",
        "material_production_fail",
    ] {
        let row = jt_app::catalog::find(&format!("studio.{action}")).unwrap();
        assert!(row.mcp_only && row.panel_route.is_none());
    }
    // What a human decides, the agent is told.
    let says = |name: &str, words: &[&str]| {
        let text = tools[name].description;
        for word in words {
            assert!(text.contains(word), "{name}: {word}");
        }
    };
    says(
        "jeeta_studio_material_add",
        &[
            "jeeta_studio_file_upload",
            "a human's decision",
            "depicts",
            "olay_suggestions",
            "only while its depicts is []",
        ],
    );
    says(
        "jeeta_studio_olay_create",
        &["proposed", "owner or manager confirms", "never invent"],
    );
    says(
        "jeeta_studio_olay_update",
        &["proposed olays only", "owner_or_manager_human"],
    );
    says(
        "jeeta_studio_material_tag",
        "jeeta_studio_material_rights",
        &[
            "never remove them",
            "human_required",
            "clears that permission",
        ],
    );
    says("jeeta_studio_calendar_list", &["Only an owner or manager"]);
    says("jeeta_studio_shoot_resolve", &["closes_itself"]);
    says(
        "jeeta_studio_slot_materials",
        &["jeeta_studio_piece_submit", "anchor"],
    );
}

#[tokio::test]
async fn an_agent_builds_the_library_through_the_tools_without_a_strategy() {
    let uow = Arc::new(InMemoryUow::new());
    let mut deps = jt_testkit::fakes::deps(uow.clone());
    deps.files = Arc::new(MemoryFiles::default());
    let out = jt_app::usecases::auth::register(
        &deps,
        jt_app::usecases::auth::RegisterInput {
            email: "owner@materials.example".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "Materials".into(),
        },
    )
    .await
    .unwrap();
    let (ws, owner) = (out.me.current_workspace.unwrap(), out.me.user_id);
    jt_testkit::flows::activate_workspace(&deps, ws).await;
    let connection_id = jt_tenancy::AgentConnectionId::new_v7();
    let agent = Ctx {
        workspace_id: ws,
        actor: Actor::Agent {
            connection_id,
            user_id: owner,
        },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: Some(connection_id),
    };
    let tools = tools();
    let run = |name: &str, args: Value| {
        let tool = &tools[name];
        (tool.run)(&deps, &agent, args)
    };
    let png = "iVBORw0KGgpwb3N0ZXI=";
    let file = run(
        "jeeta_studio_file_upload",
        json!({"request_key":"poster","filename":"poster.png","mime":"image/png",
            "content":{"kind":"bytes_base64","data":png}}),
    )
    .await
    .unwrap();
    let olay = run(
        "jeeta_studio_olay_create",
        json!({"request_key":"workshop","kind":"workshop","title":"Kasım atölyesi",
            "starts_on":"2026-11-16","ends_on":"2026-11-16"}),
    )
    .await
    .unwrap();
    assert_eq!(olay["status"], "proposed");
    let added = run(
        "jeeta_studio_material_add",
        json!({"request_key":"poster","file_id":file["id"],"olay_id":olay["id"],
            "origin":{"kind":"ai_generated","generator":"codex"},"depicts":[],
            "share":"shareable","quality":"publishable","captured_at":"2026-11-16T07:00:00Z"}),
    )
    .await
    .unwrap();
    let material = &added["material"];
    assert_eq!(
        material["origin"],
        json!({"kind":"ai_generated","generator":"codex"})
    );
    assert_eq!(material["share"]["by"], Value::Null);
    assert_eq!(added["olay_suggestions"][0]["id"], olay["id"]);
    // A real material's permission is a human's.
    let refused = run(
        "jeeta_studio_material_add",
        json!({"request_key":"real","file_id":file["id"],"olay_id":olay["id"],
            "origin":{"kind":"real"},"share":"shareable"}),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.details["reason"], "owner_or_manager_human");
    let listed = run("jeeta_studio_materials_list", json!({"olay_id":olay["id"]}))
        .await
        .unwrap();
    assert_eq!(listed["materials"][0]["id"], material["id"]);
    let tagged = run(
        "jeeta_studio_material_tag",
        "jeeta_studio_material_rights",
        json!({"material_id":material["id"],"expected_revision":1,"product_groups":["figur"]}),
    )
    .await
    .unwrap();
    assert_eq!(tagged["tags"]["product_groups"], json!(["figur"]));
    let detail = run(
        "jeeta_studio_material_get",
        json!({"material_id":material["id"]}),
    )
    .await
    .unwrap();
    assert_eq!(detail["used_in"], json!([]));
    let updated = run(
        "jeeta_studio_olay_update",
        json!({"olay_id":olay["id"],"expected_revision":1,"place":"Moda"}),
    )
    .await
    .unwrap();
    assert_eq!(updated["place"], "Moda");
    let olays = run("jeeta_studio_olays_list", json!({})).await.unwrap();
    assert_eq!(olays["olays"][0]["materials"], 1);
    let got = run("jeeta_studio_olay_get", json!({"olay_id":olay["id"]}))
        .await
        .unwrap();
    assert_eq!(got["materials"][0]["material"]["id"], material["id"]);
    let asked = run(
        "jeeta_studio_shoot_request",
        json!({"request_key":"photo","text":"Atölyeden bir fotoğraf yükle"}),
    )
    .await
    .unwrap();
    assert_eq!(asked["key"], "agent:photo");
    let list = run("jeeta_studio_shoot_list", json!({})).await.unwrap();
    assert_eq!(list["requests"][0]["id"], asked["id"]);
    let done = run(
        "jeeta_studio_shoot_resolve",
        "jeeta_studio_shoot_plan",
        json!({"request_id":asked["id"],"status":"done"}),
    )
    .await
    .unwrap();
    assert_eq!(done["status"], "done");
    let calendar = run("jeeta_studio_calendar_list", json!({"year":2027}))
        .await
        .unwrap();
    assert_eq!(calendar["year"], 2027);
    assert_eq!(calendar["policy"]["lead_days"], 21);
    let slot = run(
        "jeeta_studio_slot_materials",
        json!({"slot_id":uuid::Uuid::from_u128(77)}),
    )
    .await
    .unwrap_err();
    assert_eq!(slot.code, jt_app::error::ErrorCode::NotFound);
    // Unknown arguments are refused.
    let e = run(
        "jeeta_studio_olays_list",
        json!({"status":"proposed","x":1}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Validation);
    let id = material["id"].clone();
    let public = run(
        "jeeta_studio_material_intelligence_get",
        json!({"material_id":id}),
    )
    .await
    .unwrap();
    assert_eq!(public["intelligence"]["status"], "pending");
    // An image is seen in the answer itself, beside the address: an agent whose network cannot
    // open the address still looks at it.
    let seen = run("jeeta_studio_material_preview", json!({"material_id":id}))
        .await
        .unwrap();
    assert!(seen["url"].as_str().unwrap().contains("files.example.com"));
    assert_eq!(seen["$image"]["mime_type"], material["mime"]);
    assert!(!seen["$image"]["data"].as_str().unwrap().is_empty());
    let batch = run("jeeta_studio_material_intelligence_list", json!({}))
        .await
        .unwrap();
    assert_eq!(batch["materials"][0]["material"]["id"], id);
    let claim = run(
        "jeeta_studio_material_analysis_claim",
        json!({"material_id":id,"expected_revision":2}),
    )
    .await
    .unwrap();
    assert_eq!(claim["intelligence"]["status"], "running");
    assert!(
        claim["preview"]["url"]
            .as_str()
            .unwrap()
            .contains("files.example.com")
    );
    let public = run(
        "jeeta_studio_material_intelligence_get",
        json!({"material_id":id}),
    )
    .await
    .unwrap();
    assert!(public.get("claim_token").is_none());
    assert!(public["intelligence"].get("lease").is_none());
    let second = run(
        "jeeta_studio_material_analysis_claim",
        json!({"material_id":id,"expected_revision":2}),
    )
    .await
    .unwrap_err();
    assert_eq!(second.code, jt_app::error::ErrorCode::Conflict);
    let failed=run("jeeta_studio_material_analysis_fail",json!({"material_id":id,"expected_revision":2,"claim_token":claim["claim_token"],"error_code":"unsupported_media"})).await.unwrap();
    assert_eq!(failed["intelligence"]["status"], "failed");
    run(
        "jeeta_studio_material_analysis_retry",
        json!({"material_id":id,"expected_revision":2}),
    )
    .await
    .unwrap();
    let claim = run(
        "jeeta_studio_material_analysis_claim",
        json!({"material_id":id,"expected_revision":2}),
    )
    .await
    .unwrap();
    let result=run("jeeta_studio_material_analysis_complete",json!({"material_id":id,"expected_revision":2,"claim_token":claim["claim_token"],"description":"A poster for the workshop","labels":["workshop"],"group_name":"Workshop posters","date_source":"unknown","quality":"publishable"})).await.unwrap();
    assert_eq!(result["intelligence"]["status"], "completed");
    assert_eq!(result["material"]["tags"]["labels"], json!(["workshop"]));
    assert_eq!(result["material"]["revision"], 3);
    // The adapter cannot grant permission to a human, a key without scope, or another tenant.
    let mut human = agent.clone();
    human.actor = Actor::Human { user_id: owner };
    human.agent_connection_id = None;
    let tool = &tools["jeeta_studio_material_analysis_claim"];
    assert_eq!(
        (tool.run)(
            &deps,
            &human,
            json!({"material_id":id,"expected_revision":3})
        )
        .await
        .unwrap_err()
        .code,
        jt_app::error::ErrorCode::Forbidden
    );
    let mut restricted = agent.clone();
    restricted.permissions.remove(&Permission::MaterialsWork);
    assert_eq!(
        (tools["jeeta_studio_material_intelligence_get"].run)(
            &deps,
            &restricted,
            json!({"material_id":id})
        )
        .await
        .unwrap_err()
        .code,
        jt_app::error::ErrorCode::Forbidden
    );
    let other = jt_app::usecases::auth::register(
        &deps,
        jt_app::usecases::auth::RegisterInput {
            email: "other@materials.example".into(),
            password: "correct horse battery".into(),
            display_name: "Other".into(),
            workspace_name: "Other".into(),
        },
    )
    .await
    .unwrap();
    let other_ws = other.me.current_workspace.unwrap();
    jt_testkit::flows::activate_workspace(&deps, other_ws).await;
    let mut foreign = agent.clone();
    foreign.workspace_id = other_ws;
    assert_eq!(
        (tools["jeeta_studio_material_preview"].run)(&deps, &foreign, json!({"material_id":id}))
            .await
            .unwrap_err()
            .code,
        jt_app::error::ErrorCode::NotFound
    );
    // A human requests production; the external agent claims, then reports an honest failure.
    let production=jt_app::usecases::studio::library::material_production_request(&deps,&human,serde_json::from_value(json!({"request_key":"crop","kind":"crop","instructions":"Square crop","sources":[{"material_id":id,"expected_revision":3}]})).unwrap()).await.unwrap();
    let listed = run(
        "jeeta_studio_material_production_list",
        json!({"source_material_id":id}),
    )
    .await
    .unwrap();
    assert_eq!(listed["productions"][0]["id"], json!(production.id));
    let claim = run(
        "jeeta_studio_material_production_claim",
        json!({"production_id":production.id,"expected_revision":1}),
    )
    .await
    .unwrap();
    assert_eq!(claim["production"]["revision"], 2);
    let wrong_output=run("jeeta_studio_material_production_complete",json!({"production_id":production.id,"expected_revision":2,"claim_token":claim["claim_token"],"output_material_id":id})).await.unwrap_err();
    assert_eq!(wrong_output.code, jt_app::error::ErrorCode::Conflict);
    let failed=run("jeeta_studio_material_production_fail",json!({"production_id":production.id,"expected_revision":2,"claim_token":claim["claim_token"],"error_code":"editing_unavailable"})).await.unwrap();
    assert_eq!(failed["status"], "failed");
    let production=jt_app::usecases::studio::library::material_production_request(&deps,&human,serde_json::from_value(json!({"request_key":"crop-success","kind":"crop","instructions":"Square crop","sources":[{"material_id":id,"expected_revision":3}]})).unwrap()).await.unwrap();
    let claim = run(
        "jeeta_studio_material_production_claim",
        json!({"production_id":production.id,"expected_revision":1}),
    )
    .await
    .unwrap();
    let file=run("jeeta_studio_file_upload",json!({"request_key":"derivative-file","filename":"crop.png","mime":"image/png","content":{"kind":"bytes_base64","data":"iVBORw0KGgpkZXJpdmF0aXZl"}})).await.unwrap();
    let output=run("jeeta_studio_material_add",json!({"request_key":"derivative","file_id":file["id"],"olay_id":olay["id"],"origin":{"kind":"ai_generated","generator":"fixture"},"depicts":[],"share":"shareable"})).await.unwrap();
    let complete=run("jeeta_studio_material_production_complete",json!({"production_id":production.id,"expected_revision":2,"claim_token":claim["claim_token"],"output_material_id":output["material"]["id"]})).await.unwrap();
    assert_eq!(complete["status"], "completed");
    assert_eq!(complete["output_material_id"], output["material"]["id"]);
    let output = run(
        "jeeta_studio_material_get",
        json!({"material_id":output["material"]["id"]}),
    )
    .await
    .unwrap();
    assert_eq!(output["material"]["share"], Value::Null);
}

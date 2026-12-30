//! The `jeeta_calls_*` tools (voice V0, V1): their permissions, risks, schemas and what they tell
//! an agent; one place → end round trip through the dispatcher with numbers masked; and the
//! shape of the agent's long-poll on its call.

use std::collections::BTreeMap;
use std::sync::Arc;

use jt_app::catalog::Risk;
use jt_app::ctx::Ctx;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::SendReceipt;
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{Credential, Provider};
use jt_ledger::Actor;
use jt_strategy::{Sections, StrategyVersion, StrategyVersionId, VersionStatus};
use jt_tenancy::{Permission, SystemRole};
use jt_testkit::fakes::{FIXED_NOW, InMemoryUow, ScriptedConnector, ScriptedRegistry};
use serde_json::{Value, json};

fn tools() -> BTreeMap<&'static str, jt_mcp::ToolSpec> {
    jt_mcp::registry()
        .into_iter()
        .filter(|t| t.name.starts_with("jeeta_calls_"))
        .map(|t| (t.name, t))
        .collect()
}

#[test]
fn calls_tools_have_their_permissions_risks_and_strict_schemas() {
    let tools = tools();
    let expected = [
        (
            "jeeta_calls_policy_get",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_policy_set",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_outcomes_set",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_scenario_set",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_scorecard_set",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_queue_set",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_queue_add",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_queue_items",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_next",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_item_release",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_worker_set",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_workers_list",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_line_get",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_line_setup",
            &[Permission::CallsWork, Permission::CapabilitiesManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_board",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_inbound_set",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_measures",
            &[Permission::CallsManage][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_inbound_route",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_inbound_list",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_check",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_place",
            &[Permission::CallsWork][..],
            Risk::Spend,
        ),
        ("jeeta_calls_get", &[Permission::CallsWork][..], Risk::Read),
        ("jeeta_calls_list", &[Permission::CallsWork][..], Risk::Read),
        ("jeeta_calls_end", &[Permission::CallsWork][..], Risk::Write),
        (
            "jeeta_calls_listen",
            &[Permission::CallsWork][..],
            Risk::Read,
        ),
        ("jeeta_calls_say", &[Permission::CallsWork][..], Risk::Write),
        (
            "jeeta_calls_transfer",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_consult",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_join",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_keys",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_monitor",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_hold",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_whisper",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_record",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_csat",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_transcript_set",
            &[Permission::CallsWork][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_recording",
            &[Permission::CallsManage][..],
            Risk::Read,
        ),
        (
            "jeeta_calls_recording_delete",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
        (
            "jeeta_calls_review",
            &[Permission::CallsManage][..],
            Risk::Write,
        ),
    ];
    assert_eq!(tools.len(), expected.len());
    for (name, permission, risk) in expected {
        let tool = &tools[name];
        assert_eq!(tool.permissions, permission, "{name}");
        assert_eq!(tool.risk, risk, "{name}");
        assert!(
            tool.description.ends_with(jt_mcp::risk_tag(risk).trim()),
            "{name}"
        );
        let schema = tool.input_schema.as_value();
        assert_eq!(schema["type"], "object", "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
    }
    let place = tools["jeeta_calls_place"].input_schema.as_value().clone();
    assert_eq!(place["required"], json!(["purpose", "mode"]));
    assert_eq!(
        place["properties"]["purpose"]["enum"],
        json!(["service", "commercial", "callback"])
    );
    // The agent is told what the gates refuse and that a rep's call rings the rep first.
    let text = tools["jeeta_calls_place"].description;
    for word in [
        "consent_missing",
        "bridge_offline",
        "rep_extension",
        "jeeta_calls_end",
    ] {
        assert!(text.contains(word), "{word}");
    }
}

/// What an agent may leave out is not asked of it: a filter it does not mean, or a shift it would
/// write over only to say it is on a break.
#[test]
fn a_filter_or_a_field_left_out_is_not_required() {
    let tools = tools();
    for name in [
        "jeeta_calls_list",
        "jeeta_calls_queue_items",
        "jeeta_calls_worker_set",
    ] {
        let schema = tools[name].input_schema.as_value();
        assert_eq!(schema.get("required"), None, "{name}");
    }
}

#[test]
fn the_policy_schema_names_every_policy_field_and_marks_the_approved_texts_person_only() {
    let tools = tools();
    let schema = tools["jeeta_calls_policy_set"]
        .input_schema
        .as_value()
        .clone();
    let props = &schema["properties"];
    let policy = serde_json::to_value(jt_app::ports::calls::CallPolicy::default()).unwrap();
    for key in policy.as_object().unwrap().keys() {
        assert!(props.get(key).is_some(), "policy_schema lacks {key}");
    }
    let phrases = serde_json::to_value(jt_app::ports::calls::BridgePhrases::default()).unwrap();
    for key in phrases.as_object().unwrap().keys() {
        assert!(
            props["phrases"]["properties"].get(key).is_some(),
            "phrases lacks {key}"
        );
    }
    assert_eq!(props["phrases"]["additionalProperties"], false);
    let get = tools["jeeta_calls_policy_get"].description;
    let person_only = [
        "opening_outbound",
        "transcript_notice",
        "closing",
        "phrases",
        "disclosure_sentence",
        "greeting_inbound",
    ];
    assert_eq!(jt_app::usecases::calls::PERSON_ONLY, person_only);
    for key in person_only {
        let text = props[key]["description"].as_str().unwrap();
        assert!(
            text.contains("Person-only; agents may read."),
            "{key}: {text}"
        );
        assert!(get.contains(key), "calls.policy_get does not name {key}");
    }
}

#[test]
fn place_takes_hotwords_and_tells_the_opening_order() {
    let tools = tools();
    let place = tools["jeeta_calls_place"].input_schema.as_value().clone();
    let hotwords = &place["properties"]["plan"]["properties"]["hotwords"];
    assert_eq!(hotwords["maxItems"], 19);
    assert_eq!(hotwords["items"]["maxLength"], 40);
    // The closing is optional: left out, the call policy's closing plays.
    let required = place["properties"]["plan"]["required"].as_array().unwrap();
    assert!(!required.iter().any(|r| r == "closing"), "{required:?}");
    assert!(required.iter().any(|r| r == "opening"), "{required:?}");
    let text = tools["jeeta_calls_place"].description;
    assert!(text.contains("transcript notice"), "{text}");
    assert!(text.contains("the call policy's closing plays"), "{text}");
    // Which closing that is, the agent reads (descriptions stay ASCII: `registry.rs`).
    assert!(
        text.contains("the one jeeta_calls_policy_get shows"),
        "{text}"
    );
}

#[tokio::test]
async fn place_and_end_through_the_dispatcher_keep_numbers_masked() {
    let uow = Arc::new(InMemoryUow::new());
    let mut deps = jt_testkit::fakes::deps(uow.clone());
    let netgsm = Arc::new(ScriptedConnector::new(Provider::Netgsm));
    deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(netgsm.clone()));
    let (ws, owner) = {
        let out = jt_app::usecases::auth::register(
            &deps,
            jt_app::usecases::auth::RegisterInput {
                email: "owner@calls.example".into(),
                password: "correct horse battery".into(),
                display_name: "Owner".into(),
                workspace_name: "Calls".into(),
            },
        )
        .await
        .unwrap();
        (out.me.current_workspace.unwrap(), out.me.user_id)
    };
    jt_testkit::flows::activate_workspace(&deps, ws).await;
    let owner_ctx = Ctx {
        workspace_id: ws,
        actor: Actor::Human { user_id: owner },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let mut r = uow.tenant(ws).await.unwrap();
    r.strategy()
        .insert(StrategyVersion {
            id: StrategyVersionId::new_v7(),
            workspace_id: ws,
            number: 1,
            status: VersionStatus::Approved,
            sections: Sections::default(),
            created_at: FIXED_NOW,
            created_by: Actor::Human { user_id: owner },
            submitted_at: Some(FIXED_NOW),
            approved_at: Some(FIXED_NOW),
            approved_by: Some(owner),
            archived_at: None,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let person = jt_app::usecases::inbox::people::create(
        &deps,
        &owner_ctx,
        serde_json::from_value(json!({
            "display_name": "Ada",
            "identities": [{ "channel": "phone", "value": "05321234567" }],
            "source": "form",
        }))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "netgsm_pbx".into(),
            name: "Santral".into(),
            external_id: Some("santral".into()),
            ..Default::default()
        },
        FIXED_NOW,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(FIXED_NOW);
    let sealed = deps
        .seal
        .seal(
            ws,
            &serde_json::to_vec(&Credential::NetgsmPbx {
                username: "santral".into(),
                password: "pbx-private".into(),
                trunk: Some("8508401234".into()),
                pbxnum: None,
            })
            .unwrap(),
        )
        .unwrap();
    let mut r = uow.tenant(ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.commit().await.unwrap();
    netgsm.push_click_to_call(Ok(SendReceipt {
        provider_id: "crm-9".into(),
        cost_minor: None,
    }));
    let agent = Ctx {
        actor: Actor::Agent {
            connection_id: jt_tenancy::AgentConnectionId::new_v7(),
            user_id: owner,
        },
        role_key: None,
        ..owner_ctx.clone()
    };
    let tools = tools();
    let run = |name: &str, args: Value| {
        let tool = &tools[name];
        (tool.run)(&deps, &agent, args)
    };
    // A service call needs a relationship; this person has none: the refusal names the reason.
    let refused = run(
        "jeeta_calls_place",
        json!({ "person_id": person.id, "purpose": "service", "mode": "human", "rep_extension": "101" }),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.details["reason"], "no_relationship");
    // With İYS phone consent recorded, a commercial call goes through.
    jt_app::usecases::inbox::consent::record_consent(
        &deps,
        &owner_ctx,
        person.id,
        serde_json::from_value(json!({
            "channel": "phone",
            "kind": "explicit",
            "source": "iys_sync",
            "at": "2026-10-21T09:00:00Z",
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let placed = run(
        "jeeta_calls_place",
        json!({ "person_id": person.id, "purpose": "commercial", "mode": "human", "rep_extension": "101" }),
    )
    .await
    .unwrap();
    let id = placed["call"]["id"].clone();
    let listed = run("jeeta_calls_list", json!({})).await.unwrap();
    let ended = run(
        "jeeta_calls_end",
        json!({ "call_id": id, "outcome": "no_answer" }),
    )
    .await
    .unwrap();
    assert_eq!(ended["call"]["outcome"], "no_answer");
    for out in [&placed, &listed, &ended] {
        assert!(!out.to_string().contains("5321234567"), "{out}");
    }
    assert_eq!(listed["calls"][0]["counterpart"], "+90 5** *** ** 67");
}

#[test]
fn say_offers_wait_reply_s_and_asks_for_one_short_sentence() {
    let tools = tools();
    let say = tools["jeeta_calls_say"].input_schema.as_value().clone();
    assert_eq!(say["properties"]["wait_reply_s"]["maximum"], 25);
    assert_eq!(say["properties"]["wait_reply_s"]["minimum"], 0);
    let text = tools["jeeta_calls_say"].description;
    assert!(text.contains("one short sentence"), "{text}");
    assert!(text.contains("wait_reply_s"), "{text}");
}

#[tokio::test]
async fn listen_long_poll_shape() {
    let tools = tools();
    // The schema bounds the wait; the description tells the agent the loop and how long it may
    // think before the script covers for it.
    let schema = tools["jeeta_calls_listen"].input_schema.as_value().clone();
    assert_eq!(schema["required"], json!(["call_id"]));
    assert_eq!(schema["properties"]["wait_s"]["maximum"], 25);
    for name in ["jeeta_calls_listen", "jeeta_calls_say"] {
        let text = tools[name].description;
        for rule in [
            "within 10 seconds",
            "after 4 s",
            "after 20 s",
            "ends by script",
        ] {
            assert!(text.contains(rule), "{name}: {rule}");
        }
    }
    let say = tools["jeeta_calls_say"].input_schema.as_value().clone();
    assert_eq!(say["required"], json!(["call_id", "text"]));
    assert_eq!(say["properties"]["text"]["maxLength"], 600);

    // An agent's call through the dispatcher: placed, then listened on while nothing happens.
    let uow = Arc::new(InMemoryUow::new());
    let deps = jt_testkit::fakes::deps(uow.clone());
    let out = jt_app::usecases::auth::register(
        &deps,
        jt_app::usecases::auth::RegisterInput {
            email: "owner@listen.example".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "Listen".into(),
        },
    )
    .await
    .unwrap();
    let (ws, owner) = (out.me.current_workspace.unwrap(), out.me.user_id);
    jt_testkit::flows::activate_workspace(&deps, ws).await;
    let owner_ctx = Ctx {
        workspace_id: ws,
        actor: Actor::Human { user_id: owner },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let mut r = uow.tenant(ws).await.unwrap();
    r.strategy()
        .insert(StrategyVersion {
            id: StrategyVersionId::new_v7(),
            workspace_id: ws,
            number: 1,
            status: VersionStatus::Approved,
            sections: Sections::default(),
            created_at: FIXED_NOW,
            created_by: Actor::Human { user_id: owner },
            submitted_at: Some(FIXED_NOW),
            approved_at: Some(FIXED_NOW),
            approved_by: Some(owner),
            archived_at: None,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let person = jt_app::usecases::inbox::people::create(
        &deps,
        &owner_ctx,
        serde_json::from_value(json!({
            "display_name": "Ada",
            "identities": [{ "channel": "phone", "value": "05321234567" }],
            "source": "form",
        }))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    jt_app::usecases::inbox::consent::record_consent(
        &deps,
        &owner_ctx,
        person.id,
        serde_json::from_value(json!({
            "channel": "phone",
            "kind": "explicit",
            "source": "iys_sync",
            "at": "2026-10-21T09:00:00Z",
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    jt_app::usecases::calls::policy_set(
        &deps,
        &owner_ctx,
        serde_json::from_value(json!({ "disclosure_sentence": "dijital asistanıyım" })).unwrap(),
    )
    .await
    .unwrap();
    let key = jt_app::usecases::api_keys::create(
        &deps,
        &owner_ctx,
        jt_app::usecases::api_keys::CreateKey {
            name: "voice bridge".into(),
            scopes: vec!["calls.bridge".into()],
        },
    )
    .await
    .unwrap();
    let key = jt_app::usecases::api_keys::authenticate(&deps, &key.plaintext)
        .await
        .unwrap();
    jt_app::usecases::calls::bridge::register(
        &deps,
        &jt_app::usecases::calls::bridge::ctx_for_bridge(&key, FIXED_NOW),
        serde_json::from_value(json!({
            "extension": "101",
            "codecs": ["PCMA"],
            "max_calls": 1,
            "stt": { "engine": "vosk", "model": "vosk-model-small-tr-0.3" },
            "tts": { "engine": "piper", "voice": "tr_TR-fahrettin-medium" },
            "version": "0.1.0",
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let agent = Ctx {
        actor: Actor::Agent {
            connection_id: jt_tenancy::AgentConnectionId::new_v7(),
            user_id: owner,
        },
        role_key: None,
        ..owner_ctx.clone()
    };
    let run = |name: &str, args: Value| {
        let tool = &tools[name];
        (tool.run)(&deps, &agent, args)
    };
    let placed = run(
        "jeeta_calls_place",
        json!({
            "person_id": person.id,
            "purpose": "commercial",
            "mode": "agent",
            "plan": {
                "opening": "Merhaba, ben Listen'in dijital asistanıyım.",
                "goal": "Randevuyu teyit etmek",
                "holding": ["Bir saniye lütfen."],
                "fallback": ["Sizi geri arayacağız."],
                "closing": "İyi günler.",
                "max_duration_s": 120,
            },
        }),
    )
    .await
    .unwrap();
    assert_eq!(placed["call"]["state"], "dialing");
    let id = placed["call"]["id"].clone();
    let started = std::time::Instant::now();
    let heard = run("jeeta_calls_listen", json!({ "call_id": id, "wait_s": 1 }))
        .await
        .unwrap();
    let took = started.elapsed();
    assert!(took >= std::time::Duration::from_millis(900), "{took:?}");
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    assert_eq!(
        heard,
        json!({ "call_id": id, "state": "dialing", "events": [], "timed_out": true })
    );
    // A sentence before the answer is refused with its reason; a field it does not take is
    // refused as an argument error.
    let refused = run("jeeta_calls_say", json!({ "call_id": id, "text": "Alo?" }))
        .await
        .unwrap_err();
    assert_eq!(refused.details["reason"], "not_live");
    assert!(
        run("jeeta_calls_listen", json!({ "call_id": id, "wait": 1 }),)
            .await
            .is_err()
    );
    for out in [&placed, &heard] {
        assert!(!out.to_string().contains("5321234567"), "{out}");
    }
}

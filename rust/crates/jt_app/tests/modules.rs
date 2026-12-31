//! Declarative module lifecycle, isolation and configuration invariants.
use jt_app::ports::UnitOfWork;
use jt_app::{
    ctx::Ctx,
    error::ErrorCode,
    usecases::{
        Deps,
        auth::{self, RegisterInput},
        modules::{self, Blueprint, InstallInput, ModuleConfig, UpdateInput},
    },
};
use jt_capability::CapabilityId;
use jt_tenancy::{AgentConnectionId, Permission};
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use std::sync::Arc;

async fn world() -> (InMemoryUow, Deps, Ctx, Ctx) {
    let uow = InMemoryUow::new();
    let d = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "a1", "bbbb", "b1"])),
        ..deps(Arc::new(uow.clone()))
    };
    let mut contexts = Vec::new();
    for (email, name, token) in [
        ("a@example.test", "Alpha", "a1"),
        ("b@example.test", "Beta", "b1"),
    ] {
        let r = auth::register(
            &d,
            RegisterInput {
                email: email.into(),
                password: "correct horse battery".into(),
                display_name: "Owner".into(),
                workspace_name: name.into(),
            },
        )
        .await
        .unwrap();
        let p = auth::resolve_session(&d, token).await.unwrap();
        contexts.push(auth::ctx_for(&p, r.me.current_workspace.unwrap(), FIXED_NOW).unwrap());
    }
    (uow, d, contexts.remove(0), contexts.remove(0))
}
fn blueprint() -> Blueprint {
    Blueprint {
        id: "workshop-cad".into(),
        name: "Atölye".into(),
        description: "Özel üretim süreci".into(),
        version: "1".into(),
        requirements: vec!["workshop-cad".into()],
        workflow: vec!["Çizimi incele".into()],
        builtin: false,
        consumes: vec![],
        produces: vec![],
        formats: vec![],
        answers: Default::default(),
    }
}
#[tokio::test]
async fn new_workspaces_have_only_core_existing_seed_keeps_optional_and_tenants_isolate() {
    let (uow, d, a, b) = world().await;
    let o = modules::list(&d, &a).await.unwrap();
    // A new workspace has the strategy and nothing else.
    assert_eq!(o.modules.iter().filter(|m| m.installed).count(), 1);
    let mut t = uow.tenant(a.workspace_id).await.unwrap();
    t.workspace().lock().await.unwrap();
    t.workspace()
        .save_module_registry(serde_json::json!({"legacy":true,"modules":[]}))
        .await
        .unwrap();
    t.commit().await.unwrap();
    assert_eq!(
        modules::list(&d, &a)
            .await
            .unwrap()
            .modules
            .iter()
            .filter(|m| m.installed)
            .count(),
        11
    );
    assert_eq!(
        modules::list(&d, &b)
            .await
            .unwrap()
            .modules
            .iter()
            .filter(|m| m.installed)
            .count(),
        1
    );
}
#[tokio::test]
async fn custom_lifecycle_persists_brief_rejects_stale_and_preserves_data_on_remove() {
    let (_, d, a, b) = world().await;
    let o = modules::install(
        &d,
        &a,
        "workshop-cad",
        InstallInput {
            blueprint: Some(blueprint()),
        },
    )
    .await
    .unwrap();
    assert_eq!(o.modules.last().unwrap().revision, 1);
    assert!(
        !modules::list(&d, &b)
            .await
            .unwrap()
            .modules
            .iter()
            .any(|m| m.blueprint.id == "workshop-cad")
    );
    let config = ModuleConfig {
        brief: "Test brief".into(),
        ..Default::default()
    };
    let o = modules::update(
        &d,
        &a,
        "workshop-cad",
        UpdateInput {
            config: config.clone(),
            revision: 1,
        },
    )
    .await
    .unwrap();
    assert_eq!(o.modules.last().unwrap().revision, 2);
    assert_eq!(
        modules::update(
            &d,
            &a,
            "workshop-cad",
            UpdateInput {
                config: config.clone(),
                revision: 1
            }
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Conflict
    );
    let o = modules::remove(&d, &a, "workshop-cad").await.unwrap();
    assert!(!o.modules.last().unwrap().installed);
    assert_eq!(o.modules.last().unwrap().config, config);
    let o = modules::install(&d, &a, "workshop-cad", InstallInput::default())
        .await
        .unwrap();
    assert!(o.modules.last().unwrap().installed);
    assert_eq!(o.modules.last().unwrap().config, config);
    assert_eq!(
        modules::list(&d, &a)
            .await
            .unwrap()
            .modules
            .last()
            .unwrap()
            .revision,
        4
    );
}
#[tokio::test]
async fn required_and_builtin_identities_immutable_permission_and_manifest_bounds_enforced() {
    let (_, d, a, _) = world().await;
    assert_eq!(
        modules::remove(&d, &a, "strategy").await.unwrap_err().code,
        ErrorCode::Validation
    );
    // The inbox is an ordinary module: it installs and is removed like any other.
    let installed = |o: &modules::ModulesOut| {
        o.modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == "inbox")
    };
    let o = modules::install(&d, &a, "inbox", InstallInput::default())
        .await
        .unwrap();
    assert!(installed(&o));
    let o = modules::remove(&d, &a, "inbox").await.unwrap();
    assert!(!installed(&o));
    let mut b = blueprint();
    b.id = "inbox".into();
    assert_eq!(
        modules::install(&d, &a, "inbox", InstallInput { blueprint: Some(b) })
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    let mut b = blueprint();
    b.name = "x".repeat(121);
    assert_eq!(
        modules::install(&d, &a, "workshop-cad", InstallInput { blueprint: Some(b) })
            .await
            .unwrap_err()
            .code,
        ErrorCode::Validation
    );
    let mut no = a.clone();
    no.permissions.remove(&Permission::CapabilitiesManage);
    assert_eq!(
        modules::install(&d, &no, "social", InstallInput::default())
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    assert!(serde_json::from_value::<InstallInput>(serde_json::json!({"blueprint":{"id":"xx","name":"X","description":"","version":"1","requirements":[],"workflow":[],"route":"https://example.test"}})).is_err());
}
#[tokio::test]
async fn assignments_reject_unknown_tenant_agent_and_capability_without_granting_scopes() {
    let (_, d, a, _) = world().await;
    for config in [
        ModuleConfig {
            agent_ids: vec![AgentConnectionId::new_v7()],
            ..Default::default()
        },
        ModuleConfig {
            capability_ids: vec![CapabilityId::new_v7()],
            ..Default::default()
        },
    ] {
        assert_eq!(
            modules::update(
                &d,
                &a,
                "strategy",
                UpdateInput {
                    config,
                    revision: 1
                }
            )
            .await
            .unwrap_err()
            .code,
            ErrorCode::Validation
        );
    }
    let o = modules::list(&d, &a).await.unwrap();
    let strategy = o
        .modules
        .iter()
        .find(|m| m.blueprint.id == "strategy")
        .unwrap();
    assert_eq!(strategy.revision, 1);
}
#[tokio::test]
async fn concurrent_custom_installs_do_not_overwrite_each_other() {
    let (_, d, a, _) = world().await;
    let mut other = blueprint();
    other.id = "legal-review".into();
    let (x, y) = tokio::join!(
        modules::install(
            &d,
            &a,
            "workshop-cad",
            InstallInput {
                blueprint: Some(blueprint())
            }
        ),
        modules::install(
            &d,
            &a,
            "legal-review",
            InstallInput {
                blueprint: Some(other)
            }
        )
    );
    x.unwrap();
    y.unwrap();
    let o = modules::list(&d, &a).await.unwrap();
    assert_eq!(o.modules.iter().filter(|m| !m.blueprint.builtin).count(), 2);
}

#[tokio::test]
async fn builtin_portable_roundtrip_restores_authoritative_marker_only() {
    let (_, d, a, _) = world().await;
    let mut b = modules::catalog()
        .into_iter()
        .find(|b| b.id == "social")
        .unwrap();
    b.builtin = false;
    let out = modules::install(
        &d,
        &a,
        "social",
        InstallInput {
            blueprint: Some(b.clone()),
        },
    )
    .await
    .unwrap();
    assert!(
        out.modules
            .iter()
            .find(|m| m.blueprint.id == "social")
            .unwrap()
            .blueprint
            .builtin
    );
    b.name = "Spoofed".into();
    assert_eq!(
        modules::install(&d, &a, "social", InstallInput { blueprint: Some(b) })
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
}

#[tokio::test]
async fn binding_accepts_active_issuer_and_rejects_revoked_agent_without_granting_scopes() {
    use jt_app::ports::{AgentConnectionRow, ApiKeyRow, ApiKeyStatus};
    use jt_ledger::Actor;
    use jt_tenancy::ApiKeyId;
    let (uow, d, a, _) = world().await;
    let user = match a.actor {
        Actor::Human { user_id } => user_id,
        _ => panic!("human fixture"),
    };
    let key = ApiKeyId::new_v7();
    let agent = AgentConnectionId::new_v7();
    let mut t = uow.tenant(a.workspace_id).await.unwrap();
    t.api_keys()
        .insert(ApiKeyRow {
            id: key,
            workspace_id: a.workspace_id,
            name: "Test agent".into(),
            prefix: "test".into(),
            key_hash: "fixture-hash".into(),
            scopes: [Permission::WorkspaceRead].into(),
            issued_by: user,
            status: ApiKeyStatus::Active,
            created_at: FIXED_NOW,
            scopes_at: None,
            last_used_at: None,
            revoked_at: None,
        })
        .await
        .unwrap();
    t.agent_connections()
        .upsert_on_initialize(AgentConnectionRow {
            id: agent,
            workspace_id: a.workspace_id,
            api_key_id: key,
            client_name: "test".into(),
            client_version: "1".into(),
            protocol_version: "1".into(),
            first_seen_at: FIXED_NOW,
            last_seen_at: FIXED_NOW,
            tool_calls: 0,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    let config = ModuleConfig {
        agent_ids: vec![agent],
        ..Default::default()
    };
    modules::update(
        &d,
        &a,
        "strategy",
        UpdateInput {
            config: config.clone(),
            revision: 1,
        },
    )
    .await
    .unwrap();
    let mut t = uow.tenant(a.workspace_id).await.unwrap();
    assert_eq!(
        t.api_keys().list().await.unwrap()[0].scopes,
        [Permission::WorkspaceRead].into()
    );
    t.api_keys().revoke(key, FIXED_NOW).await.unwrap();
    t.commit().await.unwrap();
    assert_eq!(
        modules::update(
            &d,
            &a,
            "strategy",
            UpdateInput {
                config,
                revision: 2
            }
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Validation
    );
}

/// A capability of `kind` in `status`, written straight into the workspace of `ctx`.
async fn capability(uow: &InMemoryUow, ctx: &Ctx, kind: &str, status: jt_capability::StoredStatus) {
    let mut cap = jt_capability::Capability::new(
        CapabilityId::new_v7(),
        ctx.workspace_id,
        jt_capability::NewCapability {
            kind_key: kind.into(),
            name: format!("{kind} hesabı"),
            ..Default::default()
        },
        FIXED_NOW,
    )
    .unwrap();
    cap.status = status;
    let mut t = uow.tenant(ctx.workspace_id).await.unwrap();
    t.capabilities().insert(cap, None).await.unwrap();
    t.commit().await.unwrap();
}

#[tokio::test]
async fn a_module_is_ready_only_once_a_capability_it_needs_is_connected() {
    use jt_capability::StoredStatus;
    let (uow, d, a, b) = world().await;
    let o = modules::list(&d, &a).await.unwrap();
    let inbox = &o.availability["inbox"];
    assert!(!inbox.ready);
    assert_eq!(inbox.missing, vec!["messaging|social_account".to_owned()]);
    assert!(
        o.availability["strategy"].ready,
        "strategy never waits for a capability"
    );
    // Kişiler and the daily agent are no modules any more (owner 2026-12-18).
    assert!(!o.availability.contains_key("people"));
    assert!(!o.availability.contains_key("daily"));
    assert_eq!(
        o.availability["outreach"].missing,
        vec!["mailbox|sms_line|whatsapp_cloud".to_owned()]
    );
    assert_eq!(
        o.availability["calls"].missing,
        vec!["telephony".to_owned()]
    );

    // Declared (never connected) does not count; an Instagram DM is messaging but cannot send a
    // campaign; a verified mailbox can.
    capability(&uow, &a, "mailbox", StoredStatus::Declared).await;
    assert!(!modules::list(&d, &a).await.unwrap().availability["inbox"].ready);
    capability(&uow, &a, "instagram_dm", StoredStatus::Verified).await;
    let o = modules::list(&d, &a).await.unwrap();
    assert!(o.availability["inbox"].ready);
    assert!(!o.availability["outreach"].ready);
    capability(&uow, &a, "sms_line", StoredStatus::Unreachable).await;
    let o = modules::list(&d, &a).await.unwrap();
    assert!(
        o.availability["outreach"].ready,
        "a temporary outage keeps a connected module open"
    );
    assert_eq!(
        modules::missing_for(&mut *uow.tenant(a.workspace_id).await.unwrap(), "inbox")
            .await
            .unwrap(),
        Vec::<String>::new()
    );

    // Another workspace's capabilities never open this one's modules.
    assert!(!modules::list(&d, &b).await.unwrap().availability["inbox"].ready);
}

#[tokio::test]
async fn builtin_catalog_has_four_studio_modules_and_only_strategy_is_required() {
    let (_, d, a, _) = world().await;
    let o = modules::list(&d, &a).await.unwrap();
    let ids: Vec<&str> = o.modules.iter().map(|m| m.blueprint.id.as_str()).collect();
    for id in [
        modules::CONTENT,
        modules::SOCIAL,
        modules::ADS,
        modules::MATERIALS,
    ] {
        assert!(ids.contains(&id), "{id}");
    }
    assert!(!ids.contains(&"growth-studio"));
    let required: Vec<&str> = o
        .modules
        .iter()
        .filter(|m| m.required)
        .map(|m| m.blueprint.id.as_str())
        .collect();
    assert_eq!(required, ["strategy"]);
    let needs = |id: &str| {
        o.modules
            .iter()
            .find(|m| m.blueprint.id == id)
            .unwrap()
            .blueprint
            .requirements
            .clone()
    };
    assert!(needs(modules::CONTENT).is_empty());
    assert_eq!(needs(modules::SOCIAL), ["social_account"]);
    assert_eq!(needs(modules::ADS), ["ads"]);
    assert!(needs(modules::MATERIALS).is_empty());
    // The agent's guide for a production area: the fourteen steps it reports by number.
    let steps = &o
        .modules
        .iter()
        .find(|m| m.blueprint.id == modules::CONTENT)
        .unwrap()
        .blueprint
        .workflow;
    assert_eq!(steps.len(), 14);
    assert!(steps[0].starts_with("Set the purpose:"));
    assert!(steps[8].starts_with("Make or gather the material:"));
    assert!(steps[13].starts_with("Package:"));
    assert!(steps.iter().all(|s| s.chars().count() <= 500));
}

#[tokio::test]
async fn an_installation_brings_nothing_with_it_and_a_removal_is_never_held_back() {
    let (_, d, a, _) = world().await;
    let installed = |o: &modules::ModulesOut, id: &str| {
        o.modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == id)
    };
    // Each module alone (owner 2026-12-22): the knowledge base every workspace has, and nothing
    // else beside it.
    let ids: Vec<String> = modules::catalog().into_iter().map(|b| b.id).collect();
    for id in ids.iter().filter(|id| *id != modules::STRATEGY) {
        let o = modules::install(&d, &a, id, InstallInput::default())
            .await
            .unwrap();
        let there: Vec<&String> = ids.iter().filter(|m| installed(&o, m)).collect();
        assert_eq!(there.len(), 2, "{id}: {there:?}");
        assert!(there.contains(&id));
        let o = modules::remove(&d, &a, id).await.unwrap();
        assert!(!installed(&o, id), "{id}");
    }
    // The library goes while the modules that read it stay.
    for id in [modules::CONTENT, modules::MATERIALS] {
        modules::install(&d, &a, id, InstallInput::default())
            .await
            .unwrap();
    }
    let o = modules::remove(&d, &a, modules::MATERIALS).await.unwrap();
    assert!(installed(&o, modules::CONTENT));
    assert!(!installed(&o, modules::MATERIALS));
}

#[test]
fn stored_registries_resolve_by_catalog_and_legacy_flag() {
    use jt_strategy::LaneKind;
    use serde_json::json;
    let installed =
        |data: Option<&serde_json::Value>, id: &str| modules::installed_in(data, id).unwrap();
    let entry = |id: &str, installed: bool| {
        json!({
            "blueprint": {"id": id, "name": id, "description": "", "version": "1.0",
                          "requirements": [], "workflow": [], "builtin": true},
            "installed": installed, "required": false,
            "config": {"brief": "", "agent_ids": [], "capability_ids": []}, "revision": 2
        })
    };
    // No row: the strategy and nothing else.
    assert!(installed(None, "strategy"));
    for id in [
        "inbox",
        modules::CONTENT,
        modules::SOCIAL,
        modules::ADS,
        modules::MATERIALS,
        "prospects",
    ] {
        assert!(!installed(None, id), "{id}");
    }
    // A legacy row with no entries: every builtin module.
    let legacy = json!({"legacy": true, "modules": []});
    for id in [
        "inbox",
        "strategy",
        modules::CONTENT,
        modules::SOCIAL,
        modules::ADS,
        modules::MATERIALS,
        "prospects",
        "outreach",
        "calls",
    ] {
        assert!(installed(Some(&legacy), id), "{id}");
    }
    // An explicit removal wins over the legacy flag.
    let removed = json!({"legacy": true, "modules": [entry(modules::ADS, false)]});
    assert!(!installed(Some(&removed), modules::ADS));
    assert!(installed(Some(&removed), modules::SOCIAL));
    // A registry older than the library has it with the modules it was split from; one that
    // removed it keeps it removed.
    let older = json!({"legacy": false, "modules": [entry(modules::SOCIAL, true)]});
    assert!(installed(Some(&older), modules::MATERIALS));
    let without = json!({"legacy": false, "modules": [
        entry(modules::SOCIAL, true), entry(modules::MATERIALS, false)]});
    assert!(!installed(Some(&without), modules::MATERIALS));
    // A builtin entry the catalog no longer has is dropped.
    let stale = json!({"legacy": false, "modules": [entry("growth-studio", true)]});
    assert!(!installed(Some(&stale), "growth-studio"));
    // So are the entries retired on 2026-12-18, Kişiler and the daily agent, legacy or not.
    for id in modules::RETIRED {
        let held = json!({"legacy": true, "modules": [entry(id, true)]});
        assert!(!installed(Some(&held), id), "{id}");
        assert!(!installed(Some(&legacy), id), "{id}");
    }
    // The comment answerer is the inbox's own work since 2026-12-30: held installed, it brings the
    // inbox; held removed, it takes nothing away from it.
    let held = json!({"legacy": false, "modules": [entry("replies", true)]});
    assert!(installed(Some(&held), modules::INBOX));
    let held = json!({"legacy": true, "modules": [entry("replies", false)]});
    assert!(installed(Some(&held), modules::INBOX));
    assert!(!installed(Some(&held), "replies"));
    // The lanes a module that is not installed stops.
    assert_eq!(
        modules::removed_lanes(None).unwrap(),
        [LaneKind::Organic, LaneKind::Paid].into()
    );
    assert!(modules::removed_lanes(Some(&legacy)).unwrap().is_empty());
    assert_eq!(
        modules::removed_lanes(Some(&removed)).unwrap(),
        [LaneKind::Paid].into()
    );
}

/// A module says what it is for here, who answers for it and where its documents are (owner
/// 2026-12-20); whoever works it reads all three in its context.
#[tokio::test]
async fn a_module_carries_its_goal_its_owner_and_its_documents() {
    use jt_app::usecases::{
        flow_context::{self, ContextInput},
        modules::{DocLink, Goal, Keep},
        team,
    };
    let (_, d, a, b) = world().await;
    let me = team::list(&d, &a).await.unwrap()[0].user_id.unwrap();
    let stranger = team::list(&d, &b).await.unwrap()[0].user_id.unwrap();
    let config = ModuleConfig {
        brief: "Kibar ol".into(),
        goal: Some(Goal {
            text: " Müşteriye hızlı dön ".into(),
            measure: "İlk yanıt süresi".into(),
            target: "15 dk".into(),
        }),
        owner: Some(me),
        links: vec![DocLink {
            title: "Yanıt kılavuzu".into(),
            url: "https://example.test/kilavuz".into(),
        }],
        ..Default::default()
    };
    let o = modules::update(
        &d,
        &a,
        "strategy",
        UpdateInput {
            config: config.clone(),
            revision: 1,
        },
    )
    .await
    .unwrap();
    let saved = &o
        .modules
        .iter()
        .find(|m| m.blueprint.id == "strategy")
        .unwrap()
        .config;
    assert_eq!(saved.goal.as_ref().unwrap().text, "Müşteriye hızlı dön");
    assert_eq!(saved.owner, Some(me));
    assert_eq!(saved.links, config.links);

    // The agent that works the module reads the same three.
    let ctx = flow_context::module_context(
        &d,
        &a,
        ContextInput {
            module_id: "strategy".into(),
            tools: Some(false),
        },
    )
    .await
    .unwrap();
    let v = serde_json::to_value(&ctx.module).unwrap();
    assert_eq!(v["goal"]["measure"], "İlk yanıt süresi");
    assert_eq!(v["owner"]["name"], "Owner");
    assert_eq!(v["links"][0]["url"], "https://example.test/kilavuz");

    // A caller that writes only the brief leaves them as they are.
    let o = modules::update_keeping(
        &d,
        &a,
        "strategy",
        UpdateInput {
            config: ModuleConfig {
                brief: "Kısa yaz".into(),
                ..Default::default()
            },
            revision: 2,
        },
        Keep {
            goal: true,
            owner: true,
            links: true,
        },
    )
    .await
    .unwrap();
    let kept = &o
        .modules
        .iter()
        .find(|m| m.blueprint.id == "strategy")
        .unwrap()
        .config;
    assert_eq!(kept.brief, "Kısa yaz");
    assert_eq!(kept.owner, Some(me));
    assert_eq!(kept.links.len(), 1);
    assert!(kept.goal.is_some());

    // Only a member of this workspace answers for its module; a document is a web address.
    for bad in [
        ModuleConfig {
            owner: Some(stranger),
            ..Default::default()
        },
        ModuleConfig {
            links: vec![DocLink {
                title: "x".into(),
                url: "javascript:alert(1)".into(),
            }],
            ..Default::default()
        },
        ModuleConfig {
            goal: Some(Goal {
                text: "x".repeat(301),
                ..Default::default()
            }),
            ..Default::default()
        },
    ] {
        assert_eq!(
            modules::update(
                &d,
                &a,
                "strategy",
                UpdateInput {
                    config: bad,
                    revision: 3
                }
            )
            .await
            .unwrap_err()
            .code,
            ErrorCode::Validation
        );
    }

    // An empty goal, no owner and no documents clear them; the stored registry then reads as
    // it did before any were set.
    let o = modules::update(
        &d,
        &a,
        "strategy",
        UpdateInput {
            config: ModuleConfig {
                brief: "Kısa yaz".into(),
                goal: Some(Goal::default()),
                ..Default::default()
            },
            revision: 3,
        },
    )
    .await
    .unwrap();
    let cleared = &o
        .modules
        .iter()
        .find(|m| m.blueprint.id == "strategy")
        .unwrap()
        .config;
    assert_eq!(
        (&cleared.goal, cleared.owner, cleared.links.len()),
        (&None, None, 0)
    );
    let stored = serde_json::to_value(cleared).unwrap();
    assert!(
        stored.get("goal").is_none()
            && stored.get("owner").is_none()
            && stored.get("links").is_none()
    );
}

/// Every builtin module's steps say which tool does the work (owner 2026-12-20).
#[test]
fn every_builtin_modules_steps_name_a_tool() {
    for b in modules::catalog() {
        assert!(
            b.workflow.iter().any(|s| s.contains("jeeta_")),
            "{} has steps that name no tool",
            b.id
        );
    }
}

async fn with(d: &Deps, c: &Ctx, ids: &[&str]) {
    for id in ids {
        modules::install(d, c, id, InstallInput { blueprint: None })
            .await
            .unwrap();
    }
}
async fn pinned(d: &Deps, c: &Ctx) -> Vec<String> {
    modules::list(d, c).await.unwrap().pinned
}
fn pins(ids: &[&str]) -> modules::PinInput {
    modules::PinInput {
        module_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
    }
}

#[tokio::test]
async fn the_daily_modules_stand_in_the_menu_until_somebody_chooses() {
    let (_, d, a, _) = world().await;
    assert!(pinned(&d, &a).await.is_empty());
    with(
        &d,
        &a,
        &["results", "sales", "ideas", "inbox", "calls", "ads"],
    )
    .await;
    let first = pinned(&d, &a).await;
    assert_eq!(first.len(), 5);
    assert_eq!(first[..2], ["inbox", "sales"]);
}

/// A workspace stored while the comment answerer was a module of its own opens with all it had
/// there in the inbox: who sat in it, its brief, its documents, its pin and its lines.
#[tokio::test]
async fn what_the_comment_answerer_had_stands_in_the_inbox() {
    use serde_json::json;
    let (uow, d, a, _) = world().await;
    with(&d, &a, &["inbox", "social", "strategy", "prospects"]).await;
    let agent = |n: u128| AgentConnectionId::from(uuid::Uuid::from_u128(n));
    let store = async |inbox_agents: Vec<AgentConnectionId>, cuts: serde_json::Value| {
        let mut t = uow.tenant(a.workspace_id).await.unwrap();
        t.workspace().lock().await.unwrap();
        let mut stored = t.workspace().module_registry().await.unwrap().unwrap();
        let entries = stored["modules"].as_array_mut().unwrap();
        entries.retain(|m| m["blueprint"]["id"] != "replies");
        let inbox = entries
            .iter_mut()
            .find(|m| m["blueprint"]["id"] == "inbox")
            .unwrap();
        inbox["config"]["brief"] = json!("Answer within the hour.");
        inbox["config"]["agent_ids"] = json!(inbox_agents);
        entries.push(json!({
            "blueprint": {"id": "replies", "name": "Comments", "description": "", "version": "1.0",
                          "requirements": [], "workflow": [], "builtin": true},
            "installed": true, "required": false, "revision": 3,
            "config": {"brief": "Thank every praise.", "agent_ids": [agent(2)],
                       "capability_ids": [],
                       "links": [{"title": "Tone", "url": "https://example.test/tone"}]}
        }));
        stored["pinned"] = json!(["replies", "social", "inbox"]);
        stored["cuts"] = cuts;
        stored["links"] = json!([{"from": "inbox", "to": "replies", "kind": "person"}]);
        t.workspace().save_module_registry(stored).await.unwrap();
        t.commit().await.unwrap();
    };
    let inbox = async || {
        let out = modules::list(&d, &a).await.unwrap();
        assert!(!out.modules.iter().any(|m| m.blueprint.id == "replies"));
        assert!(!out.catalog.iter().any(|b| b.id == "replies"));
        assert_eq!(out.pinned, ["inbox", "social"]);
        out.modules
            .into_iter()
            .find(|m| m.blueprint.id == "inbox")
            .unwrap()
    };
    let lines = async || -> Vec<String> {
        let g = jt_app::usecases::flow::graph(&d, &a).await.unwrap();
        g.edges
            .into_iter()
            .filter(|e| e.to == "inbox")
            .map(|e| format!("{} {}", e.from, e.kind))
            .collect()
    };

    store(vec![agent(1)], json!([])).await;
    let m = inbox().await;
    assert!(m.installed);
    assert_eq!(
        m.config.brief,
        "Answer within the hour.\n\nThank every praise."
    );
    assert_eq!(m.config.agent_ids, [agent(1), agent(2)]);
    // What an agent was given for the answerer still leads to the work.
    assert_eq!(modules::today("replies".into()), "inbox");
    assert_eq!(modules::today("social".into()), "social");
    assert_eq!(m.config.links[0].title, "Tone");
    let all = lines().await;
    for line in ["strategy knowledge", "prospects lead"] {
        assert!(all.iter().any(|l| l == line), "{line}: {all:?}");
    }

    // The inbox's place stood open to every agent, so it stays open; the comments' line taken off
    // stays off (and is listed to be put back), while the knowledge base, which the inbox reads
    // too, still comes in.
    store(
        vec![],
        json!([{"from": "social", "to": "replies"}, {"from": "strategy", "to": "replies"}]),
    )
    .await;
    assert!(inbox().await.config.agent_ids.is_empty());
    let left = lines().await;
    let cuts = jt_app::usecases::flow::graph(&d, &a).await.unwrap().cuts;
    assert!(cuts.iter().any(|c| c.from == "social" && c.to == "inbox"));
    assert!(left.iter().any(|l| l == "strategy knowledge"), "{left:?}");
}

#[tokio::test]
async fn what_few_businesses_need_waits_in_the_showcase_until_it_is_added() {
    let (_, d, a, b) = world().await;
    let shelf = async |c: &Ctx| modules::list(&d, c).await.unwrap().shelf;
    assert_eq!(shelf(&a).await, ["calls", "design"]);

    with(&d, &a, &["calls"]).await;
    assert_eq!(shelf(&a).await, ["design"]);
    assert_eq!(shelf(&b).await, ["calls", "design"]);

    modules::remove(&d, &a, "calls").await.unwrap();
    assert_eq!(shelf(&a).await, ["calls", "design"]);
}

#[tokio::test]
async fn pins_keep_their_order_and_follow_what_is_installed() {
    let (_, d, a, b) = world().await;
    with(&d, &a, &["inbox", "sales", "calls"]).await;
    let out = modules::pin(&d, &a, pins(&["calls", "inbox"]))
        .await
        .unwrap();
    assert_eq!(out.pinned, ["calls", "inbox"]);
    assert_eq!(pinned(&d, &a).await, ["calls", "inbox"]);
    assert!(pinned(&d, &b).await.is_empty());

    modules::remove(&d, &a, "calls").await.unwrap();
    assert_eq!(pinned(&d, &a).await, ["inbox"]);

    // Chosen empty is a choice: the daily ones do not come back.
    modules::pin(&d, &a, pins(&[])).await.unwrap();
    assert!(pinned(&d, &a).await.is_empty());
}

#[tokio::test]
async fn a_pin_needs_an_installed_module_once_and_the_right_to_manage() {
    let (_, d, a, _) = world().await;
    with(&d, &a, &["inbox"]).await;
    for refused in [&["calls"][..], &["nope"], &["inbox", "inbox"]] {
        let e = modules::pin(&d, &a, pins(refused)).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation);
    }
    let mut reader = a.clone();
    reader.permissions.remove(&Permission::CapabilitiesManage);
    let e = modules::pin(&d, &reader, pins(&["inbox"]))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
}

/// What a module receives goes on under the name of the module it counts as; with that one not
/// here, under its own, so whoever takes the kind still gets it.
#[tokio::test]
async fn what_the_inbox_receives_goes_on_with_no_other_module_installed() {
    let (_, d, a, _) = world().await;
    let puts_out = async |id: &str| {
        let all = modules::list(&d, &a).await.unwrap().modules;
        let m = all.into_iter().find(|m| m.blueprint.id == id).unwrap();
        m.blueprint.produces
    };
    with(&d, &a, &["inbox"]).await;
    assert_eq!(
        puts_out("inbox").await,
        ["person", "sale", "engagement", "reply", "lead"]
    );
    assert_eq!(puts_out("strategy").await, ["knowledge", "brief"]);

    with(&d, &a, &["social", "outreach", "ads", "content"]).await;
    assert_eq!(
        puts_out("inbox").await,
        ["person", "sale", "engagement", "reply"]
    );
    assert_eq!(puts_out("strategy").await, ["knowledge"]);
}

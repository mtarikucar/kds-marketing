//! What the map attaches to a module, as its agent reads and uses it
//! (`jt_app::usecases::flow_context`): a source linked on the map is listed with its tools and
//! can be called through Jeeta; taken off, it is gone from the list and its calls are refused.
//! Nothing in it names a source kind or a module: any source, any module.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::usecases::flow::{self, WireInput};
use jt_app::usecases::flow_context::{self, ContextInput, SourceCallInput};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::Credential;
use jt_testkit::fakes::{
    FIXED_NOW, FixedTokenGen, InMemoryUow, ScriptedRegistry, ScriptedShop, deps,
};
use serde_json::json;
use time::Duration;

const ENDPOINT: &str = "https://search.example.test/mcp";

struct World {
    deps: Deps,
    owner: Ctx,
    search: CapabilityId,
    held: CapabilityId,
    shop: Arc<ScriptedShop>,
}

fn custom(id: &str, consumes: &[&str], produces: &[&str]) -> Blueprint {
    Blueprint {
        id: id.into(),
        name: format!("Modül {id}"),
        description: "Adayları bulur.".into(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Ara".into(), "Kaydet".into()],
        builtin: false,
        consumes: consumes.iter().map(|k| (*k).to_owned()).collect(),
        produces: produces.iter().map(|k| (*k).to_owned()).collect(),
        formats: vec![],
        answers: Default::default(),
    }
}

async fn world() -> World {
    let uow = InMemoryUow::new();
    let mut d = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "a1"])),
        ..deps(Arc::new(uow.clone()))
    };
    let r = auth::register(
        &d,
        RegisterInput {
            email: "a@example.test".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "Alpha".into(),
        },
    )
    .await
    .unwrap();
    let p = auth::resolve_session(&d, "a1").await.unwrap();
    let owner = auth::ctx_for(&p, r.me.current_workspace.unwrap(), FIXED_NOW).unwrap();
    jt_testkit::flows::activate_workspace(&deps(Arc::new(uow.clone())), owner.workspace_id).await;
    for (id, bp) in [
        ("lead-finder", custom("lead-finder", &[], &["lead"])),
        ("lead-taker", custom("lead-taker", &["lead"], &[])),
    ] {
        modules::install(
            &d,
            &owner,
            id,
            InstallInput {
                blueprint: Some(bp),
            },
        )
        .await
        .unwrap();
    }
    let ws = owner.workspace_id;

    // An MCP server Jeeta reaches (a search API, whichever).
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "tool_mcp".into(),
            name: "Arama API".into(),
            description: "Web'de işletme arar.".into(),
            connector_public: json!({
                "provider": "mcp",
                "endpoint": ENDPOINT,
                "hosts": ["search.example.test"],
            }),
            ..Default::default()
        },
        FIXED_NOW - Duration::days(2),
    )
    .unwrap();
    cap.external_id = Some(ENDPOINT.into());
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(FIXED_NOW - Duration::days(1));
    let search = cap.id;
    let sealed = d
        .seal
        .seal(
            ws,
            &serde_json::to_vec(&Credential::Bearer {
                token: "invented-search-token".into(),
            })
            .unwrap(),
        )
        .unwrap();
    // A tool the agent holds itself (Jeeta never reaches it).
    let other = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "other".into(),
            key_detail: Some("rehber-db".into()),
            name: "Rehber".into(),
            description: "Kendi bağlantınla oku.".into(),
            ..Default::default()
        },
        FIXED_NOW - Duration::days(2),
    )
    .unwrap();
    let held = other.id;
    let mut repos = d.uow.tenant(ws).await.unwrap();
    repos
        .capabilities()
        .insert(cap, Some(sealed))
        .await
        .unwrap();
    repos.capabilities().insert(other, None).await.unwrap();
    repos.commit().await.unwrap();

    let shop = ScriptedShop::new();
    d.connectors = Arc::new(ScriptedRegistry::new().with_shop(shop.clone()));
    World {
        deps: d,
        owner,
        search,
        held,
        shop,
    }
}

async fn wire(w: &World, source: CapabilityId, to: &str, connected: bool) {
    flow::wire(
        &w.deps,
        &w.owner,
        WireInput {
            from: format!("src:{}", source.0),
            to: to.into(),
            connected,
            kind: None,
            seat: false,
            side: None,
        },
    )
    .await
    .unwrap();
}

async fn context(w: &World, module: &str) -> flow_context::ContextOut {
    flow_context::module_context(
        &w.deps,
        &w.owner,
        ContextInput {
            module_id: module.into(),
            tools: None,
        },
    )
    .await
    .unwrap()
}

fn call(source: CapabilityId) -> SourceCallInput {
    SourceCallInput {
        module_id: "lead-finder".into(),
        capability_id: source,
        tool: "call_api_operation".into(),
        arguments: Some(json!({"query": "hediyelik eşya İstanbul"})),
    }
}

#[tokio::test]
async fn a_linked_source_is_listed_and_called_and_taken_off_it_is_refused() {
    let w = world().await;
    // Nothing attached yet: the module's agent sees no source and may call none.
    let before = context(&w, "lead-finder").await;
    assert!(before.sources.is_empty());
    assert_eq!(before.outputs.len(), 1);
    assert_eq!(before.outputs[0].kind, "lead");
    assert_eq!(before.outputs[0].to, vec!["lead-taker".to_owned()]);
    let refused = flow_context::source_call(&w.deps, &w.owner, call(w.search))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert_eq!(refused.details["reason"], "not_attached");
    assert!(w.shop.calls().is_empty());

    // A person links the search API to the module on the map.
    wire(&w, w.search, "lead-finder", true).await;
    let ctx = context(&w, "lead-finder").await;
    assert_eq!(ctx.module.description, "Adayları bulur.");
    assert_eq!(ctx.sources.len(), 1);
    let s = &ctx.sources[0];
    assert_eq!(s.capability_id, w.search);
    assert_eq!(s.description, "Web'de işletme arar.");
    assert_eq!(s.attached_by, "person");
    assert!(s.callable);
    assert_eq!(
        s.tools.as_ref().unwrap()[0]["name"],
        json!("call_api_operation")
    );
    // Another module sees nothing of it.
    assert!(context(&w, "lead-taker").await.sources.is_empty());

    w.shop.answer(Ok(
        json!({"content": [{"type": "text", "text": "3 işletme"}]}),
    ));
    let out = flow_context::source_call(&w.deps, &w.owner, call(w.search))
        .await
        .unwrap();
    assert!(!out.is_error);
    assert_eq!(out.result["content"][0]["text"], "3 işletme");
    let calls = w.shop.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].endpoint, ENDPOINT);
    assert_eq!(calls[0].token.as_deref(), Some("invented-search-token"));
    assert_eq!(
        calls[0].arguments,
        json!({"query": "hediyelik eşya İstanbul"})
    );

    // Taken off the map: gone from the context and refused at once.
    wire(&w, w.search, "lead-finder", false).await;
    assert!(context(&w, "lead-finder").await.sources.is_empty());
    let after = flow_context::source_call(&w.deps, &w.owner, call(w.search))
        .await
        .unwrap_err();
    assert_eq!(after.details["reason"], "not_attached");
    assert_eq!(w.shop.calls().len(), 1);
}

#[tokio::test]
async fn a_source_the_agent_holds_is_listed_with_its_description_but_not_called() {
    let w = world().await;
    wire(&w, w.held, "lead-finder", true).await;
    let ctx = context(&w, "lead-finder").await;
    assert_eq!(ctx.sources.len(), 1);
    let s = &ctx.sources[0];
    assert_eq!(s.reach, "agent");
    assert_eq!(s.key_detail.as_deref(), Some("rehber-db"));
    assert_eq!(s.description, "Kendi bağlantınla oku.");
    assert!(!s.callable);
    assert!(s.tools.is_none());
    let refused = flow_context::source_call(&w.deps, &w.owner, call(w.held))
        .await
        .unwrap_err();
    assert_eq!(refused.details["reason"], "not_callable");
}

#[tokio::test]
async fn an_uninstalled_module_has_no_context() {
    let w = world().await;
    let e = flow_context::module_context(
        &w.deps,
        &w.owner,
        ContextInput {
            module_id: "nothing-here".into(),
            tools: Some(false),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::ModuleNotInstalled);
}

#[tokio::test]
async fn the_prospect_playbook_carries_what_is_attached_to_the_pool() {
    let w = world().await;
    modules::install(
        &w.deps,
        &w.owner,
        "prospects",
        InstallInput { blueprint: None },
    )
    .await
    .unwrap();
    let listed = |out: &jt_app::usecases::prospects::PlaybookOut| -> Vec<String> {
        out.attached.as_ref().unwrap()["sources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let before = jt_app::usecases::prospects::playbook(&w.deps, &w.owner)
        .await
        .unwrap();
    assert!(listed(&before).is_empty());
    assert!(
        before.attached.as_ref().unwrap()["how"]
            .as_str()
            .unwrap()
            .contains("nothing else")
    );

    wire(&w, w.held, "prospects", true).await;
    let after = jt_app::usecases::prospects::playbook(&w.deps, &w.owner)
        .await
        .unwrap();
    assert_eq!(listed(&after), vec!["Rehber".to_owned()]);

    wire(&w, w.held, "prospects", false).await;
    let off = jt_app::usecases::prospects::playbook(&w.deps, &w.owner)
        .await
        .unwrap();
    assert!(listed(&off).is_empty());
}

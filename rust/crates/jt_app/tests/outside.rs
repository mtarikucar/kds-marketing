//! An agent or a connected tool on a topic by itself (`jt_app::usecases::outside`): it writes and
//! listens with no module between, shows on the map, and a person takes it off.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::flow::ReceiptOutcome;
use jt_app::usecases::agents::{self, ClientInfo};
use jt_app::usecases::api_keys::{self, CreateKey};
use jt_app::usecases::flow::{
    self, AckInput, EmitInput, GraphOut, RecordsInput, RecordsView, Side, WireInput,
};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::topics::{self, PortInput};
use jt_app::usecases::work::{self, WorkKind};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::json;

struct World {
    deps: Deps,
    owner: Ctx,
}

async fn world() -> World {
    let uow = InMemoryUow::new();
    let d = Deps {
        tokens: Arc::new(FixedTokenGen::new([
            "aaaa",
            "a1",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa1",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa2",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa3",
        ])),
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
    World { deps: d, owner }
}

async fn install(w: &World, id: &str, own: Option<(&[&str], &[&str])>) {
    let list = |k: &[&str]| k.iter().map(|k| (*k).to_owned()).collect();
    let blueprint = own.map(|(consumes, produces)| Blueprint {
        id: id.into(),
        name: format!("Modül {id}"),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Oku".into()],
        builtin: false,
        consumes: list(consumes),
        produces: list(produces),
        formats: vec![],
        answers: Default::default(),
    });
    modules::install(&w.deps, &w.owner, id, InstallInput { blueprint })
        .await
        .unwrap();
}

/// An agent through a new key that may only read and work the flow: its node and its context.
async fn agent(w: &World, name: &str) -> (String, Ctx) {
    let key = api_keys::create(
        &w.deps,
        &w.owner,
        CreateKey {
            name: name.into(),
            scopes: vec!["workspace.read".into(), "flow.work".into()],
        },
    )
    .await
    .unwrap();
    let principal = api_keys::authenticate(&w.deps, &key.plaintext)
        .await
        .unwrap();
    let client = ClientInfo {
        name: name.into(),
        version: "1.0".into(),
        protocol_version: "2025-06-18".into(),
    };
    let connection = agents::register_initialize(&w.deps, &principal, client, FIXED_NOW)
        .await
        .unwrap();
    (
        format!("agent-{}", key.id.as_uuid()),
        api_keys::ctx_for_agent(&principal, connection, FIXED_NOW),
    )
}

fn lead(module_id: &str, key: &str) -> EmitInput {
    EmitInput {
        module_id: module_id.into(),
        kind: "raw_lead".into(),
        title: format!("Aday {key}"),
        summary: String::new(),
        link: None,
        data: Some(
            json!({"name": format!("Aday {key}"), "website": format!("https://{key}.example.test")}),
        ),
        inputs: vec![],
        request_key: key.into(),
    }
}

fn port(module_id: &str, topic: &str, side: Side, connected: bool) -> PortInput {
    PortInput {
        module_id: module_id.into(),
        topic: topic.into(),
        side,
        connected,
        waiting: false,
    }
}

async fn inbox(
    w: &World,
    ctx: &Ctx,
    topic: Option<&str>,
) -> Result<Vec<flow::RecordOut>, AppError> {
    let input = RecordsInput {
        module_id: String::new(),
        view: RecordsView::Inbox,
        topic: topic.map(str::to_owned),
        limit: None,
    };
    Ok(flow::records(&w.deps, ctx, input).await?.records)
}

fn line(g: &GraphOut, from: &str, to: &str) -> bool {
    g.edges.iter().any(|e| e.from == from && e.to == to)
}

#[tokio::test]
async fn an_agent_writes_to_a_topic_with_no_module_and_a_person_takes_it_off() {
    let w = world().await;
    install(&w, "taker", Some((&["raw_lead"], &[]))).await;
    let (node, me) = agent(&w, "Araştırıcı").await;

    let out = flow::emit(&w.deps, &me, lead("", "bir")).await.unwrap();
    assert_eq!(out.record.producer, node);
    assert_eq!(out.consumers, ["taker"]);
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(line(&g, &node, "taker"), "{:?}", g.edges);
    let shown = g.outside.iter().find(|o| o.id == node).unwrap();
    assert_eq!(
        (shown.name.as_str(), &shown.outputs[..]),
        ("Araştırıcı", &["raw_lead".to_owned()][..])
    );

    // One line off: the topic goes on without the module at its end.
    let wire = |connected| WireInput {
        from: node.clone(),
        to: "taker".into(),
        connected,
        kind: None,
        seat: false,
        side: None,
    };
    let g = flow::wire(&w.deps, &w.owner, wire(false)).await.unwrap();
    assert!(!line(&g, &node, "taker"));
    let out = flow::emit(&w.deps, &me, lead("", "iki")).await.unwrap();
    assert!(out.consumers.is_empty(), "{:?}", out.consumers);
    assert!(
        g.nodes
            .iter()
            .any(|n| n.id == "taker" && n.inputs[0].waiting == 0)
    );
    let g = flow::wire(&w.deps, &w.owner, wire(true)).await.unwrap();
    assert!(line(&g, &node, "taker"));

    // The output off: writing does not bring it back, and the agent alone may not.
    let off = port(&node, "raw_lead", Side::Output, false);
    let g = topics::port_set(&w.deps, &w.owner, off).await.unwrap();
    assert!(g.outside.is_empty());
    let refused = flow::emit(&w.deps, &me, lead("", "uc")).await.unwrap_err();
    assert_eq!(refused.details["reason"], "taken_off");
    let again = topics::port_set(&w.deps, &me, port("", "raw_lead", Side::Output, true)).await;
    let again = again.unwrap_err();
    assert_eq!(again.code, ErrorCode::Forbidden);
    assert_eq!(again.details["reason"], "taken_off");
    let on = port(&node, "raw_lead", Side::Output, true);
    topics::port_set(&w.deps, &w.owner, on).await.unwrap();
    flow::emit(&w.deps, &me, lead("", "uc")).await.unwrap();
}

#[tokio::test]
async fn an_agent_listens_to_a_topic_with_no_module() {
    let w = world().await;
    install(&w, "finder", Some((&[], &["raw_lead"]))).await;
    let (node, me) = agent(&w, "Dinleyen").await;
    let (_, other) = agent(&w, "Başkası").await;

    topics::port_set(&w.deps, &me, port("", "raw_lead", Side::Input, true))
        .await
        .unwrap();
    let out = flow::emit(&w.deps, &w.owner, lead("finder", "bir"))
        .await
        .unwrap();
    assert_eq!(out.consumers, std::slice::from_ref(&node));
    // What it writes itself it does not hear.
    flow::emit(&w.deps, &me, lead("", "kendi")).await.unwrap();
    let got = inbox(&w, &me, Some("raw_lead")).await.unwrap();
    assert_eq!(
        got.iter().map(|r| r.id).collect::<Vec<_>>(),
        [out.record.id]
    );
    assert!(inbox(&w, &me, Some("idea")).await.unwrap().is_empty());

    // It waits in its own work, in nobody else's.
    let waits = |ctx: Ctx| {
        let (deps, node) = (w.deps.clone(), node.clone());
        async move {
            let items = work::pending(&deps, &ctx).await.unwrap().items;
            items.iter().any(
                |i| matches!(&i.kind, WorkKind::FlowInbox { module_id, .. } if *module_id == node),
            )
        }
    };
    assert!(waits(me.clone()).await);
    assert!(!waits(other.clone()).await);
    assert!(!waits(w.owner.clone()).await);

    let mark = |module_id: &str| AckInput {
        module_id: module_id.into(),
        topic: None,
        record_ids: vec![out.record.id],
        outcome: ReceiptOutcome::Used,
        note: String::new(),
    };
    let elsewhere = AckInput {
        topic: Some("idea".into()),
        ..mark("")
    };
    let elsewhere = flow::ack(&w.deps, &me, elsewhere).await.unwrap_err();
    assert_eq!(elsewhere.details["topic"], "raw_lead");
    let stranger = flow::ack(&w.deps, &other, mark(&node)).await.unwrap_err();
    assert_eq!(stranger.details["reason"], "module_not_assigned");
    assert_eq!(flow::ack(&w.deps, &me, mark("")).await.unwrap().marked, 1);
    assert!(inbox(&w, &me, None).await.unwrap().is_empty());

    // Two agents on one topic need no module at all.
    flow::emit(&w.deps, &other, lead("", "ajandan"))
        .await
        .unwrap();
    assert_eq!(inbox(&w, &me, None).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_builtin_module_works_what_an_agent_wrote() {
    let w = world().await;
    install(&w, "prospects", None).await;
    let (node, me) = agent(&w, "Araştırıcı").await;
    let on = port("prospects", "raw_lead", Side::Input, true);
    topics::port_set(&w.deps, &w.owner, on).await.unwrap();
    let out = flow::emit(&w.deps, &me, lead("", "bir")).await.unwrap();
    assert_eq!(out.receipts.len(), 1, "{out:?}");
    assert_eq!(
        out.receipts[0].outcome,
        ReceiptOutcome::Used,
        "{:?}",
        out.receipts
    );
    assert!(line(
        &flow::graph(&w.deps, &w.owner).await.unwrap(),
        &node,
        "prospects"
    ));
}

#[tokio::test]
async fn only_an_agent_goes_without_a_module() {
    let w = world().await;
    let person = flow::emit(&w.deps, &w.owner, lead("", "bir"))
        .await
        .unwrap_err();
    assert_eq!(person.details["field"], "module_id");
    let (_, me) = agent(&w, "Biri").await;
    let unknown = EmitInput {
        kind: "bilinmeyen_konu".into(),
        ..lead("", "iki")
    };
    let unknown = flow::emit(&w.deps, &me, unknown).await.unwrap_err();
    assert_eq!(unknown.details["reason"], "unknown_topic");
    // Another agent's name is not its to write under.
    let (node, _) = agent(&w, "Öteki").await;
    let posing = flow::emit(&w.deps, &me, lead(&node, "uc"))
        .await
        .unwrap_err();
    assert_eq!(posing.details["reason"], "not_writing");
    // Nor a person's, once the agent writes there.
    let hers = agent_writes(&w, "Üçüncü").await;
    let posing = flow::emit(&w.deps, &w.owner, lead(&hers, "dort"))
        .await
        .unwrap_err();
    assert_eq!(posing.details["reason"], "not_writing");
}

async fn agent_writes(w: &World, name: &str) -> String {
    let (node, me) = agent(w, name).await;
    flow::emit(&w.deps, &me, lead("", "ilk")).await.unwrap();
    node
}

#[tokio::test]
async fn a_line_is_put_on_whole_or_not_at_all() {
    let w = world().await;
    let (writer, me) = agent(&w, "Yazan").await;
    let (hearer, _) = agent(&w, "Dinleyen").await;
    let wire = |to: &str, connected, kind: Option<&str>| WireInput {
        from: writer.clone(),
        to: to.into(),
        connected,
        kind: kind.map(str::to_owned),
        seat: false,
        side: None,
    };
    // One end is nobody's: the other does not open either.
    let nobody = format!("agent-{}", uuid::Uuid::from_u128(9));
    let e = flow::wire(&w.deps, &w.owner, wire(&nobody, true, Some("raw_lead")))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(g.outside.is_empty(), "{:?}", g.outside);

    let g = flow::wire(&w.deps, &w.owner, wire(&hearer, true, Some("raw_lead")))
        .await
        .unwrap();
    assert!(line(&g, &writer, &hearer));
    // Said again, with no topic: it stands so already.
    flow::wire(&w.deps, &w.owner, wire(&hearer, true, None))
        .await
        .unwrap();
    // Cut, and an end taken off since: naming the topic brings the whole line back.
    flow::wire(&w.deps, &w.owner, wire(&hearer, false, None))
        .await
        .unwrap();
    let off = port(&writer, "raw_lead", Side::Output, false);
    topics::port_set(&w.deps, &w.owner, off).await.unwrap();
    let bare = flow::wire(&w.deps, &w.owner, wire(&hearer, true, None)).await;
    assert_eq!(bare.unwrap_err().details["reason"], "kind_needed");
    let g = flow::wire(&w.deps, &w.owner, wire(&hearer, true, Some("raw_lead")))
        .await
        .unwrap();
    assert!(line(&g, &writer, &hearer));

    // A key taken away hears nothing, and is not said to.
    let key = hearer.trim_start_matches("agent-").parse().unwrap();
    api_keys::revoke(&w.deps, &w.owner, jt_tenancy::ApiKeyId(key))
        .await
        .unwrap();
    let out = flow::emit(&w.deps, &me, lead("", "son")).await.unwrap();
    assert!(out.consumers.is_empty(), "{:?}", out.consumers);
}

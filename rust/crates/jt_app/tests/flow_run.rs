//! A module's runner (`jt_app::usecases::flow_run`): Jeeta itself calls a connected MCP tool with
//! the records waiting for a module, puts the answer down as that module's record and marks what
//! it sent.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::shop::ShopError;
use jt_app::usecases::flow::{self, EmitInput, RecordsInput, RecordsView, Side};
use jt_app::usecases::flow_run::{self, RunReport, RunnerInput};
use jt_app::usecases::jobs;
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::topics::{self, PortInput};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::Credential;
use jt_testkit::fakes::{
    FIXED_NOW, FixedTokenGen, InMemoryUow, ScriptedRegistry, ScriptedShop, deps,
};
use serde_json::{Value, json};
use time::Duration;

const ENDPOINT: &str = "https://tools.example.test/mcp";

struct World {
    deps: Deps,
    owner: Ctx,
    tool: CapabilityId,
    shop: Arc<ScriptedShop>,
}

fn custom(id: &str, consumes: &[&str], produces: &[&str]) -> Blueprint {
    Blueprint {
        id: id.into(),
        name: format!("Modül {id}"),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Oku".into(), "Üret".into()],
        builtin: false,
        consumes: consumes.iter().map(|k| (*k).to_owned()).collect(),
        produces: produces.iter().map(|k| (*k).to_owned()).collect(),
        formats: vec![],
        answers: Default::default(),
    }
}

/// A workspace with a trend watcher, an idea maker fed by it and a verified `tool_mcp`
/// connection; the scripted tool answers nothing until a test queues an answer.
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
        ("trend-watch", custom("trend-watch", &[], &["trend"])),
        ("idea-maker", custom("idea-maker", &["trend"], &["idea"])),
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
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "tool_mcp".into(),
            name: "Fikir aracı".into(),
            connector_public: json!({
                "provider": "mcp",
                "endpoint": ENDPOINT,
                "hosts": ["tools.example.test"],
            }),
            ..Default::default()
        },
        FIXED_NOW - Duration::days(2),
    )
    .unwrap();
    cap.external_id = Some(ENDPOINT.into());
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(FIXED_NOW - Duration::days(1));
    let tool = cap.id;
    let cred = Credential::Bearer {
        token: "invented-tool-token".into(),
    };
    let sealed = d
        .seal
        .seal(ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let mut repos = d.uow.tenant(ws).await.unwrap();
    repos
        .capabilities()
        .insert(cap, Some(sealed))
        .await
        .unwrap();
    repos.commit().await.unwrap();

    let shop = ScriptedShop::new();
    d.connectors = Arc::new(ScriptedRegistry::new().with_shop(shop.clone()));
    World {
        deps: d,
        owner,
        tool,
        shop,
    }
}

async fn trend(w: &World, key: &str) -> flow::RecordOut {
    flow::emit(
        &w.deps,
        &w.owner,
        EmitInput {
            module_id: "trend-watch".into(),
            kind: "trend".into(),
            title: format!("Figür trendi {key}"),
            summary: "Bu hafta iki katına çıktı.".into(),
            link: None,
            data: Some(json!({"topic": "figür", "strength": 0.8})),
            inputs: vec![],
            request_key: key.into(),
        },
    )
    .await
    .unwrap()
    .record
}

fn runner(w: &World) -> RunnerInput {
    RunnerInput {
        capability_id: w.tool,
        module_id: "idea-maker".into(),
        enabled: true,
        tool: "make_ideas".into(),
        arguments: Some(
            json!({"topic": "{{title}}", "detail": "{{data}}", "note": "Tür: {{kind}}"}),
        ),
        produces: Some("idea".into()),
    }
}

async fn records(w: &World, module: &str, view: RecordsView) -> Vec<flow::RecordOut> {
    flow::records(
        &w.deps,
        &w.owner,
        RecordsInput {
            module_id: module.into(),
            view,
            limit: None,
            topic: None,
        },
    )
    .await
    .unwrap()
    .records
}

fn answer(text: &str, data: Value) -> Result<Value, ShopError> {
    Ok(json!({"content": [{"type": "text", "text": text}], "structuredContent": data}))
}

#[tokio::test]
async fn a_waiting_record_is_sent_to_the_tool_and_its_answer_is_put_down() {
    let w = world().await;
    let t = trend(&w, "t1").await;
    let set = flow_run::runner_set(&w.deps, &w.owner, runner(&w))
        .await
        .unwrap();
    assert_eq!(set.runner.tool, "make_ideas");

    w.shop.answer(answer(
        "Figür yapım videosu\nAtölyede bir günü göster.",
        json!({"ideas": 1}),
    ));
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(
        report,
        RunReport {
            sent: 1,
            used: 1,
            skipped: 0,
            stopped: 0
        }
    );

    let calls = w.shop.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].endpoint, ENDPOINT);
    assert_eq!(calls[0].tool, "make_ideas");
    assert_eq!(calls[0].token.as_deref(), Some("invented-tool-token"));
    assert_eq!(
        calls[0].arguments,
        json!({"topic": "Figür trendi t1", "detail": {"topic": "figür", "strength": 0.8}, "note": "Tür: trend"})
    );

    let produced = records(&w, "idea-maker", RecordsView::Produced).await;
    assert_eq!(produced.len(), 1);
    assert_eq!(produced[0].kind, "idea");
    assert_eq!(produced[0].title, "Figür yapım videosu");
    assert_eq!(produced[0].data, json!({"ideas": 1}));
    assert_eq!(produced[0].inputs, vec![t.id]);
    assert!(
        records(&w, "idea-maker", RecordsView::Inbox)
            .await
            .is_empty()
    );

    // Nothing waits any more: the next run sends nothing.
    let again = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(again, RunReport::default());
    assert_eq!(w.shop.calls().len(), 1);

    // The graph lists the runner.
    let graph = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert_eq!(graph.runners.len(), 1);
    assert_eq!(graph.runners[0].capability_id, w.tool);
}

#[tokio::test]
async fn an_unreachable_tool_marks_nothing_and_an_unknown_outcome_is_not_sent_again() {
    let w = world().await;
    trend(&w, "t1").await;
    flow_run::runner_set(&w.deps, &w.owner, runner(&w))
        .await
        .unwrap();

    // Nothing scripted: the tool cannot be reached; the record keeps waiting.
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(report.stopped, 1);
    assert_eq!(report.sent, 0);
    assert_eq!(records(&w, "idea-maker", RecordsView::Inbox).await.len(), 1);

    // The call went out but no answer is known: skipped, and never sent again.
    w.shop.answer(Err(ShopError::Unknown));
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!((report.sent, report.skipped), (1, 1));
    assert!(
        records(&w, "idea-maker", RecordsView::Inbox)
            .await
            .is_empty()
    );
    let received = records(&w, "idea-maker", RecordsView::Received).await;
    assert_eq!(received.len(), 1);
    assert!(
        records(&w, "idea-maker", RecordsView::Produced)
            .await
            .is_empty()
    );
    let calls = w.shop.calls().len();
    flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(w.shop.calls().len(), calls);
}

#[tokio::test]
async fn an_error_answer_is_skipped_and_a_turned_off_runner_sends_nothing() {
    let w = world().await;
    trend(&w, "t1").await;
    flow_run::runner_set(&w.deps, &w.owner, runner(&w))
        .await
        .unwrap();
    w.shop.answer(Ok(
        json!({"content": [{"type": "text", "text": "kota doldu"}], "isError": true}),
    ));
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!((report.used, report.skipped), (0, 1));
    assert!(
        records(&w, "idea-maker", RecordsView::Produced)
            .await
            .is_empty()
    );

    trend(&w, "t2").await;
    let mut off = runner(&w);
    off.enabled = false;
    flow_run::runner_set(&w.deps, &w.owner, off).await.unwrap();
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(report, RunReport::default());
    assert_eq!(records(&w, "idea-maker", RecordsView::Inbox).await.len(), 1);

    // The job runs the same for every active workspace with a verified tool.
    let mut on = runner(&w);
    on.arguments = None;
    flow_run::runner_set(&w.deps, &w.owner, on).await.unwrap();
    w.shop.answer(answer("Bir fikir daha", json!({})));
    let job = jobs::run_flow_run(&w.deps, FIXED_NOW).await;
    assert_eq!((job.touched, job.changed, job.failed), (1, 1, 0));
    let last = w.shop.calls().pop().unwrap();
    assert_eq!(last.arguments["title"], "Figür trendi t2");
    assert_eq!(last.arguments["kind"], "trend");
}

#[tokio::test]
async fn only_a_person_sets_a_runner_and_it_is_checked_whole() {
    let w = world().await;
    let mut agent = w.owner.clone();
    agent.actor = jt_ledger::Actor::System {
        component: "test".into(),
    };
    let e = flow_run::runner_set(&w.deps, &agent, runner(&w))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(e.details["reason"], "person_only");

    let mut bad = runner(&w);
    bad.produces = Some("sale".into());
    let e = flow_run::runner_set(&w.deps, &w.owner, bad)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);

    let mut bad = runner(&w);
    bad.module_id = "trend-watch".into();
    bad.produces = None;
    let e = flow_run::runner_set(&w.deps, &w.owner, bad)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);

    let mut bad = runner(&w);
    bad.tool = "make ideas!".into();
    let e = flow_run::runner_set(&w.deps, &w.owner, bad)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);

    let mut bad = runner(&w);
    bad.arguments = Some(json!(["not", "an", "object"]));
    let e = flow_run::runner_set(&w.deps, &w.owner, bad)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
}

/// The tool sits in the module it works: setting its runner seats it there, turning the runner
/// off or moving it takes the seat with it, and taking it out of the seat on the map stops it.
#[tokio::test]
async fn a_runner_sits_in_its_module_and_leaving_the_seat_stops_it() {
    let w = world().await;
    let holder = format!("src:{}", w.tool.0);
    let seat_of = |g: &flow::GraphOut, module: &str| {
        g.nodes
            .iter()
            .find(|n| n.id == module)
            .unwrap()
            .seat
            .clone()
    };
    flow_run::runner_set(&w.deps, &w.owner, runner(&w))
        .await
        .unwrap();
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert_eq!(seat_of(&g, "idea-maker"), vec![holder.clone()]);

    // Moved to another module: the seat moves with it.
    let mut moved = runner(&w);
    moved.module_id = "trend-watch".into();
    moved.produces = Some("trend".into());
    let e = flow_run::runner_set(&w.deps, &w.owner, moved)
        .await
        .unwrap_err();
    // trend-watch takes nothing in: a runner has nothing to send it.
    assert_eq!(e.code, ErrorCode::Validation);
    let mut off = runner(&w);
    off.enabled = false;
    flow_run::runner_set(&w.deps, &w.owner, off).await.unwrap();
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(seat_of(&g, "idea-maker").is_empty());

    // Back on, then taken out of the seat on the map: the runner is off and sends nothing.
    flow_run::runner_set(&w.deps, &w.owner, runner(&w))
        .await
        .unwrap();
    flow::wire(
        &w.deps,
        &w.owner,
        flow::WireInput {
            from: holder.clone(),
            to: "idea-maker".into(),
            connected: false,
            kind: None,
            seat: true,
            side: None,
        },
    )
    .await
    .unwrap();
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(seat_of(&g, "idea-maker").is_empty());
    let r = g
        .runners
        .iter()
        .find(|r| r.capability_id == w.tool)
        .unwrap();
    assert!(!r.runner.enabled);
    trend(&w, "t9").await;
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(report, RunReport::default());
}

/// A connected tool on a topic by itself: no module holds it, what waits at its own input is sent
/// to it and its answer goes to the topic it writes to, under its own name.
#[tokio::test]
async fn a_tool_on_a_topic_by_itself_is_sent_what_waits_and_answers_under_its_own_name() {
    let w = world().await;
    let own = format!("src-{}", w.tool.0);
    for (topic, side) in [("trend", Side::Input), ("idea", Side::Output)] {
        topics::port_set(
            &w.deps,
            &w.owner,
            PortInput {
                module_id: own.clone(),
                side,
                topic: topic.into(),
                connected: true,
                waiting: false,
            },
        )
        .await
        .unwrap();
    }
    flow_run::runner_set(
        &w.deps,
        &w.owner,
        RunnerInput {
            module_id: own.clone(),
            ..runner(&w)
        },
    )
    .await
    .unwrap();
    let t = trend(&w, "t1").await;
    w.shop.answer(answer("Figür yapım videosu", json!({})));
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!((report.sent, report.used), (1, 1));
    let produced = records(&w, &own, RecordsView::Produced).await;
    assert_eq!(produced.len(), 1);
    assert_eq!(produced[0].producer, own);
    assert_eq!(produced[0].inputs, vec![t.id]);

    // Its output taken off: the tool is not called, and what it was to work waits.
    let off = PortInput {
        module_id: own.clone(),
        side: Side::Output,
        topic: "idea".into(),
        connected: false,
        waiting: false,
    };
    topics::port_set(&w.deps, &w.owner, off).await.unwrap();
    trend(&w, "t2").await;
    let report = flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(report.sent, 0);
    assert_eq!(records(&w, &own, RecordsView::Produced).await.len(), 1);
    assert_eq!(records(&w, &own, RecordsView::Inbox).await.len(), 1);

    // Another tool's place is not taken for it.
    let other = flow_run::runner_set(
        &w.deps,
        &w.owner,
        RunnerInput {
            module_id: format!("src-{}", uuid::Uuid::from_u128(7)),
            ..runner(&w)
        },
    )
    .await
    .unwrap_err();
    assert_eq!(other.code, ErrorCode::Validation);
}

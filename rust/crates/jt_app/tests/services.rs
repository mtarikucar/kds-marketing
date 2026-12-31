//! Services and jobs (`jt_app::usecases::services`): asking whoever does a job without knowing
//! who, the answer coming back, and calling a job off.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::usecases::agents::{self, ClientInfo};
use jt_app::usecases::api_keys::{self, CreateKey};
use jt_app::usecases::flow;
use jt_app::usecases::flow_context::{self, SourceCallInput};
use jt_app::usecases::flow_run;
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::services::{
    self, AnswerInput, AskInput, CancelInput, JobOut, JobState, JobsInput, JobsView, ProvideInput,
    Said, ServiceInput,
};
use jt_app::usecases::topics::{self, TopicInput};
use jt_app::usecases::work::{self, WorkKind};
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
use uuid::Uuid;

const ENDPOINT: &str = "https://tools.example.test/mcp";

struct World {
    deps: Deps,
    owner: Ctx,
    tool: CapabilityId,
    shop: Arc<ScriptedShop>,
}

/// A workspace with the types of a price question, one of the workspace's own modules and a
/// verified connected tool.
async fn world() -> World {
    let uow = InMemoryUow::new();
    let mut d = Deps {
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
    let ws = owner.workspace_id;
    jt_testkit::flows::activate_workspace(&deps(Arc::new(uow.clone())), ws).await;
    let blueprint = Blueprint {
        id: "fiyat".into(),
        name: "Fiyat masası".into(),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Oku".into()],
        builtin: false,
        consumes: vec![],
        produces: vec!["trend".into()],
        formats: vec![],
        answers: Default::default(),
    };
    let blueprint = Some(blueprint);
    modules::install(&d, &owner, "fiyat", InstallInput { blueprint })
        .await
        .unwrap();
    for (topic, fields) in [
        (
            "price_question",
            json!([{"name": "what", "type": "text", "required": true}]),
        ),
        (
            "price_answer",
            json!([{"name": "amount", "type": "number", "required": true}]),
        ),
    ] {
        let input = TopicInput {
            topic: topic.into(),
            type_key: None,
            label: None,
            description: None,
            fields: Some(serde_json::from_value(fields).unwrap()),
        };
        topics::topic_save(&d, &owner, input).await.unwrap();
    }

    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "tool_mcp".into(),
            name: "Fiyat aracı".into(),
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

fn price(long: bool) -> ServiceInput {
    ServiceInput {
        service: "price".into(),
        label: Some("Fiyat sor".into()),
        description: None,
        request: Some("price_question".into()),
        response: Some("price_answer".into()),
        long: Some(long),
        timeout_s: Some(600),
        remove: false,
    }
}

async fn provide(w: &World, ctx: &Ctx, provider: &str) -> Result<services::ServiceOut, AppError> {
    let input = ProvideInput {
        service: "price".into(),
        provider: provider.into(),
        tool: provider.starts_with("src-").then(|| "quote".into()),
        connected: true,
    };
    services::service_provide(&w.deps, ctx, input).await
}

fn question(key: &str) -> AskInput {
    AskInput {
        service: "price".into(),
        request: json!({"what": "kupa"}),
        request_key: key.into(),
        module_id: None,
        wait_s: Some(0),
    }
}

async fn ask(w: &World, ctx: &Ctx, key: &str) -> Result<JobOut, AppError> {
    services::service_ask(&w.deps, ctx, question(key)).await
}

/// Asks and stays on the line.
async fn ask_and_wait(w: &World, ctx: &Ctx, key: &str) -> JobOut {
    let input = AskInput {
        wait_s: Some(5),
        ..question(key)
    };
    services::service_ask(&w.deps, ctx, input).await.unwrap()
}

fn word(call_id: Uuid, said: Said) -> AnswerInput {
    AnswerInput {
        call_id,
        said,
        progress: None,
        note: None,
        response: None,
    }
}

async fn answer(w: &World, ctx: &Ctx, input: AnswerInput) -> Result<JobOut, AppError> {
    services::service_answer(&w.deps, ctx, input).await
}

async fn done(w: &World, ctx: &Ctx, id: Uuid, amount: Value) -> Result<JobOut, AppError> {
    let input = AnswerInput {
        response: Some(json!({ "amount": amount })),
        ..word(id, Said::Done)
    };
    answer(w, ctx, input).await
}

async fn read(w: &World, ctx: &Ctx, id: Uuid) -> JobOut {
    let input = JobsInput {
        call_id: Some(id),
        ..JobsInput::default()
    };
    let out = services::jobs(&w.deps, ctx, input).await.unwrap();
    out.jobs.into_iter().next().unwrap()
}

async fn for_me(w: &World, ctx: &Ctx) -> Vec<Uuid> {
    let input = JobsInput {
        view: JobsView::ForMe,
        ..JobsInput::default()
    };
    let out = services::jobs(&w.deps, ctx, input).await.unwrap();
    out.jobs.into_iter().map(|j| j.id).collect()
}

fn reason(e: &AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

fn later(ctx: &Ctx, minutes: i64) -> Ctx {
    Ctx {
        now: FIXED_NOW + Duration::minutes(minutes),
        ..ctx.clone()
    }
}

/// Acceptance of #684: the asker says and hears the same whoever answers, an agent, a module or
/// a connected tool, and with nobody there it is told so.
#[tokio::test]
async fn who_answers_changes_and_the_asker_does_not_notice() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(false))
        .await
        .unwrap();
    let (_, asker) = agent(&w, "Satışçı").await;
    let (node, first) = agent(&w, "Fiyatçı").await;

    let e = ask(&w, &asker, "bir").await.unwrap_err();
    assert_eq!((e.code, reason(&e)), (ErrorCode::Conflict, "no_provider"));

    // An agent takes the free place by itself.
    let s = provide(&w, &first, "").await.unwrap();
    assert_eq!(s.provider_name.as_deref(), Some("Fiyatçı"));
    let call = ask(&w, &asker, "bir").await.unwrap();
    assert_eq!(call.state, JobState::Asked);
    // The same key is the same question.
    assert_eq!(ask(&w, &asker, "bir").await.unwrap().id, call.id);
    let pending = work::pending(&w.deps, &first).await.unwrap();
    assert!(pending.items.iter().any(|i| matches!(
        &i.kind,
        WorkKind::ServiceCalls { module_id, count: 1, .. } if *module_id == node
    )));
    let e = done(&w, &first, call.id, json!("on")).await.unwrap_err();
    assert_eq!(reason(&e), "type");
    done(&w, &first, call.id, json!(10)).await.unwrap();
    let heard = read(&w, &asker, call.id).await;
    assert_eq!(
        (heard.state, heard.response),
        (JobState::Done, Some(json!({"amount": 10})))
    );
    let e = done(&w, &first, call.id, json!(11)).await.unwrap_err();
    assert_eq!(reason(&e), "closed");

    // Another agent does not push it out; a person puts a module there, and what nobody took yet
    // goes to it.
    let open = ask(&w, &asker, "iki").await.unwrap();
    let e = provide(&w, &asker, "").await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(for_me(&w, &first).await, [open.id]);
    provide(&w, &w.owner, "fiyat").await.unwrap();
    let taken = done(&w, &w.owner, open.id, json!(12)).await.unwrap();
    assert_eq!(taken.state, JobState::Done);

    // Then a connected tool: Jeeta asks it itself.
    let source = format!("src-{}", w.tool.0);
    provide(&w, &w.owner, &source).await.unwrap();
    w.shop.answer(Ok(
        json!({"content": [], "structuredContent": {"amount": 14}}),
    ));
    let call = ask_and_wait(&w, &asker, "üç").await;
    assert_eq!(
        (call.state, call.response),
        (JobState::Done, Some(json!({"amount": 14})))
    );
    let sent = w.shop.calls();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].tool.as_str(), &sent[0].arguments),
        ("quote", &json!({"what": "kupa"}))
    );
    // An answer of another shape is no answer.
    w.shop
        .answer(Ok(json!({"content": [], "structuredContent": {}})));
    let call = ask_and_wait(&w, &asker, "dört").await;
    assert_eq!(
        (call.state, call.note.as_str()),
        (JobState::Failed, "tool_answer_unfit")
    );

    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert_eq!(g.services[0].provider_name.as_deref(), Some("Fiyat aracı"));
    assert_eq!(g.services[0].askers, [call.asker.unwrap()]);
}

#[tokio::test]
async fn a_question_nobody_took_goes_to_the_tool_that_comes_next() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(false))
        .await
        .unwrap();
    provide(&w, &w.owner, "fiyat").await.unwrap();
    let call = ask(&w, &w.owner, "bir").await.unwrap();
    provide(&w, &w.owner, &format!("src-{}", w.tool.0))
        .await
        .unwrap();
    w.shop.answer(Ok(
        json!({"content": [], "structuredContent": {"amount": 7}}),
    ));
    flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    let heard = read(&w, &w.owner, call.id).await;
    assert_eq!(heard.response, Some(json!({"amount": 7})));
    // Answered once: the next run asks nothing.
    flow_run::run_workspace(&w.deps, w.owner.workspace_id)
        .await
        .unwrap();
    assert_eq!(w.shop.calls().len(), 1);
}

#[tokio::test]
async fn an_answer_that_does_not_come_in_time_is_seen_and_a_job_gets_its_time_again() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(true))
        .await
        .unwrap();
    let (_, me) = agent(&w, "Fiyatçı").await;
    provide(&w, &me, "").await.unwrap();
    let lost = ask(&w, &w.owner, "bir").await.unwrap();
    let kept = ask(&w, &w.owner, "iki").await.unwrap();
    let step = |progress, note: &str| AnswerInput {
        progress: Some(progress),
        note: Some(note.into()),
        ..word(kept.id, Said::Progress)
    };
    let half = answer(&w, &later(&me, 9), step(50, "yarısı bitti"))
        .await
        .unwrap();
    assert_eq!((half.state, half.progress), (JobState::Accepted, Some(50)));

    let late = later(&me, 12);
    let e = done(&w, &late, lost.id, json!(1)).await.unwrap_err();
    assert_eq!(reason(&e), "timed_out");
    assert_eq!(
        done(&w, &late, kept.id, json!(2)).await.unwrap().state,
        JobState::Done
    );
    let input = JobsInput::default();
    let all = services::jobs(&w.deps, &later(&w.owner, 12), input)
        .await
        .unwrap()
        .jobs;
    let state = |id| all.iter().find(|j| j.id == id).unwrap().state;
    assert_eq!(state(lost.id), JobState::TimedOut);
    assert_eq!(state(kept.id), JobState::Done);
}

/// Acceptance of #685: a job is watched and called off, and one called off spends nothing more.
#[tokio::test]
async fn a_job_called_off_spends_nothing_more() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(true))
        .await
        .unwrap();
    let (_, me) = agent(&w, "Fiyatçı").await;
    let (_, other) = agent(&w, "Başkası").await;
    provide(&w, &w.owner, "fiyat").await.unwrap();
    flow::wire(
        &w.deps,
        &w.owner,
        flow::WireInput {
            from: format!("src:{}", w.tool.0),
            to: "fiyat".into(),
            connected: true,
            kind: None,
            seat: false,
            side: None,
        },
    )
    .await
    .unwrap();
    let spend = || SourceCallInput {
        module_id: "fiyat".into(),
        capability_id: w.tool,
        tool: "paid".into(),
        arguments: None,
    };

    let call = ask(&w, &w.owner, "bir").await.unwrap();
    let at_work = AnswerInput {
        note: Some("second shop".into()),
        ..word(call.id, Said::Accepted)
    };
    answer(&w, &me, at_work).await.unwrap();
    let e = answer(&w, &other, word(call.id, Said::Accepted))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "taken");
    w.shop.answer(Ok(json!({"content": []})));
    flow_context::source_call(&w.deps, &me, spend())
        .await
        .unwrap();

    let off = |id| CancelInput { id, source: None };
    let e = services::job_cancel(&w.deps, &other, off(call.id))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    let out = services::job_cancel(&w.deps, &w.owner, off(call.id))
        .await
        .unwrap();
    assert_eq!(
        (out.jobs[0].state, out.jobs[0].note.as_str()),
        (JobState::Cancelling, ""),
        "what it was doing is over"
    );
    let e = flow_context::source_call(&w.deps, &me, spend())
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "called_off");
    assert_eq!(w.shop.calls().len(), 1);
    // Nor does it have another spend for it.
    let e = ask(&w, &me, "üç").await.unwrap_err();
    assert_eq!(reason(&e), "called_off");
    // Its next word tells it, and moves nothing.
    let told = answer(&w, &me, word(call.id, Said::Progress))
        .await
        .unwrap();
    assert_eq!(told.state, JobState::Cancelling);
    let over = answer(&w, &me, word(call.id, Said::Stopped)).await.unwrap();
    assert_eq!(over.state, JobState::Cancelled);
    w.shop.answer(Ok(json!({"content": []})));
    flow_context::source_call(&w.deps, &me, spend())
        .await
        .unwrap();

    // One nobody took is over at once.
    let call = ask(&w, &w.owner, "iki").await.unwrap();
    let out = services::job_cancel(&w.deps, &w.owner, off(call.id))
        .await
        .unwrap();
    assert_eq!(out.jobs[0].state, JobState::Cancelled);
}

#[tokio::test]
async fn a_service_keeps_its_types_and_a_tool_is_a_persons_to_set() {
    let w = world().await;
    let nothing = ServiceInput {
        response: Some("no_such".into()),
        ..price(false)
    };
    let e = services::service_save(&w.deps, &w.owner, nothing)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "unknown_type");
    services::service_save(&w.deps, &w.owner, price(false))
        .await
        .unwrap();
    let other = ServiceInput {
        response: Some("price_question".into()),
        ..price(false)
    };
    let e = services::service_save(&w.deps, &w.owner, other)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "service_type");

    let (_, asker) = agent(&w, "Ajan").await;
    let mut manager = asker.clone();
    manager.permissions = w.owner.permissions.clone();
    let e = provide(&w, &manager, &format!("src-{}", w.tool.0))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "human_required");

    provide(&w, &w.owner, "fiyat").await.unwrap();
    ask(&w, &asker, "bir").await.unwrap();
    let gone = || ServiceInput {
        remove: true,
        request: None,
        response: None,
        ..price(false)
    };
    let e = services::service_save(&w.deps, &w.owner, gone())
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "open_calls");
    let after = later(&w.owner, 11);
    let out = services::service_save(&w.deps, &after, gone())
        .await
        .unwrap();
    assert!(out.is_none());
    let e = ask(&w, &asker, "iki").await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
}

/// An agent that never says it stopped is held back only until the call's time ends.
#[tokio::test]
async fn a_job_called_off_holds_its_agent_back_no_longer_than_its_time() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(true))
        .await
        .unwrap();
    let (_, me) = agent(&w, "Fiyatçı").await;
    provide(&w, &me, "").await.unwrap();
    let call = ask(&w, &w.owner, "bir").await.unwrap();
    answer(&w, &me, word(call.id, Said::Accepted))
        .await
        .unwrap();
    let off = CancelInput {
        id: call.id,
        source: None,
    };
    services::job_cancel(&w.deps, &w.owner, off).await.unwrap();
    assert!(ask(&w, &me, "iki").await.is_err());
    ask(&w, &later(&me, 11), "iki").await.unwrap();
}

/// What an agent asked for the module it works is its own to follow and to call off.
#[tokio::test]
async fn an_agent_calls_off_what_it_asked_for_its_module() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(true))
        .await
        .unwrap();
    let (_, asker) = agent(&w, "Satışçı").await;
    let (_, me) = agent(&w, "Fiyatçı").await;
    provide(&w, &me, "").await.unwrap();
    let input = AskInput {
        module_id: Some("fiyat".into()),
        ..question("bir")
    };
    let call = services::service_ask(&w.deps, &asker, input).await.unwrap();
    assert_eq!(call.asker.as_deref(), Some("fiyat"));
    let input = JobsInput {
        view: JobsView::Asked,
        ..JobsInput::default()
    };
    let mine = services::jobs(&w.deps, &asker, input).await.unwrap().jobs;
    assert_eq!(mine.iter().map(|j| j.id).collect::<Vec<_>>(), [call.id]);
    let off = CancelInput {
        id: call.id,
        source: None,
    };
    let out = services::job_cancel(&w.deps, &asker, off).await.unwrap();
    assert_eq!(out.jobs[0].state, JobState::Cancelled);
}

/// A call whose provider is gone says so while it waits.
#[tokio::test]
async fn a_call_whose_provider_left_waits_for_nobody() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(false))
        .await
        .unwrap();
    provide(&w, &w.owner, "fiyat").await.unwrap();
    let call = ask(&w, &w.owner, "bir").await.unwrap();
    assert_eq!(call.provider.as_deref(), Some("fiyat"));
    modules::remove(&w.deps, &w.owner, "fiyat").await.unwrap();
    let left = read(&w, &w.owner, call.id).await;
    assert_eq!((left.state, left.provider), (JobState::Asked, None));
}

/// A tool out of reach ends the call, and the asker who does not wait is not held.
#[tokio::test]
async fn a_tool_out_of_reach_ends_the_call_with_why() {
    let w = world().await;
    services::service_save(&w.deps, &w.owner, price(false))
        .await
        .unwrap();
    provide(&w, &w.owner, &format!("src-{}", w.tool.0))
        .await
        .unwrap();
    w.shop
        .answer(Err(jt_app::ports::shop::ShopError::Unavailable));
    let call = ask(&w, &w.owner, "bir").await.unwrap();
    assert!(call.response.is_none());
    let input = JobsInput {
        call_id: Some(call.id),
        wait_s: Some(5),
        ..JobsInput::default()
    };
    let over = services::jobs(&w.deps, &w.owner, input).await.unwrap().jobs;
    assert_eq!(
        (over[0].state, over[0].note.as_str()),
        (JobState::Failed, "tool_unreachable")
    );
}

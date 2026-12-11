//! The twin rule, behavioural half: one use case behind two surfaces gives one answer, through
//! the one router the binary serves.
//!
//! - `agents.whoami`: the same seeded user asks `GET /api/whoami` with their panel session and
//!   `jeeta.agent.whoami` with an API key they issued. Workspace, role and permissions are
//!   identical; only the actor and the credential differ, by design: the human with a session in
//!   the panel, the agent on the human's authority with an API key over MCP.
//! - `strategy.get`: after an approval, `GET /api/strategy` and `jeeta.strategy.get` answer the
//!   same JSON, field for field: the knowledge base's compatibility projection (design
//!   2026-11-19 §5.4), with the owner's card and rules edits in it at once.
//! - `strategy.knowledge_get`: `GET /api/knowledge` and `jeeta.strategy.knowledge_get` answer
//!   the same knowledge base, field for field.
//! - `strategy.archive`: once an approval seeded the knowledge base, which keeps the frame, both
//!   surfaces refuse it: the panel as every write of the old strategy page
//!   (`use_knowledge_base`), the tool as the archive itself (`use_brake`).
//! - `strategy.approve`: approving a draft submitted again since it was read answers the same
//!   `CONFLICT` on both surfaces, naming the draft as it now stands.
//! - `capability.list`: after declarations, `GET /api/capabilities` answers the very list
//!   `jeeta.capability.list` answers under `capabilities`.
//! - `capability.unlink_budget`, `capability.groups.remove_member`, `capability.groups.delete`:
//!   the panel's `DELETE` routes answer the JSON their MCP tools answer for the same ids (the
//!   capability, the group, the deletion confirmed), and the same error once the group is gone.
//! - `capability.update`, `budget.items.update`, `budget.items.retire`: an edit on either gate
//!   answers what the other gate then reads (with `verification_reset` for a capability, a
//!   connector's changed account resetting it on both), and both gates give the same refusals:
//!   an edit naming nothing, a taken account, a retired item, a missing confirmation, and a body
//!   naming a field an edit does not take.
//! - `connector.health`, `connector.probe`: a NetGSM line connected on the panel (credentials
//!   entered by hand, a scripted adapter answering the probes) reads the same health on both
//!   gates, a probe answers the same outcome and status on both, failed or not, and both refuse
//!   an unknown capability alike.
//! - `events.pending`, `events.ack`, `events.list`: pages of inbound events (and the page after
//!   a cursor) read the same on both gates, an acknowledgement on either answers alike and shows
//!   on the other, and a half cursor is refused alike.
//! - `connector.hooks`: the webhook addresses (the Meta webhook and the workspace's NetGSM
//!   callback URLs with their tokens) read the same on both gates.
//! - `inbox.public.*` (comments): hide and mark handled answer
//!   alike on like items without a strategy, an unknown item is refused alike, delete and approve
//!   are refused to the agent and done by the human, and discarding a held draft answers alike.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use axum::response::Response;
use jt_app::ports::connectors::ConnectorRegistry;
use jt_app::std_impls::{RandTokenGen, SystemClock, UuidV7Gen};
use jt_app::usecases::Deps;
use jt_app::usecases::capabilities::UowChannelCatalog;
use jt_app::usecases::strategy::NoopArchivedHook;
use jt_connector::{ConnectorError, ProbeResult, Provider};
use jt_mcp::McpState;
use jt_panel_http::AppState;
use jt_pg::{PgStrategyGate, PgUnitOfWork};
use jt_testkit::TestDb;
use jt_testkit::fakes::{
    FakeAppConfig, PlainHasher, PlainSecretBox, RecordingTenantHosts, ScriptedConnector,
    ScriptedRegistry,
};
use serde_json::{Value, json};
use tower::ServiceExt;

/// The panel's router merged with the MCP endpoint's over `db`, as `jeeta serve` builds them:
/// the strategy gate answered from the database, every module held ready (the capability lock
/// has its own test, [`a_locked_module_refuses_over_both_transports_and_opens_when_connected`]).
fn app(db: &TestDb, deps: &Deps) -> Router {
    app_with_gate(
        deps,
        Arc::new(jt_testkit::fakes::ModulesReadyGate(Arc::new(
            PgStrategyGate::new(db.pool.clone()),
        ))),
    )
}

/// The same router with `gate` as it is: the database's gate checks module capabilities too.
fn app_with_gate(deps: &Deps, gate: Arc<dyn jt_app::gate::StrategyGate>) -> Router {
    let panel = AppState {
        deps: deps.clone(),
        gate: gate.clone(),
        cookie_secure: false,
        panel_dir: None,
    };
    let mcp = McpState::new(deps.clone(), gate);
    jt_panel_http::router(panel).merge(jt_mcp::http_service(mcp))
}

/// The ports over `db`'s pool, the channel catalog over the capability registry as the binary
/// builds it, with a plain-text hasher and secret box, and no provider adapter.
fn deps(db: &TestDb) -> Deps {
    deps_with(db, Arc::new(ScriptedRegistry::new()))
}

/// [`deps`] with these provider adapters.
fn deps_with(db: &TestDb, connectors: Arc<dyn ConnectorRegistry>) -> Deps {
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    Deps {
        uow: uow.clone(),
        clock: Arc::new(SystemClock),
        ids: Arc::new(UuidV7Gen),
        tokens: Arc::new(RandTokenGen),
        hasher: Arc::new(PlainHasher),
        seal: Arc::new(PlainSecretBox),
        channels: Arc::new(UowChannelCatalog::new(uow)),
        file_maintenance: Arc::new(jt_app::ports::files::NoFileMaintenance),
        media_fetch: Arc::new(jt_app::ports::files::UnavailableMediaFetcher),
        files: Arc::new(jt_app::ports::files::UnavailableFileStore),
        transition_hook: Arc::new(jt_app::ports::studio::NoStrategyTransition),
        archived_hook: Arc::new(NoopArchivedHook),
        hosts: Arc::new(RecordingTenantHosts::new()),
        apps: Arc::new(FakeAppConfig::default()),
        connectors,
        ops: std::sync::Arc::new(jt_app::ports::ops::UnknownOps),
        ops_signals: std::sync::Arc::new(jt_app::ports::ops::OpsSignals::default()),
        device_uploads: std::sync::Arc::new(
            jt_app::usecases::devices::uploads::UploadTurns::default(),
        ),
        bridge_signals: std::sync::Arc::new(jt_app::std_impls::LocalBridgeSignals::default()),
        billing: jt_app::usecases::billing::BillingConfig {
            price_minor: 123,
            price_currency: "TRY".into(),
            bank_instructions: "Synthetic bank instructions".into(),
        },
        job_lock: Arc::new(jt_testkit::fakes::FakeJobLock::new()),
        compositor: Arc::new(jt_app::ports::compose::UnavailableCompositor),
    }
}

async fn send(app: &Router, req: Request<Body>) -> Response {
    app.clone().oneshot(req).await.unwrap()
}

async fn json_body(resp: Response) -> Value {
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

/// A panel request with the session `cookie`, and a JSON `body` when given.
fn panel(method: Method, path: &str, cookie: Option<&str>, body: Option<Value>) -> Request<Body> {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("x-requested-with", "jeeta-panel");
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    match body {
        Some(body) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    }
}

/// An MCP request with `key` as the bearer, in `session` when given.
fn mcp(key: &str, session: Option<&str>, body: &Value) -> Request<Body> {
    let mut req = Request::post("/mcp")
        .header(header::HOST, "127.0.0.1")
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if let Some(session) = session {
        req = req.header("mcp-session-id", session);
    }
    req.body(Body::from(body.to_string())).unwrap()
}

/// The JSON-RPC message with this id in an SSE response body.
async fn sse_message(resp: Response, id: i64) -> Value {
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
        .find(|message| message["id"] == id)
        .expect("the response message")
}

/// The seeded owner `user` signs in to the panel (`fakes::PlainHasher` stored "test"); returns
/// the `jt_session=…` pair.
async fn sign_in(app: &Router, user: impl std::fmt::Display) -> String {
    let login = json!({ "email": format!("owner+{user}@test.local"), "password": "test" });
    let resp = send(
        app,
        panel(Method::POST, "/api/auth/login", None, Some(login)),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    resp.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

/// A key the signed-in user issues on the panel (no scopes: all of their permissions).
async fn issue_key(app: &Router, cookie: &str) -> String {
    let body = json!({ "name": "parity" });
    let resp = send(
        app,
        panel(Method::POST, "/api/api-keys", Some(cookie), Some(body)),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    json_body(resp).await["plaintext"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Opens an MCP session with `key` (initialize, then initialized); returns its id.
async fn mcp_session(app: &Router, key: &str) -> String {
    let initialize = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "parity-agent", "version": "1.0" },
        },
    });
    let resp = send(app, mcp(key, None, &initialize)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let session = resp.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(sse_message(resp, 1).await["result"].is_object());
    let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let resp = send(app, mcp(key, Some(&session), &initialized)).await;
    assert!(resp.status().is_success(), "{}", resp.status());
    session
}

/// The `result` of tool `name` called with `arguments` in `session`, failed or not. Each call
/// has a JSON-RPC id of its own.
async fn tool_result(
    app: &Router,
    key: &str,
    session: &str,
    name: &str,
    arguments: Value,
) -> Value {
    static NEXT_ID: AtomicI64 = AtomicI64::new(2);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let call = json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": arguments },
    });
    let resp = send(app, mcp(key, Some(session), &call)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    sse_message(resp, id).await["result"].clone()
}

/// The structured output of tool `name` called with `arguments` in `session`, which must succeed.
async fn call_tool(app: &Router, key: &str, session: &str, name: &str, arguments: Value) -> Value {
    let result = tool_result(app, key, session, name, arguments).await;
    assert_ne!(result["isError"], json!(true), "{result}");
    result["structuredContent"].clone()
}

#[tokio::test]
async fn whoami_answers_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;

    // The panel surface.
    let resp = send(&app, panel(Method::GET, "/api/whoami", Some(&cookie), None)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;

    // The same user issues a key and asks the MCP surface.
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let agent = call_tool(&app, &key, &session, "jeeta.agent.whoami", json!({})).await;

    // One answer: the same fields, the same workspace, role and permissions.
    let fields = |v: &Value| {
        let mut keys: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(fields(&human), fields(&agent));
    assert_eq!(
        fields(&human),
        [
            "actor",
            "credential",
            "permissions",
            "role_key",
            "workspace_id"
        ]
    );
    // Only the actor and the credential differ: a session for the person, the key for the agent.
    assert_eq!(human["credential"], json!({ "kind": "session" }));
    assert_eq!(agent["credential"]["kind"], "api_key");
    for field in ["workspace_id", "role_key", "permissions"] {
        assert_eq!(human[field], agent[field], "{field}");
    }
    assert_eq!(human["workspace_id"], json!(ws.to_string()));
    assert_eq!(human["role_key"], "owner");
    assert_eq!(
        human["permissions"],
        json!([
            "workspace.read",
            "team.manage",
            "api_keys.manage",
            "ledger.read",
            "capabilities.manage",
            "budget.manage",
            "inbox.work",
            "inbox.manage",
            "content.work",
            "social.work",
            "ads.work",
            "materials.work",
            "content.manage",
            "social.manage",
            "ads.manage",
            "calls.work",
            "calls.manage",
            "calls.bridge",
            "devices.work",
            "devices.bridge",
            "prospects.work",
            "prospects.manage",
            "outreach.work",
            "outreach.manage",
            "design.work",
            "flow.work",
        ])
    );

    // The actor differs by design: the human, then the agent on that human's authority.
    assert_eq!(
        human["actor"],
        json!({ "kind": "human", "user_id": user.to_string() })
    );
    assert_eq!(agent["actor"]["kind"], "agent");
    assert_eq!(agent["actor"]["user_id"], json!(user.to_string()));
    assert!(agent["actor"]["connection_id"].is_string());
}

/// A knowledge base answer without the soonest expected check-in of the agents that take notes
/// (`notes_agent.next_at`): the MCP call itself is a sighting of the agent that makes it, so the
/// two surfaces read it a moment apart.
fn steady_kb(mut kb: Value) -> Value {
    kb["notes_agent"]["next_at"] = Value::Null;
    kb
}

/// [`steady_kb`] of a `strategy.get` answer's knowledge base.
fn steady(mut strategy: Value) -> Value {
    strategy["knowledge"] = steady_kb(strategy["knowledge"].take());
    strategy
}

#[tokio::test]
async fn strategy_get_and_archive_answer_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    // The MCP surface, with a key the same owner issued (issued first: the knowledge base says
    // whether an agent can be reached for the owner's notes).
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    // The owner works out a strategy on the panel and approves it: before the workspace has a
    // knowledge base, the old page still writes (design 2026-11-19 §4.3.4). An older routine
    // then opens the next draft through its tools, so both halves of the answer are filled.
    let ok = |resp: Response| async move {
        let status = resp.status();
        let body = json_body(resp).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    };
    let post = |path: &str, body: Option<Value>| {
        send(&app, panel(Method::POST, path, Some(&cookie), body))
    };
    let put = |path: String, body: Value| {
        send(&app, panel(Method::PUT, &path, Some(&cookie), Some(body)))
    };
    ok(post("/api/strategy/consultation", None).await).await;
    for (key, value) in [
        ("identity", json!({ "product": "Kahve" })),
        (
            "audience",
            json!([{ "key": "students", "name": "Öğrenciler", "description": "kampüs" }]),
        ),
        (
            "channels",
            json!([{ "channel": "any", "rationale": "her yerde" }]),
        ),
        ("cadence", json!({ "per_week": 3 })),
    ] {
        ok(put(format!("/api/strategy/draft/sections/{key}"), value).await).await;
    }
    let hypotheses = json!([{
        "title": "Sınav haftası",
        "segment_key": "students",
        "angle": "gece açık",
        "channel": "any",
        "metric": "dm",
        "prior_confidence": 0.6,
    }]);
    ok(put("/api/strategy/draft/hypotheses".to_owned(), hypotheses).await).await;
    let as_read = |draft: &Value| {
        Some(json!({ "version_id": draft["id"], "submitted_at": draft["submitted_at"] }))
    };

    // Approving a draft submitted again since it was read: the same refusal on both surfaces.
    let read = ok(post("/api/strategy/draft/submit", None).await).await;
    let submitted = ok(post("/api/strategy/draft/submit", None).await).await;
    let resp = post("/api/strategy/draft/approve", as_read(&read)).await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let human = json_body(resp).await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.strategy.approve",
        as_read(&read).unwrap(),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);
    assert_eq!(human["message"], "the draft changed since you read it");
    assert_eq!(
        human["details"],
        json!({ "version_id": submitted["id"], "submitted_at": submitted["submitted_at"] })
    );
    let first =
        ok(post("/api/strategy/draft/approve", as_read(&submitted)).await).await["id"].clone();

    // The approval seeded the knowledge base: the panel's strategy writes are refused from now
    // on (the page is Bilgi bankası), and an older routine's tools keep writing.
    let resp = post("/api/strategy/consultation", None).await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(resp).await["details"]["reason"],
        "use_knowledge_base"
    );
    call_tool(
        &app,
        &key,
        &session,
        "jeeta.strategy.start_consultation",
        json!({}),
    )
    .await;
    call_tool(
        &app,
        &key,
        &session,
        "jeeta.strategy.write_section",
        json!({ "section_key": "prohibitions", "value": ["rakip adı"] }),
    )
    .await;

    // The panel surface, then the MCP surface.
    let resp = send(
        &app,
        panel(Method::GET, "/api/strategy", Some(&cookie), None),
    )
    .await;
    let human = ok(resp).await;
    let agent = call_tool(&app, &key, &session, "jeeta.strategy.get", json!({})).await;

    assert_eq!(steady(human.clone()), steady(agent));
    // The approval seeded the knowledge base: the projection answers it, live.
    assert_eq!(human["knowledge"]["notes_agent"]["state"], "asleep");
    assert_eq!(
        human["approved"]["sections"]["channels"][0]["channel"],
        "any"
    );
    assert_eq!(human["knowledge"]["revision"], 1);
    assert_eq!(human["knowledge"]["empty"], false);
    let card = human["knowledge"]["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["key"] == "products_prices")
        .unwrap()
        .clone();
    assert_eq!(card["body"], "Kahve");

    // An owner's card edit is in both reads at once, and `GET /api/knowledge` is its twin.
    let resp = send(
        &app,
        panel(
            Method::PATCH,
            &format!("/api/knowledge/cards/{}", card["id"].as_str().unwrap()),
            Some(&cookie),
            Some(json!({ "expected_revision": card["revision"], "body": "Kahve ve kurabiye" })),
        ),
    )
    .await;
    ok(resp).await;
    let human_kb = ok(send(
        &app,
        panel(Method::GET, "/api/knowledge", Some(&cookie), None),
    )
    .await)
    .await;
    let agent_kb = call_tool(
        &app,
        &key,
        &session,
        "jeeta.strategy.knowledge_get",
        json!({}),
    )
    .await;
    assert_eq!(steady_kb(human_kb.clone()), steady_kb(agent_kb));
    assert_eq!(human_kb["revision"], 2);
    let human = ok(send(
        &app,
        panel(Method::GET, "/api/strategy", Some(&cookie), None),
    )
    .await)
    .await;
    let agent = call_tool(&app, &key, &session, "jeeta.strategy.get", json!({})).await;
    assert_eq!(steady(human.clone()), steady(agent));
    assert_eq!(
        human["approved"]["sections"]["identity"]["product"],
        "Kahve ve kurabiye"
    );
    assert_eq!(steady_kb(human["knowledge"].clone()), steady_kb(human_kb));
    assert_eq!(human["approved"]["status"], "approved");
    assert_eq!(human["approved"]["number"], 1);
    assert_eq!(
        human["approved"]["approved_by_email"],
        json!(format!("owner+{user}@test.local"))
    );
    assert_eq!(human["draft"]["number"], 2);
    assert_eq!(
        human["draft"]["sections"]["prohibitions"],
        json!(["rakip adı"])
    );
    assert_eq!(
        human["draft"]["hypotheses"][0]["id"], human["approved"]["hypotheses"][0]["id"],
        "a hypothesis keeps its identity across versions"
    );
    assert_eq!(human["draft"]["hypotheses"][0]["state"], "kept");
    assert_eq!(human["approved"]["id"], first);

    // Archiving: once an approval seeded the knowledge base, which keeps the frame (design
    // 2026-11-19 §4.3.4, D10), the archive is refused on both surfaces: on the panel as every
    // write of the old strategy page, through the tool as the archive itself.
    let resp = post(
        "/api/strategy/archive",
        Some(json!({ "version_id": first, "confirm": true })),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(resp).await["details"]["reason"],
        "use_knowledge_base"
    );
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.strategy.archive",
        json!({ "version_id": first, "confirm": true }),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(agent["structuredContent"]["details"]["reason"], "use_brake");

    // The routine's draft is approved through its tools, with the re-sync.
    let submitted = call_tool(&app, &key, &session, "jeeta.strategy.submit", json!({})).await;
    let second = call_tool(
        &app,
        &key,
        &session,
        "jeeta.strategy.approve",
        as_read(&submitted).unwrap(),
    )
    .await["id"]
        .clone();
    assert_ne!(second, first);
}

#[tokio::test]
async fn capability_list_answers_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;

    // The owner declares a phone and a mailbox, groups the phone and links it to a cash item,
    // so that every field of the answer is filled somewhere.
    let ok = |resp: Response| async move {
        let status = resp.status();
        let body = json_body(resp).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    };
    let post = |path: String, body: Value| {
        send(&app, panel(Method::POST, &path, Some(&cookie), Some(body)))
    };
    let phone = ok(post(
        "/api/capabilities".into(),
        json!({
            "kind_key": "phone",
            "name": "Saha telefonu",
            "policy": { "daily_ops_cap": 40, "requires_human_approval": true },
        }),
    )
    .await)
    .await;
    let phone_id = phone["capability"]["id"].as_str().unwrap().to_owned();
    ok(post(
        "/api/capabilities".into(),
        json!({
            "kind_key": "mailbox",
            "name": "Destek kutusu",
            "external_id": "destek@alpha.example",
            "connector_public": { "hosts": ["imap.alpha.example"] },
        }),
    )
    .await)
    .await;
    let group = ok(post("/api/capability-groups".into(), json!({ "name": "Saha" })).await).await;
    let group_id = group["group"]["id"].as_str().unwrap().to_owned();
    ok(post(
        format!("/api/capability-groups/{group_id}/members"),
        json!({ "capability_id": phone_id }),
    )
    .await)
    .await;
    let item = ok(post(
        "/api/budget/items".into(),
        json!({
            "name": "Nakit",
            "kind": "cash",
            "unit": { "kind": "currency", "value": "TRY" },
            "cap": 100000,
            "period": "monthly",
        }),
    )
    .await)
    .await;
    ok(post(
        format!("/api/capabilities/{phone_id}/budget-links"),
        json!({ "budget_item_id": item["item"]["id"] }),
    )
    .await)
    .await;

    // The panel surface, then the MCP surface with a key the same owner issued.
    let human = ok(send(
        &app,
        panel(Method::GET, "/api/capabilities", Some(&cookie), None),
    )
    .await)
    .await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let agent = call_tool(&app, &key, &session, "jeeta.capability.list", json!({})).await;

    assert_eq!(agent, json!({ "capabilities": human }));
    assert_eq!(human.as_array().unwrap().len(), 2);
    assert_eq!(human[0]["capability"]["id"], json!(phone_id));
    assert_eq!(human[0]["capability"]["policy"]["daily_ops_cap"], 40);
    assert_eq!(
        human[0]["capability"]["budget_item_ids"],
        json!([item["item"]["id"]])
    );
    assert_eq!(human[1]["capability"]["reach"], "connector");

    // Filtered the same way on both gates, the answers still agree.
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/capabilities?group_id={group_id}"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.list",
        json!({ "group_id": group_id }),
    )
    .await;
    assert_eq!(agent, json!({ "capabilities": human }));
    assert_eq!(human.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn capability_mutations_answer_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    let ok = |resp: Response| async move {
        let status = resp.status();
        let body = json_body(resp).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    };
    let post = |path: String, body: Value| {
        send(&app, panel(Method::POST, &path, Some(&cookie), Some(body)))
    };
    let delete = |path: String| send(&app, panel(Method::DELETE, &path, Some(&cookie), None));

    // A phone in two groups, spending from a cash item.
    let phone = ok(post(
        "/api/capabilities".into(),
        json!({ "kind_key": "phone", "name": "Saha telefonu" }),
    )
    .await)
    .await;
    let phone_id = phone["capability"]["id"].as_str().unwrap().to_owned();
    let mut group_ids = Vec::new();
    for name in ["Saha", "Kampanya"] {
        let group = ok(post("/api/capability-groups".into(), json!({ "name": name })).await).await;
        let group_id = group["group"]["id"].as_str().unwrap().to_owned();
        ok(post(
            format!("/api/capability-groups/{group_id}/members"),
            json!({ "capability_id": phone_id }),
        )
        .await)
        .await;
        group_ids.push(group_id);
    }
    let item = ok(post(
        "/api/budget/items".into(),
        json!({
            "name": "Nakit",
            "kind": "cash",
            "unit": { "kind": "currency", "value": "TRY" },
            "cap": 100000,
            "period": "monthly",
        }),
    )
    .await)
    .await;
    let item_id = item["item"]["id"].as_str().unwrap().to_owned();
    let link = || {
        post(
            format!("/api/capabilities/{phone_id}/budget-links"),
            json!({ "budget_item_id": item_id }),
        )
    };
    ok(link().await).await;

    // Unlinking: the panel, then (linked again) the agent, for the same pair.
    let human = ok(delete(format!(
        "/api/capabilities/{phone_id}/budget-links/{item_id}"
    ))
    .await)
    .await;
    ok(link().await).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.unlink_budget",
        json!({ "capability_id": phone_id, "budget_item_id": item_id }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["capability"]["budget_item_ids"], json!([]));

    // Removing a member: the same group and capability on both gates.
    let group_id = &group_ids[0];
    let member = json!({ "capability_id": phone_id });
    let human = ok(delete(format!(
        "/api/capability-groups/{group_id}/members/{phone_id}"
    ))
    .await)
    .await;
    ok(post(format!("/api/capability-groups/{group_id}/members"), member).await).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.groups_remove_member",
        json!({ "group_id": group_id, "capability_id": phone_id }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["group"]["id"], json!(group_id));
    assert_eq!(human["members"], json!([]));

    // Deleting: each gate confirms its own group the same way, and the same group once gone is
    // the same error on both.
    let human = ok(delete(format!("/api/capability-groups/{group_id}")).await).await;
    assert_eq!(human, json!({ "group_id": group_id, "deleted": true }));
    let other = &group_ids[1];
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.groups_delete",
        json!({ "group_id": other }),
    )
    .await;
    assert_eq!(agent, json!({ "group_id": other, "deleted": true }));
    let resp = delete(format!("/api/capability-groups/{group_id}")).await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let human = json_body(resp).await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.capability.groups_delete",
        json!({ "group_id": group_id }),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);
    assert_eq!(human["code"], "NOT_FOUND");
}

/// `read` (a capability as `capability.get` answers it) with `verification_reset`, as
/// `capability.update` answers it.
fn with_reset(read: &Value, reset: bool) -> Value {
    let mut out = read.clone();
    out["verification_reset"] = json!(reset);
    out
}

/// The entry of budget item `id` in a list of budget items.
fn entry(items: &Value, id: &str) -> Value {
    items
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {items}"))
        .iter()
        .find(|e| e["item"]["id"] == id)
        .unwrap_or_else(|| panic!("no item {id} in {items}"))
        .clone()
}

#[tokio::test]
async fn capability_update_answers_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    let ok = |resp: Response| async move {
        let status = resp.status();
        let body = json_body(resp).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    };
    let post = |path: String, body: Value| {
        send(&app, panel(Method::POST, &path, Some(&cookie), Some(body)))
    };
    let patch = |path: String, body: Value| {
        send(&app, panel(Method::PATCH, &path, Some(&cookie), Some(body)))
    };
    let get = |path: String| send(&app, panel(Method::GET, &path, Some(&cookie), None));
    let declare = |body: Value| async {
        let out = ok(post("/api/capabilities".into(), body).await).await;
        out["capability"]["id"].as_str().unwrap().to_owned()
    };

    // A device: the panel renames it and answers what the agent then reads; the agent edits its
    // description and answers what the panel then reads.
    let phone =
        declare(json!({ "kind_key": "phone", "name": "Telefon", "external_id": "SN-1" })).await;
    let human = ok(patch(
        format!("/api/capabilities/{phone}"),
        json!({ "name": "Saha telefonu" }),
    )
    .await)
    .await;
    let read = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.get",
        json!({ "capability_id": phone }),
    )
    .await;
    assert_eq!(human, with_reset(&read, false));
    assert_eq!(human["capability"]["name"], "Saha telefonu");
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.update",
        json!({ "capability_id": phone, "description": "Kampanya telefonu" }),
    )
    .await;
    let read = ok(get(format!("/api/capabilities/{phone}")).await).await;
    assert_eq!(agent, with_reset(&read, false));
    assert_eq!(agent["capability"]["description"], "Kampanya telefonu");

    // A connector's account changes the same way on both: its verification is reset.
    let inbox = declare(json!({
        "kind_key": "mailbox",
        "name": "Destek",
        "external_id": "destek@alpha.example",
    }))
    .await;
    let human = ok(patch(
        format!("/api/capabilities/{inbox}"),
        json!({ "external_id": "yardim@alpha.example" }),
    )
    .await)
    .await;
    let read = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.get",
        json!({ "capability_id": inbox }),
    )
    .await;
    assert_eq!(human, with_reset(&read, true));
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.update",
        json!({ "capability_id": inbox, "external_id": "info@alpha.example" }),
    )
    .await;
    let read = ok(get(format!("/api/capabilities/{inbox}")).await).await;
    assert_eq!(agent, with_reset(&read, true));
    assert_eq!(agent["capability"]["status"], "declared");

    // The same refusals on both gates: an edit naming nothing, an account another phone holds.
    let other =
        declare(json!({ "kind_key": "phone", "name": "Yedek", "external_id": "SN-2" })).await;
    for (body, code) in [
        (json!({}), "VALIDATION"),
        (json!({ "external_id": "SN-1" }), "CONFLICT"),
    ] {
        let resp = patch(format!("/api/capabilities/{other}"), body.clone()).await;
        let status = resp.status();
        let human = json_body(resp).await;
        let mut args = body.clone();
        args["capability_id"] = json!(other);
        let agent = tool_result(&app, &key, &session, "jeeta.capability.update", args).await;
        assert_eq!(agent["isError"], json!(true), "{body}");
        assert_eq!(human, agent["structuredContent"], "{body}");
        assert_eq!(human["code"], code, "{status} {body}");
    }
    // A body naming the public fields (a key only connectors write among them), or any other
    // field an edit does not take, is VALIDATION on both before the use case runs.
    for body in [
        json!({ "connector_public": { "health": { "ok": true } } }),
        json!({ "name": "x", "kind_key": "printer" }),
    ] {
        let resp = patch(format!("/api/capabilities/{other}"), body.clone()).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let human = json_body(resp).await;
        let mut args = body.clone();
        args["capability_id"] = json!(other);
        let agent = tool_result(&app, &key, &session, "jeeta.capability.update", args).await;
        assert_eq!(human["code"], "VALIDATION", "{body}");
        assert_eq!(agent["structuredContent"]["code"], "VALIDATION", "{body}");
    }
    let read = ok(get(format!("/api/capabilities/{other}")).await).await;
    assert_eq!(read["capability"]["name"], "Yedek");
    assert_eq!(read["capability"]["external_id"], "SN-2");
}

#[tokio::test]
async fn budget_unit_cost_schema_and_twins() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    let ok = |resp: Response| async move {
        let status = resp.status();
        let body = json_body(resp).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    };
    let post = |path: String, body: Value| {
        send(&app, panel(Method::POST, &path, Some(&cookie), Some(body)))
    };
    let patch = |path: String, body: Value| {
        send(&app, panel(Method::PATCH, &path, Some(&cookie), Some(body)))
    };
    let list = || {
        send(
            &app,
            panel(Method::GET, "/api/budget/items", Some(&cookie), None),
        )
    };
    let create = |name: &'static str| async move {
        let body = json!({
            "name": name,
            "kind": "cash",
            "unit": { "kind": "currency", "value": "TRY" },
            "cap": 100000,
            "unit_cost_minor": 3,
            "period": "monthly",
        });
        let out = ok(post("/api/budget/items".into(), body).await).await;
        out["item"]["id"].as_str().unwrap().to_owned()
    };
    let first = create("Nakit A").await;
    let second = create("Nakit B").await;
    let third = create("Nakit C").await;
    // The first item is spent from by a phone, so retiring it removes a link.
    let phone = ok(post(
        "/api/capabilities".into(),
        json!({ "kind_key": "phone", "name": "Telefon" }),
    )
    .await)
    .await;
    let phone_id = phone["capability"]["id"].as_str().unwrap().to_owned();
    ok(post(
        format!("/api/capabilities/{phone_id}/budget-links"),
        json!({ "budget_item_id": first }),
    )
    .await)
    .await;

    // Editing: each gate's answer is the item as the other gate then lists it.
    let human = ok(patch(
        format!("/api/budget/items/{first}"),
        json!({ "cap": 5000, "period": "weekly", "unit_cost_minor": 6 }),
    )
    .await)
    .await;
    let listed = call_tool(&app, &key, &session, "jeeta.budget.items_list", json!({})).await;
    assert_eq!(human, entry(&listed["items"], &first));
    assert_eq!(
        (
            human["item"]["cap"].clone(),
            human["item"]["period"].clone()
        ),
        (json!(5000), json!("weekly"))
    );
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.budget.items_update",
        json!({ "budget_item_id": second, "cap": 5000, "period": "weekly", "unit_cost_minor": 6 }),
    )
    .await;
    let listed = ok(list().await).await;
    assert_eq!(agent, entry(&listed, &second));

    assert_eq!(agent["item"]["unit_cost_minor"], 6);
    let cleared = call_tool(
        &app,
        &key,
        &session,
        "jeeta.budget.items_update",
        json!({"budget_item_id":second,"unit_cost_minor":null}),
    )
    .await;
    assert!(cleared["item"]["unit_cost_minor"].is_null());
    assert_eq!(cleared, entry(&ok(list().await).await, &second));
    let human = ok(patch(
        format!("/api/budget/items/{first}"),
        json!({"unit_cost_minor":null}),
    )
    .await)
    .await;
    assert!(human["item"]["unit_cost_minor"].is_null());
    let listed = call_tool(&app, &key, &session, "jeeta.budget.items_list", json!({})).await;
    assert_eq!(human, entry(&listed["items"], &first));

    // Retiring: the same, with its retirement time; the phone's link goes.
    let human = ok(post(
        format!("/api/budget/items/{first}/retire"),
        json!({ "confirm": true }),
    )
    .await)
    .await;
    assert!(human["item"]["retired_at"].is_string(), "{human}");
    let listed = call_tool(&app, &key, &session, "jeeta.budget.items_list", json!({})).await;
    assert_eq!(human, entry(&listed["items"], &first));
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.budget.items_retire",
        json!({ "budget_item_id": second, "confirm": true }),
    )
    .await;
    let listed = ok(list().await).await;
    assert_eq!(agent, entry(&listed, &second));
    let phone = call_tool(
        &app,
        &key,
        &session,
        "jeeta.capability.get",
        json!({ "capability_id": phone_id }),
    )
    .await;
    assert_eq!(phone["capability"]["budget_item_ids"], json!([]));

    // The same refusals on both gates: retiring again, editing or spending from a retired item,
    // retiring without the confirmation, an edit naming nothing.
    let refusals: Vec<(Method, String, Value, &str, Value, &str)> = vec![
        (
            Method::POST,
            format!("/api/budget/items/{first}/retire"),
            json!({ "confirm": true }),
            "jeeta.budget.items_retire",
            json!({ "budget_item_id": first, "confirm": true }),
            "CONFLICT",
        ),
        (
            Method::PATCH,
            format!("/api/budget/items/{first}"),
            json!({ "cap": 1 }),
            "jeeta.budget.items_update",
            json!({ "budget_item_id": first, "cap": 1 }),
            "CONFLICT",
        ),
        (
            Method::POST,
            format!("/api/budget/items/{first}/spend"),
            json!({ "amount": 1 }),
            "jeeta.budget.spend_record",
            json!({ "budget_item_id": first, "amount": 1 }),
            "CONFLICT",
        ),
        (
            Method::POST,
            format!("/api/budget/items/{third}/retire"),
            json!({}),
            "jeeta.budget.items_retire",
            json!({ "budget_item_id": third }),
            "VALIDATION",
        ),
        (
            Method::PATCH,
            format!("/api/budget/items/{third}"),
            json!({}),
            "jeeta.budget.items_update",
            json!({ "budget_item_id": third }),
            "VALIDATION",
        ),
    ];
    for (method, path, body, tool, args, code) in refusals {
        let resp = send(&app, panel(method, &path, Some(&cookie), Some(body))).await;
        let human = json_body(resp).await;
        let agent = tool_result(&app, &key, &session, tool, args).await;
        assert_eq!(agent["isError"], json!(true), "{tool}");
        assert_eq!(human, agent["structuredContent"], "{tool}");
        assert_eq!(human["code"], code, "{tool}: {human}");
    }
    // A body naming the kind or the unit is VALIDATION on both before the use case runs.
    for body in [
        json!({ "kind": "ad_budget" }),
        json!({ "unit": { "kind": "minutes" } }),
    ] {
        let resp = patch(format!("/api/budget/items/{third}"), body.clone()).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let mut args = body.clone();
        args["budget_item_id"] = json!(third);
        let agent = tool_result(&app, &key, &session, "jeeta.budget.items_update", args).await;
        assert_eq!(agent["structuredContent"]["code"], "VALIDATION", "{body}");
    }
    let listed = ok(list().await).await;
    let untouched = entry(&listed, &third);
    assert_eq!(untouched["item"]["kind"], "cash");
    assert_eq!(untouched["item"]["retired_at"], Value::Null);
}

#[tokio::test]
async fn connector_health_and_probe_answer_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("alpha").await;
    let netgsm =
        Arc::new(ScriptedConnector::new(Provider::Netgsm).with_hosts(&["api.netgsm.com.tr"]));
    let deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(netgsm.clone())),
    );
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let ok = |account: &str| ProbeResult::success(42, json!({ "account_id": account }));

    // The owner connects a NetGSM line on the panel; its first probe verifies it.
    netgsm.push_probe(ok("8508001234"));
    let body = json!({
        "kind_key": "sms_line",
        "name": "SMS hattı",
        "credential": {
            "kind": "netgsm_sms",
            "usercode": "8508001234",
            "password": "netgsm-pass-1",
            "msgheader": "ALFA",
        },
    });
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/connectors/credentials",
            Some(&cookie),
            Some(body),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let id = json_body(resp).await["capability"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let health = |cookie: String| {
        let app = app.clone();
        async move {
            let resp = send(
                &app,
                panel(Method::GET, "/api/connectors/health", Some(&cookie), None),
            )
            .await;
            assert_eq!(resp.status(), StatusCode::OK);
            json_body(resp).await
        }
    };
    let human = health(cookie.clone()).await;
    let agent = call_tool(&app, &key, &session, "jeeta.connector.health", json!({})).await;
    assert_eq!(human, agent["connectors"]);
    assert_eq!(human.as_array().unwrap().len(), 1);
    assert_eq!(human[0]["ok"], true);

    // A probe that succeeds, then one that fails with Auth: each answers the same on both gates.
    let probe_path = format!("/api/connectors/{id}/probe");
    for result in [
        ok("8508001234"),
        ProbeResult::failure(30, ConnectorError::auth("bad credentials")),
    ] {
        netgsm.push_probe(result.clone());
        netgsm.push_probe(result);
        let resp = send(&app, panel(Method::POST, &probe_path, Some(&cookie), None)).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let human = json_body(resp).await;
        let agent = call_tool(
            &app,
            &key,
            &session,
            "jeeta.connector.probe",
            json!({ "capability_id": id }),
        )
        .await;
        assert_eq!(human, agent);
    }
    let human = health(cookie.clone()).await;
    let agent = call_tool(&app, &key, &session, "jeeta.connector.health", json!({})).await;
    assert_eq!(human, agent["connectors"]);
    assert_eq!(human[0]["status"], "unreachable");
    assert_eq!(human[0]["error_kind"], "auth");
    assert_eq!(human[0]["reconnect_required"], true);

    // An unknown capability: the same refusal on both gates.
    let unknown = "0192f0c4-0000-7000-8000-000000000000";
    let resp = send(
        &app,
        panel(
            Method::POST,
            &format!("/api/connectors/{unknown}/probe"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let human = json_body(resp).await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.connector.probe",
        json!({ "capability_id": unknown }),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);
}

#[tokio::test]
async fn events_pending_and_ack_answer_the_same_over_the_panel_and_mcp() {
    use jt_connector::{EventKind, InboundEvent, InboundEventId};
    use jt_testkit::fakes::FIXED_NOW;

    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    // Four events came in, a minute apart.
    let mut t = deps.uow.tenant(ws).await.unwrap();
    let mut ids = Vec::new();
    for i in 0..4 {
        let id = InboundEventId::new_v7();
        t.inbound_events()
            .insert_if_new(
                InboundEvent {
                    id,
                    workspace_id: ws,
                    provider: Provider::Meta,
                    capability_id: None,
                    external_id: format!("wamid.{i}"),
                    kind: EventKind::Message,
                    payload: json!({ "message": { "n": i } }),
                    received_at: FIXED_NOW + std::time::Duration::from_secs(60 * i),
                    processed_at: None,
                },
                Some(b"raw".to_vec()),
            )
            .await
            .unwrap();
        ids.push(id.to_string());
    }
    t.commit().await.unwrap();

    let get = |path: String| {
        let app = app.clone();
        let cookie = cookie.clone();
        async move {
            let resp = send(&app, panel(Method::GET, &path, Some(&cookie), None)).await;
            assert_eq!(resp.status(), StatusCode::OK);
            json_body(resp).await
        }
    };
    // One page, then the next from its cursor: the same JSON on both gates.
    let human = get("/api/events/pending?limit=3".into()).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.events.pending",
        json!({ "limit": 3 }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["events"].as_array().unwrap().len(), 3);
    let next = &human["next"];
    let human = get(format!(
        "/api/events/pending?after_at={}&after_id={}",
        next["after_at"].as_str().unwrap(),
        next["after_id"].as_str().unwrap()
    ))
    .await;
    let agent = call_tool(&app, &key, &session, "jeeta.events.pending", next.clone()).await;
    assert_eq!(human, agent);
    assert_eq!(human["events"][0]["id"], json!(ids[3]));

    // Acknowledging on either gate answers alike, and the other gate then reads the result.
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/events/ack",
            Some(&cookie),
            Some(json!({ "ids": [ids[0]] })),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.events.ack",
        json!({ "ids": [ids[1]] }),
    )
    .await;
    assert_eq!(human, json!({ "acked": 1 }));
    assert_eq!(human, agent);
    let human = get("/api/events/pending".into()).await;
    let agent = call_tool(&app, &key, &session, "jeeta.events.pending", json!({})).await;
    assert_eq!(human, agent);
    assert_eq!(human["events"].as_array().unwrap().len(), 2);
    let human = get("/api/events?include_processed=true".into()).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.events.list",
        json!({ "include_processed": true }),
    )
    .await;
    assert_eq!(human, agent);

    // The same refusal for a half cursor.
    let resp = send(
        &app,
        panel(
            Method::GET,
            "/api/events/pending?after_id=0192f0c4-0000-7000-8000-000000000000",
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let human = json_body(resp).await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.events.pending",
        json!({ "after_id": "0192f0c4-0000-7000-8000-000000000000" }),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);
}

#[tokio::test]
async fn connector_hooks_answer_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let mut deps = deps(&db);
    deps.apps = Arc::new(FakeAppConfig::with_all_apps());
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    let resp = send(
        &app,
        panel(Method::GET, "/api/connectors/hooks", Some(&cookie), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(&app, &key, &session, "jeeta.connector.hooks", json!({})).await;
    assert_eq!(human, agent);
    assert_eq!(human["meta"]["url"], "https://panel.test/hooks/meta");
    assert_eq!(
        human["meta"]["verify_token_hint"],
        "set in the Meta app dashboard"
    );
    assert_eq!(human["netgsm"].as_array().unwrap().len(), 5);
    assert!(
        human["netgsm"][0]["url"]
            .as_str()
            .unwrap()
            .starts_with(&format!("https://panel.test/hooks/netgsm/{ws}/"))
    );
    assert!(!human.to_string().contains("meta-verify-token"));
}

/// Approves a minimal strategy through the panel. Since 2026-11-03 only `inbox.send` among the
/// inbox rows needs one (and metered sends, which reserve spend in its budget frame); the other
/// inbox tests that call this keep it as part of their fixture.
async fn approve_inbox_strategy(app: &Router, cookie: &str) {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    }
    ok(send(
        app,
        panel(
            Method::POST,
            "/api/strategy/consultation",
            Some(cookie),
            None,
        ),
    )
    .await)
    .await;
    for (key, value) in [
        ("identity", json!({"product":"Service"})),
        (
            "audience",
            json!([{"key":"all","name":"Everyone","description":"Local"}]),
        ),
        (
            "channels",
            json!([{"channel":"any","rationale":"Available"}]),
        ),
        ("cadence", json!({"per_week":3})),
    ] {
        ok(send(
            app,
            panel(
                Method::PUT,
                &format!("/api/strategy/draft/sections/{key}"),
                Some(cookie),
                Some(value),
            ),
        )
        .await)
        .await;
    }
    ok(send(app,panel(Method::PUT,"/api/strategy/draft/hypotheses",Some(cookie),Some(json!([{"title":"Contact","segment_key":"all","angle":"Help","channel":"any","metric":"dm","prior_confidence":0.6}])))).await).await;
    let draft = ok(send(
        app,
        panel(
            Method::POST,
            "/api/strategy/draft/submit",
            Some(cookie),
            None,
        ),
    )
    .await)
    .await;
    ok(send(
        app,
        panel(
            Method::POST,
            "/api/strategy/draft/approve",
            Some(cookie),
            Some(json!({"version_id":draft["id"],"submitted_at":draft["submitted_at"]})),
        ),
    )
    .await)
    .await;
}

#[tokio::test]
async fn inbox_people_get_and_events_report_have_http_mcp_parity() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("inbox-parity").await;
    let mut deps = deps(&db);
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let resp = send(
        &app,
        panel(Method::GET, "/api/inbox/people", Some(&cookie), None),
    )
    .await;
    // No strategy is approved: the inbox answers anyway (owner decision of 2026-11-03).
    assert_eq!(resp.status(), StatusCode::OK);
    let resp=send(&app,panel(Method::POST,"/api/inbox/people",Some(&cookie),Some(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})))).await;
    let status = resp.status();
    let created = json_body(resp).await;
    assert!(status.is_success(), "{status}: {created}");
    let person = created["person"]["id"].as_str().unwrap();
    let path = format!("/api/inbox/people/{person}");
    let human = json_body(send(&app, panel(Method::GET, &path, Some(&cookie), None)).await).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.people_get",
        json!({"person_id":person}),
    )
    .await;
    assert_eq!(human, agent);
    let journey = human["open_journey"]["id"].as_str().unwrap();
    let path = format!("/api/inbox/journeys/{journey}/events");
    let reason = send(
        &app,
        panel(
            Method::PUT,
            "/api/inbox/lost-reasons",
            Some(&cookie),
            Some(json!({"key":"fiyat","label":"Fiyat","active":true})),
        ),
    )
    .await;
    assert_eq!(reason.status(), StatusCode::OK);
    let input =
        json!({"kind":"lost","idempotency_key":"parity-loss","payload":{"reason_key":"fiyat"}});
    let first = json_body(
        send(
            &app,
            panel(Method::POST, &path, Some(&cookie), Some(input.clone())),
        )
        .await,
    )
    .await;
    assert_eq!(first["transition"]["patch"]["status"], "lost", "{first}");
    assert_eq!(
        first["effects"],
        json!(["close_conversations", "cancel_open_tasks"])
    );
    let second = call_tool(&app, &key, &session, "jeeta.inbox.people_create", json!({"display_name":"Grace","identities":[{"channel":"phone","value":"05321234568"}],"source":"form"})).await;
    let second = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.people_get",
        json!({"person_id":second["person"]["id"]}),
    )
    .await;
    let second = call_tool(&app, &key, &session, "jeeta.inbox.events_report", json!({"journey_id":second["open_journey"]["id"],"kind":"lost","idempotency_key":"parity-loss-second","payload":{"reason_key":"fiyat"}})).await;
    assert_eq!(
        first, second,
        "successful transition and effects are identical across surfaces"
    );
    let repeat = json_body(
        send(
            &app,
            panel(Method::POST, &path, Some(&cookie), Some(input.clone())),
        )
        .await,
    )
    .await;
    let mut args = input;
    args["journey_id"] = json!(journey);
    let agent = call_tool(&app, &key, &session, "jeeta.inbox.events_report", args).await;
    assert_eq!(repeat, agent);
    assert_eq!(
        agent,
        json!({"transition":null,"effects":[],"duplicate":true})
    );
    for input in [
        json!({"kind":"meeting_held","payload":{}}),
        json!({"kind":"replied","idempotency_key":"system","payload":{}}),
        json!({"kind":"lost","idempotency_key":"invalid","payload":{"reason_key":"fiyat","reason_label":"forged"}}),
    ] {
        let human = json_body(
            send(
                &app,
                panel(Method::POST, &path, Some(&cookie), Some(input.clone())),
            )
            .await,
        )
        .await;
        let mut args = input;
        args["journey_id"] = json!(journey);
        let agent = tool_result(&app, &key, &session, "jeeta.inbox.events_report", args).await;
        assert_eq!(human["code"], "VALIDATION", "{human}");
        assert_eq!(human["code"], agent["structuredContent"]["code"]);
    }
}

#[tokio::test]
async fn inbox_status_labels_have_http_mcp_parity_and_persist() {
    use jt_app::ports::UnitOfWork;
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("labels-parity").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let input = json!({"labels":{"new":"Yeni","won":"Kazanıldı"}});
    let response = send(
        &app,
        panel(
            Method::PUT,
            "/api/inbox/status-labels",
            Some(&cookie),
            Some(input.clone()),
        ),
    )
    .await;
    let status = response.status();
    let human = json_body(response).await;
    assert_eq!(status, StatusCode::OK, "{human}");
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.status_labels_set",
        input.clone(),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human, input);
    let uow = PgUnitOfWork::new(db.pool.clone());
    let mut repos = uow.tenant(ws).await.unwrap();
    let stored = serde_json::to_value(repos.workspace_policy().get().await.unwrap()).unwrap();
    assert_eq!(stored["inbox"]["status_labels"], input["labels"]);
    drop(repos);
    for invalid in [
        json!({"labels":{"custom_stage":"Custom"}}),
        json!({"labels":{"new":" "}}),
        json!({"labels":{"new":"New"},"status":"won"}),
    ] {
        let response = send(
            &app,
            panel(
                Method::PUT,
                "/api/inbox/status-labels",
                Some(&cookie),
                Some(invalid.clone()),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let human = json_body(response).await;
        let agent = tool_result(
            &app,
            &key,
            &session,
            "jeeta.inbox.status_labels_set",
            invalid,
        )
        .await;
        assert_eq!(human["code"], "VALIDATION");
        assert_eq!(agent["structuredContent"]["code"], human["code"]);
    }
    let mut repos = uow.tenant(ws).await.unwrap();
    let after = serde_json::to_value(repos.workspace_policy().get().await.unwrap()).unwrap();
    assert_eq!(after, stored);
}

#[tokio::test]
async fn inbox_merges_apply_and_tasks_list_have_http_mcp_parity() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("merge-task-parity").await;
    let mut deps = deps(&db);
    let now = jt_testkit::fakes::FIXED_NOW;
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(now));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    // No strategy is approved: neither surface holds the inbox back for one (owner decision of
    // 2026-11-03).
    let response = send(
        &app,
        panel(Method::GET, "/api/inbox/tasks", Some(&cookie), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let human = json_body(response).await;
    let agent = call_tool(&app, &key, &session, "jeeta.inbox.tasks_list", json!({})).await;
    assert_eq!(human, agent);
    call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.lost_reasons_set",
        json!({"key":"parity","label":"Parity","active":true}),
    )
    .await;

    for (index, via_mcp) in [(0, false), (1, true)] {
        let keeper = call_tool(&app, &key, &session, "jeeta.inbox.people_create", json!({
            "display_name":"Keeper", "identities":[{"channel":"email","value":format!("keeper{index}@example.test")}], "source":"form"
        })).await;
        let donor_email = format!("donor{index}@example.test");
        let donor = call_tool(&app, &key, &session, "jeeta.inbox.people_create", json!({
            "display_name":"Donor", "identities":[{"channel":"email","value":donor_email}], "source":"form"
        })).await;
        let keep = &keeper["person"]["id"];
        let suggestion = call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.identities_add",
            json!({
                "person_id":keep, "channel":"email", "value":donor_email
            }),
        )
        .await;
        let merge_id = &suggestion["merge_suggestion"]["id"];
        let path = format!("/api/inbox/merges/{}/apply", merge_id.as_str().unwrap());
        let response = send(
            &app,
            panel(
                Method::POST,
                &path,
                Some(&cookie),
                Some(json!({"keep":keep})),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let human = json_body(response).await;
        let agent = tool_result(
            &app,
            &key,
            &session,
            "jeeta.inbox.merges_apply",
            json!({"merge_id":merge_id,"keep":keep}),
        )
        .await;
        assert_eq!(human, agent["structuredContent"]);
        assert_eq!(human["details"]["reason"], "two_open_journeys");

        let donor = call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.people_get",
            json!({"person_id":donor["person"]["id"]}),
        )
        .await;
        call_tool(&app, &key, &session, "jeeta.inbox.events_report", json!({
            "journey_id":donor["open_journey"]["id"],"kind":"lost", "idempotency_key":format!("close-donor-{index}"),"payload":{"reason_key":"parity"}
        })).await;
        let applied = if via_mcp {
            call_tool(
                &app,
                &key,
                &session,
                "jeeta.inbox.merges_apply",
                json!({"merge_id":merge_id,"keep":keep}),
            )
            .await
        } else {
            let response = send(
                &app,
                panel(
                    Method::POST,
                    &path,
                    Some(&cookie),
                    Some(json!({"keep":keep})),
                ),
            )
            .await;
            let status = response.status();
            let body = json_body(response).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body
        };
        assert_eq!(applied["status"], "applied");
        assert_eq!(applied["target_id"], *keep);
        let observed = if via_mcp {
            let response = send(
                &app,
                panel(Method::GET, "/api/inbox/merges", Some(&cookie), None),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            json_body(response).await
        } else {
            call_tool(&app, &key, &session, "jeeta.inbox.merges_list", json!({})).await
        };
        assert_eq!(
            observed
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == *merge_id),
            Some(&applied)
        );
        // Undo's confirmation refusal is identical across the transports.
        let undo_path = format!("/api/inbox/merges/{}/undo", merge_id.as_str().unwrap());
        let response = send(
            &app,
            panel(Method::POST, &undo_path, Some(&cookie), Some(json!({}))),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let human = json_body(response).await;
        let agent = tool_result(
            &app,
            &key,
            &session,
            "jeeta.inbox.merges_undo",
            json!({"merge_id":merge_id}),
        )
        .await;
        assert_eq!(human, agent["structuredContent"]);

        if index == 0 {
            let keeper = call_tool(
                &app,
                &key,
                &session,
                "jeeta.inbox.people_get",
                json!({"person_id":keep}),
            )
            .await;
            let journey = &keeper["open_journey"]["id"];
            for (title, due_at, assignee) in [
                ("Overdue", "2026-10-22T08:59:59Z", Some(user)),
                ("Due now", "2026-10-22T09:00:00Z", None),
                ("Due tomorrow", "2026-10-23T09:00:00Z", Some(user)),
                ("Later", "2026-10-23T09:00:01Z", None),
            ] {
                let input = json!({"title":title,"due_at":due_at,"assignee":assignee});
                let response = send(
                    &app,
                    panel(
                        Method::POST,
                        &format!("/api/inbox/journeys/{}/tasks", journey.as_str().unwrap()),
                        Some(&cookie),
                        Some(input),
                    ),
                )
                .await;
                let status = response.status();
                let body = json_body(response).await;
                assert_eq!(status, StatusCode::OK, "{body}");
            }
            for (query, args, count) in [
                (String::new(), json!({}), 2),
                ("?queue=due_24h".into(), json!({"queue":"due_24h"}), 2),
                ("?queue=overdue".into(), json!({"queue":"overdue"}), 1),
                ("?queue=all".into(), json!({"queue":"all"}), 4),
                (
                    format!("?queue=all&assignee={user}"),
                    json!({"queue":"all","assignee":user}),
                    2,
                ),
            ] {
                let response = send(
                    &app,
                    panel(
                        Method::GET,
                        &format!("/api/inbox/tasks{query}"),
                        Some(&cookie),
                        None,
                    ),
                )
                .await;
                assert_eq!(response.status(), StatusCode::OK);
                let human = json_body(response).await;
                let agent = call_tool(&app, &key, &session, "jeeta.inbox.tasks_list", args).await;
                assert_eq!(human, agent);
                assert_eq!(human.as_array().unwrap().len(), count, "{query}");
            }
        }
    }
    let response = send(
        &app,
        panel(
            Method::GET,
            "/api/inbox/tasks?queue=invalid",
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let human = json_body(response).await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.tasks_list",
        json!({"queue":"invalid"}),
    )
    .await;
    assert_eq!(human["code"], "VALIDATION");
    assert_eq!(human["code"], agent["structuredContent"]["code"]);
}

#[tokio::test]
async fn inbox_conversation_get_and_reply_have_http_mcp_parity() {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
    use jt_inbox::{ConvState, Conversation, ConversationId, Executor};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("conversation-parity").await;
    let sender =
        Arc::new(ScriptedConnector::new(Provider::Netgsm).with_hosts(&["api.netgsm.com.tr"]));
    let mut deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(sender.clone())),
    );
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    sender.push_probe(ProbeResult::success(42, json!({"account_id":"8508001234"})));
    let cap=ok(send(&app,panel(Method::POST,"/api/connectors/credentials",Some(&cookie),Some(json!({"kind_key":"sms_line","name":"SMS","credential":{"kind":"netgsm_sms","usercode":"8508001234","password":"test-secret","msgheader":"ALFA"}})))).await).await;
    let person=ok(send(&app,panel(Method::POST,"/api/inbox/people",Some(&cookie),Some(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})))).await).await;
    let id = ConversationId::new_v7();
    let now = deps.clock.now();
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.people().set_write_time(now).await.unwrap();
    r.conversations()
        .upsert_on_inbound(Conversation {
            id,
            workspace_id: ws,
            person_id: serde_json::from_value(person["person"]["id"].clone()).unwrap(),
            capability_id: serde_json::from_value(cap["capability"]["id"].clone()).unwrap(),
            kind_key: "sms_line".into(),
            state: ConvState::Ours,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(now),
            last_outbound_at: None,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/inbox/conversations/{id}"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.conversations_get",
        json!({"conversation_id":id}),
    )
    .await;
    assert_eq!(human, agent);
    jt_testkit::flows::price_sms(&deps, ws).await;
    sender.push_sms(Ok(jt_app::ports::connectors::SendReceipt {
        provider_id: "receipt-1".into(),
        cost_minor: None,
    }));
    let input = json!({"text":"Hello","intent":"reply","request_key":"parity-reply"});
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/conversations/{id}/reply"),
            Some(&cookie),
            Some(input.clone()),
        ),
    )
    .await)
    .await;
    let mut args = input;
    args["conversation_id"] = json!(id);
    let agent = call_tool(&app, &key, &session, "jeeta.inbox.reply", args).await;
    assert_eq!(human, agent);
    assert_eq!(human["state"], "sent");
    let mut r = deps.uow.tenant(ws).await.unwrap();
    assert_eq!(r.messages().list(id, 50).await.unwrap().len(), 1);
}

#[tokio::test]
async fn inbox_pending_and_context_have_http_mcp_parity_without_strategy() {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
    use jt_inbox::{ConvState, Conversation, ConversationId, Executor};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("conversation-parity").await;
    let sender =
        Arc::new(ScriptedConnector::new(Provider::Netgsm).with_hosts(&["api.netgsm.com.tr"]));
    let mut deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(sender.clone())),
    );
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    sender.push_probe(ProbeResult::success(42, json!({"account_id":"8508001234"})));
    let cap=ok(send(&app,panel(Method::POST,"/api/connectors/credentials",Some(&cookie),Some(json!({"kind_key":"sms_line","name":"SMS","credential":{"kind":"netgsm_sms","usercode":"8508001234","password":"test-secret","msgheader":"ALFA"}})))).await).await;
    let person=ok(send(&app,panel(Method::POST,"/api/inbox/people",Some(&cookie),Some(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})))).await).await;
    let id = ConversationId::new_v7();
    let now = deps.clock.now();
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.people().set_write_time(now).await.unwrap();
    r.conversations()
        .upsert_on_inbound(Conversation {
            id,
            workspace_id: ws,
            person_id: serde_json::from_value(person["person"]["id"].clone()).unwrap(),
            capability_id: serde_json::from_value(cap["capability"]["id"].clone()).unwrap(),
            kind_key: "sms_line".into(),
            state: ConvState::Ours,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(now),
            last_outbound_at: None,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();

    let mut r = deps.uow.tenant(ws).await.unwrap();
    let mut policy = r.workspace_policy().get().await.unwrap();
    policy
        .inbox
        .status_labels
        .insert("new".into(), "Özel başlangıç".into());
    r.workspace_policy().set(policy, now).await.unwrap();
    r.commit().await.unwrap();
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let version = r.strategy().current_approved().await.unwrap().unwrap();
    r.strategy()
        .set_status(
            version.id,
            serde_json::from_value(json!("archived")).unwrap(),
            now,
            None,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/inbox/conversations/{id}/context"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.context",
        json!({"conversation_id":id}),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["status_labels"].as_object().unwrap().len(), 9);
    assert_eq!(human["status_labels"]["new"], "Özel başlangıç");
    assert_eq!(human["status_labels"]["won"], "Kazanıldı");
    assert_eq!(
        human["status_label_overrides"],
        json!({"new":"Özel başlangıç"})
    );
    assert!(human["strategy_guidance"].is_null());
    assert_eq!(human["person"]["id"], person["person"]["id"]);
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.conversations()
        .update_executor(id, Executor::Human { user_id: None })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let human = ok(send(
        &app,
        panel(Method::GET, "/api/inbox/pending", Some(&cookie), None),
    )
    .await)
    .await;
    let agent = call_tool(&app, &key, &session, "jeeta.inbox.pending", json!({})).await;
    assert_eq!(human, agent);
    assert_eq!(human["ours"][0]["id"], json!(id));
    for status in ["pending_payment", "suspended"] {
        let mut r = deps.uow.platform().await.unwrap();
        r.workspace_set_status(
            ws,
            serde_json::from_value(json!(status)).unwrap(),
            "test status transition",
            &jt_ledger::Actor::System {
                component: "test".into(),
            },
        )
        .await
        .unwrap();
        r.commit().await.unwrap();
        for (path, tool, input) in [
            (
                "/api/inbox/pending".to_string(),
                "jeeta.inbox.pending",
                json!({}),
            ),
            (
                format!("/api/inbox/conversations/{id}/context"),
                "jeeta.inbox.context",
                json!({"conversation_id":id}),
            ),
        ] {
            let response = send(&app, panel(Method::GET, &path, Some(&cookie), None)).await;
            let human = json_body(response).await;
            let agent = tool_result(&app, &key, &session, tool, input).await;
            assert_eq!(human["code"], "WORKSPACE_INACTIVE");
            assert_eq!(human["code"], agent["structuredContent"]["code"]);
        }
    }
}

/// A consumer-equivalent System context uses the same transaction/reducer/effects path.
/// The consumer itself cannot emit Won from an inbound message; that event is supplied here
/// explicitly to compare identical domain input on all three entry paths.
#[tokio::test]
async fn panel_mcp_consumer_effect_parity() {
    use jt_app::{ctx::Ctx, usecases::inbox::journeys};
    use jt_ledger::Actor;
    use jt_tenancy::Permission;
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("effect-parity").await;
    let mut deps = deps(&db);
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let mut policy = r.workspace_policy().get().await.unwrap();
    policy
        .inbox
        .status_labels
        .insert("won".into(), "Satış tamamlandı".into());
    r.workspace_policy()
        .set(policy, deps.clock.now())
        .await
        .unwrap();
    r.commit().await.unwrap();
    let mut results = Vec::new();
    for (i, phone) in ["05321234001", "05321234002", "05321234003"]
        .iter()
        .enumerate()
    {
        let response = send(&app, panel(Method::POST, "/api/inbox/people", Some(&cookie),
            Some(json!({"display_name":"Parity", "source":"form", "identities":[{"channel":"phone","value":phone}]})))).await;
        assert!(response.status().is_success());
        let person = json_body(response).await;
        let person_id = serde_json::from_value(person["person"]["id"].clone()).unwrap();
        let mut r = deps.uow.tenant(ws).await.unwrap();
        let journey = r.journeys().open_for(person_id).await.unwrap().unwrap();
        drop(r);
        let response = send(&app, panel(Method::POST, &format!("/api/inbox/journeys/{}/tasks", journey.id), Some(&cookie),
            Some(json!({"title":"Follow up", "due_at":serde_json::to_value(&journey).unwrap()["opened_at"]})))).await;
        assert!(
            response.status().is_success(),
            "{}",
            json_body(response).await
        );
        let original_task = json_body(response).await;
        let input = json!({"kind":"won", "idempotency_key":format!("won-{i}"), "payload":{"product":"Service","amount_minor":12500,"currency":"TRY"}});
        let output = match i {
            0 => {
                let response = send(
                    &app,
                    panel(
                        Method::POST,
                        &format!("/api/inbox/journeys/{}/events", journey.id),
                        Some(&cookie),
                        Some(input),
                    ),
                )
                .await;
                assert_eq!(response.status(), StatusCode::OK);
                json_body(response).await
            }
            1 => {
                let mut input = input;
                input["journey_id"] = json!(journey.id);
                call_tool(&app, &key, &session, "jeeta.inbox.events_report", input).await
            }
            _ => {
                let ctx = Ctx {
                    workspace_id: ws,
                    actor: Actor::System {
                        component: "scheduler:inbox_consume".into(),
                    },
                    permissions: [Permission::InboxWork].into(),
                    role_key: None,
                    now: deps.clock.now(),
                    agent_connection_id: None,
                };
                serde_json::to_value(
                    journeys::report(
                        &deps,
                        &ctx,
                        journey.id,
                        serde_json::from_value(input).unwrap(),
                    )
                    .await
                    .unwrap(),
                )
                .unwrap()
            }
        };
        assert_eq!(output["effects"], json!(["close_tasks"]));
        let response = send(
            &app,
            panel(
                Method::GET,
                &format!("/api/inbox/journeys/{}", journey.id),
                Some(&cookie),
                None,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let human = json_body(response).await;
        let agent = call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.journeys_get",
            json!({"journey_id":journey.id}),
        )
        .await;
        assert_eq!(human, agent);
        assert_eq!(human["status_labels"].as_object().unwrap().len(), 9);
        assert_eq!(human["status_labels"]["won"], "Satış tamamlandı");
        assert_eq!(human["status_labels"]["new"], "Yeni");
        assert_eq!(human["journey"]["status"], "won");
        let tasks = human["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 1);
        let closed = tasks
            .iter()
            .find(|t| t["id"] == original_task["id"])
            .unwrap();
        assert_eq!(closed["status"], "done");
        assert_eq!(human["events"].as_array().unwrap().len(), 1);
        let mut state = human["journey"].clone();
        for key in ["id", "person_id", "updated_at"] {
            state.as_object_mut().unwrap().remove(key);
        }
        results.push((state, output));
    }
    assert_eq!(results[0], results[1]);
    assert_eq!(results[1], results[2]);
}

#[tokio::test]
async fn email_reply_headers_and_request_key_have_http_mcp_parity() {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
    use jt_inbox::{ConvState, Conversation, ConversationId, Executor};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("conversation-parity").await;
    let sender = Arc::new(ScriptedConnector::new(Provider::Mail));
    let mut deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(sender.clone())),
    );
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    sender.push_probe(ProbeResult::success(
        42,
        json!({"account_id":"support@example.com"}),
    ));
    let cap=ok(send(&app,panel(Method::POST,"/api/connectors/credentials",Some(&cookie),Some(json!({"kind_key":"mailbox","name":"Mail","credential":{"kind":"mailbox","smtp_host":"smtp.example.com","smtp_port":465,"imap_host":"imap.example.com","imap_port":993,"username":"support@example.com","password":"test-secret","from_address":"support@example.com","tls":"implicit"}})))).await).await;
    let person=ok(send(&app,panel(Method::POST,"/api/inbox/people",Some(&cookie),Some(json!({"display_name":"Ada","identities":[{"channel":"email","value":"ada@example.com"}],"source":"form"})))).await).await;
    let id = ConversationId::new_v7();
    let now = deps.clock.now();
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.people().set_write_time(now).await.unwrap();
    r.conversations()
        .upsert_on_inbound(Conversation {
            id,
            workspace_id: ws,
            person_id: serde_json::from_value(person["person"]["id"].clone()).unwrap(),
            capability_id: serde_json::from_value(cap["capability"]["id"].clone()).unwrap(),
            kind_key: "mailbox".into(),
            state: ConvState::Ours,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(now),
            last_outbound_at: None,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/inbox/conversations/{id}"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.conversations_get",
        json!({"conversation_id":id}),
    )
    .await;
    assert_eq!(human, agent);
    sender.push_mail(Ok(jt_app::ports::connectors::SendReceipt {
        provider_id: "receipt-1".into(),
        cost_minor: None,
    }));
    let input = json!({"text":"Hello","intent":"reply","request_key":"parity-reply","subject":"Re: Question","in_reply_to":"<question@example.com>","references":["<question@example.com>"]});
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/conversations/{id}/reply"),
            Some(&cookie),
            Some(input.clone()),
        ),
    )
    .await)
    .await;
    let mut args = input;
    args["conversation_id"] = json!(id);
    let agent = call_tool(&app, &key, &session, "jeeta.inbox.reply", args).await;
    assert_eq!(human, agent);
    assert_eq!(human["state"], "sent");
    let mut r = deps.uow.tenant(ws).await.unwrap();
    assert_eq!(r.messages().list(id, 50).await.unwrap().len(), 1);
}

#[tokio::test]
async fn mailbox_hosts_probe_and_retire_surface_parity() {
    use jt_testkit::fakes::HostCall;
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("mailbox-parity").await;
    let mail = Arc::new(ScriptedConnector::new(Provider::Mail));
    let mut deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(mail.clone())),
    );
    let hosts = RecordingTenantHosts::new();
    deps.hosts = Arc::new(hosts.clone());
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    for surface in ["panel", "mcp"] {
        let account = format!("{surface}@example.com");
        let smtp = format!("smtp.{surface}.example.com");
        let imap = format!("imap.{surface}.example.com");
        let body = json!({"kind_key":"mailbox","name":"Mail","credential":{"kind":"mailbox","smtp_host":smtp,"smtp_port":465,"imap_host":imap,"imap_port":993,"username":account,"password":"mail-private","from_address":account,"tls":"implicit"}});
        mail.push_probe(ProbeResult::success(42, json!({"account_id":account})));
        let created = if surface == "panel" {
            let response = send(
                &app,
                panel(
                    Method::POST,
                    "/api/connectors/credentials",
                    Some(&cookie),
                    Some(body),
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            json_body(response).await
        } else {
            call_tool(
                &app,
                &key,
                &session,
                "jeeta.connector.set_credentials",
                body,
            )
            .await
        };
        assert_eq!(created["capability"]["status"], "verified", "{created}");
        assert!(!created.to_string().contains("mail-private"));
        assert_eq!(
            created["capability"]["connector_public"]["hosts"],
            json!([imap, smtp])
        );
        assert!(hosts.calls().iter().any(|c| matches!(c,HostCall::Rebuild(w,hs) if *w == ws && hs.contains(&smtp) && hs.contains(&imap))));
        let id = created["capability"]["id"].as_str().unwrap();
        mail.push_probe(ProbeResult::success(42, json!({"account_id":account})));
        let human = json_body(
            send(
                &app,
                panel(
                    Method::POST,
                    &format!("/api/connectors/{id}/probe"),
                    Some(&cookie),
                    None,
                ),
            )
            .await,
        )
        .await;
        mail.push_probe(ProbeResult::success(42, json!({"account_id":account})));
        let agent = call_tool(
            &app,
            &key,
            &session,
            "jeeta.connector.probe",
            json!({"capability_id":id}),
        )
        .await;
        assert_eq!(human, agent);
        let retired = if surface == "panel" {
            json_body(
                send(
                    &app,
                    panel(
                        Method::POST,
                        &format!("/api/capabilities/{id}/retire"),
                        Some(&cookie),
                        Some(json!({"confirm":true})),
                    ),
                )
                .await,
            )
            .await
        } else {
            call_tool(
                &app,
                &key,
                &session,
                "jeeta.capability.retire",
                json!({"capability_id":id,"confirm":true}),
            )
            .await
        };
        assert_eq!(retired["capability"]["status"], "retired", "{retired}");
        for host in [smtp, imap] {
            assert!(hosts.calls().contains(&HostCall::Revoke(ws, host)));
        }
    }
}

#[tokio::test]
async fn inbox_consent_suppressions_and_send_have_http_mcp_parity() {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("consent-parity").await;
    let sender =
        Arc::new(ScriptedConnector::new(Provider::Netgsm).with_hosts(&["api.netgsm.com.tr"]));
    let mut deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(sender.clone())),
    );
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    sender.push_probe(ProbeResult::success(42, json!({"account_id":"8508001234"})));
    ok(send(&app,panel(Method::POST,"/api/connectors/credentials",Some(&cookie),Some(json!({"kind_key":"sms_line","name":"SMS","credential":{"kind":"netgsm_sms","usercode":"8508001234","password":"test-secret","msgheader":"ALFA"}})))).await).await;
    let created=ok(send(&app,panel(Method::POST,"/api/inbox/people",Some(&cookie),Some(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})))).await).await;
    let person = created["person"]["id"].as_str().unwrap();
    let base = format!("/api/inbox/people/{person}");
    let input = json!({"channel":"sms","text":"Offer","intent":"commercial","request_key":"commercial-parity"});
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                &format!("{base}/send"),
                Some(&cookie),
                Some(input.clone()),
            ),
        )
        .await,
    )
    .await;
    let mut args = input.clone();
    args["person_id"] = json!(person);
    let agent = tool_result(&app, &key, &session, "jeeta.inbox.send", args.clone()).await;
    assert_eq!(human["code"], "FORBIDDEN");
    assert_eq!(human["message"], "IZIN_YOK");
    assert_eq!(agent["structuredContent"], human);
    let consent =
        json!({"channel":"sms","kind":"explicit","source":"agent","at":"2020-01-01T00:00:00Z"});
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("{base}/consents"),
            Some(&cookie),
            Some(consent.clone()),
        ),
    )
    .await)
    .await;
    let mut record_args = consent;
    record_args["person_id"] = json!(person);
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.consent_record",
        record_args,
    )
    .await;
    assert_ne!(human["id"], agent["id"]);
    for field in [
        "person_id",
        "channel",
        "kind",
        "source",
        "at",
        "sync_state",
        "attempts",
    ] {
        assert_eq!(human[field], agent[field], "{field}");
    }
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("{base}/consents"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    assert_eq!(
        human,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.consent_list",
            json!({"person_id":person})
        )
        .await
    );
    assert_eq!(human["consents"].as_array().unwrap().len(), 2);
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("{base}/suppressions"),
            Some(&cookie),
            Some(json!({"channel":"sms","reason":"manual"})),
        ),
    )
    .await)
    .await;
    assert_eq!(
        human,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.suppressions_add",
            json!({"person_id":person,"channel":"sms","reason":"manual"})
        )
        .await
    );
    let human = ok(send(
        &app,
        panel(
            Method::DELETE,
            &format!("{base}/suppressions/sms/manual"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    assert_eq!(
        human,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.suppressions_remove",
            json!({"person_id":person,"channel":"sms","reason":"manual"})
        )
        .await
    );
    jt_testkit::flows::price_sms(&deps, ws).await;
    sender.push_sms(Ok(jt_app::ports::connectors::SendReceipt {
        provider_id: "commercial-1".into(),
        cost_minor: None,
    }));
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("{base}/send"),
            Some(&cookie),
            Some(input),
        ),
    )
    .await)
    .await;
    assert_eq!(
        human,
        call_tool(&app, &key, &session, "jeeta.inbox.send", args).await
    );
    assert_eq!(human["state"], "sent");
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let person = serde_json::from_value(json!(person)).unwrap();
    let conversations = r.conversations().list(Some(person), 10).await.unwrap();
    assert_eq!(conversations.len(), 1);
    assert_eq!(conversations[0].last_inbound_at, None);
    assert_eq!(
        r.messages()
            .list(conversations[0].id, 10)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn inbox_quotes_and_appointments_have_http_mcp_parity() {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("quote-appointment-parity").await;
    let sender =
        Arc::new(ScriptedConnector::new(Provider::Netgsm).with_hosts(&["api.netgsm.com.tr"]));
    let mut deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(sender.clone())),
    );
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    sender.push_probe(ProbeResult::success(42, json!({"account_id":"8508001234"})));
    ok(send(&app,panel(Method::POST,"/api/connectors/credentials",Some(&cookie),Some(json!({"kind_key":"sms_line","name":"SMS","credential":{"kind":"netgsm_sms","usercode":"8508001234","password":"test-secret","msgheader":"ALFA"}})))).await).await;
    let created = ok(send(&app,panel(Method::POST,"/api/inbox/people",Some(&cookie),Some(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})))).await).await;
    let person = created["person"]["id"].as_str().unwrap();
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let j = r
        .journeys()
        .open_for(serde_json::from_value(json!(person)).unwrap())
        .await
        .unwrap()
        .unwrap();
    drop(r);
    let base = format!("/api/inbox/journeys/{}", j.id);
    ok(send(&app,panel(Method::POST,&format!("/api/inbox/people/{person}/consents"),Some(&cookie),Some(json!({"channel":"sms","kind":"explicit","source":"agent","at":"2020-01-01T00:00:00Z"})))).await).await;
    let quote_input = json!({"amount_minor":12500,"currency":"TRY","valid_until":"2099-01-01T00:00:00Z","file_ref":"opaque:owner-reference","channel":"sms","text":"Quote details","intent":"commercial","request_key":"quote-parity"});
    jt_testkit::flows::price_sms(&deps, ws).await;
    sender.push_sms(Ok(jt_app::ports::connectors::SendReceipt {
        provider_id: "quote-parity".into(),
        cost_minor: None,
    }));
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("{base}/quotes"),
            Some(&cookie),
            Some(quote_input.clone()),
        ),
    )
    .await)
    .await;
    let mut args = quote_input;
    args["journey_id"] = json!(j.id);
    assert_eq!(
        human,
        call_tool(&app, &key, &session, "jeeta.inbox.quotes_send", args).await
    );
    assert_eq!(human["delivery"]["state"], "sent");
    let quote_id = human["quote"]["id"].as_str().unwrap();
    let human = ok(send(
        &app,
        panel(Method::GET, &format!("{base}/quotes"), Some(&cookie), None),
    )
    .await)
    .await;
    assert_eq!(
        human,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.quotes_list",
            json!({"journey_id":j.id})
        )
        .await
    );
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/quotes/{quote_id}/accept"),
            Some(&cookie),
            Some(json!({})),
        ),
    )
    .await)
    .await;
    assert_eq!(
        human,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.quotes_accept",
            json!({"quote_id":quote_id})
        )
        .await
    );
    assert_eq!(human["state"], "accepted");

    let booking = json!({"starts_at":"2099-01-01T12:00:00Z","ends_at":"2099-01-01T13:00:00Z","location":"Office","intent":"reply"});
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("{base}/appointments"),
            Some(&cookie),
            Some(booking.clone()),
        ),
    )
    .await)
    .await;
    let mut args = booking.clone();
    args["journey_id"] = json!(j.id);
    let agent = call_tool(&app, &key, &session, "jeeta.inbox.appointments_book", args).await;
    assert_ne!(human["appointment"]["id"], agent["appointment"]["id"]);
    for field in [
        "journey_id",
        "starts_at",
        "ends_at",
        "location",
        "state",
        "created_at",
    ] {
        assert_eq!(
            human["appointment"][field], agent["appointment"][field],
            "{field}"
        );
    }
    assert_eq!(human["notification"], agent["notification"]);
    assert_eq!(human["reminder"]["due_at"], "2099-01-01T11:00:00Z");
    // Existing journey reads expose persisted bookings on both surfaces after reload.
    let read = ok(send(&app, panel(Method::GET, &base, Some(&cookie), None)).await).await;
    assert_eq!(read["appointments"].as_array().unwrap().len(), 2);
    assert!(
        read["appointments"]
            .as_array()
            .unwrap()
            .contains(&human["appointment"])
    );
    assert!(
        read["appointments"]
            .as_array()
            .unwrap()
            .contains(&agent["appointment"])
    );
    assert_eq!(
        read,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.journeys_get",
            json!({"journey_id":j.id})
        )
        .await
    );
    let held_id = human["appointment"]["id"].as_str().unwrap();
    let cancel_id = agent["appointment"]["id"].as_str().unwrap();
    for (id, action) in [(held_id, "held"), (cancel_id, "cancel")] {
        let human = ok(send(
            &app,
            panel(
                Method::POST,
                &format!("/api/inbox/appointments/{id}/{action}"),
                Some(&cookie),
                Some(json!({})),
            ),
        )
        .await)
        .await;
        assert_eq!(
            human,
            call_tool(
                &app,
                &key,
                &session,
                &format!("jeeta.inbox.appointments_{action}"),
                json!({"appointment_id":id})
            )
            .await
        );
    }
    let mut invalid = booking;
    invalid["ends_at"] = json!("2099-01-01T11:00:00Z");
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                &format!("{base}/appointments"),
                Some(&cookie),
                Some(invalid.clone()),
            ),
        )
        .await,
    )
    .await;
    invalid["journey_id"] = json!(j.id);
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.appointments_book",
        invalid,
    )
    .await;
    assert_eq!(human["code"], "VALIDATION");
    assert_eq!(human, agent["structuredContent"]);
    // A late provider receipt is historical even on the actual PostgreSQL repositories.
    ok(send(
        &app,
        panel(
            Method::PUT,
            "/api/inbox/lost-reasons",
            Some(&cookie),
            Some(json!({"key":"fiyat","label":"Fiyat","active":true})),
        ),
    )
    .await)
    .await;
    jt_testkit::flows::price_sms(&deps, ws).await;
    sender.push_sms(Err(ConnectorError::unknown(
        "provider acknowledgement lost",
    )));
    let late = ok(send(&app,panel(Method::POST,&format!("{base}/quotes"),Some(&cookie),Some(json!({"amount_minor":100,"currency":"TRY","valid_until":"2099-01-01T00:00:00Z","channel":"sms","text":"Revised quote","intent":"commercial","request_key":"late-quote"})))).await).await;
    assert_eq!(late["delivery"]["state"], "unknown");
    ok(send(&app,panel(Method::POST,&format!("{base}/events"),Some(&cookie),Some(json!({"kind":"lost","idempotency_key":"close-late-quote","payload":{"reason_key":"fiyat"}})))).await).await;
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let closed = r.journeys().get(j.id).await.unwrap().unwrap();
    let rows = r
        .outbox()
        .list_pending(
            "unknown",
            deps.clock.now() + std::time::Duration::from_secs(1),
            100,
        )
        .await
        .unwrap();
    let outbox = rows
        .iter()
        .find(|row| json!(row.message_id) == late["delivery"]["message_id"])
        .unwrap()
        .id;
    drop(r);
    let ctx = jt_app::ctx::Ctx {
        workspace_id: ws,
        actor: jt_ledger::Actor::System {
            component: "quote-evidence".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now: deps.clock.now(),
        agent_connection_id: None,
    };
    for _ in 0..2 {
        jt_app::usecases::inbox::replies::record_result(
            &deps,
            &ctx,
            outbox,
            Ok(jt_app::ports::connectors::SendReceipt {
                provider_id: "late-quote".into(),
                cost_minor: None,
            }),
        )
        .await
        .unwrap();
    }
    let mut r = deps.uow.tenant(ws).await.unwrap();
    assert_eq!(r.journeys().get(j.id).await.unwrap().unwrap(), closed);
    assert!(
        r.journeys()
            .event_by_key(&format!(
                "quote:{}:sent",
                late["quote"]["id"].as_str().unwrap()
            ))
            .await
            .unwrap()
            .is_some()
    );
    drop(r);
    // Missing identifiers must have the same error on both surfaces.
    let missing = jt_inbox::JourneyId::new_v7();
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                &format!("/api/inbox/quotes/{missing}/accept"),
                Some(&cookie),
                Some(json!({})),
            ),
        )
        .await,
    )
    .await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.quotes_accept",
        json!({"quote_id":missing}),
    )
    .await;
    assert_eq!(human["code"], "NOT_FOUND");
    assert_eq!(human, agent["structuredContent"]);
}
#[tokio::test]
async fn inbox_erasure_has_http_mcp_parity() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_workspace("erasure-parity").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let p = call_tool(&app,&key,&session,"jeeta.inbox.people_create",json!({"display_name":"Private Name","source":"form","identities":[{"channel":"email","value":"private@example.test"}]})).await;
    let id = p["person"]["id"].as_str().unwrap();
    for body in [json!({}), json!({"confirm":false})] {
        let human = json_body(
            send(
                &app,
                panel(
                    Method::POST,
                    &format!("/api/inbox/people/{id}/erase"),
                    Some(&cookie),
                    Some(body.clone()),
                ),
            )
            .await,
        )
        .await;
        let mut args = body;
        args["person_id"] = json!(id);
        let agent = tool_result(&app, &key, &session, "jeeta.inbox.people_erase", args).await;
        assert_eq!(human["code"], "VALIDATION");
        assert_eq!(human, agent["structuredContent"]);
    }
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                &format!("/api/inbox/people/{id}/erase"),
                Some(&cookie),
                Some(json!({"confirm":true})),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(human, json!({"person_id":id,"erased":true}));
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.people_erase",
        json!({"person_id":id,"confirm":true}),
    )
    .await;
    assert_eq!(human, agent);
}

#[tokio::test]
async fn leadgen_people_and_journey_results_have_http_mcp_parity() {
    use jt_app::ports::connectors::LeadGenRecord;
    use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
    use jt_connector::{Credential, EventKind, InboundEvent, InboundEventId};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("leadgen-parity").await;
    let mut deps = deps(&db);
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let connector = Arc::new(ScriptedConnector::new(Provider::Meta));
    deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(connector.clone()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    approve_inbox_strategy(&app, &cookie).await;
    let now = deps.clock.now();
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "facebook_page".into(),
            name: "Page".into(),
            ..Default::default()
        },
        now,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.external_id = Some("page".into());
    let credential = Credential::PageToken {
        page_id: "page".into(),
        token: "page-secret".into(),
    };
    let sealed = deps
        .seal
        .seal(ws, &serde_json::to_vec(&credential).unwrap())
        .unwrap();
    let event = InboundEvent {
        id: InboundEventId::new_v7(),
        workspace_id: ws,
        capability_id: Some(cap.id),
        provider: Provider::Meta,
        external_id: "leadgen:lead".into(),
        kind: EventKind::LeadGen,
        payload: json!({"leadgen":{"page_id":"page","leadgen_id":"lead"}}),
        received_at: now,
        processed_at: None,
    };
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.inbound_events().insert_if_new(event, None).await.unwrap();
    r.commit().await.unwrap();
    connector.push_leadgen(Ok(LeadGenRecord {
        leadgen_id: "lead".into(),
        form_id: Some("form".into()),
        ad_id: Some("ad".into()),
        campaign_id: None,
        campaign_name: None,
        created_time: Some(now - time::Duration::days(1)),
        fields: [("email".into(), vec!["lead@example.test".into()])].into(),
    }));
    assert_eq!(
        jt_app::usecases::inbox::consumer::consume_workspace(&deps, ws, now)
            .await
            .changed,
        1
    );
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let p = r
        .people()
        .find_by_identity(jt_inbox::IdentityChannel::Email, "lead@example.test")
        .await
        .unwrap()
        .unwrap();
    let j = r.journeys().open_for(p.id).await.unwrap().unwrap();
    drop(r);
    for (path, tool, args) in [
        (
            format!("/api/inbox/people/{}", p.id),
            "jeeta.inbox.people_get",
            json!({"person_id":p.id}),
        ),
        (
            format!("/api/inbox/journeys/{}", j.id),
            "jeeta.inbox.journeys_get",
            json!({"journey_id":j.id}),
        ),
    ] {
        let response = send(&app, panel(Method::GET, &path, Some(&cookie), None)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let human = json_body(response).await;
        let agent = call_tool(&app, &key, &session, tool, args).await;
        assert_eq!(human, agent);
        if tool.ends_with("journeys_get") {
            assert_eq!(human["attribution"]["leadgen_id"], "lead");
            assert_eq!(human["attribution"]["adset_id"], Value::Null);
            assert_eq!(human["tasks"].as_array().unwrap().len(), 1);
            assert_eq!(
                human["events"][0]["kind"]["lead_received"]["leadgen_id"],
                "lead"
            );
        } else {
            assert_eq!(human["person"]["first_touch"]["source"], "meta_ads");
        }
    }
}

#[tokio::test]
async fn budget_cap_http_409_mcp_parity() {
    use axum::response::IntoResponse;
    let error =
        jt_app::error::AppError::budget_cap(json!({"remaining_minor":2,"requested_minor":3}));
    let http = jt_panel_http::error::ApiError(error.clone()).into_response();
    assert_eq!(http.status(), StatusCode::CONFLICT);
    let body = json_body(http).await;
    let mcp = jt_mcp::errors::tool_error(error);
    assert_eq!(mcp.is_error, Some(true));
    assert_eq!(mcp.structured_content, Some(body.clone()));
    assert_eq!(body["code"], "BUDGET_CAP");
    assert_eq!(
        body["details"],
        json!({"remaining_minor":2,"requested_minor":3})
    );
}

#[tokio::test]
async fn studio_controls_have_schema_error_effect_and_actor_parity() {
    use jt_app::{ctx::Ctx, ports::studio::*};
    use jt_ledger::Actor;
    use jt_tenancy::SystemRole;
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("studio-twins").await;
    let mut deps = deps(&db);
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(jt_testkit::fakes::FIXED_NOW));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    // The brake is available before a strategy is approved.
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/studio/brake",
                Some(&cookie),
                Some(json!({"engaged":true,"expected_revision":0})),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(human["revision"], 1);
    assert_eq!(human["brake_engaged"], true);
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.brake",
        json!({"engaged":false,"expected_revision":1}),
    )
    .await;
    assert_eq!(agent["revision"], 2);
    assert_eq!(agent["brake_engaged"], false);
    let stale = json!({"engaged":true,"expected_revision":0});
    let response = send(
        &app,
        panel(
            Method::POST,
            "/api/studio/brake",
            Some(&cookie),
            Some(stale.clone()),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let human = json_body(response).await;
    let agent = tool_result(&app, &key, &session, "jeeta.studio.brake", stale).await;
    assert_eq!(human, agent["structuredContent"]);
    approve_inbox_strategy(&app, &cookie).await;
    // Build immutable work under the same real tenant transaction used by both surfaces.
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let version = r.strategy().current_approved().await.unwrap().unwrap();
    let h = r.hypotheses().list(version.id).await.unwrap().remove(0);
    let cap = jt_capability::Capability::new(
        jt_capability::CapabilityId::new_v7(),
        ws,
        jt_capability::NewCapability {
            kind_key: "x".into(),
            name: "studio".into(),
            ..Default::default()
        },
        deps.clock.now(),
    )
    .unwrap();
    r.capabilities().insert(cap.clone(), None).await.unwrap();
    let arm = Arm::new(
        ArmId::new_v7(),
        ws,
        ArmKey {
            hypothesis_id: h.id,
            channel: "x".into(),
            content_type: "text".into(),
            lane: serde_json::from_value(json!("organic")).unwrap(),
        },
    )
    .unwrap();
    r.studio().insert_arm(arm.clone()).await.unwrap();
    let chain = Chain {
        workspace_id: ws,
        born_version_id: version.id,
        hypothesis_id: h.id,
        arm_id: arm.id,
    };
    let slot = Slot {
        id: SlotId::new_v7(),
        chain: chain.clone(),
        capability_id: cap.id,
        scheduled_at: deps.clock.now(),
        state: SlotState::Planned,
        revision: 0,
    };
    r.studio()
        .insert_slots("twins", vec![slot.clone()])
        .await
        .unwrap();
    r.studio()
        .save_piece(
            slot.id,
            0,
            Piece {
                id: PieceId::new_v7(),
                chain,
                revision: 1,
                text: "draft".into(),
                media: vec![],
                adaptations: Default::default(),
            },
            "piece",
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    let approval = json!({"target":{"slot":slot.id},"expected_revision":1});
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/studio/approvals",
                Some(&cookie),
                Some(approval.clone()),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(human["revision"], 1);
    assert_eq!(human["approval"]["by"], json!(user));
    let ctx = Ctx {
        workspace_id: ws,
        actor: Actor::Human { user_id: user },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: deps.clock.now(),
        agent_connection_id: None,
    };
    let tool = jt_mcp::registry()
        .into_iter()
        .find(|t| t.name == "jeeta.studio.approve")
        .unwrap();
    assert_eq!(
        human,
        (tool.run)(&deps, &ctx, approval.clone()).await.unwrap()
    );
    let agent = tool_result(&app, &key, &session, "jeeta.studio.approve", approval).await;
    assert_eq!(agent["structuredContent"]["code"], "FORBIDDEN");
    assert_eq!(
        agent["structuredContent"]["details"]["reason"],
        "owner_or_manager_human"
    );
    for (method, path, name, body) in [
        (
            Method::POST,
            "/api/studio/brake",
            "jeeta.studio.brake",
            json!({"engaged":true,"expected_revision":2,"extra":true}),
        ),
        (
            Method::POST,
            "/api/studio/approvals",
            "jeeta.studio.approve",
            json!({"target":{"slot":slot.id},"expected_revision":1,"extra":true}),
        ),
    ] {
        let human =
            json_body(send(&app, panel(method, path, Some(&cookie), Some(body.clone()))).await)
                .await;
        let agent = tool_result(&app, &key, &session, name, body).await;
        assert_eq!(human["code"], "VALIDATION");
        assert_eq!(human["code"], agent["structuredContent"]["code"]);
    }
}

#[tokio::test]
async fn studio_planning_rows_have_effect_and_error_parity() {
    use jt_app::ports::studio::{Arm, ArmId, ArmKey, Chain, Slot, SlotId, SlotState};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("studio-twins").await;
    let d = deps(&db);
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let capability = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/capabilities",
                Some(&cookie),
                Some(json!({"kind_key":"x","name":"Studio account","external_id":"studio-twins"})),
            ),
        )
        .await,
    )
    .await;
    let mut r = d.uow.tenant(ws).await.unwrap();
    let v = r.strategy().current_approved().await.unwrap().unwrap();
    let h = r.hypotheses().list(v.id).await.unwrap().remove(0);
    let arm = Arm::new(
        ArmId(d.ids.uuid()),
        ws,
        ArmKey {
            hypothesis_id: h.id,
            content_type: "text".into(),
            channel: "x".into(),
            lane: serde_json::from_value(json!("organic")).unwrap(),
        },
    )
    .unwrap();
    r.studio().insert_arm(arm.clone()).await.unwrap();
    let first = Slot {
        id: SlotId(d.ids.uuid()),
        chain: Chain {
            workspace_id: ws,
            born_version_id: v.id,
            hypothesis_id: h.id,
            arm_id: arm.id,
        },
        capability_id: serde_json::from_value(capability["capability"]["id"].clone()).unwrap(),
        scheduled_at: d.clock.now() + time::Duration::hours(1),
        state: SlotState::Planned,
        revision: 0,
    };
    let second = Slot {
        id: SlotId(d.ids.uuid()),
        ..first.clone()
    };
    r.studio()
        .insert_slots("twins", vec![first.clone(), second.clone()])
        .await
        .unwrap();
    r.commit().await.unwrap();
    for (path, tool, args) in [
        (
            "/api/studio/pending".to_owned(),
            "jeeta.studio.pending",
            json!({}),
        ),
        (
            format!("/api/studio/slots/{}", first.id),
            "jeeta.studio.slot_get",
            json!({"slot_id":first.id}),
        ),
    ] {
        let response = send(&app, panel(Method::GET, &path, Some(&cookie), None)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json_body(response).await,
            call_tool(&app, &key, &session, tool, args).await
        );
    }
    let cancel = |id| format!("/api/studio/slots/{id}/cancel");
    let response = send(
        &app,
        panel(
            Method::POST,
            &cancel(first.id),
            Some(&cookie),
            Some(json!({"expected_revision":0,"reason":"new plan"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let human = json_body(response).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.slot_cancel",
        json!({"slot_id":second.id,"expected_revision":0,"reason":"new plan"}),
    )
    .await;
    assert_eq!(human["slot"]["state"], "retired");
    assert_eq!(human["slot"]["state"], agent["slot"]["state"]);
    assert_eq!(human["slot"]["revision"], agent["slot"]["revision"]);
    let response = send(
        &app,
        panel(
            Method::POST,
            &cancel(first.id),
            Some(&cookie),
            Some(json!({"expected_revision":0,"reason":"new plan"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let err = tool_result(
        &app,
        &key,
        &session,
        "jeeta.studio.slot_cancel",
        json!({"slot_id":first.id,"expected_revision":0,"reason":"new plan"}),
    )
    .await;
    assert_eq!(err["isError"], true);
    assert!(err.to_string().contains("CONFLICT"));
    for (path, tool, input) in [
        (
            "/api/studio/trends",
            "jeeta.studio.trend_record",
            json!({"hypothesis_id":h.id,"channel":"x","summary":"Observation","observed_at":"2026-10-22T00:00:00Z","request_key":"panel-trend"}),
        ),
        (
            "/api/studio/hypotheses/proposals",
            "jeeta.studio.hypothesis_propose",
            json!({"title":"A new angle","channel":"x","metric":"reply"}),
        ),
    ] {
        let response = send(
            &app,
            panel(Method::POST, path, Some(&cookie), Some(input.clone())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let human = json_body(response).await;
        let mut args = input.clone();
        if tool.ends_with("trend_record") {
            args["request_key"] = json!("agent-trend");
        }
        let agent = call_tool(&app, &key, &session, tool, args).await;
        if tool.ends_with("trend_record") {
            assert_eq!(human["summary"], agent["summary"]);
            assert_eq!(human["hypothesis_id"], agent["hypothesis_id"]);
        } else {
            assert_eq!(human["draft_version_id"], agent["draft_version_id"]);
            assert_ne!(human["hypothesis_id"], agent["hypothesis_id"]);
        }
        let mut invalid = input;
        invalid["unexpected"] = json!(true);
        let response = send(
            &app,
            panel(Method::POST, path, Some(&cookie), Some(invalid.clone())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let err = tool_result(&app, &key, &session, tool, invalid).await;
        assert_eq!(err["isError"], true);
        assert!(err.to_string().contains("VALIDATION"));
    }
    let missing = SlotId(d.ids.uuid());
    for (method, path, tool, args, body) in [
        (
            Method::GET,
            format!("/api/studio/slots/{missing}"),
            "jeeta.studio.slot_get",
            json!({"slot_id":missing}),
            None,
        ),
        (
            Method::POST,
            cancel(missing),
            "jeeta.studio.slot_cancel",
            json!({"slot_id":missing,"expected_revision":0,"reason":"cancel"}),
            Some(json!({"expected_revision":0,"reason":"cancel"})),
        ),
    ] {
        assert_eq!(
            send(&app, panel(method, &path, Some(&cookie), body))
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        let err = tool_result(&app, &key, &session, tool, args).await;
        assert_eq!(err["isError"], true);
        assert!(err.to_string().contains("NOT_FOUND"));
    }
    let mut r = d.uow.tenant(ws).await.unwrap();
    assert_eq!(r.hypotheses().list(v.id).await.unwrap().len(), 1);
    let draft = r.strategy().current_draft().await.unwrap().unwrap();
    assert_eq!(r.hypotheses().list(draft.id).await.unwrap().len(), 3);
    assert_eq!(r.studio().list_arms().await.unwrap(), vec![arm]);
    drop(r);
    assert_eq!(
        send(
            &app,
            panel(
                Method::GET,
                "/api/studio/pending?unknown=true",
                Some(&cookie),
                None
            )
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        tool_result(
            &app,
            &key,
            &session,
            "jeeta.studio.pending",
            json!({"unknown":true})
        )
        .await["isError"],
        true
    );
}

#[tokio::test]
async fn studio_file_upload_and_piece_submission_have_effect_error_and_replay_parity() {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    }

    use jt_app::ports::studio::{Arm, ArmId, ArmKey, Chain, Slot, SlotId, SlotState};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("studio-twins").await;
    let mut d = deps(&db);
    d.files = Arc::new(jt_testkit::fakes::files::MemoryFiles::default());
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let capability = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/capabilities",
                Some(&cookie),
                Some(json!({"kind_key":"x","name":"Studio account","external_id":"studio-twins"})),
            ),
        )
        .await,
    )
    .await;
    let mut r = d.uow.tenant(ws).await.unwrap();
    let v = r.strategy().current_approved().await.unwrap().unwrap();
    let mut h = r.hypotheses().list(v.id).await.unwrap().remove(0);
    h.cadence=serde_json::from_value(json!({"organic":{"slots_per_week":7,"exploration_bps":0,"content_types":[{"key":"text","min_bps":0,"max_bps":10000}]}})).unwrap();
    r.hypotheses().upsert(v.id, h.clone()).await.unwrap();
    let arm = Arm::new(
        ArmId(d.ids.uuid()),
        ws,
        ArmKey {
            hypothesis_id: h.id,
            content_type: "text".into(),
            channel: "x".into(),
            lane: serde_json::from_value(json!("organic")).unwrap(),
        },
    )
    .unwrap();
    r.studio().insert_arm(arm.clone()).await.unwrap();
    let first = Slot {
        id: SlotId(d.ids.uuid()),
        chain: Chain {
            workspace_id: ws,
            born_version_id: v.id,
            hypothesis_id: h.id,
            arm_id: arm.id,
        },
        capability_id: serde_json::from_value(capability["capability"]["id"].clone()).unwrap(),
        scheduled_at: d.clock.now() + time::Duration::hours(1),
        state: SlotState::Planned,
        revision: 0,
    };
    let second = Slot {
        id: SlotId(d.ids.uuid()),
        ..first.clone()
    };
    r.studio()
        .insert_slots("twins", vec![first.clone(), second.clone()])
        .await
        .unwrap();
    r.commit().await.unwrap();

    let upload = json!({"request_key":"twins-upload","filename":"a.png","mime":"image/png","content":{"kind":"bytes_base64","data":"iVBORw0KGgphc3NldA=="}});
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            "/api/studio/files",
            Some(&cookie),
            Some(upload.clone()),
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.file_upload",
        upload.clone(),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["size_bytes"], 13);
    let mut changed = upload.clone();
    changed["filename"] = json!("changed.png");
    let err = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/studio/files",
                Some(&cookie),
                Some(changed.clone()),
            ),
        )
        .await,
    )
    .await;
    let tool = tool_result(&app, &key, &session, "jeeta.studio.file_upload", changed).await;
    assert_eq!(err["code"], "CONFLICT");
    assert_eq!(err["code"], tool["structuredContent"]["code"]);
    // A human makes the upload a material of a confirmed olay (spec 2026-11-03 D2): the piece
    // shows it and speaks about that olay.
    let olay = jt_testkit::studio_contract::confirmed_olay(ws);
    let mut r = d.uow.tenant(ws).await.unwrap();
    r.studio_materials()
        .insert_olay(olay.clone())
        .await
        .unwrap();
    r.studio_materials()
        .insert_material(jt_testkit::studio_contract::eligible_material(
            &olay,
            serde_json::from_value(human["id"].clone()).unwrap(),
        ))
        .await
        .unwrap();
    r.commit().await.unwrap();
    let path = format!("/api/studio/slots/{}/piece", first.id);
    let body = json!({"expected_revision":0,"request_key":"twins-piece","text":"agent content","media":[{"kind":"file","id":human["id"]}],"adaptations":{"studio-twins":{"text":"account content","media":[]}},"subject":{"kind":"olay","olay_id":olay.id}});
    let out = ok(send(
        &app,
        panel(Method::POST, &path, Some(&cookie), Some(body.clone())),
    )
    .await)
    .await;
    let mut args = body.clone();
    args["slot_id"] = json!(first.id);
    let replay = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.piece_submit",
        args.clone(),
    )
    .await;
    assert_eq!(out, replay);
    assert_eq!(out["slot"]["revision"], 1);
    assert_eq!(out["slot"]["state"], "ready");
    let mut bad = body.clone();
    bad["request_key"] = json!("bad");
    bad["expected_revision"] = json!(1);
    bad["media"] = json!([{"kind":"file","id":SlotId::new_v7()}]);
    let human = json_body(
        send(
            &app,
            panel(Method::POST, &path, Some(&cookie), Some(bad.clone())),
        )
        .await,
    )
    .await;
    bad["slot_id"] = json!(first.id);
    let agent = tool_result(&app, &key, &session, "jeeta.studio.piece_submit", bad).await;
    assert_eq!(human["code"], "NOT_FOUND");
    assert_eq!(human["code"], agent["structuredContent"]["code"]);
    for (path, name, mut value) in [
        (
            "/api/studio/files".to_owned(),
            "jeeta.studio.file_upload",
            upload,
        ),
        (path, "jeeta.studio.piece_submit", body),
    ] {
        value["extra"] = json!(true);
        let human = json_body(
            send(
                &app,
                panel(Method::POST, &path, Some(&cookie), Some(value.clone())),
            )
            .await,
        )
        .await;
        if name.ends_with("piece_submit") {
            value["slot_id"] = json!(first.id)
        }
        let agent = tool_result(&app, &key, &session, name, value).await;
        assert_eq!(human["code"], "VALIDATION");
        assert_eq!(human["code"], agent["structuredContent"]["code"]);
    }
    let mut r = d.uow.tenant(ws).await.unwrap();
    let usage = r.studio().file_usage().await.unwrap();
    assert_eq!(usage.files.len(), 1);
    assert_eq!(usage.pieces.len(), 1);
    r.commit().await.unwrap();
}

#[tokio::test]
async fn studio_learning_has_result_filter_judgment_and_error_parity() {
    use jt_app::ports::studio::*;
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("learning-twins").await;
    let d = deps(&db);
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let capability = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/capabilities",
                Some(&cookie),
                Some(json!({"kind_key":"meta_ads","name":"Ads","external_id":"act_twins"})),
            ),
        )
        .await,
    )
    .await;
    let mut r = d.uow.tenant(ws).await.unwrap();
    let v = r.strategy().current_approved().await.unwrap().unwrap();
    let h = r.hypotheses().list(v.id).await.unwrap().remove(0);
    let arm = Arm::new(
        ArmId(d.ids.uuid()),
        ws,
        ArmKey {
            hypothesis_id: h.id,
            content_type: "text".into(),
            channel: "meta_ads".into(),
            lane: serde_json::from_value(json!("paid")).unwrap(),
        },
    )
    .unwrap();
    r.studio().insert_arm(arm.clone()).await.unwrap();
    let chain = Chain {
        workspace_id: ws,
        born_version_id: v.id,
        hypothesis_id: h.id,
        arm_id: arm.id,
    };
    let b = AdSetBinding {
        id: AdSetBindingId(d.ids.uuid()),
        chain: chain.clone(),
        capability_id: serde_json::from_value(capability["capability"]["id"].clone()).unwrap(),
        account_id: "act_twins".into(),
        adset_id: "external".into(),
        campaign_id: Some("context".into()),
        verified_at: None,
        verification_evidence: None,
    };
    r.studio().bind_adset(b.clone(), "binding").await.unwrap();
    let m = Measurement {
        id: MeasurementId(d.ids.uuid()),
        chain,
        evidence_key: "set-day-r0".into(),
        publication_id: None,
        binding_id: Some(b.id),
        window: MeasurementWindow::Hours24,
        evidence_revision: 0,
        scheduled_at: Some(d.clock.now()),
        account_timezone: Some("Europe/Istanbul".into()),
        minor_unit_exponent: Some(2),
        measured_at: d.clock.now(),
        source: "meta_ads".into(),
        raw_metrics: [
            ("clicks".into(), Some(20)),
            ("impressions".into(), Some(100)),
            ("spend_minor".into(), Some(5)),
        ]
        .into(),
        metric_scope: "adset".into(),
        date: Some(d.clock.now().date()),
        currency: Some("TRY".into()),
        status: MeasurementStatus::Complete,
        failure: None,
        rule_version: "studio-learning-v1".into(),
    };
    r.studio().record_measurement(m.clone()).await.unwrap();
    r.commit().await.unwrap();
    let from = (d.clock.now() - time::Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let until = (d.clock.now() + time::Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let query = json!({"from":from,"until":until,"hypothesis_id":h.id,"lane":"paid"});
    let path = format!(
        "/api/studio/learned?from={from}&until={until}&hypothesis_id={}&lane=paid",
        h.id
    );
    let human = json_body(send(&app, panel(Method::GET, &path, Some(&cookie), None)).await).await;
    let agent = call_tool(&app, &key, &session, "jeeta.studio.learned", query.clone()).await;
    assert_eq!(human, agent);
    assert_eq!(human["arms"][0]["evidence"][0]["id"], json!(m.id));
    assert_eq!(human["lane_performance"][0]["reward"], json!(0.2));
    let body = json!({"hypothesis_id":h.id,"evidence_ids":[m.id],"text":"Test the next angle","request_key":"judgment-twin"});
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/studio/judgments",
                Some(&cookie),
                Some(body.clone()),
            ),
        )
        .await,
    )
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.judgment_record",
        body.clone(),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["chains"][0]["born_version_id"], json!(v.id));
    let human = json_body(send(&app, panel(Method::GET, &path, Some(&cookie), None)).await).await;
    assert_eq!(human["judgments"].as_array().unwrap().len(), 1);
    assert_eq!(
        human,
        call_tool(&app, &key, &session, "jeeta.studio.learned", query).await
    );
    let empty_path = format!("/api/studio/learned?from={from}&until={until}&lane=organic");
    let human =
        json_body(send(&app, panel(Method::GET, &empty_path, Some(&cookie), None)).await).await;
    assert_eq!(human["arms"], json!([]));
    assert_eq!(human["judgments"], json!([]));
    assert_eq!(
        human,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.studio.learned",
            json!({"from":from,"until":until,"lane":"organic"})
        )
        .await
    );
    let mut changed = body;
    changed["text"] = json!("changed");
    let human = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/studio/judgments",
                Some(&cookie),
                Some(changed.clone()),
            ),
        )
        .await,
    )
    .await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.studio.judgment_record",
        changed,
    )
    .await;
    assert_eq!(human["code"], "CONFLICT");
    assert_eq!(human["code"], agent["structuredContent"]["code"]);
}

#[tokio::test]
async fn studio_budget_cap_http_409_mcp_parity() {
    use jt_connector::Credential;
    let ok = |resp: Response| async move {
        let status = resp.status();
        let body = json_body(resp).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    };
    use jt_app::ports::studio::*;
    use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("paid-twins").await;
    let provider = Arc::new(ScriptedConnector::new(Provider::Meta));
    let mut d = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_connector(provider.clone())),
    );
    d.clock = Arc::new(jt_testkit::fakes::FixedClock(d.clock.now()));
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let now = d.clock.now();
    let mut r = d.uow.tenant(ws).await.unwrap();
    let mut v = r.strategy().current_approved().await.unwrap().unwrap();
    let mut hs = r.hypotheses().list(v.id).await.unwrap();
    for h in &mut hs {
        h.cadence.insert(
            jt_strategy::LaneKind::Paid,
            jt_strategy::HypothesisCadence {
                slots_per_week: 7,
                exploration_bps: 0,
                content_types: vec![jt_strategy::ContentTypeShare {
                    key: "text".into(),
                    min_bps: 0,
                    max_bps: 10000,
                }],
            },
        );
    }
    r.strategy()
        .set_status(v.id, jt_strategy::VersionStatus::Archived, now, None)
        .await
        .unwrap();
    v.id = jt_strategy::StrategyVersionId::new_v7();
    v.number += 1;
    v.sections.paid_enabled = true;
    v.sections.budget_frame.lanes.push(jt_strategy::Lane {
        lane: jt_strategy::LaneKind::Paid,
        period: jt_strategy::Period::Monthly,
        cap_minor: 10000,
        currency: "TRY".into(),
    });
    r.strategy().insert(v.clone()).await.unwrap();
    for h in &hs {
        r.hypotheses().upsert(v.id, h.clone()).await.unwrap();
    }
    let mut c = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "meta_ads".into(),
            name: "Ads".into(),
            external_id: Some("act_1".into()),
            connector_public: json!({"access":{"scopes":["ads_read","ads_management"]}}),
            ..Default::default()
        },
        now,
    )
    .unwrap();
    c.status = StoredStatus::Verified;
    c.last_verified_at = Some(now);
    let cred = Credential::OAuth {
        access_token: "test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec!["ads_read".into(), "ads_management".into()],
    };
    let seal = d
        .seal
        .seal(ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    r.capabilities()
        .insert(c.clone(), Some(seal))
        .await
        .unwrap();
    let item = jt_capability::BudgetItem {
        general: false,
        id: jt_capability::BudgetItemId::new_v7(),
        workspace_id: ws,
        name: "paid cap".into(),
        kind: jt_capability::BudgetKind::AdBudget,
        unit: jt_capability::Unit::Currency("TRY".into()),
        cap: 10000,
        unit_cost_minor: Some(1),
        period: jt_capability::Period::Monthly,
        strategy_version_id: Some(v.id.0),
        created_at: now,
        retired_at: None,
    };
    r.budget().insert_item(item.clone()).await.unwrap();
    r.budget().link(c.id, item.id).await.unwrap();
    let arm = Arm::new(
        ArmId::new_v7(),
        ws,
        ArmKey {
            hypothesis_id: hs[0].id,
            content_type: "text".into(),
            channel: "meta_ads".into(),
            lane: jt_strategy::LaneKind::Paid,
        },
    )
    .unwrap();
    r.studio().insert_arm(arm.clone()).await.unwrap();
    r.commit().await.unwrap();
    let script = || {
        provider.push_account_context(Ok(jt_app::ports::connectors::AdAccountContext {
            account_id: "act_1".into(),
            currency: "TRY".into(),
            minor_unit_exponent: 2,
            timezone: "UTC".into(),
        }));
        provider.push_list_adsets(Ok(vec![jt_app::ports::connectors::AdSet {
            id: "set".into(),
            name: "external".into(),
            status: "PAUSED".into(),
            campaign_id: Some("campaign".into()),
            daily_budget_minor: Some(10),
            lifetime_budget_minor: None,
        }]));
    };
    script();
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/studio/adsets?capability_id={}", c.id),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    script();
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.adsets_list",
        json!({"capability_id":c.id}),
    )
    .await;
    assert_eq!(human, agent);
    let bind = json!({"hypothesis_id":hs[0].id,"arm_id":arm.id,"capability_id":c.id,"adset_id":"set","request_key":"bind-twins"});
    script();
    let bound = ok(send(
        &app,
        panel(
            Method::POST,
            "/api/studio/adsets/bind",
            Some(&cookie),
            Some(bind.clone()),
        ),
    )
    .await)
    .await;
    assert_eq!(
        bound,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.studio.adset_bind",
            bind.clone()
        )
        .await
    );
    let input = json!({"binding_id":bound["id"],"daily_budget_minor":10,"currency":"TRY","request_key":"move-twins"});
    script();
    provider.push_set_daily_budget(Ok(()));
    let moved = ok(send(
        &app,
        panel(
            Method::POST,
            "/api/studio/budget-moves",
            Some(&cookie),
            Some(input.clone()),
        ),
    )
    .await)
    .await;
    assert_eq!(moved["outcome"], "succeeded");
    assert_eq!(
        moved,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.studio.budget_move",
            input.clone()
        )
        .await
    );
    let mut over = input.clone();
    over["daily_budget_minor"] = json!(10001);
    over["request_key"] = json!("over-twins");
    let response = send(
        &app,
        panel(
            Method::POST,
            "/api/studio/budget-moves",
            Some(&cookie),
            Some(over.clone()),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let human = json_body(response).await;
    let agent = tool_result(&app, &key, &session, "jeeta.studio.budget_move", over).await;
    assert_eq!(human["code"], "BUDGET_CAP");
    assert_eq!(human, agent["structuredContent"]);
    for (path, name, mut body) in [
        ("/api/studio/adsets/bind", "jeeta.studio.adset_bind", bind),
        (
            "/api/studio/budget-moves",
            "jeeta.studio.budget_move",
            input,
        ),
    ] {
        body["extra"] = json!(true);
        let human = json_body(
            send(
                &app,
                panel(Method::POST, path, Some(&cookie), Some(body.clone())),
            )
            .await,
        )
        .await;
        let agent = tool_result(&app, &key, &session, name, body).await;
        assert_eq!(human["code"], "VALIDATION");
        assert_eq!(human["code"], agent["structuredContent"]["code"]);
    }
}

#[tokio::test]
async fn studio_overview_ledger_and_export_have_json_error_and_archive_parity() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("studio-projection-twins").await;
    let mut d = deps(&db);
    d.clock = Arc::new(jt_testkit::fakes::FixedClock(d.clock.now()));
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    // A real mutation supplies evidence to both projections, including takeover and actor.
    let response = send(
        &app,
        panel(
            Method::POST,
            "/api/studio/brake",
            Some(&cookie),
            Some(json!({"engaged":true,"expected_revision":0})),
        ),
    )
    .await;
    assert!(response.status().is_success());
    let q = json!({"from":"2020-01-01T00:00:00Z","until":"2099-01-01T00:00:00Z","limit":1});
    for action in ["overview", "ledger", "ledger_export"] {
        let export = action == "ledger_export";
        let path = if export {
            "/api/studio/ledger/export".to_owned()
        } else {
            format!(
                "/api/studio/{action}?from=2020-01-01T00:00:00Z&until=2099-01-01T00:00:00Z{}",
                if action == "ledger" { "&limit=1" } else { "" }
            )
        };
        let args = if export {
            json!({"filter":q})
        } else if action == "overview" {
            json!({"from":q["from"],"until":q["until"]})
        } else {
            q.clone()
        };
        let response = send(
            &app,
            panel(
                if export { Method::POST } else { Method::GET },
                &path,
                Some(&cookie),
                export.then(|| args.clone()),
            ),
        )
        .await;
        assert!(response.status().is_success(), "{action}");
        let http = json_body(response).await;
        let mcp = tool_result(
            &app,
            &key,
            &session,
            &format!("jeeta.studio.{action}"),
            args,
        )
        .await["structuredContent"]
            .clone();
        assert_eq!(http, mcp, "{action}");
        if action == "ledger" {
            assert_eq!(http["entries"][0]["entry"]["action"], "studio.brake");
        }
        if export {
            assert!(http["content"].as_str().unwrap().contains("studio.brake"));
        }
        let invalid = if export {
            json!({"filter":{"from":q["until"],"until":q["from"]}})
        } else {
            json!({"from":q["until"],"until":q["from"]})
        };
        let path = if export {
            path
        } else {
            format!("/api/studio/{action}?from=2099-01-01T00:00:00Z&until=2020-01-01T00:00:00Z")
        };
        let http = json_body(
            send(
                &app,
                panel(
                    if export { Method::POST } else { Method::GET },
                    &path,
                    Some(&cookie),
                    export.then(|| invalid.clone()),
                ),
            )
            .await,
        )
        .await;
        let mcp = tool_result(
            &app,
            &key,
            &session,
            &format!("jeeta.studio.{action}"),
            invalid,
        )
        .await["structuredContent"]
            .clone();
        assert_eq!(http, mcp, "invalid {action}");
        assert_eq!(http["code"], "VALIDATION");
    }
    // The knowledge base the approval seeded keeps the frame: archiving it is refused, on the
    // panel as every write of the old strategy page (design 2026-11-19 §4.3.4, D10), and the
    // overview and the ledger answer the same on both surfaces.
    let mut r = d.uow.tenant(ws).await.unwrap();
    let current = r.strategy().lock_execution_frame().await.unwrap().unwrap();
    drop(r);
    let archived = send(
        &app,
        panel(
            Method::POST,
            "/api/strategy/archive",
            Some(&cookie),
            Some(json!({"version_id":current.id,"confirm":true})),
        ),
    )
    .await;
    assert_eq!(archived.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(archived).await["details"]["reason"],
        "use_knowledge_base"
    );
    for action in ["overview", "ledger"] {
        let path =
            format!("/api/studio/{action}?from=2020-01-01T00:00:00Z&until=2099-01-01T00:00:00Z");
        let http =
            json_body(send(&app, panel(Method::GET, &path, Some(&cookie), None)).await).await;
        let mcp = tool_result(
            &app,
            &key,
            &session,
            &format!("jeeta.studio.{action}"),
            json!({"from":q["from"],"until":q["until"]}),
        )
        .await["structuredContent"]
            .clone();
        assert_eq!(http, mcp);
        if action == "overview" {
            assert!(
                http.get("code").is_none(),
                "the frame is still in force: {http}"
            );
        } else {
            assert!(http["entries"].is_array());
        }
    }
}

#[tokio::test]
async fn prospects_answer_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_ws, user) = db.seed_workspace("pool").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    let body = json!({
        "business_name": "Örnek Kafe",
        "entity_kind": "legal_entity",
        "city": "İstanbul",
        "phone": {
            "value": "0500 000 00 00",
            "sources": [{"kind": "url", "url": "https://ornek.example.invalid/iletisim"}],
            "captured_at": "2026-10-20T10:00:00Z",
        },
    });
    let resp = send(
        &app,
        panel(Method::POST, "/api/prospects", Some(&cookie), Some(body)),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let created = json_body(resp).await;
    let id = created["prospect"]["id"].as_str().unwrap().to_owned();

    // Reads answer the same.
    let resp = send(
        &app,
        panel(
            Method::GET,
            &format!("/api/prospects/{id}"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.prospects.get",
        json!({ "prospect_id": id }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(
        human["prospect"]["contact"]["phone"]["value"],
        "+905000000000"
    );

    let resp = send(
        &app,
        panel(Method::GET, "/api/prospects?limit=10", Some(&cookie), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.prospects.list",
        json!({ "limit": 10 }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["items"].as_array().unwrap().len(), 1);
    assert!(human.get("counts").is_none(), "counts only when asked");

    // With counts, both surfaces count every class alike; a prospect nobody gave a purpose is
    // counted without one.
    let resp = send(
        &app,
        panel(
            Method::GET,
            "/api/prospects?limit=10&counts=true",
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.prospects.list",
        json!({ "limit": 10, "counts": true }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["counts"]["total"], 1);
    assert_eq!(
        human["counts"]["city"],
        json!([{ "key": "İstanbul", "count": 1 }])
    );
    assert_eq!(
        human["counts"]["icp_key"],
        json!([{ "key": null, "count": 1 }])
    );
    assert_eq!(
        human["counts"]["status"],
        json!([{ "key": "new", "count": 1 }])
    );

    let check = json!({ "phone": "+90 500 000 00 00" });
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/prospects/check",
            Some(&cookie),
            Some(check.clone()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(&app, &key, &session, "jeeta.prospects.check", check).await;
    assert_eq!(human, agent);
    assert_eq!(
        human,
        json!({"ok": false, "reason": "duplicate", "prospect_id": id, "flags": []})
    );

    let resp = send(
        &app,
        panel(Method::GET, "/api/prospects/settings", Some(&cookie), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.prospects.settings_get",
        json!({}),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["rejected_retention_days"], 30);
    assert_eq!(human["timezone"], "Europe/Istanbul");
}

/// [`approve_inbox_strategy`] with prospecting on: one ICP entry (`local`, segment `all`) and a
/// one-criterion rubric, so the approval plans a standing research task.
async fn approve_prospecting_strategy(app: &Router, cookie: &str) {
    let draft = send(
        app,
        panel(
            Method::POST,
            "/api/strategy/consultation",
            Some(cookie),
            None,
        ),
    )
    .await;
    assert!(draft.status().is_success());
    let prospecting = json!({
        "icp": [{
            "key": "local", "segment_key": "all", "sectors": ["kafe"],
            "areas": [{"city": "İstanbul"}], "signals": [], "exclusions": [], "size_hint": "",
            "daily_cap": 20, "backlog_target": 0,
        }],
        "rubric": {"criteria": [{"key": "fit", "description": "Serves coffee", "weight": 100}], "qualify_at": 60},
    });
    for (key, value) in [
        ("identity", json!({"product":"Service"})),
        (
            "audience",
            json!([{"key":"all","name":"Everyone","description":"Local"}]),
        ),
        (
            "channels",
            json!([{"channel":"any","rationale":"Available"}]),
        ),
        ("cadence", json!({"per_week":3})),
        ("prospecting", prospecting),
    ] {
        let r = send(
            app,
            panel(
                Method::PUT,
                &format!("/api/strategy/draft/sections/{key}"),
                Some(cookie),
                Some(value),
            ),
        )
        .await;
        assert!(r.status().is_success(), "{key}");
    }
    let r = send(app,panel(Method::PUT,"/api/strategy/draft/hypotheses",Some(cookie),Some(json!([{"title":"Contact","segment_key":"all","angle":"Help","channel":"any","metric":"dm","prior_confidence":0.6}])))).await;
    assert!(r.status().is_success());
    let draft = json_body(
        send(
            app,
            panel(
                Method::POST,
                "/api/strategy/draft/submit",
                Some(cookie),
                None,
            ),
        )
        .await,
    )
    .await;
    let r = send(
        app,
        panel(
            Method::POST,
            "/api/strategy/draft/approve",
            Some(cookie),
            Some(json!({"version_id":draft["id"],"submitted_at":draft["submitted_at"]})),
        ),
    )
    .await;
    assert!(r.status().is_success());
}

#[tokio::test]
async fn research_tasks_and_the_playbook_answer_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_ws, user) = db.seed_workspace("research").await;
    let mut deps = deps(&db);
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_prospecting_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    // The approval planned the ICP entry's standing task.
    let resp = send(
        &app,
        panel(Method::GET, "/api/research/tasks", Some(&cookie), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(&app, &key, &session, "jeeta.research.tasks_list", json!({})).await;
    assert_eq!(human, agent);
    assert_eq!(human["items"].as_array().unwrap().len(), 1);
    assert_eq!(human["items"][0]["task"]["kind"]["type"], "standing");
    // What the task found, the same on both: nothing yet.
    assert_eq!(human["items"][0]["found"], 0);
    assert_eq!(human["items"][0]["qualified"], 0);
    assert_eq!(human["items"][0]["found_today"], 0);
    assert_eq!(human["items"][0]["last_found_at"], Value::Null);
    let id = human["items"][0]["task"]["id"].as_str().unwrap().to_owned();

    let resp = send(
        &app,
        panel(
            Method::GET,
            &format!("/api/research/tasks/{id}"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.research.tasks_get",
        json!({ "task_id": id }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["remaining_today"], 20);

    let resp = send(
        &app,
        panel(Method::GET, "/api/prospects/playbook", Some(&cookie), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(&app, &key, &session, "jeeta.prospects.playbook", json!({})).await;
    assert_eq!(human, agent);
    assert_eq!(human["workspace"]["prospecting_on"], true);
    assert_eq!(human["workspace"]["remaining_today"][0]["remaining"], 20);

    // An ad-hoc task created over the panel reads the same over both.
    let body = json!({
        "brief": {"sectors": ["pastane"], "areas": [{"city": "Ankara"}]},
        "target_count": 10,
        "daily_cap": 5,
    });
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/research/tasks",
            Some(&cookie),
            Some(body),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let created = json_body(resp).await;
    let id = created["task"]["id"].as_str().unwrap().to_owned();
    let resp = send(
        &app,
        panel(
            Method::GET,
            &format!("/api/research/tasks/{id}"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.research.tasks_get",
        json!({ "task_id": id }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(
        human["task"]["kind"],
        json!({"type": "ad_hoc", "target_count": 10})
    );
}

#[tokio::test]
async fn promotion_distribution_and_the_recipient_kind_answer_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_ws, user) = db.seed_workspace("distribution").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    let body = json!({
        "business_name": "Örnek Kafe",
        "entity_kind": "legal_entity",
        "city": "İstanbul",
        "phone": {
            "value": "0500 000 00 00",
            "sources": [{"kind": "url", "url": "https://ornek.example.invalid/iletisim"}],
            "captured_at": "2026-10-20T10:00:00Z",
        },
    });
    let resp = send(
        &app,
        panel(Method::POST, "/api/prospects", Some(&cookie), Some(body)),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let id = json_body(resp).await["prospect"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // A person promotes; both surfaces then answer the link the same.
    let promote = json!({ "prospect_ids": [id] });
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/prospects/promote",
            Some(&cookie),
            Some(promote.clone()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let first = json_body(resp).await;
    assert_eq!(first["items"][0]["outcome"], "promoted");
    assert_eq!(first["items"][0]["owner_id"], json!(user));
    let person = first["items"][0]["person_id"].as_str().unwrap().to_owned();
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/prospects/promote",
            Some(&cookie),
            Some(promote.clone()),
        ),
    )
    .await;
    let human = json_body(resp).await;
    let agent = call_tool(&app, &key, &session, "jeeta.prospects.promote", promote).await;
    assert_eq!(human, agent);
    assert_eq!(human["items"][0]["outcome"], "already_promoted");

    for (path, tool) in [
        ("/api/distribution", "jeeta.distribution.get"),
        (
            "/api/distribution/assignments",
            "jeeta.distribution.assignments_list",
        ),
    ] {
        let resp = send(&app, panel(Method::GET, path, Some(&cookie), None)).await;
        assert_eq!(resp.status(), StatusCode::OK, "{path}");
        let human = json_body(resp).await;
        let agent = call_tool(&app, &key, &session, tool, json!({})).await;
        assert_eq!(human, agent, "{path}");
    }
    let resp = send(
        &app,
        panel(Method::GET, "/api/distribution", Some(&cookie), None),
    )
    .await;
    let got = json_body(resp).await;
    assert_eq!(got["mode"], "auto");
    assert_eq!(got["ownerless"]["count"], 0);

    // The recipient kind: set over the panel, the same again over MCP (no change) answers the
    // same person.
    let kind = json!({ "kind": "individual" });
    let resp = send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/people/{person}/kind"),
            Some(&cookie),
            Some(kind),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    assert_eq!(human["recipient_kind"], "individual");
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.people_set_kind",
        json!({ "person_id": person, "kind": "individual" }),
    )
    .await;
    assert_eq!(human, agent);
}

#[tokio::test]
async fn the_pool_report_answers_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_ws, user) = db.seed_workspace("pool-report").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let body = json!({
        "business_name": "Örnek Kafe",
        "entity_kind": "legal_entity",
        "sector": "kafe",
        "city": "İstanbul",
        "phone": {
            "value": "0500 000 00 00",
            "sources": [{"kind": "url", "url": "https://ornek.example.invalid/iletisim"}],
            "captured_at": "2026-10-20T10:00:00Z",
        },
    });
    let resp = send(
        &app,
        panel(Method::POST, "/api/prospects", Some(&cookie), Some(body)),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let id = json_body(resp).await["prospect"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/prospects/promote",
            Some(&cookie),
            Some(json!({ "prospect_ids": [id] })),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);

    // The range is instants around now (the panel computes local-day bounds).
    use time::format_description::well_known::Rfc3339;
    let now = time::OffsetDateTime::now_utc();
    let from = (now - time::Duration::days(1)).format(&Rfc3339).unwrap();
    let to = (now + time::Duration::days(1)).format(&Rfc3339).unwrap();
    let resp = send(
        &app,
        panel(
            Method::GET,
            &format!("/api/prospects/report?from={from}&to={to}&group_by=sector"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let human = json_body(resp).await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.prospects.report",
        json!({ "from": from, "to": to, "group_by": "sector" }),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["groups"][0]["key"], "kafe");
    assert_eq!(human["groups"][0]["created"], 1);
    assert_eq!(human["groups"][0]["promoted"], 1);
}

#[tokio::test]
async fn outreach_answers_the_same_over_the_panel_and_mcp() {
    let db = TestDb::new().await;
    let (_ws, user) = db.seed_workspace("outreach").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;

    // A template saved over the panel reads the same on both surfaces.
    let template = json!({
        "name": "Tanışma",
        "language": "tr",
        "subject": "Merhaba {{company|işletmeniz}}",
        "body": "Tanışmak isteriz: https://acme.example.invalid/katalog",
    });
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/outreach/templates",
            Some(&cookie),
            Some(template),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let saved = json_body(resp).await;
    assert_eq!(saved["template"]["revision"], 1);
    assert_eq!(
        saved["facts"]["links"],
        json!(["https://acme.example.invalid/katalog"])
    );
    let template_id = saved["template"]["id"].clone();
    use time::format_description::well_known::Rfc3339;
    let now = time::OffsetDateTime::now_utc();
    let from = (now - time::Duration::days(1)).format(&Rfc3339).unwrap();
    let to = (now + time::Duration::days(1)).format(&Rfc3339).unwrap();
    for (path, tool, args) in [
        (
            "/api/outreach/templates".to_owned(),
            "jeeta.outreach.templates_list",
            json!({}),
        ),
        (
            "/api/outreach/campaigns".to_owned(),
            "jeeta.outreach.campaigns_list",
            json!({}),
        ),
        (
            "/api/outreach/settings".to_owned(),
            "jeeta.outreach.settings_get",
            json!({}),
        ),
        (
            format!("/api/outreach/report?from={from}&to={to}&group_by=step"),
            "jeeta.outreach.report",
            json!({ "from": from, "to": to, "group_by": "step" }),
        ),
    ] {
        let resp = send(&app, panel(Method::GET, &path, Some(&cookie), None)).await;
        assert_eq!(resp.status(), StatusCode::OK, "{path}");
        let human = json_body(resp).await;
        let agent = call_tool(&app, &key, &session, tool, args).await;
        assert_eq!(human, agent, "{path}");
    }
    // The switch is off here: the settings say so on both surfaces.
    let settings = call_tool(
        &app,
        &key,
        &session,
        "jeeta.outreach.settings_get",
        json!({}),
    )
    .await;
    assert_eq!(settings["platform_enabled"], false);
    assert_eq!(settings["b2b_channels_in_force"], json!([]));

    // A campaign on a mailbox the workspace does not have is refused alike.
    let definition = json!({
        "sender_name": "Acme Satış",
        "steps": [{ "template_id": template_id, "delay_days": 0 }],
        "audience": { "people": {} },
        "schedule": { "window": { "tz": "Europe/Istanbul", "from": 9, "to": 18, "days": [1, 2, 3, 4, 5] } },
        "throttle": { "per_hour": 20, "per_day": 100 },
    });
    let campaign = json!({
        "name": "Ekim tanışma",
        "mailbox_id": jt_capability::CapabilityId::new_v7(),
        "definition": definition,
    });
    let resp = send(
        &app,
        panel(
            Method::POST,
            "/api/outreach/campaigns",
            Some(&cookie),
            Some(campaign.clone()),
        ),
    )
    .await;
    assert!(resp.status().is_client_error(), "{}", resp.status());
    let human = json_body(resp).await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.outreach.campaigns_save",
        campaign,
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);

    // Stopping an enrollment that is not the workspace's is refused alike.
    // Any id the workspace has no enrollment under.
    let enrollment = jt_inbox::PersonId::new_v7();
    let resp = send(
        &app,
        panel(
            Method::POST,
            &format!("/api/outreach/enrollments/{enrollment}/stop"),
            Some(&cookie),
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let human = json_body(resp).await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.outreach.enrollments_stop",
        json!({ "enrollment_id": enrollment }),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);
}

/// An owed public item `external_id` of `conversation` (of `kind`), with
/// its inbound message, written straight to the repos at `now`.
async fn public_item(
    deps: &Deps,
    conversation: &jt_inbox::Conversation,
    kind: jt_inbox::PublicKind,
    external_id: &str,
    now: time::OffsetDateTime,
) -> jt_inbox::PublicItemId {
    use jt_inbox::*;
    let message = Message {
        id: MessageId::new_v7(),
        workspace_id: conversation.workspace_id,
        conversation_id: conversation.id,
        direction: Direction::Inbound,
        author: Author::Customer,
        body: "Fiyatı nedir?".into(),
        external_id: Some(external_id.into()),
        status: MsgStatus::Received,
        cost_minor: None,
        at: now,
    };
    let item = PublicItem {
        id: PublicItemId::new_v7(),
        workspace_id: conversation.workspace_id,
        capability_id: conversation.capability_id,
        conversation_id: conversation.id,
        message_id: message.id,
        subject_id: None,
        kind,
        external_id: external_id.into(),
        parent_external_id: None,
        root_external_id: external_id.into(),
        created_at: now,
        taken_at: None,
        deadline: None,
        private_reply_until: None,
        live: false,
        answer: AnswerState::Awaiting,
        moderation: Moderation::Visible,
        private_reply_message_id: None,
        agent_answers: 0,
        checked_at: None,
        updated_at: now,
    };
    let mut r = deps.uow.tenant(conversation.workspace_id).await.unwrap();
    r.people().set_write_time(now).await.unwrap();
    r.messages().insert_if_new(message).await.unwrap();
    assert!(r.public_items().insert(item.clone()).await.unwrap());
    r.commit().await.unwrap();
    item.id
}

/// A verified capability of `kind` on `account` reached with `credential` and connector facts
/// `public`, written straight to the repos (`policy` its policy), and a person's conversation on
/// it.
#[allow(clippy::too_many_arguments)]
async fn public_surface(
    deps: &Deps,
    ws: jt_tenancy::WorkspaceId,
    kind: &str,
    account: &str,
    public: Value,
    credential: jt_connector::Credential,
    policy: jt_capability::Policy,
    now: time::OffsetDateTime,
) -> jt_inbox::Conversation {
    use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
    use jt_inbox::*;
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: kind.into(),
            name: format!("{kind} parity"),
            external_id: Some(account.into()),
            connector_public: public,
            ..NewCapability::default()
        },
        now,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(now);
    cap.policy = policy;
    let sealed = deps
        .seal
        .seal(ws, &serde_json::to_vec(&credential).unwrap())
        .unwrap();
    let person = Person {
        id: PersonId::new_v7(),
        workspace_id: ws,
        display_name: "Commenter".into(),
        company: String::new(),
        recipient_kind: jt_inbox::RecipientKind::default(),
        first_touch: FirstTouch {
            source: Source::Import,
            capability_id: None,
            at: now,
        },
        merged_into: None,
        erased_at: None,
        created_at: now,
        updated_at: now,
    };
    let conversation = Conversation {
        id: ConversationId::new_v7(),
        workspace_id: ws,
        person_id: person.id,
        capability_id: cap.id,
        kind_key: kind.into(),
        state: ConvState::Ours,
        executor: Executor::Agent,
        executor_generation: 0,
        last_inbound_at: Some(now),
        last_outbound_at: None,
        created_at: now,
        updated_at: now,
    };
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.people().set_write_time(now).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.people().insert(person).await.unwrap();
    let conversation = r
        .conversations()
        .upsert_on_inbound(conversation)
        .await
        .unwrap();
    r.commit().await.unwrap();
    conversation
}

/// The five `inbox.public` rows of comments (F7) over the panel and
/// MCP: hide and mark handled, each on a like item of its own, answer alike; an unknown
/// item is refused alike; deleting is refused to the agent (`agent_cannot_delete`) and done by
/// the human with `confirm: true`; approving is refused to the agent (`human_required`) and done
/// by the human; discarding a held draft answers alike, by the agent that drafted it and by the
/// human. Hide, mark handled and delete run before any strategy is approved.
#[tokio::test]
async fn inbox_public_rows_have_http_mcp_parity() {
    use jt_app::ports::connectors::SendReceipt;
    use jt_testkit::fakes::ScriptedPublic;
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
    async fn refused(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert!(status.is_client_error(), "{status}: {body}");
        body
    }
    /// What two like items' moderation answers share: the outcome and the item's states.
    fn shape(out: &Value) -> Value {
        json!({
            "outcome": out["outcome"],
            "moderation": out["item"]["moderation"],
            "answer": out["item"]["answer"]["state"],
            "kind": out["item"]["kind"],
        })
    }
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("public-parity").await;
    let meta = Arc::new(ScriptedPublic::new(Provider::Meta));
    let mut deps = deps_with(
        &db,
        Arc::new(ScriptedRegistry::new().with_public(meta.clone())),
    );
    let mut apps = FakeAppConfig::with_all_apps();
    apps.meta.as_mut().unwrap().comment_scopes = true;
    deps.apps = Arc::new(apps);
    deps.clock = Arc::new(jt_testkit::fakes::FixedClock(deps.clock.now()));
    let now = deps.clock.now();
    let app = app(&db, &deps);
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let scopes = [
        "instagram_basic",
        "instagram_manage_comments",
        "instagram_manage_messages",
    ];
    // Every agent reply on the Instagram account waits for a human.
    let held = jt_capability::Policy {
        requires_human_approval: true,
        ..jt_capability::Policy::default()
    };
    let ig = public_surface(
        &deps,
        ws,
        "instagram",
        "17841400000000001",
        json!({"provider": "meta", "access": {"kind": "oauth", "app": "meta", "scopes": scopes}}),
        jt_connector::Credential::OAuth {
            access_token: "test-token".into(),
            refresh_token: None,
            expires_at: None,
            scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
        },
        held,
        now,
    )
    .await;
    let comment = jt_inbox::PublicKind::Comment;
    let mut items = Vec::new();
    for n in 0..9 {
        items.push(public_item(&deps, &ig, comment, &format!("c-{n}"), now).await);
    }

    // Hide.
    meta.push_moderate(Ok(()));
    meta.push_moderate(Ok(()));
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/items/{}/hide", items[0]),
            Some(&cookie),
            Some(json!({"hidden": true})),
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.public_hide",
        json!({"item_id": items[1], "hidden": true}),
    )
    .await;
    assert_eq!(shape(&human), shape(&agent));
    assert_eq!(human["outcome"], "applied");
    assert_eq!(human["item"]["moderation"], "hidden");
    // An unknown item, alike.
    let unknown = jt_inbox::PublicItemId::new_v7();
    let human = refused(
        send(
            &app,
            panel(
                Method::POST,
                &format!("/api/inbox/items/{unknown}/hide"),
                Some(&cookie),
                Some(json!({"hidden": true})),
            ),
        )
        .await,
    )
    .await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.public_hide",
        json!({"item_id": unknown, "hidden": true}),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);
    assert_eq!(human["code"], "NOT_FOUND");

    // Mark handled.
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            "/api/inbox/items/handled",
            Some(&cookie),
            Some(json!({"item_ids": [items[2]], "reason": "spam"})),
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.public_mark_handled",
        json!({"item_ids": [items[3]], "reason": "spam"}),
    )
    .await;
    assert_eq!(human["items"][0]["answer"]["state"], "handled");
    assert_eq!(
        human["items"][0]["answer"]["reason"],
        agent["items"][0]["answer"]["reason"]
    );
    assert_eq!(
        human["items"][0]["answer"]["state"],
        agent["items"][0]["answer"]["state"]
    );

    // Delete: never the agent; the human with confirm: true.
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.public_delete",
        json!({"item_id": items[4], "confirm": true}),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(
        agent["structuredContent"]["details"]["reason"],
        "agent_cannot_delete"
    );
    meta.push_moderate(Ok(()));
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/items/{}/delete", items[4]),
            Some(&cookie),
            Some(json!({"confirm": true})),
        ),
    )
    .await)
    .await;
    assert_eq!(human["item"]["moderation"], "deleted");

    // Held drafts of the agent (a reply still needs the strategy): approving is a human's,
    // discarding the drafter's or a human's.
    approve_inbox_strategy(&app, &cookie).await;
    let mut drafts = Vec::new();
    for item in &items[5..8] {
        let out = call_tool(
            &app,
            &key,
            &session,
            "jeeta.inbox.reply",
            json!({"conversation_id": ig.id, "text": "Merhaba", "intent": "reply",
                "item_id": item}),
        )
        .await;
        assert_eq!(out["state"], "held");
        let message: jt_inbox::MessageId =
            serde_json::from_value(out["message_id"].clone()).unwrap();
        let mut r = deps.uow.tenant(ws).await.unwrap();
        drafts.push(r.outbox().for_message(message).await.unwrap().unwrap().id);
    }
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.public_approve",
        json!({"outbox_id": drafts[0]}),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(
        agent["structuredContent"]["details"]["reason"],
        "human_required"
    );
    meta.push_reply_public(Ok(SendReceipt {
        provider_id: "reply-1".into(),
        cost_minor: None,
    }));
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/replies/{}/approve", drafts[0]),
            Some(&cookie),
            Some(json!({})),
        ),
    )
    .await)
    .await;
    assert_eq!(human["state"], "sent");
    let human = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/inbox/replies/{}/discard", drafts[1]),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.public_discard",
        json!({"outbox_id": drafts[2]}),
    )
    .await;
    assert_eq!(human["state"], agent["state"]);
    assert_eq!(human["state"], "refused");
    // Gone from the queue: approving or discarding again is refused alike.
    let human = refused(
        send(
            &app,
            panel(
                Method::POST,
                &format!("/api/inbox/replies/{}/discard", drafts[1]),
                Some(&cookie),
                None,
            ),
        )
        .await,
    )
    .await;
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.public_discard",
        json!({"outbox_id": drafts[2]}),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(human, agent["structuredContent"]);
    assert_eq!(human["details"]["reason"], "reply_not_held");
}

/// Spec 2026-11-10-module-capability-gating-design.md: with the database's gate as `jeeta serve`
/// wires it, a module without its connected capability refuses the same way over the panel and
/// MCP, a legal duty stays open, and connecting a channel opens the module on both.
#[tokio::test]
async fn a_locked_module_refuses_over_both_transports_and_opens_when_connected() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("locked-inbox").await;
    let deps = deps(&db);
    let app = app_with_gate(&deps, Arc::new(PgStrategyGate::new(db.pool.clone())));
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let list = || {
        panel(
            Method::GET,
            "/api/inbox/conversations?queue=ours",
            Some(&cookie),
            None,
        )
    };

    let resp = send(&app, list()).await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let human = json_body(resp).await;
    assert_eq!(human["code"], "CAPABILITY_REQUIRED");
    assert_eq!(
        human["details"],
        json!({"module": "inbox", "missing": ["messaging"]})
    );
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.inbox.conversations_list",
        json!({"queue": "ours"}),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(agent["structuredContent"]["code"], human["code"]);
    assert_eq!(agent["structuredContent"]["details"], human["details"]);

    // The module list says why, and strategy never waits for a capability.
    let resp = send(
        &app,
        panel(Method::GET, "/api/workspace/modules", Some(&cookie), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let modules = json_body(resp).await;
    assert_eq!(
        modules["availability"]["inbox"],
        json!({"ready": false, "missing": ["messaging"]})
    );
    assert_eq!(
        modules["availability"]["strategy"],
        json!({"ready": true, "missing": []})
    );

    // A legal duty is never locked: erasing a person the workspace does not hold is a plain 404,
    // not the capability lock.
    let resp = send(
        &app,
        panel(
            Method::POST,
            &format!(
                "/api/inbox/people/{}/erase",
                jt_capability::CapabilityId::new_v7()
            ),
            Some(&cookie),
            Some(json!({"confirm": true})),
        ),
    )
    .await;
    assert_ne!(json_body(resp).await["code"], "CAPABILITY_REQUIRED");

    // A connected (verified) mailbox opens the inbox on both transports.
    let mut mailbox = jt_capability::Capability::new(
        jt_capability::CapabilityId::new_v7(),
        ws,
        jt_capability::NewCapability {
            kind_key: "mailbox".into(),
            name: "Satış".into(),
            ..Default::default()
        },
        deps.clock.now(),
    )
    .unwrap();
    mailbox.status = jt_capability::StoredStatus::Verified;
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.capabilities().insert(mailbox, None).await.unwrap();
    r.commit().await.unwrap();
    assert_eq!(send(&app, list()).await.status(), StatusCode::OK);
    call_tool(
        &app,
        &key,
        &session,
        "jeeta.inbox.conversations_list",
        json!({"queue": "ours"}),
    )
    .await;
}

/// Design 2026-11-10-uc-modul-ve-panel-iskeleti-design.md S25: with the database's gate as
/// `jeeta serve` wires it, a module that is not installed refuses its use cases the same way
/// over the panel and MCP, the reads that belong to no single module stay open, and installing
/// the module opens it on both; removing it closes it again and keeps its records.
#[tokio::test]
async fn a_removed_module_refuses_over_both_transports_and_opens_when_installed() {
    let db = TestDb::new().await;
    let (_, user) = db.seed_new_workspace("removed-materials").await;
    let deps = deps(&db);
    let app = app_with_gate(&deps, Arc::new(PgStrategyGate::new(db.pool.clone())));
    let cookie = sign_in(&app, user).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let list = || panel(Method::GET, "/api/studio/materials", Some(&cookie), None);
    let refused = json!({"module": "materials"});

    // A new workspace has the strategy and nothing else.
    let resp = send(&app, list()).await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let human = json_body(resp).await;
    assert_eq!(human["code"], "MODULE_NOT_INSTALLED");
    assert_eq!(human["details"], refused);
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.studio.materials_list",
        json!({}),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(agent["structuredContent"]["code"], human["code"]);
    assert_eq!(agent["structuredContent"]["details"], human["details"]);

    // Installing it opens it on both transports.
    let module = |method: Method| {
        panel(
            method,
            "/api/workspace/modules/materials",
            Some(&cookie),
            Some(json!({})),
        )
    };
    assert_eq!(
        send(&app, module(Method::PUT)).await.status(),
        StatusCode::OK
    );
    let resp = send(&app, list()).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(json_body(resp).await, json!([]));
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.studio.materials_list",
        json!({}),
    )
    .await;
    assert_ne!(agent["isError"], json!(true));

    // A module that needs the library brings it and keeps it.
    let social = |method: Method| {
        panel(
            method,
            "/api/workspace/modules/social",
            Some(&cookie),
            Some(json!({})),
        )
    };
    assert_eq!(
        send(&app, social(Method::PUT)).await.status(),
        StatusCode::OK
    );
    let resp = send(&app, module(Method::DELETE)).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json_body(resp).await["details"]["field"], "module");
    assert_eq!(send(&app, list()).await.status(), StatusCode::OK);
    assert_eq!(
        send(&app, social(Method::DELETE)).await.status(),
        StatusCode::OK
    );

    // Removing it closes it again, on both.
    assert_eq!(
        send(&app, module(Method::DELETE)).await.status(),
        StatusCode::OK
    );
    let resp = send(&app, list()).await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(resp).await["details"], refused);
    let agent = tool_result(
        &app,
        &key,
        &session,
        "jeeta.studio.materials_list",
        json!({}),
    )
    .await;
    assert_eq!(agent["isError"], json!(true));
    assert_eq!(agent["structuredContent"]["code"], "MODULE_NOT_INSTALLED");
}

/// A production area on both transports (design 2026-11-10 §6): a person opens it on the panel,
/// both sides list it the same, working it is the agent's (the panel answers `FORBIDDEN` where the
/// tool works), a refused delivery and an accepted one read the same from either side, and
/// "Olmamış" is a person's on the panel alone.
#[tokio::test]
async fn a_production_area_is_opened_by_a_person_and_worked_by_an_agent_on_both_transports() {
    async fn ok(response: Response) -> Value {
        let status = response.status();
        let body = json_body(response).await;
        assert!(status.is_success(), "{status}: {body}");
        body
    }
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("content-twins").await;
    let mut d = deps(&db);
    d.files = Arc::new(jt_testkit::fakes::files::MemoryFiles::default());
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    // The workspace has one confirmed olay, "Atölye": a text may not speak of it beside a visual
    // that does not come from it.
    let mut r = d.uow.tenant(ws).await.unwrap();
    let version = r.strategy().current_approved().await.unwrap().unwrap();
    let hypothesis = r.hypotheses().list(version.id).await.unwrap().remove(0).id;
    r.studio_materials()
        .insert_olay(jt_testkit::studio_contract::confirmed_olay(ws))
        .await
        .unwrap();
    r.commit().await.unwrap();

    // A person opens the area with one sentence; it is queued and starts now.
    let area = ok(send(
        &app,
        panel(
            Method::POST,
            "/api/studio/projects",
            Some(&cookie),
            Some(json!({"request_key":"twins-area","brief":"Announce the new season"})),
        ),
    )
    .await)
    .await;
    let id = area["id"].as_str().unwrap().to_owned();
    assert_eq!(area["title"], "Announce the new season");
    assert_eq!(area["opened_by"], json!({"kind":"human"}));
    assert_eq!(area["state"]["state"], "queued");
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            "/api/studio/projects?scope=open",
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.project_list",
        json!({"scope":"open"}),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["projects"][0]["id"], json!(id));

    // Check-in offers it to the agent; the person's own list does not carry an agent's work.
    let checkin = call_tool(&app, &key, &session, "jeeta.work.checkin", json!({})).await;
    let item = checkin["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "content_area")
        .unwrap_or_else(|| panic!("{checkin}"));
    assert_eq!(item["project_id"], json!(id));
    assert!(
        item["hint"]
            .as_str()
            .unwrap()
            .contains("jeeta.content.area_deliver")
    );
    let own = ok(send(
        &app,
        panel(Method::GET, "/api/work/pending", Some(&cookie), None),
    )
    .await)
    .await;
    assert!(
        !own["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "content_area")
    );

    // Working the area is the agent's: the panel refuses a person what the tool does.
    let claim_body = json!({"expected_revision":item["expected_revision"]});
    let refused = send(
        &app,
        panel(
            Method::POST,
            &format!("/api/content/areas/{id}/claim"),
            Some(&cookie),
            Some(claim_body.clone()),
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(refused).await["code"], "FORBIDDEN");
    let mut with_id = claim_body;
    with_id["project_id"] = json!(id);
    let claim = call_tool(
        &app,
        &key,
        &session,
        "jeeta.content.area_claim",
        with_id.clone(),
    )
    .await;
    let token = claim["claim_token"].as_str().unwrap().to_owned();
    assert_eq!(claim["project"]["state"]["state"], "working");
    // The token is the claim's answer alone: no later reading of the area shows it.
    let shown = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/studio/projects/{id}"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    assert!(!shown.to_string().contains(&token));
    let again = tool_result(&app, &key, &session, "jeeta.content.area_claim", with_id).await;
    assert_eq!(again["isError"], json!(true));
    assert_eq!(again["structuredContent"]["code"], "CONFLICT");
    let progress = call_tool(
        &app,
        &key,
        &session,
        "jeeta.content.area_progress",
        json!({"project_id":id,"claim_token":token,"step":9,"note":"Making the visual"}),
    )
    .await;
    assert_eq!(progress["project"]["state"]["step"], 9);

    // The agent makes a visual, adds it to the area and delivers. A text naming the olay the
    // visual does not come from is held with the reason, and nothing is stored.
    let file = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.file_upload",
        json!({"request_key":"twins-visual","filename":"visual.png","mime":"image/png",
               "content":{"kind":"bytes_base64","data":"iVBORw0KGgp2aXN1YWw="}}),
    )
    .await;
    let material = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.material_add",
        json!({"request_key":"twins-material","file_id":file["id"],"genel":true,
               "origin":{"kind":"ai_generated","generator":"parity-agent"},
               "quality":"publishable","depicts":[],"share":"shareable"}),
    )
    .await;
    let material_id = material["material"]["id"].clone();
    let attached = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.project_materials",
        json!({"project_id":id,"expected_revision":progress["project"]["revision"],
               "add":[material_id]}),
    )
    .await;
    assert_eq!(attached["sources"][0]["material_id"], material_id);
    let version = |text: &str| {
        json!({"format":"feed_post","text":text,"material_ids":[material_id],
               "hypothesis_id":hypothesis})
    };
    let held = tool_result(
        &app,
        &key,
        &session,
        "jeeta.content.area_deliver",
        json!({"project_id":id,"claim_token":token,"request_key":"twins-held",
               "summary":"One post","versions":[version("Atölye günümüzden bir kare")]}),
    )
    .await;
    assert_eq!(held["isError"], json!(true), "{held}");
    assert_eq!(held["structuredContent"]["code"], "CONFLICT");
    assert_eq!(
        held["structuredContent"]["details"]["reason"],
        "package_refused"
    );
    assert_eq!(
        held["structuredContent"]["details"]["versions"][0]["index"],
        0
    );
    assert_eq!(
        held["structuredContent"]["details"]["versions"][0]["findings"][0]["code"],
        "names_other_olay"
    );
    let unchanged = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.project_get",
        json!({"project_id":id}),
    )
    .await;
    assert_eq!(unchanged["project"]["packages"], json!([]));
    assert_eq!(unchanged["project"]["refused"], 1);
    let delivered = call_tool(
        &app,
        &key,
        &session,
        "jeeta.content.area_deliver",
        json!({"project_id":id,"claim_token":token,"request_key":"twins-delivery",
               "summary":"One post","versions":[version("Yeni sezon başlıyor")]}),
    )
    .await;
    assert_eq!(delivered["project"]["state"]["state"], "done");
    assert_eq!(delivered["project"]["refused"], 0);
    let human = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/studio/projects/{id}"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    let agent = call_tool(
        &app,
        &key,
        &session,
        "jeeta.studio.project_get",
        json!({"project_id":id}),
    )
    .await;
    assert_eq!(human, agent);
    assert_eq!(human["project"], delivered["project"]);
    assert_eq!(
        human["project"]["packages"][0]["versions"][0]["text"],
        "Yeni sezon başlıyor"
    );
    let done = ok(send(
        &app,
        panel(
            Method::GET,
            "/api/studio/projects?scope=done",
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    assert_eq!(done["projects"][0]["id"], json!(id));
    assert_eq!(
        done,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.studio.project_list",
            json!({"scope":"done"}),
        )
        .await
    );

    // "Olmamış" is a person's, on the panel: the area is queued again with the note, and the
    // agent's next check-in carries it. No tool says it.
    let redo = ok(send(
        &app,
        panel(
            Method::POST,
            &format!("/api/content/areas/{id}/redo"),
            Some(&cookie),
            Some(json!({"package_revision":1,"note":"Daha sade olsun"})),
        ),
    )
    .await)
    .await;
    assert_eq!(redo["project"]["state"]["state"], "queued");
    let checkin = call_tool(&app, &key, &session, "jeeta.work.checkin", json!({})).await;
    let item = checkin["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "content_area")
        .unwrap();
    assert_eq!(item["redo_note"], "Daha sade olsun");
    assert!(
        !jt_mcp::registry()
            .iter()
            .any(|t| t.name.ends_with("area_redo"))
    );
    // The studio's twins (design 2026-11-29 §10.1): a production's studio state, the models,
    // and an edit's commands answer the same on both transports, refusals included.
    assert_eq!(item["studio"]["next"]["node"], "idea");
    let state = ok(send(
        &app,
        panel(
            Method::GET,
            &format!("/api/content/areas/{id}/studio/state"),
            Some(&cookie),
            None,
        ),
    )
    .await)
    .await;
    assert_eq!(
        state,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.content.studio_get",
            json!({"project_id":id}),
        )
        .await
    );
    let models = ok(send(
        &app,
        panel(Method::GET, "/api/content/models", Some(&cookie), None),
    )
    .await)
    .await;
    assert_eq!(
        models,
        call_tool(&app, &key, &session, "jeeta.content.models_list", json!({})).await
    );
    assert_eq!(models["kinds"].as_array().unwrap().len(), 7);
    let missing = "0193a7c0-0000-7000-8000-000000000001";
    let command = json!({"expected_revision":1,
        "commands":[{"op":"remove","item":"c1","expect":false}]});
    let refused = send(
        &app,
        panel(
            Method::POST,
            &format!("/api/content/edits/{missing}/commands"),
            Some(&cookie),
            Some(command.clone()),
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    let mut with_id = command;
    with_id["edit_id"] = json!(missing);
    let tool = tool_result(&app, &key, &session, "jeeta.content.edit_command", with_id).await;
    assert_eq!(tool["structuredContent"]["code"], "NOT_FOUND");
}

/// The social module on both transports (design 2026-11-10 §7): the accounts, one account's
/// page and the versions waiting for a time read the same from the panel and from a tool, with
/// the same refusals; a number the platform does not give is `null` on both; and pausing an
/// account is a person's, on the panel alone.
#[tokio::test]
async fn social_accounts_read_the_same_on_both_transports_and_pausing_is_the_panels() {
    use jt_app::ports::posts::{AccountDay, AccountNumbers};
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("social-twins").await;
    let d = deps(&db);
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    let capability = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/capabilities",
                Some(&cookie),
                Some(json!({"kind_key":"x","name":"Atölye X","external_id":"social-twins"})),
            ),
        )
        .await,
    )
    .await;
    let account = capability["capability"]["id"].as_str().unwrap().to_owned();
    // What the platform said today: followers, and nothing else.
    let day = (time::OffsetDateTime::now_utc() + time::Duration::hours(3)).date();
    let mut r = d.uow.tenant(ws).await.unwrap();
    assert!(
        r.studio_posts()
            .insert_account_day(AccountDay {
                workspace_id: ws,
                capability_id: serde_json::from_value(json!(account)).unwrap(),
                day,
                numbers: AccountNumbers {
                    followers: Some(120),
                    ..Default::default()
                },
                raw: [("followers_count".to_owned(), 120)].into(),
                read_at: time::OffsetDateTime::now_utc(),
            })
            .await
            .unwrap()
    );
    r.commit().await.unwrap();
    let iso = |d: time::Date| format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day());
    let (from, until) = (
        iso(day - time::Duration::days(1)),
        iso(day + time::Duration::days(1)),
    );

    // The reads answer the same.
    for (path, tool, args) in [
        (
            "/api/social/accounts".to_owned(),
            "jeeta.social.accounts_list",
            json!({}),
        ),
        (
            format!("/api/social/accounts/{account}?from={from}&until={until}"),
            "jeeta.social.account_get",
            json!({"capability_id":account,"from":from,"until":until}),
        ),
        (
            "/api/social/packages".to_owned(),
            "jeeta.social.versions_waiting",
            json!({}),
        ),
    ] {
        let response = send(&app, panel(Method::GET, &path, Some(&cookie), None)).await;
        let status = response.status();
        let human = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{path}: {human}");
        assert_eq!(
            human,
            call_tool(&app, &key, &session, tool, args).await,
            "{path}"
        );
    }
    let list = call_tool(
        &app,
        &key,
        &session,
        "jeeta.social.accounts_list",
        json!({}),
    )
    .await;
    assert_eq!(list[0]["capability_id"], json!(account));
    assert_eq!(list[0]["kind"], "x");
    assert_eq!(list[0]["paused"], false);
    assert_eq!(
        list[0]["latest"],
        json!({"day":iso(day),"followers":120,"reach":null,"views":null,"engagement":null,
               "profile_visits":null}),
        "a number the platform does not give is null, never zero"
    );
    let detail = call_tool(
        &app,
        &key,
        &session,
        "jeeta.social.account_get",
        json!({"capability_id":account}),
    )
    .await;
    assert_eq!(detail["days"].as_array().unwrap().len(), 1);
    assert_eq!(detail["upcoming"], json!([]));
    assert_eq!(
        detail["totals"],
        json!({"posts":0,"reach":null,"views":null,"engagement":null})
    );

    // The refusals are the same too: a period the wrong way round, an account that is not
    // there, and a version of no area.
    let unknown = "00000000-0000-7000-8000-000000000001";
    for (method, path, body, tool, args, status, code) in [
        (
            Method::GET,
            format!("/api/social/accounts/{account}?from={until}&until={from}"),
            None,
            "jeeta.social.account_get",
            json!({"capability_id":account,"from":until,"until":from}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION",
        ),
        (
            Method::GET,
            format!("/api/social/accounts/{unknown}"),
            None,
            "jeeta.social.account_get",
            json!({"capability_id":unknown}),
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
        ),
        (
            Method::POST,
            "/api/social/versions/schedule".to_owned(),
            Some(
                json!({"project_id":unknown,"version_id":unknown,"capability_id":account,
                        "publish_at":"2030-01-01T10:00:00Z","request_key":"twins-none"}),
            ),
            "jeeta.social.version_schedule",
            json!({"project_id":unknown,"version_id":unknown,"capability_id":account,
                   "publish_at":"2030-01-01T10:00:00Z","request_key":"twins-none"}),
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
        ),
    ] {
        let response = send(&app, panel(method, &path, Some(&cookie), body)).await;
        let got = response.status();
        let human = json_body(response).await;
        assert_eq!(got, status, "{path}: {human}");
        assert_eq!(human["code"], code, "{path}");
        let agent = tool_result(&app, &key, &session, tool, args).await;
        assert_eq!(agent["isError"], json!(true), "{tool}: {agent}");
        assert_eq!(agent["structuredContent"]["code"], code, "{tool}");
        assert_eq!(
            agent["structuredContent"]["details"], human["details"],
            "{tool}"
        );
    }

    // Pausing is a person's, on the panel: no tool does it, and both sides then see the pause.
    assert!(
        !jt_mcp::registry()
            .iter()
            .any(|t| t.name.ends_with("account_pause"))
    );
    let pause = |paused: bool, revision: u64| {
        panel(
            Method::POST,
            &format!("/api/social/accounts/{account}/pause"),
            Some(&cookie),
            Some(json!({"paused":paused,"expected_revision":revision})),
        )
    };
    let response = send(&app, pause(true, 0)).await;
    let status = response.status();
    let settings = json_body(response).await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["paused_capability_ids"], json!([account]));
    assert_eq!(settings["revision"], 1);
    let stale = send(&app, pause(false, 0)).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(stale).await["code"], "CONFLICT");
    let human = json_body(
        send(
            &app,
            panel(Method::GET, "/api/social/accounts", Some(&cookie), None),
        )
        .await,
    )
    .await;
    assert_eq!(human[0]["paused"], true);
    assert_eq!(
        human,
        call_tool(
            &app,
            &key,
            &session,
            "jeeta.social.accounts_list",
            json!({})
        )
        .await
    );
    let resumed = json_body(send(&app, pause(false, 1)).await).await;
    assert_eq!(resumed["paused_capability_ids"], json!([]));
    assert_eq!(resumed["revision"], 2);
}

/// Bütçe and Reklam yönetimi on both transports (design 2026-11-10 §8, §9): spend by module
/// and the campaigns read the same from the panel and from a tool, with the same refusals; an
/// agent proposes through its tool alone; and stopping spending, like opening a campaign, is a
/// person's, on the panel alone.
#[tokio::test]
async fn spend_and_ad_campaigns_read_the_same_on_both_transports_and_decisions_are_the_panels() {
    let db = TestDb::new().await;
    let (_ws, user) = db.seed_workspace("ads-twins").await;
    let d = deps(&db);
    let app = app(&db, &d);
    let cookie = sign_in(&app, user).await;
    approve_inbox_strategy(&app, &cookie).await;
    let key = issue_key(&app, &cookie).await;
    let session = mcp_session(&app, &key).await;
    // A cash item with a spend a person recorded by hand.
    let item = json_body(
        send(
            &app,
            panel(
                Method::POST,
                "/api/budget/items",
                Some(&cookie),
                Some(
                    json!({"name":"Kasa","kind":"cash","unit":{"kind":"currency","value":"TRY"},
                            "cap":100000,"period":"monthly"}),
                ),
            ),
        )
        .await,
    )
    .await;
    let item_id = item["item"]["id"].as_str().unwrap().to_owned();
    assert_eq!(item["item"]["general"], false);
    let spent = send(
        &app,
        panel(
            Method::POST,
            &format!("/api/budget/items/{item_id}/spend"),
            Some(&cookie),
            Some(json!({"amount":250,"reference":"fatura"})),
        ),
    )
    .await;
    assert_eq!(spent.status(), StatusCode::CREATED);

    // The reads answer the same.
    for (path, tool, args) in [
        ("/api/budget/breakdown", "jeeta.budget.breakdown", json!({})),
        ("/api/ads/campaigns", "jeeta.ads.campaigns_list", json!({})),
        (
            "/api/ads/campaigns?scope=closed",
            "jeeta.ads.campaigns_list",
            json!({"scope":"closed"}),
        ),
    ] {
        let response = send(&app, panel(Method::GET, path, Some(&cookie), None)).await;
        let status = response.status();
        let human = json_body(response).await;
        assert_eq!(status, StatusCode::OK, "{path}: {human}");
        assert_eq!(
            human,
            call_tool(&app, &key, &session, tool, args).await,
            "{path}"
        );
    }
    let breakdown = call_tool(&app, &key, &session, "jeeta.budget.breakdown", json!({})).await;
    assert_eq!(
        breakdown["items"],
        json!([{"item_id": item_id, "modules": [], "unattributed_minor": 250}])
    );
    assert_eq!(breakdown["stop"]["all"], false);

    // The refusals are the same: a campaign that is not there, a period the wrong way round.
    let unknown = "00000000-0000-7000-8000-000000000001";
    for (path, tool, args, status, code) in [
        (
            format!("/api/ads/campaigns/{unknown}"),
            "jeeta.ads.campaign_get",
            json!({"campaign_id":unknown}),
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
        ),
        (
            "/api/budget/breakdown?from=2026-02-01T00:00:00Z&until=2026-01-01T00:00:00Z".to_owned(),
            "jeeta.budget.breakdown",
            json!({"from":"2026-02-01T00:00:00Z","until":"2026-01-01T00:00:00Z"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION",
        ),
    ] {
        let response = send(&app, panel(Method::GET, &path, Some(&cookie), None)).await;
        let got = response.status();
        let human = json_body(response).await;
        assert_eq!(got, status, "{path}: {human}");
        assert_eq!(human["code"], code, "{path}");
        let agent = tool_result(&app, &key, &session, tool, args).await;
        assert_eq!(agent["isError"], json!(true), "{tool}: {agent}");
        assert_eq!(agent["structuredContent"]["code"], code, "{tool}");
        assert_eq!(
            agent["structuredContent"]["details"], human["details"],
            "{tool}"
        );
    }

    // Without a general ad budget nothing is opened or proposed, on either side.
    let open = send(
        &app,
        panel(
            Method::POST,
            "/api/ads/campaigns",
            Some(&cookie),
            Some(
                json!({"request_key":"twins-open","goal":"Yeni sezon","budget_minor":1000,
                        "start_at":"2030-01-01T10:00:00Z"}),
            ),
        ),
    )
    .await;
    assert_eq!(open.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(open).await["details"]["reason"],
        "no_general_ad_budget"
    );
    let proposed = tool_result(
        &app,
        &key,
        &session,
        "jeeta.ads.campaign_propose",
        json!({"request_key":"twins-propose","goal":"Yeni sezon","budget_minor":1000,
               "start_at":"2030-01-01T10:00:00Z","reason":"İlgi var"}),
    )
    .await;
    assert_eq!(proposed["isError"], json!(true), "{proposed}");
    assert_eq!(
        proposed["structuredContent"]["details"]["reason"],
        "no_general_ad_budget"
    );

    // A person's decisions have no tool, and an agent's proposal no route.
    for name in [
        "campaign_open",
        "campaign_approve",
        "campaign_decline",
        "campaign_resume",
        "campaign_end",
        "campaign_update",
    ] {
        assert!(
            !jt_mcp::registry()
                .iter()
                .any(|t| t.name == format!("jeeta.ads.{name}")),
            "{name}"
        );
    }
    assert!(!jt_mcp::registry().iter().any(|t| t.name.ends_with(".stop")));
    assert!(
        !jt_panel_http::ROUTES
            .iter()
            .any(|(_, path)| path.ends_with("/propose"))
    );

    // Stopping a module's spending is the panel's; both sides then read it stopped.
    let stop = |scope: Value, stopped: bool, revision: &Value| {
        panel(
            Method::POST,
            "/api/budget/stop",
            Some(&cookie),
            Some(json!({"scope":scope,"stopped":stopped,"expected_revision":revision})),
        )
    };
    let response = send(
        &app,
        stop(
            json!({"module":"inbox"}),
            true,
            &breakdown["stop"]["revision"],
        ),
    )
    .await;
    let status = response.status();
    let state = json_body(response).await;
    assert_eq!(status, StatusCode::OK, "{state}");
    assert_eq!(state["modules"], json!(["inbox"]));
    let stale = send(
        &app,
        stop(json!("all"), true, &breakdown["stop"]["revision"]),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let human = json_body(
        send(
            &app,
            panel(Method::GET, "/api/budget/breakdown", Some(&cookie), None),
        )
        .await,
    )
    .await;
    assert_eq!(human["stop"]["modules"], json!(["inbox"]));
    assert_eq!(
        human,
        call_tool(&app, &key, &session, "jeeta.budget.breakdown", json!({})).await
    );
    let all = json_body(send(&app, stop(json!("all"), true, &state["revision"])).await).await;
    assert_eq!(all["all"], true);
    assert_eq!(all["modules"], json!(["ads", "inbox"]));
}

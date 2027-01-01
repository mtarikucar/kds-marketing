//! The MCP gate end to end: an rmcp client over streamable HTTP against the router on an
//! ephemeral port, backed by a fresh Postgres database. Bearer-key authentication, the
//! connection an `initialize` records, tool listing by permission, workspace isolation, the
//! ledger entry of every call, the strategy gate (behind a stub and the real one, opened by a
//! consultation run over MCP), the workspace-status gate, and the capability, group and budget
//! tools a key sees and runs by its scopes.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use jt_app::catalog::{GateMode, Risk, StatusExemption, UseCase};
use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::gate::{NoStrategyYet, StrategyGate};
use jt_app::ports::LedgerFilter;
use jt_app::std_impls::{RandTokenGen, SystemClock, UuidV7Gen};
use jt_app::usecases::api_keys::{self, CreateKey, KeyOut};
use jt_app::usecases::auth::LoginInput;
use jt_app::usecases::strategy::{self, ApproveInput, NoChannelsYet, NoopArchivedHook};
use jt_app::usecases::team::{self, InviteInput};
use jt_app::usecases::{Deps, agents, platform, sales};
use jt_ledger::{Action, Actor, LedgerEntry};
use jt_mcp::{McpState, ToolFuture, ToolSpec, http_service, registry, risk_tag};
use jt_pg::{PgStrategyGate, PgUnitOfWork};
use jt_tenancy::{SystemRole, UserId, WorkspaceId, WorkspaceStatus};
use jt_testkit::TestDb;
use jt_testkit::fakes::{
    FakeAppConfig, PlainHasher, PlainSecretBox, RecordingTenantHosts, ScriptedRegistry,
};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation,
    ProtocolVersion,
};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::{
    AuthRequiredError, StreamableHttpClientTransportConfig,
};
use rmcp::{
    ClientLifecycleMode, RoleClient, ServiceError, ServiceExt, serve_client_with_lifecycle,
};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use tower::ServiceExt as _;

/// A gated use case that is not in the catalog (it has none yet), exposed as a test-only tool.
static GATED: UseCase = UseCase {
    id: "demo.gated",
    gate: GateMode::Gated,
    mcp_tool: Some("jeeta_demo_gated"),
    panel_route: None,
    panel_only: false,
    mcp_only: true,
    status_exemption: StatusExemption::Never,
    risk: Risk::Read,
};

fn run_gated<'a>(_deps: &'a Deps, _ctx: &'a Ctx, _args: Value) -> ToolFuture<'a> {
    Box::pin(async { Ok(json!({ "ran": true })) })
}

fn gated_spec() -> ToolSpec {
    let whoami = registry()
        .into_iter()
        .find(|t| t.name == "jeeta_agent_whoami")
        .unwrap();
    ToolSpec {
        name: "jeeta_demo_gated",
        use_case: "demo.gated",
        description: "A gated demonstration tool used by the tests. [risk: READ]",
        run: run_gated,
        ..whoami
    }
}

/// A gate under which every workspace has an approved strategy.
struct Approved;

#[async_trait]
impl StrategyGate for Approved {
    async fn has_approved_strategy(&self, _ws: WorkspaceId) -> Result<bool, AppError> {
        Ok(true)
    }
}

/// A fresh database with two seeded, active workspaces.
struct World {
    db: TestDb,
    deps: Deps,
    a: WorkspaceId,
    a_owner: UserId,
    b: WorkspaceId,
    b_owner: UserId,
}

impl World {
    async fn new() -> World {
        let db = TestDb::new().await;
        let deps = Deps {
            uow: Arc::new(PgUnitOfWork::new(db.pool.clone())),
            clock: Arc::new(SystemClock),
            ids: Arc::new(UuidV7Gen),
            tokens: Arc::new(RandTokenGen),
            hasher: Arc::new(PlainHasher),
            seal: Arc::new(PlainSecretBox),
            channels: Arc::new(NoChannelsYet),
            file_maintenance: Arc::new(jt_app::ports::files::NoFileMaintenance),
            media_fetch: Arc::new(jt_app::ports::files::UnavailableMediaFetcher),
            files: Arc::new(jt_app::ports::files::UnavailableFileStore),
            transition_hook: Arc::new(jt_app::ports::studio::NoStrategyTransition),
            archived_hook: Arc::new(NoopArchivedHook),
            hosts: Arc::new(RecordingTenantHosts::new()),
            apps: Arc::new(FakeAppConfig::default()),
            connectors: Arc::new(ScriptedRegistry::new()),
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
            documents: Arc::new(jt_app::ports::documents::UnavailableDocumentReader),
            own_code: Arc::new(jt_app::ports::own_code::NoOwnCode),
            jeeta_tools: Arc::new(jt_app::ports::own_code::NoTools),
        };
        let (a, a_owner) = db.seed_workspace("alpha").await;
        let (b, b_owner) = db.seed_workspace("beta").await;
        World {
            db,
            deps,
            a,
            a_owner,
            b,
            b_owner,
        }
    }

    fn state(&self) -> McpState {
        McpState::new(self.deps.clone(), Arc::new(NoStrategyYet))
    }

    /// The state as the binary builds it: the strategy gate answered from the database.
    fn served_state(&self) -> McpState {
        McpState::new(
            self.deps.clone(),
            Arc::new(PgStrategyGate::new(self.db.pool.clone())),
        )
    }

    /// The owner of `ws` acting in the panel.
    fn owner_ctx(&self, ws: WorkspaceId) -> Ctx {
        let user_id = if ws == self.a {
            self.a_owner
        } else {
            self.b_owner
        };
        Ctx {
            workspace_id: ws,
            actor: Actor::Human { user_id },
            permissions: SystemRole::Owner.permissions(),
            role_key: Some("owner".into()),
            now: OffsetDateTime::now_utc(),
            agent_connection_id: None,
        }
    }

    /// A key of `ws`'s owner with these scopes (none: every permission).
    async fn key(&self, ws: WorkspaceId, scopes: &[&str]) -> KeyOut {
        api_keys::create(
            &self.deps,
            &self.owner_ctx(ws),
            CreateKey {
                name: "Test key".into(),
                scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
            },
        )
        .await
        .unwrap()
    }

    async fn invite(&self, ws: WorkspaceId, email: &str) {
        team::invite(
            &self.deps,
            &self.owner_ctx(ws),
            InviteInput {
                email: email.into(),
                role_key: "rep".into(),
            },
        )
        .await
        .unwrap();
    }

    /// Every ledger entry of `ws` with this action, newest first.
    async fn entries(&self, ws: WorkspaceId, action: &str) -> Vec<LedgerEntry> {
        let mut t = self.deps.uow.tenant(ws).await.unwrap();
        t.ledger()
            .list(LedgerFilter {
                action_prefix: Some(action.into()),
                actor_kind: None,
                agent_connection_id: None,
                limit: 500,
                before_id: None,
            })
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.entry)
            .filter(|e| e.action.as_str() == action)
            .collect()
    }

    async fn set_status(&self, ws: WorkspaceId, status: WorkspaceStatus) {
        let mut p = self.deps.uow.platform().await.unwrap();
        p.workspace_set_status(
            ws,
            status,
            "test status transition",
            &jt_ledger::Actor::System {
                component: "test".into(),
            },
        )
        .await
        .unwrap();
        p.commit().await.unwrap();
    }
}

/// Serves the MCP router on an ephemeral port; returns its `/mcp` URL.
async fn serve(state: McpState) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = http_service(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}/mcp")
}

type Client = RunningService<RoleClient, ClientConfig>;

fn client_config(name: &str) -> ClientConfig {
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new(name, "1.4.2"),
    )
    .with_protocol_version(ProtocolVersion::V_2025_06_18)
}

/// The transport settings for `url` with `key` as the bearer.
fn transport(url: &str, key: &str) -> StreamableHttpClientTransportConfig {
    StreamableHttpClientTransportConfig::with_uri(url).auth_header(key)
}

/// An MCP client named `name` that initialises with `key`.
async fn connect(url: &str, key: &str, name: &str) -> Client {
    client_config(name)
        .serve(StreamableHttpClientTransport::from_config(transport(
            url, key,
        )))
        .await
        .expect("the client initialises")
}

async fn call(client: &Client, tool: &str, args: Value) -> CallToolResult {
    let mut params = CallToolRequestParams::new(tool.to_owned());
    if let Value::Object(map) = args {
        params = params.with_arguments(map);
    }
    client.call_tool(params).await.expect("tools/call answers")
}

/// The structured content of a successful call, checked against its text content.
fn ok(result: &CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "{result:?}");
    structured(result)
}

/// The structured error of a failed call, checked against its text content.
fn err(result: &CallToolResult) -> Value {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    let value = structured(result);
    let keys: BTreeSet<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, BTreeSet::from(["code", "message", "details"]));
    value
}

fn structured(result: &CallToolResult) -> Value {
    let value = result
        .structured_content
        .clone()
        .expect("structured content");
    let text = result.content[0]
        .as_text()
        .expect("text content")
        .text
        .clone();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), value);
    value
}

// ---------------------------------------------------------------------------------------------
// Authentication
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn missing_bearer_is_401_structured() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "acme-agent", "version": "1.0" },
        },
    });
    let revoked = w.key(w.a, &[]).await;
    api_keys::revoke(&w.deps, &w.owner_ctx(w.a), revoked.id)
        .await
        .unwrap();
    let wrong = [
        None,
        Some("Basic dXNlcjpwYXNz".to_owned()),
        Some("Bearer".to_owned()),
        Some("Bearer jt_live_unknown".to_owned()),
        Some(key.plaintext.clone()),
        Some(format!("Bearer {}", revoked.plaintext)),
    ];
    for authorization in wrong {
        let mut req = Request::post("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header(header::HOST, "127.0.0.1");
        if let Some(value) = &authorization {
            req = req.header(header::AUTHORIZATION, value);
        }
        let resp = http_service(w.state())
            .oneshot(req.body(Body::from(initialize.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{authorization:?}");
        assert_eq!(resp.headers()[header::WWW_AUTHENTICATE], "Bearer");
        assert_eq!(
            resp.headers()[header::CONTENT_TYPE],
            "application/json",
            "{authorization:?}"
        );
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({ "code": "UNAUTHENTICATED", "message": "invalid api key", "details": {} })
        );
    }
    // Nothing reached the MCP layer: no connection was recorded.
    let mut t = w.deps.uow.tenant(w.a).await.unwrap();
    assert!(t.agent_connections().list().await.unwrap().is_empty());

    // The scheme is case-insensitive, and a valid key passes on to the MCP service.
    let resp = http_service(w.state())
        .oneshot(
            Request::post("/mcp")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .header(header::HOST, "127.0.0.1")
                .header(header::AUTHORIZATION, format!("bearer {}", key.plaintext))
                .body(Body::from(initialize.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_revoked_key_is_refused_on_its_next_request() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;
    ok(&call(&client, "jeeta_agent_whoami", json!({})).await);

    api_keys::revoke(&w.deps, &w.owner_ctx(w.a), key.id)
        .await
        .unwrap();
    let params = CallToolRequestParams::new("jeeta_agent_whoami");
    let refused = client.call_tool(params).await.unwrap_err();
    let ServiceError::TransportSend(transport) = &refused else {
        panic!("expected a transport error, got {refused:?}");
    };
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(transport.error.as_ref());
    let mut challenge = None;
    while let Some(current) = source {
        if let Some(auth) = current.downcast_ref::<AuthRequiredError>() {
            challenge = Some(auth.www_authenticate_header.clone());
        }
        source = current.source();
    }
    assert_eq!(
        challenge.as_deref(),
        Some("Bearer"),
        "the server asks for authorization again: {refused:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------------------------

const SESSION_HEADER: &str = "mcp-session-id";

/// A raw MCP request to `app` with `key` as the bearer and, optionally, a session id.
async fn raw(
    app: &axum::Router,
    method: Method,
    key: &str,
    session: Option<&str>,
    body: Option<Value>,
) -> axum::response::Response {
    let accept = if method == Method::GET {
        "text/event-stream"
    } else {
        "application/json, text/event-stream"
    };
    let mut req = Request::builder()
        .method(method)
        .uri("/mcp")
        .header(header::HOST, "127.0.0.1")
        .header(header::ACCEPT, accept)
        .header(header::AUTHORIZATION, format!("Bearer {key}"));
    if let Some(session) = session {
        req = req.header(SESSION_HEADER, session);
    }
    let body = match body {
        Some(body) => {
            req = req.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    app.clone().oneshot(req.body(body).unwrap()).await.unwrap()
}

/// The JSON-RPC message with this id in an SSE response body.
async fn sse_message(resp: axum::response::Response, id: i64) -> Value {
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        to_bytes(resp.into_body(), usize::MAX),
    )
    .await
    .expect("the response stream ends")
    .unwrap();
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
        .find(|message| message["id"] == id)
        .expect("the response message")
}

fn initialize_request(id: i64) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "acme-agent", "version": "1.0" },
        },
    })
}

/// Initialises a session on `app` with `key` and completes the handshake; returns the session id.
async fn open_session(app: &axum::Router, key: &str) -> String {
    let resp = raw(app, Method::POST, key, None, Some(initialize_request(1))).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let session = resp.headers()[SESSION_HEADER].to_str().unwrap().to_owned();
    assert!(sse_message(resp, 1).await["result"].is_object());
    let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let resp = raw(app, Method::POST, key, Some(&session), Some(initialized)).await;
    assert!(resp.status().is_success(), "{}", resp.status());
    session
}

async fn assert_unknown_session(resp: axum::response::Response) {
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({ "code": "NOT_FOUND", "message": "unknown session", "details": {} })
    );
}

#[tokio::test]
async fn session_bound_to_other_key_is_unknown() {
    let w = World::new().await;
    let a = w.key(w.a, &[]).await.plaintext;
    let b = w.key(w.b, &[]).await.plaintext;
    let state = w.state();
    let app = http_service(state.clone());

    // Key A initialises and gets a session.
    let session = open_session(&app, &a).await;

    // Key B, valid in its own workspace, cannot reach it in any way.
    let list = |id: i64| json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list" });
    assert_unknown_session(raw(&app, Method::POST, &b, Some(&session), Some(list(2))).await).await;
    assert_unknown_session(raw(&app, Method::GET, &b, Some(&session), None).await).await;
    assert_unknown_session(raw(&app, Method::DELETE, &b, Some(&session), None).await).await;

    // Key A still uses its session.
    let resp = raw(&app, Method::POST, &a, Some(&session), Some(list(3))).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let tools = sse_message(resp, 3).await;
    assert_eq!(
        tools["result"]["tools"].as_array().unwrap().len(),
        registry().len()
    );

    // Only A's client was ever recorded, and only in A's workspace.
    let a_connections = agents::list(&w.deps, &w.owner_ctx(w.a)).await.unwrap();
    assert_eq!(a_connections.len(), 1);
    assert_eq!(a_connections[0].client_name, "acme-agent");
    assert!(
        agents::list(&w.deps, &w.owner_ctx(w.b))
            .await
            .unwrap()
            .is_empty()
    );

    // Once A ends the session its binding is gone too, so it is unknown for everyone, A
    // included, before rmcp is even asked.
    let resp = raw(&app, Method::DELETE, &a, Some(&session), None).await;
    assert!(resp.status().is_success(), "{}", resp.status());
    assert!(state.sessions().is_empty());
    assert_unknown_session(raw(&app, Method::POST, &a, Some(&session), Some(list(4))).await).await;
    assert_unknown_session(raw(&app, Method::POST, &b, Some(&session), Some(list(5))).await).await;
}

#[tokio::test]
async fn evicted_or_unknown_session_id_is_refused() {
    let w = World::new().await;
    let a = w.key(w.a, &[]).await.plaintext;
    let b = w.key(w.b, &[]).await.plaintext;
    // Room for a single binding, so one new session evicts the previous one.
    let state = w.state().with_session_capacity(1);
    let app = http_service(state.clone());
    let list = |id: i64| json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list" });

    // A session id never created here is refused, structured, for any key and any method.
    for key in [&a, &b] {
        let made_up = "0193c7a2-made-up-session";
        assert_unknown_session(raw(&app, Method::POST, key, Some(made_up), Some(list(2))).await)
            .await;
        assert_unknown_session(raw(&app, Method::GET, key, Some(made_up), None).await).await;
        assert_unknown_session(raw(&app, Method::DELETE, key, Some(made_up), None).await).await;
    }

    // A's session works while it is bound.
    let victim = open_session(&app, &a).await;
    let resp = raw(&app, Method::POST, &a, Some(&victim), Some(list(3))).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(sse_message(resp, 3).await["result"]["tools"].is_array());

    // B opens a session of its own, which evicts A's binding (rmcp still holds A's session and
    // its completed stream for replay).
    let attacker = open_session(&app, &b).await;
    assert_eq!(state.sessions().len(), 1);
    assert_eq!(state.sessions().owner(&victim), None);

    // The evicted id is refused for B, whatever it asks: a request, a stream resumption with
    // `Last-Event-ID`, or ending it.
    assert_unknown_session(raw(&app, Method::POST, &b, Some(&victim), Some(list(4))).await).await;
    let resume = Request::get("/mcp")
        .header(header::HOST, "127.0.0.1")
        .header(header::ACCEPT, "text/event-stream")
        .header(header::AUTHORIZATION, format!("Bearer {b}"))
        .header(SESSION_HEADER, &victim)
        .header("last-event-id", "0")
        .body(Body::empty())
        .unwrap();
    assert_unknown_session(app.clone().oneshot(resume).await.unwrap()).await;
    assert_unknown_session(raw(&app, Method::DELETE, &b, Some(&victim), None).await).await;

    // And for A itself: an unbound session is closed to everyone, so A initialises again.
    assert_unknown_session(raw(&app, Method::POST, &a, Some(&victim), Some(list(5))).await).await;
    let again = open_session(&app, &a).await;
    let resp = raw(&app, Method::POST, &a, Some(&again), Some(list(6))).await;
    assert_eq!(resp.status(), StatusCode::OK);

    // B's own session was evicted in turn by A's new one: it too is refused now.
    assert_unknown_session(raw(&app, Method::POST, &b, Some(&attacker), Some(list(7))).await).await;
}

// ---------------------------------------------------------------------------------------------
// Initialize and tools/list
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn initialize_records_agent_connection_with_client_name() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    let listed = agents::list(&w.deps, &w.owner_ctx(w.a)).await.unwrap();
    assert_eq!(listed.len(), 1);
    let connection = &listed[0];
    assert_eq!(connection.api_key_id, key.id);
    assert_eq!(connection.client_name, "acme-agent");
    assert_eq!(connection.client_version, "1.4.2");
    assert_eq!(connection.protocol_version, "2025-06-18");
    assert_eq!(connection.tool_calls, 0);

    let connected = w.entries(w.a, "agent.connected").await;
    assert_eq!(connected.len(), 1);
    assert_eq!(
        connected[0].actor,
        Actor::Agent {
            connection_id: connection.id,
            user_id: w.a_owner,
        }
    );
    assert_eq!(connected[0].payload["client_name"], "acme-agent");

    // The session's calls run through that connection.
    let me = ok(&call(&client, "jeeta_agent_whoami", json!({})).await);
    assert_eq!(
        me["actor"]["connection_id"],
        json!(connection.id.to_string())
    );
    assert_eq!(me["workspace_id"], json!(w.a.to_string()));
    let listed = agents::list(&w.deps, &w.owner_ctx(w.a)).await.unwrap();
    assert_eq!(listed.len(), 1, "no second connection for the same session");
    assert_eq!(listed[0].tool_calls, 1);
}

#[tokio::test]
async fn a_stateless_client_is_registered_on_its_first_call() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = serve_client_with_lifecycle(
        client_config("beta-agent"),
        StreamableHttpClientTransport::from_config(transport(&url, &key.plaintext)),
        ClientLifecycleMode::Discover {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
        },
    )
    .await
    .expect("the client discovers the server");
    assert!(
        agents::list(&w.deps, &w.owner_ctx(w.a))
            .await
            .unwrap()
            .is_empty()
    );

    for _ in 0..2 {
        ok(&call(&client, "jeeta_workspace_info", json!({})).await);
    }
    let listed = agents::list(&w.deps, &w.owner_ctx(w.a)).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].client_name, "beta-agent");
    assert_eq!(listed[0].client_version, "1.4.2");
    assert_eq!(listed[0].protocol_version, "2026-07-28");
    assert_eq!(listed[0].tool_calls, 2);
}

#[tokio::test]
async fn tools_list_hides_tools_the_key_cannot_use() {
    let w = World::new().await;
    let reader = w.key(w.a, &["workspace.read"]).await;
    let full = w.key(w.a, &[]).await;
    let url = serve(w.state().with_test_tool(gated_spec(), &GATED)).await;

    let client = connect(&url, &reader.plaintext, "acme-agent").await;
    let tools = client.list_all_tools().await.unwrap();
    let names: BTreeSet<String> = tools.iter().map(|t| t.name.to_string()).collect();
    let expected: BTreeSet<String> = [
        "jeeta_agent_whoami",
        "jeeta_agent_seat",
        "jeeta_workspace_info",
        "jeeta_modules_guide",
        "jeeta_modules_quality",
        "jeeta_modules_list",
        "jeeta_panel_steps",
        "jeeta_panel_read",
        "jeeta_panel_do",
        "jeeta_team_list",
        "jeeta_roles_list",
        "jeeta_agents_list",
        "jeeta_approvals_ask",
        "jeeta_approvals_list",
        "jeeta_strategy_get",
        "jeeta_strategy_knowledge_get",
        "jeeta_strategy_list_versions",
        "jeeta_strategy_consultation",
        "jeeta_capability_list",
        "jeeta_capability_get",
        "jeeta_capability_verify",
        "jeeta_capability_groups_list",
        "jeeta_budget_items_list",
        "jeeta_budget_spend_record",
        "jeeta_budget_spend_list",
        "jeeta_work_pending",
        "jeeta_work_checkin",
        "jeeta_connector_probe",
        "jeeta_connector_health",
        "jeeta_events_pending",
        "jeeta_events_list",
        "jeeta_demo_gated",
        "jeeta_flow_graph",
        "jeeta_flow_module_context",
        "jeeta_flow_records",
        "jeeta_flow_source_call",
        "jeeta_code_list",
        "jeeta_code_run",
        "jeeta_code_screen",
        "jeeta_workspace_setup",
        "jeeta_showcase_list",
        "jeeta_showcase_get",
        "jeeta_showcase_numbers",
        "jeeta_showcase_reviews",
        "jeeta_showcase_review",
        "jeeta_showcase_check_seller",
        "jeeta_showcase_stop",
        "jeeta_showcase_refund",
        "jeeta_flow_pieces",
        "jeeta_flow_live",
        "jeeta_flow_jobs",
        "jeeta_flow_job_cancel",
        "jeeta_flow_service_provide",
        "jeeta_modules_versions",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(names, expected);

    let client = connect(&url, &full.plaintext, "acme-agent").await;
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), registry().len() + 1);
    for tool in &tools {
        let spec = registry().into_iter().find(|s| s.name == tool.name);
        let risk = spec.map_or(Risk::Read, |s| s.risk);
        let description = tool.description.as_deref().unwrap();
        assert!(description.ends_with(risk_tag(risk)), "{description}");
        assert_eq!(tool.input_schema["type"], "object", "{}", tool.name);
        let annotations = tool.annotations.as_ref().unwrap();
        assert_eq!(annotations.read_only_hint, Some(risk == Risk::Read));
        assert_eq!(
            annotations.destructive_hint,
            Some(risk == Risk::Destructive)
        );
    }

    // A hidden tool is still refused when called by name.
    let client = connect(&url, &reader.plaintext, "acme-agent").await;
    let refused = err(&call(
        &client,
        "jeeta_team_invite",
        json!({ "email": "x@alpha.example", "role_key": "rep" }),
    )
    .await);
    assert_eq!(refused["code"], "FORBIDDEN");
    assert_eq!(refused["details"], json!({ "permission": "team.manage" }));
}

// ---------------------------------------------------------------------------------------------
// tools/call
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn call_team_list_returns_only_own_workspace_members() {
    let w = World::new().await;
    w.invite(w.a, "rep@alpha.example").await;
    w.invite(w.b, "rep@beta.example").await;
    w.invite(w.b, "other@beta.example").await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    let every = ok(&call(&client, "jeeta_modules_quality", json!({})).await);
    assert_eq!(every[0]["answers"].as_object().unwrap().len(), 22);
    let one = json!({"module_id": "strategy"});
    let one = ok(&call(&client, "jeeta_modules_quality", one).await);
    assert_eq!(one[0]["answers"][0]["question"], "scalability");
    let out = ok(&call(&client, "jeeta_team_list", json!({})).await);
    let members = out["members"].as_array().unwrap();
    let emails: BTreeSet<&str> = members
        .iter()
        .map(|m| m["email"].as_str().unwrap())
        .collect();
    let owner_email = format!("owner+{}@test.local", w.a_owner);
    assert_eq!(
        emails,
        BTreeSet::from([owner_email.as_str(), "rep@alpha.example"])
    );
    let b_ids: BTreeSet<String> = team::list(&w.deps, &w.owner_ctx(w.b))
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.membership_id.to_string())
        .collect();
    assert!(
        members
            .iter()
            .all(|m| !b_ids.contains(m["membership_id"].as_str().unwrap()))
    );
}

#[tokio::test]
async fn call_writes_ledger_mcp_tool_call_entry() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;
    let connection = agents::list(&w.deps, &w.owner_ctx(w.a)).await.unwrap()[0].id;

    ok(&call(&client, "jeeta_team_list", json!({})).await);
    let refused = err(&call(
        &client,
        "jeeta_team_invite",
        json!({ "email": "not an email", "role_key": "rep" }),
    )
    .await);
    assert_eq!(refused["code"], "VALIDATION");
    let unknown = err(&call(&client, "jeeta_nothing_here", json!({})).await);
    assert_eq!(unknown["code"], "NOT_FOUND");
    assert_eq!(unknown["details"], json!({ "tool": "jeeta_nothing_here" }));
    let bad_args = err(&call(&client, "jeeta_team_remove", json!({ "membership_id": 7 })).await);
    assert_eq!(bad_args["code"], "VALIDATION");

    let calls = w.entries(w.a, "mcp.tool_call").await;
    assert_eq!(calls.len(), 4);
    for entry in &calls {
        assert_eq!(
            entry.actor,
            Actor::Agent {
                connection_id: connection,
                user_id: w.a_owner,
            }
        );
        assert!(entry.payload["duration_ms"].is_u64(), "{}", entry.payload);
    }
    // Newest first.
    let payload = |i: usize| {
        let mut p = calls[i].payload.clone();
        p.as_object_mut().unwrap().remove("duration_ms");
        p
    };
    assert_eq!(
        payload(3),
        json!({ "tool": "jeeta_team_list", "owner_module": "jeeta", "risk": "read", "ok": true })
    );
    assert_eq!(
        payload(2),
        json!({
            "tool": "jeeta_team_invite",
            "owner_module": "jeeta",
            "risk": "write",
            "ok": false,
            "error_code": "VALIDATION",
        })
    );
    assert_eq!(
        payload(1),
        json!({
            "tool": "jeeta_nothing_here",
            "risk": null,
            "ok": false,
            "error_code": "NOT_FOUND",
        })
    );
    assert_eq!(payload(0)["error_code"], "VALIDATION");
    assert!(w.entries(w.b, "mcp.tool_call").await.is_empty());

    let listed = agents::list(&w.deps, &w.owner_ctx(w.a)).await.unwrap();
    assert_eq!(listed[0].tool_calls, 4);
}

#[tokio::test]
async fn a_call_is_ledgered_and_counted_under_the_module_whose_work_it_is() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    ok(&call(&client, "jeeta_inbox_people_search", json!({ "q": "x" })).await);
    // Not in the workspace: refused, and still the sales module's.
    err(&call(&client, "jeeta_sales_order_get", json!({ "id": "x" })).await);
    // A step through the panel's tools is the step's module's work, not the panel's.
    call(
        &client,
        "jeeta_panel_read",
        json!({ "step": "ads.no_such_step" }),
    )
    .await;
    call(
        &client,
        "jeeta_panel_do",
        json!({ "step": "studio.material_permission" }),
    )
    .await;

    let calls = w.entries(w.a, "mcp.tool_call").await;
    let owners: Vec<_> = calls
        .iter()
        .rev()
        .map(|e| e.payload["owner_module"].as_str().unwrap())
        .collect();
    assert_eq!(owners, ["inbox", "sales", "jeeta", "materials"]);
    let counted = w.deps.ops_signals.read().modules;
    assert_eq!((counted["inbox"].total, counted["inbox"].refused), (1, 0));
    assert_eq!((counted["sales"].total, counted["sales"].refused), (1, 1));
    assert_eq!(counted["sales"].broken, 0);
}

#[tokio::test]
async fn call_of_gated_tool_returns_strategy_required() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state().with_test_tool(gated_spec(), &GATED)).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    let refused = err(&call(&client, "jeeta_demo_gated", json!({})).await);
    assert_eq!(refused["code"], "STRATEGY_REQUIRED");
    assert_eq!(refused["details"], json!({}));
    let calls = w.entries(w.a, "mcp.tool_call").await;
    assert_eq!(calls[0].payload["error_code"], "STRATEGY_REQUIRED");

    // With an approved strategy the same tool runs.
    let approved =
        McpState::new(w.deps.clone(), Arc::new(Approved)).with_test_tool(gated_spec(), &GATED);
    let url = serve(approved).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;
    assert_eq!(
        ok(&call(&client, "jeeta_demo_gated", json!({})).await),
        json!({ "ran": true })
    );
}

#[tokio::test]
async fn call_on_pending_payment_workspace_returns_workspace_inactive() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    w.set_status(w.a, WorkspaceStatus::PendingPayment).await;
    let approved =
        McpState::new(w.deps.clone(), Arc::new(Approved)).with_test_tool(gated_spec(), &GATED);
    let url = serve(approved).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    let refused = err(&call(&client, "jeeta_demo_gated", json!({})).await);
    assert_eq!(refused["code"], "WORKSPACE_INACTIVE");
    assert_eq!(refused["details"], json!({ "status": "pending_payment" }));

    // Status-exempt tools keep working while the workspace awaits payment, the strategy and the
    // pending work among them; every other tool, exempt from the strategy gate or not, meets
    // the status check.
    let info = ok(&call(&client, "jeeta_workspace_info", json!({})).await);
    assert_eq!(info["status"], "pending_payment");
    for tool in [
        "jeeta_strategy_get",
        "jeeta_work_pending",
        "jeeta_work_checkin",
    ] {
        ok(&call(&client, tool, json!({})).await);
    }
    for tool in [
        "jeeta_team_list",
        "jeeta_api_keys_list",
        "jeeta_ledger_list",
        "jeeta_capability_list",
        "jeeta_capability_groups_list",
        "jeeta_budget_items_list",
    ] {
        let refused = err(&call(&client, tool, json!({})).await);
        assert_eq!(refused["code"], "WORKSPACE_INACTIVE", "{tool}");
        assert_eq!(refused["details"], json!({ "status": "pending_payment" }));
    }
}

#[tokio::test]
async fn gated_tool_passes_after_operator_activates_and_gate_stub_says_strategy_exists() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    // A workspace awaiting payment.
    w.set_status(w.a, WorkspaceStatus::PendingPayment).await;
    let approved =
        McpState::new(w.deps.clone(), Arc::new(Approved)).with_test_tool(gated_spec(), &GATED);
    let url = serve(approved).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;
    let refused = err(&call(&client, "jeeta_demo_gated", json!({})).await);
    assert_eq!(refused["code"], "WORKSPACE_INACTIVE");
    assert_eq!(refused["details"], json!({ "status": "pending_payment" }));

    // The platform operator signs in and activates the workspace, which its ledger records.
    assert!(
        platform::bootstrap(&w.deps, "ops@jeeta.test", "operator passphrase")
            .await
            .unwrap()
    );
    let session = platform::login(
        &w.deps,
        LoginInput {
            email: "ops@jeeta.test".into(),
            password: "operator passphrase".into(),
            code: None,
        },
    )
    .await
    .unwrap();
    let pctx = platform::resolve(&w.deps, &session.token).await.unwrap();
    let operator = Actor::System {
        component: format!("platform_operator:{}", pctx.operator_id),
    };
    jt_testkit::flows::seed_activated_workspace(&w.deps, w.a, &operator).await;
    let changes = w.entries(w.a, "platform.workspace_status").await;
    assert_eq!(changes.len(), 2);
    let setup_actor = Actor::System {
        component: "test".into(),
    };
    assert_eq!(changes[1].actor, setup_actor);
    assert_eq!(
        changes[1].payload,
        json!({"from":"active","to":"pending_payment","reason":"test status transition","by":setup_actor})
    );
    assert_eq!(changes[0].actor, operator);
    assert_eq!(
        changes[0].payload,
        json!({ "from": "pending_payment", "to": "active", "reason":"fixture activation", "by":operator })
    );
    assert!(w.entries(w.b, "platform.workspace_status").await.is_empty());

    // The same session's next call passes: the gate reads the status afresh, and the stub says
    // a strategy is approved.
    assert_eq!(
        ok(&call(&client, "jeeta_demo_gated", json!({})).await),
        json!({ "ran": true })
    );

    // Without an approved strategy, the now active workspace meets the strategy check instead.
    let url = serve(w.state().with_test_tool(gated_spec(), &GATED)).await;
    let no_strategy = connect(&url, &key.plaintext, "acme-agent").await;
    let refused = err(&call(&no_strategy, "jeeta_demo_gated", json!({})).await);
    assert_eq!(refused["code"], "STRATEGY_REQUIRED");

    // Suspension closes the gate again, and the strategy and the pending work with it; the key
    // itself still works for the tools exempt in every status.
    platform::suspend(&w.deps, &pctx, w.a, "operator hold")
        .await
        .unwrap();
    for tool in [
        "jeeta_demo_gated",
        "jeeta_strategy_get",
        "jeeta_strategy_list_versions",
        "jeeta_work_pending",
        "jeeta_work_checkin",
    ] {
        let refused = err(&call(&client, tool, json!({})).await);
        assert_eq!(refused["code"], "WORKSPACE_INACTIVE", "{tool}");
        assert_eq!(
            refused["details"],
            json!({ "status": "suspended" }),
            "{tool}"
        );
    }
    let info = ok(&call(&client, "jeeta_workspace_info", json!({})).await);
    assert_eq!(info["status"], "suspended");
    assert_eq!(w.entries(w.a, "platform.workspace_status").await.len(), 3);
}

/// The sections of a minimal approvable strategy, on the `any` channel (no workspace has a
/// channel kind yet).
fn strategy_sections() -> Vec<(&'static str, Value)> {
    vec![
        (
            "identity",
            json!({ "product": "Kahve", "voice": "sıcak", "positioning": "mahalle", "usp": "taze" }),
        ),
        (
            "audience",
            json!([{ "key": "students", "name": "Öğrenciler", "description": "kampüs" }]),
        ),
        (
            "channels",
            json!([{ "channel": "any", "rationale": "her yerde" }]),
        ),
        (
            "goals",
            json!({ "objective": "ayda 50 DM", "kpis": [{ "name": "dm", "target": "50" }] }),
        ),
        (
            "cadence",
            json!({ "per_week": 3, "channel_mix": [{ "channel": "any", "share_pct": 100 }] }),
        ),
    ]
}

/// The old consultation's writing tools, retired.
const RETIRED_STRATEGY_TOOLS: &[&str] = &[
    "jeeta_strategy_start_consultation",
    "jeeta_strategy_record",
    "jeeta_strategy_write_section",
    "jeeta_strategy_set_hypotheses",
    "jeeta_strategy_submit",
    "jeeta_strategy_approve",
    "jeeta_strategy_archive",
];

#[tokio::test]
async fn gated_test_tool_passes_only_after_a_real_approval() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.served_state().with_test_tool(gated_spec(), &GATED)).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    // No strategy yet: the real gate is closed.
    let refused = err(&call(&client, "jeeta_demo_gated", json!({})).await);
    assert_eq!(refused["code"], "STRATEGY_REQUIRED");
    let strategy = ok(&call(&client, "jeeta_strategy_get", json!({})).await);
    assert_eq!(
        strategy,
        json!({ "approved": null, "draft": null, "gaps": [], "knowledge": null })
    );

    // A strategy is approved (the old consultation, which only internal fixtures still run;
    // its MCP tools are retired): submitted is not approved, the gate opens on approval.
    let ctx = w.owner_ctx(w.a);
    strategy::start_consultation(&w.deps, &ctx).await.unwrap();
    for (section_key, value) in strategy_sections() {
        strategy::write_section(&w.deps, &ctx, section_key.to_owned(), value)
            .await
            .unwrap();
    }
    let hypotheses = json!([{
        "title": "Sınav haftası",
        "segment_key": "students",
        "angle": "gece açık",
        "channel": "any",
        "metric": "dm",
        "prior_confidence": 0.6,
    }]);
    strategy::set_hypotheses(&w.deps, &ctx, hypotheses)
        .await
        .unwrap();
    let submitted = strategy::submit(&w.deps, &ctx).await.unwrap();
    let refused = err(&call(&client, "jeeta_demo_gated", json!({})).await);
    assert_eq!(refused["code"], "STRATEGY_REQUIRED");
    let input = ApproveInput {
        version_id: submitted.id,
        submitted_at: submitted.submitted_at.unwrap(),
    };
    let approved = strategy::approve(&w.deps, &ctx, input).await.unwrap();
    assert_eq!(
        ok(&call(&client, "jeeta_demo_gated", json!({})).await),
        json!({ "ran": true })
    );
    // Only this workspace's gate opened.
    let b_key = w.key(w.b, &[]).await;
    let b_client = connect(&url, &b_key.plaintext, "beta-agent").await;
    let refused = err(&call(&b_client, "jeeta_demo_gated", json!({})).await);
    assert_eq!(refused["code"], "STRATEGY_REQUIRED");

    // The agent reads the version in force.
    let strategy = ok(&call(&client, "jeeta_strategy_get", json!({})).await);
    let version_id = strategy["approved"]["id"].clone();
    assert_eq!(version_id, json!(approved.id));

    // The record: the versions and the log over MCP, and every strategy call ledgered.
    let versions = ok(&call(&client, "jeeta_strategy_list_versions", json!({})).await);
    assert_eq!(versions["versions"][0]["status"], "approved");
    let log = ok(&call(
        &client,
        "jeeta_strategy_consultation",
        json!({ "version_id": version_id, "limit": 1 }),
    )
    .await);
    let kinds: Vec<&str> = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["approved"]);
    assert_eq!(log["entries"][0]["actor"]["kind"], "human");
    assert_eq!(w.entries(w.a, "strategy.approve").await.len(), 1);
    assert!(w.entries(w.a, "strategy.archive").await.is_empty());
}

#[tokio::test]
async fn the_old_consultation_tools_are_gone() {
    let w = World::new().await;
    let full = w.key(w.a, &[]).await;
    let url = serve(w.served_state()).await;
    let client = connect(&url, &full.plaintext, "acme-agent").await;
    let names: BTreeSet<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    for tool in [
        "jeeta_strategy_get",
        "jeeta_strategy_list_versions",
        "jeeta_strategy_consultation",
    ] {
        assert!(names.contains(tool), "{tool}");
    }
    for tool in RETIRED_STRATEGY_TOOLS {
        assert!(!names.contains(*tool), "{tool} is retired");
        let refused = err(&call(&client, tool, json!({})).await);
        assert_eq!(refused["code"], "NOT_FOUND", "{tool}");
    }
}

/// The capability, group and budget tools a key needs more than `workspace.read` for, with the
/// permission each needs.
const CAPABILITY_MUTATIONS: &[(&str, &str)] = &[
    ("jeeta_capability_declare", "capabilities.manage"),
    ("jeeta_capability_update", "capabilities.manage"),
    ("jeeta_capability_mark_unreachable", "capabilities.manage"),
    ("jeeta_capability_set_policy", "capabilities.manage"),
    ("jeeta_capability_retire", "capabilities.manage"),
    ("jeeta_capability_link_budget", "capabilities.manage"),
    ("jeeta_capability_unlink_budget", "capabilities.manage"),
    ("jeeta_capability_groups_create", "capabilities.manage"),
    ("jeeta_capability_groups_rename", "capabilities.manage"),
    ("jeeta_capability_groups_delete", "capabilities.manage"),
    ("jeeta_capability_groups_add_member", "capabilities.manage"),
    (
        "jeeta_capability_groups_remove_member",
        "capabilities.manage",
    ),
    ("jeeta_budget_items_create", "budget.manage"),
    ("jeeta_budget_items_update", "budget.manage"),
    ("jeeta_budget_items_retire", "budget.manage"),
];

#[tokio::test]
async fn narrowed_key_cannot_see_capability_mutations() {
    let w = World::new().await;
    let reader = w.key(w.a, &["workspace.read"]).await;
    let manager = w.key(w.a, &["workspace.read", "capabilities.manage"]).await;
    let full = w.key(w.a, &[]).await;
    let url = serve(w.served_state()).await;

    let names = |client: Client| async move {
        let names: BTreeSet<String> = client
            .list_all_tools()
            .await
            .unwrap()
            .iter()
            .map(|t| t.name.to_string())
            .collect();
        names
    };

    // The full key sees every mutation; the one holding capabilities.manage all but creating,
    // editing and retiring a budget item; the reader none.
    let all = names(connect(&url, &full.plaintext, "acme-agent").await).await;
    let managing = names(connect(&url, &manager.plaintext, "acme-agent").await).await;
    let reading = names(connect(&url, &reader.plaintext, "acme-agent").await).await;
    for (tool, permission) in CAPABILITY_MUTATIONS {
        assert!(all.contains(*tool), "{tool}");
        assert_eq!(
            managing.contains(*tool),
            *permission == "capabilities.manage",
            "{tool}"
        );
        assert!(!reading.contains(*tool), "{tool} is hidden");
    }
    // Reading, and the agent's own report tools, stay visible to the reader.
    for tool in [
        "jeeta_capability_list",
        "jeeta_capability_get",
        "jeeta_capability_verify",
        "jeeta_capability_groups_list",
        "jeeta_budget_items_list",
        "jeeta_budget_spend_record",
        "jeeta_budget_spend_list",
    ] {
        assert!(reading.contains(tool), "{tool}");
    }

    // Called by name anyway, every mutation is refused with the permission it needs, and
    // nothing is written.
    let client = connect(&url, &reader.plaintext, "acme-agent").await;
    let some_id = "0192f0c4-0000-7000-8000-000000000000";
    for (tool, permission) in CAPABILITY_MUTATIONS {
        let args = match *tool {
            "jeeta_capability_declare" => json!({ "kind_key": "phone", "name": "Telefon" }),
            "jeeta_capability_update" => json!({ "capability_id": some_id, "name": "Telefon" }),
            "jeeta_capability_mark_unreachable" => {
                json!({ "capability_id": some_id, "reason": "kapalı" })
            }
            "jeeta_capability_set_policy" => json!({ "capability_id": some_id, "policy": {} }),
            "jeeta_capability_retire" => json!({ "capability_id": some_id, "confirm": true }),
            "jeeta_capability_link_budget" | "jeeta_capability_unlink_budget" => {
                json!({ "capability_id": some_id, "budget_item_id": some_id })
            }
            "jeeta_capability_groups_create" => json!({ "name": "Marka A" }),
            "jeeta_capability_groups_rename" => json!({ "group_id": some_id, "name": "B" }),
            "jeeta_capability_groups_delete" => json!({ "group_id": some_id }),
            "jeeta_capability_groups_add_member" | "jeeta_capability_groups_remove_member" => {
                json!({ "group_id": some_id, "capability_id": some_id })
            }
            "jeeta_budget_items_create" => json!({
                "name": "Nakit",
                "kind": "cash",
                "unit": { "kind": "currency", "value": "TRY" },
                "cap": 1000,
                "period": "total",
            }),
            "jeeta_budget_items_update" => json!({ "budget_item_id": some_id, "cap": 1 }),
            "jeeta_budget_items_retire" => {
                json!({ "budget_item_id": some_id, "confirm": true })
            }
            other => panic!("no arguments for {other}"),
        };
        let refused = err(&call(&client, tool, args).await);
        assert_eq!(refused["code"], "FORBIDDEN", "{tool}");
        assert_eq!(
            refused["details"],
            json!({ "permission": permission }),
            "{tool}"
        );
    }
    let listed = ok(&call(&client, "jeeta_capability_list", json!({})).await);
    assert_eq!(listed, json!({ "capabilities": [] }));
    assert!(w.entries(w.a, "capability.declare").await.is_empty());
}

#[tokio::test]
async fn declare_then_list_over_mcp() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.served_state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    // The agent declares its hands: a phone, a tool of its own and a mailbox the system will
    // reach through a connector.
    let phone = ok(&call(
        &client,
        "jeeta_capability_declare",
        json!({ "kind_key": "phone", "name": "Saha telefonu", "description": "Android 14" }),
    )
    .await);
    assert_eq!(phone["capability"]["reach"], "device");
    assert_eq!(phone["effective_status"], "declared");
    let phone_id = phone["capability"]["id"].clone();
    let tool = ok(&call(
        &client,
        "jeeta_capability_declare",
        json!({
            "kind_key": "other",
            "key_detail": "airtable",
            "name": "Airtable",
            "policy": { "daily_ops_cap": 100 },
        }),
    )
    .await);
    assert_eq!(tool["capability"]["key_detail"], "airtable");
    assert_eq!(tool["capability"]["policy"]["daily_ops_cap"], 100);
    let mailbox = ok(&call(
        &client,
        "jeeta_capability_declare",
        json!({
            "kind_key": "mailbox",
            "name": "Destek kutusu",
            "external_id": "destek@alpha.example",
            "connector_public": { "hosts": ["imap.alpha.example"] },
        }),
    )
    .await);
    assert_eq!(mailbox["capability"]["reach"], "connector");

    // Refusals: a key_detail on another kind, an unknown kind, a misspelt policy field.
    let refused = err(&call(
        &client,
        "jeeta_capability_declare",
        json!({ "kind_key": "phone", "key_detail": "x1", "name": "Telefon" }),
    )
    .await);
    assert_eq!(refused["code"], "VALIDATION");
    assert_eq!(refused["details"], json!({ "field": "key_detail" }));
    let refused = err(&call(
        &client,
        "jeeta_capability_declare",
        json!({ "kind_key": "pager", "name": "Çağrı cihazı" }),
    )
    .await);
    assert_eq!(refused["details"], json!({ "field": "kind_key" }));
    let refused = err(&call(
        &client,
        "jeeta_capability_declare",
        json!({ "kind_key": "phone", "name": "T", "policy": { "requires_human_aproval": true } }),
    )
    .await);
    assert_eq!(refused["details"], json!({ "field": "policy" }));
    // A connector is verified by its probe, never by a claim.
    let refused = err(&call(
        &client,
        "jeeta_capability_verify",
        json!({ "capability_id": mailbox["capability"]["id"], "evidence": { "text": "logged in" } }),
    )
    .await);
    assert_eq!(refused["code"], "CONFLICT");

    // The list, whole and filtered.
    let all = ok(&call(&client, "jeeta_capability_list", json!({})).await);
    let names: Vec<&str> = all["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["capability"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Saha telefonu", "Airtable", "Destek kutusu"]);
    let devices = ok(&call(
        &client,
        "jeeta_capability_list",
        json!({ "group": "device" }),
    )
    .await);
    assert_eq!(devices["capabilities"].as_array().unwrap().len(), 1);
    assert_eq!(devices["capabilities"][0]["capability"]["id"], phone_id);
    let messaging = ok(&call(
        &client,
        "jeeta_capability_list",
        json!({ "kind": "mailbox", "status": "declared" }),
    )
    .await);
    assert_eq!(messaging["capabilities"].as_array().unwrap().len(), 1);
    let refused = err(&call(&client, "jeeta_capability_list", json!({ "kind": "pager" })).await);
    assert_eq!(refused["details"], json!({ "field": "kind" }));
    let got = ok(&call(
        &client,
        "jeeta_capability_get",
        json!({ "capability_id": phone_id }),
    )
    .await);
    assert_eq!(got, phone);

    // A group, a cash item, a link and a spend, all over MCP.
    let group = ok(&call(
        &client,
        "jeeta_capability_groups_create",
        json!({ "name": "Saha", "purpose": "sahadaki cihazlar" }),
    )
    .await);
    let group_id = group["group"]["id"].clone();
    let group = ok(&call(
        &client,
        "jeeta_capability_groups_add_member",
        json!({ "group_id": group_id, "capability_id": phone_id }),
    )
    .await);
    assert_eq!(group["members"][0]["capability"]["id"], phone_id);
    let groups = ok(&call(&client, "jeeta_capability_groups_list", json!({})).await);
    assert_eq!(groups["groups"].as_array().unwrap().len(), 1);
    let item = ok(&call(
        &client,
        "jeeta_budget_items_create",
        json!({
            "name": "Nakit",
            "kind": "cash",
            "unit": { "kind": "currency", "value": "TRY" },
            "cap": 50_000,
            "period": "monthly",
        }),
    )
    .await);
    let item_id = item["item"]["id"].clone();
    let linked = ok(&call(
        &client,
        "jeeta_capability_link_budget",
        json!({ "capability_id": phone_id, "budget_item_id": item_id }),
    )
    .await);
    assert_eq!(linked["capability"]["budget_item_ids"], json!([item_id]));
    // A person approves what an agent spends from the money for production.
    let spending = json!({ "budget_item_id": item_id, "amount": 1_200, "reference": "kontör" });
    let refused = err(&call(&client, "jeeta_budget_spend_record", spending.clone()).await);
    assert_eq!(refused["details"]["reason"], "needs_approval");
    let asked = ok(&call(
        &client,
        "jeeta_approvals_ask",
        json!({ "subject_kind": "expense", "subject_id": item_id, "version": "1200", "question": "kontör" }),
    )
    .await);
    sales::approval_answer(
        &w.deps,
        &w.owner_ctx(w.a),
        asked["id"].as_str().unwrap().parse().unwrap(),
        serde_json::from_value(json!({ "answer": "approved", "by": "member" })).unwrap(),
    )
    .await
    .unwrap();
    let spent = ok(&call(&client, "jeeta_budget_spend_record", spending).await);
    assert_eq!(spent["remaining"], 48_800);
    assert_eq!(spent["spend"]["source"], json!({ "kind": "agent" }));
    let spend = ok(&call(
        &client,
        "jeeta_budget_spend_list",
        json!({ "budget_item_id": item_id }),
    )
    .await);
    assert_eq!(spend["spend"].as_array().unwrap().len(), 1);
    let items = ok(&call(&client, "jeeta_budget_items_list", json!({})).await);
    assert_eq!(items["items"][0]["spent_in_period"], 1_200);

    // Deleting the group is confirmed; the phone stays.
    let deleted = ok(&call(
        &client,
        "jeeta_capability_groups_delete",
        json!({ "group_id": group_id }),
    )
    .await);
    assert_eq!(deleted, json!({ "group_id": group_id, "deleted": true }));
    let got = ok(&call(
        &client,
        "jeeta_capability_get",
        json!({ "capability_id": phone_id }),
    )
    .await);
    assert_eq!(got["capability"]["budget_item_ids"], json!([item_id]));

    // Each declaration was ledgered as the agent's, in this workspace only.
    let declared = w.entries(w.a, "capability.declare").await;
    assert_eq!(declared.len(), 3);
    assert!(
        declared
            .iter()
            .all(|e| matches!(e.actor, Actor::Agent { .. }))
    );
    assert!(w.entries(w.b, "capability.declare").await.is_empty());
}

#[tokio::test]
async fn call_ledger_list_returns_redacted_entries() {
    let w = World::new().await;
    {
        let mut t = w.deps.uow.tenant(w.a).await.unwrap();
        t.ledger()
            .append(LedgerEntry::new(
                w.a,
                Actor::System {
                    component: "test".into(),
                },
                Action::new("test.secret").unwrap(),
                json!({ "name": "CI", "token": "s3cret", "nested": { "Authorization": "x" } }),
                OffsetDateTime::now_utc(),
            ))
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let key = w.key(w.a, &["ledger.read"]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    let out = ok(&call(
        &client,
        "jeeta_ledger_list",
        json!({ "action_prefix": "test.", "limit": 10 }),
    )
    .await);
    let entries = out["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0]["entry"]["payload"],
        json!({ "name": "CI", "token": "***", "nested": { "Authorization": "***" } })
    );
    assert!(entries[0]["id"].is_i64());
    assert!(!out.to_string().contains("s3cret"));

    let refused = err(&call(
        &client,
        "jeeta_ledger_list",
        json!({ "actor_kind": "robot" }),
    )
    .await);
    assert_eq!(refused["code"], "VALIDATION");
}

#[tokio::test]
async fn arguments_that_do_not_fit_are_all_named_in_one_answer() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;
    let answer = call(
        &client,
        "jeeta_team_remove",
        json!({ "membership": "x", "why": "y" }),
    )
    .await;
    let error = answer.structured_content.unwrap();
    assert_eq!(error["code"], "VALIDATION");
    let fields: Vec<_> = error["details"]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, ["membership_id", "membership", "why"]);
}

#[tokio::test]
async fn write_tools_act_in_the_keys_workspace() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;

    let invite = ok(&call(
        &client,
        "jeeta_team_invite",
        json!({ "email": "new@alpha.example", "role_key": "rep" }),
    )
    .await);
    assert!(invite["invite_token"].is_string());
    let membership_id = invite["membership_id"].as_str().unwrap().to_owned();

    let role = ok(&call(
        &client,
        "jeeta_roles_create",
        json!({ "key": "auditor", "name": "Auditor", "permissions": ["ledger.read"] }),
    )
    .await);
    assert_eq!(role["key"], "auditor");
    let role_id = role["id"].as_str().unwrap().to_owned();
    let updated = ok(&call(
        &client,
        "jeeta_roles_update",
        json!({ "role_id": role_id, "permissions": ["ledger.read", "workspace.read"] }),
    )
    .await);
    assert_eq!(
        updated["permissions"],
        json!(["workspace.read", "ledger.read"])
    );
    let deleted = ok(&call(&client, "jeeta_roles_delete", json!({ "role_id": role_id })).await);
    assert_eq!(deleted, json!({ "role_id": role_id, "deleted": true }));
    let roles = ok(&call(&client, "jeeta_roles_list", json!({})).await);
    assert_eq!(roles["roles"].as_array().unwrap().len(), 3);

    let removed = ok(&call(
        &client,
        "jeeta_team_remove",
        json!({ "membership_id": membership_id }),
    )
    .await);
    assert_eq!(
        removed,
        json!({ "membership_id": membership_id, "removed": true })
    );

    let created = ok(&call(
        &client,
        "jeeta_api_keys_create",
        json!({ "name": "Child", "scopes": ["workspace.read"] }),
    )
    .await);
    assert!(
        created["plaintext"]
            .as_str()
            .unwrap()
            .starts_with("jt_live_")
    );
    let keys = ok(&call(&client, "jeeta_api_keys_list", json!({})).await);
    assert_eq!(keys["keys"].as_array().unwrap().len(), 2);
    assert!(!keys.to_string().contains("key_hash"));
    let revoked = ok(&call(
        &client,
        "jeeta_api_keys_revoke",
        json!({ "key_id": created["id"] }),
    )
    .await);
    assert_eq!(revoked, json!({ "key_id": created["id"], "revoked": true }));
    let connections = ok(&call(&client, "jeeta_agents_list", json!({})).await);
    assert_eq!(connections["connections"].as_array().unwrap().len(), 1);

    // Unknown argument fields are refused.
    let refused = err(&call(&client, "jeeta_team_list", json!({ "workspace_id": w.b })).await);
    assert_eq!(refused["code"], "VALIDATION");

    // Nothing of this reached the other workspace.
    assert!(w.entries(w.b, "team.invite").await.is_empty());
    assert_eq!(w.entries(w.a, "team.invite").await.len(), 1);
}

#[tokio::test]
async fn stdio_transport_serves_the_same_handler_for_a_fixed_principal() {
    let w = World::new().await;
    let key = w.key(w.a, &["workspace.read"]).await;
    let principal = api_keys::authenticate(&w.deps, &key.plaintext)
        .await
        .unwrap();
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let state = w.state();
    let server = tokio::spawn(async move {
        let (read, write) = tokio::io::split(server_io);
        jt_mcp::run_io(state, principal, (read, write)).await
    });
    let (read, write) = tokio::io::split(client_io);
    let client = client_config("acme-agent")
        .serve((read, write))
        .await
        .expect("the client initialises over the pipe");

    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 53, "only the workspace.read tools");
    let me = ok(&call(&client, "jeeta_agent_whoami", json!({})).await);
    assert_eq!(me["permissions"], json!(["workspace.read"]));
    let listed = agents::list(&w.deps, &w.owner_ctx(w.a)).await.unwrap();
    assert_eq!(listed[0].client_name, "acme-agent");
    assert_eq!(listed[0].tool_calls, 1);
    let mut map = Map::new();
    map.insert("x".into(), json!(1));
    let refused = err(&call(&client, "jeeta_agent_whoami", Value::Object(map)).await);
    assert_eq!(refused["code"], "VALIDATION");

    client.cancel().await.unwrap();
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn an_agent_cannot_declare_a_phone_holding_a_bridges_facts() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "acme-agent").await;
    // `connector_public.device` is the device bridge's own: which bridge holds the phone, what it
    // runs. An agent naming it is refused, and nothing is declared.
    let refused = err(&call(
        &client,
        "jeeta_capability_declare",
        json!({
            "kind_key": "phone",
            "name": "Telefon",
            "external_id": "android:SER7",
            "connector_public": { "device": { "listed_by": "someone", "listed": true, "features": ["shell"] } },
        }),
    )
    .await);
    assert_eq!(refused["code"], "VALIDATION");
    assert_eq!(
        refused["details"]["gaps"][0]["field"],
        "connector_public.device"
    );
    let mut t = w.deps.uow.tenant(w.a).await.unwrap();
    let phones = t
        .capabilities()
        .list(jt_app::ports::CapabilityFilter {
            kind: Some("phone"),
            ..jt_app::ports::CapabilityFilter::default()
        })
        .await
        .unwrap();
    assert!(phones.is_empty());
}

/// A module's own MCP address (`/mcp/m/<module>`) is that module: it says so when the agent
/// connects, lists the module's tools under the module's name with the shared ones and nothing
/// else, runs a tool by either name, and refuses another module's tool.
#[tokio::test]
async fn a_module_has_its_own_address_with_its_tools_under_its_name() {
    use jt_app::usecases::modules::{self, InstallInput};
    let w = World::new().await;
    modules::install(
        &w.deps,
        &w.owner_ctx(w.a),
        "materials",
        InstallInput { blueprint: None },
    )
    .await
    .unwrap();
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;

    let client = connect(&format!("{url}/m/materials"), &key.plaintext, "camera").await;
    let said = client
        .peer_info()
        .and_then(|i| i.instructions.clone())
        .unwrap_or_default();
    assert!(said.contains("materials"), "{said}");
    let names: BTreeSet<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    assert!(names.contains("jeeta_materials_material_add"), "{names:?}");
    assert!(names.contains("jeeta_agent_seat"), "{names:?}");
    assert!(!names.contains("jeeta_studio_material_add"), "{names:?}");
    assert!(
        !names.iter().any(|n| n.starts_with("jeeta_inbox_")),
        "{names:?}"
    );

    // A shared tool runs; another module's tool is not on this address.
    ok(&call(&client, "jeeta_agent_whoami", json!({})).await);
    let refused = err(&call(&client, "jeeta_inbox_reply", json!({})).await);
    assert_eq!(refused["code"], "NOT_FOUND");

    // A module the workspace does not have has no address.
    let nobody = connect(&format!("{url}/m/no-such-module"), &key.plaintext, "camera").await;
    assert!(nobody.list_all_tools().await.is_err());
}

/// A second calendar has an address of its own: an agent there reads and touches that calendar's
/// accounts only, one at the calendar's address no longer sees them, and without an address both
/// are read together.
#[tokio::test]
async fn a_second_calendar_has_its_own_address() {
    use jt_app::usecases::modules::{self, InstallInput};
    let w = World::new().await;
    let blueprint = InstallInput { blueprint: None };
    modules::install(&w.deps, &w.owner_ctx(w.a), "social", blueprint)
        .await
        .unwrap();
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "planner").await;
    let mut ids = Vec::new();
    for name in ["figures", "prints"] {
        let account = json!({"kind_key": "x", "name": name, "external_id": name});
        let out = ok(&call(&client, "jeeta_capability_declare", account).await);
        ids.push(out["capability"]["id"].clone());
    }
    let config = json!({"brief": "", "agent_ids": [], "capability_ids": [ids[1]]});
    let copy = json!({"module_id": "social", "name": "Prints", "config": config});
    let out = ok(&call(&client, "jeeta_modules_copy_save", copy).await);
    let copy = out["copies"][0]["id"].as_str().unwrap().to_owned();

    let names = async |client: &Client| -> Vec<String> {
        let out = ok(&call(client, "jeeta_social_accounts_list", json!({})).await);
        let out = out["accounts"].as_array().or(out.as_array()).unwrap();
        let mut names: Vec<String> = out
            .iter()
            .map(|a| a["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    let second = connect(&format!("{url}/m/{copy}"), &key.plaintext, "prints").await;
    let first = connect(&format!("{url}/m/social"), &key.plaintext, "figures").await;
    let said = second.peer_info().and_then(|i| i.instructions.clone());
    assert!(said.unwrap_or_default().contains("Prints"));
    assert!(tool_names(&second).await.contains("jeeta_social_post_plan"));
    assert_eq!(names(&second).await, ["prints"]);
    assert_eq!(names(&first).await, ["figures"]);
    assert_eq!(names(&client).await, ["figures", "prints"]);
    let other = json!({"capability_id": ids[0], "format": "feed_post",
        "publish_at": "2030-01-01T10:00:00Z"});
    let refused = err(&call(&second, "jeeta_social_time_check", other).await);
    assert_eq!(refused["details"]["reason"], "other_calendar");
    // A tool run as a panel step is about the calendar of the address too.
    let step = json!({"step": "social.accounts_list", "input": {"module_id": "social"},
        "person": {"said": "Yes, read them please"}});
    let refused = err(&call(&second, "jeeta_panel_do", step).await);
    assert_eq!(refused["details"]["reason"], "other_calendar");
    // The call is the module's in the ledger.
    let calls = w.entries(w.a, "mcp.tool_call").await;
    assert!(calls.iter().all(|c| c.payload["module"] != json!(copy)));

    // Taken away, its address is gone and the accounts are the calendar's own.
    ok(&call(
        &client,
        "jeeta_modules_copy_remove",
        json!({"copy_id": copy}),
    )
    .await);
    assert_eq!(names(&first).await, ["figures", "prints"]);
    let gone = connect(&format!("{url}/m/{copy}"), &key.plaintext, "prints").await;
    assert!(gone.list_all_tools().await.is_err());
}

/// A module's own address reads the knowledge base while its line from the knowledge base is on
/// the map; taken off, the knowledge tools are gone from it and refused by name.
#[tokio::test]
async fn a_module_takes_the_knowledge_base_along_its_line() {
    use jt_app::usecases::flow::{self, WireInput};
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&format!("{url}/m/ideas"), &key.plaintext, "ideas").await;
    let before = tool_names(&client).await;
    assert!(
        before.contains("jeeta_strategy_knowledge_get"),
        "{before:?}"
    );

    flow::wire(
        &w.deps,
        &w.owner_ctx(w.a),
        WireInput {
            from: "strategy".into(),
            to: "ideas".into(),
            connected: false,
            kind: None,
            seat: false,
            side: None,
        },
    )
    .await
    .unwrap();
    let after = tool_names(&client).await;
    assert!(!after.contains("jeeta_strategy_knowledge_get"), "{after:?}");
    assert!(after.contains("jeeta_agent_whoami"), "{after:?}");
    let refused = err(&call(&client, "jeeta_strategy_knowledge_get", json!({})).await);
    assert_eq!(refused["code"], "CONFLICT");
}

async fn tool_names(client: &Client) -> BTreeSet<String> {
    client
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .map(|t| t.name.to_string())
        .collect()
}

/// Every listed name is portable (`^[a-zA-Z0-9_]{1,48}$`, what OpenAI, Gemini and the IDEs
/// accept), the older dotted spelling still calls the same tool, and the ledger records the one
/// canonical name whichever spelling was called.
#[tokio::test]
async fn tools_are_listed_by_portable_names_and_called_by_their_old_dotted_ones_too() {
    let w = World::new().await;
    let key = w.key(w.a, &[]).await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext, "gemini-cli").await;

    let names = tool_names(&client).await;
    assert!(!names.is_empty());
    for name in &names {
        assert!(
            (1..=48).contains(&name.len())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "{name}"
        );
    }

    let team = ok(&call(&client, "jeeta.team.list", json!({})).await);
    assert_eq!(team, ok(&call(&client, "jeeta_team_list", json!({})).await));
    let refused = err(&call(&client, "jeeta.nothing.here", json!({})).await);
    assert_eq!(refused["code"], "NOT_FOUND");

    let calls = w.entries(w.a, "mcp.tool_call").await;
    let tools: Vec<&str> = calls
        .iter()
        .map(|e| e.payload["tool"].as_str().unwrap())
        .collect();
    assert_eq!(
        tools,
        ["jeeta.nothing.here", "jeeta_team_list", "jeeta_team_list"]
    );
}

/// A program that speaks no MCP: with its key it writes to a topic, listens to one, takes what
/// waits and marks it, all over plain HTTP and in the ledger as the agents' tools are.
#[tokio::test]
async fn a_program_writes_and_listens_to_topics_over_plain_http() {
    use jt_app::usecases::topics::{self, PortInput};
    let w = World::new().await;
    let writer = w.key(w.a, &["workspace.read", "flow.work"]).await.plaintext;
    let listener = w.key(w.a, &["workspace.read", "flow.work"]).await;
    let app = http_service(w.state());
    let ask = async |method: Method, path: &str, key: &str, body: Option<Value>| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/mcp/topics/{path}"))
            .header(header::HOST, "127.0.0.1")
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .header(header::CONTENT_TYPE, "application/json");
        let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
        let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice::<Value>(&bytes).unwrap_or_default(),
        )
    };
    let hers = listener.plaintext.as_str();

    // No key, no topic.
    let (status, _) = ask(Method::GET, "trend", "nobody", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, on) = ask(Method::PUT, "trend", hers, None).await;
    assert_eq!(
        (status, on["listening"].clone()),
        (StatusCode::OK, json!(true)),
        "{on}"
    );

    let record = json!({"title": "Figür", "data": {"topic": "figür"}, "request_key": "t1"});
    let (status, put) = ask(Method::POST, "trend", &writer, Some(record.clone())).await;
    assert_eq!(status, StatusCode::OK, "{put}");
    let (_, again) = ask(Method::POST, "trend", &writer, Some(record)).await;
    assert_eq!(again["created"], false, "{again}");

    // Refused as the tool refuses it, with its status.
    let bad = json!({"title": "Figür", "data": {}, "request_key": "t2"});
    let (status, refused) = ask(Method::POST, "trend", &writer, Some(bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let posing = json!({"title": "x", "request_key": "t3", "module_id": "ideas"});
    let (status, _) = ask(Method::POST, "trend", &writer, Some(posing)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (_, waiting) = ask(Method::GET, "trend?limit=5", hers, None).await;
    let id = waiting["records"][0]["id"].clone();
    assert_eq!(id, put["record"]["id"], "{waiting}");
    let marks = json!({"record_ids": [id], "outcome": "used"});
    let (status, _) = ask(Method::POST, "idea/taken", hers, Some(marks.clone())).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, odd) = ask(Method::GET, "trend?limit=cok", hers, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(odd["code"], "VALIDATION", "{odd}");
    let (status, marked) = ask(Method::POST, "trend/taken", hers, Some(marks)).await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    let (_, empty) = ask(Method::GET, "trend", hers, None).await;
    assert_eq!(empty["records"], json!([]), "{empty}");

    // A person takes its line off: what is written after does not reach it, and it cannot put
    // the line back by itself.
    topics::port_set(
        &w.deps,
        &w.owner_ctx(w.a),
        PortInput {
            module_id: format!("agent-{}", listener.id.as_uuid()),
            side: jt_app::usecases::flow::Side::Input,
            topic: "trend".into(),
            connected: false,
            waiting: false,
        },
    )
    .await
    .unwrap();
    let (status, _) = ask(Method::PUT, "trend", hers, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!w.entries(w.a, "mcp.tool_call").await.is_empty());
}

/// The same for a service: one program answers it, another asks, and neither names the other.
#[tokio::test]
async fn a_program_asks_and_answers_a_service_over_plain_http() {
    use jt_app::usecases::services::{self, ServiceInput};
    let w = World::new().await;
    let asker = w.key(w.a, &["workspace.read", "flow.work"]).await.plaintext;
    let worker = w.key(w.a, &["workspace.read", "flow.work"]).await.plaintext;
    let input: ServiceInput = serde_json::from_value(json!({
        "service": "judge", "request": "idea", "response": "brief",
    }))
    .unwrap();
    services::service_save(&w.deps, &w.owner_ctx(w.a), input)
        .await
        .unwrap();
    let app = http_service(w.state());
    let ask = async |method: Method, path: &str, key: &str, body: Option<Value>| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/mcp/{path}"))
            .header(header::HOST, "127.0.0.1")
            .header(header::AUTHORIZATION, format!("Bearer {key}"));
        let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
        let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice::<Value>(&bytes).unwrap_or_default(),
        )
    };
    let question = || Some(json!({"request": {}, "request_key": "q1", "wait_s": 0}));
    let (status, none) = ask(Method::POST, "services/judge", &asker, question()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{none}");
    assert_eq!(none["details"]["reason"], "no_provider", "{none}");
    let (status, on) = ask(Method::PUT, "services/judge", &worker, None).await;
    assert_eq!(status, StatusCode::OK, "{on}");
    let (_, call) = ask(Method::POST, "services/judge", &asker, question()).await;
    let one = format!("calls/{}", call["id"].as_str().unwrap());
    let (_, waits) = ask(Method::GET, "services/judge", &worker, None).await;
    assert_eq!(waits["jobs"][0]["id"], call["id"], "{waits}");
    let said = json!({"said": "done", "response": {"day": "2026-12-29", "points": []}});
    let (status, told) = ask(Method::POST, &one, &worker, Some(said)).await;
    assert_eq!(status, StatusCode::OK, "{told}");
    let (_, heard) = ask(Method::GET, &format!("{one}?wait_s=1"), &asker, None).await;
    assert_eq!(heard["jobs"][0]["state"], "done", "{heard}");
    let (status, _) = ask(Method::DELETE, &one, &asker, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

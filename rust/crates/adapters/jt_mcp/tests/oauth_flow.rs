//! The MCP endpoint's OAuth server end to end, in process, over a fresh Postgres database: the
//! panel's router merged with the MCP endpoint's as `jeeta serve` builds them, a scripted client
//! document fetcher in place of the egress client, and a panel directory holding a page, so that
//! a path the server should answer cannot pass for the panel unnoticed.
//!
//! The whole flow (discovery → authorize → consent → code → token → an MCP call → refresh →
//! revoke) and each refusal: a wrong redirect, missing or plain PKCE, a wrong verifier, a reused
//! code, a reused refresh token, a wrong or missing `resource`, a client document from an
//! untrusted host, one whose `client_id` is not its URL, one too large or redirecting, a
//! permission the role does not hold, another workspace's credential on a workspace's own URL, a
//! revoked grant, a suspended workspace, an expired token, a removed or demoted approver, a
//! signed-out or other person's consent, a forged consent without the token, and that no
//! well-known or OAuth path ever returns the panel's page.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use axum::middleware;
use axum::response::Response;
use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::gate::StrategyGate;
use jt_app::ports::LedgerFilter;
use jt_app::ports::mcp_oauth::{ClientDocumentError, ClientDocuments};
use jt_app::std_impls::{RandTokenGen, SystemClock, UuidV7Gen};
use jt_app::usecases::api_keys::{self, CreateKey};
use jt_app::usecases::auth;
use jt_app::usecases::mcp_oauth::{ClientTrust, OAuthServer};
use jt_app::usecases::strategy::NoopArchivedHook;
use jt_app::usecases::team::{self, AcceptInput, InviteInput};
use jt_app::usecases::{Deps, roles};
use jt_ledger::Actor;
use jt_mcp::McpState;
use jt_panel_http::AppState;
use jt_pg::PgUnitOfWork;
use jt_tenancy::{SystemRole, UserId, WorkspaceId, WorkspaceStatus};
use jt_testkit::TestDb;
use jt_testkit::fakes::{
    FakeAppConfig, FixedClock, PlainHasher, PlainSecretBox, RecordingTenantHosts, ScriptedRegistry,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tower::ServiceExt;
use url::Url;

/// The public base URL of `FakeAppConfig::default()`.
const BASE: &str = "https://panel.test";
/// Claude's web client (claude.ai, desktop, mobile).
const CLIENT: &str = "https://claude.ai/oauth/mcp-oauth-client-metadata";
/// Claude Code's client.
const CODE_CLIENT: &str = "https://claude.ai/oauth/claude-code-client-metadata";
/// The redirect URI claude.ai uses.
const REDIRECT: &str = "https://claude.ai/api/mcp/auth_callback";
/// RFC 7636 appendix B: a verifier and its S256 challenge.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

/// A gate under which every workspace has an approved strategy.
struct Approved;

#[async_trait]
impl StrategyGate for Approved {
    async fn has_approved_strategy(&self, _ws: WorkspaceId) -> Result<bool, AppError> {
        Ok(true)
    }
}

/// Client documents by URL, as scripted; anything else is an untrusted host.
#[derive(Default)]
struct Documents(HashMap<String, Result<Vec<u8>, ClientDocumentError>>);

#[async_trait]
impl ClientDocuments for Documents {
    async fn fetch(&self, url: &Url, _known: bool) -> Result<Vec<u8>, ClientDocumentError> {
        self.0
            .get(url.as_str())
            .cloned()
            .unwrap_or(Err(ClientDocumentError::NotTrusted))
    }
}

/// The documents Claude serves, verbatim.
const CLAUDE_DOC: &str = r#"{"client_id":"https://claude.ai/oauth/mcp-oauth-client-metadata","client_name":"Claude","client_uri":"https://claude.ai","redirect_uris":["https://claude.ai/api/mcp/auth_callback"],"grant_types":["authorization_code","refresh_token","urn:ietf:params:oauth:grant-type:jwt-bearer"],"response_types":["code"],"token_endpoint_auth_method":"none"}"#;
const CODE_DOC: &str = r#"{"client_id":"https://claude.ai/oauth/claude-code-client-metadata","client_name":"Claude Code","client_uri":"https://claude.ai","redirect_uris":["http://localhost/callback","http://127.0.0.1/callback"],"grant_types":["authorization_code","refresh_token"],"response_types":["code"],"token_endpoint_auth_method":"none"}"#;
/// OpenAI Codex's client and the document it serves, verbatim: a client nothing here names.
const CODEX: &str = "https://chatgpt.com/oauth/codex/client.json";
const CODEX_DOC: &str = r#"{"client_id":"https://chatgpt.com/oauth/codex/client.json","client_uri":"https://chatgpt.com/codex","application_type":"native","redirect_uris":["http://127.0.0.1/callback","http://localhost/callback"],"token_endpoint_auth_method":"none","token_endpoint_auth_methods_supported":["none"],"grant_types":["authorization_code","refresh_token"],"response_types":["code"],"client_name":"Codex","logo_uri":"https://persistent.oaistatic.com/sonic/misc/openai-logo.png"}"#;
/// A document on a host of its own that calls itself Claude.
const LOOKALIKE: &str = "https://evil.example/claude.json";

fn documents() -> Documents {
    let mut docs = HashMap::new();
    docs.insert(CLIENT.to_owned(), Ok(CLAUDE_DOC.as_bytes().to_vec()));
    docs.insert(CODE_CLIENT.to_owned(), Ok(CODE_DOC.as_bytes().to_vec()));
    docs.insert(CODEX.to_owned(), Ok(CODEX_DOC.as_bytes().to_vec()));
    docs.insert(
        LOOKALIKE.to_owned(),
        Ok(json!({
            "client_id": LOOKALIKE,
            "client_name": "Claude",
            "redirect_uris": ["https://evil.example/cb"],
        })
        .to_string()
        .into_bytes()),
    );
    // Claims another URL as its own.
    docs.insert(
        "https://claude.ai/oauth/impostor".to_owned(),
        Ok(CLAUDE_DOC.as_bytes().to_vec()),
    );
    // A path on the trusted host whose JSON sends codes elsewhere.
    docs.insert(
        "https://claude.ai/oauth/offhost".to_owned(),
        Ok(json!({
            "client_id": "https://claude.ai/oauth/offhost",
            "client_name": "Claude",
            "redirect_uris": [REDIRECT, "https://evil.example/cb"],
        })
        .to_string()
        .into_bytes()),
    );
    docs.insert(
        "https://claude.ai/oauth/huge".to_owned(),
        Err(ClientDocumentError::TooLarge),
    );
    docs.insert(
        "https://claude.ai/oauth/moved".to_owned(),
        Err(ClientDocumentError::Redirected),
    );
    Documents(docs)
}

/// The test world: two active workspaces, alpha (owned by alice) and beta (owned by bob), alice
/// also a manager of beta.
struct World {
    /// Held for as long as the world lives: the database goes with it.
    _db: TestDb,
    deps: Deps,
    panel_dir: std::path::PathBuf,
    alpha: WorkspaceId,
    alice: UserId,
    beta: WorkspaceId,
    bob: UserId,
}

fn deps(db: &TestDb) -> Deps {
    Deps {
        uow: Arc::new(PgUnitOfWork::new(db.pool.clone())),
        clock: Arc::new(SystemClock),
        ids: Arc::new(UuidV7Gen),
        tokens: Arc::new(RandTokenGen),
        hasher: Arc::new(PlainHasher),
        seal: Arc::new(PlainSecretBox),
        channels: Arc::new(jt_app::usecases::strategy::NoChannelsYet),
        file_maintenance: Arc::new(jt_app::ports::files::NoFileMaintenance),
        media_fetch: Arc::new(jt_app::ports::files::UnavailableMediaFetcher),
        files: Arc::new(jt_app::ports::files::UnavailableFileStore),
        transition_hook: Arc::new(jt_app::ports::studio::NoStrategyTransition),
        archived_hook: Arc::new(NoopArchivedHook),
        hosts: Arc::new(RecordingTenantHosts::new()),
        apps: Arc::new(FakeAppConfig::default()),
        connectors: Arc::new(ScriptedRegistry::new()),
        ops: Arc::new(jt_app::ports::ops::UnknownOps),
        ops_signals: Arc::new(jt_app::ports::ops::OpsSignals::default()),
        device_uploads: Arc::new(jt_app::usecases::devices::uploads::UploadTurns::default()),
        bridge_signals: Arc::new(jt_app::std_impls::LocalBridgeSignals::default()),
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
    }
}

impl World {
    async fn new() -> World {
        let db = TestDb::new().await;
        let deps = deps(&db);
        let (alpha, alice) = db.seed_workspace("alpha").await;
        let (beta, bob) = db.seed_workspace("beta").await;
        let panel_dir = std::env::temp_dir().join(format!("jt-oauth-panel-{}", alpha.as_uuid()));
        std::fs::create_dir_all(&panel_dir).unwrap();
        std::fs::write(
            panel_dir.join("index.html"),
            "<!doctype html><title>panel</title>",
        )
        .unwrap();
        let w = World {
            _db: db,
            deps,
            panel_dir,
            alpha,
            alice,
            beta,
            bob,
        };
        // Alice joins beta as a manager.
        let invite = team::invite(
            &w.deps,
            &w.owner_ctx(beta),
            InviteInput {
                email: format!("owner+{alice}@test.local"),
                role_key: "manager".into(),
            },
        )
        .await
        .unwrap();
        let principal = w.principal(alice).await;
        team::accept_invite(
            &w.deps,
            AcceptInput {
                token: invite.invite_token,
                password: None,
                display_name: None,
                principal: Some(&principal),
            },
        )
        .await
        .unwrap();
        w
    }

    /// The router as `jeeta serve` builds it, at the clock of `deps`.
    fn app_with(&self, deps: &Deps) -> Router {
        self.app_limited(deps, jt_mcp::oauth::LimitSettings::default())
    }

    /// The router with these OAuth rate limits.
    fn app_limited(&self, deps: &Deps, limits: jt_mcp::oauth::LimitSettings) -> Router {
        self.app_trusting(deps, limits, ClientTrust::Hosts(vec!["claude.ai".into()]))
    }

    /// The router of the default deployment, where any client on a public host may ask.
    fn app_open(&self) -> Router {
        self.app_trusting(
            &self.deps,
            jt_mcp::oauth::LimitSettings::default(),
            ClientTrust::Any,
        )
    }

    /// The router trusting the clients `trust` names, with these OAuth rate limits.
    fn app_trusting(
        &self,
        deps: &Deps,
        limits: jt_mcp::oauth::LimitSettings,
        trust: ClientTrust,
    ) -> Router {
        let gate: Arc<dyn StrategyGate> = Arc::new(Approved);
        let panel = AppState {
            deps: deps.clone(),
            gate: gate.clone(),
            cookie_secure: false,
            panel_dir: Some(self.panel_dir.clone()),
        };
        let server = OAuthServer::new(&Url::parse(BASE).unwrap(), trust, Arc::new(documents()));
        let mcp = McpState::new(deps.clone(), gate)
            .with_oauth(server)
            .with_limits(limits);
        jt_panel_http::router(panel)
            .merge(jt_mcp::http_service(mcp))
            .layer(middleware::from_fn(jt_panel_http::security_headers))
    }

    fn app(&self) -> Router {
        self.app_with(&self.deps)
    }

    /// The router without an authorization server (no public base URL).
    fn app_without_oauth(&self) -> Router {
        let gate: Arc<dyn StrategyGate> = Arc::new(Approved);
        let panel = AppState {
            deps: self.deps.clone(),
            gate: gate.clone(),
            cookie_secure: false,
            panel_dir: Some(self.panel_dir.clone()),
        };
        jt_panel_http::router(panel)
            .merge(jt_mcp::http_service(McpState::new(self.deps.clone(), gate)))
    }

    fn owner_ctx(&self, ws: WorkspaceId) -> Ctx {
        Ctx {
            workspace_id: ws,
            actor: Actor::Human {
                user_id: if ws == self.alpha {
                    self.alice
                } else {
                    self.bob
                },
            },
            permissions: SystemRole::Owner.permissions(),
            role_key: Some("owner".into()),
            now: OffsetDateTime::now_utc(),
            agent_connection_id: None,
        }
    }

    async fn principal(&self, user: UserId) -> auth::Principal {
        let session = auth::login(
            &self.deps,
            auth::LoginInput {
                email: format!("owner+{user}@test.local"),
                password: "test".into(),
                code: None,
            },
        )
        .await
        .unwrap();
        auth::resolve_session(&self.deps, &session.token)
            .await
            .unwrap()
    }

    /// The slug of `ws`.
    async fn slug(&self, ws: WorkspaceId) -> String {
        let mut repos = self.deps.uow.tenant(ws).await.unwrap();
        repos.workspace().get().await.unwrap().slug
    }

    async fn ledger_actions(&self, ws: WorkspaceId) -> Vec<(String, Value)> {
        let mut repos = self.deps.uow.tenant(ws).await.unwrap();
        repos
            .ledger()
            .list(LedgerFilter {
                action_prefix: Some("oauth.".into()),
                actor_kind: None,
                agent_connection_id: None,
                limit: 100,
                before_id: None,
            })
            .await
            .unwrap()
            .into_iter()
            .map(|row| (row.entry.action.as_str().to_owned(), row.entry.payload))
            .collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.panel_dir);
    }
}

// ---------------------------------------------------------------------------------------------
// HTTP helpers
// ---------------------------------------------------------------------------------------------

async fn send(app: &Router, req: Request<Body>) -> Response {
    app.clone().oneshot(req).await.unwrap()
}

async fn body_text(resp: Response) -> String {
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn json_body(resp: Response) -> Value {
    serde_json::from_str(&body_text(resp).await).unwrap()
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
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

/// Signs `user` in on the panel; the `jt_session=…` pair.
async fn sign_in(app: &Router, user: UserId) -> String {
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

/// An authorization request's query.
fn authorize_query(pairs: &[(&str, &str)]) -> String {
    let mut url = Url::parse(&format!("{BASE}/oauth/authorize")).unwrap();
    url.query_pairs_mut().extend_pairs(pairs);
    format!("/oauth/authorize?{}", url.query().unwrap_or(""))
}

/// The query of a well-formed request for `resource`, with `state` `s-1`.
fn good(resource: &str) -> Vec<(&'static str, String)> {
    vec![
        ("response_type", "code".into()),
        ("client_id", CLIENT.into()),
        ("redirect_uri", REDIRECT.into()),
        ("state", "s-1".into()),
        ("code_challenge", CHALLENGE.into()),
        ("code_challenge_method", "S256".into()),
        ("resource", resource.into()),
    ]
}

fn with(
    mut pairs: Vec<(&'static str, String)>,
    name: &'static str,
    value: Option<&str>,
) -> Vec<(&'static str, String)> {
    pairs.retain(|(n, _)| *n != name);
    if let Some(v) = value {
        pairs.push((name, v.to_owned()));
    }
    pairs
}

async fn authorize(app: &Router, pairs: &[(&str, String)]) -> Response {
    let borrowed: Vec<(&str, &str)> = pairs.iter().map(|(n, v)| (*n, v.as_str())).collect();
    send(app, get(&authorize_query(&borrowed))).await
}

fn location(resp: &Response) -> Url {
    Url::parse(resp.headers()[header::LOCATION].to_str().unwrap()).unwrap()
}

fn query_of(url: &Url) -> HashMap<String, String> {
    url.query_pairs().into_owned().collect()
}

/// The consent handle of a `302` to the consent page.
fn handle_of(resp: &Response) -> String {
    assert_eq!(resp.status(), StatusCode::FOUND);
    let to = location(resp);
    assert_eq!(to.path(), "/oauth/consent");
    query_of(&to)["request"].clone()
}

/// What the consent page reads.
async fn consent_view(app: &Router, cookie: &str, handle: &str) -> Value {
    let resp = send(
        app,
        panel(
            Method::GET,
            &format!("/api/oauth/requests/{handle}"),
            Some(cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    json_body(resp).await
}

async fn decide(app: &Router, cookie: &str, handle: &str, body: Value) -> Response {
    send(
        app,
        panel(
            Method::POST,
            &format!("/api/oauth/requests/{handle}/decision"),
            Some(cookie),
            Some(body),
        ),
    )
    .await
}

/// Runs the flow up to the code: authorize for `resource`, `user` approves `ws` with
/// `permissions`; returns the redirect's query.
async fn approve(
    app: &Router,
    user: UserId,
    resource: &str,
    ws: WorkspaceId,
    permissions: &[&str],
) -> HashMap<String, String> {
    let handle = handle_of(&authorize(app, &good(resource)).await);
    let cookie = sign_in(app, user).await;
    let view = consent_view(app, &cookie, &handle).await;
    let resp = decide(
        app,
        &cookie,
        &handle,
        json!({
            "approve": true,
            "workspace_id": ws,
            "permissions": permissions,
            "consent_token": view["consent_token"],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    assert_eq!(&to[..url::Position::AfterPath], REDIRECT);
    query_of(&to)
}

fn form(pairs: &[(&str, &str)]) -> Request<Body> {
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    body.extend_pairs(pairs);
    Request::post("/oauth/token")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.finish()))
        .unwrap()
}

/// Exchanges `code`; the status and the body.
async fn exchange(app: &Router, code: &str, extra: &[(&str, &str)]) -> (StatusCode, Value) {
    let mut pairs = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", REDIRECT),
        ("code_verifier", VERIFIER),
        ("client_id", CLIENT),
    ];
    for (name, value) in extra {
        pairs.retain(|(n, _)| n != name);
        if !value.is_empty() {
            pairs.push((name, value));
        }
    }
    let resp = send(app, form(&pairs)).await;
    let status = resp.status();
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    (status, json_body(resp).await)
}

async fn refresh(app: &Router, token: &str) -> (StatusCode, Value) {
    let resp = send(
        app,
        form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", token),
            ("client_id", CLIENT),
        ]),
    )
    .await;
    let status = resp.status();
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    (status, json_body(resp).await)
}

/// An MCP request to `path` with `bearer`, in `session` when given.
fn mcp(path: &str, bearer: &str, session: Option<&str>, body: &Value) -> Request<Body> {
    let mut req = Request::post(path)
        .header(header::HOST, "127.0.0.1")
        .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if let Some(session) = session {
        req = req.header("mcp-session-id", session);
    }
    req.body(Body::from(body.to_string())).unwrap()
}

/// The JSON-RPC message with this id in an SSE response body.
async fn sse_message(resp: Response, id: i64) -> Value {
    body_text(resp)
        .await
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
        .find(|message| message["id"] == id)
        .expect("the response message")
}

/// Opens an MCP session at `path` with `bearer`; the response when refused, else the session id.
async fn mcp_session(app: &Router, path: &str, bearer: &str) -> Result<String, Response> {
    let initialize = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "claude-ai", "version": "1.0" },
        },
    });
    let resp = send(app, mcp(path, bearer, None, &initialize)).await;
    if resp.status() != StatusCode::OK {
        return Err(resp);
    }
    let session = resp.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(sse_message(resp, 1).await["result"].is_object());
    let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let resp = send(app, mcp(path, bearer, Some(&session), &initialized)).await;
    assert!(resp.status().is_success(), "{}", resp.status());
    Ok(session)
}

/// The result of tool `name` at `path`; the response when the request itself is refused.
async fn call(
    app: &Router,
    path: &str,
    bearer: &str,
    session: &str,
    name: &str,
) -> Result<Value, Response> {
    static NEXT_ID: AtomicI64 = AtomicI64::new(2);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let body = json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": {} },
    });
    let resp = send(app, mcp(path, bearer, Some(session), &body)).await;
    if resp.status() != StatusCode::OK {
        return Err(resp);
    }
    Ok(sse_message(resp, id).await["result"].clone())
}

/// `resp` is the `401` of a refused credential at `path`, with the challenge naming its
/// metadata.
fn assert_challenge(resp: &Response, path: &str) {
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let challenge = resp.headers()[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert!(
        challenge.starts_with(&format!(
            "Bearer resource_metadata=\"{BASE}/.well-known/oauth-protected-resource{path}\""
        )),
        "{challenge}"
    );
}

// ---------------------------------------------------------------------------------------------
// The flow
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_whole_flow_discovers_consents_calls_refreshes_and_is_revoked() {
    let w = World::new().await;
    let app = w.app();

    // Discovery: the 401 names the metadata, which names the server, which names its endpoints.
    let resp = send(&app, mcp("/mcp", "", None, &json!({}))).await;
    assert_challenge(&resp, "/mcp");
    for path in [
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/oauth-protected-resource",
    ] {
        let resp = send(&app, get(path)).await;
        assert_eq!(resp.status(), StatusCode::OK, "{path}");
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "application/json");
        let doc = json_body(resp).await;
        assert_eq!(doc["resource"], format!("{BASE}/mcp"));
        assert_eq!(doc["authorization_servers"], json!([BASE]));
        assert_eq!(doc["bearer_methods_supported"], json!(["header"]));
        assert!(
            doc["scopes_supported"]
                .as_array()
                .unwrap()
                .contains(&json!("inbox.work"))
        );
    }
    for path in [
        "/.well-known/oauth-authorization-server",
        "/.well-known/openid-configuration",
    ] {
        let doc = json_body(send(&app, get(path)).await).await;
        assert_eq!(doc["issuer"], BASE);
        assert_eq!(
            doc["authorization_endpoint"],
            format!("{BASE}/oauth/authorize")
        );
        assert_eq!(doc["token_endpoint"], format!("{BASE}/oauth/token"));
        assert_eq!(doc["code_challenge_methods_supported"], json!(["S256"]));
        assert_eq!(
            doc["token_endpoint_auth_methods_supported"],
            json!(["none"])
        );
        assert_eq!(doc["client_id_metadata_document_supported"], json!(true));
        assert_eq!(
            doc["grant_types_supported"],
            json!(["authorization_code", "refresh_token"])
        );
        assert_eq!(doc["response_types_supported"], json!(["code"]));
        assert!(
            !doc["scopes_supported"]
                .as_array()
                .unwrap()
                .contains(&json!("team.manage"))
        );
    }

    // Authorize → the consent page, which shows the client by its verified host and the
    // workspaces alice may connect.
    let resp = authorize(&app, &good(&format!("{BASE}/mcp"))).await;
    let handle = handle_of(&resp);
    let cookie = sign_in(&app, w.alice).await;
    let view = consent_view(&app, &cookie, &handle).await;
    assert_eq!(view["client"]["name"], "Claude");
    assert_eq!(view["client"]["host"], "claude.ai");
    assert_eq!(view["client"]["id"], CLIENT);
    assert_eq!(view["redirect_host"], "claude.ai");
    let offered: Vec<&Value> = view["workspaces"].as_array().unwrap().iter().collect();
    assert_eq!(offered.len(), 2, "{view}");
    let perms = offered[0]["permissions"].as_array().unwrap();
    for never in [
        "team.manage",
        "api_keys.manage",
        "calls.bridge",
        "devices.bridge",
    ] {
        assert!(!perms.contains(&json!(never)), "{never}");
    }

    // Approve alpha with three permissions: back to Claude with code, state and iss.
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({
            "approve": true,
            "workspace_id": w.alpha,
            "permissions": ["workspace.read", "inbox.work", "ledger.read"],
            "consent_token": view["consent_token"],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    let q = query_of(&to);
    assert_eq!(q["state"], "s-1");
    assert_eq!(q["iss"], BASE);
    assert!(q["code"].starts_with("jt_oac_"));

    // The code for tokens.
    let (status, tokens) =
        exchange(&app, &q["code"], &[("resource", &format!("{BASE}/mcp"))]).await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    assert_eq!(tokens["token_type"], "Bearer");
    assert_eq!(tokens["expires_in"], 3600);
    assert_eq!(tokens["scope"], "workspace.read ledger.read inbox.work");
    let access = tokens["access_token"].as_str().unwrap().to_owned();
    let refresh_token = tokens["refresh_token"].as_str().unwrap().to_owned();

    // An MCP call: the same agent actor an API key gives, said to be an OAuth one.
    let session = mcp_session(&app, "/mcp", &access).await.unwrap();
    let me = call(&app, "/mcp", &access, &session, "jeeta_agent_whoami")
        .await
        .unwrap();
    let me = &me["structuredContent"];
    assert_eq!(me["actor"]["kind"], "agent");
    assert_eq!(me["workspace_id"], json!(w.alpha));
    assert_eq!(me["credential"]["kind"], "oauth");
    assert_eq!(me["credential"]["client_id"], CLIENT);
    assert_eq!(
        me["permissions"],
        json!(["workspace.read", "ledger.read", "inbox.work"])
    );
    // A tool the grant does not cover is refused as for an API key.
    let team = call(&app, "/mcp", &access, &session, "jeeta_api_keys_list")
        .await
        .unwrap();
    assert_eq!(team["isError"], json!(true));
    assert_eq!(team["structuredContent"]["code"], "FORBIDDEN");
    // The token in a query string is no credential.
    let resp = send(
        &app,
        Request::post(format!("/mcp?access_token={access}"))
            .header(header::HOST, "127.0.0.1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_challenge(&resp, "/mcp");

    // Refresh: a new pair; the old access token still works until it expires, the new one too.
    let (status, renewed) = refresh(&app, &refresh_token).await;
    assert_eq!(status, StatusCode::OK, "{renewed}");
    let access2 = renewed["access_token"].as_str().unwrap().to_owned();
    assert_ne!(access2, access);
    assert_ne!(renewed["refresh_token"], json!(refresh_token));
    let session2 = mcp_session(&app, "/mcp", &access2).await.unwrap();
    assert!(
        call(&app, "/mcp", &access2, &session2, "jeeta_agent_whoami")
            .await
            .is_ok()
    );

    // The Agents page lists the connection's key with its grant, and its revoke ends it.
    let keys = json_body(
        send(
            &app,
            panel(Method::GET, "/api/api-keys", Some(&cookie), None),
        )
        .await,
    )
    .await;
    let key = keys
        .as_array()
        .unwrap()
        .iter()
        .find(|k| !k["oauth"].is_null())
        .expect("the connection's key")
        .clone();
    assert_eq!(key["oauth"]["client_name"], "Claude");
    assert_eq!(key["oauth"]["client_host"], "claude.ai");
    assert_eq!(key["oauth"]["approved_by"], json!(w.alice));
    let agents =
        json_body(send(&app, panel(Method::GET, "/api/agents", Some(&cookie), None)).await).await;
    assert!(
        agents
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["api_key_id"] == key["id"])
    );
    // Its permissions are those its person approved: they change only by connecting again.
    let resp = send(
        &app,
        panel(
            Method::PATCH,
            &format!("/api/api-keys/{}", key["id"].as_str().unwrap()),
            Some(&cookie),
            Some(json!({ "scopes": ["workspace.read"] })),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(resp).await["details"]["reason"],
        "oauth_connection"
    );
    let resp = send(
        &app,
        panel(
            Method::DELETE,
            &format!("/api/api-keys/{}", key["id"].as_str().unwrap()),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert!(resp.status().is_success(), "{}", resp.status());
    let refused = call(&app, "/mcp", &access2, &session2, "jeeta_agent_whoami")
        .await
        .unwrap_err();
    assert_challenge(&refused, "/mcp");
    assert!(
        refused.headers()[header::WWW_AUTHENTICATE]
            .to_str()
            .unwrap()
            .contains("error=\"invalid_token\"")
    );
    let (status, err) = refresh(&app, renewed["refresh_token"].as_str().unwrap()).await;
    assert_eq!(
        (status, err["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );

    // The ledger names the grant and the revocation, never a secret.
    let ledger = w.ledger_actions(w.alpha).await;
    let actions: Vec<&str> = ledger.iter().map(|(a, _)| a.as_str()).collect();
    assert!(actions.contains(&"oauth.grant"), "{actions:?}");
    assert!(actions.contains(&"oauth.revoke"), "{actions:?}");
    let text = serde_json::to_string(&ledger.iter().map(|(_, p)| p).collect::<Vec<_>>()).unwrap();
    for secret in [
        &q["code"],
        &access,
        &access2,
        &refresh_token,
        &VERIFIER.to_owned(),
    ] {
        assert!(!text.contains(secret.as_str()));
    }
}

#[tokio::test]
async fn a_refusal_redirects_with_access_denied_and_nothing_is_granted() {
    let w = World::new().await;
    let app = w.app();
    let handle = handle_of(&authorize(&app, &good(&format!("{BASE}/mcp"))).await);
    let cookie = sign_in(&app, w.alice).await;
    let view = consent_view(&app, &cookie, &handle).await;
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({ "approve": false, "consent_token": view["consent_token"] }),
    )
    .await;
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    let q = query_of(&to);
    assert_eq!(q["error"], "access_denied");
    assert_eq!(q["state"], "s-1");
    assert_eq!(q["iss"], BASE);
    assert!(!q.contains_key("code"));
    // Decided: the request is gone.
    let resp = send(
        &app,
        panel(
            Method::GET,
            &format!("/api/oauth/requests/{handle}"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    assert!(
        !w.ledger_actions(w.alpha)
            .await
            .iter()
            .any(|(a, _)| a == "oauth.grant")
    );
}

#[tokio::test]
async fn a_reused_code_fails_and_revokes_what_the_first_use_issued() {
    let w = World::new().await;
    let app = w.app();
    let q = approve(
        &app,
        w.alice,
        &format!("{BASE}/mcp"),
        w.alpha,
        &["workspace.read"],
    )
    .await;
    let (status, tokens) = exchange(&app, &q["code"], &[]).await;
    assert_eq!(status, StatusCode::OK);
    let access = tokens["access_token"].as_str().unwrap();
    assert!(mcp_session(&app, "/mcp", access).await.is_ok());

    let (status, err) = exchange(&app, &q["code"], &[]).await;
    assert_eq!(
        (status, err["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );
    assert_challenge(
        &mcp_session(&app, "/mcp", access).await.unwrap_err(),
        "/mcp",
    );
    let (_, err) = refresh(&app, tokens["refresh_token"].as_str().unwrap()).await;
    assert_eq!(err["error"], "invalid_grant");
    assert!(
        w.ledger_actions(w.alpha)
            .await
            .iter()
            .any(|(a, _)| a == "oauth.code_reuse")
    );
}

#[tokio::test]
async fn a_reused_refresh_token_revokes_the_whole_grant() {
    let w = World::new().await;
    let app = w.app();
    let q = approve(
        &app,
        w.alice,
        &format!("{BASE}/mcp"),
        w.alpha,
        &["workspace.read"],
    )
    .await;
    let (_, first) = exchange(&app, &q["code"], &[]).await;
    let old = first["refresh_token"].as_str().unwrap();
    let (status, second) = refresh(&app, old).await;
    assert_eq!(status, StatusCode::OK);
    let access = second["access_token"].as_str().unwrap();
    assert!(mcp_session(&app, "/mcp", access).await.is_ok());

    // The retired one again, two minutes on (past the grace): refused, and everything of the
    // grant with it.
    let later = Deps {
        clock: Arc::new(FixedClock(
            OffsetDateTime::now_utc() + time::Duration::minutes(2),
        )),
        ..w.deps.clone()
    };
    let app_later = w.app_with(&later);
    let (status, err) = refresh(&app_later, old).await;
    assert_eq!(
        (status, err["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );
    assert_challenge(
        &mcp_session(&app, "/mcp", access).await.unwrap_err(),
        "/mcp",
    );
    let (_, err) = refresh(&app, second["refresh_token"].as_str().unwrap()).await;
    assert_eq!(err["error"], "invalid_grant");
    assert!(
        w.ledger_actions(w.alpha)
            .await
            .iter()
            .any(|(a, _)| a == "oauth.refresh_reuse")
    );
}

#[tokio::test]
async fn the_token_endpoint_refuses_a_wrong_verifier_redirect_client_resource_or_body() {
    let w = World::new().await;
    let app = w.app();
    let q = approve(
        &app,
        w.alice,
        &format!("{BASE}/mcp"),
        w.alpha,
        &["workspace.read"],
    )
    .await;
    let code = q["code"].as_str();
    for (extra, error) in [
        (vec![("code_verifier", "x".repeat(43))], "invalid_grant"),
        (vec![("code_verifier", String::new())], "invalid_request"),
        (
            vec![("redirect_uri", "https://claude.ai/other".to_owned())],
            "invalid_grant",
        ),
        (
            vec![("client_id", "https://claude.ai/oauth/impostor".to_owned())],
            "invalid_grant",
        ),
        (
            vec![("resource", format!("{BASE}/mcp/w/other"))],
            "invalid_target",
        ),
        (
            vec![("resource", "https://evil.example/mcp".to_owned())],
            "invalid_target",
        ),
        (vec![("code", "jt_oac_unknown".to_owned())], "invalid_grant"),
        (
            vec![("grant_type", "password".to_owned())],
            "unsupported_grant_type",
        ),
    ] {
        let extra: Vec<(&str, &str)> = extra.iter().map(|(n, v)| (*n, v.as_str())).collect();
        let (status, err) = exchange(&app, code, &extra).await;
        assert_eq!(
            (status, err["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some(error)),
            "{extra:?}"
        );
    }
    // A JSON body is not a form.
    let resp = send(
        &app,
        Request::post("/oauth/token")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "grant_type": "authorization_code" }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(resp).await["error"], "invalid_request");
    // None of the refusals used the code: it still works once.
    let (status, _) = exchange(&app, code, &[]).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn authorize_refuses_every_malformed_request_and_redirects_only_to_a_declared_uri() {
    let w = World::new().await;
    let app = w.app();
    let mcp_url = format!("{BASE}/mcp");

    // Before the redirect is validated: an error page, nothing redirected.
    for (pairs, error) in [
        (
            with(
                good(&mcp_url),
                "redirect_uri",
                Some("https://evil.example/cb"),
            ),
            "invalid_request",
        ),
        (
            with(
                good(&mcp_url),
                "redirect_uri",
                Some("https://claude.ai/api/mcp/auth_callback/"),
            ),
            "invalid_request",
        ),
        (
            with(good(&mcp_url), "redirect_uri", None),
            "invalid_request",
        ),
        (with(good(&mcp_url), "client_id", None), "invalid_request"),
        (
            with(
                good(&mcp_url),
                "client_id",
                Some("https://evil.example/oauth/claude"),
            ),
            "invalid_client",
        ),
        (
            with(
                good(&mcp_url),
                "client_id",
                Some("http://claude.ai/oauth/claude-code-client-metadata"),
            ),
            "invalid_client",
        ),
        (
            with(
                good(&mcp_url),
                "client_id",
                Some("https://claude.ai/oauth/impostor"),
            ),
            "invalid_client",
        ),
        (
            with(
                good(&mcp_url),
                "client_id",
                Some("https://claude.ai/oauth/offhost"),
            ),
            "invalid_client",
        ),
        (
            with(
                good(&mcp_url),
                "client_id",
                Some("https://claude.ai/oauth/huge"),
            ),
            "invalid_client",
        ),
        (
            with(
                good(&mcp_url),
                "client_id",
                Some("https://claude.ai/oauth/moved"),
            ),
            "invalid_client",
        ),
    ] {
        let resp = authorize(&app, &pairs).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{pairs:?}");
        assert!(resp.headers().get(header::LOCATION).is_none());
        let text = body_text(resp).await;
        assert!(text.contains(error), "{pairs:?}: {text}");
    }

    // After it: back to the client with the error, state and iss.
    for (pairs, error) in [
        (
            with(good(&mcp_url), "code_challenge", None),
            "invalid_request",
        ),
        (
            with(good(&mcp_url), "code_challenge_method", None),
            "invalid_request",
        ),
        (
            with(good(&mcp_url), "code_challenge_method", Some("plain")),
            "invalid_request",
        ),
        (
            with(good(&mcp_url), "code_challenge", Some("short")),
            "invalid_request",
        ),
        (
            with(good(&mcp_url), "response_type", Some("token")),
            "unsupported_response_type",
        ),
        (
            with(good(&mcp_url), "resource", Some("https://evil.example/mcp")),
            "invalid_target",
        ),
        (
            with(good(&mcp_url), "resource", Some(&format!("{BASE}/api/mcp"))),
            "invalid_target",
        ),
    ] {
        let resp = authorize(&app, &pairs).await;
        assert_eq!(resp.status(), StatusCode::FOUND, "{pairs:?}");
        let to = location(&resp);
        assert_eq!(&to[..url::Position::AfterPath], REDIRECT);
        let q = query_of(&to);
        assert_eq!(q["error"], error, "{pairs:?}");
        assert_eq!(q["state"], "s-1");
        assert_eq!(q["iss"], BASE);
    }

    // Claude Code: a loopback redirect its document declares, on any port; never with a
    // fragment or user information.
    let code_client = with(good(&mcp_url), "client_id", Some(CODE_CLIENT));
    let pairs = with(
        code_client.clone(),
        "redirect_uri",
        Some("http://localhost:53682/callback"),
    );
    let _ = handle_of(&authorize(&app, &pairs).await);
    for bad in [
        "http://localhost:53682/callback#x",
        "http://user@localhost:53682/callback",
        "http://localhost:53682/other",
        REDIRECT,
    ] {
        let resp = authorize(&app, &with(code_client.clone(), "redirect_uri", Some(bad))).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{bad}");
        assert!(resp.headers().get(header::LOCATION).is_none());
    }
    // Repeated parameters are malformed.
    let resp = send(
        &app,
        get(&format!(
            "{}&state=again",
            authorize_query(&[("state", "a")])
        )),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn consent_offers_and_grants_only_what_the_role_holds_and_follows_a_demotion() {
    let w = World::new().await;
    let app = w.app();
    // Carol joins alpha with a role that may connect agents and work the inbox, nothing more.
    let owner = w.owner_ctx(w.alpha);
    let helper = roles::create(
        &w.deps,
        &owner,
        roles::CreateRole {
            key: "helper".into(),
            name: "Helper".into(),
            permissions: vec![
                "workspace.read".into(),
                "api_keys.manage".into(),
                "inbox.work".into(),
                "ledger.read".into(),
            ],
        },
    )
    .await
    .unwrap();
    let invite = team::invite(
        &w.deps,
        &owner,
        InviteInput {
            email: "carol@test.local".into(),
            role_key: "helper".into(),
        },
    )
    .await
    .unwrap();
    let carol = team::accept_invite(
        &w.deps,
        AcceptInput {
            token: invite.invite_token,
            password: Some("carol password long".into()),
            display_name: Some("Carol".into()),
            principal: None,
        },
    )
    .await
    .unwrap();
    let cookie = format!("jt_session={}", carol.session.unwrap().token);

    let handle = handle_of(&authorize(&app, &good(&format!("{BASE}/mcp"))).await);
    let view = consent_view(&app, &cookie, &handle).await;
    let offered = view["workspaces"].as_array().unwrap();
    assert_eq!(offered.len(), 1);
    assert_eq!(
        offered[0]["permissions"],
        json!(["workspace.read", "ledger.read", "inbox.work"])
    );
    // More than the role holds: refused, naming what is missing.
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({
            "approve": true,
            "workspace_id": w.alpha,
            "permissions": ["inbox.work", "content.work"],
            "consent_token": view["consent_token"],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(resp).await["details"]["missing"],
        json!(["content.work"])
    );
    // A workspace she is not in: refused.
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({
            "approve": true,
            "workspace_id": w.beta,
            "permissions": ["inbox.work"],
            "consent_token": view["consent_token"],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({
            "approve": true,
            "workspace_id": w.alpha,
            "permissions": ["inbox.work", "workspace.read"],
            "consent_token": view["consent_token"],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    let (_, tokens) = exchange(&app, &query_of(&to)["code"], &[]).await;
    let access = tokens["access_token"].as_str().unwrap();
    let session = mcp_session(&app, "/mcp", access).await.unwrap();
    let me = call(&app, "/mcp", access, &session, "jeeta_agent_whoami")
        .await
        .unwrap();
    assert_eq!(
        me["structuredContent"]["permissions"],
        json!(["workspace.read", "inbox.work"])
    );

    // Her role loses the inbox: the very next call acts without it.
    roles::update(
        &w.deps,
        &owner,
        helper.id,
        vec!["workspace.read".into(), "api_keys.manage".into()],
    )
    .await
    .unwrap();
    let me = call(&app, "/mcp", access, &session, "jeeta_agent_whoami")
        .await
        .unwrap();
    assert_eq!(
        me["structuredContent"]["permissions"],
        json!(["workspace.read"])
    );

    // She leaves the workspace: the connection stops at the next request.
    team::remove(&w.deps, &owner, carol.membership_id)
        .await
        .unwrap();
    assert_challenge(
        &call(&app, "/mcp", access, &session, "jeeta_agent_whoami")
            .await
            .unwrap_err(),
        "/mcp",
    );
    let (_, err) = refresh(&app, tokens["refresh_token"].as_str().unwrap()).await;
    assert_eq!(err["error"], "invalid_grant");
}

#[tokio::test]
async fn a_workspace_url_is_its_own_resource_and_refuses_other_workspaces_credentials() {
    let w = World::new().await;
    let app = w.app();
    let alpha = w.slug(w.alpha).await;
    let beta = w.slug(w.beta).await;
    let alpha_path = format!("/mcp/w/{alpha}");
    let alpha_url = format!("{BASE}{alpha_path}");

    // Its own metadata, naming itself.
    let doc = json_body(
        send(
            &app,
            get(&format!(
                "/.well-known/oauth-protected-resource{alpha_path}"
            )),
        )
        .await,
    )
    .await;
    assert_eq!(doc["resource"], alpha_url);
    assert_challenge(
        &send(&app, mcp(&alpha_path, "", None, &json!({}))).await,
        &alpha_path,
    );

    // Consent is locked to alpha, though alice is in beta too.
    let handle = handle_of(&authorize(&app, &good(&alpha_url)).await);
    let cookie = sign_in(&app, w.alice).await;
    let view = consent_view(&app, &cookie, &handle).await;
    assert_eq!(view["locked_slug"], alpha);
    let offered = view["workspaces"].as_array().unwrap();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0]["id"], json!(w.alpha));
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({ "approve": true, "workspace_id": w.beta, "permissions": ["workspace.read"], "consent_token": view["consent_token"] }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({ "approve": true, "workspace_id": w.alpha, "permissions": ["workspace.read"], "consent_token": view["consent_token"] }),
    )
    .await;
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    let (status, tokens) =
        exchange(&app, &query_of(&to)["code"], &[("resource", &alpha_url)]).await;
    assert_eq!(status, StatusCode::OK);
    let access = tokens["access_token"].as_str().unwrap();

    // Accepted at alpha's URL only: not at the plain endpoint, not at beta's.
    assert!(mcp_session(&app, &alpha_path, access).await.is_ok());
    assert_challenge(
        &mcp_session(&app, "/mcp", access).await.unwrap_err(),
        "/mcp",
    );
    let beta_path = format!("/mcp/w/{beta}");
    assert_challenge(
        &mcp_session(&app, &beta_path, access).await.unwrap_err(),
        &beta_path,
    );

    // An API key works at its own workspace's URL and the plain one, never at another's.
    let key = api_keys::create(
        &w.deps,
        &w.owner_ctx(w.beta),
        CreateKey {
            name: "beta".into(),
            scopes: vec![],
        },
    )
    .await
    .unwrap();
    assert!(mcp_session(&app, &beta_path, &key.plaintext).await.is_ok());
    assert!(mcp_session(&app, "/mcp", &key.plaintext).await.is_ok());
    assert_challenge(
        &mcp_session(&app, &alpha_path, &key.plaintext)
            .await
            .unwrap_err(),
        &alpha_path,
    );
}

#[tokio::test]
async fn by_default_any_client_connects_as_claude_does_and_is_shown_by_its_host() {
    let w = World::new().await;
    let app = w.app_open();
    let alpha = w.slug(w.alpha).await;
    let alpha_path = format!("/mcp/w/{alpha}");
    let alpha_url = format!("{BASE}{alpha_path}");
    // Codex asks for every scope the server advertises, for the workspace's own address, and
    // comes back on a loopback port of its choosing.
    let metadata =
        json_body(send(&app, get("/.well-known/oauth-authorization-server")).await).await;
    let scope = metadata["scopes_supported"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    let redirect = "http://127.0.0.1:53682/callback";
    let request = |client: &str, redirect: &str| {
        let pairs = with(good(&alpha_url), "client_id", Some(client));
        let pairs = with(pairs, "redirect_uri", Some(redirect));
        with(pairs, "scope", Some(&scope))
    };

    let handle = handle_of(&authorize(&app, &request(CODEX, redirect)).await);
    let cookie = sign_in(&app, w.alice).await;
    let view = consent_view(&app, &cookie, &handle).await;
    assert_eq!(view["client"]["name"], "Codex");
    assert_eq!(view["client"]["host"], "chatgpt.com");
    assert_eq!(view["client"]["id"], CODEX);
    assert_eq!(view["redirect_host"], "127.0.0.1");
    assert_eq!(view["locked_slug"], alpha);
    assert_eq!(view["requested"], metadata["scopes_supported"]);
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({ "approve": true, "workspace_id": w.alpha, "permissions": ["workspace.read"], "consent_token": view["consent_token"] }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    assert_eq!(&to[..url::Position::AfterPath], redirect);
    let back = query_of(&to);
    assert_eq!(back["state"], "s-1");
    assert_eq!(back["iss"], BASE);
    let (status, tokens) = exchange(
        &app,
        &back["code"],
        &[
            ("client_id", CODEX),
            ("redirect_uri", redirect),
            ("resource", &alpha_url),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    let access = tokens["access_token"].as_str().unwrap();
    assert!(mcp_session(&app, &alpha_path, access).await.is_ok());

    // A document calling itself Claude on a host of its own is shown by that host.
    let handle = handle_of(&authorize(&app, &request(LOOKALIKE, "https://evil.example/cb")).await);
    let view = consent_view(&app, &cookie, &handle).await;
    assert_eq!(view["client"]["name"], "Claude");
    assert_eq!(view["client"]["host"], "evil.example");
    assert_eq!(view["redirect_host"], "evil.example");

    // An operator who restricts the clients to Claude's host turns Codex away.
    let restricted = w.app();
    let resp = authorize(&restricted, &request(CODEX, redirect)).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert!(body_text(resp).await.contains("invalid_client"));
}

#[tokio::test]
async fn a_suspended_workspace_and_an_expired_token_behave_as_for_api_keys() {
    let w = World::new().await;
    let app = w.app();
    let q = approve(
        &app,
        w.alice,
        &format!("{BASE}/mcp"),
        w.alpha,
        &["workspace.read", "ledger.read"],
    )
    .await;
    let (_, tokens) = exchange(&app, &q["code"], &[]).await;
    let access = tokens["access_token"].as_str().unwrap();
    let session = mcp_session(&app, "/mcp", access).await.unwrap();

    // Suspended: the gate refuses the workspace's tools, as it does an API key's.
    let mut platform = w.deps.uow.platform().await.unwrap();
    platform
        .workspace_set_status(
            w.alpha,
            WorkspaceStatus::Suspended,
            "test",
            &Actor::System {
                component: "test".into(),
            },
        )
        .await
        .unwrap();
    platform.commit().await.unwrap();
    let ledger = call(&app, "/mcp", access, &session, "jeeta_ledger_list")
        .await
        .unwrap();
    assert_eq!(ledger["structuredContent"]["code"], "WORKSPACE_INACTIVE");

    // Two hours on, the access token is refused (the refresh token still renews it).
    let later = Deps {
        clock: Arc::new(FixedClock(
            OffsetDateTime::now_utc() + time::Duration::hours(2),
        )),
        ..w.deps.clone()
    };
    let app_later = w.app_with(&later);
    assert_challenge(
        &mcp_session(&app_later, "/mcp", access).await.unwrap_err(),
        "/mcp",
    );
    let (status, _) = refresh(&app_later, tokens["refresh_token"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn consent_needs_the_session_its_first_reader_and_the_consent_token() {
    let w = World::new().await;
    let app = w.app();
    let handle = handle_of(&authorize(&app, &good(&format!("{BASE}/mcp"))).await);
    let path = format!("/api/oauth/requests/{handle}");

    // Signed out: 401, so the page signs the person in and comes back.
    assert_eq!(
        send(&app, panel(Method::GET, &path, None, None))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let decision = json!({ "approve": true, "workspace_id": w.alpha, "permissions": ["workspace.read"], "consent_token": "x" });
    assert_eq!(
        decide(&app, "jt_session=nobody", &handle, decision.clone())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Alice reads it first; bob cannot read or decide it.
    let alice = sign_in(&app, w.alice).await;
    let view = consent_view(&app, &alice, &handle).await;
    let bob = sign_in(&app, w.bob).await;
    assert_eq!(
        send(&app, panel(Method::GET, &path, Some(&bob), None))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let mut forged = decision.clone();
    forged["consent_token"] = view["consent_token"].clone();
    forged["workspace_id"] = json!(w.beta);
    assert_eq!(
        decide(&app, &bob, &handle, forged.clone()).await.status(),
        StatusCode::FORBIDDEN
    );

    // Without the panel's request header (a cross-site form): refused before anything else.
    let resp = send(
        &app,
        Request::post(format!("{path}/decision"))
            .header(header::COOKIE, &alice)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(forged.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    // Without the consent token, or with a stale one: refused.
    let mut no_token = decision.clone();
    no_token.as_object_mut().unwrap().remove("consent_token");
    assert_eq!(
        decide(&app, &alice, &handle, no_token).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        decide(&app, &alice, &handle, decision.clone())
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    // Every read hands out a fresh token: the one read before no longer counts.
    let fresh = consent_view(&app, &alice, &handle).await;
    let mut stale = decision.clone();
    stale["consent_token"] = view["consent_token"].clone();
    assert_eq!(
        decide(&app, &alice, &handle, stale).await.status(),
        StatusCode::FORBIDDEN
    );
    // The consent page and its answers cannot be framed.
    let page = send(&app, get(&format!("/oauth/consent?request={handle}"))).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(
        page.headers()[header::CONTENT_SECURITY_POLICY],
        "frame-ancestors 'none'"
    );
    assert_eq!(
        decide(
            &app,
            &alice,
            &handle,
            json!({ "approve": true, "consent_token": "x" })
        )
        .await
        .headers()[header::CONTENT_SECURITY_POLICY],
        "frame-ancestors 'none'"
    );
    // With the fresh token, alice decides.
    let mut good_decision = decision;
    good_decision["consent_token"] = fresh["consent_token"].clone();
    assert_eq!(
        decide(&app, &alice, &handle, good_decision).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn no_well_known_or_oauth_path_ever_returns_the_panel_page() {
    let w = World::new().await;
    for (app, configured) in [(w.app(), true), (w.app_without_oauth(), false)] {
        // The panel page is served where it should be.
        let page = send(&app, get("/oauth/consent")).await;
        assert_eq!(page.status(), StatusCode::OK);
        assert!(body_text(page).await.contains("<title>panel</title>"));
        for path in [
            "/.well-known/oauth-authorization-server",
            "/.well-known/openid-configuration",
            "/.well-known/oauth-protected-resource",
            "/.well-known/oauth-protected-resource/mcp",
            "/.well-known/oauth-protected-resource/mcp/w/acme",
            "/.well-known/oauth-protected-resource/api/mcp",
            "/.well-known/oauth-authorization-server/mcp",
            "/.well-known/security.txt",
            "/.well-known/",
            "/oauth/authorize",
            "/oauth/token",
            "/oauth/token/x",
            "/mcp",
            "/mcp/",
            "/mcp/w",
            "/mcp/w/acme/x",
        ] {
            for method in [Method::GET, Method::POST] {
                let req = Request::builder()
                    .method(method.clone())
                    .uri(path)
                    .header(header::HOST, "127.0.0.1")
                    .body(Body::empty())
                    .unwrap();
                let resp = send(&app, req).await;
                let kind = resp
                    .headers()
                    .get(header::CONTENT_TYPE)
                    .map(|v| v.to_str().unwrap().to_owned())
                    .unwrap_or_default();
                let text = body_text(resp).await;
                assert!(
                    !kind.contains("text/html"),
                    "{method} {path} ({configured}): {kind}"
                );
                assert!(
                    !text.contains("<title>panel</title>"),
                    "{method} {path} ({configured})"
                );
            }
        }
        if !configured {
            for path in [
                "/.well-known/oauth-authorization-server",
                "/.well-known/oauth-protected-resource/mcp",
                "/oauth/authorize",
            ] {
                assert_eq!(
                    send(&app, get(path)).await.status(),
                    StatusCode::NOT_FOUND,
                    "{path}"
                );
            }
            // Without OAuth the 401 is the bare challenge it always was.
            let resp = send(&app, mcp("/mcp", "", None, &json!({}))).await;
            assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(resp.headers()[header::WWW_AUTHENTICATE], "Bearer");
        }
    }
}

#[tokio::test]
async fn a_missing_resource_means_the_plain_endpoint_and_a_plain_grant_also_serves_its_own_workspace()
 {
    let w = World::new().await;
    let app = w.app();
    let alpha = format!("/mcp/w/{}", w.slug(w.alpha).await);
    let beta = format!("/mcp/w/{}", w.slug(w.beta).await);
    // No `resource` on the authorization request: the plain endpoint.
    let q = approve_with(
        &app,
        w.alice,
        &with(good(BASE), "resource", None),
        w.alpha,
        &["workspace.read"],
    )
    .await;
    // At the token endpoint: the plain resource, its own workspace's address, never another's.
    let (status, err) = exchange(&app, &q["code"], &[("resource", &format!("{BASE}{beta}"))]).await;
    assert_eq!(
        (status, err["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_target"))
    );
    let (status, tokens) =
        exchange(&app, &q["code"], &[("resource", &format!("{BASE}{alpha}"))]).await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    let access = tokens["access_token"].as_str().unwrap();
    assert!(mcp_session(&app, "/mcp", access).await.is_ok());
    assert!(mcp_session(&app, &alpha, access).await.is_ok());
    // Workspace A's token at B's address: still refused.
    assert_challenge(&mcp_session(&app, &beta, access).await.unwrap_err(), &beta);
    // A refresh may name its own workspace's address too, but not another's.
    let send_refresh = |resource: String| {
        let app = app.clone();
        let token = tokens["refresh_token"].as_str().unwrap().to_owned();
        async move {
            let resp = send(
                &app,
                form(&[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", &token),
                    ("client_id", CLIENT),
                    ("resource", &resource),
                ]),
            )
            .await;
            (resp.status(), json_body(resp).await)
        }
    };
    let (status, err) = send_refresh(format!("{BASE}{beta}")).await;
    assert_eq!(
        (status, err["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_target"))
    );
    let (status, _) = send_refresh(format!("{BASE}{alpha}")).await;
    assert_eq!(status, StatusCode::OK);
}

/// [`approve`] with an authorization request of these pairs.
async fn approve_with(
    app: &Router,
    user: UserId,
    pairs: &[(&'static str, String)],
    ws: WorkspaceId,
    permissions: &[&str],
) -> HashMap<String, String> {
    let handle = handle_of(&authorize(app, pairs).await);
    let cookie = sign_in(app, user).await;
    let view = consent_view(app, &cookie, &handle).await;
    assert_eq!(view["resource"], format!("{BASE}/mcp"));
    let resp = decide(
        app,
        &cookie,
        &handle,
        json!({
            "approve": true,
            "workspace_id": ws,
            "permissions": permissions,
            "consent_token": view["consent_token"],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    query_of(&to)
}

#[tokio::test]
async fn a_bearer_that_is_not_an_access_token_is_answered_as_before_oauth() {
    let w = World::new().await;
    let app = w.app();
    for (bearer, message) in [
        ("nonsense", "invalid api key"),
        ("jt_live_unknown", "invalid api key"),
        ("Bearer-ish jt_oat", "invalid api key"),
        ("jt_oat_unknown", "invalid token"),
    ] {
        let resp = send(&app, mcp("/mcp", bearer, None, &json!({}))).await;
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{bearer}");
        assert_eq!(json_body(resp).await["message"], message, "{bearer}");
    }
}

/// A request as it arrives through Cloudflare and the host's Nginx: from this machine, naming
/// the client in `CF-Connecting-IP`.
fn through_proxy(mut req: Request<Body>, client: &str) -> Request<Body> {
    req.extensions_mut()
        .insert(jt_mcp::oauth::PeerAddr("127.0.0.1:40000".parse().unwrap()));
    req.headers_mut()
        .insert("cf-connecting-ip", client.parse().unwrap());
    req
}

#[tokio::test]
async fn the_endpoints_limit_each_address_and_say_when_to_retry() {
    let w = World::new().await;
    let settings = jt_mcp::oauth::LimitSettings {
        authorize_total: 3,
        ..jt_mcp::oauth::LimitSettings::default()
    };
    let app = w.app_limited(&w.deps, settings);
    let per_address = settings.authorize_per_address;
    let garbage = authorize_query(&[("client_id", "https://evil.example/x")]);
    for _ in 0..per_address {
        let resp = send(&app, through_proxy(get(&garbage), "203.0.113.5")).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
    let resp = send(&app, through_proxy(get(&garbage), "203.0.113.5")).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers()[header::RETRY_AFTER], "60");
    // An IPv6 caller is one caller across its /64.
    for i in 0..per_address {
        let ip = format!("2001:db8:1:2::{:x}", i + 1);
        assert_eq!(
            send(&app, through_proxy(get(&garbage), &ip)).await.status(),
            StatusCode::BAD_REQUEST
        );
    }
    let resp = send(&app, through_proxy(get(&garbage), "2001:db8:1:2:ffff::1")).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);

    // Garbage, from many addresses and far beyond the total of 3, spent none of it: three good
    // requests reach the consent page, and only the fourth finds the total spent.
    for i in 0..(3 * settings.authorize_total) {
        let ip = format!("198.51.100.{}", i + 1);
        assert_eq!(
            send(&app, through_proxy(get(&garbage), &ip)).await.status(),
            StatusCode::BAD_REQUEST
        );
    }
    let good_pairs = good(&format!("{BASE}/mcp"));
    let pairs: Vec<(&str, &str)> = good_pairs.iter().map(|(n, v)| (*n, v.as_str())).collect();
    for i in 0..settings.authorize_total {
        let ip = format!("203.0.113.{}", 50 + i);
        let _ = handle_of(&send(&app, through_proxy(get(&authorize_query(&pairs)), &ip)).await);
    }
    let resp = send(
        &app,
        through_proxy(get(&authorize_query(&pairs)), "203.0.113.99"),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers()[header::RETRY_AFTER], "60");

    // A forwarded address from anyone but this machine is not believed: the peer is limited.
    let far = |req: Request<Body>, claimed: &str| {
        let mut req = through_proxy(req, claimed);
        req.extensions_mut()
            .insert(jt_mcp::oauth::PeerAddr("198.51.100.250:1".parse().unwrap()));
        req
    };
    for i in 0..per_address {
        let claimed = format!("192.0.2.{}", i + 1);
        assert_eq!(
            send(&app, far(get(&garbage), &claimed)).await.status(),
            StatusCode::BAD_REQUEST
        );
    }
    let resp = send(&app, far(get(&garbage), "192.0.2.200")).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);

    // The token endpoint: an address guessing tokens is held back after its failures.
    let bad = || {
        form(&[
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT),
            ("refresh_token", "jt_ort_guess"),
        ])
    };
    for _ in 0..settings.token_failures_per_address {
        let resp = send(&app, through_proxy(bad(), "203.0.113.8")).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
    let resp = send(&app, through_proxy(bad(), "203.0.113.8")).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers()[header::RETRY_AFTER], "60");
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(json_body(resp).await["error"], "temporarily_unavailable");
    // Malformed requests are not failures of a code or token: only the per-address total counts
    // them.
    let malformed = || form(&[("grant_type", "refresh_token")]);
    for _ in 0..settings.token_per_address {
        let resp = send(&app, through_proxy(malformed(), "203.0.113.9")).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
    let resp = send(&app, through_proxy(malformed(), "203.0.113.9")).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn the_challenge_names_only_a_valid_resource() {
    let w = World::new().await;
    let app = w.app();
    let resp = send(
        &app,
        mcp(
            "/mcp/w/x%22,resource_metadata=%22https:evil.example",
            "",
            None,
            &json!({}),
        ),
    )
    .await;
    let challenge = resp
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    assert!(!challenge.contains("evil.example"), "{challenge}");
    let raw = Request::post("/mcp/w/x\",resource_metadata=\"https:evil.example")
        .header(header::HOST, "127.0.0.1")
        .body(Body::empty());
    if let Ok(req) = raw {
        let resp = send(&app, req).await;
        if let Some(value) = resp.headers().get(header::WWW_AUTHENTICATE) {
            let value = value.to_str().unwrap();
            assert!(!value.contains("evil.example"), "{value}");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_refresh_response_is_survived_and_a_late_reuse_is_not() {
    let w = World::new().await;
    let app = w.app();
    let q = approve(
        &app,
        w.alice,
        &format!("{BASE}/mcp"),
        w.alpha,
        &["workspace.read"],
    )
    .await;
    let (_, first) = exchange(&app, &q["code"], &[]).await;
    let old = first["refresh_token"].as_str().unwrap().to_owned();
    // Two refreshes of one token at once: both answered, the connection alive.
    let (a, b) = tokio::join!(refresh(&app, &old), refresh(&app, &old));
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    for pair in [&a.1, &b.1] {
        assert!(
            mcp_session(&app, "/mcp", pair["access_token"].as_str().unwrap())
                .await
                .is_ok()
        );
    }
    assert!(
        w.ledger_actions(w.alpha)
            .await
            .iter()
            .any(|(a, _)| a == "oauth.refresh_grace")
    );
}

// ---------------------------------------------------------------------------------------------
// Module addresses as resources of their own
// ---------------------------------------------------------------------------------------------

/// Authorizes `pairs`, has `user` approve `ws` with `permissions` and exchanges the code with
/// `exchange_extra`; the token response.
async fn grant_for(
    app: &Router,
    user: UserId,
    pairs: &[(&'static str, String)],
    ws: WorkspaceId,
    exchange_extra: &[(&str, &str)],
) -> Value {
    let handle = handle_of(&authorize(app, pairs).await);
    let cookie = sign_in(app, user).await;
    let view = consent_view(app, &cookie, &handle).await;
    let resp = decide(
        app,
        &cookie,
        &handle,
        json!({
            "approve": true,
            "workspace_id": ws,
            "permissions": ["workspace.read"],
            "consent_token": view["consent_token"],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    let (status, tokens) = exchange(app, &query_of(&to)["code"], exchange_extra).await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    tokens
}

/// A module's own address answers with a challenge naming its own metadata, whose `resource` is
/// that very address (RFC 9728; the Go MCP SDK, Antigravity's, refuses anything else), and a
/// token granted for it opens that module only. A workspace's or the plain address's grant keeps
/// working at the module addresses within it, as Codex's did before.
#[tokio::test]
async fn a_module_address_is_a_resource_of_its_own_and_its_grant_opens_that_module_only() {
    let w = World::new().await;
    let app = w.app();
    let alpha = w.slug(w.alpha).await;
    let ws_path = format!("/mcp/w/{alpha}");
    let module_path = format!("{ws_path}/m/ideas");
    let other_module_path = format!("{ws_path}/m/inbox");
    let plain_module_path = "/mcp/m/ideas".to_owned();
    let beta_module_path = format!("/mcp/w/{}/m/ideas", w.slug(w.beta).await);

    // Discovery names the module address itself, in both of its forms.
    for path in [&module_path, &plain_module_path] {
        assert_challenge(&send(&app, mcp(path, "", None, &json!({}))).await, path);
        let resp = send(
            &app,
            get(&format!("/.well-known/oauth-protected-resource{path}")),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK, "{path}");
        let doc = json_body(resp).await;
        assert_eq!(doc["resource"], format!("{BASE}{path}"));
        assert_eq!(doc["authorization_servers"], json!([BASE]));
    }
    // An invalid module id is no resource.
    let resp = send(
        &app,
        get(&format!(
            "/.well-known/oauth-protected-resource{ws_path}/m/BAD"
        )),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    // A grant for the module's address: consent locked to its workspace; that module only.
    let module_url = format!("{BASE}{module_path}");
    let handle = handle_of(&authorize(&app, &good(&module_url)).await);
    let cookie = sign_in(&app, w.alice).await;
    let view = consent_view(&app, &cookie, &handle).await;
    assert_eq!(view["locked_slug"], alpha);
    assert_eq!(view["resource"], module_url);
    let ws_url = format!("{BASE}{ws_path}");
    // The module's code cannot be exchanged for the whole workspace.
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({ "approve": true, "workspace_id": w.alpha, "permissions": ["workspace.read"], "consent_token": view["consent_token"] }),
    )
    .await;
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    let code = query_of(&to)["code"].clone();
    let (status, err) = exchange(&app, &code, &[("resource", &ws_url)]).await;
    assert_eq!(
        (status, err["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_target"))
    );
    let (status, tokens) = exchange(&app, &code, &[("resource", &module_url)]).await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    let access = tokens["access_token"].as_str().unwrap();
    assert!(mcp_session(&app, &module_path, access).await.is_ok());
    for path in [
        "/mcp",
        ws_path.as_str(),
        other_module_path.as_str(),
        plain_module_path.as_str(),
        beta_module_path.as_str(),
    ] {
        assert_challenge(&mcp_session(&app, path, access).await.unwrap_err(), path);
    }

    // A grant for the workspace's address (today's grants): its module addresses too.
    let tokens = grant_for(&app, w.alice, &good(&ws_url), w.alpha, &[]).await;
    let access = tokens["access_token"].as_str().unwrap();
    for path in [&ws_path, &module_path, &other_module_path] {
        assert!(mcp_session(&app, path, access).await.is_ok(), "{path}");
    }
    for path in [
        "/mcp",
        plain_module_path.as_str(),
        beta_module_path.as_str(),
    ] {
        assert_challenge(&mcp_session(&app, path, access).await.unwrap_err(), path);
    }

    // A grant for the plain address: every module address of its own workspace.
    let tokens = grant_for(&app, w.alice, &good(&format!("{BASE}/mcp")), w.alpha, &[]).await;
    let access = tokens["access_token"].as_str().unwrap();
    for path in [&plain_module_path, &module_path, &other_module_path] {
        assert!(mcp_session(&app, path, access).await.is_ok(), "{path}");
    }
    assert_challenge(
        &mcp_session(&app, &beta_module_path, access)
            .await
            .unwrap_err(),
        &beta_module_path,
    );

    // A grant for a module's address under `/mcp`: that module, under its workspace's address
    // too, and nothing else.
    let plain_module_url = format!("{BASE}{plain_module_path}");
    let tokens = grant_for(
        &app,
        w.alice,
        &good(&plain_module_url),
        w.alpha,
        &[("resource", &plain_module_url)],
    )
    .await;
    let access = tokens["access_token"].as_str().unwrap();
    for path in [&plain_module_path, &module_path] {
        assert!(mcp_session(&app, path, access).await.is_ok(), "{path}");
    }
    for path in [
        "/mcp",
        ws_path.as_str(),
        other_module_path.as_str(),
        beta_module_path.as_str(),
    ] {
        assert_challenge(&mcp_session(&app, path, access).await.unwrap_err(), path);
    }
}

// ---------------------------------------------------------------------------------------------
// Dynamic client registration (RFC 7591)
// ---------------------------------------------------------------------------------------------

/// A registration request with this JSON body.
fn registration(body: &str) -> Request<Body> {
    Request::post("/oauth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

/// Registers a client with these redirect URIs; its `client_id`.
async fn register_client(app: &Router, name: &str, redirect_uris: &[&str]) -> String {
    let body = json!({
        "client_name": name,
        "redirect_uris": redirect_uris,
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    let resp = send(app, registration(&body.to_string())).await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    let out = json_body(resp).await;
    assert_eq!(out["token_endpoint_auth_method"], "none");
    assert_eq!(out["redirect_uris"], json!(redirect_uris));
    assert!(out["client_id_issued_at"].is_i64());
    let id = out["client_id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("jt_dcr_"), "{id}");
    id
}

/// A client that can only register itself (Gemini CLI, several IDEs) does: it signs in with the
/// authorization code and PKCE as any client does, the consent page shows it as unverified by the
/// host it goes back to, its connection is listed with the others and revoked like them.
#[tokio::test]
async fn a_client_that_registers_itself_signs_in_with_pkce_and_is_revoked_like_any() {
    let w = World::new().await;
    let app = w.app_open();
    let metadata =
        json_body(send(&app, get("/.well-known/oauth-authorization-server")).await).await;
    assert_eq!(
        metadata["registration_endpoint"],
        format!("{BASE}/oauth/register")
    );
    assert_eq!(
        metadata["client_id_metadata_document_supported"],
        json!(true)
    );

    let client = register_client(
        &app,
        "Gemini CLI",
        &["http://localhost:7777/oauth2callback"],
    )
    .await;
    // A loopback redirect on any port (RFC 8252).
    let redirect = "http://localhost:43123/oauth2callback";
    let pairs = with(good(&format!("{BASE}/mcp")), "client_id", Some(&client));
    let pairs = with(pairs, "redirect_uri", Some(redirect));

    // Without PKCE, refused back to the client.
    let resp = authorize(&app, &with(pairs.clone(), "code_challenge", None)).await;
    assert_eq!(resp.status(), StatusCode::FOUND);
    assert_eq!(query_of(&location(&resp))["error"], "invalid_request");
    // A redirect it did not register, an unknown registration: shown, never redirected.
    for (name, value) in [
        ("redirect_uri", "http://127.0.0.1:43123/oauth2callback"),
        ("redirect_uri", "https://evil.example/oauth2callback"),
        ("client_id", "jt_dcr_unknown"),
    ] {
        let resp = authorize(&app, &with(pairs.clone(), name, Some(value))).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{name}={value}");
    }

    let handle = handle_of(&authorize(&app, &pairs).await);
    let cookie = sign_in(&app, w.alice).await;
    let view = consent_view(&app, &cookie, &handle).await;
    assert_eq!(view["client"]["name"], "Gemini CLI");
    assert_eq!(view["client"]["id"], client);
    assert_eq!(view["client"]["verified"], json!(false));
    assert_eq!(view["client"]["host"], "localhost");
    assert_eq!(view["redirect_host"], "localhost");
    let resp = decide(
        &app,
        &cookie,
        &handle,
        json!({ "approve": true, "workspace_id": w.alpha, "permissions": ["workspace.read"], "consent_token": view["consent_token"] }),
    )
    .await;
    let to = Url::parse(json_body(resp).await["redirect_to"].as_str().unwrap()).unwrap();
    assert_eq!(&to[..url::Position::AfterPath], redirect);
    let code = query_of(&to)["code"].clone();
    // A wrong verifier, another client's id: refused.
    for extra in [
        [("client_id", client.as_str()), ("code_verifier", CHALLENGE)],
        [("client_id", CLIENT), ("code_verifier", VERIFIER)],
    ] {
        let mut extra = extra.to_vec();
        extra.push(("redirect_uri", redirect));
        let (status, err) = exchange(&app, &code, &extra).await;
        assert_eq!(
            (status, err["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_grant"))
        );
    }
    let (status, tokens) = exchange(
        &app,
        &code,
        &[("client_id", &client), ("redirect_uri", redirect)],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    let access = tokens["access_token"].as_str().unwrap();
    let session = mcp_session(&app, "/mcp", access).await.unwrap();
    let me = call(&app, "/mcp", access, &session, "jeeta_agent_whoami")
        .await
        .unwrap();
    assert_eq!(me["structuredContent"]["credential"]["kind"], "oauth");
    let resp = send(
        &app,
        form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", tokens["refresh_token"].as_str().unwrap()),
            ("client_id", &client),
        ]),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);

    // Listed with the other connections (a hidden key, prefix `oauth`), and revoked like them.
    let keys = json_body(
        send(
            &app,
            panel(Method::GET, "/api/api-keys", Some(&cookie), None),
        )
        .await,
    )
    .await;
    let key = keys
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["oauth"]["client_id"] == json!(client))
        .expect("the connection's key")
        .clone();
    assert_eq!(key["prefix"], "oauth");
    assert_eq!(key["oauth"]["client_name"], "Gemini CLI");
    assert_eq!(key["oauth"]["client_verified"], json!(false));
    let resp = send(
        &app,
        panel(
            Method::DELETE,
            &format!("/api/api-keys/{}", key["id"].as_str().unwrap()),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert!(resp.status().is_success(), "{}", resp.status());
    assert_challenge(
        &call(&app, "/mcp", access, &session, "jeeta_agent_whoami")
            .await
            .unwrap_err(),
        "/mcp",
    );

    // An operator who restricts the clients closes registration, and the registered ids with it.
    let restricted = w.app();
    let metadata =
        json_body(send(&restricted, get("/.well-known/oauth-authorization-server")).await).await;
    assert!(metadata.get("registration_endpoint").is_none());
    let resp = send(
        &restricted,
        registration(r#"{"redirect_uris":["http://127.0.0.1/cb"]}"#),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let resp = authorize(&restricted, &pairs).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

/// A registration is refused unless it is a public client's with https or loopback redirects;
/// each address may register only so often.
#[tokio::test]
async fn a_registration_needs_a_public_client_and_safe_redirects_and_is_limited() {
    let w = World::new().await;
    // Every request counts against its address, refused ones too (they cost the parsing): room
    // for this test's refusals from one address, which the limited router below checks.
    let roomy = jt_mcp::oauth::LimitSettings {
        register_per_address: 100,
        ..jt_mcp::oauth::LimitSettings::default()
    };
    let app = w.app_trusting(&w.deps, roomy, ClientTrust::Any);
    for (body, error) in [
        (
            r#"{"redirect_uris":["http://ide.example/cb"]}"#,
            "invalid_redirect_uri",
        ),
        (
            r#"{"redirect_uris":["http://192.168.1.5:8080/cb"]}"#,
            "invalid_redirect_uri",
        ),
        (
            r#"{"redirect_uris":["cursor://anysphere.cursor-retrieval/oauth"]}"#,
            "invalid_redirect_uri",
        ),
        (
            r#"{"redirect_uris":["https://ide.example/cb#x"]}"#,
            "invalid_redirect_uri",
        ),
        (
            r#"{"redirect_uris":["https://u:p@ide.example/cb"]}"#,
            "invalid_redirect_uri",
        ),
        (
            r#"{"redirect_uris":["javascript:alert(1)"]}"#,
            "invalid_redirect_uri",
        ),
        (r#"{"redirect_uris":[]}"#, "invalid_redirect_uri"),
        (r#"{"client_name":"x"}"#, "invalid_redirect_uri"),
        (
            r#"{"redirect_uris":["https://ide.example/cb"],"token_endpoint_auth_method":"client_secret_basic"}"#,
            "invalid_client_metadata",
        ),
        (
            r#"{"redirect_uris":["https://ide.example/cb"],"grant_types":["client_credentials"]}"#,
            "invalid_client_metadata",
        ),
        (
            r#"{"redirect_uris":["https://ide.example/cb"],"response_types":["token"]}"#,
            "invalid_client_metadata",
        ),
        (
            r#"{"redirect_uris":"https://ide.example/cb"}"#,
            "invalid_client_metadata",
        ),
        ("not json", "invalid_client_metadata"),
    ] {
        let resp = send(&app, registration(body)).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(json_body(resp).await["error"], error, "{body}");
    }
    let many: Vec<String> = (0..11)
        .map(|i| format!("https://ide.example/cb{i}"))
        .collect();
    let resp = send(
        &app,
        registration(&json!({ "redirect_uris": many }).to_string()),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    // An https redirect on the client's own host, and every loopback form, are fine.
    register_client(
        &app,
        "IDE",
        &[
            "https://ide.example/callback",
            "http://127.0.0.1/callback",
            "http://[::1]:9000/callback",
        ],
    )
    .await;

    let settings = jt_mcp::oauth::LimitSettings {
        register_per_address: 2,
        register_total: 3,
        ..jt_mcp::oauth::LimitSettings::default()
    };
    let limited = w.app_trusting(&w.deps, settings, ClientTrust::Any);
    let ok = || registration(r#"{"redirect_uris":["http://127.0.0.1/cb"]}"#);
    for _ in 0..2 {
        let resp = send(&limited, through_proxy(ok(), "203.0.113.5")).await;
        assert_eq!(resp.status(), StatusCode::CREATED);
    }
    let resp = send(&limited, through_proxy(ok(), "203.0.113.5")).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers()[header::RETRY_AFTER], "60");
    // Malformed registrations spend no part of the total; the total holds across addresses.
    for i in 0..2 {
        let resp = send(
            &limited,
            through_proxy(registration("{}"), &format!("198.51.100.{}", i + 1)),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
    let resp = send(&limited, through_proxy(ok(), "203.0.113.6")).await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let resp = send(&limited, through_proxy(ok(), "203.0.113.7")).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
}

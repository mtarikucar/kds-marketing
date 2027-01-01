//! An agent's upload link end to end (`usecases::materials::upload_links`): the tool that issues it
//! over MCP, the `PUT /mcp/upload/<token>` that stores a file sent from the agent's own shell as
//! `jeeta_studio_file_upload` stores one, and what the link refuses: an expired, used or unknown
//! token (alike), bytes of another type, a body over the limit, a revoked key. Backed by a fresh
//! Postgres database and an in-memory file store.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use jt_app::ctx::Ctx;
use jt_app::gate::NoStrategyYet;
use jt_app::ports::LedgerFilter;
use jt_app::ports::files::UploadLinkRow;
use jt_app::std_impls::{RandTokenGen, SystemClock, UuidV7Gen};
use jt_app::usecases::api_keys::{self, CreateKey, KeyOut};
use jt_app::usecases::materials::upload_links::{
    self, FileUploadLinkInput, LINK_LIMIT, LINK_PREFIX, MAX_LIVE_LINKS_PER_KEY,
};
use jt_app::usecases::strategy::{NoChannelsYet, NoopArchivedHook};
use jt_app::usecases::{Deps, hash_token};
use jt_ledger::{Actor, LedgerEntry};
use jt_mcp::{McpState, http_service, registry};
use jt_pg::PgUnitOfWork;
use jt_tenancy::{SystemRole, UserId, WorkspaceId};
use jt_testkit::TestDb;
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{
    FakeAppConfig, PlainHasher, PlainSecretBox, RecordingTenantHosts, ScriptedRegistry,
};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation,
    ProtocolVersion,
};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt as _;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\ngenerated-image-bytes";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0not-a-png";

struct World {
    _db: TestDb,
    deps: Deps,
    ws: WorkspaceId,
    owner: UserId,
}

impl World {
    async fn new() -> World {
        World::with_apps(FakeAppConfig::default()).await
    }

    async fn with_apps(apps: FakeAppConfig) -> World {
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
            files: Arc::new(MemoryFiles::default()),
            transition_hook: Arc::new(jt_app::ports::studio::NoStrategyTransition),
            archived_hook: Arc::new(NoopArchivedHook),
            hosts: Arc::new(RecordingTenantHosts::new()),
            apps: Arc::new(apps),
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
        };
        let (ws, owner) = db.seed_workspace("alpha").await;
        World {
            _db: db,
            deps,
            ws,
            owner,
        }
    }

    fn state(&self) -> McpState {
        McpState::new(self.deps.clone(), Arc::new(NoStrategyYet))
    }

    fn owner_ctx(&self) -> Ctx {
        Ctx {
            workspace_id: self.ws,
            actor: Actor::Human {
                user_id: self.owner,
            },
            permissions: SystemRole::Owner.permissions(),
            role_key: Some("owner".into()),
            now: OffsetDateTime::now_utc(),
            agent_connection_id: None,
        }
    }

    async fn key(&self) -> KeyOut {
        api_keys::create(
            &self.deps,
            &self.owner_ctx(),
            CreateKey {
                name: "Agent".into(),
                scopes: vec![],
            },
        )
        .await
        .unwrap()
    }

    async fn entries(&self, action: &str) -> Vec<LedgerEntry> {
        let mut t = self.deps.uow.tenant(self.ws).await.unwrap();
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

    /// A link stored directly, for `token`, of the key's first connection, expiring at
    /// `expires_at`.
    async fn stored_link(&self, key: &KeyOut, token: &str, expires_at: OffsetDateTime) {
        let connection = {
            let mut t = self.deps.uow.tenant(self.ws).await.unwrap();
            t.agent_connections()
                .list()
                .await
                .unwrap()
                .into_iter()
                .find(|c| c.api_key_id == key.id)
                .expect("the key's connection")
                .id
        };
        let mut p = self.deps.uow.platform().await.unwrap();
        p.upload_link_insert(UploadLinkRow {
            id: uuid::Uuid::now_v7(),
            workspace_id: self.ws,
            token_hash: hash_token(token),
            api_key_id: key.id,
            connection_id: connection,
            request_key: "stored".into(),
            filename: "stored.png".into(),
            mime: "image/png".into(),
            created_at: expires_at - Duration::minutes(15),
            expires_at,
        })
        .await
        .unwrap();
        p.commit().await.unwrap();
    }

    async fn links(&self) -> u64 {
        let mut p = self.deps.uow.platform().await.unwrap();
        p.upload_links_live(
            self.key_ids().await[0],
            OffsetDateTime::now_utc() - Duration::days(1),
        )
        .await
        .unwrap()
    }

    async fn key_ids(&self) -> Vec<jt_tenancy::ApiKeyId> {
        let mut t = self.deps.uow.tenant(self.ws).await.unwrap();
        t.api_keys()
            .list()
            .await
            .unwrap()
            .into_iter()
            .map(|k| k.id)
            .collect()
    }
}

type Client = RunningService<RoleClient, ClientConfig>;

async fn serve(state: McpState) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = http_service(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}/mcp")
}

async fn connect(url: &str, key: &str) -> Client {
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("codex-cli", "1.0.0"),
    )
    .with_protocol_version(ProtocolVersion::V_2025_06_18)
    .serve(StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(url).auth_header(key),
    ))
    .await
    .expect("the client initialises")
}

async fn call(client: &Client, tool: &str, args: Value) -> CallToolResult {
    let Value::Object(map) = args else {
        panic!("arguments are an object")
    };
    client
        .call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(map))
        .await
        .expect("tools/call answers")
}

fn ok(result: &CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "{result:?}");
    result.structured_content.clone().expect("structured")
}

fn err(result: &CallToolResult) -> Value {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result.structured_content.clone().expect("structured")
}

/// A link for a PNG named `name` under `request_key`, asked for over MCP.
async fn link(client: &Client, request_key: &str, name: &str) -> Value {
    ok(&call(
        client,
        "jeeta_studio_file_upload_link",
        json!({"request_key":request_key,"filename":name,"mime":"image/png"}),
    )
    .await)
}

/// The path of an upload URL, as the router sees it.
fn path_of(upload_url: &Value) -> String {
    let url = url::Url::parse(upload_url.as_str().unwrap()).unwrap();
    assert_eq!(url.origin().ascii_serialization(), "https://panel.test");
    url.path().to_owned()
}

/// `PUT path` with `body` and no `Authorization`, optionally declaring `declared` as its length.
async fn put(
    state: &McpState,
    path: &str,
    body: Vec<u8>,
    declared: Option<u64>,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(Method::PUT)
        .uri(path)
        .header(header::CONTENT_TYPE, "image/png");
    if let Some(len) = declared {
        req = req.header(header::CONTENT_LENGTH, len);
    }
    let resp = http_service(state.clone())
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn the_tool_is_listed_with_its_schema_and_tells_when_to_use_it() {
    let tools = registry();
    let tool = tools
        .iter()
        .find(|t| t.name == "jeeta_studio_file_upload_link")
        .expect("the tool");
    assert_eq!(tool.use_case, "studio.file_upload_link");
    assert!(tool.description.ends_with("[risk: WRITE]"));
    for words in [
        "own machine",
        "PUT",
        "material_add",
        "bytes_base64",
        "source_url",
    ] {
        assert!(tool.description.contains(words), "{words}");
    }
    let upload = tools
        .iter()
        .find(|t| t.name == "jeeta_studio_file_upload")
        .unwrap();
    assert_eq!(upload.permissions, tool.permissions);
    assert!(upload.description.contains("jeeta_studio_file_upload_link"));
    for name in [
        "jeeta_studio_material_production_claim",
        "jeeta_studio_material_production_complete",
    ] {
        let t = tools.iter().find(|t| t.name == name).unwrap();
        assert!(
            t.description.contains("jeeta_studio_file_upload_link"),
            "{name}"
        );
    }
    let schema = serde_json::to_value(&tool.input_schema).unwrap();
    assert_eq!(
        schema["required"],
        json!(["request_key", "filename", "mime"])
    );
    assert_eq!(schema["additionalProperties"], json!(false));
    let mimes = schema["properties"]["mime"]["enum"].as_array().unwrap();
    assert!(mimes.contains(&json!("image/png")));
    assert!(!mimes.contains(&json!("video/quicktime")));
}

/// The production flow's storage step with no agent-specific code: a link over MCP, the file
/// from the agent's shell, the stored file answered as `file_upload` answers it, then the
/// library.
#[tokio::test]
async fn a_file_sent_to_its_link_is_stored_as_file_upload_stores_it() {
    let w = World::new().await;
    let key = w.key().await;
    let state = w.state();
    let url = serve(state.clone()).await;
    let client = connect(&url, &key.plaintext).await;

    let out = link(&client, "gen-1", "generated.png").await;
    assert_eq!(out["method"], "PUT");
    assert_eq!(out["max_bytes"], 25_000_000);
    assert_eq!(out["mime"], "image/png");
    let path = path_of(&out["upload_url"]);
    assert!(
        path.starts_with(&format!("/mcp/upload/{LINK_PREFIX}")),
        "{path}"
    );
    let token = path.trim_start_matches("/mcp/upload/");
    assert_eq!(
        out["example"],
        format!(
            "curl -sS -T '<path>' -H 'Content-Type: image/png' '{}'",
            out["upload_url"].as_str().unwrap()
        )
    );
    let expires = OffsetDateTime::parse(
        out["expires_at"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    let ttl = expires - OffsetDateTime::now_utc();
    assert!(
        ttl > Duration::minutes(14) && ttl <= Duration::minutes(15),
        "{ttl}"
    );
    // Only the token's hash is kept.
    let mut p = w.deps.uow.platform().await.unwrap();
    assert!(p.upload_link_take(token).await.unwrap().is_none());
    drop(p);

    let (status, file) = put(&state, &path, PNG.to_vec(), Some(PNG.len() as u64)).await;
    assert_eq!(status, StatusCode::OK, "{file}");
    assert_eq!(file["mime"], "image/png");
    assert_eq!(file["filename"], "generated.png");
    assert_eq!(file["size_bytes"], PNG.len());
    assert_eq!(file["workspace_id"], json!(w.ws));
    let id = file["id"].as_str().unwrap().to_owned();

    // Ledgered as `file_upload` is, for the agent connection that asked for the link.
    let entries = w.entries("studio.file_upload").await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].payload["via"], "link");
    assert_eq!(entries[0].subject.as_ref().unwrap().id, id);
    let Actor::Agent { user_id, .. } = &entries[0].actor else {
        panic!("an agent's entry: {:?}", entries[0].actor)
    };
    assert_eq!(*user_id, w.owner);

    // Used once: the same link is gone, alike an unknown one.
    let (status, again) = put(&state, &path, PNG.to_vec(), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, unknown) = put(&state, "/mcp/upload/jt_upl_unknown", PNG.to_vec(), None).await;
    assert_eq!(again, unknown);
    assert_eq!(again["code"], "NOT_FOUND");
    let (status, malformed) = put(&state, "/mcp/upload/not-a-token", PNG.to_vec(), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(malformed, unknown);

    // A new link under the same key, the same file: the file stored the first time.
    let out = link(&client, "gen-1", "generated.png").await;
    let (status, replayed) = put(&state, &path_of(&out["upload_url"]), PNG.to_vec(), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replayed["id"], json!(id));
    assert_eq!(w.entries("studio.file_upload").await.len(), 1);

    // The agent goes on as after `file_upload`.
    let added = ok(&call(
        &client,
        "jeeta_studio_material_add",
        json!({"request_key":"m-1","file_id":id,"genel":true,
               "origin":{"kind":"ai_generated","generator":"codex"},"depicts":[]}),
    )
    .await);
    assert_eq!(added["material"]["file_id"], json!(id));
}

#[tokio::test]
async fn an_expired_link_is_gone_and_goes() {
    let w = World::new().await;
    let key = w.key().await;
    let state = w.state();
    let url = serve(state.clone()).await;
    let client = connect(&url, &key.plaintext).await;
    ok(&call(&client, "jeeta_agent_whoami", json!({})).await);
    let token = format!("{LINK_PREFIX}expired");
    w.stored_link(
        &key,
        &token,
        OffsetDateTime::now_utc() - Duration::seconds(1),
    )
    .await;
    let (status, body) = put(&state, &format!("/mcp/upload/{token}"), PNG.to_vec(), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");
    assert_eq!(w.links().await, 0, "the expired link is deleted");
    assert!(w.entries("studio.file_upload").await.is_empty());

    // Expired links of anyone go when a link is issued.
    w.stored_link(
        &key,
        &format!("{LINK_PREFIX}old"),
        OffsetDateTime::now_utc() - Duration::seconds(1),
    )
    .await;
    link(&client, "fresh", "fresh.png").await;
    assert_eq!(w.links().await, 1);
}

#[tokio::test]
async fn bytes_of_another_type_and_a_body_over_the_limit_are_refused_and_the_link_is_spent() {
    let w = World::new().await;
    let key = w.key().await;
    let state = w.state();
    let url = serve(state.clone()).await;
    let client = connect(&url, &key.plaintext).await;

    let out = link(&client, "wrong-type", "a.png").await;
    let path = path_of(&out["upload_url"]);
    let (status, body) = put(&state, &path, JPEG.to_vec(), None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "VALIDATION");
    assert_eq!(body["details"]["field"], "media");
    let (status, _) = put(&state, &path, PNG.to_vec(), None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a link is taken by its first request"
    );

    // A declared length over the type's limit is refused before the body is read.
    let out = link(&client, "too-large", "b.png").await;
    let (status, body) = put(
        &state,
        &path_of(&out["upload_url"]),
        PNG.to_vec(),
        Some(25_000_001),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["details"]["reason"], "too_large");
    assert_eq!(body["details"]["max_bytes"], 25_000_000);

    // A body that grows past it is refused as it is read.
    let out = link(&client, "too-large-body", "c.png").await;
    let mut big = PNG.to_vec();
    big.resize(25_000_001, 0);
    let (status, body) = put(&state, &path_of(&out["upload_url"]), big, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["details"]["reason"], "too_large");

    // A video's link never promises more than the edge passes.
    let out = ok(&call(
        &client,
        "jeeta_studio_file_upload_link",
        json!({"request_key":"video","filename":"v.mp4","mime":"video/mp4"}),
    )
    .await);
    assert_eq!(out["max_bytes"], LINK_LIMIT);
    assert!(w.entries("studio.file_upload").await.is_empty());
}

#[tokio::test]
async fn a_revoked_key_cannot_use_its_links() {
    let w = World::new().await;
    let key = w.key().await;
    let state = w.state();
    let url = serve(state.clone()).await;
    let client = connect(&url, &key.plaintext).await;
    let out = link(&client, "revoked", "r.png").await;
    api_keys::revoke(&w.deps, &w.owner_ctx(), key.id)
        .await
        .unwrap();
    let (status, body) = put(&state, &path_of(&out["upload_url"]), PNG.to_vec(), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");
    assert!(w.entries("studio.file_upload").await.is_empty());
}

#[tokio::test]
async fn the_tool_checks_the_file_as_file_upload_would_and_bounds_the_open_links() {
    let w = World::new().await;
    let key = w.key().await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext).await;
    for (args, field) in [
        (
            json!({"request_key":" ","filename":"a.png","mime":"image/png"}),
            "request_key",
        ),
        (
            json!({"request_key":"k","filename":"../a.png","mime":"image/png"}),
            "media",
        ),
    ] {
        let e = err(&call(&client, "jeeta_studio_file_upload_link", args).await);
        assert_eq!(e["code"], "VALIDATION");
        assert_eq!(e["details"]["field"], field);
    }
    for n in 0..MAX_LIVE_LINKS_PER_KEY {
        link(&client, &format!("k{n}"), "a.png").await;
    }
    let e = err(&call(
        &client,
        "jeeta_studio_file_upload_link",
        json!({"request_key":"one-more","filename":"a.png","mime":"image/png"}),
    )
    .await);
    assert_eq!(e["code"], "CONFLICT");
    assert_eq!(e["details"]["reason"], "too_many_upload_links");
}

#[tokio::test]
async fn without_a_public_address_or_an_agent_there_is_no_link() {
    let w = World::with_apps(FakeAppConfig {
        public_base_url: None,
        ..FakeAppConfig::default()
    })
    .await;
    let key = w.key().await;
    let url = serve(w.state()).await;
    let client = connect(&url, &key.plaintext).await;
    let e = err(&call(
        &client,
        "jeeta_studio_file_upload_link",
        json!({"request_key":"k","filename":"a.png","mime":"image/png"}),
    )
    .await);
    assert_eq!(e["code"], "CONFLICT");
    assert_eq!(e["details"]["reason"], "public_base_url_not_configured");

    let human = upload_links::file_upload_link(
        &w.deps,
        &w.owner_ctx(),
        FileUploadLinkInput {
            request_key: "k".into(),
            filename: "a.png".into(),
            mime: "image/png".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(human.details["reason"], "agent_only");
}

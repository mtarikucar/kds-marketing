//! The design tools over MCP, end to end through Postgres and the database's own gate: an agent
//! with `design.work` keeps a part it built (`jeeta_design_version_save`, `file_upload`), checks
//! it again when the workshop changed (`recheck`) and sends it to the workshop (`send`), which
//! Jeeta refuses while a check is open. The module is a workspace's to install.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jt_app::ctx::Ctx;
use jt_app::ports::LedgerFilter;
use jt_app::std_impls::{RandTokenGen, SystemClock, UuidV7Gen};
use jt_app::usecases::api_keys::{self, CreateKey, KeyOut};
use jt_app::usecases::strategy::{NoChannelsYet, NoopArchivedHook};
use jt_app::usecases::{Deps, agents};
use jt_ledger::{Actor, LedgerEntry};
use jt_mcp::{McpState, http_service};
use jt_pg::{PgStrategyGate, PgUnitOfWork};
use jt_tenancy::{Permission, SystemRole, UserId, WorkspaceId};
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
use time::OffsetDateTime;

type Client = RunningService<RoleClient, ClientConfig>;

/// A fresh database with one seeded, active workspace, served over MCP as the binary serves it.
struct World {
    /// Kept for the database's lifetime.
    _db: TestDb,
    deps: Deps,
    ws: WorkspaceId,
    owner: UserId,
    url: String,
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
            files: Arc::new(MemoryFiles::default()),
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
        let (ws, owner) = db.seed_workspace("alpha").await;
        let state = McpState::new(deps.clone(), Arc::new(PgStrategyGate::new(db.pool.clone())));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, http_service(state)).await.unwrap();
        });
        World {
            _db: db,
            deps,
            ws,
            owner,
            url: format!("http://{addr}/mcp"),
        }
    }

    /// The owner acting in the panel.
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

    /// A key of the owner with these scopes (none: every permission).
    async fn key(&self, scopes: &[&str]) -> KeyOut {
        api_keys::create(
            &self.deps,
            &self.owner_ctx(),
            CreateKey {
                name: "Test key".into(),
                scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
            },
        )
        .await
        .unwrap()
    }

    /// An MCP client named `name` that initialises with `key`.
    async fn connect(&self, key: &KeyOut, name: &str) -> Client {
        ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new(name, "1.0.0"),
        )
        .with_protocol_version(ProtocolVersion::V_2025_06_18)
        .serve(StreamableHttpClientTransport::from_config(
            StreamableHttpClientTransportConfig::with_uri(self.url.as_str())
                .auth_header(&key.plaintext),
        ))
        .await
        .expect("the client initialises")
    }

    /// Every ledger entry with this action, newest first.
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
}

async fn call(client: &Client, tool: &str, args: Value) -> CallToolResult {
    let mut params = CallToolRequestParams::new(tool.to_owned());
    if let Value::Object(map) = args {
        params = params.with_arguments(map);
    }
    client.call_tool(params).await.expect("tools/call answers")
}

/// The structured content of a successful call.
fn ok(result: &CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "{result:?}");
    result
        .structured_content
        .clone()
        .expect("structured content")
}

/// The structured error of a failed call.
fn err(result: &CallToolResult) -> Value {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result
        .structured_content
        .clone()
        .expect("structured content")
}

#[test]
fn design_tools_are_exact_strict_and_scoped_to_design_work() {
    let tools: Vec<_> = jt_mcp::registry()
        .into_iter()
        .filter(|t| t.name.starts_with("jeeta_design_"))
        .collect();
    let mut names: Vec<_> = tools.iter().map(|t| t.name).collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "jeeta_design_file_upload",
            "jeeta_design_get",
            "jeeta_design_list",
            "jeeta_design_recheck",
            "jeeta_design_send",
            "jeeta_design_version_save",
        ]
    );
    let required = |name: &str| -> Vec<String> {
        let tool = tools.iter().find(|t| t.name == name).unwrap();
        let mut keys: Vec<String> = tool.input_schema.as_value()["required"]
            .as_array()
            .map(|a| a.iter().map(|v| v.as_str().unwrap().to_owned()).collect())
            .unwrap_or_default();
        keys.sort();
        keys
    };
    for t in &tools {
        assert_eq!(t.permissions, &[Permission::DesignWork], "{}", t.name);
        assert_eq!(
            t.input_schema.as_value()["additionalProperties"],
            false,
            "{}",
            t.name
        );
    }
    assert!(required("jeeta_design_list").is_empty());
    assert_eq!(required("jeeta_design_get"), ["key"]);
    assert_eq!(
        required("jeeta_design_version_save"),
        ["key", "name", "process", "record"]
    );
    assert_eq!(
        required("jeeta_design_recheck"),
        ["dimension_checks", "key", "workshop_check"]
    );
    assert_eq!(
        required("jeeta_design_file_upload"),
        ["content_base64", "filename", "key", "role", "version"]
    );
    assert_eq!(required("jeeta_design_send"), ["key", "quantity"]);
    // A file's bytes are read by the panel only: the agent wrote them.
    let file = jt_app::catalog::find("design.file").unwrap();
    assert!(file.panel_only && file.mcp_tool.is_none());
}

fn workshop(result: &str) -> Value {
    json!({
        "result": result,
        "summary": "Açınım lazer tablasıyla karşılaştırıldı.",
        "source": "Jeeta bilgi bankası, Atölye kabiliyetleri, revizyon 3",
        "items": [{"rule": "Açınım lazer tablasına sığıyor mu", "value": "3200 × 200 mm",
                   "limit": "3000 × 1500 mm", "result": result, "source": "atölye kartı"}]
    })
}

fn dimensions() -> Value {
    json!([{"code": "Ö1", "what": "Boy", "wanted": "3200 mm ±1", "measured": "3200 mm",
            "result": "passed"}])
}

#[tokio::test]
async fn an_agent_keeps_a_part_checks_it_again_and_sends_it_to_the_workshop() {
    let w = World::new().await;
    let key = w.key(&["design.work"]).await;
    let client = w.connect(&key, "cad-agent").await;

    // The module is a workspace's to install: until then every tool refuses, by its name.
    for (tool, args) in [
        ("jeeta_design_list", json!({})),
        ("jeeta_design_get", json!({"key": "uzun-ray"})),
        (
            "jeeta_design_send",
            json!({"key": "uzun-ray", "quantity": 4}),
        ),
    ] {
        let refused = err(&call(&client, tool, args).await);
        assert_eq!(refused["code"], "MODULE_NOT_INSTALLED", "{tool}");
        assert_eq!(refused["details"], json!({"module": "design"}), "{tool}");
    }
    // The design key cannot install it; a key that manages the workspace's modules can.
    let refused = err(&call(
        &client,
        "jeeta_modules_install",
        json!({"module_id": "design"}),
    )
    .await);
    assert_eq!(refused["code"], "FORBIDDEN");
    let owner = w.connect(&w.key(&[]).await, "owner-agent").await;
    let listed = ok(&call(
        &owner,
        "jeeta_modules_install",
        json!({"module_id": "design"}),
    )
    .await);
    assert!(
        listed["module"]["blueprint"]["id"] == "design" && listed["module"]["installed"] == true,
        "{listed}"
    );
    assert_eq!(
        ok(&call(&client, "jeeta_design_list", json!({})).await),
        json!({"items": [], "next_cursor": null})
    );

    // The part does not fit the workshop's laser: it is kept, with what keeps it from there.
    let saved = ok(&call(
        &client,
        "jeeta_design_version_save",
        json!({
            "key": "uzun-ray",
            "name": "Uzun ray",
            "request": "3200 mm boyunda 2 mm sac ray",
            "process": "sheet",
            "material": "DC01",
            "record": {
                "model_ref": "9f1c22aa",
                "measurements": {"box_mm": [3200.0, 200.0, 2.0], "mass_kg": 10.05,
                                 "sheet": {"thickness_mm": 2.0, "bends": 0,
                                           "flat_mm": [3200.0, 200.0]}},
                "dimension_checks": dimensions(),
                "workshop_check": workshop("failed"),
                "input": {"script": "src/uzun_ray.py"}
            }
        }),
    )
    .await);
    assert_eq!(saved["design"]["status"], "open_items");
    assert_eq!(saved["version"]["version"], 1);
    assert_eq!(
        saved["version"]["open_items"],
        json!([{"kind": "workshop_failed", "rule": "Açınım lazer tablasına sığıyor mu",
                "value": "3200 × 200 mm", "limit": "3000 × 1500 mm"}])
    );
    let connection = agents::list(&w.deps, &w.owner_ctx())
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.client_name == "cad-agent")
        .unwrap()
        .id;
    let agent = Actor::Agent {
        connection_id: connection,
        user_id: w.owner,
    };
    assert_eq!(saved["version"]["created_by"], json!(agent));

    // Sending is refused, with the open item, and nothing is written.
    let refused = err(&call(
        &client,
        "jeeta_design_send",
        json!({"key": "uzun-ray", "quantity": 4, "manual_checks_confirmed_by": "Ayşe Usta"}),
    )
    .await);
    assert_eq!(refused["code"], "CONFLICT");
    assert_eq!(refused["details"]["reason"], "open_items");
    assert_eq!(
        refused["details"]["open_items"],
        saved["version"]["open_items"]
    );
    assert!(w.entries("design.sent").await.is_empty());

    // A file of the version, checked by its bytes; a second of the role replaces the first.
    let glb = b"glTF\x02\x00\x00\x00\x10\x00\x00\x00rest";
    let upload = |bytes: &[u8]| {
        json!({"key": "uzun-ray", "version": 1, "role": "glb", "filename": "uzun-ray.glb",
               "content_base64": STANDARD.encode(bytes)})
    };
    let refused = err(&call(&client, "jeeta_design_file_upload", upload(b"not a model")).await);
    assert_eq!(refused["code"], "VALIDATION");
    let first = ok(&call(&client, "jeeta_design_file_upload", upload(glb)).await);
    assert_eq!(first["mime"], "model/gltf-binary");
    let second = ok(&call(&client, "jeeta_design_file_upload", upload(glb)).await);
    let read = ok(&call(&client, "jeeta_design_get", json!({"key": "uzun-ray"})).await);
    let files = read["version"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["id"], second["id"]);
    assert_ne!(first["id"], second["id"]);

    // The workshop changed (a longer laser bed): the same version is checked again, and the
    // check it replaces is kept.
    let mut passing = workshop("passed");
    passing["source"] = json!("Jeeta bilgi bankası, Atölye kabiliyetleri, revizyon 4");
    passing["items"][0]["limit"] = json!("4000 × 2000 mm");
    let rechecked = ok(&call(
        &client,
        "jeeta_design_recheck",
        json!({"key": "uzun-ray", "dimension_checks": dimensions(), "workshop_check": passing}),
    )
    .await);
    assert_eq!(rechecked["design"]["status"], "ready");
    assert_eq!(rechecked["version"]["version"], 1);
    assert_eq!(rechecked["version"]["open_items"], json!([]));
    let check = &rechecked["version"]["record"]["workshop_check"];
    assert_eq!(check["result"], "passed");
    assert_eq!(
        check["previous"],
        json!([{"source": "Jeeta bilgi bankası, Atölye kabiliyetleri, revizyon 3",
                "result": "failed",
                "summary": "Açınım lazer tablasıyla karşılaştırıldı."}])
    );
    assert_eq!(rechecked["version"]["files"].as_array().unwrap().len(), 1);

    // Now it goes, as the agent's act, once.
    let sent = ok(&call(
        &client,
        "jeeta_design_send",
        json!({"key": "uzun-ray", "quantity": 4, "due_date": "2026-12-20"}),
    )
    .await);
    assert_eq!(sent["design"]["status"], "sent");
    let order = &sent["version"]["work_order"];
    assert_eq!(order["number"], "IE-uzun-ray-v1");
    assert_eq!(order["quantity"], 4);
    assert_eq!(order["due_date"], "2026-12-20");
    assert_eq!(order["manual_approval"], Value::Null);
    assert_eq!(order["sent_by"], json!(agent));
    for (tool, args) in [
        (
            "jeeta_design_send",
            json!({"key": "uzun-ray", "quantity": 4}),
        ),
        (
            "jeeta_design_recheck",
            json!({"key": "uzun-ray", "dimension_checks": dimensions(),
                   "workshop_check": workshop("passed")}),
        ),
        ("jeeta_design_file_upload", upload(glb)),
    ] {
        let refused = err(&call(&client, tool, args).await);
        assert_eq!(refused["code"], "CONFLICT", "{tool}");
        assert_eq!(refused["details"]["reason"], "already_sent", "{tool}");
    }

    // Every write is in the ledger as the agent's, about the part.
    for (action, count) in [
        ("design.version_saved", 1),
        ("design.file_uploaded", 2),
        ("design.rechecked", 1),
        ("design.sent", 1),
    ] {
        let entries = w.entries(action).await;
        assert_eq!(entries.len(), count, "{action}");
        for e in entries {
            assert_eq!(e.actor, agent, "{action}");
        }
    }

    // A key without design.work reads and writes none of it; unknown arguments are refused.
    let blind = w
        .connect(&w.key(&["workspace.read"]).await, "blind-agent")
        .await;
    for (tool, args) in [
        ("jeeta_design_list", json!({})),
        ("jeeta_design_get", json!({"key": "uzun-ray"})),
        (
            "jeeta_design_send",
            json!({"key": "uzun-ray", "quantity": 1}),
        ),
    ] {
        let refused = err(&call(&blind, tool, args).await);
        assert_eq!(refused["code"], "FORBIDDEN", "{tool}");
        assert_eq!(
            refused["details"],
            json!({"permission": "design.work"}),
            "{tool}"
        );
    }
    let refused = err(&call(&client, "jeeta_design_list", json!({"all": true})).await);
    assert_eq!(refused["code"], "VALIDATION");
    let list = ok(&call(&client, "jeeta_design_list", json!({})).await);
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["key"], "uzun-ray");
    assert_eq!(list["items"][0]["status"], "sent");
}

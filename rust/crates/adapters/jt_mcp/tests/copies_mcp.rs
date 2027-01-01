//! A module any number of times (`usecases::copies`, docs/adr/0007): what is written in one copy is
//! read in no other and not in the module itself, for every module there is, over MCP on a fresh
//! Postgres database.

use std::collections::BTreeSet;
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::ports::wake::{WakeAddress, WakeKind};
use jt_app::ports::{Room, WorkspaceRow};
use jt_app::std_impls::{RandTokenGen, SystemClock, UuidV7Gen};
use jt_app::usecases::Deps;
use jt_app::usecases::api_keys::{self, CreateKey, KeyOut};
use jt_app::usecases::copies;
use jt_app::usecases::knowledge::notes::{self, NoteAddInput};
use jt_app::usecases::modules::{self, InstallInput};
use jt_app::usecases::strategy::{NoChannelsYet, NoopArchivedHook};
use jt_ledger::Actor;
use jt_mcp::{McpState, http_service};
use jt_pg::{PgStrategyGate, PgUnitOfWork};
use jt_tenancy::{SystemRole, UserId, WorkspaceId};
use jt_testkit::TestDb;
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{
    FakeAppConfig, ModulesReadyGate, PlainHasher, PlainSecretBox, RecordingTenantHosts,
    ScriptedRegistry,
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

struct World {
    _db: TestDb,
    deps: Deps,
    ws: WorkspaceId,
    owner: UserId,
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
        McpState::new(
            self.deps.clone(),
            Arc::new(ModulesReadyGate(Arc::new(PgStrategyGate::new(
                self._db.pool.clone(),
            )))),
        )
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

/// Every module a business has, each with a write of its own and the read that would show it: what
/// is written, and what of it the read carries.
fn own_work(module: &str, n: usize) -> (&'static str, Value, &'static str, String) {
    let mark = format!("mark-{module}-{n}");
    match module {
        "strategy" => (
            "jeeta_strategy_proposal_create",
            json!({"request_key":mark,"kind":"rule_add","body":mark,"reason":"why"}),
            "jeeta_strategy_knowledge_get",
            mark,
        ),
        "inbox" => (
            "jeeta_inbox_people_create",
            json!({"display_name":mark,"source":"form","identities":[{"channel":"email","value":"ada@example.com"}]}),
            "jeeta_inbox_people_search",
            mark,
        ),
        "materials" => (
            "jeeta_studio_olay_create",
            json!({"request_key":mark,"kind":"workshop","title":mark,"starts_on":"2027-02-01","ends_on":"2027-02-02"}),
            "jeeta_studio_olays_list",
            mark,
        ),
        "ideas" => (
            "jeeta_ideas_board_put",
            json!({"kind":"series","title":mark,"data":{"what":"one a week","rhythm":"weekly"}}),
            "jeeta_ideas_board",
            mark,
        ),
        "content" => (
            "jeeta_studio_project_create",
            json!({"request_key":mark,"brief":mark,"title":mark}),
            "jeeta_studio_project_list",
            mark,
        ),
        "social" => (
            "jeeta_capability_declare",
            json!({"kind_key":"instagram","name":mark,"connector_public":{"ig_user_id":"1"}}),
            "jeeta_social_accounts_list",
            mark,
        ),
        "ads" => (
            "jeeta_ads_invoice_save",
            json!({"month":"2026-12-01","platform":"meta","amount_minor":100,"tax_minor":20,"currency":"TRY","number":mark}),
            "jeeta_ads_book_get",
            mark,
        ),
        "prospects" => (
            "jeeta_prospects_create",
            json!({"business_name":mark,"entity_kind":"legal_entity"}),
            "jeeta_prospects_list",
            mark,
        ),
        "outreach" => (
            "jeeta_outreach_templates_save",
            json!({"name":mark,"language":"tr","subject":"s","body":"b","request_key":mark}),
            "jeeta_outreach_templates_list",
            mark,
        ),
        "calls" => (
            "jeeta_calls_outcomes_set",
            json!({"topics":[mark]}),
            "jeeta_calls_policy_get",
            mark,
        ),
        "sales" => (
            "jeeta_sales_stages_set",
            json!({"stages":[{"key":"first","label":mark}]}),
            "jeeta_sales_stages_get",
            mark,
        ),
        "results" => (
            "jeeta_results_goal_set",
            json!({"goal":"sales","window_days":30 + n}),
            "jeeta_results_goal_get",
            format!("\"window_days\":{}", 30 + n),
        ),
        "design" => (
            "jeeta_flow_emit",
            json!({"kind":"design","title":mark,"request_key":mark,"module_id":"design","data":{"key":mark}}),
            "jeeta_flow_records",
            mark,
        ),
        other => panic!("say what {other} writes, so that its copies are proved apart"),
    }
}

async fn copy_do(client: &Client, copy: &str, tool: &str, arguments: Value) -> CallToolResult {
    let inner = json!({"copy_id":copy,"tool":tool,"arguments":arguments});
    call(client, "jeeta_modules_copy_do", inner).await
}

async fn open(client: &Client, module: &str, name: &str) -> String {
    let args = json!({"module_id":module,"name":name});
    let out = ok(&call(client, "jeeta_modules_copy_save", args).await);
    out["copy_id"].as_str().unwrap().to_owned()
}

fn read_args(tool: &str) -> Value {
    match tool {
        "jeeta_flow_records" => json!({"view":"produced","module_id":"design"}),
        _ => json!({}),
    }
}

/// Three copies of each of Jeeta's modules, each written in with the module's own tool and with the
/// settings every module has: each copy reads its own alone, and the module itself reads none.
#[tokio::test]
async fn no_copy_of_any_module_sees_another_or_the_module() {
    let w = World::new().await;
    let ids: Vec<String> = modules::catalog().into_iter().map(|b| b.id).collect();
    for id in &ids {
        let input = InstallInput { blueprint: None };
        modules::install(&w.deps, &w.owner_ctx(), id, input)
            .await
            .unwrap();
    }
    let key = w.key().await;
    let url = serve(w.state()).await;
    let home = connect(&url, &key.plaintext).await;
    let mut wrong: Vec<String> = Vec::new();
    for id in &ids {
        let mut copies = Vec::new();
        for n in 1..=3 {
            let copy = open(&home, id, &format!("{id} {n}")).await;
            let (write, args, _, _) = own_work(id, n);
            let wrote = copy_do(&home, &copy, write, args).await;
            if wrote.is_error == Some(true) {
                wrong.push(format!("{id} {write}: {:?}", wrote.structured_content));
            }
            let config =
                json!({"brief":format!("brief-{id}-{n}"),"agent_ids":[],"capability_ids":[]});
            let args = json!({"module_id":id,"revision":1,"config":config});
            ok(&copy_do(&home, &copy, "jeeta_modules_update", args).await);
            copies.push(copy);
        }
        let (_, _, read, _) = own_work(id, 1);
        for at in 0..=3 {
            let (shown, settings) = if at == 0 {
                (
                    call(&home, read, read_args(read)).await,
                    call(&home, "jeeta_modules_list", json!({})).await,
                )
            } else {
                let copy = &copies[at - 1];
                (
                    copy_do(&home, copy, read, read_args(read)).await,
                    copy_do(&home, copy, "jeeta_modules_list", json!({})).await,
                )
            };
            let (shown, settings) = (
                format!("{:?}", shown.structured_content.map(|v| v.to_string())),
                ok(&settings).to_string(),
            );
            let shown = shown.replace('\\', "");
            for n in 1..=3 {
                let (_, _, _, mark) = own_work(id, n);
                if shown.contains(&mark) != (n == at) {
                    wrong.push(format!("{id}: {read} at {at} and {mark}: {shown}"));
                }
                if settings.contains(&format!("brief-{id}-{n}")) != (n == at) {
                    wrong.push(format!("{id}: the settings at {at} and {n}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

async fn names(client: &Client) -> BTreeSet<String> {
    let tools = client.list_all_tools().await.unwrap();
    tools.iter().map(|t| t.name.to_string()).collect()
}

/// A business with `module` installed, its agent on the business's own address, and the address.
async fn with_module(w: &World, module: &str) -> (Client, String, String) {
    let input = InstallInput { blueprint: None };
    modules::install(&w.deps, &w.owner_ctx(), module, input)
        .await
        .unwrap();
    let key = w.key().await.plaintext;
    let url = serve(w.state()).await;
    (connect(&url, &key).await, url, key)
}

/// A copy has an address of its own: what is done there and what `jeeta_modules_copy_do` does from
/// the business's are one place, which holds the module's tools and none that run the business.
#[tokio::test]
async fn a_copy_is_worked_at_its_own_address_and_from_the_business() {
    let w = World::new().await;
    let (home, url, key) = with_module(&w, "materials").await;
    let copy = open(&home, "materials", "Second").await;
    let there = connect(&format!("{url}/m/{copy}"), &key).await;
    let said = there.peer_info().and_then(|i| i.instructions.clone());
    assert!(said.unwrap_or_default().contains("Second"));

    let tools = names(&there).await;
    for has in ["jeeta_materials_olay_create", "jeeta_connector_health"] {
        assert!(tools.contains(has), "{has}: {tools:?}");
    }
    let not_there = |t: &&String| {
        ["jeeta_inbox_", "jeeta_team_", "jeeta_api_keys_"]
            .iter()
            .any(|p| t.starts_with(p))
    };
    assert_eq!(tools.iter().find(not_there), None);

    let (_, args, _, mark) = own_work("materials", 1);
    ok(&call(&there, "jeeta_materials_olay_create", args).await);
    let seen = copy_do(&home, &copy, "jeeta_studio_olays_list", json!({})).await;
    assert!(ok(&seen).to_string().contains(&mark));

    for (tool, args) in [
        ("jeeta_team_list", json!({})),
        ("jeeta_inbox_people_search", json!({})),
        (
            "jeeta_modules_copy_save",
            json!({"module_id":"materials","name":"In a copy"}),
        ),
        ("jeeta_modules_remove", json!({"module_id":"materials"})),
    ] {
        let refused = err(&copy_do(&home, &copy, tool, args.clone()).await);
        assert_eq!(refused["code"], "NOT_FOUND", "{tool}: {refused}");
        let refused = err(&call(&there, tool, args).await);
        assert_eq!(refused["code"], "NOT_FOUND", "{tool}: {refused}");
    }
}

/// There is no limit on copies, and the list is read a page at a time; a name is one copy's.
#[tokio::test]
async fn copies_are_opened_past_any_page_and_each_has_its_own_name() {
    let w = World::new().await;
    let (home, _, _) = with_module(&w, "social").await;
    for n in 1..=60 {
        open(&home, "social", &format!("Calendar {n}")).await;
    }
    let first = ok(&call(&home, "jeeta_modules_copies", json!({})).await);
    assert_eq!(first["copies"].as_array().unwrap().len(), 50);
    let after = json!({"after":first["next"]});
    let rest = ok(&call(&home, "jeeta_modules_copies", after).await);
    assert_eq!(rest["copies"].as_array().unwrap().len(), 10);
    assert_eq!(rest["copies"][9]["name"], "Calendar 60");
    assert_eq!(rest.get("next"), None);

    let again = json!({"module_id":"social","name":"calendar 7"});
    let refused = err(&call(&home, "jeeta_modules_copy_save", again).await);
    assert_eq!(refused["details"]["reason"], "name_taken", "{refused}");
}

/// Taken away, a copy answers nothing and its name is free; put back, all of it is there.
#[tokio::test]
async fn a_copy_taken_away_runs_nothing_and_comes_back_whole() {
    let w = World::new().await;
    let (home, url, key) = with_module(&w, "ideas").await;
    let copy = open(&home, "ideas", "Second").await;
    let (write, args, read, mark) = own_work("ideas", 1);
    ok(&copy_do(&home, &copy, write, args).await);

    let it = json!({"copy_id":copy});
    let gone = ok(&call(&home, "jeeta_modules_copy_remove", it.clone()).await);
    assert!(gone["kept_until"].is_string(), "{gone}");
    let refused = err(&copy_do(&home, &copy, read, json!({})).await);
    assert_eq!(refused["details"]["reason"], "copy_taken_away", "{refused}");
    let there = connect(&format!("{url}/m/{copy}"), &key).await;
    assert!(there.list_all_tools().await.is_err());

    open(&home, "ideas", "Second").await;
    let refused = err(&call(&home, "jeeta_modules_copy_restore", it).await);
    assert_eq!(refused["details"]["reason"], "name_taken", "{refused}");
    let back = json!({"copy_id":copy,"name":"Third"});
    let back = ok(&call(&home, "jeeta_modules_copy_restore", back).await);
    assert_eq!(back["name"], "Third");
    let seen = ok(&copy_do(&home, &copy, read, json!({})).await);
    assert!(seen.to_string().contains(&mark), "{seen}");
}

/// Another business neither sees a copy nor gets into it, by its id or its address.
#[tokio::test]
async fn another_business_cannot_reach_a_copy() {
    let mut w = World::new().await;
    let (home, _, _) = with_module(&w, "inbox").await;
    let copy = open(&home, "inbox", "Second").await;
    (w.ws, w.owner) = w._db.seed_workspace("beta").await;
    let (other, url, key) = with_module(&w, "inbox").await;
    let listed = ok(&call(&other, "jeeta_modules_copies", json!({})).await);
    assert_eq!(listed["copies"], json!([]));
    let refused = err(&copy_do(&other, &copy, "jeeta_inbox_people_search", json!({})).await);
    assert_eq!(refused["code"], "NOT_FOUND");
    for tool in ["jeeta_modules_copy_remove", "jeeta_modules_copy_restore"] {
        let refused = err(&call(&other, tool, json!({"copy_id":copy})).await);
        assert_eq!(refused["code"], "NOT_FOUND", "{tool}");
    }
    let there = connect(&format!("{url}/m/{copy}"), &key).await;
    assert!(there.list_all_tools().await.is_err());
}

/// What customers are told the business is called is the copy's own.
#[tokio::test]
async fn a_copy_tells_its_customers_a_name_of_its_own() {
    let w = World::new().await;
    let (home, _, _) = with_module(&w, "calls").await;
    let args = json!({"module_id":"calls","name":"Second line","business_name":"Print Works"});
    let opened = ok(&call(&home, "jeeta_modules_copy_save", args).await);
    let copy = opened["copy_id"].as_str().unwrap();
    let rules = ok(&copy_do(&home, copy, "jeeta_calls_policy_get", json!({})).await).to_string();
    assert!(rules.contains("Print Works"), "{rules}");
    assert!(!rules.contains("Second line"), "{rules}");
    let rules = ok(&call(&home, "jeeta_calls_policy_get", json!({})).await).to_string();
    assert!(!rules.contains("Print Works"), "{rules}");
}

/// Every read a copy offers that asks for nothing answers in it: none leans on what only the
/// business itself has.
#[tokio::test]
async fn every_plain_read_works_in_a_copy_of_every_module() {
    let w = World::new().await;
    let key = w.key().await.plaintext;
    let url = serve(w.state()).await;
    let home = connect(&url, &key).await;
    let mut broken = Vec::new();
    for blueprint in modules::catalog() {
        let id = blueprint.id;
        let input = InstallInput { blueprint: None };
        modules::install(&w.deps, &w.owner_ctx(), &id, input)
            .await
            .unwrap();
        let copy = open(&home, &id, "Second").await;
        let there = connect(&format!("{url}/m/{copy}"), &key).await;
        for tool in there.list_all_tools().await.unwrap() {
            let asks = tool.input_schema.get("required");
            let plain = asks.is_none_or(|r| r.as_array().is_some_and(Vec::is_empty));
            let reads = tool.annotations.as_ref().and_then(|a| a.read_only_hint);
            if !plain || reads != Some(true) {
                continue;
            }
            let answer = call(&there, &tool.name, json!({})).await;
            let answer = answer.structured_content.unwrap_or_default();
            if answer["code"] == "INTERNAL" {
                broken.push(format!("{id}: {}", tool.name));
            }
        }
    }
    assert!(broken.is_empty(), "{broken:?}");
}

/// An outside account is live once in a business: not in two of its installations, so that no
/// customer is answered twice. A copy taken away holds none, and does not take its account back
/// while another has it.
#[tokio::test]
async fn an_account_is_live_in_one_installation_at_a_time() {
    let w = World::new().await;
    let (home, _, _) = with_module(&w, "social").await;
    let (one, two) = (
        open(&home, "social", "One").await,
        open(&home, "social", "Two").await,
    );
    let page = json!({"kind_key":"facebook_page","name":"Page","external_id":"page-1"});
    let declare = "jeeta_capability_declare";
    ok(&copy_do(&home, &one, declare, page.clone()).await);
    for refused in [
        err(&copy_do(&home, &two, declare, page.clone()).await),
        err(&call(&home, declare, page.clone()).await),
    ] {
        assert_eq!(refused["code"], "CONFLICT", "{refused}");
    }

    let it = json!({"copy_id":one});
    ok(&call(&home, "jeeta_modules_copy_remove", it.clone()).await);
    let held = ok(&copy_do(&home, &two, declare, page.clone()).await);
    let refused = err(&call(&home, "jeeta_modules_copy_restore", it.clone()).await);
    assert_eq!(refused["details"]["reason"], "account_held", "{refused}");
    let held = held["id"].as_str().or(held["capability"]["id"].as_str());
    let retire = json!({"capability_id":held.unwrap(),"confirm":true});
    ok(&copy_do(&home, &two, "jeeta_capability_retire", retire).await);
    ok(&call(&home, "jeeta_modules_copy_restore", it).await);
    let refused = err(&copy_do(&home, &two, declare, page).await);
    assert_eq!(refused["code"], "CONFLICT", "{refused}");
}

/// A copy taken away is kept 30 days. Opening has an hour's limit, not a number a business may
/// have. Every refusal says what to do next.
#[tokio::test]
async fn what_a_copy_is_refused_says_what_to_do_next() {
    let w = World::new().await;
    let (home, _, _) = with_module(&w, "ideas").await;
    let copy = open(&home, "ideas", "Second").await;
    ok(&call(&home, "jeeta_modules_copy_remove", json!({"copy_id":copy})).await);
    let mut late = w.owner_ctx();
    late.now += copies::KEPT + time::Duration::hours(1);
    let gone = copies::restore(&w.deps, &late, &copy, copies::RestoreInput::default());
    let gone = gone.await.unwrap_err().details;
    assert_eq!(gone["reason"], "copy_expired");
    assert!(gone["next"].is_string());

    for n in 1..copies::OPENED_AN_HOUR {
        let id = WorkspaceId::new_v7();
        let mut r = w.deps.uow.tenant(id).await.unwrap();
        let row = WorkspaceRow {
            id,
            name: format!("Room {n}"),
            slug: format!("ideas-copy-{n}"),
            status: jt_tenancy::WorkspaceStatus::Active,
            created_at: OffsetDateTime::now_utc(),
            room: Some(Room {
                parent_id: w.ws,
                module_id: "ideas".into(),
                business_name: "Alpha".into(),
                closed_at: None,
            }),
        };
        r.workspace().save_room(&row).await.unwrap();
        r.commit().await.unwrap();
    }
    let more = json!({"module_id":"ideas","name":"One more"});
    let refused = err(&call(&home, "jeeta_modules_copy_save", more).await);
    assert_eq!(
        refused["details"]["reason"], "too_many_at_once",
        "{refused}"
    );
    assert!(refused["details"]["next"].is_string());
}

/// An agent checks in from a copy as it does from the business, and what a person asks for in a
/// copy wakes the business's agents, naming the copy; a check-in at the business alone does not
/// take that back.
#[tokio::test]
async fn work_in_a_copy_wakes_the_business_agents_and_names_the_copy() {
    let w = World::new().await;
    let (home, _, _) = with_module(&w, "strategy").await;
    ok(&call(&home, "jeeta_work_checkin", json!({})).await);
    let copy = open(&home, "content", "Second").await;
    ok(&copy_do(&home, &copy, "jeeta_work_checkin", json!({})).await);

    // A person gives the agent an address, then asks for something in the copy.
    let mut r = w.deps.uow.tenant(w.ws).await.unwrap();
    let mut row = r.agent_connections().wakes().await.unwrap().remove(0);
    row.address = Some(WakeAddress {
        kind: WakeKind::Webhook,
        target: "https://agents.example/wake".into(),
        has_secret: false,
        set_at: OffsetDateTime::now_utc(),
        set_by: w.owner,
        refused_at: None,
    });
    r.agent_connections().wake_save(row).await.unwrap();
    r.commit().await.unwrap();
    let entered = copies::entered(&w.deps, w.ws, &copy)
        .await
        .unwrap()
        .unwrap();
    let there = copies::at(&w.owner_ctx(), &entered);
    let note = NoteAddInput {
        request_key: "note-1".into(),
        text: "We close on Sundays".into(),
        links: Vec::new(),
        file_ids: Vec::new(),
    };
    notes::note_add(&w.deps, &there, note).await.unwrap();
    for _ in 0..2 {
        let mut r = w.deps.uow.tenant(w.ws).await.unwrap();
        let row = r.agent_connections().wakes().await.unwrap().remove(0);
        assert_eq!(
            row.pending.expect("a wake waits").copies,
            std::slice::from_ref(&copy)
        );
        drop(r);
        ok(&call(&home, "jeeta_work_checkin", json!({})).await);
    }
}

/// The fields a business adds to a module's record are added, filled and read by its agent, and a
/// copy of the module has its own.
#[tokio::test]
async fn an_agent_adds_fields_to_a_record_and_fills_them_and_a_copy_has_its_own() {
    let w = World::new().await;
    let (home, _, _) = with_module(&w, "prospects").await;
    let (write, args, _, _) = own_work("prospects", 1);
    let made = ok(&call(&home, write, args).await);
    let id = made["prospect"]["id"]
        .as_str()
        .or(made["id"].as_str())
        .unwrap_or_else(|| panic!("the prospect's id: {made}"));

    let fields = json!({"module_id":"prospects","fields":[{"name":"Fair","type":"text"}]});
    let out = ok(&call(&home, "jeeta_modules_fields_save", fields).await);
    let field = out["fields"][0]["key"].as_str().unwrap();
    let values = json!({"module_id":"prospects","record_id":id,"values":{field:"Hall 3"}});
    ok(&call(&home, "jeeta_modules_field_values_save", values).await);
    let read = json!({"module_id":"prospects","record_ids":[id]});
    let seen = ok(&call(&home, "jeeta_modules_fields", read).await);
    assert_eq!(seen["records"][0]["values"][field], "Hall 3", "{seen}");

    // An agent that reads the module's box sees the fields there.
    let module = json!({"module_id":"prospects"});
    let context = ok(&call(&home, "jeeta_flow_module_context", module).await);
    assert_eq!(context["own_fields"][0]["name"], "Fair", "{context}");

    let copy = open(&home, "prospects", "Second").await;
    let read = json!({"module_id":"prospects"});
    let there = ok(&copy_do(&home, &copy, "jeeta_modules_fields", read).await);
    assert_eq!(there["fields"], json!([]), "{there}");
}

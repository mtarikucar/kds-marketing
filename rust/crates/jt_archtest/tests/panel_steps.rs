//! Whatever a person can do in the panel, a connected agent can do (docs/adr/0003), through the
//! one router the binary serves: the panel's own steps and the tools a person decides, taken by
//! an API key's agent with `jeeta_panel_do` and the person's words.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use jt_app::ctx::Ctx;
use jt_app::std_impls::{RandTokenGen, SystemClock, UuidV7Gen};
use jt_app::usecases::Deps;
use jt_app::usecases::api_keys::{self, CreateKey};
use jt_app::usecases::capabilities::UowChannelCatalog;
use jt_app::usecases::panel_steps::{STEPS, sum_of};
use jt_app::usecases::records::TABLES;
use jt_app::usecases::strategy::NoopArchivedHook;
use jt_ledger::Actor;
use jt_mcp::McpState;
use jt_panel_http::{AppState, InProcess};
use jt_pg::{PgStrategyGate, PgUnitOfWork, TenantTx};
use jt_tenancy::{Permission, SystemRole, UserId, WorkspaceId};
use jt_testkit::TestDb;
use jt_testkit::fakes::{
    FakeAppConfig, FakeJobLock, ModulesReadyGate, PlainHasher, PlainSecretBox,
    RecordingTenantHosts, ScriptedRegistry,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tower::ServiceExt;

fn deps(db: &TestDb) -> Deps {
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
        job_lock: Arc::new(FakeJobLock::new()),
        compositor: Arc::new(jt_app::ports::compose::UnavailableCompositor),
        documents: Arc::new(jt_app::ports::documents::UnavailableDocumentReader),
        own_code: Arc::new(jt_app::ports::own_code::NoOwnCode),
        jeeta_tools: Arc::new(jt_app::ports::own_code::NoTools),
    }
}

/// The MCP endpoint over `db`, with the panel's steps behind it as `jeeta serve` builds it.
fn app(db: &TestDb, deps: &Deps) -> Router {
    let gate = Arc::new(ModulesReadyGate(Arc::new(PgStrategyGate::new(
        db.pool.clone(),
    ))));
    let panel = InProcess::new(AppState {
        deps: deps.clone(),
        gate: gate.clone(),
        cookie_secure: false,
        panel_dir: None,
    });
    jt_mcp::http_service(McpState::new(deps.clone(), gate).with_panel(Arc::new(panel)))
}

/// An agent: a key the person `user` issued, and its MCP session.
struct Agent {
    app: Router,
    key: String,
    session: String,
    /// The address its tools are called on.
    path: &'static str,
}

impl Agent {
    /// The agent of `user`, a member with `role`, holding what the role holds without `less`.
    async fn new(
        app: &Router,
        deps: &Deps,
        ws: WorkspaceId,
        user: UserId,
        role: SystemRole,
        less: &[Permission],
    ) -> Agent {
        let mut permissions = role.permissions();
        let mut issuer = permissions.clone();
        issuer.insert(Permission::ApiKeysManage);
        let ctx = Ctx {
            workspace_id: ws,
            actor: Actor::Human { user_id: user },
            permissions: issuer,
            role_key: Some(role.key().into()),
            now: OffsetDateTime::now_utc(),
            agent_connection_id: None,
        };
        permissions.retain(|p| !less.contains(p));
        let issued = api_keys::create(
            deps,
            &ctx,
            CreateKey {
                name: "agent".into(),
                scopes: permissions.iter().map(|p| p.key().to_owned()).collect(),
            },
        )
        .await
        .unwrap();
        let mut agent = Agent {
            app: app.clone(),
            key: issued.plaintext,
            session: String::new(),
            path: "/mcp",
        };
        let initialize = json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": { "name": "agent", "version": "1.0" } },
        });
        let resp = agent.send("/mcp", &initialize).await;
        assert_eq!(resp.status(), StatusCode::OK);
        agent.session = resp.headers()["mcp-session-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(agent.send("/mcp", &initialized).await.status().is_success());
        agent
    }

    async fn send(&self, path: &str, body: &Value) -> axum::response::Response {
        let mut req = Request::post(path)
            .header(header::HOST, "127.0.0.1")
            .header(header::AUTHORIZATION, format!("Bearer {}", self.key))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        if !self.session.is_empty() {
            req = req.header("mcp-session-id", &self.session);
        }
        let req = req.body(Body::from(body.to_string())).unwrap();
        self.app.clone().oneshot(req).await.unwrap()
    }

    /// What `tool` answers: its structured output, or the error it was refused with.
    async fn call(&self, tool: &str, arguments: Value) -> Result<Value, Value> {
        static NEXT_ID: AtomicI64 = AtomicI64::new(2);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let call = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                           "params": { "name": tool, "arguments": arguments } });
        let resp = self.send(self.path, &call).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let message = String::from_utf8(bytes.to_vec())
            .unwrap()
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
            .find(|m| m["id"] == id)
            .expect("the response message");
        let result = &message["result"];
        if result["isError"] == json!(true) {
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            return Err(serde_json::from_str(text).unwrap_or_else(|_| json!({ "text": text })));
        }
        assert!(result.is_object(), "{message}");
        Ok(result["structuredContent"].clone())
    }

    /// `step` with `input` and the person's words.
    async fn on_their_word(&self, step: &str, input: Value) -> Result<Value, Value> {
        self.on_their_word_for(step, input, "500 TL").await
    }

    async fn on_their_word_for(
        &self,
        step: &str,
        input: Value,
        amount: &str,
    ) -> Result<Value, Value> {
        let person = json!({ "said": "evet, yapabilirsin", "amount": amount });
        self.call(
            "jeeta_panel_do",
            json!({ "step": step, "input": input, "person": person }),
        )
        .await
    }
}

/// `example` with every `<...>` placeholder replaced by an id nothing has.
fn filled(example: &str) -> Value {
    let mut out = String::new();
    let mut rest = example;
    while let Some((before, after)) = rest.split_once("\"<") {
        out.push_str(before);
        out.push_str(&format!("\"{}\"", WorkspaceId::new_v7()));
        rest = after.split_once(">\"").expect("a closed placeholder").1;
    }
    out.push_str(rest);
    serde_json::from_str(&out).unwrap()
}

/// `deps` with `user` as the showcase's reviewer.
async fn reviewed_by(mut deps: Deps, user: UserId) -> Deps {
    let mut r = deps.uow.user().await.unwrap();
    let email = r.users().find_by_id(user).await.unwrap().unwrap().email;
    drop(r);
    deps.apps = Arc::new(FakeAppConfig {
        showcase_reviewers: vec![email.as_str().to_owned()],
        ..FakeAppConfig::default()
    });
    deps
}

/// Every step reaches its use case with the input its example shows: nothing is unknown to the
/// route, misshapen or missing. (The ids are nobody's, so many then answer NOT_FOUND.)
#[tokio::test]
async fn every_step_takes_the_input_its_example_shows() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = reviewed_by(deps(&db), user).await;
    let agent = Agent::new(&app(&db, &deps), &deps, ws, user, SystemRole::Owner, &[]).await;
    // A knowledge base with something in it: the modules open.
    let card = json!({ "title": "Us", "body": "We make mugs" });
    agent
        .on_their_word("strategy.card_create", card)
        .await
        .unwrap();
    let mut wrong = Vec::new();
    for step in STEPS {
        let input = filled(step.input);
        let amount = sum_of(input.as_object().unwrap()).map_or(500, |minor| minor / 100);
        let amount = format!("{amount} TL");
        let answer = agent.on_their_word_for(step.id, input, &amount);
        let Err(e) = answer.await else {
            continue;
        };
        let fits = match e["code"].as_str().unwrap_or_default() {
            "NOT_FOUND" | "CONFLICT" => true,
            // Nobody issued the example's activation code or OAuth state.
            "VALIDATION" => step.id == "billing.activate" && e["details"]["field"] == "code",
            "FORBIDDEN" => step.id == "connector.complete_oauth",
            _ => false,
        };
        if !fits {
            wrong.push(format!("{}: {e}", step.id));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A step listed as the agent's own is: nothing refuses it for want of a person.
#[tokio::test]
async fn a_step_that_needs_nobody_runs_without_words() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let agent = Agent::new(&app(&db, &deps), &deps, ws, user, SystemRole::Owner, &[]).await;
    let card = json!({ "title": "Us", "body": "We make mugs" });
    agent
        .on_their_word("strategy.card_create", card)
        .await
        .unwrap();
    let listed = agent.call("jeeta_panel_steps", json!({})).await.unwrap();
    for step in listed["steps"].as_array().unwrap() {
        if step["needs"] != "nothing" {
            continue;
        }
        let id = step["step"].as_str().unwrap();
        let input = filled(&step["input"].to_string());
        let tool = step["run_with"].as_str().unwrap();
        let answer = agent
            .call(tool, json!({ "step": id, "input": input }))
            .await;
        if let Err(e) = answer {
            assert_eq!(e["code"], "NOT_FOUND", "{id}: {e}");
        }
    }
}

/// The rows of `action` in the ledger, newest first.
async fn ledger(agent: &Agent, action: &str) -> Vec<Value> {
    let page = agent
        .call("jeeta_ledger_list", json!({ "action_prefix": action }))
        .await
        .unwrap();
    let rows = page["entries"].as_array().expect("entries").clone();
    rows.into_iter().map(|r| r["entry"].clone()).collect()
}

/// A module goes back to an earlier state from the agent's hand alone: kept, spoiled, looked at, put
/// back on the person's word with what was lost, no other module touched, and the change taken back
/// the same way.
#[tokio::test]
async fn an_agent_puts_a_module_back_on_its_persons_word() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let agent = Agent::new(&app(&db, &deps), &deps, ws, user, SystemRole::Owner, &[]).await;
    let name = |label: &str| json!({ "key": "price", "label": label, "active": true });
    let set = "jeeta_inbox_lost_reasons_set";
    let label = async || {
        let all = agent.call("jeeta_inbox_lost_reasons_list", json!({})).await;
        let all = all.unwrap();
        let found = all.as_array().expect("reasons").iter();
        let mut found = found.filter(|r| r["key"] == "price");
        found.next().expect("the reason")["label"].clone()
    };
    agent.call(set, name("Too dear")).await.unwrap();
    let silent = json!({ "key": "went_silent", "label": "Went silent", "active": true });
    agent.call(set, silent).await.unwrap();

    let take = json!({ "module_id": "inbox" });
    let kept = agent.call("jeeta_modules_snapshot_take", take).await;
    let it = json!({ "snapshot_id": kept.unwrap()["id"] });
    agent.call(set, name("Spoiled")).await.unwrap();
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query("delete from lost_reasons where key = 'went_silent'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Every other module's rows, and whatever waits to be sent.
    let elsewhere = async || {
        let mut r = deps.uow.tenant(ws).await.unwrap();
        let mut all = vec![];
        for t in TABLES {
            let queue = ["outbox", "outbound_jobs", "owner_notices"].contains(&t.name);
            if queue || (t.module.is_some() && t.name != "lost_reasons") {
                all.push((t.name, r.snapshots().rows(t.name, 0, 1_000).await.unwrap()));
            }
        }
        all
    };
    let before = elsewhere().await;
    let would = agent
        .call("jeeta_modules_snapshot_check", it.clone())
        .await
        .unwrap();
    assert_eq!(would["done"], false);
    assert_eq!(label().await, "Spoiled", "looking changes nothing");

    let unasked = json!({ "step": "modules.put_back", "input": it });
    let e = agent.call("jeeta_panel_do", unasked).await.unwrap_err();
    assert_eq!(e["details"]["next"]["step"], "modules.put_back");
    let done = agent.on_their_word("modules.put_back", it).await.unwrap();
    assert_eq!(done["done"], true);
    let did = &done["tables"][0];
    assert_eq!((&did["added"], &did["changed"]), (&json!(1), &json!(1)));
    assert_eq!(label().await, "Too dear");
    assert_eq!(elsewhere().await, before);
    let undo = json!({ "snapshot_id": done["undo"] });
    agent.on_their_word("modules.put_back", undo).await.unwrap();
    assert_eq!(label().await, "Spoiled");

    let read = json!({ "module_id": "inbox", "table": "lost_reasons" });
    let page = agent.on_their_word("modules.records_read", read).await;
    assert!(page.unwrap()["rows"].to_string().contains("Spoiled"));
}

/// One module goes back a version over MCP in this business, and the showcase's reviewer holds it
/// back everywhere but in the business that tries it first.
#[tokio::test]
async fn a_module_goes_back_a_version_over_mcp_here_or_everywhere() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = reviewed_by(deps(&db), user).await;
    let (other, other_user) = db.seed_workspace("beta").await;
    let app = app(&db, &deps);
    let reviewer = Agent::new(&app, &deps, ws, user, SystemRole::Owner, &[]).await;
    let agent = Agent::new(&app, &deps, other, other_user, SystemRole::Owner, &[]).await;
    let read = async |of: &Agent| {
        let id = json!({ "module_id": "content" });
        of.call("jeeta_modules_versions", id).await.unwrap()
    };
    let set = "modules.version_set";
    let to = |version: Value| json!({ "module_id": "content", "version": version });
    agent.on_their_word(set, to(json!(1))).await.unwrap();
    assert_eq!(read(&agent).await["version"], 1);
    assert_eq!(read(&reviewer).await["version"], 2, "only there");
    agent.on_their_word(set, to(Value::Null)).await.unwrap();
    let unsaid = json!({ "module_id": "content" });
    assert!(agent.on_their_word(set, unsaid).await.is_err(), "no choice");

    let hold = "modules.version_hold";
    let held = json!({ "module_id": "content", "version": 1, "reason": "Too long to read" });
    let e = agent.on_their_word(hold, held.clone()).await.unwrap_err();
    assert_eq!(e["code"], "FORBIDDEN");
    reviewer.on_their_word(hold, held).await.unwrap();
    let seen = read(&agent).await;
    assert_eq!(seen["version"], 1);
    assert_eq!(seen["held"]["why"], "Too long to read");
    let first = json!({ "module_id": "content", "version": 2, "workspace_id": other, "reason": "Tries it first" });
    let all = reviewer.on_their_word(hold, first).await.unwrap();
    assert_eq!(all["holds"].as_array().unwrap().len(), 2, "{all}");
    let seen = read(&agent).await;
    assert_eq!((&seen["version"], &seen["held"]), (&json!(2), &Value::Null));
    // What the business itself chose goes before what it may be at.
    agent.on_their_word(set, to(json!(1))).await.unwrap();
    assert_eq!(read(&agent).await["version"], 1);
    assert_eq!(read(&reviewer).await["version"], 1);
    for ws in [json!(other), Value::Null] {
        let go = json!({ "module_id": "content", "version": null, "workspace_id": ws });
        reviewer.on_their_word(hold, go).await.unwrap();
    }
    let free = read(&reviewer).await;
    assert_eq!((&free["version"], &free["held"]), (&json!(2), &Value::Null));
}

/// The two that kept this week's posts waiting: a goal an agent proposed, and a photo's
/// permission. The person answers in the chat, and both are recorded as theirs, with their words.
#[tokio::test]
async fn an_agent_carries_out_what_its_person_said() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let agent = Agent::new(&app(&db, &deps), &deps, ws, user, SystemRole::Owner, &[]).await;

    let proposal = json!({ "request_key": "goal-1", "kind": "goal_add",
        "body": "Five posts a week", "reason": "The shop asked for more" });
    let proposal = agent
        .call("jeeta_strategy_proposal_create", proposal)
        .await
        .unwrap();
    let accept = json!({ "proposal_id": proposal["id"] });

    // Without the person's words nothing happens, and the refusal says how to go on.
    let e = agent
        .call(
            "jeeta_panel_do",
            json!({ "step": "strategy.proposal_accept", "input": accept }),
        )
        .await
        .unwrap_err();
    assert_eq!(e["code"], "FORBIDDEN");
    assert_eq!(e["details"]["next"]["tool"], "jeeta_panel_do");
    assert_eq!(e["details"]["next"]["step"], "strategy.proposal_accept");
    assert!(ledger(&agent, "person.said").await.is_empty());

    agent
        .on_their_word("strategy.proposal_accept", accept)
        .await
        .unwrap();
    let kb = agent
        .call("jeeta_strategy_knowledge_get", json!({}))
        .await
        .unwrap();
    assert!(
        kb["goals"].to_string().contains("Five posts a week"),
        "{kb}"
    );

    let material = jt_testkit::studio_contract::seed_material(&*deps.uow, ws).await;
    let permission = json!({ "material_id": material.id, "expected_revision": 1,
        "permission": "product_only", "consent": "the customer agreed in writing" });
    let changed = agent
        .on_their_word("studio.material_permission", permission)
        .await
        .unwrap();
    assert_eq!(changed["share"]["permission"], "product_only", "{changed}");
    assert_eq!(changed["share"]["by"], json!(user), "the person decided");

    // The words stand in the ledger, put there by the agent; the step itself is the person's.
    let said = ledger(&agent, "person.said").await;
    assert_eq!(said.len(), 2);
    assert_eq!(said[0]["actor"]["kind"], "agent", "{}", said[0]);
    let text = said[0].to_string();
    assert!(text.contains("studio.material_permission") && text.contains("evet, yapabilirsin"));
}

/// A tool that refuses an agent because a person decides says how to go on, and runs on the
/// person's word: taking the "face" flag off a file.
#[tokio::test]
async fn a_tool_a_person_decides_runs_on_their_word() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let agent = Agent::new(&app(&db, &deps), &deps, ws, user, SystemRole::Owner, &[]).await;
    let material = jt_testkit::studio_contract::seed_material(&*deps.uow, ws).await;
    let tag = |revision: u64, depicts: Value| json!({ "material_id": material.id, "expected_revision": revision, "depicts": depicts });
    let flagged = agent
        .call("jeeta_studio_material_tag", tag(1, json!(["face"])))
        .await
        .unwrap();
    let revision = flagged["revision"].as_u64().unwrap();

    let e = agent
        .call("jeeta_studio_material_tag", tag(revision, json!([])))
        .await
        .unwrap_err();
    assert_eq!(e["details"]["reason"], "human_required");
    let step = e["details"]["next"]["step"].as_str().unwrap().to_owned();
    assert_eq!(step, "studio.material_tag");
    let cleared = agent
        .on_their_word(&step, tag(revision, json!([])))
        .await
        .unwrap();
    assert_eq!(cleared["tags"]["depicts"], json!([]), "{cleared}");
}

/// Money is named: a campaign is opened only with the amount the person agreed to.
#[tokio::test]
async fn a_step_that_spends_names_the_amount() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let agent = Agent::new(&app(&db, &deps), &deps, ws, user, SystemRole::Owner, &[]).await;
    let step = STEPS.iter().find(|s| s.id == "ads.campaign_open").unwrap();
    let e = agent
        .call(
            "jeeta_panel_do",
            json!({ "step": step.id, "input": filled(step.input), "person": { "said": "evet" } }),
        )
        .await
        .unwrap_err();
    assert_eq!(e["details"]["field"], "person.amount");
    assert!(ledger(&agent, "person.said").await.is_empty());
    // With it, the panel's own checks decide: this workspace has no ad budget yet.
    let e = agent
        .on_their_word(step.id, filled(step.input))
        .await
        .unwrap_err();
    assert_eq!(e["details"]["reason"], "no_general_ad_budget");
    // Another sum than the one agreed to is asked again.
    let mut more = filled(step.input);
    more["budget_minor"] = json!(5_000_000);
    let e = agent.on_their_word(step.id, more).await.unwrap_err();
    assert_eq!(e["details"]["field"], "person.amount");
}

/// The person's words reach no further than the person and the connection do.
#[tokio::test]
async fn words_give_no_permission_the_person_or_the_key_lacks() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let app = app(&db, &deps);
    let stop = json!({ "scope": { "module": "ads" }, "stopped": true, "expected_revision": 0 });

    // A key that may not pass on a person's decision.
    let deaf = Agent::new(
        &app,
        &deps,
        ws,
        user,
        SystemRole::Owner,
        &[Permission::PersonRelay],
    )
    .await;
    let e = deaf
        .on_their_word("budget.stop", stop.clone())
        .await
        .unwrap_err();
    assert_eq!(e["code"], "FORBIDDEN");
    assert_eq!(e["details"]["permission"], "person.relay");

    // A key that may, without the permission of the step itself.
    let narrow = Agent::new(
        &app,
        &deps,
        ws,
        user,
        SystemRole::Owner,
        &[Permission::BudgetManage],
    )
    .await;
    let e = narrow
        .on_their_word("budget.stop", stop.clone())
        .await
        .unwrap_err();
    assert_eq!(e["code"], "FORBIDDEN", "{e}");

    // What is nobody's here, and a writing step read as if it changed nothing.
    let full = Agent::new(&app, &deps, ws, user, SystemRole::Owner, &[]).await;
    let e = full
        .on_their_word("auth.login", json!({}))
        .await
        .unwrap_err();
    assert_eq!(e["code"], "NOT_FOUND");
    let e = full
        .call(
            "jeeta_panel_read",
            json!({ "step": "budget.stop", "input": stop }),
        )
        .await
        .unwrap_err();
    assert_eq!(e["code"], "VALIDATION");
}

/// On a module's own address the steps are that module's.
#[tokio::test]
async fn a_modules_own_address_takes_its_steps_only() {
    let db = TestDb::new().await;
    let (ws, user) = db.seed_workspace("alpha").await;
    let deps = deps(&db);
    let mut agent = Agent::new(&app(&db, &deps), &deps, ws, user, SystemRole::Owner, &[]).await;
    agent.path = "/mcp/m/ads";
    let steps = agent.call("jeeta_panel_steps", json!({})).await.unwrap();
    let steps: Vec<&str> = steps["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"].as_str().unwrap())
        .collect();
    assert!(steps.contains(&"ads.campaign_approve"), "{steps:?}");
    assert!(!steps.contains(&"strategy.card_create"), "{steps:?}");
    let card = json!({ "title": "Us", "body": "We make mugs" });
    let e = agent
        .on_their_word("strategy.card_create", card)
        .await
        .unwrap_err();
    assert_eq!(e["code"], "NOT_FOUND");
}

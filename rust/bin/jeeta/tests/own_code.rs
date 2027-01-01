//! A business's own module from its agent's hand to its owner's yes, through the use cases, the
//! real tools and the real closed box: `jeeta own-box`, this very program.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::gate::NoStrategyYet;
use jt_app::ports::own_code::Status;
use jt_app::usecases::auth::{self, RegisterInput};
use jt_app::usecases::flow::{self, EmitInput, RecordsInput, RecordsView, Side, WireInput};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::own_code::{self, DecideInput, ProposalOut, ProposeInput};
use jt_app::usecases::records;
use jt_app::usecases::topics::{self, PortInput, TopicInput};
use jt_app::usecases::{Deps, jobs};
use jt_ledger::Actor;
use jt_mcp::McpState;
use jt_own_code::{FileOwnCode, closed::Closed};
use jt_tenancy::SystemRole;
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::{Value, json};
use time::Duration;

struct World {
    deps: Deps,
    owner: Ctx,
    agent: Ctx,
    dir: std::path::PathBuf,
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn world(name: &str) -> World {
    let uow = InMemoryUow::new();
    let mut d = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "a1", "a2", "a3", "a4", "a5"])),
        ..deps(Arc::new(uow))
    };
    let registered = auth::register(
        &d,
        RegisterInput {
            email: "a@example.test".into(),
            password: "correct horse battery".into(),
            display_name: "Sahip".into(),
            workspace_name: "Alpha".into(),
        },
    )
    .await
    .unwrap();
    let session = auth::resolve_session(&d, "a1").await.unwrap();
    let ws = registered.me.current_workspace.unwrap();
    let owner = auth::ctx_for(&session, ws, FIXED_NOW).unwrap();
    jt_testkit::flows::activate_workspace(&d, ws).await;

    let dir = std::env::temp_dir().join(format!("jt-own-{name}-{}", std::process::id()));
    let cage = Closed {
        program: env!("CARGO_BIN_EXE_jeeta").into(),
        args: vec!["own-box".into()],
    };
    d.jeeta_tools = Arc::new(McpState::new(d.clone(), Arc::new(NoStrategyYet)));
    d.own_code = Arc::new(FileOwnCode::new(dir.clone(), cage.into()).unwrap());

    let trends = Blueprint {
        id: "trend-watch".into(),
        name: "Trendler".into(),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec![],
        builtin: false,
        consumes: vec![],
        produces: vec!["trend".into()],
        formats: vec![],
        answers: Default::default(),
    };
    let blueprint = Some(trends);
    modules::install(&d, &owner, "trend-watch", InstallInput { blueprint })
        .await
        .unwrap();
    let Actor::Human { user_id } = owner.actor else {
        panic!("a person registered");
    };
    let mut agent = owner.clone();
    agent.actor = Actor::Agent {
        connection_id: d.ids.uuid().into(),
        user_id,
    };
    World {
        deps: d,
        owner,
        agent,
        dir,
    }
}

const CODE: &str = r#"export default {
  title: "Takip", about: "Gelen trendleri işler", place: null, gives: ["haber"],
  uses: ["jeeta_flow_records", "jeeta_flow_emit", "jeeta_inbox_reply"],
  migrations: [{ id: "takip-1", sql: "create table takip_is(no integer primary key, ad text not null, durum text not null)" }],
  functions: {
    liste: { about: "İşler", run: (ctx) => ctx.all("select ad, durum from takip_is order by no") },
    ekle: { about: "İş ekle", write: true, input: { properties: { ad: { type: "string", minLength: 1 }, tur: { type: "string" } }, required: ["ad"] },
      run(ctx, g) { ekle(ctx, g.ad, g.tur ?? "haber"); return ctx.person.name; } },
    oldu: { internal: true, write: true, run: (ctx, g) => ctx.run("update takip_is set durum=? where no=?", g.ok ? "tamam" : "olmadı", g.no) },
    trendler: { about: "Gelenler", run: (ctx) => ctx.jeeta.read("jeeta_flow_records", { module_id: "trend-watch", view: "produced" }).records.length },
  },
  screens: { liste: { title: "İşler", html: "<b>işler</b>" } },
  on: { trend: (ctx, kayit) => {
    if (kayit.title === "MESAJ") ctx.jeeta.write("jeeta_inbox_reply", { conversation_id: "x", text: "merhaba" });
    else ekle(ctx, kayit.title, "haber");
  } },
};
function ekle(ctx, ad, tur) {
  const no = ctx.insert("insert into takip_is(ad,durum) values(?,'bekliyor')", ad);
  ctx.jeeta.write("jeeta_flow_emit", { module_id: "takip", kind: tur, title: ad, request_key: "takip-" + no }, { module: "takip", fn: "oldu", with: { no } });
}"#;
const TESTS: &str = r#"export function islenir(t) {
  t.event("takip", "trend", { title: "A" });
  t.equal(t.call("takip", "liste"), [{ ad: "A", durum: "bekliyor" }]);
  t.equal(t.effects.writes[0].tool, "jeeta_flow_emit");
}"#;

async fn propose(w: &World, code: Option<&str>) -> ProposalOut {
    let input = ProposeInput {
        module: "takip".into(),
        code: code.map(str::to_owned),
        tests: TESTS.into(),
        reason: "Trendler elle işleniyor".into(),
        replaces: None,
    };
    let p = own_code::propose(&w.deps, &w.agent, input).await.unwrap();
    assert_eq!(
        p.proposal.status,
        Status::Waiting,
        "{:#?}",
        p.proposal.report.steps
    );
    p
}
fn yes() -> DecideInput {
    DecideInput {
        yes: true,
        why: String::new(),
    }
}
async fn trend(w: &World, title: &str) {
    write(w, "trend", title).await;
}
async fn write(w: &World, topic: &str, title: &str) {
    let input = EmitInput {
        module_id: "trend-watch".into(),
        kind: topic.into(),
        title: title.into(),
        summary: String::new(),
        link: None,
        data: Some(json!({ "topic": title })),
        inputs: vec![],
        request_key: title.into(),
    };
    flow::emit(&w.deps, &w.owner, input).await.unwrap();
}
async fn given(w: &World) -> usize {
    let input = RecordsInput {
        module_id: "takip".into(),
        view: RecordsView::Produced,
        limit: None,
        topic: None,
    };
    let out = flow::records(&w.deps, &w.owner, input).await.unwrap();
    out.records.len()
}
async fn run(w: &World, name: &str, input: Value) -> Result<own_code::RunOut, AppError> {
    own_code::run(&w.deps, &w.agent, None, "takip", name, input).await
}
async fn jobs_of(w: &World) -> Value {
    run(w, "liste", json!({})).await.unwrap().result
}
fn reason(e: &AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_brings_a_module_and_only_the_owner_lets_it_in() {
    let w = world("yes").await;
    let empty = own_code::list(&w.deps, &w.agent).await.unwrap();
    assert!(empty.modules.is_empty());
    let id = propose(&w, Some(CODE)).await.proposal.id;

    // Tried before the yes, and nothing of it reaches Jeeta.
    let input = json!({"ad": "Deneme"});
    let tried = own_code::run(&w.deps, &w.agent, Some(id), "takip", "ekle", input)
        .await
        .unwrap();
    assert_eq!((tried.done.len(), tried.would.len()), (0, 1));
    assert_eq!(
        run(&w, "liste", json!({})).await.unwrap_err().code,
        ErrorCode::ModuleNotInstalled
    );

    let decide = |ctx: Ctx| {
        let deps = &w.deps;
        async move { own_code::decide(deps, &ctx, id, yes()).await }
    };
    assert_eq!(
        reason(&decide(w.agent.clone()).await.unwrap_err()),
        "human_required"
    );
    let mut member = w.owner.clone();
    member.permissions = SystemRole::Manager.permissions();
    member.role_key = Some("manager".into());
    assert_eq!(reason(&decide(member).await.unwrap_err()), "owner_only");
    let live = decide(w.owner.clone()).await.unwrap();
    assert_eq!(live.proposal.status, Status::Live);

    // It stands among Jeeta's modules, linked by what it takes and gives.
    let listed = modules::list(&w.deps, &w.owner).await.unwrap().modules;
    let row = listed.iter().find(|m| m.blueprint.id == "takip").unwrap();
    assert!(row.installed);
    assert_eq!(row.blueprint.consumes, ["trend"]);
    assert_eq!(row.blueprint.produces, ["haber"]);

    // What it asks for is done as its caller and it hears how it went.
    let ran = run(&w, "ekle", json!({"ad": "Bir"})).await.unwrap();
    assert!(ran.done.iter().all(|d| d.ok), "{:?}", ran.done);
    let ran = run(&w, "ekle", json!({"ad": "İki", "tur": "olmayan"}))
        .await
        .unwrap();
    assert!(!ran.done[0].ok);
    assert_eq!(
        jobs_of(&w).await,
        json!([{"ad": "Bir", "durum": "tamam"}, {"ad": "İki", "durum": "olmadı"}])
    );
    assert_eq!(given(&w).await, 1);

    // Another workspace sees none of it.
    let mut other = w.agent.clone();
    other.workspace_id = w.deps.ids.uuid().into();
    let there = w.deps.own_code.held(other.workspace_id).await.unwrap();
    assert!(there.modules.is_empty());

    // Taken off Jeeta's list by a person, it runs no more.
    modules::remove(&w.deps, &w.owner, "takip").await.unwrap();
    assert!(run(&w, "liste", json!({})).await.is_err());
    let removed = own_code::state(&w.deps, &w.owner).await.unwrap().removed;
    assert_eq!(removed, ["takip"]);
    modules::install(&w.deps, &w.owner, "takip", InstallInput { blueprint: None })
        .await
        .unwrap();
    assert_eq!(jobs_of(&w).await.as_array().unwrap().len(), 2);
    let removed = own_code::state(&w.deps, &w.owner).await.unwrap().removed;
    assert!(removed.is_empty());

    // One step back: the module leaves the list, too.
    let e = own_code::undo(&w.deps, &w.agent, 1).await.unwrap_err();
    assert_eq!(reason(&e), "human_required");
    let state = own_code::undo(&w.deps, &w.owner, 1).await.unwrap();
    assert!(state.modules.is_empty());
    let listed = modules::list(&w.deps, &w.owner).await.unwrap().modules;
    assert!(
        !listed
            .iter()
            .any(|m| m.blueprint.id == "takip" && m.installed)
    );
    let out = own_code::list(&w.deps, &w.agent).await.unwrap();
    assert_eq!(out.closed, ["takip"]);
}

/// The records of a module the business wrote are read out as those of the store's are; a module
/// of steps alone keeps none.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_module_of_the_business_keeps_is_read_out() {
    let w = world("records").await;
    let p = propose(&w, Some(CODE)).await;
    own_code::decide(&w.deps, &w.owner, p.proposal.id, yes())
        .await
        .unwrap();
    for name in ["bir", "iki"] {
        run(&w, "ekle", json!({ "ad": name })).await.unwrap();
    }
    let read = async |module: &str, input: Value| {
        let input = serde_json::from_value(input).unwrap();
        records::read(&w.deps, &w.owner, module, input).await
    };
    let tables = read("takip", json!({})).await.unwrap().tables;
    let kept = tables.iter().find(|t| t.name == "takip_is").unwrap();
    assert_eq!(kept.rows, 2);
    let page = json!({ "table": "takip_is", "limit": 1 });
    let first = read("takip", page).await.unwrap();
    assert_eq!(first.rows[0]["ad"], "bir");
    let page = json!({ "table": "takip_is", "after": first.next.unwrap() });
    let rest = read("takip", page).await.unwrap();
    assert_eq!(
        (rest.rows[0]["ad"].clone(), rest.next),
        (json!("iki"), None)
    );

    let none = read("trend-watch", json!({})).await.unwrap_err();
    assert_eq!(reason(&none), "no_records");
    assert!(none.message.contains("jeeta_flow_records"));
    let agents = records::read(&w.deps, &w.agent, "takip", Default::default()).await;
    assert_eq!(reason(&agents.unwrap_err()), "human_required");
}

#[tokio::test(flavor = "multi_thread")]
async fn by_itself_it_works_on_new_records_and_never_writes_to_a_customer() {
    let w = world("alone").await;
    let id = propose(&w, Some(CODE)).await.proposal.id;
    trend(&w, "Önceki").await;
    own_code::decide(&w.deps, &w.owner, id, yes())
        .await
        .unwrap();

    let tick = |n: i64| jobs::run_own_code(&w.deps, FIXED_NOW + Duration::minutes(n));
    // What came before the yes is not its work.
    let first = tick(1).await;
    assert_eq!((first.touched, first.failed), (0, 0));
    assert_eq!(jobs_of(&w).await, json!([]));

    let mut later = w.owner.clone();
    later.now = FIXED_NOW + Duration::minutes(2);
    let w = World {
        owner: later,
        deps: w.deps.clone(),
        agent: w.agent.clone(),
        dir: w.dir.clone(),
    };
    trend(&w, "Yeni").await;
    trend(&w, "MESAJ").await;
    let tick = |n: i64| jobs::run_own_code(&w.deps, FIXED_NOW + Duration::minutes(n));
    assert_eq!(tick(3).await.touched, 2);
    assert_eq!(tick(4).await.touched, 0, "a record is given once");
    assert_eq!(jobs_of(&w).await, json!([{"ad": "Yeni", "durum": "tamam"}]));
    assert_eq!(given(&w).await, 1);
    let faults = own_code::state(&w.deps, &w.agent).await.unwrap().faults;
    assert_eq!(faults.len(), 1);
    assert!(
        faults[0].error.contains("that can reach a customer"),
        "{faults:?}"
    );
}

/// It acts on a type, whatever the topic a person gave it as an input is called, and only on what
/// the map's lines bring.
#[tokio::test(flavor = "multi_thread")]
async fn it_works_on_a_topic_added_to_it_and_not_past_a_line_taken_off() {
    let mut w = world("topics").await;
    let id = propose(&w, Some(CODE)).await.proposal.id;
    own_code::decide(&w.deps, &w.owner, id, yes())
        .await
        .unwrap();
    let topic = TopicInput {
        topic: "season".into(),
        type_key: Some("trend".into()),
        label: None,
        description: None,
        fields: None,
    };
    topics::topic_save(&w.deps, &w.owner, topic).await.unwrap();
    for (module, side) in [("trend-watch", Side::Output), ("takip", Side::Input)] {
        let port = PortInput {
            module_id: module.into(),
            topic: "season".into(),
            side,
            connected: true,
            waiting: false,
        };
        topics::port_set(&w.deps, &w.owner, port).await.unwrap();
    }
    w.owner.now = FIXED_NOW + Duration::minutes(2);
    write(&w, "season", "Bayram").await;
    let tick = |n: i64| jobs::run_own_code(&w.deps, FIXED_NOW + Duration::minutes(n));
    assert_eq!(tick(3).await.touched, 1);
    assert_eq!(
        jobs_of(&w).await,
        json!([{"ad": "Bayram", "durum": "tamam"}])
    );

    let line = |connected| WireInput {
        from: "trend-watch".into(),
        to: "takip".into(),
        connected,
        kind: None,
        seat: false,
        side: None,
    };
    flow::wire(&w.deps, &w.owner, line(false)).await.unwrap();
    trend(&w, "Kesik").await;
    assert_eq!(tick(4).await.touched, 0);
    flow::wire(&w.deps, &w.owner, line(true)).await.unwrap();
    assert_eq!(tick(5).await.touched, 1);
}

/// A module that reads the flow, tells of what it saw there and asks for something on a press.
const WATCHES: &str = r#"export default {
  title: "Takip", about: "Gelenleri sayar", place: null, uses: ["jeeta_flow_records", "jeeta_sales_orders_list", "jeeta_flow_emit"], gives: ["haber"],
  migrations: [{ id: "takip-1", sql: "create table takip_is(no integer primary key, durum text not null)" }],
  functions: {
    liste: { about: "İşler", run: (ctx) => ctx.all("select durum from takip_is order by no") },
    ekle: { about: "İş ekle", write: true, run(ctx) {
      const no = ctx.insert("insert into takip_is(durum) values('bekliyor')");
      ctx.jeeta.write("jeeta_flow_emit", { module_id: "takip", kind: "haber", title: "A", request_key: "t-" + no }, { module: "takip", fn: "oldu", with: { no } });
    } },
    oldu: { internal: true, write: true, run: (ctx, g) => ctx.run("update takip_is set durum=? where no=?", g.ok ? "tamam" : g.code, g.no) },
  },
  watch: { gelen: { run: (ctx) => ctx.jeeta.read("jeeta_flow_records", { module_id: "trend-watch", view: "produced" }).records.map((r) => ({ key: r.id, title: r.title })) } },
};"#;
const WATCHES_TESTS: &str = "export function bos(t) { t.equal(t.call('takip', 'liste'), []); }";

async fn watching(w: &World) {
    let input = ProposeInput {
        module: "takip".into(),
        code: Some(WATCHES.into()),
        tests: WATCHES_TESTS.into(),
        reason: "Gelenler elle sayılıyor".into(),
        replaces: None,
    };
    let p = own_code::propose(&w.deps, &w.agent, input).await.unwrap();
    let id = p.proposal.id;
    let live = own_code::decide(&w.deps, &w.owner, id, yes())
        .await
        .unwrap();
    assert_eq!(live.proposal.status, Status::Live);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_module_saw_is_told_to_those_who_may_see_it_themselves() {
    let w = world("alerts").await;
    trend(&w, "Bir").await;
    watching(&w).await;
    jobs::run_own_code(&w.deps, FIXED_NOW + Duration::minutes(1)).await;
    let alerts = |ctx: Ctx| {
        let deps = &w.deps;
        async move { own_code::list(deps, &ctx).await.unwrap().alerts.len() }
    };
    assert_eq!(alerts(w.owner.clone()).await, 1);
    let mut other = w.owner.clone();
    let sales = w.deps.jeeta_tools.permissions("jeeta_sales_orders_list");
    for p in sales.unwrap() {
        other.permissions.remove(p);
    }
    assert_eq!(alerts(other).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_is_taken_is_not_taken_over() {
    let w = world("taken").await;
    let input = ProposeInput {
        module: "trend-watch".into(),
        code: Some(WATCHES.into()),
        tests: WATCHES_TESTS.into(),
        reason: "x".into(),
        replaces: None,
    };
    let e = own_code::propose(&w.deps, &w.agent, input)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_does_not_go_live_on_the_page_of_a_module_that_is_not_open() {
    let w = world("closed-place").await;
    let joined = CODE.replace("place: null", "place: \"calls\"");
    // On another's page it gives nothing of its own.
    let code = joined.replace(r#" gives: ["haber"],"#, "");
    let proposal = propose(&w, Some(&code)).await.proposal;
    assert_eq!(proposal.status, Status::Waiting);
    let warned = proposal.report.warnings.last().unwrap();
    assert!(warned.contains("module first"), "{warned}");
    let e = own_code::decide(&w.deps, &w.owner, proposal.id, yes())
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.message, *warned);

    modules::install(&w.deps, &w.owner, "calls", InstallInput { blueprint: None })
        .await
        .unwrap();
    let out = own_code::decide(&w.deps, &w.owner, proposal.id, yes()).await;
    assert_eq!(out.unwrap().proposal.status, Status::Live);
}

/// The server stops between keeping what a press wrote and doing in Jeeta what it asked for.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_stopped_server_left_is_told_to_the_module() {
    let mut w = world("stopped").await;
    watching(&w).await;
    let caller = jt_app::ports::own_code::Caller {
        workspace_id: w.owner.workspace_id,
        now: FIXED_NOW,
        person: jt_app::ports::own_code::Person {
            id: Some("x".into()),
            name: "Sahip".into(),
            role: None,
            permissions: vec![],
            agent: false,
        },
        ask: Arc::new(|_, _| Box::pin(async { Err("-".into()) })),
    };
    for begun in [false, true] {
        let own = &w.deps.own_code;
        let ran = own.run(&caller, None, "takip", "ekle", json!({})).await;
        let write = ran.unwrap().writes.remove(0);
        if begun {
            own.began(w.owner.workspace_id, write.id).await.unwrap();
        }
    }
    let tick = |deps: Deps| async move {
        jobs::run_own_code(&deps, FIXED_NOW + Duration::minutes(1)).await;
    };
    tick(w.deps.clone()).await;
    let waits = json!([{"durum": "bekliyor"}, {"durum": "bekliyor"}]);
    assert_eq!(jobs_of(&w).await, waits, "this server still does them");

    let cage = Closed {
        program: env!("CARGO_BIN_EXE_jeeta").into(),
        args: vec!["own-box".into()],
    };
    w.deps.own_code = Arc::new(FileOwnCode::new(w.dir.clone(), cage.into()).unwrap());
    tick(w.deps.clone()).await;
    let told = json!([{"durum": "NOT_BEGUN"}, {"durum": "UNKNOWN_OUTCOME"}]);
    assert_eq!(jobs_of(&w).await, told);
    tick(w.deps.clone()).await;
    assert_eq!(jobs_of(&w).await, told, "once");
    assert_eq!(given(&w).await, 0, "nothing is done again by itself");
}

/// What `scripts/backup.sh` does with the files directory: `cp -a` while the server is down.
#[tokio::test(flavor = "multi_thread")]
async fn a_restored_backup_goes_on_where_it_was() {
    let mut w = world("backup").await;
    watching(&w).await;
    run(&w, "ekle", json!({})).await.unwrap();
    let before = jobs_of(&w).await;

    let restored = w.dir.with_extension("restored");
    let copied = std::process::Command::new("cp")
        .arg("-a")
        .args([&w.dir, &restored])
        .status();
    assert!(copied.unwrap().success());
    std::fs::remove_dir_all(&w.dir).unwrap();
    w.dir = restored;
    let cage = Closed {
        program: env!("CARGO_BIN_EXE_jeeta").into(),
        args: vec!["own-box".into()],
    };
    w.deps.own_code = Arc::new(FileOwnCode::new(w.dir.clone(), cage.into()).unwrap());

    assert_eq!(jobs_of(&w).await, before);
    run(&w, "ekle", json!({})).await.unwrap();
    assert_ne!(jobs_of(&w).await, before, "it still works");
    let version = own_code::state(&w.deps, &w.owner).await.unwrap().version;
    own_code::undo(&w.deps, &w.owner, version).await.unwrap();
    let state = own_code::state(&w.deps, &w.owner).await.unwrap();
    assert!(state.modules.is_empty(), "and can be taken back");
}

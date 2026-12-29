//! A business's own module from its agent's hand to its owner's yes, through the use cases, the
//! real tools and the real closed box: `jeeta own-box`, this very program.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::gate::NoStrategyYet;
use jt_app::ports::own_code::Status;
use jt_app::usecases::auth::{self, RegisterInput};
use jt_app::usecases::flow::{self, EmitInput, RecordsInput, RecordsView};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::own_code::{self, DecideInput, ProposalOut, ProposeInput};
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
    d.own_code = Arc::new(FileOwnCode::new(dir.clone(), cage).unwrap());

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
    let input = EmitInput {
        module_id: "trend-watch".into(),
        kind: "trend".into(),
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
    modules::install(&w.deps, &w.owner, "takip", InstallInput { blueprint: None })
        .await
        .unwrap();
    assert_eq!(jobs_of(&w).await.as_array().unwrap().len(), 2);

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

#[tokio::test(flavor = "multi_thread")]
async fn by_itself_it_works_on_new_records_and_never_writes_to_a_customer() {
    let w = world("alone").await;
    let id = propose(&w, Some(CODE)).await.proposal.id;
    trend(&w, "Önceki").await;
    own_code::decide(&w.deps, &w.owner, id, yes())
        .await
        .unwrap();

    let tick = |n: i64| jobs::run_own_code(&w.deps, FIXED_NOW + Duration::minutes(n));
    // The first turn says since when; what came before is not its work.
    let since = w
        .deps
        .own_code
        .since(
            w.owner.workspace_id,
            "takip",
            FIXED_NOW + Duration::minutes(1),
        )
        .await
        .unwrap();
    assert_eq!(since, FIXED_NOW + Duration::minutes(1));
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
    assert!(faults[0].error.contains("müşteriye ulaşır"), "{faults:?}");
}

//! A module that runs its own code, from the business that built it to one that takes it through
//! the showcase: the use cases with the real closed box (`jeeta own-box`, this very program).
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::gate::NoStrategyYet;
use jt_app::ports::own_code::Status;
use jt_app::ports::showcase::Pricing;
use jt_app::usecases::Deps;
use jt_app::usecases::auth::{self, RegisterInput};
use jt_app::usecases::modules::{self, InstallInput};
use jt_app::usecases::own_code::{self, DecideInput, ProposeInput};
use jt_app::usecases::showcase::{self, OfferInput, ReviewInput, TRIAL, TakeInput};
use jt_app::usecases::showcase_sales::{self, BuyInput, HOLD, PayoutInput, RefundInput};
use jt_ledger::Actor;
use jt_mcp::McpState;
use jt_own_code::{FileOwnCode, closed::Closed};
use jt_tenancy::SystemRole;
use jt_testkit::fakes::{
    FIXED_NOW, FakeAppConfig, InMemoryUow, ScriptedDesk, ScriptedRegistry, deps,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

const PRICE: i64 = 100_000;
const KEY: &str = "defter";

struct World {
    deps: Deps,
    /// Who built the module, and the showcase's reviewer.
    seller: Ctx,
    buyer: Ctx,
    desk: Arc<ScriptedDesk>,
    dir: std::path::PathBuf,
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn register(d: &Deps, name: &str) -> Ctx {
    let input = RegisterInput {
        email: format!("{name}@example.test"),
        password: "correct horse battery".into(),
        display_name: "Sahip".into(),
        workspace_name: name.into(),
    };
    let me = auth::register(d, input).await.unwrap().me;
    let ws = me.current_workspace.unwrap();
    jt_testkit::flows::activate_workspace(d, ws).await;
    Ctx {
        workspace_id: ws,
        actor: Actor::Human {
            user_id: me.user_id,
        },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    }
}

async fn world(name: &str) -> World {
    let mut d = deps(Arc::new(InMemoryUow::new()));
    let dir = std::env::temp_dir().join(format!("jt-shown-{name}-{}", std::process::id()));
    let cage = Closed {
        program: env!("CARGO_BIN_EXE_jeeta").into(),
        args: vec!["own-box".into()],
    };
    let desk = Arc::new(ScriptedDesk::default());
    d.connectors = Arc::new(ScriptedRegistry::new().with_desk(desk.clone()));
    d.apps = Arc::new(FakeAppConfig {
        showcase_reviewers: vec!["acme@example.test".into()],
        ..FakeAppConfig::default()
    });
    d.jeeta_tools = Arc::new(McpState::new(d.clone(), Arc::new(NoStrategyYet)));
    d.own_code = Arc::new(FileOwnCode::new(dir.clone(), cage).unwrap());
    let (seller, buyer) = (register(&d, "acme").await, register(&d, "beta").await);
    let w = World {
        deps: d,
        seller,
        buyer,
        desk,
        dir,
    };
    w.build("Defter", "null").await;
    w
}

fn code(title: &str, place: &str) -> String {
    format!(
        r#"export default {{
  title: "{title}", about: "Not tutar", place: {place}, uses: ["jeeta_flow_records"],
  migrations: [{{ id: "defter-1", sql: "create table defter_not(no integer primary key, ad text not null)" }}],
  functions: {{
    liste: {{ about: "Notlar", run: (ctx) => ctx.all("select ad from defter_not order by no") }},
    ekle: {{ about: "Not ekle", write: true, input: {{ properties: {{ ad: {{ type: "string" }} }}, required: ["ad"] }},
      run(ctx, g) {{ ctx.insert("insert into defter_not(ad) values(?)", g.ad); return "{title}"; }} }},
  }},
  screens: {{ liste: {{ title: "Notlar", html: "<b>notlar</b>" }} }},
}};"#
    )
}
const TESTS: &str = r#"export function tutar(t) {
  t.call("defter", "ekle", { ad: "A" });
  t.equal(t.call("defter", "liste"), [{ ad: "A" }]);
}"#;

fn yes() -> DecideInput {
    DecideInput {
        yes: true,
        why: String::new(),
    }
}
#[track_caller]
fn refused<T>(r: Result<T, AppError>, reason: &str) {
    let e = r.err().expect("a refusal");
    assert_eq!(e.details["reason"].as_str(), Some(reason), "{e}");
}
fn agent(ctx: &Ctx, d: &Deps) -> Ctx {
    let Actor::Human { user_id } = ctx.actor else {
        panic!("a person");
    };
    Ctx {
        actor: Actor::Agent {
            connection_id: d.ids.uuid().into(),
            user_id,
        },
        ..ctx.clone()
    }
}

impl World {
    /// The seller's own module as it runs there.
    async fn build(&self, title: &str, place: &str) {
        let input = ProposeInput {
            module: KEY.into(),
            code: Some(code(title, place)),
            tests: TESTS.into(),
            reason: "Notlar dağınık".into(),
            replaces: None,
        };
        let p = own_code::propose(&self.deps, &self.seller, input)
            .await
            .unwrap()
            .proposal;
        assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
        own_code::decide(&self.deps, &self.seller, p.id, yes())
            .await
            .unwrap();
    }
    fn offering(&self, pricing: Pricing, code_is_read: bool) -> OfferInput {
        OfferInput {
            module_id: KEY.into(),
            offer_id: None,
            title: "Not defteri".into(),
            summary: "Notlarını tutar.".into(),
            pricing,
            note: String::new(),
            code_is_read,
        }
    }
    async fn listed(&self, pricing: Pricing) -> Uuid {
        let input = self.offering(pricing, true);
        let o = showcase::offer(&self.deps, &self.seller, input)
            .await
            .unwrap();
        let yes = ReviewInput {
            version: o.latest_version,
            list: true,
            reason: None,
        };
        showcase::review(&self.deps, &self.seller, o.offer_id, yes)
            .await
            .unwrap();
        o.offer_id
    }
    async fn run(&self, ctx: &Ctx, name: &str, input: Value) -> Result<Value, AppError> {
        let ran = own_code::run(&self.deps, ctx, None, KEY, name, input).await?;
        Ok(ran.result)
    }
    async fn notes(&self, ctx: &Ctx) -> Result<Value, AppError> {
        self.run(ctx, "liste", json!({})).await
    }
    async fn on_list(&self, ctx: &Ctx) -> bool {
        let listed = modules::list(&self.deps, ctx).await.unwrap().modules;
        listed.iter().any(|m| m.installed && m.blueprint.id == KEY)
    }
    async fn tick(&self, at: OffsetDateTime) -> showcase_sales::Ticked {
        showcase_sales::tick(&self.deps, at).await.unwrap()
    }
    /// Orders `offer` and pays for it.
    async fn paid(&self, offer: Uuid) -> Uuid {
        let payer = BuyInput {
            price_minor: PRICE,
            name: "Ada".into(),
            email: "ada@example.test".into(),
            phone: "+90 555 000 00 00".into(),
            address: "Ankara".into(),
        };
        let order = showcase_sales::buy(&self.deps, &self.buyer, offer, payer)
            .await
            .unwrap()
            .order_id;
        showcase_sales::pay_open(&self.deps, order, "203.0.113.7".into())
            .await
            .unwrap();
        let no = self
            .desk
            .charges
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .order_no
            .clone();
        let body = format!("{no},paid,{PRICE}");
        let told = showcase_sales::payment_notice(&self.deps, body.as_bytes()).await;
        assert!(told.unwrap());
        order
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn code_from_the_showcase_runs_only_after_its_new_owner_says_yes() {
    let w = world("free").await;
    w.run(&w.seller, "ekle", json!({"ad": "satıcının"}))
        .await
        .unwrap();
    let unsaid = showcase::offer(&w.deps, &w.seller, w.offering(Pricing::Free, false)).await;
    refused(unsaid, "code_is_read");
    let shown = showcase::list(&w.deps, &w.seller).await.unwrap();
    assert_eq!(shown.code_modules, [KEY]);
    showcase::offer(&w.deps, &w.seller, w.offering(Pricing::Free, true))
        .await
        .unwrap();
    // The reviewer reads the code before anybody else can have it.
    let reviews = showcase::reviews(&w.deps, &w.seller).await.unwrap();
    let read = reviews.waiting[0].code.as_ref().unwrap();
    assert!(read.code.contains("defter_not") && read.tests.contains("tutar"));
    let offer = w.listed(Pricing::Free).await;

    let seen = showcase::get(&w.deps, &w.buyer, offer).await.unwrap();
    assert!(seen.card.runs_code);
    let told = seen.code.unwrap();
    assert_eq!(told.touches[0].tool, "jeeta_flow_records");
    assert_eq!(told.screens, ["Notlar"]);

    let mine = agent(&w.buyer, &w.deps);
    let other_name = TakeInput {
        module_id: Some("notlar".into()),
    };
    refused(
        showcase::take(&w.deps, &mine, offer, other_name).await,
        "name_is_fixed",
    );
    let take = || showcase::take(&w.deps, &mine, offer, TakeInput::default());
    let waits = take().await.unwrap().proposal.unwrap();
    assert_eq!(take().await.unwrap().proposal, Some(waits), "asked once");
    assert!(w.notes(&w.buyer).await.is_err());
    assert!(!w.on_list(&w.buyer).await);
    refused(
        own_code::decide(&w.deps, &mine, waits, yes()).await,
        "human_required",
    );
    own_code::decide(&w.deps, &w.buyer, waits, yes())
        .await
        .unwrap();
    assert!(w.on_list(&w.buyer).await);
    // It comes without a record of the seller, and its records stay here.
    assert_eq!(w.notes(&w.buyer).await.unwrap(), json!([]));
    w.run(&w.buyer, "ekle", json!({"ad": "alıcının"}))
        .await
        .unwrap();
    assert_eq!(
        w.notes(&w.seller).await.unwrap(),
        json!([{"ad": "satıcının"}])
    );
    let resale = showcase::offer(&w.deps, &w.buyer, w.offering(Pricing::Free, true)).await;
    refused(resale, "not_your_module");

    // The next version waits for the same yes; the one before runs meanwhile.
    w.build("Defter 2", "null").await;
    assert_eq!(w.listed(Pricing::Free).await, offer);
    let next = take().await.unwrap().proposal.unwrap();
    let add = || w.run(&w.buyer, "ekle", json!({"ad": "x"}));
    assert_eq!(add().await.unwrap(), "Defter");
    own_code::decide(&w.deps, &w.buyer, next, yes())
        .await
        .unwrap();
    assert_eq!(add().await.unwrap(), "Defter 2");
    assert_eq!(take().await.unwrap().proposal, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_with_code_is_tried_bought_and_given_back() {
    let w = world("paid").await;
    let account = PayoutInput {
        name: "Acme Ltd".into(),
        iban: "TR330006100519786457841326".into(),
        address: "Konya".into(),
        contact: "satis@example.test".into(),
    };
    showcase_sales::payout_set(&w.deps, &w.seller, account)
        .await
        .unwrap();
    let price = Pricing::Price { price_minor: PRICE };
    let offer = w.listed(price).await;
    let tried = showcase::try_module(&w.deps, &w.buyer, offer, TakeInput::default())
        .await
        .unwrap();
    assert_eq!(tried.trial_until, Some(FIXED_NOW + TRIAL));
    own_code::decide(&w.deps, &w.buyer, tried.proposal.unwrap(), yes())
        .await
        .unwrap();
    w.run(&w.buyer, "ekle", json!({"ad": "denerken"}))
        .await
        .unwrap();

    // The trial ends: nothing of it runs, whatever is in the list.
    let ended = w.tick(FIXED_NOW + TRIAL).await;
    assert_eq!((ended.changed, ended.failed), (1, 0));
    assert!(!w.on_list(&w.buyer).await);
    assert!(w.notes(&w.buyer).await.is_err());
    let held = w.deps.own_code.held(w.buyer.workspace_id).await.unwrap();
    assert!(held.modules.is_empty());

    // Paying is the owner's yes: it runs at once, with what they wrote while they tried it.
    let order = w.paid(offer).await;
    assert!(w.on_list(&w.buyer).await);
    assert_eq!(
        w.notes(&w.buyer).await.unwrap(),
        json!([{"ad": "denerken"}])
    );
    let mine = showcase::list(&w.deps, &w.buyer).await.unwrap();
    assert!(mine.orders[0].installed);

    let whole = RefundInput {
        amount_minor: PRICE,
    };
    showcase_sales::refund(&w.deps, &w.seller, order, whole)
        .await
        .unwrap();
    assert!(!w.on_list(&w.buyer).await);
    assert!(w.notes(&w.buyer).await.is_err());
    assert_eq!(w.tick(FIXED_NOW + HOLD).await.failed, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_inside_one_of_jeetas_pages_is_not_offered() {
    let w = world("place").await;
    modules::install(
        &w.deps,
        &w.seller,
        "inbox",
        InstallInput { blueprint: None },
    )
    .await
    .unwrap();
    w.build("Defter", "\"inbox\"").await;
    let r = showcase::offer(&w.deps, &w.seller, w.offering(Pricing::Free, true)).await;
    refused(r, "stands_in_a_page");
}

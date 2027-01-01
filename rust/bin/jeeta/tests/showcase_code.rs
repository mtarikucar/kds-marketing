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
use jt_app::usecases::quality;
use jt_app::usecases::showcase::{
    self, CheckSellerInput, OfferInput, ReviewInput, StopInput, TRIAL, TakeInput,
};
use jt_app::usecases::showcase_records::{self, KEPT_FOR, PageInput};
use jt_app::usecases::showcase_sales::{
    self, BuyInput, DELIVER_WITHIN, HOLD, PayoutInput, RefundInput,
};
use jt_app::usecases::showcase_scan::Why;
use jt_app::usecases::showcase_updates::{self, KeepInput};
use jt_app::usecases::team::{self, AcceptInput, InviteInput};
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
    d.own_code = Arc::new(FileOwnCode::new(dir.clone(), cage.into()).unwrap());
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
    sorar: {{ about: "Jeeta'dan", write: true, run: (ctx) => ["jeeta_flow_records"].map((tool) => ctx.jeeta.read(tool, {{}}).n) }},
  }},
  on: {{ sale(ctx, d) {{ ctx.insert("insert into defter_not(ad) values(?)", d.title); }} }},
  screens: {{ liste: {{ title: "Notlar", html: "<b>notlar</b>" }} }},
}};"#
    )
}
const TESTS: &str = r#"export function tutar(t) {
  t.call("defter", "ekle", { ad: "A" });
  t.equal(t.call("defter", "liste"), [{ ad: "A" }]);
}
export function satis(t) {
  t.event("defter", "sale", { title: "S" });
  t.equal(t.call("defter", "liste").length, 1);
}
export function sorar(t) {
  for (const tool of ["jeeta_flow_records", "jeeta_flow_graph", "jeeta_calls_list"]) t.fake(tool, { n: 1 });
  t.ok(t.call("defter", "sorar").every((n) => n === 1));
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
        self.build_at(&self.seller, KEY, code(title, place)).await;
    }
    async fn build_at(&self, ctx: &Ctx, key: &str, code: String) {
        self.build_with(ctx, key, code, TESTS.into()).await;
    }
    async fn build_with(&self, ctx: &Ctx, key: &str, code: String, tests: String) {
        let input = ProposeInput {
            module: key.into(),
            code: Some(code.replace(KEY, key)),
            tests: tests.replace(KEY, key),
            reason: "Notlar dağınık".into(),
            replaces: None,
        };
        let p = own_code::propose(&self.deps, ctx, input)
            .await
            .unwrap()
            .proposal;
        assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
        own_code::decide(&self.deps, ctx, p.id, yes())
            .await
            .unwrap();
    }
    fn offering(&self, pricing: Pricing, code_is_read: bool) -> OfferInput {
        OfferInput {
            module_id: KEY.into(),
            offer_id: None,
            title: "Not defteri".into(),
            summary: "Keeps the notes of everybody in one place.".into(),
            pricing,
            note: "Notes are easier to find.".into(),
            code_is_read,
            health_records: Some(false),
            answers: jt_testkit::maker_answers(),
            making: Some(jt_testkit::making("tutar")),
        }
    }
    async fn listed(&self, pricing: Pricing) -> Uuid {
        self.listed_as(self.offering(pricing, true)).await
    }
    async fn listed_as(&self, input: OfferInput) -> Uuid {
        let o = showcase::offer(&self.deps, &self.seller, input)
            .await
            .unwrap();
        self.known(o.offer_id, true).await;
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
    /// The reviewer knows who sells `offer`, or no more.
    async fn known(&self, offer: Uuid, known: bool) {
        let who = known.then(|| "Ada Acar, seen on her trade register".to_owned());
        let mut platform = self.deps.uow.platform().await.unwrap();
        let seller = platform.showcase_seller(self.seller.workspace_id);
        let owners = seller.await.unwrap().owners;
        drop(platform);
        let owners = owners.into_iter().map(|o| o.email).collect();
        let input = CheckSellerInput { known, who, owners };
        showcase::check_seller(&self.deps, &self.seller, offer, input)
            .await
            .unwrap();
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
        let order = self.order(offer).await.unwrap();
        self.pay(order).await;
        order
    }
    async fn order(&self, offer: Uuid) -> Result<Uuid, AppError> {
        let payer = BuyInput {
            price_minor: PRICE,
            name: "Ada".into(),
            email: "ada@example.test".into(),
            phone: "+90 555 000 00 00".into(),
            address: "Ankara".into(),
        };
        let bought = showcase_sales::buy(&self.deps, &self.buyer, offer, payer).await?;
        Ok(bought.order_id)
    }
    async fn pay(&self, order: Uuid) {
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
    }
    async fn paid_to(&self) {
        let account = PayoutInput {
            name: "Acme Ltd".into(),
            iban: "TR330006100519786457841326".into(),
            address: "Konya".into(),
            contact: "satis@example.test".into(),
        };
        showcase_sales::payout_set(&self.deps, &self.seller, account)
            .await
            .unwrap();
    }
    /// The buyer has version 1 of what is listed, with one record of their own.
    async fn taken(&self) -> Uuid {
        let offer = self.listed(Pricing::Free).await;
        self.take_at(&self.buyer, offer, "B").await;
        offer
    }
    /// `ctx` takes `offer` and writes one record of its own, `ad`.
    async fn take_at(&self, ctx: &Ctx, offer: Uuid, ad: &str) {
        let taken = showcase::take(&self.deps, ctx, offer, TakeInput::default());
        let asked = taken.await.unwrap().proposal.unwrap();
        own_code::decide(&self.deps, ctx, asked, yes())
            .await
            .unwrap();
        self.run(ctx, "ekle", json!({"ad": ad})).await.unwrap();
    }
    /// The seller lists `code` as the next version; answers how many versions then arrived.
    async fn next(&mut self, code: String) -> u64 {
        self.next_with(code, TESTS.into()).await
    }
    async fn next_with(&mut self, code: String, tests: String) -> u64 {
        self.seller.now += time::Duration::minutes(5);
        self.build_with(&self.seller, KEY, code, tests).await;
        self.listed(Pricing::Free).await;
        self.arrive().await
    }
    async fn arrive(&self) -> u64 {
        showcase_updates::arrive(&self.deps, self.buyer.workspace_id, self.seller.now)
            .await
            .unwrap()
    }
    async fn page(&self, offer: Uuid, table: Option<&str>, after: u64) -> Result<Value, AppError> {
        let input = PageInput {
            table: table.map(str::to_owned),
            after,
            limit: Some(1),
        };
        let page = showcase_records::page(&self.deps, &self.buyer, offer, input).await?;
        Ok(json!(page))
    }
    async fn clear_up(&self, at: OffsetDateTime) -> u64 {
        showcase_records::clear_up(&self.deps, self.buyer.workspace_id, at)
            .await
            .unwrap()
    }
    /// When the records of `offer` are deleted, as the buyer reads it.
    async fn deleted_at(&self, offer: Uuid) -> Option<OffsetDateTime> {
        let state = own_code::state(&self.deps, &self.buyer).await.unwrap();
        let mut kept = state.records.into_iter();
        kept.find(|r| r.offer_id == offer).unwrap().deleted_at
    }
    async fn remove(&self) {
        modules::remove(&self.deps, &self.buyer, KEY).await.unwrap();
    }
    async fn here(&self, offer: Uuid) -> showcase::TakenOut {
        let seen = showcase::get(&self.deps, &self.buyer, offer).await;
        seen.unwrap().card.taken.unwrap()
    }
    async fn undo(&self) -> Result<(), AppError> {
        let last = self.deps.own_code.history(self.buyer.workspace_id).await?;
        let n = last.versions[0].n;
        own_code::undo(&self.deps, &self.buyer, n).await.map(|_| ())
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
    // What its maker answered for it came with it.
    let here = quality::read(&w.deps, &w.buyer, Some(KEY)).await.unwrap();
    assert!(here[0].answers.iter().all(|a| a.state.is_some()));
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
    w.paid_to().await;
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
    assert!(w.undo().await.is_err(), "no step back brings it here again");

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
    let e = r.err().unwrap();
    assert_eq!(e.details["check"], "stands_alone", "{e}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trial_ends_whatever_waits_and_whatever_was_done_since() {
    let w = world("ends").await;
    w.build_at(&w.buyer, "kendi", code("Kendi", "null")).await;
    let offer = w.listed(Pricing::Quote).await;
    let try_it = || showcase::try_module(&w.deps, &w.buyer, offer, TakeInput::default());
    let first = try_it().await.unwrap();
    refused(try_it().await, "tried_already");
    // Refused at first, asked for again while its days run.
    let no = DecideInput {
        yes: false,
        why: "Şimdi değil".into(),
    };
    own_code::decide(&w.deps, &w.buyer, first.proposal.unwrap(), no)
        .await
        .unwrap();
    let card = showcase::get(&w.deps, &w.buyer, offer).await.unwrap().card;
    let taken = card.taken.unwrap();
    assert!(card.can_try && !taken.runs && taken.waits.is_none());
    let again = try_it().await.unwrap();
    assert_eq!(again.trial_until, first.trial_until);
    let card = showcase::get(&w.deps, &w.buyer, offer).await.unwrap().card;
    assert_eq!(card.taken.unwrap().waits, again.proposal);
    own_code::decide(&w.deps, &w.buyer, again.proposal.unwrap(), yes())
        .await
        .unwrap();
    // A change of the business's own after it, and as many proposals as may wait.
    w.build_at(&w.buyer, "kendi", code("Kendi 2", "null")).await;
    for n in 0..5 {
        let input = ProposeInput {
            module: format!("yeni{n}"),
            code: Some(code("Yeni", "null").replace(KEY, &format!("yeni{n}"))),
            tests: TESTS.replace(KEY, &format!("yeni{n}")),
            reason: "Denensin".into(),
            replaces: None,
        };
        own_code::propose(&w.deps, &w.buyer, input).await.unwrap();
    }
    let ended = w.tick(FIXED_NOW + TRIAL).await;
    assert_eq!((ended.changed, ended.failed), (1, 0));
    assert!(w.notes(&w.buyer).await.is_err());
    // One step back is a step of the business's own module.
    w.undo().await.unwrap();
    let held = w.deps.own_code.held(w.buyer.workspace_id).await.unwrap();
    let titles: Vec<_> = held.modules.iter().map(|m| m.title.as_str()).collect();
    assert_eq!(titles, ["Kendi"]);
    refused(try_it().await, "tried_already");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_paid_back_does_not_run_after_a_late_yes() {
    let mut w = world("late").await;
    w.paid_to().await;
    let price = Pricing::Price { price_minor: PRICE };
    let offer = w.listed(price.clone()).await;
    let order = w.order(offer).await.unwrap();
    // The owner did not read what was listed after the order: it waits for them.
    w.seller.now += time::Duration::minutes(5);
    w.build("Defter 2", "null").await;
    assert_eq!(w.listed(price).await, offer);
    w.pay(order).await;
    assert!(w.notes(&w.buyer).await.is_err());
    let waits = || async {
        let own = w.deps.own_code.history(w.buyer.workspace_id).await;
        let all = own.unwrap().proposals;
        all.into_iter().find(|p| p.status == Status::Waiting)
    };
    let waiting = waits().await.unwrap().id;
    let back = w.tick(FIXED_NOW + DELIVER_WITHIN).await;
    assert_eq!((back.changed, back.failed), (1, 0));
    assert!(waits().await.is_none());
    assert!(
        own_code::decide(&w.deps, &w.buyer, waiting, yes())
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_in_the_way_is_said_before_the_money_moves() {
    let w = world("name").await;
    w.paid_to().await;
    let offer = w.listed(Pricing::Price { price_minor: PRICE }).await;
    w.build_at(&w.buyer, KEY, code("Benimki", "null")).await;
    let seen = showcase::get(&w.deps, &w.buyer, offer).await.unwrap();
    assert_eq!(seen.clashes_with.as_deref(), Some("Benimki"));
    refused(w.order(offer).await, "clashes");
    let tried = showcase::try_module(&w.deps, &w.buyer, offer, TakeInput::default()).await;
    refused(tried, "clashes");
    // Whoever has the module has its records under its name: another module is another offer.
    w.build_at(&w.seller, "ajanda", code("Ajanda", "null"))
        .await;
    let other = OfferInput {
        module_id: "ajanda".into(),
        offer_id: Some(offer),
        ..w.offering(Pricing::Free, true)
    };
    refused(
        showcase::offer(&w.deps, &w.seller, other).await,
        "another_module",
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_reviewer_stops_a_version_everywhere_and_sees_what_ran() {
    let w = world("stop").await;
    let offer = w.listed(Pricing::Free).await;
    let taken = showcase::take(&w.deps, &w.buyer, offer, TakeInput::default())
        .await
        .unwrap();
    own_code::decide(&w.deps, &w.buyer, taken.proposal.unwrap(), yes())
        .await
        .unwrap();
    w.run(&w.buyer, "ekle", json!({"ad": "B"})).await.unwrap();
    let running = showcase::reviews(&w.deps, &w.seller).await.unwrap().running;
    assert_eq!((running.len(), running[0].businesses), (1, 1));
    assert_eq!((running[0].offer_id, running[0].version), (offer, Some(1)));
    assert!(running[0].runs == 1 && running[0].stopped.is_none());
    assert_eq!(running[0].days[0].runs, running[0].runs);

    let stop = |stop| StopInput {
        version: 1,
        stop,
        reason: stop.then(|| "It reads too much".into()),
    };
    refused(
        showcase::stop(&w.deps, &w.buyer, offer, stop(true)).await,
        "not_a_reviewer",
    );
    showcase::stop(&w.deps, &w.seller, offer, stop(true))
        .await
        .unwrap();
    refused(w.notes(&w.buyer).await, "stopped");
    // Nor does it come back by changing it here.
    let change = own_code::ProposeInput {
        module: KEY.into(),
        code: Some("export default 1".into()),
        tests: String::new(),
        reason: "neden".into(),
        replaces: None,
    };
    refused(
        own_code::propose(&w.deps, &w.buyer, change).await,
        "stopped",
    );
    let list = own_code::list(&w.deps, &w.buyer).await.unwrap();
    assert!(list.modules.is_empty());
    assert_eq!(list.stopped[0].why, "It reads too much");
    let shown = showcase::list(&w.deps, &w.seller).await.unwrap();
    assert_eq!(shown.own[0].stopped[0].version, 1);
    assert_eq!(shown.own[0].listed_version, None);
    assert_eq!(
        w.notes(&w.seller).await.unwrap(),
        json!([]),
        "the seller's own module is not what was taken"
    );

    showcase::stop(&w.deps, &w.seller, offer, stop(false))
        .await
        .unwrap();
    assert_eq!(w.notes(&w.buyer).await.unwrap(), json!([{"ad": "B"}]));
    refused(
        showcase::stop(&w.deps, &w.seller, offer, stop(false)).await,
        "not_stopped",
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_version_that_may_do_no_more_arrives_by_itself_and_can_be_undone() {
    let mut w = world("arrives").await;
    let offer = w.taken().await;
    assert_eq!(w.next(code("Defter 2", "null")).await, 1);
    let here = w.here(offer).await;
    assert_eq!((here.version, here.newer, here.waits), (2, false, None));
    let ran = w.run(&w.buyer, "ekle", json!({"ad": "C"})).await.unwrap();
    assert_eq!(ran, "Defter 2");
    assert_eq!(w.arrive().await, 0, "once");
    w.undo().await.unwrap();
    assert_eq!(w.here(offer).await.version, 1);
    assert_eq!(w.arrive().await, 0, "what was taken back stays back");
    // The next one arrives again.
    assert_eq!(w.next(code("Defter 3", "null")).await, 1);
    assert_eq!(w.here(offer).await.version, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_that_may_do_more_waits_for_the_owner() {
    let mut w = world("grows").await;
    let offer = w.taken().await;
    let tool = r#"["jeeta_flow_records", "jeeta_flow_graph"]"#;
    let more = code("Defter 2", "null").replace(r#"["jeeta_flow_records"]"#, tool);
    assert_eq!(w.next(more).await, 0);
    let here = w.here(offer).await;
    assert!(here.version == 1 && here.newer);
    assert_eq!(w.arrive().await, 0, "asked once");
    own_code::decide(&w.deps, &w.buyer, here.waits.unwrap(), yes())
        .await
        .unwrap();
    assert_eq!(w.here(offer).await.version, 2);
    // So does one that opens to everybody what only some could press.
    let shut = |t| {
        code(t, "null").replace(
            "write: true,",
            r#"write: true, needs: ["capabilities.manage"],"#,
        )
    };
    let mut w = world("opens").await;
    w.seller.now += time::Duration::minutes(1);
    w.build_at(&w.seller, KEY, shut("Defter")).await;
    let offer = w.taken().await;
    // The same door under another name.
    let renamed = code("Defter 2", "null").replace("    ekle:", "    yaz:");
    let renamed = renamed.replace(r#"return "Defter 2""#, r#"return "yaz""#);
    let tests = TESTS.replace(r#""ekle""#, r#""yaz""#);
    assert_eq!(w.next_with(renamed, tests).await, 0);
    let here = w.here(offer).await;
    assert!(here.version == 1 && here.waits.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_that_does_not_hold_stays_out_and_the_old_one_runs() {
    let mut w = world("breaks").await;
    let offer = w.taken().await;
    // It holds on the seller's empty records and not on the buyer's.
    let step = r#"{ id: "defter-2", sql: "create table tek(x integer check (x = 0)); insert into tek select count(*) from defter_not" }],"#;
    let broken = code("Defter 2", "null").replace("}],", &format!("}}, {step}"));
    assert_eq!(w.next(broken).await, 0);
    let here = w.here(offer).await;
    assert_eq!((here.version, here.newer), (1, true));
    assert_eq!(w.notes(&w.buyer).await.unwrap(), json!([{"ad": "B"}]));
    let tries = |all: Vec<jt_app::ports::own_code::Proposal>| all.len();
    let ws = w.buyer.workspace_id;
    let tried = tries(w.deps.own_code.history(ws).await.unwrap().proposals);
    assert_eq!(w.arrive().await, 0);
    let again = tries(w.deps.own_code.history(ws).await.unwrap().proposals);
    assert_eq!((tried, again), (2, 2), "not tried again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_kept_at_its_version_and_one_changed_here_stay_as_they_are() {
    let mut w = world("pinned").await;
    let offer = w.taken().await;
    let keep = |keep| KeepInput { keep };
    let nobody = showcase_updates::keep(&w.deps, &w.seller, offer, keep(true)).await;
    refused(nobody, "not_taken");
    showcase_updates::keep(&w.deps, &w.buyer, offer, keep(true))
        .await
        .unwrap();
    assert_eq!(w.next(code("Defter 2", "null")).await, 0);
    assert!(w.here(offer).await.keeps_version);
    showcase_updates::keep(&w.deps, &w.buyer, offer, keep(false))
        .await
        .unwrap();
    assert_eq!(w.arrive().await, 1);
    w.buyer.now = w.seller.now;
    w.build_at(&w.buyer, KEY, code("Benim defterim", "null"))
        .await;
    assert_eq!(w.next(code("Defter 3", "null")).await, 0);
    let ran = w.run(&w.buyer, "ekle", json!({"ad": "C"})).await.unwrap();
    assert_eq!(ran, "Benim defterim");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_waits_behind_a_change_the_owner_has_not_answered() {
    let mut w = world("behind").await;
    w.taken().await;
    let change = ProposeInput {
        module: KEY.into(),
        code: Some(code("Benim defterim", "null")),
        tests: TESTS.into(),
        reason: "Adı bizim olsun".into(),
        replaces: None,
    };
    let asked = own_code::propose(&w.deps, &w.buyer, change).await.unwrap();
    assert_eq!(w.next(code("Defter 2", "null")).await, 0);
    let id = asked.proposal.id;
    let back = own_code::take_back(&w.deps, &w.buyer, id, "vazgeçtim").await;
    back.unwrap();
    assert_eq!(w.arrive().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_bought_during_its_trial_gets_the_version_listed_meanwhile() {
    let mut w = world("bought").await;
    w.paid_to().await;
    let price = Pricing::Price { price_minor: PRICE };
    let offer = w.listed(price.clone()).await;
    let tried = showcase::try_module(&w.deps, &w.buyer, offer, TakeInput::default()).await;
    let asked = tried.unwrap().proposal.unwrap();
    own_code::decide(&w.deps, &w.buyer, asked, yes())
        .await
        .unwrap();
    w.seller.now += time::Duration::minutes(5);
    w.build("Defter 2", "null").await;
    w.listed(price).await;
    assert_eq!(w.arrive().await, 0, "a trial stays as it is");
    w.paid(offer).await;
    w.arrive().await;
    assert_eq!(w.here(offer).await.version, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_records_of_a_taken_module_are_read_out_page_by_page() {
    let w = world("pages").await;
    let offer = w.taken().await;
    w.run(&w.buyer, "ekle", json!({"ad": "C"})).await.unwrap();
    let tables = json!([{"name": "defter_not", "rows": 2}]);
    assert_eq!(
        w.page(offer, None, 0).await.unwrap(),
        json!({"tables": tables, "rows": [], "next": null})
    );
    let first = w.page(offer, Some("defter_not"), 0).await.unwrap();
    assert_eq!(first["rows"], json!([{"no": 1, "ad": "B"}]));
    assert_eq!(first["next"], 1);
    let last = w.page(offer, Some("defter_not"), 1).await.unwrap();
    assert_eq!(last["rows"], json!([{"no": 2, "ad": "C"}]));
    assert!(w.page(offer, Some("_migrations"), 0).await.is_err());
    let stranger = PageInput::default();
    let other = showcase_records::page(&w.deps, &w.seller, offer, stranger).await;
    assert!(other.is_err(), "they are not the seller's");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_records_of_a_removed_module_stay_thirty_days_and_go_with_every_copy() {
    let mut w = world("ends").await;
    // The buyer's own module is none of it.
    w.build_at(&w.buyer, "ajanda", code("Ajanda", "null")).await;
    let own = |w: &World| {
        let (deps, buyer) = (w.deps.clone(), w.buyer.clone());
        async move {
            let ran = own_code::run(&deps, &buyer, None, "ajanda", "liste", json!({})).await;
            ran.unwrap().result
        }
    };
    let offer = w.taken().await;
    assert_eq!(w.next(code("Defter 2", "null")).await, 1);
    assert_eq!(w.deleted_at(offer).await, None);
    w.remove().await;
    let gone = FIXED_NOW + time::Duration::hours(1);
    assert_eq!(w.clear_up(gone).await, 0);
    assert_eq!(w.deleted_at(offer).await, Some(gone + KEPT_FOR));
    let day = time::Duration::DAY;
    assert_eq!(w.clear_up(gone + KEPT_FOR - day).await, 0);
    assert!(w.page(offer, Some("defter_not"), 0).await.is_ok());

    assert_eq!(w.clear_up(gone + KEPT_FOR).await, 1);
    assert!(w.page(offer, None, 0).await.is_err());
    let state = own_code::state(&w.deps, &w.buyer).await.unwrap();
    assert!(state.records.is_empty());
    let dir = w.dir.join(w.buyer.workspace_id.to_string());
    for left in [dir.clone(), dir.join("kept")] {
        for f in std::fs::read_dir(left).unwrap().flatten() {
            let of = std::fs::read(f.path()).unwrap_or_default();
            let theirs = f.file_name() != "state.sqlite" && f.path().is_file();
            let found = of.windows(10).any(|b| b == b"defter_not");
            assert!(!(theirs && found), "{:?}", f.path());
        }
    }
    assert_eq!(own(&w).await, json!([]));
    assert_eq!(w.clear_up(gone + KEPT_FOR + day).await, 0);
    // Taken again, it begins empty.
    let taken = showcase::take(&w.deps, &w.buyer, offer, TakeInput::default());
    let asked = taken.await.unwrap().proposal.unwrap();
    own_code::decide(&w.deps, &w.buyer, asked, yes())
        .await
        .unwrap();
    assert_eq!(w.notes(&w.buyer).await.unwrap(), json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_taken_again_in_time_has_its_records() {
    let w = world("again").await;
    let offer = w.taken().await;
    w.remove().await;
    w.clear_up(FIXED_NOW).await;
    let taken = showcase::take(&w.deps, &w.buyer, offer, TakeInput::default());
    taken.await.unwrap();
    assert_eq!(w.clear_up(FIXED_NOW + KEPT_FOR).await, 0);
    assert_eq!(w.deleted_at(offer).await, None);
    assert_eq!(w.notes(&w.buyer).await.unwrap(), json!([{"ad": "B"}]));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_trial_wrote_goes_thirty_days_after_it() {
    let w = world("trialends").await;
    w.paid_to().await;
    let offer = w.listed(Pricing::Price { price_minor: PRICE }).await;
    let tried = showcase::try_module(&w.deps, &w.buyer, offer, TakeInput::default()).await;
    let asked = tried.unwrap().proposal.unwrap();
    own_code::decide(&w.deps, &w.buyer, asked, yes())
        .await
        .unwrap();
    w.run(&w.buyer, "ekle", json!({"ad": "B"})).await.unwrap();
    let over = FIXED_NOW + TRIAL;
    w.tick(over).await;
    assert_eq!(w.clear_up(over).await, 0);
    assert_eq!(w.deleted_at(offer).await, Some(over + KEPT_FOR));
    assert!(w.page(offer, Some("defter_not"), 0).await.is_ok());
    assert_eq!(w.clear_up(over + KEPT_FOR).await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_taken_again_with_a_version_of_the_same_code_is_in_use() {
    let w = world("samecode").await;
    let offer = w.taken().await;
    w.remove().await;
    w.clear_up(FIXED_NOW).await;
    // Only what the seller says of it is new, not its code.
    let mut input = w.offering(Pricing::Free, true);
    input.summary = "Keeps all the notes of everybody in one place.".into();
    assert_eq!(w.listed_as(input).await, offer);
    let taken = showcase::take(&w.deps, &w.buyer, offer, TakeInput::default());
    let asked = taken.await.unwrap().proposal.unwrap();
    own_code::decide(&w.deps, &w.buyer, asked, yes())
        .await
        .unwrap();
    assert_eq!(w.clear_up(FIXED_NOW + KEPT_FOR).await, 0);
    assert_eq!(w.deleted_at(offer).await, None);
    assert_eq!(w.notes(&w.buyer).await.unwrap(), json!([{"ad": "B"}]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_put_inside_one_of_jeetas_pages_is_in_use() {
    let w = world("inside").await;
    let offer = w.taken().await;
    let as_it_is = modules::InstallInput { blueprint: None };
    modules::install(&w.deps, &w.buyer, "inbox", as_it_is)
        .await
        .unwrap();
    let inside = code("Defter", "\"inbox\"");
    w.build_at(&w.buyer, KEY, inside).await;
    assert!(!w.on_list(&w.buyer).await);
    assert_eq!(w.clear_up(FIXED_NOW).await, 0);
    assert_eq!(w.clear_up(FIXED_NOW + KEPT_FOR).await, 0);
    assert_eq!(w.deleted_at(offer).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_modules_unanswered_version_goes_with_its_records() {
    let mut w = world("unanswered").await;
    let offer = w.taken().await;
    let more = code("Defter", "null").replace("jeeta_flow_records", "jeeta_calls_list");
    assert_eq!(w.next(more).await, 0);
    assert!(w.here(offer).await.waits.is_some());
    w.remove().await;
    assert_eq!(w.clear_up(FIXED_NOW).await, 0);
    assert_eq!(w.clear_up(FIXED_NOW + KEPT_FOR).await, 1);
    assert!(w.page(offer, None, 0).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_with_code_is_listed_once_its_seller_is_known() {
    let w = world("seller").await;
    let send = || showcase::offer(&w.deps, &w.seller, w.offering(Pricing::Free, true));
    let unsaid = OfferInput {
        health_records: None,
        ..w.offering(Pricing::Free, true)
    };
    let unsaid = showcase::offer(&w.deps, &w.seller, unsaid).await;
    refused(unsaid, "health_records");
    let offer = send().await.unwrap().offer_id;
    let yes = || ReviewInput {
        version: 1,
        list: true,
        reason: None,
    };
    let list = || showcase::review(&w.deps, &w.seller, offer, yes());
    refused(list().await, "seller_unknown");
    let shown = showcase::list(&w.deps, &w.seller).await.unwrap();
    assert!(!shown.seller_known);

    let who = |who: Option<&str>| CheckSellerInput {
        known: true,
        who: who.map(str::to_owned),
        owners: vec!["acme@example.test".into()],
    };
    let check = |ctx, input| showcase::check_seller(&w.deps, ctx, offer, input);
    refused(check(&w.buyer, who(Some("me"))).await, "not_a_reviewer");
    assert!(check(&w.seller, who(None)).await.is_err());
    let another = CheckSellerInput {
        owners: vec!["ada@example.test".into()],
        ..who(Some("Ada Acar"))
    };
    refused(check(&w.seller, another).await, "owners_changed");
    let after = check(&w.seller, who(Some("Ada Acar"))).await.unwrap();
    let seller = after.waiting[0].seller_is.as_ref().unwrap();
    assert!(seller.known && seller.checked_at == Some(FIXED_NOW));
    assert_eq!(seller.who.as_deref(), Some("Ada Acar"));
    assert_eq!(seller.owners, ["acme@example.test"]);
    list().await.unwrap();

    // Sent again with nothing new it is listed at once, but not from a seller nobody knows.
    let state = send().await.unwrap().state;
    assert_eq!(state, jt_app::ports::showcase::VersionState::Listed);
    w.known(offer, false).await;
    let state = send().await.unwrap().state;
    assert_eq!(state, jt_app::ports::showcase::VersionState::Pending);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_arrives_by_itself_from_a_business_that_changed_hands() {
    let mut w = world("hands").await;
    let offer = w.taken().await;
    let new = InviteInput {
        email: "new@example.test".into(),
        role_key: "owner".into(),
    };
    let new = team::invite(&w.deps, &w.seller, new).await.unwrap();
    w.seller.now += time::Duration::minutes(5);
    w.build("Defter 2", "null").await;
    w.listed(Pricing::Free).await;
    let new = AcceptInput {
        token: new.invite_token,
        password: Some("correct horse battery".into()),
        display_name: Some("Yeni".into()),
        principal: None,
    };
    team::accept_invite(&w.deps, new).await.unwrap();
    assert_eq!(w.arrive().await, 0);
    let here = w.here(offer).await;
    assert_eq!((here.version, here.newer), (1, true));
    // The reviewer sees who it was and that somebody else owns it as well.
    let seen = showcase::reviews(&w.deps, &w.seller).await.unwrap();
    let seller = seen.listed[0].seller_is.as_ref().unwrap();
    assert!(!seller.known && seller.who.is_some() && seller.owners.len() == 2);
    w.known(offer, true).await;
    assert_eq!(w.arrive().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_reviewer_sees_what_is_new_and_what_to_look_at_twice() {
    let mut w = world("news").await;
    showcase::offer(&w.deps, &w.seller, w.offering(Pricing::Free, true))
        .await
        .unwrap();
    let first = async |w: &World| {
        let seen = showcase::reviews(&w.deps, &w.seller).await.unwrap();
        seen.waiting.into_iter().next()
    };
    let seen = first(&w).await.unwrap();
    assert!(seen.news.is_none() && seen.findings.is_empty());
    w.listed(Pricing::Free).await;
    w.seller.now += time::Duration::minutes(5);
    let more = code("Defter 2", "null")
        .replace(
            r#"["jeeta_flow_records"]"#,
            r#"["jeeta_flow_records", "jeeta_flow_graph"]"#,
        )
        .replace(
            "run(ctx, g) {",
            "run(ctx, g) { const site = 'https://a.example';",
        );
    w.build_at(&w.seller, KEY, more).await;
    let next = OfferInput {
        health_records: Some(true),
        ..w.offering(Pricing::Free, true)
    };
    showcase::offer(&w.deps, &w.seller, next).await.unwrap();
    let seen = first(&w).await.unwrap();
    assert!(seen.health_records);
    let whys: Vec<_> = seen.findings.iter().map(|f| f.why).collect();
    assert_eq!(whys, [Why::Address]);
    let news = seen.news.unwrap();
    assert!(news.may_do_more);
    let tools: Vec<_> = news.touches.iter().map(|t| t.tool.as_str()).collect();
    assert_eq!((news.since, tools), (2, vec!["jeeta_flow_graph"]));
    assert!(news.code.contains("+") && news.code.contains("-") && news.tests.is_empty());
    // It cannot go on as one that keeps none.
    let none = showcase::offer(&w.deps, &w.seller, w.offering(Pricing::Free, true)).await;
    refused(none, "keeps_health_records");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_asks_jeeta_as_the_business_it_runs_in() {
    let mut w = world("asks").await;
    let other = register(&w.deps, "gamma").await;
    for (ctx, own) in [(&w.seller, "own_a"), (&w.buyer, "own_b"), (&other, "own_c")] {
        w.build_at(ctx, own, code(own, "null")).await;
    }
    // Its answer: the modules of the business's own that Jeeta shows it, and its notes.
    let sees = r#"[ctx.jeeta.read("jeeta_flow_graph", {}).nodes.map((n) => n.id).filter((id) => id.startsWith("own_")), ctx.all("select ad from defter_not")]"#;
    let asks = code("Defter", "null")
        .replace(r#"ctx.all("select ad from defter_not order by no")"#, sees)
        .replace("jeeta_flow_records", "jeeta_flow_graph");
    let fake = r#"tutar(t) { t.fake("jeeta_flow_graph", { nodes: [] });"#;
    let tests = TESTS
        .replace(r#"[{ ad: "A" }]"#, r#"[[], [{ ad: "A" }]]"#)
        .replace("tutar(t) {", fake)
        .replace("satis(t) {", &fake.replace("tutar", "satis"))
        .replace(".length, 1)", "[1].length, 1)");
    w.seller.now += time::Duration::minutes(1);
    w.build_with(&w.seller, KEY, asks, tests).await;
    let offer = w.taken().await;
    w.take_at(&other, offer, "G").await;
    w.run(&w.seller, "ekle", json!({"ad": "S"})).await.unwrap();
    for (ctx, seen) in [
        (&w.seller, json!([["own_a"], [{"ad": "S"}]])),
        (&w.buyer, json!([["own_b"], [{"ad": "B"}]])),
        (&other, json!([["own_c"], [{"ad": "G"}]])),
    ] {
        assert_eq!(w.notes(ctx).await.unwrap(), seen);
    }
}

/// A module somebody wrote in an hour, held against what every module on sale is held against.
#[tokio::test(flavor = "multi_thread")]
async fn a_module_with_code_that_falls_short_is_refused_with_everything_it_lacks() {
    let w = world("short").await;
    let code = r#"export default {
  title: "Ajanda", about: "Keeps appointments", place: null, uses: ["jeeta_flow_records"],
  migrations: [{ id: "ajanda-1", sql: "create table ajanda_kisi(no integer primary key, phone text not null)" }],
  functions: {
    ekle: { about: "Adds somebody", write: true, input: { properties: { phone: { type: "string" } }, required: ["phone"] },
      run(ctx, g) { ctx.insert("insert into ajanda_kisi(phone) values(?)", g.phone); } },
    kac: { about: "How many there are", run: (ctx) => ctx.one("select count(*) n from ajanda_kisi").n },
  },
  screens: { ekle: { title: "Add", html: '<input id="phone"><img src="a.png">' } },
};"#;
    let tests = r#"export function ekler(t) { t.call("ajanda", "ekle", { phone: "1" }); }"#;
    w.build_with(&w.seller, "ajanda", code.into(), tests.into())
        .await;
    let bad = OfferInput {
        module_id: "ajanda".into(),
        making: Some(jt_testkit::making("no such test")),
        ..w.offering(Pricing::Free, true)
    };
    let e = showcase::offer(&w.deps, &w.seller, bad)
        .await
        .err()
        .unwrap();
    let problems = e.details["problems"].as_array().unwrap();
    let named: Vec<_> = problems
        .iter()
        .filter_map(|p| p["details"]["check"].as_str())
        .collect();
    assert_eq!(
        named,
        [
            "proven",
            "tests_notice",
            "joins_by_topic",
            "least_access",
            "screens_for_everybody"
        ],
        "{e:#?}"
    );
    let list = showcase::list(&w.deps, &w.seller).await.unwrap();
    assert!(list.own.is_empty(), "nothing was sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_with_code_that_passes_reaches_the_reviewer_with_what_was_found() {
    let w = world("good").await;
    let own = showcase::offer(&w.deps, &w.seller, w.offering(Pricing::Free, true))
        .await
        .unwrap();
    let found = own.inspection.unwrap();
    assert!(found.passed, "{found:#?}");
    let ids: Vec<_> = found.checks.iter().map(|c| c.id.as_str()).collect();
    for id in [
        "opens",
        "tests_notice",
        "least_access",
        "code_hides_nothing",
    ] {
        assert!(ids.contains(&id), "{id}");
    }
    let seen = showcase::reviews(&w.deps, &w.seller).await.unwrap();
    assert_eq!(seen.waiting[0].inspection, Some(found));
}

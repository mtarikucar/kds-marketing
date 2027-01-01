//! What a builtin module does by itself with a record on a topic it listens to
//! (`jt_app::usecases::intake`, tickets #679 and #680): whoever wrote it.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::ports::UnitOfWork;
use jt_app::ports::flow::{FlowRecordRow, ReceiptOutcome};
use jt_app::usecases::flow::{self, EmitInput, EmitOut, Side, WireInput};
use jt_app::usecases::inbox::people;
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::topics::{self, PortInput};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
    ideas, intake,
    materials::library,
    prospects, sales,
};
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

struct World {
    deps: Deps,
    uow: InMemoryUow,
    owner: Ctx,
}

async fn world(modules: &[&str]) -> World {
    let uow = InMemoryUow::new();
    let d = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "a1"])),
        ..deps(Arc::new(uow.clone()))
    };
    let r = auth::register(
        &d,
        RegisterInput {
            email: "a@example.test".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "Alpha".into(),
        },
    )
    .await
    .unwrap();
    let p = auth::resolve_session(&d, "a1").await.unwrap();
    let owner = auth::ctx_for(&p, r.me.current_workspace.unwrap(), FIXED_NOW).unwrap();
    jt_testkit::flows::activate_workspace(&deps(Arc::new(uow.clone())), owner.workspace_id).await;
    let w = World {
        deps: d,
        uow,
        owner,
    };
    for id in modules {
        modules::install(&w.deps, &w.owner, id, InstallInput { blueprint: None })
            .await
            .unwrap();
    }
    w
}

impl World {
    async fn own(&self, id: &str, produces: &[&str]) {
        let blueprint = Blueprint {
            id: id.into(),
            name: format!("Modül {id}"),
            description: String::new(),
            version: "1".into(),
            requirements: vec![],
            workflow: vec!["Üret".into()],
            builtin: false,
            consumes: vec![],
            produces: produces.iter().map(|k| (*k).to_owned()).collect(),
            formats: vec![],
            answers: Default::default(),
        };
        let input = InstallInput {
            blueprint: Some(blueprint),
        };
        modules::install(&self.deps, &self.owner, id, input)
            .await
            .unwrap();
    }

    fn record(&self, module: &str, topic: &str, key: &str, data: Value) -> EmitInput {
        EmitInput {
            module_id: module.into(),
            kind: topic.into(),
            title: format!("Kayıt {key}"),
            summary: String::new(),
            link: None,
            data: Some(data),
            inputs: vec![],
            request_key: key.into(),
        }
    }

    async fn emit(&self, module: &str, topic: &str, key: &str, data: Value) -> EmitOut {
        let input = self.record(module, topic, key, data);
        flow::emit(&self.deps, &self.owner, input).await.unwrap()
    }

    /// A raw lead written inside another module's own transaction, at `at`.
    async fn put(&self, producer: &str, at: OffsetDateTime, data: Value) {
        let mut r = self.uow.tenant(self.owner.workspace_id).await.unwrap();
        r.flow()
            .insert_record(&FlowRecordRow {
                id: uuid::Uuid::from_u128(7),
                kind: "raw_lead".into(),
                producer: producer.into(),
                title: "Ad form lead".into(),
                summary: String::new(),
                link: None,
                data,
                inputs: vec![],
                request_key: "raw_lead:1".into(),
                created_by: self.owner.actor.clone(),
                created_at: at,
            })
            .await
            .unwrap();
        r.commit().await.unwrap();
    }

    async fn pool(&self) -> Vec<jt_prospects::Prospect> {
        let input = serde_json::from_value(json!({})).unwrap();
        let out = prospects::list(&self.deps, &self.owner, input)
            .await
            .unwrap();
        let mut pool = Vec::new();
        for row in out.items {
            let id = serde_json::to_value(&row).unwrap()["id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap();
            pool.push(
                prospects::get(&self.deps, &self.owner, id)
                    .await
                    .unwrap()
                    .prospect,
            );
        }
        pool
    }
}

/// The one mark on `out`'s record: its module, outcome and note.
fn mark(out: &EmitOut) -> (&str, ReceiptOutcome, &str) {
    assert_eq!(out.receipts.len(), 1, "{:?}", out.receipts);
    let r = &out.receipts[0];
    (r.consumer.as_str(), r.outcome, r.note.as_str())
}

/// Ticket #679: a raw lead enters the pool whoever wrote it, with where it came from kept.
#[tokio::test]
async fn a_raw_lead_enters_the_pool_whoever_wrote_it() {
    let w = world(&["prospects"]).await;
    w.own("fair", &["raw_lead"]).await;
    let lead = json!({"name":"Örnek Kafe","city":"İzmir","contact":"0500 000 00 00, merhaba@ornek-kafe.example, sahibi Ada","reason":"standa geldi"});
    let out = w.emit("fair", "raw_lead", "l-1", lead).await;
    let (module, outcome, note) = mark(&out);
    assert_eq!((module, outcome), ("prospects", ReceiptOutcome::Used));

    let pool = w.pool().await;
    assert_eq!(pool.len(), 1);
    let p = &pool[0];
    assert_eq!(note, format!("prospect:{}", p.id));
    assert_eq!(
        (p.business_name.as_str(), p.city.as_deref()),
        ("Örnek Kafe", Some("İzmir"))
    );
    let phone = p.contact.phone.as_ref().unwrap();
    assert_eq!(
        serde_json::to_value(&phone.evidence.sources).unwrap(),
        json!([{"kind":"record","id":out.record.id,"note":"Modül fair: Kayıt l-1"}])
    );
    assert!(p.contact.email.is_some());
    assert_eq!(p.notes, "standa geldi\nsahibi Ada");

    // Given straight to the pool by an agent or a person, with no module behind it.
    let given = w.record(
        "prospects",
        "raw_lead",
        "g-1",
        json!({"name":"Deniz Fırın","city":"Muğla"}),
    );
    let out = flow::give(&w.deps, &w.owner, given).await.unwrap();
    assert_eq!(mark(&out).1, ReceiptOutcome::Used);
    assert_eq!(w.pool().await.len(), 2);
}

#[tokio::test]
async fn a_lead_the_pool_refuses_says_why_and_no_record_is_worked_twice() {
    let w = world(&["prospects"]).await;
    w.own("fair", &["raw_lead"]).await;
    let lead = |name: &str| json!({"name":name,"phone":"0500 000 00 00"});
    w.emit("fair", "raw_lead", "l-1", lead("Örnek Kafe")).await;
    let again = w.emit("fair", "raw_lead", "l-1", lead("Örnek Kafe")).await;
    assert!(!again.created);
    let twin = w
        .emit("fair", "raw_lead", "l-2", lead("Örnek Kafe 2"))
        .await;
    assert_eq!(
        mark(&twin),
        ("prospects", ReceiptOutcome::Skipped, "duplicate")
    );
    let bad = w
        .emit("fair", "raw_lead", "l-3", json!({"name":"X","phone":"abc"}))
        .await;
    assert_eq!(mark(&bad).1, ReceiptOutcome::Skipped);
    assert!(mark(&bad).2.starts_with("phone"), "{}", mark(&bad).2);
    let ran = intake::run_workspace(&w.deps, w.owner.workspace_id, FIXED_NOW)
        .await
        .unwrap();
    assert_eq!((ran.used, ran.skipped), (0, 0));
    assert_eq!(w.pool().await.len(), 1);
}

/// Advertising's form lead names an inbox person: the pool reads their contact there, and the
/// job takes what a builtin module wrote inside its own transaction.
#[tokio::test]
async fn a_lead_that_names_a_person_takes_their_contact_and_waits_for_the_job() {
    let w = world(&["prospects", "inbox", "ads"]).await;
    topics::port_set(
        &w.deps,
        &w.owner,
        PortInput {
            module_id: "ads".into(),
            topic: "raw_lead".into(),
            side: Side::Output,
            connected: true,
            waiting: false,
        },
    )
    .await
    .unwrap();
    let person = people::create(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({"display_name":"Ada Örnek","source":"form",
            "identities":[{"channel":"phone","value":"+905000000000"}]}))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    // As the lead form's own path writes it.
    let data = json!({"name":"Ad form lead","person_id":person.id});
    w.put("ads", FIXED_NOW, data).await;
    let ran = intake::run_workspace(&w.deps, w.owner.workspace_id, FIXED_NOW)
        .await
        .unwrap();
    assert_eq!((ran.used, ran.skipped, ran.left), (1, 0, 0));
    let pool = w.pool().await;
    assert_eq!(pool[0].business_name, "Ada Örnek");
    assert_eq!(
        pool[0].contact.phone.as_ref().unwrap().value,
        "+905000000000"
    );
}

/// What has no handler, and what waited long, is left for whoever sits in the module.
#[tokio::test]
async fn an_unknown_type_and_an_old_record_wait_for_the_seat() {
    let w = world(&["prospects"]).await;
    w.own("fair", &["visitor", "raw_lead"]).await;
    topics::port_set(
        &w.deps,
        &w.owner,
        PortInput {
            module_id: "prospects".into(),
            topic: "visitor".into(),
            side: Side::Input,
            connected: true,
            waiting: false,
        },
    )
    .await
    .unwrap();
    let out = w.emit("fair", "visitor", "v-1", json!({})).await;
    assert_eq!(out.consumers, ["prospects"]);
    assert!(out.receipts.is_empty());
    w.put(
        "fair",
        FIXED_NOW - Duration::days(31),
        json!({"name":"Örnek Kafe"}),
    )
    .await;
    let ran = intake::run_workspace(&w.deps, w.owner.workspace_id, FIXED_NOW)
        .await
        .unwrap();
    assert_eq!((ran.used, ran.skipped), (0, 0));
    assert!(w.pool().await.is_empty());
}

/// Ticket #680: the inbox opens a lead's journey and a task to follow it up; a lead it cannot
/// reach waits.
#[tokio::test]
async fn a_lead_opens_a_journey_and_a_task_in_the_inbox() {
    let w = world(&["inbox"]).await;
    w.own("fair", &["lead"]).await;
    let out = w
        .emit(
            "fair",
            "lead",
            "l-1",
            json!({"name":"Ada","email":"ada@example.test"}),
        )
        .await;
    let (module, outcome, note) = mark(&out);
    assert_eq!((module, outcome), ("inbox", ReceiptOutcome::Used));
    let journey = note.strip_prefix("journey:").unwrap().parse().unwrap();
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    let j = r.journeys().get(journey).await.unwrap().unwrap();
    let t = r
        .tasks()
        .get(jt_inbox::TaskId::from(out.record.id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(t.journey_id, j.id);
    assert_eq!(t.title, "Follow up the new lead: Kayıt l-1");
    drop(r);

    let out = w.emit("fair", "lead", "l-2", json!({"name":"Bora"})).await;
    assert!(out.receipts.is_empty());

    // The line taken off the map: the lead is kept and nothing is opened.
    let cut = WireInput {
        from: "fair".into(),
        to: "inbox".into(),
        connected: false,
        kind: None,
        seat: false,
        side: None,
    };
    flow::wire(&w.deps, &w.owner, cut).await.unwrap();
    let out = w
        .emit(
            "fair",
            "lead",
            "l-3",
            json!({"name":"Can","email":"can@example.test"}),
        )
        .await;
    assert!(out.consumers.is_empty() && out.receipts.is_empty());
}

/// Ticket #680: a sale from a module of the workspace's own opens an order; before the stages
/// are named it waits, and then the job opens it.
#[tokio::test]
async fn a_sale_opens_an_order_whoever_made_it() {
    let w = world(&["inbox", "sales"]).await;
    w.own("shop", &["sale"]).await;
    let sale = json!({"amount_minor":250_000,"currency":"TRY","product":"Figür","name":"Ada","phone":"+905000000000"});
    let out = w.emit("shop", "sale", "s-1", sale).await;
    assert_eq!(out.consumers, ["sales"]);
    assert!(out.receipts.is_empty());
    let template = sales::templates()[0].key;
    sales::stages_set(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({ "template": template })).unwrap(),
    )
    .await
    .unwrap();
    let run = || intake::run_workspace(&w.deps, w.owner.workspace_id, FIXED_NOW);
    assert_eq!(run().await.unwrap().used, 1);
    assert_eq!(run().await.unwrap(), intake::IntakeReport::default());
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    let orders = r.sales().orders(true, 10).await.unwrap();
    assert_eq!(orders.len(), 1);
    assert_eq!(
        (orders[0].product.as_str(), orders[0].amount_minor),
        ("Figür", 250_000)
    );
}

/// What stays waiting never holds up what came later, and an input added with what waits already
/// takes it however old.
#[tokio::test]
async fn what_is_left_waiting_holds_nothing_up_and_a_backlog_asked_for_comes_whole() {
    let w = world(&["prospects"]).await;
    w.own("fair", &["visitor", "lead"]).await;
    // Old raw leads of a topic the pool did not listen to when they were written.
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    for n in 0..230u128 {
        // Half have no name the pool could keep apart: the same business, told again and again.
        r.flow()
            .insert_record(&FlowRecordRow {
                id: uuid::Uuid::from_u128(1000 + n),
                kind: "lead".into(),
                producer: "fair".into(),
                title: format!("Kafe {}", n / 2),
                summary: String::new(),
                link: None,
                data: json!({"name": format!("Kafe {}", n / 2), "city": "İzmir"}),
                inputs: vec![],
                request_key: format!("old:{n}"),
                created_by: w.owner.actor.clone(),
                created_at: FIXED_NOW - Duration::days(60) + Duration::minutes(n as i64),
            })
            .await
            .unwrap();
    }
    r.commit().await.unwrap();
    let port = PortInput {
        module_id: "prospects".into(),
        topic: "lead".into(),
        side: Side::Input,
        connected: true,
        waiting: true,
    };
    // The pool writes leads itself, so its own never come back to it.
    topics::port_set(&w.deps, &w.owner, port).await.unwrap();
    let ran = intake::run_workspace(&w.deps, w.owner.workspace_id, FIXED_NOW)
        .await
        .unwrap();
    assert_eq!(ran.used + ran.skipped + ran.left, 230, "{ran:?}");
    assert_eq!(ran.skipped, ran.used, "{ran:?}");
}

/// Who may write to a topic may not read the inbox's people by naming one.
#[tokio::test]
async fn an_own_modules_lead_does_not_bring_a_persons_contact_out() {
    let w = world(&["prospects", "inbox"]).await;
    w.own("fair", &["raw_lead"]).await;
    let person = people::create(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({"display_name":"Ada Örnek","source":"form",
            "identities":[{"channel":"phone","value":"+905000000000"}]}))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    let data = json!({"name":"Örnek Kafe","person_id":person.id});
    let out = w.emit("fair", "raw_lead", "l-1", data).await;
    assert_eq!(mark(&out).1, ReceiptOutcome::Used, "{}", mark(&out).2);
    let p = &w.pool().await[0];
    assert_eq!(p.business_name, "Örnek Kafe");
    assert!(p.contact.phone.is_none());
}

/// A sale a module made is one sale: the inbox tells it again with the customer's journey, and
/// neither results nor a second order counts it twice. A run cut short goes on where it was.
#[tokio::test]
async fn one_sale_is_one_order_and_one_result() {
    let w = world(&["inbox", "sales", "results"]).await;
    w.own("shop", &["sale"]).await;
    let template = sales::templates()[0].key;
    let stages = serde_json::from_value(json!({ "template": template })).unwrap();
    sales::stages_set(&w.deps, &w.owner, stages).await.unwrap();
    // The inbox writes to a side topic of sales the orders listen to as well.
    topics::topic_save(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({"topic":"vip_sale","type":"sale","label":"VIP satış"}))
            .unwrap(),
    )
    .await
    .unwrap();
    for (module, side) in [("inbox", Side::Output), ("sales", Side::Input)] {
        let port = PortInput {
            module_id: module.into(),
            topic: "vip_sale".into(),
            side,
            connected: true,
            waiting: false,
        };
        topics::port_set(&w.deps, &w.owner, port).await.unwrap();
    }
    let sale = json!({"amount_minor":100_000,"currency":"TRY","product":"Figür","name":"Ada","phone":"+905000000000"});
    let out = w.emit("shop", "sale", "s-1", sale).await;
    assert_eq!(mark(&out).1, ReceiptOutcome::Used);
    intake::run_workspace(&w.deps, w.owner.workspace_id, FIXED_NOW)
        .await
        .unwrap();
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    let orders = r.sales().orders(true, 10).await.unwrap();
    assert_eq!(orders.len(), 1);
    drop(r);
    let c = jt_app::usecases::results::compare(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({})).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!((c.totals.sales, c.totals.revenue_minor), (1, 100_000));

    // The win was reported and the run died before the order: the next one finds that journey.
    let person = people::create(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({"display_name":"Bora","source":"form",
            "identities":[{"channel":"phone","value":"+905000000001"}]}))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    use jt_app::usecases::inbox::journeys;
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    let j = r.journeys().open_for(person.id).await.unwrap().unwrap();
    drop(r);
    journeys::report(
        &w.deps,
        &w.owner,
        j.id,
        serde_json::from_value(json!({"kind":"won","idempotency_key":"order:o-9",
            "payload":{"product":"Figür","amount_minor":100_000,"currency":"TRY"}}))
        .unwrap(),
    )
    .await
    .unwrap();
    let order = sales::order_open(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({"customer":{"name":"Bora","phone":"+905000000001"},
            "product":"Figür","amount_minor":100_000,"currency":"TRY","request_key":"o-9"}))
        .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(order.order.journey_id, j.id);
}

/// Ticket #681: an idea opens a production and a filming request whoever wrote it, and a
/// workspace's module may take the ideas module's place.
#[tokio::test]
async fn an_idea_is_produced_and_filmed_whoever_had_it() {
    let w = world(&["content", "materials"]).await;
    w.own("fikirci", &["idea"]).await;
    let data = json!({"angle": "Ustanın elleri", "format": "reel", "shoot": "Tezgâhı çek"});
    let out = w.emit("fikirci", "idea", "1", data).await;
    // First what has to be filmed for it; the production waits for that.
    let marks: Vec<_> = out
        .receipts
        .iter()
        .map(|r| (r.consumer.as_str(), r.outcome))
        .collect();
    assert_eq!(marks, [("materials", ReceiptOutcome::Used)]);
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    let shoots = r.studio_materials().list_shoot_requests().await.unwrap();
    assert_eq!(shoots.len(), 1);
    assert_eq!(shoots[0].text, "Tezgâhı çek");
    drop(r);
    let resolve = serde_json::from_value(json!({"request_id": shoots[0].id, "status": "done"}));
    library::shoot_resolve(&w.deps, &w.owner, resolve.unwrap())
        .await
        .unwrap();
    let ran = intake::run_workspace(&w.deps, w.owner.workspace_id, w.owner.now)
        .await
        .unwrap();
    assert_eq!((ran.used, ran.skipped), (1, 0));
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    let marks = r.flow().receipts(out.record.id).await.unwrap();
    let mark = marks.iter().find(|m| m.consumer == "content").unwrap();
    let area = mark.note.strip_prefix("area:").unwrap();
    let project = r
        .studio_projects()
        .get_project(area.parse().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(project.brief, "Kayıt 1\nUstanın elleri");
    assert_eq!(project.hints.formats, [jt_studio::PostFormat::Reel]);
    drop(r);

    // What is for advertising is the seat's.
    let paid = json!({"angle": "Teklif", "lane": "paid"});
    let out = w.emit("fikirci", "idea", "3", paid).await;
    assert!(out.receipts.iter().all(|r| r.consumer != "content"));

    // One that is put aside opens nothing.
    let out = w
        .emit("fikirci", "idea", "2", json!({"status": "rejected"}))
        .await;
    assert!(
        out.receipts
            .iter()
            .all(|r| r.outcome == ReceiptOutcome::Skipped),
        "{:?}",
        out.receipts
    );
    // The module gone, the two that took its ideas work on, with no other change.
    modules::remove(&w.deps, &w.owner, "fikirci").await.unwrap();
    let again = intake::run_workspace(&w.deps, w.owner.workspace_id, w.owner.now)
        .await
        .unwrap();
    assert_eq!((again.used, again.skipped), (0, 0));
}

/// Spec #677: a line taken off stays off, whatever outputs are added elsewhere.
#[tokio::test]
async fn an_output_added_elsewhere_does_not_bring_a_line_back() {
    let w = world(&["ideas", "materials", "prospects"]).await;
    let cut = json!({"from": "ideas", "to": "materials", "connected": false});
    flow::wire(&w.deps, &w.owner, serde_json::from_value(cut).unwrap())
        .await
        .unwrap();
    let port = PortInput {
        module_id: "prospects".into(),
        topic: "idea".into(),
        side: Side::Output,
        connected: true,
        waiting: false,
    };
    topics::port_set(&w.deps, &w.owner, port).await.unwrap();
    let idea = json!({"title": "Ustanın elleri", "angle": "Nasıl boyanır", "shoot": "Tezgâhı çek"});
    let idea = serde_json::from_value(idea).unwrap();
    ideas::propose(&w.deps, &w.owner, idea).await.unwrap();
    let mut r = w.uow.tenant(w.owner.workspace_id).await.unwrap();
    let shoots = r.studio_materials().list_shoot_requests().await.unwrap();
    assert!(shoots.is_empty(), "{shoots:?}");
}

/// Ticket #680: a lead straight into outreach or calls is a person they may name.
#[tokio::test]
async fn a_lead_is_someone_calls_and_outreach_may_name() {
    let w = world(&["calls", "outreach"]).await;
    w.own("liste", &["lead"]).await;
    let data = json!({"name": "Örnek Atölye", "email": "atolye@example.test"});
    let out = w.emit("liste", "lead", "1", data).await;
    assert_eq!(out.receipts.len(), 2, "{:?}", out.receipts);
    let note = &out.receipts[0].note;
    assert!(note.starts_with("journey:"), "{note}");
    assert_eq!(&out.receipts[1].note, note, "one person, one journey");
    let out = w.emit("liste", "lead", "2", json!({"name": "Adsız"})).await;
    assert!(out.receipts.is_empty(), "nobody to reach: it waits");
}

/// What another module read where Jeeta has no connection stands in the inbox's one list, once.
#[tokio::test]
async fn a_comment_another_module_read_stands_in_the_inbox() {
    use jt_app::usecases::inbox::community;
    let w = world(&["inbox"]).await;
    w.own("video-yorumlari", &["engagement"]).await;
    let data = json!({"type": "comment", "text": "Ne zaman gelir?", "author": "bir izleyici",
                      "url": "https://video.example/1"});
    let out = w.emit("video-yorumlari", "engagement", "1", data).await;
    let (module, outcome, note) = mark(&out);
    assert_eq!((module, outcome), ("inbox", ReceiptOutcome::Used), "{note}");
    let said = community::get(&w.deps, &w.owner).await.unwrap().outside;
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].data.title, "Ne zaman gelir?");
    assert_eq!(said[0].data.author.as_deref(), Some("bir izleyici"));
    assert_eq!(
        said[0].data.platform.as_deref(),
        Some("Modül video-yorumlari")
    );

    // What a module made of a comment that is here comes in no second time; a conversation id of
    // the module's own says nothing about the inbox's; a call is the seat's.
    let mood = json!({"type": "comment", "text": "Olumlu", "conversation_id": "thread-7"});
    let mut read = w.record("video-yorumlari", "engagement", "2", mood.clone());
    read.inputs = vec![out.record.id];
    let out = flow::emit(&w.deps, &w.owner, read).await.unwrap();
    assert_eq!(mark(&out).1, ReceiptOutcome::Skipped);
    let out = w.emit("video-yorumlari", "engagement", "4", mood).await;
    assert_eq!(mark(&out).1, ReceiptOutcome::Used);
    let out = w
        .emit(
            "video-yorumlari",
            "engagement",
            "3",
            json!({"type": "call"}),
        )
        .await;
    assert!(out.receipts.is_empty());
    let said = community::get(&w.deps, &w.owner).await.unwrap().outside;
    assert_eq!(said.len(), 2);
}

/// A person another module brings is somebody the inbox knows, with an open journey.
#[tokio::test]
async fn a_person_another_module_brings_is_in_the_inbox() {
    let w = world(&["inbox"]).await;
    w.own("fuar", &["person"]).await;
    let person = people::create(
        &w.deps,
        &w.owner,
        serde_json::from_value(json!({"display_name":"Ada Örnek","source":"form",
            "identities":[{"channel":"phone","value":"+905000000000"}]}))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    let data = json!({"name": "Ada Örnek", "person_id": person.id});
    let out = w.emit("fuar", "person", "1", data).await;
    let (module, outcome, note) = mark(&out);
    assert_eq!((module, outcome), ("inbox", ReceiptOutcome::Used));
    assert!(note.starts_with("journey:"), "{note}");
}

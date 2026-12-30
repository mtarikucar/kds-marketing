//! The sales and order module (`jt_app::usecases::sales`): one stage list after the inbox's,
//! an order opened on a won journey, and the rules the tools hold themselves.
mod support;
use jt_app::{
    error::ErrorCode,
    ports::UnitOfWork,
    usecases::{flow, inbox::people, modules, sales},
};
use jt_inbox::{JourneyId, JourneyStatus};
use jt_testkit::fakes::FIXED_NOW;
use serde_json::{Value, json};
use support::*;

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

async fn setup() -> (World, JourneyId) {
    let w = world().await;
    let p = people::create(
        &w.deps,
        &w.owner_ctx,
        input(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})),
    )
    .await
    .unwrap();
    let id = w
        .uow
        .tenant(w.ws)
        .await
        .unwrap()
        .journeys()
        .open_for(p.person.id)
        .await
        .unwrap()
        .unwrap()
        .id;
    (w, id)
}

async fn custom_product(w: &World) {
    sales::stages_set(
        &w.deps,
        &w.owner_ctx,
        input(json!({"template":"custom_product"})),
    )
    .await
    .unwrap();
}

fn open(journey: JourneyId, key: &str, amount: i64) -> sales::OrderOpenInput {
    input(
        json!({"journey_id": journey, "product": "Kişiye özel figür", "amount_minor": amount,
                 "request_key": key}),
    )
}

fn reason(e: &jt_app::error::AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn the_list_is_the_inbox_stages_then_the_workspaces_own() {
    let (w, _) = setup().await;
    let out = sales::stages_get(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(!out.set);
    assert_eq!(out.stages.len(), 9);
    assert_eq!(out.stages[7].key, "won");
    assert_eq!(out.stages[7].label, "Won");
    custom_product(&w).await;
    let out = sales::stages_get(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(out.set);
    let keys: Vec<&str> = out.stages.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(
        &keys[9..],
        ["deposit", "proof", "production", "shipping", "delivered"]
    );
    assert!(out.stages[..9].iter().all(|s| s.inbox));
    // An inbox stage's key is refused in the workspace's own list.
    let e = sales::stages_set(
        &w.deps,
        &w.owner_ctx,
        input(json!({"stages":[{"key":"won","label":"Won"}]})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
}

#[tokio::test]
async fn an_order_needs_the_stages_first_and_wins_the_journey_once() {
    let (w, journey) = setup().await;
    let e = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 300_000))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "no_stages");
    custom_product(&w).await;
    let out = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 300_000))
        .await
        .unwrap();
    assert_eq!(out.order.stage, "deposit");
    assert_eq!(out.next.as_deref(), Some("proof"));
    assert_eq!(out.blocked_by.as_deref(), Some("needs_payment"));
    let snap = w.uow.snapshot();
    assert_eq!(snap.inbox.journeys[0].status, JourneyStatus::Won);
    // The same request key answers the same order: no second order, no second sale.
    let again = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 300_000))
        .await
        .unwrap();
    assert_eq!(again.order.id, out.order.id);
    let all = sales::orders_list(&w.deps, &w.owner_ctx, input(json!({"all": true})))
        .await
        .unwrap();
    assert_eq!(all.items.len(), 1);
    // The sale (inbox) and the order (sales) went out on the map.
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let records = r.flow().produced("sales", 50).await.unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, flow::kind::ORDER);
    assert_eq!(records[0].data["event"], "opened");
    let sales_records = r.flow().produced("inbox", 50).await.unwrap();
    assert_eq!(
        sales_records
            .iter()
            .filter(|x| x.kind == flow::kind::SALE)
            .count(),
        1
    );
}

#[tokio::test]
async fn listed_orders_each_keep_their_own_approvals() {
    let (w, journey) = setup().await;
    custom_product(&w).await;
    let mut ids = Vec::new();
    for key in ["o-1", "o-2"] {
        let out = sales::order_open(&w.deps, &w.owner_ctx, open(journey, key, 300_000))
            .await
            .unwrap();
        let ask =
            json!({"subject_kind":"order","subject_id": out.order.id.to_string(),"version": key});
        sales::approval_ask(&w.deps, &w.owner_ctx, input(ask))
            .await
            .unwrap();
        ids.push(out.order.id);
    }
    let list = sales::orders_list(&w.deps, &w.owner_ctx, input(json!({})))
        .await
        .unwrap();
    assert_eq!(list.items.len(), 2);
    // A page at a time they are the same, and the last page names no other.
    let page = |v| sales::orders_list(&w.deps, &w.owner_ctx, input(v));
    let one = page(json!({"limit": 1})).await.unwrap();
    let cursor = one.next_cursor.unwrap();
    let two = page(json!({"limit": 1, "cursor": cursor})).await.unwrap();
    assert_eq!(two.next_cursor, None);
    let paged = [one.items[0].order.id, two.items[0].order.id];
    assert_eq!(paged, [list.items[0].order.id, list.items[1].order.id]);
    assert!(page(json!({"cursor": "mine"})).await.is_err());
    for (id, version) in ids.into_iter().zip(["o-1", "o-2"]) {
        let listed = list.items.iter().find(|i| i.order.id == id).unwrap();
        let versions: Vec<_> = listed.approvals.iter().map(|a| &a.version).collect();
        assert_eq!(versions, [version]);
        // The same as reading that order alone.
        let alone = sales::order_get(&w.deps, &w.owner_ctx, id).await.unwrap();
        assert_eq!(json!(listed), json!(alone));
    }
}

#[tokio::test]
async fn the_stages_rules_refuse_what_breaks_them() {
    let (w, journey) = setup().await;
    custom_product(&w).await;
    let o = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 300_000))
        .await
        .unwrap()
        .order;
    let mv = |to: &str| input::<sales::OrderMoveInput>(json!({"to": to}));
    // One stage at a time.
    let e = sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("production"))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "skipped_stage");
    // The deposit stage needs a payment.
    let e = sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("proof"))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "needs_payment");
    let pay = |n: i64| input::<sales::OrderPayInput>(json!({"amount_minor": n}));
    sales::order_pay(&w.deps, &w.owner_ctx, o.id, pay(100_000))
        .await
        .unwrap();
    let e = sales::order_pay(&w.deps, &w.owner_ctx, o.id, pay(250_000))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "overpaid");
    sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("proof"))
        .await
        .unwrap();
    // The proof stage needs its latest approval approved.
    let e = sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("production"))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "needs_approval");
    let ask = |v: &str| {
        input::<sales::ApprovalAskInput>(
            json!({"subject_kind":"order","subject_id": o.id.to_string(),"version": v}),
        )
    };
    let first = sales::approval_ask(&w.deps, &w.owner_ctx, ask("v1"))
        .await
        .unwrap();
    sales::approval_answer(
        &w.deps,
        &w.owner_ctx,
        first.id,
        input(json!({"answer":"changes","by":"customer","note":"Saç rengi koyu olsun"})),
    )
    .await
    .unwrap();
    let e = sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("production"))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "needs_approval");
    let second = sales::approval_ask(&w.deps, &w.owner_ctx, ask("v2"))
        .await
        .unwrap();
    sales::approval_answer(
        &w.deps,
        &w.owner_ctx,
        second.id,
        input(json!({"answer":"approved","by":"customer"})),
    )
    .await
    .unwrap();
    // An answer is given once.
    let e = sales::approval_answer(
        &w.deps,
        &w.owner_ctx,
        second.id,
        input(json!({"answer":"rejected","by":"customer"})),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "already_answered");
    sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("production"))
        .await
        .unwrap();
    sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("shipping"))
        .await
        .unwrap();
    // Shipping needs the whole amount.
    let e = sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("delivered"))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "needs_full_payment");
    sales::order_pay(&w.deps, &w.owner_ctx, o.id, pay(200_000))
        .await
        .unwrap();
    let done = sales::order_move(&w.deps, &w.owner_ctx, o.id, mv("delivered"))
        .await
        .unwrap();
    assert!(done.order.closed_at.is_some());
    assert_eq!(done.next, None);
    let e = sales::order_pay(&w.deps, &w.owner_ctx, o.id, pay(1))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "closed");
    // A stage an open order stands at stays in the list; a closed one frees it.
    let list = sales::orders_list(&w.deps, &w.owner_ctx, input(json!({})))
        .await
        .unwrap();
    assert!(list.items.is_empty());
}

#[tokio::test]
async fn an_open_orders_stage_stays_in_the_list() {
    let (w, journey) = setup().await;
    custom_product(&w).await;
    sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 300_000))
        .await
        .unwrap();
    let e = sales::stages_set(&w.deps, &w.owner_ctx, input(json!({"template":"shop"})))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "stage_in_use");
    assert_eq!(e.details["stages"], json!(["deposit"]));
}

#[tokio::test]
async fn the_price_range_of_the_knowledge_base_bounds_an_order() {
    let (w, journey) = setup().await;
    custom_product(&w).await;
    {
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        let mut s = r
            .knowledge()
            .lock_settings()
            .await
            .unwrap()
            .unwrap_or_else(|| {
                jt_knowledge::KnowledgeSettings::new(
                    w.ws,
                    jt_knowledge::SeedSource::Empty,
                    w.owner_ctx.now,
                )
            });
        if !r.knowledge().insert_settings(&s).await.unwrap() {
            s = r.knowledge().lock_settings().await.unwrap().unwrap();
        }
        s.auto_reply = Some(input(json!({
            "price": {"min_minor": 275_000, "max_minor": 1_500_000, "currency": "TRY"},
            "discount_preferred_pct": 5, "discount_max_pct": 10,
        })));
        r.knowledge().save_settings(&s).await.unwrap();
        r.commit().await.unwrap();
    }
    let e = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 2_000_000))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "out_of_range");
    assert_eq!(e.details["min_minor"], 247_500);
    let e = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-2", 200_000))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "out_of_range");
    // Refused before anything changed: the journey is not won.
    assert_eq!(
        w.uow.snapshot().inbox.journeys[0].status,
        JourneyStatus::New
    );
    sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-3", 250_000))
        .await
        .unwrap();
}

/// An order needs no conversation behind it (owner 2026-12-22): the buyer is written with the
/// order, or named as the person they are, and the same buyer is one person.
#[tokio::test]
async fn an_order_is_opened_for_a_customer_who_never_wrote() {
    let (w, _) = setup().await;
    custom_product(&w).await;
    let order = |key: &str, who: Value| -> sales::OrderOpenInput {
        let mut v = json!({"product": "Kupa", "amount_minor": 300_000, "request_key": key});
        v.as_object_mut()
            .unwrap()
            .extend(who.as_object().unwrap().clone());
        input(v)
    };
    let walk_in = json!({"customer": {"name": "Berk", "phone": "0532 765 43 21"}});
    let first = sales::order_open(&w.deps, &w.owner_ctx, order("k-1", walk_in.clone()))
        .await
        .unwrap();
    assert_eq!(first.order.stage, "deposit");
    let people_now = |w: &World| w.uow.snapshot().inbox.people.len();
    assert_eq!(people_now(&w), 2, "Ada, and Berk kept with the order");
    // The next order of the same number is the same person's; so is one that names them.
    let second = sales::order_open(&w.deps, &w.owner_ctx, order("k-2", walk_in))
        .await
        .unwrap();
    assert_ne!(second.order.id, first.order.id);
    assert_eq!(people_now(&w), 2);
    let berk = w
        .uow
        .snapshot()
        .inbox
        .people
        .iter()
        .find(|p| p.display_name == "Berk")
        .unwrap()
        .id;
    sales::order_open(
        &w.deps,
        &w.owner_ctx,
        order("k-3", json!({"person_id": berk})),
    )
    .await
    .unwrap();
    // Nobody, two ways at once, or no way to reach them: refused, and nothing is kept.
    for who in [
        json!({}),
        json!({"person_id": berk, "customer": {"name": "Berk", "phone": "05327654321"}}),
        json!({"customer": {"name": "Cem"}}),
    ] {
        let e = sales::order_open(&w.deps, &w.owner_ctx, order("k-4", who))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
    }
    assert_eq!(people_now(&w), 2);
}

/// The map says how many orders wait and that they are orders, and stops once nothing holds them.
#[tokio::test]
async fn the_map_counts_the_orders_something_holds() {
    let (w, journey) = setup().await;
    custom_product(&w).await;
    modules::install(&w.deps, &w.owner_ctx, "sales", input(json!({})))
        .await
        .unwrap();
    let waits = async || {
        flow::graph(&w.deps, &w.owner_ctx)
            .await
            .unwrap()
            .nodes
            .into_iter()
            .find(|n| n.id == "sales")
            .unwrap()
            .waits
    };
    assert_eq!(waits().await, []);
    let o = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 300_000))
        .await
        .unwrap()
        .order;
    let held = flow::Waits {
        who: jt_app::usecases::work::WaitsFor::List,
        unit: "order",
        count: 1,
    };
    assert_eq!(waits().await, [held]);
    sales::order_pay(
        &w.deps,
        &w.owner_ctx,
        o.id,
        input(json!({"amount_minor": 150_000})),
    )
    .await
    .unwrap();
    assert_eq!(waits().await, []);
}

#[tokio::test]
async fn an_order_keeps_where_its_customer_heard_of_the_business() {
    let (w, journey) = setup().await;
    custom_product(&w).await;
    let opened = |from: Value| -> sales::OrderOpenInput {
        input(
            json!({"journey_id": journey, "product": "Figür", "amount_minor": 300_000,
                     "request_key": "o-1", "heard_from": from}),
        )
    };
    let e = sales::order_open(&w.deps, &w.owner_ctx, opened(json!("somewhere")))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    let out = sales::order_open(&w.deps, &w.owner_ctx, opened(Value::Null))
        .await
        .unwrap();
    assert_eq!(out.order.heard_from, None);
    // Often asked once it is all over: a closed order takes the answer too.
    let id = out.order.id;
    sales::order_cancel(
        &w.deps,
        &w.owner_ctx,
        id,
        input(json!({"note": "vazgeçti"})),
    )
    .await
    .unwrap();
    let heard = sales::order_heard(
        &w.deps,
        &w.owner_ctx,
        id,
        input(json!({"heard_from": "friend"})),
    )
    .await
    .unwrap();
    assert_eq!(heard.order.heard_from.as_deref(), Some("friend"));
}

/// A done order's customer is asked once, and only where a person turned it on; what they gave is
/// kept with their yes, word for word.
#[tokio::test]
async fn a_done_orders_customer_is_asked_once_and_answers_with_a_yes() {
    use jt_app::{ports::sales::ThanksState, usecases::aftercare};
    let (w, journey) = setup().await;
    let thanks =
        async |id, v: Value| aftercare::order_thanks(&w.deps, &w.owner_ctx, id, input(v)).await;
    // Off until a person turns it on, and nothing to turn on before the stages.
    let e = sales::stages_set(&w.deps, &w.owner_ctx, input(json!({"ask_customers": true})))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    let out = sales::stages_set(
        &w.deps,
        &w.owner_ctx,
        input(json!({"stages": [{"key": "making", "label": "Yapımda"}, {"key": "delivered", "label": "Teslim"}]})),
    )
    .await
    .unwrap();
    assert!(!out.ask_customers);
    let out = sales::stages_set(&w.deps, &w.owner_ctx, input(json!({"ask_customers": true})))
        .await
        .unwrap();
    assert!(out.ask_customers && out.set);

    let order = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "k1", 275_000))
        .await
        .unwrap()
        .order;
    let e = thanks(order.id, json!({"state": "asked"}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "not_done");
    sales::order_move(
        &w.deps,
        &w.owner_ctx,
        order.id,
        input(json!({"to": "delivered"})),
    )
    .await
    .unwrap();
    let asked = thanks(order.id, json!({"state": "asked"})).await.unwrap();
    assert_eq!(asked.order.thanks.unwrap().state, ThanksState::Asked);
    let e = thanks(order.id, json!({"state": "asked"}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "already_asked");
    // A yes comes with its words, and `given` with what was given.
    for v in [
        json!({"state": "given"}),
        json!({"state": "given", "review": "Harika", "may_share": true}),
        json!({"state": "given", "stars": 6}),
        json!({"state": "refused", "review": "Harika"}),
    ] {
        assert_eq!(
            thanks(order.id, v).await.unwrap_err().code,
            ErrorCode::Validation
        );
    }
    let given = thanks(
        order.id,
        json!({"state": "given", "review": " Harika oldu ", "stars": 5, "may_share": true,
            "said": "Tabii paylaşabilirsiniz"}),
    )
    .await
    .unwrap()
    .order
    .thanks
    .unwrap();
    assert_eq!(given.review.as_deref(), Some("Harika oldu"));
    assert!(given.until.is_some());
}

/// The orders `ctx` is offered in its pending work.
async fn offered(w: &World, ctx: &jt_app::ctx::Ctx, now: time::OffsetDateTime) -> Vec<Value> {
    let out = jt_app::usecases::work::pending(&w.deps, &at(ctx, now))
        .await
        .unwrap();
    let items = serde_json::to_value(out.items).unwrap();
    let items = items.as_array().unwrap().iter();
    items
        .filter(|i| i["kind"] == "sales_order")
        .cloned()
        .collect()
}

/// An agent sees an order once what held it is settled or nobody touched it for three days, and
/// not while it is only being made or the owner was asked about it.
#[tokio::test]
async fn an_agent_is_offered_the_orders_that_can_go_on_or_were_left_lying() {
    use jt_app::usecases::inbox::tasks;
    let (w, journey) = setup().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    custom_product(&w).await;
    w.install_module(modules::SALES).await;
    let agent = w.agent(&["workspace.read", "inbox.work"]).await;
    let id = sales::order_open(&w.deps, &w.owner_ctx, open(journey, "o-1", 300_000))
        .await
        .unwrap()
        .order
        .id;
    let owner = |hours: i64| at(&w.owner_ctx, FIXED_NOW + time::Duration::hours(hours));
    let seen =
        async |hours: i64| offered(&w, &agent, FIXED_NOW + time::Duration::hours(hours)).await;

    // It waits for its deposit: nothing to do yet, and after three days somebody looks.
    assert!(seen(1).await.is_empty());
    let held = seen(72).await;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0]["order_id"], json!(id));
    assert_eq!(held[0]["blocked_by"], "needs_payment");
    assert_eq!(held[0]["settled"], false);

    assert_eq!(held[0]["journey_id"], json!(journey));

    // The owner is asked about it, due far ahead: it rests, until the money comes.
    let asked = owner(1).now.unix_timestamp() as u64;
    let id_then = uuid::Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, asked, 0));
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.tasks()
        .insert(jt_inbox::Task {
            id: jt_inbox::TaskId::from(id_then),
            workspace_id: w.ws,
            journey_id: journey,
            title: "The deposit has not come".into(),
            due_at: owner(24 * 21).now,
            assignee: None,
            status: jt_inbox::TaskStatus::Open,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    assert!(seen(72).await.is_empty());

    // Paid: it can go on now.
    sales::order_pay(
        &w.deps,
        &owner(2),
        id,
        input(json!({"amount_minor": 300_000})),
    )
    .await
    .unwrap();
    let ready = seen(3).await;
    assert_eq!(ready[0]["settled"], true);
    assert_eq!(ready[0]["blocked_by"], Value::Null);
    assert_eq!(ready[0]["next"], "proof");
    // A person's list does not carry it: they have the orders' page.
    assert!(offered(&w, &w.owner_ctx, owner(3).now).await.is_empty());

    // Moved on it waits for the customer's approval, and goes on once they gave it.
    let mv = |to: &str| input::<sales::OrderMoveInput>(json!({"to": to}));
    sales::order_move(&w.deps, &owner(4), id, mv("proof"))
        .await
        .unwrap();
    assert!(seen(5).await.is_empty());
    let ask = sales::approval_ask(
        &w.deps,
        &owner(6),
        input(json!({"subject_kind": "order", "subject_id": id.to_string(), "version": "v1"})),
    )
    .await
    .unwrap();
    sales::approval_answer(
        &w.deps,
        &owner(7),
        ask.id,
        input(json!({"answer": "approved", "by": "customer"})),
    )
    .await
    .unwrap();
    assert_eq!(seen(8).await[0]["next"], "production");

    // In production it is being made: left alone for three days, then asked about once.
    sales::order_move(&w.deps, &owner(9), id, mv("production"))
        .await
        .unwrap();
    assert!(seen(9 + 71).await.is_empty());
    let quiet = seen(9 + 72).await;
    assert_eq!(quiet[0]["settled"], false);
    assert_eq!(quiet[0]["next"], "shipping");
    let due = (FIXED_NOW + time::Duration::hours(100))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    tasks::create(
        &w.deps,
        &at(&agent, owner(82).now),
        journey,
        input(json!({"title": "Is this order ready to ship?", "due_at": due})),
    )
    .await
    .unwrap();
    assert!(seen(83).await.is_empty());
    assert!(seen(24 * 30).await.is_empty());

    // Without the sales module its orders are nobody's work.
    modules::remove(&w.deps, &w.owner_ctx, modules::SALES)
        .await
        .unwrap();
    assert!(seen(83).await.is_empty());
}

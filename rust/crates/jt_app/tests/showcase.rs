//! The showcase (`jt_app::usecases::showcase`): a business offers a module it built, the reviewer
//! lists it, another business takes it free or by quote.

mod support;

use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::UnitOfWork;
use jt_app::ports::showcase::{Pricing, QuoteState, VersionState};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::showcase::{
    self, AnswerInput, AskInput, DecideInput, OfferInput, OwnOut, ReviewInput, TakeInput,
};
use jt_app::usecases::showcase_numbers::{self, Counted};
use jt_app::usecases::work::{self, WorkKind};
use jt_ledger::Actor;
use jt_tenancy::WorkspaceStatus;
use jt_testkit::fakes::FakeAppConfig;
use support::{World, world};

fn blueprint(id: &str, steps: &[&str]) -> Blueprint {
    Blueprint {
        id: id.into(),
        name: "Parcel tracking".into(),
        description: "Follows the orders given to a carrier.".into(),
        version: "1".into(),
        requirements: vec![],
        workflow: steps.iter().map(|s| (*s).to_owned()).collect(),
        builtin: false,
        consumes: vec!["sale".into()],
        produces: vec![],
        formats: vec![],
        answers: Default::default(),
    }
}

fn offering(pricing: Pricing) -> OfferInput {
    OfferInput {
        module_id: "cargo".into(),
        offer_id: None,
        title: "Parcel tracking".into(),
        summary: "Shows where every order is, from the shop to the door.".into(),
        pricing,
        note: "It finds more parcels.".into(),
        code_is_read: false,
        health_records: None,
        answers: jt_testkit::maker_answers(),
        making: Some(jt_testkit::making("An order was found in March.")),
    }
}

/// The seller "Acme", whose owner is also the showcase's reviewer, with its module `cargo`, and
/// the buyer "Beta".
async fn market() -> (World, Ctx) {
    let mut w = world().await;
    w.deps.apps = Arc::new(FakeAppConfig {
        showcase_reviewers: vec!["Owner@Acme.example".into()],
        ..FakeAppConfig::default()
    });
    install(
        &w,
        &w.owner_ctx,
        "cargo",
        &["Find the parcel: by its tracking number"],
    )
    .await;
    let (beta, buyer) = w.other_workspace().await;
    for ws in [w.ws, beta] {
        let by = Actor::System {
            component: "test".into(),
        };
        let mut p = w.uow.platform().await.unwrap();
        p.workspace_set_status(ws, WorkspaceStatus::Active, "test", &by)
            .await
            .unwrap();
        p.commit().await.unwrap();
    }
    (w, buyer)
}

async fn install(w: &World, ctx: &Ctx, id: &str, steps: &[&str]) {
    let input = InstallInput {
        blueprint: Some(blueprint(id, steps)),
    };
    modules::install(&w.deps, ctx, id, input).await.unwrap();
}

async fn offer(w: &World, pricing: Pricing) -> OwnOut {
    showcase::offer(&w.deps, &w.owner_ctx, offering(pricing))
        .await
        .unwrap()
}

async fn review(w: &World, o: &OwnOut, list: bool) {
    let input = ReviewInput {
        version: o.latest_version,
        list,
        reason: (!list).then(|| "Adımlar eksik".into()),
    };
    showcase::review(&w.deps, &w.owner_ctx, o.offer_id, input)
        .await
        .unwrap();
}

async fn listed(w: &World, pricing: Pricing) -> OwnOut {
    let o = offer(w, pricing).await;
    review(w, &o, true).await;
    o
}

async fn steps(w: &World, ctx: &Ctx, id: &str) -> Vec<String> {
    modules::list(&w.deps, ctx)
        .await
        .unwrap()
        .modules
        .into_iter()
        .find(|m| m.blueprint.id == id)
        .map(|m| m.blueprint.workflow)
        .unwrap_or_default()
}

#[track_caller]
fn refused<T: std::fmt::Debug>(r: Result<T, AppError>, code: ErrorCode, reason: &str) {
    let e = r.unwrap_err();
    assert_eq!((e.code, e.details["reason"].as_str()), (code, Some(reason)));
}

#[tokio::test]
async fn a_free_module_reaches_another_business_once_the_reviewer_lists_it() {
    let (w, buyer) = market().await;
    let o = offer(&w, Pricing::Free).await;
    assert_eq!((o.state, o.listed_version), (VersionState::Pending, None));
    assert!(
        showcase::list(&w.deps, &buyer)
            .await
            .unwrap()
            .offers
            .is_empty()
    );
    let early = showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default()).await;
    assert_eq!(early.unwrap_err().code, ErrorCode::NotFound);

    review(&w, &o, true).await;
    let seen = showcase::list(&w.deps, &buyer).await.unwrap();
    assert_eq!(seen.offers.len(), 1);
    assert_eq!(seen.offers[0].seller, "Acme");
    assert!(seen.offers[0].can_take && !seen.reviewer);
    assert_eq!(seen.offers[0].consumes, ["sale"]);
    // The seller does not see its own offer among the others'.
    let own = showcase::list(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(own.offers.is_empty() && own.reviewer);

    let got = showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();
    assert_eq!((got.module_id.as_str(), got.version), ("cargo", 1));
    assert_eq!(steps(&w, &buyer, "cargo").await.len(), 1);
    let own = showcase::list(&w.deps, &w.owner_ctx).await.unwrap().own;
    assert_eq!(own[0].takers, 1);
}

#[tokio::test]
async fn anyone_may_read_what_is_on_show_and_nothing_that_waits_or_was_withdrawn() {
    let (w, _) = market().await;
    let offered = offer(&w, Pricing::Free).await;
    assert_eq!(showcase::on_show(&w.deps).await.unwrap(), vec![]);

    review(&w, &offered, true).await;
    let shown = showcase::on_show(&w.deps).await.unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].title, "Parcel tracking");
    assert_eq!(shown[0].seller, "Acme");
    assert_eq!(shown[0].pricing, Pricing::Free);

    showcase::withdraw(&w.deps, &w.owner_ctx, offered.offer_id)
        .await
        .unwrap();
    assert_eq!(showcase::on_show(&w.deps).await.unwrap(), vec![]);
}

#[tokio::test]
async fn a_new_version_waits_for_the_reviewer_and_then_updates_the_module_that_was_taken() {
    let (w, buyer) = market().await;
    let o = listed(&w, Pricing::Free).await;
    showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();

    // The changed module has an id of its own in the seller's workspace; the offer stays one.
    install(
        &w,
        &w.owner_ctx,
        "cargo-2",
        &["Find the parcel", "Write to the customer"],
    )
    .await;
    let next = |pricing| OfferInput {
        module_id: "cargo-2".into(),
        offer_id: Some(o.offer_id),
        ..offering(pricing)
    };
    let second = showcase::offer(&w.deps, &w.owner_ctx, next(Pricing::Free))
        .await
        .unwrap();
    assert_eq!(second.offer_id, o.offer_id);
    assert_eq!((second.latest_version, second.listed_version), (2, Some(1)));
    let card = showcase::list(&w.deps, &buyer)
        .await
        .unwrap()
        .offers
        .remove(0);
    assert_eq!((card.version, card.taken.unwrap().newer), (1, false));

    review(&w, &second, true).await;
    let card = showcase::list(&w.deps, &buyer)
        .await
        .unwrap()
        .offers
        .remove(0);
    assert!(card.taken.unwrap().newer);
    showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();
    assert_eq!(steps(&w, &buyer, "cargo").await.len(), 2);

    // Only the price changed: no second look is needed.
    let third = showcase::offer(&w.deps, &w.owner_ctx, next(Pricing::Quote))
        .await
        .unwrap();
    assert_eq!(
        (third.state, third.listed_version),
        (VersionState::Listed, Some(3))
    );
    // New words do: a note is read by every business.
    let worded = OfferInput {
        note: "Another word for it".into(),
        ..next(Pricing::Quote)
    };
    let fourth = showcase::offer(&w.deps, &w.owner_ctx, worded)
        .await
        .unwrap();
    assert_eq!(
        (fourth.state, fourth.listed_version),
        (VersionState::Pending, Some(3))
    );
    // Whoever took it before keeps getting its versions.
    let card = showcase::list(&w.deps, &buyer)
        .await
        .unwrap()
        .offers
        .remove(0);
    assert!(card.can_take);
}

#[tokio::test]
async fn a_refused_version_tells_the_seller_why_and_a_withdrawn_offer_is_gone_for_new_buyers() {
    let (w, buyer) = market().await;
    let o = offer(&w, Pricing::Free).await;
    review(&w, &o, false).await;
    let own = showcase::list(&w.deps, &w.owner_ctx)
        .await
        .unwrap()
        .own
        .remove(0);
    assert_eq!(own.state, VersionState::Refused);
    assert_eq!(own.reason.as_deref(), Some("Adımlar eksik"));
    let again = ReviewInput {
        version: 1,
        list: true,
        reason: None,
    };
    refused(
        showcase::review(&w.deps, &w.owner_ctx, o.offer_id, again).await,
        ErrorCode::Conflict,
        "review_moved_on",
    );

    let o = listed(&w, Pricing::Free).await;
    showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();
    showcase::withdraw(&w.deps, &w.owner_ctx, o.offer_id)
        .await
        .unwrap();
    assert!(
        showcase::list(&w.deps, &buyer)
            .await
            .unwrap()
            .offers
            .is_empty()
    );
    assert_eq!(steps(&w, &buyer, "cargo").await.len(), 1);
}

#[tokio::test]
async fn a_quote_goes_from_the_question_to_the_opened_module() {
    let (w, buyer) = market().await;
    let o = listed(&w, Pricing::Quote).await;
    let closed = showcase::get(&w.deps, &buyer, o.offer_id).await.unwrap();
    assert_eq!(closed.steps, ["Find the parcel…"]);
    refused(
        showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default()).await,
        ErrorCode::Conflict,
        "quote_needed",
    );
    let ask = || AskInput {
        message: "Günde 40 kargo".into(),
    };
    let q = showcase::quote_ask(&w.deps, &buyer, o.offer_id, ask())
        .await
        .unwrap();
    refused(
        showcase::quote_ask(&w.deps, &buyer, o.offer_id, ask()).await,
        ErrorCode::Conflict,
        "quote_open",
    );
    // The buyer cannot name the price, and the seller cannot say yes to it.
    let price = |p| AnswerInput {
        price_minor: Some(p),
        turn_down: false,
        answer: None,
    };
    let own = showcase::quote_answer(&w.deps, &buyer, q.quote_id, price(1)).await;
    assert_eq!(own.unwrap_err().code, ErrorCode::NotFound);

    let seen = showcase::list(&w.deps, &w.owner_ctx)
        .await
        .unwrap()
        .quotes
        .remove(0);
    assert!(seen.selling);
    assert_eq!(
        (seen.buyer.as_str(), seen.message.as_str()),
        ("Beta", "Günde 40 kargo")
    );
    showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, price(150_000))
        .await
        .unwrap();
    showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, price(120_000))
        .await
        .unwrap();
    let yes = |p| DecideInput {
        accept: true,
        price_minor: Some(p),
    };
    refused(
        showcase::quote_decide(&w.deps, &buyer, q.quote_id, yes(150_000)).await,
        ErrorCode::Conflict,
        "price_changed",
    );
    let q = showcase::quote_decide(&w.deps, &buyer, q.quote_id, yes(120_000))
        .await
        .unwrap();
    assert_eq!(q.state, QuoteState::Accepted);
    refused(
        showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default()).await,
        ErrorCode::Conflict,
        "quote_needed",
    );
    // The buyer may have paid: taking the offer off the showcase leaves the module to them.
    showcase::withdraw(&w.deps, &w.owner_ctx, o.offer_id)
        .await
        .unwrap();
    showcase::quote_open(&w.deps, &w.owner_ctx, q.quote_id)
        .await
        .unwrap();
    showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();
    assert_eq!(steps(&w, &buyer, "cargo").await.len(), 1);
}

#[tokio::test]
async fn a_quote_of_nothing_opens_at_the_buyers_yes_and_a_no_lets_the_buyer_ask_again() {
    let (w, buyer) = market().await;
    let o = listed(&w, Pricing::Quote).await;
    let ask = || AskInput {
        message: "Merhaba".into(),
    };
    let q = showcase::quote_ask(&w.deps, &buyer, o.offer_id, ask())
        .await
        .unwrap();
    let no = AnswerInput {
        price_minor: None,
        turn_down: true,
        answer: Some("Şu an dolu".into()),
    };
    let q = showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, no)
        .await
        .unwrap();
    assert_eq!(q.state, QuoteState::Closed);

    let q = showcase::quote_ask(&w.deps, &buyer, o.offer_id, ask())
        .await
        .unwrap();
    let gift = AnswerInput {
        price_minor: Some(0),
        turn_down: false,
        answer: None,
    };
    showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, gift)
        .await
        .unwrap();
    let yes = DecideInput {
        accept: true,
        price_minor: Some(0),
    };
    let q = showcase::quote_decide(&w.deps, &buyer, q.quote_id, yes)
        .await
        .unwrap();
    assert_eq!(q.state, QuoteState::Open);
}

#[tokio::test]
async fn an_id_in_use_here_gets_a_free_one_like_it() {
    let (w, buyer) = market().await;
    let o = listed(&w, Pricing::Free).await;
    install(&w, &buyer, "cargo", &["Kendi işim"]).await;
    let named = TakeInput {
        module_id: Some("cargo".into()),
    };
    refused(
        showcase::take(&w.deps, &buyer, o.offer_id, named).await,
        ErrorCode::Conflict,
        "module_id_taken",
    );
    let got = showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();
    assert_eq!(got.module_id, "cargo-2");
    assert_eq!(steps(&w, &buyer, "cargo").await, ["Kendi işim"]);
    // The buyer cannot sell on what it took.
    let mut resale = offering(Pricing::Free);
    resale.module_id = "cargo-2".into();
    refused(
        showcase::offer(&w.deps, &buyer, resale).await,
        ErrorCode::Conflict,
        "not_your_module",
    );
}

#[tokio::test]
async fn only_a_person_offers_and_only_the_reviewer_reviews() {
    let (w, buyer) = market().await;
    let mut priced = offering(Pricing::Free);
    priced.pricing = Pricing::Price {
        price_minor: 10_000,
    };
    refused(
        showcase::offer(&w.deps, &w.owner_ctx, priced).await,
        ErrorCode::Conflict,
        "payments_not_open",
    );
    let agent = w.agent(&["workspace.read", "capabilities.manage"]).await;
    refused(
        showcase::offer(&w.deps, &agent, offering(Pricing::Free)).await,
        ErrorCode::Forbidden,
        "human_required",
    );
    refused(
        showcase::reviews(&w.deps, &buyer).await,
        ErrorCode::Forbidden,
        "not_a_reviewer",
    );
    let o = listed(&w, Pricing::Free).await;
    let input = ReviewInput {
        version: 1,
        list: true,
        reason: None,
    };
    refused(
        showcase::review(&w.deps, &buyer, o.offer_id, input.clone()).await,
        ErrorCode::Forbidden,
        "not_a_reviewer",
    );
    // An agent hears it before it asks a person for a yes that would not count.
    let mut elsewhere = w.deps.clone();
    elsewhere.apps = Arc::new(FakeAppConfig::default());
    refused(
        showcase::review(&elsewhere, &agent, o.offer_id, input).await,
        ErrorCode::Forbidden,
        "not_a_reviewer",
    );
}

/// The kinds of the caller's pending work that are the showcase's, with their counts.
async fn waits(w: &World, ctx: &Ctx) -> Vec<WorkKind> {
    let mut kinds = work::pending(&w.deps, ctx)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.kind)
        .collect::<Vec<_>>();
    kinds.retain(|k| {
        matches!(
            k,
            WorkKind::ShowcaseQuotes { .. } | WorkKind::ShowcaseReviews { .. }
        )
    });
    kinds
}

#[tokio::test]
async fn what_waits_for_the_reviewer_and_the_two_sides_of_a_quote_is_in_their_pending_work() {
    let (w, buyer) = market().await;
    let o = offer(&w, Pricing::Quote).await;
    assert_eq!(
        waits(&w, &w.owner_ctx).await,
        [WorkKind::ShowcaseReviews { count: 1 }]
    );
    assert!(waits(&w, &buyer).await.is_empty());
    review(&w, &o, true).await;
    let ask = AskInput {
        message: "Merhaba".into(),
    };
    let q = showcase::quote_ask(&w.deps, &buyer, o.offer_id, ask)
        .await
        .unwrap();
    let one = [WorkKind::ShowcaseQuotes { count: 1 }];
    assert_eq!(waits(&w, &w.owner_ctx).await, one);
    assert!(waits(&w, &buyer).await.is_empty());
    let price = AnswerInput {
        price_minor: Some(5_000),
        turn_down: false,
        answer: None,
    };
    showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, price)
        .await
        .unwrap();
    assert!(waits(&w, &w.owner_ctx).await.is_empty());
    assert_eq!(waits(&w, &buyer).await, one);
}

#[tokio::test]
async fn a_withdrawn_version_stays_hidden_while_the_corrected_one_waits() {
    let (w, buyer) = market().await;
    let o = listed(&w, Pricing::Free).await;
    showcase::withdraw(&w.deps, &w.owner_ctx, o.offer_id)
        .await
        .unwrap();
    let corrected = OfferInput {
        summary: "Shows where every order is, now for two carriers.".into(),
        ..offering(Pricing::Free)
    };
    let next = showcase::offer(&w.deps, &w.owner_ctx, corrected)
        .await
        .unwrap();
    assert_eq!(
        (next.state, next.listed_version, next.withdrawn),
        (VersionState::Pending, None, false)
    );
    let seen = showcase::list(&w.deps, &buyer).await.unwrap();
    assert!(seen.offers.is_empty());
}

#[tokio::test]
async fn the_reviewer_takes_a_listed_module_off_the_showcase() {
    let (w, buyer) = market().await;
    let o = listed(&w, Pricing::Free).await;
    showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();
    let shown = showcase::reviews(&w.deps, &w.owner_ctx).await.unwrap();
    assert_eq!((shown.waiting.len(), shown.listed.len()), (0, 1));
    review(&w, &o, false).await;

    let seen = showcase::list(&w.deps, &buyer).await.unwrap();
    assert!(seen.offers.is_empty());
    assert_eq!(seen.taken_modules, ["cargo"]);
    assert_eq!(steps(&w, &buyer, "cargo").await.len(), 1);
    let own = showcase::list(&w.deps, &w.owner_ctx).await.unwrap().own;
    assert_eq!(own[0].state, VersionState::Refused);
    assert_eq!(own[0].reason.as_deref(), Some("Adımlar eksik"));
}

#[tokio::test]
async fn a_yes_to_a_price_is_ended_by_the_seller_alone() {
    let (w, buyer) = market().await;
    let o = listed(&w, Pricing::Quote).await;
    let ask = AskInput {
        message: "Merhaba".into(),
    };
    let q = showcase::quote_ask(&w.deps, &buyer, o.offer_id, ask)
        .await
        .unwrap();
    let answer = |price_minor, turn_down| AnswerInput {
        price_minor,
        turn_down,
        answer: None,
    };
    for unclear in [answer(None, false), answer(Some(1), true)] {
        let e = showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, unclear).await;
        assert_eq!(e.unwrap_err().code, ErrorCode::Validation);
    }
    showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, answer(Some(900), false))
        .await
        .unwrap();
    let decide = |accept| DecideInput {
        accept,
        price_minor: Some(900),
    };
    showcase::quote_decide(&w.deps, &buyer, q.quote_id, decide(true))
        .await
        .unwrap();
    // It may be paid by now: the buyer's side cannot close it any more.
    refused(
        showcase::quote_decide(&w.deps, &buyer, q.quote_id, decide(false)).await,
        ErrorCode::Conflict,
        "quote_moved_on",
    );
    let q = showcase::quote_answer(&w.deps, &w.owner_ctx, q.quote_id, answer(None, true))
        .await
        .unwrap();
    assert_eq!(q.state, QuoteState::Closed);
    assert!(waits(&w, &w.owner_ctx).await.is_empty());
}

#[tokio::test]
async fn a_module_that_cannot_stand_beside_one_here_says_so_before_it_is_taken() {
    let (w, buyer) = market().await;
    let kind = |name: &str| {
        let mut b = blueprint(name, &["Read the meter and write it down"]);
        let field = if name == "sayac" { "adet" } else { "miktar" };
        b.name = format!("Modül {name}");
        b.produces = vec!["reading".into()];
        b.formats = serde_json::from_value(serde_json::json!([
            { "kind": "reading", "fields": [{ "name": field, "type": "number", "required": true, "about": "okunan" }] }
        ]))
        .unwrap();
        InstallInput { blueprint: Some(b) }
    };
    modules::install(&w.deps, &w.owner_ctx, "sayac", kind("sayac"))
        .await
        .unwrap();
    modules::install(&w.deps, &buyer, "olcum", kind("olcum"))
        .await
        .unwrap();
    let input = OfferInput {
        module_id: "sayac".into(),
        ..offering(Pricing::Free)
    };
    let o = showcase::offer(&w.deps, &w.owner_ctx, input).await.unwrap();
    review(&w, &o, true).await;
    let got = showcase::get(&w.deps, &buyer, o.offer_id).await.unwrap();
    assert_eq!(got.clashes_with.as_deref(), Some("Modül olcum"));
    assert_eq!(got.name, "Modül sayac");
}

async fn counted(w: &World, ctx: &Ctx, name: &str) -> Counted {
    showcase_numbers::numbers(&w.deps, ctx)
        .await
        .unwrap()
        .modules
        .into_iter()
        .find(|m| m.name == name || m.module_id.as_deref() == Some(name))
        .unwrap()
}

/// Everyone reads in how many businesses a module is, and never which ones.
#[tokio::test]
async fn the_showcase_counts_the_businesses_a_module_is_in() {
    let (w, buyer) = market().await;
    let before = counted(&w, &buyer, "sales").await;
    assert_eq!(
        (before.maker, before.lately, before.since),
        (None, None, None)
    );
    modules::install(&w.deps, &buyer, "sales", InstallInput { blueprint: None })
        .await
        .unwrap();
    let sales = counted(&w, &w.owner_ctx, "sales").await;
    assert_eq!(sales.businesses, before.businesses + 1);

    let o = listed(&w, Pricing::Free).await;
    let new = counted(&w, &buyer, "Parcel tracking").await;
    assert_eq!((new.businesses, new.lately), (0, Some(0)));
    assert_eq!(new.offer_id, Some(o.offer_id));
    assert!(new.maker.is_some() && new.since.is_some());
    showcase::take(&w.deps, &buyer, o.offer_id, TakeInput::default())
        .await
        .unwrap();
    let taken = counted(&w, &w.owner_ctx, "Parcel tracking").await;
    assert_eq!((taken.businesses, taken.lately), (1, Some(1)));
    // Its maker sees how it grew; the others only how many there are.
    assert_eq!(taken.weeks, [0, 0, 0, 0, 0, 0, 0, 1]);
    let seen = counted(&w, &buyer, "Parcel tracking").await;
    assert!(seen.weeks.is_empty());
    assert!(
        seen.link
            .is_some_and(|l| l.ends_with(&format!("/showcase/{}", o.offer_id)))
    );

    // One that took it out of its flow does not have it; one that puts it back does.
    modules::remove(&w.deps, &buyer, "cargo").await.unwrap();
    let gone = counted(&w, &w.owner_ctx, "Parcel tracking").await;
    assert_eq!((gone.businesses, gone.lately), (0, Some(0)));
    modules::install(&w.deps, &buyer, "cargo", InstallInput { blueprint: None })
        .await
        .unwrap();
    let back = counted(&w, &w.owner_ctx, "Parcel tracking").await;
    assert_eq!(back.businesses, 1);

    // A business that is not active is not counted.
    let by = Actor::System {
        component: "test".into(),
    };
    let mut p = w.uow.platform().await.unwrap();
    p.workspace_set_status(buyer.workspace_id, WorkspaceStatus::Suspended, "test", &by)
        .await
        .unwrap();
    p.commit().await.unwrap();
    assert_eq!(
        counted(&w, &w.owner_ctx, "Parcel tracking")
            .await
            .businesses,
        0
    );
    // The one in the most businesses comes first.
    let all = showcase_numbers::numbers(&w.deps, &w.owner_ctx)
        .await
        .unwrap();
    assert!(
        all.modules
            .is_sorted_by(|a, b| a.businesses >= b.businesses)
    );
}

async fn wanted(w: &World, ctx: &Ctx, kind: &str) -> i64 {
    let out = showcase_numbers::numbers(&w.deps, ctx).await.unwrap();
    let one = out.wanted.into_iter().find(|x| x.kind == kind);
    one.map_or(0, |x| x.businesses)
}

/// Work that flows wait for and nobody made is told with how many wait; a business's own topic
/// is its own.
#[tokio::test]
async fn the_showcase_tells_the_work_nobody_has_made() {
    let (w, buyer) = market().await;
    let before = wanted(&w, &w.owner_ctx, "trend").await;
    modules::install(&w.deps, &buyer, "ideas", InstallInput { blueprint: None })
        .await
        .unwrap();
    assert_eq!(wanted(&w, &w.owner_ctx, "trend").await, before + 1);

    // Its own module fills it there, and what that one waits for stays with it.
    let own = Blueprint {
        consumes: vec!["gizli_konu".into()],
        produces: vec!["trend".into()],
        ..blueprint("nabiz", &["Bak"])
    };
    let input = InstallInput {
        blueprint: Some(own),
    };
    modules::install(&w.deps, &buyer, "nabiz", input)
        .await
        .unwrap();
    assert_eq!(wanted(&w, &w.owner_ctx, "trend").await, before);
    assert_eq!(wanted(&w, &w.owner_ctx, "gizli_konu").await, 0);
    assert_eq!(wanted(&w, &buyer, "gizli_konu").await, 0);
}

/// The questions its maker left open are asked together, "missing" keeps it from being sent,
/// and what was said goes with the module to whoever takes it, and into the next version.
#[tokio::test]
async fn a_module_goes_out_only_with_its_makers_answers() {
    use jt_app::usecases::quality::{self, Answer, By, State};
    let (w, buyer) = market().await;
    let open = OfferInput {
        title: String::new(),
        answers: Default::default(),
        ..offering(Pricing::Free)
    };
    let e = showcase::offer(&w.deps, &w.owner_ctx, open)
        .await
        .unwrap_err();
    let problems = e.details["problems"].as_array().unwrap();
    let asked: Vec<_> = problems
        .iter()
        .filter_map(|p| p["details"]["question"].as_str())
        .collect();
    assert_eq!(
        asked,
        [
            "reliability",
            "performance",
            "maintainability",
            "testability",
            "usability",
            "accessibility"
        ]
    );
    assert_eq!(
        problems.len(),
        7,
        "the missing title is said with them: {e:?}"
    );

    let answer = |state, why: &str| Answer {
        state,
        why: why.into(),
    };
    let mut input = offering(Pricing::Free);
    input
        .answers
        .insert("scalability".into(), answer(State::Met, "x"));
    input
        .answers
        .insert("usability".into(), answer(State::Met, " "));
    let e = showcase::offer(&w.deps, &w.owner_ctx, input)
        .await
        .unwrap_err();
    assert_eq!(e.details["problems"].as_array().unwrap().len(), 2, "{e:?}");

    let mut input = offering(Pricing::Free);
    let lacks = answer(State::Missing, "Its screen was not tried on a phone.");
    input.answers.insert("accessibility".into(), lacks);
    let e = showcase::offer(&w.deps, &w.owner_ctx, input.clone())
        .await
        .unwrap_err();
    assert_eq!(e.details["question"], "accessibility");
    let said = answer(State::Partly, "Its screen was tried on one phone.");
    input.answers.insert("accessibility".into(), said.clone());
    let own = showcase::offer(&w.deps, &w.owner_ctx, input).await.unwrap();
    review(&w, &own, true).await;

    let seen = showcase::get(&w.deps, &buyer, own.offer_id).await.unwrap();
    assert_eq!(seen.answers.len(), 22);
    // The seller's own page says what the buyers read.
    let sellers = quality::read(&w.deps, &w.owner_ctx, Some(&own.module_id));
    let sellers = &sellers.await.unwrap()[0].answers;
    assert_eq!(serde_json::json!(sellers), serde_json::json!(seen.answers));
    let taken = showcase::take(&w.deps, &buyer, own.offer_id, TakeInput::default())
        .await
        .unwrap();
    let here = quality::read(&w.deps, &buyer, Some(&taken.module_id))
        .await
        .unwrap();
    let of = |q: &str| {
        here[0]
            .answers
            .iter()
            .find(|a| a.question == q)
            .unwrap()
            .clone()
    };
    let theirs = of("accessibility");
    assert_eq!((theirs.state, theirs.by), (Some(State::Partly), By::Maker));
    assert_eq!(theirs.why, Some(said.why.clone()));
    assert_eq!(of("deployability").by, By::Jeeta);

    // The next version keeps what was said, with what is said anew over it; the one after, too.
    let mended = answer(State::Partly, "Tried on two phones.");
    for (n, answers) in [
        (2, [("accessibility".into(), mended.clone())].into()),
        (3, Default::default()),
    ] {
        let next = OfferInput {
            summary: format!("Shows where every order is, for {n} carriers."),
            answers,
            ..offering(Pricing::Free)
        };
        let own = showcase::offer(&w.deps, &w.owner_ctx, next).await.unwrap();
        assert_eq!(own.latest_version, n);
        assert_eq!(own.answers.len(), 6);
        assert_eq!(own.answers["accessibility"], mended);
    }
}

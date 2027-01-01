//! The showcase's repository contract (`jt_app::ports::showcase`), run against the in-memory fake
//! and PostgreSQL. `Fixture::ws` sells, `Fixture::other` buys.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::showcase::{
    Check, Criteria, Inspection, Offer, OfferVersion, Order, OrderState, Package, PayoutAccount,
    Pricing, Quote, QuoteState, SellerCheck, Stop, Taking, TransferState, Verdict, VersionState,
};
use jt_app::usecases::modules::Blueprint;
use jt_tenancy::WorkspaceId;
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

fn offer(ws: WorkspaceId) -> Offer {
    Offer {
        id: Uuid::now_v7(),
        workspace_id: ws,
        module_id: "cargo".into(),
        latest_version: 1,
        listed_version: None,
        withdrawn: false,
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    }
}

fn version(o: &Offer, n: i32) -> OfferVersion {
    OfferVersion {
        workspace_id: o.workspace_id,
        offer_id: o.id,
        version: n,
        seller_name: "Contract".into(),
        title: "Shipping".into(),
        summary: "Kargoyu izler".into(),
        pricing: Pricing::Quote,
        note: String::new(),
        package: Package {
            blueprint: Blueprint {
                id: "cargo".into(),
                name: "Shipping".into(),
                description: String::new(),
                version: "1".into(),
                requirements: vec![],
                workflow: vec!["Bul".into()],
                builtin: false,
                consumes: vec![],
                produces: vec![],
                formats: vec![],
                answers: Default::default(),
            },
            code: None,
            making: None,
        },
        digest: "a".repeat(64),
        inspection: None,
        state: VersionState::Pending,
        reason: None,
        decided_by: None,
        decided_at: None,
        created_at: FIXED_NOW,
    }
}

fn inspection() -> Inspection {
    Inspection {
        rules: 1,
        at: FIXED_NOW,
        passed: false,
        checks: vec![Check {
            id: "opens".into(),
            criteria: Criteria::Product,
            asks: "Does it open alone?".into(),
            verdict: Verdict::Failed,
            found: vec!["it does not".into()],
        }],
    }
}

fn quote(o: &Offer, buyer: WorkspaceId) -> Quote {
    Quote {
        id: Uuid::now_v7(),
        workspace_id: buyer,
        seller_workspace_id: o.workspace_id,
        offer_id: o.id,
        title: "Shipping".into(),
        buyer_name: "Contract".into(),
        message: "Günde 40".into(),
        state: QuoteState::Asked,
        price_minor: None,
        answer: None,
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    }
}

fn taking(f: &Fixture, o: &Offer) -> Taking {
    Taking {
        workspace_id: f.other,
        offer_id: o.id,
        seller_workspace_id: f.ws,
        version: 1,
        module_id: "cargo".into(),
        trial_until: Some(FIXED_NOW),
        ended: false,
        keeps_version: true,
        gone_at: Some(FIXED_NOW),
        taken_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    }
}

/// The seller's offer with its first version, sent.
async fn sent(f: &Fixture) -> (Offer, OfferVersion) {
    let o = offer(f.ws);
    let v = version(&o, 1);
    let mut r = f.uow.tenant(f.ws).await.unwrap();
    r.showcase().save_offer(&o).await.unwrap();
    r.showcase().add_version(&v).await.unwrap();
    r.commit().await.unwrap();
    (o, v)
}

async fn decide(f: &Fixture, v: &OfferVersion, state: VersionState) -> OfferVersion {
    let mut v = v.clone();
    v.state = state;
    v.decided_by = Some(f.user);
    v.decided_at = Some(FIXED_NOW);
    let mut p = f.uow.platform().await.unwrap();
    p.showcase_decide(&v).await.unwrap();
    p.commit().await.unwrap();
    v
}

/// A version is the seller's and the reviewer's until it is listed; then every business sees that
/// one, not a later one that waits; a withdrawn offer is the seller's again.
pub async fn another_business_sees_the_listed_version_alone(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (mut o, v) = sent(&f).await;
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    assert!(buyer.showcase().offer(o.id).await.unwrap().is_none());
    assert!(buyer.showcase().version(o.id, 1).await.unwrap().is_none());
    drop(buyer);

    let mut p = f.uow.platform().await.unwrap();
    let waiting = p.showcase_pending().await.unwrap();
    assert!(waiting.contains(&(o.clone(), v.clone())));
    assert!(p.showcase_lock_version(o.id, 2).await.unwrap().is_none());
    assert!(p.showcase_lock_version(o.id, 1).await.unwrap().is_some());
    drop(p);
    let mut v = decide(&f, &v, VersionState::Listed).await;
    // What the inspection finds is kept with the version, and nothing else of it changes.
    let found = inspection();
    let mut p = f.uow.platform().await.unwrap();
    p.showcase_inspected(o.id, 1, &found).await.unwrap();
    p.commit().await.unwrap();
    v.inspection = Some(found);
    let mut p = f.uow.platform().await.unwrap();
    let shown = p.showcase_listed().await.unwrap();
    assert!(shown.iter().any(|(x, y)| (x.id, y) == (o.id, &v)));
    // A listed version can still be answered: the reviewer may take it off.
    assert!(p.showcase_lock_version(o.id, 1).await.unwrap().is_some());
    drop(p);
    o.listed_version = Some(1);

    o.latest_version = 2;
    let second = OfferVersion {
        inspection: Some(inspection()),
        ..version(&o, 2)
    };
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert!(seller.showcase().lock_own(o.id).await.unwrap().is_some());
    seller.showcase().save_offer(&o).await.unwrap();
    seller.showcase().add_version(&second).await.unwrap();
    assert_eq!(
        seller.showcase().version(o.id, 2).await.unwrap(),
        Some(second)
    );
    assert!(
        seller
            .showcase()
            .listed()
            .await
            .unwrap()
            .iter()
            .all(|(x, _)| x.id != o.id)
    );
    seller.commit().await.unwrap();

    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    let seen = buyer.showcase().listed().await.unwrap();
    assert!(seen.contains(&(o.clone(), v.clone())));
    assert_eq!(buyer.showcase().version(o.id, 1).await.unwrap(), Some(v));
    assert!(buyer.showcase().version(o.id, 2).await.unwrap().is_none());
    assert!(buyer.showcase().own().await.unwrap().is_empty());
    assert!(buyer.showcase().lock_own(o.id).await.unwrap().is_none());
    drop(buyer);

    o.withdrawn = true;
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    seller.showcase().save_offer(&o).await.unwrap();
    assert_eq!(seller.showcase().own().await.unwrap(), vec![o.clone()]);
    seller.commit().await.unwrap();
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    assert!(buyer.showcase().offer(o.id).await.unwrap().is_none());
    assert!(
        buyer
            .showcase()
            .listed()
            .await
            .unwrap()
            .iter()
            .all(|(x, _)| x.id != o.id)
    );
}

/// A buyer has one open quote per offer, which the seller reads and answers, also after the offer
/// was withdrawn; a closed one lets the buyer ask again.
pub async fn a_quote_is_shared_by_its_two_sides(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (mut o, v) = sent(&f).await;
    decide(&f, &v, VersionState::Listed).await;
    let mut q = quote(&o, f.other);
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    assert!(buyer.showcase().add_quote(&q).await.unwrap());
    assert!(
        !buyer
            .showcase()
            .add_quote(&quote(&o, f.other))
            .await
            .unwrap()
    );
    buyer.commit().await.unwrap();

    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        seller.showcase().lock_quote(q.id).await.unwrap(),
        Some(q.clone())
    );
    q.state = QuoteState::Answered;
    q.price_minor = Some(5_000);
    q.answer = Some("Tek seferlik".into());
    seller.showcase().save_quote(&q).await.unwrap();
    o.withdrawn = true;
    o.listed_version = Some(1);
    seller.showcase().save_offer(&o).await.unwrap();
    seller.commit().await.unwrap();

    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(buyer.showcase().quotes().await.unwrap(), vec![q.clone()]);
    // Taken off the showcase it is gone, unless the seller opened it to this buyer.
    assert!(buyer.showcase().offer(o.id).await.unwrap().is_none());
    q.state = QuoteState::Open;
    buyer.showcase().save_quote(&q).await.unwrap();
    assert!(buyer.showcase().offer(o.id).await.unwrap().is_some());
    assert!(buyer.showcase().version(o.id, 1).await.unwrap().is_some());
    assert_eq!(buyer.showcase().listed().await.unwrap().len(), 1);
    q.state = QuoteState::Closed;
    buyer.showcase().save_quote(&q).await.unwrap();
    assert!(
        buyer
            .showcase()
            .add_quote(&quote(&o, f.other))
            .await
            .unwrap()
    );
    buyer.commit().await.unwrap();

    // A third business sees neither.
    let stranger = Fixture::new(f.uow.clone()).await;
    let mut r = f.uow.tenant(stranger.ws).await.unwrap();
    assert!(r.showcase().quotes().await.unwrap().is_empty());
    assert!(r.showcase().lock_quote(q.id).await.unwrap().is_none());
    assert!(r.showcase().save_quote(&q).await.is_err());
}

/// Refusing the listed version leaves the offer without one.
pub async fn a_listed_version_that_is_refused_is_off_the_showcase(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (o, v) = sent(&f).await;
    let v = decide(&f, &v, VersionState::Listed).await;
    decide(&f, &v, VersionState::Refused).await;
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    let own = seller.showcase().lock_own(o.id).await.unwrap().unwrap();
    assert_eq!(own.listed_version, None);
    drop(seller);
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    assert!(buyer.showcase().offer(o.id).await.unwrap().is_none());
}

/// What a business took is its own to read; the seller counts it.
pub async fn the_seller_counts_what_was_taken(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (o, v) = sent(&f).await;
    decide(&f, &v, VersionState::Listed).await;
    let mut t = taking(&f, &o);
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    buyer.showcase().save_taking(&t).await.unwrap();
    buyer.commit().await.unwrap();
    // One that only tries it does not count, and is found when its time is over.
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(seller.showcase().takers(o.id).await.unwrap(), 0);
    drop(seller);
    let mut p = f.uow.platform().await.unwrap();
    let before = p
        .showcase_trials_over(FIXED_NOW - time::Duration::SECOND)
        .await
        .unwrap();
    assert!(!before.contains(&t));
    assert!(
        p.showcase_trials_over(FIXED_NOW)
            .await
            .unwrap()
            .contains(&t)
    );
    drop(p);
    let used = |uses: jt_app::ports::showcase::Use| {
        uses.takings
            .iter()
            .filter(|x| x.offer_id == o.id && x.trial_until.is_none())
            .count()
    };
    let mut p = f.uow.platform().await.unwrap();
    let all = p.showcase_use().await.unwrap();
    assert_eq!(all.first_listed.get(&o.id), Some(&FIXED_NOW));
    assert_eq!(used(all), 0);
    drop(p);
    t.version = 2;
    t.trial_until = None;
    t.taken_at = FIXED_NOW + time::Duration::DAY;
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    buyer.showcase().save_taking(&t).await.unwrap();
    assert_eq!(buyer.showcase().takings().await.unwrap(), vec![t.clone()]);
    assert_eq!(buyer.showcase().takers(o.id).await.unwrap(), 0);
    buyer.commit().await.unwrap();
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(seller.showcase().takers(o.id).await.unwrap(), 1);
    assert!(seller.showcase().takings().await.unwrap().is_empty());
    drop(seller);
    // Bought after the trial, it counts, in a business that is active; each one's registry is there.
    let mut p = f.uow.platform().await.unwrap();
    let all = p.showcase_use().await.unwrap();
    assert!(all.registries.iter().any(|(id, _)| *id == f.other));
    assert_eq!(used(all), 1);
}

/// An order is its two sides' to read and the platform's to move on; once paid, the offer stays
/// open to its buyer after it was withdrawn.
pub async fn an_order_is_moved_on_by_the_platform_alone(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (mut o, v) = sent(&f).await;
    decide(&f, &v, VersionState::Listed).await;
    o.listed_version = Some(1);
    o.withdrawn = true;
    let mut account = PayoutAccount {
        workspace_id: f.ws,
        name: "Contract Ltd".into(),
        iban: "TR330006100519786457841326".into(),
        address: "Konya".into(),
        contact: "a@example.com".into(),
        updated_at: FIXED_NOW,
    };
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert!(seller.showcase().payout().await.unwrap().is_none());
    seller.showcase().save_payout(&account).await.unwrap();
    account.address = "Ankara".into();
    seller.showcase().save_payout(&account).await.unwrap();
    seller.showcase().save_offer(&o).await.unwrap();
    seller.commit().await.unwrap();

    let mut order = Order {
        id: Uuid::now_v7(),
        workspace_id: f.other,
        seller_workspace_id: f.ws,
        offer_id: o.id,
        title: "Shipping".into(),
        seller_name: account.name.clone(),
        seller_address: account.address.clone(),
        seller_contact: account.contact.clone(),
        amount_minor: 100_000,
        seller_minor: 80_000,
        payer_name: "Ada".into(),
        payer_email: "b@example.com".into(),
        payer_phone: "5550000000".into(),
        payer_address: "Ankara".into(),
        state: OrderState::Waiting,
        attempts: 0,
        paid_no: None,
        paid_at: None,
        installed_at: None,
        transfer: TransferState::None,
        transfer_reason: None,
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    };
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    assert!(buyer.showcase().payout().await.unwrap().is_none());
    buyer.showcase().add_order(&order).await.unwrap();
    assert!(buyer.showcase().offer(o.id).await.unwrap().is_none());
    assert_eq!(buyer.showcase().orders().await.unwrap().len(), 1);
    buyer.commit().await.unwrap();
    // Who only filled in the form is not the seller's to see.
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert!(seller.showcase().orders().await.unwrap().is_empty());
    drop(seller);

    let mut p = f.uow.platform().await.unwrap();
    assert!(p.showcase_payout(f.ws).await.unwrap() == Some(account));
    assert!(p.showcase_order(order.id).await.unwrap().as_ref() == Some(&order));
    let paid = p.showcase_paid_orders().await.unwrap();
    assert!(paid.iter().all(|x| x.id != order.id));
    order.state = OrderState::Paid;
    order.attempts = 1;
    order.paid_no = Some("1".into());
    order.paid_at = Some(FIXED_NOW);
    order.installed_at = Some(FIXED_NOW);
    order.transfer = TransferState::Sending;
    order.transfer_reason = Some("IBAN".into());
    p.showcase_save_order(&order).await.unwrap();
    assert!(p.showcase_paid_orders().await.unwrap().contains(&order));
    p.commit().await.unwrap();

    for ws in [f.ws, f.other] {
        let mut side = f.uow.tenant(ws).await.unwrap();
        assert!(side.showcase().orders().await.unwrap() == vec![order.clone()]);
        assert!(side.showcase().offer(o.id).await.unwrap().is_some());
    }
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(buyer.showcase().listed().await.unwrap().len(), 1);
    drop(buyer);
    let stranger = Fixture::new(f.uow.clone()).await;
    let mut r = f.uow.tenant(stranger.ws).await.unwrap();
    assert!(r.showcase().orders().await.unwrap().is_empty());
    assert!(r.showcase().offer(o.id).await.unwrap().is_none());
}

/// The platform alone stops a version; its seller and whoever took it read why.
pub async fn a_stopped_version_is_known_where_it_is(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (o, v) = sent(&f).await;
    decide(&f, &v, VersionState::Listed).await;
    let mut stop = Stop {
        offer_id: o.id,
        version: 1,
        seller_workspace_id: f.ws,
        why: "Slow".into(),
        at: FIXED_NOW,
    };
    let mut p = f.uow.platform().await.unwrap();
    assert!(p.showcase_version(o.id, 1).await.unwrap().is_some());
    assert!(p.showcase_version(o.id, 2).await.unwrap().is_none());
    p.showcase_stop(&stop).await.unwrap();
    stop.why = "It reads too much".into();
    p.showcase_stop(&stop).await.unwrap();
    assert!(p.showcase_stops().await.unwrap().contains(&stop));
    p.commit().await.unwrap();

    let read = async |ws| {
        let mut r = f.uow.tenant(ws).await.unwrap();
        r.showcase().stops().await.unwrap()
    };
    assert_eq!(read(f.ws).await, vec![stop.clone()]);
    assert!(read(f.other).await.is_empty());
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    let taking = taking(&f, &o);
    buyer.showcase().save_taking(&taking).await.unwrap();
    buyer.commit().await.unwrap();
    assert_eq!(read(f.other).await, vec![stop]);

    let mut p = f.uow.platform().await.unwrap();
    p.showcase_unstop(o.id, 1).await.unwrap();
    p.commit().await.unwrap();
    assert!(read(f.ws).await.is_empty() && read(f.other).await.is_empty());
}

/// The platform alone notes who a seller is, for the owners it has then.
pub async fn a_seller_is_known_by_its_owners(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let mut p = f.uow.platform().await.unwrap();
    let seller = p.showcase_seller(f.ws).await.unwrap();
    assert!(!seller.is_known() && seller.check.is_none());
    let owners: Vec<_> = seller.owners.iter().map(|o| o.user_id).collect();
    let mut check = SellerCheck {
        who: "Ada".into(),
        owners,
        by_user: Uuid::now_v7().into(),
        at: FIXED_NOW,
    };
    p.showcase_check_seller(f.ws, Some(&check)).await.unwrap();
    check.who = "Ada Acar".into();
    p.showcase_check_seller(f.ws, Some(&check)).await.unwrap();
    p.commit().await.unwrap();

    let mut p = f.uow.platform().await.unwrap();
    let known = p.showcase_seller(f.ws).await.unwrap();
    assert_eq!(known.check.as_ref(), Some(&check));
    assert_eq!(known.is_known(), !known.owners.is_empty());
    let other = p.showcase_seller(f.other).await.unwrap();
    assert!(other.check.is_none());
    p.showcase_check_seller(f.ws, None).await.unwrap();
    p.commit().await.unwrap();
    let mut p = f.uow.platform().await.unwrap();
    assert!(p.showcase_seller(f.ws).await.unwrap().check.is_none());
}

//! The showcase's repository contract (`jt_app::ports::showcase`), run against the in-memory fake
//! and PostgreSQL. `Fixture::ws` sells, `Fixture::other` buys.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::showcase::{
    Offer, OfferVersion, Package, Pricing, Quote, QuoteState, Taking, VersionState,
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
        title: "Kargo".into(),
        summary: "Kargoyu izler".into(),
        pricing: Pricing::Quote,
        note: String::new(),
        package: Package {
            blueprint: Blueprint {
                id: "cargo".into(),
                name: "Kargo".into(),
                description: String::new(),
                version: "1".into(),
                requirements: vec![],
                workflow: vec!["Bul".into()],
                builtin: false,
                consumes: vec![],
                produces: vec![],
                formats: vec![],
            },
        },
        digest: "a".repeat(64),
        state: VersionState::Pending,
        reason: None,
        decided_by: None,
        decided_at: None,
        created_at: FIXED_NOW,
    }
}

fn quote(o: &Offer, buyer: WorkspaceId) -> Quote {
    Quote {
        id: Uuid::now_v7(),
        workspace_id: buyer,
        seller_workspace_id: o.workspace_id,
        offer_id: o.id,
        title: "Kargo".into(),
        buyer_name: "Contract".into(),
        message: "Günde 40".into(),
        state: QuoteState::Asked,
        price_minor: None,
        answer: None,
        created_at: FIXED_NOW,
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
    let v = decide(&f, &v, VersionState::Listed).await;
    let mut p = f.uow.platform().await.unwrap();
    let shown = p.showcase_listed().await.unwrap();
    assert!(shown.iter().any(|(x, y)| (x.id, y) == (o.id, &v)));
    // A listed version can still be answered: the reviewer may take it off.
    assert!(p.showcase_lock_version(o.id, 1).await.unwrap().is_some());
    drop(p);
    o.listed_version = Some(1);

    o.latest_version = 2;
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert!(seller.showcase().lock_own(o.id).await.unwrap().is_some());
    seller.showcase().save_offer(&o).await.unwrap();
    seller
        .showcase()
        .add_version(&version(&o, 2))
        .await
        .unwrap();
    assert!(seller.showcase().version(o.id, 2).await.unwrap().is_some());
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
    let mut t = Taking {
        workspace_id: f.other,
        offer_id: o.id,
        seller_workspace_id: f.ws,
        version: 1,
        module_id: "cargo".into(),
        taken_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    };
    let mut buyer = f.uow.tenant(f.other).await.unwrap();
    buyer.showcase().save_taking(&t).await.unwrap();
    t.version = 2;
    buyer.showcase().save_taking(&t).await.unwrap();
    assert_eq!(buyer.showcase().takings().await.unwrap(), vec![t]);
    assert_eq!(buyer.showcase().takers(o.id).await.unwrap(), 0);
    buyer.commit().await.unwrap();
    let mut seller = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(seller.showcase().takers(o.id).await.unwrap(), 1);
    assert!(seller.showcase().takings().await.unwrap().is_empty());
}

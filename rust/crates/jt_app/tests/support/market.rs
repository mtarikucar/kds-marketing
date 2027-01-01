//! A module with a price on the showcase, its seller, a buyer and a scripted payment company.
#![allow(dead_code)]

use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::ports::UnitOfWork;
use jt_app::ports::showcase::Pricing;
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::showcase::{self, OfferInput, ReviewInput};
use jt_app::usecases::showcase_sales::{self, BuyInput, OrderOut, PayoutInput, RefundInput};
use jt_ledger::Actor;
use jt_tenancy::WorkspaceStatus;
use jt_testkit::fakes::{FakeAppConfig, ScriptedDesk, ScriptedRegistry};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::{World, world};

pub const PRICE: i64 = 100_000;

pub struct Market {
    pub w: World,
    pub desk: Arc<ScriptedDesk>,
    /// "Beta"; the seller "Acme" is `w.owner_ctx`, who is also the showcase's reviewer.
    pub buyer: Ctx,
    pub offer: Uuid,
}

pub fn cargo() -> Blueprint {
    Blueprint {
        id: "cargo".into(),
        name: "Parcel tracking".into(),
        description: "Follows the orders given to a carrier.".into(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Find the parcel: by its tracking number".into()],
        builtin: false,
        consumes: vec!["sale".into()],
        produces: vec![],
        formats: vec![],
        answers: Default::default(),
    }
}

pub fn priced(price_minor: i64) -> OfferInput {
    OfferInput {
        module_id: "cargo".into(),
        offer_id: None,
        title: "Parcel tracking".into(),
        summary: "Shows where every order is, from the shop to the door.".into(),
        pricing: Pricing::Price { price_minor },
        note: "It finds more parcels.".into(),
        code_is_read: false,
        health_records: None,
        answers: jt_testkit::maker_answers(),
        making: Some(jt_testkit::making("An order was found in March.")),
    }
}

pub fn account(iban: &str) -> PayoutInput {
    PayoutInput {
        name: "Acme Ltd".into(),
        iban: iban.into(),
        address: "Konya".into(),
        contact: "satis@acme.example".into(),
    }
}

pub fn payer(price_minor: i64) -> BuyInput {
    BuyInput {
        price_minor,
        name: "Ada".into(),
        email: "ada@beta.example".into(),
        phone: "+90 555 000 00 00".into(),
        address: "Ankara".into(),
    }
}

#[track_caller]
pub fn refused<T>(r: Result<T, AppError>, reason: &str) {
    let e = r.err().expect("a refusal");
    assert_eq!(e.details["reason"].as_str(), Some(reason), "{e}");
}

/// A module with a price on the showcase, and somebody who may buy it.
pub async fn market() -> Market {
    let mut w = world().await;
    w.deps.apps = Arc::new(FakeAppConfig {
        showcase_reviewers: vec!["owner@acme.example".into()],
        ..FakeAppConfig::default()
    });
    let install = InstallInput {
        blueprint: Some(cargo()),
    };
    modules::install(&w.deps, &w.owner_ctx, "cargo", install)
        .await
        .unwrap();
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
    let closed = showcase::offer(&w.deps, &w.owner_ctx, priced(PRICE)).await;
    refused(closed, "payments_not_open");
    let desk = Arc::new(ScriptedDesk::default());
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_desk(desk.clone()));
    let unpaid = showcase::offer(&w.deps, &w.owner_ctx, priced(PRICE)).await;
    refused(unpaid, "payout_needed");
    let good = account("tr33 0006 1005 1978 6457 8413 26");
    let set = showcase_sales::payout_set(&w.deps, &w.owner_ctx, good)
        .await
        .unwrap();
    assert_eq!(set.iban, "TR330006100519786457841326");
    let o = showcase::offer(&w.deps, &w.owner_ctx, priced(PRICE))
        .await
        .unwrap();
    let yes = ReviewInput {
        version: 1,
        list: true,
        reason: None,
    };
    showcase::review(&w.deps, &w.owner_ctx, o.offer_id, yes)
        .await
        .unwrap();
    Market {
        w,
        desk,
        buyer,
        offer: o.offer_id,
    }
}

impl Market {
    pub async fn buy(&self) -> OrderOut {
        showcase_sales::buy(&self.w.deps, &self.buyer, self.offer, payer(PRICE))
            .await
            .unwrap()
    }

    /// Opens the form of `order` and answers the number it has at the payment company.
    pub async fn open(&self, order: Uuid) -> String {
        let form = showcase_sales::pay_open(&self.w.deps, order, "203.0.113.7".into())
            .await
            .unwrap();
        assert_eq!(form.unwrap().as_str(), "https://pay.test/form");
        let charges = self.desk.charges.lock().unwrap();
        charges.last().unwrap().order_no.clone()
    }

    pub async fn notice(&self, no: &str, minor: i64) {
        let body = format!("{no},paid,{minor}");
        assert!(
            showcase_sales::payment_notice(&self.w.deps, body.as_bytes())
                .await
                .unwrap()
        );
    }

    pub async fn paid(&self) -> (Uuid, String) {
        let order = self.buy().await.order_id;
        let no = self.open(order).await;
        self.notice(&no, PRICE).await;
        (order, no)
    }

    pub async fn order(&self) -> OrderOut {
        let list = showcase::list(&self.w.deps, &self.buyer).await.unwrap();
        list.orders.into_iter().next().unwrap()
    }

    pub async fn installed(&self) -> bool {
        modules::list(&self.w.deps, &self.buyer)
            .await
            .unwrap()
            .modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == "cargo")
    }

    pub async fn tick(&self, at: OffsetDateTime) -> showcase_sales::Ticked {
        showcase_sales::tick(&self.w.deps, at).await.unwrap()
    }

    pub fn after(&self, d: Duration) -> OffsetDateTime {
        self.w.owner_ctx.now + d
    }

    /// `by` gives the whole price of `order` back.
    pub async fn refund(&self, by: &Ctx, order: Uuid) -> Result<OrderOut, AppError> {
        let whole = RefundInput {
            amount_minor: PRICE,
        };
        showcase_sales::refund(&self.w.deps, by, order, whole).await
    }

    pub fn refunds(&self) -> Vec<(String, i64)> {
        self.desk.refunds.lock().unwrap().clone()
    }
}

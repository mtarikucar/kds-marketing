//! Paid modules on the showcase (`jt_app::usecases::showcase_sales`): the order, the payment
//! company's notices, the trial, the seller's share and the way back.

#[path = "support/market.rs"]
mod market;
mod support;

use jt_app::error::ErrorCode;
use jt_app::ports::showcase::{OrderState, TransferState};
use jt_app::usecases::modules::{self, InstallInput};
use jt_app::usecases::showcase::{self, OfferInput, ReviewInput, TRIAL, TakeInput};
use jt_app::usecases::showcase_sales::{
    self, ANSWER_WITHIN, DELIVER_WITHIN, HOLD, PAY_WITHIN, PayState, RefundInput,
};
use jt_connector::ConnectorError;
use market::*;
use time::Duration;

#[tokio::test]
async fn a_paid_module_is_in_the_buyers_workspace_at_once_and_the_seller_gets_eighty_percent() {
    let m = market().await;
    let take = showcase::take(&m.w.deps, &m.buyer, m.offer, TakeInput::default()).await;
    refused(take, "not_paid");
    let other = showcase_sales::buy(&m.w.deps, &m.buyer, m.offer, payer(PRICE - 1)).await;
    refused(other, "price_changed");

    let order = m.buy().await;
    assert_eq!((order.amount_minor, order.seller_minor), (PRICE, 80_000));
    assert_eq!(order.seller.name, "Acme Ltd");
    let url = order.pay_url.unwrap();
    assert!(
        url.ends_with(&format!("/hooks/paytr/pay/{}", order.order_id)),
        "{url}"
    );
    let page = showcase_sales::pay_page(&m.w.deps, order.order_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((page.amount_minor, page.state), (PRICE, PayState::Open));

    let no = m.open(order.order_id).await;
    let forged = format!("forged{no},paid,{PRICE}");
    let r = showcase_sales::payment_notice(&m.w.deps, forged.as_bytes()).await;
    assert!(!r.unwrap());
    let failed = format!("{no},failed,{PRICE}");
    assert!(
        showcase_sales::payment_notice(&m.w.deps, failed.as_bytes())
            .await
            .unwrap()
    );
    assert_eq!(m.order().await.state, OrderState::Waiting);
    assert!(!m.installed().await);

    m.notice(&no, PRICE).await;
    m.notice(&no, PRICE).await;
    let order = m.order().await;
    assert_eq!((order.state, order.installed), (OrderState::Paid, true));
    assert!(m.installed().await);
    assert!(m.refunds().is_empty());

    assert_eq!(m.tick(m.after(HOLD - Duration::HOUR)).await.changed, 0);
    assert_eq!(m.tick(m.after(HOLD)).await.changed, 1);
    assert_eq!(m.tick(m.after(HOLD)).await.changed, 0);
    let transfer = {
        let sent = m.desk.transfers.lock().unwrap();
        assert_eq!(sent.len(), 1);
        sent[0].clone()
    };
    assert_eq!(
        (transfer.seller_minor, transfer.total_minor),
        (80_000, PRICE)
    );
    assert_eq!(transfer.iban, "TR330006100519786457841326");
    let late = m.refund(&m.w.owner_ctx, order.order_id).await;
    refused(late, "nothing_to_refund");
    let arrived = transfer.transfer_no;
    assert!(
        showcase_sales::transfer_notice(&m.w.deps, arrived.as_bytes())
            .await
            .unwrap()
    );
    assert_eq!(m.order().await.transfer, TransferState::Arrived);
}

#[tokio::test]
async fn a_second_payment_for_the_same_module_goes_back_by_itself() {
    let m = market().await;
    let second = m.buy().await.order_id;
    let (first, no) = m.paid().await;
    let again = showcase_sales::pay_open(&m.w.deps, first, "203.0.113.7".into()).await;
    assert!(again.unwrap().is_none());
    // The other order's form was open when the first one was paid.
    let extra = m.open(second).await;
    assert_ne!(no, extra);
    m.desk.fail_next(ConnectorError::transient("try again"));
    let body = format!("{extra},paid,{PRICE}");
    let r = showcase_sales::payment_notice(&m.w.deps, body.as_bytes()).await;
    assert!(r.is_err(), "the company sends it again");
    // It went back although its answer was lost: the next notice asks before it sends more.
    m.desk.note(&extra, |x| x.back = true);
    m.notice(&extra, PRICE).await;
    assert_eq!(m.refunds(), vec![(extra, PRICE)]);
    // The payer of an order that was never paid is not the seller's to see.
    let sold = showcase::list(&m.w.deps, &m.w.owner_ctx).await.unwrap();
    assert!(sold.orders.iter().all(|o| o.order_id == first));
}

#[tokio::test]
async fn a_module_is_tried_once_and_stays_when_it_is_bought() {
    let m = market().await;
    let tried = showcase::try_module(&m.w.deps, &m.buyer, m.offer, TakeInput::default())
        .await
        .unwrap();
    assert_eq!(tried.trial_until, Some(m.buyer.now + TRIAL));
    assert!(m.installed().await);
    assert_eq!(m.tick(m.after(TRIAL - Duration::HOUR)).await.changed, 0);
    assert_eq!(m.tick(m.after(TRIAL)).await.changed, 1);
    assert!(!m.installed().await);
    let again = InstallInput { blueprint: None };
    let back = modules::install(&m.w.deps, &m.buyer, "cargo", again).await;
    assert_eq!(back.unwrap_err().code, ErrorCode::NotFound);
    let twice = showcase::try_module(&m.w.deps, &m.buyer, m.offer, TakeInput::default()).await;
    refused(twice, "tried_already");
    let card = &showcase::list(&m.w.deps, &m.buyer).await.unwrap().offers[0];
    assert!(!card.can_try && !card.can_take && card.taken.is_none());

    m.paid().await;
    assert!(m.installed().await);
    m.tick(m.after(TRIAL * 2)).await;
    assert!(m.installed().await);
}

#[tokio::test]
async fn the_seller_gives_the_money_back_and_the_module_leaves() {
    let m = market().await;
    let (order, no) = m.paid().await;
    let buyers = m.refund(&m.buyer, order).await;
    assert_eq!(buyers.err().unwrap().code, ErrorCode::NotFound);
    m.desk.fail_next(ConnectorError::permanent("no balance"));
    let r = m.refund(&m.w.owner_ctx, order).await;
    refused(r, "refund_refused");
    assert_eq!(m.order().await.state, OrderState::Paid);
    m.desk.fail_next(ConnectorError::unknown("no answer"));
    let r = m.refund(&m.w.owner_ctx, order).await;
    refused(r, "refund_running");
    assert_eq!(m.order().await.state, OrderState::Refunding);
    // Asked again at once it waits for that answer; the background run then settles it.
    refused(m.refund(&m.w.owner_ctx, order).await, "refund_running");
    m.tick(m.after(ANSWER_WITHIN)).await;
    assert_eq!(m.order().await.state, OrderState::Refunded);
    assert_eq!(m.refunds().last(), Some(&(no, PRICE)));
    m.tick(m.after(HOLD)).await;
    assert!(m.desk.transfers.lock().unwrap().is_empty());
    assert!(!m.installed().await);
    let take = showcase::take(&m.w.deps, &m.buyer, m.offer, TakeInput::default()).await;
    refused(take, "not_paid");
    assert!(m.buy().await.pay_url.is_some(), "it can be bought again");
}

#[tokio::test]
async fn a_module_that_cannot_be_put_in_place_is_paid_back_after_a_day() {
    let m = market().await;
    let order = m.buy().await.order_id;
    let no = m.open(order).await;
    let off = ReviewInput {
        version: 1,
        list: false,
        reason: Some("Kapandı".into()),
    };
    showcase::review(&m.w.deps, &m.w.owner_ctx, m.offer, off)
        .await
        .unwrap();
    m.notice(&no, PRICE).await;
    let o = m.order().await;
    assert_eq!((o.state, o.installed), (OrderState::Paid, false));
    assert_eq!(m.tick(m.after(Duration::HOUR)).await.failed, 1);
    assert!(m.refunds().is_empty());
    m.tick(m.after(DELIVER_WITHIN)).await;
    assert_eq!(m.refunds(), vec![(no, PRICE)]);
    assert_eq!(m.order().await.state, OrderState::Refunded);
}

#[tokio::test]
async fn a_refund_whose_answer_was_lost_is_not_made_twice() {
    let m = market().await;
    let (order, no) = m.paid().await;
    let less = RefundInput {
        amount_minor: PRICE - 1,
    };
    let r = showcase_sales::refund(&m.w.deps, &m.w.owner_ctx, order, less).await;
    refused(r, "price_changed");
    m.desk.fail_next(ConnectorError::unknown("no answer"));
    refused(m.refund(&m.w.owner_ctx, order).await, "refund_running");
    m.desk.note(&no, |x| x.back = true);
    assert_eq!(m.tick(m.after(ANSWER_WITHIN)).await.changed, 1);
    assert_eq!(m.order().await.state, OrderState::Refunded);
    assert!(!m.installed().await);
    assert_eq!(m.refunds(), vec![(no, PRICE)]);
}

#[tokio::test]
async fn an_order_is_not_paid_at_a_price_the_seller_changed() {
    let m = market().await;
    let order = m.buy().await.order_id;
    let next = OfferInput {
        offer_id: Some(m.offer),
        ..priced(PRICE * 2)
    };
    // Only its price is new, so it is on the showcase at once.
    let next = showcase::offer(&m.w.deps, &m.w.owner_ctx, next)
        .await
        .unwrap();
    assert_eq!(next.listed_version, Some(2));
    let page = showcase_sales::pay_page(&m.w.deps, order).await.unwrap();
    assert_ne!(page.unwrap().state, PayState::Open);
    let form = showcase_sales::pay_open(&m.w.deps, order, "203.0.113.7".into()).await;
    assert!(form.unwrap().is_none());
}

#[tokio::test]
async fn a_refused_share_is_sent_again_and_an_unsure_one_only_after_asking() {
    let m = market().await;
    let (_, no) = m.paid().await;
    m.desk.fail_next(ConnectorError::permanent("IBAN"));
    assert_eq!(m.tick(m.after(HOLD)).await.failed, 1);
    let o = m.order().await;
    assert_eq!(o.transfer, TransferState::None);
    assert!(!o.transfer_refused, "not the buyer's to know");
    let sold = showcase::list(&m.w.deps, &m.w.owner_ctx).await.unwrap();
    assert!(sold.orders[0].transfer_refused);
    m.desk.fail_next(ConnectorError::unknown("no answer"));
    m.tick(m.after(HOLD)).await;
    m.tick(m.after(HOLD)).await;
    assert_eq!(m.order().await.transfer, TransferState::Sending);
    m.desk.note(&no, |x| x.shared = true);
    m.tick(m.after(HOLD + ANSWER_WITHIN)).await;
    assert_eq!(m.order().await.transfer, TransferState::Sent);
    assert_eq!(m.desk.transfers.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn an_order_is_paid_within_its_time_and_an_iban_must_hold() {
    let m = market().await;
    let order = m.buy().await.order_id;
    let mut late = m.buyer.clone();
    late.now += PAY_WITHIN;
    let list = showcase::list(&m.w.deps, &late).await.unwrap();
    assert_eq!(list.orders[0].order_id, order);
    assert!(list.orders[0].pay_url.is_none());
    for wrong in [
        "TR340006100519786457841326",
        "DE330006100519786457841326",
        "TR33",
    ] {
        let r = showcase_sales::payout_set(&m.w.deps, &m.w.owner_ctx, account(wrong)).await;
        assert_eq!(r.unwrap_err().code, ErrorCode::Validation, "{wrong}");
    }
}

//! The payment of a showcase module through the gate (`jt_app::usecases::showcase_sales`): the
//! page, the way to the payment company's form and its notices.

#[path = "../../../jt_app/tests/support/market.rs"]
mod market;
#[path = "../../../jt_app/tests/support/mod.rs"]
mod support;

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use jt_webhook::pay::{ClientIp, NOTICE_BODY_LIMIT, PAY_POLICY};
use jt_webhook::{WebhookState, router};
use market::*;
use tower::ServiceExt;
use uuid::Uuid;

fn gate(m: &Market) -> Router {
    router(WebhookState {
        deps: Arc::new(m.w.deps.clone()),
    })
}

async fn ask(app: &Router, req: Request<Body>) -> Response<Body> {
    app.clone().oneshot(req).await.unwrap()
}

async fn text(resp: Response<Body>) -> String {
    let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

async fn show(app: &Router, path: &str) -> String {
    let resp = ask(app, Request::get(path).body(Body::empty()).unwrap()).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CONTENT_SECURITY_POLICY], PAY_POLICY);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    text(resp).await
}

#[tokio::test]
async fn an_order_is_paid_from_its_page_to_the_companys_notice() {
    let m = market().await;
    let app = gate(&m);
    let order = m.buy().await;
    let path = order.pay_url.unwrap();
    let path = path.strip_prefix("https://panel.test").unwrap();

    let page = show(&app, path).await;
    for part in [
        "Parcel tracking",
        "TRY 1,000.00",
        "Acme Ltd",
        "Konya",
        "Pay by card",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    // Whoever holds the address reads nothing about the buyer, nor where the seller is paid.
    for hidden in ["Ada", "ada@beta.example", "TR33"] {
        assert!(!page.contains(hidden), "{hidden}");
    }

    let back = show(&app, &format!("{path}?paid")).await;
    assert!(back.contains("Your payment is being processed") && !back.contains("<form"));
    let back = show(&app, &format!("{path}?failed")).await;
    assert!(back.contains("The payment did not go through") && back.contains("<form"));

    let mut press = Request::post(path).body(Body::empty()).unwrap();
    press
        .extensions_mut()
        .insert(ClientIp("203.0.113.9".parse().unwrap()));
    let on = ask(&app, press).await;
    assert_eq!(on.status(), StatusCode::SEE_OTHER);
    assert_eq!(on.headers()[header::LOCATION], "https://pay.test/form");
    let (no, ip) = {
        let charges = m.desk.charges.lock().unwrap();
        let c = charges.last().unwrap();
        (c.order_no.clone(), c.payer.ip.clone())
    };
    assert_eq!(ip, "203.0.113.9");

    let forged = Request::post("/hooks/paytr").body("forged".into()).unwrap();
    assert_eq!(ask(&app, forged).await.status(), StatusCode::BAD_REQUEST);
    assert!(!m.installed().await);

    // The company sends its notice until it reads `OK`; twice changes nothing.
    for _ in 0..2 {
        let notice = Request::post("/hooks/paytr")
            .body(format!("{no},paid,{PRICE}").into())
            .unwrap();
        let resp = ask(&app, notice).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(text(resp).await, "OK");
    }
    assert!(m.installed().await);
    assert!(m.refunds().is_empty());

    let page = show(&app, path).await;
    assert!(page.contains("Payment received"), "{page}");
    assert!(!page.contains("<form"), "{page}");
    // The button pressed on an older copy of the page leads back to it.
    let again = ask(&app, Request::post(path).body(Body::empty()).unwrap()).await;
    assert_eq!(again.headers()[header::LOCATION], path);
}

#[tokio::test]
async fn nothing_is_said_of_an_order_there_is_not_and_a_large_notice_is_not_read() {
    let m = market().await;
    let app = gate(&m);
    for path in [
        format!("/hooks/paytr/pay/{}", Uuid::nil()),
        "/hooks/paytr/pay/x".to_owned(),
    ] {
        let resp = ask(&app, Request::get(&path).body(Body::empty()).unwrap()).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{path}");
    }
    for path in ["/hooks/paytr", "/hooks/paytr/transfer"] {
        let large = Request::post(path)
            .body(vec![b'a'; NOTICE_BODY_LIMIT + 1].into())
            .unwrap();
        let resp = ask(&app, large).await;
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE, "{path}");
        let forged = Request::post(path).body("forged".into()).unwrap();
        let resp = ask(&app, forged).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{path}");
    }
}

//! The payment of a showcase module (`jt_app::usecases::showcase_sales`): the page an order is
//! paid on, for whoever holds its address, and what the payment company says about it.
//!
//! | Route | Answers |
//! |---|---|
//! | `GET /hooks/paytr/pay/{order_id}` | `200`, what is bought, the price and the seller's details, with one button while it can be paid; `404` for no such order |
//! | `POST /hooks/paytr/pay/{order_id}` | `303` to the payment company's own form; back to the page when it cannot be paid any more |
//! | `POST /hooks/paytr` | `200 OK` once a payment's notice is taken in; `400` for one the store did not sign; `503` for one to send again |
//! | `POST /hooks/paytr/transfer` | the same, for the money that reached sellers |
//!
//! The page asks for no card: PayTR's form does. An order's id is random, and the page shows
//! nothing about the buyer.

use std::net::IpAddr;

use axum::Extension;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, RawQuery, State};
use axum::http::header::{CONTENT_SECURITY_POLICY, LOCATION};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use jt_app::error::AppError;
use jt_app::usecases::showcase_sales::{self, PAY_PATH, PayPage, PayState};
use uuid::Uuid;

use crate::links::{escape, not_found, page, private, unavailable};
use crate::{WebhookState, raw};

/// The largest notice read (a form of some ten fields); a larger one is `413`.
pub const NOTICE_BODY_LIMIT: usize = 64 * 1024;

/// The page's content security policy: its form leads to PayTR's.
pub const PAY_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; \
                              form-action 'self' https://www.paytr.com; frame-ancestors 'none'";

/// The caller's address, put into a request's extensions by the binary: the payment company asks
/// for the buyer's.
#[derive(Clone, Copy, Debug)]
pub struct ClientIp(pub IpAddr);

/// `minor` hundredths as Turkish liras: `TRY 1,250.00`.
fn liras(minor: i64) -> String {
    let whole = (minor / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("TRY {grouped}.{:02}", minor % 100)
}

/// `back`: how the payment company sent the browser back, if it did.
fn order_page(p: &PayPage, back: Option<&str>) -> Response {
    let end = match p.state {
        // The browser may be faster than the company's notice: no second payment meanwhile.
        PayState::Open if back == Some("paid") => {
            "<meta http-equiv=\"refresh\" content=\"5\"><p><strong>Your payment is being processed.</strong> \
             Do not pay again; this page refreshes itself shortly.</p>"
        }
        PayState::Open => {
            "<p>After the payment the module is installed in your business by itself. \
             <a href=\"/terms#en-module-sales\">Sales and refund terms</a></p>\
             <form method=\"post\"><button type=\"submit\">Pay by card</button></form>"
        }
        PayState::Paid => {
            "<p><strong>Payment received.</strong> The module is being installed in your business; \
             you can close this page.</p>"
        }
        PayState::PaidBack => "<p><strong>The payment was refunded.</strong></p>",
        PayState::Over => {
            "<p><strong>This order can no longer be paid.</strong> You can order the module again \
             from the showcase.</p>"
        }
    };
    let failed = if p.state == PayState::Open && back == Some("failed") {
        "<p><strong>The payment did not go through.</strong> You can try again.</p>"
    } else {
        ""
    };
    let body = format!(
        "{failed}<p>Price: <strong>{}</strong> (VAT included)</p>\
         <p>Seller: {}<br>{}<br>{}</p>{end}",
        liras(p.amount_minor),
        escape(&p.seller.name),
        escape(&p.seller.address),
        escape(&p.seller.contact),
    ) + "<p><a href=\"/showcase?tab=orders\">Back to Jeeta</a></p>";
    let mut resp = page(StatusCode::OK, "en", &p.title, &body);
    resp.headers_mut().insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(PAY_POLICY),
    );
    resp
}

/// `GET …/pay/{order_id}`: the page.
pub(crate) async fn show(
    State(state): State<WebhookState>,
    path: Result<Path<Uuid>, PathRejection>,
    RawQuery(back): RawQuery,
) -> Response {
    let Ok(Path(id)) = path else {
        return not_found();
    };
    match showcase_sales::pay_page(state.deps.as_ref(), id).await {
        Ok(Some(p)) => order_page(&p, back.as_deref()),
        Ok(None) => not_found(),
        Err(e) => unavailable(jt_app::gate::CORE, "pay_page", &e),
    }
}

/// `POST …/pay/{order_id}`: on to the payment company's form.
pub(crate) async fn open(
    State(state): State<WebhookState>,
    ip: Option<Extension<ClientIp>>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Response {
    let Ok(Path(id)) = path else {
        return not_found();
    };
    let ip = ip.map_or_else(|| "127.0.0.1".to_owned(), |Extension(ip)| ip.0.to_string());
    let to = match showcase_sales::pay_open(state.deps.as_ref(), id, ip).await {
        Ok(Some(form)) => String::from(form),
        // Paid meanwhile, or too late: the page says which.
        Ok(None) => format!("{PAY_PATH}/{id}"),
        Err(e) => return unavailable(jt_app::gate::CORE, "pay_open", &e),
    };
    let Ok(location) = HeaderValue::from_str(&to) else {
        return not_found();
    };
    let mut resp = StatusCode::SEE_OTHER.into_response();
    resp.headers_mut().insert(LOCATION, location);
    private(resp.headers_mut());
    resp
}

/// What the payment company is told: it sends a notice again until it reads `OK`.
fn answer(what: &'static str, taken: Result<bool, AppError>) -> Response {
    match taken {
        Ok(true) => "OK".into_response(),
        Ok(false) => {
            tracing::warn!(what, "a payment notice the store did not sign was refused");
            StatusCode::BAD_REQUEST.into_response()
        }
        Err(e) => {
            tracing::error!(
                tags.module = jt_app::gate::CORE,
                what,
                code = e.code.as_str(),
                error = %e,
                "a payment notice was not taken in"
            );
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// `POST /hooks/paytr`: a payment that was made, or was not.
pub(crate) async fn payment(State(state): State<WebhookState>, body: Body) -> Response {
    match raw::read(body, NOTICE_BODY_LIMIT).await {
        Ok(body) => answer(
            "payment",
            showcase_sales::payment_notice(state.deps.as_ref(), &body).await,
        ),
        Err(e) => e.status().into_response(),
    }
}

/// `POST /hooks/paytr/transfer`: sellers' shares that arrived.
pub(crate) async fn transfer(State(state): State<WebhookState>, body: Body) -> Response {
    match raw::read(body, NOTICE_BODY_LIMIT).await {
        Ok(body) => answer(
            "transfer",
            showcase_sales::transfer_notice(state.deps.as_ref(), &body).await,
        ),
        Err(e) => e.status().into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_written_as_people_here_write_it() {
        assert_eq!(liras(1000), "TRY 10.00");
        assert_eq!(liras(125_005), "TRY 1,250.05");
        assert_eq!(liras(123_456_700), "TRY 1,234,567.00");
    }
}

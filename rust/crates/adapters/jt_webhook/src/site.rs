//! The line a business's own site carries (`jt_app::usecases::results::site`): its script, and
//! what the script says.
//!
//! | Route | Answers |
//! |---|---|
//! | `GET /s/{token}` | the script (`site.js`), kept by browsers for an hour |
//! | `POST /s/{token}` | `204` once the visit or the cart is counted. The body is three lines of text: `visit` or `cart`, the `utm_source` of the address and the host of the page before it; one over [`BODY_LIMIT`] is `413`, any other body `400` |
//!
//! A token that names no site is `404`. The script sets no cookie and no answer is read by it, so
//! no other origin is allowed anything; nothing about the visitor (address, agent string) is
//! stored or logged.

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use jt_app::error::{AppError, ErrorCode};
use jt_app::usecases::results::site::{self, Hit};

use crate::{WebhookState, raw};

/// The script's template.
pub(crate) const SITE_ROUTE: &str = "/s/{token}";
/// The largest body read.
pub const BODY_LIMIT: usize = 512;
const SCRIPT: &str = include_str!("site.js");

fn status(e: &AppError) -> StatusCode {
    if e.code == ErrorCode::NotFound {
        return StatusCode::NOT_FOUND;
    }
    tracing::error!(
        tags.module = jt_app::usecases::modules::RESULTS,
        route = SITE_ROUTE,
        code = e.code.as_str(),
        "a site's visit could not be counted"
    );
    StatusCode::SERVICE_UNAVAILABLE
}

/// `GET /s/…`: the script.
pub(crate) async fn script(
    State(state): State<WebhookState>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let Ok(Path(token)) = path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match site::workspace_of(state.deps.as_ref(), &token) {
        Ok(_) => (
            [
                (CONTENT_TYPE, "text/javascript; charset=utf-8"),
                (CACHE_CONTROL, "public, max-age=3600"),
            ],
            SCRIPT,
        )
            .into_response(),
        Err(e) => status(&e).into_response(),
    }
}

/// `POST /s/…`: a visit or a cart.
pub(crate) async fn hit(
    State(state): State<WebhookState>,
    path: Result<Path<String>, PathRejection>,
    body: Body,
) -> StatusCode {
    let Ok(Path(token)) = path else {
        return StatusCode::NOT_FOUND;
    };
    let deps = state.deps.as_ref();
    if let Err(e) = site::workspace_of(deps, &token) {
        return status(&e);
    }
    let raw = match raw::read(body, BODY_LIMIT).await {
        Ok(raw) => raw,
        Err(e) => return e.status(),
    };
    let Ok(text) = std::str::from_utf8(&raw) else {
        return StatusCode::BAD_REQUEST;
    };
    let mut lines = text.split('\n');
    let cart = match lines.next() {
        Some("visit") => false,
        Some("cart") => true,
        _ => return StatusCode::BAD_REQUEST,
    };
    let said = Hit {
        cart,
        utm: lines.next().unwrap_or_default(),
        referrer: lines.next().unwrap_or_default(),
    };
    match site::hit(deps, &token, &said, deps.clock.now()).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(e) => status(&e),
    }
}

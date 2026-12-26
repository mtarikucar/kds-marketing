//! The line on a business's own site through the gate (`jt_app::usecases::results::site`): its
//! script, the counts it brings by day and source, and what is refused.

#[path = "../../../jt_app/tests/support/mod.rs"]
mod support;

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use jt_app::usecases::results::site;
use jt_webhook::{WebhookState, router};
use support::*;
use tower::ServiceExt;

fn gate(w: &World) -> Router {
    router(WebhookState {
        deps: Arc::new(w.deps.clone()),
    })
}

/// The path the workspace's own line names.
async fn path(w: &World) -> String {
    let line = site::site(&w.deps, &w.owner_ctx)
        .await
        .unwrap()
        .snippet
        .unwrap();
    let src = line.split('"').nth(1).unwrap();
    src.strip_prefix("https://panel.test").unwrap().to_owned()
}

async fn say(app: &Router, path: &str, body: impl Into<Body>) -> StatusCode {
    app.clone()
        .oneshot(Request::post(path).body(body.into()).unwrap())
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn visits_and_carts_are_counted_by_where_they_came_from() {
    let w = world().await;
    w.install_module("results").await;
    let (app, path) = (gate(&w), path(&w).await);

    let got = app
        .clone()
        .oneshot(Request::get(&path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(got.status(), StatusCode::OK);
    assert_eq!(
        got.headers()[header::CONTENT_TYPE],
        "text/javascript; charset=utf-8"
    );
    assert!(got.headers().get(header::SET_COOKIE).is_none());
    let script = to_bytes(got.into_body(), usize::MAX).await.unwrap();
    assert!(!script.is_empty());

    for body in [
        "visit\n\nl.instagram.com",
        "visit\nig\n",
        "cart\nig\n",
        "visit\n\n",
        "visit\n\nwww.google.com",
    ] {
        assert_eq!(
            say(&app, &path, body).await,
            StatusCode::NO_CONTENT,
            "{body:?}"
        );
    }
    let out = site::site(&w.deps, &w.owner_ctx).await.unwrap();
    let of = |k: &str| out.sources.get(k).map(|c| (c.visits, c.carts));
    assert_eq!(of("instagram"), Some((2, 1)));
    assert_eq!(of("direct"), Some((1, 0)));
    assert_eq!(out.sources.values().map(|c| c.visits).sum::<i64>(), 4);
    assert!(out.last_at.is_some());
}

#[tokio::test]
async fn what_names_no_site_or_says_nothing_known_is_refused() {
    let w = world().await;
    let (app, path) = (gate(&w), path(&w).await);
    // The module is not there: its line counts nothing.
    assert_eq!(say(&app, &path, "visit\n\n").await, StatusCode::NOT_FOUND);
    w.install_module("results").await;

    let mut other = path.clone();
    let last = if other.pop() == Some('0') { '1' } else { '0' };
    other.push(last);
    for bad in [other.as_str(), "/s/x", "/s/%FF"] {
        assert_eq!(
            say(&app, bad, "visit\n\n").await,
            StatusCode::NOT_FOUND,
            "{bad}"
        );
    }
    assert_eq!(say(&app, &path, "buy\n\n").await, StatusCode::BAD_REQUEST);
    assert_eq!(say(&app, &path, vec![0xff]).await, StatusCode::BAD_REQUEST);
    assert_eq!(
        say(&app, &path, "x".repeat(jt_webhook::site::BODY_LIMIT + 1)).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let out = site::site(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(out.sources.is_empty());
    assert!(out.last_at.is_none());
}

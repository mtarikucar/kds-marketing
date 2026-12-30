//! Answers are sent gzipped to a client that takes it, the text ones only ([`layer`]): pictures,
//! videos and archives are packed already, and an event stream must leave as it is written.

use axum::http::{Extensions, HeaderMap, StatusCode, Version, header};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{And, Predicate, SizeAbove};

/// An answer whose length is known to be under this is sent as it is: packing it saves nothing.
const LEAST_BYTES: u16 = 1024;

/// The media types worth packing.
const TEXT: &[&str] = &[
    "application/json",
    "application/javascript",
    "application/manifest+json",
    "application/xml",
    "image/svg+xml",
    "text/css",
    "text/csv",
    "text/html",
    "text/javascript",
    "text/plain",
];

type Worth = fn(StatusCode, Version, &HeaderMap, &Extensions) -> bool;

pub fn layer() -> CompressionLayer<And<SizeAbove, Worth>> {
    CompressionLayer::new().compress_when(SizeAbove::new(LEAST_BYTES).and(is_text as Worth))
}

fn is_text(_: StatusCode, _: Version, headers: &HeaderMap, _: &Extensions) -> bool {
    let kind = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    kind.is_some_and(|kind| {
        let kind = kind.split(';').next().unwrap_or_default().trim();
        TEXT.iter().any(|t| kind.eq_ignore_ascii_case(t))
    })
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, Response};
    use axum::routing::get;
    use tower::ServiceExt;

    use super::*;

    async fn answer(kind: &'static str, bytes: usize, accept: Option<&str>) -> Response<Body> {
        let app = Router::new()
            .route(
                "/",
                get(move || async move { ([(header::CONTENT_TYPE, kind)], "a".repeat(bytes)) }),
            )
            .layer(layer());
        let mut req = Request::get("/");
        if let Some(accept) = accept {
            req = req.header(header::ACCEPT_ENCODING, accept);
        }
        app.oneshot(req.body(Body::empty()).unwrap()).await.unwrap()
    }

    fn encoding(resp: &Response<Body>) -> Option<&str> {
        Some(
            resp.headers()
                .get(header::CONTENT_ENCODING)?
                .to_str()
                .unwrap(),
        )
    }

    #[tokio::test]
    async fn a_long_json_answer_is_gzipped_for_a_client_that_takes_it() {
        let resp = answer("application/json; charset=utf-8", 50_000, Some("gzip, br")).await;
        assert_eq!(encoding(&resp), Some("gzip"));
        assert_eq!(resp.headers()[header::VARY], "accept-encoding");
        let sent = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert!(sent.starts_with(&[0x1f, 0x8b]) && sent.len() < 5_000);
    }

    #[tokio::test]
    async fn other_answers_leave_as_they_are() {
        for (kind, bytes, accept) in [
            ("application/json", 50_000, None),
            ("application/json", 100, Some("gzip")),
            ("image/jpeg", 50_000, Some("gzip")),
            ("video/mp4", 50_000, Some("gzip")),
            ("text/event-stream", 50_000, Some("gzip")),
        ] {
            let resp = answer(kind, bytes, accept).await;
            assert_eq!(encoding(&resp), None, "{kind} {bytes} {accept:?}");
            let sent = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            assert_eq!(sent.len(), bytes);
        }
    }
}

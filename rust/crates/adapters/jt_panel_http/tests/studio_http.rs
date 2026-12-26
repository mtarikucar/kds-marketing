use axum::http::{Method, StatusCode};
use jt_testkit::panel::{Panel, expect_error};
use serde_json::json;

#[test]
fn studio_routes_have_exact_catalog_twins() {
    let routes: Vec<_> = jt_panel_http::ROUTES
        .iter()
        .copied()
        .filter(|(_, p)| p.starts_with("/api/studio/"))
        .collect();
    assert_eq!(
        routes,
        [
            ("GET", "/api/studio/overview"),
            ("GET", "/api/studio/ledger"),
            ("POST", "/api/studio/ledger/export"),
            ("GET", "/api/studio/adsets"),
            ("POST", "/api/studio/adsets/bind"),
            ("POST", "/api/studio/budget-moves"),
            ("GET", "/api/studio/learned"),
            ("POST", "/api/studio/judgments"),
            ("POST", "/api/studio/files"),
            ("POST", "/api/studio/files/stream"),
            ("DELETE", "/api/studio/files/stream"),
            ("POST", "/api/studio/slots/{slot_id}/piece"),
            ("GET", "/api/studio/pending"),
            ("GET", "/api/studio/slots/{slot_id}"),
            ("POST", "/api/studio/slots/{slot_id}/cancel"),
            ("POST", "/api/studio/trends"),
            ("POST", "/api/studio/hypotheses/proposals"),
            ("POST", "/api/studio/brake"),
            ("POST", "/api/studio/approvals"),
            ("GET", "/api/studio/slots/{slot_id}/tiktok"),
            ("POST", "/api/studio/slots/{slot_id}/tiktok"),
            ("GET", "/api/studio/slots/{slot_id}/tiktok/metrics"),
            // The materials library (spec 2026-11-03 §5.2): its twins, then a human's decisions.
            ("GET", "/api/studio/projects"),
            ("POST", "/api/studio/projects"),
            ("GET", "/api/studio/projects/{project_id}"),
            ("PATCH", "/api/studio/projects/{project_id}"),
            ("POST", "/api/studio/projects/{project_id}/materials"),
            ("POST", "/api/studio/projects/{project_id}/requests"),
            (
                "PATCH",
                "/api/studio/projects/{project_id}/requests/{request_id}"
            ),
            ("POST", "/api/studio/projects/{project_id}/productions"),
            ("POST", "/api/studio/projects/{project_id}/publications"),
            (
                "POST",
                "/api/studio/projects/{project_id}/outputs/{output_id}/schedule"
            ),
            ("GET", "/api/studio/olays"),
            ("GET", "/api/studio/olays/{olay_id}"),
            ("POST", "/api/studio/olays"),
            ("PATCH", "/api/studio/olays/{olay_id}"),
            ("GET", "/api/studio/materials"),
            ("GET", "/api/studio/materials/{material_id}"),
            ("GET", "/api/studio/material-intelligence"),
            ("GET", "/api/studio/material-productions"),
            ("POST", "/api/studio/material-productions"),
            ("GET", "/api/studio/materials/{material_id}/intelligence"),
            ("PATCH", "/api/studio/materials/{material_id}/intelligence"),
            ("GET", "/api/studio/materials/{material_id}/preview"),
            ("POST", "/api/studio/materials/{material_id}/analysis/retry"),
            ("POST", "/api/studio/materials"),
            ("PATCH", "/api/studio/materials/{material_id}/tags"),
            ("GET", "/api/studio/slots/{slot_id}/materials"),
            ("GET", "/api/studio/calendar"),
            ("GET", "/api/studio/shoot-requests"),
            ("POST", "/api/studio/shoot-requests"),
            ("POST", "/api/studio/shoot-requests/{request_id}/resolve"),
            ("POST", "/api/studio/shoot-plan"),
            ("GET", "/api/studio/shoot-link"),
            ("POST", "/api/studio/shoot-link"),
            ("DELETE", "/api/studio/shoot-link"),
            ("POST", "/api/studio/olays/{olay_id}/confirm"),
            ("PUT", "/api/studio/materials/{material_id}/rights"),
            ("PUT", "/api/studio/materials/{material_id}/permission"),
            ("POST", "/api/studio/materials/{material_id}/free"),
            ("POST", "/api/studio/materials/{material_id}/bind"),
            ("POST", "/api/studio/materials/{material_id}/delete"),
            ("PUT", "/api/studio/calendar/{key}/{year}"),
            ("PUT", "/api/studio/materials/policy"),
            // Releasing a slot's caption findings (§7): a human's, behind the strategy gate.
            ("POST", "/api/studio/slots/{slot_id}/material-check/release"),
            // Olay-driven publishing (§14.3): its twins, then the posting policy, a human's.
            ("GET", "/api/studio/post-requests"),
            ("POST", "/api/studio/post-requests/{request_id}/proposal"),
            ("GET", "/api/studio/posts"),
            ("GET", "/api/studio/summary"),
            ("PUT", "/api/studio/posting-policy")
        ]
    );
    for route in routes {
        assert_eq!(
            jt_app::catalog::CATALOG
                .iter()
                .filter(|r| r.panel_route == Some(route))
                .count(),
            1
        );
    }
    // The TikTok posting screen is the panel's alone: no agent tool reaches it.
    for id in [
        "studio.tiktok_posting",
        "studio.tiktok_post",
        "studio.tiktok_metrics",
    ] {
        let row = jt_app::catalog::find(id).unwrap();
        assert!(row.panel_only && row.mcp_tool.is_none(), "{id}");
    }
}

/// The TikTok posting screen's routes are served, behind the strategy gate.
#[tokio::test]
async fn tiktok_posting_routes_are_served_behind_the_strategy_gate() {
    let panel = Panel::new().await;
    let (cookie, _) = panel.register("tiktok@studio.test", "TikTok").await;
    let slot = jt_app::ports::studio::SlotId::new_v7();
    let path = format!("/api/studio/slots/{slot}/tiktok");
    for read in [path.clone(), format!("{path}/metrics")] {
        expect_error(
            panel.get(&read, &cookie).await,
            StatusCode::CONFLICT,
            "STRATEGY_REQUIRED",
        )
        .await;
    }
    let post = json!({
        "title": "Merhaba",
        "privacy_level": "SELF_ONLY",
        "allow_comment": false,
        "allow_duet": false,
        "allow_stitch": false,
        "disclose_commercial": false,
        "your_brand": false,
        "branded_content": false,
    });
    expect_error(
        panel
            .send(
                Method::POST,
                &path,
                Some(&cookie),
                Some(json!({ "expected_revision": 1, "post": post })),
            )
            .await,
        StatusCode::CONFLICT,
        "STRATEGY_REQUIRED",
    )
    .await;
}

/// `POST /api/studio/files/stream` (`studio.file_stream`, design 2026-11-29 §5.6.5): the file is
/// the raw body, its type `Content-Type`, its name `X-Jeeta-Filename` (URL-encoded, as the panel
/// sends it), the retry key `X-Jeeta-Request-Key`; the answer is the stored file, as
/// `POST /api/studio/files` answers it. A body past axum's 2 MiB default is read as a stream.
#[tokio::test]
async fn a_file_streams_as_the_raw_body_of_a_persons_request() {
    use axum::body::Body;
    use axum::http::{Request, header};
    use jt_testkit::fakes::files::MemoryFiles;
    use jt_testkit::panel::{REQUESTED_WITH, ok_json};
    use std::sync::Arc;
    let mut p = Panel::new().await;
    p.deps.files = Arc::new(MemoryFiles::default());
    p.app = jt_panel_http::router(jt_panel_http::AppState {
        deps: p.deps.clone(),
        gate: Arc::new(jt_testkit::fakes::ModulesReadyGate(Arc::new(
            jt_pg::PgStrategyGate::new(p.db.pool.clone()),
        ))),
        cookie_secure: false,
        panel_dir: None,
    });
    let (cookie, _) = p.register("stream@studio.test", "Stream").await;
    let upload = |cookie: Option<&str>, headers: &[(&str, &str)], body: Vec<u8>| {
        let mut req =
            Request::post("/api/studio/files/stream").header(REQUESTED_WITH.0, REQUESTED_WITH.1);
        if let Some(cookie) = cookie {
            req = req.header(header::COOKIE, cookie);
        }
        for (name, value) in headers {
            req = req.header(*name, *value);
        }
        req.body(Body::from(body)).unwrap()
    };
    let png = b"\x89PNG\r\n\x1a\nstreamed".to_vec();
    let headers = [
        ("content-type", "image/png"),
        (
            "x-jeeta-filename",
            "ekran%20g%C3%B6r%C3%BCnt%C3%BCs%C3%BC.png",
        ),
        ("x-jeeta-request-key", "shot-1"),
    ];
    let stored = ok_json(p.call(upload(Some(&cookie), &headers, png.clone())).await).await;
    assert!(stored["id"].is_string(), "{stored}");
    assert_eq!(stored["filename"], "ekran görüntüsü.png");
    assert_eq!(stored["mime"], "image/png");
    assert_eq!(stored["size_bytes"], png.len());
    // A retry with the same key is the same file.
    let again = ok_json(p.call(upload(Some(&cookie), &headers, png.clone())).await).await;
    assert_eq!(again["id"], stored["id"]);
    // A phone's QuickTime video, larger than a JSON body may be.
    let mut mov = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  ".to_vec();
    mov.resize(3 << 20, 7);
    let video = ok_json(
        p.call(upload(
            Some(&cookie),
            &[
                ("content-type", "video/quicktime"),
                ("x-jeeta-filename", "IMG_0001.MOV"),
                ("x-jeeta-request-key", "mov-1"),
            ],
            mov,
        ))
        .await,
    )
    .await;
    assert_eq!(video["mime"], "video/quicktime");
    assert_eq!(video["size_bytes"], 3 << 20);
    // A file over what one request may carry goes in parts, each naming its bytes in
    // Content-Range: `{received, total}` until the last answers the stored file.
    let mut big = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  ".to_vec();
    big.resize(3 << 20, 9);
    let total = big.len();
    let part = |range: String, body: Vec<u8>| {
        upload(
            Some(&cookie),
            &[
                ("content-type", "video/quicktime"),
                ("x-jeeta-filename", "IMG_0004.MOV"),
                ("x-jeeta-request-key", "parts-1"),
                ("content-range", range.as_str()),
            ],
            body,
        )
    };
    let half = total / 2;
    let first = ok_json(
        p.call(part(
            format!("bytes 0-{}/{total}", half - 1),
            big[..half].to_vec(),
        ))
        .await,
    )
    .await;
    assert_eq!(first, json!({"received": half, "total": total}));
    let asked = ok_json(p.call(part(format!("bytes */{total}"), Vec::new())).await).await;
    assert_eq!(asked, json!({"received": half, "total": total}));
    // A part that does not start where the held bytes end: 409 saying where to go on.
    let body = expect_error(
        p.call(part(format!("bytes 0-9/{total}"), big[..10].to_vec()))
            .await,
        StatusCode::CONFLICT,
        "CONFLICT",
    )
    .await;
    assert_eq!(body["details"]["reason"], "upload_offset");
    assert_eq!(body["details"]["received"], half);
    let last = ok_json(
        p.call(part(
            format!("bytes {half}-{}/{total}", total - 1),
            big[half..].to_vec(),
        ))
        .await,
    )
    .await;
    assert!(last["id"].is_string(), "{last}");
    assert_eq!(last["size_bytes"], total);
    assert_eq!(last["filename"], "IMG_0004.MOV");
    // A file half sent is given up by `DELETE` under its key: its staged bytes go.
    ok_json(
        p.call(upload(
            Some(&cookie),
            &[
                ("content-type", "video/quicktime"),
                ("x-jeeta-filename", "IMG_0006.MOV"),
                ("x-jeeta-request-key", "parts-3"),
                ("content-range", format!("bytes 0-9/{total}").as_str()),
            ],
            big[..10].to_vec(),
        ))
        .await,
    )
    .await;
    let abort = |key: Option<&str>| {
        let mut req = Request::delete("/api/studio/files/stream")
            .header(REQUESTED_WITH.0, REQUESTED_WITH.1)
            .header(header::COOKIE, &cookie);
        if let Some(key) = key {
            req = req.header("x-jeeta-request-key", key);
        }
        req.body(Body::empty()).unwrap()
    };
    let given_up = ok_json(p.call(abort(Some("parts-3"))).await).await;
    assert_eq!(given_up, json!({"discarded": true}));
    let again = ok_json(p.call(abort(Some("parts-3"))).await).await;
    assert_eq!(again, json!({"discarded": false}));
    let body = expect_error(
        p.call(abort(None)).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION",
    )
    .await;
    assert_eq!(body["details"]["field"], "request_key");
    // A part over the part limit is refused before its body is read.
    let body = expect_error(
        p.call(upload(
            Some(&cookie),
            &[
                ("content-type", "video/quicktime"),
                ("x-jeeta-filename", "IMG_0005.MOV"),
                ("x-jeeta-request-key", "parts-2"),
                ("content-range", "bytes 0-60000000/150000000"),
            ],
            Vec::new(),
        ))
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION",
    )
    .await;
    assert_eq!(body["details"]["reason"], "part_too_large");
    // A header missing or not decoding, or bytes not of the type said, is 422 naming it.
    for (headers, field) in [
        (
            vec![("content-type", "image/png"), ("x-jeeta-request-key", "a")],
            "filename",
        ),
        (
            vec![("content-type", "image/png"), ("x-jeeta-filename", "a.png")],
            "request_key",
        ),
        (
            vec![
                ("content-type", "image/png"),
                ("x-jeeta-filename", "%FF.png"),
                ("x-jeeta-request-key", "b"),
            ],
            "filename",
        ),
        (
            vec![
                ("content-type", "image/jpeg"),
                ("x-jeeta-filename", "a.jpg"),
                ("x-jeeta-request-key", "c"),
            ],
            "media",
        ),
    ] {
        let body = expect_error(
            p.call(upload(Some(&cookie), &headers, png.clone())).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION",
        )
        .await;
        assert_eq!(body["details"]["field"], field, "{body}");
    }
    // Signed in only.
    expect_error(
        p.call(upload(None, &headers, png)).await,
        StatusCode::UNAUTHORIZED,
        "UNAUTHENTICATED",
    )
    .await;
    // The panel's own: no agent tool reaches it.
    let row = jt_app::catalog::find("studio.file_stream").unwrap();
    assert!(row.panel_only && row.mcp_tool.is_none());
    assert_eq!(
        jt_app::gate::gating_module("studio.file_stream"),
        Some("materials")
    );
}

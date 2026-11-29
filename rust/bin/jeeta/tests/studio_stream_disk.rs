//! `studio.file_stream` over the disk store the server runs (design 2026-11-29 §5.6.5): the
//! panel's route, each request's raw body sent chunked with no `Content-Length`, a whole file and
//! one in parts; staged files kept apart until the last part, gone when a first part fails or the
//! upload is given up.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use jt_app::ports::files::{FileStore, StoredFile};
use jt_testkit::fakes::{FIXED_NOW, FixedClock};
use jt_testkit::panel::{Panel, REQUESTED_WITH, expect_error, ok_json, workspace_of};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A directory of its own, removed when the test ends.
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "stream-disk-{}-{}",
            std::process::id(),
            time::OffsetDateTime::now_utc().unix_timestamp_nanos()
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `bytes` as a body of `chunk` bytes at a time whose length is never said.
fn chunked(bytes: &[u8], chunk: usize) -> Body {
    let chunks: Vec<Result<Vec<u8>, std::io::Error>> =
        bytes.chunks(chunk).map(|c| Ok(c.to_vec())).collect();
    Body::from_stream(futures_util::stream::iter(chunks))
}

/// The staged files (`.{upload}.part`) in tenant directory `dir`.
fn staged(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".part"))
        .collect()
}

/// A QuickTime movie of `n` bytes.
fn movie(n: usize, fill: u8) -> Vec<u8> {
    let mut bytes = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  ".to_vec();
    bytes.resize(n, fill);
    bytes
}

#[tokio::test]
async fn a_chunked_body_streams_to_the_disk_whole_and_in_parts() {
    let dir = Temp::new();
    let mut p = Panel::new().await;
    let disk = Arc::new(
        jt_files::DiskFiles::new(
            &dir.0,
            "https://files.example.com".parse().unwrap(),
            [7; 32],
            Arc::new(FixedClock(FIXED_NOW)),
        )
        .unwrap(),
    );
    p.deps.files = disk.clone();
    p.app = jt_panel_http::router(jt_panel_http::AppState {
        deps: p.deps.clone(),
        gate: Arc::new(jt_testkit::fakes::ModulesReadyGate(Arc::new(
            jt_pg::PgStrategyGate::new(p.db.pool.clone()),
        ))),
        cookie_secure: false,
        panel_dir: None,
    });
    let (cookie, me) = p.register("disk@studio.test", "Disk").await;
    let ws = workspace_of(&me);
    let tenant = dir.0.join(ws.to_string());
    let request = |method: &str, key: &str, range: Option<String>, body: Body| {
        let mut req = Request::builder()
            .method(method)
            .uri("/api/studio/files/stream")
            .header(REQUESTED_WITH.0, REQUESTED_WITH.1)
            .header(header::COOKIE, &cookie)
            .header("content-type", "video/quicktime")
            .header("x-jeeta-filename", "IMG_0001.MOV")
            .header("x-jeeta-request-key", key);
        if let Some(range) = range {
            req = req.header("content-range", range);
        }
        let req = req.body(body).unwrap();
        assert!(req.headers().get(header::CONTENT_LENGTH).is_none());
        req
    };
    // A whole file, its length unsaid: written as it comes, the stored bytes its own.
    let whole = movie(3 << 20, 7);
    let stored = ok_json(
        p.call(request("POST", "whole", None, chunked(&whole, 64 << 10)))
            .await,
    )
    .await;
    let file: StoredFile = serde_json::from_value(stored).unwrap();
    assert_eq!(file.size_bytes, whole.len() as u64);
    assert_eq!(disk.read(ws, file.id).await.unwrap().bytes, whole);
    // In parts: each staged apart from the files, the last promoting them.
    let big = movie(5 << 20, 9);
    let total = big.len();
    let half = total / 2;
    let first = ok_json(
        p.call(request(
            "POST",
            "parts",
            Some(format!("bytes 0-{}/{total}", half - 1)),
            chunked(&big[..half], 64 << 10),
        ))
        .await,
    )
    .await;
    assert_eq!(first, json!({"received": half, "total": total}));
    assert_eq!(staged(&tenant).len(), 1);
    // A part whose body ends before its range does: refused, what was held kept.
    let body = expect_error(
        p.call(request(
            "POST",
            "parts",
            Some(format!("bytes {half}-{}/{total}", total - 1)),
            chunked(&big[half..total - 10], 64 << 10),
        ))
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION",
    )
    .await;
    assert_eq!(body["details"]["reason"], "part_length");
    let asked = ok_json(
        p.call(request(
            "POST",
            "parts",
            Some(format!("bytes */{total}")),
            Body::empty(),
        ))
        .await,
    )
    .await;
    assert_eq!(asked, json!({"received": half, "total": total}));
    let last = ok_json(
        p.call(request(
            "POST",
            "parts",
            Some(format!("bytes {half}-{}/{total}", total - 1)),
            chunked(&big[half..], 64 << 10),
        ))
        .await,
    )
    .await;
    let promoted: StoredFile = serde_json::from_value(last).unwrap();
    assert_eq!(disk.read(ws, promoted.id).await.unwrap().bytes, big);
    assert!(staged(&tenant).is_empty());
    // A first part that fails leaves no staged file behind.
    expect_error(
        p.call(request(
            "POST",
            "failed",
            Some(format!("bytes 0-{}/{total}", half - 1)),
            chunked(&big[..half - 1], 64 << 10),
        ))
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION",
    )
    .await;
    assert!(staged(&tenant).is_empty());
    // Given up: its staged file goes, and the key holds nothing.
    ok_json(
        p.call(request(
            "POST",
            "gone",
            Some(format!("bytes 0-{}/{total}", half - 1)),
            chunked(&big[..half], 64 << 10),
        ))
        .await,
    )
    .await;
    assert_eq!(staged(&tenant).len(), 1);
    let given_up = ok_json(p.call(request("DELETE", "gone", None, Body::empty())).await).await;
    assert_eq!(given_up, json!({"discarded": true}));
    assert!(staged(&tenant).is_empty());
    let again = ok_json(p.call(request("DELETE", "gone", None, Body::empty())).await).await;
    assert_eq!(again, json!({"discarded": false}));
}

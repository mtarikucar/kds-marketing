//! The signed retrieval route as a client meets it: a file is served as a stream, a file that
//! fails its check is never served whole (an error to a real HTTP client, a `404` when it fits in
//! its first chunk), a few files are served at a time (per file, per workspace and use, and
//! process-wide), and a client that stops reading does not keep its turn.
use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use futures_util::StreamExt;
use jt_app::ports::{connectors::MediaUpload, files::FileStore};
use jt_files::{DiskFiles, READ_CHUNK, ReadLimits};
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use jt_testkit::fakes::files::Chunks;
use jt_testkit::fakes::{FIXED_NOW, FixedClock};
use time::Duration;
use tower::ServiceExt;

const KEY: [u8; 32] = [42; 32];

fn root() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("serve-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&p).unwrap();
    p
}

fn disk(p: &std::path::Path) -> Arc<DiskFiles> {
    Arc::new(
        DiskFiles::new(
            p,
            "https://files.example.com".parse().unwrap(),
            KEY,
            Arc::new(FixedClock(FIXED_NOW)),
        )
        .unwrap(),
    )
}

/// A pulled file of a mebibyte and a bit (17 chunks), stored by `d` in `ws`.
async fn large(d: &DiskFiles, ws: WorkspaceId) -> (FileId, Vec<u8>) {
    let bytes: Vec<u8> = (0..(1024 * 1024 + 5)).map(|i| (i % 251) as u8).collect();
    let id = FileId::new_v7();
    let mut source = Chunks(bytes.chunks(256 * 1024).map(<[u8]>::to_vec).collect());
    d.put_stream(
        ws,
        id,
        "application/octet-stream",
        "pulled.bin",
        &mut source,
    )
    .await
    .unwrap();
    (id, bytes)
}

/// The path and query of file `id`'s address, signed for ten minutes.
async fn signed(d: &DiskFiles, ws: WorkspaceId, id: FileId) -> String {
    let url = d
        .provider_url(ws, id, FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

/// Flips a byte of the stored file of `id`, `from_end` bytes before its end: its length stays.
fn tamper(p: &std::path::Path, ws: WorkspaceId, id: FileId, from_end: usize) {
    let path = p.join(ws.to_string()).join(id.to_string());
    let mut stored = std::fs::read(&path).unwrap();
    let at = stored.len() - from_end;
    stored[at] ^= 0xff;
    std::fs::write(&path, &stored).unwrap();
}

/// The body's bytes until it ends or fails, and whether it failed.
async fn drain(body: Body) -> (Vec<u8>, bool) {
    let mut stream = body.into_data_stream();
    let mut got = Vec::new();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(chunk) => got.extend_from_slice(&chunk),
            Err(_) => return (got, true),
        }
    }
    (got, false)
}

#[tokio::test]
async fn a_tampered_file_is_an_error_to_a_real_client() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let (id, bytes) = large(&d, ws).await;
    let path = signed(&d, ws, id).await;
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let egress = jt_outbound::Egress::new(&[]);
    egress.allow_tenant_host(ws, &format!("127.0.0.1:{}", addr.port()));
    let url: jt_outbound::Url = format!("http://{addr}{path}").parse().unwrap();
    let fetch = || async {
        let mut response = egress
            .prepare(jt_outbound::Method::GET, url.clone())
            .send(jt_outbound::EgressScope::Tenant(ws))
            .await
            .unwrap();
        let status = response.status().as_u16();
        let length = response.content_length();
        let mut got = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => got.extend_from_slice(&chunk),
                Ok(None) => return (status, length, got, false),
                Err(_) => return (status, length, got, true),
            }
        }
    };
    // Whole, over a real connection.
    let (status, length, got, failed) = fetch().await;
    assert_eq!(
        (status, length, failed),
        (200, Some(bytes.len() as u64), false)
    );
    assert_eq!(got, bytes);
    // Changed on disk: the client is told its length, gets less, and sees an error, never a
    // clean end.
    tamper(&p, ws, id, 200_000);
    let (status, length, got, failed) = fetch().await;
    assert_eq!((status, length), (200, Some(bytes.len() as u64)));
    assert!(failed, "a short body must read as an error");
    assert!(got.len() < bytes.len(), "{}", got.len());
    server.abort();
    std::fs::remove_dir_all(p).unwrap();
}

#[tokio::test]
async fn a_tampered_file_that_fits_its_first_chunk_is_not_found() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    // A screenshot, well under a chunk.
    let shot = FileId::new_v7();
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(std::iter::repeat_n(7u8, READ_CHUNK / 2));
    d.put(
        ws,
        shot,
        MediaUpload {
            bytes: png.clone(),
            mime: "image/png".into(),
            filename: "shot.png".into(),
        },
    )
    .await
    .unwrap();
    let path = signed(&d, ws, shot).await;
    let response = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(drain(response.into_body()).await, (png, false));
    tamper(&p, ws, shot, 10);
    let response = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // An empty file whose header's hash is not its bytes': not found either.
    let empty = FileId::new_v7();
    d.put_stream(
        ws,
        empty,
        "application/octet-stream",
        "empty.bin",
        &mut Chunks(Default::default()),
    )
    .await
    .unwrap();
    let path = signed(&d, ws, empty).await;
    let response = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-length"], "0");
    let stored = p.join(ws.to_string()).join(empty.to_string());
    let mut raw = std::fs::read(&stored).unwrap();
    let field = b"\"sha256\":\"";
    let at = raw.windows(field.len()).position(|w| w == field).unwrap() + field.len();
    raw[at] = if raw[at] == b'0' { b'1' } else { b'0' };
    std::fs::write(&stored, &raw).unwrap();
    let response = app.oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(p).unwrap();
}

#[tokio::test]
async fn a_few_files_are_served_at_a_time_and_a_stalled_reader_lets_go() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let (id, bytes) = large(&d, ws).await;
    let path = signed(&d, ws, id).await;
    let limits = ReadLimits {
        global: 1,
        previews_global: 1,
        per_workspace: 1,
        previews_per_workspace: 1,
        per_file: 1,
        turn_wait: StdDuration::from_millis(200),
        idle: StdDuration::from_millis(400),
        deadline: StdDuration::from_secs(60),
    };
    let app = jt_files::router_with_limits(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY, limits);
    // One response holds the only turn while its client takes nothing.
    let stalled = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(stalled.status(), StatusCode::OK);
    // Another waits for a turn, then is told to come back.
    let started = Instant::now();
    let busy = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(busy.headers()["retry-after"], "5");
    assert!(started.elapsed() >= StdDuration::from_millis(200));
    // Past the idle time the stalled response is cut off: its turn is free again, and its client,
    // reading at last, gets what was read before and then an error.
    tokio::time::sleep(StdDuration::from_millis(700)).await;
    let started = Instant::now();
    let next = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(next.status(), StatusCode::OK);
    assert!(started.elapsed() < StdDuration::from_millis(150));
    let (got, failed) = drain(stalled.into_body()).await;
    assert!(failed && got.len() < bytes.len(), "{}", got.len());
    // Read whole, a response gives its turn back at its end.
    assert_eq!(drain(next.into_body()).await, (bytes.clone(), false));
    // Dropped unread (its client went away), it gives its turn back at once.
    let dropped = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(dropped.status(), StatusCode::OK);
    drop(dropped);
    let started = Instant::now();
    let after = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(after.status(), StatusCode::OK);
    assert!(started.elapsed() < StdDuration::from_millis(150));
    drop(after);

    // However steadily it is read, a response ends at its deadline.
    let limits = ReadLimits {
        global: 4,
        previews_global: 4,
        per_workspace: 4,
        previews_per_workspace: 4,
        per_file: 4,
        turn_wait: StdDuration::from_millis(200),
        idle: StdDuration::from_secs(10),
        deadline: StdDuration::from_millis(300),
    };
    let app = jt_files::router_with_limits(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY, limits);
    let slow = app.oneshot(get(&path)).await.unwrap();
    let mut stream = slow.into_body().into_data_stream();
    assert!(stream.next().await.unwrap().is_ok());
    tokio::time::sleep(StdDuration::from_millis(400)).await;
    let mut failed = false;
    while let Some(chunk) = stream.next().await {
        if chunk.is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed);
    std::fs::remove_dir_all(p).unwrap();
}

#[test]
fn the_route_limits_are_named() {
    assert_eq!(jt_files::READS_PER_WORKSPACE, 8);
    assert_eq!(jt_files::PREVIEWS_PER_WORKSPACE, 12);
    assert_eq!(jt_files::PREVIEW_MAX_AGE, 3600);
    assert_eq!(jt_files::PREVIEW_PURPOSE, "preview");
    assert_eq!(jt_files::READS_PER_FILE, 3);
    assert_eq!(jt_files::MAX_CONCURRENT_READS, 96);
    assert_eq!(jt_files::MAX_CONCURRENT_PREVIEWS, 96);
    assert_eq!(jt_files::READ_TURN_WAIT, StdDuration::from_secs(10));
    assert_eq!(jt_files::READ_IDLE, StdDuration::from_secs(30));
    assert_eq!(jt_files::READ_DEADLINE, StdDuration::from_secs(30 * 60));
    assert_eq!(
        ReadLimits::default(),
        ReadLimits {
            global: jt_files::MAX_CONCURRENT_READS,
            previews_global: jt_files::MAX_CONCURRENT_PREVIEWS,
            per_workspace: jt_files::READS_PER_WORKSPACE,
            previews_per_workspace: jt_files::PREVIEWS_PER_WORKSPACE,
            per_file: jt_files::READS_PER_FILE,
            turn_wait: jt_files::READ_TURN_WAIT,
            idle: jt_files::READ_IDLE,
            deadline: jt_files::READ_DEADLINE,
        }
    );
}

/// Limits for the pool tests: a turn waited for 200 ms, nothing cut off while they run.
fn pools(global: usize, per_workspace: usize, per_file: usize) -> ReadLimits {
    ReadLimits {
        global,
        previews_global: global,
        per_workspace,
        previews_per_workspace: per_workspace,
        per_file,
        turn_wait: StdDuration::from_millis(200),
        idle: StdDuration::from_secs(30),
        deadline: StdDuration::from_secs(60),
    }
}

/// The path and query of file `id`'s device address (a `push_file` download, a `file_url`),
/// signed for ten minutes.
async fn device_signed(d: &DiskFiles, ws: WorkspaceId, id: FileId) -> String {
    let url = d
        .device_url(ws, id, FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

#[tokio::test]
async fn one_workspaces_full_pool_does_not_hold_up_another() {
    let p = root();
    let d = disk(&p);
    let (a, b) = (WorkspaceId::new_v7(), WorkspaceId::new_v7());
    let ((a1, _), (a2, _), (b1, _)) = (large(&d, a).await, large(&d, a).await, large(&d, b).await);
    let app = jt_files::router_with_limits(
        d.clone(),
        Arc::new(FixedClock(FIXED_NOW)),
        KEY,
        pools(8, 1, 4),
    );
    // A's one turn is taken by a reader that takes nothing.
    let held = app
        .clone()
        .oneshot(get(&signed(&d, a, a1).await))
        .await
        .unwrap();
    assert_eq!(held.status(), StatusCode::OK);
    // A's next read, of another file, waits for it and is told to come back.
    let busy = app
        .clone()
        .oneshot(get(&signed(&d, a, a2).await))
        .await
        .unwrap();
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    // B is served at once.
    let started = Instant::now();
    let other = app
        .clone()
        .oneshot(get(&signed(&d, b, b1).await))
        .await
        .unwrap();
    assert_eq!(other.status(), StatusCode::OK);
    assert!(started.elapsed() < StdDuration::from_millis(150));
    drop((held, other));
    std::fs::remove_dir_all(p).unwrap();
}

#[tokio::test]
async fn one_file_takes_at_most_its_cap() {
    let p = root();
    let d = disk(&p);
    let ws = WorkspaceId::new_v7();
    let ((leaked, _), (other, _)) = (large(&d, ws).await, large(&d, ws).await);
    let app = jt_files::router_with_limits(
        d.clone(),
        Arc::new(FixedClock(FIXED_NOW)),
        KEY,
        pools(8, 4, 2),
    );
    // A leaked address read by many at once: its file's turns run out, the workspace's do not.
    let path = signed(&d, ws, leaked).await;
    let first = app.clone().oneshot(get(&path)).await.unwrap();
    let second = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(
        (first.status(), second.status()),
        (StatusCode::OK, StatusCode::OK)
    );
    let third = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(third.status(), StatusCode::SERVICE_UNAVAILABLE);
    let started = Instant::now();
    let another = app
        .clone()
        .oneshot(get(&signed(&d, ws, other).await))
        .await
        .unwrap();
    assert_eq!(another.status(), StatusCode::OK);
    assert!(started.elapsed() < StdDuration::from_millis(150));
    drop((first, second, another));
    std::fs::remove_dir_all(p).unwrap();
}

#[tokio::test]
async fn the_ceiling_holds_across_workspaces() {
    let p = root();
    let d = disk(&p);
    let (a, b) = (WorkspaceId::new_v7(), WorkspaceId::new_v7());
    let ((a1, _), (b1, _)) = (large(&d, a).await, large(&d, b).await);
    let app = jt_files::router_with_limits(
        d.clone(),
        Arc::new(FixedClock(FIXED_NOW)),
        KEY,
        pools(1, 8, 4),
    );
    let held = app
        .clone()
        .oneshot(get(&signed(&d, a, a1).await))
        .await
        .unwrap();
    assert_eq!(held.status(), StatusCode::OK);
    let busy = app
        .clone()
        .oneshot(get(&signed(&d, b, b1).await))
        .await
        .unwrap();
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    drop(held);
    let after = app
        .clone()
        .oneshot(get(&signed(&d, b, b1).await))
        .await
        .unwrap();
    assert_eq!(after.status(), StatusCode::OK);
    drop(after);
    std::fs::remove_dir_all(p).unwrap();
}

#[tokio::test]
async fn device_downloads_never_hold_up_provider_fetches() {
    let p = root();
    let d = disk(&p);
    let ws = WorkspaceId::new_v7();
    let ((pushed, bytes), (media, _), (more, _)) = (
        large(&d, ws).await,
        large(&d, ws).await,
        large(&d, ws).await,
    );
    let app = jt_files::router_with_limits(
        d.clone(),
        Arc::new(FixedClock(FIXED_NOW)),
        KEY,
        pools(8, 1, 4),
    );
    // A device address says so, and is signed for it.
    let device = device_signed(&d, ws, pushed).await;
    assert!(device.contains("purpose=device"), "{device}");
    // A phone's download holds the workspace's device turn.
    let download = app.clone().oneshot(get(&device)).await.unwrap();
    assert_eq!(download.status(), StatusCode::OK);
    // Another device read waits; a provider's fetch of the workspace's media does not.
    let busy = app
        .clone()
        .oneshot(get(&device_signed(&d, ws, more).await))
        .await
        .unwrap();
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    let started = Instant::now();
    let fetch = app
        .clone()
        .oneshot(get(&signed(&d, ws, media).await))
        .await
        .unwrap();
    assert_eq!(fetch.status(), StatusCode::OK);
    assert!(started.elapsed() < StdDuration::from_millis(150));
    drop(fetch);
    assert_eq!(drain(download.into_body()).await, (bytes, false));
    // The purpose is signed: dropped, or changed, the address no longer verifies.
    let plain = device.replace("&purpose=device", "");
    let response = app.clone().oneshot(get(&plain)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let other = device.replace("purpose=device", "purpose=studio");
    let response = app.clone().oneshot(get(&other)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // And a provider's address does not verify as a device's.
    let provider = signed(&d, ws, media).await;
    let response = app
        .oneshot(get(&format!("{provider}&purpose=device")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(p).unwrap();
}

/// The path and query of file `id`'s download address (a mail attachment), signed for ten
/// minutes.
async fn attachment_signed(d: &DiskFiles, ws: WorkspaceId, id: FileId) -> String {
    let url = d
        .attachment_url(ws, id, FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

#[tokio::test]
async fn attachment_purpose_forces_download_headers() {
    let p = root();
    let d = disk(&p);
    let ws = WorkspaceId::new_v7();
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    // A page a customer mailed: kept as any bytes, served as a download that cannot run.
    let page = b"<html><script>alert(1)</script></html>".to_vec();
    let html = FileId::new_v7();
    d.put(
        ws,
        html,
        MediaUpload {
            bytes: page.clone(),
            mime: "application/octet-stream".into(),
            filename: "fiyat teklifi \"son\"; ğ.html".into(),
        },
    )
    .await
    .unwrap();
    let path = attachment_signed(&d, ws, html).await;
    assert!(path.contains("purpose=attachment"), "{path}");
    let response = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers().clone();
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename*=UTF-8''fiyat%20teklifi%20%22son%22%3B%20%C4%9F.html"
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(
        headers["content-security-policy"],
        "sandbox; frame-ancestors 'none'"
    );
    assert_eq!(
        jt_files::ATTACHMENT_POLICY,
        "sandbox; frame-ancestors 'none'"
    );
    assert_eq!(headers["cache-control"], "private, no-store");
    assert_eq!(headers["content-length"], page.len().to_string());
    assert_eq!(drain(response.into_body()).await, (page, false));

    // A stored image is a download too, whatever type it was stored with; its provider address
    // still serves it as itself, with no disposition.
    let shot = FileId::new_v7();
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend([7u8; 64]);
    d.put(
        ws,
        shot,
        MediaUpload {
            bytes: png.clone(),
            mime: "image/png".into(),
            filename: "shot.png".into(),
        },
    )
    .await
    .unwrap();
    let response = app
        .clone()
        .oneshot(get(&attachment_signed(&d, ws, shot).await))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-type"],
        "application/octet-stream"
    );
    assert_eq!(
        response.headers()["content-disposition"],
        "attachment; filename*=UTF-8''shot.png"
    );
    assert_eq!(drain(response.into_body()).await, (png, false));
    let response = app.oneshot(get(&signed(&d, ws, shot).await)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "image/png");
    assert!(response.headers().get("content-disposition").is_none());
    assert!(response.headers().get("content-security-policy").is_none());
    std::fs::remove_dir_all(p).unwrap();
}

#[tokio::test]
async fn attachment_address_does_not_verify_as_device() {
    let p = root();
    let d = disk(&p);
    let ws = WorkspaceId::new_v7();
    let (id, bytes) = large(&d, ws).await;
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    let download = attachment_signed(&d, ws, id).await;
    let response = app.clone().oneshot(get(&download)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(drain(response.into_body()).await, (bytes, false));
    // The purpose is signed: as a device's, a provider's or another purpose, the download
    // address does not verify.
    for path in [
        download.replace("purpose=attachment", "purpose=device"),
        download.replace("&purpose=attachment", ""),
        download.replace("purpose=attachment", "purpose=attachments"),
    ] {
        let response = app.clone().oneshot(get(&path)).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    // Nor does a device's or a provider's address verify as a download.
    let device = device_signed(&d, ws, id).await;
    let response = app
        .clone()
        .oneshot(get(&device.replace("purpose=device", "purpose=attachment")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let provider = signed(&d, ws, id).await;
    let response = app
        .clone()
        .oneshot(get(&format!("{provider}&purpose=attachment")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // Another workspace's download address of the same id is not this one's.
    let other = WorkspaceId::new_v7();
    let response = app
        .oneshot(get(&download.replace(&ws.to_string(), &other.to_string())))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(p).unwrap();
}

/// The path and query of file `id`'s preview address (a person's look in the panel), signed for
/// `life`.
async fn preview_signed(d: &DiskFiles, ws: WorkspaceId, id: FileId, life: Duration) -> String {
    let url = d.preview_url(ws, id, FIXED_NOW + life).await.unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

/// `GET path` with these headers.
fn get_with(path: &str, headers: &[(&str, &str)]) -> Request<Body> {
    let mut req = Request::get(path);
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    req.body(Body::empty()).unwrap()
}

/// What a `Range` header asks of a preview (RFC 9110 §14.2): one range, several, or (for what the
/// route does not read) the whole file.
#[test]
fn a_range_header_is_read_as_one_range_several_or_the_whole_file() {
    use jt_app::ports::files::ByteRange;
    use jt_files::{RangeAsk, range_ask};
    let one = |start, end| RangeAsk::One(ByteRange::From { start, end });
    let last = |len| RangeAsk::One(ByteRange::Last { len });
    for (value, ask) in [
        ("bytes=0-99", one(0, Some(99))),
        ("bytes=100-", one(100, None)),
        ("bytes=-500", last(500)),
        ("bytes=-0", last(0)),
        ("bytes=7-7", one(7, Some(7))),
        // The unit in any case, spaces around the range, empty list elements.
        ("Bytes= 0-1 ", one(0, Some(1))),
        ("bytes=0-1,", one(0, Some(1))),
        // Past the end is still one range: the file's size decides (416).
        ("bytes=99999999-", one(99_999_999, None)),
        ("bytes=0-1,5-6", RangeAsk::Several),
        ("bytes=0-1, -3", RangeAsk::Several),
        // What the route does not read: the whole file.
        ("bytes=5-2", RangeAsk::Whole),
        ("bytes=-", RangeAsk::Whole),
        ("bytes=a-b", RangeAsk::Whole),
        ("bytes=1-2-3", RangeAsk::Whole),
        ("bytes= 1 - 2", RangeAsk::Whole),
        ("bytes=+1-2", RangeAsk::Whole),
        ("bytes=", RangeAsk::Whole),
        ("bytes=0-1,x", RangeAsk::Whole),
        ("bytes=99999999999999999999-", RangeAsk::Whole),
        ("items=0-1", RangeAsk::Whole),
        ("0-1", RangeAsk::Whole),
        ("", RangeAsk::Whole),
    ] {
        assert_eq!(range_ask(Some(value)), ask, "{value:?}");
    }
    assert_eq!(range_ask(None), RangeAsk::Whole);
}

/// A person's preview is served by byte range (design 2026-11-29 §5.6): one range answers `206`
/// with its part and `Content-Range`, the whole file `200`; every answer says `Accept-Ranges` and
/// may be kept for the address's remaining life.
#[tokio::test]
async fn a_preview_answers_one_range_with_its_part() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let (id, bytes) = large(&d, ws).await;
    let total = bytes.len();
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    let path = preview_signed(&d, ws, id, Duration::minutes(10)).await;
    assert!(path.contains("purpose=preview"), "{path}");
    // Whole, without a range: checked as before, with the preview's headers.
    let response = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers().clone();
    assert_eq!(headers["accept-ranges"], "bytes");
    assert_eq!(headers["cache-control"], "private, max-age=600");
    assert_eq!(headers["content-length"], total.to_string());
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(headers.get("content-range").is_none());
    assert_eq!(drain(response.into_body()).await, (bytes.clone(), false));
    // Each form of one range, within a chunk, across chunks, and held to the file's end.
    let chunk = READ_CHUNK;
    for (range, start, end) in [
        ("bytes=0-99".to_owned(), 0, 99),
        ("bytes=0-0".to_owned(), 0, 0),
        (
            format!("bytes={}-{}", chunk - 10, chunk + 10),
            chunk - 10,
            chunk + 10,
        ),
        (
            format!("bytes={}-", total - 3 * chunk - 7),
            total - 3 * chunk - 7,
            total - 1,
        ),
        ("bytes=1000-".to_owned(), 1000, total - 1),
        ("bytes=-10".to_owned(), total - 10, total - 1),
        (format!("bytes=-{}", total + 50), 0, total - 1),
        (
            format!("bytes={}-{}", total - 5, total + 100),
            total - 5,
            total - 1,
        ),
    ] {
        let response = app
            .clone()
            .oneshot(get_with(&path, &[("range", &range)]))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT, "{range}");
        let headers = response.headers().clone();
        assert_eq!(
            headers["content-range"],
            format!("bytes {start}-{end}/{total}").as_str(),
            "{range}"
        );
        assert_eq!(headers["content-length"], (end - start + 1).to_string());
        assert_eq!(headers["accept-ranges"], "bytes");
        assert_eq!(headers["cache-control"], "private, max-age=600");
        assert_eq!(headers["content-type"], "application/octet-stream");
        assert_eq!(
            drain(response.into_body()).await,
            (bytes[start..=end].to_vec(), false),
            "{range}"
        );
    }
    std::fs::remove_dir_all(p).unwrap();
}

/// A range that names no byte of the file is `416` with the file's length; several ranges, a
/// range the route does not read, or one under `If-Range`, get the whole file.
#[tokio::test]
async fn a_preview_refuses_a_range_past_the_end_and_ignores_several() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let (id, bytes) = large(&d, ws).await;
    let total = bytes.len();
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    let path = preview_signed(&d, ws, id, Duration::minutes(10)).await;
    for range in [
        format!("bytes={total}-"),
        format!("bytes={}-{}", total + 1, total + 10),
        "bytes=-0".to_owned(),
    ] {
        let response = app
            .clone()
            .oneshot(get_with(&path, &[("range", &range)]))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::RANGE_NOT_SATISFIABLE,
            "{range}"
        );
        let headers = response.headers().clone();
        assert_eq!(
            headers["content-range"],
            format!("bytes */{total}").as_str()
        );
        assert_eq!(headers["accept-ranges"], "bytes");
        assert_eq!(headers["cache-control"], "private, no-store");
        assert_eq!(drain(response.into_body()).await, (Vec::new(), false));
    }
    for headers in [
        vec![("range", "bytes=0-1,5-6")],
        vec![("range", "bytes=0-99, 200-299")],
        vec![("range", "bytes=5-2")],
        vec![("range", "items=0-1")],
        vec![("range", "bytes=x-")],
        vec![("range", "bytes=0-99"), ("if-range", "\"anything\"")],
    ] {
        let response = app
            .clone()
            .oneshot(get_with(&path, &headers))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{headers:?}");
        assert_eq!(response.headers()["accept-ranges"], "bytes");
        assert_eq!(response.headers()["content-length"], total.to_string());
        assert_eq!(drain(response.into_body()).await, (bytes.clone(), false));
    }
    // An empty file has no byte to name: any range is 416.
    let empty = FileId::new_v7();
    d.put_stream(
        ws,
        empty,
        "application/octet-stream",
        "empty.bin",
        &mut Chunks(Default::default()),
    )
    .await
    .unwrap();
    let path = preview_signed(&d, ws, empty, Duration::minutes(10)).await;
    let response = app
        .clone()
        .oneshot(get_with(&path, &[("range", "bytes=0-")]))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(response.headers()["content-range"], "bytes */0");
    std::fs::remove_dir_all(p).unwrap();
}

/// A preview may be kept for what is left of its address's life, never more than an hour; an
/// address that expired, or is signed for another purpose, is not one.
#[tokio::test]
async fn a_preview_is_kept_within_its_address_life_and_signed_for_its_purpose() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let (id, _) = large(&d, ws).await;
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    for (life, cache) in [
        (Duration::seconds(30), "private, max-age=30"),
        (Duration::minutes(60), "private, max-age=3600"),
        (Duration::hours(2), "private, max-age=3600"),
    ] {
        let path = preview_signed(&d, ws, id, life).await;
        for headers in [vec![], vec![("range", "bytes=0-9")]] {
            let response = app
                .clone()
                .oneshot(get_with(&path, &headers))
                .await
                .unwrap();
            assert!(response.status().is_success());
            assert_eq!(response.headers()["cache-control"], cache, "{life}");
        }
    }
    // Read later, the same address may be kept for less.
    let path = preview_signed(&d, ws, id, Duration::minutes(10)).await;
    let later = jt_files::router(
        d.clone(),
        Arc::new(FixedClock(FIXED_NOW + Duration::minutes(8))),
        KEY,
    );
    let response = later.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(response.headers()["cache-control"], "private, max-age=120");
    // Expired, it is not found.
    let expired = jt_files::router(
        d.clone(),
        Arc::new(FixedClock(FIXED_NOW + Duration::minutes(11))),
        KEY,
    );
    let response = expired.oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // The purpose is signed: a preview address is no device's, provider's or attachment's, and
    // theirs are no preview's; a changed signature verifies as nothing.
    let device = device_signed(&d, ws, id).await;
    let provider = signed(&d, ws, id).await;
    for path in [
        path.replace("purpose=preview", "purpose=device"),
        path.replace("purpose=preview", "purpose=attachment"),
        path.replace("&purpose=preview", ""),
        path.replace("purpose=preview", "purpose=previews"),
        device.replace("purpose=device", "purpose=preview"),
        format!("{provider}&purpose=preview"),
        path.replace("signature=", "signature=00"),
    ] {
        let response = app
            .clone()
            .oneshot(get_with(&path, &[("range", "bytes=0-9")]))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    // Another workspace's preview address of the same id is not this one's.
    let other = WorkspaceId::new_v7();
    let response = app
        .oneshot(get(&path.replace(&ws.to_string(), &other.to_string())))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(p).unwrap();
}

/// Providers, devices and attachments keep whole, checked answers, exactly as before: a `Range`
/// is ignored, nothing says `Accept-Ranges`, nothing is kept.
#[tokio::test]
async fn providers_devices_and_attachments_ignore_ranges() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let (id, bytes) = large(&d, ws).await;
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    for path in [
        signed(&d, ws, id).await,
        device_signed(&d, ws, id).await,
        attachment_signed(&d, ws, id).await,
    ] {
        for range in ["bytes=0-99", "bytes=0-1,5-6", "bytes=999999999-"] {
            let response = app
                .clone()
                .oneshot(get_with(&path, &[("range", range)]))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{path} {range}");
            let headers = response.headers().clone();
            assert!(headers.get("accept-ranges").is_none());
            assert!(headers.get("content-range").is_none());
            assert_eq!(headers["cache-control"], "private, no-store");
            assert_eq!(headers["content-length"], bytes.len().to_string());
            assert_eq!(drain(response.into_body()).await, (bytes.clone(), false));
        }
    }
    // A provider's whole file is still checked: changed on disk, it is cut off short.
    tamper(&p, ws, id, 200_000);
    let response = app
        .clone()
        .oneshot(get_with(
            &signed(&d, ws, id).await,
            &[("range", "bytes=0-99")],
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let (got, failed) = drain(response.into_body()).await;
    assert!(failed && got.len() < bytes.len(), "{}", got.len());
    // A preview's part is read unchecked (a part has no hash): the part before the change is
    // served as it is stored.
    let path = preview_signed(&d, ws, id, Duration::minutes(10)).await;
    let response = app
        .oneshot(get_with(&path, &[("range", "bytes=0-99")]))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        drain(response.into_body()).await,
        (bytes[..100].to_vec(), false)
    );
    std::fs::remove_dir_all(p).unwrap();
}

/// Previews take turns from a pool of their own: a full preview pool never delays a provider's
/// fetch or a device's download.
#[tokio::test]
async fn previews_have_their_own_pool() {
    let p = root();
    let d = disk(&p);
    let ws = WorkspaceId::new_v7();
    let mut files = Vec::new();
    for _ in 0..5 {
        files.push(large(&d, ws).await.0);
    }
    let limits = ReadLimits {
        previews_per_workspace: 2,
        ..pools(16, 1, 4)
    };
    let app = jt_files::router_with_limits(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY, limits);
    // Two previews (one by range) hold the preview pool while their clients take nothing.
    let first = app
        .clone()
        .oneshot(get_with(
            &preview_signed(&d, ws, files[0], Duration::minutes(10)).await,
            &[("range", "bytes=0-")],
        ))
        .await
        .unwrap();
    let second = app
        .clone()
        .oneshot(get(&preview_signed(
            &d,
            ws,
            files[1],
            Duration::minutes(10),
        )
        .await))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(second.status(), StatusCode::OK);
    // A third waits, then is told to come back.
    let third = preview_signed(&d, ws, files[2], Duration::minutes(10)).await;
    let busy = app
        .clone()
        .oneshot(get_with(&third, &[("range", "bytes=0-9")]))
        .await
        .unwrap();
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    // A provider's fetch and a device's download of the workspace are served at once.
    let started = Instant::now();
    let fetch = app
        .clone()
        .oneshot(get(&signed(&d, ws, files[3]).await))
        .await
        .unwrap();
    let download = app
        .clone()
        .oneshot(get(&device_signed(&d, ws, files[4]).await))
        .await
        .unwrap();
    assert_eq!(
        (fetch.status(), download.status()),
        (StatusCode::OK, StatusCode::OK)
    );
    assert!(started.elapsed() < StdDuration::from_millis(150));
    // While the provider's and the device's one turns are held, a preview gets its own as soon
    // as one is free.
    drop(first);
    let started = Instant::now();
    let again = app
        .clone()
        .oneshot(get_with(&third, &[("range", "bytes=0-9")]))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::PARTIAL_CONTENT);
    assert!(started.elapsed() < StdDuration::from_millis(150));
    drop((second, fetch, download, again));
    std::fs::remove_dir_all(p).unwrap();
}

/// Previews never take a provider's turn, not even of the same file: a file's previews hold
/// turns of that file apart from its fetches, and every preview together a ceiling of their own.
#[tokio::test]
async fn previews_never_take_a_providers_turn_of_the_same_file() {
    let p = root();
    let d = disk(&p);
    let ws = WorkspaceId::new_v7();
    let (video, bytes) = large(&d, ws).await;
    // One read of a file at a time, one read in all: of each kind.
    let limits = ReadLimits {
        previews_global: 1,
        ..pools(1, 4, 1)
    };
    let app = jt_files::router_with_limits(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY, limits);
    let preview = preview_signed(&d, ws, video, Duration::minutes(10)).await;
    // A person previews the video, their client taking nothing for now.
    let watching = app
        .clone()
        .oneshot(get_with(&preview, &[("range", "bytes=0-")]))
        .await
        .unwrap();
    assert_eq!(watching.status(), StatusCode::PARTIAL_CONTENT);
    // A provider fetches the same video to publish it: served at once, whole.
    let started = Instant::now();
    let fetch = app
        .clone()
        .oneshot(get(&signed(&d, ws, video).await))
        .await
        .unwrap();
    assert_eq!(fetch.status(), StatusCode::OK);
    assert!(started.elapsed() < StdDuration::from_millis(150));
    // The other way round: while the provider holds its turns, the preview still gets its own.
    drop(watching);
    let again = app
        .clone()
        .oneshot(get_with(&preview, &[("range", "bytes=0-9")]))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::PARTIAL_CONTENT);
    // A second preview of it waits for the previews' turn, then is told to come back.
    let busy = app
        .clone()
        .oneshot(get_with(&preview, &[("range", "bytes=10-19")]))
        .await
        .unwrap();
    assert_eq!(busy.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(drain(fetch.into_body()).await, (bytes, false));
    drop(again);
    std::fs::remove_dir_all(p).unwrap();
}

/// The path and query of file `id`'s address for send `send`, served as `mime`, signed for
/// `life`.
async fn send_signed(
    d: &DiskFiles,
    ws: WorkspaceId,
    id: FileId,
    send: uuid::Uuid,
    mime: &str,
    life: Duration,
) -> String {
    let url = d
        .send_url(ws, id, FIXED_NOW + life, send, mime)
        .await
        .unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

#[tokio::test]
async fn a_sends_address_serves_its_one_file_as_its_checked_type_and_nothing_else() {
    let p = root();
    let d = disk(&p);
    let ws = WorkspaceId::new_v7();
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    let pdf = b"%PDF-1.7 INVENTED-OFFER".to_vec();
    let file = FileId::new_v7();
    d.put(
        ws,
        file,
        MediaUpload {
            bytes: pdf.clone(),
            mime: "application/pdf".into(),
            filename: "teklif ğ.pdf".into(),
        },
    )
    .await
    .unwrap();
    let send = uuid::Uuid::now_v7();
    let path = send_signed(&d, ws, file, send, "application/pdf", Duration::minutes(15)).await;
    assert!(
        path.contains("purpose=send") && path.contains(&send.to_string()),
        "{path}"
    );
    let response = app.clone().oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers().clone();
    assert_eq!(headers["content-type"], "application/pdf");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename*=UTF-8''teklif%20%C4%9F.pdf"
    );
    assert_eq!(headers["cache-control"], "private, no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(drain(response.into_body()).await, (pdf, false));
    // Another send, another type, another file, no send, another purpose: none verifies.
    let other = FileId::new_v7();
    d.put(
        ws,
        other,
        MediaUpload {
            bytes: b"%PDF-1.7 ANOTHER".to_vec(),
            mime: "application/pdf".into(),
            filename: "baska.pdf".into(),
        },
    )
    .await
    .unwrap();
    for wrong in [
        path.replace(&send.to_string(), &uuid::Uuid::now_v7().to_string()),
        path.replace("type=application%2Fpdf", "type=text%2Fhtml"),
        path.replace("type=application%2Fpdf", "type=image%2Fjpeg"),
        path.replace(&file.to_string(), &other.to_string()),
        path.replace(&format!("&send={send}"), ""),
        path.replace("purpose=send", "purpose=device"),
        path.replace("&purpose=send", ""),
    ] {
        let response = app.clone().oneshot(get(&wrong)).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{wrong}");
    }
    // A provider's address never takes a send's parameters.
    let provider = signed(&d, ws, file).await;
    let response = app
        .clone()
        .oneshot(get(&format!("{provider}&type=text%2Fhtml")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // Past its life it serves nothing; it is never signed for longer than half an hour, nor as a
    // type no file is sent as.
    let later = jt_files::router(
        d.clone(),
        Arc::new(FixedClock(FIXED_NOW + Duration::minutes(16))),
        KEY,
    );
    let response = later.oneshot(get(&path)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(
        d.send_url(
            ws,
            file,
            FIXED_NOW + Duration::minutes(31),
            send,
            "application/pdf"
        )
        .await
        .is_err()
    );
    assert!(
        d.send_url(
            ws,
            file,
            FIXED_NOW + Duration::minutes(5),
            send,
            "text/html"
        )
        .await
        .is_err()
    );
    std::fs::remove_dir_all(p).unwrap();
}

/// A picture of `w` by `h` in `format`, see-through at its top left corner when it can be.
fn picture(w: u32, h: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut drawn = image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([(x % 251) as u8, (y % 241) as u8, 90, 255])
    });
    if format == image::ImageFormat::Png {
        for (x, y) in (0..40).flat_map(|x| (0..40).map(move |y| (x, y))) {
            drawn.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    let drawn = image::DynamicImage::ImageRgba8(drawn);
    let drawn = match format {
        image::ImageFormat::Jpeg => image::DynamicImage::ImageRgb8(drawn.into_rgb8()),
        _ => drawn,
    };
    drawn.write_to(&mut out, format).unwrap();
    out.into_inner()
}

async fn stored(d: &DiskFiles, ws: WorkspaceId, bytes: Vec<u8>, mime: &str) -> FileId {
    let id = FileId::new_v7();
    let filename = "picture".to_owned();
    let mime = mime.to_owned();
    d.put(
        ws,
        id,
        MediaUpload {
            bytes,
            mime,
            filename,
        },
    )
    .await
    .unwrap();
    id
}

async fn small_signed(d: &DiskFiles, ws: WorkspaceId, id: FileId) -> String {
    let url = d
        .small_url(ws, id, FIXED_NOW + Duration::minutes(90))
        .await
        .unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

/// A list's tile is a small upright JPEG of the picture, made once, kept by the browser, and gone
/// with the file.
#[tokio::test]
async fn a_small_picture_is_made_once_and_goes_with_its_file() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    let whole = picture(1200, 1500, image::ImageFormat::Png);
    let id = stored(&d, ws, whole, "image/png").await;
    let path = small_signed(&d, ws, id).await;

    let mut answers = Vec::new();
    for _ in 0..2 {
        let answer = app.clone().oneshot(get(&path)).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(answer.headers()["content-type"], "image/jpeg");
        assert_eq!(answer.headers()["cache-control"], "private, max-age=3600");
        answers.push(drain(answer.into_body()).await.0);
    }
    assert_eq!(answers[0], answers[1]);
    let seen = image::load_from_memory(&answers[0]).unwrap().into_rgb8();
    assert_eq!(seen.dimensions(), (512, jt_files::SMALL_SIDE));
    assert!(seen.get_pixel(3, 3).0.iter().all(|c| *c > 240));

    // Nothing but the file and its small copy is left in the directory; the copy is no file.
    let names = || -> Vec<String> {
        let all = std::fs::read_dir(p.join(ws.to_string())).unwrap();
        let mut all: Vec<_> = all
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    };
    assert_eq!(names(), [id.to_string(), format!("{id}.small")]);
    d.delete(ws, id).await.unwrap();
    assert_eq!(names(), Vec::<String>::new());
    let answer = app.oneshot(get(&path)).await.unwrap();
    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
}

/// Its address reads the small picture alone, and what is no picture has none.
#[tokio::test]
async fn a_small_address_reads_nothing_else() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), KEY);
    let status = async |path: String| app.clone().oneshot(get(&path)).await.unwrap().status();
    let photo = stored(
        &d,
        ws,
        picture(300, 200, image::ImageFormat::Jpeg),
        "image/jpeg",
    )
    .await;
    let path = small_signed(&d, ws, photo).await;
    assert_eq!(status(path.clone()).await, StatusCode::OK);
    assert_eq!(
        status(path.replace("purpose=small", "purpose=preview")).await,
        StatusCode::NOT_FOUND
    );
    // A picture whose bytes do not read as one, and a file of another kind.
    let mut broken = picture(300, 200, image::ImageFormat::Png);
    broken.truncate(60);
    let broken = stored(&d, ws, broken, "image/png").await;
    assert_eq!(
        status(small_signed(&d, ws, broken).await).await,
        StatusCode::NOT_FOUND
    );
    let (other, _) = large(&d, ws).await;
    assert_eq!(
        status(small_signed(&d, ws, other).await).await,
        StatusCode::NOT_FOUND
    );
}

/// A phone keeps a photo as its sensor saw it and says how to turn it: the small copy is upright.
#[tokio::test]
async fn a_small_picture_is_upright() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let mut photo = picture(300, 200, image::ImageFormat::Jpeg);
    // EXIF with one entry, orientation 6: turn a quarter clockwise.
    let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    photo.splice(2..2, exif.iter().copied());
    let id = stored(&d, ws, photo, "image/jpeg").await;
    let seen = d.small_picture(ws, id).await.unwrap();
    let seen = image::load_from_memory(&seen).unwrap();
    assert_eq!((seen.width(), seen.height()), (200, 300));
}

/// A small copy a crash left without its file goes when the files nothing owns are looked for.
#[tokio::test]
async fn a_small_picture_without_its_file_is_cleaned_up() {
    use jt_app::ports::files::FileMaintenance;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let photo = picture(300, 200, image::ImageFormat::Jpeg);
    let kept = stored(&d, ws, photo, "image/jpeg").await;
    d.small_picture(ws, kept).await.unwrap();
    let dir = p.join(ws.to_string());
    let left = dir.join(format!("{}.small", FileId::new_v7()));
    std::fs::write(&left, b"left").unwrap();
    d.orphan_candidates(ws, FIXED_NOW).await.unwrap();
    assert!(!left.exists());
    assert!(dir.join(format!("{kept}.small")).exists());
}

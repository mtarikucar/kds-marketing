use jt_app::ports::{connectors::MediaUpload, files::FileStore};
use jt_files::DiskFiles;
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use jt_testkit::fakes::{FIXED_NOW, FixedClock};
use std::{path::PathBuf, sync::Arc};
use time::Duration;
fn root() -> PathBuf {
    let p = std::env::temp_dir().join(format!("t047-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&p).unwrap();
    p
}
fn disk(p: &std::path::Path) -> DiskFiles {
    DiskFiles::new(
        p,
        "https://files.example.com".parse().unwrap(),
        [42; 32],
        Arc::new(FixedClock(FIXED_NOW)),
    )
    .unwrap()
}
fn upload() -> MediaUpload {
    MediaUpload {
        bytes: b"\x89PNG\r\n\x1a\nexample-content".to_vec(),
        mime: "image/png".into(),
        filename: "asset.png".into(),
    }
}
#[tokio::test]
async fn x_bytes_reload_after_restart() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let id = FileId::new_v7();
    disk(&p).put(ws, id, upload()).await.unwrap();
    assert_eq!(disk(&p).read(ws, id).await.unwrap(), upload());
    assert!(disk(&p).read(WorkspaceId::new_v7(), id).await.is_err());
    std::fs::remove_dir_all(p).unwrap();
}
#[tokio::test]
async fn path_traversal_and_symlink_escape_rejected() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let id = FileId::new_v7();
    let d = disk(&p);
    let mut u = upload();
    u.filename = "../../escape".into();
    assert!(d.put(ws, id, u).await.is_err());
    let outside = root();
    std::os::unix::fs::symlink(&outside, p.join(ws.to_string())).unwrap();
    assert!(d.put(ws, id, upload()).await.is_err());
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
    std::fs::remove_dir_all(p).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}
#[tokio::test]
async fn interrupted_file_write_never_returns_corrupt_asset() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let id = FileId::new_v7();
    let d = disk(&p);
    d.put(ws, id, upload()).await.unwrap();
    std::fs::write(p.join(ws.to_string()).join(id.to_string()), b"interrupted").unwrap();
    assert!(disk(&p).read(ws, id).await.is_err());
    std::fs::remove_dir_all(p).unwrap();
}
#[tokio::test]
async fn provider_url_expires_at_24_hours_and_is_tenant_signed() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let id = FileId::new_v7();
    let d = disk(&p);
    d.put(ws, id, upload()).await.unwrap();
    let url = d
        .provider_url(ws, id, FIXED_NOW + Duration::hours(24))
        .await
        .unwrap();
    let q: std::collections::HashMap<_, _> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let expiry = q["expires"].parse().unwrap();
    assert_eq!(expiry, (FIXED_NOW + Duration::hours(24)).unix_timestamp());
    assert!(jt_files::verify(&[42; 32], ws, id, expiry, &q["signature"], FIXED_NOW).is_ok());
    assert!(
        jt_files::verify(
            &[42; 32],
            WorkspaceId::new_v7(),
            id,
            expiry,
            &q["signature"],
            FIXED_NOW
        )
        .is_err()
    );
    assert!(
        jt_files::verify(
            &[42; 32],
            ws,
            id,
            expiry,
            &q["signature"],
            FIXED_NOW + Duration::hours(24)
        )
        .is_err()
    );
    assert!(
        d.provider_url(ws, id, FIXED_NOW + Duration::hours(25))
            .await
            .is_err()
    );
    std::fs::remove_dir_all(p).unwrap();
}
#[tokio::test]
async fn a_pulled_file_is_kept_and_a_url_may_live_shorter_than_a_day() {
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    // A file a device bridge pulled off a phone: any bytes, none too, kept as uploaded.
    for (bytes, filename) in [
        (b"\x00\x01any bytes".to_vec(), "pulled.bin"),
        (Vec::new(), "empty.bin"),
    ] {
        let id = FileId::new_v7();
        let u = MediaUpload {
            bytes,
            mime: "application/octet-stream".into(),
            filename: filename.into(),
        };
        d.put(ws, id, u.clone()).await.unwrap();
        assert_eq!(disk(&p).read(ws, id).await.unwrap(), u);
    }
    // A ten-minute URL (a device bridge's `push_file`) reads the file until it expires.
    let id = FileId::new_v7();
    d.put(ws, id, upload()).await.unwrap();
    let url = d
        .provider_url(ws, id, FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap();
    assert_eq!(url.scheme(), "https");
    let q: std::collections::HashMap<_, _> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let expiry: i64 = q["expires"].parse().unwrap();
    assert_eq!(expiry, (FIXED_NOW + Duration::minutes(10)).unix_timestamp());
    let verify = |now| jt_files::verify(&[42; 32], ws, id, expiry, &q["signature"], now);
    assert!(verify(FIXED_NOW + Duration::minutes(9)).is_ok());
    assert!(verify(FIXED_NOW + Duration::minutes(10)).is_err());
    // A URL that would be over already is refused.
    assert!(d.provider_url(ws, id, FIXED_NOW).await.is_err());
    std::fs::remove_dir_all(p).unwrap();
}
#[tokio::test]
async fn a_streamed_file_is_hashed_as_it_comes_and_linked_whole() {
    use jt_testkit::fakes::files::Chunks;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    // A pulled file in three chunks reads back whole, with its size and hash.
    let id = FileId::new_v7();
    let mut source = Chunks(vec![b"ab".to_vec(), Vec::new(), b"cd\x00e".to_vec()].into());
    let f = d
        .put_stream(
            ws,
            id,
            "application/octet-stream",
            "pulled.bin",
            &mut source,
        )
        .await
        .unwrap();
    assert_eq!(f.size_bytes, 6);
    let back = disk(&p).read(ws, id).await.unwrap();
    assert_eq!(back.bytes, b"abcd\x00e");
    assert_eq!(f.sha256, hex_of(&back.bytes));
    // A PNG streams too; one that is not a PNG is refused and leaves no file behind.
    let shot = FileId::new_v7();
    let mut source = Chunks(vec![b"\x89PNG".to_vec(), b"\r\n\x1a\nscreen".to_vec()].into());
    d.put_stream(ws, shot, "image/png", "shot.png", &mut source)
        .await
        .unwrap();
    let fake = FileId::new_v7();
    let mut source = Chunks::of(b"not a png");
    assert!(
        d.put_stream(ws, fake, "image/png", "fake.png", &mut source)
            .await
            .is_err()
    );
    let names: Vec<String> = std::fs::read_dir(p.join(ws.to_string()))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!names.iter().any(|n| n.ends_with(".tmp")), "{names:?}");
    // A body that fails part way (the use case's idle timeout, a dropped connection) leaves no
    // file either, temporary or not.
    let cut = FileId::new_v7();
    let mut source = FailsAfterOne { sent: false };
    assert!(
        d.put_stream(ws, cut, "application/octet-stream", "cut.bin", &mut source)
            .await
            .is_err()
    );
    let names: Vec<String> = std::fs::read_dir(p.join(ws.to_string()))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    // A streamed file is new: its id is not taken again.
    let mut source = Chunks::of(b"again");
    let e = d
        .put_stream(
            ws,
            id,
            "application/octet-stream",
            "pulled.bin",
            &mut source,
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Conflict);
    // A URL for a file that is not there is NOT_FOUND; for one that is, it is signed from the
    // file's header alone.
    let e = d
        .provider_url(ws, FileId::new_v7(), FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::NotFound);
    assert!(
        d.provider_url(ws, id, FIXED_NOW + Duration::minutes(10))
            .await
            .is_ok()
    );
    std::fs::remove_dir_all(p).unwrap();
}
/// A part of a stored file is read alone (`FileStore::read_range`, spec 2026-11-03 D41): what
/// the file says of itself is read without holding it.
#[tokio::test]
async fn a_part_of_a_file_is_read_alone() {
    use jt_testkit::fakes::files::Chunks;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let bytes: Vec<u8> = (0..(512 * 1024 + 7)).map(|i| (i % 251) as u8).collect();
    let id = FileId::new_v7();
    let mut source = Chunks(bytes.chunks(64 * 1024).map(<[u8]>::to_vec).collect());
    d.put_stream(ws, id, "application/octet-stream", "part.bin", &mut source)
        .await
        .unwrap();
    assert_eq!(
        d.read_range(ws, id, 0, 16).await.unwrap(),
        bytes[..16].to_vec()
    );
    assert_eq!(
        d.read_range(ws, id, 300_000, 1000).await.unwrap(),
        bytes[300_000..301_000].to_vec()
    );
    // At its end, fewer; past it, none.
    let len = bytes.len() as u64;
    assert_eq!(
        d.read_range(ws, id, len - 3, 16).await.unwrap(),
        bytes[bytes.len() - 3..].to_vec()
    );
    assert!(d.read_range(ws, id, len + 10, 16).await.unwrap().is_empty());
    // A PNG stored whole reads the same way; a file that is not there is NOT_FOUND, another
    // workspace has none of it.
    let png = FileId::new_v7();
    d.put(ws, png, upload()).await.unwrap();
    assert_eq!(
        d.read_range(ws, png, 8, 7).await.unwrap(),
        b"example".to_vec()
    );
    let e = d.read_range(ws, FileId::new_v7(), 0, 8).await.unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::NotFound);
    let e = d
        .read_range(WorkspaceId::new_v7(), id, 0, 8)
        .await
        .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::NotFound);
    std::fs::remove_dir_all(p).unwrap();
}
#[tokio::test]
async fn a_large_file_is_served_a_chunk_at_a_time() {
    use futures_util::StreamExt;
    use jt_files::READ_CHUNK;
    use jt_testkit::fakes::files::Chunks;
    use tower::ServiceExt;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = Arc::new(disk(&p));
    // A pulled file of a mebibyte and a bit, uploaded in 256 KiB parts.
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

    // Read as a stream: never more than READ_CHUNK bytes at a time, the whole file in the end.
    let mut opened = d.read_stream(ws, id).await.unwrap();
    assert_eq!(opened.mime, "application/octet-stream");
    assert_eq!(opened.size_bytes, bytes.len() as u64);
    let (mut read, mut chunks) = (Vec::new(), 0);
    while let Some(chunk) = opened.bytes.next_chunk().await.unwrap() {
        assert!(chunk.len() <= READ_CHUNK, "{}", chunk.len());
        read.extend_from_slice(&chunk);
        chunks += 1;
    }
    assert!(chunks > bytes.len() / READ_CHUNK, "{chunks}");
    assert_eq!(read, bytes);
    // An empty file streams too: no chunk, its hash checked.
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
    let mut opened = d.read_stream(ws, empty).await.unwrap();
    assert_eq!(opened.size_bytes, 0);
    assert_eq!(opened.bytes.next_chunk().await.unwrap(), None);
    // A file that is not there is NOT_FOUND.
    let e = d.read_stream(ws, FileId::new_v7()).await.err().unwrap();
    assert_eq!(e.code, jt_app::error::ErrorCode::NotFound);
    // Whether a file is stored is read from its header: another workspace has none of it.
    assert!(d.exists(ws, id).await.unwrap());
    assert!(!d.exists(ws, FileId::new_v7()).await.unwrap());
    assert!(!d.exists(WorkspaceId::new_v7(), id).await.unwrap());

    // Served the same way: the body is a stream, not bytes held whole (it does not know its own
    // length, which the response announces), arriving in chunks of at most READ_CHUNK bytes.
    let url = d
        .provider_url(ws, id, FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap();
    let app = jt_files::router(d.clone(), Arc::new(FixedClock(FIXED_NOW)), [42; 32]);
    let get = || {
        axum::http::Request::get(format!("{}?{}", url.path(), url.query().unwrap()))
            .body(axum::body::Body::empty())
            .unwrap()
    };
    let response = app.clone().oneshot(get()).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let length = bytes.len().to_string();
    assert_eq!(response.headers()["content-length"], length.as_str());
    assert_eq!(
        response.headers()["content-type"],
        "application/octet-stream"
    );
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let body = response.into_body();
    assert_eq!(axum::body::HttpBody::size_hint(&body).exact(), None);
    let mut stream = body.into_data_stream();
    let (mut served, mut frames) = (Vec::new(), 0);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.unwrap();
        assert!(chunk.len() <= READ_CHUNK, "{}", chunk.len());
        served.extend_from_slice(&chunk);
        frames += 1;
    }
    assert!(frames > 1, "{frames}");
    assert_eq!(served, bytes);

    // A file whose bytes changed on disk is cut off before its last chunk: never served whole.
    let path = p.join(ws.to_string()).join(id.to_string());
    let mut stored = std::fs::read(&path).unwrap();
    let at = stored.len() - 200_000;
    stored[at] ^= 0xff;
    std::fs::write(&path, &stored).unwrap();
    let response = app.oneshot(get()).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let mut stream = response.into_body().into_data_stream();
    let (mut got, mut failed) = (0, false);
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(chunk) => got += chunk.len(),
            Err(_) => {
                failed = true;
                break;
            }
        }
    }
    assert!(failed);
    assert!(got < bytes.len(), "{got}");
    std::fs::remove_dir_all(p).unwrap();
}
/// A first chunk, then an error.
struct FailsAfterOne {
    sent: bool,
}
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for FailsAfterOne {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        if self.sent {
            return Err(jt_app::error::AppError::validation(
                "the body sent nothing for 30 seconds",
                serde_json::json!({ "field": "body" }),
            ));
        }
        self.sent = true;
        Ok(Some(b"first".to_vec()))
    }
}
fn hex_of(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[test]
fn file_config_requires_dir_and_public_base() {
    let p = root();
    assert!(
        DiskFiles::new(
            &p,
            "http://files.example.com".parse().unwrap(),
            [42; 32],
            Arc::new(FixedClock(FIXED_NOW))
        )
        .is_err()
    );
    assert!(
        DiskFiles::new(
            &p.join("missing"),
            "https://files.example.com".parse().unwrap(),
            [42; 32],
            Arc::new(FixedClock(FIXED_NOW))
        )
        .is_err()
    );
    std::fs::remove_dir_all(p).unwrap();
}

async fn media_server() -> (url::Url, tokio::task::JoinHandle<()>) {
    use axum::{Router, response::Redirect, routing::get};
    let app = Router::new()
        .route(
            "/asset",
            get(|| async { b"\x89PNG\r\n\x1a\nasset".as_slice() }),
        )
        .route(
            "/redirect",
            get(|| async { Redirect::temporary("http://169.254.169.254/private") }),
        )
        .route("/large", get(|| async { vec![0u8; 25_000_001] }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/").parse().unwrap(), task)
}
#[tokio::test]
async fn media_url_fetch_takes_any_public_address_and_names_what_it_refuses() {
    use jt_app::ports::files::MediaFetcher;
    let (base, task) = media_server().await;
    // No workspace declared the host: a public address needs none. (The loopback server stands
    // for a public one here: test builds let it through, `test-loopback`.)
    let fetch = jt_files::CheckedMediaFetcher(Arc::new(jt_outbound::Egress::new(&[])));
    let ws = WorkspaceId::new_v7();
    let asset = base.join("asset").unwrap();
    assert!(fetch.fetch(ws, &asset, "image/png", "x.png").await.is_ok());
    let mut credentials = asset.clone();
    credentials.set_username("someone").unwrap();
    for (url, mime, reason) in [
        (
            base.join("redirect").unwrap(),
            "image/png",
            "address_redirects",
        ),
        (
            base.join("nothing-here").unwrap(),
            "image/png",
            "address_gives_no_file",
        ),
        (base.join("large").unwrap(), "image/png", "file_too_large"),
        (asset, "image/jpeg", "file_does_not_match_mime"),
        (credentials, "image/png", "address_not_public_https"),
        // Never a private address, an IP literal, plain http or a port of its own.
        (
            "https://127.0.0.2/x".parse().unwrap(),
            "image/png",
            "address_not_public_https",
        ),
        (
            "https://10.0.0.5/x".parse().unwrap(),
            "image/png",
            "address_not_public_https",
        ),
        (
            "https://8.8.8.8/x".parse().unwrap(),
            "image/png",
            "address_not_public_https",
        ),
        (
            "https://db.internal/x".parse().unwrap(),
            "image/png",
            "address_not_public_https",
        ),
        (
            "http://example.com/x".parse().unwrap(),
            "image/png",
            "address_not_public_https",
        ),
        (
            "https://example.com:8443/x".parse().unwrap(),
            "image/png",
            "address_not_public_https",
        ),
    ] {
        let error = fetch.fetch(ws, &url, mime, "x.png").await.unwrap_err();
        assert_eq!(error.code, jt_app::error::ErrorCode::Validation, "{url}");
        assert_eq!(error.details["reason"], reason, "{url}");
    }
    task.abort();
}
#[tokio::test]
async fn hosted_url_remains_direct_and_x_fetch_is_bounded() {
    use jt_app::usecases::studio::files::resolve_media;
    let (base, task) = media_server().await;
    let e = Arc::new(jt_outbound::Egress::new(&[]));
    let ws = WorkspaceId::new_v7();
    e.allow_tenant_host(ws, &format!("127.0.0.1:{}", base.port().unwrap()));
    let mut d = jt_testkit::fakes::deps(Arc::new(jt_testkit::fakes::InMemoryUow::new()));
    d.media_fetch = Arc::new(jt_files::CheckedMediaFetcher(e));
    let url = base.join("asset").unwrap();
    let media = [jt_studio::MediaAsset::HostedUrl {
        url: url.clone(),
        mime: "image/png".into(),
        size_bytes: 13,
    }];
    let (urls, bytes) = resolve_media(&d, ws, &media, "instagram").await.unwrap();
    assert_eq!(urls, vec![url.clone()]);
    assert!(bytes.is_empty());
    // Each URL with its type, in order: a provider is told an image from a video by it.
    let (urls, mimes, _) =
        jt_app::usecases::studio::files::resolve_typed_media(&d, ws, &media, "instagram")
            .await
            .unwrap();
    assert_eq!((urls, mimes), (vec![url], vec!["image/png".to_owned()]));
    let (urls, bytes) = resolve_media(&d, ws, &media, "x").await.unwrap();
    assert!(urls.is_empty());
    assert_eq!(bytes[0].bytes, b"\x89PNG\r\n\x1a\nasset");
    let bad = [jt_studio::MediaAsset::HostedUrl {
        url: base.join("large").unwrap(),
        mime: "image/png".into(),
        size_bytes: 25_000_001,
    }];
    assert!(resolve_media(&d, ws, &bad, "x").await.is_err());
    task.abort();
}
#[tokio::test]
async fn interrupted_temporary_write_is_repaired_and_orphans_are_reconciled() {
    use jt_app::ports::{UnitOfWork, files::FileMaintenance};
    let p = root();
    let d = Arc::new(disk(&p));
    let uow = Arc::new(jt_testkit::fakes::InMemoryUow::new());
    let fixture = jt_testkit::studio_contract::ready(uow.as_ref()).await;
    let orphan = FileId::new_v7();
    d.put(fixture.ws, orphan, upload()).await.unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(172800);
    let tenant = p.join(fixture.ws.to_string());
    let partial = tenant.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    std::fs::write(&partial, b"partial").unwrap();
    for path in [&partial, &tenant.join(orphan.to_string())] {
        std::fs::File::open(path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(old))
            .unwrap();
    }
    let mut deps = jt_testkit::fakes::deps(uow.clone());
    deps.files = d.clone();
    deps.file_maintenance = d.clone();
    deps.clock = Arc::new(jt_app::std_impls::SystemClock);
    let known = d.put(fixture.ws, FileId::new_v7(), upload()).await.unwrap();
    assert!(!partial.exists());
    let mut r = uow.tenant(fixture.ws).await.unwrap();
    r.studio().save_file(known.clone()).await.unwrap();
    r.commit().await.unwrap();
    let due = time::OffsetDateTime::now_utc() - Duration::hours(24);
    assert_eq!(
        d.orphan_candidates(fixture.ws, due).await.unwrap(),
        vec![orphan]
    );
    jt_app::usecases::studio::files::cleanup_files(&deps, fixture.ws)
        .await
        .unwrap();
    assert!(d.read(fixture.ws, orphan).await.is_err());
    assert!(d.read(fixture.ws, known.id).await.is_ok());
    std::fs::remove_dir_all(p).unwrap();
}
#[tokio::test]
async fn file_bytes_and_signed_tokens_absent_from_logs() {
    use std::io::Write;
    use tower::ServiceExt;
    #[derive(Clone)]
    struct Capture(Arc<std::sync::Mutex<Vec<u8>>>);
    impl Write for Capture {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let capture = Capture(Arc::new(std::sync::Mutex::new(vec![])));
    let out = capture.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || out.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let p = root();
    let d = Arc::new(disk(&p));
    let ws = WorkspaceId::new_v7();
    let id = FileId::new_v7();
    d.put(ws, id, upload()).await.unwrap();
    let url = d
        .provider_url(ws, id, FIXED_NOW + Duration::hours(24))
        .await
        .unwrap();
    let token = url
        .query_pairs()
        .find(|(k, _)| k == "signature")
        .unwrap()
        .1
        .into_owned();
    let app = jt_files::router(d, Arc::new(FixedClock(FIXED_NOW)), [42; 32]);
    let response = app
        .clone()
        .oneshot(
            axum::http::Request::get(format!("{}?{}", url.path(), url.query().unwrap()))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let bad = app
        .oneshot(
            axum::http::Request::get(format!(
                "{}?{}&extra=token",
                url.path(),
                url.query().unwrap()
            ))
            .body(axum::body::Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert!(!bad.status().is_success());
    tracing::info!("capture sentinel");
    tracing::debug!(upload=?upload(),"redacted media debug");
    let logs = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    assert!(logs.contains("capture sentinel"));
    assert!(!logs.contains("example-content"));
    assert!(!logs.contains(&token));
    assert!(!logs.contains(url.as_str()));
    std::fs::remove_dir_all(p).unwrap();
}

#[tokio::test]
async fn fragmented_mp4_url_ingestion_accepts_iso5_with_iso6_mp41() {
    use axum::{Router, routing::get};
    use jt_app::{
        ctx::Ctx,
        ports::UnitOfWork,
        usecases::studio::files::{FileUploadInput, UploadContent, file_upload},
    };
    // ftyp size 24: major iso5, minor version 0, compatible iso6/mp41.
    const HEADER: &[u8] = b"\0\0\0\x18ftypiso5\0\0\0\0iso6mp41";
    let app = Router::new().route(
        "/fragmented.mp4",
        get(|| async { ([("content-type", "video/mp4")], HEADER) }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let uow = Arc::new(jt_testkit::fakes::InMemoryUow::new());
    let fixture = jt_testkit::studio_contract::ready(uow.as_ref()).await;
    let mut r = uow.tenant(fixture.ws).await.unwrap();
    let frame = r.strategy().current_approved().await.unwrap().unwrap();
    drop(r);
    let ctx = Ctx {
        workspace_id: fixture.ws,
        actor: frame.created_by,
        permissions: jt_tenancy::SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let egress = Arc::new(jt_outbound::Egress::new(&[]));
    egress.allow_tenant_host(fixture.ws, &addr.to_string());
    let p = root();
    let mut d = jt_testkit::fakes::deps(uow);
    d.files = Arc::new(disk(&p));
    d.media_fetch = Arc::new(jt_files::CheckedMediaFetcher(egress));
    let result = file_upload(
        &d,
        &ctx,
        FileUploadInput {
            request_key: "fragmented-url".into(),
            filename: "fragmented.mp4".into(),
            mime: "video/mp4".into(),
            content: UploadContent::SourceUrl {
                url: format!("http://{addr}/fragmented.mp4").parse().unwrap(),
            },
        },
    )
    .await;
    server.abort();
    let stored = result.unwrap();
    assert_eq!(stored.mime, "video/mp4");
    assert_eq!(stored.size_bytes, HEADER.len() as u64);
    assert_eq!(
        d.files.read(fixture.ws, stored.id).await.unwrap().bytes,
        HEADER
    );
    std::fs::remove_dir_all(p).unwrap();
}
/// The part a range names, read as a stream (`FileStore::read_range_stream`, design 2026-11-29
/// §5.6): sought to on disk and read a chunk at a time, the file's length and the part said.
#[tokio::test]
async fn a_range_of_a_file_is_streamed_alone() {
    use jt_app::ports::files::ByteRange;
    use jt_files::READ_CHUNK;
    use jt_testkit::fakes::files::Chunks;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let bytes: Vec<u8> = (0..(512 * 1024 + 7)).map(|i| (i % 251) as u8).collect();
    let id = FileId::new_v7();
    let mut source = Chunks(bytes.chunks(100_000).map(<[u8]>::to_vec).collect());
    d.put_stream(ws, id, "application/octet-stream", "part.bin", &mut source)
        .await
        .unwrap();
    let total = bytes.len() as u64;
    for (range, start, len) in [
        (
            ByteRange::From {
                start: 0,
                end: Some(15),
            },
            0,
            16,
        ),
        (
            ByteRange::From {
                start: 300_000,
                end: None,
            },
            300_000,
            total - 300_000,
        ),
        (
            ByteRange::From {
                start: 10,
                end: Some(total + 99),
            },
            10,
            total - 10,
        ),
        (ByteRange::Last { len: 70_000 }, total - 70_000, 70_000),
        (ByteRange::Last { len: total + 1 }, 0, total),
    ] {
        let mut part = d.read_range_stream(ws, id, range).await.unwrap();
        assert_eq!(part.size_bytes, total);
        assert_eq!(part.mime, "application/octet-stream");
        assert_eq!(part.filename, "part.bin");
        assert_eq!(part.part, Some((start, len)), "{range:?}");
        let mut read = Vec::new();
        while let Some(chunk) = part.bytes.next_chunk().await.unwrap() {
            assert!(chunk.len() <= READ_CHUNK);
            read.extend(chunk);
        }
        let (start, len) = (start as usize, len as usize);
        assert_eq!(read, bytes[start..start + len].to_vec(), "{range:?}");
    }
    // A range past the end names nothing: the length is said, nothing is read.
    let mut part = d
        .read_range_stream(
            ws,
            id,
            ByteRange::From {
                start: total,
                end: None,
            },
        )
        .await
        .unwrap();
    assert_eq!((part.size_bytes, part.part), (total, None));
    assert_eq!(part.bytes.next_chunk().await.unwrap(), None);
    // A file that is not there, or another workspace's, is NOT_FOUND.
    let whole = ByteRange::From {
        start: 0,
        end: None,
    };
    let e = d
        .read_range_stream(ws, FileId::new_v7(), whole)
        .await
        .err()
        .unwrap();
    assert_eq!(e.code, jt_app::error::ErrorCode::NotFound);
    let e = d
        .read_range_stream(WorkspaceId::new_v7(), id, whole)
        .await
        .err()
        .unwrap();
    assert_eq!(e.code, jt_app::error::ErrorCode::NotFound);
    // A file shorter on disk than its header says ends the part's read with an error.
    let path = p.join(ws.to_string()).join(id.to_string());
    let stored = std::fs::read(&path).unwrap();
    let mut part = d.read_range_stream(ws, id, whole).await.unwrap();
    std::fs::write(&path, &stored[..stored.len() - 1000]).unwrap();
    let mut failed = false;
    loop {
        match part.bytes.next_chunk().await {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => {
                failed = true;
                break;
            }
        }
    }
    assert!(failed);
    std::fs::remove_dir_all(p).unwrap();
}

/// The first bytes of an MP4 (`isom`) or QuickTime (`qt  `) video: its `ftyp` box.
fn ftyp(brand: &[u8; 4]) -> Vec<u8> {
    let mut b = vec![0, 0, 0, 20];
    b.extend_from_slice(b"ftyp");
    b.extend_from_slice(brand);
    b.extend_from_slice(&[0, 0, 0, 0]);
    b.extend_from_slice(brand);
    b
}

/// Every type studio keeps streams into the store, checked by its first bytes as a file held
/// whole is (a person's streamed upload, design 2026-11-29 §5.6.5): images, an MP4 or QuickTime
/// video, a PDF; a type its bytes are not is refused and leaves nothing behind.
#[tokio::test]
async fn every_studio_type_streams_and_is_checked_by_its_first_bytes() {
    use jt_testkit::fakes::files::Chunks;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
    jpeg.extend([1u8; 100]);
    let mut webp = b"RIFF\0\0\0\0WEBP".to_vec();
    webp.extend([2u8; 40]);
    for (mime, head) in [
        ("image/jpeg", jpeg),
        ("image/png", b"\x89PNG\r\n\x1a\nimage".to_vec()),
        ("image/gif", b"GIF89a-image".to_vec()),
        ("image/webp", webp),
        ("video/mp4", ftyp(b"isom")),
        ("video/quicktime", ftyp(b"qt  ")),
        ("application/pdf", b"%PDF-1.7 file".to_vec()),
    ] {
        // Split so the type is told only once the head has come in pieces.
        let mut body = head.clone();
        body.extend(std::iter::repeat_n(9u8, 200_000));
        let id = FileId::new_v7();
        let mut source = Chunks(
            [
                body[..3].to_vec(),
                body[3..10].to_vec(),
                body[10..].to_vec(),
            ]
            .into(),
        );
        let f = d
            .put_stream(ws, id, mime, "file.bin", &mut source)
            .await
            .unwrap_or_else(|e| panic!("{mime}: {e:?}"));
        assert_eq!(f.size_bytes, body.len() as u64, "{mime}");
        assert_eq!(f.mime, mime);
        let back = d.read(ws, id).await.unwrap();
        assert_eq!(back.bytes, body, "{mime}");
        assert_eq!(f.sha256, hex_of(&body));
    }
    let before = std::fs::read_dir(p.join(ws.to_string())).unwrap().count();
    // Not its type: an MP4 named QuickTime and the other way round, a JPEG named PNG, an empty
    // file, an `ftyp` box too long for the head, one that runs to the end of the file.
    let mut long = vec![0, 0, 0x20, 0];
    long.extend_from_slice(b"ftypqt  \0\0\0\0");
    long.extend(std::iter::repeat_n(b'q', 0x2000));
    let mut endless = vec![0, 0, 0, 0];
    endless.extend_from_slice(b"ftypqt  \0\0\0\0qt  ");
    endless.extend(std::iter::repeat_n(0u8, 8000));
    for (mime, body) in [
        ("video/quicktime", ftyp(b"isom")),
        ("video/mp4", ftyp(b"qt  ")),
        ("image/png", vec![0xff, 0xd8, 0xff, 0xe0, 1, 2]),
        ("image/png", Vec::new()),
        ("video/quicktime", long),
        ("video/quicktime", endless),
        ("video/x-msvideo", b"RIFF\0\0\0\0AVI ".to_vec()),
    ] {
        let mut source = Chunks::of(&body);
        let e = d
            .put_stream(ws, FileId::new_v7(), mime, "file.bin", &mut source)
            .await
            .unwrap_err();
        assert_eq!(e.code, jt_app::error::ErrorCode::Validation, "{mime}");
    }
    assert_eq!(
        std::fs::read_dir(p.join(ws.to_string())).unwrap().count(),
        before
    );
    std::fs::remove_dir_all(p).unwrap();
}

/// A 200 MB video streams into the store holding a chunk at a time: what came before is on disk
/// while the next chunk is asked for. One byte more is refused and leaves nothing behind.
#[tokio::test]
async fn a_200_mb_video_streams_a_chunk_at_a_time() {
    use jt_app::usecases::studio::files::VIDEO_LIMIT;
    use sha2::Digest;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    // 200 MB of an MP4, 64 KiB at a time, made as asked for.
    let id = FileId::new_v7();
    let mut source = Generated::new(&p, ws, VIDEO_LIMIT);
    let f = d
        .put_stream(ws, id, "video/mp4", "clip.mp4", &mut source)
        .await
        .unwrap();
    assert_eq!(f.size_bytes, VIDEO_LIMIT);
    assert_eq!(f.sha256, hex::encode(source.hasher.clone().finalize()));
    // Half way through, the half already sent was on disk, not held.
    assert!(
        source.checked,
        "the store was never seen writing as it went"
    );
    assert!(d.exists(ws, id).await.unwrap());
    // 200 MB and one byte: refused, nothing kept, temporary or not.
    let names = |p: &std::path::Path| -> Vec<String> {
        std::fs::read_dir(p.join(ws.to_string()))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    let before = names(&p);
    let mut source = Generated::new(&p, ws, VIDEO_LIMIT + 1);
    let e = d
        .put_stream(ws, FileId::new_v7(), "video/mp4", "clip.mp4", &mut source)
        .await
        .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Validation);
    assert_eq!(names(&p), before);
    std::fs::remove_dir_all(p).unwrap();
}

/// `size` bytes of an MP4 made 64 KiB at a time as they are asked for, hashed as they go; half
/// way, it looks at the tenant's directory: a temporary file there already holds what was sent
/// before the chunk now asked for, but for the one chunk the store may still be writing.
struct Generated {
    dir: PathBuf,
    left: u64,
    sent: u64,
    half: u64,
    checked: bool,
    hasher: sha2::Sha256,
}

impl Generated {
    fn new(root: &std::path::Path, ws: WorkspaceId, size: u64) -> Self {
        use sha2::Digest;
        Generated {
            dir: root.join(ws.to_string()),
            left: size,
            sent: 0,
            half: size / 2,
            checked: false,
            hasher: sha2::Sha256::new(),
        }
    }
}

#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Generated {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        use sha2::Digest;
        if self.left == 0 {
            return Ok(None);
        }
        if !self.checked && self.sent >= self.half {
            let largest = std::fs::read_dir(&self.dir)
                .unwrap()
                .map(|e| e.unwrap())
                .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
                .map(|e| e.metadata().unwrap().len())
                .max()
                .unwrap_or(0);
            // All of it but the last chunk, which the store's file may still be writing.
            assert!(
                largest + 64 * 1024 >= self.sent,
                "{largest} on disk of {} sent",
                self.sent
            );
            self.checked = true;
        }
        let n = self.left.min(64 * 1024);
        let mut chunk = vec![(self.sent % 251) as u8; n as usize];
        if self.sent == 0 {
            let head = ftyp(b"isom");
            chunk[..head.len()].copy_from_slice(&head);
        }
        self.hasher.update(&chunk);
        self.left -= n;
        self.sent += n;
        Ok(Some(chunk))
    }
}

/// What a person's upload in parts names, for upload `id` of `ws`.
fn staged_upload(
    ws: WorkspaceId,
    id: uuid::Uuid,
    mime: &str,
    total: u64,
) -> jt_app::ports::files::StagedUpload {
    jt_app::ports::files::StagedUpload {
        id,
        workspace_id: ws,
        by: jt_tenancy::UserId::new_v7(),
        mime: mime.into(),
        filename: "IMG_0002.MOV".into(),
        total,
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    }
}

/// A file sent in parts is begun (staged empty, apart from the files: never read, signed or
/// listed as one), each part appended where the held bytes end, of the file it was begun as,
/// whole or not at all and by one writer at a time, and its last part promotes it: the staged file
/// itself becomes the stored one, no copy made. Every refusal says why and what is held; the last
/// step can be repeated.
#[tokio::test]
async fn an_upload_in_parts_is_staged_and_promoted_without_a_copy() {
    use jt_app::error::ErrorCode;
    use jt_testkit::fakes::files::Chunks;
    use std::os::unix::fs::MetadataExt;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let mut bytes = ftyp(b"qt  ");
    bytes.extend((0..(3 * 1024 * 1024 - 20)).map(|i| (i % 251) as u8));
    let total = bytes.len() as u64;
    let id = uuid::Uuid::new_v4();
    let upload = staged_upload(ws, id, "video/quicktime", total);
    let mib = 1024 * 1024;
    let parts = |from: usize, to: usize| {
        Chunks(
            bytes[from..to]
                .chunks(256 * 1024)
                .map(<[u8]>::to_vec)
                .collect(),
        )
    };
    let why = |e: &jt_app::error::AppError| {
        (
            e.code,
            e.details["reason"].as_str().unwrap_or_default().to_owned(),
            e.details["received"].as_u64(),
        )
    };
    // A part of an upload never begun is refused: nothing is held.
    let e = d
        .stage_append(&upload, 0, &mut parts(0, mib))
        .await
        .unwrap_err();
    assert_eq!(
        why(&e),
        (ErrorCode::Conflict, "upload_offset".into(), Some(0))
    );
    assert!(d.stage(ws, id).await.unwrap().is_none());
    d.stage_begin(&upload).await.unwrap();
    assert_eq!(d.stage(ws, id).await.unwrap().unwrap().received, 0);
    // Begun again as the same file: nothing changes.
    d.stage_begin(&upload).await.unwrap();
    assert_eq!(
        d.stage_append(&upload, 0, &mut parts(0, mib))
            .await
            .unwrap(),
        mib as u64
    );
    assert_eq!(
        d.stage_append(&upload, mib as u64, &mut parts(mib, 2 * mib))
            .await
            .unwrap(),
        2 * mib as u64
    );
    let staged = d.stage(ws, id).await.unwrap().unwrap();
    assert_eq!(staged.received, 2 * mib as u64);
    assert_eq!(
        (staged.upload.id, staged.upload.total, staged.upload.by),
        (id, total, upload.by)
    );
    assert_eq!(d.stages(ws).await.unwrap(), vec![staged.clone()]);
    // Not where the held bytes end, or a part that fails: nothing changes.
    let e = d
        .stage_append(&upload, mib as u64, &mut parts(mib, 2 * mib))
        .await
        .unwrap_err();
    assert_eq!(
        why(&e),
        (
            ErrorCode::Conflict,
            "upload_offset".into(),
            Some(2 * mib as u64)
        )
    );
    // Another total, type, name or person than the upload was begun as: never appended to it.
    for other in [
        jt_app::ports::files::StagedUpload {
            total: total + 1,
            ..upload.clone()
        },
        jt_app::ports::files::StagedUpload {
            mime: "video/mp4".into(),
            ..upload.clone()
        },
        jt_app::ports::files::StagedUpload {
            filename: "IMG_0003.MOV".into(),
            ..upload.clone()
        },
        jt_app::ports::files::StagedUpload {
            by: jt_tenancy::UserId::new_v7(),
            ..upload.clone()
        },
    ] {
        let e = d.stage_begin(&other).await.unwrap_err();
        assert_eq!(
            why(&e),
            (
                ErrorCode::Conflict,
                "upload_changed".into(),
                Some(2 * mib as u64)
            )
        );
        let e = d
            .stage_append(&other, 2 * mib as u64, &mut parts(2 * mib, 3 * mib))
            .await
            .unwrap_err();
        assert_eq!(why(&e).1, "upload_changed");
    }
    assert!(
        d.stage_append(&upload, 2 * mib as u64, &mut FailsAfterOne { sent: false })
            .await
            .is_err()
    );
    assert_eq!(
        d.stage(ws, id).await.unwrap().unwrap().received,
        2 * mib as u64
    );
    // Never a file: nothing reads, signs or lists it as one; another workspace has none of it.
    let as_file = FileId(id);
    assert!(d.read(ws, as_file).await.is_err());
    assert!(!d.exists(ws, as_file).await.unwrap());
    assert!(d.read_stream(ws, as_file).await.is_err());
    let later = FIXED_NOW + Duration::minutes(10);
    assert!(d.provider_url(ws, as_file, later).await.is_err());
    assert!(d.device_url(ws, as_file, later).await.is_err());
    assert!(d.preview_url(ws, as_file, later).await.is_err());
    use jt_app::ports::files::FileMaintenance;
    let orphans = d
        .orphan_candidates(ws, time::OffsetDateTime::now_utc() + Duration::days(2))
        .await
        .unwrap();
    assert!(!orphans.contains(&as_file), "{orphans:?}");
    assert!(d.stage(WorkspaceId::new_v7(), id).await.unwrap().is_none());
    // One writer at a time: a second while a part is coming is refused.
    let gate = std::sync::Arc::new(tokio::sync::Notify::new());
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    let slow = {
        let (d, upload, gate, started) = (d.clone(), upload.clone(), gate.clone(), started.clone());
        let chunk = bytes[2 * mib..2 * mib + 10].to_vec();
        tokio::spawn(async move {
            let mut source = Held {
                chunk: Some(chunk),
                gate,
                started,
            };
            d.stage_append(&upload, 2 * mib as u64, &mut source).await
        })
    };
    started.notified().await;
    let e = d
        .stage_append(&upload, 2 * mib as u64, &mut parts(2 * mib, 3 * mib))
        .await
        .unwrap_err();
    assert_eq!(why(&e).0, ErrorCode::Conflict);
    assert_eq!(why(&e).1, "upload_busy");
    // Nor discarded nor promoted while it is written.
    let e = d.stage_discard(ws, id).await.unwrap_err();
    assert_eq!(why(&e).1, "upload_busy");
    let e = d.stage_finish(ws, id, FileId::new_v7()).await.unwrap_err();
    assert_eq!(why(&e).1, "upload_busy");
    gate.notify_one();
    assert_eq!(slow.await.unwrap().unwrap(), 2 * mib as u64 + 10);
    let at = 2 * mib + 10;
    assert_eq!(
        d.stage_append(&upload, at as u64, &mut parts(at, bytes.len()))
            .await
            .unwrap(),
        total
    );
    // Promoted: the staged file is the stored one (its inode), its bytes checked and hashed.
    let staged_path = p.join(ws.to_string()).join(format!(".{id}.part"));
    let inode = std::fs::metadata(&staged_path).unwrap().ino();
    let file_id = FileId::new_v7();
    let f = d.stage_finish(ws, id, file_id).await.unwrap();
    assert_eq!((f.id, f.size_bytes), (file_id, total));
    assert_eq!(f.mime, "video/quicktime");
    assert_eq!(f.sha256, hex_of(&bytes));
    let stored = p.join(ws.to_string()).join(file_id.to_string());
    assert_eq!(std::fs::metadata(&stored).unwrap().ino(), inode);
    assert!(!staged_path.exists());
    assert!(d.stage(ws, id).await.unwrap().is_none());
    assert_eq!(disk(&p).read(ws, file_id).await.unwrap().bytes, bytes);
    // The last step again (its answer lost, or its record failed): the same file.
    assert_eq!(d.stage_finish(ws, id, file_id).await.unwrap(), f);
    // Nothing staged and nothing promoted under that id: none.
    let e = d
        .stage_finish(ws, uuid::Uuid::new_v4(), FileId::new_v7())
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    // A staged file that does not end as its type: refused and gone; one not complete: refused
    // and kept.
    let fake = uuid::Uuid::new_v4();
    let png = b"\x89PNG\r\n\x1a\n-not-a-jpeg";
    let jpeg = staged_upload(ws, fake, "image/jpeg", png.len() as u64);
    d.stage_begin(&jpeg).await.unwrap();
    d.stage_append(&jpeg, 0, &mut Chunks::of(png))
        .await
        .unwrap();
    let e = d
        .stage_finish(ws, fake, FileId::new_v7())
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert!(d.stage(ws, fake).await.unwrap().is_none());
    let short = uuid::Uuid::new_v4();
    let half = staged_upload(ws, short, "video/quicktime", 100);
    d.stage_begin(&half).await.unwrap();
    d.stage_append(&half, 0, &mut Chunks::of(&bytes[..50]))
        .await
        .unwrap();
    let e = d
        .stage_finish(ws, short, FileId::new_v7())
        .await
        .unwrap_err();
    assert_eq!(
        why(&e),
        (ErrorCode::Conflict, "upload_offset".into(), Some(50))
    );
    assert_eq!(d.stage(ws, short).await.unwrap().unwrap().received, 50);
    // Discarded, it is gone; a staged file whose area is not its own is none, and removed.
    d.stage_discard(ws, short).await.unwrap();
    assert!(d.stage(ws, short).await.unwrap().is_none());
    d.stage_discard(ws, short).await.unwrap();
    let broken = uuid::Uuid::new_v4();
    let torn = staged_upload(ws, broken, "video/quicktime", 100);
    d.stage_begin(&torn).await.unwrap();
    d.stage_append(&torn, 0, &mut Chunks::of(&bytes[..10]))
        .await
        .unwrap();
    let path = p.join(ws.to_string()).join(format!(".{broken}.part"));
    let mut raw = std::fs::read(&path).unwrap();
    raw[10] = b'#';
    std::fs::write(&path, &raw).unwrap();
    assert!(d.stage(ws, broken).await.unwrap().is_none());
    assert!(!path.exists());
    assert!(d.stages(ws).await.unwrap().is_empty());
    std::fs::remove_dir_all(p).unwrap();
}

/// A chunk, then nothing until it is let go (a part on its way while another request comes).
struct Held {
    chunk: Option<Vec<u8>>,
    gate: std::sync::Arc<tokio::sync::Notify>,
    started: std::sync::Arc<tokio::sync::Notify>,
}
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Held {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        if let Some(chunk) = self.chunk.take() {
            return Ok(Some(chunk));
        }
        self.started.notify_one();
        self.gate.notified().await;
        Ok(None)
    }
}

/// A staged upload is never promoted over another file of its id: it is refused
/// (`file_exists`), the other file stays as it was and the staged upload is kept whole, to be
/// promoted under its own id.
#[tokio::test]
async fn a_promotion_never_replaces_another_file() {
    use jt_app::error::ErrorCode;
    use jt_testkit::fakes::files::Chunks;
    let p = root();
    let ws = WorkspaceId::new_v7();
    let d = disk(&p);
    let taken = FileId::new_v7();
    d.put(ws, taken, upload()).await.unwrap();
    let mut mov = ftyp(b"qt  ");
    mov.resize(10_000, 5);
    let id = uuid::Uuid::new_v4();
    let staged = staged_upload(ws, id, "video/quicktime", mov.len() as u64);
    d.stage_begin(&staged).await.unwrap();
    d.stage_append(&staged, 0, &mut Chunks::of(&mov))
        .await
        .unwrap();
    let e = d.stage_finish(ws, id, taken).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.details["reason"], "file_exists");
    assert_eq!(d.read(ws, taken).await.unwrap().bytes, upload().bytes);
    let kept = d.stage(ws, id).await.unwrap().unwrap();
    assert_eq!((kept.received, kept.upload.total), (10_000, 10_000));
    let own = FileId::new_v7();
    let f = d.stage_finish(ws, id, own).await.unwrap();
    assert_eq!(f.size_bytes, 10_000);
    assert_eq!(d.read(ws, own).await.unwrap().bytes, mov);
    assert_eq!(d.read(ws, taken).await.unwrap().bytes, upload().bytes);
    std::fs::remove_dir_all(p).unwrap();
}

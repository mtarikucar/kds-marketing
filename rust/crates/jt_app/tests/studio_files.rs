use jt_app::usecases::studio::files::validate_upload;
use jt_studio::MediaUpload;
#[test]
fn media_mime_and_25mb_200mb_boundaries() {
    for (mime, header, limit) in [
        ("image/png", b"\x89PNG\r\n\x1a\n".as_slice(), 25_000_000),
        ("video/mp4", b"\0\0\0\x18ftypisom".as_slice(), 200_000_000),
    ] {
        let mut bytes = vec![0; limit];
        bytes[..header.len()].copy_from_slice(header);
        let mut u = MediaUpload {
            bytes,
            mime: mime.into(),
            filename: "asset".into(),
        };
        assert!(validate_upload(&u).is_ok());
        u.bytes.push(0);
        assert!(validate_upload(&u).is_err());
        u.bytes.truncate(32);
        u.mime = "image/jpeg".into();
        assert!(validate_upload(&u).is_err());
    }
}
/// A PDF (a price list, a catalogue) is stored up to 20 MB, by its `%PDF-` mark, for the
/// knowledge base only: it is no medium, so no material and no post takes it (design 2026-11-19
/// D17).
#[test]
fn a_pdf_is_stored_up_to_20mb_and_is_no_medium() {
    use jt_app::usecases::studio::files::{PDF, PDF_LIMIT, is_media, limit, media_limit};
    let mut bytes = vec![0; PDF_LIMIT as usize];
    bytes[..5].copy_from_slice(b"%PDF-");
    let mut u = MediaUpload {
        bytes,
        mime: PDF.into(),
        filename: "fiyat-listesi.pdf".into(),
    };
    assert!(validate_upload(&u).is_ok());
    u.bytes.push(0);
    assert!(validate_upload(&u).is_err());
    u.bytes = b"PK\x03\x04 not a pdf".to_vec();
    assert!(validate_upload(&u).is_err());
    assert_eq!(limit(PDF).unwrap(), 20_000_000);
    assert!(!is_media(PDF));
    assert!(media_limit(PDF).is_err());
    for mime in [
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/gif",
        "video/mp4",
    ] {
        assert!(is_media(mime), "{mime}");
        assert_eq!(media_limit(mime).unwrap(), limit(mime).unwrap(), "{mime}");
    }
    assert!(!is_media("text/plain"));
    assert!(limit("text/plain").is_err());
}
#[path = "support/studio.rs"]
mod support;
use jt_app::{
    ports::{UnitOfWork, files::FileStore, studio::*},
    usecases::studio::{
        files::{FileStreamInput, cleanup_files, file_stream, file_upload},
        pieces::piece_submit,
    },
};
use jt_testkit::fakes::{FIXED_NOW, FixedClock, files::MemoryFiles};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use time::Duration;
async fn uploaded() -> (support::World, jt_app::ports::files::StoredFile) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut w = support::world().await;
    w.d.files = Arc::new(MemoryFiles::default());
    let i=serde_json::from_value(json!({"request_key":"upload","filename":"a.png","mime":"image/png","content":{"kind":"bytes_base64","data":STANDARD.encode(b"\x89PNG\r\n\x1a\nprivate-bytes")}})).unwrap();
    let f = file_upload(&w.d, &w.ctx, i).await.unwrap();
    // A piece submitted before the material gate (spec 2026-11-03 D2), whose file is no material:
    // its bytes are a publication's, cleaned up 30 days after its last publication. A material's
    // file is the owner's library and outlives it (D14, `studio_materials_gate`).
    let mut p = w.f.piece.clone();
    p.id = PieceId::new_v7();
    p.revision = 2;
    p.media = vec![MediaAsset::File { id: f.id }];
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio()
        .save_piece(w.f.slot.id, 1, p, "piece")
        .await
        .unwrap();
    r.commit().await.unwrap();
    (w, f)
}
/// The stored record of file `id`.
fn record(w: &support::World, id: FileId) -> jt_app::ports::files::StoredFile {
    w.uow
        .snapshot()
        .studio
        .files
        .into_iter()
        .find(|f| f.id == id)
        .unwrap()
}
async fn publish(w: &support::World, at: time::OffsetDateTime, key: &str) {
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let a = r.studio().claim_publication(at).await.unwrap().unwrap();
    r.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Succeeded(jt_app::ports::connectors::PublishReceipt {
                external_id: key.into(),
                url: None,
            }),
            at,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
}
#[tokio::test]
async fn cleanup_job_waits_30_days_after_last_publish() {
    let (mut w, f) = uploaded().await;
    publish(&w, FIXED_NOW, "first").await;
    // A second publication of the same file extends retention.
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut slot = w.f.slot.clone();
    slot.id = SlotId::new_v7();
    slot.state = SlotState::Planned;
    slot.revision = 0;
    slot.scheduled_at = FIXED_NOW;
    r.studio()
        .insert_slots("second", vec![slot.clone()])
        .await
        .unwrap();
    let mut p = w.f.piece.clone();
    p.id = PieceId::new_v7();
    p.media = vec![MediaAsset::File { id: f.id }];
    p.revision = 1;
    r.studio()
        .save_piece(slot.id, 0, p, "second")
        .await
        .unwrap();
    r.commit().await.unwrap();
    publish(&w, FIXED_NOW + Duration::days(2), "second").await;
    w.d.clock = Arc::new(FixedClock(FIXED_NOW + Duration::days(30)));
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 0);
    assert!(w.d.files.read(w.f.ws, f.id).await.is_ok());
    w.d.clock = Arc::new(FixedClock(FIXED_NOW + Duration::days(32)));
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 1);
    assert!(w.d.files.read(w.f.ws, f.id).await.is_err());
    assert_eq!(w.uow.snapshot().studio.publications.len(), 2);
    assert_eq!(record(&w, f.id).sha256, f.sha256);
    assert_eq!(
        jt_app::usecases::jobs::Job::StudioFilesCleanup.lock_name(),
        "jeeta.jobs.studio_files_cleanup"
    );
}
#[tokio::test]
async fn cleanup_retains_pending_unknown_and_permanent_evidence() {
    let (mut w, f) = uploaded().await;
    w.d.clock = Arc::new(FixedClock(FIXED_NOW + Duration::days(90)));
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 0);
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let a = r
        .studio()
        .claim_publication(FIXED_NOW)
        .await
        .unwrap()
        .unwrap();
    r.commit().await.unwrap();
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 0);
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Unknown(jt_app::error::AppError::internal("lost")),
            FIXED_NOW,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    w.archive().await;
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 0);
    assert!(w.d.files.read(w.f.ws, f.id).await.is_ok());
    assert_eq!(w.uow.snapshot().studio.attempts.len(), 1);
}
struct CrashAfterDelete {
    inner: Arc<dyn FileStore>,
    crash: AtomicBool,
}
#[async_trait::async_trait]
impl FileStore for CrashAfterDelete {
    async fn probe(&self) -> Result<(), jt_app::error::AppError> {
        self.inner.probe().await
    }
    async fn put(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
        u: MediaUpload,
    ) -> Result<jt_app::ports::files::StoredFile, jt_app::error::AppError> {
        self.inner.put(w, i, u).await
    }
    async fn read(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
    ) -> Result<MediaUpload, jt_app::error::AppError> {
        self.inner.read(w, i).await
    }
    async fn provider_url(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
        e: time::OffsetDateTime,
    ) -> Result<url::Url, jt_app::error::AppError> {
        self.inner.provider_url(w, i, e).await
    }
    async fn delete(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
    ) -> Result<(), jt_app::error::AppError> {
        self.inner.delete(w, i).await?;
        if self.crash.swap(false, Ordering::SeqCst) {
            Err(jt_app::error::AppError::internal("simulated crash"))
        } else {
            Ok(())
        }
    }
}
#[tokio::test]
async fn cleanup_crash_and_repeat_are_idempotent() {
    let (mut w, f) = uploaded().await;
    publish(&w, FIXED_NOW, "post").await;
    w.d.clock = Arc::new(FixedClock(FIXED_NOW + Duration::days(30)));
    w.d.files = Arc::new(CrashAfterDelete {
        inner: w.d.files.clone(),
        crash: AtomicBool::new(true),
    });
    assert!(cleanup_files(&w.d, w.f.ws).await.is_err());
    assert!(record(&w, f.id).deleted_at.is_none());
    assert!(w.d.files.read(w.f.ws, f.id).await.is_err());

    // A new slot cannot adopt bytes removed by the interrupted cleanup.
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut slot = w.f.slot.clone();
    slot.id = SlotId::new_v7();
    slot.state = SlotState::Planned;
    slot.revision = 0;
    r.studio()
        .insert_slots("after-crash", vec![slot.clone()])
        .await
        .unwrap();
    r.commit().await.unwrap();
    // Refused by the bytes check itself, before the material gate is reached.
    let subject = jt_studio::Subject::Olay {
        olay_id: w.material().olay_id().unwrap(),
    };
    let i=serde_json::from_value(json!({"slot_id":slot.id,"expected_revision":0,"request_key":"after-crash","text":"text","media":[{"kind":"file","id":f.id}],"adaptations":{},"subject":subject})).unwrap();
    assert_eq!(
        piece_submit(&w.d, &w.ctx, i).await.unwrap_err().code,
        jt_app::error::ErrorCode::NotFound
    );
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 1);
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 0);
    assert!(record(&w, f.id).deleted_at.is_some());
}
struct PausedPut {
    inner: Arc<MemoryFiles>,
    barrier: Arc<tokio::sync::Barrier>,
}
#[async_trait::async_trait]
impl FileStore for PausedPut {
    async fn probe(&self) -> Result<(), jt_app::error::AppError> {
        self.inner.probe().await
    }
    async fn put(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
        u: MediaUpload,
    ) -> Result<jt_app::ports::files::StoredFile, jt_app::error::AppError> {
        let f = self.inner.put(w, i, u).await?;
        self.barrier.wait().await;
        self.barrier.wait().await;
        Ok(f)
    }
    async fn read(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
    ) -> Result<MediaUpload, jt_app::error::AppError> {
        self.inner.read(w, i).await
    }
    async fn provider_url(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
        e: time::OffsetDateTime,
    ) -> Result<url::Url, jt_app::error::AppError> {
        self.inner.provider_url(w, i, e).await
    }
    async fn delete(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
    ) -> Result<(), jt_app::error::AppError> {
        self.inner.delete(w, i).await
    }
}
struct DueCandidates(Arc<MemoryFiles>);
#[async_trait::async_trait]
impl jt_app::ports::files::FileMaintenance for DueCandidates {
    async fn orphan_candidates(
        &self,
        w: jt_tenancy::WorkspaceId,
        before: time::OffsetDateTime,
    ) -> Result<Vec<FileId>, jt_app::error::AppError> {
        assert!(before > FIXED_NOW);
        Ok(self
            .0
            .files
            .lock()
            .unwrap()
            .keys()
            .filter(|(ws, _)| *ws == w)
            .map(|(_, id)| *id)
            .collect())
    }
}
#[tokio::test]
async fn paused_upload_cannot_commit_after_orphan_cleanup() {
    let mut w = support::world().await;
    let inner = Arc::new(MemoryFiles::default());
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    w.d.files = Arc::new(PausedPut {
        inner: inner.clone(),
        barrier: barrier.clone(),
    });
    w.d.file_maintenance = Arc::new(DueCandidates(inner.clone()));
    let deps = w.d.clone();
    let ctx = w.ctx.clone();
    let pending = tokio::spawn(async move {
        file_upload(&deps,&ctx,serde_json::from_value(json!({"request_key":"paused","filename":"a.png","mime":"image/png","content":{"kind":"bytes_base64","data":"iVBORw0KGgphc3NldA=="}})).unwrap()).await
    });
    barrier.wait().await;
    assert_eq!(inner.files.lock().unwrap().len(), 1);
    w.d.clock = Arc::new(FixedClock(FIXED_NOW + Duration::hours(25)));
    cleanup_files(&w.d, w.f.ws).await.unwrap();
    assert!(inner.files.lock().unwrap().is_empty());
    barrier.wait().await;
    assert!(pending.await.unwrap().is_err());
    // Only the fixture material's record: the paused upload's never committed.
    let state = w.uow.snapshot();
    assert_eq!(state.studio.files.len(), 1);
    assert_eq!(state.studio.files[0].id, w.material().file_id);
}

fn ftyp(major: &[u8; 4], compatible: &[[u8; 4]]) -> Vec<u8> {
    let mut bytes = ((16 + compatible.len() * 4) as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(b"ftyp");
    bytes.extend_from_slice(major);
    bytes.extend_from_slice(&0_u32.to_be_bytes());
    for brand in compatible {
        bytes.extend_from_slice(brand);
    }
    bytes
}

#[tokio::test]
async fn fragmented_mp4_byte_upload_accepts_iso5_with_iso6_mp41() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut w = support::world().await;
    w.d.files = Arc::new(MemoryFiles::default());
    let bytes = ftyp(b"iso5", &[*b"iso6", *b"mp41"]);
    let input = serde_json::from_value(json!({
        "request_key":"fragmented-mp4", "filename":"fragmented.mp4", "mime":"video/mp4",
        "content":{"kind":"bytes_base64","data":STANDARD.encode(&bytes)}
    }))
    .unwrap();
    let stored = file_upload(&w.d, &w.ctx, input).await.unwrap();
    assert_eq!(stored.mime, "video/mp4");
    assert_eq!(stored.size_bytes, bytes.len() as u64);
    assert_eq!(
        w.d.files.read(w.f.ws, stored.id).await.unwrap().bytes,
        bytes
    );
}

#[test]
fn mp4_major_or_compatible_brands_are_checked_within_the_ftyp_box() {
    let check = |bytes: Vec<u8>| {
        validate_upload(&MediaUpload {
            bytes,
            mime: "video/mp4".into(),
            filename: "video.mp4".into(),
        })
    };
    for brand in [
        *b"isom", *b"iso2", *b"iso3", *b"iso4", *b"iso5", *b"iso6", *b"mp41", *b"mp42", *b"avc1",
        *b"dash", *b"M4V ",
    ] {
        assert!(check(ftyp(&brand, &[])).is_ok(), "major {brand:?}");
        assert!(
            check(ftyp(b"zzzz", &[*b"zzzz", brand])).is_ok(),
            "compatible {brand:?}"
        );
    }
    for major in [*b"qt  ", *b"heic", *b"avif", *b"3gp4", *b"MSNV"] {
        assert!(check(ftyp(&major, &[major])).is_err(), "non-MP4 {major:?}");
    }
    assert!(check(b"\x1a\x45\xdf\xa3webm".to_vec()).is_err());
    assert!(check(b"RIFF\0\0\0\0AVI ".to_vec()).is_err());
    let good = ftyp(b"iso5", &[*b"iso6", *b"mp41"]);
    for length in 0..good.len() {
        assert!(
            check(good[..length].to_vec()).is_err(),
            "truncated {length}"
        );
    }
    for size in [8_u32, 12, 17, 25, u32::MAX] {
        let mut bytes = good.clone();
        bytes[..4].copy_from_slice(&size.to_be_bytes());
        assert!(check(bytes).is_err(), "invalid size {size}");
    }
    let mut outside = ftyp(b"qt  ", &[]);
    outside.extend_from_slice(b"mp41");
    assert!(check(outside).is_err(), "bytes beyond ftyp are not brands");
    let mut minor = ftyp(b"qt  ", &[]);
    minor[12..16].copy_from_slice(b"mp41");
    assert!(check(minor).is_err(), "minor version is not a brand");
    let mut extended = vec![0, 0, 0, 1];
    extended.extend_from_slice(b"ftyp");
    extended.extend_from_slice(&32_u64.to_be_bytes());
    extended.extend_from_slice(&good[8..]);
    assert!(check(extended.clone()).is_ok());
    extended[8..16].copy_from_slice(&u64::MAX.to_be_bytes());
    assert!(check(extended).is_err());
    let mut to_end = good;
    to_end[..4].fill(0);
    assert!(check(to_end).is_ok());
}
/// A [`MemoryFiles`] that remembers until when each provider URL it signed is valid.
struct Recording {
    inner: Arc<MemoryFiles>,
    expiries: std::sync::Mutex<Vec<time::OffsetDateTime>>,
}
#[async_trait::async_trait]
impl FileStore for Recording {
    async fn probe(&self) -> Result<(), jt_app::error::AppError> {
        self.inner.probe().await
    }
    async fn put(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
        u: MediaUpload,
    ) -> Result<jt_app::ports::files::StoredFile, jt_app::error::AppError> {
        self.inner.put(w, i, u).await
    }
    async fn read(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
    ) -> Result<MediaUpload, jt_app::error::AppError> {
        self.inner.read(w, i).await
    }
    async fn provider_url(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
        e: time::OffsetDateTime,
    ) -> Result<url::Url, jt_app::error::AppError> {
        self.expiries.lock().unwrap().push(e);
        self.inner.provider_url(w, i, e).await
    }
    async fn delete(
        &self,
        w: jt_tenancy::WorkspaceId,
        i: FileId,
    ) -> Result<(), jt_app::error::AppError> {
        self.inner.delete(w, i).await
    }
}
/// A TikTok video is read as bytes (`FILE_UPLOAD`) while `JEETA_TIKTOK_VIDEO_PULL` is off, and
/// handed over as a signed URL with its type (`PULL_FROM_URL`) once it is on, signed for the full
/// provider lifetime, far past TikTok's one-hour download window. Its length is read from the
/// file either way.
#[tokio::test]
async fn a_tiktok_video_goes_by_signed_url_only_behind_the_switch() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use jt_app::usecases::studio::files::{
        PROVIDER_URL_LIFETIME, TIKTOK_PULL_WINDOW, resolve_typed_media, resolve_uploads,
    };
    let mut w = support::world().await;
    let files = Arc::new(Recording {
        inner: Arc::new(MemoryFiles::default()),
        expiries: Default::default(),
    });
    w.d.files = files.clone();
    let i=serde_json::from_value(json!({"request_key":"video","filename":"a.mp4","mime":"video/mp4","content":{"kind":"bytes_base64","data":STANDARD.encode(b"\0\0\0\x18ftypisom-video-bytes")}})).unwrap();
    let f = file_upload(&w.d, &w.ctx, i).await.unwrap();
    let media = [MediaAsset::File { id: f.id }];

    let (urls, mimes, bytes) = resolve_typed_media(&w.d, w.f.ws, &media, "tiktok")
        .await
        .unwrap();
    assert!(urls.is_empty() && mimes.is_empty(), "off by default");
    assert_eq!(bytes.len(), 1);
    assert!(files.expiries.lock().unwrap().is_empty());

    w.d.apps = Arc::new(jt_testkit::fakes::FakeAppConfig {
        tiktok_video_pull: true,
        ..Default::default()
    });
    let (urls, mimes, bytes) = resolve_typed_media(&w.d, w.f.ws, &media, "tiktok")
        .await
        .unwrap();
    assert_eq!(urls.len(), 1);
    assert_eq!(mimes, vec!["video/mp4".to_owned()]);
    assert!(bytes.is_empty());
    let expiries = files.expiries.lock().unwrap().clone();
    assert_eq!(expiries, vec![FIXED_NOW + PROVIDER_URL_LIFETIME]);
    assert!(expiries[0] - FIXED_NOW > TIKTOK_PULL_WINDOW);
    // Another provider's video is unchanged by the switch.
    let (urls, _, bytes) = resolve_typed_media(&w.d, w.f.ws, &media, "x")
        .await
        .unwrap();
    assert!(urls.is_empty() && bytes.len() == 1);
    // A check reads the file whatever the switch says.
    assert_eq!(
        resolve_uploads(&w.d, w.f.ws, &media, "tiktok")
            .await
            .unwrap()
            .len(),
        1
    );
}

/// A phone's QuickTime video (`ftyp` brand `qt  `) is stored up to 200 MB, for a production's
/// source only: no medium, so no material of the library's and no post takes one (design
/// 2026-11-29 §5.6.6, D17). A file streamed into the store is judged by its first bytes as one
/// held whole.
#[test]
fn a_quicktime_video_is_stored_up_to_200mb_and_is_a_source_only() {
    use jt_app::usecases::studio::files::{
        QUICKTIME, VIDEO_LIMIT, is_media, limit, media_limit, source_only, validate_head,
    };
    let check = |bytes: Vec<u8>, mime: &str| {
        validate_upload(&MediaUpload {
            bytes,
            mime: mime.into(),
            filename: "IMG_0001.MOV".into(),
        })
    };
    let mov = ftyp(b"qt  ", &[*b"qt  "]);
    assert!(check(mov.clone(), QUICKTIME).is_ok());
    assert!(check(ftyp(b"zzzz", &[*b"qt  "]), QUICKTIME).is_ok());
    // Its brand, not another's; and never as an MP4.
    assert!(check(ftyp(b"isom", &[*b"isom"]), QUICKTIME).is_err());
    assert!(check(mov.clone(), "video/mp4").is_err());
    let mut outside = ftyp(b"zzzz", &[]);
    outside.extend_from_slice(b"qt  ");
    assert!(check(outside, QUICKTIME).is_err());
    // 200 MB, and not a byte more.
    let mut big = vec![0; VIDEO_LIMIT as usize];
    big[..mov.len()].copy_from_slice(&mov);
    assert!(check(big.clone(), QUICKTIME).is_ok());
    big.push(0);
    assert!(check(big, QUICKTIME).is_err());
    assert_eq!(limit(QUICKTIME).unwrap(), VIDEO_LIMIT);
    assert!(!is_media(QUICKTIME));
    assert!(media_limit(QUICKTIME).is_err());
    assert!(source_only(QUICKTIME) && source_only(" Video/QuickTime "));
    for mime in ["video/mp4", "image/jpeg", "image/png", "application/pdf"] {
        assert!(!source_only(mime), "{mime}");
    }
    // The first bytes of a longer file: the same answer, unless they cannot tell.
    let mut file = mov.clone();
    file.extend(std::iter::repeat_n(5u8, 10_000));
    assert!(validate_head(QUICKTIME, "a.mov", file.len() as u64, &file[..4096]).is_ok());
    assert!(validate_head("video/mp4", "a.mov", file.len() as u64, &file[..4096]).is_err());
    let mut to_end = file.clone();
    to_end[..4].fill(0);
    assert!(
        check(to_end.clone(), QUICKTIME).is_ok(),
        "whole, it can tell"
    );
    assert!(validate_head(QUICKTIME, "a.mov", to_end.len() as u64, &to_end[..4096]).is_err());
    assert!(validate_head(QUICKTIME, "a.mov", 0, &[]).is_err());
    assert!(validate_head(QUICKTIME, "a/b.mov", file.len() as u64, &file[..4096]).is_err());
}

/// The base64 upload (`studio.file_upload`, the agents' and today's panel's) keeps refusing a
/// QuickTime video: one comes in a person's stream only.
#[tokio::test]
async fn a_base64_upload_refuses_a_quicktime_video() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut w = support::world().await;
    w.d.files = Arc::new(MemoryFiles::default());
    let input = serde_json::from_value(json!({
        "request_key":"mov", "filename":"IMG_0001.MOV", "mime":"video/quicktime",
        "content":{"kind":"bytes_base64","data":STANDARD.encode(ftyp(b"qt  ", &[*b"qt  "]))}
    }))
    .unwrap();
    let e = file_upload(&w.d, &w.ctx, input).await.unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Validation);
    assert_eq!(e.details["field"], "media");
}

/// A body nobody should read: a stream the use case must refuse, or answer, before reading.
struct Untouched;
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Untouched {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        panic!("the body was read")
    }
}

/// `n` bytes of `fill` after `head`, a megabyte at a time.
fn body(head: &[u8], n: usize, fill: u8) -> jt_testkit::fakes::files::Chunks {
    let mut bytes = head.to_vec();
    bytes.resize(n, fill);
    jt_testkit::fakes::files::Chunks(bytes.chunks(1 << 20).map(<[u8]>::to_vec).collect())
}

fn stream_input(key: &str, filename: &str, mime: &str) -> FileStreamInput {
    FileStreamInput {
        request_key: key.into(),
        filename: filename.into(),
        content_type: Some(mime.into()),
        declared_len: None,
    }
}

/// `studio.file_stream` (design 2026-11-29 §5.6.5): a person's raw upload, stored as it comes and
/// checked as `studio.file_upload` checks; a phone's QuickTime video too. A retry with the same
/// key answers the file stored the first time without reading its body again.
#[tokio::test]
async fn a_persons_stream_is_stored_checked_and_replayed_by_its_key() {
    use jt_app::usecases::studio::files::QUICKTIME;
    let mut w = support::world().await;
    let files = Arc::new(MemoryFiles::default());
    w.d.files = files.clone();
    let png = b"\x89PNG\r\n\x1a\nstreamed".to_vec();
    let mut source =
        jt_testkit::fakes::files::Chunks([png[..3].to_vec(), png[3..].to_vec()].into());
    let stored = file_stream(
        &w.d,
        &w.ctx,
        FileStreamInput {
            content_type: Some("Image/PNG; charset=binary".into()),
            declared_len: Some(png.len() as u64),
            ..stream_input("shot", "ekran görüntüsü.png", "")
        },
        &mut source,
    )
    .await
    .unwrap();
    assert_eq!(stored.mime, "image/png");
    assert_eq!(stored.filename, "ekran görüntüsü.png");
    assert_eq!(stored.size_bytes, png.len() as u64);
    assert_eq!(stored.workspace_id, w.f.ws);
    assert_eq!(w.d.files.read(w.f.ws, stored.id).await.unwrap().bytes, png);
    assert_eq!(record(&w, stored.id), stored);
    // The same event as a base64 upload in the ledger, said to have come by stream.
    let entry = w
        .uow
        .snapshot()
        .ledger
        .into_iter()
        .map(|row| row.entry)
        .find(|e| {
            e.action.as_str() == "studio.file_upload"
                && e.subject
                    .as_ref()
                    .is_some_and(|s| s.id == stored.id.to_string())
        })
        .expect("the upload's ledger entry");
    assert_eq!(entry.payload["via"], "stream");
    assert_eq!(entry.payload["sha256"], stored.sha256);
    // A retry answers the same file and reads nothing; another file under the key is a conflict.
    let again = file_stream(
        &w.d,
        &w.ctx,
        FileStreamInput {
            content_type: Some("image/png".into()),
            ..stream_input("shot", "ekran görüntüsü.png", "")
        },
        &mut Untouched,
    )
    .await
    .unwrap();
    assert_eq!(again, stored);
    let e = file_stream(
        &w.d,
        &w.ctx,
        stream_input("shot", "other.png", "image/png"),
        &mut Untouched,
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Conflict);
    assert_eq!(files.files.lock().unwrap().len(), 1, "the shot alone");
    // A phone's video, which only a production's source takes.
    let mov = ftyp(b"qt  ", &[*b"qt  "]);
    let stored = file_stream(
        &w.d,
        &w.ctx,
        stream_input("mov", "IMG_0001.MOV", QUICKTIME),
        &mut body(&mov, 3 << 20, 7),
    )
    .await
    .unwrap();
    assert_eq!(
        (stored.mime.as_str(), stored.size_bytes),
        (QUICKTIME, 3 << 20)
    );
}

/// A stream is checked before and as it is read: its type is one the store keeps and its first
/// bytes are of it, its name one the store takes, its length within the type's limit (a declared
/// one refused before the body is read); nothing is stored for a refused one.
#[tokio::test]
async fn a_stream_is_refused_for_its_type_name_and_size() {
    use jt_app::error::ErrorCode;
    use jt_app::usecases::studio::files::{IMAGE_LIMIT, VIDEO_LIMIT};
    let mut w = support::world().await;
    let files = Arc::new(MemoryFiles::default());
    w.d.files = files.clone();
    let png = b"\x89PNG\r\n\x1a\nimage".to_vec();
    let refused = |e: jt_app::error::AppError| (e.code, e.details["field"].clone());
    for (input, bytes) in [
        // Not the type it says, no type, a type the store does not keep.
        (stream_input("a", "a.jpg", "image/jpeg"), png.clone()),
        (stream_input("b", "a.mp4", "video/mp4"), ftyp(b"qt  ", &[])),
        (
            FileStreamInput {
                content_type: None,
                ..stream_input("c", "a.png", "")
            },
            png.clone(),
        ),
        (
            stream_input("d", "a.png", "application/octet-stream"),
            png.clone(),
        ),
        (stream_input("e", "a.heic", "image/heic"), png.clone()),
        // A name the store does not take, or none; an empty body.
        (stream_input("f", "../a.png", "image/png"), png.clone()),
        (stream_input("g", "", "image/png"), png.clone()),
        (stream_input("h", "a.png", "image/png"), Vec::new()),
    ] {
        let e = file_stream(
            &w.d,
            &w.ctx,
            input,
            &mut jt_testkit::fakes::files::Chunks::of(&bytes),
        )
        .await
        .unwrap_err();
        assert_eq!(refused(e), (ErrorCode::Validation, json!("media")));
    }
    // Over the type's limit: a declared length before anything is read, a body as it grows.
    let e = file_stream(
        &w.d,
        &w.ctx,
        FileStreamInput {
            declared_len: Some(VIDEO_LIMIT + 1),
            ..stream_input("i", "a.mp4", "video/mp4")
        },
        &mut Untouched,
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "too_large");
    assert_eq!(e.details["max_bytes"], VIDEO_LIMIT);
    let e = file_stream(
        &w.d,
        &w.ctx,
        stream_input("j", "a.png", "image/png"),
        &mut body(&png, IMAGE_LIMIT as usize + 1, 0),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(e.clone()), (ErrorCode::Validation, json!("media")));
    assert_eq!(e.details["reason"], "too_large");
    assert_eq!(e.details["max_bytes"], IMAGE_LIMIT);
    // A key is needed.
    let e = file_stream(
        &w.d,
        &w.ctx,
        stream_input(" ", "a.png", "image/png"),
        &mut Untouched,
    )
    .await
    .unwrap_err();
    assert_eq!(refused(e), (ErrorCode::Validation, json!("request_key")));
    // Nothing was stored: no bytes, and no record but the fixture's.
    assert!(files.files.lock().unwrap().is_empty());
    assert_eq!(w.uow.snapshot().studio.files.len(), 1);
}

/// Only a person in person holding `materials.work` streams a file: an agent uploads with
/// `studio.file_upload`.
#[tokio::test]
async fn a_stream_is_a_persons_with_materials_work() {
    use jt_app::error::ErrorCode;
    use jt_ledger::Actor;
    use jt_tenancy::{AgentConnectionId, Permission};
    let mut w = support::world().await;
    w.d.files = Arc::new(MemoryFiles::default());
    let mut without = w.ctx.clone();
    without.permissions.remove(&Permission::MaterialsWork);
    let e = file_stream(
        &w.d,
        &without,
        stream_input("a", "a.png", "image/png"),
        &mut Untouched,
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!("the fixture is a person")
    };
    let connection_id = AgentConnectionId::new_v7();
    let agent = jt_app::ctx::Ctx {
        actor: Actor::Agent {
            user_id,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        ..w.ctx.clone()
    };
    let e = file_stream(
        &w.d,
        &agent,
        stream_input("b", "a.png", "image/png"),
        &mut Untouched,
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(e.details["reason"], "human_required");
}

/// A piece never shows a QuickTime video, even with no planned post to check its types against:
/// refused by name, before its file is read (design 2026-11-29 §5.6.6).
#[tokio::test]
async fn a_piece_never_shows_a_quicktime_video() {
    use jt_app::usecases::studio::files::QUICKTIME;
    let mut w = support::world().await;
    w.d.files = Arc::new(MemoryFiles::default());
    let mov = file_stream(
        &w.d,
        &w.ctx,
        stream_input("mov", "IMG_0001.MOV", QUICKTIME),
        &mut jt_testkit::fakes::files::Chunks::of(&ftyp(b"qt  ", &[*b"qt  "])),
    )
    .await
    .unwrap();
    let slot = {
        let mut r = w.uow.tenant(w.f.ws).await.unwrap();
        r.studio().get_slot(w.f.slot.id).await.unwrap().unwrap()
    };
    let input = serde_json::from_value(json!({
        "slot_id": slot.id, "expected_revision": slot.revision, "request_key": "piece",
        "text": "A moment from our workshop", "media": [{"kind":"file","id":mov.id}],
        "adaptations": {}, "subject": {"kind":"generic"}
    }))
    .unwrap();
    let e = piece_submit(&w.d, &w.ctx, input).await.unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Validation, "{e:?}");
    assert_eq!(e.details["reason"], "media_not_postable");
    assert_eq!(e.details["index"], 0);
    assert_eq!(e.details["file_id"], json!(mov.id));
}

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
        files::{FileStreamInput, StreamOut, cleanup_files, file_stream, file_upload},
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
    let (w, f, _) = uploaded_in().await;
    (w, f)
}
/// [`uploaded`], and the store it was uploaded to.
async fn uploaded_in() -> (
    support::World,
    jt_app::ports::files::StoredFile,
    Arc<MemoryFiles>,
) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut w = support::world().await;
    let files = Arc::new(MemoryFiles::default());
    w.d.files = files.clone();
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
    (w, f, files)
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
        content_range: None,
    }
}

/// The stored file a finished stream answers.
fn finished(out: StreamOut) -> jt_app::ports::files::StoredFile {
    match out {
        StreamOut::Stored(file) => file,
        StreamOut::Received(r) => panic!("not finished: {r:?}"),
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
    .map(finished)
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
    .map(finished)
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
    .map(finished)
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
    .map(finished)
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

// ---------------------------------------------------------------------------------------------
// A file sent in parts (`Content-Range`), for a body Cloudflare would refuse whole (over 100 MB)
// ---------------------------------------------------------------------------------------------

/// A QuickTime video of `n` bytes.
fn movie(n: usize) -> Vec<u8> {
    let mut bytes = ftyp(b"qt  ", &[*b"qt  "]);
    bytes.extend((0..n).map(|i| (i % 251) as u8));
    bytes.truncate(n);
    bytes
}

/// Bytes `start..=end` of a file of `total` bytes, as `studio.file_stream`'s part.
fn part(key: &str, total: u64, start: u64, end: u64) -> FileStreamInput {
    FileStreamInput {
        content_range: Some(format!("bytes {start}-{end}/{total}")),
        ..stream_input(
            key,
            "IMG_0002.MOV",
            jt_app::usecases::studio::files::QUICKTIME,
        )
    }
}

/// The question how much of a file of `total` bytes sent under `key` the server holds.
fn ask(key: &str, total: u64) -> FileStreamInput {
    FileStreamInput {
        content_range: Some(format!("bytes */{total}")),
        ..stream_input(
            key,
            "IMG_0002.MOV",
            jt_app::usecases::studio::files::QUICKTIME,
        )
    }
}

fn received(received: u64, total: u64) -> StreamOut {
    StreamOut::Received(jt_app::usecases::studio::files::Received { received, total })
}

/// A world whose files are kept in memory, and the store.
async fn parts_world() -> (support::World, Arc<MemoryFiles>) {
    let mut w = support::world().await;
    let files = Arc::new(MemoryFiles::default());
    w.d.files = files.clone();
    (w, files)
}

/// The same person in person, another user: another uploader of the workspace.
fn person(w: &support::World, n: u128) -> jt_app::ctx::Ctx {
    jt_app::ctx::Ctx {
        actor: jt_ledger::Actor::Human {
            user_id: jt_tenancy::UserId::from(uuid::Uuid::from_u128(n)),
        },
        ..w.ctx.clone()
    }
}

fn hex_sha(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `(code, reason, received)` of a refusal.
fn refusal(e: &jt_app::error::AppError) -> (jt_app::error::ErrorCode, String, Option<u64>) {
    (
        e.code,
        e.details["reason"].as_str().unwrap_or_default().to_owned(),
        e.details["received"].as_u64(),
    )
}

/// Two parts and three: each answers how much is held, staged apart from the files, until the
/// last promotes the file, checked, recorded and answered as a whole one; after it the key
/// answers that file, whatever part or question comes, and reads nothing.
#[tokio::test]
async fn a_file_is_sent_in_two_or_three_parts() {
    use jt_app::usecases::studio::files::QUICKTIME;
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    let first = file_stream(
        &w.d,
        &w.ctx,
        part("two", 1000, 0, 599),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..600]),
    )
    .await
    .unwrap();
    assert_eq!(first, received(600, 1000));
    // Staged, not a file: nothing to read, sign or list.
    assert!(files.files.lock().unwrap().is_empty());
    assert_eq!(files.staged.lock().unwrap().len(), 1);
    assert_eq!(
        w.uow.snapshot().studio.files.len(),
        1,
        "the fixture's alone"
    );
    let asked = file_stream(&w.d, &w.ctx, ask("two", 1000), &mut Untouched)
        .await
        .unwrap();
    assert_eq!(asked, received(600, 1000));
    let file = file_stream(
        &w.d,
        &w.ctx,
        part("two", 1000, 600, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[600..]),
    )
    .await
    .map(finished)
    .unwrap();
    assert_eq!(
        (file.mime.as_str(), file.size_bytes, file.filename.as_str()),
        (QUICKTIME, 1000, "IMG_0002.MOV")
    );
    assert_eq!(file.sha256, hex_sha(&bytes));
    assert_eq!(w.d.files.read(w.f.ws, file.id).await.unwrap().bytes, bytes);
    assert_eq!(record(&w, file.id), file);
    assert!(files.staged.lock().unwrap().is_empty());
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
                    .is_some_and(|s| s.id == file.id.to_string())
        })
        .expect("the upload's ledger entry");
    assert_eq!(entry.payload["via"], "stream");
    // After it, the key answers the stored file and reads nothing.
    for input in [
        part("two", 1000, 600, 999),
        part("two", 1000, 0, 599),
        ask("two", 1000),
    ] {
        let again = file_stream(&w.d, &w.ctx, input, &mut Untouched)
            .await
            .map(finished)
            .unwrap();
        assert_eq!(again, file);
    }
    // Three parts, the middle one in pieces.
    for (start, end, out) in [(0, 299, 300), (300, 699, 700)] {
        let mut chunks: std::collections::VecDeque<Vec<u8>> =
            bytes[start..=end].chunks(150).map(<[u8]>::to_vec).collect();
        chunks.push_front(Vec::new());
        let got = file_stream(
            &w.d,
            &w.ctx,
            part("three", 1000, start as u64, end as u64),
            &mut jt_testkit::fakes::files::Chunks(chunks),
        )
        .await
        .unwrap();
        assert_eq!(got, received(out, 1000));
    }
    let three = file_stream(
        &w.d,
        &w.ctx,
        part("three", 1000, 700, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[700..]),
    )
    .await
    .map(finished)
    .unwrap();
    assert_ne!(three.id, file.id);
    assert_eq!(three.sha256, file.sha256);
    // One part that is the whole file is the first and the last.
    let one = file_stream(
        &w.d,
        &w.ctx,
        part("one", 1000, 0, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes),
    )
    .await
    .map(finished)
    .unwrap();
    assert_eq!(one.size_bytes, 1000);
    assert_eq!(files.files.lock().unwrap().len(), 3);
}

/// A part continues exactly where the held bytes end, of the file the first part named; a gap,
/// an overlap, a part sent again, another total, type or name are refused by name with what is
/// held, and change nothing. The upload then goes on from there.
#[tokio::test]
async fn a_part_continues_exactly_where_the_held_bytes_end() {
    use jt_app::error::ErrorCode::Conflict;
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    let send = |input: FileStreamInput, from: usize, to: usize| {
        let d = w.d.clone();
        let ctx = w.ctx.clone();
        let body = bytes[from..to].to_vec();
        async move {
            file_stream(
                &d,
                &ctx,
                input,
                &mut jt_testkit::fakes::files::Chunks::of(&body),
            )
            .await
        }
    };
    assert_eq!(
        send(part("k", 1000, 0, 399), 0, 400).await.unwrap(),
        received(400, 1000)
    );
    let held = || {
        files
            .staged
            .lock()
            .unwrap()
            .values()
            .next()
            .unwrap()
            .1
            .clone()
    };
    for (input, from, to) in [
        // A gap, an overlap, the last part again (its answer was lost).
        (part("k", 1000, 500, 699), 500, 700),
        (part("k", 1000, 200, 599), 200, 600),
        (part("k", 1000, 0, 399), 0, 400),
    ] {
        let e = send(input, from, to).await.unwrap_err();
        assert_eq!(
            refusal(&e),
            (Conflict, "upload_offset".into(), Some(400)),
            "{e:?}"
        );
        assert_eq!(e.details["total"], 1000);
    }
    assert_eq!(held(), bytes[..400].to_vec());
    // Another total, type or name than the first part's.
    let other_total = FileStreamInput {
        content_range: Some("bytes 400-699/2000".into()),
        ..part("k", 1000, 0, 0)
    };
    let other_type = FileStreamInput {
        content_type: Some("video/mp4".into()),
        ..part("k", 1000, 400, 699)
    };
    let other_name = FileStreamInput {
        filename: "IMG_0003.MOV".into(),
        ..part("k", 1000, 400, 699)
    };
    for input in [other_total, other_type, other_name] {
        let e = send(input, 400, 700).await.unwrap_err();
        assert_eq!(refusal(&e), (Conflict, "upload_changed".into(), Some(400)));
        assert_eq!(e.details["total"], 1000);
        assert_eq!(e.details["mime"], "video/quicktime");
        assert_eq!(e.details["filename"], "IMG_0002.MOV");
    }
    assert_eq!(held(), bytes[..400].to_vec());
    // From where the refusals said, it goes on.
    let file = send(part("k", 1000, 400, 999), 400, 1000)
        .await
        .map(finished)
        .unwrap();
    assert_eq!(file.sha256, hex_sha(&bytes));
}

/// What a part may be is checked before a byte of it is kept: the file's total within its type's
/// limit, the part within the part limit, a declared length the part's; and as it is read: the
/// body exactly its range, or nothing of it is kept. The last part's bytes must be of the type
/// named, or what was staged goes.
#[tokio::test]
async fn a_part_is_bounded_before_and_while_it_is_read() {
    use jt_app::error::ErrorCode::{Conflict, Validation};
    use jt_app::usecases::studio::files::{IMAGE_LIMIT, PART_LIMIT, VIDEO_LIMIT};
    let (w, files) = parts_world().await;
    let fields = |e: &jt_app::error::AppError| {
        (
            e.code,
            e.details["field"].as_str().unwrap_or_default().to_owned(),
            e.details["reason"].as_str().unwrap_or_default().to_owned(),
        )
    };
    // The declared total over the type's limit, before anything is read.
    let e = file_stream(
        &w.d,
        &w.ctx,
        part("big", VIDEO_LIMIT + 1, 0, 9),
        &mut Untouched,
    )
    .await
    .unwrap_err();
    assert_eq!(fields(&e), (Validation, "media".into(), "too_large".into()));
    assert_eq!(e.details["max_bytes"], VIDEO_LIMIT);
    let image = FileStreamInput {
        content_type: Some("image/png".into()),
        filename: "a.png".into(),
        ..part("img", IMAGE_LIMIT + 1, 0, 9)
    };
    let e = file_stream(&w.d, &w.ctx, image, &mut Untouched)
        .await
        .unwrap_err();
    assert_eq!(e.details["max_bytes"], IMAGE_LIMIT);
    // A part over the part limit; a declared length that is not the part's.
    let e = file_stream(
        &w.d,
        &w.ctx,
        part("long", VIDEO_LIMIT, 0, PART_LIMIT),
        &mut Untouched,
    )
    .await
    .unwrap_err();
    assert_eq!(
        fields(&e),
        (Validation, "body".into(), "part_too_large".into())
    );
    assert_eq!(e.details["max_bytes"], PART_LIMIT);
    let declared = FileStreamInput {
        declared_len: Some(5),
        ..part("len", 1000, 0, 9)
    };
    let e = file_stream(&w.d, &w.ctx, declared, &mut Untouched)
        .await
        .unwrap_err();
    assert_eq!(
        fields(&e),
        (Validation, "body".into(), "part_length".into())
    );
    assert_eq!(e.details["expected"], 10);
    // The body more, or less, than its range: refused, nothing kept.
    let bytes = movie(1000);
    for body in [&bytes[..20], &bytes[..5]] {
        let e = file_stream(
            &w.d,
            &w.ctx,
            part("real", 1000, 0, 9),
            &mut jt_testkit::fakes::files::Chunks::of(body),
        )
        .await
        .unwrap_err();
        assert_eq!(
            fields(&e),
            (Validation, "body".into(), "part_length".into())
        );
    }
    assert!(files.staged.lock().unwrap().is_empty());
    // A part that fails after a good one leaves what was held.
    file_stream(
        &w.d,
        &w.ctx,
        part("real", 1000, 0, 9),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..10]),
    )
    .await
    .unwrap();
    let e = file_stream(
        &w.d,
        &w.ctx,
        part("real", 1000, 10, 19),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[10..25]),
    )
    .await
    .unwrap_err();
    assert_eq!(fields(&e).2, "part_length");
    assert_eq!(
        file_stream(&w.d, &w.ctx, ask("real", 1000), &mut Untouched)
            .await
            .unwrap(),
        received(10, 1000)
    );
    // A range the route does not read.
    for range in [
        "bytes 5-2/10",
        "bytes 0-10/10",
        "items 0-1/2",
        "bytes 0-1",
        "bytes=0-1/2",
        "bytes -1/2",
    ] {
        let input = FileStreamInput {
            content_range: Some(range.into()),
            ..part("bad", 10, 0, 0)
        };
        let e = file_stream(&w.d, &w.ctx, input, &mut Untouched)
            .await
            .unwrap_err();
        assert_eq!(
            (e.code, e.details["field"].as_str()),
            (Validation, Some("content_range")),
            "{range}"
        );
    }
    // The last part's bytes are not the type named: refused as a whole file is, the staged bytes
    // gone, so the key starts again from nothing.
    let mut fake = b"\x89PNG\r\n\x1a\n".to_vec();
    fake.resize(100, 0);
    let named = |start, end| FileStreamInput {
        content_type: Some("image/jpeg".into()),
        filename: "a.jpg".into(),
        ..part("fake", 100, start, end)
    };
    file_stream(
        &w.d,
        &w.ctx,
        named(0, 49),
        &mut jt_testkit::fakes::files::Chunks::of(&fake[..50]),
    )
    .await
    .unwrap();
    let e = file_stream(
        &w.d,
        &w.ctx,
        named(50, 99),
        &mut jt_testkit::fakes::files::Chunks::of(&fake[50..]),
    )
    .await
    .unwrap_err();
    assert_eq!(
        (e.code, e.details["field"].as_str()),
        (Validation, Some("media"))
    );
    let e = file_stream(
        &w.d,
        &w.ctx,
        named(50, 99),
        &mut jt_testkit::fakes::files::Chunks::of(&fake[50..]),
    )
    .await
    .unwrap_err();
    assert_eq!(refusal(&e), (Conflict, "upload_offset".into(), Some(0)));
    assert!(
        files
            .staged
            .lock()
            .unwrap()
            .values()
            .all(|(u, _)| u.filename != "a.jpg")
    );
}

/// An upload is its person's under its key: another person sending the same key's next part
/// meets an upload of their own, holding nothing; the ids never meet across people, keys or
/// workspaces.
#[tokio::test]
async fn an_upload_is_its_persons_under_its_key() {
    use jt_app::usecases::studio::files::upload_id;
    let (w, _) = parts_world().await;
    let bytes = movie(1000);
    file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 0, 399),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..400]),
    )
    .await
    .unwrap();
    let other = person(&w, 7);
    let e = file_stream(
        &w.d,
        &other,
        part("k", 1000, 400, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[400..]),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refusal(&e),
        (
            jt_app::error::ErrorCode::Conflict,
            "upload_offset".into(),
            Some(0)
        )
    );
    assert_eq!(
        file_stream(&w.d, &other, ask("k", 1000), &mut Untouched)
            .await
            .unwrap(),
        received(0, 1000)
    );
    // Its owner goes on.
    let file = file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 400, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[400..]),
    )
    .await
    .map(finished)
    .unwrap();
    assert_eq!(file.sha256, hex_sha(&bytes));
    let jt_ledger::Actor::Human { user_id } = w.ctx.actor else {
        panic!("a person")
    };
    let id = upload_id(w.f.ws, user_id, "k");
    assert_eq!(id, upload_id(w.f.ws, user_id, "k"));
    for other in [
        upload_id(jt_tenancy::WorkspaceId::new_v7(), user_id, "k"),
        upload_id(w.f.ws, jt_tenancy::UserId::new_v7(), "k"),
        upload_id(w.f.ws, user_id, "k2"),
    ] {
        assert_ne!(id, other);
    }
}

/// At most five uploads per person and ten per workspace are open at once; one that nothing came
/// for in a day goes, at the next first part or at the file cleanup job, and no longer counts.
#[tokio::test]
async fn open_uploads_are_capped_and_stale_ones_go() {
    use jt_app::usecases::studio::files::{
        MAX_OPEN_UPLOADS_PER_PERSON, MAX_OPEN_UPLOADS_PER_WORKSPACE,
    };
    let (mut w, files) = parts_world().await;
    let bytes = movie(1000);
    let begin = |ctx: jt_app::ctx::Ctx, key: String| {
        let d = w.d.clone();
        let body = bytes[..100].to_vec();
        async move {
            file_stream(
                &d,
                &ctx,
                part(&key, 1000, 0, 99),
                &mut jt_testkit::fakes::files::Chunks::of(&body),
            )
            .await
        }
    };
    assert_eq!(MAX_OPEN_UPLOADS_PER_PERSON, 5);
    assert_eq!(MAX_OPEN_UPLOADS_PER_WORKSPACE, 10);
    for n in 0..5 {
        begin(w.ctx.clone(), format!("a{n}")).await.unwrap();
    }
    let e = begin(w.ctx.clone(), "a5".into()).await.unwrap_err();
    assert_eq!(e.details["reason"], "too_many_uploads");
    assert_eq!(
        (&e.details["per"], &e.details["open"], &e.details["max"]),
        (&json!("person"), &json!(5), &json!(5))
    );
    // An open one goes on whatever the cap.
    file_stream(
        &w.d,
        &w.ctx,
        part("a0", 1000, 100, 199),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[100..200]),
    )
    .await
    .unwrap();
    for n in 0..5 {
        begin(person(&w, 8), format!("b{n}")).await.unwrap();
    }
    let e = begin(person(&w, 9), "c0".into()).await.unwrap_err();
    assert_eq!(
        (&e.details["per"], &e.details["open"]),
        (&json!("workspace"), &json!(10))
    );
    // A day later nothing came: the stale ones go at the next first part.
    let later = jt_app::ctx::Ctx {
        now: w.ctx.now + time::Duration::hours(25),
        ..person(&w, 9)
    };
    begin(later.clone(), "c0".into()).await.unwrap();
    assert_eq!(files.staged.lock().unwrap().len(), 1);
    // Or at the cleanup job, by its clock.
    w.d.clock = Arc::new(FixedClock(later.now + time::Duration::hours(25)));
    cleanup_files(&w.d, w.f.ws).await.unwrap();
    assert!(files.staged.lock().unwrap().is_empty());
}

/// `chunk` after yielding once to the other requests: requests that run at once.
struct Yielding(Option<Vec<u8>>);
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Yielding {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        tokio::task::yield_now().await;
        Ok(self.0.take())
    }
}

/// `chunk` once `gate` lets it go, then the end: a part on its way while other requests come.
struct Gated {
    chunk: Option<Vec<u8>>,
    gate: Option<tokio::sync::oneshot::Receiver<()>>,
}
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Gated {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        if let Some(gate) = self.gate.take() {
            let _ = gate.await;
        }
        Ok(self.chunk.take())
    }
}

/// Its chunks, each after `every`: a client sending slowly (a paused clock's test).
struct Trickle {
    every: std::time::Duration,
    chunks: std::collections::VecDeque<Vec<u8>>,
}
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Trickle {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        tokio::time::sleep(self.every).await;
        Ok(self.chunks.pop_front())
    }
}

/// Its chunks, counting how many were taken.
struct Counted {
    chunks: std::collections::VecDeque<Vec<u8>>,
    taken: usize,
}
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Counted {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        let next = self.chunks.pop_front();
        self.taken += usize::from(next.is_some());
        Ok(next)
    }
}

/// The person `w`'s context acts as.
fn user(w: &support::World) -> jt_tenancy::UserId {
    let jt_ledger::Actor::Human { user_id } = &w.ctx.actor else {
        panic!("a person")
    };
    *user_id
}

/// How many `studio.file_upload` entries the ledger holds for file `id`.
fn uploads_recorded(w: &support::World, id: FileId) -> usize {
    w.uow
        .snapshot()
        .ledger
        .into_iter()
        .filter(|row| {
            row.entry.action.as_str() == "studio.file_upload"
                && row
                    .entry
                    .subject
                    .as_ref()
                    .is_some_and(|s| s.id == id.to_string())
        })
        .count()
}

/// The caps hold however many first parts come at once: of twelve one person begins together,
/// five are open and seven refused `too_many_uploads` (counted under the workspace's begin lock,
/// each begun upload staged before the next is counted).
#[tokio::test]
async fn the_caps_hold_under_first_parts_at_once() {
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    let mut set = tokio::task::JoinSet::new();
    for n in 0..12 {
        let (d, ctx, body) = (w.d.clone(), w.ctx.clone(), bytes[..100].to_vec());
        set.spawn(async move {
            file_stream(
                &d,
                &ctx,
                part(&format!("at-once-{n}"), 1000, 0, 99),
                &mut Yielding(Some(body)),
            )
            .await
        });
    }
    let (mut open, mut refused) = (0, 0);
    while let Some(out) = set.join_next().await {
        match out.unwrap() {
            Ok(out) => {
                assert_eq!(out, received(100, 1000));
                open += 1;
            }
            Err(e) => {
                assert_eq!(e.details["reason"], "too_many_uploads", "{e:?}");
                refused += 1;
            }
        }
    }
    assert_eq!((open, refused), (5, 7));
    assert_eq!(files.staged.lock().unwrap().len(), 5);
}

/// The last step can be repeated: an upload holding all its bytes but never finished (its last
/// request stopped in between) is finished by whatever comes next under its key, a question or a
/// part, into the file whose id its upload's names; recorded once.
#[tokio::test]
async fn a_complete_upload_is_finished_by_its_next_request() {
    use jt_app::ports::files::StagedUpload;
    use jt_app::usecases::studio::files::{QUICKTIME, promoted_id, upload_id};
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    for (key, input) in [
        ("asked", ask("asked", 1000)),
        ("sent", part("sent", 1000, 600, 999)),
    ] {
        let id = upload_id(w.f.ws, user(&w), key);
        let upload = StagedUpload {
            id,
            workspace_id: w.f.ws,
            by: user(&w),
            mime: QUICKTIME.into(),
            filename: "IMG_0002.MOV".into(),
            total: 1000,
            created_at: w.ctx.now,
            updated_at: w.ctx.now,
        };
        files.stage_begin(&upload).await.unwrap();
        files
            .stage_append(
                &upload,
                0,
                &mut jt_testkit::fakes::files::Chunks::of(&bytes),
            )
            .await
            .unwrap();
        let file = file_stream(&w.d, &w.ctx, input, &mut Untouched)
            .await
            .map(finished)
            .unwrap();
        assert_eq!(file.id, promoted_id(id));
        assert_eq!(file.sha256, hex_sha(&bytes));
        assert_eq!(record(&w, file.id), file);
        assert_eq!(uploads_recorded(&w, file.id), 1);
        assert!(files.stage(w.f.ws, id).await.unwrap().is_none());
    }
}

/// A promoted file whose record failed is kept, not deleted, and the next request under the key
/// adopts it without reading a byte: the same file, recorded once.
#[tokio::test]
async fn a_promoted_file_whose_record_failed_is_adopted_on_retry() {
    use jt_app::usecases::studio::files::{promoted_id, upload_id};
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 0, 599),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..600]),
    )
    .await
    .unwrap();
    // The record's check that the file is there fails once: the last part is refused.
    files.fail_next_exists.store(true, Ordering::SeqCst);
    let e = file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 600, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[600..]),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Internal);
    let id = promoted_id(upload_id(w.f.ws, user(&w), "k"));
    // Its bytes kept as the file, nothing recorded, nothing staged.
    assert_eq!(w.d.files.read(w.f.ws, id).await.unwrap().bytes, bytes);
    assert!(w.uow.snapshot().studio.files.iter().all(|f| f.id != id));
    assert!(files.staged.lock().unwrap().is_empty());
    // The last part again: the promoted file adopted, its body not read.
    let file = file_stream(&w.d, &w.ctx, part("k", 1000, 600, 999), &mut Untouched)
        .await
        .map(finished)
        .unwrap();
    assert_eq!(
        (file.id, file.sha256.as_str()),
        (id, hex_sha(&bytes).as_str())
    );
    assert_eq!(record(&w, id), file);
    // After it, the key's receipt answers.
    let again = file_stream(&w.d, &w.ctx, ask("k", 1000), &mut Untouched)
        .await
        .map(finished)
        .unwrap();
    assert_eq!(again, file);
    assert_eq!(uploads_recorded(&w, id), 1);
}

/// A part another request is still writing is refused `upload_busy`, saying the retry's own start
/// (the other's bytes may yet come) and the file's total, as is giving the upload up meanwhile; a
/// question answers what is held. The part being written goes on.
#[tokio::test]
async fn a_part_being_written_is_busy_from_its_start() {
    use jt_app::error::ErrorCode::Conflict;
    use jt_app::usecases::studio::files::file_stream_abort;
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 0, 399),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..400]),
    )
    .await
    .unwrap();
    let (let_go, gate) = tokio::sync::oneshot::channel();
    let mut gated = Gated {
        chunk: Some(bytes[400..700].to_vec()),
        gate: Some(gate),
    };
    let writing = file_stream(&w.d, &w.ctx, part("k", 1000, 400, 699), &mut gated);
    let meanwhile = async {
        while files.writing.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        let again = file_stream(
            &w.d,
            &w.ctx,
            part("k", 1000, 400, 699),
            &mut jt_testkit::fakes::files::Chunks::of(&bytes[400..700]),
        )
        .await
        .unwrap_err();
        let asked = file_stream(&w.d, &w.ctx, ask("k", 1000), &mut Untouched)
            .await
            .unwrap();
        let abort = file_stream_abort(&w.d, &w.ctx, "k").await.unwrap_err();
        let_go.send(()).unwrap();
        (again, asked, abort)
    };
    let (written, (again, asked, abort)) = tokio::join!(writing, meanwhile);
    assert_eq!(written.unwrap(), received(700, 1000));
    assert_eq!(refusal(&again), (Conflict, "upload_busy".into(), Some(400)));
    assert_eq!(again.details["total"], 1000);
    assert_eq!(asked, received(400, 1000));
    assert_eq!(refusal(&abort), (Conflict, "upload_busy".into(), Some(400)));
    assert_eq!(abort.details["total"], 1000);
    // The retry, sent again once the other is done, is told where the bytes end.
    let e = file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 400, 699),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[400..700]),
    )
    .await
    .unwrap_err();
    assert_eq!(refusal(&e), (Conflict, "upload_offset".into(), Some(700)));
}

/// Two first parts of one key at once: naming other files, one begins the upload and the other
/// is `upload_changed`; naming the same, one is written and the other is busy or told where the
/// bytes end. Never two uploads under one key, nor one of mixed bytes.
#[tokio::test]
async fn first_parts_of_one_key_at_once_never_mix() {
    use jt_app::error::ErrorCode::Conflict;
    let (w, files) = parts_world().await;
    let bytes = movie(2000);
    let mut a = Yielding(Some(bytes[..100].to_vec()));
    let mut b = Yielding(Some(bytes[..100].to_vec()));
    let (x, y) = tokio::join!(
        file_stream(&w.d, &w.ctx, part("k", 1000, 0, 99), &mut a),
        file_stream(&w.d, &w.ctx, part("k", 2000, 0, 99), &mut b),
    );
    let (ok, changed) = match (x, y) {
        (Ok(ok), Err(e)) | (Err(e), Ok(ok)) => (ok, e),
        other => panic!("{other:?}"),
    };
    let StreamOut::Received(held) = ok else {
        panic!("{ok:?}")
    };
    assert_eq!(held.received, 100);
    assert_eq!(refusal(&changed).1, "upload_changed");
    assert_eq!(files.staged.lock().unwrap().len(), 1);
    let mut a = Yielding(Some(bytes[..100].to_vec()));
    let mut b = Yielding(Some(bytes[..100].to_vec()));
    let (x, y) = tokio::join!(
        file_stream(&w.d, &w.ctx, part("same", 1000, 0, 99), &mut a),
        file_stream(&w.d, &w.ctx, part("same", 1000, 0, 99), &mut b),
    );
    let (ok, other) = match (x, y) {
        (Ok(ok), Err(e)) | (Err(e), Ok(ok)) => (ok, e),
        other => panic!("{other:?}"),
    };
    assert_eq!(ok, received(100, 1000));
    let (code, reason, at) = refusal(&other);
    assert_eq!(code, Conflict);
    assert!(
        (reason.as_str(), at) == ("upload_busy", Some(0))
            || (reason.as_str(), at) == ("upload_offset", Some(100)),
        "{other:?}"
    );
    assert_eq!(
        file_stream(&w.d, &w.ctx, ask("same", 1000), &mut Untouched)
            .await
            .unwrap(),
        received(100, 1000)
    );
}

/// A person gives up a file half sent: its staged bytes go and it no longer counts against the
/// open uploads. Nothing staged under the key answers `discarded: false`, another person's key is
/// theirs alone, and a file the key finished stays.
#[tokio::test]
async fn an_upload_given_up_goes() {
    use jt_app::usecases::studio::files::{AbortOut, file_stream_abort};
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    let begin = |key: String| {
        let (d, ctx, body) = (w.d.clone(), w.ctx.clone(), bytes[..100].to_vec());
        async move {
            file_stream(
                &d,
                &ctx,
                part(&key, 1000, 0, 99),
                &mut jt_testkit::fakes::files::Chunks::of(&body),
            )
            .await
        }
    };
    for n in 0..5 {
        begin(format!("u{n}")).await.unwrap();
    }
    let e = begin("u5".into()).await.unwrap_err();
    assert_eq!(e.details["reason"], "too_many_uploads");
    let discarded = |discarded| AbortOut { discarded };
    // Another person's same key holds nothing of theirs: this one stays.
    assert_eq!(
        file_stream_abort(&w.d, &person(&w, 7), "u0").await.unwrap(),
        discarded(false)
    );
    assert_eq!(files.staged.lock().unwrap().len(), 5);
    assert_eq!(
        file_stream_abort(&w.d, &w.ctx, "u0").await.unwrap(),
        discarded(true)
    );
    assert_eq!(files.staged.lock().unwrap().len(), 4);
    assert_eq!(
        file_stream(&w.d, &w.ctx, ask("u0", 1000), &mut Untouched)
            .await
            .unwrap(),
        received(0, 1000)
    );
    assert_eq!(
        file_stream_abort(&w.d, &w.ctx, "u0").await.unwrap(),
        discarded(false)
    );
    // Its slot is free again.
    begin("u5".into()).await.unwrap();
    // A finished file stays.
    let file = file_stream(
        &w.d,
        &w.ctx,
        part("u1", 1000, 100, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[100..]),
    )
    .await
    .map(finished)
    .unwrap();
    assert_eq!(
        file_stream_abort(&w.d, &w.ctx, "u1").await.unwrap(),
        discarded(false)
    );
    assert_eq!(w.d.files.read(w.f.ws, file.id).await.unwrap().bytes, bytes);
    // A key is required.
    let e = file_stream_abort(&w.d, &w.ctx, " ").await.unwrap_err();
    assert_eq!(e.details["field"], "request_key");
}

/// A streamed request takes one of its workspace's stream turns while its body is read: with one
/// turn, another person's part, and a whole file, wait for it and are answered
/// `upload_turns_taken` once none comes in time; a question reads no body and takes none.
#[tokio::test]
async fn a_stream_takes_a_turn_while_its_body_is_read() {
    use jt_app::usecases::devices::uploads::{UploadLimits, UploadTurns};
    let (mut w, files) = parts_world().await;
    w.d.device_uploads = Arc::new(UploadTurns::new(UploadLimits {
        stream_turns: 1,
        turn_wait: std::time::Duration::from_millis(50),
        ..UploadLimits::default()
    }));
    let bytes = movie(1000);
    let png = b"\x89PNG\r\n\x1a\nwhole".to_vec();
    let (let_go, gate) = tokio::sync::oneshot::channel();
    let mut gated = Gated {
        chunk: Some(bytes[..100].to_vec()),
        gate: Some(gate),
    };
    let holding = file_stream(&w.d, &w.ctx, part("a", 1000, 0, 99), &mut gated);
    let meanwhile = async {
        while files.writing.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        let other = file_stream(
            &w.d,
            &person(&w, 7),
            part("b", 1000, 0, 99),
            &mut jt_testkit::fakes::files::Chunks::of(&bytes[..100]),
        )
        .await
        .unwrap_err();
        let whole = file_stream(
            &w.d,
            &w.ctx,
            stream_input("c", "a.png", "image/png"),
            &mut jt_testkit::fakes::files::Chunks::of(&png),
        )
        .await
        .unwrap_err();
        let asked = file_stream(&w.d, &w.ctx, ask("a", 1000), &mut Untouched)
            .await
            .unwrap();
        let_go.send(()).unwrap();
        (other, whole, asked)
    };
    let (held, (other, whole, asked)) = tokio::join!(holding, meanwhile);
    assert_eq!(held.unwrap(), received(100, 1000));
    for e in [&other, &whole] {
        assert_eq!(
            (e.code, e.details["reason"].as_str()),
            (
                jt_app::error::ErrorCode::UpstreamUnavailable,
                Some("upload_turns_taken")
            ),
            "{e:?}"
        );
    }
    assert_eq!(asked, received(0, 1000));
    // Nothing of the refused part was begun.
    assert_eq!(files.staged.lock().unwrap().len(), 1);
    // Once let go, the turn is the next request's.
    file_stream(
        &w.d,
        &person(&w, 7),
        part("b", 1000, 0, 99),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..100]),
    )
    .await
    .unwrap();
}

/// `chunk` bytes every `every`, `left` in all, the first chunk starting with `head`: a client
/// sending steadily (a paused clock's test).
struct Steady {
    every: std::time::Duration,
    chunk: usize,
    left: usize,
    head: Option<Vec<u8>>,
}
#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Steady {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        if self.left == 0 {
            return Ok(None);
        }
        tokio::time::sleep(self.every).await;
        let mut chunk = self.head.take().unwrap_or_default();
        chunk.resize(self.chunk.min(self.left), 3);
        self.left -= chunk.len();
        Ok(Some(chunk))
    }
}

/// A body that sends nothing for a minute is refused `idle`; one that trickles slower than
/// 16 KiB/s on average is refused `too_slow` once its first two minutes are past, a whole file's as
/// a part's; a steady one above the floor lands, or, past half an hour, is refused `deadline`
/// (with a word to send smaller parts). Nothing of a refused one is kept.
#[tokio::test(start_paused = true)]
async fn a_streamed_request_is_bounded_in_time() {
    use jt_app::usecases::studio::files::{
        STREAM_DEADLINE, STREAM_IDLE, STREAM_RATE_FLOOR, STREAM_RATE_GRACE,
    };
    let (w, files) = parts_world().await;
    assert_eq!(
        (
            STREAM_IDLE.as_secs(),
            STREAM_DEADLINE.as_secs(),
            STREAM_RATE_FLOOR,
            STREAM_RATE_GRACE.as_secs()
        ),
        (60, 1800, 16 * 1024, 120)
    );
    let bytes = movie(1000);
    let reason = |e: &jt_app::error::AppError| {
        (
            e.code,
            e.details["field"].as_str().map(str::to_owned),
            e.details["reason"].as_str().map(str::to_owned),
        )
    };
    let bounded = |r: &str| {
        (
            jt_app::error::ErrorCode::Validation,
            Some("body".to_owned()),
            Some(r.to_owned()),
        )
    };
    // Nothing for 61 seconds.
    let started = tokio::time::Instant::now();
    let mut idle = Trickle {
        every: std::time::Duration::from_secs(61),
        chunks: [bytes[..100].to_vec()].into(),
    };
    let e = file_stream(&w.d, &w.ctx, part("idle", 1000, 0, 99), &mut idle)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), bounded("idle"));
    assert_eq!(started.elapsed().as_secs(), 60);
    // A byte every 50 seconds: never idle, but under the floor, cut off at its first byte past
    // the first two minutes.
    let started = tokio::time::Instant::now();
    let mut slow = Trickle {
        every: std::time::Duration::from_secs(50),
        chunks: bytes[..100].chunks(1).map(<[u8]>::to_vec).collect(),
    };
    let e = file_stream(&w.d, &w.ctx, part("slow", 1000, 0, 99), &mut slow)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), bounded("too_slow"));
    assert_eq!(e.details["min_bytes_per_second"], 16 * 1024);
    assert_eq!(started.elapsed().as_secs(), 150);
    // A whole file too.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(100, 1);
    let mut whole = Trickle {
        every: std::time::Duration::from_secs(50),
        chunks: png.chunks(1).map(<[u8]>::to_vec).collect(),
    };
    let e = file_stream(
        &w.d,
        &w.ctx,
        stream_input("whole", "a.png", "image/png"),
        &mut whole,
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), bounded("too_slow"));
    // 20 KiB a second, as a slow home uplink sends: a part of 2.5 MB lands, in over two minutes.
    let head = movie(64);
    let kib = 1024;
    let mut steady = Steady {
        every: std::time::Duration::from_secs(1),
        chunk: 20 * kib,
        left: 2560 * kib,
        head: Some(head.clone()),
    };
    let total = 3 * 1024 * kib as u64;
    let started = tokio::time::Instant::now();
    let out = file_stream(
        &w.d,
        &w.ctx,
        part("steady", total, 0, 2560 * kib as u64 - 1),
        &mut steady,
    )
    .await
    .unwrap();
    assert_eq!(out, received(2560 * kib as u64, total));
    assert_eq!(started.elapsed().as_secs(), 128);
    // At that rate a 40 MB part takes over half an hour: cut off at the deadline.
    let total = 100 * 1024 * kib as u64;
    let mut long = Steady {
        every: std::time::Duration::from_secs(1),
        chunk: 20 * kib,
        left: 40 * 1024 * kib,
        head: Some(head),
    };
    let started = tokio::time::Instant::now();
    let e = file_stream(
        &w.d,
        &w.ctx,
        part("long", total, 0, 40 * 1024 * kib as u64 - 1),
        &mut long,
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), bounded("deadline"));
    assert!(e.message.contains("send smaller parts"), "{}", e.message);
    assert_eq!(started.elapsed().as_secs(), 1800);
    // Only the steady part is held.
    let held: Vec<u64> = files
        .staged
        .lock()
        .unwrap()
        .values()
        .map(|(_, held)| held.len() as u64)
        .collect();
    assert_eq!(held, vec![2560 * kib as u64]);
    assert!(files.files.lock().unwrap().is_empty());
}

/// An MP4 whose major brand is QuickTime's is a QuickTime movie, whatever else it lists: refused
/// as an MP4 coming in (uploaded, streamed, or as a first part), while a file stored before is
/// read as it was; sent as what it is, it is stored.
#[tokio::test]
async fn an_mp4_whose_major_brand_is_quicktimes_is_refused_coming_in() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use jt_app::usecases::studio::files::QUICKTIME;
    let (w, files) = parts_world().await;
    let mut mov = ftyp(b"qt  ", &[*b"isom", *b"qt  "]);
    mov.resize(5000, 7);
    let media = |e: jt_app::error::AppError| (e.code, e.details["field"].clone());
    let invalid = (jt_app::error::ErrorCode::Validation, json!("media"));
    // Its `ftyp` box in the 64-bit size form (size 1, then the size in eight bytes) is read the
    // same: a QuickTime major brand is refused as an MP4, an MP4 one taken.
    let large = |major: &[u8; 4]| {
        let mut bytes = [0, 0, 0, 1].to_vec();
        bytes.extend_from_slice(b"ftyp");
        bytes.extend_from_slice(&32u64.to_be_bytes());
        bytes.extend_from_slice(major);
        bytes.extend_from_slice(b"\0\0\0\0isomqt  ");
        bytes.resize(5000, 7);
        bytes
    };
    for (major, refused) in [(b"qt  ", true), (b"isom", false)] {
        let input = serde_json::from_value(json!({
            "request_key": format!("large-{}", refused), "filename":"a.mp4", "mime":"video/mp4",
            "content":{"kind":"bytes_base64","data":STANDARD.encode(large(major))}
        }))
        .unwrap();
        let out = file_upload(&w.d, &w.ctx, input).await;
        assert_eq!(out.is_err(), refused, "{out:?}");
        if let Err(e) = out {
            assert_eq!(media(e), invalid);
        }
    }
    files.files.lock().unwrap().clear();
    let input = serde_json::from_value(json!({
        "request_key":"mp4", "filename":"a.mp4", "mime":"video/mp4",
        "content":{"kind":"bytes_base64","data":STANDARD.encode(&mov)}
    }))
    .unwrap();
    assert_eq!(
        media(file_upload(&w.d, &w.ctx, input).await.unwrap_err()),
        invalid
    );
    let e = file_stream(
        &w.d,
        &w.ctx,
        stream_input("whole", "a.mp4", "video/mp4"),
        &mut jt_testkit::fakes::files::Chunks::of(&mov),
    )
    .await
    .unwrap_err();
    assert_eq!(media(e), invalid);
    let first = FileStreamInput {
        content_range: Some("bytes 0-4095/5000".into()),
        ..stream_input("first", "a.mp4", "video/mp4")
    };
    let e = file_stream(
        &w.d,
        &w.ctx,
        first,
        &mut jt_testkit::fakes::files::Chunks::of(&mov[..4096]),
    )
    .await
    .unwrap_err();
    assert_eq!(media(e), invalid);
    assert!(files.staged.lock().unwrap().is_empty());
    assert!(files.files.lock().unwrap().is_empty());
    // Stored before this rule, it is read as it was.
    assert!(
        validate_upload(&MediaUpload {
            bytes: mov.clone(),
            mime: "video/mp4".into(),
            filename: "a.mp4".into(),
        })
        .is_ok()
    );
    // As a QuickTime movie, it is one.
    let file = file_stream(
        &w.d,
        &w.ctx,
        stream_input("mov", "a.mov", QUICKTIME),
        &mut jt_testkit::fakes::files::Chunks::of(&mov),
    )
    .await
    .map(finished)
    .unwrap();
    assert_eq!(file.mime, QUICKTIME);
}

/// A first part that holds the file's first 4 KiB is refused by them when they are not of the
/// type named: before a byte is staged, and its body not read past them. Of its type, it is
/// staged.
#[tokio::test]
async fn a_first_part_of_another_type_is_refused_before_a_byte_is_kept() {
    let (w, files) = parts_world().await;
    let named = |key: &str| FileStreamInput {
        content_range: Some("bytes 0-8191/20000".into()),
        ..stream_input(key, "a.png", "image/png")
    };
    let kib = |bytes: &[u8]| Counted {
        chunks: bytes.chunks(1024).map(<[u8]>::to_vec).collect(),
        taken: 0,
    };
    let not_png = vec![0u8; 8192];
    let mut source = kib(&not_png);
    let e = file_stream(&w.d, &w.ctx, named("other"), &mut source)
        .await
        .unwrap_err();
    assert_eq!(
        (e.code, e.details["field"].as_str()),
        (jt_app::error::ErrorCode::Validation, Some("media"))
    );
    assert_eq!(source.taken, 4);
    assert!(files.staged.lock().unwrap().is_empty());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(8192, 0);
    let mut source = kib(&png);
    assert_eq!(
        file_stream(&w.d, &w.ctx, named("png"), &mut source)
            .await
            .unwrap(),
        received(8192, 20000)
    );
}

/// A finished upload's receipt answers its person alone: another person sending under the same
/// key, a whole file or a question, is refused and never handed the file.
#[tokio::test]
async fn a_finished_upload_answers_only_its_person() {
    let (w, _) = parts_world().await;
    let png = b"\x89PNG\r\n\x1a\nmine".to_vec();
    let file = file_stream(
        &w.d,
        &w.ctx,
        stream_input("mine", "a.png", "image/png"),
        &mut jt_testkit::fakes::files::Chunks::of(&png),
    )
    .await
    .map(finished)
    .unwrap();
    let asked = FileStreamInput {
        content_range: Some(format!("bytes */{}", png.len())),
        ..stream_input("mine", "a.png", "image/png")
    };
    for input in [stream_input("mine", "a.png", "image/png"), asked.clone()] {
        let e = file_stream(&w.d, &person(&w, 7), input, &mut Untouched)
            .await
            .unwrap_err();
        assert_eq!(e.code, jt_app::error::ErrorCode::Conflict, "{e:?}");
        assert!(!e.to_string().contains(&file.id.to_string()));
    }
    for input in [stream_input("mine", "a.png", "image/png"), asked] {
        let again = file_stream(&w.d, &w.ctx, input, &mut Untouched)
            .await
            .map(finished)
            .unwrap();
        assert_eq!(again, file);
    }
}

/// The file cleanup job's sweep of stale staged uploads is best effort: one that cannot go now
/// (a part being written) stays for the next run, and the retention of stored files runs all the
/// same.
#[tokio::test]
async fn a_staged_upload_never_stops_the_cleanup() {
    use jt_app::usecases::studio::files::upload_id;
    let (mut w, f, files) = uploaded_in().await;
    publish(&w, FIXED_NOW, "first").await;
    let bytes = movie(1000);
    file_stream(
        &w.d,
        &w.ctx,
        part("stale", 1000, 0, 99),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..100]),
    )
    .await
    .unwrap();
    let key = (w.f.ws, upload_id(w.f.ws, user(&w), "stale"));
    files.writing.lock().unwrap().insert(key);
    w.d.clock = Arc::new(FixedClock(FIXED_NOW + Duration::days(32)));
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 1);
    assert!(w.d.files.read(w.f.ws, f.id).await.is_err());
    assert_eq!(files.staged.lock().unwrap().len(), 1);
    // Next time it goes.
    files.writing.lock().unwrap().remove(&key);
    assert_eq!(cleanup_files(&w.d, w.f.ws).await.unwrap(), 0);
    assert!(files.staged.lock().unwrap().is_empty());
}

/// A promoted file is adopted only as the file it is: after A's record failed, B sent under the
/// same key (another total, name or type), or a question about it, is `upload_changed` naming A,
/// and A is bound to no other name; A's own last part again adopts it.
#[tokio::test]
async fn a_promoted_file_is_adopted_only_as_the_file_it_is() {
    use jt_app::error::ErrorCode::Conflict;
    use jt_app::usecases::studio::files::{promoted_id, upload_id};
    let (w, files) = parts_world().await;
    let bytes = movie(1000);
    file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 0, 599),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[..600]),
    )
    .await
    .unwrap();
    files.fail_next_exists.store(true, Ordering::SeqCst);
    file_stream(
        &w.d,
        &w.ctx,
        part("k", 1000, 600, 999),
        &mut jt_testkit::fakes::files::Chunks::of(&bytes[600..]),
    )
    .await
    .unwrap_err();
    let a = promoted_id(upload_id(w.f.ws, user(&w), "k"));
    let other_name = |input: FileStreamInput| FileStreamInput {
        filename: "IMG_0009.MOV".into(),
        ..input
    };
    let other_type = |input: FileStreamInput| FileStreamInput {
        content_type: Some("video/mp4".into()),
        filename: "IMG_0002.mp4".into(),
        ..input
    };
    for input in [
        part("k", 2000, 0, 99),
        other_name(part("k", 1000, 0, 99)),
        other_type(part("k", 1000, 0, 99)),
        ask("k", 2000),
        other_name(ask("k", 1000)),
    ] {
        let e = file_stream(&w.d, &w.ctx, input, &mut Untouched)
            .await
            .unwrap_err();
        assert_eq!(refusal(&e), (Conflict, "upload_changed".into(), Some(1000)));
        assert_eq!(
            (&e.details["mime"], &e.details["filename"]),
            (&json!("video/quicktime"), &json!("IMG_0002.MOV"))
        );
    }
    // Recorded by no one, its bytes left for the orphan sweep.
    assert!(w.uow.snapshot().studio.files.iter().all(|f| f.id != a));
    assert_eq!(w.d.files.read(w.f.ws, a).await.unwrap().bytes, bytes);
    // A's own question adopts it.
    let file = file_stream(&w.d, &w.ctx, ask("k", 1000), &mut Untouched)
        .await
        .map(finished)
        .unwrap();
    assert_eq!(file.id, a);
    assert_eq!(uploads_recorded(&w, a), 1);
}

/// One person holds at most two of their workspace's stream turns at once: their third request
/// waits for one and is answered `upload_turns_taken`, while another person still gets a turn.
#[tokio::test]
async fn a_person_holds_at_most_two_stream_turns() {
    use jt_app::usecases::devices::uploads::{STREAM_TURNS_PER_PERSON, UploadLimits, UploadTurns};
    assert_eq!(STREAM_TURNS_PER_PERSON, 2);
    let (mut w, files) = parts_world().await;
    w.d.device_uploads = Arc::new(UploadTurns::new(UploadLimits {
        turn_wait: std::time::Duration::from_millis(50),
        ..UploadLimits::default()
    }));
    let bytes = movie(1000);
    let (go_a, gate_a) = tokio::sync::oneshot::channel();
    let (go_b, gate_b) = tokio::sync::oneshot::channel();
    let mut a = Gated {
        chunk: Some(bytes[..100].to_vec()),
        gate: Some(gate_a),
    };
    let mut b = Gated {
        chunk: Some(bytes[..100].to_vec()),
        gate: Some(gate_b),
    };
    let first = file_stream(&w.d, &w.ctx, part("a", 1000, 0, 99), &mut a);
    let second = file_stream(&w.d, &w.ctx, part("b", 1000, 0, 99), &mut b);
    let meanwhile = async {
        while files.writing.lock().unwrap().len() < 2 {
            tokio::task::yield_now().await;
        }
        let third = file_stream(
            &w.d,
            &w.ctx,
            part("c", 1000, 0, 99),
            &mut jt_testkit::fakes::files::Chunks::of(&bytes[..100]),
        )
        .await
        .unwrap_err();
        let theirs = file_stream(
            &w.d,
            &person(&w, 7),
            part("d", 1000, 0, 99),
            &mut jt_testkit::fakes::files::Chunks::of(&bytes[..100]),
        )
        .await
        .unwrap();
        go_a.send(()).unwrap();
        go_b.send(()).unwrap();
        (third, theirs)
    };
    let (x, y, (third, theirs)) = tokio::join!(first, second, meanwhile);
    assert_eq!(x.unwrap(), received(100, 1000));
    assert_eq!(y.unwrap(), received(100, 1000));
    assert_eq!(
        (third.code, third.details["reason"].as_str()),
        (
            jt_app::error::ErrorCode::UpstreamUnavailable,
            Some("upload_turns_taken")
        )
    );
    assert_eq!(theirs, received(100, 1000));
}

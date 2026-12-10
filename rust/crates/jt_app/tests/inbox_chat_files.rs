//! Files on every Meta chat channel (`usecases::inbox::media`, migration
//! `0061_chat_files_every_channel`), end to end over the fakes: what a customer sends and what the
//! business sends from its phone on Instagram, Messenger and WhatsApp is stored with a marker,
//! recorded, fetched (by the address an Instagram or Messenger event names, or by a WhatsApp media
//! id), checked by its bytes, listed and opened; a story mention keeps nothing; a message stored
//! before keeps its file on first view; erasure leaves no file and no address. Every name,
//! number, address and file here is invented.

mod support;

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{InboundEventDraft, Media};
use jt_app::ports::message_media::{
    MediaDirection, MediaKind, MediaLocator, MediaReason, MediaSource, MediaState, MessageMediaRow,
};
use jt_app::usecases::inbox::conversations::{self, MessagesInput};
use jt_app::usecases::inbox::erasure;
use jt_app::usecases::inbox::media::{self, Hand, MediaInput};
use jt_app::usecases::jobs;
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{ConnectorError, Credential, EventKind, InboundEvent, InboundEventId, Provider};
use jt_inbox::{Direction, Message, MessageId};
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{FIXED_NOW, ScriptedConnector, ScriptedRegistry, media_of};
use serde_json::{Value, json};
use support::*;
use time::Duration;
use time::format_description::well_known::Rfc3339;

/// The Instagram account of the fixtures, and its customer.
const IG_ACCOUNT: &str = "17841400000000001";
/// The Page of the Messenger fixtures.
const PAGE: &str = "1234567890";

struct T {
    w: World,
    meta: Arc<ScriptedConnector>,
    files: Arc<MemoryFiles>,
}

fn drafts(file: &str) -> Vec<InboundEventDraft> {
    let raw = std::fs::read(format!(
        "{}/tests/fixtures/meta/{file}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    jt_meta::webhook::parse(&raw)
        .unwrap()
        .into_iter()
        .map(|p| p.event)
        .collect()
}

async fn setup() -> T {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    let meta = Arc::new(ScriptedConnector::new(Provider::Meta));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(meta.clone()));
    let files = Arc::new(MemoryFiles::default());
    w.deps.files = files.clone();
    jt_app::usecases::modules::install(&w.deps, &w.owner_ctx, "inbox", Default::default())
        .await
        .unwrap();
    T { w, meta, files }
}

/// A verified capability of `kind` on account `account`, with a credential of its kind.
async fn capability(t: &T, kind: &str, account: &str) -> CapabilityId {
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        t.w.ws,
        NewCapability {
            kind_key: kind.into(),
            name: "Atölye".into(),
            ..Default::default()
        },
        FIXED_NOW - Duration::days(2),
    )
    .unwrap();
    cap.external_id = Some(account.into());
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(FIXED_NOW - Duration::days(1));
    let cred = match kind {
        "whatsapp_cloud" => Credential::WhatsAppCloud {
            phone_number_id: account.into(),
            token: "private-token".into(),
            waba_id: None,
            expires_at: None,
        },
        "messenger" => Credential::PageToken {
            page_id: account.into(),
            token: "private-token".into(),
        },
        _ => Credential::OAuth {
            access_token: "private-token".into(),
            refresh_token: None,
            expires_at: None,
            scopes: vec!["instagram_business_manage_messages".into()],
        },
    };
    let sealed =
        t.w.deps
            .seal
            .seal(t.w.ws, &serde_json::to_vec(&cred).unwrap())
            .unwrap();
    let id = cap.id;
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.commit().await.unwrap();
    id
}

/// Stores `draft` on `cap`, received at `tick` seconds after the fixed time.
async fn put(t: &T, cap: CapabilityId, mut draft: InboundEventDraft, tick: i64) {
    let received = FIXED_NOW + Duration::seconds(tick);
    draft.payload["occurred_at"] = json!(received.format(&Rfc3339).unwrap());
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    r.inbound_events()
        .insert_if_new(
            InboundEvent {
                id: InboundEventId::new_v7(),
                workspace_id: t.w.ws,
                capability_id: Some(cap),
                provider: Provider::Meta,
                external_id: draft.external_id,
                kind: draft.kind,
                payload: draft.payload,
                received_at: received,
                processed_at: None,
            },
            None,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
}

/// Stores every event of fixture `file` on `cap` (one second apart) and consumes them.
async fn deliver(t: &T, cap: CapabilityId, file: &str) {
    for (i, draft) in drafts(file).into_iter().enumerate() {
        put(t, cap, draft, i as i64).await;
    }
    consume(t).await;
}

async fn consume(t: &T) {
    let report = jobs::run_inbox_consume(&t.w.deps, FIXED_NOW + Duration::minutes(1)).await;
    assert_eq!(report.failed, 0, "{report:?}");
}

fn message(t: &T, external: &str) -> Message {
    t.w.uow
        .snapshot()
        .inbox
        .messages
        .into_iter()
        .find(|m| m.external_id.as_deref() == Some(external))
        .unwrap_or_else(|| panic!("no message {external}"))
}

fn rows_of(t: &T, external: &str) -> Vec<MessageMediaRow> {
    let id = message(t, external).id;
    let mut rows: Vec<_> = media_of(&t.w.uow.snapshot(), t.w.ws)
        .into_iter()
        .filter(|r| r.message_id == id)
        .collect();
    rows.sort_by_key(|r| r.position);
    rows
}

fn all_rows(t: &T) -> Vec<MessageMediaRow> {
    media_of(&t.w.uow.snapshot(), t.w.ws)
}

async fn job(t: &T, minutes: i64) -> jobs::JobReport {
    jobs::run_inbox_media(&t.w.deps, FIXED_NOW + Duration::minutes(minutes)).await
}

fn media(mime: &str, data: &[u8]) -> Media {
    Media {
        mime: mime.into(),
        data: data.to_vec(),
    }
}

/// A JPEG's first bytes with a frame header naming 640x480 pixels; the rest is invented.
fn jpeg() -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, b'J', b'F'];
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80]);
    out.extend_from_slice(b"INVENTED-PIXELS");
    out
}

/// An Ogg/Opus voice message's first bytes, then invented sound.
const OGG: &[u8] = b"OggS\x00\x02INVENTED-VOICE";

/// An MP4 video's `ftyp` box, then invented frames.
fn mp4() -> Vec<u8> {
    let mut out = 24u32.to_be_bytes().to_vec();
    out.extend_from_slice(b"ftypisom\x00\x00\x02\x00isommp42");
    out.extend_from_slice(b"\x00\x00\x00\x08freeINVENTED-FRAMES");
    out
}

/// The conversation's messages as the panel lists them.
async fn listed(t: &T, external: &str) -> Value {
    let conversation = message(t, external).conversation_id;
    let page = conversations::messages(
        &t.w.deps,
        &t.w.owner_ctx,
        conversation,
        MessagesInput {
            cursor: None,
            limit: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let item = page
        .items
        .iter()
        .find(|m| m.message.external_id.as_deref() == Some(external))
        .unwrap();
    serde_json::to_value(item).unwrap()
}

#[tokio::test]
async fn an_instagram_dm_keeps_every_file_with_a_marker_and_a_story_mention_keeps_none() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments").await;
    // Nothing was fetched while the messages were consumed.
    assert!(t.meta.webhook_media_calls().is_empty());
    assert!(t.meta.media_calls().is_empty());
    for (mid, body) in [
        ("aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP", "[image]"),
        ("aWdfZAG1faXRlbTpURVNULUlHLVZPSUNF", "[audio]"),
        (
            "aWdfZAG1faXRlbTpURVNULUlHLVZJREVP",
            "[video]\nBunun gibi olsun",
        ),
        ("aWdfZAG1faXRlbTpURVNULUlHLVNUT1JZ", "[story mention]"),
        (
            "aWdfZAG1faXRlbTpURVNULUlHLVJFUExZ",
            "[story reply]\nBu ne kadar?",
        ),
        (
            "aWdfZAG1faXRlbTpURVNULUlHLVBPU1Q=",
            "[shared post: Yeni sezon vazolar]",
        ),
        ("aWdfZAG1faXRlbTpURVNULUlHLVJFRUw=", "[reel: Atölyeden]"),
        ("aWdfZAG1faXRlbTpURVNULUlHLVVOU1VQ", "[unsupported]"),
        ("aWdfZAG1faXRlbTpURVNULUlHLU9OQ0U=", "[unsupported]"),
        ("aWdfZAG1faXRlbTpURVNULUlHLUVDSE8tUEhPVE8=", "[image]"),
    ] {
        assert_eq!(message(&t, mid).body, body, "{mid}");
    }
    // The photo: one row, found by its event's address, no media id, nothing copied.
    let photo = rows_of(&t, "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP");
    assert_eq!(photo.len(), 1);
    let p = &photo[0];
    assert_eq!(
        (
            p.kind,
            p.direction,
            p.source,
            p.locator,
            p.state,
            p.position
        ),
        (
            MediaKind::Image,
            MediaDirection::Inbound,
            MediaSource::Provider,
            MediaLocator::Event,
            MediaState::Pending,
            0
        )
    );
    assert_eq!(p.provider_media_id, None);
    assert!(
        !format!("{p:?}").contains("lookaside"),
        "no address on the row"
    );
    // A video and a photo in one message: two rows, in order.
    let both: Vec<_> = rows_of(&t, "aWdfZAG1faXRlbTpURVNULUlHLVZJREVP")
        .iter()
        .map(|r| (r.position, r.kind))
        .collect();
    assert_eq!(both, [(0, MediaKind::Video), (1, MediaKind::Image)]);
    assert_eq!(
        rows_of(&t, "aWdfZAG1faXRlbTpURVNULUlHLVZPSUNF")[0].kind,
        MediaKind::Audio
    );
    // A shared post and a reel keep what their address serves; a story, its reply, a view-once
    // message and an unsupported one keep nothing.
    assert_eq!(
        rows_of(&t, "aWdfZAG1faXRlbTpURVNULUlHLVBPU1Q=")[0].kind,
        MediaKind::Image
    );
    assert_eq!(
        rows_of(&t, "aWdfZAG1faXRlbTpURVNULUlHLVJFRUw=")[0].kind,
        MediaKind::Video
    );
    for mid in [
        "aWdfZAG1faXRlbTpURVNULUlHLVNUT1JZ",
        "aWdfZAG1faXRlbTpURVNULUlHLVJFUExZ",
        "aWdfZAG1faXRlbTpURVNULUlHLVVOU1VQ",
        "aWdfZAG1faXRlbTpURVNULUlHLU9OQ0U=",
    ] {
        assert!(rows_of(&t, mid).is_empty(), "{mid}");
    }
    // What the business sent from the Instagram app: an outbound file from the provider.
    let echo = rows_of(&t, "aWdfZAG1faXRlbTpURVNULUlHLUVDSE8tUEhPVE8=");
    assert_eq!(
        (echo[0].direction, echo[0].source, echo[0].locator),
        (
            MediaDirection::Outbound,
            MediaSource::Provider,
            MediaLocator::Event
        )
    );
    assert_eq!(
        message(&t, "aWdfZAG1faXRlbTpURVNULUlHLUVDSE8tUEhPVE8=").direction,
        Direction::Outbound
    );
    // The same deliveries again record nothing more.
    let before = all_rows(&t).len();
    deliver(&t, ig, "instagram_attachments").await;
    assert_eq!(all_rows(&t).len(), before);
}

#[tokio::test]
async fn the_job_fetches_a_direct_messages_file_by_its_events_address_and_checks_its_bytes() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments").await;
    let photo_mid = "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP";
    let voice_mid = "aWdfZAG1faXRlbTpURVNULUlHLVZPSUNF";
    // Oldest first: the photo, then the voice message; the rest fail as the script runs dry.
    t.meta
        .push_webhook_media(Ok(Some(media("image/jpeg", &jpeg()))));
    t.meta
        .push_webhook_media(Ok(Some(media("audio/mpeg", OGG))));
    // The video says it is a video and is a page of HTML: never trusted.
    t.meta
        .push_webhook_media(Ok(Some(media("video/mp4", b"<html><script>x</script>"))));
    job(&t, 1).await;
    let calls = t.meta.webhook_media_calls();
    assert_eq!(calls[0].kind, "instagram_dm");
    assert_eq!(
        calls[0].url,
        "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=17900000000000001&signature=INVENTED-SIGNATURE"
    );
    assert_eq!(calls[0].message_id, photo_mid);
    assert_eq!(calls[0].index, 0);
    assert_eq!(calls[0].max_bytes, media::MAX_CHAT_IMAGE_BYTES as usize);
    assert_eq!(calls[1].message_id, voice_mid);
    assert_eq!(calls[1].max_bytes, media::MAX_AUDIO_BYTES as usize);
    // The story mention's address is never asked for.
    assert!(
        calls
            .iter()
            .all(|c| !c.url.contains("17900000000000005") && !c.url.contains("17900000000000006"))
    );
    let photo = &rows_of(&t, photo_mid)[0];
    assert_eq!(photo.state, MediaState::Stored);
    assert_eq!(photo.mime.as_deref(), Some("image/jpeg"));
    assert_eq!((photo.width, photo.height), (Some(640), Some(480)));
    let voice = &rows_of(&t, voice_mid)[0];
    assert_eq!(voice.state, MediaState::Stored);
    // Its type is its bytes', not what the download called it (which stays the declared one).
    assert_eq!(voice.mime.as_deref(), Some("audio/ogg"));
    assert_eq!(voice.declared_mime, "audio/mpeg");
    let stored = t.files.files.lock().unwrap().clone();
    let kept = &stored[&(t.w.ws, voice.file_id.unwrap())];
    assert_eq!(kept.mime, "audio/ogg");
    let video = &rows_of(&t, "aWdfZAG1faXRlbTpURVNULUlHLVZJREVP")[0];
    assert_eq!(
        (video.state, video.reason),
        (MediaState::Failed, Some(MediaReason::NotAllowed))
    );
    // Listed on its message as an audio, and opened as an inline address that can be sought.
    let view = listed(&t, voice_mid).await;
    assert_eq!(view["attachments"][0]["kind"], "audio");
    assert_eq!(view["attachments"][0]["mime"], "audio/ogg");
    let opened = media::open(
        &t.w.deps,
        &t.w.owner_ctx,
        message(&t, voice_mid).id,
        MediaInput::default(),
        Hand::Content,
    )
    .await
    .unwrap();
    assert!(opened.image.is_none());
    assert_eq!(
        opened.url.as_deref(),
        Some(
            format!(
                "https://files.example.com/files/{}?purpose=preview",
                voice.file_id.unwrap()
            )
            .as_str()
        )
    );
    // No address, media id or token in a log-shaped place: the ledger names the kind only.
    let entries = t.w.entries("inbox.media.opened");
    let text = serde_json::to_string(&entries[0].payload).unwrap();
    assert!(text.contains("\"audio\""), "{text}");
    assert!(
        !text.contains("lookaside") && !text.contains(voice_mid),
        "{text}"
    );
}

#[tokio::test]
async fn an_address_that_no_longer_serves_the_file_ends_expired_and_says_a_file_was_there() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    let draft = drafts("instagram_attachments").remove(0);
    put(&t, ig, draft, 0).await;
    consume(&t).await;
    t.meta.push_webhook_media(Err(ConnectorError::permanent(
        "the media file is no longer served",
    )));
    job(&t, 1).await;
    let mid = "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP";
    let row = &rows_of(&t, mid)[0];
    assert_eq!(
        (row.state, row.reason),
        (MediaState::Failed, Some(MediaReason::Expired))
    );
    let view = listed(&t, mid).await;
    assert_eq!(view["body"], "[image]");
    assert_eq!(view["attachments"][0]["state"], "failed");
    assert_eq!(view["attachments"][0]["reason"], "expired");
}

#[tokio::test]
async fn messenger_files_stickers_and_links_are_read_as_instagrams_are() {
    let t = setup().await;
    let page = capability(&t, "messenger", PAGE).await;
    deliver(&t, page, "messenger_attachments").await;
    for (mid, body) in [
        ("m_TEST-PHOTO-1", "[image]"),
        ("m_TEST-STICKER-1", "[sticker]"),
        ("m_TEST-AUDIO-1", "[audio]"),
        ("m_TEST-FILE-1", "[document]\nTeklif ekte"),
        ("m_TEST-VIDEO-1", "[video]"),
        (
            "m_TEST-LINK-1",
            "[link: Ürün sayfası]\nhttps://example.invalid/urun",
        ),
        ("m_TEST-ECHO-PHOTO-1", "[image]"),
    ] {
        assert_eq!(message(&t, mid).body, body, "{mid}");
    }
    assert_eq!(rows_of(&t, "m_TEST-STICKER-1")[0].kind, MediaKind::Image);
    assert_eq!(rows_of(&t, "m_TEST-FILE-1")[0].kind, MediaKind::Document);
    assert!(rows_of(&t, "m_TEST-LINK-1").is_empty());
    assert_eq!(
        rows_of(&t, "m_TEST-ECHO-PHOTO-1")[0].direction,
        MediaDirection::Outbound
    );
    // A Messenger file is fetched as the Page's.
    t.meta
        .push_webhook_media(Ok(Some(media("image/jpeg", &jpeg()))));
    job(&t, 1).await;
    assert_eq!(t.meta.webhook_media_calls()[0].kind, "messenger");
    assert_eq!(rows_of(&t, "m_TEST-PHOTO-1")[0].state, MediaState::Stored);
}

#[tokio::test]
async fn whatsapp_voice_video_sticker_and_the_business_apps_files_are_kept() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", "5555555555").await;
    deliver(&t, wa, "whatsapp_media").await;
    assert_eq!(message(&t, "wamid.TEST-VOICE-1").body, "[audio]");
    assert_eq!(
        message(&t, "wamid.TEST-VIDEO-1").body,
        "[video]\nŞöyle bir şey"
    );
    assert_eq!(message(&t, "wamid.TEST-STICKER-1").body, "[sticker]");
    assert_eq!(
        message(&t, "wamid.TEST-ECHO-PHOTO-1").body,
        "[image]\nHazır"
    );
    assert_eq!(
        message(&t, "wamid.TEST-ECHO-DOC-1").body,
        "[document: fatura.pdf]"
    );
    for (wamid, kind, media_id, direction) in [
        (
            "wamid.TEST-VOICE-1",
            MediaKind::Audio,
            "1500000000000101",
            MediaDirection::Inbound,
        ),
        (
            "wamid.TEST-VIDEO-1",
            MediaKind::Video,
            "1500000000000102",
            MediaDirection::Inbound,
        ),
        (
            "wamid.TEST-STICKER-1",
            MediaKind::Image,
            "1500000000000103",
            MediaDirection::Inbound,
        ),
        (
            "wamid.TEST-ECHO-PHOTO-1",
            MediaKind::Image,
            "1500000000000104",
            MediaDirection::Outbound,
        ),
        (
            "wamid.TEST-ECHO-DOC-1",
            MediaKind::Document,
            "1500000000000105",
            MediaDirection::Outbound,
        ),
    ] {
        let rows = rows_of(&t, wamid);
        assert_eq!(rows.len(), 1, "{wamid}");
        let r = &rows[0];
        assert_eq!(
            (
                r.kind,
                r.locator,
                r.source,
                r.direction,
                r.provider_media_id.as_deref()
            ),
            (
                kind,
                MediaLocator::MediaId,
                MediaSource::Provider,
                direction,
                Some(media_id)
            ),
            "{wamid}"
        );
    }
    t.meta.push_media(Ok(Some(media("audio/ogg", OGG))));
    t.meta.push_media(Ok(Some(media("video/mp4", &mp4()))));
    job(&t, 1).await;
    assert_eq!(
        t.meta.media_calls()[..2],
        [
            (
                "1500000000000101".to_owned(),
                media::MAX_AUDIO_BYTES as usize
            ),
            (
                "1500000000000102".to_owned(),
                media::MAX_VIDEO_BYTES as usize
            ),
        ]
    );
    let video = &rows_of(&t, "wamid.TEST-VIDEO-1")[0];
    assert_eq!(video.mime.as_deref(), Some("video/mp4"));
    let view = listed(&t, "wamid.TEST-VIDEO-1").await;
    assert_eq!(view["attachments"][0]["kind"], "video");
    // An agent is handed a video's facts and an address, never its bytes.
    let agent = t.w.agent(&["inbox.work"]).await;
    let opened = media::open(
        &t.w.deps,
        &agent,
        message(&t, "wamid.TEST-VIDEO-1").id,
        MediaInput::default(),
        Hand::Content,
    )
    .await
    .unwrap();
    assert!(opened.image.is_none());
    assert!(opened.url.unwrap().ends_with("?purpose=preview"));
}

#[tokio::test]
async fn another_workspace_cannot_open_a_voice_message() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", "5555555555").await;
    deliver(&t, wa, "whatsapp_media").await;
    t.meta.push_media(Ok(Some(media("audio/ogg", OGG))));
    job(&t, 1).await;
    let voice = message(&t, "wamid.TEST-VOICE-1").id;
    let (_, other_ctx) = t.w.other_workspace().await;
    let e = media::open(
        &t.w.deps,
        &other_ctx,
        voice,
        MediaInput::default(),
        Hand::Address,
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::NotFound);
}

#[tokio::test]
async fn erasure_leaves_no_file_and_no_address_behind() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments").await;
    // The photo is kept; the rest still waits when the person is erased.
    t.meta
        .push_webhook_media(Ok(Some(media("image/jpeg", &jpeg()))));
    t.meta
        .push_webhook_media(Err(ConnectorError::transient("down")));
    job(&t, 1).await;
    assert_eq!(t.files.files.lock().unwrap().len(), 1);
    let person = t.w.uow.snapshot().inbox.conversations[0].person_id;
    erasure::erase(
        &t.w.deps,
        &t.w.owner_ctx,
        person,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    assert!(t.files.files.lock().unwrap().is_empty());
    for r in all_rows(&t) {
        assert_eq!(
            (r.state, r.reason, r.file_id),
            (MediaState::Deleted, Some(MediaReason::Erased), None)
        );
    }
    // The events keep no address of a file: the person's erasure masked them.
    for e in t.w.uow.snapshot().inbound_events {
        let text = e.event.payload.to_string();
        assert!(
            !text.contains("lookaside") && !text.contains("cdninstagram"),
            "{text}"
        );
    }
    // Nothing is fetched afterwards.
    let calls = t.meta.webhook_media_calls().len();
    let report = job(&t, 600).await;
    assert_eq!(report.touched, 0, "{report:?}");
    assert_eq!(t.meta.webhook_media_calls().len(), calls);
}

#[tokio::test]
async fn a_direct_message_stored_before_gets_its_marker_and_its_file_on_first_view() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    let draft = drafts("instagram_attachments").remove(0);
    put(&t, ig, draft, 0).await;
    consume(&t).await;
    let mid = "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP";
    // As this release found it: stored with no text, and no row.
    let id: MessageId = message(&t, mid).id;
    t.w.uow.edit(|s| {
        s.message_media.clear();
        for m in s.inbox.messages.iter_mut().filter(|m| m.id == id) {
            m.body = String::new();
        }
    });
    let view = listed(&t, mid).await;
    assert_eq!(view["body"], "[image]");
    assert_eq!(view["attachments"][0]["state"], "pending");
    assert_eq!(view["attachments"][0]["kind"], "image");
    assert_eq!(message(&t, mid).body, "[image]");
    // A second view changes nothing more.
    listed(&t, mid).await;
    assert_eq!(all_rows(&t).len(), 1);
    // A message that has text is never rewritten.
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    assert!(!r.messages().fill_blank_body(id, "[audio]").await.unwrap());
    drop(r);
    assert_eq!(message(&t, mid).body, "[image]");
    t.meta
        .push_webhook_media(Ok(Some(media("image/jpeg", &jpeg()))));
    job(&t, 1).await;
    assert_eq!(rows_of(&t, mid)[0].state, MediaState::Stored);
}

/// Erases the person of the workspace's only conversation, as the panel does.
async fn erase_the_person(t: &T) {
    let person = t.w.uow.snapshot().inbox.conversations[0].person_id;
    erasure::erase(
        &t.w.deps,
        &t.w.owner_ctx,
        person,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
}

/// The events the person's erasure masked carry no flag of their own (only an event arriving
/// after it is flagged): a row still pending against one (one recorded in a race with the
/// erasure) is given up without asking the provider anything, Graph included.
#[tokio::test]
async fn a_file_whose_event_was_erased_is_given_up_without_a_fetch() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    let draft = drafts("instagram_attachments").remove(0);
    put(&t, ig, draft, 0).await;
    consume(&t).await;
    erase_the_person(&t).await;
    // The erasure masked the event as it does (the person's id written in, no flag).
    let event = t.w.uow.snapshot().inbound_events[0].event.payload.clone();
    assert!(event.get("person_id").is_some());
    assert_eq!(event.get("erased_identity"), None);
    // As if the row had been recorded once more, in a race with the erasure.
    t.w.uow.edit(|s| {
        for (_, r) in s.message_media.iter_mut() {
            r.state = MediaState::Pending;
            r.reason = None;
            r.deleted_at = None;
        }
    });
    job(&t, 1).await;
    assert!(t.meta.webhook_media_calls().is_empty());
    let row = &all_rows(&t)[0];
    assert_eq!(
        (row.state, row.reason),
        (MediaState::Failed, Some(MediaReason::Expired))
    );
}

/// After a person's erasure, reading their conversation changes nothing: no message gets a
/// marker back (a story mention, a story reply, an attachment), no row is recorded, no body is
/// written, and the job fetches nothing.
#[tokio::test]
async fn an_erased_persons_conversation_is_read_without_writing_or_fetching_anything() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments").await;
    erase_the_person(&t).await;
    let before = t.w.uow.snapshot();
    let story = "aWdfZAG1faXRlbTpURVNULUlHLVNUT1JZ";
    for _ in 0..2 {
        let view = listed(&t, story).await;
        assert_eq!(view["body"], "");
    }
    let after = t.w.uow.snapshot();
    assert!(after.inbox.messages.iter().all(|m| m.body.is_empty()));
    assert_eq!(after.inbox.messages, before.inbox.messages);
    assert_eq!(media_of(&after, t.w.ws), media_of(&before, t.w.ws));
    let report = job(&t, 600).await;
    assert_eq!(report.touched, 0, "{report:?}");
    assert!(t.meta.webhook_media_calls().is_empty());
}

/// The same for a WhatsApp customer: a voice message and a button reply (whose masked text is
/// empty) are left with no text.
#[tokio::test]
async fn an_erased_whatsapp_customers_messages_stay_without_text() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", "5555555555").await;
    deliver(&t, wa, "whatsapp_media").await;
    let mut button = drafts("whatsapp_messages").remove(0);
    let m = &mut button.payload["message"];
    m["id"] = json!("wamid.TEST-BUTTON-1");
    m["type"] = json!("button");
    m.as_object_mut().unwrap().remove("text");
    m["button"] = json!({"text": "Evet", "payload": "yes"});
    button.external_id = "wamid.TEST-BUTTON-1".into();
    put(&t, wa, button, 10).await;
    consume(&t).await;
    assert_eq!(message(&t, "wamid.TEST-BUTTON-1").body, "Evet");
    erase_the_person(&t).await;
    let before = t.w.uow.snapshot();
    listed(&t, "wamid.TEST-VOICE-1").await;
    let after = t.w.uow.snapshot();
    assert!(after.inbox.messages.iter().all(|m| m.body.is_empty()));
    assert_eq!(after.inbox.messages, before.inbox.messages);
    assert_eq!(media_of(&after, t.w.ws), media_of(&before, t.w.ws));
}

/// A file whose last attempt was counted but not settled (the store refused its bytes) is given
/// up on the next turn, never fetched again.
#[tokio::test]
async fn a_file_whose_last_attempt_failed_after_the_fetch_is_given_up_not_fetched_forever() {
    let mut t = setup().await;
    t.w.deps.files = Arc::new(RefusingFiles);
    let wa = capability(&t, "whatsapp_cloud", "5555555555").await;
    let voice = drafts("whatsapp_media").remove(0);
    put(&t, wa, voice, 0).await;
    consume(&t).await;
    for minute in [1, 2, 12, 72, 432, 900, 901, 902] {
        t.meta.push_media(Ok(Some(media("audio/ogg", OGG))));
        let _ = job(&t, minute).await;
    }
    assert_eq!(t.meta.media_calls().len(), media::MAX_ATTEMPTS as usize);
    let row = &all_rows(&t)[0];
    assert_eq!(
        (row.state, row.reason, row.attempts),
        (
            MediaState::Failed,
            Some(MediaReason::Unavailable),
            media::MAX_ATTEMPTS
        )
    );
}

/// A file store that refuses every file, as one out of space does.
struct RefusingFiles;

#[async_trait::async_trait]
impl jt_app::ports::files::FileStore for RefusingFiles {
    async fn probe(&self) -> Result<(), jt_app::error::AppError> {
        Ok(())
    }
    async fn put(
        &self,
        _: jt_tenancy::WorkspaceId,
        _: jt_studio::FileId,
        _: jt_app::ports::connectors::MediaUpload,
    ) -> Result<jt_app::ports::files::StoredFile, jt_app::error::AppError> {
        Err(jt_app::error::AppError::internal("the store is full"))
    }
    async fn read(
        &self,
        _: jt_tenancy::WorkspaceId,
        _: jt_studio::FileId,
    ) -> Result<jt_app::ports::connectors::MediaUpload, jt_app::error::AppError> {
        Err(jt_app::error::AppError::not_found("file"))
    }
    async fn provider_url(
        &self,
        _: jt_tenancy::WorkspaceId,
        _: jt_studio::FileId,
        _: time::OffsetDateTime,
    ) -> Result<jt_app::ports::connectors::Url, jt_app::error::AppError> {
        Err(jt_app::error::AppError::not_found("file"))
    }
    async fn delete(
        &self,
        _: jt_tenancy::WorkspaceId,
        _: jt_studio::FileId,
    ) -> Result<(), jt_app::error::AppError> {
        Ok(())
    }
}

/// An Instagram message delivered to the account's own capability (the Page path) is filed on
/// its direct-message capability, and a file recorded later on first view is fetched with that
/// one, not with the account's or whatever capability the conversation sits on.
#[tokio::test]
async fn a_backfilled_file_is_fetched_with_its_events_message_capability() {
    let t = setup().await;
    let dm = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    let account = capability(&t, "instagram", IG_ACCOUNT).await;
    let draft = drafts("instagram_attachments").remove(0);
    put(&t, account, draft, 0).await;
    consume(&t).await;
    let mid = "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP";
    assert_eq!(rows_of(&t, mid)[0].capability_id, dm);
    // Stored before files were kept, in a conversation that sits on the account's capability.
    let id = message(&t, mid).id;
    t.w.uow.edit(|s| {
        s.message_media.clear();
        for m in s.inbox.messages.iter_mut().filter(|m| m.id == id) {
            m.body = String::new();
        }
        for c in s.inbox.conversations.iter_mut() {
            c.capability_id = account;
        }
    });
    listed(&t, mid).await;
    assert_eq!(rows_of(&t, mid)[0].capability_id, dm);
}

/// Only the Meta chat channels' conversations are looked through: an email or SMS message with
/// no text never takes a file or a marker, even from a Meta event that bears its id.
#[tokio::test]
async fn an_email_or_sms_conversation_is_never_looked_through_for_files() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    let draft = drafts("instagram_attachments").remove(0);
    put(&t, ig, draft, 0).await;
    consume(&t).await;
    let mid = "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP";
    let id = message(&t, mid).id;
    for kind in ["mailbox", "sms_line"] {
        t.w.uow.edit(|s| {
            s.message_media.clear();
            for m in s.inbox.messages.iter_mut().filter(|m| m.id == id) {
                m.body = String::new();
            }
            for c in s.inbox.conversations.iter_mut() {
                c.kind_key = kind.into();
            }
        });
        listed(&t, mid).await;
        assert!(all_rows(&t).is_empty(), "{kind}");
        assert_eq!(message(&t, mid).body, "", "{kind}");
    }
}

#[tokio::test]
async fn an_orphan_echo_with_a_file_still_waits_and_keeps_no_row() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    let echo = drafts("instagram_attachments")
        .into_iter()
        .find(|d| d.kind == EventKind::MessageEcho)
        .unwrap();
    put(&t, ig, echo, 0).await;
    consume(&t).await;
    assert!(t.w.uow.snapshot().inbox.messages.is_empty());
    assert!(all_rows(&t).is_empty());
}

/// The fixture's shared reel (`ig_reel`), its address set to `url`, with the customer's `text`.
fn reel(url: &str, text: Option<&str>) -> InboundEventDraft {
    let mut draft = drafts("instagram_attachments")
        .into_iter()
        .find(|d| d.payload["messaging"]["message"]["attachments"][0]["type"] == "ig_reel")
        .unwrap();
    let m = &mut draft.payload["messaging"]["message"];
    m["attachments"][0]["payload"]["url"] = json!(url);
    if let Some(text) = text {
        m["text"] = json!(text);
    }
    draft
}

const REEL_MID: &str = "aWdfZAG1faXRlbTpURVNULUlHLVJFRUw=";

/// A shared reel whose address is a page is a link, not a file: no row, and its page kept on the
/// line after its marker without its query, the customer's own text after it. The same reel on
/// a media host is a file, as before.
#[tokio::test]
async fn a_shared_reel_that_names_a_page_is_a_link_not_a_file() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    put(
        &t,
        ig,
        reel(
            "https://www.instagram.com/reel/DInvented01/?igsh=INVENTED",
            Some("Bunun gibi"),
        ),
        0,
    )
    .await;
    consume(&t).await;
    assert_eq!(
        message(&t, REEL_MID).body,
        "[reel: Atölyeden]\nhttps://www.instagram.com/reel/DInvented01/\nBunun gibi"
    );
    assert!(all_rows(&t).is_empty());
    assert_eq!(listed(&t, REEL_MID).await["attachments"], json!([]));

    // On a media host, a file.
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    put(
        &t,
        ig,
        reel(
            "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1&signature=INVENTED",
            None,
        ),
        0,
    )
    .await;
    consume(&t).await;
    assert_eq!(message(&t, REEL_MID).body, "[reel: Atölyeden]");
    let rows = rows_of(&t, REEL_MID);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, MediaKind::Video);

    // Any other address: neither a file nor a link.
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    put(&t, ig, reel("https://evil.example/reel/x", None), 0).await;
    consume(&t).await;
    assert_eq!(message(&t, REEL_MID).body, "[reel: Atölyeden]");
    assert!(all_rows(&t).is_empty());
}

/// A shared reel stored before its page was kept (with the file row the release before gave up
/// on) gains it on a page read, from its event; an erased person's gains nothing.
#[tokio::test]
async fn a_reel_stored_before_gains_its_link_on_read_unless_its_person_was_erased() {
    for erased in [false, true] {
        let t = setup().await;
        let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
        put(
            &t,
            ig,
            reel(
                "https://www.instagram.com/reel/DInvented01/",
                Some("Bunun gibi"),
            ),
            0,
        )
        .await;
        consume(&t).await;
        // As the release before stored it: the marker and the text, no link, and a file row it
        // gave up on.
        let id = message(&t, REEL_MID).id;
        t.w.uow.edit(|s| {
            for m in s.inbox.messages.iter_mut().filter(|m| m.id == id) {
                m.body = "[reel: Atölyeden]\nBunun gibi".into();
            }
        });
        given_up_row(&t, ig, REEL_MID).await;
        if erased {
            erase_the_person(&t).await;
        }
        let view = listed(&t, REEL_MID).await;
        if erased {
            assert!(!view["body"].as_str().unwrap().contains("instagram.com"));
            assert!(!message(&t, REEL_MID).body.contains("instagram.com"));
        } else {
            let expected =
                "[reel: Atölyeden]\nhttps://www.instagram.com/reel/DInvented01/\nBunun gibi";
            assert_eq!(view["body"], expected);
            assert_eq!(message(&t, REEL_MID).body, expected);
            // Once.
            listed(&t, REEL_MID).await;
            assert_eq!(message(&t, REEL_MID).body, expected);
        }
    }
}

/// A file row the release before recorded for a shared reel and gave up on (`failed`,
/// `expired`, found by its event), for message `external`, at position 0.
async fn given_up_row(t: &T, cap: CapabilityId, external: &str) -> MessageMediaRow {
    let row = MessageMediaRow {
        kind: MediaKind::Video,
        state: MediaState::Failed,
        reason: Some(MediaReason::Expired),
        next_attempt_at: None,
        ..jt_testkit::message_media_contract::by_event(cap, message(t, external).id, 0)
    };
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    assert!(r.message_media().insert_if_new(&row).await.unwrap());
    r.commit().await.unwrap();
    row
}

/// A page read removes the file row given up on for a shared reel whose event names a page, in
/// the pass that gives it its address; a reel on a media host keeps its row, failed or not; a
/// second read does nothing more; an erased person's rows are left as the erasure left them.
#[tokio::test]
async fn a_page_read_removes_the_lost_file_of_a_reels_page_and_nothing_else() {
    for erased in [false, true] {
        let t = setup().await;
        let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
        put(
            &t,
            ig,
            reel("https://www.instagram.com/reel/DInvented01/", None),
            0,
        )
        .await;
        let hosted = "aWdfZAG1faXRlbTpURVNULUlHLUhPU1RFRA==";
        let mut other = reel(
            "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1&signature=INVENTED",
            None,
        );
        other.external_id = hosted.into();
        other.payload["messaging"]["message"]["mid"] = json!(hosted);
        put(&t, ig, other, 1).await;
        consume(&t).await;
        // As the release before left them: no address, the page's file given up on; and the
        // hosted reel's own file given up on too.
        let id = message(&t, REEL_MID).id;
        t.w.uow.edit(|s| {
            for m in s.inbox.messages.iter_mut().filter(|m| m.id == id) {
                m.body = "[reel: Atölyeden]".into();
            }
        });
        let lost = given_up_row(&t, ig, REEL_MID).await;
        let hosted_row = rows_of(&t, hosted).remove(0);
        t.w.uow.edit(|s| {
            for (_, r) in s
                .message_media
                .iter_mut()
                .filter(|(_, r)| r.id == hosted_row.id)
            {
                r.state = MediaState::Failed;
                r.reason = Some(MediaReason::Expired);
                r.next_attempt_at = None;
            }
        });
        if erased {
            erase_the_person(&t).await;
        }
        let before = all_rows(&t);
        listed(&t, REEL_MID).await;
        let after = all_rows(&t);
        if erased {
            assert_eq!(after, before, "an erased person's rows stay as they were");
            continue;
        }
        assert!(after.iter().all(|r| r.id != lost.id), "the page's row went");
        let kept = after.iter().find(|r| r.id == hosted_row.id).unwrap();
        assert_eq!(kept.state, MediaState::Failed);
        assert_eq!(
            message(&t, REEL_MID).body,
            "[reel: Atölyeden]\nhttps://www.instagram.com/reel/DInvented01/"
        );
        // A second read changes nothing.
        listed(&t, REEL_MID).await;
        assert_eq!(all_rows(&t), after);
    }
}

/// A shared reel that holds a stored or pending file, or no given-up row, is never looked up on
/// a page read: its event would give it a link, yet its body stays as it is, read after read.
#[tokio::test]
async fn a_reel_with_nothing_to_gain_is_not_looked_up() {
    for state in [Some(MediaState::Stored), Some(MediaState::Pending), None] {
        let t = setup().await;
        let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
        put(
            &t,
            ig,
            reel("https://www.instagram.com/reel/DInvented01/", None),
            0,
        )
        .await;
        consume(&t).await;
        let id = message(&t, REEL_MID).id;
        t.w.uow.edit(|s| {
            for m in s.inbox.messages.iter_mut().filter(|m| m.id == id) {
                m.body = "[reel: Atölyeden]".into();
            }
        });
        if let Some(state) = state {
            let row = given_up_row(&t, ig, REEL_MID).await;
            let mut row2 = MessageMediaRow {
                id: uuid::Uuid::now_v7(),
                position: 1,
                ..row
            };
            row2.state = state;
            row2.reason = None;
            if state == MediaState::Stored {
                row2.file_id = Some(jt_studio::FileId::new_v7());
                row2.mime = Some("video/mp4".into());
                row2.size_bytes = Some(10);
                row2.sha256 = Some("a".repeat(64));
                row2.stored_at = Some(FIXED_NOW);
            }
            let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
            assert!(r.message_media().insert_if_new(&row2).await.unwrap());
            r.commit().await.unwrap();
        }
        let before = all_rows(&t);
        for _ in 0..2 {
            listed(&t, REEL_MID).await;
            assert_eq!(message(&t, REEL_MID).body, "[reel: Atölyeden]", "{state:?}");
            assert_eq!(all_rows(&t), before, "{state:?}");
        }
    }
}

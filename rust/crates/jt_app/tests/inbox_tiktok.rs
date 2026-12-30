//! TikTok direct messages (`usecases::inbox::tiktok`), end to end over the fakes: a webhook's hint
//! has the conversation read back from TikTok (the scripted provider), each message stored once
//! and filed as every channel's, by its type's marker, its image or video fetched into the store;
//! the business's own sends recognised when TikTok gives them back; a reply goes to the
//! conversation TikTok names, an image only where TikTok takes images, never outside TikTok's
//! limits; the poll reads only the conversations active lately; erasure leaves nothing of the
//! customer; the inbox lists TikTok. The payloads are what the adapter writes (`jt_tiktok`'s
//! `messaging`), every value invented.

mod support;

use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{ChatConversation, ChatRead, InboundEventDraft, SendReceipt};
use jt_app::ports::message_media::{MediaDirection, MediaKind, MediaState};
use jt_app::usecases::inbox::conversations;
use jt_app::usecases::inbox::platforms;
use jt_app::usecases::inbox::replies::{self, ReplyInput, SendInput};
use jt_app::usecases::inbox::tiktok;
use jt_app::usecases::jobs;
use jt_app::usecases::webhook::{self, Delivery, TiktokDmRouted};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{Credential, EventKind, Provider};
use jt_inbox::{Author, ConversationId, Direction, Message, MessageId, MsgStatus};
use jt_studio::FileId;
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{FIXED_NOW, FixedClock, ScriptedConnector, ScriptedRegistry, media_of};
use serde_json::{Value, json};
use support::*;
use time::{Duration, OffsetDateTime};

/// The business account's open id: the capability's external id.
const BUSINESS: &str = "b1d2f34d-5b6c-78fb-91c2-cd345678912b";
/// The customer's TikTok id.
const CUSTOMER: &str = "6000000000000000001";
const CONVERSATION: &str = "a1AbcBdeCfghDijkEF2b3+lmGn==";

struct T {
    w: World,
    tt: Arc<ScriptedConnector>,
    files: Arc<MemoryFiles>,
    cap: CapabilityId,
}

async fn setup() -> T {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    let tt = Arc::new(ScriptedConnector::new(Provider::Tiktok));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(tt.clone()));
    let files = Arc::new(MemoryFiles::default());
    w.deps.files = files.clone();
    jt_app::usecases::modules::install(&w.deps, &w.owner_ctx, "inbox", Default::default())
        .await
        .unwrap();
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: "tiktok_dm".into(),
            name: "Figurunica".into(),
            ..Default::default()
        },
        FIXED_NOW - Duration::days(2),
    )
    .unwrap();
    cap.external_id = Some(BUSINESS.into());
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(FIXED_NOW - Duration::days(1));
    let cred = Credential::OAuth {
        access_token: "act.private-token".into(),
        refresh_token: Some("rft.private-refresh".into()),
        expires_at: Some(FIXED_NOW + Duration::hours(20)),
        scopes: vec![
            "tiktok_dm:message.list.send".into(),
            format!("tiktok_dm:open_id:{BUSINESS}"),
        ],
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let id = cap.id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.commit().await.unwrap();
    T {
        w,
        tt,
        files,
        cap: id,
    }
}

/// A message of the conversation as the adapter stores it: `id`, written by the customer
/// (`from_customer`) or the business, of TikTok's `kind` with its `part`, at `at`.
fn draft(
    id: &str,
    from_customer: bool,
    kind: &str,
    part: Value,
    at: OffsetDateTime,
) -> InboundEventDraft {
    let customer = json!({"id": CUSTOMER, "role": "PERSONAL_ACCOUNT"});
    let business = json!({"id": BUSINESS, "role": "BUSINESS_ACCOUNT"});
    let (sender, recipient) = if from_customer {
        (customer, business)
    } else {
        (business, customer)
    };
    let mut payload = json!({
        "surface": "tiktok_dm",
        "message_id": id,
        "tiktok_conversation": CONVERSATION,
        "sender": sender,
        "recipient": recipient,
        "type": kind,
        "name": "Ayşe",
    });
    if let (Value::Object(p), Value::Object(part)) = (&mut payload, part) {
        p.extend(part);
    }
    InboundEventDraft {
        external_id: format!("tiktok-dm:{id}"),
        kind: if from_customer {
            EventKind::Message
        } else {
            EventKind::MessageEcho
        },
        payload,
        occurred_at: Some(at),
    }
}

/// A customer's text `id` saying `text` at `at`.
fn text(id: &str, words: &str, at: OffsetDateTime) -> InboundEventDraft {
    draft(id, true, "TEXT", json!({"text": words}), at)
}

/// Reads the conversation back with `drafts` as TikTok's answer, and files what it stored.
async fn read(t: &T, drafts: Vec<InboundEventDraft>) -> Vec<Delivery> {
    t.tt.push_chat_read(Ok(ChatRead { drafts, foreign: 0 }));
    let out = tiktok::read_back(&t.w.deps, t.w.ws, t.cap, CONVERSATION)
        .await
        .unwrap();
    let report =
        jobs::run_inbox_consume(&t.w.deps, t.w.deps.clock.now() + Duration::seconds(30)).await;
    assert_eq!(report.failed, 0, "{report:?}");
    out
}

fn stored(deliveries: &[Delivery]) -> usize {
    deliveries
        .iter()
        .filter(|d| matches!(d, Delivery::Stored(_)))
        .count()
}

fn conversation(t: &T) -> ConversationId {
    t.w.uow
        .snapshot()
        .inbox
        .conversations
        .into_iter()
        .find(|c| c.capability_id == t.cap)
        .unwrap()
        .id
}

fn messages(t: &T) -> Vec<Message> {
    let c = conversation(t);
    let mut all: Vec<Message> =
        t.w.uow
            .snapshot()
            .inbox
            .messages
            .into_iter()
            .filter(|m| m.conversation_id == c)
            .collect();
    all.sort_by_key(|m| (m.at, m.id));
    all
}

/// A studio upload of `bytes` as `mime`.
async fn upload(t: &T, mime: &str, bytes: &[u8]) -> FileId {
    use sha2::Digest as _;
    let id = FileId::new_v7();
    t.files.files.lock().unwrap().insert(
        (t.w.ws, id),
        jt_app::ports::connectors::MediaUpload {
            bytes: bytes.to_vec(),
            mime: mime.into(),
            filename: "katalog.png".into(),
        },
    );
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    r.studio()
        .save_file(jt_app::ports::files::StoredFile {
            id,
            workspace_id: t.w.ws,
            mime: mime.into(),
            filename: "katalog.png".into(),
            sha256: sha2::Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            created_at: FIXED_NOW,
            cleanup_due_at: None,
            deleted_at: None,
            size_bytes: bytes.len() as u64,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    id
}

/// A JPEG's first bytes with a frame header naming 640x480 pixels; the rest is invented.
fn jpeg() -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, b'J', b'F'];
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80]);
    out.extend_from_slice(b"INVENTED-PIXELS");
    out
}

/// A 16 × 16 PNG's header and enough of a body.
fn png() -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x10\0\0\0\x10\x08\x06\0\0\0".to_vec();
    out.resize(2048, 7);
    out
}

fn reply(words: &str) -> ReplyInput {
    serde_json::from_value(json!({"text": words, "intent": "reply"})).unwrap()
}

#[tokio::test]
async fn a_webhooks_hint_has_the_conversation_read_back_and_each_message_filed_once() {
    let t = setup().await;
    // The hint routes to the capability holding the account; nothing of it is stored.
    let routed = webhook::tiktok_dm_hint(&t.w.deps, BUSINESS, CONVERSATION)
        .await
        .unwrap();
    let TiktokDmRouted::Read(reads) = routed else {
        panic!("{routed:?}")
    };
    assert_eq!(reads.len(), 1);
    assert_eq!(
        (reads[0].workspace_id, reads[0].capability_id),
        (t.w.ws, t.cap)
    );
    assert_eq!(reads[0].conversation_id, CONVERSATION);
    assert!(t.w.uow.snapshot().inbound_events.is_empty());
    // An account nobody holds, or a conversation id that cannot be one, goes nowhere.
    assert_eq!(
        webhook::tiktok_dm_hint(&t.w.deps, "someone-else", CONVERSATION)
            .await
            .unwrap(),
        TiktokDmRouted::Dropped(Delivery::Unrouted)
    );
    assert_eq!(
        webhook::tiktok_dm_hint(&t.w.deps, BUSINESS, "not an id")
            .await
            .unwrap(),
        TiktokDmRouted::Dropped(Delivery::Unrouted)
    );

    let first = text(
        "m-1",
        "Merhaba, figür yaptırmak istiyorum",
        FIXED_NOW - Duration::minutes(5),
    );
    let out = read(&t, vec![first.clone()]).await;
    assert_eq!(stored(&out), 1);
    assert_eq!(t.tt.chat_read_calls(), [CONVERSATION]);
    let all = messages(&t);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].body, "Merhaba, figür yaptırmak istiyorum");
    assert_eq!(all[0].direction, Direction::Inbound);
    assert_eq!(all[0].external_id.as_deref(), Some("m-1"));
    // The person, by the customer's TikTok id scoped to the account, named as TikTok shows them.
    let snapshot = t.w.uow.snapshot();
    let identity = snapshot
        .inbox
        .identities
        .iter()
        .find(|i| i.channel == jt_inbox::IdentityChannel::TiktokDm)
        .unwrap();
    assert_eq!(identity.value_normalized, format!("{BUSINESS}:{CUSTOMER}"));
    let person = snapshot
        .inbox
        .people
        .iter()
        .find(|p| p.id == identity.person_id)
        .unwrap();
    assert_eq!(person.display_name, "Ayşe");
    // No raw body is ever kept for a TikTok message.
    assert!(snapshot.inbound_events.iter().all(|e| e.raw.is_none()));

    // The same delivery again, and a poll reading the same messages: nothing twice.
    let again = read(&t, vec![first.clone()]).await;
    assert_eq!(stored(&again), 0);
    let later = text("m-2", "Fiyatı nedir?", FIXED_NOW - Duration::minutes(1));
    let out = read(&t, vec![first, later]).await;
    assert_eq!(stored(&out), 1);
    assert_eq!(messages(&t).len(), 2);
    assert_eq!(
        t.w.uow
            .snapshot()
            .inbound_events
            .iter()
            .filter(|e| e.event.provider == Provider::Tiktok)
            .count(),
        2
    );
}

#[tokio::test]
async fn every_tiktok_message_type_reads_as_its_marker_and_its_image_or_video_is_fetched() {
    let t = setup().await;
    let at = |s: i64| FIXED_NOW - Duration::minutes(10) + Duration::seconds(s);
    let drafts = vec![
        text("m-text", "Merhaba", at(1)),
        draft(
            "m-image",
            true,
            "IMAGE",
            json!({"image": {"media_id": "v-image="}}),
            at(2),
        ),
        draft(
            "m-video",
            true,
            "VIDEO",
            json!({"video": {"media_id": "v-video="}}),
            at(3),
        ),
        draft("m-sticker", true, "STICKER", json!({}), at(4)),
        draft("m-emoji", true, "EMOJI", json!({}), at(5)),
        draft(
            "m-share",
            true,
            "SHARE_POST",
            json!({"link": "https://www.tiktok.com/player/v1/1234567891234567891"}),
            at(6),
        ),
        draft(
            "m-card",
            false,
            "TEMPLATE",
            json!({"auto_message_type": "AUTO_REPLY"}),
            at(7),
        ),
        draft("m-other", true, "OTHER", json!({}), at(8)),
    ];
    read(&t, drafts).await;
    let bodies: Vec<(String, Direction)> = messages(&t)
        .into_iter()
        .map(|m| (m.body, m.direction))
        .collect();
    assert_eq!(
        bodies,
        [
            ("Merhaba".to_owned(), Direction::Inbound),
            ("[image]".to_owned(), Direction::Inbound),
            ("[video]".to_owned(), Direction::Inbound),
            ("[sticker]".to_owned(), Direction::Inbound),
            ("[sticker]".to_owned(), Direction::Inbound),
            (
                "[shared post]\nhttps://www.tiktok.com/player/v1/1234567891234567891".to_owned(),
                Direction::Inbound
            ),
            ("[unsupported]".to_owned(), Direction::Outbound),
            ("[unsupported]".to_owned(), Direction::Inbound),
        ]
    );
    // The image and the video are recorded pending, then fetched by the media job through
    // TikTok's download call (the conversation, the message and the media id, read from the
    // stored event).
    let rows = media_of(&t.w.uow.snapshot(), t.w.ws);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.state == MediaState::Pending
        && r.direction == MediaDirection::Inbound
        && r.provider_media_id.is_none()));
    t.tt.push_conversation_media(Ok(Some(jt_app::ports::connectors::Media {
        mime: "image/jpeg".into(),
        data: jpeg(),
    })));
    t.tt.push_conversation_media(Ok(None));
    let report = jobs::run_inbox_media(&t.w.deps, FIXED_NOW + Duration::minutes(1)).await;
    assert_eq!(report.failed, 0, "{report:?}");
    let calls = t.tt.conversation_media_calls();
    let asked: Vec<(String, String, String, MediaKind)> = calls
        .iter()
        .map(|(f, _)| {
            (
                f.conversation_id.clone(),
                f.message_id.clone(),
                f.media_id.clone(),
                f.kind,
            )
        })
        .collect();
    assert!(asked.contains(&(
        CONVERSATION.into(),
        "m-image".into(),
        "v-image=".into(),
        MediaKind::Image
    )));
    assert!(asked.contains(&(
        CONVERSATION.into(),
        "m-video".into(),
        "v-video=".into(),
        MediaKind::Video
    )));
    let image = media_of(&t.w.uow.snapshot(), t.w.ws)
        .into_iter()
        .find(|r| r.kind == MediaKind::Image)
        .unwrap();
    assert_eq!(image.state, MediaState::Stored);
    assert_eq!(image.mime.as_deref(), Some("image/jpeg"));
}

#[tokio::test]
async fn a_reply_goes_to_the_conversation_and_comes_back_once_as_the_business_own() {
    let t = setup().await;
    read(
        &t,
        vec![text("m-1", "Merhaba", FIXED_NOW - Duration::minutes(5))],
    )
    .await;
    let c = conversation(&t);
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-out-1".into(),
        cost_minor: None,
    }));
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        reply("Merhaba, size nasıl yardımcı olabilirim?"),
    )
    .await
    .unwrap();
    assert_eq!(out.state, "sent");
    let sent =
        t.tt.calls()
            .into_iter()
            .find_map(|c| match c {
                jt_testkit::fakes::ConnectorCall::SendText {
                    recipient_id, text, ..
                } => Some((recipient_id, text)),
                _ => None,
            })
            .unwrap();
    // TikTok names the conversation, not the person: the reply goes to it.
    assert_eq!(
        sent,
        (
            CONVERSATION.to_owned(),
            "Merhaba, size nasıl yardımcı olabilirim?".to_owned()
        )
    );
    // TikTok gives the reply back (`im_send_msg`, then the read): it is ours, shown once.
    let echo = draft(
        "m-out-1",
        false,
        "TEXT",
        json!({"text": "Merhaba, size nasıl yardımcı olabilirim?", "origin": "API"}),
        FIXED_NOW,
    );
    // And what the business wrote from the TikTok app: the business's, shown once too.
    let from_app = draft(
        "m-app-1",
        false,
        "TEXT",
        json!({"text": "Telefondan yazdım", "origin": "APP"}),
        FIXED_NOW + Duration::seconds(1),
    );
    read(&t, vec![echo.clone(), from_app.clone()]).await;
    read(&t, vec![echo, from_app]).await;
    let outbound: Vec<(String, Author, Option<String>)> = messages(&t)
        .into_iter()
        .filter(|m| m.direction == Direction::Outbound)
        .map(|m| (m.body, m.author, m.external_id))
        .collect();
    assert_eq!(outbound.len(), 2, "{outbound:?}");
    assert_eq!(outbound[0].2.as_deref(), Some("m-out-1"));
    assert!(matches!(outbound[0].1, Author::Human(_)));
    assert_eq!(
        (
            outbound[1].0.as_str(),
            &outbound[1].1,
            outbound[1].2.as_deref()
        ),
        ("Telefondan yazdım", &Author::System, Some("m-app-1"))
    );
}

#[tokio::test]
async fn an_image_goes_only_where_tiktok_takes_images() {
    let mut t = setup().await;
    let file = upload(&t, "image/png", &png()).await;
    let with_image = |words: &str| -> ReplyInput {
        serde_json::from_value(json!({"text": words, "intent": "reply",
            "files": [{"file_id": file}]}))
        .unwrap()
    };
    // TikTok said the conversation takes images (asked once, as the first message was stored):
    // the image is uploaded as its bytes, then its text goes as a message of its own (TikTok
    // sends no caption).
    t.tt.push_chat_images(Ok(true));
    read(
        &t,
        vec![text("m-1", "Merhaba", FIXED_NOW - Duration::minutes(5))],
    )
    .await;
    assert_eq!(t.tt.chat_images_calls(), [CONVERSATION]);
    let c = conversation(&t);
    let view = conversations::get(&t.w.deps, &t.w.owner_ctx, c)
        .await
        .unwrap();
    assert_eq!(view.files_refused, None);
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-image-1".into(),
        cost_minor: None,
    }));
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-text-1".into(),
        cost_minor: None,
    }));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_image("Katalog"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    assert_eq!(out.text_state.as_deref(), Some("sent"));
    let uploads = t.tt.upload_calls();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].0, CONVERSATION);
    assert_eq!(uploads[0].1.mime, "image/png");
    assert_eq!(uploads[0].1.bytes, png());
    let bodies: Vec<String> = messages(&t)
        .into_iter()
        .filter(|m| m.direction == Direction::Outbound)
        .map(|m| m.body)
        .collect();
    assert_eq!(bodies, ["[image]", "Katalog"]);

    // Within the day, a new message carries that answer: TikTok is not asked again (its answer
    // to the read is its latest messages, those stored already among them).
    let first = text("m-1", "Merhaba", FIXED_NOW - Duration::minutes(5));
    let thanks = text("m-1b", "Teşekkürler", FIXED_NOW - Duration::minutes(4));
    read(&t, vec![first.clone(), thanks.clone()]).await;
    assert_eq!(t.tt.chat_images_calls().len(), 1);
    // A day later it is asked again with the next message, and says the conversation takes none
    // (a region without image messages): the panel is told, and a file is refused before
    // anything is queued.
    t.w.deps.clock = Arc::new(FixedClock(FIXED_NOW + Duration::hours(25)));
    let later = jt_app::ctx::Ctx {
        now: FIXED_NOW + Duration::hours(25),
        ..t.w.owner_ctx.clone()
    };
    t.tt.push_chat_images(Ok(false));
    read(
        &t,
        vec![
            first,
            thanks,
            text(
                "m-2",
                "Görsel?",
                FIXED_NOW + Duration::hours(25) - Duration::minutes(1),
            ),
        ],
    )
    .await;
    assert_eq!(t.tt.chat_images_calls().len(), 2);
    let view = conversations::get(&t.w.deps, &later, c).await.unwrap();
    assert_eq!(view.files_refused, Some("tiktok_media_unavailable"));
    assert_eq!(
        serde_json::to_value(&view).unwrap()["files_refused"],
        "tiktok_media_unavailable"
    );
    let queued = t.w.uow.snapshot().inbox.outbox.len();
    let e = replies::reply(&t.w.deps, &later, c, with_image("Katalog"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["field"], "files");
    assert_eq!(e.details["reason"], "tiktok_media_unavailable");
    assert_eq!(t.w.uow.snapshot().inbox.outbox.len(), queued);
    assert_eq!(t.tt.upload_calls().len(), 1);
    // Text still goes.
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-text-2".into(),
        cost_minor: None,
    }));
    let out = replies::reply(&t.w.deps, &later, c, reply("Görsel gönderemiyorum"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    // A type TikTok does not take (a WebP) is refused as on any channel.
    let webp = upload(
        &t,
        "image/webp",
        b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\0\0\0\x10\0\x10\0",
    )
    .await;
    let e = replies::reply(
        &t.w.deps,
        &later,
        c,
        serde_json::from_value(
            json!({"text": "", "intent": "reply", "files": [{"file_id": webp}]}),
        )
        .unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
}

#[tokio::test]
async fn tiktoks_limits_refuse_a_send_before_anything_is_sent() {
    let t = setup().await;
    read(
        &t,
        vec![text("m-1", "Merhaba", FIXED_NOW - Duration::hours(1))],
    )
    .await;
    let c = conversation(&t);
    // Ten messages already sent since the customer's last one: the eleventh is refused.
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    for i in 0..10 {
        r.messages()
            .insert_if_new(Message {
                id: MessageId::new_v7(),
                workspace_id: t.w.ws,
                conversation_id: c,
                direction: Direction::Outbound,
                author: Author::System,
                body: format!("yanıt {i}"),
                external_id: Some(format!("m-sent-{i}")),
                status: MsgStatus::Sent,
                cost_minor: None,
                at: FIXED_NOW - Duration::minutes(50) + Duration::minutes(i),
            })
            .await
            .unwrap();
    }
    r.commit().await.unwrap();
    let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, reply("Bir tane daha"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(e.details["reason"], "tiktok_message_limit");
    assert!(
        t.tt.calls()
            .iter()
            .all(|c| !matches!(c, jt_testkit::fakes::ConnectorCall::SendText { .. }))
    );
    // The customer writes again: the window opens anew.
    read(
        &t,
        vec![text("m-2", "Tamam", FIXED_NOW - Duration::minutes(2))],
    )
    .await;
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-out-2".into(),
        cost_minor: None,
    }));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, reply("Bir tane daha"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");

    // A business may write on TikTok only to who wrote first: a person with no TikTok
    // conversation is refused, whatever else holds.
    let p = jt_app::usecases::inbox::people::create(
        &t.w.deps,
        &t.w.owner_ctx,
        serde_json::from_value(json!({"display_name": "Can",
            "identities": [{"channel": "email", "value": "can@example.com"}], "source": "form"}))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    let e = replies::send(
        &t.w.deps,
        &t.w.owner_ctx,
        p.id,
        serde_json::from_value::<SendInput>(
            json!({"channel": "tiktok_dm", "text": "Kampanya", "intent": "commercial"}),
        )
        .unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(e.details["reason"], "tiktok_no_customer_message");
    // A text TikTok would cut is refused before it is queued.
    let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, reply(&"a".repeat(6001)))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "text_too_long_for_channel");
}

#[tokio::test]
async fn the_poll_reads_only_the_conversations_that_changed_and_works_through_a_backlog() {
    let t = setup().await;
    let now = FIXED_NOW;
    // A conversation whose newest message is stored already.
    read(&t, vec![text("m-1", "Merhaba", now - Duration::minutes(3))]).await;
    let reads_before = t.tt.chat_read_calls().len();
    // TikTok lists it, two conversations too old, and twelve that changed: more than a run reads.
    let mut listed: Vec<ChatConversation> = (0..14)
        .map(|i| ChatConversation {
            id: format!("conv-{i}"),
            updated_at: if i < 2 {
                now - tiktok::POLL_WINDOW - Duration::hours(1)
            } else {
                now - Duration::minutes(i)
            },
        })
        .collect();
    listed.push(ChatConversation {
        id: CONVERSATION.into(),
        updated_at: now - Duration::minutes(3),
    });
    t.tt.push_chat_recent(Ok(listed.clone()));
    t.tt.push_chat_read(Ok(ChatRead {
        drafts: vec![text("m-2", "Fiyat?", now - Duration::minutes(2))],
        foreign: 0,
    }));
    let report = jobs::run_tiktok_dm_poll(&t.w.deps, now).await;
    assert_eq!(report.failed, 0, "{report:?}");
    assert_eq!(report.touched, 10);
    assert_eq!(report.changed, 1);
    assert_eq!(report.skipped, 1, "the conversation already stored");
    assert_eq!(
        t.tt.chat_recent_calls(),
        [(now - tiktok::POLL_WINDOW, tiktok::MAX_LISTED_CONVERSATIONS)]
    );
    // Half the newest and half the oldest of those that changed.
    let first: Vec<String> = t.tt.chat_read_calls()[reads_before..].to_vec();
    let expected: Vec<String> = [2, 3, 4, 5, 6, 9, 10, 11, 12, 13]
        .iter()
        .map(|i| format!("conv-{i}"))
        .collect();
    assert_eq!(first, expected);
    // The next run reads what was left, and nothing read since it last changed.
    t.tt.push_chat_recent(Ok(listed.clone()));
    let report = jobs::run_tiktok_dm_poll(&t.w.deps, now).await;
    assert_eq!((report.touched, report.failed), (2, 0), "{report:?}");
    let second: Vec<String> = t.tt.chat_read_calls()[reads_before + 10..].to_vec();
    assert_eq!(second, ["conv-7", "conv-8"]);
    // Once one changes again, only it is read.
    for c in &mut listed {
        if c.id == "conv-3" {
            c.updated_at = now - Duration::seconds(30);
        }
    }
    t.tt.push_chat_recent(Ok(listed));
    let report = jobs::run_tiktok_dm_poll(&t.w.deps, now).await;
    assert_eq!(report.touched, 1, "{report:?}");
    assert_eq!(t.tt.chat_read_calls().last().unwrap(), "conv-3");
    // A TikTok that refuses the listing counts one failure and reads nothing.
    t.tt.push_chat_recent(Err(jt_connector::ConnectorError::throttle(None)));
    let before = t.tt.chat_read_calls().len();
    let report = jobs::run_tiktok_dm_poll(&t.w.deps, now).await;
    assert_eq!(report.failed, 1);
    assert_eq!(t.tt.chat_read_calls().len(), before);
}

/// What TikTok gave of another conversation, or of neither side, never reaches the store; it is
/// counted.
#[tokio::test]
async fn messages_tiktok_says_are_anothers_are_counted_never_stored() {
    let t = setup().await;
    let before = tiktok::foreign_messages();
    t.tt.push_chat_read(Ok(ChatRead {
        drafts: vec![text("m-1", "Merhaba", FIXED_NOW - Duration::minutes(1))],
        foreign: 2,
    }));
    let out = tiktok::read_back(&t.w.deps, t.w.ws, t.cap, CONVERSATION)
        .await
        .unwrap();
    assert_eq!(stored(&out), 1);
    assert!(tiktok::foreign_messages() >= before + 2);
}

/// A send whose answer was lost (`unknown`) is settled by TikTok giving it back as sent through
/// the API: one message, sent, bound to TikTok's id; never shown twice.
#[tokio::test]
async fn an_unknown_send_is_settled_by_its_api_echo() {
    let t = setup().await;
    read(
        &t,
        vec![text("m-1", "Merhaba", FIXED_NOW - Duration::minutes(5))],
    )
    .await;
    let c = conversation(&t);
    t.tt.push_send_text(Err(jt_connector::ConnectorError::unknown(
        "the answer was lost",
    )));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, reply("Kargoya verildi"))
        .await
        .unwrap();
    assert_eq!(out.state, "unknown");
    let echo = draft(
        "m-out-1",
        false,
        "TEXT",
        json!({"text": "Kargoya verildi", "origin": "API"}),
        FIXED_NOW + Duration::seconds(5),
    );
    read(&t, vec![echo]).await;
    let outbound: Vec<Message> = messages(&t)
        .into_iter()
        .filter(|m| m.direction == Direction::Outbound)
        .collect();
    assert_eq!(outbound.len(), 1, "{outbound:?}");
    assert_eq!(outbound[0].external_id.as_deref(), Some("m-out-1"));
    assert_eq!(outbound[0].status, MsgStatus::Sent);
    assert!(matches!(outbound[0].author, Author::Human(_)));
    let row =
        t.w.uow
            .snapshot()
            .inbox
            .outbox
            .into_iter()
            .find(|o| o.message_id == outbound[0].id)
            .unwrap();
    assert_eq!(row.state, "sent");
}

/// TikTok's limits count a file with its text as two messages at queueing, and a draft held for
/// approval only once it goes.
#[tokio::test]
async fn tiktoks_limits_count_a_two_part_send_as_two_and_a_held_draft_as_none() {
    let t = setup().await;
    t.tt.push_chat_images(Ok(true));
    read(
        &t,
        vec![text("m-1", "Merhaba", FIXED_NOW - Duration::hours(1))],
    )
    .await;
    let c = conversation(&t);
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    for i in 0..8 {
        r.messages()
            .insert_if_new(Message {
                id: MessageId::new_v7(),
                workspace_id: t.w.ws,
                conversation_id: c,
                direction: Direction::Outbound,
                author: Author::System,
                body: format!("yanıt {i}"),
                external_id: Some(format!("m-sent-{i}")),
                status: MsgStatus::Sent,
                cost_minor: None,
                at: FIXED_NOW - Duration::minutes(50) + Duration::minutes(i),
            })
            .await
            .unwrap();
    }
    // An automatic reply's draft waiting for approval: not counted until it goes.
    let held = MessageId::new_v7();
    r.messages()
        .insert_if_new(Message {
            id: held,
            workspace_id: t.w.ws,
            conversation_id: c,
            direction: Direction::Outbound,
            author: Author::Agent,
            body: "Taslak".into(),
            external_id: None,
            status: MsgStatus::Queued,
            cost_minor: None,
            at: FIXED_NOW - Duration::minutes(30),
        })
        .await
        .unwrap();
    r.outbox()
        .insert(jt_app::ports::inbox::OutboxRow {
            id: uuid::Uuid::now_v7(),
            workspace_id: t.w.ws,
            conversation_id: c,
            message_id: held,
            capability_id: t.cap,
            intent: json!({"kind": "reply", "auto_reply": {"run_id": uuid::Uuid::now_v7()}}),
            expected_generation: 0,
            fence_snapshot: None,
            conversation_merged: false,
            state: "held".into(),
            attempts: 0,
            last_error: None,
            created_at: FIXED_NOW - Duration::minutes(30),
            updated_at: FIXED_NOW - Duration::minutes(30),
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    // Eight sent: an image with its text makes ten, and goes (the held draft not counted).
    let file = upload(&t, "image/png", &png()).await;
    let with_image = || -> ReplyInput {
        serde_json::from_value(
            json!({"text": "Katalog", "intent": "reply", "files": [{"file_id": file}]}),
        )
        .unwrap()
    };
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-image-1".into(),
        cost_minor: None,
    }));
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-text-1".into(),
        cost_minor: None,
    }));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_image())
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    assert_eq!(out.text_state.as_deref(), Some("sent"));
    // Ten sent: nothing more, and an image with its text would be eleven and twelve.
    let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_image())
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "tiktok_message_limit");
    assert_eq!(t.tt.upload_calls().len(), 1);
}

/// A file TikTok's download address puts on a host this server may not reach is recorded as
/// unavailable, never as expired.
#[tokio::test]
async fn a_file_on_a_host_not_allowed_is_unavailable_not_expired() {
    let t = setup().await;
    read(
        &t,
        vec![draft(
            "m-image",
            true,
            "IMAGE",
            json!({"image": {"media_id": "v-image="}}),
            FIXED_NOW - Duration::minutes(1),
        )],
    )
    .await;
    t.tt.push_conversation_media(Err(jt_connector::ConnectorError::permanent_because(
        jt_connector::Cause::MediaUnfetched,
        "TikTok's download host is not allowed for the tiktok connector",
    )));
    let report = jobs::run_inbox_media(&t.w.deps, FIXED_NOW + Duration::minutes(1)).await;
    assert_eq!(report.failed, 0, "{report:?}");
    let rows = media_of(&t.w.uow.snapshot(), t.w.ws);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, MediaState::Failed);
    assert_eq!(
        rows[0].reason,
        Some(jt_app::ports::message_media::MediaReason::Unavailable)
    );
}

#[tokio::test]
async fn erasing_a_tiktok_contact_leaves_nothing_of_them() {
    let t = setup().await;
    read(
        &t,
        vec![
            text(
                "m-1",
                "Adım Ayşe, numaram 0532 000 00 00",
                FIXED_NOW - Duration::minutes(5),
            ),
            draft(
                "m-2",
                true,
                "IMAGE",
                json!({"image": {"media_id": "v-image="}}),
                FIXED_NOW - Duration::minutes(4),
            ),
        ],
    )
    .await;
    let snapshot = t.w.uow.snapshot();
    let person = snapshot
        .inbox
        .identities
        .iter()
        .find(|i| i.channel == jt_inbox::IdentityChannel::TiktokDm)
        .unwrap()
        .person_id;
    jt_app::usecases::inbox::erasure::erase(
        &t.w.deps,
        &t.w.owner_ctx,
        person,
        serde_json::from_value(json!({"confirm": true})).unwrap(),
    )
    .await
    .unwrap();
    let after = t.w.uow.snapshot();
    // Its events keep nothing of the person: no words, no ids of theirs, no conversation id.
    for e in after
        .inbound_events
        .iter()
        .filter(|e| e.event.provider == Provider::Tiktok)
    {
        let text = e.event.payload.to_string();
        for gone in [CUSTOMER, CONVERSATION, "Ayşe", "0532", "v-image="] {
            assert!(!text.contains(gone), "{gone}: {text}");
        }
        assert!(e.raw.is_none());
    }
    assert!(
        after
            .inbox
            .identities
            .iter()
            .all(|i| i.channel != jt_inbox::IdentityChannel::TiktokDm)
    );
    assert!(
        media_of(&after, t.w.ws)
            .iter()
            .all(|r| r.state == MediaState::Deleted && r.provider_media_id.is_none())
    );
    // What TikTok gives back of them later (a read-back, a poll) is masked as it is stored, and
    // filed as nothing.
    read(
        &t,
        vec![text(
            "m-3",
            "Ben yine Ayşe",
            FIXED_NOW - Duration::minutes(1),
        )],
    )
    .await;
    let last = t.w.uow.snapshot();
    let masked = last
        .inbound_events
        .iter()
        .find(|e| e.event.external_id == "tiktok-dm:m-3")
        .unwrap();
    assert_eq!(masked.event.payload["erased_identity"], true);
    assert!(!masked.event.payload.to_string().contains("Ayşe"));
    assert!(
        last.inbox
            .messages
            .iter()
            .all(|m| m.body != "Ben yine Ayşe")
    );
}

#[tokio::test]
async fn the_inbox_lists_tiktok_as_a_platform_of_its_own() {
    let t = setup().await;
    let out = platforms::list(&t.w.deps, &t.w.owner_ctx).await.unwrap();
    let tiktok = out
        .items
        .iter()
        .find(|p| p.platform == "tiktok_dm")
        .unwrap();
    assert!(tiktok.connected);
    assert_eq!(tiktok.conversations, 0);
    assert!(out.keys.contains(&"tiktok_dm".to_owned()));
    read(
        &t,
        vec![text("m-1", "Merhaba", FIXED_NOW - Duration::minutes(5))],
    )
    .await;
    let out = platforms::list(&t.w.deps, &t.w.owner_ctx).await.unwrap();
    let tiktok = out
        .items
        .iter()
        .find(|p| p.platform == "tiktok_dm")
        .unwrap();
    assert_eq!(tiktok.conversations, 1);
    // The conversations list takes it as its platform.
    let page = conversations::list(
        &t.w.deps,
        &t.w.owner_ctx,
        serde_json::from_value(json!({"queue": "all", "platform": "tiktok_dm"})).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].channel, Some(jt_inbox::Channel::TiktokDm));
}

#[tokio::test]
async fn the_hourly_renewal_renews_a_tiktok_messaging_token_and_seals_the_new_one() {
    let t = setup().await;
    let renewed = Credential::OAuth {
        access_token: "act.renewed-token".into(),
        refresh_token: Some("rft.renewed-refresh".into()),
        expires_at: Some(FIXED_NOW + Duration::hours(24)),
        scopes: vec![
            "tiktok_dm:message.list.send".into(),
            format!("tiktok_dm:open_id:{BUSINESS}"),
        ],
    };
    t.tt.push_refresh(Ok(Some(renewed.clone())));
    let report = jobs::run_refresh_tokens(&t.w.deps, FIXED_NOW).await;
    assert_eq!((report.changed, report.failed), (1, 0), "{report:?}");
    let stored =
        t.w.uow
            .snapshot()
            .capabilities
            .into_iter()
            .find(|s| s.capability.id == t.cap)
            .unwrap();
    let plain = t.w.deps.seal.open(t.w.ws, &stored.sealed.unwrap()).unwrap();
    assert_eq!(
        serde_json::from_slice::<Credential>(&plain).unwrap(),
        renewed
    );
    // A refused renewal (the refresh token is spent or revoked) asks for a reconnection.
    t.tt.push_refresh(Err(jt_connector::ConnectorError::auth(
        "HTTP 200 40105: Access token is invalid",
    )));
    let report = jobs::run_refresh_tokens(&t.w.deps, FIXED_NOW).await;
    assert_eq!(report.failed, 1, "{report:?}");
    let capability =
        t.w.uow
            .snapshot()
            .capabilities
            .into_iter()
            .find(|s| s.capability.id == t.cap)
            .unwrap()
            .capability;
    assert_eq!(capability.status, StoredStatus::Unreachable);
    assert_eq!(capability.connector_public["reconnect_required"], true);
}

/// TikTok's own limits decide, not Meta's day: thirty hours on, an answer still goes, and the
/// conversation said so beforehand.
#[tokio::test]
async fn an_answer_goes_after_a_day_within_tiktoks_limits() {
    let t = setup().await;
    read(
        &t,
        vec![text("m-1", "Merhaba", FIXED_NOW - Duration::hours(30))],
    )
    .await;
    let c = conversation(&t);
    let seen = jt_app::usecases::inbox::conversations::get(&t.w.deps, &t.w.owner_ctx, c)
        .await
        .unwrap()
        .reply
        .unwrap();
    assert!(seen.open && seen.until.is_none(), "{seen:?}");
    t.tt.push_send_text(Ok(SendReceipt {
        provider_id: "m-late".into(),
        cost_minor: None,
    }));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, reply("Geç oldu, buyurun"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
}

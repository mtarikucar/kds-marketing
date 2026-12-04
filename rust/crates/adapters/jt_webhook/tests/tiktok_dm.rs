//! TikTok's Business Messaging webhooks through the gate (`POST /hooks/tiktok_dm`), over the
//! in-memory fakes and a scripted TikTok: a signature, when one comes, checked over the raw body
//! before anything is read (HMAC-SHA256 under the messaging app's secret over `"{t}.{body}"`), a
//! bad or stale one counted and the delivery taken as the hint it only is, as one without a
//! signature; the conversation it names read back from TikTok with the account's own token, its
//! messages stored once however many deliveries name it; nothing of a delivery itself ever
//! stored; and what names no conversation, another app, or an account nobody holds acknowledged
//! and dropped. The bodies are the official page's examples ("Subscribe to Business Messaging
//! Webhook events via Webhooks API"), their placeholders filled with invented values.

mod support;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use hmac::{Hmac, KeyInit, Mac};
use jt_app::ports::connectors::{ChatRead, InboundEventDraft};
use jt_connector::{EventKind, Provider};
use jt_testkit::fakes::{FIXED_NOW, ScriptedConnector, ScriptedRegistry};
use jt_webhook::counters;
use serde_json::json;
use sha2::Sha256;
use support::*;
use time::Duration;

/// The messaging app's id and secret of [`jt_testkit::fakes::FakeAppConfig::with_all_apps`].
const APP_ID: &str = "tiktok-dm-app-id";
const SECRET: &str = "tiktok-dm-secret";
/// The connected business account's open id.
const BUSINESS: &str = "b1d2f34d-5b6c-78fb-91c2-cd345678912b";
const CONVERSATION: &str = "a1AbcBdeCfghDijkEF2b3+lmGn==";

/// A delivery as TikTok sends it: `content` a serialized JSON string naming the conversation.
fn body(event: &str, client_key: &str) -> Vec<u8> {
    let content = json!({
        "from": "vappe256", "to": "userxyz", "unique_identifier": "u-1",
        "from_user": {"id": "u-1", "role": "personal_account"},
        "to_user": {"id": BUSINESS, "role": "business_account"},
        "conversation_id": CONVERSATION, "message_id": "m-1", "timestamp": 1701090879815_i64,
        "type": "text", "text": {"body": "A DELIVERY'S WORDS ARE NEVER KEPT"},
        "scene_type": 0, "is_follower": true, "message_tag": {"source": "APP"}
    });
    serde_json::to_vec(&json!({
        "client_key": client_key,
        "event": event,
        "create_time": FIXED_NOW.unix_timestamp(),
        "user_openid": BUSINESS,
        "content": content.to_string(),
    }))
    .unwrap()
}

fn signature(secret: &str, body: &[u8], at: time::OffsetDateTime) -> String {
    let t = at.unix_timestamp().to_string();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(t.as_bytes());
    mac.update(b".");
    mac.update(body);
    format!("t={t},s={}", hex::encode(mac.finalize().into_bytes()))
}

fn post(body: &[u8], signature: Option<&str>) -> Request<Body> {
    let mut req =
        Request::post("/hooks/tiktok_dm").header(header::CONTENT_TYPE, "application/json");
    if let Some(signature) = signature {
        req = req.header("Tiktok-Signature", signature);
    }
    req.body(Body::from(body.to_vec())).unwrap()
}

/// The customer's message TikTok answers the read with, as the adapter stores it.
fn message() -> InboundEventDraft {
    InboundEventDraft {
        external_id: "tiktok-dm:m-1".into(),
        kind: EventKind::Message,
        payload: json!({"surface": "tiktok_dm", "message_id": "m-1",
            "tiktok_conversation": CONVERSATION, "type": "TEXT", "text": "Merhaba",
            "sender": {"id": "u-1", "role": "PERSONAL_ACCOUNT"},
            "recipient": {"id": BUSINESS, "role": "BUSINESS_ACCOUNT"}}),
        occurred_at: Some(FIXED_NOW - Duration::minutes(1)),
    }
}

/// The world with a connected `tiktok_dm` account (its messaging credential sealed as the use
/// cases seal it) and a scripted TikTok behind it.
async fn dm_world() -> (World, Arc<ScriptedConnector>) {
    use jt_app::ports::UnitOfWork;
    use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
    let mut w = World::new().await;
    let mut c = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: "tiktok_dm".into(),
            name: "Figurunica".into(),
            external_id: Some(BUSINESS.into()),
            ..NewCapability::default()
        },
        FIXED_NOW,
    )
    .unwrap();
    c.status = StoredStatus::Verified;
    c.last_verified_at = Some(FIXED_NOW);
    let cred = jt_connector::Credential::OAuth {
        access_token: "act.private".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec![format!("tiktok_dm:open_id:{BUSINESS}")],
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let mut t = w.uow.tenant(w.ws).await.unwrap();
    t.capabilities().insert(c, Some(sealed)).await.unwrap();
    t.commit().await.unwrap();
    let tt = Arc::new(ScriptedConnector::new(Provider::Tiktok));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(tt.clone()));
    (w, tt)
}

/// Waits (up to two seconds) for TikTok to have been asked `n` reads.
async fn reads(tt: &ScriptedConnector, n: usize) -> Vec<String> {
    for _ in 0..200 {
        let calls = tt.chat_read_calls();
        if calls.len() >= n {
            // Let the read store what it got.
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            return calls;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    tt.chat_read_calls()
}

fn tiktok_events(w: &World) -> Vec<jt_testkit::fakes::StoredInboundEvent> {
    w.uow
        .snapshot()
        .inbound_events
        .into_iter()
        .filter(|e| e.event.provider == Provider::Tiktok)
        .collect()
}

#[tokio::test]
async fn a_signed_delivery_has_its_conversation_read_back_and_nothing_of_it_kept() {
    let (w, tt) = dm_world().await;
    tt.push_chat_read(Ok(ChatRead {
        drafts: vec![message()],
        foreign: 0,
    }));
    let raw = body("im_receive_msg", APP_ID);
    let sig = signature(SECRET, &raw, FIXED_NOW - Duration::seconds(10));
    let (status, _) = answer(&w.app(), post(&raw, Some(&sig))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reads(&tt, 1).await, [CONVERSATION]);
    let events = tiktok_events(&w);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event.external_id, "tiktok-dm:m-1");
    // What is stored is TikTok's answer to the read, never the delivery: no raw body, none of
    // its words.
    assert!(events[0].raw.is_none());
    assert_eq!(events[0].event.payload["text"], "Merhaba");
    assert!(!format!("{:?}", w.uow.snapshot().inbound_events).contains("NEVER KEPT"));
}

/// A signature that fails its check (another secret, another body, too old, malformed) does not
/// drop a real message: the delivery is counted and read back as an unsigned hint, since nothing
/// of it is taken but the conversation to read with the account's own token
/// (`jt_webhook::TIKTOK_DM_REQUIRE_SIGNATURE` is off).
#[tokio::test]
async fn a_bad_or_stale_signature_is_counted_and_the_delivery_still_read_as_a_hint() {
    let (w, tt) = dm_world().await;
    let before = counters();
    let raw = body("im_receive_msg", APP_ID);
    tt.push_chat_read(Ok(ChatRead {
        drafts: vec![message()],
        foreign: 0,
    }));
    for sig in [
        signature("another-secret", &raw, FIXED_NOW),
        signature(SECRET, b"another body", FIXED_NOW),
        signature(SECRET, &raw, FIXED_NOW - Duration::minutes(10)),
        "t=1,s=zz".to_owned(),
    ] {
        let (status, _) = answer(&w.app(), post(&raw, Some(&sig))).await;
        assert_eq!(status, StatusCode::OK, "{sig}");
    }
    let after = counters();
    assert!(after.badly_signed_tiktok_dm >= before.badly_signed_tiktok_dm + 4);
    assert!(!reads(&tt, 1).await.is_empty());
    let events = tiktok_events(&w);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event.payload["text"], "Merhaba");
    // Without the messaging app nothing is taken at all.
    let rejected = counters().rejected_tiktok_dm;
    let (status, _) = answer(&w.without_apps().app(), post(&raw, None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(counters().rejected_tiktok_dm > rejected);
}

#[tokio::test]
async fn an_unsigned_delivery_is_only_a_hint_and_one_message_is_stored_once_whatever_names_it() {
    let (w, tt) = dm_world().await;
    let before = counters().unsigned_tiktok_dm;
    for _ in 0..3 {
        tt.push_chat_read(Ok(ChatRead {
            drafts: vec![message()],
            foreign: 0,
        }));
    }
    let raw = body("im_receive_msg", APP_ID);
    let (status, _) = answer(&w.app(), post(&raw, None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reads(&tt, 1).await.len(), 1);
    // The same delivery again, and the echo of the business's own message naming the same
    // conversation: read again, nothing stored twice.
    let (status, _) = answer(&w.app(), post(&raw, None)).await;
    assert_eq!(status, StatusCode::OK);
    reads(&tt, 2).await;
    let echo = body("im_send_msg", APP_ID);
    let (status, _) = answer(&w.app(), post(&echo, None)).await;
    assert_eq!(status, StatusCode::OK);
    reads(&tt, 3).await;
    assert_eq!(tiktok_events(&w).len(), 1);
    assert!(counters().unsigned_tiktok_dm >= before + 3);
}

/// Deliveries naming an account and ever new conversations (made up, or a real flood) cost that
/// account at most `MAX_HINT_READS_PER_MINUTE` reads a minute: the rest are acknowledged, counted
/// and dropped, for the poll to catch up.
#[tokio::test]
async fn an_accounts_hints_start_a_bounded_number_of_reads_a_minute() {
    use jt_app::usecases::inbox::tiktok::MAX_HINT_READS_PER_MINUTE;
    let (w, tt) = dm_world().await;
    let before = counters().throttled_tiktok_dm;
    let past = 5;
    let template = String::from_utf8(body("im_receive_msg", APP_ID)).unwrap();
    for i in 0..(MAX_HINT_READS_PER_MINUTE as usize + past) {
        let raw = template.replace(CONVERSATION, &format!("conv-{i}"));
        let (status, _) = answer(&w.app(), post(raw.as_bytes(), None)).await;
        assert_eq!(status, StatusCode::OK);
    }
    assert!(counters().throttled_tiktok_dm >= before + past as u64);
    let read = reads(&tt, MAX_HINT_READS_PER_MINUTE as usize).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(read.len(), MAX_HINT_READS_PER_MINUTE as usize);
    assert_eq!(
        tt.chat_read_calls().len(),
        MAX_HINT_READS_PER_MINUTE as usize
    );
}

#[tokio::test]
async fn what_names_no_conversation_another_app_or_no_held_account_is_acknowledged_and_dropped() {
    let (w, tt) = dm_world().await;
    let before = counters().dropped_tiktok_dm;
    for raw in [
        // A read receipt, a message from the EEA, a setting's change: no conversation to read.
        body("im_mark_read_msg", APP_ID),
        body("im_receive_msg_eu", APP_ID),
        body("im_auto_message_config_update", APP_ID),
        // Another app's delivery.
        body("im_receive_msg", "another-app"),
        // Not a webhook at all.
        b"not json".to_vec(),
    ] {
        let (status, _) = answer(&w.app(), post(&raw, None)).await;
        assert_eq!(status, StatusCode::OK);
    }
    // An account nobody here holds.
    let other = String::from_utf8(body("im_receive_msg", APP_ID))
        .unwrap()
        .replace(BUSINESS, "someone-else");
    let (status, _) = answer(&w.app(), post(other.as_bytes(), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(counters().dropped_tiktok_dm >= before + 6);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(tt.chat_read_calls().is_empty());
    assert!(tiktok_events(&w).is_empty());
}

#[tokio::test]
async fn the_posting_apps_webhook_is_untouched() {
    let (w, _) = dm_world().await;
    // A messaging delivery sent to the posting app's address is that app's: refused unsigned.
    let raw = body("im_receive_msg", APP_ID);
    let (status, _) = answer(
        &w.app(),
        Request::post("/hooks/tiktok")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(raw))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

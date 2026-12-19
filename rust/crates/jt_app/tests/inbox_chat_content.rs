//! Every kind of chat content (`usecases::inbox::consumer`, `usecases::inbox::story`, migration
//! `0062_chat_content_every_kind`), end to end over the fakes: a WhatsApp place, contact cards, a
//! reaction, an order, a form's answers and anything not supported are stored as readable text; a
//! message its sender deleted keeps nothing of what it said or carried; the business's edits from
//! the WhatsApp Business app are applied; a shared history's placeholders get their files; a
//! story is read for the person looking and never kept; and none of it does anything for an erased
//! person. Every name, number, address and file here is invented.

mod support;

use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{InboundEventDraft, Media};
use jt_app::ports::message_media::{MediaDirection, MediaKind, MediaReason, MediaState};
use jt_app::usecases::inbox::conversations::{self, MessagesInput};
use jt_app::usecases::inbox::{consumer, erasure, story};
use jt_app::usecases::jobs;
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{ConnectorError, Credential, InboundEvent, InboundEventId, Provider};
use jt_inbox::{Direction, Message};
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{FIXED_NOW, ScriptedConnector, ScriptedRegistry, media_of};
use serde_json::{Value, json};
use support::*;
use time::Duration;
use time::format_description::well_known::Rfc3339;

/// The Instagram account of the fixtures.
const IG_ACCOUNT: &str = "17841400000000001";
/// The WhatsApp number of the fixtures.
const NUMBER: &str = "5555555555";
/// The Instagram photo, story mention and story reply of `instagram_attachments`.
const IG_PHOTO: &str = "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP";
const IG_STORY: &str = "aWdfZAG1faXRlbTpURVNULUlHLVNUT1JZ";
const IG_REPLY: &str = "aWdfZAG1faXRlbTpURVNULUlHLVJFUExZ";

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

/// Stores every event of fixture `file` on `cap` (one second apart, from `from`) and consumes
/// them.
async fn deliver(t: &T, cap: CapabilityId, file: &str, from: i64) {
    for (i, draft) in drafts(file).into_iter().enumerate() {
        put(t, cap, draft, from + i as i64).await;
    }
    consume(t).await;
}

async fn consume(t: &T) {
    let report = jobs::run_inbox_consume(&t.w.deps, FIXED_NOW + Duration::minutes(1)).await;
    assert_eq!(report.failed, 0, "{report:?}");
}

fn find(t: &T, external: &str) -> Option<Message> {
    t.w.uow
        .snapshot()
        .inbox
        .messages
        .into_iter()
        .find(|m| m.external_id.as_deref() == Some(external))
}

fn message(t: &T, external: &str) -> Message {
    find(t, external).unwrap_or_else(|| panic!("no message {external}"))
}

/// The outcome the consumer recorded for the event of provider id `external`.
fn outcome(t: &T, external: &str) -> String {
    let s = t.w.uow.snapshot();
    let event = s
        .inbound_events
        .iter()
        .find(|e| e.event.external_id == external)
        .unwrap_or_else(|| panic!("no event {external}"))
        .event
        .id;
    s.inbox
        .consumption
        .iter()
        .find(|c| c.event_id == event)
        .and_then(|c| c.outcome.as_ref())
        .map(|o| o.outcome.clone())
        .unwrap_or_default()
}

fn event_payload(t: &T, external: &str) -> Value {
    t.w.uow
        .snapshot()
        .inbound_events
        .into_iter()
        .find(|e| e.event.external_id == external)
        .unwrap_or_else(|| panic!("no event {external}"))
        .event
        .payload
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

/// An MP4 video's `ftyp` box, then invented frames.
fn mp4() -> Vec<u8> {
    let mut out = 24u32.to_be_bytes().to_vec();
    out.extend_from_slice(b"ftypisom\x00\x00\x02\x00isommp42");
    out.extend_from_slice(b"\x00\x00\x00\x08freeINVENTED-FRAMES");
    out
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

#[tokio::test]
async fn whatsapp_places_contacts_reactions_orders_and_forms_are_stored_as_readable_text() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    deliver(&t, wa, "whatsapp_content", 0).await;
    for (wamid, body) in [
        ("wamid.TEST-TEXT-1", "Vazonuz kaç cm?"),
        (
            "wamid.TEST-LOCATION-1",
            "[location: Örnek Atölye]\nÖrnek Sk. No:1, Kadıköy, İstanbul\n41.0082, 28.9784",
        ),
        (
            "wamid.TEST-CONTACTS-1",
            "[contact: Mehmet Örnek]\nMehmet Örnek: +90 555 222 33 44, mehmet@example.invalid",
        ),
        ("wamid.TEST-REACTION-1", "[reaction: ❤️]"),
        (
            "wamid.TEST-ORDER-1",
            "[order]\nHediye paketi olsun\n2 x VAZO-01 450 TRY\n1 x TABAK-07 99.9 TRY",
        ),
        (
            "wamid.TEST-FORM-1",
            "[form reply]\nSent\nadet: 2\nolcu: 30 cm",
        ),
        ("wamid.TEST-UNSUPPORTED-1", "[unsupported]"),
        (
            "wamid.TEST-ECHO-LOCATION-1",
            "[location: Örnek Atölye]\n41.0082, 28.9784",
        ),
    ] {
        assert_eq!(message(&t, wamid).body, body, "{wamid}");
    }
    // No link of the place and no token of the form is kept in any message.
    for m in t.w.uow.snapshot().inbox.messages {
        assert!(!m.body.contains("example.invalid/place"), "{}", m.body);
        assert!(!m.body.contains("INVENTED-FLOW-TOKEN"), "{}", m.body);
    }
    // A reaction is an inbound message as before; one taken back stores nothing at all.
    let reaction = message(&t, "wamid.TEST-REACTION-1");
    assert_eq!(reaction.direction, Direction::Inbound);
    assert_eq!(outcome(&t, "wamid.TEST-REACTION-1"), "consumed");
    assert!(find(&t, "wamid.TEST-REACTION-2").is_none());
    assert_eq!(outcome(&t, "wamid.TEST-REACTION-2"), "reaction_removed");
    // None of them carries a file.
    assert!(media_of(&t.w.uow.snapshot(), t.w.ws).is_empty());
}

#[tokio::test]
async fn a_whatsapp_message_stored_blank_before_reads_as_its_marker_on_first_view() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    deliver(&t, wa, "whatsapp_content", 0).await;
    let place = message(&t, "wamid.TEST-LOCATION-1");
    // As the release before stored it: no text.
    t.w.uow.edit(|s| {
        for m in s.inbox.messages.iter_mut().filter(|m| m.id == place.id) {
            m.body = String::new();
        }
    });
    let page = conversations::messages(
        &t.w.deps,
        &t.w.owner_ctx,
        place.conversation_id,
        MessagesInput {
            cursor: None,
            limit: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let view = page
        .items
        .iter()
        .find(|m| m.message.id == place.id)
        .unwrap();
    assert!(view.message.body.starts_with("[location: Örnek Atölye]"));
    assert!(
        message(&t, "wamid.TEST-LOCATION-1")
            .body
            .starts_with("[location")
    );
}

#[tokio::test]
async fn an_instagram_message_its_customer_unsent_keeps_nothing_and_changes_nothing_else() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments", 0).await;
    t.meta
        .push_webhook_media(Ok(Some(media("image/jpeg", &jpeg()))));
    job(&t, 1).await;
    let photo = message(&t, IG_PHOTO);
    let rows: Vec<_> = media_of(&t.w.uow.snapshot(), t.w.ws)
        .into_iter()
        .filter(|r| r.message_id == photo.id)
        .collect();
    assert_eq!(rows[0].state, MediaState::Stored);
    let kept = rows[0].file_id.unwrap();
    assert!(t.files.files.lock().unwrap().contains_key(&(t.w.ws, kept)));
    let before = t.w.uow.snapshot();
    let conversation = before.inbox.conversations[0].clone();

    deliver(&t, ig, "instagram_unsent", 100).await;

    // The message reads as deleted; its file's row ends deleted and its bytes are gone.
    let after = message(&t, IG_PHOTO);
    assert_eq!(after.body, "[deleted]");
    assert_eq!(
        (after.at, after.direction, after.status.clone()),
        (photo.at, photo.direction, photo.status.clone())
    );
    let row = media_of(&t.w.uow.snapshot(), t.w.ws)
        .into_iter()
        .find(|r| r.message_id == photo.id)
        .unwrap();
    assert_eq!(
        (row.state, row.reason, row.file_id, row.filename.as_str()),
        (MediaState::Deleted, Some(MediaReason::Unsent), None, "")
    );
    assert!(!t.files.files.lock().unwrap().contains_key(&(t.w.ws, kept)));
    // Its event is masked: no address, nothing readable, marked unsent.
    let event = event_payload(&t, IG_PHOTO);
    assert_eq!(event["unsent"], true);
    assert!(!event.to_string().contains("lookaside"), "{event}");
    assert_eq!(event["messaging"]["message"]["attachments"], "");
    // Nothing else changed: no new message, the conversation's state and times, the journey.
    let now = t.w.uow.snapshot();
    assert_eq!(now.inbox.messages.len(), before.inbox.messages.len());
    let c = &now.inbox.conversations[0];
    assert_eq!(
        (
            c.state.clone(),
            c.last_inbound_at,
            c.last_outbound_at,
            c.updated_at
        ),
        (
            conversation.state.clone(),
            conversation.last_inbound_at,
            conversation.last_outbound_at,
            conversation.updated_at
        )
    );
    assert_eq!(now.inbox.events.len(), before.inbox.events.len());
    assert_eq!(outcome(&t, &format!("{IG_PHOTO}:deleted")), "consumed");
    // A deletion for a message never stored stores nothing.
    assert_eq!(
        outcome(&t, "aWdfZAG1faXRlbTpURVNULUlHLU5FVkVSLVNUT1JFRA==:deleted"),
        "unsent_unknown"
    );
    // The job fetches nothing for it, and the thread shows it deleted.
    let calls = t.meta.webhook_media_calls().len();
    job(&t, 600).await;
    assert_eq!(t.meta.webhook_media_calls().len(), calls);
}

/// A message whose event was masked by its deletion before it was filed (the deletion was
/// consumed first, the message's event read again afterwards) is never filed: the consumer's
/// `unsent` path. In one sweep that read the message's event before the deletion masked it, the
/// message is filed deleted instead (the deletion is found by its key): either way nothing of it
/// is kept.
#[tokio::test]
async fn a_message_whose_event_was_masked_before_it_was_filed_is_never_filed() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    put(&t, ig, drafts("instagram_unsent").remove(0), 0).await;
    put(&t, ig, drafts("instagram_attachments").remove(0), 1).await;
    let stored = |external: &str| {
        t.w.uow
            .snapshot()
            .inbound_events
            .into_iter()
            .find(|e| e.event.external_id == external)
            .unwrap()
            .event
    };
    let now = FIXED_NOW + Duration::minutes(1);
    let deletion = stored(&format!("{IG_PHOTO}:deleted"));
    assert_eq!(
        consumer::consume_event(&t.w.deps, &deletion, now)
            .await
            .unwrap(),
        "unsent_unknown"
    );
    let original = stored(IG_PHOTO);
    assert_eq!(original.payload["unsent"], true, "masked while it waited");
    assert_eq!(
        consumer::consume_event(&t.w.deps, &original, now)
            .await
            .unwrap(),
        "unsent"
    );
    assert!(find(&t, IG_PHOTO).is_none());
    assert!(t.w.uow.snapshot().inbox.conversations.is_empty());
    assert!(media_of(&t.w.uow.snapshot(), t.w.ws).is_empty());
}

/// The same two events consumed in one sweep (the message's event read before the deletion
/// masked it): the message is filed deleted, keeping nothing.
#[tokio::test]
async fn a_message_and_its_earlier_deletion_in_one_sweep_keep_nothing() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    put(&t, ig, drafts("instagram_unsent").remove(0), 0).await;
    put(&t, ig, drafts("instagram_attachments").remove(0), 1).await;
    consume(&t).await;
    assert_eq!(message(&t, IG_PHOTO).body, "[deleted]");
    assert_eq!(event_payload(&t, IG_PHOTO)["unsent"], true);
    assert!(media_of(&t.w.uow.snapshot(), t.w.ws).is_empty());
    assert_eq!(
        t.w.uow.snapshot().inbox.conversations[0].last_inbound_at,
        None
    );
}

/// A message delivered after its deletion was consumed (Meta retried a delivery that failed on
/// our side) is filed deleted: nothing of it, no file, no window, no reply; and a deletion
/// delivered twice is one.
#[tokio::test]
async fn a_message_delivered_after_its_deletion_is_filed_deleted() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_unsent", 0).await;
    let stored = t.w.uow.snapshot().inbound_events.len();
    // The same deletion again stores nothing more.
    deliver(&t, ig, "instagram_unsent", 10).await;
    assert_eq!(t.w.uow.snapshot().inbound_events.len(), stored);
    assert!(t.w.uow.snapshot().inbox.messages.is_empty());
    put(&t, ig, drafts("instagram_attachments").remove(0), 20).await;
    consume(&t).await;
    let m = message(&t, IG_PHOTO);
    assert_eq!(
        (m.body.as_str(), m.direction),
        ("[deleted]", Direction::Inbound)
    );
    assert_eq!(outcome(&t, IG_PHOTO), "unsent");
    assert!(media_of(&t.w.uow.snapshot(), t.w.ws).is_empty());
    let event = event_payload(&t, IG_PHOTO);
    assert_eq!(event["unsent"], true);
    assert!(!event.to_string().contains("lookaside"), "{event}");
    let s = t.w.uow.snapshot();
    let c = &s.inbox.conversations[0];
    assert_eq!(c.last_inbound_at, None, "no reply window opens");
    assert!(s.inbox.events.is_empty(), "no journey moves");
    assert!(s.auto_reply.queue.is_empty(), "nothing is answered");
    let calls = t.meta.webhook_media_calls().len();
    job(&t, 600).await;
    assert_eq!(t.meta.webhook_media_calls().len(), calls);
}

/// A deletion races a page read that fills the message's blank body in meanwhile: the body ends
/// deleted whatever it was a moment before.
#[tokio::test]
async fn a_deletion_leaves_no_body_a_page_read_filled_in_meanwhile() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments", 0).await;
    const POST: &str = "aWdfZAG1faXRlbTpURVNULUlHLVBPU1Q=";
    // As the release before stored it: no text.
    t.w.uow.edit(|s| {
        for m in s.inbox.messages.iter_mut() {
            if m.external_id.as_deref() == Some(POST) {
                m.body = String::new();
            }
        }
    });
    // Right after the deletion read the message, a page read gives it its marker.
    t.w.uow.after_message_lookup(|s| {
        for m in s.inbox.messages.iter_mut() {
            if m.external_id.as_deref() == Some(POST) {
                m.body = "[shared post: Yeni sezon vazolar]".into();
            }
        }
    });
    let mut deletion = drafts("instagram_unsent").remove(0);
    deletion.external_id = format!("{POST}:deleted");
    deletion.payload["messaging"]["message"]["mid"] = json!(POST);
    put(&t, ig, deletion, 100).await;
    consume(&t).await;
    assert_eq!(message(&t, POST).body, "[deleted]");
}

/// After a person's real erasure, a deletion of one of their messages does nothing: its event is
/// masked at intake and dropped.
#[tokio::test]
async fn an_erased_persons_deletion_does_nothing() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments", 0).await;
    erase_the_person(&t).await;
    let before = t.w.uow.snapshot();
    deliver(&t, ig, "instagram_unsent", 100).await;
    let after = t.w.uow.snapshot();
    assert_eq!(after.inbox.messages, before.inbox.messages);
    assert_eq!(media_of(&after, t.w.ws), media_of(&before, t.w.ws));
    assert_eq!(
        outcome(&t, &format!("{IG_PHOTO}:deleted")),
        "erased_identity_drop"
    );
}

/// After a person's real erasure their story cannot be looked at and nothing is asked of Meta,
/// at each layer: the erasure blanks the message (not a story any more); with its marker put
/// back, the event is masked (no address); with the event put back too, the person's erasure
/// alone refuses.
#[tokio::test]
async fn an_erased_persons_story_is_never_read() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments", 0).await;
    let story_message = message(&t, IG_STORY).id;
    let original = event_payload(&t, IG_STORY);
    erase_the_person(&t).await;
    assert_eq!(message(&t, IG_STORY).body, "");
    let e = story::open(&t.w.deps, &t.w.owner_ctx, story_message)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    t.w.uow.edit(|s| {
        for m in s
            .inbox
            .messages
            .iter_mut()
            .filter(|m| m.id == story_message)
        {
            m.body = "[story mention]".into();
        }
    });
    let e = story::open(&t.w.deps, &t.w.owner_ctx, story_message)
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "story_unavailable");
    t.w.uow.edit(|s| {
        for e in s.inbound_events.iter_mut() {
            if e.event.external_id == IG_STORY {
                e.event.payload = original.clone();
            }
        }
    });
    let e = story::open(&t.w.deps, &t.w.owner_ctx, story_message)
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "story_unavailable");
    assert!(t.meta.story_calls().is_empty());
}

#[tokio::test]
async fn the_business_apps_edit_and_deletion_reach_what_it_sent() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    deliver(&t, wa, "whatsapp_media", 0).await;
    deliver(&t, wa, "whatsapp_content", 20).await;
    t.meta.push_media(Err(ConnectorError::transient("down")));
    job(&t, 1).await;
    let photo = message(&t, "wamid.TEST-ECHO-PHOTO-1");
    let text = message(&t, "wamid.TEST-ECHO-TEXT-1");
    assert_eq!(text.body, "Merhaba, 30 cm ve 450 TL");
    let messages_before = t.w.uow.snapshot().inbox.messages.len();

    deliver(&t, wa, "whatsapp_app_changes", 100).await;

    // The edit replaces the text once; the deletion leaves nothing of the photo.
    let edited = message(&t, "wamid.TEST-ECHO-TEXT-1");
    assert_eq!(edited.body, "Merhaba, 30 cm ve 500 TL");
    assert_eq!(
        (edited.at, edited.direction),
        (text.at, Direction::Outbound)
    );
    assert_eq!(message(&t, "wamid.TEST-ECHO-PHOTO-1").body, "[deleted]");
    let row = media_of(&t.w.uow.snapshot(), t.w.ws)
        .into_iter()
        .find(|r| r.message_id == photo.id)
        .unwrap();
    assert_eq!(
        (row.state, row.reason, row.provider_media_id),
        (MediaState::Deleted, Some(MediaReason::Unsent), None)
    );
    let echo = event_payload(&t, "wamid.TEST-ECHO-PHOTO-1");
    assert_eq!(echo["unsent"], true);
    assert!(!echo.to_string().contains("Hazır"), "{echo}");
    // Neither became a message of its own.
    assert_eq!(t.w.uow.snapshot().inbox.messages.len(), messages_before);
    assert!(find(&t, "wamid.TEST-ECHO-EDIT-1").is_none());
    assert!(find(&t, "wamid.TEST-ECHO-REVOKE-1").is_none());
    // A deleted message is never edited back.
    let mut again = drafts("whatsapp_app_changes").remove(0);
    again.external_id = "wamid.TEST-ECHO-EDIT-2".into();
    again.payload["echo"]["id"] = json!("wamid.TEST-ECHO-EDIT-2");
    again.payload["echo"]["edit"]["original_message_id"] = json!("wamid.TEST-ECHO-PHOTO-1");
    put(&t, wa, again, 200).await;
    consume(&t).await;
    assert_eq!(message(&t, "wamid.TEST-ECHO-PHOTO-1").body, "[deleted]");
    // A revoke naming a customer's message deletes nothing of theirs.
    let mut theirs = drafts("whatsapp_app_changes").remove(1);
    theirs.external_id = "wamid.TEST-TEXT-1:revoked".into();
    theirs.payload["echo"]["id"] = json!("wamid.TEST-ECHO-REVOKE-2");
    theirs.payload["echo"]["revoke"]["original_message_id"] = json!("wamid.TEST-TEXT-1");
    put(&t, wa, theirs, 201).await;
    consume(&t).await;
    assert_eq!(message(&t, "wamid.TEST-TEXT-1").body, "Vazonuz kaç cm?");
    assert!(
        event_payload(&t, "wamid.TEST-TEXT-1")
            .get("unsent")
            .is_none()
    );
}

#[tokio::test]
async fn a_shared_historys_placeholder_gets_its_file_from_the_webhook_after_it() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    deliver(&t, wa, "whatsapp_history_media", 0).await;
    let photo = message(&t, "wamid.TEST-HISTORY-PHOTO-1");
    assert_eq!(photo.body, "[image]\nBunun gibi");
    assert_eq!(
        message(&t, "wamid.TEST-HISTORY-PLACE-1").body,
        "[location]\n41.0, 29.0"
    );
    let rows: Vec<_> = media_of(&t.w.uow.snapshot(), t.w.ws)
        .into_iter()
        .filter(|r| r.message_id == photo.id)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].kind,
            rows[0].direction,
            rows[0].state,
            rows[0].provider_media_id.as_deref()
        ),
        (
            MediaKind::Image,
            MediaDirection::Inbound,
            MediaState::Pending,
            Some("1500000000000201")
        )
    );
    // The business's own file, which names no customer, is not taken.
    assert_eq!(media_of(&t.w.uow.snapshot(), t.w.ws).len(), 1);
    // Fetched by its media id as any WhatsApp file.
    t.meta.push_media(Ok(Some(media("image/jpeg", &jpeg()))));
    job(&t, 1).await;
    assert_eq!(t.meta.media_calls()[0].0, "1500000000000201");
}

#[tokio::test]
async fn an_erased_persons_history_file_is_not_recorded() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    let all = drafts("whatsapp_history_media");
    let (files, history): (Vec<_>, Vec<_>) = all
        .into_iter()
        .partition(|d| d.external_id.starts_with("history-media:"));
    for (i, d) in history.into_iter().enumerate() {
        put(&t, wa, d, i as i64).await;
    }
    consume(&t).await;
    erase_the_person(&t).await;
    for (i, d) in files.into_iter().enumerate() {
        put(&t, wa, d, 50 + i as i64).await;
    }
    consume(&t).await;
    assert!(media_of(&t.w.uow.snapshot(), t.w.ws).is_empty());
    assert!(
        t.w.uow
            .snapshot()
            .inbox
            .messages
            .iter()
            .all(|m| m.body.is_empty())
    );
}

#[tokio::test]
async fn a_story_is_read_for_the_person_looking_and_never_kept() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_attachments", 0).await;
    let mention = message(&t, IG_STORY).id;
    let reply = message(&t, IG_REPLY).id;
    t.meta.push_story(Ok(Some(media("image/jpeg", &jpeg()))));
    let seen = story::open(&t.w.deps, &t.w.owner_ctx, mention)
        .await
        .unwrap();
    assert_eq!(seen.mime, "image/jpeg");
    assert_eq!(seen.bytes, jpeg());
    t.meta
        .push_story(Ok(Some(media("application/octet-stream", &mp4()))));
    let video = story::open(&t.w.deps, &t.w.owner_ctx, reply).await.unwrap();
    assert_eq!(video.mime, "video/mp4");
    // Read by the event's own address, for the conversation's capability; nothing kept.
    let calls = t.meta.story_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "instagram_dm");
    assert!(calls[0].1.contains("asset_id=17900000000000005"));
    assert!(calls[1].1.contains("asset_id=17900000000000006"));
    assert_eq!(calls[0].2, story::MAX_STORY_BYTES as usize);
    assert!(t.files.files.lock().unwrap().is_empty());
    assert!(
        media_of(&t.w.uow.snapshot(), t.w.ws)
            .iter()
            .all(|r| r.message_id != mention && r.message_id != reply)
    );
    // Each opening is in the ledger, without an address.
    let entries = t.w.entries("inbox.story.opened");
    assert_eq!(entries.len(), 2);
    assert!(!format!("{:?}", entries).contains("lookaside"));
    // A story the address no longer serves, or bytes that are no picture or video, are gone.
    t.meta.push_story(Err(ConnectorError::permanent(
        "the media file is no longer served",
    )));
    let e = story::open(&t.w.deps, &t.w.owner_ctx, mention)
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "story_unavailable");
    t.meta.push_story(Ok(Some(media("text/html", b"<html>"))));
    let e = story::open(&t.w.deps, &t.w.owner_ctx, mention)
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "story_unavailable");
    // A message that is no story, and another workspace, are refused.
    let photo = message(&t, IG_PHOTO).id;
    let e = story::open(&t.w.deps, &t.w.owner_ctx, photo)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    let (_, other) = t.w.other_workspace().await;
    let e = story::open(&t.w.deps, &other, mention).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(t.meta.story_calls().len(), 4);
}

/// The parsed events of webhook body `body`.
fn parsed(body: Value) -> Vec<InboundEventDraft> {
    jt_meta::webhook::parse(body.to_string().as_bytes())
        .unwrap()
        .into_iter()
        .map(|p| p.event)
        .collect()
}

/// A WhatsApp change of `field` with `value`'s items, on the fixtures' number.
fn whatsapp_change(field: &str, mut value: Value) -> Value {
    value["metadata"] = json!({"display_phone_number": "905550000000", "phone_number_id": NUMBER});
    json!({"object": "whatsapp_business_account", "entry": [{"id": "4444444444",
        "changes": [{"field": field, "value": value}]}]})
}

/// The business's own shared history message `wamid`, a placeholder for a photo.
fn own_history_placeholder(wamid: &str) -> InboundEventDraft {
    parsed(whatsapp_change(
        "history",
        json!({"history": [{"metadata": {"phase": 0, "chunk_order": 1, "progress": 100},
            "threads": [{"id": "905551111111", "messages": [{
                "from": "905550000000", "to": "905551111111", "id": wamid,
                "timestamp": "1789990000", "type": "media_placeholder"}]}]}]}),
    ))
    .remove(0)
}

/// The photo of the business's history message `wamid`, sent after the history.
fn own_history_photo(wamid: &str) -> InboundEventDraft {
    parsed(whatsapp_change(
        "history",
        json!({"messages": [{"from": "905550000000", "to": "905551111111", "id": wamid,
            "timestamp": "1789990000", "type": "image",
            "image": {"caption": "Kendi fotoğrafımız", "mime_type": "image/jpeg", "id": "1500000000000301"}}]}),
    ))
    .remove(0)
}

/// The business deletes message `original` from the app; the echo's own id is `id`.
fn revoke(id: &str, original: &str) -> InboundEventDraft {
    parsed(whatsapp_change(
        "smb_message_echoes",
        json!({"message_echoes": [{"from": "905550000000", "to": "905551111111", "id": id,
            "timestamp": "1790000401", "type": "revoke",
            "revoke": {"original_message_id": original}}]}),
    ))
    .remove(0)
}

/// A history message the business deleted before its file came never takes the file: the
/// file's event is masked too.
#[tokio::test]
async fn a_history_message_deleted_before_its_file_came_never_takes_it() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    const OWN: &str = "wamid.TEST-HISTORY-OWN-9";
    put(&t, wa, own_history_placeholder(OWN), 0).await;
    consume(&t).await;
    assert_eq!(message(&t, OWN).direction, Direction::Outbound);
    put(&t, wa, revoke("wamid.TEST-REVOKE-9", OWN), 1).await;
    consume(&t).await;
    assert_eq!(message(&t, OWN).body, "[deleted]");
    assert_eq!(event_payload(&t, &format!("history:{OWN}"))["unsent"], true);
    put(&t, wa, own_history_photo(OWN), 2).await;
    consume(&t).await;
    assert_eq!(outcome(&t, &format!("history-media:{OWN}")), "unsent");
    let file = event_payload(&t, &format!("history-media:{OWN}"));
    assert_eq!(file["unsent"], true);
    assert!(!file.to_string().contains("Kendi fotoğrafımız"), "{file}");
    assert!(media_of(&t.w.uow.snapshot(), t.w.ws).is_empty());
    assert_eq!(message(&t, OWN).body, "[deleted]");
    job(&t, 1).await;
    assert!(t.meta.media_calls().is_empty());
}

/// The business deletes a history message whose file came: the message reads deleted, its file
/// goes, and its history and file events are masked.
#[tokio::test]
async fn the_business_deleting_a_history_message_leaves_nothing_of_it() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    const OWN: &str = "wamid.TEST-HISTORY-OWN-8";
    put(&t, wa, own_history_placeholder(OWN), 0).await;
    put(&t, wa, own_history_photo(OWN), 1).await;
    consume(&t).await;
    assert_eq!(message(&t, OWN).body, "[image]\nKendi fotoğrafımız");
    assert_eq!(media_of(&t.w.uow.snapshot(), t.w.ws).len(), 1);
    put(&t, wa, revoke("wamid.TEST-REVOKE-8", OWN), 2).await;
    consume(&t).await;
    assert_eq!(message(&t, OWN).body, "[deleted]");
    let row = &media_of(&t.w.uow.snapshot(), t.w.ws)[0];
    assert_eq!(
        (row.state, row.reason, row.provider_media_id.as_deref()),
        (MediaState::Deleted, Some(MediaReason::Unsent), None)
    );
    for key in [format!("history:{OWN}"), format!("history-media:{OWN}")] {
        let event = event_payload(&t, &key);
        assert_eq!(event["unsent"], true, "{key}");
        assert!(!event.to_string().contains("Kendi"), "{key}: {event}");
    }
}

/// The business's deletion consumed before the echo of what it deleted (and delivered twice):
/// the echo is filed deleted, with no file, answering nothing.
#[tokio::test]
async fn an_echo_whose_deletion_came_first_is_filed_deleted() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    deliver(&t, wa, "whatsapp_content", 0).await;
    let photo_echo = drafts("whatsapp_media")
        .into_iter()
        .find(|d| d.external_id == "wamid.TEST-ECHO-PHOTO-1")
        .unwrap();
    put(
        &t,
        wa,
        revoke("wamid.TEST-REVOKE-1", "wamid.TEST-ECHO-PHOTO-1"),
        20,
    )
    .await;
    consume(&t).await;
    assert_eq!(
        outcome(&t, "wamid.TEST-ECHO-PHOTO-1:revoked"),
        "unsent_unknown"
    );
    // The same deletion again, by another echo id: one event.
    let events = t.w.uow.snapshot().inbound_events.len();
    put(
        &t,
        wa,
        revoke("wamid.TEST-REVOKE-2", "wamid.TEST-ECHO-PHOTO-1"),
        21,
    )
    .await;
    assert_eq!(t.w.uow.snapshot().inbound_events.len(), events);
    let state = t.w.uow.snapshot().inbox.conversations[0].clone();
    put(&t, wa, photo_echo, 30).await;
    consume(&t).await;
    let m = message(&t, "wamid.TEST-ECHO-PHOTO-1");
    assert_eq!(
        (m.body.as_str(), m.direction),
        ("[deleted]", Direction::Outbound)
    );
    assert_eq!(outcome(&t, "wamid.TEST-ECHO-PHOTO-1"), "unsent");
    assert!(
        media_of(&t.w.uow.snapshot(), t.w.ws)
            .iter()
            .all(|r| r.message_id != m.id)
    );
    let echo = event_payload(&t, "wamid.TEST-ECHO-PHOTO-1");
    assert_eq!(echo["unsent"], true);
    assert!(!echo.to_string().contains("Hazır"), "{echo}");
    let c = &t.w.uow.snapshot().inbox.conversations[0];
    assert_eq!(c.state, state.state, "it answered nothing");
}

/// Kaynak izi: a message that came through an ad names it, and the journey keeps where the
/// customer came from once (a later message without a referral adds nothing); the click id stays
/// inside Jeeta and is cleared with the person.
#[tokio::test]
async fn a_message_from_an_ad_keeps_where_the_customer_came_from_on_the_journey() {
    let t = setup().await;
    let wa = capability(&t, "whatsapp_cloud", NUMBER).await;
    deliver(&t, wa, "whatsapp_referral", 0).await;
    let first = message(&t, "wamid.TEST-REFERRAL-AD-1");
    assert_eq!(outcome(&t, "wamid.TEST-REFERRAL-TEXT-2"), "consumed");
    let touches = t.w.uow.snapshot().inbox.touches;
    assert_eq!(touches.len(), 1, "{touches:?}");
    let touch = &touches[0];
    assert_eq!(touch.kind, "ad");
    assert_eq!(touch.channel, "whatsapp_cloud");
    assert_eq!(touch.ad_id.as_deref(), Some("120000000000000001"));
    assert_eq!(touch.headline.as_deref(), Some("Kendi figürünü yaptır"));
    assert_eq!(
        touch.source_url.as_deref(),
        Some("https://fb.me/INVENTED-AD")
    );
    assert_eq!(touch.click_id.as_deref(), Some("INVENTED-CLICK-ID-1"));
    assert_eq!(touch.conversation_id, Some(first.conversation_id));
    // The journey shows it.
    let journey =
        jt_app::usecases::inbox::journeys::get(&t.w.deps, &t.w.owner_ctx, touch.journey_id)
            .await
            .unwrap();
    assert_eq!(journey.touches.len(), 1);
    // Delivered again, it is not kept twice.
    deliver(&t, wa, "whatsapp_referral", 100).await;
    assert_eq!(t.w.uow.snapshot().inbox.touches.len(), 1);
    // Erasing the person clears the click id and the reference; which ad it was stays.
    erase_the_person(&t).await;
    let touch = &t.w.uow.snapshot().inbox.touches[0];
    assert!(touch.click_id.is_none());
    assert_eq!(touch.ad_id.as_deref(), Some("120000000000000001"));
}

#[tokio::test]
async fn an_instagram_message_from_an_ad_names_the_ad_and_its_post() {
    let t = setup().await;
    let ig = capability(&t, "instagram_dm", IG_ACCOUNT).await;
    deliver(&t, ig, "instagram_ad_referral", 0).await;
    assert_eq!(outcome(&t, "aWdfZAG1faXRlbTpURVNULUlHLVJFRi0x"), "consumed");
    let touches = t.w.uow.snapshot().inbox.touches;
    assert_eq!(touches.len(), 1, "{touches:?}");
    let touch = &touches[0];
    assert_eq!(touch.kind, "ad");
    assert_eq!(touch.ad_id.as_deref(), Some("120000000000000077"));
    assert_eq!(touch.post_id.as_deref(), Some("18000000000000001"));
    assert_eq!(touch.headline.as_deref(), Some("Yılbaşı figürü"));
    assert_eq!(touch.reference.as_deref(), Some("INVENTED-REF"));
    assert!(touch.click_id.is_none());
}

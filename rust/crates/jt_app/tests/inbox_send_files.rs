//! Sending files (`usecases::inbox::media`, `usecases::inbox::replies`), end to end over the fakes:
//! a studio upload or a library material of any kind goes out on every channel that takes it as it
//! is (WhatsApp, Instagram, Messenger, email), named by an address signed for that one send, or is
//! refused before anything is sent with a reason a person can act on; a file whose channel gives it
//! no caption goes first and its text after it, as two messages, honestly when one part fails and
//! never twice; what went is recorded as what is received is, and the provider's echo of it binds
//! to it. Every name, number, address and file here is invented.

mod support;

use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{InboundEventDraft, OutboundFileKind, SendReceipt};
use jt_app::ports::message_media::{
    MediaDirection, MediaKind, MediaSource, MediaState, MessageMediaRow,
};
use jt_app::usecases::inbox::conversations::{self, MessagesInput};
use jt_app::usecases::inbox::erasure;
use jt_app::usecases::inbox::media::{self, Sniffed};
use jt_app::usecases::inbox::replies::{self, ReplyInput, ReplyOut, SendInput};
use jt_app::usecases::jobs;
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{ConnectorError, Credential, EventKind, InboundEvent, InboundEventId, Provider};
use jt_inbox::{
    ConvState, Conversation, ConversationId, Direction, Executor, Message, MsgStatus, PersonId,
};
use jt_studio::FileId;
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{
    ConnectorCall, FIXED_NOW, FakeAppConfig, ScriptedConnector, ScriptedRegistry, media_of,
};
use serde_json::{Value, json};
use support::*;
use time::Duration;
use time::format_description::well_known::Rfc3339;

/// The Instagram account of the fixtures.
const IG_ACCOUNT: &str = "17841400000000001";
/// The Page of the Messenger fixtures.
const PAGE: &str = "1234567890";
/// The WhatsApp number of the fixtures.
const NUMBER: &str = "5555555555";

struct T {
    w: World,
    meta: Arc<ScriptedConnector>,
    mail: Arc<ScriptedConnector>,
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
    let mail = Arc::new(ScriptedConnector::new(Provider::Mail));
    w.deps.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(meta.clone())
            .with_connector(mail.clone()),
    );
    let files = Arc::new(MemoryFiles::default());
    w.deps.files = files.clone();
    jt_app::usecases::modules::install(&w.deps, &w.owner_ctx, "inbox", Default::default())
        .await
        .unwrap();
    T {
        w,
        meta,
        mail,
        files,
    }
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
        "mailbox" => Credential::Mailbox {
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            imap_host: "imap.example.com".into(),
            imap_port: 993,
            username: "atolye@example.com".into(),
            password: "private-mail".into(),
            from_address: "atolye@example.com".into(),
            tls: jt_connector::MailTls::Implicit,
            oauth: None,
        },
        "sms_line" => Credential::NetgsmSms {
            usercode: "user".into(),
            password: "private-sms".into(),
            msgheader: "Atolye".into(),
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

async fn consume(t: &T) {
    let report = jobs::run_inbox_consume(&t.w.deps, FIXED_NOW + Duration::seconds(30)).await;
    assert_eq!(report.failed, 0, "{report:?}");
}

/// The fixture customer's first message of `file` on a new capability of `kind`: the
/// conversation it opens (its window open at the fixed time) and the capability.
async fn customer(t: &T, kind: &str, file: &str) -> (ConversationId, CapabilityId) {
    let account = match kind {
        "instagram_dm" => IG_ACCOUNT,
        "messenger" => PAGE,
        _ => NUMBER,
    };
    let cap = capability(t, kind, account).await;
    let first = drafts(file)
        .into_iter()
        .find(|d| d.kind == EventKind::Message)
        .unwrap();
    put(t, cap, first, 0).await;
    consume(t).await;
    let c =
        t.w.uow
            .snapshot()
            .inbox
            .conversations
            .into_iter()
            .find(|c| c.capability_id == cap)
            .unwrap();
    (c.id, cap)
}

/// A conversation on a new capability of `kind` (`mailbox`, `sms_line`) with a person known by
/// an email address or a phone number, the customer having written at the fixed time.
async fn direct(t: &T, kind: &str) -> (ConversationId, PersonId) {
    let identity = if kind == "mailbox" {
        json!({"channel":"email","value":"ada@example.com"})
    } else {
        json!({"channel":"phone","value":"05321234567"})
    };
    let p = jt_app::usecases::inbox::people::create(
        &t.w.deps,
        &t.w.owner_ctx,
        serde_json::from_value(
            json!({"display_name":"Ada","identities":[identity],"source":"form"}),
        )
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    let cap = capability(t, kind, "atolye").await;
    let id = ConversationId::new_v7();
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    r.conversations()
        .upsert_on_inbound(Conversation {
            id,
            workspace_id: t.w.ws,
            person_id: p.id,
            capability_id: cap,
            kind_key: kind.into(),
            state: ConvState::Ours,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(FIXED_NOW),
            last_outbound_at: None,
            created_at: FIXED_NOW,
            updated_at: FIXED_NOW,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    (id, p.id)
}

/// A file the workspace's store keeps as studio's upload (`studio.file_upload` writes the same),
/// named `name`.
async fn upload(t: &T, mime: &str, name: &str, bytes: &[u8]) -> FileId {
    use sha2::Digest as _;
    let id = FileId::new_v7();
    t.files.files.lock().unwrap().insert(
        (t.w.ws, id),
        jt_app::ports::connectors::MediaUpload {
            bytes: bytes.to_vec(),
            mime: mime.into(),
            filename: name.into(),
        },
    );
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    r.studio()
        .save_file(jt_app::ports::files::StoredFile {
            id,
            workspace_id: t.w.ws,
            mime: mime.into(),
            filename: name.into(),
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

/// A library material of `file`, its share given by the owner as `share`.
async fn material(
    t: &T,
    file: FileId,
    mime: &str,
    share: jt_studio::SharePermission,
) -> jt_studio::MaterialId {
    let id = jt_studio::MaterialId::new_v7();
    let m = jt_studio::Material {
        id,
        workspace_id: t.w.ws,
        file_id: file,
        mime: mime.into(),
        title: "Katalog".into(),
        origin: jt_studio::Origin::Real,
        binding: jt_studio::Binding::Genel,
        freed: Some(jt_studio::HumanMark {
            by: t.w.owner,
            at: FIXED_NOW,
        }),
        share: Some(jt_studio::ShareDecision {
            permission: share,
            by: Some(t.w.owner),
            at: FIXED_NOW,
            rule: None,
            consent: None,
        }),
        tags: Default::default(),
        tags_reviewed_by: None,
        people: Default::default(),
        captured_at: None,
        created_by: jt_ledger::Actor::Human { user_id: t.w.owner },
        revision: 1,
        created_at: FIXED_NOW,
        erased_at: None,
        upload_for: None,
        composition: None,
        rights: None,
        reference: None,
        brand_logo: false,
        kept_for: None,
        unknown: Default::default(),
    };
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    r.studio_materials().insert_material(m).await.unwrap();
    r.commit().await.unwrap();
    id
}

/// A reply of `text` carrying `files` (`file_id` or `material_id` objects).
fn with_files(text: &str, files: Value) -> ReplyInput {
    serde_json::from_value(json!({"text": text, "intent": "reply", "files": files})).unwrap()
}

fn file(id: FileId) -> Value {
    json!([{"file_id": id}])
}

fn receipt(id: &str) -> SendReceipt {
    SendReceipt {
        provider_id: id.into(),
        cost_minor: None,
    }
}

/// What went to Meta: each file (its kind, type, name, voice, caption and address) and each
/// text, in order.
#[derive(Debug, PartialEq)]
enum Sent {
    File {
        kind: OutboundFileKind,
        mime: String,
        filename: String,
        voice: bool,
        caption: String,
        url: String,
    },
    Text(String),
}

fn sent(t: &T) -> Vec<Sent> {
    t.meta
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            ConnectorCall::SendFile {
                kind,
                mime,
                filename,
                voice,
                caption,
                url,
                ..
            } => Some(Sent::File {
                kind,
                mime,
                filename,
                voice,
                caption,
                url,
            }),
            ConnectorCall::SendText { text, .. } => Some(Sent::Text(text)),
            _ => None,
        })
        .collect()
}

fn message_of(t: &T, id: jt_inbox::MessageId) -> Message {
    t.w.uow
        .snapshot()
        .inbox
        .messages
        .into_iter()
        .find(|m| m.id == id)
        .unwrap()
}

fn outbound(t: &T, c: ConversationId) -> Vec<Message> {
    let mut out: Vec<_> =
        t.w.uow
            .snapshot()
            .inbox
            .messages
            .into_iter()
            .filter(|m| m.conversation_id == c && m.direction == Direction::Outbound)
            .collect();
    out.sort_by_key(|m| (m.at, m.id));
    out
}

fn rows_of(t: &T, message: jt_inbox::MessageId) -> Vec<MessageMediaRow> {
    let mut rows: Vec<_> = media_of(&t.w.uow.snapshot(), t.w.ws)
        .into_iter()
        .filter(|r| r.message_id == message)
        .collect();
    rows.sort_by_key(|r| r.position);
    rows
}

fn outbox_of(t: &T, message: jt_inbox::MessageId) -> jt_app::ports::inbox::OutboxRow {
    t.w.uow
        .snapshot()
        .inbox
        .outbox
        .into_iter()
        .find(|o| o.message_id == message)
        .unwrap()
}

/// A PDF's first bytes, then words that must never reach a log, the ledger or a payload.
const PDF: &[u8] = b"%PDF-1.7 PRIVATE-OFFER-CONTENT";

/// A JPEG's first bytes with a frame header naming 640x480 pixels; the rest is invented.
fn jpeg() -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, b'J', b'F'];
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80]);
    out.extend_from_slice(b"INVENTED-PIXELS");
    out
}

/// An Ogg file's first page holding an Opus header of `channels` channels, then invented sound.
fn opus(channels: u8) -> Vec<u8> {
    let mut out = b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x13".to_vec();
    out.extend_from_slice(b"OpusHead\x01");
    out.push(channels);
    out.extend_from_slice(b"\x38\x01\x80\xbb\x00\x00\x00\x00\x00INVENTED-VOICE");
    out
}

/// A GIF of 16x16 pixels.
const GIF: &[u8] = b"GIF89a\x10\x00\x10\x00\x00\x00\x00INVENTED";

/// An MP4 video's `ftyp` box, then invented frames.
fn mp4() -> Vec<u8> {
    let mut out = 24u32.to_be_bytes().to_vec();
    out.extend_from_slice(b"ftypisom\x00\x00\x02\x00isommp42");
    out.extend_from_slice(b"\x00\x00\x00\x08freeINVENTED-FRAMES");
    out
}

/// A Word document's first bytes (a ZIP).
const DOCX: &[u8] = b"PK\x03\x04\x14\x00\x06\x00INVENTED-DOCUMENT";
const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

// ---------------------------------------------------------------------------------------------
// What each channel takes
// ---------------------------------------------------------------------------------------------

fn sniffed(declared: &str, bytes: &[u8]) -> Sniffed {
    media::sniff_sent(declared, bytes).unwrap()
}

#[test]
fn a_file_is_what_its_bytes_are_never_what_it_is_called() {
    // A JPEG called a PDF is an image; a page of HTML called text is nothing that is sent.
    assert_eq!(sniffed("application/pdf", &jpeg()).mime, "image/jpeg");
    assert_eq!(sniffed("image/png", PDF).kind, MediaKind::Document);
    assert_eq!(
        media::sniff_sent("text/plain", b"<html><body>x</body></html>"),
        None
    );
    assert_eq!(
        media::sniff_sent("application/zip", b"PK\x03\x04archive"),
        None
    );
    // An Office file is a ZIP its stored type names as one.
    assert_eq!(sniffed(DOCX_TYPE, DOCX).mime, DOCX_TYPE);
    // An Opus voice note says how many channels it holds; an MP4 is a video unless it was kept as
    // an audio.
    assert_eq!(sniffed("audio/ogg", &opus(1)).opus_channels, Some(1));
    assert_eq!(sniffed("video/mp4", &mp4()).kind, MediaKind::Video);
    assert_eq!(sniffed("audio/mp4", &mp4()).kind, MediaKind::Audio);
    // A document's text read as far as its head ends whole.
    let mut text = "Fiyat listesi şöyle".repeat(20).into_bytes();
    text.truncate(text.len() - 1);
    assert_eq!(sniffed("text/plain", &text).mime, "text/plain");
}

#[test]
fn each_channel_takes_what_its_provider_takes_and_no_more() {
    use OutboundFileKind as K;
    let takes = |kind: &str, s: &Sniffed, size: u64| media::channel_takes(kind, s, size);
    let jpg = sniffed("image/jpeg", &jpeg());
    let gif = sniffed("image/gif", GIF);
    let pdf = sniffed("application/pdf", PDF);
    let docx = sniffed(DOCX_TYPE, DOCX);
    let voice = sniffed("audio/ogg", &opus(1));
    let stereo = sniffed("audio/ogg", &opus(2));
    let video = sniffed("video/mp4", &mp4());
    // WhatsApp: a photo, a video and a document with a caption; a voice note without.
    let wa = takes("whatsapp_cloud", &jpg, 1000).unwrap();
    assert_eq!((wa.kind, wa.caption), (K::Image, true));
    assert_eq!(
        takes("whatsapp_cloud", &pdf, 1000).unwrap().kind,
        K::Document
    );
    assert_eq!(
        takes("whatsapp_cloud", &docx, 1000).unwrap().kind,
        K::Document
    );
    let note = takes("whatsapp_cloud", &voice, 1000).unwrap();
    assert_eq!(
        (note.kind, note.caption, note.voice),
        (K::Audio, false, true)
    );
    assert_eq!(
        takes("whatsapp_cloud", &stereo, 1000),
        Err("file_type_not_supported_on_channel")
    );
    assert_eq!(
        takes("whatsapp_cloud", &gif, 1000),
        Err("file_type_not_supported_on_channel")
    );
    assert_eq!(
        takes("whatsapp_cloud", &video, 16 * 1024 * 1024 + 1),
        Err("file_too_large")
    );
    assert_eq!(
        takes("whatsapp_cloud", &jpg, media::MAX_IMAGE_BYTES + 1),
        Err("file_too_large")
    );
    // Instagram: no captions, a PDF only among documents, 8 MiB for a photo.
    let ig = takes("instagram_dm", &jpg, 6 * 1024 * 1024).unwrap();
    assert_eq!((ig.kind, ig.caption), (K::Image, false));
    assert_eq!(takes("instagram_dm", &pdf, 1000).unwrap().kind, K::Document);
    assert_eq!(
        takes("instagram_dm", &docx, 1000),
        Err("file_type_not_supported_on_channel")
    );
    assert_eq!(
        takes("instagram_dm", &voice, 1000),
        Err("file_type_not_supported_on_channel")
    );
    // Messenger takes a GIF; email every kind; SMS none.
    assert_eq!(takes("messenger", &gif, 1000).unwrap().kind, K::Image);
    assert_eq!(takes("mailbox", &voice, 1000).unwrap().kind, K::Audio);
    assert_eq!(
        takes("sms_line", &jpg, 1000),
        Err("files_not_supported_on_channel")
    );
}

// ---------------------------------------------------------------------------------------------
// WhatsApp
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_pdf_goes_out_on_whatsapp_as_a_document_named_with_the_text_as_its_caption() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    t.meta.push_send_text(Ok(receipt("wamid.OUT-PDF")));
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Teklifimiz ekte", file(pdf)),
    )
    .await
    .unwrap();
    assert_eq!((out.state.as_str(), out.text_message_id), ("sent", None));
    let outbox = outbox_of(&t, out.message_id);
    assert_eq!(
        sent(&t),
        [Sent::File {
            kind: OutboundFileKind::Document,
            mime: "application/pdf".into(),
            filename: "teklif.pdf".into(),
            voice: false,
            caption: "Teklifimiz ekte".into(),
            url: format!(
                "https://files.example.com/files/{pdf}?purpose=send&send={}&type=application%2Fpdf",
                outbox.id
            ),
        }]
    );
    // The thread reads it as a customer's document reads, and lists the file to open.
    assert_eq!(
        message_of(&t, out.message_id).body,
        "[document: teklif.pdf]\nTeklifimiz ekte"
    );
    let row = &rows_of(&t, out.message_id)[0];
    assert_eq!(
        (row.direction, row.kind, row.source, row.state),
        (
            MediaDirection::Outbound,
            MediaKind::Document,
            MediaSource::Upload,
            MediaState::Stored
        )
    );
    assert_eq!(row.filename, "teklif.pdf");
    assert_eq!(row.mime.as_deref(), Some("application/pdf"));
    let page = conversations::messages(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        MessagesInput {
            cursor: None,
            limit: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let listed = serde_json::to_value(
        page.items
            .iter()
            .find(|m| m.message.id == out.message_id)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(listed["attachments"][0]["kind"], "document");
    assert_eq!(listed["attachments"][0]["filename"], "teklif.pdf");
    // Neither the address nor the file's words reach the intent or the ledger.
    let intent = outbox.intent.to_string();
    assert!(!intent.contains("files.example.com") && !intent.contains("PRIVATE-OFFER"));
    let ledger = format!("{:?}", t.w.uow.snapshot().ledger);
    assert!(!ledger.contains("files.example.com") && !ledger.contains("teklif.pdf"));
}

#[tokio::test]
async fn a_voice_note_and_its_text_go_as_two_whatsapp_messages_the_file_first() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let note = upload(&t, "audio/ogg", "not.ogg", &opus(1)).await;
    t.meta.push_send_text(Ok(receipt("wamid.OUT-VOICE")));
    t.meta.push_send_text(Ok(receipt("wamid.OUT-TEXT")));
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Sesli anlattım", file(note)),
    )
    .await
    .unwrap();
    assert_eq!(out.state, "sent");
    assert_eq!(out.text_state.as_deref(), Some("sent"));
    let calls = sent(&t);
    assert!(matches!(
        &calls[..],
        [
            Sent::File { kind: OutboundFileKind::Audio, voice: true, caption, mime, .. },
            Sent::Text(text),
        ] if caption.is_empty() && mime == "audio/ogg" && text == "Sesli anlattım"
    ));
    let messages = outbound(&t, c);
    let bodies: Vec<_> = messages
        .iter()
        .map(|m| (m.body.as_str(), m.external_id.as_deref()))
        .collect();
    assert_eq!(
        bodies,
        [
            ("[audio]", Some("wamid.OUT-VOICE")),
            ("Sesli anlattım", Some("wamid.OUT-TEXT"))
        ]
    );
    assert_eq!(Some(messages[1].id), out.text_message_id);
    assert_eq!(rows_of(&t, messages[0].id)[0].kind, MediaKind::Audio);
    assert!(rows_of(&t, messages[1].id).is_empty());
}

#[tokio::test]
async fn a_file_that_did_not_go_keeps_its_text_back_and_nothing_goes_twice() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let note = upload(&t, "audio/ogg", "not.ogg", &opus(1)).await;
    t.meta.push_send_text(Err(ConnectorError::permanent(
        "HTTP 400 media download error",
    )));
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Sesli anlattım", file(note)),
    )
    .await
    .unwrap();
    assert_eq!(out.state, "failed");
    assert_eq!(out.text_state.as_deref(), Some("refused"));
    // Only the file was asked of the provider; the text says why it did not go.
    assert_eq!(sent(&t).len(), 1);
    let text = message_of(&t, out.text_message_id.unwrap());
    assert_eq!(
        text.status,
        MsgStatus::Refused {
            reason: "file_part_not_sent".into()
        }
    );
    assert_eq!(message_of(&t, out.message_id).status, MsgStatus::Failed);
    // Trying either entry again, or the recovery job later, sends nothing more.
    let file_entry = outbox_of(&t, out.message_id).id;
    let text_entry = outbox_of(&t, text.id).id;
    for entry in [file_entry, text_entry] {
        replies::send_step(&t.w.deps, &t.w.owner_ctx, entry)
            .await
            .unwrap();
    }
    jobs::run_outbox_recover(&t.w.deps, FIXED_NOW + Duration::hours(1)).await;
    assert_eq!(sent(&t).len(), 1);
}

#[tokio::test]
async fn a_text_that_failed_after_its_file_went_shows_which_part_failed() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let note = upload(&t, "audio/ogg", "not.ogg", &opus(1)).await;
    t.meta.push_send_text(Ok(receipt("wamid.OUT-VOICE")));
    t.meta
        .push_send_text(Err(ConnectorError::permanent("HTTP 400 rate limited")));
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Sesli anlattım", file(note)),
    )
    .await
    .unwrap();
    assert_eq!(
        (out.state.as_str(), out.text_state.as_deref()),
        ("sent", Some("failed"))
    );
    assert_eq!(message_of(&t, out.message_id).status, MsgStatus::Sent);
    assert_eq!(
        message_of(&t, out.text_message_id.unwrap()).status,
        MsgStatus::Failed
    );
    // The request key's replay names both parts, and sends nothing again.
    let keyed = |key: &str| {
        let mut input = with_files("Sesli anlattım", file(note));
        input.request_key = Some(key.into());
        input
    };
    t.meta.push_send_text(Ok(receipt("wamid.OUT-VOICE-2")));
    t.meta.push_send_text(Ok(receipt("wamid.OUT-TEXT-2")));
    let first: ReplyOut = replies::reply(&t.w.deps, &t.w.owner_ctx, c, keyed("k1"))
        .await
        .unwrap();
    let again = replies::reply(&t.w.deps, &t.w.owner_ctx, c, keyed("k1"))
        .await
        .unwrap();
    assert_eq!(again.message_id, first.message_id);
    assert_eq!(again.text_message_id, first.text_message_id);
    assert_eq!(sent(&t).len(), 4);
}

// ---------------------------------------------------------------------------------------------
// Instagram and Messenger
// ---------------------------------------------------------------------------------------------

/// The fixture's echo of a photo the business sent, as Meta's echo of a send of ours with `mid`:
/// its attachment of `kind`, or its `text`.
fn echo(mid: &str, kind: Option<&str>, text: Option<&str>) -> InboundEventDraft {
    let mut draft = drafts("instagram_attachments")
        .into_iter()
        .find(|d| d.kind == EventKind::MessageEcho)
        .unwrap();
    draft.external_id = mid.into();
    let m = &mut draft.payload["messaging"]["message"];
    m["mid"] = json!(mid);
    match (kind, text) {
        (Some(kind), _) => m["attachments"][0]["type"] = json!(kind),
        (None, Some(text)) => {
            m.as_object_mut().unwrap().remove("attachments");
            m["text"] = json!(text);
        }
        (None, None) => unreachable!(),
    }
    draft
}

#[tokio::test]
async fn an_instagram_photo_and_its_text_go_apart_and_their_echoes_bind_to_them() {
    let t = setup().await;
    let (c, ig) = customer(&t, "instagram_dm", "instagram_attachments").await;
    let photo = upload(&t, "image/jpeg", "foto.jpg", &jpeg()).await;
    let before = media_of(&t.w.uow.snapshot(), t.w.ws).len();
    // The file's echo comes while its send is still with Meta, before its receipt.
    t.meta.push_send_text(Ok(receipt("m_OUR-PHOTO")));
    t.meta.push_send_text(Ok(receipt("m_OUR-TEXT")));
    {
        let deps = t.w.deps.clone();
        let uow = t.w.uow.clone();
        let ws = t.w.ws;
        t.meta.push_send_hook(move || {
            let (deps, uow) = (deps.clone(), uow.clone());
            async move {
                let draft = echo("m_OUR-PHOTO", Some("image"), None);
                let mut r = uow.tenant(ws).await.unwrap();
                r.inbound_events()
                    .insert_if_new(
                        InboundEvent {
                            id: InboundEventId::new_v7(),
                            workspace_id: ws,
                            capability_id: Some(ig),
                            provider: Provider::Meta,
                            external_id: draft.external_id,
                            kind: draft.kind,
                            payload: draft.payload,
                            received_at: FIXED_NOW + Duration::seconds(1),
                            processed_at: None,
                        },
                        None,
                    )
                    .await
                    .unwrap();
                r.commit().await.unwrap();
                jobs::run_inbox_consume(&deps, FIXED_NOW + Duration::seconds(30)).await;
            }
        });
    }
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Bunun gibi", file(photo)),
    )
    .await
    .unwrap();
    assert_eq!(
        (out.state.as_str(), out.text_state.as_deref()),
        ("sent", Some("sent"))
    );
    let calls = sent(&t);
    assert!(matches!(
        &calls[..],
        [
            Sent::File { kind: OutboundFileKind::Image, caption, .. },
            Sent::Text(text),
        ] if caption.is_empty() && text == "Bunun gibi"
    ));
    // The text's echo comes after its receipt.
    put(&t, ig, echo("m_OUR-TEXT", None, Some("Bunun gibi")), 2).await;
    consume(&t).await;
    let messages = outbound(&t, c);
    let bodies: Vec<_> = messages
        .iter()
        .map(|m| (m.body.as_str(), m.external_id.as_deref()))
        .collect();
    assert_eq!(
        bodies,
        [
            ("[image]", Some("m_OUR-PHOTO")),
            ("Bunun gibi", Some("m_OUR-TEXT"))
        ]
    );
    // One file row: the send's own; the echo recorded none.
    assert_eq!(media_of(&t.w.uow.snapshot(), t.w.ws).len(), before + 1);
    assert_eq!(rows_of(&t, messages[0].id)[0].source, MediaSource::Upload);
}

#[tokio::test]
async fn a_messenger_document_goes_as_a_file_named_by_its_send_address() {
    let t = setup().await;
    let (c, _) = customer(&t, "messenger", "messenger_attachments").await;
    let pdf = upload(&t, "application/pdf", "katalog.pdf", PDF).await;
    t.meta.push_send_text(Ok(receipt("m_OUR-PDF")));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("", file(pdf)))
        .await
        .unwrap();
    assert_eq!((out.state.as_str(), out.text_message_id), ("sent", None));
    let outbox = outbox_of(&t, out.message_id);
    match &sent(&t)[..] {
        [Sent::File { kind, url, .. }] => {
            assert_eq!(*kind, OutboundFileKind::Document);
            assert!(url.contains(&format!("send={}", outbox.id)), "{url}");
        }
        other => panic!("{other:?}"),
    }
    // Its echo names no file name: the body is the one the echo reads as.
    assert_eq!(message_of(&t, out.message_id).body, "[document]");
}

// ---------------------------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn each_channel_refuses_what_it_does_not_take_before_anything_is_sent() {
    let t = setup().await;
    let (wa, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let (ig, _) = customer(&t, "instagram_dm", "instagram_attachments").await;
    let (sms, _) = direct(&t, "sms_line").await;
    let gif = upload(&t, "image/gif", "a.gif", GIF).await;
    let docx = upload(&t, DOCX_TYPE, "teklif.docx", DOCX).await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    let stereo = upload(&t, "audio/ogg", "stereo.ogg", &opus(2)).await;
    let html = upload(&t, "application/pdf", "page.pdf", b"<html>not a pdf</html>").await;
    let shared = material(
        &t,
        pdf,
        "application/pdf",
        jt_studio::SharePermission::NotShareable,
    )
    .await;
    let long = "a".repeat(media::MAX_CAPTION_CHARS + 1);
    for (c, input, field, reason) in [
        (wa, with_files("x", file(gif)), "files", "file_type_not_supported_on_channel"),
        (wa, with_files("x", file(stereo)), "files", "file_type_not_supported_on_channel"),
        (wa, with_files("x", file(html)), "files", "file_type_not_supported"),
        (wa, with_files(&long, file(docx)), "files", "caption_too_long"),
        (wa, with_files("x", json!([{"file_id": pdf}, {"file_id": docx}])), "files", "too_many_files"),
        (wa, with_files("x", json!([{"material_id": shared}])), "files", "material_not_shareable"),
        (wa, with_files("x", json!([{"file_id": FileId::new_v7()}])), "files", "file_not_found"),
        (ig, with_files("x", file(docx)), "files", "file_type_not_supported_on_channel"),
        (sms, with_files("x", file(pdf)), "files", "files_not_supported_on_channel"),
        // `image` keeps its own reasons: a document is not an image.
        (
            wa,
            serde_json::from_value(json!({"text":"x","intent":"reply","image":{"file_id": docx}})).unwrap(),
            "image",
            "image_type_not_supported",
        ),
        (
            wa,
            serde_json::from_value(json!({"text":"x","intent":"reply","image":{"file_id": pdf},"files":[{"file_id": pdf}]})).unwrap(),
            "files",
            "image_or_files",
        ),
    ] {
        let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, input)
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{reason}");
        assert_eq!((e.details["field"].as_str(), e.details["reason"].as_str()), (Some(field), Some(reason)));
    }
    assert!(sent(&t).is_empty());
    assert!(outbound(&t, wa).is_empty() && outbound(&t, ig).is_empty());
}

#[tokio::test]
async fn without_a_public_address_a_chat_file_is_refused_with_a_clear_code() {
    let mut t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    t.w.deps.apps = Arc::new(FakeAppConfig {
        public_base_url: None,
        ..Default::default()
    });
    let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("x", file(pdf)))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.details["reason"], "public_base_url_not_configured");
    assert!(sent(&t).is_empty());
}

#[tokio::test]
async fn a_file_keeps_every_sending_rule_of_a_text() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    let late = at(&t.w.owner_ctx, FIXED_NOW + Duration::hours(25));
    let e = replies::reply(&t.w.deps, &late, c, with_files("x", file(pdf)))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "reply_window_closed");
    conversations::take_over(&t.w.deps, &t.w.owner_ctx, c)
        .await
        .unwrap();
    let agent = t.w.agent(&["inbox.work"]).await;
    let e = replies::reply(&t.w.deps, &agent, c, with_files("x", file(pdf)))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "human_holds_conversation");
    assert!(sent(&t).is_empty());
}

// ---------------------------------------------------------------------------------------------
// Email and inbox.send
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn an_email_carries_its_files_as_attachments_and_lists_them() {
    let t = setup().await;
    let (c, person) = direct(&t, "mailbox").await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    let photo = upload(&t, "image/jpeg", "atolye.jpg", &jpeg()).await;
    t.mail.push_mail(Ok(receipt("<sent@example.com>")));
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files(
            "Teklif ve fotoğraf ekte.",
            json!([{"file_id": pdf}, {"file_id": photo}]),
        ),
    )
    .await
    .unwrap();
    assert_eq!(out.state, "sent");
    let mail = t
        .mail
        .calls()
        .into_iter()
        .find_map(|c| match c {
            ConnectorCall::SendMail { message, .. } => Some(message),
            _ => None,
        })
        .unwrap();
    let attached: Vec<_> = mail
        .attachments
        .iter()
        .map(|a| (a.filename.as_str(), a.mime.as_str(), a.bytes.clone()))
        .collect();
    assert_eq!(
        attached,
        [
            ("teklif.pdf", "application/pdf", PDF.to_vec()),
            ("atolye.jpg", "image/jpeg", jpeg())
        ]
    );
    // The email's text is the text alone; its files are listed with it.
    assert_eq!(mail.text, "Teklif ve fotoğraf ekte.");
    assert_eq!(
        message_of(&t, out.message_id).body,
        "Teklif ve fotoğraf ekte."
    );
    let kinds: Vec<_> = rows_of(&t, out.message_id)
        .iter()
        .map(|r| (r.position, r.kind, r.direction))
        .collect();
    assert_eq!(
        kinds,
        [
            (0, MediaKind::Document, MediaDirection::Outbound),
            (1, MediaKind::Image, MediaDirection::Outbound)
        ]
    );
    // Too many bytes for one email, in one file or in all, is refused before anything is queued.
    let half = (media::MAX_MAIL_FILES_BYTES / 2) as usize;
    let big = upload(
        &t,
        "application/pdf",
        "buyuk.pdf",
        &[PDF, &vec![b'x'; half]].concat(),
    )
    .await;
    let whole = upload(
        &t,
        "application/pdf",
        "tum.pdf",
        &[PDF, &vec![b'x'; 2 * half]].concat(),
    )
    .await;
    for (files, reason) in [
        (
            json!([{"file_id": big}, {"file_id": big}]),
            "files_too_large",
        ),
        (file(whole), "file_too_large"),
    ] {
        let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("x", files))
            .await
            .unwrap_err();
        assert_eq!(e.details["reason"], reason);
    }
    // The person's erasure takes the uploads sent only to them.
    erasure::erase(
        &t.w.deps,
        &t.w.owner_ctx,
        person,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let kept = t.files.files.lock().unwrap();
    assert!(!kept.contains_key(&(t.w.ws, pdf)) && !kept.contains_key(&(t.w.ws, photo)));
}

#[tokio::test]
async fn inbox_send_carries_files_and_an_image_as_a_reply_does() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let person =
        t.w.uow
            .snapshot()
            .inbox
            .conversations
            .into_iter()
            .find(|x| x.id == c)
            .unwrap()
            .person_id;
    let photo = upload(&t, "image/jpeg", "foto.jpg", &jpeg()).await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    // A commercial send needs the customer's consent.
    jt_app::usecases::inbox::consent::record_consent(
        &t.w.deps,
        &t.w.owner_ctx,
        person,
        serde_json::from_value(json!({"channel":"whats_app","kind":"explicit","source":"customer","at":"2026-01-01T00:00:00Z"})).unwrap(),
    )
    .await
    .unwrap();
    t.w.approve_strategy().await;
    for (n, body) in [
        json!({"channel":"whats_app","text":"Yeni katalog","intent":"commercial","image":{"file_id": photo}}),
        json!({"channel":"whats_app","text":"Yeni katalog","intent":"commercial","files":[{"file_id": pdf}]}),
    ]
    .into_iter()
    .enumerate()
    {
        t.meta.push_send_text(Ok(receipt(&format!("wamid.SEND-{n}"))));
        let input: SendInput = serde_json::from_value(body).unwrap();
        let out = replies::send(&t.w.deps, &t.w.owner_ctx, person, input)
            .await
            .unwrap();
        assert_eq!(out.state, "sent", "{n}");
    }
    let kinds: Vec<_> = sent(&t)
        .into_iter()
        .map(|s| match s {
            Sent::File { kind, caption, .. } => (kind, caption),
            Sent::Text(text) => panic!("a text alone: {text}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            (OutboundFileKind::Image, "Yeni katalog".to_owned()),
            (OutboundFileKind::Document, "Yeni katalog".to_owned())
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// Review follow-up: erasure, sizes, stickers, statuses, the store's faults, the gates
// ---------------------------------------------------------------------------------------------

/// The person of conversation `c`.
fn person_of(t: &T, c: ConversationId) -> PersonId {
    t.w.uow
        .snapshot()
        .inbox
        .conversations
        .into_iter()
        .find(|x| x.id == c)
        .unwrap()
        .person_id
}

/// Stores `draft` on `cap` and consumes it, from inside a send (a send hook), at `tick` seconds.
fn deliver_during_send(t: &T, cap: CapabilityId, draft: InboundEventDraft, tick: i64) {
    let deps = t.w.deps.clone();
    let uow = t.w.uow.clone();
    let ws = t.w.ws;
    t.meta.push_send_hook(move || {
        let (deps, uow, draft) = (deps.clone(), uow.clone(), draft.clone());
        async move {
            let mut r = uow.tenant(ws).await.unwrap();
            r.inbound_events()
                .insert_if_new(
                    InboundEvent {
                        id: InboundEventId::new_v7(),
                        workspace_id: ws,
                        capability_id: Some(cap),
                        provider: Provider::Meta,
                        external_id: draft.external_id,
                        kind: draft.kind,
                        payload: draft.payload,
                        received_at: FIXED_NOW + Duration::seconds(tick),
                        processed_at: None,
                    },
                    None,
                )
                .await
                .unwrap();
            r.commit().await.unwrap();
            jobs::run_inbox_consume(&deps, FIXED_NOW + Duration::seconds(30)).await;
        }
    });
}

#[tokio::test]
async fn an_upload_a_knowledge_note_names_outlives_the_erasure_of_the_person_it_was_sent_to() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let kept = upload(&t, "application/pdf", "katalog.pdf", PDF).await;
    let alone = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    // The catalogue is also the knowledge base's: a note names it.
    let mut note = jt_testkit::knowledge_contract::note(1);
    note.file_ids = vec![kept];
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    r.knowledge().insert_note(&note).await.unwrap();
    r.commit().await.unwrap();
    let mut sent_messages = Vec::new();
    for (n, f) in [kept, alone].into_iter().enumerate() {
        t.meta
            .push_send_text(Ok(receipt(&format!("wamid.OUT-{n}"))));
        let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("", file(f)))
            .await
            .unwrap();
        sent_messages.push(out.message_id);
    }
    erasure::erase(
        &t.w.deps,
        &t.w.owner_ctx,
        person_of(&t, c),
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let store = t.files.files.lock().unwrap().clone();
    assert!(store.contains_key(&(t.w.ws, kept)), "the note's file stays");
    assert!(
        !store.contains_key(&(t.w.ws, alone)),
        "a file sent only to them goes"
    );
    let s = t.w.uow.snapshot();
    let studio = |id| {
        s.studio
            .files
            .iter()
            .find(|f| f.id == id)
            .unwrap()
            .deleted_at
    };
    assert!(studio(kept).is_none() && studio(alone).is_some());
    // Their rows say the file was erased, whoever else keeps its bytes.
    for message in sent_messages {
        let row = &rows_of(&t, message)[0];
        assert_eq!(
            (row.state, row.file_id, row.filename.as_str()),
            (MediaState::Deleted, None, "")
        );
    }
}

#[tokio::test]
async fn an_email_the_sender_would_refuse_as_too_large_is_refused_before_it_is_queued() {
    let t = setup().await;
    let (c, _) = direct(&t, "mailbox").await;
    // A PDF of just under the files' own bound.
    let big = upload(
        &t,
        "application/pdf",
        "buyuk.pdf",
        &[
            PDF,
            &vec![b'x'; media::MAX_MAIL_FILES_BYTES as usize - PDF.len()],
        ]
        .concat(),
    )
    .await;
    // With a long text its written form passes the sender's 10 MiB: refused, nothing queued.
    let long = "a".repeat(500_000);
    let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files(&long, file(big)))
        .await
        .unwrap_err();
    assert_eq!(
        (e.details["field"].as_str(), e.details["reason"].as_str()),
        (Some("files"), Some("files_too_large"))
    );
    assert!(outbound(&t, c).is_empty());
    // With a short one it fits, and goes.
    assert!(
        media::mail_wire_bound(5, [media::MAX_MAIL_FILES_BYTES as usize])
            <= media::MAX_MAIL_MESSAGE_BYTES
    );
    assert!(
        media::mail_wire_bound(500_000, [media::MAX_MAIL_FILES_BYTES as usize])
            > media::MAX_MAIL_MESSAGE_BYTES
    );
    t.mail.push_mail(Ok(receipt("<sent@example.com>")));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("Ekte", file(big)))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
}

/// A WebP image of `width` × `height` (a `VP8X` header), animated or not, of `size` bytes.
fn webp(width: u32, height: u32, animated: bool, size: usize) -> Vec<u8> {
    let mut out = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
    out.push(if animated { 0x02 } else { 0 });
    out.extend_from_slice(&[0, 0, 0]);
    out.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    out.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    out.resize(size, 0);
    out
}

#[tokio::test]
async fn a_whatsapp_webp_is_a_sticker_only_at_512_square_else_an_image_and_an_animated_one_else_is_refused()
 {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let sticker = upload(&t, "image/webp", "s.webp", &webp(512, 512, false, 50_000)).await;
    let photo = upload(&t, "image/webp", "p.webp", &webp(800, 600, false, 50_000)).await;
    let heavy = upload(&t, "image/webp", "h.webp", &webp(512, 512, false, 200_000)).await;
    let moving = upload(&t, "image/webp", "m.webp", &webp(300, 300, true, 50_000)).await;
    for n in 0..3 {
        t.meta
            .push_send_text(Ok(receipt(&format!("wamid.WEBP-{n}"))));
    }
    for f in [photo, heavy] {
        replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("Renkler", file(f)))
            .await
            .unwrap();
    }
    t.meta.push_send_text(Ok(receipt("wamid.WEBP-TEXT")));
    replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Renkler", file(sticker)),
    )
    .await
    .unwrap();
    let kinds: Vec<_> = sent(&t)
        .into_iter()
        .map(|s| match s {
            Sent::File { kind, caption, .. } => format!("{}:{caption}", kind.key()),
            Sent::Text(text) => format!("text:{text}"),
        })
        .collect();
    assert_eq!(
        kinds,
        ["image:Renkler", "image:Renkler", "sticker:", "text:Renkler"]
    );
    let e = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("x", file(moving)))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "animated_webp_not_a_sticker");
    assert_eq!(sent(&t).len(), 4);
}

#[tokio::test]
async fn a_whatsapp_file_meta_later_reports_failed_shows_as_failed() {
    let t = setup().await;
    let (c, cap) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    t.meta.push_send_text(Ok(receipt("wamid.OUT-LATER-FAILED")));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("Ekte", file(pdf)))
        .await
        .unwrap();
    assert_eq!(message_of(&t, out.message_id).status, MsgStatus::Sent);
    // WhatsApp took the request, then could not fetch the file: its status webhook says so.
    let mut failed = drafts("whatsapp_statuses")
        .into_iter()
        .find(|d| d.payload["status"]["status"] == "failed")
        .unwrap();
    failed.payload["status"]["id"] = json!("wamid.OUT-LATER-FAILED");
    failed.external_id = "wamid.OUT-LATER-FAILED:failed".into();
    put(&t, cap, failed, 5).await;
    consume(&t).await;
    assert_eq!(message_of(&t, out.message_id).status, MsgStatus::Failed);
}

#[tokio::test]
async fn a_store_that_fails_once_leaves_the_send_waiting_and_it_goes_on_the_next_turn() {
    use jt_app::usecases::inbox::replies::Enqueued;
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    let Enqueued::New(entry) =
        replies::enqueue(&t.w.deps, &t.w.owner_ctx, c, with_files("Ekte", file(pdf)))
            .await
            .unwrap()
    else {
        panic!("a new send")
    };
    t.files
        .failing_reads
        .store(1, std::sync::atomic::Ordering::SeqCst);
    let e = replies::send_step(&t.w.deps, &t.w.owner_ctx, entry)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    let row =
        t.w.uow
            .snapshot()
            .inbox
            .outbox
            .into_iter()
            .find(|o| o.id == entry)
            .unwrap();
    assert_eq!((row.state.as_str(), row.attempts), ("queued", 0));
    assert!(sent(&t).is_empty());
    // The store answers again: the recovery job's next turn sends it, once.
    t.meta.push_send_text(Ok(receipt("wamid.OUT-RETRIED")));
    jobs::run_outbox_recover(&t.w.deps, FIXED_NOW + Duration::minutes(6)).await;
    assert_eq!(outbox_of(&t, row.message_id).state, "sent");
    jobs::run_outbox_recover(&t.w.deps, FIXED_NOW + Duration::minutes(12)).await;
    assert_eq!(sent(&t).len(), 1);
}

#[tokio::test]
async fn a_sends_address_never_lives_longer_than_allowed() {
    use jt_app::ports::files::{FileStore, MAX_SEND_URL_LIFETIME};
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    t.meta.push_send_text(Ok(receipt("wamid.OUT-LIFE")));
    replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("x", file(pdf)))
        .await
        .unwrap();
    let minted = t.files.send_urls.lock().unwrap().clone();
    assert_eq!(minted.len(), 1);
    let (_, _, mime, expires) = &minted[0];
    assert_eq!(mime, "application/pdf");
    assert_eq!(
        *expires - FIXED_NOW,
        Duration::minutes(media::SEND_URL_MINUTES)
    );
    assert!(Duration::minutes(media::SEND_URL_MINUTES) <= MAX_SEND_URL_LIFETIME);
    // The store refuses what the disk store refuses.
    let send = uuid::Uuid::now_v7();
    for (life, mime) in [
        (
            MAX_SEND_URL_LIFETIME + Duration::minutes(1),
            "application/pdf",
        ),
        (Duration::minutes(5), "text/html"),
        (Duration::minutes(-1), "application/pdf"),
    ] {
        assert!(
            t.files
                .send_url(t.w.ws, pdf, FIXED_NOW + life, send, mime)
                .await
                .is_err(),
            "{life} {mime}"
        );
    }
}

#[tokio::test]
async fn a_file_meets_every_gate_a_text_meets() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let person = person_of(&t, c);
    let pdf = upload(&t, "application/pdf", "teklif.pdf", PDF).await;
    // The same refusal, with a file or without: a commercial message without consent, then a
    // suppressed channel.
    let refusal = |input: Value| {
        let (deps, ctx) = (t.w.deps.clone(), t.w.owner_ctx.clone());
        async move {
            replies::reply(&deps, &ctx, c, serde_json::from_value(input).unwrap())
                .await
                .unwrap_err()
                .details["reason"]
                .clone()
        }
    };
    let text = refusal(json!({"text":"Kampanya","intent":"commercial"})).await;
    let with_file =
        refusal(json!({"text":"Kampanya","intent":"commercial","files":[{"file_id": pdf}]})).await;
    assert_eq!(with_file, text);
    jt_app::usecases::inbox::consent::record_consent(
        &t.w.deps,
        &t.w.owner_ctx,
        person,
        serde_json::from_value(json!({"channel":"whats_app","kind":"explicit","source":"customer","at":"2026-01-01T00:00:00Z"})).unwrap(),
    )
    .await
    .unwrap();
    jt_app::usecases::inbox::consent::add_suppression(
        &t.w.deps,
        &t.w.owner_ctx,
        person,
        serde_json::from_value(json!({"channel":"whats_app","reason":"manual"})).unwrap(),
    )
    .await
    .unwrap();
    let text = refusal(json!({"text":"Kampanya","intent":"commercial"})).await;
    let with_file =
        refusal(json!({"text":"Kampanya","intent":"commercial","files":[{"file_id": pdf}]})).await;
    assert_eq!(with_file, text);
    assert!(!text.is_null());
    // inbox.send: without an approved strategy, and to a person never written to (a first
    // contact, outside any window), as a text is.
    let send = |input: Value, to: PersonId| {
        let (deps, ctx) = (t.w.deps.clone(), t.w.owner_ctx.clone());
        async move {
            replies::send(
                &deps,
                &ctx,
                to,
                serde_json::from_value::<SendInput>(input).unwrap(),
            )
            .await
            .unwrap_err()
            .details["reason"]
                .clone()
        }
    };
    let stranger = jt_app::usecases::inbox::people::create(
        &t.w.deps,
        &t.w.owner_ctx,
        serde_json::from_value(json!({"display_name":"Yeni","identities":[{"channel":"phone","value":"05329998877"}],"source":"form"}))
            .unwrap(),
    )
    .await
    .unwrap()
    .person
    .id;
    for to in [stranger] {
        let text = send(
            json!({"channel":"whats_app","text":"Merhaba","intent":"commercial"}),
            to,
        )
        .await;
        let with_file = send(
            json!({"channel":"whats_app","text":"Merhaba","intent":"commercial","files":[{"file_id": pdf}]}),
            to,
        )
        .await;
        assert_eq!(with_file, text);
        assert!(!text.is_null());
    }
    assert!(sent(&t).is_empty());
}

#[tokio::test]
async fn a_text_part_meets_the_gates_again_when_it_goes() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let note = upload(&t, "audio/ogg", "not.ogg", &opus(1)).await;
    let agent = t.w.agent(&["inbox.work"]).await;
    // While the voice note is with Meta, a person takes the conversation over.
    {
        let (deps, ctx) = (t.w.deps.clone(), t.w.owner_ctx.clone());
        t.meta.push_send_hook(move || {
            let (deps, ctx) = (deps.clone(), ctx.clone());
            async move {
                conversations::take_over(&deps, &ctx, c).await.unwrap();
            }
        });
    }
    t.meta.push_send_text(Ok(receipt("wamid.OUT-AGENT-VOICE")));
    let out = replies::reply(&t.w.deps, &agent, c, with_files("Dinleyin", file(note)))
        .await
        .unwrap();
    assert_eq!(
        (out.state.as_str(), out.text_state.as_deref()),
        ("sent", Some("refused"))
    );
    assert_eq!(
        message_of(&t, out.text_message_id.unwrap()).status,
        MsgStatus::Refused {
            reason: "executor_changed".into()
        }
    );
    assert_eq!(sent(&t).len(), 1);
}

#[tokio::test]
async fn a_file_whose_outcome_is_unknown_keeps_its_text_back() {
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let note = upload(&t, "audio/ogg", "not.ogg", &opus(1)).await;
    t.meta
        .push_send_text(Err(ConnectorError::unknown("the answer was lost")));
    let out = replies::reply(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Dinle", file(note)),
    )
    .await
    .unwrap();
    assert_eq!(
        (out.state.as_str(), out.text_state.as_deref()),
        ("unknown", Some("refused"))
    );
    assert_eq!(
        message_of(&t, out.text_message_id.unwrap()).status,
        MsgStatus::Refused {
            reason: "file_part_not_sent".into()
        }
    );
    assert_eq!(sent(&t).len(), 1);
}

#[tokio::test]
async fn after_a_restart_between_the_parts_the_text_goes_after_its_file_never_before() {
    use jt_app::usecases::inbox::replies::Enqueued;
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let note = upload(&t, "audio/ogg", "not.ogg", &opus(1)).await;
    // Queued, then the process stops before either part went.
    let Enqueued::New(_) = replies::enqueue(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("Dinle", file(note)),
    )
    .await
    .unwrap() else {
        panic!("a new send")
    };
    t.meta.push_send_text(Ok(receipt("wamid.OUT-R-VOICE")));
    t.meta.push_send_text(Ok(receipt("wamid.OUT-R-TEXT")));
    for minutes in [6, 12] {
        jobs::run_outbox_recover(&t.w.deps, FIXED_NOW + Duration::minutes(minutes)).await;
    }
    let calls = sent(&t);
    assert!(
        matches!(&calls[..], [Sent::File { .. }, Sent::Text(text)] if text == "Dinle"),
        "{calls:?}"
    );
    let bodies: Vec<_> = outbound(&t, c).into_iter().map(|m| m.status).collect();
    assert_eq!(bodies, [MsgStatus::Sent, MsgStatus::Sent]);
}

#[tokio::test]
async fn a_library_material_unshared_while_its_send_waits_is_refused_when_it_goes() {
    use jt_app::usecases::inbox::replies::Enqueued;
    let t = setup().await;
    let (c, _) = customer(&t, "whatsapp_cloud", "whatsapp_messages").await;
    let photo = upload(&t, "image/jpeg", "foto.jpg", &jpeg()).await;
    let m = material(
        &t,
        photo,
        "image/jpeg",
        jt_studio::SharePermission::Shareable,
    )
    .await;
    let Enqueued::New(entry) = replies::enqueue(
        &t.w.deps,
        &t.w.owner_ctx,
        c,
        with_files("x", json!([{"material_id": m}])),
    )
    .await
    .unwrap() else {
        panic!("a new send")
    };
    let mut r = t.w.uow.tenant(t.w.ws).await.unwrap();
    let mut changed = r.studio_materials().get_material(m).await.unwrap().unwrap();
    let revision = changed.revision;
    changed.share.as_mut().unwrap().permission = jt_studio::SharePermission::NotShareable;
    changed.revision += 1;
    r.studio_materials()
        .update_material(changed, revision)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let e = replies::send_step(&t.w.deps, &t.w.owner_ctx, entry)
        .await
        .unwrap_err();
    assert_eq!(
        (e.details["field"].as_str(), e.details["reason"].as_str()),
        (Some("files"), Some("material_not_shareable"))
    );
    assert!(sent(&t).is_empty());
}

#[tokio::test]
async fn a_messenger_documents_echo_before_its_receipt_binds_to_it() {
    let t = setup().await;
    let (c, page) = customer(&t, "messenger", "messenger_attachments").await;
    let pdf = upload(&t, "application/pdf", "katalog.pdf", PDF).await;
    let before = media_of(&t.w.uow.snapshot(), t.w.ws).len();
    let mut echo = drafts("messenger_attachments")
        .into_iter()
        .find(|d| d.kind == EventKind::MessageEcho)
        .unwrap();
    echo.external_id = "m_OUR-DOC".into();
    let m = &mut echo.payload["messaging"]["message"];
    m["mid"] = json!("m_OUR-DOC");
    m["attachments"][0]["type"] = json!("file");
    deliver_during_send(&t, page, echo, 1);
    t.meta.push_send_text(Ok(receipt("m_OUR-DOC")));
    let out = replies::reply(&t.w.deps, &t.w.owner_ctx, c, with_files("", file(pdf)))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    let messages = outbound(&t, c);
    assert_eq!(messages.len(), 1);
    assert_eq!(
        (
            messages[0].body.as_str(),
            messages[0].external_id.as_deref()
        ),
        ("[document]", Some("m_OUR-DOC"))
    );
    assert_eq!(media_of(&t.w.uow.snapshot(), t.w.ws).len(), before + 1);
}

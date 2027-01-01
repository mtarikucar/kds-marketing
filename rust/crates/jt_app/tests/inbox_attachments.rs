//! Email attachments in the inbox (spec 2026-10-30-leads-pool-outreach-design.md §3.15): an
//! inbound email's files are stored, within caps, before the poll's transaction (and deleted
//! again when it fails or the email is a duplicate), linked to the message and the person when the
//! email is consumed, listed with the messages, and never put in an event's payload.

mod support;

use jt_app::usecases::materials;
use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{
    InboundAttachment, InboundEventDraft, MailOriginal, MailboxCursor, PolledMail,
};
use jt_app::ports::documents::{
    DocumentError, DocumentFormat, DocumentPage, DocumentReader, DocumentText,
};
use jt_app::ports::files::FileMaintenance;
use jt_app::ports::mail_files::{MailFileDirection, MailFileRow, MailFileState, SkipReason};
use jt_app::usecases::inbox::attachments::{
    MAX_INBOUND_DAILY_BYTES, MAX_INBOUND_FILE_BYTES, MAX_INBOUND_FILES,
};
use jt_app::usecases::inbox::conversations::{self, MessagesInput};
use jt_app::usecases::inbox::erasure;
use jt_app::usecases::jobs;
use jt_connector::EventKind;
use jt_inbox::ConversationId;
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use jt_testkit::fakes::ScriptedConnector;
use jt_testkit::fakes::files::MemoryFiles;
use serde_json::json;
use support::World;
use time::{Duration, OffsetDateTime};

/// A PDF's first bytes, then words that must never reach a payload, a log or the ledger.
const PDF: &[u8] = b"%PDF-1.7 PRIVATE-QUOTE-CONTENT";

/// A mailbox world whose file store is in memory.
async fn setup() -> (
    World,
    ConversationId,
    Arc<ScriptedConnector>,
    Arc<MemoryFiles>,
) {
    let (mut w, c, mail) = support::outbound::setup_channel("mailbox").await;
    let files = Arc::new(MemoryFiles::default());
    w.deps.files = files.clone();
    (w, c, mail, files)
}

fn attachment(filename: &str, mime: &str, bytes: &[u8]) -> InboundAttachment {
    InboundAttachment {
        filename: filename.into(),
        declared_mime: mime.into(),
        bytes: bytes.to_vec(),
    }
}

/// An email from Ada (UID `uid`) with `files`, as a poll gives it: the payload names each file,
/// the bytes come apart.
fn email(uid: u32, files: Vec<InboundAttachment>) -> PolledMail {
    let listed: Vec<_> = files
        .iter()
        .map(|a| json!({"filename": a.filename, "declared_mime": a.declared_mime, "size": a.bytes.len()}))
        .collect();
    PolledMail {
        draft: InboundEventDraft {
            external_id: format!("imap:support@example.com:INBOX:7:{uid}"),
            kind: EventKind::Message,
            payload: json!({
                "from": "ada@example.com",
                "subject": "Teklif",
                "text": "Ekte teklifimiz var",
                "message_id": format!("<m{uid}@example.invalid>"),
                "attachments": listed,
                "mailbox": "INBOX",
            }),
            occurred_at: None,
        },
        attachments: files,
    }
}

/// Polls `mail` once with `polled`; the job's report.
async fn poll(w: &World, mail: &ScriptedConnector, polled: Vec<PolledMail>) -> jobs::JobReport {
    mail.push_mailbox_poll_mail(Ok((polled, MailboxCursor::default())));
    jobs::run_mail_inbox_poll(&w.deps, w.owner_ctx.now).await
}

fn mail_rows(w: &World) -> Vec<MailFileRow> {
    let mut rows: Vec<MailFileRow> = w
        .uow
        .snapshot()
        .mail_files
        .rows
        .into_iter()
        .filter(|(ws, _)| *ws == w.ws)
        .map(|(_, r)| r)
        .collect();
    rows.sort_by_key(|r| (r.created_at, r.filename.clone(), r.id));
    rows
}

fn stored_ids(files: &MemoryFiles, ws: WorkspaceId) -> Vec<FileId> {
    let mut ids: Vec<FileId> = files
        .files
        .lock()
        .unwrap()
        .keys()
        .filter(|(w, _)| *w == ws)
        .map(|(_, id)| *id)
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn attachments_stored_as_octet_stream() {
    let (w, _, mail, files) = setup().await;
    let report = poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![attachment("teklif.pdf", "application/pdf", PDF)],
        )],
    )
    .await;
    assert_eq!(report.failed, 0);
    let rows = mail_rows(&w);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.direction, MailFileDirection::Inbound);
    assert_eq!(row.state, MailFileState::Stored);
    assert_eq!(row.filename, "teklif.pdf");
    assert_eq!(row.declared_mime, "application/pdf");
    assert_eq!(row.size_bytes, PDF.len() as u64);
    assert_eq!(
        row.event_external_id.as_deref(),
        Some("imap:support@example.com:INBOX:7:1")
    );
    assert!(row.sha256.as_deref().is_some_and(|h| h.len() == 64));
    // The store keeps any bytes, whatever the email said they are.
    let kept = files.files.lock().unwrap()[&(w.ws, row.id)].clone();
    assert_eq!(kept.mime, "application/octet-stream");
    assert_eq!(kept.bytes, PDF);
    assert_eq!(kept.filename, "teklif.pdf");
}

#[tokio::test]
async fn caps_skip_with_reason() {
    let (w, _, mail, files) = setup().await;
    // Past the most files an email keeps: the first twenty are kept, the rest skipped.
    let many: Vec<_> = (0..=MAX_INBOUND_FILES)
        .map(|i| attachment(&format!("{i:02}.txt"), "text/plain", b"x"))
        .collect();
    // Larger than one file may be.
    let large = vec![0u8; MAX_INBOUND_FILE_BYTES as usize + 1];
    poll(
        &w,
        &mail,
        vec![
            email(1, many),
            email(
                2,
                vec![attachment("big.bin", "application/octet-stream", &large)],
            ),
        ],
    )
    .await;
    let rows = mail_rows(&w);
    assert_eq!(rows.len(), MAX_INBOUND_FILES + 2);
    let skipped: Vec<_> = rows
        .iter()
        .filter(|r| r.state == MailFileState::Skipped)
        .map(|r| (r.filename.as_str(), r.skip_reason, r.sha256.is_none()))
        .collect();
    assert_eq!(
        skipped,
        [
            ("20.txt", Some(SkipReason::TooManyFiles), true),
            ("big.bin", Some(SkipReason::FileTooLarge), true),
        ]
    );
    assert_eq!(stored_ids(&files, w.ws).len(), MAX_INBOUND_FILES);

    // The workspace's bytes of the last day: a file past them is skipped, a smaller one after it
    // still fits.
    let cap = rows[0].capability_id.unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.mail_files()
        .insert(MailFileRow {
            id: FileId::new_v7(),
            direction: MailFileDirection::Inbound,
            state: MailFileState::Stored,
            skip_reason: None,
            capability_id: Some(cap),
            event_external_id: Some("imap:earlier".into()),
            message_id: None,
            person_id: None,
            filename: "earlier.bin".into(),
            declared_mime: "application/octet-stream".into(),
            mime: None,
            size_bytes: MAX_INBOUND_DAILY_BYTES - 100 - MAX_INBOUND_FILES as u64,
            sha256: Some("0".repeat(64)),
            created_at: w.owner_ctx.now - Duration::hours(23),
            expires_at: None,
            deleted_at: None,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    poll(
        &w,
        &mail,
        vec![email(
            3,
            vec![
                attachment("over.pdf", "application/pdf", &[1u8; 101]),
                attachment("fits.pdf", "application/pdf", &[1u8; 100]),
            ],
        )],
    )
    .await;
    let states: Vec<_> = mail_rows(&w)
        .into_iter()
        .filter(|r| r.event_external_id.as_deref() == Some("imap:support@example.com:INBOX:7:3"))
        .map(|r| (r.filename, r.state, r.skip_reason))
        .collect();
    assert_eq!(
        states,
        [
            ("fits.pdf".to_owned(), MailFileState::Stored, None),
            (
                "over.pdf".to_owned(),
                MailFileState::Skipped,
                Some(SkipReason::DailyLimit)
            ),
        ]
    );
}

#[tokio::test]
async fn duplicate_draft_deletes_its_files() {
    let (w, _, mail, files) = setup().await;
    let once = email(1, vec![attachment("teklif.pdf", "application/pdf", PDF)]);
    poll(&w, &mail, vec![once.clone()]).await;
    let first = stored_ids(&files, w.ws);
    assert_eq!(first.len(), 1);
    // The same email again (a poll repeated after a lost answer): its new copy goes.
    let report = poll(&w, &mail, vec![once]).await;
    assert_eq!((report.failed, report.skipped), (0, 1));
    assert_eq!(stored_ids(&files, w.ws), first);
    assert_eq!(mail_rows(&w).len(), 1);
}

#[tokio::test]
async fn failed_transaction_deletes_its_files() {
    let (w, _, mail, files) = setup().await;
    w.uow.fail_mail_cursor(1);
    let report = poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![attachment("teklif.pdf", "application/pdf", PDF)],
        )],
    )
    .await;
    assert_eq!(report.failed, 1);
    assert!(stored_ids(&files, w.ws).is_empty());
    assert!(mail_rows(&w).is_empty());
    assert!(w.uow.snapshot().inbound_events.is_empty());
    // Polled again, the email and its file are kept.
    let report = poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![attachment("teklif.pdf", "application/pdf", PDF)],
        )],
    )
    .await;
    assert_eq!(report.failed, 0);
    assert_eq!(stored_ids(&files, w.ws).len(), 1);
    assert_eq!(mail_rows(&w).len(), 1);
}

#[tokio::test]
async fn consumer_links_files_to_message_and_person() {
    let (w, c, mail, _) = setup().await;
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![
                attachment("teklif.pdf", "application/pdf", PDF),
                attachment("liste.csv", "text/csv", b"a,b\n"),
            ],
        )],
    )
    .await;
    let s = w.uow.snapshot();
    let message = s
        .inbox
        .messages
        .iter()
        .find(|m| {
            m.conversation_id == c && m.external_id.as_deref() == Some("<m1@example.invalid>")
        })
        .expect("the email is a message")
        .id;
    let person = s
        .inbox
        .conversations
        .iter()
        .find(|x| x.id == c)
        .unwrap()
        .person_id;
    let rows = mail_rows(&w);
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r.message_id == Some(message) && r.person_id == Some(person))
    );
}

#[tokio::test]
async fn messages_list_shows_attachments() {
    let (w, c, mail, _) = setup().await;
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![
                attachment("teklif.pdf", "application/pdf", PDF),
                attachment(
                    "big.bin",
                    "application/octet-stream",
                    &vec![0u8; MAX_INBOUND_FILE_BYTES as usize + 1],
                ),
            ],
        )],
    )
    .await;
    let page = conversations::messages(
        &w.deps,
        &w.owner_ctx,
        c,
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
        .find(|m| m.message.external_id.as_deref() == Some("<m1@example.invalid>"))
        .unwrap();
    let listed = serde_json::to_value(item).unwrap()["attachments"].clone();
    let rows = mail_rows(&w);
    let stored = rows.iter().find(|r| r.filename == "teklif.pdf").unwrap();
    assert_eq!(
        listed,
        json!([
            {"index": 0, "kind": "file", "file_id": stored.id, "filename": "teklif.pdf",
             "declared_mime": "application/pdf", "mime": null, "size_bytes": PDF.len(),
             "width": null, "height": null, "state": "stored", "reason": null,
             "skip_reason": null},
            {"index": 1, "kind": "file", "file_id": null, "filename": "big.bin",
             "declared_mime": "application/octet-stream", "mime": null,
             "size_bytes": MAX_INBOUND_FILE_BYTES + 1, "width": null, "height": null,
             "state": "skipped", "reason": "file_too_large", "skip_reason": "file_too_large"},
        ])
    );
    // A message without files lists none.
    let other = page.items.iter().find(|m| m.message.id != item.message.id);
    if let Some(other) = other {
        assert_eq!(
            serde_json::to_value(other).unwrap()["attachments"],
            json!([])
        );
    }
}

#[tokio::test]
async fn payload_never_holds_bytes() {
    let (w, _, mail, _) = setup().await;
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![attachment("teklif.pdf", "application/pdf", PDF)],
        )],
    )
    .await;
    let row = mail_rows(&w).remove(0);
    let events = w.uow.snapshot().inbound_events;
    assert_eq!(events.len(), 1);
    let payload = &events[0].event.payload;
    assert_eq!(
        payload["attachments"],
        json!([{"filename": "teklif.pdf", "declared_mime": "application/pdf",
                "size": PDF.len(), "file_id": row.id}])
    );
    let text = payload.to_string();
    assert!(!text.contains("PRIVATE-QUOTE-CONTENT"), "{text}");
    assert!(events[0].raw.is_none());
    for entry in w.uow.snapshot().ledger {
        assert!(
            !entry
                .entry
                .payload
                .to_string()
                .contains("PRIVATE-QUOTE-CONTENT")
        );
    }
}

#[tokio::test]
async fn an_erased_senders_email_keeps_no_files() {
    let (w, c, mail, files) = setup().await;
    let person = w
        .uow
        .snapshot()
        .inbox
        .conversations
        .iter()
        .find(|x| x.id == c)
        .unwrap()
        .person_id;
    erasure::erase(
        &w.deps,
        &w.owner_ctx,
        person,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let report = poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![attachment("teklif.pdf", "application/pdf", PDF)],
        )],
    )
    .await;
    assert_eq!(report.failed, 0);
    assert!(stored_ids(&files, w.ws).is_empty());
    assert!(mail_rows(&w).is_empty());
}

/// Every file of the workspace's store is an orphan candidate (as a day-old file the store's
/// sweep lists).
struct EveryFile(Arc<MemoryFiles>);

#[async_trait::async_trait]
impl FileMaintenance for EveryFile {
    async fn orphan_candidates(
        &self,
        ws: WorkspaceId,
        _: OffsetDateTime,
    ) -> Result<Vec<FileId>, jt_app::error::AppError> {
        Ok(stored_ids(&self.0, ws))
    }
}

#[tokio::test]
async fn the_store_sweep_keeps_mail_files() {
    let (mut w, _, mail, files) = setup().await;
    w.deps.file_maintenance = Arc::new(EveryFile(files.clone()));
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![
                attachment("teklif.pdf", "application/pdf", PDF),
                attachment("liste.csv", "text/csv", b"a,b\n"),
            ],
        )],
    )
    .await;
    let rows = mail_rows(&w);
    // The sweep keeps the bytes of every mail file its row holds; once a row is deleted (a crash
    // after its erasure or purge committed, before the bytes went), the sweep deletes them.
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.mail_files()
        .mark_deleted(&[rows[1].id], w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    materials::files::cleanup_files(&w.deps, w.ws)
        .await
        .unwrap();
    assert_eq!(stored_ids(&files, w.ws), [rows[0].id]);
}

/// A JPEG's first bytes with a frame header naming 640x480 pixels; the rest is invented.
fn jpeg() -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, b'J', b'F'];
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80]);
    out.extend_from_slice(b"INVENTED-PIXELS");
    out
}

/// An email's photo is what its bytes are, whatever the email called it: kept with its type
/// under the store's own name, listed as an image, shown inline to a person and handed to an
/// agent as image content. A page that calls itself a JPEG, and a PDF, stay files: kept as bytes,
/// downloads only.
#[tokio::test]
async fn an_emails_photo_is_kept_listed_and_opened_as_an_image() {
    use jt_app::usecases::inbox::media::{self, Hand, MediaInput};
    let (w, c, mail, files) = setup().await;
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![
                attachment("IMG_0001.bin", "application/octet-stream", &jpeg()),
                attachment("teklif.pdf", "application/pdf", PDF),
                attachment(
                    "photo.jpg",
                    "image/jpeg",
                    b"<html><script>x</script></html>",
                ),
            ],
        )],
    )
    .await;
    let rows = mail_rows(&w);
    let by_name = |name: &str| rows.iter().find(|r| r.filename == name).unwrap().clone();
    let (photo, pdf, page) = (
        by_name("IMG_0001.bin"),
        by_name("teklif.pdf"),
        by_name("photo.jpg"),
    );
    assert_eq!(photo.mime.as_deref(), Some("image/jpeg"));
    assert_eq!(pdf.mime, None);
    assert_eq!(page.mime, None);
    {
        let kept = files.files.lock().unwrap();
        assert_eq!(kept[&(w.ws, photo.id)].mime, "image/jpeg");
        assert_eq!(kept[&(w.ws, photo.id)].filename, "image.jpg");
        assert_eq!(kept[&(w.ws, pdf.id)].mime, "application/octet-stream");
        assert_eq!(kept[&(w.ws, page.id)].mime, "application/octet-stream");
    }
    let listed = conversations::messages(
        &w.deps,
        &w.owner_ctx,
        c,
        MessagesInput {
            cursor: None,
            limit: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let item = listed
        .items
        .iter()
        .find(|m| m.message.external_id.as_deref() == Some("<m1@example.invalid>"))
        .unwrap();
    let kinds: Vec<_> = item
        .attachments
        .iter()
        .map(|a| serde_json::to_value(a.kind).unwrap())
        .collect();
    assert_eq!(kinds, [json!("image"), json!("file"), json!("file")]);
    let message = photo.message_id.unwrap();
    // To an agent: the image itself.
    let opened = media::open(
        &w.deps,
        &w.owner_ctx,
        message,
        MediaInput {
            index: Some(0),
            ..Default::default()
        },
        Hand::Content,
    )
    .await
    .unwrap();
    assert_eq!(
        opened.image.as_ref().map(|(_, mime)| mime.as_str()),
        Some("image/jpeg")
    );
    // To a person: an inline address, never the attachment download.
    let shown = media::open(
        &w.deps,
        &w.owner_ctx,
        message,
        MediaInput {
            index: Some(0),
            ..Default::default()
        },
        Hand::Address,
    )
    .await
    .unwrap();
    assert!(!shown.url.unwrap().contains("purpose=attachment"));
    // The page stays a download.
    let downloaded = media::open(
        &w.deps,
        &w.owner_ctx,
        message,
        MediaInput {
            index: Some(2),
            ..Default::default()
        },
        Hand::Address,
    )
    .await
    .unwrap();
    assert!(downloaded.url.unwrap().ends_with("?purpose=attachment"));
}

/// An email too large to be read whole is filed under its marker with the text that could be
/// read, no file kept, and read as the person's own words after it.
#[tokio::test]
async fn a_too_large_email_is_filed_under_its_marker() {
    let (w, c, mail, _) = setup().await;
    let mut big = email(1, vec![]);
    big.draft.payload["too_large"] = json!(true);
    big.draft.payload["text"] = json!("Fotoğraflar ekte");
    let mut empty = email(2, vec![]);
    empty.draft.payload["too_large"] = json!(true);
    empty.draft.payload["text"] = json!("");
    poll(&w, &mail, vec![big, empty]).await;
    let listed = conversations::messages(
        &w.deps,
        &w.owner_ctx,
        c,
        MessagesInput {
            cursor: None,
            limit: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let body = |id: &str| {
        listed
            .items
            .iter()
            .find(|m| m.message.external_id.as_deref() == Some(id))
            .unwrap()
            .message
            .body
            .clone()
    };
    assert_eq!(
        body("<m1@example.invalid>"),
        "[email too large]\nFotoğraflar ekte"
    );
    assert_eq!(body("<m2@example.invalid>"), "[email too large]");
    assert!(mail_rows(&w).is_empty());
}

#[tokio::test]
async fn an_emails_file_opens_as_a_download_and_is_recorded() {
    use jt_app::usecases::inbox::media::{self, Hand, MediaInput};
    let (w, _, mail, _) = setup().await;
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![attachment("teklif.pdf", "application/pdf", PDF)],
        )],
    )
    .await;
    let row = mail_rows(&w).remove(0);
    let message = row.message_id.expect("linked to its message");
    // Where no reader can read it, an agent still gets its address, and is told why.
    let opened = media::open(
        &w.deps,
        &w.owner_ctx,
        message,
        MediaInput::default(),
        Hand::Content,
    )
    .await
    .unwrap();
    assert!(opened.image.is_none());
    assert_eq!(opened.unreadable, Some("unsupported"));
    assert_eq!(
        opened.url.as_deref(),
        Some(
            format!(
                "https://files.example.com/files/{}?purpose=attachment",
                row.id
            )
            .as_str()
        )
    );
    let entries = w.entries("inbox.media.opened");
    assert_eq!(entries.len(), 1);
    assert!(!entries[0].payload.to_string().contains("quote"));
}

#[tokio::test]
async fn erasing_the_person_deletes_their_email_files() {
    let (w, c, mail, files) = setup().await;
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![attachment("teklif.pdf", "application/pdf", PDF)],
        )],
    )
    .await;
    assert_eq!(stored_ids(&files, w.ws).len(), 1);
    let person = w
        .uow
        .snapshot()
        .inbox
        .conversations
        .iter()
        .find(|x| x.id == c)
        .unwrap()
        .person_id;
    erasure::erase(
        &w.deps,
        &w.owner_ctx,
        person,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    assert!(stored_ids(&files, w.ws).is_empty());
    let row = mail_rows(&w).remove(0);
    assert_eq!(
        (row.state, row.filename.as_str()),
        (MailFileState::Deleted, "")
    );
}

/// `inbox.context` lists each recent message's files as `inbox.messages.list` does: the same
/// views, the same indices `inbox.message_media` takes.
#[tokio::test]
async fn the_context_lists_each_recent_messages_files() {
    use jt_app::usecases::inbox::context;
    let (w, c, mail, _) = setup().await;
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![
                attachment("IMG_0001.bin", "application/octet-stream", &jpeg()),
                attachment("teklif.pdf", "application/pdf", PDF),
            ],
        )],
    )
    .await;
    let out = context::context(&w.deps, &w.owner_ctx, c).await.unwrap();
    let listed = conversations::messages(
        &w.deps,
        &w.owner_ctx,
        c,
        MessagesInput {
            cursor: None,
            limit: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let in_list = listed
        .items
        .iter()
        .find(|m| m.message.external_id.as_deref() == Some("<m1@example.invalid>"))
        .unwrap();
    let json = serde_json::to_value(&out).unwrap();
    let recent = json["recent_conversations"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["external_id"] == "<m1@example.invalid>")
        .unwrap()
        .clone();
    assert_eq!(
        recent["attachments"],
        serde_json::to_value(&in_list.attachments).unwrap()
    );
    assert_eq!(recent["attachments"][0]["index"], 0);
    assert_eq!(recent["attachments"][0]["kind"], "image");
    assert_eq!(recent["attachments"][1]["index"], 1);
    assert_eq!(recent["attachments"][1]["kind"], "file");
}

/// Reads as text what follows a PDF's first line, one page to every 10 characters; a document
/// that says SCAN has none, and its pages are images.
struct FakeReader;

#[async_trait::async_trait]
impl DocumentReader for FakeReader {
    async fn text(&self, bytes: Vec<u8>) -> Result<DocumentText, DocumentError> {
        let text = String::from_utf8(bytes).map_err(|_| DocumentError::Unsupported)?;
        let scanned = text.contains("SCAN");
        Ok(DocumentText {
            format: DocumentFormat::Pdf,
            text: if scanned { String::new() } else { text },
            pages: Some(3),
            scanned,
            cut: false,
        })
    }
    async fn page(&self, _: Vec<u8>, page: u32, _: usize) -> Result<DocumentPage, DocumentError> {
        if page > 3 {
            return Err(DocumentError::NoSuchPage { pages: 3 });
        }
        Ok(DocumentPage {
            png: format!("PNG{page}").into_bytes(),
            width: 10,
            height: 20,
            pages: 3,
        })
    }
}

/// An agent reads an email's files through the answer itself, whatever they are: a document's
/// text in slices, a scan and any page as images, and any file's own bytes in slices.
#[tokio::test]
async fn an_agent_reads_any_file_without_an_address() {
    use base64::Engine as _;
    use jt_app::usecases::inbox::media::{self, Form, Hand, MediaInput};
    let (mut w, _, mail, _) = setup().await;
    w.deps.documents = Arc::new(FakeReader);
    let zip = [b"PK\x03\x04".as_slice(), &[0xff; 20]].concat();
    poll(
        &w,
        &mail,
        vec![email(
            1,
            vec![
                attachment("a.pdf", "application/pdf", "%PDF şöyle uzun".as_bytes()),
                attachment("b.pdf", "application/pdf", b"%PDF SCAN"),
                attachment("c.zip", "application/zip", &zip),
            ],
        )],
    )
    .await;
    let message = mail_rows(&w)[0].message_id.unwrap();
    let open =
        |input: MediaInput| media::open(&w.deps, &w.owner_ctx, message, input, Hand::Content);
    let first = open(MediaInput {
        length: Some(8),
        ..Default::default()
    })
    .await
    .unwrap();
    let part = first.document.unwrap();
    assert_eq!(
        (part.text.as_str(), part.next_offset),
        ("%PDF şöy", Some(8))
    );
    let rest = open(MediaInput {
        offset: Some(8),
        ..Default::default()
    })
    .await
    .unwrap()
    .document
    .unwrap();
    assert_eq!((rest.text.as_str(), rest.next_offset), ("le uzun", None));
    // A scan: its first page at once, the others when asked for.
    let scan = open(MediaInput {
        index: Some(1),
        ..Default::default()
    })
    .await
    .unwrap();
    assert!(scan.document.unwrap().scanned);
    assert_eq!(scan.page.unwrap().pages, 3);
    let decode = |data: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap()
    };
    assert_eq!(decode(&scan.image.unwrap().0), b"PNG1");
    let third = open(MediaInput {
        index: Some(1),
        page: Some(3),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(decode(&third.image.unwrap().0), b"PNG3");
    let none = open(MediaInput {
        index: Some(1),
        page: Some(4),
        ..Default::default()
    })
    .await
    .unwrap_err();
    assert_eq!(none.details["why"], "no_such_page");
    assert_eq!(none.details["pages"], 3);
    // A file no reader reads says so, and its bytes are there in slices.
    let facts = open(MediaInput {
        index: Some(2),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(facts.unreadable, Some("unsupported"));
    let mut whole = Vec::new();
    let mut next = Some(0);
    while let Some(offset) = next {
        let mut slice = open(MediaInput {
            index: Some(2),
            form: Some(Form::File),
            offset: Some(offset),
            length: Some(10),
            ..Default::default()
        })
        .await
        .unwrap();
        whole.extend(decode(&slice.blob.take().unwrap().0));
        next = slice.file.unwrap().next_offset;
    }
    assert_eq!(whole, zip);
    assert_eq!(
        open(MediaInput {
            index: Some(2),
            form: Some(Form::File),
            offset: Some(24),
            ..Default::default()
        })
        .await
        .unwrap_err()
        .code,
        jt_app::error::ErrorCode::Validation
    );
    let entries = w.entries("inbox.media.opened");
    assert!(entries.iter().any(|e| e.payload["as"] == "file"));
}

fn original() -> MailOriginal {
    MailOriginal {
        raw: b"Cc: b@example.com\r\n\r\nMerhaba".to_vec(),
        size: 28,
        truncated: false,
        headers: vec![
            ("Cc".into(), "b@example.com".into()),
            ("X-Mailer".into(), "M".into()),
        ],
        text: "Merhaba".into(),
        html: "<p>Merhaba</p>".into(),
        files: vec![("a.pdf".into(), "application/pdf".into(), 9)],
    }
}

/// An email is listed with its own fields; its original is read from the mailbox, whole or as a
/// file, and what was stored stands in when the mailbox no longer has it.
#[tokio::test]
async fn an_emails_fields_are_listed_and_its_original_is_read_from_the_mailbox() {
    use jt_app::usecases::inbox::media::Form;
    use jt_app::usecases::inbox::original::{self, OriginalInput, OriginalSource};
    let (w, c, mail, _) = setup().await;
    let mut copied = email(2, vec![]);
    copied.draft.payload["to"] = json!("support@example.com");
    copied.draft.payload["raw"] = json!({"cc": "c@example.com", "bcc": null});
    poll(&w, &mail, vec![email(1, vec![]), copied]).await;
    let listed = conversations::messages(&w.deps, &w.owner_ctx, c, MessagesInput::default())
        .await
        .unwrap();
    let find = |id: &str| {
        listed
            .items
            .iter()
            .find(|m| m.message.external_id.as_deref() == Some(id))
            .unwrap()
    };
    let old = find("<m1@example.invalid>");
    let fields = old.mail.as_ref().unwrap();
    assert_eq!(fields.subject.as_deref(), Some("Teklif"));
    assert_eq!(fields.from.as_deref(), Some("ada@example.com"));
    assert!(!fields.complete);
    let new = find("<m2@example.invalid>").mail.as_ref().unwrap();
    assert!(new.complete);
    assert_eq!(new.cc.as_deref(), Some("c@example.com"));
    assert_eq!(new.to.as_deref(), Some("support@example.com"));

    let id = old.message.id;
    mail.push_mail_original(Ok(Some(original())));
    let read = original::open(&w.deps, &w.owner_ctx, id, OriginalInput::default())
        .await
        .unwrap();
    assert_eq!(read.source, OriginalSource::Mailbox);
    assert_eq!(
        mail.mail_original_calls(),
        ["imap:support@example.com:INBOX:7:1"]
    );
    let fields = read.mail.unwrap();
    assert!(fields.complete);
    assert_eq!(fields.cc.as_deref(), Some("b@example.com"));
    let body = read.original.unwrap();
    assert_eq!(body.headers.len(), 2);
    assert_eq!(body.html, "<p>Merhaba</p>");
    assert_eq!(body.files[0].filename, "a.pdf");
    let file = || OriginalInput {
        form: Some(Form::File),
        ..Default::default()
    };
    mail.push_mail_original(Ok(Some(original())));
    let whole = original::open(&w.deps, &w.owner_ctx, id, file())
        .await
        .unwrap();
    assert_eq!(whole.bytes.unwrap(), original().raw);

    // Deleted from the mailbox: what was stored, saying so; there is no file to hand over.
    mail.push_mail_original(Ok(None));
    let stored = original::open(&w.deps, &w.owner_ctx, id, OriginalInput::default())
        .await
        .unwrap();
    assert_eq!(stored.source, OriginalSource::Stored);
    assert_eq!(stored.mailbox, Some("gone"));
    assert_eq!(stored.payload.unwrap()["subject"], "Teklif");
    mail.push_mail_original(Err(jt_connector::ConnectorError::transient("x")));
    let refused = original::open(&w.deps, &w.owner_ctx, id, file())
        .await
        .unwrap_err();
    assert_eq!(refused.details["why"], "unavailable");
    let entries = w.entries("inbox.original.opened");
    assert_eq!(entries.len(), 4);
    assert!(!entries[0].payload.to_string().contains("Teklif"));

    // An erased person's email has no original.
    let person = w.uow.snapshot().inbox.conversations[0].person_id;
    erasure::erase(
        &w.deps,
        &w.owner_ctx,
        person,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let erased = original::open(&w.deps, &w.owner_ctx, id, OriginalInput::default())
        .await
        .unwrap_err();
    assert_eq!(erased.details["why"], "erased");
}

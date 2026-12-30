//! Who an email goes to besides the person answered (`cc`, `bcc`), and the emails the business
//! sends from another mail program, filed from the mailbox's sent folder.

mod support;

use std::sync::Arc;

use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{
    InboundAttachment, InboundEventDraft, MailMessage, MailboxCursor, PolledMail, SendReceipt,
};
use jt_app::ports::mail_files::MailFileState;
use jt_app::usecases::inbox::conversations::{self, MessageView, MessagesInput};
use jt_app::usecases::inbox::original::{self, OriginalInput, OriginalSource};
use jt_app::usecases::inbox::{erasure, people, replies};
use jt_app::usecases::jobs;
use jt_connector::EventKind;
use jt_inbox::{
    Author, Channel, Consent, ConsentId, ConsentKind, ConsentSource, ConvState, ConversationId,
    Direction, MsgStatus, PersonId, Suppression, SuppressionReason, SyncState,
};
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{ConnectorCall, ScriptedConnector};
use serde_json::{Value, json};
use support::World;
use support::outbound::setup_channel;

const OWN: &str = "support@example.com";

/// A mailbox world whose account and file store are known.
async fn setup() -> (World, ConversationId, Arc<ScriptedConnector>) {
    let (mut w, c, mail) = setup_channel("mailbox").await;
    w.deps.files = Arc::new(MemoryFiles::default());
    let cap = w.uow.snapshot().inbox.conversations[0].capability_id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut capability = r.capabilities().lock(cap).await.unwrap().unwrap();
    capability.external_id = Some(OWN.into());
    r.capabilities().update(capability).await.unwrap();
    r.commit().await.unwrap();
    (w, c, mail)
}

async fn reply(w: &World, c: ConversationId, more: Value) -> Result<replies::ReplyOut, AppError> {
    let mut input = json!({"text": "Merhaba", "intent": "reply", "subject": "Teklif"});
    for (key, value) in more.as_object().unwrap() {
        input[key] = value.clone();
    }
    replies::reply(
        &w.deps,
        &w.owner_ctx,
        c,
        serde_json::from_value(input).unwrap(),
    )
    .await
}

fn accept(mail: &ScriptedConnector) {
    mail.push_mail(Ok(SendReceipt {
        provider_id: "accepted".into(),
        cost_minor: None,
    }));
}

fn sent_mails(mail: &ScriptedConnector) -> Vec<MailMessage> {
    mail.calls()
        .into_iter()
        .filter_map(|c| match c {
            ConnectorCall::SendMail { message, .. } => Some(message),
            _ => None,
        })
        .collect()
}

/// The sent folder's copy (UID `uid`) of an email from the business to `to`.
fn copy(uid: u32, to: &str, more: Value) -> PolledMail {
    let mut payload = json!({
        "status": "sent",
        "from": OWN,
        "to": to,
        "subject": "Teklif",
        "text": format!("Outlook'tan yazdım {uid}"),
        "message_id": format!("<s{uid}@outlook.invalid>"),
        "raw": {"cc": null, "bcc": null},
        "attachments": [],
        "mailbox": "Sent",
    });
    for (key, value) in more.as_object().unwrap() {
        payload[key] = value.clone();
    }
    PolledMail {
        draft: InboundEventDraft {
            external_id: format!("imap:{OWN}:Sent:7:{uid}"),
            kind: EventKind::Status,
            payload,
            occurred_at: None,
        },
        attachments: vec![],
    }
}

fn with_file(mut mail: PolledMail) -> PolledMail {
    let bytes = b"%PDF-1.7 teklif".to_vec();
    mail.draft.payload["attachments"] = json!([{"filename": "teklif.pdf", "declared_mime": "application/pdf", "size": bytes.len()}]);
    mail.attachments = vec![InboundAttachment {
        filename: "teklif.pdf".into(),
        declared_mime: "application/pdf".into(),
        bytes,
    }];
    mail
}

async fn poll(w: &World, mail: &ScriptedConnector, polled: Vec<PolledMail>) {
    mail.push_mailbox_poll_mail(Ok((polled, MailboxCursor::default())));
    let report = jobs::run_mail_inbox_poll(&w.deps, w.owner_ctx.now).await;
    assert_eq!(report.failed, 0);
}

async fn listed(w: &World, c: ConversationId) -> Vec<MessageView> {
    conversations::messages(&w.deps, &w.owner_ctx, c, MessagesInput::default())
        .await
        .unwrap()
        .items
}

async fn person(w: &World, name: &str, address: &str) -> PersonId {
    people::create(
        &w.deps,
        &w.owner_ctx,
        serde_json::from_value(json!({
            "display_name": name,
            "identities": [{"channel": "email", "value": address}],
            "source": "form",
        }))
        .unwrap(),
    )
    .await
    .unwrap()
    .person
    .id
}

#[tokio::test]
async fn a_reply_is_copied_and_says_to_whom() {
    let (w, c, mail) = setup().await;
    accept(&mail);
    let out = reply(
        &w,
        c,
        json!({
            // The addresses of the email answered, as they are: the mailbox itself, the person
            // answered and a repeat are left out.
            "cc": ["Can <Can@Example.com>", OWN, "ada@example.com", "can@example.com"],
            "bcc": ["gizli@example.com"],
        }),
    )
    .await
    .unwrap();
    assert_eq!(out.state, "sent");
    let sent = &sent_mails(&mail)[0];
    assert_eq!(sent.to, "ada@example.com");
    assert_eq!(sent.cc, ["can@example.com"]);
    assert_eq!(sent.bcc, ["gizli@example.com"]);
    let item = listed(&w, c).await.remove(0);
    let fields = item.mail.unwrap();
    assert_eq!(fields.cc.as_deref(), Some("can@example.com"));
    assert_eq!(fields.bcc.as_deref(), Some("gizli@example.com"));
}

#[tokio::test]
async fn copies_are_refused_where_they_cannot_go() {
    let (w, c, mail) = setup().await;
    let bad = reply(&w, c, json!({"bcc": ["not an address"]}))
        .await
        .unwrap_err();
    assert_eq!(
        (bad.code, &bad.details["field"]),
        (ErrorCode::Validation, &json!("bcc"))
    );
    let many: Vec<_> = (0..21).map(|i| format!("p{i}@example.com")).collect();
    let many = reply(&w, c, json!({"cc": many})).await.unwrap_err();
    assert_eq!(many.details["reason"], "too_many_copies");
    let ada = w.uow.snapshot().inbox.conversations[0].person_id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.consents()
        .insert(Consent {
            id: ConsentId::new_v7(),
            person_id: ada,
            channel: Channel::Email,
            kind: ConsentKind::Explicit,
            source: ConsentSource::Customer,
            at: w.owner_ctx.now,
            sync_state: SyncState::Pending,
            attempts: 0,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let ad = reply(
        &w,
        c,
        json!({"cc": ["can@example.com"], "intent": "commercial"}),
    )
    .await
    .unwrap_err();
    assert_eq!(ad.details["reason"], "copies_only_on_replies");

    // Somebody who asked for no email, and somebody erased, get no copy either.
    let quiet = person(&w, "Quiet", "quiet@example.com").await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.suppressions()
        .insert(Suppression {
            person_id: quiet,
            channel: Channel::Email,
            reason: SuppressionReason::Unsubscribe,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let refused = reply(&w, c, json!({"cc": ["quiet@example.com"]}))
        .await
        .unwrap_err();
    assert_eq!(refused.details["reason"], "copy_recipient_suppressed");
    let gone = person(&w, "Gone", "gone@example.com").await;
    erasure::erase(
        &w.deps,
        &w.owner_ctx,
        gone,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let refused = reply(&w, c, json!({"bcc": ["gone@example.com"]}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert!(sent_mails(&mail).is_empty());

    let (w, c, _) = setup_channel("sms_line").await;
    let sms = reply(&w, c, json!({"cc": ["can@example.com"], "subject": null}))
        .await
        .unwrap_err();
    assert_eq!(sms.details["reason"], "copies_only_on_email");
}

/// A bounce that names only somebody copied leaves the reply sent and the person reachable.
#[tokio::test]
async fn a_copys_bounce_is_not_the_replys() {
    let (w, c, mail) = setup().await;
    accept(&mail);
    let out = reply(&w, c, json!({"cc": ["can@example.com"]}))
        .await
        .unwrap();
    let mid = sent_mails(&mail)[0].message_id.clone();
    let bounce = |uid: u32, of: &str| {
        let mut m = copy(
            uid,
            OWN,
            json!({"status": "failed", "message_id": mid, "recipient": of}),
        );
        m.draft.external_id = format!("imap:{OWN}:INBOX:7:{uid}");
        m
    };
    let status = |w: &World| {
        let s = w.uow.snapshot().inbox;
        let m = s.messages.iter().find(|m| m.id == out.message_id).unwrap();
        (m.status.clone(), s.suppressions.len())
    };
    poll(&w, &mail, vec![bounce(1, "can@example.com")]).await;
    assert_eq!(status(&w), (MsgStatus::Sent, 0));
    poll(&w, &mail, vec![bounce(2, "ada@example.com")]).await;
    assert_eq!(status(&w), (MsgStatus::Failed, 1));
}

#[tokio::test]
async fn an_email_sent_from_another_program_is_the_answer() {
    let (w, c, mail) = setup().await;
    poll(
        &w,
        &mail,
        vec![with_file(copy(
            1,
            "Ada <ada@example.com>",
            json!({"raw": {"cc": "can@example.com", "bcc": null}}),
        ))],
    )
    .await;
    let items = listed(&w, c).await;
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item.message.direction, Direction::Outbound);
    assert_eq!(item.message.author, Author::BusinessApp);
    assert_eq!(item.message.status, MsgStatus::Sent);
    assert_eq!(item.message.body, "Outlook'tan yazdım 1");
    assert_eq!(item.attachments.len(), 1);
    assert_eq!(item.attachments[0].filename, "teklif.pdf");
    let fields = item.mail.as_ref().unwrap();
    assert_eq!(fields.cc.as_deref(), Some("can@example.com"));
    let s = w.uow.snapshot();
    let conversation = s.inbox.conversations.iter().find(|x| x.id == c).unwrap();
    assert_eq!(conversation.state, ConvState::Theirs);
    assert_eq!(s.mail_files.rows[0].1.state, MailFileState::Stored);
    let replies: Vec<_> = (s.flow.records.iter())
        .filter(|(_, r)| r.kind == "reply")
        .collect();
    assert_eq!(replies.len(), 1, "it went out to the customer");
    assert_eq!(replies[0].1.data["message_id"], json!(item.message.id));
    assert_eq!(replies[0].1.data["by"], "person");

    // Its original is read from the sent folder.
    mail.push_mail_original(Ok(None));
    let read = original::open(
        &w.deps,
        &w.owner_ctx,
        item.message.id,
        OriginalInput::default(),
    )
    .await
    .unwrap();
    assert_eq!(read.source, OriginalSource::Stored);
    assert_eq!(mail.mail_original_calls(), [format!("imap:{OWN}:Sent:7:1")]);

    // The same email seen again is filed once.
    let mut again = copy(9, "ada@example.com", json!({}));
    again.draft.payload["message_id"] = json!("<s1@outlook.invalid>");
    poll(&w, &mail, vec![again]).await;
    assert_eq!(listed(&w, c).await.len(), 1);
}

#[tokio::test]
async fn an_email_to_somebody_new_opens_their_conversation() {
    let (w, c, mail) = setup().await;
    poll(
        &w,
        &mail,
        vec![
            copy(1, "\"Yeni, Biri\" <yeni@example.com>", json!({})),
            // Only to itself, and one no person wrote.
            copy(2, OWN, json!({})),
            copy(
                3,
                "makine@example.com",
                json!({"auto_submitted": "auto-generated"}),
            ),
        ],
    )
    .await;
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.conversations.len(), 2);
    let new = s.conversations.iter().find(|x| x.id != c).unwrap();
    let who = s.people.iter().find(|p| p.id == new.person_id).unwrap();
    assert_eq!(who.display_name, "Yeni, Biri");
    assert_eq!(s.messages.len(), 1);
    // An automatic answer is the system's, and leaves the person waiting.
    poll(
        &w,
        &mail,
        vec![copy(
            4,
            "ada@example.com",
            json!({"auto_submitted": "auto-replied"}),
        )],
    )
    .await;
    assert_eq!(listed(&w, c).await[0].message.author, Author::System);
    let s = w.uow.snapshot().inbox;
    let ada = s.conversations.iter().find(|x| x.id == c).unwrap();
    assert_eq!(ada.state, ConvState::Ours);
}

/// Answering everyone names several people: the email is filed with the one it answers. A forward
/// answers the same email to somebody else, and is filed with them.
#[tokio::test]
async fn an_email_is_filed_with_whom_it_answers() {
    let (w, c, mail) = setup().await;
    let asked = PolledMail {
        draft: InboundEventDraft {
            external_id: format!("imap:{OWN}:INBOX:7:1"),
            kind: EventKind::Message,
            payload: json!({
                "from": "ada@example.com", "subject": "Soru", "text": "Fiyat?",
                "message_id": "<q@example.invalid>", "attachments": [], "mailbox": "INBOX",
            }),
            occurred_at: None,
        },
        attachments: vec![],
    };
    poll(&w, &mail, vec![asked]).await;
    let answers = json!({"in_reply_to": "<q@example.invalid>"});
    poll(
        &w,
        &mail,
        vec![
            copy(1, "can@example.com, ada@example.com", answers.clone()),
            copy(2, "usta@example.com", answers),
        ],
    )
    .await;
    let s = w.uow.snapshot().inbox;
    let of = |text: &str| {
        s.messages
            .iter()
            .find(|m| m.body.ends_with(text))
            .unwrap()
            .conversation_id
    };
    assert_eq!(of("yazdım 1"), c);
    assert_ne!(of("yazdım 2"), c);
    assert_eq!(s.conversations.len(), 2);
}

/// Jeeta's own send comes back in the sent folder, with its own `Message-ID` or one the server
/// gave it: neither is filed again.
#[tokio::test]
async fn jeetas_own_send_is_not_filed_twice() {
    let (w, c, mail) = setup().await;
    accept(&mail);
    reply(&w, c, json!({})).await.unwrap();
    let mid = sent_mails(&mail)[0].message_id.clone();
    let text = json!("Merhaba");
    poll(
        &w,
        &mail,
        vec![
            with_file(copy(
                1,
                "ada@example.com",
                json!({"message_id": mid, "text": text}),
            )),
            copy(2, "ada@example.com", json!({"text": text})),
        ],
    )
    .await;
    assert_eq!(listed(&w, c).await.len(), 1);
    assert!(w.uow.snapshot().mail_files.rows.is_empty());
}

#[tokio::test]
async fn an_email_to_somebody_erased_leaves_nothing() {
    let (w, c, mail) = setup().await;
    let ada = w.uow.snapshot().inbox.conversations[0].person_id;
    erasure::erase(
        &w.deps,
        &w.owner_ctx,
        ada,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    poll(
        &w,
        &mail,
        vec![with_file(copy(1, "ada@example.com", json!({})))],
    )
    .await;
    let s = w.uow.snapshot();
    assert!(s.inbox.messages.iter().all(|m| m.conversation_id != c));
    assert_eq!(s.inbox.messages.len(), 0);
    assert!(
        s.mail_files
            .rows
            .iter()
            .all(|(_, f)| f.state == MailFileState::Deleted)
    );
}

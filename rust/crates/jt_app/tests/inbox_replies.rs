mod support;
use jt_app::{
    ports::{UnitOfWork, connectors::SendReceipt},
    usecases::inbox::{conversations, people, replies},
};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{Credential, Provider};
use jt_inbox::*;
use jt_testkit::fakes::{ScriptedConnector, ScriptedRegistry};
use serde_json::json;
use std::sync::Arc;
use support::*;

async fn setup() -> (World, ConversationId, Arc<ScriptedConnector>) {
    setup_channel("whatsapp_cloud").await
}
async fn setup_channel(kind: &str) -> (World, ConversationId, Arc<ScriptedConnector>) {
    setup_channel_with(kind, true).await
}
/// [`setup_channel`] in a workspace with an approved strategy only when `approved`; without one
/// no SMS price is set up either (the SMS fixture prices its line in the strategy's budget).
async fn setup_channel_with(
    kind: &str,
    approved: bool,
) -> (World, ConversationId, Arc<ScriptedConnector>) {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    if approved {
        w.approve_strategy().await;
    }
    let connector = Arc::new(ScriptedConnector::new(match kind {
        "mailbox" => Provider::Mail,
        "sms_line" => Provider::Netgsm,
        _ => Provider::Meta,
    }));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(connector.clone()));
    let p = people::create(&w.deps,&w.owner_ctx,serde_json::from_value(json!({"display_name":"Ada","identities":[{"channel":if kind == "mailbox" { "email" } else { "phone" },"value":if kind == "mailbox" { "ada@example.com" } else { "05321234567" }}],"source":"form"})).unwrap()).await.unwrap().person;
    let now = w.owner_ctx.now;
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: kind.into(),
            name: "Support".into(),
            ..Default::default()
        },
        now,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(now);
    let cred = Credential::WhatsAppCloud {
        phone_number_id: "line".into(),
        token: "private-token".into(),
        waba_id: None,
        expires_at: None,
    };
    let cred = match kind {
        "mailbox" => Credential::Mailbox {
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            imap_host: "imap.example.com".into(),
            imap_port: 993,
            username: "support@example.com".into(),
            password: "private-mail".into(),
            from_address: "support@example.com".into(),
            tls: jt_connector::MailTls::Implicit,
            oauth: None,
        },
        "sms_line" => Credential::NetgsmSms {
            usercode: "user".into(),
            password: "private-sms".into(),
            msgheader: "Support".into(),
        },
        _ => cred,
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let id = ConversationId::new_v7();
    let c = Conversation {
        id,
        workspace_id: w.ws,
        person_id: p.id,
        capability_id: cap.id,
        kind_key: cap.kind_key.clone(),
        state: ConvState::Ours,
        executor: Executor::Agent,
        executor_generation: 0,
        last_inbound_at: Some(now),
        last_outbound_at: None,
        created_at: now,
        updated_at: now,
    };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.conversations().upsert_on_inbound(c).await.unwrap();
    r.commit().await.unwrap();
    if approved {
        jt_testkit::flows::price_sms(&w.deps, w.ws).await;
    }
    if kind == "mailbox" {
        // Every commercial email carries the footer's sender identity (spec D62).
        sender_identity(&w).await;
    }
    (w, id, connector)
}
fn input(key: Option<&str>) -> replies::ReplyInput {
    serde_json::from_value(json!({"text":"Hello","intent":"reply","request_key":key})).unwrap()
}
fn accepted() -> Result<SendReceipt, jt_connector::ConnectorError> {
    Ok(SendReceipt {
        provider_id: "provider-1".into(),
        cost_minor: None,
    })
}

#[tokio::test]
async fn successful_send_atomically_records_replied() {
    let (w, id, c) = setup().await;
    c.push_send_text(accepted());
    let out = replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.messages[0].status, MsgStatus::Sent);
    assert_eq!(
        s.inbox.messages[0].external_id.as_deref(),
        Some("provider-1")
    );
    assert_eq!(s.inbox.outbox[0].state, "sent");
    assert_eq!(s.inbox.events.len(), 1);
    assert_eq!(s.inbox.events[0].kind, JourneyEventKind::Replied);
    assert_eq!(s.inbox.events[0].source, EventSource::System);
    assert_eq!(s.inbox.journeys[0].status, JourneyStatus::Contacted);
    assert_eq!(s.inbox.conversations[0].state, ConvState::Theirs);
    assert_eq!(c.calls().len(), 1);
    match &c.calls()[0] {
        jt_testkit::fakes::ConnectorCall::SendText { public, .. } => {
            assert_eq!(public["kind_key"], "whatsapp_cloud")
        }
        _ => panic!("messaging sender expected"),
    }
}

#[tokio::test]
async fn a_failed_send_shows_the_provider_reason_and_the_ledger_keeps_only_its_kind() {
    let (w, id, c) = setup().await;
    c.push_send_text(Err(jt_connector::ConnectorError::permanent(
        "HTTP 400 OAuthException (#131030): Recipient phone number not in allowed list",
    )));
    let out = replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    assert_eq!(out.state, "failed");
    let reason = "permanent: meta: HTTP 400 OAuthException (#131030): Recipient phone number not in allowed list";
    assert_eq!(
        w.uow.snapshot().inbox.outbox[0].last_error.as_deref(),
        Some(reason)
    );
    let page = conversations::messages(
        &w.deps,
        &w.owner_ctx,
        id,
        conversations::MessagesInput {
            cursor: None,
            limit: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].message.status, MsgStatus::Failed);
    assert_eq!(page.items[0].failure_reason.as_deref(), Some(reason));
    let shown = serde_json::to_value(&page).unwrap();
    assert_eq!(shown["items"][0]["failure_reason"], reason);
    assert_eq!(shown["items"][0]["status"], "failed");
    // The append-only ledger keeps the stable kind, never the provider's prose.
    let results = w.entries("inbox.reply.result");
    assert_eq!(results.last().unwrap().payload["reason"], "permanent");
}

#[tokio::test]
async fn a_failure_reason_is_bounded_and_single_line() {
    let (w, id, c) = setup().await;
    c.push_send_text(Err(jt_connector::ConnectorError::transient(format!(
        "line one\nline two {}",
        "x".repeat(400)
    ))));
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    let stored = w.uow.snapshot().inbox.outbox[0].last_error.clone().unwrap();
    assert!(
        stored.starts_with("transient: meta: line one line two"),
        "{stored}"
    );
    assert_eq!(
        stored.chars().count(),
        jt_app::usecases::failure::MAX_FAILURE_CHARS
    );
    assert!(!stored.chars().any(char::is_control));
}

async fn queued(w: &World, id: ConversationId) -> uuid::Uuid {
    match replies::enqueue(&w.deps, &w.owner_ctx, id, input(Some("key")))
        .await
        .unwrap()
    {
        replies::Enqueued::New(id) => id,
        _ => panic!("new intent expected"),
    }
}
async fn lose(w: &World) {
    let id = w.uow.snapshot().inbox.journeys[0].id;
    jt_app::usecases::inbox::journeys::report(
        &w.deps,
        &w.owner_ctx,
        id,
        serde_json::from_value(
            json!({"kind":"lost","idempotency_key":"lost","payload":{"reason_key":"fiyat"}}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
}
#[tokio::test]
async fn executor_change_between_enqueue_and_send_refuses() {
    let (w, id, c) = setup().await;
    let agent = w.agent(&["inbox.work"]).await;
    let q = match replies::enqueue(&w.deps, &agent, id, input(None))
        .await
        .unwrap()
    {
        replies::Enqueued::New(id) => id,
        _ => panic!(),
    };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.conversations()
        .update_executor(
            id,
            Executor::Human {
                user_id: Some(w.owner),
            },
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    assert_eq!(
        replies::send_step(&w.deps, &agent, q).await.unwrap().state,
        "refused"
    );
    assert!(c.calls().is_empty());
    assert_eq!(
        w.uow.snapshot().inbox.messages[0].status,
        MsgStatus::Refused {
            reason: "executor_changed".into()
        }
    );
}
#[tokio::test]
async fn lost_between_enqueue_and_send_refuses() {
    let (w, id, c) = setup().await;
    let q = queued(&w, id).await;
    lose(&w).await;
    assert_eq!(
        replies::send_step(&w.deps, &w.owner_ctx, q)
            .await
            .unwrap()
            .state,
        "refused"
    );
    assert!(c.calls().is_empty());
    assert_eq!(
        w.uow.snapshot().inbox.outbox[0].last_error.as_deref(),
        Some("journey_lost")
    );
}
#[tokio::test]
async fn human_reply_ignores_holder() {
    let (w, id, c) = setup().await;
    for executor in [
        Executor::Agent,
        Executor::Human { user_id: None },
        Executor::Human {
            user_id: Some(w.owner),
        },
    ] {
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        r.conversations()
            .update_executor(id, executor)
            .await
            .unwrap();
        r.commit().await.unwrap();
        let before = w.uow.snapshot().inbox.conversations[0].clone();
        c.push_send_text(Ok(SendReceipt {
            provider_id: uuid::Uuid::new_v4().to_string(),
            cost_minor: None,
        }));
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap();
        let after = w.uow.snapshot().inbox.conversations[0].clone();
        assert_eq!(after.executor, before.executor);
        assert_eq!(after.executor_generation, before.executor_generation);
    }
}
#[tokio::test]
async fn reply_window_24h_timezone_boundary() {
    use time::{Duration, UtcOffset};
    let (w, id, c) = setup().await;
    c.push_send_text(accepted());
    let at_limit = at(
        &w.owner_ctx,
        (w.owner_ctx.now + Duration::hours(24)).to_offset(UtcOffset::from_hms(3, 0, 0).unwrap()),
    );
    assert_eq!(
        replies::reply(&w.deps, &at_limit, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
    let late = at(&at_limit, at_limit.now + Duration::nanoseconds(1));
    let e = replies::reply(&w.deps, &late, id, input(None))
        .await
        .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Forbidden);
    assert_eq!(e.details["reason"], "reply_window_closed");
    assert_eq!(c.calls().len(), 1);
}
#[tokio::test]
async fn result_replay_has_one_effect() {
    let (w, id, c) = setup().await;
    c.push_send_text(accepted());
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    let before = w.uow.snapshot();
    let q = before.inbox.outbox[0].id;
    replies::record_result(&w.deps, &w.owner_ctx, q, accepted())
        .await
        .unwrap();
    let after = w.uow.snapshot();
    assert_eq!(after.inbox.events, before.inbox.events);
    assert_eq!(after.inbox.conversations, before.inbox.conversations);
    assert_eq!(after.ledger.len(), before.ledger.len());
    assert_eq!(c.calls().len(), 1);
}
#[tokio::test]
async fn provider_io_holds_no_locks() {
    let (w, id, c) = setup().await;
    let uow = w.uow.clone();
    let ws = w.ws;
    c.push_send_text(accepted());
    c.push_send_hook(move || async move {
        assert_eq!(
            uow.snapshot().inbox.outbox[0].state,
            "sending",
            "claim committed before provider I/O"
        );
        let mut r = uow.tenant(ws).await.unwrap();
        r.people().lock_workspace().await.unwrap();
        r.conversations().lock(id).await.unwrap();
        r.conversations()
            .update_executor(id, Executor::Human { user_id: None })
            .await
            .unwrap();
        r.commit().await.unwrap();
    });
    assert_eq!(
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
    assert_eq!(
        w.uow.snapshot().inbox.conversations[0].executor,
        Executor::Human { user_id: None }
    );
}
#[tokio::test]
async fn sent_after_terminal_is_ledgered_without_transition() {
    let (w, id, c) = setup().await;
    let deps = w.deps.clone();
    let ctx = w.owner_ctx.clone();
    let jid = w.uow.snapshot().inbox.journeys[0].id;
    c.push_send_text(accepted());
    c.push_send_hook(move || async move {
        jt_app::usecases::inbox::journeys::report(
            &deps,
            &ctx,
            jid,
            serde_json::from_value(
                json!({"kind":"lost","idempotency_key":"race","payload":{"reason_key":"fiyat"}}),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    });
    assert_eq!(
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.journeys[0].status, JourneyStatus::Lost);
    assert_eq!(s.inbox.conversations[0].state, ConvState::Closed);
    assert_eq!(s.inbox.messages[0].status, MsgStatus::Sent);
    assert_eq!(w.entries("inbox.sent_after_terminal").len(), 1);
    assert_eq!(s.inbox.events.len(), 2);
}
#[tokio::test]
async fn reply_request_key_returns_stored_response() {
    let (w, id, c) = setup().await;
    c.push_send_text(accepted());
    let first = replies::reply(&w.deps, &w.owner_ctx, id, input(Some("request")))
        .await
        .unwrap();
    lose(&w).await;
    let repeat = replies::reply(&w.deps, &w.owner_ctx, id, input(Some("request")))
        .await
        .unwrap();
    assert_eq!(repeat, first);
    assert_eq!(c.calls().len(), 1);
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 1);
}
#[tokio::test]
async fn crash_after_provider_write_becomes_unknown_never_resends() {
    let (w, id, c) = setup().await;
    c.push_send_hook(|| async { panic!("crash after write") });
    let deps = w.deps.clone();
    let ctx = w.owner_ctx.clone();
    let crash =
        tokio::spawn(async move { replies::reply(&deps, &ctx, id, input(Some("crashed"))).await })
            .await;
    assert!(crash.unwrap_err().is_panic());
    assert_eq!(c.calls().len(), 1);
    assert_eq!(w.uow.snapshot().inbox.outbox[0].state, "sending");
    let later = w.owner_ctx.now + time::Duration::minutes(3);
    let report = jt_app::usecases::jobs::run_outbox_recover(&w.deps, later).await;
    assert_eq!(report.failed, 0);
    assert_eq!(report.changed, 1);
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.outbox[0].state, "unknown");
    assert_eq!(s.inbox.messages[0].status, MsgStatus::Unknown);
    assert!(s.inbox.events.is_empty());
    jt_app::usecases::jobs::run_outbox_recover(&w.deps, later + time::Duration::minutes(10)).await;
    let out = replies::reply(
        &w.deps,
        &at(&w.owner_ctx, later),
        id,
        input(Some("crashed")),
    )
    .await
    .unwrap();
    assert_eq!(out.state, "unknown");
    assert_eq!(c.calls().len(), 1);
}
#[tokio::test]
async fn abandoned_queue_recovers_once() {
    let (w, id, c) = setup().await;
    queued(&w, id).await;
    c.push_send_text(accepted());
    let now = w.owner_ctx.now + time::Duration::minutes(6);
    let first = jt_app::usecases::jobs::run_outbox_recover(&w.deps, now).await;
    assert_eq!(first.failed, 0);
    assert_eq!(first.changed, 1);
    let second = jt_app::usecases::jobs::run_outbox_recover(&w.deps, now).await;
    assert_eq!(second.touched, 0);
    assert_eq!(c.calls().len(), 1);
    assert_eq!(w.uow.snapshot().inbox.events.len(), 1);
}
#[tokio::test]
async fn sms_optional_cost() {
    let (mut w, id, _) = setup().await;
    let sms = Arc::new(ScriptedConnector::new(Provider::Netgsm));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(sms.clone()));
    // A distinct SMS conversation shares the phone identity but uses its own capability.
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: "sms_line".into(),
            name: "SMS".into(),
            ..Default::default()
        },
        w.owner_ctx.now,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(w.owner_ctx.now);
    let credential = Credential::NetgsmSms {
        usercode: "user".into(),
        password: "private".into(),
        msgheader: "ACME".into(),
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&credential).unwrap())
        .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut c = r.conversations().get(id).await.unwrap().unwrap();
    c.id = ConversationId::new_v7();
    c.capability_id = cap.id;
    c.kind_key = "sms_line".into();
    let id = c.id;
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.conversations().upsert_on_inbound(c).await.unwrap();
    r.commit().await.unwrap();
    jt_testkit::flows::price_sms(&w.deps, w.ws).await;
    sms.push_sms(accepted());
    assert_eq!(
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.messages[0].cost_minor, None);
    match &sms.calls()[0] {
        jt_testkit::fakes::ConnectorCall::SendSms {
            reference,
            to,
            filter,
            ..
        } => {
            assert_eq!(*filter, jt_app::ports::connectors::SmsConsentFilter::None);
            assert_eq!(
                reference.as_deref(),
                Some(s.inbox.outbox[0].id.to_string().as_str())
            );
            assert_eq!(to, "+905321234567");
        }
        _ => panic!(),
    }
}
#[tokio::test]
async fn unsnooze_and_outbound_clear_snooze() {
    let (w, id, c) = setup().await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.conversations()
        .update_state(
            id,
            ConvState::Snoozed {
                until: w.owner_ctx.now + time::Duration::days(1),
            },
            None,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    c.push_send_text(accepted());
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    assert_eq!(
        w.uow.snapshot().inbox.conversations[0].state,
        ConvState::Theirs
    );
}
#[tokio::test]
async fn uncertain_and_definite_failures_have_no_success_effect() {
    for unknown in [true, false] {
        let (w, id, c) = setup().await;
        c.push_send_text(Err(if unknown {
            jt_connector::ConnectorError::unknown("write uncertain")
        } else {
            jt_connector::ConnectorError::auth("denied")
        }));
        let out = replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap();
        assert_eq!(out.state, if unknown { "unknown" } else { "failed" });
        let s = w.uow.snapshot();
        assert!(s.inbox.events.is_empty());
        assert_eq!(s.inbox.conversations[0].state, ConvState::Ours);
    }
}

/// Archives the workspace's approved strategy.
async fn archive_strategy(w: &World) {
    let version = w
        .uow
        .tenant(w.ws)
        .await
        .unwrap()
        .strategy()
        .current_approved()
        .await
        .unwrap()
        .unwrap();
    jt_app::usecases::strategy::archive(
        &w.deps,
        &w.owner_ctx,
        jt_app::usecases::strategy::ArchiveInput {
            version_id: version.id,
            confirm: true,
        },
    )
    .await
    .unwrap();
}
async fn recover(w: &World) -> jt_app::usecases::jobs::JobReport {
    jt_app::usecases::jobs::run_outbox_recover(
        &w.deps,
        w.owner_ctx.now + time::Duration::minutes(6),
    )
    .await
}

/// Answering a customer never waits for a marketing strategy (owner decision of 2026-11-03).
#[tokio::test]
async fn a_reply_needs_no_strategy() {
    let (w, id, c) = setup_channel_with("whatsapp_cloud", false).await;
    c.push_send_text(accepted());
    let out = replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.outbox[0].state, "sent");
    // The send records the use case that queued it, whose gate a recovery honours again.
    assert_eq!(s.inbox.outbox[0].intent["use_case"], "inbox.reply");
    assert_eq!(c.calls().len(), 1);
}

#[tokio::test]
async fn recovery_sends_a_reply_after_the_strategy_is_archived() {
    let (w, id, c) = setup().await;
    queued(&w, id).await;
    archive_strategy(&w).await;
    c.push_send_text(accepted());
    let report = recover(&w).await;
    assert_eq!(report.failed, 0);
    assert_eq!(c.calls().len(), 1);
    assert_eq!(w.uow.snapshot().inbox.outbox[0].state, "sent");
}

/// A send queued by a gated use case (`inbox.send`, outreach) meets the strategy again when it is
/// recovered, and so does one queued before sends recorded their use case: then every send was
/// queued behind the gate.
#[tokio::test]
async fn recovery_rechecks_the_strategy_of_a_send_queued_by_a_gated_use_case() {
    for use_case in [Some("inbox.send"), None] {
        let (w, id, c) = setup().await;
        let queued = queued(&w, id).await;
        // No use case queues a reply-intent send that `inbox.send` recorded, nor one recording
        // nothing: write the queued row's intent directly.
        w.uow.edit(|s| {
            let row = s.inbox.outbox.iter_mut().find(|r| r.id == queued).unwrap();
            match use_case {
                Some(use_case) => row.intent["use_case"] = json!(use_case),
                None => {
                    row.intent.as_object_mut().unwrap().remove("use_case");
                }
            }
        });
        archive_strategy(&w).await;
        c.push_send_text(accepted());
        let report = recover(&w).await;
        assert_eq!(report.failed, 0, "{use_case:?}");
        assert!(c.calls().is_empty(), "{use_case:?}");
        let s = w.uow.snapshot();
        assert_eq!(s.inbox.outbox[0].state, "refused", "{use_case:?}");
        assert_eq!(
            s.inbox.outbox[0].last_error.as_deref(),
            Some("strategy_required"),
            "{use_case:?}"
        );
    }
}

/// A metered send (an SMS line here) reserves its spend in the approved strategy's budget frame,
/// so without a strategy it is refused before anything is queued, rather than left queued until
/// a strategy is approved and then sent late.
#[tokio::test]
async fn a_metered_reply_without_a_strategy_is_refused_before_it_is_queued() {
    let (w, id, c) = setup_channel_with("sms_line", false).await;
    c.push_send_text(accepted());
    let e = replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "strategy_required", "{e:?}");
    assert!(c.calls().is_empty());
    let s = w.uow.snapshot();
    assert!(s.inbox.outbox.is_empty());
    assert!(s.inbox.messages.is_empty());
}

/// An email conversation in a workspace with no strategy, its customer consenting to commercial
/// mail, and its last inbound message `ago` before now in conversation `state`.
async fn mail_conversation(
    ago: time::Duration,
    state: ConvState,
) -> (World, ConversationId, Arc<ScriptedConnector>) {
    let (w, id, c) = setup_channel_with("mailbox", false).await;
    let person = w.uow.snapshot().inbox.people[0].id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.consents()
        .insert(Consent {
            id: ConsentId::new_v7(),
            person_id: person,
            channel: Channel::Email,
            kind: ConsentKind::Explicit,
            source: ConsentSource::Customer,
            at: w.owner_ctx.now - time::Duration::days(60),
            sync_state: SyncState::Pending,
            attempts: 0,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let at = w.owner_ctx.now - ago;
    w.uow.edit(|s| {
        let c = s
            .inbox
            .conversations
            .iter_mut()
            .find(|c| c.id == id)
            .unwrap();
        c.last_inbound_at = Some(at);
        c.state = state;
    });
    (w, id, c)
}
fn commercial() -> replies::ReplyInput {
    serde_json::from_value(json!({"text":"An offer","intent":"commercial"})).unwrap()
}

/// A commercial message is outreach unless the customer is still talking: without a strategy it
/// is refused once the customer's last message is older than the answering window, or the
/// conversation is closed, whatever the channel (email has no provider window of its own).
#[tokio::test]
async fn a_commercial_reply_without_a_strategy_needs_a_customer_still_talking() {
    let quiet = replies::ANSWERING_WINDOW + time::Duration::days(1);
    for (ago, state) in [
        (quiet, ConvState::Ours),
        (time::Duration::hours(2), ConvState::Closed),
    ] {
        let (w, id, c) = mail_conversation(ago, state.clone()).await;
        c.push_mail(accepted());
        let e = replies::reply(&w.deps, &w.owner_ctx, id, commercial())
            .await
            .unwrap_err();
        assert_eq!(e.details["reason"], "strategy_required", "{state:?}: {e:?}");
        assert!(c.calls().is_empty(), "{state:?}");
        assert!(w.uow.snapshot().inbox.outbox.is_empty(), "{state:?}");
    }
    // Inside the window, on an open conversation, it answers the customer: no strategy needed,
    // well past the 24 hours a reply-intent message is held to.
    let (w, id, c) = mail_conversation(time::Duration::days(3), ConvState::Theirs).await;
    c.push_mail(accepted());
    let out = replies::reply(&w.deps, &w.owner_ctx, id, commercial())
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    assert_eq!(c.calls().len(), 1);
}

#[tokio::test]
async fn late_acceptance_preserves_newer_conversation_activity() {
    for activity in ["inbound", "close", "snooze", "none"] {
        let (w, id, c) = setup().await;
        c.push_send_text(Err(jt_connector::ConnectorError::unknown(
            "timeout after write",
        )));
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap();
        let mut expected = ConvState::Theirs;
        let later = w.owner_ctx.now + time::Duration::minutes(10);
        if activity != "none" {
            let mut r = w.uow.tenant(w.ws).await.unwrap();
            r.people().set_write_time(later).await.unwrap();
            if activity == "inbound" {
                let mut c = r.conversations().get(id).await.unwrap().unwrap();
                c.last_inbound_at = Some(later);
                r.conversations().upsert_on_inbound(c).await.unwrap();
                expected = ConvState::Ours;
            } else {
                expected = if activity == "close" {
                    ConvState::Closed
                } else {
                    ConvState::Snoozed {
                        until: later + time::Duration::hours(2),
                    }
                };
                r.conversations()
                    .update_state(id, expected.clone(), None)
                    .await
                    .unwrap();
            }
            r.commit().await.unwrap();
        }
        let q = w.uow.snapshot().inbox.outbox[0].id;
        let out = replies::record_result(
            &w.deps,
            &at(&w.owner_ctx, later + time::Duration::minutes(1)),
            q,
            accepted(),
        )
        .await
        .unwrap();
        assert_eq!(out.state, "sent");
        let s = w.uow.snapshot();
        assert_eq!(s.inbox.conversations[0].state, expected, "{activity}");
        assert_eq!(
            s.inbox.conversations[0].last_outbound_at,
            Some(w.owner_ctx.now)
        );
        assert_eq!(s.inbox.events.len(), 1);
    }
}

#[tokio::test]
async fn overlapping_successful_replies_end_theirs() {
    let (w, id, c) = setup().await;
    let a_started = Arc::new(tokio::sync::Notify::new());
    let b_started = Arc::new(tokio::sync::Notify::new());
    let a_recorded = Arc::new(tokio::sync::Notify::new());
    let (a, b) = (a_started.clone(), b_started.clone());
    c.push_send_hook(move || async move {
        a.notify_one();
        b.notified().await;
    });
    let (b, a) = (b_started.clone(), a_recorded.clone());
    c.push_send_hook(move || async move {
        b.notify_one();
        a.notified().await;
    });
    for provider_id in ["one", "two"] {
        c.push_send_text(Ok(SendReceipt {
            provider_id: provider_id.into(),
            cost_minor: None,
        }));
    }
    let (deps, ctx) = (w.deps.clone(), w.owner_ctx.clone());
    let a =
        tokio::spawn(async move { replies::reply(&deps, &ctx, id, input(None)).await.unwrap() });
    a_started.notified().await;
    let (deps, ctx) = (w.deps.clone(), w.owner_ctx.clone());
    let b =
        tokio::spawn(async move { replies::reply(&deps, &ctx, id, input(None)).await.unwrap() });
    assert_eq!(a.await.unwrap().state, "sent");
    a_recorded.notify_one();
    assert_eq!(b.await.unwrap().state, "sent");
    let s = w.uow.snapshot();
    assert!(s.inbox.outbox.iter().all(|o| o.state == "sent"));
    assert_eq!(s.inbox.conversations[0].state, ConvState::Theirs);
}

#[tokio::test]
async fn late_acceptance_preserves_three_newer_failed_calls() {
    let (w, id, c) = setup().await;
    c.push_send_text(Err(jt_connector::ConnectorError::unknown("after write")));
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    let s = w.uow.snapshot();
    let q = s.inbox.outbox[0].id;
    let j = s.inbox.journeys[0].id;
    let later = at(&w.owner_ctx, w.owner_ctx.now + time::Duration::minutes(10));
    for n in 0..3 {
        jt_app::usecases::inbox::journeys::report(&w.deps,&later,j,serde_json::from_value(json!({"kind":"call_made","idempotency_key":format!("failed-{n}"),"payload":{"connected":false}})).unwrap()).await.unwrap();
    }
    replies::record_result(&w.deps, &later, q, accepted())
        .await
        .unwrap();
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.journeys[0].unreachable_attempts, 3);
    assert_eq!(s.inbox.journeys[0].status, JourneyStatus::Unreachable);
    assert_eq!(s.inbox.messages[0].status, MsgStatus::Sent);
    let event = s
        .inbox
        .events
        .iter()
        .find(|e| e.kind == JourneyEventKind::Replied)
        .unwrap();
    assert_eq!(event.at, w.owner_ctx.now);
}

async fn add_second_phone(w: &World, id: ConversationId) -> IdentityId {
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let p = r.conversations().get(id).await.unwrap().unwrap().person_id;
    let identity = Identity {
        id: IdentityId::new_v7(),
        workspace_id: w.ws,
        person_id: p,
        channel: IdentityChannel::Phone,
        value_normalized: "+905551234567".into(),
        value_display: "second".into(),
        active: true,
        first_seen_at: w.owner_ctx.now + time::Duration::seconds(1),
    };
    r.identities().insert(identity.clone()).await.unwrap();
    r.commit().await.unwrap();
    identity.id
}
#[tokio::test]
async fn ambiguous_legacy_recipient_is_validation() {
    let (w, id, c) = setup().await;
    add_second_phone(&w, id).await;
    c.push_send_text(accepted());
    let e = replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Validation);
    assert_eq!(e.details["reason"], "ambiguous_reply_recipient");
    assert!(c.calls().is_empty());
}
#[tokio::test]
async fn reply_reaches_last_inbound_sender_with_two_phone_identities() {
    let (w, id, c) = setup().await;
    let sender = add_second_phone(&w, id).await;
    let m = Message {
        id: MessageId::new_v7(),
        workspace_id: w.ws,
        conversation_id: id,
        direction: Direction::Inbound,
        author: Author::Customer,
        body: "second number".into(),
        external_id: Some("inbound-second".into()),
        status: MsgStatus::Received,
        cost_minor: None,
        at: w.owner_ctx.now,
    };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.messages().insert_if_new(m.clone()).await.unwrap();
    r.messages()
        .record_inbound_sender(m.id, sender)
        .await
        .unwrap();
    r.commit().await.unwrap();
    c.push_send_text(accepted());
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    match &c.calls()[0] {
        jt_testkit::fakes::ConnectorCall::SendText { recipient_id, .. } => {
            assert_eq!(recipient_id, "+905551234567")
        }
        _ => panic!(),
    }
}

#[tokio::test]
async fn note_during_send_does_not_suppress_reply_transition() {
    let (w, id, connector) = setup().await;
    let (deps, ctx) = (w.deps.clone(), w.owner_ctx.clone());
    let jid = w.uow.snapshot().inbox.journeys[0].id;
    connector.push_send_text(accepted());
    connector.push_send_hook(move || async move {
        jt_app::usecases::inbox::tasks::add_note(
            &deps,
            &ctx,
            jid,
            jt_app::usecases::inbox::tasks::NoteInput {
                text: "Internal note".into(),
            },
        )
        .await
        .unwrap();
    });
    assert_eq!(
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
    assert_eq!(
        w.uow.snapshot().inbox.journeys[0].status,
        JourneyStatus::Contacted
    );
}

#[tokio::test]
async fn immediate_reply_tolerates_validated_provider_clock_skew() {
    let (w, id, connector) = setup().await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut conv = r.conversations().get(id).await.unwrap().unwrap();
    conv.last_inbound_at = Some(w.owner_ctx.now + time::Duration::minutes(5));
    r.conversations().upsert_on_inbound(conv).await.unwrap();
    r.commit().await.unwrap();
    connector.push_send_text(accepted());
    assert_eq!(
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
}

#[tokio::test]
async fn merged_open_journey_wins_over_newer_lost_for_reply_context_and_pending() {
    use jt_app::usecases::inbox::{context, journeys, merge};
    let (w, id, connector) = setup().await;
    let original = w.uow.snapshot().inbox.journeys[0].clone();
    let later = at(&w.owner_ctx, w.owner_ctx.now + time::Duration::seconds(1));
    let other = people::create(&w.deps, &later, serde_json::from_value(json!({
        "display_name":"Other", "identities":[{"channel":"phone","value":"05321234568"}], "source":"form"
    })).unwrap()).await.unwrap();
    let lost = w
        .uow
        .snapshot()
        .inbox
        .journeys
        .iter()
        .find(|j| j.person_id == other.person.id)
        .unwrap()
        .id;
    journeys::report(
        &w.deps,
        &later,
        lost,
        serde_json::from_value(json!({
            "kind":"lost", "idempotency_key":"other-lost", "payload":{"reason_key":"fiyat"}
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    people::add_identity(
        &w.deps,
        &later,
        original.person_id,
        serde_json::from_value(json!({
            "channel":"phone", "value":"05321234568"
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let row = merge::list(&w.deps, &later).await.unwrap().remove(0).row;
    merge::apply(
        &w.deps,
        &later,
        row.id,
        merge::ApplyInput {
            keep: original.person_id,
        },
    )
    .await
    .unwrap();
    let ctx = context::context(&w.deps, &later, id).await.unwrap();
    assert_eq!(ctx.journey.unwrap().id, original.id);
    assert!(!ctx.prohibitions.iter().any(|p| p == "lost"));
    let agent = w.agent(&["inbox.work"]).await;
    let pending = context::pending(&w.deps, &agent).await.unwrap();
    assert_eq!(
        pending.ours.iter().map(|c| c.id).collect::<Vec<_>>(),
        vec![id]
    );
    assert!(pending.reopen_questions.is_empty());
    // Bind the original inbound sender now that the merged person has two numbers.
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let sender = r
        .identities()
        .list(original.person_id)
        .await
        .unwrap()
        .into_iter()
        .find(|i| i.value_normalized == "+905321234567")
        .unwrap();
    let message = Message {
        id: MessageId::new_v7(),
        workspace_id: w.ws,
        conversation_id: id,
        direction: Direction::Inbound,
        author: Author::Customer,
        body: "Hi".into(),
        external_id: Some("before-merge".into()),
        status: MsgStatus::Received,
        cost_minor: None,
        at: w.owner_ctx.now,
    };
    r.messages().insert_if_new(message.clone()).await.unwrap();
    r.messages()
        .record_inbound_sender(message.id, sender.id)
        .await
        .unwrap();
    r.commit().await.unwrap();
    connector.push_send_text(accepted());
    assert_eq!(
        replies::reply(&w.deps, &later, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
    let s = w.uow.snapshot();
    assert_eq!(
        s.inbox
            .journeys
            .iter()
            .find(|j| j.id == original.id)
            .unwrap()
            .status,
        JourneyStatus::Contacted
    );
    assert_eq!(
        s.inbox
            .journeys
            .iter()
            .find(|j| j.id == lost)
            .unwrap()
            .status,
        JourneyStatus::Lost
    );
}

#[tokio::test]
async fn inbound_during_provider_io_still_contacts_new_journey() {
    let (w, id, connector) = setup().await;
    let (deps, ctx) = (w.deps.clone(), w.owner_ctx.clone());
    let cap = w.uow.snapshot().inbox.conversations[0].capability_id;
    connector.push_send_text(accepted());
    connector.push_send_hook(move || async move {
        let received_at = ctx.now + time::Duration::seconds(1);
        let mut r = deps.uow.tenant(ctx.workspace_id).await.unwrap();
        r.inbound_events().insert_if_new(jt_connector::InboundEvent {
            id: jt_connector::InboundEventId::new_v7(), workspace_id: ctx.workspace_id,
            capability_id: Some(cap), provider: Provider::Meta, external_id: "during-send".into(),
            kind: jt_connector::EventKind::Message,
            payload: json!({"message":{"id":"during-send", "from":"905321234567", "type":"text", "text":{"body":"Another question"}}}),
            received_at, processed_at: None,
        }, None).await.unwrap();
        r.commit().await.unwrap();
        let report = jt_app::usecases::inbox::consumer::consume_workspace(&deps, ctx.workspace_id, received_at).await;
        assert_eq!(report.failed, 0);
        assert_eq!(report.changed, 1);
    });
    assert_eq!(
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .unwrap()
            .state,
        "sent"
    );
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.journeys[0].status, JourneyStatus::Contacted);
    assert_eq!(s.inbox.conversations[0].state, ConvState::Ours);
    assert_eq!(
        s.inbox
            .events
            .iter()
            .filter(|e| e.kind == JourneyEventKind::Replied)
            .count(),
        1
    );
}

#[tokio::test]
async fn takeover_then_merge_into_older_agent_never_revives_queued_reply() {
    use jt_app::usecases::inbox::merge;
    let (w, source_id, connector) = setup().await;
    let agent = w.agent(&["inbox.work"]).await;
    let queued = match replies::enqueue(&w.deps, &agent, source_id, input(Some("merge-fence")))
        .await
        .unwrap()
    {
        replies::Enqueued::New(id) => id,
        _ => panic!("new reply expected"),
    };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let source = r.conversations().get(source_id).await.unwrap().unwrap();
    let mut keeper = r.people().get(source.person_id).await.unwrap().unwrap();
    keeper.id = PersonId::new_v7();
    r.people().insert(keeper.clone()).await.unwrap();
    let mut older = source.clone();
    older.id = ConversationId::new_v7();
    older.person_id = keeper.id;
    older.created_at -= time::Duration::minutes(1);
    r.people().set_write_time(older.created_at).await.unwrap();
    r.conversations()
        .upsert_on_inbound(older.clone())
        .await
        .unwrap();
    r.people().set_write_time(w.owner_ctx.now).await.unwrap();
    r.conversations()
        .update_executor(
            source_id,
            Executor::Human {
                user_id: Some(w.owner),
            },
        )
        .await
        .unwrap();
    let row = jt_app::ports::inbox::MergeRow {
        id: MergeId::new_v7(),
        workspace_id: w.ws,
        source_id: source.person_id,
        target_id: keeper.id,
        decision: MergeDecision::Suggest(vec![MergeConflict::DisplayName]),
        conflicts: vec![MergeConflict::DisplayName],
        status: "suggested".into(),
        moved_snapshot: json!({}),
        at: w.owner_ctx.now,
        applied_by: None,
        undone_at: None,
    };
    r.merges().insert(row.clone()).await.unwrap();
    r.commit().await.unwrap();
    merge::apply(
        &w.deps,
        &w.owner_ctx,
        row.id,
        merge::ApplyInput { keep: keeper.id },
    )
    .await
    .unwrap();
    connector.push_send_text(accepted());
    assert_eq!(
        replies::send_step(&w.deps, &agent, queued)
            .await
            .unwrap()
            .state,
        "refused"
    );
    let report = jt_app::usecases::jobs::run_outbox_recover(
        &w.deps,
        w.owner_ctx.now + time::Duration::minutes(6),
    )
    .await;
    assert_eq!(report.failed, 0);
    assert_eq!(report.touched, 0);
    assert!(connector.calls().is_empty());
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.conversations.len(), 1);
    assert_eq!(s.inbox.conversations[0].id, older.id);
    assert_eq!(s.inbox.conversations[0].executor, Executor::Agent);
    assert_eq!(s.inbox.conversations[0].executor_generation, 0);
    assert_eq!(s.inbox.outbox[0].expected_generation, 0);
    assert_eq!(
        s.inbox.outbox[0].last_error.as_deref(),
        Some("conversation_merged")
    );
    assert_eq!(w.entries("inbox.reply.result").len(), 1);
    merge::undo(
        &w.deps,
        &w.owner_ctx,
        row.id,
        merge::UndoInput { confirm: true },
    )
    .await
    .unwrap();
    let replay = replies::reply(&w.deps, &agent, source_id, input(Some("merge-fence")))
        .await
        .unwrap();
    assert_eq!(replay.state, "refused");
    assert!(connector.calls().is_empty());
}

#[tokio::test]
async fn late_receipt_after_closure_and_reopen_preserves_newer_attempts() {
    use jt_app::usecases::inbox::journeys;
    let (w, id, connector) = setup().await;
    let jid = w.uow.snapshot().inbox.journeys[0].id;
    journeys::report(
        &w.deps,
        &w.owner_ctx,
        jid,
        serde_json::from_value(json!({
            "kind":"call_made", "idempotency_key":"contact", "payload":{"connected":true}
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    connector.push_send_text(Err(jt_connector::ConnectorError::unknown("after write")));
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    let q = w.uow.snapshot().inbox.outbox[0].id;
    let later = at(&w.owner_ctx, w.owner_ctx.now + time::Duration::minutes(1));
    for (kind, key, payload) in [
        ("lost", "close", json!({"reason_key":"fiyat"})),
        ("reopened", "reopen", json!({})),
        ("call_made", "failed-1", json!({"connected":false})),
        ("call_made", "failed-2", json!({"connected":false})),
        ("call_made", "failed-3", json!({"connected":false})),
    ] {
        journeys::report(
            &w.deps,
            &later,
            jid,
            serde_json::from_value(json!({
                "kind":kind, "idempotency_key":key, "payload":payload
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    }
    let before = w.uow.snapshot().inbox.journeys[0].clone();
    assert_eq!(
        replies::record_result(&w.deps, &later, q, accepted())
            .await
            .unwrap()
            .state,
        "sent"
    );
    let after = w.uow.snapshot().inbox.journeys[0].clone();
    assert_eq!(after, before);
    assert_eq!(after.status, JourneyStatus::Unreachable);
    assert_eq!(after.unreachable_attempts, 3);
}

#[tokio::test]
async fn mail_reply_without_subject_answers_the_original_subject() {
    use jt_connector::{EventKind, InboundEvent, InboundEventId};
    let (w, id, c) = setup_channel("mailbox").await;
    let capability = w.uow.snapshot().inbox.conversations[0].capability_id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.messages()
        .insert_if_new(Message {
            id: MessageId::new_v7(),
            workspace_id: w.ws,
            conversation_id: id,
            direction: Direction::Inbound,
            author: Author::Customer,
            body: "Help please".into(),
            external_id: Some("<original@example.com>".into()),
            status: MsgStatus::Received,
            cost_minor: None,
            at: w.owner_ctx.now,
        })
        .await
        .unwrap();
    r.inbound_events()
        .insert_if_new(
            InboundEvent {
                id: InboundEventId::new_v7(),
                workspace_id: w.ws,
                capability_id: Some(capability),
                provider: Provider::Mail,
                external_id: "imap:account:INBOX:1:7".into(),
                kind: EventKind::Message,
                payload: json!({"from":"ada@example.com", "subject":"Help\r\n needed", "text":"Help please", "message_id":"<original@example.com>"}),
                received_at: w.owner_ctx.now,
                processed_at: None,
            },
            None,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    c.push_mail(accepted());
    replies::reply(&w.deps, &w.owner_ctx, id, input(Some("mail-subject")))
        .await
        .unwrap();
    match &c.calls()[0] {
        jt_testkit::fakes::ConnectorCall::SendMail { message, .. } => {
            assert_eq!(message.subject, "Re: Help needed");
            assert_eq!(
                message.in_reply_to.as_deref(),
                Some("<original@example.com>")
            );
            assert_eq!(
                message.references,
                vec!["<original@example.com>".to_owned()]
            );
        }
        other => panic!("mail expected: {other:?}"),
    }
}

#[tokio::test]
async fn sent_evidence_applies_success_effect_once() {
    use jt_connector::{ConnectorError, EventKind, InboundEvent, InboundEventId};
    let (w, id, c) = setup_channel("mailbox").await;
    c.push_mail(Err(ConnectorError::unknown("answer lost")));
    let args = || {
        serde_json::from_value(json!({"text":"Email reply", "intent":"reply", "request_key":"mail-key", "subject":"Re: Help", "in_reply_to":"<original@example.com>", "references":["<original@example.com>"]})).unwrap()
    };
    let out = replies::reply(&w.deps, &w.owner_ctx, id, args())
        .await
        .unwrap();
    assert_eq!(out.state, "unknown");
    let s = w.uow.snapshot();
    let row = &s.inbox.outbox[0];
    let mid = row.intent["mail"]["message_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(mid, format!("<{}@panel.test>", row.id));
    match &c.calls()[0] {
        jt_testkit::fakes::ConnectorCall::SendMail {
            workspace_id,
            message,
            ..
        } => {
            assert_eq!(*workspace_id, w.ws);
            assert_eq!(message.message_id, mid);
            assert_eq!(message.to, "ada@example.com");
            assert_eq!(message.subject, "Re: Help");
            assert_eq!(
                message.in_reply_to.as_deref(),
                Some("<original@example.com>")
            );
        }
        other => panic!("mail expected: {other:?}"),
    }
    lose(&w).await;
    for n in 0..2 {
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        r.inbound_events()
            .insert_if_new(
                InboundEvent {
                    id: InboundEventId::new_v7(),
                    workspace_id: w.ws,
                    capability_id: Some(row.capability_id),
                    provider: Provider::Mail,
                    external_id: format!("imap:account:Sent:1:{n}"),
                    kind: EventKind::Status,
                    payload: json!({"status":"sent", "message_id":mid}),
                    received_at: w.owner_ctx.now,
                    processed_at: None,
                },
                None,
            )
            .await
            .unwrap();
        r.commit().await.unwrap();
        let report = jt_app::usecases::jobs::run_inbox_consume(&w.deps, w.owner_ctx.now).await;
        assert_eq!(report.failed, 0);
    }
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.outbox[0].state, "sent");
    assert_eq!(s.inbox.journeys[0].status, JourneyStatus::Lost);
    assert_eq!(
        s.inbox
            .events
            .iter()
            .filter(|e| e.kind == JourneyEventKind::Replied)
            .count(),
        1
    );
    assert_eq!(w.entries("inbox.sent_after_terminal").len(), 1);
    assert_eq!(
        replies::reply(&w.deps, &w.owner_ctx, id, args())
            .await
            .unwrap()
            .state,
        "sent"
    );
    assert_eq!(c.calls().len(), 1);
}

#[tokio::test]
async fn unknown_sms_without_job_id_stays_unknown() {
    let (w, id, c) = setup_channel("sms_line").await;
    c.push_sms(Err(jt_connector::ConnectorError::unknown("answer lost")));
    let out = replies::reply(&w.deps, &w.owner_ctx, id, input(Some("sms-key")))
        .await
        .unwrap();
    assert_eq!(out.state, "unknown");
    for minutes in [3, 6, 60] {
        jt_app::usecases::jobs::run_outbox_recover(
            &w.deps,
            w.owner_ctx.now + time::Duration::minutes(minutes),
        )
        .await;
        jt_app::usecases::jobs::run_netgsm_dlr_poll(
            &w.deps,
            w.owner_ctx.now + time::Duration::minutes(minutes),
        )
        .await;
    }
    assert_eq!(w.uow.snapshot().inbox.outbox[0].state, "unknown");
    assert!(w.uow.snapshot().inbox.messages[0].external_id.is_none());
    assert_eq!(
        c.calls()
            .iter()
            .filter(|c| matches!(c, jt_testkit::fakes::ConnectorCall::SendSms { .. }))
            .count(),
        1
    );
    assert!(
        !c.calls()
            .iter()
            .any(|c| matches!(c, jt_testkit::fakes::ConnectorCall::Report { .. }))
    );
}

#[tokio::test]
async fn email_rebound_account_refuses_persisted_send() {
    let (w, id, c) = setup_channel("mailbox").await;
    let q = queued(&w, id).await;
    let cap_id = w.uow.snapshot().inbox.outbox[0].capability_id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut cap = r.capabilities().find(cap_id).await.unwrap().unwrap();
    cap.external_id = Some("other-account".into());
    r.capabilities().update(cap).await.unwrap();
    r.commit().await.unwrap();
    assert_eq!(
        replies::send_step(&w.deps, &w.owner_ctx, q)
            .await
            .unwrap_err()
            .details["reason"],
        "mailbox_binding_changed"
    );
    assert!(c.calls().is_empty());
    assert_eq!(w.uow.snapshot().inbox.outbox[0].state, "refused");
}

#[tokio::test]
async fn sms_outbox_reserves_each_billable_segment_before_send() {
    for (text, amount) in [
        ("a".repeat(160), 3),
        ("a".repeat(161), 6),
        ("ş".repeat(70), 3),
        ("ğ".repeat(71), 6),
    ] {
        let (w, id, c) = setup_channel("sms_line").await;
        c.push_sms(accepted());
        let mut body = input(None);
        body.text = text;
        assert_eq!(
            replies::reply(&w.deps, &w.owner_ctx, id, body)
                .await
                .unwrap()
                .state,
            "sent"
        );
        let s = w.uow.snapshot();
        assert_eq!(s.studio.reservations.len(), 1);
        assert_eq!(s.studio.reservations[0].0.request.amount_minor, amount);
        assert_eq!(
            s.studio.reservations[0].1,
            Some(jt_studio::SpendOutcome::Unknown)
        );
        assert_eq!(c.calls().len(), 1);
    }
}
#[tokio::test]
async fn unpriced_sms_outbox_refuses_before_sending() {
    let (w, id, c) = setup_channel("sms_line").await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let conversation = r.conversations().get(id).await.unwrap().unwrap();
    let cap = r
        .capabilities()
        .find(conversation.capability_id)
        .await
        .unwrap()
        .unwrap();
    let mut item = r
        .budget()
        .find_item(cap.budget_item_ids[0])
        .await
        .unwrap()
        .unwrap();
    item.unit_cost_minor = None;
    r.budget().update_item(item).await.unwrap();
    r.commit().await.unwrap();
    assert!(
        replies::reply(&w.deps, &w.owner_ctx, id, input(None))
            .await
            .is_err()
    );
    assert!(c.calls().is_empty());
    assert!(w.uow.snapshot().studio.reservations.is_empty());
    assert!(
        w.uow
            .snapshot()
            .inbox
            .outbox
            .iter()
            .all(|o| o.state != "sending")
    );
}

// ---- The business-recipient basis (spec 2026-10-30-leads-pool-outreach-design.md §3.12, D17) ----

/// A provider's acceptance under its own id (a stored message's external id is unique).
fn receipt(id: &str) -> Result<SendReceipt, jt_connector::ConnectorError> {
    Ok(SendReceipt {
        provider_id: id.into(),
        cost_minor: None,
    })
}

fn commercial_keyed(key: &str) -> replies::ReplyInput {
    serde_json::from_value(
        json!({"text":"Teklifimiz ektedir","intent":"commercial","request_key":key}),
    )
    .unwrap()
}

/// The setup's only person is now a business (`set_kind`'s effect).
async fn recipient_kind(w: &World, kind: RecipientKind) {
    let person = w.uow.snapshot().inbox.people[0].id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.people()
        .set_recipient_kind(person, kind, w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    if kind == RecipientKind::Business {
        crate::support::in_turkey(w, person).await;
    }
}

/// The owner turned the business-recipient basis on for `channels`, the counsel's confirmation
/// recorded (`confirmed`).
async fn b2b_basis(w: &World, channels: &[&str], confirmed: bool) {
    let at = w
        .owner_ctx
        .now
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.workspace_policy()
        .patch_leads(
            json!({"outreach": {"b2b_basis": channels, "legal_ack": {
                "counsel_confirmed": confirmed, "note": "Avukat görüşü", "by": w.owner, "at": at
            }}}),
            w.owner_ctx.now,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
}

/// The platform switch `JEETA_OUTREACH_ENABLED`.
fn platform(w: &mut World, on: bool) {
    w.deps.apps = Arc::new(jt_testkit::fakes::FakeAppConfig {
        outreach_enabled: on,
        ..jt_testkit::fakes::FakeAppConfig::default()
    });
}

#[tokio::test]
async fn business_basis_open_by_default_for_a_known_country_unless_narrowed_or_switched_off() {
    let (mut w, id, c) = setup_channel("mailbox").await;
    platform(&mut w, true);
    // A business whose country nothing tells (owner, 2026-12-19): no basis, consent only.
    let person = w.uow.snapshot().inbox.people[0].id;
    {
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        r.people()
            .set_recipient_kind(person, RecipientKind::Business, w.owner_ctx.now)
            .await
            .unwrap();
        r.commit().await.unwrap();
    }
    let e = replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed("b2b-unknown"))
        .await
        .unwrap_err();
    assert_eq!(e.message, "IZIN_YOK");
    // Its Turkish phone number tells the country: Turkey's rule covers it.
    recipient_kind(&w, RecipientKind::Business).await;
    let refused = |w: &World, key: &'static str| {
        let deps = w.deps.clone();
        let ctx = w.owner_ctx.clone();
        async move {
            replies::reply(&deps, &ctx, id, commercial_keyed(key))
                .await
                .unwrap_err()
                .message
        }
    };
    // The policy's default (owner, 2026-12-15): open, with no counsel's confirmation.
    c.push_mail(accepted());
    let out = replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed("b2b-0"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    // Stored without the counsel's confirmation, it still counts.
    b2b_basis(&w, &["email"], false).await;
    c.push_mail(Ok(SendReceipt {
        provider_id: "provider-2".into(),
        cost_minor: None,
    }));
    let out = replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed("b2b-1"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    // Narrowed to no channel, it counts for nothing.
    b2b_basis(&w, &[], false).await;
    assert_eq!(refused(&w, "b2b-2").await, "IZIN_YOK");
    // A server configured without outreach (a test double) refuses it too (D53).
    b2b_basis(&w, &["email"], true).await;
    platform(&mut w, false);
    assert_eq!(refused(&w, "b2b-3").await, "IZIN_YOK");
    assert_eq!(c.calls().len(), 2, "no email left after the two that went");
    assert_eq!(w.ledger("inbox.send.refused").len(), 3);
}

#[tokio::test]
async fn business_basis_covers_the_channels_the_owner_opened() {
    let (mut w, id, c) = setup_channel("mailbox").await;
    recipient_kind(&w, RecipientKind::Business).await;
    platform(&mut w, true);
    b2b_basis(&w, &["email", "sms"], true).await;
    c.push_mail(accepted());
    let out = replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed("b2b-mail"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    assert_eq!(c.calls().len(), 1);
    // An individual (or an unknown) recipient still needs consent.
    for kind in [RecipientKind::Individual, RecipientKind::Unknown] {
        recipient_kind(&w, kind).await;
        let e = replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed(kind.key()))
            .await
            .unwrap_err();
        assert_eq!(e.message, "IZIN_YOK", "{kind:?}");
    }
    // The owner opened SMS too (owner decision 2026-11-10: every messaging channel may be
    // opened): it goes out, under İYS's merchant filter rather than the individual one.
    let (mut w, id, c) = setup_channel("sms_line").await;
    recipient_kind(&w, RecipientKind::Business).await;
    platform(&mut w, true);
    b2b_basis(&w, &["email", "sms"], true).await;
    c.push_sms(accepted());
    let out = replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed("b2b-sms"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    assert!(matches!(
        &c.calls()[0],
        jt_testkit::fakes::ConnectorCall::SendSms {
            filter: jt_app::ports::connectors::SmsConsentFilter::Business,
            ..
        }
    ));
    // A channel the owner did not open stays closed.
    let (mut w, id, c) = setup_channel("sms_line").await;
    recipient_kind(&w, RecipientKind::Business).await;
    platform(&mut w, true);
    b2b_basis(&w, &["email"], true).await;
    let e = replies::reply(
        &w.deps,
        &w.owner_ctx,
        id,
        commercial_keyed("b2b-sms-closed"),
    )
    .await
    .unwrap_err();
    assert_eq!(e.message, "IZIN_YOK");
    assert!(c.calls().is_empty());
}

#[tokio::test]
async fn a_first_email_carries_its_own_subject_and_an_sms_takes_none() {
    // The first message to a prospect (spec 2026-11-10-prospects-pool-redesign-design.md): an
    // email that starts a thread names its subject; without one it would read "Re:".
    let (mut w, _, c) = setup_channel("mailbox").await;
    recipient_kind(&w, RecipientKind::Business).await;
    platform(&mut w, true);
    b2b_basis(&w, &["email", "sms"], true).await;
    let person = w.uow.snapshot().inbox.people[0].id;
    c.push_mail(accepted());
    let first = |channel: &str, key: &str| -> replies::SendInput {
        serde_json::from_value(json!({
            "channel": channel, "text": "Merhaba", "intent": "commercial",
            "subject": "Sadakat kartı", "request_key": key,
        }))
        .unwrap()
    };
    let out = replies::send(&w.deps, &w.owner_ctx, person, first("email", "first-mail"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
    match &c.calls()[0] {
        jt_testkit::fakes::ConnectorCall::SendMail { message, .. } => {
            assert_eq!(message.subject, "Sadakat kartı");
            assert_eq!(message.in_reply_to, None);
        }
        other => panic!("unexpected call {other:?}"),
    }
    // A subject means nothing on SMS: refused before anything is queued or sent.
    let (mut w, _, c) = setup_channel("sms_line").await;
    recipient_kind(&w, RecipientKind::Business).await;
    platform(&mut w, true);
    b2b_basis(&w, &["email", "sms"], true).await;
    let person = w.uow.snapshot().inbox.people[0].id;
    let e = replies::send(&w.deps, &w.owner_ctx, person, first("sms", "first-sms"))
        .await
        .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Validation);
    assert_eq!(e.details["field"], "subject");
    assert!(c.calls().is_empty());
}

#[tokio::test]
async fn basis_recorded_in_fence_snapshot() {
    let (mut w, id, c) = setup_channel("mailbox").await;
    recipient_kind(&w, RecipientKind::Business).await;
    platform(&mut w, true);
    b2b_basis(&w, &["email"], true).await;
    c.push_mail(receipt("basis-1"));
    replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed("on-b2b"))
        .await
        .unwrap();
    let person = w.uow.snapshot().inbox.people[0].id;
    jt_app::usecases::inbox::consent::record_consent(
        &w.deps,
        &w.owner_ctx,
        person,
        serde_json::from_value(json!({"channel":"email","kind":"explicit","source":"agent",
            "at": w.owner_ctx.now.format(&time::format_description::well_known::Rfc3339).unwrap()}))
        .unwrap(),
    )
    .await
    .unwrap();
    c.push_mail(receipt("basis-2"));
    replies::reply(&w.deps, &w.owner_ctx, id, commercial_keyed("on-consent"))
        .await
        .unwrap();
    c.push_mail(receipt("basis-3"));
    replies::reply(&w.deps, &w.owner_ctx, id, input(Some("a-reply")))
        .await
        .unwrap();
    let s = w.uow.snapshot();
    let bases: Vec<_> = s
        .inbox
        .outbox
        .iter()
        .map(|o| o.fence_snapshot.as_ref().unwrap()["basis"].clone())
        .collect();
    assert_eq!(
        bases,
        vec![json!("business_recipient"), json!("consent"), json!(null)]
    );
    assert!(s.inbox.outbox.iter().all(|o| o.state == "sent"));
}

// ---- A WhatsApp customer known by their business-scoped user id ----

const USER_ID: &str = "TR.1000000000000000001";

/// The person of conversation `id` known by their WhatsApp user id only: their number becomes
/// that id, as a customer who never gave it is kept.
fn by_user_id_only(w: &World, id: ConversationId) -> IdentityId {
    let mut identity = None;
    w.uow.edit(|s| {
        let p = s
            .inbox
            .conversations
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .person_id;
        for i in s.inbox.identities.iter_mut().filter(|i| i.person_id == p) {
            i.channel = IdentityChannel::WhatsAppUser;
            i.value_normalized = USER_ID.into();
            i.value_display = USER_ID.into();
            identity = Some(i.id);
        }
    });
    identity.unwrap()
}

/// A second identity of kind `channel` and `value` for the person of conversation `id`.
async fn add_identity(
    w: &World,
    id: ConversationId,
    channel: IdentityChannel,
    value: &str,
) -> IdentityId {
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let p = r.conversations().get(id).await.unwrap().unwrap().person_id;
    let identity = Identity {
        id: IdentityId::new_v7(),
        workspace_id: w.ws,
        person_id: p,
        channel,
        value_normalized: value.into(),
        value_display: value.into(),
        active: true,
        first_seen_at: w.owner_ctx.now + time::Duration::seconds(1),
    };
    r.identities().insert(identity.clone()).await.unwrap();
    r.commit().await.unwrap();
    identity.id
}

/// The last customer message of conversation `id`, `external`, came from `sender` (at the
/// conversation's latest inbound time, the newest of those).
async fn last_from(w: &World, id: ConversationId, sender: IdentityId, external: &str) {
    let m = Message {
        id: MessageId::new_v7(),
        workspace_id: w.ws,
        conversation_id: id,
        direction: Direction::Inbound,
        author: Author::Customer,
        body: "by user id".into(),
        external_id: Some(external.into()),
        status: MsgStatus::Received,
        cost_minor: None,
        at: w.owner_ctx.now,
    };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.messages().insert_if_new(m.clone()).await.unwrap();
    r.messages()
        .record_inbound_sender(m.id, sender)
        .await
        .unwrap();
    r.commit().await.unwrap();
}

fn sent_to(c: &ScriptedConnector) -> Vec<String> {
    c.calls()
        .into_iter()
        .filter_map(|call| match call {
            jt_testkit::fakes::ConnectorCall::SendText { recipient_id, .. } => Some(recipient_id),
            _ => None,
        })
        .collect()
}

/// A customer known only by their WhatsApp user id is answered at that id (the Meta adapter
/// names it `recipient`).
#[tokio::test]
async fn a_customer_without_a_number_is_answered_at_their_user_id() {
    let (w, id, c) = setup().await;
    by_user_id_only(&w, id);
    c.push_send_text(accepted());
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    assert_eq!(sent_to(&c), [USER_ID]);
}

/// A customer whose last message came by number is answered at that number (`to`); once their
/// last message came by user id, at that id (`recipient`), even with one number on the person
/// (it may never have been tied to the id) and with several.
#[tokio::test]
async fn the_reply_goes_where_the_last_message_came_from() {
    let (w, id, c) = setup().await;
    let user = add_identity(&w, id, IdentityChannel::WhatsAppUser, USER_ID).await;
    c.push_send_text(Ok(SendReceipt {
        provider_id: "provider-user-1".into(),
        cost_minor: None,
    }));
    replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap();
    last_from(&w, id, user, "inbound-by-id").await;
    c.push_send_text(Ok(SendReceipt {
        provider_id: "provider-user-2".into(),
        cost_minor: None,
    }));
    replies::reply(&w.deps, &w.owner_ctx, id, input(Some("second")))
        .await
        .unwrap();
    add_second_phone(&w, id).await;
    c.push_send_text(Ok(SendReceipt {
        provider_id: "provider-user-3".into(),
        cost_minor: None,
    }));
    replies::reply(&w.deps, &w.owner_ctx, id, input(Some("third")))
        .await
        .unwrap();
    // The customer writes again by number: the reply goes back to it.
    let phone = w
        .uow
        .snapshot()
        .inbox
        .identities
        .iter()
        .find(|i| i.value_normalized == "+905321234567")
        .unwrap()
        .id;
    last_from(&w, id, phone, "inbound-by-number").await;
    c.push_send_text(Ok(SendReceipt {
        provider_id: "provider-user-4".into(),
        cost_minor: None,
    }));
    replies::reply(&w.deps, &w.owner_ctx, id, input(Some("fourth")))
        .await
        .unwrap();
    assert_eq!(
        sent_to(&c),
        ["+905321234567", USER_ID, USER_ID, "+905321234567"]
    );
}

/// A customer without a number known by two user ids and no last message is not guessed at:
/// the existing `ambiguous_reply_recipient`, and nothing is sent.
#[tokio::test]
async fn two_user_ids_and_no_last_sender_are_ambiguous() {
    let (w, id, c) = setup().await;
    by_user_id_only(&w, id);
    add_identity(
        &w,
        id,
        IdentityChannel::WhatsAppUser,
        "TR.1000000000000000002",
    )
    .await;
    c.push_send_text(accepted());
    let e = replies::reply(&w.deps, &w.owner_ctx, id, input(None))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "ambiguous_reply_recipient");
    assert!(c.calls().is_empty());
}

#[tokio::test]
async fn messages_read_newest_first_page_back_in_time() {
    let (w, id, c) = setup().await;
    for n in 0..3 {
        c.push_send_text(Ok(SendReceipt {
            provider_id: format!("provider-{n}"),
            cost_minor: None,
        }));
        let text = format!("Hello {n}");
        replies::reply(
            &w.deps,
            &w.owner_ctx,
            id,
            serde_json::from_value(
                json!({"text":text,"intent":"reply","request_key":format!("k{n}")}),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    }
    let read = |cursor: Option<String>, order: &str| {
        let input: conversations::MessagesInput =
            serde_json::from_value(json!({"cursor":cursor,"limit":2,"order":order})).unwrap();
        conversations::messages(&w.deps, &w.owner_ctx, id, input)
    };
    let bodies = |p: &conversations::Page<conversations::MessageView>| {
        p.items
            .iter()
            .map(|m| m.message.body.clone())
            .collect::<Vec<_>>()
    };
    let first = read(None, "latest").await.unwrap();
    assert_eq!(bodies(&first), ["Hello 2", "Hello 1"]);
    let cursor = first.next_cursor.clone().unwrap();
    assert!(cursor.starts_with('l'));
    let second = read(Some(cursor.clone()), "latest").await.unwrap();
    assert_eq!(bodies(&second), ["Hello 0"]);
    assert!(second.next_cursor.is_none());
    // A newest-first cursor is never read in the other order.
    assert!(read(Some(cursor), "oldest").await.is_err());
    let oldest = read(None, "oldest").await.unwrap();
    assert_eq!(bodies(&oldest), ["Hello 0", "Hello 1"]);
}

#[tokio::test]
async fn an_agents_reply_states_no_price_or_link_the_business_did_not_give() {
    let (w, id, c) = setup().await;
    let agent = w.agent(&["inbox.work"]).await;
    let text = |t: &str| -> replies::ReplyInput {
        serde_json::from_value(json!({"text": t, "intent": "reply"})).unwrap()
    };
    for (t, reason) in [
        ("Size özel 1.990 TL yapabiliriz.", "price_not_in_cards"),
        ("%20 indirim yapalım, hemen alın.", "price_not_in_cards"),
        (
            "Ödeme: https://baska-bir-site.example/odeme",
            "link_not_in_cards",
        ),
    ] {
        let e = replies::enqueue(&w.deps, &agent, id, text(t))
            .await
            .unwrap_err();
        assert_eq!(e.details["reason"], reason, "{t}");
    }
    // Plain words pass, and the owner's own reply is the owner's call.
    assert!(
        replies::enqueue(
            &w.deps,
            &agent,
            id,
            text("Merhaba, fotoğrafınızı bekliyoruz.")
        )
        .await
        .is_ok()
    );
    assert!(c.calls().is_empty());
}

/// The day's limit is Meta's, on Meta's channels: an email is answered whenever it was written.
#[tokio::test]
async fn an_email_is_answered_days_later() {
    let (w, id, c) = setup_channel("mailbox").await;
    c.push_mail(accepted());
    let later = at(&w.owner_ctx, w.owner_ctx.now + time::Duration::days(9));
    let out = replies::reply(&w.deps, &later, id, input(None))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
}

/// A conversation of the same person on another capability of `kind`, last written to at `at`.
async fn another(w: &World, kind: &str, at: time::OffsetDateTime) -> ConversationId {
    let first = w.uow.snapshot().inbox.conversations[0].clone();
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: kind.into(),
            name: "Other".into(),
            ..Default::default()
        },
        w.owner_ctx.now,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(w.owner_ctx.now);
    let id = ConversationId::new_v7();
    let c = Conversation {
        id,
        capability_id: cap.id,
        kind_key: kind.into(),
        last_inbound_at: Some(at),
        ..first
    };
    let sealed = w.deps.seal.seal(w.ws, b"{}").unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.conversations().upsert_on_inbound(c).await.unwrap();
    r.commit().await.unwrap();
    id
}
/// An online phone of the workspace, registered by its bridge at `now`.
async fn phone_online(w: &World, now: time::OffsetDateTime) -> uuid::Uuid {
    use jt_app::usecases::{api_keys, devices::bridge};
    let key = api_keys::create(
        &w.deps,
        &w.owner_ctx,
        api_keys::CreateKey {
            name: "PC".into(),
            scopes: vec!["devices.bridge".into()],
        },
    )
    .await
    .unwrap();
    let key = api_keys::authenticate(&w.deps, &key.plaintext)
        .await
        .unwrap();
    let body = serde_json::from_value(json!({
        "bridge_id": "PC-1", "version": "0.1.0", "protocol": 1,
        "phones": [{"platform": "android", "serial": "SER1", "features": ["shell", "tap_on"]}],
    }))
    .unwrap();
    bridge::register(&w.deps, &bridge::ctx_for_bridge(&key, now), body)
        .await
        .unwrap()
        .phones[0]
        .capability_id
}
async fn reply_of(w: &World, ctx: &jt_app::ctx::Ctx, id: ConversationId) -> serde_json::Value {
    serde_json::to_value(conversations::get(&w.deps, ctx, id).await.unwrap()).unwrap()["reply"]
        .clone()
}

/// The owner, 30 Dec 2026: a closed conversation is seen before the answer is written, by the
/// list, the conversation and an agent's context, in the words the refusal would use.
#[tokio::test]
async fn a_conversation_says_beforehand_whether_an_answer_goes() {
    let (w, id, _) = setup().await;
    let closes = w.owner_ctx.now + time::Duration::hours(24);
    let open = reply_of(&w, &w.owner_ctx, id).await;
    assert_eq!(open["open"], true);
    assert!(open["reason"].is_null() && open["ways"].is_null(), "{open}");
    let closes_text = closes
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    assert_eq!(open["until"], closes_text);

    let late = at(&w.owner_ctx, closes + time::Duration::seconds(1));
    let closed = reply_of(&w, &late, id).await;
    assert_eq!(
        closed,
        json!({"open": false, "reason": "reply_window_closed", "until": closes_text, "ways": [{
            "way": "template", "tool": "jeeta_inbox_reply",
            "list_tool": "jeeta_inbox_whatsapp_templates_list",
            "categories": [
                {"category": "utility", "intent": "reply", "open": true},
                {"category": "marketing", "intent": "reply", "open": true},
            ],
        }]})
    );
    let listed = conversations::list(&w.deps, &late, Default::default())
        .await
        .unwrap();
    let row = listed.items[0].reply.as_ref().unwrap();
    assert_eq!(
        (row.open, row.reason.as_deref()),
        (false, Some("reply_window_closed"))
    );
    let agent = at(&w.agent(&["inbox.work"]).await, late.now);
    let read = jt_app::usecases::inbox::context::context(&w.deps, &agent, id)
        .await
        .unwrap();
    assert_eq!(
        read.reply.unwrap().reason.as_deref(),
        Some("reply_window_closed")
    );
    let refused = replies::reply(&w.deps, &late, id, input(None))
        .await
        .unwrap_err();
    assert_eq!(refused.details["reason"], closed["reason"]);
}

#[tokio::test]
async fn a_closed_conversation_names_what_still_reaches_the_customer() {
    let (w, id, _) = setup().await;
    let late = at(&w.owner_ctx, w.owner_ctx.now + time::Duration::days(3));
    let mail = another(&w, "mailbox", w.owner_ctx.now).await;
    let messenger = another(&w, "messenger", w.owner_ctx.now).await;
    let phone = phone_online(&w, late.now).await;
    let ways = reply_of(&w, &late, id).await["ways"].clone();
    assert_eq!(
        ways,
        json!([
            {"way": "phone", "tool": "jeeta_devices_chat_send", "app": "whatsapp",
             "to": "+905321234567", "phone": phone},
            {"way": "template", "tool": "jeeta_inbox_reply",
             "list_tool": "jeeta_inbox_whatsapp_templates_list", "categories": [
                {"category": "utility", "intent": "reply", "open": true},
                {"category": "marketing", "intent": "reply", "open": true},
            ]},
            {"way": "conversation", "conversation_id": mail, "channel": "email"},
        ]),
        "{messenger} is closed as well"
    );
    // The phone is named only to who may use it.
    let agent = at(&w.agent(&["inbox.work"]).await, late.now);
    let ways = reply_of(&w, &agent, id).await["ways"].clone();
    let named: Vec<_> = ways.as_array().unwrap().iter().map(|w| &w["way"]).collect();
    assert_eq!(named, ["template", "conversation"]);
}

/// What closes the person, not the channel, offers no way around it.
#[tokio::test]
async fn a_lost_journey_and_a_persons_hold_offer_no_other_way() {
    let (w, id, _) = setup().await;
    let late = at(&w.owner_ctx, w.owner_ctx.now + time::Duration::days(3));
    another(&w, "mailbox", w.owner_ctx.now).await;
    conversations::take_over(&w.deps, &w.owner_ctx, id)
        .await
        .unwrap();
    let agent = at(&w.agent(&["inbox.work"]).await, late.now);
    let held = reply_of(&w, &agent, id).await;
    assert_eq!(held["reason"], "human_holds_conversation");
    assert!(held["ways"].is_null());
    lose(&w).await;
    let lost = reply_of(&w, &late, id).await;
    assert_eq!(lost["reason"], "journey_lost");
    assert!(lost["ways"].is_null());
}

/// The work list offers a closed conversation behind the others, and says it is closed.
#[tokio::test]
async fn the_work_list_says_which_conversation_takes_no_answer() {
    use jt_app::usecases::work::{self, WorkKind};
    let (w, id, _) = setup().await;
    let mail = another(&w, "mailbox", w.owner_ctx.now).await;
    let agent = w.agent(&["workspace.read", "inbox.work"]).await;
    let late = at(&agent, w.owner_ctx.now + time::Duration::days(3));
    let due: Vec<_> = work::pending(&w.deps, &late)
        .await
        .unwrap()
        .items
        .into_iter()
        .filter_map(|i| match i.kind {
            WorkKind::ReplyDue {
                conversation_id,
                closed,
                ..
            } => Some((conversation_id, closed, i.priority, i.hint)),
            _ => None,
        })
        .collect();
    let of = |id| due.iter().find(|d| d.0 == id).unwrap();
    assert_eq!((of(mail).1.as_deref(), of(mail).2), (None, 2));
    assert_eq!(
        (of(id).1.as_deref(), of(id).2),
        (Some("reply_window_closed"), 3)
    );
    assert!(of(id).3.contains("reply.ways"));
}

/// What an agent reads as its inbox's work names the closed ones too.
#[tokio::test]
async fn the_inbox_queue_names_the_conversations_that_take_no_answer() {
    let (w, id, _) = setup().await;
    let mail = another(&w, "mailbox", w.owner_ctx.now).await;
    let agent = w.agent(&["inbox.work"]).await;
    let late = at(&agent, w.owner_ctx.now + time::Duration::days(3));
    let out = jt_app::usecases::inbox::context::pending(&w.deps, &late)
        .await
        .unwrap();
    assert_eq!(out.ours.len(), 2);
    assert_eq!(
        out.closed.get(&id).map(String::as_str),
        Some("reply_window_closed")
    );
    assert!(!out.closed.contains_key(&mail));
}

/// A template as Meta holds it: `category`, `status` and a body with one variable.
fn template(
    name: &str,
    category: &str,
    status: &str,
) -> jt_app::ports::connectors::MessageTemplate {
    jt_app::ports::connectors::MessageTemplate {
        id: format!("id-{name}"),
        name: name.into(),
        language: "en".into(),
        category: category.into(),
        status: status.into(),
        rejected_reason: None,
        header: None,
        body: "Hello {{name}}, we have news for you.".into(),
        footer: Some("Support".into()),
        variables: vec!["name".into()],
        plain: true,
    }
}

fn as_template(name: &str, intent: &str) -> replies::ReplyInput {
    serde_json::from_value(json!({
        "intent": intent,
        "template": {"name": name, "language": "en", "values": {"name": " Ada\nLovelace "}},
    }))
    .unwrap()
}

/// `w`'s owner `days` after the customer's last message.
fn later(w: &World, days: i64) -> jt_app::ctx::Ctx {
    let mut ctx = w.owner_ctx.clone();
    ctx.now += time::Duration::days(days);
    ctx
}

fn reason(e: &jt_app::error::AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn a_template_reaches_a_customer_after_the_window() {
    let (w, id, c) = setup().await;
    c.set_templates(vec![template("order_ready", "utility", "approved")]);
    let late = later(&w, 30);
    let closed = replies::reply(&w.deps, &late, id, input(None)).await;
    assert_eq!(reason(&closed.unwrap_err()), "reply_window_closed");

    c.push_send_text(accepted());
    let mut wanted = as_template("order_ready", "reply");
    wanted.request_key = Some("once".into());
    let out = replies::reply(&w.deps, &late, id, wanted).await.unwrap();
    assert_eq!(out.state, "sent");
    let calls = c.calls();
    let [jt_testkit::fakes::ConnectorCall::SendTemplate { template: sent, .. }] = calls.as_slice()
    else {
        panic!("{calls:?}")
    };
    assert_eq!(
        (sent.name.as_str(), sent.language.as_str()),
        ("order_ready", "en")
    );
    assert_eq!(sent.values, [("name".into(), "Ada Lovelace".into())]);
    // The conversation shows what the customer reads.
    assert_eq!(
        w.uow.snapshot().inbox.messages[0].body,
        "Hello Ada Lovelace, we have news for you.\n\nSupport"
    );

    // The same request again answers the first send, whatever became of the template since.
    c.set_templates(Vec::new());
    let mut again = as_template("order_ready", "reply");
    again.request_key = Some("once".into());
    let replayed = replies::reply(&w.deps, &late, id, again).await.unwrap();
    assert_eq!(replayed.message_id, out.message_id);
    assert_eq!(c.calls().len(), 1);
}

#[tokio::test]
async fn a_marketing_template_later_than_a_week_needs_a_consent() {
    let (w, id, c) = setup().await;
    c.set_templates(vec![template("new_year", "marketing", "approved")]);
    c.push_send_text(accepted());
    let out = replies::reply(&w.deps, &later(&w, 3), id, as_template("new_year", "reply"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");

    let late = later(&w, 8);
    let refused = replies::reply(&w.deps, &late, id, as_template("new_year", "reply")).await;
    assert_eq!(reason(&refused.unwrap_err()), "template_needs_consent");
    let refused = replies::reply(&w.deps, &late, id, as_template("new_year", "commercial")).await;
    assert_eq!(reason(&refused.unwrap_err()), "IZIN_YOK");

    let person = w.uow.snapshot().inbox.people[0].id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.consents()
        .insert(Consent {
            id: ConsentId::new_v7(),
            person_id: person,
            channel: Channel::WhatsApp,
            kind: ConsentKind::Explicit,
            source: ConsentSource::Customer,
            at: w.owner_ctx.now,
            sync_state: SyncState::Pending,
            attempts: 0,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    c.push_send_text(Ok(SendReceipt {
        provider_id: "provider-2".into(),
        cost_minor: None,
    }));
    let out = replies::reply(&w.deps, &late, id, as_template("new_year", "commercial"))
        .await
        .unwrap();
    assert_eq!(out.state, "sent");
}

#[tokio::test]
async fn a_template_that_cannot_go_is_refused_before_anything_is_queued() {
    let (w, id, c) = setup().await;
    let mut photo = template("photo", "utility", "approved");
    photo.plain = false;
    c.set_templates(vec![
        template("waiting", "utility", "pending"),
        photo,
        template("order_ready", "utility", "approved"),
    ]);
    let late = later(&w, 2);
    let send = |fields: serde_json::Value| {
        let mut body = json!({"intent": "reply"});
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        replies::reply(
            &w.deps,
            &late,
            id,
            serde_json::from_value::<replies::ReplyInput>(body).unwrap(),
        )
    };
    let named = |name: &str, values: serde_json::Value| json!({"template": {"name": name, "language": "en", "values": values}});
    let ada = json!({"name": "Ada"});
    for (fields, expected) in [
        (named("waiting", ada.clone()), "template_not_approved"),
        (named("photo", ada.clone()), "template_not_plain"),
        (named("missing", ada.clone()), "template_not_found"),
        (named("order_ready", json!({})), "template_value_missing"),
        (
            named("order_ready", json!({"name": " "})),
            "template_value_missing",
        ),
        (
            named("order_ready", json!({"name": "Ada", "order": "1"})),
            "template_variable_unknown",
        ),
        (
            json!({"text": "Hi", "template": {"name": "order_ready", "language": "en", "values": ada}}),
            "template_goes_alone",
        ),
    ] {
        assert_eq!(reason(&send(fields).await.unwrap_err()), expected);
    }
    assert!(w.uow.snapshot().inbox.outbox.is_empty());
    assert!(c.calls().is_empty());

    let (w, id, _) = setup_channel("messenger").await;
    let other = replies::reply(
        &w.deps,
        &w.owner_ctx,
        id,
        as_template("order_ready", "reply"),
    )
    .await;
    assert_eq!(reason(&other.unwrap_err()), "template_only_on_whatsapp");
}

#[tokio::test]
async fn a_closed_whatsapp_conversation_says_which_templates_may_go() {
    let (w, id, _) = setup().await;
    let ways = async |days: i64| {
        let seen = conversations::get(&w.deps, &later(&w, days), id)
            .await
            .unwrap();
        serde_json::to_value(seen).unwrap()["reply"]["ways"].clone()
    };
    assert_eq!(ways(0).await, json!(null));
    let way = |marketing: serde_json::Value| {
        json!([{
            "way": "template",
            "tool": "jeeta_inbox_reply",
            "list_tool": "jeeta_inbox_whatsapp_templates_list",
            "categories": [
                {"category": "utility", "intent": "reply", "open": true},
                marketing,
            ],
        }])
    };
    assert_eq!(
        ways(3).await,
        way(json!({"category": "marketing", "intent": "reply", "open": true}))
    );
    assert_eq!(
        ways(8).await,
        way(json!({
            "category": "marketing",
            "intent": "commercial",
            "open": false,
            "reason": "IZIN_YOK",
        }))
    );
}

#[tokio::test]
async fn templates_are_listed_written_and_deleted_at_meta() {
    use jt_app::usecases::inbox::templates;
    let (w, _, c) = setup().await;
    let create = |fields: serde_json::Value| {
        let mut body = json!({
            "name": "order_ready", "language": "tr", "category": "utility",
            "body": "Hello {{name}}, your order is ready.", "examples": {"name": "Ada"},
        });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        templates::create(&w.deps, &w.owner_ctx, serde_json::from_value(body).unwrap())
    };
    let fault = create(json!({"name": "Order ready"})).await.unwrap_err();
    assert_eq!(fault.details["field"], "name");
    assert_eq!(reason(&fault), "template_name_invalid");

    assert_eq!(create(json!({})).await.unwrap().status, "pending");
    let listed = templates::list(&w.deps, &w.owner_ctx).await.unwrap();
    let held = &listed.accounts[0].templates;
    assert_eq!(held.len(), 1);
    assert_eq!(
        (held[0].usable, held[0].reason),
        (false, Some("template_not_approved"))
    );

    // Meta's refusal is told, and hides nothing.
    c.refuse_templates(jt_connector::ConnectorError::permanent("name taken"));
    assert_eq!(
        create(json!({"name": "other"})).await.unwrap_err().details["reason"],
        "name taken"
    );
    let unread = templates::list(&w.deps, &w.owner_ctx).await.unwrap();
    assert_eq!(unread.accounts[0].error.as_deref(), Some("name taken"));
}

/// Meta's approval of a template is no leave to state money: that stays the business's to give.
#[tokio::test]
async fn an_agents_template_keeps_the_rule_on_money() {
    let (w, id, c) = setup().await;
    let mut order = template("order", "utility", "approved");
    order.body = "Your order {{name}} is ready.".into();
    c.set_templates(vec![order]);
    let agent = at(&w.agent(&["inbox.work"]).await, later(&w, 2).now);
    let with = |value: &str| {
        serde_json::from_value::<replies::ReplyInput>(json!({
            "intent": "reply",
            "template": {"name": "order", "language": "en", "values": {"name": value}},
        }))
        .unwrap()
    };
    let refused = replies::reply(&w.deps, &agent, id, with("for 900 TL")).await;
    assert_eq!(reason(&refused.unwrap_err()), "price_not_in_cards");
    assert!(c.calls().is_empty());
    c.push_send_text(accepted());
    let out = replies::reply(&w.deps, &agent, id, with("for Ada")).await;
    assert_eq!(out.unwrap().state, "sent");
}

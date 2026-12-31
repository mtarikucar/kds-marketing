mod support;
use jt_app::{
    ports::{UnitOfWork, connectors::InboundEventDraft},
    usecases::{inbox::journeys, jobs},
};
use jt_capability::{Capability, CapabilityId, NewCapability};
use jt_connector::{EventKind, InboundEvent, InboundEventId, NetgsmPurpose, Provider};
use jt_inbox::*;
use serde_json::json;
use support::*;
use time::Duration;

fn meta(file: &str) -> Vec<InboundEventDraft> {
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
fn netgsm(file: &str, purpose: NetgsmPurpose) -> Vec<InboundEventDraft> {
    let raw = std::fs::read(format!(
        "{}/tests/fixtures/netgsm/{file}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    jt_netgsm::webhook::parse(purpose, &raw).unwrap()
}
async fn cap(w: &World, kind: &str) -> CapabilityId {
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: kind.into(),
            name: kind.into(),
            ..Default::default()
        },
        w.owner_ctx.now,
    )
    .unwrap();
    cap.external_id = Some(cap.id.to_string());
    let id = cap.id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities().insert(cap, None).await.unwrap();
    r.commit().await.unwrap();
    id
}
async fn put(
    w: &World,
    cap: Option<CapabilityId>,
    provider: Provider,
    draft: InboundEventDraft,
    tick: i64,
) -> InboundEventId {
    let id = InboundEventId::new_v7();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.inbound_events()
        .insert_if_new(
            InboundEvent {
                id,
                workspace_id: w.ws,
                capability_id: cap,
                provider,
                external_id: draft.external_id,
                kind: draft.kind,
                payload: draft.payload,
                received_at: w.owner_ctx.now + Duration::seconds(tick),
                processed_at: None,
            },
            None,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    id
}
async fn run(w: &World) -> jobs::JobReport {
    jobs::run_inbox_consume(&w.deps, w.owner_ctx.now + Duration::minutes(1)).await
}
async fn first() -> (World, CapabilityId) {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    (w, c)
}
async fn next(w: &World, c: CapabilityId) {
    put(
        w,
        Some(c),
        Provider::Meta,
        meta("whatsapp_messages").remove(2),
        1,
    )
    .await;
    assert_eq!(run(w).await.failed, 0);
}
async fn terminal(w: &World, kind: &str, payload: serde_json::Value) {
    let j = w.uow.snapshot().inbox.journeys[0].id;
    journeys::report(
        &w.deps,
        &w.owner_ctx,
        j,
        serde_json::from_value(json!({"kind":kind,"idempotency_key":kind,"payload":payload}))
            .unwrap(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn national_phone_person_matches_inbound_whatsapp_identity() {
    let w = world().await;
    let created = jt_app::usecases::inbox::people::create(
        &w.deps,
        &w.owner_ctx,
        serde_json::from_value(json!({
            "display_name": "National phone",
            "source": "form",
            "identities": [{"channel": "phone", "value": "5321234567"}]
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let identity_id = w.uow.snapshot().inbox.identities[0].id;
    let c = cap(&w, "whatsapp_cloud").await;
    let mut draft = meta("whatsapp_messages").remove(0);
    draft.payload["message"]["from"] = json!("905321234567");
    put(&w, Some(c), Provider::Meta, draft, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1);
    assert_eq!(s.people[0].id, created.person.id);
    assert_eq!(s.identities.len(), 1);
    assert_eq!(s.identities[0].id, identity_id);
    assert_eq!(s.identities[0].value_normalized, "+905321234567");
    assert_eq!(s.conversations.len(), 1);
    assert_eq!(s.conversations[0].person_id, created.person.id);
    assert_eq!(s.messages.len(), 1);
    assert_eq!(s.messages[0].conversation_id, s.conversations[0].id);
    assert_eq!(s.message_senders.get(&s.messages[0].id), Some(&identity_id));
    assert_eq!(
        s.conversation_send_states[&s.conversations[0].id].last_inbound_identity_id,
        Some(identity_id)
    );
}

#[tokio::test]
async fn adapter_payloads_decode_without_invented_json() {
    let w = world().await;
    for (kind, file) in [
        ("whatsapp_cloud", "whatsapp_messages"),
        ("messenger", "messenger_messaging"),
        ("instagram_dm", "instagram_messaging"),
    ] {
        let c = cap(&w, kind).await;
        for (i, d) in meta(file).into_iter().enumerate() {
            put(&w, Some(c), Provider::Meta, d, i as i64).await;
        }
    }
    let c = cap(&w, "sms_line").await;
    for file in ["mo_object", "mo_array", "mo_messages", "mo_data"] {
        for d in netgsm(file, NetgsmPurpose::Mo) {
            put(&w, Some(c), Provider::Netgsm, d, 0).await;
        }
    }
    let report = run(&w).await;
    assert_eq!(report.failed, 0);
    let s = w.uow.snapshot();
    assert!(s.inbox.messages.iter().any(|m| m.body == "İkinci"));
    assert!(
        s.inbox
            .identities
            .iter()
            .any(|i| i.value_normalized == "+905000000033")
    );
    assert!(
        s.inbox
            .identities
            .iter()
            .any(|i| i.channel == IdentityChannel::Messenger)
    );
    assert!(
        s.inbox
            .identities
            .iter()
            .any(|i| i.channel == IdentityChannel::InstagramDm)
    );
    let echo = s
        .inbox
        .messages
        .iter()
        .find(|m| m.external_id.as_deref() == Some("m_TEST-ECHO-1"))
        .unwrap();
    assert_eq!(echo.author, Author::System);
    assert_eq!(echo.direction, Direction::Outbound);
    assert_eq!(echo.status, MsgStatus::Delivered);
}
#[tokio::test]
async fn duplicate_provider_event_consumed_once() {
    let (w, c) = first().await;
    let before = w.uow.snapshot().inbox;
    put(
        &w,
        Some(c),
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        1,
    )
    .await;
    assert_eq!(run(&w).await.touched, 0);
    let after = w.uow.snapshot().inbox;
    assert_eq!(after.messages, before.messages);
    assert_eq!(after.events, before.events);
    assert_eq!(after.conversations, before.conversations);
}
#[tokio::test]
async fn lost_inbound_unassigned_human() {
    let (w, c) = first().await;
    terminal(&w, "lost", json!({"reason_key":"fiyat"})).await;
    let generation = w.uow.snapshot().inbox.conversations[0].executor_generation;
    next(&w, c).await;
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.journeys.len(), 1);
    assert_eq!(s.journeys[0].status, JourneyStatus::Lost);
    assert_eq!(s.conversations[0].state, ConvState::Ours);
    assert_eq!(
        s.conversations[0].executor,
        Executor::Human { user_id: None }
    );
    assert_eq!(s.conversations[0].executor_generation, generation + 1);
    assert!(
        s.events
            .iter()
            .any(|e| e.kind == JourneyEventKind::MessageReceived)
    );
}
#[tokio::test]
async fn won_inbound_opens_repeat() {
    let (w, c) = first().await;
    let touch = w.uow.snapshot().inbox.people[0].first_touch.clone();
    terminal(
        &w,
        "won",
        json!({"product":"Test","amount_minor":100,"currency":"TRY"}),
    )
    .await;
    next(&w, c).await;
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.journeys.len(), 2);
    assert_eq!(s.journeys[0].status, JourneyStatus::Won);
    assert_eq!(s.journeys[1].source, Source::Repeat);
    assert_eq!(s.people[0].first_touch, touch);
}
#[tokio::test]
async fn manual_ack_does_not_skip_consumption() {
    let w = world().await;
    let c = cap(&w, "sms_line").await;
    let id = put(
        &w,
        Some(c),
        Provider::Netgsm,
        netgsm("mo_object", NetgsmPurpose::Mo).remove(0),
        0,
    )
    .await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.inbound_events()
        .mark_processed(id, w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    assert_eq!(run(&w).await.changed, 1);
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 1);
}
/// What the inbox took that owes nobody a reply (a delivery status) leaves the agents' event
/// queue; a customer's message stays there until it is answered (owner 2026-12-18: hundreds of
/// statuses filed long ago were still offered to every agent as unhandled).
#[tokio::test]
async fn what_owes_no_reply_leaves_the_pending_queue() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let asked = put(
        &w,
        Some(c),
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let conv = w.uow.snapshot().inbox.conversations[0].clone();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    for id in ["wamid.TEST-SENT-1", "wamid.TEST-SENT-2"] {
        r.messages()
            .insert_if_new(Message {
                id: MessageId::new_v7(),
                workspace_id: w.ws,
                conversation_id: conv.id,
                direction: Direction::Outbound,
                author: Author::Agent,
                body: String::new(),
                external_id: Some(id.into()),
                status: MsgStatus::Sent,
                cost_minor: None,
                at: w.owner_ctx.now,
            })
            .await
            .unwrap();
    }
    r.commit().await.unwrap();
    let mut statuses = Vec::new();
    for (i, d) in meta("whatsapp_statuses").into_iter().enumerate() {
        statuses.push(put(&w, Some(c), Provider::Meta, d, 10 + i as i64).await);
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    let pending = |id: InboundEventId| {
        s.inbound_events
            .iter()
            .any(|e| e.event.id == id && e.event.processed_at.is_none())
    };
    assert!(
        pending(asked),
        "the customer's message is still owed a reply"
    );
    // The fixture's "sent" status says nothing the inbox keeps: deferred, it stays for now.
    let deferred = |id: InboundEventId| {
        s.inbox.consumption.iter().any(|c| {
            c.event_id == id && c.outcome.as_ref().is_some_and(|o| o.outcome == "deferred")
        })
    };
    let taken: Vec<_> = statuses.into_iter().filter(|id| !deferred(*id)).collect();
    assert_eq!(taken.len(), 3, "delivered, read and failed are filed");
    for id in taken {
        assert!(!pending(id), "a filed status is handled");
    }
}
#[tokio::test]
async fn deferred_reclaimed_by_next_version() {
    let w = world().await;
    let c = cap(&w, "sms_line").await;
    let mut drafts = netgsm("iys", NetgsmPurpose::Iys);
    drafts.extend(meta("page_leadgen"));
    let mut unknown = drafts[0].clone();
    unknown.kind = EventKind::Unknown("future".into());
    unknown.external_id = "future".into();
    drafts.push(unknown);
    for d in drafts {
        put(&w, Some(c), Provider::Netgsm, d, 0).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert!(s.people.is_empty());
    assert!(
        s.consumption
            .iter()
            .all(|c| c.outcome.as_ref().unwrap().outcome == "deferred")
    );
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let candidates = r
        .inbound_events()
        .list_for_consumer("inbox@3", None, 100)
        .await
        .unwrap();
    assert_eq!(candidates.len(), s.consumption.len());
    for e in candidates {
        assert!(r.consumption().try_claim("inbox@3", e.id).await.unwrap());
    }
}
#[tokio::test]
async fn claim_effect_completion_rollback_and_retry() {
    let w = world().await;
    let c = cap(&w, "sms_line").await;
    put(
        &w,
        Some(c),
        Provider::Netgsm,
        netgsm("mo_object", NetgsmPurpose::Mo).remove(0),
        0,
    )
    .await;
    let ledger = w.uow.snapshot().ledger.len();
    w.uow.fail_inbox_consumption(1);
    assert_eq!(run(&w).await.failed, 1);
    let s = w.uow.snapshot();
    assert!(s.inbox.people.is_empty());
    assert!(s.inbox.messages.is_empty());
    assert!(s.inbox.journeys.is_empty());
    assert!(s.inbox.events.is_empty());
    assert!(s.inbox.conversations.is_empty());
    assert!(s.inbox.identities.is_empty());
    // Nothing is left behind but the failure, due again five seconds on.
    let failed_at = w.owner_ctx.now + Duration::minutes(1);
    assert_eq!(s.inbox.consumption.len(), 1);
    let row = &s.inbox.consumption[0];
    assert_eq!(
        (
            row.outcome.as_ref().map(|o| o.outcome.as_str()),
            row.attempts,
            row.retry_at
        ),
        (Some("failed"), 1, Some(failed_at + Duration::seconds(5)))
    );
    assert_eq!(s.ledger.len(), ledger);
    assert_eq!(run(&w).await.changed, 0, "not due yet");
    assert_eq!(
        run_at(&w, failed_at + Duration::seconds(5)).await.changed,
        1
    );
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 1);
}
#[tokio::test]
async fn failure_does_not_starve_later_events() {
    let w = world().await;
    let c = cap(&w, "sms_line").await;
    let mut d = netgsm("mo_object", NetgsmPurpose::Mo).remove(0);
    d.payload["from"] = json!("invalid");
    put(&w, Some(c), Provider::Netgsm, d, 0).await;
    for (i, d) in netgsm("mo_array", NetgsmPurpose::Mo)
        .into_iter()
        .enumerate()
    {
        put(&w, Some(c), Provider::Netgsm, d, 1 + i as i64).await;
    }
    let r = run(&w).await;
    assert_eq!(r.failed, 1);
    assert_eq!(r.changed, 2);
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 2);
}
#[tokio::test]
async fn unrouted_event_does_not_create_person() {
    let w = world().await;
    put(
        &w,
        None,
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert!(s.people.is_empty());
    assert_eq!(
        s.consumption[0].outcome.as_ref().unwrap().outcome,
        "deferred"
    );
}
#[tokio::test]
async fn call_lifecycle_one_attempt() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    for (i, d) in netgsm("events", NetgsmPurpose::Events)
        .into_iter()
        .enumerate()
    {
        put(&w, Some(c), Provider::Netgsm, d, i as i64).await;
        assert_eq!(run(&w).await.failed, 0);
        assert_eq!(w.uow.snapshot().inbox.events.len(), usize::from(i >= 2));
    }
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1);
    assert_eq!(s.events[0].idempotency_key, "call:1700000000.201");
    assert_eq!(
        s.events[0].kind,
        JourneyEventKind::CallMade { connected: true }
    );
}
#[tokio::test]
async fn hangup_connected_iff_answer_seen() {
    for answered in [false, true] {
        let w = world().await;
        let c = cap(&w, "netgsm_pbx").await;
        for (i, d) in netgsm("events", NetgsmPurpose::Events)
            .into_iter()
            .take(3)
            .enumerate()
        {
            if i == 1 && !answered {
                continue;
            }
            put(&w, Some(c), Provider::Netgsm, d, i as i64).await;
        }
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot().inbox;
        assert_eq!(
            s.events[0].kind,
            JourneyEventKind::CallMade {
                connected: answered
            }
        );
        assert_eq!(s.journeys[0].unreachable_attempts, u8::from(!answered));
    }
}
#[tokio::test]
async fn late_pbx_events_are_duplicates() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let drafts = netgsm("events", NetgsmPurpose::Events);
    for i in [0, 2] {
        put(&w, Some(c), Provider::Netgsm, drafts[i].clone(), i as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let before = w.uow.snapshot().inbox;
    for i in [1, 3] {
        put(
            &w,
            Some(c),
            Provider::Netgsm,
            drafts[i].clone(),
            10 + i as i64,
        )
        .await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.events, before.events);
    assert_eq!(s.journeys, before.journeys);
    assert_eq!(s.conversations, before.conversations);
    assert!(
        s.consumption
            .iter()
            .rev()
            .take(2)
            .all(|c| c.outcome.as_ref().unwrap().outcome == "duplicate")
    );
}

#[tokio::test]
async fn delivery_reports_and_our_echo_preserve_message_authorship() {
    let w = world().await;
    let c = cap(&w, "messenger").await;
    let drafts = meta("messenger_messaging");
    put(&w, Some(c), Provider::Meta, drafts[0].clone(), 0).await;
    assert_eq!(run(&w).await.failed, 0);
    let conv = w.uow.snapshot().inbox.conversations[0].clone();
    let m = Message {
        id: MessageId::new_v7(),
        workspace_id: w.ws,
        conversation_id: conv.id,
        direction: Direction::Outbound,
        author: Author::Human(w.owner),
        body: "Our sent message".into(),
        external_id: Some("m_TEST-ECHO-1".into()),
        status: MsgStatus::Sent,
        cost_minor: Some(5),
        at: w.owner_ctx.now,
    };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.messages().insert_if_new(m.clone()).await.unwrap();
    r.commit().await.unwrap();
    for (i, d) in drafts
        .into_iter()
        .enumerate()
        .filter(|(_, d)| matches!(d.kind, EventKind::MessageEcho | EventKind::Status))
    {
        put(&w, Some(c), Provider::Meta, d, i as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.messages.len(), 2);
    let after = s.messages.iter().find(|a| a.id == m.id).unwrap();
    assert_eq!(after.status, MsgStatus::Delivered);
    assert_eq!(after.author, m.author);
    assert_eq!(after.body, m.body);
    assert_eq!(after.cost_minor, Some(5));
    assert_eq!(s.conversations[0].last_inbound_at, conv.last_inbound_at);
}
#[tokio::test]
async fn whatsapp_delivered_and_failed_match_only_outbound_on_the_capability() {
    let (w, c) = first().await;
    let conv = w.uow.snapshot().inbox.conversations[0].clone();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    for id in ["wamid.TEST-SENT-1", "wamid.TEST-SENT-2"] {
        r.messages()
            .insert_if_new(Message {
                id: MessageId::new_v7(),
                workspace_id: w.ws,
                conversation_id: conv.id,
                direction: Direction::Outbound,
                author: Author::Agent,
                body: String::new(),
                external_id: Some(id.into()),
                status: MsgStatus::Sent,
                cost_minor: None,
                at: w.owner_ctx.now,
            })
            .await
            .unwrap();
    }
    r.commit().await.unwrap();
    let other = cap(&w, "whatsapp_cloud").await;
    for (i, mut d) in meta("whatsapp_statuses").into_iter().enumerate() {
        d.external_id = format!("wrong-account:{}", d.external_id);
        put(&w, Some(other), Provider::Meta, d, i as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    assert!(
        w.uow
            .snapshot()
            .inbox
            .messages
            .iter()
            .filter(|m| m.direction == Direction::Outbound)
            .all(|m| m.status == MsgStatus::Sent)
    );
    for (i, d) in meta("whatsapp_statuses").into_iter().enumerate() {
        put(&w, Some(c), Provider::Meta, d, 10 + i as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(
        s.messages
            .iter()
            .find(|m| m.external_id.as_deref() == Some("wamid.TEST-SENT-1"))
            .unwrap()
            .status,
        MsgStatus::Delivered
    );
    assert_eq!(
        s.messages
            .iter()
            .find(|m| m.external_id.as_deref() == Some("wamid.TEST-SENT-2"))
            .unwrap()
            .status,
        MsgStatus::Failed
    );
}
#[tokio::test]
async fn replayed_message_has_no_reopen_or_executor_effects() {
    let (w, c) = first().await;
    terminal(&w, "lost", json!({"reason_key":"fiyat"})).await;
    let before = w.uow.snapshot().inbox;
    let mut d = meta("whatsapp_messages").remove(0);
    d.external_id = "replayed-envelope".into();
    put(&w, Some(c), Provider::Meta, d, 10).await;
    assert_eq!(run(&w).await.failed, 0);
    let after = w.uow.snapshot().inbox;
    assert_eq!(before.journeys, after.journeys);
    assert_eq!(before.conversations, after.conversations);
    assert_eq!(before.events, after.events);
    assert_eq!(before.messages, after.messages);
}
#[tokio::test]
async fn receiving_workspaces_consume_without_strategy_but_suspended_waits() {
    use jt_tenancy::WorkspaceStatus;
    for (status, count) in [
        (WorkspaceStatus::Active, 1),
        (WorkspaceStatus::PendingPayment, 1),
        (WorkspaceStatus::Suspended, 0),
    ] {
        let w = world().await;
        let c = cap(&w, "sms_line").await;
        put(
            &w,
            Some(c),
            Provider::Netgsm,
            netgsm("mo_object", NetgsmPurpose::Mo).remove(0),
            0,
        )
        .await;
        let mut r = w.uow.platform().await.unwrap();
        r.workspace_set_status(
            w.ws,
            status,
            "test status transition",
            &jt_ledger::Actor::System {
                component: "test".into(),
            },
        )
        .await
        .unwrap();
        r.commit().await.unwrap();
        assert_eq!(run(&w).await.changed, count);
        assert_eq!(w.uow.snapshot().inbox.messages.len(), count as usize);
    }
}
#[tokio::test]
async fn failed_first_page_does_not_starve_next_page() {
    let w = world().await;
    let c = cap(&w, "sms_line").await;
    let draft = netgsm("mo_object", NetgsmPurpose::Mo).remove(0);
    for i in 0..101 {
        let mut d = draft.clone();
        d.external_id = format!("page:{i}");
        if i < 100 {
            d.payload["from"] = json!("invalid");
        }
        put(&w, Some(c), Provider::Netgsm, d, i).await;
    }
    let report = run(&w).await;
    assert_eq!(report.failed, 100);
    assert_eq!(report.changed, 1);
    assert_eq!(report.touched, 101);
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 1);
}

#[tokio::test]
async fn partial_call_activity_is_idempotent_across_consumer_versions() {
    use jt_app::ports::inbox::ConsumptionOutcome;
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let drafts = netgsm("events", NetgsmPurpose::Events);
    let id = put(&w, Some(c), Provider::Netgsm, drafts[0].clone(), 0).await;
    assert_eq!(run(&w).await.failed, 0);
    assert!(
        w.uow
            .snapshot()
            .inbox
            .consumption
            .iter()
            .any(|row| row.consumer == "inbox.pbx_activity" && row.event_id == id)
    );
    let conv = w.uow.snapshot().inbox.conversations[0].clone();
    let id = put(&w, Some(c), Provider::Netgsm, drafts[1].clone(), 1).await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    // A previous consumer version already applied this Answer, then a user closed the conversation.
    for consumer in ["inbox@0", "inbox.pbx_activity"] {
        assert!(r.consumption().try_claim(consumer, id).await.unwrap());
        r.consumption()
            .record(
                consumer,
                id,
                ConsumptionOutcome {
                    consumed_at: w.owner_ctx.now,
                    outcome: "consumed".into(),
                },
            )
            .await
            .unwrap();
    }
    r.conversations()
        .update_state(conv.id, ConvState::Closed, None)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let before = w.uow.snapshot().inbox.conversations;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(w.uow.snapshot().inbox.conversations, before);
}

#[tokio::test]
async fn call_on_lost_journey_raises_reopen_question() {
    let w = world().await;
    // `work.pending` lists inbox work in an active workspace.
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    let c = cap(&w, "netgsm_pbx").await;
    let drafts = netgsm("events", NetgsmPurpose::Events);
    put(&w, Some(c), Provider::Netgsm, drafts[0].clone(), 0).await;
    assert_eq!(run(&w).await.failed, 0);
    terminal(&w, "lost", json!({"reason_key":"fiyat"})).await;
    // A person closed the conversation; the journey is lost.
    w.uow.edit(|s| {
        for conv in &mut s.inbox.conversations {
            conv.state = ConvState::Closed;
        }
    });
    let before = w.uow.snapshot().inbox;
    for (i, d) in drafts.into_iter().enumerate().skip(1).take(2) {
        put(&w, Some(c), Provider::Netgsm, d, i as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let after = w.uow.snapshot().inbox;
    // Reopening is a person's decision: no call is applied to the lost journey.
    assert_eq!(after.journeys, before.journeys);
    assert_eq!(after.events, before.events);
    // But the call is not dropped in silence: the conversation is ours again, which on a lost
    // journey is a reopen question for an owner or manager.
    assert_eq!(after.conversations[0].state, ConvState::Ours);
    assert!(
        after
            .consumption
            .iter()
            .filter(|row| row.consumer == "inbox@2")
            .rev()
            .take(2)
            .all(|row| row.outcome.as_ref().unwrap().outcome == "consumed")
    );
    // The conversation's executor is the agent: the agent sees the question.
    let agent = w.agent(&["workspace.read", "inbox.work"]).await;
    let pending = jt_app::usecases::work::pending(&w.deps, &agent)
        .await
        .unwrap();
    assert!(
        pending.items.iter().any(|i| matches!(
            i.kind,
            jt_app::usecases::work::WorkKind::ReopenQuestion { .. }
        )),
        "{:?}",
        pending.items
    );
}

#[tokio::test]
async fn inbound_records_the_exact_sender_for_reply_routing() {
    let (w, _) = first().await;
    let s = w.uow.snapshot().inbox;
    let conv = &s.conversations[0];
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let metadata = r.conversations().send_state(conv.id).await.unwrap();
    let identity = r
        .identities()
        .list(conv.person_id)
        .await
        .unwrap()
        .into_iter()
        .find(|i| i.value_normalized == "+905551111111")
        .unwrap();
    assert_eq!(metadata.last_inbound_identity_id, Some(identity.id));
    assert_eq!(s.message_senders.get(&s.messages[0].id), Some(&identity.id));
}

#[tokio::test]
async fn last_inbound_identity_follows_latest_sender_not_processing_order() {
    use jt_app::usecases::inbox::people;
    let (w, cap) = first().await;
    let conv = w.uow.snapshot().inbox.conversations[0].clone();
    people::add_identity(
        &w.deps,
        &w.owner_ctx,
        conv.person_id,
        people::IdentityInput {
            channel: IdentityChannel::Phone,
            value: "0555 222 22 22".into(),
            capability_id: Some(cap),
        },
    )
    .await
    .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let identities = r.identities().list(conv.person_id).await.unwrap();
    let sender = |number: &str| {
        identities
            .iter()
            .find(|i| i.value_normalized == number)
            .unwrap()
            .id
    };
    let first_sender = sender("+905551111111");
    let second_sender = sender("+905552222222");
    drop(r);

    let drafts = meta("whatsapp_messages");
    // A newer second sender, an older first-sender message arriving late, then a newer first sender.
    for (index, tick, message_sender, latest_sender) in [
        (1, 2, second_sender, second_sender),
        (2, 1, first_sender, second_sender),
        (3, 3, first_sender, first_sender),
    ] {
        let draft = drafts[index].clone();
        let external_id = draft.external_id.clone();
        put(&w, Some(cap), Provider::Meta, draft, tick).await;
        assert_eq!(run(&w).await.failed, 0);
        let state = w.uow.snapshot().inbox;
        assert_eq!(state.people.len(), 1);
        assert_eq!(state.conversations.len(), 1);
        let message = state
            .messages
            .iter()
            .find(|m| m.external_id.as_deref() == Some(&external_id))
            .unwrap();
        assert_eq!(
            state.message_senders.get(&message.id),
            Some(&message_sender)
        );
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        assert_eq!(
            r.conversations()
                .send_state(conv.id)
                .await
                .unwrap()
                .last_inbound_identity_id,
            Some(latest_sender)
        );
    }
    let before = w.uow.snapshot().inbox;
    // A fresh envelope cannot make a replay of the second sender's message the latest inbound.
    let mut replay = drafts[1].clone();
    replay.external_id = "sender-replay-envelope".into();
    put(&w, Some(cap), Provider::Meta, replay, 99).await;
    assert_eq!(run(&w).await.failed, 0);
    let after = w.uow.snapshot().inbox;
    assert_eq!(after.conversations, before.conversations);
    assert_eq!(after.message_senders, before.message_senders);
    assert_eq!(
        after.conversation_send_states,
        before.conversation_send_states
    );
}

#[tokio::test]
async fn unsupported_capability_payload_is_deferred_without_a_person() {
    let w = world().await;
    let c = cap(&w, "mailbox").await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        0,
    )
    .await;
    let report = run(&w).await;
    assert_eq!(report.failed, 0);
    assert_eq!(report.skipped, 1);
    assert!(w.uow.snapshot().inbox.people.is_empty());
    assert_eq!(
        w.uow.snapshot().inbox.consumption[0]
            .outcome
            .as_ref()
            .unwrap()
            .outcome,
        "deferred"
    );
}
#[tokio::test]
async fn orphan_echo_defers_without_inventing_an_inbound_reply_window() {
    let w = world().await;
    let c = cap(&w, "messenger").await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        meta("messenger_messaging").remove(1),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert!(s.conversations.is_empty());
    assert!(s.people.is_empty());
    assert_eq!(
        s.consumption[0].outcome.as_ref().unwrap().outcome,
        "deferred"
    );
}

#[tokio::test]
async fn newer_page_routes_messages_to_live_messaging_sibling() {
    for (page_kind, messaging_kind, file) in [
        ("facebook_page", "messenger", "messenger_messaging"),
        ("instagram", "instagram_dm", "instagram_messaging"),
    ] {
        let w = world().await;
        let messaging = cap(&w, messaging_kind).await;
        let page = cap(&w, page_kind).await;
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        for id in [messaging, page] {
            let mut c = r.capabilities().lock(id).await.unwrap().unwrap();
            c.external_id = Some("shared-account".into());
            c.status = jt_capability::StoredStatus::Verified;
            c.last_verified_at = Some(w.owner_ctx.now);
            r.capabilities().update(c).await.unwrap();
        }
        r.commit().await.unwrap();
        put(&w, Some(page), Provider::Meta, meta(file).remove(0), 0).await;
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.messages.len(), 1);
        assert_eq!(s.conversations[0].capability_id, messaging);
        assert!(
            s.identities[0]
                .value_normalized
                .starts_with("shared-account:")
        );
    }
}

#[tokio::test]
async fn batched_unanswered_call_correlates_siblings_after_hangup_id() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let drafts = netgsm("events", NetgsmPurpose::Events);
    // store_all sorts provider ids: hangup is allocated before inbound_call, at the same time.
    for index in [2, 0] {
        put(&w, Some(c), Provider::Netgsm, drafts[index].clone(), 0).await;
    }
    let report = run(&w).await;
    assert_eq!(report.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.events.len(), 1);
    assert_eq!(
        s.events[0].kind,
        JourneyEventKind::CallMade { connected: false }
    );
    assert_eq!(s.journeys[0].unreachable_attempts, 1);
}

#[tokio::test]
async fn an_unanswered_call_that_came_in_leaves_the_caller_on_the_missed_call_queue() {
    use jt_app::usecases::calls::{inbound, queue};
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    queue::queue_set(
        &w.deps,
        &w.owner_ctx,
        serde_json::from_value(
            json!({ "key": "missed", "name": "Missed calls", "purpose": "callback" }),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    inbound::inbound_set(
        &w.deps,
        &w.owner_ctx,
        serde_json::from_value(json!({ "active": true, "missed_queue": "missed" })).unwrap(),
    )
    .await
    .unwrap();
    let drafts = netgsm("events", NetgsmPurpose::Events);
    for index in [2, 0] {
        put(&w, Some(c), Provider::Netgsm, drafts[index].clone(), 0).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    assert_eq!(s.calls.queue_items.len(), 1);
    let item = &s.calls.queue_items[0];
    assert_eq!(item.queue, "missed");
    assert_eq!(item.person_id, s.inbox.people[0].id);
    assert_eq!(item.note.as_deref(), Some("inbound:unanswered"));
}

#[tokio::test]
async fn delayed_occurrence_preserves_reply_window_and_latest_sender() {
    use jt_app::usecases::inbox::people;
    let (w, c) = first().await;
    let conv = w.uow.snapshot().inbox.conversations[0].clone();
    people::add_identity(
        &w.deps,
        &w.owner_ctx,
        conv.person_id,
        people::IdentityInput {
            channel: IdentityChannel::Phone,
            value: "0555 222 22 22".into(),
            capability_id: Some(c),
        },
    )
    .await
    .unwrap();
    let before = w.uow.snapshot().inbox;
    let old_at = w.owner_ctx.now - Duration::hours(48);
    let mut old = meta("whatsapp_messages").remove(1);
    old.payload["occurred_at"] = json!(
        old_at
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    );
    put(&w, Some(c), Provider::Meta, old, 30).await;
    assert_eq!(run(&w).await.failed, 0);
    let after = w.uow.snapshot().inbox;
    assert_eq!(after.conversations[0].last_inbound_at, conv.last_inbound_at);
    assert_eq!(
        after.conversation_send_states[&conv.id].last_inbound_identity_id,
        before.conversation_send_states[&conv.id].last_inbound_identity_id
    );
    assert!(after.messages.iter().any(|m| m.at == old_at));

    // A first contact delivered two days late must also retain its expired activity window.
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let mut old = meta("whatsapp_messages").remove(0);
    old.payload["occurred_at"] = json!(
        old_at
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    );
    put(&w, Some(c), Provider::Meta, old, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    let conv = w.uow.snapshot().inbox.conversations[0].clone();
    assert_eq!(conv.last_inbound_at, Some(old_at));
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    w.approve_strategy().await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut capability = r.capabilities().lock(c).await.unwrap().unwrap();
    capability.status = jt_capability::StoredStatus::Verified;
    capability.last_verified_at = Some(w.owner_ctx.now);
    r.capabilities().update(capability).await.unwrap();
    r.capabilities()
        .set_sealed(c, Some(vec![1]), w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let error = jt_app::usecases::inbox::replies::reply(
        &w.deps,
        &w.owner_ctx,
        conv.id,
        serde_json::from_value(json!({"text":"Late reply", "intent":"reply"})).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.message, "reply_window_closed");
    assert!(w.uow.snapshot().inbox.outbox.is_empty());
}

#[tokio::test]
async fn future_or_invalid_occurrence_falls_back_to_receipt_time() {
    for occurrence in [json!("invalid"), json!("2999-01-01T00:00:00Z")] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        let mut draft = meta("whatsapp_messages").remove(0);
        draft.payload["occurred_at"] = occurrence;
        put(&w, Some(c), Provider::Meta, draft, 0).await;
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.messages[0].at, w.owner_ctx.now);
        assert_eq!(s.conversations[0].last_inbound_at, Some(w.owner_ctx.now));
    }
}

async fn echo_receipt_order(echo_first: bool, delivery_first: bool, timeout: bool) {
    use jt_app::{
        ports::connectors::SendReceipt,
        usecases::inbox::{consumer, replies},
    };
    use jt_testkit::fakes::{ScriptedConnector, ScriptedRegistry};
    use std::sync::Arc;
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    w.approve_strategy().await;
    let c = cap(&w, "messenger").await;
    let cred = jt_connector::Credential::PageToken {
        page_id: c.to_string(),
        token: "test".into(),
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut capability = r.capabilities().lock(c).await.unwrap().unwrap();
    capability.status = jt_capability::StoredStatus::Verified;
    capability.last_verified_at = Some(w.owner_ctx.now);
    r.capabilities().update(capability).await.unwrap();
    r.capabilities()
        .set_sealed(c, Some(sealed), w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    put(
        &w,
        Some(c),
        Provider::Meta,
        meta("messenger_messaging").remove(0),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let conv = w.uow.snapshot().inbox.conversations[0].id;
    let connector = Arc::new(ScriptedConnector::new(Provider::Meta));
    connector.push_send_text(if timeout {
        Err(jt_connector::ConnectorError::unknown("test timeout"))
    } else {
        Ok(SendReceipt {
            provider_id: "m_TEST-ECHO-1".into(),
            cost_minor: Some(3),
        })
    });
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(connector.clone()));
    if echo_first {
        put(
            &w,
            Some(c),
            Provider::Meta,
            meta("messenger_messaging").remove(1),
            1,
        )
        .await;
        if delivery_first {
            let delivery = meta("messenger_messaging")
                .into_iter()
                .find(|d| d.kind == EventKind::Status && d.payload["mid"] == "m_TEST-ECHO-1")
                .unwrap();
            put(&w, Some(c), Provider::Meta, delivery, 2).await;
        }
        let deps = w.deps.clone();
        let ws = w.ws;
        let now = w.owner_ctx.now + Duration::minutes(1);
        connector.push_send_hook(move || async move {
            assert_eq!(consumer::consume_workspace(&deps, ws, now).await.failed, 0);
        });
    }
    let result = replies::reply(
        &w.deps,
        &w.owner_ctx,
        conv,
        serde_json::from_value(json!({"text":"Hoş geldiniz","intent":"reply"})).unwrap(),
    )
    .await
    .unwrap();
    let expected_outbox = if timeout { "unknown" } else { "sent" };
    assert_eq!(result.state, expected_outbox);
    if !echo_first {
        put(
            &w,
            Some(c),
            Provider::Meta,
            meta("messenger_messaging").remove(1),
            1,
        )
        .await;
        assert_eq!(run(&w).await.failed, 0);
    }
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.messages.len(), 2);
    let sent = s
        .messages
        .iter()
        .find(|m| m.id == result.message_id)
        .unwrap();
    assert_eq!(sent.author, Author::Human(w.owner));
    assert_eq!(sent.external_id.as_deref(), Some("m_TEST-ECHO-1"));
    assert_eq!(sent.cost_minor, if timeout { None } else { Some(3) });
    assert_eq!(
        sent.status,
        if delivery_first {
            MsgStatus::Delivered
        } else {
            MsgStatus::Sent
        }
    );
    assert_eq!(s.outbox[0].state, expected_outbox);
}
#[tokio::test]
async fn echo_before_receipt_attaches_to_original_outbound() {
    echo_receipt_order(true, false, false).await;
}
#[tokio::test]
async fn receipt_before_echo_preserves_original_outbound() {
    echo_receipt_order(false, false, false).await;
}

#[tokio::test]
async fn message_lookup_and_echo_binding_contract() {
    jt_testkit::inbox_contract::message_receipt_lookup_and_echo_binding(std::sync::Arc::new(
        jt_testkit::fakes::InMemoryUow::default(),
    ))
    .await;
}

#[tokio::test]
async fn sibling_resolution_rejects_missing_retired_and_other_account() {
    for variant in ["missing", "retired", "other_account"] {
        let w = world().await;
        let page = cap(&w, "facebook_page").await;
        if variant != "missing" {
            let messenger = cap(&w, "messenger").await;
            let mut r = w.uow.tenant(w.ws).await.unwrap();
            let mut c = r.capabilities().lock(messenger).await.unwrap().unwrap();
            if variant == "retired" {
                c.external_id = Some(page.to_string());
                c.status = jt_capability::StoredStatus::Retired;
            }
            r.capabilities().update(c).await.unwrap();
            r.commit().await.unwrap();
        }
        put(
            &w,
            Some(page),
            Provider::Meta,
            meta("messenger_messaging").remove(0),
            0,
        )
        .await;
        assert_eq!(run(&w).await.skipped, 1, "{variant}");
        assert!(w.uow.snapshot().inbox.people.is_empty(), "{variant}");
    }
}

#[tokio::test]
async fn occurrence_future_skew_is_bounded_at_five_minutes() {
    for (seconds, accepted) in [(300, true), (301, false)] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        let mut draft = meta("whatsapp_messages").remove(0);
        let occurred = w.owner_ctx.now + Duration::seconds(seconds);
        draft.payload["occurred_at"] = json!(
            occurred
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap()
        );
        put(&w, Some(c), Provider::Meta, draft, 0).await;
        assert_eq!(run(&w).await.failed, 0);
        let expected = if accepted { occurred } else { w.owner_ctx.now };
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.messages[0].at, expected);
        assert_eq!(s.conversations[0].last_inbound_at, Some(expected));
    }
}

#[tokio::test]
async fn echo_and_delivery_before_receipt_preserve_delivery_status() {
    echo_receipt_order(true, true, false).await;
}

#[tokio::test]
async fn echo_and_delivery_before_timeout_preserve_delivery_status() {
    echo_receipt_order(true, true, true).await;
}

#[tokio::test]
async fn unanswered_pbx_call_uses_workspace_threshold() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut policy = r.workspace_policy().get().await.unwrap();
    policy.inbox.unreachable_threshold = 1;
    r.workspace_policy()
        .set(policy, w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    for (i, d) in netgsm("events", NetgsmPurpose::Events)
        .into_iter()
        .take(3)
        .enumerate()
    {
        if i != 1 {
            put(&w, Some(c), Provider::Netgsm, d, i as i64).await;
        }
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.journeys[0].status, JourneyStatus::Unreachable);
    assert_eq!(s.inbox.journeys[0].unreachable_attempts, 1);
}

#[tokio::test]
async fn call_events_are_scoped_bounded_ordered_and_uncapped() {
    jt_testkit::inbox_contract::call_events_are_scoped_bounded_ordered_and_uncapped(
        std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new()),
    )
    .await;
}

#[tokio::test]
async fn email_matches_normalized_identity() {
    let w = world().await;
    let c = cap(&w, "mailbox").await;
    for (n, sender) in ["ADA@Example.com", "ada@example.com"].iter().enumerate() {
        put(&w, Some(c), Provider::Mail, InboundEventDraft {
            external_id: format!("imap:account:INBOX:1:{n}"),
            kind: EventKind::Message,
            payload: json!({"from":sender,"to":["support@example.com"],"subject":"Help","text":"Hello","message_id":format!("<in-{n}@example.com>")}),
            occurred_at: None,
        }, n as i64).await;
    }
    let report = run(&w).await;
    assert_eq!(report.failed, 0);
    assert_eq!(report.changed, 2);
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.people.len(), 1);
    assert_eq!(s.inbox.identities[0].value_normalized, "ada@example.com");
    assert_eq!(s.inbox.messages.len(), 2);
    assert_eq!(s.inbox.conversations.len(), 1);
    assert_eq!(run(&w).await.changed, 0);
}

/// A site's contact form writes from an address that reads no answer and names the customer's in
/// Reply-To: somebody waits for that one.
#[tokio::test]
async fn a_contact_forms_mail_is_owed_an_answer_and_a_sign_in_code_is_not() {
    let w = world().await;
    let c = cap(&w, "mailbox").await;
    for (n, (from, reply_to)) in [
        ("noreply@codes.example.com", None),
        ("noreply@site.example.com", Some("Ada <ada@example.com>")),
    ]
    .into_iter()
    .enumerate()
    {
        let draft = InboundEventDraft {
            external_id: format!("imap:account:INBOX:1:{n}"),
            kind: EventKind::Message,
            payload: json!({
                "from": from,
                "text": "Hello",
                "message_id": format!("<auto-{n}@example.com>"),
                "raw": {"reply_to": reply_to},
            }),
            occurred_at: None,
        };
        put(&w, Some(c), Provider::Mail, draft, n as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let agent = w.agent(&["inbox.work"]).await;
    let out = jt_app::usecases::inbox::context::pending(&w.deps, &agent)
        .await
        .unwrap();
    assert_eq!(out.ours.len(), 1);
    let people = w.uow.snapshot().inbox.identities;
    let owed = people.iter().find(|i| i.person_id == out.ours[0].person_id);
    assert_eq!(owed.unwrap().value_normalized, "noreply@site.example.com");
}

#[tokio::test]
async fn an_email_sender_is_named_by_their_from_display_name() {
    let w = world().await;
    let c = cap(&w, "mailbox").await;
    let raw = b"From: =?UTF-8?B?QXnFn2UgWcSxbG1heg==?= <ayse@example.com>\r\nTo: support@example.com\r\nMessage-ID: <named@example.com>\r\nSubject: Merhaba\r\n\r\nFiyat alabilir miyim?";
    let draft = jt_mail::parse_message("account", "INBOX", 42, 1, raw, false).unwrap();
    put(&w, Some(c), Provider::Mail, draft, 0).await;
    // A second address with no display name stays unnamed rather than borrowing anything.
    put(&w, Some(c), Provider::Mail, InboundEventDraft {
        external_id: "imap:account:INBOX:42:2".into(),
        kind: EventKind::Message,
        payload: json!({"from":"anon@example.com","name":null,"text":"Hello","message_id":"<anon@example.com>"}),
        occurred_at: None,
    }, 1).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    let mut names: Vec<_> = s
        .inbox
        .people
        .iter()
        .map(|p| p.display_name.clone())
        .collect();
    names.sort();
    assert_eq!(names, vec![String::new(), "Ayşe Yılmaz".to_owned()]);
}

#[tokio::test]
async fn iys_hook_and_bounce_use_adapter_fixtures() {
    let mut w = world().await;
    w.owner_ctx.now += Duration::days(2);
    let c = cap(&w, "sms_line").await;
    let p=jt_app::usecases::inbox::people::create(&w.deps,&w.owner_ctx,serde_json::from_value(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"+905000000061"},{"channel":"email","value":"ada@example.com"}],"source":"form"})).unwrap()).await.unwrap().person;
    let mut draft = netgsm("iys", NetgsmPurpose::Iys).remove(0);
    draft.payload["occurred_at"] = json!(
        draft
            .occurred_at
            .unwrap()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    );
    let id = put(&w, Some(c), Provider::Netgsm, draft, 0).await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.consumption().try_claim("inbox@1", id).await.unwrap();
    r.consumption()
        .record(
            "inbox@1",
            id,
            jt_app::ports::inbox::ConsumptionOutcome {
                consumed_at: w.owner_ctx.now,
                outcome: "deferred".into(),
            },
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    assert_eq!(run(&w).await.changed, 1);
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let rows = r.consents().list(p.id).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, ConsentKind::Explicit);
    assert_eq!(rows[0].sync_state, SyncState::Sent);
    drop(r);
    let mail = cap(&w, "mailbox").await;
    let raw = include_bytes!("../../adapters/jt_mail/tests/fixtures/withdrawal.eml");
    let draft = jt_mail::parse_message("account", "INBOX", 42, 1, raw, false).unwrap();
    // Fixture sender is retained: create exactly the identity produced by the adapter.
    jt_app::usecases::inbox::people::add_identity(
        &w.deps,
        &w.owner_ctx,
        p.id,
        serde_json::from_value(json!({"channel":"email","value":draft.payload["from"]})).unwrap(),
    )
    .await
    .unwrap();
    put(&w, Some(mail), Provider::Mail, draft, 1).await;
    assert_eq!(run(&w).await.changed, 1);
    assert_eq!(run(&w).await.changed, 0);
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    assert!(
        r.consents()
            .list(p.id)
            .await
            .unwrap()
            .iter()
            .any(|c| c.kind == ConsentKind::Withdrawn && c.channel == Channel::Email)
    );
    assert!(
        r.suppressions()
            .list(p.id)
            .await
            .unwrap()
            .iter()
            .any(|s| s.reason == SuppressionReason::Unsubscribe)
    );
}

#[tokio::test]
async fn whatsapp_number_is_the_newest_number_stored_with_the_user_id() {
    jt_testkit::inbox_contract::whatsapp_number_is_the_newest_number_stored_with_the_user_id(
        std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new()),
    )
    .await;
}

#[tokio::test]
async fn failing_consumption_is_due_again_by_its_age() {
    jt_testkit::inbox_contract::failing_consumption_is_due_again_by_its_age(std::sync::Arc::new(
        jt_testkit::fakes::InMemoryUow::new(),
    ))
    .await;
}

#[tokio::test]
async fn failing_consumption_is_given_up_after_a_week_and_three_failures() {
    jt_testkit::inbox_contract::failing_consumption_is_given_up_after_a_week_and_three_failures(
        std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new()),
    )
    .await;
}

#[tokio::test]
async fn releasing_failures_touches_only_failing_events() {
    jt_testkit::inbox_contract::releasing_failures_touches_only_failing_events(
        std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new()),
    )
    .await;
}

#[tokio::test]
async fn unprocessed_events_are_the_failing_and_abandoned() {
    jt_testkit::inbox_contract::unprocessed_events_are_the_failing_and_abandoned(
        std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new()),
    )
    .await;
}

#[tokio::test]
async fn mail_subject_is_the_newest_received_mail_of_the_capability() {
    jt_testkit::inbox_contract::mail_subject_is_the_newest_received_mail_of_the_capability(
        std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new()),
    )
    .await;
}

// ---------------------------------------------------------------------------------------------
// Deferred consumption is retried, then abandoned (C5); placed calls follow the PBX (V0-T3)
// ---------------------------------------------------------------------------------------------

async fn run_at(w: &World, at: time::OffsetDateTime) -> jobs::JobReport {
    jobs::run_inbox_consume(&w.deps, at).await
}

fn consumption_of(w: &World, id: InboundEventId) -> jt_testkit::fakes::StoredConsumption {
    w.uow
        .snapshot()
        .inbox
        .consumption
        .into_iter()
        .find(|c| c.consumer == "inbox@2" && c.event_id == id)
        .expect("a consumption row")
}

#[tokio::test]
async fn deferred_event_is_retried_with_backoff() {
    let w = world().await;
    let id = put(
        &w,
        None,
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        0,
    )
    .await;
    let t0 = w.owner_ctx.now + Duration::minutes(1);
    run_at(&w, t0).await;
    let row = consumption_of(&w, id);
    assert_eq!(row.outcome.as_ref().unwrap().outcome, "deferred");
    assert_eq!(
        (row.attempts, row.retry_at),
        (1, Some(t0 + Duration::hours(1)))
    );
    // Not due yet: left alone.
    run_at(&w, t0 + Duration::minutes(30)).await;
    assert_eq!(consumption_of(&w, id).attempts, 1);
    // Due: tried again and deferred again, now two hours on.
    let t1 = t0 + Duration::hours(1);
    run_at(&w, t1).await;
    let row = consumption_of(&w, id);
    assert_eq!(row.outcome.as_ref().unwrap().outcome, "deferred");
    assert_eq!(
        (row.attempts, row.retry_at),
        (2, Some(t1 + Duration::hours(2)))
    );
    // The backoff never exceeds a day.
    assert_eq!(
        jt_app::ports::inbox::deferral_due(t0, 30),
        t0 + Duration::hours(24)
    );
}

#[tokio::test]
async fn deferred_is_abandoned_after_seven_days() {
    let w = world().await;
    let id = put(
        &w,
        None,
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        0,
    )
    .await;
    run_at(&w, w.owner_ctx.now + Duration::minutes(1)).await;
    run_at(&w, w.owner_ctx.now + Duration::days(8)).await;
    let row = consumption_of(&w, id);
    assert_eq!(row.outcome.as_ref().unwrap().outcome, "abandoned");
    assert_eq!(row.retry_at, None);
    let abandoned = w.entries("inbox.event.abandoned");
    assert_eq!(abandoned.len(), 1);
    assert_eq!(
        abandoned[0].payload,
        json!({ "event_id": id, "state": "message" })
    );
    // Abandoned is final.
    run_at(&w, w.owner_ctx.now + Duration::days(9)).await;
    assert_eq!(w.entries("inbox.event.abandoned").len(), 1);
}

#[tokio::test]
async fn netgsm_event_attaches_after_capability_connects() {
    let w = world().await;
    // An SMS arrived while no SMS line was live: stored without a capability, deferred.
    let sms = netgsm("mo_object", NetgsmPurpose::Mo).remove(0);
    let id = put(&w, None, Provider::Netgsm, sms, 0).await;
    let t0 = w.owner_ctx.now + Duration::minutes(1);
    run_at(&w, t0).await;
    assert_eq!(consumption_of(&w, id).outcome.unwrap().outcome, "deferred");
    assert!(w.uow.snapshot().inbox.people.is_empty());
    // The line connects; within the hour the event is consumed through it.
    cap(&w, "sms_line").await;
    run_at(&w, t0 + Duration::hours(1)).await;
    assert_eq!(consumption_of(&w, id).outcome.unwrap().outcome, "consumed");
    assert_eq!(w.uow.snapshot().inbox.people.len(), 1);
}

#[tokio::test]
async fn voice_report_is_consumed_not_deferred() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let mut ids = Vec::new();
    for (i, d) in netgsm("voice_report", NetgsmPurpose::VoiceReport)
        .into_iter()
        .enumerate()
    {
        ids.push(put(&w, Some(c), Provider::Netgsm, d, i as i64).await);
    }
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(
        consumption_of(&w, ids[0]).outcome.unwrap().outcome,
        "consumed"
    );
    let reports = w.entries("inbox.netgsm_report");
    assert!(!reports.is_empty());
    assert_eq!(reports[0].payload["report"], "voice-report");
    assert!(
        w.uow.snapshot().inbox.events.is_empty(),
        "no journey effect"
    );
}

/// A rep's call placed through `pbx`, its PBX correlation id `crm`, as `calls.place` leaves it.
async fn placed_call(
    w: &World,
    pbx: CapabilityId,
    crm: &str,
    recording: bool,
) -> jt_app::ports::calls::CallId {
    use jt_app::ports::calls::*;
    let session = CallSession {
        id: CallId::new_v7(),
        workspace_id: w.ws,
        capability_id: pbx,
        direction: CallDirection::Outbound,
        purpose: CallPurpose::Service,
        person_id: None,
        journey_id: None,
        mode: CallMode::Human {
            rep_extension: "101".into(),
        },
        state: CallState::Dialing,
        plan: None,
        counterpart_e164: "+905000000051".into(),
        bridge_call_id: None,
        pbx_unique_id: None,
        crm_id: Some(crm.into()),
        agent_connection_id: None,
        placed_by: jt_ledger::Actor::Human { user_id: w.owner },
        started_at: w.owner_ctx.now,
        answered_at: None,
        ended_at: None,
        wrapped_at: None,
        review: None,
        end_cause: None,
        outcome: None,
        summary: None,
        duration_s: None,
        cost_minor: None,
        recording: if recording {
            RecordingState::Recording { file_ref: None }
        } else {
            RecordingState::Off
        },
        metrics: CallMetrics::default(),
        clock: TurnClock::default(),
        phrases: Default::default(),
        scenario: None,
        result: None,
        topic: None,
        fields: Default::default(),
        queue_item: None,
        incall: jt_calls::InCall::default(),
    };
    let id = session.id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.calls().insert(session, w.owner_ctx.now).await.unwrap();
    r.commit().await.unwrap();
    id
}

fn call_event(scenario: &str, extra: serde_json::Value) -> InboundEventDraft {
    let mut payload = json!({
        "scenario": scenario,
        "unique_id": "1700000000.301",
        "customer_num": "905000000051",
        "internal_num": "101",
    });
    for (k, v) in extra.as_object().unwrap() {
        payload[k] = v.clone();
    }
    InboundEventDraft {
        external_id: format!("netgsm-call:1700000000.301:{scenario}"),
        kind: EventKind::CallEvent,
        payload,
        occurred_at: None,
    }
}

fn session_of(w: &World, id: jt_app::ports::calls::CallId) -> jt_app::ports::calls::CallSession {
    w.uow
        .snapshot()
        .calls
        .sessions
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
}

#[tokio::test]
async fn hangup_event_ends_human_session() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let call = placed_call(&w, c, "crm-301", false).await;
    let answer = call_event("answer", json!({ "crm_id": "crm-301" }));
    put(&w, Some(c), Provider::Netgsm, answer, 5).await;
    let hangup = call_event("hangup", json!({ "crm_id": "crm-301", "duration_sec": 42 }));
    put(&w, Some(c), Provider::Netgsm, hangup, 50).await;
    assert_eq!(run(&w).await.failed, 0);
    let session = session_of(&w, call);
    assert_eq!(session.state, jt_app::ports::calls::CallState::Ended);
    assert_eq!(session.pbx_unique_id.as_deref(), Some("1700000000.301"));
    assert_eq!(
        session.answered_at,
        Some(w.owner_ctx.now + Duration::seconds(5))
    );
    assert_eq!(session.duration_s, Some(42));
    assert_eq!(
        session.end_cause,
        Some(jt_app::ports::calls::EndCause::CallerHangup)
    );
    // The journey heard of it once, connected.
    let events = w.uow.snapshot().inbox.events;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].kind,
        JourneyEventKind::CallMade { connected: true }
    );
}

#[tokio::test]
async fn cdr_event_backfills_session_duration_and_recording() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let call = placed_call(&w, c, "crm-302", true).await;
    let hangup = call_event("hangup", json!({ "crm_id": "crm-302" }));
    put(&w, Some(c), Provider::Netgsm, hangup, 30).await;
    // The call record carries no crm id: correlated by the PBX's call id the hangup taught.
    let record = call_event(
        "cdr",
        json!({ "duration_sec": 61, "recording": "https://dosya.example.invalid/kayit/301.wav" }),
    );
    put(&w, Some(c), Provider::Netgsm, record, 3600).await;
    let report = run_at(&w, w.owner_ctx.now + Duration::hours(2)).await;
    assert_eq!(report.failed, 0);
    let session = session_of(&w, call);
    assert_eq!(session.duration_s, Some(61));
    assert_eq!(
        session.recording,
        jt_app::ports::calls::RecordingState::Recording {
            file_ref: Some("https://dosya.example.invalid/kayit/301.wav".into())
        }
    );
    // A call record never adds a second journey event.
    let made = w
        .uow
        .snapshot()
        .inbox
        .events
        .iter()
        .filter(|e| matches!(e.kind, JourneyEventKind::CallMade { .. }))
        .count();
    assert_eq!(made, 1);
}

/// A polled call record of `unique_id`, begun `begun` seconds after the world's now.
fn polled_record(
    w: &World,
    unique_id: &str,
    begun: i64,
    extra: serde_json::Value,
) -> InboundEventDraft {
    let mut draft = call_event("cdr", json!({ "customer_num": null, "internal_num": null }));
    draft.external_id = format!("netgsm-call:{unique_id}:cdr");
    draft.payload["unique_id"] = json!(unique_id);
    for (k, v) in extra.as_object().unwrap() {
        draft.payload[k] = v.clone();
    }
    // As the webhook store writes a draft's own time.
    let at = w.owner_ctx.now + Duration::seconds(begun);
    draft.payload["occurred_at"] = json!(
        at.format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    );
    draft
}

#[tokio::test]
async fn a_call_nobody_pushed_an_event_for_ends_by_its_record() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let call = placed_call(&w, c, "crm-303", false).await;
    // Neither an incoming call from the same number, nor one to another number, nor one long
    // before is this call.
    for (id, begun, extra) in [
        (
            "9.1",
            5,
            json!({ "source": "05000000051", "direction": "inbound", "duration_sec": 9 }),
        ),
        (
            "9.2",
            5,
            json!({ "destination": "05000000052", "direction": "outbound" }),
        ),
        (
            "9.3",
            -600,
            json!({ "destination": "05000000051", "direction": "outbound" }),
        ),
    ] {
        let record = polled_record(&w, id, begun, extra);
        put(&w, Some(c), Provider::Netgsm, record, 60).await;
    }
    assert_eq!(
        run_at(&w, w.owner_ctx.now + Duration::minutes(2))
            .await
            .failed,
        0
    );
    assert_eq!(session_of(&w, call).pbx_unique_id, None);
    assert!(session_of(&w, call).state.is_live());

    let record = polled_record(
        &w,
        "9.4",
        5,
        json!({ "destination": "05000000051", "direction": "outbound", "duration_sec": 25 }),
    );
    put(&w, Some(c), Provider::Netgsm, record, 90).await;
    assert_eq!(
        run_at(&w, w.owner_ctx.now + Duration::minutes(3))
            .await
            .failed,
        0
    );
    let session = session_of(&w, call);
    assert_eq!(session.state, jt_app::ports::calls::CallState::Ended);
    assert_eq!(session.pbx_unique_id.as_deref(), Some("9.4"));
    assert_eq!(session.duration_s, Some(25));
    // The record's time is when the call began.
    let began = w.owner_ctx.now + Duration::seconds(5);
    assert_eq!(session.answered_at, Some(began));
    assert_eq!(session.ended_at, Some(began + Duration::seconds(25)));
}

#[tokio::test]
async fn a_missed_calls_record_ends_it_unanswered() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let call = placed_call(&w, c, "crm-304", false).await;
    let record = polled_record(
        &w,
        "9.5",
        2,
        json!({ "destination": "05000000051", "direction": "outbound", "duration_sec": 0, "status": "no_answer" }),
    );
    put(&w, Some(c), Provider::Netgsm, record, 60).await;
    assert_eq!(
        run_at(&w, w.owner_ctx.now + Duration::minutes(2))
            .await
            .failed,
        0
    );
    let session = session_of(&w, call);
    assert_eq!(
        session.end_cause,
        Some(jt_app::ports::calls::EndCause::NoAnswer)
    );
    assert_eq!(session.answered_at, None);
}

// ---------------------------------------------------------------------------------------------
// A number onboarded beside the WhatsApp Business app
// ---------------------------------------------------------------------------------------------

/// The event `n` of the WhatsApp Business app fixture: 0 an echo, 1 to 3 history messages, 4 the
/// chunk's progress, 5 a contact added, 6 a contact removed, 7 a refusal to share the history.
fn business_app(n: usize) -> InboundEventDraft {
    meta("whatsapp_business_app").remove(n)
}

/// A connected `whatsapp_cloud` capability whose asset names the business account `waba`.
async fn wa_cap(w: &World, waba: &str) -> CapabilityId {
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: "whatsapp_cloud".into(),
            name: "WhatsApp".into(),
            external_id: Some(CapabilityId::new_v7().to_string()),
            connector_public: json!({ "asset": { "waba_id": waba } }),
            ..Default::default()
        },
        w.owner_ctx.now - Duration::days(2),
    )
    .unwrap();
    cap.status = jt_capability::StoredStatus::Verified;
    cap.last_verified_at = Some(w.owner_ctx.now - Duration::days(1));
    let id = cap.id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities()
        .insert(cap, Some(b"sealed".to_vec()))
        .await
        .unwrap();
    r.commit().await.unwrap();
    id
}

#[tokio::test]
async fn business_app_history_is_filed_as_the_past_and_owes_nothing() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    for (tick, n) in [1, 2, 3, 4].into_iter().enumerate() {
        put(&w, Some(c), Provider::Meta, business_app(n), tick as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    // Two customers, each with a conversation nothing is owed in: open, no inbound activity.
    assert_eq!(s.inbox.people.len(), 2);
    assert_eq!(s.inbox.conversations.len(), 2);
    for c in &s.inbox.conversations {
        assert_eq!(c.state, ConvState::Open);
        assert_eq!(c.last_inbound_at, None);
    }
    // A new person starts its journey as every person does, but the past moves none of them.
    assert!(
        s.inbox.events.is_empty(),
        "the past reports nothing to a journey"
    );
    assert!(
        s.inbox
            .journeys
            .iter()
            .all(|j| j.status == JourneyStatus::New)
    );
    let filed: Vec<(&str, Direction, Author, &str)> = s
        .inbox
        .messages
        .iter()
        .map(|m| {
            (
                m.external_id.as_deref().unwrap(),
                m.direction,
                m.author,
                m.body.as_str(),
            )
        })
        .collect();
    assert_eq!(
        filed,
        [
            (
                "wamid.TEST-HIST-1",
                Direction::Inbound,
                Author::Customer,
                "Boyama setiniz var mı?"
            ),
            (
                "wamid.TEST-HIST-2",
                Direction::Outbound,
                Author::BusinessApp,
                "Evet, 450 TL."
            ),
            (
                "wamid.TEST-HIST-3",
                Direction::Inbound,
                Author::Customer,
                ""
            ),
        ]
    );
    // Nothing waits for an answer.
    let pending = jt_app::usecases::inbox::context::pending(&w.deps, &w.owner_ctx)
        .await
        .unwrap();
    assert!(pending.ours.is_empty() && pending.reopen_questions.is_empty());
    let progress = w.entries("inbox.whatsapp_history");
    assert_eq!(progress.len(), 1);
    assert_eq!(payload(&progress[0])["progress"], 55);

    // A live message of the same customer opens the conversation as any message does; its
    // history stays.
    let mut live = meta("whatsapp_messages").remove(0);
    live.payload["message"]["from"] = json!("905551111111");
    put(&w, Some(c), Provider::Meta, live, 10).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.messages.len(), 4);
    let conv = s
        .inbox
        .conversations
        .iter()
        .find(|c| c.last_inbound_at.is_some())
        .unwrap();
    assert_eq!(conv.state, ConvState::Ours);
}

/// A history message already filed (a live message of the same `wamid`) is not filed again.
#[tokio::test]
async fn a_history_message_already_filed_is_not_filed_again() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let mut live = meta("whatsapp_messages").remove(0);
    live.payload["message"]["id"] = json!("wamid.TEST-HIST-1");
    live.external_id = "wamid.TEST-HIST-1".into();
    put(&w, Some(c), Provider::Meta, live, 0).await;
    put(&w, Some(c), Provider::Meta, business_app(1), 1).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 1);
}

/// What the business sends from the app joins the thread as its own (`business_app`); newer than
/// the customer's last message, it answers it, so nothing is owed any more. A message Jeeta sent
/// itself is not filed twice.
#[tokio::test]
async fn a_phone_app_echo_answers_the_conversation_without_the_agent() {
    let (w, c) = first().await;
    assert_eq!(
        w.uow.snapshot().inbox.conversations[0].state,
        ConvState::Ours
    );
    put(&w, Some(c), Provider::Meta, business_app(0), 5).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    let sent = s
        .inbox
        .messages
        .iter()
        .find(|m| m.external_id.as_deref() == Some("wamid.TEST-ECHO-1"))
        .unwrap();
    assert_eq!(
        (sent.direction, sent.author, sent.body.as_str()),
        (
            Direction::Outbound,
            Author::BusinessApp,
            "Siparişiniz yarın kargoda."
        )
    );
    assert_eq!(sent.status, MsgStatus::Sent);
    assert_eq!(s.inbox.conversations.len(), 1);
    assert_eq!(s.inbox.conversations[0].state, ConvState::Theirs);
    assert_eq!(
        s.inbox.people.len(),
        1,
        "the echo's customer is the one who wrote"
    );

    // An echo of a message already filed (Jeeta's own send carries its wamid) adds nothing.
    let mut again = business_app(0);
    again.external_id = "wamid.TEST-ECHO-1-redelivered".into();
    put(&w, Some(c), Provider::Meta, again, 6).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.messages.len(), 2);
    // It went out to the customer like any other answer.
    let replies = s.flow.records.iter().filter(|(_, r)| r.kind == "reply");
    assert_eq!(replies.count(), 1);
}

/// When the business answers from the phone, what the customer was owed is settled: their
/// message no longer waits in `events.pending`, so no agent answers it after the owner did
/// (owner decision 2026-11-03: the conversation goes `theirs` and the agent stays out). An echo
/// older than the customer's message settles nothing.
#[tokio::test]
async fn a_phone_app_reply_settles_the_customers_pending_message() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let inbound = put(
        &w,
        Some(c),
        Provider::Meta,
        meta("whatsapp_messages").remove(0),
        10,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let processed = |w: &World| {
        w.uow
            .snapshot()
            .inbound_events
            .iter()
            .find(|e| e.event.id == inbound)
            .unwrap()
            .event
            .processed_at
    };
    assert_eq!(processed(&w), None);
    // An echo from before the customer wrote: nothing is settled, the reply is still owed.
    let mut earlier = business_app(0);
    earlier.external_id = "wamid.TEST-ECHO-EARLIER".into();
    earlier.payload["echo"]["id"] = json!("wamid.TEST-ECHO-EARLIER");
    put(&w, Some(c), Provider::Meta, earlier, 5).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(processed(&w), None);
    assert_eq!(
        w.uow.snapshot().inbox.conversations[0].state,
        ConvState::Ours
    );
    // The reply: the conversation is the customer's turn and their message is settled.
    put(&w, Some(c), Provider::Meta, business_app(0), 20).await;
    assert_eq!(run(&w).await.failed, 0);
    assert!(processed(&w).is_some());
    assert_eq!(
        w.uow.snapshot().inbox.conversations[0].state,
        ConvState::Theirs
    );
}

/// A phone-app echo is matched to what Jeeta sent by its `wamid` only: a send of Jeeta's still in
/// flight with the same text is not taken for it, and the echo is filed as the business's own.
#[tokio::test]
async fn a_phone_app_echo_is_matched_by_its_wamid_only() {
    use jt_app::ports::inbox::OutboxRow;
    let (w, c) = first().await;
    let conv = w.uow.snapshot().inbox.conversations[0].id;
    let now = w.owner_ctx.now;
    let sending = Message {
        id: MessageId::new_v7(),
        workspace_id: w.ws,
        conversation_id: conv,
        direction: Direction::Outbound,
        author: Author::Agent,
        body: "Siparişiniz yarın kargoda.".into(),
        external_id: None,
        status: MsgStatus::Queued,
        cost_minor: None,
        at: now,
    };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.messages().insert_if_new(sending.clone()).await.unwrap();
    r.outbox()
        .insert(OutboxRow {
            id: uuid::Uuid::now_v7(),
            workspace_id: w.ws,
            conversation_id: conv,
            message_id: sending.id,
            capability_id: c,
            intent: json!({}),
            expected_generation: 0,
            fence_snapshot: Some(json!({ "send_at": now.unix_timestamp_nanos().to_string() })),
            conversation_merged: false,
            state: "sending".into(),
            attempts: 0,
            last_error: None,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    put(&w, Some(c), Provider::Meta, business_app(0), 5).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    let ours = s
        .inbox
        .messages
        .iter()
        .find(|m| m.id == sending.id)
        .unwrap();
    assert_eq!(ours.external_id, None);
    let echo = s
        .inbox
        .messages
        .iter()
        .find(|m| m.external_id.as_deref() == Some("wamid.TEST-ECHO-1"))
        .expect("the echo is filed as its own message");
    assert_eq!(echo.author, Author::BusinessApp);
}

/// The app's contacts become people with their phone identity, named as the app names them; a
/// removal changes nobody.
#[tokio::test]
async fn business_app_contacts_become_people_and_a_removal_erases_nobody() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    put(&w, Some(c), Provider::Meta, business_app(6), 0).await;
    put(&w, Some(c), Provider::Meta, business_app(7), 1).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    assert_eq!(s.inbox.people.len(), 1);
    assert_eq!(s.inbox.people[0].display_name, "Ayşe Yılmaz");
    assert_eq!(s.inbox.people[0].first_touch.source, Source::Import);
    assert_eq!(s.inbox.identities.len(), 1);
    assert_eq!(s.inbox.identities[0].channel, IdentityChannel::Phone);
    assert!(s.inbox.conversations.is_empty());
    assert_eq!(w.entries("inbox.whatsapp_contact_removed").len(), 1);
    assert!(
        !serde_json::to_string(&w.entries("inbox.whatsapp_contact_removed"))
            .unwrap()
            .contains("905554444444")
    );
}

/// A disconnection of the business account asks every number of that account in the workspace
/// for a reconnection, with Meta's reason; another account's number, and an event that is not a
/// disconnection, change nothing.
#[tokio::test]
async fn an_account_disconnection_asks_for_a_reconnection() {
    let w = world().await;
    let first = wa_cap(&w, "4444444444").await;
    let second = wa_cap(&w, "4444444444").await;
    let other = wa_cap(&w, "9999999999").await;
    let updates = meta("whatsapp_account_update");
    put(&w, Some(first), Provider::Meta, updates[0].clone(), 0).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    let of = |id: CapabilityId| {
        s.capabilities
            .iter()
            .find(|c| c.capability.id == id)
            .unwrap()
            .capability
            .clone()
    };
    for id in [first, second] {
        let c = of(id);
        assert_eq!(c.status, jt_capability::StoredStatus::Unreachable);
        assert_eq!(c.connector_public["reconnect_required"], true);
        let reason = c.connector_public["health"]["reason"].as_str().unwrap();
        assert!(
            reason.contains("PARTNER_REMOVED") && reason.contains("ACCOUNT_DISCONNECTED"),
            "{reason}"
        );
    }
    assert_eq!(of(other).status, jt_capability::StoredStatus::Verified);
    assert_eq!(w.entries("connector.authorization_removed").len(), 2);

    // A reconnection event is not the inbox's: nothing changes.
    put(&w, Some(other), Provider::Meta, updates[2].clone(), 1).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot();
    let other = s
        .capabilities
        .iter()
        .find(|c| c.capability.id == other)
        .unwrap();
    assert_eq!(
        other.capability.status,
        jt_capability::StoredStatus::Verified
    );
}

// ---- A WhatsApp customer known by their business-scoped user id ----

const ADA_USER: &str = "TR.1000000000000000001";
const ADA_NUMBER: &str = "905551110001";
const BORA_USER: &str = "TR.1000000000000000002";

/// The WhatsApp `messages` webhook events of one change holding `contacts` and `messages`, as
/// the Meta adapter parses them and the webhook stores them (with `occurred_at`).
fn whatsapp(contacts: serde_json::Value, messages: serde_json::Value) -> Vec<InboundEventDraft> {
    let body = json!({
        "object": "whatsapp_business_account",
        "entry": [{"id": "4444444444", "changes": [{"field": "messages", "value": {
            "messaging_product": "whatsapp",
            "metadata": {"display_phone_number": "905550000000", "phone_number_id": "5555555555"},
            "contacts": contacts,
            "messages": messages,
        }}]}],
    });
    jt_meta::webhook::parse(body.to_string().as_bytes())
        .unwrap()
        .into_iter()
        .map(|p| {
            let mut event = p.event;
            if let Some(at) = event.occurred_at {
                event.payload["occurred_at"] = json!(
                    at.format(&time::format_description::well_known::Rfc3339)
                        .unwrap()
                );
            }
            event
        })
        .collect()
}

/// A customer's text message, with or without their number (`from`) and their user id.
fn text_message(id: &str, number: Option<&str>, user: Option<&str>, at: u32) -> serde_json::Value {
    let mut m = json!({"id": id, "timestamp": at.to_string(), "type": "text",
        "text": {"body": format!("Message {id}")}});
    if let Some(n) = number {
        m["from"] = json!(n);
    }
    if let Some(u) = user {
        m["from_user_id"] = json!(u);
    }
    m
}

/// A customer's contact: their profile name and username, with or without their number and
/// their user id.
fn contact_of(name: &str, number: Option<&str>, user: Option<&str>) -> serde_json::Value {
    let mut c = json!({"profile": {"name": name, "username": format!("{name}.test")}});
    if let Some(n) = number {
        c["wa_id"] = json!(n);
    }
    if let Some(u) = user {
        c["user_id"] = json!(u);
    }
    c
}

fn identities_of(w: &World, person: PersonId) -> Vec<(IdentityChannel, String)> {
    w.uow
        .snapshot()
        .inbox
        .identities
        .into_iter()
        .filter(|i| i.person_id == person && i.active)
        .map(|i| (i.channel, i.value_normalized))
        .collect()
}

/// The exact shape of a customer who writes with a username, without their number: the contact
/// has a profile name, a username and a user id, the message `from_user_id` and no `from`. It is
/// that customer's message: a person by their user id, named by their profile, a conversation,
/// the message, its consumption settled.
#[tokio::test]
async fn a_message_without_a_number_is_its_customer_s() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let draft = whatsapp(
        json!([contact_of("Test Ada", None, Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-ID-ONLY-1",
            None,
            Some(ADA_USER),
            1790000000
        )]),
    )
    .remove(0);
    assert_eq!(draft.payload["contact"]["user_id"], ADA_USER);
    let id = put(&w, Some(c), Provider::Meta, draft, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("consumed".into())
    );
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1);
    assert_eq!(s.people[0].display_name, "Test Ada");
    assert_eq!(
        identities_of(&w, s.people[0].id),
        vec![(IdentityChannel::WhatsAppUser, ADA_USER.to_owned())]
    );
    assert_eq!(s.conversations.len(), 1);
    assert_eq!(s.messages.len(), 1);
    assert_eq!(s.messages[0].body, "Message wamid.TEST-ID-ONLY-1");
    let sender = s.message_senders[&s.messages[0].id];
    assert_eq!(
        s.conversation_send_states[&s.conversations[0].id].last_inbound_identity_id,
        Some(sender)
    );
}

/// Two customers without a number in one batch each keep their own contact, whatever the order
/// of the contacts; a message whose sender has no contact takes none.
#[tokio::test]
async fn a_batch_of_number_less_senders_pairs_each_with_its_own_contact() {
    let events = whatsapp(
        json!([
            contact_of("Test Bora", None, Some(BORA_USER)),
            contact_of("Test Ada", None, Some(ADA_USER)),
        ]),
        json!([
            text_message("wamid.TEST-BATCH-1", None, Some(ADA_USER), 1790000000),
            text_message("wamid.TEST-BATCH-2", None, Some(BORA_USER), 1790000001),
            text_message(
                "wamid.TEST-BATCH-3",
                None,
                Some("TR.1000000000000000003"),
                1790000002
            ),
        ]),
    );
    assert_eq!(events[0].payload["contact"]["profile"]["name"], "Test Ada");
    assert_eq!(events[1].payload["contact"]["profile"]["name"], "Test Bora");
    assert!(events[2].payload["contact"].is_null());
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    for (n, draft) in events.into_iter().enumerate() {
        put(&w, Some(c), Provider::Meta, draft, n as i64).await;
    }
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 3);
    assert_eq!(s.conversations.len(), 3);
    let mut names: Vec<_> = s.people.iter().map(|p| p.display_name.clone()).collect();
    names.sort();
    assert_eq!(names, ["", "Test Ada", "Test Bora"]);
}

/// A customer known by both their number and their user id is one person and one conversation,
/// in either order of arrival: the message with both links them.
#[tokio::test]
async fn number_and_user_id_are_one_customer_in_either_order() {
    for number_first in [true, false] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        let both = whatsapp(
            json!([contact_of("Test Ada", Some(ADA_NUMBER), Some(ADA_USER))]),
            json!([text_message(
                "wamid.TEST-BOTH-1",
                Some(ADA_NUMBER),
                Some(ADA_USER),
                1790000000
            )]),
        )
        .remove(0);
        let only = whatsapp(
            json!([contact_of("Test Ada", None, Some(ADA_USER))]),
            json!([text_message(
                "wamid.TEST-ONLY-1",
                None,
                Some(ADA_USER),
                1790000001
            )]),
        )
        .remove(0);
        let (first, second) = if number_first {
            (both, only)
        } else {
            (only, both)
        };
        put(&w, Some(c), Provider::Meta, first, 0).await;
        assert_eq!(run(&w).await.failed, 0);
        put(&w, Some(c), Provider::Meta, second, 1).await;
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.people.len(), 1, "number first: {number_first}");
        assert_eq!(s.conversations.len(), 1, "number first: {number_first}");
        assert_eq!(s.messages.len(), 2);
        let mut ids = identities_of(&w, s.people[0].id);
        ids.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(
            ids,
            vec![
                (IdentityChannel::Phone, format!("+{ADA_NUMBER}")),
                (IdentityChannel::WhatsAppUser, ADA_USER.to_owned()),
            ]
        );
    }
}

/// When the number and the user id already belong to two people, the message is the number's
/// person's and a merge is suggested; nothing is taken from the other person.
#[tokio::test]
async fn a_number_and_a_user_id_of_two_people_suggest_a_merge() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    // First met by number only (an event without the user id), then by user id only.
    for (n, draft) in [
        whatsapp(
            json!([contact_of("Test Ada", Some(ADA_NUMBER), None)]),
            json!([text_message(
                "wamid.TEST-SPLIT-1",
                Some(ADA_NUMBER),
                None,
                1790000000
            )]),
        ),
        whatsapp(
            json!([contact_of("Test Ada", None, Some(ADA_USER))]),
            json!([text_message(
                "wamid.TEST-SPLIT-2",
                None,
                Some(ADA_USER),
                1790000001
            )]),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        put(
            &w,
            Some(c),
            Provider::Meta,
            draft.into_iter().next().unwrap(),
            n as i64,
        )
        .await;
        assert_eq!(run(&w).await.failed, 0);
    }
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 2);
    let by_number = s
        .identities
        .iter()
        .find(|i| i.channel == IdentityChannel::Phone)
        .unwrap()
        .person_id;
    let by_user = s
        .identities
        .iter()
        .find(|i| i.channel == IdentityChannel::WhatsAppUser)
        .unwrap()
        .person_id;
    assert_ne!(by_number, by_user);
    let both = whatsapp(
        json!([contact_of("Test Ada", Some(ADA_NUMBER), Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-SPLIT-3",
            Some(ADA_NUMBER),
            Some(ADA_USER),
            1790000002
        )]),
    )
    .remove(0);
    let id = put(&w, Some(c), Provider::Meta, both, 2).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("consumed".into())
    );
    let s = w.uow.snapshot().inbox;
    let message = s
        .messages
        .iter()
        .find(|m| m.external_id.as_deref() == Some("wamid.TEST-SPLIT-3"))
        .unwrap();
    let conversation = s
        .conversations
        .iter()
        .find(|c| c.id == message.conversation_id)
        .unwrap();
    assert_eq!(conversation.person_id, by_number);
    assert_eq!(
        identities_of(&w, by_user),
        vec![(IdentityChannel::WhatsAppUser, ADA_USER.to_owned())]
    );
    assert!(s.merges.iter().any(|m| {
        [m.source_id, m.target_id].contains(&by_number)
            && [m.source_id, m.target_id].contains(&by_user)
    }));
}

/// A customer first met by number before their user id was recorded (the events kept it beside
/// the number) is found by that number when they then write by user id alone: one person, one
/// conversation, the id attached to them.
#[tokio::test]
async fn a_user_id_is_matched_by_the_number_a_stored_message_carried_with_it() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let both = whatsapp(
        json!([contact_of("Test Ada", Some(ADA_NUMBER), Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-STORED-1",
            Some(ADA_NUMBER),
            Some(ADA_USER),
            1790000000
        )]),
    )
    .remove(0);
    put(&w, Some(c), Provider::Meta, both, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    // As a consumer before the user id was kept left it: the number only.
    w.uow.edit(|s| {
        s.inbox
            .identities
            .retain(|i| i.channel != IdentityChannel::WhatsAppUser);
    });
    let person = w.uow.snapshot().inbox.people[0].id;
    let only = whatsapp(
        json!([contact_of("Test Ada", None, Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-STORED-2",
            None,
            Some(ADA_USER),
            1789999990
        )]),
    )
    .remove(0);
    put(&w, Some(c), Provider::Meta, only, 1).await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1);
    assert_eq!(s.conversations.len(), 1);
    assert!(
        identities_of(&w, person).contains(&(IdentityChannel::WhatsAppUser, ADA_USER.to_owned()))
    );
}

/// A customer's older message consumed after a newer one (a fix for its shape deployed after the
/// customer wrote on) sorts by its own time, before the newer one, and leaves the conversation's
/// latest customer message where it was.
#[tokio::test]
async fn an_older_message_consumed_late_keeps_the_latest_in_place() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let newer = whatsapp(
        json!([contact_of("Test Ada", Some(ADA_NUMBER), Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-NEWER",
            Some(ADA_NUMBER),
            Some(ADA_USER),
            1790000100
        )]),
    )
    .remove(0);
    put(&w, Some(c), Provider::Meta, newer, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    let before = w.uow.snapshot().inbox;
    let conv = before.conversations[0].clone();
    let older = whatsapp(
        json!([contact_of("Test Ada", None, Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-OLDER",
            None,
            Some(ADA_USER),
            1790000000
        )]),
    )
    .remove(0);
    put(&w, Some(c), Provider::Meta, older, 1).await;
    assert_eq!(run(&w).await.failed, 0);
    let after = w.uow.snapshot().inbox;
    assert_eq!(after.conversations.len(), 1);
    assert_eq!(after.conversations[0].last_inbound_at, conv.last_inbound_at);
    assert_eq!(
        after.conversation_send_states[&conv.id].last_inbound_identity_id,
        before.conversation_send_states[&conv.id].last_inbound_identity_id
    );
    let mut thread: Vec<_> = after.messages.iter().collect();
    thread.sort_by_key(|m| (m.at, m.id));
    assert_eq!(thread[0].external_id.as_deref(), Some("wamid.TEST-OLDER"));
}

/// A WhatsApp `system` message (a customer's number or user id changed) is settled, with no
/// person and no message: never retried for ever.
#[tokio::test]
async fn a_whatsapp_system_message_is_settled() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let draft = whatsapp(
        json!([contact_of("Test Ada", None, Some(ADA_USER))]),
        json!([{"id": "wamid.TEST-SYSTEM-1", "timestamp": "1790000000", "type": "system",
            "from_user_id": ADA_USER,
            "system": {"body": "User changed", "type": "user_changed_user_id",
                "user_id": "TR.1000000000000000009"}}]),
    )
    .remove(0);
    let id = put(&w, Some(c), Provider::Meta, draft, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("system_message".into())
    );
    let s = w.uow.snapshot().inbox;
    assert!(s.people.is_empty() && s.messages.is_empty());
}

/// Erasing a customer known only by their user id scrubs their stored message: the id, the
/// profile name and username, and the text.
#[tokio::test]
async fn erasing_a_customer_known_by_their_user_id_scrubs_their_message() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let draft = whatsapp(
        json!([contact_of("Test Ada", None, Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-ERASE-1",
            None,
            Some(ADA_USER),
            1790000000
        )]),
    )
    .remove(0);
    put(&w, Some(c), Provider::Meta, draft, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    let person = w.uow.snapshot().inbox.people[0].id;
    jt_app::usecases::inbox::erasure::erase(
        &w.deps,
        &w.owner_ctx,
        person,
        jt_app::usecases::inbox::erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let s = w.uow.snapshot();
    let text = s.inbound_events[0].event.payload.to_string();
    assert!(!text.contains("1000000000000000001"), "{text}");
    assert!(!text.contains("Test Ada"), "{text}");
    assert!(!text.contains("Message wamid"), "{text}");
    assert!(s.inbound_events[0].raw.is_none());
}

/// A user id of a shape not known, beside a number, never keeps the message from its customer:
/// it is consumed by the number alone.
#[tokio::test]
async fn a_malformed_user_id_beside_a_number_is_left_out() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let draft = whatsapp(
        json!([contact_of("Test Ada", Some(ADA_NUMBER), Some("not an id"))]),
        json!([text_message(
            "wamid.TEST-ODD-1",
            Some(ADA_NUMBER),
            Some("not an id"),
            1790000000
        )]),
    )
    .remove(0);
    let id = put(&w, Some(c), Provider::Meta, draft, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("consumed".into())
    );
    let person = w.uow.snapshot().inbox.people[0].id;
    assert_eq!(
        identities_of(&w, person),
        vec![(IdentityChannel::Phone, format!("+{ADA_NUMBER}"))]
    );
}

/// A message of Ada's by number and id written at `at` (Unix seconds), received `tick` seconds
/// after the fixed time and consumed a minute later, or with `sat_on` three hours later (a
/// retry that waited, a fix deployed for its shape).
async fn ada_at(
    w: &World,
    c: CapabilityId,
    id: &str,
    at: u32,
    tick: i64,
    sat_on: bool,
) -> InboundEventId {
    let draft = whatsapp(
        json!([contact_of("Test Ada", Some(ADA_NUMBER), Some(ADA_USER))]),
        json!([text_message(id, Some(ADA_NUMBER), Some(ADA_USER), at)]),
    )
    .remove(0);
    let event = put(w, Some(c), Provider::Meta, draft, tick).await;
    let later = if sat_on {
        Duration::hours(3)
    } else {
        Duration::minutes(1)
    };
    assert_eq!(run_at(w, w.owner_ctx.now + later).await.failed, 0);
    event
}

/// What an older message may not change: the conversation (but its write time), its revision
/// and latest sender, the journeys and their events.
fn unchanged_by_a_late_message(w: &World) -> serde_json::Value {
    let s = w.uow.snapshot().inbox;
    let mut conversations = serde_json::to_value(&s.conversations).unwrap();
    for c in conversations.as_array_mut().unwrap() {
        c.as_object_mut().unwrap().remove("updated_at");
    }
    json!({
        "conversations": conversations,
        "send_states": s.conversation_send_states.values().map(|v| format!("{v:?}")).collect::<Vec<_>>(),
        "journeys": serde_json::to_value(&s.journeys).unwrap(),
        "events": s.events.len(),
    })
}

/// A message we sat on (consumed hours after we received it) and older than the newest the
/// conversation has is filed in its place and changes nothing else, whatever the conversation's
/// state: `theirs` stays `theirs`, `closed` stays closed, a snooze stays, the revision and the
/// latest sender stay, and no journey moves.
#[tokio::test]
async fn an_older_message_changes_no_state() {
    let until = jt_testkit::fakes::FIXED_NOW + Duration::days(1);
    for state in [
        ConvState::Theirs,
        ConvState::Closed,
        ConvState::Snoozed { until },
    ] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        ada_at(&w, c, "wamid.TEST-STATE-NEW", 1790000100, 0, false).await;
        let conv = w.uow.snapshot().inbox.conversations[0].id;
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        r.conversations()
            .update_state(conv, state.clone(), None)
            .await
            .unwrap();
        r.commit().await.unwrap();
        let before = unchanged_by_a_late_message(&w);
        let id = ada_at(&w, c, "wamid.TEST-STATE-OLD", 1790000000, 1, true).await;
        assert_eq!(
            consumption_of(&w, id).outcome.map(|o| o.outcome),
            Some("consumed_late".into())
        );
        assert_eq!(unchanged_by_a_late_message(&w), before, "{state:?}");
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.conversations[0].state, state);
        assert_eq!(s.messages.len(), 2, "{state:?}");
    }
}

/// An in-order message still reopens: a conversation in `theirs` is ours again. So does an
/// older one delivered out of order and received just now: only one we sat on is filed late.
#[tokio::test]
async fn a_newer_message_still_reopens() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    ada_at(&w, c, "wamid.TEST-REOPEN-1", 1790000000, 0, false).await;
    let conv = w.uow.snapshot().inbox.conversations[0].id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.conversations()
        .update_state(conv, ConvState::Theirs, None)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let id = ada_at(&w, c, "wamid.TEST-REOPEN-2", 1790000100, 1, false).await;
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("consumed".into())
    );
    assert_eq!(
        w.uow.snapshot().inbox.conversations[0].state,
        ConvState::Ours
    );
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.conversations()
        .update_state(conv, ConvState::Theirs, None)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let id = ada_at(&w, c, "wamid.TEST-REOPEN-0", 1789999990, 2, false).await;
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("consumed".into())
    );
    assert_eq!(
        w.uow.snapshot().inbox.conversations[0].state,
        ConvState::Ours
    );
}

/// A won or a lost journey is not touched by an older message: no repeat journey opens for a
/// won one, a lost one is not handed to a person, and no journey event is written.
#[tokio::test]
async fn an_older_message_leaves_won_and_lost_journeys_alone() {
    for (kind, payload) in [
        (
            "won",
            json!({"product":"Test","amount_minor":100,"currency":"TRY"}),
        ),
        ("lost", json!({"reason_key":"fiyat"})),
    ] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        ada_at(&w, c, "wamid.TEST-JOURNEY-NEW", 1790000100, 0, false).await;
        terminal(&w, kind, payload).await;
        let before = unchanged_by_a_late_message(&w);
        ada_at(&w, c, "wamid.TEST-JOURNEY-OLD", 1790000000, 1, true).await;
        assert_eq!(unchanged_by_a_late_message(&w), before, "{kind}");
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.journeys.len(), 1, "{kind}");
        assert_eq!(s.conversations[0].executor, Executor::Agent, "{kind}");
    }
}

/// A WhatsApp message without a number whose sender cannot be read (a user id of a shape not
/// known, or no id at all) is given up on its first sweep, as the deferral path gives up, with
/// its reason in the ledger: never retried.
#[tokio::test]
async fn an_unreadable_number_less_sender_is_given_up_at_once() {
    for (user, n) in [(Some("not an id"), 1), (None, 2)] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        let id_ = format!("wamid.TEST-UNREADABLE-{n}");
        let draft = whatsapp(
            json!([contact_of("Test Ada", None, user)]),
            json!([text_message(&id_, None, user, 1790000000)]),
        )
        .remove(0);
        let id = put(&w, Some(c), Provider::Meta, draft, 0).await;
        assert_eq!(run(&w).await.failed, 0, "{user:?}");
        assert_eq!(
            consumption_of(&w, id).outcome.map(|o| o.outcome),
            Some("abandoned".into())
        );
        let abandoned: Vec<_> = w
            .uow
            .snapshot()
            .ledger
            .into_iter()
            .filter(|e| e.entry.action.as_str() == "inbox.event.abandoned")
            .collect();
        assert_eq!(abandoned.len(), 1, "{user:?}");
        assert_eq!(
            abandoned[0].entry.payload["reason"],
            "unreadable_whatsapp_sender"
        );
        // The next sweep has nothing left to do.
        let again = run(&w).await;
        assert_eq!((again.failed, again.touched), (0, 0), "{again:?}");
        assert!(w.uow.snapshot().inbox.people.is_empty());
    }
}

/// Erasure suppresses a customer by any identity, their user id as their number: a message
/// carrying an erased id beside a number not on the erased list stores nothing personal and
/// makes no person. The intake masks the whole event; a payload that reached the consumer
/// unmasked is dropped there too.
#[tokio::test]
async fn an_erased_user_id_beside_a_number_suppresses_the_message() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let only = whatsapp(
        json!([contact_of("Test Ada", None, Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-ERASED-1",
            None,
            Some(ADA_USER),
            1790000000
        )]),
    )
    .remove(0);
    put(&w, Some(c), Provider::Meta, only, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    let erased = w.uow.snapshot().inbox.people[0].id;
    jt_app::usecases::inbox::erasure::erase(
        &w.deps,
        &w.owner_ctx,
        erased,
        jt_app::usecases::inbox::erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let both = |id: &str| {
        whatsapp(
            json!([contact_of("Test Ada", Some(ADA_NUMBER), Some(ADA_USER))]),
            json!([text_message(
                id,
                Some(ADA_NUMBER),
                Some(ADA_USER),
                1790000100
            )]),
        )
        .remove(0)
    };
    // At intake: the whole event is masked and marked erased.
    let mut scrubbed = both("wamid.TEST-ERASED-2");
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    assert!(
        jt_app::usecases::inbox::erasure::scrub_inbound(r.as_mut(), Some(c), &mut scrubbed.payload)
            .await
            .unwrap()
    );
    drop(r);
    let text = scrubbed.payload.to_string();
    for personal in [
        ADA_NUMBER,
        ADA_USER,
        "Test Ada",
        "Test Ada.test",
        "Message wamid",
    ] {
        assert!(!text.contains(personal), "{personal}: {text}");
    }
    assert_eq!(scrubbed.payload["erased_identity"], true);
    let masked = put(&w, Some(c), Provider::Meta, scrubbed, 1).await;
    // At consumption, even unmasked.
    let unmasked = put(&w, Some(c), Provider::Meta, both("wamid.TEST-ERASED-3"), 2).await;
    assert_eq!(run(&w).await.failed, 0);
    for id in [masked, unmasked] {
        assert_eq!(
            consumption_of(&w, id).outcome.map(|o| o.outcome),
            Some("erased_identity_drop".into())
        );
    }
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1, "no new person");
    assert!(s.identities.iter().all(|i| i.person_id == erased));
    assert!(
        !s.messages
            .iter()
            .any(|m| m.external_id.as_deref() != Some("wamid.TEST-ERASED-1"))
    );
}

/// The WhatsApp Business app's events about a customer known without their number that cannot
/// be filed: an echo with neither a usable `to` nor a well-formed `to_user_id`, a history
/// message whose thread is no number and an app contact without one each settle on their first
/// sweep, with their reason in the ledger, and the next sweep finds nothing left.
#[tokio::test]
async fn number_less_business_app_events_are_given_up_at_once() {
    // An echo with neither a usable number nor a well-formed user id (one with an id is filed:
    // `an_app_echo_to_a_user_id_is_filed_between_the_customers_messages`).
    let mut echo = business_app(0);
    let e = echo.payload["echo"].as_object_mut().unwrap();
    e.remove("to");
    e.insert("to_user_id".into(), json!("not an id"));
    let mut history = business_app(1);
    history.payload.as_object_mut().unwrap().remove("thread");
    let m = history.payload["history_message"].as_object_mut().unwrap();
    m.remove("from");
    m.insert("from_user_id".into(), json!(ADA_USER));
    let mut contact = business_app(6);
    let k = contact.payload["state_sync"]["contact"]
        .as_object_mut()
        .unwrap();
    k.remove("phone_number");
    k.insert("user_id".into(), json!(ADA_USER));
    for (draft, reason) in [
        (echo, "app_echo_without_number"),
        (history, "app_history_without_number"),
        (contact, "app_contact_without_number"),
    ] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        let id = put(&w, Some(c), Provider::Meta, draft, 0).await;
        assert_eq!(run(&w).await.failed, 0, "{reason}");
        assert_eq!(
            consumption_of(&w, id).outcome.map(|o| o.outcome),
            Some("abandoned".into()),
            "{reason}"
        );
        let abandoned: Vec<_> = w
            .uow
            .snapshot()
            .ledger
            .into_iter()
            .filter(|e| e.entry.action.as_str() == "inbox.event.abandoned")
            .collect();
        assert_eq!(abandoned.len(), 1, "{reason}");
        assert_eq!(abandoned[0].entry.payload["reason"], reason);
        let again = run(&w).await;
        assert_eq!((again.failed, again.touched), (0, 0), "{reason}: {again:?}");
        let s = w.uow.snapshot().inbox;
        assert!(s.people.is_empty() && s.messages.is_empty(), "{reason}");
    }
}

/// A removal of an app contact needs no number a person could be filed under: one saved under a
/// short or service number, or under none, is recorded as before.
#[tokio::test]
async fn an_app_contact_removal_is_recorded_whatever_its_number() {
    for number in [Some("1234"), Some("9055511100012345678"), None] {
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        let mut removal = business_app(7);
        assert_eq!(removal.payload["state_sync"]["action"], "remove");
        let contact = removal.payload["state_sync"]["contact"]
            .as_object_mut()
            .unwrap();
        match number {
            Some(n) => {
                contact.insert("phone_number".into(), json!(n));
            }
            None => {
                contact.remove("phone_number");
            }
        }
        let id = put(&w, Some(c), Provider::Meta, removal, 0).await;
        assert_eq!(run(&w).await.failed, 0, "{number:?}");
        assert_eq!(
            consumption_of(&w, id).outcome.map(|o| o.outcome),
            Some("consumed".into()),
            "{number:?}"
        );
        let ledger = w.uow.snapshot().ledger;
        assert!(
            ledger
                .iter()
                .any(|e| e.entry.action.as_str() == "inbox.whatsapp_contact_removed"),
            "{number:?}"
        );
        assert!(
            !ledger
                .iter()
                .any(|e| e.entry.action.as_str() == "inbox.event.abandoned"),
            "{number:?}"
        );
    }
}

// ---- What the business writes from the phone app to a customer known by their user id ----

/// The business's number on the phone app (synthetic).
const BUSINESS_NUMBER: &str = "905550000000";

/// What the business wrote from the WhatsApp Business app at `at` (Unix seconds), as the webhook
/// stores it: to the customer's number (`to`) and/or their user id (`to_user_id`).
fn echo_to(id: &str, number: Option<&str>, user: Option<&str>, at: u32) -> InboundEventDraft {
    let mut echo = json!({"from": BUSINESS_NUMBER, "id": id, "timestamp": at.to_string(),
        "type": "text", "text": {"body": format!("Reply {id}")}});
    if let Some(n) = number {
        echo["to"] = json!(n);
    }
    if let Some(u) = user {
        echo["to_user_id"] = json!(u);
    }
    let written = time::OffsetDateTime::from_unix_timestamp(i64::from(at)).unwrap();
    InboundEventDraft {
        external_id: id.to_owned(),
        kind: EventKind::MessageEcho,
        payload: json!({"echo": echo, "occurred_at": written
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()}),
        occurred_at: Some(written),
    }
}

/// A message of the customer's, by number or (`number` none) by user id alone, at `at`.
fn customer_message(id: &str, number: Option<&str>, at: u32) -> InboundEventDraft {
    let user = if number.is_some() {
        None
    } else {
        Some(ADA_USER)
    };
    whatsapp(
        json!([contact_of("Test Ada", number, user)]),
        json!([text_message(id, number, user, at)]),
    )
    .remove(0)
}

/// The messages of the only conversation, in time order: (direction, author, external id).
fn thread(w: &World) -> Vec<(Direction, Author, String)> {
    let mut messages = w.uow.snapshot().inbox.messages;
    messages.sort_by_key(|m| (m.at, m.id));
    messages
        .into_iter()
        .map(|m| (m.direction, m.author, m.external_id.unwrap_or_default()))
        .collect()
}

/// Production's order: a customer writes by user id alone, the owner answers from the phone app
/// 44 minutes later (`to_user_id`, no `to`), the customer writes again 10 minutes after that;
/// all three consumed in one sweep, in the order received. One person known by the id, one
/// conversation holding the three in time order (the owner's answer, outbound from the app,
/// between the two), the conversation ours at the end with the second message as its latest.
#[tokio::test]
async fn an_app_echo_to_a_user_id_is_filed_between_the_customers_messages() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let t = 1_790_000_000;
    let first = put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-ID-1", None, t),
        0,
    )
    .await;
    let echo = put(
        &w,
        Some(c),
        Provider::Meta,
        echo_to("wamid.TEST-ECHO-ID", None, Some(ADA_USER), t + 44 * 60),
        1,
    )
    .await;
    let second = put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-ID-2", None, t + 54 * 60),
        2,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    for id in [first, echo, second] {
        assert_eq!(
            consumption_of(&w, id).outcome.map(|o| o.outcome),
            Some("consumed".into())
        );
    }
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1);
    assert_eq!(
        identities_of(&w, s.people[0].id),
        vec![(IdentityChannel::WhatsAppUser, ADA_USER.to_owned())]
    );
    assert_eq!(s.conversations.len(), 1);
    assert_eq!(
        thread(&w),
        [
            (
                Direction::Inbound,
                Author::Customer,
                "wamid.TEST-ID-1".to_owned()
            ),
            (
                Direction::Outbound,
                Author::BusinessApp,
                "wamid.TEST-ECHO-ID".to_owned()
            ),
            (
                Direction::Inbound,
                Author::Customer,
                "wamid.TEST-ID-2".to_owned()
            ),
        ]
    );
    let conv = &s.conversations[0];
    assert_eq!(conv.state, ConvState::Ours);
    let latest = s
        .messages
        .iter()
        .find(|m| m.external_id.as_deref() == Some("wamid.TEST-ID-2"))
        .unwrap();
    assert_eq!(conv.last_inbound_at, Some(latest.at));
    assert_eq!(
        s.conversation_send_states[&conv.id].last_inbound_identity_id,
        s.message_senders.get(&latest.id).copied()
    );
    assert_eq!(
        conv.last_outbound_at,
        s.messages
            .iter()
            .find(|m| m.external_id.as_deref() == Some("wamid.TEST-ECHO-ID"))
            .map(|m| m.at)
    );
}

/// An echo that answers the customer's latest message turns the conversation `theirs`, by number
/// or by user id alike; one that arrives after a newer customer message, though written before
/// it, leaves the conversation `ours`: the number path's rule (the echo answers only when it is
/// at or after the latest inbound), kept for the id.
#[tokio::test]
async fn an_app_echo_by_user_id_answers_as_one_by_number_does() {
    let t = 1_790_000_000;
    for by_number in [true, false] {
        let number = by_number.then_some(ADA_NUMBER);
        let (to, user) = if by_number {
            (Some(ADA_NUMBER), None)
        } else {
            (None, Some(ADA_USER))
        };
        // In order: the echo answers the customer.
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        put(
            &w,
            Some(c),
            Provider::Meta,
            customer_message("wamid.TEST-A-1", number, t),
            0,
        )
        .await;
        put(
            &w,
            Some(c),
            Provider::Meta,
            echo_to("wamid.TEST-A-ECHO", to, user, t + 60),
            1,
        )
        .await;
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.people.len(), 1, "by number: {by_number}");
        assert_eq!(
            s.conversations[0].state,
            ConvState::Theirs,
            "by number: {by_number}"
        );
        // Out of order: written before the customer's newer message, arriving after it.
        let w = world().await;
        let c = cap(&w, "whatsapp_cloud").await;
        put(
            &w,
            Some(c),
            Provider::Meta,
            customer_message("wamid.TEST-B-1", number, t),
            0,
        )
        .await;
        put(
            &w,
            Some(c),
            Provider::Meta,
            customer_message("wamid.TEST-B-2", number, t + 120),
            1,
        )
        .await;
        put(
            &w,
            Some(c),
            Provider::Meta,
            echo_to("wamid.TEST-B-ECHO", to, user, t + 60),
            2,
        )
        .await;
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot().inbox;
        assert_eq!(s.conversations.len(), 1, "by number: {by_number}");
        assert_eq!(
            s.conversations[0].state,
            ConvState::Ours,
            "by number: {by_number}"
        );
        assert_eq!(
            thread(&w).iter().map(|m| m.2.as_str()).collect::<Vec<_>>(),
            ["wamid.TEST-B-1", "wamid.TEST-B-ECHO", "wamid.TEST-B-2"],
            "by number: {by_number}"
        );
    }
}

/// An echo to someone not met yet starts their person and a conversation with nothing owed, by
/// user id as by number; a repeated echo is a duplicate.
#[tokio::test]
async fn an_app_echo_to_an_unknown_user_id_starts_a_quiet_conversation() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let draft = echo_to("wamid.TEST-NEW-ECHO", None, Some(ADA_USER), 1_790_000_000);
    let id = put(&w, Some(c), Provider::Meta, draft.clone(), 0).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("consumed".into())
    );
    let s = w.uow.snapshot().inbox;
    assert_eq!(
        identities_of(&w, s.people[0].id),
        vec![(IdentityChannel::WhatsAppUser, ADA_USER.to_owned())]
    );
    assert_eq!(s.conversations[0].state, ConvState::Open);
    assert_eq!(s.conversations[0].last_inbound_at, None);
    // The same message again, under another event: a duplicate, nothing added.
    let mut again = draft;
    again.external_id = "wamid.TEST-NEW-ECHO:again".into();
    let id = put(&w, Some(c), Provider::Meta, again, 1).await;
    assert_eq!(run(&w).await.failed, 0);
    assert_eq!(
        consumption_of(&w, id).outcome.map(|o| o.outcome),
        Some("duplicate".into())
    );
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 1);
}

/// An echo carrying both the number and the user id is the number's, the id linked to that
/// person; when the id is already another person's, the echo stays the number's, the id stays
/// where it is and a merge is suggested.
#[tokio::test]
async fn an_app_echo_with_number_and_user_id_is_the_numbers() {
    let t = 1_790_000_000;
    // Linked.
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-L-1", Some(ADA_NUMBER), t),
        0,
    )
    .await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        echo_to(
            "wamid.TEST-L-ECHO",
            Some(ADA_NUMBER),
            Some(ADA_USER),
            t + 60,
        ),
        1,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1);
    let mut ids = identities_of(&w, s.people[0].id);
    ids.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        ids,
        vec![
            (IdentityChannel::Phone, format!("+{ADA_NUMBER}")),
            (IdentityChannel::WhatsAppUser, ADA_USER.to_owned()),
        ]
    );
    // Split: the number's person and the id's are two.
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-S-1", Some(ADA_NUMBER), t),
        0,
    )
    .await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-S-2", None, t + 30),
        1,
    )
    .await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        echo_to(
            "wamid.TEST-S-ECHO",
            Some(ADA_NUMBER),
            Some(ADA_USER),
            t + 60,
        ),
        2,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 2);
    let owner_of = |channel: IdentityChannel| {
        s.identities
            .iter()
            .find(|i| i.channel == channel)
            .unwrap()
            .person_id
    };
    let (by_number, by_user) = (
        owner_of(IdentityChannel::Phone),
        owner_of(IdentityChannel::WhatsAppUser),
    );
    let echo = s
        .messages
        .iter()
        .find(|m| m.external_id.as_deref() == Some("wamid.TEST-S-ECHO"))
        .unwrap();
    let conversation = s
        .conversations
        .iter()
        .find(|c| c.id == echo.conversation_id)
        .unwrap();
    assert_eq!(conversation.person_id, by_number);
    assert_eq!(
        identities_of(&w, by_user),
        vec![(IdentityChannel::WhatsAppUser, ADA_USER.to_owned())]
    );
    assert!(s.merges.iter().any(|m| {
        [m.source_id, m.target_id].contains(&by_number)
            && [m.source_id, m.target_id].contains(&by_user)
    }));
}

/// Erasing a customer known only by their user id masks what the owner wrote them from the app
/// as well as their own messages.
#[tokio::test]
async fn erasing_a_customer_known_by_their_user_id_masks_the_apps_echo() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let t = 1_790_000_000;
    put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-E-1", None, t),
        0,
    )
    .await;
    put(
        &w,
        Some(c),
        Provider::Meta,
        echo_to("wamid.TEST-E-ECHO", None, Some(ADA_USER), t + 60),
        1,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let person = w.uow.snapshot().inbox.people[0].id;
    jt_app::usecases::inbox::erasure::erase(
        &w.deps,
        &w.owner_ctx,
        person,
        jt_app::usecases::inbox::erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let s = w.uow.snapshot();
    let echo = s
        .inbound_events
        .iter()
        .find(|e| e.event.external_id == "wamid.TEST-E-ECHO")
        .unwrap();
    let text = echo.event.payload.to_string();
    assert!(!text.contains(ADA_USER), "{text}");
    assert!(!text.contains("Reply wamid"), "{text}");
    assert!(echo.raw.is_none());
    assert!(s.inbox.messages.iter().all(|m| m.body.is_empty()));
}

/// A customer the release before met by number only (it kept the id beside the number in the
/// stored message, not as an identity) is answered from the phone app by their id alone: the
/// echo finds them by the number stored beside the id, as their own message would, lands on
/// their conversation and links the id to them. One person, both identities.
#[tokio::test]
async fn an_app_echo_by_user_id_finds_a_customer_met_by_number() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let t = 1_790_000_000;
    let both = whatsapp(
        json!([contact_of("Test Ada", Some(ADA_NUMBER), Some(ADA_USER))]),
        json!([text_message(
            "wamid.TEST-OLD-1",
            Some(ADA_NUMBER),
            Some(ADA_USER),
            t
        )]),
    )
    .remove(0);
    put(&w, Some(c), Provider::Meta, both, 0).await;
    assert_eq!(run(&w).await.failed, 0);
    // As the release before consumed it: the number only.
    w.uow.edit(|s| {
        s.inbox
            .identities
            .retain(|i| i.channel != IdentityChannel::WhatsAppUser);
    });
    let person = w.uow.snapshot().inbox.people[0].id;
    let conv = w.uow.snapshot().inbox.conversations[0].id;
    put(
        &w,
        Some(c),
        Provider::Meta,
        echo_to("wamid.TEST-OLD-ECHO", None, Some(ADA_USER), t + 60),
        1,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1);
    assert_eq!(s.conversations.len(), 1);
    let echo = s
        .messages
        .iter()
        .find(|m| m.external_id.as_deref() == Some("wamid.TEST-OLD-ECHO"))
        .unwrap();
    assert_eq!(echo.conversation_id, conv);
    assert_eq!(echo.author, Author::BusinessApp);
    let mut ids = identities_of(&w, person);
    ids.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        ids,
        vec![
            (IdentityChannel::Phone, format!("+{ADA_NUMBER}")),
            (IdentityChannel::WhatsAppUser, ADA_USER.to_owned()),
        ]
    );
    // A later message by the id alone is theirs too.
    put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-OLD-2", None, t + 120),
        2,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let s = w.uow.snapshot().inbox;
    assert_eq!((s.people.len(), s.conversations.len()), (1, 1));
}

// ---- An event whose consumption keeps failing ----

/// A WhatsApp message whose sender's number cannot be read: its consumption fails every time.
fn unreadable_number(id: &str) -> InboundEventDraft {
    let mut draft = customer_message(id, Some(ADA_NUMBER), 1_790_000_000);
    draft.payload["message"]["from"] = json!("not-a-number");
    draft
}

/// The consumption row of `id` as (outcome, attempts, retry_at).
fn row(w: &World, id: InboundEventId) -> (String, u32, Option<time::OffsetDateTime>) {
    let r = consumption_of(w, id);
    (
        r.outcome.map(|o| o.outcome).unwrap_or_default(),
        r.attempts,
        r.retry_at,
    )
}

/// An event that consumes writes what it always wrote: consumed, no attempt, no retry time.
#[tokio::test]
async fn an_event_that_consumes_writes_what_it_always_wrote() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let id = put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-OK-1", Some(ADA_NUMBER), 1_790_000_000),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let r = consumption_of(&w, id);
    assert_eq!(
        r.outcome.as_ref().map(|o| o.outcome.as_str()),
        Some("consumed")
    );
    assert_eq!(
        r.outcome.map(|o| o.consumed_at),
        Some(w.owner_ctx.now + Duration::minutes(1))
    );
    assert_eq!((r.attempts, r.retry_at), (0, None));
}

/// A failing event is tried again by its age (five seconds later while under 15 minutes old,
/// then after an eighth of its age), is not tried before it is due, and once its cause is fixed
/// (here a Messenger account reconnected, which gives the capability its account id back) it is
/// consumed at its next try.
#[tokio::test]
async fn a_failing_event_is_retried_by_its_age_and_consumed_once_fixed() {
    let w = world().await;
    let c = cap(&w, "messenger").await;
    let account = |id: Option<String>| {
        w.uow.edit(|s| {
            for stored in s.capabilities.iter_mut().filter(|k| k.capability.id == c) {
                stored.capability.external_id = id.clone();
            }
        });
    };
    account(None);
    let id = put(
        &w,
        Some(c),
        Provider::Meta,
        meta("messenger_messaging").remove(0),
        0,
    )
    .await;
    let t1 = w.owner_ctx.now + Duration::minutes(1);
    assert_eq!(run_at(&w, t1).await.failed, 1);
    assert_eq!(
        row(&w, id),
        ("failed".into(), 1, Some(t1 + Duration::seconds(5)))
    );
    // Not due: left alone.
    let r = run_at(&w, t1 + Duration::seconds(4)).await;
    assert_eq!((r.touched, r.failed), (0, 0));
    // Due: tried, failing again.
    let t2 = t1 + Duration::seconds(5);
    assert_eq!(run_at(&w, t2).await.failed, 1);
    assert_eq!(
        row(&w, id),
        ("failed".into(), 2, Some(t2 + Duration::seconds(5)))
    );
    // Once 20 minutes old: due again after an eighth of its age.
    let t3 = w.owner_ctx.now + Duration::minutes(20);
    assert_eq!(run_at(&w, t3).await.failed, 1);
    assert_eq!(
        row(&w, id),
        ("failed".into(), 3, Some(t3 + Duration::seconds(150)))
    );
    // Reconnected: the next try consumes it.
    account(Some(c.to_string()));
    assert_eq!(run_at(&w, t3 + Duration::seconds(149)).await.touched, 0);
    assert_eq!(run_at(&w, t3 + Duration::seconds(150)).await.changed, 1);
    assert_eq!(row(&w, id).0, "consumed");
    assert_eq!(w.uow.snapshot().inbox.messages.len(), 1);
}

/// A new process makes every failing event due at once: a fix it carries applies on its first
/// sweep, not up to 15 minutes later.
#[tokio::test]
async fn a_new_process_retries_failing_events_at_once() {
    let w = world().await;
    let c = cap(&w, "messenger").await;
    w.uow.edit(|s| {
        for stored in s.capabilities.iter_mut().filter(|k| k.capability.id == c) {
            stored.capability.external_id = None;
        }
    });
    let id = put(
        &w,
        Some(c),
        Provider::Meta,
        meta("messenger_messaging").remove(0),
        0,
    )
    .await;
    // Failing three hours after its receipt: due again 15 minutes later.
    let failed_at = w.owner_ctx.now + Duration::hours(3);
    assert_eq!(run_at(&w, failed_at).await.failed, 1);
    assert_eq!(row(&w, id).2, Some(failed_at + Duration::minutes(15)));
    w.uow.edit(|s| {
        for stored in s.capabilities.iter_mut().filter(|k| k.capability.id == c) {
            stored.capability.external_id = Some(c.to_string());
        }
    });
    let restart = failed_at + Duration::minutes(2);
    assert_eq!(run_at(&w, restart).await.touched, 0);
    let released = jobs::release_failing_inbox_events(&w.deps, restart).await;
    assert_eq!(released.changed, 1);
    assert_eq!(run_at(&w, restart).await.changed, 1);
    assert_eq!(row(&w, id).0, "consumed");
}

/// Seven days after its receipt a failing event (failing since then, so tried many times) is
/// given up on, once: outcome `abandoned`, one `inbox.event.abandoned` saying it was failing and
/// is a customer's message, nothing written again by later sweeps or failures.
#[tokio::test]
async fn an_event_failing_for_a_week_is_abandoned_once() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let id = put(
        &w,
        Some(c),
        Provider::Meta,
        unreadable_number("wamid.TEST-WEEK-1"),
        0,
    )
    .await;
    // Three failures, five seconds apart (the week's others need not be run).
    for s in [0, 5, 10] {
        let at = w.owner_ctx.now + Duration::minutes(1) + Duration::seconds(s);
        assert_eq!(run_at(&w, at).await.failed, 1);
    }
    assert_eq!(row(&w, id).1, 3);
    let week = w.owner_ctx.now + Duration::days(7) + Duration::seconds(1);
    let r = run_at(&w, week).await;
    assert_eq!((r.failed, r.touched), (0, 0), "{r:?}");
    assert_eq!(row(&w, id).0, "abandoned");
    let abandoned = w.entries("inbox.event.abandoned");
    assert_eq!(abandoned.len(), 1);
    assert_eq!(
        abandoned[0].payload,
        json!({ "event_id": id, "reason": "failing", "state": "message" })
    );
    run_at(&w, week + Duration::days(1)).await;
    assert_eq!(w.entries("inbox.event.abandoned").len(), 1);
    assert_eq!(row(&w, id).0, "abandoned");
}

/// A customer message whose consumption fails is tried again five seconds later while it is
/// under 15 minutes old, the late path's own bound: here it fails 14 minutes after its receipt,
/// a newer message of the same customer is consumed in between, and its retry still takes the
/// normal path (`consumed`, not `consumed_late`).
#[tokio::test]
async fn a_message_retried_within_15_minutes_of_its_receipt_takes_the_normal_path() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let older = put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-RETRY-1", Some(ADA_NUMBER), 1_790_000_000),
        0,
    )
    .await;
    let newer = put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-RETRY-2", Some(ADA_NUMBER), 1_790_000_060),
        1,
    )
    .await;
    // The older one fails 14 minutes after its receipt; the newer one is consumed.
    w.uow.fail_inbox_consumption(1);
    let failed_at = w.owner_ctx.now + Duration::minutes(14);
    let r = run_at(&w, failed_at).await;
    assert_eq!((r.failed, r.changed), (1, 1), "{r:?}");
    assert_eq!(
        row(&w, older),
        ("failed".into(), 1, Some(failed_at + Duration::seconds(5)))
    );
    assert_eq!(row(&w, newer).0, "consumed");
    // Its slot, 14 minutes and 5 seconds after its receipt: the normal path.
    let r = run_at(&w, failed_at + Duration::seconds(5)).await;
    assert_eq!((r.failed, r.changed), (0, 1), "{r:?}");
    assert_eq!(row(&w, older).0, "consumed");
}

/// An owner's phone echo that fails once is filed at its next slot, five seconds later (it is
/// under 15 minutes old), not before.
#[tokio::test]
async fn a_phone_echo_that_fails_once_is_filed_five_seconds_later() {
    let w = world().await;
    let c = cap(&w, "whatsapp_cloud").await;
    let t = 1_790_000_000;
    put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-SLOT-1", Some(ADA_NUMBER), t),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let echo = put(
        &w,
        Some(c),
        Provider::Meta,
        echo_to("wamid.TEST-SLOT-ECHO", Some(ADA_NUMBER), None, t + 60),
        1,
    )
    .await;
    w.uow.fail_inbox_consumption(1);
    let failed_at = w.owner_ctx.now + Duration::minutes(2);
    assert_eq!(run_at(&w, failed_at).await.failed, 1);
    assert_eq!(
        row(&w, echo),
        ("failed".into(), 1, Some(failed_at + Duration::seconds(5)))
    );
    assert_eq!(
        run_at(&w, failed_at + Duration::seconds(4)).await.touched,
        0
    );
    assert_eq!(
        run_at(&w, failed_at + Duration::seconds(5)).await.changed,
        1
    );
    assert_eq!(row(&w, echo).0, "consumed");
    assert_eq!(
        thread(&w).iter().map(|m| m.2.as_str()).collect::<Vec<_>>(),
        ["wamid.TEST-SLOT-1", "wamid.TEST-SLOT-ECHO"]
    );
}

/// A connected Facebook Page (the lead fixture's, `1234567890`) whose lead forms are fetched
/// from Meta with its Page token when consumed.
async fn lead_page(w: &World) -> CapabilityId {
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: "facebook_page".into(),
            name: "Page".into(),
            ..Default::default()
        },
        w.owner_ctx.now,
    )
    .unwrap();
    cap.status = jt_capability::StoredStatus::Verified;
    cap.external_id = Some("1234567890".into());
    let credential = jt_connector::Credential::PageToken {
        page_id: "1234567890".into(),
        token: "test-page-token".into(),
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&credential).unwrap())
        .unwrap();
    let id = cap.id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    r.commit().await.unwrap();
    id
}

/// An event whose consumption panics is handled as one that fails: recorded as failing (due
/// again five seconds on), and the run goes on with the events after it in its workspace and
/// with the next workspace. The panic is the scripted Meta connector's, asked for a lead form no
/// test queued an answer for.
#[tokio::test]
async fn a_panicking_event_is_recorded_as_failing_and_the_run_goes_on() {
    use jt_testkit::fakes::{ConnectorCall, ScriptedConnector, ScriptedRegistry};
    let mut w = world().await;
    let connector = std::sync::Arc::new(ScriptedConnector::new(Provider::Meta));
    w.deps.connectors =
        std::sync::Arc::new(ScriptedRegistry::new().with_connector(connector.clone()));
    let page = lead_page(&w).await;
    let lead = put(
        &w,
        Some(page),
        Provider::Meta,
        meta("page_leadgen").remove(0),
        0,
    )
    .await;
    let c = cap(&w, "whatsapp_cloud").await;
    let after = put(
        &w,
        Some(c),
        Provider::Meta,
        customer_message("wamid.TEST-PANIC-1", Some(ADA_NUMBER), 1_790_000_000),
        1,
    )
    .await;
    let (beta, beta_ctx) = w.other_workspace().await;
    let b = World {
        uow: w.uow.clone(),
        deps: w.deps.clone(),
        hosts: w.hosts.clone(),
        ws: beta,
        owner: w.owner,
        owner_ctx: beta_ctx,
    };
    let bc = cap(&b, "whatsapp_cloud").await;
    let next = put(
        &b,
        Some(bc),
        Provider::Meta,
        customer_message("wamid.TEST-PANIC-2", Some(ADA_NUMBER), 1_790_000_000),
        0,
    )
    .await;
    // A run takes this workspace first, then the other.
    let order: Vec<_> = {
        let mut p = w.uow.platform().await.unwrap();
        let all = p.workspaces_list().await.unwrap();
        all.into_iter().map(|x| x.id).collect()
    };
    let position = |ws| order.iter().position(|x| *x == ws).unwrap();
    assert!(position(w.ws) < position(beta));
    let r = run(&w).await;
    assert_eq!((r.failed, r.changed), (1, 2), "{r:?}");
    assert!(matches!(
        connector.calls().as_slice(),
        [ConnectorCall::FetchLeadGen { .. }]
    ));
    let failed_at = w.owner_ctx.now + Duration::minutes(1);
    assert_eq!(
        row(&w, lead),
        ("failed".into(), 1, Some(failed_at + Duration::seconds(5)))
    );
    assert_eq!(row(&w, after).0, "consumed");
    assert_eq!(row(&w, next).0, "consumed");
}

/// People who manage the inbox are told of customer messages that could not be processed: a
/// message failing for more than 15 minutes, and one given up on for 48 hours after (an
/// unreadable sender's included); never an echo, a member without `inbox.manage` or an agent.
/// `events.list` with `unprocessed` lists exactly those events.
#[tokio::test]
async fn people_who_manage_the_inbox_are_told_of_unprocessed_messages() {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    w.owner_ctx.permissions = jt_tenancy::SystemRole::Owner.permissions();
    let c = cap(&w, "whatsapp_cloud").await;
    let failing = put(
        &w,
        Some(c),
        Provider::Meta,
        unreadable_number("wamid.TEST-TOLD-1"),
        0,
    )
    .await;
    let mut echo = business_app(0);
    echo.payload["echo"].as_object_mut().unwrap().remove("id");
    echo.external_id = "test-told-echo".into();
    put(&w, Some(c), Provider::Meta, echo, 1).await;
    let unreadable = whatsapp(
        json!([contact_of("Test Bora", None, Some("not an id"))]),
        json!([text_message(
            "wamid.TEST-TOLD-2",
            None,
            Some("not an id"),
            1_790_000_000
        )]),
    )
    .remove(0);
    let given_up = put(&w, Some(c), Provider::Meta, unreadable, 2).await;
    // The failing ones fail three times, five seconds apart.
    for s in [0, 5, 10] {
        run_at(
            &w,
            w.owner_ctx.now + Duration::minutes(1) + Duration::seconds(s),
        )
        .await;
    }
    let told = |at: time::OffsetDateTime, ctx: &jt_app::ctx::Ctx| {
        let (deps, ctx) = (w.deps.clone(), support::at(ctx, at));
        async move {
            jt_app::usecases::work::pending(&deps, &ctx)
                .await
                .unwrap()
                .items
                .into_iter()
                .filter_map(|i| match i.kind {
                    jt_app::usecases::work::WorkKind::UnprocessedMessages { count } => Some(count),
                    _ => None,
                })
                .collect::<Vec<_>>()
        }
    };
    let now = w.owner_ctx.now;
    // The unreadable sender at once; the failing message once it has failed for 15 minutes.
    assert_eq!(told(now + Duration::minutes(15), &w.owner_ctx).await, [1]);
    assert_eq!(told(now + Duration::minutes(16), &w.owner_ctx).await, [2]);
    // Never to a member without inbox.manage, nor to an agent.
    let rep = w.member("rep").await;
    assert!(
        !rep.permissions
            .contains(&jt_tenancy::Permission::InboxManage)
    );
    assert!(told(now + Duration::minutes(16), &rep).await.is_empty());
    let agent = w
        .agent(&["workspace.read", "inbox.manage", "inbox.work"])
        .await;
    assert!(
        agent
            .permissions
            .contains(&jt_tenancy::Permission::InboxManage)
    );
    assert!(told(now + Duration::minutes(16), &agent).await.is_empty());
    // events.list names the two messages, not the echo still to be tried.
    let listed = jt_app::usecases::events::list(
        &w.deps,
        &w.owner_ctx,
        jt_app::usecases::events::List {
            unprocessed: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let mut ids: Vec<_> = listed.events.iter().map(|e| e.id).collect();
    ids.sort();
    let all = jt_app::usecases::events::list(&w.deps, &w.owner_ctx, Default::default())
        .await
        .unwrap();
    assert_eq!(all.events.len(), 3);
    // The echo fails too (no id): listed as unprocessed, but never counted as a message.
    assert!(ids.len() == 3 && [failing, given_up].iter().all(|id| ids.contains(id)));
    // The unreadable sender's message is told of for 48 hours after it was given up on.
    let given_up_at = consumption_of(&w, given_up).outcome.unwrap().consumed_at;
    assert_eq!(
        told(given_up_at + Duration::hours(47), &w.owner_ctx).await,
        [2]
    );
    // The failing one is given up on after a week, and told of for 48 hours more.
    let week = now + Duration::days(7) + Duration::seconds(1);
    run_at(&w, week).await;
    assert_eq!(row(&w, failing).0, "abandoned");
    assert_eq!(told(week + Duration::hours(47), &w.owner_ctx).await, [1]);
    assert!(
        told(week + Duration::hours(48), &w.owner_ctx)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn blank_bodies_are_filled_once() {
    jt_testkit::inbox_contract::blank_bodies_are_filled_once(std::sync::Arc::new(
        jt_testkit::fakes::InMemoryUow::default(),
    ))
    .await;
}

#[tokio::test]
async fn bodies_are_replaced_only_from_what_they_were() {
    jt_testkit::inbox_contract::bodies_are_replaced_only_from_what_they_were(std::sync::Arc::new(
        jt_testkit::fakes::InMemoryUow::default(),
    ))
    .await;
}

#[tokio::test]
async fn an_unsent_events_payload_is_masked_once() {
    jt_testkit::inbox_contract::an_unsent_events_payload_is_masked_once(std::sync::Arc::new(
        jt_testkit::fakes::InMemoryUow::default(),
    ))
    .await;
}

/// Messenger may echo a text Jeeta sent with a link along with a preview of it (a `fallback`
/// attachment). Arriving before the send's receipt, the echo still binds to the send by its text,
/// not by the marker the preview would give a stored body: exactly one outbound message, the
/// send's own (its text unchanged), carrying the echo's `mid`, and no file is recorded for it.
#[tokio::test]
async fn an_echo_with_a_link_preview_binds_to_the_send_it_echoes() {
    use jt_app::{
        ports::connectors::SendReceipt,
        usecases::inbox::{consumer, replies},
    };
    use jt_testkit::fakes::{ScriptedConnector, ScriptedRegistry};
    use std::sync::Arc;
    const SENT: &str = "Ürünümüz burada: https://example.invalid/urun";
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    w.approve_strategy().await;
    let c = cap(&w, "messenger").await;
    let cred = jt_connector::Credential::PageToken {
        page_id: c.to_string(),
        token: "test".into(),
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let mut capability = r.capabilities().lock(c).await.unwrap().unwrap();
    capability.status = jt_capability::StoredStatus::Verified;
    capability.last_verified_at = Some(w.owner_ctx.now);
    r.capabilities().update(capability).await.unwrap();
    r.capabilities()
        .set_sealed(c, Some(sealed), w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    put(
        &w,
        Some(c),
        Provider::Meta,
        meta("messenger_messaging").remove(0),
        0,
    )
    .await;
    assert_eq!(run(&w).await.failed, 0);
    let conv = w.uow.snapshot().inbox.conversations[0].id;
    let connector = Arc::new(ScriptedConnector::new(Provider::Meta));
    connector.push_send_text(Ok(SendReceipt {
        provider_id: "m_TEST-ECHO-1".into(),
        cost_minor: None,
    }));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(connector.clone()));
    let mut echo = meta("messenger_messaging").remove(1);
    let m = &mut echo.payload["messaging"]["message"];
    m["text"] = json!(SENT);
    m["attachments"] = json!([{
        "type": "fallback", "payload": null, "title": "Ürün sayfası",
        "URL": "https://l.facebook.com/l.php?u=https%3A%2F%2Fexample.invalid%2Furun"
    }]);
    put(&w, Some(c), Provider::Meta, echo, 1).await;
    let deps = w.deps.clone();
    let ws = w.ws;
    let now = w.owner_ctx.now + Duration::minutes(1);
    connector.push_send_hook(move || async move {
        assert_eq!(consumer::consume_workspace(&deps, ws, now).await.failed, 0);
    });
    let result = replies::reply(
        &w.deps,
        &w.owner_ctx,
        conv,
        serde_json::from_value(json!({"text": SENT, "intent": "reply"})).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(result.state, "sent");
    let s = w.uow.snapshot();
    let outbound: Vec<_> = s
        .inbox
        .messages
        .iter()
        .filter(|m| m.direction == Direction::Outbound)
        .collect();
    assert_eq!(outbound.len(), 1, "{outbound:?}");
    assert_eq!(outbound[0].id, result.message_id);
    assert_eq!(outbound[0].body, SENT);
    assert_eq!(outbound[0].external_id.as_deref(), Some("m_TEST-ECHO-1"));
    assert!(jt_testkit::fakes::media_of(&s, w.ws).is_empty());
}

/// Who wrote each answer the module graph says went out to a customer.
fn said_on_the_graph(s: &jt_testkit::fakes::MemState) -> Vec<&str> {
    (s.flow.records.iter())
        .filter(|(_, r)| r.kind == "reply")
        .map(|(_, r)| r.data["by"].as_str().unwrap())
        .collect()
}

/// What the business sent from the Messenger app answers nothing, as before: an echo is no proof
/// that a person wrote, and what Messenger's echoes look like is not known yet. Neither one that
/// names the app that sent it (`app_id`) nor one that does not, a minute after the customer's
/// message, turns the conversation theirs: the customer's message stays the agents' pending work,
/// and the echo is filed as the business's.
#[tokio::test]
async fn a_messenger_echo_answers_nothing() {
    for app_id in [true, false] {
        let w = world().await;
        let c = cap(&w, "messenger").await;
        let mut asked = meta("messenger_messaging").remove(0);
        asked.payload["occurred_at"] = json!(
            w.owner_ctx
                .now
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap()
        );
        let asked = put(&w, Some(c), Provider::Meta, asked, 0).await;
        assert_eq!(run(&w).await.failed, 0);
        // Left pending, as for an agent to answer.
        w.uow.edit(move |s| {
            for e in s.inbound_events.iter_mut() {
                if e.event.id == asked {
                    e.event.processed_at = None;
                }
            }
        });
        let mut echo = meta("messenger_messaging").remove(1);
        assert_eq!(echo.payload["messaging"]["message"]["app_id"], 1);
        if !app_id {
            echo.payload["messaging"]["message"]
                .as_object_mut()
                .unwrap()
                .remove("app_id");
        }
        echo.payload["occurred_at"] = json!(
            (w.owner_ctx.now + Duration::seconds(60))
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap()
        );
        put(&w, Some(c), Provider::Meta, echo, 60).await;
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot();
        assert_eq!(
            s.inbox.conversations[0].state,
            ConvState::Ours,
            "app_id {app_id}"
        );
        let echo = s
            .inbox
            .messages
            .iter()
            .find(|m| m.direction == Direction::Outbound)
            .unwrap();
        assert_eq!(echo.author, Author::System);
        assert_eq!(said_on_the_graph(&s), ["business"], "app_id {app_id}");
        assert!(
            s.inbound_events
                .iter()
                .any(|e| e.event.id == asked && e.event.processed_at.is_none()),
            "app_id {app_id}: still the agents' pending work"
        );
    }
}

/// An Instagram echo answers the customer only when a person wrote it, by the one rule: one
/// that came within five seconds of the customer's message (an instant reply), or that names the
/// app that sent it (`app_id`), answers nothing; one written a minute later, unmarked, turns the
/// conversation theirs and settles the customer's message.
#[tokio::test]
async fn an_instagram_echo_answers_the_customer_only_when_a_person_wrote_it() {
    let at = |w: &World, secs: i64| {
        json!(
            (w.owner_ctx.now + Duration::seconds(secs))
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap()
        )
    };
    for (gap, app_id, persons) in [(3, false, false), (60, true, false), (60, false, true)] {
        let w = world().await;
        let c = cap(&w, "instagram_dm").await;
        let mut drafts = meta("instagram_messaging");
        let mut asked = drafts.remove(0);
        let mut echo = drafts
            .into_iter()
            .find(|d| d.kind == EventKind::MessageEcho)
            .unwrap();
        asked.payload["occurred_at"] = at(&w, 0);
        let asked = put(&w, Some(c), Provider::Meta, asked, 0).await;
        assert_eq!(run(&w).await.failed, 0);
        w.uow.edit(move |s| {
            for e in s.inbound_events.iter_mut() {
                if e.event.id == asked {
                    e.event.processed_at = None;
                }
            }
        });
        echo.payload["occurred_at"] = at(&w, gap);
        if app_id {
            echo.payload["messaging"]["message"]["app_id"] = json!(1);
        }
        put(&w, Some(c), Provider::Meta, echo, gap).await;
        assert_eq!(run(&w).await.failed, 0);
        let s = w.uow.snapshot();
        let case = format!("{gap} s, app_id {app_id}");
        assert_eq!(
            said_on_the_graph(&s),
            [if persons { "person" } else { "automatic" }],
            "{case}"
        );
        assert_eq!(
            s.inbox.conversations[0].state,
            if persons {
                ConvState::Theirs
            } else {
                ConvState::Ours
            },
            "{case}"
        );
        assert_eq!(
            s.inbound_events
                .iter()
                .any(|e| e.event.id == asked && e.event.processed_at.is_some()),
            persons,
            "{case}"
        );
        assert!(
            s.inbox
                .messages
                .iter()
                .any(|m| m.direction == Direction::Outbound && m.author == Author::System),
            "{case}: filed as the business's either way"
        );
    }
}

/// A customer's message is an engagement record, which the workspace's own module that takes
/// them finds in its inbox (and which the map counts, taken or not).
#[tokio::test]
async fn an_inbound_message_reaches_an_own_module_that_takes_engagements() {
    use jt_app::usecases::modules::{self, Blueprint, InstallInput};
    let (w, c) = first().await;
    let before = w.uow.snapshot().flow.records.len();
    modules::install(
        &w.deps,
        &w.owner_ctx,
        "reply-coach",
        InstallInput {
            blueprint: Some(Blueprint {
                id: "reply-coach".into(),
                name: "Yanıt koçu".into(),
                description: String::new(),
                version: "1".into(),
                requirements: vec![],
                workflow: vec![],
                builtin: false,
                consumes: vec!["engagement".into()],
                produces: vec![],
                formats: vec![],
                answers: Default::default(),
            }),
        },
    )
    .await
    .unwrap();
    next(&w, c).await;
    let records = w.uow.snapshot().flow.records;
    assert_eq!(records.len(), before + 1, "{records:?}");
    let (ws, row) = records.last().unwrap();
    assert_eq!(*ws, w.ws);
    assert_eq!(
        (row.kind.as_str(), row.producer.as_str()),
        ("engagement", "inbox"),
        "with no social module here, the inbox says it itself"
    );
    assert_eq!(row.data["type"], "message");
    assert_eq!(row.data["kind_key"], "whatsapp_cloud");
    assert!(
        row.link
            .as_deref()
            .is_some_and(|l| l.starts_with("/inbox/"))
    );
    // The same event again writes nothing more.
    next(&w, c).await;
    assert_eq!(w.uow.snapshot().flow.records.len(), before + 1);
}

/// The record of a call the PBX could not start, as it writes one: no number, no length.
fn not_started_record(w: &World, unique_id: &str, begun: i64) -> InboundEventDraft {
    polled_record(
        w,
        unique_id,
        begun,
        json!({ "source": "8500000003", "destination": "failed", "direction": "outbound",
                "duration_sec": 0, "status": "not_started" }),
    )
}

#[tokio::test]
async fn a_call_the_pbx_could_not_start_ends_as_failed() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let call = placed_call(&w, c, "crm-305", false).await;
    // One a minute away is another call's.
    let other = not_started_record(&w, "9.6", 60);
    put(&w, Some(c), Provider::Netgsm, other, 70).await;
    let later = w.owner_ctx.now + Duration::minutes(2);
    assert_eq!(run_at(&w, later).await.failed, 0);
    assert!(session_of(&w, call).state.is_live());

    let record = not_started_record(&w, "9.7", 1);
    put(&w, Some(c), Provider::Netgsm, record, 80).await;
    assert_eq!(run_at(&w, later).await.failed, 0);
    let session = session_of(&w, call);
    assert_eq!(session.pbx_unique_id.as_deref(), Some("9.7"));
    assert_eq!(
        session.end_cause,
        Some(jt_app::ports::calls::EndCause::Failed(
            jt_calls::NOT_STARTED.into()
        ))
    );
    assert_eq!(session.answered_at, None);
}

#[tokio::test]
async fn a_record_without_a_number_ends_neither_of_two_calls() {
    let w = world().await;
    let c = cap(&w, "netgsm_pbx").await;
    let calls = [
        placed_call(&w, c, "crm-306", false).await,
        placed_call(&w, c, "crm-307", false).await,
    ];
    let record = not_started_record(&w, "9.8", 1);
    put(&w, Some(c), Provider::Netgsm, record, 60).await;
    run_at(&w, w.owner_ctx.now + Duration::minutes(2)).await;
    for call in calls {
        assert!(session_of(&w, call).state.is_live());
    }
}

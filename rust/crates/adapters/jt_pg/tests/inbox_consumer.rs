use jt_app::{
    ports::UnitOfWork,
    usecases::{Deps, inbox::consumer},
};
use jt_capability::CapabilityId;
use jt_connector::{EventKind, InboundEvent, InboundEventId, Provider};
use jt_tenancy::WorkspaceId;
use jt_testkit::{fakes::FIXED_NOW, inbox_contract::Fixture};
use serde_json::{Value, json};
use std::sync::Arc;

fn event(ws: WorkspaceId, cap: CapabilityId, id: &str) -> InboundEvent {
    // Exact Meta adapter payload from the copied provider fixture, varying only the message id.
    let raw: Value = serde_json::from_str(include_str!(
        "../../../jt_app/tests/fixtures/meta/whatsapp_messages.json"
    ))
    .unwrap();
    let value = &raw["entry"][0]["changes"][0]["value"];
    let mut message = value["messages"][0].clone();
    message["id"] = json!(id);
    InboundEvent {
        id: InboundEventId::new_v7(),
        workspace_id: ws,
        provider: Provider::Meta,
        capability_id: Some(cap),
        external_id: id.into(),
        kind: EventKind::Message,
        payload: json!({"message":message,"contact":value["contacts"][0]}),
        received_at: FIXED_NOW,
        processed_at: None,
    }
}
async fn setup() -> (
    jt_testkit::TestDb,
    Arc<jt_pg::PgUnitOfWork>,
    Deps,
    WorkspaceId,
    CapabilityId,
) {
    let db = jt_testkit::TestDb::new().await;
    let uow = Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = Fixture::new(uow.clone()).await;
    let cap = jt_capability::Capability::new(
        CapabilityId::new_v7(),
        f.ws,
        jt_capability::NewCapability {
            kind_key: "whatsapp_cloud".into(),
            name: "WA".into(),
            ..Default::default()
        },
        FIXED_NOW,
    )
    .unwrap();
    let cid = cap.id;
    let mut r = uow.tenant(f.ws).await.unwrap();
    r.capabilities().insert(cap, None).await.unwrap();
    r.commit().await.unwrap();
    let deps = jt_testkit::fakes::deps(uow.clone());
    (db, uow, deps, f.ws, cid)
}
#[tokio::test]
async fn two_concurrent_first_messages_one_person_journey() {
    let (_db, uow, deps, ws, cap) = setup().await;
    let mut r = uow.tenant(ws).await.unwrap();
    for id in ["first", "second"] {
        r.inbound_events()
            .insert_if_new(event(ws, cap, id), None)
            .await
            .unwrap();
    }
    r.commit().await.unwrap();
    let (a, b) = tokio::join!(
        consumer::consume_workspace(&deps, ws, FIXED_NOW),
        consumer::consume_workspace(&deps, ws, FIXED_NOW)
    );
    assert_eq!(a.failed + b.failed, 0);
    assert_eq!(a.changed + b.changed, 2);
    let mut r = uow.tenant(ws).await.unwrap();
    let people = r.people().search("", 100, 0).await.unwrap();
    assert_eq!(people.len(), 1);
    let p = &people[0];
    assert_eq!(r.identities().list(p.id).await.unwrap().len(), 1);
    let convs = r.conversations().list(Some(p.id), 100).await.unwrap();
    assert_eq!(convs.len(), 1);
    assert_eq!(
        r.conversations()
            .send_state(convs[0].id)
            .await
            .unwrap()
            .last_inbound_identity_id,
        Some(r.identities().list(p.id).await.unwrap()[0].id)
    );
    assert_eq!(r.messages().list(convs[0].id, 100).await.unwrap().len(), 2);
    let j = r.journeys().open_for(p.id).await.unwrap().unwrap();
    assert_eq!(r.journeys().events(j.id, 100).await.unwrap().len(), 2);
    assert!(
        r.inbound_events()
            .list_for_consumer("inbox@2", None, 100)
            .await
            .unwrap()
            .is_empty()
    );
    // A person's messages the inbox filed still wait for their answer in `events.pending`.
    assert_eq!(r.inbound_events().list_pending(100).await.unwrap().len(), 2);
}
/// A WhatsApp customer who writes without their number (a username, `from_user_id`, no `from`)
/// is consumed on PostgreSQL too: a person by their user id with the message's sender recorded,
/// and a later message carrying both links the number to that person, in one conversation.
#[tokio::test]
async fn a_whatsapp_message_without_a_number_is_its_customer_s() {
    const USER: &str = "TR.1000000000000000001";
    let (_db, uow, deps, ws, cap) = setup().await;
    let mut only = event(ws, cap, "wamid.TEST-PG-ID-1");
    only.payload["message"]
        .as_object_mut()
        .unwrap()
        .remove("from");
    only.payload["message"]["from_user_id"] = json!(USER);
    only.payload["contact"] =
        json!({"profile": {"name": "Test Ada", "username": "ada.test"}, "user_id": USER});
    let mut both = event(ws, cap, "wamid.TEST-PG-ID-2");
    both.payload["message"]["from_user_id"] = json!(USER);
    both.payload["contact"]["user_id"] = json!(USER);
    for e in [only, both] {
        let mut r = uow.tenant(ws).await.unwrap();
        r.inbound_events().insert_if_new(e, None).await.unwrap();
        r.commit().await.unwrap();
        let report = consumer::consume_workspace(&deps, ws, FIXED_NOW).await;
        assert_eq!((report.failed, report.changed), (0, 1), "{report:?}");
    }
    let mut r = uow.tenant(ws).await.unwrap();
    let people = r.people().search("", 100, 0).await.unwrap();
    assert_eq!(people.len(), 1);
    let identities = r.identities().list(people[0].id).await.unwrap();
    let mut kinds: Vec<_> = identities.iter().map(|i| i.channel).collect();
    kinds.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(
        kinds,
        [
            jt_inbox::IdentityChannel::Phone,
            jt_inbox::IdentityChannel::WhatsAppUser
        ]
    );
    let convs = r
        .conversations()
        .list(Some(people[0].id), 100)
        .await
        .unwrap();
    assert_eq!(convs.len(), 1);
    assert_eq!(r.messages().list(convs[0].id, 100).await.unwrap().len(), 2);
    let bound = r
        .conversations()
        .send_state(convs[0].id)
        .await
        .unwrap()
        .last_inbound_identity_id;
    assert!(identities.iter().any(|i| Some(i.id) == bound));
}

/// On PostgreSQL too, a customer message we sat on (consumed hours after we received it) and
/// older than the conversation's newest is filed in its place and changes nothing else: a closed
/// conversation stays closed, its revision, its latest inbound time and sender stay.
#[tokio::test]
async fn an_older_message_leaves_a_closed_conversation_closed() {
    let (db, uow, deps, ws, cap) = setup().await;
    let at = |id: &str, written: &str| {
        let mut e = event(ws, cap, id);
        e.payload["occurred_at"] = json!(written);
        e
    };
    let consume = |e: InboundEvent, now: time::OffsetDateTime| {
        let (uow, deps) = (uow.clone(), deps.clone());
        async move {
            let mut r = uow.tenant(ws).await.unwrap();
            r.inbound_events().insert_if_new(e, None).await.unwrap();
            r.commit().await.unwrap();
            let report = consumer::consume_workspace(&deps, ws, now).await;
            assert_eq!(report.failed, 0, "{report:?}");
        }
    };
    consume(at("wamid.TEST-PG-NEW", "2026-10-22T08:59:00Z"), FIXED_NOW).await;
    let mut r = uow.tenant(ws).await.unwrap();
    let conv = r.conversations().list(None, 10).await.unwrap()[0].id;
    r.conversations()
        .update_state(conv, jt_inbox::ConvState::Closed, None)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let read = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = jt_pg::TenantTx::begin(&pool, ws).await.unwrap();
            let row: Value = sqlx::query_scalar(
                "select jsonb_build_object('state', state, 'snoozed_until', snoozed_until,                  'revision', activity_revision, 'last_inbound_at', last_inbound_at,                  'sender', last_inbound_identity_id, 'executor', executor_kind,                  'generation', executor_generation) from conversations where workspace_id = $1",
            )
            .bind(ws.as_uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
            row
        }
    };
    let before = read().await;
    assert_eq!(before["state"], "closed");
    consume(
        at("wamid.TEST-PG-OLD", "2026-10-22T08:58:00Z"),
        FIXED_NOW + time::Duration::hours(3),
    )
    .await;
    assert_eq!(read().await, before);
    let mut r = uow.tenant(ws).await.unwrap();
    assert_eq!(r.messages().list(conv, 10).await.unwrap().len(), 2);
}

/// On PostgreSQL, production's order: a customer known only by their user id writes, the owner
/// answers from the WhatsApp Business app by that id (`to_user_id`, no `to`), the customer writes
/// again; consumed in one sweep. One person, one conversation, the owner's answer filed as the
/// app's outbound between the two, the conversation ours with the second message latest.
#[tokio::test]
async fn an_app_echo_to_a_user_id_is_filed_between_the_customers_messages() {
    const USER: &str = "TR.1000000000000000001";
    let (_db, uow, deps, ws, cap) = setup().await;
    let customer = |id: &str, written: &str| {
        let mut e = event(ws, cap, id);
        e.payload["message"].as_object_mut().unwrap().remove("from");
        e.payload["message"]["from_user_id"] = json!(USER);
        e.payload["contact"] = json!({"profile": {"name": "Test Ada"}, "user_id": USER});
        e.payload["occurred_at"] = json!(written);
        e
    };
    // Created in the order received: the sweep lists by (received_at, id).
    let first = customer("wamid.TEST-PG-ID-1", "2026-10-22T08:06:00Z");
    let mut echo = event(ws, cap, "wamid.TEST-PG-ECHO");
    echo.kind = EventKind::MessageEcho;
    echo.payload = json!({
        "echo": {"from": "905550000000", "id": "wamid.TEST-PG-ECHO", "type": "text",
            "text": {"body": "Reply"}, "to_user_id": USER},
        "occurred_at": "2026-10-22T08:50:00Z",
    });
    let mut r = uow.tenant(ws).await.unwrap();
    for e in [
        first,
        echo,
        customer("wamid.TEST-PG-ID-2", "2026-10-22T09:00:00Z"),
    ] {
        r.inbound_events().insert_if_new(e, None).await.unwrap();
    }
    r.commit().await.unwrap();
    let report = consumer::consume_workspace(&deps, ws, FIXED_NOW).await;
    assert_eq!((report.failed, report.changed), (0, 3), "{report:?}");
    let mut r = uow.tenant(ws).await.unwrap();
    let people = r.people().search("", 100, 0).await.unwrap();
    assert_eq!(people.len(), 1);
    let identities = r.identities().list(people[0].id).await.unwrap();
    assert_eq!(identities.len(), 1);
    assert_eq!(
        identities[0].channel,
        jt_inbox::IdentityChannel::WhatsAppUser
    );
    let convs = r
        .conversations()
        .list(Some(people[0].id), 100)
        .await
        .unwrap();
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].state, jt_inbox::ConvState::Ours);
    let mut messages = r.messages().list(convs[0].id, 100).await.unwrap();
    messages.sort_by_key(|m| (m.at, m.id));
    let thread: Vec<_> = messages
        .iter()
        .map(|m| {
            (
                m.direction,
                m.author,
                m.external_id.clone().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        thread,
        [
            (
                jt_inbox::Direction::Inbound,
                jt_inbox::Author::Customer,
                "wamid.TEST-PG-ID-1".to_owned()
            ),
            (
                jt_inbox::Direction::Outbound,
                jt_inbox::Author::BusinessApp,
                "wamid.TEST-PG-ECHO".to_owned()
            ),
            (
                jt_inbox::Direction::Inbound,
                jt_inbox::Author::Customer,
                "wamid.TEST-PG-ID-2".to_owned()
            ),
        ]
    );
    assert_eq!(convs[0].last_inbound_at, Some(messages[2].at));
}

#[tokio::test]
async fn claim_effect_completion_rollback_and_retry() {
    let (db, uow, deps, ws, cap) = setup().await;
    let mut r = uow.tenant(ws).await.unwrap();
    r.inbound_events()
        .insert_if_new(event(ws, cap, "rollback"), None)
        .await
        .unwrap();
    r.commit().await.unwrap();
    // Fault at completion, after identity, conversation, message, journey and ledger writes.
    sqlx::raw_sql("create function fail_consumption() returns trigger language plpgsql as $$ begin raise exception 'injected completion failure'; end $$; create trigger fail_consumption before update on event_consumption for each row execute function fail_consumption();").execute(&db.pool).await.unwrap();
    assert_eq!(
        consumer::consume_workspace(&deps, ws, FIXED_NOW)
            .await
            .failed,
        1
    );
    let mut tx = jt_pg::TenantTx::begin(&db.pool, ws).await.unwrap();
    for table in [
        "people",
        "identities",
        "conversations",
        "messages",
        "journeys",
        "journey_events",
        "ledger_entries",
    ] {
        let count: i64 = sqlx::query_scalar(&format!("select count(*) from {table}"))
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(count, 0, "{table} must roll back");
    }
    // Nothing is left behind but the failure, due again five seconds on.
    let failed: Vec<(Option<String>, i32)> =
        sqlx::query_as("select outcome, attempts from event_consumption")
            .fetch_all(tx.conn())
            .await
            .unwrap();
    assert_eq!(failed, [(Some("failed".to_owned()), 1)]);
    drop(tx);
    sqlx::raw_sql("drop trigger if exists fail_consumption on event_consumption; drop function if exists fail_consumption();").execute(&db.pool).await.unwrap();
    assert_eq!(
        consumer::consume_workspace(&deps, ws, FIXED_NOW)
            .await
            .touched,
        0,
        "not due yet"
    );
    assert_eq!(
        consumer::consume_workspace(&deps, ws, FIXED_NOW + time::Duration::seconds(5))
            .await
            .changed,
        1
    );
    let mut r = uow.tenant(ws).await.unwrap();
    assert_eq!(r.people().search("", 100, 0).await.unwrap().len(), 1);
    assert!(
        r.inbound_events()
            .list_for_consumer("inbox@2", None, 100)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn message_lookup_and_echo_binding_contract() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::message_receipt_lookup_and_echo_binding(Arc::new(
        jt_pg::PgUnitOfWork::new(db.pool.clone()),
    ))
    .await;
}

#[tokio::test]
async fn call_events_are_scoped_bounded_ordered_and_uncapped() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::call_events_are_scoped_bounded_ordered_and_uncapped(
        std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone())),
    )
    .await;
}

#[tokio::test]
async fn call_correlation_has_an_indexed_receipt_time_bound() {
    let db = jt_testkit::TestDb::new().await;
    let f = Fixture::new(Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()))).await;
    let mut tx = jt_pg::TenantTx::begin(&db.pool, f.ws).await.unwrap();
    sqlx::query("insert into inbound_events (id,workspace_id,provider,external_id,kind,payload,received_at) select md5(n::text)::uuid,$1,'netgsm',n::text,'call_event',jsonb_build_object('unique_id', case when n=1 then 'target' else n::text end),$2 from generate_series(1,2000) n")
        .bind(f.ws.as_uuid()).bind(FIXED_NOW).execute(tx.conn()).await.unwrap();
    sqlx::query("analyze inbound_events")
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("set local enable_seqscan=off")
        .execute(tx.conn())
        .await
        .unwrap();
    let plan: serde_json::Value = sqlx::query_scalar(
        "explain (format json) select id, payload from inbound_events where workspace_id=$1 and provider='netgsm' and kind='call_event' and call_unique_id=$2 and received_at<=$3 order by received_at,id"
    ).bind(f.ws.as_uuid()).bind("target").bind(FIXED_NOW).fetch_one(tx.conn()).await.unwrap();
    let plan = plan.to_string();
    assert!(plan.contains("inbound_events_call_lookup"), "{plan}");
    assert!(
        plan.contains("Index Cond") && plan.contains("call_unique_id ="),
        "{plan}"
    );
}

#[tokio::test]
async fn whatsapp_number_is_the_newest_number_stored_with_the_user_id() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::whatsapp_number_is_the_newest_number_stored_with_the_user_id(
        std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone())),
    )
    .await;
}

#[tokio::test]
async fn failing_consumption_is_due_again_by_its_age() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::failing_consumption_is_due_again_by_its_age(std::sync::Arc::new(
        jt_pg::PgUnitOfWork::new(db.pool.clone()),
    ))
    .await;
}

#[tokio::test]
async fn failing_consumption_is_given_up_after_a_week_and_three_failures() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::failing_consumption_is_given_up_after_a_week_and_three_failures(
        std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone())),
    )
    .await;
}

#[tokio::test]
async fn releasing_failures_touches_only_failing_events() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::releasing_failures_touches_only_failing_events(
        std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone())),
    )
    .await;
}

#[tokio::test]
async fn unprocessed_events_are_the_failing_and_abandoned() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::unprocessed_events_are_the_failing_and_abandoned(
        std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone())),
    )
    .await;
}

#[tokio::test]
async fn mail_subject_is_the_newest_received_mail_of_the_capability() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::mail_subject_is_the_newest_received_mail_of_the_capability(
        std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone())),
    )
    .await;
}

#[tokio::test]
async fn blank_bodies_are_filled_once() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::blank_bodies_are_filled_once(Arc::new(jt_pg::PgUnitOfWork::new(
        db.pool.clone(),
    )))
    .await;
}

#[tokio::test]
async fn bodies_are_replaced_only_from_what_they_were() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::bodies_are_replaced_only_from_what_they_were(Arc::new(
        jt_pg::PgUnitOfWork::new(db.pool.clone()),
    ))
    .await;
}

#[tokio::test]
async fn an_unsent_events_payload_is_masked_once() {
    let db = jt_testkit::TestDb::new().await;
    jt_testkit::inbox_contract::an_unsent_events_payload_is_masked_once(Arc::new(
        jt_pg::PgUnitOfWork::new(db.pool.clone()),
    ))
    .await;
}

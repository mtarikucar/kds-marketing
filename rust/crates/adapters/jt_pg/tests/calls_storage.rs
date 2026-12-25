//! Call storage (migrations 0015_voice_calls and 0016_voice_bridge) against a real database:
//! sessions and turns round trip through the repository, the provider ids are unique per
//! workspace, rows are scoped by row-level security, the call policy leaves the other workspace
//! policies alone, erasure empties a call's words, the voice bridge's commands are leased in
//! their queue order and its events noted once, and the down migration refuses while a call is
//! not ended.

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::calls::{
    CallCommandId, CallDirection, CallFilter, CallId, CallMetrics, CallMode, CallPlan, CallPolicy,
    CallPurpose, CallSession, CallState, Command, PlayKind, RecordingState, Turn, TurnClock,
    TurnKind, TurnMeta,
};
use jt_capability::{Capability, CapabilityId, NewCapability};
use jt_ledger::Actor;
use jt_pg::{PgUnitOfWork, TenantTx};
use jt_tenancy::WorkspaceId;
use jt_testkit::TestDb;
use time::OffsetDateTime;
use time::macros::datetime;
use uuid::Uuid;

const T0: OffsetDateTime = datetime!(2030-01-01 09:00 UTC);

async fn pbx(uow: &PgUnitOfWork, ws: WorkspaceId) -> CapabilityId {
    let c = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "netgsm_pbx".into(),
            name: "Santral".into(),
            external_id: Some(format!("santral-{ws}")),
            ..NewCapability::default()
        },
        T0,
    )
    .unwrap();
    let mut t = uow.tenant(ws).await.unwrap();
    t.capabilities().insert(c.clone(), None).await.unwrap();
    t.commit().await.unwrap();
    c.id
}

fn session(ws: WorkspaceId, capability: CapabilityId, crm: &str) -> CallSession {
    CallSession {
        id: CallId::new_v7(),
        workspace_id: ws,
        capability_id: capability,
        direction: CallDirection::Outbound,
        purpose: CallPurpose::Commercial,
        person_id: None,
        journey_id: None,
        mode: CallMode::Human {
            rep_extension: "101".into(),
        },
        state: CallState::Dialing,
        plan: None,
        counterpart_e164: "+905321234567".into(),
        bridge_call_id: None,
        pbx_unique_id: None,
        crm_id: Some(crm.into()),
        agent_connection_id: None,
        placed_by: Actor::System {
            component: "test".into(),
        },
        started_at: T0,
        answered_at: None,
        ended_at: None,
        wrapped_at: None,
        review: None,
        end_cause: None,
        outcome: None,
        summary: None,
        duration_s: None,
        cost_minor: None,
        recording: RecordingState::Off,
        metrics: CallMetrics::default(),
        clock: TurnClock::default(),
        phrases: Default::default(),
        scenario: None,
        result: None,
        topic: None,
        fields: Default::default(),
        queue_item: None,
        incall: Default::default(),
    }
}

#[tokio::test]
async fn sessions_turns_and_policy_round_trip_scoped_by_workspace() {
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let (a, _) = db.seed_workspace("calls-a").await;
    let (b, _) = db.seed_workspace("calls-b").await;
    let (pa, pb) = (pbx(&uow, a).await, pbx(&uow, b).await);
    let call = session(a, pa, "crm-1");

    let mut t = uow.tenant(a).await.unwrap();
    t.calls().insert(call.clone(), T0).await.unwrap();
    // What the measures read is what the stored session says.
    let until = call.started_at + time::Duration::seconds(1);
    assert_eq!(
        t.calls().facts(call.started_at, until, 10).await.unwrap(),
        vec![jt_app::ports::calls::CallFact::from(&call)]
    );
    assert!(
        t.calls()
            .facts(until, until + time::Duration::days(1), 10)
            .await
            .unwrap()
            .is_empty()
    );
    // The same crm id twice in a workspace is a conflict; in another workspace it is not.
    let twin = CallSession {
        id: CallId::new_v7(),
        ..call.clone()
    };
    assert_eq!(
        t.calls().insert(twin, T0).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    t.commit().await.unwrap();
    let mut t = uow.tenant(b).await.unwrap();
    t.calls().insert(session(b, pb, "crm-1"), T0).await.unwrap();
    assert_eq!(t.calls().get(call.id).await.unwrap(), None);
    t.commit().await.unwrap();

    let mut t = uow.tenant(a).await.unwrap();
    assert_eq!(t.calls().get(call.id).await.unwrap(), Some(call.clone()));
    assert_eq!(
        t.calls().lock_by_crm_id("crm-1").await.unwrap(),
        Some(call.clone())
    );
    assert!(t.calls().extension_busy("101", None).await.unwrap());
    assert!(
        !t.calls()
            .extension_busy("101", Some(call.id))
            .await
            .unwrap()
    );
    assert_eq!(
        t.calls()
            .count_started(pa, T0, T0 + time::Duration::days(1), None)
            .await
            .unwrap(),
        1
    );
    let turns = vec![
        Turn {
            seq: 0,
            at: T0,
            kind: TurnKind::Event {
                name: "answered".into(),
            },
            text: String::new(),
            meta: TurnMeta::default(),
        },
        Turn {
            seq: 1,
            at: T0 + time::Duration::seconds(3),
            kind: TurnKind::Utterance,
            text: "Evet, buyurun".into(),
            meta: TurnMeta {
                confidence: Some(0.5),
                ..TurnMeta::default()
            },
        },
    ];
    t.calls()
        .append_turns(call.id, turns.clone())
        .await
        .unwrap();
    assert_eq!(
        t.calls()
            .append_turns(call.id, vec![turns[0].clone()])
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    t.commit().await.unwrap();
    let mut t = uow.tenant(a).await.unwrap();
    assert_eq!(t.calls().turns(call.id, None, 10).await.unwrap(), turns);
    assert_eq!(
        t.calls().turns(call.id, Some(0), 10).await.unwrap(),
        turns[1..]
    );
    let mut ended = call.clone();
    ended.state = CallState::Ended;
    ended.ended_at = Some(T0 + time::Duration::minutes(2));
    assert_eq!(t.calls().lock_by_pbx_id("pbx-1").await.unwrap(), None);
    ended.pbx_unique_id = Some("pbx-1".into());
    t.calls().update(ended.clone(), T0).await.unwrap();
    // The PBX's call id, learned from a call event, finds the session again.
    assert_eq!(
        t.calls().lock_by_pbx_id("pbx-1").await.unwrap(),
        Some(ended.clone())
    );
    assert_eq!(
        t.calls()
            .list(CallFilter {
                state: Some(CallState::Ended),
                limit: 10,
                ..CallFilter::default()
            })
            .await
            .unwrap(),
        vec![ended]
    );
    // The call policy is stored beside the other workspace policies without touching them.
    let before = t.workspace_policy().get().await.unwrap();
    let policy = CallPolicy {
        greeting_inbound: "Merhaba".into(),
        estimated_minor_per_minute: 150,
        ..CallPolicy::default()
    };
    t.calls().set_policy(policy.clone(), T0).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(a).await.unwrap();
    assert_eq!(t.calls().policy().await.unwrap(), policy);
    assert_eq!(t.workspace_policy().get().await.unwrap(), before);
    drop(t);
    let mut t = uow.tenant(b).await.unwrap();
    assert_eq!(t.calls().policy().await.unwrap(), CallPolicy::default());
}

#[tokio::test]
async fn rls_hides_other_workspaces_calls_and_down_refuses_live_calls() {
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let (a, _) = db.seed_workspace("calls-rls-a").await;
    let (b, _) = db.seed_workspace("calls-rls-b").await;
    let pa = pbx(&uow, a).await;
    let mut t = uow.tenant(a).await.unwrap();
    t.calls()
        .insert(session(a, pa, "crm-live"), T0)
        .await
        .unwrap();
    t.commit().await.unwrap();
    for table in [
        "call_sessions",
        "call_turns",
        "call_commands",
        "call_duty",
        "call_bridge_events",
    ] {
        let mut tx = TenantTx::begin(&db.pool, b).await.unwrap();
        let n: i64 = sqlx::query_scalar(&format!("select count(*) from {table}"))
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(n, 0, "{table}");
        tx.rollback().await.unwrap();
    }
    // A session of another workspace's capability breaks the composite foreign key.
    let mut t = uow.tenant(b).await.unwrap();
    assert!(t.calls().insert(session(b, pa, "crm-x"), T0).await.is_err());
    drop(t);
    let down = include_str!("../../../../migrations/0015_voice_calls.down.sql");
    let err = sqlx::raw_sql(down).execute(&db.pool).await.unwrap_err();
    assert!(err.to_string().contains("not ended"), "{err}");
}

async fn voice_bridge(uow: &PgUnitOfWork, ws: WorkspaceId, extension: &str) -> CapabilityId {
    let c = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "voice_bridge".into(),
            name: format!("Voice bridge {extension}"),
            external_id: Some(extension.into()),
            ..NewCapability::default()
        },
        T0,
    )
    .unwrap();
    let mut t = uow.tenant(ws).await.unwrap();
    t.capabilities().insert(c.clone(), None).await.unwrap();
    t.commit().await.unwrap();
    c.id
}

#[tokio::test]
async fn bridge_commands_lease_in_queue_order_and_events_are_noted_once() {
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let (a, _) = db.seed_workspace("bridge-a").await;
    let bridge = voice_bridge(&uow, a, "101").await;
    let other = voice_bridge(&uow, a, "102").await;
    let call = CallSession {
        mode: CallMode::Agent,
        bridge_call_id: Some("b-1".into()),
        crm_id: None,
        ..session(a, bridge, "unused")
    };
    let mut t = uow.tenant(a).await.unwrap();
    t.calls().insert(call.clone(), T0).await.unwrap();
    assert_eq!(
        t.calls().lock_by_bridge_id("b-1").await.unwrap(),
        Some(call.clone())
    );
    assert_eq!(t.calls().lock_by_bridge_id("b-2").await.unwrap(), None);
    // Queued together, handed out in their queue order whatever their ids: the closing, then the
    // hangup, whose id sorts first.
    let (hangup, closing) = (
        CallCommandId(Uuid::from_u128(1)),
        CallCommandId(Uuid::from_u128(2)),
    );
    t.calls()
        .enqueue_commands(
            call.id,
            vec![
                (
                    closing,
                    Command::Play {
                        seq: 3,
                        clip: PlayKind::Closing,
                        index: 0,
                        text: "İyi günler.".into(),
                    },
                ),
                (hangup, Command::Hangup),
            ],
            T0,
        )
        .await
        .unwrap();
    assert_eq!(
        t.calls()
            .enqueue_commands(call.id, vec![(hangup, Command::Hangup)], T0)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    t.commit().await.unwrap();

    let later = |s: i64| T0 + time::Duration::seconds(s);
    let mut t = uow.tenant(a).await.unwrap();
    // Another bridge's poll takes nothing of this one's calls.
    assert!(
        t.calls()
            .take_commands(other, later(1), later(-9), 10)
            .await
            .unwrap()
            .is_empty()
    );
    let taken = t
        .calls()
        .take_commands(bridge, later(1), later(-9), 10)
        .await
        .unwrap();
    assert_eq!(
        taken.iter().map(|q| q.id).collect::<Vec<_>>(),
        [closing, hangup]
    );
    assert_eq!(taken[0].call_id, call.id);
    assert_eq!(taken[0].bridge_call_id.as_deref(), Some("b-1"));
    assert!(matches!(taken[1].command, Command::Hangup));
    // Leased: not again until the lease is older than the cut-off.
    assert!(
        t.calls()
            .take_commands(bridge, later(5), later(-5), 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        !t.calls()
            .ack_command(other, closing, later(6))
            .await
            .unwrap()
    );
    assert!(
        t.calls()
            .ack_command(bridge, closing, later(6))
            .await
            .unwrap()
    );
    assert!(
        !t.calls()
            .ack_command(bridge, closing, later(7))
            .await
            .unwrap()
    );
    // Unacknowledged past the cut-off: handed out again.
    let again = t
        .calls()
        .take_commands(bridge, later(12), later(2), 10)
        .await
        .unwrap();
    assert_eq!(again.iter().map(|q| q.id).collect::<Vec<_>>(), [hangup]);

    // An event is noted once.
    assert!(
        t.calls()
            .note_bridge_event(bridge, "b-1", 1, "ringing", later(1))
            .await
            .unwrap()
    );
    assert!(
        !t.calls()
            .note_bridge_event(bridge, "b-1", 1, "ringing", later(2))
            .await
            .unwrap()
    );
    assert!(
        t.calls()
            .note_bridge_event(bridge, "b-1", 2, "answered", later(2))
            .await
            .unwrap()
    );
    t.commit().await.unwrap();
}

/// A dial is acknowledged as it is taken: a bridge that took it and restarted before acknowledging
/// it must not ring the person twice. The commands after it are handed out again past their lease.
#[tokio::test]
async fn a_dial_is_taken_at_most_once() {
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let (a, _) = db.seed_workspace("bridge-dial").await;
    let bridge = voice_bridge(&uow, a, "101").await;
    let call = agent_call(a, bridge, "b-1");
    let (dial, hangup) = (
        CallCommandId(Uuid::from_u128(1)),
        CallCommandId(Uuid::from_u128(2)),
    );
    let mut t = uow.tenant(a).await.unwrap();
    t.calls().insert(call.clone(), T0).await.unwrap();
    t.calls()
        .enqueue_commands(
            call.id,
            vec![
                (
                    dial,
                    Command::Dial {
                        to_e164: call.counterpart_e164.clone(),
                        plan: call.plan.clone().unwrap(),
                        script: Default::default(),
                    },
                ),
                (hangup, Command::Hangup),
            ],
            T0,
        )
        .await
        .unwrap();
    t.commit().await.unwrap();

    let later = |s: i64| T0 + time::Duration::seconds(s);
    let mut t = uow.tenant(a).await.unwrap();
    let taken = t
        .calls()
        .take_commands(bridge, later(1), later(-9), 10)
        .await
        .unwrap();
    assert_eq!(
        taken.iter().map(|q| q.id).collect::<Vec<_>>(),
        [dial, hangup]
    );
    // Past the lease: the hangup again, never the dial.
    let again = t
        .calls()
        .take_commands(bridge, later(12), later(2), 10)
        .await
        .unwrap();
    assert_eq!(again.iter().map(|q| q.id).collect::<Vec<_>>(), [hangup]);
    // The dial reads acknowledged: the bridge's late command_done changes nothing.
    assert!(
        !t.calls()
            .ack_command(bridge, dial, later(13))
            .await
            .unwrap()
    );
    assert!(
        t.calls()
            .ack_command(bridge, hangup, later(13))
            .await
            .unwrap()
    );
    t.commit().await.unwrap();
}

/// A poll takes at most its limit, in queue order; the commands it leaves wait, untaken, for the
/// next poll.
#[tokio::test]
async fn bridge_commands_take_at_most_the_limit() {
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let (a, _) = db.seed_workspace("bridge-limit").await;
    let bridge = voice_bridge(&uow, a, "101").await;
    let call = CallSession {
        mode: CallMode::Agent,
        bridge_call_id: Some("b-1".into()),
        crm_id: None,
        ..session(a, bridge, "unused")
    };
    // Four commands, queued in the opposite order of their ids.
    let ids: Vec<CallCommandId> = (1..=4u128)
        .rev()
        .map(|n| CallCommandId(Uuid::from_u128(n)))
        .collect();
    let mut t = uow.tenant(a).await.unwrap();
    t.calls().insert(call.clone(), T0).await.unwrap();
    t.calls()
        .enqueue_commands(
            call.id,
            ids.iter().map(|id| (*id, Command::Hangup)).collect(),
            T0,
        )
        .await
        .unwrap();
    t.commit().await.unwrap();

    let later = |s: i64| T0 + time::Duration::seconds(s);
    let take = |at: i64| {
        let uow = uow.clone();
        async move {
            let mut t = uow.tenant(a).await.unwrap();
            let taken = t
                .calls()
                .take_commands(bridge, later(at), later(at - 10), 2)
                .await
                .unwrap();
            t.commit().await.unwrap();
            taken.into_iter().map(|q| q.id).collect::<Vec<_>>()
        }
    };
    assert_eq!(take(1).await, ids[..2]);
    assert_eq!(take(2).await, ids[2..]);
    assert!(take(3).await.is_empty());
}

/// An agent's call of `ws` through `bridge`, known to the bridge as `bridge_call_id`.
fn agent_call(ws: WorkspaceId, bridge: CapabilityId, bridge_call_id: &str) -> CallSession {
    CallSession {
        mode: CallMode::Agent,
        bridge_call_id: Some(bridge_call_id.into()),
        crm_id: None,
        plan: Some(CallPlan {
            opening: "Merhaba Ada Hanım, ben Acme'nin dijital asistanıyım.".into(),
            goal: "Ada Hanım'ın randevusunu teyit etmek".into(),
            holding: vec!["Bir saniye lütfen.".into()],
            fallback: vec![],
            closing: "İyi günler.".into(),
            max_duration_s: 300,
            language: "tr".into(),
            disclose_assistant: true,
            hotwords: Vec::new(),
        }),
        ..session(ws, bridge, "unused")
    }
}

#[tokio::test]
async fn live_calls_cut_turns_purged_commands_and_live_workspaces() {
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let (a, _) = db.seed_workspace("live-a").await;
    let (b, _) = db.seed_workspace("live-b").await;
    let bridge = voice_bridge(&uow, a, "101").await;
    let pb = pbx(&uow, b).await;
    let live = agent_call(a, bridge, "b-live");
    let ended = CallSession {
        id: CallId::new_v7(),
        state: CallState::Ended,
        started_at: T0 - time::Duration::minutes(5),
        ..agent_call(a, bridge, "b-ended")
    };
    let mut t = uow.tenant(a).await.unwrap();
    t.calls().insert(ended.clone(), T0).await.unwrap();
    t.calls().insert(live.clone(), T0).await.unwrap();
    // Only the call on the line is live.
    assert_eq!(t.calls().live().await.unwrap(), vec![live.clone()]);
    let said = Turn {
        seq: 0,
        at: T0,
        kind: TurnKind::Say {
            by: jt_app::ports::calls::Speaker::Agent,
        },
        text: "Randevunuz perşembe.".into(),
        meta: TurnMeta {
            latency_ms: Some(2_000),
            ..TurnMeta::default()
        },
    };
    t.calls()
        .append_turns(live.id, vec![said.clone()])
        .await
        .unwrap();
    // The caller cut the sentence: only its measurement changes.
    assert!(t.calls().mark_interrupted(live.id, 0, 11).await.unwrap());
    assert!(!t.calls().mark_interrupted(live.id, 9, 11).await.unwrap());
    let turns = t.calls().turns(live.id, None, 10).await.unwrap();
    assert_eq!(
        turns,
        [Turn {
            meta: TurnMeta {
                interrupted_at_char: Some(11),
                latency_ms: Some(2_000),
                ..TurnMeta::default()
            },
            ..said
        }]
    );
    t.calls()
        .enqueue_commands(
            ended.id,
            vec![(CallCommandId::new_v7(), Command::Hangup)],
            T0 - time::Duration::days(8),
        )
        .await
        .unwrap();
    t.calls()
        .enqueue_commands(
            live.id,
            vec![(CallCommandId::new_v7(), Command::Hangup)],
            T0,
        )
        .await
        .unwrap();
    t.commit().await.unwrap();
    // A rep's call on the line is no agent's call.
    let mut t = uow.tenant(b).await.unwrap();
    t.calls().insert(session(b, pb, "crm-b"), T0).await.unwrap();
    t.commit().await.unwrap();
    let mut p = uow.platform().await.unwrap();
    assert_eq!(p.workspaces_with_live_agent_calls().await.unwrap(), [a]);
    drop(p);
    // Commands queued more than a week ago are purged, acknowledged or not; the rest stay.
    let mut t = uow.tenant(a).await.unwrap();
    assert_eq!(
        t.calls()
            .purge_commands(T0 - time::Duration::days(7))
            .await
            .unwrap(),
        1
    );
    t.commit().await.unwrap();
    let mut tx = TenantTx::begin(&db.pool, a).await.unwrap();
    let left: Vec<Uuid> = sqlx::query_scalar("select call_id from call_commands")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(left, [live.id.as_uuid()]);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn erasure_scrubs_a_calls_plan_commands_and_bridge_notes() {
    use jt_app::usecases::inbox::{erasure, people};
    let db = TestDb::new().await;
    let uow = std::sync::Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let deps = jt_testkit::fakes::deps(uow.clone());
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: Actor::Human { user_id: f.user },
        permissions: jt_tenancy::SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: T0,
        agent_connection_id: None,
    };
    let person = |name: &str, phone: &str| {
        let (deps, ctx) = (&deps, &ctx);
        let body = serde_json::json!({
            "display_name": name,
            "identities": [{ "channel": "phone", "value": phone }],
            "source": "form",
        });
        async move {
            people::create(deps, ctx, serde_json::from_value(body).unwrap())
                .await
                .unwrap()
                .person
                .id
        }
    };
    let erased = person("Ada", "05321234567").await;
    let kept = person("Bora", "05329876543").await;
    let bridge = voice_bridge(&uow, f.ws, "101").await;
    let mut ids = Vec::new();
    for (who, number, bridge_call_id) in [
        (erased, "+905321234567", "b-erased"),
        (kept, "+905329876543", "b-kept"),
    ] {
        let call = CallSession {
            person_id: Some(who),
            counterpart_e164: number.into(),
            ..agent_call(f.ws, bridge, bridge_call_id)
        };
        // Judged once it was over, with a note that names the person.
        let call = CallSession {
            review: Some(jt_app::ports::calls::Review {
                marks: vec![],
                score: 60,
                note: "Ada Hanım'ı dinle".into(),
                worker: Some("agent:w".into()),
                by: call.placed_by.clone(),
                at: T0,
            }),
            ..call
        };
        let mut t = uow.tenant(f.ws).await.unwrap();
        t.calls().insert(call.clone(), T0).await.unwrap();
        t.calls()
            .enqueue_commands(
                call.id,
                vec![
                    (
                        CallCommandId::new_v7(),
                        Command::Dial {
                            to_e164: number.into(),
                            plan: call.plan.clone().unwrap(),
                            script: Default::default(),
                        },
                    ),
                    (
                        CallCommandId::new_v7(),
                        Command::Say {
                            seq: 2,
                            text: "Ada Hanım, randevunuz perşembe.".into(),
                            allow_barge_in: true,
                        },
                    ),
                ],
                T0,
            )
            .await
            .unwrap();
        assert!(
            t.calls()
                .note_bridge_event(bridge, bridge_call_id, 1, "answered", T0)
                .await
                .unwrap()
        );
        t.commit().await.unwrap();
        ids.push(call.id);
    }
    erasure::erase(&deps, &ctx, erased, erasure::EraseInput { confirm: true })
        .await
        .unwrap();
    let mut tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
    let commands: Vec<(Uuid, String)> =
        sqlx::query_as("select call_id, payload::text from call_commands order by seq")
            .fetch_all(tx.conn())
            .await
            .unwrap();
    // The erased person's dial (the number, the plan) and sentence are gone; the other's stay.
    assert_eq!(commands.len(), 2);
    assert!(commands.iter().all(|(call, _)| *call == ids[1].as_uuid()));
    assert!(commands[0].1.contains("5329876543"));
    let notes: Vec<String> = sqlx::query_scalar("select bridge_call_id from call_bridge_events")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(notes, ["b-kept"]);
    let (number, plan, data): (String, Option<serde_json::Value>, String) = sqlx::query_as(
        "select counterpart_e164, data -> 'plan', data::text from call_sessions where id = $1",
    )
    .bind(ids[0].as_uuid())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(number, "");
    assert_eq!(plan, Some(serde_json::Value::Null));
    assert!(!data.contains("5321234567"), "{data}");
    assert!(!data.contains("Ada"), "{data}");
    let kept_plan: Option<serde_json::Value> =
        sqlx::query_scalar("select data -> 'plan' from call_sessions where id = $1")
            .bind(ids[1].as_uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_ne!(kept_plan, Some(serde_json::Value::Null));
    tx.rollback().await.unwrap();
    // The scrubbed session still decodes.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let session = t.calls().get(ids[0]).await.unwrap().unwrap();
    assert_eq!(session.plan, None);
    assert!(session.counterpart_e164.is_empty());
    // The score still counts; what was written about the call is gone with the person.
    let review = session.review.unwrap();
    assert_eq!((review.score, review.note.as_str()), (60, ""));
    let since = T0 - time::Duration::days(1);
    let mine = t.calls().reviewed("agent:w", since).await.unwrap();
    assert_eq!(mine.len(), 2);
    let since = T0 + time::Duration::days(1);
    assert!(
        t.calls()
            .reviewed("agent:w", since)
            .await
            .unwrap()
            .is_empty()
    );
    let nobody = t.calls().reviewed("agent:x", T0 - time::Duration::days(1));
    assert!(nobody.await.unwrap().is_empty());
}

#[tokio::test]
async fn queue_items_are_handed_out_by_priority_then_time_and_leave_with_their_person() {
    use jt_app::ports::calls::{
        ItemState, QueueItem, QueueItemId, Worker, WorkerKind, WorkerState,
    };
    use jt_app::usecases::inbox::{erasure, people};
    use time::Duration;
    let db = TestDb::new().await;
    let uow = std::sync::Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let (other, _) = db.seed_workspace("queues-other").await;
    let deps = jt_testkit::fakes::deps(uow.clone());
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: Actor::Human { user_id: f.user },
        permissions: jt_tenancy::SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: T0,
        agent_connection_id: None,
    };
    let mut persons = Vec::new();
    for (name, phone) in [("Ada", "05321234567"), ("Bora", "05329876543")] {
        let body = serde_json::json!({
            "display_name": name,
            "identities": [{ "channel": "phone", "value": phone }],
            "source": "form",
        });
        persons.push(
            people::create(&deps, &ctx, serde_json::from_value(body).unwrap())
                .await
                .unwrap()
                .person
                .id,
        );
    }
    let item = |queue: &str, person, priority, due_at| QueueItem {
        id: QueueItemId(Uuid::now_v7()),
        workspace_id: f.ws,
        queue: queue.into(),
        person_id: person,
        state: ItemState::Waiting,
        due_at,
        priority,
        attempts: 0,
        note: Some("Renews in May".into()),
        taken_by: None,
        taken_until: None,
        last_call: None,
        closed_reason: None,
        assigned_to: None,
        created_at: T0,
    };
    let low = item("renewals", persons[0], 1, T0 - Duration::hours(2));
    let high = item("vip", persons[1], 9, T0 - Duration::hours(1));
    let later = item("vip", persons[0], 9, T0 + Duration::hours(1));
    let mut t = uow.tenant(f.ws).await.unwrap();
    for i in [&low, &high, &later] {
        t.calls().queue_put((*i).clone(), T0).await.unwrap();
    }
    t.commit().await.unwrap();

    let mut t = uow.tenant(f.ws).await.unwrap();
    assert!(t.calls().queue_has_open("vip", persons[1]).await.unwrap());
    assert!(
        !t.calls()
            .queue_has_open("renewals", persons[1])
            .await
            .unwrap()
    );
    let both = ["renewals".to_owned(), "vip".to_owned()];
    // The higher queue first, though the other's item waited longer; only what is due.
    let first = t
        .calls()
        .queue_next(&both, "user:a", T0)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first, high);
    let mut taken = first;
    taken.take("user:a", T0);
    t.calls().queue_put(taken.clone(), T0).await.unwrap();
    assert_eq!(
        t.calls().queue_next(&both, "user:a", T0).await.unwrap(),
        Some(low.clone())
    );
    assert_eq!(
        t.calls()
            .queue_next(&["vip".to_owned()], "user:a", T0)
            .await
            .unwrap(),
        None
    );
    // An item given to another worker is only theirs.
    let mut given = low.clone();
    given.assign("user:b", T0);
    t.calls().queue_put(given.clone(), T0).await.unwrap();
    assert_eq!(
        t.calls().queue_next(&both, "user:a", T0).await.unwrap(),
        None
    );
    assert_eq!(
        t.calls().queue_next(&both, "user:b", T0).await.unwrap(),
        Some(given)
    );
    t.calls().queue_put(low.clone(), T0).await.unwrap();
    // A taken item left past its hold is handed out again.
    assert_eq!(
        t.calls()
            .queue_next(&["vip".to_owned()], "user:a", T0 + Duration::minutes(16))
            .await
            .unwrap(),
        Some(taken.clone())
    );
    let counts = t.calls().queue_counts(T0).await.unwrap();
    let vip = counts.iter().find(|c| c.queue == "vip").unwrap();
    assert_eq!((vip.due, vip.later, vip.taken), (0, 1, 1));
    assert_eq!(t.calls().queue_lock(taken.id).await.unwrap(), Some(taken));
    assert_eq!(
        t.calls()
            .queue_list(Some("vip"), Some(ItemState::Waiting), 50)
            .await
            .unwrap(),
        vec![later.clone()]
    );
    let worker = Worker {
        key: "user:a".into(),
        kind: WorkerKind::Human,
        state: WorkerState::Break,
        skills: vec!["sales".into()],
        extension: Some("101".into()),
        since: T0,
        days: Default::default(),
        hours: vec![],
        tested: Some(jt_app::ports::calls::line::LineTest {
            line: CapabilityId::new_v7(),
            phone: "101".into(),
            at: T0,
            rang: Some(true),
        }),
    };
    t.calls().worker_put(worker.clone(), T0).await.unwrap();
    assert_eq!(
        t.calls().worker("user:a").await.unwrap(),
        Some(worker.clone())
    );
    assert_eq!(t.calls().workers().await.unwrap(), vec![worker]);
    t.commit().await.unwrap();

    // Another workspace sees none of it.
    let mut t = uow.tenant(other).await.unwrap();
    assert_eq!(
        t.calls().queue_next(&both, "user:a", T0).await.unwrap(),
        None
    );
    assert!(t.calls().queue_counts(T0).await.unwrap().is_empty());
    assert!(t.calls().workers().await.unwrap().is_empty());
    drop(t);

    // An erased person leaves every queue; the other's item stays.
    erasure::erase(
        &deps,
        &ctx,
        persons[0],
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let left = t.calls().queue_list(None, None, 50).await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].person_id, persons[1]);
}

#[tokio::test]
async fn calls_that_came_in_are_kept_once_per_line_call_and_leave_with_their_person() {
    use jt_app::ports::calls::{InboundCall, Reason, Target};
    use jt_app::usecases::inbox::{erasure, people};
    use time::Duration;
    let db = TestDb::new().await;
    let uow = std::sync::Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let (other, _) = db.seed_workspace("inbound-other").await;
    let deps = jt_testkit::fakes::deps(uow.clone());
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: Actor::Human { user_id: f.user },
        permissions: jt_tenancy::SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: T0,
        agent_connection_id: None,
    };
    let body = serde_json::json!({
        "display_name": "Ada",
        "identities": [{ "channel": "phone", "value": "05321234567" }],
        "source": "form",
    });
    let ada = people::create(&deps, &ctx, serde_json::from_value(body).unwrap())
        .await
        .unwrap()
        .person
        .id;
    let call = |call_ref: Option<&str>, person, at| InboundCall {
        id: Uuid::now_v7(),
        workspace_id: f.ws,
        at,
        call_ref: call_ref.map(str::to_owned),
        person_id: person,
        from: "+90532•••4567".into(),
        key: Some("1".into()),
        reason: Reason::Menu,
        to: Target::Voicemail,
        worker: None,
        queue_item: None,
        answered: None,
        answered_at: None,
    };
    let known = call(Some("pbx-1"), Some(ada), T0);
    let unknown = call(None, None, T0 + Duration::minutes(5));
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.calls().inbound_put(known.clone()).await.unwrap();
    t.calls().inbound_put(unknown.clone()).await.unwrap();
    assert_eq!(
        t.calls().inbound_by_ref("pbx-1").await.unwrap(),
        Some(known.clone())
    );
    assert_eq!(t.calls().inbound_by_ref("pbx-2").await.unwrap(), None);
    // The same record written again replaces itself.
    let mut answered = known.clone();
    answered.answered = Some(true);
    answered.reason = Reason::Overflow;
    t.calls().inbound_put(answered.clone()).await.unwrap();
    // Newest first.
    assert_eq!(
        t.calls().inbound_list(50).await.unwrap(),
        vec![unknown.clone(), answered]
    );
    assert_eq!(t.calls().inbound_list(1).await.unwrap().len(), 1);
    // A period takes its first moment and leaves its last out.
    let five = T0 + Duration::minutes(5);
    let within = t.calls().inbound_between(T0, five, 50).await.unwrap();
    assert_eq!(within.len(), 1);
    let within = t
        .calls()
        .inbound_between(T0, five + Duration::seconds(1), 50)
        .await
        .unwrap();
    assert_eq!((within.len(), &within[0]), (2, &unknown));
    // A second record for the same line call is refused.
    let twice = t.calls().inbound_put(call(Some("pbx-1"), None, T0)).await;
    assert!(twice.is_err());
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.calls().inbound_put(known).await.unwrap();
    t.calls().inbound_put(unknown.clone()).await.unwrap();
    t.commit().await.unwrap();

    let mut t = uow.tenant(other).await.unwrap();
    assert!(t.calls().inbound_list(50).await.unwrap().is_empty());
    assert_eq!(t.calls().inbound_by_ref("pbx-1").await.unwrap(), None);
    drop(t);

    erasure::erase(&deps, &ctx, ada, erasure::EraseInput { confirm: true })
        .await
        .unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.calls().inbound_list(50).await.unwrap(), vec![unknown]);
}

#[tokio::test]
async fn a_calls_recording_is_kept_once_found_when_due_and_leaves_with_its_person() {
    use jt_app::ports::calls::CallRecording;
    use jt_app::ports::studio::FileId;
    use jt_app::usecases::inbox::{erasure, people};
    use time::Duration;
    let db = TestDb::new().await;
    let uow = std::sync::Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let (other, _) = db.seed_workspace("recordings-other").await;
    let deps = jt_testkit::fakes::deps(uow.clone());
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: Actor::Human { user_id: f.user },
        permissions: jt_tenancy::SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: T0,
        agent_connection_id: None,
    };
    let body = serde_json::json!({
        "display_name": "Ada",
        "identities": [{ "channel": "phone", "value": "05321234567" }],
        "source": "form",
    });
    let ada = people::create(&deps, &ctx, serde_json::from_value(body).unwrap())
        .await
        .unwrap()
        .person
        .id;
    let bridge = voice_bridge(&uow, f.ws, "101").await;
    let hers = CallSession {
        person_id: Some(ada),
        ..agent_call(f.ws, bridge, "b-hers")
    };
    let nobodys = agent_call(f.ws, bridge, "b-nobodys");
    let recording = |call: CallId, days: i64| CallRecording {
        call,
        file: FileId(Uuid::now_v7()),
        mime: "audio/wav".into(),
        size_bytes: 4096,
        sha256: "a".repeat(64),
        created_at: T0,
        expires_at: T0 + Duration::days(days),
    };
    let (first, second) = (recording(hers.id, 30), recording(nobodys.id, 90));
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.calls().insert(hers.clone(), T0).await.unwrap();
    t.calls().insert(nobodys.clone(), T0).await.unwrap();
    t.calls().recording_put(first.clone()).await.unwrap();
    t.calls().recording_put(second.clone()).await.unwrap();
    t.commit().await.unwrap();

    // One recording a call, and a file is one call's.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let twice = t.calls().recording_put(recording(hers.id, 30)).await;
    assert_eq!(twice.unwrap_err().code, ErrorCode::Conflict);
    drop(t);

    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.calls().recording(hers.id).await.unwrap(),
        Some(first.clone())
    );
    let mut recorded = t
        .calls()
        .recorded(&[hers.id, nobodys.id, CallId::new_v7()])
        .await
        .unwrap();
    recorded.sort();
    let mut both = vec![hers.id, nobodys.id];
    both.sort();
    assert_eq!(recorded, both);
    let stray = FileId(Uuid::now_v7());
    assert_eq!(
        t.calls()
            .recordings_kept(&[first.file, stray])
            .await
            .unwrap(),
        vec![first.file]
    );
    // Due at its last moment, the earliest first.
    let day = Duration::days(1);
    assert!(
        t.calls()
            .recordings_due(T0 + 29 * day, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        t.calls().recordings_due(T0 + 30 * day, 10).await.unwrap(),
        vec![first.clone()]
    );
    assert_eq!(
        t.calls().recordings_due(T0 + 90 * day, 10).await.unwrap(),
        vec![first.clone(), second.clone()]
    );
    assert_eq!(
        t.calls()
            .recordings_due(T0 + 90 * day, 1)
            .await
            .unwrap()
            .len(),
        1
    );
    drop(t);

    // Another workspace sees none of it.
    let mut t = uow.tenant(other).await.unwrap();
    assert_eq!(t.calls().recording(hers.id).await.unwrap(), None);
    assert!(
        t.calls()
            .recordings_kept(&[first.file])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!t.calls().recording_delete(hers.id).await.unwrap());
    drop(t);

    // An erased person's recording goes with them; the other call's stays until deleted.
    erasure::erase(&deps, &ctx, ada, erasure::EraseInput { confirm: true })
        .await
        .unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.calls().recording(hers.id).await.unwrap(), None);
    assert!(
        t.calls()
            .recordings_kept(&[first.file])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(t.calls().recording_delete(nobodys.id).await.unwrap());
    assert!(!t.calls().recording_delete(nobodys.id).await.unwrap());
    assert_eq!(t.calls().recording(nobodys.id).await.unwrap(), None);
}

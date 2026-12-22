//! The voice bridge's surface (V1-T1): its heartbeat verifies the `voice_bridge` capability, its
//! command queue is long-polled with a lease that re-delivers what it never acknowledged, its event
//! batches are applied once per `(bridge_call_id, bridge_seq)`, and its key reaches nothing else.
mod support;

use std::time::Instant;

use jt_app::catalog;
use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::usecases::api_keys::{self, AgentPrincipal, CreateKey};
use jt_app::usecases::calls::bridge::{
    self, CommandsOut, CommandsQuery, EventsInput, RegisterInput,
};
use jt_app::usecases::calls::{self, PlaceInput};
use jt_app::usecases::capabilities::{self, DeclareInput};
use jt_app::usecases::{jobs, work};
use jt_calls::{
    CallCommandId, CallDirection, CallId, CallMetrics, CallMode, CallPlan, CallPurpose,
    CallSession, CallState, Command, RecordingState, TurnClock,
};
use jt_capability::{CapabilityId, EffectiveStatus, Evidence, Reach, StoredStatus};
use jt_ledger::Actor;
use jt_testkit::fakes::FIXED_NOW;
use serde_json::{Value, json};
use support::*;
use time::{Duration, OffsetDateTime};

/// The number the agent calls, as stored.
const E164: &str = "+905321234567";

/// The bridge's key: issued by the owner with `calls.bridge` alone.
async fn bridge_key(w: &World) -> AgentPrincipal {
    let key = api_keys::create(
        &w.deps,
        &w.owner_ctx,
        CreateKey {
            name: "voice bridge".into(),
            scopes: vec!["calls.bridge".into()],
        },
    )
    .await
    .unwrap();
    api_keys::authenticate(&w.deps, &key.plaintext)
        .await
        .unwrap()
}

/// The bridge calling at `now`.
fn bridge_at(key: &AgentPrincipal, now: OffsetDateTime) -> Ctx {
    bridge::ctx_for_bridge(key, now)
}

/// What the bridge reports of itself every 15 seconds, as it sends it.
fn facts_json(extension: &str) -> Value {
    json!({
        "extension": extension,
        "codecs": ["PCMA", "PCMU"],
        "max_calls": 1,
        "stt": { "engine": "vosk", "model": "vosk-model-small-tr-0.3" },
        "tts": { "engine": "piper", "voice": "tr_TR-fahrettin-medium" },
        "version": "0.1.0",
    })
}

fn facts(extension: &str) -> RegisterInput {
    serde_json::from_value(facts_json(extension)).unwrap()
}

/// An active workspace, the bridge's key, and the bridge registered as extension 101 at the fixed
/// time.
async fn rig() -> (World, AgentPrincipal, CapabilityId) {
    let w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    let key = bridge_key(&w).await;
    let out = bridge::register(&w.deps, &bridge_at(&key, FIXED_NOW), facts("101"))
        .await
        .unwrap();
    (w, key, out.capability_id)
}

fn plan() -> CallPlan {
    CallPlan {
        opening: "Merhaba, ben Acme'nin dijital asistanıyım.".into(),
        goal: "Randevuyu teyit etmek".into(),
        holding: vec!["Bir saniye lütfen.".into()],
        fallback: vec![],
        closing: "İyi günler dilerim.".into(),
        max_duration_s: 360,
        language: "tr".into(),
        disclose_assistant: true,
        hotwords: Vec::new(),
    }
}

/// An agent's call through bridge `bridge`, dialing, its `dial` command queued: what placing an
/// agent's call (V1-T2) leaves for the bridge.
async fn dialing(w: &World, bridge: CapabilityId, bridge_call_id: &str) -> CallId {
    let session = CallSession {
        id: CallId::new_v7(),
        workspace_id: w.ws,
        capability_id: bridge,
        direction: CallDirection::Outbound,
        purpose: CallPurpose::Service,
        person_id: None,
        journey_id: None,
        mode: CallMode::Agent,
        state: CallState::Dialing,
        plan: Some(plan()),
        counterpart_e164: E164.into(),
        bridge_call_id: Some(bridge_call_id.into()),
        pbx_unique_id: None,
        crm_id: None,
        agent_connection_id: None,
        placed_by: Actor::System {
            component: "test".into(),
        },
        started_at: FIXED_NOW,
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
        incall: jt_calls::InCall::default(),
    };
    let id = session.id;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.calls().insert(session, FIXED_NOW).await.unwrap();
    r.calls()
        .enqueue_commands(
            id,
            vec![(
                CallCommandId::new_v7(),
                Command::Dial {
                    to_e164: E164.into(),
                    plan: plan(),
                    script: Default::default(),
                },
            )],
            FIXED_NOW,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    id
}

/// One poll at `now` that does not wait.
async fn poll(w: &World, key: &AgentPrincipal, now: OffsetDateTime) -> CommandsOut {
    bridge::commands(&w.deps, &bridge_at(key, now), query(Some(0)))
        .await
        .unwrap()
}

fn query(wait_s: Option<u32>) -> CommandsQuery {
    CommandsQuery {
        wait_s,
        extension: None,
    }
}

/// The kinds of the commands a poll handed out.
fn kinds(out: &CommandsOut) -> Vec<String> {
    out.commands.iter().map(|c| c.kind.clone()).collect()
}

fn batch(events: Value) -> EventsInput {
    serde_json::from_value(json!({ "events": events })).unwrap()
}

/// `seconds` after the fixed time, as the RFC 3339 an event carries.
fn at(seconds: i64) -> String {
    (FIXED_NOW + Duration::seconds(seconds))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

fn later(seconds: i64) -> OffsetDateTime {
    FIXED_NOW + Duration::seconds(seconds)
}

async fn capability(w: &World, id: CapabilityId, now: OffsetDateTime) -> (EffectiveStatus, Value) {
    let out = capabilities::get(&w.deps, &support::at(&w.owner_ctx, now), id)
        .await
        .unwrap();
    (
        out.effective_status,
        serde_json::to_value(out.capability).unwrap(),
    )
}

/// The voice-bridge items of what is pending for the owner at `now`.
async fn offline_items(w: &World, now: OffsetDateTime) -> Vec<Value> {
    let pending = work::pending(&w.deps, &support::at(&w.owner_ctx, now))
        .await
        .unwrap();
    serde_json::to_value(pending.items)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "voice_bridge_offline")
        .cloned()
        .collect()
}

#[tokio::test]
async fn register_verifies_capability_and_records_facts() {
    let w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    let key = bridge_key(&w).await;
    let out = bridge::register(&w.deps, &bridge_at(&key, FIXED_NOW), facts("101"))
        .await
        .unwrap();
    assert_eq!(out.status, EffectiveStatus::Verified);
    assert_eq!(out.heartbeat_s, 15);

    // The first registration declared the capability: reached like a device, its extension as
    // its external id, verified now, the facts the bridge reported under `bridge`.
    let (status, c) = capability(&w, out.capability_id, FIXED_NOW).await;
    assert_eq!(status, EffectiveStatus::Verified);
    assert_eq!(c["kind_key"], "voice_bridge");
    assert_eq!(c["reach"], json!(Reach::Device));
    assert_eq!(c["external_id"], "101");
    assert_eq!(c["status"], json!(StoredStatus::Verified));
    assert_eq!(c["last_verified_at"], json!(at(0)));
    assert_eq!(
        c["connector_public"]["bridge"],
        json!({
            "extension": "101",
            "codecs": ["PCMA", "PCMU"],
            "max_calls": 1,
            "stt": { "engine": "vosk", "model": "vosk-model-small-tr-0.3" },
            "tts": { "engine": "piper", "voice": "tr_TR-fahrettin-medium" },
            "version": "0.1.0",
        })
    );
    let declared = w.entries("capability.declare");
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].payload["kind_key"], "voice_bridge");
    let online = w.entries("calls.bridge.online");
    assert_eq!(online.len(), 1);
    assert_eq!(online[0].payload["capability_id"], json!(out.capability_id));
    assert_eq!(online[0].payload["extension"], "101");
    assert_eq!(online[0].payload["version"], "0.1.0");
    assert!(matches!(online[0].actor, Actor::System { .. }));

    // The next heartbeat finds the same capability and only moves its time; a new version is
    // recorded; a heartbeat that changes no status writes no ledger entry.
    let mut newer = facts("101");
    newer.version = "0.1.1".into();
    let again = bridge::register(&w.deps, &bridge_at(&key, later(15)), newer)
        .await
        .unwrap();
    assert_eq!(again.capability_id, out.capability_id);
    let (_, c) = capability(&w, out.capability_id, later(15)).await;
    assert_eq!(c["last_verified_at"], json!(at(15)));
    assert_eq!(c["connector_public"]["bridge"]["version"], "0.1.1");
    assert_eq!(w.entries("calls.bridge.online").len(), 1);
    assert_eq!(w.entries("capability.declare").len(), 1);

    // A bridge the owner declared in the panel is the one its extension's bridge verifies.
    let mine = capabilities::declare(
        &w.deps,
        &w.owner_ctx,
        DeclareInput {
            external_id: Some("102".into()),
            ..declaring("voice_bridge", "İkinci hat")
        },
    )
    .await
    .unwrap();
    assert_eq!(mine.capability.reach, Reach::Device);
    let second = bridge::register(&w.deps, &bridge_at(&key, later(20)), facts("102"))
        .await
        .unwrap();
    assert_eq!(second.capability_id, mine.capability.id);
    assert_eq!(w.entries("capability.declare").len(), 2);

    // Malformed facts are refused, naming the field.
    for (field, bad) in [
        ("extension", json!({ "extension": "10a" })),
        ("extension", json!({ "extension": "" })),
        ("max_calls", json!({ "max_calls": 0 })),
        ("version", json!({ "version": "" })),
        (
            "stt.engine",
            json!({ "stt": { "engine": "", "model": "m" } }),
        ),
        (
            "tts.voice",
            json!({ "tts": { "engine": "piper", "voice": "a\nb" } }),
        ),
        ("codecs", json!({ "codecs": ["PCMA", "x y"] })),
    ] {
        let mut input = facts_json("101");
        for (k, v) in bad.as_object().unwrap() {
            input[k] = v.clone();
        }
        let input: RegisterInput = serde_json::from_value(input).unwrap();
        let e = err(bridge::register(&w.deps, &bridge_at(&key, later(25)), input).await);
        assert_invalid(&e, field);
    }
    // Nothing the bridge reported carries its key.
    let token = format!("{}", w.entries("calls.bridge.online")[0].payload);
    assert!(!token.contains("jt_live_"), "{token}");
}

#[tokio::test]
async fn stale_after_60s_unreachable_after_10m() {
    let (w, key, bridge) = rig().await;
    // A minute after its heartbeat it is still verified; a second more and it is stale, and the
    // agent is told the bridge is offline.
    assert_eq!(
        capability(&w, bridge, later(60)).await.0,
        EffectiveStatus::Verified
    );
    assert!(offline_items(&w, later(60)).await.is_empty());
    assert_eq!(
        capability(&w, bridge, later(61)).await.0,
        EffectiveStatus::Stale
    );
    let items = offline_items(&w, later(61)).await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["capability_id"], json!(bridge));
    assert_eq!(items[0]["priority"], 2);
    assert_eq!(items[0]["last_seen_at"], json!(at(0)));
    // Never a request to verify it by evidence: only its heartbeat verifies it.
    let pending = work::pending(&w.deps, &support::at(&w.owner_ctx, later(61)))
        .await
        .unwrap();
    assert!(
        !serde_json::to_string(&pending.items)
            .unwrap()
            .contains("verify_capability")
    );

    // The health job leaves it stale until ten minutes have passed, then marks it unreachable,
    // once.
    let run = jobs::run_voice_bridge_health(&w.deps, later(9 * 60)).await;
    assert_eq!(run, jobs::JobReport::default());
    assert_eq!(
        capability(&w, bridge, later(9 * 60)).await.0,
        EffectiveStatus::Stale
    );
    let run = jobs::run_voice_bridge_health(&w.deps, later(10 * 60 + 1)).await;
    assert_eq!((run.touched, run.changed, run.failed), (1, 1, 0));
    let (status, c) = capability(&w, bridge, later(10 * 60 + 1)).await;
    assert_eq!(status, EffectiveStatus::Unreachable);
    // Its last heartbeat stays readable: when it was last heard.
    assert_eq!(c["last_verified_at"], json!(at(0)));
    let offline = w.entries("calls.bridge.offline");
    assert_eq!(offline.len(), 1);
    assert_eq!(offline[0].payload["capability_id"], json!(bridge));
    let run = jobs::run_voice_bridge_health(&w.deps, later(11 * 60)).await;
    assert_eq!(run, jobs::JobReport::default());
    assert_eq!(w.entries("calls.bridge.offline").len(), 1);
    assert_eq!(offline_items(&w, later(11 * 60)).await.len(), 1);

    // Its next registration brings it back.
    bridge::register(&w.deps, &bridge_at(&key, later(12 * 60)), facts("101"))
        .await
        .unwrap();
    assert_eq!(
        capability(&w, bridge, later(12 * 60)).await.0,
        EffectiveStatus::Verified
    );
    assert_eq!(w.entries("calls.bridge.online").len(), 2);
    assert!(offline_items(&w, later(12 * 60)).await.is_empty());
}

#[tokio::test]
async fn commands_long_poll_returns_within_wait_plus_one() {
    let (w, key, bridge) = rig().await;
    // Nothing queued: the poll waits for its time, then answers that it timed out.
    let started = Instant::now();
    let out = bridge::commands(&w.deps, &bridge_at(&key, FIXED_NOW), query(Some(1)))
        .await
        .unwrap();
    let took = started.elapsed();
    assert!(out.commands.is_empty());
    assert!(out.timed_out);
    assert!(took >= std::time::Duration::from_millis(900), "{took:?}");
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    // No wait: at once.
    let started = Instant::now();
    assert!(poll(&w, &key, FIXED_NOW).await.timed_out);
    assert!(started.elapsed() < std::time::Duration::from_millis(500));

    // A command queued while the bridge waits is handed out at once, long before the wait ends.
    let deps = w.deps.clone();
    let waiting_ctx = bridge_at(&key, FIXED_NOW);
    let started = Instant::now();
    let waiting =
        tokio::spawn(async move { bridge::commands(&deps, &waiting_ctx, query(Some(5))).await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let call = dialing(&w, bridge, "b-1").await;
    let out = waiting.await.unwrap().unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(!out.timed_out);
    assert_eq!(kinds(&out), ["dial"]);
    assert_eq!(out.commands[0].call_id, call);
    assert_eq!(out.commands[0].bridge_call_id.as_deref(), Some("b-1"));
    // The bridge dials the number itself: it is the one place it is handed out.
    assert_eq!(out.commands[0].payload["to_e164"], E164);
    assert_eq!(out.commands[0].payload["plan"]["opening"], plan().opening);

    // A wait over 25 seconds is cut to 25, not refused.
    dialing(&w, bridge, "b-2").await;
    let out = bridge::commands(&w.deps, &bridge_at(&key, FIXED_NOW), query(Some(600)))
        .await
        .unwrap();
    assert_eq!(kinds(&out), ["dial"]);
    assert_eq!(bridge::MAX_WAIT_S, 25);
}

#[tokio::test]
async fn unacked_command_redelivered_after_10s() {
    // The contract (review of D, M2): a command other than a dial that is not acknowledged within
    // ten seconds of being taken is handed out again; a dial never is (it is acknowledged as it
    // is taken). A poll leases as of its context's time plus the real time it took, so the checks
    // keep a second from the ten-second edge (at 11 s exactly a slow poll could read the lease
    // as run out).
    let (w, key, bridge) = rig().await;
    let call = dialing(&w, bridge, "b-1").await;
    assert_eq!(kinds(&poll(&w, &key, FIXED_NOW).await), ["dial"]);
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.calls()
        .enqueue_commands(
            call,
            vec![(CallCommandId::new_v7(), Command::Hangup)],
            later(1),
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    let first = poll(&w, &key, later(1)).await;
    assert_eq!(kinds(&first), ["hangup"]);
    let id = first.commands[0].id;
    // Taken: not handed out again while its lease runs.
    assert!(poll(&w, &key, later(6)).await.commands.is_empty());
    assert!(poll(&w, &key, later(10)).await.commands.is_empty());
    // Not acknowledged within ten seconds: the hangup is handed out again, the same command; the
    // dial, taken 12 s ago and never acknowledged by the bridge, is not.
    let again = poll(&w, &key, later(12)).await;
    assert_eq!(kinds(&again), ["hangup"]);
    assert_eq!(again.commands[0].id, id);
    assert_eq!(again.commands[0].call_id, call);

    // Acknowledged: never again.
    let out = bridge::events(
        &w.deps,
        &bridge_at(&key, later(13)),
        batch(json!([
            { "bridge_call_id": "b-1", "bridge_seq": 1, "at": at(13), "kind": "command_done", "id": id },
        ])),
    )
    .await
    .unwrap();
    assert_eq!(out.accepted, 1);
    assert!(poll(&w, &key, later(30)).await.commands.is_empty());
    assert!(poll(&w, &key, later(300)).await.commands.is_empty());
}

#[tokio::test]
async fn a_dial_is_handed_out_at_most_once() {
    // A bridge that took a dial and restarted before acknowledging it must not ring the person
    // twice: a dial is acknowledged as it is taken, and its late command_done changes nothing.
    let (w, key, bridge) = rig().await;
    dialing(&w, bridge, "b-1").await;
    let first = poll(&w, &key, FIXED_NOW).await;
    assert_eq!(kinds(&first), ["dial"]);
    for t in [11, 30, 300] {
        assert!(poll(&w, &key, later(t)).await.commands.is_empty(), "{t}");
    }
    let out = bridge::events(
        &w.deps,
        &bridge_at(&key, later(301)),
        batch(json!([
            { "bridge_call_id": "b-1", "bridge_seq": 1, "at": at(301), "kind": "command_done", "id": first.commands[0].id },
        ])),
    )
    .await
    .unwrap();
    assert_eq!(out.accepted, 1);
    assert!(poll(&w, &key, later(400)).await.commands.is_empty());
}

#[tokio::test]
async fn events_batch_is_idempotent() {
    let (w, key, bridge) = rig().await;
    let call = dialing(&w, bridge, "b-1").await;
    assert_eq!(kinds(&poll(&w, &key, FIXED_NOW).await), ["dial"]);
    let events = json!([
        { "bridge_call_id": "b-1", "bridge_seq": 1, "at": at(2), "kind": "ringing" },
        { "bridge_call_id": "b-1", "bridge_seq": 2, "at": at(4), "kind": "answered" },
        { "bridge_call_id": "b-1", "bridge_seq": 3, "at": at(6), "kind": "utterance",
          "text": "Evet, buyurun", "is_final": true, "confidence": 0.8, "stt_ms": 180 },
        { "bridge_call_id": "b-unknown", "bridge_seq": 1, "at": at(6), "kind": "ringing" },
    ]);
    let out = bridge::events(&w.deps, &bridge_at(&key, later(7)), batch(events.clone()))
        .await
        .unwrap();
    assert_eq!(
        (out.accepted, out.duplicates, out.unmatched),
        (3, 0, 1),
        "{out:?}"
    );
    let shown = calls::get(&w.deps, &w.owner_ctx, call).await.unwrap();
    assert_eq!(shown.call["state"], "live");
    assert_eq!(shown.call["answered_at"], json!(at(4)));
    let turns: Vec<(u32, String)> = shown
        .turns
        .iter()
        .map(|t| (t.seq, t.text.clone()))
        .collect();
    assert_eq!(
        turns,
        [
            (0, String::new()),
            (1, plan().opening),
            (2, "Evet, buyurun".to_owned()),
        ]
    );
    // The answer queued the plan's opening for the bridge to play.
    let queued = poll(&w, &key, later(7)).await;
    assert_eq!(kinds(&queued), ["play"]);
    assert_eq!(queued.commands[0].payload["clip"], "opening");
    assert_eq!(queued.commands[0].payload["text"], plan().opening);

    // The same batch again changes nothing.
    let out = bridge::events(&w.deps, &bridge_at(&key, later(8)), batch(events))
        .await
        .unwrap();
    assert_eq!(
        (out.accepted, out.duplicates, out.unmatched),
        (0, 3, 1),
        "{out:?}"
    );
    let again = calls::get(&w.deps, &w.owner_ctx, call).await.unwrap();
    assert_eq!(again.turns, shown.turns);
    assert_eq!(again.call, shown.call);
    // Nothing new is queued (the dial and the opening are still leased).
    assert!(poll(&w, &key, later(9)).await.commands.is_empty());

    // A batch that repeats one event and adds one applies only the new one, whatever its order.
    let out = bridge::events(
        &w.deps,
        &bridge_at(&key, later(10)),
        batch(json!([
            { "bridge_call_id": "b-1", "bridge_seq": 4, "at": at(9), "kind": "dtmf", "digit": "5" },
            { "bridge_call_id": "b-1", "bridge_seq": 3, "at": at(6), "kind": "utterance",
              "text": "Evet, buyurun", "is_final": true },
        ])),
    )
    .await
    .unwrap();
    assert_eq!((out.accepted, out.duplicates), (1, 1), "{out:?}");
    let turns = calls::get(&w.deps, &w.owner_ctx, call).await.unwrap().turns;
    assert_eq!(turns.len(), 4);
    assert_eq!(turns[3].text, "5");

    // A malformed batch is refused whole, naming the event.
    let e = err(
        bridge::events(
            &w.deps,
            &bridge_at(&key, later(11)),
            batch(json!([
                { "bridge_call_id": "b-1", "bridge_seq": 5, "at": at(10), "kind": "silence", "ms": 6000 },
                { "bridge_call_id": "", "bridge_seq": 6, "at": at(10), "kind": "ringing" },
            ])),
        )
        .await,
    );
    assert_invalid(&e, "events[1].bridge_call_id");
    assert_eq!(
        calls::get(&w.deps, &w.owner_ctx, call)
            .await
            .unwrap()
            .turns
            .len(),
        4
    );
}

#[tokio::test]
async fn bridge_key_cannot_call_other_tools() {
    let (w, key, bridge) = rig().await;
    let ctx = bridge_at(&key, FIXED_NOW);
    assert_eq!(
        ctx.permissions,
        [jt_tenancy::Permission::CallsBridge].into()
    );
    // Not an agent: it is never an agent connection, and never counts as one checking in.
    assert!(matches!(ctx.actor, Actor::System { .. }));
    assert_eq!(ctx.agent_connection_id, None);

    // The bridge's key places no call, reads no call, no pending work and no capability.
    let place: PlaceInput = serde_json::from_value(json!({
        "phone": E164, "purpose": "service", "mode": "human", "rep_extension": "101",
    }))
    .unwrap();
    assert_forbidden(&err(calls::place(&w.deps, &ctx, place).await), "calls.work");
    assert_forbidden(
        &err(calls::list(&w.deps, &ctx, Default::default()).await),
        "calls.work",
    );
    assert_forbidden(&err(work::pending(&w.deps, &ctx).await), "workspace.read");
    assert_forbidden(
        &err(capabilities::get(&w.deps, &ctx, bridge).await),
        "workspace.read",
    );

    // And nothing but the bridge's own key is the bridge: not the owner, not an agent holding
    // every permission (calls.bridge among them).
    let agent = w.agent(&[]).await;
    assert!(
        agent
            .permissions
            .contains(&jt_tenancy::Permission::CallsBridge)
    );
    for who in [&w.owner_ctx, &agent] {
        let e = err(bridge::register(&w.deps, who, facts("101")).await);
        assert_eq!(e.code, ErrorCode::Forbidden, "{e:?}");
        assert_eq!(e.details["reason"], "bridge_key_only", "{e:?}");
        let e = err(bridge::commands(&w.deps, who, query(Some(0))).await);
        assert_eq!(e.details["reason"], "bridge_key_only", "{e:?}");
        let e = err(bridge::events(&w.deps, who, batch(json!([]))).await);
        assert_eq!(e.details["reason"], "bridge_key_only", "{e:?}");
    }

    // The catalog serves the bridge's three use cases to the bridge only: no MCP tool.
    for (id, route, risk) in [
        (
            "calls.bridge.register",
            ("POST", "/api/voice/bridge/register"),
            catalog::Risk::Write,
        ),
        (
            "calls.bridge.commands",
            ("GET", "/api/voice/bridge/commands"),
            catalog::Risk::Read,
        ),
        (
            "calls.bridge.events",
            ("POST", "/api/voice/bridge/events"),
            catalog::Risk::Write,
        ),
    ] {
        let row = catalog::find(id).unwrap();
        assert!(row.panel_only && row.mcp_tool.is_none(), "{id}");
        assert_eq!(row.panel_route, Some(route), "{id}");
        assert_eq!(row.risk, risk, "{id}");
        assert_eq!(row.gate, catalog::GateMode::Exempt, "{id}");
        assert_eq!(
            row.status_exemption,
            catalog::StatusExemption::Never,
            "{id}"
        );
    }
    assert!(
        catalog::CATALOG
            .iter()
            .filter(|uc| uc.mcp_tool.is_some_and(|t| t.contains("bridge")))
            .count()
            == 0
    );
}

#[tokio::test]
async fn a_retired_bridge_is_not_declared_again() {
    let (w, key, bridge) = rig().await;
    capabilities::retire(&w.deps, &w.owner_ctx, bridge, true)
        .await
        .unwrap();
    // Its bridge still runs: its registration is refused, and no new capability appears.
    let e = err(bridge::register(&w.deps, &bridge_at(&key, later(15)), facts("101")).await);
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    assert_eq!(e.details["reason"], "bridge_retired");
    assert_eq!(w.entries("capability.declare").len(), 1);
    // Until the owner declares the extension's bridge anew.
    let again = capabilities::declare(
        &w.deps,
        &w.owner_ctx,
        DeclareInput {
            external_id: Some("101".into()),
            ..declaring("voice_bridge", "Yeni köprü")
        },
    )
    .await
    .unwrap();
    let out = bridge::register(&w.deps, &bridge_at(&key, later(30)), facts("101"))
        .await
        .unwrap();
    assert_eq!(out.capability_id, again.capability.id);
}

#[tokio::test]
async fn a_voice_bridge_is_verified_only_by_its_heartbeat() {
    let (w, _key, bridge) = rig().await;
    // Neither a person nor an agent verifies it by evidence.
    let e = err(capabilities::verify(
        &w.deps,
        &w.owner_ctx,
        bridge,
        Evidence {
            text: "it answered".into(),
            refs: vec![],
        },
    )
    .await);
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    // Nor does anyone declare the facts only its registration writes.
    let e = err(capabilities::declare(
        &w.deps,
        &w.owner_ctx,
        DeclareInput {
            connector_public: json!({ "bridge": { "version": "9" } }),
            ..declaring("voice_bridge", "Sahte köprü")
        },
    )
    .await);
    assert_eq!(gap_fields(&e), ["connector_public.bridge"]);
}

#[tokio::test]
async fn a_scripted_bridge_registers_polls_and_reports_a_call() {
    let (w, key, bridge) = rig().await;
    let call = dialing(&w, bridge, "b-1").await;

    // The bridge takes the dial, reports the line ringing and the answer.
    let dial = poll(&w, &key, later(1)).await;
    assert_eq!(kinds(&dial), ["dial"]);
    let report = |events: Value, now: i64| {
        let deps = w.deps.clone();
        let ctx = bridge_at(&key, later(now));
        async move { bridge::events(&deps, &ctx, batch(events)).await.unwrap() }
    };
    report(
        json!([
            { "bridge_call_id": "b-1", "bridge_seq": 1, "at": at(1), "kind": "command_done", "id": dial.commands[0].id },
            { "bridge_call_id": "b-1", "bridge_seq": 2, "at": at(2), "kind": "ringing" },
            { "bridge_call_id": "b-1", "bridge_seq": 3, "at": at(5), "kind": "answered" },
        ]),
        5,
    )
    .await;
    // It plays the opening it is handed, and says so.
    let play = poll(&w, &key, later(5)).await;
    assert_eq!(kinds(&play), ["play"]);
    let seq = play.commands[0].payload["seq"].clone();
    report(
        json!([
            { "bridge_call_id": "b-1", "bridge_seq": 4, "at": at(6), "kind": "command_done", "id": play.commands[0].id },
            { "bridge_call_id": "b-1", "bridge_seq": 5, "at": at(9), "kind": "said", "seq": seq, "tts_ms": 320 },
            { "bridge_call_id": "b-1", "bridge_seq": 6, "at": at(12), "kind": "hangup", "cause": "normal" },
        ]),
        12,
    )
    .await;
    assert!(poll(&w, &key, later(13)).await.commands.is_empty());
    // The call ended when the person hung up, after seven seconds on the line.
    let shown = calls::get(&w.deps, &w.owner_ctx, call).await.unwrap();
    assert_eq!(shown.call["state"], "ended");
    assert_eq!(shown.call["end_cause"]["cause"], "caller_hangup");
    assert_eq!(shown.call["duration_s"], 7);
    assert_eq!(shown.call["metrics"]["tts_ms"], json!([320]));
    // Numbers never reach the ledger.
    for entry in w.ledger("") {
        assert!(
            !entry.payload.to_string().contains("5321234567"),
            "{entry:?}"
        );
    }
}

#[tokio::test]
async fn a_call_that_rings_on_the_bridge_is_taken_by_the_agent_on_duty_or_told_why_not() {
    use jt_app::usecases::calls::{inbound, queue};
    let (w, key, _bridge) = rig().await;
    let owner = &w.owner_ctx;
    let ring = |id: &str, seq: u32, s: i64| {
        batch(json!([
            { "bridge_call_id": id, "bridge_seq": seq, "at": at(s), "kind": "inbound",
              "from_e164": "05321234567", "to_e164": "908501234567", "extension": "101" },
        ]))
    };
    let report = |id: &str, seq: u32, s: i64, kind: &str| {
        let mut e = json!({ "bridge_call_id": id, "bridge_seq": seq, "at": at(s), "kind": kind });
        if kind == "hangup" {
            e["cause"] = json!("normal");
        }
        batch(json!([e]))
    };

    // Without inbound rules in force the bridge is told nothing: it lets the call go.
    let out = bridge::events(&w.deps, &bridge_at(&key, later(1)), ring("in-0", 1, 1))
        .await
        .unwrap();
    assert_eq!((out.accepted, out.unmatched), (0, 1));
    assert!(poll(&w, &key, later(1)).await.commands.is_empty());

    queue::queue_set(
        &w.deps,
        owner,
        serde_json::from_value(
            json!({ "key": "missed", "name": "Missed calls", "purpose": "callback" }),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    inbound::inbound_set(
        &w.deps,
        owner,
        serde_json::from_value(json!({
            "active": true,
            "tz": "Europe/Istanbul",
            "blocked": ["+905550000000"],
            "otherwise": { "to": { "kind": "line", "code": "0" } },
            "overflow": { "say": "Nobody is free now. We will call you back.", "to": { "kind": "callback" } },
            "missed_queue": "missed",
        }))
        .unwrap(),
    )
    .await
    .unwrap();

    // No agent on duty: the caller hears the overflow sentence, the line closes, and the caller
    // waits on the missed-call queue.
    let out = bridge::events(&w.deps, &bridge_at(&key, later(2)), ring("in-1", 1, 2))
        .await
        .unwrap();
    assert_eq!((out.accepted, out.unmatched), (1, 0));
    let answer = poll(&w, &key, later(2)).await;
    assert_eq!(kinds(&answer), ["answer"]);
    assert_eq!(answer.commands[0].bridge_call_id.as_deref(), Some("in-1"));
    assert_eq!(answer.commands[0].payload["plan"]["opening"], "");
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(3)),
        report("in-1", 2, 3, "answered"),
    )
    .await
    .unwrap();
    let said = poll(&w, &key, later(3)).await;
    assert_eq!(kinds(&said), ["play", "hangup"]);
    assert_eq!(
        said.commands[0].payload["text"],
        "Nobody is free now. We will call you back."
    );
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(8)),
        report("in-1", 3, 8, "hangup"),
    )
    .await
    .unwrap();
    let listed = inbound::inbound_list(&w.deps, owner, inbound::ListInput::default())
        .await
        .unwrap();
    assert_eq!(listed.calls.len(), 1);
    assert_eq!(listed.calls[0].call.answered, Some(false));
    assert!(listed.calls[0].call.queue_item.is_some());
    let waiting = queue::queue_items(
        &w.deps,
        owner,
        serde_json::from_value(json!({ "queue": "missed" })).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(waiting.items.len(), 1);

    // An agent asks for work: it is on duty from then on, and the next call is its own.
    let agent = w.agent(&["calls.work"]).await;
    let idle = queue::next(&w.deps, &agent, serde_json::from_value(json!({})).unwrap())
        .await
        .unwrap();
    assert!(idle.call.is_none());
    let out = bridge::events(&w.deps, &bridge_at(&key, later(20)), ring("in-2", 1, 20))
        .await
        .unwrap();
    assert_eq!((out.accepted, out.unmatched), (1, 0));
    // (The first call's commands were never acknowledged: they are handed out again.)
    let mut answer = poll(&w, &key, later(20)).await;
    answer
        .commands
        .retain(|c| c.bridge_call_id.as_deref() == Some("in-2"));
    assert_eq!(kinds(&answer), ["answer"]);
    let opening = answer.commands[0].payload["plan"]["opening"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!opening.is_empty());
    let mine = queue::next(
        &w.deps,
        &agent,
        serde_json::from_value(json!({ "wait_s": 0 })).unwrap(),
    )
    .await
    .unwrap();
    let call = mine.call.expect("the call that came in is the agent's");
    assert_eq!(call["direction"], "inbound");
    assert_eq!(call["state"], "ringing");
    let id: CallId = serde_json::from_value(call["id"].clone()).unwrap();
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(21)),
        report("in-2", 2, 21, "answered"),
    )
    .await
    .unwrap();
    let played = poll(&w, &key, later(21)).await;
    let play = played.commands.iter().find(|c| c.kind == "play").unwrap();
    assert_eq!(play.bridge_call_id.as_deref(), Some("in-2"));
    assert_eq!(play.payload["clip"], "opening");
    assert_eq!(play.payload["text"], opening.as_str());
    // The agent speaks on it as on a call it placed.
    let mut on_call = agent.clone();
    on_call.now = later(23);
    calls::say::say(
        &w.deps,
        &on_call,
        id,
        serde_json::from_value(json!({ "text": "Size nasıl yardımcı olabilirim?" })).unwrap(),
    )
    .await
    .unwrap();
    let workers = queue::workers_list(&w.deps, owner).await.unwrap();
    assert_eq!(
        serde_json::to_value(&workers).unwrap()[0]["state"],
        "on_call"
    );
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(40)),
        report("in-2", 3, 40, "hangup"),
    )
    .await
    .unwrap();
    // The caller hung up: the agent is free again and the call counts as answered.
    let workers = queue::workers_list(&w.deps, owner).await.unwrap();
    assert_eq!(
        serde_json::to_value(&workers).unwrap()[0]["state"],
        "available"
    );
    let listed = inbound::inbound_list(&w.deps, owner, inbound::ListInput::default())
        .await
        .unwrap();
    let last = listed
        .calls
        .iter()
        .find(|c| c.call.call_ref.as_deref() == Some("in-2"))
        .unwrap();
    assert_eq!(last.call.answered, Some(true));
    assert!(last.call.worker.as_deref().unwrap().starts_with("agent:"));
    let gone = queue::next(&w.deps, &agent, serde_json::from_value(json!({})).unwrap())
        .await
        .unwrap();
    assert!(gone.call.is_none());

    // A number not taken is let go without a word.
    let blocked = batch(json!([
        { "bridge_call_id": "in-3", "bridge_seq": 1, "at": at(50), "kind": "inbound",
          "from_e164": "+905550000000", "to_e164": "908501234567" },
    ]));
    let out = bridge::events(&w.deps, &bridge_at(&key, later(50)), blocked)
        .await
        .unwrap();
    assert_eq!((out.accepted, out.unmatched), (0, 1));
}

#[tokio::test]
async fn a_live_call_is_held_rated_and_its_line_asked_only_for_what_it_can_do() {
    use jt_app::usecases::calls::incall;
    let (w, key, bridge_id) = rig().await;
    let owner = &w.owner_ctx;
    let id = dialing(&w, bridge_id, "out-1").await;
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(1)),
        batch(json!([
            { "bridge_call_id": "out-1", "bridge_seq": 1, "at": at(1), "kind": "answered" },
        ])),
    )
    .await
    .unwrap();
    let agent = w.agent(&["calls.work"]).await;
    let on =
        |v: bool| -> incall::SwitchInput { serde_json::from_value(json!({ "on": v })).unwrap() };

    // The bridge said nothing of what its line can do: it is not asked to hold.
    let err = incall::hold(&w.deps, &agent, id, on(true))
        .await
        .unwrap_err();
    assert_eq!(err.details["reason"], "line_cannot");
    assert_eq!(err.details["feature"], "hold");
    let mut told = facts_json("101");
    told["features"] = json!(["hold", "record", "consult"]);
    bridge::register(
        &w.deps,
        &bridge_at(&key, later(2)),
        serde_json::from_value(told).unwrap(),
    )
    .await
    .unwrap();

    let held = incall::hold(&w.deps, &agent, id, on(true)).await.unwrap();
    assert_eq!(held.call["incall"]["held"], true);
    let commands = poll(&w, &key, later(3)).await;
    let hold = commands.commands.iter().find(|c| c.kind == "hold").unwrap();
    assert_eq!(hold.payload["on"], true);
    let err = calls::say::say(
        &w.deps,
        &agent,
        id,
        serde_json::from_value(json!({ "text": "Merhaba" })).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.details["reason"], "on_hold");
    incall::hold(&w.deps, &agent, id, on(false)).await.unwrap();

    // The call is not recorded: there is nothing to pause.
    let err = incall::record(&w.deps, &agent, id, on(false))
        .await
        .unwrap_err();
    assert_eq!(err.details["reason"], "not_recorded");

    // Asked by key only with a question in the policy; the key pressed is the score.
    let ask = || -> incall::CsatInput { serde_json::from_value(json!({ "ask": true })).unwrap() };
    let err = incall::csat(&w.deps, &agent, id, ask()).await.unwrap_err();
    assert_eq!(err.details["reason"], "no_csat_question");
    let mut policy = calls::policy_get(&w.deps, owner).await.unwrap();
    policy.csat_question = "Görüşmeyi 1 ile 5 arasında puanlar mısınız?".into();
    calls::policy_set(&w.deps, owner, policy.into())
        .await
        .unwrap();
    incall::csat(&w.deps, &agent, id, ask()).await.unwrap();
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(9)),
        batch(json!([
            { "bridge_call_id": "out-1", "bridge_seq": 2, "at": at(9), "kind": "dtmf", "digit": "4" },
        ])),
    )
    .await
    .unwrap();
    let shown = calls::get(&w.deps, owner, id).await.unwrap();
    assert_eq!(shown.call["incall"]["csat"]["score"], 4);
    assert_eq!(shown.call["incall"]["csat"]["by"], "key");
    // Both or neither is no request.
    let err = incall::csat(
        &w.deps,
        &agent,
        id,
        serde_json::from_value(json!({ "ask": true, "score": 3 })).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.details["field"], "score");
    // A rating given in words replaces it; an agent's call takes no transcript.
    let rated = incall::csat(
        &w.deps,
        &agent,
        id,
        serde_json::from_value(json!({ "score": 5, "comment": "çok hızlı" })).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(rated.call["incall"]["csat"]["by"], "said");
    let err = incall::transcript_set(
        &w.deps,
        &agent,
        id,
        serde_json::from_value(json!({ "lines": [{ "who": "rep", "text": "Alo" }] })).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.details["reason"], "agent_call");

    // A rep is brought onto the call, joined with the caller, and the agent leaves them together.
    let err = incall::join(&w.deps, &agent, id).await.unwrap_err();
    assert_eq!(err.details["reason"], "no_consult");
    let consulting = incall::consult(
        &w.deps,
        &agent,
        id,
        serde_json::from_value(json!({ "to_extension": "102" })).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(consulting.call["incall"]["consult"]["state"], "dialing");
    let commands = poll(&w, &key, later(20)).await;
    let consult = commands
        .commands
        .iter()
        .find(|c| c.kind == "consult")
        .unwrap();
    assert_eq!(consult.payload["to"], "102");
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(22)),
        batch(json!([
            { "bridge_call_id": "out-1", "bridge_seq": 3, "at": at(22), "kind": "consult", "state": "answered" },
        ])),
    )
    .await
    .unwrap();
    let joined = incall::join(&w.deps, &agent, id).await.unwrap();
    assert_eq!(joined.call["incall"]["consult"]["state"], "joined");
    let handed = calls::say::transfer(&w.deps, &agent, id, Default::default())
        .await
        .unwrap();
    assert_eq!(handed.call["state"], "ended");
    assert_eq!(handed.call["end_cause"]["cause"], "transferred");
    let commands = poll(&w, &key, later(30)).await;
    assert!(commands.commands.iter().any(|c| c.kind == "leave"));
    assert!(!commands.commands.iter().any(|c| c.kind == "transfer"));
}

#[tokio::test]
async fn a_supervisor_listens_in_whispers_and_takes_the_call_over() {
    use jt_app::usecases::calls::incall;
    let (w, key, bridge_id) = rig().await;
    let owner = &w.owner_ctx;
    let id = dialing(&w, bridge_id, "out-1").await;
    let answered = json!([
        { "bridge_call_id": "out-1", "bridge_seq": 1, "at": at(1), "kind": "answered" },
    ]);
    let whisper = |text: &str| incall::WhisperInput { text: text.into() };
    let err = incall::whisper(&w.deps, owner, id, whisper("Fiyatı söyle"))
        .await
        .unwrap_err();
    assert_eq!(err.details["reason"], "not_live");
    bridge::events(&w.deps, &bridge_at(&key, later(1)), batch(answered))
        .await
        .unwrap();

    // A line that did not say it can let somebody listen is not asked to.
    let listen = || incall::MonitorInput {
        to_extension: Some("103".into()),
        end: false,
    };
    let err = incall::monitor(&w.deps, owner, id, listen())
        .await
        .unwrap_err();
    assert_eq!(err.details["reason"], "line_cannot");
    let mut told = facts_json("101");
    told["features"] = json!(["monitor", "keys"]);
    bridge::register(
        &w.deps,
        &bridge_at(&key, later(2)),
        serde_json::from_value(told).unwrap(),
    )
    .await
    .unwrap();

    // Without an extension of their own the supervisor names one.
    let err = incall::monitor(&w.deps, owner, id, incall::MonitorInput::default())
        .await
        .unwrap_err();
    assert_eq!(err.details["field"], "to_extension");
    calls::queue::worker_set(
        &w.deps,
        owner,
        serde_json::from_value(json!({ "extension": "103" })).unwrap(),
    )
    .await
    .unwrap();
    let out = incall::monitor(&w.deps, owner, id, incall::MonitorInput::default())
        .await
        .unwrap();
    let monitor = &out.call["incall"]["monitor"];
    assert_eq!(
        monitor,
        &json!({ "to_extension": "103", "listening": false })
    );
    let err = incall::monitor(&w.deps, owner, id, listen())
        .await
        .unwrap_err();
    assert_eq!(err.details["reason"], "already_monitored");
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(5)),
        batch(json!([
            { "bridge_call_id": "out-1", "bridge_seq": 2, "at": at(5), "kind": "monitor", "state": "answered" },
        ])),
    )
    .await
    .unwrap();
    let live = calls::board::board(&w.deps, owner).await.unwrap().live;
    assert!(live[0].agent);
    assert!(live[0].monitor.as_ref().unwrap().listening);

    // The note reaches the agent through the call's log, and the bridge is told nothing of it.
    let out = incall::whisper(&w.deps, owner, id, whisper(" İndirimi hatırlat "))
        .await
        .unwrap();
    let turn = out.turns.last().unwrap();
    assert_eq!(turn.text, "İndirimi hatırlat");
    assert_eq!(
        turn.kind,
        jt_calls::TurnKind::Event {
            name: "whisper".into()
        }
    );
    assert!(
        !w.entries("calls.whispered")[0]
            .payload
            .to_string()
            .contains("İndirimi")
    );

    // Keys go to the line; the log says that, never which.
    let press = |keys: &str| incall::KeysInput { keys: keys.into() };
    let err = incall::keys(&w.deps, owner, id, press("12a"))
        .await
        .unwrap_err();
    assert_eq!(err.details["field"], "keys");
    let out = incall::keys(&w.deps, owner, id, press("12#"))
        .await
        .unwrap();
    assert!(!serde_json::to_string(&out.turns).unwrap().contains("12#"));

    // Taking over: their phone is let go, then the caller goes to it.
    let out = calls::say::transfer(
        &w.deps,
        owner,
        id,
        serde_json::from_value(json!({ "to_me": true })).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(out.call["state"], "ended");
    let commands = poll(&w, &key, later(30)).await.commands;
    let kinds: Vec<&str> = commands.iter().map(|c| c.kind.as_str()).collect();
    assert_eq!(kinds[kinds.len() - 3..], ["keys", "monitor", "transfer"]);
    assert_eq!(commands.last().unwrap().payload["to"], "103");
}

/// A request body handed over in one piece.
struct Whole(Option<Vec<u8>>);

#[async_trait::async_trait]
impl jt_app::ports::files::ByteSource for Whole {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, jt_app::error::AppError> {
        Ok(self.0.take())
    }
}

#[tokio::test]
async fn a_recorded_calls_file_is_kept_listened_to_deleted_and_purged_after_its_days() {
    use jt_app::usecases::calls::recording;
    let (mut w, key, bridge_id) = rig().await;
    w.deps.files = std::sync::Arc::new(jt_testkit::fakes::files::MemoryFiles::default());
    let owner = &w.owner_ctx;
    let ws = owner.workspace_id;
    let id = dialing(&w, bridge_id, "out-1").await;
    bridge::events(
        &w.deps,
        &bridge_at(&key, later(1)),
        batch(json!([
            { "bridge_call_id": "out-1", "bridge_seq": 1, "at": at(1), "kind": "answered" },
        ])),
    )
    .await
    .unwrap();
    let wav = || {
        let mut bytes = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
        bytes.extend_from_slice(&[0; 64]);
        bytes
    };
    let hand = |at: OffsetDateTime, kind: &'static str, body: Vec<u8>, len: Option<u64>| {
        let (deps, ctx) = (&w.deps, bridge_at(&key, at));
        async move {
            let mut source = Whole(Some(body));
            recording::store(deps, &ctx, "out-1", Some(kind), len, &mut source).await
        }
    };

    // A call that is not recorded takes no file; neither does one nobody knows.
    let err = hand(later(2), "audio/wav", wav(), None).await.unwrap_err();
    assert_eq!(err.details["reason"], "not_recorded");
    {
        let mut r = w.deps.uow.tenant(ws).await.unwrap();
        let mut session = r.calls().lock(id).await.unwrap().unwrap();
        session.recording = RecordingState::Recording {
            file_ref: Some("jeeta-out-1".into()),
        };
        r.calls().update(session, later(2)).await.unwrap();
        r.commit().await.unwrap();
    }
    let mut source = Whole(Some(wav()));
    let err = recording::store(
        &w.deps,
        &bridge_at(&key, later(3)),
        "nobody",
        Some("audio/wav"),
        None,
        &mut source,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);

    // Only a WAV file within the limit, and only from the bridge's key.
    let err = hand(later(3), "audio/mpeg", wav(), None).await.unwrap_err();
    assert_eq!(err.details["field"], "content_type");
    let err = hand(later(3), "audio/wav", b"not a wav".to_vec(), None)
        .await
        .unwrap_err();
    assert_eq!(err.details["field"], "body", "{err:?}");
    let over = Some(recording::RECORDING_LIMIT + 1);
    let err = hand(later(3), "audio/wav", wav(), over).await.unwrap_err();
    assert_eq!(err.details["field"], "body");
    let mut source = Whole(Some(wav()));
    let err = recording::store(
        &w.deps,
        owner,
        "out-1",
        Some("audio/wav"),
        None,
        &mut source,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);

    let stored = hand(later(4), "audio/wav; rate=8000", wav(), None)
        .await
        .unwrap();
    assert_eq!(stored.call_id, id);
    assert_eq!(stored.size_bytes, wav().len() as u64);
    let err = hand(later(5), "audio/wav", wav(), None).await.unwrap_err();
    assert_eq!(err.details["reason"], "already_stored");

    let shown = calls::get(&w.deps, owner, id).await.unwrap();
    assert_eq!(shown.call["recording_stored"], true);

    // Who manages calls listens; the address is short-lived and the file kept 90 days.
    let agent = w.agent(&["calls.work"]).await;
    let err = recording::get(&w.deps, &agent, id).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    let heard = recording::get(&w.deps, owner, id).await.unwrap();
    assert_eq!(heard.mime, "audio/wav");
    assert_eq!(heard.kept_until, later(4) + Duration::days(90));
    assert_eq!(heard.url_expires_at, owner.now + recording::LISTEN_FOR);
    let file = {
        let mut r = w.deps.uow.tenant(ws).await.unwrap();
        r.calls().recording(id).await.unwrap().unwrap().file
    };
    assert!(w.deps.files.exists(ws, file).await.unwrap());

    // Kept to its last day, then gone: the bytes and the record.
    let day = 90 * 24 * 60 * 60;
    jobs::run_purge_call_commands(&w.deps, later(4 + day - 1)).await;
    assert!(w.deps.files.exists(ws, file).await.unwrap());
    let report = jobs::run_purge_call_commands(&w.deps, later(4 + day)).await;
    assert_eq!(report.failed, 0);
    assert!(!w.deps.files.exists(ws, file).await.unwrap());
    let err = recording::get(&w.deps, owner, id).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);

    // Deleted by a person before its days are over.
    hand(later(6), "audio/wav", wav(), None).await.unwrap();
    let err = recording::delete(&w.deps, &agent, id).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    assert!(recording::delete(&w.deps, owner, id).await.unwrap().deleted);
    assert!(!recording::delete(&w.deps, owner, id).await.unwrap().deleted);
    let err = recording::get(&w.deps, owner, id).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

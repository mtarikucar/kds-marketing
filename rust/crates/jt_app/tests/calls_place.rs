//! A rep's click-to-call (V0-T2): the fence, run when the session is made and again right before
//! the PBX is asked, every refusal's stable reason and its single ledger entry, and numbers that
//! never leave unmasked.
mod support;

use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::SendReceipt;
use jt_app::usecases::calls::{self, EndInput, ListQuery, PlaceInput};
use jt_app::usecases::inbox::people;
use jt_calls::{CallPolicy, CallState};
use jt_capability::{Capability, CapabilityId, Hours, NewCapability, Policy, StoredStatus};
use jt_connector::{ConnectorError, Credential, Provider};
use jt_inbox::{
    Channel, Consent, ConsentId, ConsentKind, ConsentSource, Suppression, SuppressionReason,
    SyncState,
};
use jt_testkit::fakes::{ConnectorCall, ScriptedConnector, ScriptedRegistry};
use serde_json::{Value, json};
use support::*;

/// The number of the person called, as stored.
const E164: &str = "+905321234567";

struct Rig {
    w: World,
    netgsm: Arc<ScriptedConnector>,
    pbx: CapabilityId,
    person: jt_inbox::PersonId,
}

/// An active workspace with an approved strategy, a verified NetGSM PBX (recording allowed) and a
/// person with a phone number and İYS phone consent.
async fn rig_with(policy: Policy, consent: Option<ConsentKind>) -> Rig {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    w.approve_strategy().await;
    let netgsm = Arc::new(ScriptedConnector::new(Provider::Netgsm));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(netgsm.clone()));
    let p = people::create(
        &w.deps,
        &w.owner_ctx,
        serde_json::from_value(json!({
            "display_name": "Ada",
            "identities": [{ "channel": "phone", "value": "05321234567" }],
            "source": "form",
        }))
        .unwrap(),
    )
    .await
    .unwrap()
    .person;
    let now = w.owner_ctx.now;
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: "netgsm_pbx".into(),
            name: "Santral".into(),
            external_id: Some("santral".into()),
            connector_public: json!({
                "provider": "netgsm",
                "recording_allowed": true,
                "recording_announced": true,
            }),
            policy,
            ..Default::default()
        },
        now,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.last_verified_at = Some(now);
    let cred = Credential::NetgsmPbx {
        username: "santral".into(),
        password: "pbx-private".into(),
        trunk: Some("8508401234".into()),
        pbxnum: None,
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let pbx = cap.id;
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    if let Some(kind) = consent {
        r.consents()
            .insert(Consent {
                id: ConsentId::new_v7(),
                person_id: p.id,
                channel: Channel::Phone,
                kind,
                source: ConsentSource::IysSync,
                at: now - time::Duration::days(1),
                sync_state: SyncState::Sent,
                attempts: 0,
            })
            .await
            .unwrap();
    }
    r.commit().await.unwrap();
    Rig {
        w,
        netgsm,
        pbx,
        person: p.id,
    }
}

async fn rig() -> Rig {
    rig_with(Policy::default(), Some(ConsentKind::Explicit)).await
}

fn commercial(r: &Rig) -> PlaceInput {
    serde_json::from_value(json!({
        "person_id": r.person,
        "purpose": "commercial",
        "mode": "human",
        "rep_extension": "101",
    }))
    .unwrap()
}

fn accepted(r: &Rig, crm: &str) {
    r.netgsm.push_click_to_call(Ok(SendReceipt {
        provider_id: crm.into(),
        cost_minor: None,
    }));
}

/// A call policy with neither an attempt cap nor a gap between calls.
async fn no_attempt_rules(r: &Rig) {
    let policy = CallPolicy {
        attempt_cap: 0,
        attempt_gap_minutes: 0,
        ..CallPolicy::default()
    };
    calls::policy_set(&r.w.deps, &r.w.owner_ctx, calls::PolicyInput::from(policy))
        .await
        .unwrap();
}

/// Places a rep's commercial call at `now` and ends it `outcome`.
async fn placed_and_ended(r: &Rig, now: time::OffsetDateTime, outcome: &str) {
    accepted(r, &format!("crm-{}", now.unix_timestamp()));
    let ctx = at(&r.w.owner_ctx, now);
    let out = calls::place(&r.w.deps, &ctx, commercial(r)).await.unwrap();
    let id = serde_json::from_value(out.call["id"].clone()).unwrap();
    calls::end(
        &r.w.deps,
        &ctx,
        id,
        serde_json::from_value::<EndInput>(json!({ "outcome": outcome })).unwrap(),
    )
    .await
    .unwrap();
}

/// The refusal reason of a call that must be refused.
fn reason<T: std::fmt::Debug>(result: Result<T, jt_app::error::AppError>) -> String {
    let e = result.expect_err("a refusal");
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    e.details["reason"].as_str().unwrap().to_owned()
}

fn clicks(r: &Rig) -> Vec<ConnectorCall> {
    r.netgsm
        .calls()
        .into_iter()
        .filter(|c| matches!(c, ConnectorCall::ClickToCall { .. }))
        .collect()
}

#[tokio::test]
async fn human_click_to_call_originates_rep_then_customer() {
    let r = rig().await;
    accepted(&r, "crm-1");
    let out = calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r))
        .await
        .unwrap();
    assert_eq!(out.call["state"], "dialing");
    assert_eq!(out.call["crm_id"], "crm-1");
    assert_eq!(
        out.call["mode"],
        json!({ "kind": "human", "rep_extension": "101" })
    );
    // The PBX rang the rep's extension, then the person's number, and was told the workspace's
    // recording policy (`connector.set_pbx_policy` writes it; the adapter reads it).
    match &clicks(&r)[..] {
        [
            ConnectorCall::ClickToCall {
                from_ext,
                to,
                public,
                ..
            },
        ] => {
            assert_eq!(from_ext, "101");
            assert_eq!(to, E164);
            assert_eq!(public["recording_allowed"], true);
            assert_eq!(public["kind_key"], "netgsm_pbx");
        }
        other => panic!("one click-to-call: {other:?}"),
    }
    // The call is in the log, with a ledger entry naming no number.
    let listed = calls::list(&r.w.deps, &r.w.owner_ctx, Default::default())
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    // Older ones than the only call: none; a call that is not there is refused.
    let older = |id| ListQuery {
        before: Some(id),
        ..Default::default()
    };
    let id = serde_json::from_value(listed[0]["id"].clone()).unwrap();
    let rest = calls::list(&r.w.deps, &r.w.owner_ctx, older(id)).await;
    assert!(rest.unwrap().is_empty());
    let unknown = serde_json::from_value(json!(uuid::Uuid::from_u128(1))).unwrap();
    let e = calls::list(&r.w.deps, &r.w.owner_ctx, older(unknown)).await;
    assert_eq!(e.unwrap_err().details["field"], "before");
    let placed = r.w.entries("calls.placed");
    assert_eq!(placed.len(), 1);
    assert!(!placed[0].payload.to_string().contains("5321234567"));
    assert_eq!(placed[0].payload["purpose"], "commercial");
    assert_eq!(placed[0].payload["capability_id"], json!(r.pbx));
}

#[tokio::test]
async fn fence_reevaluated_before_dial() {
    let r = rig().await;
    // A suppression lands right after the first fence passed (the session is being made): the
    // second fence, in the dial transaction, sees it and the PBX is never asked.
    let (person, ws) = (r.person, r.w.ws);
    r.w.uow.after_call_insert(move |s| {
        s.inbox.suppressions.push((
            ws,
            Suppression {
                person_id: person,
                channel: Channel::Phone,
                reason: SuppressionReason::Manual,
            },
        ))
    });
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "suppressed"
    );
    assert!(clicks(&r).is_empty());
    let sessions = r.w.uow.snapshot().calls.sessions;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].state, CallState::Ended);
    assert_eq!(
        serde_json::to_value(&sessions[0].end_cause).unwrap(),
        json!({ "cause": "refused", "detail": "suppressed" })
    );
    let refused = r.w.entries("calls.refused");
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].payload["reason"], "suppressed");
    assert_eq!(refused[0].payload["call_id"], json!(sessions[0].id));
}

#[tokio::test]
async fn commercial_without_arama_consent_refused() {
    let r = rig_with(Policy::default(), None).await;
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "consent_missing"
    );
    // SMS consent is not phone (ARAMA) consent.
    let mut t = r.w.uow.tenant(r.w.ws).await.unwrap();
    t.consents()
        .insert(Consent {
            id: ConsentId::new_v7(),
            person_id: r.person,
            channel: Channel::Sms,
            kind: ConsentKind::Explicit,
            source: ConsentSource::IysSync,
            at: r.w.owner_ctx.now - time::Duration::days(1),
            sync_state: SyncState::Sent,
            attempts: 0,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "consent_missing"
    );
    assert!(clicks(&r).is_empty());
    assert!(r.w.uow.snapshot().calls.sessions.is_empty());
}

#[tokio::test]
async fn service_call_needs_relationship() {
    let r = rig_with(Policy::default(), None).await;
    let mut input = commercial(&r);
    input.purpose = jt_calls::CallPurpose::Service;
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, input).await),
        "no_relationship"
    );
}

#[tokio::test]
async fn callback_needs_recent_inbound() {
    let r = rig().await;
    let mut input = commercial(&r);
    input.purpose = jt_calls::CallPurpose::Callback;
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, input).await),
        "no_recent_inbound"
    );
}

#[tokio::test]
async fn outside_hours_refused() {
    // FIXED_NOW is a weekday morning in Istanbul; the PBX takes calls only on Sundays.
    let hours = Policy {
        active_hours: Some(Hours {
            tz: "Europe/Istanbul".into(),
            days: vec![7],
            from: 9,
            to: 17,
        }),
        ..Policy::default()
    };
    let r = rig_with(hours, Some(ConsentKind::Explicit)).await;
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "outside_work_hours"
    );
}

#[tokio::test]
async fn daily_cap_refused() {
    let r = rig_with(
        Policy {
            daily_ops_cap: Some(1),
            ..Policy::default()
        },
        Some(ConsentKind::Explicit),
    )
    .await;
    // No gap between two calls to one person, so the day's cap is what refuses the second.
    no_attempt_rules(&r).await;
    accepted(&r, "crm-1");
    let first = calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r))
        .await
        .unwrap();
    // The rep's line is free again once the first call ended.
    let id = serde_json::from_value(first.call["id"].clone()).unwrap();
    calls::end(
        &r.w.deps,
        &r.w.owner_ctx,
        id,
        serde_json::from_value::<EndInput>(json!({ "outcome": "no_answer" })).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "daily_ops_cap"
    );
    assert_eq!(clicks(&r).len(), 1);
}

#[tokio::test]
async fn budget_exhausted_refused() {
    let r = rig().await;
    let policy = CallPolicy {
        estimated_minor_per_minute: 150,
        ..CallPolicy::default()
    };
    calls::policy_set(&r.w.deps, &r.w.owner_ctx, calls::PolicyInput::from(policy))
        .await
        .unwrap();
    // A known tariff and no budget item linked to the PBX: nothing can pay for a minute.
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "budget_exhausted"
    );
}

#[tokio::test]
async fn lost_journey_refused() {
    let r = rig().await;
    let person = r.person;
    let mut found = false;
    r.w.uow.edit(|s| {
        for j in s
            .inbox
            .journeys
            .iter_mut()
            .filter(|j| j.person_id == person)
        {
            j.status = jt_inbox::JourneyStatus::Lost;
            found = true;
        }
    });
    assert!(found, "people::create opens a journey");
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "journey_lost"
    );
}

/// Every string anywhere in `value`.
fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|v| strings(v, out)),
        Value::Object(map) => map.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

#[tokio::test]
async fn outputs_mask_e164() {
    let r = rig().await;
    accepted(&r, "crm-1");
    let agent = r.w.agent(&[]).await;
    let out = calls::place(&r.w.deps, &agent, commercial(&r))
        .await
        .unwrap();
    let id = serde_json::from_value(out.call["id"].clone()).unwrap();
    let mut seen = Vec::new();
    strings(&serde_json::to_value(&out).unwrap(), &mut seen);
    strings(
        &serde_json::to_value(calls::get(&r.w.deps, &agent, id).await.unwrap()).unwrap(),
        &mut seen,
    );
    for row in calls::list(&r.w.deps, &agent, Default::default())
        .await
        .unwrap()
    {
        strings(&row, &mut seen);
    }
    for entry in r.w.ledger("calls.") {
        strings(&entry.payload, &mut seen);
    }
    assert!(seen.iter().all(|s| !s.contains("5321234567")), "{seen:?}");
    assert_eq!(out.call["counterpart"], "+90 5** *** ** 67");
    // A person holding calls.manage sees the number in one call's view, an agent never does.
    let owner_view = calls::get(&r.w.deps, &r.w.owner_ctx, id).await.unwrap();
    assert_eq!(owner_view.call["counterpart_e164"], E164);
    let agent_view = calls::get(&r.w.deps, &agent, id).await.unwrap();
    assert!(agent_view.call.get("counterpart_e164").is_none());
}

#[tokio::test]
async fn a_reps_live_call_is_handed_over_by_the_pbx() {
    use jt_app::usecases::calls::{incall, say};
    let r = rig().await;
    let (deps, owner) = (&r.w.deps, &r.w.owner_ctx);
    accepted(&r, "crm-1");
    let out = calls::place(deps, owner, commercial(&r)).await.unwrap();
    let id = serde_json::from_value(out.call["id"].clone()).unwrap();
    let to = || say::TransferInput {
        to_extension: Some("102".into()),
        to_me: false,
    };
    // Not before the PBX said it was answered.
    let e = err(say::transfer(deps, owner, id, to()).await);
    assert_eq!(e.details["reason"], "not_live");
    {
        let mut repos = deps.uow.tenant(owner.workspace_id).await.unwrap();
        let mut session = repos.calls().lock(id).await.unwrap().unwrap();
        session.state = jt_calls::CallState::Live;
        session.answered_at = Some(owner.now);
        session.pbx_unique_id = Some("1700000000.9".into());
        repos.calls().update(session, owner.now).await.unwrap();
        repos.commit().await.unwrap();
    }
    r.netgsm
        .push_transfer(Err(ConnectorError::permanent("no such call")));
    let e = err(say::transfer(deps, owner, id, to()).await);
    assert_eq!(e.details["reason"], "line_refused");
    assert!(r.w.entries("calls.transferred").is_empty());
    r.netgsm.push_transfer(Ok(()));
    let out = say::transfer(deps, owner, id, to()).await.unwrap();
    // The PBX reports its end as before.
    assert_eq!(out.call["state"], "live");
    assert_eq!(
        r.w.entries("calls.transferred")[0].payload,
        json!({ "call_id": id, "to_extension": "102" })
    );
    // Nobody can listen in on a rep's call, nor whisper into it.
    let note = incall::WhisperInput { text: "Not".into() };
    let e = err(incall::whisper(deps, owner, id, note).await);
    assert_eq!(e.details["reason"], "not_agent_call");
}

#[tokio::test]
async fn refusal_is_ledgered_once() {
    let r = rig_with(Policy::default(), None).await;
    reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await);
    let refused = r.w.entries("calls.refused");
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].payload,
        json!({ "reason": "consent_missing", "purpose": "commercial", "mode": "human" })
    );
    assert!(r.w.entries("calls.placed").is_empty());
}

#[tokio::test]
async fn a_picked_up_call_keeps_the_pbx_id() {
    let r = rig().await;
    r.netgsm
        .push_call_placed(jt_app::ports::connectors::CallReceipt {
            provider_id: "crm-1".into(),
            call_id: Some("1700000000.9".into()),
        });
    let out = calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r))
        .await
        .unwrap();
    assert_eq!(out.call["state"], "dialing");
    assert_eq!(out.call["crm_id"], "crm-1");
    assert_eq!(out.call["pbx_unique_id"], "1700000000.9");
}

#[tokio::test]
async fn provider_failure_ends_the_call_with_its_line() {
    let r = rig().await;
    r.netgsm.push_click_to_call(Err(ConnectorError::auth(
        "HTTP 401 Kullanici dogrulanamadi",
    )));
    let out = calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r))
        .await
        .unwrap();
    assert_eq!(out.call["state"], "ended");
    assert_eq!(
        out.call["end_cause"],
        json!({ "cause": "failed", "detail": "auth: netgsm: HTTP 401 Kullanici dogrulanamadi" })
    );
    assert_eq!(r.w.entries("calls.failed")[0].payload["error_kind"], "auth");
    assert!(!out.call.to_string().contains("pbx-private"));
}

#[tokio::test]
async fn agent_mode_needs_a_voice_bridge_and_reps_need_calls_work() {
    let r = rig().await;
    // An agent's call brings its plan and no extension, and goes through a voice bridge: the
    // workspace has none, so it is refused bridge_offline (the PBX does not carry agent calls).
    let mut input = commercial(&r);
    input.mode = calls::PlaceMode::Agent;
    assert_invalid(
        &err(calls::place(&r.w.deps, &r.w.owner_ctx, input.clone()).await),
        "rep_extension",
    );
    input.rep_extension = None;
    assert_invalid(
        &err(calls::place(&r.w.deps, &r.w.owner_ctx, input.clone()).await),
        "plan",
    );
    input.plan = Some(
        serde_json::from_value(json!({
            "opening": "Merhaba, ben Acme'nin dijital asistanıyım.",
            "goal": "Teklifi hatırlatmak",
            "holding": ["Bir saniye lütfen."],
            "closing": "İyi günler.",
            "max_duration_s": 120,
        }))
        .unwrap(),
    );
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, input).await),
        "bridge_offline"
    );
    let reader = r.w.agent(&["workspace.read"]).await;
    assert_forbidden(
        &err(calls::place(&r.w.deps, &reader, commercial(&r)).await),
        "calls.work",
    );
    // A rep holds calls.work by default.
    let rep = r.w.member("rep").await;
    accepted(&r, "crm-rep");
    calls::place(&r.w.deps, &rep, commercial(&r)).await.unwrap();
}

#[tokio::test]
async fn a_person_is_called_no_sooner_and_no_more_often_than_the_policy_allows() {
    let r = rig().await;
    let t0 = r.w.owner_ctx.now;
    placed_and_ended(&r, t0, "no_answer").await;
    // Inside the gap (4 hours by default): refused.
    let soon = at(&r.w.owner_ctx, t0 + time::Duration::minutes(30));
    assert_eq!(
        reason(calls::place(&r.w.deps, &soon, commercial(&r)).await),
        "attempt_gap"
    );
    // With no gap, the cap of three calls in seven days refuses the fourth.
    let policy = CallPolicy {
        attempt_gap_minutes: 0,
        ..CallPolicy::default()
    };
    calls::policy_set(&r.w.deps, &r.w.owner_ctx, calls::PolicyInput::from(policy))
        .await
        .unwrap();
    placed_and_ended(&r, t0 + time::Duration::minutes(1), "no_answer").await;
    placed_and_ended(&r, t0 + time::Duration::minutes(2), "no_answer").await;
    let fourth = at(&r.w.owner_ctx, t0 + time::Duration::minutes(3));
    assert_eq!(
        reason(calls::place(&r.w.deps, &fourth, commercial(&r)).await),
        "attempt_limit"
    );
    // The window moves on: eight days later the person may be called again.
    let later = t0 + time::Duration::days(8);
    placed_and_ended(&r, later, "no_answer").await;
}

/// What `calls.check` says of the rig's person at `ctx`'s time: purpose, reason, from when.
async fn checked(r: &Rig, ctx: &jt_app::ctx::Ctx, body: Value) -> Value {
    let input = serde_json::from_value(body).unwrap();
    let out = calls::check(&r.w.deps, ctx, input).await.unwrap();
    assert_eq!(out.person_id, r.person);
    let mut by = serde_json::Map::new();
    for p in serde_json::to_value(out.purposes)
        .unwrap()
        .as_array()
        .unwrap()
    {
        by.insert(p["purpose"].as_str().unwrap().into(), p.clone());
    }
    Value::Object(by)
}

#[tokio::test]
async fn whether_a_person_can_be_called_is_known_before_the_call() {
    let r = rig().await;
    let before = r.w.uow.snapshot().ledger.len();
    let by = checked(&r, &r.w.owner_ctx, json!({ "phone": "0532 123 45 67" })).await;
    assert_eq!(by["commercial"]["open"], true);
    assert_eq!(by["service"]["reason"], "no_relationship");
    assert_eq!(by["callback"]["reason"], "no_recent_inbound");
    // Asking leaves no trace and rings nobody.
    assert_eq!(r.w.uow.snapshot().ledger.len(), before);
    assert!(r.netgsm.calls().is_empty());

    let t0 = r.w.owner_ctx.now;
    placed_and_ended(&r, t0, "no_answer").await;
    let soon = at(&r.w.owner_ctx, t0 + time::Duration::minutes(30));
    let by = checked(&r, &soon, json!({ "person_id": r.person })).await;
    assert_eq!(by["commercial"]["reason"], "attempt_gap");
    let from = by["commercial"]["from"].as_str().unwrap();
    assert_eq!(
        time::OffsetDateTime::parse(from, &time::format_description::well_known::Rfc3339).unwrap(),
        t0 + time::Duration::hours(4)
    );
    // The same answer as the call itself.
    assert_eq!(
        reason(calls::place(&r.w.deps, &soon, commercial(&r)).await),
        "attempt_gap"
    );
}

#[tokio::test]
async fn an_agents_own_call_is_checked_on_its_bridge() {
    let r = rig().await;
    let by = checked(
        &r,
        &r.w.owner_ctx,
        json!({ "person_id": r.person, "mode": "agent" }),
    )
    .await;
    assert_eq!(by["commercial"]["reason"], "bridge_offline");
}

#[tokio::test]
async fn a_number_nobody_holds_is_not_found_when_checked() {
    let r = rig().await;
    let input = serde_json::from_value(json!({ "phone": "05329999999" })).unwrap();
    let err = calls::check(&r.w.deps, &r.w.owner_ctx, input)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_call_the_pbx_turned_down_is_no_attempt_but_an_uncertain_one_is() {
    let r = rig().await;
    let t0 = r.w.owner_ctx.now;
    let try_at = async |minutes: i64| {
        let ctx = at(&r.w.owner_ctx, t0 + time::Duration::minutes(minutes));
        calls::place(&r.w.deps, &ctx, commercial(&r)).await
    };
    // Turned down as often as the cap: nobody was called, so the next call may go at once.
    for minute in 0..3 {
        r.netgsm
            .push_click_to_call(Err(ConnectorError::permanent("the PBX trunk is not set")));
        let out = try_at(minute).await.unwrap();
        assert_eq!(out.call["end_cause"]["cause"], "failed");
    }
    // No answer from the PBX: the phone may have rung, so the gap holds.
    r.netgsm
        .push_click_to_call(Err(ConnectorError::transient("HTTP 502")));
    try_at(3).await.unwrap();
    assert_eq!(reason(try_at(4).await), "attempt_gap");
}

#[tokio::test]
async fn a_call_outside_the_hours_where_the_person_is_is_refused() {
    let r = rig().await;
    // 03:00 in Istanbul, where the number called (+90) is.
    let night = time::macros::datetime!(2026-11-03 00:00 UTC);
    assert_eq!(
        reason(calls::place(&r.w.deps, &at(&r.w.owner_ctx, night), commercial(&r)).await),
        "outside_callee_hours"
    );
    // The owner widens the hours: the same call is placed.
    let policy = CallPolicy {
        callee_from: 0,
        callee_to: 24,
        ..CallPolicy::default()
    };
    calls::policy_set(&r.w.deps, &r.w.owner_ctx, calls::PolicyInput::from(policy))
        .await
        .unwrap();
    accepted(&r, "crm-night");
    calls::place(&r.w.deps, &at(&r.w.owner_ctx, night), commercial(&r))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_person_who_asks_not_to_be_called_is_never_called_again() {
    let r = rig().await;
    let t0 = r.w.owner_ctx.now;
    placed_and_ended(&r, t0, "refused_by_customer").await;
    assert_eq!(r.w.entries("calls.opt_out").len(), 1);
    let mut repos = r.w.uow.tenant(r.w.ws).await.unwrap();
    let suppressions = repos.suppressions().list(r.person).await.unwrap();
    assert!(
        suppressions
            .iter()
            .any(|s| s.channel == Channel::Phone && s.reason == SuppressionReason::Unsubscribe)
    );
    let consents = repos.consents().list(r.person).await.unwrap();
    let last = jt_inbox::effective_consent(&consents, r.person, Channel::Phone).unwrap();
    assert_eq!(last.kind, ConsentKind::Withdrawn);
    assert_eq!(last.source, ConsentSource::Customer);
    assert_eq!(last.sync_state, SyncState::Pending);
    drop(repos);
    // Days later, any purpose: refused.
    let later = at(&r.w.owner_ctx, t0 + time::Duration::days(30));
    assert_eq!(
        reason(calls::place(&r.w.deps, &later, commercial(&r)).await),
        "suppressed"
    );
}

#[tokio::test]
async fn a_reps_call_is_recorded_only_when_the_pbx_announces_it() {
    let r = rig().await;
    let pbx = r.pbx;
    r.w.uow.edit(|s| {
        for c in s.capabilities.iter_mut().filter(|c| c.capability.id == pbx) {
            c.capability.connector_public["recording_announced"] = json!(false);
        }
    });
    accepted(&r, "crm-1");
    let out = calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r))
        .await
        .unwrap();
    assert_eq!(out.call["recording"]["state"], "off", "{}", out.call);
    match &clicks(&r)[..] {
        [ConnectorCall::ClickToCall { public, .. }] => {
            assert_eq!(public["recording_allowed"], false);
        }
        other => panic!("one click-to-call: {other:?}"),
    }
}

#[tokio::test]
async fn a_business_line_is_called_without_consent_only_once_a_person_allows_it() {
    let r = rig_with(Policy::default(), None).await;
    let person = r.person;
    r.w.uow.edit(|s| {
        for p in s.inbox.people.iter_mut().filter(|p| p.id == person) {
            p.recipient_kind = jt_inbox::RecipientKind::Business;
        }
    });
    assert_eq!(
        reason(calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r)).await),
        "consent_missing"
    );
    let allowing = CallPolicy {
        business_lines: true,
        ..CallPolicy::default()
    };
    // An agent cannot turn it on.
    let agent = r.w.agent(&["calls.work", "calls.manage"]).await;
    let e = calls::policy_set(
        &r.w.deps,
        &agent,
        calls::PolicyInput::from(allowing.clone()),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(e.details["field"], "business_lines");
    calls::policy_set(
        &r.w.deps,
        &r.w.owner_ctx,
        calls::PolicyInput::from(allowing),
    )
    .await
    .unwrap();
    // The number is Turkish, where a business's line may be called: placed.
    accepted(&r, "crm-b2b");
    calls::place(&r.w.deps, &r.w.owner_ctx, commercial(&r))
        .await
        .unwrap();
}

fn end_input(body: Value) -> EndInput {
    serde_json::from_value(body).unwrap()
}

/// The `details.reason` of a desk rule's refusal.
fn desk_reason<T: std::fmt::Debug>(result: Result<T, jt_app::error::AppError>) -> String {
    let e = result.expect_err("a refusal");
    assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
    e.details["reason"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_call_follows_its_scenario_and_ends_by_the_workspaces_own_outcomes() {
    let r = rig().await;
    no_attempt_rules(&r).await;
    let (deps, ctx) = (&r.w.deps, &r.w.owner_ctx);

    // The desk: two outcomes of the workspace's own, a topic, and a scenario asking for fields.
    let desk = calls::outcomes_set(
        deps,
        ctx,
        serde_json::from_value(json!({
            "outcomes": [
                { "key": "sold", "label": "Sold", "base": "connected", "note_required": true },
                { "key": "busy", "label": "Busy", "base": "no_answer" },
                { "key": "later", "label": "Later", "base": "callback_requested", "follow_up_required": true },
            ],
            "topics": ["Price"],
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(desk.outcomes.len(), 3);
    let scenario = |goal: &str| {
        serde_json::from_value::<jt_calls::Scenario>(json!({
            "key": "renewal", "name": "Renewal", "language": "en", "goal": goal,
            "purpose": "commercial",
            "fields": [
                { "key": "renews", "label": "Renews", "kind": "yes_no", "required": true },
                { "key": "plan", "label": "Plan", "kind": "choice", "options": ["Small", "Large"] },
            ],
            "outcomes": ["sold", "busy"],
        }))
        .unwrap()
    };
    assert_eq!(
        calls::scenario_set(deps, ctx, scenario("Ask whether they renew"))
            .await
            .unwrap()
            .version,
        1
    );
    assert_eq!(
        calls::scenario_set(deps, ctx, scenario("Ask whether they renew this month"))
            .await
            .unwrap()
            .version,
        2
    );
    // The policy shows the desk, and a policy written back keeps it.
    let shown = calls::policy_get(deps, ctx).await.unwrap();
    assert_eq!(shown.desk.scenarios[0].version, 2);
    let mut plain = shown.clone();
    plain.desk = Default::default();
    assert_eq!(
        calls::policy_set(deps, ctx, plain.into())
            .await
            .unwrap()
            .desk,
        shown.desk
    );
    // An outcome a live scenario names stays.
    assert_eq!(
        desk_reason(
            calls::outcomes_set(
                deps,
                ctx,
                serde_json::from_value(json!({ "outcomes": [] })).unwrap()
            )
            .await
        ),
        "unknown_outcome"
    );

    // Placing: an unknown scenario, and one for another purpose, are refused.
    let place = |scenario: &str, purpose: &str| -> PlaceInput {
        serde_json::from_value(json!({
            "person_id": r.person, "purpose": purpose, "mode": "human",
            "rep_extension": "101", "scenario": scenario,
        }))
        .unwrap()
    };
    assert_eq!(
        desk_reason(calls::place(deps, ctx, place("nope", "commercial")).await),
        "unknown_scenario"
    );
    assert_eq!(
        desk_reason(calls::place(deps, ctx, place("renewal", "service")).await),
        "scenario_purpose"
    );
    accepted(&r, "crm-desk");
    let out = calls::place(deps, ctx, place("renewal", "commercial"))
        .await
        .unwrap();
    assert_eq!(out.call["scenario"]["key"], "renewal");
    assert_eq!(out.call["scenario"]["version"], 2);
    let id: jt_calls::CallId = serde_json::from_value(out.call["id"].clone()).unwrap();

    // Ending: each rule refuses and leaves the call open.
    for (body, reason) in [
        (json!({ "outcome": "connected" }), "result_required"),
        (json!({ "result": "gone" }), "unknown_result"),
        (json!({ "result": "later" }), "result_not_in_scenario"),
        (
            json!({ "result": "sold", "outcome": "no_answer" }),
            "outcome_mismatch",
        ),
        (json!({ "result": "sold" }), "note_required"),
        (
            json!({ "result": "sold", "summary": "ok", "topic": "Weather" }),
            "unknown_topic",
        ),
        (json!({ "result": "sold", "summary": "ok" }), "required"),
        (
            json!({ "result": "sold", "summary": "ok", "fields": { "renews": "yes" } }),
            "wrong_kind",
        ),
        (
            json!({ "result": "sold", "summary": "ok", "fields": { "renews": true, "x": 1 } }),
            "unknown_field",
        ),
    ] {
        assert_eq!(
            desk_reason(calls::end(deps, ctx, id, end_input(body.clone())).await),
            reason,
            "{body}"
        );
    }
    assert!(calls::get(deps, ctx, id).await.unwrap().call["outcome"].is_null());
    let ended = calls::end(
        deps,
        ctx,
        id,
        end_input(json!({
            "result": "sold", "summary": "Renews, large plan", "topic": "Price",
            "fields": { "renews": true, "plan": "Large" },
        })),
    )
    .await
    .unwrap();
    assert_eq!(ended.call["outcome"], "connected");
    assert_eq!(ended.call["result"], "sold");
    assert_eq!(ended.call["topic"], "Price");
    assert_eq!(
        ended.call["fields"],
        json!({ "renews": true, "plan": "Large" })
    );

    // A call that reached nobody owes no field.
    accepted(&r, "crm-desk-2");
    let out = calls::place(deps, ctx, place("renewal", "commercial"))
        .await
        .unwrap();
    let id: jt_calls::CallId = serde_json::from_value(out.call["id"].clone()).unwrap();
    let ended = calls::end(deps, ctx, id, end_input(json!({ "result": "busy" })))
        .await
        .unwrap();
    assert_eq!(ended.call["outcome"], "no_answer");

    // A retired scenario places no new call.
    let mut retired = scenario("Ask whether they renew this month");
    retired.active = false;
    assert_eq!(
        calls::scenario_set(deps, ctx, retired)
            .await
            .unwrap()
            .version,
        2
    );
    assert_eq!(
        desk_reason(calls::place(deps, ctx, place("renewal", "commercial")).await),
        "scenario_retired"
    );
}

#[tokio::test]
async fn a_manager_gives_an_item_to_a_worker_who_works_a_shift() {
    use jt_app::usecases::calls::queue;
    let r = rig().await;
    let (deps, ctx) = (&r.w.deps, &r.w.owner_ctx);
    let queue_with = |line: uuid::Uuid| -> jt_calls::Queue {
        serde_json::from_value(json!({
            "key": "renewals", "name": "Renewals", "purpose": "commercial", "line": line,
        }))
        .unwrap()
    };
    // The queue's line is one of the workspace's phone lines.
    assert_eq!(
        desk_reason(queue::queue_set(deps, ctx, queue_with(uuid::Uuid::nil())).await),
        "unknown_line"
    );
    queue::queue_set(deps, ctx, queue_with(r.pbx.as_uuid()))
        .await
        .unwrap();
    let add = serde_json::from_value(json!({ "queue": "renewals", "person_ids": [r.person] }));
    let item = queue::queue_add(deps, ctx, add.unwrap())
        .await
        .unwrap()
        .added[0]
        .id;
    let next = || queue::NextInput::default();
    let release = |body: Value| serde_json::from_value::<queue::ReleaseInput>(body).unwrap();
    let worker = |body: Value| serde_json::from_value::<queue::WorkerInput>(body).unwrap();

    // An agent asks for work, and so is a worker; the item is given to it alone.
    let agent = r.w.agent(&["calls.work"]).await;
    queue::worker_set(deps, &agent, worker(json!({ "state": "break" })))
        .await
        .unwrap();
    let key = queue::workers_list(deps, ctx).await.unwrap()[0]
        .worker
        .key
        .clone();
    let give = || release(json!({ "action": "assign", "worker": key }));
    let e = err(queue::item_release(deps, &agent, item, give()).await);
    assert_eq!(e.code, ErrorCode::Forbidden);
    let given = queue::item_release(deps, ctx, item, give()).await.unwrap();
    assert_eq!(given.assigned_to.as_deref(), Some(key.as_str()));
    assert!(queue::next(deps, ctx, next()).await.unwrap().item.is_none());

    // Outside its shift the agent is handed nothing; the shift is a manager's to write.
    let shift = |to: &str| json!({ "worker": key, "hours": [{ "days": [1, 2, 3, 4, 5, 6, 7], "from": "00:00", "to": to }] });
    let mut own = shift("24:00");
    own.as_object_mut().unwrap().remove("worker");
    let e = err(queue::worker_set(deps, &agent, worker(own)).await);
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(
        desk_reason(queue::worker_set(deps, ctx, worker(shift("25:00"))).await),
        "bad_hours"
    );
    queue::worker_set(deps, &agent, worker(json!({ "state": "available" })))
        .await
        .unwrap();
    queue::worker_set(deps, ctx, worker(shift("00:01")))
        .await
        .unwrap();
    assert_eq!(
        reason(queue::next(deps, &agent, next()).await),
        "outside_shift"
    );
    queue::worker_set(deps, ctx, worker(shift("24:00")))
        .await
        .unwrap();
    let handed = queue::next(deps, &agent, next()).await.unwrap();
    assert_eq!(handed.item.unwrap().id, item);

    // Put back, it is anybody's again.
    let back = queue::item_release(deps, ctx, item, release(json!({ "action": "requeue" })));
    assert_eq!(back.await.unwrap().assigned_to, None);
    let handed = queue::next(deps, ctx, next()).await.unwrap();
    assert_eq!(handed.item.unwrap().id, item);
}

#[tokio::test]
async fn a_queue_hands_its_items_to_fitting_workers_and_a_calls_outcome_settles_them() {
    use jt_app::usecases::calls::{board, queue};
    use jt_calls::{ItemState, WorkerState};

    let r = rig().await;
    let (deps, ctx) = (&r.w.deps, &r.w.owner_ctx);
    let now = ctx.now;
    let input = |body: Value| body;

    // A queue follows a scenario the desk has.
    let renewals = |scenario: Option<&str>| -> jt_calls::Queue {
        serde_json::from_value(json!({
            "key": "renewals", "name": "Renewals", "purpose": "commercial",
            "scenario": scenario, "skill": "sales", "priority": 5,
            "max_attempts": 2, "retry_minutes": 30,
        }))
        .unwrap()
    };
    assert_eq!(
        desk_reason(queue::queue_set(deps, ctx, renewals(Some("nope"))).await),
        "unknown_scenario"
    );
    queue::queue_set(deps, ctx, renewals(None)).await.unwrap();

    // People go on it once; who is unknown is skipped and named.
    let stranger = jt_inbox::PersonId::new_v7();
    let add = || {
        serde_json::from_value::<queue::AddInput>(input(json!({
            "queue": "renewals", "person_ids": [r.person, stranger], "note": "Renews in May",
        })))
        .unwrap()
    };
    let out = queue::queue_add(deps, ctx, add()).await.unwrap();
    assert_eq!(out.added.len(), 1);
    assert_eq!(out.skipped[0].reason, "no_such_person");
    let item = out.added[0].id;
    let again = queue::queue_add(deps, ctx, add()).await.unwrap();
    assert!(again.added.is_empty());
    assert_eq!(again.skipped[0].reason, "already_queued");

    // A worker without the queue's skill is handed nothing of it.
    let next = |queue: Option<&str>| {
        serde_json::from_value::<queue::NextInput>(json!({ "queue": queue })).unwrap()
    };
    assert_eq!(
        reason(queue::next(deps, ctx, next(Some("renewals"))).await),
        "skill_missing"
    );
    assert!(
        queue::next(deps, ctx, next(None))
            .await
            .unwrap()
            .item
            .is_none()
    );
    let worker = |body: Value| serde_json::from_value::<queue::WorkerInput>(body).unwrap();
    queue::worker_set(
        deps,
        ctx,
        worker(json!({ "skills": ["sales"], "state": "break" })),
    )
    .await
    .unwrap();
    // Nor is a worker on a break.
    assert_eq!(
        reason(queue::next(deps, ctx, next(None)).await),
        "worker_not_available"
    );
    assert_eq!(
        desk_reason(queue::worker_set(deps, ctx, worker(json!({ "state": "on_call" }))).await),
        "set_by_calls"
    );
    queue::worker_set(deps, ctx, worker(json!({ "state": "available" })))
        .await
        .unwrap();

    // The next item comes with what its call needs; the number is masked.
    let handed = queue::next(deps, ctx, next(None)).await.unwrap();
    let got = handed.item.unwrap();
    assert_eq!((got.id, got.state), (item, ItemState::Taken));
    assert_eq!(got.note.as_deref(), Some("Renews in May"));
    assert_eq!(handed.queue.unwrap().key, "renewals");
    let person = handed.person.unwrap();
    assert_eq!(person["name"], "Ada");
    assert!(!person["phone"].as_str().unwrap().contains("1234567"));
    // Taken, it is nobody else's.
    assert!(
        queue::next(deps, ctx, next(None))
            .await
            .unwrap()
            .item
            .is_none()
    );
    let listed = queue::queue_items(deps, ctx, Default::default())
        .await
        .unwrap();
    assert_eq!((listed.counts[0].taken, listed.counts[0].due), (1, 0));

    // Whether its call would go is known from the item alone.
    let input = serde_json::from_value(json!({ "queue_item": item })).unwrap();
    let known = calls::check(deps, ctx, input).await.unwrap();
    assert_eq!(known.person_id, r.person);
    assert!(
        known
            .purposes
            .iter()
            .any(|p| p.open && p.purpose == jt_calls::CallPurpose::Commercial)
    );

    // Its call is the queue's: the purpose is the queue's, the person the item's.
    let place = |purpose: &str| -> PlaceInput {
        serde_json::from_value(json!({
            "queue_item": item, "purpose": purpose, "mode": "human", "rep_extension": "101",
        }))
        .unwrap()
    };
    assert_eq!(
        desk_reason(calls::place(deps, ctx, place("service")).await),
        "queue_purpose"
    );
    accepted(&r, "crm-queue");
    let out = calls::place(deps, ctx, place("commercial")).await.unwrap();
    assert_eq!(out.call["person_id"], json!(r.person));
    assert_eq!(out.call["queue_item"], json!(item));
    let id: jt_calls::CallId = serde_json::from_value(out.call["id"].clone()).unwrap();
    let workers = queue::workers_list(deps, ctx).await.unwrap();
    assert_eq!(workers[0].worker.state, WorkerState::OnCall);
    assert!(workers[0].own);
    // The board shows the call with who holds it, the number masked.
    let board = board::board(deps, ctx).await.unwrap();
    assert_eq!((board.queues.len(), board.queues[0].count.taken), (1, 1));
    assert_eq!(board.live.len(), 1);
    let live = &board.live[0];
    assert_eq!(live.id, id);
    assert_eq!(live.worker.as_ref(), Some(&workers[0].worker.key));
    assert_eq!(live.person_name.as_deref(), Some("Ada"));
    assert!(!live.counterpart.contains("1234567"));

    // Nobody answered: the item waits the queue's retry time, and the worker is free again.
    calls::end(deps, ctx, id, end_input(json!({ "outcome": "no_answer" })))
        .await
        .unwrap();
    assert!(board::board(deps, ctx).await.unwrap().live.is_empty());
    // Today's measures count it, and name its worker and its line.
    let today = |days| board::MeasuresQuery { days: Some(days) };
    let later = at(ctx, now + time::Duration::minutes(1));
    let m = board::measures(deps, &later, today(1)).await.unwrap();
    assert!(m.complete);
    assert_eq!(
        (m.measures.placed.placed, m.measures.placed.reached),
        (1, 0)
    );
    assert_eq!(m.measures.outcomes[0].key, "no_answer");
    assert_eq!(m.measures.workers[0].calls, 1);
    assert!(
        m.names
            .contains_key(&m.measures.lines[0].capability_id.to_string())
    );
    for days in [0, 91] {
        let refused = board::measures(deps, &later, today(days))
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Validation);
    }
    // A rep without calls.manage sees the board, not the measures.
    let mut rep = later.clone();
    rep.permissions = [jt_tenancy::Permission::CallsWork].into_iter().collect();
    assert!(board::board(deps, &rep).await.is_ok());
    let refused = board::measures(deps, &rep, today(1)).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let listed = queue::queue_items(deps, ctx, Default::default())
        .await
        .unwrap();
    let it = &listed.items[0].item;
    assert_eq!(
        (it.state, it.attempts, it.due_at),
        (ItemState::Waiting, 1, now + time::Duration::minutes(30))
    );
    assert_eq!(listed.counts[0].later, 1);
    assert_eq!(
        queue::workers_list(deps, ctx).await.unwrap()[0]
            .worker
            .state,
        WorkerState::Available
    );
    assert!(
        queue::next(deps, ctx, next(None))
            .await
            .unwrap()
            .item
            .is_none()
    );

    // Due again, it is handed out; the fence still decides the call (the policy's gap between
    // attempts is longer than the queue's retry), and a refusal that passes with time puts the
    // item back for an hour.
    let later = at(ctx, now + time::Duration::minutes(31));
    assert_eq!(
        queue::next(deps, &later, next(None))
            .await
            .unwrap()
            .item
            .unwrap()
            .id,
        item
    );
    assert_eq!(
        reason(calls::place(deps, &later, place("commercial")).await),
        "attempt_gap"
    );
    let listed = queue::queue_items(deps, &later, Default::default())
        .await
        .unwrap();
    let it = &listed.items[0].item;
    assert_eq!(
        (it.state, it.attempts, it.due_at),
        (
            ItemState::Waiting,
            1,
            later.now + time::Duration::minutes(60)
        )
    );

    // An item is closed without a call, once.
    let release = |action: &str| {
        serde_json::from_value::<queue::ReleaseInput>(json!({ "action": action })).unwrap()
    };
    let closed = queue::item_release(deps, &later, item, release("drop"))
        .await
        .unwrap();
    assert_eq!(
        (closed.state, closed.closed_reason.as_deref()),
        (ItemState::Dropped, Some("released"))
    );
    assert_eq!(
        reason(queue::item_release(deps, &later, item, release("requeue")).await),
        "item_closed"
    );
}

#[tokio::test]
async fn a_call_that_comes_in_goes_where_the_rules_send_it_and_a_missed_caller_is_queued() {
    use jt_app::usecases::calls::{inbound, queue};
    use jt_calls::{Inbound, ItemState, Reason, Target};

    let r = rig().await;
    let (deps, ctx) = (&r.w.deps, &r.w.owner_ctx);
    let ask = |body: Value| serde_json::from_value::<inbound::RouteInput>(body).unwrap();
    let list = || inbound::inbound_list(deps, ctx, inbound::ListInput::default());

    // Without rules in force a line is told nothing, and nothing is kept.
    let off = inbound::inbound_route(deps, ctx, ask(json!({ "from": "05321234567" })))
        .await
        .unwrap();
    assert!(!off.active && off.decision.is_none());
    assert_eq!(
        serde_json::to_value(&off).unwrap(),
        json!({ "active": false })
    );
    assert!(list().await.unwrap().calls.is_empty());

    let rules = |missed: Option<&str>, tz: &str| -> Inbound {
        serde_json::from_value(json!({
            "active": true,
            "tz": tz,
            "hours": [{ "days": [1, 2, 3, 4, 5], "from": "09:00", "to": "18:00" }],
            "holidays": [{ "date": "2027-01-01", "name": "New year" }],
            "blocked": ["+4915100000000"],
            "closed": { "say": "We are closed.", "to": { "kind": "voicemail" } },
            "menu": [
                { "key": "1", "label": "Sales", "step": { "to": { "kind": "worker", "skill": "sales" } } },
                { "key": "2", "label": "Support", "step": { "say": "One moment.", "to": { "kind": "line", "code": "7" } } },
                { "key": "3", "label": "Office", "step": { "to": { "kind": "number", "to": "+493012345678" } } },
            ],
            "otherwise": { "to": { "kind": "line", "code": "0" } },
            "overflow": { "say": "We will call you back.", "to": { "kind": "callback" } },
            "missed_queue": missed,
        }))
        .unwrap()
    };
    // The zone must be one the clock knows, and the missed-call queue one of the desk's.
    assert_eq!(
        desk_reason(inbound::inbound_set(deps, ctx, rules(None, "Mars/Olympus")).await),
        "unknown_tz"
    );
    assert_eq!(
        desk_reason(inbound::inbound_set(deps, ctx, rules(Some("missed"), "Europe/Berlin")).await),
        "unknown_queue"
    );
    queue::queue_set(
        deps,
        ctx,
        serde_json::from_value(
            json!({ "key": "missed", "name": "Missed calls", "purpose": "callback" }),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    inbound::inbound_set(deps, ctx, rules(Some("missed"), "Europe/Berlin"))
        .await
        .unwrap();

    // A dry run asks about any moment and keeps nothing. Monday 2026-12-21, 10:00 in Berlin.
    let open = "2026-12-21T09:00:00Z";
    let dry = |body: Value| async move {
        let mut body = body;
        body["dry_run"] = json!(true);
        inbound::inbound_route(deps, ctx, ask(body)).await.unwrap()
    };
    let support = dry(json!({ "from": "05321234567", "key": "2", "at": open })).await;
    let d = support.decision.clone().unwrap();
    assert_eq!((d.reason, d.say.as_str()), (Reason::Menu, "One moment."));
    assert_eq!(support.code.as_deref(), Some("7"));
    // The caller is the person Jeeta has for the number.
    assert_eq!(support.caller.as_ref().unwrap().id, r.person);
    assert_eq!(support.caller.as_ref().unwrap().name, "Ada");
    // 18:00 local is closed; so is the holiday, by the local date.
    let late =
        dry(json!({ "from": "05321234567", "key": "2", "at": "2026-12-21T17:00:00Z" })).await;
    assert_eq!(late.decision.unwrap().reason, Reason::Closed);
    let holiday = dry(json!({ "from": "05321234567", "at": "2026-12-31T23:30:00Z" })).await;
    let h = holiday.decision.unwrap();
    assert_eq!((h.reason, h.to), (Reason::Holiday, Target::Voicemail));
    let blocked = dry(json!({ "from": "+4915100000000", "key": "2", "at": open })).await;
    assert_eq!(blocked.code.as_deref(), Some("hang_up"));
    let office = dry(json!({ "from": "+4915111111111", "key": "3", "at": open })).await;
    assert_eq!(office.code.as_deref(), Some("+493012345678"));
    assert!(office.caller.is_none());
    // Nobody with the skill is available: the overflow step answers.
    let sales = dry(json!({ "from": "05321234567", "key": "1", "at": open })).await;
    assert_eq!(sales.decision.unwrap().reason, Reason::Overflow);
    assert!(list().await.unwrap().calls.is_empty());
    assert!(
        reason_of(inbound::inbound_route(deps, ctx, ask(json!({ "from": "1", "at": open }))).await)
            .contains("dry run")
    );

    // An available worker with the skill and an extension is rung, by the one waiting longest.
    let worker = |body: Value| serde_json::from_value::<queue::WorkerInput>(body).unwrap();
    queue::worker_set(
        deps,
        ctx,
        worker(json!({ "skills": ["sales"], "state": "available", "extension": "101" })),
    )
    .await
    .unwrap();
    let rung = dry(json!({ "from": "05321234567", "key": "1", "at": open })).await;
    let d = rung.decision.unwrap();
    assert_eq!(
        (d.reason, d.extension.as_deref()),
        (Reason::Menu, Some("101"))
    );
    assert_eq!(rung.code.as_deref(), Some("101"));
    queue::worker_set(deps, ctx, worker(json!({ "state": "break" })))
        .await
        .unwrap();

    // For real, with the hours taken away so the test's own clock is inside them: the caller
    // who reaches nobody is recorded, masked, and put on the missed-call queue once.
    let mut always = rules(Some("missed"), "Europe/Berlin");
    always.hours.clear();
    inbound::inbound_set(deps, ctx, always).await.unwrap();
    let missed = inbound::inbound_route(
        deps,
        ctx,
        ask(json!({ "from": "05321234567", "key": "1", "call_ref": "pbx-1" })),
    )
    .await
    .unwrap();
    assert_eq!(missed.decision.as_ref().unwrap().reason, Reason::Overflow);
    let item = missed.queue_item.expect("queued");
    let out = list().await.unwrap();
    assert!(out.open_now);
    assert_eq!(out.calls.len(), 1);
    let call = &out.calls[0];
    assert_eq!(call.person_name.as_deref(), Some("Ada"));
    assert_eq!(call.call.person_id, Some(r.person));
    assert_eq!(call.call.queue_item, Some(item));
    assert!(!call.call.from.contains("1234567"), "{}", call.call.from);
    // The same call asking again (another key) replaces its record and queues nobody twice.
    let again = inbound::inbound_route(
        deps,
        ctx,
        ask(json!({ "from": "05321234567", "key": "2", "call_ref": "pbx-1" })),
    )
    .await
    .unwrap();
    assert_eq!(again.code.as_deref(), Some("7"));
    let out = list().await.unwrap();
    assert_eq!(out.calls.len(), 1);
    assert_eq!(out.calls[0].call.to, Target::Line { code: "7".into() });
    assert_eq!(out.calls[0].call.queue_item, Some(item));
    let waiting = queue::queue_items(
        deps,
        ctx,
        serde_json::from_value(json!({ "queue": "missed" })).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(waiting.items.len(), 1);
    assert_eq!(waiting.items[0].item.state, ItemState::Waiting);
    assert_eq!(
        waiting.items[0].item.note.as_deref(),
        Some("inbound:overflow")
    );

    // A stranger who reaches nobody becomes a person, so they can be called back; a blocked
    // number is recorded and owed nothing.
    let stranger = inbound::inbound_route(
        deps,
        ctx,
        ask(json!({ "from": "+4915111111111", "key": "1" })),
    )
    .await
    .unwrap();
    assert!(stranger.queue_item.is_some());
    let blocked = inbound::inbound_route(deps, ctx, ask(json!({ "from": "+4915100000000" })))
        .await
        .unwrap();
    assert!(blocked.queue_item.is_none());
    let out = list().await.unwrap();
    assert_eq!(out.calls.len(), 3);
    assert!(
        out.calls
            .iter()
            .all(|c| !c.call.from.contains("15111111111"))
    );
    assert_eq!(
        out.calls
            .iter()
            .filter(|c| c.call.person_id.is_some())
            .count(),
        2
    );
    // The ledger names no number.
    let routed = r.w.ledger("calls.inbound_routed");
    assert_eq!(routed.len(), 4);
    assert!(
        routed
            .iter()
            .all(|e| !serde_json::to_string(&e.payload).unwrap().contains("+49"))
    );

    // A member who may not manage calls cannot change the rules.
    let mut member = ctx.clone();
    member
        .permissions
        .remove(&jt_tenancy::Permission::CallsManage);
    let e = inbound::inbound_set(deps, &member, Inbound::default())
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
}

fn reason_of<T: std::fmt::Debug>(result: Result<T, jt_app::error::AppError>) -> String {
    let e = result.expect_err("a refusal");
    assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
    e.message
}

#[tokio::test]
async fn a_call_is_judged_by_the_card_and_its_worker_is_told_with_the_next_item() {
    use jt_app::usecases::calls::{board, queue, review};

    let r = rig().await;
    no_attempt_rules(&r).await;
    let (deps, ctx) = (&r.w.deps, &r.w.owner_ctx);
    accepted(&r, "crm-review");
    let out = calls::place(deps, ctx, commercial(&r)).await.unwrap();
    let id: jt_calls::CallId = serde_json::from_value(out.call["id"].clone()).unwrap();
    // Somebody else reviews.
    let mut lead = ctx.clone();
    lead.actor = jt_ledger::Actor::Human {
        user_id: jt_tenancy::UserId::new_v7(),
    };
    let input = |body: Value| serde_json::from_value::<review::ReviewInput>(body).unwrap();
    let marks = |need: &str, note: &str| {
        input(json!({ "marks": { "greeting": "met", "need": need }, "note": note }))
    };
    let judge = |who: jt_app::ctx::Ctx, body: review::ReviewInput| async move {
        review::review(deps, &who, id, body).await
    };

    assert_eq!(
        reason(judge(lead.clone(), marks("met", "")).await),
        "call_not_ended"
    );
    calls::end(deps, ctx, id, end_input(json!({ "outcome": "connected" })))
        .await
        .unwrap();
    assert_eq!(
        reason(judge(lead.clone(), marks("met", "")).await),
        "not_answered"
    );
    let mut t = r.w.uow.tenant(r.w.ws).await.unwrap();
    let mut session = t.calls().lock(id).await.unwrap().unwrap();
    session.answered_at = Some(session.started_at);
    t.calls().update(session, ctx.now).await.unwrap();
    t.commit().await.unwrap();

    // Without a card nothing is judged.
    assert_eq!(
        desk_reason(judge(lead.clone(), marks("met", "")).await),
        "no_scorecard"
    );
    let card = |body: Value| {
        serde_json::from_value::<review::ScorecardInput>(json!({ "criteria": body })).unwrap()
    };
    assert_eq!(
        desk_reason(
            review::scorecard_set(
                deps,
                ctx,
                card(json!([{ "key": "need", "label": "Need", "weight": 0 }]))
            )
            .await
        ),
        "bad_weight"
    );
    review::scorecard_set(
        deps,
        ctx,
        card(json!([
            { "key": "greeting", "label": "Greets by name", "weight": 1 },
            { "key": "need", "label": "Asks what they need", "weight": 3 },
        ])),
    )
    .await
    .unwrap();
    // The policy's own door leaves the card as it is.
    no_attempt_rules(&r).await;

    assert_eq!(
        reason(judge(ctx.clone(), marks("met", "")).await),
        "own_call"
    );
    assert_eq!(
        desk_reason(
            judge(
                lead.clone(),
                input(json!({ "marks": { "greeting": "met" } }))
            )
            .await
        ),
        "unmarked"
    );
    assert_eq!(
        desk_reason(judge(lead.clone(), marks("missed", "")).await),
        "note_required"
    );
    let out = judge(lead.clone(), marks("missed", "Ask before you offer"))
        .await
        .unwrap();
    assert_eq!(out.call["review"]["score"], 25);
    assert_eq!(out.call["review"]["note"], "Ask before you offer");

    // It counts in the measures, against the target.
    let later = at(ctx, ctx.now + time::Duration::minutes(1));
    let m = board::measures(deps, &later, Default::default())
        .await
        .unwrap()
        .measures;
    assert_eq!((m.quality, m.reviewed), (Some(25.0), 1));
    assert_eq!(m.workers[0].quality, Some(25.0));
    assert!(m.missed.contains(&"quality"));

    // The worker who held the call hears it with the next item; nobody else does.
    queue::queue_set(
        deps,
        ctx,
        serde_json::from_value(json!({ "key": "q", "name": "Q", "purpose": "commercial" }))
            .unwrap(),
    )
    .await
    .unwrap();
    let add = json!({ "queue": "q", "person_ids": [r.person] });
    queue::queue_add(deps, ctx, serde_json::from_value(add).unwrap())
        .await
        .unwrap();
    let handed = queue::next(deps, ctx, Default::default()).await.unwrap();
    assert_eq!(handed.coaching.len(), 1);
    assert_eq!(handed.coaching[0].missed, ["Asks what they need"]);
    let item = handed.item.unwrap().id;
    let back = json!({ "action": "requeue" });
    queue::item_release(deps, ctx, item, serde_json::from_value(back).unwrap())
        .await
        .unwrap();
    let other = queue::next(deps, &lead, Default::default()).await.unwrap();
    assert!(other.item.is_some() && other.coaching.is_empty());
}

//! The phone line's setup (`usecases::calls::line`): what stands between a person who knows
//! nothing about phones and a phone that rings, one's own phone as the line, and the test call.
mod support;

use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::CallReceipt;
use jt_app::usecases::calls::line::{self, ConfirmInput, LineOut, SetupInput, TestInput};
use jt_app::usecases::calls::{self, EndInput, PlaceInput};
use jt_app::usecases::inbox::people;
use jt_app::usecases::jobs;
use jt_app::usecases::readiness::CheckState;
use jt_calls::line::SetupStage;
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{ConnectorError, Credential, Provider};
use jt_inbox::{Channel, Consent, ConsentId, ConsentKind, ConsentSource, PersonId, SyncState};
use jt_testkit::fakes::{ConnectorCall, ScriptedConnector, ScriptedRegistry};
use serde_json::{Value, json};
use support::*;
use time::Duration;

struct Rig {
    w: World,
    netgsm: Arc<ScriptedConnector>,
}

async fn rig() -> Rig {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    let netgsm = Arc::new(ScriptedConnector::new(Provider::Netgsm));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(netgsm.clone()));
    Rig { w, netgsm }
}

impl Rig {
    /// A verified NetGSM PBX with `trunk` and what its last probe found of its balance.
    async fn pbx(&self, trunk: Option<&str>, credit: &str) -> CapabilityId {
        let now = self.w.owner_ctx.now;
        let mut cap = Capability::new(
            CapabilityId::new_v7(),
            self.w.ws,
            NewCapability {
                kind_key: "netgsm_pbx".into(),
                name: "Santral".into(),
                connector_public: json!({
                    "access": { "kind": "netgsm_pbx", "username": "santral", "trunk": trunk },
                    "facts": { "balance": { "credit": credit, "packages": [] } },
                    "health": { "ok": true, "at": "2026-12-25T08:00:00Z" },
                }),
                ..Default::default()
            },
            now,
        )
        .unwrap();
        cap.external_id = Some(uuid::Uuid::now_v7().to_string());
        cap.status = StoredStatus::Verified;
        cap.last_verified_at = Some(now);
        let cred = Credential::NetgsmPbx {
            username: "santral".into(),
            password: "pbx-private".into(),
            trunk: trunk.map(Into::into),
            pbxnum: None,
        };
        let sealed = self
            .w
            .deps
            .seal
            .seal(self.w.ws, &serde_json::to_vec(&cred).unwrap())
            .unwrap();
        let id = cap.id;
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        r.capabilities().insert(cap, Some(sealed)).await.unwrap();
        r.commit().await.unwrap();
        id
    }

    async fn line(&self) -> LineOut {
        line::get(&self.w.deps, &self.w.owner_ctx).await.unwrap()
    }

    async fn own_phone(&self) -> LineOut {
        line::setup(
            &self.w.deps,
            &self.w.owner_ctx,
            SetupInput {
                kind: Some("own_phone".into()),
                stage: SetupStage::Chosen,
            },
        )
        .await
        .unwrap()
    }

    /// A person who agreed to be called.
    async fn person(&self) -> PersonId {
        let id = people::create(
            &self.w.deps,
            &self.w.owner_ctx,
            serde_json::from_value(json!({
                "display_name": "Ada",
                "identities": [{ "channel": "phone", "value": "05321234567" }],
                "source": "form",
            }))
            .unwrap(),
        )
        .await
        .unwrap()
        .person
        .id;
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        r.consents()
            .insert(Consent {
                id: ConsentId::new_v7(),
                person_id: id,
                channel: Channel::Phone,
                kind: ConsentKind::Explicit,
                source: ConsentSource::IysSync,
                at: self.w.owner_ctx.now - Duration::days(1),
                sync_state: SyncState::Sent,
                attempts: 0,
            })
            .await
            .unwrap();
        r.commit().await.unwrap();
        id
    }
}

fn call(person: PersonId) -> PlaceInput {
    serde_json::from_value(json!({
        "person_id": person, "purpose": "commercial", "mode": "human",
    }))
    .unwrap()
}

fn state(checks: &[jt_app::usecases::readiness::Check], key: &str) -> CheckState {
    checks.iter().find(|c| c.key == key).unwrap().state
}

#[tokio::test]
async fn nothing_connected_says_what_ways_there_are() {
    let r = rig().await;
    let out = r.line().await;
    assert!(!out.ready);
    assert!(out.lines.is_empty() && out.line.is_none());
    assert!(out.recipes.iter().any(|x| x.kind == "own_phone"));
    // Without a strategy no call goes out: said before a call is tried, not after.
    assert_eq!(state(&out.checks, "strategy"), CheckState::Missing);
}

#[tokio::test]
async fn a_line_without_money_is_never_ready() {
    let r = rig().await;
    r.w.approve_strategy().await;
    r.pbx(Some("8508401234"), "0,000").await;
    let out = r.line().await;
    assert!(!out.ready);
    let pbx = &out.lines[0];
    assert!(!pbx.ready);
    assert_eq!(state(&pbx.checks, "account"), CheckState::Ok);
    assert_eq!(state(&pbx.checks, "balance"), CheckState::Missing);
    let balance = pbx.checks.iter().find(|c| c.key == "balance").unwrap();
    assert_eq!(balance.fix.as_ref().unwrap().action, "top_up");
    assert!(balance.fix.as_ref().unwrap().url.is_some());
    assert_eq!(pbx.number.as_deref(), Some("0850 840 12 34"));
    // Nobody pushed a call yet: unknown, and it stops nobody from calling out.
    assert_eq!(state(&pbx.checks, "inbound"), CheckState::Unknown);
}

#[tokio::test]
async fn a_line_without_its_number_says_so() {
    let r = rig().await;
    r.w.approve_strategy().await;
    r.pbx(None, "120,50").await;
    let out = r.line().await;
    assert!(!out.lines[0].ready);
    assert_eq!(state(&out.lines[0].checks, "number"), CheckState::Missing);
    let e = line::test(
        &r.w.deps,
        &r.w.owner_ctx,
        TestInput {
            phone: Some("05060000000".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "number_missing");
}

#[tokio::test]
async fn a_test_rings_only_the_callers_own_phone_and_the_person_says_whether_it_rang() {
    let r = rig().await;
    r.w.approve_strategy().await;
    let pbx = r.pbx(Some("8508401234"), "120,50").await;
    let before = r.line().await;
    assert!(before.lines[0].ready && !before.ready, "no phone yet");
    assert_eq!(state(&before.checks, "phone"), CheckState::Missing);

    r.netgsm.push_call_placed(CallReceipt {
        provider_id: "crm".into(),
        call_id: Some("u-1".into()),
    });
    let test = || TestInput {
        phone: Some("05060000000".into()),
        ..Default::default()
    };
    let out = line::test(&r.w.deps, &r.w.owner_ctx, test()).await.unwrap();
    assert!(out.picked_up && out.failure.is_none());
    assert!(out.line.ready);
    assert_eq!(state(&out.line.checks, "phone"), CheckState::Unknown);
    let calls = r.netgsm.calls();
    let [
        ConnectorCall::ClickToCall {
            from_ext,
            to,
            public,
            ..
        },
    ] = calls.as_slice()
    else {
        panic!("one call: {calls:?}");
    };
    assert_eq!(
        (from_ext.as_str(), to.as_str()),
        ("05060000000", "8508401234")
    );
    assert_eq!(public["recording_allowed"], json!(false));
    // No customer's call was made.
    assert!(
        calls::list(&r.w.deps, &r.w.owner_ctx, Default::default())
            .await
            .unwrap()
            .is_empty()
    );

    let e = line::test(&r.w.deps, &r.w.owner_ctx, test())
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "just_tested");

    let heard = line::confirm(&r.w.deps, &r.w.owner_ctx, ConfirmInput { rang: true })
        .await
        .unwrap();
    assert_eq!(state(&heard.checks, "phone"), CheckState::Ok);
    assert_eq!(heard.me.tested.unwrap().line, pbx);
}

#[tokio::test]
async fn a_refused_test_says_why_and_counts_as_not_rung() {
    let r = rig().await;
    r.w.approve_strategy().await;
    r.pbx(Some("8508401234"), "120,50").await;
    r.netgsm
        .push_click_to_call(Err(ConnectorError::permanent("No registration Or Busy")));
    let out = line::test(
        &r.w.deps,
        &r.w.owner_ctx,
        TestInput {
            phone: Some("101".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(!out.picked_up && out.failure.is_some());
    assert_eq!(state(&out.line.checks, "phone"), CheckState::Failing);
}

#[tokio::test]
async fn ones_own_phone_is_a_line_at_once_and_the_person_dials() {
    let r = rig().await;
    r.w.approve_strategy().await;
    let out = r.own_phone().await;
    assert!(out.ready && out.setup.is_none());
    // Again is the same line.
    assert_eq!(r.own_phone().await.lines.len(), 1);

    let person = r.person().await;
    let placed = calls::place(&r.w.deps, &r.w.owner_ctx, call(person))
        .await
        .unwrap();
    assert_eq!(placed.dial.as_deref(), Some("+905321234567"));
    assert!(r.netgsm.calls().is_empty());
    let id = serde_json::from_value(placed.call["id"].clone()).unwrap();
    let got = calls::get(&r.w.deps, &r.w.owner_ctx, id).await.unwrap();
    assert!(got.dial.is_some());

    let mut end: EndInput = serde_json::from_value(json!({ "outcome": "reached" }))
        .unwrap_or_else(|_| serde_json::from_value(json!({ "outcome": "no_answer" })).unwrap());
    end.summary = Some("Konuştuk".into());
    let ended = calls::end(&r.w.deps, &r.w.owner_ctx, id, end)
        .await
        .unwrap();
    assert_eq!(ended.call["state"], "ended");
    let got = calls::get(&r.w.deps, &r.w.owner_ctx, id).await.unwrap();
    assert!(got.dial.is_none(), "an ended call has nothing to dial");
}

#[tokio::test]
async fn an_agent_never_starts_a_call_from_a_persons_own_phone() {
    let r = rig().await;
    r.w.approve_strategy().await;
    r.own_phone().await;
    let person = r.person().await;
    let agent = jt_app::ctx::Ctx {
        actor: jt_ledger::Actor::Agent {
            connection_id: jt_tenancy::AgentConnectionId::new_v7(),
            user_id: r.w.owner,
        },
        ..r.w.owner_ctx.clone()
    };
    let e = calls::place(&r.w.deps, &agent, call(person))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    // It is told before it tries; the person whose phone it is may call.
    let ask = async |ctx| {
        let input = serde_json::from_value(serde_json::json!({ "person_id": person })).unwrap();
        calls::check(&r.w.deps, ctx, input).await.unwrap().purposes
    };
    let told = ask(&agent).await;
    assert!(told.iter().all(|p| !p.open));
    assert_eq!(told[0].reason.as_deref(), Some("person_only"));
    let own = ask(&r.w.owner_ctx).await;
    assert!(
        own.iter()
            .all(|p| p.reason.as_deref() != Some("person_only"))
    );
    let out = line::get(&r.w.deps, &agent).await.unwrap();
    assert!(!out.ready && out.line.is_none());
}

#[tokio::test]
async fn an_own_phone_call_nobody_closed_ends_and_still_takes_its_outcome() {
    let r = rig().await;
    r.w.approve_strategy().await;
    r.own_phone().await;
    let person = r.person().await;
    let placed = calls::place(&r.w.deps, &r.w.owner_ctx, call(person))
        .await
        .unwrap();
    let id = serde_json::from_value(placed.call["id"].clone()).unwrap();
    let soon = r.w.owner_ctx.now + Duration::minutes(10);
    assert_eq!(jobs::run_rep_calls_follow(&r.w.deps, soon).await.changed, 0);
    let later = r.w.owner_ctx.now + jobs::CDR_WINDOW + Duration::minutes(1);
    let report = jobs::run_rep_calls_follow(&r.w.deps, later).await;
    assert_eq!((report.changed, report.failed), (1, 0));
    let got = calls::get(&r.w.deps, &r.w.owner_ctx, id).await.unwrap();
    assert_eq!(got.call["state"], "ended");
    assert_eq!(got.call["outcome"], Value::Null);
}

#[tokio::test]
async fn a_providers_line_is_taken_before_ones_own_phone_once_it_works() {
    let r = rig().await;
    r.w.approve_strategy().await;
    r.own_phone().await;
    let pbx = r.pbx(Some("8508401234"), "120,50").await;
    assert_eq!(r.line().await.line, Some(pbx));
    r.netgsm.push_call_placed(CallReceipt {
        provider_id: "crm".into(),
        call_id: None,
    });
    let person = r.person().await;
    let mut input = call(person);
    input.rep_extension = Some("101".into());
    let placed = calls::place(&r.w.deps, &r.w.owner_ctx, input)
        .await
        .unwrap();
    assert!(placed.dial.is_none());
    assert_eq!(r.netgsm.calls().len(), 1);
}

#[tokio::test]
async fn the_way_chosen_is_kept_until_its_line_stands() {
    let r = rig().await;
    let choose = |kind: Option<&str>, stage| SetupInput {
        kind: kind.map(Into::into),
        stage,
    };
    let out = line::setup(
        &r.w.deps,
        &r.w.owner_ctx,
        choose(Some("netgsm_pbx"), SetupStage::Applied),
    )
    .await
    .unwrap();
    assert_eq!(out.setup.unwrap().stage, SetupStage::Applied);
    r.pbx(Some("8508401234"), "12").await;
    assert!(r.line().await.setup.is_none());
    let e = line::setup(
        &r.w.deps,
        &r.w.owner_ctx,
        choose(Some("carrier_pigeon"), SetupStage::Chosen),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
}

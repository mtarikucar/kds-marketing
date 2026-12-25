//! A Verimor PBX as the phone line: connected with its key and one of its numbers, its events
//! routed to the line they name, and what they make of a rep's call and of one that came in.
mod support;

use std::sync::Arc;

use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::CallReceipt;
use jt_app::usecases::calls::{self, PlaceInput, line};
use jt_app::usecases::capabilities::CapabilityOut;
use jt_app::usecases::connector::{self, CredentialInput, SetCredentials};
use jt_app::usecases::inbox::people;
use jt_app::usecases::jobs;
use jt_app::usecases::readiness::CheckState;
use jt_app::usecases::webhook::{self, Delivery};
use jt_capability::{CapabilityId, StoredStatus};
use jt_connector::{ConnectorError, Credential, ProbeResult, Provider, verimor_hook_token};
use jt_inbox::{
    Channel, Consent, ConsentId, ConsentKind, ConsentSource, JourneyEventKind, SyncState,
};
use jt_testkit::fakes::{ConnectorCall, ScriptedConnector, ScriptedRegistry};
use serde_json::{Value, json};
use support::*;
use time::Duration;

const KEY: &str = "K-made-up-1";
const ONE: &str = "908500000001";
const TWO: &str = "902120000002";

struct Rig {
    w: World,
    verimor: Arc<ScriptedConnector>,
}

async fn rig() -> Rig {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    let verimor = Arc::new(ScriptedConnector::new(Provider::Verimor));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(verimor.clone()));
    Rig { w, verimor }
}

fn entering(target: Result<CapabilityId, &str>, key: &str, number: Option<&str>) -> SetCredentials {
    SetCredentials {
        capability_id: target.ok(),
        kind_key: target.err().map(|_| "verimor_pbx".into()),
        name: target.err().map(str::to_owned),
        external_id: None,
        credential: CredentialInput::VerimorPbx {
            key: key.into(),
            number: number.map(Into::into),
        },
    }
}

impl Rig {
    async fn enter(&self, input: SetCredentials) -> Result<CapabilityOut, AppError> {
        connector::set_credentials(&self.w.deps, &self.w.owner_ctx, input).await
    }

    fn probes(&self, number: &str, times: usize) {
        for _ in 0..times {
            self.verimor
                .push_probe(ProbeResult::success(5, json!({ "account_id": number })));
        }
    }

    async fn line(&self, name: &str, number: &str) -> CapabilityId {
        self.probes(number, 1);
        self.verimor
            .push_on_connected(Ok(json!({ "events_address": "set" })));
        self.enter(entering(Err(name), KEY, Some(number)))
            .await
            .unwrap()
            .capability
            .id
    }

    async fn sealed(&self, id: CapabilityId) -> Credential {
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        let sealed = r.capabilities().read_sealed(id).await.unwrap().unwrap();
        connector_credential(&self.w, &sealed)
    }

    /// What the PBX posts, through the address the connection wrote.
    async fn told(&self, form: &str) -> Delivery {
        let token = verimor_hook_token(KEY, self.w.ws);
        let lines = webhook::verimor_hook_open(&self.w.deps, self.w.ws, &token)
            .await
            .unwrap();
        let event = jt_verimor::event::parse(form.as_bytes()).unwrap();
        webhook::receive_verimor(
            &self.w.deps,
            self.w.ws,
            &lines,
            event.line.as_deref(),
            event.draft,
            form.as_bytes(),
        )
        .await
        .unwrap()
    }

    async fn consume(&self) {
        let later = self.w.owner_ctx.now + Duration::minutes(1);
        let report = jobs::run_inbox_consume(&self.w.deps, later).await;
        assert_eq!(report.failed, 0);
    }
}

fn connector_credential(w: &World, sealed: &[u8]) -> Credential {
    serde_json::from_slice(&w.deps.seal.open(w.ws, sealed).unwrap()).unwrap()
}

#[tokio::test]
async fn a_key_alone_finds_the_only_number_and_asks_which_of_several() {
    let r = rig().await;
    r.verimor.push_numbers(Ok(vec![ONE.into(), TWO.into()]));
    let e = r
        .enter(entering(Err("Santral"), KEY, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["field"], "credential.number");
    assert_eq!(e.details["reason"], "number_needed");
    assert_eq!(e.details["numbers"], json!([ONE, TWO]));

    r.verimor
        .push_numbers(Err(ConnectorError::auth("Gecersiz anahtar")));
    let e = r
        .enter(entering(Err("Santral"), "wrong", None))
        .await
        .unwrap_err();
    assert_eq!(e.details["field"], "credential.key");
    assert_eq!(e.details["error_kind"], "auth");

    r.verimor.push_numbers(Ok(vec![ONE.into()]));
    r.probes(ONE, 1);
    let made = r.enter(entering(Err("Santral"), KEY, None)).await.unwrap();
    assert_eq!(made.capability.status, StoredStatus::Verified);
    assert_eq!(made.capability.external_id.as_deref(), Some(ONE));
    assert!(!serde_json::to_string(&made).unwrap().contains(KEY));

    // Each business its own number, on the same key; one number is one line.
    let second = r.line("İkinci iş", "0212 000 00 02").await;
    let Credential::VerimorPbx { number, .. } = r.sealed(second).await else {
        panic!("a Verimor credential");
    };
    assert_eq!(number, TWO);
    let taken = r
        .enter(entering(Err("Aynı numara"), KEY, Some(TWO)))
        .await
        .unwrap_err();
    assert_eq!(taken.code, ErrorCode::Conflict);
    let typo = r
        .enter(entering(Err("Yanlış"), KEY, Some("12345")))
        .await
        .unwrap_err();
    assert_eq!(typo.details["field"], "credential.number");
}

#[tokio::test]
async fn an_edit_keeps_what_it_leaves_out_and_a_new_number_is_a_new_account() {
    let r = rig().await;
    let id = r.line("Santral", ONE).await;
    // A new key, the number left out: the one held stays.
    r.probes(ONE, 2);
    r.enter(entering(Ok(id), "K-new", None)).await.unwrap();
    assert!(matches!(
        r.sealed(id).await,
        Credential::VerimorPbx { key, number } if key == "K-new" && number == ONE
    ));
    // A new number, the key left blank.
    r.probes(TWO, 2);
    let moved = r.enter(entering(Ok(id), "", Some(TWO))).await.unwrap();
    assert_eq!(moved.capability.external_id.as_deref(), Some(TWO));
    assert!(matches!(
        r.sealed(id).await,
        Credential::VerimorPbx { key, number } if key == "K-new" && number == TWO
    ));
}

#[tokio::test]
async fn the_lines_lights_say_nothing_of_a_balance_nobody_tells() {
    let r = rig().await;
    r.w.approve_strategy().await;
    let id = r.line("Santral", ONE).await;
    let light = |out: &line::LineOut, key: &str| {
        let checks = &out.lines[0].checks;
        checks.iter().find(|c| c.key == key).map(|c| c.state)
    };
    let out = line::get(&r.w.deps, &r.w.owner_ctx).await.unwrap();
    assert!(out.lines[0].ready);
    assert_eq!(out.lines[0].number.as_deref(), Some("0850 000 00 01"));
    assert_eq!(light(&out, "balance"), None);
    assert_eq!(light(&out, "inbound"), Some(CheckState::Unknown));

    // The PBX's one address belongs to another system: calls that come in are not heard.
    r.probes(ONE, 2);
    r.verimor
        .push_on_connected(Ok(json!({ "events_address": "taken" })));
    r.enter(entering(Ok(id), "", None)).await.unwrap();
    let out = line::get(&r.w.deps, &r.w.owner_ctx).await.unwrap();
    assert_eq!(light(&out, "inbound"), Some(CheckState::Missing));
    assert!(out.lines[0].ready, "it stops nobody from calling out");

    r.told(&ringing_in("in-1", "05320000009")).await;
    let out = line::get(&r.w.deps, &r.w.owner_ctx).await.unwrap();
    assert_eq!(light(&out, "inbound"), Some(CheckState::Ok));
}

fn ringing_in(id: &str, from: &str) -> String {
    format!(
        "event_type=ringing&direction=inbound&caller_id_number={from}&destination_number=1001\
         &call_uuid={id}"
    )
}

#[tokio::test]
async fn the_address_opens_with_its_token_and_events_go_to_the_line_they_name() {
    let r = rig().await;
    let one = r.line("Bir", ONE).await;
    let two = r.line("İki", TWO).await;
    for (key, held) in [(KEY, 2), ("other", 0)] {
        let token = verimor_hook_token(key, r.w.ws);
        let lines = webhook::verimor_hook_open(&r.w.deps, r.w.ws, &token).await;
        assert_eq!(lines.unwrap().len(), held, "{key}");
    }

    let out = |id: &str, line: &str| {
        format!(
            "event_type=ringing&direction=outbound&outbound_caller_id_number={line}\
             &destination_number=905320000009&call_uuid={id}"
        )
    };
    assert!(matches!(r.told(&out("a", TWO)).await, Delivery::Stored(_)));
    assert_eq!(r.told(&out("a", TWO)).await, Delivery::Duplicate);
    // One that names no line is the first's.
    r.told(&ringing_in("b", "05320000009")).await;
    let events = r.w.uow.snapshot().inbound_events;
    let held: Vec<_> = events.iter().map(|e| e.event.capability_id).collect();
    assert_eq!(held, [Some(two), Some(one)]);
}

#[tokio::test]
async fn a_call_that_came_in_reaches_the_journey_at_its_hangup() {
    for answered in [false, true] {
        let r = rig().await;
        r.line("Santral", ONE).await;
        r.told(&ringing_in("in-1", "05320000009")).await;
        r.told(&format!(
            "event_type=hangup&direction=inbound&caller_id_number=05320000009\
             &destination_number=1001&call_uuid=in-1&answered={answered}&duration={}",
            if answered { 40 } else { 0 }
        ))
        .await;
        r.consume().await;
        let s = r.w.uow.snapshot().inbox;
        assert_eq!(s.people.len(), 1);
        assert_eq!(
            s.events[0].kind,
            JourneyEventKind::CallMade {
                connected: answered
            }
        );
    }
}

#[tokio::test]
async fn a_reps_call_follows_the_pbx_and_the_reps_own_phone_is_nobodys() {
    let r = rig().await;
    r.w.approve_strategy().await;
    r.line("Santral", ONE).await;
    let person = people::create(
        &r.w.deps,
        &r.w.owner_ctx,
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
    let mut t = r.w.uow.tenant(r.w.ws).await.unwrap();
    t.consents()
        .insert(Consent {
            id: ConsentId::new_v7(),
            person_id: person,
            channel: Channel::Phone,
            kind: ConsentKind::Explicit,
            source: ConsentSource::IysSync,
            at: r.w.owner_ctx.now - Duration::days(1),
            sync_state: SyncState::Sent,
            attempts: 0,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    // The rep's own mobile, kept as theirs by a test of the line.
    let receipt = |id: &str| CallReceipt {
        provider_id: id.into(),
        call_id: Some(id.into()),
    };
    r.verimor.push_call_placed(receipt("test-1"));
    line::test(
        &r.w.deps,
        &r.w.owner_ctx,
        line::TestInput {
            phone: Some("05060000000".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    r.verimor.push_call_placed(receipt("call-1"));
    let input: PlaceInput = serde_json::from_value(json!({
        "person_id": person, "purpose": "commercial", "mode": "human",
        "rep_extension": "05060000000",
    }))
    .unwrap();
    let placed = calls::place(&r.w.deps, &r.w.owner_ctx, input)
        .await
        .unwrap();
    let id = serde_json::from_value(placed.call["id"].clone()).unwrap();
    let asked = r.verimor.calls();
    let Some(ConnectorCall::ClickToCall { from_ext, to, .. }) = asked.last() else {
        panic!("{asked:?}");
    };
    assert_eq!(
        (from_ext.as_str(), to.as_str()),
        ("05060000000", "+905321234567")
    );

    let ended = |id: &str, to: &str| {
        format!(
            "event_type=hangup&direction=outbound&outbound_caller_id_number={ONE}\
             &destination_number={to}&call_uuid={id}&answered=true&duration=65\
             &hangup_cause=NORMAL_CLEARING"
        )
    };
    // The test's leg to the rep, then the call, which names the rep's phone too.
    r.told(&ended("test-1", "905060000000")).await;
    r.told(&ended("call-1", "905060000000")).await;
    r.consume().await;
    let call: Value = calls::get(&r.w.deps, &r.w.owner_ctx, id)
        .await
        .unwrap()
        .call;
    assert_eq!(call["state"], "ended");
    assert_eq!(call["duration_s"], 65);
    assert!(call["answered_at"].is_string(), "{call}");
    let s = r.w.uow.snapshot().inbox;
    assert_eq!(s.people.len(), 1, "the rep is no customer");
    let made: Vec<_> = s
        .events
        .iter()
        .filter(|e| matches!(e.kind, JourneyEventKind::CallMade { .. }))
        .collect();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].idempotency_key, "call:call-1");
}

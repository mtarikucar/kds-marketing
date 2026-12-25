//! A Netsipp PBX as the phone line: connected with its service number, key and one of its outside
//! lines, beside a Netsantral line whose events come to the same address.
mod support;

use std::sync::Arc;

use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::connectors::InboundEventDraft;
use jt_app::usecases::calls::line;
use jt_app::usecases::capabilities::CapabilityOut;
use jt_app::usecases::connector::{self, CredentialInput, SetCredentials};
use jt_app::usecases::readiness::CheckState;
use jt_app::usecases::webhook;
use jt_capability::{CapabilityId, StoredStatus};
use jt_connector::{ConnectorError, EventKind, NetgsmPurpose, ProbeResult, Provider};
use jt_testkit::fakes::{ScriptedConnector, ScriptedRegistry};
use serde_json::{Value, json};
use support::*;

const SERVICE: &str = "8500000009";
const KEY: &str = "K-made-up-2";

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
    async fn enter(
        &self,
        target: Result<CapabilityId, (&str, &str)>,
        credential: CredentialInput,
    ) -> Result<CapabilityOut, AppError> {
        let input = SetCredentials {
            capability_id: target.ok(),
            kind_key: target.err().map(|(kind, _)| kind.into()),
            name: target.err().map(|(_, name)| name.into()),
            external_id: None,
            credential,
        };
        connector::set_credentials(&self.w.deps, &self.w.owner_ctx, input).await
    }

    fn probes(&self, account: &str) {
        self.netgsm
            .push_probe(ProbeResult::success(5, json!({ "account_id": account })));
    }

    async fn told(&self, id: &str, raw: Value) -> Option<CapabilityId> {
        let draft = InboundEventDraft {
            external_id: format!("netgsm-call:{id}:inbound_call"),
            kind: EventKind::CallEvent,
            occurred_at: None,
            payload: json!({ "scenario": "inbound_call", "unique_id": id, "raw": raw }),
        };
        let events = NetgsmPurpose::Events;
        webhook::receive_netgsm(&self.w.deps, self.w.ws, events, vec![draft], b"{}")
            .await
            .unwrap();
        let held = self.w.uow.snapshot().inbound_events;
        held.last().unwrap().event.capability_id
    }
}

fn netsipp(service: &str, trunk: Option<&str>) -> CredentialInput {
    CredentialInput::NetsippPbx {
        service: service.into(),
        key: KEY.into(),
        trunk: trunk.map(Into::into),
    }
}

#[tokio::test]
async fn the_key_brings_the_accounts_lines_to_pick_from() {
    let r = rig().await;
    let new = || Err(("netsipp_pbx", "Hat"));
    let e = r.enter(new(), netsipp("85O", None)).await.unwrap_err();
    assert_eq!(e.details["field"], "credential.service");

    r.netgsm
        .push_numbers(Ok(vec!["Ana hat".into(), "Satış".into()]));
    let e = r.enter(new(), netsipp(SERVICE, None)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["field"], "credential.trunk");
    assert_eq!(e.details["numbers"], json!(["Ana hat", "Satış"]));

    r.netgsm
        .push_numbers(Err(ConnectorError::permission("Telefon Hattı Görüntüleme")));
    let e = r.enter(new(), netsipp(SERVICE, None)).await.unwrap_err();
    assert_eq!(e.details["error_kind"], "permission");

    r.netgsm.push_numbers(Ok(vec!["Ana hat".into()]));
    r.probes("8500000009/Ana hat");
    let made = r
        .enter(new(), netsipp("850 000 00 09", None))
        .await
        .unwrap()
        .capability;
    assert_eq!(made.status, StoredStatus::Verified);
    assert_eq!(made.external_id.as_deref(), Some("8500000009/Ana hat"));
    assert!(!serde_json::to_string(&made).unwrap().contains(KEY));

    let out = line::get(&r.w.deps, &r.w.owner_ctx).await.unwrap();
    assert_eq!(out.lines[0].number.as_deref(), Some("Ana hat"));
    let state = |key: &str| {
        let checks = &out.lines[0].checks;
        checks.iter().find(|c| c.key == key).map(|c| c.state)
    };
    assert_eq!(state("number"), Some(CheckState::Ok));
    assert_eq!(state("balance"), None);
}

#[tokio::test]
async fn an_event_goes_to_the_line_it_names_among_netgsms() {
    let r = rig().await;
    r.probes("8500000009/Ana hat");
    let sipp = r
        .enter(
            Err(("netsipp_pbx", "Yeni")),
            netsipp(SERVICE, Some("Ana hat")),
        )
        .await
        .unwrap()
        .capability
        .id;
    // The only line: every event is its own.
    assert_eq!(r.told("1", json!({})).await, Some(sipp));

    r.probes("8500000002");
    let old = CredentialInput::NetgsmPbx {
        username: "8500000002".into(),
        password: "p-made-up".into(),
        trunk: Some("8500000003".into()),
        pbxnum: None,
    };
    let santral = r
        .enter(Err(("netgsm_pbx", "Eski")), old)
        .await
        .unwrap()
        .capability
        .id;
    for (id, raw, line) in [
        ("2", json!({ "trunk": "Ana hat" }), Some(sipp)),
        ("3", json!({ "pbx_num": SERVICE }), Some(sipp)),
        (
            "4",
            json!({ "incoming_number": "08500000003" }),
            Some(santral),
        ),
        ("5", json!({ "trunk": "8500000003" }), Some(santral)),
        ("6", json!({ "incoming_number": "02120000000" }), None),
        ("7", json!({}), None),
    ] {
        assert_eq!(r.told(id, raw).await, line, "{id}");
    }
}

//! The adapter against an in-process mock of Verimor's API: every request it makes, and what it
//! makes of the answers. Nothing reaches the internet; every number and key is made up.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri};
use jt_app::ports::connectors::{Connector, Telephony};
use jt_connector::{ConnectorError, Credential, verimor_hook_token};
use jt_outbound::{Egress, FIXED_HOSTS};
use jt_tenancy::WorkspaceId;
use jt_testkit::fakes::FakeAppConfig;
use jt_verimor::{VerimorBases, VerimorConnector};
use serde_json::{Value, json};
use time::macros::datetime;
use url::Url;

const KEY: &str = "K12345678-made-up";
const LINE: &str = "908500000001";
const CALL: &str = "358c20bc-fd86-11e5-87a2-157d41a07454";
const WS: &str = "01a1a2ed-b8a0-7034-a57c-ade1cbfecfa4";

type Fields = BTreeMap<String, String>;

#[derive(Default)]
struct Script {
    answers: HashMap<String, VecDeque<(u16, String)>>,
    asked: Vec<(String, Fields)>,
}

struct Mock {
    script: Arc<Mutex<Script>>,
    verimor: VerimorConnector,
}

impl Mock {
    async fn start() -> Mock {
        let script = Arc::new(Mutex::new(Script::default()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let app = Router::new().fallback(handle).with_state(script.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let egress = Egress::new(FIXED_HOSTS).with_test_hosts([("verimor", &host)]);
        let bases = VerimorBases {
            api: Url::parse(&format!("http://{host}")).unwrap(),
        };
        let apps = Arc::new(FakeAppConfig::default());
        Mock {
            script,
            verimor: VerimorConnector::new(Arc::new(egress), bases, apps),
        }
    }

    /// Queues an answer to `line` (`GET /bridge`).
    fn on(&self, line: &str, status: u16, body: impl ToString) {
        let mut script = self.script.lock().unwrap();
        let queue = script.answers.entry(line.to_owned()).or_default();
        queue.push_back((status, body.to_string()));
    }

    /// The requests so far, forgotten.
    fn asked(&self) -> Vec<(String, Fields)> {
        std::mem::take(&mut self.script.lock().unwrap().asked)
    }
}

async fn handle(
    State(script): State<Arc<Mutex<Script>>>,
    method: Method,
    uri: Uri,
    body: String,
) -> (StatusCode, String) {
    let line = format!("{method} {}", uri.path());
    let sent = if method == Method::POST {
        body
    } else {
        uri.query().unwrap_or_default().to_owned()
    };
    let fields = url::form_urlencoded::parse(sent.as_bytes())
        .into_owned()
        .collect();
    let mut script = script.lock().unwrap();
    script.asked.push((line.clone(), fields));
    let (status, body) = script
        .answers
        .get_mut(&line)
        .and_then(VecDeque::pop_front)
        .unwrap_or((404, "unscripted".into()));
    (StatusCode::from_u16(status).unwrap(), body)
}

fn cred() -> Credential {
    Credential::VerimorPbx {
        key: KEY.into(),
        number: LINE.into(),
    }
}

fn fields(pairs: &[(&str, &str)]) -> Fields {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[tokio::test]
async fn the_probe_wants_the_lines_number_among_the_pbxs() {
    let m = Mock::start().await;
    m.on(
        "GET /caller_ids",
        200,
        json!(["902120000009", "0850 000 00 01"]),
    );
    m.on("GET /caller_ids", 200, json!(["902120000009"]));
    m.on("GET /caller_ids", 400, format!("Gecersiz anahtar: {KEY}"));
    let found = m.verimor.probe(&cred(), &Value::Null).await;
    assert!(found.ok);
    assert_eq!(found.facts["account_id"], LINE);
    let other = m.verimor.probe(&cred(), &Value::Null).await;
    assert!(matches!(
        other.error,
        Some(ConnectorError::Permanent { .. })
    ));
    let refused = m.verimor.probe(&cred(), &Value::Null).await.error.unwrap();
    assert!(matches!(refused, ConnectorError::Auth { .. }));
    assert!(!refused.to_string().contains(KEY));

    m.on("GET /caller_ids", 200, json!([LINE, "902120000009", LINE]));
    assert_eq!(
        m.verimor.numbers(&cred()).await.unwrap(),
        [LINE, "902120000009"]
    );
}

#[tokio::test]
async fn connecting_writes_the_events_address_unless_the_pbx_has_anothers() {
    let m = Mock::start().await;
    let public = json!({"workspace_id": WS});
    let ws: WorkspaceId = WS.parse().unwrap();
    let ending = format!("/hooks/verimor/{WS}/{}", verimor_hook_token(KEY, ws));
    let set =
        |url: Value| json!({"ringing":"on","answered":"on","hangup":"on","notification_url":url});

    m.on(
        "GET /crm_integrations",
        200,
        json!({"notification_url": null}),
    );
    m.on("POST /crm_integrations", 200, "Ok");
    let facts = m.verimor.on_connected(&cred(), &public).await.unwrap();
    assert_eq!(facts, json!({"events_address": "set"}));
    let asked = m.asked();
    let (line, sent) = &asked[1];
    assert_eq!(line, "POST /crm_integrations");
    let address = sent["notification_url"].clone();
    assert!(address.ends_with(&ending), "{address}");
    assert!(
        ["ringing", "answered", "hangup"]
            .iter()
            .all(|k| sent[*k] == "on")
    );

    // Already there: nothing is written.
    m.on("GET /crm_integrations", 200, set(json!(address)));
    m.verimor.on_connected(&cred(), &public).await.unwrap();
    assert_eq!(m.asked().len(), 1);

    // The address of the key before: ours to renew.
    let old = address.replace(&verimor_hook_token(KEY, ws), "old");
    m.on("GET /crm_integrations", 200, set(json!(old)));
    m.on("POST /crm_integrations", 200, "Ok");
    m.verimor.on_connected(&cred(), &public).await.unwrap();
    assert_eq!(m.asked().len(), 2);

    // Another system's: left as it is.
    m.on(
        "GET /crm_integrations",
        200,
        set(json!("https://crm.example/events")),
    );
    let facts = m.verimor.on_connected(&cred(), &public).await.unwrap();
    assert_eq!(facts, json!({"events_address": "taken"}));
    assert_eq!(m.asked().len(), 1);
}

#[tokio::test]
async fn a_phone_is_bridged_and_an_extension_rings_through_the_pbx() {
    let m = Mock::start().await;
    m.on("GET /bridge", 200, format!("{CALL}\n"));
    let public = json!({"recording_allowed": true});
    let receipt = m
        .verimor
        .click_to_call(&cred(), &public, "05320000001", "+905320000002")
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, CALL);
    assert_eq!(receipt.call_id.as_deref(), Some(CALL));
    let bridge = |recorded: &str| {
        fields(&[
            ("key", KEY),
            ("source", "905320000001"),
            ("destination", "905320000002"),
            ("caller_id", LINE),
            ("recording_enabled", recorded),
            ("timeout", "30"),
        ])
    };
    assert_eq!(m.asked(), [("GET /bridge".to_owned(), bridge("true"))]);

    // Recorded only where the policy says so.
    m.on("GET /bridge", 200, CALL);
    m.verimor
        .click_to_call(&cred(), &Value::Null, "05320000001", "05320000002")
        .await
        .unwrap();
    assert_eq!(m.asked()[0].1, bridge("false"));

    m.on("GET /originate", 200, CALL);
    m.verimor
        .click_to_call(&cred(), &public, "1001", "05320000002")
        .await
        .unwrap();
    let ring = fields(&[
        ("key", KEY),
        ("extension", "1001"),
        ("manual_answer", "true"),
        ("destination", "905320000002"),
        ("caller_id", LINE),
        ("timeout", "30"),
    ]);
    assert_eq!(m.asked(), [("GET /originate".to_owned(), ring)]);

    // Refused: said why, asked once.
    m.on("GET /bridge", 400, "NO_ANSWER");
    let refused = m
        .verimor
        .click_to_call(&cred(), &public, "05320000001", "05320000002")
        .await;
    let Err(e @ ConnectorError::Permanent { .. }) = refused else {
        panic!("{refused:?}");
    };
    assert!(e.to_string().contains("NO_ANSWER"));
    assert_eq!(m.asked().len(), 1);
}

#[tokio::test]
async fn a_live_call_is_ended_and_handed_over() {
    let m = Mock::start().await;
    m.on(&format!("GET /hangup/{CALL}"), 200, "+OK");
    m.on(&format!("GET /hangup/{CALL}"), 400, "No such channel!");
    m.on(&format!("GET /transfer/{CALL}"), 200, "+OK");
    m.verimor.hangup(&cred(), CALL).await.unwrap();
    assert!(m.verimor.hangup(&cred(), CALL).await.is_err());
    m.verimor.transfer(&cred(), CALL, "1002").await.unwrap();
    assert_eq!(m.asked()[2].1["user_number"], "1002");
    assert!(m.verimor.hangup(&cred(), "../cdrs").await.is_err());
    assert!(
        m.verimor
            .transfer(&cred(), CALL, "05320000001")
            .await
            .is_err()
    );
    assert!(m.asked().is_empty(), "nothing is asked for a bad id");
}

#[tokio::test]
async fn call_records_are_read_page_by_page() {
    let m = Mock::start().await;
    let row = |id: &str, direction: &str| {
        json!({
            "direction": direction, "call_uuid": id, "caller_id_number": "05320000001",
            "destination_number": LINE, "talk_duration": "00:00:35", "result": "Cevaplandı",
            "start_stamp": "2026-08-03 12:30:32 +0300", "end_stamp": "2026-08-03 12:31:32 +0300",
        })
    };
    let page = |n: u64, rows: Vec<Value>| json!({"cdrs": rows, "pagination": {"page": n, "total_pages": 2}});
    m.on(
        "GET /cdrs",
        200,
        page(1, vec![row("a", "Gelen"), row("b", "Santral içi")]),
    );
    m.on("GET /cdrs", 200, page(2, vec![row("c", "Giden")]));
    let from = datetime!(2026-08-03 08:00 UTC);
    let to = datetime!(2026-08-03 13:00 +3);
    let records = m.verimor.call_records(&cred(), from, to).await.unwrap();
    let ids: Vec<&str> = records.iter().map(|r| r.external_id.as_str()).collect();
    assert_eq!(ids, ["verimor-call:a:cdr", "verimor-call:c:cdr"]);
    let asked = m.asked();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].1["start_stamp_from"], "2026-08-03 08:00:00 UTC");
    assert_eq!(asked[0].1["start_stamp_to"], "2026-08-03 10:00:00 UTC");
    assert_eq!(asked[1].1["page"], "2");
}

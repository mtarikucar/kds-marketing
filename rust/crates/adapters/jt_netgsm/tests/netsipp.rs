//! Netsipp against the in-process mock: what a call sends, what each answer means, the lines a
//! person picks from, the probe and the call records. Every test is offline; the answers are
//! shaped as Netsipp's public documentation shows them.

mod support;

use std::time::Duration as StdDuration;

use jt_app::ports::connectors::{Connector, Telephony};
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use support::*;
use time::macros::datetime;

const SERVICE: &str = "8500000009";
const KEY: &str = "Netsipp-Anahtar-99";
const LINE: &str = "Ana hat";
const TRUNKS: &str = "/sipp/v1/trunks";
const RECORDS: &str = "/sipp/v1/reports/conversation-details";

fn cred() -> Credential {
    Credential::NetsippPbx {
        service: SERVICE.into(),
        key: KEY.into(),
        trunk: LINE.into(),
    }
}

fn crm(verb: &str) -> String {
    format!("/sipp/v1/crm/{SERVICE}/{verb}")
}

fn lines(names: &[&str]) -> Reply {
    let data: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(i, n)| json!({ "id": i, "name": n, "type": "netgsm" }))
        .collect();
    ok(json!({ "status": true, "data": data }))
}

fn started() -> Reply {
    ok(json!({ "status": "Success", "message": "ok", "unique_id": "sip1-1700000000.9" }))
}

#[tokio::test]
async fn a_call_rings_the_extension_or_the_reps_own_phone_first() {
    let r = rig().await;
    r.mock.on("POST", &crm("originate"), started());
    r.mock.on("POST", &crm("linkup"), started());
    // A recording policy changes nothing: here the flags would name an announcement.
    let policy = json!({ "kind_key": "netsipp_pbx", "recording_allowed": true });
    let receipt = r
        .netgsm
        .click_to_call(&cred(), &policy, "101", "+905000000021")
        .await
        .unwrap();
    assert_eq!(receipt.call_id.as_deref(), Some("1700000000.9"));
    let sent = r.mock.request("POST", &crm("originate"));
    assert_eq!(
        sent.header("authorization"),
        Some(format!("Bearer {KEY}").as_str())
    );
    assert_eq!(
        sent.json(),
        json!({
            "crm_id": receipt.provider_id, "trunk": LINE, "ring_timeout": 30,
            "wait_response": 1, "originate_order": "if",
            "customer_num": "05000000021", "internal_num": "101",
        })
    );

    r.netgsm
        .click_to_call(&cred(), &policy, "05000000022", "+905000000021")
        .await
        .unwrap();
    let sent = r.mock.request("POST", &crm("linkup")).json();
    assert_eq!(sent["caller"], "05000000022");
    assert_eq!(sent["called"], "05000000021");
    assert_eq!(sent["trunk"], LINE);
}

#[tokio::test]
async fn a_refused_call_says_why_and_never_the_key() {
    let error = |code: &str| json!({ "status": "Error", "code": code, "message": format!("{KEY} 05000000021 hata") });
    for (reply, kind, says) in [
        (status(401, json!({ "message": KEY })), "auth", "API key"),
        (status(403, json!({})), "permission", "CRM Erişimi"),
        (status(429, json!({})), "throttle", ""),
        (status(422, error("30")), "permanent", "code 30"),
        (ok(error("50")), "permanent", "İYS"),
        (ok(error("70")), "permanent", "code 70"),
        (
            status(500, error("90")),
            "permanent",
            "code 90: *** *** hata",
        ),
    ] {
        let r = rig().await;
        r.mock.on("POST", &crm("originate"), reply);
        let e = r
            .netgsm
            .click_to_call(&cred(), &json!({}), "101", "05000000021")
            .await
            .unwrap_err();
        assert_eq!(e.kind(), kind, "{e}");
        assert!(e.to_string().contains(says), "{e}");
        assert!(!format!("{e:?} {e}").contains(KEY));
        assert_eq!(r.mock.recorded().len(), 1, "a call is sent once");
    }
}

#[tokio::test]
async fn a_call_nobody_answered_for_stays_open() {
    let gateway = raw(504, "<html>timeout</html>");
    let slow = started().delayed(StdDuration::from_secs(5));
    for reply in [gateway, slow] {
        let r = rig().await;
        r.mock.on("POST", &crm("linkup"), reply);
        let adapter = r.netgsm.with_attempt_timeout(StdDuration::from_millis(200));
        let receipt = adapter
            .click_to_call(&cred(), &json!({}), "05000000022", "05000000021")
            .await
            .unwrap();
        assert_eq!(receipt.call_id, None);
        assert_eq!(receipt.provider_id.len(), 32);
        assert_eq!(r.mock.recorded().len(), 1);
    }
}

#[tokio::test]
async fn a_live_call_is_ended_and_handed_over_by_its_pbx_id() {
    let r = rig().await;
    r.mock
        .on("POST", &crm("hangup"), ok(json!({ "status": "Success" })));
    r.mock
        .on("POST", &crm("xfer"), ok(json!({ "status": "Success" })));
    r.netgsm.hangup(&cred(), "sip1-1700000000.9").await.unwrap();
    r.netgsm
        .transfer(&cred(), "1700000000.9", "102")
        .await
        .unwrap();
    assert_eq!(
        r.mock.request("POST", &crm("hangup")).json(),
        json!({ "unique_id": "1700000000.9" })
    );
    assert_eq!(
        r.mock.request("POST", &crm("xfer")).json(),
        json!({ "unique_id": "1700000000.9", "exten": "102" })
    );
    let crm_id = "0190b0b0b0b07000800000000000000a";
    assert!(r.netgsm.hangup(&cred(), crm_id).await.is_err());
}

#[tokio::test]
async fn the_probe_and_the_picker_read_the_accounts_lines() {
    let r = rig().await;
    r.mock.on("GET", TRUNKS, lines(&[LINE, "Satış", LINE]));
    // The picker names no line yet.
    let unpicked = Credential::NetsippPbx {
        service: SERVICE.into(),
        key: KEY.into(),
        trunk: String::new(),
    };
    assert_eq!(r.netgsm.numbers(&unpicked).await.unwrap(), [LINE, "Satış"]);
    let public = json!({ "kind_key": "netsipp_pbx" });
    let probe = r.netgsm.probe(&cred(), &public).await;
    assert!(probe.ok, "{probe:?}");
    assert_eq!(probe.facts["account_id"], "8500000009/Ana hat");
    let r = rig().await;
    r.mock.on("GET", TRUNKS, lines(&["Satış"]));
    assert!(!r.netgsm.probe(&cred(), &public).await.ok);
    let r = rig().await;
    r.mock.on("GET", TRUNKS, status(403, json!({})));
    let e = r.netgsm.numbers(&unpicked).await.unwrap_err();
    assert!(matches!(e, ConnectorError::Permission { .. }));
    assert!(e.to_string().contains("Telefon Hattı Görüntüleme"), "{e}");
}

#[tokio::test]
async fn call_records_of_the_window_come_as_the_pushed_ones_do() {
    let r = rig().await;
    let row = |id: &str, time: &str, status: &str| {
        json!({
            "date": "2026-12-25", "time": time, "caller": "05000000022", "called": "05000000021",
            "line": LINE, "status": status, "direction": 2, "linkedid": id,
            "duration": 65, "recording_url": "https://api.netsipp.com/v1/r/1",
        })
    };
    r.mock.on(
        "GET",
        RECORDS,
        ok(json!({ "status": true, "data": [
            row("1.1", "08:00:00", "answered"),
            row("1.2", "13:05:00", "answered"),
            row("1.3", "13:06:00", "congestion"),
        ] })),
    );
    let read = r
        .netgsm
        .call_records(
            &cred(),
            datetime!(2026-12-25 09:00 UTC),
            datetime!(2026-12-25 11:00 UTC),
        )
        .await
        .unwrap();
    let ids: Vec<&str> = read.iter().map(|d| d.external_id.as_str()).collect();
    assert_eq!(ids, ["netgsm-call:1.2:cdr", "netgsm-call:1.3:not_started"]);
    assert_eq!(read[0].payload["duration_sec"], 65);
    let asked = r.mock.request("GET", RECORDS);
    assert_eq!(asked.param("start_date"), Some("2026-12-25"));
    assert_eq!(asked.param("end_date"), Some("2026-12-25"));
}

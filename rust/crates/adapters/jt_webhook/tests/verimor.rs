//! A Verimor PBX's events through the gate, over the in-memory fakes: the empty delivery it tries
//! an address with, the address's token, and events stored once.

mod support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use jt_app::ports::UnitOfWork;
use jt_capability::StoredStatus;
use jt_connector::{Credential, Provider, verimor_hook_token};
use jt_tenancy::WorkspaceStatus;
use jt_webhook::{VERIMOR_BODY_LIMIT, counters};
use support::*;

const KEY: &str = "K-made-up-1";

fn post(ws: &str, token: &str, body: &[u8]) -> Request<Body> {
    Request::post(format!("/hooks/verimor/{ws}/{token}"))
        .body(Body::from(body.to_vec()))
        .unwrap()
}

/// A workspace with a Verimor line, whose key is sealed.
async fn world() -> World {
    let w = World::new().await;
    let line = w.connected(w.ws, "verimor_pbx", "908500000001").await;
    let sealed = w
        .deps
        .seal
        .seal(
            w.ws,
            &serde_json::to_vec(&Credential::VerimorPbx {
                key: KEY.into(),
                number: "908500000001".into(),
            })
            .unwrap(),
        )
        .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities()
        .set_sealed(line, Some(sealed), jt_testkit::fakes::FIXED_NOW)
        .await
        .unwrap();
    r.commit().await.unwrap();
    w
}

const RINGING: &[u8] = b"event_type=ringing&direction=inbound&caller_id_number=05320000001\
    &destination_number=1001&call_uuid=u-1&start_stamp=2026-01-01 00:00:00";

#[tokio::test]
async fn an_event_is_stored_once_and_an_empty_one_answers_before_the_line_exists() {
    let w = world().await;
    let ws = w.ws.to_string();
    let token = verimor_hook_token(KEY, w.ws);
    for empty in [&b""[..], b"{}"] {
        // The connection that writes the address is not committed yet: no line to look up.
        for at in [
            (ws.as_str(), token.as_str()),
            (ws.as_str(), "0"),
            ("x", "y"),
        ] {
            let (status, text) = answer(&w.app(), post(at.0, at.1, empty)).await;
            assert_eq!((status, text.as_str()), (StatusCode::OK, ""));
        }
    }
    assert!(w.stored().is_empty());

    for _ in 0..2 {
        let (status, _) = answer(&w.app(), post(&ws, &token, RINGING)).await;
        assert_eq!(status, StatusCode::OK);
    }
    let events = w.events_of(w.ws);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].provider, Provider::Verimor);
    assert_eq!(events[0].external_id, "verimor-call:u-1:inbound_call");
    assert!(events[0].capability_id.is_some());

    let before = counters().dropped_verimor;
    let internal = b"event_type=ringing&direction=internal&call_uuid=u-2";
    let (status, _) = answer(&w.app(), post(&ws, &token, internal)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(counters().dropped_verimor, before + 1);
    assert_eq!(w.stored().len(), 1);

    let (status, _) = answer(
        &w.app(),
        post(&ws, &token, &vec![b'x'; VERIMOR_BODY_LIMIT + 1]),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_wrong_address_is_404_and_stores_nothing() {
    let w = world().await;
    let ws = w.ws.to_string();
    let token = verimor_hook_token(KEY, w.ws);
    let beta = w.other_workspace().await;
    for (ws, token) in [
        (ws.clone(), verimor_hook_token("other", w.ws)),
        (ws.clone(), "0".repeat(64)),
        (beta.to_string(), token.clone()),
        (beta.to_string(), verimor_hook_token(KEY, beta)),
        ("nope".into(), token.clone()),
    ] {
        let (status, text) = answer(&w.app(), post(&ws, &token, RINGING)).await;
        assert_eq!((status, text.as_str()), (StatusCode::NOT_FOUND, ""));
    }
    w.set_status(w.ws, WorkspaceStatus::Suspended).await;
    let (status, _) = answer(&w.app(), post(&ws, &token, RINGING)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(w.stored().is_empty());
}

#[tokio::test]
async fn a_retired_line_hears_nothing() {
    let w = World::new().await;
    w.capability(
        w.ws,
        "verimor_pbx",
        "908500000001",
        StoredStatus::Retired,
        true,
    )
    .await;
    let token = verimor_hook_token(KEY, w.ws);
    let (status, _) = answer(&w.app(), post(&w.ws.to_string(), &token, RINGING)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

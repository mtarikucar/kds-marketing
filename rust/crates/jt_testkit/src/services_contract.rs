//! The contract of the services' calls (`jt_app::ports::services`), exercised by both adapters:
//! the in-memory fake (`tests/services_fakes.rs`) and PostgreSQL (`jt_pg/tests/services_repos.rs`).

use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::services::{AskedCount, CallQuery, CallState, ServiceCallRow};
use jt_ledger::Actor;
use serde_json::json;
use time::Duration;
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

fn call(asker: &str, key: &str, minute: i64) -> ServiceCallRow {
    let at = FIXED_NOW + Duration::minutes(minute);
    ServiceCallRow {
        id: Uuid::now_v7(),
        service: "price".into(),
        asker: asker.into(),
        provider: Some("fiyat".into()),
        worker: None,
        request: json!({"what": "mug"}),
        request_key: key.into(),
        state: CallState::Asked,
        progress: 0,
        note: String::new(),
        response: None,
        asked_by: Actor::System {
            component: "services_contract".into(),
        },
        asked_at: at,
        updated_at: at,
        expires_at: at + Duration::hours(1),
    }
}

/// A call is asked once per key, kept as it moves on, and listed by who asks, who answers and
/// whether it is open; what nobody took goes to the next provider.
pub async fn a_call_is_kept_from_ask_to_answer(uow: Arc<dyn UnitOfWork>) {
    let ws = Fixture::new(uow.clone()).await.ws;
    let mut r = uow.tenant(ws).await.unwrap();
    let (first, second) = (call("shop", "a", 0), call("inbox", "a", 1));
    r.services().insert_call(&first).await.unwrap();
    r.services().insert_call(&second).await.unwrap();
    assert_eq!(
        r.services().find_asked("shop", "a").await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(r.services().find_asked("shop", "b").await.unwrap(), None);

    let taken = ServiceCallRow {
        worker: Some("agent-1".into()),
        state: CallState::Accepted,
        progress: 40,
        note: "half way".into(),
        updated_at: FIXED_NOW + Duration::minutes(2),
        expires_at: FIXED_NOW + Duration::hours(3),
        ..first.clone()
    };
    r.services()
        .save_call(&ServiceCallRow {
            request: json!({"changed": true}),
            ..taken.clone()
        })
        .await
        .unwrap();
    // What was asked stays as it was.
    assert_eq!(
        r.services().lock_call(first.id).await.unwrap(),
        Some(taken.clone())
    );

    r.services()
        .hand_over("price", Some("other"))
        .await
        .unwrap();
    let list = |q: CallQuery| CallQuery { limit: 10, ..q };
    let moved = r
        .services()
        .list_calls(&list(CallQuery {
            provider: Some("other".into()),
            ..CallQuery::default()
        }))
        .await
        .unwrap();
    assert_eq!(moved.iter().map(|c| c.id).collect::<Vec<_>>(), [second.id]);
    r.services()
        .save_call(&ServiceCallRow {
            state: CallState::Done,
            progress: 100,
            response: Some(json!({"amount": 5})),
            ..taken
        })
        .await
        .unwrap();
    let open = r
        .services()
        .list_calls(&list(CallQuery {
            service: Some("price".into()),
            open_at: Some(FIXED_NOW),
            ..CallQuery::default()
        }))
        .await
        .unwrap();
    assert_eq!(open.iter().map(|c| c.id).collect::<Vec<_>>(), [second.id]);
    // One past its time is over, though nobody said so.
    let late = r
        .services()
        .list_calls(&list(CallQuery {
            open_at: Some(second.expires_at),
            ..CallQuery::default()
        }))
        .await
        .unwrap();
    assert!(late.is_empty());
    let mine = r
        .services()
        .list_calls(&list(CallQuery {
            askers: Some(vec!["shop".into(), "nobody".into()]),
            worker: Some("agent-1".into()),
            ..CallQuery::default()
        }))
        .await
        .unwrap();
    assert_eq!(mine[0].response, Some(json!({"amount": 5})));
    assert_eq!(
        r.services()
            .asked_counts(FIXED_NOW + Duration::minutes(1))
            .await
            .unwrap(),
        [AskedCount {
            service: "price".into(),
            asker: "inbox".into(),
            count: 1
        }]
    );
    r.commit().await.unwrap();

    let mut r = uow.tenant(ws).await.unwrap();
    let twice = r.services().insert_call(&call("shop", "a", 5)).await;
    assert_eq!(twice.unwrap_err().code, ErrorCode::Conflict);
    drop(r);
    // Another business sees none of them.
    let other = Fixture::new(uow.clone()).await.ws;
    let mut r = uow.tenant(other).await.unwrap();
    assert_eq!(r.services().find_call(first.id).await.unwrap(), None);
}

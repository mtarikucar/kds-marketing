//! The record flow's repository contract (`jt_app::ports::flow`), exercised by both adapters:
//! the in-memory fake (`tests/flow_fakes.rs`) and PostgreSQL (`jt_pg/tests/flow_repos.rs`).

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::flow::{FlowReceiptRow, FlowRecordRow, FromProducers, ReceiptOutcome};
use jt_ledger::Actor;
use serde_json::json;
use time::Duration;
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

const CONSUMER: &str = "teslim";

fn actor() -> Actor {
    Actor::System {
        component: "flow_contract".into(),
    }
}

/// A record of `kind` that `producer` put down `minute` minutes after `FIXED_NOW`.
fn record(kind: &str, producer: &str, minute: i64) -> FlowRecordRow {
    let id = Uuid::now_v7();
    FlowRecordRow {
        id,
        kind: kind.into(),
        producer: producer.into(),
        title: format!("{producer} {minute}"),
        summary: String::new(),
        link: None,
        data: json!({}),
        inputs: vec![],
        request_key: id.to_string(),
        created_by: actor(),
        created_at: FIXED_NOW + Duration::minutes(minute),
    }
}

fn mark(record_id: Uuid, outcome: ReceiptOutcome, note: &str) -> FlowReceiptRow {
    FlowReceiptRow {
        record_id,
        consumer: CONSUMER.into(),
        outcome,
        note: note.into(),
        acked_by: actor(),
        acked_at: FIXED_NOW + Duration::minutes(5),
    }
}

/// `mark_waiting` marks what waited until then and nothing else: not a later record, another
/// kind, the consumer's own record, one it marked itself, or another workspace's.
pub async fn what_waited_is_marked_at_once(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let old = record("sale", "sales", 0);
    let on_time = record("sale", "sales", 5);
    let later = record("sale", "sales", 6);
    let other_kind = record("idea", "ideas", 0);
    let own = record("sale", CONSUMER, 0);
    let used = record("sale", "sales", 1);
    let elsewhere = record("sale", "sales", 0);

    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for row in [&old, &on_time, &later, &other_kind, &own, &used] {
        t.flow().insert_record(row).await.unwrap();
    }
    t.flow()
        .insert_receipt(&mark(used.id, ReceiptOutcome::Used, "kendi işledi"))
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.other).await.unwrap();
    t.flow().insert_record(&elsewhere).await.unwrap();
    t.commit().await.unwrap();

    let kinds = ["sale".to_owned()];
    let skipped = mark(Uuid::nil(), ReceiptOutcome::Skipped, "önceden vardı");
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for _again in 0..2 {
        t.flow()
            .mark_waiting(&kinds, FIXED_NOW + Duration::minutes(5), &skipped)
            .await
            .unwrap();
    }
    t.commit().await.unwrap();

    let both = ["sale".to_owned(), "idea".to_owned()];
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let waiting = t.flow().inbox(CONSUMER, &both, FromProducers::Any, 10);
    let waiting: Vec<Uuid> = waiting.await.unwrap().iter().map(|r| r.id).collect();
    assert_eq!(waiting, [other_kind.id, later.id]);
    for row in [&old, &on_time] {
        assert_eq!(
            t.flow().receipts(row.id).await.unwrap(),
            [FlowReceiptRow {
                record_id: row.id,
                ..skipped.clone()
            }]
        );
    }
    let kept = t.flow().receipts(used.id).await.unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].outcome, ReceiptOutcome::Used);
    assert!(t.flow().receipts(own.id).await.unwrap().is_empty());
    drop(t);

    let mut t = f.uow.tenant(f.other).await.unwrap();
    let waiting = t.flow().inbox(CONSUMER, &kinds, FromProducers::Any, 10);
    assert_eq!(waiting.await.unwrap().len(), 1);
}

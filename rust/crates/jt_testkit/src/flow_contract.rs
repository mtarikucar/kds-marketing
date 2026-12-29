//! The record flow's repository contract (`jt_app::ports::flow`), exercised by both adapters:
//! the in-memory fake (`tests/flow_fakes.rs`) and PostgreSQL (`jt_pg/tests/flow_repos.rs`).

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::flow::{Feed, FlowReceiptRow, FlowRecordRow, Listening, ReceiptOutcome};
use jt_ledger::Actor;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

/// Each topic brings what others wrote to it, except the writers left out, from its
/// own moment on, the oldest first; what is given to another module stays there.
pub async fn an_inbox_is_what_its_topics_bring(uow: Arc<dyn UnitOfWork>) {
    let ws = Fixture::new(uow.clone()).await.ws;
    let at = time::macros::datetime!(2026-12-01 09:00 UTC);
    let mut r = uow.tenant(ws).await.unwrap();
    let rows = [
        (1, "raw_lead", "fair", 3),
        (2, "raw_lead", "fair", 1),
        (3, "raw_lead", "ads", 2),
        (4, "raw_lead", "prospects", 2),
        (5, "raw_lead", "given-prospects", 4),
        (6, "raw_lead", "given-inbox", 4),
        (7, "visitor", "fair", 1),
        (8, "visitor", "fair", 5),
        (9, "sale", "fair", 5),
    ];
    for (id, kind, producer, hour) in rows {
        r.flow()
            .insert_record(&FlowRecordRow {
                id: Uuid::from_u128(id),
                kind: kind.into(),
                producer: producer.into(),
                title: id.to_string(),
                summary: String::new(),
                link: None,
                data: json!({}),
                inputs: vec![],
                request_key: id.to_string(),
                created_by: Actor::System {
                    component: "test".into(),
                },
                created_at: at + Duration::hours(hour),
            })
            .await
            .unwrap();
    }
    let feed = |kind: &str, not_from: &[&str], since: Option<OffsetDateTime>| Feed {
        kind: kind.into(),
        not_from: not_from.iter().map(|p| (*p).to_owned()).collect(),
        since,
    };
    let feeds = [
        feed("raw_lead", &["ads"], None),
        feed("visitor", &[], Some(at + Duration::hours(2))),
    ];
    let to = || Listening {
        consumer: "prospects",
        given: "given-prospects",
        feeds: &feeds,
    };
    let got = r.flow().inbox(to(), 10).await.unwrap();
    let titles: Vec<_> = got.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["2", "1", "5", "8"]);
    let first = r.flow().inbox(to(), 1).await.unwrap();
    assert_eq!(first[0].title, "2");
    let counts: Vec<_> = r
        .flow()
        .waiting_counts(to())
        .await
        .unwrap()
        .into_iter()
        .map(|c| (c.producer, c.kind, c.count))
        .collect();
    assert_eq!(
        counts,
        [
            ("fair".to_owned(), "raw_lead".to_owned(), 2),
            ("fair".to_owned(), "visitor".to_owned(), 1),
            ("given-prospects".to_owned(), "raw_lead".to_owned(), 1),
        ]
    );
}

const CONSUMER: &str = "teslim";

/// What `CONSUMER` hears when it hears everyone on these feeds.
fn heard(feeds: &[Feed]) -> Listening<'_> {
    Listening {
        consumer: CONSUMER,
        given: "given-teslim",
        feeds,
    }
}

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

    let sales = Feed::everyone(&["sale".to_owned()]);
    let skipped = mark(Uuid::nil(), ReceiptOutcome::Skipped, "önceden vardı");
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for _again in 0..2 {
        t.flow()
            .mark_waiting(heard(&sales), FIXED_NOW + Duration::minutes(5), &skipped)
            .await
            .unwrap();
    }
    t.commit().await.unwrap();

    let both = Feed::everyone(&["sale".to_owned(), "idea".to_owned()]);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let waiting = t.flow().inbox(heard(&both), 10);
    let waiting: Vec<Uuid> = waiting.await.unwrap().iter().map(|r| r.id).collect();
    assert_eq!(waiting, [other_kind.id, later.id]);
    let notes = t.flow().used_notes(heard(&sales)).await.unwrap();
    assert_eq!(
        notes,
        ["kendi işledi"],
        "what it left out is not among them"
    );
    let mut unheard = sales.clone();
    unheard[0].not_from = vec!["sales".into()];
    let notes = t.flow().used_notes(heard(&unheard)).await.unwrap();
    assert!(notes.is_empty());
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
    let waiting = t.flow().inbox(heard(&sales), 10);
    assert_eq!(waiting.await.unwrap().len(), 1);
}

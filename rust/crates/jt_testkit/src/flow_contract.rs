//! The record flow's repository contract (`jt_app::ports::flow`), exercised by both adapters:
//! the in-memory fake (`tests/flow_fakes.rs`) and PostgreSQL (`jt_pg/tests/flow_repos.rs`).

use std::sync::Arc;

use jt_app::ports::flow::{Feed, FlowReceiptRow, FlowRecordRow, Listening, Passed, ReceiptOutcome};
use jt_app::ports::{TenantRepos, UnitOfWork};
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
    // Asked at once, each consumer has its own answer: another's topics, nothing without one.
    let ads = Listening {
        consumer: "ads",
        given: "given-ads",
        feeds: &feeds[..1],
    };
    let deaf = Listening {
        consumer: "inbox",
        given: "given-inbox",
        feeds: &[],
    };
    let alone = [
        r.flow().waiting_counts(ads.clone()).await.unwrap(),
        Vec::new(),
        r.flow().waiting_counts(to()).await.unwrap(),
    ];
    assert_ne!(alone[0], alone[2]);
    let each = r
        .flow()
        .waiting_counts_each(&[ads, deaf, to()])
        .await
        .unwrap();
    assert_eq!(each, alone);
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
    // One writer's records of a topic in a span: its start counts, its end does not.
    let span = (old.created_at, later.created_at);
    let ids = async |t: &mut dyn TenantRepos, span, oldest, limit| -> Vec<Uuid> {
        let rows = t
            .flow()
            .written(&old.producer, &old.kind, span, oldest, limit);
        rows.await.unwrap().iter().map(|r| r.id).collect()
    };
    let within = ids(t.as_mut(), span, true, 10).await;
    assert_eq!(within.first(), Some(&old.id));
    assert!(!within.contains(&later.id) && !within.contains(&other_kind.id));
    let mut newest = ids(t.as_mut(), span, false, 10).await;
    assert_eq!(newest.len(), within.len());
    assert_eq!(newest.pop(), Some(old.id));
    assert_eq!(ids(t.as_mut(), span, true, 1).await, [old.id]);

    let used_now = t.flow().used(heard(&sales)).await.unwrap();
    assert_eq!(used_now.len(), 1, "what it left out is not among them");
    assert_eq!(used_now[0].0, used);
    assert_eq!(used_now[0].1.note, "kendi işledi");
    let mut unheard = sales.clone();
    unheard[0].not_from = vec!["sales".into()];
    let used_now = t.flow().used(heard(&unheard)).await.unwrap();
    assert!(used_now.is_empty());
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

/// A record is found by what its data names, by what was made from it, and as the last of its
/// chain.
pub async fn a_way_is_read_from_what_records_are_made_from(uow: Arc<dyn UnitOfWork>) {
    let ws = Fixture::new(uow.clone()).await.ws;
    let at = time::macros::datetime!(2026-12-01 09:00 UTC);
    let id = Uuid::from_u128;
    let mut r = uow.tenant(ws).await.unwrap();
    // id, kind, producer, hour, the area its data names, what it was made from.
    let rows = [
        (1, "idea", "ideas", 1, "a", vec![]),
        (2, "idea", "ideas", 2, "a", vec![]),
        (3, "content_package", "content", 3, "a", vec![id(2)]),
        (4, "post", "social", 4, "a", vec![id(3), id(1)]),
        (5, "post", "social", 5, "b", vec![id(3)]),
        (6, "idea", "ideas", 6, "c", vec![]),
    ];
    for (n, kind, producer, hour, area, inputs) in rows {
        r.flow()
            .insert_record(&FlowRecordRow {
                id: id(n),
                kind: kind.into(),
                producer: producer.into(),
                title: n.to_string(),
                summary: String::new(),
                link: None,
                data: json!({"area_id": area}),
                inputs,
                request_key: n.to_string(),
                created_by: Actor::System {
                    component: "test".into(),
                },
                created_at: at + Duration::hours(hour),
            })
            .await
            .unwrap();
    }
    let f = r.flow();
    let found = f.find_about("idea", "area_id", "a").await.unwrap();
    assert_eq!(found.unwrap().id, id(2), "the latest one");
    for (kind, field, value) in [("idea", "area_id", "b"), ("idea", "slot_id", "a")] {
        assert_eq!(f.find_about(kind, field, value).await.unwrap(), None);
    }
    let mut some = f.find_records(&[id(4), id(1), id(99)]).await.unwrap();
    some.sort_by_key(|r| r.id);
    assert_eq!(
        some.iter().map(|r| r.id).collect::<Vec<_>>(),
        [id(1), id(4)]
    );
    let made = f.made_since(at + Duration::hours(4), 10).await.unwrap();
    assert_eq!(made.iter().map(|m| m.0).collect::<Vec<_>>(), [id(4), id(5)]);
    assert_eq!(made[1].1, [id(3)]);
    let made = f.made_since(at, 1).await.unwrap();
    assert_eq!(made, [(id(3), vec![id(2)])], "the oldest first");
    let all = ["ideas", "content", "social"].map(str::to_owned);
    let ids = |rows: Vec<FlowRecordRow>| rows.iter().map(|r| r.id).collect::<Vec<_>>();
    let last = f.tips(&all, at, 10).await.unwrap();
    assert_eq!(ids(last), [id(6), id(5), id(4)]);
    let last = f.tips(&all, at, 1).await.unwrap();
    assert_eq!(ids(last), [id(6)]);
    let last = f.tips(&all[..2], at, 10).await.unwrap();
    assert_eq!(ids(last), [id(6)], "what went on elsewhere is not theirs");
    let mark = |n, consumer: &str, outcome| FlowReceiptRow {
        record_id: id(n),
        consumer: consumer.into(),
        outcome,
        note: String::new(),
        acked_by: Actor::System {
            component: "test".into(),
        },
        acked_at: at + Duration::hours(7),
    };
    let marks = [
        mark(5, "ads", ReceiptOutcome::Used),
        mark(4, "ads", ReceiptOutcome::Skipped),
        mark(3, "social", ReceiptOutcome::Used),
    ];
    for m in &marks {
        f.insert_receipt(m).await.unwrap();
    }
    let last = f.tips(&["ads".to_owned()], at, 10).await.unwrap();
    assert_eq!(
        ids(last),
        [id(5)],
        "who used it has it, who left it aside has not"
    );
    let on = f.receipts_on(&[id(4), id(5)]).await.unwrap();
    assert_eq!(on, marks[..2]);
    let late = at + Duration::hours(6);
    assert_eq!(ids(f.tips(&all, late, 10).await.unwrap()), [id(6)]);
}

/// What was written and marked lately is read whoever by, or of some ends and of what they hear,
/// on every topic or on one, the newest first.
pub async fn what_passed_is_read_the_newest_first(uow: Arc<dyn UnitOfWork>) {
    let ws = Fixture::new(uow.clone()).await.ws;
    let at = time::macros::datetime!(2026-12-01 09:00 UTC);
    let id = Uuid::from_u128;
    let by = || Actor::System {
        component: "test".into(),
    };
    let mut r = uow.tenant(ws).await.unwrap();
    let f = r.flow();
    for (n, kind, producer) in [
        (1, "idea", "ideas"),
        (2, "post", "social"),
        (3, "idea", "ideas"),
        (4, "idea", "given-content"),
    ] {
        f.insert_record(&FlowRecordRow {
            id: id(n),
            kind: kind.into(),
            producer: producer.into(),
            title: n.to_string(),
            summary: String::new(),
            link: None,
            data: json!({}),
            inputs: vec![],
            request_key: n.to_string(),
            created_by: by(),
            created_at: at + Duration::hours(i64::try_from(n).unwrap()),
        })
        .await
        .unwrap();
    }
    for (n, consumer, hour) in [(1, "content", 5), (2, "results", 6), (3, "content", 7)] {
        f.insert_receipt(&FlowReceiptRow {
            record_id: id(n),
            consumer: consumer.into(),
            outcome: ReceiptOutcome::Used,
            note: String::new(),
            acked_by: by(),
            acked_at: at + Duration::hours(hour),
        })
        .await
        .unwrap();
    }
    let all = Passed {
        since: at,
        topic: None,
        ends: None,
        heard: &[],
    };
    let late = Passed {
        since: at + Duration::hours(3),
        ..all
    };
    let posts = Passed {
        topic: Some("post"),
        ..all
    };
    let (ideas, content, idea) = (
        ["ideas".to_owned()],
        ["content".to_owned()],
        ["idea".to_owned()],
    );
    let of_ideas = Passed {
        ends: Some(&ideas),
        ..all
    };
    let of_content = Passed {
        ends: Some(&content),
        heard: &idea,
        ..all
    };
    for (what, limit, written, marked) in [
        (all, 10, vec![4, 3, 2, 1], vec![3, 2, 1]),
        (all, 2, vec![4, 3], vec![3, 2]),
        (late, 10, vec![4, 3], vec![3, 2, 1]),
        (posts, 10, vec![2], vec![2]),
        // Theirs, and what became of it.
        (of_ideas, 10, vec![3, 1], vec![3, 1]),
        // What it hears, and what it took; never what was given to somebody.
        (of_content, 10, vec![3, 1], vec![3, 1]),
    ] {
        let rows = f.last_written(what, limit).await.unwrap();
        let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
        assert_eq!(
            ids,
            written.into_iter().map(id).collect::<Vec<_>>(),
            "{what:?}"
        );
        let rows = f.last_marked(what, limit).await.unwrap();
        assert!(rows.iter().all(|(r, c)| r.id == c.record_id));
        let ids: Vec<Uuid> = rows.iter().map(|(r, _)| r.id).collect();
        assert_eq!(
            ids,
            marked.into_iter().map(id).collect::<Vec<_>>(),
            "{what:?}"
        );
    }
    let counts = f.produced_counts(at).await.unwrap();
    let of = counts.iter().find(|c| c.producer == "ideas").unwrap();
    assert_eq!((of.count, of.last_at), (2, at + Duration::hours(3)));
}

//! What a module's inbox holds (`jt_app::ports::flow::FlowRepo::inbox`, `waiting_counts`): the
//! same over the fake and over PostgreSQL.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::flow::{Feed, FlowRecordRow, Listening};
use jt_ledger::Actor;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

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

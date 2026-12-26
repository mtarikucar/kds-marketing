//! The public side's repository contract (`jt_app::ports::community`), run against the in-memory
//! fake and PostgreSQL: records, the waits read from messages, the regulars and the erasure.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::community::{CommunityRecord, RecordData, RecordKind};
use jt_app::ports::compliance::ErasureLog;
use jt_inbox::{Author, Direction, MessageId, MsgStatus};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

fn record(kind: RecordKind, key: Option<&str>, at: OffsetDateTime) -> CommunityRecord {
    CommunityRecord {
        id: Uuid::now_v7(),
        kind,
        key: key.map(str::to_owned),
        person_id: None,
        conversation_id: None,
        data: RecordData {
            title: "Late parcel".into(),
            topic: Some("delivery".into()),
            level: Some(1),
            ..RecordData::default()
        },
        opened_at: at,
        due_at: Some(at + Duration::hours(1)),
        closed_at: None,
        updated_at: at,
    }
}

/// A record comes back as it went in, one per key; an open one stays listed, a closed one leaves
/// with time; nothing is seen from another workspace.
pub async fn records_round_trip(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let old = FIXED_NOW - Duration::days(40);
    let since = FIXED_NOW - Duration::days(7);
    let mut case = record(RecordKind::Case, Some("item:1"), old);
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert!(r.community().insert(&case).await.unwrap());
    let again = record(RecordKind::Case, Some("item:1"), FIXED_NOW);
    assert!(!r.community().insert(&again).await.unwrap());
    // The same key under another kind, and records with no key, are their own.
    for free in [
        record(RecordKind::Hand, Some("item:1"), FIXED_NOW),
        record(RecordKind::Hand, None, FIXED_NOW),
        record(RecordKind::Hand, None, FIXED_NOW),
    ] {
        assert!(r.community().insert(&free).await.unwrap());
    }
    r.commit().await.unwrap();

    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        r.community().lock(case.id).await.unwrap(),
        Some(case.clone())
    );
    assert_eq!(
        r.community()
            .by_key(RecordKind::Case, "item:1")
            .await
            .unwrap(),
        Some(case.clone())
    );
    let open = r
        .community()
        .list(RecordKind::Case, since, 10)
        .await
        .unwrap();
    assert_eq!(open, vec![case.clone()], "open however old");
    case.closed_at = Some(old + Duration::days(1));
    case.data.outcome = Some("sent again".into());
    r.community().update(&case).await.unwrap();
    let left = r
        .community()
        .list(RecordKind::Case, since, 10)
        .await
        .unwrap();
    assert!(left.is_empty(), "closed long ago");
    let hands = r
        .community()
        .list(RecordKind::Hand, since, 2)
        .await
        .unwrap();
    assert_eq!(hands.len(), 2, "no more than asked for");
    r.commit().await.unwrap();

    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.community().lock(case.id).await.unwrap(), None);
    assert!(other.community().update(&case).await.is_err());
    assert!(
        other
            .community()
            .insert(&record(RecordKind::Case, Some("item:1"), FIXED_NOW))
            .await
            .unwrap(),
        "a key is the workspace's own"
    );
}

/// A wait runs from the first message after our last word to our next one; who wrote on several
/// days is a regular; an erased person leaves neither a record nor a name.
pub async fn waits_regulars_and_erasure(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let p = f.insert_person("Ada").await;
    let c = f.capability().await;
    let mut conversation = f.conversation(p.id, c);
    conversation.kind_key = "instagram_dm".into();
    let since = FIXED_NOW - Duration::days(7);
    let mut r = uow.tenant(f.ws).await.unwrap();
    r.conversations()
        .upsert_on_inbound(conversation.clone())
        .await
        .unwrap();
    // Asked, asked again, answered; then asked the next day and left waiting.
    let day = 24 * 60;
    for (n, (minutes, ours)) in [(0, false), (5, false), (30, true), (day, false)]
        .into_iter()
        .enumerate()
    {
        let mut m = f.message(conversation.id);
        m.id = MessageId::new_v7();
        m.external_id = Some(format!("m{n}"));
        m.at = FIXED_NOW + Duration::minutes(minutes);
        if ours {
            m.direction = Direction::Outbound;
            m.author = Author::Human(f.user);
            m.status = MsgStatus::Sent;
        }
        r.messages().insert_if_new(m).await.unwrap();
    }
    let mut case = record(RecordKind::Case, Some("conversation:1"), FIXED_NOW);
    case.person_id = Some(p.id);
    case.conversation_id = Some(conversation.id);
    assert!(r.community().insert(&case).await.unwrap());
    r.commit().await.unwrap();

    let mut r = uow.tenant(f.ws).await.unwrap();
    let waits = r.community().waits(since).await.unwrap();
    assert_eq!(
        waits
            .iter()
            .map(|w| (w.asked_at, w.answered_at))
            .collect::<Vec<_>>(),
        vec![
            (FIXED_NOW, Some(FIXED_NOW + Duration::minutes(30))),
            (FIXED_NOW + Duration::days(1), None),
        ]
    );
    let regulars = r.community().regulars(since, 5).await.unwrap();
    assert_eq!(regulars.len(), 1);
    assert_eq!((regulars[0].days, regulars[0].messages), (2, 3));
    assert_eq!(regulars[0].name, "Ada");

    r.erasure()
        .record(ErasureLog {
            workspace_id: f.ws,
            person_id: p.id,
            requested_via: "test".into(),
            at: FIXED_NOW,
        })
        .await
        .unwrap();
    r.erasure().scrub(p.id).await.unwrap();
    assert_eq!(r.community().lock(case.id).await.unwrap(), None);
    assert!(r.community().regulars(since, 5).await.unwrap().is_empty());
    r.commit().await.unwrap();
}

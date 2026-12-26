//! The board's repository contract (`jt_app::ports::board`), run against the in-memory fake and
//! PostgreSQL.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::board::{BoardKind, BoardRecord, BoardState};
use jt_ledger::Actor;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

fn record(kind: BoardKind, key: Option<&str>, at: OffsetDateTime) -> BoardRecord {
    BoardRecord {
        id: Uuid::now_v7(),
        kind,
        key: key.map(str::to_owned),
        state: BoardState::Waiting,
        title: "Atölye Ada".into(),
        data: json!({ "accounts": ["https://example.com/ada"] })
            .as_object()
            .cloned()
            .unwrap_or_default(),
        reason: None,
        written_by: Actor::System {
            component: "test".into(),
        },
        created_at: at,
        updated_at: at,
    }
}

/// A record comes back as it went in, one per key of its kind; a closed one is listed only when
/// asked for; nothing is seen from another workspace.
pub async fn records_round_trip(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut rival = record(BoardKind::Rival, Some("ada"), FIXED_NOW - Duration::days(2));
    let trend = record(BoardKind::Trend, Some("ada"), FIXED_NOW);
    let free = record(BoardKind::Trend, None, FIXED_NOW - Duration::days(1));
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert!(r.board().insert(&rival).await.unwrap());
    let again = record(BoardKind::Rival, Some("ada"), FIXED_NOW);
    assert!(!r.board().insert(&again).await.unwrap());
    assert!(r.board().insert(&trend).await.unwrap());
    assert!(r.board().insert(&free).await.unwrap());
    r.commit().await.unwrap();

    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(r.board().lock(rival.id).await.unwrap(), Some(rival.clone()));
    let all = r.board().list(None, false).await.unwrap();
    assert_eq!(all, vec![trend.clone(), free.clone(), rival.clone()]);
    rival.state = BoardState::Closed;
    rival.reason = Some("kapandı".into());
    rival.title = "Ada".into();
    rival.updated_at = FIXED_NOW;
    r.board().update(&rival).await.unwrap();
    let rivals = r.board().list(Some(BoardKind::Rival), false).await.unwrap();
    assert!(rivals.is_empty());
    let rivals = r.board().list(Some(BoardKind::Rival), true).await.unwrap();
    assert_eq!(rivals, vec![rival.clone()]);
    r.commit().await.unwrap();

    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.board().lock(rival.id).await.unwrap(), None);
    assert!(other.board().update(&rival).await.is_err());
    assert!(other.board().list(None, true).await.unwrap().is_empty());
    let same = record(BoardKind::Rival, Some("ada"), FIXED_NOW);
    assert!(
        other.board().insert(&same).await.unwrap(),
        "a key is the workspace's own"
    );
}

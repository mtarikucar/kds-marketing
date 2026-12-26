//! The public side's repository contract (`jt_testkit::community_contract`) against PostgreSQL
//! (migration `0088_community`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::{TestDb, community_contract};

#[tokio::test]
async fn records_round_trip() {
    let db = TestDb::new().await;
    community_contract::records_round_trip(Arc::new(PgUnitOfWork::new(db.pool.clone()))).await;
}

#[tokio::test]
async fn waits_regulars_and_erasure() {
    let db = TestDb::new().await;
    community_contract::waits_regulars_and_erasure(Arc::new(PgUnitOfWork::new(db.pool.clone())))
        .await;
}

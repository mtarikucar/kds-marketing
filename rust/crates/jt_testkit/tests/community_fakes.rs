//! The public side's repository contract (`jt_testkit::community_contract`) against the
//! in-memory fake.

use std::sync::Arc;

use jt_testkit::community_contract;
use jt_testkit::fakes::InMemoryUow;

#[tokio::test]
async fn records_round_trip() {
    community_contract::records_round_trip(Arc::new(InMemoryUow::new())).await;
}

#[tokio::test]
async fn waits_regulars_and_erasure() {
    community_contract::waits_regulars_and_erasure(Arc::new(InMemoryUow::new())).await;
}

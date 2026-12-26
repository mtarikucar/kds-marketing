//! The board's repository contract (`jt_testkit::board_contract`) against the
//! in-memory fake.

use std::sync::Arc;

use jt_testkit::board_contract;
use jt_testkit::fakes::InMemoryUow;

#[tokio::test]
async fn records_round_trip() {
    board_contract::records_round_trip(Arc::new(InMemoryUow::new())).await;
}

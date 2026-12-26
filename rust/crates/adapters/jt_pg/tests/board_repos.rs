//! The board's repository contract (`jt_testkit::board_contract`) against PostgreSQL
//! (migration `0092_board`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::{TestDb, board_contract};

#[tokio::test]
async fn records_round_trip() {
    let db = TestDb::new().await;
    board_contract::records_round_trip(Arc::new(PgUnitOfWork::new(db.pool.clone()))).await;
}

//! The past-results module's repository contract (`jt_testkit::results_contract`) against
//! PostgreSQL (migration `0080_results`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn goal_round_trip() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::results_contract::goal_round_trip(uow).await;
}

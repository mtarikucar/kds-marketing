//! The contract of the services' calls (`jt_testkit::services_contract`) against PostgreSQL,
//! row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn a_call_is_kept_from_ask_to_answer() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::services_contract::a_call_is_kept_from_ask_to_answer(uow).await;
}

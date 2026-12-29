//! A module's inbox (`jt_testkit::flow_contract`) over PostgreSQL, row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn an_inbox_is_what_its_topics_bring() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::flow_contract::an_inbox_is_what_its_topics_bring(uow).await;
}

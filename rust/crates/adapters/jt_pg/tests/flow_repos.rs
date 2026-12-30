//! The record flow's repository contract (`jt_testkit::flow_contract`) against PostgreSQL,
//! row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn an_inbox_is_what_its_topics_bring() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::flow_contract::an_inbox_is_what_its_topics_bring(uow).await;
}

#[tokio::test]
async fn what_waited_is_marked_at_once() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::flow_contract::what_waited_is_marked_at_once(uow).await;
}

#[tokio::test]
async fn a_way_is_read_from_what_records_are_made_from() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::flow_contract::a_way_is_read_from_what_records_are_made_from(uow).await;
}

#[tokio::test]
async fn what_passed_is_read_the_newest_first() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::flow_contract::what_passed_is_read_the_newest_first(uow).await;
}

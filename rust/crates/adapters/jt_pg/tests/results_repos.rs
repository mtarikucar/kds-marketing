//! The past-results module's repository contract (`jt_testkit::results_contract`) against
//! PostgreSQL (migrations `0080_results` and
//! `0089_results_reviews`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn goal_round_trip() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::results_contract::goal_round_trip(uow).await;
}

#[tokio::test]
async fn reviews_round_trip() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::results_contract::reviews_round_trip(uow).await;
}

#[tokio::test]
async fn notices_round_trip() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::results_contract::notices_round_trip(uow).await;
}

#[tokio::test]
async fn work_ages() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::results_contract::work_ages(uow).await;
}

#[tokio::test]
async fn site_counts() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::results_contract::site_counts(uow).await;
}

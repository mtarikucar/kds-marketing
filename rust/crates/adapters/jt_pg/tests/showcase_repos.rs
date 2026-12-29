//! The showcase's repository contract (`jt_testkit::showcase_contract`) against PostgreSQL
//! (migration `0099_showcase`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::{TestDb, showcase_contract};

#[tokio::test]
async fn another_business_sees_the_listed_version_alone() {
    let db = TestDb::new().await;
    showcase_contract::another_business_sees_the_listed_version_alone(Arc::new(PgUnitOfWork::new(
        db.pool.clone(),
    )))
    .await;
}

#[tokio::test]
async fn a_quote_is_shared_by_its_two_sides() {
    let db = TestDb::new().await;
    showcase_contract::a_quote_is_shared_by_its_two_sides(Arc::new(PgUnitOfWork::new(
        db.pool.clone(),
    )))
    .await;
}

#[tokio::test]
async fn the_seller_counts_what_was_taken() {
    let db = TestDb::new().await;
    showcase_contract::the_seller_counts_what_was_taken(Arc::new(PgUnitOfWork::new(
        db.pool.clone(),
    )))
    .await;
}

#[tokio::test]
async fn a_listed_version_that_is_refused_is_off_the_showcase() {
    let db = TestDb::new().await;
    showcase_contract::a_listed_version_that_is_refused_is_off_the_showcase(Arc::new(
        PgUnitOfWork::new(db.pool.clone()),
    ))
    .await;
}

#[tokio::test]
async fn an_order_is_moved_on_by_the_platform_alone() {
    let db = TestDb::new().await;
    showcase_contract::an_order_is_moved_on_by_the_platform_alone(Arc::new(PgUnitOfWork::new(
        db.pool.clone(),
    )))
    .await;
}

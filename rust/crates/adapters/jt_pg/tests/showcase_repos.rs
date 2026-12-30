//! The showcase's repository contract (`jt_testkit::showcase_contract`) against PostgreSQL
//! (migration `0099_showcase`), row-level security binding.

use std::sync::Arc;

use jt_pg::{PgUnitOfWork, PlatformTx, TenantTx};
use jt_tenancy::WorkspaceId;
use jt_testkit::{TestDb, showcase_contract};
use uuid::Uuid;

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

    // Not even the row's own workspaces may write to it.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let (buyer, seller): (Uuid, Uuid) =
        sqlx::query_as("select workspace_id,seller_workspace_id from module_orders")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    drop(tx);
    for ws in [buyer, seller] {
        for sql in [
            "update module_orders set state='refunded'",
            "delete from module_orders",
        ] {
            let mut tx = TenantTx::begin(&db.pool, WorkspaceId::from(ws))
                .await
                .unwrap();
            let done = sqlx::query(sql).execute(tx.conn()).await.unwrap();
            assert_eq!(done.rows_affected(), 0, "{sql}");
        }
    }
}

#[tokio::test]
async fn a_stopped_version_is_known_where_it_is() {
    let db = TestDb::new().await;
    showcase_contract::a_stopped_version_is_known_where_it_is(Arc::new(PgUnitOfWork::new(
        db.pool.clone(),
    )))
    .await;
}

#[tokio::test]
async fn a_seller_is_known_by_its_owners() {
    let db = TestDb::new().await;
    showcase_contract::a_seller_is_known_by_its_owners(Arc::new(PgUnitOfWork::new(
        db.pool.clone(),
    )))
    .await;
}

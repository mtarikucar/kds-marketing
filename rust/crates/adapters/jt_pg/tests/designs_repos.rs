//! The design module's repository contracts (`jt_testkit::designs_contract`) against PostgreSQL
//! (migration `0067_designs`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn parts_versions_files_and_work_orders() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::designs_contract::parts_versions_files_and_work_orders(uow).await;
}

#[tokio::test]
async fn invalid_rows_are_refused() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::designs_contract::invalid_rows_are_refused(uow).await;
}

#[tokio::test]
async fn rows_are_workspace_scoped() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::designs_contract::rows_are_workspace_scoped(uow).await;
}

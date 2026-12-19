//! The sales module's repository contract (`jt_testkit::sales_contract`) against PostgreSQL
//! (migration `0078_sales`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn stages_orders_and_approvals() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::sales_contract::stages_orders_and_approvals(uow).await;
}

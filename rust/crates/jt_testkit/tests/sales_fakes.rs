//! The sales module's repository contract (`jt_testkit::sales_contract`) against the in-memory
//! fake.

#[tokio::test]
async fn stages_orders_and_approvals() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::sales_contract::stages_orders_and_approvals(uow).await;
}

//! The past-results module's repository contract (`jt_testkit::results_contract`) against the
//! in-memory fake.

#[tokio::test]
async fn goal_round_trip() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::results_contract::goal_round_trip(uow).await;
}

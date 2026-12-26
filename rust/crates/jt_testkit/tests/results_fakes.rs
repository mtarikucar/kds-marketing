//! The past-results module's repository contract (`jt_testkit::results_contract`) against the
//! in-memory fake.

#[tokio::test]
async fn goal_round_trip() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::results_contract::goal_round_trip(uow).await;
}

#[tokio::test]
async fn reviews_round_trip() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::results_contract::reviews_round_trip(uow).await;
}

#[tokio::test]
async fn notices_round_trip() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::results_contract::notices_round_trip(uow).await;
}

#[tokio::test]
async fn work_ages() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::results_contract::work_ages(uow).await;
}

#[tokio::test]
async fn site_counts() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::results_contract::site_counts(uow).await;
}

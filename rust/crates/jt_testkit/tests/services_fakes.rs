//! The contract of the services' calls (`jt_testkit::services_contract`) against the in-memory
//! fake.

#[tokio::test]
async fn a_call_is_kept_from_ask_to_answer() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::services_contract::a_call_is_kept_from_ask_to_answer(uow).await;
}

//! A module's inbox (`jt_testkit::flow_contract`) over the in-memory fake.

#[tokio::test]
async fn an_inbox_is_what_its_topics_bring() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::flow_contract::an_inbox_is_what_its_topics_bring(uow).await;
}

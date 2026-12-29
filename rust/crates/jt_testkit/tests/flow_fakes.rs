//! The record flow's repository contract (`jt_testkit::flow_contract`) against the in-memory
//! fake.

#[tokio::test]
async fn an_inbox_is_what_its_topics_bring() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::flow_contract::an_inbox_is_what_its_topics_bring(uow).await;
}

#[tokio::test]
async fn what_waited_is_marked_at_once() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::flow_contract::what_waited_is_marked_at_once(uow).await;
}

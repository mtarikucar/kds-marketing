//! The chat media's repository contracts (`jt_testkit::message_media_contract`) against the
//! in-memory fake.

#[tokio::test]
async fn record_fetch_purge() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::message_media_contract::record_fetch_purge(uow).await;
}

#[tokio::test]
async fn erasure_deletes_and_answers_the_files() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::message_media_contract::erasure_deletes_and_answers_the_files(uow).await;
}

#[tokio::test]
async fn rows_are_workspace_scoped() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::message_media_contract::rows_are_workspace_scoped(uow).await;
}

#[tokio::test]
async fn every_channels_files_keep_the_rules() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::message_media_contract::every_channels_files_keep_the_rules(uow).await;
}

#[tokio::test]
async fn a_deleted_messages_files_end_deleted() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::message_media_contract::a_deleted_messages_files_end_deleted(uow).await;
}

#[tokio::test]
async fn only_a_given_up_file_found_by_its_event_is_removed() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::message_media_contract::only_a_given_up_file_found_by_its_event_is_removed(uow)
        .await;
}

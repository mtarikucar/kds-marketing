//! The content studio's repository contracts (`jt_testkit::studio_edit_contract`) against the
//! in-memory fake.

fn uow() -> std::sync::Arc<jt_testkit::fakes::InMemoryUow> {
    std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new())
}

#[tokio::test]
async fn edit_documents_follow_their_revision() {
    jt_testkit::studio_edit_contract::edit_documents_follow_their_revision(uow()).await;
}

#[tokio::test]
async fn the_edit_log_is_written_once_per_revision() {
    jt_testkit::studio_edit_contract::the_edit_log_is_written_once_per_revision(uow()).await;
}

#[tokio::test]
async fn runs_are_finished_once() {
    jt_testkit::studio_edit_contract::runs_are_finished_once(uow()).await;
}

#[tokio::test]
async fn models_and_their_settings() {
    jt_testkit::studio_edit_contract::models_and_their_settings(uow()).await;
}

#[tokio::test]
async fn rows_are_workspace_scoped() {
    jt_testkit::studio_edit_contract::rows_are_workspace_scoped(uow()).await;
}

#[tokio::test]
async fn runs_name_the_files_they_worked_from() {
    jt_testkit::studio_edit_contract::runs_name_the_files_they_worked_from(uow()).await;
}

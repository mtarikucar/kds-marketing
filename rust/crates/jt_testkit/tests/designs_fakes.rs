//! The design module's repository contracts (`jt_testkit::designs_contract`) against the
//! in-memory fake.

#[tokio::test]
async fn parts_versions_files_and_work_orders() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::designs_contract::parts_versions_files_and_work_orders(uow).await;
}

#[tokio::test]
async fn invalid_rows_are_refused() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::designs_contract::invalid_rows_are_refused(uow).await;
}

#[tokio::test]
async fn rows_are_workspace_scoped() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::designs_contract::rows_are_workspace_scoped(uow).await;
}

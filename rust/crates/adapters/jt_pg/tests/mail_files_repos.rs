//! The mail files' repository contracts (`jt_testkit::mail_files_contract`) against PostgreSQL
//! (migrations `0028_mail_files`, `0063_email_files_by_their_bytes`), row-level security binding.

use std::sync::Arc;

use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn insert_link_attach_purge() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::mail_files_contract::insert_link_attach_purge(uow).await;
}

#[tokio::test]
async fn erasure_blanks_names_and_answers_the_files_to_delete() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::mail_files_contract::erasure_blanks_names_and_answers_the_files_to_delete(uow)
        .await;
}

#[tokio::test]
async fn rows_are_workspace_scoped() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::mail_files_contract::rows_are_workspace_scoped(uow).await;
}

#[tokio::test]
async fn a_shown_type_is_kept_on_inbound_rows_only() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    jt_testkit::mail_files_contract::a_shown_type_is_kept_on_inbound_rows_only(uow).await;
}

#[tokio::test]
async fn request_keys_workspace_scope_and_24h_expiry() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::request_keys_workspace_scope_and_24h_expiry(uow).await;
}

#[tokio::test]
async fn consumer_filters_before_limit_ignores_ack() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::consumer_filters_before_limit_ignores_ack(uow).await;
}

#[tokio::test]
async fn people_identities_and_tombstones() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::people_identities_and_tombstones(uow).await;
}

#[tokio::test]
async fn reply_waits() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::reply_waits(uow).await;
}

#[tokio::test]
async fn conversations_and_message_dedupe() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::conversations_and_message_dedupe(uow).await;
}

#[tokio::test]
async fn reducer_patch_and_event_are_atomic() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::reducer_patch_and_event_are_atomic(uow).await;
}

#[tokio::test]
async fn tasks_notes_merges_and_outbox() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::tasks_notes_merges_and_outbox(uow).await;
}

#[tokio::test]
async fn lost_defaults_existing_and_new_workspaces() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::lost_defaults_existing_and_new_workspaces(uow).await;
}

#[tokio::test]
async fn missing_user_references_are_not_found() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::missing_user_references_are_not_found(uow).await;
}

#[tokio::test]
async fn conversation_upsert_uses_the_natural_key() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::conversation_upsert_uses_the_natural_key(uow).await;
}

#[tokio::test]
async fn initial_journey_is_scoped_and_immutable() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::initial_journey_is_scoped_and_immutable(uow).await;
}

#[tokio::test]
async fn public_items_contract() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::public_items_contract(uow).await;
}

#[tokio::test]
async fn public_subjects_contract() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::public_subjects_contract(uow).await;
}

#[tokio::test]
async fn public_cursors_contract() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::public_cursors_contract(uow).await;
}

#[tokio::test]
async fn reconcile_order_rotates() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::reconcile_order_rotates(uow).await;
}

#[tokio::test]
async fn public_items_follow_merges_and_undo() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_merge_contract::public_items_follow_merges_and_undo(uow).await;
}

#[tokio::test]
async fn outbox_counts_agent_public_replies() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::outbox_counts_agent_public_replies(uow).await;
}

#[tokio::test]
async fn public_replies_in_flight() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::public_replies_in_flight(uow).await;
}

#[tokio::test]
async fn outbox_row_of_a_message() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::outbox_row_of_a_message(uow).await;
}

#[tokio::test]
async fn outbox_lists_uncertain_public_replies() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::outbox_lists_uncertain_public_replies(uow).await;
}

#[tokio::test]
async fn outbox_rebinds_its_generation() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::outbox_rebinds_its_generation(uow).await;
}

#[tokio::test]
async fn erasure_clears_the_graphs_records() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::erasure_clears_the_graphs_records(uow).await;
}

#[tokio::test]
async fn erasure_refuses_held_replies() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::erasure_refuses_held_replies(uow).await;
}

#[tokio::test]
async fn erasure_removes_the_raw_body_a_sibling_event_shares() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::erasure_removes_the_raw_body_a_sibling_event_shares(uow).await;
}

#[tokio::test]
async fn undo_reads_a_version_1_snapshot() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_merge_contract::undo_reads_a_version_1_snapshot(uow).await;
}

#[tokio::test]
async fn request_keys_purge_expired() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::request_keys_purge_expired(uow).await;
}

#[tokio::test]
async fn auto_reply_rows() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::auto_reply_rows(uow).await;
}

#[tokio::test]
async fn sent_since_and_events_by_their_ids() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::sent_since_and_events_by_their_ids(uow).await;
}

#[tokio::test]
async fn person_last_message_and_page_outbox() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::person_last_message_and_page_outbox(uow).await;
}

#[tokio::test]
async fn savepoint_undoes_only_what_follows() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::savepoint_undoes_only_what_follows(uow).await;
}

#[tokio::test]
async fn auto_reply_handover_mark() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::auto_reply_handover_mark(uow).await;
}

#[tokio::test]
async fn auto_reply_owner_items() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::auto_reply_owner_items(uow).await;
}

#[tokio::test]
async fn auto_reply_owner_item_claimed_once() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::auto_reply_owner_item_claimed_once(uow).await;
}

#[tokio::test]
async fn erasure_removes_a_redelivered_batchs_raw_body_naming_the_person() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::erasure_removes_a_redelivered_batchs_raw_body_naming_the_person(
        uow,
    )
    .await;
}

#[tokio::test]
async fn conversation_pages_by_platform_and_latest_first() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::conversation_pages_by_platform_and_latest_first(uow).await;
}

#[tokio::test]
async fn latest_messages_of_a_page() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::latest_messages_of_a_page(uow).await;
}

#[tokio::test]
async fn message_pages_read_both_ways() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::message_pages_read_both_ways(uow).await;
}

#[tokio::test]
async fn setup_two_step_and_idle_people() {
    let uow = std::sync::Arc::new(jt_testkit::fakes::InMemoryUow::new());
    jt_testkit::inbox_contract::setup_two_step_and_idle_people(uow).await;
}

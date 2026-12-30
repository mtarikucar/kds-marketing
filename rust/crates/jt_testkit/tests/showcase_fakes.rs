//! The showcase's repository contract (`jt_testkit::showcase_contract`) against the in-memory
//! fake.

use std::sync::Arc;

use jt_testkit::fakes::InMemoryUow;
use jt_testkit::showcase_contract;

#[tokio::test]
async fn another_business_sees_the_listed_version_alone() {
    showcase_contract::another_business_sees_the_listed_version_alone(Arc::new(InMemoryUow::new()))
        .await;
}

#[tokio::test]
async fn a_quote_is_shared_by_its_two_sides() {
    showcase_contract::a_quote_is_shared_by_its_two_sides(Arc::new(InMemoryUow::new())).await;
}

#[tokio::test]
async fn the_seller_counts_what_was_taken() {
    showcase_contract::the_seller_counts_what_was_taken(Arc::new(InMemoryUow::new())).await;
}

#[tokio::test]
async fn a_listed_version_that_is_refused_is_off_the_showcase() {
    showcase_contract::a_listed_version_that_is_refused_is_off_the_showcase(Arc::new(
        InMemoryUow::new(),
    ))
    .await;
}

#[tokio::test]
async fn an_order_is_moved_on_by_the_platform_alone() {
    showcase_contract::an_order_is_moved_on_by_the_platform_alone(Arc::new(InMemoryUow::new()))
        .await;
}

#[tokio::test]
async fn a_stopped_version_is_known_where_it_is() {
    showcase_contract::a_stopped_version_is_known_where_it_is(Arc::new(InMemoryUow::new())).await;
}

#[tokio::test]
async fn a_seller_is_known_by_its_owners() {
    showcase_contract::a_seller_is_known_by_its_owners(Arc::new(InMemoryUow::new())).await;
}

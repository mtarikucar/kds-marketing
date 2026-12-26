//! The past-results module's repository contract (`jt_app::ports::results`), run against the
//! in-memory fake and PostgreSQL: the goal, the reviews, the notices and the ages of waiting work,
//! each scoped to its workspace.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::results::{GoalRow, NoticeRow, ReviewAnswer, ReviewRow};
use serde_json::json;
use time::{Duration, macros::date};
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

/// A goal goes in, is replaced whole and comes back as it was; nothing is seen from another
/// workspace.
pub async fn goal_round_trip(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(r.results().goal().await.unwrap(), None);
    let mut goal = GoalRow {
        goal: "sales".into(),
        min_sample: 20,
        window_days: 30,
        updated_at: FIXED_NOW,
    };
    r.results().save_goal(&goal).await.unwrap();
    goal.goal = "revenue".into();
    goal.min_sample = 5;
    r.results().save_goal(&goal).await.unwrap();
    assert_eq!(r.results().goal().await.unwrap(), Some(goal));
    r.commit().await.unwrap();
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.results().goal().await.unwrap(), None);
}

/// A review is kept once per kind and last day, listed newest first, and only what happens to it
/// after changes.
pub async fn reviews_round_trip(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut r = uow.tenant(f.ws).await.unwrap();
    let november = ReviewRow {
        id: Uuid::now_v7(),
        kind: "month".into(),
        from: date!(2026 - 11 - 01),
        to: date!(2026 - 11 - 30),
        facts: json!({ "posts": 4 }),
        words: json!({ "summary": "Dört paylaşım çıktı." }),
        written_by: jt_ledger::Actor::System {
            component: "test".into(),
        },
        written_at: FIXED_NOW,
        mailed_at: None,
        link: None,
        answer: None,
    };
    let october = ReviewRow {
        id: Uuid::now_v7(),
        from: date!(2026 - 10 - 01),
        to: date!(2026 - 10 - 31),
        written_at: FIXED_NOW + Duration::hours(1),
        ..november.clone()
    };
    assert!(r.results().insert_review(&november).await.unwrap());
    assert!(r.results().insert_review(&october).await.unwrap());
    let again = ReviewRow {
        id: Uuid::now_v7(),
        ..november.clone()
    };
    assert!(!r.results().insert_review(&again).await.unwrap());
    let ids = |rows: Vec<ReviewRow>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(
        ids(r.results().reviews(10).await.unwrap()),
        [november.id, october.id]
    );
    assert_eq!(ids(r.results().reviews(1).await.unwrap()), [november.id]);
    assert_eq!(
        r.results().reviewed_until().await.unwrap(),
        [("month".to_owned(), date!(2026 - 11 - 30))]
    );
    let answered = ReviewRow {
        mailed_at: Some(FIXED_NOW),
        link: Some(Uuid::now_v7()),
        answer: Some(ReviewAnswer {
            text: "Devam".into(),
            satisfaction: Some(4),
            by: jt_tenancy::UserId::new_v7(),
            at: FIXED_NOW,
        }),
        ..november.clone()
    };
    r.results().save_review(&answered).await.unwrap();
    assert_eq!(
        r.results().review(november.id).await.unwrap(),
        Some(answered)
    );
    assert!(r.results().save_review(&again).await.is_err());
    r.commit().await.unwrap();
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.results().reviews(10).await.unwrap(), []);
    assert_eq!(other.results().review(november.id).await.unwrap(), None);
}

/// A notice is one per key; an old one is listed only while it still holds.
pub async fn notices_round_trip(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut r = uow.tenant(f.ws).await.unwrap();
    let old = NoticeRow {
        key: "a".into(),
        kind: "measurement_late".into(),
        data: json!({ "n": 1 }),
        at: FIXED_NOW - Duration::days(30),
        mailed_at: None,
        cleared_at: None,
    };
    let new = NoticeRow {
        key: "b".into(),
        at: FIXED_NOW,
        cleared_at: Some(FIXED_NOW),
        ..old.clone()
    };
    r.results().save_notice(&old).await.unwrap();
    r.results().save_notice(&new).await.unwrap();
    let since = FIXED_NOW - Duration::days(7);
    assert_eq!(
        r.results().notices(since).await.unwrap(),
        [new.clone(), old.clone()]
    );
    let gone = NoticeRow {
        cleared_at: Some(FIXED_NOW),
        ..old
    };
    r.results().save_notice(&gone).await.unwrap();
    assert_eq!(r.results().notices(since).await.unwrap(), [new]);
    r.commit().await.unwrap();
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.results().notices(since).await.unwrap(), []);
}

/// Waiting work is as old as it was first seen, and forgotten once it is gone.
pub async fn work_ages(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut r = uow.tenant(f.ws).await.unwrap();
    let (a, b) = ("a".to_owned(), "b".to_owned());
    let later = FIXED_NOW + Duration::hours(1);
    r.results()
        .work_seen(std::slice::from_ref(&a), FIXED_NOW)
        .await
        .unwrap();
    assert_eq!(
        r.results()
            .work_seen(&[a.clone(), b.clone()], later)
            .await
            .unwrap(),
        [(a.clone(), FIXED_NOW), (b.clone(), later)]
    );
    assert_eq!(
        r.results()
            .work_seen(std::slice::from_ref(&b), later)
            .await
            .unwrap(),
        [(b, later)]
    );
    assert_eq!(r.results().work_seen(&[], later).await.unwrap(), []);
    // Seen again after it was done, it waits from then on.
    assert_eq!(
        r.results()
            .work_seen(std::slice::from_ref(&a), later)
            .await
            .unwrap(),
        [(a, later)]
    );
}

/// The site's visits and carts add up by day and source, each workspace's its own.
pub async fn site_counts(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let (first, second) = (date!(2026 - 12 - 01), date!(2026 - 12 - 02));
    let later = FIXED_NOW + Duration::hours(1);
    let mut r = uow.tenant(f.ws).await.unwrap();
    for (day, source, cart, at) in [
        (first, "instagram", false, FIXED_NOW),
        (first, "instagram", false, later),
        (first, "instagram", true, FIXED_NOW),
        (first, "google", false, FIXED_NOW),
        (second, "google", true, later),
    ] {
        r.results().count_site(day, source, cart, at).await.unwrap();
    }
    r.commit().await.unwrap();
    let mut r = uow.tenant(f.ws).await.unwrap();
    let rows = r.results().site_days(first, second).await.unwrap();
    assert_eq!(
        rows.iter()
            .map(|d| (d.day, d.source.as_str(), d.visits, d.carts, d.last_at))
            .collect::<Vec<_>>(),
        [
            (first, "google", 1, 0, FIXED_NOW),
            (first, "instagram", 2, 1, later),
            (second, "google", 0, 1, later),
        ]
    );
    assert_eq!(
        r.results().site_days(second, second).await.unwrap().len(),
        1
    );
    drop(r);
    let other = Fixture::new(uow.clone()).await;
    let mut r = uow.tenant(other.ws).await.unwrap();
    assert_eq!(r.results().site_days(first, second).await.unwrap(), []);
}

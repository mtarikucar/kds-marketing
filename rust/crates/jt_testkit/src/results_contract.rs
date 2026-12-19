//! The past-results module's repository contract (`jt_app::ports::results`), run against the
//! in-memory fake and PostgreSQL: the goal's round trip, scoped to its workspace.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::results::GoalRow;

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

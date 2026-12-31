//! One module's share of the database is not another's.
use std::sync::Arc;
use std::time::Duration;

use jt_app::ports::UnitOfWork;
use jt_app::ports::ops::OpsSignals;
use jt_app::work;
use jt_pg::{MAX_CONNECTIONS, MODULE_SHARE, PgUnitOfWork, connect_with};
use jt_testkit::TestDb;
use tokio::sync::oneshot;

/// Works of `module` that hold a transaction until told to stop.
async fn fill(
    uow: &Arc<PgUnitOfWork>,
    ws: jt_tenancy::WorkspaceId,
    module: &'static str,
) -> Vec<oneshot::Sender<()>> {
    let mut held = vec![];
    for _ in 0..MODULE_SHARE {
        let (stop, stopped) = oneshot::channel::<()>();
        let (ready, is_ready) = oneshot::channel();
        let uow = Arc::clone(uow);
        tokio::spawn(work::of_module(module, async move {
            let _open = uow.tenant(ws).await.unwrap();
            // The same work's second transaction does not wait for a place.
            let _second = uow.tenant(ws).await.unwrap();
            ready.send(()).unwrap();
            let _ = stopped.await;
        }));
        is_ready.await.unwrap();
        held.push(stop);
    }
    held
}

#[tokio::test]
async fn a_module_that_fills_its_share_leaves_the_others_theirs() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("shares").await;
    let pool = connect_with((*db.pool.connect_options()).clone())
        .await
        .unwrap();
    let signals = Arc::new(OpsSignals::default());
    let uow = Arc::new(PgUnitOfWork::counting(pool, Arc::clone(&signals)));
    let mut held = fill(&uow, ws, "social").await;

    // Another module, and what belongs to none, are answered at once.
    let soon = Duration::from_secs(5);
    let read = async {
        let mut repos = uow.tenant(ws).await.unwrap();
        repos.workspace().get().await.unwrap();
    };
    tokio::time::timeout(soon, work::of_module("inbox", read))
        .await
        .expect("the inbox does not wait for the studio");
    let open = async { drop(uow.tenant(ws).await.unwrap()) };
    tokio::time::timeout(soon, open)
        .await
        .expect("nor signing in");

    // The module's own next work waits, and goes on when one of them ends.
    let own = Arc::clone(&uow);
    let next = tokio::spawn(work::of_module("social", async move {
        drop(own.tenant(ws).await.unwrap());
    }));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!next.is_finished());
    held.pop().unwrap().send(()).unwrap();
    tokio::time::timeout(soon, next).await.unwrap().unwrap();
    let modules = signals.read().modules;
    assert_eq!(
        (modules["social"].waited, modules["social"].turned_away),
        (1, 0)
    );
    assert!(!modules.contains_key("inbox"));
}

#[test]
fn a_full_module_leaves_room_even_when_each_of_its_works_holds_two() {
    assert!(2 * MODULE_SHARE < MAX_CONNECTIONS as usize);
}

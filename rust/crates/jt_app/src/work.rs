//! Work: one thing being done for a module, be it an agent's call, a panel request or a job's run.
//!
//! What every module draws from in common (the database connections) has a share for each, and the
//! share is counted in works. A work that holds its place opens a second transaction without
//! asking again, so a module cannot lock itself out waiting for a place it already holds.

use std::sync::{Arc, Weak};

use tokio::sync::{Mutex, OwnedSemaphorePermit};

use crate::error::AppError;

/// A place in a module's share, given back when the last of the work's transactions ends.
pub type Place = Arc<OwnedSemaphorePermit>;

/// One thing being done for a module.
#[derive(Debug)]
pub struct Work {
    module: &'static str,
    held: Mutex<Held>,
}

#[derive(Debug, Default)]
struct Held {
    place: Weak<OwnedSemaphorePermit>,
    /// It had a place before, so it may have done something by now.
    begun: bool,
}

tokio::task_local! {
    static WORK: Arc<Work>;
}

impl Work {
    fn new(module: &'static str) -> Arc<Work> {
        Arc::new(Work {
            module,
            held: Mutex::default(),
        })
    }

    /// The module it is done for: a name [`crate::gate::module_of`] gives.
    pub fn module(&self) -> &'static str {
        self.module
    }

    /// The place this work holds, or the one `take` gets when it holds none.
    ///
    /// Only a work that has not begun is refused. One that has may have sent a message already
    /// and is about to write that down: told to come back, its caller would send it twice. When
    /// `take` fails it goes on without a place (`None`).
    pub async fn place<F>(&self, take: F) -> Result<Option<Place>, AppError>
    where
        F: Future<Output = Result<OwnedSemaphorePermit, AppError>>,
    {
        let mut held = self.held.lock().await;
        if let Some(place) = held.place.upgrade() {
            return Ok(Some(place));
        }
        let place = match take.await {
            Ok(permit) => Arc::new(permit),
            Err(_) if held.begun => return Ok(None),
            Err(e) => return Err(e),
        };
        held.place = Arc::downgrade(&place);
        held.begun = true;
        Ok(Some(place))
    }
}

/// Runs `doing` as a work of `module`. Inside another work it stays a part of that one.
pub async fn of_module<F: Future>(module: &'static str, doing: F) -> F::Output {
    if current().is_some() {
        return doing.await;
    }
    WORK.scope(Work::new(module), doing).await
}

/// `doing` as a work of its own for the module of the current one: for a task spawned from it,
/// which would otherwise belong to none.
pub fn beside<F>(doing: F) -> impl Future<Output = F::Output> + Send
where
    F: Future + Send,
{
    let module = current().map(|work| work.module);
    async move {
        match module {
            Some(module) => WORK.scope(Work::new(module), doing).await,
            None => doing.await,
        }
    }
}

/// The work this task does, if it does one.
pub fn current() -> Option<Arc<Work>> {
    WORK.try_with(Arc::clone).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Semaphore;

    async fn take(share: &Arc<Semaphore>) -> Result<Place, AppError> {
        let work = current().unwrap();
        work.place(async { Ok(Arc::clone(share).try_acquire_owned().unwrap()) })
            .await
            .map(Option::unwrap)
    }

    #[tokio::test]
    async fn a_work_holds_one_place_however_many_transactions_it_opens() {
        let share = Arc::new(Semaphore::new(1));
        of_module("inbox", async {
            let first = take(&share).await.unwrap();
            let second = of_module("calls", take(&share)).await.unwrap();
            drop(first);
            assert_eq!(share.available_permits(), 0, "the second still holds it");
            drop(second);
            assert_eq!(share.available_permits(), 1);
            drop(take(&share).await.unwrap());
        })
        .await;
        assert!(current().is_none());
    }

    #[tokio::test]
    async fn a_spawned_task_is_a_work_of_its_own_for_the_same_module() {
        of_module("inbox", async {
            let mine = current().unwrap();
            let its = tokio::spawn(beside(async { current().unwrap() }))
                .await
                .unwrap();
            assert_eq!(its.module(), "inbox");
            assert!(!Arc::ptr_eq(&mine, &its));
        })
        .await;
    }
}

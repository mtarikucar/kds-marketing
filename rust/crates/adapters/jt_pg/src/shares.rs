//! Each module's share of the connection pool: a module that is overloaded waits for itself, and
//! the others go on.
//!
//! The share is counted in works ([`jt_app::work`]) that have a transaction open, not in
//! connections. What belongs to no module (signing in, the workspace itself) has no share to
//! wait for.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jt_app::error::AppError;
use jt_app::gate::CORE;
use jt_app::ports::ops::OpsSignals;
use jt_app::work::{self, Place};
use tokio::sync::Semaphore;

/// How many works of one module may have a transaction open at once: few enough that one module
/// leaves room in [`crate::MAX_CONNECTIONS`] for the others even when each work holds two.
pub const MODULE_SHARE: usize = 5;

/// How long a work waits for a place before it is told to come back, or, when it has begun, goes
/// on without one ([`jt_app::work::Work::place`]).
const SHARE_WAIT: Duration = Duration::from_secs(20);

/// The modules' shares. Clones share them.
#[derive(Clone, Default)]
pub(crate) struct Shares {
    of: Arc<Mutex<HashMap<&'static str, Arc<Semaphore>>>>,
    signals: Option<Arc<OpsSignals>>,
}

impl std::fmt::Debug for Shares {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shares").finish_non_exhaustive()
    }
}

impl Shares {
    pub(crate) fn counting(signals: Arc<OpsSignals>) -> Shares {
        Shares {
            signals: Some(signals),
            ..Shares::default()
        }
    }

    /// A place for the current work, or `None` when it belongs to no module.
    pub(crate) async fn place(&self) -> Result<Option<Place>, AppError> {
        let Some(work) = work::current().filter(|w| w.module() != CORE) else {
            return Ok(None);
        };
        let module = work.module();
        let share = Arc::clone(
            self.of
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(module)
                .or_insert_with(|| Arc::new(Semaphore::new(MODULE_SHARE))),
        );
        let take = async {
            if let Ok(permit) = Arc::clone(&share).try_acquire_owned() {
                return Ok(permit);
            }
            let got = tokio::time::timeout(SHARE_WAIT, share.acquire_owned()).await;
            let permit = got.ok().and_then(Result::ok);
            if let Some(signals) = &self.signals {
                signals.waited(module, permit.is_some());
            }
            permit.ok_or_else(|| {
                tracing::warn!(module, "a work waited too long for its module's share");
                AppError::busy(module)
            })
        };
        work.place(take).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_work_that_has_not_begun_is_told_to_come_back_and_one_that_has_goes_on() {
        let signals = Arc::new(OpsSignals::default());
        let shares = Shares::counting(Arc::clone(&signals));
        let sending = work::of_module("inbox", async {
            // It reads, sends the message, and comes to write that down when the share is full.
            drop(shares.place().await.unwrap().unwrap());
            let mut others = vec![];
            for _ in 0..MODULE_SHARE {
                let other = tokio::spawn(work::beside({
                    let shares = shares.clone();
                    async move { shares.place().await.unwrap() }
                }));
                others.push(other.await.unwrap());
            }
            let late = tokio::spawn(work::beside({
                let shares = shares.clone();
                async move { shares.place().await.map(drop) }
            }));
            let refused = late.await.unwrap().unwrap_err();
            assert_eq!(refused.details["reason"], "module_busy");
            assert_eq!(refused.details["retryable"], true);
            assert!(shares.place().await.unwrap().is_none());
        });
        sending.await;
        let inbox = &signals.read().modules["inbox"];
        assert_eq!((inbox.waited, inbox.turned_away), (2, 2));
    }
}

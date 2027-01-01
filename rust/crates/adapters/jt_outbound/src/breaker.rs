//! The breaker: an outside service that stopped answering is left alone for a short while, so
//! that whoever needs it hears so at once instead of waiting out one time limit after another.
//!
//! After [`FAILURES`] calls in a row without an answer, over at least [`OVER`] (a hiccup is not an
//! outage, and a call's own quick retries are not five calls), the service rests for [`REST`]: a call made
//! then never leaves Jeeta. The first call after the rest is the one trial; its outcome opens the
//! way again or starts another rest.
//!
//! A service answers when its headers arrive; one that then stalls in the body is not noticed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::Instant;

use crate::client::EgressScope;

/// Calls in a row a service may leave unanswered before it rests.
pub(crate) const FAILURES: u32 = 5;
/// How long it must have been silent by then.
pub(crate) const OVER: Duration = Duration::from_secs(10);
/// How long a service rests before the one trial.
pub(crate) const REST: Duration = Duration::from_secs(30);
/// Services with unanswered calls kept in mind. A caller may name any host, so the list is bounded.
const KEPT: usize = 1024;

/// A service as one scope sees it. The scope is part of it: a workspace that points Jeeta at a
/// host cannot make that host rest for a connector or for another workspace.
type Service = (EgressScope, String);

/// What a call told about the service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    /// It answered, whatever the answer.
    Answer,
    /// It could not be reached, or it or its gateway said it is not there.
    Nothing,
    /// The call says nothing about it.
    Unclear,
}

#[derive(Clone, Copy, Debug)]
struct Unanswered {
    in_a_row: u32,
    first: Instant,
    /// Since when it was last left alone; `None` before the first rest.
    rests_since: Option<Instant>,
    /// The trial after a rest is on its way.
    trial: bool,
    last: Instant,
}

/// Which services rest. Clones share it.
#[derive(Clone, Debug)]
pub(crate) struct Breaker {
    services: Arc<Mutex<HashMap<Service, Unanswered>>>,
    /// [`OVER`], but for tests that cannot wait.
    over: Duration,
}

impl Breaker {
    pub(crate) fn new(over: Duration) -> Breaker {
        Breaker {
            services: Arc::default(),
            over,
        }
    }

    fn services(&self) -> MutexGuard<'_, HashMap<Service, Unanswered>> {
        self.services.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Leave to call the service, or how long it still rests.
    pub(crate) fn enter(&self, service: Service) -> Result<Pass, Duration> {
        let mut trial = false;
        if let Some(known) = self.services().get_mut(&service)
            && let Some(since) = known.rests_since
        {
            let left = REST.saturating_sub(since.elapsed());
            if !left.is_zero() {
                return Err(left);
            }
            if known.trial {
                // The trial decides within the time limit of a call.
                return Err(Duration::from_secs(1));
            }
            known.trial = true;
            trial = true;
        }
        Ok(Pass {
            breaker: self.clone(),
            service: Some(service),
            trial,
        })
    }

    fn heard(&self, service: Service, trial: bool, heard: Heard) {
        let mut services = self.services();
        match heard {
            Heard::Answer => {
                services.remove(&service);
            }
            Heard::Unclear => {
                if trial && let Some(known) = services.get_mut(&service) {
                    known.trial = false;
                }
            }
            Heard::Nothing => {
                let now = Instant::now();
                if services.len() >= KEPT && !services.contains_key(&service) {
                    let oldest = services.iter().min_by_key(|(_, u)| u.last);
                    if let Some(oldest) = oldest.map(|(s, _)| s.clone()) {
                        services.remove(&oldest);
                    }
                }
                let known = services.entry(service).or_insert(Unanswered {
                    in_a_row: 0,
                    first: now,
                    rests_since: None,
                    trial: false,
                    last: now,
                });
                known.last = now;
                known.in_a_row = known.in_a_row.saturating_add(1);
                if trial {
                    known.trial = false;
                    known.rests_since = Some(now);
                } else if known.in_a_row >= FAILURES
                    && known.first.elapsed() >= self.over
                    && known.rests_since.is_none()
                {
                    known.rests_since = Some(now);
                }
            }
        }
    }
}

/// Leave to make one call. Dropped without a word (the caller gave up), it tells nothing about the
/// service and lets the next call be the trial.
#[derive(Debug)]
pub(crate) struct Pass {
    breaker: Breaker,
    service: Option<Service>,
    trial: bool,
}

impl Pass {
    pub(crate) fn heard(mut self, heard: Heard) {
        if let Some(service) = self.service.take() {
            self.breaker.heard(service, self.trial, heard);
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        if let Some(service) = self.service.take() {
            self.breaker.heard(service, self.trial, Heard::Unclear);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> Service {
        (EgressScope::Connector("meta"), "a.example.com".into())
    }

    fn unanswered(breaker: &Breaker, times: u32) {
        for _ in 0..times {
            breaker.enter(meta()).unwrap().heard(Heard::Nothing);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_service_rests_after_calls_in_a_row_without_an_answer() {
        let breaker = Breaker::new(Duration::ZERO);
        unanswered(&breaker, FAILURES - 1);
        breaker.enter(meta()).unwrap().heard(Heard::Answer);
        unanswered(&breaker, FAILURES);
        assert_eq!(breaker.enter(meta()).unwrap_err(), REST);
        // Only this service, and only for this scope.
        assert!(
            breaker
                .enter((EgressScope::Connector("meta"), "b.example.com".into()))
                .is_ok()
        );
        assert!(
            breaker
                .enter((EgressScope::PublicWebhook, "a.example.com".into()))
                .is_ok()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_hiccup_is_not_an_outage() {
        let breaker = Breaker::new(OVER);
        unanswered(&breaker, 3 * FAILURES);
        assert!(breaker.enter(meta()).is_ok());
        tokio::time::advance(OVER).await;
        unanswered(&breaker, 1);
        assert_eq!(breaker.enter(meta()).unwrap_err(), REST);
    }

    #[tokio::test(start_paused = true)]
    async fn one_trial_decides_after_the_rest() {
        let breaker = Breaker::new(Duration::ZERO);
        unanswered(&breaker, FAILURES);
        tokio::time::advance(REST).await;
        let trial = breaker.enter(meta()).unwrap();
        assert!(breaker.enter(meta()).is_err(), "one trial at a time");
        trial.heard(Heard::Nothing);
        assert_eq!(breaker.enter(meta()).unwrap_err(), REST);

        tokio::time::advance(REST).await;
        // A trial its caller gave up on leaves the way to the next one.
        drop(breaker.enter(meta()).unwrap());
        breaker.enter(meta()).unwrap().heard(Heard::Answer);
        assert!(breaker.enter(meta()).is_ok());
        assert!(breaker.enter(meta()).is_ok(), "and it is back for everyone");
    }

    #[tokio::test(start_paused = true)]
    async fn the_list_of_services_stays_bounded() {
        let breaker = Breaker::new(Duration::ZERO);
        for n in 0..KEPT + 10 {
            let service = (EgressScope::PublicWebhook, format!("h{n}.example.com"));
            breaker.enter(service).unwrap().heard(Heard::Nothing);
        }
        assert_eq!(breaker.services().len(), KEPT);
    }
}

//! The call settings as they were on an earlier day, over those of today.
//!
//! What people wrote goes back: what is said, the outcomes, the scenarios, the queues, the
//! scorecard, the targets and the way of an incoming call. What was added since stays. What is
//! allowed stays as it is today: who may be called, when and how often, what a caller is told and
//! blocked from, what a scenario may be used for, and whether a queue or a scenario is in use. So an old state starts no call.

use crate::desk::Desk;
use crate::inbound::Inbound;
use crate::policy::{CallPolicy, PolicyError, refuse};
use crate::queue::Queue;

/// The items of `then`, and after them those of `now` it does not have.
fn joined<T: Clone>(now: &[T], then: &[T], key: impl Fn(&T) -> &str) -> Vec<T> {
    let since = now
        .iter()
        .filter(|n| !then.iter().any(|t| key(t) == key(n)));
    then.iter().chain(since).cloned().collect()
}

impl CallPolicy {
    /// This policy with what people wrote as `then` has it.
    pub fn put_back(&self, then: &CallPolicy) -> Result<CallPolicy, PolicyError> {
        let (now, then) = (self.clone(), then.clone());
        let policy = CallPolicy {
            greeting_inbound: then.greeting_inbound,
            voicemail_text: then.voicemail_text,
            closing: then.closing,
            holding_default: then.holding_default,
            phrases: then.phrases,
            csat_question: then.csat_question,
            targets: then.targets,
            desk: self.desk.put_back(&then.desk)?,
            ..now
        };
        policy.validate()?;
        Ok(policy)
    }
}

impl Desk {
    fn put_back(&self, then: &Desk) -> Result<Desk, PolicyError> {
        let mut desk = self.clone();
        desk.outcomes = joined(&self.outcomes, &then.outcomes, |o| &o.key);
        for outcome in &mut desk.outcomes {
            // What an outcome stands for decides who is called again.
            if let Some(now) = self.outcome(&outcome.key) {
                outcome.base = now.base;
            }
        }
        desk.topics = joined(&self.topics, &then.topics, |t| t);
        desk.scorecard = joined(&self.scorecard, &then.scorecard, |c| &c.key);
        for scenario in &then.scenarios {
            let mut scenario = scenario.clone();
            let now = self.scenario(&scenario.key);
            scenario.active = now.is_some_and(|s| s.active);
            if let Some(now) = now {
                scenario.purpose = now.purpose;
            }
            desk.put_scenario(scenario)
                .map_err(|e| refuse("desk", e.reason))?;
        }
        for then in &then.queues {
            let queue = match desk.queues.iter_mut().find(|q| q.key == then.key) {
                Some(now) => now,
                None => {
                    desk.queues.push(Queue {
                        active: false,
                        ..then.clone()
                    });
                    continue;
                }
            };
            queue.name = then.name.clone();
            queue.scenario = then.scenario.clone();
            queue.skill = then.skill.clone();
            queue.priority = then.priority;
        }
        desk.inbound = Inbound {
            active: self.inbound.active,
            blocked: self.inbound.blocked.clone(),
            scenario: self.inbound.scenario.clone(),
            ..then.inbound.clone()
        };
        Ok(desk)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn policy(desk: serde_json::Value, rest: serde_json::Value) -> CallPolicy {
        let mut all = rest;
        all["desk"] = desk;
        serde_json::from_value(all).unwrap()
    }

    fn scenario(goal: &str, version: u32, active: bool) -> serde_json::Value {
        json!({"key": "offer", "name": "Offer", "version": version, "language": "en",
            "goal": goal, "active": active})
    }

    fn queue(name: &str, attempts: u8, active: bool) -> serde_json::Value {
        json!({"key": "cold", "name": name, "purpose": "service", "max_attempts": attempts,
            "active": active})
    }

    #[test]
    fn what_was_written_goes_back_and_what_was_added_stays() {
        let then = policy(
            json!({"scenarios": [scenario("Sell", 1, true)], "topics": ["price"]}),
            json!({"greeting_inbound": "Hello"}),
        );
        let now = policy(
            json!({"scenarios": [scenario("Spoiled", 2, true)], "topics": ["new"]}),
            json!({"greeting_inbound": "Spoiled"}),
        );
        let back = now.put_back(&then).unwrap();
        assert_eq!(back.greeting_inbound, "Hello");
        assert_eq!(back.desk.topics, ["price", "new"]);
        // A call made by version 2 keeps what version 2 said.
        let s = back.desk.scenario("offer").unwrap();
        assert_eq!((s.goal.as_str(), s.version), ("Sell", 3));
        assert_eq!(back.put_back(&back).unwrap(), back);
    }

    #[test]
    fn nothing_that_was_closed_or_forbidden_opens_again() {
        let then = policy(
            json!({"scenarios": [scenario("Sell", 1, true)], "queues": [queue("Cold", 9, true)],
                "inbound": {"active": true, "blocked": [], "tz": "Europe/Berlin"}}),
            json!({"business_lines": true, "disclose_assistant": false, "attempt_cap": 0,
                "callee_from": 0, "callee_to": 24, "recording_announcement": "Recorded",
                "recording_days": 700, "max_duration_s": 900, "languages": ["tr", "en"]}),
        );
        let now = policy(
            json!({"scenarios": [scenario("Sell", 1, false)], "queues": [queue("Spoiled", 2, false)],
                "inbound": {"active": false, "blocked": ["+905*"], "tz": "UTC"}}),
            json!({}),
        );
        let back = now.put_back(&then).unwrap();
        let mut want = now.clone();
        want.desk.queues[0].name = "Cold".into();
        want.desk.inbound.tz = "Europe/Berlin".into();
        assert_eq!(back, want);
        // One that is not there any more comes back at rest.
        let back = policy(json!({}), json!({})).put_back(&then).unwrap();
        assert!(!back.desk.queues[0].active && !back.desk.scenarios[0].active);
    }

    #[test]
    fn a_scenario_kept_to_one_purpose_since_stays_kept_to_it() {
        let then = policy(json!({"scenarios": [scenario("Sell", 1, true)]}), json!({}));
        let mut kept = scenario("Spoiled", 2, true);
        kept["purpose"] = json!("service");
        let now = policy(json!({ "scenarios": [kept] }), json!({}));
        let back = now.put_back(&then).unwrap();
        let s = back.desk.scenario("offer").unwrap();
        assert_eq!(
            (s.goal.as_str(), s.purpose),
            ("Sell", now.desk.scenarios[0].purpose)
        );
        assert!(s.purpose.is_some());
    }

    #[test]
    fn settings_that_do_not_fit_today_are_refused() {
        let many = |from: u32| {
            let topics: Vec<String> = (from..from + 40).map(|n| format!("t{n}")).collect();
            policy(json!({ "topics": topics }), json!({}))
        };
        assert!(many(0).put_back(&many(100)).is_err());
    }
}

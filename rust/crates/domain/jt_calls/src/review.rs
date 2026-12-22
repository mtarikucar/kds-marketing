//! The quality card: the points a workspace's calls are judged by, and the review of one call
//! against them. A review keeps the points as they were when the call was judged, so a card
//! changed later does not change an old score. A point missed is told to whoever held the call: a
//! review with one is refused without a coaching note.
//!
//! Nothing here is a business's: the card starts empty, and until it has a point no call is
//! judged.

use std::collections::BTreeMap;

use jt_ledger::Actor;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::desk::{DeskError, is_key};

pub const MAX_CRITERIA: usize = 20;
const MAX_WEIGHT: u8 = 100;
const MAX_LABEL_CHARS: usize = 120;
const MAX_NOTE_CHARS: usize = 2000;

/// A point of the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Criterion {
    pub key: String,
    pub label: String,
    /// How much it counts beside the others, 1 to 100.
    pub weight: u8,
    /// A call that misses it scores 0, whatever else it did well.
    #[serde(default)]
    pub critical: bool,
}

/// How a call did on a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Met,
    Partly,
    Missed,
    /// The point did not come up on the call: it counts neither way.
    NotApplicable,
}

impl Mark {
    fn value(self) -> Option<u32> {
        match self {
            Mark::Met => Some(100),
            Mark::Partly => Some(50),
            Mark::Missed => Some(0),
            Mark::NotApplicable => None,
        }
    }
}

/// A point of the card, as it was when the call was judged, with the call's mark on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marked {
    pub key: String,
    pub label: String,
    pub weight: u8,
    #[serde(default)]
    pub critical: bool,
    pub mark: Mark,
}

/// The review of a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub marks: Vec<Marked>,
    /// 0 to 100.
    pub score: u8,
    /// What whoever held the call is told. Erased with the person.
    #[serde(default)]
    pub note: String,
    /// The worker who held the call, when one is known.
    #[serde(default)]
    pub worker: Option<String>,
    pub by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

fn refuse(field: impl Into<String>, reason: &'static str) -> DeskError {
    DeskError {
        field: field.into(),
        reason,
    }
}

fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= max
        && !s.chars().any(char::is_control)
}

/// Whether `card` is one calls can be judged by (an empty one is: nothing is judged).
pub fn validate_card(card: &[Criterion]) -> Result<(), DeskError> {
    if card.len() > MAX_CRITERIA {
        return Err(refuse("scorecard", "too_many"));
    }
    for (i, c) in card.iter().enumerate() {
        let at = |field: &str| format!("scorecard.{i}.{field}");
        if !is_key(&c.key) {
            return Err(refuse(at("key"), "bad_key"));
        }
        if card[..i].iter().any(|other| other.key == c.key) {
            return Err(refuse(at("key"), "duplicate_key"));
        }
        if !text(&c.label, MAX_LABEL_CHARS) {
            return Err(refuse(at("label"), "bad_label"));
        }
        if !(1..=MAX_WEIGHT).contains(&c.weight) {
            return Err(refuse(at("weight"), "bad_weight"));
        }
    }
    Ok(())
}

/// The review `marks` make on `card`: every point of the card marked and no other
/// (`unmarked`, `unknown_criterion`), at least one that came up (`nothing_marked`), and a note
/// when a point was missed (`note_required`). The score is the weighted mean of the points that
/// came up (met 100, partly 50, missed 0), and 0 when a critical one was missed.
pub fn review(
    card: &[Criterion],
    marks: &BTreeMap<String, Mark>,
    note: &str,
    worker: Option<String>,
    by: Actor,
    at: OffsetDateTime,
) -> Result<Review, DeskError> {
    if card.is_empty() {
        return Err(refuse("marks", "no_scorecard"));
    }
    if let Some(unknown) = marks.keys().find(|k| !card.iter().any(|c| &c.key == *k)) {
        return Err(refuse(format!("marks.{unknown}"), "unknown_criterion"));
    }
    let mut kept = vec![];
    let (mut sum, mut weights, mut missed, mut failed) = (0u32, 0u32, false, false);
    for c in card {
        let mark = *marks
            .get(&c.key)
            .ok_or_else(|| refuse(format!("marks.{}", c.key), "unmarked"))?;
        if let Some(value) = mark.value() {
            sum += value * u32::from(c.weight);
            weights += u32::from(c.weight);
        }
        missed |= mark == Mark::Missed;
        failed |= mark == Mark::Missed && c.critical;
        kept.push(Marked {
            key: c.key.clone(),
            label: c.label.clone(),
            weight: c.weight,
            critical: c.critical,
            mark,
        });
    }
    if weights == 0 {
        return Err(refuse("marks", "nothing_marked"));
    }
    let note = note.trim();
    if note.is_empty() && missed {
        return Err(refuse("note", "note_required"));
    }
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(refuse("note", "bad_text"));
    }
    let mean = u8::try_from((sum + weights / 2) / weights).unwrap_or(100);
    Ok(Review {
        marks: kept,
        score: if failed { 0 } else { mean },
        note: note.to_owned(),
        worker,
        by,
        at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Vec<Criterion> {
        [
            ("greeting", 1, false),
            ("need", 3, false),
            ("consent", 1, true),
        ]
        .map(|(key, weight, critical)| Criterion {
            key: key.into(),
            label: key.into(),
            weight,
            critical,
        })
        .to_vec()
    }

    fn judged(marks: &[(&str, Mark)], note: &str) -> Result<Review, DeskError> {
        let marks = marks.iter().map(|(k, m)| ((*k).to_owned(), *m)).collect();
        let by = Actor::System {
            component: "test".into(),
        };
        review(&card(), &marks, note, None, by, OffsetDateTime::UNIX_EPOCH)
    }

    #[test]
    fn a_score_is_the_weighted_mean_of_the_points_that_came_up() {
        use Mark::{Met, Missed, NotApplicable, Partly};
        let score = |marks: [Mark; 3]| {
            judged(
                &[
                    ("greeting", marks[0]),
                    ("need", marks[1]),
                    ("consent", marks[2]),
                ],
                "listen longer",
            )
            .map(|r| r.score)
        };
        assert_eq!(score([Met, Met, Met]), Ok(100));
        assert_eq!(score([Met, Partly, Met]), Ok(70));
        assert_eq!(score([Missed, Met, NotApplicable]), Ok(75));
        // A critical point missed is a failed call.
        assert_eq!(score([Met, Met, Missed]), Ok(0));
        assert_eq!(
            score([NotApplicable; 3]).map_err(|e| e.reason),
            Err("nothing_marked")
        );
    }

    #[test]
    fn a_review_marks_the_whole_card_and_tells_what_was_missed() {
        use Mark::{Met, Missed};
        let reason = |r: Result<Review, DeskError>| r.map(|_| ()).map_err(|e| (e.field, e.reason));
        assert_eq!(
            reason(judged(&[("greeting", Met), ("need", Met)], "")),
            Err(("marks.consent".into(), "unmarked"))
        );
        assert_eq!(
            reason(judged(&[("other", Met)], "")),
            Err(("marks.other".into(), "unknown_criterion"))
        );
        let marks = [("greeting", Missed), ("need", Met), ("consent", Met)];
        assert_eq!(
            reason(judged(&marks, " ")),
            Err(("note".into(), "note_required"))
        );
        assert_eq!(
            judged(&marks, " say your name ").unwrap().note,
            "say your name"
        );
    }

    #[test]
    fn a_card_names_each_point_once_and_weighs_it() {
        let reason = |card: &[Criterion]| validate_card(card).map_err(|e| (e.field, e.reason));
        assert_eq!(reason(&card()), Ok(()));
        let mut twice = card();
        twice[2].key = "need".into();
        assert_eq!(
            reason(&twice),
            Err(("scorecard.2.key".into(), "duplicate_key"))
        );
        let mut light = card();
        light[0].weight = 0;
        assert_eq!(
            reason(&light),
            Err(("scorecard.0.weight".into(), "bad_weight"))
        );
    }
}

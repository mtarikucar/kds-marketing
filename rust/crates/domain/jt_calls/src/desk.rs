//! The call desk: what a workspace's calls are run by besides the policy's sentences and limits.
//! Its own list of outcomes (each one of the built-in classes, so every measure still reads
//! them), the topics a call is tagged with, and its scenarios: a script with the fields a call
//! made by it must come back with. A scenario's version rises with every change of its content,
//! and a call keeps the key, the version and the fields it was placed with, so an old call still
//! says which script it followed.
//!
//! Nothing here is a business's or a country's: the lists start empty, and a workspace without an
//! outcome list ends its calls with the built-in outcomes as before.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::plan::is_language_code;
use crate::session::{CallOutcome, CallPurpose};

pub const MAX_OUTCOMES: usize = 30;
pub const MAX_TOPICS: usize = 50;
pub const MAX_SCENARIOS: usize = 50;
pub const MAX_FIELDS: usize = 20;
pub const MAX_OPTIONS: usize = 12;
pub const MAX_GUIDE_LINES: usize = 12;
const MAX_KEY_CHARS: usize = 40;
const MAX_LABEL_CHARS: usize = 60;
const MAX_TEXT_CHARS: usize = 300;
const MAX_FIELD_TEXT_CHARS: usize = 500;

/// One of the workspace's outcomes: its own name for one of the built-in classes, and what a
/// call ended with it must bring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeDef {
    pub key: String,
    pub label: String,
    /// The built-in class: what the journey, the opt-out and the measures read.
    pub base: CallOutcome,
    /// A call ended with this outcome is refused without a summary.
    #[serde(default)]
    pub note_required: bool,
    /// A call ended with this outcome is refused without a follow-up task.
    #[serde(default)]
    pub follow_up_required: bool,
}

/// What a scenario's field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    YesNo,
    /// One of the field's `options`.
    Choice,
    /// A calendar day, `YYYY-MM-DD`.
    Date,
}

/// A field a call made by the scenario comes back with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldDef {
    pub key: String,
    pub label: String,
    pub kind: FieldKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Asked of a call that reached the person; a call that reached nobody owes no field.
    #[serde(default)]
    pub required: bool,
}

/// A script: what the call is for, what is said, and what is brought back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub key: String,
    pub name: String,
    /// Kept by the core: 1 at first, one more with every change of the content.
    #[serde(default)]
    pub version: u32,
    /// The only purpose the scenario may be used for; any when left out.
    #[serde(default)]
    pub purpose: Option<CallPurpose>,
    pub language: String,
    /// What the call opens with (after the workspace's own opening). May be empty.
    #[serde(default)]
    pub opening: String,
    pub goal: String,
    /// The points to cover, in order.
    #[serde(default)]
    pub guide: Vec<String>,
    /// Empty: the policy's closing.
    #[serde(default)]
    pub closing: String,
    #[serde(default)]
    pub fields: Vec<FieldDef>,
    /// The outcome keys a call made by it may end with; every outcome when empty.
    #[serde(default)]
    pub outcomes: Vec<String>,
    /// A retired scenario places no new call; calls made by it keep it.
    #[serde(default = "yes")]
    pub active: bool,
}

fn yes() -> bool {
    true
}

impl Scenario {
    /// Whether `other` says the same thing (everything but the version and whether it is active).
    pub fn same_content(&self, other: &Scenario) -> bool {
        let strip = |s: &Scenario| Scenario {
            version: 0,
            active: true,
            ..s.clone()
        };
        strip(self) == strip(other)
    }

    /// What a call placed by it keeps.
    pub fn reference(&self) -> ScenarioRef {
        ScenarioRef {
            key: self.key.clone(),
            version: self.version,
            fields: self.fields.clone(),
            outcomes: self.outcomes.clone(),
        }
    }
}

/// The scenario a call was placed with, as it was then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioRef {
    pub key: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<String>,
}

/// The workspace's call desk.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desk {
    pub outcomes: Vec<OutcomeDef>,
    pub topics: Vec<String>,
    pub scenarios: Vec<Scenario>,
    /// The lists of people to call (their items are rows of their own).
    pub queues: Vec<crate::queue::Queue>,
    /// What happens to a call that comes in.
    pub inbound: crate::inbound::Inbound,
    /// The points a call is judged by.
    pub scorecard: Vec<crate::review::Criterion>,
    /// The way to a phone line the workspace is on, until the line stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<crate::line::LineSetup>,
}

/// Why a desk, or a call's fields, are refused: `field` is the dotted path, `reason` a stable key.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{field}: {reason}")]
pub struct DeskError {
    pub field: String,
    pub reason: &'static str,
}

fn refuse(field: impl Into<String>, reason: &'static str) -> DeskError {
    DeskError {
        field: field.into(),
        reason,
    }
}

/// A key: lower-case letters, digits and `_`, starting with a letter, at most 40 characters.
pub fn is_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && key.len() <= MAX_KEY_CHARS
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn label(text: &str, max: usize) -> bool {
    let n = text.trim().chars().count();
    n >= 1 && n <= max && text.trim() == text && !text.chars().any(char::is_control)
}

fn unique<'a>(keys: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    keys.into_iter().all(|k| seen.insert(k))
}

impl OutcomeDef {
    fn validate(&self, at: &str) -> Result<(), DeskError> {
        if !is_key(&self.key) {
            return Err(refuse(format!("{at}.key"), "bad_key"));
        }
        if !label(&self.label, MAX_LABEL_CHARS) {
            return Err(refuse(format!("{at}.label"), "bad_label"));
        }
        Ok(())
    }
}

impl FieldDef {
    fn validate(&self, at: &str) -> Result<(), DeskError> {
        if !is_key(&self.key) {
            return Err(refuse(format!("{at}.key"), "bad_key"));
        }
        if !label(&self.label, MAX_LABEL_CHARS) {
            return Err(refuse(format!("{at}.label"), "bad_label"));
        }
        match self.kind {
            FieldKind::Choice => {
                if self.options.is_empty()
                    || self.options.len() > MAX_OPTIONS
                    || !self.options.iter().all(|o| label(o, MAX_LABEL_CHARS))
                    || !unique(self.options.iter().map(String::as_str))
                {
                    return Err(refuse(format!("{at}.options"), "bad_options"));
                }
            }
            _ if !self.options.is_empty() => {
                return Err(refuse(format!("{at}.options"), "options_without_choice"));
            }
            _ => {}
        }
        Ok(())
    }
}

impl Scenario {
    /// The scenario's own shape (its outcome keys are checked against the desk's list by
    /// [`Desk::validate`]).
    pub fn validate(&self, at: &str) -> Result<(), DeskError> {
        if !is_key(&self.key) {
            return Err(refuse(format!("{at}.key"), "bad_key"));
        }
        if !label(&self.name, MAX_LABEL_CHARS) {
            return Err(refuse(format!("{at}.name"), "bad_label"));
        }
        if !is_language_code(&self.language) {
            return Err(refuse(format!("{at}.language"), "bad_language"));
        }
        if !self.opening.is_empty() && !label(&self.opening, MAX_TEXT_CHARS) {
            return Err(refuse(format!("{at}.opening"), "bad_text"));
        }
        if !label(&self.goal, MAX_TEXT_CHARS) {
            return Err(refuse(format!("{at}.goal"), "bad_text"));
        }
        if !self.closing.is_empty() && !label(&self.closing, MAX_TEXT_CHARS) {
            return Err(refuse(format!("{at}.closing"), "bad_text"));
        }
        if self.guide.len() > MAX_GUIDE_LINES
            || !self.guide.iter().all(|g| label(g, MAX_TEXT_CHARS))
        {
            return Err(refuse(format!("{at}.guide"), "bad_guide"));
        }
        if self.fields.len() > MAX_FIELDS {
            return Err(refuse(format!("{at}.fields"), "too_many"));
        }
        if !unique(self.fields.iter().map(|f| f.key.as_str())) {
            return Err(refuse(format!("{at}.fields"), "duplicate_key"));
        }
        for (i, f) in self.fields.iter().enumerate() {
            f.validate(&format!("{at}.fields.{i}"))?;
        }
        if !unique(self.outcomes.iter().map(String::as_str)) {
            return Err(refuse(format!("{at}.outcomes"), "duplicate_key"));
        }
        Ok(())
    }
}

impl Desk {
    pub fn outcome(&self, key: &str) -> Option<&OutcomeDef> {
        self.outcomes.iter().find(|o| o.key == key)
    }

    pub fn scenario(&self, key: &str) -> Option<&Scenario> {
        self.scenarios.iter().find(|s| s.key == key)
    }

    pub fn validate(&self) -> Result<(), DeskError> {
        if self.outcomes.len() > MAX_OUTCOMES {
            return Err(refuse("outcomes", "too_many"));
        }
        if !unique(self.outcomes.iter().map(|o| o.key.as_str())) {
            return Err(refuse("outcomes", "duplicate_key"));
        }
        for (i, o) in self.outcomes.iter().enumerate() {
            o.validate(&format!("outcomes.{i}"))?;
        }
        if self.topics.len() > MAX_TOPICS
            || !self.topics.iter().all(|t| label(t, MAX_LABEL_CHARS))
            || !unique(self.topics.iter().map(String::as_str))
        {
            return Err(refuse("topics", "bad_topics"));
        }
        if self.scenarios.len() > MAX_SCENARIOS {
            return Err(refuse("scenarios", "too_many"));
        }
        if !unique(self.scenarios.iter().map(|s| s.key.as_str())) {
            return Err(refuse("scenarios", "duplicate_key"));
        }
        for (i, s) in self.scenarios.iter().enumerate() {
            let at = format!("scenarios.{i}");
            s.validate(&at)?;
            // A live scenario names only outcomes the list has; a retired one keeps what it had.
            if s.active && s.outcomes.iter().any(|k| self.outcome(k).is_none()) {
                return Err(refuse(format!("{at}.outcomes"), "unknown_outcome"));
            }
        }
        if self.queues.len() > crate::queue::MAX_QUEUES {
            return Err(refuse("queues", "too_many"));
        }
        if !unique(self.queues.iter().map(|q| q.key.as_str())) {
            return Err(refuse("queues", "duplicate_key"));
        }
        for (i, q) in self.queues.iter().enumerate() {
            let at = format!("queues.{i}");
            q.validate(&at)?;
            // A live queue follows a scenario the desk has, one that may be used for its purpose.
            if let (true, Some(key)) = (q.active, &q.scenario) {
                let scenario = self
                    .scenario(key)
                    .ok_or_else(|| refuse(format!("{at}.scenario"), "unknown_scenario"))?;
                if scenario.purpose.is_some_and(|p| p != q.purpose) {
                    return Err(refuse(format!("{at}.scenario"), "scenario_purpose"));
                }
            }
        }
        crate::review::validate_card(&self.scorecard)?;
        self.inbound.validate("inbound")?;
        // A caller who reached nobody is put on a queue the desk has.
        if let Some(key) = &self.inbound.missed_queue
            && self.queue(key).is_none()
        {
            return Err(refuse("inbound.missed_queue", "unknown_queue"));
        }
        if let Some(key) = &self.inbound.scenario
            && self.scenario(key).is_none()
        {
            return Err(refuse("inbound.scenario", "unknown_scenario"));
        }
        Ok(())
    }

    pub fn queue(&self, key: &str) -> Option<&crate::queue::Queue> {
        self.queues.iter().find(|q| q.key == key)
    }

    /// Puts `queue` in by its key (a new key is added, a known one replaced); the desk is
    /// validated as a whole.
    pub fn put_queue(&mut self, queue: crate::queue::Queue) -> Result<(), DeskError> {
        match self.queues.iter_mut().find(|q| q.key == queue.key) {
            Some(stored) => *stored = queue,
            None => self.queues.push(queue),
        }
        self.validate()
    }

    /// Puts `scenario` in: a new key enters at version 1; a known key whose content changed gets
    /// the next version; one whose content is the same keeps its version (only `active` may have
    /// changed). Returns the stored scenario; the desk is validated as a whole.
    pub fn put_scenario(&mut self, mut scenario: Scenario) -> Result<Scenario, DeskError> {
        match self.scenarios.iter_mut().find(|s| s.key == scenario.key) {
            Some(stored) => {
                scenario.version = if stored.same_content(&scenario) {
                    stored.version
                } else {
                    stored.version + 1
                };
                *stored = scenario.clone();
            }
            None => {
                scenario.version = 1;
                self.scenarios.push(scenario.clone());
            }
        }
        self.validate()?;
        Ok(scenario)
    }
}

/// The fields a call brings back, against the ones its scenario asks for: a key the scenario does
/// not have is refused, so is a value of another kind, and, when the call `reached` the person, a
/// required field left out. Text is trimmed; an empty text counts as left out. Returns the fields
/// as they are stored.
pub fn check_fields(
    defs: &[FieldDef],
    given: &Map<String, Value>,
    reached: bool,
) -> Result<Map<String, Value>, DeskError> {
    if let Some(unknown) = given.keys().find(|k| !defs.iter().any(|d| &d.key == *k)) {
        return Err(refuse(format!("fields.{unknown}"), "unknown_field"));
    }
    let mut kept = Map::new();
    for def in defs {
        let at = || format!("fields.{}", def.key);
        let value = match given.get(&def.key) {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(v) => Some(v),
        };
        let Some(value) = value else {
            if def.required && reached {
                return Err(refuse(at(), "required"));
            }
            continue;
        };
        let stored = match (def.kind, value) {
            (FieldKind::Text, Value::String(s))
                if s.trim().chars().count() <= MAX_FIELD_TEXT_CHARS =>
            {
                Value::String(s.trim().to_owned())
            }
            (FieldKind::Number, Value::Number(n)) => Value::Number(n.clone()),
            (FieldKind::YesNo, Value::Bool(b)) => Value::Bool(*b),
            (FieldKind::Choice, Value::String(s)) if def.options.iter().any(|o| o == s) => {
                Value::String(s.clone())
            }
            (FieldKind::Date, Value::String(s)) if is_day(s) => Value::String(s.clone()),
            _ => return Err(refuse(at(), "wrong_kind")),
        };
        kept.insert(def.key.clone(), stored);
    }
    Ok(kept)
}

/// `YYYY-MM-DD`, a day the calendar has.
fn is_day(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let [y, m, d] = parts.as_slice() else {
        return false;
    };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i32>(), m.parse::<u8>(), d.parse::<u8>()) else {
        return false;
    };
    time::Month::try_from(m)
        .ok()
        .is_some_and(|m| time::Date::from_calendar_date(y, m, d).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scenario(key: &str) -> Scenario {
        Scenario {
            key: key.into(),
            name: "Renewal".into(),
            version: 0,
            purpose: None,
            language: "en".into(),
            opening: String::new(),
            goal: "Ask whether they renew".into(),
            guide: vec!["Thank them".into()],
            closing: String::new(),
            fields: vec![
                FieldDef {
                    key: "renews".into(),
                    label: "Renews".into(),
                    kind: FieldKind::YesNo,
                    options: vec![],
                    required: true,
                },
                FieldDef {
                    key: "plan".into(),
                    label: "Plan".into(),
                    kind: FieldKind::Choice,
                    options: vec!["Small".into(), "Large".into()],
                    required: false,
                },
                FieldDef {
                    key: "day".into(),
                    label: "Day".into(),
                    kind: FieldKind::Date,
                    options: vec![],
                    required: false,
                },
            ],
            outcomes: vec![],
            active: true,
        }
    }

    #[test]
    fn a_scenarios_version_rises_only_when_its_content_changes() {
        let mut desk = Desk::default();
        assert_eq!(desk.put_scenario(scenario("renewal")).unwrap().version, 1);
        assert_eq!(desk.put_scenario(scenario("renewal")).unwrap().version, 1);
        let retired = Scenario {
            active: false,
            ..scenario("renewal")
        };
        assert_eq!(desk.put_scenario(retired).unwrap().version, 1);
        let changed = Scenario {
            goal: "Ask whether they renew this month".into(),
            ..scenario("renewal")
        };
        assert_eq!(desk.put_scenario(changed).unwrap().version, 2);
        assert_eq!(desk.scenarios.len(), 1);
    }

    #[test]
    fn a_desk_refuses_what_it_cannot_run() {
        let mut desk = Desk::default();
        let unknown = Scenario {
            outcomes: vec!["sold".into()],
            ..scenario("renewal")
        };
        assert_eq!(
            desk.clone().put_scenario(unknown.clone()).unwrap_err(),
            refuse("scenarios.0.outcomes", "unknown_outcome")
        );
        desk.outcomes.push(OutcomeDef {
            key: "sold".into(),
            label: "Sold".into(),
            base: CallOutcome::Connected,
            note_required: false,
            follow_up_required: false,
        });
        assert!(desk.put_scenario(unknown).is_ok());
        let bad = Scenario {
            key: "Bad Key".into(),
            ..scenario("x")
        };
        assert_eq!(
            desk.clone().put_scenario(bad).unwrap_err().reason,
            "bad_key"
        );
        desk.topics = vec!["Price".into(), "Price".into()];
        assert_eq!(desk.validate().unwrap_err(), refuse("topics", "bad_topics"));
    }

    #[test]
    fn a_calls_fields_are_checked_against_its_scenario() {
        let defs = scenario("renewal").fields;
        let map = |v: Value| v.as_object().cloned().unwrap();
        // Reached: the required field is owed; not reached: nothing is.
        assert_eq!(
            check_fields(&defs, &Map::new(), true).unwrap_err(),
            refuse("fields.renews", "required")
        );
        assert_eq!(check_fields(&defs, &Map::new(), false).unwrap(), Map::new());
        let kept = check_fields(
            &defs,
            &map(json!({"renews": true, "plan": "Large", "day": "2027-02-28"})),
            true,
        )
        .unwrap();
        assert_eq!(
            Value::Object(kept),
            json!({"renews": true, "plan": "Large", "day": "2027-02-28"})
        );
        for (body, field, reason) in [
            (json!({"renews": "yes"}), "fields.renews", "wrong_kind"),
            (
                json!({"renews": true, "plan": "Huge"}),
                "fields.plan",
                "wrong_kind",
            ),
            (
                json!({"renews": true, "day": "2027-02-30"}),
                "fields.day",
                "wrong_kind",
            ),
            (
                json!({"renews": true, "colour": "red"}),
                "fields.colour",
                "unknown_field",
            ),
        ] {
            assert_eq!(
                check_fields(&defs, &map(body), true).unwrap_err(),
                refuse(field, reason)
            );
        }
    }
}

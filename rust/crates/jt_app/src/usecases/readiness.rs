//! What stands between a module and its first real use, one [`Check`] at a time. Each module says
//! its own checks (the phone calls' are `calls::line`); the panel draws every module's the same
//! way (a light, the value found, one button that repairs it), and agents read the same answer.

use serde::Serialize;

/// How one check stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Ok,
    /// Not there yet: the person has to give or do it.
    Missing,
    /// Was there and broke.
    Failing,
    /// Nobody can tell yet.
    Unknown,
}

/// What repairs a check: an `action` the screen knows, and the provider's page when the repair is
/// made there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fix {
    pub action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<&'static str>,
}

/// One thing a module needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    pub key: &'static str,
    pub state: CheckState,
    /// Whether the module cannot be used while this is not `ok` or `unknown`.
    pub blocks: bool,
    /// What was found, in the words a person reads (a number, a balance).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
}

impl Check {
    pub fn new(key: &'static str, state: CheckState, blocks: bool) -> Self {
        Check {
            key,
            state,
            blocks,
            value: None,
            fix: None,
        }
    }

    pub fn value(mut self, value: impl Into<Option<String>>) -> Self {
        self.value = value.into();
        self
    }

    /// The repair, kept only while there is something to repair.
    pub fn fix(mut self, action: &'static str, url: Option<&'static str>) -> Self {
        if self.state != CheckState::Ok {
            self.fix = Some(Fix { action, url });
        }
        self
    }

    pub fn stops(&self) -> bool {
        self.blocks && matches!(self.state, CheckState::Missing | CheckState::Failing)
    }
}

/// Whether nothing among `checks` stops the module.
pub fn ready(checks: &[Check]) -> bool {
    !checks.iter().any(Check::stops)
}

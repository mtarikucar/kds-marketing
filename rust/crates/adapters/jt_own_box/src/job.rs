//! What goes in and out of the closed box: one job, the questions its code asks meanwhile, one
//! answer. Lines of JSON; the records follow their line as bytes.

use std::time::Duration;

use crate::{Module, Step};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most records a workspace's modules may keep, as a file.
pub const MAX_DATA: usize = 20 << 20;
/// The most that is said in one line: a question, or an answer without the records.
pub const MAX_LINE: usize = 4 << 20;
/// How long one run of a module's code may take; what it waits for Jeeta is not counted.
pub const TIME: Duration = Duration::from_secs(5);
/// How long everything one job does may take.
pub const JOB: Duration = Duration::from_secs(60);
/// How many times one run may ask Jeeta, and how long the answers may take together.
pub const ASKS: usize = 60;
pub const ASKING: Duration = Duration::from_secs(60);

#[derive(Debug, Serialize, Deserialize)]
pub struct Job {
    /// How many bytes of records follow; none for records nobody has written yet.
    pub data: usize,
    pub modules: Vec<Module>,
    pub work: Work,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    /// One operation of `runner.js`. What it writes comes back only with `keep`.
    Op { op: String, args: Value, keep: bool },
    /// Every test, each over the records as they are and leaving nothing in them.
    Tests { now: String },
    /// What the tests of module `key` are worth: each over the records as they are, and then all of
    /// them again for every part of the module left out.
    Weigh { key: String, now: String },
    /// The steps of each module that have not run: how the tables were, and how they are after.
    Prepare { steps: Vec<(String, Vec<Step>)> },
    /// Whether the box is closed; the reason when it is not.
    Check,
}

impl Work {
    /// How long the box may take over it before it is ended from outside: loading and closing in
    /// take a moment beside the code's own time.
    pub fn most(&self) -> Duration {
        match self {
            Work::Op { .. } | Work::Check => TIME * 2,
            Work::Tests { .. } | Work::Weigh { .. } | Work::Prepare { .. } => JOB,
        }
    }
}

/// One table: its name, its columns and how many rows it has.
pub type Table = (String, Vec<String>, i64);

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Prepared {
    pub before: Vec<Table>,
    pub after: Vec<Table>,
    /// The tables whose old rows are not all there as they were, and how many are not.
    pub changed: Vec<(String, usize)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Tested {
    /// The module of every test there is.
    pub of: Vec<String>,
    /// Those that did not hold, with why.
    pub bad: Vec<String>,
}

/// What a module's tests are worth.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Weighed {
    /// The name of every test there is.
    pub tests: Vec<String>,
    /// Those that did not hold, with why; nothing else is known then.
    pub bad: Vec<String>,
    /// The parts (`functions.add`, `watch.late`) that can be left out with every test still holding.
    pub unnoticed: Vec<String>,
    /// The parts there was no time left for.
    pub untried: Vec<String>,
    /// The Jeeta tools the tests made its code ask for.
    pub asked: Vec<String>,
    /// How long the slowest test took.
    pub slowest_ms: u64,
}

/// A line from the box.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Say {
    /// The code asks Jeeta; the answer is one line, a `Result<Value, String>`.
    Ask {
        module: String,
        tool: String,
        args: Value,
    },
    /// The end. `data`: how many bytes of changed records follow.
    Done {
        out: Result<Value, String>,
        data: Option<usize>,
    },
}

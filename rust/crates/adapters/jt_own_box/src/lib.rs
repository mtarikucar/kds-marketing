//! The closed box a business's own code runs in (ADR 0004): a program that takes one [`job`] and
//! the records it is about, runs the code over them and answers with what came of it. It is a
//! function of bytes and knows nothing of Jeeta, so the same box runs beside the server
//! (`jeeta own-box`, closed in by [`cage`]) and, as WebAssembly, at Cloudflare (ADR 0006).

mod cage;
mod engine;
pub mod inside;
pub mod job;

use serde::{Deserialize, Serialize};

/// What a line of an error that only the module's author needs begins with.
pub const AT: &str = "\nat ";

/// A module's code and its tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Module {
    pub key: String,
    pub code: String,
    #[serde(default)]
    pub tests: String,
}

/// One change to a module's tables. A step that ran never runs again and never changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub sql: String,
}

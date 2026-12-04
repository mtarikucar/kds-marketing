//! The content studio's provenance (design 2026-11-29 "İçerik üretim stüdyosu" §8,
//! `0058_content_studio`): one row per piece of work at a node of a production (`studio_runs`),
//! who did it, with which tool or model, the cost they declared, what went in and came out. The
//! person's "Nasıl üretildi" reads them; the ledger keeps the audit (D10). Declared costs are
//! never budget spend (D27).
//!
//! A run is written once `running` and once more to finish it ([`StudioRunRepo::finish_run`]),
//! or once already finished; a finished run never changes again (the table's trigger refuses
//! it) but for a person's erasure, which clears its prompt, settings and summary once
//! ([`StudioRunRepo::redact_runs`]).
//!
//! Contracts every adapter keeps beyond the rules of [`run_row_valid`]:
//! - A run names an area of its workspace; one that names none, or breaks the rules, is
//!   `INTERNAL`; a taken id, or a request key another run of the workspace holds, is `CONFLICT`.
//! - [`StudioRunRepo::finish_run`] writes over a `running` row at `expected_revision` a row of
//!   revision `expected_revision + 1`, keeping its area, node, aspect, step, actor, request key
//!   and start; anything else (a finished row, a revision that moved, a revision that does not
//!   follow it) is `CONFLICT`; an unknown id is `NOT_FOUND`.
//! - The repositories never read a clock: every time comes from the caller. Times are kept to
//!   the microsecond (PostgreSQL's): a fake truncates what it stores.

use async_trait::async_trait;
use jt_studio::edit::{Aspect, JobKind, NodeKey, valid_model_key};
use jt_studio::{FileId, MaterialId, StudioModelId, StudioRunId};
use jt_tenancy::{AgentConnectionId, ApiKeyId, UserId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// The most runs one read ([`StudioRunRepo::runs_of_area`]) returns.
pub const MAX_RUN_PAGE: u32 = 500;
/// The most materials a run names as its inputs, and as its outputs.
pub const MAX_RUN_MATERIALS: usize = 50;
/// The most files a run names as its inputs.
pub const MAX_RUN_FILES: usize = 20;
pub const MAX_TOOL_CHARS: usize = 60;
pub const MAX_PROMPT_CHARS: usize = 2000;
/// The largest `params` object, in bytes of its JSON.
pub const MAX_PARAMS_BYTES: usize = 4096;
pub const MAX_SUMMARY_CHARS: usize = 240;
pub const MAX_ERROR_CODE_CHARS: usize = 60;
pub const MAX_REQUEST_KEY_CHARS: usize = 200;
/// The largest declared cost (and model price), in minor units: a production's sum per currency
/// then always fits a signed 64-bit integer, whatever the number of its runs.
pub const MAX_COST_MINOR: u64 = 1_000_000_000_000;

macro_rules! keyed {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident => $key:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$vdoc])* #[serde(rename = $key)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The stored key.
            pub fn key(self) -> &'static str {
                match self {
                    $($name::$variant => $key),+
                }
            }

            pub fn parse(key: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|v| v.key() == key)
            }
        }
    };
}

keyed!(
    /// Who did the work.
    RunActor {
        Agent => "agent",
        /// A person's own file for a node (`tool: "upload"`).
        Person => "person",
    }
);

keyed!(
    /// Where a run stands.
    RunStatus {
        /// A long job started (the node reads `agent_working`).
        Running => "running",
        Done => "done",
        Failed => "failed",
        /// The node needs nothing (no narration, no cover).
        Skipped => "skipped",
    }
);

impl RunStatus {
    /// Whether the run is over, and so never changes again.
    pub fn finished(self) -> bool {
        self != RunStatus::Running
    }
}

keyed!(
    /// How the agent knows the cost: as charged, or as it estimates it.
    CostBasis {
        Declared => "declared",
        Estimated => "estimated",
    }
);

/// What a run cost, as the agent declares it (§8.1): minor units of an ISO 4217 currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCost {
    pub amount_minor: u64,
    pub currency: String,
    pub basis: CostBasis,
}

/// What a run worked from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunInputs {
    #[serde(default)]
    pub material_ids: Vec<MaterialId>,
    #[serde(default)]
    pub file_ids: Vec<FileId>,
    /// The edit revision it worked from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_revision: Option<u64>,
}

/// What a run made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutputs {
    #[serde(default)]
    pub material_ids: Vec<MaterialId>,
    /// The edit revision it wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_revision: Option<u64>,
}

/// One piece of work at a node (`studio_runs`, §8.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    pub id: StudioRunId,
    pub project_id: Uuid,
    /// The node it worked at: a stage, or a format's branch (`versions`, with `aspect`).
    pub node: NodeKey,
    pub aspect: Option<Aspect>,
    /// The workflow step (1–14), when the work was one's.
    pub step: Option<u8>,
    pub actor: RunActor,
    /// An agent's: its connection and key.
    pub agent_connection_id: Option<AgentConnectionId>,
    pub api_key_id: Option<ApiKeyId>,
    /// A person's.
    pub user_id: Option<UserId>,
    /// `ffmpeg`, `PySceneDetect`, `upload`, …: 1–[`MAX_TOOL_CHARS`] characters.
    pub tool: String,
    /// The declared model it used, by the registry's id and the agent's key for it.
    pub model_id: Option<StudioModelId>,
    pub model_key: Option<String>,
    pub job_kind: Option<JobKind>,
    pub status: RunStatus,
    pub cost: Option<RunCost>,
    /// It used another model than the effective choice (§9.5, D30): said, never refused.
    pub deviation: bool,
    pub inputs: RunInputs,
    pub outputs: RunOutputs,
    pub prompt: Option<String>,
    /// A small object of the job's settings (seed, duration, resolution).
    pub params: Option<Value>,
    /// The maker's one line, in the workspace's language.
    pub summary: Option<String>,
    /// Why a failed run failed: `[a-z0-9_]`, 1–[`MAX_ERROR_CODE_CHARS`].
    pub error_code: Option<String>,
    pub request_key: String,
    pub started_at: OffsetDateTime,
    /// Exactly when it is finished.
    pub finished_at: Option<OffsetDateTime>,
    pub revision: u64,
    /// When a person's erasure cleared its prompt, settings and summary
    /// ([`StudioRunRepo::redact_runs`]); a write of a new row leaves it unset, whatever the
    /// row says.
    pub redacted_at: Option<OffsetDateTime>,
}

/// A text within `max` characters with no control character; `required`: not blank.
fn text_ok(text: &str, max: usize, required: bool) -> bool {
    (!required || !text.trim().is_empty())
        && text.chars().count() <= max
        && !text.chars().any(char::is_control)
}

/// An ISO 4217 code's shape: three capital ASCII letters.
pub fn currency_ok(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())
}

/// Whether `row` keeps the rules of the migration's checks (the adapters refuse one that does
/// not).
pub fn run_row_valid(row: &RunRow) -> bool {
    let node_ok = !matches!(row.node, NodeKey::Publish | NodeKey::Model);
    let actor_ok = match row.actor {
        RunActor::Agent => row.agent_connection_id.is_some() && row.user_id.is_none(),
        RunActor::Person => {
            row.user_id.is_some() && row.agent_connection_id.is_none() && row.api_key_id.is_none()
        }
    };
    let cost_ok = row
        .cost
        .as_ref()
        .is_none_or(|c| currency_ok(&c.currency) && c.amount_minor <= MAX_COST_MINOR);
    let params_ok = row.params.as_ref().is_none_or(|p| {
        p.is_object() && serde_json::to_vec(p).is_ok_and(|b| b.len() <= MAX_PARAMS_BYTES)
    });
    let revision_ok = |r: Option<u64>| r.is_none_or(|r| i64::try_from(r).is_ok());
    node_ok
        && actor_ok
        && cost_ok
        && params_ok
        && row.step.is_none_or(|s| (1..=14).contains(&s))
        && text_ok(&row.tool, MAX_TOOL_CHARS, true)
        && row.model_key.as_deref().is_none_or(valid_model_key)
        && (row.status == RunStatus::Running) == row.finished_at.is_none()
        && row.inputs.material_ids.len() <= MAX_RUN_MATERIALS
        && row.inputs.file_ids.len() <= MAX_RUN_FILES
        && row.outputs.material_ids.len() <= MAX_RUN_MATERIALS
        && revision_ok(row.inputs.edit_revision)
        && revision_ok(row.outputs.edit_revision)
        && row
            .prompt
            .as_deref()
            .is_none_or(|p| p.chars().count() <= MAX_PROMPT_CHARS)
        && row
            .summary
            .as_deref()
            .is_none_or(|s| text_ok(s, MAX_SUMMARY_CHARS, false))
        && row.error_code.as_deref().is_none_or(|e| {
            (1..=MAX_ERROR_CODE_CHARS).contains(&e.len())
                && e.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
        && text_ok(&row.request_key, MAX_REQUEST_KEY_CHARS, true)
        && row.revision > 0
        && i64::try_from(row.revision).is_ok()
}

/// What a production's runs at one node declared in one currency (§8.3): the sum, and whether an
/// estimated cost is in it (`yaklaşık`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunTotal {
    pub node: NodeKey,
    pub currency: String,
    pub amount_minor: u64,
    pub estimated: bool,
}

#[async_trait]
pub trait StudioRunRepo: Send + Sync {
    /// Stores a new run (see the module docs).
    async fn insert_run(&mut self, row: &RunRow) -> Result<(), AppError>;
    async fn run(&mut self, id: StudioRunId) -> Result<Option<RunRow>, AppError>;
    /// The run whose first write carried `request_key`.
    async fn run_by_request_key(&mut self, request_key: &str) -> Result<Option<RunRow>, AppError>;
    /// Finishes a running run (see the module docs).
    async fn finish_run(&mut self, row: &RunRow, expected_revision: u64) -> Result<(), AppError>;
    /// At most `limit` (capped at [`MAX_RUN_PAGE`]) runs of the area `project_id`, newest start
    /// first, then id descending.
    async fn runs_of_area(&mut self, project_id: Uuid, limit: u32)
    -> Result<Vec<RunRow>, AppError>;
    /// The declared costs of the area's runs, summed per node and currency, every attempt
    /// counted, ordered by the node's key, then the currency.
    async fn run_totals(&mut self, project_id: Uuid) -> Result<Vec<RunTotal>, AppError>;
    /// A person's erasure (§8.1): clears the prompt, settings (`params`) and summary of every run
    /// of the area `project_id` not redacted yet, stamping `redacted_at = at`, the one change a
    /// finished run takes. Answers how many runs it redacted.
    async fn redact_runs(&mut self, project_id: Uuid, at: OffsetDateTime) -> Result<u64, AppError>;
    /// The ids among `ids` a run worked from (`inputs.file_ids`), redacted or not: files a
    /// production's record still names (a person's erasure keeps their bytes). Each id at most
    /// once, in no set order.
    async fn referenced_files(&mut self, ids: &[FileId]) -> Result<Vec<FileId>, AppError>;
}

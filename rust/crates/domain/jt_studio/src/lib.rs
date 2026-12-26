//! Growth studio identity, lifecycle and evidence. Pure rules; no provider or database I/O.
//! Stored records are validated before writes. Execution authorization must additionally read
//! the current workspace, capability, policy, brake and spend gates in the application layer.
mod calendar;
mod capture;
mod chain;
mod claims;
pub mod compose;
mod control;
pub mod edit;
mod eligibility;
mod extras;
mod idea;
mod ids;
mod learning;
mod material;
mod measurement;
pub mod media_head;
mod mp4;
mod olay;
mod package;
mod paid;
mod piece;
mod planning;
mod posts;
mod publication;
mod selection;
mod shoot;
mod slot;
mod tiktok;
pub mod time_compat;
mod trend;
mod truth;

pub use calendar::*;
pub use capture::*;
pub use chain::*;
pub use claims::*;
pub use control::*;
pub use eligibility::*;
pub use extras::*;
pub use idea::*;
pub use ids::*;
pub use learning::*;
pub use material::*;
pub use measurement::*;
pub use olay::*;
pub use package::*;
pub use paid::*;
pub use piece::*;
pub use planning::*;
pub use posts::*;
pub use publication::*;
pub use selection::*;
pub use shoot::*;
pub use slot::*;
pub use tiktok::*;
pub use trend::*;
pub use truth::*;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StudioError {
    #[error("incomplete studio identity: {0}")]
    InvalidIdentity(&'static str),
    #[error("studio chain mismatch: {0}")]
    ChainMismatch(&'static str),
    #[error("a current approved strategy is required")]
    StrategyRequired,
    #[error("hypothesis is not live in the strategy")]
    HypothesisInactive,
    #[error("target channel, group or lane is not selected and supported")]
    TargetNotSelected,
    #[error("invalid planning: {0}")]
    InvalidPlanning(&'static str),
    #[error("invalid learning parameters")]
    InvalidLearning,
    #[error("stale studio revision")]
    RevisionConflict,
    #[error("studio revision exhausted")]
    RevisionOverflow,
    #[error("human approval is required for this revision")]
    ApprovalRequired,
    #[error("the TikTok posting screen is required for this revision")]
    PostingScreenRequired,
    #[error("invalid slot transition")]
    InvalidTransition,
    #[error("invalid studio evidence: {0}")]
    InvalidEvidence(&'static str),
    #[error("raw media must be normalized to a stored file before persistence")]
    UnstoredMedia,
    #[error("invalid material or olay: {0}")]
    InvalidMaterial(&'static str),
}

pub(crate) fn require_id(id: uuid::Uuid, field: &'static str) -> Result<(), StudioError> {
    if id.is_nil() {
        Err(StudioError::InvalidIdentity(field))
    } else {
        Ok(())
    }
}

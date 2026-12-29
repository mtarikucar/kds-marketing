//! The calls of the workspace's services (`usecases::services`, migration `0101_service_calls`):
//! one question asked of whoever provides a service, and what became of it ([`ServiceCallRow`]).
//!
//! Contracts every adapter keeps:
//! - A call is named by its id, and by its asker's request key: a second call with a taken id or a
//!   taken (asker, request key) is `CONFLICT`.
//! - A row that breaks [`call_row_valid`] is `INTERNAL`; [`ServiceRepo::save_call`] of a call that
//!   is not there is `INTERNAL`.
//! - The repositories never read a clock: every time comes from the caller. A call past its
//!   `expires_at` is stored as it stood.

use async_trait::async_trait;
use jt_ledger::Actor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::flow::{MAX_FLOW_DATA_BYTES, kind_key_valid, module_id_valid};
use crate::error::AppError;

/// The most calls one page holds.
pub const MAX_CALL_PAGE: u32 = 200;

/// Where a call stands, as it is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    /// Nobody took it yet.
    Asked,
    /// Its provider works on it.
    Accepted,
    /// The asker called it off; its provider has not said it stopped.
    Cancelling,
    Done,
    Refused,
    Failed,
    Cancelled,
}

impl CallState {
    pub const ALL: [CallState; 7] = [
        CallState::Asked,
        CallState::Accepted,
        CallState::Cancelling,
        CallState::Done,
        CallState::Refused,
        CallState::Failed,
        CallState::Cancelled,
    ];

    /// The stored key (`service_calls.state`).
    pub fn key(self) -> &'static str {
        match self {
            CallState::Asked => "asked",
            CallState::Accepted => "accepted",
            CallState::Cancelling => "cancelling",
            CallState::Done => "done",
            CallState::Refused => "refused",
            CallState::Failed => "failed",
            CallState::Cancelled => "cancelled",
        }
    }

    pub fn parse(key: &str) -> Option<CallState> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// Whether something may still happen to the call.
    pub fn open(self) -> bool {
        matches!(
            self,
            CallState::Asked | CallState::Accepted | CallState::Cancelling
        )
    }
}

/// One call of a service (`service_calls`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServiceCallRow {
    pub id: Uuid,
    /// The service's key in the workspace's module registry.
    pub service: String,
    /// Who asked: an agent's node (`usecases::outside`), a module's id or `user-<id>`.
    pub asker: String,
    /// Who is to answer; `None` while the service lost its provider.
    pub provider: Option<String>,
    /// Who took it, once somebody did: an agent's node, `user-<id>` or the provider itself.
    pub worker: Option<String>,
    pub request: Value,
    /// The asker's idempotency key: the same key asks once.
    pub request_key: String,
    pub state: CallState,
    /// 0 to 100.
    pub progress: u8,
    pub note: String,
    pub response: Option<Value>,
    pub asked_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    /// An open call past this moment is over: nobody answered in time.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// Which calls to list; what is left out does not narrow.
#[derive(Clone, Debug, Default)]
pub struct CallQuery {
    pub service: Option<String>,
    /// Asked by any of these.
    pub askers: Option<Vec<String>>,
    pub provider: Option<String>,
    pub worker: Option<String>,
    /// Only those open at this moment ([`CallState::open`], not expired).
    pub open_at: Option<OffsetDateTime>,
    pub limit: u32,
}

/// How many calls an asker made of a service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AskedCount {
    pub service: String,
    pub asker: String,
    pub count: u64,
}

fn object_ok(v: &Value) -> bool {
    v.is_object() && serde_json::to_string(v).is_ok_and(|s| s.len() <= MAX_FLOW_DATA_BYTES)
}

/// Whether `row` keeps the rules of `service_calls`' checks.
pub fn call_row_valid(row: &ServiceCallRow) -> bool {
    kind_key_valid(&row.service)
        && module_id_valid(&row.asker)
        && row.provider.as_deref().is_none_or(module_id_valid)
        && row.worker.as_deref().is_none_or(module_id_valid)
        && object_ok(&row.request)
        && row.response.as_ref().is_none_or(object_ok)
        && (1..=200).contains(&row.request_key.chars().count())
        && row.progress <= 100
        && row.note.chars().count() <= 500
}

#[async_trait]
pub trait ServiceRepo: Send + Sync {
    /// Stores a new call. `CONFLICT` when its id or its asker's request key is taken.
    async fn insert_call(&mut self, row: &ServiceCallRow) -> Result<(), AppError>;
    /// The call `id`.
    async fn find_call(&mut self, id: Uuid) -> Result<Option<ServiceCallRow>, AppError>;
    /// The call `id`, held until the transaction ends.
    async fn lock_call(&mut self, id: Uuid) -> Result<Option<ServiceCallRow>, AppError>;
    /// The call `asker` made under `request_key`.
    async fn find_asked(
        &mut self,
        asker: &str,
        request_key: &str,
    ) -> Result<Option<ServiceCallRow>, AppError>;
    /// Stores what became of a call: its provider, worker, state, progress, note, response and
    /// times. What was asked, by whom and when never changes.
    async fn save_call(&mut self, row: &ServiceCallRow) -> Result<(), AppError>;
    /// At most `query.limit` (capped at [`MAX_CALL_PAGE`]) calls, the newest first.
    async fn list_calls(&mut self, query: &CallQuery) -> Result<Vec<ServiceCallRow>, AppError>;
    /// Hands every call of `service` nobody took yet to `provider`.
    async fn hand_over(&mut self, service: &str, provider: Option<&str>) -> Result<(), AppError>;
    /// How many calls were made at or after `since`, by service and asker.
    async fn asked_counts(&mut self, since: OffsetDateTime) -> Result<Vec<AskedCount>, AppError>;
}

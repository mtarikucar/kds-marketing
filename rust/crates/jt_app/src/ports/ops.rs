//! Operational metadata and process-local counters. No tenant bodies or credentials.
use crate::error::AppError;
use async_trait::async_trait;
use jt_tenancy::WorkspaceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;
use time::OffsetDateTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthState {
    Ok,
    Degraded,
    Unknown,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JobHealth {
    pub name: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_success_at: Option<OffsetDateTime>,
    pub failed_total: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnectorHealthCount {
    pub workspace_id: WorkspaceId,
    pub kind_key: String,
    pub reconnect_required: u64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_before: Option<OffsetDateTime>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebhookCounters {
    pub accepted: u64,
    pub unrouted: u64,
    pub unresolved: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecoveryFreshness {
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_backup_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_wal_archive_at: Option<OffsetDateTime>,
    /// When a verified backup last left this server; `None` where no copy is known.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_offsite_at: Option<OffsetDateTime>,
    pub backup_state: HealthState,
    pub wal_state: HealthState,
    pub offsite_state: HealthState,
    /// When a copy from away last opened on a second machine; `None` where none is known.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_proof_at: Option<OffsetDateTime>,
    pub proof_state: HealthState,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpsHealthOut {
    #[serde(with = "time::serde::rfc3339")]
    pub observed_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub process_started_at: OffsetDateTime,
    /// Counters reset at process_started_at; no pre-start history is available.
    pub history: String,
    pub boot_complete: bool,
    pub database: HealthState,
    pub files: HealthState,
    pub disk: HealthState,
    pub disk_available_bytes: Option<u64>,
    pub database_pool_size: u32,
    pub database_pool_idle: usize,
    pub jobs: Vec<JobHealth>,
    pub connectors: Vec<ConnectorHealthCount>,
    pub connectors_state: HealthState,
    pub webhooks: WebhookCounters,
    pub backup: RecoveryFreshness,
}
impl OpsHealthOut {
    pub fn unknown(at: OffsetDateTime) -> Self {
        Self {
            observed_at: at,
            process_started_at: at,
            history: "unknown_before_process_start".into(),
            boot_complete: false,
            database: HealthState::Unknown,
            files: HealthState::Unknown,
            disk: HealthState::Unknown,
            disk_available_bytes: None,
            database_pool_size: 0,
            database_pool_idle: 0,
            jobs: vec![],
            connectors: vec![],
            connectors_state: HealthState::Unknown,
            webhooks: WebhookCounters::default(),
            backup: RecoveryFreshness {
                last_backup_at: None,
                last_wal_archive_at: None,
                last_offsite_at: None,
                backup_state: HealthState::Unknown,
                wal_state: HealthState::Unknown,
                offsite_state: HealthState::Unknown,
                last_proof_at: None,
                proof_state: HealthState::Unknown,
            },
        }
    }
    pub fn ready(&self) -> bool {
        self.boot_complete && self.database == HealthState::Ok && self.files == HealthState::Ok
    }
}
#[async_trait]
pub trait OpsSnapshot: Send + Sync {
    async fn snapshot(&self) -> Result<OpsHealthOut, AppError>;
}
/// Fail-closed default for contexts with no runtime probes (including stdio).
pub struct UnknownOps;
#[async_trait]
impl OpsSnapshot for UnknownOps {
    async fn snapshot(&self) -> Result<OpsHealthOut, AppError> {
        Ok(OpsHealthOut::unknown(OffsetDateTime::UNIX_EPOCH))
    }
}
#[derive(Clone, Copy)]
pub enum WebhookOutcome {
    Accepted,
    Unrouted,
    Unresolved,
}
#[derive(Clone, Debug, Default)]
pub struct HttpCounts {
    pub total: u64,
    pub errors: u64,
    pub seconds: f64,
}
/// What was asked of one module, over the panel and by agents, since the process started.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModuleCounts {
    pub total: u64,
    /// Answered with a refusal: the caller's to put right, or an outside provider's.
    pub refused: u64,
    /// Broke inside Jeeta: ours to put right.
    pub broken: u64,
    pub seconds: f64,
    /// Works that found the module's share of the database taken.
    pub waited: u64,
    /// Of those, the ones that got no place in time.
    pub turned_away: u64,
}
/// How a module answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    Ok,
    Refused,
    Broken,
}
/// Callers supply catalog templates and known job names; unknown values collapse to `other`.
#[derive(Default)]
pub struct OpsSignals {
    inner: Mutex<SignalState>,
}
#[derive(Clone, Default)]
pub struct SignalState {
    pub webhooks: WebhookCounters,
    pub jobs: BTreeMap<String, JobHealth>,
    pub http: BTreeMap<String, HttpCounts>,
    pub job_successes: BTreeMap<String, u64>,
    pub modules: BTreeMap<String, ModuleCounts>,
}
impl OpsSignals {
    pub fn read(&self) -> SignalState {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn webhook(&self, outcome: WebhookOutcome) {
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let n = match outcome {
            WebhookOutcome::Accepted => &mut s.webhooks.accepted,
            WebhookOutcome::Unrouted => &mut s.webhooks.unrouted,
            WebhookOutcome::Unresolved => &mut s.webhooks.unresolved,
        };
        *n = n.saturating_add(1);
    }
    pub fn job(&self, name: &str, at: OffsetDateTime, failed: u64) {
        if !crate::usecases::jobs::Job::ALL
            .iter()
            .any(|j| j.name() == name)
        {
            return;
        }
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let j = s.jobs.entry(name.into()).or_insert(JobHealth {
            name: name.into(),
            last_success_at: None,
            failed_total: 0,
        });
        if failed == 0 {
            j.last_success_at = Some(at);
        }
        j.failed_total = j.failed_total.saturating_add(failed);
        if failed == 0 {
            let n = s.job_successes.entry(name.into()).or_default();
            *n = n.saturating_add(1);
        }
    }
    /// Counts one answer of `module` (a name [`crate::gate::module_of`] gives; any other is not
    /// counted, so the labels stay bounded).
    pub fn module(&self, module: &str, answered: Answered, seconds: f64) {
        if !crate::gate::is_reported_module(module) {
            return;
        }
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let m = s.modules.entry(module.into()).or_default();
        m.total = m.total.saturating_add(1);
        match answered {
            Answered::Ok => {}
            Answered::Refused => m.refused = m.refused.saturating_add(1),
            Answered::Broken => m.broken = m.broken.saturating_add(1),
        }
        if seconds.is_finite() && seconds >= 0.0 {
            m.seconds += seconds;
        }
    }
    /// Counts one work of `module` that found its share taken; `served` when it got a place in time.
    pub fn waited(&self, module: &str, served: bool) {
        if !crate::gate::is_reported_module(module) {
            return;
        }
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let m = s.modules.entry(module.into()).or_default();
        m.waited = m.waited.saturating_add(1);
        m.turned_away = m.turned_away.saturating_add(u64::from(!served));
    }
    pub fn http(&self, route: &str, status: u16, seconds: f64) {
        let route = if crate::catalog::CATALOG
            .iter()
            .any(|r| r.panel_route.is_some_and(|(_, p)| p == route))
            || matches!(
                route,
                "/healthz" | "/readyz" | "/metrics" | "/mcp" | "/hooks/meta" | "/hooks/netgsm"
            ) {
            route
        } else {
            "other"
        };
        let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let h = s.http.entry(route.into()).or_default();
        h.total = h.total.saturating_add(1);
        h.errors = h.errors.saturating_add(u64::from(status >= 400));
        if seconds.is_finite() && seconds >= 0.0 {
            h.seconds += seconds;
        }
    }
}

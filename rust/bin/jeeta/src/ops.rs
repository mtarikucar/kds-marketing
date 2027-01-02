//! Runtime probes and bounded Prometheus exposition. No error chains enter telemetry.
use async_trait::async_trait;
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use jt_app::{
    error::AppError,
    ports::{UnitOfWork, ops::*},
    usecases::jobs::Job,
};
use sqlx::PgPool;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::Read as _,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};
use subtle::ConstantTimeEq;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub struct RuntimeOps {
    pub pool: PgPool,
    pub uow: Arc<dyn UnitOfWork>,
    pub signals: Arc<OpsSignals>,
    pub files: Arc<dyn jt_app::ports::files::FileStore>,
    pub files_dir: Option<PathBuf>,
    pub recovery_dir: Option<PathBuf>,
    /// 0 disabled/unobserved, 1 confirmed, 2 failed.
    pub wal_probe_state: AtomicU8,
    pub started_at: OffsetDateTime,
    pub boot_complete: AtomicBool,
}
impl RuntimeOps {
    /// Fixed 60-second cadence, independently of provider jobs. Aborted on server shutdown.
    pub fn start_wal_probe(
        self: &Arc<Self>,
        archive: Option<PathBuf>,
    ) -> Option<tokio::task::JoinHandle<()>> {
        let archive = archive?;
        let status = self.recovery_dir.clone()?;
        let ops = self.clone();
        Some(tokio::spawn(async move {
            let mut ticks = tokio::time::interval(Duration::from_secs(60));
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticks.tick().await;
                let result = tokio::time::timeout(Duration::from_secs(5), async {
                    let state = jt_pg::wal::observe(&ops.pool).await.map_err(|_| ())?;
                    jt_pg::wal::publish(&state, &archive, &status, OffsetDateTime::now_utc())
                        .await
                        .map_err(|_| ())
                })
                .await;
                ops.wal_probe_state.store(
                    if matches!(result, Ok(Ok(()))) { 1 } else { 2 },
                    Ordering::Release,
                );
            }
        }))
    }

    pub async fn ready(&self) -> bool {
        if !self.boot_complete.load(Ordering::Acquire) {
            return false;
        }
        let (database, files) = tokio::join!(
            tokio::time::timeout(
                Duration::from_secs(2),
                sqlx::query("SELECT 1").execute(&self.pool)
            ),
            self.files_ready()
        );
        matches!(database, Ok(Ok(_))) && files
    }
    async fn files_ready(&self) -> bool {
        matches!(
            tokio::time::timeout(Duration::from_secs(2), self.files.probe()).await,
            Ok(Ok(()))
        )
    }
    pub fn booted(&self) {
        self.boot_complete.store(true, Ordering::Release);
    }
}
#[async_trait]
impl OpsSnapshot for RuntimeOps {
    async fn snapshot(&self) -> Result<OpsHealthOut, AppError> {
        let now = OffsetDateTime::now_utc();
        let mut out = OpsHealthOut::unknown(now);
        out.process_started_at = self.started_at;
        out.boot_complete = self.boot_complete.load(Ordering::Acquire);
        out.database_pool_size = self.pool.size();
        out.database_pool_idle = self.pool.num_idle();
        out.database = match tokio::time::timeout(
            Duration::from_secs(2),
            sqlx::query("SELECT 1").execute(&self.pool),
        )
        .await
        {
            Ok(Ok(_)) => HealthState::Ok,
            _ => HealthState::Degraded,
        };
        let files = self.files_dir.clone();
        let recovery = self.recovery_dir.clone();
        let probes = tokio::task::spawn_blocking(move || {
            let disk = files.as_deref().and_then(disk_free);
            let backup = marker(
                recovery.as_deref(),
                "backup-status.json",
                "completed_at",
                now,
                24 * 60 * 60,
            );
            let wal = marker(
                recovery.as_deref(),
                "wal-status.json",
                "archived_at",
                now,
                15 * 60,
            );
            let offsite = marker(
                recovery.as_deref(),
                "offsite-status.json",
                "copied_at",
                now,
                48 * 60 * 60,
            );
            // The night's copy opened on the second machine, told here with the next night's copy,
            // so one missed night shows a night later.
            let proof = marker(
                recovery.as_deref(),
                "restore-status.json",
                "proven_at",
                now,
                50 * 60 * 60,
            );
            (disk, backup, wal, offsite, proof)
        });
        let (files_ok, probes) = tokio::join!(
            self.files_ready(),
            tokio::time::timeout(Duration::from_secs(2), probes)
        );
        out.files = if files_ok {
            HealthState::Ok
        } else {
            HealthState::Degraded
        };
        if let Ok(Ok((disk, backup, wal, offsite, proof))) = probes {
            if let Some((available, total)) = disk {
                out.disk_available_bytes = Some(available);
                out.disk = disk_state(available, total);
            }
            out.backup = RecoveryFreshness {
                last_backup_at: backup.0,
                last_wal_archive_at: wal.0,
                last_offsite_at: offsite.0,
                offsite_state: offsite.1,
                last_proof_at: proof.0,
                proof_state: proof.1,
                backup_state: backup.1,
                wal_state: match self.wal_probe_state.load(Ordering::Acquire) {
                    1 => wal.1,
                    2 => HealthState::Degraded,
                    _ => HealthState::Unknown,
                },
            };
        }
        let s = self.signals.read();
        out.webhooks = s.webhooks;
        out.jobs = Job::ALL
            .iter()
            .map(|j| {
                s.jobs.get(j.name()).cloned().unwrap_or(JobHealth {
                    name: j.name().into(),
                    last_success_at: None,
                    failed_total: 0,
                })
            })
            .collect();
        if out.database == HealthState::Ok {
            let projected = tokio::time::timeout(Duration::from_secs(2), async {
                let mut r = self.uow.platform().await?;
                r.connector_health_counts().await
            })
            .await;
            match projected {
                Ok(Ok(rows)) => {
                    out.connectors = rows;
                    out.connectors_state = HealthState::Ok;
                }
                _ => out.connectors_state = HealthState::Degraded,
            }
        }
        Ok(out)
    }
}
// GNU coreutils is part of the deployment image. Fixed argv (no shell) avoids unsafe FFI;
// workspace forbids unsafe Rust and the lockfile has no safe statvfs wrapper.
fn disk_free(path: &Path) -> Option<(u64, u64)> {
    let out = std::process::Command::new("/usr/bin/df")
        .args(["-Pk", "--"])
        .arg(path)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() > 8192 {
        return None;
    }
    let text = std::str::from_utf8(&out.stdout).ok()?;
    let values: Vec<_> = text.lines().nth(1)?.split_whitespace().collect();
    Some((
        values.get(3)?.parse::<u64>().ok()?.checked_mul(1024)?,
        values.get(1)?.parse::<u64>().ok()?.checked_mul(1024)?,
    ))
}
/// Minimal artifact: {"completed_at":"RFC3339"}, {"archived_at":"RFC3339"} or {"copied_at":"RFC3339"}.
/// Writers publish atomically only after verified success; absence is never freshness.
pub fn marker(
    dir: Option<&Path>,
    name: &str,
    field: &str,
    now: OffsetDateTime,
    max_age: i64,
) -> (Option<OffsetDateTime>, HealthState) {
    let read = || -> Option<OffsetDateTime> {
        let mut bytes = Vec::new();
        std::fs::File::open(dir?.join(name))
            .ok()?
            .take(4097)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > 4096 {
            return None;
        }
        let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        OffsetDateTime::parse(json.get(field)?.as_str()?, &Rfc3339).ok()
    };
    match read() {
        None => (None, HealthState::Unknown),
        Some(at) if at > now || now - at > time::Duration::seconds(max_age) => {
            (Some(at), HealthState::Degraded)
        }
        Some(at) => (Some(at), HealthState::Ok),
    }
}
#[derive(Clone)]
struct ProcessState {
    readiness: Option<Arc<RuntimeOps>>,
    ops: Arc<dyn OpsSnapshot>,
    signals: Arc<OpsSignals>,
    token: Arc<str>,
}
pub fn router(
    ops: Arc<dyn OpsSnapshot>,
    signals: Arc<OpsSignals>,
    token: &str,
    readiness: Option<Arc<RuntimeOps>>,
) -> Router {
    Router::new()
        .route("/readyz", get(ready))
        .route("/metrics", get(metrics))
        .with_state(ProcessState {
            readiness,
            ops,
            signals,
            token: token.into(),
        })
}
async fn ready(State(s): State<ProcessState>) -> Response {
    let ok = match &s.readiness {
        Some(probe) => probe.ready().await,
        None => false,
    };
    (
        if ok {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({"ok":ok})),
    )
        .into_response()
}
async fn metrics(State(s): State<ProcessState>, headers: HeaderMap) -> Response {
    let supplied = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .unwrap_or("");
    // Compare fixed-size hashes so differing input lengths do not short-circuit the secret check.
    use sha2::{Digest, Sha256};
    let a = Sha256::digest(supplied.as_bytes());
    let b = Sha256::digest(s.token.as_bytes());
    if s.token.is_empty() || !bool::from(a.ct_eq(&b)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match s.ops.snapshot().await {
        Ok(out) => {
            let body = prometheus(&out, &s.signals);
            if body.len() > 256 * 1024 {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            (
                [
                    (header::CONTENT_TYPE, "text/plain; version=0.0.4"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                body,
            )
                .into_response()
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
pub fn prometheus(out: &OpsHealthOut, signals: &OpsSignals) -> String {
    let signals = signals.read();
    let mut text = String::from("# Counters reset on process start; earlier history is unknown.\n");
    for (name, value) in [
        (
            "process_start_time_seconds",
            out.process_started_at.unix_timestamp() as f64,
        ),
        ("history_known", 0.0),
        (
            "database_reachable",
            f64::from(out.database == HealthState::Ok),
        ),
        (
            "connectors_observed",
            f64::from(out.connectors_state == HealthState::Ok),
        ),
        ("database_pool_size", f64::from(out.database_pool_size)),
        ("database_pool_idle", out.database_pool_idle as f64),
        (
            "disk_available_bytes",
            out.disk_available_bytes.unwrap_or(0) as f64,
        ),
        (
            "disk_observed",
            f64::from(out.disk_available_bytes.is_some()),
        ),
        (
            "backup_healthy",
            f64::from(out.backup.backup_state == HealthState::Ok),
        ),
        (
            "offsite_healthy",
            f64::from(out.backup.offsite_state == HealthState::Ok),
        ),
        (
            "restore_proof_healthy",
            f64::from(out.backup.proof_state == HealthState::Ok),
        ),
        (
            "wal_healthy",
            f64::from(out.backup.wal_state == HealthState::Ok),
        ),
    ] {
        let _ = writeln!(text, "jeeta_{name} {value}");
    }
    for (outcome, value) in [
        ("accepted", out.webhooks.accepted),
        ("unrouted", out.webhooks.unrouted),
        ("unresolved", out.webhooks.unresolved),
    ] {
        let _ = writeln!(
            text,
            "jeeta_webhooks_total{{outcome=\"{outcome}\"}} {value}"
        );
    }
    for job in Job::ALL {
        let _ = writeln!(
            text,
            "jeeta_job_successes_total{{kind=\"{}\"}} {}",
            job.name(),
            signals.job_successes.get(job.name()).copied().unwrap_or(0)
        );
        let row = out.jobs.iter().find(|j| j.name == job.name());
        let _ = writeln!(
            text,
            "jeeta_job_failures_total{{kind=\"{}\"}} {}",
            job.name(),
            row.map_or(0, |j| j.failed_total)
        );
        if let Some(at) = row.and_then(|j| j.last_success_at) {
            let _ = writeln!(
                text,
                "jeeta_job_last_success_seconds{{kind=\"{}\"}} {}",
                job.name(),
                at.unix_timestamp()
            );
        }
    }
    let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
    for c in &out.connectors {
        let kind = if jt_connector::provider_for_kind(&c.kind_key).is_some() {
            c.kind_key.as_str()
        } else {
            "other"
        };
        let n = counts.entry(kind).or_default();
        *n = n.saturating_add(c.reconnect_required);
    }
    for (kind, n) in counts {
        let _ = writeln!(
            text,
            "jeeta_connector_reconnect_required{{kind=\"{kind}\"}} {n}"
        );
    }
    for (route, h) in signals.http {
        for (name, value) in [
            ("requests_total", h.total as f64),
            ("errors_total", h.errors as f64),
            ("duration_seconds_sum", h.seconds),
        ] {
            let _ = writeln!(text, "jeeta_http_{name}{{route=\"{route}\"}} {value}");
        }
    }
    for (module, m) in signals.modules {
        for (name, value) in [
            ("calls_total", m.total as f64),
            ("refused_total", m.refused as f64),
            ("broken_total", m.broken as f64),
            ("duration_seconds_sum", m.seconds),
            ("share_waits_total", m.waited as f64),
            ("share_turned_away_total", m.turned_away as f64),
        ] {
            let _ = writeln!(text, "jeeta_module_{name}{{module=\"{module}\"}} {value}");
        }
    }
    text
}

use axum::{
    extract::{MatchedPath, Request},
    middleware::Next,
};
use std::time::Instant;
/// One line per request: method, route template, status and duration. Never the raw path or
/// query, so no token in a URL reaches the log.
pub async fn access_log(
    axum::extract::State(signals): axum::extract::State<Arc<jt_app::ports::ops::OpsSignals>>,
    req: Request,
    next: Next,
) -> Response {
    let method = req.method().clone();
    let route = loggable_route(
        req.extensions()
            .get::<MatchedPath>()
            .map(MatchedPath::as_str),
    )
    .to_owned();
    let waits = asked_to_wait(req.uri().query());
    let started = Instant::now();
    let owner = module_of_route(&method, &route);
    let resp = match owner {
        Some(module) => jt_app::work::of_module(module, next.run(req)).await,
        None => next.run(req).await,
    };
    let took = started.elapsed();
    signals.http(&route, resp.status().as_u16(), took.as_secs_f64());
    // The agents' calls are counted one by one where they are served.
    if let Some(module) = owner {
        // Only `500` is Jeeta's own breakage: a `503` tells of a provider that does not answer,
        // and counts as a refusal, as it does for an agent's call.
        let answered = match resp.status().as_u16() {
            500 => Answered::Broken,
            400.. => Answered::Refused,
            _ => Answered::Ok,
        };
        // A read that waits on purpose says nothing about how fast the module is.
        let seconds = if waits || WAITS.contains(&route.as_str()) {
            0.0
        } else {
            took.as_secs_f64()
        };
        signals.module(module, answered, seconds);
    }
    if resp.extensions().get::<jt_panel_http::Broke>().is_some() {
        let module = owner.unwrap_or(jt_app::gate::CORE);
        tracing::error!(
            tags.module = module,
            tags.route = route,
            "internal error in {module}: {method} {route}"
        );
    }
    if !waits && is_slow_read(&method, &route, took) && SLOW_READS.due(&route, Instant::now()) {
        report_slow_read(&route, took);
    }
    tracing::info!(
        target: "jeeta::access",
        %method,
        route,
        status = resp.status().as_u16(),
        ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "request"
    );
    resp
}

/// The module a panel request is the work of ([`jt_app::gate::module_of`]); `None` for what is not
/// a use case (files, webhooks, `/mcp`).
fn module_of_route(method: &axum::http::Method, route: &str) -> Option<&'static str> {
    jt_app::catalog::CATALOG
        .iter()
        .find(|uc| {
            uc.panel_route
                .is_some_and(|(m, p)| p == route && m == method.as_str())
        })
        .map(|uc| jt_app::gate::module_of(uc.id))
}

/// A screen's read that takes this long is reported.
const SLOW_READ: Duration = Duration::from_secs(2);
/// One route is reported at most once in this time.
const SLOW_READ_EVERY: Duration = Duration::from_secs(60 * 60);
/// Reads that wait on purpose for something to happen even when the caller names no `wait_s`, so
/// their time says nothing.
const WAITS: &[&str] = &[
    "/api/voice/bridge/commands",
    "/api/devices/bridge/commands",
    "/api/calls/{call_id}/events",
];

static SLOW_READS: SlowReads = SlowReads(std::sync::Mutex::new(std::collections::BTreeMap::new()));

/// When each route was last reported as slow.
struct SlowReads(std::sync::Mutex<std::collections::BTreeMap<String, Instant>>);

impl SlowReads {
    /// Whether `route` may be reported at `now`; the answer yes counts as the report.
    fn due(&self, route: &str, now: Instant) -> bool {
        let mut last = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = last.get(route)
            && now.duration_since(*at) < SLOW_READ_EVERY
        {
            return false;
        }
        last.insert(route.to_owned(), now);
        true
    }
}

/// Whether the caller asked the read to wait for something (`?wait_s=`).
fn asked_to_wait(query: Option<&str>) -> bool {
    query.is_some_and(|q| q.split('&').any(|p| p.starts_with("wait_s=")))
}

fn is_slow_read(method: &axum::http::Method, route: &str, took: Duration) -> bool {
    took >= SLOW_READ
        && *method == axum::http::Method::GET
        && route.starts_with("/api/")
        && !WAITS.contains(&route)
}

/// Tells Sentry which screen read was slow: the route template and the time, nothing of the
/// request. Each route is one issue there.
fn report_slow_read(route: &str, took: Duration) {
    let ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
    let module = module_of_route(&axum::http::Method::GET, route).unwrap_or(jt_app::gate::CORE);
    tracing::warn!(route, module, ms, "slow read");
    sentry::with_scope(
        |scope| {
            scope.set_fingerprint(Some(&["slow-read", route]));
            scope.set_extra("ms", ms.into());
            scope.set_tag("module", module);
        },
        || sentry::capture_message(&format!("slow read: {route}"), sentry::Level::Warning),
    );
}

/// What the access log shows as a request's route: its template (`/api/team/{membership_id}`),
/// never the path; `-` when no route matched (panel pages and files, `/invite/<token>` among
/// them); `<redacted>` for the operator console's login.
pub fn loggable_route(template: Option<&str>) -> &str {
    match template {
        None => "-",
        Some("/api/platform/login") => "<redacted>",
        Some(template) => template,
    }
}

/// A hard cap independent of user-supplied target/span directives: rmcp info includes session IDs.
pub fn install_tracing(log_filter: &str, json: bool) {
    let _ = process_started_at();
    use std::io::IsTerminal;
    use tracing_subscriber::{EnvFilter, prelude::*};
    let filter =
        EnvFilter::try_new(log_filter).unwrap_or_else(|_| EnvFilter::new("info,rmcp=warn"));
    let cap = tracing_subscriber::filter::filter_fn(|metadata| {
        !(metadata.target() == "rmcp" || metadata.target().starts_with("rmcp::"))
            || *metadata.level() <= tracing::Level::WARN
    });
    let registry = tracing_subscriber::registry()
        .with(filter)
        .with(cap)
        .with(sentry::integrations::tracing::layer());
    let layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    if json {
        registry.with(layer.json().with_ansi(false)).init();
    } else {
        registry
            .with(layer.compact().with_ansi(std::io::stderr().is_terminal()))
            .init();
    }
}

/// The environment variable naming the Sentry project errors are reported to; unset or empty, no
/// error leaves the server.
pub const SENTRY_DSN: &str = "JEETA_SENTRY_DSN";

/// The Sentry project [`SENTRY_DSN`] names: `None` when it is unset or blank, `Err` with the
/// reason when it does not parse.
pub fn sentry_dsn(raw: Option<&str>) -> Result<Option<sentry::types::Dsn>, String> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => raw.parse().map(Some).map_err(|e| format!("{e}")),
    }
}

/// Capacity is degraded strictly below ten percent; a zero-size filesystem is unusable.
pub fn disk_state(available: u64, total: u64) -> HealthState {
    if total == 0 || u128::from(available) * 10 < u128::from(total) {
        HealthState::Degraded
    } else {
        HealthState::Ok
    }
}
static PROCESS_STARTED: std::sync::OnceLock<OffsetDateTime> = std::sync::OnceLock::new();
pub fn process_started_at() -> OffsetDateTime {
    *PROCESS_STARTED.get_or_init(OffsetDateTime::now_utc)
}

#[cfg(test)]
mod slow_reads {
    use axum::http::Method;

    use super::*;

    #[test]
    fn only_a_screens_slow_read_counts() {
        let slow = SLOW_READ;
        assert!(is_slow_read(&Method::GET, "/api/ideas", slow));
        assert!(!is_slow_read(&Method::GET, "/api/ideas", slow / 2));
        assert!(!is_slow_read(&Method::POST, "/api/ideas", slow));
        assert!(!is_slow_read(&Method::GET, "-", slow));
        assert!(!is_slow_read(&Method::GET, WAITS[0], slow));
    }

    #[test]
    fn a_read_asked_to_wait_is_not_slow() {
        assert!(asked_to_wait(Some("call_id=1&wait_s=20")));
        assert!(!asked_to_wait(Some("limit=20")));
        assert!(!asked_to_wait(None));
    }

    #[test]
    fn a_route_is_reported_once_an_hour() {
        let seen = SlowReads(Default::default());
        let start = Instant::now();
        assert!(seen.due("/api/ideas", start));
        assert!(!seen.due("/api/ideas", start + Duration::from_secs(60)));
        assert!(seen.due("/api/calls", start));
        assert!(seen.due("/api/ideas", start + SLOW_READ_EVERY));
    }
}

//! The scheduler of `jeeta serve`: runs each job of `jt_app::usecases::jobs` on a fixed interval
//! (spec §4.2 rule 2: deterministic jobs only).
//!
//! Every tick of a job asks for the job's lock (`Deps::job_lock`, a Postgres advisory lock named
//! [`Job::lock_name`]) and skips the run when another runner holds it: two runs of the same job
//! never overlap, on one instance or across instances sharing the database. The lock does not
//! make instances take turns, though: each instance ticks on its own schedule, so with several
//! instances a job runs (one at a time) as often as each of them ticks it; run the jobs on one
//! instance only ([`JOBS_ENABLED`](crate::config::JOBS_ENABLED) `false` on the others). A job's
//! first tick comes after a random delay of up to [`Intervals::first_run_jitter`], so instances
//! started together do not all ask at the same moment, and later ticks follow its interval (a run
//! longer than the interval delays the next tick instead of piling ticks up).
//!
//! Each run is a task of its own: a run that panics is logged, its lock given back, and the next
//! tick runs the job again. Each job's loop is a task of its own too, watched by a supervisor
//! that starts it again, one interval later, should it ever stop by panicking. A run that takes
//! longer than its job may ([`Job::time_limit`]) is stopped and reported, and the next tick runs
//! the job again.
//!
//! **Stopping.** [`Scheduler::stop`] (on SIGINT or SIGTERM) lets no new run start; a run already
//! going finishes, gives its lock back, and its loop ends. [`Scheduler::shutdown`] stops and
//! waits for those runs for at most a grace period ([`SHUTDOWN_GRACE`] in the server), then aborts
//! what is left. A run is not cut short lightly: a token renewal between the provider's answer
//! and the commit of the new credential is the one step that cannot simply be repeated (X has
//! already retired the old refresh token by then).
//!
//! [`JOBS_ENABLED`](crate::config::JOBS_ENABLED) set to `false` starts nothing ([`start`]).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use jt_app::usecases::Deps;
use jt_app::usecases::jobs::{Job, JobReport};
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, MissedTickBehavior};

use crate::config::{self, Config};

/// How long the server waits, once it stops, for the runs in flight to finish before it aborts
/// them.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(30);

/// How often each job runs, and how long a job may wait for its first run. The default is the
/// production schedule; tests shorten it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Intervals {
    pub refresh_tokens: Duration,
    pub refresh_tenant_hosts: Duration,
    pub probe_all: Duration,
    pub netgsm_dlr_poll: Duration,
    pub netgsm_inbox_poll: Duration,
    pub netgsm_cdr_poll: Duration,
    pub rep_calls_follow: Duration,
    pub mail_inbox_poll: Duration,
    pub iys_sync: Duration,
    pub purge_raw_bodies: Duration,
    pub purge_oauth_pending: Duration,
    pub purge_probe_runs: Duration,
    pub outbox_recover: Duration,
    pub inbox_consume: Duration,
    pub response_sla: Duration,
    pub snooze_wake: Duration,
    pub studio_control: Duration,
    pub studio_files_cleanup: Duration,
    pub studio_plan: Duration,
    pub studio_publish: Duration,
    pub studio_publish_recover: Duration,
    pub studio_measure: Duration,
    pub studio_reweight: Duration,
    pub voice_bridge_health: Duration,
    pub call_timers: Duration,
    pub purge_call_commands: Duration,
    pub device_bridge_health: Duration,
    pub device_command_expiry: Duration,
    pub device_file_purge: Duration,
    pub prospects_purge: Duration,
    pub research_plan: Duration,
    pub lead_distribution: Duration,
    pub whatsapp_app_sync: Duration,
    pub outreach_dispatch: Duration,
    pub comments_poll: Duration,
    pub purge_request_keys: Duration,
    pub agent_wake: Duration,
    pub inbox_auto_reply: Duration,
    pub owner_notices: Duration,
    /// Fetches and stores customers' chat files; purges them past their retention.
    pub inbox_media: Duration,
    /// Reads back the TikTok direct message conversations active lately (the safety net of the
    /// Business Messaging webhooks).
    pub tiktok_dm_poll: Duration,
    /// Calls the module graph's runners: a connected MCP tool with the records waiting for its
    /// module.
    pub flow_run: Duration,
    pub own_code: Duration,
    /// Reports won sales whose customer came from an ad back to the ad platform.
    pub sale_report: Duration,
    /// Follows the workspaces' rules for comments, complaints and crises.
    pub community: Duration,
    /// Looks for what a workspace's people should know the same day, and mails it and the reports.
    pub results_watch: Duration,
    pub showcase_sales: Duration,
    /// Keeps the modules that were not kept for a day; often, as a release starts the clock anew.
    pub module_snapshots: Duration,
    pub knowledge_settle: Duration,
    /// The longest random delay before each job's first run.
    pub first_run_jitter: Duration,
}

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl Default for Intervals {
    /// Token renewal hourly, probes every 15 minutes, the delivery-report poll every minute, the
    /// inbox poll hourly, the raw-body, probe-run and bridge-command purges daily, the OAuth-flow
    /// purge hourly, the call timers every second, the bridges' health checks and the phones'
    /// command expiry every minute, the device-file purge hourly, the comments backfill hourly,
    /// the expired request keys' purge daily, the agents' wakes every ten seconds, the knowledge
    /// base's housekeeping every ten minutes, the automatic replies every three seconds, the
    /// TikTok direct messages' poll every ten minutes; first runs within 30 seconds of the start.
    fn default() -> Self {
        Intervals {
            refresh_tokens: HOUR,
            refresh_tenant_hosts: MINUTE,
            probe_all: 15 * MINUTE,
            netgsm_dlr_poll: MINUTE,
            netgsm_inbox_poll: HOUR,
            netgsm_cdr_poll: HOUR,
            rep_calls_follow: MINUTE,
            mail_inbox_poll: 2 * MINUTE,
            iys_sync: HOUR,
            purge_raw_bodies: DAY,
            purge_oauth_pending: HOUR,
            purge_probe_runs: DAY,
            outbox_recover: MINUTE,
            inbox_consume: Duration::from_secs(3),
            response_sla: MINUTE,
            snooze_wake: MINUTE,
            studio_control: MINUTE,
            studio_files_cleanup: DAY,
            studio_plan: 10 * MINUTE,
            studio_publish: MINUTE,
            studio_publish_recover: MINUTE,
            studio_measure: HOUR,
            studio_reweight: DAY * 7,
            voice_bridge_health: MINUTE,
            call_timers: Duration::from_secs(1),
            purge_call_commands: DAY,
            device_bridge_health: MINUTE,
            device_command_expiry: MINUTE,
            device_file_purge: HOUR,
            prospects_purge: DAY,
            research_plan: HOUR,
            lead_distribution: MINUTE,
            whatsapp_app_sync: 5 * MINUTE,
            outreach_dispatch: MINUTE,
            comments_poll: HOUR,
            purge_request_keys: DAY,
            agent_wake: Duration::from_secs(10),
            knowledge_settle: 10 * MINUTE,
            inbox_auto_reply: Duration::from_secs(3),
            owner_notices: Duration::from_secs(30),
            inbox_media: Duration::from_secs(15),
            tiktok_dm_poll: 10 * MINUTE,
            flow_run: 5 * MINUTE,
            own_code: MINUTE,
            sale_report: 30 * MINUTE,
            community: MINUTE,
            results_watch: 30 * MINUTE,
            showcase_sales: 10 * MINUTE,
            module_snapshots: HOUR,
            first_run_jitter: Duration::from_secs(30),
        }
    }
}

impl Intervals {
    /// How often `job` runs.
    pub fn of(&self, job: Job) -> Duration {
        match job {
            Job::RefreshTokens => self.refresh_tokens,
            Job::RefreshTenantHosts => self.refresh_tenant_hosts,
            Job::ProbeAll => self.probe_all,
            Job::NetgsmDlrPoll => self.netgsm_dlr_poll,
            Job::NetgsmInboxPoll => self.netgsm_inbox_poll,
            Job::NetgsmCdrPoll => self.netgsm_cdr_poll,
            Job::RepCallsFollow => self.rep_calls_follow,
            Job::MailInboxPoll => self.mail_inbox_poll,
            Job::IysSync => self.iys_sync,
            Job::PurgeRawBodies => self.purge_raw_bodies,
            Job::PurgeOAuthPending => self.purge_oauth_pending,
            Job::PurgeProbeRuns => self.purge_probe_runs,
            Job::OutboxRecover => self.outbox_recover,
            Job::InboxConsume => self.inbox_consume,
            Job::ResponseSla => self.response_sla,
            Job::SnoozeWake => self.snooze_wake,
            Job::StudioControl => self.studio_control,
            Job::StudioFilesCleanup => self.studio_files_cleanup,
            Job::StudioPlan => self.studio_plan,
            Job::StudioPublish => self.studio_publish,
            Job::StudioPublishRecover => self.studio_publish_recover,
            Job::StudioMeasure => self.studio_measure,
            Job::StudioReweight => self.studio_reweight,
            Job::VoiceBridgeHealth => self.voice_bridge_health,
            Job::CallTimers => self.call_timers,
            Job::PurgeCallCommands => self.purge_call_commands,
            Job::DeviceBridgeHealth => self.device_bridge_health,
            Job::DeviceCommandExpiry => self.device_command_expiry,
            Job::DeviceFilePurge => self.device_file_purge,
            Job::ProspectsPurge => self.prospects_purge,
            Job::ResearchPlan => self.research_plan,
            Job::LeadDistribution => self.lead_distribution,
            Job::WhatsappAppSync => self.whatsapp_app_sync,
            Job::OutreachDispatch => self.outreach_dispatch,
            Job::CommentsPoll => self.comments_poll,
            Job::PurgeRequestKeys => self.purge_request_keys,
            Job::AgentWake => self.agent_wake,
            Job::KnowledgeSettle => self.knowledge_settle,
            Job::InboxAutoReply => self.inbox_auto_reply,
            Job::OwnerNotices => self.owner_notices,
            Job::InboxMedia => self.inbox_media,
            Job::TiktokDmPoll => self.tiktok_dm_poll,
            Job::FlowRun => self.flow_run,
            Job::OwnCode => self.own_code,
            Job::SaleReport => self.sale_report,
            Job::Community => self.community,
            Job::ResultsWatch => self.results_watch,
            Job::ShowcaseSales => self.showcase_sales,
            Job::ModuleSnapshots => self.module_snapshots,
        }
    }
}

/// The running jobs: one supervised loop per job. Dropping it aborts every loop and every run in
/// flight at once; [`Scheduler::shutdown`] lets the runs finish first.
pub struct Scheduler {
    tasks: JoinSet<()>,
    stop: watch::Sender<bool>,
}

impl Scheduler {
    /// A scheduler running nothing.
    fn idle() -> Scheduler {
        Scheduler {
            tasks: JoinSet::new(),
            stop: watch::channel(false).0,
        }
    }

    /// How many job loops run (none when the jobs are disabled).
    pub fn job_count(&self) -> usize {
        self.tasks.len()
    }

    /// Lets no new run start: each loop ends once the run it is in (if any) has finished and
    /// given its lock back. Returns at once; stopping twice is stopping once.
    pub fn stop(&self) {
        self.stop.send_replace(true);
    }

    /// A handle that [`Scheduler::stop`]s these jobs, for whoever sees the shutdown signal.
    pub fn stopper(&self) -> impl FnOnce() + Send + 'static {
        let stop = self.stop.clone();
        move || {
            stop.send_replace(true);
        }
    }

    /// Stops the jobs ([`Scheduler::stop`]) and waits for the runs in flight to finish, for at
    /// most `grace`; whatever still runs then is aborted (its lock given back by its dropped
    /// guard).
    pub async fn shutdown(mut self, grace: Duration) {
        self.stop();
        let finished = tokio::time::timeout(grace, async {
            while self.tasks.join_next().await.is_some() {}
        })
        .await;
        if finished.is_err() {
            tracing::warn!(
                grace_secs = grace.as_secs(),
                "scheduled jobs still running after the grace period; aborting them"
            );
            self.tasks.shutdown().await;
        }
    }
}

/// Starts every job on the production schedule when `config.jobs_enabled`, and logs that it did;
/// otherwise starts nothing and logs that the jobs are off.
pub fn start(config: &Config, deps: Arc<Deps>) -> Scheduler {
    if !config.jobs_enabled {
        tracing::info!(
            "scheduled jobs are disabled ({}=false): no token renewal, probe, poll or purge runs \
             in this instance",
            config::JOBS_ENABLED
        );
        return Scheduler::idle();
    }
    let jobs = spawn(deps, Intervals::default());
    tracing::info!(jobs = jobs.job_count(), "scheduled jobs started");
    jobs
}

/// Starts every job of [`Job::ALL`] on `intervals`, each under its own lock; one task per job.
pub fn spawn(deps: Arc<Deps>, intervals: Intervals) -> Scheduler {
    let mut scheduler = Scheduler::idle();
    for job in Job::ALL {
        let schedule = Schedule {
            name: job.name(),
            lock: job.lock_name(),
            every: intervals.of(job),
            first: if job == Job::StudioReweight && intervals.of(job) == DAY * 7 {
                let now = deps.clock.now();
                let next =
                    jt_app::usecases::studio::learning::week_start(now) + time::Duration::days(7);
                Duration::try_from(next - now).unwrap_or_default()
            } else {
                jitter(job.name(), intervals.first_run_jitter)
            },
            limit: job.time_limit(),
        };
        scheduler.add(Arc::clone(&deps), schedule, runner(job));
    }
    scheduler
}

/// How `job` runs in this process. The first `inbox_consume` makes every failing inbound event
/// due first: the process may carry the fix for what made them fail.
fn runner(job: Job) -> Run {
    let first = Arc::new(std::sync::atomic::AtomicBool::new(job == Job::InboxConsume));
    Arc::new(move |deps: Arc<Deps>, now| {
        let first = Arc::clone(&first);
        Box::pin(async move {
            if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                jt_app::usecases::jobs::release_failing_inbox_events(&deps, now).await;
            }
            jt_app::work::of_module(job.reported_under(), job.run(&deps, now)).await
        })
    })
}

/// One run of a job, at the time given, with the shared ports.
type Run = Arc<
    dyn Fn(Arc<Deps>, OffsetDateTime) -> Pin<Box<dyn Future<Output = JobReport> + Send>>
        + Send
        + Sync,
>;

/// When and under which lock a job runs.
#[derive(Clone, Debug)]
struct Schedule {
    name: &'static str,
    lock: String,
    every: Duration,
    /// The delay before the first run.
    first: Duration,
    /// How long one run may take ([`Job::time_limit`]).
    limit: Duration,
}

impl Scheduler {
    /// Starts one job's supervised loop.
    fn add(&mut self, deps: Arc<Deps>, schedule: Schedule, run: Run) {
        let stop = self.stop.subscribe();
        self.tasks.spawn(supervise(deps, schedule, run, stop));
    }
}

/// A random delay of at most `max`, different per job and per process.
fn jitter(job: &str, max: Duration) -> Duration {
    let max_ms = u64::try_from(max.as_millis()).unwrap_or(u64::MAX);
    if max_ms == 0 {
        return Duration::ZERO;
    }
    // A fresh `RandomState` is randomly keyed: enough randomness to spread first runs.
    let random = RandomState::new().hash_one(job);
    Duration::from_millis(random % max_ms.saturating_add(1))
}

/// Aborts a task when dropped, so that stopping a loop also stops what it started.
struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The module a job named `name` is reported under.
fn module_of_job(name: &str) -> &'static str {
    Job::ALL
        .iter()
        .find(|j| j.name() == name)
        .map_or(jt_app::gate::CORE, Job::reported_under)
}

/// Runs the job's loop as a task of its own, and starts it again one interval later if it ever
/// stops by panicking. Ends when the loop ends (stopped).
async fn supervise(deps: Arc<Deps>, schedule: Schedule, run: Run, stop: watch::Receiver<bool>) {
    let mut first = schedule.first;
    loop {
        let task = tokio::spawn(job_loop(
            Arc::clone(&deps),
            schedule.clone(),
            first,
            Arc::clone(&run),
            stop.clone(),
        ));
        let _abort = AbortOnDrop(task.abort_handle());
        match task.await {
            Err(e) if e.is_panic() => {
                tracing::error!(
                    job = schedule.name,
                    tags.module = module_of_job(schedule.name),
                    "the loop of {} panicked; it starts again after one interval",
                    schedule.name
                );
                first = schedule.every;
            }
            // Stopped, or cancelled on purpose.
            _ => return,
        }
    }
}

/// The job's ticks: the first after `first`, then one per interval (at least a millisecond: a
/// zero interval would never let the loop wait), until `stop` turns `true`. A run under way is
/// never interrupted by the stop: the loop ends after it.
async fn job_loop(
    deps: Arc<Deps>,
    schedule: Schedule,
    first: Duration,
    run: Run,
    mut stop: watch::Receiver<bool>,
) {
    let every = schedule.every.max(Duration::from_millis(1));
    let mut ticks = tokio::time::interval_at(Instant::now() + first, every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        if *stop.borrow_and_update() {
            return;
        }
        tokio::select! {
            biased;
            changed = stop.changed() => {
                // A dropped sender (the scheduler is gone) stops the loop as well.
                if changed.is_err() || *stop.borrow() {
                    return;
                }
            }
            _ = ticks.tick() => tick(&deps, &schedule, &run).await,
        }
    }
}

/// One tick: the job's lock, one run as a task of its own, the lock given back.
async fn tick(deps: &Arc<Deps>, schedule: &Schedule, run: &Run) {
    let guard = match deps.job_lock.try_acquire(&schedule.lock).await {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            tracing::debug!(
                job = schedule.name,
                "skipped: another runner holds this job's lock"
            );
            return;
        }
        Err(_e) => {
            deps.ops_signals.job(schedule.name, deps.clock.now(), 1);
            tracing::warn!(
                job = schedule.name,
                "skipped: the job's lock could not be asked for"
            );
            return;
        }
    };
    let mut task = tokio::spawn(run(Arc::clone(deps), deps.clock.now()));
    let abort = AbortOnDrop(task.abort_handle());
    match tokio::time::timeout(schedule.limit, &mut task).await {
        Err(_) => {
            abort.0.abort();
            deps.ops_signals.job(schedule.name, deps.clock.now(), 1);
            tracing::error!(
                job = schedule.name,
                tags.module = module_of_job(schedule.name),
                "the run of {} took too long and was stopped; the next tick runs the job again",
                schedule.name
            );
            // The lock goes back once the run has really ended.
            let _ = task.await;
        }
        // The job logged its own summary.
        Ok(Ok(report)) => deps
            .ops_signals
            .job(schedule.name, deps.clock.now(), report.failed),
        Ok(Err(e)) if e.is_panic() => {
            deps.ops_signals.job(schedule.name, deps.clock.now(), 1);
            tracing::error!(
                job = schedule.name,
                tags.module = module_of_job(schedule.name),
                "the run of {} panicked; the next tick runs the job again",
                schedule.name
            );
        }
        Ok(Err(_)) => {}
    }
    drop(abort);
    if let Err(_e) = guard.release().await {
        tracing::warn!(
            job = schedule.name,
            "the job's lock could not be given back cleanly; its session is closed instead"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use jt_app::error::AppError;
    use jt_app::ports::{JobGuard, JobLock};
    use jt_testkit::fakes::{FakeJobLock, InMemoryUow, deps};

    use super::*;

    const LOCK: &str = "jeeta.jobs.test_job";

    fn config(extra: &[(&str, &str)]) -> Config {
        let mut vars: HashMap<String, String> = [
            (config::DATABASE_URL, "postgres://localhost/unused"),
            (config::SECRET_KEY, &"ab".repeat(32)[..]),
        ]
        .iter()
        .chain(extra)
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        vars.retain(|_, v| !v.is_empty());
        vars.insert("JEETA_PRICE_MINOR".into(), "123".into());
        vars.insert("JEETA_PRICE_CURRENCY".into(), "TRY".into());
        vars.insert(
            "JEETA_BANK_INSTRUCTIONS".into(),
            "Synthetic bank instructions".into(),
        );
        Config::from_map(&vars).unwrap()
    }

    /// Fake ports over an empty in-memory database, with `lock` as the job lock.
    fn fake_deps(lock: Arc<dyn JobLock>) -> Arc<Deps> {
        let mut deps = deps(Arc::new(InMemoryUow::new()));
        deps.job_lock = lock;
        Arc::new(deps)
    }

    /// Every job every `every`, starting at once.
    fn every(every: Duration) -> Intervals {
        Intervals {
            refresh_tokens: every,
            refresh_tenant_hosts: every,
            probe_all: every,
            netgsm_dlr_poll: every,
            netgsm_inbox_poll: every,
            netgsm_cdr_poll: every,
            rep_calls_follow: every,
            mail_inbox_poll: every,
            iys_sync: every,
            purge_raw_bodies: every,
            purge_oauth_pending: every,
            purge_probe_runs: every,
            outbox_recover: every,
            inbox_consume: every,
            response_sla: every,
            snooze_wake: every,
            studio_control: every,
            studio_files_cleanup: every,
            studio_plan: every,
            studio_publish: every,
            studio_publish_recover: every,
            studio_measure: every,
            studio_reweight: every,
            voice_bridge_health: every,
            call_timers: every,
            purge_call_commands: every,
            device_bridge_health: every,
            device_command_expiry: every,
            device_file_purge: every,
            prospects_purge: every,
            research_plan: every,
            lead_distribution: every,
            whatsapp_app_sync: every,
            outreach_dispatch: every,
            comments_poll: every,
            purge_request_keys: every,
            agent_wake: every,
            knowledge_settle: every,
            inbox_auto_reply: every,
            owner_notices: every,
            inbox_media: every,
            tiktok_dm_poll: every,
            flow_run: every,
            own_code: every,
            sale_report: every,
            community: every,
            results_watch: every,
            showcase_sales: every,
            module_snapshots: every,
            first_run_jitter: Duration::ZERO,
        }
    }

    /// Waits up to two seconds for `done`.
    async fn eventually(done: impl Fn() -> bool) -> bool {
        for _ in 0..200 {
            if done() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        done()
    }

    /// A scheduler of one job running `run` every `every`, at once, under [`LOCK`].
    fn one(deps: Arc<Deps>, every: Duration, run: Run) -> Scheduler {
        let mut scheduler = Scheduler::idle();
        scheduler.add(
            deps,
            Schedule {
                name: "test_job",
                lock: LOCK.to_owned(),
                every,
                first: Duration::ZERO,
                limit: Duration::from_secs(20),
            },
            run,
        );
        scheduler
    }

    /// A run that counts its starts, takes `takes`, then counts its ends.
    fn counted(takes: Duration) -> (Run, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let (started, ended) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (s, e) = (Arc::clone(&started), Arc::clone(&ended));
        let run: Run = Arc::new(move |_, _| {
            let (s, e) = (Arc::clone(&s), Arc::clone(&e));
            Box::pin(async move {
                s.fetch_add(1, Ordering::SeqCst);
                if !takes.is_zero() {
                    tokio::time::sleep(takes).await;
                }
                e.fetch_add(1, Ordering::SeqCst);
                JobReport::default()
            })
        });
        (run, started, ended)
    }

    #[tokio::test]
    async fn disabled_flag_spawns_nothing() {
        let lock = FakeJobLock::new();
        let jobs = start(
            &config(&[(config::JOBS_ENABLED, "false")]),
            fake_deps(Arc::new(lock.clone())),
        );
        assert_eq!(jobs.job_count(), 0);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(lock.granted().is_empty(), "nothing ran");
        jobs.shutdown(Duration::from_secs(1)).await;
    }

    #[tokio::test]
    async fn enabled_starts_one_task_per_job() {
        let lock = FakeJobLock::new();
        let jobs = start(&config(&[]), fake_deps(Arc::new(lock)));
        assert_eq!(jobs.job_count(), Job::ALL.len());
        // Stopped before any first run (each waits its jitter), it ends at once.
        tokio::time::timeout(Duration::from_secs(2), jobs.shutdown(SHUTDOWN_GRACE))
            .await
            .expect("idle loops stop at once");
    }

    #[test]
    fn the_production_schedule() {
        let i = Intervals::default();
        assert_eq!(i.of(Job::RefreshTokens), HOUR);
        assert_eq!(i.of(Job::RefreshTenantHosts), MINUTE);
        assert_eq!(i.of(Job::ProbeAll), Duration::from_secs(15 * 60));
        assert_eq!(i.of(Job::NetgsmDlrPoll), MINUTE);
        assert_eq!(i.of(Job::NetgsmInboxPoll), HOUR);
        assert_eq!(i.of(Job::NetgsmCdrPoll), HOUR);
        assert_eq!(i.of(Job::RepCallsFollow), MINUTE);
        assert_eq!(i.of(Job::MailInboxPoll), 2 * MINUTE);
        assert_eq!(i.of(Job::IysSync), HOUR);
        assert_eq!(i.of(Job::PurgeRawBodies), DAY);
        assert_eq!(i.of(Job::PurgeOAuthPending), HOUR);
        assert_eq!(i.of(Job::PurgeProbeRuns), DAY);
        assert_eq!(i.of(Job::OutboxRecover), MINUTE);
        assert_eq!(i.of(Job::InboxConsume), Duration::from_secs(3));
        assert_eq!(i.of(Job::ResponseSla), MINUTE);
        assert_eq!(i.of(Job::SnoozeWake), MINUTE);
        assert_eq!(i.of(Job::StudioControl), MINUTE);
        assert_eq!(i.of(Job::StudioMeasure), HOUR);
        assert_eq!(i.of(Job::StudioReweight), DAY * 7);
        assert_eq!(i.of(Job::StudioFilesCleanup), DAY);
        assert_eq!(
            Job::StudioFilesCleanup.lock_name(),
            "jeeta.jobs.studio_files_cleanup"
        );
        assert_eq!(i.of(Job::StudioPlan), 10 * MINUTE);
        assert_eq!(i.of(Job::StudioPublish), MINUTE);
        assert_eq!(i.of(Job::StudioPublishRecover), MINUTE);
        assert_eq!(i.of(Job::VoiceBridgeHealth), MINUTE);
        assert_eq!(i.of(Job::CallTimers), Duration::from_secs(1));
        assert_eq!(i.of(Job::PurgeCallCommands), DAY);
        assert_eq!(i.of(Job::DeviceBridgeHealth), MINUTE);
        assert_eq!(i.of(Job::DeviceCommandExpiry), MINUTE);
        assert_eq!(i.of(Job::DeviceFilePurge), HOUR);
        assert_eq!(i.of(Job::ProspectsPurge), DAY);
        assert_eq!(i.of(Job::ResearchPlan), HOUR);
        assert_eq!(i.of(Job::LeadDistribution), MINUTE);
        assert_eq!(
            Job::LeadDistribution.lock_name(),
            "jeeta.jobs.lead_distribution"
        );
        assert_eq!(Job::ResearchPlan.lock_name(), "jeeta.jobs.research_plan");
        assert_eq!(
            Job::ProspectsPurge.lock_name(),
            "jeeta.jobs.prospects_purge"
        );
        assert_eq!(i.of(Job::WhatsappAppSync), 5 * MINUTE);
        assert_eq!(i.of(Job::OutreachDispatch), MINUTE);
        assert_eq!(
            Job::OutreachDispatch.lock_name(),
            "jeeta.jobs.outreach_dispatch"
        );
        assert_eq!(i.of(Job::CommentsPoll), HOUR);
        assert_eq!(i.of(Job::PurgeRequestKeys), DAY);
        assert_eq!(
            Job::PurgeRequestKeys.lock_name(),
            "jeeta.jobs.purge_request_keys"
        );
        assert_eq!(Job::CommentsPoll.lock_name(), "jeeta.jobs.comments_poll");
        assert_eq!(i.of(Job::AgentWake), Duration::from_secs(10));
        assert_eq!(Job::AgentWake.lock_name(), "jeeta.jobs.agent_wake");
        assert_eq!(i.of(Job::KnowledgeSettle), 10 * MINUTE);
        assert_eq!(i.of(Job::InboxAutoReply), Duration::from_secs(3));
        assert_eq!(i.of(Job::OwnerNotices), Duration::from_secs(30));
        assert_eq!(Job::OwnerNotices.lock_name(), "jeeta.jobs.owner_notices");
        assert_eq!(i.of(Job::InboxMedia), Duration::from_secs(15));
        assert_eq!(Job::InboxMedia.lock_name(), "jeeta.jobs.inbox_media");
        assert_eq!(i.of(Job::TiktokDmPoll), 10 * MINUTE);
        assert_eq!(Job::TiktokDmPoll.lock_name(), "jeeta.jobs.tiktok_dm_poll");
        assert_eq!(
            Job::InboxAutoReply.lock_name(),
            "jeeta.jobs.inbox_auto_reply"
        );
        assert_eq!(
            Job::KnowledgeSettle.lock_name(),
            "jeeta.jobs.knowledge_settle"
        );
        assert_eq!(
            Job::DeviceBridgeHealth.lock_name(),
            "jeeta.jobs.device_bridge_health"
        );
        assert_eq!(
            Job::DeviceCommandExpiry.lock_name(),
            "jeeta.jobs.device_command_expiry"
        );
        assert_eq!(
            Job::DeviceFilePurge.lock_name(),
            "jeeta.jobs.device_file_purge"
        );
        assert_eq!(Job::CallTimers.lock_name(), "jeeta.jobs.call_timers");
        assert_eq!(
            Job::VoiceBridgeHealth.lock_name(),
            "jeeta.jobs.voice_bridge_health"
        );
        assert_eq!(Job::ResponseSla.lock_name(), "jeeta.jobs.response_sla");
        assert_eq!(Job::SnoozeWake.lock_name(), "jeeta.jobs.snooze_wake");
        assert_eq!(Job::InboxConsume.lock_name(), "jeeta.jobs.inbox_consume");
        assert_eq!(i.first_run_jitter, Duration::from_secs(30));
        assert_eq!(SHUTDOWN_GRACE, Duration::from_secs(30));
        // The jitter stays within its bound, and none is none.
        for job in Job::ALL {
            assert!(jitter(job.name(), i.first_run_jitter) <= i.first_run_jitter);
            assert_eq!(jitter(job.name(), Duration::ZERO), Duration::ZERO);
        }
    }

    /// The first `inbox_consume` of a process tries a failing event at once, though it is not due
    /// yet; the next one leaves it until it is.
    #[tokio::test]
    async fn the_first_inbox_consume_of_a_process_retries_failing_events() {
        use jt_app::ports::UnitOfWork;
        use jt_connector::{EventKind, InboundEvent, InboundEventId, Provider};
        let uow = Arc::new(InMemoryUow::new());
        let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
        let cap = f.account("whatsapp_cloud", "5555555555").await;
        let now = jt_testkit::fakes::FIXED_NOW;
        // A message whose sender's number cannot be read: it fails each time it is tried.
        let event = InboundEvent {
            id: InboundEventId::new_v7(),
            workspace_id: f.ws,
            capability_id: Some(cap),
            provider: Provider::Meta,
            kind: EventKind::Message,
            external_id: "wamid.TEST-RESTART".into(),
            payload: serde_json::json!({"message": {"from": "not-a-number",
                "id": "wamid.TEST-RESTART", "type": "text", "text": {"body": "x"}}}),
            received_at: now,
            processed_at: None,
        };
        let mut r = uow.tenant(f.ws).await.unwrap();
        r.inbound_events()
            .insert_if_new(event.clone(), None)
            .await
            .unwrap();
        r.consumption()
            .record_failure("inbox@2", event.id, now)
            .await
            .unwrap();
        r.commit().await.unwrap();
        let attempts = || {
            uow.snapshot()
                .inbox
                .consumption
                .iter()
                .find(|c| c.event_id == event.id)
                .map(|c| c.attempts)
        };
        let deps = Arc::new(deps(uow.clone()));
        let run = runner(Job::InboxConsume);
        // Due in five seconds; the first run tries it now, and it fails again.
        run(Arc::clone(&deps), now).await;
        assert_eq!(attempts(), Some(2));
        // The next run, still before it is due, leaves it.
        run(Arc::clone(&deps), now + time::Duration::seconds(1)).await;
        assert_eq!(attempts(), Some(2));
        // Another job never releases anything.
        let other = runner(Job::SnoozeWake);
        other(Arc::clone(&deps), now + time::Duration::seconds(2)).await;
        assert_eq!(attempts(), Some(2));
    }

    #[tokio::test]
    async fn every_job_runs_under_its_own_lock_and_gives_it_back() {
        let lock = FakeJobLock::new();
        let jobs = spawn(
            fake_deps(Arc::new(lock.clone())),
            every(Duration::from_millis(20)),
        );
        let names: BTreeSet<String> = Job::ALL.iter().map(Job::lock_name).collect();
        assert!(
            eventually(|| lock.granted().into_iter().collect::<BTreeSet<_>>() == names).await,
            "granted: {:?}",
            lock.granted()
        );
        jobs.shutdown(SHUTDOWN_GRACE).await;
        // Every lock taken was given back.
        assert!(names.iter().all(|n| !lock.is_held(n)));
        assert_eq!(lock.granted().len(), lock.released().len());
    }

    #[tokio::test]
    async fn a_tick_skips_while_another_runner_holds_the_lock() {
        let lock = FakeJobLock::new();
        let (run, started, _) = counted(Duration::ZERO);
        // Another runner holds the lock: ticks come and go, the job never runs.
        lock.hold(LOCK);
        let jobs = one(
            fake_deps(Arc::new(lock.clone())),
            Duration::from_millis(10),
            run,
        );
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(started.load(Ordering::SeqCst), 0);
        assert!(lock.granted().is_empty());
        // Once it lets go, the next tick runs the job.
        lock.free(LOCK);
        assert!(eventually(|| started.load(Ordering::SeqCst) >= 2).await);
        jobs.shutdown(SHUTDOWN_GRACE).await;
    }

    #[tokio::test]
    async fn a_panicking_run_is_caught_its_lock_given_back_and_the_job_runs_again() {
        let lock = FakeJobLock::new();
        let runs = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&runs);
        let run: Run = Arc::new(move |_, _| {
            let counted = Arc::clone(&counted);
            Box::pin(async move {
                if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("the first run fails");
                }
                JobReport::default()
            })
        });
        let jobs = one(
            fake_deps(Arc::new(lock.clone())),
            Duration::from_millis(10),
            run,
        );
        assert!(eventually(|| runs.load(Ordering::SeqCst) >= 3).await);
        jobs.shutdown(SHUTDOWN_GRACE).await;
        // Each run took the lock and gave it back, the panicking one included.
        assert!(!lock.is_held(LOCK));
        assert_eq!(lock.granted().len(), lock.released().len());
        assert!(lock.granted().len() >= 3);
    }

    #[tokio::test]
    async fn a_run_that_hangs_is_stopped_its_lock_given_back_and_the_job_runs_again() {
        let lock = FakeJobLock::new();
        let deps = fake_deps(Arc::new(lock.clone()));
        let (run, started, ended) = counted(Duration::from_secs(600));
        let mut jobs = Scheduler::idle();
        jobs.add(
            Arc::clone(&deps),
            Schedule {
                name: Job::StudioPublish.name(),
                lock: LOCK.to_owned(),
                every: Duration::from_millis(10),
                first: Duration::ZERO,
                limit: Duration::from_millis(30),
            },
            run,
        );
        assert!(eventually(|| started.load(Ordering::SeqCst) >= 3).await);
        jobs.shutdown(SHUTDOWN_GRACE).await;
        assert_eq!(ended.load(Ordering::SeqCst), 0);
        assert!(!lock.is_held(LOCK));
        assert_eq!(lock.granted().len(), lock.released().len());
        let health = &deps.ops_signals.read().jobs[Job::StudioPublish.name()];
        assert!(health.failed_total >= 3, "each is counted as failed");
        assert!(health.last_success_at.is_none());
    }

    #[test]
    fn every_job_has_a_limit_well_above_what_it_normally_takes() {
        for job in Job::ALL {
            assert!(job.time_limit() >= 15 * MINUTE, "{}", job.name());
            assert!(job.time_limit() <= 2 * HOUR, "{}", job.name());
        }
    }

    /// A job lock whose first request panics (a bug in the loop itself), granting afterwards.
    struct PanicsOnce {
        inner: FakeJobLock,
        panicked: AtomicBool,
    }

    // The port's async method, written out as the port's macro expands it.
    impl JobLock for PanicsOnce {
        fn try_acquire<'a, 'b, 'f>(
            &'a self,
            name: &'b str,
        ) -> Pin<Box<dyn Future<Output = Result<Option<Box<dyn JobGuard>>, AppError>> + Send + 'f>>
        where
            'a: 'f,
            'b: 'f,
            Self: 'f,
        {
            Box::pin(async move {
                if !self.panicked.swap(true, Ordering::SeqCst) {
                    panic!("the loop fails");
                }
                self.inner.try_acquire(name).await
            })
        }
    }

    #[tokio::test]
    async fn a_panicking_loop_is_started_again_after_one_interval() {
        let lock = Arc::new(PanicsOnce {
            inner: FakeJobLock::new(),
            panicked: AtomicBool::new(false),
        });
        let (run, started, _) = counted(Duration::ZERO);
        let jobs = one(fake_deps(lock.clone()), Duration::from_millis(20), run);
        assert!(eventually(|| started.load(Ordering::SeqCst) >= 2).await);
        assert!(lock.panicked.load(Ordering::SeqCst));
        jobs.shutdown(SHUTDOWN_GRACE).await;
    }

    #[tokio::test]
    async fn shutdown_waits_for_a_running_job_within_grace() {
        let lock = FakeJobLock::new();
        let (run, started, ended) = counted(Duration::from_millis(300));
        let jobs = one(
            fake_deps(Arc::new(lock.clone())),
            Duration::from_millis(10),
            run,
        );
        assert!(eventually(|| started.load(Ordering::SeqCst) == 1).await);
        let asked = std::time::Instant::now();
        jobs.shutdown(Duration::from_secs(5)).await;
        // The run under way finished (not cut short), no other started, and the lock is back.
        assert_eq!(ended.load(Ordering::SeqCst), 1);
        assert_eq!(started.load(Ordering::SeqCst), 1);
        assert!(asked.elapsed() < Duration::from_secs(5));
        assert!(!lock.is_held(LOCK));
        assert_eq!(lock.released(), [LOCK]);
    }

    #[tokio::test]
    async fn shutdown_aborts_a_run_that_outlives_the_grace() {
        let lock = FakeJobLock::new();
        let (run, started, ended) = counted(Duration::from_secs(30));
        let jobs = one(
            fake_deps(Arc::new(lock.clone())),
            Duration::from_millis(10),
            run,
        );
        assert!(eventually(|| started.load(Ordering::SeqCst) == 1).await);
        let asked = std::time::Instant::now();
        jobs.shutdown(Duration::from_millis(100)).await;
        assert!(asked.elapsed() < Duration::from_secs(5));
        assert_eq!(ended.load(Ordering::SeqCst), 0, "the run was aborted");
        // Its dropped guard gave the lock back.
        assert!(eventually(|| !lock.is_held(LOCK)).await);
    }
}

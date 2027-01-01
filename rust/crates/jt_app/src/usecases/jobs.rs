//! The scheduled jobs (spec §4.2 rule 2: deterministic jobs only; they keep connections alive and
//! records tidy, and never decide content): renewing expiring tokens, probing connections not
//! probed lately, polling NetGSM for delivery reports and for messages its webhook missed, and
//! purging what is past its retention.
//!
//! Each job is a function `run_<job>(deps, now) -> JobReport`, pure of scheduling: the binary's
//! scheduler calls it on a fixed interval, under the job's lock ([`Job::lock_name`],
//! [`crate::ports::JobLock`]) so that two runs of the same job never overlap. A job never fails
//! as a whole: each workspace, capability or line is a step of its own, and a step that fails is
//! logged and counted in [`JobReport::failed`] while the others go on. Every run ends with one
//! summary line naming the job and its counts (`info`, or `debug` when the run found nothing to
//! do); no log line, ledger entry or report ever holds a credential (a provider's reasons are
//! redacted when its errors are built).
//!
//! **Which workspaces.** `probe_all` and the NetGSM delivery-report poll run for `active`
//! workspaces only: they act at the provider on the tenant's behalf, which a workspace waiting
//! for payment or a suspended one does not get. The NetGSM inbox poll runs for `active` and
//! `pending_payment` workspaces, as the webhooks take in for them (NetGSM's hook and Meta's
//! routing both accept `active` and `pending_payment` and refuse `suspended`): it backs up the
//! inbound messages its webhook missed, so a payment hold does not lose them. `refresh_tokens`
//! runs for `active` and `pending_payment` workspaces too: renewing only keeps an existing grant
//! alive, and a payment hold must not turn into reconnecting every account. A suspended
//! workspace is left alone. The NetGSM polls go only to the workspaces holding a verified SMS
//! line, found with one platform-wide read before any of their transactions opens. The purges
//! run for every workspace, and so do the bridges' health checks (voice bridges, phones): they
//! only record that a bridge stopped reporting, whatever the workspace's status; and so does the
//! expiry of the phones' commands, which only ends what no bridge can take any more. The call
//! timers run every second for the workspaces with an agent's call on the line (one
//! platform-wide read), whatever their status: a call already on the line is always ended by
//! script.
//!
//! **Who.** What a job writes to the ledger is written by `Actor::System` with the component
//! `scheduler:<job name>`.

use crate::usecases::{ads, materials, results, social};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use jt_capability::{Capability, CapabilityId, Reach, StoredStatus};
use jt_connector::{
    ConnectorError, Credential, PBX_KINDS, ProbeResult, Provider, provider_for_kind,
    status_after_probe,
};
use jt_ledger::Actor;
use jt_tenancy::{WorkspaceId, WorkspaceStatus};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::Deps;
use super::bridges::kernel::{self, BridgeSpec};
use super::capabilities::{append, locked, version_in_force};
use super::connector::{
    RECONNECT_REQUIRED, object, open_credential, probe_locked, reconnect_required, seal_credential,
};
use super::webhook::{self, Delivery};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::connectors::{
    AppSync, Connector, DeliveryReports, DeliveryStatus, MessagingSender, OAuthFlow, Telephony,
};
use crate::ports::inbox::REQUEST_KEY_TTL;
use crate::ports::{CapabilityFilter, MAX_PENDING_JOBS, PROBE_RUN_RETENTION, TenantRepos};

/// A token is renewed once it expires within this time (or has expired).
pub const REFRESH_WITHIN: Duration = Duration::days(7);

/// A connection is probed again once its last probe is at least this old (or it has none).
pub const PROBE_AFTER: Duration = Duration::hours(1);

/// The most probes `probe_all` runs at once. A probe holds its capability's row lock, and so a
/// database connection, while it waits for the provider, so this also bounds the connections
/// the job holds.
pub const PROBE_CONCURRENCY: usize = 4;

/// The window each NetGSM inbox poll asks for, ending now. Polled hourly, so consecutive windows
/// overlap by an hour; what both find is stored once.
pub const INBOX_WINDOW: Duration = Duration::hours(2);

/// The capability kind of a NetGSM SMS line, whose credentials the polls use.
const SMS_LINE: &str = "sms_line";

/// The workspaces the jobs that act at a provider run for.
const ACTIVE: &[WorkspaceStatus] = &[WorkspaceStatus::Active];

/// The workspaces `refresh_tokens` runs for: a payment hold keeps its grants alive.
const RENEWING: &[WorkspaceStatus] = &[WorkspaceStatus::Active, WorkspaceStatus::PendingPayment];

/// The workspaces the NetGSM inbox poll runs for: those whose webhooks take in events
/// (`webhook::takes_routed_events`), so a payment hold keeps its inbound messages.
const RECEIVING: &[WorkspaceStatus] = &[WorkspaceStatus::Active, WorkspaceStatus::PendingPayment];

/// The workspaces `knowledge_settle` runs for: the knowledge base is kept while a payment is
/// pending (`strategy.*` runs then).
const SETTLING: &[WorkspaceStatus] = &[WorkspaceStatus::Active, WorkspaceStatus::PendingPayment];

/// Every workspace (the purges).
const EVERY: &[WorkspaceStatus] = &[
    WorkspaceStatus::Active,
    WorkspaceStatus::PendingPayment,
    WorkspaceStatus::Suspended,
];

/// What one run of a job did. What each count means depends on the job (see each `run_*`); in
/// every job `failed` counts the steps that could not be done, each logged with its reason.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobReport {
    /// What the run worked on.
    pub touched: u64,
    /// What it changed.
    pub changed: u64,
    /// What it left alone on purpose (changed meanwhile, or already there).
    pub skipped: u64,
    /// What it could not do.
    pub failed: u64,
}

/// The scheduled jobs, in the order they are listed everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Job {
    RefreshTokens,
    RefreshTenantHosts,
    ProbeAll,
    NetgsmDlrPoll,
    NetgsmInboxPoll,
    NetgsmCdrPoll,
    RepCallsFollow,
    MailInboxPoll,
    IysSync,
    PurgeRawBodies,
    PurgeOAuthPending,
    PurgeProbeRuns,
    OutboxRecover,
    InboxConsume,
    ResponseSla,
    SnoozeWake,
    StudioControl,
    StudioFilesCleanup,
    StudioPlan,
    StudioPublish,
    StudioPublishRecover,
    StudioMeasure,
    StudioReweight,
    VoiceBridgeHealth,
    CallTimers,
    PurgeCallCommands,
    DeviceBridgeHealth,
    DeviceCommandExpiry,
    DeviceFilePurge,
    ProspectsPurge,
    ResearchPlan,
    LeadDistribution,
    WhatsappAppSync,
    OutreachDispatch,
    CommentsPoll,
    PurgeRequestKeys,
    AgentWake,
    KnowledgeSettle,
    InboxAutoReply,
    OwnerNotices,
    InboxMedia,
    TiktokDmPoll,
    FlowRun,
    /// What the workspaces' own modules do with nobody there, each minute.
    OwnCode,
    SaleReport,
    /// Follows the workspaces' written rules for their public side, each minute: unwanted
    /// comments, comment rules that send by themselves, complaints and crises
    /// (`inbox::community::tick`).
    Community,
    ResultsWatch,
    /// Moves the showcase's paid modules on: trials that are over, modules not in place yet, the
    /// sellers' shares (`showcase_sales::tick`).
    ShowcaseSales,
    /// Keeps every module's records as they stood each day (`records::nightly`).
    ModuleSnapshots,
}

impl Job {
    /// Every job.
    pub const ALL: [Job; 49] = [
        Job::RefreshTokens,
        Job::RefreshTenantHosts,
        Job::ProbeAll,
        Job::NetgsmDlrPoll,
        Job::NetgsmInboxPoll,
        Job::NetgsmCdrPoll,
        Job::RepCallsFollow,
        Job::MailInboxPoll,
        Job::IysSync,
        Job::PurgeRawBodies,
        Job::PurgeOAuthPending,
        Job::PurgeProbeRuns,
        Job::OutboxRecover,
        Job::InboxConsume,
        Job::ResponseSla,
        Job::SnoozeWake,
        Job::StudioControl,
        Job::StudioFilesCleanup,
        Job::StudioPlan,
        Job::StudioPublish,
        Job::StudioPublishRecover,
        Job::StudioMeasure,
        Job::StudioReweight,
        Job::VoiceBridgeHealth,
        Job::CallTimers,
        Job::PurgeCallCommands,
        Job::DeviceBridgeHealth,
        Job::DeviceCommandExpiry,
        Job::DeviceFilePurge,
        Job::ProspectsPurge,
        Job::ResearchPlan,
        Job::LeadDistribution,
        Job::WhatsappAppSync,
        Job::OutreachDispatch,
        Job::CommentsPoll,
        Job::PurgeRequestKeys,
        Job::AgentWake,
        Job::KnowledgeSettle,
        Job::InboxAutoReply,
        Job::OwnerNotices,
        Job::InboxMedia,
        Job::TiktokDmPoll,
        Job::FlowRun,
        Job::OwnCode,
        Job::SaleReport,
        Job::Community,
        Job::ResultsWatch,
        Job::ShowcaseSales,
        Job::ModuleSnapshots,
    ];

    /// The module whose work the job does, if it does one's (owner 2026-12-18, one rule for
    /// every module, `modules::stops_when_removed`): a workspace that removed it is skipped
    /// (`workspaces` leaves it out, counted in `skipped`), and picked up again once it is
    /// installed. `None` for what keeps the workspace whole whatever is installed: taking in what
    /// arrives from outside (webhooks' backups, polls, consuming events, fetching media), keeping
    /// connections alive, purges, bridges' health, ending a call already on the line, the
    /// knowledge base. The studio's jobs keep their own rule (`modules::removed_lanes`,
    /// `StudioControl`), the inbox's automatic reply and the agents' wakes check the module
    /// themselves, and the module runners (`flow_run`) run only for installed modules.
    pub fn module(&self) -> Option<&'static str> {
        match self {
            Job::ResearchPlan => Some("prospects"),
            Job::OutreachDispatch => Some("outreach"),
            Job::LeadDistribution | Job::ResponseSla | Job::SnoozeWake => Some("inbox"),
            // Reporting a sale back to the ad platform is advertising's work.
            Job::SaleReport => Some(super::modules::ADS),
            Job::ResultsWatch => Some(super::modules::RESULTS),
            // The inbox or the comment replies: the job looks at both itself.
            Job::Community
            | Job::RefreshTokens
            | Job::RefreshTenantHosts
            | Job::ProbeAll
            | Job::NetgsmDlrPoll
            | Job::NetgsmInboxPoll
            | Job::NetgsmCdrPoll
            | Job::RepCallsFollow
            | Job::MailInboxPoll
            | Job::IysSync
            | Job::PurgeRawBodies
            | Job::PurgeOAuthPending
            | Job::PurgeProbeRuns
            | Job::OutboxRecover
            | Job::InboxConsume
            | Job::StudioControl
            | Job::StudioFilesCleanup
            | Job::StudioPlan
            | Job::StudioPublish
            | Job::StudioPublishRecover
            | Job::StudioMeasure
            | Job::StudioReweight
            | Job::VoiceBridgeHealth
            | Job::CallTimers
            | Job::PurgeCallCommands
            | Job::DeviceBridgeHealth
            | Job::DeviceCommandExpiry
            | Job::DeviceFilePurge
            | Job::ProspectsPurge
            | Job::WhatsappAppSync
            | Job::CommentsPoll
            | Job::PurgeRequestKeys
            | Job::AgentWake
            | Job::KnowledgeSettle
            | Job::InboxAutoReply
            | Job::OwnerNotices
            | Job::InboxMedia
            | Job::TiktokDmPoll
            | Job::FlowRun
            | Job::OwnCode
            | Job::ModuleSnapshots
            | Job::ShowcaseSales => None,
        }
    }

    /// How long one run may take. A run still going then is stuck: the scheduler stops it, says so
    /// and gives its lock back, so the next tick runs the job again. Whatever such a run left
    /// undecided is settled as after a server stop.
    pub fn time_limit(&self) -> std::time::Duration {
        const MINUTE: u64 = 60;
        // By name, so that a new job is given a limit on purpose.
        std::time::Duration::from_secs(match self {
            // One post after another, and a network may take minutes to accept a video.
            Job::StudioPublish => 120 * MINUTE,
            // They carry files or go through every account one by one.
            Job::StudioMeasure
            | Job::InboxMedia
            | Job::MailInboxPoll
            | Job::CommentsPoll
            | Job::ProbeAll
            | Job::FlowRun
            | Job::OwnCode
            | Job::ModuleSnapshots
            | Job::StudioFilesCleanup
            | Job::RefreshTokens => 45 * MINUTE,
            Job::RefreshTenantHosts
            | Job::NetgsmDlrPoll
            | Job::NetgsmInboxPoll
            | Job::NetgsmCdrPoll
            | Job::RepCallsFollow
            | Job::IysSync
            | Job::PurgeRawBodies
            | Job::PurgeOAuthPending
            | Job::PurgeProbeRuns
            | Job::OutboxRecover
            | Job::InboxConsume
            | Job::ResponseSla
            | Job::SnoozeWake
            | Job::StudioControl
            | Job::StudioPlan
            | Job::StudioPublishRecover
            | Job::StudioReweight
            | Job::VoiceBridgeHealth
            | Job::CallTimers
            | Job::PurgeCallCommands
            | Job::DeviceBridgeHealth
            | Job::DeviceCommandExpiry
            | Job::DeviceFilePurge
            | Job::ProspectsPurge
            | Job::ResearchPlan
            | Job::LeadDistribution
            | Job::WhatsappAppSync
            | Job::OutreachDispatch
            | Job::PurgeRequestKeys
            | Job::AgentWake
            | Job::KnowledgeSettle
            | Job::InboxAutoReply
            | Job::OwnerNotices
            | Job::TiktokDmPoll
            | Job::SaleReport
            | Job::Community
            | Job::ResultsWatch
            | Job::ShowcaseSales => 15 * MINUTE,
        })
    }

    /// The module a failing run is reported under ([`crate::gate::module_of`]'s names). It stops
    /// nothing, unlike [`Job::module`]: a job that runs whatever is installed still does some
    /// module's work, and that module is the one that suffers when it fails.
    pub fn reported_under(&self) -> &'static str {
        use crate::gate::{CORE, OWN_CODE};
        if let Some(module) = self.module() {
            return module;
        }
        match self {
            Job::NetgsmDlrPoll
            | Job::NetgsmInboxPoll
            | Job::MailInboxPoll
            | Job::InboxConsume
            | Job::InboxAutoReply
            | Job::InboxMedia
            | Job::TiktokDmPoll
            | Job::CommentsPoll
            | Job::WhatsappAppSync
            | Job::Community => "inbox",
            Job::NetgsmCdrPoll
            | Job::RepCallsFollow
            | Job::VoiceBridgeHealth
            | Job::CallTimers
            | Job::PurgeCallCommands => "calls",
            Job::IysSync => "outreach",
            Job::ProspectsPurge => "prospects",
            Job::StudioPlan
            | Job::StudioPublish
            | Job::StudioPublishRecover
            | Job::StudioMeasure
            | Job::StudioReweight => "social",
            Job::StudioFilesCleanup => super::modules::MATERIALS,
            Job::KnowledgeSettle => "strategy",
            Job::OwnCode => OWN_CODE,
            // By name, so that a new job is given a module on purpose; the last ones are answered
            // by `Job::module` above.
            Job::RefreshTokens
            | Job::RefreshTenantHosts
            | Job::ProbeAll
            | Job::PurgeRawBodies
            | Job::PurgeOAuthPending
            | Job::PurgeProbeRuns
            | Job::OutboxRecover
            | Job::StudioControl
            | Job::DeviceBridgeHealth
            | Job::DeviceCommandExpiry
            | Job::DeviceFilePurge
            | Job::PurgeRequestKeys
            | Job::AgentWake
            | Job::OwnerNotices
            | Job::FlowRun
            | Job::ShowcaseSales
            | Job::ModuleSnapshots
            | Job::ResearchPlan
            | Job::OutreachDispatch
            | Job::LeadDistribution
            | Job::ResponseSla
            | Job::SnoozeWake
            | Job::SaleReport
            | Job::ResultsWatch => CORE,
        }
    }

    /// The job's name, e.g. `"probe_all"`: in its lock's name, its log lines and its ledger
    /// entries' actor.
    pub fn name(&self) -> &'static str {
        match self {
            Job::RefreshTokens => "refresh_tokens",
            Job::RefreshTenantHosts => "refresh_tenant_hosts",
            Job::ProbeAll => "probe_all",
            Job::NetgsmDlrPoll => "netgsm_dlr_poll",
            Job::NetgsmInboxPoll => "netgsm_inbox_poll",
            Job::NetgsmCdrPoll => "netgsm_cdr_poll",
            Job::RepCallsFollow => "rep_calls_follow",
            Job::MailInboxPoll => "mail_inbox_poll",
            Job::IysSync => "iys_sync",
            Job::PurgeRawBodies => "purge_raw_bodies",
            Job::PurgeOAuthPending => "purge_oauth_pending",
            Job::PurgeProbeRuns => "purge_probe_runs",
            Job::OutboxRecover => "outbox_recover",
            Job::InboxConsume => "inbox_consume",
            Job::ResponseSla => "response_sla",
            Job::SnoozeWake => "snooze_wake",
            Job::StudioControl => "studio_control",
            Job::StudioFilesCleanup => "studio_files_cleanup",
            Job::StudioPlan => "studio_plan",
            Job::StudioPublish => "studio_publish",
            Job::StudioPublishRecover => "studio_publish_recover",
            Job::StudioMeasure => "studio_measure",
            Job::StudioReweight => "studio_reweight",
            Job::VoiceBridgeHealth => "voice_bridge_health",
            Job::CallTimers => "call_timers",
            Job::PurgeCallCommands => "purge_call_commands",
            Job::DeviceBridgeHealth => "device_bridge_health",
            Job::DeviceCommandExpiry => "device_command_expiry",
            Job::DeviceFilePurge => "device_file_purge",
            Job::ProspectsPurge => "prospects_purge",
            Job::ResearchPlan => "research_plan",
            Job::LeadDistribution => "lead_distribution",
            Job::WhatsappAppSync => "whatsapp_app_sync",
            Job::OutreachDispatch => "outreach_dispatch",
            Job::CommentsPoll => "comments_poll",
            Job::PurgeRequestKeys => "purge_request_keys",
            Job::AgentWake => "agent_wake",
            Job::KnowledgeSettle => "knowledge_settle",
            Job::InboxAutoReply => "inbox_auto_reply",
            Job::OwnerNotices => "owner_notices",
            Job::InboxMedia => "inbox_media",
            Job::TiktokDmPoll => "tiktok_dm_poll",
            Job::FlowRun => "flow_run",
            Job::OwnCode => "own_code",
            Job::SaleReport => "sale_report",
            Job::Community => "community",
            Job::ResultsWatch => "results_watch",
            Job::ShowcaseSales => "showcase_sales",
            Job::ModuleSnapshots => "module_snapshots",
        }
    }

    /// The name of the lock a run holds ([`crate::ports::JobLock`]): `jeeta.jobs.<name>`.
    pub fn lock_name(&self) -> String {
        format!("jeeta.jobs.{}", self.name())
    }

    /// Runs the job once at `now`.
    pub async fn run(&self, deps: &Deps, now: OffsetDateTime) -> JobReport {
        match self {
            Job::RefreshTokens => run_refresh_tokens(deps, now).await,
            Job::RefreshTenantHosts => run_refresh_tenant_hosts(deps, now).await,
            Job::ProbeAll => run_probe_all(deps, now).await,
            Job::NetgsmDlrPoll => run_netgsm_dlr_poll(deps, now).await,
            Job::NetgsmInboxPoll => run_netgsm_inbox_poll(deps, now).await,
            Job::NetgsmCdrPoll => run_netgsm_cdr_poll(deps, now).await,
            Job::RepCallsFollow => run_rep_calls_follow(deps, now).await,
            Job::MailInboxPoll => run_mail_inbox_poll(deps, now).await,
            Job::IysSync => run_iys_sync(deps, now).await,
            Job::PurgeRawBodies => run_purge_raw_bodies(deps, now).await,
            Job::PurgeOAuthPending => run_purge_oauth_pending(deps, now).await,
            Job::PurgeProbeRuns => run_purge_probe_runs(deps, now).await,
            Job::OutboxRecover => run_outbox_recover(deps, now).await,
            Job::InboxConsume => run_inbox_consume(deps, now).await,
            Job::ResponseSla => run_response_sla(deps, now).await,
            Job::SnoozeWake => run_snooze_wake(deps, now).await,
            Job::StudioControl => run_studio_control(deps).await,
            Job::StudioFilesCleanup => run_studio_files_cleanup(deps).await,
            Job::StudioPlan => run_studio_plan(deps, now).await,
            Job::StudioMeasure | Job::StudioReweight => run_studio_learning(deps, *self, now).await,
            Job::StudioPublish | Job::StudioPublishRecover => {
                run_studio_publications(deps, *self).await
            }
            Job::VoiceBridgeHealth => run_voice_bridge_health(deps, now).await,
            Job::CallTimers => run_call_timers(deps, now).await,
            Job::PurgeCallCommands => run_purge_call_commands(deps, now).await,
            Job::DeviceBridgeHealth => run_device_bridge_health(deps, now).await,
            Job::DeviceCommandExpiry => run_device_command_expiry(deps, now).await,
            Job::DeviceFilePurge => run_device_file_purge(deps, now).await,
            Job::ProspectsPurge => run_prospects_purge(deps, now).await,
            Job::ResearchPlan => run_research_plan(deps, now).await,
            Job::LeadDistribution => run_lead_distribution(deps, now).await,
            Job::WhatsappAppSync => run_whatsapp_app_sync(deps, now).await,
            Job::OutreachDispatch => run_outreach_dispatch(deps, now).await,
            Job::CommentsPoll => run_comments_poll(deps, now).await,
            Job::PurgeRequestKeys => run_purge_request_keys(deps, now).await,
            Job::AgentWake => run_agent_wake(deps, now).await,
            Job::KnowledgeSettle => run_knowledge_settle(deps, now).await,
            Job::InboxAutoReply => run_inbox_auto_reply(deps, now).await,
            Job::OwnerNotices => run_owner_notices(deps, now).await,
            Job::InboxMedia => run_inbox_media(deps, now).await,
            Job::TiktokDmPoll => run_tiktok_dm_poll(deps, now).await,
            Job::FlowRun => run_flow_run(deps, now).await,
            Job::OwnCode => run_own_code(deps, now).await,
            Job::SaleReport => run_sale_report(deps, now).await,
            Job::Community => run_community(deps, now).await,
            Job::ResultsWatch => run_results_watch(deps, now).await,
            Job::ShowcaseSales => run_showcase_sales(deps, now).await,
            Job::ModuleSnapshots => run_module_snapshots(deps, now).await,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// refresh_tokens
// ---------------------------------------------------------------------------------------------

/// Renews the tokens that are due, in every `active` or `pending_payment` workspace: each live
/// connector capability (not retired, sealed credentials, a provider adapter here) whose token
/// expires within [`REFRESH_WITHIN`] of `now` by its public facts
/// (`connector_public.access.expires_at`; no sealed credential is opened to choose), and every
/// `x` and `tiktok` capability whatever its expiry (X rotates its refresh token at each use;
/// TikTok's adapter renews a day-long access token when it nears its end).
///
/// A capability waiting for its owner to reconnect (`connector_public.reconnect_required`) is
/// left alone, unless it is X's or TikTok's: their access tokens live two hours and a day, so a
/// probe made after one lapsed (the server was down, the platform's client secret was wrong for a
/// while) flags the capability although its refresh token still holds; renewing is what brings
/// it back. A LinkedIn credential has a refresh token only when LinkedIn grants the app
/// programmatic refresh; without one the adapter has nothing to renew, and the capability lapses
/// into a reconnection when its 60 days are up. A WhatsApp number connected through the WhatsApp
/// Business app's sign-in (its asset says so, [`super::connector::flow_of`]) is never renewed: its
/// token is the business's own, kept as it is.
///
/// **Compare and swap.** The sealed credential is read in a transaction of its own, the provider
/// is asked with no transaction open, and the answer is written in a second transaction that
/// locks the capability and goes on only while it still holds the very sealed bytes read first
/// and is not retired. Otherwise someone changed it meanwhile (the owner reconnected, entered
/// new credentials, retired it), the answer is about a credential that is gone, and nothing is
/// written: `skipped`.
///
/// What the provider answers:
/// - a fresh credential: sealed in place of the old one, `connector_public.access` (its expiry
///   and scopes) rewritten from it and `reconnect_required` cleared (a fresh credential is
///   sealed); `changed`. A capability that was flagged or `unreachable` is then probed at once,
///   as `connector.probe` does, so its status follows the new credential. A renewal is routine:
///   no ledger entry of its own. Should the write fail (the database, not a lost
///   compare-and-swap), it is tried once more, the provider may already have retired the old
///   credential; failing again, it is logged as an error and counted in `failed`;
/// - nothing to renew: nothing written;
/// - `Auth` (the provider no longer accepts the login): the capability turns `unreachable`
///   ([`jt_connector::status_after_probe`] with that error) and `reconnect_required` is set;
///   `connector.refresh_failed` (`{kind_key, error_kind}`) is written only when the flag flips,
///   so an X capability refused hour after hour is ledgered once; `failed`, and `changed` when
///   anything was written;
/// - any other error (busy, unreachable, refused for another reason): logged, nothing written;
///   `failed`.
///
/// `touched` counts the capabilities whose token was put to the provider.
pub async fn run_refresh_tokens(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::RefreshTokens;
    let mut report = JobReport::default();
    for (ws, capabilities) in connected_capabilities(deps, job, RENEWING, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        for capability in capabilities.iter().filter(|c| due_for_refresh(c, now)) {
            let Some(connector) = adapter_of(deps, capability) else {
                continue;
            };
            report.touched += 1;
            match refresh_one(deps, &ctx, capability, connector.as_ref()).await {
                Ok(Refreshed::Unchanged) => {}
                Ok(Refreshed::Rotated) => report.changed += 1,
                Ok(Refreshed::Superseded) => report.skipped += 1,
                Ok(Refreshed::Unsaved) => report.failed += 1,
                Ok(Refreshed::Refused {
                    error,
                    wrote,
                    flipped,
                }) => {
                    report.failed += 1;
                    if wrote {
                        report.changed += 1;
                    }
                    tracing::warn!(
                        job = job.name(),
                        workspace_id = %ws,
                        capability_id = %capability.id,
                        kind_key = %capability.kind_key,
                        error_kind = error.kind(),
                        first = flipped,
                        "the provider refused the login: the capability must be reconnected"
                    );
                }
                Ok(Refreshed::Failed(e)) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(capability.id), &Failure::Provider(e));
                }
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(capability.id), &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

/// Whether `capability`'s token is due for renewal at `now` (see [`run_refresh_tokens`]).
fn due_for_refresh(capability: &Capability, now: OffsetDateTime) -> bool {
    // X and TikTok: every run, flagged or not (a refresh token outlives a lapsed access token:
    // X's live two hours, TikTok's a day; the TikTok adapter renews only near expiry).
    if matches!(
        provider_for_kind(&capability.kind_key),
        Some(Provider::X | Provider::Tiktok)
    ) {
        return true;
    }
    if reconnect_required(capability) {
        return false;
    }
    // The business's own token from the WhatsApp Business app's sign-in is kept as it is (spec
    // D4): never exchanged as a user token. Its lapse shows as a failed probe, asking for a
    // reconnection through the same sign-in.
    if super::connector::flow_of(capability) == Some(OAuthFlow::WhatsappBusinessApp) {
        return false;
    }
    // Nor is an Instagram Unified Login token renewed: Meta documents no way that is sure to.
    if super::connector::unified_account(capability) {
        return false;
    }
    public_time(&capability.connector_public["access"]["expires_at"])
        .is_some_and(|at| at - now <= REFRESH_WITHIN)
}

/// What became of one capability's renewal.
enum Refreshed {
    /// The provider had nothing to renew.
    Unchanged,
    /// A fresh credential was sealed.
    Rotated,
    /// The capability changed meanwhile; nothing was written.
    Superseded,
    /// The provider gave a fresh credential that could not be saved, twice (logged as an error).
    Unsaved,
    /// The provider refused the login (`Auth`): marked unreachable, to be reconnected. `wrote`
    /// when the status or the flag changed, `flipped` when the flag did (and the ledger entry was
    /// written).
    Refused {
        error: ConnectorError,
        wrote: bool,
        flipped: bool,
    },
    /// The provider failed otherwise; nothing was written.
    Failed(ConnectorError),
}

/// Renews `capability`'s token with `connector` (see [`run_refresh_tokens`]).
async fn refresh_one(
    deps: &Deps,
    ctx: &Ctx,
    capability: &Capability,
    connector: &dyn Connector,
) -> Result<Refreshed, AppError> {
    let (ws, id) = (ctx.workspace_id, capability.id);
    // Read in a transaction of its own, ended before the provider is asked.
    let read = {
        let mut repos = deps.uow.tenant(ws).await?;
        repos.capabilities().read_sealed(id).await?
    };
    let Some(read) = read else {
        return Ok(Refreshed::Superseded);
    };
    let credential = open_credential(deps, ws, &read)?;
    let answer = connector.refresh(&credential).await;
    drop(credential);

    match answer {
        Ok(None) => Ok(Refreshed::Unchanged),
        Ok(Some(fresh)) => save_fresh(deps, ctx, id, &read, fresh).await,
        Err(error @ ConnectorError::Auth { .. }) => refused(deps, ctx, id, &read, error).await,
        Err(e) => Ok(Refreshed::Failed(e)),
    }
}

/// Seals `fresh` in place of `read` (see [`run_refresh_tokens`]): the write tried twice, then the
/// capability probed when it was down.
async fn save_fresh(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    read: &[u8],
    fresh: Credential,
) -> Result<Refreshed, AppError> {
    let sealed = seal_credential(deps, ctx, &fresh)?;
    let access = fresh.redact_for_public();
    drop(fresh);
    let mut saved = write_fresh(deps, ctx, id, read, &sealed, &access).await;
    if let Err(e) = &saved {
        tracing::warn!(
            job = Job::RefreshTokens.name(),
            workspace_id = %ctx.workspace_id,
            capability_id = %id,
            code = e.code.as_str(),
            "a renewed credential could not be saved; trying once more"
        );
        saved = write_fresh(deps, ctx, id, read, &sealed, &access).await;
    }
    match saved {
        Ok(None) => Ok(Refreshed::Superseded),
        Ok(Some(was_down)) => {
            if was_down && let Err(e) = probe_locked(deps, ctx, id, false).await {
                // The renewal holds; the next probe tells the status.
                step_failed(
                    Job::RefreshTokens,
                    ctx.workspace_id,
                    Some(id),
                    &Failure::App(e),
                );
            }
            Ok(Refreshed::Rotated)
        }
        Err(e) => {
            tracing::error!(
                job = Job::RefreshTokens.name(),
                tags.module = Job::RefreshTokens.reported_under(),
                workspace_id = %ctx.workspace_id,
                capability_id = %id,
                code = e.code.as_str(),
                "a renewed credential could not be saved: the provider may already have retired \
                 the old one, so the capability may have to be reconnected"
            );
            Ok(Refreshed::Unsaved)
        }
    }
}

/// One attempt at sealing a renewed credential: `None` when the capability changed since `read`
/// (nothing written), else whether it was down (flagged or `unreachable`) before.
async fn write_fresh(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    read: &[u8],
    sealed: &[u8],
    access: &Value,
) -> Result<Option<bool>, AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let Some(mut current) = still_holding(repos.as_mut(), id, read).await? else {
        return Ok(None);
    };
    let was_down = reconnect_required(&current) || current.status == StoredStatus::Unreachable;
    let mut public = object(&current.connector_public);
    // The renewal is the same app's token: the app that issued it stays recorded.
    let mut access = access.clone();
    if let Some(app) = current.connector_public["access"].get("app").cloned()
        && let Value::Object(fields) = &mut access
    {
        fields.insert("app".to_owned(), app);
    }
    public.insert("access".to_owned(), access);
    public.insert(RECONNECT_REQUIRED.to_owned(), json!(false));
    current.connector_public = Value::Object(public);
    current.updated_at = ctx.now;
    repos.capabilities().update(current).await?;
    repos
        .capabilities()
        .set_sealed(id, Some(sealed.to_vec()), ctx.now)
        .await?;
    repos.commit().await?;
    Ok(Some(was_down))
}

/// Records the provider's refusal of `read`'s login (see [`run_refresh_tokens`]).
async fn refused(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    read: &[u8],
    error: ConnectorError,
) -> Result<Refreshed, AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let Some(mut current) = still_holding(repos.as_mut(), id, read).await? else {
        return Ok(Refreshed::Superseded);
    };
    let flipped = !reconnect_required(&current);
    let status = status_after_probe(current.status, &ProbeResult::failure(0, error.clone()));
    if !flipped && status == current.status {
        // Already waiting for its owner: nothing new to write or to ledger.
        return Ok(Refreshed::Refused {
            error,
            wrote: false,
            flipped,
        });
    }
    current.status = status;
    let mut public = object(&current.connector_public);
    public.insert(RECONNECT_REQUIRED.to_owned(), json!(true));
    current.connector_public = Value::Object(public);
    current.updated_at = ctx.now;
    let kind_key = current.kind_key.clone();
    repos.capabilities().update(current).await?;
    if flipped {
        let in_force = version_in_force(repos.as_mut()).await?;
        append(
            repos.as_mut(),
            ctx,
            "connector.refresh_failed",
            "capability",
            id,
            in_force,
            json!({ "kind_key": kind_key, "error_kind": error.kind() }),
        )
        .await?;
    }
    repos.commit().await?;
    Ok(Refreshed::Refused {
        error,
        wrote: true,
        flipped,
    })
}

/// Capability `id`, locked, when it still holds exactly the sealed credential `read` and is not
/// retired; `None` when either changed since `read` was read.
async fn still_holding(
    repos: &mut dyn TenantRepos,
    id: CapabilityId,
    read: &[u8],
) -> Result<Option<Capability>, AppError> {
    let capability = locked(repos, id).await?;
    let sealed = repos.capabilities().read_sealed(id).await?;
    let same = capability.status != StoredStatus::Retired && sealed.as_deref() == Some(read);
    Ok(same.then_some(capability))
}

// ---------------------------------------------------------------------------------------------
// probe_all
// ---------------------------------------------------------------------------------------------

/// Probes, in every active workspace, each live connector capability (not retired, sealed
/// credentials, a provider adapter here; a declared capability without credentials is never
/// probed) whose last probe (`connector_public.health.at`) is [`PROBE_AFTER`] old or older, or
/// that was never probed. At most [`PROBE_CONCURRENCY`] probes run at once. A capability waiting
/// to be reconnected is probed too: a NetGSM line refused for its IP allowlist (`auth`) recovers
/// once the owner fixes the allowlist, and a failing probe that leaves the status as it was
/// writes no ledger entry.
///
/// Each probe is the one `connector.probe` runs (the capability locked while the provider is
/// asked, the run logged, the status following the result, `health` and `reconnect_required`
/// updated, a success verifying the account it binds, `connector.probe` written only when the
/// status changed), by the scheduler instead of a person or an agent.
///
/// `touched` counts the capabilities due, `changed` those whose status the probe moved, `skipped`
/// those that changed meanwhile (retired, or their credentials removed), `failed` those that
/// could not be probed (their credentials could not be opened, a database error, a panic).
pub async fn run_probe_all(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::ProbeAll;
    let mut report = JobReport::default();
    let semaphore = Arc::new(Semaphore::new(PROBE_CONCURRENCY));
    let mut probes = JoinSet::new();
    let mut which = HashMap::new();
    for (ws, capabilities) in connected_capabilities(deps, job, ACTIVE, &mut report).await {
        for capability in capabilities
            .into_iter()
            .filter(|c| due_for_probe(c, now) && adapter_of(deps, c).is_some())
        {
            report.touched += 1;
            // Waits while four probes are out; the semaphore is never closed.
            let Ok(permit) = Arc::clone(&semaphore).acquire_owned().await else {
                break;
            };
            let deps = deps.clone();
            let ctx = system_ctx(job, ws, now);
            let (id, previous) = (capability.id, capability.status);
            let task = probes.spawn(crate::work::beside(async move {
                let _permit = permit;
                (previous, probe_locked(&deps, &ctx, id, false).await)
            }));
            which.insert(task.id(), (ws, id));
        }
    }
    while let Some(joined) = probes.join_next_with_id().await {
        match joined {
            Ok((_, (previous, Ok(out)))) => {
                if out.status != previous {
                    report.changed += 1;
                }
            }
            Ok((_, (_, Err(e)))) if matches!(e.code, ErrorCode::Conflict | ErrorCode::NotFound) => {
                report.skipped += 1;
            }
            Ok((task, (_, Err(e)))) => {
                report.failed += 1;
                if let Some((ws, id)) = which.get(&task) {
                    step_failed(job, *ws, Some(*id), &Failure::App(e));
                }
            }
            Err(e) => {
                report.failed += 1;
                let (ws, id) = which.get(&e.id()).copied().unzip();
                tracing::error!(
                    job = job.name(),
                    tags.module = job.reported_under(),
                    workspace_id = ws.map(|w| w.to_string()).as_deref().unwrap_or("-"),
                    capability_id = id.map(|c| c.to_string()).as_deref().unwrap_or("-"),
                    "a probe panicked"
                );
            }
        }
    }
    finish(job, report)
}

/// Whether `capability` is due for a probe at `now` (see [`run_probe_all`]).
fn due_for_probe(capability: &Capability, now: OffsetDateTime) -> bool {
    public_time(&capability.connector_public["health"]["at"])
        .is_none_or(|at| now - at >= PROBE_AFTER)
}

// ---------------------------------------------------------------------------------------------
// NetGSM polls
// ---------------------------------------------------------------------------------------------

/// Asks each verified SMS capability in active workspaces about its own pending jobs only.
/// Both the pending read and status write are scoped by workspace and capability, even when
/// different accounts use the same provider job id. Provider I/O holds no transaction.
/// The Postgres repository remains a stub until M2b adds outbound job storage.
///
/// `touched` counts jobs asked about, `changed` statuses recorded, and `failed` the capabilities
/// whose pending jobs, reports or statuses could not be read or written.
pub async fn run_netgsm_dlr_poll(deps: &Deps, _now: OffsetDateTime) -> JobReport {
    let job = Job::NetgsmDlrPoll;
    let mut report = JobReport::default();
    let Some(reports) = deps.connectors.delivery_reports(Provider::Netgsm) else {
        return finish(job, report);
    };
    for ws in netgsm_workspaces(deps, job, ACTIVE, &[SMS_LINE], &mut report).await {
        let lines = match live_connector_capabilities(deps, ws).await {
            Ok(capabilities) => verified_lines(&capabilities),
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for line in lines {
            let pending = match pending_jobs(deps, ws, line).await {
                Ok(pending) => pending,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(line), &Failure::App(e));
                    continue;
                }
            };
            if pending.is_empty() {
                continue;
            }
            report.touched += pending.len() as u64;
            let statuses = match report_for(deps, reports.as_ref(), ws, line, &pending).await {
                Ok(heard) => heard,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(line), &e);
                    continue;
                }
            };
            if statuses.is_empty() {
                continue;
            }
            let heard = statuses.len() as u64;
            match record_statuses(deps, ws, line, statuses).await {
                Ok(()) => report.changed += heard,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(line), &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

/// The job ids awaiting a delivery report for `capability_id` in `ws`.
async fn pending_jobs(
    deps: &Deps,
    ws: WorkspaceId,
    capability_id: CapabilityId,
) -> Result<Vec<String>, AppError> {
    let mut repos = deps.uow.tenant(ws).await?;
    repos
        .outbound_jobs()
        .pending_job_ids(ws, capability_id, MAX_PENDING_JOBS)
        .await
}

/// The delivery reports of `jobs`, asked with line `line`'s credentials.
async fn report_for(
    deps: &Deps,
    reports: &dyn DeliveryReports,
    ws: WorkspaceId,
    line: CapabilityId,
    jobs: &[String],
) -> Result<Vec<DeliveryStatus>, Failure> {
    let Some(credential) = read_credential(deps, ws, line).await? else {
        return Ok(Vec::new());
    };
    let heard = reports.report(&credential, jobs).await;
    drop(credential);
    heard.map_err(Failure::Provider)
}

/// Records `statuses` for `capability_id` in `ws`.
async fn record_statuses(
    deps: &Deps,
    ws: WorkspaceId,
    capability_id: CapabilityId,
    statuses: Vec<DeliveryStatus>,
) -> Result<(), AppError> {
    let mut repos = deps.uow.tenant(ws).await?;
    repos
        .outbound_jobs()
        .record_status(ws, capability_id, statuses)
        .await?;
    repos.commit().await
}

/// Reads NetGSM's inbox backup, in every active or pending-payment workspace (those whose
/// webhooks take in events, [`webhook::takes_routed_events`]) holding a verified SMS line (found as for [`run_netgsm_dlr_poll`]),
/// for each such line (with sealed credentials): the messages that
/// arrived in the [`INBOX_WINDOW`] ending at `now`, both ends always given. Each is stored as an
/// inbound event of NetGSM attached to that line, received at `now`, under the id NetGSM's
/// webhook gives the same message (`netgsm-mo:<gorevid>`), so a message the webhook (or an
/// earlier poll) already stored is not stored again. The provider is asked with no transaction
/// open.
///
/// `touched` counts the lines polled, `changed` the events newly stored, `skipped` those already
/// there, `failed` the lines whose poll or storing failed.
pub async fn run_netgsm_inbox_poll(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::NetgsmInboxPoll;
    let mut report = JobReport::default();
    let Some(reports) = deps.connectors.delivery_reports(Provider::Netgsm) else {
        return finish(job, report);
    };
    for ws in netgsm_workspaces(deps, job, RECEIVING, &[SMS_LINE], &mut report).await {
        let lines = match live_connector_capabilities(deps, ws).await {
            Ok(capabilities) => verified_lines(&capabilities),
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for line in lines {
            report.touched += 1;
            match poll_inbox(deps, reports.as_ref(), ws, line, now).await {
                Ok(deliveries) => {
                    for delivery in deliveries {
                        match delivery {
                            Delivery::Stored(_) => report.changed += 1,
                            Delivery::Duplicate
                            | Delivery::Unrouted
                            | Delivery::Inactive
                            | Delivery::Disabled
                            | Delivery::Superseded => report.skipped += 1,
                        }
                    }
                }
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(line), &e);
                }
            }
        }
    }
    finish(job, report)
}

/// Polls line `line`'s inbox for the window ending at `now` and stores what it finds.
async fn poll_inbox(
    deps: &Deps,
    reports: &dyn DeliveryReports,
    ws: WorkspaceId,
    line: CapabilityId,
    now: OffsetDateTime,
) -> Result<Vec<Delivery>, Failure> {
    let Some(credential) = read_credential(deps, ws, line).await? else {
        return Ok(Vec::new());
    };
    let drafts = reports.inbox(&credential, now - INBOX_WINDOW, now).await;
    drop(credential);
    let drafts = drafts.map_err(Failure::Provider)?;
    let mut repos = deps.uow.tenant(ws).await?;
    let out = webhook::store_polled(
        deps,
        repos.as_mut(),
        ws,
        Provider::Netgsm,
        Some(line),
        drafts,
        now,
    )
    .await?;
    repos.commit().await?;
    Ok(out)
}

/// The workspaces in one of `statuses` holding a verified capability of one of `kinds` (an SMS
/// line, a PBX) with sealed credentials, read in one platform-wide transaction; none (and one failure
/// counted) when they cannot be read.
async fn netgsm_workspaces(
    deps: &Deps,
    job: Job,
    statuses: &[WorkspaceStatus],
    kinds: &[&str],
    report: &mut JobReport,
) -> Vec<WorkspaceId> {
    let listed = async {
        let mut platform = deps.uow.platform().await?;
        let taken: BTreeSet<WorkspaceId> = platform
            .workspaces_list()
            .await?
            .into_iter()
            .filter(|w| statuses.contains(&w.status))
            .map(|w| w.id)
            .collect();
        let with_line = platform.workspaces_with_verified(kinds).await?;
        Ok::<_, AppError>(
            with_line
                .into_iter()
                .filter(|ws| taken.contains(ws))
                .collect(),
        )
    };
    match listed.await {
        Ok(workspaces) => workspaces,
        Err(e) => {
            report.failed += 1;
            tracing::warn!(
                job = job.name(),
                code = e.code.as_str(),
                "the workspaces could not be listed"
            );
            Vec::new()
        }
    }
}

/// The safety net of TikTok's direct messages (`inbox::tiktok`): in every workspace that takes
/// routed events (`active`, `pending_payment`) and holds a verified `tiktok_dm` capability, each
/// such capability's conversations TikTok lists as active within `inbox::tiktok::POLL_WINDOW` of
/// `now` that changed since they were last read, at most `inbox::tiktok::MAX_POLLED_CONVERSATIONS`
/// of them a run (half the newest, half the oldest: `inbox::tiktok::poll_capability`), read back
/// and their messages stored once (a webhook's read-back of the same messages stores nothing
/// twice). The provider is asked with no transaction open. Bounded: per capability and run, one
/// listing (TikTok's two conversation types) and at most that many reads.
///
/// `touched` counts the conversations read, `changed` the messages newly stored, `skipped` the
/// conversations not changed since and the messages already there, `failed` the listings and
/// reads that failed.
pub async fn run_tiktok_dm_poll(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::TiktokDmPoll;
    let mut report = JobReport::default();
    if deps.connectors.chat_reader(Provider::Tiktok).is_none() {
        return finish(job, report);
    }
    let kind = super::inbox::tiktok::KIND;
    for ws in netgsm_workspaces(deps, job, RECEIVING, &[kind], &mut report).await {
        let capabilities = match live_connector_capabilities(deps, ws).await {
            Ok(capabilities) => capabilities,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for c in capabilities
            .into_iter()
            .filter(|c| c.kind_key == kind && c.status == StoredStatus::Verified)
        {
            super::inbox::tiktok::poll_capability(deps, ws, c.id, now, &mut report).await;
        }
    }
    finish(job, report)
}

/// The records that wait for the builtin modules' own work, in every `active` workspace
/// (`usecases::intake`), then the module graph's runners (`flow_run`): in every one holding a verified
/// `tool_mcp` capability, each enabled runner calls its tool with the records waiting for its
/// module (`usecases::flow_run::run_workspace`), with no transaction open during a call.
///
/// `touched` counts the records sent, `changed` those the tool answered, `skipped` those marked
/// skipped, `failed` the runners stopped for the run (the tool unreachable) and the workspaces
/// that failed.
pub async fn run_flow_run(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::FlowRun;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        match super::intake::run_workspace(deps, ws, now).await {
            Ok(r) => {
                report.touched += r.used + r.skipped;
                report.changed += r.used;
                report.skipped += r.skipped;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    if deps.connectors.shop().is_none() {
        return finish(job, report);
    }
    let kind = super::flow_run::TOOL_KIND;
    for ws in netgsm_workspaces(deps, job, ACTIVE, &[kind], &mut report).await {
        match super::flow_run::run_workspace(deps, ws).await {
            Ok(r) => {
                report.touched += r.sent;
                report.changed += r.used;
                report.skipped += r.skipped;
                report.failed += r.stopped;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// What the workspaces' own modules do with nobody there (`usecases::own_code::turn`), in every
/// `active` workspace that has any.
///
/// `touched` counts what ran, `failed` the workspaces whose turn failed; a module's own failure is
/// kept with the module and counted nowhere here.
pub async fn run_own_code(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::OwnCode;
    let mut report = JobReport::default();
    let holding = match deps.own_code.workspaces().await {
        Ok(holding) => holding,
        Err(e) => {
            tracing::warn!(
                code = e.code.as_str(),
                "the own modules could not be listed"
            );
            report.failed += 1;
            vec![]
        }
    };
    if holding.is_empty() {
        return finish(job, report);
    }
    let mut active = workspaces(deps, job, ACTIVE, &mut report).await;
    active.retain(|ws| holding.contains(ws));
    // Two at a time: one workspace's slow modules do not hold the others' back.
    let (mut turns, mut active) = (JoinSet::new(), active.into_iter());
    loop {
        while turns.len() < 2
            && let Some(ws) = active.next()
        {
            let deps = deps.clone();
            turns.spawn(crate::work::beside(async move {
                if let Err(e) = super::showcase_updates::arrive(&deps, ws, now).await {
                    tracing::warn!(error = %e, "newer versions of store modules did not arrive");
                }
                if let Err(e) = super::showcase_records::clear_up(&deps, ws, now).await {
                    tracing::warn!(error = %e, "records of modules that are gone were not looked at");
                }
                (ws, super::own_code::turn(&deps, ws, now).await)
            }));
        }
        match turns.join_next().await {
            None => return finish(job, report),
            Some(Ok((_, Ok(ran)))) => report.touched += ran,
            Some(Ok((ws, Err(e)))) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
            Some(Err(_)) => report.failed += 1,
        }
    }
}

/// Won sales reported back to the ad platform that brought their customer
/// (`usecases::ads::conversions`): in every `active` workspace with advertising installed, each
/// sale waiting for advertising is reported once or settled with its reason; one waiting for the
/// connection's permission is tried again on the next run. The platform is never called with a
/// transaction open.
///
/// `touched` counts the sales sent, `changed` those the platform took, `skipped` those settled
/// without reporting, `failed` the workspaces that failed.
pub async fn run_sale_report(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::SaleReport;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        match super::ads::conversions::run_workspace(deps, ws, now).await {
            Ok(r) => {
                report.touched += r.sent;
                report.changed += r.reported;
                report.skipped += r.skipped;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Follows each active workspace's written rules for its public side
/// (`inbox::community::tick::run_workspace`).
pub async fn run_community(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::Community;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        report.touched += 1;
        match super::inbox::community::tick::run_workspace(deps, ws, now).await {
            Ok(t) => {
                report.changed += t.done;
                report.failed += t.failed;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Looks at what the people who run each workspace should know the same day (numbers that stopped
/// coming, jumps, work nobody took, an agent that stopped coming) and mails it, and the reports
/// written since (`usecases::results::watch`, `mail`).
pub async fn run_results_watch(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::ResultsWatch;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        report.touched += 1;
        // A look that fails holds no report back.
        for step in [
            super::results::watch::look(deps, ws, now).await,
            super::results::mail::run(deps, ws, now).await,
        ] {
            match step {
                Ok(n) => report.changed += n,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, None, &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

/// How far back the PBX's call records are read on each poll.
pub const CDR_WINDOW: Duration = Duration::hours(2);

/// Reads, in every receiving workspace with a verified PBX ([`PBX_KINDS`]), its call records of
/// the [`CDR_WINDOW`] ending at `now` (`Telephony::call_records`, outside any transaction) and
/// stores each as a `cdr` call event of that capability. A record the PBX also pushed has the
/// same external id (`netgsm-call:<id>:cdr`) and is skipped as a duplicate; the inbox consumer
/// then fills the call's session in (duration, recording, cost). NetGSM answers it only to a
/// server whose IP is on the account's allowed list; a refusal is counted as a failed step.
pub async fn run_netgsm_cdr_poll(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::NetgsmCdrPoll;
    let mut report = JobReport::default();
    for ws in netgsm_workspaces(deps, job, RECEIVING, PBX_KINDS, &mut report).await {
        let pbxes: Vec<(CapabilityId, Provider)> = match live_connector_capabilities(deps, ws).await
        {
            Ok(capabilities) => capabilities
                .iter()
                .filter(|c| {
                    PBX_KINDS.contains(&c.kind_key.as_str()) && c.status == StoredStatus::Verified
                })
                .filter_map(|c| Some((c.id, provider_for_kind(&c.kind_key)?)))
                .collect(),
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for (pbx, provider) in pbxes {
            let Some(telephony) = deps.connectors.telephony(provider) else {
                continue;
            };
            report.touched += 1;
            match poll_call_records(deps, telephony.as_ref(), provider, ws, pbx, now).await {
                Ok(deliveries) => {
                    for delivery in deliveries {
                        match delivery {
                            Delivery::Stored(_) => report.changed += 1,
                            Delivery::Duplicate
                            | Delivery::Unrouted
                            | Delivery::Inactive
                            | Delivery::Disabled
                            | Delivery::Superseded => report.skipped += 1,
                        }
                    }
                }
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(pbx), &e);
                }
            }
        }
    }
    finish(job, report)
}

/// Follows the reps' calls that are on the line, every minute: a workspace whose PBX pushes no
/// events would otherwise hear of a call's end at the next hourly poll. Each PBX carrying such a
/// call has its call records read once, stored as [`run_netgsm_cdr_poll`] stores them (the inbox
/// consumer ends the call); a PBX with none is not asked, as NetGSM answers two queries a minute.
/// A call the PBX has no record of [`CDR_WINDOW`] after it was placed ends `failed`, so that no
/// call stays on the line for good.
///
/// `touched` counts the calls followed, `changed` those ended for want of a record.
pub async fn run_rep_calls_follow(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::RepCallsFollow;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, RECEIVING, &mut report).await {
        let open = match open_rep_calls(deps, ws).await {
            Ok(open) => open,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        if open.is_empty() {
            continue;
        }
        report.touched += open.len() as u64;
        let lines: BTreeMap<CapabilityId, String> =
            open.iter().map(|c| (c.line, c.kind.clone())).collect();
        for (line, kind) in lines {
            let Some(provider) = provider_for_kind(&kind) else {
                continue;
            };
            let Some(telephony) = deps.connectors.telephony(provider) else {
                continue;
            };
            let read = poll_call_records(deps, telephony.as_ref(), provider, ws, line, now).await;
            if let Err(e) = read {
                report.failed += 1;
                step_failed(job, ws, Some(line), &e);
            }
        }
        for call in open.iter().filter(|c| c.at + CDR_WINDOW < now) {
            match end_unrecorded(deps, ws, call.id, &call.kind, now).await {
                Ok(ended) => report.changed += u64::from(ended),
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(call.line), &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

/// A rep's call that is on.
struct OpenRepCall {
    id: jt_calls::CallId,
    line: CapabilityId,
    /// The line's kind.
    kind: String,
    at: OffsetDateTime,
}

/// The reps' calls that are on in `ws`, each with its line.
async fn open_rep_calls(deps: &Deps, ws: WorkspaceId) -> Result<Vec<OpenRepCall>, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let live = r.calls().live().await?;
    let mut open = Vec::new();
    for s in live {
        if !matches!(s.mode, jt_calls::CallMode::Human { .. }) {
            continue;
        }
        if let Some(line) = r.capabilities().find(s.capability_id).await? {
            open.push(OpenRepCall {
                id: s.id,
                line: line.id,
                kind: line.kind_key,
                at: s.started_at,
            });
        }
    }
    Ok(open)
}

/// Ends the rep's call `id` that the PBX has no record of; `false` when it ended meanwhile. A call
/// from one's own phone has no record anywhere: it is over by now, and owes its outcome.
async fn end_unrecorded(
    deps: &Deps,
    ws: WorkspaceId,
    id: jt_calls::CallId,
    kind: &str,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let Some(mut session) = r.calls().lock(id).await?.filter(|s| s.state.is_live()) else {
        return Ok(false);
    };
    // Heard to be answered: a very long call, not a lost one.
    if session.answered_at.is_some() {
        return Ok(false);
    }
    let cause = match provider_for_kind(kind) {
        None => jt_calls::EndCause::AgentEnded,
        Some(provider) => jt_calls::EndCause::Failed(format!(
            "unknown: {}: the PBX has no record of this call",
            provider.key()
        )),
    };
    jt_calls::end(&mut session, cause, now);
    r.calls().update(session, now).await?;
    r.commit().await?;
    Ok(true)
}

/// Reads PBX `pbx`'s call records for the window ending at `now` and stores them.
async fn poll_call_records(
    deps: &Deps,
    telephony: &dyn Telephony,
    provider: Provider,
    ws: WorkspaceId,
    pbx: CapabilityId,
    now: OffsetDateTime,
) -> Result<Vec<Delivery>, Failure> {
    let Some(credential) = read_credential(deps, ws, pbx).await? else {
        return Ok(Vec::new());
    };
    let drafts = telephony
        .call_records(&credential, now - CDR_WINDOW, now)
        .await;
    drop(credential);
    let drafts = drafts.map_err(Failure::Provider)?;
    let mut repos = deps.uow.tenant(ws).await?;
    let out =
        webhook::store_polled(deps, repos.as_mut(), ws, provider, Some(pbx), drafts, now).await?;
    repos.commit().await?;
    Ok(out)
}

/// The verified SMS lines among `capabilities` (all live, with credentials), in their order.
fn verified_lines(capabilities: &[Capability]) -> Vec<CapabilityId> {
    capabilities
        .iter()
        .filter(|c| c.kind_key == SMS_LINE && c.status == StoredStatus::Verified)
        .map(|c| c.id)
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Bridge health: voice_bridge_health, device_bridge_health
// ---------------------------------------------------------------------------------------------

/// Marks unreachable, in every workspace, each voice bridge that still reads verified although it
/// has not registered for its heartbeat's `unreachable_after` (ten minutes), writing
/// `calls.bridge.offline` once per bridge (the bridge kernel's
/// [`kernel::mark_unreachable`], with `calls::bridge::VOICE_BRIDGE`); its next registration
/// verifies it again. A minute after its last heartbeat it already reads stale, without this
/// job. `touched` counts the silent bridges found, `changed` those marked, `skipped` those that
/// registered meanwhile.
pub async fn run_voice_bridge_health(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::calls::bridge::{VOICE_BRIDGE, VOICE_BRIDGE_KIND};
    let job = Job::VoiceBridgeHealth;
    run_bridge_health(deps, job, &VOICE_BRIDGE, VOICE_BRIDGE_KIND, now).await
}

/// Marks unreachable, in every workspace, each phone that still reads verified although no
/// registration has listed it for its heartbeat's `unreachable_after` (ten minutes: its bridge
/// stopped registering, or registers without it), writing `devices.bridge.offline` once per phone
/// (the bridge kernel's [`kernel::mark_unreachable`], with `devices::bridge::DEVICE_BRIDGE`); the
/// next registration that lists it verifies it again. A minute after it was last listed it
/// already reads stale, and takes no command, without this job. Counted as
/// [`run_voice_bridge_health`] counts.
pub async fn run_device_bridge_health(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::devices::PHONE_KIND;
    use super::devices::bridge::DEVICE_BRIDGE;
    let job = Job::DeviceBridgeHealth;
    run_bridge_health(deps, job, &DEVICE_BRIDGE, PHONE_KIND, now).await
}

/// Marks unreachable, in every workspace, each capability of kind `kind_key` that bridge `spec`
/// keeps alive and that went silent ([`kernel::silent`]), each in a step of its own
/// ([`kernel::mark_unreachable`]), as job `job`.
async fn run_bridge_health(
    deps: &Deps,
    job: Job,
    spec: &BridgeSpec,
    kind_key: &'static str,
    now: OffsetDateTime,
) -> JobReport {
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let silent = async {
            let mut repos = deps.uow.tenant(ws).await?;
            kernel::silent(repos.as_mut(), kind_key, now).await
        };
        let silent = match silent.await {
            Ok(silent) => silent,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        let ctx = system_ctx(job, ws, now);
        for id in silent {
            report.touched += 1;
            match kernel::mark_unreachable(deps, &ctx, spec, kind_key, id).await {
                Ok(true) => report.changed += 1,
                Ok(false) => report.skipped += 1,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(id), &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

// ---------------------------------------------------------------------------------------------
// call_timers
// ---------------------------------------------------------------------------------------------

/// Runs what is due at `now` on every agent call on the line (`calls::session::tick`: holding
/// phrases, fallback lines, the scripted closing, the caller's silence, the maximum duration, a
/// line that rang too long or whose bridge went silent), in every workspace with one, each call in
/// a transaction of its own. Run every second. `touched` and `changed` count the calls something
/// was due on (a call with nothing due is not counted, so a quiet second logs at `debug`).
pub async fn run_call_timers(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::calls::session;
    let job = Job::CallTimers;
    let mut report = JobReport::default();
    let listed = async {
        let mut platform = deps.uow.platform().await?;
        platform.workspaces_with_live_agent_calls().await
    };
    let workspaces = match listed.await {
        Ok(ws) => ws,
        Err(e) => {
            report.failed += 1;
            tracing::warn!(
                job = job.name(),
                code = e.code.as_str(),
                "the workspaces with live calls could not be listed"
            );
            Vec::new()
        }
    };
    for ws in workspaces {
        let ctx = system_ctx(job, ws, now);
        let calls = match session::live_agent_calls(deps, &ctx).await {
            Ok(calls) => calls,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for id in calls {
            match session::tick(deps, &ctx, id).await {
                Ok(true) => {
                    report.touched += 1;
                    report.changed += 1;
                }
                Ok(false) => {}
                Err(e) => {
                    report.touched += 1;
                    report.failed += 1;
                    step_failed(job, ws, None, &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

// ---------------------------------------------------------------------------------------------
// The phones' commands and files: device_command_expiry, device_file_purge
// ---------------------------------------------------------------------------------------------

/// Ends as `expired`, in every workspace, each phone's command still `queued` or `leased` whose
/// time limit passed before `now`, writing `devices.command.finished` (`status: "expired"`) for
/// each, a workspace in one transaction (`devices::sweeps::expire_commands`). The rows are kept:
/// a leased one's late result still replaces `expired`. Run every minute. `touched` and `changed`
/// count the commands ended, `failed` the workspaces that could not be swept.
pub async fn run_device_command_expiry(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::devices::sweeps;
    let job = Job::DeviceCommandExpiry;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        let expired = sweeps::expire_commands(deps, &ctx).await;
        count_purged(job, ws, expired, &mut report);
    }
    finish(job, report)
}

/// Deletes, in every workspace, each device file (a screenshot, a pulled file) whose seven-day
/// retention ended before `now`, from the file store and then its record
/// (`devices::sweeps::purge_files`); the commands that name it stay. Run hourly. `touched` counts
/// the files found due, `changed` those deleted, `skipped` those whose record was gone meanwhile,
/// `failed` the files (and the workspaces) that could not be purged: the next run tries them
/// again.
pub async fn run_device_file_purge(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::devices::sweeps;
    let job = Job::DeviceFilePurge;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        match sweeps::purge_files(deps, &ctx).await {
            Ok(purged) => {
                report.touched += purged.due;
                report.changed += purged.purged;
                report.skipped += purged.gone;
                report.failed += purged.failed;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

// ---------------------------------------------------------------------------------------------
// Purges
// ---------------------------------------------------------------------------------------------

/// The prospect pool's retention (spec 2026-10-30-leads-pool-outreach-design.md §3.6), in every
/// workspace whatever its status: deletes the prospects past their retention under the current
/// policy (a rejection's hard keys first remembered as hashes), in batches of their own
/// transactions, and the expired rejection hashes. `touched` counts the prospects due,
/// `changed` those deleted plus the hashes expired, `failed` the workspaces that could not be
/// purged. No identifier is logged.
pub async fn run_prospects_purge(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::ProspectsPurge;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        match super::prospects::purge(deps, &ctx).await {
            Ok(purged) => {
                report.touched += purged.due;
                report.changed += purged.deleted + purged.expired_hashes;
                report.skipped += purged.due - purged.deleted;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// The research tasks' planner (spec 2026-10-30-leads-pool-outreach-design.md §3.7), in every
/// `active` workspace with an approved strategy: each ICP entry of the approved version gets an
/// open standing task, and the open standing tasks of older versions are superseded
/// (`research::plan`). `touched` counts the workspaces planned, `changed` the tasks created plus
/// those superseded, `skipped` the workspaces without an approved strategy, `failed` those that
/// could not be planned. No identifier is logged.
pub async fn run_research_plan(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::ResearchPlan;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        match super::research::plan(deps, &ctx).await {
            Ok(Some(planned)) => {
                report.touched += 1;
                report.changed += u64::from(planned.created + planned.superseded + planned.carried);
            }
            Ok(None) => report.skipped += 1,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// The knowledge base's housekeeping (design 2026-11-19 "Paylaşımlar and Bilgi bankası"
/// §4.10.6, `knowledge::settle::settle`), in every `active` or `pending_payment` workspace: seeds
/// a knowledge base not seeded yet, repairs a skipped bootstrap, normalises the frame once (the
/// first tick after the deploy brings every frame to `channels = [any]`, its lanes to the rules'
/// caps, every topic kept), retires closing topics nothing names any more, and expires the
/// proposals past their time. None of it wakes an agent. `touched` counts the workspaces settled,
/// `changed` those it changed something in, `failed` those it could not settle.
pub async fn run_knowledge_settle(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::KnowledgeSettle;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, SETTLING, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        match super::knowledge::settle::settle(deps, &ctx).await {
            Ok(settled) => {
                report.touched += 1;
                if settled.changed() {
                    report.changed += 1;
                } else {
                    report.skipped += 1;
                }
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Moves the showcase's paid modules on ([`super::showcase_sales::tick`]) and inspects what was
/// never held against the rules of today ([`super::showcase_offer::catch_up`]). `changed` counts the
/// trials ended, the modules put in place, the shares sent and the versions inspected.
pub async fn run_showcase_sales(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::ShowcaseSales;
    let mut report = JobReport::default();
    match super::showcase_sales::tick(deps, now).await {
        Ok(done) => {
            report.touched = done.changed + done.failed;
            report.changed = done.changed;
            report.failed = done.failed;
        }
        Err(e) => {
            report.failed += 1;
            tracing::error!(
                job = job.name(),
                tags.module = job.reported_under(),
                code = e.code.as_str(),
                "the showcase's sales could not be read"
            );
        }
    }
    match super::showcase_offer::catch_up(deps, now).await {
        Ok((done, failed)) => {
            report.touched += done + failed;
            report.changed += done;
            report.failed += failed;
        }
        Err(e) => {
            report.failed += 1;
            tracing::error!(
                job = job.name(),
                tags.module = job.reported_under(),
                code = e.code.as_str(),
                "the showcase's versions could not be read"
            );
        }
    }
    finish(job, report)
}

/// Keeps, in every active workspace, each module as it stood that day, and deletes the snapshots
/// whose time is over ([`super::records::nightly`]). `touched` counts both, `changed` the snapshots
/// taken.
pub async fn run_module_snapshots(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::ModuleSnapshots;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        match super::records::nightly(deps, &ctx).await {
            Ok(night) => {
                report.touched += night.taken + night.over;
                report.changed += night.taken;
                for (module, e) in night.failed {
                    report.failed += 1;
                    tracing::warn!(
                        job = job.name(),
                        module,
                        workspace_id = %ws,
                        code = e.code.as_str(),
                        "a module could not be kept as it stands"
                    );
                }
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Distributes, in every active workspace, the open journeys no decision has settled and the
/// assignments past their SLA ([`super::distribution::run`]): one transaction per journey.
/// `touched` counts the workspaces with a decision, `changed` the decisions.
pub async fn run_lead_distribution(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::LeadDistribution;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        match super::distribution::run(deps, &ctx).await {
            Ok(d) => {
                let decisions = d.assigned + d.no_eligible + d.imported + d.reassigned + d.kept;
                if decisions == 0 {
                    report.skipped += 1;
                } else {
                    report.touched += 1;
                    report.changed += u64::from(decisions);
                }
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Sends the due outreach email of every active workspace (spec
/// 2026-10-30-leads-pool-outreach-design.md §3.11, `outreach::dispatch::run`): nothing at all
/// while the platform switch `JEETA_OUTREACH_ENABLED` is off. `touched` counts the workspaces
/// with a running campaign, `changed` the emails queued, stops and pauses.
pub async fn run_outreach_dispatch(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::OutreachDispatch;
    let mut report = JobReport::default();
    if !deps.apps.outreach_enabled() {
        return finish(job, report);
    }
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        match super::outreach::dispatch::run(deps, &ctx).await {
            Ok(d) if d.campaigns == 0 && d.started == 0 => report.skipped += 1,
            Ok(d) => {
                report.touched += 1;
                report.changed += u64::from(d.queued + d.stopped + d.paused + d.completed);
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Deletes, in every workspace, the voice bridge's commands queued more than
/// `calls::session::COMMAND_RETENTION` (7 days) before `now`, acknowledged or not; the calls and
/// their turns stay; and every call recording kept past the call policy's `recording_days`
/// (`calls::recording::purge`). `touched` and `changed` count the commands and recordings
/// deleted, `failed` the workspaces that could not be purged.
pub async fn run_purge_call_commands(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::calls::session;
    let job = Job::PurgeCallCommands;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        let purged = session::purge_commands(deps, &ctx, now).await;
        count_purged(job, ws, purged, &mut report);
        // The recordings whose retention ended go in the same pass.
        let recordings = super::calls::recording::purge(deps, &ctx, now).await;
        count_purged(job, ws, recordings, &mut report);
    }
    finish(job, report)
}

/// Removes, in every workspace, the raw body of every inbound event received more than
/// [`webhook::RAW_RETENTION`] (30 days) before `now` ([`webhook::purge_raw_in`]); the events
/// stay. `touched` and `changed` count the bodies removed, `failed` the workspaces that could not
/// be purged (the others are purged all the same).
pub async fn run_purge_raw_bodies(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::PurgeRawBodies;
    let mut report = JobReport::default();
    let cutoff = webhook::raw_cutoff(now);
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let purged = webhook::purge_raw_in(deps, ws, cutoff).await;
        count_purged(job, ws, purged, &mut report);
    }
    finish(job, report)
}

/// Deletes, in every workspace, the pending OAuth flows that expired before `now`
/// (`OAuthPendingRepo::purge_expired`). `touched` and `changed` count the flows deleted,
/// `failed` the workspaces that could not be purged.
pub async fn run_purge_oauth_pending(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::PurgeOAuthPending;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let purged = async {
            let mut repos = deps.uow.tenant(ws).await?;
            let n = repos.oauth_pending().purge_expired(now).await?;
            if n > 0 {
                repos.commit().await?;
            }
            Ok::<u64, AppError>(n)
        };
        count_purged(job, ws, purged.await, &mut report);
    }
    finish(job, report)
}

/// Deletes, in every workspace, the probe runs made more than [`PROBE_RUN_RETENTION`] (30 days)
/// before `now` (`ProbeRunRepo::purge_before`). `touched` and `changed` count the runs deleted,
/// `failed` the workspaces that could not be purged.
pub async fn run_purge_probe_runs(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::PurgeProbeRuns;
    let mut report = JobReport::default();
    let cutoff = now - PROBE_RUN_RETENTION;
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let purged = async {
            let mut repos = deps.uow.tenant(ws).await?;
            let n = repos.probe_runs().purge_before(cutoff).await?;
            if n > 0 {
                repos.commit().await?;
            }
            Ok::<u64, AppError>(n)
        };
        count_purged(job, ws, purged.await, &mut report);
    }
    finish(job, report)
}

/// Deletes, in every workspace whatever its status, the request keys that expired: stored
/// [`REQUEST_KEY_TTL`] (24 hours) or longer before `now`, which no replay can read any more
/// (`RequestKeyRepo::purge_expired`; spec 2026-10-30-leads-pool-outreach-design.md D33). Each
/// workspace in its own transaction; no ledger entry (a key holds an id, never an answer).
/// `touched` and `changed` count the keys deleted, `failed` the workspaces that could not be
/// purged (the others are purged all the same).
pub async fn run_purge_request_keys(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::PurgeRequestKeys;
    let mut report = JobReport::default();
    let cutoff = now - REQUEST_KEY_TTL;
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let purged = async {
            let mut repos = deps.uow.tenant(ws).await?;
            let n = repos.request_keys().purge_expired(cutoff).await?;
            if n > 0 {
                repos.commit().await?;
            }
            Ok::<u64, AppError>(n)
        };
        count_purged(job, ws, purged.await, &mut report);
    }
    finish(job, report)
}

/// Counts one workspace's purge into `report`.
fn count_purged(job: Job, ws: WorkspaceId, purged: Result<u64, AppError>, report: &mut JobReport) {
    match purged {
        Ok(n) => {
            report.touched += n;
            report.changed += n;
        }
        Err(e) => {
            report.failed += 1;
            step_failed(job, ws, None, &Failure::App(e));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// agent_wake
// ---------------------------------------------------------------------------------------------

/// Sends the agents' wakes that are due at `now` (`usecases::wake`), in every workspace holding
/// one (found with one platform-wide read; a suspended workspace's wakes are dropped there),
/// through the registry's waker; without one (`ConnectorRegistry::agent_waker`) nothing is sent.
/// Each wake is read and answered in transactions of its own, the target called with none open
/// ([`super::wake`]); the attempt is ledgered as `agent.wake`.
///
/// `touched` counts the wakes due, `changed` those the target accepted, `skipped` those that
/// changed meanwhile, `failed` those the target did not accept (logged with the outcome, never
/// the token) or that could not be sent.
pub async fn run_agent_wake(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::wake::{Sent, WakeOutcome};
    let job = Job::AgentWake;
    let mut report = JobReport::default();
    let Some(waker) = deps.connectors.agent_waker() else {
        return finish(job, report);
    };
    let due = async {
        let mut platform = deps.uow.platform().await?;
        platform.workspaces_with_due_wakes(now).await
    };
    let workspaces = match due.await {
        Ok(found) => found,
        Err(e) => {
            report.failed += 1;
            tracing::warn!(
                job = job.name(),
                code = e.code.as_str(),
                "the workspaces with due wakes could not be listed"
            );
            return finish(job, report);
        }
    };
    let component = format!("scheduler:{}", job.name());
    for ws in workspaces {
        let keys = match super::wake::due_in(deps, ws, now).await {
            Ok(keys) => keys,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for key in keys {
            report.touched += 1;
            match super::wake::send_one(deps, waker.as_ref(), ws, key, now, &component).await {
                Ok(Sent::Attempted(WakeOutcome::Fired)) => report.changed += 1,
                Ok(Sent::Attempted(outcome)) => {
                    report.failed += 1;
                    tracing::warn!(
                        job = job.name(),
                        workspace_id = %ws,
                        api_key_id = %key,
                        outcome = outcome.key(),
                        "an agent's wake was not accepted"
                    );
                }
                Ok(Sent::Skipped) => report.skipped += 1,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, None, &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

// ---------------------------------------------------------------------------------------------
// Shared steps
// ---------------------------------------------------------------------------------------------

/// Why a step failed: the application (the database, a sealed blob) or the provider.
enum Failure {
    App(AppError),
    Provider(ConnectorError),
}

impl From<AppError> for Failure {
    fn from(e: AppError) -> Failure {
        Failure::App(e)
    }
}

/// Logs a failed step: its workspace, its capability when it had one, and why, never more (a
/// provider's reason is redacted when its error is built; an application error carries no
/// secret).
fn step_failed(job: Job, ws: WorkspaceId, capability: Option<CapabilityId>, failure: &Failure) {
    let capability = capability.map(|id| id.to_string());
    match failure {
        Failure::App(e) => tracing::warn!(
            job = job.name(),
            module = job.reported_under(),
            workspace_id = %ws,
            capability_id = capability.as_deref().unwrap_or("-"),
            code = e.code.as_str(),
            "a job step failed"
        ),
        Failure::Provider(e) => tracing::warn!(
            job = job.name(),
            module = job.reported_under(),
            workspace_id = %ws,
            capability_id = capability.as_deref().unwrap_or("-"),
            error_kind = e.kind(),
            reason = %super::failure::failure_reason(None, e),
            "a job step failed at the provider"
        ),
    }
}

/// The run's summary line (`debug` when the run found nothing to do, so a poll every minute
/// with nothing waiting does not fill the log), and its report.
fn finish(job: Job, report: JobReport) -> JobReport {
    if report == JobReport::default() {
        tracing::debug!(job = job.name(), "job finished: nothing to do");
    } else {
        tracing::info!(
            job = job.name(),
            touched = report.touched,
            changed = report.changed,
            skipped = report.skipped,
            failed = report.failed,
            "job finished"
        );
    }
    report
}

/// The ids of the workspaces whose status is one of `statuses`; none (and one failure counted)
/// when they cannot be listed. For a job that does a module's work ([`Job::module`]), only those
/// with the module installed: the others are counted in `skipped`.
async fn workspaces(
    deps: &Deps,
    job: Job,
    statuses: &[WorkspaceStatus],
    report: &mut JobReport,
) -> Vec<WorkspaceId> {
    let listed = async {
        let mut platform = deps.uow.platform().await?;
        platform.workspaces_list().await
    };
    let listed: Vec<WorkspaceId> = match listed.await {
        Ok(all) => all
            .into_iter()
            .filter(|w| statuses.contains(&w.status) && w.holds(job.module()))
            .map(|w| w.id)
            .collect(),
        Err(e) => {
            report.failed += 1;
            tracing::warn!(
                job = job.name(),
                code = e.code.as_str(),
                "the workspaces could not be listed"
            );
            Vec::new()
        }
    };
    let Some(module) = job.module() else {
        return listed;
    };
    // A workspace that removed the module the job works for is left alone.
    let mut out = Vec::with_capacity(listed.len());
    for ws in listed {
        let installed = async {
            let mut r = deps.uow.tenant(ws).await?;
            super::modules::installed(r.as_mut(), module).await
        };
        match installed.await {
            Ok(true) => out.push(ws),
            Ok(false) => report.skipped += 1,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    out
}

/// Each workspace whose status is one of `statuses` with its live connector capabilities
/// ([`live_connector_capabilities`]); a workspace that cannot be read is counted as a failure
/// and left out.
async fn connected_capabilities(
    deps: &Deps,
    job: Job,
    statuses: &[WorkspaceStatus],
    report: &mut JobReport,
) -> Vec<(WorkspaceId, Vec<Capability>)> {
    let mut out = Vec::new();
    for ws in workspaces(deps, job, statuses, report).await {
        match live_connector_capabilities(deps, ws).await {
            Ok(capabilities) => out.push((ws, capabilities)),
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    out
}

/// Workspace `ws`'s live connector capabilities (reached through a connector, not retired, with
/// sealed credentials), oldest first.
async fn live_connector_capabilities(
    deps: &Deps,
    ws: WorkspaceId,
) -> Result<Vec<Capability>, AppError> {
    let mut repos = deps.uow.tenant(ws).await?;
    let all = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?;
    Ok(all
        .into_iter()
        .filter(|c| {
            c.reach == Reach::Connector && c.status != StoredStatus::Retired && c.has_sealed_config
        })
        .collect())
}

/// The adapter that serves `capability`'s kind, when there is one here.
fn adapter_of(deps: &Deps, capability: &Capability) -> Option<Arc<dyn Connector>> {
    provider_for_kind(&capability.kind_key).and_then(|p| deps.connectors.connector(p))
}

/// Capability `id`'s credential, read in a transaction of its own (ended before anything else
/// happens) and opened; `None` when it has none any more.
async fn read_credential(
    deps: &Deps,
    ws: WorkspaceId,
    id: CapabilityId,
) -> Result<Option<Credential>, AppError> {
    let sealed = {
        let mut repos = deps.uow.tenant(ws).await?;
        repos.capabilities().read_sealed(id).await?
    };
    sealed
        .map(|sealed| open_credential(deps, ws, &sealed))
        .transpose()
}

/// The context a job's step in workspace `ws` acts in: the system, as `scheduler:<job>`, with no
/// permission of its own (the jobs call internal steps, not the permission-checked use cases),
/// at `now`.
fn system_ctx(job: Job, ws: WorkspaceId, now: OffsetDateTime) -> Ctx {
    Ctx {
        workspace_id: ws,
        actor: Actor::System {
            component: format!("scheduler:{}", job.name()),
        },
        permissions: BTreeSet::new(),
        role_key: None,
        now,
        agent_connection_id: None,
    }
}

/// The RFC 3339 time a public field holds, if it holds one.
fn public_time(value: &Value) -> Option<OffsetDateTime> {
    value
        .as_str()
        .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok())
}

/// Reconcile interrupted sends in every workspace; resume old queued intents only in active
/// workspaces, with fresh fences in the shared send step. Each candidate is claimed under lock.
pub async fn run_outbox_recover(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::inbox::replies;
    let job = Job::OutboxRecover;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, EVERY, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        let candidates = async {
            let mut r = deps.uow.tenant(ws).await?;
            let sending = r
                .outbox()
                .list_pending("sending", now - Duration::minutes(2), 500)
                .await?;
            let queued = if r.workspace().get().await?.status == WorkspaceStatus::Active {
                r.outbox()
                    .list_pending("queued", now - Duration::minutes(5), 500)
                    .await?
            } else {
                Vec::new()
            };
            Ok::<_, AppError>((sending, queued))
        }
        .await;
        let (sending, queued) = match candidates {
            Ok(v) => v,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for row in sending {
            report.touched += 1;
            match replies::recover_sending(deps, &ctx, row.id).await {
                Ok(true) => report.changed += 1,
                Ok(false) => report.skipped += 1,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, None, &Failure::App(e));
                }
            }
        }
        for row in queued {
            report.touched += 1;
            match replies::send_step(deps, &ctx, row.id).await {
                Ok(out) if out.state != "queued" => report.changed += 1,
                Ok(_) => report.skipped += 1,
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, None, &Failure::App(e));
                }
            }
        }
    }
    finish(job, report)
}

/// Turn persisted inbound events into inbox facts for receiving workspaces, without a strategy gate.
pub async fn run_inbox_consume(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let mut report = JobReport::default();
    for ws in workspaces(deps, Job::InboxConsume, RECEIVING, &mut report).await {
        let result = super::inbox::consumer::consume_workspace(deps, ws, now).await;
        report.touched += result.touched;
        report.changed += result.changed;
        report.skipped += result.skipped;
        report.failed += result.failed;
    }
    finish(Job::InboxConsume, report)
}

/// Makes every failing inbound event due at `now`, in every workspace that receives events
/// (`inbox::consumer::release_failures`): run once when a process starts, before its first
/// `inbox_consume`, since a new process may carry the fix for what made them fail.
pub async fn release_failing_inbox_events(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let mut report = JobReport::default();
    for ws in workspaces(deps, Job::InboxConsume, RECEIVING, &mut report).await {
        match super::inbox::consumer::release_failures(deps, ws, now).await {
            Ok(n) => report.changed += u64::from(n),
            Err(e) => {
                report.failed += 1;
                tracing::warn!(job = Job::InboxConsume.name(), workspace_id = %ws, code = e.code.as_str(), "failing events not released");
            }
        }
    }
    report
}

/// Answers the conversations whose automatic reply is due (`inbox::autoreply`), in every workspace
/// holding one (found with one platform-wide read), through the registry's model; without one
/// (`ConnectorRegistry::reply_model`) nothing runs.
pub async fn run_inbox_auto_reply(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let report = super::inbox::autoreply::run(deps, now).await;
    finish(Job::InboxAutoReply, report)
}

/// Sends the owner's email notices that are due (`inbox::notices`), in every workspace holding one
/// (found with one platform-wide read), a few per workspace and within a time budget; without a
/// mail sender nothing runs.
pub async fn run_owner_notices(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let report = super::inbox::notices::run(deps, now).await;
    finish(Job::OwnerNotices, report)
}

/// How long one run of `inbox_media` fetches customers' files, across workspaces.
const INBOX_MEDIA_BUDGET: std::time::Duration = std::time::Duration::from_secs(50);

/// The customers' chat files (`inbox::media`), in every workspace that takes in messages: those
/// past their retention go, then the due ones are fetched from their provider and stored, within
/// a time budget. `touched` counts the files fetched (and purged), `changed` those stored,
/// refused (recorded `failed` with why) or purged, `skipped` the fetches that wait to be tried
/// again, `failed` the workspaces whose turn failed.
pub async fn run_inbox_media(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::InboxMedia;
    let mut report = JobReport::default();
    let deadline = std::time::Instant::now() + INBOX_MEDIA_BUDGET;
    for ws in workspaces(deps, job, RECEIVING, &mut report).await {
        if std::time::Instant::now() >= deadline {
            break;
        }
        match super::inbox::media::run_workspace(deps, ws, now, deadline).await {
            Ok(run) => {
                report.touched += run.fetched + run.purged;
                report.changed += run.stored + run.refused + run.purged;
                report.skipped += run.retried;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Hand overdue agent conversations to their journey owner or the unassigned queue.
pub async fn run_response_sla(deps: &Deps, now: OffsetDateTime) -> JobReport {
    run_inbox_timer(deps, now, Job::ResponseSla).await
}
/// Wake elapsed snoozes; persisted state makes subsequent runs no-ops.
pub async fn run_snooze_wake(deps: &Deps, now: OffsetDateTime) -> JobReport {
    run_inbox_timer(deps, now, Job::SnoozeWake).await
}
async fn run_inbox_timer(deps: &Deps, now: OffsetDateTime, job: Job) -> JobReport {
    use jt_inbox::{ConvState, Executor};
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        let result = async {
            let mut r = deps.uow.tenant(ws).await?;
            r.people().lock_workspace().await?;
            r.people().set_write_time(now).await?;
            let policy = r.workspace_policy().get().await?.inbox;
            let mut changed = 0;
            // The items whose answer waits for a human's approval: not the agent's to answer.
            let mut held = std::collections::BTreeSet::new();
            if job == Job::ResponseSla {
                changed += expire_public_items(r.as_mut(), &ctx, now).await?;
                for row in super::inbox::context::held_replies(r.as_mut(), now).await? {
                    if let Some(item) = row.intent["public"]["item_id"].as_str() {
                        held.insert(item.to_owned());
                    }
                }
            }
            for c in super::inbox::context::all_conversations(r.as_mut()).await? {
                if job == Job::SnoozeWake {
                    if !matches!(c.state,ConvState::Snoozed{until} if until<=now) {
                        continue;
                    }
                    r.conversations()
                        .update_state(c.id, ConvState::Ours, None)
                        .await?;
                } else {
                    if c.state != ConvState::Ours || c.executor != Executor::Agent {
                        continue;
                    }
                    let mut since = c.last_inbound_at.unwrap_or(c.created_at);
                    let mut channel = match c.kind_key.as_str() {
                        "sms_line" => "sms",
                        "whatsapp_cloud" => "whatsapp",
                        other => other,
                    };
                    // A public conversation waits since its oldest owed item, and an owed item's
                    // deadline hands it over two hours ahead (spec §3.11 (a), (c)).
                    let mut due = None;
                    if jt_inbox::public_channel_for_kind(&c.kind_key).is_some() {
                        let items = r.public_items().for_conversation(c.id).await?;
                        let owed: Vec<_> = items
                            .iter()
                            .filter(|i| i.awaiting() && !held.contains(&i.id.to_string()))
                            .collect();
                        // From when each was taken in (spec D23), not when it was written.
                        let Some(oldest) = owed
                            .iter()
                            .map(|i| i.taken_at.unwrap_or(i.created_at))
                            .min()
                        else {
                            continue;
                        };
                        since = oldest;
                        due = owed
                            .iter()
                            .filter_map(|i| i.deadline.map(|at| (at, i.id)))
                            .filter(|(at, _)| *at - now <= super::inbox::public::DEADLINE_HANDOVER)
                            .min();
                    } else if super::inbox::public::relay_of(r.as_mut(), &c)
                        .await?
                        .is_some()
                    {
                        // Relayed Amazon mail answers within Amazon's time (b).
                        channel = "amazon";
                    }
                    let overdue = policy.max_response_s.get(channel).is_some_and(|seconds| {
                        now - since > Duration::seconds(i64::from(*seconds))
                    });
                    if due.is_none() && !overdue {
                        continue;
                    }
                    // A served conversation whose customer message is outside the reply window,
                    // or already handled by the automatic replies, waits on no one.
                    if super::inbox::autoreply::not_waiting(deps, r.as_mut(), &c, now).await? {
                        continue;
                    }
                    // The agent keeps every conversation the automatic replies serve: the owner is
                    // asked instead, once.
                    if super::inbox::autoreply::kept_overdue(deps, &ctx, r.as_mut(), &c).await? {
                        continue;
                    }
                    let owner = r
                        .journeys()
                        .open_for(c.person_id)
                        .await?
                        .and_then(|j| j.owner);
                    r.conversations()
                        .update_executor(c.id, Executor::Human { user_id: owner })
                        .await?;
                    if let Some((deadline, item_id)) = due {
                        super::inbox::record(
                            r.as_mut(),
                            &ctx,
                            "inbox.public.deadline_handover",
                            "conversation",
                            c.id,
                            json!({"conversation_id": c.id, "item_id": item_id,
                                "deadline": deadline.unix_timestamp()}),
                        )
                        .await?;
                        changed += 1;
                        continue;
                    }
                }
                super::inbox::record(
                    r.as_mut(),
                    &ctx,
                    &format!("inbox.{}", job.name()),
                    "conversation",
                    c.id,
                    json!({}),
                )
                .await?;
                changed += 1;
            }
            r.commit().await?;
            Ok::<_, AppError>(changed)
        }
        .await;
        match result {
            Ok(n) => {
                report.changed += n;
                report.touched += n;
            }
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Marks expired the owed items whose deadline passed (spec §3.11 (d)): each in its own ledger
/// line `inbox.public.expired`, its conversation's state settled. How many.
async fn expire_public_items(
    r: &mut dyn crate::ports::TenantRepos,
    ctx: &crate::ctx::Ctx,
    now: OffsetDateTime,
) -> Result<u64, AppError> {
    let mut expired = 0;
    let mut conversations = Vec::new();
    for due in r
        .public_items()
        .due_before(now, crate::ports::inbox::MAX_INBOX_PAGE)
        .await?
    {
        let Some(item) = r.public_items().lock(due.id).await? else {
            continue;
        };
        let Ok(next) = jt_inbox::public::apply(&item, jt_inbox::ItemEvent::Expired, now) else {
            continue;
        };
        r.public_items().update(next).await?;
        super::inbox::record(
            r,
            ctx,
            "inbox.public.expired",
            "public_item",
            item.id,
            json!({"item_id": item.id, "conversation_id": item.conversation_id}),
        )
        .await?;
        conversations.push(item.conversation_id);
        expired += 1;
    }
    super::inbox::public::settle_states(r, conversations).await?;
    Ok(expired)
}

/// Refresh this instance's full tenant egress tier for active/pending-payment workspaces.
/// The scheduler holds `jeeta.jobs.refresh_tenant_hosts`; per-workspace guards serialize
/// replacements with live host mutations. Mail calls also refresh on demand on every instance.
pub async fn run_refresh_tenant_hosts(deps: &Deps, _now: OffsetDateTime) -> JobReport {
    let job = Job::RefreshTenantHosts;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, RECEIVING, &mut report).await {
        report.touched += 1;
        match super::connector::refresh_tenant_hosts(deps, ws).await {
            Ok(()) => report.changed += 1,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

/// Poll each receiving workspace's verified mailboxes. Network I/O owns no transaction;
/// cursor and drafts commit together only if the account, credential and cursor still match.
/// An inbox email's attachments are put in the file store before that transaction, within the
/// caps (spec 2026-10-30-leads-pool-outreach-design.md §3.15), recorded in it for the emails
/// stored as new events, and deleted again when it does not commit or the email is a duplicate
/// (`inbox::attachments::PolledFiles`).
pub async fn run_mail_inbox_poll(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::MailInboxPoll;
    let mut report = JobReport::default();
    let Some(poller) = deps.connectors.mailbox_poller(Provider::Mail) else {
        return finish(job, report);
    };
    for ws in workspaces(deps, job, RECEIVING, &mut report).await {
        let capabilities = match live_connector_capabilities(deps, ws).await {
            Ok(caps) => caps,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        for cap in capabilities
            .into_iter()
            .filter(|c| c.kind_key == "mailbox" && c.status == StoredStatus::Verified)
        {
            report.touched += 1;
            let mut files = super::inbox::attachments::PolledFiles::default();
            let outcome = async {
                super::connector::refresh_tenant_hosts(deps, ws).await?;
                let (sealed, cursor) = {
                    let mut r = deps.uow.tenant(ws).await?;
                    (
                        r.capabilities().read_sealed(cap.id).await?,
                        r.mail_cursors().get(cap.id).await?,
                    )
                };
                let Some(sealed) = sealed else {
                    return Ok::<_, Failure>(vec![]);
                };
                let credential = open_credential(deps, ws, &sealed)?;
                let (polled, next) = poller
                    .poll(
                        ws,
                        &credential,
                        &super::connector::adapter_public(&cap),
                        &cursor,
                    )
                    .await
                    .map_err(Failure::Provider)?;
                drop(credential);
                let drafts = files.store(deps, ws, cap.id, polled, now).await?;
                let mut r = deps.uow.tenant(ws).await?;
                r.people().lock_workspace().await?;
                let current = r.capabilities().lock(cap.id).await?;
                if !RECEIVING.contains(&r.workspace().get().await?.status)
                    || !current.is_some_and(|c| {
                        c.status == StoredStatus::Verified
                            && c.external_id == cap.external_id
                            && c.updated_at == cap.updated_at
                    })
                    || r.capabilities().read_sealed(cap.id).await?.as_ref() != Some(&sealed)
                    || r.mail_cursors().get(cap.id).await? != cursor
                {
                    return Ok(vec![]);
                }
                files.screen(r.as_mut(), cap.id, &drafts).await?;
                let stored = webhook::store_polled(
                    deps,
                    r.as_mut(),
                    ws,
                    Provider::Mail,
                    Some(cap.id),
                    drafts,
                    now,
                )
                .await?;
                files.record(r.as_mut(), &stored).await?;
                r.mail_cursors().store(cap.id, next).await?;
                files.commit_started();
                r.commit().await?;
                Ok(stored)
            }
            .await;
            files.settle(deps, ws).await;
            match outcome {
                Ok(stored) => {
                    for delivery in stored {
                        if matches!(delivery, Delivery::Stored(_)) {
                            report.changed += 1;
                        } else {
                            report.skipped += 1;
                        }
                    }
                }
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(cap.id), &e);
                }
            }
        }
        let consumed = super::inbox::consumer::consume_workspace(deps, ws, now).await;
        report.failed += consumed.failed;
    }
    finish(job, report)
}

/// The İYS credentials of the workspace's NetGSM SMS lines: each live connector line whose sealed
/// İYS slot names the line's own user code and a brand code. The İYS sync and the outreach
/// dispatcher's lookup use exactly one; none or more is ambiguous.
pub(crate) async fn iys_credentials(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ws: WorkspaceId,
) -> Result<Vec<Credential>, AppError> {
    let mut credentials = Vec::new();
    for hint in r.capabilities().list(CapabilityFilter::default()).await? {
        if hint.kind_key != "sms_line" {
            continue;
        }
        let Some(snapshot) = r.capabilities().lock_iys_snapshot(hint.id).await? else {
            continue;
        };
        let cap = snapshot.capability;
        if cap.status == StoredStatus::Retired
            || cap.reach != jt_capability::Reach::Connector
            || cap.kind_key != "sms_line"
        {
            continue;
        }
        let (Some(sealed), Some(sms)) = (snapshot.iys_sealed, snapshot.sms_sealed) else {
            continue;
        };
        let Credential::NetgsmSms {
            usercode: line_user,
            ..
        } = open_credential(deps, ws, &sms)?
        else {
            continue;
        };
        let credential = open_credential(deps, ws, &sealed)?;
        if let Credential::NetgsmIys {
            usercode,
            brand_code,
            ..
        } = &credential
            && usercode == &line_user
            && !brand_code.trim().is_empty()
        {
            credentials.push(credential);
        }
    }
    Ok(credentials)
}

/// The workspace's one İYS credential (`iys_credentials`), if exactly one.
pub(crate) async fn iys_credential(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ws: WorkspaceId,
) -> Result<Option<Credential>, AppError> {
    let mut all = iys_credentials(deps, r, ws).await?;
    Ok((all.len() == 1).then(|| all.remove(0)))
}

/// The most uncertain public replies of one capability a `comments_poll` run reconciles.
const MAX_RECONCILED: u32 = 50;

/// Backfills the comments each receiving workspace's Meta surfaces take (`facebook_page` and
/// `instagram` capabilities whose comments are on: `inbox::public::comments_enabled`) through
/// their provider's poll (spec §6.9, D17): the items new since the capability's cursor,
/// and the current state of the items whose public reply of ours is uncertain (`unknown`), so
/// that our own reply found there settles it (D25; best effort: a failed reconciliation is logged
/// and tried again next run). The drafts are stored as a delivery's events
/// (`webhook::store_polled`: what the webhook already stored is a duplicate) and consumed. The
/// provider is called with no transaction open; the drafts and the next cursor commit together
/// only if the capability, its credential and its cursor are as they were when it started. Counts:
/// `touched` per capability polled, `changed` per event stored, `skipped` per duplicate.
pub async fn run_comments_poll(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let job = Job::CommentsPoll;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, RECEIVING, &mut report).await {
        let capabilities = match live_connector_capabilities(deps, ws).await {
            Ok(caps) => caps,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
                continue;
            }
        };
        let mut polled = false;
        // Meta's surfaces (spec §6.9).
        for cap in capabilities.into_iter().filter(|c| {
            matches!(c.kind_key.as_str(), "facebook_page" | "instagram")
                && c.status == StoredStatus::Verified
                && super::inbox::public::comments_enabled(deps.apps.as_ref(), c)
        }) {
            let Some(provider) = provider_for_kind(&cap.kind_key) else {
                continue;
            };
            let Some(poller) = deps.connectors.public_poller(provider) else {
                continue;
            };
            report.touched += 1;
            polled = true;
            let outcome = async {
                super::connector::refresh_tenant_hosts(deps, ws).await?;
                let (sealed, cursor, targets) = {
                    let mut r = deps.uow.tenant(ws).await?;
                    let sealed = r.capabilities().read_sealed(cap.id).await?;
                    let cursor = r.public_cursors().get(cap.id).await?;
                    let targets = uncertain_targets(r.as_mut(), cap.id).await?;
                    (sealed, cursor, targets)
                };
                let Some(sealed) = sealed else {
                    return Ok::<_, Failure>(vec![]);
                };
                let credential = open_credential(deps, ws, &sealed)?;
                let public = super::connector::adapter_public(&cap);
                let start = cursor.clone().unwrap_or_else(|| json!({}));
                let (mut drafts, next) = poller
                    .poll(ws, &credential, &public, &start)
                    .await
                    .map_err(Failure::Provider)?;
                if !targets.is_empty() {
                    // Best effort: a failed reconciliation is tried again next run, and the
                    // poll's items are stored all the same.
                    match poller.reconcile(&credential, &public, &targets).await {
                        Ok(found) => drafts.extend(found),
                        Err(e) => tracing::warn!(
                            job = job.name(),
                            workspace_id = %ws,
                            capability_id = %cap.id,
                            error_kind = e.kind(),
                            "the uncertain replies could not be reconciled this run"
                        ),
                    }
                }
                drop(credential);
                let mut r = deps.uow.tenant(ws).await?;
                r.people().lock_workspace().await?;
                let current = r.capabilities().lock(cap.id).await?;
                if !RECEIVING.contains(&r.workspace().get().await?.status)
                    || !current.is_some_and(|c| {
                        c.status == StoredStatus::Verified
                            && c.external_id == cap.external_id
                            && c.updated_at == cap.updated_at
                    })
                    || r.capabilities().read_sealed(cap.id).await?.as_ref() != Some(&sealed)
                    || r.public_cursors().get(cap.id).await? != cursor
                {
                    return Ok(vec![]);
                }
                let stored = webhook::store_polled(
                    deps,
                    r.as_mut(),
                    ws,
                    provider,
                    Some(cap.id),
                    drafts,
                    now,
                )
                .await?;
                r.public_cursors().store(cap.id, next, now).await?;
                r.commit().await?;
                Ok(stored)
            }
            .await;
            match outcome {
                Ok(stored) => {
                    for delivery in stored {
                        if matches!(delivery, Delivery::Stored(_)) {
                            report.changed += 1;
                        } else {
                            report.skipped += 1;
                        }
                    }
                }
                Err(e) => {
                    report.failed += 1;
                    step_failed(job, ws, Some(cap.id), &e);
                }
            }
        }
        if polled {
            let consumed = super::inbox::consumer::consume_workspace(deps, ws, now).await;
            report.failed += consumed.failed;
        }
    }
    finish(job, report)
}

/// The items of capability `cap` whose public reply of ours is uncertain (an outbox row in state
/// `unknown` naming the item), as the provider's targets: the most recent [`MAX_RECONCILED`] of
/// the capability's own (`OutboxRepo::uncertain_public_replies`), so that rows of other
/// capabilities or channels which never settle cannot crowd them out.
async fn uncertain_targets(
    r: &mut dyn TenantRepos,
    cap: CapabilityId,
) -> Result<Vec<crate::ports::connectors::PublicTarget>, AppError> {
    let mut targets = Vec::new();
    let mut seen = BTreeSet::new();
    for row in r
        .outbox()
        .uncertain_public_replies(cap, MAX_RECONCILED)
        .await?
    {
        let Some(item) = row.intent["public"]["item_id"]
            .as_str()
            .and_then(|id| id.parse::<uuid::Uuid>().ok())
        else {
            continue;
        };
        if !seen.insert(item) {
            continue;
        }
        let Some(item) = r
            .public_items()
            .get(jt_inbox::PublicItemId::from(item))
            .await?
        else {
            continue;
        };
        let subject_external_id = match item.subject_id {
            Some(id) => r.public_subjects().get(id).await?.map(|s| s.external_id),
            None => None,
        };
        targets.push(crate::ports::connectors::PublicTarget {
            kind: item.kind,
            external_id: item.external_id.clone(),
            parent_external_id: item.parent_external_id.clone(),
            subject_external_id,
        });
    }
    Ok(targets)
}

/// Hourly retry, serialized by the scheduler's iys_sync advisory lock. A lost acknowledgement
/// may repeat a submission. Sync metadata never changes the underlying local consent decision.
pub async fn run_iys_sync(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use jt_inbox::{Channel, ConsentKind, SyncState, Task, TaskId, TaskStatus};
    let job = Job::IysSync;
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        let result = async {
            let (credential, rows) = {
                let mut r = deps.uow.tenant(ws).await?;
                // Match commercial sends: inbox workspace before capability/FK row locks.
                // Provisioning may need this lock too; never acquire it in reverse order.
                r.people().lock_workspace().await?;
                let rows = r.consents().pending_sync(1000).await?;
                if rows.is_empty() {
                    return Ok::<_, AppError>(());
                }
                let mut credentials = iys_credentials(deps, r.as_mut(), ws).await?;
                // No usable slot (or ambiguous brands) must leave consent pending and ask the owner.
                if credentials.len() != 1 {
                    request_iys_provisioning(deps, r.as_mut(), ws, &rows, now).await?;
                    r.commit().await?;
                    return Ok(());
                }
                (credentials.remove(0), rows)
            };
            let Some(sync) = deps.connectors.consent(Provider::Netgsm) else {
                return Ok(());
            };
            for chunk in rows.chunks(500) {
                let mut wire = Vec::new();
                let mut valid = std::collections::BTreeSet::new();
                {
                    let mut r = deps.uow.tenant(ws).await?;
                    for row in chunk {
                        let channel = match row.channel {
                            Channel::Sms => "MESAJ",
                            Channel::Phone => "ARAMA",
                            Channel::Email => "EPOSTA",
                            _ => continue,
                        };
                        let Some(person) =
                            consent_recipient_person(r.as_mut(), row.person_id).await?
                        else {
                            continue;
                        };
                        if person.erased_at.is_some() {
                            continue;
                        }
                        let identities = r.identities().list(person.id).await?;
                        let candidates: Vec<_> = identities
                            .iter()
                            .filter(|i| i.active && i.channel == row.channel.identity_channel())
                            .collect();
                        if candidates.len() != 1 {
                            continue;
                        }
                        wire.push(crate::ports::connectors::ConsentRow {
                            recipient: candidates[0].value_normalized.clone(),
                            channel: channel.into(),
                            granted: row.kind != ConsentKind::Withdrawn,
                            source: "HS_WEB".into(),
                            at: row.at,
                        });
                        valid.insert(row.id);
                    }
                }
                // A full page uses at most two provider requests, not one request per decision.
                // No tenant transaction or row lock crosses the provider call.
                let result = if wire.is_empty() {
                    Ok(crate::ports::connectors::SendReceipt {
                        provider_id: String::new(),
                        cost_minor: None,
                    })
                } else {
                    sync.add(&credential, &wire).await
                };
                for row in chunk {
                    report.touched += 1;
                    if valid.contains(&row.id)
                        && matches!(result, Err(ConnectorError::Throttle { .. }))
                    {
                        report.skipped += 1;
                        continue;
                    }
                    // Unresolvable recipients also consume the bounded validation retry budget.
                    let ok = valid.contains(&row.id) && result.is_ok();
                    let mut r = deps.uow.tenant(ws).await?;
                    r.people().lock_workspace().await?;
                    let current = r
                        .consents()
                        .list(row.person_id)
                        .await?
                        .into_iter()
                        .find(|c| c.id == row.id);
                    if !current.is_some_and(|c| {
                        c.sync_state == row.sync_state && c.attempts == row.attempts
                    }) {
                        report.skipped += 1;
                        continue;
                    }
                    let attempts = row.attempts + 1;
                    let state = if ok {
                        SyncState::Sent
                    } else if attempts >= 5 {
                        SyncState::FailedFinal
                    } else {
                        SyncState::Failed
                    };
                    r.consents().set_sync(row.id, state, attempts).await?;
                    if state == SyncState::FailedFinal {
                        let person = consent_recipient_person(r.as_mut(), row.person_id)
                            .await?
                            .ok_or_else(|| AppError::not_found("consent person missing"))?;
                        let journey =
                            r.journeys().latest_for(person.id).await?.ok_or_else(|| {
                                AppError::conflict("consent requires a human follow-up journey")
                            })?;
                        let assignee = r
                            .memberships()
                            .list()
                            .await?
                            .into_iter()
                            .find(|m| {
                                m.status == jt_tenancy::MembershipStatus::Active
                                    && matches!(m.role_key.as_str(), "owner" | "manager")
                            })
                            .and_then(|m| m.user_id);
                        r.tasks()
                            .insert(Task {
                                id: TaskId::from(deps.ids.uuid()),
                                workspace_id: ws,
                                journey_id: journey.id,
                                title: format!(
                                    "Review failed IYS consent synchronization {}",
                                    row.id
                                ),
                                due_at: now,
                                assignee,
                                status: TaskStatus::Open,
                            })
                            .await?;
                    }
                    super::inbox::record(
                        r.as_mut(),
                        &system_ctx(job, ws, now),
                        "inbox.consent.synced",
                        "consent",
                        row.id,
                        json!({"person_id":row.person_id,"state":state,"attempts":attempts}),
                    )
                    .await?;
                    r.commit().await?;
                    if ok {
                        report.changed += 1;
                    } else {
                        report.failed += 1;
                    }
                }
            }
            Ok(())
        }
        .await;
        if let Err(e) = result {
            report.failed += 1;
            step_failed(job, ws, None, &Failure::App(e));
        }
    }
    finish(job, report)
}

/// One open owner task per workspace, shared by the pending backlog; hourly retries do not spam.
async fn request_iys_provisioning(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ws: WorkspaceId,
    rows: &[jt_inbox::Consent],
    now: OffsetDateTime,
) -> Result<(), AppError> {
    use jt_inbox::{Task, TaskId, TaskStatus};
    const TITLE: &str = "Provision IYS on the SMS line (select one brand)";
    r.people().lock_workspace().await?;
    if r.tasks()
        .query(crate::ports::inbox::TaskQueue::All, None, now)
        .await?
        .iter()
        .any(|t| t.title == TITLE)
    {
        return Ok(());
    }
    let owner = r
        .memberships()
        .list()
        .await?
        .into_iter()
        .find(|m| m.status == jt_tenancy::MembershipStatus::Active && m.role_key == "owner")
        .and_then(|m| m.user_id)
        .ok_or_else(|| AppError::conflict("IYS provisioning requires an active owner"))?;
    for row in rows {
        let Some(person) = consent_recipient_person(r, row.person_id).await? else {
            continue;
        };
        let Some(journey) = r.journeys().latest_for(person.id).await? else {
            continue;
        };
        r.tasks()
            .insert(Task {
                id: TaskId::from(deps.ids.uuid()),
                workspace_id: ws,
                journey_id: journey.id,
                title: TITLE.into(),
                due_at: now,
                assignee: Some(owner),
                status: TaskStatus::Open,
            })
            .await?;
        break;
    }
    Ok(())
}

async fn consent_recipient_person(
    r: &mut dyn TenantRepos,
    mut id: jt_inbox::PersonId,
) -> Result<Option<jt_inbox::Person>, AppError> {
    let mut visited = BTreeSet::new();
    loop {
        if !visited.insert(id) {
            return Err(AppError::conflict("cyclic person merge"));
        }
        let Some(person) = r.people().get(id).await? else {
            return Ok(None);
        };
        if let Some(target) = person.merged_into {
            id = target;
        } else {
            return Ok(Some(person));
        }
    }
}

/// Reconciles durable brake intents after restart; no content or budget decisions are made.
pub async fn run_studio_control(deps: &Deps) -> JobReport {
    let mut report = JobReport::default();
    let workspaces = match deps.uow.platform().await {
        Ok(mut r) => r.workspaces_list().await,
        Err(e) => Err(e),
    };
    let Ok(workspaces) = workspaces else {
        report.failed = 1;
        return report;
    };
    for w in workspaces {
        if w.status != WorkspaceStatus::Active {
            // A workspace that is not active runs nothing, and its panel is closed: what Jeeta
            // built at the ad platform is paused there, and goes on when the workspace is active
            // again (design 2026-11-10 B52). It is counted only when something changed.
            match super::ads::watch::watch_all(deps, w.id, deps.clock.now()).await {
                Ok(0) => {}
                Ok(n) => {
                    report.touched += 1;
                    report.changed += u64::from(n);
                }
                Err(_) => report.failed += 1,
            }
            continue;
        }
        report.touched += 1;
        if let Ok(n) = ads::sets::recheck_periods(deps, w.id).await {
            report.changed += u64::from(n);
        } else {
            report.failed += 1;
        }
        if let Ok(n) = ads::sets::dispatch_due(deps, w.id).await {
            report.changed += u64::from(n);
        } else {
            report.failed += 1;
        }
        if super::studio::control::reconcile_bindings(deps, w.id)
            .await
            .is_err()
        {
            report.failed += 1;
        } else {
            report.changed += 1;
        }
        // The ad campaigns Jeeta built (design 2026-11-10 §8.6): builds go on, the provider
        // follows a stop, and once an hour each running campaign is read.
        match super::ads::watch::watch_all(deps, w.id, deps.clock.now()).await {
            Ok(n) => report.changed += u64::from(n),
            Err(_) => report.failed += 1,
        }
    }
    report
}

/// Plan active workspaces every 10 minutes under `jeeta.jobs.studio_plan` (scheduler owns the
/// lock): olay-driven publishing's triggers and retirements (`social::planner`).
pub async fn run_studio_plan(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let mut report = JobReport::default();
    let workspaces = match deps.uow.platform().await {
        Ok(mut r) => r.workspaces_list().await,
        Err(e) => Err(e),
    };
    let Ok(workspaces) = workspaces else {
        report.failed = 1;
        return finish(Job::StudioPlan, report);
    };
    for w in workspaces
        .into_iter()
        .filter(|w| w.status == WorkspaceStatus::Active && w.plans_posts())
    {
        report.touched += 1;
        match social::planner::plan(deps, w.id, now).await {
            Ok(n) => report.changed += n,
            Err(e) => {
                report.failed += 1;
                step_failed(Job::StudioPlan, w.id, None, &Failure::App(e));
            }
        }
        match super::social::alerts::tell(deps, w.id, now).await {
            Ok(told) => report.changed += u64::from(told),
            Err(e) => {
                report.failed += 1;
                step_failed(Job::StudioPlan, w.id, None, &Failure::App(e));
            }
        }
        match materials::shoot_reminders::remind(deps, w.id, now).await {
            Ok(n) => report.changed += n,
            Err(e) => {
                report.failed += 1;
                step_failed(Job::StudioPlan, w.id, None, &Failure::App(e));
            }
        }
        match materials::library::mail_ending(deps, w.id, now).await {
            Ok(sent) => report.changed += u64::from(sent),
            Err(e) => {
                report.failed += 1;
                step_failed(Job::StudioPlan, w.id, None, &Failure::App(e));
            }
        }
        match social::weekly_report::mail_week(deps, w.id, now).await {
            Ok(sent) => report.changed += u64::from(sent),
            Err(e) => {
                report.failed += 1;
                step_failed(Job::StudioPlan, w.id, None, &Failure::App(e));
            }
        }
    }
    finish(Job::StudioPlan, report)
}

/// Tenant maintenance independent of strategy, once daily under its scheduler lock.
pub async fn run_studio_files_cleanup(deps: &Deps) -> JobReport {
    let mut report = JobReport::default();
    let workspaces = match deps.uow.platform().await {
        Ok(mut r) => r.workspaces_list().await,
        Err(e) => Err(e),
    };
    let Ok(workspaces) = workspaces else {
        report.failed = 1;
        return finish(Job::StudioFilesCleanup, report);
    };
    for w in workspaces {
        report.touched += 1;
        match materials::files::cleanup_files(deps, w.id).await {
            Ok(n) => report.changed += u64::from(n),
            Err(e) => {
                report.failed += 1;
                step_failed(Job::StudioFilesCleanup, w.id, None, &Failure::App(e));
            }
        }
    }
    finish(Job::StudioFilesCleanup, report)
}

/// System-only jobs: the scheduler owns their distinct advisory locks.
async fn run_studio_publications(deps: &Deps, job: Job) -> JobReport {
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, &[WorkspaceStatus::Active], &mut report).await {
        report.touched += 1;
        let result = if job == Job::StudioPublish {
            // First what must not go out is taken back from the platforms that hold it, then
            // what a platform can hold is left with it, then what is due is sent (design
            // 2026-11-10 §7.3). Each on its own: one failing does not stop the others.
            let withdrawn = social::publish::withdraw_stopped(deps, ws).await;
            let held = social::publish::hold_ahead(deps, ws).await;
            let sent = social::publish::publish_due(deps, ws).await;
            match (withdrawn, held, sent) {
                (Ok(withdrawn), Ok(held), Ok(sent)) => Ok(withdrawn + held + sent),
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => Err(e),
            }
        } else {
            // What went out is settled, then a hand-over that never learnt its outcome is looked
            // up at its platform and taken back when its slot no longer goes out. Each on its
            // own: one failing does not stop the other.
            let recovered = social::publish::recover_publications(deps, ws).await;
            let reconciled = social::publish::reconcile_unknown_hand_overs(deps, ws).await;
            match (recovered, reconciled) {
                (Ok(recovered), Ok(reconciled)) => Ok(recovered + reconciled),
                (Err(e), _) | (_, Err(e)) => Err(e),
            }
        };
        match result {
            Ok(n) => report.changed += u64::from(n),
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

async fn run_studio_learning(deps: &Deps, job: Job, now: OffsetDateTime) -> JobReport {
    let mut report = JobReport::default();
    for ws in workspaces(deps, job, ACTIVE, &mut report).await {
        report.touched += 1;
        let result = if job == Job::StudioMeasure {
            // What went out, and once a day what each social account's platform says of it.
            // Each on its own: a workspace whose posts cannot be measured still has accounts.
            let measured = results::measure::measure_due(deps, ws).await;
            let days = super::social::accounts::read_days(deps, ws, now).await;
            match (measured, days) {
                (Ok(measured), Ok(days)) => Ok(u64::from(measured) + u64::from(days)),
                (Err(e), _) | (_, Err(e)) => Err(e),
            }
        } else {
            results::learning::reweight_week(deps, ws, now)
                .await
                .map(u64::from)
        };
        match result {
            Ok(n) => report.changed += n,
            Err(e) => {
                report.failed += 1;
                step_failed(job, ws, None, &Failure::App(e));
            }
        }
    }
    finish(job, report)
}

// ---------------------------------------------------------------------------------------------
// whatsapp_app_sync
// ---------------------------------------------------------------------------------------------

/// Asks, once each, for the contacts and then the chat history of every WhatsApp number
/// onboarded beside the WhatsApp Business app (`connector_public.business_app`, see
/// [`super::whatsapp_app`]), in every `active` or `pending_payment` workspace: each live
/// `whatsapp_cloud` capability whose request is `due`, asked only while the capability is
/// verified (an unreachable one waits, but its window still closes). Meta takes each request
/// once, within 24 hours of the onboarding, so each step is one compare-and-swap around one call:
///
/// 1. under the capability's lock: a request found `requesting` (a run whose answer was never
///    written) becomes `unknown`, and one whose window has closed `expired`, each without asking,
///    whatever the capability's status; a `due` one of a verified capability is marked
///    `requesting` and committed before anything is asked;
/// 2. the provider is asked with no transaction open (`MessagingSender::request_app_sync`);
/// 3. under the lock again, only while the same onboarding (`onboarded_at`) still has the
///    request `requesting` (else `skipped`: a new onboarding started over meanwhile): an answer
///    is `requested` with the provider's `request_id` (`null` when it named none); a throttled
///    provider, or one the request never reached (`Transient`), puts it back to `due` (asked
///    again on the next run while the window is open; `failed`); an answer that may have been
///    lost after the request reached the provider, or one that neither took nor refused it (an
///    HTTP 5xx: the adapter says `Unknown`), is `unknown`, never asked again; any refusal is
///    `refused`, with the redacted failure line as its `reason`.
///
/// Each move to `requested`, `refused`, `unknown` or `expired` writes `connector.app_sync`
/// (`{kind_key, sync, state}`) and counts as `changed`.
pub async fn run_whatsapp_app_sync(deps: &Deps, now: OffsetDateTime) -> JobReport {
    use super::whatsapp_app::{BUSINESS_APP, SYNCS};
    let job = Job::WhatsappAppSync;
    let mut report = JobReport::default();
    let Some(messaging) = deps.connectors.messaging(Provider::Meta) else {
        return finish(job, report);
    };
    for (ws, capabilities) in connected_capabilities(deps, job, RECEIVING, &mut report).await {
        let ctx = system_ctx(job, ws, now);
        let sharing = capabilities.iter().filter(|c| {
            c.kind_key == "whatsapp_cloud" && c.connector_public.get(BUSINESS_APP).is_some()
        });
        for capability in sharing {
            for sync in SYNCS {
                match app_sync_step(deps, &ctx, capability.id, sync, messaging.as_ref()).await {
                    Ok(AppSyncStep::Idle) => {}
                    Ok(AppSyncStep::Moved) => {
                        report.touched += 1;
                        report.changed += 1;
                    }
                    Ok(AppSyncStep::Superseded) => {
                        report.touched += 1;
                        report.skipped += 1;
                    }
                    Ok(AppSyncStep::Retry(e)) => {
                        report.touched += 1;
                        report.failed += 1;
                        step_failed(job, ws, Some(capability.id), &Failure::Provider(e));
                    }
                    Err(e) => {
                        report.failed += 1;
                        step_failed(job, ws, Some(capability.id), &Failure::App(e));
                    }
                }
            }
        }
    }
    finish(job, report)
}

/// What one step of [`run_whatsapp_app_sync`] did.
enum AppSyncStep {
    /// Nothing to do: not due (any more), not verified, or no credential.
    Idle,
    /// The request moved to a settled state.
    Moved,
    /// Someone started the sharing over meanwhile: the answer was not written.
    Superseded,
    /// The provider was busy or unreachable: due again.
    Retry(ConnectorError),
}

/// One request of one capability (see [`run_whatsapp_app_sync`]).
async fn app_sync_step(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    sync: AppSync,
    messaging: &dyn MessagingSender,
) -> Result<AppSyncStep, AppError> {
    use super::whatsapp_app::{
        BUSINESS_APP, DUE, EXPIRED, REFUSED, REQUESTED, REQUESTING, UNKNOWN, state_of, sync_until,
        with_entry,
    };
    let now = ctx.now;
    let at = now
        .format(&Rfc3339)
        .map_err(|_| AppError::internal("a time cannot be written"))?;
    let (capability, sealed, onboarded) = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let capability = locked(repos.as_mut(), id).await?;
        if capability.status == StoredStatus::Retired {
            return Ok(AppSyncStep::Idle);
        }
        let settled = match state_of(&capability.connector_public, sync) {
            Some(DUE) if sync_until(&capability.connector_public).is_none_or(|end| now >= end) => {
                json!({ "state": EXPIRED, "at": at })
            }
            // Only a verified number is asked; any other waits for its next probe.
            Some(DUE) if capability.status != StoredStatus::Verified => {
                return Ok(AppSyncStep::Idle);
            }
            Some(DUE) => Value::Null,
            Some(REQUESTING) => json!({
                "state": UNKNOWN,
                "at": at,
                "reason": "the answer to the request was never recorded",
            }),
            _ => return Ok(AppSyncStep::Idle),
        };
        if !settled.is_null() {
            write_app_sync(repos.as_mut(), ctx, capability, sync, settled).await?;
            repos.commit().await?;
            return Ok(AppSyncStep::Moved);
        }
        let Some(sealed) = repos.capabilities().read_sealed(id).await? else {
            return Ok(AppSyncStep::Idle);
        };
        let onboarded = capability.connector_public[BUSINESS_APP]["onboarded_at"].clone();
        let mut marked = capability;
        marked.connector_public = with_entry(
            &marked.connector_public,
            sync,
            json!({ "state": REQUESTING, "at": at }),
        );
        marked.updated_at = now;
        repos.capabilities().update(marked.clone()).await?;
        repos.commit().await?;
        (marked, sealed, onboarded)
    };

    let answer = {
        let credential = open_credential(deps, ctx.workspace_id, &sealed)?;
        let public = super::connector::adapter_public(&capability);
        messaging.request_app_sync(&credential, &public, sync).await
    };

    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let current = locked(repos.as_mut(), id).await?;
    if current.connector_public[BUSINESS_APP]["onboarded_at"] != onboarded
        || state_of(&current.connector_public, sync) != Some(REQUESTING)
    {
        return Ok(AppSyncStep::Superseded);
    }
    let line = |e: &ConnectorError| super::failure::failure_reason(Some(Provider::Meta), e);
    let (entry, step) = match answer {
        // Meta's request id when it named one (kept for its support), else `null`.
        Ok(Some(receipt)) => (
            json!({
                "state": REQUESTED,
                "at": at,
                "request_id": Some(receipt.provider_id).filter(|id| !id.is_empty()),
            }),
            AppSyncStep::Moved,
        ),
        Ok(None) => (json!({ "state": DUE }), AppSyncStep::Idle),
        Err(e @ (ConnectorError::Throttle { .. } | ConnectorError::Transient { .. })) => (
            json!({ "state": DUE, "at": at, "retry_reason": line(&e) }),
            AppSyncStep::Retry(e),
        ),
        Err(e @ ConnectorError::Unknown { .. }) => (
            json!({ "state": UNKNOWN, "at": at, "reason": line(&e) }),
            AppSyncStep::Moved,
        ),
        Err(e) => (
            json!({ "state": REFUSED, "at": at, "reason": line(&e) }),
            AppSyncStep::Moved,
        ),
    };
    write_app_sync(repos.as_mut(), ctx, current, sync, entry).await?;
    repos.commit().await?;
    Ok(step)
}

/// Writes `entry` as request `sync` of `capability` (locked in `repos`), and
/// `connector.app_sync` when it settles the request (`requested`, `refused`, `unknown`,
/// `expired`).
async fn write_app_sync(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    mut capability: Capability,
    sync: AppSync,
    entry: Value,
) -> Result<(), AppError> {
    use super::whatsapp_app::{DUE, with_entry};
    let state = entry["state"].as_str().unwrap_or(DUE).to_owned();
    capability.connector_public = with_entry(&capability.connector_public, sync, entry);
    capability.updated_at = ctx.now;
    let (id, kind_key) = (capability.id, capability.kind_key.clone());
    repos.capabilities().update(capability).await?;
    if state != DUE {
        let in_force = version_in_force(repos).await?;
        append(
            repos,
            ctx,
            "connector.app_sync",
            "capability",
            id,
            in_force,
            json!({ "kind_key": kind_key, "sync": sync.key(), "state": state }),
        )
        .await?;
    }
    Ok(())
}

//! The in-memory tables, the checks shared by the bundles, and the unit of work with its
//! transactions.

use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::{
    AgentConnectionRow, ApiKeyRow, LedgerRow, MembershipRow, MembershipView, OAuthPendingRow,
    OperatorRow, PlatformRepos, PlatformSessionRow, ProbeRun, SessionRow, TenantRepos, UnitOfWork,
    UserRepos, UserRow, WorkspacePolicy, WorkspaceRow,
};
use jt_capability::{
    BudgetItem, BudgetItemId, BudgetSpend, Capability, CapabilityGroup, CapabilityGroupId,
    CapabilityId,
};
use jt_connector::InboundEvent;
use jt_ledger::{Actor, LedgerEntry};
use jt_strategy::{
    ConsultationEntry, Hypothesis, StrategyVersion, StrategyVersionId, VersionStatus,
};
use jt_tenancy::{
    MembershipId, MembershipStatus, RoleDef, RoleId, SystemRole, UserId, WorkspaceId,
};
use time::OffsetDateTime;

use super::platform::MemPlatform;
use super::tenant::MemTenant;
use super::user::MemUser;

/// A role together with the workspace it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRole {
    pub workspace_id: WorkspaceId,
    pub role: RoleDef,
}

/// A hypothesis together with the version (and workspace) it belongs to and its place in the
/// version's list.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredHypothesis {
    pub workspace_id: WorkspaceId,
    pub version_id: StrategyVersionId,
    pub position: i32,
    pub hypothesis: Hypothesis,
}

/// A consultation entry together with the workspace it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredConsultationEntry {
    pub workspace_id: WorkspaceId,
    pub entry: ConsultationEntry,
}

/// A capability together with its sealed credentials. The stored `capability` keeps
/// `has_sealed_config` false and `budget_item_ids` empty: reads derive both, from `sealed` and
/// from the budget links, as `jt_pg` does.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredCapability {
    pub capability: Capability,
    pub sealed: Option<Vec<u8>>,
    pub iys_sealed: Option<Vec<u8>>,
}

/// A capability group together with when it was created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredCapabilityGroup {
    pub group: CapabilityGroup,
    pub created_at: OffsetDateTime,
}

/// One capability in one group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredGroupMember {
    pub workspace_id: WorkspaceId,
    pub group_id: CapabilityGroupId,
    pub capability_id: CapabilityId,
}

/// One capability spending from one budget item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredBudgetLink {
    pub workspace_id: WorkspaceId,
    pub capability_id: CapabilityId,
    pub budget_item_id: BudgetItemId,
}

/// An inbound event together with its raw body, as received (`None` once purged).
#[derive(Clone, Debug, PartialEq)]
pub struct StoredInboundEvent {
    pub event: InboundEvent,
    pub raw: Option<Vec<u8>>,
}

/// An outbound row plus the original provider-job and status views used by job assertions.
/// Both views are updated together when a delivery report is recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredOutboundJob {
    pub row: jt_app::ports::compliance::OutboundJobRow,
    pub workspace_id: WorkspaceId,
    pub capability_id: CapabilityId,
    pub job_id: String,
    pub status: Option<jt_app::ports::connectors::DeliveryStatus>,
}

/// A workspace's policies together with when they were last set. The leads policy is kept as
/// the stored object (`workspace_policies.leads_policy`): only the keys someone set, read over
/// the defaults; `policy.leads` is not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredWorkspacePolicy {
    pub workspace_id: WorkspaceId,
    pub policy: WorkspacePolicy,
    pub leads: serde_json::Value,
    pub updated_at: OffsetDateTime,
}

/// Every table, in insertion order.
/// One key's wake row as the fake stores it (`AgentConnectionRepo::wake_*`).
#[derive(Clone, Debug)]
pub struct StoredWake {
    pub workspace_id: WorkspaceId,
    pub row: jt_app::ports::wake::AgentWakeRow,
    pub sealed: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default)]
pub struct MemState {
    pub ads_books: Vec<(WorkspaceId, jt_app::ports::ads::AdsBook)>,
    pub setups: Vec<(WorkspaceId, jt_app::ports::setup::SetupState)>,
    pub two_steps: Vec<jt_app::ports::setup::TwoStepRow>,
    pub module_registries: Vec<(WorkspaceId, serde_json::Value)>,
    pub module_holds: Vec<jt_app::ports::ModuleHold>,
    pub payments: Vec<jt_app::ports::billing::PaymentNotification>,
    pub entitlements: Vec<jt_app::ports::billing::WorkspaceEntitlement>,
    pub activation_codes: Vec<jt_app::ports::billing::ActivationCodeRow>,
    pub billing_references: Vec<(WorkspaceId, String)>,
    pub studio: super::studio::MemStudio,
    pub materials: super::materials::MemMaterials,
    pub production_projects: Vec<jt_app::ports::production_projects::ProductionProject>,
    /// The ad campaigns, each with its closed mark.
    pub ads_campaigns: Vec<super::ads::StoredCampaign>,
    pub material_productions: Vec<jt_app::ports::material_productions::ProductionRecord>,
    pub posts: super::posts::MemPosts,
    pub calls: super::calls::MemCalls,
    pub devices: super::devices::MemDevices,
    pub prospects: super::prospects::MemProspects,
    pub distribution: super::distribution::MemDistribution,
    pub outreach: super::outreach::MemOutreach,
    pub mail_files: super::mail_files::MemMailFiles,
    pub inbox: super::inbox::MemInbox,
    /// The knowledge bases (`0046_knowledge_base`).
    pub knowledge: super::knowledge::MemKnowledge,
    /// The automatic replies' queue and runs (`0047_inbox_auto_reply`).
    pub auto_reply: super::autoreply::MemAutoReply,
    /// The owner's email notices (`0049_owner_notices`).
    pub notices: Vec<(jt_tenancy::WorkspaceId, jt_app::ports::notices::NoticeRow)>,
    /// Chat messages' files (`0055_message_media`, `0061_chat_files_every_channel`).
    pub message_media: Vec<(
        jt_tenancy::WorkspaceId,
        jt_app::ports::message_media::MessageMediaRow,
    )>,
    /// The design module's parts, versions, files and work orders (`0067_designs`).
    pub designs: super::designs::MemDesigns,
    /// The sales module's stages, orders and approvals (`0078_sales`).
    pub sales: super::sales::MemSales,
    /// The fields businesses add to the modules' records (`0111_own_fields`).
    pub own_fields: super::own_fields::MemOwnFields,
    /// What businesses offer one another (`0099_showcase`).
    pub showcase: super::showcase::MemShowcase,
    /// What the ideas are planned from (`0092_board`).
    pub board: Vec<(jt_tenancy::WorkspaceId, jt_app::ports::board::BoardRecord)>,
    /// Complaints, crises, hand jobs and looks (`0088_community`).
    pub community: Vec<(
        jt_tenancy::WorkspaceId,
        jt_app::ports::community::CommunityRecord,
    )>,
    /// The past-results module's goals (`0080_results`).
    pub results_goals: Vec<(jt_tenancy::WorkspaceId, jt_app::ports::results::GoalRow)>,
    pub results_reviews: Vec<(jt_tenancy::WorkspaceId, jt_app::ports::results::ReviewRow)>,
    pub results_notices: Vec<(jt_tenancy::WorkspaceId, jt_app::ports::results::NoticeRow)>,
    pub results_work_seen: Vec<(jt_tenancy::WorkspaceId, String, OffsetDateTime)>,
    pub site_days: Vec<(jt_tenancy::WorkspaceId, jt_app::ports::results::SiteDay)>,
    /// The module graph's shared records and their marks (`0069_flow_records`).
    pub flow: super::flow::MemFlow,
    /// The calls of the services (`0101_service_calls`).
    pub service_calls: super::service_calls::MemServiceCalls,
    /// The content studio's edit documents, their log, runs, models and model settings
    /// (`0058_content_studio`).
    pub studio_store: super::studio_edits::MemStudioStore,
    /// The ideas module's ideas (`0079_ideas`), each with its workspace.
    pub ideas: Vec<(WorkspaceId, jt_studio::Idea)>,
    pub workspaces: Vec<WorkspaceRow>,
    pub users: Vec<UserRow>,
    pub sessions: Vec<SessionRow>,
    pub password_resets: Vec<jt_app::ports::PasswordResetRow>,
    pub email_verifications: Vec<jt_app::ports::EmailVerificationRow>,
    /// Device bridges waiting for their pairing code (`0073_device_pairings`).
    pub device_pairings: Vec<jt_app::ports::devices::DevicePairingRow>,
    /// Agents' upload links (`0075_studio_upload_links`).
    pub upload_links: Vec<jt_app::ports::files::UploadLinkRow>,
    pub roles: Vec<StoredRole>,
    pub memberships: Vec<MembershipRow>,
    pub api_keys: Vec<ApiKeyRow>,
    pub agent_connections: Vec<AgentConnectionRow>,
    /// The MCP endpoint's OAuth requests, grants, codes and tokens (`0064_mcp_oauth`).
    pub mcp_oauth: super::mcp_oauth::MemOAuth,
    /// The keys' wake rows, each with its workspace and sealed token.
    pub agent_wakes: Vec<StoredWake>,
    pub ledger: Vec<LedgerRow>,
    pub operators: Vec<OperatorRow>,
    pub platform_sessions: Vec<PlatformSessionRow>,
    pub strategy_versions: Vec<StrategyVersion>,
    pub hypotheses: Vec<StoredHypothesis>,
    pub studio_learning: Vec<(WorkspaceId, jt_strategy::HypothesisId, String, f32)>,
    pub consultation: Vec<StoredConsultationEntry>,
    pub capabilities: Vec<StoredCapability>,
    pub capability_groups: Vec<StoredCapabilityGroup>,
    pub capability_group_members: Vec<StoredGroupMember>,
    pub budget_items: Vec<BudgetItem>,
    pub capability_budget_links: Vec<StoredBudgetLink>,
    pub budget_spend: Vec<BudgetSpend>,
    pub workspace_policies: Vec<StoredWorkspacePolicy>,
    pub inbound_events: Vec<StoredInboundEvent>,
    pub oauth_pending: Vec<OAuthPendingRow>,
    pub probe_runs: Vec<ProbeRun>,
    pub outbound_jobs: Vec<StoredOutboundJob>,
}

impl MemState {
    pub(super) fn workspace(&self, ws: WorkspaceId) -> Option<&WorkspaceRow> {
        self.workspaces.iter().find(|w| w.id == ws)
    }

    pub(super) fn user(&self, id: UserId) -> Option<&UserRow> {
        self.users.iter().find(|u| u.id == id)
    }

    pub(super) fn role_in(&self, ws: WorkspaceId, id: RoleId) -> Option<&RoleDef> {
        self.roles
            .iter()
            .find(|r| r.workspace_id == ws && r.role.id == id)
            .map(|r| &r.role)
    }

    pub(super) fn version_in(
        &self,
        ws: WorkspaceId,
        id: StrategyVersionId,
    ) -> Option<&StrategyVersion> {
        self.strategy_versions
            .iter()
            .find(|v| v.workspace_id == ws && v.id == id)
    }

    /// `NOT_FOUND` unless version `id` belongs to `ws`, as `jt_pg` checks before hanging a
    /// hypothesis or a consultation entry off it.
    pub(super) fn ensure_version(
        &self,
        ws: WorkspaceId,
        id: StrategyVersionId,
    ) -> Result<(), AppError> {
        self.version_in(ws, id)
            .map(|_| ())
            .ok_or_else(|| AppError::not_found("no such strategy version"))
    }

    /// The workspace's version in `status`.
    pub(super) fn version_with_status(
        &self,
        ws: WorkspaceId,
        status: VersionStatus,
    ) -> Option<&StrategyVersion> {
        self.strategy_versions
            .iter()
            .find(|v| v.workspace_id == ws && v.status == status)
    }

    pub(super) fn membership_in(
        &self,
        ws: WorkspaceId,
        id: MembershipId,
    ) -> Option<&MembershipRow> {
        self.memberships
            .iter()
            .find(|m| m.workspace_id == ws && m.id == id)
    }

    /// Whether `user` holds a membership in `ws` that is not `Removed`, other than `except`.
    pub(super) fn has_live_membership(
        &self,
        ws: WorkspaceId,
        user: UserId,
        except: MembershipId,
    ) -> bool {
        self.memberships.iter().any(|m| {
            m.workspace_id == ws
                && m.user_id == Some(user)
                && m.status != MembershipStatus::Removed
                && m.id != except
        })
    }

    pub(super) fn is_owner_role(&self, ws: WorkspaceId, id: RoleId) -> bool {
        self.role_in(ws, id)
            .is_some_and(|r| r.is_system && r.key == SystemRole::Owner.key())
    }

    /// Active owner memberships of `ws`, oldest first.
    pub(super) fn active_owners(&self, ws: WorkspaceId) -> Vec<&MembershipRow> {
        let mut owners: Vec<&MembershipRow> = self
            .memberships
            .iter()
            .filter(|m| {
                m.workspace_id == ws
                    && m.status == MembershipStatus::Active
                    && self.is_owner_role(ws, m.role_id)
            })
            .collect();
        owners.sort_by_key(|m| (m.created_at, m.id));
        owners
    }

    /// Checks the role for `ws`: a dangling workspace is `INTERNAL`, a taken key or id `CONFLICT`.
    pub(super) fn check_new_role(&self, ws: WorkspaceId, role: &RoleDef) -> Result<(), AppError> {
        exists(self.workspace(ws).is_some(), "roles.workspace_id")?;
        unique(
            !self
                .roles
                .iter()
                .any(|r| r.role.id == role.id || (r.workspace_id == ws && r.role.key == role.key)),
            "role key is already taken",
        )
    }

    /// Checks a new membership's references and the one-live-membership-per-user rule. A role that
    /// is not the membership's workspace's is `NOT_FOUND`, checked first as in `jt_pg`.
    pub(super) fn check_new_membership(&self, row: &MembershipRow) -> Result<(), AppError> {
        role_in_workspace(self, row.workspace_id, row.role_id)?;
        exists(
            self.workspace(row.workspace_id).is_some(),
            "memberships.workspace_id",
        )?;
        if let Some(user) = row.user_id {
            exists(self.user(user).is_some(), "memberships.user_id")?;
        }
        if let Some(by) = row.invited_by {
            exists(self.user(by).is_some(), "memberships.invited_by")?;
        }
        unique(
            !self.memberships.iter().any(|m| m.id == row.id),
            "membership id is already taken",
        )?;
        if let Some(hash) = &row.invite_token_hash {
            unique(
                !self
                    .memberships
                    .iter()
                    .any(|m| m.invite_token_hash.as_ref() == Some(hash)),
                "invite token is already taken",
            )?;
        }
        if let (Some(user), true) = (row.user_id, row.status != MembershipStatus::Removed) {
            unique(
                !self.has_live_membership(row.workspace_id, user, row.id),
                "the user is already a member of this workspace",
            )?;
        }
        Ok(())
    }

    pub(super) fn check_new_ledger_entry(&self, entry: &LedgerEntry) -> Result<(), AppError> {
        exists(
            self.workspace(entry.workspace_id).is_some(),
            "ledger_entries.workspace_id",
        )
    }

    pub(super) fn membership_view(&self, m: &MembershipRow) -> Result<MembershipView, AppError> {
        let ws = self
            .workspace(m.workspace_id)
            .ok_or_else(|| dangling("memberships.workspace_id"))?;
        let role = self
            .role_in(m.workspace_id, m.role_id)
            .ok_or_else(|| dangling("memberships.role_id"))?;
        Ok(MembershipView {
            membership_id: m.id,
            workspace_id: ws.id,
            workspace_name: ws.name.clone(),
            workspace_slug: ws.slug.clone(),
            workspace_status: ws.status,
            role_key: role.key.clone(),
            permissions: role.permissions.clone(),
            copy_of: None,
        })
    }
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn dangling(reference: &str) -> AppError {
    AppError::internal(format!("{reference} references a row that does not exist"))
}

/// Refuses a write whose reference, a foreign key in the schema named `table.column`, points
/// nowhere, answering as `jt_pg::map_sqlx` does: `NOT_FOUND` for a role, user or workspace (which
/// the caller supplied), `INTERNAL` for anything else.
pub(super) fn exists(found: bool, reference: &str) -> Result<(), AppError> {
    if found {
        return Ok(());
    }
    let column = reference.rsplit('.').next().unwrap_or(reference);
    let kind = if column.ends_with("role_id") {
        Some("role")
    } else if column.ends_with("workspace_id") {
        Some("workspace")
    } else if matches!(
        column,
        "user_id" | "invited_by" | "issued_by" | "approved_by" | "started_by"
    ) {
        Some("user")
    } else {
        None
    };
    match kind {
        Some(kind) => Err(AppError::not_found(format!("no such {kind}"))),
        None => Err(dangling(reference)),
    }
}

/// `NOT_FOUND` unless role `id` belongs to workspace `ws`, as `jt_pg` checks before every write
/// that sets a role (a foreign key alone would accept another workspace's role).
pub(super) fn role_in_workspace(
    state: &MemState,
    ws: WorkspaceId,
    id: RoleId,
) -> Result<(), AppError> {
    if state.role_in(ws, id).is_some() {
        Ok(())
    } else {
        Err(AppError::not_found("no such role"))
    }
}

/// `CONFLICT` unless the value is free (a unique key in the schema).
pub(super) fn unique(free: bool, message: &str) -> Result<(), AppError> {
    if free {
        Ok(())
    } else {
        Err(AppError::conflict(message))
    }
}

/// `INTERNAL` when a row for `row_ws` is handed to the tenant bundle of `ws`.
pub(super) fn same_workspace(ws: WorkspaceId, row_ws: WorkspaceId) -> Result<(), AppError> {
    if ws == row_ws {
        Ok(())
    } else {
        Err(AppError::internal(format!(
            "a row for workspace {row_ws} was given to the bundle of workspace {ws}"
        )))
    }
}

pub(super) fn actor_kind(actor: &Actor) -> &'static str {
    match actor {
        Actor::Human { .. } => "human",
        Actor::Agent { .. } => "agent",
        Actor::System { .. } => "system",
    }
}

// ---------------------------------------------------------------------------------------------
// The unit of work and its transactions
// ---------------------------------------------------------------------------------------------

/// An in-memory `UnitOfWork`. Clones share the same tables.
#[derive(Clone, Default)]
pub struct InMemoryUow {
    studio_lock: Arc<tokio::sync::Mutex<()>>,
    /// The OAuth rows' lock (`McpOAuthRepo::grant_lock`, `code_lock`, `token_lock`): one for
    /// all, held to the end of the bundle, as Postgres holds its row locks.
    oauth_lock: Arc<tokio::sync::Mutex<()>>,
    state: Arc<Mutex<MemState>>,
    ledger_seq: Arc<AtomicI64>,
    /// How many of the next `CapabilityRepo::set_sealed` calls fail
    /// ([`InMemoryUow::fail_set_sealed`]).
    set_sealed_faults: Arc<AtomicUsize>,
    inbox_task_status_faults: Arc<AtomicUsize>,
    inbox_consumption_faults: Arc<AtomicUsize>,
    mail_cursor_faults: Arc<AtomicUsize>,
    /// How many of the next `NoticeRepo::insert` calls fail ([`InMemoryUow::fail_notice_insert`]).
    notice_insert_faults: Arc<AtomicUsize>,
    studio_brake_faults: Arc<AtomicUsize>,
    capability_after_list: Arc<Mutex<Option<StoredCapability>>>,
    budget_item_after_list: Arc<Mutex<Option<BudgetItem>>>,
    after_call_insert: Arc<Mutex<Option<CallInsertHook>>>,
    after_message_lookup: Arc<Mutex<Option<CallInsertHook>>>,
    bundle_seq: Arc<AtomicU64>,
    lock_journal: Arc<Mutex<Vec<(u64, &'static str)>>>,
    /// How many reads of open owner items were made ([`InMemoryUow::owner_item_reads`]).
    owner_item_reads: Arc<AtomicUsize>,
    /// How many reads judging a production's studio makes were made
    /// ([`InMemoryUow::studio_reads`]).
    studio_reads: Arc<AtomicUsize>,
    /// How many areas lists of the live areas returned ([`InMemoryUow::area_rows_read`]).
    area_rows_read: Arc<AtomicUsize>,
}

/// A change made to the tables inside the bundle that next stores a call session.
pub(super) type CallInsertHook = Arc<dyn Fn(&mut MemState) + Send + Sync>;

impl InMemoryUow {
    pub fn new() -> Self {
        Self::default()
    }

    /// Changes the committed tables directly (test setup a use case has no path for).
    pub fn edit(&self, f: impl FnOnce(&mut MemState)) {
        f(&mut lock(&self.state));
    }

    /// Runs `hook` on the tables inside the bundle that next stores a call session, as a write of
    /// that bundle: something that changes right after the first call fence passed.
    pub fn after_call_insert(&self, hook: impl Fn(&mut MemState) + Send + Sync + 'static) {
        *lock(&self.after_call_insert) = Some(Arc::new(hook));
    }

    /// Runs `hook` on the tables inside the bundle that next looks a message up by its provider
    /// id (`MessageRepo::find_by_external_id`), as a write of that bundle right after the read:
    /// something another bundle changed between that read and what follows it.
    pub fn after_message_lookup(&self, hook: impl Fn(&mut MemState) + Send + Sync + 'static) {
        *lock(&self.after_message_lookup) = Some(Arc::new(hook));
    }

    /// The advisory locks bundles took, in order: `(bundle, lock)` with `lock` `"inbox"`
    /// (`PersonRepo::lock_workspace`) or `"pool"` (`ProspectRepo::lock_pool`), each bundle
    /// numbered from 1 as it opened. Locks are not modelled; this records the order taken.
    pub fn lock_journal(&self) -> Vec<(u64, &'static str)> {
        lock(&self.lock_journal).clone()
    }

    /// How many reads of open owner items (`AutoReplyRepo::owner_items_open` and
    /// `owner_items_open_counts`) every bundle made so far: what a page of the inbox costs.
    pub fn owner_item_reads(&self) -> usize {
        self.owner_item_reads.load(Ordering::SeqCst)
    }

    /// How many reads of what judging a production's studio reads (the material listing, the
    /// brand, a production request, an area's edit document and runs, the declared models and
    /// their settings) every bundle made so far: what a call that judges many areas costs.
    pub fn studio_reads(&self) -> usize {
        self.studio_reads.load(Ordering::SeqCst)
    }

    /// How many areas every list of the live areas (`ProjectRepo::list_live_areas`) returned so
    /// far: what a call that should read one area costs in the others.
    pub fn area_rows_read(&self) -> usize {
        self.area_rows_read.load(Ordering::SeqCst)
    }

    /// A copy of the committed tables, for assertions.
    pub fn snapshot(&self) -> MemState {
        lock(&self.state).clone()
    }

    /// Model an attach committing after a capability list under READ COMMITTED. The next
    /// list returns the old row; subsequent reads see this committed replacement.
    pub fn replace_capability_after_list(&self, row: StoredCapability) {
        *lock(&self.capability_after_list) = Some(row);
    }

    /// Model a budget edit (Bütçe's writes lock only the item) committing after a bundle listed
    /// the items, under READ COMMITTED: the next `BudgetRepo::list_items` of the item's workspace
    /// answers the old row; every read after it in that bundle (a lock) and every later bundle
    /// sees this committed replacement.
    pub fn replace_budget_item_after_list(&self, item: BudgetItem) {
        *lock(&self.budget_item_after_list) = Some(item);
    }

    /// Fail the next brake writes to exercise atomic binding rollback.
    pub fn fail_studio_brake(&self, times: usize) {
        self.studio_brake_faults.store(times, Ordering::SeqCst);
    }

    pub fn fail_mail_cursor(&self, times: usize) {
        self.mail_cursor_faults.store(times, Ordering::SeqCst);
    }

    /// Fail the next owner's notice writes, as a database error would.
    pub fn fail_notice_insert(&self, times: usize) {
        self.notice_insert_faults.store(times, Ordering::SeqCst);
    }

    /// Fail completion after consumer effects to exercise atomic rollback.
    pub fn fail_inbox_consumption(&self, times: usize) {
        self.inbox_consumption_faults.store(times, Ordering::SeqCst);
    }

    /// Fail the next task-status effect calls to exercise transaction rollback.
    pub fn fail_inbox_task_status(&self, times: usize) {
        self.inbox_task_status_faults.store(times, Ordering::SeqCst);
    }
    /// Makes the next `times` calls of `CapabilityRepo::set_sealed`, in any bundle, fail with
    /// `INTERNAL` (spoiling their bundle, as a failed statement aborts a Postgres transaction):
    /// a database failing at the moment a credential is written.
    pub fn fail_set_sealed(&self, times: usize) {
        self.set_sealed_faults.store(times, Ordering::SeqCst);
    }

    /// Seeds a queued provider job at the current time for delivery-poll tests.
    pub fn add_outbound_job(&self, ws: WorkspaceId, capability_id: CapabilityId, job_id: &str) {
        let now = OffsetDateTime::now_utc();
        lock(&self.state).outbound_jobs.push(StoredOutboundJob {
            row: jt_app::ports::compliance::OutboundJobRow {
                id: uuid::Uuid::now_v7(),
                workspace_id: ws,
                capability_id,
                provider_job_id: Some(job_id.to_owned()),
                message_id: None,
                state: jt_app::ports::compliance::OutboundJobState::Queued,
                last_status: None,
                created_at: now,
                updated_at: now,
            },
            workspace_id: ws,
            capability_id,
            job_id: job_id.to_owned(),
            status: None,
        });
    }
}

type Op = Box<dyn Fn(&mut MemState) + Send + Sync>;

/// One bundle's transaction: a private working copy plus the writes to replay on commit.
pub(super) struct MemTx {
    studio_lock: Arc<tokio::sync::Mutex<()>>,
    studio_guard: Option<tokio::sync::OwnedMutexGuard<()>>,
    oauth_lock: Arc<tokio::sync::Mutex<()>>,
    oauth_guard: Option<tokio::sync::OwnedMutexGuard<()>>,
    shared: Arc<Mutex<MemState>>,
    ledger_seq: Arc<AtomicI64>,
    set_sealed_faults: Arc<AtomicUsize>,
    inbox_task_status_faults: Arc<AtomicUsize>,
    inbox_consumption_faults: Arc<AtomicUsize>,
    mail_cursor_faults: Arc<AtomicUsize>,
    /// How many of the next `NoticeRepo::insert` calls fail ([`InMemoryUow::fail_notice_insert`]).
    notice_insert_faults: Arc<AtomicUsize>,
    studio_brake_faults: Arc<AtomicUsize>,
    capability_after_list: Arc<Mutex<Option<StoredCapability>>>,
    budget_item_after_list: Arc<Mutex<Option<BudgetItem>>>,
    pub(super) after_call_insert: Arc<Mutex<Option<CallInsertHook>>>,
    pub(super) after_message_lookup: Arc<Mutex<Option<CallInsertHook>>>,
    bundle: u64,
    lock_journal: Arc<Mutex<Vec<(u64, &'static str)>>>,
    owner_item_reads: Arc<AtomicUsize>,
    studio_reads: Arc<AtomicUsize>,
    area_rows_read: Arc<AtomicUsize>,
    pub(super) work: MemState,
    pub(super) inbox_write_at: Option<OffsetDateTime>,
    ops: Vec<Op>,
    /// Set once a call on the bundle has failed; `commit` then refuses.
    spoiled: bool,
    /// The working copy, the number of writes and the spoiled flag at each savepoint, the latest
    /// last: one savepoint may be taken inside another, as Postgres's of one name nest.
    saved: Vec<(MemState, usize, bool)>,
}

impl MemTx {
    /// Counts one read of open owner items ([`InMemoryUow::owner_item_reads`]).
    pub(super) fn count_owner_item_read(&self) {
        self.owner_item_reads.fetch_add(1, Ordering::SeqCst);
    }

    /// Counts one studio read ([`InMemoryUow::studio_reads`]).
    pub(super) fn count_studio_read(&self) {
        self.studio_reads.fetch_add(1, Ordering::SeqCst);
    }

    /// Counts `n` areas a list returned ([`InMemoryUow::area_rows_read`]).
    pub(super) fn count_area_rows(&self, n: usize) {
        self.area_rows_read.fetch_add(n, Ordering::SeqCst);
    }

    /// Records that this bundle took advisory lock `name` ([`InMemoryUow::lock_journal`]).
    pub(super) fn journal_lock(&self, name: &'static str) {
        lock(&self.lock_journal).push((self.bundle, name));
    }

    /// Takes the OAuth rows' lock until the bundle ends and, after waiting for it, refreshes the
    /// working copy from what other bundles committed (replaying this bundle's own writes), as a
    /// Postgres `select … for update` re-reads the row it waited for.
    pub(super) async fn lock_oauth(&mut self) {
        if self.oauth_guard.is_none() {
            self.oauth_guard = Some(Arc::clone(&self.oauth_lock).lock_owned().await);
            self.work = lock(&self.shared).clone();
            for op in &self.ops {
                op(&mut self.work);
            }
        }
    }

    // Studio writes keep their lock until commit/drop, and refresh after waiting, so a fake
    // cannot hand two workers ownership of the same Sending attempt.
    pub(super) async fn lock_studio(&mut self) {
        if self.studio_guard.is_none() {
            self.studio_guard = Some(Arc::clone(&self.studio_lock).lock_owned().await);
            self.work = lock(&self.shared).clone();
            for op in &self.ops {
                op(&mut self.work);
            }
        }
    }

    pub(super) fn begin(uow: &InMemoryUow) -> MemTx {
        MemTx {
            studio_lock: Arc::clone(&uow.studio_lock),
            studio_guard: None,
            oauth_lock: Arc::clone(&uow.oauth_lock),
            oauth_guard: None,
            shared: Arc::clone(&uow.state),
            ledger_seq: Arc::clone(&uow.ledger_seq),
            set_sealed_faults: Arc::clone(&uow.set_sealed_faults),
            inbox_task_status_faults: Arc::clone(&uow.inbox_task_status_faults),
            inbox_consumption_faults: Arc::clone(&uow.inbox_consumption_faults),
            mail_cursor_faults: Arc::clone(&uow.mail_cursor_faults),
            notice_insert_faults: Arc::clone(&uow.notice_insert_faults),
            studio_brake_faults: Arc::clone(&uow.studio_brake_faults),
            capability_after_list: Arc::clone(&uow.capability_after_list),
            budget_item_after_list: Arc::clone(&uow.budget_item_after_list),
            after_call_insert: Arc::clone(&uow.after_call_insert),
            after_message_lookup: Arc::clone(&uow.after_message_lookup),
            bundle: uow.bundle_seq.fetch_add(1, Ordering::SeqCst) + 1,
            lock_journal: Arc::clone(&uow.lock_journal),
            owner_item_reads: Arc::clone(&uow.owner_item_reads),
            studio_reads: Arc::clone(&uow.studio_reads),
            area_rows_read: Arc::clone(&uow.area_rows_read),
            work: lock(&uow.state).clone(),
            inbox_write_at: None,
            ops: Vec::new(),
            spoiled: false,
            saved: Vec::new(),
        }
    }

    pub(super) fn commit_capability_after_list(&mut self, ws: WorkspaceId) {
        let mut pending = lock(&self.capability_after_list);
        if pending
            .as_ref()
            .is_none_or(|r| r.capability.workspace_id != ws)
        {
            return;
        }
        let row = pending.take().expect("checked above");
        for state in [&mut *lock(&self.shared), &mut self.work] {
            let stored = state
                .capabilities
                .iter_mut()
                .find(|c| c.capability.id == row.capability.id)
                .expect("existing capability");
            *stored = row.clone();
        }
    }

    /// Commits the replacement [`InMemoryUow::replace_budget_item_after_list`] holds for `ws`,
    /// into the shared tables and this bundle's working copy.
    pub(super) fn commit_budget_item_after_list(&mut self, ws: WorkspaceId) {
        let mut pending = lock(&self.budget_item_after_list);
        if pending.as_ref().is_none_or(|i| i.workspace_id != ws) {
            return;
        }
        let item = pending.take().expect("checked above");
        for state in [&mut *lock(&self.shared), &mut self.work] {
            if let Some(stored) = state.budget_items.iter_mut().find(|i| i.id == item.id) {
                *stored = item.clone();
            }
        }
    }

    /// Applies `op` to the working copy now and records it for commit.
    pub(super) fn write(&mut self, op: impl Fn(&mut MemState) + Send + Sync + 'static) {
        op(&mut self.work);
        self.ops.push(Box::new(op));
    }

    /// `TenantRepos::savepoint`: keeps the working copy, the writes so far and the spoiled flag.
    pub(super) fn savepoint(&mut self) {
        self.saved
            .push((self.work.clone(), self.ops.len(), self.spoiled));
    }

    /// `TenantRepos::rollback_to_savepoint`: back to the latest savepoint, which stays.
    pub(super) fn rollback_to_savepoint(&mut self) -> Result<(), AppError> {
        let (work, ops, spoiled) = self
            .saved
            .last()
            .cloned()
            .ok_or_else(|| AppError::internal("no savepoint"))?;
        self.work = work;
        self.ops.truncate(ops);
        self.spoiled = spoiled;
        Ok(())
    }

    /// `TenantRepos::release_savepoint`: the latest savepoint goes; an earlier one stays.
    pub(super) fn release_savepoint(&mut self) -> Result<(), AppError> {
        self.saved
            .pop()
            .map(|_| ())
            .ok_or_else(|| AppError::internal("no savepoint"))
    }

    /// Replays the writes onto the shared tables, or, when a call failed, refuses with `INTERNAL`
    /// and writes nothing.
    pub(super) fn commit(self) -> Result<(), AppError> {
        if self.spoiled {
            return Err(AppError::internal(
                "an earlier call failed, so the transaction was rolled back and nothing was \
                 committed",
            ));
        }
        let mut shared = lock(&self.shared);
        for op in &self.ops {
            op(&mut shared);
        }
        Ok(())
    }

    /// `MembershipRepo::activate` for membership `id` of `ws`.
    pub(super) fn activate(
        &mut self,
        ws: WorkspaceId,
        id: MembershipId,
        user_id: UserId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let m = self
            .work
            .membership_in(ws, id)
            .ok_or_else(|| AppError::not_found("no such membership"))?;
        let open = m.status == MembershipStatus::Invited
            && m.invite_expires_at.is_some_and(|expires| expires > at);
        if !open {
            return Err(AppError::conflict(
                "the membership is not an open invitation",
            ));
        }
        exists(self.work.user(user_id).is_some(), "memberships.user_id")?;
        unique(
            !self.work.has_live_membership(ws, user_id, id),
            "the user is already a member of this workspace",
        )?;
        self.write(move |s| {
            if let Some(m) = s.memberships.iter_mut().find(|m| m.id == id) {
                m.user_id = Some(user_id);
                m.status = MembershipStatus::Active;
                m.invite_token_hash = None;
                m.invite_expires_at = None;
            }
        });
        Ok(())
    }

    pub(super) fn studio_brake_fails(&self) -> bool {
        self.studio_brake_faults
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    pub(super) fn notice_insert_fails(&self) -> bool {
        self.notice_insert_faults
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    pub(super) fn mail_cursor_fails(&self) -> bool {
        self.mail_cursor_faults
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    pub(super) fn inbox_consumption_fails(&self) -> bool {
        self.inbox_consumption_faults
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    /// Whether this task-status effect is scheduled to fail.
    pub(super) fn inbox_task_status_fails(&self) -> bool {
        self.inbox_task_status_faults
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }
    /// Whether this `set_sealed` call is one [`InMemoryUow::fail_set_sealed`] asked to fail.
    pub(super) fn set_sealed_fails(&self) -> bool {
        self.set_sealed_faults
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    pub(super) fn append_ledger(&mut self, entry: LedgerEntry) -> Result<i64, AppError> {
        self.work.check_new_ledger_entry(&entry)?;
        let id = self.ledger_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let row = LedgerRow { id, entry };
        self.write(move |s| s.ledger.push(row.clone()));
        Ok(id)
    }
}

/// A bundle over one [`MemTx`].
pub(super) trait MemBundle: Sized {
    fn tx(&mut self) -> &mut MemTx;

    /// Runs one fallible repo call. An error spoils the transaction, so `commit` refuses it.
    /// Every call that can fail goes through here.
    fn call<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, AppError>) -> Result<T, AppError> {
        let result = f(self);
        if result.is_err() {
            self.tx().spoiled = true;
        }
        result
    }
}

#[async_trait]
impl UnitOfWork for InMemoryUow {
    async fn tenant(&self, ws: WorkspaceId) -> Result<Box<dyn TenantRepos>, AppError> {
        Ok(Box::new(MemTenant {
            tx: MemTx::begin(self),
            ws,
        }))
    }

    async fn platform(&self) -> Result<Box<dyn PlatformRepos>, AppError> {
        Ok(Box::new(MemPlatform {
            tx: MemTx::begin(self),
        }))
    }

    async fn user(&self) -> Result<Box<dyn UserRepos>, AppError> {
        Ok(Box::new(MemUser {
            tx: MemTx::begin(self),
        }))
    }
}

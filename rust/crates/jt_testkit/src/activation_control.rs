//! Transaction decorators for deterministic races and a last-write audit failure.
use async_trait::async_trait;
use jt_app::{
    error::AppError,
    ports::{inbox::*, *},
};
use jt_capability::Capability;
use jt_ledger::{Actor, LedgerEntry};
use jt_tenancy::{AgentConnectionId, Email, UserId, WorkspaceId, WorkspaceStatus};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use time::OffsetDateTime;

#[derive(Default)]
pub struct Hold {
    pub reached: tokio::sync::Notify,
    pub release: tokio::sync::Notify,
    used: AtomicBool,
}
impl Hold {
    async fn pause(&self) {
        if !self.used.swap(true, Ordering::SeqCst) {
            self.reached.notify_one();
            self.release.notified().await;
        }
    }
}
pub struct ControlledUow {
    pub inner: Arc<dyn UnitOfWork>,
    pub tenant_hold: Option<Arc<Hold>>,
    pub platform_hold: Option<Arc<Hold>>,
    pub fail_activation_audit: bool,
}
#[async_trait]
impl UnitOfWork for ControlledUow {
    async fn tenant(&self, ws: WorkspaceId) -> Result<Box<dyn TenantRepos>, AppError> {
        Ok(Box::new(Tenant {
            inner: self.inner.tenant(ws).await?,
            hold: self.tenant_hold.clone(),
            fail: self.fail_activation_audit,
        }))
    }
    async fn platform(&self) -> Result<Box<dyn PlatformRepos>, AppError> {
        Ok(Box::new(Platform {
            inner: self.inner.platform().await?,
            hold: self.platform_hold.clone(),
        }))
    }
    async fn user(&self) -> Result<Box<dyn UserRepos>, AppError> {
        self.inner.user().await
    }
}
struct Tenant {
    inner: Box<dyn TenantRepos>,
    hold: Option<Arc<Hold>>,
    fail: bool,
}
struct Platform {
    inner: Box<dyn PlatformRepos>,
    hold: Option<Arc<Hold>>,
}

#[async_trait]
impl TenantRepos for Tenant {
    fn billing(&mut self) -> &mut dyn billing::BillingRepo {
        self.inner.billing()
    }
    fn activation_codes(&mut self) -> &mut dyn billing::ActivationCodeRepo {
        self.inner.activation_codes()
    }
    fn studio(&mut self) -> &mut dyn jt_app::ports::studio::StudioRepo {
        self.inner.studio()
    }
    fn studio_budget(&mut self) -> &mut dyn jt_app::ports::studio::StudioBudgetRepo {
        self.inner.studio_budget()
    }
    fn studio_control(&mut self) -> &mut dyn jt_app::ports::studio::StudioControlRepo {
        self.inner.studio_control()
    }
    fn studio_projects(&mut self) -> &mut dyn jt_app::ports::production_projects::ProjectRepo {
        self.inner.studio_projects()
    }
    fn ideas(&mut self) -> &mut dyn jt_app::ports::ideas::IdeaRepo {
        self.inner.ideas()
    }
    fn studio_edits(&mut self) -> &mut dyn jt_app::ports::studio_edits::StudioEditRepo {
        self.inner.studio_edits()
    }
    fn studio_runs(&mut self) -> &mut dyn jt_app::ports::studio_runs::StudioRunRepo {
        self.inner.studio_runs()
    }
    fn studio_models(&mut self) -> &mut dyn jt_app::ports::studio_models::StudioModelRepo {
        self.inner.studio_models()
    }
    fn ads(&mut self) -> &mut dyn jt_app::ports::ads::AdsRepo {
        self.inner.ads()
    }
    fn studio_productions(
        &mut self,
    ) -> &mut dyn jt_app::ports::material_productions::ProductionRepo {
        self.inner.studio_productions()
    }
    fn studio_materials(&mut self) -> &mut dyn jt_app::ports::materials::MaterialRepo {
        self.inner.studio_materials()
    }
    fn studio_posts(&mut self) -> &mut dyn jt_app::ports::posts::PostRepo {
        self.inner.studio_posts()
    }
    fn calls(&mut self) -> &mut dyn jt_app::ports::calls::CallRepo {
        self.inner.calls()
    }
    fn device_commands(&mut self) -> &mut dyn jt_app::ports::devices::DeviceCommandRepo {
        self.inner.device_commands()
    }
    fn prospects(&mut self) -> &mut dyn jt_app::ports::prospects::ProspectRepo {
        self.inner.prospects()
    }
    fn research_tasks(&mut self) -> &mut dyn jt_app::ports::prospects::ResearchTaskRepo {
        self.inner.research_tasks()
    }
    fn prospect_blocklist(&mut self) -> &mut dyn jt_app::ports::prospects::BlocklistRepo {
        self.inner.prospect_blocklist()
    }
    fn rep_profiles(&mut self) -> &mut dyn jt_app::ports::distribution::RepProfileRepo {
        self.inner.rep_profiles()
    }
    fn distribution_rules(&mut self) -> &mut dyn jt_app::ports::distribution::RuleRepo {
        self.inner.distribution_rules()
    }
    fn assignments(&mut self) -> &mut dyn jt_app::ports::distribution::AssignmentRepo {
        self.inner.assignments()
    }
    fn outreach_templates(&mut self) -> &mut dyn jt_app::ports::outreach::TemplateRepo {
        self.inner.outreach_templates()
    }
    fn outreach_campaigns(&mut self) -> &mut dyn jt_app::ports::outreach::CampaignRepo {
        self.inner.outreach_campaigns()
    }
    fn outreach_enrollments(&mut self) -> &mut dyn jt_app::ports::outreach::EnrollmentRepo {
        self.inner.outreach_enrollments()
    }
    fn outreach_sends(&mut self) -> &mut dyn jt_app::ports::outreach::OutreachSendRepo {
        self.inner.outreach_sends()
    }
    fn mail_files(&mut self) -> &mut dyn jt_app::ports::mail_files::MailFileRepo {
        self.inner.mail_files()
    }
    fn message_media(&mut self) -> &mut dyn jt_app::ports::message_media::MessageMediaRepo {
        self.inner.message_media()
    }
    fn designs(&mut self) -> &mut dyn jt_app::ports::designs::DesignRepo {
        self.inner.designs()
    }
    fn sales(&mut self) -> &mut dyn jt_app::ports::sales::SalesRepo {
        self.inner.sales()
    }
    fn community(&mut self) -> &mut dyn jt_app::ports::community::CommunityRepo {
        self.inner.community()
    }
    fn showcase(&mut self) -> &mut dyn jt_app::ports::showcase::ShowcaseRepo {
        self.inner.showcase()
    }
    fn own_fields(&mut self) -> &mut dyn jt_app::ports::own_fields::OwnFieldsRepo {
        self.inner.own_fields()
    }
    fn snapshots(&mut self) -> &mut dyn jt_app::ports::snapshots::SnapshotRepo {
        self.inner.snapshots()
    }
    fn board(&mut self) -> &mut dyn jt_app::ports::board::BoardRepo {
        self.inner.board()
    }
    fn results(&mut self) -> &mut dyn jt_app::ports::results::ResultsRepo {
        self.inner.results()
    }
    fn flow(&mut self) -> &mut dyn jt_app::ports::flow::FlowRepo {
        self.inner.flow()
    }
    fn services(&mut self) -> &mut dyn jt_app::ports::services::ServiceRepo {
        self.inner.services()
    }
    fn consents(&mut self) -> &mut dyn ConsentRepo {
        self.inner.consents()
    }
    fn ad_shares(&mut self) -> &mut dyn jt_app::ports::compliance::AdShareRepo {
        self.inner.ad_shares()
    }
    fn suppressions(&mut self) -> &mut dyn SuppressionRepo {
        self.inner.suppressions()
    }
    fn quotes(&mut self) -> &mut dyn QuoteRepo {
        self.inner.quotes()
    }
    fn appointments(&mut self) -> &mut dyn AppointmentRepo {
        self.inner.appointments()
    }
    fn erasure(&mut self) -> &mut dyn ErasureRepo {
        self.inner.erasure()
    }
    fn mail_cursors(&mut self) -> &mut dyn MailCursorRepo {
        self.inner.mail_cursors()
    }
    fn attribution(&mut self) -> &mut dyn AttributionRepo {
        self.inner.attribution()
    }
    fn people(&mut self) -> &mut dyn PersonRepo {
        self.inner.people()
    }
    fn identities(&mut self) -> &mut dyn IdentityRepo {
        self.inner.identities()
    }
    fn conversations(&mut self) -> &mut dyn ConversationRepo {
        self.inner.conversations()
    }
    fn messages(&mut self) -> &mut dyn MessageRepo {
        self.inner.messages()
    }
    fn journeys(&mut self) -> &mut dyn JourneyRepo {
        self.inner.journeys()
    }
    fn tasks(&mut self) -> &mut dyn TaskRepo {
        self.inner.tasks()
    }
    fn notes(&mut self) -> &mut dyn NoteRepo {
        self.inner.notes()
    }
    fn merges(&mut self) -> &mut dyn MergeRepo {
        self.inner.merges()
    }
    fn lost_reasons(&mut self) -> &mut dyn LostReasonRepo {
        self.inner.lost_reasons()
    }
    fn touches(&mut self) -> &mut dyn jt_app::ports::inbox::TouchRepo {
        self.inner.touches()
    }
    fn consumption(&mut self) -> &mut dyn ConsumptionRepo {
        self.inner.consumption()
    }
    fn request_keys(&mut self) -> &mut dyn RequestKeyRepo {
        self.inner.request_keys()
    }
    fn outbox(&mut self) -> &mut dyn OutboxRepo {
        self.inner.outbox()
    }
    fn public_items(&mut self) -> &mut dyn jt_app::ports::inbox::PublicItemRepo {
        self.inner.public_items()
    }
    fn public_subjects(&mut self) -> &mut dyn jt_app::ports::inbox::PublicSubjectRepo {
        self.inner.public_subjects()
    }
    fn public_cursors(&mut self) -> &mut dyn jt_app::ports::inbox::PublicCursorRepo {
        self.inner.public_cursors()
    }
    fn roles(&mut self) -> &mut dyn RoleRepo {
        self.inner.roles()
    }
    fn memberships(&mut self) -> &mut dyn MembershipRepo {
        self.inner.memberships()
    }
    fn api_keys(&mut self) -> &mut dyn ApiKeyRepo {
        self.inner.api_keys()
    }
    fn agent_connections(&mut self) -> &mut dyn AgentConnectionRepo {
        self.inner.agent_connections()
    }
    fn ledger(&mut self) -> &mut dyn LedgerRepo {
        self
    }
    fn workspace(&mut self) -> &mut dyn WorkspaceRepo {
        self
    }
    fn strategy(&mut self) -> &mut dyn StrategyRepo {
        self.inner.strategy()
    }
    fn hypotheses(&mut self) -> &mut dyn HypothesisRepo {
        self.inner.hypotheses()
    }
    fn consultation(&mut self) -> &mut dyn ConsultationRepo {
        self.inner.consultation()
    }
    fn capabilities(&mut self) -> &mut dyn CapabilityRepo {
        self.inner.capabilities()
    }
    fn capability_groups(&mut self) -> &mut dyn CapabilityGroupRepo {
        self.inner.capability_groups()
    }
    fn budget(&mut self) -> &mut dyn BudgetRepo {
        self.inner.budget()
    }
    fn workspace_policy(&mut self) -> &mut dyn WorkspacePolicyRepo {
        self.inner.workspace_policy()
    }
    fn inbound_events(&mut self) -> &mut dyn InboundEventRepo {
        self.inner.inbound_events()
    }
    fn oauth_pending(&mut self) -> &mut dyn OAuthPendingRepo {
        self.inner.oauth_pending()
    }
    fn probe_runs(&mut self) -> &mut dyn ProbeRunRepo {
        self.inner.probe_runs()
    }
    fn outbound_jobs(&mut self) -> &mut dyn OutboundJobRepo {
        self.inner.outbound_jobs()
    }
    fn knowledge(&mut self) -> &mut dyn jt_app::ports::knowledge::KnowledgeRepo {
        self.inner.knowledge()
    }
    fn auto_reply(&mut self) -> &mut dyn jt_app::ports::reply_model::AutoReplyRepo {
        self.inner.auto_reply()
    }
    fn notices(&mut self) -> &mut dyn jt_app::ports::notices::NoticeRepo {
        self.inner.notices()
    }
    fn mcp_oauth(&mut self) -> &mut dyn jt_app::ports::mcp_oauth::McpOAuthRepo {
        self.inner.mcp_oauth()
    }
    async fn commit(self: Box<Self>) -> Result<(), AppError> {
        self.inner.commit().await
    }
}

#[async_trait]
impl WorkspaceRepo for Tenant {
    async fn module_registry(&mut self) -> Result<Option<serde_json::Value>, AppError> {
        self.inner.workspace().module_registry().await
    }
    async fn module_holds(&mut self) -> Result<Vec<jt_app::ports::ModuleHold>, AppError> {
        self.inner.workspace().module_holds().await
    }
    async fn save_module_registry(&mut self, data: serde_json::Value) -> Result<(), AppError> {
        self.inner.workspace().save_module_registry(data).await
    }
    async fn setup(&mut self) -> Result<jt_app::ports::setup::SetupState, AppError> {
        self.inner.workspace().setup().await
    }
    async fn save_setup(
        &mut self,
        state: &jt_app::ports::setup::SetupState,
    ) -> Result<(), AppError> {
        self.inner.workspace().save_setup(state).await
    }
    async fn idle_people(
        &mut self,
        before: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<jt_inbox::PersonId>, AppError> {
        self.inner.workspace().idle_people(before, limit).await
    }

    async fn lock(&mut self) -> Result<WorkspaceRow, AppError> {
        let row = self.inner.workspace().lock().await?;
        if let Some(hold) = &self.hold {
            hold.pause().await;
        }
        Ok(row)
    }
    async fn set_status(
        &mut self,
        ws: WorkspaceId,
        status: WorkspaceStatus,
        reason: &str,
        by: &Actor,
    ) -> Result<(), AppError> {
        self.inner
            .workspace()
            .set_status(ws, status, reason, by)
            .await
    }
    async fn get(&mut self) -> Result<WorkspaceRow, AppError> {
        self.inner.workspace().get().await
    }
    async fn rooms(
        &mut self,
        module: Option<&str>,
        after: Option<WorkspaceId>,
        limit: u32,
    ) -> Result<Vec<WorkspaceRow>, AppError> {
        self.inner.workspace().rooms(module, after, limit).await
    }
    async fn room(&mut self, slug: &str) -> Result<Option<WorkspaceRow>, AppError> {
        self.inner.workspace().room(slug).await
    }
    async fn rooms_opened_since(&mut self, since: OffsetDateTime) -> Result<i64, AppError> {
        self.inner.workspace().rooms_opened_since(since).await
    }
    async fn save_room(&mut self, row: &WorkspaceRow) -> Result<(), AppError> {
        self.inner.workspace().save_room(row).await
    }
}

#[async_trait]
impl LedgerRepo for Tenant {
    async fn append(&mut self, entry: LedgerEntry) -> Result<i64, AppError> {
        if self.fail && entry.action.as_str() == "billing.activated" {
            return Err(AppError::internal("synthetic audit failure"));
        }
        self.inner.ledger().append(entry).await
    }
    async fn list(&mut self, filter: LedgerFilter) -> Result<Vec<LedgerRow>, AppError> {
        self.inner.ledger().list(filter).await
    }
    async fn last_checkin_at(
        &mut self,
        connection_id: AgentConnectionId,
    ) -> Result<Option<OffsetDateTime>, AppError> {
        self.inner.ledger().last_checkin_at(connection_id).await
    }
    async fn tool_calls_since(
        &mut self,
        since: OffsetDateTime,
    ) -> Result<Vec<jt_app::ports::ToolCallCount>, AppError> {
        self.inner.ledger().tool_calls_since(since).await
    }
}

#[async_trait]
impl PlatformRepos for Platform {
    async fn showcase_pending(
        &mut self,
    ) -> Result<
        Vec<(
            jt_app::ports::showcase::Offer,
            jt_app::ports::showcase::OfferVersion,
        )>,
        AppError,
    > {
        self.inner.showcase_pending().await
    }
    async fn showcase_listed(
        &mut self,
    ) -> Result<
        Vec<(
            jt_app::ports::showcase::Offer,
            jt_app::ports::showcase::OfferVersion,
        )>,
        AppError,
    > {
        self.inner.showcase_listed().await
    }
    async fn showcase_use(&mut self) -> Result<jt_app::ports::showcase::Use, AppError> {
        self.inner.showcase_use().await
    }
    async fn showcase_lock_version(
        &mut self,
        offer: uuid::Uuid,
        version: i32,
    ) -> Result<
        Option<(
            jt_app::ports::showcase::Offer,
            jt_app::ports::showcase::OfferVersion,
        )>,
        AppError,
    > {
        self.inner.showcase_lock_version(offer, version).await
    }
    async fn showcase_decide(
        &mut self,
        version: &jt_app::ports::showcase::OfferVersion,
    ) -> Result<(), AppError> {
        self.inner.showcase_decide(version).await
    }
    async fn showcase_inspected(
        &mut self,
        offer: uuid::Uuid,
        version: i32,
        found: &jt_app::ports::showcase::Inspection,
    ) -> Result<(), AppError> {
        self.inner.showcase_inspected(offer, version, found).await
    }
    async fn showcase_version(
        &mut self,
        offer: uuid::Uuid,
        version: i32,
    ) -> Result<Option<jt_app::ports::showcase::OfferVersion>, AppError> {
        self.inner.showcase_version(offer, version).await
    }
    async fn module_holds(&mut self) -> Result<Vec<jt_app::ports::ModuleHold>, AppError> {
        self.inner.module_holds().await
    }
    async fn module_hold(&mut self, hold: &jt_app::ports::ModuleHold) -> Result<(), AppError> {
        self.inner.module_hold(hold).await
    }
    async fn module_unhold(
        &mut self,
        module: &str,
        ws: Option<WorkspaceId>,
    ) -> Result<(), AppError> {
        self.inner.module_unhold(module, ws).await
    }
    async fn showcase_stops(&mut self) -> Result<Vec<jt_app::ports::showcase::Stop>, AppError> {
        self.inner.showcase_stops().await
    }
    async fn showcase_stop(
        &mut self,
        stop: &jt_app::ports::showcase::Stop,
    ) -> Result<(), AppError> {
        self.inner.showcase_stop(stop).await
    }
    async fn showcase_unstop(&mut self, offer: uuid::Uuid, version: i32) -> Result<(), AppError> {
        self.inner.showcase_unstop(offer, version).await
    }
    async fn showcase_seller(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<jt_app::ports::showcase::Seller, AppError> {
        self.inner.showcase_seller(ws).await
    }
    async fn showcase_check_seller(
        &mut self,
        ws: WorkspaceId,
        check: Option<&jt_app::ports::showcase::SellerCheck>,
    ) -> Result<(), AppError> {
        self.inner.showcase_check_seller(ws, check).await
    }
    async fn showcase_payout(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<Option<jt_app::ports::showcase::PayoutAccount>, AppError> {
        self.inner.showcase_payout(ws).await
    }
    async fn showcase_order(
        &mut self,
        id: uuid::Uuid,
    ) -> Result<Option<jt_app::ports::showcase::Order>, AppError> {
        self.inner.showcase_order(id).await
    }
    async fn showcase_save_order(
        &mut self,
        order: &jt_app::ports::showcase::Order,
    ) -> Result<(), AppError> {
        self.inner.showcase_save_order(order).await
    }
    async fn showcase_paid_orders(
        &mut self,
    ) -> Result<Vec<jt_app::ports::showcase::Order>, AppError> {
        self.inner.showcase_paid_orders().await
    }
    async fn showcase_trials_over(
        &mut self,
        now: OffsetDateTime,
    ) -> Result<Vec<jt_app::ports::showcase::Taking>, AppError> {
        self.inner.showcase_trials_over(now).await
    }
    async fn connector_health_counts(
        &mut self,
    ) -> Result<Vec<jt_app::ports::ops::ConnectorHealthCount>, AppError> {
        self.inner.connector_health_counts().await
    }

    async fn workspace_lock(&mut self, ws: WorkspaceId) -> Result<WorkspaceRow, AppError> {
        let row = self.inner.workspace_lock(ws).await?;
        if let Some(hold) = &self.hold {
            hold.pause().await;
        }
        Ok(row)
    }
    async fn payment_get(
        &mut self,
        ws: WorkspaceId,
        id: billing::PaymentId,
    ) -> Result<Option<billing::PaymentNotification>, AppError> {
        self.inner.payment_get(ws, id).await
    }
    async fn payments_list(&mut self) -> Result<Vec<billing::PaymentNotification>, AppError> {
        self.inner.payments_list().await
    }
    async fn payment_entitlements_latest(
        &mut self,
    ) -> Result<Vec<billing::WorkspaceEntitlement>, AppError> {
        self.inner.payment_entitlements_latest().await
    }
    async fn entitlement_get(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<Option<billing::WorkspaceEntitlement>, AppError> {
        self.inner.entitlement_get(ws).await
    }
    async fn entitlement_insert(
        &mut self,
        row: billing::WorkspaceEntitlement,
    ) -> Result<(), AppError> {
        self.inner.entitlement_insert(row).await
    }
    async fn entitlement_revoke(
        &mut self,
        ws: WorkspaceId,
        id: billing::EntitlementId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), AppError> {
        self.inner.entitlement_revoke(ws, id, at, reason).await
    }
    async fn activation_code_insert(
        &mut self,
        ws: WorkspaceId,
        row: billing::ActivationCodeRow,
    ) -> Result<(), AppError> {
        self.inner.activation_code_insert(ws, row).await
    }
    async fn activation_code_digest_exists(
        &mut self,
        ws: WorkspaceId,
        digest: &[u8],
    ) -> Result<bool, AppError> {
        self.inner.activation_code_digest_exists(ws, digest).await
    }
    async fn activation_code_lock_current_by_workspace(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<Option<billing::ActivationCodeRow>, AppError> {
        self.inner
            .activation_code_lock_current_by_workspace(ws)
            .await
    }
    async fn activation_code_record_failed_attempt(
        &mut self,
        ws: WorkspaceId,
        id: billing::ActivationCodeId,
    ) -> Result<(), AppError> {
        self.inner
            .activation_code_record_failed_attempt(ws, id)
            .await
    }
    async fn activation_code_invalidate_current(
        &mut self,
        ws: WorkspaceId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        self.inner.activation_code_invalidate_current(ws, at).await
    }
    async fn activation_code_consume(
        &mut self,
        ws: WorkspaceId,
        id: billing::ActivationCodeId,
        at: OffsetDateTime,
        by: UserId,
    ) -> Result<(), AppError> {
        self.inner.activation_code_consume(ws, id, at, by).await
    }
    fn operators(&mut self) -> &mut dyn OperatorRepo {
        self.inner.operators()
    }
    fn platform_sessions(&mut self) -> &mut dyn PlatformSessionRepo {
        self.inner.platform_sessions()
    }
    async fn workspaces_list(&mut self) -> Result<Vec<WorkspaceRow>, AppError> {
        self.inner.workspaces_list().await
    }
    async fn workspace_get(&mut self, ws: WorkspaceId) -> Result<Option<WorkspaceRow>, AppError> {
        self.inner.workspace_get(ws).await
    }
    async fn workspace_set_status(
        &mut self,
        ws: WorkspaceId,
        status: WorkspaceStatus,
        reason: &str,
        by: &Actor,
    ) -> Result<(), AppError> {
        self.inner
            .workspace_set_status(ws, status, reason, by)
            .await
    }
    async fn workspace_owner_email(&mut self, ws: WorkspaceId) -> Result<Option<Email>, AppError> {
        self.inner.workspace_owner_email(ws).await
    }
    async fn workspace_member_count(&mut self, ws: WorkspaceId) -> Result<i64, AppError> {
        self.inner.workspace_member_count(ws).await
    }
    async fn api_key_find_by_hash(
        &mut self,
        key_hash: &str,
    ) -> Result<Option<ApiKeyRow>, AppError> {
        self.inner.api_key_find_by_hash(key_hash).await
    }
    async fn device_pairing_insert(
        &mut self,
        row: jt_app::ports::devices::DevicePairingRow,
    ) -> Result<(), AppError> {
        self.inner.device_pairing_insert(row).await
    }
    async fn device_pairing_by_key_hash(
        &mut self,
        key_hash: &str,
    ) -> Result<Option<jt_app::ports::devices::DevicePairingRow>, AppError> {
        self.inner.device_pairing_by_key_hash(key_hash).await
    }
    async fn device_pairing_lock_by_code_hash(
        &mut self,
        code_hash: &str,
    ) -> Result<Option<jt_app::ports::devices::DevicePairingRow>, AppError> {
        self.inner.device_pairing_lock_by_code_hash(code_hash).await
    }
    async fn device_pairing_delete(&mut self, id: uuid::Uuid) -> Result<(), AppError> {
        self.inner.device_pairing_delete(id).await
    }
    async fn device_pairings_purge(&mut self, now: OffsetDateTime) -> Result<(), AppError> {
        self.inner.device_pairings_purge(now).await
    }
    async fn device_pairings_count_since(
        &mut self,
        since: OffsetDateTime,
    ) -> Result<u64, AppError> {
        self.inner.device_pairings_count_since(since).await
    }
    async fn upload_link_insert(
        &mut self,
        row: jt_app::ports::files::UploadLinkRow,
    ) -> Result<(), AppError> {
        self.inner.upload_link_insert(row).await
    }
    async fn upload_link_take(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<jt_app::ports::files::UploadLinkRow>, AppError> {
        self.inner.upload_link_take(token_hash).await
    }
    async fn upload_links_purge(&mut self, now: OffsetDateTime) -> Result<u64, AppError> {
        self.inner.upload_links_purge(now).await
    }
    async fn upload_links_live(
        &mut self,
        key: jt_tenancy::ApiKeyId,
        now: OffsetDateTime,
    ) -> Result<u64, AppError> {
        self.inner.upload_links_live(key, now).await
    }
    async fn oauth_request_insert(
        &mut self,
        row: jt_app::ports::mcp_oauth::OAuthRequestRow,
    ) -> Result<(), AppError> {
        self.inner.oauth_request_insert(row).await
    }
    async fn oauth_request_lock(
        &mut self,
        handle_hash: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthRequestRow>, AppError> {
        self.inner.oauth_request_lock(handle_hash).await
    }
    async fn oauth_request_update(
        &mut self,
        row: &jt_app::ports::mcp_oauth::OAuthRequestRow,
    ) -> Result<(), AppError> {
        self.inner.oauth_request_update(row).await
    }
    async fn oauth_requests_purge(
        &mut self,
        before: time::OffsetDateTime,
    ) -> Result<u64, AppError> {
        self.inner.oauth_requests_purge(before).await
    }
    async fn oauth_request_delete(
        &mut self,
        id: jt_app::ports::mcp_oauth::OAuthRequestId,
    ) -> Result<(), AppError> {
        self.inner.oauth_request_delete(id).await
    }
    async fn oauth_client_insert(
        &mut self,
        row: jt_app::ports::mcp_oauth::OAuthClientRow,
    ) -> Result<(), AppError> {
        self.inner.oauth_client_insert(row).await
    }
    async fn oauth_client_find(
        &mut self,
        client_id: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthClientRow>, AppError> {
        self.inner.oauth_client_find(client_id).await
    }
    async fn oauth_client_touch(
        &mut self,
        client_id: &str,
        now: time::OffsetDateTime,
    ) -> Result<(), AppError> {
        self.inner.oauth_client_touch(client_id, now).await
    }
    async fn oauth_clients_purge(
        &mut self,
        unused_before: time::OffsetDateTime,
        idle_before: time::OffsetDateTime,
    ) -> Result<u64, AppError> {
        self.inner
            .oauth_clients_purge(unused_before, idle_before)
            .await
    }
    async fn oauth_code_find_by_hash(
        &mut self,
        code_hash: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthCodeRow>, AppError> {
        self.inner.oauth_code_find_by_hash(code_hash).await
    }
    async fn oauth_token_find_by_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthTokenRow>, AppError> {
        self.inner.oauth_token_find_by_hash(token_hash).await
    }
    async fn membership_find_by_invite_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<MembershipRow>, AppError> {
        self.inner.membership_find_by_invite_hash(token_hash).await
    }
    async fn capability_by_external(
        &mut self,
        kind_keys: &[&str],
        external_id: &str,
    ) -> Result<Option<Capability>, AppError> {
        self.inner
            .capability_by_external(kind_keys, external_id)
            .await
    }
    async fn capabilities_by_business_account(
        &mut self,
        waba_id: &str,
    ) -> Result<Vec<Capability>, AppError> {
        self.inner.capabilities_by_business_account(waba_id).await
    }
    async fn capabilities_holding(
        &mut self,
        kind_keys: &[&str],
        external_id: &str,
    ) -> Result<Vec<Capability>, AppError> {
        self.inner
            .capabilities_holding(kind_keys, external_id)
            .await
    }
    async fn workspaces_with_verified(
        &mut self,
        kind_keys: &[&str],
    ) -> Result<Vec<WorkspaceId>, AppError> {
        self.inner.workspaces_with_verified(kind_keys).await
    }
    async fn workspaces_with_live_agent_calls(&mut self) -> Result<Vec<WorkspaceId>, AppError> {
        self.inner.workspaces_with_live_agent_calls().await
    }
    async fn workspaces_with_due_wakes(
        &mut self,
        now: time::OffsetDateTime,
    ) -> Result<Vec<WorkspaceId>, AppError> {
        self.inner.workspaces_with_due_wakes(now).await
    }
    async fn workspaces_with_auto_reply(&mut self) -> Result<Vec<WorkspaceId>, AppError> {
        self.inner.workspaces_with_auto_reply().await
    }
    async fn workspaces_with_due_notices(
        &mut self,
        now: time::OffsetDateTime,
    ) -> Result<Vec<WorkspaceId>, AppError> {
        self.inner.workspaces_with_due_notices(now).await
    }
    async fn workspaces_with_due_auto_replies(
        &mut self,
        now: time::OffsetDateTime,
    ) -> Result<Vec<WorkspaceId>, AppError> {
        self.inner.workspaces_with_due_auto_replies(now).await
    }
    async fn ledger_append(&mut self, entry: LedgerEntry) -> Result<i64, AppError> {
        self.inner.ledger_append(entry).await
    }
    async fn commit(self: Box<Self>) -> Result<(), AppError> {
        self.inner.commit().await
    }
}

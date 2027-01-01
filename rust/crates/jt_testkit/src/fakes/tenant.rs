//! The tenant bundle and its tenancy repos: roles, memberships, API keys, agent connections, the
//! ledger and the workspace's own row.

use std::collections::BTreeSet;

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::inbox::*;
use jt_app::ports::{
    AgentConnectionRepo, AgentConnectionRow, ApiKeyRepo, ApiKeyRow, ApiKeyStatus, BudgetRepo,
    CHECKIN_ACTION, CapabilityGroupRepo, CapabilityRepo, ConsultationRepo, HypothesisRepo,
    InboundEventRepo, LedgerFilter, LedgerRepo, LedgerRow, MemberOut, MembershipRepo,
    MembershipRow, OAuthPendingRepo, OutboundJobRepo, ProbeRunRepo, RoleRepo, StrategyRepo,
    TenantRepos, WorkspacePolicyRepo, WorkspaceRepo, WorkspaceRow,
};
use jt_ledger::{Actor, LedgerEntry};
use jt_tenancy::{
    AgentConnectionId, ApiKeyId, MembershipId, MembershipStatus, Permission, RoleDef, RoleId,
    SystemRole, UserId, WorkspaceId,
};
use time::OffsetDateTime;

use super::state::{
    MemBundle, MemState, MemTx, StoredRole, actor_kind, dangling, exists, role_in_workspace,
    same_workspace, unique,
};

/// A tenant bundle: every repo sees and writes only `ws`.
pub(super) struct MemTenant {
    pub(super) tx: MemTx,
    pub(super) ws: WorkspaceId,
}

impl MemTenant {
    pub(super) fn inbox_write_at(&self) -> OffsetDateTime {
        self.tx
            .inbox_write_at
            .unwrap_or_else(OffsetDateTime::now_utc)
    }

    pub(super) fn state(&self) -> &MemState {
        &self.tx.work
    }

    /// The workspace whose people, roles, keys and connections are read here (`home_of` of `jt_pg`).
    pub(super) fn home(&self) -> WorkspaceId {
        self.state()
            .workspace(self.ws)
            .map_or(self.ws, |w| w.home())
    }
}

impl MemTenant {
    /// The rooms under this workspace, oldest first.
    fn rooms_here(&self) -> Vec<WorkspaceRow> {
        let mut rooms: Vec<WorkspaceRow> = self
            .state()
            .workspaces
            .iter()
            .filter(|w| w.room.as_ref().is_some_and(|r| r.parent_id == self.ws))
            .cloned()
            .collect();
        rooms.sort_by_key(|w| (w.created_at, w.id));
        rooms
    }
}

impl MemBundle for MemTenant {
    fn tx(&mut self) -> &mut MemTx {
        &mut self.tx
    }
}

#[async_trait]
impl TenantRepos for MemTenant {
    fn billing(&mut self) -> &mut dyn jt_app::ports::billing::BillingRepo {
        self
    }

    fn activation_codes(&mut self) -> &mut dyn jt_app::ports::billing::ActivationCodeRepo {
        self
    }

    fn studio(&mut self) -> &mut dyn jt_app::ports::studio::StudioRepo {
        self
    }

    fn studio_budget(&mut self) -> &mut dyn jt_app::ports::studio::StudioBudgetRepo {
        self
    }

    fn studio_control(&mut self) -> &mut dyn jt_app::ports::studio::StudioControlRepo {
        self
    }

    fn studio_projects(&mut self) -> &mut dyn jt_app::ports::production_projects::ProjectRepo {
        self
    }
    fn ideas(&mut self) -> &mut dyn jt_app::ports::ideas::IdeaRepo {
        self
    }
    fn studio_edits(&mut self) -> &mut dyn jt_app::ports::studio_edits::StudioEditRepo {
        self
    }
    fn studio_runs(&mut self) -> &mut dyn jt_app::ports::studio_runs::StudioRunRepo {
        self
    }
    fn studio_models(&mut self) -> &mut dyn jt_app::ports::studio_models::StudioModelRepo {
        self
    }
    fn ads(&mut self) -> &mut dyn jt_app::ports::ads::AdsRepo {
        self
    }
    fn studio_productions(
        &mut self,
    ) -> &mut dyn jt_app::ports::material_productions::ProductionRepo {
        self
    }
    fn studio_materials(&mut self) -> &mut dyn jt_app::ports::materials::MaterialRepo {
        self
    }

    fn studio_posts(&mut self) -> &mut dyn jt_app::ports::posts::PostRepo {
        self
    }

    fn calls(&mut self) -> &mut dyn jt_app::ports::calls::CallRepo {
        self
    }

    fn device_commands(&mut self) -> &mut dyn jt_app::ports::devices::DeviceCommandRepo {
        self
    }
    fn prospects(&mut self) -> &mut dyn jt_app::ports::prospects::ProspectRepo {
        self
    }

    fn research_tasks(&mut self) -> &mut dyn jt_app::ports::prospects::ResearchTaskRepo {
        self
    }

    fn prospect_blocklist(&mut self) -> &mut dyn jt_app::ports::prospects::BlocklistRepo {
        self
    }

    fn rep_profiles(&mut self) -> &mut dyn jt_app::ports::distribution::RepProfileRepo {
        self
    }

    fn distribution_rules(&mut self) -> &mut dyn jt_app::ports::distribution::RuleRepo {
        self
    }

    fn assignments(&mut self) -> &mut dyn jt_app::ports::distribution::AssignmentRepo {
        self
    }

    fn outreach_templates(&mut self) -> &mut dyn jt_app::ports::outreach::TemplateRepo {
        self
    }

    fn outreach_campaigns(&mut self) -> &mut dyn jt_app::ports::outreach::CampaignRepo {
        self
    }

    fn outreach_enrollments(&mut self) -> &mut dyn jt_app::ports::outreach::EnrollmentRepo {
        self
    }

    fn outreach_sends(&mut self) -> &mut dyn jt_app::ports::outreach::OutreachSendRepo {
        self
    }

    fn mail_files(&mut self) -> &mut dyn jt_app::ports::mail_files::MailFileRepo {
        self
    }
    fn message_media(&mut self) -> &mut dyn jt_app::ports::message_media::MessageMediaRepo {
        self
    }
    fn designs(&mut self) -> &mut dyn jt_app::ports::designs::DesignRepo {
        self
    }
    fn sales(&mut self) -> &mut dyn jt_app::ports::sales::SalesRepo {
        self
    }
    fn community(&mut self) -> &mut dyn jt_app::ports::community::CommunityRepo {
        self
    }
    fn showcase(&mut self) -> &mut dyn jt_app::ports::showcase::ShowcaseRepo {
        self
    }
    fn own_fields(&mut self) -> &mut dyn jt_app::ports::own_fields::OwnFieldsRepo {
        self
    }
    fn snapshots(&mut self) -> &mut dyn jt_app::ports::snapshots::SnapshotRepo {
        self
    }
    fn board(&mut self) -> &mut dyn jt_app::ports::board::BoardRepo {
        self
    }
    fn results(&mut self) -> &mut dyn jt_app::ports::results::ResultsRepo {
        self
    }

    fn flow(&mut self) -> &mut dyn jt_app::ports::flow::FlowRepo {
        self
    }
    fn services(&mut self) -> &mut dyn jt_app::ports::services::ServiceRepo {
        self
    }

    fn consents(&mut self) -> &mut dyn jt_app::ports::inbox::ConsentRepo {
        self
    }
    fn ad_shares(&mut self) -> &mut dyn jt_app::ports::compliance::AdShareRepo {
        self
    }
    fn suppressions(&mut self) -> &mut dyn jt_app::ports::inbox::SuppressionRepo {
        self
    }
    fn quotes(&mut self) -> &mut dyn jt_app::ports::inbox::QuoteRepo {
        self
    }
    fn appointments(&mut self) -> &mut dyn jt_app::ports::inbox::AppointmentRepo {
        self
    }
    fn erasure(&mut self) -> &mut dyn jt_app::ports::inbox::ErasureRepo {
        self
    }
    fn mail_cursors(&mut self) -> &mut dyn jt_app::ports::inbox::MailCursorRepo {
        self
    }
    fn attribution(&mut self) -> &mut dyn jt_app::ports::inbox::AttributionRepo {
        self
    }

    fn people(&mut self) -> &mut dyn PersonRepo {
        self
    }
    fn identities(&mut self) -> &mut dyn IdentityRepo {
        self
    }
    fn conversations(&mut self) -> &mut dyn ConversationRepo {
        self
    }
    fn messages(&mut self) -> &mut dyn MessageRepo {
        self
    }
    fn journeys(&mut self) -> &mut dyn JourneyRepo {
        self
    }
    fn tasks(&mut self) -> &mut dyn TaskRepo {
        self
    }
    fn notes(&mut self) -> &mut dyn NoteRepo {
        self
    }
    fn merges(&mut self) -> &mut dyn MergeRepo {
        self
    }
    fn lost_reasons(&mut self) -> &mut dyn LostReasonRepo {
        self
    }
    fn touches(&mut self) -> &mut dyn jt_app::ports::inbox::TouchRepo {
        self
    }
    fn consumption(&mut self) -> &mut dyn ConsumptionRepo {
        self
    }
    fn request_keys(&mut self) -> &mut dyn RequestKeyRepo {
        self
    }
    fn outbox(&mut self) -> &mut dyn OutboxRepo {
        self
    }
    fn public_items(&mut self) -> &mut dyn PublicItemRepo {
        self
    }
    fn public_subjects(&mut self) -> &mut dyn PublicSubjectRepo {
        self
    }
    fn public_cursors(&mut self) -> &mut dyn PublicCursorRepo {
        self
    }

    fn roles(&mut self) -> &mut dyn RoleRepo {
        self
    }

    fn memberships(&mut self) -> &mut dyn MembershipRepo {
        self
    }

    fn api_keys(&mut self) -> &mut dyn ApiKeyRepo {
        self
    }

    fn agent_connections(&mut self) -> &mut dyn AgentConnectionRepo {
        self
    }

    fn ledger(&mut self) -> &mut dyn LedgerRepo {
        self
    }

    fn workspace(&mut self) -> &mut dyn WorkspaceRepo {
        self
    }

    fn strategy(&mut self) -> &mut dyn StrategyRepo {
        self
    }

    fn hypotheses(&mut self) -> &mut dyn HypothesisRepo {
        self
    }

    fn consultation(&mut self) -> &mut dyn ConsultationRepo {
        self
    }

    fn capabilities(&mut self) -> &mut dyn CapabilityRepo {
        self
    }

    fn capability_groups(&mut self) -> &mut dyn CapabilityGroupRepo {
        self
    }

    fn budget(&mut self) -> &mut dyn BudgetRepo {
        self
    }

    fn workspace_policy(&mut self) -> &mut dyn WorkspacePolicyRepo {
        self
    }

    fn inbound_events(&mut self) -> &mut dyn InboundEventRepo {
        self
    }

    fn oauth_pending(&mut self) -> &mut dyn OAuthPendingRepo {
        self
    }

    fn probe_runs(&mut self) -> &mut dyn ProbeRunRepo {
        self
    }

    fn outbound_jobs(&mut self) -> &mut dyn OutboundJobRepo {
        self
    }

    fn knowledge(&mut self) -> &mut dyn jt_app::ports::knowledge::KnowledgeRepo {
        self
    }

    fn auto_reply(&mut self) -> &mut dyn jt_app::ports::reply_model::AutoReplyRepo {
        self
    }

    fn notices(&mut self) -> &mut dyn jt_app::ports::notices::NoticeRepo {
        self
    }

    fn mcp_oauth(&mut self) -> &mut dyn jt_app::ports::mcp_oauth::McpOAuthRepo {
        self
    }

    async fn savepoint(&mut self) -> Result<(), AppError> {
        self.tx.savepoint();
        Ok(())
    }

    async fn rollback_to_savepoint(&mut self) -> Result<(), AppError> {
        self.tx.rollback_to_savepoint()
    }

    async fn release_savepoint(&mut self) -> Result<(), AppError> {
        self.tx.release_savepoint()
    }

    async fn commit(self: Box<Self>) -> Result<(), AppError> {
        self.tx.commit()
    }
}

#[async_trait]
impl RoleRepo for MemTenant {
    async fn list(&mut self) -> Result<Vec<RoleDef>, AppError> {
        Ok(self
            .state()
            .roles
            .iter()
            .filter(|r| r.workspace_id == self.home())
            .map(|r| r.role.clone())
            .collect())
    }

    async fn find_by_key(&mut self, key: &str) -> Result<Option<RoleDef>, AppError> {
        Ok(self
            .state()
            .roles
            .iter()
            .find(|r| r.workspace_id == self.home() && r.role.key == key)
            .map(|r| r.role.clone()))
    }

    async fn find(&mut self, id: RoleId) -> Result<Option<RoleDef>, AppError> {
        Ok(self.state().role_in(self.home(), id).cloned())
    }

    /// A role marked `is_system` is `INTERNAL`, as in `jt_pg`: system roles are created only with
    /// their workspace.
    async fn insert(&mut self, role: RoleDef) -> Result<(), AppError> {
        self.call(|this| {
            if role.is_system {
                return Err(AppError::internal(
                    "system roles are created only with their workspace",
                ));
            }
            this.state().check_new_role(this.ws, &role)?;
            let stored = StoredRole {
                workspace_id: this.ws,
                role,
            };
            this.tx.write(move |s| s.roles.push(stored.clone()));
            Ok(())
        })
    }

    async fn update_permissions(
        &mut self,
        id: RoleId,
        permissions: BTreeSet<Permission>,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|this| {
            if this.state().role_in(this.ws, id).is_none() {
                return Err(AppError::not_found("no such role"));
            }
            let ws = this.ws;
            this.tx.write(move |s| {
                if let Some(r) = s
                    .roles
                    .iter_mut()
                    .find(|r| r.workspace_id == ws && r.role.id == id)
                {
                    r.role.permissions = permissions.clone();
                }
            });
            Ok(())
        })
    }

    async fn delete_custom(&mut self, id: RoleId) -> Result<(), AppError> {
        self.call(|this| {
            let role = this
                .state()
                .role_in(this.ws, id)
                .ok_or_else(|| AppError::not_found("no such role"))?;
            if role.is_system {
                return Err(AppError::forbidden("a system role cannot be deleted"));
            }
            let ws = this.ws;
            let state = this.state();
            if state
                .memberships
                .iter()
                .any(|m| m.role_id == id && m.status != MembershipStatus::Removed)
            {
                return Err(AppError::conflict("the role is still in use"));
            }
            // `memberships.role_id` references the role without a cascade, so removed
            // memberships move to the system `rep` role first, as in `jt_pg`.
            let rep = state
                .roles
                .iter()
                .find(|r| {
                    r.workspace_id == ws && r.role.is_system && r.role.key == SystemRole::Rep.key()
                })
                .map(|r| r.role.id)
                .ok_or_else(|| AppError::internal("the workspace has no system rep role"))?;
            this.tx.write(move |s| {
                for m in s.memberships.iter_mut().filter(|m| {
                    m.workspace_id == ws && m.role_id == id && m.status == MembershipStatus::Removed
                }) {
                    m.role_id = rep;
                }
                s.roles
                    .retain(|r| !(r.workspace_id == ws && r.role.id == id));
            });
            Ok(())
        })
    }

    async fn count_memberships_using(&mut self, id: RoleId) -> Result<i64, AppError> {
        let n = self
            .state()
            .memberships
            .iter()
            .filter(|m| {
                m.workspace_id == self.ws
                    && m.role_id == id
                    && m.status != MembershipStatus::Removed
            })
            .count();
        Ok(n as i64)
    }
}

#[async_trait]
impl MembershipRepo for MemTenant {
    async fn list(&mut self) -> Result<Vec<MemberOut>, AppError> {
        self.call(|this| {
            let (state, ws) = (this.state(), this.home());
            let mut rows: Vec<&MembershipRow> = state
                .memberships
                .iter()
                .filter(|m| m.workspace_id == ws && m.status != MembershipStatus::Removed)
                .collect();
            rows.sort_by_key(|m| (m.created_at, m.id));
            rows.into_iter()
                .map(|m| {
                    let role = state
                        .role_in(ws, m.role_id)
                        .ok_or_else(|| dangling("memberships.role_id"))?;
                    let user = m.user_id.and_then(|u| state.user(u));
                    let email = match (user, &m.invited_email) {
                        (Some(u), _) => u.email.clone(),
                        (None, Some(invited)) => invited.clone(),
                        (None, None) => {
                            return Err(AppError::internal(
                                "a membership has neither user nor email",
                            ));
                        }
                    };
                    Ok(MemberOut {
                        membership_id: m.id,
                        user_id: m.user_id,
                        email,
                        display_name: user.map(|u| u.display_name.clone()),
                        role_key: role.key.clone(),
                        role_name: role.name.clone(),
                        status: m.status,
                        created_at: m.created_at,
                        two_step: state
                            .two_steps
                            .iter()
                            .any(|t| Some(t.user_id) == m.user_id && t.confirmed_at.is_some()),
                    })
                })
                .collect()
        })
    }

    async fn find(&mut self, id: MembershipId) -> Result<Option<MembershipRow>, AppError> {
        Ok(self.state().membership_in(self.home(), id).cloned())
    }

    async fn find_by_user(&mut self, user_id: UserId) -> Result<Option<MembershipRow>, AppError> {
        Ok(self
            .state()
            .memberships
            .iter()
            .find(|m| {
                m.workspace_id == self.home()
                    && m.user_id == Some(user_id)
                    && m.status != MembershipStatus::Removed
            })
            .cloned())
    }

    async fn lock_by_user(&mut self, user_id: UserId) -> Result<Option<MembershipRow>, AppError> {
        self.tx.lock_studio().await;
        self.find_by_user(user_id).await
    }

    async fn insert_invite(&mut self, row: MembershipRow) -> Result<(), AppError> {
        self.call(|this| {
            same_workspace(this.ws, row.workspace_id)?;
            this.state().check_new_membership(&row)?;
            this.tx.write(move |s| s.memberships.push(row.clone()));
            Ok(())
        })
    }

    async fn activate(
        &mut self,
        id: MembershipId,
        user_id: UserId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let ws = self.ws;
        self.call(|this| this.tx.activate(ws, id, user_id, at))
    }

    async fn set_role(&mut self, id: MembershipId, role_id: RoleId) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|this| {
            role_in_workspace(this.state(), this.ws, role_id)?;
            if this.state().membership_in(this.ws, id).is_none() {
                return Err(AppError::not_found("no such membership"));
            }
            this.tx.write(move |s| {
                if let Some(m) = s.memberships.iter_mut().find(|m| m.id == id) {
                    m.role_id = role_id;
                }
            });
            Ok(())
        })
    }

    async fn remove(&mut self, id: MembershipId) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|this| {
            if this.state().membership_in(this.ws, id).is_none() {
                return Err(AppError::not_found("no such membership"));
            }
            this.tx.write(move |s| {
                if let Some(m) = s.memberships.iter_mut().find(|m| m.id == id) {
                    m.status = MembershipStatus::Removed;
                }
            });
            Ok(())
        })
    }

    async fn count_active_owners(&mut self) -> Result<i64, AppError> {
        self.tx.lock_studio().await;
        Ok(self.state().active_owners(self.home()).len() as i64)
    }
}

#[async_trait]
impl ApiKeyRepo for MemTenant {
    async fn insert(&mut self, row: ApiKeyRow) -> Result<(), AppError> {
        self.call(|this| {
            same_workspace(this.ws, row.workspace_id)?;
            let state = this.state();
            exists(
                state.workspace(row.workspace_id).is_some(),
                "api_keys.workspace_id",
            )?;
            exists(state.user(row.issued_by).is_some(), "api_keys.issued_by")?;
            unique(
                !state
                    .api_keys
                    .iter()
                    .any(|k| k.id == row.id || k.key_hash == row.key_hash),
                "API key is already taken",
            )?;
            this.tx.write(move |s| s.api_keys.push(row.clone()));
            Ok(())
        })
    }

    async fn list(&mut self) -> Result<Vec<ApiKeyRow>, AppError> {
        let mut keys: Vec<ApiKeyRow> = self
            .state()
            .api_keys
            .iter()
            .filter(|k| k.workspace_id == self.home())
            .cloned()
            .collect();
        keys.sort_by_key(|k| (k.created_at, k.id));
        Ok(keys)
    }

    async fn find(&mut self, id: ApiKeyId) -> Result<Option<ApiKeyRow>, AppError> {
        Ok(self
            .state()
            .api_keys
            .iter()
            .find(|k| k.workspace_id == self.home() && k.id == id)
            .cloned())
    }

    async fn set_scopes(
        &mut self,
        id: ApiKeyId,
        scopes: &BTreeSet<Permission>,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        self.call(|this| {
            let ws = this.ws;
            if !this
                .state()
                .api_keys
                .iter()
                .any(|k| k.workspace_id == ws && k.id == id && k.status == ApiKeyStatus::Active)
            {
                return Err(AppError::not_found("no such API key"));
            }
            let scopes = scopes.clone();
            this.tx.write(move |s| {
                if let Some(k) = s.api_keys.iter_mut().find(|k| k.id == id) {
                    k.scopes = scopes.clone();
                    k.scopes_at = Some(at);
                }
            });
            Ok(())
        })
    }

    async fn revoke(&mut self, id: ApiKeyId, at: OffsetDateTime) -> Result<(), AppError> {
        self.call(|this| {
            let ws = this.ws;
            if !this
                .state()
                .api_keys
                .iter()
                .any(|k| k.workspace_id == ws && k.id == id)
            {
                return Err(AppError::not_found("no such API key"));
            }
            this.tx.write(move |s| {
                if let Some(k) = s.api_keys.iter_mut().find(|k| k.id == id) {
                    k.status = ApiKeyStatus::Revoked;
                    k.revoked_at = Some(at);
                }
            });
            Ok(())
        })
    }

    async fn revoke_all_for_user(
        &mut self,
        user_id: UserId,
        at: OffsetDateTime,
    ) -> Result<Vec<ApiKeyId>, AppError> {
        let ws = self.ws;
        let revocable = move |k: &ApiKeyRow| {
            k.workspace_id == ws && k.issued_by == user_id && k.status == ApiKeyStatus::Active
        };
        let mut ids: Vec<ApiKeyId> = self
            .state()
            .api_keys
            .iter()
            .filter(|k| revocable(k))
            .map(|k| k.id)
            .collect();
        ids.sort();
        self.tx.write(move |s| {
            for k in s.api_keys.iter_mut().filter(|k| revocable(k)) {
                k.status = ApiKeyStatus::Revoked;
                k.revoked_at = Some(at);
            }
        });
        Ok(ids)
    }

    async fn touch_last_used(&mut self, id: ApiKeyId, at: OffsetDateTime) -> Result<(), AppError> {
        let ws = self.ws;
        self.tx.write(move |s| {
            if let Some(k) = s
                .api_keys
                .iter_mut()
                .find(|k| k.workspace_id == ws && k.id == id)
            {
                k.last_used_at = Some(at);
            }
        });
        Ok(())
    }
}

#[async_trait]
impl AgentConnectionRepo for MemTenant {
    async fn upsert_on_initialize(
        &mut self,
        row: AgentConnectionRow,
    ) -> Result<(AgentConnectionId, bool), AppError> {
        self.call(|this| {
            same_workspace(this.ws, row.workspace_id)?;
            let ws = this.ws;
            let existing = this
                .state()
                .agent_connections
                .iter()
                .find(|c| {
                    c.workspace_id == ws
                        && c.api_key_id == row.api_key_id
                        && c.client_name == row.client_name
                        && c.client_version == row.client_version
                })
                .map(|c| c.id);
            if let Some(id) = existing {
                let (last_seen_at, protocol_version) = (row.last_seen_at, row.protocol_version);
                this.tx.write(move |s| {
                    if let Some(c) = s.agent_connections.iter_mut().find(|c| c.id == id) {
                        c.last_seen_at = last_seen_at;
                        c.protocol_version = protocol_version.clone();
                    }
                });
                return Ok((id, false));
            }
            let state = this.state();
            exists(
                state
                    .api_keys
                    .iter()
                    .any(|k| k.workspace_id == ws && k.id == row.api_key_id),
                "agent_connections.api_key_id",
            )?;
            unique(
                !state.agent_connections.iter().any(|c| c.id == row.id),
                "agent connection id is already taken",
            )?;
            let id = row.id;
            this.tx
                .write(move |s| s.agent_connections.push(row.clone()));
            Ok((id, true))
        })
    }

    async fn touch_tool_call(
        &mut self,
        id: AgentConnectionId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let ws = self.ws;
        self.tx.write(move |s| {
            if let Some(c) = s
                .agent_connections
                .iter_mut()
                .find(|c| c.workspace_id == ws && c.id == id)
            {
                c.tool_calls += 1;
                c.last_seen_at = at;
            }
        });
        Ok(())
    }

    async fn list(&mut self) -> Result<Vec<AgentConnectionRow>, AppError> {
        let mut rows: Vec<AgentConnectionRow> = self
            .state()
            .agent_connections
            .iter()
            .filter(|c| c.workspace_id == self.home())
            .cloned()
            .collect();
        rows.sort_by_key(|c| (c.first_seen_at, c.id));
        Ok(rows)
    }

    async fn find(
        &mut self,
        id: AgentConnectionId,
    ) -> Result<Option<AgentConnectionRow>, AppError> {
        Ok(self
            .state()
            .agent_connections
            .iter()
            .find(|c| c.workspace_id == self.home() && c.id == id)
            .cloned())
    }

    async fn wakes(&mut self) -> Result<Vec<jt_app::ports::wake::AgentWakeRow>, AppError> {
        let mut rows: Vec<_> = self
            .state()
            .agent_wakes
            .iter()
            .filter(|w| w.workspace_id == self.home())
            .map(|w| w.row.clone())
            .collect();
        rows.sort_by_key(|r| r.api_key_id);
        Ok(rows)
    }

    async fn wake_lock(
        &mut self,
        key: ApiKeyId,
    ) -> Result<Option<jt_app::ports::wake::AgentWakeRow>, AppError> {
        Ok(self
            .state()
            .agent_wakes
            .iter()
            .find(|w| w.workspace_id == self.home() && w.row.api_key_id == key)
            .map(|w| w.row.clone()))
    }

    async fn wake_save(&mut self, row: jt_app::ports::wake::AgentWakeRow) -> Result<(), AppError> {
        self.call(|this| {
            let ws = this.home();
            exists(
                this.state()
                    .api_keys
                    .iter()
                    .any(|k| k.workspace_id == ws && k.id == row.api_key_id),
                "agent_wakes.api_key_id",
            )?;
            this.tx.write(move |s| {
                match s
                    .agent_wakes
                    .iter_mut()
                    .find(|w| w.workspace_id == ws && w.row.api_key_id == row.api_key_id)
                {
                    Some(stored) => stored.row = row.clone(),
                    None => s.agent_wakes.push(super::state::StoredWake {
                        workspace_id: ws,
                        row: row.clone(),
                        sealed: None,
                    }),
                }
            });
            Ok(())
        })
    }

    async fn wake_set_sealed(
        &mut self,
        key: ApiKeyId,
        sealed: Option<Vec<u8>>,
    ) -> Result<(), AppError> {
        self.call(|this| {
            let ws = this.ws;
            if !this
                .state()
                .agent_wakes
                .iter()
                .any(|w| w.workspace_id == ws && w.row.api_key_id == key)
            {
                return Err(AppError::not_found("no such wake row"));
            }
            this.tx.write(move |s| {
                if let Some(stored) = s
                    .agent_wakes
                    .iter_mut()
                    .find(|w| w.workspace_id == ws && w.row.api_key_id == key)
                {
                    stored.sealed = sealed.clone();
                }
            });
            Ok(())
        })
    }

    async fn wake_sealed(&mut self, key: ApiKeyId) -> Result<Option<Vec<u8>>, AppError> {
        Ok(self
            .state()
            .agent_wakes
            .iter()
            .find(|w| w.workspace_id == self.ws && w.row.api_key_id == key)
            .and_then(|w| w.sealed.clone()))
    }
}

#[async_trait]
impl LedgerRepo for MemTenant {
    async fn append(&mut self, entry: LedgerEntry) -> Result<i64, AppError> {
        self.call(|this| {
            same_workspace(this.ws, entry.workspace_id)?;
            this.tx.append_ledger(entry)
        })
    }

    async fn list(&mut self, filter: LedgerFilter) -> Result<Vec<LedgerRow>, AppError> {
        let mut rows: Vec<LedgerRow> = self
            .state()
            .ledger
            .iter()
            .filter(|r| r.entry.workspace_id == self.ws)
            .filter(|r| filter.before_id.is_none_or(|before| r.id < before))
            .filter(|r| {
                filter
                    .action_prefix
                    .as_deref()
                    .is_none_or(|p| r.entry.action.as_str().starts_with(p))
            })
            .filter(|r| {
                filter
                    .actor_kind
                    .as_deref()
                    .is_none_or(|k| actor_kind(&r.entry.actor) == k)
            })
            .filter(|r| {
                filter.agent_connection_id.is_none_or(|id| {
                    matches!(r.entry.actor, Actor::Agent { connection_id, .. } if connection_id == id)
                })
            })
            .cloned()
            .collect();
        for row in &mut rows {
            if self.state().inbox.erasure_logs.iter().any(|e| {
                e.workspace_id == self.ws
                    && row.entry.payload["person_id"] == serde_json::json!(e.person_id)
            }) {
                jt_app::usecases::inbox::erasure::mask_personal(&mut row.entry.payload);
            }
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.id));
        rows.truncate(filter.limit as usize);
        Ok(rows)
    }

    async fn last_checkin_at(
        &mut self,
        connection_id: AgentConnectionId,
    ) -> Result<Option<OffsetDateTime>, AppError> {
        Ok(self
            .state()
            .ledger
            .iter()
            .filter(|r| r.entry.workspace_id == self.ws)
            .filter(|r| r.entry.action.as_str() == CHECKIN_ACTION)
            .filter(|r| {
                matches!(r.entry.actor, Actor::Agent { connection_id: c, .. } if c == connection_id)
            })
            .max_by_key(|r| r.id)
            .map(|r| r.entry.at))
    }

    async fn tool_calls_since(
        &mut self,
        since: OffsetDateTime,
    ) -> Result<Vec<jt_app::ports::ToolCallCount>, AppError> {
        let mut by: std::collections::BTreeMap<
            (AgentConnectionId, String, Option<String>),
            (u64, OffsetDateTime),
        > = Default::default();
        for r in self.state().ledger.iter().filter(|r| {
            r.entry.workspace_id == self.ws
                && r.entry.at >= since
                && r.entry.action.as_str() == jt_app::ports::TOOL_CALL_ACTION
        }) {
            if let (Actor::Agent { connection_id, .. }, Some(tool)) =
                (&r.entry.actor, r.entry.payload["tool"].as_str())
            {
                let (calls, last) = by
                    .entry((
                        *connection_id,
                        tool.to_owned(),
                        r.entry.payload["module"].as_str().map(str::to_owned),
                    ))
                    .or_insert((0, r.entry.at));
                *calls += 1;
                *last = r.entry.at.max(*last);
            }
        }
        Ok(by
            .into_iter()
            .map(
                |((connection_id, tool, module), (calls, last_at))| jt_app::ports::ToolCallCount {
                    connection_id,
                    tool,
                    module,
                    calls,
                    last_at,
                },
            )
            .collect())
    }
}

#[async_trait]
impl WorkspaceRepo for MemTenant {
    async fn module_registry(&mut self) -> Result<Option<serde_json::Value>, AppError> {
        self.call(|t| {
            Ok(t.state()
                .module_registries
                .iter()
                .find(|(ws, _)| *ws == t.ws)
                .map(|(_, v)| v.clone()))
        })
    }
    async fn module_holds(&mut self) -> Result<Vec<jt_app::ports::ModuleHold>, AppError> {
        self.call(|t| {
            let ws = t.ws;
            let mut holds = t.state().module_holds.clone();
            holds.retain(|h| h.for_workspace_id.is_none_or(|of| of == ws));
            Ok(holds)
        })
    }
    async fn save_module_registry(&mut self, data: serde_json::Value) -> Result<(), AppError> {
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |state| {
                if let Some((_, v)) = state.module_registries.iter_mut().find(|(id, _)| *id == ws) {
                    *v = data.clone();
                } else {
                    state.module_registries.push((ws, data.clone()));
                }
            });
            Ok(())
        })
    }
    async fn setup(&mut self) -> Result<jt_app::ports::setup::SetupState, AppError> {
        self.call(|t| {
            Ok(t.state()
                .setups
                .iter()
                .find(|(ws, _)| *ws == t.ws)
                .map(|(_, v)| v.clone())
                .unwrap_or_default())
        })
    }
    async fn save_setup(
        &mut self,
        setup: &jt_app::ports::setup::SetupState,
    ) -> Result<(), AppError> {
        self.call(|t| {
            let (ws, setup) = (t.ws, setup.clone());
            t.tx.write(move |state| {
                state.setups.retain(|(id, _)| *id != ws);
                state.setups.push((ws, setup.clone()));
            });
            Ok(())
        })
    }
    async fn idle_people(
        &mut self,
        before: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<jt_inbox::PersonId>, AppError> {
        self.call(|t| {
            let inbox = &t.state().inbox;
            let mut out: Vec<_> = inbox
                .people
                .iter()
                .filter(|p| {
                    let dealt = t.state().sales.orders.iter().any(|o| {
                        (o.closed_at.is_none() || o.updated_at >= before)
                            && inbox
                                .journeys
                                .iter()
                                .any(|j| j.id == o.journey_id && j.person_id == p.id)
                    });
                    let called = t
                        .state()
                        .calls
                        .sessions
                        .iter()
                        .any(|s| s.person_id == Some(p.id) && s.started_at >= before);
                    let moved = inbox
                        .journeys
                        .iter()
                        .any(|j| j.person_id == p.id && j.updated_at >= before);
                    p.workspace_id == t.ws
                        && p.merged_into.is_none()
                        && p.erased_at.is_none()
                        && !(dealt || called || moved)
                })
                .map(|p| {
                    let last = inbox
                        .conversations
                        .iter()
                        .filter(|c| c.person_id == p.id)
                        .flat_map(|c| [c.last_inbound_at, c.last_outbound_at, Some(c.created_at)])
                        .flatten()
                        .max()
                        .unwrap_or(p.created_at);
                    (last, p.id)
                })
                .filter(|(last, _)| *last < before)
                .collect();
            out.sort();
            out.truncate(limit as usize);
            Ok(out.into_iter().map(|(_, id)| id).collect())
        })
    }
    async fn lock(&mut self) -> Result<WorkspaceRow, AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.billing_workspace(t.ws))
    }
    async fn set_status(
        &mut self,
        ws: WorkspaceId,
        status: jt_tenancy::WorkspaceStatus,
        reason: &str,
        by: &Actor,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| {
            same_workspace(t.ws, ws)?;
            t.tx.billing_status(ws, status, reason, by)
        })
    }

    async fn get(&mut self) -> Result<WorkspaceRow, AppError> {
        self.call(|this| {
            this.state()
                .workspace(this.ws)
                .cloned()
                .ok_or_else(|| AppError::not_found("no such workspace"))
        })
    }

    async fn rooms(
        &mut self,
        module: Option<&str>,
        after: Option<WorkspaceId>,
        limit: u32,
    ) -> Result<Vec<WorkspaceRow>, AppError> {
        self.call(|this| {
            let mut rooms = this.rooms_here();
            rooms.retain(|w| {
                module.is_none_or(|m| w.room.as_ref().is_some_and(|r| r.module_id == m))
            });
            if let Some(after) = after {
                let at = rooms.iter().position(|w| w.id == after);
                rooms.drain(..at.map_or(rooms.len(), |i| i + 1));
            }
            rooms.truncate(limit as usize);
            Ok(rooms)
        })
    }

    async fn room(&mut self, slug: &str) -> Result<Option<WorkspaceRow>, AppError> {
        self.call(|this| Ok(this.rooms_here().into_iter().find(|w| w.slug == slug)))
    }

    async fn rooms_opened_since(&mut self, since: OffsetDateTime) -> Result<i64, AppError> {
        self.call(|this| {
            let opened = this
                .rooms_here()
                .iter()
                .filter(|w| w.created_at >= since)
                .count();
            Ok(opened as i64)
        })
    }

    async fn save_room(&mut self, row: &WorkspaceRow) -> Result<(), AppError> {
        self.call(|this| {
            same_workspace(this.ws, row.id)?;
            let room = row
                .room
                .as_ref()
                .ok_or_else(|| AppError::internal("a room stands under a workspace"))?;
            let taken = this.state().workspaces.iter().any(|w| {
                let beside = w.room.as_ref().is_some_and(|r| {
                    r.parent_id == room.parent_id
                        && r.module_id == room.module_id
                        && r.closed_at.is_none()
                });
                w.id != row.id
                    && (w.slug == row.slug
                        || (beside
                            && room.closed_at.is_none()
                            && w.name.to_lowercase() == row.name.to_lowercase()))
            });
            unique(!taken, "save a room: the value is already taken")?;
            let row = row.clone();
            this.tx.write(move |s| {
                s.workspaces.retain(|w| w.id != row.id);
                s.workspaces.push(row.clone());
            });
            Ok(())
        })
    }
}

//! The platform-wide bundle: operators, their sessions, every workspace and lookups by secret
//! hash.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::billing::*;
use jt_app::ports::{
    ApiKeyRow, MembershipRow, OperatorRepo, OperatorRow, PlatformRepos, PlatformSessionRepo,
    PlatformSessionRow, WorkspaceRow,
};
use jt_capability::{Capability, StoredStatus};
use jt_ledger::LedgerEntry;
use jt_tenancy::{Email, MembershipStatus, WorkspaceId, WorkspaceStatus};
use jt_tenancy::{OperatorId, UserId};
use time::OffsetDateTime;

use super::state::{MemBundle, MemState, MemTx, StoredCapability, exists, unique};

/// A platform-wide bundle.
pub(super) struct MemPlatform {
    pub(super) tx: MemTx,
}

impl MemPlatform {
    fn state(&self) -> &MemState {
        &self.tx.work
    }
}

impl MemBundle for MemPlatform {
    fn tx(&mut self) -> &mut MemTx {
        &mut self.tx
    }
}

#[async_trait]
impl OperatorRepo for MemPlatform {
    async fn lock_all(&mut self) -> Result<Vec<OperatorRow>, AppError> {
        self.tx.lock_studio().await;
        Ok(self.state().operators.clone())
    }
    async fn set_password(&mut self, id: OperatorId, password_hash: &str) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        if !self.state().operators.iter().any(|o| o.id == id) {
            return Err(AppError::not_found("operator"));
        }
        let hash = password_hash.to_owned();
        self.tx.write(move |s| {
            if let Some(o) = s.operators.iter_mut().find(|o| o.id == id) {
                o.password_hash = hash.clone();
            }
        });
        Ok(())
    }
    async fn count(&mut self) -> Result<i64, AppError> {
        Ok(self.state().operators.len() as i64)
    }

    async fn insert(&mut self, row: OperatorRow) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|this| {
            unique(
                !this
                    .state()
                    .operators
                    .iter()
                    .any(|o| o.id == row.id || o.email == row.email),
                "operator email is already registered",
            )?;
            this.tx.write(move |s| s.operators.push(row.clone()));
            Ok(())
        })
    }

    async fn find_by_email(&mut self, email: &Email) -> Result<Option<OperatorRow>, AppError> {
        self.tx.lock_studio().await;
        Ok(self
            .state()
            .operators
            .iter()
            .find(|o| o.email == *email)
            .cloned())
    }
}

#[async_trait]
impl PlatformSessionRepo for MemPlatform {
    async fn revoke_all(&mut self, operator: OperatorId) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.tx
            .write(move |s| s.platform_sessions.retain(|x| x.operator_id != operator));
        Ok(())
    }
    async fn insert(&mut self, row: PlatformSessionRow) -> Result<(), AppError> {
        self.call(|this| {
            let state = this.state();
            exists(
                state.operators.iter().any(|o| o.id == row.operator_id),
                "platform_sessions.operator_id",
            )?;
            unique(
                !state
                    .platform_sessions
                    .iter()
                    .any(|x| x.id == row.id || x.token_hash == row.token_hash),
                "platform session token is already taken",
            )?;
            this.tx
                .write(move |s| s.platform_sessions.push(row.clone()));
            Ok(())
        })
    }

    async fn find_by_token_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<PlatformSessionRow>, AppError> {
        Ok(self
            .state()
            .platform_sessions
            .iter()
            .find(|x| x.token_hash == token_hash)
            .cloned())
    }
}

#[async_trait]
impl PlatformRepos for MemPlatform {
    async fn showcase_pending(
        &mut self,
    ) -> Result<
        Vec<(
            jt_app::ports::showcase::Offer,
            jt_app::ports::showcase::OfferVersion,
        )>,
        AppError,
    > {
        Ok(self.state().showcase.pending())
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
        Ok(self.state().showcase.on_show())
    }
    async fn showcase_use(&mut self) -> Result<jt_app::ports::showcase::Use, AppError> {
        let state = self.state();
        let active: Vec<WorkspaceId> = state
            .workspaces
            .iter()
            .filter(|w| w.status == WorkspaceStatus::Active)
            .map(|w| w.id)
            .collect();
        let registries = active
            .iter()
            .map(|ws| {
                let of = |(id, _): &&(WorkspaceId, serde_json::Value)| id == ws;
                let registry = state.module_registries.iter().find(of);
                (*ws, registry.map(|(_, v)| v.clone()))
            })
            .collect();
        Ok(state.showcase.in_use(&active, registries))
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
        Ok(self
            .state()
            .showcase
            .answerable()
            .into_iter()
            .find(|(o, v)| o.id == offer && v.version == version))
    }
    async fn showcase_decide(
        &mut self,
        version: &jt_app::ports::showcase::OfferVersion,
    ) -> Result<(), AppError> {
        let version = version.clone();
        self.call(|t| {
            t.tx.write(move |s| s.showcase.decide(&version));
            Ok(())
        })
    }
    async fn showcase_inspected(
        &mut self,
        offer: uuid::Uuid,
        version: i32,
        found: &jt_app::ports::showcase::Inspection,
    ) -> Result<(), AppError> {
        let found = found.clone();
        self.call(|t| {
            t.tx.write(move |s| s.showcase.inspected(offer, version, &found));
            Ok(())
        })
    }
    async fn showcase_version(
        &mut self,
        offer: uuid::Uuid,
        version: i32,
    ) -> Result<Option<jt_app::ports::showcase::OfferVersion>, AppError> {
        Ok(self.state().showcase.version(offer, version))
    }
    async fn showcase_stops(&mut self) -> Result<Vec<jt_app::ports::showcase::Stop>, AppError> {
        Ok(self.state().showcase.stops.clone())
    }
    async fn showcase_stop(
        &mut self,
        stop: &jt_app::ports::showcase::Stop,
    ) -> Result<(), AppError> {
        self.showcase_unstop(stop.offer_id, stop.version).await?;
        let stop = stop.clone();
        self.call(|t| {
            t.tx.write(move |s| s.showcase.stops.push(stop.clone()));
            Ok(())
        })
    }
    async fn showcase_unstop(&mut self, offer: uuid::Uuid, version: i32) -> Result<(), AppError> {
        self.call(|t| {
            t.tx.write(move |s| {
                let stops = &mut s.showcase.stops;
                stops.retain(|x| (x.offer_id, x.version) != (offer, version));
            });
            Ok(())
        })
    }
    async fn module_holds(&mut self) -> Result<Vec<jt_app::ports::ModuleHold>, AppError> {
        Ok(self.state().module_holds.clone())
    }
    async fn module_hold(&mut self, hold: &jt_app::ports::ModuleHold) -> Result<(), AppError> {
        self.module_unhold(&hold.module_id, hold.for_workspace_id)
            .await?;
        let hold = hold.clone();
        self.call(|t| {
            t.tx.write(move |s| s.module_holds.push(hold.clone()));
            Ok(())
        })
    }
    async fn module_unhold(
        &mut self,
        module: &str,
        ws: Option<WorkspaceId>,
    ) -> Result<(), AppError> {
        let module = module.to_owned();
        self.call(|t| {
            t.tx.write(move |s| {
                s.module_holds
                    .retain(|h| (&h.module_id, h.for_workspace_id) != (&module, ws));
            });
            Ok(())
        })
    }
    async fn showcase_seller(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<jt_app::ports::showcase::Seller, AppError> {
        let state = self.state();
        let owner = |id| {
            let user = state.user(id)?;
            Some(jt_app::ports::showcase::SellerOwner {
                user_id: id,
                email: user.email.as_str().to_owned(),
            })
        };
        let owners = state.active_owners(ws);
        let check = state.showcase.checks.iter().find(|(of, _)| *of == ws);
        Ok(jt_app::ports::showcase::Seller {
            owners: owners.iter().filter_map(|m| owner(m.user_id?)).collect(),
            check: check.map(|(_, c)| c.clone()),
        })
    }
    async fn showcase_check_seller(
        &mut self,
        ws: WorkspaceId,
        check: Option<&jt_app::ports::showcase::SellerCheck>,
    ) -> Result<(), AppError> {
        let check = check.cloned();
        self.call(|t| {
            t.tx.write(move |s| {
                s.showcase.checks.retain(|(of, _)| *of != ws);
                s.showcase.checks.extend(check.clone().map(|c| (ws, c)));
            });
            Ok(())
        })
    }
    async fn showcase_payout(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<Option<jt_app::ports::showcase::PayoutAccount>, AppError> {
        Ok(self.state().showcase.payout(ws))
    }
    async fn showcase_order(
        &mut self,
        id: uuid::Uuid,
    ) -> Result<Option<jt_app::ports::showcase::Order>, AppError> {
        let orders = &self.state().showcase.orders;
        Ok(orders.iter().find(|b| b.id == id).cloned())
    }
    async fn showcase_save_order(
        &mut self,
        order: &jt_app::ports::showcase::Order,
    ) -> Result<(), AppError> {
        if self.showcase_order(order.id).await?.is_none() {
            return Err(AppError::not_found("no such order"));
        }
        let order = order.clone();
        self.call(|t| {
            t.tx.write(move |s| {
                for b in s.showcase.orders.iter_mut().filter(|b| b.id == order.id) {
                    *b = order.clone();
                }
            });
            Ok(())
        })
    }
    async fn showcase_paid_orders(
        &mut self,
    ) -> Result<Vec<jt_app::ports::showcase::Order>, AppError> {
        Ok(self.state().showcase.paid_orders())
    }
    async fn showcase_trials_over(
        &mut self,
        now: OffsetDateTime,
    ) -> Result<Vec<jt_app::ports::showcase::Taking>, AppError> {
        Ok(self.state().showcase.trials_over(now))
    }
    async fn connector_health_counts(
        &mut self,
    ) -> Result<Vec<jt_app::ports::ops::ConnectorHealthCount>, AppError> {
        let mut out = std::collections::BTreeMap::new();
        for stored in &self.state().capabilities {
            let c = &stored.capability;
            if stored.sealed.is_none() || c.status == StoredStatus::Retired {
                continue;
            }
            let row = out.entry((c.workspace_id, c.kind_key.clone())).or_insert(
                jt_app::ports::ops::ConnectorHealthCount {
                    workspace_id: c.workspace_id,
                    kind_key: c.kind_key.clone(),
                    reconnect_required: 0,
                    expires_before: None,
                },
            );
            row.reconnect_required +=
                u64::from(c.connector_public["reconnect_required"].as_bool() == Some(true));
            if let Some(at) = c.connector_public["access"]["expires_at"]
                .as_str()
                .and_then(|v| {
                    OffsetDateTime::parse(v, &time::format_description::well_known::Rfc3339).ok()
                })
            {
                row.expires_before = Some(row.expires_before.map_or(at, |old| old.min(at)));
            }
        }
        Ok(out.into_values().collect())
    }

    async fn workspace_lock(&mut self, ws: WorkspaceId) -> Result<WorkspaceRow, AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.billing_workspace(ws))
    }
    async fn payment_get(
        &mut self,
        ws: WorkspaceId,
        id: PaymentId,
    ) -> Result<Option<PaymentNotification>, AppError> {
        Ok(self.tx.billing_payment(ws, id))
    }
    async fn payments_list(&mut self) -> Result<Vec<PaymentNotification>, AppError> {
        let mut rows = self.tx.work.payments.clone();
        rows.sort_by_key(|p| (p.reported_at, p.id));
        Ok(rows)
    }
    async fn payment_entitlements_latest(&mut self) -> Result<Vec<WorkspaceEntitlement>, AppError> {
        let mut latest: std::collections::BTreeMap<_, WorkspaceEntitlement> =
            std::collections::BTreeMap::new();
        for row in &self.tx.work.entitlements {
            let Some(payment) = row.payment_id else {
                continue;
            };
            let key = (row.workspace_id, payment);
            if latest
                .get(&key)
                .is_none_or(|old| (row.confirmed_at, row.id) > (old.confirmed_at, old.id))
            {
                latest.insert(key, row.clone());
            }
        }
        Ok(latest.into_values().collect())
    }
    async fn entitlement_get(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<Option<WorkspaceEntitlement>, AppError> {
        Ok(self.tx.billing_grant(ws))
    }
    async fn entitlement_insert(&mut self, row: WorkspaceEntitlement) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.entitlement_insert(row))
    }
    async fn entitlement_revoke(
        &mut self,
        ws: WorkspaceId,
        id: EntitlementId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.entitlement_revoke(ws, id, at, reason))
    }
    async fn activation_code_insert(
        &mut self,
        ws: WorkspaceId,
        row: ActivationCodeRow,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.code_insert(ws, row))
    }
    async fn activation_code_digest_exists(
        &mut self,
        ws: WorkspaceId,
        digest: &[u8],
    ) -> Result<bool, AppError> {
        self.tx.lock_studio().await;
        Ok(self
            .state()
            .activation_codes
            .iter()
            .any(|c| c.workspace_id == ws && c.digest == digest))
    }
    async fn activation_code_lock_current_by_workspace(
        &mut self,
        ws: WorkspaceId,
    ) -> Result<Option<ActivationCodeRow>, AppError> {
        self.tx.lock_studio().await;
        self.call(|t| {
            t.tx.billing_workspace(ws)?;
            Ok(t.tx.billing_code(ws))
        })
    }
    async fn activation_code_record_failed_attempt(
        &mut self,
        ws: WorkspaceId,
        id: ActivationCodeId,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.code_fail(ws, id))
    }
    async fn activation_code_invalidate_current(
        &mut self,
        ws: WorkspaceId,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.code_invalidate(ws, at))
    }
    async fn activation_code_consume(
        &mut self,
        ws: WorkspaceId,
        id: ActivationCodeId,
        at: OffsetDateTime,
        by: UserId,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.code_consume(ws, id, at, by))
    }

    fn operators(&mut self) -> &mut dyn OperatorRepo {
        self
    }

    fn platform_sessions(&mut self) -> &mut dyn PlatformSessionRepo {
        self
    }

    async fn workspaces_list(&mut self) -> Result<Vec<WorkspaceRow>, AppError> {
        let mut rows = self.state().workspaces.clone();
        rows.sort_by_key(|w| (w.created_at, w.id));
        Ok(rows)
    }

    async fn workspace_get(&mut self, ws: WorkspaceId) -> Result<Option<WorkspaceRow>, AppError> {
        Ok(self.state().workspace(ws).cloned())
    }

    async fn workspace_set_status(
        &mut self,
        ws: WorkspaceId,
        status: WorkspaceStatus,
        reason: &str,
        by: &jt_ledger::Actor,
    ) -> Result<(), AppError> {
        self.tx.lock_studio().await;
        self.call(|t| t.tx.billing_status(ws, status, reason, by))
    }
    async fn workspace_owner_email(&mut self, ws: WorkspaceId) -> Result<Option<Email>, AppError> {
        let state = self.state();
        Ok(state
            .active_owners(state.workspace(ws).map_or(ws, |w| w.home()))
            .first()
            .and_then(|m| m.user_id)
            .and_then(|u| state.user(u))
            .map(|u| u.email.clone()))
    }

    async fn workspace_member_count(&mut self, ws: WorkspaceId) -> Result<i64, AppError> {
        let n = self
            .state()
            .memberships
            .iter()
            .filter(|m| m.workspace_id == ws && m.status == MembershipStatus::Active)
            .count();
        Ok(n as i64)
    }

    async fn api_key_find_by_hash(
        &mut self,
        key_hash: &str,
    ) -> Result<Option<ApiKeyRow>, AppError> {
        Ok(self
            .state()
            .api_keys
            .iter()
            .find(|k| k.key_hash == key_hash)
            .cloned())
    }

    async fn device_pairing_insert(
        &mut self,
        row: jt_app::ports::devices::DevicePairingRow,
    ) -> Result<(), AppError> {
        self.call(|this| {
            unique(
                !this.state().device_pairings.iter().any(|p| {
                    p.id == row.id || p.code_hash == row.code_hash || p.key_hash == row.key_hash
                }),
                "device pairing is already taken",
            )?;
            this.tx.write(move |s| s.device_pairings.push(row.clone()));
            Ok(())
        })
    }

    async fn device_pairing_by_key_hash(
        &mut self,
        key_hash: &str,
    ) -> Result<Option<jt_app::ports::devices::DevicePairingRow>, AppError> {
        Ok(self
            .state()
            .device_pairings
            .iter()
            .find(|p| p.key_hash == key_hash)
            .cloned())
    }

    async fn device_pairing_lock_by_code_hash(
        &mut self,
        code_hash: &str,
    ) -> Result<Option<jt_app::ports::devices::DevicePairingRow>, AppError> {
        self.tx.lock_studio().await;
        Ok(self
            .state()
            .device_pairings
            .iter()
            .find(|p| p.code_hash == code_hash)
            .cloned())
    }

    async fn device_pairing_delete(&mut self, id: uuid::Uuid) -> Result<(), AppError> {
        self.tx
            .write(move |s| s.device_pairings.retain(|p| p.id != id));
        Ok(())
    }

    async fn device_pairings_purge(&mut self, now: OffsetDateTime) -> Result<(), AppError> {
        self.tx
            .write(move |s| s.device_pairings.retain(|p| p.expires_at > now));
        Ok(())
    }

    async fn device_pairings_count_since(
        &mut self,
        since: OffsetDateTime,
    ) -> Result<u64, AppError> {
        Ok(self
            .state()
            .device_pairings
            .iter()
            .filter(|p| p.created_at >= since)
            .count() as u64)
    }

    async fn upload_link_insert(
        &mut self,
        row: jt_app::ports::files::UploadLinkRow,
    ) -> Result<(), AppError> {
        self.call(|this| {
            unique(
                !this
                    .state()
                    .upload_links
                    .iter()
                    .any(|l| l.id == row.id || l.token_hash == row.token_hash),
                "upload link is already taken",
            )?;
            this.tx.write(move |s| s.upload_links.push(row.clone()));
            Ok(())
        })
    }

    async fn upload_link_take(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<jt_app::ports::files::UploadLinkRow>, AppError> {
        self.tx.lock_studio().await;
        let found = self
            .state()
            .upload_links
            .iter()
            .find(|l| l.token_hash == token_hash)
            .cloned();
        if let Some(link) = &found {
            let id = link.id;
            self.tx
                .write(move |s| s.upload_links.retain(|l| l.id != id));
        }
        Ok(found)
    }

    async fn upload_links_purge(&mut self, now: OffsetDateTime) -> Result<u64, AppError> {
        let gone = self
            .state()
            .upload_links
            .iter()
            .filter(|l| l.expires_at <= now)
            .count() as u64;
        self.tx
            .write(move |s| s.upload_links.retain(|l| l.expires_at > now));
        Ok(gone)
    }

    async fn upload_links_live(
        &mut self,
        key: jt_tenancy::ApiKeyId,
        now: OffsetDateTime,
    ) -> Result<u64, AppError> {
        Ok(self
            .state()
            .upload_links
            .iter()
            .filter(|l| l.api_key_id == key && l.expires_at > now)
            .count() as u64)
    }

    async fn oauth_request_insert(
        &mut self,
        row: jt_app::ports::mcp_oauth::OAuthRequestRow,
    ) -> Result<(), AppError> {
        self.call(|this| {
            if let Some(user) = row.user_id {
                exists(
                    this.state().user(user).is_some(),
                    "mcp_oauth_requests.user_id",
                )?;
            }
            unique(
                !super::mcp_oauth::request_taken(this.state(), &row),
                "OAuth request is already taken",
            )?;
            this.tx
                .write(move |s| s.mcp_oauth.requests.push(row.clone()));
            Ok(())
        })
    }

    async fn oauth_request_lock(
        &mut self,
        handle_hash: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthRequestRow>, AppError> {
        Ok(super::mcp_oauth::request_by_hash(self.state(), handle_hash))
    }

    async fn oauth_request_update(
        &mut self,
        row: &jt_app::ports::mcp_oauth::OAuthRequestRow,
    ) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|this| {
            if !this
                .state()
                .mcp_oauth
                .requests
                .iter()
                .any(|r| r.id == row.id)
            {
                return Err(AppError::not_found("no such authorization request"));
            }
            if let Some(user) = row.user_id {
                exists(
                    this.state().user(user).is_some(),
                    "mcp_oauth_requests.user_id",
                )?;
            }
            this.tx.write(move |s| {
                if let Some(r) = s.mcp_oauth.requests.iter_mut().find(|r| r.id == row.id) {
                    r.user_id = row.user_id;
                    r.consent_hash.clone_from(&row.consent_hash);
                }
            });
            Ok(())
        })
    }

    async fn oauth_requests_purge(&mut self, before: OffsetDateTime) -> Result<u64, AppError> {
        let gone = self
            .state()
            .mcp_oauth
            .requests
            .iter()
            .filter(|r| r.expires_at < before)
            .count();
        self.tx
            .write(move |s| s.mcp_oauth.requests.retain(|r| r.expires_at >= before));
        Ok(gone as u64)
    }

    async fn oauth_request_delete(
        &mut self,
        id: jt_app::ports::mcp_oauth::OAuthRequestId,
    ) -> Result<(), AppError> {
        self.call(|this| {
            if !this.state().mcp_oauth.requests.iter().any(|r| r.id == id) {
                return Err(AppError::not_found("no such authorization request"));
            }
            this.tx
                .write(move |s| s.mcp_oauth.requests.retain(|r| r.id != id));
            Ok(())
        })
    }

    async fn oauth_client_insert(
        &mut self,
        row: jt_app::ports::mcp_oauth::OAuthClientRow,
    ) -> Result<(), AppError> {
        self.call(|this| {
            unique(
                !this
                    .state()
                    .mcp_oauth
                    .clients
                    .iter()
                    .any(|c| c.client_id == row.client_id),
                "OAuth client is already registered",
            )?;
            this.tx
                .write(move |s| s.mcp_oauth.clients.push(row.clone()));
            Ok(())
        })
    }

    async fn oauth_client_find(
        &mut self,
        client_id: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthClientRow>, AppError> {
        Ok(self
            .state()
            .mcp_oauth
            .clients
            .iter()
            .find(|c| c.client_id == client_id)
            .cloned())
    }

    async fn oauth_client_touch(
        &mut self,
        client_id: &str,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let client_id = client_id.to_owned();
        self.tx.write(move |s| {
            if let Some(c) = s
                .mcp_oauth
                .clients
                .iter_mut()
                .find(|c| c.client_id == client_id)
            {
                c.last_used_at = Some(now);
            }
        });
        Ok(())
    }

    async fn oauth_clients_purge(
        &mut self,
        unused_before: OffsetDateTime,
        idle_before: OffsetDateTime,
    ) -> Result<u64, AppError> {
        let stale = move |c: &jt_app::ports::mcp_oauth::OAuthClientRow| match c.last_used_at {
            None => c.created_at < unused_before,
            Some(at) => at < idle_before,
        };
        let gone = self
            .state()
            .mcp_oauth
            .clients
            .iter()
            .filter(|c| stale(c))
            .count();
        self.tx
            .write(move |s| s.mcp_oauth.clients.retain(|c| !stale(c)));
        Ok(gone as u64)
    }

    async fn oauth_code_find_by_hash(
        &mut self,
        code_hash: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthCodeRow>, AppError> {
        Ok(super::mcp_oauth::code_by_hash(self.state(), code_hash))
    }

    async fn oauth_token_find_by_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<jt_app::ports::mcp_oauth::OAuthTokenRow>, AppError> {
        Ok(super::mcp_oauth::token_by_hash(self.state(), token_hash))
    }

    async fn membership_find_by_invite_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<MembershipRow>, AppError> {
        Ok(self
            .state()
            .memberships
            .iter()
            .find(|m| m.invite_token_hash.as_deref() == Some(token_hash))
            .cloned())
    }

    async fn capability_by_external(
        &mut self,
        kind_keys: &[&str],
        external_id: &str,
    ) -> Result<Option<Capability>, AppError> {
        let state = self.state();
        Ok(state
            .capabilities
            .iter()
            .filter(|s| {
                let c = &s.capability;
                matches!(c.status, StoredStatus::Verified | StoredStatus::Unreachable)
                    && s.sealed.is_some()
                    && c.last_verified_at.is_some()
                    && kind_keys.contains(&c.kind_key.as_str())
                    && c.external_id.as_deref() == Some(external_id)
            })
            .max_by_key(|s| {
                let c = &s.capability;
                (c.status == StoredStatus::Verified, c.created_at, c.id)
            })
            .map(|s| state.capability_view(s)))
    }

    async fn capabilities_by_business_account(
        &mut self,
        waba_id: &str,
    ) -> Result<Vec<Capability>, AppError> {
        let state = self.state();
        // A workspace's chosen holder: a verified one first, then the newest.
        let rank = |s: &StoredCapability| {
            let c = &s.capability;
            (c.status == StoredStatus::Verified, c.created_at, c.id)
        };
        let mut chosen: BTreeMap<WorkspaceId, &StoredCapability> = BTreeMap::new();
        for s in state.capabilities.iter().filter(|s| {
            let c = &s.capability;
            matches!(c.status, StoredStatus::Verified | StoredStatus::Unreachable)
                && s.sealed.is_some()
                && c.last_verified_at.is_some()
                && c.kind_key == "whatsapp_cloud"
                && c.connector_public["asset"]["waba_id"].as_str() == Some(waba_id)
        }) {
            let ws = s.capability.workspace_id;
            if chosen.get(&ws).is_none_or(|best| rank(s) > rank(best)) {
                chosen.insert(ws, s);
            }
        }
        Ok(chosen
            .into_values()
            .map(|s| state.capability_view(s))
            .collect())
    }

    async fn capabilities_holding(
        &mut self,
        kind_keys: &[&str],
        external_id: &str,
    ) -> Result<Vec<Capability>, AppError> {
        let state = self.state();
        let mut held: Vec<Capability> = state
            .capabilities
            .iter()
            .filter(|s| {
                let c = &s.capability;
                c.status != StoredStatus::Retired
                    && s.sealed.is_some()
                    && kind_keys.contains(&c.kind_key.as_str())
                    && c.external_id.as_deref() == Some(external_id)
            })
            .map(|s| state.capability_view(s))
            .collect();
        held.sort_by_key(|c| (c.workspace_id, c.id));
        Ok(held)
    }

    async fn workspaces_with_verified(
        &mut self,
        kind_keys: &[&str],
    ) -> Result<Vec<WorkspaceId>, AppError> {
        let ids: BTreeSet<WorkspaceId> = self
            .state()
            .capabilities
            .iter()
            .filter(|s| {
                let c = &s.capability;
                c.status == StoredStatus::Verified
                    && s.sealed.is_some()
                    && kind_keys.contains(&c.kind_key.as_str())
            })
            .map(|s| s.capability.workspace_id)
            .collect();
        Ok(ids.into_iter().collect())
    }

    async fn workspaces_with_due_wakes(
        &mut self,
        now: OffsetDateTime,
    ) -> Result<Vec<WorkspaceId>, AppError> {
        let ids: BTreeSet<WorkspaceId> = self
            .state()
            .agent_wakes
            .iter()
            .filter(|w| w.row.due_at().is_some_and(|at| at <= now))
            .map(|w| w.workspace_id)
            .collect();
        Ok(ids.into_iter().collect())
    }

    async fn workspaces_with_due_auto_replies(
        &mut self,
        now: OffsetDateTime,
    ) -> Result<Vec<WorkspaceId>, AppError> {
        let ids: BTreeSet<WorkspaceId> = self
            .state()
            .auto_reply
            .queue
            .iter()
            .filter(|(_, r)| r.takeable(now))
            .map(|(w, _)| *w)
            .collect();
        Ok(ids.into_iter().collect())
    }

    async fn workspaces_with_auto_reply(&mut self) -> Result<Vec<WorkspaceId>, AppError> {
        let ids: BTreeSet<WorkspaceId> = self
            .state()
            .knowledge
            .settings
            .iter()
            .filter(|s| {
                s.auto_reply
                    .as_ref()
                    .is_some_and(|a| !a.capability_ids.is_empty())
            })
            .map(|s| s.workspace_id)
            .collect();
        Ok(ids.into_iter().collect())
    }

    async fn workspaces_with_due_notices(
        &mut self,
        now: OffsetDateTime,
    ) -> Result<Vec<WorkspaceId>, AppError> {
        use jt_app::ports::notices::NoticeState;
        let ids: BTreeSet<WorkspaceId> = self
            .state()
            .notices
            .iter()
            .filter(|(_, n)| {
                (n.state == NoticeState::Queued && n.next_at.is_none_or(|at| at <= now))
                    || n.state == NoticeState::Sending
            })
            .map(|(w, _)| *w)
            .collect();
        Ok(ids.into_iter().collect())
    }

    async fn workspaces_with_live_agent_calls(&mut self) -> Result<Vec<WorkspaceId>, AppError> {
        let ids: BTreeSet<WorkspaceId> = self
            .state()
            .calls
            .sessions
            .iter()
            .filter(|s| s.mode == jt_calls::CallMode::Agent && s.state.is_live())
            .map(|s| s.workspace_id)
            .collect();
        Ok(ids.into_iter().collect())
    }

    async fn ledger_append(&mut self, entry: LedgerEntry) -> Result<i64, AppError> {
        self.call(|this| this.tx.append_ledger(entry))
    }

    async fn commit(self: Box<Self>) -> Result<(), AppError> {
        self.tx.commit()
    }
}

//! The strategy gate, answered from `strategy_versions`, and the module capability gate,
//! answered from `capabilities`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::gate::{ModuleState, StrategyGate};
use jt_app::usecases::modules::{catalog, installed_in, stops_when_removed};
use jt_capability::{StoredStatus, missing_requirements};
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use sqlx::PgPool;
use sqlx::types::Json;

use crate::repos::map_sqlx;
use crate::tx::TenantTx;

/// Opens the strategy gate for a workspace while it has a committed approved strategy version.
/// Each question runs in its own short tenant transaction, so it sees only committed approvals.
#[derive(Clone, Debug)]
pub struct PgStrategyGate {
    pool: PgPool,
}

impl PgStrategyGate {
    /// A gate over `pool`, which must connect as a role row-level security binds.
    pub fn new(pool: PgPool) -> PgStrategyGate {
        PgStrategyGate { pool }
    }

    /// What a workspace holds of its modules, in one read.
    async fn stored(&self, ws: WorkspaceId) -> Result<Stored, AppError> {
        let mut tx = TenantTx::begin(&self.pool, ws)
            .await
            .map_err(|e| map_sqlx(e, "begin tenant transaction"))?;
        let (registry, capabilities): (Option<Value>, Json<Vec<(String, String)>>) =
            sqlx::query_as(
                "select (select data from workspace_modules where workspace_id = $1), \
                 (select coalesce(jsonb_agg(jsonb_build_array(kind_key, status)), '[]') \
                  from capabilities where workspace_id = $1)",
            )
            .bind(ws.as_uuid())
            .fetch_one(tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read the modules and their capabilities"))?;
        tx.rollback()
            .await
            .map_err(|e| map_sqlx(e, "end tenant transaction"))?;
        Ok(Stored {
            registry,
            capabilities: capabilities.0,
        })
    }
}

/// The module registry (`None`: the workspace has no row) and each capability's kind and status.
struct Stored {
    registry: Option<Value>,
    capabilities: Vec<(String, String)>,
}

impl Stored {
    fn missing(&self, module: &str) -> Vec<String> {
        let Some(blueprint) = catalog().into_iter().find(|b| b.id == module) else {
            return Vec::new();
        };
        let states: Vec<(&str, StoredStatus)> = self
            .capabilities
            .iter()
            .filter_map(|(kind, status)| StoredStatus::parse(status).map(|s| (kind.as_str(), s)))
            .collect();
        missing_requirements(blueprint.requirements.iter().map(String::as_str), &states)
    }

    fn installed(&self, module: &str) -> Result<bool, AppError> {
        installed_in(self.registry.as_ref(), module)
    }
}

#[async_trait]
impl StrategyGate for PgStrategyGate {
    async fn has_approved_strategy(&self, ws: WorkspaceId) -> Result<bool, AppError> {
        let mut tx = TenantTx::begin(&self.pool, ws)
            .await
            .map_err(|e| map_sqlx(e, "begin tenant transaction"))?;
        let approved: bool = sqlx::query_scalar(
            "select exists(select 1 from strategy_versions \
             where workspace_id = $1 and status = 'approved')",
        )
        .bind(ws.as_uuid())
        .fetch_one(tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "check for an approved strategy"))?;
        tx.rollback()
            .await
            .map_err(|e| map_sqlx(e, "end tenant transaction"))?;
        Ok(approved)
    }

    async fn missing_capabilities(
        &self,
        ws: WorkspaceId,
        module: &str,
    ) -> Result<Vec<String>, AppError> {
        Ok(self.stored(ws).await?.missing(module))
    }

    async fn module_installed(&self, ws: WorkspaceId, module: &str) -> Result<bool, AppError> {
        self.stored(ws).await?.installed(module)
    }

    async fn module_states(
        &self,
        ws: WorkspaceId,
        modules: &[&str],
    ) -> Result<Vec<ModuleState>, AppError> {
        let stored = self.stored(ws).await?;
        modules
            .iter()
            .map(|module| {
                Ok(ModuleState {
                    installed: !stops_when_removed(module) || stored.installed(module)?,
                    missing: stored.missing(module),
                })
            })
            .collect()
    }
}

//! The in-memory sales module, with the constraints migration `0078_sales` enforces: an order's
//! request key is unique in its workspace and its journey is one of the workspace's. Locks are
//! not modelled: races are tested on PostgreSQL.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::sales::{ApprovalRow, MAX_ORDER_PAGE, OrderRow, SalesRepo, StageRow};
use jt_inbox::JourneyId;
use jt_tenancy::WorkspaceId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::state::{MemBundle, MemState};
use super::tenant::MemTenant;

/// The sales module's rows.
#[derive(Clone, Debug, Default)]
pub struct MemSales {
    pub stages: Vec<(WorkspaceId, Vec<StageRow>)>,
    /// The workspaces that ask their customers.
    pub asking: Vec<WorkspaceId>,
    pub orders: Vec<OrderRow>,
    pub approvals: Vec<ApprovalRow>,
}

impl MemTenant {
    fn sales_orders(&self) -> impl Iterator<Item = &OrderRow> {
        let ws = self.ws;
        self.state()
            .sales
            .orders
            .iter()
            .filter(move |o| o.workspace_id == ws)
    }
}

#[async_trait]
impl SalesRepo for MemTenant {
    async fn stages(&mut self) -> Result<Option<Vec<StageRow>>, AppError> {
        let ws = self.ws;
        Ok(self
            .state()
            .sales
            .stages
            .iter()
            .find(|(w, _)| *w == ws)
            .map(|(_, s)| s.clone()))
    }
    async fn save_stages(
        &mut self,
        stages: &[StageRow],
        _at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let stages = stages.to_vec();
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                s.sales.stages.retain(|(w, _)| *w != ws);
                s.sales.stages.push((ws, stages.clone()));
            });
            Ok(())
        })
    }
    async fn asks_customers(&mut self) -> Result<bool, AppError> {
        Ok(self.state().sales.asking.contains(&self.ws))
    }
    async fn set_asks_customers(&mut self, on: bool, _: OffsetDateTime) -> Result<(), AppError> {
        self.call(|t| {
            let ws = t.ws;
            if !t.state().sales.stages.iter().any(|(w, _)| *w == ws) {
                return Err(AppError::not_found("no stages after the sale yet"));
            }
            t.tx.write(move |s: &mut MemState| {
                s.sales.asking.retain(|w| *w != ws);
                if on {
                    s.sales.asking.push(ws);
                }
            });
            Ok(())
        })
    }
    async fn insert_order(&mut self, row: &OrderRow) -> Result<bool, AppError> {
        let row = row.clone();
        self.call(|t| {
            super::state::same_workspace(t.ws, row.workspace_id)?;
            super::inbox::journey(t.state(), t.ws, row.journey_id)?;
            if t.sales_orders().any(|o| o.request_key == row.request_key) {
                return Ok(false);
            }
            t.tx.write(move |s: &mut MemState| s.sales.orders.push(row.clone()));
            Ok(true)
        })
    }
    async fn order(&mut self, id: Uuid) -> Result<Option<OrderRow>, AppError> {
        Ok(self.sales_orders().find(|o| o.id == id).cloned())
    }
    async fn lock_order(&mut self, id: Uuid) -> Result<Option<OrderRow>, AppError> {
        self.order(id).await
    }
    async fn order_by_request(&mut self, key: &str) -> Result<Option<OrderRow>, AppError> {
        Ok(self.sales_orders().find(|o| o.request_key == key).cloned())
    }
    async fn save_order(&mut self, row: &OrderRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !t.sales_orders().any(|o| o.id == row.id) {
                return Err(AppError::not_found("no such order"));
            }
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                for o in s.sales.orders.iter_mut() {
                    if o.workspace_id == ws && o.id == row.id {
                        *o = OrderRow {
                            request_key: o.request_key.clone(),
                            journey_id: o.journey_id,
                            created_at: o.created_at,
                            ..row.clone()
                        };
                    }
                }
            });
            Ok(())
        })
    }
    async fn orders_after(
        &mut self,
        open: bool,
        limit: u32,
        after: Option<(OffsetDateTime, Uuid)>,
    ) -> Result<Vec<OrderRow>, AppError> {
        let mut rows: Vec<OrderRow> = self
            .sales_orders()
            .filter(|o| !open || o.closed_at.is_none())
            .cloned()
            .collect();
        rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
        rows.retain(|r| {
            after.is_none_or(|(at, id)| r.updated_at < at || (r.updated_at == at && r.id > id))
        });
        rows.truncate(limit as usize);
        Ok(rows)
    }
    async fn quietest_orders(&mut self, limit: u32) -> Result<Vec<OrderRow>, AppError> {
        let mut rows: Vec<OrderRow> = self
            .sales_orders()
            .filter(|o| o.closed_at.is_none())
            .cloned()
            .collect();
        rows.sort_by_key(|o| (o.updated_at, o.id));
        rows.truncate(limit.min(MAX_ORDER_PAGE) as usize);
        Ok(rows)
    }
    async fn orders_for_journey(&mut self, journey: JourneyId) -> Result<Vec<OrderRow>, AppError> {
        let mut rows: Vec<OrderRow> = self
            .sales_orders()
            .filter(|o| o.journey_id == journey)
            .cloned()
            .collect();
        rows.sort_by_key(|o| (o.created_at, o.id));
        Ok(rows)
    }
    async fn insert_approval(&mut self, row: &ApprovalRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            super::state::same_workspace(t.ws, row.workspace_id)?;
            super::state::unique(
                !t.state().sales.approvals.iter().any(|a| a.id == row.id),
                "approval: the value is already taken",
            )?;
            t.tx.write(move |s: &mut MemState| s.sales.approvals.push(row.clone()));
            Ok(())
        })
    }
    async fn approval(&mut self, id: Uuid) -> Result<Option<ApprovalRow>, AppError> {
        let ws = self.ws;
        Ok(self
            .state()
            .sales
            .approvals
            .iter()
            .find(|a| a.workspace_id == ws && a.id == id)
            .cloned())
    }
    async fn save_approval(&mut self, row: &ApprovalRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            if !t
                .state()
                .sales
                .approvals
                .iter()
                .any(|a| a.workspace_id == ws && a.id == row.id)
            {
                return Err(AppError::not_found("no such approval"));
            }
            t.tx.write(move |s: &mut MemState| {
                for a in s.sales.approvals.iter_mut() {
                    if a.workspace_id == ws && a.id == row.id {
                        *a = row.clone();
                    }
                }
            });
            Ok(())
        })
    }
    async fn approvals_for(
        &mut self,
        subject_kind: &str,
        subject_id: &str,
    ) -> Result<Vec<ApprovalRow>, AppError> {
        let ws = self.ws;
        let mut rows: Vec<ApprovalRow> = self
            .state()
            .sales
            .approvals
            .iter()
            .filter(|a| {
                a.workspace_id == ws && a.subject_kind == subject_kind && a.subject_id == subject_id
            })
            .cloned()
            .collect();
        rows.sort_by_key(|a| (a.asked_at, a.id));
        Ok(rows)
    }
}

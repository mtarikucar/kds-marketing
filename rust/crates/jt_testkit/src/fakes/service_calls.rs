//! The in-memory calls of the workspace's services, with the constraints migration
//! `0101_service_calls` enforces: a call's id and its asker's request key are unique in its
//! workspace, and a row keeps the rules of `jt_app::ports::services`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::services::{
    AskedCount, CallQuery, CallState, MAX_CALL_PAGE, ServiceCallRow, ServiceRepo, call_row_valid,
};
use jt_tenancy::WorkspaceId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::state::{MemBundle, MemState, unique};
use super::tenant::MemTenant;

/// The calls, each with its workspace.
pub type MemServiceCalls = Vec<(WorkspaceId, ServiceCallRow)>;

fn invalid() -> AppError {
    AppError::internal("invalid service call")
}

impl MemTenant {
    fn service_calls(&self) -> impl Iterator<Item = &ServiceCallRow> {
        let ws = self.ws;
        self.state()
            .service_calls
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }
}

#[async_trait]
impl ServiceRepo for MemTenant {
    async fn insert_call(&mut self, row: &ServiceCallRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !call_row_valid(&row) {
                return Err(invalid());
            }
            unique(
                !t.service_calls().any(|r| {
                    r.id == row.id || (r.asker == row.asker && r.request_key == row.request_key)
                }),
                "ask service: the value is already taken",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.service_calls.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn find_call(&mut self, id: Uuid) -> Result<Option<ServiceCallRow>, AppError> {
        Ok(self.service_calls().find(|r| r.id == id).cloned())
    }

    async fn lock_call(&mut self, id: Uuid) -> Result<Option<ServiceCallRow>, AppError> {
        self.find_call(id).await
    }

    async fn find_asked(
        &mut self,
        asker: &str,
        request_key: &str,
    ) -> Result<Option<ServiceCallRow>, AppError> {
        Ok(self
            .service_calls()
            .find(|r| r.asker == asker && r.request_key == request_key)
            .cloned())
    }

    async fn save_call(&mut self, row: &ServiceCallRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !call_row_valid(&row) {
                return Err(invalid());
            }
            let old = t
                .service_calls()
                .find(|r| r.id == row.id)
                .cloned()
                .ok_or_else(|| AppError::internal("no such service call"))?;
            let row = ServiceCallRow {
                service: old.service,
                asker: old.asker,
                request: old.request,
                request_key: old.request_key,
                asked_by: old.asked_by,
                asked_at: old.asked_at,
                ..row
            };
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                if let Some(at) = s
                    .service_calls
                    .iter_mut()
                    .find(|(w, r)| *w == ws && r.id == row.id)
                {
                    at.1 = row.clone();
                }
            });
            Ok(())
        })
    }

    async fn list_calls(&mut self, query: &CallQuery) -> Result<Vec<ServiceCallRow>, AppError> {
        let is = |want: &Option<String>, has: Option<&str>| {
            want.as_deref().is_none_or(|w| Some(w) == has)
        };
        let mut rows: Vec<ServiceCallRow> = self
            .service_calls()
            .filter(|r| {
                is(&query.service, Some(&r.service))
                    && query.askers.as_ref().is_none_or(|a| a.contains(&r.asker))
                    && is(&query.provider, r.provider.as_deref())
                    && is(&query.worker, r.worker.as_deref())
                    && query
                        .open_at
                        .is_none_or(|at| r.state.open() && r.expires_at > at)
            })
            .cloned()
            .collect();
        rows.sort_by(|a, b| b.asked_at.cmp(&a.asked_at).then(a.id.cmp(&b.id)));
        rows.truncate(query.limit.clamp(1, MAX_CALL_PAGE) as usize);
        Ok(rows)
    }

    async fn hand_over(&mut self, service: &str, provider: Option<&str>) -> Result<(), AppError> {
        let (service, provider) = (service.to_owned(), provider.map(str::to_owned));
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                for (_, r) in s.service_calls.iter_mut().filter(|(w, r)| {
                    *w == ws && r.service == service && r.state == CallState::Asked
                }) {
                    r.provider = provider.clone();
                }
            });
            Ok(())
        })
    }

    async fn asked_counts(&mut self, since: OffsetDateTime) -> Result<Vec<AskedCount>, AppError> {
        let mut out: Vec<AskedCount> = Vec::new();
        for r in self.service_calls().filter(|r| r.asked_at >= since) {
            match out
                .iter_mut()
                .find(|c| c.service == r.service && c.asker == r.asker)
            {
                Some(c) => c.count += 1,
                None => out.push(AskedCount {
                    service: r.service.clone(),
                    asker: r.asker.clone(),
                    count: 1,
                }),
            }
        }
        out.sort_by(|a, b| a.service.cmp(&b.service).then(a.asker.cmp(&b.asker)));
        Ok(out)
    }
}

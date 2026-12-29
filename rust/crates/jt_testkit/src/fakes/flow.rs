//! The in-memory module graph's shared records, with the constraints migration
//! `0069_flow_records` enforces: a record's id and its producer's request key are unique in its
//! workspace, a receipt belongs to a record of the bundle's workspace and a consumer marks a
//! record once, and a row keeps the rules of `jt_app::ports::flow`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::flow::{
    FlowReceiptRow, FlowRecordRow, FlowRepo, FromProducers, MAX_FLOW_PAGE, WaitingCount,
    receipt_row_valid, record_row_valid,
};
use jt_tenancy::WorkspaceId;
use uuid::Uuid;

use super::state::{MemBundle, MemState, unique};
use super::tenant::MemTenant;

/// The records and their marks, each with its workspace.
#[derive(Clone, Debug, Default)]
pub struct MemFlow {
    pub records: Vec<(WorkspaceId, FlowRecordRow)>,
    pub receipts: Vec<(WorkspaceId, FlowReceiptRow)>,
}

fn invalid() -> AppError {
    AppError::internal("invalid flow row")
}

fn page(limit: u32) -> usize {
    limit.clamp(1, MAX_FLOW_PAGE) as usize
}

impl MemTenant {
    fn flow_records(&self) -> impl Iterator<Item = &FlowRecordRow> {
        let ws = self.ws;
        self.state()
            .flow
            .records
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }

    fn flow_receipts(&self) -> impl Iterator<Item = &FlowReceiptRow> {
        let ws = self.ws;
        self.state()
            .flow
            .receipts
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }

    fn flow_waiting(
        &self,
        consumer: &str,
        kinds: &[String],
        from: FromProducers<'_>,
    ) -> Vec<FlowRecordRow> {
        let mut rows: Vec<FlowRecordRow> = self
            .flow_records()
            .filter(|r| {
                kinds.contains(&r.kind)
                    && r.producer != consumer
                    && match from {
                        FromProducers::Any => true,
                        FromProducers::Only(p) => p.contains(&r.producer),
                    }
                    && !self
                        .flow_receipts()
                        .any(|c| c.record_id == r.id && c.consumer == consumer)
            })
            .cloned()
            .collect();
        rows.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        rows
    }
}

#[async_trait]
impl FlowRepo for MemTenant {
    async fn insert_record(&mut self, row: &FlowRecordRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !record_row_valid(&row) {
                return Err(invalid());
            }
            unique(
                !t.flow_records().any(|r| {
                    r.id == row.id
                        || (r.producer == row.producer && r.request_key == row.request_key)
                }),
                "create flow record: the value is already taken",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.flow.records.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn find_record(&mut self, id: Uuid) -> Result<Option<FlowRecordRow>, AppError> {
        Ok(self.flow_records().find(|r| r.id == id).cloned())
    }

    async fn find_by_request(
        &mut self,
        producer: &str,
        request_key: &str,
    ) -> Result<Option<FlowRecordRow>, AppError> {
        Ok(self
            .flow_records()
            .find(|r| r.producer == producer && r.request_key == request_key)
            .cloned())
    }

    async fn inbox(
        &mut self,
        consumer: &str,
        kinds: &[String],
        from: FromProducers<'_>,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let mut rows = self.flow_waiting(consumer, kinds, from);
        rows.truncate(page(limit));
        Ok(rows)
    }

    async fn waiting_counts(
        &mut self,
        consumer: &str,
        kinds: &[String],
        from: FromProducers<'_>,
    ) -> Result<Vec<WaitingCount>, AppError> {
        let mut out: Vec<WaitingCount> = Vec::new();
        for r in self.flow_waiting(consumer, kinds, from) {
            match out
                .iter_mut()
                .find(|c| c.producer == r.producer && c.kind == r.kind)
            {
                Some(c) => c.count += 1,
                None => out.push(WaitingCount {
                    producer: r.producer,
                    kind: r.kind,
                    count: 1,
                }),
            }
        }
        out.sort_by(|a, b| a.producer.cmp(&b.producer).then(a.kind.cmp(&b.kind)));
        Ok(out)
    }

    async fn produced_counts(
        &mut self,
        since: time::OffsetDateTime,
    ) -> Result<Vec<WaitingCount>, AppError> {
        let mut out: Vec<WaitingCount> = Vec::new();
        for r in self.flow_records().filter(|r| r.created_at >= since) {
            match out
                .iter_mut()
                .find(|c| c.producer == r.producer && c.kind == r.kind)
            {
                Some(c) => c.count += 1,
                None => out.push(WaitingCount {
                    producer: r.producer.clone(),
                    kind: r.kind.clone(),
                    count: 1,
                }),
            }
        }
        out.sort_by(|a, b| a.producer.cmp(&b.producer).then(a.kind.cmp(&b.kind)));
        Ok(out)
    }

    async fn produced(
        &mut self,
        producer: &str,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let mut rows: Vec<FlowRecordRow> = self
            .flow_records()
            .filter(|r| r.producer == producer)
            .cloned()
            .collect();
        rows.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(a.id.cmp(&b.id)));
        rows.truncate(page(limit));
        Ok(rows)
    }

    async fn received(
        &mut self,
        consumer: &str,
        limit: u32,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError> {
        let mut rows: Vec<(FlowRecordRow, FlowReceiptRow)> = self
            .flow_receipts()
            .filter(|c| c.consumer == consumer)
            .filter_map(|c| {
                self.flow_records()
                    .find(|r| r.id == c.record_id)
                    .map(|r| (r.clone(), c.clone()))
            })
            .collect();
        rows.sort_by(|a, b| b.1.acked_at.cmp(&a.1.acked_at).then(a.0.id.cmp(&b.0.id)));
        rows.truncate(page(limit));
        Ok(rows)
    }

    async fn receipts(&mut self, record_id: Uuid) -> Result<Vec<FlowReceiptRow>, AppError> {
        let mut rows: Vec<FlowReceiptRow> = self
            .flow_receipts()
            .filter(|c| c.record_id == record_id)
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            a.acked_at
                .cmp(&b.acked_at)
                .then(a.consumer.cmp(&b.consumer))
        });
        Ok(rows)
    }

    async fn insert_receipt(&mut self, row: &FlowReceiptRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            if !receipt_row_valid(&row) {
                return Err(invalid());
            }
            if !t.flow_records().any(|r| r.id == row.record_id) {
                return Err(AppError::internal(
                    "a flow receipt names a record that does not exist",
                ));
            }
            unique(
                !t.flow_receipts()
                    .any(|c| c.record_id == row.record_id && c.consumer == row.consumer),
                "mark flow record: the value is already taken",
            )?;
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.flow.receipts.push((ws, row.clone())));
            Ok(())
        })
    }

    async fn mark_waiting(
        &mut self,
        kinds: &[String],
        until: time::OffsetDateTime,
        mark: &FlowReceiptRow,
    ) -> Result<(), AppError> {
        for r in self.flow_waiting(&mark.consumer, kinds, FromProducers::Any) {
            if r.created_at <= until {
                let row = FlowReceiptRow {
                    record_id: r.id,
                    ..mark.clone()
                };
                self.insert_receipt(&row).await?;
            }
        }
        Ok(())
    }
}

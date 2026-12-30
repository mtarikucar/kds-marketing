//! The in-memory module graph's shared records, with the constraints migration
//! `0069_flow_records` enforces: a record's id and its producer's request key are unique in its
//! workspace, a receipt belongs to a record of the bundle's workspace and a consumer marks a
//! record once, and a row keeps the rules of `jt_app::ports::flow`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::flow::{
    FlowReceiptRow, FlowRecordRow, FlowRepo, GIVEN, Listening, MAX_FLOW_PAGE, MAX_FLOW_SPAN,
    Passed, ReceiptOutcome, WaitingCount, WrittenCount, receipt_row_valid, record_row_valid,
};
use jt_tenancy::WorkspaceId;
use time::OffsetDateTime;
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

    fn flow_heard<'a>(&'a self, to: Listening<'a>) -> impl Iterator<Item = &'a FlowRecordRow> {
        self.flow_records().filter(move |r| {
            to.feeds.iter().any(|f| {
                f.kind == r.kind
                    && !f.not_from.contains(&r.producer)
                    && f.since.is_none_or(|s| r.created_at >= s)
            }) && r.producer != to.consumer
                && (r.producer == to.given || !r.producer.starts_with(GIVEN))
        })
    }

    fn flow_waiting(&self, to: Listening<'_>) -> Vec<FlowRecordRow> {
        let consumer = to.consumer;
        let mut rows: Vec<FlowRecordRow> = self
            .flow_heard(to)
            .filter(|r| {
                !self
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

    async fn find_about(
        &mut self,
        kind: &str,
        field: &str,
        value: &str,
    ) -> Result<Option<FlowRecordRow>, AppError> {
        Ok(self
            .flow_records()
            .filter(|r| r.kind == kind && r.data[field].as_str() == Some(value))
            .max_by_key(|r| (r.created_at, r.id))
            .cloned())
    }

    async fn find_records(&mut self, ids: &[Uuid]) -> Result<Vec<FlowRecordRow>, AppError> {
        Ok(self
            .flow_records()
            .filter(|r| ids.contains(&r.id))
            .cloned()
            .collect())
    }

    async fn made_since(
        &mut self,
        since: time::OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<(Uuid, Vec<Uuid>)>, AppError> {
        let made = |r: &&FlowRecordRow| r.created_at >= since && !r.inputs.is_empty();
        let mut rows: Vec<&FlowRecordRow> = self.flow_records().filter(made).collect();
        rows.sort_by_key(|r| (r.created_at, r.id));
        let rows = rows.into_iter().take(limit as usize);
        Ok(rows.map(|r| (r.id, r.inputs.clone())).collect())
    }

    async fn tips(
        &mut self,
        ends: &[String],
        since: time::OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let mut rows: Vec<FlowRecordRow> = self
            .flow_records()
            .filter(|r| {
                let used = |c: &FlowReceiptRow| {
                    c.record_id == r.id
                        && c.outcome == ReceiptOutcome::Used
                        && ends.contains(&c.consumer)
                };
                r.created_at >= since
                    && (ends.contains(&r.producer) || self.flow_receipts().any(used))
            })
            .filter(|r| !self.flow_records().any(|c| c.inputs.contains(&r.id)))
            .cloned()
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse((r.created_at, r.id)));
        rows.truncate(page(limit));
        Ok(rows)
    }

    async fn inbox(
        &mut self,
        to: Listening<'_>,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let mut rows = self.flow_waiting(to);
        rows.truncate(page(limit));
        Ok(rows)
    }

    async fn waiting_counts_each(
        &mut self,
        to: &[Listening<'_>],
    ) -> Result<Vec<Vec<WaitingCount>>, AppError> {
        Ok(to
            .iter()
            .map(|to| {
                let mut out: Vec<WaitingCount> = Vec::new();
                for r in self.flow_waiting(to.clone()) {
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
                out
            })
            .collect())
    }

    async fn produced_counts(
        &mut self,
        since: time::OffsetDateTime,
    ) -> Result<Vec<WrittenCount>, AppError> {
        let mut out: Vec<WrittenCount> = Vec::new();
        for r in self.flow_records().filter(|r| r.created_at >= since) {
            match out
                .iter_mut()
                .find(|c| c.producer == r.producer && c.kind == r.kind)
            {
                Some(c) => {
                    c.count += 1;
                    c.last_at = c.last_at.max(r.created_at);
                }
                None => out.push(WrittenCount {
                    producer: r.producer.clone(),
                    kind: r.kind.clone(),
                    count: 1,
                    last_at: r.created_at,
                }),
            }
        }
        out.sort_by(|a, b| a.producer.cmp(&b.producer).then(a.kind.cmp(&b.kind)));
        Ok(out)
    }

    async fn last_written(
        &mut self,
        what: Passed<'_>,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let mut rows: Vec<FlowRecordRow> = self
            .flow_records()
            .filter(|r| r.created_at >= what.since)
            .filter(|r| what.topic.is_none_or(|t| r.kind == t))
            .filter(|r| {
                let heard = what.heard.contains(&r.kind) && !r.producer.starts_with(GIVEN);
                heard || what.ends.is_none_or(|e| e.contains(&r.producer))
            })
            .cloned()
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse((r.created_at, r.id)));
        rows.truncate(page(limit));
        Ok(rows)
    }

    async fn last_marked(
        &mut self,
        what: Passed<'_>,
        limit: u32,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError> {
        let mut rows: Vec<(FlowRecordRow, FlowReceiptRow)> = self
            .flow_receipts()
            .filter(|c| c.acked_at >= what.since)
            .filter_map(|c| {
                let r = self.flow_records().find(|r| r.id == c.record_id)?;
                Some((r.clone(), c.clone()))
            })
            .filter(|(r, _)| what.topic.is_none_or(|t| r.kind == t))
            .filter(|(r, c)| {
                what.ends
                    .is_none_or(|e| e.contains(&c.consumer) || e.contains(&r.producer))
            })
            .collect();
        rows.sort_by(|a, b| {
            (b.1.acked_at, b.0.id)
                .cmp(&(a.1.acked_at, a.0.id))
                .then(a.1.consumer.cmp(&b.1.consumer))
        });
        rows.truncate(page(limit));
        Ok(rows)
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

    async fn written(
        &mut self,
        producer: &str,
        kind: &str,
        span: (OffsetDateTime, OffsetDateTime),
        oldest: bool,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let mut rows: Vec<FlowRecordRow> = self
            .flow_records()
            .filter(|r| r.producer == producer && r.kind == kind)
            .filter(|r| r.created_at >= span.0 && r.created_at < span.1)
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            let by_time = a.created_at.cmp(&b.created_at);
            let by_time = if oldest { by_time } else { by_time.reverse() };
            by_time.then(a.id.cmp(&b.id))
        });
        rows.truncate(limit.min(MAX_FLOW_SPAN) as usize);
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

    async fn used(
        &mut self,
        to: Listening<'_>,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError> {
        let consumer = to.consumer;
        let mut marks: Vec<_> = self
            .flow_heard(to)
            .flat_map(|r| {
                let marks = self.flow_receipts().filter(|c| c.record_id == r.id);
                marks.map(|c| (r.clone(), c.clone()))
            })
            .filter(|(_, c)| c.consumer == consumer && c.outcome == ReceiptOutcome::Used)
            .collect();
        marks.sort_by_key(|(_, c)| (c.acked_at, c.record_id));
        Ok(marks)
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

    async fn receipts_on(&mut self, records: &[Uuid]) -> Result<Vec<FlowReceiptRow>, AppError> {
        let mut rows: Vec<FlowReceiptRow> = self
            .flow_receipts()
            .filter(|c| records.contains(&c.record_id))
            .cloned()
            .collect();
        rows.sort_by(|a, b| (a.acked_at, &a.consumer).cmp(&(b.acked_at, &b.consumer)));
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
        to: Listening<'_>,
        until: time::OffsetDateTime,
        mark: &FlowReceiptRow,
    ) -> Result<(), AppError> {
        for r in self.flow_waiting(to) {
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

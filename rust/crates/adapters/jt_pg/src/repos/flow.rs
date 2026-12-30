//! `flow_records` and `flow_receipts` (migration `0069_flow_records`): the module graph's shared
//! records and their consumers' marks. The tables' checks and the receipts' composite foreign key
//! hold the rules of `jt_app::ports::flow`; a write that breaks one, or marks a record of no row
//! of the workspace, is `INTERNAL`. A taken id, request key or receipt is `CONFLICT`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::flow::{
    ABOUT_LAST, FlowReceiptRow, FlowRecordRow, FlowRepo, Listening, MAX_FLOW_PAGE, MAX_FLOW_SPAN,
    Passed, ReceiptOutcome, WaitingCount, WrittenCount, receipt_row_valid, record_row_valid,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_sqlx, stored};
use crate::uow::PgTenantRepos;

const RECORD_COLUMNS: &str = "r.id, r.kind, r.producer, r.title, r.summary, r.link, r.data, \
                              r.inputs, r.request_key, r.created_by, r.created_at";

fn decode<T: DeserializeOwned>(v: Value, column: &str) -> Result<T, AppError> {
    serde_json::from_value(v).map_err(|_| AppError::internal(format!("invalid stored {column}")))
}

fn encode<T: Serialize>(v: &T, what: &str) -> Result<Value, AppError> {
    serde_json::to_value(v).map_err(|_| AppError::internal(format!("cannot encode {what}")))
}

fn invalid() -> AppError {
    AppError::internal("invalid flow row")
}

/// `INTERNAL` for a write a check or a foreign key refused, `CONFLICT` for a taken key; any other
/// failure as `map_sqlx` maps it.
fn refused(e: sqlx::Error, what: &str) -> AppError {
    let code = e
        .as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.into_owned());
    match code.as_deref() {
        Some("23503") => AppError::internal("a flow receipt names a record that does not exist"),
        Some("23514") => invalid(),
        _ => map_sqlx(e, what),
    }
}

fn page(limit: u32) -> i64 {
    i64::from(limit.clamp(1, MAX_FLOW_PAGE))
}

#[derive(sqlx::FromRow)]
struct RecordRecord {
    id: Uuid,
    kind: String,
    producer: String,
    title: String,
    summary: String,
    link: Option<String>,
    data: Value,
    inputs: Value,
    request_key: String,
    created_by: Value,
    created_at: OffsetDateTime,
}

impl RecordRecord {
    fn into_row(self) -> Result<FlowRecordRow, AppError> {
        Ok(FlowRecordRow {
            id: self.id,
            kind: self.kind,
            producer: self.producer,
            title: self.title,
            summary: self.summary,
            link: self.link,
            data: self.data,
            inputs: decode(self.inputs, "flow_records.inputs")?,
            request_key: self.request_key,
            created_by: decode(self.created_by, "flow_records.created_by")?,
            created_at: self.created_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct ReceiptRecord {
    record_id: Uuid,
    consumer: String,
    outcome: String,
    note: String,
    acked_by: Value,
    acked_at: OffsetDateTime,
}

impl ReceiptRecord {
    fn into_row(self) -> Result<FlowReceiptRow, AppError> {
        Ok(FlowReceiptRow {
            record_id: self.record_id,
            consumer: self.consumer,
            outcome: stored(
                ReceiptOutcome::parse(&self.outcome),
                "flow_receipts.outcome",
            )?,
            note: self.note,
            acked_by: decode(self.acked_by, "flow_receipts.acked_by")?,
            acked_at: self.acked_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct ReceivedRecord {
    #[sqlx(flatten)]
    record: RecordRecord,
    #[sqlx(rename = "c_consumer")]
    consumer: String,
    outcome: String,
    note: String,
    acked_by: Value,
    acked_at: OffsetDateTime,
}

impl ReceivedRecord {
    fn into_rows(self) -> Result<(FlowRecordRow, FlowReceiptRow), AppError> {
        let mark = ReceiptRecord {
            record_id: self.record.id,
            consumer: self.consumer,
            outcome: self.outcome,
            note: self.note,
            acked_by: self.acked_by,
            acked_at: self.acked_at,
        };
        Ok((self.record.into_row()?, mark.into_row()?))
    }
}

/// What consumer `$2` hears: the records of its feeds (`$4`, `Feed`s), those given to another
/// module (a `given-` producer that is not `$3`) and its own aside.
const HEARD: &str = "jsonb_to_recordset($4) as f(kind text, not_from jsonb, \
                     since timestamptz) join flow_records r on r.kind = f.kind \
                     where r.workspace_id = $1 and r.producer <> $2 \
                     and (r.producer = $3 or not starts_with(r.producer, 'given-')) \
                     and not (f.not_from ? r.producer) \
                     and (f.since is null or r.created_at >= f.since)";
/// Of [`HEARD`], what waits: no mark of its on it.
const UNMARKED: &str = "and not exists (select 1 from flow_receipts c where c.workspace_id = \
                        r.workspace_id and c.record_id = r.id and c.consumer = $2)";

#[async_trait]
impl FlowRepo for PgTenantRepos {
    async fn insert_record(&mut self, row: &FlowRecordRow) -> Result<(), AppError> {
        if !record_row_valid(row) {
            return Err(invalid());
        }
        sqlx::query(
            "insert into flow_records (workspace_id, id, kind, producer, title, summary, link, \
             data, inputs, request_key, created_by, created_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.id)
        .bind(&row.kind)
        .bind(&row.producer)
        .bind(&row.title)
        .bind(&row.summary)
        .bind(&row.link)
        .bind(&row.data)
        .bind(encode(&row.inputs, "flow record inputs")?)
        .bind(&row.request_key)
        .bind(encode(&row.created_by, "flow record actor")?)
        .bind(row.created_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "create flow record"))?;
        Ok(())
    }

    async fn find_record(&mut self, id: Uuid) -> Result<Option<FlowRecordRow>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS} from flow_records r where r.workspace_id = $1 and r.id = $2"
        );
        let row: Option<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(id)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read flow record"))?;
        row.map(RecordRecord::into_row).transpose()
    }

    async fn find_by_request(
        &mut self,
        producer: &str,
        request_key: &str,
    ) -> Result<Option<FlowRecordRow>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS} from flow_records r where r.workspace_id = $1 \
             and r.producer = $2 and r.request_key = $3"
        );
        let row: Option<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(producer)
            .bind(request_key)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read flow record"))?;
        row.map(RecordRecord::into_row).transpose()
    }

    async fn find_about(
        &mut self,
        kind: &str,
        field: &str,
        value: &str,
    ) -> Result<Option<FlowRecordRow>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS} from (select * from flow_records where workspace_id = $1 \
             and kind = $2 order by created_at desc, id limit $5) r \
             where r.data ->> $3 = $4 order by r.created_at desc, r.id desc limit 1"
        );
        let row: Option<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(kind)
            .bind(field)
            .bind(value)
            .bind(i64::from(ABOUT_LAST))
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read flow record"))?;
        row.map(RecordRecord::into_row).transpose()
    }

    async fn find_records(&mut self, ids: &[Uuid]) -> Result<Vec<FlowRecordRow>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS} from flow_records r where r.workspace_id = $1 \
             and r.id = any($2)"
        );
        let rows: Vec<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(ids)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list flow records"))?;
        rows.into_iter().map(RecordRecord::into_row).collect()
    }

    async fn made_since(
        &mut self,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<(Uuid, Vec<Uuid>)>, AppError> {
        let rows: Vec<(Uuid, sqlx::types::Json<Vec<Uuid>>)> = sqlx::query_as(
            "select id, inputs from flow_records where workspace_id = $1 and created_at >= $2 \
             and inputs <> '[]'::jsonb order by created_at, id limit $3",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list flow records"))?;
        Ok(rows
            .into_iter()
            .map(|(id, inputs)| (id, inputs.0))
            .collect())
    }

    async fn tips(
        &mut self,
        ends: &[String],
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        // A record is made from ones put down before it: only those since `since` can name one.
        let sql = format!(
            "with taken as (select distinct jsonb_array_elements_text(c.inputs) as id \
             from flow_records c where c.workspace_id = $1 and c.created_at >= $3) \
             select {RECORD_COLUMNS} from flow_records r where r.workspace_id = $1 \
             and r.created_at >= $3 and (r.producer = any($2) or exists (select 1 \
             from flow_receipts u where u.workspace_id = $1 and u.record_id = r.id \
             and u.outcome = 'used' and u.consumer = any($2))) \
             and not exists (select 1 from taken t where t.id = r.id::text) \
             order by r.created_at desc, r.id desc limit $4"
        );
        let rows: Vec<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(ends)
            .bind(since)
            .bind(page(limit))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list flow records"))?;
        rows.into_iter().map(RecordRecord::into_row).collect()
    }

    async fn inbox(
        &mut self,
        to: Listening<'_>,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        if to.feeds.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "select {RECORD_COLUMNS} from {HEARD} {UNMARKED} order by r.created_at, r.id limit $5"
        );
        let rows: Vec<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(to.consumer)
            .bind(to.given)
            .bind(encode(&to.feeds, "flow feeds")?)
            .bind(page(limit))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list flow inbox"))?;
        rows.into_iter().map(RecordRecord::into_row).collect()
    }

    async fn waiting_counts_each(
        &mut self,
        to: &[Listening<'_>],
    ) -> Result<Vec<Vec<WaitingCount>>, AppError> {
        let mut out: Vec<Vec<WaitingCount>> = to.iter().map(|_| Vec::new()).collect();
        if to.iter().all(|t| t.feeds.is_empty()) {
            return Ok(out);
        }
        let asks = to
            .iter()
            .enumerate()
            .map(|(n, t)| {
                Ok(json!({
                    "n": n,
                    "consumer": t.consumer,
                    "given": t.given,
                    "feeds": encode(&t.feeds, "flow feeds")?,
                }))
            })
            .collect::<Result<Vec<Value>, AppError>>()?;
        // `HEARD` and `UNMARKED` for every consumer at once: their `$2`, `$3` and `$4`, the only
        // parameters they have beside `$1`, come from its row of `a`.
        let own = |sql: &str| {
            sql.replace("$4", "a.feeds")
                .replace("$3", "a.given")
                .replace("$2", "a.consumer")
        };
        let sql = format!(
            "select a.n, r.producer, r.kind, count(*) \
             from jsonb_to_recordset($2) as a(n int, consumer text, given text, feeds jsonb) \
             cross join lateral {} {} \
             group by a.n, r.producer, r.kind order by a.n, r.producer, r.kind",
            own(HEARD),
            own(UNMARKED)
        );
        let rows: Vec<(i32, String, String, i64)> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(Value::Array(asks))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "count flow inboxes"))?;
        for (n, producer, kind, waiting) in rows {
            if let Some(counts) = usize::try_from(n).ok().and_then(|n| out.get_mut(n)) {
                counts.push(WaitingCount {
                    producer,
                    kind,
                    count: u64::try_from(waiting).unwrap_or(0),
                });
            }
        }
        Ok(out)
    }

    async fn produced_counts(
        &mut self,
        since: time::OffsetDateTime,
    ) -> Result<Vec<WrittenCount>, AppError> {
        let rows: Vec<(String, String, i64, OffsetDateTime)> = sqlx::query_as(
            "select producer, kind, count(*) as n, max(created_at) as last_at from flow_records where workspace_id = $1 \
             and created_at >= $2 group by producer, kind order by producer, kind",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count flow records"))?;
        Ok(rows
            .into_iter()
            .map(|(producer, kind, n, last_at)| WrittenCount {
                producer,
                kind,
                count: u64::try_from(n).unwrap_or(0),
                last_at,
            })
            .collect())
    }

    async fn last_written(
        &mut self,
        what: Passed<'_>,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS} from flow_records r where r.workspace_id = $1 \
             and r.created_at >= $2 and ($3::text is null or r.kind = $3) \
             and ($4::text[] is null or r.producer = any($4) \
             or (r.kind = any($6) and not starts_with(r.producer, 'given-'))) \
             order by r.created_at desc, r.id desc limit $5"
        );
        let rows: Vec<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(what.since)
            .bind(what.topic)
            .bind(what.ends)
            .bind(page(limit))
            .bind(what.heard)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list the last flow records"))?;
        rows.into_iter().map(RecordRecord::into_row).collect()
    }

    async fn last_marked(
        &mut self,
        what: Passed<'_>,
        limit: u32,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS}, c.consumer as c_consumer, c.outcome, c.note, c.acked_by, \
             c.acked_at from flow_receipts c join flow_records r on r.workspace_id = \
             c.workspace_id and r.id = c.record_id where c.workspace_id = $1 \
             and c.acked_at >= $2 and ($3::text is null or r.kind = $3) \
             and ($4::text[] is null or c.consumer = any($4) or r.producer = any($4)) \
             order by c.acked_at desc, r.id desc, c.consumer limit $5"
        );
        let rows: Vec<ReceivedRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(what.since)
            .bind(what.topic)
            .bind(what.ends)
            .bind(page(limit))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list the last flow receipts"))?;
        rows.into_iter().map(ReceivedRecord::into_rows).collect()
    }

    async fn produced(
        &mut self,
        producer: &str,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS} from flow_records r where r.workspace_id = $1 \
             and r.producer = $2 order by r.created_at desc, r.id limit $3"
        );
        let rows: Vec<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(producer)
            .bind(page(limit))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list flow records"))?;
        rows.into_iter().map(RecordRecord::into_row).collect()
    }

    async fn written(
        &mut self,
        producer: &str,
        kind: &str,
        span: (OffsetDateTime, OffsetDateTime),
        oldest: bool,
        limit: u32,
    ) -> Result<Vec<FlowRecordRow>, AppError> {
        let order = if oldest { "asc" } else { "desc" };
        let sql = format!(
            "select {RECORD_COLUMNS} from flow_records r where r.workspace_id = $1 \
             and r.producer = $2 and r.kind = $3 and r.created_at >= $4 and r.created_at < $5 \
             order by r.created_at {order}, r.id limit $6"
        );
        let rows: Vec<RecordRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(producer)
            .bind(kind)
            .bind(span.0)
            .bind(span.1)
            .bind(i64::from(limit.min(MAX_FLOW_SPAN)))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list flow records of a span"))?;
        rows.into_iter().map(RecordRecord::into_row).collect()
    }

    async fn received(
        &mut self,
        consumer: &str,
        limit: u32,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError> {
        let sql = format!(
            "select {RECORD_COLUMNS}, c.consumer as c_consumer, c.outcome, c.note, c.acked_by, \
             c.acked_at from flow_receipts c join flow_records r on r.workspace_id = \
             c.workspace_id and r.id = c.record_id where c.workspace_id = $1 and c.consumer = $2 \
             order by c.acked_at desc, r.id limit $3"
        );
        let rows: Vec<ReceivedRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(consumer)
            .bind(page(limit))
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list flow receipts"))?;
        rows.into_iter().map(ReceivedRecord::into_rows).collect()
    }

    async fn used(
        &mut self,
        to: Listening<'_>,
    ) -> Result<Vec<(FlowRecordRow, FlowReceiptRow)>, AppError> {
        if to.feeds.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "select {RECORD_COLUMNS}, c.consumer as c_consumer, c.outcome, c.note, c.acked_by, \
             c.acked_at from flow_receipts c join flow_records r on r.workspace_id = \
             c.workspace_id and r.id = c.record_id where c.workspace_id = $1 and c.consumer = $2 \
             and c.outcome = 'used' and r.id in (select r.id from {HEARD}) \
             order by c.acked_at, r.id"
        );
        let rows: Vec<ReceivedRecord> = sqlx::query_as(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(to.consumer)
            .bind(to.given)
            .bind(encode(&to.feeds, "flow feeds")?)
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "list used flow records"))?;
        rows.into_iter().map(ReceivedRecord::into_rows).collect()
    }

    async fn receipts(&mut self, record_id: Uuid) -> Result<Vec<FlowReceiptRow>, AppError> {
        let rows: Vec<ReceiptRecord> = sqlx::query_as(
            "select record_id, consumer, outcome, note, acked_by, acked_at from flow_receipts \
             where workspace_id = $1 and record_id = $2 order by acked_at, consumer",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(record_id)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list flow receipts"))?;
        rows.into_iter().map(ReceiptRecord::into_row).collect()
    }

    async fn receipts_on(&mut self, records: &[Uuid]) -> Result<Vec<FlowReceiptRow>, AppError> {
        let rows: Vec<ReceiptRecord> = sqlx::query_as(
            "select record_id, consumer, outcome, note, acked_by, acked_at from flow_receipts \
             where workspace_id = $1 and record_id = any($2) order by acked_at, consumer",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(records)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list flow receipts"))?;
        rows.into_iter().map(ReceiptRecord::into_row).collect()
    }

    async fn insert_receipt(&mut self, row: &FlowReceiptRow) -> Result<(), AppError> {
        if !receipt_row_valid(row) {
            return Err(invalid());
        }
        sqlx::query(
            "insert into flow_receipts (workspace_id, record_id, consumer, outcome, note, \
             acked_by, acked_at) values ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(row.record_id)
        .bind(&row.consumer)
        .bind(row.outcome.key())
        .bind(&row.note)
        .bind(encode(&row.acked_by, "flow receipt actor")?)
        .bind(row.acked_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| refused(e, "mark flow record"))?;
        Ok(())
    }

    async fn mark_waiting(
        &mut self,
        to: Listening<'_>,
        until: time::OffsetDateTime,
        mark: &FlowReceiptRow,
    ) -> Result<(), AppError> {
        if !receipt_row_valid(mark) {
            return Err(invalid());
        }
        let sql = format!(
            "insert into flow_receipts (workspace_id, record_id, consumer, outcome, note, \
             acked_by, acked_at) select r.workspace_id, r.id, $2, $5, $6, $7, $8 from {HEARD} {UNMARKED} \
             and r.created_at <= $9 on conflict do nothing"
        );
        sqlx::query(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(to.consumer)
            .bind(to.given)
            .bind(encode(&to.feeds, "flow feeds")?)
            .bind(mark.outcome.key())
            .bind(&mark.note)
            .bind(encode(&mark.acked_by, "flow receipt actor")?)
            .bind(mark.acked_at)
            .bind(until)
            .execute(self.tx.conn())
            .await
            .map_err(|e| refused(e, "mark flow records"))?;
        Ok(())
    }
}

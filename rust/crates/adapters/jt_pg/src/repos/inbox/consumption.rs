use super::{changed, map_sqlx, reference};
use crate::uow::PgTenantRepos;
use async_trait::async_trait;
use jt_app::{
    error::AppError,
    ports::inbox::{
        Abandoned, ConsumptionOutcome, ConsumptionRepo, DEFERRAL_GIVE_UP, FAILURE_GIVE_UP_ATTEMPTS,
        UNPROCESSED_ABANDONED_FOR, UNPROCESSED_FAILING_AFTER, failure_due,
    },
};
use jt_connector::InboundEventId;
use time::OffsetDateTime;
#[async_trait]
impl ConsumptionRepo for PgTenantRepos {
    async fn try_claim(&mut self, consumer: &str, id: InboundEventId) -> Result<bool, AppError> {
        let ws = self.workspace_id();
        reference(self.tx.conn(), ws, "inbound_events", id.as_uuid()).await?;
        let done=sqlx::query("insert into event_consumption (workspace_id,consumer,event_id) values ($1,$2,$3) on conflict (workspace_id,consumer,event_id) do update set consumed_at=null,outcome=null where event_consumption.outcome='retry_due' or (event_consumption.outcome='deferred' and excluded.consumer='inbox@2' and exists (select 1 from inbound_events e where e.workspace_id=excluded.workspace_id and e.id=excluded.event_id and e.provider='meta' and e.kind='lead_gen'))").bind(ws.as_uuid()).bind(consumer).bind(id.as_uuid()).execute(self.tx.conn()).await.map_err(|e| map_sqlx(e,"claim inbound event"))?;
        Ok(done.rows_affected() == 1)
    }
    async fn record(
        &mut self,
        consumer: &str,
        id: InboundEventId,
        outcome: ConsumptionOutcome,
    ) -> Result<(), AppError> {
        // A deferral counts and is due again an hour per deferral later, at most a day
        // (`jt_app::ports::inbox::deferral_due`).
        changed(sqlx::query("update event_consumption set consumed_at=$4,outcome=$5,attempts=attempts+case when $5='deferred' then 1 else 0 end,retry_at=case when $5='deferred' then $4+least(attempts+1,24)*interval '1 hour' else null end where workspace_id=$1 and consumer=$2 and event_id=$3 and outcome is null")
            .bind(self.workspace_id().as_uuid()).bind(consumer).bind(id.as_uuid()).bind(outcome.consumed_at).bind(outcome.outcome)
            .execute(self.tx.conn()).await.map_err(|e| map_sqlx(e,"record event consumption"))?)
    }
    async fn release_due_deferrals(
        &mut self,
        consumer: &str,
        now: OffsetDateTime,
    ) -> Result<Vec<Abandoned>, AppError> {
        let ws = self.workspace_id();
        // Given up on: a deferred or failing event received before the cut-off (a failing one
        // once it has also failed `FAILURE_GIVE_UP_ATTEMPTS` times), its time of abandonment kept
        // (how long people are told of it, `unprocessed_messages`).
        let abandoned: Vec<(uuid::Uuid, bool, bool)> = sqlx::query_as(
            "with gone as (select c.event_id, c.outcome = 'failed' as failing, \
             e.kind = 'message' as message from event_consumption c join inbound_events e \
             on e.workspace_id = c.workspace_id and e.id = c.event_id \
             where c.workspace_id = $1 and c.consumer = $2 \
             and (c.outcome = 'deferred' or (c.outcome = 'failed' and c.attempts >= $5)) \
             and e.received_at < $3 for update of c) \
             update event_consumption c set outcome = 'abandoned', retry_at = null, \
             consumed_at = $4 from gone where c.workspace_id = $1 and c.consumer = $2 \
             and c.event_id = gone.event_id returning gone.event_id, gone.failing, gone.message",
        )
        .bind(ws.as_uuid())
        .bind(consumer)
        .bind(now - DEFERRAL_GIVE_UP)
        .bind(now)
        .bind(i32::try_from(FAILURE_GIVE_UP_ATTEMPTS).unwrap_or(i32::MAX))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "abandon deferred events"))?;
        sqlx::query("update event_consumption set outcome='retry_due' where workspace_id=$1 and consumer=$2 and outcome in ('deferred', 'failed') and (retry_at is null or retry_at <= $3)")
            .bind(ws.as_uuid()).bind(consumer).bind(now)
            .execute(self.tx.conn()).await.map_err(|e| map_sqlx(e,"release due deferrals"))?;
        Ok(abandoned
            .into_iter()
            .map(|(id, failing, message)| Abandoned {
                event_id: InboundEventId(id),
                failing,
                message,
            })
            .collect())
    }
    async fn record_failure(
        &mut self,
        consumer: &str,
        id: InboundEventId,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let received: Option<OffsetDateTime> = sqlx::query_scalar(
            "select received_at from inbound_events where workspace_id = $1 and id = $2",
        )
        .bind(ws.as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a failed event"))?;
        let received = received.ok_or_else(|| AppError::not_found("no such inbox reference"))?;
        // Due again by its age (`failure_due`, the fake's very rule); `attempts` only counts.
        sqlx::query(
            "insert into event_consumption \
             (workspace_id, consumer, event_id, consumed_at, outcome, attempts, retry_at) \
             values ($1, $2, $3, $4, 'failed', 1, $5) \
             on conflict (workspace_id, consumer, event_id) do update set \
             consumed_at = excluded.consumed_at, outcome = 'failed', \
             attempts = event_consumption.attempts + 1, retry_at = excluded.retry_at \
             where event_consumption.outcome is null \
             or event_consumption.outcome in ('retry_due', 'failed')",
        )
        .bind(ws.as_uuid())
        .bind(consumer)
        .bind(id.as_uuid())
        .bind(now)
        .bind(failure_due(now, received))
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "record a failed consumption"))?;
        Ok(())
    }
    async fn release_failures(
        &mut self,
        consumer: &str,
        now: OffsetDateTime,
    ) -> Result<u32, AppError> {
        let done = sqlx::query(
            "update event_consumption set retry_at = $3 \
             where workspace_id = $1 and consumer = $2 and outcome = 'failed'",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(consumer)
        .bind(now)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "release failing events"))?;
        Ok(u32::try_from(done.rows_affected()).unwrap_or(u32::MAX))
    }
    async fn unprocessed_messages(
        &mut self,
        consumer: &str,
        now: OffsetDateTime,
    ) -> Result<u32, AppError> {
        let n: i64 = sqlx::query_scalar(
            "select count(*) from event_consumption c join inbound_events e \
             on e.workspace_id = c.workspace_id and e.id = c.event_id \
             where c.workspace_id = $1 and c.consumer = $2 and e.kind = 'message' \
             and ((c.outcome = 'failed' and e.received_at < $3) \
             or (c.outcome = 'abandoned' and c.consumed_at > $4))",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(consumer)
        .bind(now - UNPROCESSED_FAILING_AFTER)
        .bind(now - UNPROCESSED_ABANDONED_FOR)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count unprocessed messages"))?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }
}

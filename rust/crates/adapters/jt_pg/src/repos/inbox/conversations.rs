use super::{changed, map_sqlx, reference, same_workspace};
use crate::uow::PgTenantRepos;
use async_trait::async_trait;
use jt_app::{
    error::AppError,
    ports::inbox::{
        ConversationListing, ConversationOrder, ConversationQueue, ConversationRepo,
        ConversationSendState, MAX_INBOX_PAGE,
    },
};
use jt_capability::CapabilityId;
use jt_inbox::{ConvState, Conversation, ConversationId, Executor, PersonId};
use time::OffsetDateTime;

pub(super) const ROW: &str = "to_jsonb(c) || jsonb_build_object('state', case when state='snoozed' then jsonb_build_object('snoozed',jsonb_build_object('until',snoozed_until)) else to_jsonb(state) end, 'executor',case when executor_kind='agent' then '\"agent\"'::jsonb else jsonb_build_object('human',jsonb_build_object('user_id',executor_user_id)) end)";
/// [`Conversation::activity_at`] in SQL: the newest-first order of the inbox, as the indexes of
/// `0065_inbox_latest_first` hold it.
const ACTIVITY_AT: &str = "coalesce(last_inbound_at,last_outbound_at,created_at)";
fn state_columns(state: &ConvState) -> (&'static str, Option<OffsetDateTime>) {
    match state {
        ConvState::Open => ("open", None),
        ConvState::Ours => ("ours", None),
        ConvState::Theirs => ("theirs", None),
        ConvState::Closed => ("closed", None),
        ConvState::Snoozed { until } => ("snoozed", Some(*until)),
    }
}
#[async_trait]
impl ConversationRepo for PgTenantRepos {
    async fn insert_for_send(&mut self, row: Conversation) -> Result<(), AppError> {
        same_workspace(self.workspace_id(), row.workspace_id)?;
        if row.last_inbound_at.is_some()
            || row.executor != Executor::Agent
            || row.state != ConvState::Open
            || row.executor_generation != 0
            || row.last_outbound_at.is_some()
        {
            return Err(AppError::validation(
                "invalid outbound conversation",
                serde_json::json!({}),
            ));
        }
        sqlx::query("insert into conversations(id,workspace_id,person_id,capability_id,kind_key,state,executor_kind,executor_generation,created_at,updated_at) values($1,$2,$3,$4,$5,'open','agent',0,$6,$6)")
            .bind(row.id.as_uuid()).bind(row.workspace_id.as_uuid()).bind(row.person_id.as_uuid()).bind(row.capability_id.as_uuid()).bind(row.kind_key).bind(row.created_at)
            .execute(self.tx.conn()).await.map_err(|e|map_sqlx(e,"insert outbound conversation"))?;
        Ok(())
    }

    async fn send_state(&mut self, id: ConversationId) -> Result<ConversationSendState, AppError> {
        one!(sqlx::query_scalar("select jsonb_build_object('last_inbound_identity_id',last_inbound_identity_id,'activity_revision',activity_revision) from conversations where workspace_id=$1 and id=$2").bind(self.workspace_id().as_uuid()).bind(id.as_uuid()),self,ConversationSendState)?
            .ok_or_else(||AppError::not_found("no such conversation"))
    }
    async fn record_outbound(
        &mut self,
        id: ConversationId,
        expected_activity_revision: i64,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        changed(sqlx::query("update conversations set state=case when activity_revision=$3 then 'theirs' else state end,snoozed_until=case when activity_revision=$3 then null else snoozed_until end,last_outbound_at=greatest(last_outbound_at,$4) where workspace_id=$1 and id=$2")
            .bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(expected_activity_revision).bind(at)
            .execute(self.tx.conn()).await.map_err(|e|map_sqlx(e,"record outbound activity"))?)?;
        super::touch_conversation(self, id).await
    }

    async fn page(
        &mut self,
        listing: &ConversationListing,
        after: Option<(OffsetDateTime, ConversationId)>,
        limit: u32,
    ) -> Result<Vec<Conversation>, AppError> {
        // Owed by us; or the agent holds it (open or answered) and the owner has an open item of
        // the automatic replies on it (`auto_reply_owner_items`).
        let ours = format!(
            "state='ours' or (executor_kind='agent' and state in ('open','theirs') and exists (select 1 from auto_reply_owner_items i where i.workspace_id=c.workspace_id and i.conversation_id=c.id and {}))",
            crate::repos::autoreply::OWNER_ITEM_OPEN
        );
        let filter = match listing.queue {
            ConversationQueue::All => "true",
            ConversationQueue::Ours => ours.as_str(),
            ConversationQueue::Unassigned => {
                "executor_kind='human' and executor_user_id is null and state <> 'closed'"
            }
            ConversationQueue::Snoozed => "state='snoozed'",
        };
        // The newest-first key is `Conversation::activity_at`, the expression the indexes of
        // `0065_inbox_latest_first` hold.
        let (key, after_cmp, direction) = match listing.order {
            ConversationOrder::Created => ("created_at", ">", "asc"),
            ConversationOrder::Latest => (ACTIVITY_AT, "<", "desc"),
        };
        // A platform of one kind compares by equality, so the planner reads
        // `conversations_kind_latest_first` in its order (an `= any(array)` on a column after the
        // leading one would make it sort or scan the workspace); only one of several kinds (the
        // comments) takes the array. Three statements, each fixed text.
        let kinds = match listing.kinds.as_deref() {
            None => "true",
            Some([_]) => "kind_key=$5",
            Some(_) => "kind_key=any($5)",
        };
        let sql = format!(
            "select {ROW} from conversations c where workspace_id=$1 and ({filter}) and {kinds} and ($2::timestamptz is null or ({key},id){after_cmp}($2,$3)) order by {key} {direction},id {direction} limit $4"
        );
        let query = sqlx::query_scalar(&sql)
            .bind(self.workspace_id().as_uuid())
            .bind(after.map(|v| v.0))
            .bind(after.map(|v| v.1.as_uuid()))
            .bind(i64::from(limit.clamp(1, MAX_INBOX_PAGE)));
        let query = match listing.kinds.as_deref() {
            None => query,
            Some([one]) => query.bind(one.as_str()),
            Some(many) => query.bind(many),
        };
        many!(query, self, Conversation)
    }
    async fn kind_counts(&mut self) -> Result<Vec<(String, u64)>, AppError> {
        let rows: Vec<(String, i64)> = sqlx::query_as("select kind_key,count(*) from conversations where workspace_id=$1 group by kind_key order by kind_key")
            .bind(self.workspace_id().as_uuid())
            .fetch_all(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "count conversations by kind"))?;
        Ok(rows
            .into_iter()
            .map(|(kind, n)| (kind, u64::try_from(n).unwrap_or(0)))
            .collect())
    }
    async fn lock_for_person(&mut self, person: PersonId) -> Result<Vec<Conversation>, AppError> {
        many!(sqlx::query_scalar(&format!("select {ROW} from conversations c where workspace_id=$1 and person_id=$2 order by id for update"))
            .bind(self.workspace_id().as_uuid()).bind(person.as_uuid()),self,Conversation)
    }
    async fn for_person(&mut self, person: PersonId) -> Result<Vec<Conversation>, AppError> {
        many!(
            sqlx::query_scalar(&format!(
                "select {ROW} from conversations c where workspace_id=$1 and person_id=$2 order by id"
            ))
            .bind(self.workspace_id().as_uuid())
            .bind(person.as_uuid()),
            self,
            Conversation
        )
    }
    async fn get(&mut self, id: ConversationId) -> Result<Option<Conversation>, AppError> {
        one!(
            sqlx::query_scalar(&format!(
                "select {ROW} from conversations c where workspace_id=$1 and id=$2"
            ))
            .bind(self.workspace_id().as_uuid())
            .bind(id.as_uuid()),
            self,
            Conversation
        )
    }
    async fn lock(&mut self, id: ConversationId) -> Result<Option<Conversation>, AppError> {
        one!(
            sqlx::query_scalar(&format!(
                "select {ROW} from conversations c where workspace_id=$1 and id=$2 for update"
            ))
            .bind(self.workspace_id().as_uuid())
            .bind(id.as_uuid()),
            self,
            Conversation
        )
    }
    async fn find(
        &mut self,
        person: PersonId,
        capability: CapabilityId,
    ) -> Result<Option<Conversation>, AppError> {
        one!(sqlx::query_scalar(&format!("select {ROW} from conversations c where workspace_id=$1 and person_id=$2 and capability_id=$3")).bind(self.workspace_id().as_uuid()).bind(person.as_uuid()).bind(capability.as_uuid()),self,Conversation)
    }
    async fn upsert_on_inbound(&mut self, row: Conversation) -> Result<Conversation, AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        let write_at = super::write_time(self).await?;
        let at = row.last_inbound_at.ok_or_else(|| {
            AppError::validation("inbound time is required", serde_json::json!({}))
        })?;
        reference(self.tx.conn(), ws, "people", row.person_id.as_uuid()).await?;
        reference(
            self.tx.conn(),
            ws,
            "capabilities",
            row.capability_id.as_uuid(),
        )
        .await?;
        let (kind, user) = match row.executor {
            Executor::Agent => ("agent", None),
            Executor::Human { user_id } => ("human", user_id.map(|u| u.as_uuid())),
        };
        sqlx::query("insert into conversations (id,workspace_id,person_id,capability_id,kind_key,state,executor_kind,executor_user_id,executor_generation,last_inbound_at,last_outbound_at,created_at,updated_at) values ($1,$2,$3,$4,$5,'ours',$6,$7,$8,$9,$10,$11,$11) on conflict (workspace_id,person_id,capability_id) do update set state='ours',snoozed_until=null,activity_revision=conversations.activity_revision+1,last_inbound_identity_id=case when conversations.last_inbound_at is null or excluded.last_inbound_at>=conversations.last_inbound_at then null else conversations.last_inbound_identity_id end,last_inbound_at=greatest(conversations.last_inbound_at,excluded.last_inbound_at)")
            .bind(row.id.as_uuid()).bind(ws.as_uuid()).bind(row.person_id.as_uuid()).bind(row.capability_id.as_uuid()).bind(&row.kind_key).bind(kind).bind(user).bind(i64::from(row.executor_generation)).bind(at).bind(row.last_outbound_at).bind(write_at)
            .execute(self.tx.conn()).await.map_err(|e| map_sqlx(e,"upsert inbound conversation"))?;
        let stored = ConversationRepo::find(self, row.person_id, row.capability_id)
            .await?
            .ok_or_else(|| AppError::internal("upserted conversation missing"))?;
        super::touch_conversation(self, stored.id).await?;
        ConversationRepo::get(self, stored.id)
            .await?
            .ok_or_else(|| AppError::internal("conversation missing"))
    }
    async fn update_state(
        &mut self,
        id: ConversationId,
        state: ConvState,
        outbound_at: Option<OffsetDateTime>,
    ) -> Result<(), AppError> {
        let (state, until) = state_columns(&state);
        changed(sqlx::query("update conversations set activity_revision=activity_revision+1,state=$3,snoozed_until=$4,last_outbound_at=coalesce($5,last_outbound_at) where workspace_id=$1 and id=$2")
            .bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(state).bind(until).bind(outbound_at).execute(self.tx.conn()).await.map_err(|e| map_sqlx(e,"set conversation state"))?)?;
        super::touch_conversation(self, id).await
    }
    async fn update_executor(
        &mut self,
        id: ConversationId,
        executor: Executor,
    ) -> Result<u32, AppError> {
        let (kind, user) = match executor {
            Executor::Agent => ("agent", None),
            Executor::Human { user_id } => ("human", user_id.map(|u| u.as_uuid())),
        };
        let generation: Option<i64>=sqlx::query_scalar("update conversations set executor_kind=$3,executor_user_id=$4,executor_generation=executor_generation+1 where workspace_id=$1 and id=$2 returning executor_generation")
            .bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(kind).bind(user).fetch_optional(self.tx.conn()).await.map_err(|e| map_sqlx(e,"set conversation executor"))?;
        super::touch_conversation(self, id).await?;
        u32::try_from(generation.ok_or_else(|| AppError::not_found("no such conversation"))?)
            .map_err(|_| AppError::internal("invalid executor generation"))
    }
    async fn list(
        &mut self,
        person: Option<PersonId>,
        limit: u32,
    ) -> Result<Vec<Conversation>, AppError> {
        many!(sqlx::query_scalar(&format!("select {ROW} from conversations c where workspace_id=$1 and ($2::uuid is null or person_id=$2) order by id limit $3"))
            .bind(self.workspace_id().as_uuid()).bind(person.map(|x|x.as_uuid())).bind(i64::from(limit.clamp(1,MAX_INBOX_PAGE))),self,Conversation)
    }
}

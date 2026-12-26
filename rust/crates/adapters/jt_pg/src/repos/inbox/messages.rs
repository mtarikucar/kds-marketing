use super::{changed, map_sqlx, reference, same_workspace};
use crate::uow::PgTenantRepos;
use async_trait::async_trait;
use jt_app::{
    error::AppError,
    ports::inbox::{LATEST_BODY_CHARS, LatestMessage, MAX_INBOX_PAGE, MessageRepo},
};
use jt_capability::CapabilityId;
use jt_inbox::{Author, ConversationId, IdentityId, Message, MessageId, MsgStatus};
#[async_trait]
impl MessageRepo for PgTenantRepos {
    async fn find_by_external_id(
        &mut self,
        capability: CapabilityId,
        external_id: &str,
    ) -> Result<Option<Message>, AppError> {
        one!(sqlx::query_scalar("select to_jsonb(m) from messages m join conversations c on (c.workspace_id,c.id)=(m.workspace_id,m.conversation_id) where m.workspace_id=$1 and c.capability_id=$2 and m.external_id=$3 order by m.at,m.id limit 1")
            .bind(self.workspace_id().as_uuid()).bind(capability.as_uuid()).bind(external_id),self,Message)
    }
    async fn echo_candidates(
        &mut self,
        conversation: ConversationId,
        body: &str,
        received_at: time::OffsetDateTime,
        uncertain: bool,
    ) -> Result<Vec<Message>, AppError> {
        many!(sqlx::query_scalar("select to_jsonb(m) from messages m where m.workspace_id=$1 and m.conversation_id=$2 and m.direction='outbound' and m.external_id is null and m.body=$3 and exists(select 1 from outbox o where o.workspace_id=m.workspace_id and o.conversation_id=m.conversation_id and o.message_id=m.id and case when o.fence_snapshot->>'send_at' ~ '^-?[0-9]{1,38}$' then (o.fence_snapshot->>'send_at')::numeric <= extract(epoch from $4::timestamptz)*1000000000 else false end and (o.state='sending' or ($5 and o.state='unknown') or (o.state='sent' and o.updated_at >= $4 - interval '5 minutes'))) order by m.at,m.id limit 2")
            .bind(self.workspace_id().as_uuid()).bind(conversation.as_uuid()).bind(body).bind(received_at).bind(uncertain),self,Message)
    }

    async fn recent(&mut self, id: ConversationId, limit: u32) -> Result<Vec<Message>, AppError> {
        many!(sqlx::query_scalar("select to_jsonb(m) from (select * from messages where workspace_id=$1 and conversation_id=$2 order by at desc,id desc limit $3) m order by at,id").bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(i64::from(limit.clamp(1,500))),self,Message)
    }

    async fn sent_since(
        &mut self,
        id: ConversationId,
        since: time::OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<Message>, AppError> {
        // The partial index `messages_conversation_latest` holds exactly these rows, newest first.
        many!(sqlx::query_scalar("select to_jsonb(m) from (select * from messages where workspace_id=$1 and conversation_id=$2 and at>=$3 and (direction='inbound' or status in ('\"sent\"'::jsonb,'\"delivered\"'::jsonb)) order by at desc,id desc limit $4) m order by at,id").bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(since).bind(i64::from(limit.clamp(1,MAX_INBOX_PAGE))),self,Message)
    }

    async fn unbound_since(
        &mut self,
        id: ConversationId,
        since: time::OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<Message>, AppError> {
        // The partial index `messages_echo_candidates` holds exactly these rows.
        many!(sqlx::query_scalar("select to_jsonb(m) from (select * from messages where workspace_id=$1 and conversation_id=$2 and direction='outbound' and external_id is null and at>=$3 order by at desc,id desc limit $4) m order by at,id").bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(since).bind(i64::from(limit.clamp(1,MAX_INBOX_PAGE))),self,Message)
    }

    async fn latest_for(
        &mut self,
        conversations: &[ConversationId],
    ) -> Result<Vec<LatestMessage>, AppError> {
        if conversations.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<uuid::Uuid> = conversations.iter().map(|c| c.as_uuid()).collect();
        let chars = i32::try_from(LATEST_BODY_CHARS).unwrap_or(i32::MAX);
        // One indexed step per conversation (`messages_conversation_latest`, newest first, holding
        // only the messages that arrived or left us, by the same predicate); an erased person's
        // conversations give nothing.
        many!(sqlx::query_scalar("select jsonb_build_object('conversation_id',m.conversation_id,'direction',m.direction,'at',m.at,'body',left(m.body,$3),'cut',char_length(m.body)>$3) from conversations c join people p on p.workspace_id=c.workspace_id and p.id=c.person_id cross join lateral (select conversation_id,direction,at,body from messages where workspace_id=c.workspace_id and conversation_id=c.id and (direction='inbound' or status in ('\"sent\"'::jsonb,'\"delivered\"'::jsonb)) order by at desc,id desc limit 1) m where c.workspace_id=$1 and c.id=any($2) and p.erased_at is null")
            .bind(self.workspace_id().as_uuid()).bind(&ids).bind(chars),self,LatestMessage)
    }

    async fn reply_waits(
        &mut self,
        from: time::OffsetDateTime,
        to: time::OffsetDateTime,
    ) -> Result<Vec<Option<i64>>, AppError> {
        // `lag` tells a turn's first message, `min … following` the answer after it; the
        // conversations a message came to in the window bound what is read.
        sqlx::query_scalar(
            "select (extract(epoch from answered - at) / 60)::bigint from ( \
             select m.direction, m.at, \
             lag(m.direction) over (partition by m.conversation_id order by m.at, m.id) as before, \
             min(m.at) filter (where m.direction = 'outbound') over (partition by \
             m.conversation_id order by m.at, m.id rows between 1 following and unbounded \
             following) as answered \
             from messages m where m.workspace_id = $1 and m.conversation_id in ( \
             select conversation_id from messages where workspace_id = $1 and at >= $2 and at < $3 \
             and direction = 'inbound') \
             and (m.direction = 'inbound' or m.status in ('\"sent\"'::jsonb, '\"delivered\"'::jsonb)) \
             ) t where direction = 'inbound' and before is distinct from 'inbound' \
             and at >= $2 and at < $3 order by at",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(from)
        .bind(to)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read how long customers waited"))
    }

    async fn person_last_at(
        &mut self,
        id: ConversationId,
    ) -> Result<Option<time::OffsetDateTime>, AppError> {
        // Walks the partial index `messages_person_latest` (same predicate) newest first; each
        // step is one lookup of the message's outbox row (`outbox_message_lookup`).
        sqlx::query_scalar(
            "select m.at from messages m where m.workspace_id=$1 and m.conversation_id=$2 \
             and (m.author ? 'human' or m.author = '\"business_app\"'::jsonb) \
             and not exists (select 1 from outbox o where o.workspace_id=m.workspace_id \
             and o.message_id=m.id and o.intent ? 'auto_reply') \
             order by m.at desc, m.id desc limit 1",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a person's latest message"))
    }

    async fn record_inbound_sender(
        &mut self,
        message: MessageId,
        sender: IdentityId,
    ) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let target: Option<(uuid::Uuid, Option<uuid::Uuid>)> = sqlx::query_as("select m.conversation_id,m.sender_identity_id from messages m join conversations c on (c.id,c.workspace_id)=(m.conversation_id,m.workspace_id) join identities i on i.workspace_id=c.workspace_id and i.person_id=c.person_id where m.workspace_id=$1 and m.id=$2 and i.id=$3 and i.active and m.direction='inbound' and (i.channel=case c.kind_key when 'sms_line' then 'phone' when 'netgsm_pbx' then 'phone' when 'netsipp_pbx' then 'phone' when 'verimor_pbx' then 'phone' when 'mailbox' then 'email' when 'whatsapp_cloud' then 'phone' when 'instagram_dm' then 'instagram_dm' when 'messenger' then 'messenger' when 'instagram' then 'instagram_commenter' when 'facebook_page' then 'facebook_commenter' else c.kind_key end or (c.kind_key='whatsapp_cloud' and i.channel='whatsapp_user'))")
            .bind(ws.as_uuid()).bind(message.as_uuid()).bind(sender.as_uuid()).fetch_optional(self.tx.conn()).await.map_err(|e|map_sqlx(e,"validate inbound sender"))?;
        let (conversation, existing) =
            target.ok_or_else(|| AppError::not_found("no matching inbound sender"))?;
        if existing.is_some_and(|id| id != sender.as_uuid()) {
            return Err(AppError::conflict("inbound sender is immutable"));
        }
        let stored = sqlx::query("update messages set sender_identity_id=$3 where workspace_id=$1 and id=$2 and (sender_identity_id is null or sender_identity_id=$3)")
            .bind(ws.as_uuid())
            .bind(message.as_uuid())
            .bind(sender.as_uuid())
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "store inbound sender"))?;
        if stored.rows_affected() != 1 {
            return Err(AppError::conflict("inbound sender is immutable"));
        }
        sqlx::query("update conversations c set last_inbound_identity_id=(select m.sender_identity_id from messages m where m.workspace_id=c.workspace_id and m.conversation_id=c.id and m.direction='inbound' and m.at=c.last_inbound_at order by m.id desc limit 1) where workspace_id=$1 and id=$2")
            .bind(ws.as_uuid()).bind(conversation).execute(self.tx.conn()).await.map_err(|e|map_sqlx(e,"bind latest inbound sender"))?;
        Ok(())
    }

    async fn get(&mut self, id: MessageId) -> Result<Option<Message>, AppError> {
        one!(
            sqlx::query_scalar(
                "select to_jsonb(m) from messages m where workspace_id=$1 and id=$2"
            )
            .bind(self.workspace_id().as_uuid())
            .bind(id.as_uuid()),
            self,
            Message
        )
    }
    async fn page(
        &mut self,
        conversation: ConversationId,
        after: Option<(time::OffsetDateTime, MessageId)>,
        limit: u32,
    ) -> Result<Vec<Message>, AppError> {
        many!(sqlx::query_scalar("select to_jsonb(m) from messages m where workspace_id=$1 and conversation_id=$2 and ($3::timestamptz is null or (at,id)>($3,$4)) order by at,id limit $5").bind(self.workspace_id().as_uuid()).bind(conversation.as_uuid()).bind(after.map(|v|v.0)).bind(after.map(|v|v.1.as_uuid())).bind(i64::from(limit.clamp(1,MAX_INBOX_PAGE))),self,Message)
    }
    async fn page_before(
        &mut self,
        conversation: ConversationId,
        before: Option<(time::OffsetDateTime, MessageId)>,
        limit: u32,
    ) -> Result<Vec<Message>, AppError> {
        many!(sqlx::query_scalar("select to_jsonb(m) from messages m where workspace_id=$1 and conversation_id=$2 and ($3::timestamptz is null or (at,id)<($3,$4)) order by at desc,id desc limit $5").bind(self.workspace_id().as_uuid()).bind(conversation.as_uuid()).bind(before.map(|v|v.0)).bind(before.map(|v|v.1.as_uuid())).bind(i64::from(limit.clamp(1,MAX_INBOX_PAGE))),self,Message)
    }
    async fn insert_if_new(&mut self, row: Message) -> Result<Option<MessageId>, AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, row.workspace_id)?;
        reference(
            self.tx.conn(),
            ws,
            "conversations",
            row.conversation_id.as_uuid(),
        )
        .await?;
        let done=sqlx::query("insert into messages select * from jsonb_populate_record(null::messages,$1) where workspace_id=$2 on conflict do nothing").bind(value!(&row)).bind(ws.as_uuid()).execute(self.tx.conn()).await.map_err(|e|map_sqlx(e,"insert message"))?;
        if done.rows_affected() == 1 {
            super::touch_conversation(self, row.conversation_id).await?;
            return Ok(Some(row.id));
        }
        let replay: bool=sqlx::query_scalar("select exists(select 1 from messages where workspace_id=$1 and conversation_id=$2 and external_id=$3)").bind(ws.as_uuid()).bind(row.conversation_id.as_uuid()).bind(row.external_id).fetch_one(self.tx.conn()).await.map_err(|e|map_sqlx(e,"find duplicate message"))?;
        if replay {
            Ok(None)
        } else {
            Err(AppError::conflict("message id is already taken"))
        }
    }
    async fn list(&mut self, id: ConversationId, limit: u32) -> Result<Vec<Message>, AppError> {
        many!(sqlx::query_scalar("select to_jsonb(m) from messages m where workspace_id=$1 and conversation_id=$2 order by at,id limit $3").bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(i64::from(limit.clamp(1,MAX_INBOX_PAGE))),self,Message)
    }
    async fn set_status(
        &mut self,
        id: MessageId,
        status: MsgStatus,
        external_id: Option<String>,
        cost_minor: Option<i64>,
    ) -> Result<(), AppError> {
        let parent: Option<uuid::Uuid> = sqlx::query_scalar(
            "select conversation_id from messages where workspace_id=$1 and id=$2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "message parent"))?;
        changed(sqlx::query("update messages set status=$3,external_id=coalesce($4,external_id),cost_minor=coalesce($5,cost_minor) where workspace_id=$1 and id=$2")
            .bind(self.workspace_id().as_uuid()).bind(id.as_uuid()).bind(value!(status)).bind(external_id).bind(cost_minor).execute(self.tx.conn()).await.map_err(|e|map_sqlx(e,"set message status"))?)?;
        if let Some(parent) = parent {
            super::touch_conversation(self, parent.into()).await?;
        }
        Ok(())
    }
    async fn revise_queued(
        &mut self,
        id: MessageId,
        author: Author,
        body: &str,
    ) -> Result<(), AppError> {
        let parent: Option<uuid::Uuid> = sqlx::query_scalar(
            "update messages set author=$3,body=$4 where workspace_id=$1 and id=$2 \
             and direction='outbound' and status=$5 returning conversation_id",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .bind(value!(author))
        .bind(body)
        .bind(value!(MsgStatus::Queued))
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "revise queued message"))?;
        let parent = parent.ok_or_else(|| AppError::not_found("no such queued message"))?;
        super::touch_conversation(self, parent.into()).await
    }
    async fn fill_blank_body(&mut self, id: MessageId, body: &str) -> Result<bool, AppError> {
        let done = sqlx::query(
            "update messages set body=$3 where workspace_id=$1 and id=$2 and body ~ '^\\s*$'",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .bind(body)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "fill a blank message body"))?;
        Ok(done.rows_affected() == 1)
    }
    async fn replace_body(
        &mut self,
        id: MessageId,
        expected: &str,
        body: &str,
    ) -> Result<bool, AppError> {
        let done = sqlx::query(
            "update messages set body=$4 where workspace_id=$1 and id=$2 and body=$3 \
             and external_id is not null",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .bind(expected)
        .bind(body)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "replace a message body"))?;
        Ok(done.rows_affected() == 1)
    }
    async fn delete_body(&mut self, id: MessageId, deleted: &str) -> Result<bool, AppError> {
        let done = sqlx::query(
            "update messages set body=$3 where workspace_id=$1 and id=$2 and body<>$3 \
             and external_id is not null",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .bind(deleted)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "delete a message body"))?;
        Ok(done.rows_affected() == 1)
    }
}

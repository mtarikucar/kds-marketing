//! Complaints, crises, hand jobs, outside comments and looks (`ports::community`, migration
//! `0088_community`).
use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::community::{CommunityRecord, CommunityRepo, RecordKind, Regular, Wait};
use jt_inbox::{ConversationId, PersonId};
use time::OffsetDateTime;
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgTenantRepos;

/// The messaging and social kinds a regular customer is counted on: not a mailbox or a line,
/// where a newsletter or a carrier writes every day.
const SOCIAL_KINDS: &[&str] = &[
    "instagram",
    "facebook_page",
    "instagram_dm",
    "messenger",
    "whatsapp_cloud",
    "tiktok_dm",
    "telegram",
];

fn row(value: serde_json::Value) -> Result<CommunityRecord, AppError> {
    serde_json::from_value(value).map_err(|_| AppError::internal("invalid stored community record"))
}

fn data(rec: &CommunityRecord) -> Result<serde_json::Value, AppError> {
    serde_json::to_value(&rec.data)
        .map_err(|_| AppError::internal("cannot encode a community record"))
}

#[async_trait]
impl CommunityRepo for PgTenantRepos {
    async fn insert(&mut self, rec: &CommunityRecord) -> Result<bool, AppError> {
        let done = sqlx::query(
            "insert into community_records (workspace_id,id,kind,key,person_id,conversation_id,\
             data,opened_at,due_at,closed_at,updated_at) \
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
             on conflict (workspace_id,kind,key) where key is not null do nothing",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(rec.id)
        .bind(rec.kind.key())
        .bind(&rec.key)
        .bind(rec.person_id.map(|p| p.as_uuid()))
        .bind(rec.conversation_id.map(|c| c.as_uuid()))
        .bind(data(rec)?)
        .bind(rec.opened_at)
        .bind(rec.due_at)
        .bind(rec.closed_at)
        .bind(rec.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert community record"))?;
        Ok(done.rows_affected() == 1)
    }
    async fn lock(&mut self, id: Uuid) -> Result<Option<CommunityRecord>, AppError> {
        let found: Option<serde_json::Value> = sqlx::query_scalar(
            "select to_jsonb(c) from community_records c where workspace_id=$1 and id=$2 \
             for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock community record"))?;
        found.map(row).transpose()
    }
    async fn by_key(
        &mut self,
        kind: RecordKind,
        key: &str,
    ) -> Result<Option<CommunityRecord>, AppError> {
        let found: Option<serde_json::Value> = sqlx::query_scalar(
            "select to_jsonb(c) from community_records c where workspace_id=$1 and kind=$2 \
             and key=$3",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(kind.key())
        .bind(key)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find community record"))?;
        found.map(row).transpose()
    }
    async fn update(&mut self, rec: &CommunityRecord) -> Result<(), AppError> {
        let done = sqlx::query(
            "update community_records set data=$3,due_at=$4,closed_at=$5,updated_at=$6 \
             where workspace_id=$1 and id=$2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(rec.id)
        .bind(data(rec)?)
        .bind(rec.due_at)
        .bind(rec.closed_at)
        .bind(rec.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "update community record"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such record"));
        }
        Ok(())
    }
    async fn list(
        &mut self,
        kind: RecordKind,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<CommunityRecord>, AppError> {
        let rows: Vec<serde_json::Value> = sqlx::query_scalar(
            "select to_jsonb(c) from community_records c where workspace_id=$1 and kind=$2 \
             and ((closed_at is null and kind<>'check') or opened_at>=$3 or closed_at>=$3) \
             order by opened_at desc,id desc limit $4",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(kind.key())
        .bind(since)
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list community records"))?;
        rows.into_iter().map(row).collect()
    }
    async fn waits(&mut self, since: OffsetDateTime) -> Result<Vec<Wait>, AppError> {
        // Read from a month earlier, so a wait that began before `since` is not taken for new.
        let rows: Vec<(Uuid, String, OffsetDateTime, Option<OffsetDateTime>)> = sqlx::query_as(
            "with m as (select conversation_id,direction,at,id,\
                 lag(direction) over w as before \
                 from messages where workspace_id=$1 and at>=$2::timestamptz-interval '30 days' \
                 window w as (partition by conversation_id order by at,id)) \
             select c.id,c.kind_key,m.at,\
                 (select min(o.at) from messages o where o.workspace_id=$1 \
                  and o.conversation_id=m.conversation_id and o.direction='outbound' \
                  and o.at>=m.at) \
             from m join conversations c on c.workspace_id=$1 and c.id=m.conversation_id \
             where m.direction='inbound' and m.before is distinct from 'inbound' and m.at>=$2 \
             order by m.at,m.id limit 5000",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read response waits"))?;
        Ok(rows
            .into_iter()
            .map(|(conversation, kind_key, asked_at, answered_at)| Wait {
                conversation_id: ConversationId::from(conversation),
                kind_key,
                asked_at,
                answered_at,
            })
            .collect())
    }
    async fn regulars(
        &mut self,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<Regular>, AppError> {
        let rows: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(
            "select p.id,p.display_name,count(distinct (m.at at time zone 'UTC')::date) as days,\
                 count(*) as messages \
             from messages m join conversations c on c.workspace_id=$1 and c.id=m.conversation_id \
             join people p on p.workspace_id=$1 and p.id=c.person_id \
             where m.workspace_id=$1 and m.direction='inbound' and m.at>=$2 \
                 and c.kind_key=any($3) and p.erased_at is null \
             group by p.id,p.display_name having count(*)>1 \
             order by days desc,messages desc,p.id limit $4",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .bind(SOCIAL_KINDS)
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read regular customers"))?;
        Ok(rows
            .into_iter()
            .map(|(id, name, days, messages)| Regular {
                person_id: PersonId::from(id),
                name,
                days: u32::try_from(days).unwrap_or(u32::MAX),
                messages: u32::try_from(messages).unwrap_or(u32::MAX),
            })
            .collect())
    }
}

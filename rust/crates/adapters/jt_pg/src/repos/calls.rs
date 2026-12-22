//! `call_sessions`, `call_turns`, `call_commands` and the `calls` column of
//! `workspace_policies` (migration `0015_voice_calls`), and `call_bridge_events`
//! (`0016_voice_bridge`). A session is stored whole in `data` (the domain's encoding) beside the
//! columns its reads filter on, which every write keeps in step. A turn keeps its text in its own
//! column (the person-erasure flow empties it) and its kind and measurements in `data`. A command
//! keeps the domain's encoding in `payload` and is handed out in its queue order (`seq`).
//! `workspaces_with_live_agent_calls` is the one platform-wide read.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::calls::{
    CallCommandId, CallFact, CallFilter, CallId, CallPolicy, CallRecording, CallRepo, CallSession,
    Command, InboundCall, ItemState, MAX_CALL_PAGE, QueueCount, QueueItem, QueueItemId,
    QueuedCommand, Speaker, Turn, TurnKind, Worker,
};
use jt_app::ports::studio::FileId;
use jt_capability::CapabilityId;
use jt_inbox::PersonId;
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_sqlx, same_workspace};
use crate::tx::PlatformTx;
use crate::uow::PgTenantRepos;

/// The longest turn text the table keeps.
const MAX_TURN_TEXT: usize = 2000;

fn encode<T: serde::Serialize>(value: &T) -> Result<Value, AppError> {
    serde_json::to_value(value).map_err(|_| AppError::internal("cannot encode a call record"))
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, AppError> {
    serde_json::from_value(value).map_err(|_| AppError::internal("invalid stored call record"))
}

/// The stored name of an enum the domain serialises as a string.
fn key<T: serde::Serialize>(value: &T) -> Result<String, AppError> {
    encode(value)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| AppError::internal("a call field is not a name"))
}

fn speaker(kind: &TurnKind) -> &'static str {
    match kind {
        TurnKind::Utterance | TurnKind::Dtmf => "counterpart",
        TurnKind::Say { by: Speaker::Agent } => "agent",
        // The column's check knows no rep (a transcript written after a rep's call): the turn's
        // data says who spoke.
        TurnKind::Say { by: Speaker::Rep } => "",
        TurnKind::Say {
            by: Speaker::Script,
        }
        | TurnKind::Holding
        | TurnKind::Fallback => "script",
        TurnKind::Event { .. } => "",
    }
}

#[async_trait]
impl CallRepo for PgTenantRepos {
    async fn insert(&mut self, session: CallSession, at: OffsetDateTime) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, session.workspace_id)?;
        let done = sqlx::query(
            "insert into call_sessions (workspace_id, id, capability_id, person_id, journey_id, \
             direction, purpose, mode, state, counterpart_e164, bridge_call_id, pbx_unique_id, \
             crm_id, agent_connection_id, started_at, ended_at, end_cause, outcome, data, \
             created_at, updated_at) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, \
             $13, $14, $15, $16, $17, $18, $19, $20, $20) on conflict do nothing",
        )
        .bind(ws.as_uuid())
        .bind(session.id.as_uuid())
        .bind(session.capability_id.as_uuid())
        .bind(session.person_id.map(|p| p.as_uuid()))
        .bind(session.journey_id.map(|j| j.as_uuid()))
        .bind(key(&session.direction)?)
        .bind(key(&session.purpose)?)
        .bind(session.mode.key())
        .bind(session.state.key())
        .bind(&session.counterpart_e164)
        .bind(&session.bridge_call_id)
        .bind(&session.pbx_unique_id)
        .bind(&session.crm_id)
        .bind(session.agent_connection_id.map(|c| c.as_uuid()))
        .bind(session.started_at)
        .bind(session.ended_at)
        .bind(session.end_cause.as_ref().map(|c| c.key()))
        .bind(session.outcome.map(|o| o.key()))
        .bind(encode(&session)?)
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert call session"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict(
                "the call id or its provider id is already taken",
            ));
        }
        Ok(())
    }

    async fn get(&mut self, id: CallId) -> Result<Option<CallSession>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_sessions where workspace_id = $1 and id = $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read call session"))?;
        row.map(decode).transpose()
    }

    async fn lock(&mut self, id: CallId) -> Result<Option<CallSession>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_sessions where workspace_id = $1 and id = $2 for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock call session"))?;
        row.map(decode).transpose()
    }

    async fn lock_by_crm_id(&mut self, crm_id: &str) -> Result<Option<CallSession>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_sessions where workspace_id = $1 and crm_id = $2 for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(crm_id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock call session by crm id"))?;
        row.map(decode).transpose()
    }

    async fn lock_by_pbx_id(&mut self, unique_id: &str) -> Result<Option<CallSession>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_sessions where workspace_id = $1 and pbx_unique_id = $2 \
             order by started_at desc limit 1 for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(unique_id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock call session by pbx id"))?;
        row.map(decode).transpose()
    }

    async fn lock_by_bridge_id(
        &mut self,
        bridge_call_id: &str,
    ) -> Result<Option<CallSession>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_sessions where workspace_id = $1 and bridge_call_id = $2 \
             for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(bridge_call_id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock call session by bridge id"))?;
        row.map(decode).transpose()
    }

    async fn update(&mut self, session: CallSession, at: OffsetDateTime) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, session.workspace_id)?;
        let done = sqlx::query(
            "update call_sessions set person_id = $3, journey_id = $4, state = $5, \
             counterpart_e164 = $6, bridge_call_id = $7, pbx_unique_id = $8, crm_id = $9, \
             ended_at = $10, end_cause = $11, outcome = $12, data = $13, updated_at = $14 \
             where workspace_id = $1 and id = $2",
        )
        .bind(ws.as_uuid())
        .bind(session.id.as_uuid())
        .bind(session.person_id.map(|p| p.as_uuid()))
        .bind(session.journey_id.map(|j| j.as_uuid()))
        .bind(session.state.key())
        .bind(&session.counterpart_e164)
        .bind(&session.bridge_call_id)
        .bind(&session.pbx_unique_id)
        .bind(&session.crm_id)
        .bind(session.ended_at)
        .bind(session.end_cause.as_ref().map(|c| c.key()))
        .bind(session.outcome.map(|o| o.key()))
        .bind(encode(&session)?)
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "update call session"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such call"));
        }
        Ok(())
    }

    async fn list(&mut self, filter: CallFilter) -> Result<Vec<CallSession>, AppError> {
        let state = filter.state.map(|s| s.key());
        let direction = filter.direction.map(|d| key(&d)).transpose()?;
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from call_sessions where workspace_id = $1 \
             and ($2::uuid is null or person_id = $2) and ($3::text is null or state = $3) \
             and ($4::text is null or direction = $4) \
             and ($5::timestamptz is null or started_at >= $5) \
             and ($6::timestamptz is null or (started_at, id) < ($6, $7)) \
             order by started_at desc, id desc limit $8",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(filter.person_id.map(|p| p.as_uuid()))
        .bind(state)
        .bind(direction)
        .bind(filter.since)
        .bind(filter.before.map(|(at, _)| at))
        .bind(filter.before.map(|(_, id)| id.as_uuid()))
        .bind(i64::from(filter.limit.clamp(1, MAX_CALL_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list call sessions"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn facts(
        &mut self,
        from: OffsetDateTime,
        to: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<CallFact>, AppError> {
        // The heavy parts (up to 200 turn traces a call) stay in the database.
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data - '{metrics,plan,clock,phrases,fields,summary}'::text[] \
             from call_sessions where workspace_id = $1 and started_at >= $2 and started_at < $3 \
             order by started_at desc, id desc limit $4",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(from)
        .bind(to)
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read call facts"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn reviewed(
        &mut self,
        worker: &str,
        since: OffsetDateTime,
    ) -> Result<Vec<CallFact>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data - '{metrics,plan,clock,phrases,fields,summary}'::text[] \
             from call_sessions where workspace_id = $1 and started_at >= $2 \
             and data->'review'->>'worker' = $3 order by started_at desc, id desc limit 20",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .bind(worker)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read reviewed calls"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn count_started(
        &mut self,
        capability: CapabilityId,
        from: OffsetDateTime,
        to: OffsetDateTime,
        except: Option<CallId>,
    ) -> Result<u32, AppError> {
        let n: i64 = sqlx::query_scalar(
            "select count(*) from call_sessions where workspace_id = $1 and capability_id = $2 \
             and direction = 'outbound' and started_at >= $3 and started_at < $4 \
             and end_cause is distinct from 'refused' and ($5::uuid is null or id <> $5)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(capability.as_uuid())
        .bind(from)
        .bind(to)
        .bind(except.map(|c| c.as_uuid()))
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count calls"))?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    async fn extension_busy(
        &mut self,
        rep_extension: &str,
        except: Option<CallId>,
    ) -> Result<bool, AppError> {
        sqlx::query_scalar(
            "select exists (select 1 from call_sessions where workspace_id = $1 and mode = 'human' \
             and state <> 'ended' and data -> 'mode' ->> 'rep_extension' = $2 \
             and ($3::uuid is null or id <> $3))",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(rep_extension)
        .bind(except.map(|c| c.as_uuid()))
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read a busy extension"))
    }

    async fn inbound_since(
        &mut self,
        person: PersonId,
        since: OffsetDateTime,
    ) -> Result<bool, AppError> {
        sqlx::query_scalar(
            "select exists (select 1 from call_sessions where workspace_id = $1 and person_id = $2 \
             and direction = 'inbound' and started_at >= $3)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(person.as_uuid())
        .bind(since)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read inbound calls"))
    }

    async fn live(&mut self) -> Result<Vec<CallSession>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from call_sessions where workspace_id = $1              and state not in ('planned', 'ended') order by started_at, id limit $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(i64::from(MAX_CALL_PAGE))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list live call sessions"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn append_turns(&mut self, call: CallId, turns: Vec<Turn>) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let known: bool = sqlx::query_scalar(
            "select exists (select 1 from call_sessions where workspace_id = $1 and id = $2)",
        )
        .bind(ws.as_uuid())
        .bind(call.as_uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read call session"))?;
        if !known {
            return Err(AppError::not_found("no such call"));
        }
        for turn in turns {
            let mut data = encode(&turn)?;
            if let Some(fields) = data.as_object_mut() {
                for k in ["seq", "at", "text"] {
                    fields.remove(k);
                }
            }
            let text: String = turn.text.chars().take(MAX_TURN_TEXT).collect();
            let done = sqlx::query(
                "insert into call_turns (workspace_id, call_id, seq, at, kind, speaker, text, data) \
                 values ($1, $2, $3, $4, $5, $6, $7, $8) on conflict do nothing",
            )
            .bind(ws.as_uuid())
            .bind(call.as_uuid())
            .bind(i32::try_from(turn.seq).map_err(|_| AppError::internal("turn number overflow"))?)
            .bind(turn.at)
            .bind(turn.kind.key())
            .bind(speaker(&turn.kind))
            .bind(text)
            .bind(data)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "append call turn"))?;
            if done.rows_affected() == 0 {
                return Err(AppError::conflict("the turn number is already taken"));
            }
        }
        Ok(())
    }

    async fn mark_interrupted(
        &mut self,
        call: CallId,
        seq: u32,
        at_char: u32,
    ) -> Result<bool, AppError> {
        let done = sqlx::query(
            "update call_turns set data = jsonb_set(data, '{meta}',              coalesce(data -> 'meta', '{}'::jsonb) || jsonb_build_object('interrupted_at_char', $4::bigint))              where workspace_id = $1 and call_id = $2 and seq = $3",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(call.as_uuid())
        .bind(i32::try_from(seq).unwrap_or(i32::MAX))
        .bind(i64::from(at_char))
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "mark call turn interrupted"))?;
        Ok(done.rows_affected() == 1)
    }

    async fn turns(
        &mut self,
        call: CallId,
        after_seq: Option<u32>,
        limit: u32,
    ) -> Result<Vec<Turn>, AppError> {
        let rows: Vec<(i32, OffsetDateTime, String, Value)> = sqlx::query_as(
            "select seq, at, text, data from call_turns where workspace_id = $1 and call_id = $2 \
             and ($3::int is null or seq > $3) order by seq limit $4",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(call.as_uuid())
        .bind(after_seq.map(|s| i32::try_from(s).unwrap_or(i32::MAX)))
        .bind(i64::from(limit.clamp(1, MAX_CALL_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list call turns"))?;
        rows.into_iter()
            .map(|(seq, at, text, mut data)| {
                data["seq"] = json!(seq);
                data["at"] = json!(
                    at.format(&time::format_description::well_known::Rfc3339)
                        .map_err(|_| AppError::internal("unformattable turn time"))?
                );
                data["text"] = json!(text);
                decode(data)
            })
            .collect()
    }

    async fn enqueue_commands(
        &mut self,
        call: CallId,
        commands: Vec<(CallCommandId, Command)>,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let ws = self.workspace_id();
        let known: bool = sqlx::query_scalar(
            "select exists (select 1 from call_sessions where workspace_id = $1 and id = $2)",
        )
        .bind(ws.as_uuid())
        .bind(call.as_uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read call session"))?;
        if !known {
            return Err(AppError::not_found("no such call"));
        }
        for (id, command) in commands {
            let payload = encode(&command)?;
            let kind = payload
                .get("kind")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::internal("a call command has no kind"))?
                .to_owned();
            let done = sqlx::query(
                "insert into call_commands (workspace_id, id, call_id, kind, payload, created_at) \
                 values ($1, $2, $3, $4, $5, $6) on conflict do nothing",
            )
            .bind(ws.as_uuid())
            .bind(id.as_uuid())
            .bind(call.as_uuid())
            .bind(kind)
            .bind(payload)
            .bind(at)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "queue call command"))?;
            if done.rows_affected() == 0 {
                return Err(AppError::conflict("the command id is already taken"));
            }
        }
        Ok(())
    }

    async fn take_commands(
        &mut self,
        capability: CapabilityId,
        now: OffsetDateTime,
        stale_before: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<QueuedCommand>, AppError> {
        // The pick is a materialized CTE so that it runs once. Joined to the update as a
        // subquery, Postgres may run it again while updating; a new run passes over the rows
        // this statement already updated (locking skips them) and picks further ones, so more
        // than `limit` commands were taken. A dial is acknowledged as it is taken: it is handed out
        // at most once (the port's contract).
        let mut rows: Vec<(i64, Uuid, Uuid, Value, Option<String>)> = sqlx::query_as(
            "with picked as materialized (select q.id, s.bridge_call_id from call_commands q \
             join call_sessions s on s.workspace_id = q.workspace_id and s.id = q.call_id \
             where q.workspace_id = $1 and s.capability_id = $2 and q.acked_at is null \
             and (q.taken_at is null or q.taken_at < $4) \
             order by q.seq limit $5 for update of q skip locked) \
             update call_commands c set taken_at = $3,              acked_at = case when c.kind = 'dial' then $3 else c.acked_at end from picked \
             where c.workspace_id = $1 and c.id = picked.id \
             returning c.seq, c.id, c.call_id, c.payload, picked.bridge_call_id",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(capability.as_uuid())
        .bind(now)
        .bind(stale_before)
        .bind(i64::from(limit.clamp(1, MAX_CALL_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "take call commands"))?;
        rows.sort_by_key(|(seq, ..)| *seq);
        rows.into_iter()
            .map(|(_, id, call_id, payload, bridge_call_id)| {
                Ok(QueuedCommand {
                    id: CallCommandId(id),
                    call_id: CallId(call_id),
                    bridge_call_id,
                    command: decode(payload)?,
                })
            })
            .collect()
    }

    async fn ack_command(
        &mut self,
        capability: CapabilityId,
        id: CallCommandId,
        at: OffsetDateTime,
    ) -> Result<bool, AppError> {
        let done = sqlx::query(
            "update call_commands c set acked_at = $4 from call_sessions s \
             where c.workspace_id = $1 and c.id = $3 and c.acked_at is null \
             and s.workspace_id = c.workspace_id and s.id = c.call_id and s.capability_id = $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(capability.as_uuid())
        .bind(id.as_uuid())
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "acknowledge call command"))?;
        Ok(done.rows_affected() == 1)
    }

    async fn purge_commands(&mut self, before: OffsetDateTime) -> Result<u64, AppError> {
        let done =
            sqlx::query("delete from call_commands where workspace_id = $1 and created_at < $2")
                .bind(self.workspace_id().as_uuid())
                .bind(before)
                .execute(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "purge call commands"))?;
        Ok(done.rows_affected())
    }

    async fn note_bridge_event(
        &mut self,
        capability: CapabilityId,
        bridge_call_id: &str,
        bridge_seq: u32,
        kind: &str,
        at: OffsetDateTime,
    ) -> Result<bool, AppError> {
        let done = sqlx::query(
            "insert into call_bridge_events (workspace_id, bridge_call_id, bridge_seq, \
             capability_id, kind, received_at) values ($1, $2, $3, $4, $5, $6) \
             on conflict do nothing",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(bridge_call_id)
        .bind(i64::from(bridge_seq))
        .bind(capability.as_uuid())
        .bind(kind)
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "note bridge event"))?;
        Ok(done.rows_affected() == 1)
    }

    async fn policy(&mut self) -> Result<CallPolicy, AppError> {
        let ws = self.workspace_id();
        // The same lock as `WorkspacePolicyRepo::get`: policy edits take turns.
        sqlx::query(
            "select pg_advisory_xact_lock(hashtextextended('workspace-policy:' || $1::uuid::text, 0))",
        )
        .bind(ws.as_uuid())
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock workspace policies"))?;
        let row: Option<Value> =
            sqlx::query_scalar("select calls from workspace_policies where workspace_id = $1")
                .bind(ws.as_uuid())
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read call policy"))?;
        match row {
            None => Ok(CallPolicy::default()),
            Some(value) => decode(value),
        }
    }

    async fn set_policy(&mut self, policy: CallPolicy, at: OffsetDateTime) -> Result<(), AppError> {
        sqlx::query(
            "insert into workspace_policies (workspace_id, updated_at, calls) values ($1, $2, $3) \
             on conflict (workspace_id) do update set calls = excluded.calls, \
             updated_at = excluded.updated_at",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(at)
        .bind(encode(&policy)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "store call policy"))?;
        Ok(())
    }

    async fn queue_put(&mut self, item: QueueItem, at: OffsetDateTime) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, item.workspace_id)?;
        sqlx::query(
            "insert into call_queue_items (workspace_id, id, queue, person_id, state, due_at, \
             priority, taken_until, data, created_at, updated_at) \
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             on conflict (workspace_id, id) do update set queue = excluded.queue, \
             state = excluded.state, due_at = excluded.due_at, priority = excluded.priority, \
             taken_until = excluded.taken_until, data = excluded.data, \
             updated_at = excluded.updated_at",
        )
        .bind(ws.as_uuid())
        .bind(item.id.0)
        .bind(&item.queue)
        .bind(item.person_id.as_uuid())
        .bind(item.state.key())
        .bind(item.due_at)
        .bind(i16::from(item.priority))
        .bind(item.taken_until)
        .bind(encode(&item)?)
        .bind(item.created_at)
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "store call queue item"))?;
        Ok(())
    }

    async fn queue_lock(&mut self, id: QueueItemId) -> Result<Option<QueueItem>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_queue_items where workspace_id = $1 and id = $2 for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id.0)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock call queue item"))?;
        row.map(decode).transpose()
    }

    async fn queue_has_open(&mut self, queue: &str, person: PersonId) -> Result<bool, AppError> {
        sqlx::query_scalar(
            "select exists (select 1 from call_queue_items where workspace_id = $1 and queue = $2 \
             and person_id = $3 and state in ('waiting', 'taken'))",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(queue)
        .bind(person.as_uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read call queue items"))
    }

    async fn queue_list(
        &mut self,
        queue: Option<&str>,
        state: Option<ItemState>,
        limit: u32,
    ) -> Result<Vec<QueueItem>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from call_queue_items where workspace_id = $1 \
             and ($2::text is null or queue = $2) and ($3::text is null or state = $3) \
             order by due_at, id limit $4",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(queue)
        .bind(state.map(ItemState::key))
        .bind(i64::from(limit.clamp(1, MAX_CALL_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list call queue items"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn queue_counts(&mut self, now: OffsetDateTime) -> Result<Vec<QueueCount>, AppError> {
        let rows: Vec<(String, i64, i64, i64, i64, i64, Option<OffsetDateTime>)> = sqlx::query_as(
            "select queue, \
             count(*) filter (where (state = 'waiting' and due_at <= $2) \
                              or (state = 'taken' and taken_until <= $2)), \
             count(*) filter (where state = 'waiting' and due_at > $2), \
             count(*) filter (where state = 'taken' and (taken_until is null or taken_until > $2)), \
             count(*) filter (where state = 'done'), \
             count(*) filter (where state = 'dropped'), \
             min(case when state = 'waiting' then due_at else taken_until end) \
                 filter (where (state = 'waiting' and due_at <= $2) \
                         or (state = 'taken' and taken_until <= $2)) \
             from call_queue_items where workspace_id = $1 group by queue order by queue",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(now)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count call queue items"))?;
        let n = |v: i64| u32::try_from(v).unwrap_or(u32::MAX);
        Ok(rows
            .into_iter()
            .map(
                |(queue, due, later, taken, done, dropped, due_since)| QueueCount {
                    queue,
                    due: n(due),
                    due_since,
                    later: n(later),
                    taken: n(taken),
                    done: n(done),
                    dropped: n(dropped),
                },
            )
            .collect())
    }

    async fn queue_next(
        &mut self,
        queues: &[String],
        worker: &str,
        now: OffsetDateTime,
    ) -> Result<Option<QueueItem>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_queue_items where workspace_id = $1 and queue = any($2) \
             and ((state = 'waiting' and due_at <= $3) or (state = 'taken' and taken_until <= $3)) \
             and coalesce(data->>'assigned_to', $4) = $4 \
             order by priority desc, due_at, id limit 1 for update skip locked",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(queues)
        .bind(now)
        .bind(worker)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "take call queue item"))?;
        row.map(decode).transpose()
    }

    async fn worker(&mut self, key: &str) -> Result<Option<Worker>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_workers where workspace_id = $1 and key = $2 for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(key)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read call worker"))?;
        row.map(decode).transpose()
    }

    async fn worker_put(&mut self, worker: Worker, at: OffsetDateTime) -> Result<(), AppError> {
        sqlx::query(
            "insert into call_workers (workspace_id, key, data, updated_at) values ($1, $2, $3, $4) \
             on conflict (workspace_id, key) do update set data = excluded.data, \
             updated_at = excluded.updated_at",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(&worker.key)
        .bind(encode(&worker)?)
        .bind(at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "store call worker"))?;
        Ok(())
    }

    async fn workers(&mut self) -> Result<Vec<Worker>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from call_workers where workspace_id = $1 order by key limit $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(i64::from(MAX_CALL_PAGE))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list call workers"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn inbound_put(&mut self, call: InboundCall) -> Result<(), AppError> {
        let ws = self.workspace_id();
        same_workspace(ws, call.workspace_id)?;
        sqlx::query(
            "insert into call_inbound (workspace_id, id, at, call_ref, person_id, reason, target, \
             data) values ($1, $2, $3, $4, $5, $6, $7, $8) \
             on conflict (workspace_id, id) do update set at = excluded.at, \
             person_id = excluded.person_id, reason = excluded.reason, target = excluded.target, \
             data = excluded.data",
        )
        .bind(ws.as_uuid())
        .bind(call.id)
        .bind(call.at)
        .bind(&call.call_ref)
        .bind(call.person_id.map(|p| p.as_uuid()))
        .bind(call.reason.key())
        .bind(call.to.kind())
        .bind(encode(&call)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "store inbound call"))?;
        Ok(())
    }

    async fn inbound_by_ref(&mut self, call_ref: &str) -> Result<Option<InboundCall>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from call_inbound where workspace_id = $1 and call_ref = $2 for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(call_ref)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read inbound call"))?;
        row.map(decode).transpose()
    }

    async fn inbound_list(&mut self, limit: u32) -> Result<Vec<InboundCall>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from call_inbound where workspace_id = $1 order by at desc, id limit $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(i64::from(limit.clamp(1, MAX_CALL_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list inbound calls"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn inbound_between(
        &mut self,
        from: OffsetDateTime,
        to: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<InboundCall>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from call_inbound where workspace_id = $1 and at >= $2 and at < $3 \
             order by at desc, id limit $4",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(from)
        .bind(to)
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read inbound calls"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn recording_put(&mut self, recording: CallRecording) -> Result<(), AppError> {
        sqlx::query(
            "insert into call_recordings (workspace_id, call_id, file_id, mime, size_bytes, \
             sha256, created_at, expires_at) values ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(recording.call.as_uuid())
        .bind(recording.file.0)
        .bind(&recording.mime)
        .bind(i64::try_from(recording.size_bytes).unwrap_or(i64::MAX))
        .bind(&recording.sha256)
        .bind(recording.created_at)
        .bind(recording.expires_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "store call recording"))?;
        Ok(())
    }

    async fn recording(&mut self, call: CallId) -> Result<Option<CallRecording>, AppError> {
        let row: Option<RecordingRow> = sqlx::query_as(&format!(
            "select {RECORDING_COLUMNS} from call_recordings where workspace_id = $1 and call_id = $2"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(call.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read call recording"))?;
        Ok(row.map(recording_of))
    }

    async fn recorded(&mut self, calls: &[CallId]) -> Result<Vec<CallId>, AppError> {
        let ids: Vec<Uuid> = calls.iter().map(|c| c.as_uuid()).collect();
        let rows: Vec<Uuid> = sqlx::query_scalar(
            "select call_id from call_recordings where workspace_id = $1 and call_id = any($2)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(&ids)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read recorded calls"))?;
        Ok(rows.into_iter().map(CallId).collect())
    }

    async fn recordings_kept(&mut self, files: &[FileId]) -> Result<Vec<FileId>, AppError> {
        let ids: Vec<Uuid> = files.iter().map(|f| f.0).collect();
        let rows: Vec<Uuid> = sqlx::query_scalar(
            "select file_id from call_recordings where workspace_id = $1 and file_id = any($2)",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(&ids)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read kept call recordings"))?;
        Ok(rows.into_iter().map(FileId).collect())
    }

    async fn recordings_due(
        &mut self,
        now: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<CallRecording>, AppError> {
        let rows: Vec<RecordingRow> = sqlx::query_as(&format!(
            "select {RECORDING_COLUMNS} from call_recordings where workspace_id = $1 \
             and expires_at <= $2 order by expires_at, call_id limit $3"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(now)
        .bind(i64::from(limit.clamp(1, MAX_CALL_PAGE)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read due call recordings"))?;
        Ok(rows.into_iter().map(recording_of).collect())
    }

    async fn recording_delete(&mut self, call: CallId) -> Result<bool, AppError> {
        let done =
            sqlx::query("delete from call_recordings where workspace_id = $1 and call_id = $2")
                .bind(self.workspace_id().as_uuid())
                .bind(call.as_uuid())
                .execute(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "delete call recording"))?;
        Ok(done.rows_affected() > 0)
    }
}

const RECORDING_COLUMNS: &str =
    "call_id, file_id, mime, size_bytes, sha256, created_at, expires_at";

type RecordingRow = (
    Uuid,
    Uuid,
    String,
    i64,
    String,
    OffsetDateTime,
    OffsetDateTime,
);

fn recording_of(row: RecordingRow) -> CallRecording {
    CallRecording {
        call: CallId(row.0),
        file: FileId(row.1),
        mime: row.2,
        size_bytes: u64::try_from(row.3).unwrap_or(0),
        sha256: row.4,
        created_at: row.5,
        expires_at: row.6,
    }
}

/// The workspaces with an agent-driven call on the line, in id order (see
/// `PlatformRepos::workspaces_with_live_agent_calls`).
pub(crate) async fn workspaces_with_live_agent_calls(
    tx: &mut PlatformTx<'_>,
) -> Result<Vec<WorkspaceId>, AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        // archtest: platform-wide
        "select distinct s.workspace_id from call_sessions s where s.mode = 'agent'          and s.state not in ('planned', 'ended') order by s.workspace_id",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "list workspaces with a live agent call"))?;
    Ok(ids.into_iter().map(WorkspaceId).collect())
}

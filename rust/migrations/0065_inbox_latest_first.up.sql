-- The inbox by platform, newest first (`usecases::inbox::platforms`, `ConversationOrder::Latest`):
-- a page of conversations is ordered by the time of each conversation's latest inbound message,
-- else its latest outbound one, else its creation (`Conversation::activity_at`), newest first,
-- with the id as the tie-breaker, across the workspace or on one platform's capability kinds; and
-- each row previews its conversation's latest message that arrived or left us (inbound, or
-- outbound and sent or delivered; never a held, refused or failed reply), read in one indexed
-- step per row from a partial index holding only those.
-- Three indexes on existing tables: no table, no column, no policy; no row is written, moved or
-- removed. Repeatable.
--
-- Built without CONCURRENTLY (a migration runs in a transaction): each takes a brief write lock
-- on its table while it builds. That is nothing on a small installation; a large one should run
-- this migration in a quiet window.
create index if not exists conversations_latest_first
    on conversations (workspace_id, (coalesce(last_inbound_at, last_outbound_at, created_at)) desc, id desc);
create index if not exists conversations_kind_latest_first
    on conversations (workspace_id, kind_key, (coalesce(last_inbound_at, last_outbound_at, created_at)) desc, id desc);
create index if not exists messages_conversation_latest
    on messages (workspace_id, conversation_id, at desc, id desc)
    where direction = 'inbound' or status in ('"sent"'::jsonb, '"delivered"'::jsonb);

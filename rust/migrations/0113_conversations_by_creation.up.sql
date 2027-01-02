-- The inbox read whole, oldest first by creation (`ConversationOrder::Created`): what waits for an
-- answer, the answer deadlines and the snoozes are found by reading every conversation page by page,
-- and without this index each page sorted the whole workspace again.
-- One index on an existing table: no table, no column, no policy. Repeatable.
--
-- Built without CONCURRENTLY (a migration runs in a transaction): a brief write lock on the table.
create index if not exists conversations_by_creation
    on conversations (workspace_id, created_at, id);

-- Reverts 0083_call_queues. Repeatable. The queue items and the workers' states are dropped; the
-- queues' own records stay in the call policy and are ignored by a release that knows none.
drop table if exists call_queue_items;
drop table if exists call_workers;

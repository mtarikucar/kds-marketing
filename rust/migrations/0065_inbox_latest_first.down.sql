-- Reverts 0065_inbox_latest_first: the three indexes only, no data. The release before reads the
-- same rows without them (oldest first, by queue). Repeatable.
drop index if exists messages_conversation_latest;
drop index if exists conversations_kind_latest_first;
drop index if exists conversations_latest_first;

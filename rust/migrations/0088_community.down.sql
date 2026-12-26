-- Reverts 0088_community. Repeatable. The complaints, crises, hand jobs and outside comments and
-- the comments' labels are dropped; the comments and conversations stay.
drop table if exists community_records;
alter table public_items drop column if exists topic;
alter table public_items drop column if exists label;

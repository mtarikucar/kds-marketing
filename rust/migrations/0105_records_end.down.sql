-- Reverts 0105_records_end. Repeatable. No records are deleted any more.
alter table module_takings drop column if exists gone_at;

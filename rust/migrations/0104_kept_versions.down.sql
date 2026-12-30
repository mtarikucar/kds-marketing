-- Reverts 0104_kept_versions. Repeatable. Every business gets newer versions again.
alter table module_takings drop column if exists keeps_version;

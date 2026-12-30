-- A business may keep the version of a store module it has: newer ones then do not arrive by
-- themselves (`jt_app::usecases::showcase_updates`). Repeatable.
alter table module_takings add column if not exists keeps_version boolean not null default false;

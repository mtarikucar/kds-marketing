-- Since when what a business took from the store is not in use there any more; its records are
-- deleted 30 days later (`jt_app::usecases::showcase_records`). Repeatable.
alter table module_takings add column if not exists gone_at timestamptz;

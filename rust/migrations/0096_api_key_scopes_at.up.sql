-- An API key's permissions may be changed after it was issued (`api_keys.set_scopes`): when they
-- last were. Null: they are those it was issued with. Which permissions a key made to hold
-- everything gains later counts from this time. No row is changed. Repeatable.
alter table api_keys add column if not exists scopes_at timestamptz;

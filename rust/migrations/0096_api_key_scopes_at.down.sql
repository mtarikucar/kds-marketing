-- Reverts 0096_api_key_scopes_at. Every key and its permissions stay as they are; only the time
-- they were last changed is forgotten. Repeatable.
alter table api_keys drop column if exists scopes_at;

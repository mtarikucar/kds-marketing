-- Pairing a device bridge with a code (`usecases::devices::pairing`): a bridge with no key makes
-- its own, sends only the key's hex SHA-256 and display prefix, and gets a short code to show; a
-- person (or their agent) approves the code in a workspace, which stores the key there and deletes
-- the row. Additive: one new table, nothing an existing row holds is read or changed, so it is safe
-- on a live database. Repeatable: every statement is guarded.
--
-- Not a tenant table: a pairing's workspace is not known until it is approved. Neither the code
-- nor the key is stored, only their hex SHA-256 (`code_hash`, `key_hash`). Rows past
-- `expires_at` are deleted by the next pairing started; the platform's hourly cap counts rows by
-- `created_at`.
create table if not exists device_pairings (
    id uuid primary key,
    code_hash text not null unique,
    key_hash text not null unique,
    key_prefix text not null,
    bridge_id text not null check (char_length(bridge_id) between 1 and 128),
    created_at timestamptz not null,
    expires_at timestamptz not null,
    check (expires_at > created_at)
);
create index if not exists device_pairings_created on device_pairings (created_at);

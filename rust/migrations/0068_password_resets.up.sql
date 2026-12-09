-- Self-service password recovery for panel users (`usecases::auth::request_password_reset`,
-- `reset_password`): one row per reset link mailed. Additive: one new table, nothing an existing
-- row holds is read or changed, so it is safe on a live database. Repeatable: every statement is
-- guarded.
--
-- Not a tenant table: a user belongs to no single workspace, as `users` and `sessions` do not.
-- The link's token is never stored, only its hex SHA-256 (`token_hash`), as for sessions. A row is
-- spent (`used_at`) when its link sets a new password, and every other open row of the user is
-- spent with it; an unspent row is dead once `expires_at` has passed. The per-user and platform
-- request caps count rows by `created_at`.
create table if not exists password_resets (
    id uuid primary key,
    user_id uuid not null references users (id) on delete cascade,
    token_hash text not null unique,
    created_at timestamptz not null,
    expires_at timestamptz not null,
    used_at timestamptz,
    check (expires_at > created_at)
);
create index if not exists password_resets_user_created
    on password_resets (user_id, created_at);
create index if not exists password_resets_created on password_resets (created_at);

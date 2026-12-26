-- Two-step sign-in (`usecases::two_step`) and how a new business is started and kept in order
-- (`usecases::setup`). Additive: two new tables, nothing an existing row holds is read or changed,
-- so it is safe on a live database. Repeatable: every statement is guarded.
--
-- `user_two_step` is not a tenant table: a user belongs to no single workspace, as `users` and
-- `sessions` do not. The secret is stored sealed, a recovery code only as its hex SHA-256.
create table if not exists user_two_step (
    user_id uuid primary key references users (id) on delete cascade,
    secret bytea not null,
    -- Unset until a first code proved that the person's app holds the secret.
    confirmed_at timestamptz,
    recovery text[] not null default '{}',
    -- The last time step a code was taken for: a code works once.
    last_step bigint not null default 0,
    failed integer not null default 0 check (failed >= 0),
    locked_until timestamptz
);

-- One row per workspace: the welcome form and its link, the first call, who may reach which
-- account, when access was last looked over, and the requests about personal data.
create table if not exists workspace_setups (
    workspace_id uuid primary key references workspaces (id),
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    updated_at timestamptz not null default now()
);

alter table workspace_setups enable row level security;
alter table workspace_setups force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'workspace_setups' and policyname = 'workspace_setups_ws') then
        create policy workspace_setups_ws on workspace_setups
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

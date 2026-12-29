-- The calls of the workspace's services (`jt_app::usecases::services`): one question asked of
-- whoever provides a service, and what became of it. The services themselves are kept in the
-- module registry. `request_key` makes an ask idempotent per asker; `provider` changes while
-- nobody took the call, `worker` is who took it. An open call past `expires_at` is over.
-- Repeatable: every statement is guarded.

create table if not exists service_calls (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    service text not null check (service ~ '^[a-z][a-z_]{1,31}$'),
    asker text not null check (asker ~ '^[a-z][a-z0-9_-]{1,63}$'),
    provider text check (provider is null or provider ~ '^[a-z][a-z0-9_-]{1,63}$'),
    worker text check (worker is null or worker ~ '^[a-z][a-z0-9_-]{1,63}$'),
    request jsonb not null check (jsonb_typeof(request) = 'object' and octet_length(request::text) <= 65536),
    request_key text not null check (char_length(request_key) between 1 and 200),
    state text not null check (state in ('asked', 'accepted', 'cancelling', 'done', 'refused', 'failed', 'cancelled')),
    progress smallint not null check (progress between 0 and 100),
    note text not null check (char_length(note) <= 500),
    response jsonb check (response is null or (jsonb_typeof(response) = 'object' and octet_length(response::text) <= 65536)),
    -- The actor that asked.
    asked_by jsonb not null check (jsonb_typeof(asked_by) = 'object'),
    asked_at timestamptz not null,
    updated_at timestamptz not null,
    expires_at timestamptz not null,
    primary key (workspace_id, id),
    constraint service_calls_request_unique unique (workspace_id, asker, request_key)
);
create index if not exists service_calls_recent on service_calls (workspace_id, asked_at desc, id);
create index if not exists service_calls_open on service_calls (workspace_id, provider)
    where state in ('asked', 'accepted', 'cancelling');

alter table service_calls enable row level security;
alter table service_calls force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'service_calls' and policyname = 'service_calls_ws') then
        create policy service_calls_ws on service_calls
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

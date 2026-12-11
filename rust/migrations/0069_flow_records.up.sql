-- The module graph's shared records (`jt_app::usecases::flow`): what a module produced, of one of
-- the named record kinds, for the modules that consume that kind; and flow.work on the owner and
-- manager system roles.
-- - `flow_records`: one record, put down by its producing module (its id in the workspace's
--   module registry). Its kind is one of the graph's kinds (the use case checks the list; the
--   table only its shape). `request_key` makes a put idempotent per producer; `inputs` names the
--   records it was made from, so a record says which edge it came by.
-- - `flow_receipts`: a consuming module's mark on a record: used or skipped. A record without a
--   receipt of a consumer waits in that consumer's inbox.
-- Repeatable: every statement is guarded.

create table if not exists flow_records (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    kind text not null check (kind ~ '^[a-z][a-z_]{1,31}$'),
    producer text not null check (producer ~ '^[a-z][a-z0-9_-]{1,63}$'),
    title text not null check (char_length(title) between 1 and 200),
    summary text not null check (char_length(summary) <= 4000),
    link text check (link is null or char_length(link) between 1 and 2000),
    data jsonb not null check (jsonb_typeof(data) = 'object' and octet_length(data::text) <= 32768),
    inputs jsonb not null check (jsonb_typeof(inputs) = 'array'),
    request_key text not null check (char_length(request_key) between 1 and 200),
    -- The actor that put it down.
    created_by jsonb not null check (jsonb_typeof(created_by) = 'object'),
    created_at timestamptz not null,
    primary key (workspace_id, id),
    constraint flow_records_request_unique unique (workspace_id, producer, request_key)
);
-- A consumer's inbox and a producer's list, the newest first.
create index if not exists flow_records_kind_recent on flow_records (workspace_id, kind, created_at desc, id);
create index if not exists flow_records_producer_recent on flow_records (workspace_id, producer, created_at desc, id);

alter table flow_records enable row level security;
alter table flow_records force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'flow_records' and policyname = 'flow_records_ws') then
        create policy flow_records_ws on flow_records
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

create table if not exists flow_receipts (
    workspace_id uuid not null references workspaces (id),
    record_id uuid not null,
    consumer text not null check (consumer ~ '^[a-z][a-z0-9_-]{1,63}$'),
    outcome text not null check (outcome in ('used', 'skipped')),
    note text not null check (char_length(note) <= 500),
    -- The actor that marked it.
    acked_by jsonb not null check (jsonb_typeof(acked_by) = 'object'),
    acked_at timestamptz not null,
    primary key (workspace_id, record_id, consumer),
    constraint flow_receipts_record_fkey foreign key (workspace_id, record_id)
        references flow_records (workspace_id, id) on delete cascade
);
create index if not exists flow_receipts_consumer on flow_receipts (workspace_id, consumer, acked_at desc);

alter table flow_receipts enable row level security;
alter table flow_receipts force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'flow_receipts' and policyname = 'flow_receipts_ws') then
        create policy flow_receipts_ws on flow_receipts
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

-- The owner and manager system roles gain flow.work. Custom roles are left to their workspaces.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles set permissions = array_append(permissions, 'flow.work')
        where is_system and key in ('owner', 'manager')
          and not ('flow.work' = any (permissions));
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

-- The call queues (`jt_calls::QueueItem`, `jt_calls::Worker`; the queues themselves are records
-- of the call desk in `workspace_policies.calls`): the people a queue holds, and the workers who
-- take them. An item is stored whole in `data` beside the columns its reads filter on. Additive:
-- two new tables, nothing an existing row holds is read or changed, so it is safe on a live
-- database. Repeatable.
create table if not exists call_queue_items (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    queue text not null check (char_length(queue) between 1 and 40),
    person_id uuid not null,
    state text not null check (state in ('waiting', 'taken', 'done', 'dropped')),
    due_at timestamptz not null,
    priority smallint not null default 0 check (priority between 0 and 9),
    taken_until timestamptz,
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    created_at timestamptz not null,
    updated_at timestamptz not null,
    primary key (workspace_id, id),
    constraint call_queue_items_person_fkey foreign key (person_id, workspace_id)
        references people (id, workspace_id)
);
create index if not exists call_queue_items_due_idx
    on call_queue_items (workspace_id, queue, state, priority desc, due_at);
create index if not exists call_queue_items_person_idx
    on call_queue_items (workspace_id, person_id);

create table if not exists call_workers (
    workspace_id uuid not null references workspaces (id),
    key text not null check (char_length(key) between 1 and 80),
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    updated_at timestamptz not null,
    primary key (workspace_id, key)
);

alter table call_queue_items enable row level security;
alter table call_queue_items force row level security;
alter table call_workers enable row level security;
alter table call_workers force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'call_queue_items' and policyname = 'call_queue_items_ws') then
        create policy call_queue_items_ws on call_queue_items
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'call_workers' and policyname = 'call_workers_ws') then
        create policy call_workers_ws on call_workers
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

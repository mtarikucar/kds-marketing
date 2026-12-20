-- The calls that came in (`jt_calls::InboundCall`): one row per call a line asked about, as the
-- workspace's inbound rules (a record of the call desk in `workspace_policies.calls`) sent it.
-- The caller's number is kept masked inside `data`; the person, when known, by id. A row is
-- stored whole in `data` beside the columns its reads filter on. Additive: one new table, nothing
-- an existing row holds is read or changed, so it is safe on a live database. Repeatable.
create table if not exists call_inbound (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    at timestamptz not null,
    call_ref text check (call_ref is null or char_length(call_ref) between 1 and 120),
    person_id uuid,
    reason text not null check (reason in ('blocked', 'holiday', 'closed', 'known', 'menu', 'otherwise', 'overflow')),
    target text not null check (target in ('line', 'number', 'worker', 'voicemail', 'callback', 'hang_up')),
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    primary key (workspace_id, id),
    constraint call_inbound_person_fkey foreign key (person_id, workspace_id)
        references people (id, workspace_id)
);
create index if not exists call_inbound_at_idx on call_inbound (workspace_id, at desc);
create unique index if not exists call_inbound_ref_idx
    on call_inbound (workspace_id, call_ref) where call_ref is not null;
create index if not exists call_inbound_person_idx on call_inbound (workspace_id, person_id);

alter table call_inbound enable row level security;
alter table call_inbound force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'call_inbound' and policyname = 'call_inbound_ws') then
        create policy call_inbound_ws on call_inbound
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

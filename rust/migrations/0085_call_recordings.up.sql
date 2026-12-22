-- A call's recording, once the line that made it handed it over: one row per call, naming the
-- stored file (`ports::files`), kept until `expires_at` (the call policy's `recording_days` when
-- it was stored). The bytes live in the file store; a row that goes (its retention, a person's
-- erasure, a person deleting it) takes them along. Additive: one new table, nothing an existing
-- row holds is read or changed, so it is safe on a live database. Repeatable.
create table if not exists call_recordings (
    workspace_id uuid not null references workspaces (id),
    call_id uuid not null,
    file_id uuid not null,
    mime text not null check (char_length(mime) between 1 and 80),
    size_bytes bigint not null check (size_bytes > 0),
    sha256 text not null check (char_length(sha256) = 64),
    created_at timestamptz not null,
    expires_at timestamptz not null,
    primary key (workspace_id, call_id),
    constraint call_recordings_call_fkey foreign key (workspace_id, call_id)
        references call_sessions (workspace_id, id)
);
create unique index if not exists call_recordings_file_idx on call_recordings (workspace_id, file_id);
create index if not exists call_recordings_expiry_idx on call_recordings (workspace_id, expires_at);

alter table call_recordings enable row level security;
alter table call_recordings force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'call_recordings' and policyname = 'call_recordings_ws') then
        create policy call_recordings_ws on call_recordings
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

-- Comments, complaints and crises (`usecases::inbox::community`, `ports::community`): a label and
-- a topic on a comment, and one table of the records people and agents keep about the workspace's
-- public side: a complaint (`case`), a crisis, a job to finish on a phone (`hand`), a comment or a
-- review read somewhere Jeeta has no connection to (`outside`) and a look someone took (`check`).
-- `data` holds what each kind says; `key` keeps one record per thing where there is one.
-- Additive: two nullable columns and one new table, nothing an existing row holds is changed, so
-- it is safe on a live database. Repeatable.
alter table public_items add column if not exists label text
    check (label in ('question', 'praise', 'complaint', 'sale', 'spam', 'abuse', 'other'));
alter table public_items add column if not exists topic text check (char_length(topic) <= 80);

create table if not exists community_records (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    kind text not null check (kind in ('case', 'crisis', 'hand', 'outside', 'check')),
    key text check (char_length(key) between 1 and 600),
    person_id uuid,
    conversation_id uuid,
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    opened_at timestamptz not null,
    due_at timestamptz,
    closed_at timestamptz,
    updated_at timestamptz not null,
    primary key (workspace_id, id)
);
create unique index if not exists community_records_key_idx on community_records (workspace_id, kind, key) where key is not null;
create index if not exists community_records_open_idx on community_records (workspace_id, kind, opened_at desc);
create index if not exists community_records_person_idx on community_records (workspace_id, person_id) where person_id is not null;

alter table community_records enable row level security;
alter table community_records force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'community_records' and policyname = 'community_records_ws') then
        create policy community_records_ws on community_records
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

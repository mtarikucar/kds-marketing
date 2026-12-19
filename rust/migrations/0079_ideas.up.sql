-- The ideas module's own records (review 2026-12-19, "iş izi"): an idea is what a piece of content
-- will say, before anything is made; every production starts from one. The idea is kept as JSON
-- (`jt_studio::Idea`) with what is read by beside it: its status, the key two repeats share, the
-- production opened from it and its revision (a write follows the stored revision by one).
-- Additive: one new table, nothing an existing row holds is read or changed, so it is safe on a
-- live database. Repeatable: every statement is guarded.
create table if not exists ideas (
    workspace_id uuid not null references workspaces (id) on delete cascade,
    id uuid not null,
    status text not null check (status in ('new','accepted','in_production','parked','rejected')),
    repeat_key text not null check (char_length(repeat_key) between 1 and 400),
    area_id uuid,
    revision bigint not null check (revision > 0),
    created_at timestamptz not null,
    updated_at timestamptz not null,
    data jsonb not null,
    primary key (workspace_id, id)
);
create index if not exists ideas_created on ideas (workspace_id, created_at desc);
create index if not exists ideas_repeat on ideas (workspace_id, repeat_key);
create unique index if not exists ideas_area on ideas (workspace_id, area_id) where area_id is not null;

alter table ideas enable row level security;
alter table ideas force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'ideas' and policyname = 'ideas_ws') then
        create policy ideas_ws on ideas
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

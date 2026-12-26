-- What the ideas are planned from (`usecases::board`, `ports::board`): one table of the records
-- people and agents keep: competitors, trends, campaigns, series, hashtag sets, searched words,
-- examples, proofs, the writing rules and each account's profile. `data` holds what each kind
-- says; `key` keeps one record per thing where there is one. And the discount code an order came
-- with. Additive: one new table and one nullable column, nothing an existing row holds is changed,
-- so it is safe on a live database. Repeatable.
create table if not exists board_records (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    -- The kinds are `usecases::board::KINDS`, so a new one needs no migration.
    kind text not null check (kind ~ '^[a-z_]{1,40}$'),
    key text check (char_length(key) between 1 and 600),
    state text not null check (state in ('waiting', 'active', 'closed')),
    title text not null check (char_length(title) between 1 and 160),
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    reason text check (char_length(reason) <= 300),
    written_by jsonb not null,
    created_at timestamptz not null,
    updated_at timestamptz not null,
    primary key (workspace_id, id)
);
create unique index if not exists board_records_key_idx on board_records (workspace_id, kind, key) where key is not null;
create index if not exists board_records_list_idx on board_records (workspace_id, kind, created_at desc);

alter table sales_orders add column if not exists code text check (char_length(code) <= 40);

alter table board_records enable row level security;
alter table board_records force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'board_records' and policyname = 'board_records_ws') then
        create policy board_records_ws on board_records
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

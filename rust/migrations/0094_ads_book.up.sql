-- What a workspace keeps about its advertising beside the campaigns (`usecases::ads::book`): the
-- tax on the platforms' bills, the monthly invoices, when each customer list was last sent and the
-- last look at the website's signals. Additive: one new table, nothing an existing row holds is
-- read or changed, so it is safe on a live database. Repeatable: every statement is guarded.
create table if not exists ads_books (
    workspace_id uuid primary key references workspaces (id),
    data jsonb not null default '{}'::jsonb check (jsonb_typeof(data) = 'object'),
    updated_at timestamptz not null default now()
);

alter table ads_books enable row level security;
alter table ads_books force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'ads_books' and policyname = 'ads_books_ws') then
        create policy ads_books_ws on ads_books
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

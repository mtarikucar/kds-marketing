-- The past-results module (`usecases::results`, `ports::results`): what the workspace measures
-- its sources by (its goal), how many results a source needs before it may be called better
-- (the sample) and over how many days it is compared. One row per workspace; insights are not
-- kept here, they flow on as `learning` records. Additive: one new table, nothing an existing
-- row holds is read or changed, so it is safe on a live database. Repeatable.
create table if not exists results_settings (
    workspace_id uuid primary key references workspaces (id),
    goal text not null check (goal in ('revenue', 'sales', 'leads', 'conversations')),
    min_sample integer not null check (min_sample between 3 and 1000),
    window_days integer not null check (window_days between 7 and 180),
    updated_at timestamptz not null
);

alter table results_settings enable row level security;
alter table results_settings force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'results_settings' and policyname = 'results_settings_ws') then
        create policy results_settings_ws on results_settings
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

-- The modules the showcase's reviewer keeps at an earlier version (`jt_app::usecases::releases`):
-- everywhere, or in one business, which then goes before what is said for everywhere. Every
-- business reads what is said for everywhere and for itself; the platform alone writes. A row goes
-- when the module may be at its newest version again. Repeatable.

create table if not exists module_holds (
    module_id text not null,
    for_workspace_id uuid references workspaces (id) on delete cascade,
    version int not null check (version >= 1),
    why text not null check (char_length(why) between 1 and 500),
    at timestamptz not null
);

create unique index if not exists module_holds_once on module_holds
    (module_id, coalesce(for_workspace_id, '00000000-0000-0000-0000-000000000000'));
create index if not exists module_holds_workspace on module_holds (for_workspace_id);

alter table module_holds enable row level security;
alter table module_holds force row level security;
drop policy if exists module_holds_ws on module_holds;
create policy module_holds_ws on module_holds
    using (current_setting('app.platform', true) = 'on')
    with check (current_setting('app.platform', true) = 'on');
drop policy if exists module_holds_read on module_holds;
create policy module_holds_read on module_holds for select
    using (nullif(current_setting('app.workspace_id', true), '') is not null
        and (for_workspace_id is null
            or for_workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid));

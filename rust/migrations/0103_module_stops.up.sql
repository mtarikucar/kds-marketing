-- Versions of modules from the store that run nowhere any more (`jt_app::usecases::showcase::stop`):
-- the showcase's reviewer stopped them, and why. Every business reads them, so that none runs one;
-- the platform alone writes them. A row goes when the version may run again. Repeatable.

create table if not exists module_stops (
    offer_id uuid not null,
    version int not null,
    -- The seller.
    workspace_id uuid not null references workspaces (id),
    why text not null check (char_length(why) between 1 and 500),
    at timestamptz not null,
    primary key (offer_id, version),
    constraint module_stops_version_fkey foreign key (offer_id, version)
        references module_offer_versions (offer_id, version) on delete cascade
);

alter table module_stops enable row level security;
alter table module_stops force row level security;
drop policy if exists module_stops_ws on module_stops;
create policy module_stops_ws on module_stops
    using (current_setting('app.platform', true) = 'on')
    with check (current_setting('app.platform', true) = 'on');
drop policy if exists module_stops_read on module_stops;
create policy module_stops_read on module_stops for select
    using (nullif(current_setting('app.workspace_id', true), '') is not null);

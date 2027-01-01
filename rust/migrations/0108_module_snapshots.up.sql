-- What one module's records were at a moment (`jt_app::usecases::records`), so that they can be put
-- back alone. Taken every night where something changed, when somebody asks, and just before
-- records are put back. `data` holds the rows by table, without the workspace; it is deleted at
-- `expires_at`. Repeatable.
create table if not exists module_snapshots (
    workspace_id uuid not null references workspaces (id) on delete cascade,
    id uuid not null,
    module_id text not null check (char_length(module_id) between 1 and 80),
    cause text not null check (cause in ('asked', 'nightly', 'before_put_back')),
    taken_by jsonb not null check (jsonb_typeof(taken_by) = 'object'),
    taken_at timestamptz not null,
    expires_at timestamptz not null,
    -- When the module was last seen to stand as this says, so that an unchanged one is read once a
    -- day and not copied again.
    seen_at timestamptz not null,
    rows bigint not null check (rows >= 0),
    digest text not null,
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    primary key (workspace_id, id)
);
create index if not exists module_snapshots_newest
    on module_snapshots (workspace_id, module_id, taken_at desc, id desc);

alter table module_snapshots enable row level security;
alter table module_snapshots force row level security;
drop policy if exists module_snapshots_ws on module_snapshots;
create policy module_snapshots_ws on module_snapshots
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid);

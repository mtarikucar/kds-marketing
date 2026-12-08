-- The design module (`jt_app::usecases::design`): the parts an agent built for an engineer, each
-- with its versions, their checks, their files and the work orders sent to the workshop; and
-- design.work on the owner and manager system roles.
-- - `designs`: one part, named by its key in its workspace, with what the list shows of its latest
--   version (its status, how many items are open, its picture).
-- - `design_versions`: a version's record (what was measured, the dimension checks, the workshop
--   check, the assumptions, what the agent needs to check it again) and the items that keep it
--   from the workshop, as the server derived them from the checks.
-- - `design_files`: a version's files (the STEP and GLB models, the picture, the drawing, the flat
--   pattern, the sources). The bytes are in the file store under the row's id.
-- - `design_work_orders`: one per version sent to the workshop; a version is sent at most once.
-- Repeatable: every statement is guarded.

create table if not exists designs (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    key text not null check (key ~ '^[a-z][a-z0-9-]{1,63}$'),
    name text not null check (char_length(name) between 1 and 120),
    request text not null check (char_length(request) <= 4000),
    process text not null check (process in ('sheet', 'cnc', 'printing', 'none')),
    material text not null check (char_length(material) <= 120),
    status text not null check (status in ('ready', 'open_items', 'sent')),
    latest_version int not null check (latest_version >= 1),
    open_items int not null check (open_items >= 0),
    -- The latest version's picture, once it was uploaded.
    image_file_id uuid,
    created_at timestamptz not null,
    updated_at timestamptz not null,
    constraint designs_key_unique unique (workspace_id, key),
    constraint designs_workspace_id_unique unique (workspace_id, id),
    -- A part with open items is never ready, and a ready one has none.
    constraint designs_status_matches_open_items check ((status = 'open_items') = (open_items > 0))
);
-- The list, the part changed last first.
create index if not exists designs_recent on designs (workspace_id, updated_at desc, id);

alter table designs enable row level security;
alter table designs force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'designs' and policyname = 'designs_ws') then
        create policy designs_ws on designs
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

create table if not exists design_versions (
    workspace_id uuid not null references workspaces (id),
    design_id uuid not null,
    version int not null check (version >= 1),
    note text not null check (char_length(note) <= 500),
    record jsonb not null check (jsonb_typeof(record) = 'object'),
    open_items jsonb not null check (jsonb_typeof(open_items) = 'array'),
    -- The actor that saved the version.
    created_by jsonb not null check (jsonb_typeof(created_by) = 'object'),
    created_at timestamptz not null,
    -- When its checks were last written.
    checked_at timestamptz not null,
    primary key (workspace_id, design_id, version),
    constraint design_versions_design_fkey foreign key (workspace_id, design_id)
        references designs (workspace_id, id) on delete cascade
);

alter table design_versions enable row level security;
alter table design_versions force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'design_versions' and policyname = 'design_versions_ws') then
        create policy design_versions_ws on design_versions
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

create table if not exists design_files (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    design_id uuid not null,
    version int not null,
    role text not null check (role in ('step', 'glb', 'image', 'drawing', 'flat_pattern', 'source')),
    filename text not null check (char_length(filename) between 1 and 255),
    -- The type the file is served as, which its role and its first bytes gave it.
    mime text not null check (mime in ('model/step', 'model/gltf-binary', 'image/png',
        'application/pdf', 'image/vnd.dxf', 'text/plain')),
    size_bytes bigint not null check (size_bytes > 0),
    sha256 text not null check (sha256 ~ '^[0-9a-f]{64}$'),
    created_at timestamptz not null,
    constraint design_files_version_fkey foreign key (workspace_id, design_id, version)
        references design_versions (workspace_id, design_id, version) on delete cascade
);
-- A version's files.
create index if not exists design_files_version on design_files (workspace_id, design_id, version);

alter table design_files enable row level security;
alter table design_files force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'design_files' and policyname = 'design_files_ws') then
        create policy design_files_ws on design_files
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

create table if not exists design_work_orders (
    workspace_id uuid not null references workspaces (id),
    design_id uuid not null,
    version int not null,
    number text not null check (char_length(number) between 1 and 96),
    quantity int not null check (quantity between 1 and 1000000),
    due_date date,
    note text not null check (char_length(note) <= 1000),
    -- Who made the checks a tool cannot make, and which ones: null when the version had none.
    manual_approval jsonb check (manual_approval is null or jsonb_typeof(manual_approval) = 'object'),
    -- The actor that sent it.
    sent_by jsonb not null check (jsonb_typeof(sent_by) = 'object'),
    sent_at timestamptz not null,
    primary key (workspace_id, design_id, version),
    constraint design_work_orders_number_unique unique (workspace_id, number),
    constraint design_work_orders_version_fkey foreign key (workspace_id, design_id, version)
        references design_versions (workspace_id, design_id, version) on delete cascade
);

alter table design_work_orders enable row level security;
alter table design_work_orders force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'design_work_orders' and policyname = 'design_work_orders_ws') then
        create policy design_work_orders_ws on design_work_orders
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

-- The owner and manager system roles gain design.work. Custom roles are left to their workspaces.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles set permissions = array_append(permissions, 'design.work')
        where is_system and key in ('owner', 'manager')
          and not ('design.work' = any (permissions));
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

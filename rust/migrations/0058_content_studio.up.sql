-- The content studio's store (design 2026-11-29 "İçerik üretim stüdyosu" §13.1): a production's
-- edit document (`studio_edits`, one per area, the agent's base and the person's overrides kept
-- whole in `data` with its revision, kind and base number mirrored in columns, as areas are
-- stored by 0031) and the append-only log of its revisions (`studio_edit_log`); the runs that
-- record who did each piece of work at a node, with which tool or model and at what declared
-- cost (`studio_runs`, a finished run fixed by a trigger); the generation models agents declare,
-- per API key (`studio_models`); and the workspace's model settings (`studio_model_settings`).
-- No credential, address or provider key has a column anywhere (P1). Forced RLS with the tenant
-- policy on every table, `workspace_id` in every key. Additive: nothing an existing row holds is
-- read or changed, and no release reads or writes these tables yet. Repeatable: every statement
-- is guarded. Check constraints are named `*_rule`, never `<table>_<column>_check`, the name
-- Postgres gives a column's own check (0055).

create table if not exists studio_edits (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    project_id uuid not null,
    kind text not null check (kind in ('video', 'photo')),
    revision bigint not null check (revision > 0),
    base_number bigint not null check (base_number >= 0),
    data jsonb not null,
    created_at timestamptz not null,
    updated_at timestamptz not null,
    primary key (workspace_id, id),
    constraint studio_edits_one_per_area unique (workspace_id, project_id),
    constraint studio_edits_area_fkey foreign key (workspace_id, project_id)
        references studio_production_projects (workspace_id, id),
    -- The domain keeps a document's canonical JSON to 128 KiB; the stored text, with its
    -- spaces, to twice that.
    constraint studio_edits_data_rule
        check (jsonb_typeof(data) = 'object' and octet_length(data::text) <= 262144),
    constraint studio_edits_mirror_rule check (
        (data->>'revision')::bigint is not distinct from revision
        and data->>'kind' is not distinct from kind
        and coalesce((data->'base'->>'number')::bigint, 0) = base_number)
);

-- One row per revision of a document: who wrote it, its commands (a plan's whole base), the
-- base number, the fingerprint of each render key and the merged length after it. A render's
-- freshness and a cut's expected length are read from the row of its revision (§5.2, §5.3).
-- Append-only, but for a person's erasure: the texts taken out of its commands once, stamped
-- `redacted_at`.
create table if not exists studio_edit_log (
    workspace_id uuid not null references workspaces (id),
    edit_id uuid not null,
    revision bigint not null check (revision > 0),
    actor jsonb not null,
    commands jsonb not null,
    base_number bigint not null check (base_number >= 0),
    fingerprints jsonb not null,
    duration_ms bigint not null check (duration_ms >= 0),
    at timestamptz not null,
    redacted_at timestamptz,
    primary key (workspace_id, edit_id, revision),
    constraint studio_edit_log_edit_fkey foreign key (workspace_id, edit_id)
        references studio_edits (workspace_id, id),
    constraint studio_edit_log_shape_rule check (
        jsonb_typeof(actor) = 'object'
        and jsonb_typeof(commands) = 'array'
        and jsonb_array_length(commands) between 1 and 20
        and octet_length(commands::text) <= 262144
        and jsonb_typeof(fingerprints) = 'object')
);

-- One change goes through, as `studio_materials_fixed` lets a redaction through: a person's
-- erasure taking the texts out of a row's commands, once, stamped; every other column as it was.
-- Nothing else is ever changed, and no row is deleted.
create or replace function studio_edit_log_immutable() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE'
       and old.redacted_at is null and new.redacted_at is not null
       and (new.workspace_id, new.edit_id, new.revision, new.actor, new.base_number,
            new.fingerprints, new.duration_ms, new.at)
           is not distinct from
           (old.workspace_id, old.edit_id, old.revision, old.actor, old.base_number,
            old.fingerprints, old.duration_ms, old.at)
       and jsonb_array_length(new.commands) = jsonb_array_length(old.commands) then
        return new;
    end if;
    raise exception 'studio_edit_log is append-only';
end;
$$;

create or replace trigger studio_edit_log_append_only
    before update or delete on studio_edit_log
    for each row execute function studio_edit_log_immutable();

-- One row per piece of work at a node of a production (§8.1): written `running` and finished
-- once, or written finished; a finished run never changes again, but for a person's erasure
-- clearing its prompt, settings and summary, once, stamped `redacted_at`. A declared cost is at
-- most 10^12 minor units, so a production's sum per currency always fits a bigint.
create table if not exists studio_runs (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    project_id uuid not null,
    node text not null check (node in (
        'source', 'idea', 'script', 'material', 'edit', 'voice', 'cover', 'image', 'text',
        'versions')),
    aspect text check (aspect is null or aspect in ('9x16', '16x9', '1x1', '4x5')),
    step smallint check (step is null or step between 1 and 14),
    actor text not null check (actor in ('agent', 'person')),
    agent_connection_id uuid,
    api_key_id uuid,
    user_id uuid,
    tool text not null check (char_length(tool) between 1 and 60),
    model_id uuid,
    model_key text check (model_key is null or model_key ~ '^[A-Za-z0-9._:/@+-]{1,80}$'),
    job_kind text check (job_kind is null or job_kind in (
        'text', 'transcription', 'video_gen', 'image_gen', 'image_edit', 'voice', 'music')),
    status text not null check (status in ('running', 'done', 'failed', 'skipped')),
    cost_minor bigint check (cost_minor is null or cost_minor between 0 and 1000000000000),
    currency text check (currency is null or currency ~ '^[A-Z]{3}$'),
    cost_basis text check (cost_basis is null or cost_basis in ('declared', 'estimated')),
    deviation boolean not null default false,
    inputs jsonb not null,
    outputs jsonb not null,
    prompt text check (prompt is null or char_length(prompt) <= 2000),
    -- The application keeps the compact JSON to 4 KiB; the stored text, with its spaces, to
    -- twice that.
    params jsonb,
    summary text check (summary is null or char_length(summary) <= 240),
    error_code text check (error_code is null or error_code ~ '^[a-z0-9_]{1,60}$'),
    request_key text not null check (char_length(request_key) between 1 and 200),
    started_at timestamptz not null,
    finished_at timestamptz,
    revision bigint not null check (revision > 0),
    redacted_at timestamptz,
    primary key (workspace_id, id),
    constraint studio_runs_area_fkey foreign key (workspace_id, project_id)
        references studio_production_projects (workspace_id, id),
    constraint studio_runs_shape_rule check (
        jsonb_typeof(inputs) = 'object' and jsonb_typeof(outputs) = 'object'
        and (params is null
             or (jsonb_typeof(params) = 'object' and octet_length(params::text) <= 8192))),
    constraint studio_runs_cost_rule check (
        (cost_minor is null) = (currency is null) and (currency is null) = (cost_basis is null)),
    constraint studio_runs_finished_rule check ((finished_at is null) = (status = 'running')),
    constraint studio_runs_actor_rule check (
        (actor = 'agent' and agent_connection_id is not null and user_id is null)
        or (actor = 'person' and user_id is not null and agent_connection_id is null
            and api_key_id is null))
);
create unique index if not exists studio_runs_request_key on studio_runs (workspace_id, request_key);
create index if not exists studio_runs_area on studio_runs (workspace_id, project_id, started_at);

create or replace function studio_runs_finished_fixed() returns trigger
language plpgsql as $$
begin
    if old.status <> 'running' then
        if tg_op = 'UPDATE'
           and old.redacted_at is null and new.redacted_at is not null
           and new.prompt is null and new.params is null and new.summary is null
           and (new.workspace_id, new.id, new.project_id, new.node, new.aspect, new.step,
                new.actor, new.agent_connection_id, new.api_key_id, new.user_id, new.tool,
                new.model_id, new.model_key, new.job_kind, new.status, new.cost_minor,
                new.currency, new.cost_basis, new.deviation, new.inputs, new.outputs,
                new.error_code, new.request_key, new.started_at, new.finished_at, new.revision)
               is not distinct from
               (old.workspace_id, old.id, old.project_id, old.node, old.aspect, old.step,
                old.actor, old.agent_connection_id, old.api_key_id, old.user_id, old.tool,
                old.model_id, old.model_key, old.job_kind, old.status, old.cost_minor,
                old.currency, old.cost_basis, old.deviation, old.inputs, old.outputs,
                old.error_code, old.request_key, old.started_at, old.finished_at, old.revision)
        then
            return new;
        end if;
        raise exception 'a finished studio run never changes';
    end if;
    if tg_op = 'DELETE' then
        return old;
    end if;
    return new;
end;
$$;

create or replace trigger studio_runs_finished_fixed
    before update or delete on studio_runs
    for each row execute function studio_runs_finished_fixed();

-- The generation models an agent's API key declared (§9.2, D28): never deleted, retired when
-- left out of a later declaration.
create table if not exists studio_models (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    api_key_id uuid not null references api_keys (id),
    key text not null check (key ~ '^[A-Za-z0-9._:/@+-]{1,80}$'),
    label text not null check (char_length(label) between 1 and 60),
    provider text not null check (char_length(provider) between 1 and 40),
    kinds text[] not null,
    price_minor bigint check (price_minor is null or price_minor between 0 and 1000000000000),
    price_currency text check (price_currency is null or price_currency ~ '^[A-Z]{3}$'),
    price_unit text check (price_unit is null or price_unit in (
        'second', 'image', 'request', 'minute', '1k_chars', '1m_tokens')),
    note text not null default '' check (char_length(note) <= 200),
    status text not null check (status in ('live', 'retired')),
    declared_at timestamptz not null,
    updated_at timestamptz not null,
    primary key (workspace_id, id),
    constraint studio_models_one_key unique (workspace_id, api_key_id, key),
    constraint studio_models_kinds_rule check (
        cardinality(kinds) between 1 and 7
        and kinds <@ array['text', 'transcription', 'video_gen', 'image_gen', 'image_edit',
                           'voice', 'music']::text[]),
    constraint studio_models_price_rule check (
        (price_minor is null) = (price_currency is null)
        and (price_currency is null) = (price_unit is null))
);

-- One row per workspace (§9.3): `{defaults: {job_kind: model_id}, declared: {api_key_id: at}}`.
create table if not exists studio_model_settings (
    workspace_id uuid primary key references workspaces (id),
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    revision bigint not null check (revision > 0),
    updated_at timestamptz not null
);

-- Row-level security, as every tenant table. `create policy` has no `if not exists`, hence the
-- guards.
alter table studio_edits enable row level security;
alter table studio_edits force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'studio_edits' and policyname = 'studio_edits_ws') then
        create policy studio_edits_ws on studio_edits
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

alter table studio_edit_log enable row level security;
alter table studio_edit_log force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'studio_edit_log' and policyname = 'studio_edit_log_ws') then
        create policy studio_edit_log_ws on studio_edit_log
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

alter table studio_runs enable row level security;
alter table studio_runs force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'studio_runs' and policyname = 'studio_runs_ws') then
        create policy studio_runs_ws on studio_runs
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

alter table studio_models enable row level security;
alter table studio_models force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'studio_models' and policyname = 'studio_models_ws') then
        create policy studio_models_ws on studio_models
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

alter table studio_model_settings enable row level security;
alter table studio_model_settings force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where schemaname = current_schema() and tablename = 'studio_model_settings' and policyname = 'studio_model_settings_ws') then
        create policy studio_model_settings_ws on studio_model_settings
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

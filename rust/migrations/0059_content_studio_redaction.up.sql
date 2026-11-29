-- Tightens the content studio's store of 0058 (design 2026-11-29 "İçerik üretim stüdyosu" §4.9,
-- §13.1), before any use case writes it: a redacted run stays redacted (its prompt, settings and
-- summary stay cleared, also once a running run is finished), the log's one redaction changes its
-- texts and nothing else, and a document's stored text may hold the agent's base and the
-- person's layer together (the person's work never makes a plan too large, D9).
-- Repeatable: every statement is guarded.

-- A redacted run keeps no prompt, settings or summary.
alter table studio_runs drop constraint if exists studio_runs_redacted_rule;
alter table studio_runs add constraint studio_runs_redacted_rule check (
    redacted_at is null or (prompt is null and params is null and summary is null));

-- A finished run changes only by its redaction; a redaction is never undone, running or not.
create or replace function studio_runs_finished_fixed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old.redacted_at is not null
       and new.redacted_at is distinct from old.redacted_at then
        raise exception 'a redacted studio run never changes its redaction';
    end if;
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

-- What a log row's commands are once redacted (`jt_studio::edit::redact_commands`, which must say
-- the same): every string at a key `text`, `label`, `licence` or `reason`, at any depth, is empty;
-- and a command on a text (`op` `caption_edit`, or `field` `text`) has an empty string `value` and
-- `expect`. Nothing else differs: ops, ids, targets, fields, times, crops and materials stay.
create or replace function public.studio_log_redacted_value(v jsonb) returns jsonb
language plpgsql immutable set search_path = pg_catalog, pg_temp as $$
declare
    k text;
    x jsonb;
    built jsonb;
begin
    if jsonb_typeof(v) = 'object' then
        built := '{}'::jsonb;
        for k, x in select e.key, e.value from jsonb_each(v) as e loop
            if k in ('text', 'label', 'licence', 'reason') and jsonb_typeof(x) = 'string' then
                built := built || jsonb_build_object(k, '');
            else
                built := built || jsonb_build_object(k, public.studio_log_redacted_value(x));
            end if;
        end loop;
        return built;
    elsif jsonb_typeof(v) = 'array' then
        select coalesce(jsonb_agg(public.studio_log_redacted_value(e.value) order by e.n), '[]'::jsonb)
          into built
          from jsonb_array_elements(v) with ordinality as e(value, n);
        return built;
    end if;
    return v;
end;
$$;

create or replace function public.studio_log_redacted(commands jsonb) returns jsonb
language plpgsql immutable set search_path = pg_catalog, pg_temp as $$
declare
    c jsonb;
    k text;
    built jsonb := '[]'::jsonb;
begin
    for c in select e.value from jsonb_array_elements(commands) with ordinality as e(value, n)
             order by e.n loop
        if c ->> 'op' = 'caption_edit' or c ->> 'field' = 'text' then
            foreach k in array array['value', 'expect'] loop
                if jsonb_typeof(c -> k) = 'string' then
                    c := jsonb_set(c, array[k], '""'::jsonb);
                end if;
            end loop;
        end if;
        built := built || jsonb_build_array(public.studio_log_redacted_value(c));
    end loop;
    return built;
end;
$$;

-- The log's one redaction takes texts out and nothing else: its commands become exactly what
-- `studio_log_redacted` makes of them. The helpers are called by their schema and run on a fixed
-- search path, so a session's own path never changes what they find.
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
       and jsonb_typeof(old.commands) = 'array'
       and new.commands = public.studio_log_redacted(old.commands) then
        return new;
    end if;
    raise exception 'studio_edit_log is append-only';
end;
$$;

-- A document's stored text: the base (128 KiB of canonical JSON) and the person's layer (128 KiB)
-- with the rest, as text with its spaces.
alter table studio_edits drop constraint if exists studio_edits_data_rule;
alter table studio_edits add constraint studio_edits_data_rule
    check (jsonb_typeof(data) = 'object' and octet_length(data::text) <= 786432);

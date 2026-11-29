-- Tightens the content studio's store of 0058 (design 2026-11-29 "İçerik üretim stüdyosu" §4.9,
-- §13.1), before any use case writes it: a redacted run stays redacted (its prompt, settings and
-- summary stay cleared, also once a running run is finished), the log's one redaction keeps every
-- command's op, target, item and field, and a document's stored text may hold the agent's base
-- and the person's layer together (the person's work never makes a plan too large, D9).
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

-- The log's one redaction takes texts out and keeps what was done: the same commands, each with
-- its op, target, item, field and (for a plan) its clips' ids.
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
       and jsonb_array_length(new.commands) = jsonb_array_length(old.commands)
       and jsonb_path_query_array(new.commands, '$[*].op')
           = jsonb_path_query_array(old.commands, '$[*].op')
       and jsonb_path_query_array(new.commands, '$[*].target')
           = jsonb_path_query_array(old.commands, '$[*].target')
       and jsonb_path_query_array(new.commands, '$[*].item')
           = jsonb_path_query_array(old.commands, '$[*].item')
       and jsonb_path_query_array(new.commands, '$[*].field')
           = jsonb_path_query_array(old.commands, '$[*].field')
       and jsonb_path_query_array(new.commands, '$[*].base.items[*].id')
           = jsonb_path_query_array(old.commands, '$[*].base.items[*].id') then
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

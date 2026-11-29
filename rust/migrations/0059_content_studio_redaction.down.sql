-- Reverts 0059_content_studio_redaction to 0058's rules. Refused, before anything changes, while a
-- document's stored text is past 0058's bound (it would not fit back). Repeatable, and a no-op
-- when 0058's tables are gone.
do $$
declare
    previous_platform text := coalesce(current_setting('app.platform', true), '');
    held boolean := false;
begin
    if to_regclass('public.studio_edits') is null then
        execute 'drop function if exists public.studio_log_redacted(jsonb)';
        execute 'drop function if exists public.studio_log_redacted_value(jsonb)';
        return;
    end if;
    perform set_config('app.platform', 'on', true);
    execute 'lock table studio_edits in share row exclusive mode';
    execute $q$select exists (select 1 from studio_edits where octet_length(data::text) > 262144)$q$
        into held;
    perform set_config('app.platform', previous_platform, true);
    if held then
        raise exception 'down refused: an edit document is larger than 0058 holds; export studio_edits first';
    end if;
    execute 'alter table studio_edits drop constraint if exists studio_edits_data_rule';
    execute $q$alter table studio_edits add constraint studio_edits_data_rule
        check (jsonb_typeof(data) = 'object' and octet_length(data::text) <= 262144)$q$;
    execute 'alter table studio_runs drop constraint if exists studio_runs_redacted_rule';
    execute $q$
        create or replace function studio_runs_finished_fixed() returns trigger
        language plpgsql as $f$
        begin
            if old.status <> 'running' then
                if tg_op = 'UPDATE'
                   and old.redacted_at is null and new.redacted_at is not null
                   and new.prompt is null and new.params is null and new.summary is null
                   and (new.workspace_id, new.id, new.project_id, new.node, new.aspect, new.step,
                        new.actor, new.agent_connection_id, new.api_key_id, new.user_id, new.tool,
                        new.model_id, new.model_key, new.job_kind, new.status, new.cost_minor,
                        new.currency, new.cost_basis, new.deviation, new.inputs, new.outputs,
                        new.error_code, new.request_key, new.started_at, new.finished_at,
                        new.revision)
                       is not distinct from
                       (old.workspace_id, old.id, old.project_id, old.node, old.aspect, old.step,
                        old.actor, old.agent_connection_id, old.api_key_id, old.user_id, old.tool,
                        old.model_id, old.model_key, old.job_kind, old.status, old.cost_minor,
                        old.currency, old.cost_basis, old.deviation, old.inputs, old.outputs,
                        old.error_code, old.request_key, old.started_at, old.finished_at,
                        old.revision)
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
        $f$
    $q$;
    execute $q$
        create or replace function studio_edit_log_immutable() returns trigger
        language plpgsql as $f$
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
        $f$
    $q$;
    execute 'drop function if exists public.studio_log_redacted(jsonb)';
    execute 'drop function if exists public.studio_log_redacted_value(jsonb)';
end $$;

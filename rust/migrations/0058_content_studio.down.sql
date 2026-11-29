-- Reverts 0058_content_studio: drops the five content studio tables (their indexes, policies and
-- triggers go with them) and the two trigger functions. Refused, before anything changes, while
-- anything a person did is in them: an edit document holding an override or a person's own
-- render (`renders.*.by = 'person'`), a run recording a person's own work (`actor = 'person'`),
-- or the workspace's default models (the owner's choice): it would be lost with no way back.
-- Export `studio_edits`, `studio_edit_log`, `studio_runs` and `studio_model_settings` first. The
-- tables force row-level security, so the guard looks with `app.platform` on, with the tables
-- locked, and puts the setting back as it was. Only for undoing this release before the next one
-- writes these tables; never a step of a binary rollback (design 2026-11-29 §13.4: the tables
-- stay, unread). Repeatable: a no-op when already reverted.
do $$
declare
    previous_platform text := coalesce(current_setting('app.platform', true), '');
    held boolean := false;
begin
    perform set_config('app.platform', 'on', true);
    if to_regclass('public.studio_edits') is not null then
        execute 'lock table studio_edits in share row exclusive mode';
        execute $q$select exists (select 1 from studio_edits
                    where jsonb_typeof(data->'overrides') = 'array'
                      and jsonb_array_length(data->'overrides') > 0)$q$
            into held;
        if held then
            raise exception 'down refused: an edit document holds a person''s changes; export studio_edits first';
        end if;
        execute $q$select exists (select 1 from studio_edits e,
                    jsonb_each(case when jsonb_typeof(e.data->'renders') = 'object'
                                    then e.data->'renders' else '{}'::jsonb end) r
                    where r.value->>'by' = 'person')$q$
            into held;
        if held then
            raise exception 'down refused: an edit document holds a person''s own render; export studio_edits first';
        end if;
    end if;
    if to_regclass('public.studio_model_settings') is not null then
        execute 'lock table studio_model_settings in share row exclusive mode';
        execute $q$select exists (select 1 from studio_model_settings
                    where jsonb_typeof(data->'defaults') = 'object'
                      and data->'defaults' <> '{}'::jsonb)$q$
            into held;
        if held then
            raise exception 'down refused: the workspace chose default models; export studio_model_settings first';
        end if;
    end if;
    if to_regclass('public.studio_runs') is not null then
        execute 'lock table studio_runs in share row exclusive mode';
        execute $q$select exists (select 1 from studio_runs where actor = 'person')$q$ into held;
        if held then
            raise exception 'down refused: a run records a person''s own work; export studio_runs first';
        end if;
    end if;
    perform set_config('app.platform', previous_platform, true);
end $$;
drop table if exists studio_model_settings;
drop table if exists studio_models;
drop table if exists studio_runs;
drop table if exists studio_edit_log;
drop table if exists studio_edits;
drop function if exists studio_runs_finished_fixed();
drop function if exists studio_edit_log_immutable();

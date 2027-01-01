-- The fields a business adds to the main record of a module, and what each record says in them
-- (`jt_app::usecases::own_fields`, issue #784). One table of values for every module, beside the
-- module's own tables, which know nothing of them. Repeatable.
create table if not exists module_fields (
    workspace_id uuid not null references workspaces (id) on delete cascade,
    module_id text not null check (char_length(module_id) between 1 and 80),
    -- The fields in their order, those taken off too: a value of one that is hidden stays.
    fields jsonb not null check (jsonb_typeof(fields) = 'array'),
    updated_at timestamptz not null,
    primary key (workspace_id, module_id)
);
create table if not exists module_field_values (
    workspace_id uuid not null references workspaces (id) on delete cascade,
    module_id text not null check (char_length(module_id) between 1 and 80),
    record_id uuid not null,
    data jsonb not null check (jsonb_typeof(data) = 'object'),
    updated_at timestamptz not null,
    primary key (workspace_id, module_id, record_id)
);

alter table module_fields enable row level security;
alter table module_fields force row level security;
drop policy if exists module_fields_ws on module_fields;
create policy module_fields_ws on module_fields
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid);
alter table module_field_values enable row level security;
alter table module_field_values force row level security;
drop policy if exists module_field_values_ws on module_field_values;
create policy module_field_values_ws on module_field_values
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid);

-- A record that is deleted takes its values with it, whoever deletes it.
create or replace function jt_own_fields_gone() returns trigger language plpgsql as $$
begin
    delete from module_field_values
        where workspace_id = old.workspace_id and module_id = tg_argv[0] and record_id = old.id;
    return null;
end $$;
do $$
declare
    pair text[];
begin
    foreach pair slice 1 in array array[
        ['strategy', 'knowledge_cards'],
        ['ideas', 'ideas'],
        ['content', 'studio_production_projects'],
        ['social', 'studio_slots'],
        ['materials', 'studio_materials'],
        ['design', 'designs'],
        ['ads', 'ads_campaigns'],
        ['prospects', 'prospects'],
        ['outreach', 'outreach_campaigns'],
        ['inbox', 'people'],
        ['calls', 'call_sessions'],
        ['sales', 'sales_orders'],
        ['results', 'results_reviews']
    ] loop
        execute format('drop trigger if exists jt_own_fields_gone on %I', pair[2]);
        execute format(
            'create trigger jt_own_fields_gone after delete on %I for each row '
            'execute function jt_own_fields_gone(%L)', pair[2], pair[1]);
    end loop;
end $$;

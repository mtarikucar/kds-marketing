-- The business's own logo (`brand_logo` in a material's stored document): a real genel material no
-- human has to free. A constraint only, repeatable: replaced by name; no row is touched.
alter table studio_materials drop constraint if exists studio_materials_genel_rule;
alter table studio_materials add constraint studio_materials_genel_rule
    check (binding <> 'genel' or origin = 'ai_generated' or freed_at is not null
           or data @> '{"brand_logo": true}');

-- Reverts 0097_brand_logo: the constraint as 0021 left it. No row is deleted: the constraint is not
-- checked against the rows there are (`not valid`), so a logo stored meanwhile stays. Repeatable.
alter table studio_materials drop constraint if exists studio_materials_genel_rule;
alter table studio_materials add constraint studio_materials_genel_rule
    check (binding <> 'genel' or origin = 'ai_generated' or freed_at is not null)
    not valid;

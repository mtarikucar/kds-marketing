-- Takes the businesses' own fields away, with every value in them.
drop function if exists jt_own_fields_gone() cascade;
drop table if exists module_field_values;
drop table if exists module_fields;

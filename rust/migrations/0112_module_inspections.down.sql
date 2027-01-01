-- Forgets what the automatic inspections found; they run again.
alter table module_offer_versions drop column if exists inspection;

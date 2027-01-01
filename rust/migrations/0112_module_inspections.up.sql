-- What the automatic inspection found in a version of an offered module
-- (`jt_app::usecases::showcase_gate`); null for one that was not inspected yet. Repeatable.
alter table module_offer_versions add column if not exists inspection jsonb
    check (jsonb_typeof(inspection) = 'object');

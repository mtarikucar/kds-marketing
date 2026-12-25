-- What a Verimor cloud PBX tells of its calls (`verimor_pbx`, jt_verimor) is an inbound event like
-- NetGSM's, stored under its provider, `verimor`. A call's own events are found by their provider
-- ids (`verimor-call:<call uuid>:<scenario>`), so no column is added for them. Nothing else
-- changes: no row is written, moved or removed. Repeatable: the constraint is dropped if it exists
-- and added again.
alter table inbound_events drop constraint if exists inbound_events_provider_check;
alter table inbound_events add constraint inbound_events_provider_check
    check (provider in ('meta', 'netgsm', 'x', 'mail', 'tiktok', 'telegram', 'verimor'));

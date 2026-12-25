-- Reverts 0087_verimor_events: narrows inbound_events' provider check back to the providers before
-- Verimor's call events. Inbound events are never deleted (the append-only guard of
-- 0005_connectors), so once a Verimor event is stored the rollback is refused, before anything
-- changes, and this migration stays. The table is locked while it is checked. A no-op when
-- already reverted.
do $$ declare previous text; has_rows boolean; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    lock table inbound_events in share row exclusive mode;
    select exists(select 1 from inbound_events where provider = 'verimor') into has_rows;
    if has_rows then
        raise exception 'verimor events rollback refused: inbound_events holds verimor events, which are never deleted';
    end if;
    alter table inbound_events drop constraint if exists inbound_events_provider_check;
    alter table inbound_events add constraint inbound_events_provider_check
        check (provider in ('meta', 'netgsm', 'x', 'mail', 'tiktok', 'telegram'));
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

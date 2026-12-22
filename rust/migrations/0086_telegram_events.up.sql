-- Telegram's updates are inbound events (0081_telegram filed their person, but the events' own
-- provider check was left as 0018_tiktok_webhooks wrote it, so every message a customer wrote to
-- a connected bot was refused and never reached the inbox). They are stored under their provider,
-- `telegram`, beside the others. Nothing else changes. Repeatable: the constraint is dropped if it
-- exists and added again.
alter table inbound_events drop constraint if exists inbound_events_provider_check;
alter table inbound_events add constraint inbound_events_provider_check
    check (provider in ('meta', 'netgsm', 'x', 'mail', 'tiktok', 'telegram'));

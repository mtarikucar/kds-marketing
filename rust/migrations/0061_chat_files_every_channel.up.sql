-- Chat files on every Meta chat channel (`ports::message_media`, `usecases::inbox::media`): the
-- files customers and the business itself send on WhatsApp Cloud, Instagram and Messenger.
-- - Two more kinds: `audio` (a voice message among them) and `video`. A sticker or a GIF is an
--   `image` (its type, `image/webp` or `image/gif`, is its bytes').
-- - A file is found by what the provider named it with (`locator`): a media id (`media_id`,
--   WhatsApp, as before), or the address its inbound event names (`event`, Instagram and
--   Messenger, whose webhooks name an attachment only by `attachments[].payload.url`). The address
--   is never copied here: the media job reads it from the stored event (found by the message's
--   provider id) while the file is pending, so the person's erasure, which masks the event,
--   removes it too. Such a row never holds a media id.
-- - A file the provider echoes back (what the business sent from the phone apps) is an outbound
--   row whose bytes come from the provider (`outbound` + `provider`).
-- Every existing row keeps the rules (each is `media_id`, inbound from the provider or outbound
-- from an upload or the library). Additive: one column with a default, the checks widened.
-- Repeatable: every statement is guarded.
alter table message_media add column if not exists locator text not null default 'media_id';
alter table message_media drop constraint if exists message_media_kind_check;
alter table message_media add constraint message_media_kind_check
    check (kind in ('image', 'document', 'audio', 'video'));
alter table message_media drop constraint if exists message_media_locator_check;
alter table message_media add constraint message_media_locator_check
    check (locator in ('media_id', 'event'));
-- A customer's file comes from the provider; one of ours from an upload, the library, or the
-- provider's echo of what the business sent from its phone.
alter table message_media drop constraint if exists message_media_source_rule;
alter table message_media add constraint message_media_source_rule check (
    (direction = 'inbound' and source = 'provider')
    or (direction = 'outbound' and source in ('upload', 'material', 'provider')));
-- A file found by its event's address is the provider's and never holds a media id.
alter table message_media drop constraint if exists message_media_locator_rule;
alter table message_media add constraint message_media_locator_rule check (
    locator = 'media_id' or (source = 'provider' and provider_media_id is null));
-- A pending file names what to fetch: its media id, or its event's address.
alter table message_media drop constraint if exists message_media_pending_rule;
alter table message_media add constraint message_media_pending_rule check (
    state <> 'pending' or provider_media_id is not null or locator = 'event');

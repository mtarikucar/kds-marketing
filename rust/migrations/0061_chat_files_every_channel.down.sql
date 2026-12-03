-- Reverts 0061_chat_files_every_channel: `message_media` as 0055 made it. The release before reads
-- neither the `audio` and `video` kinds, nor a file found by its event's address, nor the
-- provider's echo of a file the business sent, nor an image kept as a GIF (it opens no GIF as an
-- image): those rows go first (as the platform, under the table's lock), then the column and the
-- widened checks. Their messages keep their text markers
-- (`[audio]`, `[video]`, `[sticker]`, ...), which the release before shows as text; the files
-- they kept stay in the file store, where its daily sweep of files no record keeps
-- (`studio_files_cleanup`) deletes them a day later, so none outlives the revert by more than
-- that. Every other row stays as it is. Repeatable: a no-op once reverted, or without the table.
do $$ declare previous text; begin
    if to_regclass('message_media') is null then
        return;
    end if;
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    lock table message_media in share row exclusive mode;
    if exists (select 1 from information_schema.columns where table_schema = current_schema()
               and table_name = 'message_media' and column_name = 'locator') then
        execute 'delete from message_media where kind in (''audio'', ''video'') '
             || 'or locator = ''event'' or (direction = ''outbound'' and source = ''provider'') '
             || 'or (kind = ''image'' and mime = ''image/gif'')';
    end if;
    alter table message_media drop constraint if exists message_media_locator_rule;
    alter table message_media drop constraint if exists message_media_locator_check;
    alter table message_media drop column if exists locator;
    alter table message_media drop constraint if exists message_media_kind_check;
    alter table message_media add constraint message_media_kind_check
        check (kind in ('image', 'document'));
    alter table message_media drop constraint if exists message_media_source_rule;
    alter table message_media add constraint message_media_source_rule check (
        (direction = 'inbound' and source = 'provider')
        or (direction = 'outbound' and source in ('upload', 'material')));
    alter table message_media drop constraint if exists message_media_pending_rule;
    alter table message_media add constraint message_media_pending_rule
        check (state <> 'pending' or provider_media_id is not null);
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

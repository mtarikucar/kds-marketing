-- Email files by their bytes (`usecases::inbox::attachments`): an inbound email's file whose
-- bytes are an image, an audio or a video the chat files are checked as is kept in the file store
-- with that type, and `mime` names it, so the inbox shows or plays it inline; every other email
-- file keeps `mime` null and stays `application/octet-stream` in the store, a download only (as
-- every row before this migration does). Only an inbound row that is not `skipped` names one.
-- The schema alone changes: no row is written, moved or removed. Repeatable: every statement is
-- guarded.
alter table mail_files add column if not exists mime text;
alter table mail_files drop constraint if exists mail_files_mime_check;
alter table mail_files add constraint mail_files_mime_check check (
    mime is null
    or (direction = 'inbound' and state <> 'skipped' and mime in (
        'image/jpeg', 'image/png', 'image/webp', 'image/gif',
        'audio/ogg', 'audio/amr', 'audio/wav', 'audio/mpeg', 'audio/aac', 'audio/mp4',
        'video/mp4', 'video/quicktime', 'video/3gpp', 'video/webm')));


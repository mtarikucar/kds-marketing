-- Reverts 0063_email_files_by_their_bytes: `mail_files` loses `mime`. The release before lists
-- every email file as a download and hands it out through the attachment address, which serves
-- any stored file as `application/octet-stream` with `Content-Disposition: attachment`, so a file
-- kept with its image, audio or video type is still only ever downloaded. Repeatable: a no-op
-- once reverted.
alter table mail_files drop constraint if exists mail_files_mime_check;
alter table mail_files drop column if exists mime;

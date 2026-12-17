-- Reverts 0075_studio_upload_links. Repeatable. Links not yet used stop working; an agent uploads
-- with `jeeta.studio.file_upload` (base64 or a public URL) as before.
drop table if exists studio_upload_links;

-- Reverts 0074_device_command_private. Repeatable. Private commands still queued would then be
-- shown with their value: none is left queued after five minutes.
alter table device_commands drop column if exists private;

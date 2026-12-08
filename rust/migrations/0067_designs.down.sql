-- Reverts 0067_designs: takes design.work off the system roles (it did not exist before; custom
-- roles and API keys keep what their workspaces gave them, and a release before skips a key it
-- does not know) and drops the work orders', the files', the versions' and the parts' tables,
-- their indexes and policies with them. The files' bytes stay in the file store until its sweep
-- of unreferenced files takes them. Nothing else is read or changed. A no-op when already
-- reverted.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles set permissions = array_remove(permissions, 'design.work')
        where is_system and 'design.work' = any (permissions);
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;
drop table if exists design_work_orders;
drop table if exists design_files;
drop table if exists design_versions;
drop table if exists designs;

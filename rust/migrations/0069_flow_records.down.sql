-- Reverts 0069_flow_records: takes flow.work off the system roles (it did not exist before;
-- custom roles and API keys keep what their workspaces gave them, and a release before skips a
-- key it does not know) and drops the receipts' and the records' tables, their indexes and
-- policies with them. Nothing else is read or changed. A no-op when already reverted.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles set permissions = array_remove(permissions, 'flow.work')
        where is_system and 'flow.work' = any (permissions);
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;
drop table if exists flow_receipts;
drop table if exists flow_records;

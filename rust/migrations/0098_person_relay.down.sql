-- Reverts 0098_person_relay: takes person.relay off the system roles (it did not exist before;
-- custom roles and API keys keep what their workspaces gave them, and a release before skips a
-- key it does not know). Nothing else is read or changed. A no-op when already reverted.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles set permissions = array_remove(permissions, 'person.relay')
        where is_system and 'person.relay' = any (permissions);
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

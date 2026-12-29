-- 0098_person_relay: the system roles gain person.relay, the permission by which an agent carries
-- out a step only a person may take, with that person's own yes (docs/adr/0003). Custom roles are
-- left to their workspaces. No table and no other row changes. Repeatable.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    update roles set permissions = array_append(permissions, 'person.relay')
        where is_system and key in ('owner', 'manager', 'rep')
          and not ('person.relay' = any (permissions));
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

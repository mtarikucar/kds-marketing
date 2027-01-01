-- Reverts 0110_module_copies. Repeatable. The release before knows no room: each becomes a suspended
-- workspace nobody is a member of, so that nothing runs in it and no record is deleted.
do $$
begin
    if exists (select 1 from information_schema.columns
               where table_schema = current_schema() and table_name = 'workspaces' and column_name = 'parent_id') then
        update workspaces set status = 'suspended' where parent_id is not null;
    end if;
end;
$$;
drop policy if exists agent_wakes_home on agent_wakes;
drop trigger if exists workspaces_accounts_follow on workspaces;
drop trigger if exists workspaces_room_stays on workspaces;
drop trigger if exists capabilities_account_at_home on capabilities;
drop index if exists capabilities_business_account;
alter table capabilities drop column if exists account_home;
drop function if exists accounts_follow();
drop function if exists room_stays();
drop function if exists account_at_home();
do $$
declare
    t text;
begin
    foreach t in array array['roles', 'memberships', 'api_keys', 'agent_connections'] loop
        execute format('drop policy if exists %I on %I', t || '_home_read', t);
        execute format('drop policy if exists %I on %I', t || '_home_lock', t);
        execute format('drop trigger if exists %I on %I', t || '_kept_at_home', t);
        execute format('drop trigger if exists %I on %I', t || '_made_at_home', t);
    end loop;
end;
$$;
drop function if exists made_at_home();
drop function if exists kept_at_home();
drop function if exists home_of(uuid);
drop policy if exists workspaces_rooms_read on workspaces;
drop policy if exists workspaces_rooms_change on workspaces;
drop index if exists workspaces_room_name;
drop index if exists workspaces_rooms;
alter table workspaces drop constraint if exists workspaces_room;
alter table workspaces drop column if exists closed_at;
alter table workspaces drop column if exists business_name;
alter table workspaces drop column if exists module_id;
alter table workspaces drop column if exists parent_id;

-- A module's further installations (`jt_app::usecases::copies`, docs/adr/0007): each is a room, a
-- workspace of its own under the business's, so that whatever keeps two businesses apart keeps two
-- installations apart. The business finds its rooms; a room reads the business's people, roles, keys
-- and connections, and writes none of them. Repeatable.

alter table workspaces add column if not exists parent_id uuid references workspaces (id) on delete cascade;
alter table workspaces add column if not exists module_id text;
-- What the room's customers are told the business is called; `name` tells the installation apart.
alter table workspaces add column if not exists business_name text;
-- Taken away: nothing runs in the room, and its records stand until it is deleted.
alter table workspaces add column if not exists closed_at timestamptz;

do $$
begin
    if not exists (select 1 from pg_constraint where conname = 'workspaces_room') then
        alter table workspaces add constraint workspaces_room
            check ((parent_id is null) = (module_id is null)
                and (parent_id is null) = (business_name is null)
                and (parent_id is not null or closed_at is null)
                and parent_id is distinct from id);
    end if;
end;
$$;
create index if not exists workspaces_rooms on workspaces (parent_id, module_id, created_at, id)
    where parent_id is not null;
-- Two installations standing side by side are told apart by their names.
create unique index if not exists workspaces_room_name on workspaces (parent_id, module_id, lower(name))
    where parent_id is not null and closed_at is null;

drop policy if exists workspaces_rooms_read on workspaces;
create policy workspaces_rooms_read on workspaces for select
    using (parent_id = nullif(current_setting('app.workspace_id', true), '')::uuid);
-- The business's status is its rooms' as well (`set_status`).
drop policy if exists workspaces_rooms_change on workspaces;
create policy workspaces_rooms_change on workspaces for update
    using (parent_id = nullif(current_setting('app.workspace_id', true), '')::uuid)
    with check (parent_id = nullif(current_setting('app.workspace_id', true), '')::uuid);

-- The workspace whose people and agents work in `ws`: a room's business, else `ws` itself.
create or replace function home_of(ws uuid) returns uuid language sql stable as $$
    select coalesce((select parent_id from workspaces where id = ws), ws)
$$;

-- A room taking one of its business's rows for its own would pass the room's own policy.
create or replace function kept_at_home() returns trigger language plpgsql as $$
begin
    raise insufficient_privilege using message = 'a room changes nothing of its business';
end;
$$;

-- Nor does it make one of its own, which the business would not see.
create or replace function made_at_home() returns trigger language plpgsql as $$
begin
    if home_of(new.workspace_id) <> new.workspace_id then
        raise insufficient_privilege using message = 'a room has no people, roles or keys of its own';
    end if;
    return new;
end;
$$;

do $$
declare
    t text;
begin
    foreach t in array array['roles', 'memberships', 'api_keys', 'agent_connections'] loop
        execute format('drop policy if exists %I on %I', t || '_home_read', t);
        execute format(
            'create policy %I on %I for select using (workspace_id = '
            '(select home_of(nullif(current_setting(''app.workspace_id'', true), '''')::uuid)))',
            t || '_home_read', t);
        -- A lock (`for update`) needs this policy; the check and the trigger below let no row be
        -- changed through it.
        execute format('drop policy if exists %I on %I', t || '_home_lock', t);
        execute format(
            'create policy %I on %I for update using (workspace_id = '
            '(select home_of(nullif(current_setting(''app.workspace_id'', true), '''')::uuid))) '
            'with check (false)',
            t || '_home_lock', t);
        execute format('drop trigger if exists %I on %I', t || '_kept_at_home', t);
        execute format(
            'create trigger %I before update on %I for each row '
            'when (old.workspace_id::text <> coalesce(nullif(current_setting(''app.workspace_id'', true), ''''), old.workspace_id::text)) '
            'execute function kept_at_home()',
            t || '_kept_at_home', t);
        execute format('drop trigger if exists %I on %I', t || '_made_at_home', t);
        execute format(
            'create trigger %I before insert on %I for each row execute function made_at_home()',
            t || '_made_at_home', t);
    end loop;
end;
$$;

-- Work in a room wakes the business's agents: their wake rows are kept from there too.
drop policy if exists agent_wakes_home on agent_wakes;
create policy agent_wakes_home on agent_wakes
    using (workspace_id = (select home_of(nullif(current_setting('app.workspace_id', true), '')::uuid)))
    with check (workspace_id = (select home_of(nullif(current_setting('app.workspace_id', true), '')::uuid)));

-- A room stays under the business that opened it, and a business never becomes a room.
create or replace function room_stays() returns trigger language plpgsql as $$
begin
    raise check_violation using message = 'a room stays where it was opened';
end;
$$;
drop trigger if exists workspaces_room_stays on workspaces;
create trigger workspaces_room_stays before update on workspaces for each row
    when (old.parent_id is distinct from new.parent_id or old.module_id is distinct from new.module_id)
    execute function room_stays();

-- An outside account is live once in a business, its open rooms included: two installations
-- answering the same customer would answer twice. `account_home` is the business that holds a room's
-- account; null is the row's own workspace, a room taken away included: it stands in nobody's way.
-- No backfill: row level security would hide every row from it.
alter table capabilities add column if not exists account_home uuid;
create or replace function account_at_home() returns trigger language plpgsql as $$
begin
    new.account_home := nullif(home_of(new.workspace_id), new.workspace_id);
    return new;
end;
$$;
drop trigger if exists capabilities_account_at_home on capabilities;
create trigger capabilities_account_at_home before insert on capabilities
    for each row execute function account_at_home();
create unique index if not exists capabilities_business_account
    on capabilities (coalesce(account_home, workspace_id), kind_key, external_id)
    where external_id is not null and status <> 'retired';

create or replace function accounts_follow() returns trigger language plpgsql as $$
begin
    update capabilities set account_home = case when new.closed_at is null then new.parent_id end
        where workspace_id = new.id;
    return null;
end;
$$;
drop trigger if exists workspaces_accounts_follow on workspaces;
create trigger workspaces_accounts_follow after update on workspaces for each row
    when (old.closed_at is distinct from new.closed_at)
    execute function accounts_follow();

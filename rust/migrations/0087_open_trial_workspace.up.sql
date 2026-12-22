-- One-off data fix, asked for by the owner of the platform on 2026-12-22: opens the trial workspace
-- registered that evening for proving every module on the live system. Its registration could not be
-- activated from /platform/payments, and no payment was ever made for it, so none is recorded: the
-- entitlement says `grandfathered`, the source for access without a payment.
--
-- It touches one workspace, and only when that workspace is beyond doubt: exactly one was registered
-- between 16:57 and 17:03 UTC by an owner who opened the verification link, and it is still waiting
-- for payment without an entitlement. admin@figurunica.com becomes a second owner of it. Repeatable:
-- once done (or in every other database, where no such workspace exists) it changes nothing.
do $$
declare
    previous text := current_setting('app.platform', true);
    found uuid[];
    trial uuid;
    grant_id uuid;
    joined integer;
begin
    perform set_config('app.platform', 'on', true);
    select array_agg(w.id) into found
    from workspaces w
    where w.created_at >= '2026-12-22T16:57:00Z' and w.created_at < '2026-12-22T17:03:00Z'
      and exists (
          select 1 from memberships m
          join roles r on r.id = m.role_id and r.is_system and r.key = 'owner'
          join email_verifications v on v.user_id = m.user_id and v.verified_at is not null
          where m.workspace_id = w.id and m.status = 'active'
      );
    if cardinality(found) = 1 then
        select w.id into trial from workspaces w
        where w.id = found[1] and w.status = 'pending_payment'
          and not exists (
              select 1 from workspace_entitlements e
              where e.workspace_id = w.id and e.revoked_at is null
          )
        for update;
    end if;
    if trial is not null then
        grant_id := md5('jeeta:trial:entitlement:' || trial::text)::uuid;
        insert into workspace_entitlements (id, workspace_id, source, confirmed_at, activated_at)
        values (grant_id, trial, 'grandfathered', now(), now());
        update workspaces set status = 'active' where id = trial;
        insert into memberships (id, workspace_id, user_id, role_id, status, created_at)
        select md5('jeeta:trial:membership:' || trial::text)::uuid, trial, u.id, r.id, 'active', now()
        from users u
        join roles r on r.workspace_id = trial and r.is_system and r.key = 'owner'
        where lower(u.email) = 'admin@figurunica.com'
        on conflict do nothing;
        get diagnostics joined = row_count;
        insert into ledger_entries
            (workspace_id, at, actor_kind, actor_component, action, subject_kind, subject_id, payload)
        values (trial, now(), 'system', 'migrations', 'billing.activated', 'entitlement',
                grant_id::text,
                jsonb_build_object('entitlement_id', grant_id, 'source', 'grandfathered',
                                   'owners_added', joined));
    end if;
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

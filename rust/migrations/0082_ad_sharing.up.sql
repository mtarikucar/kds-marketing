-- A person's decisions on being shared with ad platforms as an audience member
-- (`jt_inbox::AdShare`, `ports::compliance::AdShareRepo`): a purpose of its own beside the
-- contact-channel consents. Immutable rows; the latest decision stands. Additive: one new table,
-- nothing an existing row holds is read or changed, so it is safe on a live database. Repeatable.
create table if not exists ad_shares (
    workspace_id uuid not null references workspaces (id),
    id uuid primary key,
    person_id uuid not null,
    granted boolean not null,
    source text not null check (source in ('form','agent','import','iys_sync','customer')),
    at timestamptz not null,
    foreign key (person_id, workspace_id) references people (id, workspace_id)
);
create index if not exists ad_shares_person_idx on ad_shares (workspace_id, person_id, at desc, id desc);

alter table ad_shares enable row level security;
alter table ad_shares force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'ad_shares' and policyname = 'ad_shares_ws') then
        create policy ad_shares_ws on ad_shares
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

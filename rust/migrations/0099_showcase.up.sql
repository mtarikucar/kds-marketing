-- The showcase (`jt_app::usecases::showcase`): modules a business built and offers to others.
-- - `module_offers`: one per seller and module; `listed_version` is what other businesses see.
-- - `module_offer_versions`: what was sent to the showcase's reviewer, never changed afterwards.
-- - `module_quotes`: a business asking an offer's price; its buyer and its seller both see it.
-- - `module_takings`: what a business took. Its seller learns only how many there are.
-- Another workspace's rows open through policies of their own, for reading a listed offer and for
-- the two sides of a quote. Repeatable: every statement is guarded.

create table if not exists module_offers (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    module_id text not null check (char_length(module_id) between 2 and 64),
    latest_version int not null check (latest_version >= 1),
    listed_version int check (listed_version between 1 and latest_version),
    withdrawn boolean not null default false,
    created_at timestamptz not null,
    updated_at timestamptz not null,
    constraint module_offers_module_unique unique (workspace_id, module_id),
    constraint module_offers_workspace_id_unique unique (workspace_id, id)
);
create index if not exists module_offers_listed on module_offers (updated_at desc, id)
    where listed_version is not null and not withdrawn;

create table if not exists module_offer_versions (
    workspace_id uuid not null references workspaces (id),
    offer_id uuid not null,
    version int not null check (version >= 1),
    seller_name text not null,
    title text not null check (char_length(title) between 1 and 120),
    summary text not null check (char_length(summary) between 1 and 600),
    pricing jsonb not null check (jsonb_typeof(pricing) = 'object'),
    note text not null check (char_length(note) <= 500),
    package jsonb not null check (jsonb_typeof(package) = 'object'),
    digest text not null check (digest ~ '^[0-9a-f]{64}$'),
    state text not null check (state in ('pending', 'listed', 'refused')),
    reason text check (char_length(reason) <= 500),
    decided_by uuid,
    decided_at timestamptz,
    created_at timestamptz not null,
    primary key (offer_id, version),
    constraint module_offer_versions_offer_fkey foreign key (workspace_id, offer_id)
        references module_offers (workspace_id, id) on delete cascade
);
create index if not exists module_offer_versions_pending on module_offer_versions (created_at)
    where state = 'pending';

create table if not exists module_quotes (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    seller_workspace_id uuid not null references workspaces (id),
    offer_id uuid not null references module_offers (id),
    title text not null,
    buyer_name text not null,
    message text not null check (char_length(message) between 1 and 1000),
    state text not null check (state in ('asked', 'answered', 'accepted', 'open', 'closed')),
    price_minor bigint check (price_minor >= 0),
    answer text check (char_length(answer) <= 1000),
    created_at timestamptz not null,
    updated_at timestamptz not null,
    constraint module_quotes_priced check (state in ('asked', 'closed') or price_minor is not null)
);
create unique index if not exists module_quotes_one_open on module_quotes (workspace_id, offer_id)
    where state <> 'closed';
create index if not exists module_quotes_seller on module_quotes (seller_workspace_id, created_at desc);

create table if not exists module_takings (
    workspace_id uuid not null references workspaces (id),
    offer_id uuid not null references module_offers (id),
    seller_workspace_id uuid not null references workspaces (id),
    version int not null check (version >= 1),
    module_id text not null,
    taken_at timestamptz not null,
    updated_at timestamptz not null,
    primary key (workspace_id, offer_id)
);
create index if not exists module_takings_offer on module_takings (offer_id);

alter table module_offers enable row level security;
alter table module_offers force row level security;
alter table module_offer_versions enable row level security;
alter table module_offer_versions force row level security;
alter table module_quotes enable row level security;
alter table module_quotes force row level security;
alter table module_takings enable row level security;
alter table module_takings force row level security;

drop policy if exists module_offers_ws on module_offers;
create policy module_offers_ws on module_offers
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
           or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                or current_setting('app.platform', true) = 'on');
drop policy if exists module_offers_listed on module_offers;
create policy module_offers_listed on module_offers for select
    using (nullif(current_setting('app.workspace_id', true), '') is not null
           and listed_version is not null
           -- An offer taken off the showcase stays open to a business its seller opened it to.
           and (not withdrawn or exists (
               select 1 from module_quotes q
               where q.offer_id = module_offers.id and q.state = 'open'
                 and q.workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)));

drop policy if exists module_offer_versions_ws on module_offer_versions;
create policy module_offer_versions_ws on module_offer_versions
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
           or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                or current_setting('app.platform', true) = 'on');
drop policy if exists module_offer_versions_listed on module_offer_versions;
create policy module_offer_versions_listed on module_offer_versions for select
    using (nullif(current_setting('app.workspace_id', true), '') is not null
           and exists (select 1 from module_offers o
                       where o.id = offer_id and o.listed_version = version));

drop policy if exists module_quotes_ws on module_quotes;
create policy module_quotes_ws on module_quotes
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
           or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                or current_setting('app.platform', true) = 'on');
-- The seller reads the quotes it was asked for and answers them.
drop policy if exists module_quotes_seller_reads on module_quotes;
create policy module_quotes_seller_reads on module_quotes for select
    using (seller_workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid);
drop policy if exists module_quotes_seller_answers on module_quotes;
create policy module_quotes_seller_answers on module_quotes for update
    using (seller_workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)
    with check (seller_workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid);

drop policy if exists module_takings_ws on module_takings;
create policy module_takings_ws on module_takings
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
           or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                or current_setting('app.platform', true) = 'on');
drop policy if exists module_takings_seller on module_takings;
create policy module_takings_seller on module_takings for select
    using (seller_workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid);

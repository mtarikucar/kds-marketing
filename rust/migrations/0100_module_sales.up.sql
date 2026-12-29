-- Paid modules on the showcase (`jt_app::usecases::showcase_sales`):
-- - `module_payout_accounts`: who is paid for what a business sells.
-- - `module_orders`: a module being bought. Its buyer adds it, its buyer and, once it is paid, its
--   seller read it, and the platform alone moves it on: a payment company's notice does, not a workspace.
-- - `module_takings` learns of trials: a module on trial, and one taken out again.
-- A paid order opens its offer to its buyer as an opened quote does. Repeatable.

alter table module_takings add column if not exists trial_until timestamptz;
alter table module_takings add column if not exists ended boolean not null default false;
create index if not exists module_takings_trials on module_takings (trial_until)
    where trial_until is not null and not ended;

create table if not exists module_payout_accounts (
    workspace_id uuid primary key references workspaces (id),
    name text not null check (char_length(name) between 1 and 120),
    iban text not null check (iban ~ '^TR[0-9]{24}$'),
    address text not null check (char_length(address) between 1 and 400),
    contact text not null check (char_length(contact) between 1 and 200),
    updated_at timestamptz not null
);

create table if not exists module_orders (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    seller_workspace_id uuid not null references workspaces (id),
    offer_id uuid not null references module_offers (id),
    title text not null,
    seller_name text not null,
    seller_address text not null,
    seller_contact text not null,
    amount_minor bigint not null check (amount_minor > 0),
    seller_minor bigint not null check (seller_minor between 0 and amount_minor),
    payer_name text not null,
    payer_email text not null,
    payer_phone text not null,
    payer_address text not null,
    state text not null check (state in ('waiting', 'paid', 'refunding', 'refunded')),
    attempts int not null default 0 check (attempts between 0 and 99),
    paid_no text,
    paid_at timestamptz,
    installed_at timestamptz,
    transfer text not null check (transfer in ('none', 'sending', 'sent', 'arrived')),
    transfer_reason text,
    created_at timestamptz not null,
    updated_at timestamptz not null,
    constraint module_orders_paid check (state = 'waiting' or (paid_no is not null and paid_at is not null))
);
create index if not exists module_orders_buyer on module_orders (workspace_id, created_at desc);
create index if not exists module_orders_seller on module_orders (seller_workspace_id, created_at desc);
create index if not exists module_orders_money on module_orders (paid_at desc) where state <> 'waiting';

alter table module_payout_accounts enable row level security;
alter table module_payout_accounts force row level security;
alter table module_orders enable row level security;
alter table module_orders force row level security;

drop policy if exists module_payout_accounts_ws on module_payout_accounts;
create policy module_payout_accounts_ws on module_payout_accounts
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
           or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                or current_setting('app.platform', true) = 'on');

drop policy if exists module_orders_ws on module_orders;
create policy module_orders_ws on module_orders
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
           or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                or current_setting('app.platform', true) = 'on');
drop policy if exists module_orders_seller on module_orders;
create policy module_orders_seller on module_orders for select
    using (seller_workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid and state <> 'waiting');
-- A buyer only opens an order; whatever moves money or the module on is the platform's to write.
drop policy if exists module_orders_opened on module_orders;
create policy module_orders_opened on module_orders as restrictive for insert
    with check (state = 'waiting' or current_setting('app.platform', true) = 'on');
drop policy if exists module_orders_moved on module_orders;
create policy module_orders_moved on module_orders as restrictive for update
    using (current_setting('app.platform', true) = 'on');
drop policy if exists module_orders_kept on module_orders;
create policy module_orders_kept on module_orders as restrictive for delete
    using (current_setting('app.platform', true) = 'on');

drop policy if exists module_offers_listed on module_offers;
create policy module_offers_listed on module_offers for select
    using (nullif(current_setting('app.workspace_id', true), '') is not null
           and listed_version is not null
           -- An offer taken off the showcase stays open to a business its seller opened it to and
           -- to one that paid for it.
           and (not withdrawn
                or exists (
                    select 1 from module_quotes q
                    where q.offer_id = module_offers.id and q.state = 'open'
                      and q.workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)
                or exists (
                    select 1 from module_orders b
                    where b.offer_id = module_offers.id and b.state = 'paid'
                      and b.workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)));

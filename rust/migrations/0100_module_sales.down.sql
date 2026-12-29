-- Reverts 0100_module_sales. Repeatable. The orders and the payout accounts are dropped; a module
-- already in a workspace stays there.
drop policy if exists module_offers_listed on module_offers;
create policy module_offers_listed on module_offers for select
    using (nullif(current_setting('app.workspace_id', true), '') is not null
           and listed_version is not null
           and (not withdrawn or exists (
               select 1 from module_quotes q
               where q.offer_id = module_offers.id and q.state = 'open'
                 and q.workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid)));
drop table if exists module_orders;
drop table if exists module_payout_accounts;
drop index if exists module_takings_trials;
alter table module_takings drop column if exists ended;
alter table module_takings drop column if exists trial_until;

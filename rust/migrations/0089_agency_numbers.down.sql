-- Reverts 0089_agency_numbers. Repeatable. The answers to where a customer heard of the business,
-- the site's counts and the cards' owners and check days are dropped; the orders and the cards
-- stay. A tools budget becomes a cash budget, which the release before reads.
alter table sales_orders drop column if exists heard_from;
drop table if exists site_days;
drop table if exists knowledge_card_checks;
update budget_items set kind = 'cash' where kind = 'tools';
alter table budget_items drop constraint if exists budget_items_kind_check;
alter table budget_items add constraint budget_items_kind_check
    check (kind in ('cash', 'ad_budget', 'sms_budget', 'agent_quota', 'agent_hours', 'consumable'));

-- Reverts 0099_showcase. Repeatable. The offers, their versions, the quotes and the record of who
-- took what are dropped; a module already taken stays in the business that took it.
drop table if exists module_takings;
-- The offers' policy reads the quotes.
drop policy if exists module_offers_listed on module_offers;
drop table if exists module_quotes;
drop table if exists module_offer_versions;
drop table if exists module_offers;

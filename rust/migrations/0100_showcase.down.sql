-- Reverts 0100_showcase. Repeatable. The offers, their versions, the quotes and the record of who
-- took what are dropped; a module already taken stays in the business that took it.
drop table if exists module_takings;
drop table if exists module_quotes;
drop table if exists module_offer_versions;
drop table if exists module_offers;

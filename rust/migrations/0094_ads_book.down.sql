-- Reverts 0094_ads_book. Repeatable. The tax, the saved invoices and the last looks are dropped;
-- the campaigns stay as they are.
drop table if exists ads_books;

-- Reverts 0092_board. Repeatable. The competitors, trends, campaigns, series, hashtag sets,
-- searched words, examples, proofs, writing rules, profiles and the codes on orders are dropped;
-- the ideas, which only name a campaign or a series, and the orders stay.
alter table sales_orders drop column if exists code;
drop table if exists board_records;

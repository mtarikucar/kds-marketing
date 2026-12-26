-- Reverts 0089_sales_heard_from. Repeatable. The answers are dropped with their column; the orders stay.
alter table sales_orders drop column if exists heard_from;

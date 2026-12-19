-- Reverts 0078_sales. Repeatable. The sales module's stages, orders and approvals are dropped;
-- journeys, quotes and sales recorded as won are untouched.
drop table if exists approvals;
drop table if exists sales_orders;
drop table if exists sales_settings;

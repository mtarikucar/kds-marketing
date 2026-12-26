-- Reverts 0089_customer_thanks: what customers answered goes with its column; the files they sent
-- stay in the library with the permission kept on each. A no-op when already reverted.
alter table if exists sales_orders drop column if exists thanks;
alter table if exists sales_settings drop column if exists ask_customers;

-- A done order's customer is asked once for a video and a word (`sales.order_thanks`). Whether a
-- workspace asks at all is off until a person turns it on, because it writes to customers. What
-- was asked and answered, and the permission given, is kept on the order; null: nothing yet. No
-- row is rewritten. Repeatable.
alter table sales_settings add column if not exists ask_customers boolean not null default false;
alter table sales_orders add column if not exists thanks jsonb;

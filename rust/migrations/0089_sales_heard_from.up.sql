-- Where an order's customer says they heard of the business (`usecases::sales::HEARD_FROM`): asked on
-- every order, empty until somebody asked. Additive and repeatable: an existing order keeps all it
-- holds.
alter table sales_orders add column if not exists heard_from text
    check (heard_from ~ '^[a-z_]{2,32}$');

-- What the reports still missed. Additive and repeatable; no row is moved.
--
-- Where an order's customer says they heard of the business (`usecases::sales::HEARD_FROM`): asked
-- on every order, empty until somebody asked.
alter table sales_orders add column if not exists heard_from text
    check (heard_from ~ '^[a-z_]{2,32}$');

-- Visits of the business's own site and things put in its cart, counted by day and by where the
-- visitor came from (`usecases::results::site`). Counts only: nothing here tells one visitor from
-- another.
create table if not exists site_days (
    workspace_id uuid not null references workspaces (id) on delete cascade,
    day date not null,
    source text not null check (source ~ '^[a-z_]{2,32}$'),
    visits bigint not null default 0 check (visits >= 0),
    carts bigint not null default 0 check (carts >= 0),
    last_at timestamptz not null,
    primary key (workspace_id, day, source)
);
alter table site_days enable row level security;
alter table site_days force row level security;
drop policy if exists site_days_ws on site_days;
create policy site_days_ws on site_days
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on');

-- Who answers for a card of the knowledge base and when somebody last said it is still right
-- (`usecases::knowledge::checks`). A card without a row is its last writer's, checked when it was
-- written.
create table if not exists knowledge_card_checks (
    workspace_id uuid not null,
    card_id uuid not null,
    owner_user_id uuid,
    checked_at timestamptz,
    every_days integer not null check (every_days between 7 and 365),
    primary key (workspace_id, card_id),
    foreign key (workspace_id, card_id)
        references knowledge_cards (workspace_id, id) on delete cascade
);
alter table knowledge_card_checks enable row level security;
alter table knowledge_card_checks force row level security;
drop policy if exists knowledge_card_checks_ws on knowledge_card_checks;
create policy knowledge_card_checks_ws on knowledge_card_checks
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on');

-- Money for tools and subscriptions has a kind of its own beside advertising and production.
alter table budget_items drop constraint if exists budget_items_kind_check;
alter table budget_items add constraint budget_items_kind_check
    check (kind in ('cash', 'ad_budget', 'sms_budget', 'agent_quota', 'agent_hours', 'consumable',
                    'tools'));

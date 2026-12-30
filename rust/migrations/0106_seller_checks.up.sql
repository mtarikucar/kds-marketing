-- Whose identity the showcase's reviewer checked, once per business
-- (`jt_app::usecases::showcase::check_seller`), and who its owners were then: a new owner is checked
-- anew. The platform alone reads and writes it. Repeatable.

create table if not exists seller_checks (
    seller_workspace_id uuid primary key references workspaces (id) on delete cascade,
    who text not null check (char_length(who) between 1 and 500),
    owners jsonb not null,
    by_user uuid not null,
    at timestamptz not null
);

alter table seller_checks enable row level security;
alter table seller_checks force row level security;
drop policy if exists seller_checks_ws on seller_checks;
create policy seller_checks_ws on seller_checks
    using (current_setting('app.platform', true) = 'on')
    with check (current_setting('app.platform', true) = 'on');

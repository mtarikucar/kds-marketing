-- The past-results module's reviews and notices (`usecases::results::{reviews, watch}`,
-- `ports::results`): a review is a report over a period (the month's, the quarter's, an account
-- audit, ...), the numbers the system read and the words its writer gave; a notice is something
-- the people who run the workspace should know the same day; `results_work_seen` is since when an
-- item of the work list waits. Additive: three new tables, nothing an existing row holds is read
-- or changed, so it is safe on a live database. Repeatable.
create table if not exists results_reviews (
    workspace_id uuid not null references workspaces (id),
    id uuid not null,
    kind text not null,
    until_day date not null,
    written_at timestamptz not null,
    data jsonb not null,
    primary key (workspace_id, id),
    unique (workspace_id, kind, until_day)
);
create index if not exists results_reviews_latest_idx
    on results_reviews (workspace_id, until_day desc, written_at desc);

create table if not exists results_notices (
    workspace_id uuid not null references workspaces (id),
    key text not null,
    at timestamptz not null,
    cleared_at timestamptz,
    data jsonb not null,
    primary key (workspace_id, key)
);
create index if not exists results_notices_at_idx on results_notices (workspace_id, at desc);

create table if not exists results_work_seen (
    workspace_id uuid not null references workspaces (id),
    key text not null,
    first_at timestamptz not null,
    primary key (workspace_id, key)
);

alter table results_reviews enable row level security;
alter table results_reviews force row level security;
alter table results_notices enable row level security;
alter table results_notices force row level security;
alter table results_work_seen enable row level security;
alter table results_work_seen force row level security;

drop policy if exists results_reviews_ws on results_reviews;
create policy results_reviews_ws on results_reviews
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on');
drop policy if exists results_notices_ws on results_notices;
create policy results_notices_ws on results_notices
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on');
drop policy if exists results_work_seen_ws on results_work_seen;
create policy results_work_seen_ws on results_work_seen
    using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on')
    with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
            or current_setting('app.platform', true) = 'on');

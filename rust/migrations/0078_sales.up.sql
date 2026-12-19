-- The sales module (`usecases::sales`, `ports::sales`): the workspace's own stages after a sale,
-- the orders that go through them and the approvals a customer or a person gives on anything shown
-- to them (one table for every module that asks for one). Additive: three new tables, nothing an
-- existing row holds is read or changed, so it is safe on a live database. Repeatable.
create table if not exists sales_settings (
    workspace_id uuid primary key references workspaces (id),
    stages jsonb not null check (jsonb_typeof(stages) = 'array'),
    updated_at timestamptz not null
);

create table if not exists sales_orders (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    journey_id uuid not null,
    request_key text not null check (char_length(request_key) between 1 and 200),
    product text not null check (char_length(product) <= 300),
    amount_minor bigint not null check (amount_minor > 0),
    currency text not null check (currency ~ '^[A-Z]{3}$'),
    paid_minor bigint not null default 0 check (paid_minor >= 0),
    stage text not null check (char_length(stage) between 1 and 32),
    history jsonb not null default '[]' check (jsonb_typeof(history) = 'array'),
    created_at timestamptz not null,
    updated_at timestamptz not null,
    closed_at timestamptz,
    cancelled boolean not null default false,
    unique (workspace_id, request_key),
    foreign key (journey_id, workspace_id) references journeys (id, workspace_id)
);
create index if not exists sales_orders_recent on sales_orders (workspace_id, updated_at desc);
create index if not exists sales_orders_journey on sales_orders (workspace_id, journey_id);

create table if not exists approvals (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    subject_kind text not null check (char_length(subject_kind) between 1 and 32),
    subject_id text not null check (char_length(subject_id) between 1 and 200),
    version text not null check (char_length(version) between 1 and 60),
    file_ref text check (char_length(file_ref) <= 2000),
    question text not null default '' check (char_length(question) <= 1000),
    asked_by jsonb not null,
    asked_at timestamptz not null,
    answer text check (answer in ('approved', 'changes', 'rejected')),
    approver jsonb,
    note text not null default '' check (char_length(note) <= 1000),
    answered_at timestamptz
);
create index if not exists approvals_subject on approvals (workspace_id, subject_kind, subject_id, asked_at);

alter table sales_settings enable row level security;
alter table sales_settings force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'sales_settings' and policyname = 'sales_settings_ws') then
        create policy sales_settings_ws on sales_settings
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;
alter table sales_orders enable row level security;
alter table sales_orders force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'sales_orders' and policyname = 'sales_orders_ws') then
        create policy sales_orders_ws on sales_orders
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;
alter table approvals enable row level security;
alter table approvals force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'approvals' and policyname = 'approvals_ws') then
        create policy approvals_ws on approvals
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

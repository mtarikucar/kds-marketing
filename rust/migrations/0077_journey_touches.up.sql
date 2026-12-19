-- Kaynak izi (`ports::inbox::TouchRow`): where a customer came from, one row per ad, post, lead
-- form or link the platform named on a message or lead, kept per journey so a sale can be traced
-- to what brought it. Holds no customer content: the platform's ids, its own link and headline,
-- and a click id (erasure clears it with the reference). Additive: one new table, nothing an
-- existing row holds is read or changed, so it is safe on a live database. Repeatable.
create table if not exists journey_touches (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id),
    journey_id uuid not null,
    conversation_id uuid,
    capability_id uuid,
    channel text not null check (char_length(channel) between 1 and 64),
    kind text not null check (char_length(kind) between 1 and 64),
    ad_id text check (char_length(ad_id) <= 200),
    post_id text check (char_length(post_id) <= 200),
    source_url text check (char_length(source_url) <= 2000),
    headline text check (char_length(headline) <= 500),
    click_id text check (char_length(click_id) <= 500),
    reference text check (char_length(reference) <= 500),
    event_key text not null check (char_length(event_key) between 1 and 300),
    at timestamptz not null,
    unique (workspace_id, event_key),
    foreign key (journey_id, workspace_id) references journeys (id, workspace_id)
);
create index if not exists journey_touches_journey on journey_touches (workspace_id, journey_id, at);
create index if not exists journey_touches_ad on journey_touches (workspace_id, ad_id, at) where ad_id is not null;

alter table journey_touches enable row level security;
alter table journey_touches force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'journey_touches' and policyname = 'journey_touches_ws') then
        create policy journey_touches_ws on journey_touches
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

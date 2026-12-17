-- An agent's upload link (`usecases::studio::upload_links`): a short-lived, single-use address an
-- agent's own shell sends a local file to (`PUT /mcp/upload/<token>`), so a generated photo never
-- passes through the model as base64. Additive: one new table, nothing an existing row holds is
-- read or changed, so it is safe on a live database. Repeatable: every statement is guarded.
--
-- The token is never stored, only its hex SHA-256 (`token_hash`). A link is bound to its workspace,
-- the API key that issued it (an OAuth grant's backing key too) and that key's agent connection,
-- and to the file it names (`request_key`, `filename`, `mime`). Nothing accumulates: a link is
-- deleted when it is used, expired ones go whenever a link is issued or used, and one key holds at
-- most a few live links.
create table if not exists studio_upload_links (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id) on delete cascade,
    token_hash text not null unique,
    api_key_id uuid not null references api_keys (id) on delete cascade,
    connection_id uuid not null,
    request_key text not null check (char_length(request_key) between 1 and 200),
    filename text not null check (char_length(filename) between 1 and 255),
    mime text not null check (char_length(mime) between 1 and 200),
    created_at timestamptz not null,
    expires_at timestamptz not null,
    check (expires_at > created_at)
);
create index if not exists studio_upload_links_key on studio_upload_links (api_key_id, expires_at);
create index if not exists studio_upload_links_expiry on studio_upload_links (expires_at);

alter table studio_upload_links enable row level security;
alter table studio_upload_links force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'studio_upload_links' and policyname = 'studio_upload_links_ws') then
        create policy studio_upload_links_ws on studio_upload_links
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

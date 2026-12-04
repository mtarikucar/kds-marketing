-- The MCP endpoint's OAuth 2.1 authorization server (`usecases::mcp_oauth`): the requests waiting
-- for a person's consent, the grants people approved, their authorization codes and their tokens.
-- Additive: four new tables, nothing an existing row holds is read or changed, so it is safe on a
-- live database. Repeatable: every statement is guarded.
--
-- No secret is stored in the clear: a request's handle and consent token, a code and a token are
-- kept as the hex SHA-256 of their value, as API keys are.

-- A pending authorization request, made before anyone chose a workspace: platform-wide, read and
-- written only by the platform bundle (no `workspace_id`; a request for one workspace's own MCP
-- address names its slug in `locked_slug`). Deleted when it is decided, or by the next request
-- after it expired: the authorization endpoint's rate limit bounds how many can exist.
create table if not exists mcp_oauth_requests (
    id uuid primary key,
    handle_hash text not null unique,
    client_id text not null,
    client_name text not null,
    redirect_uri text not null,
    state text,
    code_challenge text not null,
    resource text not null,
    locked_slug text,
    -- The permission keys the client asked for; null when it named none this server knows.
    requested text[],
    -- The signed-in person who opened the consent page first; nobody else may decide it.
    user_id uuid references users (id) on delete cascade,
    consent_hash text,
    created_at timestamptz not null,
    expires_at timestamptz not null
);
create index if not exists mcp_oauth_requests_expires on mcp_oauth_requests (expires_at);

-- A person's approval of one client in one workspace. Backed by an API key row of its own
-- (`api_key_id`: scopes = the granted permissions, issued by the approver), through which the
-- connection acts as an API key's agent does; revoking that key revokes the grant. A revoked grant
-- stays (with its revoked key) as the record; one whose code was never redeemed
-- (`redeemed_at` null) is deleted with its key by the workspace's next approval a day later.
create table if not exists mcp_oauth_grants (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id) on delete cascade,
    api_key_id uuid not null unique references api_keys (id) on delete cascade,
    client_id text not null,
    client_name text not null,
    resource text not null,
    approved_by uuid not null references users (id),
    approved_at timestamptz not null,
    redeemed_at timestamptz,
    revoked_at timestamptz,
    revoke_reason text check (revoke_reason in ('revoked', 'code_reuse', 'refresh_reuse')),
    check ((revoked_at is null) = (revoke_reason is null))
);
create index if not exists mcp_oauth_grants_workspace on mcp_oauth_grants (workspace_id, approved_at);

-- A single-use authorization code, bound to its grant, redirect URI, PKCE challenge and resource.
-- Kept a day past its expiry (so a late reuse is still seen), then deleted by the workspace's next
-- approval; all of a grant's go when it is revoked.
create table if not exists mcp_oauth_codes (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id) on delete cascade,
    grant_id uuid not null references mcp_oauth_grants (id) on delete cascade,
    code_hash text not null unique,
    redirect_uri text not null,
    code_challenge text not null,
    resource text not null,
    created_at timestamptz not null,
    expires_at timestamptz not null,
    used_at timestamptz
);
create index if not exists mcp_oauth_codes_grant on mcp_oauth_codes (workspace_id, grant_id);

-- An access or refresh token of a grant. Bounded where it is made: issuing tokens deletes the
-- grant's expired ones and refresh tokens retired more than a day ago, and keeps at most 10 live
-- access tokens, 5 live and 10 retired refresh tokens per grant; revoking the grant deletes all.
-- `rotated_at` marks a refresh token retired by rotation (honoured again for a short grace,
-- `grace_uses` times at most); one retired otherwise (superseded, dropped by the bound) has it
-- null. `parent_id` is the refresh token a refresh token was issued from (null for a grant's first
-- pair): rotating one retires its live siblings as superseded. No foreign key: a parent may be
-- deleted by the bound before its children.
create table if not exists mcp_oauth_tokens (
    id uuid primary key,
    workspace_id uuid not null references workspaces (id) on delete cascade,
    grant_id uuid not null references mcp_oauth_grants (id) on delete cascade,
    kind text not null check (kind in ('access', 'refresh')),
    token_hash text not null unique,
    created_at timestamptz not null,
    expires_at timestamptz not null,
    retired_at timestamptz,
    rotated_at timestamptz,
    grace_uses integer not null default 0 check (grace_uses between 0 and 3),
    parent_id uuid,
    check (rotated_at is null or (retired_at is not null and kind = 'refresh'))
);
create index if not exists mcp_oauth_tokens_grant on mcp_oauth_tokens (workspace_id, grant_id);

alter table mcp_oauth_grants enable row level security;
alter table mcp_oauth_grants force row level security;
alter table mcp_oauth_codes enable row level security;
alter table mcp_oauth_codes force row level security;
alter table mcp_oauth_tokens enable row level security;
alter table mcp_oauth_tokens force row level security;
do $$
begin
    if not exists (select 1 from pg_policies where tablename = 'mcp_oauth_grants' and policyname = 'mcp_oauth_grants_ws') then
        create policy mcp_oauth_grants_ws on mcp_oauth_grants
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
    if not exists (select 1 from pg_policies where tablename = 'mcp_oauth_codes' and policyname = 'mcp_oauth_codes_ws') then
        create policy mcp_oauth_codes_ws on mcp_oauth_codes
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
    if not exists (select 1 from pg_policies where tablename = 'mcp_oauth_tokens' and policyname = 'mcp_oauth_tokens_ws') then
        create policy mcp_oauth_tokens_ws on mcp_oauth_tokens
            using (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                   or current_setting('app.platform', true) = 'on')
            with check (workspace_id = nullif(current_setting('app.workspace_id', true), '')::uuid
                        or current_setting('app.platform', true) = 'on');
    end if;
end;
$$;

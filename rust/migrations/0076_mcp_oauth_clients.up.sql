-- The MCP endpoint's dynamically registered OAuth clients (RFC 7591, `usecases::mcp_oauth`): a
-- public client that cannot name a Client ID Metadata Document (Gemini CLI, several IDEs)
-- registers itself at `POST /oauth/register` and gets a `client_id` of its own. Additive: one new
-- table, nothing an existing row holds is read or changed, so it is safe on a live database.
-- Repeatable: every statement is guarded. No row is inserted or deleted here.
--
-- Platform-wide, like `mcp_oauth_requests`: a client registers before anyone chose a workspace,
-- and is read and written only by the platform bundle. It holds no secret (a public client, no
-- client authentication); its name is what the client said of itself, shown on the consent page
-- as unverified. Nothing accumulates: each registration deletes the clients no authorization
-- request named within a day of registering, and those no authorization request named for longer
-- than a grant can live; the registration endpoint's rate limits bound the rest.
create table if not exists mcp_oauth_clients (
    client_id text primary key check (char_length(client_id) between 1 and 100),
    client_name text not null check (char_length(client_name) <= 256),
    redirect_uris text[] not null check (cardinality(redirect_uris) between 1 and 10),
    created_at timestamptz not null,
    last_used_at timestamptz
);
create index if not exists mcp_oauth_clients_unused on mcp_oauth_clients (created_at)
    where last_used_at is null;
create index if not exists mcp_oauth_clients_used on mcp_oauth_clients (last_used_at);

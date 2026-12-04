-- Reverts 0064_mcp_oauth. The release before has no OAuth: its MCP endpoint takes API keys only,
-- so every Claude connector approved since stops working, and the requests, codes and tokens are
-- of no use to it. The API key rows behind the grants stay (ordinary rows of `api_keys` no bearer
-- can present) but are revoked first, so the release before lists them as revoked keys, not as
-- live ones. Repeatable: every statement is guarded.
do $$
declare
    previous_platform text := coalesce(current_setting('app.platform', true), '');
begin
    if to_regclass('mcp_oauth_grants') is not null then
        -- Both tables have forced row-level security: read and write them platform-wide.
        perform set_config('app.platform', 'on', true);
        update api_keys set status = 'revoked', revoked_at = now()
         where status = 'active' and id in (select api_key_id from mcp_oauth_grants);
        perform set_config('app.platform', previous_platform, true);
    end if;
end;
$$;
drop table if exists mcp_oauth_tokens;
drop table if exists mcp_oauth_codes;
drop table if exists mcp_oauth_grants;
drop table if exists mcp_oauth_requests;

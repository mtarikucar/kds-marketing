-- Reverts 0076_mcp_oauth_clients. Repeatable. Clients that registered themselves can no longer
-- start an authorization (they register again against a release that has the table); grants
-- already approved through them keep working, since a grant carries its client's id itself.
drop table if exists mcp_oauth_clients;

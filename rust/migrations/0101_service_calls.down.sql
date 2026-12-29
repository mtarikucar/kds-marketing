-- Reverts 0101_service_calls. Repeatable. The calls are dropped; the services stay in the module
-- registry, which the release before reads without them.
drop table if exists service_calls;

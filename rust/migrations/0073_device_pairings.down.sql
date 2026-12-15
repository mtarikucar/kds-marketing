-- Reverts 0073_device_pairings. Repeatable. Bridges then pair only with a key issued in the panel,
-- as before; keys already paired stay in api_keys.
drop table if exists device_pairings;

-- Reverts 0108_module_snapshots. Repeatable. The kept states are lost; the records themselves stay.
drop table if exists module_snapshots;

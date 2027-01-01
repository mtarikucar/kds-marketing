-- Reverts 0109_module_holds. Repeatable. Every module is at its newest version again, unless its
-- business chose an earlier one.
drop table if exists module_holds;

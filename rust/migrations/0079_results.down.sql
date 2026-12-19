-- Reverts 0079_results. Repeatable. The past-results module's goal is dropped; the result, sale
-- and learning records it read and wrote stay where they are.
drop table if exists results_settings;

-- Reverts 0088_results_reviews. Repeatable. The reviews, the notices and the work list's ages are
-- dropped; the results, the learnings and the goal they were read from stay where they are.
drop table if exists results_work_seen;
drop table if exists results_notices;
drop table if exists results_reviews;

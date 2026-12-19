-- Reverts 0077_journey_touches. Repeatable. The kept sources of journeys are dropped; journeys,
-- messages and leads are untouched.
drop table if exists journey_touches;

-- Reverts 0093_business_setup. Repeatable. Two-step sign-in ends for everybody who turned it on
-- (their password still signs them in), and the welcome forms, the access checks and the requests
-- about personal data are dropped; the notes and cards made from them stay.
drop table if exists workspace_setups;
drop table if exists user_two_step;

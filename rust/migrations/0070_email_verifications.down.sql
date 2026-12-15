-- Reverts 0070_email_verifications. Repeatable. Every account then signs in without a verified
-- email, as before.
drop table if exists email_verifications;

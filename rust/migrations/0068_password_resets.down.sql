-- Reverts 0068_password_resets. The release before has no self-service password recovery, so
-- the reset links already mailed stop working; nothing else is read or changed. Repeatable.
drop table if exists password_resets;

-- Reverts 0071_fix_e12_owner_email: nothing. The corrected address stays (it was a typo fix, and
-- putting the typo back would lock the owner out). Repeatable.
select 1;

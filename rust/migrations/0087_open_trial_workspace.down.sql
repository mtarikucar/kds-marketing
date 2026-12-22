-- Reverts 0087_open_trial_workspace: nothing. The workspace stays open and its owners stay; access is
-- taken away by revoking the entitlement on /platform/payments, which keeps the record. Repeatable.
select 1;

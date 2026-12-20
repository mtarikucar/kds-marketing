-- Reverts 0082_ad_sharing. Repeatable. The ad-sharing decisions are dropped; an audience already
-- made at an ad platform stays there.
drop table if exists ad_shares;

-- Reverts 0106_seller_checks. Repeatable. Every seller is checked again after going forward.
drop table if exists seller_checks;

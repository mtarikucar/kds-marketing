-- Reverts 0095_instagram_unified_flow: the constraint as 0072 left it. No row is deleted: the new
-- constraint is not checked against the rows there are (`not valid`), so a sign-in that was
-- pending stays until its 30 minutes are over. Repeatable.
alter table oauth_pending drop constraint if exists oauth_pending_flow_check;
alter table oauth_pending add constraint oauth_pending_flow_check
    check (flow is null or flow in ('whatsapp_business_app', 'google_mail', 'microsoft_mail'))
    not valid;

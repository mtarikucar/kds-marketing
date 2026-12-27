-- Instagram Unified Login (Meta's "Instagram API with Unified Login"): a pending sign-in may name
-- the variant `instagram_unified`. The credential it brings stays sealed in
-- `capabilities.connector_sealed`; no table changes and no row is touched. A constraint only,
-- repeatable: replaced by name.
alter table oauth_pending drop constraint if exists oauth_pending_flow_check;
alter table oauth_pending add constraint oauth_pending_flow_check
    check (flow is null or flow in ('whatsapp_business_app', 'google_mail', 'microsoft_mail',
                                    'instagram_unified'));

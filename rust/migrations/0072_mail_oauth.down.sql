-- Reverts 0072_mail_oauth: the constraints as 0066 (provider, app) and 0023 (flow) left them. The
-- pending mail sign-ins go first (they expire within 30 minutes; the release before cannot complete
-- them). Mailboxes already connected that way are not touched: the release before reads their
-- sealed credential without the refresh token and their probe fails until they are connected again
-- with a password. Repeatable.
do $$ declare previous text; begin
    previous := current_setting('app.platform', true);
    perform set_config('app.platform', 'on', true);
    delete from oauth_pending where provider = 'mail';
    alter table oauth_pending drop constraint if exists oauth_pending_provider_check;
    alter table oauth_pending add constraint oauth_pending_provider_check
        check (provider in ('meta', 'netgsm', 'x', 'tiktok', 'linkedin', 'google'));
    alter table oauth_pending drop constraint if exists oauth_pending_app_check;
    alter table oauth_pending add constraint oauth_pending_app_check
        check (app in ('meta', 'instagram', 'x', 'tiktok', 'linkedin', 'google', 'tiktok_ads', 'tiktok_dm'));
    alter table oauth_pending drop constraint if exists oauth_pending_flow_check;
    alter table oauth_pending add constraint oauth_pending_flow_check
        check (flow is null or flow in ('whatsapp_business_app'));
    perform set_config('app.platform', coalesce(previous, ''), true);
end $$;

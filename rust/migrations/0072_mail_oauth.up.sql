-- Mail sign-in with Google and Microsoft (owner 2026-12-15: Gmail and Outlook sign in with their
-- provider instead of IMAP/SMTP passwords): a mailbox is connected through an OAuth flow of the
-- provider `mail`, signed in with the Google app (`google_mail`) or the Microsoft app
-- (`microsoft_mail`), each the flow variant of the same name. The credential stays sealed in
-- `capabilities.connector_sealed` (a mailbox holding a refresh token instead of a password); no
-- table changes. Constraints only, repeatable: each is replaced by name.
alter table oauth_pending drop constraint if exists oauth_pending_provider_check;
alter table oauth_pending add constraint oauth_pending_provider_check
    check (provider in ('meta', 'netgsm', 'x', 'tiktok', 'linkedin', 'google', 'mail'));
alter table oauth_pending drop constraint if exists oauth_pending_app_check;
alter table oauth_pending add constraint oauth_pending_app_check
    check (app in ('meta', 'instagram', 'x', 'tiktok', 'linkedin', 'google', 'tiktok_ads', 'tiktok_dm',
                   'google_mail', 'microsoft_mail'));
alter table oauth_pending drop constraint if exists oauth_pending_flow_check;
alter table oauth_pending add constraint oauth_pending_flow_check
    check (flow is null or flow in ('whatsapp_business_app', 'google_mail', 'microsoft_mail'));

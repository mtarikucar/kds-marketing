-- Email verification for panel sign-in (`usecases::auth::register`, `login`, `verify_email`,
-- `resend_verification`): at most one row per user, written when the account is registered while
-- the platform's account mailbox is configured. Additive: one new table, nothing an existing row
-- holds is read or changed, so it is safe on a live database. Repeatable: every statement is
-- guarded.
--
-- A user with no row here is verified: every account registered before this migration has none,
-- so none of them is asked to verify. A user whose row has `verified_at` unset may not sign in
-- until they open the mailed link. Not a tenant table: a user belongs to no single workspace, as
-- `users`, `sessions` and `password_resets` do not. The link's token is never stored, only its hex
-- SHA-256 (`token_hash`); a resend replaces it, so only the latest link works. The resend cooldown
-- reads `sent_at`, and the platform's hourly cap counts rows by it.
create table if not exists email_verifications (
    user_id uuid primary key references users (id) on delete cascade,
    token_hash text not null unique,
    sent_at timestamptz not null,
    expires_at timestamptz not null,
    verified_at timestamptz,
    check (expires_at > sent_at)
);
create index if not exists email_verifications_sent on email_verifications (sent_at);

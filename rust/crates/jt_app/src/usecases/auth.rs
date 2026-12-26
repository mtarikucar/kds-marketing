//! Panel authentication: registration, login, logout, resolving a session token into a
//! [`Principal`], `me`, switching the current workspace, and the [`Ctx`] of a signed-in user.
//!
//! A session token is [`SESSION_TOKEN_BYTES`] random bytes (base64url) handed to the client once;
//! only its [`hash_token`] is stored. A session lasts [`SESSION_LIFETIME`] from the moment it is
//! opened.
//!
//! A person who forgot their password asks for a reset link ([`request_password_reset`]); it is
//! mailed from the platform's own mailbox (`PlatformAppConfig::account_mailbox`) and sets a new
//! password once ([`reset_password`]). The link's token is [`RESET_TOKEN_BYTES`] random bytes,
//! stored only as its [`hash_token`], and lives [`RESET_LIFETIME`].
//!
//! While the account mailbox is configured, a new account must verify its email before it can
//! sign in: [`register`] mails a link instead of opening a session, [`login`] refuses the account
//! (`FORBIDDEN`, `details.reason = "email_unverified"`) until the link is opened, [`verify_email`]
//! opens the link and signs the person in, and [`resend_verification`] mails a fresh one. A user
//! with no verification row (every account registered before verification existed, and any
//! registered while account mail is not configured) is verified.

use std::fmt;
use std::sync::Arc;

use jt_ledger::{Actor, LedgerEntry};
use jt_tenancy::{
    Email, MembershipId, RoleDef, RoleId, SessionId, SystemRole, UserId, WorkspaceId,
    WorkspaceStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::{Deps, action, hash_token, invalid, required};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::connectors::{ACCOUNT_MAIL_SCOPE, MailMessage};
use crate::ports::connectors::{AccountMailbox, MailSender};
use crate::ports::{
    EmailVerificationRow, MembershipView, PasswordResetRow, SessionRow, UserRepos, UserRow,
};

/// How long a session lasts from the moment it is opened.
pub const SESSION_LIFETIME: Duration = Duration::days(30);
/// The shortest acceptable password, counted in characters.
pub const MIN_PASSWORD_CHARS: usize = 10;
/// Random bytes in a session token.
pub const SESSION_TOKEN_BYTES: usize = 32;
/// How long a password reset link works from the moment it is mailed.
pub const RESET_LIFETIME: Duration = Duration::minutes(30);
/// Random bytes in a password reset token.
pub const RESET_TOKEN_BYTES: usize = 32;
/// The most reset links one user is mailed within [`RESET_WINDOW`]; more requests are answered
/// alike and mail nothing.
pub const RESET_PER_USER: u64 = 3;
/// The most reset links the platform mails within [`RESET_WINDOW`], everybody's together.
pub const RESET_TOTAL: u64 = 100;
/// The window the reset caps count in.
pub const RESET_WINDOW: Duration = Duration::hours(1);

/// How long an email verification link works from the moment it is mailed.
pub const VERIFY_LIFETIME: Duration = Duration::hours(48);
/// Random bytes in an email verification token.
pub const VERIFY_TOKEN_BYTES: usize = 32;
/// The shortest wait between two verification links to one user; a resend asked for sooner is
/// answered alike and mails nothing.
pub const VERIFY_RESEND_COOLDOWN: Duration = Duration::minutes(2);
/// The most verification links the platform mails within [`RESET_WINDOW`], everybody's together;
/// past it an account is still registered, and its link is mailed when it is resent later.
pub const VERIFY_TOTAL: u64 = 200;

/// Random bytes behind a workspace slug's suffix: three bytes are four base64url characters.
const SLUG_SUFFIX_BYTES: usize = 3;
/// Characters in a workspace slug's suffix.
const SLUG_SUFFIX_LEN: usize = 4;
/// The longest slug stem taken from a workspace name, in characters.
const SLUG_STEM_MAX: usize = 40;
/// Registration attempts before a clashing slug is reported.
const SLUG_ATTEMPTS: usize = 3;

/// The single answer to every failed login, so it never reveals whether an email is registered.
const INVALID_CREDENTIALS: &str = "invalid credentials";
/// The single answer to every unusable session token.
const INVALID_SESSION: &str = "the session is invalid or has expired";
const NOT_A_MEMBER: &str = "not an active member of this workspace";
const EMAIL_TAKEN: &str = "email is already registered";
/// The single answer to an unknown, expired or spent reset token.
const INVALID_RESET: &str = "the reset link is invalid or has expired";
/// The answer to a right password on an account whose email is not verified yet.
const EMAIL_UNVERIFIED: &str = "the email address is not verified yet";
/// The single answer to an unknown or expired verification token.
const INVALID_VERIFY: &str = "the verification link is invalid or has expired";

// ---------------------------------------------------------------------------------------------
// Inputs and outputs
// ---------------------------------------------------------------------------------------------

/// What registration asks for. `Debug` masks the password.
#[derive(Clone, Deserialize)]
pub struct RegisterInput {
    pub email: String,
    pub password: String,
    pub display_name: String,
    pub workspace_name: String,
}

impl fmt::Debug for RegisterInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisterInput")
            .field("email", &self.email)
            .field("password", &"***")
            .field("display_name", &self.display_name)
            .field("workspace_name", &self.workspace_name)
            .finish()
    }
}

/// What login asks for. `Debug` masks the password.
#[derive(Clone, Deserialize)]
pub struct LoginInput {
    pub email: String,
    pub password: String,
    /// The code of the second step, for a person who turned it on (`usecases::two_step`).
    #[serde(default)]
    pub code: Option<String>,
}

impl fmt::Debug for LoginInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginInput")
            .field("email", &self.email)
            .field("password", &"***")
            .finish()
    }
}

/// What asking for a password reset link takes.
#[derive(Clone, Debug, Deserialize)]
pub struct ForgotPasswordInput {
    pub email: String,
    /// The panel's language (`tr` or `en`), the mail's language; anything else is Turkish.
    pub lang: Option<String>,
}

/// What setting a new password through a reset link takes. `Debug` masks both.
#[derive(Clone, Deserialize)]
pub struct ResetPasswordInput {
    /// The plaintext token from the link.
    pub token: String,
    pub password: String,
}

impl fmt::Debug for ResetPasswordInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResetPasswordInput")
            .field("token", &"***")
            .field("password", &"***")
            .finish()
    }
}

/// What asking for a fresh verification link takes.
#[derive(Clone, Debug, Deserialize)]
pub struct ResendVerificationInput {
    pub email: String,
    /// The panel's language (`tr` or `en`), the mail's language; anything else is Turkish.
    pub lang: Option<String>,
}

/// What registering ended in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegisterOut {
    /// The account is ready and signed in (account mail is not configured, so no verification
    /// is asked for).
    SignedIn(SessionOut),
    /// The account is stored and a verification link was mailed to `email`; nobody is signed in
    /// until it is opened.
    VerificationSent { email: Email },
}

impl RegisterOut {
    /// The session, if registering opened one.
    pub fn session(self) -> Option<SessionOut> {
        match self {
            RegisterOut::SignedIn(session) => Some(session),
            RegisterOut::VerificationSent { .. } => None,
        }
    }
}

/// What opening a verification link ended in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifyOut {
    /// The email is now verified and the person is signed in.
    SignedIn(SessionOut),
    /// The email was verified already, by this link or another; nobody is signed in.
    AlreadyVerified,
}

/// The signed-in user as the panel shows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MeOut {
    pub user_id: UserId,
    pub email: Email,
    pub display_name: String,
    /// The workspace the session works in, if any.
    pub current_workspace: Option<WorkspaceId>,
    /// The user's active memberships, oldest first.
    pub memberships: Vec<MembershipView>,
}

/// A newly opened session. `Debug` masks the token.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionOut {
    /// The plaintext token ([`SESSION_TOKEN_BYTES`] random bytes, base64url): handed to the client
    /// once and never stored.
    pub token: String,
    pub expires_at: OffsetDateTime,
    pub me: MeOut,
}

impl fmt::Debug for SessionOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionOut")
            .field("token", &"***")
            .field("expires_at", &self.expires_at)
            .field("me", &self.me)
            .finish()
    }
}

/// The user behind a live session, resolved for one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Principal {
    pub session_id: SessionId,
    pub user_id: UserId,
    pub email: Email,
    pub display_name: String,
    /// The session's current workspace, kept only while the user is an active member there.
    pub current_workspace: Option<WorkspaceId>,
    /// The user's active memberships, oldest first.
    pub memberships: Vec<MembershipView>,
}

// ---------------------------------------------------------------------------------------------
// Use cases
// ---------------------------------------------------------------------------------------------

/// Registers a user together with a new workspace they own; signs them in, or mails them a link
/// to verify their email first.
///
/// The email is normalised by `Email::parse`, the password needs at least
/// [`MIN_PASSWORD_CHARS`] characters, and the display and workspace names are trimmed and must not
/// be empty; each refusal is `VALIDATION` with `details.field` naming the input. An email that is
/// already registered is `CONFLICT`.
///
/// One user-level transaction stores the user, the workspace (`PendingPayment`; slug = a stem of
/// its name, `-`, four random lowercase letters or digits), its three system roles, the user's
/// active owner membership and the `auth.register` ledger entry. If the slug is taken, the whole
/// transaction is retried with a new suffix, up to three attempts in all.
///
/// While account mail is configured, the transaction stores an unverified email verification
/// instead of a session, and the link is mailed after commit ([`RegisterOut::VerificationSent`]);
/// otherwise it opens the user's first session ([`RegisterOut::SignedIn`]).
///
/// `lang` is the panel's language (`tr` or `en`), the verification mail's; anything else is
/// Turkish.
pub async fn sign_up(
    deps: &Deps,
    input: RegisterInput,
    lang: Option<&str>,
) -> Result<RegisterOut, AppError> {
    let email = Email::parse(&input.email).map_err(|e| invalid("email", &e.to_string()))?;
    if input.password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(invalid(
            "password",
            &format!("password must be at least {MIN_PASSWORD_CHARS} characters"),
        ));
    }
    let display_name = required("display_name", &input.display_name)?;
    let workspace_name = required("workspace_name", &input.workspace_name)?;
    // Hashing is slow and needs no connection, so it runs before any transaction opens.
    let password_hash = deps.hasher.hash(&input.password).await?;
    let account = NewAccount {
        stem: slug_stem(&workspace_name),
        email,
        password_hash,
        display_name,
        workspace_name,
    };
    let mail = account_mail(deps);
    for _ in 0..SLUG_ATTEMPTS {
        match register_once(deps, &account, mail.as_ref()).await {
            Ok(Registered::SignedIn(out)) => return Ok(RegisterOut::SignedIn(out)),
            Ok(Registered::Unverified { user, token, send }) => {
                if let (true, Some(mail)) = (send, mail) {
                    mail_verification_link(deps, mail, &user, &token, lang);
                }
                return Ok(RegisterOut::VerificationSent { email: user.email });
            }
            Err(Attempt::Failed(e)) => return Err(e),
            Err(Attempt::SlugTaken) => {}
        }
    }
    Err(AppError::conflict(
        "no free workspace address was found; please try again",
    ))
}

/// [`sign_up`] for a caller that needs the session: registers and signs in. Where account mail is
/// configured the account is stored and its verification link mailed, but nobody is signed in,
/// so the answer is `FORBIDDEN` with `details.reason = "email_unverified"`, as [`login`]'s is.
pub async fn register(deps: &Deps, input: RegisterInput) -> Result<SessionOut, AppError> {
    sign_up(deps, input, None)
        .await?
        .session()
        .ok_or_else(email_unverified)
}

/// Opens a session for the user with this email and password. Its current workspace is the
/// user's oldest active membership, if any.
///
/// An unknown email, a wrong password and a malformed email are all `UNAUTHENTICATED` with the
/// same message, and an unknown email still costs one password hash, so neither the answer nor
/// (roughly) its timing tells whether the email is registered.
///
/// A person who signs in in two steps gives a code too; its refusals are
/// `usecases::two_step`'s (`FORBIDDEN`, `details.reason` starting with `two_step_`).
pub async fn login(deps: &Deps, input: LoginInput) -> Result<SessionOut, AppError> {
    let Ok(email) = Email::parse(&input.email) else {
        return Err(invalid_credentials());
    };
    // The account is read in a transaction of its own, closed before the slow verification.
    let user = {
        let mut repos = deps.uow.user().await?;
        repos.users().find_by_email(&email).await?
    };
    let Some(user) = user else {
        // The hash is discarded: it only spends the time a verification would.
        let _ = deps.hasher.hash(&input.password).await;
        return Err(invalid_credentials());
    };
    if !deps
        .hasher
        .verify(&input.password, &user.password_hash)
        .await?
    {
        return Err(invalid_credentials());
    }

    let now = deps.clock.now();
    // Known only to whoever gave the right password.
    super::two_step::check(deps, user.id, input.code.as_deref(), now).await?;
    let mut repos = deps.uow.user().await?;
    if repos
        .email_verifications()
        .find_by_user(user.id)
        .await?
        .is_some_and(|v| v.verified_at.is_none())
    {
        return Err(email_unverified());
    }
    let session = signed_in_session(deps, repos.as_mut(), user, now).await?;
    repos.commit().await?;
    Ok(session)
}

/// Opens the verification link with this token: verifies the user's email and signs them in.
///
/// An unknown token, or one whose link expired (`expires_at` not after now) before it was
/// opened, is `VALIDATION` with `details.field = "token"`, always with the same message. A link
/// of an email that is verified already (opened twice, say) answers
/// [`VerifyOut::AlreadyVerified`] and opens no session. Verifying is conditional on
/// `verified_at` being unset, so of two racing opens one signs in.
pub async fn verify_email(deps: &Deps, token: &str) -> Result<VerifyOut, AppError> {
    let token = token.trim();
    if token.is_empty() || token.len() > 256 {
        return Err(invalid_verify());
    }
    let now = deps.clock.now();
    let mut repos = deps.uow.user().await?;
    let row = repos
        .email_verifications()
        .find_by_token_hash(&hash_token(token))
        .await?
        .ok_or_else(invalid_verify)?;
    if row.verified_at.is_some() {
        return Ok(VerifyOut::AlreadyVerified);
    }
    if row.expires_at <= now {
        return Err(invalid_verify());
    }
    if repos
        .email_verifications()
        .mark_verified(row.user_id, now)
        .await?
        == 0
    {
        return Ok(VerifyOut::AlreadyVerified);
    }
    let user = repos
        .users()
        .find_by_id(row.user_id)
        .await?
        .ok_or_else(invalid_verify)?;
    let session = signed_in_session(deps, repos.as_mut(), user, now).await?;
    repos.commit().await?;
    tracing::info!("an email address was verified");
    Ok(VerifyOut::SignedIn(session))
}

/// Mails a fresh verification link to the user with this email, if they have one waiting.
///
/// The answer never says whether the email is registered or verified: an unknown email, a
/// verified one, one whose last link went out less than [`VERIFY_RESEND_COOLDOWN`] ago, and any
/// past the platform's [`VERIFY_TOTAL`] per hour, get the same `Ok` and no mail. A malformed email
/// is `VALIDATION` (`details.field = "email"`), and a server without account mail answers
/// `UPSTREAM_UNAVAILABLE`. The new link replaces the old one, which stops working.
pub async fn resend_verification(
    deps: &Deps,
    input: ResendVerificationInput,
) -> Result<(), AppError> {
    let email = Email::parse(&input.email).map_err(|e| invalid("email", &e.to_string()))?;
    let Some(mail) = account_mail(deps) else {
        tracing::warn!("a verification link was asked for, but account mail is not configured");
        return Err(account_mail_unavailable());
    };
    let now = deps.clock.now();
    let mut repos = deps.uow.user().await?;
    let Some(user) = repos.users().find_by_email(&email).await? else {
        return Ok(());
    };
    let Some(row) = repos.email_verifications().find_by_user(user.id).await? else {
        return Ok(());
    };
    if row.verified_at.is_some() || row.sent_at + VERIFY_RESEND_COOLDOWN > now {
        return Ok(());
    }
    if repos
        .email_verifications()
        .count_sent_since(now - RESET_WINDOW)
        .await?
        >= VERIFY_TOTAL
    {
        tracing::warn!("a verification link was refused: the platform's hourly cap is reached");
        return Ok(());
    }
    let token = deps.tokens.token(VERIFY_TOKEN_BYTES);
    repos
        .email_verifications()
        .put(EmailVerificationRow {
            user_id: user.id,
            token_hash: hash_token(&token),
            sent_at: now,
            expires_at: now + VERIFY_LIFETIME,
            verified_at: None,
        })
        .await?;
    repos.commit().await?;
    mail_verification_link(deps, mail, &user, &token, input.lang.as_deref());
    Ok(())
}

/// Revokes the session with this token, at the clock's time. An unknown or already revoked
/// token is a successful no-op.
pub async fn logout(deps: &Deps, token: &str) -> Result<(), AppError> {
    let mut repos = deps.uow.user().await?;
    let Some(session) = repos
        .sessions()
        .find_by_token_hash(&hash_token(token))
        .await?
    else {
        return Ok(());
    };
    repos
        .sessions()
        .revoke(session.id, deps.clock.now())
        .await?;
    repos.commit().await
}

/// The principal behind a session token. An unknown, revoked or expired (`expires_at` not after
/// now) token is `UNAUTHENTICATED`, always with the same message.
///
/// Memberships are read afresh; a current workspace in which the user is no longer an active
/// member is dropped.
pub async fn resolve_session(deps: &Deps, token: &str) -> Result<Principal, AppError> {
    let now = deps.clock.now();
    let mut repos = deps.uow.user().await?;
    let session = repos
        .sessions()
        .find_by_token_hash(&hash_token(token))
        .await?
        .ok_or_else(invalid_session)?;
    if session.revoked_at.is_some() || session.expires_at <= now {
        return Err(invalid_session());
    }
    let user = repos
        .users()
        .find_by_id(session.user_id)
        .await?
        .ok_or_else(invalid_session)?;
    let memberships = repos.memberships_of_user(user.id).await?;
    let current_workspace = session
        .current_workspace_id
        .filter(|ws| memberships.iter().any(|m| m.workspace_id == *ws));
    Ok(Principal {
        session_id: session.id,
        user_id: user.id,
        email: user.email,
        display_name: user.display_name,
        current_workspace,
        memberships,
    })
}

/// The signed-in user as the panel shows them.
///
/// It takes [`Deps`] like every use case, so adapters call them all alike, but reads nothing:
/// `principal` was resolved for this request.
pub fn me(_deps: &Deps, principal: &Principal) -> MeOut {
    MeOut {
        user_id: principal.user_id,
        email: principal.email.clone(),
        display_name: principal.display_name.clone(),
        current_workspace: principal.current_workspace,
        memberships: principal.memberships.clone(),
    }
}

/// Makes `ws` the current workspace of the principal's session.
///
/// The user must be an active member of `ws`, checked against the stored memberships rather
/// than the principal's copy; otherwise `FORBIDDEN`.
pub async fn switch_workspace(
    deps: &Deps,
    principal: &Principal,
    ws: WorkspaceId,
) -> Result<(), AppError> {
    let mut repos = deps.uow.user().await?;
    let memberships = repos.memberships_of_user(principal.user_id).await?;
    if !memberships.iter().any(|m| m.workspace_id == ws) {
        return Err(AppError::forbidden(NOT_A_MEMBER));
    }
    repos
        .sessions()
        .set_current_workspace(principal.session_id, Some(ws))
        .await?;
    repos.commit().await
}

/// The context of a call the principal makes in workspace `ws` at `now`: a human actor with the
/// role, and the permissions of the role, they hold there. `FORBIDDEN` unless they are an active member of `ws`.
pub fn ctx_for(
    principal: &Principal,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<Ctx, AppError> {
    let membership = principal
        .memberships
        .iter()
        .find(|m| m.workspace_id == ws)
        .ok_or_else(|| AppError::forbidden(NOT_A_MEMBER))?;
    Ok(Ctx {
        workspace_id: ws,
        actor: Actor::Human {
            user_id: principal.user_id,
        },
        permissions: membership.permissions.clone(),
        role_key: Some(membership.role_key.clone()),
        now,
        agent_connection_id: None,
    })
}

/// Mails a password reset link to the user with this email, if there is one.
///
/// The answer never says whether the email is registered: an unknown email, and a user who has
/// had [`RESET_PER_USER`] links within [`RESET_WINDOW`] (or the platform [`RESET_TOTAL`]), get the
/// same `Ok` and no mail. The mail is sent after the answer, in a task of its own, so the
/// answer's timing does not tell either. A malformed email is `VALIDATION` (`details.field =
/// "email"`), and a server whose account mailbox or public address is not configured answers
/// `UPSTREAM_UNAVAILABLE` for every email alike.
///
/// The link is `{public base URL}/reset-password?token=…`; only the token's hash is stored, with
/// `expires_at = now + RESET_LIFETIME`.
pub async fn request_password_reset(
    deps: &Deps,
    input: ForgotPasswordInput,
) -> Result<(), AppError> {
    let email = Email::parse(&input.email).map_err(|e| invalid("email", &e.to_string()))?;
    let (Some(mailbox), Some(base)) = (deps.apps.account_mailbox(), deps.apps.public_base_url())
    else {
        tracing::warn!("a password reset was asked for, but account mail is not configured");
        return Err(account_mail_unavailable());
    };
    let Some(sender) = deps.connectors.mail_sender(jt_connector::Provider::Mail) else {
        tracing::warn!("a password reset was asked for, but no mail sender is registered");
        return Err(account_mail_unavailable());
    };

    let now = deps.clock.now();
    let mut repos = deps.uow.user().await?;
    let Some(user) = repos.users().find_by_email(&email).await? else {
        return Ok(());
    };
    let since = now - RESET_WINDOW;
    if repos
        .password_resets()
        .count_created_since(Some(user.id), since)
        .await?
        >= RESET_PER_USER
    {
        tracing::info!("a password reset was refused: the user's hourly cap is reached");
        return Ok(());
    }
    if repos
        .password_resets()
        .count_created_since(None, since)
        .await?
        >= RESET_TOTAL
    {
        tracing::warn!("a password reset was refused: the platform's hourly cap is reached");
        return Ok(());
    }
    let token = deps.tokens.token(RESET_TOKEN_BYTES);
    let id = deps.ids.uuid();
    repos
        .password_resets()
        .insert(PasswordResetRow {
            id,
            user_id: user.id,
            token_hash: hash_token(&token),
            created_at: now,
            expires_at: now + RESET_LIFETIME,
            used_at: None,
        })
        .await?;
    repos.commit().await?;

    let mut link = base;
    link.set_path("/reset-password");
    link.set_query(None);
    link.set_fragment(None);
    link.query_pairs_mut().append_pair("token", &token);
    let english = input.lang.as_deref().is_some_and(|l| l.starts_with("en"));
    let domain = mailbox
        .from_address
        .rsplit_once('@')
        .map_or("jeeta.invalid", |(_, d)| d)
        .to_owned();
    let message = MailMessage {
        to: user.email.as_str().to_owned(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: reset_subject(english).to_owned(),
        text: reset_text(english, &user.display_name, link.as_str()),
        message_id: format!("<reset.{id}@{domain}>"),
        in_reply_to: None,
        references: Vec::new(),
        attachments: Vec::new(),
        from_name: Some(mailbox.from_name.clone()),
        list_unsubscribe: None,
        attachment_files: Vec::new(),
        auto_submitted: true,
        notice_marker: None,
    };
    let hosts = deps.hosts.clone();
    tokio::spawn(async move {
        if let Err(e) = hosts.allow(ACCOUNT_MAIL_SCOPE, &mailbox.egress_host()) {
            tracing::error!(
                code = e.code.as_str(),
                "the account mailbox's host was refused"
            );
            return;
        }
        match sender
            .send(ACCOUNT_MAIL_SCOPE, &mailbox.credential(), message)
            .await
        {
            Ok(_) => tracing::info!("a password reset link was mailed"),
            Err(e) => tracing::error!(error = %e, "a password reset link could not be mailed"),
        }
    });
    Ok(())
}

/// Sets a new password with the reset link's token, and signs the user out everywhere.
///
/// The password needs at least [`MIN_PASSWORD_CHARS`] characters (`VALIDATION`, `details.field =
/// "password"`). An unknown, expired (`expires_at` not after now) or spent token is `VALIDATION`
/// with `details.field = "token"`, always with the same message. One user-level transaction
/// replaces the password hash, spends every open link of the user (this one included) and
/// revokes every live session of theirs; no session is opened, so the person signs in again.
pub async fn reset_password(deps: &Deps, input: ResetPasswordInput) -> Result<(), AppError> {
    if input.password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(invalid(
            "password",
            &format!("password must be at least {MIN_PASSWORD_CHARS} characters"),
        ));
    }
    let token = input.token.trim();
    if token.is_empty() || token.len() > 256 {
        return Err(invalid_reset());
    }
    // Hashing is slow and needs no connection, so it runs before the transaction opens.
    let password_hash = deps.hasher.hash(&input.password).await?;
    let now = deps.clock.now();
    let mut repos = deps.uow.user().await?;
    let reset = repos
        .password_resets()
        .find_by_token_hash(&hash_token(token))
        .await?
        .ok_or_else(invalid_reset)?;
    if reset.used_at.is_some() || reset.expires_at <= now {
        return Err(invalid_reset());
    }
    // Spending is conditional on `used_at` being unset, so of two racing resets one spends none.
    if repos
        .password_resets()
        .spend_all_for_user(reset.user_id, now)
        .await?
        == 0
    {
        return Err(invalid_reset());
    }
    repos
        .users()
        .set_password_hash(reset.user_id, &password_hash)
        .await?;
    repos
        .sessions()
        .revoke_all_for_user(reset.user_id, now)
        .await?;
    repos.commit().await?;
    tracing::info!("a password was reset through a reset link");
    Ok(())
}

fn reset_subject(english: bool) -> &'static str {
    if english {
        "Reset your Jeeta password"
    } else {
        "Jeeta parola sıfırlama"
    }
}

fn reset_text(english: bool, name: &str, link: &str) -> String {
    let minutes = RESET_LIFETIME.whole_minutes();
    if english {
        format!(
            "Hello {name},\n\n\
             Someone asked to reset the password of your Jeeta account. To choose a new one, open \
             this link within {minutes} minutes:\n\n{link}\n\n\
             The link works once. If you did not ask for this, ignore this email: your password \
             stays as it is.\n\nJeeta"
        )
    } else {
        format!(
            "Merhaba {name},\n\n\
             Jeeta hesabınızın parolasını sıfırlama isteği aldık. Yeni parolanızı belirlemek için \
             bu bağlantıyı {minutes} dakika içinde açın:\n\n{link}\n\n\
             Bağlantı yalnızca bir kez çalışır. Bu isteği siz yapmadıysanız bu e-postayı \
             dikkate almayın: parolanız değişmez.\n\nJeeta"
        )
    }
}

fn account_mail_unavailable() -> AppError {
    AppError::upstream_unavailable("mail", "password reset by email is not available", None)
}

/// The platform's account mail, when it is configured whole: the mailbox, the public address
/// links point at, and a mail sender.
#[derive(Clone)]
struct AccountMail {
    mailbox: AccountMailbox,
    base: url::Url,
    sender: Arc<dyn MailSender>,
}

fn account_mail(deps: &Deps) -> Option<AccountMail> {
    Some(AccountMail {
        mailbox: deps.apps.account_mailbox()?,
        base: deps.apps.public_base_url()?,
        sender: deps.connectors.mail_sender(jt_connector::Provider::Mail)?,
    })
}

/// Mails `user` the verification link with this plaintext token, after the answer, in a task of
/// its own. The callers cap it: [`register_once`] and [`resend_verification`] count the links of
/// the rolling hour (`count_sent_since`), and a resend waits out [`VERIFY_RESEND_COOLDOWN`].
fn mail_verification_link(
    deps: &Deps,
    mail: AccountMail,
    user: &UserRow,
    token: &str,
    lang: Option<&str>,
) {
    let AccountMail {
        mailbox,
        base,
        sender,
    } = mail;
    let mut link = base;
    link.set_path("/verify-email");
    link.set_query(None);
    link.set_fragment(None);
    link.query_pairs_mut().append_pair("token", token);
    let english = lang.is_some_and(|l| l.starts_with("en"));
    let domain = mailbox
        .from_address
        .rsplit_once('@')
        .map_or("jeeta.invalid", |(_, d)| d)
        .to_owned();
    let message = MailMessage {
        to: user.email.as_str().to_owned(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: verify_subject(english).to_owned(),
        text: verify_text(english, &user.display_name, link.as_str()),
        message_id: format!("<verify.{}@{domain}>", deps.ids.uuid()),
        in_reply_to: None,
        references: Vec::new(),
        attachments: Vec::new(),
        from_name: Some(mailbox.from_name.clone()),
        list_unsubscribe: None,
        attachment_files: Vec::new(),
        auto_submitted: true,
        notice_marker: None,
    };
    let hosts = deps.hosts.clone();
    tokio::spawn(async move {
        if let Err(e) = hosts.allow(ACCOUNT_MAIL_SCOPE, &mailbox.egress_host()) {
            tracing::error!(
                code = e.code.as_str(),
                "the account mailbox's host was refused"
            );
            return;
        }
        match sender
            .send(ACCOUNT_MAIL_SCOPE, &mailbox.credential(), message)
            .await
        {
            Ok(_) => tracing::info!("an email verification link was mailed"),
            Err(e) => tracing::error!(error = %e, "an email verification link could not be mailed"),
        }
    });
}

fn verify_subject(english: bool) -> &'static str {
    if english {
        "Verify your Jeeta email address"
    } else {
        "Jeeta e-posta adresinizi doğrulayın"
    }
}

fn verify_text(english: bool, name: &str, link: &str) -> String {
    let hours = VERIFY_LIFETIME.whole_hours();
    if english {
        format!(
            "Hello {name},\n\n\
             Welcome to Jeeta. To confirm this is your email address and sign in, open this link \
             within {hours} hours:\n\n{link}\n\n\
             If you did not create a Jeeta account, ignore this email.\n\nJeeta"
        )
    } else {
        format!(
            "Merhaba {name},\n\n\
             Jeeta'ya hoş geldiniz. Bu e-posta adresinin size ait olduğunu doğrulamak ve giriş \
             yapmak için bu bağlantıyı {hours} saat içinde açın:\n\n{link}\n\n\
             Jeeta hesabı siz açmadıysanız bu e-postayı dikkate almayın.\n\nJeeta"
        )
    }
}

fn email_unverified() -> AppError {
    AppError::forbidden_with(EMAIL_UNVERIFIED, json!({ "reason": "email_unverified" }))
}

fn invalid_verify() -> AppError {
    invalid("token", INVALID_VERIFY)
}

fn invalid_reset() -> AppError {
    invalid("token", INVALID_RESET)
}

// ---------------------------------------------------------------------------------------------
// Shared steps
// ---------------------------------------------------------------------------------------------

/// Stores a new session for `user_id` through `repos` (left uncommitted) and returns its
/// plaintext token and expiry.
pub(crate) async fn open_session(
    deps: &Deps,
    repos: &mut dyn UserRepos,
    user_id: UserId,
    current_workspace: Option<WorkspaceId>,
    now: OffsetDateTime,
) -> Result<(String, OffsetDateTime), AppError> {
    let token = deps.tokens.token(SESSION_TOKEN_BYTES);
    let expires_at = now + SESSION_LIFETIME;
    repos
        .sessions()
        .insert(SessionRow {
            id: SessionId(deps.ids.uuid()),
            user_id,
            token_hash: hash_token(&token),
            current_workspace_id: current_workspace,
            created_at: now,
            expires_at,
            revoked_at: None,
        })
        .await?;
    Ok((token, expires_at))
}

/// Opens a session for `user` through `repos` (left uncommitted), in their oldest active
/// membership's workspace, if any.
async fn signed_in_session(
    deps: &Deps,
    repos: &mut dyn UserRepos,
    user: UserRow,
    now: OffsetDateTime,
) -> Result<SessionOut, AppError> {
    let memberships = repos.memberships_of_user(user.id).await?;
    let current_workspace = memberships.first().map(|m| m.workspace_id);
    let (token, expires_at) = open_session(deps, repos, user.id, current_workspace, now).await?;
    Ok(SessionOut {
        token,
        expires_at,
        me: MeOut {
            user_id: user.id,
            email: user.email,
            display_name: user.display_name,
            current_workspace,
            memberships,
        },
    })
}

/// What one registration transaction stored.
enum Registered {
    SignedIn(SessionOut),
    /// The user waits for their email to be verified; `token` is the plaintext of the stored
    /// link, mailed when `send` (the platform's hourly cap was not reached).
    Unverified {
        user: UserRow,
        token: String,
        send: bool,
    },
}

/// A validated registration, ready to be stored.
struct NewAccount {
    email: Email,
    password_hash: String,
    display_name: String,
    workspace_name: String,
    /// The slug stem of `workspace_name`.
    stem: String,
}

/// Why one registration transaction did not complete.
enum Attempt {
    /// The workspace slug was taken; nothing was stored and a new suffix may be tried.
    SlugTaken,
    Failed(AppError),
}

impl From<AppError> for Attempt {
    fn from(e: AppError) -> Self {
        Attempt::Failed(e)
    }
}

/// One registration transaction, with a fresh slug suffix. With `mail`, it stores an unverified
/// email verification instead of opening a session.
async fn register_once(
    deps: &Deps,
    account: &NewAccount,
    mail: Option<&AccountMail>,
) -> Result<Registered, Attempt> {
    let now = deps.clock.now();
    let mut repos = deps.uow.user().await?;
    if repos.users().find_by_email(&account.email).await?.is_some() {
        return Err(AppError::conflict(EMAIL_TAKEN).into());
    }
    let user_id = UserId(deps.ids.uuid());
    let user = UserRow {
        id: user_id,
        email: account.email.clone(),
        password_hash: account.password_hash.clone(),
        display_name: account.display_name.clone(),
        created_at: now,
    };
    repos
        .users()
        .insert(user.clone())
        .await
        // A concurrent registration took the email after the check above.
        .map_err(|e| match e.code {
            ErrorCode::Conflict => AppError::conflict(EMAIL_TAKEN),
            _ => e,
        })?;

    let ws = WorkspaceId(deps.ids.uuid());
    let slug = format!("{}-{}", account.stem, slug_suffix(deps));
    if let Err(e) = repos
        .workspaces_create(
            ws,
            &account.workspace_name,
            &slug,
            WorkspaceStatus::PendingPayment,
            now,
        )
        .await
    {
        return Err(match e.code {
            ErrorCode::Conflict => Attempt::SlugTaken,
            _ => Attempt::Failed(e),
        });
    }
    super::workspace::initialize_lost_reasons(repos.as_mut(), ws).await?;
    let roles = system_roles(deps);
    // `system_roles` lists the owner first.
    let owner_role = roles[0].id;
    repos.roles_create_system(ws, &roles).await?;
    repos
        .memberships_insert_active(MembershipId(deps.ids.uuid()), ws, user_id, owner_role, now)
        .await?;
    let opened = match mail {
        Some(_) => {
            let send = repos
                .email_verifications()
                .count_sent_since(now - RESET_WINDOW)
                .await?
                < VERIFY_TOTAL;
            if !send {
                tracing::warn!(
                    "a verification link was held back: the platform's hourly cap is reached"
                );
            }
            let token = deps.tokens.token(VERIFY_TOKEN_BYTES);
            repos
                .email_verifications()
                .put(EmailVerificationRow {
                    user_id,
                    token_hash: hash_token(&token),
                    sent_at: now,
                    expires_at: now + VERIFY_LIFETIME,
                    verified_at: None,
                })
                .await?;
            Err((token, send))
        }
        None => Ok(open_session(deps, repos.as_mut(), user_id, Some(ws), now).await?),
    };
    repos
        .ledger_append(LedgerEntry::new(
            ws,
            Actor::Human { user_id },
            action("auth.register")?,
            json!({ "email": account.email.as_str(), "workspace_id": ws }),
            now,
        ))
        .await?;
    let memberships = repos.memberships_of_user(user_id).await?;
    repos.commit().await?;
    Ok(match opened {
        Ok((token, expires_at)) => Registered::SignedIn(SessionOut {
            token,
            expires_at,
            me: MeOut {
                user_id,
                email: account.email.clone(),
                display_name: account.display_name.clone(),
                current_workspace: Some(ws),
                memberships,
            },
        }),
        Err((token, send)) => Registered::Unverified { user, token, send },
    })
}

/// The system roles a new workspace starts with, owner first, named in Turkish.
fn system_roles(deps: &Deps) -> [RoleDef; 3] {
    [
        (SystemRole::Owner, "Sahip"),
        (SystemRole::Manager, "Yönetici"),
        (SystemRole::Rep, "Temsilci"),
    ]
    .map(|(role, name)| RoleDef {
        id: RoleId(deps.ids.uuid()),
        key: role.key().to_owned(),
        name: name.to_owned(),
        permissions: role.permissions(),
        is_system: true,
    })
}

/// The slug stem of a workspace name: lowercase ASCII letters and digits, with Turkish letters
/// folded to ASCII and every run of other characters turned into one `-`, at most 40 characters;
/// `workspace` when nothing usable is left.
fn slug_stem(name: &str) -> String {
    let mut stem = String::new();
    let mut gap = false;
    for c in name.chars() {
        match fold_slug_char(c) {
            Some(c) => {
                if gap && !stem.is_empty() {
                    stem.push('-');
                }
                gap = false;
                stem.push(c);
            }
            None => gap = true,
        }
    }
    // The stem is ASCII, so every byte index is a character boundary.
    stem.truncate(SLUG_STEM_MAX);
    match stem.trim_end_matches('-') {
        "" => "workspace".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

/// The slug character for `c`, if it has one.
fn fold_slug_char(c: char) -> Option<char> {
    match c {
        'a'..='z' | '0'..='9' => Some(c),
        'A'..='Z' => Some(c.to_ascii_lowercase()),
        'ç' | 'Ç' => Some('c'),
        'ğ' | 'Ğ' => Some('g'),
        'ı' | 'İ' | 'î' | 'Î' => Some('i'),
        'ö' | 'Ö' => Some('o'),
        'ş' | 'Ş' => Some('s'),
        'ü' | 'Ü' | 'û' | 'Û' => Some('u'),
        'â' | 'Â' => Some('a'),
        _ => None,
    }
}

/// Four lowercase letters or digits from the token generator: base64url's letters lowercased,
/// `-` and `_` read as `0`.
fn slug_suffix(deps: &Deps) -> String {
    deps.tokens
        .token(SLUG_SUFFIX_BYTES)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '0'
            }
        })
        .chain(std::iter::repeat('0'))
        .take(SLUG_SUFFIX_LEN)
        .collect()
}

fn invalid_credentials() -> AppError {
    AppError::unauthenticated(INVALID_CREDENTIALS)
}

fn invalid_session() -> AppError {
    AppError::unauthenticated(INVALID_SESSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_stems_fold_turkish_letters_and_collapse_separators() {
        let cases = [
            ("Acme", "acme"),
            ("  Çiçek Bahçesi  ", "cicek-bahcesi"),
            ("İstanbul Ağ Şirketi", "istanbul-ag-sirketi"),
            ("Işık & Gölge -- Ltd.", "isik-golge-ltd"),
            ("Kâr Ünü", "kar-unu"),
            ("ACME 2026", "acme-2026"),
            ("!!!", "workspace"),
            ("東京", "workspace"),
        ];
        for (name, stem) in cases {
            assert_eq!(slug_stem(name), stem, "{name:?}");
        }
    }

    #[test]
    fn slug_stems_are_at_most_forty_characters_and_never_end_in_a_dash() {
        let stem = slug_stem(&"abcdefghi ".repeat(10));
        assert!(stem.len() <= SLUG_STEM_MAX);
        assert!(!stem.ends_with('-'));
        assert_eq!(slug_stem(&format!("{} x", "a".repeat(39))), "a".repeat(39));
    }

    #[test]
    fn secrets_are_masked_in_debug_output() {
        let register = RegisterInput {
            email: "a@example.com".into(),
            password: "hunter2hunter2".into(),
            display_name: "A".into(),
            workspace_name: "W".into(),
        };
        let login = LoginInput {
            email: "a@example.com".into(),
            password: "hunter2hunter2".into(),
            code: None,
        };
        let reset = ResetPasswordInput {
            token: "secret-token".into(),
            password: "hunter2hunter2".into(),
        };
        assert!(!format!("{reset:?}").contains("hunter2"));
        assert!(!format!("{reset:?}").contains("secret-token"));
        assert!(!format!("{register:?}").contains("hunter2"));
        assert!(!format!("{login:?}").contains("hunter2"));
    }
}

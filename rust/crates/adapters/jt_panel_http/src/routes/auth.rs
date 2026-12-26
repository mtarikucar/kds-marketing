//! `/api/auth/*`: registration, login, logout, `me`, switching workspace, and recovering a
//! forgotten password (asking for a reset link, then setting a new password with it), and
//! verifying a new account's email (opening the mailed link, asking for a fresh one).
//!
//! A new session's token travels only in the `jt_session` cookie, never in a response body.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use jt_app::usecases::auth::{
    self, ForgotPasswordInput, LoginInput, MeOut, RegisterInput, RegisterOut,
    ResendVerificationInput, ResetPasswordInput, SessionOut, VerifyOut,
};
use jt_app::usecases::two_step::{self, CodeInput, TwoStepOut};
use jt_tenancy::WorkspaceId;
use serde::Deserialize;

use super::shoot::no_store;
use crate::error::{ApiError, ApiJson};
use crate::session::{self, Authed, SESSION_COOKIE};
use crate::state::AppState;

/// `POST /api/auth/register`.
#[derive(Deserialize)]
pub struct RegisterBody {
    pub email: String,
    pub password: String,
    pub display_name: String,
    pub workspace_name: String,
    /// The panel's language: the verification mail is written in it.
    #[serde(default)]
    pub lang: Option<String>,
}

impl From<RegisterBody> for RegisterInput {
    fn from(body: RegisterBody) -> Self {
        RegisterInput {
            email: body.email,
            password: body.password,
            display_name: body.display_name,
            workspace_name: body.workspace_name,
        }
    }
}

/// `POST /api/auth/login`.
#[derive(Deserialize)]
pub struct LoginBody {
    pub email: String,
    pub password: String,
    /// The second step's code, once the first answer asked for it.
    #[serde(default)]
    pub code: Option<String>,
}

impl From<LoginBody> for LoginInput {
    fn from(body: LoginBody) -> Self {
        LoginInput {
            email: body.email,
            password: body.password,
            code: body.code,
        }
    }
}

/// `POST /api/auth/forgot-password`.
#[derive(Deserialize)]
pub struct ForgotBody {
    pub email: String,
    #[serde(default)]
    pub lang: Option<String>,
}

/// `POST /api/auth/reset-password`.
#[derive(Deserialize)]
pub struct ResetBody {
    pub token: String,
    pub password: String,
}

/// `POST /api/auth/verify-email`.
#[derive(Deserialize)]
pub struct VerifyBody {
    pub token: String,
}

/// `POST /api/auth/resend-verification`.
#[derive(Deserialize)]
pub struct ResendBody {
    pub email: String,
    #[serde(default)]
    pub lang: Option<String>,
}

/// `POST /api/auth/switch-workspace`.
#[derive(Deserialize)]
pub struct SwitchBody {
    pub workspace_id: WorkspaceId,
}

/// `201` with the new user as [`MeOut`], signed in through the cookie; or, where the email must
/// be verified first, `202` with `{"verification_sent": true, "email": …}` and no cookie.
pub async fn register(
    State(state): State<AppState>,
    ApiJson(mut body): ApiJson<RegisterBody>,
) -> Result<Response, ApiError> {
    let lang = body.lang.take();
    match auth::sign_up(&state.deps, body.into(), lang.as_deref()).await? {
        RegisterOut::SignedIn(session) => signed_in(&state, StatusCode::CREATED, session),
        RegisterOut::VerificationSent { email } => Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "verification_sent": true, "email": email })),
        )
            .into_response()),
    }
}

/// `200` with the user as [`MeOut`], signed in through the cookie: the link verified the email.
/// `204` when the email was verified already; nobody is signed in.
pub async fn verify_email(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<VerifyBody>,
) -> Result<Response, ApiError> {
    match auth::verify_email(&state.deps, &body.token).await? {
        VerifyOut::SignedIn(session) => signed_in(&state, StatusCode::OK, session),
        VerifyOut::AlreadyVerified => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

/// `202`, whatever the email: a fresh verification link is mailed if one is waiting.
pub async fn resend_verification(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<ResendBody>,
) -> Result<StatusCode, ApiError> {
    auth::resend_verification(
        &state.deps,
        ResendVerificationInput {
            email: body.email,
            lang: body.lang,
        },
    )
    .await?;
    Ok(StatusCode::ACCEPTED)
}

/// `200` with the user as [`MeOut`], signed in through the cookie.
pub async fn login(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<LoginBody>,
) -> Result<Response, ApiError> {
    let session = auth::login(&state.deps, body.into()).await?;
    signed_in(&state, StatusCode::OK, session)
}

/// `204`: revokes the cookie's session, if any, and clears the cookie.
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if let Some(token) = session::read_cookie(&headers, SESSION_COOKIE) {
        auth::logout(&state.deps, token).await?;
    }
    let clear = session::clear_session_cookie(state.cookie_secure)?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, clear)]).into_response())
}

/// `202`, whether or not the email is registered: a reset link is mailed if it is.
pub async fn forgot_password(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<ForgotBody>,
) -> Result<StatusCode, ApiError> {
    auth::request_password_reset(
        &state.deps,
        ForgotPasswordInput {
            email: body.email,
            lang: body.lang,
        },
    )
    .await?;
    Ok(StatusCode::ACCEPTED)
}

/// `204`: the password is set and every session of the user is ended; nobody is signed in.
pub async fn reset_password(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<ResetBody>,
) -> Result<StatusCode, ApiError> {
    auth::reset_password(
        &state.deps,
        ResetPasswordInput {
            token: body.token,
            password: body.password,
        },
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `200` with the signed-in user.
pub async fn me(State(state): State<AppState>, Authed(principal): Authed) -> Json<MeOut> {
    Json(auth::me(&state.deps, &principal))
}

/// `200` with whether the signed-in user signs in in two steps.
pub async fn two_step(
    State(state): State<AppState>,
    Authed(principal): Authed,
) -> Result<Json<TwoStepOut>, ApiError> {
    Ok(Json(two_step::state(&state.deps, &principal).await?))
}

/// `200` with the secret for the person's app, shown once.
pub async fn two_step_start(
    State(state): State<AppState>,
    Authed(principal): Authed,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        two_step::start(&state.deps, &principal).await?,
    )))
}

/// `200` with the recovery codes, shown once: from now on signing in asks for a code.
pub async fn two_step_confirm(
    State(state): State<AppState>,
    Authed(principal): Authed,
    ApiJson(body): ApiJson<CodeInput>,
) -> Result<Response, ApiError> {
    let now = state.deps.clock.now();
    Ok(no_store(Json(
        two_step::confirm(&state.deps, &principal, body, now).await?,
    )))
}

/// `200`: signing in asks for the password alone again.
pub async fn two_step_off(
    State(state): State<AppState>,
    Authed(principal): Authed,
    ApiJson(body): ApiJson<CodeInput>,
) -> Result<Json<TwoStepOut>, ApiError> {
    let now = state.deps.clock.now();
    Ok(Json(
        two_step::off(&state.deps, &principal, body, now).await?,
    ))
}

/// `200` with the signed-in user, now working in the requested workspace.
pub async fn switch_workspace(
    State(state): State<AppState>,
    Authed(principal): Authed,
    ApiJson(body): ApiJson<SwitchBody>,
) -> Result<Json<MeOut>, ApiError> {
    auth::switch_workspace(&state.deps, &principal, body.workspace_id).await?;
    Ok(Json(MeOut {
        current_workspace: Some(body.workspace_id),
        ..auth::me(&state.deps, &principal)
    }))
}

/// The response that opens a session: the cookie with its token, and the user as the body.
fn signed_in(
    state: &AppState,
    status: StatusCode,
    session: SessionOut,
) -> Result<Response, ApiError> {
    let cookie = session::session_cookie(&session.token, state.cookie_secure)?;
    Ok((status, [(header::SET_COOKIE, cookie)], Json(session.me)).into_response())
}

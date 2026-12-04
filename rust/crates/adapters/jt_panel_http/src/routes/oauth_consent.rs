//! `/api/oauth/requests/{handle}`: the consent page of the MCP endpoint's OAuth server
//! (`jt_app::usecases::mcp_oauth`). The authorization endpoint sends the person's browser to the
//! panel page `/oauth/consent?request=<handle>`; that cross-site navigation carries no
//! `SameSite=Strict` session cookie, so the page reads the request and posts the decision itself,
//! through these same-site routes, with the session.
//!
//! - `GET` (`auth.oauth_request`): who asks, which workspaces the signed-in person may connect and
//!   what each would allow, and a fresh consent token. The first person to read a request claims
//!   it; anyone else is `403`. A request that is unknown, expired or decided is `404`.
//! - `POST …/decision` (`auth.oauth_decide`, body `{approve, workspace_id?, permissions?,
//!   consent_token}`): `{redirect_to}`, the client's validated redirect URI with `code`, `state`
//!   and `iss` (or `error=access_denied`), which the page navigates to. Besides the panel's own
//!   protection of every mutating request (`X-Requested-With`, a `SameSite=Strict` session), the
//!   decision must carry the consent token its reader was handed.
//!
//! Both need the panel session (`401` without it, so the page signs the person in and comes
//! back) and are answered `Cache-Control: no-store`. Every response of the panel forbids framing,
//! so the page cannot be framed for a click.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use jt_app::error::AppError;
use jt_app::usecases::mcp_oauth::{self, Decision};
use serde_json::json;

use crate::error::{ApiError, ApiJson, ApiPath};
use crate::session::Authed;
use crate::state::AppState;

/// The longest handle accepted, in bytes: a real one is 43.
const HANDLE_MAX: usize = 128;

fn checked(handle: &str) -> Result<(), ApiError> {
    if handle.is_empty() || handle.len() > HANDLE_MAX {
        return Err(AppError::not_found("no such authorization request").into());
    }
    Ok(())
}

/// `json` with `Cache-Control: no-store`.
fn no_store(json: impl IntoResponse) -> Response {
    let mut resp = json.into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// `200` with the request as the consent page shows it.
pub async fn view(
    State(state): State<AppState>,
    Authed(principal): Authed,
    ApiPath(handle): ApiPath<String>,
) -> Result<Response, ApiError> {
    checked(&handle)?;
    let view = mcp_oauth::view(&state.deps, &principal, &handle).await?;
    Ok(no_store(Json(view)))
}

/// `200 {redirect_to}` once the person decided.
pub async fn decide(
    State(state): State<AppState>,
    Authed(principal): Authed,
    ApiPath(handle): ApiPath<String>,
    ApiJson(decision): ApiJson<Decision>,
) -> Result<Response, ApiError> {
    checked(&handle)?;
    let redirect = mcp_oauth::decide(&state.deps, &principal, &handle, decision).await?;
    Ok(no_store(Json(json!({ "redirect_to": redirect.as_str() }))))
}

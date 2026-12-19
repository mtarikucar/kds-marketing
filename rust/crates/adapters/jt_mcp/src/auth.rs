//! Bearer authentication in front of the MCP service: an API key or an OAuth access token.
//!
//! Every request to the MCP endpoint (`/mcp`, or a workspace's own `/mcp/w/<slug>`) must carry
//! `Authorization: Bearer <credential>`. A bearer starting with the access-token prefix
//! (`jt_oat_`), when the deployment has an authorization server ([`crate::McpState::with_oauth`]),
//! is resolved by `mcp_oauth::authenticate_access`, which needs the token's grant to fit the
//! resource the request names (each MCP address, a module's own included, is a resource; a grant
//! fits its own address and the addresses within it, `mcp_oauth::Target::holds`); every other bearer is resolved by `api_keys::authenticate`
//! exactly as before OAuth (`invalid api key` when it is not a usable key). Both resolve to the same
//! [`AgentPrincipal`] (an access token through the API key row backing its grant), so every tool,
//! gate, ledger entry and session binding behaves alike. On a workspace's own endpoint an API key
//! must also be that workspace's.
//!
//! A missing, malformed, unknown, expired, revoked or misbound credential is answered `401` with
//! the structured error (`invalid token` for an OAuth token, `invalid api key` otherwise, as
//! before OAuth) and nothing else
//! happens; never a fallback to anonymous. With an authorization server the answer carries the
//! challenge `WWW-Authenticate: Bearer resource_metadata="<the resource's metadata URL>"` (plus
//! `error="invalid_token"` when a credential was presented), from which a client starts OAuth
//! discovery; without one, a bare `Bearer`. On success the principal is put into the request's
//! extensions, where the MCP handler finds it (rmcp hands the handler the request's
//! `http::request::Parts`).
//!
//! The same check binds sessions to keys ([`crate::sessions`]): a response that carries a new
//! `Mcp-Session-Id` binds that session to the request's key, a `DELETE` drops the binding, and a
//! request naming a session that is not bound to its own key (bound to another key, or bound to
//! none: never created here, evicted or deleted) is answered `404` "unknown session" before rmcp
//! sees it. The check fails closed: only a binding to the request's own key lets a session id
//! through, so a client whose binding is gone re-initialises.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::Response;
use jt_app::error::{AppError, ErrorCode};
use jt_app::usecases::api_keys::{self, AgentPrincipal};
use jt_app::usecases::mcp_oauth::{self, INVALID_TOKEN, WORKSPACE_RESOURCE_PREFIX};

use crate::McpState;
use crate::errors::http_error;

/// The answer to every bearer that cannot be used, so it never tells why.
pub const INVALID_KEY: &str = api_keys::INVALID_KEY;

/// The header naming an MCP session.
pub const SESSION_HEADER: &str = "mcp-session-id";
/// The answer to a request naming a session that is not bound to its key: of another key, or
/// unknown.
pub const UNKNOWN_SESSION: &str = "unknown session";

/// Authenticates the request's bearer credential, keeps sessions to their own key, and stores
/// the principal in the request's extensions; or answers `401` with the challenge (`500` when the
/// credential cannot be checked at all), or `404` for a session id that is not bound to this key.
pub async fn require_credential(
    State(state): State<McpState>,
    mut req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_owned();
    let presented = bearer_token(req.headers()).is_some();
    let principal = match authenticate(&state, req.headers(), &path).await {
        Ok(principal) => principal,
        Err(err) => return challenge(&state, &path, presented, err),
    };
    let key = principal.api_key_id;
    let session = session_id(req.headers()).map(str::to_owned);
    // Fail closed: a session id passes only when it is bound to this very key. An id bound to
    // no key (evicted, deleted, or never created here) is refused like another key's, so
    // evicting a binding never opens its session to anyone.
    if let Some(id) = &session
        && state.sessions().owner(id) != Some(key)
    {
        return http_error(AppError::not_found(UNKNOWN_SESSION));
    }
    let deleting = req.method() == Method::DELETE;
    req.extensions_mut().insert::<AgentPrincipal>(principal);

    let resp = next.run(req).await;
    if let Some(created) = session_id(resp.headers()) {
        state.sessions().bind(created, key);
    }
    if deleting && let Some(id) = &session {
        state.sessions().forget(id);
    }
    resp
}

/// The principal behind the request's bearer credential at `path`: an API key (on a workspace's
/// own endpoint, only that workspace's), else an OAuth access token bound to the resource at
/// `path`.
async fn authenticate(
    state: &McpState,
    headers: &HeaderMap,
    path: &str,
) -> Result<AgentPrincipal, AppError> {
    let Some(bearer) = bearer_token(headers) else {
        return Err(AppError::unauthenticated(INVALID_KEY));
    };
    // Only a bearer shaped as an access token takes the OAuth path: every other one is answered
    // exactly as before OAuth existed (`invalid api key`).
    if let Some(server) = state.oauth()
        && bearer.starts_with(mcp_oauth::ACCESS_PREFIX)
    {
        let Some(resource) = server.resource_at(path) else {
            return Err(AppError::unauthenticated(INVALID_TOKEN));
        };
        return mcp_oauth::authenticate_access(server, &state.deps, bearer, &resource).await;
    }
    let principal = api_keys::authenticate(&state.deps, bearer).await?;
    let (path, _) = mcp_oauth::split_module(path);
    if let Some(slug) = path.strip_prefix(WORKSPACE_RESOURCE_PREFIX) {
        let mut repos = state.deps.uow.tenant(principal.workspace_id).await?;
        let own = repos.workspace().get().await?.slug;
        repos.commit().await?;
        if own != slug {
            return Err(AppError::unauthenticated(INVALID_KEY));
        }
    }
    Ok(principal)
}

/// The answer to a request whose credential was refused with `err` at `path`: the structured
/// error, and for `401` with an authorization server, the challenge naming the resource's
/// metadata (and `error="invalid_token"` when a credential was presented).
fn challenge(state: &McpState, path: &str, presented: bool, err: AppError) -> Response {
    let unauthenticated = err.code == ErrorCode::Unauthenticated;
    let mut resp = http_error(err);
    if unauthenticated && let Some(server) = state.oauth() {
        // Named from a valid resource only, never from the raw path (which may hold a `"`): a path
        // that is not one falls back to the plain endpoint's document. A module's own address is
        // a resource of its own: its challenge names its own metadata, whose `resource` is that
        // very address (RFC 9728 §3.3: the client checks the two match).
        let metadata = match mcp_oauth::Target::at(path) {
            Some(target) => server.resource_metadata_url(&target.path()),
            None => server.resource_metadata_url(mcp_oauth::MCP_RESOURCE_PATH),
        };
        let mut value = format!("Bearer resource_metadata=\"{metadata}\"");
        if presented {
            value.push_str(", error=\"invalid_token\"");
        }
        if let Ok(value) = HeaderValue::from_str(&value) {
            resp.headers_mut().insert(header::WWW_AUTHENTICATE, value);
        }
    }
    resp
}

/// The `Mcp-Session-Id` of a request or response, if it names one.
fn session_id(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|id| !id.is_empty())
}

/// The token of an `Authorization: Bearer <token>` header (scheme in any case), if there is a
/// non-empty one (`api_keys::bearer_of`, which the voice bridge's routes read their key with too).
pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    api_keys::bearer_of(value)
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn headers(value: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        h
    }

    #[test]
    fn bearer_token_takes_the_token_of_a_bearer_header_only() {
        assert_eq!(
            bearer_token(&headers("Bearer jt_live_x")),
            Some("jt_live_x")
        );
        assert_eq!(
            bearer_token(&headers("bearer  jt_live_x ")),
            Some("jt_live_x")
        );
        assert_eq!(
            bearer_token(&headers("BEARER jt_live_x")),
            Some("jt_live_x")
        );
        for bad in ["Bearer", "Bearer   ", "Basic dXNlcg==", "jt_live_x", ""] {
            assert_eq!(bearer_token(&headers(bad)), None, "{bad:?}");
        }
        assert_eq!(bearer_token(&HeaderMap::new()), None);
    }
}

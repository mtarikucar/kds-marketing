//! The OAuth 2.1 authorization server of the MCP endpoint, over HTTP (`jt_app`'s
//! `usecases::mcp_oauth` holds the rules): the discovery documents, the authorization endpoint and
//! the token endpoint. The consent page and its two API routes are the panel's.
//!
//! - `GET /.well-known/oauth-protected-resource` and `…/oauth-protected-resource/mcp`: the
//!   protected resource metadata (RFC 9728) of `/mcp`; `…/oauth-protected-resource/mcp/w/<slug>`:
//!   that of a workspace's own endpoint; `…/mcp/m/<module>` and `…/mcp/w/<slug>/m/<module>`: that
//!   of a module's own address, each naming its very address as the `resource` (a client checks
//!   it against the address it connects to). `GET /.well-known/oauth-authorization-server` and
//!   `/.well-known/openid-configuration`: the authorization server metadata (RFC 8414). All JSON,
//!   readable cross-origin (`Access-Control-Allow-Origin: *`: public documents, no credentials).
//! - `GET /oauth/authorize`: checks the request and sends the browser to the consent page (`302`),
//!   back to the client with an error once its redirect URI is validated (`302`), or, before that,
//!   shows the error itself (`400`, plain text; nothing is redirected).
//! - `POST /oauth/token` (`application/x-www-form-urlencoded`): the token response, or an
//!   RFC 6749 error (`400`; `401` for `invalid_client`), always `Cache-Control: no-store`.
//! - `POST /oauth/register` (JSON): dynamic client registration of a public client (RFC 7591),
//!   `201` with the registration, or `400` with an RFC 7591 error; `404` while the operator
//!   restricts the clients (`mcp_oauth::OAuthServer::registration_open`). Limited per address and
//!   in total like the authorization endpoint.
//!
//! Without an authorization server (no public base URL) every one of them answers the structured
//! `404` of an unknown route.
//!
//! **Rate limits** ([`Limits`]). The authorization and token endpoints are limited per caller
//! address ([`client_address`]) and in total, in one-minute windows; a refusal is `429` with
//! `Retry-After`. Never per `client_id`: every Claude user shares one, and claude.ai's servers
//! make every user's token requests, so a limit by client would let one sender lock everyone out.
//! The per-address limit counts every request; the total only those that passed the cheap
//! syntactic checks (the use case asks for it), so malformed requests cannot spend it.
//!
//! No code, token, verifier or client document is ever logged or put into an answer it does not
//! belong in.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Form, Path, Query, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use jt_app::error::AppError;
use jt_app::usecases::mcp_oauth::{
    self, AUTHORIZATION_SERVER_METADATA, AUTHORIZE_PATH, AuthorizeError, AuthorizeQuery,
    MCP_RESOURCE_PATH, MODULE_SEGMENT, OPENID_CONFIGURATION, PROTECTED_RESOURCE_METADATA,
    REGISTER_PATH, REGISTRATION_BODY_MAX, RegisterError, TOKEN_PATH, TokenError, TokenForm,
    WORKSPACE_RESOURCE_PREFIX,
};
use serde_json::{Value, json};

use crate::McpState;
use crate::errors::http_error;

/// Authorization requests one address may make in a minute: a person's browser makes one per
/// connection.
pub const AUTHORIZE_PER_ADDRESS: u32 = 30;
/// Authorization requests that created a pending request, from every address together, in a
/// minute. With the requests' ten-minute life this bounds the pending requests at 6,000.
pub const AUTHORIZE_TOTAL: u32 = 600;
/// Token requests one address may make in a minute: claude.ai's servers carry many users each.
/// There is no total: each request is one indexed lookup by hash.
pub const TOKEN_PER_ADDRESS: u32 = 600;
/// Failed token requests (`invalid_grant`, `invalid_client`: an unknown, used or wrong code or
/// refresh token) one address may make in a minute before it is refused outright.
pub const TOKEN_FAILURES_PER_ADDRESS: u32 = 60;
/// Registrations one address may make in a minute: a client registers once, then keeps its id.
pub const REGISTER_PER_ADDRESS: u32 = 10;
/// Registrations from every address together in a minute. With the unused clients' one-day life
/// (`mcp_oauth::REGISTERED_UNUSED_FOR`) this bounds the never-used registrations at 28,800.
pub const REGISTER_TOTAL: u32 = 20;
/// The most addresses one window counts; a new address beyond it is refused like one over its
/// limit, so a flood of addresses cannot grow memory (addresses already counted keep working).
pub const MAX_ADDRESSES: usize = 50_000;
/// The header Cloudflare sets to the address of the client it serves.
pub const CF_CONNECTING_IP: &str = "cf-connecting-ip";
/// The length of a rate-limit window.
const WINDOW: Duration = Duration::from_secs(60);

/// The OAuth server's routes (see the module docs), stateful over `state`.
pub fn router(state: McpState) -> Router {
    Router::new()
        .route(PROTECTED_RESOURCE_METADATA, get(resource_metadata))
        .route(
            &format!("{PROTECTED_RESOURCE_METADATA}{MCP_RESOURCE_PATH}"),
            get(resource_metadata),
        )
        .route(
            &format!("{PROTECTED_RESOURCE_METADATA}{WORKSPACE_RESOURCE_PREFIX}{{slug}}"),
            get(workspace_resource_metadata),
        )
        .route(
            &format!("{PROTECTED_RESOURCE_METADATA}{MCP_RESOURCE_PATH}/m/{{module}}"),
            get(module_resource_metadata),
        )
        .route(
            &format!(
                "{PROTECTED_RESOURCE_METADATA}{WORKSPACE_RESOURCE_PREFIX}{{slug}}/m/{{module}}"
            ),
            get(workspace_module_resource_metadata),
        )
        .route(AUTHORIZATION_SERVER_METADATA, get(server_metadata))
        .route(OPENID_CONFIGURATION, get(server_metadata))
        .route(AUTHORIZE_PATH, get(authorize))
        .route(TOKEN_PATH, post(token))
        .route(REGISTER_PATH, post(register))
        .with_state(state)
}

/// The structured `404` of a route that is not served.
fn no_route() -> Response {
    http_error(AppError::not_found("no such route"))
}

/// A public JSON document, readable from any origin.
fn document(body: Value) -> Response {
    let mut resp = Json(body).into_response();
    resp.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    resp
}

/// `GET /.well-known/oauth-protected-resource[/mcp]`: the metadata of `/mcp`.
async fn resource_metadata(State(state): State<McpState>) -> Response {
    state
        .oauth()
        .and_then(|server| server.resource_metadata(MCP_RESOURCE_PATH))
        .map_or_else(no_route, document)
}

/// `GET /.well-known/oauth-protected-resource/mcp/w/{slug}`: the metadata of a workspace's own
/// endpoint (any well-formed slug: whether the workspace exists is not told here).
async fn workspace_resource_metadata(
    State(state): State<McpState>,
    Path(slug): Path<String>,
) -> Response {
    state
        .oauth()
        .and_then(|server| server.resource_metadata(&format!("{WORKSPACE_RESOURCE_PREFIX}{slug}")))
        .map_or_else(no_route, document)
}

/// `GET /.well-known/oauth-protected-resource/mcp/m/{module}`: the metadata of a module's own
/// address under `/mcp`, naming that address as the resource (an invalid module id: `404`).
async fn module_resource_metadata(
    State(state): State<McpState>,
    Path(module): Path<String>,
) -> Response {
    state
        .oauth()
        .and_then(|server| {
            server.resource_metadata(&format!("{MCP_RESOURCE_PATH}{MODULE_SEGMENT}{module}"))
        })
        .map_or_else(no_route, document)
}

/// `GET /.well-known/oauth-protected-resource/mcp/w/{slug}/m/{module}`: the metadata of a
/// module's own address under a workspace's endpoint, naming that address as the resource.
async fn workspace_module_resource_metadata(
    State(state): State<McpState>,
    Path((slug, module)): Path<(String, String)>,
) -> Response {
    state
        .oauth()
        .and_then(|server| {
            server.resource_metadata(&format!(
                "{WORKSPACE_RESOURCE_PREFIX}{slug}{MODULE_SEGMENT}{module}"
            ))
        })
        .map_or_else(no_route, document)
}

/// `GET /.well-known/oauth-authorization-server` and `/.well-known/openid-configuration`.
async fn server_metadata(State(state): State<McpState>) -> Response {
    state
        .oauth()
        .map(|server| server.server_metadata())
        .map_or_else(no_route, document)
}

/// A redirect (`302 Found`) to `location`, never cached.
fn found(location: &str) -> Response {
    match HeaderValue::from_str(location) {
        Ok(value) => (
            StatusCode::FOUND,
            [
                (header::LOCATION, value),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            ],
        )
            .into_response(),
        Err(_) => error_page("server_error", "the redirect could not be built"),
    }
}

/// The error shown to the person when nothing can be redirected: plain text,
/// the RFC 6749 code and a description that holds nothing of the request's secrets.
fn error_page(error: &str, description: &str) -> Response {
    let status = if error == "server_error" {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::BAD_REQUEST
    };
    let body = format!(
        "This connection request is not valid; go back to the application and try again.\n\n\
         {error}: {description}\n"
    );
    (
        status,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        body,
    )
        .into_response()
}

/// The address of the connection a request came on, put into its extensions by the binary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerAddr(pub SocketAddr);

/// The address of the caller behind a request: the connection's own address, unless that is this
/// machine (the host's Nginx, which Cloudflare reaches), when the `CF-Connecting-IP` Cloudflare
/// set is taken instead, if it holds an address. A forwarded header from any other peer is never
/// believed. `None` when the connection's address is not known (a request made in process).
pub fn client_address(peer: Option<SocketAddr>, headers: &HeaderMap) -> Option<IpAddr> {
    let peer = peer?.ip();
    if !peer.is_loopback() {
        return Some(peer);
    }
    let forwarded = headers
        .get(CF_CONNECTING_IP)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<IpAddr>().ok());
    Some(forwarded.unwrap_or(peer))
}

/// The rate-limit key of a request: its caller's address (an IPv6 caller by its /64, which one
/// subscriber usually holds whole), or `unknown`.
fn address_key(extensions: &Extensions, headers: &HeaderMap) -> String {
    let peer = extensions.get::<PeerAddr>().map(|p| p.0);
    client_address(peer, headers).map_or_else(|| "unknown".to_owned(), limit_key)
}

/// The rate-limit key of address `ip`: an IPv4 address as it is, an IPv6 address by its /64.
pub fn limit_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
    }
}

/// `GET /oauth/authorize`.
async fn authorize(
    State(state): State<McpState>,
    extensions: Extensions,
    headers: HeaderMap,
    query: Result<Query<AuthorizeQuery>, QueryRejection>,
) -> Response {
    let Some(server) = state.oauth() else {
        return no_route();
    };
    let busy = || {
        too_many(error_page(
            "temporarily_unavailable",
            "too many requests; try again in a minute",
        ))
    };
    if !state.limits().authorize.admit_key(
        &address_key(&extensions, &headers),
        state.limits().settings.authorize_per_address,
    ) {
        return busy();
    }
    let Ok(Query(query)) = query else {
        return error_page("invalid_request", "the request's parameters are malformed");
    };
    let admit = || {
        state
            .limits()
            .authorize
            .admit_total(state.limits().settings.authorize_total)
    };
    match mcp_oauth::begin(server, &state.deps, query, admit).await {
        Ok(consent) => found(&consent),
        Err(AuthorizeError::Redirect(url)) => found(url.as_str()),
        Err(AuthorizeError::Page { error, description }) => error_page(error, description),
        Err(AuthorizeError::Busy) => busy(),
        Err(AuthorizeError::Internal(err)) => {
            tracing::error!(
                tags.module = jt_app::gate::CORE,
                code = err.code.as_str(),
                "an authorization request failed"
            );
            error_page("server_error", "the request could not be checked")
        }
    }
}

/// A token endpoint answer: `status` with `body`, never cached.
fn token_answer(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (header::PRAGMA, HeaderValue::from_static("no-cache")),
        ],
        Json(body),
    )
        .into_response()
}

/// `resp` as a `429`, to be tried again after a minute.
fn too_many(mut resp: Response) -> Response {
    *resp.status_mut() = StatusCode::TOO_MANY_REQUESTS;
    resp.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    resp
}

/// `POST /oauth/token`.
async fn token(
    State(state): State<McpState>,
    extensions: Extensions,
    headers: HeaderMap,
    form: Result<Form<TokenForm>, FormRejection>,
) -> Response {
    let Some(server) = state.oauth() else {
        return no_route();
    };
    // `temporarily_unavailable` is the authorization endpoint's code for "try again later"
    // (RFC 6749 §4.1.2.1); §5.2 has none for the token endpoint, and a client reads the `429` and
    // its `Retry-After` first.
    let busy = || {
        too_many(token_answer(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "error": "temporarily_unavailable",
                "error_description": "too many requests; try again in a minute",
            }),
        ))
    };
    let limits = state.limits();
    let key = address_key(&extensions, &headers);
    if !limits
        .token
        .admit_key(&key, limits.settings.token_per_address)
        || limits.token_failures.count(&key) >= limits.settings.token_failures_per_address
    {
        return busy();
    }
    let Ok(Form(form)) = form else {
        return token_answer(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_request",
                "error_description": "the body must be a valid application/x-www-form-urlencoded form",
            }),
        );
    };
    match mcp_oauth::token(server, &state.deps, form).await {
        Ok(out) => token_answer(StatusCode::OK, json!(out)),
        Err(TokenError::Refused { error, description }) => {
            // Counted once answered: an address guessing codes or tokens is held back.
            if matches!(error, "invalid_grant" | "invalid_client") {
                limits.token_failures.admit_key(&key, u32::MAX);
            }
            token_answer(
                if error == "invalid_client" {
                    StatusCode::UNAUTHORIZED
                } else {
                    StatusCode::BAD_REQUEST
                },
                json!({ "error": error, "error_description": description }),
            )
        }
        Err(TokenError::Internal(err)) => {
            tracing::error!(
                tags.module = jt_app::gate::CORE,
                code = err.code.as_str(),
                "a token request failed"
            );
            token_answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "server_error", "error_description": "internal error" }),
            )
        }
    }
}

/// `POST /oauth/register`: dynamic client registration (RFC 7591), public clients only.
async fn register(
    State(state): State<McpState>,
    extensions: Extensions,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(server) = state.oauth() else {
        return no_route();
    };
    if !server.registration_open() {
        return no_route();
    }
    let limits = state.limits();
    let busy = || {
        too_many(token_answer(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "error": "temporarily_unavailable",
                "error_description": "too many registrations; try again in a minute",
            }),
        ))
    };
    if !limits.register.admit_key(
        &address_key(&extensions, &headers),
        limits.settings.register_per_address,
    ) {
        return busy();
    }
    if body.len() > REGISTRATION_BODY_MAX {
        return token_answer(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({
                "error": "invalid_client_metadata",
                "error_description": "the registration request is too large",
            }),
        );
    }
    let admit = || limits.register.admit_total(limits.settings.register_total);
    match mcp_oauth::register(&state.deps, &body, admit).await {
        Ok(client) => token_answer(StatusCode::CREATED, json!(client)),
        Err(RegisterError::Refused { error, description }) => token_answer(
            StatusCode::BAD_REQUEST,
            json!({ "error": error, "error_description": description }),
        ),
        Err(RegisterError::Busy) => busy(),
        Err(RegisterError::Internal(err)) => {
            tracing::error!(
                tags.module = jt_app::gate::CORE,
                code = err.code.as_str(),
                "a client registration failed"
            );
            token_answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "server_error", "error_description": "internal error" }),
            )
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Rate limits
// ---------------------------------------------------------------------------------------------

/// The numbers the rate limits use; [`LimitSettings::default`] holds the constants above. Tests
/// set smaller ones ([`crate::McpState::with_limits`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitSettings {
    pub authorize_per_address: u32,
    pub authorize_total: u32,
    pub token_per_address: u32,
    pub token_failures_per_address: u32,
    pub register_per_address: u32,
    pub register_total: u32,
    pub max_addresses: usize,
}

impl Default for LimitSettings {
    fn default() -> Self {
        LimitSettings {
            authorize_per_address: AUTHORIZE_PER_ADDRESS,
            authorize_total: AUTHORIZE_TOTAL,
            token_per_address: TOKEN_PER_ADDRESS,
            token_failures_per_address: TOKEN_FAILURES_PER_ADDRESS,
            register_per_address: REGISTER_PER_ADDRESS,
            register_total: REGISTER_TOTAL,
            max_addresses: MAX_ADDRESSES,
        }
    }
}

/// The OAuth endpoints' rate limits: fixed one-minute windows, per caller address and (for the
/// authorization endpoint) in total, held in memory for this process.
#[derive(Debug, Default)]
pub struct Limits {
    /// The numbers.
    pub settings: LimitSettings,
    /// `GET /oauth/authorize`.
    pub authorize: Window,
    /// `POST /oauth/token`.
    pub token: Window,
    /// Failed `POST /oauth/token` requests.
    pub token_failures: Window,
    /// `POST /oauth/register`.
    pub register: Window,
}

impl Limits {
    /// Limits with these numbers.
    pub fn new(settings: LimitSettings) -> Limits {
        let window = || Window::with_max(settings.max_addresses);
        Limits {
            settings,
            authorize: window(),
            token: window(),
            token_failures: window(),
            register: window(),
        }
    }
}

/// One endpoint's requests in the current minute, per caller address and in total. The
/// per-address map is cleared with every window and holds at most its maximum of addresses.
#[derive(Debug)]
pub struct Window {
    max: usize,
    inner: Mutex<WindowState>,
}

impl Default for Window {
    fn default() -> Self {
        Window::with_max(MAX_ADDRESSES)
    }
}

#[derive(Debug, Default)]
struct WindowState {
    started: Option<Instant>,
    total: u32,
    per_key: HashMap<String, u32>,
}

impl Window {
    /// A window counting at most `max` addresses.
    pub fn with_max(max: usize) -> Window {
        Window {
            max,
            inner: Mutex::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, WindowState> {
        let mut w = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if w.started.is_none_or(|at| at.elapsed() >= WINDOW) {
            *w = WindowState {
                started: Some(Instant::now()),
                ..WindowState::default()
            };
        }
        w
    }

    /// Counts one request of address `key` and says whether it is admitted: at most `limit` per
    /// address within the current minute, and a new address only while fewer than the window's
    /// maximum are counted.
    pub fn admit_key(&self, key: &str, limit: u32) -> bool {
        let mut w = self.state();
        let used = match w.per_key.get(key) {
            Some(used) => *used,
            None if w.per_key.len() >= self.max => return false,
            None => 0,
        };
        if used >= limit {
            return false;
        }
        w.per_key.insert(key.to_owned(), used + 1);
        true
    }

    /// How many requests address `key` has had counted in the current minute.
    pub fn count(&self, key: &str) -> u32 {
        self.state().per_key.get(key).copied().unwrap_or(0)
    }

    /// Counts one request against the total and says whether it is admitted: at most `limit`
    /// within the current minute.
    pub fn admit_total(&self, limit: u32) -> bool {
        let mut w = self.state();
        if w.total >= limit {
            return false;
        }
        w.total += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_counts_at_most_its_maximum_of_addresses() {
        let w = Window::with_max(2);
        assert!(w.admit_key("a", 9));
        assert!(w.admit_key("b", 9));
        assert!(!w.admit_key("c", 9));
        assert!(w.admit_key("a", 9));
        assert_eq!(w.count("a"), 2);
    }

    #[test]
    fn an_ipv6_caller_is_keyed_by_its_64() {
        let a: IpAddr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let b: IpAddr = "2001:db8:1:2:bbbb::9".parse().unwrap();
        let c: IpAddr = "2001:db8:1:3::1".parse().unwrap();
        assert_eq!(limit_key(a), limit_key(b));
        assert_ne!(limit_key(a), limit_key(c));
        assert_eq!(limit_key("203.0.113.5".parse().unwrap()), "203.0.113.5");
    }

    #[test]
    fn a_window_admits_per_address_and_in_total() {
        let w = Window::default();
        assert!(w.admit_key("a", 2));
        assert!(w.admit_key("a", 2));
        assert!(!w.admit_key("a", 2));
        assert!(w.admit_key("b", 2));
        assert!(w.admit_total(1));
        assert!(!w.admit_total(1));
    }

    #[test]
    fn a_forwarded_address_is_believed_only_from_this_machine() {
        let mut h = HeaderMap::new();
        h.insert(CF_CONNECTING_IP, HeaderValue::from_static("203.0.113.9"));
        let local: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        let far: SocketAddr = "198.51.100.7:5000".parse().unwrap();
        assert_eq!(
            client_address(Some(local), &h),
            Some("203.0.113.9".parse().unwrap())
        );
        assert_eq!(
            client_address(Some(far), &h),
            Some("198.51.100.7".parse().unwrap())
        );
        assert_eq!(client_address(None, &h), None);
        h.insert(CF_CONNECTING_IP, HeaderValue::from_static("not an address"));
        assert_eq!(
            client_address(Some(local), &h),
            Some("127.0.0.1".parse().unwrap())
        );
        assert_eq!(
            client_address(Some(local), &HeaderMap::new()),
            Some("127.0.0.1".parse().unwrap())
        );
    }
}

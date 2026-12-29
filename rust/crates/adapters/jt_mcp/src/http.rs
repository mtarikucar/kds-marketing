//! The streamable HTTP endpoint: rmcp's service at [`MCP_PATH`] and at each workspace's own
//! [`WORKSPACE_MCP_PATH`], behind the bearer check, beside the OAuth server's documents and
//! endpoints ([`crate::oauth`]).

use std::sync::Arc;

use axum::Router;
use axum::middleware;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};

use crate::McpState;
use crate::auth::require_credential;
use crate::handler::McpHandler;

/// Where the MCP endpoint is served.
pub const MCP_PATH: &str = "/mcp";
/// Where each workspace's own MCP endpoint is served: the same service, a resource of its own
/// for OAuth (consent locked to that workspace), and only that workspace's credentials.
pub const WORKSPACE_MCP_PATH: &str = "/mcp/w/{slug}";
/// A module's own MCP address under [`MCP_PATH`]: that module's tools under its name.
pub const MODULE_MCP_PATH: &str = "/mcp/m/{module}";
/// A module's own MCP address under a workspace's endpoint.
pub const WORKSPACE_MODULE_MCP_PATH: &str = "/mcp/w/{slug}/m/{module}";

/// The MCP endpoint at [`MCP_PATH`] and [`WORKSPACE_MCP_PATH`]: every request is authenticated
/// by its bearer credential first ([`crate::auth`]), then served by rmcp's streamable HTTP
/// transport, with a session per client that initialises (and stateless serving for clients that
/// do not); the topics over plain HTTP (the `topics` module), behind the same check; an agent's upload link (`PUT /mcp/upload/<token>`, the `upload` module), outside the
/// bearer check; and the OAuth server's routes ([`crate::oauth::router`]). The router has no fallback,
/// so the binary can merge it with the panel's.
pub fn http_service(state: McpState) -> Router {
    let config = StreamableHttpServerConfig::default()
        .with_max_request_body_bytes(280_000_000)
        .with_allowed_hosts(state.allowed_hosts().iter().cloned());
    let handler_state = state.clone();
    let service = StreamableHttpService::new(
        move || Ok(McpHandler::new(handler_state.clone(), None)),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    Router::new()
        .route_service(MCP_PATH, service.clone())
        .route_service(WORKSPACE_MCP_PATH, service.clone())
        .route_service(MODULE_MCP_PATH, service.clone())
        .route_service(WORKSPACE_MODULE_MCP_PATH, service)
        .merge(crate::topics::router(state.clone()))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_credential,
        ))
        .merge(crate::upload::router(state.clone()))
        .merge(crate::oauth::router(state))
}

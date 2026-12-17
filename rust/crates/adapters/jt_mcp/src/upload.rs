//! An agent's upload link on the MCP endpoint's origin: `PUT /mcp/upload/<token>`
//! (`usecases::studio::upload_links`). No bearer: the token in the path is the capability, and the
//! key that asked for the link is resolved again by the use case. The request's whole body is the
//! file, read as a stream and bounded by the use case; the answer is `200` with the stored file,
//! as `jeeta.studio.file_upload` answers it, or the structured error with its HTTP status.

use axum::Router;
use axum::body::{Body, BodyDataStream};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use futures_util::StreamExt;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::files::ByteSource;
use jt_app::usecases::studio::upload_links::{UPLOAD_ROUTE, upload_link_put};
use serde_json::json;

use crate::McpState;
use crate::errors::error_json;

/// The upload link's route, outside the bearer check.
pub(crate) fn router(state: McpState) -> Router {
    Router::new()
        .route(UPLOAD_ROUTE, put(upload))
        .with_state(state)
}

/// A request's body as the use case reads it: chunk after chunk; a body that breaks off is
/// `VALIDATION` naming `body`.
struct BodySource(BodyDataStream);

#[async_trait::async_trait]
impl ByteSource for BodySource {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        match self.0.next().await {
            None => Ok(None),
            Some(Ok(chunk)) => Ok(Some(chunk.to_vec())),
            Some(Err(_)) => Err(AppError::validation(
                "the file's body could not be read",
                json!({ "field": "body" }),
            )),
        }
    }
}

async fn upload(
    State(state): State<McpState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let declared_len = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());
    let mut source = BodySource(body.into_data_stream());
    let outcome = upload_link_put(
        &state.deps,
        state.gate.as_ref(),
        &token,
        declared_len,
        &mut source,
    )
    .await;
    let mut resp = match outcome {
        Ok(file) => (StatusCode::OK, axum::Json(file)).into_response(),
        Err(err) => (status_of(err.code), axum::Json(error_json(err))).into_response(),
    };
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// The HTTP status of an error code, as the panel answers it.
fn status_of(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::Unauthenticated => StatusCode::UNAUTHORIZED,
        ErrorCode::Forbidden | ErrorCode::HostNotAllowed => StatusCode::FORBIDDEN,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::Conflict
        | ErrorCode::BudgetCap
        | ErrorCode::StrategyRequired
        | ErrorCode::CapabilityRequired
        | ErrorCode::ModuleNotInstalled => StatusCode::CONFLICT,
        ErrorCode::Validation => StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCode::WorkspaceInactive => StatusCode::LOCKED,
        ErrorCode::UpstreamUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

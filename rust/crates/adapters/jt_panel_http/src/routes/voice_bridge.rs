//! `/api/voice/bridge`: the voice bridge's own routes (spec `2026-10-27-agent-voice-calls-design.md`
//! §10): its heartbeat, its long-polled commands and its event batches. Served to the bridge's
//! bearer key only ([`crate::bearer`]); each answers `200` with what its use case returns.

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, header};
use jt_app::usecases::calls::bridge::{
    self, CommandsOut, CommandsQuery, EventsInput, EventsOut, RegisterInput, RegisterOut,
};
use jt_app::usecases::calls::recording::{self, StoredOut};

use crate::bearer::BridgeCtx;
use crate::error::{ApiError, ApiJson, ApiQuery};
use crate::state::AppState;

/// `200` with the bridge's capability, its status and how often to register again.
pub async fn register(
    State(state): State<AppState>,
    BridgeCtx(ctx): BridgeCtx,
    ApiJson(body): ApiJson<RegisterInput>,
) -> Result<Json<RegisterOut>, ApiError> {
    Ok(Json(bridge::register(&state.deps, &ctx, body).await?))
}

/// `200` with the commands now the bridge's, after waiting up to `?wait_s=` seconds (25 at most)
/// for one: `?wait_s=&extension=`.
pub async fn commands(
    State(state): State<AppState>,
    BridgeCtx(ctx): BridgeCtx,
    ApiQuery(query): ApiQuery<CommandsQuery>,
) -> Result<Json<CommandsOut>, ApiError> {
    Ok(Json(bridge::commands(&state.deps, &ctx, query).await?))
}

/// `200` with how many of the batch's events were applied now, before, or not at all.
pub async fn events(
    State(state): State<AppState>,
    BridgeCtx(ctx): BridgeCtx,
    ApiJson(body): ApiJson<EventsInput>,
) -> Result<Json<EventsOut>, ApiError> {
    Ok(Json(bridge::events(&state.deps, &ctx, body).await?))
}

/// `?call=`: the bridge's own id of the call a recording is of.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordingQuery {
    pub call: String,
}

/// `200 {"call_id", "size_bytes"}` for the recording that is the request's whole body, a WAV
/// file (`Content-Type: audio/wav`), of the call `?call=` names: no JSON envelope, no multipart.
/// A `Content-Length` over the limit is refused before the body is read, and so is a body that
/// grows past it.
pub async fn recording(
    State(state): State<AppState>,
    BridgeCtx(ctx): BridgeCtx,
    ApiQuery(query): ApiQuery<RecordingQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<StoredOut>, ApiError> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let declared_len = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let mut source = super::device_bridge::BodySource(body.into_data_stream());
    Ok(Json(
        recording::store(
            &state.deps,
            &ctx,
            &query.call,
            content_type,
            declared_len,
            &mut source,
        )
        .await?,
    ))
}

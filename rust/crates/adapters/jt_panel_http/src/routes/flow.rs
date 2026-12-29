//! `/api/flow`: the module graph for a person in the panel (`jt_app::usecases::flow`). Every
//! route answers `200` with the JSON its MCP tool answers.

use axum::Json;
use axum::extract::State;
use jt_app::usecases::flow::{
    self, AckInput, AckOut, EmitInput, EmitOut, GraphOut, RecordsInput, RecordsOut, RecordsView,
};
use jt_app::usecases::topics;
use serde::Deserialize;

use crate::error::{ApiError, ApiJson, ApiPath, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with the map: the modules, the edges their declarations give, what waits where.
pub async fn graph(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<GraphOut>, ApiError> {
    Ok(Json(flow::graph(&state.deps, &ctx).await?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordsQuery {
    view: RecordsView,
    #[serde(default)]
    limit: Option<u32>,
}

/// `200` with a module's records: `?view=inbox|produced|received&limit`.
pub async fn records(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(module_id): ApiPath<String>,
    ApiQuery(query): ApiQuery<RecordsQuery>,
) -> Result<Json<RecordsOut>, ApiError> {
    Ok(Json(
        flow::records(
            &state.deps,
            &ctx,
            RecordsInput {
                module_id,
                view: query.view,
                limit: query.limit,
                topic: None,
            },
        )
        .await?,
    ))
}

/// `200` with the record put down (or the one its request key put down before).
pub async fn emit(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<EmitInput>,
) -> Result<Json<EmitOut>, ApiError> {
    Ok(Json(flow::emit(&state.deps, &ctx, body).await?))
}

/// `200` with the record given straight to a module (or the one its request key gave before).
pub async fn give(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<EmitInput>,
) -> Result<Json<EmitOut>, ApiError> {
    Ok(Json(flow::give(&state.deps, &ctx, body).await?))
}

/// `200` with the runner as set (a person only).
pub async fn runner_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<jt_app::usecases::flow_run::RunnerInput>,
) -> Result<Json<jt_app::usecases::flow_run::RunnerOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::flow_run::runner_set(&state.deps, &ctx, body).await?,
    ))
}

/// `200` with the map after the link was taken off or put on.
pub async fn wire(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<flow::WireInput>,
) -> Result<Json<flow::GraphOut>, ApiError> {
    Ok(Json(flow::wire(&state.deps, &ctx, body).await?))
}

/// `200` with the map after an input or output was added to a module or taken off.
pub async fn port_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<topics::PortInput>,
) -> Result<Json<GraphOut>, ApiError> {
    Ok(Json(topics::port_set(&state.deps, &ctx, body).await?))
}

/// `200` with the map after a topic was opened or its type defined or widened.
pub async fn topic_save(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<topics::TopicInput>,
) -> Result<Json<GraphOut>, ApiError> {
    Ok(Json(topics::topic_save(&state.deps, &ctx, body).await?))
}

/// `204`: the map's arrangement is kept.
pub async fn canvas_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<flow::CanvasInput>,
) -> Result<axum::http::StatusCode, ApiError> {
    flow::canvas_set(&state.deps, &ctx, body).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// `200` with how many records were marked now and how many were marked already.
pub async fn ack(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<AckInput>,
) -> Result<Json<AckOut>, ApiError> {
    Ok(Json(flow::ack(&state.deps, &ctx, body).await?))
}

/// `200` with a module's seat: the contract whoever sits in it reads, and who sits there.
pub async fn module_seat(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(module_id): ApiPath<String>,
) -> Result<Json<jt_app::usecases::seats::ModuleSeatOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::seats::module_seat(&state.deps, &ctx, &module_id).await?,
    ))
}

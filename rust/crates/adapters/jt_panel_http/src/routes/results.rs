//! `/api/results`: the past-results module for a person in the panel
//! (`jt_app::usecases::results`). Every route answers `200` with the JSON its MCP tool answers.

use axum::Json;
use axum::extract::State;
use jt_app::usecases::results::{
    self, CompareInput, CompareOut, GoalOut, GoalSetInput, InsightInput, InsightOut, PendingOut,
};

use crate::error::{ApiError, ApiJson, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with the workspace's goal (the defaults before it set one).
pub async fn goal_get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<GoalOut>, ApiError> {
    Ok(Json(results::goal_get(&state.deps, &ctx).await?))
}

/// `200` with the goal as set.
pub async fn goal_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<GoalSetInput>,
) -> Result<Json<GoalOut>, ApiError> {
    Ok(Json(results::goal_set(&state.deps, &ctx, body).await?))
}

/// `200` with what waits for the module.
pub async fn pending(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<PendingOut>, ApiError> {
    Ok(Json(results::pending(&state.deps, &ctx).await?))
}

/// `200` with the sources side by side: `?window_days`.
pub async fn compare(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<CompareInput>,
) -> Result<Json<CompareOut>, ApiError> {
    Ok(Json(results::compare(&state.deps, &ctx, query).await?))
}

/// `200` with the insight written; `409 small_sample` or `unknown_source`.
pub async fn insight_write(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<InsightInput>,
) -> Result<Json<InsightOut>, ApiError> {
    Ok(Json(results::insight_write(&state.deps, &ctx, body).await?))
}

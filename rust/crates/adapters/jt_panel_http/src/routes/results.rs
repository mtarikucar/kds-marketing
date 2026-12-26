//! `/api/results`: the past-results module for a person in the panel
//! (`jt_app::usecases::results`). Every route answers `200` with the JSON its MCP tool answers.

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use jt_app::usecases::results::reviews::{self, ReviewAnswerInput, ReviewOut, ReviewsOut};
use jt_app::usecases::results::share::{self, ReportLinkInput, ReportLinkOut};
use jt_app::usecases::results::site::{self, SiteOut};
use jt_app::usecases::results::{
    self, CompareInput, CompareOut, GoalOut, GoalSetInput, InsightInput, InsightOut, PendingOut,
};

use uuid::Uuid;

use super::shoot::no_store;
use crate::error::{ApiError, ApiJson, ApiPath, ApiQuery};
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

/// `200` with the site's line and what came through it.
pub async fn site(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<SiteOut>, ApiError> {
    Ok(Json(site::site(&state.deps, &ctx).await?))
}

/// `200` with the reviews written, those due and what should be known now.
pub async fn reviews(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<ReviewsOut>, ApiError> {
    Ok(Json(reviews::reviews(&state.deps, &ctx).await?))
}

/// `200` with one review whole.
pub async fn review_get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ReviewOut>, ApiError> {
    Ok(Json(reviews::review_get(&state.deps, &ctx, id).await?))
}

/// `200` with the review as answered.
pub async fn review_answer(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ReviewAnswerInput>,
) -> Result<Json<ReviewOut>, ApiError> {
    Ok(Json(
        reviews::review_answer(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the report's link, opened, renewed or closed.
pub async fn report_link(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ReportLinkInput>,
) -> Result<Json<ReportLinkOut>, ApiError> {
    Ok(Json(share::report_link(&state.deps, &ctx, id, body).await?))
}

/// `200` with the report its link opens, never stored on the way; reads no session.
pub async fn report_page(
    State(state): State<AppState>,
    ApiPath(token): ApiPath<String>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        share::report_page(&state.deps, &token).await?,
    )))
}

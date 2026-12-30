//! `/api/ideas`: the ideas module's own records for a person in the panel
//! (`jt_app::usecases::ideas`). Every route answers `200` with the JSON its MCP tool answers.

use axum::Json;
use axum::extract::State;
use jt_app::ports::board::BoardRecord;
use jt_app::usecases::board::{self, BoardInput, BoardOut, PutInput};
use jt_app::usecases::ideas::{
    self, DecideFields, IdeaOut, IdeasOut, ListInput, PlanFields, ProposeInput, StartFields,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::error::{ApiError, ApiJson, ApiPath, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    /// Statuses, comma separated.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub after: Option<Uuid>,
}

/// `200` with the ideas and their traces: `?status=new,accepted`, `?limit`, `?after`.
pub async fn list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> Result<Json<IdeasOut>, ApiError> {
    let input = ListInput {
        status: ideas::statuses(q.status.as_deref().unwrap_or(""))?,
        limit: q.limit,
        after: q.after,
    };
    Ok(Json(ideas::list(&state.deps, &ctx, input).await?))
}

/// `200` with what the ideas are planned from: `?kind=campaign`, `?closed=true`.
pub async fn board(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<BoardInput>,
) -> Result<Json<BoardOut>, ApiError> {
    Ok(Json(board::board(&state.deps, &ctx, q).await?))
}

/// `200` with the record written or changed.
pub async fn board_put(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<PutInput>,
) -> Result<Json<BoardRecord>, ApiError> {
    Ok(Json(board::put(&state.deps, &ctx, body).await?))
}

/// `200` with the record agreed to, closed or brought back.
pub async fn board_decide(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<board::DecideInput>,
) -> Result<Json<BoardRecord>, ApiError> {
    Ok(Json(board::decide(&state.deps, &ctx, body).await?))
}

/// `200` with one idea.
pub async fn get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<IdeaOut>, ApiError> {
    Ok(Json(ideas::get(&state.deps, &ctx, id).await?))
}

/// `200` with the idea written; `409 idea_repeats` for the same idea written lately.
pub async fn propose(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ProposeInput>,
) -> Result<Json<IdeaOut>, ApiError> {
    Ok(Json(ideas::propose(&state.deps, &ctx, body).await?))
}

/// `200` with the idea planned: its day, its shoot, its materials.
pub async fn plan(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<PlanFields>,
) -> Result<Json<IdeaOut>, ApiError> {
    Ok(Json(ideas::plan(&state.deps, &ctx, body.of(id)).await?))
}

/// `200` with the idea decided.
pub async fn decide(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<DecideFields>,
) -> Result<Json<IdeaOut>, ApiError> {
    Ok(Json(ideas::decide(&state.deps, &ctx, body.of(id)).await?))
}

/// `200` with the idea, its production opened.
pub async fn start(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<StartFields>,
) -> Result<Json<IdeaOut>, ApiError> {
    Ok(Json(ideas::start(&state.deps, &ctx, body.of(id)).await?))
}

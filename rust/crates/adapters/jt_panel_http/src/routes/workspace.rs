//! `/api/workspace`: the current workspace.

use axum::Json;
use axum::extract::State;
use jt_app::usecases::workspace::{self, CustomerOut, WorkspaceOut};

use crate::error::ApiError;
use crate::session::{Authed, WorkspaceCtx};
use crate::state::AppState;

/// `200` with the session's current workspace and the caller's role and permissions there.
pub async fn info(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<WorkspaceOut>, ApiError> {
    Ok(Json(workspace::info(&state.deps, &ctx).await?))
}

/// `200` with every workspace the person works in, each with its last week.
pub async fn customers(
    State(state): State<AppState>,
    Authed(principal): Authed,
) -> Result<Json<Vec<CustomerOut>>, ApiError> {
    let now = state.deps.clock.now();
    Ok(Json(
        workspace::customers(&state.deps, &principal, now).await?,
    ))
}

//! `/api/strategy`: the strategy of the session's current workspace, read in the shape older
//! pages and routines read it (spec §5), and the old versions with their consultation logs.
//!
//! The strategy page became Bilgi bankası (`/api/knowledge`, design 2026-11-19 §4.3.4): the
//! reads answer the knowledge base's compatibility projection. The old consultation's writes
//! (start, record, sections, hypotheses, submit, approve, archive) are retired.

use axum::Json;
use axum::extract::State;
use jt_app::usecases::strategy::{self, DEFAULT_CONSULTATION_PAGE, StrategyOut, VersionSummary};
use jt_strategy::{ConsultationEntry, ConsultationEntryId, StrategyVersionId};
use serde::Deserialize;

use crate::error::{ApiError, ApiPath, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `GET /api/strategy/versions/{version_id}/consultation?limit=&before_at=&before_id=`; every
/// parameter is optional, but `before_at` and `before_id` (the previous page's last entry) come
/// together.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsultationQuery {
    /// At most this many entries: default 50, at most 500 (a larger value is capped).
    pub limit: Option<u32>,
    /// The `at` of the previous page's last entry.
    pub before_at: Option<String>,
    /// The `id` of the previous page's last entry.
    pub before_id: Option<ConsultationEntryId>,
}

/// `200` with the approved version, the draft and the draft's gaps.
pub async fn get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<StrategyOut>, ApiError> {
    Ok(Json(strategy::get(&state.deps, &ctx).await?))
}
/// `200` with every version, newest first.
pub async fn list_versions(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<Vec<VersionSummary>>, ApiError> {
    Ok(Json(strategy::list_versions(&state.deps, &ctx).await?))
}

/// `200` with one page of the version's consultation log, newest first.
pub async fn consultation(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(version_id): ApiPath<StrategyVersionId>,
    ApiQuery(query): ApiQuery<ConsultationQuery>,
) -> Result<Json<Vec<ConsultationEntry>>, ApiError> {
    let before = strategy::consultation_cursor(query.before_at.as_deref(), query.before_id)?;
    let limit = query.limit.unwrap_or(DEFAULT_CONSULTATION_PAGE);
    Ok(Json(
        strategy::consultation(&state.deps, &ctx, version_id, limit, before).await?,
    ))
}

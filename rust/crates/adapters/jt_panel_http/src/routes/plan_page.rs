//! The plan page (`jt_app::usecases::social::plan_page`): its link, `/api/social/plan-link`, an
//! owner's or a manager's; and the page, `/api/plan/{token}`, for whoever holds the link, which
//! reads no session. Every answer is `Cache-Control: no-store`.

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use jt_app::usecases::social::plan_page::{
    self, PlanLinkOpenInput, PlanPageApproveInput, PlanPageChangeInput,
};

use super::shoot::no_store;
use crate::error::{ApiError, ApiJson, ApiPath};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200 {path, opened_at, may_approve}`: the open link, `path` and `opened_at` `null` when none is.
pub async fn link_get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        plan_page::plan_link_get(&s.deps, &ctx).await?,
    )))
}

/// `200` with the link, opened when none was, when the body asks for a new one (`{renew}`) or
/// when it changes what its holder may do (`{may_approve}`).
pub async fn link_open(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(i): ApiJson<PlanLinkOpenInput>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        plan_page::plan_link_open(&s.deps, &ctx, i).await?,
    )))
}

/// `200` once no link is open.
pub async fn link_close(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        plan_page::plan_link_close(&s.deps, &ctx).await?,
    )))
}

/// `200` with the business's name and the coming posts.
pub async fn page(
    State(s): State<AppState>,
    ApiPath(token): ApiPath<String>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        plan_page::plan_page(&s.deps, s.gate.as_ref(), &token).await?,
    )))
}

/// `200` with one coming post: its text and its pictures.
pub async fn post(
    State(s): State<AppState>,
    ApiPath((token, row_id)): ApiPath<(String, String)>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        plan_page::plan_page_post(&s.deps, s.gate.as_ref(), &token, &row_id).await?,
    )))
}

/// `200` with the page as it is once the post is approved.
pub async fn approve(
    State(s): State<AppState>,
    ApiPath((token, row_id)): ApiPath<(String, String)>,
    ApiJson(i): ApiJson<PlanPageApproveInput>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        plan_page::plan_page_approve(&s.deps, s.gate.as_ref(), &token, &row_id, i).await?,
    )))
}

/// `200` with the page as it is once the post goes back to be made again.
pub async fn change(
    State(s): State<AppState>,
    ApiPath((token, row_id)): ApiPath<(String, String)>,
    ApiJson(i): ApiJson<PlanPageChangeInput>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        plan_page::plan_page_change(&s.deps, s.gate.as_ref(), &token, &row_id, i).await?,
    )))
}

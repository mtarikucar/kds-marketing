//! `/api/sales` and `/api/approvals`: the sales and order module for a person in the panel
//! (`jt_app::usecases::sales`). Every route answers `200` with the JSON its MCP tool answers.

use axum::Json;
use axum::extract::State;
use jt_app::ports::sales::ApprovalRow;
use jt_app::usecases::aftercare::{self, OrderThanksInput};
use jt_app::usecases::sales::{
    self, ApprovalAnswerInput, ApprovalAskInput, ApprovalsListInput, OrderCancelInput,
    OrderHeardInput, OrderMoveInput, OrderOpenInput, OrderOut, OrderPayInput, OrdersListInput,
    OrdersOut, StagesOut, StagesSetInput,
};
use uuid::Uuid;

use crate::error::{ApiError, ApiJson, ApiPath, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with the whole stage list and the ready-made lists.
pub async fn stages_get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<StagesOut>, ApiError> {
    Ok(Json(sales::stages_get(&state.deps, &ctx).await?))
}

/// `200` with the list as set; `409 stage_in_use` while an open order stands at a dropped stage.
pub async fn stages_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<StagesSetInput>,
) -> Result<Json<StagesOut>, ApiError> {
    Ok(Json(sales::stages_set(&state.deps, &ctx, body).await?))
}

/// `200` with the orders: `?all`, `?journey_id`, `?limit`, `?cursor`.
pub async fn orders_list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<OrdersListInput>,
) -> Result<Json<OrdersOut>, ApiError> {
    Ok(Json(sales::orders_list(&state.deps, &ctx, query).await?))
}

/// `200` with one order.
pub async fn order_get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(sales::order_get(&state.deps, &ctx, id).await?))
}

/// `200` with the order opened (or the one its request key already opened).
pub async fn order_open(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<OrderOpenInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(sales::order_open(&state.deps, &ctx, body).await?))
}

/// `200` with the order at its next stage; `409` naming the rule that keeps it.
pub async fn order_move(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<OrderMoveInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(sales::order_move(&state.deps, &ctx, id, body).await?))
}

/// `200` with the order and its payment; `409 overpaid` past its amount.
pub async fn order_pay(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<OrderPayInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(sales::order_pay(&state.deps, &ctx, id, body).await?))
}

/// `200` with the order, saying where the customer heard of the business.
pub async fn order_heard(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<OrderHeardInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(sales::order_heard(&state.deps, &ctx, id, body).await?))
}

/// `200` with the order cancelled.
pub async fn order_cancel(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<OrderCancelInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(
        sales::order_cancel(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the order and what its customer was asked or answered.
pub async fn order_thanks(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<OrderThanksInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(
        aftercare::order_thanks(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the approval asked.
pub async fn approval_ask(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ApprovalAskInput>,
) -> Result<Json<ApprovalRow>, ApiError> {
    Ok(Json(sales::approval_ask(&state.deps, &ctx, body).await?))
}

/// `200` with the approval answered; `409 already_answered` the second time.
pub async fn approval_answer(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ApprovalAnswerInput>,
) -> Result<Json<ApprovalRow>, ApiError> {
    Ok(Json(
        sales::approval_answer(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with a subject's approvals: `?subject_kind&subject_id`.
pub async fn approvals_list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<ApprovalsListInput>,
) -> Result<Json<Vec<ApprovalRow>>, ApiError> {
    Ok(Json(sales::approvals_list(&state.deps, &ctx, query).await?))
}

//! `/api/showcase`: modules businesses offer one another (`jt_app::usecases::showcase`). Every
//! route answers `200` with the JSON its MCP tool answers.

use axum::Json;
use axum::extract::State;
use jt_app::usecases::showcase::{
    self, AnswerInput, AskInput, CheckInput, CheckOut, CheckSellerInput, DecideInput, DetailOut,
    OfferInput, OwnOut, QuoteOut, ReviewInput, ReviewsOut, ShowcaseOut, StopInput, TakeInput,
    TakeOut,
};
use jt_app::usecases::showcase_numbers::{self, NumbersOut};
use jt_app::usecases::showcase_sales::{
    self, BuyInput, OrderOut, PayoutInput, PayoutOut, RefundInput,
};
use jt_app::usecases::showcase_updates::{self, KeepInput};
use uuid::Uuid;

use crate::error::{ApiError, ApiJson, ApiPath};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with the offers, the workspace's own ones and the quotes.
pub async fn list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<ShowcaseOut>, ApiError> {
    Ok(Json(showcase::list(&state.deps, &ctx).await?))
}

/// `200` with how many businesses have each module, and since when it is there.
pub async fn numbers(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<NumbersOut>, ApiError> {
    Ok(Json(showcase_numbers::numbers(&state.deps, &ctx).await?))
}

/// `200` with one offer in full.
pub async fn get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<DetailOut>, ApiError> {
    Ok(Json(showcase::get(&state.deps, &ctx, id).await?))
}

/// `200` with what the inspection finds in a module; nothing is sent.
pub async fn check(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<CheckInput>,
) -> Result<Json<CheckOut>, ApiError> {
    Ok(Json(showcase::check(&state.deps, &ctx, body).await?))
}

/// `200` with the offer as sent; `409` with `details.reason` when the module cannot be offered.
pub async fn offer(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<OfferInput>,
) -> Result<Json<OwnOut>, ApiError> {
    Ok(Json(showcase::offer(&state.deps, &ctx, body).await?))
}

/// `200` with the offer taken off the showcase.
pub async fn withdraw(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<OwnOut>, ApiError> {
    Ok(Json(showcase::withdraw(&state.deps, &ctx, id).await?))
}

/// `200` with the module on trial; `409 tried_already` or `no_trial_needed`.
pub async fn try_module(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<TakeInput>,
) -> Result<Json<TakeOut>, ApiError> {
    Ok(Json(
        showcase::try_module(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the order and the page it is paid on; `409 price_changed`.
pub async fn buy(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<BuyInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(
        showcase_sales::buy(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the order, its money given back; `409 nothing_to_refund`, `refund_running` or
/// `refund_refused`.
pub async fn refund(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<RefundInput>,
) -> Result<Json<OrderOut>, ApiError> {
    Ok(Json(
        showcase_sales::refund(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with who is paid for what this workspace sells.
pub async fn payout_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<PayoutInput>,
) -> Result<Json<PayoutOut>, ApiError> {
    Ok(Json(
        showcase_sales::payout_set(&state.deps, &ctx, body).await?,
    ))
}

/// `200` with the module as it stands here; `409 quote_needed`, `not_paid` or `module_id_taken`.
pub async fn take(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<TakeInput>,
) -> Result<Json<TakeOut>, ApiError> {
    Ok(Json(showcase::take(&state.deps, &ctx, id, body).await?))
}

/// `200` with the request for a price; `409 quote_open` when one stands.
pub async fn quote_ask(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<AskInput>,
) -> Result<Json<QuoteOut>, ApiError> {
    Ok(Json(
        showcase::quote_ask(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the seller's answer; `409 quote_moved_on`.
pub async fn quote_answer(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<AnswerInput>,
) -> Result<Json<QuoteOut>, ApiError> {
    Ok(Json(
        showcase::quote_answer(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the buyer's yes or no; `409 price_changed`.
pub async fn quote_decide(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<DecideInput>,
) -> Result<Json<QuoteOut>, ApiError> {
    Ok(Json(
        showcase::quote_decide(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the module opened to the buyer.
pub async fn quote_open(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<QuoteOut>, ApiError> {
    Ok(Json(showcase::quote_open(&state.deps, &ctx, id).await?))
}

/// `200` with what waits for the reviewer; `403 not_a_reviewer`.
pub async fn reviews(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<ReviewsOut>, ApiError> {
    Ok(Json(showcase::reviews(&state.deps, &ctx).await?))
}

/// `200` with what still waits after the reviewer's answer.
pub async fn review(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ReviewInput>,
) -> Result<Json<ReviewsOut>, ApiError> {
    Ok(Json(showcase::review(&state.deps, &ctx, id, body).await?))
}

/// `200` with the reviews; `409 not_a_reviewer`, `409 owners_changed`, `404` without the offer.
pub async fn check_seller(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<CheckSellerInput>,
) -> Result<Json<ReviewsOut>, ApiError> {
    Ok(Json(
        showcase::check_seller(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with what runs and what is stopped now; `409 nothing_runs`.
pub async fn stop(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<StopInput>,
) -> Result<Json<ReviewsOut>, ApiError> {
    Ok(Json(showcase::stop(&state.deps, &ctx, id, body).await?))
}

/// `200` with the showcase; `404` when the module was not taken here.
pub async fn keep(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<KeepInput>,
) -> Result<Json<ShowcaseOut>, ApiError> {
    Ok(Json(
        showcase_updates::keep(&state.deps, &ctx, id, body).await?,
    ))
}

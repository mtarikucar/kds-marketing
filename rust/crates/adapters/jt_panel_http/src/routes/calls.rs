//! `/api/calls`: the workspace's phone calls (spec `2026-10-27-agent-voice-calls-design.md` §7):
//! the call policy, placing a call, the call log and one call, a call's turns as they come (the
//! live view's long-poll), saying a sentence on an agent's call or handing it over to a rep, and
//! ending a call with its outcome. Every route answers `200` with the JSON its MCP tool answers
//! (the list as a bare array); numbers are masked, except in one call's view for a person holding
//! `calls.manage`.

use axum::Json;
use axum::extract::State;
use jt_app::ports::calls::{
    CallId, CallPolicy, Desk, Inbound, Queue, QueueItem, QueueItemId, Scenario, Worker,
};
use jt_app::usecases::calls::board::{self as boards, Board, MeasuresOut, MeasuresQuery};
use jt_app::usecases::calls::inbound::{
    self as inbound_calls, ListInput, ListOut, RouteInput, RouteOut,
};
use jt_app::usecases::calls::incall;
use jt_app::usecases::calls::line::{self, ConfirmInput, LineOut, SetupInput, TestInput, TestOut};
use jt_app::usecases::calls::listen::{self as listening, ListenOut, ListenQuery};
use jt_app::usecases::calls::queue::{
    self as queues, AddInput, AddOut, ItemsOut, ItemsQuery, NextInput, NextOut, ReleaseInput,
    WorkerInput, WorkerRow,
};
use jt_app::usecases::calls::say::{self as saying, SayInput, SayOut, TransferInput};
use jt_app::usecases::calls::{
    self, ApproveInput, CallOut, CheckInput, CheckOut, EndInput, ListQuery, OutcomesInput,
    PlaceInput, PolicyInput,
};
use serde_json::Value;

use crate::error::{ApiError, ApiJson, ApiPath, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with the call policy (the defaults while none is stored).
pub async fn policy_get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<CallPolicy>, ApiError> {
    Ok(Json(calls::policy_get(&state.deps, &ctx).await?))
}

/// `200` with the stored policy. The body is the whole policy, read strictly.
pub async fn policy_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<PolicyInput>,
) -> Result<Json<CallPolicy>, ApiError> {
    Ok(Json(calls::policy_set(&state.deps, &ctx, body).await?))
}

/// `200` with the desk: the outcome list and the topics, each replaced when named.
pub async fn outcomes_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<OutcomesInput>,
) -> Result<Json<Desk>, ApiError> {
    Ok(Json(calls::outcomes_set(&state.deps, &ctx, body).await?))
}

/// `200` with the stored scenario (its version kept by the core).
pub async fn scenario_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<Scenario>,
) -> Result<Json<Scenario>, ApiError> {
    Ok(Json(calls::scenario_set(&state.deps, &ctx, body).await?))
}

/// `200` with the stored quality card.
pub async fn scorecard_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<jt_app::usecases::calls::review::ScorecardInput>,
) -> Result<Json<jt_app::usecases::calls::review::ScorecardOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::calls::review::scorecard_set(&state.deps, &ctx, body).await?,
    ))
}

/// `200` with the call, its review on it. The body is `{marks, note}`.
pub async fn review(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<jt_app::usecases::calls::review::ReviewInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::calls::review::review(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the stored queue.
pub async fn queue_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<Queue>,
) -> Result<Json<Queue>, ApiError> {
    Ok(Json(queues::queue_set(&state.deps, &ctx, body).await?))
}

/// `200` with the items added and the people skipped, each with the reason.
pub async fn queue_add(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<AddInput>,
) -> Result<Json<AddOut>, ApiError> {
    Ok(Json(queues::queue_add(&state.deps, &ctx, body).await?))
}

/// `200` with the queues' counts and their items: `?queue=&state=&limit=`.
pub async fn queue_items(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<ItemsQuery>,
) -> Result<Json<ItemsOut>, ApiError> {
    Ok(Json(queues::queue_items(&state.deps, &ctx, query).await?))
}

/// `200` with the next item and what its call needs (`item: null` when nothing is due).
pub async fn next(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<NextInput>,
) -> Result<Json<NextOut>, ApiError> {
    Ok(Json(queues::next(&state.deps, &ctx, body).await?))
}

/// `200` with the item put back or closed.
pub async fn item_release(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<QueueItemId>,
    ApiJson(body): ApiJson<ReleaseInput>,
) -> Result<Json<QueueItem>, ApiError> {
    Ok(Json(
        queues::item_release(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the worker.
pub async fn worker_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<WorkerInput>,
) -> Result<Json<Worker>, ApiError> {
    Ok(Json(queues::worker_set(&state.deps, &ctx, body).await?))
}

/// `200` with the workspace's call workers.
pub async fn workers_list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<Vec<WorkerRow>>, ApiError> {
    Ok(Json(queues::workers_list(&state.deps, &ctx).await?))
}

/// `200` with whether a call can be made and what stands in the way.
pub async fn line_get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<LineOut>, ApiError> {
    Ok(Json(line::get(&state.deps, &ctx).await?))
}

/// `200` with the line after the way to it was chosen or left.
pub async fn line_setup(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<SetupInput>,
) -> Result<Json<LineOut>, ApiError> {
    Ok(Json(line::setup(&state.deps, &ctx, body).await?))
}

/// `200` with what the line said once the caller's phone was rung.
pub async fn line_test(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<TestInput>,
) -> Result<Json<TestOut>, ApiError> {
    Ok(Json(line::test(&state.deps, &ctx, body).await?))
}

/// `200` with the line after the caller said whether it rang.
pub async fn line_confirm(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ConfirmInput>,
) -> Result<Json<LineOut>, ApiError> {
    Ok(Json(line::confirm(&state.deps, &ctx, body).await?))
}

/// `200` with the calls as they stand right now.
pub async fn board(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<Board>, ApiError> {
    Ok(Json(boards::board(&state.deps, &ctx).await?))
}

/// `200` with the measures of the last `?days=`.
pub async fn measures(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<MeasuresQuery>,
) -> Result<Json<MeasuresOut>, ApiError> {
    Ok(Json(boards::measures(&state.deps, &ctx, query).await?))
}

/// `200` with what a call to `?person_id=` or `?phone=` would be refused with now, by purpose.
pub async fn check(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<CheckInput>,
) -> Result<Json<CheckOut>, ApiError> {
    Ok(Json(calls::check(&state.deps, &ctx, query).await?))
}

/// `200` with the placed call; a refusal is `409` with `details.reason`.
pub async fn place(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<PlaceInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(calls::place(&state.deps, &ctx, body).await?))
}

/// `200` with the calls, newest first: `?person_id=&state=&direction=&since=&limit=&before=`.
pub async fn list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(calls::list(&state.deps, &ctx, query).await?))
}

/// `200` with the call and its turns.
pub async fn get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(calls::get(&state.deps, &ctx, id).await?))
}

/// `200` with the ended call. The body is `{outcome, summary?, follow_up_task?}`.
pub async fn end(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<EndInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(calls::end(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call's turns after `?after_seq=`, once there are any or the call ended, else
/// after `?wait_s=` seconds (25 at most) with `timed_out`.
pub async fn listen(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiQuery(query): ApiQuery<ListenQuery>,
) -> Result<Json<ListenOut>, ApiError> {
    Ok(Json(listening::listen(&state.deps, &ctx, id, query).await?))
}

/// `200` with the queued sentence's turn. The body is `{text, expect_reply?, allow_barge_in?}`;
/// a call not on the line is `409` with `details.reason = "not_live"`.
pub async fn say(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<SayInput>,
) -> Result<Json<SayOut>, ApiError> {
    Ok(Json(saying::say(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call after a person's answer to its approval. The body is `{approve}`.
pub async fn approve(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<ApproveInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(calls::approve(&state.deps, &ctx, id, body).await?))
}

/// `200` with the transferred call. The body is `{to_extension?, to_me?}`.
pub async fn transfer(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<TransferInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(saying::transfer(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call. The body is `{to_extension?, end?}`.
pub async fn consult(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::ConsultInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::consult(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call.
pub async fn join(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::join(&state.deps, &ctx, id).await?))
}

/// `200` with the call. The body is `{to_extension?, end?}`.
pub async fn monitor(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::MonitorInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::monitor(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call. The body is `{keys}`.
pub async fn keys(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::KeysInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::keys(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call. The body is `{text}`.
pub async fn whisper(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::WhisperInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::whisper(&state.deps, &ctx, id, body).await?))
}

/// `200` with where to listen to the call's stored recording.
pub async fn recording(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
) -> Result<Json<jt_app::usecases::calls::recording::RecordingOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::calls::recording::get(&state.deps, &ctx, id).await?,
    ))
}

/// `200 {"deleted"}`.
pub async fn recording_delete(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
) -> Result<Json<jt_app::usecases::calls::recording::DeletedOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::calls::recording::delete(&state.deps, &ctx, id).await?,
    ))
}

/// `200` with the call. The body is `{on}`.
pub async fn hold(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::SwitchInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::hold(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call. The body is `{on}`.
pub async fn record(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::SwitchInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::record(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call. The body is `{ask}` or `{score, by?, comment?}`.
pub async fn csat(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::CsatInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(incall::csat(&state.deps, &ctx, id, body).await?))
}

/// `200` with the call and its transcript. The body is `{lines}`.
pub async fn transcript_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<CallId>,
    ApiJson(body): ApiJson<incall::TranscriptInput>,
) -> Result<Json<CallOut>, ApiError> {
    Ok(Json(
        incall::transcript_set(&state.deps, &ctx, id, body).await?,
    ))
}

/// `200` with the stored inbound rules.
pub async fn inbound_set(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<Inbound>,
) -> Result<Json<Inbound>, ApiError> {
    Ok(Json(
        inbound_calls::inbound_set(&state.deps, &ctx, body).await?,
    ))
}

/// `200` with where the call goes by the rules.
pub async fn inbound_route(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<RouteInput>,
) -> Result<Json<RouteOut>, ApiError> {
    Ok(Json(
        inbound_calls::inbound_route(&state.deps, &ctx, body).await?,
    ))
}

/// `200` with the rules, whether the workspace is open now, and the calls that came in:
/// `?limit=`.
pub async fn inbound_list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<ListInput>,
) -> Result<Json<ListOut>, ApiError> {
    Ok(Json(
        inbound_calls::inbound_list(&state.deps, &ctx, query).await?,
    ))
}

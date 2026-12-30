//! `/api/flow`: the module graph for a person in the panel (`jt_app::usecases::flow`). Every
//! route answers `200` with the JSON its MCP tool answers.

use axum::Json;
use axum::extract::State;
use jt_app::usecases::flow::{
    self, AckInput, AckOut, EmitInput, EmitOut, GraphOut, RecordsInput, RecordsOut, RecordsView,
};
use jt_app::usecases::{flow_live, flow_pieces, flow_views, services, topics};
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PiecesQuery {
    /// Module ids with commas between them; everywhere when left out.
    #[serde(default)]
    module_ids: String,
    #[serde(default)]
    record_id: Option<uuid::Uuid>,
    #[serde(default)]
    limit: Option<u32>,
}

/// `200` with the pieces passing through: `?module_ids=a,b&record_id&limit`.
pub async fn pieces(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<PiecesQuery>,
) -> Result<Json<flow_pieces::PiecesOut>, ApiError> {
    let ids = query.module_ids.split(',').filter(|id| !id.is_empty());
    let input = flow_pieces::PiecesInput {
        module_ids: ids.map(str::to_owned).collect(),
        record_id: query.record_id,
        limit: query.limit,
    };
    Ok(Json(flow_pieces::pieces(&state.deps, &ctx, input).await?))
}

/// `200` with the flow as it runs now: `?topic&module_id&limit`.
pub async fn live(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<flow_live::LiveInput>,
) -> Result<Json<flow_live::LiveOut>, ApiError> {
    Ok(Json(flow_live::live(&state.deps, &ctx, query).await?))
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

/// `200` with the map after a view of it was kept, changed or taken away.
pub async fn view_save(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<flow_views::ViewInput>,
) -> Result<Json<GraphOut>, ApiError> {
    Ok(Json(flow_views::view_save(&state.deps, &ctx, body).await?))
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

/// `200` with the service as saved, `null` once it is taken away.
pub async fn service_save(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<services::ServiceInput>,
) -> Result<Json<Option<services::ServiceOut>>, ApiError> {
    Ok(Json(services::service_save(&state.deps, &ctx, body).await?))
}

/// `200` with the service and who answers it now.
pub async fn service_provide(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<services::ProvideInput>,
) -> Result<Json<services::ServiceOut>, ApiError> {
    Ok(Json(
        services::service_provide(&state.deps, &ctx, body).await?,
    ))
}

/// `200` with the call as it stands: answered, or still open.
pub async fn service_ask(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<services::AskInput>,
) -> Result<Json<services::JobOut>, ApiError> {
    Ok(Json(services::service_ask(&state.deps, &ctx, body).await?))
}

/// `200` with the call after its provider's word.
pub async fn service_answer(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<services::AnswerInput>,
) -> Result<Json<services::JobOut>, ApiError> {
    Ok(Json(
        services::service_answer(&state.deps, &ctx, body).await?,
    ))
}

/// `200` with the workspace's jobs: `?view=all|asked|for_me&service&open&limit`, or one call by
/// `?call_id&wait_s`.
pub async fn jobs(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<services::JobsInput>,
) -> Result<Json<services::JobsOut>, ApiError> {
    Ok(Json(services::jobs(&state.deps, &ctx, query).await?))
}

/// `200` with the job after it was called off.
pub async fn job_cancel(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<services::CancelInput>,
) -> Result<Json<services::JobsOut>, ApiError> {
    Ok(Json(services::job_cancel(&state.deps, &ctx, body).await?))
}

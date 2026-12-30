//! A business's own modules (`usecases::own_code`): their screens and jobs for everybody who may
//! use them, and the owner's yes, no and undo.
use crate::{
    error::{ApiError, ApiJson, ApiPath, ApiQuery},
    session::WorkspaceCtx,
    state::AppState,
};
use axum::{Json, extract::State};
use jt_app::ports::own_code::{Records, Screen, Source};
use jt_app::usecases::own_code::{
    self, DecideInput, GuideOut, ListOut, ProposalOut, ProposeInput, RunOut, StateOut,
};
use jt_app::usecases::showcase_records::{self, PageInput};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// The waiting proposal that is looked at or tried instead of what runs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Of {
    proposal: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeBackBody {
    why: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunBody {
    #[serde(default)]
    input: Option<Value>,
    #[serde(default)]
    proposal: Option<i64>,
}

pub async fn list(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
) -> Result<Json<ListOut>, ApiError> {
    Ok(Json(own_code::list(&s.deps, &c).await?))
}
pub async fn state(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
) -> Result<Json<StateOut>, ApiError> {
    Ok(Json(own_code::state(&s.deps, &c).await?))
}
pub async fn guide(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
) -> Result<Json<GuideOut>, ApiError> {
    Ok(Json(own_code::guide(&s.deps, &c).await?))
}
pub async fn records(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(offer): ApiPath<Uuid>,
    ApiQuery(of): ApiQuery<PageInput>,
) -> Result<Json<Records>, ApiError> {
    Ok(Json(showcase_records::page(&s.deps, &c, offer, of).await?))
}
pub async fn read(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(module): ApiPath<String>,
    ApiQuery(of): ApiQuery<Of>,
) -> Result<Json<Source>, ApiError> {
    Ok(Json(
        own_code::read(&s.deps, &c, &module, of.proposal).await?,
    ))
}
pub async fn propose(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiJson(body): ApiJson<ProposeInput>,
) -> Result<Json<ProposalOut>, ApiError> {
    Ok(Json(own_code::propose(&s.deps, &c, body).await?))
}
pub async fn take_back(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<i64>,
    ApiJson(body): ApiJson<TakeBackBody>,
) -> Result<Json<ProposalOut>, ApiError> {
    Ok(Json(own_code::take_back(&s.deps, &c, id, &body.why).await?))
}
pub async fn decide(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<i64>,
    ApiJson(body): ApiJson<DecideInput>,
) -> Result<Json<ProposalOut>, ApiError> {
    Ok(Json(own_code::decide(&s.deps, &c, id, body).await?))
}
pub async fn undo(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(version): ApiPath<i64>,
) -> Result<Json<StateOut>, ApiError> {
    Ok(Json(own_code::undo(&s.deps, &c, version).await?))
}
pub async fn screen(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath((module, screen)): ApiPath<(String, String)>,
    ApiQuery(of): ApiQuery<Of>,
) -> Result<Json<Screen>, ApiError> {
    Ok(Json(
        own_code::screen(&s.deps, &c, of.proposal, &module, &screen).await?,
    ))
}
pub async fn run(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath((module, function)): ApiPath<(String, String)>,
    ApiJson(body): ApiJson<RunBody>,
) -> Result<Json<RunOut>, ApiError> {
    let input = body.input.unwrap_or_else(|| json!({}));
    Ok(Json(
        own_code::run(&s.deps, &c, body.proposal, &module, &function, input).await?,
    ))
}

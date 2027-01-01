//! Tenant module registry; writes never grant agent execution permissions.
use crate::ApiQuery;
use crate::{
    error::{ApiError, ApiJson, ApiPath},
    session::WorkspaceCtx,
    state::AppState,
};
use axum::{Json, extract::State};
use jt_app::usecases::copies;
use jt_app::usecases::guide::{self, CloseInput, GuideOut};
use jt_app::usecases::modules::{self, InstallInput, ModulesOut, PinInput, UpdateInput};
use jt_app::usecases::quality;
pub async fn list(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
) -> Result<Json<ModulesOut>, ApiError> {
    Ok(Json(modules::list(&s.deps, &c).await?))
}
pub async fn guide(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
) -> Result<Json<GuideOut>, ApiError> {
    Ok(Json(guide::guide(&s.deps, &c).await?))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QualityQuery {
    #[serde(default)]
    module_id: Option<String>,
}
pub async fn quality(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiQuery(q): ApiQuery<QualityQuery>,
) -> Result<Json<Vec<quality::QualityOut>>, ApiError> {
    Ok(Json(
        quality::read(&s.deps, &c, q.module_id.as_deref()).await?,
    ))
}
pub async fn guide_close(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<CloseInput>,
) -> Result<Json<GuideOut>, ApiError> {
    Ok(Json(guide::close(&s.deps, &c, &id, body).await?))
}
pub async fn install(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<InstallInput>,
) -> Result<Json<ModulesOut>, ApiError> {
    Ok(Json(modules::install(&s.deps, &c, &id, body).await?))
}
pub async fn update(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<UpdateInput>,
) -> Result<Json<ModulesOut>, ApiError> {
    Ok(Json(modules::update(&s.deps, &c, &id, body).await?))
}
pub async fn pin(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiJson(body): ApiJson<PinInput>,
) -> Result<Json<ModulesOut>, ApiError> {
    Ok(Json(modules::pin(&s.deps, &c, body).await?))
}
pub async fn remove(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<ModulesOut>, ApiError> {
    Ok(Json(modules::remove(&s.deps, &c, &id).await?))
}
pub async fn copy_save(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<copies::SaveInput>,
) -> Result<Json<ModulesOut>, ApiError> {
    Ok(Json(
        copies::save(&s.deps, &c, &id, body, Default::default()).await?,
    ))
}
pub async fn copy_remove(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<ModulesOut>, ApiError> {
    Ok(Json(copies::remove(&s.deps, &c, &id).await?))
}

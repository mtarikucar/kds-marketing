//! Tenant module registry; writes never grant agent execution permissions.
use crate::ApiQuery;
use crate::{
    error::{ApiError, ApiJson, ApiPath},
    session::WorkspaceCtx,
    state::AppState,
};
use axum::{Json, extract::State};
use jt_app::ports::{own_code::Records, snapshots::Snapshot};
use jt_app::usecases::copies::{self, CopiesOut, CopyOut, ListInput, RestoreInput, SaveInput};
use jt_app::usecases::guide::{self, CloseInput, GuideOut};
use jt_app::usecases::modules::{self, InstallInput, ModulesOut, PinInput, UpdateInput};
use jt_app::usecases::own_fields::{
    self, FieldsInput, FieldsOut, FieldsSaveInput, ValuesSaveInput,
};
use jt_app::usecases::quality;
use jt_app::usecases::records::{self, PutBackOut, ReadInput, SnapshotsOut};
use jt_app::usecases::releases::{self, HoldInput, HoldsOut, VersionInput, VersionsOut};
use uuid::Uuid;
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
    ApiJson(body): ApiJson<SaveInput>,
) -> Result<Json<CopyOut>, ApiError> {
    Ok(Json(copies::save(&s.deps, &c, &id, body).await?))
}
pub async fn copies(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiQuery(q): ApiQuery<ListInput>,
) -> Result<Json<CopiesOut>, ApiError> {
    Ok(Json(copies::list(&s.deps, &c, q).await?))
}
pub async fn copy_restore(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<RestoreInput>,
) -> Result<Json<CopyOut>, ApiError> {
    Ok(Json(copies::restore(&s.deps, &c, &id, body).await?))
}
pub async fn copy_remove(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<CopyOut>, ApiError> {
    Ok(Json(copies::remove(&s.deps, &c, &id).await?))
}
pub async fn snapshots(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<SnapshotsOut>, ApiError> {
    Ok(Json(records::snapshots(&s.deps, &c, &id).await?))
}
pub async fn snapshot_take(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<Snapshot>, ApiError> {
    Ok(Json(records::snapshot_take(&s.deps, &c, &id).await?))
}
pub async fn snapshot_check(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PutBackOut>, ApiError> {
    Ok(Json(records::snapshot_check(&s.deps, &c, id).await?))
}
pub async fn put_back(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PutBackOut>, ApiError> {
    Ok(Json(records::put_back(&s.deps, &c, id).await?))
}
/// One record's values come with the fields when it is named.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldsOf {
    record_id: Option<Uuid>,
}
pub async fn fields(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiQuery(q): ApiQuery<FieldsOf>,
) -> Result<Json<FieldsOut>, ApiError> {
    let record_ids = q.record_id.into_iter().collect();
    let input = FieldsInput { record_ids };
    Ok(Json(own_fields::read(&s.deps, &c, &id, input).await?))
}
pub async fn fields_save(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<FieldsSaveInput>,
) -> Result<Json<FieldsOut>, ApiError> {
    Ok(Json(own_fields::save(&s.deps, &c, &id, body).await?))
}
pub async fn field_values_save(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath((id, record)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<ValuesSaveInput>,
) -> Result<Json<FieldsOut>, ApiError> {
    let saved = own_fields::save_values(&s.deps, &c, &id, record, body).await?;
    Ok(Json(saved))
}
pub async fn versions(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<VersionsOut>, ApiError> {
    Ok(Json(releases::versions(&s.deps, &c, &id).await?))
}
pub async fn version_set(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<VersionInput>,
) -> Result<Json<VersionsOut>, ApiError> {
    Ok(Json(releases::version_set(&s.deps, &c, &id, body).await?))
}
pub async fn version_hold(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<HoldInput>,
) -> Result<Json<HoldsOut>, ApiError> {
    Ok(Json(releases::version_hold(&s.deps, &c, &id, body).await?))
}
pub async fn records_read(
    State(s): State<AppState>,
    WorkspaceCtx(c): WorkspaceCtx,
    ApiPath(id): ApiPath<String>,
    ApiQuery(q): ApiQuery<ReadInput>,
) -> Result<Json<Records>, ApiError> {
    Ok(Json(records::read(&s.deps, &c, &id, q).await?))
}

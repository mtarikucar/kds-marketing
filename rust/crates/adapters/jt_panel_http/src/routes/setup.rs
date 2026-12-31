//! `/api/workspace/setup` and what goes with it (`jt_app::usecases::setup`): how a new business is
//! started, who may reach what, the requests about personal data and the handover package; and
//! `/api/intake/{token}`, the welcome form, for whoever holds its link: it reads no session.

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use jt_app::error::AppError;
use jt_app::ports::setup::DataRequest;
use jt_app::usecases::setup::handover::{self, HandoverOut};
use jt_app::usecases::setup::intake::{self, IntakeSendInput};
use jt_app::usecases::setup::{
    self, ForgetInput, RequestCloseInput, RequestOpenInput, SetupOut, SetupSaveInput,
};
use uuid::Uuid;

use super::shoot::no_store;
use crate::error::{ApiError, ApiJson, ApiPath};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with how the business was started and who may reach what.
pub async fn get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<SetupOut>, ApiError> {
    Ok(Json(setup::get(&s.deps, &ctx).await?))
}

/// `200` with it as changed: only what is given changes.
pub async fn save(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<SetupSaveInput>,
) -> Result<Json<SetupOut>, ApiError> {
    Ok(Json(setup::save(&s.deps, &ctx, body).await?))
}

/// `200` with the request written down.
pub async fn request_open(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<RequestOpenInput>,
) -> Result<Json<DataRequest>, ApiError> {
    Ok(Json(setup::request_open(&s.deps, &ctx, body).await?))
}

/// `200` once the request is answered; `409 not_erased` while its person is still there.
pub async fn request_close(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<RequestCloseInput>,
) -> Result<Json<SetupOut>, ApiError> {
    Ok(Json(setup::request_close(&s.deps, &ctx, id, body).await?))
}

/// `200` once the people past the time they are kept for are erased, at most fifty.
pub async fn forget_idle(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ForgetInput>,
) -> Result<Json<SetupOut>, ApiError> {
    Ok(Json(setup::forget_idle(&s.deps, &ctx, body).await?))
}

/// `200` with what the handover package holds.
pub async fn handover(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<HandoverOut>, ApiError> {
    Ok(Json(handover::handover(&s.deps, &ctx).await?))
}

/// `200` with one part of the package, a ZIP made while it is sent. A file that cannot be read to
/// its end cuts the download off, so the browser never keeps a broken one as whole.
pub async fn handover_file(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(part): ApiPath<usize>,
) -> Result<Response, ApiError> {
    let file = handover::handover_file(&s.deps, &ctx, part).await?;
    let name = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", file.filename))
        .map_err(|_| AppError::internal("the package's name"))?;
    let body = futures_util::stream::unfold(Some(file.bytes), |bytes| async move {
        let mut bytes = bytes?;
        match bytes.next_chunk().await {
            Ok(Some(chunk)) => Some((Ok(Bytes::from(chunk)), Some(bytes))),
            Ok(None) => None,
            Err(e) => {
                tracing::error!(
                    tags.module = jt_app::gate::CORE,
                    error = %e,
                    "a handover package was cut off"
                );
                Some((Err(std::io::Error::other("cut off")), None))
            }
        }
    });
    Ok(no_store(
        (
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/zip"),
                ),
                (header::CONTENT_DISPOSITION, name),
            ],
            Body::from_stream(body),
        )
            .into_response(),
    ))
}

/// `200` with the welcome form's questions; `404` for a link that cannot be used.
pub async fn intake(
    State(s): State<AppState>,
    ApiPath(token): ApiPath<String>,
) -> Result<Response, ApiError> {
    let now = s.deps.clock.now();
    Ok(no_store(Json(
        intake::intake_page(&s.deps, &token, now).await?,
    )))
}

/// `200` once what the business told is kept.
pub async fn intake_send(
    State(s): State<AppState>,
    ApiPath(token): ApiPath<String>,
    ApiJson(body): ApiJson<IntakeSendInput>,
) -> Result<Response, ApiError> {
    let now = s.deps.clock.now();
    Ok(no_store(Json(
        intake::intake_send(&s.deps, &token, body, now).await?,
    )))
}

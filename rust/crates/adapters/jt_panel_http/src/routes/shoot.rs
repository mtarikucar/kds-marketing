//! The shoot page (`jt_app::usecases::studio::shoot_page`): `/api/studio/shoot-link` opens, reads
//! and closes its link for a signed-in owner or manager; `/api/shoot/{token}` is the page itself,
//! for whoever holds the link, and reads no session. Every answer is `Cache-Control: no-store`.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use jt_app::ports::materials::ShootRequestId;
use jt_app::usecases::studio::files::StreamOut;
use jt_app::usecases::studio::shoot_page::{self, ShootLinkOpenInput, ShootPageSendInput};

use serde_json::json;

use super::studio::{stream_input, upload_key};
use crate::error::{ApiError, ApiJson, ApiPath};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

fn no_store(body: impl IntoResponse) -> Response {
    let mut resp = body.into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// `200 {path, opened_at}`: the open link, both `null` when none is.
pub async fn link(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_link_get(&s.deps, &ctx).await?,
    )))
}

/// `200` with the link, opened when none was or when the body asks for a new one (`{renew}`).
pub async fn open(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(i): ApiJson<ShootLinkOpenInput>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_link_open(&s.deps, &ctx, i).await?,
    )))
}

/// `200` once no link is open.
pub async fn close(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_link_close(&s.deps, &ctx).await?,
    )))
}

/// `200` with the business's name and what is to be shot.
pub async fn page(
    State(s): State<AppState>,
    ApiPath(token): ApiPath<String>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_page(&s.deps, s.gate.as_ref(), &token).await?,
    )))
}

/// A streamed file, its headers those of `POST /api/studio/files/stream`: `{received, total}`
/// after a part, `{id}` once it is whole. Nothing else of the stored file is told.
pub async fn file(
    State(s): State<AppState>,
    ApiPath(token): ApiPath<String>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Result<Response, ApiError> {
    let input = stream_input(&headers)?;
    let mut source = super::device_bridge::BodySource(body.into_data_stream());
    let out =
        shoot_page::shoot_page_file(&s.deps, s.gate.as_ref(), &token, input, &mut source).await?;
    Ok(no_store(match out {
        StreamOut::Stored(file) => Json(json!({ "id": file.id })).into_response(),
        received => Json(received).into_response(),
    }))
}

/// `200 {discarded}` once the upload named by `X-Jeeta-Request-Key` is given up.
pub async fn file_abort(
    State(s): State<AppState>,
    ApiPath(token): ApiPath<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let key = upload_key(&headers)?;
    Ok(no_store(Json(
        shoot_page::shoot_page_file_abort(&s.deps, s.gate.as_ref(), &token, key).await?,
    )))
}

/// `200` with the page as it is once the files are the request's.
pub async fn send(
    State(s): State<AppState>,
    ApiPath((token, request_id)): ApiPath<(String, ShootRequestId)>,
    ApiJson(i): ApiJson<ShootPageSendInput>,
) -> Result<Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_page_send(&s.deps, s.gate.as_ref(), &token, request_id, i).await?,
    )))
}

//! The shoot page (`jt_app::usecases::studio::shoot_page`), `/api/shoot/{token}`: for whoever
//! holds the link (`/api/studio/shoot-link` opens it), and it reads no session. Every answer is `Cache-Control: no-store`.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use jt_app::ports::materials::ShootRequestId;
use jt_app::usecases::studio::files::StreamOut;
use jt_app::usecases::studio::shoot_page::{self, ShootPageSendInput};

use serde_json::json;

use super::studio::{stream_input, upload_key};
use crate::error::{ApiError, ApiJson, ApiPath};
use crate::state::AppState;

pub(super) fn no_store(body: impl IntoResponse) -> Response {
    let mut resp = body.into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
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

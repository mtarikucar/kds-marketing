//! `/api/designs`: the design module for a person in the panel (`jt_app::usecases::design`).
//! Every JSON route answers `200` with the JSON its MCP tool answers; a file's bytes are read by
//! the panel only.

use axum::Json;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use jt_app::ports::studio::FileId;
use jt_app::usecases::design::{
    self, DesignOut, FileOut, FileUploadInput, GetInput, ListInput, ListOut, RecheckInput,
    SaveInput, SendInput,
};
use uuid::Uuid;

use crate::error::{ApiError, ApiJson, ApiPath, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with the workspace's parts, the one changed last first: `?limit`, `?cursor`.
pub async fn list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(query): ApiQuery<ListInput>,
) -> Result<Json<ListOut>, ApiError> {
    Ok(Json(design::list(&state.deps, &ctx, query).await?))
}

/// `200` with the part, its history and one version: `?version`, the latest when left out.
pub async fn get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(key): ApiPath<String>,
    ApiQuery(query): ApiQuery<GetInput>,
) -> Result<Json<DesignOut>, ApiError> {
    Ok(Json(design::get(&state.deps, &ctx, &key, query).await?))
}

/// `200` with the part and its new version.
pub async fn version_save(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(key): ApiPath<String>,
    ApiJson(body): ApiJson<SaveInput>,
) -> Result<Json<DesignOut>, ApiError> {
    Ok(Json(
        design::version_save(&state.deps, &ctx, &key, body).await?,
    ))
}

/// `200` with the part and its latest version, checked again; `409 already_sent` once it went.
pub async fn recheck(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(key): ApiPath<String>,
    ApiJson(body): ApiJson<RecheckInput>,
) -> Result<Json<DesignOut>, ApiError> {
    Ok(Json(design::recheck(&state.deps, &ctx, &key, body).await?))
}

/// `200` with the file added to the part's latest version.
pub async fn file_upload(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(key): ApiPath<String>,
    ApiJson(body): ApiJson<FileUploadInput>,
) -> Result<Json<FileOut>, ApiError> {
    Ok(Json(
        design::file_upload(&state.deps, &ctx, &key, body).await?,
    ))
}

/// The name a download carries: the file's own, with what a header cannot hold replaced.
fn download_name(filename: &str) -> String {
    let safe: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("attachment; filename=\"{safe}\"")
}

/// An address the page puts in a picture also names its tab's workspace, so others are let by.
#[derive(serde::Deserialize)]
pub struct FileQuery {
    /// A picture as the small copy a list shows.
    #[serde(default)]
    small: bool,
}

/// A design file's bytes (`design.file`), from the panel's own origin: the model the page shows,
/// a picture, or a file to download. Served as the type its role gave it and always as a
/// download, never cached, and nothing in it may run, load or be framed: the page reads the
/// model and the picture with a request of its own.
pub async fn file(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<FileQuery>,
) -> Result<Response, ApiError> {
    let file = match query.small {
        true => design::small_file(&state.deps, &ctx, FileId(id)).await?,
        false => design::file(&state.deps, &ctx, FileId(id)).await?,
    };
    Ok((
        [
            (header::CONTENT_TYPE, file.mime),
            (header::CACHE_CONTROL, "no-store, private".to_owned()),
            (header::CONTENT_DISPOSITION, download_name(&file.filename)),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox; frame-ancestors 'none'".to_owned(),
            ),
        ],
        file.bytes,
    )
        .into_response())
}

/// `200` with the part, its latest version sent; `409 open_items` (with them in
/// `details.open_items`) while a check is open, `409 already_sent` once it went.
pub async fn send(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(key): ApiPath<String>,
    ApiJson(body): ApiJson<SendInput>,
) -> Result<Json<DesignOut>, ApiError> {
    Ok(Json(design::send(&state.deps, &ctx, &key, body).await?))
}

#[cfg(test)]
mod tests {
    use super::download_name;

    #[test]
    fn a_download_name_holds_nothing_a_header_cannot() {
        assert_eq!(
            download_name("motor-braketi.step"),
            "attachment; filename=\"motor-braketi.step\""
        );
        assert_eq!(
            download_name("açınım \"v2\"\r\n.dxf"),
            "attachment; filename=\"a__n_m__v2___.dxf\""
        );
    }
}

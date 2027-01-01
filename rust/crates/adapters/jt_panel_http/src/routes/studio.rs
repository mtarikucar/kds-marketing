//! Studio controls use the same strict DTOs and services as MCP.
use crate::{
    error::{ApiError, ApiJson},
    session::WorkspaceCtx,
    state::AppState,
};
use axum::{Json, extract::State};
use jt_app::ports::studio::StudioControl;
use jt_app::usecases::copies::ScopeInput;
use jt_app::usecases::studio::control::{self, ApprovalInput, ApprovalOut, BrakeInput};
pub async fn brake(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<BrakeInput>,
) -> Result<Json<StudioControl>, ApiError> {
    Ok(Json(control::brake(&s.deps, &ctx, body).await?))
}
pub async fn approve(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ApprovalInput>,
) -> Result<Json<ApprovalOut>, ApiError> {
    Ok(Json(control::approve(&s.deps, &ctx, body).await?))
}

use jt_app::usecases::studio::tiktok;
/// The TikTok posting screen's publish button: the choice, for the slot of the path.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TiktokPostBody {
    pub expected_revision: u64,
    pub post: jt_app::ports::connectors::TiktokPost,
}
pub async fn tiktok_posting(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<SlotId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<tiktok::TiktokPostingOut>, ApiError> {
    Ok(Json(tiktok::tiktok_posting(&s.deps, &ctx, id).await?))
}
pub async fn tiktok_metrics(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<SlotId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<tiktok::TiktokMetricsOut>, ApiError> {
    Ok(Json(tiktok::tiktok_metrics(&s.deps, &ctx, id).await?))
}
pub async fn tiktok_post(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<SlotId>,
    ApiJson(body): ApiJson<TiktokPostBody>,
) -> Result<Json<ApprovalOut>, ApiError> {
    Ok(Json(
        tiktok::tiktok_post(
            &s.deps,
            &ctx,
            tiktok::TiktokPostInput {
                slot_id: id,
                expected_revision: body.expected_revision,
                post: body.post,
            },
        )
        .await?,
    ))
}

use crate::error::{ApiPath, ApiQuery};
use jt_app::ports::studio::SlotId;
use jt_app::usecases::studio::{trends, work};
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelBody {
    pub expected_revision: u64,
    pub reason: String,
}
pub async fn pending(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<ScopeInput>,
) -> Result<Json<work::PendingStudioOut>, ApiError> {
    Ok(Json(work::pending_of(&s.deps, &ctx, q).await?))
}
pub async fn slot_get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<SlotId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<work::SlotOut>, ApiError> {
    Ok(Json(work::slot_get(&s.deps, &ctx, id).await?))
}
pub async fn slot_cancel(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<SlotId>,
    ApiJson(body): ApiJson<CancelBody>,
) -> Result<Json<work::SlotOut>, ApiError> {
    Ok(Json(
        work::slot_cancel(
            &s.deps,
            &ctx,
            work::CancelSlotInput {
                slot_id: id,
                expected_revision: body.expected_revision,
                reason: body.reason,
            },
        )
        .await?,
    ))
}
pub async fn trend_record(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<trends::TrendInput>,
) -> Result<Json<jt_app::ports::studio::TrendSignal>, ApiError> {
    Ok(Json(trends::trend_record(&s.deps, &ctx, body).await?))
}
pub async fn hypothesis_propose(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<jt_strategy::HypothesisInput>,
) -> Result<Json<trends::HypothesisProposalOut>, ApiError> {
    Ok(Json(trends::hypothesis_propose(&s.deps, &ctx, body).await?))
}

pub async fn file_upload(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<jt_app::usecases::studio::files::FileUploadInput>,
) -> Result<Json<jt_app::ports::files::StoredFile>, ApiError> {
    Ok(Json(
        jt_app::usecases::studio::files::file_upload(&s.deps, &ctx, body).await?,
    ))
}
/// The name `X-Jeeta-Filename` carries: the panel sends it URL-encoded (`encodeURIComponent`), so
/// any name reaches the server as ASCII. `None` when it does not decode to UTF-8.
fn decoded_filename(value: &str) -> Option<String> {
    let raw = value.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        if raw[at] == b'%' {
            let hex = raw.get(at + 1..at + 3)?;
            let byte = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
            out.push(byte);
            at += 3;
        } else {
            out.push(raw[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The file a streamed upload's headers name ([`file_stream`]); a missing or undecodable header is
/// `422` naming it.
pub(super) fn stream_input(
    headers: &axum::http::HeaderMap,
) -> Result<jt_app::usecases::studio::files::FileStreamInput, jt_app::error::AppError> {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let missing = |field: &str| {
        jt_app::error::AppError::validation(
            format!("the request names its file's {field} in a header"),
            serde_json::json!({ "field": field }),
        )
    };
    Ok(jt_app::usecases::studio::files::FileStreamInput {
        filename: header("x-jeeta-filename")
            .and_then(decoded_filename)
            .ok_or_else(|| missing("filename"))?,
        request_key: header("x-jeeta-request-key")
            .map(str::to_owned)
            .ok_or_else(|| missing("request_key"))?,
        content_type: header(axum::http::header::CONTENT_TYPE.as_str()).map(str::to_owned),
        declared_len: header(axum::http::header::CONTENT_LENGTH.as_str())
            .and_then(|v| v.parse().ok()),
        content_range: header(axum::http::header::CONTENT_RANGE.as_str()).map(str::to_owned),
    })
}

/// The upload an abort's header names ([`file_stream_abort`]).
pub(super) fn upload_key(headers: &axum::http::HeaderMap) -> Result<&str, jt_app::error::AppError> {
    headers
        .get("x-jeeta-request-key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            jt_app::error::AppError::validation(
                "the request names its upload's request_key in a header",
                serde_json::json!({ "field": "request_key" }),
            )
        })
}

/// `studio.file_stream` (design 2026-11-29 §5.6.5): `200` with the stored file, as
/// `POST /api/studio/files` answers it, for the file that is the request's whole body: its type
/// as `Content-Type`, its name URL-encoded as `X-Jeeta-Filename`, the retry key as
/// `X-Jeeta-Request-Key`. No JSON envelope, no base64: the body is streamed into the file store,
/// never held whole. A missing or undecodable header is `422` naming it. With `Content-Range:
/// bytes a-b/total` the body is one part of the file, answered `{received, total}` until the last
/// part answers the stored file; `bytes */total` with no body asks how much is held.
pub async fn file_stream(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    headers: axum::http::HeaderMap,
    body: axum::body::Body,
) -> Result<Json<jt_app::usecases::studio::files::StreamOut>, ApiError> {
    use jt_app::usecases::studio::files::file_stream;
    let input = stream_input(&headers)?;
    let mut source = super::device_bridge::BodySource(body.into_data_stream());
    Ok(Json(file_stream(&s.deps, &ctx, input, &mut source).await?))
}
/// `studio.file_stream_abort` (design 2026-11-29 §5.6.5): `200 {discarded}` once the file the
/// person was sending in parts under `X-Jeeta-Request-Key` is given up; its staged bytes go.
pub async fn file_stream_abort(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    headers: axum::http::HeaderMap,
) -> Result<Json<jt_app::usecases::studio::files::AbortOut>, ApiError> {
    use jt_app::usecases::studio::files::file_stream_abort;
    let key = upload_key(&headers)?;
    Ok(Json(file_stream_abort(&s.deps, &ctx, key).await?))
}
pub async fn piece_submit(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<SlotId>,
    ApiJson(mut body): ApiJson<serde_json::Value>,
) -> Result<Json<work::SlotOut>, ApiError> {
    let object = body.as_object_mut().ok_or_else(|| {
        jt_app::error::AppError::validation("expected object", serde_json::json!({}))
    })?;
    if object.contains_key("slot_id") {
        return Err(jt_app::error::AppError::validation(
            "slot_id is a path parameter",
            serde_json::json!({}),
        )
        .into());
    }
    object.insert("slot_id".into(), serde_json::json!(id));
    let input = serde_json::from_value(body).map_err(|_| {
        jt_app::error::AppError::validation("invalid piece input", serde_json::json!({}))
    })?;
    Ok(Json(
        jt_app::usecases::studio::pieces::piece_submit(&s.deps, &ctx, input).await?,
    ))
}

pub async fn learned(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<jt_app::usecases::studio::learning::LearnedQuery>,
) -> Result<Json<jt_app::usecases::studio::learning::LearnedOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::studio::learning::learned(&s.deps, &ctx, q).await?,
    ))
}
pub async fn judgment_record(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(i): ApiJson<jt_app::usecases::studio::learning::JudgmentInput>,
) -> Result<Json<jt_app::usecases::studio::learning::JudgmentOut>, ApiError> {
    Ok(Json(
        jt_app::usecases::studio::learning::judgment_record(&s.deps, &ctx, i).await?,
    ))
}

use jt_app::usecases::studio::ads;
pub async fn adsets_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(body): ApiQuery<ads::AdSetsQuery>,
) -> Result<Json<Vec<jt_app::ports::connectors::AdSet>>, ApiError> {
    Ok(Json(ads::adsets_list(&s.deps, &ctx, body).await?))
}
pub async fn adset_bind(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ads::BindAdSetInput>,
) -> Result<Json<jt_app::ports::studio::AdSetBinding>, ApiError> {
    Ok(Json(ads::adset_bind(&s.deps, &ctx, body).await?))
}
pub async fn budget_move(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ads::BudgetMoveInput>,
) -> Result<Json<ads::BudgetMoveOut>, ApiError> {
    Ok(Json(ads::budget_move(&s.deps, &ctx, body).await?))
}

use jt_app::usecases::studio::views;
pub async fn overview(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(input): ApiQuery<views::StudioQuery>,
) -> Result<Json<views::StudioOverview>, ApiError> {
    Ok(Json(views::overview(&s.deps, &ctx, input).await?))
}
pub async fn ledger(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(input): ApiQuery<views::StudioLedgerQuery>,
) -> Result<Json<views::StudioLedgerPage>, ApiError> {
    Ok(Json(views::ledger(&s.deps, &ctx, input).await?))
}
pub async fn ledger_export(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(input): ApiJson<views::StudioLedgerExportInput>,
) -> Result<Json<views::LedgerExportOut>, ApiError> {
    Ok(Json(views::ledger_export(&s.deps, &ctx, input).await?))
}

// The materials library (spec 2026-11-03 §5.2): every route answers the JSON its MCP tool answers
// (a list as a bare array); the panel-only ones are a human's decisions (D4).
use jt_app::ports::materials::{CalendarEntry, Material, MaterialId, MaterialPolicy, Olay, OlayId};
use jt_app::ports::materials::{ShootRequest, ShootRequestId};
use jt_app::usecases::studio::library;

/// The JSON `body` with the path's `fields` added, read as `T`: a path field in the body is
/// `VALIDATION`.
pub(super) fn path_body<T: serde::de::DeserializeOwned>(
    mut body: serde_json::Value,
    fields: &[(&str, serde_json::Value)],
) -> Result<T, ApiError> {
    let object = body.as_object_mut().ok_or_else(|| {
        jt_app::error::AppError::validation("expected object", serde_json::json!({}))
    })?;
    for (field, value) in fields {
        if object.contains_key(*field) {
            return Err(jt_app::error::AppError::validation(
                format!("{field} is a path parameter"),
                serde_json::json!({ "field": field }),
            )
            .into());
        }
        object.insert((*field).to_owned(), value.clone());
    }
    Ok(serde_json::from_value(body).map_err(jt_app::error::AppError::from)?)
}

pub async fn olays_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<library::OlaysQuery>,
) -> Result<Json<Vec<library::OlayListItem>>, ApiError> {
    Ok(Json(library::olays_list(&s.deps, &ctx, q).await?))
}
pub async fn olay_get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(olay_id): ApiPath<OlayId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<library::OlayDetail>, ApiError> {
    Ok(Json(
        library::olay_get(&s.deps, &ctx, library::OlayIdInput { olay_id }).await?,
    ))
}
pub async fn olay_create(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<library::OlayCreateInput>,
) -> Result<Json<Olay>, ApiError> {
    Ok(Json(library::olay_create(&s.deps, &ctx, body).await?))
}
pub async fn olay_update(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<OlayId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Olay>, ApiError> {
    let input = path_body(body, &[("olay_id", serde_json::json!(id))])?;
    Ok(Json(library::olay_update(&s.deps, &ctx, input).await?))
}
/// A human owner or manager confirms a proposed olay (`{expected_revision}`).
pub async fn olay_confirm(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<OlayId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Olay>, ApiError> {
    let input = path_body(body, &[("olay_id", serde_json::json!(id))])?;
    Ok(Json(library::olay_confirm(&s.deps, &ctx, input).await?))
}
pub async fn materials_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<library::MaterialsQuery>,
) -> Result<Json<library::MaterialsOut>, ApiError> {
    Ok(Json(library::materials_list(&s.deps, &ctx, q).await?))
}
pub async fn material_get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(material_id): ApiPath<MaterialId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<library::MaterialDetail>, ApiError> {
    Ok(Json(
        library::material_get(&s.deps, &ctx, library::MaterialIdInput { material_id }).await?,
    ))
}
pub async fn material_intelligence_get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(material_id): ApiPath<MaterialId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<library::MaterialIntelligenceOut>, ApiError> {
    Ok(Json(
        library::material_intelligence_get(&s.deps, &ctx, library::MaterialIdInput { material_id })
            .await?,
    ))
}
pub async fn material_preview(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(material_id): ApiPath<MaterialId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<library::MaterialPreview>, ApiError> {
    Ok(Json(
        library::material_preview(&s.deps, &ctx, library::MaterialIdInput { material_id }).await?,
    ))
}
pub async fn material_intelligence_update(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<library::MaterialIntelligenceOut>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(
        library::material_intelligence_update(&s.deps, &ctx, input).await?,
    ))
}
pub async fn material_analysis_retry(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<library::MaterialIntelligenceOut>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(
        library::material_analysis_retry(&s.deps, &ctx, input).await?,
    ))
}
pub async fn material_add(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<library::MaterialAddInput>,
) -> Result<Json<library::MaterialAddOut>, ApiError> {
    Ok(Json(library::material_add(&s.deps, &ctx, body).await?))
}
pub async fn material_tag(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Material>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(library::material_tag(&s.deps, &ctx, input).await?))
}
/// The permission behind the file (`{expected_revision, given_by, scope, said, document, until}`).
pub async fn material_rights(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Material>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(library::material_rights(&s.deps, &ctx, input).await?))
}
/// A human owner or manager sets the share permission (`{expected_revision, permission}`).
pub async fn material_permission(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Material>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(
        library::material_permission(&s.deps, &ctx, input).await?,
    ))
}
/// A human owner or manager frees a real material, or takes it back (`{expected_revision, free}`).
pub async fn material_free(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Material>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(library::material_free(&s.deps, &ctx, input).await?))
}
/// A human owner or manager binds a material to another olay or genel
/// (`{expected_revision, binding}`).
pub async fn material_bind(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Material>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(library::material_bind(&s.deps, &ctx, input).await?))
}
/// A human owner or manager deletes a material (`{expected_revision, confirm: true}`).
pub async fn material_delete(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<MaterialId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<Material>, ApiError> {
    let input = path_body(body, &[("material_id", serde_json::json!(id))])?;
    Ok(Json(library::material_delete(&s.deps, &ctx, input).await?))
}
pub async fn slot_materials(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(slot_id): ApiPath<SlotId>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<library::SlotMaterialsOut>, ApiError> {
    Ok(Json(
        library::slot_materials(&s.deps, &ctx, library::SlotMaterialsInput { slot_id }).await?,
    ))
}
pub async fn calendar_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<library::CalendarQuery>,
) -> Result<Json<library::CalendarOut>, ApiError> {
    Ok(Json(library::calendar_list(&s.deps, &ctx, q).await?))
}
/// A human owner or manager edits a year's calendar entry or enters its dates.
pub async fn calendar_set(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath((key, year)): ApiPath<(String, i32)>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<CalendarEntry>, ApiError> {
    let input = path_body(
        body,
        &[
            ("key", serde_json::json!(key)),
            ("year", serde_json::json!(year)),
        ],
    )?;
    Ok(Json(library::calendar_set(&s.deps, &ctx, input).await?))
}
/// A human owner or manager sets the materials policy (`{lead_days, reuse_days, recap_days}`, and
/// `ai_standalone` when it changes).
pub async fn material_policy_set(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<library::MaterialPolicyInput>,
) -> Result<Json<MaterialPolicy>, ApiError> {
    Ok(Json(
        library::material_policy_set(&s.deps, &ctx, body).await?,
    ))
}
/// A human owner or manager releases the caption findings of the slot's piece at its revision
/// (`{expected_revision, digest}`, the digest its `material_check` shows).
pub async fn material_check_release(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<SlotId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<work::SlotOut>, ApiError> {
    let input = path_body(body, &[("slot_id", serde_json::json!(id))])?;
    Ok(Json(
        jt_app::usecases::studio::materials::material_check_release(&s.deps, &ctx, input).await?,
    ))
}
pub async fn shoot_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<library::ShootQuery>,
) -> Result<Json<Vec<library::ShootRow>>, ApiError> {
    Ok(Json(library::shoot_list(&s.deps, &ctx, q).await?))
}
pub async fn shoot_request(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<library::ShootRequestInput>,
) -> Result<Json<ShootRequest>, ApiError> {
    Ok(Json(library::shoot_request(&s.deps, &ctx, body).await?))
}
pub async fn shoot_plan(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<library::ShootPlanInput>,
) -> Result<Json<Vec<library::ShootRow>>, ApiError> {
    Ok(Json(library::shoot_plan(&s.deps, &ctx, body).await?))
}
pub async fn shoot_resolve(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<ShootRequestId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<ShootRequest>, ApiError> {
    let input = path_body(body, &[("request_id", serde_json::json!(id))])?;
    Ok(Json(library::shoot_resolve(&s.deps, &ctx, input).await?))
}

use super::shoot::no_store;
use jt_app::usecases::studio::shoot_page::{self, ShootLinkOpenInput};
/// `200 {path, opened_at}`: the open link, both `null` when none is.
pub async fn shoot_link_get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<axum::response::Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_link_get(&s.deps, &ctx).await?,
    )))
}

/// `200` with the link, opened when none was or when the body asks for a new one (`{renew}`).
pub async fn shoot_link_open(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(i): ApiJson<ShootLinkOpenInput>,
) -> Result<axum::response::Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_link_open(&s.deps, &ctx, i).await?,
    )))
}

/// `200` once no link is open.
pub async fn shoot_link_close(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<axum::response::Response, ApiError> {
    Ok(no_store(Json(
        shoot_page::shoot_link_close(&s.deps, &ctx).await?,
    )))
}

use jt_app::ports::posts::{PackageRequest, PackageRequestId, PostingSettings};
use jt_app::usecases::studio::posts;
pub async fn post_requests(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<posts::PackageQuery>,
) -> Result<Json<Vec<PackageRequest>>, ApiError> {
    Ok(Json(posts::post_requests(&s.deps, &ctx, q).await?))
}
/// An answer to the package request of the path: `{request_key, posts}`.
pub async fn posts_propose(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<PackageRequestId>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<posts::PackageProposalOut>, ApiError> {
    let input = path_body(body, &[("request_id", serde_json::json!(id))])?;
    Ok(Json(posts::posts_propose(&s.deps, &ctx, input).await?))
}
pub async fn posts_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<posts::PostsQuery>,
) -> Result<Json<posts::PostsOut>, ApiError> {
    Ok(Json(posts::posts_list(&s.deps, &ctx, q).await?))
}
pub async fn weekly_summary(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<posts::SummaryQuery>,
) -> Result<Json<posts::WeeklySummaryOut>, ApiError> {
    Ok(Json(posts::weekly_summary(&s.deps, &ctx, q).await?))
}
/// A human owner or manager sets the posting policy (`{policy, tz}`).
pub async fn posting_policy_set(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<PostingSettings>,
) -> Result<Json<PostingSettings>, ApiError> {
    Ok(Json(posts::posting_policy_set(&s.deps, &ctx, body).await?))
}

/// Batched public metadata, avoiding a per-card query in the materials library.
pub async fn material_intelligence_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<Vec<library::MaterialIntelligenceOut>>, ApiError> {
    Ok(Json(
        library::material_intelligence_list(&s.deps, &ctx).await?,
    ))
}
pub async fn material_production_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<library::MaterialProductionQuery>,
) -> Result<Json<Vec<jt_app::ports::material_productions::MaterialProduction>>, ApiError> {
    Ok(Json(
        library::material_production_list(&s.deps, &ctx, q).await?,
    ))
}
pub async fn material_production_request(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<library::MaterialProductionRequestInput>,
) -> Result<Json<jt_app::ports::material_productions::MaterialProduction>, ApiError> {
    Ok(Json(
        library::material_production_request(&s.deps, &ctx, body).await?,
    ))
}

use jt_app::ports::production_projects::ProductionProject;
use jt_app::usecases::studio::{project_schedule as schedule, projects};
pub async fn project_list(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<projects::ProjectQuery>,
) -> Result<Json<projects::ProjectListOut>, ApiError> {
    Ok(Json(projects::project_list(&s.deps, &ctx, q).await?))
}
pub async fn project_get(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<uuid::Uuid>,
    ApiQuery(_): ApiQuery<work::EmptyInput>,
) -> Result<Json<projects::ProjectDetail>, ApiError> {
    Ok(Json(
        projects::project_get(&s.deps, &ctx, projects::ProjectIdInput { project_id: id }).await?,
    ))
}
pub async fn project_create(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(i): ApiJson<projects::ProjectCreateInput>,
) -> Result<Json<ProductionProject>, ApiError> {
    Ok(Json(projects::project_create(&s.deps, &ctx, i).await?))
}
pub async fn project_update(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<uuid::Uuid>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<ProductionProject>, ApiError> {
    let i = path_body(body, &[("project_id", serde_json::json!(id))])?;
    Ok(Json(projects::project_update(&s.deps, &ctx, i).await?))
}
pub async fn project_materials(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<uuid::Uuid>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<ProductionProject>, ApiError> {
    let i = path_body(body, &[("project_id", serde_json::json!(id))])?;
    Ok(Json(projects::project_materials(&s.deps, &ctx, i).await?))
}
pub async fn project_request(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<uuid::Uuid>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<ProductionProject>, ApiError> {
    let i = path_body(body, &[("project_id", serde_json::json!(id))])?;
    Ok(Json(projects::project_request(&s.deps, &ctx, i).await?))
}
pub async fn project_production(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<uuid::Uuid>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<projects::ProjectProductionOut>, ApiError> {
    let i = path_body(body, &[("project_id", serde_json::json!(id))])?;
    Ok(Json(projects::project_production(&s.deps, &ctx, i).await?))
}
pub async fn project_publication(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<uuid::Uuid>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<ProductionProject>, ApiError> {
    let i = path_body(body, &[("project_id", serde_json::json!(id))])?;
    Ok(Json(projects::project_publication(&s.deps, &ctx, i).await?))
}
pub async fn project_request_update(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath((project, request)): ApiPath<(uuid::Uuid, uuid::Uuid)>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<ProductionProject>, ApiError> {
    let i = path_body(
        body,
        &[
            ("project_id", serde_json::json!(project)),
            ("request_id", serde_json::json!(request)),
        ],
    )?;
    Ok(Json(
        projects::project_request_update(&s.deps, &ctx, i).await?,
    ))
}
pub async fn project_schedule(
    State(s): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath((project, output)): ApiPath<(uuid::Uuid, uuid::Uuid)>,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Result<Json<schedule::ProjectScheduleOut>, ApiError> {
    let i = path_body(
        body,
        &[
            ("project_id", serde_json::json!(project)),
            ("output_id", serde_json::json!(output)),
        ],
    )?;
    Ok(Json(schedule::project_schedule(&s.deps, &ctx, i).await?))
}

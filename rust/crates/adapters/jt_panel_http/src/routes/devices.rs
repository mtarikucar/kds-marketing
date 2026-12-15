//! `/api/devices`: the workspace's phones for a person in the panel (spec
//! `2026-10-28-device-bridge-design.md` §5.4): the phones, reading a screen, running a command on
//! a phone, one command, and a phone's log. Every route answers `200` with the JSON its MCP tool
//! answers (a list as a bare array). The device bridge's own routes are `/api/devices/bridge/*`
//! ([`super::device_bridge`]).

use axum::Json;
use axum::extract::State;
use jt_app::usecases::devices::agent::{
    self, ActInput, CommandOut, LogQuery, LoggedCommand, ObserveInput, PhoneOut, WaitQuery,
};
use jt_app::usecases::devices::chat_send::{self, ChatSendInput, ChatSendOut};
use jt_app::usecases::devices::pairing::{self, ApproveIn, ApproveOut, PairingOut, StartIn};
use jt_capability::CapabilityId;
use uuid::Uuid;

use crate::error::{ApiError, ApiJson, ApiPath, ApiQuery};
use crate::session::WorkspaceCtx;
use crate::state::AppState;

/// `200` with the phones that are not retired.
pub async fn list(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Result<Json<Vec<PhoneOut>>, ApiError> {
    Ok(Json(agent::list(&state.deps, &ctx).await?))
}

/// `200` with the `observe` command queued for the phone, as it stands after the wait. The body
/// is `{screenshot?, wait_s?}`.
pub async fn observe(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(phone): ApiPath<CapabilityId>,
    ApiJson(body): ApiJson<ObserveInput>,
) -> Result<Json<CommandOut>, ApiError> {
    Ok(Json(agent::observe(&state.deps, &ctx, phone, body).await?))
}

/// `200` with the command queued for the phone, as it stands after the wait. The body is
/// `{command, wait_s?}`; a phone that cannot take it is `409` (`device_offline`,
/// `phone_retired`) or `422` (`unsupported_by_bridge`, `unicode_unsupported`, a bound).
pub async fn act(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(phone): ApiPath<CapabilityId>,
    ApiJson(body): ApiJson<ActInput>,
) -> Result<Json<CommandOut>, ApiError> {
    Ok(Json(agent::act(&state.deps, &ctx, phone, body).await?))
}

/// `200` with the command, once it ended or after `?wait_s=` seconds (20 at most).
pub async fn command_get(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<WaitQuery>,
) -> Result<Json<CommandOut>, ApiError> {
    Ok(Json(
        agent::command_get(&state.deps, &ctx, id, query).await?,
    ))
}

/// `200` with the phone's most recent commands, newest first, without their results: `?limit=`.
pub async fn commands(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(phone): ApiPath<CapabilityId>,
    ApiQuery(query): ApiQuery<LogQuery>,
) -> Result<Json<Vec<LoggedCommand>>, ApiError> {
    Ok(Json(
        agent::commands(&state.deps, &ctx, phone, query).await?,
    ))
}

/// `200` with what the phone did: one message sent from the workspace's own phone through a chat
/// app (`devices::chat_send`). The body is `{app, to, text, phone?}`; a step that failed is `409`
/// (`phone_send_failed`, with the step), no phone online `409` (`device_offline`).
pub async fn chat_send(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ChatSendInput>,
) -> Result<Json<ChatSendOut>, ApiError> {
    Ok(Json(chat_send::send(&state.deps, &ctx, body).await?))
}

/// `200` with where the bridge's new key stands: `pending` with the code to show, or `paired` /
/// `revoked` when its key is already stored (`devices::pairing::start`). No credential: the bridge
/// has no key Jeeta knows yet. The body is `{bridge_id, key_hash, key_prefix}`.
pub async fn pair_start(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<StartIn>,
) -> Result<Json<PairingOut>, ApiError> {
    Ok(Json(pairing::start(&state.deps, body).await?))
}

/// The body of [`pair_status`].
#[derive(serde::Deserialize)]
pub struct PairStatusBody {
    pub key_hash: String,
}

/// `200` with where the bridge's key stands: `paired`, `revoked`, `pending` (without the code) or
/// `unknown` (`devices::pairing::status`). No credential, as [`pair_start`].
pub async fn pair_status(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<PairStatusBody>,
) -> Result<Json<PairingOut>, ApiError> {
    Ok(Json(pairing::status(&state.deps, &body.key_hash).await?))
}

/// `200` with the key a pairing code was approved into, never its plaintext
/// (`devices::pairing::approve`). The body is `{code, name?}`; an unknown or expired code is
/// `404` (`pairing_code_unknown`).
pub async fn pair_approve(
    State(state): State<AppState>,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(body): ApiJson<ApproveIn>,
) -> Result<Json<ApproveOut>, ApiError> {
    Ok(Json(pairing::approve(&state.deps, &ctx, body).await?))
}

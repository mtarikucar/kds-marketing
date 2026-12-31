//! `POST /hooks/telegram/{workspace_id}/{bot_id}`: a workspace's Telegram bot's updates; see the
//! crate docs for the answers.

use std::sync::atomic::Ordering;

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use jt_app::usecases::webhook::{self, Delivery};
use jt_connector::TELEGRAM_SECRET_HEADER;
use jt_tenancy::WorkspaceId;

use crate::{DROPPED_TELEGRAM, TELEGRAM_BODY_LIMIT, WebhookState, raw};

/// A delivery (see the crate docs). The URL and the secret are checked, the secret in constant
/// time, before the body is read; every refusal is the same bare `404`.
pub(crate) async fn receive(
    State(state): State<WebhookState>,
    path: Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> StatusCode {
    let Ok(Path((workspace_id, bot_id))) = path else {
        return StatusCode::NOT_FOUND;
    };
    let Ok(ws) = workspace_id.parse::<WorkspaceId>() else {
        return StatusCode::NOT_FOUND;
    };
    if bot_id.is_empty() || bot_id.len() > 20 || !bot_id.bytes().all(|b| b.is_ascii_digit()) {
        return StatusCode::NOT_FOUND;
    }
    let secret = headers
        .get(TELEGRAM_SECRET_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if secret.is_empty() {
        return StatusCode::NOT_FOUND;
    }
    let deps = state.deps.as_ref();
    let capability = match webhook::telegram_hook_open(deps, ws, &bot_id, secret).await {
        Ok(Some(capability)) => capability,
        Ok(None) => return StatusCode::NOT_FOUND,
        Err(e) => {
            tracing::error!(
                tags.module = jt_app::usecases::modules::INBOX,
                provider = "telegram",
                code = e.code.as_str(),
                "cannot check a delivery; Telegram will redeliver"
            );
            return StatusCode::SERVICE_UNAVAILABLE;
        }
    };
    let raw = match raw::read(body, TELEGRAM_BODY_LIMIT).await {
        Ok(raw) => raw,
        Err(e) => return e.status(),
    };
    let draft = match jt_telegram::update::parse(&raw, &bot_id) {
        Ok(Some(draft)) => draft,
        // An update the inbox does not take (an edit, a group's message, ...), or one the parser
        // cannot read: acknowledged, nothing stored (Telegram would only redeliver it).
        Ok(None) | Err(_) => {
            DROPPED_TELEGRAM.fetch_add(1, Ordering::Relaxed);
            return StatusCode::OK;
        }
    };
    match webhook::receive_telegram(deps, ws, capability, draft, &raw).await {
        Ok(Delivery::Stored(_) | Delivery::Duplicate) => StatusCode::OK,
        Ok(_) => {
            DROPPED_TELEGRAM.fetch_add(1, Ordering::Relaxed);
            StatusCode::OK
        }
        Err(e) => {
            tracing::error!(
                tags.module = jt_app::usecases::modules::INBOX,
                provider = "telegram",
                code = e.code.as_str(),
                "cannot store a delivery; Telegram will redeliver"
            );
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

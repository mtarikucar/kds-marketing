//! `POST /hooks/verimor/{workspace_id}/{token}`: what a workspace's Verimor PBX tells of its
//! calls; see the crate docs for the answers.

use std::sync::atomic::Ordering;

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use jt_app::usecases::webhook::{self, Delivery};
use jt_tenancy::WorkspaceId;

use crate::{DROPPED_VERIMOR, VERIMOR_BODY_LIMIT, WebhookState, raw};

/// A delivery (see the crate docs). An empty one is the PBX trying the address before it takes it,
/// while the connection that wrote it is still being made: it is answered without looking anything
/// up, the same for every address.
pub(crate) async fn receive(
    State(state): State<WebhookState>,
    path: Result<Path<(String, String)>, PathRejection>,
    body: Body,
) -> StatusCode {
    let raw = match raw::read(body, VERIMOR_BODY_LIMIT).await {
        Ok(raw) => raw,
        Err(e) => return e.status(),
    };
    if jt_verimor::event::is_test(&raw) {
        return StatusCode::OK;
    }
    let Ok(Path((workspace_id, token))) = path else {
        return StatusCode::NOT_FOUND;
    };
    let Ok(ws) = workspace_id.parse::<WorkspaceId>() else {
        return StatusCode::NOT_FOUND;
    };
    let deps = state.deps.as_ref();
    let lines = match webhook::verimor_hook_open(deps, ws, &token).await {
        Ok(lines) if lines.is_empty() => return StatusCode::NOT_FOUND,
        Ok(lines) => lines,
        Err(e) => {
            tracing::error!(
                tags.module = "calls",
                provider = "verimor",
                code = e.code.as_str(),
                "cannot check a delivery; the call's record will tell of it"
            );
            return StatusCode::SERVICE_UNAVAILABLE;
        }
    };
    let Some(told) = jt_verimor::event::parse(&raw) else {
        // One the inbox does not take (a call between extensions, ...): acknowledged.
        DROPPED_VERIMOR.fetch_add(1, Ordering::Relaxed);
        return StatusCode::OK;
    };
    match webhook::receive_verimor(deps, ws, &lines, told.line.as_deref(), told.draft, &raw).await {
        Ok(Delivery::Stored(_) | Delivery::Duplicate) => StatusCode::OK,
        Ok(_) => {
            DROPPED_VERIMOR.fetch_add(1, Ordering::Relaxed);
            StatusCode::OK
        }
        Err(e) => {
            tracing::error!(
                tags.module = "calls",
                provider = "verimor",
                code = e.code.as_str(),
                "cannot store a delivery; the call's record will tell of it"
            );
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

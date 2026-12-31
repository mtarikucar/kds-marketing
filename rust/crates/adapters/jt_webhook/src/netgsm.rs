//! `POST /hooks/netgsm/{workspace_id}/{token}/{purpose}`: NetGSM's callbacks; see the crate docs
//! for the answers.

use std::sync::atomic::Ordering;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use jt_app::usecases::webhook;
use jt_connector::NetgsmPurpose;
use jt_tenancy::WorkspaceId;

use crate::{NETGSM_BODY_LIMIT, UNPARSEABLE_NETGSM, WebhookState, raw};

/// A callback (see the crate docs). The URL is checked, in constant time for the token, before
/// the body is read; every refusal of the URL is the same bare `404`, a segment that does not
/// even decode (bad percent-encoding, not UTF-8) included. Every purpose answers a bare status
/// but `ivr`, a Netsantral menu function's question, which is answered in the body
/// (`jt_netgsm::webhook::ivr_answer`).
pub(crate) async fn receive(
    State(state): State<WebhookState>,
    path: Result<Path<(String, String, String)>, PathRejection>,
    body: Body,
) -> Response {
    match handle(state, path, body).await {
        Handled::Status(status) => status.into_response(),
        Handled::Answer(answer) => Json(answer).into_response(),
    }
}

enum Handled {
    Status(StatusCode),
    Answer(serde_json::Value),
}

impl From<StatusCode> for Handled {
    fn from(status: StatusCode) -> Self {
        Handled::Status(status)
    }
}

async fn handle(
    state: WebhookState,
    path: Result<Path<(String, String, String)>, PathRejection>,
    body: Body,
) -> Handled {
    let Ok(Path((workspace_id, token, purpose))) = path else {
        return StatusCode::NOT_FOUND.into();
    };
    let deps = state.deps.as_ref();
    let (Some(purpose), Ok(ws)) = (
        NetgsmPurpose::parse(&purpose),
        workspace_id.parse::<WorkspaceId>(),
    ) else {
        return StatusCode::NOT_FOUND.into();
    };
    match webhook::netgsm_hook_open(deps, ws, purpose, &token).await {
        Ok(true) => {}
        Ok(false) => return StatusCode::NOT_FOUND.into(),
        Err(e) => {
            tracing::error!(
                tags.module = module_of(purpose),
                provider = "netgsm",
                purpose = purpose.key(),
                code = e.code.as_str(),
                "cannot check a callback; the provider will redeliver"
            );
            return StatusCode::SERVICE_UNAVAILABLE.into();
        }
    }
    let raw = match raw::read(body, NETGSM_BODY_LIMIT).await {
        Ok(raw) => raw,
        Err(e) => return e.status().into(),
    };
    if purpose == NetgsmPurpose::Ivr {
        return ivr(deps, ws, &raw).await;
    }
    let drafts = match jt_netgsm::webhook::parse(purpose, &raw) {
        Ok(drafts) => drafts,
        Err(_) => {
            UNPARSEABLE_NETGSM.fetch_add(1, Ordering::Relaxed);
            deps.ops_signals
                .webhook(jt_app::ports::ops::WebhookOutcome::Unresolved);
            tracing::warn!(
                provider = "netgsm",
                purpose = purpose.key(),
                "callback body the parser cannot read: accepted, nothing stored"
            );
            return StatusCode::ACCEPTED.into();
        }
    };
    if drafts.is_empty() {
        deps.ops_signals
            .webhook(jt_app::ports::ops::WebhookOutcome::Unresolved);
        tracing::warn!(
            provider = "netgsm",
            reason = "no_routable_events",
            "authenticated callback accepted, nothing stored"
        );
        return StatusCode::ACCEPTED.into();
    }
    match webhook::receive_netgsm(deps, ws, purpose, drafts, &raw).await {
        Ok(_) => StatusCode::ACCEPTED.into(),
        Err(e) => {
            tracing::error!(
                tags.module = module_of(purpose),
                provider = "netgsm",
                purpose = purpose.key(),
                code = e.code.as_str(),
                "cannot store callback events; the provider will redeliver"
            );
            StatusCode::SERVICE_UNAVAILABLE.into()
        }
    }
}

/// The module whose work a callback is, for the error reports.
fn module_of(purpose: NetgsmPurpose) -> &'static str {
    match purpose {
        NetgsmPurpose::Mo => jt_app::usecases::modules::INBOX,
        NetgsmPurpose::Iys => "outreach",
        NetgsmPurpose::Events
        | NetgsmPurpose::VoiceReport
        | NetgsmPurpose::AutocallReport
        | NetgsmPurpose::Ivr => "calls",
    }
}

/// A menu function's question, answered by the workspace's inbound rules. A body that cannot be
/// read, or a failure, answers a status: the PBX then takes the function's own error route.
async fn ivr(deps: &jt_app::usecases::Deps, ws: WorkspaceId, raw: &[u8]) -> Handled {
    let Ok(ask) = jt_netgsm::webhook::ivr_ask(raw) else {
        UNPARSEABLE_NETGSM.fetch_add(1, Ordering::Relaxed);
        return StatusCode::BAD_REQUEST.into();
    };
    match webhook::netgsm_ivr(deps, ws, ask).await {
        Ok(out) => Handled::Answer(jt_netgsm::webhook::ivr_answer(&out)),
        Err(e) => {
            tracing::error!(
                tags.module = "calls",
                provider = "netgsm",
                purpose = "ivr",
                code = e.code.as_str(),
                "cannot answer a menu's question"
            );
            StatusCode::SERVICE_UNAVAILABLE.into()
        }
    }
}

//! A topic over plain HTTP, for a program that speaks no MCP (docs/adr/0005): with an API key as
//! its bearer it writes to a topic and listens to one under its own name, no module between
//! (`jt_app::usecases::outside`). Each request is one of the agents' tools, through the same
//! gate, permission and ledger:
//!
//! - `POST /mcp/topics/{topic}`: writes a record (`jeeta_flow_emit`'s fields without `kind`).
//! - `PUT /mcp/topics/{topic}`: listens from now on; `DELETE` stops.
//! - `GET /mcp/topics/{topic}?limit=`: what waits for it there, the oldest first.
//! - `POST /mcp/topics/{topic}/taken`: marks records (`record_ids`, `outcome`, `note`).
//!
//! `200` with the tool's answer, or the structured error with its HTTP status.

use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use jt_app::error::AppError;
use jt_app::usecases::agents::{self, ClientInfo};
use jt_app::usecases::api_keys::{AgentPrincipal, ctx_for_agent};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::McpState;
use crate::errors::{error_json, status_of};
use crate::handler::ledger_call;
use crate::tools::panel::with_way_on;

/// A topic's own address.
pub const TOPIC_PATH: &str = "/mcp/topics/{topic}";
/// Where the records of a topic are marked.
pub const TAKEN_PATH: &str = "/mcp/topics/{topic}/taken";

/// The topics' routes; the caller puts the bearer check in front.
pub(crate) fn router(state: McpState) -> Router {
    Router::new()
        .route(
            TOPIC_PATH,
            get(waiting).post(write).put(listen).delete(stop),
        )
        .route(TAKEN_PATH, post(taken))
        .with_state(state)
}

#[derive(Debug, Deserialize)]
struct Page {
    limit: Option<String>,
}

/// The body as JSON, whatever its content type says; what is none is refused by [`call`], in the
/// same shape as any other refusal.
fn parsed(body: &Bytes) -> Value {
    serde_json::from_slice(body).unwrap_or_default()
}

async fn write(
    State(state): State<McpState>,
    Extension(who): Extension<AgentPrincipal>,
    Path(topic): Path<String>,
    body: Bytes,
) -> Response {
    run(
        &state,
        &who,
        "jeeta_flow_emit",
        parsed(&body),
        json!({"kind": topic}),
    )
    .await
}

async fn waiting(
    State(state): State<McpState>,
    Extension(who): Extension<AgentPrincipal>,
    Path(topic): Path<String>,
    Query(page): Query<Page>,
) -> Response {
    let mut own = json!({"view": "inbox", "topic": topic});
    if let Some(limit) = page.limit {
        // Not a number: the tool refuses it by name.
        own["limit"] = limit.parse::<u32>().map_or(json!(limit), |n| json!(n));
    }
    run(&state, &who, "jeeta_flow_records", json!({}), own).await
}

async fn listen(
    State(state): State<McpState>,
    Extension(who): Extension<AgentPrincipal>,
    Path(topic): Path<String>,
) -> Response {
    port(&state, &who, &topic, true).await
}

async fn stop(
    State(state): State<McpState>,
    Extension(who): Extension<AgentPrincipal>,
    Path(topic): Path<String>,
) -> Response {
    port(&state, &who, &topic, false).await
}

async fn port(state: &McpState, who: &AgentPrincipal, topic: &str, on: bool) -> Response {
    let own = json!({"topic": topic, "side": "input", "connected": on});
    let done = call(state, who, "jeeta_flow_port_set", json!({}), own).await;
    // The map is a person's to look at; the program asked for its line only.
    answer(done.map(|_| json!({"topic": topic, "listening": on})))
}

async fn taken(
    State(state): State<McpState>,
    Extension(who): Extension<AgentPrincipal>,
    Path(topic): Path<String>,
    body: Bytes,
) -> Response {
    run(
        &state,
        &who,
        "jeeta_flow_ack",
        parsed(&body),
        json!({"topic": topic}),
    )
    .await
}

async fn run(
    state: &McpState,
    who: &AgentPrincipal,
    tool: &'static str,
    body: Value,
    own: Value,
) -> Response {
    answer(call(state, who, tool, body, own).await)
}

fn answer(outcome: Result<Value, AppError>) -> Response {
    match outcome {
        Ok(out) => (StatusCode::OK, Json(out)).into_response(),
        Err(err) => (status_of(err.code), Json(error_json(err))).into_response(),
    }
}

/// `tool` with `body`'s fields and the address's `own`, as the program behind the key.
async fn call(
    state: &McpState,
    who: &AgentPrincipal,
    tool: &'static str,
    body: Value,
    own: Value,
) -> Result<Value, AppError> {
    let started = Instant::now();
    let now = state.deps.clock.now();
    let client = ClientInfo {
        name: "HTTP".into(),
        version: "1".into(),
        protocol_version: "http".into(),
    };
    let connection = agents::register_initialize(&state.deps, who, client, now).await?;
    let ctx = ctx_for_agent(who, connection, now);
    let registered = state
        .tool(tool)
        .ok_or_else(|| AppError::not_found("no such tool"))?;
    let outcome = match (body, own) {
        (Value::Object(mut fields), Value::Object(own)) if !fields.contains_key("module_id") => {
            fields.extend(own);
            state
                .run(registered, &ctx, Value::Object(fields))
                .await
                .map_err(|e| with_way_on(registered.spec.use_case, e))
        }
        _ => Err(AppError::validation(
            "the body is a JSON object, with no module_id: a key writes under its own name",
            json!({"field": "body"}),
        )),
    };
    let risk = Some(registered.spec.risk);
    ledger_call(state, &ctx, tool, risk, started, &outcome).await;
    outcome
}

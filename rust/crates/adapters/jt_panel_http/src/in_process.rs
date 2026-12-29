//! The panel's own routes, run for a connected agent without a browser
//! (`usecases::panel_steps`, docs/adr/0003).
//!
//! A step goes through [`crate::router`] like a request of the panel: the route's gate, its
//! extractors and its handler. Only the caller differs: it stands in the request's extensions as
//! an [`Acting`], which nothing that arrives over the network can set, and the session extractors
//! take it instead of a cookie.

use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use jt_app::catalog::UseCase;
use jt_app::error::{AppError, ErrorCode};
use jt_app::usecases::panel_steps::{Answer, Caller, PanelSteps};
use serde_json::{Map, Value, json};
use tower::ServiceExt as _;

use crate::csrf::{REQUESTED_WITH_HEADER, REQUESTED_WITH_VALUE};
use crate::state::AppState;

/// The largest file a step hands over: it travels as text inside a tool's answer.
pub const FILE_MAX: usize = 20 * 1024 * 1024;

/// Who a request runs for, when no browser sent it.
#[derive(Clone)]
pub(crate) struct Acting(pub Caller);

/// [`PanelSteps`] over the panel's router.
#[derive(Clone)]
pub struct InProcess(Router);

impl InProcess {
    /// The panel's routes over `state`, without its files.
    pub fn new(state: AppState) -> InProcess {
        InProcess(crate::router(AppState {
            panel_dir: None,
            ..state
        }))
    }
}

#[async_trait]
impl PanelSteps for InProcess {
    async fn run(
        &self,
        use_case: &'static UseCase,
        caller: Caller,
        mut input: Map<String, Value>,
    ) -> Result<Answer, AppError> {
        let (method, path) = use_case
            .panel_route
            .ok_or_else(|| AppError::internal("a panel step without a route"))?;
        let mut uri = filled(path, &mut input)?;
        let body = if method == "GET" {
            let query = query_of(&input)?;
            if !query.is_empty() {
                uri = format!("{uri}?{query}");
            }
            Body::empty()
        } else {
            Body::from(Value::Object(input).to_string())
        };
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(REQUESTED_WITH_HEADER, REQUESTED_WITH_VALUE)
            .body(body)
            .map_err(|e| AppError::validation(format!("bad input: {e}"), json!({})))?;
        request.extensions_mut().insert(Acting(caller));
        let response = match self.0.clone().oneshot(request).await {
            Ok(response) => response,
            Err(never) => match never {},
        };
        answer(response).await
    }
}

/// `path` with each `{name}` taken out of `input`, percent-encoded.
fn filled(path: &str, input: &mut Map<String, Value>) -> Result<String, AppError> {
    let mut out = String::new();
    for segment in path.split('/').skip(1) {
        out.push('/');
        match segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            Some(name) => {
                let value = input.remove(name).and_then(|v| scalar(&v));
                match value.filter(|v| !v.is_empty()) {
                    Some(value) => out.push_str(&encoded(&value)),
                    None => return Err(missing(name)),
                }
            }
            None => out.push_str(segment),
        }
    }
    Ok(out)
}

/// `input` as a query string; an absent or null value is left out.
fn query_of(input: &Map<String, Value>) -> Result<String, AppError> {
    let mut pairs = Vec::new();
    for (name, value) in input.iter().filter(|(_, v)| !v.is_null()) {
        let value = scalar(value).ok_or_else(|| {
            AppError::validation(
                format!("{name} takes a text, a number, true or false"),
                json!({ "field": name }),
            )
        })?;
        pairs.push(format!("{}={}", encoded(name), encoded(&value)));
    }
    Ok(pairs.join("&"))
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn missing(name: &str) -> AppError {
    AppError::validation(format!("{name} is required"), json!({ "field": name }))
}

/// Percent-encodes every byte that is not unreserved (RFC 3986 §2.3), `/` and `.` included where
/// they could change the path.
fn encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let dots = text.bytes().all(|b| b == b'.');
    text.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'~') || (b == b'.' && !dots) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

/// What a route's response says: its JSON, its file, or its structured error.
async fn answer(response: axum::response::Response) -> Result<Answer, AppError> {
    let status = response.status();
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or(v).trim().to_owned());
    let bytes = to_bytes(response.into_body(), FILE_MAX)
        .await
        .map_err(|_| {
            AppError::validation(
                "the file is too large to hand over here",
                json!({ "reason": "too_large", "max_bytes": FILE_MAX }),
            )
        })?;
    if !status.is_success() {
        return Err(error_of(status, &bytes));
    }
    if status == StatusCode::NO_CONTENT || bytes.is_empty() {
        return Ok(Answer::Json(json!({ "ok": true })));
    }
    match mime {
        Some(mime) if mime != "application/json" => Ok(Answer::File {
            mime,
            bytes: bytes.to_vec(),
        }),
        _ => serde_json::from_slice(&bytes)
            .map(Answer::Json)
            .map_err(|_| AppError::internal("a panel route answered no JSON")),
    }
}

/// The structured error of a refused route.
fn error_of(status: StatusCode, bytes: &[u8]) -> AppError {
    let body: Value = serde_json::from_slice(bytes).unwrap_or_default();
    match body["code"].as_str().and_then(ErrorCode::parse) {
        Some(code) => AppError {
            code,
            message: body["message"].as_str().unwrap_or_default().to_owned(),
            details: body["details"].clone(),
        },
        None => AppError::internal(format!("a panel route answered {status}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn a_path_takes_its_names_and_a_value_cannot_leave_its_place() {
        let mut input = map(json!({"key": "../a b/c?d", "year": 2027, "name": "x"}));
        let path = filled("/api/studio/calendar/{key}/{year}", &mut input).unwrap();
        assert_eq!(path, "/api/studio/calendar/..%2Fa%20b%2Fc%3Fd/2027");
        assert_eq!(input, map(json!({"name": "x"})), "the rest is the body");
        let mut dots = map(json!({"key": "..", "year": 1}));
        let path = filled("/api/studio/calendar/{key}/{year}", &mut dots).unwrap();
        assert_eq!(path, "/api/studio/calendar/%2E%2E/1");
        for input in [json!({}), json!({"key": ""}), json!({"key": {"a": 1}})] {
            let e = filled("/api/x/{key}", &mut map(input)).unwrap_err();
            assert_eq!(e.details, json!({"field": "key"}));
        }
    }

    #[test]
    fn a_query_carries_plain_values_only() {
        let q = query_of(&map(json!({"code": "a&b=c", "limit": 5, "before": null}))).unwrap();
        assert_eq!(q, "code=a%26b%3Dc&limit=5");
        assert!(query_of(&map(json!({"limit": [1]}))).is_err());
    }
}

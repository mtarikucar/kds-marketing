//! Structured application errors: `{ "code": "<UPPER_SNAKE>", "message": "...", "details": {} }`.

use std::fmt;

use jt_tenancy::WorkspaceStatus;
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

/// The machine-readable kind of an `AppError`. Serialised as its `as_str()` name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// A hard connector spend ceiling would be exceeded.
    BudgetCap,
    /// No valid session, key or token was presented.
    Unauthenticated,
    /// The caller is known but may not do this.
    Forbidden,
    /// The target does not exist, or is not visible to the caller.
    NotFound,
    /// The request clashes with the current state, e.g. a duplicate.
    Conflict,
    /// The input is malformed or breaks a rule.
    Validation,
    /// The use case is gated and the workspace has no approved strategy.
    StrategyRequired,
    /// The use case's module needs a connected capability the workspace does not have.
    CapabilityRequired,
    /// The use case's module was removed from the workspace.
    ModuleNotInstalled,
    /// The use case is gated and the workspace is not active.
    WorkspaceInactive,
    /// An outbound request targeted a host outside the allowlist.
    HostNotAllowed,
    /// A provider was busy (rate limited) or could not be reached; trying again later may
    /// succeed.
    UpstreamUnavailable,
    /// Something failed on our side.
    Internal,
}

impl ErrorCode {
    /// Every code.
    pub const ALL: [ErrorCode; 13] = [
        ErrorCode::BudgetCap,
        ErrorCode::Unauthenticated,
        ErrorCode::Forbidden,
        ErrorCode::NotFound,
        ErrorCode::Conflict,
        ErrorCode::Validation,
        ErrorCode::StrategyRequired,
        ErrorCode::CapabilityRequired,
        ErrorCode::ModuleNotInstalled,
        ErrorCode::WorkspaceInactive,
        ErrorCode::HostNotAllowed,
        ErrorCode::UpstreamUnavailable,
        ErrorCode::Internal,
    ];

    /// The code with this wire name, if any.
    pub fn parse(name: &str) -> Option<ErrorCode> {
        ErrorCode::ALL.into_iter().find(|c| c.as_str() == name)
    }

    /// The wire name, e.g. `"STRATEGY_REQUIRED"`.
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorCode::BudgetCap => "BUDGET_CAP",
            ErrorCode::Unauthenticated => "UNAUTHENTICATED",
            ErrorCode::Forbidden => "FORBIDDEN",
            ErrorCode::NotFound => "NOT_FOUND",
            ErrorCode::Conflict => "CONFLICT",
            ErrorCode::Validation => "VALIDATION",
            ErrorCode::StrategyRequired => "STRATEGY_REQUIRED",
            ErrorCode::CapabilityRequired => "CAPABILITY_REQUIRED",
            ErrorCode::ModuleNotInstalled => "MODULE_NOT_INSTALLED",
            ErrorCode::WorkspaceInactive => "WORKSPACE_INACTIVE",
            ErrorCode::HostNotAllowed => "HOST_NOT_ALLOWED",
            ErrorCode::UpstreamUnavailable => "UPSTREAM_UNAVAILABLE",
            ErrorCode::Internal => "INTERNAL",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// An error every use case and adapter speaks; adapters map `code` to their transport.
#[derive(Clone, Debug, Serialize, thiserror::Error)]
#[error("{code}: {message}")]
pub struct AppError {
    pub code: ErrorCode,
    /// Human-readable text.
    pub message: String,
    /// Machine-readable context; an empty object when there is none.
    pub details: Value,
}

impl AppError {
    fn new(code: ErrorCode, message: impl Into<String>, details: Value) -> Self {
        AppError {
            code,
            message: message.into(),
            details,
        }
    }

    /// `UNAUTHENTICATED`.
    pub fn unauthenticated(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unauthenticated, message, json!({}))
    }

    /// `FORBIDDEN`.
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Forbidden, message, json!({}))
    }

    /// `FORBIDDEN`, with `details` saying why.
    pub fn forbidden_with(message: impl Into<String>, details: Value) -> Self {
        Self::new(ErrorCode::Forbidden, message, details)
    }

    /// `NOT_FOUND`.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message, json!({}))
    }

    /// `NOT_FOUND`, with `details` saying why.
    pub fn not_found_with(message: impl Into<String>, details: Value) -> Self {
        Self::new(ErrorCode::NotFound, message, details)
    }

    /// A hard connector ceiling, with the refused cap evidence.
    pub fn budget_cap(details: Value) -> Self {
        Self::new(
            ErrorCode::BudgetCap,
            "connector budget cap exceeded",
            details,
        )
    }

    /// `CONFLICT`.
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Conflict, message, json!({}))
    }

    /// `CONFLICT`, with `details` saying why.
    pub fn conflict_with(message: impl Into<String>, details: Value) -> Self {
        Self::new(ErrorCode::Conflict, message, details)
    }

    /// `VALIDATION`, with `details` naming what was wrong.
    pub fn validation(message: impl Into<String>, details: Value) -> Self {
        Self::new(ErrorCode::Validation, message, details)
    }

    /// `STRATEGY_REQUIRED`: a gated use case was called before a strategy was approved.
    /// `CAPABILITY_REQUIRED`: `module` stays locked until one of each `missing` requirement
    /// (kind or group keys joined by `|`) is connected.
    pub fn capability_required(module: &str, missing: Vec<String>) -> Self {
        Self::new(
            ErrorCode::CapabilityRequired,
            "this module needs a connected capability first",
            json!({"module": module, "missing": missing}),
        )
    }

    /// `MODULE_NOT_INSTALLED`: `module` was removed from the workspace; its use cases stay
    /// closed until it is installed again. Its records are kept.
    pub fn module_not_installed(module: &str) -> Self {
        Self::new(
            ErrorCode::ModuleNotInstalled,
            "this module is not installed in the workspace",
            json!({"module": module}),
        )
    }

    /// `STRATEGY_REQUIRED`: the workspace has no frame yet, which is the knowledge base having no
    /// card text (design 2026-11-19 "Paylaşımlar and Bilgi bankası" §4.10.11; the code is kept).
    pub fn strategy_required() -> Self {
        Self::new(
            ErrorCode::StrategyRequired,
            "the knowledge base is empty: the owner fills it in Knowledge base first",
            json!({}),
        )
    }

    /// `WORKSPACE_INACTIVE`, with the current status in `details.status`.
    pub fn workspace_inactive(status: WorkspaceStatus) -> Self {
        Self::new(
            ErrorCode::WorkspaceInactive,
            "the workspace is not active",
            json!({ "status": status.key() }),
        )
    }

    /// `HOST_NOT_ALLOWED`, with the refused host in `details.host`.
    pub fn host_not_allowed(host: impl Into<String>) -> Self {
        let host = host.into();
        Self::new(
            ErrorCode::HostNotAllowed,
            format!("outbound host {host} is not allowed"),
            json!({ "host": host }),
        )
    }

    /// `UPSTREAM_UNAVAILABLE`: `provider` (its key, e.g. `"meta"`) was busy or could not be
    /// reached, so the same call may succeed later. `details`: `provider`, `retryable: true`,
    /// `retry_after_s` (whole seconds) when the provider said how long to wait, and `reason`,
    /// which the caller has already redacted (a `ConnectorError`'s reason always is).
    pub fn upstream_unavailable(provider: &str, reason: &str, retry_after_s: Option<i64>) -> Self {
        let mut details = json!({ "provider": provider, "retryable": true, "reason": reason });
        if let Some(wait) = retry_after_s {
            details["retry_after_s"] = json!(wait);
        }
        Self::new(
            ErrorCode::UpstreamUnavailable,
            "the provider is unavailable; try again later",
            details,
        )
    }

    /// `UPSTREAM_UNAVAILABLE` from Jeeta itself: the module's share of the database is taken, and
    /// stayed so for the time a work waits for it.
    pub fn busy(module: &str) -> Self {
        Self::new(
            ErrorCode::UpstreamUnavailable,
            "this module has too much to do right now; try again in a moment",
            json!({
                "provider": "jeeta",
                "module": module,
                "retryable": true,
                "reason": "module_busy",
                "retry_after_s": 5,
            }),
        )
    }

    /// `INTERNAL`.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message, json!({}))
    }
}

impl AppError {
    /// What a caller has to put right, all at once: `Ok` when there is nothing, the first problem
    /// itself when there is one, and otherwise the first with every problem listed in
    /// `details.problems` (`{code, message, details}`), so that nobody learns them one refusal at
    /// a time.
    pub fn all_of(problems: Vec<AppError>) -> Result<(), AppError> {
        let Some(first) = problems.first() else {
            return Ok(());
        };
        let mut said = first.clone();
        if problems.len() > 1 {
            said.message = format!(
                "{} ({} more to put right: details.problems lists all of them)",
                first.message,
                problems.len() - 1
            );
            if !said.details.is_object() {
                said.details = json!({});
            }
            said.details["problems"] = json!(problems);
        }
        Err(said)
    }

    /// What was refused and why, by the names of fields and reasons alone: `field: reason`. Never a
    /// value somebody sent. At most [`MOST_NAMES`].
    pub fn names(&self) -> Vec<String> {
        fn name(v: &Value) -> Option<&str> {
            let fits = |s: &&str| {
                s.len() <= 80
                    && s.contains(|c: char| c.is_ascii_alphabetic())
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_-.[]".contains(c))
            };
            v.as_str().filter(fits)
        }
        fn of(message: &str, details: &Value, all: &mut Vec<String>) {
            let read = |kind: &str| {
                let after = message.strip_prefix(INVALID_INPUT)?.strip_prefix(kind)?;
                // The caller's own word when it is unknown, so only what looks like a field's name.
                let field = after.split('`').nth(1)?;
                let named = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
                let fits = field.len() <= 40 && field.chars().all(named);
                name(&json!(field)).filter(|_| fits).map(str::to_owned)
            };
            let said = match (name(&details["field"]), name(&details["reason"])) {
                (Some(field), Some(reason)) => Some(format!("{field}: {reason}")),
                (one, other) => one.or(other).map(str::to_owned),
            };
            let said = said
                .or_else(|| Some(format!("{}: unknown_field", read("unknown field")?)))
                .or_else(|| Some(format!("{}: missing_field", read("missing field")?)));
            if let Some(said) = said.filter(|s| !all.contains(s)) {
                all.push(said);
            }
            let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
            for version in list(&details["versions"]) {
                for finding in list(&version["findings"]) {
                    if let Some(code) = name(&finding["code"]).map(str::to_owned)
                        && !all.contains(&code)
                    {
                        all.push(code);
                    }
                }
            }
            for problem in list(&details["problems"]) {
                let message = problem["message"].as_str().unwrap_or_default();
                of(message, &problem["details"], all);
            }
        }
        let mut all = vec![];
        of(&self.message, &self.details, &mut all);
        all.truncate(MOST_NAMES);
        all
    }

    /// What [`AppError::all_of`] says, with its first problem alone.
    pub fn first_alone(mut self) -> AppError {
        let listed = self
            .details
            .as_object_mut()
            .and_then(|d| d.remove("problems"));
        if let Some(first) = listed.as_ref().and_then(|p| p[0]["message"].as_str()) {
            self.message = first.to_owned();
        }
        self
    }

    /// `result`'s value, or `None` with the caller's own mistake (`VALIDATION`, `CONFLICT`) put
    /// aside in `problems` for [`AppError::all_of`]; any other error ends the work.
    pub fn aside<T>(
        problems: &mut Vec<AppError>,
        result: Result<T, AppError>,
    ) -> Result<Option<T>, AppError> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(e) if matches!(e.code, ErrorCode::Validation | ErrorCode::Conflict) => {
                problems.push(e);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

/// How many names [`AppError::names`] gives.
pub const MOST_NAMES: usize = 12;

/// How the message of input that cannot be read begins.
pub const INVALID_INPUT: &str = "invalid input: ";

impl From<serde_json::Error> for AppError {
    /// Malformed or mistyped JSON input is a `VALIDATION` error.
    fn from(err: serde_json::Error) -> Self {
        AppError::validation(format!("{INVALID_INPUT}{err}"), json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_serialise_as_upper_snake_names() {
        let all = [
            (AppError::unauthenticated("m"), "UNAUTHENTICATED"),
            (AppError::forbidden("m"), "FORBIDDEN"),
            (AppError::not_found("m"), "NOT_FOUND"),
            (AppError::conflict("m"), "CONFLICT"),
            (
                AppError::validation("m", json!({"field": "email"})),
                "VALIDATION",
            ),
            (AppError::strategy_required(), "STRATEGY_REQUIRED"),
            (
                AppError::capability_required("inbox", vec!["messaging".into()]),
                "CAPABILITY_REQUIRED",
            ),
            (
                AppError::workspace_inactive(WorkspaceStatus::Suspended),
                "WORKSPACE_INACTIVE",
            ),
            (AppError::host_not_allowed("evil.test"), "HOST_NOT_ALLOWED"),
            (
                AppError::upstream_unavailable("meta", "rate limited", None),
                "UPSTREAM_UNAVAILABLE",
            ),
            (AppError::internal("m"), "INTERNAL"),
        ];
        for (err, name) in all {
            assert_eq!(err.code.as_str(), name);
            let v = serde_json::to_value(&err).unwrap();
            assert_eq!(v["code"], name);
            assert!(v["message"].is_string());
            assert!(v["details"].is_object(), "{name}");
            assert_eq!(v.as_object().unwrap().len(), 3);
        }
    }

    #[test]
    fn details_carry_context() {
        assert_eq!(
            AppError::validation("bad", json!({"field": "email"})).details,
            json!({"field": "email"})
        );
        assert_eq!(
            AppError::workspace_inactive(WorkspaceStatus::PendingPayment).details,
            json!({"status": "pending_payment"})
        );
        assert_eq!(
            AppError::host_not_allowed("evil.test").details,
            json!({"host": "evil.test"})
        );
        assert_eq!(AppError::not_found("x").details, json!({}));
        assert_eq!(
            AppError::upstream_unavailable("meta", "rate limited", Some(30)).details,
            json!({ "provider": "meta", "retryable": true, "retry_after_s": 30, "reason": "rate limited" })
        );
        assert_eq!(
            AppError::upstream_unavailable("x", "temporary failure: reset", None).details,
            json!({ "provider": "x", "retryable": true, "reason": "temporary failure: reset" })
        );
    }

    #[test]
    fn names_say_the_field_and_the_reason_and_never_a_value() {
        #[derive(Debug, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct In {
            #[serde(rename = "limit")]
            _limit: u8,
        }
        let read = |v: Value| AppError::from(serde_json::from_value::<In>(v).unwrap_err());
        assert_eq!(read(json!({"max": 1})).names(), ["max: unknown_field"]);
        assert_eq!(read(json!({})).names(), ["limit: missing_field"]);
        assert!(read(json!({"limit": "Jane Doe"})).names().is_empty());
        for person in ["Jane Doe", "JaneDoe", "5550001"] {
            assert!(read(json!({ person: 1 })).names().is_empty());
        }

        let text = AppError::validation("m", json!({"field": "text", "reason": "too_long"}));
        let held = AppError {
            details: json!({"versions": [{"findings": [{"code": "not_shared"}]}]}),
            ..AppError::conflict("m")
        };
        let all = AppError::all_of(vec![text.clone(), held, text]).unwrap_err();
        assert_eq!(all.names(), ["text: too_long", "not_shared"]);
    }

    #[test]
    fn display_is_code_then_message() {
        assert_eq!(
            AppError::not_found("no such role").to_string(),
            "NOT_FOUND: no such role"
        );
    }

    #[test]
    fn json_errors_become_validation() {
        let err: AppError = serde_json::from_str::<u32>("\"x\"").unwrap_err().into();
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(err.message.starts_with("invalid input: "));
    }
}

//! A module's runner (the module graph, `usecases::flow`): Jeeta itself calls a tool of the
//! workspace's own over MCP with each record waiting for a module, and puts the tool's answer
//! down as that module's output.
//!
//! The tool is a `tool_mcp` capability (an https MCP endpoint and a bearer token, connected and
//! probed like the shop: `connector.set_credentials` with `mcp_bearer`). Its runner is kept in
//! `connector_public.runner` ([`Runner`], a reserved key: only [`runner_set`] writes it): the
//! module whose inbox feeds it, the tool to call, the arguments (a string that is exactly
//! `{{field}}` is replaced by that field of the record, the value kept as JSON; `{{field}}`
//! inside a longer string by its text), and the kind its answer is put down as (one the module
//! produces; none: the runner only consumes).
//!
//! The tool may also stand on topics by itself, with no module (`module_id` `src-<capability
//! id>`, `usecases::outside`): what waits at its inputs is sent, and its answer goes to a topic
//! it writes to.
//!
//! The job ([`run_workspace`], `flow_run`) takes, per enabled runner of a verified capability, at
//! most [`MAX_PER_RUN`] waiting records, oldest last, and for each calls the tool once, with no
//! transaction open:
//! - an answer: put down as the module's record of the runner's kind (title its first line,
//!   summary its text, data its structured content; made from the record), the record marked
//!   `used`;
//! - an answer the tool reports as an error, or a refusal: the record marked `skipped`, the
//!   reason in the note;
//! - no answer known (a timeout, a broken connection): marked `skipped` too and never sent again,
//!   since the tool may have acted on it;
//! - the tool unreachable or its token refused before the call: nothing is marked; the runner
//!   stops for this run and the record is tried on the next.
//!
//! Setting a runner is a person's decision (it decides what leaves the workspace): an agent's
//! call is `FORBIDDEN` (`person_only`).

use std::time::Duration as StdDuration;

use crate::ports::CapabilityFilter;
use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use url::Url;

use super::flow::{self, RecordOut};
use super::outside::{self, Who};
use super::{Deps, ledger_entry, modules};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::flow::ReceiptOutcome;
use crate::ports::shop::{ShopCall, ShopError};

/// The capability kind a runner calls.
pub const TOOL_KIND: &str = "tool_mcp";
/// Where a runner is kept in its capability's public fields.
pub const RUNNER_KEY: &str = "runner";
/// At most this many records per runner and run.
pub const MAX_PER_RUN: u32 = 10;
/// How long one call may take.
pub const CALL_BOUND: StdDuration = StdDuration::from_secs(60);
/// The arguments a runner sends when none are given.
pub fn default_arguments() -> Value {
    json!({"title": "{{title}}", "summary": "{{summary}}", "kind": "{{kind}}", "data": "{{data}}"})
}

/// A runner as stored in `connector_public.runner`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runner {
    /// The module whose waiting records the tool is called with.
    pub module_id: String,
    pub enabled: bool,
    /// The tool's name on the endpoint.
    pub tool: String,
    /// The arguments, with `{{field}}` placeholders (see the module docs).
    pub arguments: Value,
    /// The kind the answer is put down as; `None`: nothing is put down.
    #[serde(default)]
    pub produces: Option<String>,
}

/// `flow.runner_set`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerInput {
    pub capability_id: CapabilityId,
    pub module_id: String,
    pub enabled: bool,
    pub tool: String,
    #[serde(default)]
    pub arguments: Option<Value>,
    #[serde(default)]
    pub produces: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunnerOut {
    pub capability_id: CapabilityId,
    pub name: String,
    pub runner: Runner,
}

/// The runner of `c`, when it is a `tool_mcp` capability with a readable one.
pub(crate) fn runner_of(c: &Capability) -> Option<Runner> {
    if c.kind_key != TOOL_KIND {
        return None;
    }
    let mut runner: Runner =
        serde_json::from_value(c.connector_public.get(RUNNER_KEY)?.clone()).ok()?;
    runner.module_id = modules::today(runner.module_id);
    Some(runner)
}

fn invalid(field: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field": field}))
}

pub(crate) fn tool_name_ok(tool: &str) -> bool {
    (1..=128).contains(&tool.len())
        && tool
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
}

/// `flow.runner_set`: sets (or turns off, `enabled: false`) the runner of `tool_mcp` capability
/// `capability_id` (see the module docs). Checked whole: the tool's name (1 to 128 of letters,
/// digits, `_ - . /`), the arguments (an object of at most 8 KiB), an installed module that
/// consumes something, a kind it produces. Another kind or a retired capability is `CONFLICT`.
/// Needs `capabilities.manage`, and a person.
pub async fn runner_set(deps: &Deps, ctx: &Ctx, input: RunnerInput) -> Result<RunnerOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    if !matches!(ctx.actor, jt_ledger::Actor::Human { .. }) {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "only a person sets what a tool is sent".into(),
            details: json!({ "reason": "person_only" }),
        });
    }
    let tool = input.tool.trim().to_owned();
    if !tool_name_ok(&tool) {
        return Err(invalid(
            "tool",
            "the tool's name is 1 to 128 letters, digits, _ - . or /",
        ));
    }
    let arguments = input.arguments.unwrap_or_else(default_arguments);
    if !arguments.is_object() || arguments.to_string().len() > 8192 {
        return Err(invalid(
            "arguments",
            "the arguments are a JSON object of at most 8 KiB",
        ));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut capability = super::capabilities::locked(repos.as_mut(), input.capability_id).await?;
    super::capabilities::not_retired(&capability)?;
    if capability.kind_key != TOOL_KIND {
        return Err(AppError::conflict(
            "only a tool_mcp capability has a runner",
        ));
    }
    let previous = runner_of(&capability).map(|r| r.module_id);
    let registry = modules::resolve(repos.workspace().module_registry().await?)?;
    if outside::who(&input.module_id).is_some_and(|w| w != Who::Source(capability.id)) {
        return Err(invalid(
            "module_id",
            "a tool runs for a module or for itself, not for another agent or source",
        ));
    }
    let module = flow::installed(&registry, &input.module_id)?;
    if module.blueprint.consumes.is_empty() {
        return Err(invalid(
            "module_id",
            "the module takes no records: choose the kinds it takes first",
        ));
    }
    if let Some(kind) = &input.produces
        && !module.blueprint.produces.contains(kind)
    {
        return Err(AppError::validation(
            "the module does not produce this kind",
            json!({"field": "produces", "kind": kind, "kinds": module.blueprint.produces}),
        ));
    }
    let runner = Runner {
        module_id: input.module_id,
        enabled: input.enabled,
        tool,
        arguments,
        produces: input.produces,
    };
    let mut public = match &capability.connector_public {
        Value::Object(m) => m.clone(),
        _ => Map::new(),
    };
    public.insert(
        RUNNER_KEY.to_owned(),
        serde_json::to_value(&runner)
            .map_err(|_| AppError::internal("a runner cannot be stored"))?,
    );
    capability.connector_public = Value::Object(public);
    capability.updated_at = ctx.now;
    let name = capability.name.clone();
    repos.capabilities().update(capability).await?;
    // The tool sits in the module it works (`usecases::seats`): its seat follows the runner, so
    // the map, the module and any agent beside it see who does the module's work.
    let holder = format!("{}{}", super::seats::SOURCE_PREFIX, input.capability_id.0);
    let mut r = modules::load(repos.as_mut()).await?;
    let mut moved = false;
    for m in r.modules.iter_mut().filter(|m| {
        m.blueprint.id == runner.module_id || previous.as_deref() == Some(m.blueprint.id.as_str())
    }) {
        let should = runner.enabled && m.blueprint.id == runner.module_id;
        let has = m.config.seat.contains(&holder);
        if should && !has && m.config.seat.len() < flow::MAX_SEAT {
            m.config.seat.push(holder.clone());
        } else if !should && has {
            m.config.seat.retain(|h| *h != holder);
        } else {
            continue;
        }
        m.revision += 1;
        moved = true;
    }
    if moved {
        let action = if runner.enabled {
            "flow.seated"
        } else {
            "flow.unseated"
        };
        modules::save(repos.as_mut(), ctx, &r, action, &runner.module_id).await?;
    }
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "flow.runner_set",
            "capability",
            input.capability_id,
            json!({"module_id": runner.module_id, "tool": runner.tool, "enabled": runner.enabled, "produces": runner.produces}),
        )?)
        .await?;
    repos.commit().await?;
    Ok(RunnerOut {
        capability_id: input.capability_id,
        name,
        runner,
    })
}

/// The runners of the workspace, for the graph: each `tool_mcp` capability's that is not
/// retired.
pub(crate) async fn runners(repos: &mut dyn TenantRepos) -> Result<Vec<RunnerOut>, AppError> {
    Ok(repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired)
        .filter_map(|c| {
            runner_of(&c).map(|runner| RunnerOut {
                capability_id: c.id,
                name: c.name.clone(),
                runner,
            })
        })
        .collect())
}

/// `value` with each `{{field}}` filled from `record` (see the module docs).
pub(crate) fn render(value: &Value, record: &RecordOut) -> Value {
    let field = |name: &str| -> Option<Value> {
        Some(match name {
            "id" => json!(record.id),
            "kind" => json!(record.kind),
            "producer" => json!(record.producer),
            "title" => json!(record.title),
            "summary" => json!(record.summary),
            "link" => json!(record.link),
            "data" => record.data.clone(),
            "inputs" => json!(record.inputs),
            "created_at" => serde_json::to_value(
                record
                    .created_at
                    .format(&time::format_description::well_known::Rfc3339)
                    .ok(),
            )
            .ok()?,
            "record" => serde_json::to_value(record).ok()?,
            _ => return None,
        })
    };
    match value {
        Value::String(s) => {
            if let Some(name) = s.strip_prefix("{{").and_then(|r| r.strip_suffix("}}"))
                && let Some(v) = field(name.trim())
            {
                return v;
            }
            let mut out = s.clone();
            for name in [
                "id",
                "kind",
                "producer",
                "title",
                "summary",
                "link",
                "created_at",
            ] {
                let token = format!("{{{{{name}}}}}");
                if out.contains(&token) {
                    let text = match field(name) {
                        Some(Value::String(t)) => t,
                        Some(Value::Null) | None => String::new(),
                        Some(other) => other.to_string(),
                    };
                    out = out.replace(&token, &text);
                }
            }
            Value::String(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|v| render(v, record)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| (k.clone(), render(v, record)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// What a tool's answer says: its text, its structured content, whether it is an error.
pub(crate) struct Answer {
    pub text: String,
    pub data: Value,
    pub error: bool,
}

pub(crate) fn read_answer(result: &Value) -> Answer {
    let text = result["content"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|i| i["type"] == "text")
                .filter_map(|i| i["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let data = match &result["structuredContent"] {
        Value::Object(o) => Value::Object(o.clone()),
        _ => json!({}),
    };
    Answer {
        text,
        data,
        error: result["isError"] == json!(true),
    }
}

fn system(ws: WorkspaceId, now: OffsetDateTime) -> Ctx {
    flow::system_ctx(ws, now, "scheduler:flow_run")
}

/// One runner's work for this run.
struct Work {
    capability: Capability,
    runner: Runner,
    endpoint: Url,
    sealed: Vec<u8>,
    records: Vec<RecordOut>,
}

/// What a run did, for the job's report.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RunReport {
    /// Records sent to a tool.
    pub sent: u64,
    /// Records the tool answered (marked used).
    pub used: u64,
    /// Records marked skipped (an error, a refusal, no known answer).
    pub skipped: u64,
    /// Runners stopped for this run (the tool unreachable, its token refused).
    pub stopped: u64,
}

/// Runs workspace `ws`'s enabled runners once (see the module docs).
pub async fn run_workspace(deps: &Deps, ws: WorkspaceId) -> Result<RunReport, AppError> {
    // The services' calls are not the runners': one failing leaves the other to its work.
    if let Err(e) = super::services::run_waiting(deps, ws).await {
        tracing::warn!(
            code = e.code.as_str(),
            "the waiting service calls were not run"
        );
    }
    let mut report = RunReport::default();
    let Some(client) = deps.connectors.shop() else {
        return Ok(report);
    };
    let work = {
        let mut repos = deps.uow.tenant(ws).await?;
        let registry = modules::resolve(repos.workspace().module_registry().await?)?;
        let capabilities = repos
            .capabilities()
            .list(CapabilityFilter::default())
            .await?;
        let mut work = Vec::new();
        for c in capabilities {
            if c.status != StoredStatus::Verified {
                continue;
            }
            let Some(runner) = runner_of(&c).filter(|r| r.enabled) else {
                continue;
            };
            let Ok(module) = flow::installed(&registry, &runner.module_id) else {
                continue;
            };
            // Its answer has nowhere to go once the output is taken off: the records wait, and
            // the tool is not called for nothing.
            let writes = &module.blueprint.produces;
            if runner
                .produces
                .as_ref()
                .is_some_and(|k| !writes.contains(k))
            {
                continue;
            }
            let Some(endpoint) = c.connector_public["endpoint"]
                .as_str()
                .and_then(|e| Url::parse(e).ok())
                // The connection checked the scheme when it was saved, and
                // the MCP client refuses plain http again outside tests.
                .filter(|u| u.host_str().is_some())
            else {
                continue;
            };
            let records = flow::waiting_for(repos.as_mut(), &runner.module_id, MAX_PER_RUN).await?;
            if records.is_empty() {
                continue;
            }
            let Some(sealed) = repos.capabilities().read_sealed(c.id).await? else {
                continue;
            };
            work.push(Work {
                capability: c,
                runner,
                endpoint,
                sealed,
                records,
            });
        }
        drop(repos);
        work
    };
    if work.is_empty() {
        return Ok(report);
    }
    super::connector::refresh_tenant_hosts(deps, ws).await?;
    for w in work {
        let credential = super::connector::open_credential(deps, ws, &w.sealed)?;
        // The oldest first: the inbox lists the newest first.
        for record in w.records.iter().rev() {
            let call = ShopCall {
                tool: w.runner.tool.clone(),
                arguments: render(&w.runner.arguments, record),
            };
            report.sent += 1;
            let answered = tokio::time::timeout(
                CALL_BOUND,
                client.call_tool(ws, &w.endpoint, &credential, &call),
            )
            .await;
            let (outcome, note, answer) = match answered {
                Ok(Ok(result)) => {
                    let a = read_answer(&result);
                    if a.error {
                        let note = format!("the tool reported an error: {}", a.text);
                        (ReceiptOutcome::Skipped, note, None)
                    } else {
                        (
                            ReceiptOutcome::Used,
                            format!("answered by {}", w.runner.tool),
                            Some(a),
                        )
                    }
                }
                Ok(Err(ShopError::Auth | ShopError::Unavailable)) => {
                    tracing::warn!(job = "flow_run", workspace_id = %ws, capability_id = %w.capability.id, "the tool could not be reached");
                    report.sent -= 1;
                    report.stopped += 1;
                    break;
                }
                Ok(Err(ShopError::Rejected { code })) => (
                    ReceiptOutcome::Skipped,
                    format!(
                        "the tool refused the call{}",
                        code.map(|c| format!(" ({c})")).unwrap_or_default()
                    ),
                    None,
                ),
                Ok(Err(ShopError::Unknown | ShopError::Malformed)) | Err(_) => (
                    ReceiptOutcome::Skipped,
                    "no answer is known: not sent again".to_owned(),
                    None,
                ),
            };
            let ctx = system(ws, deps.clock.now());
            let mut repos = deps.uow.tenant(ws).await?;
            // The answer goes on only in its kind's format; one that does not fit is not used.
            let mut answer = answer;
            let (outcome, note, answer) = match (&mut answer, &w.runner.produces) {
                (Some(a), Some(kind)) => {
                    let registry = super::modules::load(repos.as_mut()).await?;
                    super::formats::same(super::topics::type_of(&registry, kind), &mut a.data);
                    let wrong = super::formats::of(&registry, kind)
                        .map(|fields| super::formats::check(&fields, &a.data))
                        .unwrap_or_default();
                    if wrong.is_empty() {
                        (outcome, note, answer)
                    } else {
                        (
                            ReceiptOutcome::Skipped,
                            format!(
                                "the answer does not fit the {kind} format: {}",
                                wrong.join(", ")
                            ),
                            None,
                        )
                    }
                }
                _ => (outcome, note, answer),
            };
            if let (Some(a), Some(kind)) = (&answer, &w.runner.produces) {
                let title = a
                    .text
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map_or_else(|| format!("Answer of {}", w.runner.tool), str::to_owned);
                flow::put_record(
                    repos.as_mut(),
                    &ctx,
                    &w.runner.module_id,
                    kind,
                    &format!("runner:{}:{}", w.capability.id, record.id),
                    &title,
                    &a.text,
                    record.link.clone(),
                    a.data.clone(),
                    vec![record.id],
                )
                .await?;
            }
            let marked = flow::mark(
                repos.as_mut(),
                &ctx,
                &w.runner.module_id,
                record.id,
                outcome,
                &note,
            )
            .await?;
            if marked {
                match outcome {
                    ReceiptOutcome::Used => report.used += 1,
                    ReceiptOutcome::Skipped => report.skipped += 1,
                }
                repos
                    .ledger()
                    .append(ledger_entry(
                        &ctx,
                        "flow.runner_ran",
                        "flow_record",
                        record.id,
                        json!({"capability_id": w.capability.id, "module_id": w.runner.module_id, "tool": w.runner.tool, "outcome": outcome.key()}),
                    )?)
                    .await?;
            }
            repos.commit().await?;
        }
        drop(credential);
    }
    Ok(report)
}

//! `content.run_record` (design 2026-11-29 "İçerik üretim stüdyosu" §8.1, §10.2): the agent's
//! record of a piece of work at a node, for the person's "Nasıl üretildi": the tool, the declared
//! model, the cost the agent paid, what went in and came out, a one-line summary. Written once
//! `running` and once more to finish it (the same `run_id`), or once already finished. A done or
//! skipped run completes the document nodes (`edit`, `voice`, `cover`, `image`, D1); a done run
//! of a stale node re-records its basis (§3.4). The cost is the agent's word and never budget
//! spend (D27).
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use jt_studio::StudioRunId;
use jt_studio::edit::{Aspect, JobKind, NodeKey, valid_model_key};
use jt_tenancy::Permission;

use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{production_projects::AREA_LEASE, studio_runs::*},
    usecases::{
        Deps,
        content::{areas, projects},
        hash_token, ledger_entry,
        materials::{files, library},
    },
};

use super::{gates, models, nodes, refused};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunInput {
    pub project_id: Uuid,
    pub claim_token: String,
    pub request_key: String,
    /// The running run this call finishes; absent: a new run.
    #[serde(default)]
    pub run_id: Option<StudioRunId>,
    pub node: NodeKey,
    /// A format's branch (`node: versions`): its aspect.
    #[serde(default)]
    pub aspect: Option<Aspect>,
    #[serde(default)]
    pub step: Option<u8>,
    pub status: RunStatus,
    pub tool: String,
    #[serde(default)]
    pub model_key: Option<String>,
    #[serde(default)]
    pub job_kind: Option<JobKind>,
    #[serde(default)]
    pub cost: Option<RunCost>,
    #[serde(default)]
    pub inputs: RunInputs,
    #[serde(default)]
    pub outputs: RunOutputs,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub params: Option<Value>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub error_code: Option<String>,
}

/// A run as an answer says it (the prompt and settings left out).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOut {
    pub run_id: StudioRunId,
    pub node: NodeKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<Aspect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<u8>,
    pub actor: RunActor,
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_kind: Option<JobKind>,
    pub status: RunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<RunCost>,
    /// Another model than the effective choice (§9.5): said, never refused.
    pub deviation: bool,
    pub inputs: RunInputs,
    pub outputs: RunOutputs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

impl From<&RunRow> for RunOut {
    fn from(r: &RunRow) -> RunOut {
        RunOut {
            run_id: r.id,
            node: r.node,
            aspect: r.aspect,
            step: r.step,
            actor: r.actor,
            tool: r.tool.clone(),
            model_key: r.model_key.clone(),
            job_kind: r.job_kind,
            status: r.status,
            cost: r.cost.clone(),
            deviation: r.deviation,
            inputs: r.inputs.clone(),
            outputs: r.outputs.clone(),
            summary: r.summary.clone(),
            error_code: r.error_code.clone(),
            started_at: r.started_at,
            finished_at: r.finished_at,
        }
    }
}

/// `content.run_record`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecordOut {
    pub run: RunOut,
    /// The node's state after it (`todo`, `running`, `done`, `skipped`).
    pub node_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<gates::Released>,
}

fn invalid(field: &str, reason: &str) -> AppError {
    AppError::validation(
        format!("{field}: {reason}"),
        json!({"field": field, "reason": reason}),
    )
}

/// A text within `max` characters, on one line; `required`: not blank.
fn line(text: &Option<String>, field: &str, max: usize) -> Result<(), AppError> {
    match text {
        Some(t) if t.chars().count() > max || t.chars().any(char::is_control) => {
            Err(invalid(field, "invalid"))
        }
        _ => Ok(()),
    }
}

/// Whether `v` (a run's `params`) can be stored as it is: no NUL in a key or a string (the
/// database refuses one), and every number one the database prints in a few characters (it
/// prints a number's every digit: `1e300` would take 301).
fn storable(v: &Value) -> bool {
    match v {
        Value::String(s) => !s.contains('\0'),
        Value::Number(n) => match n.as_f64() {
            _ if n.is_i64() || n.is_u64() => true,
            Some(x) => x == 0.0 || (x.is_finite() && (1e-9..=1e15).contains(&x.abs())),
            None => false,
        },
        Value::Array(items) => items.iter().all(storable),
        Value::Object(map) => map.iter().all(|(k, v)| !k.contains('\0') && storable(v)),
        Value::Null | Value::Bool(_) => true,
    }
}

/// The input's shape, before anything is read: every rule the stored row keeps, so that a bad
/// input is answered `VALIDATION`, never failed by the store.
fn shaped(i: &RunInput) -> Result<(), AppError> {
    if i.request_key.chars().any(char::is_control)
        || i.request_key.chars().count() > MAX_REQUEST_KEY_CHARS
    {
        return Err(invalid("request_key", "invalid"));
    }
    let revision_ok = |r: Option<u64>| r.is_none_or(|r| i64::try_from(r).is_ok());
    if !revision_ok(i.inputs.edit_revision) || !revision_ok(i.outputs.edit_revision) {
        return Err(invalid("edit_revision", "invalid"));
    }
    if matches!(i.node, NodeKey::Publish | NodeKey::Model) {
        return Err(invalid("node", "node_unknown"));
    }
    if (i.node == NodeKey::Versions) != i.aspect.is_some() {
        return Err(invalid("aspect", "invalid"));
    }
    if i.step.is_some_and(|s| !(1..=14).contains(&s)) {
        return Err(invalid("step", "invalid"));
    }
    if i.run_id.is_some() && i.status == RunStatus::Running {
        return Err(invalid("status", "invalid"));
    }
    let tool = i.tool.trim();
    if tool.is_empty()
        || tool.chars().count() > MAX_TOOL_CHARS
        || tool.chars().any(char::is_control)
    {
        return Err(invalid("tool", "invalid"));
    }
    if i.model_key.as_deref().is_some_and(|k| !valid_model_key(k)) {
        return Err(invalid("model_key", "invalid"));
    }
    if let Some(c) = &i.cost
        && (!currency_ok(&c.currency) || c.amount_minor > MAX_COST_MINOR)
    {
        return Err(invalid("cost", "invalid"));
    }
    if i.inputs.material_ids.len() > MAX_RUN_MATERIALS
        || i.inputs.file_ids.len() > MAX_RUN_FILES
        || i.outputs.material_ids.len() > MAX_RUN_MATERIALS
    {
        return Err(invalid("inputs", "too_many"));
    }
    if i.prompt
        .as_deref()
        .is_some_and(|p| p.chars().count() > MAX_PROMPT_CHARS)
    {
        return Err(invalid("prompt", "too_long"));
    }
    if i.prompt.as_deref().is_some_and(|p| p.contains('\0')) {
        return Err(invalid("prompt", "invalid"));
    }
    if i.params.as_ref().is_some_and(|p| {
        !p.is_object()
            || !storable(p)
            || serde_json::to_vec(p).map_or(true, |b| b.len() > MAX_PARAMS_BYTES)
    }) {
        return Err(invalid("params", "invalid"));
    }
    line(&i.summary, "summary", MAX_SUMMARY_CHARS)?;
    if i.error_code.as_deref().is_some_and(|e| {
        !(1..=MAX_ERROR_CODE_CHARS).contains(&e.len())
            || !e
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    }) {
        return Err(invalid("error_code", "invalid"));
    }
    Ok(())
}

/// The node id a run names (§2.5).
pub(crate) fn node_id(node: NodeKey, aspect: Option<Aspect>) -> String {
    match aspect {
        Some(a) if node == NodeKey::Versions => format!("versions:{}", a.key()),
        _ => node.key().to_owned(),
    }
}

/// The document nodes a done or skipped run completes (D1).
fn completes_by_run(node: NodeKey) -> bool {
    matches!(
        node,
        NodeKey::Edit | NodeKey::Voice | NodeKey::Cover | NodeKey::Image
    )
}

/// `content.run_record`: the claim's agent records a piece of work at a node of its production
/// (§8.1). Refused by the person's state as every agent write is (§10.3); a model must be one
/// the caller's key declared (`CONFLICT model_not_declared`), another than the effective choice
/// is recorded with `deviation`; a finish names a running run of this production and of the
/// caller's key (`CONFLICT run_not_open`), keeps what its start recorded and what it leaves
/// out, and is never held by the person's state (the work it ends began before). Only a done
/// run answers a request. Replayed by `request_key`.
pub async fn run_record(d: &Deps, ctx: &Ctx, i: RunInput) -> Result<RunRecordOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    let agent = areas::agent(ctx)?;
    files::key(&i.request_key)?;
    shaped(&i)?;
    let payload = json!(hash_token(&files::encode(&i)?.to_string()));
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    r.studio_control().lock_control().await?;
    let action = format!("content.run_record:{agent}");
    if let Some(receipt) = r
        .studio()
        .request_replay(&action, &i.request_key, &payload)
        .await?
    {
        let id: StudioRunId = files::decode(receipt["run_id"].clone())?;
        let row = r
            .studio_runs()
            .run(id)
            .await?
            .ok_or_else(|| AppError::not_found("studio run"))?;
        let p = projects::load(r.as_mut(), row.project_id, None, false).await?;
        let loaded = super::load(r.as_mut(), &p).await?;
        let after = loaded.pipeline(&p, ctx.now);
        let released = files::decode(receipt["released"].clone()).unwrap_or(None);
        return Ok(answer(&row, &after, released));
    }
    let mut p = projects::load(r.as_mut(), i.project_id, None, false).await?;
    if p.archived {
        return Err(refused("area_archived", json!({})));
    }
    // A new run needs the area's live claim; a finish closes work its key began, claim or not (a
    // guided release ends the claim while a run may still be open).
    let claimed = areas::claim(&p, ctx, &i.claim_token).map(|_| ());
    if i.run_id.is_none() {
        claimed.clone()?;
    }
    // The production keeps the studio's record from its first studio write on.
    p.studio.get_or_insert_with(Default::default);
    let mut loaded = super::load(r.as_mut(), &p).await?;
    let before = loaded.pipeline(&p, ctx.now);
    let id = node_id(i.node, i.aspect);
    if before.node(&id).is_none() {
        return Err(AppError::validation(
            "the production has no such node",
            json!({"field": "node", "reason": "node_unknown", "node": id}),
        ));
    }
    let api_key_id = r
        .agent_connections()
        .find(agent)
        .await?
        .map(|c| c.api_key_id);
    // The running run a finish names: of this production and of the caller's key (its
    // connection changes with every client version, its key does not).
    let old = match i.run_id {
        None => None,
        Some(run_id) => {
            let old = r
                .studio_runs()
                .run(run_id)
                .await?
                .filter(|o| {
                    o.project_id == p.id && o.api_key_id.is_some() && o.api_key_id == api_key_id
                })
                .ok_or_else(|| refused("run_not_open", json!({"run_id": run_id})))?;
            if old.status.finished() {
                return Err(refused("run_not_open", json!({"run_id": run_id})));
            }
            if old.node != i.node || old.aspect != i.aspect {
                return Err(invalid("node", "not_the_run"));
            }
            Some(old)
        }
    };
    // A new run is the agent's write at its node, held by the person's state as every one is; a
    // finish only records how work already begun ended.
    if old.is_none() {
        gates::check(&p, &before, &id)?;
    }
    // A finish without the claim, or of a node the person's state holds, is recorded and does
    // nothing to the production: no request answered, no node completed past a gate.
    let record_only =
        old.is_some() && (claimed.is_err() || gates::check(&p, &before, &id).is_err());
    let since = old.as_ref().map_or(ctx.now, |o| o.started_at);
    // What a finish leaves out is what its start recorded.
    let model_key = i
        .model_key
        .clone()
        .or_else(|| old.as_ref().and_then(|o| o.model_key.clone()));
    let job_kind = i.job_kind.or(old.as_ref().and_then(|o| o.job_kind));
    let chosen = match &old {
        Some(o) if model_key == o.model_key && job_kind == o.job_kind => models::RunModel {
            model_id: o.model_id,
            job_kind: o.job_kind,
            deviation: o.deviation,
        },
        _ => models::run_model(r.as_mut(), &p, api_key_id, model_key.as_deref(), job_kind).await?,
    };
    let finished_at = i.status.finished().then_some(ctx.now);
    let mut inputs = match &old {
        Some(o) if i.inputs == RunInputs::default() => o.inputs.clone(),
        _ => i.inputs.clone(),
    };
    let outputs = match &old {
        Some(o) if i.outputs == RunOutputs::default() => o.outputs.clone(),
        _ => i.outputs.clone(),
    };
    // A run of a document node that names no revision is the work of the revision it is recorded
    // at (§2.1: it completes its node when it is no older than the agent's last change).
    if completes_by_run(i.node) && inputs.edit_revision.is_none() && outputs.edit_revision.is_none()
    {
        inputs.edit_revision = loaded.doc().map(|d| d.revision);
    }
    let row = match old {
        None => {
            let row = RunRow {
                id: StudioRunId(d.ids.uuid()),
                project_id: p.id,
                node: i.node,
                aspect: i.aspect,
                step: i.step,
                actor: RunActor::Agent,
                agent_connection_id: Some(agent),
                api_key_id,
                user_id: None,
                tool: i.tool.trim().to_owned(),
                model_id: chosen.model_id,
                model_key,
                job_kind: chosen.job_kind,
                status: i.status,
                cost: i.cost.clone(),
                deviation: chosen.deviation,
                inputs,
                outputs,
                prompt: i.prompt.clone(),
                params: i.params.clone(),
                summary: i.summary.clone(),
                error_code: i.error_code.clone(),
                request_key: i.request_key.clone(),
                started_at: ctx.now,
                finished_at,
                revision: 1,
                redacted_at: None,
            };
            r.studio_runs().insert_run(&row).await?;
            row
        }
        Some(old) => {
            let row = RunRow {
                tool: i.tool.trim().to_owned(),
                model_id: chosen.model_id,
                model_key,
                job_kind: chosen.job_kind,
                status: i.status,
                cost: i.cost.clone().or_else(|| old.cost.clone()),
                deviation: chosen.deviation,
                inputs,
                outputs,
                prompt: i.prompt.clone().or_else(|| old.prompt.clone()),
                params: i.params.clone().or_else(|| old.params.clone()),
                summary: i.summary.clone().or_else(|| old.summary.clone()),
                error_code: i.error_code.clone().or_else(|| old.error_code.clone()),
                step: i.step.or(old.step),
                finished_at,
                revision: old.revision + 1,
                ..old.clone()
            };
            r.studio_runs().finish_run(&row, old.revision).await?;
            row
        }
    };
    let name = if i.run_id.is_some() {
        "content.run.finished"
    } else {
        "content.run.recorded"
    };
    r.ledger()
        .append(ledger_entry(
            ctx,
            name,
            "studio_run",
            row.id,
            json!({"run_id": row.id, "project_id": p.id, "node": id, "status": row.status,
                   "model_key": row.model_key, "cost": row.cost}),
        )?)
        .await?;
    // What it does to the production: the lease starts again; a done run answers the requests
    // made before its work began, at its node; it completes a document node, or confirms a stale
    // one.
    loaded.runs.retain(|x| x.id != row.id);
    loaded.runs.insert(0, row.clone());
    let after = loaded.pipeline(&p, ctx.now);
    let mut released = None;
    if !record_only {
        if let Some(c) = &mut p.claim {
            c.lease_until = ctx.now + AREA_LEASE;
        }
        if matches!(row.status, RunStatus::Done | RunStatus::Skipped) {
            // Only work done answers a request (§7.2): a node the agent skipped did not do it.
            if row.status == RunStatus::Done {
                gates::answer_since(&mut p, &after, std::slice::from_ref(&id), since, ctx.now);
            }
            if completes_by_run(row.node) {
                released = gates::completed(&mut p, &after, std::slice::from_ref(&id), ctx.now);
            } else if row.status == RunStatus::Done && before.node(&id).is_some_and(|n| n.stale) {
                gates::rebase(&mut p, &after, &id);
            }
        }
        p = projects::save(r.as_mut(), ctx, p, "content.area.run").await?;
    }
    let after = if released.is_some() {
        loaded.pipeline(&p, ctx.now)
    } else {
        after
    };
    r.studio()
        .request_receipt(
            &action,
            &i.request_key,
            &payload,
            &json!({"run_id": row.id, "released": released}),
        )
        .await?;
    r.commit().await?;
    Ok(answer(&row, &after, released))
}

fn answer(
    row: &RunRow,
    after: &nodes::Pipeline,
    released: Option<gates::Released>,
) -> RunRecordOut {
    let id = node_id(row.node, row.aspect);
    RunRecordOut {
        run: RunOut::from(row),
        node_state: after.node(&id).map_or("todo", |n| n.state()).to_owned(),
        released,
    }
}

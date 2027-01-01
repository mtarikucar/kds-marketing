//! The design module (`design.*`, migration `0067_designs`): the parts an agent builds for an
//! engineer with a CAD engine of its own, kept here with their versions, their checks and their
//! files, and sent to the workshop as a work order.
//!
//! Jeeta builds and measures nothing. The agent builds the part, measures it and compares it with
//! what the workshop can do (which it reads from the knowledge base), then records the result
//! here: every dimension the engineer asked for as a check that passed, failed or was not made,
//! and every limit of the workshop the same way. What Jeeta decides is the one rule that must not
//! depend on the agent's word: a version goes to the workshop only when no check is open
//! ([`open_items`]), and a check no tool can make is closed only by the name of the person who
//! made it. A sent version is never written again; a change is a new version.
//!
//! Every use case needs `design.work` and an active workspace, not an approved strategy.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jt_studio::FileId;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Date;

use super::{Deps, ledger_entry, pages};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::connectors::MediaUpload;
use crate::ports::designs::{
    DesignFileRow, DesignRow, DesignStatus, DesignVersionRow, FileRole, MAX_DESIGN_PAGE,
    ManualApproval, Process, WorkOrderRow, design_key_valid,
};
use crate::usecases::files::{OCTET_STREAM, PNG_SIGNATURE, filename_ok};

/// The most bytes of one file of a version.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The most bytes of one source file.
pub const MAX_SOURCE_BYTES: u64 = 1024 * 1024;
/// The most source files one version keeps.
pub const MAX_SOURCES: usize = 10;
/// The most bytes of a version's record, as JSON.
pub const MAX_RECORD_BYTES: usize = 256 * 1024;
/// The most rows of one list of a record (its dimension checks, a workshop check's items).
pub const MAX_ROWS: usize = 200;
/// The most earlier workshop checks a version remembers.
pub const MAX_PREVIOUS_CHECKS: usize = 20;
/// The most lines of a record's changes or assumptions.
const MAX_LINES: usize = 50;

/// What a check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckResult {
    Passed,
    Failed,
    /// Not measured or not compared. Never read as passed.
    Unchecked,
    /// A workshop item worth a look that keeps nothing from the workshop. No dimension check and
    /// no workshop check as a whole is a warning.
    Warning,
}

/// One dimension the engineer asked for, and what was measured.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionCheck {
    /// Its code in the dimension table (`Ö1`): 1 to 16 characters, unique in the version.
    pub code: String,
    /// What it is: 1 to 200 characters.
    pub what: String,
    #[serde(default)]
    pub note: String,
    /// A check no tool can make (deburring, a surface): a person makes it, and their name closes
    /// it when the version is sent. Always `unchecked`.
    #[serde(default)]
    pub manual: bool,
    /// The wanted value, as text (`80 mm ±0.2`).
    #[serde(default)]
    pub wanted: String,
    /// The measured value, as text.
    #[serde(default)]
    pub measured: String,
    pub result: CheckResult,
    /// Why it failed or was not made.
    #[serde(default)]
    pub reason: String,
}

/// One limit of the workshop the part was compared with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkshopItem {
    /// The rule: 1 to 200 characters.
    pub rule: String,
    /// The part's value.
    #[serde(default)]
    pub value: String,
    /// The workshop's limit.
    #[serde(default)]
    pub limit: String,
    pub result: CheckResult,
    /// Where the limit comes from (the workshop's card, the engine's own rule).
    #[serde(default)]
    pub source: String,
    /// What would make it pass.
    #[serde(default)]
    pub advice: String,
}

/// An earlier workshop check of the same version, kept when it was checked again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviousCheck {
    #[serde(default)]
    pub source: String,
    pub result: CheckResult,
    #[serde(default)]
    pub summary: String,
}

/// The part compared with what the workshop can do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkshopCheck {
    pub result: CheckResult,
    #[serde(default)]
    pub summary: String,
    /// Which knowledge of the workshop it was compared with (the card's revision and date).
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub items: Vec<WorkshopItem>,
    /// The earlier checks of this version, oldest first. Written by [`recheck`], never by a
    /// caller.
    #[serde(default)]
    pub previous: Vec<PreviousCheck>,
}

/// What a version records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionRecord {
    /// The model's name in the agent's engine.
    #[serde(default)]
    pub model_ref: String,
    /// What was measured (its box, volume, mass, holes, bends): a JSON object the agent and the
    /// panel agree on. Jeeta decides nothing by it.
    #[serde(default = "empty_object")]
    pub measurements: Value,
    pub dimension_checks: Vec<DimensionCheck>,
    pub workshop_check: WorkshopCheck,
    /// What changed against the version before, a line each.
    #[serde(default)]
    pub changes: Vec<String>,
    /// What the agent assumed instead of asking.
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// What the agent needs to check the version again without building another (its dimension
    /// table, its material, its script): a JSON object only the agent reads.
    #[serde(default = "empty_object")]
    pub input: Value,
}

fn empty_object() -> Value {
    json!({})
}

/// One thing that keeps a version from the workshop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenItem {
    DimensionFailed {
        code: String,
        what: String,
        wanted: String,
        measured: String,
    },
    DimensionUnchecked {
        code: String,
        what: String,
        reason: String,
        /// A person makes this check: their name closes it when the version is sent.
        manual: bool,
    },
    /// The request's dimensions were never written as checks.
    NoDimensionTable,
    WorkshopFailed {
        rule: String,
        value: String,
        limit: String,
    },
    WorkshopUnchecked {
        rule: String,
        value: String,
        limit: String,
    },
    /// The part was never compared with the workshop.
    WorkshopNotChecked,
}

/// The items that keep a version with this record from the workshop, the manual checks whose
/// codes are in `approved` counted as made: a dimension that failed or was not checked, a missing
/// dimension table, a workshop item that failed or was not checked, a workshop check never made.
/// A warning keeps nothing.
pub fn open_items(record: &VersionRecord, approved: &[String]) -> Vec<OpenItem> {
    let mut open = Vec::new();
    for c in &record.dimension_checks {
        if c.manual && approved.contains(&c.code) {
            continue;
        }
        match c.result {
            CheckResult::Failed => open.push(OpenItem::DimensionFailed {
                code: c.code.clone(),
                what: c.what.clone(),
                wanted: c.wanted.clone(),
                measured: c.measured.clone(),
            }),
            CheckResult::Unchecked => open.push(OpenItem::DimensionUnchecked {
                code: c.code.clone(),
                what: c.what.clone(),
                reason: c.reason.clone(),
                manual: c.manual,
            }),
            CheckResult::Passed | CheckResult::Warning => {}
        }
    }
    if record.dimension_checks.is_empty() {
        open.push(OpenItem::NoDimensionTable);
    }
    for i in &record.workshop_check.items {
        let (rule, value, limit) = (i.rule.clone(), i.value.clone(), i.limit.clone());
        match i.result {
            CheckResult::Failed => open.push(OpenItem::WorkshopFailed { rule, value, limit }),
            CheckResult::Unchecked => open.push(OpenItem::WorkshopUnchecked { rule, value, limit }),
            CheckResult::Passed | CheckResult::Warning => {}
        }
    }
    if record.workshop_check.items.is_empty() && record.workshop_check.result != CheckResult::Passed
    {
        open.push(OpenItem::WorkshopNotChecked);
    }
    open
}

fn invalid(field: &str, message: &str) -> AppError {
    AppError::validation(message, json!({ "field": field }))
}

fn conflict(reason: &str, message: &str, more: Value) -> AppError {
    let mut details = json!({ "reason": reason });
    if let (Some(d), Value::Object(m)) = (details.as_object_mut(), more) {
        d.extend(m);
    }
    AppError {
        code: ErrorCode::Conflict,
        message: message.into(),
        details,
    }
}

fn no_such_design() -> AppError {
    AppError::not_found("no such design")
}

/// `VALIDATION` naming `field` unless `v` has `min` to `max` characters and no control character
/// but a line break or a tab.
fn text(field: &str, v: &str, min: usize, max: usize) -> Result<(), AppError> {
    let n = v.chars().count();
    if n < min || n > max || v.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(invalid(field, "text is outside its bounds"));
    }
    Ok(())
}

fn key_ok(key: &str) -> Result<(), AppError> {
    if design_key_valid(key) {
        Ok(())
    } else {
        Err(invalid(
            "key",
            "a design's key is a lowercase letter, then 1 to 63 lowercase letters, digits and hyphens",
        ))
    }
}

fn check_dimensions(checks: &[DimensionCheck]) -> Result<(), AppError> {
    if checks.len() > MAX_ROWS {
        return Err(invalid("dimension_checks", "too many dimension checks"));
    }
    let mut codes = std::collections::BTreeSet::new();
    for c in checks {
        text("dimension_checks.code", c.code.trim(), 1, 16)?;
        if c.code.trim() != c.code || !codes.insert(c.code.as_str()) {
            return Err(invalid(
                "dimension_checks.code",
                "a dimension check's code is unique in its version",
            ));
        }
        text("dimension_checks.what", c.what.trim(), 1, 200)?;
        text("dimension_checks.note", &c.note, 0, 500)?;
        text("dimension_checks.wanted", &c.wanted, 0, 200)?;
        text("dimension_checks.measured", &c.measured, 0, 200)?;
        text("dimension_checks.reason", &c.reason, 0, 500)?;
        if c.result == CheckResult::Warning {
            return Err(invalid(
                "dimension_checks.result",
                "a dimension check passed, failed or was not checked",
            ));
        }
        if c.manual && c.result != CheckResult::Unchecked {
            return Err(invalid(
                "dimension_checks.result",
                "a manual check is unchecked until a person's name closes it",
            ));
        }
    }
    Ok(())
}

fn check_workshop(w: &WorkshopCheck, from_caller: bool) -> Result<(), AppError> {
    if w.result == CheckResult::Warning {
        return Err(invalid(
            "workshop_check.result",
            "a workshop check passed, failed or was not made",
        ));
    }
    text("workshop_check.summary", &w.summary, 0, 500)?;
    text("workshop_check.source", &w.source, 0, 300)?;
    if w.items.len() > MAX_ROWS {
        return Err(invalid("workshop_check.items", "too many workshop items"));
    }
    for i in &w.items {
        text("workshop_check.items.rule", i.rule.trim(), 1, 200)?;
        text("workshop_check.items.value", &i.value, 0, 300)?;
        text("workshop_check.items.limit", &i.limit, 0, 300)?;
        text("workshop_check.items.source", &i.source, 0, 200)?;
        text("workshop_check.items.advice", &i.advice, 0, 500)?;
    }
    // A check that passed as a whole has no item that failed or was not checked.
    let open = w
        .items
        .iter()
        .any(|i| matches!(i.result, CheckResult::Failed | CheckResult::Unchecked));
    if w.result == CheckResult::Passed && open {
        return Err(invalid(
            "workshop_check.result",
            "a workshop check with a failed or unchecked item did not pass",
        ));
    }
    if from_caller && !w.previous.is_empty() {
        return Err(invalid(
            "workshop_check.previous",
            "the earlier checks are kept by Jeeta",
        ));
    }
    Ok(())
}

fn check_lines(field: &str, lines: &[String]) -> Result<(), AppError> {
    if lines.len() > MAX_LINES {
        return Err(invalid(field, "too many lines"));
    }
    lines.iter().try_for_each(|l| text(field, l.trim(), 1, 500))
}

fn check_record(r: &VersionRecord) -> Result<(), AppError> {
    text("record.model_ref", &r.model_ref, 0, 200)?;
    if !r.measurements.is_object() {
        return Err(invalid("record.measurements", "measurements are an object"));
    }
    if !r.input.is_object() {
        return Err(invalid("record.input", "the input is an object"));
    }
    check_dimensions(&r.dimension_checks)?;
    check_workshop(&r.workshop_check, true)?;
    check_lines("record.changes", &r.changes)?;
    check_lines("record.assumptions", &r.assumptions)?;
    record_fits(r)
}

fn record_fits(r: &VersionRecord) -> Result<(), AppError> {
    let size = serde_json::to_vec(r)
        .map_err(|_| AppError::internal("serialize design record"))?
        .len();
    if size > MAX_RECORD_BYTES {
        return Err(invalid("record", "the record is too large"));
    }
    Ok(())
}

fn encode<T: Serialize>(v: &T, what: &str) -> Result<Value, AppError> {
    serde_json::to_value(v).map_err(|_| AppError::internal(format!("serialize {what}")))
}

fn stored_record(row: &DesignVersionRow) -> Result<VersionRecord, AppError> {
    serde_json::from_value(row.record.clone())
        .map_err(|_| AppError::internal("stored design record is invalid"))
}

fn stored_open_items(row: &DesignVersionRow) -> Result<Vec<OpenItem>, AppError> {
    serde_json::from_value(row.open_items.clone())
        .map_err(|_| AppError::internal("stored design open items are invalid"))
}

fn status_of(open: &[OpenItem]) -> DesignStatus {
    if open.is_empty() {
        DesignStatus::Ready
    } else {
        DesignStatus::OpenItems
    }
}

fn count(open: &[OpenItem]) -> u32 {
    u32::try_from(open.len()).unwrap_or(u32::MAX)
}

/// A file of a version, as the answers show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileOut {
    pub id: FileId,
    pub version: u32,
    pub role: FileRole,
    pub filename: String,
    pub mime: String,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: time::OffsetDateTime,
}

impl From<DesignFileRow> for FileOut {
    fn from(f: DesignFileRow) -> Self {
        FileOut {
            id: f.id,
            version: f.version,
            role: f.role,
            filename: f.filename,
            mime: f.mime,
            size_bytes: f.size_bytes,
            sha256: f.sha256,
            created_at: f.created_at,
        }
    }
}

/// A version in a part's history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VersionListed {
    pub version: u32,
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: time::OffsetDateTime,
    /// Whether it was sent to the workshop.
    pub sent: bool,
}

/// One version, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VersionOut {
    pub version: u32,
    pub note: String,
    pub created_by: jt_ledger::Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub checked_at: time::OffsetDateTime,
    pub record: VersionRecord,
    /// What keeps it from the workshop; empty for a version that may go, or went.
    pub open_items: Vec<OpenItem>,
    pub files: Vec<FileOut>,
    pub work_order: Option<WorkOrderRow>,
}

/// A part with its history and one of its versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DesignOut {
    pub design: DesignRow,
    /// Its versions, the newest first.
    pub versions: Vec<VersionListed>,
    /// The version asked for: the latest unless another was named.
    pub version: VersionOut,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListOut {
    pub items: Vec<DesignRow>,
    /// While more follow: the next page's `cursor`.
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    /// 1 to 200; 200 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
    /// The `next_cursor` of the page before.
    #[serde(default)]
    pub cursor: Option<String>,
}

/// The workspace's parts, the one changed last first.
pub async fn list(deps: &Deps, ctx: &Ctx, input: ListInput) -> Result<ListOut, AppError> {
    ctx.require(Permission::DesignWork)?;
    let limit = input.limit.unwrap_or(MAX_DESIGN_PAGE);
    if !(1..=MAX_DESIGN_PAGE).contains(&limit) {
        return Err(invalid("limit", "limit is 1 to 200"));
    }
    let after = pages::place(input.cursor.as_deref())?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut items = repos.designs().list(limit + 1, after).await?;
    let more = items.len() > limit as usize;
    items.truncate(limit as usize);
    let last = items.last().filter(|_| more);
    let next_cursor = last.map(|d| pages::cursor(d.updated_at, d.id));
    Ok(ListOut { items, next_cursor })
}

async fn out(
    repos: &mut dyn TenantRepos,
    design: DesignRow,
    version: Option<u32>,
) -> Result<DesignOut, AppError> {
    let number = version.unwrap_or(design.latest_version);
    let row = repos
        .designs()
        .version(design.id, number)
        .await?
        .ok_or_else(|| AppError::not_found("no such version of the design"))?;
    let orders = repos.designs().work_orders(design.id).await?;
    let versions = repos
        .designs()
        .versions(design.id)
        .await?
        .into_iter()
        .map(|v| VersionListed {
            sent: orders.iter().any(|o| o.version == v.version),
            version: v.version,
            note: v.note,
            created_at: v.created_at,
        })
        .collect();
    let files = repos
        .designs()
        .files(design.id, number)
        .await?
        .into_iter()
        .map(FileOut::from)
        .collect();
    let version = VersionOut {
        version: row.version,
        note: row.note.clone(),
        created_by: row.created_by.clone(),
        created_at: row.created_at,
        checked_at: row.checked_at,
        record: stored_record(&row)?,
        open_items: stored_open_items(&row)?,
        files,
        work_order: orders.into_iter().find(|o| o.version == number),
    };
    Ok(DesignOut {
        design,
        versions,
        version,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetInput {
    /// The version to read; the latest when left out.
    #[serde(default)]
    pub version: Option<u32>,
}

/// Part `key` with its history and one version: its record, its open items, its files and its
/// work order.
pub async fn get(
    deps: &Deps,
    ctx: &Ctx,
    key: &str,
    input: GetInput,
) -> Result<DesignOut, AppError> {
    ctx.require(Permission::DesignWork)?;
    key_ok(key)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let design = repos
        .designs()
        .find_by_key(key)
        .await?
        .ok_or_else(no_such_design)?;
    out(repos.as_mut(), design, input.version).await
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveInput {
    /// What people call the part: 1 to 120 characters.
    pub name: String,
    /// The request, in the engineer's words: at most 4000 characters. Left out, the part's stays.
    #[serde(default)]
    pub request: Option<String>,
    pub process: Process,
    /// The material's name: at most 120 characters. Left out, the part's stays.
    #[serde(default)]
    pub material: Option<String>,
    /// What changed, in a line: at most 500 characters.
    #[serde(default)]
    pub note: String,
    pub record: VersionRecord,
}

/// Saves a new version of part `key`, creating the part when the workspace has none of that key.
/// The part takes the input's name and process, and its request and material where they are given;
/// the version its record. Its
/// open items are derived here ([`open_items`]); a version saved after one that was sent starts
/// unsent.
pub async fn version_save(
    deps: &Deps,
    ctx: &Ctx,
    key: &str,
    input: SaveInput,
) -> Result<DesignOut, AppError> {
    ctx.require(Permission::DesignWork)?;
    key_ok(key)?;
    text("name", input.name.trim(), 1, 120)?;
    text("request", input.request.as_deref().unwrap_or(""), 0, 4000)?;
    text("material", input.material.as_deref().unwrap_or(""), 0, 120)?;
    text("note", &input.note, 0, 500)?;
    check_record(&input.record)?;
    let open = open_items(&input.record, &[]);
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let design = match repos.designs().lock_by_key(key).await? {
        Some(mut d) => {
            d.latest_version = d
                .latest_version
                .checked_add(1)
                .ok_or_else(|| invalid("key", "the design has too many versions"))?;
            d.name = input.name.trim().to_owned();
            d.request = input.request.unwrap_or(d.request);
            d.process = input.process;
            d.material = input.material.unwrap_or(d.material);
            d.status = status_of(&open);
            d.open_items = count(&open);
            d.image_file_id = None;
            d.updated_at = ctx.now;
            repos.designs().save(&d).await?;
            d
        }
        None => {
            let d = DesignRow {
                id: deps.ids.uuid(),
                key: key.to_owned(),
                name: input.name.trim().to_owned(),
                request: input.request.unwrap_or_default(),
                process: input.process,
                material: input.material.unwrap_or_default(),
                status: status_of(&open),
                latest_version: 1,
                open_items: count(&open),
                image_file_id: None,
                created_at: ctx.now,
                updated_at: ctx.now,
            };
            repos.designs().insert(&d).await?;
            d
        }
    };
    repos
        .designs()
        .insert_version(&DesignVersionRow {
            design_id: design.id,
            version: design.latest_version,
            note: input.note,
            record: encode(&input.record, "design record")?,
            open_items: encode(&open, "design open items")?,
            created_by: ctx.actor.clone(),
            created_at: ctx.now,
            checked_at: ctx.now,
        })
        .await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "design.version_saved",
            "design",
            design.id,
            json!({"key": design.key, "version": design.latest_version, "open_items": open.len()}),
        )?)
        .await?;
    let answer = out(repos.as_mut(), design, None).await?;
    repos.commit().await?;
    Ok(answer)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecheckInput {
    pub dimension_checks: Vec<DimensionCheck>,
    pub workshop_check: WorkshopCheck,
    /// What was measured again, when it was; the version's measurements stay when left out.
    #[serde(default)]
    pub measurements: Option<Value>,
}

/// Writes the checks of part `key`'s latest version again, its geometry unchanged: for when the
/// workshop changed (a new machine, a new limit) and the same part is compared with it once
/// more. The check it replaces is kept among the version's earlier ones. `CONFLICT`
/// `already_sent` for a version that went to the workshop: what was sent is never written again.
pub async fn recheck(
    deps: &Deps,
    ctx: &Ctx,
    key: &str,
    input: RecheckInput,
) -> Result<DesignOut, AppError> {
    ctx.require(Permission::DesignWork)?;
    key_ok(key)?;
    check_dimensions(&input.dimension_checks)?;
    check_workshop(&input.workshop_check, true)?;
    if input.measurements.as_ref().is_some_and(|m| !m.is_object()) {
        return Err(invalid("measurements", "measurements are an object"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut design = repos
        .designs()
        .lock_by_key(key)
        .await?
        .ok_or_else(no_such_design)?;
    if design.status == DesignStatus::Sent {
        return Err(already_sent());
    }
    let mut row = repos
        .designs()
        .version(design.id, design.latest_version)
        .await?
        .ok_or_else(|| AppError::internal("a design without its latest version"))?;
    let mut record = stored_record(&row)?;
    let mut previous = std::mem::take(&mut record.workshop_check.previous);
    previous.push(PreviousCheck {
        source: record.workshop_check.source.clone(),
        result: record.workshop_check.result,
        summary: record.workshop_check.summary.clone(),
    });
    if previous.len() > MAX_PREVIOUS_CHECKS {
        let extra = previous.len() - MAX_PREVIOUS_CHECKS;
        previous.drain(..extra);
    }
    record.dimension_checks = input.dimension_checks;
    record.workshop_check = WorkshopCheck {
        previous,
        ..input.workshop_check
    };
    if let Some(m) = input.measurements {
        record.measurements = m;
    }
    record_fits(&record)?;
    let open = open_items(&record, &[]);
    row.record = encode(&record, "design record")?;
    row.open_items = encode(&open, "design open items")?;
    row.checked_at = ctx.now;
    repos.designs().save_version(&row).await?;
    design.status = status_of(&open);
    design.open_items = count(&open);
    design.updated_at = ctx.now;
    repos.designs().save(&design).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "design.rechecked",
            "design",
            design.id,
            json!({"key": design.key, "version": design.latest_version, "open_items": open.len()}),
        )?)
        .await?;
    let answer = out(repos.as_mut(), design, None).await?;
    repos.commit().await?;
    Ok(answer)
}

fn already_sent() -> AppError {
    conflict(
        "already_sent",
        "the version was sent to the workshop; save a new version to change it",
        json!({}),
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileUploadInput {
    /// The version the file belongs to: the part's latest.
    pub version: u32,
    pub role: FileRole,
    /// The name it is downloaded under.
    pub filename: String,
    /// The file's bytes, as standard base64.
    pub content_base64: String,
}

/// Whether `bytes` are what a file of `role` is, by how they begin: a STEP file's header, a GLB
/// file's magic, a PNG image's signature, a PDF's header, a DXF file's first group, or text.
fn bytes_are(role: FileRole, bytes: &[u8]) -> bool {
    let is_text = |b: &[u8]| std::str::from_utf8(b).is_ok_and(|t| !t.contains('\0'));
    match role {
        FileRole::Step => {
            let head = &bytes[..bytes.len().min(256)];
            head.trim_ascii_start().starts_with(b"ISO-10303-21")
        }
        FileRole::Glb => bytes.len() >= 12 && bytes.starts_with(b"glTF"),
        FileRole::Image => bytes.starts_with(PNG_SIGNATURE),
        FileRole::Drawing => bytes.starts_with(b"%PDF-"),
        FileRole::FlatPattern => {
            // A text DXF file begins with the group `0` / `SECTION`.
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).into_owned();
            let mut lines = head.lines().map(str::trim).filter(|l| !l.is_empty());
            is_text(bytes) && lines.next() == Some("0") && lines.next() == Some("SECTION")
        }
        FileRole::Source => is_text(bytes),
    }
}

fn limit_of(role: FileRole) -> u64 {
    if role == FileRole::Source {
        MAX_SOURCE_BYTES
    } else {
        MAX_FILE_BYTES
    }
}

/// The part and its latest version's number, for a file of `version`: `CONFLICT` `not_latest`
/// when the part moved on, `already_sent` when that version went to the workshop.
fn takes_files(design: &DesignRow, version: u32) -> Result<(), AppError> {
    if version != design.latest_version {
        return Err(conflict(
            "not_latest",
            "files are added to a design's latest version",
            json!({ "latest_version": design.latest_version }),
        ));
    }
    if design.status == DesignStatus::Sent {
        return Err(already_sent());
    }
    Ok(())
}

/// Adds a file to the latest version of part `key`: its STEP or GLB model, its picture, its
/// drawing, its flat pattern (one each: a second one replaces the first) or a source (up to
/// [`MAX_SOURCES`]; one of the same name replaces it). The bytes are checked by how they begin
/// (`bytes_are`) and kept in the file store; the file is served as its role's type, never as
/// what its name says.
pub async fn file_upload(
    deps: &Deps,
    ctx: &Ctx,
    key: &str,
    input: FileUploadInput,
) -> Result<FileOut, AppError> {
    ctx.require(Permission::DesignWork)?;
    key_ok(key)?;
    let filename = input.filename.trim().to_owned();
    if !filename_ok(&filename) || filename.chars().count() > 255 {
        return Err(invalid("filename", "invalid file name"));
    }
    let max = limit_of(input.role);
    if input.content_base64.len() as u64 > 4 * max.div_ceil(3) {
        return Err(invalid("content_base64", "the file is too large"));
    }
    let bytes = STANDARD
        .decode(input.content_base64.as_bytes())
        .map_err(|_| invalid("content_base64", "not standard base64"))?;
    if bytes.is_empty() || bytes.len() as u64 > max {
        return Err(invalid("content_base64", "the file is empty or too large"));
    }
    if !bytes_are(input.role, &bytes) {
        return Err(invalid(
            "content_base64",
            "the bytes are not a file of this role",
        ));
    }
    // Read first, so that a file of no part or of a sent version costs no write to the store.
    {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let design = repos
            .designs()
            .find_by_key(key)
            .await?
            .ok_or_else(no_such_design)?;
        takes_files(&design, input.version)?;
    }
    // A fresh id per upload: a failed or competing upload leaves nothing another one reads. No
    // byte is written under a database lock.
    let id = FileId(deps.ids.uuid());
    let stored = deps
        .files
        .put(
            ctx.workspace_id,
            id,
            MediaUpload {
                bytes,
                mime: OCTET_STREAM.to_owned(),
                filename: filename.clone(),
            },
        )
        .await?;
    let recorded = record_file(deps, ctx, key, &input, &filename, &stored).await;
    match recorded {
        Ok((file, replaced)) => {
            // The replaced files' bytes go now; one that stays is taken by the store's sweep.
            for old in replaced {
                let _ = deps.files.delete(ctx.workspace_id, old).await;
            }
            Ok(file)
        }
        Err(e) => {
            let _ = deps.files.delete(ctx.workspace_id, id).await;
            Err(e)
        }
    }
}

async fn record_file(
    deps: &Deps,
    ctx: &Ctx,
    key: &str,
    input: &FileUploadInput,
    filename: &str,
    stored: &crate::ports::files::StoredFile,
) -> Result<(FileOut, Vec<FileId>), AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut design = repos
        .designs()
        .lock_by_key(key)
        .await?
        .ok_or_else(no_such_design)?;
    takes_files(&design, input.version)?;
    let existing = repos.designs().files(design.id, input.version).await?;
    let replaced: Vec<FileId> = existing
        .iter()
        .filter(|f| {
            f.role == input.role && (input.role != FileRole::Source || f.filename == filename)
        })
        .map(|f| f.id)
        .collect();
    if input.role == FileRole::Source {
        let sources = existing
            .iter()
            .filter(|f| f.role == FileRole::Source && !replaced.contains(&f.id))
            .count();
        if sources >= MAX_SOURCES {
            return Err(invalid("role", "the version keeps at most 10 sources"));
        }
    }
    for old in &replaced {
        repos.designs().delete_file(*old).await?;
    }
    let row = DesignFileRow {
        id: stored.id,
        design_id: design.id,
        version: input.version,
        role: input.role,
        filename: filename.to_owned(),
        mime: input.role.mime().to_owned(),
        size_bytes: stored.size_bytes,
        sha256: stored.sha256.clone(),
        created_at: ctx.now,
    };
    repos.designs().insert_file(&row).await?;
    if input.role == FileRole::Image {
        design.image_file_id = Some(row.id);
    }
    design.updated_at = ctx.now;
    repos.designs().save(&design).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "design.file_uploaded",
            "design",
            design.id,
            json!({"key": design.key, "version": input.version, "role": input.role.key(),
                   "file_id": row.id, "sha256": row.sha256, "size_bytes": row.size_bytes}),
        )?)
        .await?;
    repos.commit().await?;
    Ok((row.into(), replaced))
}

/// A design file's bytes, as the panel reads one ([`file()`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileContent {
    /// The type its role gave it.
    pub mime: String,
    pub filename: String,
    pub bytes: Vec<u8>,
}

/// The bytes of design file `id`, for a person in the panel: the model it shows, a picture, or a
/// file to download. `NOT_FOUND` for a file that is not a design's.
pub async fn file(deps: &Deps, ctx: &Ctx, id: FileId) -> Result<FileContent, AppError> {
    read_file(deps, ctx, id, false).await
}

/// [`file()`], a picture as the small copy a list shows; the file as it is where none can be made.
pub async fn small_file(deps: &Deps, ctx: &Ctx, id: FileId) -> Result<FileContent, AppError> {
    read_file(deps, ctx, id, true).await
}

async fn read_file(
    deps: &Deps,
    ctx: &Ctx,
    id: FileId,
    small: bool,
) -> Result<FileContent, AppError> {
    ctx.require(Permission::DesignWork)?;
    let row = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        repos.designs().file(id).await?
    }
    .ok_or_else(|| AppError::not_found("no such design file"))?;
    if small && let Ok(bytes) = deps.files.small_picture(ctx.workspace_id, id).await {
        return Ok(FileContent {
            mime: "image/jpeg".into(),
            filename: row.filename,
            bytes,
        });
    }
    let stored = deps.files.read(ctx.workspace_id, id).await?;
    Ok(FileContent {
        mime: row.mime,
        filename: row.filename,
        bytes: stored.bytes,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendInput {
    /// How many to make: 1 to 1 000 000.
    pub quantity: u32,
    /// The day the workshop is asked to finish by: `YYYY-MM-DD`.
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub due_date: Option<Date>,
    /// A note for the workshop: at most 1000 characters.
    #[serde(default)]
    pub note: String,
    /// The name of the person who made the version's manual checks (the ones no tool can make):
    /// it closes those, and only those. Leave it out unless a person said who made them.
    #[serde(default)]
    pub manual_checks_confirmed_by: Option<String>,
}

/// Sends the latest version of part `key` to the workshop as a work order. Refused while
/// anything is open: `CONFLICT` `open_items` with the items in `details.open_items`, and nothing
/// is written. A failed dimension or workshop item is closed by changing the part or the
/// workshop's knowledge and checking again, never here; a manual check by
/// `manual_checks_confirmed_by`. `CONFLICT` `already_sent` for a version that went already.
pub async fn send(
    deps: &Deps,
    ctx: &Ctx,
    key: &str,
    input: SendInput,
) -> Result<DesignOut, AppError> {
    ctx.require(Permission::DesignWork)?;
    key_ok(key)?;
    if !(1..=1_000_000).contains(&input.quantity) {
        return Err(invalid("quantity", "quantity is 1 to 1 000 000"));
    }
    text("note", &input.note, 0, 1000)?;
    let confirmed_by = match input.manual_checks_confirmed_by.as_deref().map(str::trim) {
        Some(name) => {
            text("manual_checks_confirmed_by", name, 1, 120)?;
            Some(name.to_owned())
        }
        None => None,
    };
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut design = repos
        .designs()
        .lock_by_key(key)
        .await?
        .ok_or_else(no_such_design)?;
    if design.status == DesignStatus::Sent {
        return Err(already_sent());
    }
    let mut row = repos
        .designs()
        .version(design.id, design.latest_version)
        .await?
        .ok_or_else(|| AppError::internal("a design without its latest version"))?;
    let record = stored_record(&row)?;
    let manual: Vec<String> = record
        .dimension_checks
        .iter()
        .filter(|c| c.manual)
        .map(|c| c.code.clone())
        .collect();
    let approval = confirmed_by
        .filter(|_| !manual.is_empty())
        .map(|by| ManualApproval { by, codes: manual });
    let approved: &[String] = approval.as_ref().map_or(&[], |a| a.codes.as_slice());
    let open = open_items(&record, approved);
    if !open.is_empty() {
        return Err(conflict(
            "open_items",
            "the version has open items and cannot be sent to the workshop",
            json!({ "open_items": open }),
        ));
    }
    let order = WorkOrderRow {
        design_id: design.id,
        version: design.latest_version,
        number: format!("IE-{}-v{}", design.key, design.latest_version),
        quantity: input.quantity,
        due_date: input.due_date,
        note: input.note,
        manual_approval: approval,
        sent_by: ctx.actor.clone(),
        sent_at: ctx.now,
    };
    repos.designs().insert_work_order(&order).await?;
    row.open_items = encode(&open, "design open items")?;
    repos.designs().save_version(&row).await?;
    design.status = DesignStatus::Sent;
    design.open_items = 0;
    design.updated_at = ctx.now;
    repos.designs().save(&design).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "design.sent",
            "design",
            design.id,
            json!({"key": design.key, "version": order.version, "number": order.number,
                   "quantity": order.quantity}),
        )?)
        .await?;
    // The part sent flows on to the workspace's own modules that consume designs
    // (`usecases::flow`).
    crate::usecases::flow::put_builtin(
        repos.as_mut(),
        ctx,
        crate::usecases::modules::DESIGN,
        crate::usecases::flow::kind::DESIGN_KIND,
        &format!("design:{}:v{}:sent", design.key, order.version),
        &design.name,
        &format!("{} · {}", order.number, design.material),
        Some(format!("/designs/{}", design.key)),
        json!({"key": design.key, "version": order.version, "number": order.number,
               "quantity": order.quantity, "material": design.material}),
        &[],
    )
    .await?;
    let answer = out(repos.as_mut(), design, None).await?;
    repos.commit().await?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dimension(code: &str, result: CheckResult, manual: bool) -> DimensionCheck {
        DimensionCheck {
            code: code.into(),
            what: "Taban boyu".into(),
            note: String::new(),
            manual,
            wanted: "80 mm".into(),
            measured: "80 mm".into(),
            result,
            reason: String::new(),
        }
    }

    fn item(result: CheckResult) -> WorkshopItem {
        WorkshopItem {
            rule: "Açınım lazer tablasına sığıyor mu".into(),
            value: "134 × 50 mm".into(),
            limit: "3000 × 1500 mm".into(),
            result,
            source: "atölye kartı".into(),
            advice: String::new(),
        }
    }

    fn record(dimensions: Vec<DimensionCheck>, items: Vec<WorkshopItem>) -> VersionRecord {
        let failed = items
            .iter()
            .any(|i| matches!(i.result, CheckResult::Failed | CheckResult::Unchecked));
        VersionRecord {
            model_ref: String::new(),
            measurements: json!({}),
            dimension_checks: dimensions,
            workshop_check: WorkshopCheck {
                result: if failed {
                    CheckResult::Failed
                } else {
                    CheckResult::Passed
                },
                summary: String::new(),
                source: String::new(),
                items,
                previous: vec![],
            },
            changes: vec![],
            assumptions: vec![],
            input: json!({}),
        }
    }

    #[test]
    fn nothing_is_open_when_every_check_passed() {
        let r = record(
            vec![dimension("Ö1", CheckResult::Passed, false)],
            vec![item(CheckResult::Passed), item(CheckResult::Warning)],
        );
        assert!(open_items(&r, &[]).is_empty());
    }

    #[test]
    fn a_failed_or_unchecked_check_is_open_and_unchecked_is_never_passed() {
        let r = record(
            vec![
                dimension("Ö1", CheckResult::Failed, false),
                dimension("Ö2", CheckResult::Unchecked, false),
            ],
            vec![item(CheckResult::Failed), item(CheckResult::Unchecked)],
        );
        let open = open_items(&r, &[]);
        assert_eq!(open.len(), 4);
        assert!(matches!(&open[0], OpenItem::DimensionFailed { code, .. } if code == "Ö1"));
        assert!(
            matches!(&open[1], OpenItem::DimensionUnchecked { code, manual: false, .. } if code == "Ö2")
        );
        assert!(matches!(open[2], OpenItem::WorkshopFailed { .. }));
        assert!(matches!(open[3], OpenItem::WorkshopUnchecked { .. }));
    }

    #[test]
    fn a_persons_name_closes_a_manual_check_and_nothing_else() {
        let r = record(
            vec![
                dimension("Ö1", CheckResult::Failed, false),
                dimension("Ö2", CheckResult::Unchecked, true),
                dimension("Ö3", CheckResult::Unchecked, false),
            ],
            vec![item(CheckResult::Passed)],
        );
        assert_eq!(open_items(&r, &[]).len(), 3);
        let approved = vec!["Ö1".to_owned(), "Ö2".to_owned(), "Ö3".to_owned()];
        let open = open_items(&r, &approved);
        // The failed dimension and the unmeasured one stay: only the manual check is closed.
        assert_eq!(open.len(), 2);
        assert!(matches!(&open[0], OpenItem::DimensionFailed { code, .. } if code == "Ö1"));
        assert!(matches!(&open[1], OpenItem::DimensionUnchecked { code, .. } if code == "Ö3"));
    }

    #[test]
    fn a_version_without_checks_is_open() {
        let mut r = record(vec![], vec![]);
        r.workshop_check.result = CheckResult::Unchecked;
        assert_eq!(
            open_items(&r, &[]),
            vec![OpenItem::NoDimensionTable, OpenItem::WorkshopNotChecked]
        );
        // A workshop check that passed as a whole with no item listed is a check that was made.
        r.workshop_check.result = CheckResult::Passed;
        assert_eq!(open_items(&r, &[]), vec![OpenItem::NoDimensionTable]);
    }

    #[test]
    fn a_record_is_refused_for_what_it_cannot_say() {
        let ok = record(
            vec![dimension("Ö1", CheckResult::Passed, false)],
            vec![item(CheckResult::Passed)],
        );
        assert!(check_record(&ok).is_ok());
        let field = |r: &VersionRecord| check_record(r).unwrap_err().details["field"].clone();

        let mut twice = ok.clone();
        twice
            .dimension_checks
            .push(dimension("Ö1", CheckResult::Passed, false));
        assert_eq!(field(&twice), "dimension_checks.code");

        let mut warned = ok.clone();
        warned.dimension_checks[0].result = CheckResult::Warning;
        assert_eq!(field(&warned), "dimension_checks.result");

        // A manual check cannot arrive as passed: only a person's name closes it.
        let mut manual = ok.clone();
        manual.dimension_checks[0].manual = true;
        assert_eq!(field(&manual), "dimension_checks.result");

        // A workshop check cannot pass as a whole over an item that failed.
        let mut passed = ok.clone();
        passed.workshop_check.items.push(item(CheckResult::Failed));
        assert_eq!(field(&passed), "workshop_check.result");

        let mut history = ok.clone();
        history.workshop_check.previous.push(PreviousCheck {
            source: String::new(),
            result: CheckResult::Passed,
            summary: String::new(),
        });
        assert_eq!(field(&history), "workshop_check.previous");

        let mut list = ok.clone();
        list.measurements = json!([1, 2, 3]);
        assert_eq!(field(&list), "record.measurements");

        let mut large = ok;
        large.input = json!({ "text": "a".repeat(MAX_RECORD_BYTES) });
        assert_eq!(field(&large), "record");
    }

    #[test]
    fn a_files_bytes_say_what_it_is() {
        assert!(bytes_are(FileRole::Step, b"ISO-10303-21;\nHEADER;"));
        assert!(bytes_are(FileRole::Step, b"\n  ISO-10303-21;"));
        assert!(!bytes_are(FileRole::Step, b"solid part"));
        assert!(bytes_are(
            FileRole::Glb,
            b"glTF\x02\x00\x00\x00\x10\x00\x00\x00"
        ));
        assert!(!bytes_are(FileRole::Glb, b"glTF"));
        assert!(bytes_are(FileRole::Image, b"\x89PNG\r\n\x1a\nrest"));
        assert!(!bytes_are(FileRole::Image, b"\xff\xd8\xff"));
        assert!(bytes_are(FileRole::Drawing, b"%PDF-1.7\n"));
        assert!(!bytes_are(FileRole::Drawing, b"<html>"));
        assert!(bytes_are(
            FileRole::FlatPattern,
            b"  0\nSECTION\n  2\nHEADER\n"
        ));
        assert!(bytes_are(
            FileRole::FlatPattern,
            b"0\r\nSECTION\r\n2\r\nENTITIES\r\n"
        ));
        assert!(!bytes_are(FileRole::FlatPattern, b"<svg></svg>"));
        assert!(bytes_are(FileRole::Source, "çap = 9\n".as_bytes()));
        assert!(!bytes_are(FileRole::Source, b"\xff\xfe\x00"));
        assert!(!bytes_are(FileRole::Source, b"a\0b"));
    }
}

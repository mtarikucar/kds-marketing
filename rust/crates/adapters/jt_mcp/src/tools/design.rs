//! `jeeta_design_*`: the design module (`jt_app::usecases::design`). The agent builds a part with
//! a CAD engine of its own, measures it and compares it with what the workshop can do; these tools
//! keep the result (a part's versions, their checks and files) and send a version to the
//! workshop. Jeeta builds and measures nothing; it holds the rule that an open check keeps a
//! version from the workshop.

use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::usecases::Deps;
use jt_app::usecases::design;
use jt_tenancy::Permission;
use schemars::{Schema, json_schema};
use serde_json::{Value, json};

use super::{ToolDef, args, to_json};
use crate::registry::ToolFuture;

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "design.list",
            description: "List the workspace's designed parts, the one changed last first \
                          (limit 1 to 200, 200 when left out). Each item is {id, key, name, \
                          request, process (sheet, cnc, printing, none), material, status \
                          (ready: nothing keeps it from the workshop; open_items: a check \
                          failed or was not made; sent: its work order went), latest_version, \
                          open_items (how many), image_file_id, created_at, updated_at}. \
                          Answers {items, next_cursor}; while next_cursor is not null \
                          more follow, pass it as cursor. [risk: READ]",
            permissions: &[Permission::DesignWork],
            schema: list_schema,
            run: list,
        },
        ToolDef {
            use_case: "design.get",
            description: "Read one part (key) with its history and one version (version; the \
                          latest when left out). Answers {design, versions: [{version, note, \
                          created_at, sent}] newest first, version: {version, note, created_by, \
                          created_at, checked_at, record, open_items, files, work_order}}. \
                          record is what jeeta_design_version_save stored (its input is what \
                          you need to check the version again). open_items is what keeps the \
                          version from the workshop, each {kind: dimension_failed, \
                          dimension_unchecked, no_dimension_table, workshop_failed, \
                          workshop_unchecked or workshop_not_checked, ...}. [risk: READ]",
            permissions: &[Permission::DesignWork],
            schema: get_schema,
            run: get,
        },
        ToolDef {
            use_case: "design.version_save",
            description: "Save a new version of part key (a lowercase letter, then lowercase \
                          letters, digits and hyphens: motor-braketi), creating the part when \
                          there is none of that key. Build and measure the part with your own \
                          CAD engine first; Jeeta builds nothing. Give name, request (the \
                          engineer's words), process (sheet, cnc, printing, none), material, \
                          note (what changed) and record: {model_ref, measurements (an object \
                          of what you measured), dimension_checks, workshop_check, changes, \
                          assumptions, input}. On a part that is there already, request and \
                          material stay when left out. Every number of the request is one dimension \
                          check {code, what, wanted, measured, result, reason, manual}: result \
                          is passed, failed or unchecked, and unchecked is never passed; what \
                          no tool can measure is manual: true with result unchecked, and only a \
                          person's name closes it when the version is sent. workshop_check is \
                          {result, summary, source (which knowledge of the workshop you \
                          compared with: read its limits from the knowledge base with \
                          jeeta_strategy_knowledge_get, never from memory), items: [{rule, \
                          value, limit, result (passed, failed, unchecked or warning), source, \
                          advice}]}. Jeeta derives the open items itself. Then add the files \
                          with jeeta_design_file_upload. Answers what jeeta_design_get does. \
                          [risk: WRITE]",
            permissions: &[Permission::DesignWork],
            schema: save_schema,
            run: version_save,
        },
        ToolDef {
            use_case: "design.recheck",
            description: "Write the checks of part key's latest version again, its geometry \
                          unchanged: for when the workshop changed (a new machine, a new limit \
                          on its card) and the same part is compared with it once more. Give \
                          dimension_checks and workshop_check as jeeta_design_version_save \
                          takes them, and measurements when you measured again. The check it \
                          replaces is kept in the version's history. A changed part is a new \
                          version instead. CONFLICT already_sent for a version that went to \
                          the workshop. Answers what jeeta_design_get does. [risk: WRITE]",
            permissions: &[Permission::DesignWork],
            schema: recheck_schema,
            run: recheck,
        },
        ToolDef {
            use_case: "design.file_upload",
            description: "Add a file to the latest version (version) of part key: role step \
                          (the STEP model), glb (the model the panel shows in 3D), image (a PNG \
                          picture), drawing (the engineering drawing, a PDF), flat_pattern (a \
                          sheet part's flat pattern, a text DXF) or source (a text file the \
                          part is built from, up to 10). Give filename and content_base64 (at \
                          most 20 MiB; a source 1 MiB). One file per role: another replaces it \
                          (a source of the same name). The bytes must be what the role says \
                          (VALIDATION otherwise). CONFLICT not_latest when the part has a newer \
                          version, already_sent when the version went to the workshop. Answers \
                          {id, version, role, filename, mime, size_bytes, sha256, created_at}. \
                          [risk: WRITE]",
            permissions: &[Permission::DesignWork],
            schema: file_schema,
            run: file_upload,
        },
        ToolDef {
            use_case: "design.send",
            description: "Send the latest version of part key to the workshop as a work order: \
                          quantity (1 to 1000000), due_date (YYYY-MM-DD), note. Only when a \
                          person asks for it. Refused while anything is open: CONFLICT \
                          open_items with details.open_items, and nothing is written; do not \
                          force it, tell the person what is open. A failed dimension or \
                          workshop item is closed by changing the part (a new version) or by \
                          the workshop's card changing and jeeta_design_recheck, never here. \
                          manual_checks_confirmed_by is the name of the person who made the \
                          manual checks: it closes those and nothing else; give it only when a \
                          person told you who made them. CONFLICT already_sent for a version \
                          that went already. Answers what jeeta_design_get does, with \
                          version.work_order {number, quantity, due_date, note, \
                          manual_approval, sent_by, sent_at}. [risk: WRITE]",
            permissions: &[Permission::DesignWork],
            schema: send_schema,
            run: send,
        },
    ]
}

fn key_schema() -> Value {
    json!({ "type": "string", "pattern": "^[a-z][a-z0-9-]{1,63}$", "description": "The part's key in the workspace: motor-braketi." })
}

fn text(max: usize, description: &str) -> Value {
    json!({ "type": "string", "maxLength": max, "description": description })
}

fn result(values: &[&str]) -> Value {
    json!({ "type": "string", "enum": values })
}

fn dimension_checks() -> Value {
    json!({
        "type": "array",
        "maxItems": 200,
        "description": "One row per dimension the request names.",
        "items": {
            "type": "object",
            "properties": {
                "code": { "type": "string", "minLength": 1, "maxLength": 16, "description": "Its code in the dimension table, unique in the version: D1." },
                "what": { "type": "string", "minLength": 1, "maxLength": 200 },
                "note": text(500, "A note."),
                "manual": { "type": "boolean", "description": "A check no tool can make: a person makes it. Its result is unchecked." },
                "wanted": text(200, "The wanted value as text: 80 mm ±0.2."),
                "measured": text(200, "The measured value as text."),
                "result": result(&["passed", "failed", "unchecked"]),
                "reason": text(500, "Why it failed or was not checked."),
            },
            "required": ["code", "what", "result"],
            "additionalProperties": false,
        },
    })
}

fn workshop_check() -> Value {
    json!({
        "type": "object",
        "properties": {
            "result": result(&["passed", "failed", "unchecked"]),
            "summary": text(500, "The outcome in a line."),
            "source": text(300, "Which knowledge of the workshop the part was compared with: the card's revision and date."),
            "items": {
                "type": "array",
                "maxItems": 200,
                "items": {
                    "type": "object",
                    "properties": {
                        "rule": { "type": "string", "minLength": 1, "maxLength": 200 },
                        "value": text(300, "The part's value."),
                        "limit": text(300, "The workshop's limit."),
                        "result": result(&["passed", "failed", "unchecked", "warning"]),
                        "source": text(200, "Where the limit comes from."),
                        "advice": text(500, "What would make it pass."),
                    },
                    "required": ["rule", "result"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["result"],
        "additionalProperties": false,
    })
}

fn lines(description: &str) -> Value {
    json!({ "type": "array", "maxItems": 50, "items": { "type": "string", "minLength": 1, "maxLength": 500 }, "description": description })
}

fn list_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
            "cursor": { "type": "string", "description": "The next_cursor of the page before." },
        },
        "additionalProperties": false,
    })
}

fn get_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "key": key_schema(),
            "version": { "type": "integer", "minimum": 1, "description": "The version to read; the latest when left out." },
        },
        "required": ["key"],
        "additionalProperties": false,
    })
}

fn save_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "key": key_schema(),
            "name": { "type": "string", "minLength": 1, "maxLength": 120, "description": "What people call the part." },
            "request": text(4000, "The request, in the engineer's words."),
            "process": { "type": "string", "enum": ["sheet", "cnc", "printing", "none"] },
            "material": text(120, "The material's name."),
            "note": text(500, "What changed, in a line."),
            "record": {
                "type": "object",
                "properties": {
                    "model_ref": text(200, "The model's name in your engine."),
                    "measurements": { "type": "object", "description": "What you measured. The page shows box_mm [x, y, z], mass_kg, holes {diameter in mm: count} and sheet {thickness_mm, bends, flat_mm [length, width]}; volume_mm3, area_mm2 and any other key are kept as they are." },
                    "dimension_checks": dimension_checks(),
                    "workshop_check": workshop_check(),
                    "changes": lines("What changed against the version before."),
                    "assumptions": lines("What you assumed instead of asking."),
                    "input": { "type": "object", "description": "What you need to check this version again without building another." },
                },
                "required": ["dimension_checks", "workshop_check"],
                "additionalProperties": false,
            },
        },
        "required": ["key", "name", "process", "record"],
        "additionalProperties": false,
    })
}

fn recheck_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "key": key_schema(),
            "dimension_checks": dimension_checks(),
            "workshop_check": workshop_check(),
            "measurements": { "type": "object", "description": "What you measured again, with the keys of jeeta_design_version_save; the version's measurements stay when left out." },
        },
        "required": ["key", "dimension_checks", "workshop_check"],
        "additionalProperties": false,
    })
}

fn file_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "key": key_schema(),
            "version": { "type": "integer", "minimum": 1, "description": "The part's latest version." },
            "role": { "type": "string", "enum": ["step", "glb", "image", "drawing", "flat_pattern", "source"] },
            "filename": { "type": "string", "minLength": 1, "maxLength": 255 },
            "content_base64": { "type": "string", "minLength": 1, "description": "The file's bytes as standard base64." },
        },
        "required": ["key", "version", "role", "filename", "content_base64"],
        "additionalProperties": false,
    })
}

fn send_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "key": key_schema(),
            "quantity": { "type": "integer", "minimum": 1, "maximum": 1_000_000 },
            "due_date": { "type": "string", "format": "date", "description": "YYYY-MM-DD." },
            "note": text(1000, "A note for the workshop."),
            "manual_checks_confirmed_by": { "type": "string", "minLength": 1, "maxLength": 120, "description": "The name of the person who made the manual checks." },
        },
        "required": ["key", "quantity"],
        "additionalProperties": false,
    })
}

/// A tool's arguments without their `key`, and the key: the use cases take the part's key apart
/// from their input, as the panel's routes take it from the path.
fn keyed(mut raw: Value) -> Result<(String, Value), AppError> {
    let missing = || AppError::validation("key is required", json!({ "field": "key" }));
    let key = raw
        .as_object_mut()
        .and_then(|o| o.remove("key"))
        .ok_or_else(missing)?;
    match key {
        Value::String(key) => Ok((key, raw)),
        _ => Err(missing()),
    }
}

fn list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&design::list(d, c, args(v)?).await?) })
}

fn get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (key, rest) = keyed(v)?;
        to_json(&design::get(d, c, &key, args(rest)?).await?)
    })
}

fn version_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (key, rest) = keyed(v)?;
        to_json(&design::version_save(d, c, &key, args(rest)?).await?)
    })
}

fn recheck<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (key, rest) = keyed(v)?;
        to_json(&design::recheck(d, c, &key, args(rest)?).await?)
    })
}

fn file_upload<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (key, rest) = keyed(v)?;
        to_json(&design::file_upload(d, c, &key, args(rest)?).await?)
    })
}

fn send<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (key, rest) = keyed(v)?;
        to_json(&design::send(d, c, &key, args(rest)?).await?)
    })
}

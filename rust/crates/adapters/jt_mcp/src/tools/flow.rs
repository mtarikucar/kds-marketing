//! `jeeta.flow.*`: the module graph (`jt_app::usecases::flow`). Every module declares the record
//! kinds it consumes and produces; the graph's edges follow from those declarations. An agent
//! that works one of the workspace's own modules reads the module's inbox, does the module's
//! work, puts down what it produced and marks what it used.

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::flow;
use jt_tenancy::Permission;
use schemars::{Schema, json_schema};
use serde_json::Value;

use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};

const KINDS: &str = "knowledge, trend, idea, olay, material, content_package, post, result, \
                     engagement, lead, person, sale, design, learning, brief";

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "flow.graph",
            description: "Read the module graph: every module of the workspace as a node {id, \
                          name, description, builtin, installed, required, consumes, produces \
                          (record kinds), agents (how many are assigned), ready, work (its \
                          pending work items), inputs: [{kind, waiting, from}]}, the edges \
                          between installed modules {from, to, kind, native (both builtin: \
                          their own path), waiting (records waiting on it; null when only the \
                          input's total is known)}, the loose ends {module, kind, side: input \
                          (nothing installed feeds it) or output (nothing installed takes it)} \
                          the record kinds {key, description} and the runners (connected MCP \
                          tools Jeeta calls with a module's inbox: {capability_id, name, \
                          runner}). An edge exists wherever an \
                          installed module produces a kind another consumes; nobody draws one. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: graph,
        },
        ToolDef {
            use_case: "flow.records",
            description: "List a module's records: view inbox (records of the kinds it consumes \
                          that other modules put down and it has not marked yet, the oldest \
                          first; a builtin module's inbox holds the workspace's own modules' \
                          records only), produced (what it put down, the newest first) or \
                          received (what it marked, with its receipt). limit 1 to 200, 50 when \
                          left out. Each record is {id, kind, producer, title, summary, link, \
                          data, inputs (the records it was made from), created_by, created_at}. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: records_schema,
            run: records,
        },
        ToolDef {
            use_case: "flow.emit",
            description: "Put down a record module_id produced, for every installed module that \
                          consumes its kind. kind must be among what the module produces (its \
                          blueprint's produces; record kinds: knowledge, trend, idea, olay, \
                          material, content_package, post, result, engagement, lead, person, \
                          sale, design, learning, brief). Give title (1 to 200 characters), summary, link (a \
                          panel path such as /posts or an https URL), data (an object of at \
                          most 32 KiB, the kind's own fields), inputs (the ids of the records \
                          you made it from, at most 100) and request_key (the same key answers \
                          the first put; another payload under it is CONFLICT). An agent \
                          assigned to other modules than this one is FORBIDDEN \
                          (module_not_assigned). Answers {record, created, consumers}. [risk: \
                          WRITE]",
            permissions: &[Permission::FlowWork],
            schema: emit_schema,
            run: emit,
        },
        ToolDef {
            use_case: "flow.ack",
            description: "Mark records of module_id's inbox (record_ids, 1 to 100) used (taken \
                          into its work) or skipped (looked at and passed), with an optional \
                          note: they wait for it no more. Each must be of a kind the module \
                          consumes and put down by another module. A record the module marked \
                          already keeps its first mark. Answers {marked, already}. [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: ack_schema,
            run: ack,
        },
        ToolDef {
            use_case: "flow.runner_set",
            description: "Set what Jeeta itself sends a connected MCP tool: capability_id is a \
                          tool_mcp capability (an https MCP endpoint and its token, connected \
                          by a person), module_id an installed module that consumes something; \
                          every few minutes each record waiting for that module is sent to the \
                          tool named tool with arguments (an object; a string that is exactly \
                          {{title}}, {{summary}}, {{kind}}, {{data}}, {{link}}, {{id}}, \
                          {{inputs}}, {{producer}}, {{created_at}} or {{record}} is replaced by \
                          that field of the record; left out: title, summary, kind and data), \
                          the record is marked used (answered) or skipped, and the answer is \
                          put down as the module's record of kind produces (one it produces; \
                          left out: nothing is put down). enabled false stops it. Only a \
                          person sets it: an agent's call is FORBIDDEN (person_only). [risk: \
                          WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: runner_schema,
            run: runner_set,
        },
        ToolDef {
            use_case: "flow.wire",
            description: "Take the link from module from to module to off the map (connected \
                          false: nothing flows between them along the shared records after; a \
                          builtin module's own path that its code takes is refused, reason \
                          builtin_path) or put one on (connected true: a link taken off comes \
                          back; between modules that share no kind, kind names what it carries \
                          and is added to the declaration of the workspace's own module at one \
                          end; two builtin modules are refused, reason builtin_kinds). Answers \
                          the map as flow.graph does. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: wire_schema,
            run: wire,
        },
    ]
}

fn module_id() -> Value {
    serde_json::json!({ "type": "string", "pattern": "^[a-z][a-z0-9_-]{1,63}$" })
}

fn records_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "view": { "type": "string", "enum": ["inbox", "produced", "received"] },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "required": ["module_id", "view"],
        "additionalProperties": false,
    })
}

fn emit_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "kind": { "type": "string", "description": KINDS },
            "title": { "type": "string", "minLength": 1, "maxLength": 200 },
            "summary": { "type": "string", "maxLength": 4000 },
            "link": { "type": "string", "maxLength": 2000 },
            "data": { "type": "object" },
            "inputs": { "type": "array", "items": { "type": "string", "format": "uuid" }, "maxItems": 100 },
            "request_key": { "type": "string", "minLength": 1, "maxLength": 200 },
        },
        "required": ["module_id", "kind", "title", "request_key"],
        "additionalProperties": false,
    })
}

fn ack_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "record_ids": { "type": "array", "items": { "type": "string", "format": "uuid" }, "minItems": 1, "maxItems": 100 },
            "outcome": { "type": "string", "enum": ["used", "skipped"] },
            "note": { "type": "string", "maxLength": 500 },
        },
        "required": ["module_id", "record_ids", "outcome"],
        "additionalProperties": false,
    })
}

fn runner_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "capability_id": { "type": "string", "format": "uuid" },
            "module_id": module_id(),
            "enabled": { "type": "boolean" },
            "tool": { "type": "string", "minLength": 1, "maxLength": 128 },
            "arguments": { "type": "object" },
            "produces": { "type": "string", "description": KINDS },
        },
        "required": ["capability_id", "module_id", "enabled", "tool"],
        "additionalProperties": false,
    })
}

fn wire_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "from": module_id(),
            "to": module_id(),
            "connected": { "type": "boolean" },
            "kind": { "type": "string", "description": KINDS },
        },
        "required": ["from", "to", "connected"],
        "additionalProperties": false,
    })
}

fn wire<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow::wire(d, c, args(v)?).await?) })
}

fn graph<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&flow::graph(d, c).await?)
    })
}
fn records<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow::records(d, c, args(v)?).await?) })
}
fn emit<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow::emit(d, c, args(v)?).await?) })
}
fn runner_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&jt_app::usecases::flow_run::runner_set(d, c, args(v)?).await?) })
}
fn ack<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow::ack(d, c, args(v)?).await?) })
}

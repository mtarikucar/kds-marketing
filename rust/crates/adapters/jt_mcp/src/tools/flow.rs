//! `jeeta_flow_*`: the module graph (`jt_app::usecases::flow`). Every module declares the record
//! kinds it consumes and produces; the graph's edges follow from those declarations. An agent
//! that works one of the workspace's own modules reads the module's inbox, does the module's
//! work, puts down what it produced and marks what it used.

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::{flow, topics};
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
                          the record kinds, which are the topics modules write to and listen \
                          to {key, type, label, description, fields} and the runners (connected MCP \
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
                          records and what was given to it directly, producer given-<module>), produced (what it put down, the newest first), \
                          received (what it marked, with its receipt) or arrived (what came in \
                          along its connections in the last 14 days, marked or not, the newest \
                          first). limit 1 to 200, 50 when \
                          left out. Left module_id out: your own records, as an agent on \
                          topics with no module (view inbox: what waits for you on the topics \
                          you listen to; topic keeps to one of them). Each record is {id, kind, producer, title, summary, link, \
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
                          (module_not_assigned). With module_id left out you write to the topic \
                          kind yourself, no module needed: your box on the map gets that \
                          output, and whoever listens to the topic takes it (taken_off: a \
                          person took that output off, ask them). Answers {record, created, \
                          consumers}. [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: emit_schema,
            run: emit,
        },
        ToolDef {
            use_case: "flow.give",
            description: "Give module_id an input directly, with no other module producing it: a \
                          record of a kind the module consumes (its blueprint's consumes) that \
                          you or the person have in hand, such as a result, a sale, a lead, an \
                          idea or a brief. Only that module gets it: it waits in its inbox and \
                          is read and marked like any other. Fields as in jeeta_flow_emit: \
                          title, summary, link, data (the kind's own fields), inputs and \
                          request_key. Works whether or not anything is linked to the module. \
                          Answers {record, created, consumers}. [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: give_schema,
            run: give,
        },
        ToolDef {
            use_case: "flow.ack",
            description: "Mark records of module_id's inbox (record_ids, 1 to 100) used (taken \
                          into its work) or skipped (looked at and passed), with an optional \
                          note: they wait for it no more. Each must be of a kind the module \
                          consumes and put down by another module. module_id left out: your \
                          own inbox, for the topics you listen to yourself. A record the module marked \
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
                          left out: nothing is put down). module_id src-<capability id> lets \
                          the tool stand on topics by itself, with no module: open its inputs \
                          and outputs with jeeta_flow_port_set first. enabled false stops it. Only a \
                          person sets it: an agent's call is FORBIDDEN (person_only). [risk: \
                          WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: runner_schema,
            run: runner_set,
        },
        ToolDef {
            use_case: "flow.wire",
            description: "Take the link from module from to module to off the map (connected \
                          false: nothing flows between them after, a builtin module's own \
                          work included) or put one on (connected true: a link taken off comes \
                          back; between modules that share no kind, kind names what from \
                          makes and to takes from now on, whatever to is). To let a module \
                          hear whoever writes to a topic, use jeeta_flow_port_set instead. From \
                          src:<capability id> attaches a source to the module (or, with seat \
                          true, puts it in the module's worker place); from agent:<key id> \
                          seats an agent there, so the module's work is its. Answers the map as \
                          flow.graph does. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: wire_schema,
            run: wire,
        },
        ToolDef {
            use_case: "flow.port_set",
            description: "Add an input or an output to any installed module, builtin or the \
                          workspace's own, or take one off (connected false). With module_id \
                          left out it is your own: you listen to a topic or write to it with \
                          no module, then read jeeta_flow_records and mark with \
                          jeeta_flow_ack, module_id left out too. module_id may also be \
                          agent-<key id> or src-<capability id>, another agent or source. Modules do not \
                          know each other: a module writes to a topic (side output) or listens \
                          to one (side input), and whoever writes to a topic reaches whoever \
                          listens to it. topic is one of the kinds jeeta_flow_graph lists; \
                          open a new one first with jeeta_flow_topic_save. A new input takes \
                          what is written from now on; waiting true takes what waits on the \
                          topic already too. A record of a type a builtin module knows becomes \
                          its own work with its own checks; any other waits for whoever sits \
                          in the module. What a builtin module's own work reads or writes is \
                          not taken off here (builtin_port): take one line off with \
                          jeeta_flow_wire. Answers the map as flow.graph does (a node's \
                          added_inputs and added_outputs are what can be taken off). [risk: \
                          WRITE]",
            permissions: &[Permission::CapabilitiesManage, Permission::FlowWork],
            schema: port_schema,
            run: port_set,
        },
        ToolDef {
            use_case: "flow.topic_save",
            description: "Open a topic modules may write to and listen to, or define what is \
                          written to it. Every type has a default topic of its own name; to \
                          keep records of one type apart (raw leads, checked leads) open \
                          another topic with type naming a type there is. For a new type leave \
                          type out and give fields: [{name, type: text, number, boolean, date, \
                          list, object or any, required, about}]. A type changes only by \
                          addition: give all its fields with the new ones added, optional \
                          (breaks_type says what is wrong). label is what people read. Jeeta's \
                          own types and topics are not changed. Then connect modules with \
                          jeeta_flow_port_set. Answers the map as flow.graph does; its kinds \
                          list every topic with its type and fields. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: topic_schema,
            run: topic_save,
        },
        ToolDef {
            use_case: "flow.module_context",
            description: "Read everything attached to module module_id on the map, before \
                          working it: {module {id, name, description (its job), brief (the \
                          person's words for whoever works it), goal {text, measure, target} \
                          (what it must achieve here and the number it is judged by), owner \
                          {user_id, name} (the member who answers for its work, yours \
                          included), links [{title, url}] (documents that say how the job is \
                          done here); the last three only when the person set them}, sources [{capability_id, \
                          name, kind_key, key_detail, reach (connector: Jeeta reaches it; \
                          agent: you hold it yourself), status, description (what the person \
                          wrote: what it is for and how to use it), attached_by (person: \
                          linked on the map; module: its own requirement), callable (use it \
                          with jeeta_flow_source_call), tools (a callable source's tools as it \
                          lists them now: name, description, inputSchema), tools_error}], \
                          inputs [{kind, waiting, from}] (records other modules pass in: \
                          jeeta_flow_records view inbox), outputs [{kind, to}], how}. The \
                          person decides on the map what a module uses: work it with these \
                          sources only; a source not listed is not attached (taken off or never \
                          linked) and is not used for this module. tools false leaves the live \
                          tool lists out. An agent assigned to other modules only is FORBIDDEN \
                          (module_not_assigned). [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: context_schema,
            run: module_context,
        },
        ToolDef {
            use_case: "flow.source_call",
            description: "Call tool (one its jeeta_flow_module_context entry lists) of a \
                          callable source capability_id attached to module module_id, with \
                          arguments (an object, at most 64 KiB, as the tool's inputSchema \
                          says). Jeeta calls it once with the source's own credentials, never \
                          shown, and answers {capability_id, tool, is_error (the tool's own \
                          error, in result), result (content, structuredContent as the source \
                          gave them)}. Refused FORBIDDEN not_attached when the source is not \
                          attached to the module on the map now (a person took it off: stop \
                          using it), not_callable when Jeeta does not reach it over MCP; \
                          CONFLICT rejected when the source refused the call; \
                          UPSTREAM_UNAVAILABLE (auth, unavailable, unknown, timeout) when it \
                          could not answer: an unknown outcome may have acted, do not repeat \
                          a call that changes something. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: source_call_schema,
            run: source_call,
        },
    ]
}

fn context_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "tools": { "type": "boolean" },
        },
        "required": ["module_id"],
        "additionalProperties": false,
    })
}

fn source_call_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "capability_id": { "type": "string", "format": "uuid" },
            "tool": { "type": "string", "minLength": 1, "maxLength": 128 },
            "arguments": { "type": "object" },
        },
        "required": ["module_id", "capability_id", "tool"],
        "additionalProperties": false,
    })
}

fn module_context<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        to_json(&jt_app::usecases::flow_context::module_context(d, c, args(v)?).await?)
    })
}

fn source_call<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(
        async move { to_json(&jt_app::usecases::flow_context::source_call(d, c, args(v)?).await?) },
    )
}

fn module_id() -> Value {
    serde_json::json!({ "type": "string", "pattern": "^[a-z][a-z0-9_-]{1,63}$" })
}

fn records_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "view": { "type": "string", "enum": ["inbox", "produced", "received", "arrived"] },
            "topic": topic_name("of the inbox, one topic only"),
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "required": ["view"],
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
        "required": ["kind", "title", "request_key"],
        "additionalProperties": false,
    })
}

fn give_schema() -> Schema {
    let mut schema = emit_schema();
    schema.insert(
        "required".into(),
        serde_json::json!(["module_id", "kind", "title", "request_key"]),
    );
    schema
}

fn ack_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "topic": { "type": "string", "description": "the topic the records are on; left out, any the module takes" },
            "record_ids": { "type": "array", "items": { "type": "string", "format": "uuid" }, "minItems": 1, "maxItems": 100 },
            "outcome": { "type": "string", "enum": ["used", "skipped"] },
            "note": { "type": "string", "maxLength": 500 },
        },
        "required": ["record_ids", "outcome"],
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
            "from": { "type": "string", "minLength": 2, "maxLength": 100,
                       "description": "a module id, src:<capability id> (a source) or agent:<key id> (an agent); with a dash (agent-<key id>, src-<capability id>) its own line on a topic, with no module" },
            "to": module_id(),
            "connected": { "type": "boolean" },
            "kind": { "type": "string", "description": KINDS },
            "seat": { "type": "boolean", "description": "with from src:<id>: put the source in the module's worker place instead of attaching it" },
        },
        "required": ["from", "to", "connected"],
        "additionalProperties": false,
    })
}

fn topic_name(about: &str) -> Value {
    serde_json::json!({ "type": "string", "pattern": "^[a-z][a-z_]{1,31}$", "description": about })
}

fn port_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_id": module_id(),
            "topic": topic_name("a kind jeeta_flow_graph lists"),
            "side": { "type": "string", "enum": ["input", "output"] },
            "connected": { "type": "boolean" },
            "waiting": { "type": "boolean", "description": "for a new input: take what waits on the topic already too" },
        },
        "required": ["topic", "side", "connected"],
        "additionalProperties": false,
    })
}

fn topic_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "topic": topic_name("the topic's name"),
            "type": topic_name("the type it carries; left out: the type of the topic's own name"),
            "label": { "type": "string", "maxLength": 60 },
            "description": { "type": "string", "maxLength": 500 },
            "fields": {
                "type": "array", "minItems": 1, "maxItems": 40,
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "pattern": "^[a-z][a-z0-9_]{0,39}$" },
                        "type": { "type": "string", "enum": ["text", "number", "boolean", "date", "list", "object", "any"] },
                        "required": { "type": "boolean" },
                        "about": { "type": "string", "maxLength": 200 },
                    },
                    "required": ["name", "type"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["topic"],
        "additionalProperties": false,
    })
}

fn port_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&topics::port_set(d, c, args(v)?).await?) })
}

fn topic_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&topics::topic_save(d, c, args(v)?).await?) })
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
fn give<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow::give(d, c, args(v)?).await?) })
}
fn runner_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&jt_app::usecases::flow_run::runner_set(d, c, args(v)?).await?) })
}
fn ack<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow::ack(d, c, args(v)?).await?) })
}

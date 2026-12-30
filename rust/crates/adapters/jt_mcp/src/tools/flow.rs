//! `jeeta_flow_*`: the module graph (`jt_app::usecases::flow`). Every module declares the record
//! kinds it consumes and produces; the graph's edges follow from those declarations. An agent
//! that works one of the workspace's own modules reads the module's inbox, does the module's
//! work, puts down what it produced and marks what it used.

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::{flow, flow_live, flow_pieces, flow_views, services, topics};
use jt_tenancy::Permission;
use schemars::{Schema, json_schema};
use serde_json::Value;

use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};

const KINDS: &str = "knowledge, trend, idea, olay, material, content_package, post, result, \
                     engagement, lead, person, sale, order, design, learning, brief, reply";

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
                          runner}). workers says who works the modules: {id, kind, name, \
                          last_seen_at, feeds, seats, worked: [{module, at}] (when it last \
                          worked in each, of the last 7 days)}. A node's waits says what \
                          waits in it, {who, unit, count}: who is person (theirs to do), agent \
                          (an agent takes it) or list (a stock nobody has to work off); an edge's moved how many records its producer \
                          made in the last 7 days; a module's last record is in \
                          jeeta_flow_records. An edge exists wherever an \
                          installed module produces a kind another consumes; nobody draws one. \
                          A node's connection is what its accounts bring and carry, by topic; a \
                          source's stands say what it is to each module (connection: the module \
                          acts through it; source: it feeds or takes topic; worker). \
                          views: the lines of work alone, {name, module_ids, saved} \
                          (jeeta_flow_view_save). [risk: READ]",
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
                          sale, order, design, learning, brief, reply). Give title (1 to 200 characters), summary, link (a \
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
                          src:<capability id> puts a source on one of the module's topics \
                          (kind, one it takes; with side output, one it gives; no kind: where \
                          its need is), and named again with another kind moves it there; with \
                          seat true it goes in the module's worker place; from agent:<key id> \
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
            use_case: "flow.pieces",
            description: "List the pieces passing through the map: each idea, lead, file or \
                          order with its way from module to module, the newest first, over the last 7 \
                          days. module_ids keeps to the pieces that are in those modules (a \
                          view's modules follow one line of work); record_id answers the one \
                          piece that record belongs to, however old; limit 1 to 50, 12 when \
                          left out. Each piece is {id (its last record), kind, title, link, \
                          module_id (where it is now), since, steps [{record_id, module_id, \
                          kind, title, link, at}] (its way until now, the oldest first), \
                          used_by (the modules that used its last record), next \
                          [{module_id, waits}] (who has not taken it: waits true when it stands \
                          in that module's inbox; empty where the way ends)}. The way is read \
                          from inputs: name in jeeta_flow_emit what you made a record from. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: pieces_schema,
            run: pieces,
        },
        ToolDef {
            use_case: "flow.live",
            description: "Follow the flow as it runs, like listening to topics: call it again \
                          for what is new. topics [{topic, writers [{module_id, written (last 7 \
                          days)}], listeners [{module_id, waiting}], last_at, last_hour, \
                          last_days, waiting}], the one written to last first; events [{at, \
                          happened: written, given, used or skipped, topic, record_id, title, \
                          link, module_id (who did it), from (who wrote what was taken), \
                          note}], the newest first, over 7 days; agents [{agent, name, \
                          module_id, calls, last_at}] at work in the last hour; jobs, the open \
                          ones and those that ended in the last hour, as jeeta_flow_jobs shows them. topic keeps to one topic and \
                          what passes on it, module_id to one module's topics, events, agents \
                          and jobs; limit is of events: 1 to 200, 50 when left out. [risk: \
                          READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: live_schema,
            run: live,
        },
        ToolDef {
            use_case: "flow.view_save",
            description: "Keep a view of the map: a name and the installed modules in it, so \
                          that people see one line of work alone, the same on every device. A \
                          name not kept yet opens a new view (module_ids needed); for one there \
                          is, module_ids replaces its modules and new_name renames it; remove \
                          true takes it away and leaves the modules as they are. Answers the map \
                          as flow.graph does; its views list the saved ones and those found from \
                          what really passed between modules (saved false: keep one by saving \
                          its modules under a name). [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: view_schema,
            run: view_save,
        },
        ToolDef {
            use_case: "flow.service_save",
            description: "Open a service: a name others ask without knowing who answers. request \
                          and response name types of the map's kinds (define a new one with \
                          jeeta_flow_topic_save first). long true makes it a job that reports \
                          progress and can be called off; timeout_s (10 to 604800, 900 when left \
                          out) is how long a call waits for its answer, a long one for its next \
                          sign of progress. For a service there is, label, description, long and \
                          timeout_s change and its types stay. remove true takes it away \
                          (open_calls: calls are open). Then name who answers with \
                          jeeta_flow_service_provide. Answers the service. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: service_schema,
            run: service_save,
        },
        ToolDef {
            use_case: "flow.service_provide",
            description: "Name who answers a service from now on, whoever did before; whoever \
                          asks does not notice, and calls nobody took yet go to the new one. \
                          provider is a module's id (whoever works it answers), agent-<key id>, \
                          or src-<capability id>, a connected tool_mcp tool Jeeta calls itself: \
                          then tool names its tool, the request is its arguments and its \
                          structured content the answer, and a person decides it \
                          (human_required: ask them, then jeeta_panel_do with this tool's name \
                          and their answer). Left out: you yourself, when nobody answers it. \
                          connected false lets it go. jeeta_flow_graph lists the services with \
                          their providers. Answers the service. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: provide_schema,
            run: service_provide,
        },
        ToolDef {
            use_case: "flow.service_ask",
            description: "Ask a service: request is an object of its request type (jeeta_flow_graph \
                          lists the services and the types' fields), request_key makes the same \
                          question one call. module_id asks as a module you work. Waits up to \
                          wait_s seconds (0 to 25; 20 when left out, 0 for a long job) and \
                          answers the call {id, state, progress, note, response, expires_at}: \
                          state done brings response; asked or accepted: read it again with \
                          jeeta_flow_jobs (call_id, wait_s); refused, failed, timed_out and \
                          cancelled say why in note (for a connected tool tool_unreachable, \
                          tool_disconnected, tool_refused, tool_error, tool_answer_unfit, \
                          tool_no_answer or its own words). CONFLICT no_provider: nobody answers it \
                          now. [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: ask_schema,
            run: service_ask,
        },
        ToolDef {
            use_case: "flow.service_answer",
            description: "Say what becomes of a call that waits for you (jeeta_flow_jobs, view \
                          for_me): accepted (you work on it; nobody else can take it after), \
                          progress (0 to 100 with a note; gives a long job its time again), done \
                          with response in the service's response type, refused or failed with a \
                          note that says why, or stopped once a call in state cancelling is \
                          stopped. When progress answers state cancelling the asker called it \
                          off: stop and spend nothing more. CONFLICT timed_out or closed: it is \
                          over. [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: answer_schema,
            run: service_answer,
        },
        ToolDef {
            use_case: "flow.jobs",
            description: "List the workspace's jobs, the newest first, all in one shape: the \
                          services' calls, the research tasks asked for by hand and the material \
                          productions {id, source: service, research or production, service, \
                          title, state: asked, accepted, cancelling, done, refused, failed, \
                          cancelled or timed_out, progress, note, asker, provider, request, \
                          response, asked_at, updated_at, expires_at, can_cancel}. provider null \
                          on a call that is asked: nobody is there to answer it now. view all, \
                          asked (the calls you made, for yourself or a module you work) or for_me (the open calls you may take or \
                          work on); service and open narrow it; limit 1 to 200, 50 when left \
                          out. call_id reads one call, waiting up to wait_s seconds (0 to 25) for \
                          its end. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: jobs_schema,
            run: jobs,
        },
        ToolDef {
            use_case: "flow.job_cancel",
            description: "Call a job off: id and source as jeeta_flow_jobs lists them (source \
                          left out: a service's call). A call nobody took is cancelled at once; \
                          one somebody works on is cancelling until they say they stopped, and \
                          their calls to connected sources and their asks are refused until \
                          then (called_off). A research task is closed as canceled, a material \
                          production loses its claim; the agent that worked on one says it \
                          stopped by calling it off itself. \
                          Another's call needs capabilities.manage. Answers the job. [risk: \
                          WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: cancel_schema,
            run: job_cancel,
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
                          linked on the map; module: its own requirement), role (connection, \
                          source or worker), topic and side (where a source stands), callable (use it \
                          with jeeta_flow_source_call), tools (a callable source's tools as it \
                          lists them now: name, description, inputSchema), tools_error}], \
                          connection {brings, carries} (what the module's accounts bring it and \
                          carry for it, by topic), \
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
            "side": { "type": "string", "enum": ["input", "output"], "description": "with from src:<id> and kind: the source feeds that topic of the module (input, the default) or takes it (output)" },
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

fn pieces_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "module_ids": { "type": "array", "items": module_id() },
            "record_id": { "type": "string", "format": "uuid" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 50 },
        },
        "additionalProperties": false,
    })
}

fn live_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "topic": { "type": "string", "pattern": "^[a-z][a-z_]{1,31}$" },
            "module_id": module_id(),
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "additionalProperties": false,
    })
}

fn view_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": 60 },
            "new_name": { "type": "string", "minLength": 1, "maxLength": 60 },
            "module_ids": { "type": "array", "minItems": 1, "items": module_id() },
            "remove": { "type": "boolean" },
        },
        "required": ["name"],
        "additionalProperties": false,
    })
}

fn service_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "service": topic_name("the service's name"),
            "label": { "type": "string", "maxLength": 60 },
            "description": { "type": "string", "maxLength": 500 },
            "request": topic_name("the type of what is asked"),
            "response": topic_name("the type of the answer"),
            "long": { "type": "boolean" },
            "timeout_s": { "type": "integer", "minimum": 10, "maximum": 604800 },
            "remove": { "type": "boolean" },
        },
        "required": ["service"],
        "additionalProperties": false,
    })
}

fn provide_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "service": topic_name("the service's name"),
            "provider": { "type": "string", "maxLength": 64 },
            "tool": { "type": "string", "maxLength": 128 },
            "connected": { "type": "boolean" },
        },
        "required": ["service", "connected"],
        "additionalProperties": false,
    })
}

fn wait_s() -> Schema {
    json_schema!({ "type": "integer", "minimum": 0, "maximum": 25 })
}

fn ask_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "service": topic_name("the service's name"),
            "request": { "type": "object" },
            "request_key": { "type": "string", "minLength": 1, "maxLength": 200 },
            "module_id": module_id(),
            "wait_s": wait_s(),
        },
        "required": ["service", "request_key"],
        "additionalProperties": false,
    })
}

fn answer_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "said": { "type": "string", "enum": ["accepted", "progress", "done", "refused", "failed", "stopped"] },
            "progress": { "type": "integer", "minimum": 0, "maximum": 100 },
            "note": { "type": "string", "maxLength": 500 },
            "response": { "type": "object" },
        },
        "required": ["call_id", "said"],
        "additionalProperties": false,
    })
}

fn jobs_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "wait_s": wait_s(),
            "view": { "type": "string", "enum": ["all", "asked", "for_me"] },
            "service": topic_name("only this service's calls"),
            "open": { "type": "boolean" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "additionalProperties": false,
    })
}

fn cancel_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "format": "uuid" },
            "source": { "type": "string", "enum": ["service", "research", "production"] },
        },
        "required": ["id"],
        "additionalProperties": false,
    })
}

fn service_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&services::service_save(d, c, args(v)?).await?) })
}

fn service_provide<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&services::service_provide(d, c, args(v)?).await?) })
}

fn service_ask<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&services::service_ask(d, c, args(v)?).await?) })
}

fn service_answer<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&services::service_answer(d, c, args(v)?).await?) })
}

fn jobs<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&services::jobs(d, c, args(v)?).await?) })
}

fn job_cancel<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&services::job_cancel(d, c, args(v)?).await?) })
}

fn port_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&topics::port_set(d, c, args(v)?).await?) })
}

fn live<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow_live::live(d, c, args(v)?).await?) })
}
fn pieces<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow_pieces::pieces(d, c, args(v)?).await?) })
}
fn view_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&flow_views::view_save(d, c, args(v)?).await?) })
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

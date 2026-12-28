//! The operations director in the server ([`jt_director`]): its tools beside Jeeta's own on the
//! MCP endpoint, its routes beside the panel's, and its clock. Nothing of it exists unless
//! `JEETA_DIRECTOR_DIR` names a directory.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use axum::extract::Extension;
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use jt_app::catalog::{GateMode, Risk, StatusExemption, UseCase};
use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_director::attend::Wait;
use jt_director::room::Step;
use jt_director::{Director, Idea, Jeeta, Proposal, Reach};
use jt_mcp::McpState;
use jt_mcp::registry::{ToolRun, ToolSpec};
use jt_panel_http::{ApiError, ApiJson, ApiPath, ApiQuery, AppState, WorkspaceCtx};
use jt_tenancy::Permission;
use schemars::Schema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::elsewhere::Elsewhere;

const TICK: Duration = Duration::from_secs(60);

/// A tool's body is a plain function, so the one director of the process stands here.
static DIRECTOR: OnceLock<Director> = OnceLock::new();

/// Jeeta's own tools for the modules' code: the ones that read and the ones that write. What
/// spends money or cannot be undone stays with people, and the director's own stay with agents.
/// Beside them the business's other systems, only to be read.
struct Tools(McpState, Elsewhere);

#[async_trait]
impl Jeeta for Tools {
    fn reach(&self, tool: &str) -> Option<Reach> {
        if self.1.of(tool).is_some() {
            return Some(Reach::Read);
        }
        match self.0.risk(tool)? {
            Risk::Read => Some(Reach::Read),
            Risk::Write => Some(Reach::Write),
            Risk::Spend | Risk::Destructive => None,
        }
    }
    async fn call(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Value, AppError> {
        if let Some((system, tool)) = self.1.of(tool) {
            return self.1.call(ctx.workspace_id, system, tool, args).await;
        }
        self.0.run_as(ctx, tool, args).await
    }
    async fn others(&self, ctx: &Ctx) -> Vec<Value> {
        self.1.list(ctx.workspace_id).await
    }
    fn other_names(&self) -> Vec<String> {
        self.1.names()
    }
}

/// The MCP state with the director's tools, and the director's routes for the panel's router.
pub fn add(
    dir: &Path,
    mcp: McpState,
    panel: AppState,
    local: bool,
    others: Elsewhere,
) -> (McpState, Router) {
    let director = Director::new(
        dir.to_owned(),
        panel.deps.clone(),
        Arc::new(Tools(mcp.clone(), others)),
    );
    let director = DIRECTOR.get_or_init(|| director).clone();
    tokio::spawn(clock(director.clone()));
    let routes = Router::new()
        .route("/api/director", get(page))
        .route("/api/director/modules", get(modules))
        .route("/api/director/screen", get(screen))
        .route("/api/director/run", post(run))
        .route("/api/director/talk", post(talk))
        .route("/api/director/seen", post(seen))
        .route("/api/director/requests/{id}", post(decide))
        .route("/api/director/versions/{n}/undo", post(undo))
        .layer(Extension(director))
        .layer(Extension(Local(local)))
        .layer(middleware::from_fn(
            jt_panel_http::csrf::require_requested_with,
        ))
        .with_state(panel);
    (mcp.with_tools(TOOLS.iter().map(Tool::spec)), routes)
}

async fn clock(director: Director) {
    let mut every = tokio::time::interval(TICK);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        for ws in director.workspaces() {
            if let Err(e) = director.tick(ws).await {
                tracing::warn!(workspace_id = %ws, code = e.code.as_str(), "the director's turn failed");
            }
        }
    }
}

// ---- the panel ----

#[derive(Clone, Copy)]
struct Local(bool);
type Me = Extension<Director>;
type Out = Result<Json<Value>, ApiError>;

async fn page(Extension(d): Me, WorkspaceCtx(ctx): WorkspaceCtx) -> Out {
    Ok(Json(d.page(&ctx).await?))
}
/// Also what tells the panel that there is a director here, and whether this is a copy.
async fn modules(
    Extension(d): Me,
    Extension(Local(local)): Extension<Local>,
    WorkspaceCtx(ctx): WorkspaceCtx,
) -> Out {
    Ok(Json(
        json!({ "local": local, "modules": d.modules(&ctx).await?, "gone": d.gone(&ctx).await? }),
    ))
}
#[derive(Deserialize)]
struct ScreenAsk {
    module: String,
    name: String,
    preview: Option<i64>,
}
async fn screen(
    Extension(d): Me,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiQuery(q): ApiQuery<ScreenAsk>,
) -> Out {
    Ok(Json(d.screen(&ctx, q.preview, q.module, q.name).await?))
}
#[derive(Deserialize)]
struct RunAsk {
    module: String,
    name: String,
    #[serde(default)]
    input: Option<Value>,
    #[serde(default)]
    preview: Option<i64>,
}
async fn run(
    Extension(d): Me,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(q): ApiJson<RunAsk>,
) -> Out {
    let input = q.input.unwrap_or_else(|| json!({}));
    Ok(Json(d.run(&ctx, q.preview, q.module, q.name, input).await?))
}
#[derive(Deserialize)]
struct TalkAsk {
    text: String,
}
async fn talk(
    Extension(d): Me,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiJson(q): ApiJson<TalkAsk>,
) -> Out {
    d.write(&ctx, q.text).await?;
    Ok(Json(json!({})))
}
async fn seen(Extension(d): Me, WorkspaceCtx(ctx): WorkspaceCtx) -> Out {
    d.seen(&ctx).await?;
    Ok(Json(json!({})))
}
#[derive(Deserialize)]
struct Answer {
    yes: bool,
    #[serde(default)]
    why: String,
}
async fn decide(
    Extension(d): Me,
    WorkspaceCtx(ctx): WorkspaceCtx,
    ApiPath(id): ApiPath<i64>,
    ApiJson(a): ApiJson<Answer>,
) -> Out {
    Ok(Json(d.decide(&ctx, id, a.yes, a.why).await?))
}
async fn undo(Extension(d): Me, WorkspaceCtx(ctx): WorkspaceCtx, ApiPath(n): ApiPath<i64>) -> Out {
    Ok(Json(d.undo(&ctx, n).await?))
}

// ---- the agent ----

struct Tool {
    use_case: UseCase,
    description: &'static str,
    /// The arguments' properties and the names of those required.
    input: fn() -> (Value, Value),
    permission: &'static [Permission],
    run: ToolRun,
}

impl Tool {
    fn spec(&'static self) -> (ToolSpec, &'static UseCase) {
        let (properties, required) = (self.input)();
        let schema = json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false});
        let spec = ToolSpec {
            name: self
                .use_case
                .mcp_tool
                .expect("the director's tools are tools"),
            use_case: self.use_case.id,
            description: self.description,
            input_schema: Schema::try_from(schema).expect("an object is a schema"),
            risk: self.use_case.risk,
            permissions: self.permission,
            run: self.run,
        };
        (spec, &self.use_case)
    }
}

const fn row(id: &'static str, tool: &'static str, risk: Risk) -> UseCase {
    UseCase {
        id,
        gate: GateMode::Exempt,
        mcp_tool: Some(tool),
        panel_route: None,
        panel_only: false,
        mcp_only: true,
        status_exemption: StatusExemption::Never,
        risk,
    }
}

const MANAGE: &[Permission] = &[Permission::CapabilitiesManage];
const READ: &[Permission] = &[Permission::WorkspaceRead];

static TOOLS: &[Tool] = &[
    Tool {
        use_case: row("director.start", "jeeta_director_start", Risk::Read),
        description: "Begin as this workspace's operations director (operasyon direktörü), or whenever the person wants \
                      Jeeta itself to change: a new screen, a module of their own, a step done by itself. Answers how the business \
                      runs (map), what was learned about it before, what was noticed or asked for, what waits for the owner and \
                      what they decided. jeeta_director_guide says how it is done: read it next. [risk: READ]",
        input: || (json!({}), json!([])),
        permission: MANAGE,
        run: |_, ctx, _| Box::pin(async move { me()?.start(ctx).await }),
    },
    Tool {
        use_case: row("director.guide", "jeeta_director_guide", Risk::Read),
        description: "How the operations director works: the guide, the business's other systems and their tools, Jeeta's modules \
                      and the workspace's own. Read it once before anything is proposed or written. [risk: READ]",
        input: || (json!({"from": from()}), json!([])),
        permission: MANAGE,
        run: |_, ctx, args| Box::pin(async move { Ok(part(me()?.guide(ctx).await?, &args)) }),
    },
    Tool {
        use_case: row("director.learned", "jeeta_director_learned", Risk::Read),
        description: "Read one topic of what was learned about the business, whose text jeeta_director_start left out. [risk: READ]",
        input: || (json!({"topic": {"type": "string"}}), json!(["topic"])),
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move { me()?.learned(ctx, field(&args, "topic")?).await })
        },
    },
    Tool {
        use_case: row("director.looked", "jeeta_director_looked", Risk::Write),
        description: "Keep what a second look found wrong with a waiting proposal, for the owner to read on it; empty when it found \
                      nothing. [risk: WRITE]",
        input: || {
            (
                json!({"proposal": {"type": "integer"}, "faults": {"type": "string"}}),
                json!(["proposal", "faults"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                let id = args["proposal"].as_i64().unwrap_or_default();
                me()?.looked(ctx, id, field(&args, "faults")?).await?;
                Ok(json!({}))
            })
        },
    },
    Tool {
        use_case: row(
            "director.module_read",
            "jeeta_director_module_read",
            Risk::Read,
        ),
        description: "Read the code and the tests of one of the workspace's own modules, before changing it; with `proposal`, \
                      of the module that proposal would bring, also one that was taken back. [risk: READ]",
        input: || {
            (
                json!({"module": {"type": "string"}, "proposal": {"type": "integer"}, "from": from()}),
                json!(["module"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                let read = me()?
                    .read(ctx, field(&args, "module")?, args["proposal"].as_i64())
                    .await?;
                Ok(part(read, &args))
            })
        },
    },
    Tool {
        use_case: row("director.propose", "jeeta_director_propose", Risk::Write),
        description: "Propose a module, a change to one, or (without code) closing one. It is tried on a copy first: when every \
                      step holds it waits for the owner's yes in the panel, otherwise the answer says what did not hold. Nothing \
                      changes until the owner agrees. Read jeeta_director_guide first. [risk: WRITE]",
        input: || {
            (
                json!({
                    "module": {"type": "string", "description": "Its id: lower case letters, digits, - and _"},
                    "code": {"type": "string", "description": "The whole module as one JavaScript file; left out to close the module"},
                    "tests": {"type": "string", "description": "Its tests as one JavaScript file"},
                    "reason": {"type": "string", "maxLength": 400, "description": "For the owner, in plain Turkish: what happens today and what gets better; at most 400 letters"},
                    "findings": {"type": "array", "items": {"type": "integer"}, "description": "The ids of the findings it answers"},
                    "step": {"type": "string", "description": "The key of the map's step it closes"},
                    "replaces": {"type": "integer", "description": "The waiting proposal of yours that this one corrects: it is taken back once this one holds"},
                }),
                json!(["module", "reason"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move { me()?.propose(ctx, typed::<Proposal>(args)?).await })
        },
    },
    Tool {
        use_case: row("director.idea", "jeeta_director_idea", Risk::Write),
        description: "Put an idea that is not code before the owner: a way to grow, something to stop, another way of doing the \
                      business. With the evidence, a small first step and how it is measured. [risk: WRITE]",
        input: || {
            (
                json!({
                    "title": {"type": "string"}, "evidence": {"type": "string"}, "first_step": {"type": "string"}, "measure": {"type": "string"},
                    "findings": {"type": "array", "items": {"type": "integer"}},
                    "step": {"type": "string", "description": "The key of the map's step it closes"},
                }),
                json!(["title", "evidence", "first_step", "measure"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| Box::pin(async move { me()?.idea(ctx, typed::<Idea>(args)?).await }),
    },
    Tool {
        use_case: row("director.learn", "jeeta_director_learn", Risk::Write),
        description: "Write down something lasting about how this business works, under a topic; the same topic is replaced, an \
                      empty text removes it. No customer's personal details. [risk: WRITE]",
        input: || {
            (
                json!({"topic": {"type": "string"}, "text": {"type": "string"}}),
                json!(["topic", "text"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                me()?
                    .learn(ctx, field(&args, "topic")?, field(&args, "text")?)
                    .await?;
                Ok(json!({}))
            })
        },
    },
    Tool {
        use_case: row(
            "director.finding_close",
            "jeeta_director_finding_close",
            Risk::Write,
        ),
        description: "Close a finding that needs nothing. It opens again when it is seen anew. [risk: WRITE]",
        input: || (json!({"id": {"type": "integer"}}), json!(["id"])),
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                me()?
                    .close_finding(ctx, args["id"].as_i64().unwrap_or_default())
                    .await?;
                Ok(json!({}))
            })
        },
    },
    Tool {
        use_case: row("director.wait", "jeeta_director_wait", Risk::Read),
        description: "Stay at the director's post: held open until the owner writes or decides (owner), or something happens in \
                      the business (work); empty when nothing did. For the program that starts the director, not for a \
                      conversation. [risk: READ]",
        input: || {
            (
                json!({
                    "owner": {"type": "boolean", "description": "Take the owner's messages and decisions"},
                    "work": {"type": "boolean", "description": "Take what happened in the business"},
                    "duty": {"type": "boolean", "description": "Take up what it owes the business by itself"},
                    "think": {"type": "boolean", "description": "Take what a module gives Claude to think about"},
                    "undone": {"type": "boolean", "description": "The last duty did not finish"},
                    "busy": {"type": "string", "enum": ["", "answering", "looking", "resting"], "description": "What the director is doing meanwhile"},
                    "seconds": {"type": "integer", "minimum": 1, "maximum": 100},
                }),
                json!([]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| Box::pin(async move { me()?.wait(ctx, typed::<Wait>(args)?).await }),
    },
    Tool {
        use_case: row("director.thought", "jeeta_director_thought", Risk::Write),
        description: "Give a module the answer to what it gave Claude to think about, or say why there is none. For the program \
                      that starts the director. [risk: WRITE]",
        input: || {
            (
                json!({"id": {"type": "integer"}, "answer": {"type": "string"}, "error": {"type": "string"}}),
                json!(["id"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                let id = args["id"].as_i64().unwrap_or_default();
                let answer = field(&args, "answer")
                    .map_err(|_| args["error"].as_str().unwrap_or("Cevap yok").to_owned());
                me()?.thought(ctx, id, answer).await?;
                Ok(json!({}))
            })
        },
    },
    Tool {
        use_case: row("director.say", "jeeta_director_say", Risk::Write),
        description: "Write to the owner on the director's page: the answer to their messages up to `answers`, or something they \
                      should know now. [risk: WRITE]",
        input: || {
            (
                json!({"text": {"type": "string"}, "answers": {"type": "integer", "description": "The id of the last message it answers"}}),
                json!(["text"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                me()?
                    .say(ctx, field(&args, "text")?, args["answers"].as_i64())
                    .await?;
                Ok(json!({}))
            })
        },
    },
    Tool {
        use_case: row("director.map", "jeeta_director_map", Risk::Write),
        description: "Write down how the business really runs, step by step in the order the work goes, and how far the system \
                      carries each step; the whole map is replaced. The owner sees it. No customer's personal details. [risk: WRITE]",
        input: || {
            (
                json!({"steps": {"type": "array", "minItems": 2, "maxItems": 20, "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["key", "title", "how", "state"],
                    "properties": {
                        "key": {"type": "string", "description": "Lower case letters, digits, - and _; the same step keeps its key"},
                        "title": {"type": "string", "description": "What is done at this step, two or three words"},
                        "how": {"type": "string", "description": "Who or what does it today, and where"},
                        "state": {"type": "string", "enum": ["covered", "partial", "missing", "unseen"],
                                  "description": "covered: it runs in Jeeta; partial: part of the step itself is done in Jeeta; missing: none of it is, even when another system holds it; unseen: no record shows how it is done"},
                        "count": {"type": "integer", "minimum": 0, "description": "Work standing at this step now, only when a record says so"},
                        "gap": {"type": "string", "description": "What the system does not carry here; left out only for a covered step"},
                    },
                }}, "first": {"type": "array", "items": {"type": "string"},
                    "description": "The keys of all steps that are not covered, in the order you will close them: the one that hurts the business most first"}}),
                json!(["steps", "first"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                me()?
                    .map(
                        ctx,
                        typed::<Vec<Step>>(args["steps"].clone())?,
                        typed::<Vec<String>>(args["first"].clone())?,
                    )
                    .await
            })
        },
    },
    Tool {
        use_case: row("director.look_at", "jeeta_director_look_at", Risk::Read),
        description: "Read another system of the business: one tool of those jeeta_director_guide lists under `systems`. \
                      [risk: READ]",
        input: || {
            (
                json!({"system": {"type": "string"}, "tool": {"type": "string"}, "input": {"type": "object"}, "from": from()}),
                json!(["system", "tool"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                let input = args.get("input").cloned().unwrap_or_else(|| json!({}));
                let seen = me()?
                    .look_at(ctx, field(&args, "system")?, field(&args, "tool")?, input)
                    .await?;
                Ok(part(seen, &args))
            })
        },
    },
    Tool {
        use_case: row(
            "director.module_ask",
            "jeeta_director_module_ask",
            Risk::Read,
        ),
        description: "Read what one of the workspace's own modules knows: runs a function that writes nothing. \
                      jeeta_director_modules lists them. With `proposal` it runs any function of the module that waiting \
                      proposal would bring, writing ones too, over a copy of today's records; `would_ask` is what it would ask of \
                      Jeeta. [risk: READ]",
        input: || {
            (
                json!({"module": {"type": "string"}, "function": {"type": "string"}, "input": {"type": "object"}, "proposal": {"type": "integer"}, "from": from()}),
                json!(["module", "function"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                let input = args.get("input").cloned().unwrap_or_else(|| json!({}));
                let told = me()?
                    .ask_module(
                        ctx,
                        field(&args, "module")?,
                        field(&args, "function")?,
                        input,
                        args["proposal"].as_i64(),
                    )
                    .await?;
                Ok(part(told, &args))
            })
        },
    },
    Tool {
        use_case: row(
            "director.take_back",
            "jeeta_director_take_back",
            Risk::Write,
        ),
        description: "Take back a proposal of your own that the owner has not answered: it proved wrong, or something better \
                      takes its place. [risk: WRITE]",
        input: || {
            (
                json!({"proposal": {"type": "integer"}, "why": {"type": "string"}}),
                json!(["proposal", "why"]),
            )
        },
        permission: MANAGE,
        run: |_, ctx, args| {
            Box::pin(async move {
                let id = args["proposal"].as_i64().unwrap_or_default();
                me()?.take_back(ctx, id, field(&args, "why")?).await?;
                Ok(json!({ "ok": true }))
            })
        },
    },
    Tool {
        use_case: row("director.modules", "jeeta_director_modules", Risk::Read),
        description: "List the workspace's own modules made by its operations director, with what each can do for the caller \
                      (functions with their input) and its screens. [risk: READ]",
        input: || (json!({}), json!([])),
        permission: READ,
        run: |_, ctx, _| Box::pin(async move { me()?.modules(ctx).await }),
    },
    Tool {
        use_case: row("director.run", "jeeta_director_run", Risk::Write),
        description: "Run a function of one of those modules, as the caller. [risk: WRITE]",
        input: || {
            (
                json!({"module": {"type": "string"}, "function": {"type": "string"}, "input": {"type": "object"}}),
                json!(["module", "function"]),
            )
        },
        permission: READ,
        run: |_, ctx, args| {
            Box::pin(async move {
                let input = args.get("input").cloned().unwrap_or_else(|| json!({}));
                me()?
                    .run(
                        ctx,
                        None,
                        field(&args, "module")?,
                        field(&args, "function")?,
                        input,
                    )
                    .await
            })
        },
    },
];

fn me() -> Result<&'static Director, AppError> {
    DIRECTOR
        .get()
        .ok_or_else(|| AppError::internal("no director"))
}
/// The most letters of one answer: Claude Code hands over no answer longer than 50,000.
const PART: usize = 30_000;
fn from() -> Value {
    json!({"type": "integer", "minimum": 0, "description": "Where to go on reading: the `next` of the last part"})
}
/// A long answer comes in parts: its text from `from` on, and where the `next` part begins.
fn part(answer: Value, args: &Value) -> Value {
    let (text, from) = (
        answer.to_string(),
        args["from"].as_u64().unwrap_or(0) as usize,
    );
    let all = text.chars().count();
    if all <= PART {
        return answer;
    }
    let end = from.saturating_add(PART);
    json!({
        "text": text.chars().skip(from).take(PART).collect::<String>(), "of": all,
        "next": (end < all).then_some(end),
    })
}
fn typed<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, AppError> {
    serde_json::from_value(args).map_err(|e| AppError::validation(e.to_string(), json!({})))
}
fn field(args: &Value, name: &str) -> Result<String, AppError> {
    args.get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            AppError::validation(format!("{name} is required"), json!({ "field": name }))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_answer_comes_in_parts() {
        assert_eq!(part(json!({"a": 1}), &json!({})), json!({"a": 1}));
        let long = json!({"code": "ş\n".repeat(35_000)});
        let (mut text, mut from) = (String::new(), json!(0));
        while !from.is_null() {
            let next = part(long.clone(), &json!({ "from": from }));
            text += next["text"].as_str().unwrap();
            from = next["next"].clone();
        }
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), long);
    }
}

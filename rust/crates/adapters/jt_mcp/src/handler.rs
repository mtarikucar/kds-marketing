//! The MCP server handler, the same over streamable HTTP and stdio.
//!
//! Who calls is an [`AgentPrincipal`]: over HTTP the one [`crate::auth`] put into the request's
//! extensions (re-authenticated on every request), over stdio the one fixed at startup.
//!
//! **Connections.** `initialize` records the client as an agent connection
//! (`agents::register_initialize`) and keeps its id in the session: rmcp builds one handler per
//! HTTP session (and one for the whole stdio stream), so the handler's own state is the
//! session's (and [`crate::sessions`] keeps every other key out of it). A tool call from a key
//! that has no connection in this handler yet (a stateless client that never initialises) is
//! registered first, with the client info the request itself carries in its `_meta`, else
//! `"unknown"`: never with the session's handshake info, which belongs to the key that made it.
//!
//! **Tool names** are portable, `jeeta_<area>_<action>` (letters, digits and `_`: what every
//! client and function-calling API accepts); a call by the dotted name of old
//! (`jeeta.<area>.<action>`) finds the same tool and is ledgered under the portable name.
//!
//! **Tool calls** run: tool lookup (unknown: `NOT_FOUND`) → its catalog use case → the
//! workspace's current status → `check_gate` → the tool's permission → arguments → the use
//! case. Every call that reached a connection, failed or not, is counted on the connection and
//! ledgered as `mcp.tool_call` (`agents::record_tool_call`). Success answers the output as
//! structured content and as text; failure answers `is_error: true` with the structured error
//! (see [`crate::errors`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use jt_app::catalog::Risk;
use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::gate;
use jt_app::ports::ops::Answered;
use jt_app::usecases::agents::{self, ClientInfo, ToolCall, UNKNOWN};
use jt_app::usecases::api_keys::{AgentPrincipal, ctx_for_agent};
use jt_app::usecases::{copies, seats, work};
use jt_tenancy::{AgentConnectionId, ApiKeyId};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation,
    InitializeRequestParams, InitializeResult, ListToolsResult, PaginatedRequestParams,
    ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::McpState;
use crate::auth::INVALID_KEY;
use crate::errors::{public, tool_error, tool_error_in};
use crate::state::Registered;
use crate::tools::{NoArgs, args, panel, to_json};

/// The most characters of a client-sent tool name echoed in an error or a log line.
const NAME_ECHO_MAX: usize = agents::CLIENT_FIELD_MAX;

/// Serves MCP requests for one session (or one stdio stream).
#[derive(Clone)]
pub struct McpHandler {
    state: McpState,
    /// The principal of every request, for stdio; `None` reads it from each HTTP request.
    fixed: Option<AgentPrincipal>,
    /// This session's agent connection per key.
    connections: Arc<Mutex<HashMap<ApiKeyId, AgentConnectionId>>>,
}

impl McpHandler {
    /// A handler for one session. `fixed` is the principal of every request (stdio), or `None`
    /// to take it from each HTTP request's extensions.
    pub fn new(state: McpState, fixed: Option<AgentPrincipal>) -> McpHandler {
        McpHandler {
            state,
            fixed,
            connections: Arc::default(),
        }
    }

    /// Who makes this request.
    fn principal(&self, ctx: &RequestContext<RoleServer>) -> Result<AgentPrincipal, AppError> {
        if let Some(fixed) = &self.fixed {
            return Ok(fixed.clone());
        }
        ctx.extensions
            .get::<http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<AgentPrincipal>())
            .cloned()
            .ok_or_else(|| AppError::unauthenticated(INVALID_KEY))
    }

    /// The module whose own address the request came to (`/mcp/…/m/<module>`), if any.
    fn module_of(&self, ctx: &RequestContext<RoleServer>) -> Option<String> {
        let parts = ctx.extensions.get::<http::request::Parts>()?;
        jt_app::usecases::mcp_oauth::split_module(parts.uri.path())
            .1
            .map(|m| jt_app::usecases::modules::today(m.to_owned()))
    }

    fn known_connection(&self, key: ApiKeyId) -> Option<AgentConnectionId> {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .copied()
    }

    fn remember(&self, key: ApiKeyId, connection: AgentConnectionId) {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, connection);
    }

    /// The connection of `principal`'s key in this session, registered now if there is none.
    async fn connection(
        &self,
        principal: &AgentPrincipal,
        ctx: &RequestContext<RoleServer>,
        now: OffsetDateTime,
    ) -> Result<AgentConnectionId, AppError> {
        if let Some(id) = self.known_connection(principal.api_key_id) {
            return Ok(id);
        }
        // The request's own metadata only: `ctx.client_info()` would fall back to the session's
        // handshake, made by the key that created the session.
        let client = ctx.meta.client_info();
        let info = ClientInfo {
            name: client
                .as_ref()
                .map_or(UNKNOWN, |c| c.name.as_str())
                .to_owned(),
            version: client
                .as_ref()
                .map_or(UNKNOWN, |c| c.version.as_str())
                .to_owned(),
            protocol_version: ctx
                .meta
                .protocol_version()
                .map_or_else(|| UNKNOWN.to_owned(), |v| v.to_string()),
        };
        let id = agents::register_initialize(&self.state.deps, principal, info, now).await?;
        self.remember(principal.api_key_id, id);
        Ok(id)
    }

    /// What the server shares.
    pub(crate) fn state(&self) -> &McpState {
        &self.state
    }

    /// `tool` for the caller of `ctx`, on `module`'s own address if there is one.
    pub(crate) async fn run_tool(
        &self,
        tool: &Registered,
        ctx: &Ctx,
        module: Option<&str>,
        arguments: Value,
    ) -> Result<Value, AppError> {
        let Some(module) = module else {
            return self.state.run(tool, ctx, arguments).await;
        };
        // The knowledge base reaches a module's address along its line on the map.
        if seats::KNOWLEDGE_TOOLS.contains(&tool.spec.name)
            && !seats::module_takes_knowledge(&self.state.deps, ctx.workspace_id, module).await?
        {
            return Err(line_off(module));
        }
        self.run_at(tool, ctx, module, arguments).await
    }

    /// [`McpState::run`] on `module`'s own address: the seat is that module's and the pending
    /// work is its own, whoever the map seats where.
    async fn run_at(
        &self,
        tool: &Registered,
        ctx: &Ctx,
        module: &str,
        arguments: Value,
    ) -> Result<Value, AppError> {
        let deps = &self.state.deps;
        let mut out = match tool.spec.name {
            "jeeta_agent_seat" => {
                self.state.admit(tool, ctx).await?;
                let NoArgs {} = args(arguments)?;
                return to_json(&seats::seat_at(deps, ctx, module).await?);
            }
            "jeeta_work_pending" => {
                self.state.admit(tool, ctx).await?;
                let NoArgs {} = args(arguments)?;
                work::pending(deps, ctx).await?
            }
            "jeeta_work_checkin" => {
                self.state.admit(tool, ctx).await?;
                let NoArgs {} = args(arguments)?;
                work::checkin(deps, ctx).await?
            }
            _ => return self.state.run(tool, ctx, arguments).await,
        };
        seats::only_of(deps, ctx, module, &mut out).await?;
        to_json(&out)
    }

    async fn call(
        &self,
        request: CallToolRequestParams,
        context: &RequestContext<RoleServer>,
    ) -> CallToolResult {
        let started = Instant::now();
        let principal = match self.principal(context) {
            Ok(principal) => principal,
            Err(err) => return tool_error(err),
        };
        let now = self.state.deps.clock.now();
        // Without a connection there is no agent to ledger the call for: answer only.
        let connection = match self.connection(&principal, context, now).await {
            Ok(id) => id,
            Err(err) => return tool_error(err),
        };
        let ctx = ctx_for_agent(&principal, connection, now);
        let CallToolRequestParams {
            name, arguments, ..
        } = request;
        // On a module's own address a tool goes by the module's name or the catalog's, and
        // only the module's own and the shared tools are there.
        let module = self.module_of(context);
        let tool = match &module {
            Some(module) => seats::on_module(module, &name).and_then(|t| self.state.tool(t)),
            None => self.state.tool(&name),
        };
        // Ledgered under the tool's own name, whichever spelling the agent sent, so the old and
        // the new spelling count as one tool; an unknown name as it was sent.
        let called = tool.map_or(name.as_ref(), |t| t.spec.name);
        let mut arguments = Value::Object(arguments.unwrap_or_default());
        let called_for = seats::called_for(called, module.as_deref(), &arguments);
        // A step done through the panel's tools is the work of the step's own module.
        let step = arguments["step"]
            .as_str()
            .filter(|_| matches!(called, panel::STEPS | panel::READ | panel::DO))
            .and_then(|step| Some((step.to_owned(), gate::module_of_step(step)?)));
        let owner = match (&step, tool) {
            (Some((_, module)), _) => Some(*module),
            (None, tool) => tool.map(|t| gate::module_of(t.spec.use_case)),
        };
        let doing = async {
            arguments = copies::arguments_at(
                &self.state.deps,
                ctx.workspace_id,
                module.as_deref(),
                called,
                arguments,
            )
            .await?;
            match tool {
                Some(tool) => {
                    match (&module, tool.spec.name) {
                        (_, name @ (panel::STEPS | panel::READ | panel::DO)) => {
                            // The step's own gate and permission stand behind these.
                            match self.state.admit(tool, &ctx).await {
                                Ok(()) => {
                                    let at = module.as_deref();
                                    panel::serve(self, name, &principal, &ctx, at, arguments).await
                                }
                                Err(e) => Err(e),
                            }
                        }
                        (at, _) => self
                            .run_tool(tool, &ctx, at.as_deref(), arguments)
                            .await
                            .map_err(|e| panel::with_way_on(tool.spec.use_case, e)),
                    }
                }
                None => Err(no_such_tool(&name)),
            }
        };
        let outcome = jt_app::work::of_module(owner.unwrap_or(gate::CORE), doing).await;

        let made = Made {
            tool: called,
            called_for: called_for.as_deref(),
            owner,
            waits: tool.is_some_and(Registered::waits),
            risk: tool.map(|t| t.spec.risk),
        };
        ledger_call(&self.state, &ctx, made, started, &outcome).await;
        match outcome {
            Ok(output) => crate::tools::success(output),
            Err(err) => {
                let broke = match &step {
                    Some((step, _)) => format!("{called} {step}"),
                    None => called.to_owned(),
                };
                tool_error_in(err, owner.unwrap_or(gate::CORE), &broke)
            }
        }
    }
}

/// A tool call as it is ledgered and counted.
pub(crate) struct Made<'a> {
    pub tool: &'a str,
    /// The module the agent said it worked for.
    pub called_for: Option<&'a str>,
    /// The module whose work the tool is; `None` for a tool there is none of.
    pub owner: Option<&'a str>,
    /// Its time is not counted ([`Registered::waits`]).
    pub waits: bool,
    pub risk: Option<Risk>,
}

/// Ledgers and counts the call `made`, that began at `started` and ended in `outcome`.
pub(crate) async fn ledger_call(
    state: &McpState,
    ctx: &Ctx,
    made: Made<'_>,
    started: Instant,
    outcome: &Result<Value, AppError>,
) {
    let took = started.elapsed();
    if let Some(owner) = made.owner {
        let answered = match outcome {
            Ok(_) => Answered::Ok,
            Err(e) if e.code == ErrorCode::Internal => Answered::Broken,
            Err(_) => Answered::Refused,
        };
        let seconds = if made.waits { 0.0 } else { took.as_secs_f64() };
        state.deps.ops_signals.module(owner, answered, seconds);
    }
    let call = ToolCall {
        tool: made.tool,
        module: made.called_for,
        owner: made.owner,
        risk: made.risk,
        ok: outcome.is_ok(),
        duration_ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        error_code: outcome.as_ref().err().map(|e| e.code),
    };
    if let Err(err) = agents::record_tool_call(&state.deps, ctx, call).await {
        // The call itself has happened; its answer stands.
        tracing::error!(
            tags.module = made.owner.unwrap_or(gate::CORE),
            code = err.code.as_str(),
            "could not ledger a tool call"
        );
    }
}

/// A tool name as sent by the client, cut to [`NAME_ECHO_MAX`] characters for errors and logs.
fn echo(name: &str) -> String {
    name.chars().take(NAME_ECHO_MAX).collect()
}

/// `NOT_FOUND` for a tool that does not exist, naming it (cut short) in `details.tool`.
fn no_such_tool(name: &str) -> AppError {
    AppError {
        details: json!({ "tool": echo(name) }),
        ..AppError::not_found("no such tool")
    }
}

/// A protocol-level error for a request that is not a tool call.
fn protocol_error(err: AppError) -> ErrorData {
    let err = public(err);
    ErrorData::invalid_request(err.message.clone(), serde_json::to_value(&err).ok())
}

impl ServerHandler for McpHandler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("jeeta", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Jeeta workspace tools. Every tool acts in the workspace of the credential (an \
                 API key, or a connection a person approved over OAuth), with its permissions; \
                 each description ends with the tool's risk. \
                 Nobody has to open the Jeeta panel: what no tool here does, and what a person decides, \
                 goes through jeeta_panel_steps and jeeta_panel_do with that person's own answer.",
            )
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        let result = self.negotiate_initialize(&request)?;
        let principal = self.principal(&context).map_err(protocol_error)?;
        let client = ClientInfo {
            name: request.client_info.name.clone(),
            version: request.client_info.version.clone(),
            protocol_version: result.protocol_version.to_string(),
        };
        let now = self.state.deps.clock.now();
        let id = agents::register_initialize(&self.state.deps, &principal, client, now)
            .await
            .map_err(|err| ErrorData::internal_error(public(err).message, None))?;
        self.remember(principal.api_key_id, id);
        context.peer.set_peer_info(request);
        let mut result = result;
        // Where the agent sits, said the moment it connects (`usecases::seats`); the generic
        // text stays when it cannot be read.
        let said = match self.module_of(&context) {
            Some(module) => {
                seats::module_instructions(&self.state.deps, principal.workspace_id, &module).await
            }
            None => {
                seats::instructions(
                    &self.state.deps,
                    principal.workspace_id,
                    principal.api_key_id,
                )
                .await
            }
        };
        match said {
            Ok(text) => result.instructions = Some(text),
            Err(err) => tracing::warn!(code = err.code.as_str(), "could not read the seats"),
        }
        Ok(result)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let principal = self.principal(&context).map_err(protocol_error)?;
        // A module's own address lists the shared tools and the module's own, under its name.
        if let Some(module) = self.module_of(&context) {
            if !seats::module_installed(&self.state.deps, principal.workspace_id, &module)
                .await
                .map_err(protocol_error)?
            {
                return Err(protocol_error(AppError::module_not_installed(&module)));
            }
            let allowed = |t: &Registered| {
                t.spec
                    .permissions
                    .iter()
                    .any(|p| principal.permissions.contains(p))
            };
            let knowledge =
                seats::module_takes_knowledge(&self.state.deps, principal.workspace_id, &module)
                    .await
                    .map_err(protocol_error)?;
            let mut tools: Vec<Tool> = Vec::new();
            for t in self.state.tools().filter(|t| allowed(t)) {
                if seats::SHARED_TOOLS.contains(&t.spec.name)
                    && (knowledge || !seats::KNOWLEDGE_TOOLS.contains(&t.spec.name))
                {
                    tools.push(t.tool.clone());
                }
            }
            for (alias, name) in seats::module_names(&module) {
                if let Some(t) = self.state.tool(name).filter(|t| allowed(t)) {
                    let mut tool = t.tool.clone();
                    tool.name = alias.into();
                    tools.push(tool);
                }
            }
            return Ok(ListToolsResult::with_all_items(tools));
        }
        // An agent seated on modules lists the shared tools and its modules' own; one seated
        // nowhere lists every tool its permissions allow (`usecases::seats`).
        let seats = seats::seat_ids(
            &self.state.deps,
            principal.workspace_id,
            principal.api_key_id,
            self.known_connection(principal.api_key_id),
        )
        .await
        .map_err(protocol_error)?;
        let tools: Vec<Tool> = self
            .state
            .tools()
            .filter(|t| {
                t.spec
                    .permissions
                    .iter()
                    .any(|p| principal.permissions.contains(p))
                    && (seats.is_empty() || seats::lists(&seats, t.spec.name))
            })
            .map(|t| t.tool.clone())
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        Ok(self.call(request, &context).await.into())
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.state.tool(name).map(|t| t.tool.clone())
    }
}

/// `CONFLICT` (`line_off`): the knowledge base's line to `module` is taken off the map.
fn line_off(module: &str) -> AppError {
    AppError {
        details: serde_json::json!({"reason": "line_off", "from": "strategy", "to": module}),
        ..AppError::conflict("this line is taken off the map")
    }
}

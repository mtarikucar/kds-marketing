//! The state the MCP handler shares: the application's ports, the strategy gate and the tools.

use std::sync::Arc;

use jt_app::catalog::{self, UseCase};
use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode, INVALID_INPUT};
use jt_app::gate::{StrategyGate, check_gate};
use jt_app::ports::own_code::JeetaTools;
use jt_app::usecases::Deps;
use jt_app::usecases::mcp_oauth::OAuthServer;
use jt_app::usecases::panel_steps::PanelSteps;
use jt_tenancy::Permission;
use rmcp::model::Tool;
use serde_json::Value;

use crate::registry::{ToolSpec, registry};
use crate::sessions::SessionKeys;

/// The hosts accepted in the `Host` header by default: loopback only (rmcp's DNS-rebinding
/// guard). A public deployment names its own with [`McpState::with_allowed_hosts`].
pub const LOOPBACK_HOSTS: &[&str] = &["localhost", "127.0.0.1", "::1"];

/// A tool with its use case and its `tools/list` form, resolved once.
#[derive(Clone, Debug)]
pub(crate) struct Registered {
    pub spec: ToolSpec,
    pub use_case: &'static UseCase,
    pub tool: Tool,
}

impl Registered {
    /// Whether the tool may wait on purpose for something to happen (`wait_s`), so that its time
    /// says nothing about how fast its module is.
    pub(crate) fn waits(&self) -> bool {
        self.tool
            .input_schema
            .get("properties")
            .is_some_and(|fields| fields.get("wait_s").is_some())
    }
}

/// What the MCP adapter needs, built once by the binary (or a test).
#[derive(Clone)]
pub struct McpState {
    /// The ports the use cases call.
    pub deps: Deps,
    /// Whether a workspace has an approved strategy, for `Gated` use cases.
    pub gate: Arc<dyn StrategyGate>,
    tools: Arc<Vec<Registered>>,
    allowed_hosts: Arc<Vec<String>>,
    /// The API key each HTTP session belongs to, shared by every clone of this state.
    sessions: Arc<SessionKeys>,
    /// The OAuth authorization server, when the deployment has a public base URL.
    oauth: Option<Arc<OAuthServer>>,
    /// The OAuth endpoints' rate limits, shared by every clone of this state.
    limits: Arc<crate::oauth::Limits>,
    /// The panel's own routes, for the steps no tool has (`jeeta_panel_*`).
    panel: Option<Arc<dyn PanelSteps>>,
}

impl McpState {
    /// The state with every tool of [`registry`], each resolved to its catalog use case, and
    /// [`LOOPBACK_HOSTS`] as the allowed hosts.
    ///
    /// # Panics
    ///
    /// When the registry disagrees with the catalog (see [`registry`]).
    pub fn new(deps: Deps, gate: Arc<dyn StrategyGate>) -> McpState {
        let tools = registry()
            .into_iter()
            .map(|spec| {
                let use_case = catalog::find(spec.use_case).unwrap_or_else(|| {
                    panic!("use case `{}` is not in the catalog", spec.use_case)
                });
                registered(spec, use_case)
            })
            .collect();
        McpState {
            deps,
            gate,
            tools: Arc::new(tools),
            allowed_hosts: Arc::new(LOOPBACK_HOSTS.iter().map(|h| (*h).to_owned()).collect()),
            sessions: Arc::default(),
            oauth: None,
            limits: Arc::default(),
            panel: None,
        }
    }

    /// The same state with the panel's own routes, which `jeeta_panel_read` and `jeeta_panel_do`
    /// run a panel step on. Without them those steps answer `UPSTREAM_UNAVAILABLE`.
    pub fn with_panel(mut self, panel: Arc<dyn PanelSteps>) -> McpState {
        self.panel = Some(panel);
        self
    }

    /// The panel's own routes, if the server has them.
    pub(crate) fn panel(&self) -> Option<&dyn PanelSteps> {
        self.panel.as_deref()
    }

    /// The same state with an OAuth authorization server: the discovery documents, the
    /// authorization and token endpoints are served ([`crate::oauth`]), and the MCP endpoint
    /// takes OAuth access tokens beside API keys and answers `401` with a challenge naming its
    /// metadata. Without one (no public base URL) those documents and endpoints answer `404` and
    /// API keys are the only credential.
    pub fn with_oauth(mut self, server: OAuthServer) -> McpState {
        self.oauth = Some(Arc::new(server));
        self
    }

    /// The same state with these rate limits for the OAuth endpoints instead of the defaults:
    /// for tests.
    pub fn with_limits(mut self, settings: crate::oauth::LimitSettings) -> McpState {
        self.limits = Arc::new(crate::oauth::Limits::new(settings));
        self
    }

    /// The OAuth authorization server, if the deployment has one.
    pub fn oauth(&self) -> Option<&OAuthServer> {
        self.oauth.as_deref()
    }

    /// The OAuth endpoints' rate limits.
    pub(crate) fn limits(&self) -> &crate::oauth::Limits {
        &self.limits
    }

    /// The same state with one more tool, backed by `use_case`, which need not be in the
    /// catalog. Meant for tests (e.g. a `Gated` use case, which the catalog does not have yet);
    /// the binary serves [`McpState::new`] as it is.
    ///
    /// # Panics
    ///
    /// When the tool's name is taken, or `spec.use_case` is not `use_case.id`.
    pub fn with_test_tool(mut self, spec: ToolSpec, use_case: &'static UseCase) -> McpState {
        assert_eq!(
            spec.use_case, use_case.id,
            "the tool must name its use case"
        );
        assert!(
            jt_app::catalog::is_portable_tool_name(spec.name),
            "`{}` must be a portable tool name",
            spec.name
        );
        assert!(
            self.tool(spec.name).is_none(),
            "tool name `{}` is already registered",
            spec.name
        );
        Arc::make_mut(&mut self.tools).push(registered(spec, use_case));
        self
    }

    /// Gate and permission of `tool` for the caller of `ctx`.
    pub(crate) async fn admit(&self, tool: &Registered, ctx: &Ctx) -> Result<(), AppError> {
        let status = {
            let mut repos = self.deps.uow.tenant(ctx.workspace_id).await?;
            repos.workspace().get().await?.status
        };
        check_gate(tool.use_case, status, self.gate.as_ref(), ctx.workspace_id).await?;
        ctx.require_any(tool.spec.permissions)
    }

    /// Gate, permission, arguments and use case of `tool` for the caller of `ctx`.
    pub(crate) async fn run(
        &self,
        tool: &Registered,
        ctx: &Ctx,
        arguments: Value,
    ) -> Result<Value, AppError> {
        self.admit(tool, ctx).await?;
        let arguments = crate::stale::typed(arguments, tool.spec.input_schema.as_value());
        // The reader stops at the first thing it cannot read; the tool's own schema names the rest.
        let mismatches = crate::stale::mismatches(&arguments, tool.spec.input_schema.as_value());
        let mut out = (tool.spec.run)(&self.deps, ctx, arguments).await;
        if let Err(e) = &mut out
            && e.code == ErrorCode::Validation
            && e.message.starts_with(INVALID_INPUT)
            && !mismatches.is_empty()
            && let Some(details) = e.details.as_object_mut()
        {
            details.insert("problems".into(), mismatches.into());
        }
        out
    }

    /// The same state accepting these `Host` header values (a host, or `host:port`) on the HTTP
    /// endpoint. An empty list accepts any host, which is not recommended.
    pub fn with_allowed_hosts(
        mut self,
        hosts: impl IntoIterator<Item = impl Into<String>>,
    ) -> McpState {
        self.allowed_hosts = Arc::new(hosts.into_iter().map(Into::into).collect());
        self
    }

    /// The same state keeping at most `capacity` session bindings instead of
    /// [`crate::sessions::MAX_BOUND_SESSIONS`]. Meant for tests of eviction; the binary serves
    /// the default.
    pub fn with_session_capacity(mut self, capacity: usize) -> McpState {
        self.sessions = Arc::new(SessionKeys::with_capacity(capacity));
        self
    }

    /// The hosts the HTTP endpoint accepts.
    pub fn allowed_hosts(&self) -> &[String] {
        &self.allowed_hosts
    }

    /// Which API key each HTTP session belongs to.
    pub fn sessions(&self) -> &SessionKeys {
        &self.sessions
    }

    /// The tool called `name`, in either spelling: the portable `jeeta_<area>_<action>` it is
    /// listed under, or the dotted `jeeta.<area>.<action>` of old
    /// ([`jt_app::catalog::portable_tool_name`]), so agents, routines and notes written before
    /// keep working.
    pub(crate) fn tool(&self, name: &str) -> Option<&Registered> {
        let name = jt_app::catalog::portable_tool_name(name);
        self.tools.iter().find(|t| t.spec.name == name)
    }

    /// Every tool, in registration order.
    pub(crate) fn tools(&self) -> impl Iterator<Item = &Registered> {
        self.tools.iter()
    }
}

/// The tools for a business's own code: as its caller, through the same gate and permission as any
/// agent's call.
#[async_trait::async_trait]
impl JeetaTools for McpState {
    fn permissions(&self, tool: &str) -> Option<&'static [Permission]> {
        self.tool(tool).map(|t| t.spec.permissions)
    }
    async fn call(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Value, AppError> {
        let tool = self
            .tool(tool)
            .ok_or_else(|| AppError::not_found("no such tool"))?;
        // Business code runs on a thread of its own, where nothing says whose work this is.
        let module = jt_app::gate::module_of(tool.spec.use_case);
        jt_app::work::of_module(module, self.run(tool, ctx, args)).await
    }
}

fn registered(spec: ToolSpec, use_case: &'static UseCase) -> Registered {
    assert_eq!(
        use_case.mcp_tool,
        Some(spec.name),
        "use case `{}` is not exposed as tool `{}`",
        use_case.id,
        spec.name
    );
    Registered {
        tool: spec.to_tool(),
        spec,
        use_case,
    }
}

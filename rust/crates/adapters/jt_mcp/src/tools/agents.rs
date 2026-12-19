//! `jeeta_agent_whoami` (`agents.whoami`), `jeeta_agent_seat` (`agents.seat`) and
//! `jeeta_agents_list` (`agents.list`).

use jt_app::ctx::Ctx;
use jt_app::usecases::{Deps, agents, seats};
use jt_tenancy::Permission;
use serde_json::Value;

use super::{NoArgs, ToolDef, args, listed, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "agents.whoami",
            description: "Who this credential acts as: the agent actor (its connection and the \
                          user who issued the API key or approved the OAuth connection), the \
                          workspace, that user's role, the effective permissions, and which \
                          kind of credential it is (`credential.kind`: `api_key` or `oauth`). \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: whoami,
        },
        ToolDef {
            use_case: "agents.seat",
            description: "Where you work: call this first in every run. A person seats an \
                          agent on a module by linking it to the module's box on the map. \
                          Returns {seated, seats: [{module {id, name, description (its job), \
                          brief (the person's words for whoever works it)}, steps (the job, in \
                          order), sources (what is attached to the module: use these and no \
                          other for it), inputs [{kind, waiting, from}] (records other modules \
                          pass in: jeeta_flow_records view inbox), outputs [{kind, to}] (where \
                          your output goes), tools (the Jeeta tools of this module), work (what \
                          waits for this module now, as jeeta_work_pending lists it)}], \
                          modules (for an agent seated nowhere: the installed modules), \
                          shared_tools, how}. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: seat,
        },
        ToolDef {
            use_case: "agents.list",
            description: "List the agent clients that have connected with this workspace's API \
                          keys: client name and version, the key used, when first and last seen, \
                          and how many tools each has called. Returns {connections: [...]}. \
                          [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: list,
        },
    ]
}

fn whoami<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&agents::whoami(deps, ctx).await?)
    })
}

fn list<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        listed("connections", &agents::list(deps, ctx).await?)
    })
}

fn seat<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&seats::seat(deps, ctx).await?)
    })
}

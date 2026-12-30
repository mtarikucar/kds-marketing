//! A business's own modules (`usecases::own_code`): its agent writes, tries and runs them; the
//! owner's yes and undo come through a person (`human_required`).
use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};
use jt_app::{
    ctx::Ctx,
    usecases::{
        Deps,
        own_code::{self, DecideInput, ProposeInput},
        showcase_records::{self, PageInput},
    },
};
use jt_tenancy::Permission;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

const MANAGE: &[Permission] = &[Permission::CapabilitiesManage];
const READ: &[Permission] = &[Permission::WorkspaceRead];

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "code.list",
            description: "List the modules this business had written for itself, as you may use them: each one's screens and functions with their inputs (run one with jeeta_code_run), and alerts, what those modules look out for that is so right now; stopped are those Jeeta stopped everywhere, with why. [risk: READ]",
            permissions: READ,
            schema: schema_for::<NoArgs>,
            run: list,
        },
        ToolDef {
            use_case: "code.guide",
            description: "Read how to write a module for this business: a new screen, records of its own, a step done by itself, in one of Jeeta's modules or as a new one. Read it before you propose or change anything with jeeta_code_propose, and whenever the person wants Jeeta itself to work differently. [risk: READ]",
            permissions: MANAGE,
            schema: schema_for::<NoArgs>,
            run: guide,
        },
        ToolDef {
            use_case: "code.state",
            description: "Read where the business's own modules stand: the version that runs, its modules, removed (those of them that do not run because a person removed them or their place: jeeta_modules_install starts one again, jeeta_code_propose without code closes it), stopped (those that came from the store and that Jeeta stopped everywhere, with why; closing one still works), proposals waiting for the owner, those decided and why (status is the answer they got, live even when it was undone or closed later), earlier versions, and faults, what a module could not do lately and its error. [risk: READ]",
            permissions: MANAGE,
            schema: schema_for::<NoArgs>,
            run: state,
        },
        ToolDef {
            use_case: "code.records",
            description: "Read out what a module from the store keeps in this business, also after it was removed: with offer_id alone its tables and how many rows each has, with table a page of its rows (next is the after of the following page). records in jeeta_code_state lists the modules and, for one that is gone, when its records are deleted: 30 days after; taken again before, it has them back. [risk: READ]",
            permissions: MANAGE,
            schema: schema_for::<RecordsArgs>,
            run: records,
        },
        ToolDef {
            use_case: "code.read",
            description: "Read the code and the tests of one of the business's own modules before changing it; with proposal, of the module as that proposal would bring it. [risk: READ]",
            permissions: MANAGE,
            schema: schema_for::<ReadArgs>,
            run: read,
        },
        ToolDef {
            use_case: "code.propose",
            description: "Propose a module, a change to one, or (without code) closing one. Jeeta tries it on a copy of the business's records first: when every step holds, it waits for the owner's yes (status waiting); otherwise status is failed and report.steps says what did not hold. Nothing changes until the owner agrees: show them what it brings and ask. Read jeeta_code_guide first. [risk: WRITE]",
            permissions: MANAGE,
            schema: schema_for::<ProposeArgs>,
            run: propose,
        },
        ToolDef {
            use_case: "code.take_back",
            description: "Take back a proposal the owner has not answered. To correct one, propose again with replaces instead. [risk: WRITE]",
            permissions: MANAGE,
            schema: schema_for::<TakeBackArgs>,
            run: take_back,
        },
        ToolDef {
            use_case: "code.decide",
            description: "The owner's yes or no to a waiting proposal. A yes tries it once more on today's records and puts it live; the answered status says whether it did (live, failed, stale). Only the workspace's owner decides (human_required for an agent's own call). [risk: WRITE]",
            permissions: MANAGE,
            schema: schema_for::<DecideArgs>,
            run: decide,
        },
        ToolDef {
            use_case: "code.undo",
            description: "Take back the last change to the business's own modules: what ran before runs again, the records stay. version is the one that runs now (jeeta_code_state). Only the workspace's owner does it (human_required for an agent's own call). [risk: WRITE]",
            permissions: MANAGE,
            schema: schema_for::<UndoArgs>,
            run: undo,
        },
        ToolDef {
            use_case: "code.screen",
            description: "Read the HTML of one screen of a business's own module, as it is shown in Jeeta; with proposal, as that proposal would bring it. [risk: READ]",
            permissions: READ,
            schema: schema_for::<ScreenArgs>,
            run: screen,
        },
        ToolDef {
            use_case: "code.run",
            description: "Run a function of one of the business's own modules (names and inputs: jeeta_code_list) with your permissions. result is its answer, done what it then did in Jeeta. With proposal, it runs over a copy of the records kept for that proposal and does nothing in Jeeta: would lists what it would have done; there the name of one of its does or watch works too. [risk: WRITE]",
            permissions: READ,
            schema: schema_for::<RunArgs>,
            run,
        },
    ]
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordsArgs {
    offer_id: Uuid,
    /// Left out: only the names of the tables.
    #[serde(default)]
    table: Option<String>,
    /// How many rows to pass over.
    #[serde(default)]
    after: u64,
    /// At most how many rows, up to 1000; 100 when left out.
    #[serde(default)]
    limit: Option<u64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    module: String,
    /// The id of a proposal.
    #[serde(default)]
    proposal: Option<i64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProposeArgs {
    /// The module's id: lower case letters, digits, - and _.
    module: String,
    /// The whole module as one JavaScript file; left out to close it.
    #[serde(default)]
    code: Option<String>,
    /// Its tests as one JavaScript file.
    #[serde(default)]
    tests: String,
    /// For the owner, in their language and without technical words: what happens today and what
    /// gets better; at most 400 characters.
    reason: String,
    /// The waiting proposal this one corrects: taken back once this one holds.
    #[serde(default)]
    replaces: Option<i64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TakeBackArgs {
    proposal: i64,
    why: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DecideArgs {
    proposal: i64,
    yes: bool,
    /// The owner's reason for a no.
    #[serde(default)]
    why: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UndoArgs {
    version: i64,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScreenArgs {
    module: String,
    screen: String,
    #[serde(default)]
    proposal: Option<i64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunArgs {
    module: String,
    function: String,
    /// The function's input, by its own rule.
    #[serde(default)]
    input: Map<String, Value>,
    #[serde(default)]
    proposal: Option<i64>,
}

fn list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&own_code::list(d, c).await?)
    })
}
fn guide<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&own_code::guide(d, c).await?)
    })
}
fn state<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&own_code::state(d, c).await?)
    })
}
fn records<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: RecordsArgs = args(v)?;
        let input = PageInput {
            table: a.table,
            after: a.after,
            limit: a.limit,
        };
        to_json(&showcase_records::page(d, c, a.offer_id, input).await?)
    })
}
fn read<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: ReadArgs = args(v)?;
        to_json(&own_code::read(d, c, &a.module, a.proposal).await?)
    })
}
fn propose<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: ProposeArgs = args(v)?;
        let input = ProposeInput {
            module: a.module,
            code: a.code,
            tests: a.tests,
            reason: a.reason,
            replaces: a.replaces,
        };
        to_json(&own_code::propose(d, c, input).await?)
    })
}
fn take_back<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: TakeBackArgs = args(v)?;
        to_json(&own_code::take_back(d, c, a.proposal, &a.why).await?)
    })
}
fn decide<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: DecideArgs = args(v)?;
        let input = DecideInput {
            yes: a.yes,
            why: a.why,
        };
        to_json(&own_code::decide(d, c, a.proposal, input).await?)
    })
}
fn undo<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: UndoArgs = args(v)?;
        to_json(&own_code::undo(d, c, a.version).await?)
    })
}
fn screen<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: ScreenArgs = args(v)?;
        to_json(&own_code::screen(d, c, a.proposal, &a.module, &a.screen).await?)
    })
}
fn run<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: RunArgs = args(v)?;
        let input = json!(a.input);
        to_json(&own_code::run(d, c, a.proposal, &a.module, &a.function, input).await?)
    })
}

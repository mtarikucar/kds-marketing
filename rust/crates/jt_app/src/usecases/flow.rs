//! The module graph (design `module-graph`, 2026-12-11): every module declares the record kinds
//! it consumes and produces (`modules::Blueprint::consumes`, `produces`), and the graph's edges
//! follow from those declarations: an installed module that produces a kind feeds every other
//! installed module that consumes it. Nobody draws an edge by hand, and a module a workspace
//! defines for itself, or an agent it connects over MCP to work as one, plugs in by kind beside
//! the builtin ones.
//!
//! Records flow two ways:
//!
//! - **Between builtin modules** along the paths their use cases have always taken (an olay's
//!   area, a package's versions waiting for a time, a promoted lead): those are the builtin
//!   declarations' edges, and what waits on them is read from `work.pending`.
//! - **Through the shared records** (`ports::flow`) whenever a workspace's own module is at either
//!   end. A module puts down what it produced (`flow.emit`); each module that consumes that kind
//!   finds it in its inbox (`flow.records`, view `inbox`) until it marks it used or skipped
//!   (`flow.ack`). What a builtin module produces is put down too, taken or not (`put_builtin`).
//!   A builtin module's inbox holds what the workspace's own modules wrote and what a person had
//!   it listen to (`usecases::topics`); what builtin modules give each other by their own paths
//!   waits there, not in the inbox.
//!
//! A kind is a topic: a name with a type (`usecases::topics`). Any module, builtin or not, can be
//! given another input or output (`flow.port_set`), and a builtin module works the types it knows
//! by itself, whoever wrote the record (`usecases::intake`).
//!
//! A module needs no other module to have an input (owner 2026-12-22): a person, an agent or any
//! source puts a record straight into its inbox (`flow.give`), under the module's own giver
//! (`given_to`) instead of a producing module. It waits there and is read, marked and arrives
//! (`arrived`) like any other, and reaches no other module.
//!
//! The records belong to no module: a module removed leaves its records, and its inbox is
//! waiting again when it is installed again.
//!
//! Use cases: `flow.graph` (the map), `flow.records` (a module's inbox, what it produced, what it
//! marked), `flow.emit` and `flow.ack`. Reading needs `workspace.read`; putting down and marking
//! need `flow.work` and an installed module, and an agent only for a module it is assigned to
//! (or one with no agents assigned).

use crate::usecases::social;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::modules::{self, Registry, WorkspaceModule};
use super::outside;
use super::work::WaitsFor;
use super::{Deps, hash_token, invalid, ledger_entry, topics};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::flow::{
    Feed, FlowReceiptRow, FlowRecordRow, GIVEN, Listening, MAX_FLOW_DATA_BYTES, MAX_FLOW_INPUTS,
    MAX_FLOW_PAGE, ReceiptOutcome, WaitingCount,
};
use jt_ledger::Actor;
use jt_studio::IdeaStatus;
use jt_tenancy::Permission;

/// The record kinds' keys.
pub mod kind {
    pub const KNOWLEDGE: &str = "knowledge";
    pub const TREND: &str = "trend";
    pub const IDEA: &str = "idea";
    pub const OLAY: &str = "olay";
    pub const MATERIAL: &str = "material";
    pub const CONTENT_PACKAGE: &str = "content_package";
    /// A finished post from whoever makes posts, for the calendar.
    pub const POST_DRAFT: &str = "post_draft";
    pub const POST: &str = "post";
    pub const RESULT: &str = "result";
    pub const ENGAGEMENT: &str = "engagement";
    pub const REPLY: &str = "reply";
    pub const LEAD: &str = "lead";
    pub const PERSON: &str = "person";
    pub const SALE: &str = "sale";
    /// A part of the design module (`design` is the module's id too).
    pub const DESIGN_KIND: &str = "design";
    pub const LEARNING: &str = "learning";
    pub const BRIEF: &str = "brief";
    /// An order of the sales module, at one of its steps.
    pub const ORDER: &str = "order";
}

/// A named kind of record that flows between modules. Kinds are few and each means one thing:
/// two modules that say `idea` mean the same, or the edge between them carries the wrong work.
/// A new kind is a heavier decision than a new module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RecordKind {
    pub key: &'static str,
    /// What a record of the kind is, for an agent; what its `data` holds is its type's to say
    /// (`usecases::formats`).
    pub description: &'static str,
}

/// The graph's record kinds.
pub static KINDS: &[RecordKind] = &[
    RecordKind {
        key: kind::KNOWLEDGE,
        description: "What the knowledge base knows about the business: a card or a fact.",
    },
    RecordKind {
        key: kind::TREND,
        description: "A rising topic, sound, format or search worth reacting to.",
    },
    RecordKind {
        key: kind::IDEA,
        description: "A content idea or a campaign idea to be produced: what, for whom, why now.",
    },
    RecordKind {
        key: kind::OLAY,
        description: "Something that happened or will happen that content is made from: a launch, \
                      an order, a special day.",
    },
    RecordKind {
        key: kind::MATERIAL,
        description: "A photo, video or file in the library.",
    },
    RecordKind {
        key: kind::CONTENT_PACKAGE,
        description: "A finished content with its platform versions, ready for a time.",
    },
    RecordKind {
        key: kind::POST_DRAFT,
        description: "A finished post waiting for a time, from a module that makes posts itself: \
                      its words and the library's files it shows. The calendar checks it as the \
                      studio's own and offers it for a time.",
    },
    RecordKind {
        key: kind::POST,
        description: "A post that went out on an account.",
    },
    RecordKind {
        key: kind::RESULT,
        description: "A measured outcome of a post or a campaign: reach, clicks, spend.",
    },
    RecordKind {
        key: kind::ENGAGEMENT,
        description: "Someone reacted: a comment, a direct message, a reply, a call.",
    },
    RecordKind {
        key: kind::REPLY,
        description: "What was sent to a customer through one of the accounts: an answer, or a \
                      campaign's message.",
    },
    RecordKind {
        key: kind::LEAD,
        description: "A potential customer worth contacting.",
    },
    RecordKind {
        key: kind::PERSON,
        description: "A known contact or customer.",
    },
    RecordKind {
        key: kind::SALE,
        description: "A sale that was won: what, how much, from which conversation.",
    },
    RecordKind {
        key: kind::DESIGN_KIND,
        description: "A designed part or product, measured and checked.",
    },
    RecordKind {
        key: kind::ORDER,
        description: "An order after a sale, at one of its steps (opened, a stage, a payment, \
                      cancelled).",
    },
    RecordKind {
        key: kind::LEARNING,
        description: "What a past result taught: how a format, time or angle did on a channel \
                      against the others.",
    },
    RecordKind {
        key: kind::BRIEF,
        description: "What content could be made from: a day's note (what customers asked, what \
                      sold, what is going on), or one post somebody asks for, with the note it \
                      came from and its files.",
    },
];

pub fn find_kind(key: &str) -> Option<&'static RecordKind> {
    KINDS.iter().find(|k| k.key == key)
}

pub fn kind_keys() -> Vec<&'static str> {
    KINDS.iter().map(|k| k.key).collect()
}

/// Whether `key` may name a record kind: one of the graph's own [`KINDS`], or a kind a person
/// names for the workspace's own modules (`^[a-z][a-z_]{1,31}$`, the store's own rule). The list
/// is open: a module someone adds may put down and take in a kind Jeeta never heard of, and the
/// graph links it to every module that names the same kind.
pub fn kind_ok(key: &str) -> bool {
    find_kind(key).is_some() || crate::ports::flow::kind_key_valid(key)
}

/// A record kind as the graph lists it: Jeeta's own with their descriptions, then the ones the
/// workspace's own modules named.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KindOut {
    pub key: String,
    /// The type of what is written to it (`usecases::topics`); its own name: the type's default
    /// topic.
    #[serde(rename = "type")]
    pub type_key: String,
    /// What the workspace calls it; empty: nothing given.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub description: String,
    /// Named by the workspace or its own modules, not one of Jeeta's.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
    /// Its format (`usecases::formats`): the fields a record of it carries. Empty: free.
    pub fields: Vec<super::formats::Field>,
}

/// Jeeta's types and topics, then the workspace's own, then every other kind an installed module
/// takes in or puts out: the topics there are, each with its type.
pub(crate) fn kinds_of(r: &Registry) -> Vec<KindOut> {
    use super::topics;
    let row = |key: &str, label: &str, description: String, own: bool| KindOut {
        key: key.to_owned(),
        type_key: topics::type_of(r, key).to_owned(),
        label: label.to_owned(),
        description,
        own,
        fields: super::formats::of(r, key).unwrap_or_default(),
    };
    let mut out: Vec<KindOut> = KINDS
        .iter()
        .map(|k| row(k.key, "", k.description.to_owned(), false))
        .chain(
            topics::TOPICS
                .iter()
                .map(|(name, _, about)| row(name, "", (*about).to_owned(), false)),
        )
        .chain(
            r.types
                .iter()
                .map(|t| row(&t.key, &t.label, t.description.clone(), true)),
        )
        .chain(
            r.topics
                .iter()
                .map(|t| row(&t.name, &t.label, t.description.clone(), true)),
        )
        .collect();
    for m in r.modules.iter().filter(|m| m.installed) {
        for k in m.blueprint.consumes.iter().chain(&m.blueprint.produces) {
            if !out.iter().any(|o| &o.key == k) {
                let about = format!("A kind named by the module {}.", m.blueprint.name);
                out.push(row(k, "", about, true));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The graph
// ---------------------------------------------------------------------------------------------

/// A module on the map.
#[derive(Clone, Debug, Serialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    pub installed: bool,
    pub required: bool,
    pub consumes: Vec<String>,
    pub produces: Vec<String>,
    /// Agents assigned to it (none: any agent that holds the permissions may work it).
    pub agents: usize,
    /// Who sits in its worker place (`usecases::seats`): `agent:<key id>` or
    /// `src:<capability id>`; empty when nobody does.
    pub seat: Vec<String>,
    /// Whether the capabilities its requirements name are connected.
    pub ready: bool,
    /// The pending work items that are this module's to do (`work.pending`, as the caller sees
    /// it), records waiting excepted.
    pub work: u64,
    /// Everything that waits in it, by whom it waits for and what it is (`message`, `order`,
    /// `idea`, ...): its pending work, what waits at its inputs, the orders held at a stage and
    /// the ideas nobody decided.
    pub waits: Vec<Waits>,
    /// What waits at its inputs, by kind.
    pub inputs: Vec<Input>,
    /// The inputs and outputs that may be taken off (`flow.port_set`): those a person added to a
    /// builtin module, all of a workspace's own.
    pub added_inputs: Vec<String>,
    pub added_outputs: Vec<String>,
    /// The types a builtin module works by itself, with nobody in its place (`usecases::intake`).
    pub works: Vec<&'static str>,
    /// The connection kinds its requirements admit: what a person may connect for it (the map
    /// offers only these when a source is added from the module).
    pub accepts: Vec<&'static str>,
    /// The topics between it and the accounts it acts through (`usecases::places`).
    pub connection: super::places::Connection,
}

/// How many of one kind of thing wait in a module for one party, so the count can be said with its
/// noun.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Waits {
    /// `person`: theirs to do; `agent`: an agent takes it; `list`: a stock nobody has to work off.
    pub who: WaitsFor,
    /// `work::waiting_unit`, `order`, `idea`, or `record` for the shared records.
    pub unit: &'static str,
    pub count: u64,
}

/// What waits at one input of a module.
#[derive(Clone, Debug, Serialize)]
pub struct Input {
    pub kind: String,
    pub waiting: u64,
    /// The installed modules that feed it.
    pub from: Vec<String>,
}

/// One kind flowing from one installed module into another.
#[derive(Clone, Debug, Serialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: String,
    /// Both ends are builtin: it is one of their own paths, not shared records.
    pub native: bool,
    /// How many records wait on it; `None` when the count is the consumer's for the kind as a
    /// whole and cannot be told apart by producer (its input says it).
    pub waiting: Option<u64>,
    /// How many records of the kind its producer put down in the last [`MOVED_DAYS`] days: what
    /// really went along it. `None` when that builtin producer keeps no record of the kind (its
    /// own path is not counted yet).
    pub moved: Option<u64>,
    /// It carries results back to past results: drawn as a feedback loop, not along the chain.
    pub feedback: bool,
    /// What flows along it is spent only once a person approves it (an ad campaign).
    pub approval: bool,
}

/// Builtin pairs whose kinds match by name but between which the code passes nothing: an email
/// reply or a call is not what an ad campaign is planned from (`ads::claim_inputs` reads the
/// calendar's posts and results only), and the ideas take a brief from outside, not a post a note
/// asks for. Drawn, they made a path the work never takes.
pub const NOT_NATIVE: &[(&str, &str, &str)] = &[
    ("outreach", "ads", kind::ENGAGEMENT),
    ("calls", "ads", kind::ENGAGEMENT),
    ("strategy", "ideas", kind::BRIEF),
];

/// The inputs a builtin module reads from whatever the map connects to it (`flow::arrived`), not
/// from one named module: any producer whose records are of the kind feeds them, and a link a
/// person takes off stops it.
pub const READ_BY_CONNECTION: &[(&str, &str)] = &[
    (modules::ADS, kind::POST),
    (modules::ADS, kind::RESULT),
    (modules::ADS, kind::ENGAGEMENT),
];

/// How a module's own code asks about its input on `topic`, for the rows Jeeta's own modules keep
/// of that type in their tables (ideas, files, packages, prospects): `None` when they come in,
/// else the module whose line to `to` a person took off the map. The caller names itself and the
/// type; which module writes it is the catalog's to know, or `writer`'s own when the row says
/// who put it down. An output a person added brings records, not rows, so it keeps no line here on.
/// A type no builtin module writes is never off.
pub(crate) fn off(
    registry: Option<&Value>,
    to: &str,
    topic: &str,
    writer: Option<&str>,
) -> Result<Option<String>, AppError> {
    let r = modules::resolve(registry.cloned())?;
    let mut writers = r
        .modules
        .iter()
        .filter(|m| m.blueprint.builtin && m.blueprint.id != to)
        .filter(|m| match writer {
            // A cut of a module since removed holds nothing back: nobody could take it off.
            Some(w) => m.installed && m.blueprint.id == w,
            None => {
                m.blueprint.produces.iter().any(|k| k == topic)
                    && r.port(&m.blueprint.id, topic, Side::Output).is_none()
            }
        })
        .map(|m| m.blueprint.id.clone())
        .peekable();
    let first = writers.peek().cloned();
    Ok(if writers.any(|w| !r.is_topic_cut(&w, to, topic)) {
        None
    } else {
        first
    })
}

/// Whether the rows of `topic` come in to `to` ([`off`]).
pub(crate) fn hears(registry: Option<&Value>, to: &str, topic: &str) -> Result<bool, AppError> {
    Ok(off(registry, to, topic, None)?.is_none())
}

/// Whether what `writer` puts down on `topic` comes in to `to` ([`off`]).
pub(crate) async fn hears_from(
    repos: &mut dyn TenantRepos,
    to: &str,
    topic: &str,
    writer: &str,
) -> Result<bool, AppError> {
    let registry = repos.workspace().module_registry().await?;
    Ok(off(registry.as_ref(), to, topic, Some(writer))?.is_none())
}

/// `CONFLICT` with `reason: line_off` when `topic` does not come in to `to` ([`off`]).
pub(crate) async fn refuse_if_off(
    repos: &mut dyn TenantRepos,
    to: &str,
    topic: &str,
    writer: Option<&str>,
) -> Result<(), AppError> {
    let registry = repos.workspace().module_registry().await?;
    match off(registry.as_ref(), to, topic, writer)? {
        None => Ok(()),
        Some(from) => Err(AppError {
            details: json!({"reason": "line_off", "from": from, "to": to}),
            ..AppError::conflict("this line is taken off the map")
        }),
    }
}

/// Whether the knowledge base's line to `module` is on the map: its cards and open notes reach
/// the module's work along it. The rules (prohibitions) and settings are not knowledge passed on:
/// they hold whatever the map says.
pub(crate) async fn knowledge_on(
    repos: &mut dyn TenantRepos,
    module: &str,
) -> Result<bool, AppError> {
    hears_from(repos, module, kind::KNOWLEDGE, modules::STRATEGY).await
}

/// Whether `kind` goes from installed `a` to installed `b` on the map: `a` produces it, `b`
/// takes it, no person took the link off, and, between two builtin modules a person did not
/// link, it is one of `b`'s own inputs and not a pair whose code passes nothing ([`NOT_NATIVE`]).
pub(crate) fn connects(r: &Registry, a: &WorkspaceModule, b: &WorkspaceModule, kind: &str) -> bool {
    let (from, to) = (a.blueprint.id.as_str(), b.blueprint.id.as_str());
    if from == to
        || !a.installed
        || !b.installed
        || r.is_topic_cut(from, to, kind)
        || !a.blueprint.produces.iter().any(|k| k == kind)
        || !b.blueprint.consumes.iter().any(|k| k == kind)
    {
        return false;
    }
    if !a.blueprint.builtin || !b.blueprint.builtin || r.is_added(from, to, kind) {
        return true;
    }
    let own = modules::catalog()
        .into_iter()
        .find(|c| c.id == to)
        .is_some_and(|c| c.consumes.iter().any(|k| k == kind));
    own && !NOT_NATIVE.contains(&(from, to, kind))
}

/// The window [`Edge::moved`] counts, in days.
pub const MOVED_DAYS: i64 = 7;

/// The kinds each builtin module puts down as shared records as it works (`put_builtin`).
pub const RECORDED: &[(&str, &str)] = &[
    ("strategy", kind::KNOWLEDGE),
    ("ideas", kind::IDEA),
    ("results", kind::LEARNING),
    ("materials", kind::MATERIAL),
    ("materials", kind::OLAY),
    ("content", kind::CONTENT_PACKAGE),
    ("social", kind::POST),
    ("social", kind::RESULT),
    ("ads", kind::RESULT),
    ("ads", kind::LEAD),
    ("inbox", kind::SALE),
    ("inbox", kind::PERSON),
    ("inbox", kind::ENGAGEMENT),
    ("inbox", kind::REPLY),
    ("inbox", kind::LEAD),
    ("strategy", kind::BRIEF),
    ("prospects", kind::LEAD),
    ("outreach", kind::REPLY),
    ("calls", kind::ENGAGEMENT),
    ("design", kind::DESIGN_KIND),
    ("sales", kind::ORDER),
];

/// Whether what `b` gives to topic `kind` is put down as shared records, so that it can be counted.
pub(crate) fn is_recorded(b: &modules::Blueprint, kind: &str) -> bool {
    !b.builtin || RECORDED.contains(&(b.id.as_str(), kind))
}

/// A loose end of an installed module: an input nothing installed feeds, or an output nothing
/// installed takes.
#[derive(Clone, Debug, Serialize)]
pub struct LooseEnd {
    pub module: String,
    pub kind: String,
    pub side: Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Input,
    Output,
}

impl Side {
    /// The topics `b` has on this side.
    pub(crate) fn of(self, b: &mut modules::Blueprint) -> &mut Vec<String> {
        match self {
            Side::Input => &mut b.consumes,
            Side::Output => &mut b.produces,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct GraphOut {
    pub kinds: Vec<KindOut>,
    /// Every module of the registry: the installed ones first, in registry order.
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub loose: Vec<LooseEnd>,
    /// The connected MCP tools Jeeta calls with a module's inbox (`usecases::flow_run`).
    pub runners: Vec<super::flow_run::RunnerOut>,
    /// The links a person took off the map; a person can put them back.
    pub cuts: Vec<modules::Cut>,
    /// The workspace's connected accounts and tools, each with the installed modules it serves:
    /// the sources of the map (an ad account feeds advertising, an inbox line the inbox, a tool
    /// the module it runs for).
    pub sources: Vec<Source>,
    /// What an installed module needs and nothing connected gives yet: a source to connect.
    pub wants: Vec<Want>,
    /// How a person arranged the map (`flow.canvas_set`), for every device; `null` until then.
    pub canvas: Option<serde_json::Value>,
    /// Its lines of work, each alone: found from what really passes, and saved by somebody
    /// (`flow.view_save`).
    pub views: Vec<super::flow_views::ViewOut>,
    /// The agents and models that work the modules: sources of the map too.
    pub workers: Vec<Worker>,
    /// The agents and sources on a topic by themselves (`usecases::outside`); their lines are
    /// among `edges`.
    pub outside: Vec<outside::Outside>,
    /// The workspace's services, with who answers and who asks each (`usecases::services`).
    pub services: Vec<super::services::ServiceOut>,
}

/// A connected account or tool on the map.
#[derive(Clone, Debug, Serialize)]
pub struct Source {
    pub capability_id: jt_capability::CapabilityId,
    pub name: String,
    pub kind_key: String,
    /// Its kind's group key (`ads`, `messaging`, `tool`, ...).
    pub group: Option<&'static str>,
    pub status: jt_capability::StoredStatus,
    /// The installed modules it serves.
    pub feeds: Vec<String>,
    /// Those of `feeds` a person linked it to on the map (`flow.wire` from `src:<id>`), which a
    /// person may take off again; the rest follow from the modules' requirements and runners.
    pub linked: Vec<String>,
    /// The installed modules whose worker place it sits in (`usecases::seats`).
    pub seats: Vec<String>,
    /// What it is to each module of `feeds` and `seats`, and on which topic it stands there.
    pub stands: Vec<super::places::Stand>,
}

/// What works the modules without being a connected account: an agent that calls in with an API
/// key (a scheduled run, or one a person starts) and a model the platform asks on a module's
/// behalf. Each is a source on the map, linked to the modules it actually worked.
#[derive(Clone, Debug, Serialize)]
pub struct Worker {
    /// `agent:<api key id>` or `model:<use>`.
    pub id: String,
    pub kind: WorkerKind,
    pub name: String,
    /// The model's id, for a model.
    pub model: Option<String>,
    /// How often it calls in, learned from its own check-ins: a scheduled agent.
    pub every_minutes: Option<u32>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
    /// Its tool calls in the last [`MOVED_DAYS`] days.
    pub calls: u64,
    /// The installed modules it worked in that time, or is assigned to.
    pub feeds: Vec<String>,
    /// The installed modules whose worker place it sits in (`usecases::seats`): a person put it
    /// there on the map.
    pub seats: Vec<String>,
    /// When it last worked in each module, of the last [`MOVED_DAYS`] days.
    pub worked: Vec<Worked>,
}

/// A worker's last call for one module's work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Worked {
    pub module: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerKind {
    Agent,
    Model,
}

/// The module whose work an agent's tool does, as the modules declare their tools
/// (`usecases::seats::MODULE_TOOLS`; the ledger's older entries hold the dotted spelling
/// `jeeta.<area>.<verb>`, the same tool). Tools every agent shares (check-in, its identity, the knowledge base)
/// and the workspace's own (keys, the ledger, connections) answer `None`.
pub fn tool_module(tool: &str) -> Option<&'static str> {
    super::seats::modules_of_tool(tool).first().copied()
}

/// An unmet requirement of an installed module: any one of `kinds` connected meets it.
#[derive(Clone, Debug, Serialize)]
pub struct Want {
    pub module: String,
    pub requirement: String,
    pub kinds: Vec<&'static str>,
}

/// The producer of the records given straight to `module` ([`give`]).
pub(crate) fn given_to(module: &str) -> String {
    // A producer has at most 64 characters, as a module's id does.
    if GIVEN.len() + module.len() <= 64 {
        format!("{GIVEN}{module}")
    } else {
        format!("{GIVEN}{}", &hash_token(module)[..32])
    }
}

/// Whether what registry module or past module `from` writes to `kind` is not heard by `m`: a
/// person took the line off, or both are builtin and nobody added the way between them (what
/// builtin modules give each other by their own paths waits there, not in the inbox).
fn unheard(r: &Registry, m: &WorkspaceModule, from: &str, kind: &str) -> bool {
    let to = m.blueprint.id.as_str();
    if r.is_topic_cut(from, to, kind) {
        return true;
    }
    match r.modules.iter().find(|p| p.blueprint.id == from) {
        Some(p) => m.blueprint.builtin && p.blueprint.builtin && !r.is_added(from, to, kind),
        None => modules::RETIRED.contains(&from),
    }
}

/// The outside nodes whose line to `to` a person took off.
fn cut_outside<'a>(r: &'a Registry, to: &'a str) -> impl Iterator<Item = &'a str> {
    let into = r
        .cuts
        .iter()
        .filter(move |c| c.to == to && c.topic.is_none());
    into.map(|c| c.from.as_str())
        .filter(|from| outside::who(from).is_some())
}

/// What `m`'s inbox listens to: each topic it takes, whoever writes to it, except those
/// [`unheard`]; an input added "from now on" from its moment only.
pub(crate) fn feeds(r: &Registry, m: &WorkspaceModule) -> Vec<Feed> {
    m.blueprint
        .consumes
        .iter()
        .map(|kind| Feed {
            kind: kind.clone(),
            not_from: r
                .modules
                .iter()
                .map(|p| p.blueprint.id.as_str())
                .chain(modules::RETIRED.iter().copied())
                .filter(|from| *from != m.blueprint.id && unheard(r, m, from, kind))
                .chain(cut_outside(r, &m.blueprint.id))
                .map(str::to_owned)
                .collect(),
            since: r
                .port(&m.blueprint.id, kind, Side::Input)
                .and_then(|p| p.since),
        })
        .collect()
}

/// What waits for each installed module that consumes something, by producer and kind.
pub(crate) async fn inbox_counts(
    repos: &mut dyn TenantRepos,
) -> Result<Vec<(String, Vec<WaitingCount>)>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let asks: Vec<(String, String, Vec<Feed>)> = ends(&r)
        .iter()
        .filter(|m| !m.blueprint.consumes.is_empty())
        .map(|m| {
            let id = m.blueprint.id.clone();
            (id.clone(), given_to(&id), feeds(&r, m))
        })
        .collect();
    let to: Vec<Listening<'_>> = asks
        .iter()
        .map(|(consumer, given, feeds)| Listening {
            consumer,
            given,
            feeds,
        })
        .collect();
    let counts = repos.flow().waiting_counts_each(&to).await?;
    Ok(asks.into_iter().map(|(id, ..)| id).zip(counts).collect())
}

/// The map: every module, the edges their declarations give between the installed ones, what
/// waits where, and the loose ends. Needs `workspace.read`; counts what the caller can see.
pub async fn graph(deps: &Deps, ctx: &Ctx) -> Result<GraphOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    // Each of these opens and ends its own bundle: never two at once.
    let listed = modules::list(deps, ctx).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let waiting = inbox_counts(repos.as_mut()).await?;
    let runners = super::flow_run::runners(repos.as_mut()).await?;
    let made = repos
        .flow()
        .produced_counts(ctx.now - time::Duration::days(MOVED_DAYS))
        .await?;
    let registry = modules::resolve(repos.workspace().module_registry().await?)?;
    let outside = outside::standing(repos.as_mut(), &registry).await?;
    let capabilities = repos.capabilities().list(Default::default()).await?;
    let since = ctx.now - time::Duration::days(MOVED_DAYS);
    let tool_calls = repos.ledger().tool_calls_since(since).await?;
    let connections = repos.agent_connections().list().await?;
    let wakes = repos.agent_connections().wakes().await?;
    let keys = repos.api_keys().list().await?;
    let has = |id: &str| {
        listed
            .modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == id)
    };
    // What waits in two modules whose lists are no pending work item.
    let held_orders = if has(modules::SALES) && ctx.require(Permission::InboxWork).is_ok() {
        super::sales::held_orders(repos.as_mut()).await?
    } else {
        0
    };
    let new_ideas = if has(modules::IDEAS) && ctx.require_any(super::ideas::READ).is_ok() {
        repos
            .ideas()
            .list_ideas()
            .await?
            .iter()
            .filter(|i| i.status == IdeaStatus::New)
            .count() as u64
    } else {
        0
    };
    drop(repos);
    let pending = super::work::pending_on_map(deps, ctx, &waiting).await?;

    let installed: Vec<&WorkspaceModule> = listed.modules.iter().filter(|m| m.installed).collect();
    let builtin: BTreeSet<&str> = listed
        .modules
        .iter()
        .filter(|m| m.blueprint.builtin)
        .map(|m| m.blueprint.id.as_str())
        .collect();

    let moved = |b: &modules::Blueprint, k: &str| -> Option<u64> {
        is_recorded(b, k).then(|| {
            made.iter()
                .filter(|c| c.producer == b.id && c.kind == k)
                .map(|c| c.count)
                .sum()
        })
    };
    let ends: Vec<&WorkspaceModule> = installed.iter().copied().chain(&outside).collect();
    let mut edges = Vec::new();
    for a in &ends {
        for b in &ends {
            for k in a
                .blueprint
                .produces
                .iter()
                .filter(|k| connects(&registry, a, b, k))
            {
                let linked = registry.is_added(&a.blueprint.id, &b.blueprint.id, k);
                edges.push(Edge {
                    from: a.blueprint.id.clone(),
                    to: b.blueprint.id.clone(),
                    kind: k.clone(),
                    native: a.blueprint.builtin
                        && b.blueprint.builtin
                        && !linked
                        && !READ_BY_CONNECTION.contains(&(b.blueprint.id.as_str(), k.as_str())),
                    waiting: None,
                    moved: moved(&a.blueprint, k),
                    feedback: b.blueprint.id == modules::RESULTS,
                    approval: b.blueprint.id == modules::ADS,
                });
            }
        }
    }

    // What waits: the builtin paths' pending work, then the shared records.
    let mut work: BTreeMap<&str, u64> = BTreeMap::new();
    let mut native_in: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    let mut waits: BTreeMap<String, BTreeMap<(WaitsFor, &'static str), u64>> = BTreeMap::new();
    let mut wait = |module: &str, who: WaitsFor, unit: &'static str, n: u64| {
        if n > 0 {
            *waits
                .entry(module.to_owned())
                .or_default()
                .entry((who, unit))
                .or_default() += n;
        }
    };
    // What an agent would take, which a person's own list leaves out.
    for kind in &pending.for_agents {
        if let Some(p) = super::work::graph_place(kind) {
            let module = p.input.map_or(p.module, |(to, _)| to);
            let unit = super::work::waiting_unit(kind);
            wait(module, WaitsFor::Agent, unit, p.count);
        }
    }
    // An order held at its stage waits for its customer's payment or word.
    wait(modules::SALES, WaitsFor::List, "order", held_orders);
    wait(modules::IDEAS, WaitsFor::Person, "idea", new_ideas);
    for (to, counts) in &waiting {
        let count = counts.iter().map(|c| c.count).sum();
        wait(to, WaitsFor::Agent, "record", count);
    }
    let for_person = matches!(ctx.actor, jt_ledger::Actor::Human { .. });
    for item in &pending.items {
        if let Some(p) = super::work::graph_place(&item.kind) {
            let who = super::work::waits_for(&item.kind, for_person);
            wait(
                // A stock is counted where it lies, not where it may go.
                match p.input {
                    Some((to, _)) if who != WaitsFor::List => to,
                    _ => p.module,
                },
                who,
                super::work::waiting_unit(&item.kind),
                p.count,
            );
            match p.input {
                Some((to, k)) => *native_in.entry((to, k)).or_default() += p.count,
                None => *work.entry(p.module).or_default() += p.count,
            }
        }
    }
    let mut inputs: BTreeMap<(String, String), u64> = BTreeMap::new();
    for ((to, k), n) in &native_in {
        *inputs.entry(((*to).into(), (*k).into())).or_default() += n;
        // On the edge only when one builtin module feeds the kind: else it is the input's.
        let mut feeding: Vec<&mut Edge> = edges
            .iter_mut()
            .filter(|e| e.native && e.to == *to && e.kind == *k)
            .collect();
        if let [only] = feeding.as_mut_slice() {
            only.waiting = Some(only.waiting.unwrap_or(0) + n);
        }
    }
    for (to, counts) in &waiting {
        for c in counts {
            *inputs.entry((to.clone(), c.kind.clone())).or_default() += c.count;
            if let Some(e) = edges
                .iter_mut()
                .find(|e| e.from == c.producer && e.to == *to && e.kind == c.kind)
            {
                e.waiting = Some(e.waiting.unwrap_or(0) + c.count);
            }
        }
    }
    // A shared edge with nothing waiting says 0, not "unknown".
    for e in edges
        .iter_mut()
        .filter(|e| !e.native && e.waiting.is_none())
    {
        e.waiting = Some(0);
    }
    for e in edges.iter_mut().filter(|e| e.native && e.waiting.is_none()) {
        if edges_into_count(&native_in, &e.to, &e.kind) == 0 {
            e.waiting = Some(0);
        }
    }

    let mut loose = Vec::new();
    for m in &installed {
        // What its accounts bring and carry has its other end already.
        let (brings, carries) = super::places::carried(&m.blueprint);
        for k in &m.blueprint.consumes {
            if !brings.iter().any(|b| b == k)
                && !edges.iter().any(|e| e.to == m.blueprint.id && e.kind == *k)
            {
                loose.push(LooseEnd {
                    module: m.blueprint.id.clone(),
                    kind: k.clone(),
                    side: Side::Input,
                });
            }
        }
        for k in &m.blueprint.produces {
            if brings.iter().chain(&carries).any(|c| c == k) {
                continue;
            }
            if !edges
                .iter()
                .any(|e| e.from == m.blueprint.id && e.kind == *k)
            {
                loose.push(LooseEnd {
                    module: m.blueprint.id.clone(),
                    kind: k.clone(),
                    side: Side::Output,
                });
            }
        }
    }

    let inputs_of = |m: &WorkspaceModule| -> Vec<Input> {
        let id = m.blueprint.id.as_str();
        let one = |k: &String| Input {
            kind: k.clone(),
            waiting: inputs
                .get(&(id.to_owned(), k.clone()))
                .copied()
                .unwrap_or(0),
            from: edges
                .iter()
                .filter(|e| e.to == id && e.kind == *k)
                .map(|e| e.from.clone())
                .collect(),
        };
        m.blueprint.consumes.iter().map(one).collect()
    };
    let outside: Vec<outside::Outside> = outside
        .iter()
        .map(|n| outside::Outside {
            id: n.blueprint.id.clone(),
            name: n.blueprint.name.clone(),
            inputs: inputs_of(n),
            outputs: n.blueprint.produces.clone(),
        })
        .collect();
    let mut nodes: Vec<Node> = listed
        .modules
        .iter()
        .map(|m| {
            let id = m.blueprint.id.as_str();
            Node {
                id: id.to_owned(),
                name: m.blueprint.name.clone(),
                description: m.blueprint.description.clone(),
                builtin: m.blueprint.builtin,
                installed: m.installed,
                required: m.required,
                consumes: m.blueprint.consumes.clone(),
                produces: m.blueprint.produces.clone(),
                agents: m.config.agent_ids.len() + m.config.seat.len(),
                seat: m.config.seat.clone(),
                ready: listed.availability.get(id).is_none_or(|a| a.ready),
                work: if builtin.contains(id) {
                    work.get(id).copied().unwrap_or(0)
                } else {
                    0
                },
                waits: if m.installed {
                    waits
                        .get(id)
                        .into_iter()
                        .flatten()
                        .map(|((who, unit), count)| Waits {
                            who: *who,
                            unit,
                            count: *count,
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                inputs: if m.installed {
                    inputs_of(m)
                } else {
                    Vec::new()
                },
                added_inputs: super::topics::added(&registry, m, Side::Input),
                added_outputs: super::topics::added(&registry, m, Side::Output),
                works: super::intake::works(&m.blueprint.id),
                accepts: {
                    let mut kinds: Vec<&'static str> = m
                        .blueprint
                        .requirements
                        .iter()
                        .filter_map(|line| jt_capability::Requirement::parse(line))
                        .flat_map(|req| req.kind_keys())
                        .collect();
                    kinds.sort_unstable();
                    kinds.dedup();
                    kinds
                },
                connection: {
                    let (brings, carries) = super::places::carried(&m.blueprint);
                    let along = |topics: Vec<&str>| -> Vec<super::places::Carried> {
                        topics
                            .into_iter()
                            .map(|k| super::places::Carried {
                                kind: k.to_owned(),
                                moved: moved(&m.blueprint, k),
                            })
                            .collect()
                    };
                    super::places::Connection {
                        brings: along(brings),
                        carries: along(carries),
                    }
                },
            }
        })
        .collect();
    nodes.sort_by_key(|n| !n.installed);

    let mut sources = Vec::new();
    for c in capabilities
        .iter()
        .filter(|c| c.status != jt_capability::StoredStatus::Retired)
    {
        let mut feeds: Vec<String> = installed
            .iter()
            .filter(|m| super::places::asks_for(&m.blueprint, &c.kind_key))
            .map(|m| m.blueprint.id.clone())
            .collect();
        for r in runners.iter().filter(|r| r.capability_id == c.id) {
            let own = outside::who(&r.runner.module_id).is_some();
            if r.runner.enabled && !own && !feeds.contains(&r.runner.module_id) {
                feeds.push(r.runner.module_id.clone());
            }
        }
        // The modules a person linked it to: a source need not do any one module's work.
        let linked: Vec<String> = installed
            .iter()
            .filter(|m| m.config.capability_ids.contains(&c.id))
            .map(|m| m.blueprint.id.clone())
            .collect();
        for m in &linked {
            if !feeds.contains(m) {
                feeds.push(m.clone());
            }
        }
        let seats: Vec<String> = installed
            .iter()
            .filter(|m| {
                m.config
                    .seat
                    .contains(&format!("{}{}", super::seats::SOURCE_PREFIX, c.id.0))
            })
            .map(|m| m.blueprint.id.clone())
            .collect();
        let runs = |id: &str| {
            runners
                .iter()
                .any(|r| r.capability_id == c.id && r.runner.enabled && r.runner.module_id == id)
        };
        let stands = installed
            .iter()
            .filter(|m| feeds.contains(&m.blueprint.id) || seats.contains(&m.blueprint.id))
            .map(|m| {
                use super::places::{Role, Stand, acts_through, place_of};
                let id = &m.blueprint.id;
                let (role, place) = if acts_through(&m.blueprint, &c.kind_key) {
                    (Role::Connection, None)
                } else if seats.contains(id) || runs(id) {
                    (Role::Worker, None)
                } else {
                    (Role::Source, place_of(&registry, m, c.id))
                };
                Stand {
                    module: id.clone(),
                    role,
                    side: place.as_ref().map(|p| p.side),
                    topic: place.map(|p| p.topic),
                }
            })
            .collect();
        sources.push(Source {
            capability_id: c.id,
            name: c.name.clone(),
            kind_key: c.kind_key.clone(),
            group: jt_capability::CapabilityKind::parse(&c.kind_key).map(|k| k.group.key()),
            status: c.status,
            feeds,
            linked,
            seats,
            stands,
        });
    }
    let mut wants = Vec::new();
    for m in &installed {
        if let Some(a) = listed.availability.get(&m.blueprint.id) {
            for line in &a.missing {
                if let Some(req) = jt_capability::Requirement::parse(line) {
                    wants.push(Want {
                        module: m.blueprint.id.clone(),
                        requirement: line.clone(),
                        kinds: req.kind_keys(),
                    });
                }
            }
        }
    }
    let workers = workers(
        deps,
        &installed,
        &Agents {
            keys: &keys,
            connections: &connections,
            tool_calls: &tool_calls,
            wakes: &wakes,
        },
        &outside,
        since,
    );
    let services = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        super::services::listed(repos.as_mut(), &registry, ctx.now).await?
    };
    Ok(GraphOut {
        views: super::flow_views::listed(&registry, &nodes, &edges),
        services,
        kinds: kinds_of(&registry),
        nodes,
        edges,
        loose,
        runners,
        cuts: registry.cuts,
        sources,
        wants,
        canvas: registry.canvas,
        workers,
        outside,
    })
}

fn edges_into_count(native_in: &BTreeMap<(&str, &str), u64>, to: &str, kind: &str) -> u64 {
    native_in
        .iter()
        .filter(|((t, k), _)| *t == to && *k == kind)
        .map(|(_, n)| *n)
        .sum()
}

// ---------------------------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------------------------

/// A record as the use cases show it, with the reader's module's mark when it has one.
#[derive(Clone, Debug, Serialize)]
pub struct RecordOut {
    pub id: Uuid,
    pub kind: String,
    pub producer: String,
    pub title: String,
    pub summary: String,
    pub link: Option<String>,
    pub data: Value,
    pub inputs: Vec<Uuid>,
    pub created_by: Actor,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<FlowReceiptRow>,
}

impl RecordOut {
    fn of(r: FlowRecordRow, receipt: Option<FlowReceiptRow>) -> Self {
        Self {
            id: r.id,
            kind: r.kind,
            producer: r.producer,
            title: r.title,
            summary: r.summary,
            link: r.link,
            data: r.data,
            inputs: r.inputs,
            created_by: r.created_by,
            created_at: r.created_at,
            receipt,
        }
    }
}

/// Which of a module's records to list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordsView {
    /// What waits for it, the oldest first.
    Inbox,
    /// What it put down, the newest first.
    Produced,
    /// What it marked, with its mark, the latest first.
    Received,
    /// What came in to it along its connections lately (`arrived`, the rule a builtin module
    /// reads its inputs by), the newest first of each kind: what its screen shows it is fed by,
    /// marked or not. Nothing once the line is cut.
    Arrived,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordsInput {
    /// Empty: the calling agent itself, with no module (`usecases::outside`).
    #[serde(default)]
    pub module_id: String,
    pub view: RecordsView,
    /// Of the inbox, one topic only.
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordsOut {
    pub module_id: String,
    pub view: RecordsView,
    pub records: Vec<RecordOut>,
}

fn module<'a>(r: &'a Registry, id: &str) -> Result<&'a WorkspaceModule, AppError> {
    r.modules
        .iter()
        .find(|m| m.blueprint.id == id)
        .ok_or_else(|| AppError::not_found("unknown module"))
}

/// `NOT_FOUND` unless `id` is a module's or an outside node's, still at work or not.
fn past(r: &Registry, id: &str) -> Result<(), AppError> {
    match outside::who(id) {
        Some(_) => Ok(()),
        None => module(r, id).map(|_| ()),
    }
}

/// Installed module or outside node `id`.
pub(crate) fn installed(r: &Registry, id: &str) -> Result<WorkspaceModule, AppError> {
    if let Some(n) = outside::node(r, id) {
        return Ok(n);
    }
    let m = module(r, id)?;
    if !m.installed {
        return Err(AppError::module_not_installed(id));
    }
    Ok(m.clone())
}

/// Every end a line may have: the installed modules, then the outside nodes.
pub(crate) fn ends(r: &Registry) -> Vec<WorkspaceModule> {
    let modules = r.modules.iter().filter(|m| m.installed).cloned();
    modules.chain(outside::nodes(r)).collect()
}

/// An agent works a module only when it sits on it, or when nobody does or everyone seated there
/// stopped coming (`usecases::seats`).
pub(crate) async fn assigned(
    repos: &mut dyn TenantRepos,
    m: &WorkspaceModule,
    ctx: &Ctx,
) -> Result<(), AppError> {
    let Some(agent) = ctx.agent_connection_id else {
        return Ok(());
    };
    let key = super::seats::key_of(repos, ctx).await?;
    let mut m = m.clone();
    let own = outside::who(&m.blueprint.id).is_some();
    if !own && !super::seats::works(&m, agent, key) {
        super::seats::release_absent(repos, [&mut m], ctx.now).await?;
    }
    if super::seats::works(&m, agent, key) {
        return Ok(());
    }
    // Whoever sits on a copy of the module works its records too.
    let standing = modules::load(repos).await?.all_standing();
    let on_a_copy = standing.iter().any(|(id, c)| {
        super::copies::is_copy(id)
            && c.blueprint.id == m.blueprint.id
            && super::seats::seated(c, agent, key)
    });
    if on_a_copy {
        return Ok(());
    }
    Err(AppError {
        details: json!({"reason":"module_not_assigned","module":m.blueprint.id}),
        ..AppError::forbidden("this agent is not assigned to the module")
    })
}

/// A module's inbox, what it produced, or what it marked. Needs `workspace.read`.
pub async fn records(deps: &Deps, ctx: &Ctx, input: RecordsInput) -> Result<RecordsOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let limit = input.limit.unwrap_or(50).clamp(1, MAX_FLOW_PAGE);
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let id = outside::named(repos.as_mut(), ctx, input.module_id).await?;
    let input = RecordsInput {
        module_id: id,
        ..input
    };
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let records = match input.view {
        RecordsView::Inbox => {
            let m = installed(&r, &input.module_id)?;
            let mut feeds = feeds(&r, &m);
            if let Some(topic) = &input.topic {
                feeds.retain(|f| f.kind == *topic);
            }
            repos
                .flow()
                .inbox(
                    Listening {
                        consumer: &input.module_id,
                        given: &given_to(&input.module_id),
                        feeds: &feeds,
                    },
                    limit,
                )
                .await?
                .into_iter()
                .map(|r| RecordOut::of(r, None))
                .collect()
        }
        RecordsView::Produced => {
            past(&r, &input.module_id)?;
            repos
                .flow()
                .produced(&input.module_id, limit)
                .await?
                .into_iter()
                .map(|r| RecordOut::of(r, None))
                .collect()
        }
        RecordsView::Received => {
            past(&r, &input.module_id)?;
            repos
                .flow()
                .received(&input.module_id, limit)
                .await?
                .into_iter()
                .map(|(r, c)| RecordOut::of(r, Some(c)))
                .collect()
        }
        RecordsView::Arrived => {
            let m = installed(&r, &input.module_id)?;
            let takes: Vec<String> = m.blueprint.consumes.clone();
            let takes: Vec<&str> = takes.iter().map(String::as_str).collect();
            let mut got = arrived(
                repos.as_mut(),
                &input.module_id,
                &takes,
                ctx.now - time::Duration::days(super::flow_context::ARRIVED_DAYS),
                limit as usize,
            )
            .await?;
            got.sort_by_key(|o| std::cmp::Reverse(o.created_at));
            got.truncate(limit as usize);
            got
        }
    };
    Ok(RecordsOut {
        module_id: input.module_id,
        view: input.view,
        records,
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmitInput {
    /// The producing module; empty: the calling agent itself, with no module
    /// (`usecases::outside`).
    #[serde(default)]
    pub module_id: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub data: Option<Value>,
    /// The records it was made from.
    #[serde(default)]
    pub inputs: Vec<Uuid>,
    /// The producer's idempotency key: the same key and the same record answer the first put.
    pub request_key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct EmitOut {
    pub record: RecordOut,
    /// `false` when the request key had put down this record already.
    pub created: bool,
    /// The installed modules it now waits for.
    pub consumers: Vec<String>,
    /// What a consumer made of it already: a builtin module that works such a record by itself
    /// marks it at once, used or skipped with the reason (`usecases::intake`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub receipts: Vec<FlowReceiptRow>,
}

fn field(field: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field":field}))
}

fn text_ok(v: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&v.chars().count())
        && !v.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// A link a record may carry: a panel path (`/…`, not `//…`) or an `https` URL.
fn link_ok(link: &str) -> bool {
    if link.chars().count() > 2000 || link.chars().any(char::is_control) {
        return false;
    }
    if link.starts_with('/') {
        return !link.starts_with("//") && !link.contains('\\');
    }
    url::Url::parse(link).is_ok_and(|u| u.scheme() == "https" && u.host().is_some())
}

/// The installed modules, agents and tools other than `producer` in whose inbox its records of `kind`
/// wait.
pub(crate) fn consumers_of(r: &Registry, producer: &str, kind: &str) -> Vec<String> {
    ends(r)
        .iter()
        .filter(|m| {
            m.blueprint.id != producer
                && m.blueprint.consumes.iter().any(|k| k == kind)
                && !unheard(r, m, producer, kind)
        })
        .map(|m| m.blueprint.id.clone())
        .collect()
}

/// A record's own fields as [`emit`] and [`give`] take them, judged apart from any module.
fn judged(mut input: EmitInput) -> Result<(EmitInput, Value), AppError> {
    if !kind_ok(&input.kind) {
        return Err(AppError::validation(
            "unknown record kind",
            json!({"field":"kind","kinds":kind_keys()}),
        ));
    }
    if !text_ok(input.title.trim(), 1, 200) {
        return Err(field("title", "a title of 1 to 200 characters"));
    }
    if !text_ok(&input.summary, 0, 4000) {
        return Err(field("summary", "a summary of at most 4000 characters"));
    }
    if !text_ok(input.request_key.trim(), 1, 200) {
        return Err(field("request_key", "a request key of 1 to 200 characters"));
    }
    if input.link.as_deref().is_some_and(|l| !link_ok(l)) {
        return Err(field("link", "a panel path or an https URL"));
    }
    let data = input.data.take().unwrap_or_else(|| json!({}));
    if !data.is_object()
        || serde_json::to_string(&data).map_or(true, |s| s.len() > MAX_FLOW_DATA_BYTES)
    {
        return Err(field("data", "an object of at most 32 KiB"));
    }
    input.inputs.sort();
    input.inputs.dedup();
    if input.inputs.len() > MAX_FLOW_INPUTS {
        return Err(field("inputs", "at most 100 records"));
    }
    Ok((input, data))
}

/// Puts `input` down under `producer` for `consumers`, once its kind is known to be the module's:
/// the kind's format holds, the records it was made from exist, and the same request key answers
/// the first put.
async fn put_down(
    mut repos: Box<dyn TenantRepos>,
    ctx: &Ctx,
    r: &Registry,
    producer: String,
    input: EmitInput,
    mut data: Value,
    consumers: Vec<String>,
) -> Result<EmitOut, AppError> {
    super::formats::same(super::topics::type_of(r, &input.kind), &mut data);
    if let Some(fields) = super::formats::of(r, &input.kind) {
        let wrong = super::formats::check(&fields, &data);
        if !wrong.is_empty() {
            return Err(AppError::validation(
                "the record does not fit its kind's format",
                json!({"field":"data","kind":input.kind,"wrong":wrong,"format":fields}),
            ));
        }
    }
    for id in &input.inputs {
        if repos.flow().find_record(*id).await?.is_none() {
            return Err(AppError::validation(
                "an input record does not exist",
                json!({"field":"inputs","record_id":id}),
            ));
        }
    }
    let request_key = input.request_key.trim().to_owned();
    let row = FlowRecordRow {
        id: social::planner::stable_id(
            ctx.workspace_id,
            &format!("flow.record:{producer}:{request_key}"),
        ),
        kind: input.kind,
        producer,
        title: input.title.trim().to_owned(),
        summary: input.summary,
        link: input.link,
        data,
        inputs: input.inputs,
        request_key: request_key.clone(),
        created_by: ctx.actor.clone(),
        created_at: ctx.now,
    };
    if let Some(old) = repos
        .flow()
        .find_by_request(&row.producer, &request_key)
        .await?
    {
        // One stored under a single name of a field is still the same record.
        let mut kept = old.data.clone();
        super::formats::same(super::topics::type_of(r, &old.kind), &mut kept);
        let same = old.kind == row.kind
            && old.title == row.title
            && old.summary == row.summary
            && old.link == row.link
            && kept == row.data
            && old.inputs == row.inputs;
        if !same {
            return Err(AppError::conflict("request key payload mismatch"));
        }
        return Ok(EmitOut {
            record: RecordOut::of(old, None),
            created: false,
            consumers,
            receipts: vec![],
        });
    }
    repos.flow().insert_record(&row).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "flow.record_put",
            "flow_record",
            row.id,
            json!({"module_id":row.producer,"kind":row.kind,"inputs":row.inputs.len()}),
        )?)
        .await?;
    repos.commit().await?;
    Ok(EmitOut {
        record: RecordOut::of(row, None),
        created: true,
        consumers,
        receipts: vec![],
    })
}

/// `out` once the builtin modules it waits for took it in, with their marks.
async fn taken(deps: &Deps, ctx: &Ctx, mut out: EmitOut) -> Result<EmitOut, AppError> {
    super::intake::after(deps, ctx, &out.consumers).await;
    out.receipts = deps
        .uow
        .tenant(ctx.workspace_id)
        .await?
        .flow()
        .receipts(out.record.id)
        .await?;
    Ok(out)
}

/// Puts down a record a module produced, for the modules that consume its kind. Needs
/// `flow.work`; the module must be installed and declare the kind among what it produces.
pub async fn emit(deps: &Deps, ctx: &Ctx, input: EmitInput) -> Result<EmitOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let (mut input, data) = judged(input)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    input.module_id = outside::named(repos.as_mut(), ctx, input.module_id).await?;
    if outside::who(&input.module_id).is_some() {
        outside::writes(repos.as_mut(), ctx, &input.module_id, &input.kind).await?;
    }
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let m = installed(&r, &input.module_id)?;
    assigned(repos.as_mut(), &m, ctx).await?;
    if !m.blueprint.produces.contains(&input.kind) {
        return Err(AppError::validation(
            "the module does not produce this kind",
            json!({"field":"kind","produces":m.blueprint.produces}),
        ));
    }
    let producer = input.module_id.clone();
    let mut consumers = consumers_of(&r, &producer, &input.kind);
    outside::keep_standing(repos.as_mut(), &r, &mut consumers).await?;
    let out = put_down(repos, ctx, &r, producer, input, data, consumers).await?;
    taken(deps, ctx, out).await
}

/// Puts a record straight into the inbox of installed module `input.module_id`, with no producing
/// module: a person, an agent or any source that has what the module takes. Needs `flow.work`;
/// the kind is one the module consumes. Whoever gives need not sit on the module.
pub async fn give(deps: &Deps, ctx: &Ctx, input: EmitInput) -> Result<EmitOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let (input, data) = judged(input)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let m = installed(&r, &input.module_id)?;
    if !m.blueprint.consumes.contains(&input.kind) {
        return Err(AppError::validation(
            "the module does not take this kind",
            json!({"field":"kind","consumes":m.blueprint.consumes}),
        ));
    }
    let to = input.module_id.clone();
    let out = put_down(repos, ctx, &r, given_to(&to), input, data, vec![to]).await?;
    taken(deps, ctx, out).await
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckInput {
    /// The consuming module; empty: the calling agent itself, with no module.
    #[serde(default)]
    pub module_id: String,
    /// The topic the records are on; left out, any the module takes.
    #[serde(default)]
    pub topic: Option<String>,
    pub record_ids: Vec<Uuid>,
    pub outcome: ReceiptOutcome,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AckOut {
    /// Records marked now.
    pub marked: u32,
    /// Records the module had marked already (their first mark stands).
    pub already: u32,
}

/// Marks records in a module's inbox used or skipped: they wait for it no more. Needs
/// `flow.work`; each record must be of a kind the module consumes and put down by another module.
pub async fn ack(deps: &Deps, ctx: &Ctx, mut input: AckInput) -> Result<AckOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut ids = input.record_ids.clone();
    ids.sort();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_FLOW_INPUTS {
        return Err(field("record_ids", "1 to 100 records"));
    }
    if !text_ok(&input.note, 0, 500) {
        return Err(field("note", "a note of at most 500 characters"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    input.module_id = outside::named(repos.as_mut(), ctx, input.module_id).await?;
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let m = installed(&r, &input.module_id)?;
    assigned(repos.as_mut(), &m, ctx).await?;
    let (mut marked, mut already) = (0, 0);
    for id in &ids {
        let rec = repos
            .flow()
            .find_record(*id)
            .await?
            .ok_or_else(|| AppError::not_found("flow record"))?;
        if input.topic.as_ref().is_some_and(|t| *t != rec.kind) {
            return Err(AppError::validation(
                "the record is on another topic",
                json!({"field":"record_ids","record_id":id,"topic":rec.kind}),
            ));
        }
        if rec.producer == input.module_id
            || !m.blueprint.consumes.contains(&rec.kind)
            || (rec.producer.starts_with(GIVEN) && rec.producer != given_to(&input.module_id))
        {
            return Err(AppError::validation(
                "the module does not consume this record",
                json!({"field":"record_ids","record_id":id}),
            ));
        }
        if repos
            .flow()
            .receipts(*id)
            .await?
            .iter()
            .any(|c| c.consumer == input.module_id)
        {
            already += 1;
            continue;
        }
        repos
            .flow()
            .insert_receipt(&FlowReceiptRow {
                record_id: *id,
                consumer: input.module_id.clone(),
                outcome: input.outcome,
                note: input.note.clone(),
                acked_by: ctx.actor.clone(),
                acked_at: ctx.now,
            })
            .await?;
        marked += 1;
    }
    if marked > 0 {
        repos
            .ledger()
            .append(ledger_entry(
                ctx,
                "flow.records_marked",
                "module",
                &input.module_id,
                json!({"record_ids":ids,"outcome":input.outcome.key(),"marked":marked}),
            )?)
            .await?;
        repos.commit().await?;
    }
    Ok(AckOut { marked, already })
}

/// What waits for installed `module_id`, the oldest first, at most `limit`: what a use case hands
/// the module's agent with its work (a content area's claim). Nothing when it is not installed
/// or consumes nothing.
pub(crate) async fn waiting_for(
    repos: &mut dyn TenantRepos,
    module_id: &str,
    limit: u32,
) -> Result<Vec<RecordOut>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let Ok(m) = installed(&r, module_id) else {
        return Ok(Vec::new());
    };
    if m.blueprint.consumes.is_empty() {
        return Ok(Vec::new());
    }
    Ok(repos
        .flow()
        .inbox(
            Listening {
                consumer: module_id,
                given: &given_to(module_id),
                feeds: &feeds(&r, &m),
            },
            limit,
        )
        .await?
        .into_iter()
        .map(|r| RecordOut::of(r, None))
        .collect())
}

/// The records installed `module_id` used, of those its lines bring now, each with its mark: the
/// earliest mark first.
pub(crate) async fn used(
    repos: &mut dyn TenantRepos,
    module_id: &str,
) -> Result<Vec<(RecordOut, FlowReceiptRow)>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let Ok(m) = installed(&r, module_id) else {
        return Ok(Vec::new());
    };
    let to = Listening {
        consumer: module_id,
        given: &given_to(module_id),
        feeds: &feeds(&r, &m),
    };
    let rows = repos.flow().used(to).await?.into_iter();
    Ok(rows
        .map(|(mut row, mark)| {
            row.kind = topics::type_of(&r, &row.kind).to_owned();
            (RecordOut::of(row, None), mark)
        })
        .collect())
}

/// What waits for installed `module_id` on its topics of `types`, the oldest first, at most
/// `limit`, each with its type: what the module's own code acts on (`usecases::own_code`).
pub(crate) async fn waiting_of(
    repos: &mut dyn TenantRepos,
    module_id: &str,
    types: &[String],
    limit: u32,
) -> Result<Vec<(String, FlowRecordRow)>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let Ok(m) = installed(&r, module_id) else {
        return Ok(Vec::new());
    };
    let mut feeds = feeds(&r, &m);
    feeds.retain(|f| {
        types
            .iter()
            .any(|t| t == super::topics::type_of(&r, &f.kind))
    });
    let to = Listening {
        consumer: module_id,
        given: &given_to(module_id),
        feeds: &feeds,
    };
    let rows = repos.flow().inbox(to, limit).await?;
    Ok(rows
        .into_iter()
        .map(|row| (super::topics::type_of(&r, &row.kind).to_owned(), row))
        .collect())
}

/// What waits for `module_id` on the topics `take` names, the oldest first, at most `limit`, for
/// the module's own work (`usecases::intake`). An input a person added brings what they asked
/// for; the others what was written since `own`. `after` reads on from a moment.
pub(crate) async fn to_take_in(
    repos: &mut dyn TenantRepos,
    r: &Registry,
    module_id: &str,
    take: impl Fn(&str) -> bool,
    own: OffsetDateTime,
    after: Option<OffsetDateTime>,
    limit: u32,
) -> Result<Vec<RecordOut>, AppError> {
    let Ok(m) = installed(r, module_id) else {
        return Ok(Vec::new());
    };
    let feeds: Vec<Feed> = feeds(r, &m)
        .into_iter()
        .filter(|f| take(&f.kind))
        .map(|f| {
            let from = match r.port(module_id, &f.kind, Side::Input) {
                Some(p) => p.since,
                None => Some(own),
            };
            Feed {
                since: from.max(after),
                ..f
            }
        })
        .collect();
    let to = Listening {
        consumer: module_id,
        given: &given_to(module_id),
        feeds: &feeds,
    };
    let rows = repos.flow().inbox(to, limit).await?;
    Ok(rows.into_iter().map(|r| RecordOut::of(r, None)).collect())
}

/// The records of `kind` that wait for builtin `module_id`'s own work, the oldest first, at most
/// `limit`: whoever wrote them, along every line the map draws or may draw to it, the builtin
/// modules' own paths included. What a use case takes its input by, without naming a producer.
pub(crate) async fn reaching(
    repos: &mut dyn TenantRepos,
    module_id: &str,
    kind: &str,
    limit: u32,
) -> Result<Vec<FlowRecordRow>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let not_from = r
        .modules
        .iter()
        .filter(|p| p.blueprint.id != module_id)
        .map(|p| (p.blueprint.builtin, p.blueprint.id.as_str()))
        .filter(|(builtin, from)| {
            r.is_topic_cut(from, module_id, kind)
                || (*builtin
                    && NOT_NATIVE.contains(&(*from, module_id, kind))
                    && !r.is_added(from, module_id, kind))
        })
        .map(|(_, from)| from)
        .chain(cut_outside(&r, module_id))
        .map(str::to_owned)
        .collect();
    let since = r.port(module_id, kind, Side::Input).and_then(|p| p.since);
    repos
        .flow()
        .inbox(
            Listening {
                consumer: module_id,
                given: &given_to(module_id),
                feeds: &[Feed {
                    kind: kind.to_owned(),
                    not_from,
                    since,
                }],
            },
            limit,
        )
        .await
}

/// The records of `kinds` that `producer` put down at or after `since`, the newest first, at
/// most `limit` (read among its latest [`MAX_FLOW_PAGE`]).
pub(crate) async fn recent_from(
    repos: &mut dyn TenantRepos,
    producer: &str,
    kinds: &[&str],
    since: OffsetDateTime,
    limit: usize,
) -> Result<Vec<RecordOut>, AppError> {
    Ok(repos
        .flow()
        .produced(producer, MAX_FLOW_PAGE)
        .await?
        .into_iter()
        .filter(|r| r.created_at >= since && kinds.contains(&r.kind.as_str()))
        .take(limit)
        .map(|r| RecordOut::of(r, None))
        .collect())
}

/// What came in to installed `module_id` lately: for each of `kinds` it takes, on every topic of
/// that type (a record says the type, not the topic it came on), the records its
/// connected producers ([`connects`], whoever they are) put down and those given straight to it
/// ([`give`]) at or after `since`, the newest first, at most `per_kind` of each kind (read among each producer's latest [`MAX_FLOW_PAGE`]).
/// How a builtin module reads an input by connection rather than from a module named in code.
pub(crate) async fn arrived(
    repos: &mut dyn TenantRepos,
    module_id: &str,
    kinds: &[&str],
    since: OffsetDateTime,
    per_kind: usize,
) -> Result<Vec<RecordOut>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let Ok(to) = installed(&r, module_id) else {
        return Ok(Vec::new());
    };
    let from = ends(&r);
    let mut out = Vec::new();
    for kind in kinds {
        let mut got = Vec::new();
        for w in writers(&r, &from, &to, kind, kinds) {
            let since = w.since.map_or(since, |from| from.max(since));
            got.extend(recent_from(repos, &w.id, &[&w.topic], since, per_kind).await?);
        }
        for o in &mut got {
            o.kind = (*kind).to_owned();
        }
        got.sort_by_key(|o| std::cmp::Reverse(o.created_at));
        got.truncate(per_kind);
        out.extend(got);
    }
    // A sale both its module and the inbox told is one sale.
    let twice: BTreeSet<Uuid> = out
        .iter()
        .filter_map(|o| super::intake::retells(&o.data))
        .collect();
    out.retain(|o| !twice.contains(&o.id));
    Ok(out)
}

/// Who feeds a module on one topic.
struct Writer {
    id: String,
    topic: String,
    /// From when on, on an input a person added.
    since: Option<OffsetDateTime>,
    builtin: bool,
}

/// Whoever of `from` the map connects to `to` on a topic of type `kind`, and what is given
/// straight to it. A topic `kinds` names itself is left to its own name.
fn writers(
    r: &Registry,
    from: &[WorkspaceModule],
    to: &WorkspaceModule,
    kind: &str,
    kinds: &[&str],
) -> Vec<Writer> {
    let mut out = Vec::new();
    for topic in &to.blueprint.consumes {
        let named = kinds.contains(&topic.as_str());
        if topic != kind && (named || topics::type_of(r, topic) != kind) {
            continue;
        }
        let since = r
            .port(&to.blueprint.id, topic, Side::Input)
            .and_then(|p| p.since);
        let writer = |id, builtin| Writer {
            id,
            topic: topic.clone(),
            since,
            builtin,
        };
        out.extend(
            from.iter()
                .filter(|a| connects(r, a, to, topic))
                .map(|a| writer(a.blueprint.id.clone(), a.blueprint.builtin)),
        );
        out.push(writer(given_to(&to.blueprint.id), false));
    }
    out
}

/// What came in to installed `module_id` of type `kind` from those that are not modules of
/// Jeeta's own, at or after `span.0` and before `span.1`: of each at most `limit`, the oldest
/// (`oldest`) or the newest first.
pub(crate) async fn arrived_from_others(
    repos: &mut dyn TenantRepos,
    module_id: &str,
    kind: &str,
    span: (OffsetDateTime, OffsetDateTime),
    oldest: bool,
    limit: u32,
) -> Result<Vec<RecordOut>, AppError> {
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let Ok(to) = installed(&r, module_id) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for w in writers(&r, &ends(&r), &to, kind, &[kind]) {
        if w.builtin {
            continue;
        }
        let from = w.since.map_or(span.0, |since| since.max(span.0));
        let rows = repos
            .flow()
            .written(&w.id, &w.topic, (from, span.1), oldest, limit)
            .await?;
        out.extend(rows.into_iter().map(|mut row| {
            row.kind = kind.to_owned();
            RecordOut::of(row, None)
        }));
    }
    Ok(out)
}

/// The context a job acts in when it puts a builtin module's output down: the system.
pub(crate) fn system_ctx(ws: jt_tenancy::WorkspaceId, now: OffsetDateTime, component: &str) -> Ctx {
    Ctx {
        workspace_id: ws,
        actor: jt_ledger::Actor::System {
            component: component.into(),
        },
        permissions: Default::default(),
        role_key: None,
        now,
        agent_connection_id: None,
    }
}

/// What a builtin module's record was made from, said without naming who wrote it.
#[derive(Clone, Debug)]
pub(crate) enum Origin {
    /// That record itself.
    Record(Uuid),
    /// The latest record of `kind` whose data's `field` is `value`; none is no origin.
    About {
        kind: &'static str,
        field: &'static str,
        value: Option<Uuid>,
    },
}

impl Origin {
    pub(crate) fn about(
        kind: &'static str,
        field: &'static str,
        value: impl Into<Option<Uuid>>,
    ) -> Self {
        Self::About {
            kind,
            field,
            value: value.into(),
        }
    }

    /// An idea, by its own id.
    pub(crate) fn idea(id: Uuid) -> Self {
        Self::about(kind::IDEA, "idea_id", id)
    }

    /// The lead a journey began with.
    pub(crate) fn lead_of(journey: Uuid) -> Self {
        Self::about(kind::LEAD, "journey_id", journey)
    }

    /// What is known of a person before this: their last engagement, how they came, themselves.
    pub(crate) fn of_person(id: impl Into<Option<Uuid>>) -> [Self; 3] {
        let id = id.into();
        [kind::ENGAGEMENT, kind::LEAD, kind::PERSON].map(|kind| Self::About {
            kind,
            field: "person_id",
            value: id,
        })
    }

    async fn find(&self, repos: &mut dyn TenantRepos) -> Result<Option<Uuid>, AppError> {
        Ok(match self {
            Self::Record(id) => repos.flow().find_record(*id).await?,
            Self::About {
                kind,
                field,
                value: Some(v),
            } => repos.flow().find_about(kind, field, &v.to_string()).await?,
            Self::About { value: None, .. } => None,
        }
        .map(|r| r.id))
    }
}

/// A record a builtin module produced by its own path (a sale won, a lead promoted, a package
/// delivered), put down in the bundle of the action that produced it, for the workspace's own
/// modules that take it, and once more on each topic of its type `producer` was given as an
/// output. Nothing is written when `producer` put down `request_key` already. `made_from` is what
/// its way is read from (`usecases::flow_pieces`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn put_builtin(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    producer: &str,
    kind: &str,
    request_key: &str,
    title: &str,
    summary: &str,
    link: Option<String>,
    data: Value,
    made_from: &[Origin],
) -> Result<(), AppError> {
    // The shared record is a by-product of the builtin module's own work: a registry that cannot
    // be read puts nothing down and never fails that work.
    // Every one is put down, taken or not: the map counts what really moved on each arrow.
    // Jeeta's own records keep their type as a workspace's own do; a test run stops at one that
    // does not, or that carries a field its type does not name.
    let mut data = data;
    if let Some(fields) = super::formats::builtin(kind) {
        super::formats::same(kind, &mut data);
        let wrong = super::formats::check(&fields, &data);
        let unnamed = super::formats::unnamed(&fields, &data);
        debug_assert!(
            wrong.is_empty() && unnamed.is_empty(),
            "{producer} put down a {kind} that does not fit: {wrong:?}, not named: {unnamed:?}"
        );
        if !wrong.is_empty() || !unnamed.is_empty() {
            tracing::error!(
                tags.module = crate::gate::CORE,
                producer,
                kind,
                ?wrong,
                ?unnamed,
                "a builtin record does not fit its type"
            );
        }
        match super::formats::fitting(&fields, data) {
            Some(fit) => data = fit,
            None => return Ok(()),
        }
    }
    // The topics of this type a person had the module write to as well (`usecases::topics`).
    let registry = modules::resolve(repos.workspace().module_registry().await?).unwrap_or_default();
    let also = registry
        .ports
        .iter()
        .filter(|p| {
            p.side == Side::Output
                && p.module == producer
                && p.topic != kind
                && super::topics::type_of(&registry, &p.topic) == kind
        })
        .map(|p| (p.topic.as_str(), format!("{}:{request_key}", p.topic)));
    let mut inputs = Vec::new();
    if repos
        .flow()
        .find_by_request(producer, request_key)
        .await?
        .is_none()
    {
        for origin in made_from.iter().take(MAX_FLOW_INPUTS) {
            inputs.extend(origin.find(repos).await?);
        }
        inputs.sort();
        inputs.dedup();
    }
    for (topic, key) in std::iter::once((kind, request_key.to_owned())).chain(also) {
        put_record(
            repos,
            ctx,
            producer,
            topic,
            &key,
            title,
            summary,
            link.clone(),
            data.clone(),
            inputs.clone(),
        )
        .await?;
    }
    Ok(())
}

/// Puts a record of `producer` down once per `request_key` (an existing one is answered as it
/// is), its text clipped to the table's bounds, a link that is not a panel path or an https
/// address dropped, data that is not an object or is too large stored as `{}`. For the system's
/// own writes: nothing is checked against the registry here.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn put_record(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    producer: &str,
    kind: &str,
    request_key: &str,
    title: &str,
    summary: &str,
    link: Option<String>,
    data: Value,
    inputs: Vec<Uuid>,
) -> Result<FlowRecordRow, AppError> {
    if let Some(old) = repos.flow().find_by_request(producer, request_key).await? {
        return Ok(old);
    }
    let clip = |s: &str, n: usize| -> String {
        s.chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(n)
            .collect()
    };
    let mut title = clip(title.trim(), 200);
    if title.trim().is_empty() {
        title = kind.to_owned();
    }
    let data = if serde_json::to_string(&data).is_ok_and(|s| s.len() <= MAX_FLOW_DATA_BYTES)
        && data.is_object()
    {
        data
    } else {
        json!({})
    };
    let row = FlowRecordRow {
        id: social::planner::stable_id(
            ctx.workspace_id,
            &format!("flow.record:{producer}:{request_key}"),
        ),
        kind: kind.to_owned(),
        producer: producer.to_owned(),
        title,
        summary: clip(summary, 4000),
        link: link.filter(|l| link_ok(l)),
        data,
        inputs,
        request_key: clip(request_key, 200),
        created_by: ctx.actor.clone(),
        created_at: ctx.now,
    };
    repos.flow().insert_record(&row).await?;
    Ok(row)
}

/// Marks `record_id` for `consumer` with `outcome` unless it is marked already (`false` then).
pub(crate) async fn mark(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    consumer: &str,
    record_id: Uuid,
    outcome: ReceiptOutcome,
    note: &str,
) -> Result<bool, AppError> {
    if repos
        .flow()
        .receipts(record_id)
        .await?
        .iter()
        .any(|r| r.consumer == consumer)
    {
        return Ok(false);
    }
    repos
        .flow()
        .insert_receipt(&FlowReceiptRow {
            record_id,
            consumer: consumer.to_owned(),
            outcome,
            note: note.chars().filter(|c| !c.is_control()).take(500).collect(),
            acked_by: ctx.actor.clone(),
            acked_at: ctx.now,
        })
        .await?;
    Ok(true)
}

// ---------------------------------------------------------------------------------------------
// Wiring
// ---------------------------------------------------------------------------------------------

/// `flow.wire`: a person takes a link off the map or puts one on.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireInput {
    pub from: String,
    pub to: String,
    /// `false` takes the link off, `true` puts it on.
    pub connected: bool,
    /// For a new link between modules that share no kind: the kind it carries, one the producer
    /// makes (into a workspace's own consumer) or one the consumer takes (from its own producer).
    /// With a link taken off or put back: that topic alone, where the two share several.
    /// For a source: the topic of the module it stands on (`usecases::places`); named again, it
    /// moves there.
    #[serde(default)]
    pub kind: Option<String>,
    /// Puts `from` in the module's worker place (or takes it out) rather than attaching it as a
    /// source: `from` is `src:<capability id>`. A link from `agent:<key id>` is always a seat.
    #[serde(default)]
    pub seat: bool,
    /// For a source (`from` is `src:<capability id>`) with `kind`: whether it feeds that topic of
    /// the module (`input`, the default) or takes it (`output`).
    #[serde(default)]
    pub side: Option<Side>,
}

fn wire_refused(reason: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field": "wire", "reason": reason}))
}

/// Takes the link from `from` to `to` off the map, or puts it on: back where it was taken off,
/// or new, by adding the kind as an input of `to`, whichever module that is (`Registry::links`
/// keeps it for a builtin one). Needs `capabilities.manage`;
/// answers the map as it is after.
pub async fn wire(deps: &Deps, ctx: &Ctx, input: WireInput) -> Result<GraphOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    if input.from == input.to {
        return Err(wire_refused("same_module", "a module does not feed itself"));
    }
    if input.from.starts_with(super::seats::AGENT_PREFIX) || input.seat {
        return wire_seat(deps, ctx, &input).await;
    }
    if let Some(source) = input.from.strip_prefix("src:") {
        return wire_source(deps, ctx, source, &input).await;
    }
    if [&input.from, &input.to]
        .iter()
        .any(|end| outside::who(end).is_some())
    {
        return wire_outside(deps, ctx, input).await;
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let find = |r: &Registry, id: &str| {
        r.modules
            .iter()
            .position(|m| m.blueprint.id == id && m.installed)
            .ok_or_else(|| AppError::module_not_installed(id))
    };
    let (a, b) = (find(&r, &input.from)?, find(&r, &input.to)?);
    let shared = r.modules[a]
        .blueprint
        .produces
        .iter()
        .any(|k| r.modules[b].blueprint.consumes.contains(k));
    // Two builtin modules may share a kind and yet pass nothing of it ([`NOT_NATIVE`]).
    let common = r.modules[a]
        .blueprint
        .produces
        .iter()
        .find(|k| r.modules[b].blueprint.consumes.contains(k))
        .cloned();
    let flowing = shared
        && r.modules[a]
            .blueprint
            .produces
            .iter()
            .any(|k| connects(&r, &r.modules[a], &r.modules[b], k));
    let was_cut = r.is_cut(&input.from, &input.to);
    // One topic of several between the two comes off alone.
    let alone = (!input.connected)
        .then(|| input.kind.clone())
        .flatten()
        .filter(|k| {
            let goes = |k: &String| connects(&r, &r.modules[a], &r.modules[b], k);
            goes(k)
                && r.modules[a]
                    .blueprint
                    .produces
                    .iter()
                    .any(|o| o != k && goes(o))
        });
    let action = if let Some(topic) = alone {
        r.cuts.push(modules::Cut {
            from: input.from.clone(),
            to: input.to.clone(),
            topic: Some(topic),
        });
        "flow.link_cut"
    } else if !input.connected {
        if !shared {
            return Err(wire_refused(
                "no_link",
                "nothing flows between these modules",
            ));
        }
        if r.is_linked(&input.from, &input.to) {
            // A link a person put on comes off whole.
            let gone: Vec<String> = r
                .links
                .iter()
                .filter(|l| l.from == input.from && l.to == input.to)
                .map(|l| l.kind.clone())
                .collect();
            r.links
                .retain(|l| !(l.from == input.from && l.to == input.to));
            let to_builtin = r.modules[b].blueprint.builtin;
            if to_builtin {
                let own = modules::catalog()
                    .into_iter()
                    .find(|c| c.id == input.to)
                    .map(|c| c.consumes)
                    .unwrap_or_default();
                let still: Vec<String> = r
                    .links
                    .iter()
                    .filter(|l| l.to == input.to)
                    .map(|l| l.kind.clone())
                    .collect();
                r.modules[b]
                    .blueprint
                    .consumes
                    .retain(|k| !gone.contains(k) || own.contains(k) || still.contains(k));
            }
            let shared_still = r.modules[a]
                .blueprint
                .produces
                .iter()
                .any(|k| r.modules[b].blueprint.consumes.contains(k));
            if shared_still && !r.is_cut(&input.from, &input.to) {
                r.cuts.push(modules::Cut {
                    from: input.from.clone(),
                    to: input.to.clone(),
                    topic: None,
                });
            }
            "flow.link_cut"
        } else {
            if was_cut {
                return graph(deps, ctx).await;
            }
            r.cuts.push(modules::Cut {
                from: input.from.clone(),
                to: input.to.clone(),
                topic: None,
            });
            "flow.link_cut"
        }
    } else if r.restore(&input.from, &input.to, input.kind.as_deref()) {
        "flow.link_restored"
    } else if flowing
        && input
            .kind
            .as_ref()
            .is_none_or(|k| connects(&r, &r.modules[a], &r.modules[b], k))
    {
        return graph(deps, ctx).await;
    } else {
        let k = match input.kind.clone().or(common) {
            Some(k) => k,
            None => {
                // A producer that makes one kind only: that one.
                let common: Vec<&String> = r.modules[a].blueprint.produces.iter().collect();
                match common.as_slice() {
                    [only] => (*only).clone(),
                    _ => {
                        return Err(wire_refused(
                            "kind_needed",
                            "name the kind the link carries",
                        ));
                    }
                }
            }
        };
        if !kind_ok(&k) {
            return Err(wire_refused("unknown_kind", "unknown record kind"));
        }
        let (pa, pb) = (
            r.modules[a].blueprint.builtin,
            r.modules[b].blueprint.builtin,
        );
        if r.modules[a].blueprint.produces.contains(&k) {
            if pb {
                // A builtin consumer takes it into its inbox, for its agents.
                if !r.modules[b].blueprint.consumes.contains(&k) {
                    r.modules[b].blueprint.consumes.push(k.clone());
                }
                r.links.push(modules::Link {
                    from: input.from.clone(),
                    to: input.to.clone(),
                    kind: k.clone(),
                });
            } else {
                if !r.modules[b].blueprint.consumes.contains(&k) {
                    r.modules[b].blueprint.consumes.push(k.clone());
                }
                r.modules[b].revision += 1;
                modules::validate_blueprint(&r.modules[b].blueprint, &input.to)?;
            }
        } else if !pa && r.modules[b].blueprint.consumes.contains(&k) {
            r.modules[a].blueprint.produces.push(k.clone());
            r.modules[a].revision += 1;
            modules::validate_blueprint(&r.modules[a].blueprint, &input.from)?;
        } else {
            return Err(wire_refused(
                "builtin_kinds",
                "a builtin module gives only the kinds its own work makes",
            ));
        }
        "flow.link_added"
    };
    modules::save(repos.as_mut(), ctx, &r, action, &input.to).await?;
    repos.commit().await?;
    graph(deps, ctx).await
}

/// A line with an outside node (`usecases::outside`) at one end or both: taken off, it stays off
/// whatever either writes; put on, both ends open the topic `input.kind` together or not at all.
async fn wire_outside(deps: &Deps, ctx: &Ctx, input: WireInput) -> Result<GraphOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let WireInput { from, to, kind, .. } = input;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let was_cut = r.is_cut(&from, &to);
    if input.connected {
        r.restore(&from, &to, None);
    }
    let (a, b) = (installed(&r, &from)?, installed(&r, &to)?);
    let flowing = a.blueprint.produces.iter().any(|k| connects(&r, &a, &b, k));
    let (action, changed) = if input.connected {
        let mut opened = false;
        match kind {
            Some(topic) => {
                for (module_id, side) in [(from, Side::Output), (to.clone(), Side::Input)] {
                    let port = super::topics::PortInput {
                        module_id,
                        topic: topic.clone(),
                        side,
                        connected: true,
                        waiting: false,
                    };
                    opened |= super::topics::set(repos.as_mut(), ctx, &mut r, &port).await?;
                }
            }
            None if flowing => {}
            None => {
                return Err(wire_refused(
                    "kind_needed",
                    "name the topic the link carries",
                ));
            }
        }
        let action = if opened {
            "flow.link_added"
        } else {
            "flow.link_restored"
        };
        (action, was_cut || opened)
    } else if was_cut {
        ("flow.link_cut", false)
    } else if flowing {
        let to = to.clone();
        r.cuts.push(modules::Cut {
            from,
            to,
            topic: None,
        });
        ("flow.link_cut", true)
    } else {
        return Err(wire_refused("no_link", "nothing flows between them"));
    };
    if changed {
        modules::save(repos.as_mut(), ctx, &r, action, &to).await?;
        repos.commit().await?;
    } else {
        drop(repos);
    }
    graph(deps, ctx).await
}

/// A connected source (an account, an MCP tool, anything) a person links to a module or takes off
/// it (owner 2026-12-11: a source need not do any one module's work, and any number of modules
/// may use it). The link is the module's `config.capability_ids`; a link a module's requirements
/// make is not a person's to take off.
async fn wire_source(
    deps: &Deps,
    ctx: &Ctx,
    source: &str,
    input: &WireInput,
) -> Result<GraphOut, AppError> {
    let id = Uuid::parse_str(source)
        .map(jt_capability::CapabilityId)
        .map_err(|_| invalid("from", "unknown source"))?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let cap = repos
        .capabilities()
        .find(id)
        .await?
        .filter(|c| c.status != jt_capability::StoredStatus::Retired)
        .ok_or_else(|| invalid("from", "unknown source"))?;
    let mut r = modules::load(repos.as_mut()).await?;
    let m = r
        .modules
        .iter()
        .position(|m| m.blueprint.id == input.to && m.installed)
        .ok_or_else(|| AppError::module_not_installed(&input.to))?;
    let placed = match &input.kind {
        Some(topic) if input.connected => {
            let side = input.side.unwrap_or(Side::Input);
            super::places::put(&mut r, m, cap.id, topic, side)?
        }
        _ => false,
    };
    if !input.connected {
        super::places::leave(&mut r, &input.to, cap.id);
    }
    let ids = &mut r.modules[m].config.capability_ids;
    let has = ids.contains(&cap.id);
    let action = match (input.connected, has) {
        (true, false) => {
            if ids.len() >= 100 {
                return Err(invalid("config", "module configuration exceeds its bounds"));
            }
            ids.push(cap.id);
            "flow.source_linked"
        }
        (false, true) => {
            ids.retain(|c| *c != cap.id);
            "flow.source_unlinked"
        }
        (false, false) => {
            return Err(wire_refused(
                "no_link",
                "this source is not linked to that module by a person",
            ));
        }
        (true, true) if placed => "flow.source_placed",
        (true, true) => {
            drop(repos);
            return graph(deps, ctx).await;
        }
    };
    r.modules[m].revision += 1;
    modules::save(repos.as_mut(), ctx, &r, action, &input.to).await?;
    repos.commit().await?;
    graph(deps, ctx).await
}

/// Puts `input.from` (an agent, `agent:<key id>`, or a source, `src:<capability id>`) in the
/// worker place of module `input.to`, or takes it out (`usecases::seats`). Whatever sits there,
/// the module's contract is the same; a module may seat several holders.
async fn wire_seat(deps: &Deps, ctx: &Ctx, input: &WireInput) -> Result<GraphOut, AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    // A tool that works the module (its runner, `usecases::flow_run`) stops when it leaves the
    // seat: the seat is where the map says who does the module's work.
    let mut runs_here: Option<jt_capability::Capability> = None;
    let holder = if let Some(key) = input.from.strip_prefix(super::seats::AGENT_PREFIX) {
        let id = Uuid::parse_str(key)
            .map(jt_tenancy::ApiKeyId)
            .map_err(|_| invalid("from", "unknown agent"))?;
        let row = repos
            .api_keys()
            .find(id)
            .await?
            .filter(|k| k.revoked_at.is_none())
            .ok_or_else(|| invalid("from", "unknown agent"))?;
        super::seats::agent_holder(row.id)
    } else if let Some(source) = input.from.strip_prefix(super::seats::SOURCE_PREFIX) {
        let id = Uuid::parse_str(source)
            .map(jt_capability::CapabilityId)
            .map_err(|_| invalid("from", "unknown source"))?;
        let cap = repos
            .capabilities()
            .find(id)
            .await?
            .filter(|c| c.status != jt_capability::StoredStatus::Retired)
            .ok_or_else(|| invalid("from", "unknown source"))?;
        let holder = format!("{}{}", super::seats::SOURCE_PREFIX, cap.id.0);
        if super::flow_run::runner_of(&cap).is_some_and(|r| r.enabled && r.module_id == input.to) {
            runs_here = Some(cap);
        }
        holder
    } else {
        return Err(invalid("from", "an agent or a source sits in a module"));
    };
    let mut r = modules::load(repos.as_mut()).await?;
    let m = r
        .modules
        .iter()
        .position(|m| m.blueprint.id == input.to && m.installed)
        .ok_or_else(|| AppError::module_not_installed(&input.to))?;
    let seat = &mut r.modules[m].config.seat;
    let has = seat.contains(&holder);
    let action = match (input.connected, has) {
        (true, false) => {
            if seat.len() >= MAX_SEAT {
                return Err(invalid("config", "module configuration exceeds its bounds"));
            }
            seat.push(holder);
            "flow.seated"
        }
        (false, true) => {
            seat.retain(|h| *h != holder);
            if let Some(mut cap) = runs_here.take()
                && let Some(Value::Object(runner)) =
                    cap.connector_public.get_mut(super::flow_run::RUNNER_KEY)
            {
                runner.insert("enabled".into(), Value::Bool(false));
                cap.updated_at = ctx.now;
                repos.capabilities().update(cap).await?;
            }
            "flow.unseated"
        }
        (false, false) => {
            return Err(wire_refused("no_link", "it does not sit in that module"));
        }
        (true, true) => {
            drop(repos);
            return graph(deps, ctx).await;
        }
    };
    r.modules[m].revision += 1;
    modules::save(repos.as_mut(), ctx, &r, action, &input.to).await?;
    repos.commit().await?;
    graph(deps, ctx).await
}

/// The most holders one module's worker place takes.
pub const MAX_SEAT: usize = 20;

/// What Jeeta knows of the workspace's agents: their keys, connections, calls and wakes.
struct Agents<'a> {
    keys: &'a [crate::ports::ApiKeyRow],
    connections: &'a [crate::ports::AgentConnectionRow],
    tool_calls: &'a [crate::ports::ToolCallCount],
    wakes: &'a [crate::ports::wake::AgentWakeRow],
}

/// The module `calls` were for: what they said, else the module that is `on` whose tool it is.
pub(crate) fn module_of_calls(
    calls: &crate::ports::ToolCallCount,
    on: impl Fn(&str) -> bool,
) -> Option<&str> {
    calls.module.as_deref().filter(|m| on(m)).or_else(|| {
        let theirs = super::seats::modules_of_tool(&calls.tool);
        theirs.into_iter().find(|m| on(m))
    })
}

/// The agents that worked the installed modules in the last days, by API key, and the platform's
/// models the modules ask.
fn workers(
    deps: &Deps,
    installed: &[&WorkspaceModule],
    agents: &Agents<'_>,
    outside: &[outside::Outside],
    since: OffsetDateTime,
) -> Vec<Worker> {
    let Agents {
        keys,
        connections,
        tool_calls,
        wakes,
    } = *agents;
    let on = |id: &str| installed.iter().any(|m| m.blueprint.id == id);
    let mut out = Vec::new();
    for key in keys.iter().filter(|k| k.revoked_at.is_none()) {
        let mine: Vec<&crate::ports::AgentConnectionRow> = connections
            .iter()
            .filter(|c| c.api_key_id == key.id)
            .collect();
        let mut calls = 0u64;
        let mut by: BTreeMap<&str, OffsetDateTime> = BTreeMap::new();
        for t in tool_calls
            .iter()
            .filter(|t| mine.iter().any(|c| c.id == t.connection_id))
        {
            calls += t.calls;
            if let Some(m) = module_of_calls(t, on) {
                let last = by.entry(m).or_insert(t.last_at);
                *last = t.last_at.max(*last);
            }
        }
        let mut feeds: Vec<String> = by.keys().map(|m| (*m).to_owned()).collect();
        let worked = by
            .iter()
            .map(|(m, at)| Worked {
                module: (*m).to_owned(),
                at: *at,
            })
            .collect();
        let holder = super::seats::agent_holder(key.id);
        let seats: Vec<String> = installed
            .iter()
            .filter(|m| {
                m.config.seat.contains(&holder)
                    || m.config
                        .agent_ids
                        .iter()
                        .any(|a| mine.iter().any(|c| c.id == *a))
            })
            .map(|m| m.blueprint.id.clone())
            .collect();
        for m in &seats {
            if !feeds.contains(m) {
                feeds.push(m.clone());
            }
        }
        // An agent that connected lately shows too, before its first call: a person may seat it.
        let lately = mine.iter().any(|c| c.last_seen_at >= since);
        // So does one that stands on a topic by itself: its lines end at its box.
        let stands = outside
            .iter()
            .any(|o| o.id == outside::Who::Agent(key.id).node());
        if calls == 0 && feeds.is_empty() && !lately && !stands {
            continue;
        }
        let wake = wakes.iter().find(|w| w.api_key_id == key.id);
        let (every, learned) = super::wake::interval_of(wake, 0);
        out.push(Worker {
            id: format!("agent:{}", key.id.as_uuid()),
            kind: WorkerKind::Agent,
            name: key.name.clone(),
            model: None,
            every_minutes: learned.then_some(every),
            last_seen_at: mine.iter().map(|c| c.last_seen_at).max(),
            calls,
            feeds,
            seats,
            worked,
        });
    }
    let models: [(&str, Option<String>, &str); 2] = [
        (
            "reply",
            deps.connectors.reply_model().map(|m| m.model().to_owned()),
            "inbox",
        ),
        (
            "draft",
            deps.connectors.draft_model().map(|m| m.model().to_owned()),
            "prospects",
        ),
    ];
    for (id, model, feeds) in models {
        if let Some(model) = model {
            out.push(Worker {
                id: format!("model:{id}"),
                kind: WorkerKind::Model,
                name: model.clone(),
                model: Some(model),
                every_minutes: None,
                last_seen_at: None,
                calls: 0,
                feeds: if on(feeds) {
                    vec![feeds.to_owned()]
                } else {
                    Vec::new()
                },
                seats: Vec::new(),
                worked: Vec::new(),
            });
        }
    }
    out
}

/// The largest arrangement of the map a workspace keeps.
const CANVAS_MAX_BYTES: usize = 256 * 1024;

/// `flow.canvas_set`: how a person arranged the map.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasInput {
    /// The panel's document (places, groups, hidden boxes, bends of the lines): an object.
    pub canvas: serde_json::Value,
}

/// Keeps how a person arranged the map, the same on every device. Needs `capabilities.manage`,
/// like changing the links; refuses anything but an object, or one over 256 KiB.
pub async fn canvas_set(deps: &Deps, ctx: &Ctx, input: CanvasInput) -> Result<(), AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    if !input.canvas.is_object() {
        return Err(invalid("canvas", "must be an object"));
    }
    let size = serde_json::to_vec(&input.canvas)
        .map(|v| v.len())
        .unwrap_or(usize::MAX);
    if size > CANVAS_MAX_BYTES {
        return Err(invalid("canvas", "too large"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    r.canvas = Some(input.canvas);
    modules::save_quiet(repos.as_mut(), &r).await?;
    repos.commit().await?;
    Ok(())
}

//! The person's reads of the content studio (design 2026-11-29 "İçerik üretim stüdyosu" §3, §8.2,
//! §8.3, §9.6, §11.4, PR 4): `content.studio_graph`, the production as the canvas draws it (every
//! node's status, why it waits and until when, who made it, its cost, and what this viewer may do
//! there with the precondition each write needs), and `content.studio_node`, one node as its side
//! panel shows it (its steps, the edit document, its files, its history, the model panel). One
//! call answers everything the panel draws: no read per node.
//!
//! Read by the production's people and agents (`content.work`, `content.manage`); previews are
//! signed for a viewer holding `materials.work` only.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use jt_capability::CapabilityId;
use jt_ledger::Actor;
use jt_studio::edit::{
    Aspect, CandidateId, CandidateKind, ConflictCause, CoverRef, Crop, CueId, EditActor,
    EditDocument, Field, ItemId, JobKind, Maker, Merged, MusicSource, NodeKey, Override,
    OverrideState, Place, Proposal, StudioMode, Target,
};
use jt_studio::{EditId, MaterialId, StudioModelId};
use jt_tenancy::{AgentConnectionId, Permission, UserId};

use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        materials::{Material, Origin},
        production_projects::{AreaState, ProductionProject, RedoKind, RequestStatus},
        studio_models::ModelRow,
        studio_runs::{CostBasis, RunActor, RunRow, RunStatus, RunTotal},
    },
    usecases::{
        Deps,
        content::{
            posts::{self, FileState, PostRow, RowKind, RowStatus, WaitCode},
            projects,
        },
        materials::library,
        wake,
    },
};

use super::{
    EffectiveModel, KindOut, Loaded, READ_PERMISSIONS, RenderOut, Shared, models,
    nodes::{self, Because, Node, Pipeline},
};

/// How long a signed preview address lives (§5.6.4): a `preview` address, which the store serves
/// from a pool of its own and by byte ranges.
pub const PREVIEW_LIFE: Duration = Duration::minutes(60);

/// A declared cost, or a sum of them, in one currency (§8.3): `estimated` when any cost in it was
/// declared an estimate (`yaklaşık`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub amount_minor: u64,
    pub currency: String,
    pub estimated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhoKind {
    Agent,
    Person,
    System,
}

/// Who made something, by the name the workspace knows them by (`name` empty when it knows none);
/// `you`: the person is the viewer (from the session's user, no member's id is said).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
    pub kind: WhoKind,
    pub name: String,
    pub you: bool,
}

/// Why a node is not done (§3.5): a code the panel words, its facts, and until when, from the
/// wakes and the area's own times only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Why {
    pub code: String,
    pub facts: Value,
    #[serde(with = "time::serde::rfc3339::option")]
    pub until: Option<OffsetDateTime>,
}

/// A node's status (§3.2), the first rule that holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    DoneAgent,
    DonePerson,
    PersonTurn,
    AgentWorking,
    Waiting,
    Stale,
    Blocked,
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalOut {
    pub by_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCounts {
    pub items: Option<u32>,
    pub candidates: Option<u32>,
    pub duration_ms: Option<u64>,
    pub sources: Option<u32>,
}

/// "Ne değişsin?": `content.area_redo` with the node names this package revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskRef {
    pub package_revision: Option<u32>,
}

/// One's own file for the node: `content.files_add` with the target `{kind: node, project_id,
/// node_id}` (§7.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadRef {
    pub project_id: Uuid,
    pub node_id: String,
}

/// `content.step_approve` names this fingerprint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApproveRef {
    pub fingerprint: String,
}

/// `content.step_edit` of these steps; each step's `at` (its `expected_at`) comes with the node's
/// read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditTextRef {
    pub steps: Vec<u8>,
}

/// `content.edit_command` on this document at this revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandsRef {
    pub edit_id: EditId,
    pub expected_revision: u64,
}

/// `content.studio_set` (`models`) at this area revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRef {
    pub expected_revision: u64,
}

/// What this viewer may do at a node now (§3.6), each with the precondition its write needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeActions {
    pub ask: Option<AskRef>,
    pub upload: Option<UploadRef>,
    pub approve: Option<ApproveRef>,
    pub edit_text: Option<EditTextRef>,
    pub commands: Option<CommandsRef>,
    pub model: Option<ModelRef>,
}

/// A postable account a `publish:{aspect}` node lists before the first package (§3.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishAccount {
    pub capability_id: CapabilityId,
    pub kind: String,
    pub name: String,
    /// A person's step stands before a post on it goes out (an approval, TikTok's screen).
    pub requires_human_approval: bool,
}

/// One node of the graph (§3.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudioNode {
    /// §2.5; the undecided production's `?` node is `undecided`.
    pub id: String,
    /// `source` … `versions`, `publish`, `model`, `undecided`.
    pub key: String,
    pub aspect: Option<Aspect>,
    /// The logical grid (§11.3): the panel only places.
    pub column: u8,
    pub lane: i8,
    pub status: NodeStatus,
    pub why: Option<Why>,
    pub by: Vec<Who>,
    pub locked: bool,
    pub approved: Option<ApprovalOut>,
    pub line: Option<String>,
    pub counts: Option<NodeCounts>,
    pub cost: Vec<Money>,
    pub actions: NodeActions,
    /// A publish node after delivery: the post row the existing panel opens.
    pub row_id: Option<String>,
    /// A `publish:{aspect}` node before delivery: the accounts that publish a format of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Vec<PublishAccount>>,
}

/// What a hand change or a request takes back on a delivered production (§7.7, §11.4): the
/// current package's posts not out yet, and how many are out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Consequence {
    pub unsent: Vec<SiblingOut>,
    pub published: u32,
}

/// A post of the current package, as Paylaşımlar's siblings say it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiblingOut {
    pub row_id: String,
    pub channel: Option<Value>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub publish_at: Option<OffsetDateTime>,
    pub status: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphActions {
    /// `content.studio_set` (mode, kind, formats).
    pub set: bool,
}

/// `content.studio_graph`'s answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudioGraph {
    pub project_id: Uuid,
    pub title: String,
    /// The area's revision (`content.studio_set`'s `expected_revision`).
    pub revision: u64,
    pub kind: KindOut,
    pub mode: StudioMode,
    pub aspects: Vec<Aspect>,
    pub legacy: bool,
    pub delivered: bool,
    pub archived: bool,
    pub nodes: Vec<StudioNode>,
    /// The production's declared costs over every attempt, per currency (§8.3).
    pub total: Vec<Money>,
    pub consequence: Option<Consequence>,
    pub actions: GraphActions,
    /// Previews are signed for this viewer (`materials.work`).
    pub previews: bool,
}

// ---------------------------------------------------------------------------------------------
// What one call reads
// ---------------------------------------------------------------------------------------------

/// The names the workspace knows its people and agents by.
struct Names {
    people: BTreeMap<UserId, String>,
    agents: BTreeMap<AgentConnectionId, String>,
    /// The person reading, when one is.
    viewer: Option<UserId>,
}

impl Names {
    async fn read(r: &mut dyn TenantRepos, viewer: Option<UserId>) -> Result<Names, AppError> {
        let people = r
            .memberships()
            .list()
            .await?
            .into_iter()
            .filter_map(|m| Some((m.user_id?, m.display_name.unwrap_or_default())))
            .collect();
        let keys: BTreeMap<_, String> = r
            .api_keys()
            .list()
            .await?
            .into_iter()
            .map(|k| (k.id, k.name))
            .collect();
        let agents = r
            .agent_connections()
            .list()
            .await?
            .into_iter()
            .map(|c| {
                let name = keys.get(&c.api_key_id).cloned().unwrap_or(c.client_name);
                (c.id, name)
            })
            .collect();
        Ok(Names {
            people,
            agents,
            viewer,
        })
    }

    fn person(&self, id: UserId) -> Who {
        Who {
            kind: WhoKind::Person,
            name: self.people.get(&id).cloned().unwrap_or_default(),
            you: self.viewer == Some(id),
        }
    }

    fn agent(&self, id: Option<AgentConnectionId>) -> Who {
        Who {
            kind: WhoKind::Agent,
            name: id
                .and_then(|c| self.agents.get(&c).cloned())
                .unwrap_or_default(),
            you: false,
        }
    }

    fn actor(&self, a: &Actor) -> Who {
        match a {
            Actor::Human { user_id } => self.person(*user_id),
            Actor::Agent { connection_id, .. } => self.agent(Some(*connection_id)),
            Actor::System { .. } => Who {
                kind: WhoKind::System,
                name: String::new(),
                you: false,
            },
        }
    }

    fn editor(&self, a: &EditActor) -> Who {
        match a {
            EditActor::Agent { connection_id } => self.agent(Some(*connection_id)),
            EditActor::Person { user_id } => self.person(*user_id),
        }
    }
}

/// The caller as the reads judge what it may do.
struct Viewer {
    person: bool,
    manage: bool,
    previews: bool,
    /// An owner or a manager in person (`library::decider`).
    decider: bool,
}

/// Everything a graph or node read needs, read once.
struct Read {
    p: ProductionProject,
    shared: Shared,
    loaded: Loaded,
    pipeline: Pipeline,
    next: nodes::Next,
    rows: posts::StudioRows,
    names: Names,
    totals: Vec<RunTotal>,
    effective: BTreeMap<JobKind, EffectiveModel>,
    declared: Vec<ModelRow>,
    reach: wake::AgentReach,
    due: Option<OffsetDateTime>,
    viewer: Viewer,
    now: OffsetDateTime,
}

async fn read(d: &Deps, ctx: &Ctx, project_id: Uuid) -> Result<Read, AppError> {
    ctx.require_any(READ_PERMISSIONS)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::studio::chain::active(r.as_mut()).await?;
    let p = projects::load(r.as_mut(), project_id, None, false).await?;
    let shared = Shared::read(r.as_mut()).await?;
    let loaded = super::load_among(r.as_mut(), &shared, &p).await?;
    let pipeline = loaded.pipeline(&p, ctx.now);
    let requests = super::requests(&p);
    let next = nodes::next(
        &pipeline,
        &requests.iter().map(|q| q.node.clone()).collect::<Vec<_>>(),
    );
    let rows = posts::studio_rows(d, r.as_mut(), ctx, &p, &shared.listed).await?;
    let names = Names::read(r.as_mut(), library::person(ctx)).await?;
    let totals = r.studio_runs().run_totals(p.id).await?;
    let facts = models::ModelFacts::read(r.as_mut()).await?;
    let effective = models::effective_in(&facts, &p);
    let reach = rows.content_agent;
    let due = wake::pending_due(r.as_mut(), ctx.now, &wake::CONTENT).await?;
    let has = |x: Permission| ctx.permissions.contains(&x);
    Ok(Read {
        viewer: Viewer {
            person: library::person(ctx).is_some(),
            manage: has(Permission::ContentManage),
            previews: has(Permission::MaterialsWork),
            decider: library::decider(ctx).is_some(),
        },
        declared: facts.models().to_vec(),
        p,
        shared,
        loaded,
        pipeline,
        next,
        rows,
        names,
        totals,
        effective,
        reach,
        due,
        now: ctx.now,
    })
}

// ---------------------------------------------------------------------------------------------
// Judging a node
// ---------------------------------------------------------------------------------------------

fn why(code: &str, facts: Value, until: Option<OffsetDateTime>) -> Option<Why> {
    Some(Why {
        code: code.to_owned(),
        facts,
        until,
    })
}

fn wait_key(code: WaitCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The post rows' waits that only a person clears and that are no decision of the node (§3.2 rule
/// 1).
const BLOCKING_WAITS: [&str; 7] = [
    "no_account",
    "account_unavailable",
    "account_paused",
    "media",
    "material_removed",
    "material_kept",
    "failed",
];

impl Read {
    fn doc(&self) -> Option<&EditDocument> {
        self.loaded.doc()
    }

    fn claimed(&self) -> bool {
        self.p
            .claim
            .as_ref()
            .is_some_and(|c| c.lease_until > self.now)
    }

    /// The area's `content` row, while its package is not finished.
    fn content_row(&self) -> Option<&PostRow> {
        self.rows.rows.iter().find(|r| r.kind == RowKind::Content)
    }

    fn content_wait(&self, codes: &[&str]) -> Option<(String, Value)> {
        self.content_row()?
            .waits
            .iter()
            .map(|w| (wait_key(w.code), w.facts.clone()))
            .find(|(k, _)| codes.contains(&k.as_str()))
    }

    /// The files of node `n` that still wait for their share (`pending_files`): at `source` its
    /// sources, elsewhere the person's own files for it (its upload runs' outputs).
    fn waiting_files(&self, n: &Node) -> Vec<MaterialId> {
        let pending = &self.p.pending_files;
        if n.key == NodeKey::Source {
            return pending
                .iter()
                .copied()
                .filter(|id| self.p.sources.iter().any(|s| s.material_id == *id))
                .collect();
        }
        let mut out = Vec::new();
        for r in self
            .runs_at(n)
            .filter(|r| r.actor == RunActor::Person && r.tool == "upload")
        {
            for m in &r.outputs.material_ids {
                if pending.contains(m) && !out.contains(m) {
                    out.push(*m);
                }
            }
        }
        out
    }

    /// What a file node waits for while a file of it waits for its share (§3.5, §7.4):
    /// `files_analysing {material_ids}` while one is being analysed; after the analysis
    /// `files_permission {found, material_ids}` (the person's permission) or `files_quality
    /// {finding, material_ids}`. Only the node's own files are named.
    fn files_wait(&self, n: &Node) -> Option<(&'static str, Value)> {
        let ids = self.waiting_files(n);
        let state = |id: &MaterialId| self.rows.files.get(id);
        let analysing: Vec<MaterialId> = ids
            .iter()
            .copied()
            .filter(|id| state(id) == Some(&FileState::Analysing))
            .collect();
        if !analysing.is_empty() {
            return Some(("files_analysing", json!({ "material_ids": analysing })));
        }
        let mut found: Vec<&'static str> = Vec::new();
        let mut unchecked = Vec::new();
        let mut quality = Vec::new();
        for id in &ids {
            match state(id) {
                Some(FileState::Found(words)) => {
                    for w in words {
                        if !found.contains(w) {
                            found.push(w);
                        }
                    }
                    unchecked.push(*id);
                }
                Some(FileState::Unchecked) => unchecked.push(*id),
                Some(FileState::Quality(q)) => quality.push((*id, *q)),
                Some(FileState::Analysing) | None => {}
            }
        }
        if !unchecked.is_empty() {
            return Some((
                "files_permission",
                json!({"found": found, "material_ids": unchecked}),
            ));
        }
        let first = quality.first()?;
        Some((
            "files_quality",
            json!({"finding": posts::quality_word(first.1),
                   "material_ids": quality.iter().map(|(id, _)| *id).collect::<Vec<_>>()}),
        ))
    }

    /// Who gave the node `n` its own file `id`: the person of its upload run (a nameless person
    /// when the run is not kept).
    fn uploader(&self, n: &Node, id: MaterialId) -> Who {
        self.runs_at(n)
            .find(|r| {
                r.actor == RunActor::Person
                    && r.tool == "upload"
                    && r.outputs.material_ids.contains(&id)
            })
            .and_then(|r| r.user_id)
            .map_or(
                Who {
                    kind: WhoKind::Person,
                    name: String::new(),
                    you: false,
                },
                |u| self.names.person(u),
            )
    }

    /// The agent's name the agent-made outputs are shown with: the claim's, else the last plan's,
    /// else the last run's.
    fn agent(&self) -> Who {
        let id = self
            .p
            .claim
            .as_ref()
            .map(|c| c.agent)
            .or_else(|| self.doc().and_then(|d| d.base.as_ref()).map(|b| b.by))
            .or_else(|| self.loaded.runs.iter().find_map(|r| r.agent_connection_id));
        self.names.agent(id)
    }

    fn conflicted(&self, key: NodeKey) -> usize {
        self.doc().map_or(0, |d| {
            d.conflicts()
                .iter()
                .filter(|(o, _)| nodes::node_of_target(d.kind, &o.target) == key)
                .count()
        })
    }

    /// The reason an agent is or is not on its way to the node it does next (§3.5).
    fn agent_reason(&self) -> (NodeStatus, Option<Why>) {
        if self.p.starts_at() > self.now {
            return (
                NodeStatus::Waiting,
                why("starts_at", json!({}), Some(self.p.starts_at())),
            );
        }
        if let Some(at) = self.due.filter(|at| *at > self.now) {
            return (
                NodeStatus::Waiting,
                why("agent_settle", json!({}), Some(at)),
            );
        }
        match self.reach.state {
            wake::ReachState::Ok => (NodeStatus::Waiting, why("agent_now", json!({}), None)),
            wake::ReachState::Asleep => (
                NodeStatus::Waiting,
                why("agent_next", json!({}), self.reach.next_at),
            ),
            wake::ReachState::Late => (
                NodeStatus::Waiting,
                why("agent_late", json!({}), self.reach.next_at),
            ),
            wake::ReachState::None => (NodeStatus::Blocked, why("no_agent", json!({}), None)),
        }
    }

    /// A stage's or a branch's status and reason (§3.2, §3.5).
    fn judge(&self, n: &Node) -> (NodeStatus, Option<Why>) {
        let at = self.pipeline.index(&n.id);
        let before = &self.pipeline.nodes[..at.min(self.pipeline.nodes.len())];
        // 1. Blocked: something only a person clears, no decision of this node.
        if n.key == NodeKey::Versions && self.p.state(self.now) == AreaState::Held {
            let facts = self
                .content_wait(&["delivery_held"])
                .map_or(json!({}), |(_, f)| f);
            return (NodeStatus::Blocked, why("delivery_held", facts, None));
        }
        // A file of the node waiting for its share: at `source` a source, elsewhere the person's
        // own file for the node (its upload run's output).
        if let Some((code, facts)) = self.files_wait(n) {
            return (NodeStatus::Blocked, why(code, facts, None));
        }
        // 2. The person's turn: a guided gate, a change the re-plan could not place, a capture.
        if n.awaits {
            return (
                NodeStatus::PersonTurn,
                why("step_approval", json!({"node": n.id}), None),
            );
        }
        let conflicts = self.conflicted(n.key);
        if conflicts > 0 {
            let edit_id = self.loaded.record.as_ref().map(|r| r.id);
            return (
                NodeStatus::PersonTurn,
                why(
                    "edit_conflict",
                    json!({"edit_id": edit_id, "count": conflicts}),
                    None,
                ),
            );
        }
        if n.key == NodeKey::Source
            && let Some(q) = self
                .p
                .requests
                .iter()
                .find(|q| q.status == RequestStatus::Open)
        {
            return (
                NodeStatus::PersonTurn,
                why(
                    "capture",
                    json!({"request": q.text, "request_id": q.id}),
                    None,
                ),
            );
        }
        // 3. Stale: an input changed since.
        if n.stale {
            let upstream = self
                .p
                .studio
                .as_ref()
                .and_then(|s| s.nodes.get(&n.id))
                .and_then(|record| {
                    before.iter().find(|b| {
                        record
                            .basis
                            .get(&b.id)
                            .is_some_and(|fp| *fp != b.fingerprint)
                    })
                });
            return match upstream {
                Some(u) => (
                    NodeStatus::Stale,
                    why("upstream_changed", json!({"node": u.id}), None),
                ),
                None => (
                    NodeStatus::Stale,
                    why("render_stale", json!({"aspect": n.aspect}), None),
                ),
            };
        }
        // 4. The agent at work on it.
        let is_next = self.next.node == n.id && self.next.because != Because::Deliver;
        if self.claimed() && (n.running || (is_next && !n.complete)) {
            return (NodeStatus::AgentWorking, None);
        }
        // 5–7. Done.
        if n.complete && n.locked && !n.skipped {
            return (NodeStatus::DonePerson, None);
        }
        if n.skipped {
            return (NodeStatus::Skipped, None);
        }
        if n.complete {
            return (NodeStatus::DoneAgent, None);
        }
        // 8. Waiting.
        if let Some(b) = before.iter().find(|b| !b.complete) {
            return (
                NodeStatus::Waiting,
                why("previous", json!({"node": b.id}), None),
            );
        }
        if let Some(b) = before.iter().find(|b| b.awaits) {
            return (
                NodeStatus::Waiting,
                why("awaits_person_elsewhere", json!({"node": b.id}), None),
            );
        }
        if is_next && self.p.needs_agent(self.now) {
            return self.agent_reason();
        }
        // Past the agent's next node: that one first. The next node itself, while the area waits
        // for no agent (held for a person, a capture), has no reason of its own to give.
        if is_next || self.pipeline.node(&self.next.node).is_none() {
            return (NodeStatus::Waiting, None);
        }
        (
            NodeStatus::Waiting,
            why("previous", json!({ "node": self.next.node }), None),
        )
    }

    /// Who made a node's current output.
    fn makers(&self, n: &Node) -> Vec<Who> {
        let mut out: Vec<Who> = Vec::new();
        let mut add = |w: Who| {
            if !out.contains(&w) {
                out.push(w);
            }
        };
        match n.key {
            NodeKey::Source => {
                for s in &self.p.sources {
                    if let Some(m) = self.shared.listed.iter().find(|m| m.id == s.material_id) {
                        add(self.names.actor(&m.created_by));
                    }
                }
            }
            NodeKey::Idea | NodeKey::Script | NodeKey::Material | NodeKey::Text => {
                for s in self
                    .p
                    .steps
                    .iter()
                    .filter(|s| nodes::steps_of(self.pipeline.kind, &n.id).contains(&s.step))
                {
                    match &s.edited {
                        Some(e) => add(self.names.person(e.by)),
                        None => add(self.agent()),
                    }
                }
            }
            NodeKey::Edit | NodeKey::Voice | NodeKey::Cover | NodeKey::Image => {
                if let Some(d) = self.doc() {
                    // Every cover the node shows the person's own file: the agent made none of
                    // it (a person's change of a field of the agent's cover leaves both).
                    let mut covers = d
                        .renders
                        .iter()
                        .filter(|(k, _)| k.starts_with("cover:"))
                        .peekable();
                    let own_covers = n.key == NodeKey::Cover
                        && covers.peek().is_some()
                        && covers.all(|(_, r)| r.by == Maker::Person);
                    if let Some(b) = d.base.as_ref().filter(|_| !own_covers) {
                        add(self.names.agent(Some(b.by)));
                    }
                    for o in d.overrides.iter().filter(|o| {
                        o.state == OverrideState::Applied
                            && nodes::node_of_target(d.kind, &o.target) == n.key
                    }) {
                        add(self.names.person(o.by));
                    }
                    // A cover the person gave as their own file (§7.4).
                    if n.key == NodeKey::Cover {
                        for r in d
                            .renders
                            .iter()
                            .filter(|(k, r)| k.starts_with("cover:") && r.by == Maker::Person)
                            .map(|(_, r)| r)
                        {
                            add(self.uploader(n, r.material_id));
                        }
                    }
                }
            }
            NodeKey::Versions => {
                if self.doc().is_none() && n.complete {
                    add(self.agent());
                }
                if let Some(d) = self.doc() {
                    let a = n.aspect.map(|a| a.key()).unwrap_or_default();
                    for (k, r) in &d.renders {
                        if k == a || k.starts_with(&format!("{a}:")) {
                            match r.by {
                                Maker::Agent => add(self.agent()),
                                Maker::Person => add(self.uploader(n, r.material_id)),
                            }
                        }
                    }
                }
            }
            NodeKey::Publish | NodeKey::Model => {}
        }
        out
    }

    /// The node's one line: a step's output, else the latest done run's summary.
    fn line(&self, n: &Node) -> Option<String> {
        let steps = nodes::steps_of(self.pipeline.kind, &n.id);
        if matches!(
            n.key,
            NodeKey::Idea | NodeKey::Script | NodeKey::Material | NodeKey::Text
        ) {
            return self
                .p
                .steps
                .iter()
                .rev()
                .filter(|s| steps.contains(&s.step))
                .find_map(|s| s.output.clone());
        }
        // A run's summary, else (a production composed without a document) the step's output.
        self.runs_at(n)
            .find(|r| r.status == RunStatus::Done)
            .and_then(|r| r.summary.clone())
            .or_else(|| {
                self.p
                    .steps
                    .iter()
                    .rev()
                    .filter(|s| steps.contains(&s.step))
                    .find_map(|s| s.output.clone())
            })
    }

    /// The runs of a node (its aspect's, for a branch), newest first.
    fn runs_at<'a>(&'a self, n: &'a Node) -> impl Iterator<Item = &'a RunRow> + 'a {
        self.loaded.runs.iter().filter(move |r| {
            r.node == n.key && (n.key != NodeKey::Versions || r.aspect == n.aspect)
        })
    }

    fn counts(&self, n: &Node, merged: Option<&Merged>) -> Option<NodeCounts> {
        match n.key {
            NodeKey::Source => Some(NodeCounts {
                sources: Some(self.p.sources.len() as u32),
                ..NodeCounts::default()
            }),
            NodeKey::Edit => merged.map(|m| NodeCounts {
                items: Some(m.items.len() as u32),
                duration_ms: Some(m.duration_ms),
                ..NodeCounts::default()
            }),
            NodeKey::Image => merged.map(|m| NodeCounts {
                items: Some(m.items.len() as u32),
                candidates: Some(m.items.iter().map(|i| i.candidates.len() as u32).sum()),
                ..NodeCounts::default()
            }),
            NodeKey::Voice => merged.map(|m| NodeCounts {
                items: Some(m.captions.len() as u32),
                ..NodeCounts::default()
            }),
            _ => None,
        }
    }

    fn cost(&self, n: &Node) -> Vec<Money> {
        if n.key == NodeKey::Versions {
            return sum(self
                .runs_at(n)
                .filter_map(|r| r.cost.as_ref())
                .map(|c| Money {
                    amount_minor: c.amount_minor,
                    currency: c.currency.clone(),
                    estimated: c.basis == CostBasis::Estimated,
                }));
        }
        sum(self
            .totals
            .iter()
            .filter(|t| t.node == n.key)
            .map(|t| Money {
                amount_minor: t.amount_minor,
                currency: t.currency.clone(),
                estimated: t.estimated,
            }))
    }

    fn actions(&self, n: &Node) -> NodeActions {
        let person = self.viewer.person && self.viewer.manage && !self.p.archived;
        let mut a = NodeActions::default();
        if !person {
            return a;
        }
        a.ask = Some(AskRef {
            package_revision: self.p.packages.last().map(|k| k.revision),
        });
        // Whenever the node waits for the person (a guided completion, locked or not), and on a
        // complete node of the agent's not approved yet; never on `source`, which is the
        // person's files.
        if n.key != NodeKey::Source
            && n.complete
            && !n.skipped
            && (n.awaits || (!n.locked && !n.approved))
        {
            a.approve = Some(ApproveRef {
                fingerprint: n.fingerprint.clone(),
            });
        }
        if matches!(n.key, NodeKey::Idea | NodeKey::Script | NodeKey::Text) {
            a.edit_text = Some(EditTextRef {
                steps: nodes::steps_of(self.pipeline.kind, &n.id),
            });
        }
        // One's own file (§7.4): `materials.work` too, an owner or a manager in person; the
        // document's nodes once there is a document.
        if self.viewer.previews
            && self.viewer.decider
            && super::upload::takes_upload(n.key, &self.loaded)
        {
            a.upload = Some(UploadRef {
                project_id: self.p.id,
                node_id: n.id.clone(),
            });
        }
        if matches!(
            n.key,
            NodeKey::Edit | NodeKey::Voice | NodeKey::Cover | NodeKey::Image
        ) && let Some(rec) = &self.loaded.record
        {
            a.commands = Some(CommandsRef {
                edit_id: rec.id,
                expected_revision: rec.document.revision,
            });
        }
        a
    }

    fn approved(&self, n: &Node) -> Option<ApprovalOut> {
        if !n.approved {
            return None;
        }
        let a = self
            .p
            .studio
            .as_ref()?
            .nodes
            .get(&n.id)?
            .approved
            .as_ref()?;
        Some(ApprovalOut {
            by_name: self.names.person(a.by).name,
            at: a.at,
        })
    }

    /// When the current attempt began: the last delivery (every run before the first).
    /// A finished production's (its package stands, no redo since) is the one that made that
    /// package: from the delivery before it.
    fn attempt(&self) -> Option<OffsetDateTime> {
        let n = self.p.packages.len();
        let finished = n > 0 && self.p.redo.is_none() && self.p.done_at().is_some();
        let before = if finished {
            n.checked_sub(2)
        } else {
            n.checked_sub(1)
        };
        before.map(|k| self.p.packages[k].delivered_at)
    }
}

/// Sums per currency, in the order first met.
fn sum(items: impl Iterator<Item = Money>) -> Vec<Money> {
    let mut out: Vec<Money> = Vec::new();
    for m in items {
        match out.iter_mut().find(|x| x.currency == m.currency) {
            Some(x) => {
                x.amount_minor = x.amount_minor.saturating_add(m.amount_minor);
                x.estimated |= m.estimated;
            }
            None => out.push(m),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The graph
// ---------------------------------------------------------------------------------------------

/// The lanes of `n` branches around the main line: 0; -1, 1; -2, 0, 2; …
fn lanes(n: usize) -> Vec<i8> {
    (0..n).map(|i| (2 * i as i8) - (n as i8 - 1)).collect()
}

/// The aspect a post row's version shows: the format of its render, else the first of the
/// production's its format takes.
fn row_aspect(read: &Read, row: &PostRow) -> Option<Aspect> {
    let version = row.version_id.and_then(|id| {
        read.p
            .packages
            .iter()
            .flat_map(|k| k.versions.iter())
            .find(|v| v.id == id)
    });
    if let (Some(v), Some(d)) = (version, read.doc()) {
        for (k, r) in &d.renders {
            if v.material_ids.contains(&r.material_id)
                && let Some(a) = Aspect::parse(k.split(':').next().unwrap_or(k))
            {
                return Some(a);
            }
        }
    }
    let format = row.format?;
    read.pipeline
        .aspects
        .iter()
        .copied()
        .find(|a| nodes::aspect_fits(format, *a))
}

/// A post row's status as its publish node's (§3.3).
fn row_status(row: &PostRow) -> (NodeStatus, Option<Why>) {
    let first = row
        .waits
        .first()
        .map(|w| (wait_key(w.code), w.facts.clone()));
    let first_why = || first.clone().and_then(|(c, f)| why(&c, f, None));
    match row.status {
        RowStatus::Failed => (
            NodeStatus::Blocked,
            first_why().or(why("failed", json!({}), None)),
        ),
        RowStatus::Paused => (NodeStatus::Blocked, why("braked", json!({}), None)),
        RowStatus::WaitingYou => match &first {
            Some((c, _)) if BLOCKING_WAITS.contains(&c.as_str()) => {
                (NodeStatus::Blocked, first_why())
            }
            _ => (NodeStatus::PersonTurn, first_why()),
        },
        RowStatus::Published | RowStatus::TiktokDraft => (NodeStatus::DoneAgent, None),
        RowStatus::Scheduling
        | RowStatus::Scheduled
        | RowStatus::Revising
        | RowStatus::Preparing => (NodeStatus::Waiting, first_why()),
    }
}

/// The rows of the current package's versions and their posts.
fn current_rows(read: &Read) -> Vec<&PostRow> {
    let current: BTreeSet<Uuid> = read
        .p
        .packages
        .last()
        .map(|k| k.versions.iter().map(|v| v.id).collect())
        .unwrap_or_default();
    read.rows
        .rows
        .iter()
        .filter(|r| matches!(r.kind, RowKind::Post | RowKind::Version))
        .filter(|r| r.version_id.is_some_and(|v| current.contains(&v)))
        .collect()
}

fn graph_of(read: &Read) -> StudioGraph {
    let p = &read.p;
    let merged = read.loaded.merged();
    let mut out: Vec<StudioNode> = Vec::new();
    let node = |n: &Node, column: u8, lane: i8| {
        let (status, why) = read.judge(n);
        StudioNode {
            id: n.id.clone(),
            key: n.key.key().to_owned(),
            aspect: n.aspect,
            column,
            lane,
            status,
            why,
            by: read.makers(n),
            locked: n.locked,
            approved: read.approved(n),
            line: read.line(n),
            counts: read.counts(n, merged.as_ref()),
            cost: read.cost(n),
            actions: read.actions(n),
            row_id: None,
            accounts: None,
        }
    };
    let stages: Vec<&Node> = read
        .pipeline
        .nodes
        .iter()
        .filter(|n| n.key != NodeKey::Versions)
        .collect();
    let mut column: u8 = 0;
    for n in &stages {
        out.push(node(n, column, 0));
        column += 1;
    }
    // The undecided production's `?` (D45).
    if read.pipeline.kind.is_none() {
        out.push(StudioNode {
            id: "undecided".into(),
            key: "undecided".into(),
            aspect: None,
            column,
            lane: 0,
            status: NodeStatus::Waiting,
            why: why("kind_undecided", json!({}), None),
            by: vec![],
            locked: false,
            approved: None,
            line: None,
            counts: None,
            cost: vec![],
            actions: NodeActions::default(),
            row_id: None,
            accounts: None,
        });
        column += 1;
    }
    let branches: Vec<&Node> = read
        .pipeline
        .nodes
        .iter()
        .filter(|n| n.key == NodeKey::Versions)
        .collect();
    let lane_of: BTreeMap<Option<Aspect>, i8> = branches
        .iter()
        .zip(lanes(branches.len()))
        .map(|(n, l)| (n.aspect, l))
        .collect();
    for n in &branches {
        out.push(node(n, column, lane_of[&n.aspect]));
    }
    if !branches.is_empty() {
        column += 1;
    }
    // The publish nodes (§3.3), each after its format's branch; a production that draws no
    // branch (legacy) puts them one per lane after its last stage.
    let deliver_next = read.next.because == Because::Deliver;
    let last_stage = stages.last().map(|n| n.id.clone());
    if p.packages.is_empty() {
        if read.pipeline.kind.is_some() {
            let own_lanes = lanes(read.pipeline.aspects.len());
            for (a, own) in read.pipeline.aspects.iter().zip(own_lanes) {
                let branch = format!("versions:{}", a.key());
                let previous = if read.pipeline.node(&branch).is_some() {
                    Some(branch)
                } else {
                    last_stage.clone()
                };
                let accounts: Vec<PublishAccount> = read
                    .rows
                    .postable
                    .iter()
                    .filter(|(c, _)| {
                        jt_studio::supported_formats(&c.kind_key)
                            .iter()
                            .any(|f| nodes::aspect_fits(*f, *a))
                    })
                    .map(|(c, gate)| PublishAccount {
                        capability_id: c.id,
                        kind: c.kind_key.clone(),
                        name: c.name.clone(),
                        requires_human_approval: *gate,
                    })
                    .collect();
                let (status, why) = if accounts.is_empty() {
                    (
                        NodeStatus::Blocked,
                        why("no_account_for_aspect", json!({"aspect": a}), None),
                    )
                } else if deliver_next && read.claimed() {
                    (NodeStatus::AgentWorking, None)
                } else if deliver_next && p.needs_agent(read.now) {
                    read.agent_reason()
                } else {
                    (
                        NodeStatus::Waiting,
                        previous.and_then(|n| why("previous", json!({ "node": n }), None)),
                    )
                };
                out.push(StudioNode {
                    id: format!("publish:{}", a.key()),
                    key: "publish".into(),
                    aspect: Some(*a),
                    column,
                    lane: lane_of.get(&Some(*a)).copied().unwrap_or(own),
                    status,
                    why,
                    by: vec![],
                    locked: false,
                    approved: None,
                    line: None,
                    counts: None,
                    cost: vec![],
                    actions: NodeActions::default(),
                    row_id: None,
                    accounts: Some(accounts),
                });
            }
        }
    } else {
        let mut per_lane: BTreeMap<i8, u8> = BTreeMap::new();
        let rows = current_rows(read);
        let own_lanes = lanes(rows.len());
        for (row, own) in rows.into_iter().zip(own_lanes) {
            let aspect = row_aspect(read, row);
            // A row of a format with no branch (a legacy production) takes a lane of its own.
            let lane = if lane_of.is_empty() {
                own
            } else {
                lane_of.get(&aspect).copied().unwrap_or(0)
            };
            let shift = per_lane.entry(lane).or_default();
            let (status, why) = row_status(row);
            out.push(StudioNode {
                id: format!("publish:{}", row.id),
                key: "publish".into(),
                aspect,
                column: column + *shift,
                lane,
                status,
                why,
                by: vec![],
                locked: false,
                approved: None,
                line: row.channel.as_ref().map(|c| c.label.clone()),
                counts: None,
                cost: vec![],
                actions: NodeActions::default(),
                row_id: Some(row.id.clone()),
                accounts: None,
            });
            *shift += 1;
        }
    }
    // The model sub-nodes (§9.6): a node's models of this attempt, else the effective choice.
    let since = read.attempt();
    for n in &stages {
        let Some(stage) = out
            .iter()
            .find(|s| s.id == n.id)
            .map(|s| (s.column, s.lane))
        else {
            continue;
        };
        let mut j: i8 = 0;
        for &kind in n.key.job_kinds() {
            let used = read.runs_at(n).find(|r| {
                r.job_kind == Some(kind)
                    && r.model_key.is_some()
                    && since.is_none_or(|s| r.started_at >= s)
            });
            let label = match (used, read.effective.get(&kind)) {
                (Some(r), _) => r
                    .model_id
                    .and_then(|id| read.declared.iter().find(|m| m.id == id))
                    .map_or_else(
                        || r.model_key.clone().unwrap_or_default(),
                        |m| m.label.clone(),
                    ),
                (None, Some(e)) => e.label.clone(),
                (None, None) => continue,
            };
            let person = read.viewer.person && read.viewer.manage && !p.archived;
            out.push(StudioNode {
                id: format!("model:{}:{}", n.id, kind.key()),
                key: "model".into(),
                aspect: None,
                column: stage.0,
                lane: stage.1 + 2 + j,
                status: if used.is_some() {
                    NodeStatus::DoneAgent
                } else {
                    NodeStatus::Waiting
                },
                why: None,
                by: used
                    .map(|r| vec![read.names.agent(r.agent_connection_id)])
                    .unwrap_or_default(),
                locked: false,
                approved: None,
                line: Some(label),
                counts: None,
                cost: sum(read
                    .runs_at(n)
                    .filter(|r| r.job_kind == Some(kind))
                    .filter_map(|r| r.cost.as_ref())
                    .map(|c| Money {
                        amount_minor: c.amount_minor,
                        currency: c.currency.clone(),
                        estimated: c.basis == CostBasis::Estimated,
                    })),
                actions: NodeActions {
                    model: person.then_some(ModelRef {
                        expected_revision: p.revision,
                    }),
                    ..NodeActions::default()
                },
                row_id: None,
                accounts: None,
            });
            j += 1;
        }
    }
    let delivered = !p.packages.is_empty();
    // What a change does to the delivered content: the current package's posts.
    let consequence = delivered.then(|| {
        let posts: Vec<&PostRow> = current_rows(read);
        let out = |r: &&PostRow| matches!(r.status, RowStatus::Published | RowStatus::TiktokDraft);
        Consequence {
            unsent: posts
                .iter()
                .filter(|r| !out(r))
                .map(|r| SiblingOut {
                    row_id: r.id.clone(),
                    channel: r.channel.as_ref().map(|c| json!(c)),
                    publish_at: r.publish_at,
                    status: json!(r.status),
                })
                .collect(),
            published: posts.iter().filter(|r| out(r)).count() as u32,
        }
    });
    StudioGraph {
        project_id: p.id,
        title: posts::first_line(&p.title),
        revision: p.revision,
        kind: read.pipeline.kind.into(),
        mode: p.studio.as_ref().map(|s| s.mode).unwrap_or_default(),
        aspects: read.pipeline.aspects.clone(),
        legacy: read.pipeline.legacy,
        delivered,
        archived: p.archived,
        nodes: out,
        total: sum(read.totals.iter().map(|t| Money {
            amount_minor: t.amount_minor,
            currency: t.currency.clone(),
            estimated: t.estimated,
        })),
        consequence,
        actions: GraphActions {
            set: read.viewer.person && read.viewer.manage && !p.archived,
        },
        previews: read.viewer.previews,
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphInput {
    pub project_id: Uuid,
}

/// `content.studio_graph` (§10.1): the production as the canvas draws it.
pub async fn studio_graph(d: &Deps, ctx: &Ctx, i: GraphInput) -> Result<StudioGraph, AppError> {
    let read = read(d, ctx, i.project_id).await?;
    Ok(graph_of(&read))
}

// ---------------------------------------------------------------------------------------------
// The node
// ---------------------------------------------------------------------------------------------

/// A file the node panel can show (§11.4): its signed preview address (a source's proxy when it
/// has one), `null` without `materials.work`, and what the document's cache knows of its head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaRef {
    pub material_id: MaterialId,
    pub mime: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    pub ai_generated: bool,
    /// `agent` or `person`: who made the material.
    pub by: WhoKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditedOut {
    pub by_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalOut {
    pub output: Option<String>,
    pub text: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// A step of the node's span in the current attempt (§7.3): `at` is what `content.step_edit`
/// names as `expected_at` (`null`: not reported yet).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeStep {
    pub step: u8,
    #[serde(with = "time::serde::rfc3339::option")]
    pub at: Option<OffsetDateTime>,
    pub note: String,
    pub output: Option<String>,
    pub text: Option<String>,
    pub edited: Option<EditedOut>,
    pub proposal: Option<ProposalOut>,
}

/// A standing or answered request reaching the node (§7.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeRequest {
    pub id: Uuid,
    pub kind: RedoKind,
    pub note: Option<String>,
    pub by_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub answered_at: Option<OffsetDateTime>,
}

/// One line of "Nasıl üretildi" (§8.2): the panel words it from its code and facts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryItem {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub who: Who,
    pub code: String,
    pub facts: Value,
    pub model: Option<String>,
    pub cost: Option<Money>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUsed {
    pub key: String,
    pub label: String,
    pub provider: Option<String>,
    pub deviation: bool,
}

/// A `model:{node}:{job_kind}` sub-node's panel (§9.6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelNodeOut {
    pub job_kind: JobKind,
    /// The stage node it hangs under.
    pub stage: String,
    /// The model the node's runs used in the current attempt.
    pub used: Option<ModelUsed>,
    /// The effective choice (§9.5).
    pub choice: Option<EffectiveModel>,
    /// `AreaStudio.models[job_kind]`: this content's own choice; `null`: the workspace's.
    pub production: Option<StudioModelId>,
}

/// A photo item's candidate, with the label of the model its run declared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateOut {
    pub id: CandidateId,
    pub material_id: MaterialId,
    pub kind: CandidateKind,
    pub model: Option<String>,
}

/// An item of the merged view, the removed ones at their place, with the fields the person holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemOut {
    pub id: ItemId,
    pub material_id: Option<MaterialId>,
    pub in_ms: u32,
    pub out_ms: u32,
    pub label: String,
    pub frames: BTreeMap<Aspect, Crop>,
    pub candidates: Vec<CandidateOut>,
    pub pick: Option<CandidateId>,
    pub removed: bool,
    /// Its material is gone (erased, or no longer the area's): it is not shown.
    pub missing: bool,
    pub locked: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueOut {
    pub id: CueId,
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayOut {
    pub id: CueId,
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
    pub place: Place,
    /// Empty: every format.
    pub aspects: Vec<Aspect>,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceOut {
    pub text: String,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicOut {
    pub label: String,
    pub start_ms: u32,
    pub end_ms: Option<u32>,
    pub source: MusicSource,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverOut {
    #[serde(flatten)]
    pub cover: CoverRef,
    pub locked: bool,
}

/// A person's change the agent's re-plan could not place (§4.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictView {
    pub id: String,
    pub target: Target,
    pub field: Field,
    pub snapshot: Value,
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    pub cause: ConflictCause,
}

/// The edit document as the node panel reads it (§4.3): the merged view flat, with the person's
/// locks on each line, the open proposals and conflicts, the renders.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeEdit {
    pub edit_id: EditId,
    pub revision: u64,
    pub base_number: u32,
    pub aspects: Vec<Aspect>,
    pub items: Vec<ItemOut>,
    pub captions: Vec<CueOut>,
    pub overlays: Vec<OverlayOut>,
    pub voice: Option<VoiceOut>,
    pub music: Option<MusicOut>,
    pub cover: Option<CoverOut>,
    /// The merged duration (video), live items only.
    pub duration_ms: u64,
    pub proposals: Vec<Proposal>,
    pub conflicts: Vec<ConflictView>,
    pub renders: BTreeMap<String, RenderOut>,
}

/// One delivery of the content, as [`StudioNodeOut::deliveries`] shows it: its first version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeliveryOut {
    pub revision: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub delivered_at: OffsetDateTime,
    pub text: String,
    pub material_ids: Vec<MaterialId>,
}

/// `content.studio_node`'s answer: everything the side panel draws of one node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudioNodeOut {
    pub node: StudioNode,
    pub steps: Vec<NodeStep>,
    pub edit: Option<NodeEdit>,
    /// Every file this read shows, by material id.
    pub media: BTreeMap<MaterialId, MediaRef>,
    /// The node's own files, in order.
    pub files: Vec<MaterialId>,
    /// The area's materials a clip may be replaced with (`Değiştir`).
    pub choices: Vec<MaterialId>,
    pub history: Vec<HistoryItem>,
    /// On the formats and the post, once the content was delivered more than once: each delivery kept,
    /// newest first, to be seen side by side.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliveries: Vec<DeliveryOut>,
    pub total: Vec<Money>,
    pub requests: Vec<NodeRequest>,
    pub model: Option<ModelNodeOut>,
    /// When the signed addresses of `media` lapse; the panel reads again before.
    #[serde(with = "time::serde::rfc3339::option")]
    pub preview_expires_at: Option<OffsetDateTime>,
}

fn applied_fields(doc: &EditDocument, target: &Target) -> Vec<Field> {
    doc.overrides
        .iter()
        .filter(|o| o.state == OverrideState::Applied && &o.target == target)
        .map(|o| o.field)
        .collect()
}

/// The document as the node panel reads it.
fn node_edit(read: &Read, models: &BTreeMap<jt_studio::StudioRunId, String>) -> Option<NodeEdit> {
    let rec = read.loaded.record.as_ref()?;
    let doc = &rec.document;
    let merged = doc.merged(&read.loaded.media);
    let fingerprints = merged.fingerprints();
    let item = |i: &jt_studio::edit::Item, removed: bool, missing: bool| ItemOut {
        id: i.id.clone(),
        material_id: i.material_id,
        in_ms: i.in_ms,
        out_ms: i.out_ms,
        label: i.label.clone(),
        frames: i.frames.clone(),
        candidates: i
            .candidates
            .iter()
            .map(|c| CandidateOut {
                id: c.id.clone(),
                material_id: c.material_id,
                kind: c.kind,
                model: c.run_id.and_then(|r| models.get(&r).cloned()),
            })
            .collect(),
        pick: i.pick.clone(),
        removed,
        missing,
        locked: applied_fields(doc, &Target::Item(i.id.clone())),
    };
    // Live items in output order; a removed one after the live item before it in the base.
    let mut items: Vec<ItemOut> = merged.items.iter().map(|i| item(i, false, false)).collect();
    let base: Vec<&ItemId> = doc
        .base
        .as_ref()
        .map(|b| b.items.iter().map(|i| &i.id).collect())
        .unwrap_or_default();
    for r in &merged.removed {
        let at = base.iter().position(|id| **id == r.id);
        let after = at.and_then(|at| {
            base[..at]
                .iter()
                .rev()
                .find_map(|id| items.iter().position(|x| &x.id == *id))
        });
        let place = after.map_or(0, |n| n + 1);
        items.insert(place.min(items.len()), item(r, true, false));
    }
    for id in &merged.missing {
        if let Some(i) = doc
            .base
            .as_ref()
            .and_then(|b| b.items.iter().find(|i| &i.id == id))
        {
            items.push(item(i, false, true));
        }
    }
    let locked = |t: Target| !applied_fields(doc, &t).is_empty();
    Some(NodeEdit {
        edit_id: rec.id,
        revision: doc.revision,
        base_number: doc.base_number(),
        aspects: merged.aspects.clone(),
        items,
        captions: merged
            .captions
            .iter()
            .map(|c| CueOut {
                id: c.id.clone(),
                start_ms: c.start_ms,
                end_ms: c.end_ms,
                text: c.text.clone(),
                locked: locked(Target::Cue(c.id.clone())),
            })
            .collect(),
        overlays: merged
            .overlays
            .iter()
            .map(|o| OverlayOut {
                id: o.id.clone(),
                start_ms: o.start_ms,
                end_ms: o.end_ms,
                text: o.text.clone(),
                place: o.place,
                aspects: o.aspects.clone(),
                locked: locked(Target::Overlay(o.id.clone())),
            })
            .collect(),
        voice: merged.voice.as_ref().map(|v| VoiceOut {
            text: v.text.clone(),
            locked: locked(Target::Voice),
        }),
        music: merged.music.as_ref().map(|m| MusicOut {
            label: m.label.clone(),
            start_ms: m.start_ms,
            end_ms: m.end_ms,
            source: m.source,
        }),
        cover: merged.cover.as_ref().map(|c| CoverOut {
            cover: c.clone(),
            locked: locked(Target::Cover),
        }),
        duration_ms: merged.duration_ms,
        proposals: doc.proposals.clone(),
        conflicts: doc
            .conflicts()
            .into_iter()
            .map(|(o, cause)| ConflictView {
                id: o.id.clone(),
                target: o.target.clone(),
                field: o.field,
                snapshot: o.snapshot.clone(),
                at: o.at,
                cause,
            })
            .collect(),
        renders: doc
            .renders
            .iter()
            .map(|(k, r)| {
                (
                    k.clone(),
                    RenderOut {
                        material_id: r.material_id,
                        edit_revision: r.edit_revision,
                        fresh: r.by == Maker::Person || fingerprints.get(k) == Some(&r.fingerprint),
                        by: r.by,
                    },
                )
            })
            .collect(),
    })
}

/// The document node a logged command touched (§8.2), from its JSON.
fn node_of_command(kind: jt_studio::edit::StudioKind, c: &Value) -> Option<NodeKey> {
    let op = c["op"].as_str()?;
    let target: Option<Target> = match op {
        "trim" | "move" | "remove" | "restore" | "replace" | "frame_set" => {
            Some(Target::Item(ItemId::new(c["item"].as_str()?)))
        }
        "cover_set" => Some(Target::Cover),
        _ => serde_json::from_value(c["target"].clone()).ok(),
    };
    target.map(|t| nodes::node_of_target(kind, &t))
}

/// The node's history (§8.2), newest first.
fn history(
    read: &Read,
    n: &Node,
    log: &[crate::ports::studio_edits::EditLogRow],
) -> Vec<HistoryItem> {
    let names = &read.names;
    let mut out: Vec<HistoryItem> = Vec::new();
    let steps = nodes::steps_of(read.pipeline.kind, &n.id);
    for s in read.p.steps.iter().filter(|s| steps.contains(&s.step)) {
        match &s.edited {
            Some(e) => out.push(HistoryItem {
                at: e.at,
                who: names.person(e.by),
                code: "step_edit".into(),
                facts: json!({"step": s.step}),
                model: None,
                cost: None,
            }),
            None => out.push(HistoryItem {
                at: s.at,
                who: read.agent(),
                code: "step_report".into(),
                facts: json!({"step": s.step, "note": s.note, "output": s.output}),
                model: None,
                cost: None,
            }),
        }
        if let Some(p) = &s.proposal {
            out.push(HistoryItem {
                at: p.at,
                who: names.agent(Some(p.by)),
                code: "proposal".into(),
                facts: json!({"step": s.step, "output": p.output, "state": "open"}),
                model: None,
                cost: None,
            });
        }
    }
    for r in read.runs_at(n) {
        let model = r.model_id.and_then(|id| {
            read.declared
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.label.clone())
        });
        out.push(HistoryItem {
            at: r.finished_at.unwrap_or(r.started_at),
            who: match r.actor {
                RunActor::Agent => names.agent(r.agent_connection_id),
                RunActor::Person => r.user_id.map_or(
                    Who {
                        kind: WhoKind::Person,
                        name: String::new(),
                        you: false,
                    },
                    |u| names.person(u),
                ),
            },
            code: if r.actor == RunActor::Person && r.tool == "upload" {
                "file".into()
            } else {
                "run".into()
            },
            facts: json!({"summary": r.summary, "status": r.status, "tool": r.tool,
                          "deviation": r.deviation, "count": r.outputs.material_ids.len()}),
            model: model.or_else(|| r.model_key.clone()),
            cost: r.cost.as_ref().map(|c| Money {
                amount_minor: c.amount_minor,
                currency: c.currency.clone(),
                estimated: c.basis == CostBasis::Estimated,
            }),
        });
    }
    if let Some(doc) = read.doc() {
        let merged = doc.merged(&read.loaded.media);
        for row in log {
            for c in &row.commands {
                let op = c["op"].as_str().unwrap_or_default();
                if op == "plan" {
                    if n.key.job_kinds().is_empty() && n.key != NodeKey::Image {
                        continue;
                    }
                    if !matches!(
                        n.key,
                        NodeKey::Edit | NodeKey::Voice | NodeKey::Cover | NodeKey::Image
                    ) {
                        continue;
                    }
                    out.push(HistoryItem {
                        at: row.at,
                        who: names.editor(&row.actor),
                        code: "plan".into(),
                        facts: json!({"base_number": row.base_number,
                                      "duration_ms": row.duration_ms}),
                        model: None,
                        cost: None,
                    });
                    continue;
                }
                if node_of_command(doc.kind, c) != Some(n.key) {
                    continue;
                }
                let index = c["item"]
                    .as_str()
                    .and_then(|id| merged.items.iter().position(|i| i.id.as_str() == id))
                    .map(|i| i + 1);
                out.push(HistoryItem {
                    at: row.at,
                    who: names.editor(&row.actor),
                    code: "edit".into(),
                    facts: json!({"op": op, "index": index, "aspect": c.get("aspect"),
                                  "kind": doc.kind}),
                    model: None,
                    cost: None,
                });
            }
        }
        for o in doc
            .proposals
            .iter()
            .filter(|o| nodes::node_of_target(doc.kind, &o.target) == n.key)
        {
            out.push(HistoryItem {
                at: o.at,
                who: names.agent(Some(o.by)),
                code: "proposal".into(),
                facts: json!({"reason": o.reason, "state": "open"}),
                model: None,
                cost: None,
            });
        }
        for (o, _) in doc
            .conflicts()
            .into_iter()
            .filter(|(o, _)| nodes::node_of_target(doc.kind, &o.target) == n.key)
        {
            out.push(HistoryItem {
                at: o.at,
                who: names.person(o.by),
                code: "conflict".into(),
                facts: json!({"label": conflict_label(o), "state": "open"}),
                model: None,
                cost: None,
            });
        }
    }
    for i in read.p.redo.iter().flat_map(|r| &r.items) {
        if i.node.as_deref().is_some_and(|x| x != n.id) {
            continue;
        }
        out.push(HistoryItem {
            at: i.at,
            who: names.person(i.by),
            code: "request".into(),
            facts: json!({"request": i.kind, "note": i.note, "answered": i.answered_at.is_some()}),
            model: None,
            cost: None,
        });
    }
    if let Some(a) = read
        .p
        .studio
        .as_ref()
        .and_then(|s| s.nodes.get(&n.id))
        .and_then(|r| r.approved.as_ref())
    {
        out.push(HistoryItem {
            at: a.at,
            who: names.person(a.by),
            code: "approval".into(),
            facts: json!({"current": n.approved}),
            model: None,
            cost: None,
        });
    }
    if n.key == NodeKey::Source {
        for s in &read.p.sources {
            if let Some(m) = read.shared.listed.iter().find(|m| m.id == s.material_id)
                && matches!(m.created_by, Actor::Human { .. })
            {
                out.push(HistoryItem {
                    at: m.created_at,
                    who: names.actor(&m.created_by),
                    code: "file".into(),
                    facts: json!({"count": 1}),
                    model: None,
                    cost: None,
                });
            }
        }
    }
    out.sort_by_key(|h| std::cmp::Reverse(h.at));
    out
}

/// What a conflicted change named, as the person last saw it: its label or text.
fn conflict_label(o: &Override) -> Option<String> {
    o.snapshot["label"]
        .as_str()
        .or_else(|| o.snapshot["text"].as_str())
        .map(str::to_owned)
}

/// The node's own files, in order (§11.4).
fn files_of(read: &Read, n: &Node) -> Vec<MaterialId> {
    let doc = read.doc();
    match n.key {
        NodeKey::Source => read.p.sources.iter().map(|s| s.material_id).collect(),
        NodeKey::Material => {
            let sources: BTreeSet<MaterialId> =
                read.p.sources.iter().map(|s| s.material_id).collect();
            let renders: BTreeSet<MaterialId> = doc
                .map(|d| {
                    d.renders
                        .values()
                        .map(|r| r.material_id)
                        .chain(d.proxies.values().copied())
                        .collect()
                })
                .unwrap_or_default();
            // The person's own files for the document's nodes are those nodes' (§7.4).
            let own: BTreeSet<MaterialId> = read
                .p
                .studio
                .as_ref()
                .map(|s| s.own_files.iter().copied().collect())
                .unwrap_or_default();
            read.loaded
                .available
                .iter()
                .copied()
                .filter(|m| !sources.contains(m) && !renders.contains(m) && !own.contains(m))
                .collect()
        }
        NodeKey::Image => match doc {
            Some(d) => d
                .merged(&read.loaded.media)
                .items
                .iter()
                .flat_map(|i| i.candidates.iter().map(|c| c.material_id))
                .collect(),
            // Composed without a document: what its runs made, else what was delivered.
            None => {
                let made: Vec<MaterialId> = read
                    .runs_at(n)
                    .flat_map(|r| r.outputs.material_ids.iter().copied())
                    .collect();
                if made.is_empty() {
                    delivered_of(read, None)
                } else {
                    made
                }
            }
        },
        // One file is listed once, whatever number of formats it stands for.
        NodeKey::Cover => doc
            .map(|d| {
                let mut ids: Vec<MaterialId> = Vec::new();
                if let Some(CoverRef::Still { material_id }) = &d.merged(&read.loaded.media).cover {
                    ids.push(*material_id);
                }
                for r in d
                    .renders
                    .iter()
                    .filter(|(k, _)| k.starts_with("cover:"))
                    .map(|(_, r)| r)
                {
                    if !ids.contains(&r.material_id) {
                        ids.push(r.material_id);
                    }
                }
                ids
            })
            .unwrap_or_default(),
        NodeKey::Versions if doc.is_none() => delivered_of(read, n.aspect),
        NodeKey::Versions => {
            let a = n.aspect.map(|a| a.key()).unwrap_or_default();
            let mut seen = BTreeSet::new();
            doc.map(|d| {
                d.renders
                    .iter()
                    .filter(|(k, _)| *k == a || k.starts_with(&format!("{a}:")))
                    .map(|(_, r)| r.material_id)
                    .filter(|m| seen.insert(*m))
                    .collect()
            })
            .unwrap_or_default()
        }
        NodeKey::Edit | NodeKey::Voice => doc
            .map(|d| {
                let mut seen = BTreeSet::new();
                d.merged(&read.loaded.media)
                    .items
                    .iter()
                    .filter_map(|i| i.material_id)
                    .filter(|m| seen.insert(*m))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The materials of the current package's versions (of a format `aspect` takes, when given): what
/// a production composed without a document delivered.
fn delivered_of(read: &Read, aspect: Option<Aspect>) -> Vec<MaterialId> {
    let mut seen = BTreeSet::new();
    read.p
        .packages
        .last()
        .map(|k| {
            k.versions
                .iter()
                .filter(|v| aspect.is_none_or(|a| nodes::aspect_fits(v.format, a)))
                .flat_map(|v| v.material_ids.iter().copied())
                .filter(|m| seen.insert(*m))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInput {
    pub project_id: Uuid,
    pub node_id: String,
}

/// `content.studio_node` (§10.1): one node as its side panel shows it (§11.4). `VALIDATION
/// node_unknown` for an id the production's graph has not.
pub async fn studio_node(d: &Deps, ctx: &Ctx, i: NodeInput) -> Result<StudioNodeOut, AppError> {
    let read = read(d, ctx, i.project_id).await?;
    let graph = graph_of(&read);
    let node = graph
        .nodes
        .iter()
        .find(|n| n.id == i.node_id)
        .cloned()
        .ok_or_else(|| {
            AppError::validation(
                "the production has no such node",
                json!({"field": "node_id", "reason": "node_unknown"}),
            )
        })?;
    // A model sub-node's panel is its model's; its stage is the node of the rest.
    let model_of = i.node_id.strip_prefix("model:").and_then(|rest| {
        let (stage, kind) = rest.rsplit_once(':')?;
        Some((stage.to_owned(), JobKind::parse(kind)?))
    });
    let stage_id = model_of
        .as_ref()
        .map_or(i.node_id.as_str(), |(s, _)| s.as_str());
    let stage = read.pipeline.node(stage_id).cloned();
    // The document's log is read for a document node's history only.
    let doc_node = stage.as_ref().is_some_and(|n| {
        model_of.is_none()
            && matches!(
                n.key,
                NodeKey::Edit | NodeKey::Voice | NodeKey::Cover | NodeKey::Image
            )
    });
    let log = match read.loaded.record.as_ref().filter(|_| doc_node) {
        Some(rec) => {
            let mut r = d.uow.tenant(ctx.workspace_id).await?;
            r.studio_edits()
                .edit_log(rec.id, None, crate::ports::studio_edits::MAX_EDIT_LOG_PAGE)
                .await?
        }
        None => Vec::new(),
    };
    let run_models: BTreeMap<jt_studio::StudioRunId, String> = read
        .loaded
        .runs
        .iter()
        .filter_map(|r| {
            let label = r
                .model_id
                .and_then(|id| read.declared.iter().find(|m| m.id == id))
                .map(|m| m.label.clone())
                .or_else(|| r.model_key.clone())?;
            Some((r.id, label))
        })
        .collect();
    let (steps, edit, files, history) = match &stage {
        Some(n) if model_of.is_none() => {
            let span = nodes::steps_of(read.pipeline.kind, &n.id);
            let steps = span
                .iter()
                .map(|&step| {
                    let s = read.p.steps.iter().find(|s| s.step == step);
                    NodeStep {
                        step,
                        at: s.map(|s| s.at),
                        note: s.map(|s| s.note.clone()).unwrap_or_default(),
                        output: s.and_then(|s| s.output.clone()),
                        text: s.and_then(|s| s.text.clone()),
                        edited: s.and_then(|s| s.edited.as_ref()).map(|e| EditedOut {
                            by_name: read.names.person(e.by).name,
                            at: e.at,
                        }),
                        proposal: s.and_then(|s| s.proposal.as_ref()).map(|p| ProposalOut {
                            output: p.output.clone(),
                            text: p.text.clone(),
                            at: p.at,
                        }),
                    }
                })
                .collect();
            let edit = matches!(
                n.key,
                NodeKey::Edit
                    | NodeKey::Voice
                    | NodeKey::Cover
                    | NodeKey::Image
                    | NodeKey::Versions
            )
            .then(|| node_edit(&read, &run_models))
            .flatten();
            (steps, edit, files_of(&read, n), history(&read, n, &log))
        }
        _ => (Vec::new(), None, Vec::new(), Vec::new()),
    };
    // Every file the panel shows: the node's, the edit's (clips, candidates, renders, a still
    // cover) and the choices.
    let choices: Vec<MaterialId> = read
        .loaded
        .available
        .iter()
        .copied()
        .filter(|m| read.loaded.media.medium(*m) == Some(jt_studio::edit::Medium::Video))
        // A clip is a source: never a proxy, nor one of the studio's own renders.
        .filter(|m| {
            read.shared
                .listed
                .iter()
                .find(|x| x.id == *m)
                .is_some_and(|x| {
                    super::renders::render_of(x).is_none() && !super::renders::is_proxy(x)
                })
        })
        .collect();
    let mut shown: BTreeSet<MaterialId> = files.iter().copied().collect();
    if let Some(e) = &edit {
        shown.extend(e.items.iter().filter_map(|i| i.material_id));
        shown.extend(
            e.items
                .iter()
                .flat_map(|i| i.candidates.iter().map(|c| c.material_id)),
        );
        shown.extend(e.renders.values().map(|r| r.material_id));
        if let Some(CoverOut {
            cover: CoverRef::Still { material_id },
            ..
        }) = &e.cover
        {
            shown.insert(*material_id);
        }
        shown.extend(choices.iter().copied());
    }
    // A delivered version's own row (`publish:version:…`) is no stage of the pipeline.
    let last = stage_id.starts_with("publish:")
        || matches!(
            read.pipeline.node(stage_id).map(|n| n.key),
            Some(NodeKey::Versions | NodeKey::Publish)
        );
    let deliveries: Vec<DeliveryOut> = if last && read.p.packages.len() > 1 {
        read.p
            .packages
            .iter()
            .rev()
            .filter_map(|k| {
                let first = k.versions.first()?;
                Some(DeliveryOut {
                    revision: k.revision,
                    delivered_at: k.delivered_at,
                    text: first.text.clone(),
                    material_ids: first.material_ids.clone(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    shown.extend(
        deliveries
            .iter()
            .flat_map(|k| k.material_ids.iter().copied()),
    );
    let expires = read.now + PREVIEW_LIFE;
    let mut media = BTreeMap::new();
    for id in shown {
        let Some(m) = read
            .shared
            .listed
            .iter()
            .find(|m| m.id == id && m.erased_at.is_none())
        else {
            continue;
        };
        // A source previews through its proxy when it has a live one (§5.5); the type said is the
        // type the address serves.
        let shows = read
            .doc()
            .and_then(|d| d.proxies.get(&id))
            .and_then(|p| {
                read.shared
                    .listed
                    .iter()
                    .find(|x| x.id == *p && x.erased_at.is_none())
            })
            .unwrap_or(m);
        // A file that cannot be signed now (gone from the store) previews as none: the read stands.
        let url = if read.viewer.previews {
            d.files
                .preview_url(ctx.workspace_id, shows.file_id, expires)
                .await
                .ok()
                .map(|u| u.to_string())
        } else {
            None
        };
        let facts = read.doc().and_then(|d| d.sources.get(&id).copied());
        let mut seen = media_ref(m, url, facts);
        seen.mime = shows.mime.clone();
        media.insert(id, seen);
    }
    let requests = read
        .p
        .redo
        .iter()
        .flat_map(|r| &r.items)
        .filter(|q| q.node.as_deref().is_none_or(|x| x == stage_id))
        .map(|q| NodeRequest {
            id: q.id,
            kind: q.kind,
            note: q.note.clone(),
            by_name: read.names.person(q.by).name,
            at: q.at,
            answered_at: q.answered_at,
        })
        .collect();
    let model = model_of.map(|(stage, kind)| {
        let since = read.attempt();
        let used = stage_node_runs(&read, &stage)
            .into_iter()
            .find(|r| {
                r.job_kind == Some(kind)
                    && r.model_key.is_some()
                    && since.is_none_or(|s| r.started_at >= s)
            })
            .map(|r| {
                let m = r
                    .model_id
                    .and_then(|id| read.declared.iter().find(|m| m.id == id));
                ModelUsed {
                    key: r.model_key.clone().unwrap_or_default(),
                    label: m.map_or_else(
                        || r.model_key.clone().unwrap_or_default(),
                        |m| m.label.clone(),
                    ),
                    provider: m.map(|m| m.provider.clone()),
                    deviation: r.deviation,
                }
            });
        ModelNodeOut {
            job_kind: kind,
            stage,
            used,
            choice: read.effective.get(&kind).cloned(),
            production: read
                .p
                .studio
                .as_ref()
                .and_then(|s| s.models.get(&kind).copied()),
        }
    });
    let signed = media.values().any(|m: &MediaRef| m.url.is_some());
    Ok(StudioNodeOut {
        node,
        steps,
        edit,
        media,
        files,
        choices,
        history,
        deliveries,
        total: graph.total.clone(),
        requests,
        model,
        preview_expires_at: signed.then_some(expires),
    })
}

/// The runs at stage node `id`, newest first.
fn stage_node_runs<'a>(read: &'a Read, id: &str) -> Vec<&'a RunRow> {
    let Some(n) = read.pipeline.node(id) else {
        return Vec::new();
    };
    read.loaded
        .runs
        .iter()
        .filter(|r| r.node == n.key && (n.key != NodeKey::Versions || r.aspect == n.aspect))
        .collect()
}

fn media_ref(
    m: &Material,
    url: Option<String>,
    facts: Option<jt_studio::edit::SourceFacts>,
) -> MediaRef {
    MediaRef {
        material_id: m.id,
        mime: m.mime.clone(),
        title: (!m.title.is_empty()).then(|| m.title.clone()),
        url,
        width: facts.and_then(|f| f.width),
        height: facts.and_then(|f| f.height),
        duration_ms: facts.and_then(|f| f.duration_ms),
        ai_generated: matches!(m.origin, Origin::AiGenerated { .. }),
        by: match m.created_by {
            Actor::Human { .. } => WhoKind::Person,
            Actor::Agent { .. } => WhoKind::Agent,
            Actor::System { .. } => WhoKind::System,
        },
    }
}

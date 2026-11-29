//! The studio's node layer as the agent's surface needs it (design 2026-11-29 "İçerik üretim
//! stüdyosu" §2, §3.4, §10.5): a production's kind and formats, its pipeline of nodes over the
//! unchanged 14 steps, the edit document and the runs, each node's completion, fingerprint,
//! basis and staleness, and what the server expects next. Pure: every fact is read before.
//!
//! The person's surface (PR 4's graph) draws the same nodes with statuses and reasons; what is
//! here is what an agent needs to be told and refused by name (P10).
use std::collections::BTreeMap;

use jt_studio::PostFormat;
use jt_studio::edit::{
    AreaMaterials, Aspect, EditDocument, Maker, Medium, Merged, NodeKey, StudioKind, Target,
    fingerprint,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use crate::ports::production_projects::{ProductionProject, RequestStatus};
use crate::ports::studio_runs::{RunRow, RunStatus};

/// A running run younger than this reads as the agent at work on its node (§3.2 rule 4).
pub const RUN_FRESH: Duration = Duration::hours(2);

/// Where a production's kind comes from (§2.4, D45): the person's, the agent's at step 3, the
/// document's (the agent's first plan), inferred from the hints and sources, or none yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KindBy {
    Person,
    Agent,
    Document,
    Inferred,
    Undecided,
}

/// The kind as the answers say it: `undecided` before step 3 when nothing tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KindOut {
    Video,
    Photo,
    Undecided,
}

impl From<Option<StudioKind>> for KindOut {
    fn from(k: Option<StudioKind>) -> Self {
        match k {
            Some(StudioKind::Video) => KindOut::Video,
            Some(StudioKind::Photo) => KindOut::Photo,
            None => KindOut::Undecided,
        }
    }
}

/// The production's kind, first that holds (§2.4): the person's (`hints.kind`), the agent's
/// (`studio.kind`), the document's, inferred (a hint format `reel` or `tiktok_video`, or a video
/// source: video; every source an image, or a hint format `feed_post`, `carousel` or `story`
/// with no video source: photo), else undecided.
pub fn kind(
    p: &ProductionProject,
    doc: Option<&EditDocument>,
    media: &AreaMaterials,
) -> (Option<StudioKind>, KindBy) {
    if let Some(k) = p.hints.kind {
        return (Some(k), KindBy::Person);
    }
    if let Some(k) = p.studio.as_ref().and_then(|s| s.kind) {
        return (Some(k), KindBy::Agent);
    }
    if let Some(d) = doc {
        return (Some(d.kind), KindBy::Document);
    }
    let sources: Vec<Option<Medium>> = p
        .sources
        .iter()
        .map(|s| media.medium(s.material_id))
        .collect();
    let video_hint = p
        .hints
        .formats
        .iter()
        .any(|f| matches!(f, PostFormat::Reel | PostFormat::TiktokVideo));
    if video_hint || sources.contains(&Some(Medium::Video)) {
        return (Some(StudioKind::Video), KindBy::Inferred);
    }
    let images = !sources.is_empty() && sources.iter().all(|m| *m == Some(Medium::Image));
    let photo_hint = p.hints.formats.iter().any(|f| {
        matches!(
            f,
            PostFormat::FeedPost | PostFormat::Carousel | PostFormat::Story
        )
    });
    if images || (photo_hint && !sources.contains(&Some(Medium::Video))) {
        return (Some(StudioKind::Photo), KindBy::Inferred);
    }
    (None, KindBy::Undecided)
}

/// The production's formats (§2.4): the person's when set; else, once the agent wrote a plan, the
/// plan's (its renders are keyed by them: step 3 cannot name others after it); else the agent's
/// step 3.
pub fn aspects(p: &ProductionProject, doc: Option<&EditDocument>) -> Vec<Aspect> {
    if !p.hints.aspects.is_empty() {
        return p.hints.aspects.clone();
    }
    if let Some(b) = doc.and_then(|d| d.base.as_ref()) {
        return b.aspects.clone();
    }
    p.studio
        .as_ref()
        .map(|s| s.aspects.clone())
        .unwrap_or_default()
}

/// The formats a plan fixed (§2.4): a step-3 report naming others is kept aside.
pub fn aspects_by_plan(doc: Option<&EditDocument>) -> Option<&[Aspect]> {
    doc.and_then(|d| d.base.as_ref())
        .map(|b| b.aspects.as_slice())
}

/// Whether the person chose the formats (`hints.aspects`): the agent's are then kept aside.
pub fn aspects_by_person(p: &ProductionProject) -> bool {
    !p.hints.aspects.is_empty()
}

/// The aspects a post format takes (§2.4, D43).
pub fn aspect_fits(format: PostFormat, aspect: Aspect) -> bool {
    match format {
        PostFormat::Story | PostFormat::Reel | PostFormat::TiktokVideo => aspect == Aspect::Tall,
        PostFormat::FeedPost | PostFormat::Carousel => {
            matches!(aspect, Aspect::Square | Aspect::Portrait | Aspect::Wide)
        }
    }
}

/// The nodes a step of the workflow belongs to (§2.1, §2.2), each a node id of `pipeline`: steps
/// 1–6 `idea`; video 7–8 `script`, 9 `material`, 10 the first of `edit`, `voice`, `cover` not
/// complete (`edit` when all are), 11–14 every format's branch (`versions:{aspect}`); photo 7, 8
/// and 12 `text`, 9 `material`, 10–11 `image`, 13–14 every branch. Undecided: every step `idea`
/// (the graph has no node past it). A step past the pipeline's nodes (a legacy production has no
/// branch) is its last node's. The first is the node a gate judges the report by; a report
/// answers the requests at every one.
pub fn nodes_of_step(kind: Option<StudioKind>, step: u8, pipeline: &Pipeline) -> Vec<String> {
    let one = |id: &str| vec![id.to_owned()];
    let branches = || {
        let ids: Vec<String> = pipeline
            .nodes
            .iter()
            .filter(|n| n.key == NodeKey::Versions)
            .map(|n| n.id.clone())
            .collect();
        if ids.is_empty() {
            pipeline
                .nodes
                .last()
                .map_or_else(|| vec!["idea".to_owned()], |n| vec![n.id.clone()])
        } else {
            ids
        }
    };
    let ids = match (kind, step) {
        (_, 1..=6) | (None, _) => one("idea"),
        (Some(StudioKind::Video), 7 | 8) => one("script"),
        (Some(_), 9) => one("material"),
        (Some(StudioKind::Video), 10) => one(["edit", "voice", "cover"]
            .into_iter()
            .find(|id| pipeline.node(id).is_some_and(|n| !n.complete))
            .unwrap_or("edit")),
        (Some(StudioKind::Video), _) => branches(),
        (Some(StudioKind::Photo), 7 | 8 | 12) => one("text"),
        (Some(StudioKind::Photo), 10 | 11) => one("image"),
        (Some(StudioKind::Photo), _) => branches(),
    };
    // A node a legacy production does not draw (`voice`, `cover`) is its last one's.
    ids.into_iter()
        .map(|id| {
            if pipeline.node(&id).is_some() {
                id
            } else {
                pipeline.nodes.last().map_or(id, |n| n.id.clone())
            }
        })
        .collect()
}

/// The node a gate judges a report of `step` by: the first of [`nodes_of_step`].
pub fn node_of_step(kind: Option<StudioKind>, step: u8, pipeline: &Pipeline) -> String {
    nodes_of_step(kind, step, pipeline)
        .into_iter()
        .next()
        .unwrap_or_else(|| "idea".to_owned())
}

/// The steps a step node spans (§2.1, §2.2).
fn span(kind: Option<StudioKind>, key: NodeKey) -> &'static [u8] {
    match (kind, key) {
        (_, NodeKey::Idea) => &[1, 2, 3, 4, 5, 6],
        (Some(StudioKind::Video), NodeKey::Script) => &[7, 8],
        (_, NodeKey::Material) => &[9],
        (Some(StudioKind::Photo), NodeKey::Text) => &[7, 8, 12],
        (None, NodeKey::Edit) | (Some(StudioKind::Video), NodeKey::Edit) => &[10],
        (_, NodeKey::Image) => &[10, 11],
        _ => &[],
    }
}

/// The step whose report completes a step node (§7.5).
fn completing_step(kind: Option<StudioKind>, key: NodeKey) -> Option<u8> {
    match (kind, key) {
        (_, NodeKey::Idea) => Some(6),
        (Some(StudioKind::Video), NodeKey::Script) => Some(8),
        (_, NodeKey::Material) => Some(9),
        (Some(StudioKind::Photo), NodeKey::Text) => Some(12),
        _ => None,
    }
}

/// The document node a target's field belongs to (§3.4): a video's items `edit`, its captions,
/// overlays and narration `voice`, its cover `cover`; every target of a photo `image`.
pub fn node_of_target(kind: StudioKind, target: &Target) -> NodeKey {
    match (kind, target) {
        (StudioKind::Photo, _) => NodeKey::Image,
        (StudioKind::Video, Target::Item(_)) => NodeKey::Edit,
        (StudioKind::Video, Target::Cover) => NodeKey::Cover,
        (StudioKind::Video, Target::Cue(_) | Target::Overlay(_) | Target::Voice) => NodeKey::Voice,
    }
}

/// One node as the agent's surface judges it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// §2.5: `source`, `edit`, `versions:9x16`, …
    pub id: String,
    pub key: NodeKey,
    pub aspect: Option<Aspect>,
    /// Its output exists as the node needs it (§2.1, §2.2 "Complete when").
    pub complete: bool,
    /// The agent recorded that it needs nothing (`voice`, `cover`), or `source` has nothing.
    pub skipped: bool,
    /// A running run of it is under [`RUN_FRESH`] old.
    pub running: bool,
    /// Its current output holds the person's hand work (§3.2 rule 5).
    pub locked: bool,
    /// The canonical fingerprint of its current output (§3.4).
    pub fingerprint: String,
    /// The person's approval covers its fingerprint (§7.6).
    pub approved: bool,
    /// An upstream fingerprint differs from its basis, or (a format's branch) a render of it is
    /// not fresh (§3.4).
    pub stale: bool,
    /// Guided mode: the agent completed it and the person has not approved it (§7.5).
    pub awaits: bool,
    /// Its output is the person's own files only (§7.4: an own cover for every format, an own
    /// cut or every still of a branch): always fresh, so never stale and never the agent's to
    /// redo, whatever changed before it.
    pub own: bool,
}

impl Node {
    /// The agent-facing state word: `done`, `skipped`, `running` or `todo`.
    pub fn state(&self) -> &'static str {
        if self.skipped {
            "skipped"
        } else if self.complete {
            "done"
        } else if self.running {
            "running"
        } else {
            "todo"
        }
    }
}

/// A production's nodes in pipeline order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pipeline {
    pub kind: Option<StudioKind>,
    pub kind_by: KindBy,
    pub aspects: Vec<Aspect>,
    /// No studio record and no document (§2.3): the nodes its steps support only.
    pub legacy: bool,
    pub nodes: Vec<Node>,
}

impl Pipeline {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Its place in the pipeline; a node it does not hold (`publish`, an unknown id) comes after
    /// every one.
    pub fn index(&self, id: &str) -> usize {
        self.nodes
            .iter()
            .position(|n| n.id == id)
            .unwrap_or(self.nodes.len())
    }

    /// The node ids, by fingerprint, before `id` (its basis, §3.4).
    pub fn upstream(&self, id: &str) -> BTreeMap<String, String> {
        self.nodes[..self.index(id).min(self.nodes.len())]
            .iter()
            .map(|n| (n.id.clone(), n.fingerprint.clone()))
            .collect()
    }
}

/// What a production's judgement reads: its area, document, merged view and runs, and the
/// area's materials.
pub struct Facts<'a> {
    pub p: &'a ProductionProject,
    pub doc: Option<&'a EditDocument>,
    pub merged: Option<&'a Merged>,
    pub runs: &'a [RunRow],
    pub media: &'a AreaMaterials,
    pub now: OffsetDateTime,
}

fn hash(v: serde_json::Value) -> String {
    fingerprint(&v)
}

/// Whether a document node's runs complete it (§2.1, D1): the latest run of the node (and
/// aspect) at or after the agent's last change of its fields (`changed`), naming the revision it
/// worked from (`outputs.edit_revision`, else `inputs.edit_revision`), is done, or skipped where
/// the node may be skipped. Answers `(complete, skipped)`.
fn by_runs(f: &Facts, key: NodeKey, skippable: bool) -> (bool, bool) {
    let since = f
        .doc
        .and_then(|d| d.changed.get(key.key()).copied())
        .unwrap_or(0);
    // The runs are newest first: walked oldest first, the last of equal times is the newest.
    let last = f
        .runs
        .iter()
        .rev()
        .filter(|r| r.node == key && r.status.finished())
        // Without a document there is no change of its fields to be older than (§2.3).
        .filter(|r| {
            f.doc.is_none()
                || r.outputs
                    .edit_revision
                    .or(r.inputs.edit_revision)
                    .is_some_and(|rev| rev >= since)
        })
        .max_by_key(|r| (r.finished_at, r.started_at));
    match last.map(|r| r.status) {
        Some(RunStatus::Done) => (true, false),
        Some(RunStatus::Skipped) if skippable => (true, true),
        _ => (false, false),
    }
}

/// The first workflow step of node `node` (§2.1, §2.2): where a request at it, or a hand change
/// of it, starts the work again (§7.2). `source` and `idea` start at step 1, the document nodes at
/// step 10, a format's branch at step 11 (video) or 13 (photo).
pub(crate) fn first_step(kind: Option<StudioKind>, node: &str) -> u8 {
    let key = node.split(':').next().and_then(NodeKey::parse);
    match key {
        Some(k @ (NodeKey::Script | NodeKey::Material | NodeKey::Text | NodeKey::Image)) => {
            span(kind, k).iter().min().copied().unwrap_or(1)
        }
        Some(NodeKey::Edit | NodeKey::Voice | NodeKey::Cover) => 10,
        Some(NodeKey::Versions) if kind == Some(StudioKind::Photo) => 13,
        Some(NodeKey::Versions) => 11,
        _ => 1,
    }
}

/// Whether the report of `step` completes node `node` (§7.5: steps 6, 8, 9 and 12).
pub(crate) fn completes(kind: Option<StudioKind>, step: u8, node: &str) -> bool {
    NodeKey::parse(node).is_some_and(|k| completing_step(kind, k) == Some(step))
}

/// The node ids of a document node's fields' overrides: whether the person holds any.
fn doc_locked(doc: Option<&EditDocument>, key: NodeKey) -> bool {
    doc.is_some_and(|d| {
        d.overrides
            .iter()
            .any(|o| node_of_target(d.kind, &o.target) == key)
    })
}

/// Whether every cover image the document holds is the person's own file (§7.4).
fn own_cover(doc: Option<&EditDocument>) -> bool {
    doc.is_some_and(|d| {
        let mut covers = d
            .renders
            .iter()
            .filter(|(k, _)| k.starts_with("cover:"))
            .peekable();
        covers.peek().is_some() && covers.all(|(_, r)| r.by == Maker::Person)
    })
}

fn doc_conflicted(doc: Option<&EditDocument>, key: NodeKey) -> bool {
    doc.is_some_and(|d| {
        d.conflicts()
            .iter()
            .any(|(o, _)| node_of_target(d.kind, &o.target) == key)
    })
}

/// Whether a production is legacy (§2.3): no edit document, no run, and no studio fact of the
/// agent's (a kind or formats given with step 3). The person's own settings (mode, models,
/// approvals, requests) keep it legacy: only the agent's first studio write makes it a studio
/// production.
pub fn legacy(p: &ProductionProject, doc: Option<&EditDocument>, runs: &[RunRow]) -> bool {
    // The agent's runs only: a person's own file (an `upload` run) leaves a production legacy, as
    // the person's other settings do (§10.7).
    doc.is_none()
        && !runs
            .iter()
            .any(|r| r.actor == crate::ports::studio_runs::RunActor::Agent)
        && p.studio
            .as_ref()
            .is_none_or(|s| s.kind.is_none() && s.aspects.is_empty())
}

/// The steps a node spans (§2.1, §2.2): a step node's reports, step 10 for a document node of a
/// video (and 10–11 for a photo's `image`), steps 11–14 (video) or 13–14 (photo) for a format's
/// branch; none for `source`.
pub(crate) fn steps_of(kind: Option<StudioKind>, node: &str) -> Vec<u8> {
    let Some(key) = node.split(':').next().and_then(NodeKey::parse) else {
        return Vec::new();
    };
    match (kind, key) {
        (_, NodeKey::Voice | NodeKey::Cover) => vec![10],
        (Some(StudioKind::Photo), NodeKey::Versions) => vec![13, 14],
        (_, NodeKey::Versions) => vec![11, 12, 13, 14],
        (k, key) => span(k, key).to_vec(),
    }
}

/// The production's pipeline (§2): `source`, the step nodes, the document nodes of its kind and
/// one `versions:{aspect}` branch per format; an undecided production stops at `idea`; a legacy
/// one has no `voice`, `cover` or branches.
pub fn pipeline(f: &Facts) -> Pipeline {
    let (kind, kind_by) = kind(f.p, f.doc, f.media);
    let aspects = aspects(f.p, f.doc);
    let legacy = legacy(f.p, f.doc, f.runs);
    let keys: Vec<NodeKey> = match (kind, legacy) {
        (None, _) => vec![NodeKey::Source, NodeKey::Idea],
        (Some(StudioKind::Video), true) => vec![
            NodeKey::Source,
            NodeKey::Idea,
            NodeKey::Script,
            NodeKey::Material,
            NodeKey::Edit,
        ],
        (Some(StudioKind::Video), false) => vec![
            NodeKey::Source,
            NodeKey::Idea,
            NodeKey::Script,
            NodeKey::Material,
            NodeKey::Edit,
            NodeKey::Voice,
            NodeKey::Cover,
        ],
        (Some(StudioKind::Photo), _) => vec![
            NodeKey::Source,
            NodeKey::Idea,
            NodeKey::Material,
            NodeKey::Image,
            NodeKey::Text,
        ],
    };
    let studio = f.p.studio.as_ref();
    let fingerprints = f.merged.map(|m| m.node_fingerprints()).unwrap_or_default();
    let render_fps = f.merged.map(|m| m.fingerprints()).unwrap_or_default();
    let mut nodes: Vec<Node> = Vec::new();
    for key in keys {
        let id = key.key().to_owned();
        let steps: Vec<_> =
            f.p.steps
                .iter()
                .filter(|s| span(kind, key).contains(&s.step))
                .collect();
        // A production with no edit document whose package stands (delivered, no redo since):
        // what the delivery shows was done, step reports or not (an area delivered before steps
        // were reported, a composed one, §2.3).
        let delivered_as_is = f.doc.is_none() && !f.p.packages.is_empty() && f.p.redo.is_none();
        let (complete, skipped, locked, fp) = match key {
            NodeKey::Source => {
                let captures = !f.p.requests.is_empty();
                let open = f.p.requests.iter().any(|q| q.status == RequestStatus::Open);
                let mut ids: Vec<_> = f.p.sources.iter().map(|s| s.material_id).collect();
                ids.sort();
                let none = f.p.sources.is_empty() && !captures;
                // A source waiting for its share holds it; the person's own file for another
                // node waits at that node (§7.4).
                let waiting =
                    f.p.pending_files
                        .iter()
                        .any(|id| f.p.sources.iter().any(|s| s.material_id == *id));
                (
                    none || (!f.p.sources.is_empty() && !open && !waiting),
                    none,
                    false,
                    hash(json!(ids)),
                )
            }
            NodeKey::Idea | NodeKey::Script | NodeKey::Material | NodeKey::Text => {
                let done = delivered_as_is
                    || completing_step(kind, key)
                        .is_some_and(|c| f.p.steps.iter().any(|s| s.step == c));
                let locked = steps.iter().any(|s| s.edited.is_some());
                let fp = hash(json!(
                    steps
                        .iter()
                        .map(|s| json!([s.step, s.at, s.output, s.text, s.material_ids, s.edited]))
                        .collect::<Vec<_>>()
                ));
                (done, false, locked, fp)
            }
            NodeKey::Edit | NodeKey::Image | NodeKey::Voice | NodeKey::Cover
                if legacy || f.doc.is_none() =>
            {
                // A production with no edit document (legacy, or one the agent composes without a
                // plan, §2.3): its document nodes stand for the steps they share (step 10 for each
                // of a video's, 10 and 11 for a photo's image; a legacy production, which draws no
                // branch, gives its one document node every step from 10 on) and complete by the
                // last of them, by a done run of the node (a skipped one for voice and cover), or
                // by the delivery while it stands. A guided completion so never stops the agent
                // inside a node it still reports.
                let (ran, skipped) =
                    by_runs(f, key, matches!(key, NodeKey::Voice | NodeKey::Cover));
                let span: Vec<u8> = if legacy {
                    (10..=crate::ports::production_projects::AREA_STEPS).collect()
                } else {
                    steps_of(kind, &id)
                };
                let last = span.iter().max().copied();
                let reported = last.is_some_and(|l| f.p.steps.iter().any(|s| s.step == l));
                let done = delivered_as_is || ran || reported;
                let fp = hash(json!(
                    f.p.steps
                        .iter()
                        .filter(|s| span.contains(&s.step))
                        .map(|s| json!([s.step, s.at, s.output, s.material_ids]))
                        .collect::<Vec<_>>()
                ));
                (done, skipped && ran, false, fp)
            }
            NodeKey::Edit => {
                let (ran, _) = by_runs(f, key, false);
                let items = f.merged.is_some_and(|m| !m.items.is_empty());
                let done = ran && items && !doc_conflicted(f.doc, key);
                (
                    done,
                    false,
                    doc_locked(f.doc, key),
                    fingerprints.get(&key).cloned().unwrap_or_default(),
                )
            }
            NodeKey::Image => {
                let (ran, _) = by_runs(f, key, false);
                let picked = f.merged.is_some_and(|m| {
                    !m.items.is_empty() && m.items.iter().all(|i| i.pick.is_some())
                });
                let done = ran && picked && !doc_conflicted(f.doc, key);
                (
                    done,
                    false,
                    doc_locked(f.doc, key),
                    fingerprints.get(&key).cloned().unwrap_or_default(),
                )
            }
            NodeKey::Voice | NodeKey::Cover => {
                let (ran, skipped) = by_runs(f, key, true);
                // A cover the person gave as their own file holds it as theirs (§7.4); a cover
                // that is only the person's files is done whatever the document did since.
                let own = key == NodeKey::Cover
                    && f.doc.is_some_and(|d| {
                        d.renders
                            .iter()
                            .any(|(k, r)| k.starts_with("cover:") && r.by == Maker::Person)
                    });
                let done = (ran || (key == NodeKey::Cover && own_cover(f.doc)))
                    && !doc_conflicted(f.doc, key);
                (
                    done,
                    skipped && done,
                    doc_locked(f.doc, key) || own,
                    fingerprints.get(&key).cloned().unwrap_or_default(),
                )
            }
            NodeKey::Versions | NodeKey::Publish | NodeKey::Model => continue,
        };
        let mut n = node(f, &id, key, None, complete, skipped, locked, fp);
        n.own = key == NodeKey::Cover && own_cover(f.doc);
        nodes.push(n);
    }
    // One branch per format once the production is a studio one.
    if kind.is_some() && !legacy {
        for &a in &aspects {
            let id = format!("versions:{}", a.key());
            // Composed without a document (§2.3): the branch is done by its step reports (its
            // last step, 14) or by the delivery while its package stands (no redo since); what
            // it shows is the package's versions of a format the aspect fits.
            if f.doc.is_none() {
                let reported = f.p.steps.iter().any(|s| s.step == 14);
                let mut ids: Vec<_> =
                    f.p.packages
                        .last()
                        .map(|k| {
                            k.versions
                                .iter()
                                .filter(|v| aspect_fits(v.format, a))
                                .flat_map(|v| v.material_ids.iter().copied())
                                .collect()
                        })
                        .unwrap_or_default();
                ids.sort();
                let steps: Vec<_> =
                    f.p.steps
                        .iter()
                        .filter(|s| steps_of(kind, &id).contains(&s.step))
                        .map(|s| json!([s.step, s.at, s.output, s.material_ids]))
                        .collect();
                nodes.push(node(
                    f,
                    &id,
                    NodeKey::Versions,
                    Some(a),
                    reported || (!f.p.packages.is_empty() && f.p.redo.is_none()),
                    false,
                    false,
                    hash(json!({"steps": steps, "materials": ids})),
                ));
                continue;
            }
            let keys: Vec<String> = match kind {
                Some(StudioKind::Photo) => f
                    .merged
                    .map(|m| {
                        m.items
                            .iter()
                            .map(|i| format!("{}:{}", a.key(), i.id))
                            .collect()
                    })
                    .unwrap_or_default(),
                _ => vec![a.key().to_owned()],
            };
            let renders: Vec<_> = keys
                .iter()
                .map(|k| (k, f.doc.and_then(|d| d.renders.get(k))))
                .collect();
            let fresh = |k: &String, r: &jt_studio::edit::RenderRef| {
                r.by == Maker::Person || render_fps.get(k) == Some(&r.fingerprint)
            };
            let all = !renders.is_empty() && renders.iter().all(|(_, r)| r.is_some());
            let complete = all && renders.iter().all(|(k, r)| r.is_some_and(|r| fresh(k, r)));
            let stale_render = renders.iter().any(|(k, r)| r.is_some_and(|r| !fresh(k, r)));
            let locked = renders
                .iter()
                .any(|(_, r)| r.is_some_and(|r| r.by == Maker::Person));
            let mut ids: Vec<_> = renders
                .iter()
                .filter_map(|(_, r)| r.map(|r| r.material_id))
                .collect();
            ids.sort();
            let mut n = node(
                f,
                &id,
                NodeKey::Versions,
                Some(a),
                complete,
                false,
                locked,
                hash(json!(ids)),
            );
            n.stale |= stale_render;
            n.own = all
                && renders
                    .iter()
                    .all(|(_, r)| r.is_some_and(|r| r.by == Maker::Person));
            nodes.push(n);
        }
    }
    let mut pipeline = Pipeline {
        kind,
        kind_by,
        aspects,
        legacy,
        nodes,
    };
    // Staleness and gates need every node's fingerprint (§3.4, §7.5).
    let fps: BTreeMap<String, String> = pipeline
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.fingerprint.clone()))
        .collect();
    let guided = studio.is_some_and(|s| s.mode == jt_studio::edit::StudioMode::Guided);
    for n in pipeline.nodes.iter_mut() {
        let record = studio.and_then(|s| s.nodes.get(&n.id));
        if let Some(r) = record {
            // The person's own files are fresh whatever changed upstream (§7.4).
            n.stale |= !n.own
                && !r.basis.is_empty()
                && r.basis
                    .iter()
                    .any(|(up, fp)| fps.get(up).is_some_and(|now| now != fp));
            n.approved = r
                .approved
                .as_ref()
                .is_some_and(|a| a.fingerprint == n.fingerprint);
            n.awaits = guided && n.complete && !n.skipped && r.awaits_person();
        }
    }
    pipeline
}

#[allow(clippy::too_many_arguments)]
fn node(
    f: &Facts,
    id: &str,
    key: NodeKey,
    aspect: Option<Aspect>,
    complete: bool,
    skipped: bool,
    locked: bool,
    fingerprint: String,
) -> Node {
    let running = f.runs.iter().any(|r| {
        r.node == key
            && r.aspect == aspect
            && r.status == RunStatus::Running
            && f.now - r.started_at < RUN_FRESH
    });
    Node {
        id: id.to_owned(),
        key,
        aspect,
        complete,
        skipped,
        running,
        locked,
        fingerprint,
        approved: false,
        stale: false,
        awaits: false,
        own: false,
    }
}

/// Why a node is next (§10.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Because {
    /// The earliest unanswered request's node.
    Request,
    /// The first incomplete node the person did not do.
    FirstIncomplete,
    /// The kind is not known yet: the production stops at `idea` until step 3 or a plan names it.
    KindUndecided,
    /// The first stale node.
    Stale,
    /// A format whose render is missing or stale.
    RenderDue,
    /// Everything holds: deliver.
    Deliver,
}

/// What the server expects next (§10.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Next {
    /// A node id (§2.5); `publish` to deliver.
    pub node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<Aspect>,
    pub because: Because,
}

/// The first that holds (§10.5): the earliest unanswered request's node (`requests`: the nodes
/// of the standing requests); the first incomplete node the person did not do (a format's branch
/// is the render's turn); the first stale node; a format whose render is missing or stale; deliver.
pub fn next(pipeline: &Pipeline, requests: &[Option<String>]) -> Next {
    let earliest = requests.iter().flatten().min_by_key(|n| pipeline.index(n));
    if let Some(node) = earliest {
        return Next {
            node: node.clone(),
            aspect: None,
            because: Because::Request,
        };
    }
    let plain = |n: &&Node| n.key != NodeKey::Versions;
    if let Some(n) = pipeline
        .nodes
        .iter()
        .filter(plain)
        .find(|n| !n.complete && !n.locked)
    {
        return Next {
            node: n.id.clone(),
            aspect: n.aspect,
            because: Because::FirstIncomplete,
        };
    }
    // An undecided production's graph stops at `idea`: what follows starts once step 3 or a plan
    // names the kind, so nothing is to deliver yet.
    if pipeline.kind.is_none() {
        return Next {
            node: NodeKey::Idea.key().to_owned(),
            aspect: None,
            because: Because::KindUndecided,
        };
    }
    if let Some(n) = pipeline.nodes.iter().filter(plain).find(|n| n.stale) {
        return Next {
            node: n.id.clone(),
            aspect: n.aspect,
            because: Because::Stale,
        };
    }
    if let Some(n) = pipeline
        .nodes
        .iter()
        .find(|n| n.key == NodeKey::Versions && (!n.complete || n.stale))
    {
        return Next {
            node: n.id.clone(),
            aspect: n.aspect,
            because: Because::RenderDue,
        };
    }
    Next {
        node: NodeKey::Publish.key().to_owned(),
        aspect: None,
        because: Because::Deliver,
    }
}

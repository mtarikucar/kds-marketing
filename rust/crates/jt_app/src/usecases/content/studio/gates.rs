//! What the person's state does to an agent's write (design 2026-11-29 §7.2, §7.5, §7.6, §10.3):
//! a standing request holds the nodes after its own, a guided gate holds the nodes after the one
//! waiting for the person, an approval pins its node. The write that answers a request stamps
//! it; the write that completes a node records its basis and, in guided mode, ends the claim.
//!
//! Every rule reads state only a person sets (requests, approvals, the mode: PR 4's writes), so
//! for a production no person touched they never refuse.
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use jt_studio::edit::{Maker, NodeKey, StudioMode};
use jt_tenancy::UserId;

use crate::{
    error::AppError,
    ports::production_projects::{
        AreaStudio, NodeApproval, NodeDone, ProductionProject, RedoItem, RedoRequest,
    },
};

use super::{nodes::Pipeline, refused};

/// The claim the write ended, and why (§7.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Released {
    /// The node that now waits for the person's approval.
    pub awaits_person: String,
}

/// The standing requests at a node the production's graph has (a request at a node the graph no
/// longer draws holds nothing: `prune` drops it at the write that removed the node).
fn standing<'a>(
    p: &'a ProductionProject,
    pipeline: &'a Pipeline,
) -> impl Iterator<Item = (Uuid, &'a str)> + 'a {
    p.redo
        .iter()
        .flat_map(|r| &r.items)
        .filter(|i| i.answered_at.is_none())
        .filter_map(|i| i.node.as_deref().map(|n| (i.id, n)))
        .filter(|(_, n)| pipeline.node(n).is_some())
}

/// What a write that changed the production's graph dropped (§7.2, §10.7): the standing requests
/// at a node it no longer has, and the records of those nodes (approvals, guided completions).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    pub requests: Vec<DroppedRequest>,
    pub nodes: Vec<String>,
}

/// A standing request whose node is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroppedRequest {
    pub id: Uuid,
    pub node: String,
    pub note: Option<String>,
}

/// Drops what refers to a node `after` lacks: standing requests at it (the redo's `node`
/// follows) and its record. Answers what it dropped.
pub(crate) fn prune(p: &mut ProductionProject, after: &Pipeline) -> Dropped {
    let mut dropped = Dropped::default();
    if let Some(redo) = p.redo.as_mut() {
        redo.items.retain(|i| match &i.node {
            Some(n) if i.answered_at.is_none() && after.node(n).is_none() => {
                dropped.requests.push(DroppedRequest {
                    id: i.id,
                    node: n.clone(),
                    note: i.note.clone(),
                });
                false
            }
            _ => true,
        });
        if !dropped.requests.is_empty() {
            redo.node = earliest(after, &redo.items);
        }
    }
    // A redo left with no request that took no post back asks for nothing any more.
    if !dropped.requests.is_empty()
        && p.redo
            .as_ref()
            .is_some_and(|r| r.items.is_empty() && r.withdrawn.is_empty())
    {
        p.redo = None;
    }
    dropped.nodes = settle(p, after);
    dropped
}

/// Drops the records (approvals, guided completions) of the nodes `after` lacks, and nothing
/// else; answers their ids. A standing request at such a node holds nothing ([`standing`]) and
/// holds again if the node comes back, so only the person's own `studio_set` drops requests
/// ([`prune`]). Every write that may change the production's shape calls it (the agent's kind
/// and formats at step 3 and its plan, a source added or taken away, the person's choices), so
/// the readers that judge the stored records without a pipeline (`AreaStudio::gate`, and with it
/// `needs_agent`, the person's work items and the rows' waits) never see a node the production
/// does not draw.
pub(crate) fn settle(p: &mut ProductionProject, after: &Pipeline) -> Vec<String> {
    let mut gone = Vec::new();
    if let Some(studio) = p.studio.as_mut() {
        studio.nodes.retain(|id, _| {
            let keep = after.node(id).is_some();
            if !keep {
                gone.push(id.clone());
            }
            keep
        });
    }
    gone
}

/// Refuses an agent's write of node `node` (§10.3): `request_unanswered` when a standing request
/// names a node before it, `node_awaits_person` when a node before it waits for the person's
/// approval (guided mode), `node_approved` when it is approved at its current output, no standing
/// request reaches it and it is not stale. A request without a node (the whole content) holds
/// nothing: a delivery answers it, as before.
pub(crate) fn check(
    p: &ProductionProject,
    pipeline: &Pipeline,
    node: &str,
) -> Result<(), AppError> {
    let at = pipeline.index(node);
    if let Some((request_id, n)) = standing(p, pipeline)
        .filter(|(_, n)| pipeline.index(n) < at)
        .min_by_key(|(_, n)| pipeline.index(n))
    {
        return Err(refused(
            "request_unanswered",
            json!({"request_id": request_id, "node": n}),
        ));
    }
    if let Some(waiting) = pipeline.nodes[..at.min(pipeline.nodes.len())]
        .iter()
        .find(|n| n.awaits)
    {
        return Err(refused("node_awaits_person", json!({"node": waiting.id})));
    }
    if let Some(n) = pipeline.node(node)
        && n.approved
        && !n.stale
        && !standing(p, pipeline).any(|(_, r)| pipeline.index(r) <= at)
    {
        return Err(refused("node_approved", json!({"node": node})));
    }
    Ok(())
}

/// [`check`] for each of `nodes`.
pub(crate) fn check_all<'a>(
    p: &ProductionProject,
    pipeline: &Pipeline,
    nodes: impl IntoIterator<Item = &'a str>,
) -> Result<(), AppError> {
    for n in nodes {
        check(p, pipeline, n)?;
    }
    Ok(())
}

/// The delivery's refusals of the person's state (§10.3): a standing request at a node, a node
/// waiting for the person.
pub(crate) fn check_delivery(p: &ProductionProject, pipeline: &Pipeline) -> Result<(), AppError> {
    if let Some((request_id, n)) = standing(p, pipeline).min_by_key(|(_, n)| pipeline.index(n)) {
        return Err(refused(
            "request_unanswered",
            json!({"request_id": request_id, "node": n}),
        ));
    }
    if let Some(waiting) = pipeline.nodes.iter().find(|n| n.awaits) {
        return Err(refused("node_awaits_person", json!({"node": waiting.id})));
    }
    Ok(())
}

/// Answers the standing requests at `nodes` (§7.2): work at a request's node after it was made.
/// The redo's `node` follows: the earliest node a request still standing reaches. Answers the ids
/// answered.
pub(crate) fn answer(
    p: &mut ProductionProject,
    pipeline: &Pipeline,
    nodes: &[String],
    now: OffsetDateTime,
) -> Vec<Uuid> {
    answer_since(p, pipeline, nodes, now, now)
}

/// [`answer`] by work begun at `since` (a finished run's start): only a request made before the
/// work began is answered by it.
pub(crate) fn answer_since(
    p: &mut ProductionProject,
    pipeline: &Pipeline,
    nodes: &[String],
    since: OffsetDateTime,
    now: OffsetDateTime,
) -> Vec<Uuid> {
    let mut answered = Vec::new();
    if let Some(redo) = p.redo.as_mut() {
        for item in redo.items.iter_mut().filter(|i| {
            i.answered_at.is_none()
                && i.at <= since
                && i.node.as_ref().is_some_and(|n| nodes.contains(n))
        }) {
            item.answered_at = Some(now);
            answered.push(item.id);
        }
        if !answered.is_empty() && !redo.items.is_empty() {
            redo.node = earliest(pipeline, &redo.items);
        }
    }
    answered
}

/// The earliest node a redo's standing requests reach (§7.2): none when one is for the whole
/// content, or when none stands.
pub(crate) fn earliest(pipeline: &Pipeline, items: &[RedoItem]) -> Option<String> {
    let standing: Vec<&RedoItem> = items.iter().filter(|i| i.answered_at.is_none()).collect();
    if standing.iter().any(|i| i.node.is_none()) {
        return None;
    }
    standing
        .iter()
        .filter_map(|i| i.node.as_deref())
        .min_by_key(|n| pipeline.index(n))
        .map(str::to_owned)
}

/// What a person's hand change of node `id` records (§3.4, §7.6): its approval at its new
/// fingerprint (what the person did needs no approval of theirs) and, on a studio production, its
/// basis; a guided completion waiting there is the person's now, so it holds nothing. `after` is
/// the pipeline with the change.
pub(crate) fn person_changed(
    p: &mut ProductionProject,
    after: &Pipeline,
    id: &str,
    by: UserId,
    now: OffsetDateTime,
) {
    // A node the person changed before it is complete is not approved: their step or field is
    // locked already, and the agent still finishes the node's other steps and records its runs.
    // A step node is complete for this only once every step of its span is reported: the person
    // may write the completing step first (a photo's caption before steps 7 and 8).
    let Some(n) = after.node(id).filter(|n| n.complete) else {
        return;
    };
    if matches!(
        n.key,
        NodeKey::Idea | NodeKey::Script | NodeKey::Material | NodeKey::Text
    ) && !super::nodes::steps_of(after.kind, id)
        .iter()
        .all(|s| p.steps.iter().any(|x| x.step == *s))
    {
        return;
    }
    let record = p
        .studio
        .get_or_insert_with(AreaStudio::default)
        .nodes
        .entry(id.to_owned())
        .or_default();
    if !after.legacy {
        record.basis = after.upstream(id);
    }
    record.approved = Some(NodeApproval {
        by,
        at: now,
        fingerprint: n.fingerprint.clone(),
    });
    if record.done.is_some() {
        record.done = Some(NodeDone {
            by: Maker::Person,
            at: now,
            fingerprint: n.fingerprint.clone(),
        });
    }
}

/// Clears the guided completion and the approval of every node that is no longer complete in
/// `after` (§7.5, PR 4): a node that is to be done again never holds the area.
pub(crate) fn clear_incomplete(p: &mut ProductionProject, after: &Pipeline) {
    let Some(studio) = p.studio.as_mut() else {
        return;
    };
    for (id, record) in studio.nodes.iter_mut() {
        if after.node(id).is_some_and(|n| !n.complete) && record.done.is_some() {
            record.done = None;
            record.approved = None;
        }
    }
}

/// Records that the agent completed `completed` with this write (§3.4, §7.5): each node's basis
/// (the fingerprints of the nodes before it, from `after`) and who completed it at which
/// fingerprint; a legacy production records no basis (its nodes have none) and, in auto mode,
/// nothing. In guided mode the first completed node that is neither `source` nor skipped ends the
/// claim: the answer's `released`.
pub(crate) fn completed(
    p: &mut ProductionProject,
    after: &Pipeline,
    completed: &[String],
    now: OffsetDateTime,
) -> Option<Released> {
    // A legacy production is held in guided mode as any is (§7.5); its nodes have no basis.
    let guided = p
        .studio
        .as_ref()
        .is_some_and(|s| s.mode == StudioMode::Guided);
    if after.legacy && !guided {
        return None;
    }
    let studio = p.studio.get_or_insert_with(AreaStudio::default);
    let mut released = None;
    for id in completed {
        let Some(n) = after.node(id).filter(|n| n.complete) else {
            continue;
        };
        let record = studio.nodes.entry(id.clone()).or_default();
        if !after.legacy {
            record.basis = after.upstream(id);
        }
        // Only a completion in guided mode waits for the person: switching to guided later
        // holds what comes next, not what was done before.
        if guided && n.key != NodeKey::Source && !n.skipped {
            record.done = Some(NodeDone {
                by: Maker::Agent,
                at: now,
                fingerprint: n.fingerprint.clone(),
            });
            released.get_or_insert_with(|| Released {
                awaits_person: id.clone(),
            });
        }
    }
    if released.is_some() {
        p.claim = None;
    }
    released
}

/// Records node `id`'s basis anew (§3.4): the agent confirmed that it still fits (a `done` run
/// of a stale node). Nothing on a legacy production.
pub(crate) fn rebase(p: &mut ProductionProject, after: &Pipeline, id: &str) {
    if after.legacy || after.node(id).is_none() {
        return;
    }
    let studio = p.studio.get_or_insert_with(AreaStudio::default);
    studio.nodes.entry(id.to_owned()).or_default().basis = after.upstream(id);
}

/// Whether two redo records are the same request but for the answers stamped on its items since:
/// a delivery answers the redo its agent saw when it took the area (§7.2), whatever the agent
/// answered on the way.
pub(crate) fn same_redo(a: &Option<RedoRequest>, b: &Option<RedoRequest>) -> bool {
    let plain = |r: &Option<RedoRequest>| {
        r.clone().map(|mut r| {
            for i in &mut r.items {
                i.answered_at = None;
            }
            r
        })
    };
    plain(a) == plain(b)
}

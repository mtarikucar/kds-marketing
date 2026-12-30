//! The pieces passing through the flow (spec #698): one idea, lead, order or the like followed through the
//! modules. Nothing is kept for it: a piece is the last record of a chain, and its way is read
//! back from what each record was made from (`inputs`).
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::flow::{self, MOVED_DAYS};
use super::modules::{self, Registry, WorkspaceModule};
use super::{Deps, invalid};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::flow::{FlowReceiptRow, FlowRecordRow, MAX_FLOW_PAGE, ReceiptOutcome};
use jt_tenancy::Permission;

/// The most pieces one call lists.
pub const MAX_PIECES: u32 = 50;
/// The most records a way is followed over, back or forth: past them it is shown from there on.
const MAX_STEPS: usize = 100;
/// The most records looked through for the last one made from a record.
const MADE_SINCE: u32 = 20_000;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PiecesInput {
    /// Only what is in these modules now; everywhere when empty.
    #[serde(default)]
    pub module_ids: Vec<String>,
    /// The one piece this record belongs to, wherever it has come and however old it is.
    #[serde(default)]
    pub record_id: Option<Uuid>,
    /// 1 to [`MAX_PIECES`]; 12 when absent.
    #[serde(default)]
    pub limit: Option<u32>,
}

/// One record on a piece's way.
#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub record_id: Uuid,
    /// The module it came out of, or was given straight to.
    pub module_id: String,
    pub kind: String,
    pub title: String,
    pub link: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// Where a piece goes from here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Next {
    pub module_id: String,
    /// It waits in that module's inbox (`flow.records`), for whoever works there; otherwise the
    /// module reads it by itself when its own work calls for it.
    pub waits: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Piece {
    /// The last record on its way.
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub link: Option<String>,
    /// The module it is in now: the last to use it, or the one it came out of.
    pub module_id: String,
    /// Since when it is there.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// Its way until now, the oldest first; the last one is the piece itself.
    pub steps: Vec<Step>,
    /// The modules that used it, the first one first: it passed them, whatever they made of it.
    pub used_by: Vec<String>,
    /// Who has not taken it yet; none: this is where its way ends.
    pub next: Vec<Next>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PiecesOut {
    pub pieces: Vec<Piece>,
}

/// The modules and outside nodes a piece may be in, by the producer their records carry.
struct Places {
    ends: Vec<WorkspaceModule>,
    given: BTreeMap<String, String>,
}

impl Places {
    fn of(r: &Registry) -> Self {
        let ends = flow::ends(r);
        let given = ends
            .iter()
            .map(|m| (flow::given_to(&m.blueprint.id), m.blueprint.id.clone()))
            .collect();
        Self { ends, given }
    }

    /// The module `producer` stands for: itself, or the one the record was given to.
    fn module(&self, producer: &str) -> String {
        self.given
            .get(producer)
            .map_or(producer, String::as_str)
            .to_owned()
    }

    fn step(&self, r: &FlowRecordRow) -> Step {
        Step {
            record_id: r.id,
            module_id: self.module(&r.producer),
            kind: r.kind.clone(),
            title: r.title.clone(),
            link: r.link.clone(),
            at: r.created_at,
        }
    }

    /// Who `row` goes to next, given the marks on it.
    fn next(&self, r: &Registry, row: &FlowRecordRow, marks: &[FlowReceiptRow]) -> Vec<Next> {
        let used = marks.iter().any(|c| c.outcome == ReceiptOutcome::Used);
        let from = self.ends.iter().find(|m| m.blueprint.id == row.producer);
        let given = self.given.get(&row.producer);
        let mut out = Vec::new();
        for m in &self.ends {
            let id = &m.blueprint.id;
            if *id == row.producer || marks.iter().any(|c| c.consumer == *id) {
                continue;
            }
            let waits = match given {
                Some(to) => to == id,
                None => flow::feeds(r, m).iter().any(|f| {
                    f.kind == row.kind
                        && !f.not_from.contains(&row.producer)
                        && f.since.is_none_or(|s| row.created_at >= s)
                }),
            };
            // Once somebody took it, only who it still waits for is worth naming.
            let read = !used && from.is_some_and(|a| flow::connects(r, a, m, &row.kind));
            if waits || read {
                out.push(Next {
                    module_id: id.clone(),
                    waits,
                });
            }
        }
        // Who it waits for comes first.
        out.sort_by_key(|n| !n.waits);
        out
    }
}

/// The last record made, over any number of records, from `id`.
async fn last_of(repos: &mut dyn TenantRepos, id: Uuid) -> Result<FlowRecordRow, AppError> {
    let asked = repos.flow().find_record(id).await?.ok_or_else(|| {
        AppError::not_found_with(
            "no such record in the flow: take an id from flow.records, or call flow.pieces \
             without record_id for what passes now",
            json!({"field": "record_id"}),
        )
    })?;
    let mut on_its_way = BTreeSet::from([id]);
    let mut last = id;
    for (made, from) in repos
        .flow()
        .made_since(asked.created_at, MADE_SINCE)
        .await?
    {
        if from.iter().any(|f| on_its_way.contains(f)) {
            on_its_way.insert(made);
            last = made;
        }
    }
    if last == id {
        return Ok(asked);
    }
    Ok(repos.flow().find_record(last).await?.unwrap_or(asked))
}

/// Whether the work on `row` was called off: an idea turned down or put aside, an order cancelled.
fn called_off(row: &FlowRecordRow) -> bool {
    matches!(row.data["status"].as_str(), Some("rejected" | "parked"))
        || row.data["cancelled"] == json!(true)
}

/// `tips` and every record they were made from, over any number of records.
async fn behind(
    repos: &mut dyn TenantRepos,
    tips: &[FlowRecordRow],
) -> Result<BTreeMap<Uuid, FlowRecordRow>, AppError> {
    let mut known: BTreeMap<Uuid, FlowRecordRow> = tips.iter().map(|r| (r.id, r.clone())).collect();
    let mut look: BTreeSet<Uuid> = tips.iter().flat_map(|r| r.inputs.clone()).collect();
    for _ in 0..MAX_STEPS {
        look.retain(|id| !known.contains_key(id));
        if look.is_empty() {
            break;
        }
        let ids: Vec<Uuid> = std::mem::take(&mut look).into_iter().collect();
        for r in repos.flow().find_records(&ids).await? {
            look.extend(r.inputs.iter().copied());
            known.insert(r.id, r);
        }
    }
    Ok(known)
}

/// The way that led to `tip`, the oldest first and the tip last.
fn way<'a>(
    known: &'a BTreeMap<Uuid, FlowRecordRow>,
    tip: &'a FlowRecordRow,
) -> Vec<&'a FlowRecordRow> {
    let mut seen = BTreeSet::from([tip.id]);
    let mut level = vec![tip];
    let mut out = Vec::new();
    while !level.is_empty() && out.len() < MAX_STEPS {
        let made_from: Vec<Uuid> = level.iter().flat_map(|r| r.inputs.clone()).collect();
        level = made_from
            .into_iter()
            .filter(|id| seen.insert(*id))
            .filter_map(|id| known.get(&id))
            .collect();
        out.extend(level.iter().copied());
    }
    out.truncate(MAX_STEPS - 1);
    out.sort_by_key(|r| (r.created_at, r.id));
    out.push(tip);
    out
}

/// Leaves out what is the same piece told twice: more records of a kind a module made from the
/// same things, or one record put on several topics. The newest is kept; `tips` is newest first.
fn without_repeats(tips: Vec<FlowRecordRow>) -> Vec<FlowRecordRow> {
    let mut made = BTreeSet::new();
    let mut told = BTreeSet::new();
    tips.into_iter()
        .filter(|r| {
            let mut from = r.inputs.clone();
            from.sort();
            let first = from.is_empty() || made.insert((r.producer.clone(), r.kind.clone(), from));
            told.insert((r.producer.clone(), r.title.clone(), r.created_at)) && first
        })
        .collect()
}

/// What passes through the flow now: each piece with its way, where it is and who it waits for,
/// the newest first. Without `record_id`, the pieces that moved in the last [`MOVED_DAYS`] days.
/// Needs `workspace.read`.
pub async fn pieces(deps: &Deps, ctx: &Ctx, input: PiecesInput) -> Result<PiecesOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let limit = input.limit.unwrap_or(12);
    if !(1..=MAX_PIECES).contains(&limit) {
        return Err(invalid("limit", &format!("1 to {MAX_PIECES}")));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = modules::resolve(repos.workspace().module_registry().await?)?;
    let places = Places::of(&r);
    let tips = if let Some(id) = input.record_id {
        vec![last_of(repos.as_mut(), id).await?]
    } else {
        for id in &input.module_ids {
            flow::installed(&r, id)?;
        }
        let ends: Vec<String> = places
            .ends
            .iter()
            .map(|m| &m.blueprint.id)
            .filter(|id| input.module_ids.is_empty() || input.module_ids.contains(id))
            .flat_map(|id| [id.clone(), flow::given_to(id)])
            .collect();
        let since = ctx.now - Duration::days(MOVED_DAYS);
        // More than asked for: some tell the same piece, some went on from these modules.
        let some = (limit * 4).min(MAX_FLOW_PAGE);
        let mut tips = without_repeats(repos.flow().tips(&ends, since, some).await?);
        tips.retain(|t| !called_off(t));
        tips
    };
    let ids: Vec<Uuid> = tips.iter().map(|t| t.id).collect();
    let mut marks: BTreeMap<Uuid, Vec<FlowReceiptRow>> = BTreeMap::new();
    for m in repos.flow().receipts_on(&ids).await? {
        marks.entry(m.record_id).or_default().push(m);
    }
    let marks_on = |t: &FlowRecordRow| marks.get(&t.id).map_or(&[][..], Vec::as_slice);
    let used = |t: &FlowRecordRow| {
        marks_on(t)
            .iter()
            .rfind(|c| c.outcome == ReceiptOutcome::Used)
    };
    let place = |t: &FlowRecordRow| {
        used(t).map_or_else(|| places.module(&t.producer), |c| c.consumer.clone())
    };
    let here =
        |t: &FlowRecordRow| input.module_ids.is_empty() || input.module_ids.contains(&place(t));
    let tips: Vec<FlowRecordRow> = tips
        .into_iter()
        .filter(|t| input.record_id.is_some() || here(t))
        .take(limit as usize)
        .collect();
    let known = behind(repos.as_mut(), &tips).await?;
    let pieces = tips
        .iter()
        .map(|tip| Piece {
            id: tip.id,
            kind: tip.kind.clone(),
            title: tip.title.clone(),
            link: tip.link.clone(),
            module_id: place(tip),
            since: used(tip).map_or(tip.created_at, |c| c.acked_at),
            steps: way(&known, tip)
                .into_iter()
                .map(|r| places.step(r))
                .collect(),
            used_by: marks_on(tip)
                .iter()
                .filter(|c| c.outcome == ReceiptOutcome::Used)
                .map(|c| c.consumer.clone())
                .collect(),
            next: if called_off(tip) {
                Vec::new()
            } else {
                places.next(&r, tip, marks_on(tip))
            },
        })
        .collect();
    Ok(PiecesOut { pieces })
}

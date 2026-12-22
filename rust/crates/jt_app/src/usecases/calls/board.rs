//! What a supervisor reads: `calls.board`, the calls as they stand right now (who waits, who
//! works, who is on the line), and `calls.measures`, how a period went against the workspace's
//! targets (`jt_calls::measure`). Both only read; a person sees them on the panel and an agent
//! through its tools, the same numbers and the same verdict.

use std::collections::BTreeMap;

use jt_calls::{
    CallDirection, CallFact, CallId, CallMode, CallPurpose, CallState, Consult, MeasureInput,
    Measures, Monitor, REPEAT_DAYS, measure, worker_of,
};
use jt_inbox::PersonId;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use super::queue::{WorkerRow, named_workers};
use super::{DEFAULT_TZ, inbound, mask_e164};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::calls::QueueCount;
use crate::ports::{CapabilityFilter, TenantRepos};
use crate::usecases::{Deps, invalid};

/// The most calls a period's measures read, the newest first.
const MAX_FACTS: u32 = 20_000;
/// The longest period measured.
const MAX_DAYS: u16 = 90;

/// A queue as the board shows it.
#[derive(Clone, Debug, Serialize)]
pub struct BoardQueue {
    pub name: String,
    pub active: bool,
    #[serde(flatten)]
    pub count: QueueCount,
}

/// A call on the line.
#[derive(Clone, Debug, Serialize)]
pub struct LiveCall {
    pub id: CallId,
    pub direction: CallDirection,
    pub purpose: CallPurpose,
    pub state: CallState,
    /// The number, masked.
    pub counterpart: String,
    pub person_id: Option<PersonId>,
    pub person_name: Option<String>,
    /// The worker's key, when somebody holds the call.
    pub worker: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub answered_at: Option<OffsetDateTime>,
    pub held: bool,
    pub consult: Option<Consult>,
    /// An agent holds the call: a supervisor may listen in and send it notes.
    pub agent: bool,
    pub monitor: Option<Monitor>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Board {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub queues: Vec<BoardQueue>,
    pub workers: Vec<WorkerRow>,
    /// The longest first.
    pub live: Vec<LiveCall>,
}

/// The calls as they stand right now: every queue of the desk with what waits on it and since
/// when, the workers with their states, and the calls on the line with who holds them. Needs
/// `calls.work`.
pub async fn board(deps: &Deps, ctx: &Ctx) -> Result<Board, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let desk = r.calls().policy().await?.desk;
    let mut counts = r.calls().queue_counts(ctx.now).await?;
    let queues = desk
        .queues
        .iter()
        .map(|q| BoardQueue {
            name: q.name.clone(),
            active: q.active,
            count: match counts.iter().position(|c| c.queue == q.key) {
                Some(at) => counts.swap_remove(at),
                None => QueueCount {
                    queue: q.key.clone(),
                    ..QueueCount::default()
                },
            },
        })
        .collect();
    let workers = named_workers(r.as_mut(), ctx).await?;
    let mut live = vec![];
    for s in r.calls().live().await? {
        let person_name = match s.person_id {
            Some(id) => r
                .people()
                .get(id)
                .await?
                .filter(|p| p.erased_at.is_none())
                .map(|p| p.display_name),
            None => None,
        };
        live.push(LiveCall {
            id: s.id,
            direction: s.direction,
            purpose: s.purpose,
            state: s.state,
            counterpart: mask_e164(&s.counterpart_e164),
            person_id: s.person_id,
            person_name,
            worker: worker_of(s.direction, s.agent_connection_id, &s.placed_by),
            started_at: s.started_at,
            answered_at: s.answered_at,
            held: s.incall.held,
            consult: s.incall.consult,
            agent: s.mode == CallMode::Agent,
            monitor: s.incall.monitor,
        });
    }
    Ok(Board {
        at: ctx.now,
        queues,
        workers,
        live,
    })
}

/// `calls.measures`: the period, in local days ending now (1 is today); 7 when left out.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuresQuery {
    #[serde(default)]
    pub days: Option<u16>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeasuresOut {
    #[serde(flatten)]
    pub measures: Measures,
    /// `false` when the period holds more calls than are read (the newest 20,000 are).
    pub complete: bool,
    /// The time zone the days and the heat map's hours are read in.
    pub tz: String,
    /// The names of the workers (by key) and the lines (by capability id) in the measures.
    pub names: BTreeMap<String, String>,
}

/// How the last `days` local days went (1 to 90; 7 when left out): the calls placed and how many
/// reached the person; the calls that came in with the service level, the time to answer and the
/// share given up; talk, wrap-up and handling time; first contact (the caller did not call again
/// inside seven days); the ratings; the cost; outcomes and topics; each worker's part with their
/// occupancy; each line's answer rate beside the period before (`falling`: the number may be
/// marked as spam); and the calls by weekday and hour. `missed` names the policy's `targets` the
/// period missed. Needs `calls.manage`.
pub async fn measures(
    deps: &Deps,
    ctx: &Ctx,
    query: MeasuresQuery,
) -> Result<MeasuresOut, AppError> {
    ctx.require(Permission::CallsManage)?;
    let days = query.days.unwrap_or(REPEAT_DAYS as u16);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(invalid("days", "a period is 1 to 90 days"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let policy = r.calls().policy().await?;
    let tz = if policy.desk.inbound.active {
        policy.desk.inbound.tz.clone()
    } else {
        DEFAULT_TZ.to_owned()
    };
    let zone = inbound::zone(&tz)?;
    let (today, _) = crate::usecases::hours::local_day(&tz, ctx.now)?;
    let from = today - Duration::days(i64::from(days) - 1);
    let to = ctx.now;
    let calls: Vec<CallFact> = r.calls().facts(from - (to - from), to, MAX_FACTS).await?;
    let arrivals = r.calls().inbound_between(from, to, MAX_FACTS).await?;
    let workers = r.calls().workers().await?;
    // A moment the zone cannot read is outside the calendar; it is counted as it stands in UTC.
    let local = |at: OffsetDateTime| {
        inbound::local(zone, at).unwrap_or_else(|_| jt_calls::local_moment(at, 0))
    };
    let measures = measure(&MeasureInput {
        from,
        to,
        targets: &policy.targets,
        calls: &calls,
        arrivals: &arrivals,
        workers: &workers,
        local: &local,
    });
    let names = names(r.as_mut(), ctx, &measures).await?;
    Ok(MeasuresOut {
        measures,
        complete: calls.len() < MAX_FACTS as usize && arrivals.len() < MAX_FACTS as usize,
        tz,
        names,
    })
}

async fn names(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    measures: &Measures,
) -> Result<BTreeMap<String, String>, AppError> {
    let mut names: BTreeMap<String, String> = named_workers(r, ctx)
        .await?
        .into_iter()
        .filter_map(|w| Some((w.worker.key, w.name?)))
        .collect();
    if !measures.lines.is_empty() {
        for c in r.capabilities().list(CapabilityFilter::default()).await? {
            if measures.lines.iter().any(|l| l.capability_id == c.id) {
                names.insert(c.id.to_string(), c.name);
            }
        }
    }
    Ok(names)
}

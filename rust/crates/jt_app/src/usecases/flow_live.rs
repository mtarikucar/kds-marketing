//! What passes through the flow as it happens (spec #724): every topic with who writes to it and
//! who listens, what was just written and taken, which agents are at work, and the open jobs.
//! Nothing is kept for it: it is read anew from the records, their marks and the ledger.
use std::cmp::Reverse;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::flow::{self, MOVED_DAYS};
use super::modules::{self, Registry, WorkspaceModule};
use super::services::{self, JobOut, JobsInput};
use super::{Deps, invalid, outside};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::flow::{GIVEN, Passed, ReceiptOutcome, WaitingCount, WrittenCount};
use crate::ports::services::MAX_CALL_PAGE;
use jt_tenancy::Permission;

/// The most events one call lists.
pub const MAX_EVENTS: u32 = 200;
/// How far back "now" reaches, for the rate of a topic and for who is at work.
const LATELY: Duration = Duration::HOUR;
/// This view's own tool: who only watches is not at work.
const TOOL: &str = "jeeta_flow_live";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveInput {
    /// Only this topic and what passes on it; the agents and the jobs belong to no topic and
    /// stay.
    #[serde(default)]
    pub topic: Option<String>,
    /// Only this module (or outside node): its topics, what it wrote, took and hears, who works
    /// in it, its jobs.
    #[serde(default)]
    pub module_id: Option<String>,
    /// How many events: 1 to [`MAX_EVENTS`]; 50 when absent.
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Who writes to a topic.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Writer {
    pub module_id: String,
    /// How many it wrote in the last [`MOVED_DAYS`] days; `null` when what it gives here is not
    /// put down as records.
    pub written: Option<u64>,
}

/// Who listens to a topic.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listener {
    pub module_id: String,
    /// How many wait in its inbox.
    pub waiting: u64,
}

/// A topic as it stands.
#[derive(Clone, Debug, Serialize)]
pub struct LiveTopic {
    pub topic: String,
    pub writers: Vec<Writer>,
    pub listeners: Vec<Listener>,
    /// When something was last written to it, within the last [`MOVED_DAYS`] days.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_at: Option<OffsetDateTime>,
    /// How many were written in the last hour, and in the last [`MOVED_DAYS`] days.
    pub last_hour: u64,
    pub last_days: u64,
    /// How many wait, over every listener.
    pub waiting: u64,
}

/// What happened to a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Happened {
    Written,
    /// Put straight into a module's inbox, by a person or an agent.
    Given,
    Used,
    Skipped,
}

#[derive(Clone, Debug, Serialize)]
pub struct LiveEvent {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub happened: Happened,
    pub topic: String,
    pub record_id: Uuid,
    pub title: String,
    pub link: Option<String>,
    /// Who wrote it, was given it, used it or left it aside.
    pub module_id: String,
    /// Used or skipped: who had written it; `null` when it was given.
    pub from: Option<String>,
    /// Used or skipped: what the taker noted.
    pub note: String,
}

/// An agent at work in a module in the last hour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AtWork {
    /// Its node, `agent-<id>`.
    pub agent: String,
    pub name: String,
    /// The module its calls were for; `null` for its calls that were for none.
    pub module_id: Option<String>,
    pub calls: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub last_at: OffsetDateTime,
}

#[derive(Clone, Debug, Serialize)]
pub struct LiveOut {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The one written to last first.
    pub topics: Vec<LiveTopic>,
    /// The newest first, over the last [`MOVED_DAYS`] days.
    pub events: Vec<LiveEvent>,
    pub agents: Vec<AtWork>,
    /// The jobs still going on, then those that ended in the last hour, as `flow.jobs` lists them.
    pub jobs: Vec<JobOut>,
}

/// The counts the topics are told with.
struct Counts {
    days: Vec<WrittenCount>,
    hour: Vec<WrittenCount>,
    /// By listener.
    waiting: BTreeMap<String, Vec<WaitingCount>>,
}

impl Counts {
    fn topic(&self, ends: &[WorkspaceModule], topic: &str) -> LiveTopic {
        let on = |rows: &[WrittenCount]| -> u64 {
            let here = rows.iter().filter(|c| c.kind == topic);
            here.map(|c| c.count).sum()
        };
        let mut writers: Vec<Writer> = ends
            .iter()
            .filter(|m| m.blueprint.produces.iter().any(|k| k == topic))
            .map(|m| Writer {
                module_id: m.blueprint.id.clone(),
                written: flow::is_recorded(&m.blueprint, topic).then(|| {
                    let its = self.days.iter();
                    its.filter(|c| c.kind == topic && c.producer == m.blueprint.id)
                        .map(|c| c.count)
                        .sum()
                }),
            })
            .collect();
        // Whoever wrote here without standing here now did write.
        let named: Vec<&str> = writers.iter().map(|w| w.module_id.as_str()).collect();
        let gone: Vec<Writer> = self
            .days
            .iter()
            .filter(|c| c.kind == topic && !c.producer.starts_with(GIVEN))
            .filter(|c| !named.contains(&c.producer.as_str()))
            .map(|c| Writer {
                module_id: c.producer.clone(),
                written: Some(c.count),
            })
            .collect();
        writers.extend(gone);
        writers.sort_by_key(|w| Reverse(w.written));
        let mut listeners: Vec<Listener> = ends
            .iter()
            .filter(|m| m.blueprint.consumes.iter().any(|k| k == topic))
            .map(|m| Listener {
                module_id: m.blueprint.id.clone(),
                waiting: self
                    .waiting
                    .get(&m.blueprint.id)
                    .into_iter()
                    .flatten()
                    .filter(|c| c.kind == topic)
                    .map(|c| c.count)
                    .sum(),
            })
            .collect();
        listeners.sort_by_key(|l| Reverse(l.waiting));
        LiveTopic {
            topic: topic.to_owned(),
            last_at: self
                .days
                .iter()
                .filter(|c| c.kind == topic)
                .map(|c| c.last_at)
                .max(),
            last_hour: on(&self.hour),
            last_days: on(&self.days),
            waiting: listeners.iter().map(|l| l.waiting).sum(),
            writers,
            listeners,
        }
    }
}

/// What passed, the newest first.
async fn events(
    repos: &mut dyn TenantRepos,
    r: &Registry,
    ends: &[WorkspaceModule],
    what: Passed<'_>,
    limit: u32,
) -> Result<Vec<LiveEvent>, AppError> {
    // A module taken out since keeps what was given to it.
    let given: BTreeMap<String, &str> = r
        .modules
        .iter()
        .chain(ends)
        .map(|m| (flow::given_to(&m.blueprint.id), m.blueprint.id.as_str()))
        .collect();
    let written = repos.flow().last_written(what, limit).await?;
    let marked = repos.flow().last_marked(what, limit).await?;
    let mut out: Vec<LiveEvent> = written
        .into_iter()
        .map(|r| {
            let to = given.get(&r.producer);
            LiveEvent {
                at: r.created_at,
                happened: if to.is_some() {
                    Happened::Given
                } else {
                    Happened::Written
                },
                module_id: to.map_or(r.producer, |m| (*m).to_owned()),
                topic: r.kind,
                record_id: r.id,
                title: r.title,
                link: r.link,
                from: None,
                note: String::new(),
            }
        })
        .chain(marked.into_iter().map(|(r, c)| LiveEvent {
            at: c.acked_at,
            happened: match c.outcome {
                ReceiptOutcome::Used => Happened::Used,
                ReceiptOutcome::Skipped => Happened::Skipped,
            },
            module_id: c.consumer,
            from: (!given.contains_key(&r.producer)).then_some(r.producer),
            topic: r.kind,
            record_id: r.id,
            title: r.title,
            link: r.link,
            note: c.note,
        }))
        .collect();
    // What was taken the moment it was written stands over its writing.
    out.sort_by_key(|e| Reverse((e.at, e.happened)));
    out.truncate(limit as usize);
    Ok(out)
}

/// Who called tools since `since`, by agent and module, the last one first.
async fn at_work(
    repos: &mut dyn TenantRepos,
    r: &Registry,
    since: OffsetDateTime,
) -> Result<Vec<AtWork>, AppError> {
    let mut calls = repos.ledger().tool_calls_since(since).await?;
    calls.retain(|c| c.tool != TOOL);
    if calls.is_empty() {
        return Ok(Vec::new());
    }
    let connections = repos.agent_connections().list().await?;
    let keys = repos.api_keys().list().await?;
    let on = |id: &str| {
        r.modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == id)
    };
    let mut out: BTreeMap<(Uuid, Option<String>), AtWork> = BTreeMap::new();
    for c in &calls {
        let Some(key) = connections
            .iter()
            .find(|a| a.id == c.connection_id)
            .and_then(|a| keys.iter().find(|k| k.id == a.api_key_id))
        else {
            continue;
        };
        let module = flow::module_of_calls(c, on).map(str::to_owned);
        let row = out
            .entry((key.id.as_uuid(), module.clone()))
            .or_insert_with(|| AtWork {
                agent: outside::Who::Agent(key.id).node(),
                name: key.name.clone(),
                module_id: module,
                calls: 0,
                last_at: c.last_at,
            });
        row.calls += c.calls;
        row.last_at = row.last_at.max(c.last_at);
    }
    let mut out: Vec<AtWork> = out.into_values().collect();
    out.sort_by_key(|a| Reverse(a.last_at));
    Ok(out)
}

/// The flow as it runs now, to be read again and again. Needs `workspace.read`.
pub async fn live(deps: &Deps, ctx: &Ctx, input: LiveInput) -> Result<LiveOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let limit = input.limit.unwrap_or(50);
    if !(1..=MAX_EVENTS).contains(&limit) {
        return Err(invalid("limit", &format!("1 to {MAX_EVENTS}")));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = modules::load(repos.as_mut()).await?;
    let topic = input.topic.as_deref();
    let known: Vec<String> = flow::kinds_of(&r).into_iter().map(|k| k.key).collect();
    if topic.is_some_and(|t| !known.iter().any(|k| k == t)) {
        return Err(invalid(
            "topic",
            "no such topic: flow.graph lists them as kinds",
        ));
    }
    let module = input.module_id.as_deref();
    if let Some(id) = module {
        flow::installed(&r, id)?;
    }
    let ends = flow::ends(&r);
    let since = ctx.now - Duration::days(MOVED_DAYS);
    let counts = Counts {
        days: repos.flow().produced_counts(since).await?,
        hour: repos.flow().produced_counts(ctx.now - LATELY).await?,
        waiting: flow::inbox_counts(repos.as_mut())
            .await?
            .into_iter()
            .collect(),
    };
    let its = |id: &str| module.is_none_or(|m| m == id);
    let mut topics: Vec<LiveTopic> = known
        .iter()
        .filter(|k| topic.is_none_or(|t| t == *k))
        .map(|k| counts.topic(&ends, k))
        // A topic nobody stands on and nothing passes on is not part of the flow.
        .filter(|t| !t.writers.is_empty() || !t.listeners.is_empty() || t.last_days > 0)
        .filter(|t| {
            module.is_none()
                || t.writers.iter().any(|w| its(&w.module_id))
                || t.listeners.iter().any(|l| its(&l.module_id))
        })
        .collect();
    topics.sort_by_key(|t| Reverse(t.last_at));
    let heard: Vec<String> = ends
        .iter()
        .filter(|m| module == Some(m.blueprint.id.as_str()))
        .flat_map(|m| m.blueprint.consumes.clone())
        .collect();
    let names = module.map(|id| [id.to_owned(), flow::given_to(id)]);
    let what = Passed {
        since,
        topic,
        ends: names.as_ref().map(<[String; 2]>::as_slice),
        heard: &heard,
    };
    let events = events(repos.as_mut(), &r, &ends, what, limit).await?;
    let mut agents = at_work(repos.as_mut(), &r, ctx.now - LATELY).await?;
    agents.retain(|a| module.is_none() || its(&a.agent) || a.module_id.as_deref().is_some_and(its));
    drop(repos);
    // All that go on, then the ones that ended lately: an end shows too.
    let open = JobsInput {
        open: true,
        limit: Some(MAX_CALL_PAGE),
        ..JobsInput::default()
    };
    let mut jobs = services::jobs(deps, ctx, open).await?.jobs;
    let last = services::jobs(deps, ctx, JobsInput::default()).await?.jobs;
    let ended = last.into_iter().filter(|j| !j.state.open());
    jobs.extend(ended.filter(|j| j.updated_at >= ctx.now - LATELY));
    jobs.retain(|j| {
        module.is_none()
            || [&j.asker, &j.provider]
                .into_iter()
                .flatten()
                .any(|id| its(id))
    });
    Ok(LiveOut {
        at: ctx.now,
        topics,
        events,
        agents,
        jobs,
    })
}

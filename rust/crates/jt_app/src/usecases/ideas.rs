//! The ideas module's own records and tools (`ideas.*`, migration `0079_ideas`; review
//! 2026-12-19, "iş izi"). An idea is what a piece of content will say, before anything is made,
//! and every production starts from one:
//! - an agent or a person proposes it ([`propose`]), refused when the same idea (same topic,
//!   same title's words) was written in the last 30 days and not turned down (`idea_repeats`);
//! - it is accepted, parked or rejected ([`decide`]; parking and rejecting say why);
//! - a production is opened from it ([`start`]); a production the planner opens for its own
//!   triggers, or one a person or an agent opens by hand, writes its own idea
//!   (`for_new_area`), so no production is without one.
//!
//! What happened after is read, never stored twice: an idea's [`Trace`] is its production's
//! state, the posts it made (planned, scheduled, published) and their measured results. Each idea
//! also flows on as an `idea` record (`usecases::flow`), as the planner's slots already do.
//!
//! Reading and proposing need content or social work; deciding needs content work or managing;
//! starting a production needs content managing, as opening one by hand does.

use std::collections::BTreeMap;

use jt_ledger::Actor;
use jt_studio::{Idea, IdeaAuthor, IdeaId, IdeaRefusal, IdeaStatus, PostFormat};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Deps, invalid, ledger_entry};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::production_projects::ProductionProject;

/// The most ideas a list answers.
pub const MAX_IDEAS_PAGE: usize = 200;

const READ: &[Permission] = &[
    Permission::ContentWork,
    Permission::ContentManage,
    Permission::SocialWork,
];
const DECIDE: &[Permission] = &[Permission::ContentWork, Permission::ContentManage];

fn author(ctx: &Ctx) -> IdeaAuthor {
    match &ctx.actor {
        Actor::Human { user_id } => IdeaAuthor::Person { user_id: *user_id },
        Actor::Agent {
            connection_id,
            user_id,
        } => IdeaAuthor::Agent {
            connection_id: *connection_id,
            user_id: *user_id,
        },
        Actor::System { component } => IdeaAuthor::System {
            component: component.clone(),
        },
    }
}

fn refused(e: IdeaRefusal) -> AppError {
    match e {
        IdeaRefusal::NotAllowed => AppError::conflict_with(
            "the idea cannot move there from where it is",
            json!({"reason": e.code()}),
        ),
        _ => AppError::validation(e.code(), json!({"reason": e.code()})),
    }
}

/// What an idea is now, from start to result.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Trace {
    /// The furthest point it reached: `idea`, `production`, `posted` or `measured`.
    pub stage: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<AreaTrace>,
    pub posts: Vec<PostTrace>,
    pub results: Vec<ResultTrace>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AreaTrace {
    pub id: Uuid,
    pub title: String,
    /// The production's state (queued, working, waiting_material, done, held, archived).
    pub state: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct PostTrace {
    pub row_id: String,
    pub status: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<PostFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publish_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResultTrace {
    pub row_id: String,
    pub window: Value,
    pub measured_at: String,
    pub metrics: BTreeMap<String, Option<i64>>,
}

/// An idea with its trace.
#[derive(Clone, Debug, Serialize)]
pub struct IdeaOut {
    #[serde(flatten)]
    pub idea: Idea,
    pub trace: Trace,
}

#[derive(Clone, Debug, Serialize)]
pub struct IdeasOut {
    pub ideas: Vec<IdeaOut>,
    /// How many ideas each status holds.
    pub counts: BTreeMap<&'static str, usize>,
}

fn rfc(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// The traces of `ideas`: one read of the posts page and of the measurements for all of them.
async fn traces(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    ideas: &[Idea],
) -> Result<Vec<Trace>, AppError> {
    let areas: Vec<Uuid> = ideas.iter().filter_map(|i| i.area_id).collect();
    let rows = crate::usecases::content::posts::rows_of_areas(d, r, ctx, &areas).await?;
    let (measurements, publications) = if rows.iter().any(|row| row.slot_id.is_some()) {
        (
            r.studio().list_measurements().await?,
            r.studio().list_publications().await?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let mut out = Vec::with_capacity(ideas.len());
    for idea in ideas {
        let mut t = Trace {
            stage: "idea",
            ..Trace::default()
        };
        if let Some(area_id) = idea.area_id {
            if let Some(p) = r.studio_projects().get_project(area_id).await? {
                let p: ProductionProject = p.present(ctx.now);
                t.area = Some(AreaTrace {
                    id: p.id,
                    title: p.title.clone(),
                    state: p
                        .state
                        .as_ref()
                        .map(|s| serde_json::to_value(s.state))
                        .transpose()?
                        .unwrap_or(Value::Null),
                });
            }
            t.stage = "production";
            for row in rows.iter().filter(|row| row.area_id == Some(area_id)) {
                t.posts.push(PostTrace {
                    row_id: row.id.clone(),
                    status: serde_json::to_value(row.status)?,
                    format: row.format,
                    channel: row.channel.as_ref().map(serde_json::to_value).transpose()?,
                    publish_at: row.publish_at.map(rfc),
                    published_at: row.published_at.map(rfc),
                    url: row.url.clone(),
                });
                if row.published_at.is_some() {
                    t.stage = "posted";
                }
                let Some(slot) = row.slot_id else { continue };
                for m in measurements.iter().filter(|m| {
                    m.status == jt_studio::MeasurementStatus::Complete
                        && m.publication_id
                            .and_then(|id| publications.iter().find(|p| p.id == id))
                            .is_some_and(|p| p.slot_id == slot)
                }) {
                    t.results.push(ResultTrace {
                        row_id: row.id.clone(),
                        window: serde_json::to_value(m.window)?,
                        measured_at: rfc(m.measured_at),
                        metrics: m.raw_metrics.clone(),
                    });
                    t.stage = "measured";
                }
            }
        }
        out.push(t);
    }
    Ok(out)
}

async fn out_of(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    idea: Idea,
) -> Result<IdeaOut, AppError> {
    let trace = traces(d, r, ctx, std::slice::from_ref(&idea))
        .await?
        .pop()
        .unwrap_or_default();
    Ok(IdeaOut { idea, trace })
}

/// Puts `idea` down as the ideas module's `idea` record (the module graph), once per change of
/// status: the same idea at the same status is the same record.
async fn put_record(r: &mut dyn TenantRepos, ctx: &Ctx, idea: &Idea) -> Result<(), AppError> {
    let mut data = json!({
        "idea_id": idea.id,
        "status": idea.status.key(),
    });
    let d = data.as_object_mut().expect("object");
    if !idea.angle.is_empty() {
        d.insert("angle".into(), json!(idea.angle));
    }
    if let Some(h) = idea.hypothesis_id {
        d.insert("hypothesis_id".into(), json!(h));
    }
    if let Some(a) = &idea.audience {
        d.insert("audience".into(), json!(a));
    }
    if let Some(c) = &idea.channel {
        d.insert("channel".into(), json!(c));
    }
    if let Some(f) = idea.format {
        d.insert("format".into(), json!(f.key()));
    }
    if let Some(m) = &idea.goal_metric {
        d.insert("metric".into(), json!(m));
    }
    if let Some(a) = idea.area_id {
        d.insert("area_id".into(), json!(a));
    }
    crate::usecases::flow::put_builtin(
        r,
        ctx,
        crate::usecases::modules::IDEAS,
        crate::usecases::flow::kind::IDEA,
        &format!("idea:{}:{}", idea.id.0, idea.status.key()),
        &idea.title,
        &idea.angle,
        Some("/ideas".into()),
        data,
    )
    .await
}

/// A live topic of the approved strategy, when `id` names one.
async fn topic_ok(
    r: &mut dyn TenantRepos,
    id: Option<jt_strategy::HypothesisId>,
) -> Result<(), AppError> {
    let Some(id) = id else { return Ok(()) };
    let known = match r.strategy().current_approved().await? {
        Some(v) => r.hypotheses().list(v.id).await?.iter().any(|h| h.id == id),
        None => false,
    };
    if known {
        Ok(())
    } else {
        Err(AppError::not_found_with(
            "no such topic in the approved strategy",
            json!({"field": "hypothesis_id"}),
        ))
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposeInput {
    /// What the content is, in a few words (1 to 160 characters).
    pub title: String,
    /// What it says and how: the angle, the hook, why it may work (up to 1000 characters).
    #[serde(default)]
    pub angle: String,
    /// The knowledge base's topic it tests.
    #[serde(default)]
    pub hypothesis_id: Option<jt_strategy::HypothesisId>,
    /// Who it speaks to.
    #[serde(default)]
    pub audience: Option<String>,
    /// The format it is meant for.
    #[serde(default)]
    pub format: Option<PostFormat>,
    /// The channel kind it is meant for (instagram, tiktok, facebook, …).
    #[serde(default)]
    pub channel: Option<String>,
    /// What would show it worked.
    #[serde(default)]
    pub goal_metric: Option<String>,
    /// The records it came from (a trend, a learning, a customer's question, …).
    #[serde(default)]
    pub sources: Vec<Uuid>,
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Writes a new idea down (status `new`).
pub async fn propose(d: &Deps, ctx: &Ctx, i: ProposeInput) -> Result<IdeaOut, AppError> {
    ctx.require_any(READ)?;
    let idea = Idea {
        id: IdeaId(d.ids.uuid()),
        workspace_id: ctx.workspace_id,
        title: i.title.trim().to_owned(),
        angle: i.angle.trim().to_owned(),
        hypothesis_id: i.hypothesis_id,
        audience: clean(i.audience),
        format: i.format,
        channel: clean(i.channel),
        goal_metric: clean(i.goal_metric),
        sources: i.sources,
        status: IdeaStatus::New,
        reason: None,
        area_id: None,
        created_by: author(ctx),
        revision: 1,
        created_at: ctx.now,
        updated_at: ctx.now,
    };
    idea.validate().map_err(refused)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    topic_ok(r.as_mut(), idea.hypothesis_id).await?;
    if let Some(same) = r
        .ideas()
        .list_ideas()
        .await?
        .into_iter()
        .find(|o| idea.repeats(o))
    {
        return Err(AppError::conflict_with(
            "the same idea was written lately: change it or decide on that one",
            json!({"reason": "idea_repeats", "idea_id": same.id}),
        ));
    }
    r.ideas().insert_idea(&idea).await?;
    put_record(r.as_mut(), ctx, &idea).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.proposed",
            "idea",
            idea.id,
            json!({"hypothesis_id": idea.hypothesis_id, "format": idea.format}),
        )?)
        .await?;
    let out = out_of(d, r.as_mut(), ctx, idea).await?;
    r.commit().await?;
    Ok(out)
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    /// Only ideas of these statuses (new, accepted, in_production, parked, rejected).
    #[serde(default)]
    pub status: Vec<IdeaStatus>,
    /// The most ideas, newest first: 1 to 200, 50 when left out.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// The ideas, newest first, each with its trace.
pub async fn list(d: &Deps, ctx: &Ctx, i: ListInput) -> Result<IdeasOut, AppError> {
    ctx.require_any(READ)?;
    let limit = i.limit.unwrap_or(50);
    if !(1..=MAX_IDEAS_PAGE).contains(&limit) {
        return Err(invalid("limit", "limit is 1 to 200"));
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let all = r.ideas().list_ideas().await?;
    let mut counts: BTreeMap<&'static str, usize> =
        IdeaStatus::ALL.iter().map(|s| (s.key(), 0)).collect();
    for idea in &all {
        *counts.entry(idea.status.key()).or_default() += 1;
    }
    let ideas: Vec<Idea> = all
        .into_iter()
        .filter(|idea| i.status.is_empty() || i.status.contains(&idea.status))
        .take(limit)
        .collect();
    let traces = traces(d, r.as_mut(), ctx, &ideas).await?;
    Ok(IdeasOut {
        ideas: ideas
            .into_iter()
            .zip(traces)
            .map(|(idea, trace)| IdeaOut { idea, trace })
            .collect(),
        counts,
    })
}

/// Idea `id` with its trace.
pub async fn get(d: &Deps, ctx: &Ctx, id: Uuid) -> Result<IdeaOut, AppError> {
    ctx.require_any(READ)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let idea = r
        .ideas()
        .get_idea(IdeaId(id))
        .await?
        .ok_or_else(|| AppError::not_found("no such idea"))?;
    out_of(d, r.as_mut(), ctx, idea).await
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideInput {
    pub idea_id: IdeaId,
    /// accepted, parked, rejected, or new (a parked idea brought back).
    pub status: IdeaStatus,
    /// Why: needed to park or reject (up to 300 characters).
    #[serde(default)]
    pub reason: Option<String>,
}

/// [`DecideInput`] without the idea's id, for a route that names it in its path.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideFields {
    pub status: IdeaStatus,
    #[serde(default)]
    pub reason: Option<String>,
}

impl DecideFields {
    pub fn of(self, idea_id: Uuid) -> DecideInput {
        DecideInput {
            idea_id: IdeaId(idea_id),
            status: self.status,
            reason: self.reason,
        }
    }
}

/// Accepts, parks or rejects an idea, or brings a parked one back.
pub async fn decide(d: &Deps, ctx: &Ctx, i: DecideInput) -> Result<IdeaOut, AppError> {
    ctx.require_any(DECIDE)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let mut idea = r
        .ideas()
        .get_idea(i.idea_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such idea"))?;
    let from = idea.status;
    idea.decide(i.status, clean(i.reason), ctx.now)
        .map_err(refused)?;
    r.ideas().update_idea(&idea).await?;
    put_record(r.as_mut(), ctx, &idea).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.decided",
            "idea",
            idea.id,
            json!({"from": from.key(), "to": idea.status.key(), "reason": idea.reason}),
        )?)
        .await?;
    let out = out_of(d, r.as_mut(), ctx, idea).await?;
    r.commit().await?;
    Ok(out)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartInput {
    pub idea_id: IdeaId,
    /// When the production may start; now when left out.
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub start_at: Option<OffsetDateTime>,
    /// The accounts it is for.
    #[serde(default)]
    pub capability_ids: Vec<jt_capability::CapabilityId>,
    /// The materials it starts from.
    #[serde(default)]
    pub material_ids: Vec<jt_studio::MaterialId>,
}

/// [`StartInput`] without the idea's id, for a route that names it in its path.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartFields {
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub start_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub capability_ids: Vec<jt_capability::CapabilityId>,
    #[serde(default)]
    pub material_ids: Vec<jt_studio::MaterialId>,
}

impl StartFields {
    pub fn of(self, idea_id: Uuid) -> StartInput {
        StartInput {
            idea_id: IdeaId(idea_id),
            start_at: self.start_at,
            capability_ids: self.capability_ids,
            material_ids: self.material_ids,
        }
    }
}

/// The statuses `keys` names, comma separated; `VALIDATION` for an unknown one.
pub fn statuses(keys: &str) -> Result<Vec<IdeaStatus>, AppError> {
    keys.split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(|k| IdeaStatus::parse(k).ok_or_else(|| invalid("status", "unknown status")))
        .collect()
}

/// Opens the production of idea `idea_id` (new or accepted): its goal is the idea's title and
/// angle, its format the idea's. The idea moves to `in_production`.
pub async fn start(d: &Deps, ctx: &Ctx, i: StartInput) -> Result<IdeaOut, AppError> {
    ctx.require(Permission::ContentManage)?;
    let idea = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        r.ideas()
            .get_idea(i.idea_id)
            .await?
            .ok_or_else(|| AppError::not_found("no such idea"))?
    };
    if !matches!(idea.status, IdeaStatus::New | IdeaStatus::Accepted) {
        return Err(refused(IdeaRefusal::NotAllowed));
    }
    let brief = if idea.angle.is_empty() {
        idea.title.clone()
    } else {
        format!("{}: {}", idea.title, idea.angle)
    };
    let brief: String = brief
        .chars()
        .take(crate::ports::production_projects::MAX_GOAL_CHARS)
        .collect();
    crate::usecases::studio::projects::project_create(
        d,
        ctx,
        crate::usecases::studio::projects::ProjectCreateInput {
            request_key: format!("idea:{}", idea.id.0),
            title: Some(idea.title.chars().take(160).collect()),
            brief,
            start_at: i.start_at,
            formats: idea.format.into_iter().collect(),
            capability_ids: i.capability_ids,
            material_ids: i.material_ids,
            olay_id: None,
            idea_id: Some(idea.id),
        },
    )
    .await?;
    get(d, ctx, idea.id.0).await
}

/// The idea of a production just opened (`area`), in the caller's transaction: idea `idea_id`
/// when one is named (it must be new or accepted; it moves to `in_production`), else a new idea
/// written from the production's goal, already in production. The planner's own areas name
/// their trigger as the idea's author. `id` is the new idea's id.
pub(crate) async fn for_new_area(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    area: &ProductionProject,
    idea_id: Option<IdeaId>,
    id: IdeaId,
) -> Result<IdeaId, AppError> {
    let idea = match idea_id {
        Some(named) => {
            let mut idea = r
                .ideas()
                .get_idea(named)
                .await?
                .ok_or_else(|| AppError::not_found("no such idea"))?;
            idea.started(area.id, ctx.now).map_err(refused)?;
            r.ideas().update_idea(&idea).await?;
            idea
        }
        None => {
            let mut idea = Idea {
                id,
                workspace_id: ctx.workspace_id,
                title: area.title.chars().take(jt_studio::MAX_IDEA_TITLE).collect(),
                angle: area.brief.chars().take(jt_studio::MAX_IDEA_ANGLE).collect(),
                hypothesis_id: None,
                audience: None,
                format: area.hints.formats.first().copied(),
                channel: None,
                goal_metric: None,
                sources: Vec::new(),
                status: IdeaStatus::New,
                reason: None,
                area_id: None,
                created_by: author(ctx),
                revision: 1,
                created_at: ctx.now,
                updated_at: ctx.now,
            };
            if idea.title.trim().is_empty() {
                idea.title = "İçerik".into();
            }
            idea.started(area.id, ctx.now).map_err(refused)?;
            idea.revision = 1;
            r.ideas().insert_idea(&idea).await?;
            idea
        }
    };
    put_record(r, ctx, &idea).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.started",
            "idea",
            idea.id,
            json!({"area_id": area.id, "named": idea_id.is_some()}),
        )?)
        .await?;
    Ok(idea.id)
}

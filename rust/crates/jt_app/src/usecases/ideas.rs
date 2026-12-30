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
//! An idea may be planned ([`plan`]): the day it goes out, what has to be shot for it, the
//! materials it is made from. What has to be shot is asked of the owner in the çekim listesi
//! (`sync_shoot`); a file uploaded for it becomes the idea's material (`material_arrived`).
//! [`jt_studio::IDEA_PREP_DAYS`] days before its day the planner opens the production of an idea
//! that has what it needs (`planner`).
//!
//! Reading and proposing need content or social work; deciding needs content work or managing;
//! starting a production needs content managing, as opening one by hand does.
//!
//! An idea's hook (its opening words) is a field of its own, scored before anything is made
//! ([`hook_score`]) and read back with what came of it ([`hooks`], the hook library). A workspace
//! may set the lowest score a hook needs ([`hook_rule_set`]): then a production is not opened
//! from an idea whose hook has no score or a lower one (`hook_score_missing`,
//! `hook_score_below_minimum`). No rule is set until someone sets one.

use std::collections::BTreeMap;

use jt_ledger::Actor;
use jt_studio::{
    HookScore, IDEA_SHOOT_DAYS, Idea, IdeaAuthor, IdeaHook, IdeaId, IdeaPurpose, IdeaRefusal,
    IdeaStatus, MaterialId, PostFormat, Quality, SharePermission, ShootReason, ShootRequest,
    ShootRequestId, ShootStatus, SlotState, idea_request_key, istanbul_day,
};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::{Deps, invalid, ledger_entry};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::board::BoardKind;
use crate::ports::production_projects::ProductionProject;

/// The most ideas a list answers.
pub const MAX_IDEAS_PAGE: usize = 200;

pub(crate) const READ: &[Permission] = &[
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
    /// Why its production would not be opened now by the workspace's hook rule
    /// (`hook_score_missing`, `hook_score_below_minimum`), known before anyone starts it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_blocked: Option<&'static str>,
}

impl IdeaOut {
    /// `idea` as it is answered, with the workspace's lowest hook score `min`.
    fn new(idea: Idea, trace: Trace, min: Option<u8>) -> Self {
        let waits = matches!(idea.status, IdeaStatus::New | IdeaStatus::Accepted);
        let start_blocked = hook_refusal(&idea, min).filter(|_| waits);
        Self {
            idea,
            trace,
            start_blocked,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct IdeasOut {
    pub ideas: Vec<IdeaOut>,
    /// How many ideas each status holds.
    pub counts: BTreeMap<&'static str, usize>,
    /// How many fit the filter, on every page together.
    pub total: usize,
    /// While more follow: the next page's `after`.
    pub next_after: Option<IdeaId>,
}

fn rfc(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// The traces of `ideas`: one read of the posts page and of the measurements for all of them.
pub(crate) async fn traces(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    ideas: &[Idea],
) -> Result<Vec<Trace>, AppError> {
    let areas: Vec<Uuid> = ideas.iter().filter_map(|i| i.area_id).collect();
    let rows = crate::usecases::content::posts::rows_of_areas(d, r, ctx, &areas).await?;
    let slots: Vec<_> = rows.iter().filter_map(|row| row.slot_id).collect();
    let publications = r.studio().publications_of(&slots).await?;
    let (_, measurements) = r.studio().slots_evidence(&slots).await?;
    let mut out = Vec::with_capacity(ideas.len());
    for idea in ideas {
        let mut t = Trace {
            stage: if idea.status == IdeaStatus::InProduction {
                "production"
            } else {
                "idea"
            },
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
    let min = min_hook_score(r).await?;
    Ok(IdeaOut::new(idea, trace, min))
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
    if let Some(s) = &idea.shoot {
        d.insert("shoot".into(), json!(s));
    }
    if let Some(m) = &idea.goal_metric {
        d.insert("metric".into(), json!(m));
    }
    if let Some(a) = idea.area_id {
        d.insert("project_id".into(), json!(a));
    }
    if let Some(h) = &idea.hook {
        d.insert("hook".into(), json!(h.text));
        if let Some(p) = &h.pattern {
            d.insert("hook_pattern".into(), json!(p));
        }
        if let Some(s) = &h.score {
            d.insert("hook_score".into(), json!(s.total));
        }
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
        &[crate::usecases::flow::Origin::idea(idea.id.0)],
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
    /// Its hook: the opening words or seconds (up to 300 characters).
    #[serde(default)]
    pub hook: Option<String>,
    /// The kind of opening the hook is, in your own words (question, bold claim, …).
    #[serde(default)]
    pub hook_pattern: Option<String>,
    /// The Istanbul day it is planned to go out on.
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub day: Option<Date>,
    /// What the owner has to shoot or upload for it (up to 500 characters).
    #[serde(default)]
    pub shoot: Option<String>,
    /// What it is for: to introduce the business, to interest, or to sell.
    #[serde(default)]
    pub purpose: Option<IdeaPurpose>,
    /// The theme of its month.
    #[serde(default)]
    pub theme: Option<String>,
    /// The materials it is made from.
    #[serde(default)]
    pub material_ids: Vec<MaterialId>,
    /// The campaign it belongs to.
    #[serde(default)]
    pub campaign_id: Option<Uuid>,
    /// The series it is a part of.
    #[serde(default)]
    pub series_id: Option<Uuid>,
    /// The other openings weighed against the hook.
    #[serde(default)]
    pub hook_options: Vec<String>,
    /// What it rests on: a number measured, a question customers asked, a trend seen.
    #[serde(default)]
    pub basis: Option<String>,
}

/// How far ahead a day may be planned.
const MAX_PLAN_DAYS: i64 = 365;

/// A day an idea may be planned on: today or later, at most a year ahead.
fn plannable(day: Option<Date>, now: OffsetDateTime) -> Result<(), AppError> {
    let today = istanbul_day(now);
    match day {
        Some(d) if d < today => Err(invalid("day", "the day has passed")),
        Some(d) if d > today + Duration::days(MAX_PLAN_DAYS) => {
            Err(invalid("day", "at most a year ahead"))
        }
        _ => Ok(()),
    }
}

/// The materials an idea names, each once, all of them stored.
async fn named_materials(
    r: &mut dyn TenantRepos,
    ids: Vec<MaterialId>,
) -> Result<Vec<MaterialId>, AppError> {
    let mut out = Vec::new();
    for id in ids {
        if !out.contains(&id) {
            crate::usecases::studio::projects::material(r, id).await?;
            out.push(id);
        }
    }
    Ok(out)
}

/// How far apart two posts of the same file are planned by an agent, in days.
const SAME_FILE_DAYS: i64 = 21;

/// Whether an agent may plan an idea for `day` on `ids`, the first refusal naming its file: a
/// slide or a story drawn for a post is that post (its sources are the files), a file whose
/// analysis found it poor or that a person closed goes nowhere, and a file shown within
/// [`SAME_FILE_DAYS`] of the day, by a post or by another idea's plan, would be the same post
/// again. Stories are held against stories only, posts against posts: the story that sends people
/// to a post shows its photo. A person plans what they like. `idea` is the one being planned, when
/// it is stored.
async fn fresh_for(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    ids: &[MaterialId],
    day: Option<Date>,
    format: Option<PostFormat>,
    idea: Option<IdeaId>,
) -> Result<(), AppError> {
    if ids.is_empty() || crate::usecases::studio::library::person(ctx).is_some() {
        return Ok(());
    }
    let refuse = |reason: &str, message: &str, id: MaterialId, day: Option<Date>| {
        AppError::conflict_with(
            message,
            json!({"reason": reason, "material_id": id, "day": day.map(|d| d.to_string())}),
        )
    };
    let library = r.studio_materials().list_materials().await?;
    for m in library.iter().filter(|m| ids.contains(&m.id)) {
        if m.composition.is_some() {
            return Err(refuse(
                "material_is_a_post",
                "a slide drawn for an earlier post: name the photos it was drawn from",
                m.id,
                None,
            ));
        }
        if matches!(m.tags.quality, Some(Quality::NeedsCrop | Quality::Unusable))
            || m.share
                .as_ref()
                .is_some_and(|s| s.permission == SharePermission::NotShareable)
        {
            return Err(refuse(
                "material_not_publishable",
                "this file is not good enough or not allowed to go out: plan on another one or \
                 ask for a shoot",
                m.id,
                None,
            ));
        }
    }
    let Some(day) = day else {
        return Ok(());
    };
    let story = |f: Option<PostFormat>| f == Some(PostFormat::Story);
    let stories: std::collections::BTreeSet<_> = r
        .studio_posts()
        .list_posts()
        .await?
        .into_iter()
        .filter(|p| story(Some(p.format)))
        .map(|p| p.slot_id)
        .collect();
    let near = |other: Date| (other - day).whole_days().abs() < SAME_FILE_DAYS;
    let planned: Vec<_> = r
        .ideas()
        .list_ideas()
        .await?
        .into_iter()
        .filter(|o| {
            Some(o.id) != idea
                && story(o.format) == story(format)
                && !matches!(o.status, IdeaStatus::Parked | IdeaStatus::Rejected)
                && o.day.is_some_and(near)
        })
        .collect();
    let published: std::collections::BTreeSet<_> = r
        .studio()
        .list_publications()
        .await?
        .into_iter()
        .map(|p| p.piece_id)
        .collect();
    for id in ids {
        // A long video holds several posts: each may show another part of it.
        if r.studio_materials()
            .get_intelligence(*id)
            .await?
            .and_then(|row| row.intelligence.length_ms)
            .is_some_and(|ms| ms >= crate::ports::materials::LONG_VIDEO_MS)
        {
            continue;
        }
        let mut shown = planned
            .iter()
            .find(|o| o.material_ids.contains(id))
            .and_then(|o| o.day);
        // The file itself, and every slide drawn from it.
        for m in library.iter().filter(|m| {
            m.id == *id
                || m.composition
                    .as_ref()
                    .is_some_and(|c| c.sources.contains(id))
        }) {
            for u in r.studio_materials().uses_of(m.id).await? {
                if stories.contains(&u.slot_id) == story(format)
                    && let Some(slot) = r.studio().get_slot(u.slot_id).await?
                    && (slot.state != SlotState::Retired || published.contains(&u.piece_id))
                {
                    let on = istanbul_day(slot.scheduled_at);
                    if near(on) {
                        shown = Some(on);
                    }
                }
            }
        }
        if shown.is_some() {
            return Err(refuse(
                "material_used_near",
                "this file is shown by another post less than 21 days from this day: plan on \
                 another one, another day, or ask for a shoot",
                *id,
                shown,
            ));
        }
    }
    Ok(())
}

/// The most shoots an agent asks for in one week: a person of the business films them beside their
/// own work. One for every post of a usual week, since they are filmed together on one shoot day:
/// fewer left a day empty when no good file was there either.
const SHOOTS_PER_WEEK: usize = 3;

/// Whether the week of `idea` still has room for its shoot, for an agent: a plan nobody has the
/// hands for does not go out. A person asks for what they like.
async fn room_to_shoot(r: &mut dyn TenantRepos, ctx: &Ctx, idea: &Idea) -> Result<(), AppError> {
    let (true, Some(day)) = (idea.awaits_shoot(), idea.day) else {
        return Ok(());
    };
    if crate::usecases::studio::library::person(ctx).is_some() {
        return Ok(());
    }
    let monday = crate::usecases::studio::posts::monday(day);
    let asked = r
        .ideas()
        .list_ideas()
        .await?
        .into_iter()
        .filter(|o| {
            o.id != idea.id
                && o.awaits_shoot()
                && o.day
                    .is_some_and(|d| crate::usecases::studio::posts::monday(d) == monday)
        })
        .count();
    if asked < SHOOTS_PER_WEEK {
        return Ok(());
    }
    Err(AppError::conflict_with(
        "that week already has three shoots, and one person films them: plan this one from files \
         there are, or in another week",
        json!({"reason": "shoot_week_full", "week": monday.to_string(), "most": SHOOTS_PER_WEEK}),
    ))
}

/// Keeps the çekim listesi's request of `idea` as the idea says it now, in the caller's
/// transaction: open while the idea waits for its shoot, with its words and its week; done once
/// it has a material or its production is open; dismissed when it asks for nothing any more.
/// `id` is a new request's id. Nothing is asked while the ideas' line to the library is off the
/// map.
async fn sync_shoot(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    idea: &Idea,
    id: ShootRequestId,
) -> Result<(), AppError> {
    let key = idea_request_key(idea.id);
    let current = r
        .studio_materials()
        .list_shoot_requests()
        .await?
        .into_iter()
        .find(|q| q.key == key);
    if let (true, Some(text)) = (idea.awaits_shoot(), &idea.shoot) {
        if !crate::usecases::flow::hears(
            r.workspace().module_registry().await?.as_ref(),
            crate::usecases::modules::MATERIALS,
            crate::usecases::flow::kind::IDEA,
        )? {
            return Ok(());
        }
        let day = idea.day.unwrap_or_else(|| istanbul_day(ctx.now));
        let week_start = day - Duration::days(i64::from(day.weekday().number_days_from_monday()));
        let known = current.is_some();
        if current.as_ref().is_some_and(|q| {
            q.status == ShootStatus::Open && q.text == *text && q.week_start == week_start
        }) {
            return Ok(());
        }
        let request = ShootRequest {
            id: current.as_ref().map_or(id, |q| q.id),
            workspace_id: ctx.workspace_id,
            key,
            reason: ShootReason::Idea { idea_id: idea.id },
            text: text.clone(),
            week_start,
            status: ShootStatus::Open,
            created_by: current
                .as_ref()
                .map_or_else(|| ctx.actor.clone(), |q| q.created_by.clone()),
            created_at: current.as_ref().map_or(ctx.now, |q| q.created_at),
            resolved_by: None,
            resolved_at: None,
            // A filming day chosen for another day of the idea may come too late for this one.
            plan: current
                .map(|q| q.plan)
                .unwrap_or_default()
                .fitting(day - Duration::days(IDEA_SHOOT_DAYS)),
        };
        request
            .validate()
            .map_err(|_| invalid("shoot", "1 to 500 characters, no control characters"))?;
        if known {
            r.studio_materials()
                .update_shoot_request(request.clone())
                .await?;
        } else {
            r.studio_materials()
                .insert_shoot_request(request.clone())
                .await?;
        }
        r.ledger()
            .append(ledger_entry(
                ctx,
                "studio.shoot.requested",
                "studio_shoot_request",
                request.id,
                json!({"reason": "idea", "idea_id": idea.id, "week_start": week_start.to_string()}),
            )?)
            .await?;
        return Ok(());
    }
    let Some(q) = current.filter(|q| q.status == ShootStatus::Open) else {
        return Ok(());
    };
    let made = !idea.material_ids.is_empty() || idea.status == IdeaStatus::InProduction;
    let request = ShootRequest {
        status: if made {
            ShootStatus::Done
        } else {
            ShootStatus::Dismissed
        },
        resolved_by: Some(ctx.actor.clone()),
        resolved_at: Some(ctx.now),
        ..q
    };
    r.studio_materials()
        .update_shoot_request(request.clone())
        .await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.shoot.resolved",
            "studio_shoot_request",
            request.id,
            json!({"status": request.status.key(), "system": true}),
        )?)
        .await?;
    Ok(())
}

/// Material `m`, uploaded for idea `id`'s shoot, got its share: the idea is made from it, in the
/// caller's transaction. Nothing for an idea already in production or put aside.
pub(crate) async fn material_arrived(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: IdeaId,
    m: MaterialId,
) -> Result<(), AppError> {
    let Some(mut idea) = r.ideas().get_idea(id).await? else {
        return Ok(());
    };
    if !idea.is_open()
        || idea.material_ids.contains(&m)
        || idea.material_ids.len() >= jt_studio::MAX_IDEA_MATERIALS
    {
        return Ok(());
    }
    let mut materials = idea.material_ids.clone();
    materials.push(m);
    idea.plan(idea.day, idea.shoot.clone(), materials, ctx.now)
        .map_err(refused)?;
    r.ideas().update_idea(&idea).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.material_arrived",
            "idea",
            idea.id,
            json!({"material_id": m}),
        )?)
        .await?;
    Ok(())
}

/// The owner will not shoot for idea `id` (its request was dismissed): the idea is put aside, in
/// the caller's transaction, and its day is free.
pub(crate) async fn shoot_dismissed(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: IdeaId,
) -> Result<(), AppError> {
    let Some(mut idea) = r.ideas().get_idea(id).await? else {
        return Ok(());
    };
    if !idea.awaits_shoot() {
        return Ok(());
    }
    let from = idea.status;
    idea.decide(
        IdeaStatus::Parked,
        Some("It will not be filmed".into()),
        ctx.now,
    )
    .map_err(refused)?;
    r.ideas().update_idea(&idea).await?;
    put_record(r, ctx, &idea).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.decided",
            "idea",
            idea.id,
            json!({"from": from.key(), "to": idea.status.key(), "reason": idea.reason}),
        )?)
        .await?;
    Ok(())
}

/// Reads an explicit null apart from a field left out.
pub(crate) fn nullable_day<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<Date>>, D::Error> {
    jt_studio::time_compat::date_option::deserialize(d).map(Some)
}

/// As [`nullable_day`], for text.
fn nullable_text<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

/// What a plan changes; a field left out stays as it is.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanFields {
    /// The Istanbul day it goes out on; null takes it off the calendar.
    #[serde(default, deserialize_with = "nullable_day")]
    pub day: Option<Option<Date>>,
    /// What the owner has to shoot or upload for it; null: nothing.
    #[serde(default, deserialize_with = "nullable_text")]
    pub shoot: Option<Option<String>>,
    /// What it is for: to introduce the business, to interest, or to sell.
    #[serde(default)]
    pub purpose: Option<IdeaPurpose>,
    /// The theme of its month.
    #[serde(default)]
    pub theme: Option<String>,
    /// The materials it is made from, all of them.
    #[serde(default)]
    pub material_ids: Option<Vec<MaterialId>>,
    /// The campaign it belongs to.
    #[serde(default)]
    pub campaign_id: Option<Uuid>,
    /// The series it is a part of.
    #[serde(default)]
    pub series_id: Option<Uuid>,
}

/// [`PlanFields`] with the idea it plans.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanInput {
    pub idea_id: IdeaId,
    #[serde(default, deserialize_with = "nullable_day")]
    pub day: Option<Option<Date>>,
    #[serde(default, deserialize_with = "nullable_text")]
    pub shoot: Option<Option<String>>,
    #[serde(default)]
    pub purpose: Option<IdeaPurpose>,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub material_ids: Option<Vec<MaterialId>>,
    /// The campaign it belongs to.
    #[serde(default)]
    pub campaign_id: Option<Uuid>,
    /// The series it is a part of.
    #[serde(default)]
    pub series_id: Option<Uuid>,
}

impl PlanFields {
    pub fn of(self, idea_id: Uuid) -> PlanInput {
        PlanInput {
            idea_id: IdeaId(idea_id),
            day: self.day,
            shoot: self.shoot,
            purpose: self.purpose,
            theme: self.theme,
            material_ids: self.material_ids,
            campaign_id: self.campaign_id,
            series_id: self.series_id,
        }
    }
}

/// Plans an idea: its day, what has to be shot for it, the materials it is made from. An idea in
/// production only moves its day, and its production is told the new one.
pub async fn plan(d: &Deps, ctx: &Ctx, i: PlanInput) -> Result<IdeaOut, AppError> {
    ctx.require_any(READ)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    r.studio_control().lock_control().await?;
    let mut idea = r
        .ideas()
        .get_idea(i.idea_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such idea"))?;
    let from = idea.day;
    let day = i.day.unwrap_or(from);
    if day != from {
        plannable(day, ctx.now)?;
    }
    let shoot = i.shoot.map_or_else(|| idea.shoot.clone(), clean);
    let materials = match i.material_ids {
        Some(ids) => {
            let ids = named_materials(r.as_mut(), ids).await?;
            fresh_for(r.as_mut(), ctx, &ids, day, idea.format, Some(idea.id)).await?;
            ids
        }
        None => idea.material_ids.clone(),
    };
    let asked = idea.awaits_shoot() && idea.day == day;
    idea.purpose = i.purpose.or(idea.purpose);
    idea.theme = clean(i.theme).or(idea.theme);
    belongs_ok(r.as_mut(), i.campaign_id, i.series_id).await?;
    idea.campaign_id = i.campaign_id.or(idea.campaign_id);
    idea.series_id = i.series_id.or(idea.series_id);
    idea.plan(day, shoot, materials, ctx.now).map_err(refused)?;
    if !asked {
        room_to_shoot(r.as_mut(), ctx, &idea).await?;
    }
    r.ideas().update_idea(&idea).await?;
    sync_shoot(r.as_mut(), ctx, &idea, ShootRequestId(d.ids.uuid())).await?;
    if day != from
        && let Some(area) = idea.area_id
        && let Some(mut p) = r.studio_projects().get_project(area).await?
    {
        p.hints.publish_day = day;
        crate::usecases::studio::projects::save(r.as_mut(), ctx, p, "content.area.day_moved")
            .await?;
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.planned",
            "idea",
            idea.id,
            json!({
                "from": from.map(|d| d.to_string()),
                "day": idea.day.map(|d| d.to_string()),
                "shoot": idea.shoot.is_some(),
                "purpose": idea.purpose,
                "theme": idea.theme,
                "material_ids": idea.material_ids,
            }),
        )?)
        .await?;
    let out = out_of(d, r.as_mut(), ctx, idea).await?;
    r.commit().await?;
    Ok(out)
}

/// The planned post made from the idea of production `area` was moved to `day`: the idea's day
/// goes with it, in the caller's transaction.
pub(crate) async fn moved_with_its_post(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    area: Uuid,
    day: Date,
) -> Result<(), AppError> {
    let ideas = r.ideas().list_ideas().await?;
    let Some(mut idea) = ideas.into_iter().find(|i| i.area_id == Some(area)) else {
        return Ok(());
    };
    let from = idea.day;
    let (shoot, materials) = (idea.shoot.clone(), idea.material_ids.clone());
    idea.plan(Some(day), shoot, materials, ctx.now)
        .map_err(refused)?;
    r.ideas().update_idea(&idea).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.planned",
            "idea",
            idea.id,
            json!({"from": from.map(|d| d.to_string()), "day": day.to_string()}),
        )?)
        .await?;
    Ok(())
}

/// The campaign and the series an idea names are on the board and open.
async fn belongs_ok(
    r: &mut dyn TenantRepos,
    campaign: Option<Uuid>,
    series: Option<Uuid>,
) -> Result<(), AppError> {
    use super::board::named;
    named(r, "campaign_id", BoardKind::Campaign, campaign).await?;
    named(r, "series_id", BoardKind::Series, series).await
}

/// An agent's idea rests on something it can name, and its opening was chosen among at least two:
/// `VALIDATION` `basis_missing` or `hook_options_missing`. A story opens with its picture, and a
/// person writes what they like.
fn thought_through(idea: &Idea) -> Result<(), AppError> {
    if !matches!(idea.created_by, IdeaAuthor::Agent { .. }) {
        return Ok(());
    }
    if idea.basis.is_none() && idea.sources.is_empty() {
        return Err(AppError::validation(
            "say in basis what the idea rests on: a number that was measured here, a question \
             customers asked, a trend you saw; or name its records in sources",
            json!({"field": "basis", "reason": "basis_missing"}),
        ));
    }
    let openings: std::collections::BTreeSet<String> = idea
        .hook
        .iter()
        .map(|h| &h.text)
        .chain(&idea.hook_options)
        .map(|h| jt_studio::fold(h))
        .collect();
    if idea.format != Some(PostFormat::Story) && openings.len() < 2 {
        return Err(AppError::validation(
            "write at least two different openings: the best one in hook, the others in \
             hook_options",
            json!({"field": "hook_options", "reason": "hook_options_missing"}),
        ));
    }
    Ok(())
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Writes a new idea down (status `new`).
pub async fn propose(d: &Deps, ctx: &Ctx, i: ProposeInput) -> Result<IdeaOut, AppError> {
    ctx.require_any(READ)?;
    plannable(i.day, ctx.now)?;
    let mut idea = Idea {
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
        hook: clean(i.hook).map(|text| IdeaHook {
            text,
            pattern: clean(i.hook_pattern.map(|p| jt_studio::fold(&p))),
            score: None,
        }),
        day: i.day,
        shoot: clean(i.shoot),
        purpose: i.purpose,
        theme: clean(i.theme),
        material_ids: i.material_ids,
        campaign_id: i.campaign_id,
        series_id: i.series_id,
        hook_options: i
            .hook_options
            .into_iter()
            .filter_map(|h| clean(Some(h)))
            .collect(),
        basis: clean(i.basis),
        status: IdeaStatus::New,
        reason: None,
        area_id: None,
        created_by: author(ctx),
        revision: 1,
        created_at: ctx.now,
        updated_at: ctx.now,
    };
    idea.validate().map_err(refused)?;
    thought_through(&idea)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    belongs_ok(r.as_mut(), idea.campaign_id, idea.series_id).await?;
    topic_ok(r.as_mut(), idea.hypothesis_id).await?;
    idea.material_ids = named_materials(r.as_mut(), std::mem::take(&mut idea.material_ids)).await?;
    fresh_for(
        r.as_mut(),
        ctx,
        &idea.material_ids,
        idea.day,
        idea.format,
        None,
    )
    .await?;
    room_to_shoot(r.as_mut(), ctx, &idea).await?;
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
    sync_shoot(r.as_mut(), ctx, &idea, ShootRequestId(d.ids.uuid())).await?;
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
    /// The previous page's `next_after`, with the same statuses.
    #[serde(default)]
    pub after: Option<Uuid>,
}

/// A page of the ideas, newest first, each with its trace. A page starts after an idea's place in
/// time, so one written or decided on in between repeats and hides none.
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
    let place = |idea: &Idea| (idea.created_at, idea.id);
    let after = match i.after {
        Some(id) => Some(
            all.iter()
                .find(|idea| idea.id.0 == id)
                .map(place)
                .ok_or_else(|| invalid("after", "after is the previous page's next_after"))?,
        ),
        None => None,
    };
    let fits: Vec<Idea> = all
        .into_iter()
        .filter(|idea| i.status.is_empty() || i.status.contains(&idea.status))
        .collect();
    let total = fits.len();
    let mut rest = fits
        .into_iter()
        .filter(|idea| after.is_none_or(|last| place(idea) < last));
    let ideas: Vec<Idea> = rest.by_ref().take(limit).collect();
    let next_after = rest.next().and(ideas.last()).map(|idea| idea.id);
    let traces = traces(d, r.as_mut(), ctx, &ideas).await?;
    let min = min_hook_score(r.as_mut()).await?;
    Ok(IdeasOut {
        ideas: ideas
            .into_iter()
            .zip(traces)
            .map(|(mut idea, trace)| {
                // Weighed once, when the hook was chosen: `ideas.get` has them.
                idea.hook_options.clear();
                idea.sources.clear();
                IdeaOut::new(idea, trace, min)
            })
            .collect(),
        counts,
        total,
        next_after,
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
    sync_shoot(r.as_mut(), ctx, &idea, ShootRequestId(d.ids.uuid())).await?;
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

/// The goal sentence of a production opened from `idea`: its title and angle.
pub(crate) fn goal_of(idea: &Idea) -> String {
    let goal = if idea.angle.is_empty() {
        idea.title.clone()
    } else {
        format!("{}: {}", idea.title, idea.angle)
    };
    goal.chars()
        .take(crate::ports::production_projects::MAX_GOAL_CHARS)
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
    // Without the content module there is no production to open here: the idea is made elsewhere,
    // and its record tells whoever makes it that it began.
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        if !crate::usecases::modules::installed(r.as_mut(), crate::usecases::modules::CONTENT)
            .await?
        {
            let mut idea = r
                .ideas()
                .get_idea(i.idea_id)
                .await?
                .ok_or_else(|| AppError::not_found("no such idea"))?;
            hook_gate(r.as_mut(), &idea).await?;
            idea.started_elsewhere(ctx.now).map_err(refused)?;
            r.ideas().update_idea(&idea).await?;
            put_record(r.as_mut(), ctx, &idea).await?;
            r.ledger()
                .append(ledger_entry(
                    ctx,
                    "ideas.started_elsewhere",
                    "idea",
                    idea.id,
                    json!({}),
                )?)
                .await?;
            r.commit().await?;
            return get(d, ctx, idea.id.0).await;
        }
    }
    let brief = goal_of(&idea);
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
            // The materials it was planned with, unless the caller names others.
            material_ids: if i.material_ids.is_empty() {
                idea.material_ids.clone()
            } else {
                i.material_ids
            },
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
            hook_gate(r, &idea).await?;
            idea.started(area.id, ctx.now).map_err(refused)?;
            r.ideas().update_idea(&idea).await?;
            sync_shoot(r, ctx, &idea, ShootRequestId(id.0)).await?;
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
                hook: None,
                day: None,
                shoot: None,
                purpose: None,
                theme: None,
                campaign_id: None,
                series_id: None,
                hook_options: Vec::new(),
                basis: None,
                material_ids: Vec::new(),
                status: IdeaStatus::New,
                reason: None,
                area_id: None,
                created_by: author(ctx),
                revision: 1,
                created_at: ctx.now,
                updated_at: ctx.now,
            };
            if idea.title.trim().is_empty() {
                idea.title = "Content".into();
            }
            idea.started(area.id, ctx.now).map_err(refused)?;
            idea.revision = 1;
            r.ideas().insert_idea(&idea).await?;
            idea
        }
    };
    // What a record brought is on its topic already: told again as a new idea, a module that
    // makes posts from ideas would make it again, for ever.
    if idea_id.is_some() || !crate::usecases::intake::opened(area) {
        put_record(r, ctx, &idea).await?;
    }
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

/// The key of the ideas module's rule: the lowest score a hook needs before a production is
/// opened from its idea.
pub const MIN_HOOK_SCORE: &str = "min_hook_score";

/// The workspace's lowest hook score, when it set one.
async fn min_hook_score(r: &mut dyn TenantRepos) -> Result<Option<u8>, AppError> {
    Ok(crate::usecases::modules::load(r)
        .await?
        .modules
        .iter()
        .find(|m| m.blueprint.id == crate::usecases::modules::IDEAS)
        .and_then(|m| m.config.rules.get(MIN_HOOK_SCORE))
        .and_then(|v| u8::try_from(*v).ok()))
}

/// Why `idea`'s hook does not pass the lowest score `min`; `None` when it does or no rule is set.
fn hook_refusal(idea: &Idea, min: Option<u8>) -> Option<&'static str> {
    match (min, idea.hook_score()) {
        (None, _) => None,
        (Some(min), Some(score)) if score >= min => None,
        (Some(_), Some(_)) => Some("hook_score_below_minimum"),
        (Some(_), None) => Some("hook_score_missing"),
    }
}

/// The workspace's hook rule applied to `idea`: nothing when no rule is set.
pub(crate) async fn hook_gate(r: &mut dyn TenantRepos, idea: &Idea) -> Result<(), AppError> {
    let min = min_hook_score(r).await?;
    let Some(reason) = hook_refusal(idea, min) else {
        return Ok(());
    };
    match idea.hook_score() {
        Some(score) => Err(AppError::conflict_with(
            "the idea's hook scores below the workspace's minimum: rewrite and score it again",
            json!({"reason": reason, "min_score": min, "score": score}),
        )),
        None => Err(AppError::conflict_with(
            "the idea's hook is not scored: score it before production",
            json!({"reason": reason, "min_score": min}),
        )),
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookScoreInput {
    pub idea_id: IdeaId,
    /// The hook's words; left out, the idea's hook stays as it is.
    #[serde(default)]
    pub hook: Option<String>,
    /// The kind of opening it is, in your own words.
    #[serde(default)]
    pub pattern: Option<String>,
    /// The score out of 100; left out, only the words and the pattern are written.
    #[serde(default)]
    pub total: Option<u8>,
    /// The score split by your own criteria, each out of 100 (up to 10).
    #[serde(default)]
    pub criteria: BTreeMap<String, u8>,
    /// Why (up to 300 characters).
    #[serde(default)]
    pub note: Option<String>,
}

/// The ideas planned ahead whose hook nobody scored, the soonest first: what [`hook_score`] is
/// asked of an agent other than its writer for. None while a single agent works.
pub(crate) async fn unscored(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Vec<IdeaId>, AppError> {
    if !super::results::reviews::others_work(r, ctx).await? {
        return Ok(Vec::new());
    }
    let today = istanbul_day(ctx.now);
    let mut out: Vec<(Date, IdeaId)> = r
        .ideas()
        .list_ideas()
        .await?
        .into_iter()
        .filter(|i| {
            i.is_open()
                && i.hook.as_ref().is_some_and(|h| h.score.is_none())
                && !wrote(&i.created_by, ctx)
        })
        .filter_map(|i| i.day.filter(|d| *d >= today).map(|d| (d, i.id)))
        .collect();
    out.sort();
    Ok(out.into_iter().map(|(_, id)| id).collect())
}

/// Whether the caller's agent connection wrote it.
fn wrote(by: &IdeaAuthor, ctx: &Ctx) -> bool {
    matches!(by, IdeaAuthor::Agent { connection_id, .. } if Some(*connection_id) == ctx.agent_connection_id)
}

/// Writes an idea's hook and its score. New words drop the score the old ones had. An agent does
/// not judge the hook of its own idea while another agent works here (`own_hook`).
pub async fn hook_score(d: &Deps, ctx: &Ctx, i: HookScoreInput) -> Result<IdeaOut, AppError> {
    ctx.require_any(READ)?;
    if i.total.is_none() && (!i.criteria.is_empty() || i.note.is_some()) {
        return Err(invalid("total", "criteria and note come with a total"));
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let mut idea = r
        .ideas()
        .get_idea(i.idea_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such idea"))?;
    if i.total.is_some()
        && wrote(&idea.created_by, ctx)
        && super::results::reviews::others_work(r.as_mut(), ctx).await?
    {
        return Err(AppError::conflict_with(
            "the idea is yours: another agent scores its hook",
            json!({"reason": "own_hook"}),
        ));
    }
    let score = i.total.map(|total| HookScore {
        total,
        criteria: i
            .criteria
            .into_iter()
            .map(|(k, v)| (jt_studio::fold(&k), v))
            .filter(|(k, _)| !k.is_empty())
            .collect(),
        note: clean(i.note),
        by: author(ctx),
        at: ctx.now,
    });
    idea.set_hook(clean(i.hook), i.pattern, score, ctx.now)
        .map_err(refused)?;
    r.ideas().update_idea(&idea).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.hook_scored",
            "idea",
            idea.id,
            json!({
                "score": idea.hook_score(),
                "pattern": idea.hook.as_ref().and_then(|h| h.pattern.clone()),
            }),
        )?)
        .await?;
    let out = out_of(d, r.as_mut(), ctx, idea).await?;
    r.commit().await?;
    Ok(out)
}

/// One hook of the library.
#[derive(Clone, Debug, Serialize)]
pub struct HookOut {
    pub idea_id: IdeaId,
    pub title: String,
    #[serde(flatten)]
    pub hook: IdeaHook,
    pub status: IdeaStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<PostFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The furthest point its idea reached (idea, production, posted, measured).
    pub stage: &'static str,
    /// The latest measured numbers of its posts, summed; empty until one is measured.
    pub measured: BTreeMap<String, i64>,
}

/// What the hooks of one pattern came to.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PatternOut {
    pub hooks: usize,
    pub scored: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_score: Option<u8>,
    /// How many of them have measured posts.
    pub measured: usize,
    /// The average of each measured number over those.
    pub average_measured: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HooksOut {
    /// The lowest score a hook needs before production, when the workspace set one.
    pub min_score: Option<u8>,
    pub hooks: Vec<HookOut>,
    /// Per pattern (`-` for hooks without one).
    pub patterns: BTreeMap<String, PatternOut>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HooksInput {
    /// Only hooks of this pattern.
    #[serde(default)]
    pub pattern: Option<String>,
    /// The most hooks, newest first: 1 to 200, 100 when left out.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// The latest measurement of each post of a trace, summed per number.
pub(crate) fn measured_of(t: &Trace) -> BTreeMap<String, i64> {
    let mut latest: BTreeMap<&str, &ResultTrace> = BTreeMap::new();
    for res in &t.results {
        match latest.get(res.row_id.as_str()) {
            Some(old) if old.measured_at >= res.measured_at => {}
            _ => {
                latest.insert(&res.row_id, res);
            }
        }
    }
    let mut out = BTreeMap::new();
    for res in latest.values() {
        for (k, v) in &res.metrics {
            if let Some(v) = v {
                *out.entry(k.clone()).or_insert(0) += *v;
            }
        }
    }
    out
}

/// The hook library: every idea's hook, its pattern and score, and what its posts measured;
/// then the same per pattern, so the next hook is written from what worked here.
pub async fn hooks(d: &Deps, ctx: &Ctx, i: HooksInput) -> Result<HooksOut, AppError> {
    ctx.require_any(READ)?;
    let limit = i.limit.unwrap_or(100);
    if !(1..=MAX_IDEAS_PAGE).contains(&limit) {
        return Err(invalid("limit", "limit is 1 to 200"));
    }
    let pattern = clean(i.pattern.map(|p| jt_studio::fold(&p)));
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let min_score = min_hook_score(r.as_mut()).await?;
    let ideas: Vec<Idea> = r
        .ideas()
        .list_ideas()
        .await?
        .into_iter()
        .filter(|idea| {
            idea.hook
                .as_ref()
                .is_some_and(|h| pattern.is_none() || h.pattern == pattern)
        })
        .take(limit)
        .collect();
    let traces = traces(d, r.as_mut(), ctx, &ideas).await?;
    let mut hooks = Vec::with_capacity(ideas.len());
    let mut patterns: BTreeMap<String, PatternOut> = BTreeMap::new();
    let mut score_sums: BTreeMap<String, u32> = BTreeMap::new();
    for (idea, trace) in ideas.into_iter().zip(traces) {
        let Some(hook) = idea.hook.clone() else {
            continue;
        };
        let measured = measured_of(&trace);
        let key = hook.pattern.clone().unwrap_or_else(|| "-".into());
        let p = patterns.entry(key.clone()).or_default();
        p.hooks += 1;
        if let Some(s) = &hook.score {
            p.scored += 1;
            *score_sums.entry(key).or_default() += u32::from(s.total);
        }
        if !measured.is_empty() {
            p.measured += 1;
            for (k, v) in &measured {
                *p.average_measured.entry(k.clone()).or_insert(0) += *v;
            }
        }
        hooks.push(HookOut {
            idea_id: idea.id,
            title: idea.title,
            hook,
            status: idea.status,
            format: idea.format,
            channel: idea.channel,
            stage: trace.stage,
            measured,
        });
    }
    for (key, p) in &mut patterns {
        if p.scored > 0 {
            let avg = score_sums.get(key).copied().unwrap_or(0) / p.scored as u32;
            p.average_score = u8::try_from(avg).ok();
        }
        if p.measured > 0 {
            for v in p.average_measured.values_mut() {
                *v /= p.measured as i64;
            }
        }
    }
    Ok(HooksOut {
        min_score,
        hooks,
        patterns,
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookRuleInput {
    /// The lowest score (0 to 100) a hook needs before a production is opened from its idea;
    /// null takes the rule off.
    pub min_score: Option<u8>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HookRuleOut {
    pub min_score: Option<u8>,
}

/// Sets or takes off the workspace's lowest hook score.
pub async fn hook_rule_set(d: &Deps, ctx: &Ctx, i: HookRuleInput) -> Result<HookRuleOut, AppError> {
    ctx.require(Permission::ContentManage)?;
    if i.min_score.is_some_and(|s| s > jt_studio::MAX_HOOK_SCORE) {
        return Err(invalid("min_score", "min_score is 0 to 100"));
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    r.workspace().lock().await?;
    let mut reg = crate::usecases::modules::load(r.as_mut()).await?;
    let m = reg
        .modules
        .iter_mut()
        .find(|m| m.blueprint.id == crate::usecases::modules::IDEAS && m.installed)
        .ok_or_else(|| AppError::not_found("module is not installed"))?;
    let old = m.config.rules.get(MIN_HOOK_SCORE).copied();
    let new = i.min_score.map(i64::from);
    if old != new {
        match new {
            Some(v) => m.config.rules.insert(MIN_HOOK_SCORE.into(), v),
            None => m.config.rules.remove(MIN_HOOK_SCORE),
        };
        m.revision += 1;
        crate::usecases::modules::save(
            r.as_mut(),
            ctx,
            &reg,
            "modules.configured",
            crate::usecases::modules::IDEAS,
        )
        .await?;
        r.commit().await?;
    }
    Ok(HookRuleOut {
        min_score: i.min_score,
    })
}

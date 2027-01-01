//! The çekim listesi (spec §4.6, D11): what to shoot or upload. The planner's requests close
//! themselves; an agent or a person adds requests of its own and resolves them.
use super::{conflict, invalid, is_agent, open, refused};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::materials::{ShootReason, ShootRequest, ShootRequestId, ShootStatus},
    usecases::{
        Deps, ledger_entry,
        materials::files::{decode, encode, key},
    },
};
use jt_studio::{IDEA_SHOOT_DAYS, IdeaStatus, ShootPerson, istanbul_day};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Date, Duration};

/// Which requests `studio.shoot_list` answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShootFilter {
    #[default]
    Open,
    Done,
    Dismissed,
    All,
}

/// `studio.shoot_list`'s filter.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShootQuery {
    #[serde(default)]
    pub status: ShootFilter,
}

/// `studio.shoot_request`'s input.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShootRequestInput {
    pub request_key: String,
    /// What to shoot or upload, for the owner (Turkish).
    pub text: String,
    /// The Monday of the week it is for; this Istanbul week when absent.
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub week_start: Option<Date>,
}

/// A request with what follows from its idea and its plan.
#[derive(Clone, Debug, Serialize)]
pub struct ShootRow {
    #[serde(flatten)]
    pub request: ShootRequest,
    /// The last Istanbul day it can be filmed: the chosen day, else what its post leaves time
    /// for; absent when nothing waits for it on a day.
    #[serde(with = "jt_studio::time_compat::date_option")]
    pub by: Option<Date>,
    /// Who films it: named for it, or whoever films for the business.
    pub person: Option<ShootPerson>,
}

impl std::ops::Deref for ShootRow {
    type Target = ShootRequest;
    fn deref(&self) -> &ShootRequest {
        &self.request
    }
}

/// `studio.shoot_plan`'s input: who films, and on which day.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShootPlanInput {
    /// The open requests it is about; all of them when left out.
    #[serde(default)]
    pub request_ids: Vec<ShootRequestId>,
    /// The one day they are filmed on; null takes the day back.
    #[serde(default, deserialize_with = "crate::usecases::ideas::nullable_day")]
    pub day: Option<Option<Date>>,
    /// Who films; null: whoever films for the business.
    #[serde(default, deserialize_with = "nullable_person")]
    pub person: Option<Option<ShootPerson>>,
    /// `person` also films whatever is asked for later.
    #[serde(default)]
    pub from_now_on: bool,
}

fn nullable_person<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<ShootPerson>>, D::Error> {
    Option::<ShootPerson>::deserialize(d).map(Some)
}

/// How a request ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShootResolution {
    Done,
    Dismissed,
}

/// `studio.shoot_resolve`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShootResolveInput {
    pub request_id: ShootRequestId,
    pub status: ShootResolution,
}

/// What `studio.shoot_request`'s request key keeps (D40): the request's id, never its text. A
/// replay reads the request as it is now.
#[derive(Serialize, Deserialize)]
struct ShootReceipt {
    shoot_request_id: ShootRequestId,
}

/// The Istanbul Monday of `day`'s week.
fn monday(day: Date) -> Date {
    day - Duration::days(i64::from(day.weekday().number_days_from_monday()))
}

/// The çekim listesi: open requests unless `status` says otherwise, newest week first.
pub async fn shoot_list(d: &Deps, ctx: &Ctx, q: ShootQuery) -> Result<Vec<ShootRow>, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.shoot_list",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let shown = r
        .studio_materials()
        .list_shoot_requests()
        .await?
        .into_iter()
        .filter(|s| match q.status {
            ShootFilter::Open => s.status == ShootStatus::Open,
            ShootFilter::Done => s.status == ShootStatus::Done,
            ShootFilter::Dismissed => s.status == ShootStatus::Dismissed,
            ShootFilter::All => true,
        })
        .collect();
    rows(r.as_mut(), shown).await
}

/// `requests` with their last day and who films them.
async fn rows(
    r: &mut dyn crate::ports::TenantRepos,
    requests: Vec<ShootRequest>,
) -> Result<Vec<ShootRow>, AppError> {
    let shooter = r.studio_control().read_control().await?.shooter;
    let mut out = Vec::with_capacity(requests.len());
    for request in requests {
        let idea = match &request.reason {
            ShootReason::Idea { idea_id } if request.status == ShootStatus::Open => {
                r.ideas().get_idea(*idea_id).await?
            }
            _ => None,
        };
        out.push(ShootRow {
            by: last_day(&request, idea.as_ref()),
            person: request.plan.person.clone().or_else(|| shooter.clone()),
            request,
        });
    }
    Ok(out)
}

/// The last day `request` can be filmed on; `idea` is the one it is asked for.
pub(crate) fn last_day(request: &ShootRequest, idea: Option<&jt_studio::Idea>) -> Option<Date> {
    request.plan.day.or_else(|| {
        idea.and_then(|i| i.day)
            .map(|day| day - Duration::days(IDEA_SHOOT_DAYS))
    })
}

/// What still has to be filmed, each with its last day and who films it: the open requests whose
/// idea was not put aside meanwhile.
pub(crate) async fn to_film(
    r: &mut dyn crate::ports::TenantRepos,
) -> Result<Vec<(ShootRow, Option<jt_studio::Idea>)>, AppError> {
    let shooter = r.studio_control().read_control().await?.shooter;
    let mut out = Vec::new();
    for request in r.studio_materials().list_shoot_requests().await? {
        if request.status != ShootStatus::Open {
            continue;
        }
        let idea = match &request.reason {
            ShootReason::Idea { idea_id } => r.ideas().get_idea(*idea_id).await?,
            _ => None,
        };
        if idea
            .as_ref()
            .is_some_and(|i| matches!(i.status, IdeaStatus::Parked | IdeaStatus::Rejected))
        {
            continue;
        }
        out.push((
            ShootRow {
                by: last_day(&request, idea.as_ref()),
                person: request.plan.person.clone().or_else(|| shooter.clone()),
                request,
            },
            idea,
        ));
    }
    Ok(out)
}

/// `studio.shoot_plan`: names who films and gathers requests on one filming day. The last day a
/// request's own post leaves is kept: a later day is `CONFLICT` `day_too_late`, naming it. An
/// agent names an address only when it is a team member's or the one a person already gave
/// (`email_needs_person`): reminders are sent there.
pub async fn shoot_plan(d: &Deps, ctx: &Ctx, i: ShootPlanInput) -> Result<Vec<ShootRow>, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.shoot_plan",
    ))?;
    if i.request_ids.len() > 200 {
        return Err(refused("request_ids", "too_many", "at most 200 requests"));
    }
    let today = istanbul_day(ctx.now);
    if i.day.flatten().is_some_and(|day| day < today) {
        return Err(refused("day", "past", "a day that is still to come"));
    }
    let mut person = i.person;
    if let Some(Some(p)) = &mut person {
        p.name = p.name.trim().to_owned();
        p.email = match p.email.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(raw) => Some(
                jt_tenancy::Email::parse(raw)
                    .map_err(|_| refused("person", "email", "not an email address"))?
                    .as_str()
                    .to_owned(),
            ),
        };
    }
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let control = r.studio_control().lock_control().await?;
    if is_agent(ctx)
        && let Some(Some(ShootPerson {
            email: Some(email), ..
        })) = &person
    {
        let known = control.shooter.as_ref().and_then(|p| p.email.as_ref()) == Some(email)
            || r.memberships()
                .list()
                .await?
                .iter()
                .any(|m| m.email.as_str() == email);
        if !known {
            return Err(conflict("email_needs_person"));
        }
    }
    let wanted: std::collections::BTreeSet<_> = i.request_ids.iter().copied().collect();
    let mut planned = Vec::new();
    for (row, idea) in to_film(r.as_mut()).await? {
        if !wanted.is_empty() && !wanted.contains(&row.request.id) {
            continue;
        }
        let mut request = row.request;
        if let Some(day) = i.day {
            let last = idea
                .as_ref()
                .and_then(|i| i.day)
                .map(|day| day - Duration::days(IDEA_SHOOT_DAYS));
            if let (Some(day), Some(last)) = (day, last)
                && day > last
            {
                // Asked for by name: said. Gathered with the rest: left on its own day.
                if wanted.is_empty() {
                    continue;
                }
                return Err(AppError {
                    code: crate::error::ErrorCode::Conflict,
                    message: "one of them has to be filmed earlier".into(),
                    details: json!({"reason": "day_too_late", "request_id": request.id,
                        "by": last.to_string()}),
                });
            }
            request.plan.day = day;
        }
        if let Some(p) = &person {
            request.plan.person = p.clone();
        }
        request.validate().map_err(invalid)?;
        r.studio_materials()
            .update_shoot_request(request.clone())
            .await?;
        planned.push(request);
    }
    if !wanted.is_empty() && planned.len() != wanted.len() {
        return Err(AppError::not_found("open shoot request"));
    }
    if let (true, Some(p)) = (i.from_now_on, &person) {
        r.studio_control().set_shooter(p.clone()).await?;
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.shoot.planned",
            "workspace",
            ctx.workspace_id,
            json!({"requests": planned.len(), "day": i.day.flatten().map(|d| d.to_string()),
                "person": person.is_some(), "from_now_on": i.from_now_on}),
        )?)
        .await?;
    let out = rows(r.as_mut(), planned).await?;
    r.commit().await?;
    Ok(out)
}

/// The key of the request `ctx` asks for with `request_key`, which replays it: an agent's keys and
/// a person's are apart.
pub(crate) fn shoot_key(ctx: &Ctx, request_key: &str) -> String {
    let who = if is_agent(ctx) { "agent" } else { "human" };
    format!("{who}:{request_key}")
}

/// Adds a request to the çekim listesi, keyed `agent:{request_key}` or `human:{request_key}`;
/// replayed by that key (an agent's and a person's keys never meet), answering the request as it is
/// now (D40).
pub async fn shoot_request(
    d: &Deps,
    ctx: &Ctx,
    i: ShootRequestInput,
) -> Result<ShootRequest, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.shoot_request",
    ))?;
    key(&i.request_key)?;
    if i.week_start.is_some_and(|w| monday(w) != w) {
        return Err(refused(
            "week_start",
            "not_a_monday",
            "a week starts on a Monday",
        ));
    }
    let payload = json!(crate::usecases::hash_token(&encode(&i)?.to_string()));
    let shoot_key = shoot_key(ctx, &i.request_key);
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    if let Some(v) = r
        .studio()
        .request_replay("studio.shoot_request", &shoot_key, &payload)
        .await?
    {
        let ShootReceipt { shoot_request_id } = decode(v)?;
        return r
            .studio_materials()
            .get_shoot_request(shoot_request_id)
            .await?
            .ok_or_else(|| AppError::not_found("shoot request"));
    }
    let request = ShootRequest {
        id: ShootRequestId(d.ids.uuid()),
        workspace_id: ctx.workspace_id,
        key: shoot_key.clone(),
        reason: ShootReason::Requested,
        text: i.text.trim().to_owned(),
        week_start: i
            .week_start
            .unwrap_or_else(|| monday(istanbul_day(ctx.now))),
        status: ShootStatus::Open,
        created_by: ctx.actor.clone(),
        created_at: ctx.now,
        resolved_by: None,
        resolved_at: None,
        plan: Default::default(),
    };
    request.validate().map_err(invalid)?;
    if !r
        .studio_materials()
        .insert_shoot_request(request.clone())
        .await?
    {
        return Err(conflict("request_key_taken"));
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.shoot.requested",
            "studio_shoot_request",
            request.id,
            json!({"reason":"requested","week_start":request.week_start.to_string()}),
        )?)
        .await?;
    r.studio()
        .request_receipt(
            "studio.shoot_request",
            &shoot_key,
            &payload,
            &encode(&ShootReceipt {
                shoot_request_id: request.id,
            })?,
        )
        .await?;
    r.commit().await?;
    Ok(request)
}

/// Marks a request done or dismissed. The planner's own requests close themselves once their
/// condition holds; an agent resolves only requests a person or an agent added
/// (`CONFLICT` `closes_itself`), a person any. Resolving again as the same is no change; as the
/// other is `CONFLICT` `already_resolved`.
pub async fn shoot_resolve(
    d: &Deps,
    ctx: &Ctx,
    i: ShootResolveInput,
) -> Result<ShootRequest, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.shoot_resolve",
    ))?;
    let status = match i.status {
        ShootResolution::Done => ShootStatus::Done,
        ShootResolution::Dismissed => ShootStatus::Dismissed,
    };
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let current = r
        .studio_materials()
        .get_shoot_request(i.request_id)
        .await?
        .ok_or_else(|| AppError::not_found("shoot request"))?;
    if current.status == status {
        return Ok(current);
    }
    if current.status != ShootStatus::Open {
        return Err(conflict("already_resolved"));
    }
    if is_agent(ctx) && current.reason.is_system() {
        return Err(conflict("closes_itself"));
    }
    let request = ShootRequest {
        status,
        resolved_by: Some(ctx.actor.clone()),
        resolved_at: Some(ctx.now),
        ..current
    };
    request.validate().map_err(invalid)?;
    r.studio_materials()
        .update_shoot_request(request.clone())
        .await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.shoot.resolved",
            "studio_shoot_request",
            request.id,
            json!({"status":status.key(),"system":request.reason.is_system()}),
        )?)
        .await?;
    // Nobody will shoot for the idea: it is put aside, not left on its day.
    if let (ShootReason::Idea { idea_id }, ShootStatus::Dismissed) = (&request.reason, status) {
        crate::usecases::ideas::shoot_dismissed(r.as_mut(), ctx, *idea_id).await?;
    }
    r.commit().await?;
    Ok(request)
}

/// The idea the shoot request `id` was opened for, when one was.
pub(super) async fn idea_of(
    r: &mut dyn crate::ports::TenantRepos,
    id: ShootRequestId,
) -> Result<Option<crate::usecases::flow::Origin>, AppError> {
    let request = r.studio_materials().get_shoot_request(id).await?;
    Ok(request.and_then(|q| match q.reason {
        ShootReason::Idea { idea_id } => Some(crate::usecases::flow::Origin::idea(idea_id.0)),
        _ => None,
    }))
}

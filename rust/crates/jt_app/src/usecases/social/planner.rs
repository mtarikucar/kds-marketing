//! The planner, `studio_plan` (every 10 minutes; spec 2026-11-03 §14). It never creates a post:
//! agents propose packages and `studio.posts_propose` materializes them.
//!
//! Each run, in one tenant transaction under the execution frame and the Studio control lock:
//! - once per workspace, retires every organic slot of the weekly quotas still planned or ready
//!   with no planned post (`replanned`, D34), one ledger entry each, its evidence kept;
//! - retires each planned post not sent by the end of its grace (`missed_grace`, D28, D46);
//! - expires the package requests nobody answered within seven days;
//! - with an approved strategy, keeps the paid lane's weekly positions as they were (D13, D33);
//! - unless a person braked the organic lane, runs the three triggers: an olay's new eligible
//!   materials, 30 minutes after their last change (D24; what "new" means: `Triggers::settled`);
//!   an occasion within its lead (D25); a
//!   channel without a feed post for `floor_days` (D26). With nothing eligible, the calendar and
//!   floor triggers add a çekim listesi item instead; the system's items close themselves once
//!   their condition holds. What a trigger writes depends on the installed modules (design
//!   2026-11-10 §6.3): with the content module it opens a production area, whose agent makes the
//!   content (the olay and calendar triggers also without a channel or the social module); without
//!   it, and with the social module, it asks agents for a package of posts as before, for the
//!   channels a live hypothesis can post on. The floor trigger needs the social module.
//!
//! No provider I/O or agent wake-up.
use super::posts::{self as post_rules, Channel};
use crate::usecases::studio::chain::{active, capability_access};
use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::production_projects::{AreaHints, AreaTrigger, OpenedBy},
    ports::{
        CapabilityFilter, TenantRepos,
        materials::{ShootReason, ShootRequest, ShootRequestId, ShootStatus},
        posts::{PackageHints, PackageRequest, PackageRequestId, PackageStatus, PackageTrigger},
        studio::SlotQuery,
    },
    usecases::{
        Deps, content,
        flow::{self, kind},
        ledger_entry, modules,
    },
};
use jt_capability::CapabilityId;
use jt_ledger::Actor;
use jt_strategy::{LaneKind, StrategyVersion};
use jt_studio::*;
use jt_tenancy::WorkspaceId;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub(crate) fn stable_id(ws: WorkspaceId, key: &str) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(ws.0.as_bytes());
    hash.update(key.as_bytes());
    let bytes = hash.finalize();
    let mut id = [0; 16];
    id.copy_from_slice(&bytes[..16]);
    id[6] = (id[6] & 15) | 0x80;
    id[8] = (id[8] & 63) | 0x80;
    Uuid::from_bytes(id)
}
fn position_key(h: jt_strategy::HypothesisId, l: LaneKind, week: OffsetDateTime, n: u16) -> String {
    format!("studio.plan:{h}:{l:?}:{}:{n}", week.unix_timestamp())
}
pub(crate) fn validation(e: StudioError) -> AppError {
    AppError::validation(
        e.to_string(),
        json!({"field":"cadence","reason":e.to_string()}),
    )
}
/// Samples Beta using two independent Gamma draws (Marsaglia–Tsang); no editable prior or
/// trend contributes pseudocounts. Rejection sampling is confined to this application boundary.
fn gamma(shape: f64) -> f64 {
    if shape < 1.0 {
        return gamma(shape + 1.0) * uniform().powf(1.0 / shape);
    }
    let d = shape - 1.0 / 3.0;
    let c = (9.0 * d).sqrt().recip();
    loop {
        let x = (-2.0 * uniform().ln()).sqrt() * (std::f64::consts::TAU * uniform()).cos();
        let v = 1.0 + c * x;
        if v <= 0.0 {
            continue;
        }
        let v = v * v * v;
        let u = uniform();
        if u < 1.0 - 0.0331 * x.powi(4) || u.ln() < 0.5 * x * x + d * (1.0 - v + v.ln()) {
            return d * v;
        }
    }
}
fn uniform() -> f64 {
    loop {
        let u = rand::random::<f64>();
        if u > 0.0 {
            return u;
        }
    }
}
fn beta(a: &Arm) -> f64 {
    let x = gamma(a.alpha);
    let y = gamma(a.beta);
    x / (x + y)
}

/// Whether attempt `a` may still be going out: queued, sending, or of unknown outcome (a TikTok
/// post still processing among them).
fn in_flight(a: &PublishAttempt) -> bool {
    matches!(
        a.state(),
        PublishState::Queued | PublishState::Sending | PublishState::Unknown
    )
}

/// The replay action and key of the one-time retirement of the weekly quotas' slots (D34).
const REPLAN_ACTION: &str = "studio.replan";
const REPLAN_KEY: &str = "d34";

/// How far ahead the planner reads slots: past any post's horizon.
const SLOT_HORIZON: Duration = Duration::days(366);

/// One run of the planner for workspace `ws` at `now` (see the module docs): how many records it
/// wrote (slots and posts retired, requests opened or expired, çekim listesi items opened or
/// closed, paid positions planned).
pub async fn plan(d: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let mut r = d.uow.tenant(ws).await?;
    let frame = r.strategy().lock_execution_frame().await?;
    active(r.as_mut()).await?;
    let control = r.studio_control().lock_control().await?;
    let ctx = Ctx {
        workspace_id: ws,
        actor: Actor::System {
            component: "scheduler:studio_plan".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now,
        agent_connection_id: None,
    };
    let version = frame.as_ref().map(|v| v.id.0);
    let mut changed = 0u64;
    let slots = r
        .studio()
        .list_slots(SlotQuery {
            from: time::Date::MIN.midnight().assume_utc(),
            until: now + SLOT_HORIZON,
            hypothesis_id: None,
            lane: None,
        })
        .await?;
    let posts = r.studio_posts().list_posts().await?;
    let with_post: BTreeSet<SlotId> = posts.iter().map(|p| p.slot_id).collect();
    let arms = r.studio().list_arms().await?;
    let lane_of = |s: &Slot| {
        arms.iter()
            .find(|a| a.id == s.chain.arm_id)
            .map(|a| a.key.lane)
    };
    let mut retired: BTreeSet<SlotId> = BTreeSet::new();

    // D34: the weekly quotas' organic slots retire once, their pieces and evidence kept. A slot
    // whose publish is in flight waits: the rule runs again on later runs until none is left.
    if r.studio()
        .request_replay(REPLAN_ACTION, REPLAN_KEY, &json!({"rule": REPLAN_KEY}))
        .await?
        .is_none()
    {
        let mut n = 0u64;
        let mut waiting = false;
        for s in slots.iter().filter(|s| {
            matches!(s.state, SlotState::Planned | SlotState::Ready)
                && !with_post.contains(&s.id)
                && lane_of(s) == Some(LaneKind::Organic)
        }) {
            let (attempts, _) = r.studio().slot_evidence(s.id).await?;
            if attempts.iter().any(in_flight) {
                waiting = true;
                continue;
            }
            let next = r
                .studio()
                .retire_slot(s.id, s.revision, RetirementReason::Replanned.code())
                .await?;
            let mut e = ledger_entry(
                &ctx,
                "studio.slot.replanned",
                "studio_slot",
                s.id,
                json!({"reason": RetirementReason::Replanned.code(),
                    "born_version_id": s.chain.born_version_id, "state": s.state,
                    "revision": next.revision}),
            )?;
            e.strategy_version_id = version;
            r.ledger().append(e).await?;
            retired.insert(s.id);
            n += 1;
        }
        if !waiting {
            r.studio()
                .request_receipt(
                    REPLAN_ACTION,
                    REPLAN_KEY,
                    &json!({"rule": REPLAN_KEY}),
                    &json!({"retired": n}),
                )
                .await?;
        }
        changed += n;
    }

    // A planned position of the weekly lanes that passed its week without a piece (the paid
    // lane's, or a slot stored without a post): posts retire by their grace instead.
    let start = istanbul_week_start(now);
    let ended: Vec<&Slot> = slots
        .iter()
        .filter(|s| {
            s.state == SlotState::Planned
                && s.scheduled_at < start
                && !with_post.contains(&s.id)
                && !retired.contains(&s.id)
        })
        .collect();
    for s in ended {
        r.studio()
            .retire_slot(s.id, s.revision, RetirementReason::WeekEnded.code())
            .await?;
        let mut e = ledger_entry(
            &ctx,
            "studio.slot.week_ended",
            "studio_slot",
            s.id,
            json!({"born_version_id":s.chain.born_version_id,"reason":"week_ended"}),
        )?;
        e.strategy_version_id = version;
        r.ledger().append(e).await?;
        retired.insert(s.id);
        changed += 1;
    }

    // D28: a post not sent by the end of its grace is retired, and the weekly summary names it.
    let by_id: BTreeMap<SlotId, &Slot> = slots.iter().map(|s| (s.id, s)).collect();
    for p in posts
        .iter()
        .filter(|p| p.retired.is_none() && now > p.grace_until)
    {
        let Some(s) = by_id.get(&p.slot_id) else {
            continue;
        };
        if !matches!(s.state, SlotState::Planned | SlotState::Ready) || retired.contains(&s.id) {
            continue;
        }
        // A post the publisher sent, or may still be sending, is never retired here; one whose
        // every attempt ended unsent (failed, refused) is never sent again: it retires (D46).
        let (attempts, _) = r.studio().slot_evidence(s.id).await?;
        if attempts
            .iter()
            .any(|a| !matches!(a.state(), PublishState::Failed | PublishState::Refused))
        {
            continue;
        }
        let next = r
            .studio()
            .retire_slot(s.id, s.revision, RetirementReason::MissedGrace.code())
            .await?;
        r.studio_posts()
            .retire_post(
                s.id,
                PostRetirement {
                    reason: RetirementReason::MissedGrace,
                    at: now,
                },
            )
            .await?;
        let mut e = ledger_entry(
            &ctx,
            "studio.slot.missed_grace",
            "studio_slot",
            s.id,
            json!({"reason": RetirementReason::MissedGrace.code(), "format": p.format,
                "state": s.state, "publish_at": p.publish_at, "grace_until": p.grace_until,
                "revision": next.revision}),
        )?;
        e.strategy_version_id = version;
        r.ledger().append(e).await?;
        // A content version whose post passed its time unsent and never tried (it waited for a
        // person's approval or screen, a hold, a paused account) waits for a new time: its
        // content is not lost (design 2026-11-19 F4). One that was tried and failed stays failed.
        if attempts.is_empty() {
            super::schedule::free_version_of(r.as_mut(), &ctx, s.id).await?;
        }
        retired.insert(s.id);
        changed += 1;
    }

    // An open request nobody answered within seven days expires.
    let mut requests = r.studio_posts().list_package_requests().await?;
    for q in requests
        .iter_mut()
        .filter(|q| q.status == PackageStatus::Open && now >= q.expires_at())
    {
        q.status = PackageStatus::Expired;
        q.closed_at = Some(now);
        r.studio_posts().update_package_request(q.clone()).await?;
        r.ledger()
            .append(ledger_entry(
                &ctx,
                "studio.package.expired",
                "studio_package_request",
                q.id,
                json!({"trigger": q.trigger, "key": q.key}),
            )?)
            .await?;
        changed += 1;
    }

    let Some(frame) = frame else {
        r.commit().await?;
        return Ok(changed);
    };
    changed += plan_paid(d, r.as_mut(), &ctx, &frame, &slots, &control).await?;
    // A person's brake stops the triggers; a removed social module stops only what needs it.
    let registry = r.workspace().module_registry().await?;
    // Production areas open from the ideas while their line to the studio is on the map.
    let areas = modules::installed_in(registry.as_ref(), modules::CONTENT)?
        && flow::hears(registry.as_ref(), modules::CONTENT, kind::IDEA)?;
    let social = modules::installed_in(registry.as_ref(), modules::SOCIAL)?;
    if !control.brake_engaged_for(LaneKind::Organic) && (areas || social) {
        // The channels a floor area is being made for: none asks for a second one.
        let mut floor_areas = BTreeSet::new();
        if areas {
            let mut live = r.studio_projects().list_areas(false, None, None).await?;
            live.extend(r.studio_projects().list_areas_waiting().await?);
            for p in live {
                if matches!(
                    p.opened_by,
                    OpenedBy::System {
                        trigger: AreaTrigger::Floor,
                        ..
                    }
                ) {
                    floor_areas.extend(p.hints.capability_ids.iter().copied());
                }
            }
        }
        let ai_standalone = r.studio_materials().material_policy().await?.ai_standalone;
        let ideas = r.ideas().list_ideas().await?;
        let mut t = Triggers {
            d,
            ctx: &ctx,
            frame: &frame,
            requests,
            changed: 0,
            areas,
            social,
            floor_areas,
            ai_standalone,
            used: BTreeSet::new(),
            debounce: true,
            shoots: flow::hears(registry.as_ref(), modules::MATERIALS, kind::IDEA)?,
            ideas,
        };
        t.run(r.as_mut(), &slots, &posts).await?;
        changed += t.changed;
    }
    r.commit().await?;
    Ok(changed)
}

/// The calendar trigger of the special day `key` of `year`, run inside the caller's transaction
/// when a person's file for it became usable (design 2026-11-19 "Paylaşımlar and Bilgi bankası"
/// §3.7.1, R2): as the planner's own run would at its next tick, without waiting for the files to
/// settle (the person's action is the decision). Nothing without a frame, under the organic brake
/// or without the content module. Answers whether it opened something. The planner's own tick
/// is unchanged.
pub(crate) async fn calendar_for(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    key: &str,
    year: i32,
) -> Result<bool, AppError> {
    let Some(frame) = r.strategy().current_approved().await? else {
        return Ok(false);
    };
    let control = r.studio_control().lock_control().await?;
    if control.brake_engaged_for(LaneKind::Organic) {
        return Ok(false);
    }
    let registry = r.workspace().module_registry().await?;
    // Production areas open from the ideas while their line to the studio is on the map.
    let areas = modules::installed_in(registry.as_ref(), modules::CONTENT)?
        && flow::hears(registry.as_ref(), modules::CONTENT, kind::IDEA)?;
    let social = modules::installed_in(registry.as_ref(), modules::SOCIAL)?;
    // The special day's content is made of the library's files, taken along its line.
    if !areas || !flow::hears(registry.as_ref(), modules::CONTENT, kind::MATERIAL)? {
        return Ok(false);
    }
    let now = ctx.now;
    let lib = crate::usecases::materials::gate::library(r, now).await?;
    let blocked_derivatives = crate::usecases::materials::library::blocked_derivatives(r).await?;
    let materials: Vec<Material> = r
        .studio_materials()
        .list_materials()
        .await?
        .into_iter()
        // A slide or story the server drew is never a new material of its olay.
        .filter(|m| {
            m.erased_at.is_none() && m.composition.is_none() && !blocked_derivatives.contains(&m.id)
        })
        .collect();
    let slots = r
        .studio()
        .list_slots(SlotQuery {
            from: time::Date::MIN.midnight().assume_utc(),
            until: now + SLOT_HORIZON,
            hypothesis_id: None,
            lane: None,
        })
        .await?;
    let posts = r.studio_posts().list_posts().await?;
    let policy = r.studio_posts().posting_settings().await?.policy;
    let outcomes = post_rules::outcomes(r, &posts, &lib.olays).await?;
    let mut shoots = r.studio_materials().list_shoot_requests().await?;
    let requests = r.studio_posts().list_package_requests().await?;
    let mut used = taken_up(r, &materials, &slots, &posts).await?;
    let ideas = r.ideas().list_ideas().await?;
    used.extend(planned_materials(&ideas, istanbul_day(now)));
    let mut t = Triggers {
        d,
        ctx,
        frame: &frame,
        requests,
        changed: 0,
        areas,
        social,
        floor_areas: BTreeSet::new(),
        ai_standalone: lib.ai_standalone,
        used,
        debounce: false,
        shoots: flow::hears(registry.as_ref(), modules::MATERIALS, kind::IDEA)?,
        ideas,
    };
    t.calendar(
        r,
        &lib,
        &materials,
        &outcomes,
        &policy,
        &mut shoots,
        Some((key, year)),
    )
    .await?;
    Ok(t.changed > 0)
}

/// The paid lane's weekly positions (D13, D33): its arms and slots, as before olay-driven
/// publishing. Organic slots come from packages only.
async fn plan_paid(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    frame: &StrategyVersion,
    slots: &[Slot],
    control: &StudioControl,
) -> Result<u64, AppError> {
    let ws = ctx.workspace_id;
    let now = ctx.now;
    if !frame.sections.paid_enabled || control.is_braked(LaneKind::Paid) {
        return Ok(0);
    }
    let start = istanbul_week_start(now);
    // A closing topic gets no new work (design 2026-11-19 §4.10.6).
    let closing = crate::usecases::knowledge::read::closing_topics(r).await?;
    let hypotheses = r.hypotheses().list(frame.id).await?;
    let groups = r.capability_groups().list().await?;
    let caps = r.capabilities().list(CapabilityFilter::default()).await?;
    let mut accounts = Vec::new();
    for c in &caps {
        if c.kind_key != "meta_ads" || capability_access(c, now, true).is_err() {
            continue;
        }
        let Some(provider) = jt_connector::provider_for_kind(&c.kind_key) else {
            continue;
        };
        if d.connectors.ads(provider).is_none() {
            continue;
        }
        accounts.push(PlanningAccount {
            capability_id: c.id,
            channel: c.kind_key.clone(),
            lane: LaneKind::Paid,
            group_ids: groups
                .iter()
                .filter(|(_, ids)| ids.contains(&c.id))
                .map(|(g, _)| g.id.0)
                .collect(),
        });
    }
    let mut lanes = Vec::new();
    for h in hypotheses
        .iter()
        .filter(|h| h.state.is_live() && !closing.contains(&h.id))
    {
        let Some(cadence) = h.cadence.get(&LaneKind::Paid) else {
            continue;
        };
        integer_quotas(cadence).map_err(validation)?;
        lanes.push(PlanningLane {
            hypothesis_id: h.id,
            lane: LaneKind::Paid,
            channel: h.channel.clone(),
            cadence: cadence.clone(),
        });
        for a in accounts.iter().filter(|a| {
            (h.channel == "any" || a.channel == h.channel)
                && frame.sections.channels.iter().any(|s| {
                    (s.channel == "any" || s.channel == a.channel)
                        && s.group_id.is_none_or(|g| a.group_ids.contains(&g))
                })
        }) {
            for t in cadence.content_types.iter().filter(|t| t.max_bps > 0) {
                r.studio()
                    .insert_arm(
                        Arm::new(
                            ArmId(d.ids.uuid()),
                            ws,
                            ArmKey {
                                hypothesis_id: h.id,
                                content_type: t.key.clone(),
                                channel: a.channel.clone(),
                                lane: LaneKind::Paid,
                            },
                        )
                        .map_err(validation)?,
                    )
                    .await?;
            }
        }
    }
    if lanes.is_empty() {
        return Ok(0);
    }
    let mut arms = r.studio().list_arms().await?;
    // What past results learned weighs the ideas while their line is on the map; taken off,
    // every way is drawn as if nothing were learned yet.
    if !flow::hears(
        r.workspace().module_registry().await?.as_ref(),
        modules::IDEAS,
        kind::LEARNING,
    )? {
        for a in &mut arms {
            a.alpha = 1.0;
            a.beta = 1.0;
        }
    }
    let mut existing = Vec::new();
    let by_id: BTreeMap<_, _> = slots.iter().map(|s| (s.id, s)).collect();
    for l in &lanes {
        for week in [start, start + Duration::days(7)] {
            for n in 0..l.cadence.slots_per_week {
                if let Some(s) = by_id.get(&SlotId(stable_id(
                    ws,
                    &position_key(l.hypothesis_id, l.lane, week, n),
                ))) {
                    existing.push(ExistingPosition {
                        hypothesis_id: l.hypothesis_id,
                        lane: l.lane,
                        week_start: week,
                        ordinal: n,
                        arm_id: s.chain.arm_id,
                    });
                }
            }
        }
    }
    let positions: usize = lanes
        .iter()
        .map(|l| usize::from(l.cadence.slots_per_week) * 2)
        .sum();
    let mut draws = Vec::with_capacity(positions * (arms.len() + 2));
    for _ in 0..positions {
        for arm in &arms {
            draws.push(beta(arm));
        }
        draws.extend([uniform(), uniform()]);
    }
    let planned = plan_week(
        &PlanningInput {
            now,
            lanes,
            selected_channels: frame.sections.channels.clone(),
            paid_enabled: frame.sections.paid_enabled,
            accounts,
            arms: arms.clone(),
            existing,
            trends: vec![],
        },
        &draws,
    )
    .map_err(validation)?;
    let count = planned.len() as u64;
    for p in planned {
        let a = arms.iter().find(|a| a.id == p.arm_id).expect("planned arm");
        let key = position_key(
            a.key.hypothesis_id,
            a.key.lane,
            istanbul_week_start(p.scheduled_at),
            p.ordinal,
        );
        let slot = Slot {
            id: SlotId(stable_id(ws, &key)),
            chain: Chain {
                workspace_id: ws,
                born_version_id: frame.id,
                hypothesis_id: a.key.hypothesis_id,
                arm_id: a.id,
            },
            capability_id: p.capability_id,
            scheduled_at: p.scheduled_at,
            state: SlotState::Planned,
            revision: 0,
        };
        r.studio().insert_slots(&key, vec![slot.clone()]).await?;
        let mut e = ledger_entry(
            ctx,
            "studio.slot.planned",
            "studio_slot",
            slot.id,
            json!({"born_version_id":frame.id,"executed_version_id":frame.id,"hypothesis_id":a.key.hypothesis_id,"arm_id":a.id,"scheduled_at":p.scheduled_at,"ordinal":p.ordinal}),
        )?;
        e.strategy_version_id = Some(frame.id.0);
        r.ledger().append(e).await?;
        put_idea(
            r,
            ctx,
            slot.id,
            &hypotheses,
            a.key.hypothesis_id,
            p.scheduled_at,
            json!({"lane": "paid", "channel": a.key.channel}),
        )
        .await?;
    }
    Ok(count)
}

/// Puts a planned slot down as the ideas module's idea record (the module graph): what the week
/// will say, on which topic, when and where; the content studio works from it.
pub(crate) async fn put_idea(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    slot_id: SlotId,
    hypotheses: &[jt_strategy::Hypothesis],
    hypothesis_id: jt_strategy::HypothesisId,
    scheduled_at: OffsetDateTime,
    extra: serde_json::Value,
) -> Result<(), AppError> {
    let h = hypotheses.iter().find(|h| h.id == hypothesis_id);
    let title = h.map_or_else(|| "The week's content idea".to_owned(), |h| h.title.clone());
    let mut data = json!({
        "slot_id": slot_id,
        "hypothesis_id": hypothesis_id,
        "scheduled_at": scheduled_at.format(&time::format_description::well_known::Rfc3339).ok(),
        "metric": h.map(|h| h.metric.clone()),
    });
    if let (Some(d), serde_json::Value::Object(more)) = (data.as_object_mut(), extra) {
        d.extend(more);
    }
    crate::usecases::flow::put_builtin(
        r,
        ctx,
        crate::usecases::modules::IDEAS,
        crate::usecases::flow::kind::IDEA,
        &format!("slot:{}", slot_id.0),
        &title,
        h.map_or("", |h| h.angle.as_str()),
        Some("/ideas".into()),
        data,
        &[],
    )
    .await
}

/// The goal sentence of an area opened because an account went quiet.
fn quiet_goal(account: &str, last: Option<OffsetDateTime>, now: OffsetDateTime) -> String {
    match last {
        Some(at) => format!(
            "{account} has had no post for {} days; prepare a new one",
            (now - at).whole_days().max(1)
        ),
        None => format!("{account} has no post yet; prepare the first one"),
    }
}

/// The materials of an olay that a content or a post already took up (see `Triggers::settled`):
/// those some area holds, archived or not, and those a post carries that is planned and not
/// retired, or that went out.
async fn taken_up(
    r: &mut dyn TenantRepos,
    materials: &[Material],
    slots: &[Slot],
    posts: &[PlannedPost],
) -> Result<BTreeSet<MaterialId>, AppError> {
    let of_olays: Vec<MaterialId> = materials
        .iter()
        .filter(|m| m.olay_id().is_some())
        .map(|m| m.id)
        .collect();
    let mut used = r.studio_projects().materials_in_areas(&of_olays).await?;
    let out: BTreeSet<SlotId> = slots
        .iter()
        .filter(|s| matches!(s.state, SlotState::Published | SlotState::Measured))
        .map(|s| s.id)
        .collect();
    for p in posts {
        let went_out = out.contains(&p.slot_id)
            || p.retired
                .as_ref()
                .is_some_and(|x| x.reason == RetirementReason::MeasurementsComplete);
        if p.retired.is_none() || went_out {
            used.extend(p.material_ids.iter().copied());
        }
    }
    Ok(used)
}

/// How long files uploaded for an idea are waited for before the ones already shared start it.
const UPLOADS_SETTLE: Duration = Duration::hours(6);

/// The triggers of one run: the plan, and the three of D23–D26.
struct Triggers<'a> {
    d: &'a Deps,
    ctx: &'a Ctx,
    frame: &'a StrategyVersion,
    /// Every package request, the run's own included as it adds them.
    requests: Vec<PackageRequest>,
    changed: u64,
    /// The content module is installed: a trigger opens a production area.
    areas: bool,
    /// The social module is installed: posts can be planned, and a quiet channel matters.
    social: bool,
    /// The channels a system-opened floor area is still being made or scheduled for.
    floor_areas: BTreeSet<CapabilityId>,
    /// The materials policy lets an agent's own visual stand alone (design B39).
    ai_standalone: bool,
    /// The materials a content or a post already took up ([`Triggers::settled`]).
    used: BTreeSet<MaterialId>,
    /// Whether new materials wait `debounce_minutes` to settle: the clock's run waits, a
    /// person's file becoming usable for a special day does not ([`calendar_for`]).
    debounce: bool,
    /// The ideas' line to the library is on the map: a trigger short of materials asks for a
    /// capture (the çekim listesi).
    shoots: bool,
    /// Every idea, with its plan.
    ideas: Vec<Idea>,
}

/// The materials the plan holds at `today`: those of an idea with a day still ahead, open or in
/// production. No other trigger makes a content of them.
fn planned_materials(ideas: &[Idea], today: time::Date) -> BTreeSet<MaterialId> {
    ideas
        .iter()
        .filter(|i| {
            i.day.is_some_and(|d| d >= today)
                && (i.is_open() || i.status == jt_studio::IdeaStatus::InProduction)
        })
        .flat_map(|i| i.material_ids.iter().copied())
        .collect()
}

impl Triggers<'_> {
    /// Whether the library's line to the studio is on the map: the studio takes its materials
    /// and olays along it.
    async fn library(&self, r: &mut dyn TenantRepos) -> Result<bool, AppError> {
        flow::hears(
            r.workspace().module_registry().await?.as_ref(),
            modules::CONTENT,
            kind::MATERIAL,
        )
    }

    async fn run(
        &mut self,
        r: &mut dyn TenantRepos,
        slots: &[Slot],
        posts: &[PlannedPost],
    ) -> Result<(), AppError> {
        let now = self.ctx.now;
        let channels = post_rules::channels(self.d, r, self.frame, now).await?;
        let lib = crate::usecases::materials::gate::library(r, now).await?;
        let blocked_derivatives =
            crate::usecases::materials::library::blocked_derivatives(r).await?;
        let materials: Vec<Material> = r
            .studio_materials()
            .list_materials()
            .await?
            .into_iter()
            // A slide or story the server drew is never a new material of its olay: it would ask
            // for content made of itself.
            .filter(|m| {
                m.erased_at.is_none()
                    && m.composition.is_none()
                    && !blocked_derivatives.contains(&m.id)
            })
            .collect();
        let settings = r.studio_posts().posting_settings().await?;
        let policy = settings.policy;
        let outcomes = post_rules::outcomes(r, posts, &lib.olays).await?;
        let mut shoots = r.studio_materials().list_shoot_requests().await?;
        self.used = taken_up(r, &materials, slots, posts).await?;
        let planned = planned_materials(&self.ideas, istanbul_day(now));
        self.used.extend(planned.iter().copied());
        let posting = self.social && !channels.is_empty();
        // Every trigger here builds on the library's materials: with the library's line to the
        // studio taken off the map, none runs.
        if !self.library(r).await? {
            return Ok(());
        }
        if self.areas {
            // The plan before every other trigger: what is planned is made on its day.
            self.plan(r, &lib, &materials, &channels).await?;
        }
        if self.areas || posting {
            // The calendar first: within an occasion's lead its olay's materials are its.
            self.calendar(r, &lib, &materials, &outcomes, &policy, &mut shoots, None)
                .await?;
            self.olays(r, &lib, &materials, &outcomes, &policy).await?;
        }
        if posting {
            let free: Vec<Material> = materials
                .iter()
                .filter(|m| !planned.contains(&m.id))
                .cloned()
                .collect();
            self.floor(
                r,
                &lib,
                &free,
                &outcomes,
                &settings,
                &channels,
                slots,
                posts,
                &mut shoots,
            )
            .await?;
        }
        self.close_shoots(r, &lib, &materials, &policy, shoots)
            .await
    }

    /// Stores `q` unless its key is taken, with its ledger entry. With the content module the
    /// request's work is a production area's, opened here with `goal` as its goal sentence
    /// (design 2026-11-10 §6.3): the request is kept, answered at once, as the record of which
    /// materials were asked for, so that nobody is asked for posts and nothing is asked twice.
    async fn open(
        &mut self,
        r: &mut dyn TenantRepos,
        mut q: PackageRequest,
        goal: String,
    ) -> Result<(), AppError> {
        if self.areas {
            q.status = PackageStatus::Answered;
            q.answered_at = Some(self.ctx.now);
        }
        if !r.studio_posts().insert_package_request(q.clone()).await? {
            return Ok(());
        }
        let mut e = ledger_entry(
            self.ctx,
            "studio.package.requested",
            "studio_package_request",
            q.id,
            json!({"trigger": q.trigger, "key": q.key, "olay_id": q.olay_id,
                "occasion": q.occasion, "year": q.year, "capability_id": q.capability_id,
                "material_ids": q.material_ids}),
        )?;
        e.strategy_version_id = Some(self.frame.id.0);
        r.ledger().append(e).await?;
        if self.areas {
            let trigger = match q.trigger {
                PackageTrigger::Olay => AreaTrigger::Olay,
                PackageTrigger::Calendar => AreaTrigger::Calendar,
                PackageTrigger::Floor | PackageTrigger::Project => AreaTrigger::Floor,
            };
            let hints = AreaHints {
                formats: q.best_formats.iter().map(|f| f.format).take(3).collect(),
                capability_ids: q.capability_id.into_iter().collect(),
                ..AreaHints::default()
            };
            // The area is about the request's olay: the olay trigger's, the calendar's (design
            // 2026-11-18 §2); a floor area is about none.
            let olay = q.olay_id.filter(|_| trigger != AreaTrigger::Floor);
            self.area(
                r,
                trigger,
                &q.key,
                &goal,
                &q.material_ids,
                hints,
                olay,
                None,
            )
            .await?;
        }
        self.requests.push(q);
        self.changed += 1;
        Ok(())
    }

    /// Opens the production area of trigger key `key`, once.
    #[allow(clippy::too_many_arguments)]
    async fn area(
        &mut self,
        r: &mut dyn TenantRepos,
        trigger: AreaTrigger,
        key: &str,
        goal: &str,
        sources: &[MaterialId],
        hints: AreaHints,
        olay: Option<OlayId>,
        idea: Option<IdeaId>,
    ) -> Result<(), AppError> {
        let floor = trigger == AreaTrigger::Floor;
        let channels = hints.capability_ids.clone();
        let (_, created) = content::open_by_system(
            r,
            self.ctx,
            trigger,
            key,
            goal,
            sources,
            self.ctx.now,
            hints,
            olay,
            idea,
        )
        .await?;
        if floor {
            self.floor_areas.extend(channels);
        }
        if created {
            self.changed += 1;
        }
        Ok(())
    }

    fn request(&self, key: String, trigger: PackageTrigger) -> PackageRequest {
        PackageRequest {
            id: PackageRequestId(self.d.ids.uuid()),
            workspace_id: self.ctx.workspace_id,
            key,
            trigger,
            status: PackageStatus::Open,
            olay_id: None,
            occasion: None,
            year: None,
            capability_id: None,
            material_ids: Vec::new(),
            best_formats: Vec::new(),
            hints: PackageHints::default(),
            created_at: self.ctx.now,
            answered_at: None,
            closed_at: None,
        }
    }

    /// Adds a çekim listesi item unless its key is taken, with its ledger entry.
    async fn shoot(
        &mut self,
        r: &mut dyn TenantRepos,
        shoots: &mut Vec<ShootRequest>,
        key: String,
        reason: ShootReason,
        text: String,
    ) -> Result<(), AppError> {
        if !self.shoots || shoots.iter().any(|q| q.key == key) {
            return Ok(());
        }
        let request = ShootRequest {
            id: ShootRequestId(self.d.ids.uuid()),
            workspace_id: self.ctx.workspace_id,
            key,
            reason,
            text,
            week_start: post_rules::monday(istanbul_day(self.ctx.now)),
            status: ShootStatus::Open,
            created_by: self.ctx.actor.clone(),
            created_at: self.ctx.now,
            resolved_by: None,
            resolved_at: None,
            plan: Default::default(),
        };
        if !r
            .studio_materials()
            .insert_shoot_request(request.clone())
            .await?
        {
            return Ok(());
        }
        let kind = serde_json::to_value(&request.reason)?["kind"].clone();
        r.ledger()
            .append(ledger_entry(
                self.ctx,
                "studio.shoot.requested",
                "studio_shoot_request",
                request.id,
                json!({"reason": kind, "week_start": request.week_start.to_string()}),
            )?)
            .await?;
        shoots.push(request);
        self.changed += 1;
        Ok(())
    }

    /// Among `eligible`, olay `o`'s materials that are new to it, oldest change first, once their
    /// clock (D48: the latest of their changes and `o`'s confirmation) is `debounce_minutes` old:
    /// 20 photos make one request. `None` while there is none, or while they are still settling.
    ///
    /// A material is new to its olay while nothing took it up yet:
    /// - no open or answered request of `o` lists it. An expired request, which nobody answered,
    ///   gives its materials back: they are asked for again under a new key (D48);
    /// - no content holds it, archived or not: a source of a production area, or shown by a
    ///   version of any of its packages, whoever put it there (a person, the trigger itself, an
    ///   agent attaching it with `studio.project_materials`);
    /// - no post carries it that is planned and not retired, or that went out.
    ///
    /// A content that a person archived, or whose posts a person cancelled, keeps its materials:
    /// giving them back would open the same content again by itself, which is what the person
    /// stopped. Taking a material out of a content's sources gives it back, unless a version of
    /// the content shows it. Each material counts on its own: of a batch where some materials are
    /// already used and some are new, the new ones make the request, and the olay that receives a
    /// batch every day makes one content of each.
    fn settled<'m>(
        &self,
        o: &Olay,
        eligible: Vec<&'m Material>,
        policy: &PostingPolicy,
    ) -> Option<Vec<&'m Material>> {
        let listed: BTreeSet<MaterialId> = self
            .requests
            .iter()
            .filter(|q| q.olay_id == Some(o.id) && q.status != PackageStatus::Expired)
            .flat_map(|q| q.material_ids.iter().copied())
            .collect();
        let mut fresh: Vec<&Material> = eligible
            .into_iter()
            .filter(|m| !listed.contains(&m.id) && !self.used.contains(&m.id))
            .collect();
        if fresh.is_empty() {
            return None;
        }
        fresh.sort_by_key(|m| (material_changed_at(m), m.id));
        let last = fresh
            .iter()
            .map(|m| material_changed_at(m))
            .chain(o.confirmed.as_ref().map(|c| c.at))
            .max()?;
        let now = self.ctx.now;
        (!self.debounce || now >= last + Duration::minutes(i64::from(policy.debounce_minutes)))
            .then_some(fresh)
    }

    /// How many requests olay `o` had: the olay key's sequence (D48).
    fn earlier(&self, o: &Olay) -> usize {
        self.requests
            .iter()
            .filter(|q| q.olay_id == Some(o.id))
            .count()
    }

    /// D24: an olay's confirmed, eligible materials that are new to it ([`Triggers::settled`]),
    /// once they stopped changing for `debounce_minutes`: one request for them all.
    async fn olays(
        &mut self,
        r: &mut dyn TenantRepos,
        lib: &crate::usecases::materials::gate::Library,
        materials: &[Material],
        outcomes: &[PostOutcome],
        policy: &PostingPolicy,
    ) -> Result<(), AppError> {
        let now = self.ctx.now;
        for o in lib.olays.iter().filter(|o| o.is_confirmed()) {
            let Some(at) = post_rules::use_time(o, &lib.calendar, now) else {
                continue;
            };
            if at > now + policy.horizon() {
                continue;
            }
            let subject = Subject::Olay { olay_id: o.id };
            let cx = lib.context(at);
            let eligible: Vec<&Material> = materials
                .iter()
                .filter(|m| m.olay_id() == Some(o.id) && classify(m, &subject, &cx).is_ok())
                .collect();
            if !eligible
                .iter()
                .any(|m| check_use(m, UseRole::Anchor, &subject, &cx).is_ok())
            {
                continue;
            }
            let Some(fresh) = self.settled(o, eligible, policy) else {
                continue;
            };
            let ids: Vec<MaterialId> = fresh
                .iter()
                .map(|m| m.id)
                .take(MAX_PACKAGE_MATERIALS)
                .collect();
            let key = olay_package_key(o.id, self.earlier(o), &ids);
            let mut q = self.request(key, PackageTrigger::Olay);
            q.olay_id = Some(o.id);
            q.material_ids = ids;
            q.best_formats = format_scores(outcomes, Some(o.kind));
            q.hints.subject = Some(subject);
            let goal = format!(
                "Prepare a post from the new materials of the event “{}”",
                o.title
            );
            self.open(r, q, goal).await?;
        }
        Ok(())
    }

    /// The plan: a new or accepted idea whose day is at most [`jt_studio::IDEA_PREP_DAYS`] away
    /// opens its production, once, with its materials that may be used and its day. An idea that
    /// still waits for its shoot, whose files still wait for their share, or whose materials
    /// cannot carry a post yet is left for a later run; one whose day passed is not made by
    /// itself, and the workspace's hook rule holds as it does when an agent starts it.
    async fn plan(
        &mut self,
        r: &mut dyn TenantRepos,
        lib: &crate::usecases::materials::gate::Library,
        materials: &[Material],
        channels: &[Channel],
    ) -> Result<(), AppError> {
        let now = self.ctx.now;
        let today = istanbul_day(now);
        let last = today + Duration::days(jt_studio::IDEA_PREP_DAYS);
        let mut due: Vec<Idea> = self
            .ideas
            .iter()
            .filter(|i| {
                i.is_open() && !i.awaits_shoot() && i.day.is_some_and(|d| d >= today && d <= last)
            })
            .cloned()
            .collect();
        due.sort_by_key(|i| (i.day, i.id));
        for idea in due {
            // Files uploaded together settle one by one: the first does not start without the
            // rest, unless they wait for more than their analysis.
            let shoot_key = jt_studio::idea_request_key(idea.id);
            let shoot = r
                .studio_materials()
                .list_shoot_requests()
                .await?
                .into_iter()
                .find(|q| q.key == shoot_key)
                .map(|q| q.id);
            let settling = shoot.is_some()
                && materials.iter().any(|m| {
                    m.share.is_none()
                        && m.upload_for.as_ref().is_some_and(|u| {
                            u.shoot_request_id == shoot && now - u.at < UPLOADS_SETTLE
                        })
                });
            if settling {
                continue;
            }
            let named: Vec<Material> = materials
                .iter()
                .filter(|m| idea.material_ids.contains(&m.id))
                .cloned()
                .collect();
            let subject = content::delivery::subject_of(&named);
            let day = idea.day.unwrap_or(today);
            let cx = lib.context(post_rules::istanbul_noon(day).max(now));
            let usable: Vec<MaterialId> = named
                .iter()
                .filter(|m| classify(m, &subject, &cx).is_ok())
                .map(|m| m.id)
                .collect();
            let carried = named
                .iter()
                .any(|m| check_use(m, UseRole::Anchor, &subject, &cx).is_ok());
            if !idea.material_ids.is_empty() && !carried {
                continue;
            }
            match crate::usecases::ideas::hook_gate(r, &idea).await {
                Ok(()) => {}
                Err(e) if e.code == ErrorCode::Conflict => continue,
                Err(e) => return Err(e),
            }
            let hints = AreaHints {
                formats: idea.format.into_iter().collect(),
                capability_ids: if idea.channel.is_some() {
                    channels
                        .iter()
                        .filter(|c| idea.is_for(&c.capability.kind_key))
                        .map(|c| c.capability.id)
                        .collect()
                } else {
                    Vec::new()
                },
                publish_day: idea.day,
                ..AreaHints::default()
            };
            let olay = match subject {
                Subject::Olay { olay_id } => Some(olay_id),
                _ => None,
            };
            let goal = crate::usecases::ideas::goal_of(&idea);
            self.area(
                r,
                AreaTrigger::Plan,
                &format!("plan:{}", idea.id),
                &goal,
                &usable,
                hints,
                olay,
                Some(idea.id),
            )
            .await?;
        }
        // What was opened is in production now.
        self.ideas = r.ideas().list_ideas().await?;
        Ok(())
    }

    /// D25, D49: from an occasion's `window_start − lead_days` (once the window is within the
    /// posting horizon), a request for its confirmed olay of the season year: the olay's eligible
    /// materials no request lists yet, once they settled as the olay trigger's do, so that one
    /// set of materials makes one request; with no eligible material (or no such olay), a çekim
    /// listesi item from the lead on. `only`: that occasion and year alone.
    #[allow(clippy::too_many_arguments)]
    async fn calendar(
        &mut self,
        r: &mut dyn TenantRepos,
        lib: &crate::usecases::materials::gate::Library,
        materials: &[Material],
        outcomes: &[PostOutcome],
        policy: &PostingPolicy,
        shoots: &mut Vec<ShootRequest>,
        only: Option<(&str, i32)>,
    ) -> Result<(), AppError> {
        let now = self.ctx.now;
        let today = istanbul_day(now);
        let mpolicy = r.studio_materials().material_policy().await?;
        for entry in &lib.calendar.entries {
            if only.is_some_and(|(key, year)| entry.key != key || entry.year != year) {
                continue;
            }
            let Some((start, end)) = entry.window() else {
                continue;
            };
            let lead = Duration::days(i64::from(entry.lead_days.unwrap_or(mpolicy.lead_days)));
            if today < start - lead || today > end {
                continue;
            }
            let key = calendar_package_key(&entry.key, entry.year);
            if self.requests.iter().any(|q| q.key == key) {
                continue;
            }
            let at = post_rules::istanbul_noon(start).max(now);
            let found = post_rules::season_olay(lib, materials, &entry.key, entry.year, at);
            match found {
                Some((o, ids)) if start <= today + policy.horizon() => {
                    let eligible: Vec<&Material> =
                        materials.iter().filter(|m| ids.contains(&m.id)).collect();
                    // Covered by a request of the olay already, or still settling.
                    let Some(fresh) = self.settled(o, eligible, policy) else {
                        continue;
                    };
                    let mut q = self.request(key, PackageTrigger::Calendar);
                    q.olay_id = Some(o.id);
                    q.occasion = Some(entry.key.clone());
                    q.year = Some(entry.year);
                    q.material_ids = fresh
                        .iter()
                        .map(|m| m.id)
                        .take(MAX_PACKAGE_MATERIALS)
                        .collect();
                    q.best_formats = format_scores(outcomes, Some(o.kind));
                    q.hints.subject = Some(Subject::Olay { olay_id: o.id });
                    q.hints.window_start = Some(start);
                    q.hints.window_end = Some(end);
                    self.open(r, q, format!("Prepare a post for {}", entry.name))
                        .await?;
                }
                // Material waits for the window to come within the horizon.
                Some(_) => {}
                None => {
                    self.shoot(
                        r,
                        shoots,
                        season_request_key(&entry.key, entry.year),
                        ShootReason::SeasonAhead {
                            occasion: entry.key.clone(),
                            year: entry.year,
                        },
                        season_request_text(&entry.name, start),
                    )
                    .await?;
                }
            }
        }
        Ok(())
    }

    /// D26: a channel without a feed post for `floor_days`, no request covering it open and no
    /// post pending on it: a request for ONE post on a generic material, the hypothesis chosen
    /// by the arms' posterior mean; with no generic material, a çekim listesi item.
    #[allow(clippy::too_many_arguments)]
    async fn floor(
        &mut self,
        r: &mut dyn TenantRepos,
        lib: &crate::usecases::materials::gate::Library,
        materials: &[Material],
        outcomes: &[PostOutcome],
        settings: &crate::ports::posts::PostingSettings,
        channels: &[Channel],
        slots: &[Slot],
        posts: &[PlannedPost],
        shoots: &mut Vec<ShootRequest>,
    ) -> Result<(), AppError> {
        let now = self.ctx.now;
        let policy = &settings.policy;
        let tz = post_rules::zone_or_default(&settings.tz);
        let publications = r.studio().list_publications().await?;
        let post_of: BTreeMap<SlotId, &PlannedPost> =
            posts.iter().map(|p| (p.slot_id, p)).collect();
        let state_of: BTreeMap<SlotId, SlotState> = slots.iter().map(|s| (s.id, s.state)).collect();
        let floor = Duration::days(i64::from(policy.floor_days));
        let keeping = crate::usecases::copies::Keeping::load(r).await?;
        let arms = r.studio().list_arms().await?;
        for ch in channels {
            let kind = ch.capability.kind_key.as_str();
            let feed: Vec<PostFormat> = supported_formats(kind)
                .iter()
                .copied()
                .filter(|f| f.is_feed())
                .collect();
            if feed.is_empty() {
                continue;
            }
            // A publication of no post (the weekly quotas') counts as a feed post.
            let last = publications
                .iter()
                .filter(|p| {
                    p.capability_id == ch.capability.id
                        && post_of.get(&p.slot_id).is_none_or(|x| x.format.is_feed())
                })
                .map(|p| p.published_at)
                .max();
            if last.is_some_and(|at| now - at < floor) {
                continue;
            }
            let pending_request = self
                .requests
                .iter()
                .any(|q| q.status == PackageStatus::Open && q.covers(ch.capability.id));
            // A post past its grace is never sent: it holds nothing (it retires, or its attempt
            // in flight settles it).
            let pending_post = posts.iter().any(|p| {
                p.capability_id == ch.capability.id
                    && p.retired.is_none()
                    && now <= p.grace_until
                    && state_of
                        .get(&p.slot_id)
                        .is_some_and(|s| matches!(s, SlotState::Planned | SlotState::Ready))
            });
            // A production area opened for the channel is still being made or waits for a time.
            let pending_area = self.floor_areas.contains(&ch.capability.id);
            // The plan reaches the channel soon enough, with what it needs: it is not quiet.
            let today = istanbul_day(now);
            let planned = self.areas
                && self.ideas.iter().any(|i| {
                    i.day.is_some_and(|d| d >= today && d <= today + floor)
                        && (i.is_open() || i.status == jt_studio::IdeaStatus::InProduction)
                        && !i.awaits_shoot()
                        && i.is_for(kind)
                        && i.format.is_none_or(|f| feed.contains(&f))
                });
            if pending_request || pending_post || pending_area || planned {
                continue;
            }
            let Some(choice) = post_rules::best_option(&ch.options, &arms, kind) else {
                continue;
            };
            let need = SlotNeed::from_keys(&choice.content_type, &choice.segment_key);
            let at = now + policy.lead(PostFormat::FeedPost);
            let here: Vec<Material> = materials
                .iter()
                .filter(|m| keeping.elsewhere([m.id], ch.capability.id).is_none())
                .cloned()
                .collect();
            match post_rules::generic_anchor(r, lib, &here, posts, slots, &need, at).await? {
                Some(m) => {
                    let mut q = self.request(
                        floor_package_key(ch.capability.id, post_rules::local_day(tz, now)),
                        PackageTrigger::Floor,
                    );
                    q.capability_id = Some(ch.capability.id);
                    q.material_ids = vec![m];
                    q.best_formats = format_scores(outcomes, None)
                        .into_iter()
                        .filter(|f| feed.contains(&f.format))
                        .collect();
                    q.hints = PackageHints {
                        max_posts: Some(1),
                        subject: Some(Subject::Generic),
                        hypothesis_id: Some(choice.hypothesis_id),
                        content_type: Some(choice.content_type.clone()),
                        ..Default::default()
                    };
                    self.open(r, q, quiet_goal(&ch.capability.name, last, now))
                        .await?;
                }
                // No generic material, but the agent may make the visual itself (design B39):
                // an area with no source, and nobody is asked to shoot.
                None if self.areas && self.ai_standalone => {
                    let key = floor_package_key(ch.capability.id, post_rules::local_day(tz, now));
                    let hints = AreaHints {
                        formats: feed.iter().copied().take(3).collect(),
                        capability_ids: vec![ch.capability.id],
                        ..AreaHints::default()
                    };
                    let goal = quiet_goal(&ch.capability.name, last, now);
                    self.area(r, AreaTrigger::Floor, &key, &goal, &[], hints, None, None)
                        .await?;
                }
                None => {
                    let week = post_rules::monday(istanbul_day(now));
                    self.shoot(
                        r,
                        shoots,
                        slot_request_key(choice.hypothesis_id, &choice.content_type, week),
                        ShootReason::SlotUnfilled {
                            hypothesis_id: choice.hypothesis_id,
                            content_type: choice.content_type.clone(),
                        },
                        slot_request_text(
                            &choice.title,
                            &choice.content_type,
                            &post_rules::need_text(&need),
                        ),
                    )
                    .await?;
                }
            }
        }
        Ok(())
    }

    /// The system's open çekim listesi items whose condition holds now close themselves: a
    /// season's once its request exists, its window ended, or its olay has eligible materials
    /// with an anchor at the window's start (what the item asked for); an unfilled position's
    /// once a generic material may anchor a post.
    async fn close_shoots(
        &mut self,
        r: &mut dyn TenantRepos,
        lib: &crate::usecases::materials::gate::Library,
        materials: &[Material],
        policy: &PostingPolicy,
        shoots: Vec<ShootRequest>,
    ) -> Result<(), AppError> {
        let now = self.ctx.now;
        let today = istanbul_day(now);
        let generic_at = now + policy.lead(PostFormat::FeedPost);
        let cx = lib.context(generic_at);
        for q in shoots.into_iter().filter(|q| q.status == ShootStatus::Open) {
            let holds = match &q.reason {
                ShootReason::SeasonAhead { occasion, year } => {
                    let window = lib.calendar.entry(occasion, *year).and_then(|e| e.window());
                    self.requests
                        .iter()
                        .any(|x| x.key == calendar_package_key(occasion, *year))
                        || window.is_none_or(|(_, end)| today > end)
                        || window.is_some_and(|(start, _)| {
                            let at = post_rules::istanbul_noon(start).max(now);
                            post_rules::season_olay(lib, materials, occasion, *year, at).is_some()
                        })
                }
                ShootReason::SlotUnfilled { .. } => materials
                    .iter()
                    .any(|m| check_use(m, UseRole::Anchor, &Subject::Generic, &cx).is_ok()),
                _ => false,
            };
            if !holds {
                continue;
            }
            let request = ShootRequest {
                status: ShootStatus::Done,
                resolved_by: Some(self.ctx.actor.clone()),
                resolved_at: Some(now),
                ..q
            };
            r.studio_materials()
                .update_shoot_request(request.clone())
                .await?;
            r.ledger()
                .append(ledger_entry(
                    self.ctx,
                    "studio.shoot.resolved",
                    "studio_shoot_request",
                    request.id,
                    json!({"status": ShootStatus::Done.key(), "system": true}),
                )?)
                .await?;
            self.changed += 1;
        }
        Ok(())
    }
}

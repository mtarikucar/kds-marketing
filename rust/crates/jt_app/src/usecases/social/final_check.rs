//! The second look (the owner, 26 December 2026: work of poor quality does not go out, and nobody
//! at the business reads every post before it does). A post an agent made and scheduled is read
//! once more, on a later visit, as a stranger would meet it: `work.pending` offers it
//! (`social_final_check`), `social.post_check` records what was found. A post found wanting is
//! taken back and its content goes back to its maker with what to fix; one nobody looked at still
//! goes out at its time, so a workspace whose agent stopped does not fall silent.
//!
//! A post an agent planned straight into the calendar (`social.post_plan`) has no content to go
//! back to: it is looked at the same way, and one found wanting is taken off the plan, which the
//! people who run the workspace are told by email.
//!
//! A post that is out is looked at once more within two days, as its platform shows it
//! (cut, blurred, a wrong picture, a broken caption: what only the published post tells). Nothing
//! is taken back by an agent then: a problem goes to the people who run the workspace by email.
//!
//! Its good word says of every picture how its subject stands in it (`framing`), and its note is
//! about this post: three posts were passed in three seconds with one note, a product cut at the
//! picture's edge among them (27 December 2026).
//!
//! With its good word the agent may leave what each picture shows in words (`alt_texts`): they go
//! out with the post for people who cannot see it.
//!
//! On the day a post goes out an agent looks at the news once more (the owner's agency list,
//! 14.11): on a day of mourning or after a disaster a cheerful post hurts. `wait` moves what
//! agents have planned for the day a few days on; a person's own posts stay theirs.
//!
//! What was checked is read from the ledger: the slot at its revision, so a post whose piece
//! changed is looked at again.
use std::collections::{BTreeMap, BTreeSet};

use chrono_tz::Tz;
use jt_capability::CapabilityId;
use jt_ledger::Actor;
use jt_studio::{MaterialId, PlannedPost, PostFormat, Slot, SlotId};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Date, Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use super::{
    schedule::{area_of, withdraw, withdraw_planned, withdrawable},
    watch,
};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        LedgerFilter, TenantRepos,
        production_projects::{
            MAX_GOAL_CHARS, MAX_REFUSALS, ProductionProject, RedoItem, RedoKind,
        },
        studio::{ApprovalTarget, SlotQuery},
    },
    usecases::{
        Deps,
        content::{self, posts::platform_name, projects},
        ideas, ledger_entry,
        materials::library,
        social::{
            posts::{local_day, zone_or_default},
            publish, weekly_report,
        },
        studio::work::gated,
        wake,
    },
};

/// How long after it was scheduled a post is looked at again: its maker's own visit is over, and
/// whoever comes next reads it without having made it.
const SETTLES: Duration = Duration::minutes(45);
/// How far ahead posts are looked at.
const AHEAD: Duration = Duration::days(60);
/// How many times a content goes back to its maker before a person has to look at it.
const MAX_SENT_BACK: usize = 3;

/// What the ledger calls a post getting its text and pictures (`content::pieces::store_piece`).
const PIECE: &str = "studio.piece_submit";
const ACTIONS: &str = "social.post_check.";
const GOOD: &str = "social.post_check.good";
const FIX: &str = "social.post_check.fix";
const DAYS: &str = "social.day_check.";
const DAY_GOOD: &str = "social.day_check.good";
const DAY_WAIT: &str = "social.day_check.wait";
/// How far a day's posts move when the day is no day to post.
const WAITS: Duration = Duration::days(3);
const PUBLISHED: &str = "social.published_check.";
const PUBLISHED_GOOD: &str = "social.published_check.good";
const PUBLISHED_FIX: &str = "social.published_check.fix";
const LEDGER_PAGE: u32 = 500;
/// How long a post that is out is offered for a look at it.
const PUBLISHED_FOR: Duration = Duration::hours(48);
/// The same for a story, which the account shows for a day.
const STORY_FOR: Duration = Duration::hours(23);
/// The longest alternative text, in characters (Instagram's limit).
const MAX_ALT_CHARS: usize = 1_000;
/// The kinds whose published posts an agent can see (`social.own_post_image`).
const SEEN_PUBLISHED: &[&str] = &["instagram"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// It goes out as it is.
    Good,
    /// It does not go out: `note` says what is wrong.
    Fix,
    /// Nothing is wrong with it, but today is no day to post: `note` says why. Only on the day it
    /// goes out.
    Wait,
}

/// How the main thing of a picture stands in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Framing {
    /// All of it is inside, its base and its top too.
    Whole,
    /// A detail shown on purpose.
    CloseUp,
    /// The picture has no main thing: a text, a pattern, a place.
    NoSubject,
    /// An edge cuts it off.
    Cut,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostCheckInput {
    pub slot_id: SlotId,
    pub expected_revision: u64,
    pub verdict: Verdict,
    /// What was looked at, or what is wrong and how to fix it.
    pub note: String,
    /// With `good` on a scheduled post: how the main thing stands in each picture, by material.
    #[serde(default)]
    pub framing: BTreeMap<MaterialId, Framing>,
    /// With `good`: what each picture shows, by material, for people who cannot see it.
    #[serde(default)]
    pub alt_texts: BTreeMap<MaterialId, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PostCheckOut {
    pub slot_id: SlotId,
    pub verdict: Verdict,
    /// The content sent back to its maker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<Uuid>,
    /// It was sent back too often: a person looks at it now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// The day the posts of today were moved to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
    /// The people who run the workspace were told by email: the post was already out, or it was
    /// taken off the plan with no content to go back to.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
}

/// A post that waits for its second look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DueCheck {
    pub slot_id: SlotId,
    pub expected_revision: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub publish_at: OffsetDateTime,
    /// The post is out: where to look at it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<PublishedPost>,
    /// The post was looked at and goes out today: is today a day to post?
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub day: bool,
}

/// A post of a connected account that is out, as `social.own_post_image` takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PublishedPost {
    pub capability_id: CapabilityId,
    pub post_id: String,
    pub url: Option<Url>,
}

/// The looks recorded for the posts still ahead at `now`: the slots with their revision, how often
/// each content was sent back, and the notes posts were passed with, by slot.
#[derive(Default)]
struct Looks {
    seen: BTreeSet<(String, u64)>,
    sent_back: BTreeMap<String, usize>,
    passed: Vec<(String, String)>,
}

async fn looks(r: &mut dyn TenantRepos, now: OffsetDateTime) -> Result<Looks, AppError> {
    let mut out = Looks::default();
    let mut before = None;
    loop {
        let page = r
            .ledger()
            .list(LedgerFilter {
                action_prefix: Some(ACTIONS.into()),
                actor_kind: None,
                agent_connection_id: None,
                limit: LEDGER_PAGE,
                before_id: before,
            })
            .await?;
        let full = page.len() as u32 == LEDGER_PAGE;
        before = page.last().map(|row| row.id);
        for row in page {
            let e = row.entry;
            // A post is planned at most the horizon ahead: an older look is of one long gone out.
            if e.at < now - AHEAD {
                return Ok(out);
            }
            if let (Some(subject), Some(revision)) = (&e.subject, e.payload["revision"].as_u64()) {
                out.seen.insert((subject.id.clone(), revision));
                if e.action.as_str() == GOOD
                    && let Some(note) = e.payload["note"].as_str()
                {
                    out.passed.push((subject.id.clone(), note.to_owned()));
                }
            }
            if e.action.as_str() == FIX
                && let Some(project) = e.payload["project_id"].as_str()
            {
                *out.sent_back.entry(project.to_owned()).or_default() += 1;
            }
        }
        if !full {
            return Ok(out);
        }
    }
}

/// What stands behind a post an agent made.
enum Made {
    /// A content of the studio: it goes back to its maker.
    Content(Box<ProductionProject>),
    /// Nothing: the post was planned straight into the calendar.
    Planned,
}

impl Made {
    fn content(&self) -> Option<&ProductionProject> {
        match self {
            Made::Content(p) => Some(p),
            Made::Planned => None,
        }
    }
}

/// The posts whose text and pictures as they are now came from an agent, of those given them
/// since `now - AHEAD`: what a person wrote or changed last is theirs.
async fn agents_pieces(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<BTreeSet<String>, AppError> {
    let mut last: BTreeMap<String, bool> = BTreeMap::new();
    let mut before = None;
    loop {
        let page = r
            .ledger()
            .list(LedgerFilter {
                action_prefix: Some(PIECE.into()),
                actor_kind: None,
                agent_connection_id: None,
                limit: LEDGER_PAGE,
                before_id: before,
            })
            .await?;
        let full = page.len() as u32 == LEDGER_PAGE;
        before = page.last().map(|row| row.id);
        let past = page.last().is_some_and(|row| row.entry.at < now - AHEAD);
        for row in page {
            if let Some(slot) = row.entry.subject {
                let agent = matches!(row.entry.actor, Actor::Agent { .. });
                last.entry(slot.id).or_insert(agent);
            }
        }
        if !full || past {
            break;
        }
    }
    Ok(last
        .into_iter()
        .filter_map(|(slot, agent)| agent.then_some(slot))
        .collect())
}

/// What stands behind the post of `slot` when an agent made it and no person took it over: what a
/// person made, released or approved is theirs, never taken back by an agent. `pieces`: the posts
/// agents wrote, read once ([`agents_pieces`]).
async fn made_by_agent(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    slot: &Slot,
    pieces: &mut Option<BTreeSet<String>>,
) -> Result<Option<Made>, AppError> {
    let made = match area_of(r, slot.id).await? {
        Some(id) => {
            let Some(p) = r.studio_projects().get_project(id).await? else {
                return Ok(None);
            };
            let agents = !p.archived
                && p.packages.last().is_some_and(|k| {
                    k.by.is_some()
                        && k.released.is_none()
                        && k.versions.iter().any(|v| v.slot_id == Some(slot.id))
                });
            if !agents {
                return Ok(None);
            }
            Made::Content(Box::new(p))
        }
        None => {
            if pieces.is_none() {
                *pieces = Some(agents_pieces(r, now).await?);
            }
            let id = slot.id.to_string();
            if !pieces.as_ref().is_some_and(|p| p.contains(&id)) {
                return Ok(None);
            }
            Made::Planned
        }
    };
    let approved = r
        .studio()
        .get_approval(ApprovalTarget::Slot(slot.id), slot.revision)
        .await?
        .is_some();
    Ok((!approved).then_some(made))
}

/// The posts agents made that wait to go out after `now`, with their slots, the soonest first.
async fn agents_posts(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<(PlannedPost, Slot)>, AppError> {
    let mut slots: BTreeMap<SlotId, Slot> = r
        .studio()
        .list_slots(SlotQuery {
            from: now,
            until: now + AHEAD,
            hypothesis_id: None,
            lane: None,
        })
        .await?
        .into_iter()
        .filter(|s| s.state == jt_studio::SlotState::Ready)
        .map(|s| (s.id, s))
        .collect();
    if slots.is_empty() {
        return Ok(Vec::new());
    }
    let posts: Vec<PlannedPost> = r.studio_posts().posts_from(now).await?;
    let mut pieces = None;
    let mut out = Vec::new();
    for post in posts {
        let Some(slot) = slots.remove(&post.slot_id) else {
            continue;
        };
        if post.retired.is_some()
            || post.publish_at <= now
            || made_by_agent(r, now, &slot, &mut pieces).await?.is_none()
        {
            continue;
        }
        out.push((post, slot));
    }
    out.sort_by_key(|(post, _)| (post.publish_at, post.slot_id));
    Ok(out)
}

/// The day it is at `now` where the workspace posts, and that zone.
async fn today(r: &mut dyn TenantRepos, now: OffsetDateTime) -> Result<(Date, Tz), AppError> {
    let tz = zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    Ok((local_day(tz, now), tz))
}

/// The posts that wait for a look at `now`: a second one at a post nobody else read, and for the
/// first of today's one at the day, unless today was looked at.
pub(crate) async fn due(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<DueCheck>, AppError> {
    let posts = agents_posts(r, now).await?;
    if posts.is_empty() {
        return Ok(Vec::new());
    }
    let seen = looks(r, now).await?.seen;
    let (today, tz) = today(r, now).await?;
    let mut day_seen = day_checked(r, today).await?;
    let mut out = Vec::new();
    for (post, slot) in posts {
        let looked = seen.contains(&(slot.id.to_string(), slot.revision));
        let day = looked && !day_seen && local_day(tz, post.publish_at) == today;
        if looked && !day || !looked && post.created_at + SETTLES > now {
            continue;
        }
        day_seen |= day;
        out.push(DueCheck {
            slot_id: slot.id,
            expected_revision: slot.revision,
            publish_at: post.publish_at,
            published: None,
            day,
        });
    }
    Ok(out)
}

/// Whether an agent looked at `day` already.
async fn day_checked(r: &mut dyn TenantRepos, day: Date) -> Result<bool, AppError> {
    Ok(r.ledger()
        .list(LedgerFilter {
            action_prefix: Some(DAYS.into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: 1,
            before_id: None,
        })
        .await?
        .first()
        .is_some_and(|row| row.entry.payload["day"] == day.to_string()))
}

/// An agent's look at the day the post `i` names goes out: `wait` moves every post agents have
/// planned for it, each to be given its time again on a day [`WAITS`] on. One with no content
/// behind it cannot wait for a new time: it comes off the plan and people are told.
async fn check_day(
    d: &Deps,
    ctx: &Ctx,
    i: &PostCheckInput,
    note: &str,
    by: Uuid,
) -> Result<PostCheckOut, AppError> {
    let of_today = async |r: &mut dyn TenantRepos| -> Result<(Date, Vec<Slot>), AppError> {
        let (today, tz) = today(r, ctx.now).await?;
        let mut slots = agents_posts(r, ctx.now).await?;
        slots.retain(|(post, _)| local_day(tz, post.publish_at) == today);
        let slots: Vec<Slot> = slots.into_iter().map(|(_, slot)| slot).collect();
        if !slots.iter().any(|s| s.id == i.slot_id) {
            return Err(refused(
                "not_today",
                "wait is for a post that goes out today; say fix when the post itself is wrong",
            ));
        }
        Ok((today, slots))
    };
    if i.verdict == Verdict::Wait {
        let slots = {
            let mut r = d.uow.tenant(ctx.workspace_id).await?;
            of_today(r.as_mut()).await?.1
        };
        for slot in slots {
            publish::withdraw_for_person(d, ctx.workspace_id, slot.id, "day_check").await?;
        }
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let frame = gated(r.as_mut(), ctx, &[Permission::SocialWork]).await?;
    r.studio_control().lock_control().await?;
    let (today, slots) = of_today(r.as_mut()).await?;
    let to = today + WAITS;
    let mut moved = Vec::new();
    let mut taken = Vec::new();
    let mut project_id = None;
    if i.verdict == Verdict::Wait {
        for slot in &slots {
            if !withdraw(r.as_mut(), ctx, Some(frame.id), slot.id, "day_check").await? {
                continue;
            }
            let Some(area) = area_of(r.as_mut(), slot.id).await? else {
                taken.push(slot);
                continue;
            };
            let mut p = projects::load(r.as_mut(), area, None, true).await?;
            for v in p.packages.iter_mut().flat_map(|k| &mut k.versions) {
                if v.slot_id == Some(slot.id) {
                    v.slot_id = None;
                }
            }
            p.hints.publish_day = Some(to);
            projects::save(r.as_mut(), ctx, p, "social.version.postponed").await?;
            ideas::moved_with_its_post(r.as_mut(), ctx, area, to).await?;
            if slot.id == i.slot_id {
                project_id = Some(area);
            }
            moved.push(slot.id);
        }
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            if i.verdict == Verdict::Wait {
                DAY_WAIT
            } else {
                DAY_GOOD
            },
            "studio_slot",
            i.slot_id,
            json!({"day": today.to_string(), "note": note, "by": by, "moved": moved,
                   "taken": taken.iter().map(|s| s.id).collect::<Vec<_>>()}),
        )?)
        .await?;
    r.commit().await?;
    let mut told = false;
    for slot in taken {
        told |= tell_taken(d, ctx, slot, note).await?;
    }
    Ok(PostCheckOut {
        slot_id: i.slot_id,
        verdict: i.verdict,
        project_id,
        held: false,
        moved_to: (!moved.is_empty()).then(|| to.to_string()),
        told,
    })
}

/// Tells the people who run the workspace that the post of `slot` came off the plan.
async fn tell_taken(d: &Deps, ctx: &Ctx, slot: &Slot, note: &str) -> Result<bool, AppError> {
    let platform = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        let c = r.capabilities().find(slot.capability_id).await?;
        platform_name(c.as_ref().map_or("", |c| &c.kind_key))
    };
    weekly_report::mail_post_taken_back(
        d,
        ctx.workspace_id,
        slot.id,
        platform,
        slot.scheduled_at,
        note,
    )
    .await
}

/// The posts that went out within [`PUBLISHED_FOR`] (a story: [`STORY_FOR`]) and nobody looked at since, the newest first.
pub(crate) async fn published(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<DueCheck>, AppError> {
    let out: Vec<_> = r
        .studio()
        .publications_between(now - PUBLISHED_FOR, now + Duration::SECOND)
        .await?
        .into_iter()
        .filter(|p| p.published_at <= now && p.published_at + PUBLISHED_FOR > now)
        .collect();
    if out.is_empty() {
        return Ok(Vec::new());
    }
    let seen: BTreeSet<String> = r
        .ledger()
        .list(LedgerFilter {
            action_prefix: Some(PUBLISHED.into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: LEDGER_PAGE,
            before_id: None,
        })
        .await?
        .into_iter()
        .filter_map(|row| row.entry.subject.map(|s| s.id))
        .collect();
    let changes = watch::changes(r).await?;
    let mut due = Vec::new();
    for p in out {
        if seen.contains(&p.slot_id.to_string())
            || changes.get(&p.slot_id) == Some(&watch::Change::Removed)
        {
            continue;
        }
        let Some(slot) = r.studio().get_slot(p.slot_id).await? else {
            continue;
        };
        let shown = r
            .capabilities()
            .find(p.capability_id)
            .await?
            .is_some_and(|c| {
                SEEN_PUBLISHED.contains(&c.kind_key.as_str())
                    && c.connector_public["reconnect_required"] != true
            });
        let story = r
            .studio_posts()
            .get_post(slot.id)
            .await?
            .is_some_and(|post| post.format == PostFormat::Story);
        if !shown || (story && p.published_at + STORY_FOR <= now) {
            continue;
        }
        due.push(DueCheck {
            slot_id: slot.id,
            expected_revision: slot.revision,
            publish_at: p.published_at,
            published: Some(PublishedPost {
                capability_id: p.capability_id,
                post_id: p.external_id,
                url: p.url,
            }),
            day: false,
        });
    }
    due.sort_by_key(|c| (std::cmp::Reverse(c.publish_at), c.slot_id));
    Ok(due)
}

/// An agent's look at the published post `due`: `fix` tells the people who run the workspace.
async fn check_published(
    d: &Deps,
    ctx: &Ctx,
    i: &PostCheckInput,
    note: &str,
    by: Uuid,
    post: PublishedPost,
) -> Result<PostCheckOut, AppError> {
    let platform = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        // One look per post: two agents at once tell the people once.
        r.studio_control().lock_control().await?;
        if !published(r.as_mut(), ctx.now)
            .await?
            .iter()
            .any(|c| c.slot_id == i.slot_id)
        {
            return Err(refused(
                "already_checked",
                "this post was looked at already",
            ));
        }
        let c = r.capabilities().find(post.capability_id).await?;
        let action = match i.verdict {
            Verdict::Good | Verdict::Wait => PUBLISHED_GOOD,
            Verdict::Fix => PUBLISHED_FIX,
        };
        r.ledger()
            .append(ledger_entry(
                ctx,
                action,
                "studio_slot",
                i.slot_id,
                json!({"revision": i.expected_revision, "note": note, "by": by}),
            )?)
            .await?;
        r.commit().await?;
        platform_name(c.as_ref().map_or("", |c| &c.kind_key))
    };
    let told = i.verdict == Verdict::Fix
        && weekly_report::mail_published_problem(
            d,
            ctx.workspace_id,
            i.slot_id,
            platform,
            post.url.as_ref(),
            note,
        )
        .await?;
    Ok(PostCheckOut {
        slot_id: i.slot_id,
        verdict: i.verdict,
        project_id: None,
        held: false,
        moved_to: None,
        told,
    })
}

/// Refuses a good word on `slot` that does not show each of its pictures was looked at.
async fn looked_at(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    slot: &Slot,
    framing: &BTreeMap<MaterialId, Framing>,
    note: &str,
) -> Result<(), AppError> {
    let shown = r
        .studio_posts()
        .get_post(slot.id)
        .await?
        .map(|p| p.material_ids)
        .unwrap_or_default();
    let missing: Vec<_> = shown.iter().filter(|m| !framing.contains_key(m)).collect();
    if !missing.is_empty() {
        return Err(AppError::conflict_with(
            "look at each of these pictures with jeeta_studio_material_preview, follow its four \
             edges, and say in framing how its main thing stands in it",
            json!({"reason": "look_incomplete", "missing": missing}),
        ));
    }
    let cut: Vec<_> = shown
        .iter()
        .filter(|m| framing.get(m) == Some(&Framing::Cut))
        .collect();
    if !cut.is_empty() {
        return Err(AppError::conflict_with(
            "a picture whose main thing is cut off does not go out: say fix, and in note which \
             edge cuts what",
            json!({"reason": "subject_cut", "cut": cut}),
        ));
    }
    let id = slot.id.to_string();
    if looks(r, now)
        .await?
        .passed
        .iter()
        .any(|(other, said)| *other != id && said == note)
    {
        return Err(refused(
            "note_repeats",
            "another post was passed with this very note: look at this one by itself and say what \
             you saw in it",
        ));
    }
    Ok(())
}

/// Leaves `alt_texts` on the post's own materials.
async fn describe(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    slot: &Slot,
    alt_texts: BTreeMap<MaterialId, String>,
) -> Result<(), AppError> {
    if alt_texts.is_empty() {
        return Ok(());
    }
    let shown = r
        .studio_posts()
        .get_post(slot.id)
        .await?
        .map(|p| p.material_ids)
        .unwrap_or_default();
    for (id, text) in alt_texts {
        let text = projects::text(&text, "alt_texts", MAX_ALT_CHARS, true)?;
        let material = match shown.contains(&id) {
            true => r.studio_materials().get_material(id).await?,
            false => None,
        }
        .ok_or_else(|| {
            AppError::validation(
                "alt_texts name materials of this post only",
                json!({"field": "alt_texts", "material_id": id}),
            )
        })?;
        let mut row = library::record(r, &material, now).await?;
        row.intelligence.alt_text = Some(text);
        r.studio_materials().save_intelligence(row).await?;
    }
    Ok(())
}

/// `social.post_check`: an agent's second look at a scheduled post. `good` lets it go out; `fix`
/// takes back the posts of its content that have not gone out and stands `note` on the content as
/// what has to change, so its maker makes it again. The third time a content is sent back it is
/// held for a person. A post with no content behind it comes off the plan, and people are told.
pub async fn post_check(d: &Deps, ctx: &Ctx, i: PostCheckInput) -> Result<PostCheckOut, AppError> {
    ctx.require(Permission::SocialWork)?;
    let agent = content::areas::agent(ctx)?;
    let user = match ctx.actor {
        Actor::Agent { user_id, .. } | Actor::Human { user_id } => user_id,
        _ => return Err(AppError::forbidden("only an agent can check a post")),
    };
    let note = projects::text(&i.note, "note", MAX_GOAL_CHARS, true)?;
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        gated(r.as_mut(), ctx, &[Permission::SocialWork]).await?;
        let out = published(r.as_mut(), ctx.now)
            .await?
            .into_iter()
            .find(|c| c.slot_id == i.slot_id && c.expected_revision == i.expected_revision)
            .and_then(|c| c.published);
        if let Some(post) = out {
            drop(r);
            if i.verdict == Verdict::Wait {
                return Err(refused("not_today", "this post is out already"));
            }
            return check_published(d, ctx, &i, &note, agent.0, post).await;
        }
        let day = i.verdict == Verdict::Wait
            || i.verdict == Verdict::Good
                && due(r.as_mut(), ctx.now).await?.iter().any(|c| {
                    c.day && c.slot_id == i.slot_id && c.expected_revision == i.expected_revision
                });
        if day {
            drop(r);
            return check_day(d, ctx, &i, &note, agent.0).await;
        }
        let (_, made) = checkable(r.as_mut(), ctx, &i).await?;
        drop(r);
        // A post waiting at its platform's scheduler is taken back there first, as for a person's
        // redo: cancelled here and still going out there would be the worst of both.
        if i.verdict == Verdict::Fix {
            let slots: Vec<SlotId> = match made.content() {
                Some(p) => p
                    .packages
                    .last()
                    .map(|k| k.versions.iter().filter_map(|v| v.slot_id).collect())
                    .unwrap_or_default(),
                None => vec![i.slot_id],
            };
            for slot in slots {
                publish::withdraw_for_person(d, ctx.workspace_id, slot, "content_redo").await?;
            }
        }
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let frame = gated(r.as_mut(), ctx, &[Permission::SocialWork]).await?;
    r.studio_control().lock_control().await?;
    let (slot, made) = checkable(r.as_mut(), ctx, &i).await?;
    let project_id = made.content().map(|p| p.id);
    let (action, held) = match i.verdict {
        Verdict::Good | Verdict::Wait => {
            looked_at(r.as_mut(), ctx.now, &slot, &i.framing, &note).await?;
            describe(r.as_mut(), ctx.now, &slot, i.alt_texts).await?;
            (GOOD, false)
        }
        Verdict::Fix => match project_id {
            Some(id) => {
                let before = looks(r.as_mut(), ctx.now)
                    .await?
                    .sent_back
                    .get(&id.to_string())
                    .copied()
                    .unwrap_or(0);
                let held = before + 1 >= MAX_SENT_BACK;
                send_back(d, r.as_mut(), ctx, id, &note, user, held).await?;
                (FIX, held)
            }
            None => {
                withdraw(r.as_mut(), ctx, Some(frame.id), slot.id, "post_check").await?;
                (FIX, false)
            }
        },
    };
    r.ledger()
        .append(ledger_entry(
            ctx,
            action,
            "studio_slot",
            slot.id,
            json!({"revision": slot.revision, "project_id": project_id, "note": note,
                   "by": agent}),
        )?)
        .await?;
    r.commit().await?;
    let fix = i.verdict == Verdict::Fix;
    let told = fix && project_id.is_none() && tell_taken(d, ctx, &slot, &note).await?;
    Ok(PostCheckOut {
        slot_id: slot.id,
        verdict: i.verdict,
        project_id: project_id.filter(|_| fix),
        held,
        moved_to: None,
        told,
    })
}

/// The post `i` names with what stands behind it, when it can still be looked at.
async fn checkable(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    i: &PostCheckInput,
) -> Result<(Slot, Made), AppError> {
    let slot = r
        .studio()
        .get_slot(i.slot_id)
        .await?
        .ok_or_else(|| AppError::not_found("slot"))?;
    if slot.revision != i.expected_revision {
        return Err(AppError::conflict("slot revision changed"));
    }
    let attempts = r.studio().slot_evidence(slot.id).await?.0;
    if !withdrawable(&slot, &attempts) || slot.scheduled_at <= ctx.now {
        return Err(refused(
            "post_not_waiting",
            "the post is not waiting to go out any more",
        ));
    }
    let post = r
        .studio_posts()
        .get_post(slot.id)
        .await?
        .ok_or_else(|| AppError::not_found("planned post"))?;
    if post.created_at + SETTLES > ctx.now {
        return Err(refused(
            "just_made",
            "the post was only just made: whoever made it does not judge it. It is offered in a \
             later visit (jeeta_work_pending social_final_check)",
        ));
    }
    let made = made_by_agent(r, ctx.now, &slot, &mut None)
        .await?
        .ok_or_else(|| {
            refused(
                "not_an_agents_post",
                "a person made or approved this post: it stays as it is",
            )
        })?;
    Ok((slot, made))
}

fn refused(reason: &'static str, message: &str) -> AppError {
    AppError::conflict_with(message, json!({"reason": reason}))
}

/// The content `id` goes back to its maker with `note`; `held`: to a person.
async fn send_back(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: Uuid,
    note: &str,
    by: jt_tenancy::UserId,
    held: bool,
) -> Result<(), AppError> {
    let mut p = projects::load(r, id, None, true).await?;
    let loaded = content::studio::load(r, &p).await?;
    let pipeline = loaded.pipeline(&p, ctx.now);
    let withdrawn = withdraw_planned(r, ctx, &mut p).await?;
    content::studio::person::stand(
        &mut p,
        &pipeline,
        RedoItem {
            id: d.ids.uuid(),
            node: None,
            kind: RedoKind::Note,
            note: Some(note.to_owned()),
            by,
            at: ctx.now,
            answered_at: None,
        },
        withdrawn,
    );
    if held {
        p.refused = MAX_REFUSALS;
    }
    let p = projects::save(r, ctx, p, "content.area.redo").await?;
    if p.needs_agent(ctx.now) {
        wake::request(r, ctx, &[wake::CONTENT], wake::WakeReason::ContentRevision).await?;
    }
    Ok(())
}

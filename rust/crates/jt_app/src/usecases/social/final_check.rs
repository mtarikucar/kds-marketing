//! The second look (the owner, 26 December 2026: work of poor quality does not go out, and nobody
//! at the business reads every post before it does). A post an agent made and scheduled is read
//! once more, on a later visit, as a stranger would meet it: `work.pending` offers it
//! (`social_final_check`), `social.post_check` records what was found. A post found wanting is
//! taken back and its content goes back to its maker with what to fix; one nobody looked at still
//! goes out at its time, so a workspace whose agent stopped does not fall silent.
//!
//! A post that is out is looked at once more within two days, as its platform shows it
//! (cut, blurred, a wrong picture, a broken caption: what only the published post tells). Nothing
//! is taken back by an agent then: a problem goes to the people who run the workspace by email.
//!
//! With its good word the agent may leave what each picture shows in words (`alt_texts`): they go
//! out with the post for people who cannot see it.
//!
//! What was checked is read from the ledger: the slot at its revision, so a post whose piece
//! changed is looked at again.
use std::collections::{BTreeMap, BTreeSet};

use jt_capability::CapabilityId;
use jt_studio::{MaterialId, PlannedPost, PostFormat, Slot, SlotId};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use super::{
    schedule::{area_of, withdraw_planned, withdrawable},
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
        content::{self, posts::platform_name},
        ledger_entry,
        studio::{library, projects, publish, weekly_report, work::gated},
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

const ACTIONS: &str = "social.post_check.";
const GOOD: &str = "social.post_check.good";
const FIX: &str = "social.post_check.fix";
const PUBLISHED: &str = "social.published_check.";
const PUBLISHED_GOOD: &str = "social.published_check.good";
const PUBLISHED_FIX: &str = "social.published_check.fix";
const LEDGER_PAGE: u32 = 500;
/// How long a post that is out is offered for a look at it.
const PUBLISHED_FOR: Duration = Duration::hours(48);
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
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostCheckInput {
    pub slot_id: SlotId,
    pub expected_revision: u64,
    pub verdict: Verdict,
    /// What was looked at, or what is wrong and how to fix it.
    pub note: String,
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
    /// The post was already out, and the people who run the workspace were told what is wrong.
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
}

/// A post of a connected account that is out, as `social.own_post_image` takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PublishedPost {
    pub capability_id: CapabilityId,
    pub post_id: String,
    pub url: Option<Url>,
}

/// The looks recorded for the posts still ahead at `now`: the slots with their revision, and how
/// often each content was sent back.
#[derive(Default)]
struct Looks {
    seen: BTreeSet<(String, u64)>,
    sent_back: BTreeMap<String, usize>,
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

/// The content of `post` when an agent made it and no person took it over: what a person made,
/// released or approved is theirs, never sent back by an agent.
async fn agents_content(
    r: &mut dyn TenantRepos,
    slot: &Slot,
) -> Result<Option<ProductionProject>, AppError> {
    let Some(id) = area_of(r, slot.id).await? else {
        return Ok(None);
    };
    let Some(p) = r.studio_projects().get_project(id).await? else {
        return Ok(None);
    };
    let made_by_agent = !p.archived
        && p.packages.last().is_some_and(|k| {
            k.by.is_some()
                && k.released.is_none()
                && k.versions.iter().any(|v| v.slot_id == Some(slot.id))
        });
    if !made_by_agent
        || r.studio()
            .get_approval(ApprovalTarget::Slot(slot.id), slot.revision)
            .await?
            .is_some()
    {
        return Ok(None);
    }
    Ok(Some(p))
}

/// The posts that wait for a second look at `now`, the soonest first.
pub(crate) async fn due(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<DueCheck>, AppError> {
    let slots: BTreeMap<SlotId, Slot> = r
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
    let posts: Vec<PlannedPost> = r.studio_posts().list_posts().await?;
    let seen = looks(r, now).await?.seen;
    let mut out = Vec::new();
    for post in posts {
        let Some(slot) = slots.get(&post.slot_id) else {
            continue;
        };
        if post.retired.is_some()
            || post.publish_at <= now
            || post.created_at + SETTLES > now
            || seen.contains(&(slot.id.to_string(), slot.revision))
            || agents_content(r, slot).await?.is_none()
        {
            continue;
        }
        out.push(DueCheck {
            slot_id: slot.id,
            expected_revision: slot.revision,
            publish_at: post.publish_at,
            published: None,
        });
    }
    out.sort_by_key(|c| (c.publish_at, c.slot_id));
    Ok(out)
}

/// The posts that went out within [`PUBLISHED_FOR`] and nobody looked at since, the newest first.
pub(crate) async fn published(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<DueCheck>, AppError> {
    let out: Vec<_> = r
        .studio()
        .list_publications()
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
        // A story is on no list of the account's posts, and is gone in a day.
        let story = r
            .studio_posts()
            .get_post(slot.id)
            .await?
            .is_some_and(|post| post.format == PostFormat::Story);
        if !shown || story {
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
            Verdict::Good => PUBLISHED_GOOD,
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
        told,
    })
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
/// held for a person.
pub async fn post_check(d: &Deps, ctx: &Ctx, i: PostCheckInput) -> Result<PostCheckOut, AppError> {
    ctx.require(Permission::SocialWork)?;
    let agent = content::areas::agent(ctx)?;
    let user = match ctx.actor {
        jt_ledger::Actor::Agent { user_id, .. } | jt_ledger::Actor::Human { user_id } => user_id,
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
            return check_published(d, ctx, &i, &note, agent.0, post).await;
        }
        let (_, p) = checkable(r.as_mut(), ctx, &i).await?;
        drop(r);
        // A post waiting at its platform's scheduler is taken back there first, as for a person's
        // redo: cancelled here and still going out there would be the worst of both.
        if i.verdict == Verdict::Fix {
            let slots: Vec<SlotId> = p
                .packages
                .last()
                .map(|k| k.versions.iter().filter_map(|v| v.slot_id).collect())
                .unwrap_or_default();
            for slot in slots {
                publish::withdraw_for_person(d, ctx.workspace_id, slot, "content_redo").await?;
            }
        }
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    gated(r.as_mut(), ctx, &[Permission::SocialWork]).await?;
    r.studio_control().lock_control().await?;
    let (slot, p) = checkable(r.as_mut(), ctx, &i).await?;
    let project_id = p.id;
    let (action, held) = match i.verdict {
        Verdict::Good => {
            describe(r.as_mut(), ctx.now, &slot, i.alt_texts).await?;
            (GOOD, false)
        }
        Verdict::Fix => {
            let before = looks(r.as_mut(), ctx.now)
                .await?
                .sent_back
                .get(&project_id.to_string())
                .copied()
                .unwrap_or(0);
            let held = before + 1 >= MAX_SENT_BACK;
            send_back(d, r.as_mut(), ctx, project_id, &note, user, held).await?;
            (FIX, held)
        }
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
    Ok(PostCheckOut {
        slot_id: slot.id,
        verdict: i.verdict,
        project_id: (i.verdict == Verdict::Fix).then_some(project_id),
        held,
        told: false,
    })
}

/// The post `i` names with its content, when it can still be looked at.
async fn checkable(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    i: &PostCheckInput,
) -> Result<(Slot, ProductionProject), AppError> {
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
    let p = agents_content(r, &slot).await?.ok_or_else(|| {
        refused(
            "not_an_agents_post",
            "a person made or approved this post, or no agent's content stands behind it: it \
             stays as it is",
        )
    })?;
    Ok((slot, p))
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

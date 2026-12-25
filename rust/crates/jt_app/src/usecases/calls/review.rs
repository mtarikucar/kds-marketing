//! Quality: the workspace's card ([`scorecard_set`], `calls.scorecard_set`) and the review of one
//! call against it ([`review`], `calls.review`). Whoever reviews, a person or an agent, is held
//! to the same rules (`jt_calls::review`), and nobody reviews a call they held themselves. The
//! coaching note is shown on the call and handed to the worker with their next item
//! (`calls.next`, `coaching`), so what was missed on one call is known before the next one.

use std::collections::BTreeMap;

use jt_calls::{CallFact, CallId, CallState, Criterion, Mark, worker_of};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::{CallOut, desk_refused, ledger, reveals, view};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::calls::MAX_CALL_PAGE;
use crate::usecases::Deps;

/// How many of a worker's latest notes come with their next item, and how far back they are read.
const COACHING_NOTES: usize = 3;
const COACHING_DAYS: i64 = 30;

/// `calls.scorecard_set`: the whole card.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScorecardInput {
    pub criteria: Vec<Criterion>,
}

/// `calls.scorecard_set`'s answer: the card as it is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScorecardOut {
    pub criteria: Vec<Criterion>,
}

/// `calls.review`: a mark for every point of the card, and the coaching note.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewInput {
    pub marks: BTreeMap<String, Mark>,
    #[serde(default)]
    pub note: String,
}

/// A note a worker is handed with their next item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Coaching {
    pub call_id: CallId,
    pub score: u8,
    /// The labels of the points missed.
    pub missed: Vec<String>,
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

fn conflict(reason: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: json!({ "reason": reason }),
    }
}

/// Replaces the workspace's quality card (`VALIDATION` with `details.field` and
/// `details.reason`). Reviews written before keep the points they were judged by. Writes
/// `calls.scorecard_set` (the count). Needs `calls.manage`.
pub async fn scorecard_set(
    deps: &Deps,
    ctx: &Ctx,
    input: ScorecardInput,
) -> Result<ScorecardOut, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut policy = r.calls().policy().await?;
    policy.desk.scorecard = input.criteria;
    policy.desk.validate().map_err(desk_refused)?;
    let criteria = policy.desk.scorecard.clone();
    r.calls().set_policy(policy, ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.scorecard_set",
        ctx.workspace_id,
        json!({ "criteria": criteria.len() }),
    )
    .await?;
    r.commit().await?;
    Ok(ScorecardOut { criteria })
}

/// Judges call `id` against the workspace's card, or judges it again. Every point is marked
/// (`unmarked`, `unknown_criterion`, `nothing_marked`), a missed one comes with a note
/// (`note_required`), and a workspace without a card judges nothing (`no_scorecard`), each a
/// `VALIDATION`. `CONFLICT` for a call that is not over (`call_not_ended`), that nobody answered
/// (`not_answered`), whose person was erased (`person_erased`) or that the caller held
/// (`own_call`). Writes `calls.reviewed` (the score, never the note). Needs `calls.manage`.
pub async fn review(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: ReviewInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = r
        .calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    if session.state != CallState::Ended {
        return Err(conflict("call_not_ended", "the call is not over yet"));
    }
    if session.answered_at.is_none() {
        return Err(conflict("not_answered", "nobody answered the call"));
    }
    if session.counterpart_e164.is_empty() {
        return Err(conflict("person_erased", "the call's person was erased"));
    }
    let worker = worker_of(
        session.direction,
        session.agent_connection_id,
        &session.placed_by,
    );
    if worker.is_some() && worker == super::queue::worker_key(&ctx.actor).map(|(key, _)| key) {
        return Err(conflict("own_call", "somebody else reviews your call"));
    }
    let card = r.calls().policy().await?.desk.scorecard;
    let review = jt_calls::review(
        &card,
        &input.marks,
        &input.note,
        worker,
        ctx.actor.clone(),
        ctx.now,
    )
    .map_err(desk_refused)?;
    let score = review.score;
    session.review = Some(review);
    r.calls().update(session.clone(), ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.reviewed",
        id,
        json!({ "call_id": id, "score": score }),
    )
    .await?;
    r.commit().await?;
    let turns = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        r.calls().turns(id, None, MAX_CALL_PAGE).await?
    };
    Ok(CallOut {
        call: view(&session, reveals(ctx)),
        turns,
        dial: None,
    })
}

/// The latest notes of `worker`'s reviews, the newest first.
pub(super) async fn coaching(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    worker: &str,
) -> Result<Vec<Coaching>, AppError> {
    let since = ctx.now - Duration::days(COACHING_DAYS);
    let calls: Vec<CallFact> = r.calls().reviewed(worker, since).await?;
    let mut notes: Vec<Coaching> = calls
        .into_iter()
        .filter_map(|c| Some((c.id, c.review?)))
        .filter(|(_, review)| !review.note.is_empty())
        .map(|(call_id, review)| Coaching {
            call_id,
            score: review.score,
            missed: review
                .marks
                .into_iter()
                .filter(|m| m.mark == Mark::Missed)
                .map(|m| m.label)
                .collect(),
            note: review.note,
            at: review.at,
        })
        .collect();
    notes.sort_by_key(|n| std::cmp::Reverse(n.at));
    notes.truncate(COACHING_NOTES);
    Ok(notes)
}

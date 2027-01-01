//! The agent keeps every conversation: the owner is asked, the customer gets a line.

use super::*;

/// What a keep's task and note start with: the automatic replies ask the owner.
pub(super) const KEEP_TITLE: &str = "The automatic replies ask you";
/// The longest part of the model's summary a keep's task title shows, in characters (the note
/// keeps it whole, up to [`MAX_SUMMARY_CHARS`]).
pub(super) const MAX_TITLE_SUMMARY_CHARS: usize = 160;
/// The reason the response-time job asks the owner with ([`kept_overdue`]).
pub(super) const RESPONSE_OVERDUE: &str = "response_overdue";

/// What the model is told of a hand-over: the agent keeps every conversation (the workspace's
/// part, so it is cached with it).
pub(super) const KEEP_PART: &str = "\n# When you hand over\nIn this business you keep every conversation: \
`hand_over` asks the business about that one point, the customer is not told of it, and the \
conversation stays with you. Its `text` is your own answer to the customer's message: everything \
you can answer, and for that point, briefly, that you will confirm it and get back to them (unless \
the note on open points says otherwise). Never \
say when you will get back to them (no day, hour or length of time, not \"today\" or \"soon\"). You \
may regret a wait or a trouble the customer describes, but never state as fact what happened or \
admit a fault: you cannot see what happened. Never mention the team, a colleague or a person, and \
never say that anything was passed on. Then keep answering everything else yourself, as usual.\n";

/// What the model is told while the team was asked about points of this conversation that are
/// still open (`reasons`, their codes).
pub(super) fn keep_note(reasons: &[String]) -> String {
    format!(
        "The business was asked about points of this conversation that are still open ({}). \
         Those points are already with the business. When you can now answer one of them \
         yourself (the customer gave what was missing, or the request turns out to be standard \
         work the cards price), answer it with `reply` or `quote` as usual. Only when you still \
         cannot, use `hand_over` with the same reason (the server decides whether a line is still \
         owed for it), and never promise again in a `reply` that you will look into it or get \
         back to them. In that `hand_over`, the `text` answers only the other part of the \
         message, carries no promise to look into the point or get back (the customer already \
         has it; if one is still owed, the server asks you for it), and is empty when there is \
         nothing else to answer. Answer anything else the message asks with `reply`. Never say \
         when you will \
         get back to them (no day, hour or length of time, not \"today\" or \"soon\"), and never \
         state as fact what happened or admit a fault: you cannot see what happened.",
        reasons.join(", ")
    )
}

/// Whether a hand-over of `reason` that left the customer with nothing sends the server's holding
/// line ([`SAFE_LINE`], [`keep`]): every reason but an order's (its own lines speak).
pub(super) fn holds_the_line(reason: &str) -> bool {
    !reason.starts_with("order_")
}

/// How long after the server's holding line went to a conversation no other goes there
/// ([`holding_line`]): two automatic responders can never answer each other with it in a loop,
/// and a customer who keeps writing is not told the same promise on every message.
pub(super) const HOLDING_LINE_GAP: time::Duration = time::Duration::hours(1);

/// The server's holding line ([`SAFE_LINE`]) to conversation `c`, queued as the agent's automatic
/// message through the usual send fences, in its own savepoint (a failure undoes only the line and
/// the hand-over stands). Nothing when the line went there within [`HOLDING_LINE_GAP`] (however
/// many messages came since), when a person of the business or an agent's own reply wrote there
/// within it (someone is in the conversation: the promise would only talk over them), or while an
/// automatic reply of the conversation waits for approval (that answer is the customer's, and is
/// never superseded by this line). Answers the outbox row when one was queued.
pub(super) async fn holding_line(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    run_id: Option<Uuid>,
) -> Result<Option<Uuid>, AppError> {
    fixed_line(deps, ctx, r, c, run_id, SAFE_LINE, HOLDING_LINE_GAP, false).await
}

/// How long after a customer was told the business is closed they are not told again.
pub(super) const AWAY_LINE_GAP: time::Duration = time::Duration::hours(12);

/// A fixed text of the server's or the business's own, `text`, to conversation `c` as
/// [`holding_line`] says; once in `gap`, and also outside the working hours when `after_hours`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn fixed_line(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    run_id: Option<Uuid>,
    text: &str,
    gap: time::Duration,
    after_hours: bool,
) -> Result<Option<Uuid>, AppError> {
    let since = ctx.now - gap;
    let around = super::super::presence::Around::read(r, c, since).await?;
    if around.someone_wrote_since(ctx.now - HOLDING_LINE_GAP)
        || around.messages().iter().any(|m| {
            m.direction == Direction::Outbound && m.at >= since && m.body.trim() == text.trim()
        })
        // One that is on its way, or could not go, is not tried again either.
        || (after_hours && around.unbound_says(text, since))
    {
        return Ok(None);
    }
    let held = super::super::context::held_replies(r, ctx.now).await?;
    if held
        .iter()
        .any(|o| o.conversation_id == c.id && o.intent.get("auto_reply").is_some())
    {
        return Ok(None);
    }
    if let Err(e) = r.savepoint().await {
        warn(Some(ctx.workspace_id), e.code.as_str());
        return Ok(None);
    }
    let send = async {
        let send = replies::AutoSend {
            run_id: run_id.unwrap_or_else(|| deps.ids.uuid()),
            expected_generation: c.executor_generation,
            activity_revision: r.conversations().send_state(c.id).await?.activity_revision,
            quote: None,
            after_hours,
        };
        enqueue(deps, ctx, r, c, text, &send).await
    }
    .await;
    match send {
        Ok(queued) => {
            r.release_savepoint().await?;
            Ok(queued.ok())
        }
        Err(e) => {
            warn(Some(ctx.workspace_id), e.code.as_str());
            r.rollback_to_savepoint().await?;
            r.release_savepoint().await?;
            Ok(None)
        }
    }
}

/// The business's own words for a customer who writes while it is closed (`Away`), to conversation
/// `id` when its last message came since `since` outside its line's working hours: with or without
/// the automatic replies, which send the same line under the same gap. The customer is told, not
/// answered: the conversation stays owed. Answers whether the line was queued.
pub(crate) async fn away_line(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
    since: OffsetDateTime,
    text: &str,
) -> Result<bool, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let Some(c) = r.conversations().lock(id).await? else {
        return Ok(false);
    };
    if !AUTO_REPLY_KINDS.contains(&c.kind_key.as_str())
        || c.last_inbound_at.is_none_or(|at| at < since)
        || open_to_automatic(r.as_mut(), &c).await?.is_err()
    {
        return Ok(false);
    }
    let Some(capability) = r.capabilities().find(c.capability_id).await? else {
        return Ok(false);
    };
    if crate::usecases::calls::within_hours(&capability, ctx.now)? {
        return Ok(false);
    }
    let line = fixed_line(deps, ctx, r.as_mut(), &c, None, text, AWAY_LINE_GAP, true).await?;
    if line.is_none() {
        return Ok(false);
    }
    r.commit().await?;
    send_line(deps, ctx, line).await;
    Ok(true)
}

/// Whether owner item `item` is open: its task is, or it has none (the person had no journey).
pub(super) async fn item_open(r: &mut dyn TenantRepos, item: &OwnerItem) -> Result<bool, AppError> {
    Ok(match item.task_id {
        Some(task) => r
            .tasks()
            .get(task)
            .await?
            .is_some_and(|t| t.status == TaskStatus::Open),
        None => true,
    })
}

/// The agent keeps every conversation: where [`hand_over`] would give conversation `c` to a
/// person, it stays the agent's (its executor is never written), in the caller's transaction.
///
/// - **The owner is asked**, once per reason until they finish it: the owner item is claimed
///   first (`0056_auto_reply_owner_items`, one per conversation and reason), so of two runs at
///   once only one asks; then an open task on the person's journey ([`owner_task`]: the reason in
///   plain words and the model's summary cut short), the consult note on the journey
///   ([`consult_note`]: the summary whole, and why each refused draft of the run was refused)
///   and the owner's email notice, worded as "needs you" (`notices`). A person with no journey
///   gets an item with no task, which still marks the conversation and keeps repeats quiet. Again
///   for the same reason while the item is open: no task and no notice, and a consult note only
///   when drafts of this run were refused (each hand-over says its own why).
/// - **The customer is never told of it**: only the model's own answer goes to them, when it
///   passed the reply rules and the check ([`LineFate::Passed`]), queued as the agent's automatic message
///   (the capability's approval, hours and daily cap hold it as any other). Without one, nothing.
///   The model's line once per open item: the item keeps the line queued for it
///   (`owner_item_line`); while that line went out ([`item_line`]), a repeat of the point sends
///   only a text checked as an ordinary answer ([`LineFate::Passed`] `repeat`), else nothing
///   (`already_sent`). The server's own lines (the safe line, the order's) go every time.
/// - **What the agent may say is unchanged**: the text the server refused is never sent, the reply
///   rules, the check, the range, the quotes and the discount steps stay as they are; only the
///   holder of the conversation differs. The customer's next message is answered as any other.
///
/// Ledger `inbox.autoreply.needs_owner` (codes and ids: the run, the reason, who decided, the
/// task; `repeat`, `owner_notified: false` and `customer_told: false` when so; `customer_line`,
/// what the customer got: `sent`, `held` for approval, `repaired`, or why nothing went:
/// `already_sent` (the open item's line went out already), `empty`, `refused_by_judge`,
/// `refused_by_rule:<code>`, `unchecked`; and for a run's hand-over `images`,
/// how many of the customer's images the model was shown and how many it could not see;
/// `holding_line: true` when the customer got the server's holding line because nothing else went,
/// [`holds_the_line`]). Answers the outbox row of the line (or of the holding line), when one was
/// queued.
pub(super) async fn keep(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    h: HandOver<'_>,
) -> Result<Option<Uuid>, AppError> {
    keep_with(deps, ctx, r, c, h, true).await
}

/// [`keep`], with `hold` false for the paths that must stay plain (the give-up's last write and
/// the response-time job's ask): no holding line goes from them.
pub(super) async fn keep_with(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    h: HandOver<'_>,
    hold: bool,
) -> Result<Option<Uuid>, AppError> {
    let mut payload = json!({ "run_id": h.run_id, "reason": h.reason, "by": h.by.key() });
    let journey = super::super::active_or_latest_journey(r, c.person_id).await?;
    // The item's own key: its task's id when there is a journey to hold the task.
    let key = deps.ids.uuid();
    let fresh = OwnerItem {
        conversation_id: c.id,
        reason: h.reason.to_owned(),
        task_id: journey.as_ref().map(|_| TaskId::from(key)),
        created_at: ctx.now,
        line_outbox_id: None,
    };
    super::super::asked::close_answered(ctx, r, c.id).await?;
    // Claimed before anything is made: a run that loses finds the winner's item.
    let mut won = r.auto_reply().owner_item_insert(&fresh).await?;
    // When the owner was asked, so a hand-back does not run the same message again
    // (`mark_handed_back`); no generation: nothing to come back from.
    r.auto_reply()
        .handover_mark(c.id, None, ctx.now, None)
        .await?;
    let item = if won {
        fresh
    } else {
        let stored = stored_item(r, c.id, h.reason).await?;
        if item_open(r, &stored).await? {
            stored
        } else {
            // Its task is done: a new point, unless another run replaced it first.
            won = r
                .auto_reply()
                .owner_item_replace(&fresh, stored.task_id)
                .await?;
            if won {
                fresh
            } else {
                stored_item(r, c.id, h.reason).await?
            }
        }
    };
    // The consult note, on the journey: the model's summary of a new point, and why each draft
    // of the run was refused (for a repeat of the point too: each hand-over says its own why).
    if let Some(journey) = &journey
        && let Some(text) = consult_note(h.reason, h.summary.filter(|_| won), &h.why)
    {
        r.notes()
            .insert(Note {
                id: NoteId::from(deps.ids.uuid()),
                workspace_id: ctx.workspace_id,
                journey_id: journey.id,
                author: EventSource::System,
                text,
                at: ctx.now,
            })
            .await?;
    }
    if won {
        if let Some(journey) = &journey {
            owner_task(ctx, r, journey, &h, TaskId::from(key)).await?;
        }
        super::super::notices::queue_best_effort(
            deps,
            ctx,
            r,
            NoticeKind::HandedOver,
            c.id,
            format!("{}{}:{key}", super::super::notices::NEEDS_YOU, c.id),
            Some(h.reason),
        )
        .await?;
    } else {
        // The same point, still open: the owner knows.
        payload["repeat"] = json!(true);
        payload["owner_notified"] = json!(false);
    }
    // The model's line, once per open item: once the item's line went to the customer
    // (`item_line`: queued, sending, sent or unknown), a repeat of the point sends only a text that
    // passed the check without the hand-over fact (`repeat`): an answer to something else, never the
    // promise again (the check's general rule refuses a promise to look into it and write back
    // without that fact). A held line is superseded by the new one, and a refused or failed one
    // counts for nothing. A new item (its task done and the point raised again, or another reason)
    // may carry a line again. The server's own lines (the safe line, the order's) go every time.
    let told = h.by == By::Model && item_line(r, &item).await?;
    let may_go = match h.fate {
        LineFate::Passed { repeat, .. } => !told || repeat,
        _ => false,
    };
    let mut queued = None;
    let mut fate = h.fate.clone();
    if let Some(line) = h.line.map(str::trim).filter(|l| !l.is_empty() && may_go) {
        // One held automatic reply at a time, as for any automatic message.
        replies::supersede_held_auto(r, ctx, c.id).await?;
        let send = replies::AutoSend {
            run_id: h.run_id.unwrap_or_else(|| deps.ids.uuid()),
            expected_generation: c.executor_generation,
            activity_revision: r.conversations().send_state(c.id).await?.activity_revision,
            quote: None,
            after_hours: false,
        };
        match enqueue(deps, ctx, r, c, line, &send).await? {
            Ok(outbox) => {
                if h.by == By::Model && !told {
                    r.auto_reply()
                        .owner_item_line(c.id, h.reason, outbox)
                        .await?;
                }
                queued = Some(outbox);
            }
            // A send fence refused it (the capability's hours, its daily cap, …).
            Err(code) => fate = LineFate::Rule(code),
        }
    }
    // Never silence: a customer whose message got nothing above (no line, a line the rules or the
    // check refused, the open item's line already sent) gets the server's holding line
    // ([`holding_line`]).
    let holding = if hold
        && queued.is_none()
        && holds_the_line(h.reason)
        && h.line.map(str::trim) != Some(SAFE_LINE)
    {
        holding_line(deps, ctx, r, c, h.run_id).await?
    } else {
        None
    };
    if let Some(outbox) = holding {
        payload["holding_line"] = json!(true);
        // The holding line is the point's promise: a later line of the model's for the same open
        // item is a repeat, never a second first promise.
        if !told {
            r.auto_reply()
                .owner_item_line(c.id, h.reason, outbox)
                .await?;
        }
    }
    if queued.is_none() && holding.is_none() {
        payload["customer_told"] = json!(false);
    }
    // What the customer got (codes only): the line that went (held for approval first, whether a
    // repair brought it or not), or why none did.
    let held = match queued {
        Some(outbox) => r
            .outbox()
            .get(outbox)
            .await?
            .is_some_and(|o| o.state == "held"),
        None => false,
    };
    payload["customer_line"] = json!(match (&fate, queued) {
        (_, Some(_)) if held => "held".to_owned(),
        (LineFate::Passed { repaired: true, .. }, Some(_)) => "repaired".to_owned(),
        (_, Some(_)) => "sent".to_owned(),
        // A rule's or a send fence's refusal is named, a repeat's too.
        (LineFate::Rule(code), _) => format!("refused_by_rule:{code}"),
        _ if told => "already_sent".to_owned(),
        (LineFate::Passed { .. } | LineFate::Empty, _) => "empty".to_owned(),
        (LineFate::Judge, _) => "refused_by_judge".to_owned(),
        (LineFate::Unchecked, _) => "unchecked".to_owned(),
    });
    if let Some(images) = h.images {
        payload["images"] = json!({ "shown": images.shown, "unseen": images.unseen });
    }
    if let Some(task) = item.task_id {
        payload["task_id"] = json!(task);
    }
    record(
        r,
        ctx,
        "inbox.autoreply.needs_owner",
        "conversation",
        c.id,
        payload,
    )
    .await?;
    Ok(queued.or(holding))
}

/// The owner item of conversation `conversation` and `reason`, which a claim found taken.
pub(super) async fn stored_item(
    r: &mut dyn TenantRepos,
    conversation: ConversationId,
    reason: &str,
) -> Result<OwnerItem, AppError> {
    r.auto_reply()
        .owner_item(conversation, reason)
        .await?
        .ok_or_else(|| AppError::internal("an owner item its claim found"))
}

/// The owner's open task `id` of a keep ([`keep`]) on `journey`, in the caller's transaction: for
/// the journey's owner (the unassigned queue without one), due now, titled with the reason in
/// plain words and, when the model gave one, its summary cut short. The summary whole goes in the
/// consult note ([`consult_note`], written by [`keep`]).
pub(super) async fn owner_task(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    journey: &Journey,
    h: &HandOver<'_>,
    id: TaskId,
) -> Result<(), AppError> {
    let summary = h.summary.map(str::trim).filter(|s| !s.is_empty());
    let words = super::super::notices::reason_words(Some(h.reason));
    let title = match summary {
        Some(s) => format!(
            "{KEEP_TITLE}: {words} · {}",
            jt_knowledge::cut(s, MAX_TITLE_SUMMARY_CHARS)
        ),
        None => format!("{KEEP_TITLE}: {words}"),
    };
    let task = Task {
        id,
        workspace_id: ctx.workspace_id,
        journey_id: journey.id,
        title,
        due_at: ctx.now,
        assignee: journey.owner,
        status: TaskStatus::Open,
    };
    r.tasks().insert(task.clone()).await?;
    record(
        r,
        ctx,
        "inbox.task.created",
        "task",
        task.id,
        json!({ "journey_id": journey.id, "assignee": task.assignee }),
    )
    .await
}

/// The give-up's keep ([`take`]): the owner's item for `failed`, inside a savepoint; should even
/// that fail, only its ledger line, so the row still rests.
pub(super) async fn kept_plainly(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<(), AppError> {
    let failed = || HandOver {
        run_id: None,
        reason: "failed",
        by: By::Server,
        summary: None,
        line: None,
        fate: LineFate::Empty,
        images: None,
        why: Vec::new(),
    };
    let plain = json!({ "run_id": null, "reason": "failed", "by": By::Server.key() });
    if r.savepoint().await.is_err() {
        return record(
            r,
            ctx,
            "inbox.autoreply.needs_owner",
            "conversation",
            c.id,
            plain,
        )
        .await;
    }
    match keep_with(deps, ctx, r, c, failed(), false).await {
        Ok(_) => r.release_savepoint().await,
        Err(e) => {
            warn(Some(ctx.workspace_id), e.code.as_str());
            r.rollback_to_savepoint().await?;
            r.release_savepoint().await?;
            record(
                r,
                ctx,
                "inbox.autoreply.needs_owner",
                "conversation",
                c.id,
                plain,
            )
            .await
        }
    }
}

/// For the response-time job: an overdue conversation `c` the automatic replies serve is never
/// handed over, the agent keeps it. The owner is asked instead ([`RESPONSE_OVERDUE`], no line to
/// the customer), once for the customer's latest message, and not at all while an item of the
/// automatic replies is open on it already. `true` when the job is to leave the conversation be;
/// `false` for one the replies do not serve, which keeps the job's rule.
pub(crate) async fn kept_overdue(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<bool, AppError> {
    if served(deps, r, c.id).await?.is_none() {
        return Ok(false);
    }
    if !r.auto_reply().owner_items_open(c.id).await?.is_empty() {
        return Ok(true);
    }
    let since = c.last_inbound_at.unwrap_or(c.created_at);
    if r.auto_reply()
        .owner_item(c.id, RESPONSE_OVERDUE)
        .await?
        .is_some_and(|i| i.created_at >= since)
    {
        return Ok(true);
    }
    keep_with(
        deps,
        ctx,
        r,
        c,
        HandOver {
            run_id: None,
            reason: RESPONSE_OVERDUE,
            by: By::Server,
            summary: None,
            line: None,
            fate: LineFate::Empty,
            images: None,
            why: Vec::new(),
        },
        false,
    )
    .await?;
    Ok(true)
}

/// The model gave no answer (its call is recorded already, [`called`]): after a rate limit or an
/// outage the conversation is asked again (after the provider's wait, at most
/// [`AUTOREPLY_RETRY_MAX`]) until the row took [`AUTOREPLY_MAX_ATTEMPTS`] calls; after that
/// (`failed`), or for a refused request (`model_rejected`), the owner is asked when it is still
/// the agent's as it was.
pub(super) async fn failed(
    deps: &Deps,
    ctx: &Ctx,
    s: &Snapshot,
    error: ModelError,
) -> Result<Worked, AppError> {
    let id = s.conversation.id;
    let (reason, retry) = match error {
        ModelError::RateLimited { retry_after } => (
            "model_rate_limited",
            Some(
                retry_after
                    .unwrap_or(Duration::seconds(10))
                    .clamp(Duration::seconds(1), AUTOREPLY_RETRY_MAX),
            ),
        ),
        ModelError::Unavailable { .. } => ("model_unavailable", Some(Duration::seconds(10))),
        ModelError::Rejected { .. } => ("model_rejected", None),
    };
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let Some(mut row) = r.auto_reply().queue_lock(id).await? else {
        return Ok(Worked::Skipped);
    };
    record(
        r.as_mut(),
        ctx,
        "inbox.autoreply.failed",
        "conversation",
        id,
        json!({ "reason": reason, "attempt": row.attempts }),
    )
    .await?;
    if let Some(wait) = retry.filter(|_| row.attempts < AUTOREPLY_MAX_ATTEMPTS) {
        let at = ctx.now + wait;
        row.due_at = Some(row.due_at.map_or(at, |d| d.max(at)));
        row.lease_until = None;
        r.auto_reply().queue_save(&row).await?;
        r.commit().await?;
        return Ok(Worked::Retrying);
    }
    let c = r.conversations().lock(id).await?;
    let activity = r.conversations().send_state(id).await?.activity_revision;
    let still = c.as_ref().filter(|c| {
        c.executor_generation == s.generation
            && c.executor == Executor::Agent
            && c.state == ConvState::Ours
            && activity == s.activity_revision
    });
    let mut line = None;
    let worked = match still {
        Some(c) => {
            let reason = if reason == "model_rejected" {
                "model_rejected"
            } else {
                "failed"
            };
            line = hand_over(
                deps,
                ctx,
                r.as_mut(),
                c,
                HandOver {
                    run_id: None,
                    reason,
                    by: By::Server,
                    summary: None,
                    line: None,
                    fate: LineFate::Empty,
                    images: Some(s.images),
                    why: s.why.clone(),
                },
            )
            .await?;
            Worked::HandedOver
        }
        None => Worked::Skipped,
    };
    if row.due_at.is_some() && worked == Worked::Skipped {
        row.lease_until = None;
        row.attempts = 0;
        r.auto_reply().queue_save(&row).await?;
    } else {
        idle(r.as_mut(), row).await?;
    }
    r.commit().await?;
    send_line(deps, ctx, line).await;
    Ok(worked)
}

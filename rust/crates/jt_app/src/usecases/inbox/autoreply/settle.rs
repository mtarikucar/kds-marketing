//! What becomes of an answer: sent, held, quoted or handed over.

use super::*;

/// Who decided a hand-over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    Model,
    Server,
}

impl By {
    pub(super) fn key(self) -> &'static str {
        match self {
            By::Model => "model",
            By::Server => "server",
        }
    }
}

/// Step 3 (see `autoreply`'s docs).
pub(super) async fn settle(
    deps: &Deps,
    ctx: &Ctx,
    mut run: RunRow,
    s: &Snapshot,
    answer: ModelAnswer,
    verdict: Verdict,
    line: LineFate,
) -> Result<Worked, AppError> {
    let id = s.conversation.id;
    let run_id = run.id;
    let model = run.model.clone();
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let row = r.auto_reply().queue_lock(id).await?;
    let c = r.conversations().lock(id).await?;
    let activity = r.conversations().send_state(id).await?.activity_revision;
    run.outcome = RunOutcome::Skipped;
    run.reason = None;
    // The second check approved the discounted quote of the step-1 snapshot: a bargain that
    // moved since (its step, price or the customer's ask) is not sent, and the run is asked again.
    let bargain_moved = match (&answer.tool, &c) {
        (Some(ModelTool::Discount { .. }), Some(c)) if !s.human_priced => {
            let fresh = bargain(r.as_mut(), c, &s.policy, s.range, ctx.now).await?;
            fresh.as_ref().map(|b| (b.next, b.asked))
                != s.bargain.as_ref().map(|b| (b.next, b.asked))
        }
        _ => false,
    };
    // A person of the business wrote while the model was asked (an echo that came late, written
    // before the customer's message): nothing is sent, and the row waits for their silence.
    let quiet = match (&c, &row) {
        (Some(c), Some(row)) => {
            quiet_now(r.as_mut(), c, &s.policy, row.handed_back_at, ctx.now).await?
        }
        _ => None,
    };
    let changed = match &c {
        None => Some("conversation_gone"),
        Some(_) if row.is_none() => Some("withdrawn"),
        Some(c) if c.executor_generation != s.generation || c.executor != Executor::Agent => {
            Some("executor_changed")
        }
        Some(c) if c.state != ConvState::Ours => Some("not_ours"),
        // Before the activity: a person's message moves it too, and the row then waits for their
        // silence rather than running again at once.
        Some(_) if quiet.is_some() => Some("person_present"),
        Some(_) if activity != s.activity_revision => Some("activity_changed"),
        Some(_) if bargain_moved => Some("bargain_changed"),
        Some(_) => None,
    };
    if let Some(reason) = changed {
        run.reason = Some(reason.into());
        let mut row = row;
        if reason == "bargain_changed"
            && let Some(row) = row.as_mut()
        {
            row.due_at = Some(ctx.now);
        }
        if let (Some(until), Some(row)) = (quiet, row.as_mut())
            && reason == "person_present"
        {
            row.due_at = Some(until);
        }
        finish(r.as_mut(), row, &run).await?;
        record(
            r.as_mut(),
            ctx,
            "inbox.autoreply.skipped",
            "conversation",
            id,
            json!({ "run_id": run_id, "reason": reason }),
        )
        .await?;
        r.commit().await?;
        return Ok(Worked::Skipped);
    }
    let c = c.ok_or_else(|| AppError::internal("checked above"))?;
    let decided = decide(deps, ctx, r.as_mut(), s, &c, run_id, answer, verdict, line).await?;
    let usage = run.usage;
    run.outcome = decided.outcome;
    run.reason = decided.reason.clone();
    run.outbox_id = decided.outbox_id;
    run.quote_id = decided.quote_id;
    finish(r.as_mut(), row, &run).await?;
    match decided.outcome {
        RunOutcome::Replied => {
            record(
                r.as_mut(),
                ctx,
                "inbox.autoreply.replied",
                "conversation",
                id,
                json!({
                    "run_id": run_id,
                    "outbox_id": run.outbox_id,
                    "model": model,
                    "input_tokens": usage.input_tokens,
                    "output_tokens": usage.output_tokens,
                    "cache_write_tokens": usage.cache_write_tokens,
                    "cache_read_tokens": usage.cache_read_tokens,
                    "cost_micro_usd": usage.cost_micro_usd,
                }),
            )
            .await?
        }
        RunOutcome::Quoted => {
            let mut payload = json!({
                "run_id": run_id,
                "outbox_id": run.outbox_id,
                "quote_id": run.quote_id,
                "amount_minor": decided.amount_minor,
                "currency": s.currency,
                "model": model,
                "cost_micro_usd": usage.cost_micro_usd,
            });
            // Which bargaining step a discounted quote gave (codes only).
            if let Some(step) = decided
                .reason
                .as_deref()
                .and_then(|r| r.strip_prefix("discount_"))
            {
                payload["discount_step"] = json!(step);
            }
            record(
                r.as_mut(),
                ctx,
                "inbox.autoreply.quoted",
                "conversation",
                id,
                payload,
            )
            .await?
        }
        _ => {}
    }
    r.commit().await?;
    if let Some(pending) = decided.order {
        // The order row and the run commit first; the shop is asked with no lock held.
        return orders::call(deps, ctx, s, run, *pending).await;
    }
    if let Some(outbox) = decided.outbox_id {
        // The row's own fences and receipt settle it; a failure here is the outbox's to recover.
        if let Err(e) = replies::send_step(deps, ctx, outbox).await {
            warn(Some(ctx.workspace_id), e.code.as_str());
        }
    }
    Ok(match decided.outcome {
        RunOutcome::Replied | RunOutcome::Quoted | RunOutcome::Ordered => Worked::Answered,
        RunOutcome::HandedOver => Worked::HandedOver,
        _ => Worked::Skipped,
    })
}

/// Stores what became of run `run` and lets the queue row rest, unless a newer message made it
/// due again while the model was asked (then only its lease ends, for a new burst).
pub(super) async fn finish(
    r: &mut dyn TenantRepos,
    row: Option<QueueRow>,
    run: &RunRow,
) -> Result<(), AppError> {
    r.auto_reply().run_update(run).await?;
    match row {
        Some(mut row) if row.due_at.is_some() => {
            row.lease_until = None;
            row.attempts = 0;
            r.auto_reply().queue_save(&row).await
        }
        Some(row) => idle(r, row).await,
        None => Ok(()),
    }
}

/// What the server made of an answer.
pub(super) struct Decided {
    pub(super) outcome: RunOutcome,
    pub(super) reason: Option<String>,
    pub(super) outbox_id: Option<Uuid>,
    pub(super) quote_id: Option<Uuid>,
    pub(super) amount_minor: Option<i64>,
    /// An order to ask the shop for once the transaction commits.
    pub(super) order: Option<Box<orders::Pending>>,
}

impl Decided {
    pub(super) fn handed_over(reason: impl Into<String>, line: Option<Uuid>) -> Decided {
        Decided {
            outcome: RunOutcome::HandedOver,
            reason: Some(reason.into()),
            outbox_id: line,
            quote_id: None,
            amount_minor: None,
            order: None,
        }
    }
}

/// The server's rules over `answer` (see `autoreply`'s docs), then the second check's `verdict`, in
/// step 3's transaction; a hand-over's line goes out only when its `line` passed ([`line_fate`]).
#[allow(clippy::too_many_arguments)]
pub(super) async fn decide(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    s: &Snapshot,
    c: &Conversation,
    run_id: Uuid,
    answer: ModelAnswer,
    verdict: Verdict,
    line: LineFate,
) -> Result<Decided, AppError> {
    let year = ctx.now.year();
    let server = |reason: &'static str| HandOver {
        run_id: Some(run_id),
        reason,
        by: By::Server,
        summary: None,
        line: None,
        fate: LineFate::Empty,
        images: Some(s.images),
        why: s.why.clone(),
    };
    let tool = match (answer.stop, answer.tool) {
        (ModelStop::Refusal, _) => {
            let line = hand_over(deps, ctx, r, c, server("model_refused")).await?;
            return Ok(Decided::handed_over("model_refused", line));
        }
        (ModelStop::MaxTokens, _) => {
            let line = hand_over(deps, ctx, r, c, server("max_tokens")).await?;
            return Ok(Decided::handed_over("max_tokens", line));
        }
        (_, None) | (ModelStop::NoTool, _) => {
            let line = hand_over(deps, ctx, r, c, server("no_tool")).await?;
            return Ok(Decided::handed_over("no_tool", line));
        }
        (ModelStop::ToolUse, Some(tool)) => tool,
    };
    match tool {
        ModelTool::Reply { text } => {
            if let Err(refusal) = s.check(&text, year) {
                let kinds = part_kinds(&s.refused(&text, year));
                return server_refused_for(
                    deps,
                    ctx,
                    r,
                    s,
                    c,
                    run_id,
                    refusal.key(),
                    &kinds,
                    Some(Drafted::Reply),
                )
                .await;
            }
            if let Some(reason) = verdict.refusal() {
                return check_refused(deps, ctx, r, s, c, run_id, reason).await;
            }
            queue(deps, ctx, r, s, c, run_id, &text, None).await
        }
        ModelTool::Quote {
            amount,
            text,
            new_request,
            ..
        } => {
            let Some(journey) = super::super::active_or_latest_journey(r, c.person_id).await?
            else {
                return server_refused(deps, ctx, r, s, c, run_id, "no_journey").await;
            };
            let quoted = |reason: &'static str| (reason, Some(Drafted::Quote));
            // The journey's quotes as they are now, under the lock: a person's price stands, at
            // most [`MAX_QUOTES`], and never lower for the same request.
            let quotes = journey_quotes(r, journey.id).await?;
            if let Some(reason) = quote_refusal(s, &quotes, None, new_request) {
                let (reason, drafted) = quoted(reason);
                return server_refused_for(deps, ctx, r, s, c, run_id, reason, &[], drafted).await;
            }
            let amount_minor = match rules::check_quote(amount, &text, s.range, &s.cards, year) {
                Ok(minor) => minor,
                Err(refusal) => {
                    let (reason, drafted) = quoted(refusal.key());
                    return server_refused_for(deps, ctx, r, s, c, run_id, reason, &[], drafted)
                        .await;
                }
            };
            if let Some(reason) = quote_refusal(s, &quotes, Some(amount_minor), new_request) {
                let (reason, drafted) = quoted(reason);
                return server_refused_for(deps, ctx, r, s, c, run_id, reason, &[], drafted).await;
            }
            if let Some(reason) = verdict.refusal() {
                return check_refused(deps, ctx, r, s, c, run_id, reason).await;
            }
            let quote = QuoteRow {
                id: deps.ids.uuid(),
                workspace_id: ctx.workspace_id,
                created_at: ctx.now,
                quote: Quote {
                    journey_id: journey.id,
                    amount_minor,
                    currency: s.currency.clone(),
                    valid_until: ctx.now + Duration::days(i64::from(s.valid_days)),
                    file_ref: None,
                    channel: conversation_channel(&c.kind_key)
                        .ok_or_else(|| AppError::internal("a served conversation's channel"))?,
                    state: QuoteState::Sent,
                },
            };
            if quote.quote.validate().is_err() {
                return server_refused(deps, ctx, r, s, c, run_id, "quote_currency").await;
            }
            let mut decided = queue(deps, ctx, r, s, c, run_id, &text, Some(&quote)).await?;
            if decided.outcome == RunOutcome::Quoted {
                r.quotes().insert(quote.clone()).await?;
                record(
                    r,
                    ctx,
                    "inbox.quote.created",
                    "quote",
                    quote.id,
                    json!({"journey_id": journey.id, "person_id": c.person_id}),
                )
                .await?;
                decided.quote_id = Some(quote.id);
                decided.amount_minor = Some(amount_minor);
            }
            Ok(decided)
        }
        ModelTool::Discount { text } => {
            // A person on the team discussed the price: no discount; hand over on price.
            if s.human_priced {
                return server_refused_for(
                    deps,
                    ctx,
                    r,
                    s,
                    c,
                    run_id,
                    "human_quoted",
                    &[],
                    Some(Drafted::Discount),
                )
                .await;
            }
            let fresh = bargain(r, c, &s.policy, s.range, ctx.now).await?;
            // Never a hand-over for bargaining: no quote of its own to discount, the server's line
            // carries on without a price (a quote can follow on the next message).
            let Some(b) = fresh else {
                return queue(deps, ctx, r, s, c, run_id, NO_QUOTE_LINE, None).await;
            };
            // The customer did not bargain: the model's own line when it passes the rules, else
            // the best-price line.
            if !b.asked {
                let line = if !text.trim().is_empty() && s.check(&text, year).is_ok() {
                    text.trim()
                } else {
                    BEST_PRICE_LINE
                };
                return queue(deps, ctx, r, s, c, run_id, line, None).await;
            }
            // Nothing more to give: the best price, in words; never a hand-over for this.
            let Some((step, price)) = b.next else {
                return queue(deps, ctx, r, s, c, run_id, BEST_PRICE_LINE, None).await;
            };
            if let Some(reason) = verdict.refusal() {
                return server_refused(deps, ctx, r, s, c, run_id, reason).await;
            }
            let message = discount_message(&text, price, s, year);
            let quote = QuoteRow {
                id: deps.ids.uuid(),
                workspace_id: ctx.workspace_id,
                created_at: ctx.now,
                quote: Quote {
                    amount_minor: price,
                    valid_until: ctx.now + Duration::days(i64::from(s.valid_days)),
                    state: QuoteState::Sent,
                    ..b.current.quote.clone()
                },
            };
            let mut decided = queue(deps, ctx, r, s, c, run_id, &message, Some(&quote)).await?;
            if decided.outcome == RunOutcome::Quoted {
                r.quotes().insert(quote.clone()).await?;
                // One current price per journey: the discounted quote supersedes the last one.
                r.quotes()
                    .set_state(b.current.id, QuoteState::Expired)
                    .await?;
                record(
                    r,
                    ctx,
                    "inbox.quote.created",
                    "quote",
                    quote.id,
                    json!({"journey_id": quote.quote.journey_id, "person_id": c.person_id}),
                )
                .await?;
                decided.quote_id = Some(quote.id);
                decided.amount_minor = Some(price);
                decided.reason = Some(format!("discount_{step}"));
            }
            Ok(decided)
        }
        ModelTool::HandOver {
            reason,
            summary,
            text,
        } => {
            let reason = hand_over_reason(&reason);
            let line = hand_over(
                deps,
                ctx,
                r,
                c,
                HandOver {
                    run_id: Some(run_id),
                    reason,
                    by: By::Model,
                    summary: Some(&summary),
                    line: text.as_deref(),
                    fate: line,
                    images: Some(s.images),
                    why: s.why.clone(),
                },
            )
            .await?;
            if text.is_some()
                && let Some(why) = verdict.refusal()
            {
                // The line did not pass the check: it is not sent, the hand-over stands.
                record(
                    r,
                    ctx,
                    "inbox.autoreply.refused",
                    "conversation",
                    c.id,
                    json!({ "run_id": run_id, "reason": why }),
                )
                .await?;
            }
            Ok(Decided::handed_over(reason, line))
        }
        ModelTool::CreateOrder { fields, text } => {
            orders::decide(deps, ctx, r, s, c, run_id, fields, text, verdict).await
        }
    }
}

/// The most quotes the `quote` tool gives in one journey (a discount's step not counted): past
/// them the owner is asked (`quote_limit`).
pub(super) const MAX_QUOTES: usize = 3;

/// One of a journey's quotes given to the customer ([`journey_quotes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GivenQuote {
    pub(super) amount_minor: i64,
    /// A person of the business gave it (no automatic run of its own): their price stands.
    persons: bool,
    /// A step of the business's discount policy gave it (`discount`), not the `quote` tool.
    discount: bool,
}

/// Journey `journey`'s quotes given to the customer, oldest first: a quote a person sent, and an
/// automatic one once its message went out (or may have: sending, of unknown outcome); a held,
/// discarded or refused one is not.
pub(super) async fn journey_quotes(
    r: &mut dyn TenantRepos,
    journey: JourneyId,
) -> Result<Vec<GivenQuote>, AppError> {
    let mut quotes = r.quotes().list(journey).await?;
    quotes.sort_by_key(|q| (q.created_at, q.id));
    let mut given = Vec::new();
    for q in quotes {
        let amount_minor = q.quote.amount_minor;
        let Some(run) = r.auto_reply().run_by_quote(q.id).await? else {
            given.push(GivenQuote {
                amount_minor,
                persons: true,
                discount: false,
            });
            continue;
        };
        let Some(outbox) = run.outbox_id else {
            continue;
        };
        let Some(row) = r.outbox().get(outbox).await? else {
            continue;
        };
        let sent = match r.messages().get(row.message_id).await? {
            Some(m) => matches!(m.status, MsgStatus::Sent | MsgStatus::Delivered),
            None => false,
        };
        if sent || row.state == "sent" || row.state == "sending" || row.state == "unknown" {
            given.push(GivenQuote {
                amount_minor,
                persons: false,
                discount: run
                    .reason
                    .as_deref()
                    .is_some_and(|r| r.starts_with("discount_")),
            });
        }
    }
    Ok(given)
}

/// Why a quote of `amount_minor` for this customer may not go out (`new_request`: it prices a
/// request that changed since their last quote), as the journey's quotes stand (`quotes`): a
/// person's price stands (`human_quoted`: a person discussed the price, or gave a quote); past
/// [`MAX_QUOTES`] the owner is asked (`quote_limit`); for the same request, never below the last
/// price given (`requote_lower`: a lower one goes only through the discount policy). `None` when
/// it may.
pub(super) fn quote_refusal(
    s: &Snapshot,
    quotes: &[GivenQuote],
    amount_minor: Option<i64>,
    new_request: bool,
) -> Option<&'static str> {
    if s.human_priced || quotes.iter().any(|q| q.persons) {
        return Some("human_quoted");
    }
    if quotes.iter().filter(|q| !q.discount).count() >= MAX_QUOTES {
        return Some("quote_limit");
    }
    match (amount_minor, quotes.last()) {
        (Some(amount), Some(last)) if !new_request && amount < last.amount_minor => {
            Some("requote_lower")
        }
        _ => None,
    }
}

/// The second check did not allow a reply or a quote (`reason`), its one retry included
/// ([`work`]): ledger `inbox.autoreply.refused`, then the owner is asked; when it refused
/// (`judge_refused`), the customer gets [`SAFE_LINE`]. A check that could not be had asks the
/// owner as any refusal does.
#[allow(clippy::too_many_arguments)]
pub(super) async fn check_refused(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    s: &Snapshot,
    c: &Conversation,
    run_id: Uuid,
    reason: &'static str,
) -> Result<Decided, AppError> {
    record(
        r,
        ctx,
        "inbox.autoreply.refused",
        "conversation",
        c.id,
        json!({ "run_id": run_id, "reason": reason }),
    )
    .await?;
    let safe = (reason == "judge_refused").then_some(SAFE_LINE);
    let line = hand_over(
        deps,
        ctx,
        r,
        c,
        HandOver {
            run_id: Some(run_id),
            reason,
            by: By::Server,
            summary: None,
            line: safe,
            fate: if safe.is_some() {
                LineFate::Passed {
                    repaired: false,
                    repeat: false,
                }
            } else {
                LineFate::Empty
            },
            images: Some(s.images),
            why: s.why.clone(),
        },
    )
    .await?;
    Ok(Decided::handed_over(reason, line))
}

/// The server turned down what the model wrote: ledger `inbox.autoreply.refused`, then the
/// owner is asked with that reason.
pub(super) async fn server_refused(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    s: &Snapshot,
    c: &Conversation,
    run_id: Uuid,
    reason: &'static str,
) -> Result<Decided, AppError> {
    server_refused_for(deps, ctx, r, s, c, run_id, reason, &[], None).await
}

/// [`server_refused`] for a text whose refused parts are of `kinds` ([`part_kinds`]): the ledger
/// entry keeps the kinds (`refused`), never the text. When the refusal is of the run's draft, a
/// text of `drafted`, it is told in the owner's consult note with the run's other refusals
/// ([`Refused`]), once per draft.
#[allow(clippy::too_many_arguments)]
pub(super) async fn server_refused_for(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    s: &Snapshot,
    c: &Conversation,
    run_id: Uuid,
    reason: &'static str,
    kinds: &[&'static str],
    drafted: Option<Drafted>,
) -> Result<Decided, AppError> {
    let mut why = s.why.clone();
    if let Some(what) = drafted
        && !why
            .iter()
            .any(|r| r.draft == s.draft && r.what == what && matches!(r.by, RefusedBy::Rule { .. }))
    {
        let money = reason == rules::Refusal::QuoteTextMismatch.key()
            || kinds.iter().any(|k| !matches!(*k, "number" | "link"));
        why.push(Refused {
            draft: s.draft,
            what,
            by: RefusedBy::Rule {
                code: reason.to_owned(),
                money,
            },
        });
    }
    let mut payload = json!({ "run_id": run_id, "reason": reason });
    if !kinds.is_empty() {
        payload["refused"] = json!(kinds);
    }
    record(
        r,
        ctx,
        "inbox.autoreply.refused",
        "conversation",
        c.id,
        payload,
    )
    .await?;
    // The keep's line to the customer, when one was queued.
    let line = hand_over(
        deps,
        ctx,
        r,
        c,
        HandOver {
            run_id: Some(run_id),
            reason,
            by: By::Server,
            summary: None,
            line: None,
            fate: LineFate::Empty,
            images: Some(s.images),
            why,
        },
    )
    .await?;
    Ok(Decided::handed_over(reason, line))
}

/// Queues `text` (a reply, or `quote`'s message) as an automatic message. A send fence's refusal
/// (`FORBIDDEN` or `VALIDATION`) hands the conversation over with its reason.
#[allow(clippy::too_many_arguments)]
pub(super) async fn queue(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    s: &Snapshot,
    c: &Conversation,
    run_id: Uuid,
    text: &str,
    quote: Option<&QuoteRow>,
) -> Result<Decided, AppError> {
    // One held automatic reply at a time: an older one waiting for approval gives way.
    replies::supersede_held_auto(r, ctx, c.id).await?;
    let send = replies::AutoSend {
        run_id,
        expected_generation: s.generation,
        activity_revision: s.activity_revision,
        quote,
        after_hours: false,
    };
    match enqueue(deps, ctx, r, c, text, &send).await? {
        Ok(outbox) => Ok(Decided {
            outcome: if quote.is_some() {
                RunOutcome::Quoted
            } else {
                RunOutcome::Replied
            },
            reason: None,
            outbox_id: Some(outbox),
            quote_id: None,
            amount_minor: None,
            order: None,
        }),
        Err(reason) => {
            let line = hand_over(
                deps,
                ctx,
                r,
                c,
                HandOver {
                    run_id: Some(run_id),
                    reason: &reason,
                    by: By::Server,
                    summary: None,
                    line: None,
                    fate: LineFate::Empty,
                    images: Some(s.images),
                    why: s.why.clone(),
                },
            )
            .await?;
            Ok(Decided::handed_over(reason, line))
        }
    }
}

/// `replies::enqueue_in` for an automatic message in conversation `c`: `Ok(Ok(outbox id))` when it
/// is queued (or held), `Ok(Err(reason))` when a fence refused it, or before any fence when the
/// text does not fit one message of the conversation's channel (`text_too_long`,
/// [`rules::fits_channel`]: every automatic text, the server's own included, passes here).
pub(super) async fn enqueue(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    text: &str,
    send: &replies::AutoSend<'_>,
) -> Result<Result<Uuid, String>, AppError> {
    let id = c.id;
    if let Some(channel) = conversation_channel(&c.kind_key)
        && !rules::fits_channel(text, channel)
    {
        return Ok(Err(rules::Refusal::TextTooLong.key().to_owned()));
    }
    let input = replies::ReplyInput {
        template: None,
        image: None,
        files: Vec::new(),
        text: text.to_owned(),
        intent: SendIntent::Reply,
        request_key: None,
        subject: None,
        in_reply_to: None,
        references: vec![],
        cc: vec![],
        bcc: vec![],
        item_id: None,
        visibility: None,
    };
    match Box::pin(replies::enqueue_in(
        deps,
        ctx,
        r,
        replies::Target::Conversation(id),
        input,
        replies::Purpose::AutoReply(send),
    ))
    .await
    {
        Ok(replies::Enqueued::New(outbox)) => Ok(Ok(outbox)),
        Ok(replies::Enqueued::Existing(_)) => Err(AppError::internal(
            "an automatic message has no request key",
        )),
        Err(e) if matches!(e.code, ErrorCode::Forbidden | ErrorCode::Validation) => Ok(Err(e
            .details
            .get("reason")
            .and_then(|r| r.as_str())
            .unwrap_or("send_refused")
            .to_owned())),
        Err(e) => Err(e),
    }
}

/// A hand-over (see [`hand_over`]).
pub(super) struct HandOver<'a> {
    pub(super) run_id: Option<Uuid>,
    pub(super) reason: &'a str,
    pub(super) by: By,
    /// The model's summary for the person: kept as a journey note, nowhere else.
    pub(super) summary: Option<&'a str>,
    /// The model's own answer to the customer, sent when it was allowed.
    pub(super) line: Option<&'a str>,
    /// What became of the line before it is queued: only a [`LineFate::Passed`] one is.
    pub(super) fate: LineFate,
    /// The customer's images the run read, when the hand-over is a run's.
    pub(super) images: Option<Images>,
    /// The drafts of the run the server's rules or the check refused ([`Refused`]): told in the
    /// owner's consult note ([`consult_note`]), nowhere else.
    pub(super) why: Vec<Refused>,
}

/// The customer's images one run read: how many the model was shown, and how many it was told it
/// cannot see (a fetch that failed, ran out of time or size, or a photo on Instagram). Counts
/// only, for the owner's ledger entry (`needs_owner`, `images`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Images {
    pub(super) shown: u32,
    pub(super) unseen: u32,
}

/// What became of a hand-over's line to the customer before it was queued; ledger `needs_owner`
/// keeps it as `customer_line`, with what [`keep`] then did with a line that passed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LineFate {
    /// No line: the model wrote none, or the hand-over is the server's and has none of its own.
    Empty,
    /// A rule refused it: the reply rules' code, or a send fence's.
    Rule(String),
    /// The second check refused it.
    Judge,
    /// The second check could not be had.
    Unchecked,
    /// It may go out; `repaired` when a repair of the line brought it ([`work`]); `repeat` when it
    /// was checked without the hand-over fact, its point's open item having had its line already
    /// (then it may go out even so: it passed as an ordinary answer, [`keep`]).
    Passed { repaired: bool, repeat: bool },
}

/// Whether conversation `c` comes back to the assistant: a person is its executor only by an
/// automatic hand-over made before the agent kept every conversation (`row` holds the generation
/// it wrote, and the conversation is still at it: no take-over, no hand-back since), and no person
/// wrote to the customer after it, by `presence`'s rule (an automatic welcome or an instant answer
/// from the platform is no person's; a person's reply still on its way is).
pub(super) async fn reenters(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    row: &QueueRow,
) -> Result<bool, AppError> {
    if !matches!(c.executor, Executor::Human { .. })
        || row.auto_handed_generation != Some(c.executor_generation)
    {
        return Ok(false);
    }
    let Some(handed_at) = row.auto_handed_at else {
        return Ok(false);
    };
    let around = super::super::presence::Around::read(r, c, handed_at).await?;
    Ok(!around.person_wrote_after(handed_at))
}

/// For the response-time job: whether the customer's last message of served conversation `c` is
/// not waiting on a person at `now`: it is outside the reply window, or a run answered it (queued
/// a reply or a quote after it; a run that was skipped or gave up did not). `false` for a
/// conversation the automatic replies do not serve, which keeps the job's rule.
pub(crate) async fn not_waiting(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    let Some(at) = c.last_inbound_at else {
        return Ok(false);
    };
    if served(deps, r, c.id).await?.is_none() {
        return Ok(false);
    }
    if now - at >= REPLY_WINDOW {
        return Ok(true);
    }
    Ok(r.auto_reply().runs_sent_since(Some(c.id), None, at).await? > 0)
}

/// Where conversation `c` would go to a person (see `autoreply`'s docs), in the caller's
/// transaction: nobody is handed anything, the agent keeps the conversation and the owner is
/// asked instead ([`keep`]). Answers the outbox row of the model's own answer to the customer,
/// when one was queued.
pub(super) async fn hand_over(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    h: HandOver<'_>,
) -> Result<Option<Uuid>, AppError> {
    keep(deps, ctx, r, c, h).await
}

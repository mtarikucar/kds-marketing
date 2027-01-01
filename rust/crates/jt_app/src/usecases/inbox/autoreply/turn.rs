//! One conversation worked once: read, asked, checked and settled.

use super::*;

/// What step 1 read, for step 3 to compare.
pub(super) struct Snapshot {
    pub(super) conversation: Conversation,
    /// The conversation's channel: what one message of it may hold ([`rules::fits_channel`]).
    pub(super) channel: Channel,
    pub(super) generation: u32,
    pub(super) activity_revision: i64,
    pub(super) capability: Capability,
    pub(super) range: Range,
    pub(super) currency: String,
    pub(super) valid_days: u32,
    /// Every live card's text, for the link rule.
    pub(super) cards: String,
    /// A person on the team stated money in the journey ([`human_priced`]): no quote.
    pub(super) human_priced: bool,
    /// The bargaining discount's state in the journey ([`bargain`]); none while the workspace
    /// allows none or the journey has no current automatic quote.
    pub(super) bargain: Option<Bargain>,
    /// The workspace's setting, for the bargaining policy.
    pub(super) policy: AutoReply,
    /// The order tool is offered: a reply may ask for the payment method
    /// ([`rules::Reading::Ordering`]).
    pub(super) ordering: bool,
    /// The business named the payment method to this customer ([`names_payment`]): a reply may
    /// too, as while ordering.
    pub(super) paying: bool,
    /// The prices the business already gave this customer, in minor units ([`given_prices`]): a
    /// person's or a quote's, which a reply may state again.
    pub(super) known: Vec<i64>,
    /// The customer's latest messages ask about a price ([`asks_price`]).
    pub(super) asks_price: bool,
    /// The customer's images this run read ([`Images`]), counted once they were fetched.
    pub(super) images: Images,
    /// The amounts the price cards state, in minor units ([`price_card_amounts`]): a text that is
    /// not a quote may state them ([`CARD_PRICES`]); none while not [`Snapshot::cards_priced`].
    pub(super) card_prices: Vec<i64>,
    /// No price was given to this customer in the journey yet (by a person on the team, or a
    /// quote that went out): the cards' prices may be stated. Otherwise only the prices given may
    /// ([`GIVEN_PRICES`]).
    pub(super) cards_priced: bool,
    /// The journey's quotes given to the customer ([`journey_quotes`]), oldest first: how many
    /// the `quote` tool may still give ([`MAX_QUOTES`]) and the last price a new quote for the same
    /// request may not go below.
    pub(super) quotes: Vec<GivenQuote>,
    /// Which of the run's drafts is the answer now: its model call's number, from 1.
    pub(super) draft: u32,
    /// The drafts of this run the server's rules or the check refused, in order: what the owner's
    /// consult note tells ([`consult_note`]) and the last attempt is told ([`last_attempt_note`]).
    pub(super) why: Vec<Refused>,
}

impl Snapshot {
    /// How the model's reply is read ([`rules::check_reply_in`]).
    pub(super) fn reading(&self) -> rules::Reading {
        if self.ordering || self.paying {
            rules::Reading::Ordering
        } else {
            rules::Reading::Reply
        }
    }

    /// The amounts a text that is not a quote may state: the prices the business already gave
    /// this customer and the amounts its price cards state ([`CARD_PRICES`]), each once.
    pub(super) fn stateable(&self) -> Vec<i64> {
        let mut out: Vec<i64> = self
            .known
            .iter()
            .chain(&self.card_prices)
            .copied()
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The reply rules over `text` ([`rules::check_reply_known`]: a price the business already gave
    /// this customer, or one its price cards state, may be stated), that it passes nothing on
    /// ([`rules::passes_on`]) and that it fits one message of the channel ([`Snapshot::fits`]).
    pub(super) fn check(&self, text: &str, year: i32) -> Result<(), rules::Refusal> {
        rules::check_reply_known(text, &self.cards, year, self.reading(), &self.stateable())?;
        self.passes_on_or_long(text)
    }

    /// [`Snapshot::check`] with no amount allowed at all, the cards' and the customer's own
    /// included: the last attempt's reply ([`last_attempt_note`]).
    pub(super) fn check_strict(&self, text: &str, year: i32) -> Result<(), rules::Refusal> {
        rules::check_reply_in(text, &self.cards, year, self.reading())?;
        self.passes_on_or_long(text)
    }

    /// That `text` passes nothing on and fits one message of the channel.
    pub(super) fn passes_on_or_long(&self, text: &str) -> Result<(), rules::Refusal> {
        if rules::passes_on(text) {
            return Err(rules::Refusal::PassedOn);
        }
        if !self.fits(text) {
            return Err(rules::Refusal::TextTooLong);
        }
        Ok(())
    }

    /// Tells the run's current draft, a text of `what`, refused by the server's rules with `code`
    /// (`money`: it stated money), once per draft.
    pub(super) fn refused_by_rule(&mut self, what: Drafted, code: &str, money: bool) {
        let draft = self.draft;
        if self
            .why
            .iter()
            .any(|r| r.draft == draft && r.what == what && matches!(r.by, RefusedBy::Rule { .. }))
        {
            return;
        }
        self.why.push(Refused {
            draft,
            what,
            by: RefusedBy::Rule {
                code: code.to_owned(),
                money,
            },
        });
    }

    /// Whether `text` fits one message of the conversation's channel ([`rules::fits_channel`]).
    pub(super) fn fits(&self, text: &str) -> bool {
        rules::fits_channel(text, self.channel)
    }

    /// What of `text` the reply rules refuse ([`rules::refused_parts_known`]).
    pub(super) fn refused(&self, text: &str, year: i32) -> Vec<rules::RefusedPart> {
        rules::refused_parts_known(text, &self.cards, year, self.reading(), &self.stateable())
    }
}

/// Works conversation `id` of workspace `ws` at `now`; the customer's images are fetched only
/// until `deadline`.
pub async fn work(
    deps: &Deps,
    model: &Arc<dyn ReplyModel>,
    ws: WorkspaceId,
    id: ConversationId,
    now: OffsetDateTime,
    deadline: tokio::time::Instant,
) -> Result<Worked, AppError> {
    let ctx = system_ctx(ws, now);
    // The run's own clock: a repair, the last attempt or a line is asked for only while it and
    // its check still fit in the row's lease ([`run_time`]), whatever is left of the job's tick
    // (which bounds the images alone).
    let run_end = tokio::time::Instant::now() + run_time();
    match take(deps, &ctx, id).await? {
        Taken::No => return Ok(Worked::Skipped),
        Taken::GiveUp => return give_up(deps, &ctx, id).await,
        Taken::Go => {}
    }
    let (mut snapshot, mut request, looking) = match prepare(deps, &ctx, id).await? {
        Prepared::Ready(snapshot, request, looking) => (snapshot, *request, *looking),
        Prepared::Done(worked) => return Ok(worked),
    };
    // The customer's latest images, read now, without a lock, and held for this call only.
    let mut seen = see(deps, ws, &looking, deadline).await;
    // Every photo the run came to counts, each of a message that carries several too; an
    // earlier one left out for the limit was never looked at.
    let count = |kind: fn(&Seen) -> bool| {
        let n = seen.values().flatten().filter(|v| kind(v)).count();
        u32::try_from(n).unwrap_or(u32::MAX)
    };
    snapshot.images = Images {
        shown: count(|v| matches!(v, Seen::Image(_))),
        unseen: count(|v| matches!(v, Seen::Unseen)),
    };
    // A request that carries the customer's PDFs is counted first (its whole input, as the
    // provider counts it): over [`MAX_DOCUMENT_REQUEST_TOKENS`] it goes without them, the model
    // told they were too long to read; a count not had in time, likewise, told it cannot open
    // them.
    if carries_pdf(&seen) {
        request.history = history(
            &looking.messages,
            &seen,
            &looking.reactions,
            &looking.senders,
        );
        let left = deadline
            .saturating_duration_since(tokio::time::Instant::now())
            .min(COUNT_TIMEOUT);
        let counted = if left.is_zero() {
            None
        } else {
            tokio::time::timeout(left, model.count_tokens(&request))
                .await
                .ok()
                .and_then(Result::ok)
        };
        match counted {
            Some(n) if n <= MAX_DOCUMENT_REQUEST_TOKENS => {}
            Some(_) => {
                warn(Some(ws), "documents_too_long");
                without_pdfs(&mut seen, DOCUMENT_TOO_LONG);
            }
            None => {
                warn(Some(ws), "documents_uncounted");
                without_pdfs(&mut seen, DOCUMENT_NOTE);
            }
        }
    }
    request.history = history(
        &looking.messages,
        &seen,
        &looking.reactions,
        &looking.senders,
    );
    let mut answer = unlabelled(model.answer(&request).await);
    // Each model answer is a draft of its own, numbered as it was asked: a refusal of the one
    // that is the answer now is told by its number ([`Refused`]).
    let mut calls = 1;
    snapshot.draft = calls;
    let mut ctx = system_ctx(ws, deps.clock.now().max(now));
    // A request the provider refuses while it carries the customer's PDFs (an encrypted or
    // broken one gets past the byte checks) is asked once more without them, each told as one
    // the model cannot open; the refused call is a run of its own (`documents_rejected`), and
    // only a second refusal is `model_rejected`.
    if matches!(answer, Err(ModelError::Rejected { .. })) && carries_pdf(&seen) {
        called_as(
            deps,
            &ctx,
            model.model(),
            &snapshot,
            &answer,
            Some("documents_rejected"),
        )
        .await?;
        without_pdfs(&mut seen, DOCUMENT_NOTE);
        request.history = history(
            &looking.messages,
            &seen,
            &looking.reactions,
            &looking.senders,
        );
        answer = unlabelled(model.answer(&request).await);
        calls += 1;
        snapshot.draft = calls;
        ctx = system_ctx(ws, deps.clock.now().max(now));
    }
    drop(seen);
    let mut run = called(deps, &ctx, model.model(), &snapshot, &answer).await?;
    // The repairs. A reply the server's rules refuse only for numbers in no allowed form (of any
    // length) or for links is asked for again with a note naming those parts, at most
    // [`MAX_REPAIRS`] times. A reply that stated money the cards and the business never gave
    // (an amount, a currency, a number word, a money or payment word) gets one repair whose note
    // names nothing and asks for `quote`, a reply with the cards' prices alone, or `hand_over`;
    // any other answer to it is not sent. A discount that cannot be given, once. A usable new
    // answer takes the refused one's place, which is never sent: its row is `skipped`
    // (`repaired`) and the ledger names the kinds refused. An unusable one (an error, no tool,
    // after money a reply the rules refuse) ends the repairs, and the refused answer goes on to
    // be refused with its own reason. Every call is a row of its own (`called`), so the day's
    // limits and spend count each, and each repair is asked only while it and the check of its
    // answer fit within them, and within the run's own clock.
    let state_note = request.system_note.clone();
    let with_state = |note: String| match &state_note {
        Some(state) => format!("{state}\n{note}"),
        None => note,
    };
    let mut repairs = 0;
    // How many times the run asked again, every kind of repair counted: the ledger's `repair`.
    let mut asked = 0;
    let mut money_asked = false;
    while let Ok(current) = &answer {
        let Some(repair) = repair_note(current, &snapshot, ctx.now.year()) else {
            break;
        };
        if let (Some((code, _)), Some(tool)) = (&repair.refused, &current.tool) {
            snapshot.refused_by_rule(Drafted::of(tool), code, repair.money);
        }
        if repairs >= MAX_REPAIRS
            || money_asked
            || (repairs > 0 && repair.refused.is_none())
            || tokio::time::Instant::now() >= run_end
            || !room_for(deps, &ctx, &snapshot, 2).await?
        {
            break;
        }
        money_asked = repair.money;
        repairs += 1;
        asked += 1;
        request.system_note = Some(with_state(repair.note));
        let next = unlabelled(model.answer(&request).await);
        calls += 1;
        ctx = system_ctx(ws, deps.clock.now().max(now));
        let mut next_run = called(deps, &ctx, model.model(), &snapshot, &next).await?;
        let usable = matches!(&next, Ok(n) if n.stop == ModelStop::ToolUse && n.tool.is_some());
        // After money, only a quote, a hand-over or a reply the rules let through (the cards'
        // prices alone, or none) may take the refused answer's place.
        let allowed = !repair.money
            || match &next {
                Ok(ModelAnswer {
                    tool: Some(ModelTool::Quote { .. } | ModelTool::HandOver { .. }),
                    ..
                }) => true,
                Ok(ModelAnswer {
                    tool: Some(ModelTool::Reply { text }),
                    ..
                }) => snapshot.check(text, ctx.now.year()).is_ok(),
                _ => false,
            };
        let usable = usable && allowed;
        let mut r = deps.uow.tenant(ws).await?;
        if usable {
            run.outcome = RunOutcome::Skipped;
            run.reason = Some("repaired".into());
            r.auto_reply().run_update(&run).await?;
            if let Some((reason, kinds)) = &repair.refused {
                record(
                    r.as_mut(),
                    &ctx,
                    "inbox.autoreply.refused",
                    "conversation",
                    snapshot.conversation.id,
                    json!({
                        "run_id": run.id,
                        "reason": reason,
                        "refused": kinds,
                        "repair": asked,
                    }),
                )
                .await?;
            }
        } else if let Ok(n) = &next {
            // An answer with no tool call to it, or after money one the rules refuse: the
            // refused one goes on.
            next_run.outcome = RunOutcome::Skipped;
            next_run.reason = Some(
                if n.stop == ModelStop::ToolUse && n.tool.is_some() {
                    "repair_not_quote"
                } else {
                    "repair_unusable"
                }
                .into(),
            );
            r.auto_reply().run_update(&next_run).await?;
        }
        r.commit().await?;
        if !usable {
            break;
        }
        answer = next;
        snapshot.draft = calls;
        run = next_run;
    }
    // A hand-over's line as the model wrote it, before the rules cut it ([`line_fate`]).
    let mut raw_line = hand_over_line(&answer);
    let answer = answer.map(|a| safe_answer(a, &snapshot, ctx.now.year()));
    match answer {
        Ok(mut answer) => {
            // A hand-over of a point whose open item had its line already (`keep`, `item_line`)
            // repeats no promise: its text goes out only as an ordinary answer would, checked
            // without the hand-over fact, and it is never asked for again.
            let mut told = match &answer.tool {
                Some(ModelTool::HandOver { reason, .. }) => {
                    let reason = hand_over_reason(reason);
                    item_told(deps, ws, snapshot.conversation.id, reason).await?
                }
                _ => false,
            };
            let (mut verdict, objection) = judge(
                deps,
                model,
                &ctx,
                &mut snapshot,
                &answer,
                Judged::Usual(!told),
            )
            .await?;
            let mut asked_again = repairs > 0;
            // The check refused a reply or a quote: asked once more, told the objection and what
            // to do about its kind ([`check_repair`]), within the day's limits. A usable answer
            // takes the refused one's place and is checked as any; otherwise the refused one goes
            // on (to the last attempt, then the safe line and the owner, `decide`).
            if verdict == Verdict::Refused
                && matches!(
                    answer.tool,
                    Some(ModelTool::Reply { .. } | ModelTool::Quote { .. })
                )
                && tokio::time::Instant::now() < run_end
                && room_for(deps, &ctx, &snapshot, 2).await?
            {
                request.system_note = Some(with_state(check_repair(
                    objection.as_ref(),
                    snapshot.cards_priced,
                )));
                asked_again = true;
                asked += 1;
                let next = unlabelled(model.answer(&request).await);
                calls += 1;
                ctx = system_ctx(ws, deps.clock.now().max(now));
                let mut next_run = called(deps, &ctx, model.model(), &snapshot, &next).await?;
                let mut r = deps.uow.tenant(ws).await?;
                match next {
                    Ok(n) if n.stop == ModelStop::ToolUse && n.tool.is_some() => {
                        run.outcome = RunOutcome::Skipped;
                        run.reason = Some("repaired".into());
                        r.auto_reply().run_update(&run).await?;
                        record(
                            r.as_mut(),
                            &ctx,
                            "inbox.autoreply.refused",
                            "conversation",
                            snapshot.conversation.id,
                            json!({
                                "run_id": run.id,
                                "reason": "judge_refused",
                                "repair": asked,
                            }),
                        )
                        .await?;
                        r.commit().await?;
                        raw_line = hand_over_line(&Ok(n.clone()));
                        answer = safe_answer(n, &snapshot, ctx.now.year());
                        snapshot.draft = calls;
                        run = next_run;
                        verdict = judge(
                            deps,
                            model,
                            &ctx,
                            &mut snapshot,
                            &answer,
                            Judged::Usual(true),
                        )
                        .await?
                        .0;
                    }
                    Ok(_) => {
                        next_run.outcome = RunOutcome::Skipped;
                        next_run.reason = Some("repair_unusable".into());
                        r.auto_reply().run_update(&next_run).await?;
                        r.commit().await?;
                    }
                    Err(_) => r.commit().await?,
                }
            }
            // The last attempt before the owner is asked: a reply or a quote still refused (by
            // the check, or by the rules after their repairs) is asked for once more, told every
            // refusal of the run and asked only for the standard's next question or what the
            // cards state, with no price and no promise ([`last_attempt_note`]). A `reply` the
            // rules let through with no amount at all takes the refused answer's place and is
            // checked with no price allowed; a `hand_over` (the request is outside the standard)
            // takes it as the model's own. Anything else is not used, and the refused answer goes
            // on to the safe line and the owner as before.
            if let Some((code, money)) = still_refused(&answer, verdict, &snapshot, ctx.now.year())
                && tokio::time::Instant::now() < run_end
                && room_for(deps, &ctx, &snapshot, 2).await?
            {
                if let Some(tool) = &answer.tool
                    && verdict != Verdict::Refused
                {
                    snapshot.refused_by_rule(Drafted::of(tool), code, money);
                }
                request.system_note = Some(with_state(last_attempt_note(&snapshot.why)));
                asked_again = true;
                asked += 1;
                let next = unlabelled(model.answer(&request).await);
                calls += 1;
                ctx = system_ctx(ws, deps.clock.now().max(now));
                let mut next_run = called(deps, &ctx, model.model(), &snapshot, &next).await?;
                let year = ctx.now.year();
                let fit = match &next {
                    Ok(n) if n.stop == ModelStop::ToolUse => match &n.tool {
                        Some(ModelTool::Reply { text }) => {
                            match snapshot.check_strict(text, year) {
                                Ok(()) => true,
                                Err(refusal) => {
                                    let money = states_money_parts(&rules::refused_parts(
                                        text,
                                        &snapshot.cards,
                                        year,
                                    ));
                                    snapshot.why.push(Refused {
                                        draft: calls,
                                        what: Drafted::Reply,
                                        by: RefusedBy::Rule {
                                            code: refusal.key().to_owned(),
                                            money,
                                        },
                                    });
                                    false
                                }
                            }
                        }
                        Some(ModelTool::HandOver { .. }) => true,
                        _ => false,
                    },
                    _ => false,
                };
                let mut r = deps.uow.tenant(ws).await?;
                match next {
                    Ok(n) if fit => {
                        run.outcome = RunOutcome::Skipped;
                        run.reason = Some("repaired".into());
                        r.auto_reply().run_update(&run).await?;
                        let mut payload = json!({
                            "run_id": run.id,
                            "reason": code,
                            "repair": asked,
                            "last_attempt": true,
                        });
                        // A reply the rules refused: the kinds of what they refused, never the
                        // words.
                        if let Some(ModelTool::Reply { text }) = &answer.tool
                            && verdict != Verdict::Refused
                        {
                            let kinds = part_kinds(&snapshot.refused(text, year));
                            if !kinds.is_empty() {
                                payload["refused"] = json!(kinds);
                            }
                        }
                        record(
                            r.as_mut(),
                            &ctx,
                            "inbox.autoreply.refused",
                            "conversation",
                            snapshot.conversation.id,
                            payload,
                        )
                        .await?;
                        r.commit().await?;
                        raw_line = hand_over_line(&Ok(n.clone()));
                        answer = match n.tool {
                            Some(ModelTool::HandOver { .. }) => safe_answer(n, &snapshot, year),
                            _ => n,
                        };
                        snapshot.draft = calls;
                        run = next_run;
                        // A hand-over of a point whose open item had its line already repeats no
                        // promise, as for the first answer.
                        if let Some(ModelTool::HandOver { reason, .. }) = &answer.tool {
                            let reason = hand_over_reason(reason);
                            told = item_told(deps, ws, snapshot.conversation.id, reason).await?;
                        }
                        let judged = match answer.tool {
                            Some(ModelTool::Reply { .. }) => Judged::NoPrice,
                            _ => Judged::Usual(!told),
                        };
                        verdict = judge(deps, model, &ctx, &mut snapshot, &answer, judged)
                            .await?
                            .0;
                    }
                    Ok(_) => {
                        next_run.outcome = RunOutcome::Skipped;
                        next_run.reason = Some("repair_unusable".into());
                        r.auto_reply().run_update(&next_run).await?;
                        r.commit().await?;
                    }
                    Err(_) => r.commit().await?,
                }
            }
            let year = ctx.now.year();
            let mut line = line_fate(raw_line.as_deref(), &answer, verdict, &snapshot, year, told);
            if let LineFate::Rule(code) = &line {
                let money = raw_line
                    .as_deref()
                    .is_some_and(|l| states_money_parts(&snapshot.refused(l, year)));
                snapshot.refused_by_rule(Drafted::Line, code, money);
            }
            // A hand-over's line the rules or the check refused (or none, for a reason the
            // customer must hear from) is asked for once more, with why: only when the run asked
            // nothing again yet, within the run's own clock and the day's limits. A usable new line
            // takes the refused one's place, under the same hand-over, and is checked as any;
            // otherwise the hand-over goes on silently. The call is a run of its own.
            let repair = match &answer.tool {
                Some(ModelTool::HandOver { reason, .. }) if !asked_again && !told => line_repair(
                    reason,
                    &line,
                    raw_line.as_deref(),
                    objection.as_ref().and_then(|o| o.reason.as_deref()),
                    &snapshot,
                    year,
                ),
                _ => None,
            };
            if let Some(repair) = repair
                && tokio::time::Instant::now() < run_end
                && room_for(deps, &ctx, &snapshot, 2).await?
            {
                request.system_note = Some(with_state(repair.note));
                let next = unlabelled(model.answer(&request).await);
                calls += 1;
                ctx = system_ctx(ws, deps.clock.now().max(now));
                let mut next_run = called(deps, &ctx, model.model(), &snapshot, &next).await?;
                let mut r = deps.uow.tenant(ws).await?;
                let fresh = next.as_ref().ok().and_then(new_line);
                match (fresh, answer.tool.take()) {
                    (
                        Some(text),
                        Some(ModelTool::HandOver {
                            reason, summary, ..
                        }),
                    ) => {
                        run.outcome = RunOutcome::Skipped;
                        run.reason = Some("repaired".into());
                        r.auto_reply().run_update(&run).await?;
                        if let Some(mut payload) = repair.refused {
                            payload["run_id"] = json!(run.id);
                            record(
                                r.as_mut(),
                                &ctx,
                                "inbox.autoreply.refused",
                                "conversation",
                                snapshot.conversation.id,
                                payload,
                            )
                            .await?;
                        }
                        r.commit().await?;
                        let usage = next.map(|n| n.usage).unwrap_or_default();
                        raw_line = Some(text.clone());
                        answer = safe_answer(
                            ModelAnswer {
                                tool: Some(ModelTool::HandOver {
                                    reason,
                                    summary,
                                    text: Some(text),
                                }),
                                stop: ModelStop::ToolUse,
                                usage,
                            },
                            &snapshot,
                            ctx.now.year(),
                        );
                        snapshot.draft = calls;
                        run = next_run;
                        verdict = judge(
                            deps,
                            model,
                            &ctx,
                            &mut snapshot,
                            &answer,
                            Judged::Usual(true),
                        )
                        .await?
                        .0;
                        line = match line_fate(
                            raw_line.as_deref(),
                            &answer,
                            verdict,
                            &snapshot,
                            ctx.now.year(),
                            false,
                        ) {
                            LineFate::Passed { .. } => LineFate::Passed {
                                repaired: true,
                                repeat: false,
                            },
                            other => other,
                        };
                        if let LineFate::Rule(code) = &line {
                            let money = raw_line.as_deref().is_some_and(|l| {
                                states_money_parts(&snapshot.refused(l, ctx.now.year()))
                            });
                            snapshot.refused_by_rule(Drafted::Line, code, money);
                        }
                    }
                    (_, tool) => {
                        answer.tool = tool;
                        if next.is_ok() {
                            next_run.outcome = RunOutcome::Skipped;
                            next_run.reason = Some("repair_unusable".into());
                            r.auto_reply().run_update(&next_run).await?;
                        }
                        r.commit().await?;
                    }
                }
            }
            drop(request);
            settle(deps, &ctx, run, &snapshot, answer, verdict, line).await
        }
        Err(error) => failed(deps, &ctx, &snapshot, error).await,
    }
}

/// `text` without any line the history's sender lines open with ([`BY_ASSISTANT`] and the
/// others: `[The business's message…]`) at its start: a line the server writes for the model,
/// which it may copy, and which must never reach a customer.
pub(super) fn without_sender_line(text: &str) -> String {
    let mut rest = text.trim_start();
    // Each such line closes on its own line (a colon after it is the label's too); one never
    // closed is the model's own words.
    while let Some(label) = SENDER_LINE_STARTS
        .iter()
        .find_map(|start| rest.strip_prefix(start))
    {
        let line = label.split('\n').next().unwrap_or_default();
        match line.find(']') {
            Some(close) => {
                let after = &label[close + 1..];
                let after = after.strip_prefix(':').unwrap_or(after);
                rest = after.trim_start();
            }
            None => break,
        }
    }
    rest.to_owned()
}

/// How every sender line of the history starts ([`sender_label`]), and the same with the
/// typographic apostrophe a model may write it with.
pub(super) const SENDER_LINE_STARTS: [&str; 2] =
    ["[The business's message", "[The business\u{2019}s message"];

/// The model's `answer` with every text it would send cleared of a leading sender line
/// ([`without_sender_line`]), whichever tool carries it.
pub(super) fn unlabelled(
    answer: Result<ModelAnswer, ModelError>,
) -> Result<ModelAnswer, ModelError> {
    answer.map(|mut a| {
        match &mut a.tool {
            Some(
                ModelTool::Reply { text }
                | ModelTool::Quote { text, .. }
                | ModelTool::CreateOrder { text, .. }
                | ModelTool::Discount { text },
            ) => *text = without_sender_line(text),
            Some(ModelTool::HandOver { text, .. }) => {
                *text = text
                    .as_deref()
                    .map(without_sender_line)
                    .filter(|t| !t.trim().is_empty());
            }
            None => {}
        }
        a
    })
}

//! The setting, its prices and standard text, and which conversation is due an answer when.

use super::*;

/// Why the automatic replies are off for the workspace as a whole: no model configured
/// (`no_key`), or on but missing the price range or the standard card's text
/// (`standard_missing`). `None` while they are on, or simply switched off.
pub(crate) fn off_reason(
    model_on: bool,
    settings: &KnowledgeSettings,
    cards: &[jt_knowledge::Card],
) -> Option<&'static str> {
    if !model_on {
        return Some("no_key");
    }
    let auto = settings.auto_reply.as_ref()?;
    if auto.capability_ids.is_empty() {
        return None;
    }
    (auto.price.is_none() || standard_text(cards).is_none()).then_some("standard_missing")
}

/// The standard card's text, when it has any.
pub(super) fn standard_text(cards: &[jt_knowledge::Card]) -> Option<&str> {
    cards
        .iter()
        .find(|c| c.is_live() && c.key.as_deref() == Some(REPLY_STANDARD.0))
        .map(|c| c.body.trim())
        .filter(|b| !b.is_empty())
}

/// The amounts the price cards write with a currency (`Live::price_texts`,
/// [`rules::currency_amounts`]: never a number without one, a percent or an amount in words), in
/// minor units, each once: of money, what a text that is not a quote may state besides the prices
/// the business already gave the customer ([`CARD_PRICES`]).
pub(super) fn price_card_amounts(live: &Live, year: i32) -> Vec<i64> {
    let mut out: Vec<i64> = live
        .price_texts()
        .into_iter()
        .flat_map(|text| rules::currency_amounts(text, year))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The reply rules an agent's own message to a customer is held to (`inbox.reply`, an agent
/// writing, never a person and never the automatic replies, which keep theirs): on a channel the
/// automatic replies serve ([`AUTO_REPLY_KINDS`]), no price but one the business already gave this
/// customer or its price cards state, no discount or money word, no link the cards lack
/// ([`rules::check_written`]); the payment words are allowed once the business named the payment
/// method. The same rules as the automatic replies, so that whichever agent sits in the inbox a
/// customer is told nothing of money the business did not give. A price is given by a quote
/// (`inbox.quotes_send`), which keeps the owner's range. Refused: `VALIDATION` with the reason
/// (`price_not_in_cards`, `link_not_in_cards`) and the refused words.
pub(crate) async fn agent_text_rules(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    text: &str,
    now: time::OffsetDateTime,
) -> Result<(), AppError> {
    if text.trim().is_empty() || !AUTO_REPLY_KINDS.contains(&c.kind_key.as_str()) {
        return Ok(());
    }
    let live = Live::read(r).await?;
    let year = now.year();
    let messages = r.messages().recent(c.id, MAX_HISTORY).await?;
    let journey = r.journeys().open_for(c.person_id).await?;
    let from = [
        journey.as_ref().map(|j| j.opened_at),
        messages.first().map(|m| m.at),
    ]
    .into_iter()
    .flatten()
    .min()
    .unwrap_or(now);
    let around = super::super::presence::Around::read(r, c, from).await?;
    let quotes = match &journey {
        Some(j) => journey_quotes(r, j.id).await?,
        None => Vec::new(),
    };
    let notes = customer_notes(r, c).await?;
    let quoted: Vec<i64> = quotes.iter().map(|q| q.amount_minor).collect();
    let mut known = given_prices(&around, &notes, &quoted, year);
    if let Some(live) = &live {
        known.extend(price_card_amounts(live, year));
    }
    known.sort_unstable();
    known.dedup();
    let reading = if names_payment(&messages, &notes) {
        rules::Reading::Ordering
    } else {
        rules::Reading::Reply
    };
    let cards = live.as_ref().map(Live::card_texts).unwrap_or_default();
    match rules::check_written(text, &cards, year, reading, &known) {
        Ok(()) => Ok(()),
        Err(refusal) => {
            let (reason, message) = if refusal == rules::Refusal::LinkInReply {
                (
                    "link_not_in_cards",
                    "the text carries a link the knowledge cards do not hold",
                )
            } else {
                (
                    "price_not_in_cards",
                    "the text states money the business did not give this customer: send a \
                     price with inbox.quotes_send",
                )
            };
            let words: Vec<String> =
                rules::refused_parts_known(text, &cards, year, reading, &known)
                    .into_iter()
                    .map(|p| p.text)
                    .collect();
            Err(AppError::validation(
                message,
                json!({"field":"text","reason":reason,"refused":words}),
            ))
        }
    }
}

/// The capabilities the automatic replies answer on now: none while the model is missing, the
/// setting is off, or the range or the standard card is missing.
pub(crate) async fn serving(deps: &Deps, r: &mut dyn TenantRepos) -> Result<Vec<Uuid>, AppError> {
    if deps.connectors.reply_model().is_none() {
        return Ok(Vec::new());
    }
    let Some(settings) = r.knowledge().settings().await? else {
        return Ok(Vec::new());
    };
    let Some(auto) = settings.auto_reply.as_ref().filter(|a| a.price.is_some()) else {
        return Ok(Vec::new());
    };
    if auto.capability_ids.is_empty() {
        return Ok(Vec::new());
    }
    let cards = r.knowledge().cards().await?;
    if standard_text(&cards).is_none() {
        return Ok(Vec::new());
    }
    Ok(auto.capability_ids.clone())
}

// ---------------------------------------------------------------------------------------------
// Scheduling
// ---------------------------------------------------------------------------------------------

/// Whether conversation `c` may be answered automatically now, by the setting `auto`: `Err` with
/// the code of the first condition that fails. The caller holds the workspace's inbox lock.
pub(super) async fn eligible(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    auto: &AutoReply,
) -> Result<Result<(), &'static str>, AppError> {
    if public_channel_for_kind(&c.kind_key).is_some()
        || !AUTO_REPLY_KINDS.contains(&c.kind_key.as_str())
    {
        return Ok(Err("not_served"));
    }
    if !auto.serves(c.capability_id.as_uuid()) || auto.price.is_none() {
        return Ok(Err("setting_off"));
    }
    if let Err(reason) = open_to_automatic(r, c).await? {
        return Ok(Err(reason));
    }
    if !crate::usecases::modules::installed(r, "inbox").await? {
        return Ok(Err("inbox_removed"));
    }
    if !crate::usecases::modules::missing_for(r, "inbox")
        .await?
        .is_empty()
    {
        return Ok(Err("inbox_unavailable"));
    }
    if standard_text(&r.knowledge().cards().await?).is_none() {
        return Ok(Err("standard_missing"));
    }
    Ok(Ok(()))
}

/// Whether conversation `c` may get an automatic message at all, whoever's words it is: it waits
/// for the business, no person took it over, and its customer is still there. `Err` with the code
/// of the first condition that fails.
pub(super) async fn open_to_automatic(
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<Result<(), &'static str>, AppError> {
    if c.executor != Executor::Agent {
        return Ok(Err("executor_changed"));
    }
    if c.state != ConvState::Ours {
        return Ok(Err("not_ours"));
    }
    if r.workspace().get().await?.status != WorkspaceStatus::Active {
        return Ok(Err("workspace_inactive"));
    }
    let Some(person) = r.people().get(c.person_id).await? else {
        return Ok(Err("person_gone"));
    };
    if person.erased_at.is_some() || person.merged_into.is_some() {
        return Ok(Err("person_gone"));
    }
    if super::super::active_or_latest_journey(r, c.person_id)
        .await?
        .is_some_and(|j| j.status == JourneyStatus::Lost)
    {
        return Ok(Err("journey_lost"));
    }
    Ok(Ok(()))
}

/// Whether the automatic replies will answer conversation `c` themselves (served, `ours` and the
/// agent's): only then is it kept from the agents' work (`pending_in`). The assistant answers
/// first; a person takes over (the executor) when they choose to.
pub(crate) fn answers(c: &Conversation) -> bool {
    c.executor == Executor::Agent && c.state == ConvState::Ours
}

/// Whether the automatic replies are on for conversation `id` at all (a model, the setting on
/// for its capability), read without a lock: `None` when they are off, which is the cheap answer
/// every workspace without the feature gets.
pub(super) async fn served(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    id: ConversationId,
) -> Result<Option<(AutoReply, Conversation)>, AppError> {
    if deps.connectors.reply_model().is_none() {
        return Ok(None);
    }
    let Some(auto) = r.knowledge().settings().await?.and_then(|s| s.auto_reply) else {
        return Ok(None);
    };
    if auto.capability_ids.is_empty() {
        return Ok(None);
    }
    let Some(c) = r.conversations().get(id).await? else {
        return Ok(None);
    };
    Ok(auto.serves(c.capability_id.as_uuid()).then_some((auto, c)))
}

/// A person handed conversation `id` to the agent (`conversations::hand_to_agent`), in the
/// hand-back's own transaction (its workspace lock held): a customer message still waiting is
/// scheduled, committed with the hand-back, so no agent sees the conversation as its work in
/// between (`pending_in`) and answers it beside the automatic reply.
/// It runs inside a savepoint: when it fails, only the mark is undone (logged by its code), the
/// hand-back commits all the same and the conversation stays the agents' work, as before. `Err`
/// only when the savepoint itself cannot be undone. Nothing at all while the replies are off.
pub(crate) async fn handed_back(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    id: ConversationId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if deps.connectors.reply_model().is_none() {
        return Ok(());
    }
    if let Err(e) = r.savepoint().await {
        mark_failed(&e);
        return Ok(());
    }
    match mark_handed_back(deps, r, id, now).await {
        Ok(()) => r.release_savepoint().await,
        Err(e) => {
            mark_failed(&e);
            r.rollback_to_savepoint().await?;
            r.release_savepoint().await
        }
    }
}

pub(super) fn mark_failed(e: &AppError) {
    tracing::warn!(
        job = "inbox_auto_reply",
        code = e.code.as_str(),
        reason = "hand_back_mark_failed",
        "a hand-back could not be marked"
    );
}

/// [`handed_back`]'s mark itself.
pub(super) async fn mark_handed_back(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    id: ConversationId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if served(deps, r, id).await?.is_none() {
        return Ok(());
    }
    // A person handed it back: what the customer and the owner were told is forgotten, and so is
    // the silence a person's message opened (`quiet_until` counts no message before it).
    r.auto_reply().told_clear(id).await?;
    let mut row = r
        .auto_reply()
        .queue_lock(id)
        .await?
        .unwrap_or_else(|| QueueRow::idle(id, now));
    row.handed_back_at = Some(now);
    r.auto_reply().queue_save(&row).await?;
    // The customer's last message still waits for an answer inside the reply window, and did not
    // already ask the owner (`keep` marks when): the replies take it now, on the same debounce as
    // any message.
    let asked = r
        .auto_reply()
        .queue_get(id)
        .await?
        .and_then(|q| q.auto_handed_at);
    let waiting = match r.conversations().get(id).await? {
        Some(c) => {
            c.last_inbound_at
                .is_some_and(|at| now - at < REPLY_WINDOW && asked.is_none_or(|h| h < at))
                && r.messages()
                    .recent(id, 1)
                    .await?
                    .first()
                    .is_some_and(|m| m.direction == Direction::Inbound)
        }
        None => false,
    };
    if waiting {
        mark_due(deps, r, id, now).await?;
    }
    Ok(())
}

/// Whether automatic message `row` (not a hand-over's line) may still go out in conversation `c`,
/// at claim and at approval: `Err` with `stale` when the conversation is no longer the agent's
/// and `ours`, or a newer message (a person's answer among them) moved its activity since the run
/// answered.
pub(crate) async fn still_current(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    row: &crate::ports::inbox::OutboxRow,
) -> Result<Result<(), &'static str>, AppError> {
    let Some(auto) = row.intent.get("auto_reply") else {
        return Ok(Ok(()));
    };
    // A hand-over's line, queued while hand-overs still gave the conversation to a person.
    if auto["handing_over"] == true {
        return Ok(Ok(()));
    }
    let activity = r.conversations().send_state(c.id).await?.activity_revision;
    if c.state != ConvState::Ours
        || c.executor != Executor::Agent
        || auto["activity_revision"].as_i64() != Some(activity)
    {
        return Ok(Err("stale"));
    }
    Ok(Ok(()))
}

/// [`mark_due`] in a transaction of its own, after the consumer committed the customer's message:
/// a failure here is logged with its code and never undoes the message.
pub(crate) async fn mark_due_after(
    deps: &Deps,
    ws: WorkspaceId,
    id: ConversationId,
    now: OffsetDateTime,
) {
    if deps.connectors.reply_model().is_none() {
        return;
    }
    let result = async {
        // The cheap check first: no lock, no write while the replies are off for it.
        {
            let mut r = deps.uow.tenant(ws).await?;
            if served(deps, r.as_mut(), id).await?.is_none() {
                return Ok(());
            }
        }
        let mut r = deps.uow.tenant(ws).await?;
        r.people().lock_workspace().await?;
        r.people().set_write_time(now).await?;
        mark_due(deps, r.as_mut(), id, now).await?;
        r.commit().await
    }
    .await;
    if let Err(e) = result {
        tracing::warn!(job = "inbox_consume", workspace_id = %ws, code = e.code.as_str(),
            reason = "schedule_failed", "an automatic reply could not be scheduled");
    }
}

/// After a customer's message in conversation `id` is stored, in the consumer's transaction: when
/// the conversation may be answered automatically, its queue row is due [`AUTOREPLY_SETTLE`] from
/// `now`, but never later than [`AUTOREPLY_SETTLE_MAX`] after the burst's first message; and
/// while a person of the business wrote in it within the owner's silence, not before that
/// silence ends ([`quiet_until`]). Nothing without a model or with the setting off.
pub(crate) async fn mark_due(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    id: ConversationId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let Some((auto, mut c)) = served(deps, r, id).await? else {
        return Ok(());
    };
    let existing = r.auto_reply().queue_lock(id).await?;
    // The assistant answers first: a person holds the conversation only by their own act. After
    // an automatic hand-over with no person's act since, the customer's new message brings the
    // assistant back, as a hand-back would.
    if let Some(row) = &existing
        && reenters(r, &c, row).await?
        && eligible(
            r,
            &Conversation {
                executor: Executor::Agent,
                ..c.clone()
            },
            &auto,
        )
        .await?
        .is_ok()
    {
        let generation = r
            .conversations()
            .update_executor(c.id, Executor::Agent)
            .await?;
        let ctx = system_ctx(c.workspace_id, now);
        record(
            r,
            &ctx,
            "inbox.autoreply.reentered",
            "conversation",
            id,
            json!({ "cause": "automatic_hand_over", "generation": generation }),
        )
        .await?;
        c = r
            .conversations()
            .get(id)
            .await?
            .ok_or_else(|| AppError::internal("a conversation just written"))?;
    }
    let mut row = existing.unwrap_or_else(|| QueueRow::idle(id, now));
    // The customer's messages up to now are handled, whatever comes of them (the job's sweep
    // looks only for newer ones).
    row.handled_at = Some(row.handled_at.map_or(now, |h| h.max(now)));
    if eligible(r, &c, &auto).await?.is_err() {
        return r.auto_reply().queue_save(&row).await;
    }
    if row.due_at.is_none() {
        // Nothing due, or a run holds the row: this message starts the next burst.
        row.first_at = now;
        if row.lease_until.is_none() {
            row.attempts = 0;
        }
    }
    let settled = (now + AUTOREPLY_SETTLE).min(row.first_at + AUTOREPLY_SETTLE_MAX);
    // A person of the business wrote in it lately: not before their silence ends.
    let quiet = quiet_now(r, &c, &auto, row.handed_back_at, now).await?;
    row.due_at = Some(quiet.map_or(settled, |until| until.max(settled)));
    r.auto_reply().queue_save(&row).await
}

/// Until when the automatic replies stay silent at `now` after a person of the business last wrote
/// in the conversation `around` holds (by `presence`'s rule: a reply in the panel that went out,
/// or an echo from the business's own app the rule takes for a person's; never an automation's,
/// the assistant's own, or one a person approved), when the workspace's silence (`auto`,
/// [`AutoReply::quiet_minutes`]) is still ahead; a person's message before the conversation was
/// last handed back to the assistant (`handed_back`) counts for nothing. `None` when it is over,
/// no person wrote, or the silence is 0. The customer's message waits for it in the queue (its row
/// due then): no sweep of its own.
pub(super) fn quiet_until(
    around: &super::super::presence::Around,
    auto: &AutoReply,
    handed_back: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Option<OffsetDateTime> {
    let minutes = auto.quiet_minutes();
    if minutes == 0 {
        return None;
    }
    around
        .person_last_at(handed_back)
        .map(|at| at + Duration::minutes(i64::from(minutes)))
        .filter(|until| *until > now)
}

/// [`quiet_until`] for conversation `c`, its messages read only as far back as the silence goes
/// (`presence::Around::read`: one indexed read bounded by the time, at most a day): what a
/// customer's message (`mark_due`) and the commit of a run (`settle`) ask under the workspace's
/// lock.
pub(super) async fn quiet_now(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    auto: &AutoReply,
    handed_back: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, AppError> {
    let minutes = auto.quiet_minutes();
    if minutes == 0 {
        return Ok(None);
    }
    let around =
        super::super::presence::Around::read(r, c, now - Duration::minutes(i64::from(minutes)))
            .await?;
    Ok(quiet_until(&around, auto, handed_back, now))
}

//! What the provider answered, written down; held drafts approved, discarded or given way.

use super::*;

/// Phase C and acceptance reconciliation. The original journey is retained across a later
/// inbound opening a new one. Replayed receipts use the same outbox event key.
pub async fn record_result(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    result: Result<SendReceipt, ConnectorError>,
) -> Result<ReplyOut, AppError> {
    record_result_for(deps, ctx, id, result, None).await
}

/// [`record_result`], with the recipient a private reply's receipt named.
pub(super) async fn record_result_for(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    result: Result<SendReceipt, ConnectorError>,
    recipient: Option<String>,
) -> Result<ReplyOut, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let out = record_result_with(deps, ctx, r.as_mut(), id, result, false, recipient).await?;
    r.commit().await?;
    Ok(out)
}

/// Consumer reconciliation runs inside its event-claim transaction.
pub(in crate::usecases::inbox) async fn record_result_in(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    id: Uuid,
    result: Result<SendReceipt, ConnectorError>,
    evidence: bool,
) -> Result<ReplyOut, AppError> {
    record_result_with(deps, ctx, r, id, result, evidence, None).await
}

/// The module graph: what went out to a customer, once per message.
pub(in crate::usecases::inbox) async fn put_reply(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    m: &Message,
    intent: &Value,
) -> Result<(), AppError> {
    let campaign = intent.get("outreach").map(|o| &o["campaign_id"]);
    let by = match m.author {
        _ if campaign.is_some() => "campaign",
        _ if intent.get("auto_reply").is_some() => "automatic",
        Author::Human(_) | Author::BusinessApp => "person",
        Author::Agent => "agent",
        Author::Customer | Author::System => "automatic",
    };
    put_reply_by(ctx, r, c, m, by, campaign).await
}

/// [`put_reply`], for a message whose author does not say who wrote it: `by` does.
pub(in crate::usecases::inbox) async fn put_reply_by(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    m: &Message,
    by: &str,
    campaign: Option<&Value>,
) -> Result<(), AppError> {
    use crate::usecases::{flow, modules};
    let name = r.people().get(c.person_id).await?.map(|p| p.display_name);
    flow::put_builtin(
        r,
        ctx,
        if campaign.is_some() {
            "outreach"
        } else {
            modules::INBOX
        },
        flow::kind::REPLY,
        &format!("message:{}", m.id),
        &format!("Reply: {}", name.unwrap_or_default()),
        &m.body,
        Some(format!("/inbox/{}", c.id)),
        json!({
            "person_id": c.person_id,
            "conversation_id": c.id,
            "message_id": m.id,
            "channel": c.kind_key,
            "by": by,
            "campaign_id": campaign,
        }),
        &flow::Origin::of_person(c.person_id.0),
    )
    .await
}

/// [`record_result_in`], with the recipient a private reply's receipt named. A public reply's
/// receipt answers its item, in this transaction (`super::super::public::on_receipt`); a public reply
/// refused because its item is gone ([`PUBLIC_ITEM_GONE`]) fails with `item_removed` and
/// removes the item.
pub(super) async fn record_result_with(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    id: Uuid,
    result: Result<SendReceipt, ConnectorError>,
    evidence: bool,
    recipient: Option<String>,
) -> Result<ReplyOut, AppError> {
    let hint = r
        .outbox()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    let c = lock_conversation(r, hint.conversation_id).await?;
    let journey_id = hint
        .fence_snapshot
        .as_ref()
        .and_then(|s| s.get("journey_id"))
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value::<JourneyId>(v.clone()))
        .transpose()?;
    let j = match journey_id {
        Some(id) => r.journeys().lock(id).await?,
        None => None,
    };
    let mut row = r
        .outbox()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    // Recovery may time out a live provider future. Its eventual result still resolves that
    // interrupted claim, including a definite failure; completed failures are never replayed.
    let recovered = row.last_error.as_deref() == Some("send_interrupted");
    if row.state != "sending"
        && !(row.state == "unknown" && (result.is_ok() || recovered || evidence))
    {
        return Ok(output(&row));
    }
    if let Some(spend) = r
        .studio_budget()
        .find_reservation(&format!("outbox:{id}"))
        .await?
    {
        ads::budget::settle_metered(
            r,
            spend,
            result
                .as_ref()
                .map(|receipt| receipt.cost_minor)
                .map_err(|e| e.kind()),
        )
        .await?;
    }
    let (status, external, cost) = match result {
        Ok(receipt) => {
            let sent_at = row
                .fence_snapshot
                .as_ref()
                .and_then(|s| s.get("send_at"))
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<i128>().ok())
                .and_then(|n| time::OffsetDateTime::from_unix_timestamp_nanos(n).ok())
                .unwrap_or(row.created_at);
            row.state = "sent".into();
            row.last_error = None;
            let terminal = j
                .as_ref()
                .is_some_and(|j| matches!(j.status, JourneyStatus::Won | JourneyStatus::Lost));
            // An outreach email records the touch without moving the stage (spec
            // 2026-10-30-leads-pool-outreach-design.md D18): a cold send never marks a journey
            // contacted; the person's answer and ours move it as usual.
            let kind = match row.intent.get("outreach") {
                Some(o) => JourneyEventKind::OutreachSent {
                    campaign_id: serde_json::from_value(o["campaign_id"].clone())?,
                    step: serde_json::from_value(o["step"].clone())?,
                },
                None => JourneyEventKind::Replied,
            };
            // A test email to a member is no touch of any journey.
            let j = j
                .as_ref()
                .filter(|_| row.intent.get("outreach_test").is_none());
            if let Some(j) = j {
                let key = format!("outbox:{id}");
                if r.journeys().event_by_key(&key).await?.is_none() {
                    let event = JourneyEvent {
                        id: JourneyEventId::from(deps.ids.uuid()),
                        workspace_id: ctx.workspace_id,
                        journey_id: j.id,
                        source: EventSource::System,
                        idempotency_key: key,
                        kind,
                        reason_label: None,
                        at: sent_at,
                    };
                    let unchanged = row
                        .fence_snapshot
                        .as_ref()
                        .and_then(|s| s.get("journey_updated_at"))
                        .and_then(Value::as_str)
                        == Some(j.updated_at.unix_timestamp_nanos().to_string().as_str());
                    // Notes, task edits and owner assignment touch updated_at but do not
                    // supersede a reply's domain transition. Legacy snapshots stay conservative.
                    let domain_unchanged = row
                        .fence_snapshot
                        .as_ref()
                        .and_then(|s| s.get("journey_reducer_revision"))
                        .and_then(Value::as_i64)
                        == Some(r.journeys().reducer_revision(j.id).await?);
                    // Inbound messages and other same-stage events do not supersede contact.
                    // A newer milestone or closure wins; old snapshots remain conservative.
                    let non_superseding = row
                        .fence_snapshot
                        .as_ref()
                        .filter(|s| s.get("journey_closed") != Some(&json!(true)))
                        .and_then(|s| s.get("journey_status"))
                        .and_then(|s| serde_json::from_value::<JourneyStatus>(s.clone()).ok())
                        .is_some_and(|before| {
                            j.closed_at.is_none()
                                && !matches!(j.status, JourneyStatus::Won | JourneyStatus::Lost)
                                && (before == j.status
                                    || matches!(
                                        (before, j.status),
                                        (JourneyStatus::Contacted, JourneyStatus::Unreachable)
                                            | (
                                                JourneyStatus::Unreachable,
                                                JourneyStatus::Contacted
                                            )
                                    ))
                        });
                    if unchanged || domain_unchanged || non_superseding {
                        let t = reduce(j, &event, &ReducePolicy::default())
                            .map_err(|_| AppError::internal("system reply reduction failed"))?;
                        r.journeys().apply_transition(j.id, t, event).await?;
                    } else {
                        r.journeys().append_historical_reply(event).await?;
                    }
                }
            }
            if let Some(quote_id) = row.intent.get("quote_id") {
                super::super::quotes::sent_in(
                    deps,
                    ctx,
                    r,
                    serde_json::from_value(quote_id.clone())?,
                    sent_at,
                    row.fence_snapshot
                        .as_ref()
                        .is_some_and(|s| s["journey_closed"] == true),
                )
                .await?;
            }
            if terminal {
                record(
                    r,
                    ctx,
                    "inbox.sent_after_terminal",
                    "outbox",
                    id,
                    json!({"message_id":row.message_id,"journey_id":journey_id}),
                )
                .await?;
            } else if !row.conversation_merged
                // A hand-over's line to the customer, queued while hand-overs still gave the
                // conversation to a person, leaves it owed to that person: it does not answer the
                // customer.
                && row.intent["auto_reply"]["handing_over"] != true
                // The customer was told the business is closed, not answered.
                && row.intent["auto_reply"]["after_hours"] != true
            {
                // Coalesced sends reconcile receipts and journeys but never conversation activity,
                // even if undo has restored the original conversation before this receipt.
                // A moved outbox must not compare revisions from different conversations.
                // Send/message bookkeeping never invalidates this independent activity fence.
                let revision = row
                    .fence_snapshot
                    .as_ref()
                    .filter(|s| s.get("conversation_id") == Some(&json!(c.id)))
                    .and_then(|s| s.get("activity_revision"))
                    .and_then(Value::as_i64)
                    .unwrap_or(-1);
                r.conversations()
                    .record_outbound(c.id, revision, sent_at)
                    .await?;
            }
            let message = r.messages().get(row.message_id).await?;
            // The customer has an answer that is not the automatic replies' own: what those asked
            // the owner is answered too.
            if row.intent.get("auto_reply").is_none()
                && message
                    .as_ref()
                    .is_some_and(|m| matches!(m.author, Author::Human(_) | Author::Agent))
            {
                super::super::asked::close(ctx, r, c.id, sent_at).await?;
            }
            if let Some(m) = message.filter(|_| row.intent.get("outreach_test").is_none()) {
                put_reply(ctx, r, &c, &m, &row.intent).await?;
            }
            (
                MsgStatus::Sent,
                Some(receipt.provider_id),
                receipt.cost_minor,
            )
        }
        Err(e) => {
            let reason = failure::failure_reason(provider_for_kind(&c.kind_key), &e);
            tracing::warn!(
                workspace_id = %ctx.workspace_id,
                capability_id = %row.capability_id.0,
                error_kind = e.kind(),
                http_status = ?failure::http_status(&reason),
                provider_code = ?failure::provider_code(&reason),
                "an outbound message could not be sent"
            );
            let gone = row.intent.get("public").is_some()
                && matches!(&e, ConnectorError::Permanent { reason, .. } if reason == PUBLIC_ITEM_GONE);
            row.last_error = Some(if gone { "item_removed".into() } else { reason });
            if matches!(e, ConnectorError::Unknown { .. }) {
                row.state = "unknown".into();
                (MsgStatus::Unknown, None, None)
            } else {
                row.state = "failed".into();
                (MsgStatus::Failed, None, None)
            }
        }
    };
    // An early echo can bind the id while provider I/O is still in flight. A delivery
    // report processed before acceptance bookkeeping outranks acceptance or a transport timeout.
    let status = if matches!(status, MsgStatus::Sent | MsgStatus::Unknown) {
        let message = r
            .messages()
            .get(row.message_id)
            .await?
            .ok_or_else(|| AppError::not_found("no such message"))?;
        if message.external_id.is_some()
            && (external.is_none() || message.external_id == external)
            && matches!(message.status, MsgStatus::Delivered | MsgStatus::Failed)
        {
            message.status
        } else {
            status
        }
    } else {
        status
    };
    row.updated_at = ctx.now;
    r.messages()
        .set_status(row.message_id, status, external, cost)
        .await?;
    save_result(r, ctx, &row).await?;
    if row.intent.get("public").is_some() {
        match row.state.as_str() {
            "sent" => {
                super::super::public::on_receipt(deps, ctx, r, &row, recipient.as_deref()).await?
            }
            "failed" if row.last_error.as_deref() == Some("item_removed") => {
                super::super::public::on_gone(r, ctx, &row).await?;
            }
            _ => {}
        }
    }
    Ok(output(&row))
}

/// The fence refusals of an approval that refuse the held reply itself: its item can no longer
/// take it (spec D20). Any other refusal (`workspace_inactive`, `capability_down`, the text)
/// leaves the reply held.
pub(super) const ITEM_STATE_REFUSALS: &[&str] = &[
    "item_removed",
    "deadline_passed",
    "already_answered",
    "item_not_in_conversation",
    "reply_in_flight",
    "private_window_closed",
    "private_reply_used",
];

/// [`super::super::public::approve`] inside its transaction (the workspace lock held): the approver's
/// edited `text` is checked first (`VALIDATION`, the reply still held); then the held row is
/// fenced again with `approver` as its author on the text (the draft's when `None`) and queued
/// with its message revised. A fence refusal is the error; an item-state one
/// ([`ITEM_STATE_REFUSALS`]) also refuses the row and its message with that reason, any other
/// leaves the reply held (spec D20).
pub(in crate::usecases::inbox) async fn approve_in(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    id: Uuid,
    approver: jt_tenancy::UserId,
    text: Option<String>,
) -> Result<(), AppError> {
    let hint = r
        .outbox()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    let c = lock_conversation(r, hint.conversation_id).await?;
    let j = lock_current_journey(r, c.person_id).await?;
    let mut row = r
        .outbox()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    if row.state != "held" {
        return Err(not_held());
    }
    let message = r
        .messages()
        .get(row.message_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such message"))?;
    let text = match text {
        Some(text) => required("text", &text)?,
        None => message.body.clone(),
    };
    let edited = text != message.body;
    if let Err(reason) = super::super::autoreply::still_current(r, &c, &row).await? {
        // A held automatic reply approved after a newer message (the customer's or a person's)
        // is refused: it answered a conversation that has moved on.
        row.state = "refused".into();
        row.last_error = Some(reason.into());
        row.updated_at = ctx.now;
        r.messages()
            .set_status(
                row.message_id,
                MsgStatus::Refused {
                    reason: reason.into(),
                },
                None,
                None,
            )
            .await?;
        save_result(r, ctx, &row).await?;
        record(
            r,
            ctx,
            "inbox.send.refused",
            "person",
            c.person_id,
            json!({"person_id":c.person_id,"reason":reason}),
        )
        .await?;
        return Err(refused(reason));
    }
    let author = Author::Human(approver);
    let cap = capability(r, &c).await?;
    let public = super::super::public::intent_of(&row.intent)?;
    // The approver's edit first: refused, the draft stays held for another try.
    if edited
        && let Some(public) = &public
        && let Some(channel) = public_channel_for_kind(&c.kind_key)
        && let Some(refused) =
            super::super::public::text_refusal(r, &c, channel, public.visibility, &text, false)
                .await?
    {
        return Err(AppError::validation(
            refused.to_string(),
            json!({"field":"text","reason":refused.to_string()}),
        ));
    }
    let fenced = fence_all(
        deps,
        r,
        ctx,
        Fencing {
            c: &c,
            j: j.as_ref(),
            cap: &cap,
            // The approver decides for the conversation as it now is: a hand-over since the
            // draft (a take-over, the response SLA) does not strand it (spec D22).
            generation: c.executor_generation,
            author,
            intent: serde_json::from_value(row.intent["kind"].clone())?,
            text: &text,
            public: public.as_ref().map(|p| (Some(p.item_id), p.visibility)),
            count_cap: false,
            except: Some(row.id),
            adding: 1 + usize::from(row.intent["text_part"].is_object()),
            gate: queued_gate(&row),
            outreach: false,
            test: false,
            template: None,
        },
    )
    .await;
    if let Err(e) = fenced {
        let item_state = e.code == ErrorCode::Forbidden
            && e.details["reason"]
                .as_str()
                .is_some_and(|reason| ITEM_STATE_REFUSALS.contains(&reason));
        if item_state {
            row.state = "refused".into();
            row.last_error = Some(e.message.clone());
            row.updated_at = ctx.now;
            r.messages()
                .set_status(
                    row.message_id,
                    MsgStatus::Refused {
                        reason: e.message.clone(),
                    },
                    None,
                    None,
                )
                .await?;
            save_result(r, ctx, &row).await?;
            record(
                r,
                ctx,
                "inbox.send.refused",
                "person",
                c.person_id,
                json!({"person_id":c.person_id,"reason":e.message}),
            )
            .await?;
        }
        return Err(e);
    }
    r.messages()
        .revise_queued(row.message_id, author, &text)
        .await?;
    if row.expected_generation != c.executor_generation {
        r.outbox()
            .set_expected_generation(row.id, c.executor_generation)
            .await?;
        row.expected_generation = c.executor_generation;
    }
    row.state = "queued".into();
    row.updated_at = ctx.now;
    r.outbox().update(row.clone()).await?;
    record(
        r,
        ctx,
        "inbox.public.approved",
        "outbox",
        row.id,
        json!({"outbox_id":row.id,"message_id":row.message_id,"edited":edited}),
    )
    .await
}

/// [`super::super::public::discard`] inside its transaction (the workspace lock held).
pub(in crate::usecases::inbox) async fn discard_in(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    id: Uuid,
) -> Result<ReplyOut, AppError> {
    let hint = r
        .outbox()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    lock_conversation(r, hint.conversation_id).await?;
    let mut row = r
        .outbox()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    if row.state != "held" {
        return Err(not_held());
    }
    let drafted = &row.intent["public"]["drafted_by"];
    let allowed = match &ctx.actor {
        Actor::Human { .. } => true,
        Actor::Agent { connection_id, .. } => {
            drafted["kind"] == "agent" && drafted["connection_id"] == json!(connection_id)
        }
        Actor::System { .. } => false,
    };
    if !allowed {
        return Err(refused("not_the_drafter"));
    }
    row.state = "refused".into();
    row.last_error = Some("discarded".into());
    row.updated_at = ctx.now;
    r.messages()
        .set_status(
            row.message_id,
            MsgStatus::Refused {
                reason: "discarded".into(),
            },
            None,
            None,
        )
        .await?;
    save_result(r, ctx, &row).await?;
    record(
        r,
        ctx,
        "inbox.public.discarded",
        "outbox",
        row.id,
        json!({"outbox_id":row.id,"message_id":row.message_id,"item_id":row.intent["public"]["item_id"]}),
    )
    .await?;
    Ok(output(&row))
}

/// Refuses the held automatic replies of conversation `id` (reason `superseded`): a newer one is
/// about to be queued, and only one waits for approval at a time. In the caller's transaction.
pub(crate) async fn supersede_held_auto(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: ConversationId,
) -> Result<(), AppError> {
    for hint in super::super::context::held_replies(r, ctx.now).await? {
        if hint.conversation_id != id || hint.intent.get("auto_reply").is_none() {
            continue;
        }
        let Some(mut row) = r.outbox().lock(hint.id).await? else {
            continue;
        };
        if row.state != "held" {
            continue;
        }
        row.state = "refused".into();
        row.last_error = Some("superseded".into());
        row.updated_at = ctx.now;
        r.messages()
            .set_status(
                row.message_id,
                MsgStatus::Refused {
                    reason: "superseded".into(),
                },
                None,
                None,
            )
            .await?;
        save_result(r, ctx, &row).await?;
    }
    Ok(())
}

/// The refusal of approving or discarding a reply that is not held (any more).
pub(super) fn not_held() -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "reply not held".into(),
        details: json!({"reason":"reply_not_held"}),
    }
}
/// Writes outbox entry `row`'s result: the entry, its request key's answer, the ledger entry, and
/// (an outreach email) its send row's outcome, in the caller's transaction. Every result an
/// entry takes goes through here.
pub(in crate::usecases::inbox) async fn save_result(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    row: &OutboxRow,
) -> Result<(), AppError> {
    r.outbox().update(row.clone()).await?;
    crate::usecases::outreach::hooks::on_receipt(r, ctx, row).await?;
    if let Some(key) = row.intent.get("request_key").and_then(Value::as_str) {
        let queued = ReplyOut {
            state: "queued".into(),
            ..output(row)
        };
        let unknown = ReplyOut {
            state: "unknown".into(),
            ..output(row)
        };
        let response_value = |delivery: ReplyOut| -> Result<Value, AppError> {
            let delivery = serde_json::to_value(delivery)?;
            Ok(match row.intent.get("quote_response") {
                Some(quote) => json!({"quote":quote,"delivery":delivery}),
                None => delivery,
            })
        };
        let response = response_value(output(row))?;
        if !r
            .request_keys()
            .complete(key, response_value(queued)?, response.clone())
            .await?
        {
            r.request_keys()
                .complete(key, response_value(unknown)?, response)
                .await?;
        }
    }
    record(
        r,
        ctx,
        "inbox.reply.result",
        "outbox",
        row.id,
        // The failure line stays on the outbox entry, which erasure clears; the append-only
        // ledger keeps only its kind.
        json!({"message_id":row.message_id,"state":row.state,"reason":row.last_error.as_deref().map(failure::failure_kind)}),
    )
    .await
}

/// Recover an abandoned sending claim under the same lock order; never resend it. A late
/// receipt may subsequently establish acceptance via record_result.
pub async fn recover_sending(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<bool, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let hint = r
        .outbox()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    let c = lock_conversation(r.as_mut(), hint.conversation_id).await?;
    lock_current_journey(r.as_mut(), c.person_id).await?;
    let mut row = r
        .outbox()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    if row.state != "sending" || row.updated_at >= ctx.now - Duration::minutes(2) {
        return Ok(false);
    }
    row.state = "unknown".into();
    row.last_error = Some("send_interrupted".into());
    row.updated_at = ctx.now;
    r.messages()
        .set_status(row.message_id, MsgStatus::Unknown, None, None)
        .await?;
    save_result(r.as_mut(), ctx, &row).await?;
    r.commit().await?;
    Ok(true)
}

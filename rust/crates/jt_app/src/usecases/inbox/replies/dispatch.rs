//! A queued message sent once: claimed, its recipient and files read, the provider asked.

use super::*;

/// The footer's sender identity a commercial email needs (spec 2026-10-30-leads-pool-outreach-
/// design.md §3.10, D62): the workspace's outreach policy for a commercial email, `None` for any
/// other send. A commercial email whose sender company, address or privacy notice is not
/// configured is refused (`sender_identity_missing`), never sent without its footer.
pub(super) async fn commercial_identity(
    r: &mut dyn TenantRepos,
    cap: &Capability,
    intent: SendIntent,
) -> Result<Option<jt_outreach::OutreachPolicy>, AppError> {
    if cap.kind_key != "mailbox" || intent != SendIntent::Commercial {
        return Ok(None);
    }
    let policy = r.workspace_policy().read().await?.leads.outreach;
    if !policy.sender_identity_complete() {
        return Err(refused("sender_identity_missing"));
    }
    Ok(Some(policy))
}

/// A commercial email's text with its footer, and its unsubscribe addresses.
pub(super) struct Footed {
    pub(super) text: String,
    pub(super) list_unsubscribe: ListUnsubscribe,
}

/// What a commercial email's footer is made of beyond the sender identity.
#[derive(Clone, Copy)]
pub(super) struct FooterOf<'a> {
    /// What the send rests on (its source line, D58).
    pub(super) basis: Option<CommercialBasis>,
    /// The email's outbox entry: the unsubscribe link's token (D63).
    pub(super) outbox_id: Uuid,
    /// The sending address, for the `mailto:` fallback.
    pub(super) from_address: Option<&'a str>,
    pub(super) lang: jt_outreach::Lang,
}

/// `text` with the footer appended (`jt_outreach::append_footer`): the sender identity, the
/// line saying what the email rests on, the privacy notice and the one-click unsubscribe address
/// of this email, in `of.lang`; and the `List-Unsubscribe` addresses (the https one, and
/// `mailto:` the sending address when it can be written so). Without an `https` public address
/// no unsubscribe link can be given: `CONFLICT`, nothing queued.
pub(super) fn with_footer(
    deps: &Deps,
    ctx: &Ctx,
    policy: &jt_outreach::OutreachPolicy,
    of: &FooterOf<'_>,
    text: &str,
) -> Result<Footed, AppError> {
    use crate::usecases::outreach::links;
    let FooterOf {
        basis,
        outbox_id,
        from_address,
        lang,
    } = *of;
    let base = links::https_base(deps).ok_or_else(|| {
        AppError::conflict("an https public base URL is required for commercial mail")
    })?;
    let basis = basis.ok_or_else(|| AppError::internal("a commercial send rests on a basis"))?;
    let https = links::unsubscribe_url(deps, &base, ctx.workspace_id, outbox_id)?;
    let footer = jt_outreach::Footer {
        sender_company: policy.sender_company.clone(),
        sender_address: policy.sender_address.clone(),
        privacy_notice_url: policy.privacy_notice_url.clone(),
        unsubscribe_url: https.clone(),
        source: basis.into(),
    };
    let text = jt_outreach::append_footer(text, &footer, lang)
        .map_err(|_| refused("sender_identity_missing"))?;
    Ok(Footed {
        text,
        list_unsubscribe: ListUnsubscribe {
            https,
            mailto: from_address.and_then(links::unsubscribe_mailto),
        },
    })
}

/// The İYS filter an SMS goes out under: none for a reply; for a commercial message the
/// merchant filter when the claim's fence let it through on the business-recipient basis, the
/// individual one otherwise (a consent, or a send claimed before fences recorded their basis).
pub(super) fn sms_filter(row: &OutboxRow) -> SmsConsentFilter {
    if row.intent.get("kind") != Some(&json!(SendIntent::Commercial)) {
        return SmsConsentFilter::None;
    }
    let basis = row
        .fence_snapshot
        .as_ref()
        .and_then(|f| f.get("basis"))
        .and_then(Value::as_str);
    if basis == Some(CommercialBasis::BusinessRecipient.key()) {
        SmsConsentFilter::Business
    } else {
        SmsConsentFilter::Individual
    }
}

/// At claim, a commercial email must carry its unsubscribe addresses (spec D62): one queued
/// before the footer rule, or by a path that skipped it, is refused (`footer_missing`), never
/// sent bare.
pub(super) fn footer_ready(row: &OutboxRow, cap: &Capability) -> Result<(), AppError> {
    let commercial = row.intent.get("kind") == Some(&json!(SendIntent::Commercial));
    let carried = row
        .intent
        .get("mail")
        .and_then(|m| m.get("list_unsubscribe"))
        .is_some_and(|u| !u.is_null());
    if cap.kind_key == "mailbox" && commercial && !carried {
        return Err(refused("footer_missing"));
    }
    Ok(())
}

pub(super) struct Prepared {
    row: OutboxRow,
    message: Message,
    capability: Capability,
    credential: Credential,
    recipient: String,
    provider: Provider,
    /// What the send carries from the file store, read at its claim ([`load_files`]).
    files: Loaded,
}

/// The files a claimed send carries, as they go out ([`load_files`]).
pub(super) enum Loaded {
    /// None.
    None,
    /// A chat file and its caption.
    Chat(crate::ports::connectors::OutboundFile, String),
    /// A chat file whose bytes are handed to the provider (`super::super::media::UPLOAD_CHANNELS`).
    Upload(crate::ports::connectors::OutboundUpload),
    /// An email's attachments.
    Mail(Vec<crate::ports::connectors::Attachment>),
}
pub(super) enum Claim {
    Ready(Box<Prepared>),
    Done(ReplyOut),
}

/// Phase B. The workspace serialization lock is shared with merge/journey mutations; inside
/// it, acquire conversation → journey → outbox. All are released before returning Ready.
pub(super) async fn claim(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<Claim, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.strategy().lock_execution_frame().await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let hint = r
        .outbox()
        .get(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    let c = lock_conversation(r.as_mut(), hint.conversation_id).await?;
    let j = lock_current_journey(r.as_mut(), c.person_id).await?;
    let mut row = r
        .outbox()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
    if row.state != "queued" {
        return Ok(Claim::Done(output(&row)));
    }
    // A file's text sent as a message of its own goes only once its file went: while the file's
    // entry waits it waits too; a file that did not go (failed, refused, or its outcome unknown)
    // refuses it (`file_part_not_sent`), so a text never arrives without the file it speaks of.
    if let Some(first) = row
        .intent
        .get("after")
        .and_then(Value::as_str)
        .and_then(|id| id.parse::<Uuid>().ok())
    {
        match r.outbox().get(first).await?.map(|f| f.state) {
            Some(state) if state == "sent" => {}
            Some(state) if matches!(state.as_str(), "queued" | "held" | "sending") => {
                return Ok(Claim::Done(output(&row)));
            }
            _ => {
                row.state = "refused".into();
                row.last_error = Some("file_part_not_sent".into());
                row.updated_at = ctx.now;
                r.messages()
                    .set_status(
                        row.message_id,
                        MsgStatus::Refused {
                            reason: "file_part_not_sent".into(),
                        },
                        None,
                        None,
                    )
                    .await?;
                save_result(r.as_mut(), ctx, &row).await?;
                r.commit().await?;
                return Ok(Claim::Done(output(&row)));
            }
        }
    }
    let message = r
        .messages()
        .get(row.message_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such message"))?;
    let cap = capability(r.as_mut(), &c).await?;
    if let Some(quote_id) = row.intent.get("quote_id") {
        let quote_id = serde_json::from_value(quote_id.clone())?;
        let quote = r
            .quotes()
            .get(quote_id)
            .await?
            .ok_or_else(|| AppError::internal("outbox quote missing"))?;
        if quote.quote.valid_until <= ctx.now || quote.quote.state == QuoteState::Expired {
            r.quotes().set_state(quote_id, QuoteState::Expired).await?;
            row.state = "refused".into();
            row.last_error = Some("quote_expired".into());
            row.updated_at = ctx.now;
            r.messages()
                .set_status(
                    row.message_id,
                    MsgStatus::Refused {
                        reason: "quote_expired".into(),
                    },
                    None,
                    None,
                )
                .await?;
            save_result(r.as_mut(), ctx, &row).await?;
            r.commit().await?;
            return Ok(Claim::Done(output(&row)));
        }
    }
    if let Some(appointment_id) = row.intent.get("appointment_id") {
        let appointment_id = serde_json::from_value(appointment_id.clone())?;
        let booked = r
            .appointments()
            .get(appointment_id)
            .await?
            .is_some_and(|a| a.appointment.state == AppointmentState::Booked);
        if !booked {
            row.state = "refused".into();
            row.last_error = Some("appointment_not_booked".into());
            row.updated_at = ctx.now;
            r.messages()
                .set_status(
                    row.message_id,
                    MsgStatus::Refused {
                        reason: "appointment_not_booked".into(),
                    },
                    None,
                    None,
                )
                .await?;
            save_result(r.as_mut(), ctx, &row).await?;
            r.commit().await?;
            return Ok(Claim::Done(output(&row)));
        }
    }
    // An outreach email meets the outreach fence again (the platform switch first, then the
    // campaign, its approval, the do-not-contact list, a reply or a meeting since enrollment):
    // both branches, the dispatcher's and this one, are authoritative (D16). Then the whole fence
    // again, the public one included (an item may have been answered, removed or expired since
    // enqueue); the daily cap counted this row at enqueue.
    let outreach_fence = match (row.intent.get("outreach"), row.intent.get("outreach_test")) {
        (Some(o), _) => {
            crate::usecases::outreach::dispatch::claim_fence(deps, ctx, r.as_mut(), o).await?
        }
        // A test email: the platform switch, and the address still the member's login address.
        (None, Some(t)) => {
            crate::usecases::outreach::test_send::claim_check(
                deps,
                r.as_mut(),
                t,
                row.intent["mail"]["to"].as_str(),
            )
            .await?
        }
        (None, None) => Ok(()),
    };
    let public = super::super::public::intent_of(&row.intent)?;
    let template = Resolved::of_intent(&row.intent)?;
    let fenced = match outreach_fence {
        Err(reason) => Err(refused(reason)),
        Ok(()) => fence_all(
            deps,
            r.as_mut(),
            ctx,
            Fencing {
                c: &c,
                j: j.as_ref(),
                cap: &cap,
                generation: row.expected_generation,
                author: message.author,
                intent: serde_json::from_value(row.intent["kind"].clone())?,
                text: &message.body,
                public: public.as_ref().map(|p| (Some(p.item_id), p.visibility)),
                count_cap: false,
                except: Some(row.id),
                adding: 1,
                gate: queued_gate(&row),
                outreach: row.intent.get("outreach").is_some(),
                test: row.intent.get("outreach_test").is_some(),
                template: template.as_ref().map(|t| t.category.as_str()),
            },
        )
        .await
        .map(|passed| passed.basis),
    };
    // An automatic message goes out only into the conversation it answered (spec addendum C).
    let fenced = match fenced {
        Ok(basis) => super::super::autoreply::still_current(r.as_mut(), &c, &row)
            .await?
            .map(|()| basis)
            .map_err(refused),
        Err(e) => Err(e),
    };
    // A copy's recipient erased or suppressed while the send waited refuses it too.
    let fenced = match fenced {
        Ok(basis) => super::super::copies::allowed(
            r.as_mut(),
            super::super::copies::of_intent(&row.intent).iter(),
        )
        .await
        .map(|()| basis),
        Err(e) => Err(e),
    };
    let basis = match fenced.and_then(|basis| footer_ready(&row, &cap).map(|()| basis)) {
        Ok(basis) => basis,
        Err(e) if !matches!(e.code, ErrorCode::Forbidden | ErrorCode::Validation) => {
            return Err(e);
        }
        Err(e) => {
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
            save_result(r.as_mut(), ctx, &row).await?;
            r.commit().await?;
            if e.code == ErrorCode::Validation {
                return Err(e);
            }
            return Ok(Claim::Done(output(&row)));
        }
    };
    let prepared = prepare(deps, r.as_mut(), &c, &cap)
        .await
        .and_then(|prepared| {
            if cap.kind_key == "mailbox" {
                let reason = if row.intent["mail_account"] != json!(cap.external_id)
                    || row.intent["mail_hosts"] != cap.connector_public["hosts"]
                {
                    Some("mailbox_binding_changed")
                } else if row.intent["mail"]["to"].as_str() != Some(prepared.1.as_str()) {
                    Some("reply_recipient_changed")
                } else {
                    None
                };
                if let Some(reason) = reason {
                    return Err(AppError::validation(
                        "email binding changed after enqueue",
                        json!({"reason":reason}),
                    ));
                }
            }
            Ok(prepared)
        });
    // A file is checked again when it goes out: a material set not shareable, a person tagged
    // on it, its source blocked by the publication fence, or its file gone while the send
    // waited (queued, or held for approval) refuses it here, with the file's reason.
    // Then what goes is read from the file store: a chat file's address for this send, an
    // email's attachments. A file gone is a refusal; a store that failed to answer (a transient
    // fault) is not: the claim is let go of, nothing changes, and the entry stays queued for the
    // recovery job's next turn, as a send that could not reach its provider would.
    let prepared = match prepared {
        Ok(p) => {
            let loaded =
                match recheck_files(deps, ctx, r.as_mut(), &row.intent, &cap.kind_key).await {
                    Ok(()) => load_files(deps, ctx, row.id, &row.intent, &cap.kind_key).await,
                    Err(e) => Err(e),
                };
            match loaded {
                Ok(files) => Ok((p, files)),
                Err(e) if e.code == ErrorCode::Validation => Err(e),
                Err(e) => return Err(e),
            }
        }
        Err(e) => Err(e),
    };
    let ((credential, recipient, provider), files) = match prepared {
        Ok(p) => p,
        Err(e) if e.code == ErrorCode::Validation => {
            let reason = e
                .details
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("reply_recipient_unavailable")
                .to_owned();
            row.state = "refused".into();
            row.last_error = Some(reason.clone());
            row.updated_at = ctx.now;
            r.messages()
                .set_status(row.message_id, MsgStatus::Refused { reason }, None, None)
                .await?;
            save_result(r.as_mut(), ctx, &row).await?;
            r.commit().await?;
            return Err(e);
        }
        Err(e) => {
            row.state = "failed".into();
            row.last_error = Some("send_configuration_invalid".into());
            row.updated_at = ctx.now;
            r.messages()
                .set_status(row.message_id, MsgStatus::Failed, None, None)
                .await?;
            save_result(r.as_mut(), ctx, &row).await?;
            r.commit().await?;
            // The durable result exposes only a stable state, never credential/identity data.
            let _ = e;
            return Ok(Claim::Done(output(&row)));
        }
    };
    let spend = ads::budget::reserve_metered_for(
        r.as_mut(),
        &cap,
        None,
        Some(if cap.kind_key == "sms_line" {
            u64::from(jt_inbox::sms_segments(&message.body))
        } else {
            1
        }),
        format!("outbox:{id}"),
        ctx.now,
        // Which module spends (design 2026-11-10 S6): a campaign's step or test, else the inbox.
        Some(
            if row.intent.get("outreach").is_some() || row.intent.get("outreach_test").is_some() {
                "outreach"
            } else {
                "inbox"
            },
        ),
    )
    .await?;
    if let Some(spend) = &spend {
        row.intent["spend_reservation"] = json!(spend.id);
    }
    let activity_revision = r.conversations().send_state(c.id).await?.activity_revision;
    let journey_reducer_revision = match &j {
        Some(j) => Some(r.journeys().reducer_revision(j.id).await?),
        None => None,
    };
    row.state = "sending".into();
    row.attempts += 1;
    row.updated_at = ctx.now;
    row.fence_snapshot = Some(
        json!({"conversation_id":c.id,"journey_id":j.as_ref().map(|j|j.id),"journey_updated_at":j.as_ref().map(|j|j.updated_at.unix_timestamp_nanos().to_string()),"journey_reducer_revision":journey_reducer_revision,"journey_status":j.as_ref().map(|j|j.status),"executor_generation":c.executor_generation,"activity_revision":activity_revision,"send_at":ctx.now.unix_timestamp_nanos().to_string(),"person_erased":false,"person_merged":false,"basis":basis}),
    );
    r.outbox().update(row.clone()).await?;
    r.commit().await?;
    Ok(Claim::Ready(Box::new(Prepared {
        row,
        message,
        capability: cap,
        credential,
        recipient,
        provider,
        files,
    })))
}
pub(super) async fn prepare(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    c: &Conversation,
    cap: &Capability,
) -> Result<(Credential, String, Provider), AppError> {
    let provider =
        provider_for_kind(&cap.kind_key).ok_or_else(|| refused("unsupported_reply_channel"))?;
    let public = public_channel_for_kind(&cap.kind_key).is_some();
    let unavailable = if public {
        deps.connectors.public(provider).is_none()
    } else {
        (cap.kind_key == "sms_line" && deps.connectors.sms(provider).is_none())
            || (cap.kind_key == "mailbox" && deps.connectors.mail_sender(provider).is_none())
            || (!matches!(cap.kind_key.as_str(), "sms_line" | "mailbox")
                && deps.connectors.messaging(provider).is_none())
    };
    if unavailable {
        return Err(refused("connector_unavailable"));
    }
    // A public reply goes to its item (the intent's target), never to an identity.
    let recipient = if public {
        String::new()
    } else {
        recipient(r, c, cap).await?
    };
    let sealed = r
        .capabilities()
        .read_sealed(cap.id)
        .await?
        .ok_or_else(|| refused("capability_down"))?;
    let credential = open_credential(deps, c.workspace_id, &sealed)?;
    Ok((credential, recipient, provider))
}
pub(crate) async fn recipient(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    cap: &Capability,
) -> Result<String, AppError> {
    let channel = match cap.kind_key.as_str() {
        "sms_line" | "whatsapp_cloud" => IdentityChannel::Phone,
        "mailbox" => IdentityChannel::Email,
        "instagram_dm" => IdentityChannel::InstagramDm,
        "messenger" => IdentityChannel::Messenger,
        super::super::telegram::KIND => IdentityChannel::Telegram,
        // A TikTok message goes to its conversation, which TikTok names, not to the person.
        super::super::tiktok::KIND => return super::super::tiktok::recipient(r, c).await,
        _ => return Err(refused("unsupported_reply_channel")),
    };
    let binding = r
        .conversations()
        .send_state(c.id)
        .await?
        .last_inbound_identity_id;
    if cap.kind_key == "whatsapp_cloud"
        && let Some(user) = whatsapp_user(r, c, binding).await?
    {
        return Ok(user);
    }
    let prefix = cap.external_id.as_ref().map(|id| format!("{id}:"));
    let mut candidates = r
        .identities()
        .list(c.person_id)
        .await?
        .into_iter()
        .filter(|i| i.active && i.channel == channel)
        .filter_map(|i| {
            let value = if matches!(channel, IdentityChannel::Phone | IdentityChannel::Email) {
                Some(i.value_normalized)
            } else {
                prefix
                    .as_ref()
                    .and_then(|p| i.value_normalized.strip_prefix(p))
                    .map(str::to_owned)
            };
            value.map(|value| (i.id, value))
        });
    let invalid = |reason: &str| {
        AppError::validation(
            "reply recipient cannot be determined",
            json!({"reason":reason}),
        )
    };
    if let Some(binding) = binding {
        return candidates
            .find(|(id, _)| *id == binding)
            .map(|(_, value)| value)
            .ok_or_else(|| invalid("reply_recipient_unavailable"));
    }
    let first = candidates
        .next()
        .ok_or_else(|| invalid("reply_recipient_unavailable"))?;
    if candidates.next().is_some() {
        return Err(invalid("ambiguous_reply_recipient"));
    }
    Ok(first.1)
}

/// Where a WhatsApp reply in `c` goes when the numbers alone do not say it. When the last
/// customer message came by the customer's business-scoped user id (they wrote without their
/// number), the reply goes to that id (Meta's `recipient`, since July 2026), whatever numbers
/// the person holds: a number never tied to the id (a stale one, one from a form) is not the
/// customer's WhatsApp. A person with no number at all is answered at their one id; several
/// ids and no last sender are `ambiguous_reply_recipient`, as several numbers are. `None` leaves
/// the choice to the numbers: a last message by number, or a person with a number.
pub(super) async fn whatsapp_user(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    binding: Option<IdentityId>,
) -> Result<Option<String>, AppError> {
    let live: Vec<_> = r
        .identities()
        .list(c.person_id)
        .await?
        .into_iter()
        .filter(|i| i.active)
        .collect();
    let of = |channel: IdentityChannel| -> Vec<&Identity> {
        live.iter().filter(|i| i.channel == channel).collect()
    };
    let (phones, users) = (
        of(IdentityChannel::Phone),
        of(IdentityChannel::WhatsAppUser),
    );
    if let Some(bound) = users.iter().find(|i| Some(i.id) == binding) {
        return Ok(Some(bound.value_normalized.clone()));
    }
    if !phones.is_empty() || binding.is_some() {
        return Ok(None);
    }
    match users.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one.value_normalized.clone())),
        _ => Err(AppError::validation(
            "reply recipient cannot be determined",
            json!({"reason":"ambiguous_reply_recipient"}),
        )),
    }
}

/// Claim at most once. A sending or terminal entry is never put to the provider again.
pub async fn send_step(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<ReplyOut, AppError> {
    // Mail intent is stored only by enqueue's mailbox branch. Release this discovery read
    // before refreshing: never wait for another pooled connection while holding inbox locks.
    let mail_queued = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        r.outbox()
            .get(id)
            .await?
            .is_some_and(|row| row.state == "queued" && row.intent.get("mail").is_some())
    };
    if mail_queued {
        crate::usecases::connector::refresh_tenant_hosts(deps, ctx.workspace_id).await?;
    }
    let ctx = fresh(deps, ctx);
    // On the heap: sending ends the automatic replies' long chain of calls, and what a claim
    // holds would otherwise lie on every caller's stack.
    let p = match Box::pin(claim(deps, &ctx, id)).await? {
        Claim::Done(out) => return Ok(out),
        Claim::Ready(p) => p,
    };
    // A private reply's receipt names its recipient's direct-message id, when the provider does.
    let mut recipient = None;
    let result = if let Some(public) = super::super::public::intent_of(&p.row.intent)? {
        let surface = deps
            .connectors
            .public(p.provider)
            .ok_or_else(|| AppError::internal("public surface disappeared"))?;
        let facts = adapter_public(&p.capability);
        match public.visibility {
            Visibility::Public => {
                surface
                    .reply_public(&p.credential, &facts, &public.target, &p.message.body)
                    .await
            }
            Visibility::Private => surface
                .reply_private(&p.credential, &facts, &public.target, &p.message.body)
                .await
                .map(|receipt| {
                    recipient = receipt.recipient_id;
                    SendReceipt {
                        provider_id: receipt.provider_id,
                        cost_minor: None,
                    }
                }),
        }
    } else if p.capability.kind_key == "mailbox" {
        let mut mail: MailMessage = serde_json::from_value(p.row.intent["mail"].clone())?;
        if let Loaded::Mail(files) = p.files {
            mail.attachments.extend(files);
        }
        deps.connectors
            .mail_sender(p.provider)
            .ok_or_else(|| AppError::internal("sender disappeared"))?
            .send(ctx.workspace_id, &p.credential, mail)
            .await
    } else if p.capability.kind_key == "sms_line" {
        deps.connectors
            .sms(p.provider)
            .ok_or_else(|| AppError::internal("sender disappeared"))?
            .send(
                &p.credential,
                &p.recipient,
                &p.message.body,
                Some(&id.to_string()),
                sms_filter(&p.row),
            )
            .await
    } else if let Loaded::Upload(file) = &p.files {
        deps.connectors
            .messaging(p.provider)
            .ok_or_else(|| AppError::internal("sender disappeared"))?
            .send_upload(
                &p.credential,
                &adapter_public(&p.capability),
                &p.recipient,
                file,
            )
            .await
    } else if let Loaded::Chat(file, caption) = &p.files {
        deps.connectors
            .messaging(p.provider)
            .ok_or_else(|| AppError::internal("sender disappeared"))?
            .send_file(
                &p.credential,
                &adapter_public(&p.capability),
                &p.recipient,
                file,
                caption,
            )
            .await
    } else if let Some(template) = Resolved::of_intent(&p.row.intent)? {
        deps.connectors
            .messaging(p.provider)
            .ok_or_else(|| AppError::internal("sender disappeared"))?
            .send_template(
                &p.credential,
                &adapter_public(&p.capability),
                &p.recipient,
                &template.outbound(),
            )
            .await
    } else {
        deps.connectors
            .messaging(p.provider)
            .ok_or_else(|| AppError::internal("sender disappeared"))?
            .send_text(
                &p.credential,
                &adapter_public(&p.capability),
                &p.recipient,
                &p.message.body,
            )
            .await
    };
    record_result_for(deps, &fresh(deps, &ctx), p.row.id, result, recipient).await
}

/// One file a queued send carries (`intent.files[]`, or the image `intent.media` of a send queued
/// before files), as it goes out.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct QueuedFile {
    file_id: jt_studio::FileId,
    #[serde(default)]
    material_id: Option<jt_studio::MaterialId>,
    mime: String,
    #[serde(default)]
    filename: String,
    send_as: crate::ports::connectors::OutboundFileKind,
    #[serde(default)]
    voice: bool,
}

/// The files queued send `intent` carries and the caption they go with: `intent.files` and
/// `intent.caption`, or a send queued before files (`intent.media`, one image and its caption);
/// `None` for a send without files.
pub(super) fn queued_files(intent: &Value) -> Result<Option<(Vec<QueuedFile>, String)>, AppError> {
    if let Some(files) = intent.get("files").filter(|f| !f.is_null()) {
        let files: Vec<QueuedFile> = serde_json::from_value(files.clone())?;
        let caption = intent["caption"].as_str().unwrap_or_default().to_owned();
        return Ok((!files.is_empty()).then_some((files, caption)));
    }
    let Some(media) = intent.get("media").filter(|m| !m.is_null()) else {
        return Ok(None);
    };
    let file = QueuedFile {
        file_id: serde_json::from_value(media["file_id"].clone())?,
        material_id: serde_json::from_value(media["material_id"].clone()).unwrap_or(None),
        mime: media["mime"].as_str().unwrap_or_default().to_owned(),
        filename: String::new(),
        send_as: crate::ports::connectors::OutboundFileKind::Image,
        voice: false,
    };
    Ok(Some((
        vec![file],
        media["caption"].as_str().unwrap_or_default().to_owned(),
    )))
}

/// [`super::super::media::sendable_file`] again for each file queued send `intent` carries, on a
/// capability of kind `kind_key`: by its material when it names one, else by its file; refused
/// on the field it was named with (`intent.named`; `image` for a send queued before files). A
/// refusal is `VALIDATION` with the file's reason, which the claim records as the send's refusal.
pub(super) async fn recheck_files(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    intent: &Value,
    kind_key: &str,
) -> Result<(), AppError> {
    let Some((files, _)) = queued_files(intent)? else {
        return Ok(());
    };
    let named = match intent.get("named").and_then(Value::as_str) {
        Some("files") => super::super::media::Named::Files,
        _ => super::super::media::Named::Image,
    };
    for file in files {
        let input = match file.material_id {
            Some(material) => super::super::media::FileInput {
                file_id: None,
                material_id: Some(material),
            },
            None => super::super::media::FileInput {
                file_id: Some(file.file_id),
                material_id: None,
            },
        };
        super::super::media::sendable_file(
            deps,
            r,
            ctx.workspace_id,
            &input,
            named,
            kind_key,
            ctx.now,
        )
        .await?;
    }
    Ok(())
}

/// What claimed send `send` (its `intent`) carries from the file store ([`Loaded`]), read now:
/// a chat file's address, signed for this send and this file and served as the type its bytes
/// were found to be, for [`super::super::media::SEND_URL_MINUTES`] minutes (`FileStore::send_url`,
/// minted here and never stored); a file handed to its provider as bytes on a capability of kind
/// `kind_key` that takes uploads (`super::super::media::UPLOAD_CHANNELS`: its bytes, read for this send
/// only); or an email's attachments, each with its stored name and its checked type. A file the
/// store no longer keeps is `VALIDATION` `file_not_found` (the claim refuses the send); any other
/// error of the store is returned as it is, and the claim lets the send wait for another turn.
pub(super) async fn load_files(
    deps: &Deps,
    ctx: &Ctx,
    send: Uuid,
    intent: &Value,
    kind_key: &str,
) -> Result<Loaded, AppError> {
    let Some((files, caption)) = queued_files(intent)? else {
        return Ok(Loaded::None);
    };
    let named = match intent.get("named").and_then(Value::as_str) {
        Some("files") => super::super::media::Named::Files,
        _ => super::super::media::Named::Image,
    };
    let gone = |e: AppError| {
        if matches!(e.code, ErrorCode::NotFound | ErrorCode::Validation) {
            super::super::media::file_refused(named, "file_not_found")
        } else {
            e
        }
    };
    if intent.get("mail").is_some() {
        let mut out = Vec::with_capacity(files.len());
        for file in files {
            let stored = deps
                .files
                .read(ctx.workspace_id, file.file_id)
                .await
                .map_err(gone)?;
            out.push(crate::ports::connectors::Attachment {
                filename: if file.filename.trim().is_empty() {
                    "file".into()
                } else {
                    file.filename
                },
                mime: file.mime,
                bytes: stored.bytes,
            });
        }
        return Ok(Loaded::Mail(out));
    }
    let [file] = files.as_slice() else {
        return Err(super::super::media::file_refused(named, "too_many_files"));
    };
    if super::super::media::UPLOAD_CHANNELS.contains(&kind_key) {
        let stored = deps
            .files
            .read(ctx.workspace_id, file.file_id)
            .await
            .map_err(gone)?;
        return Ok(Loaded::Upload(crate::ports::connectors::OutboundUpload {
            kind: file.send_as,
            mime: file.mime.clone(),
            filename: file.filename.clone(),
            bytes: stored.bytes,
        }));
    }
    let expires = ctx.now + Duration::minutes(super::super::media::SEND_URL_MINUTES);
    let url = deps
        .files
        .send_url(ctx.workspace_id, file.file_id, expires, send, &file.mime)
        .await
        .map_err(gone)?;
    Ok(Loaded::Chat(
        crate::ports::connectors::OutboundFile {
            url: url.to_string(),
            kind: file.send_as,
            mime: file.mime.clone(),
            filename: file.filename.clone(),
            voice: file.voice,
        },
        caption,
    ))
}

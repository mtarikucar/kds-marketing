//! What is heard besides a message: receipts, sessions, sends made elsewhere, calls and consent.

use super::*;

pub(super) async fn status(
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let p = &event.payload;
    let (id, status) = if event.provider == Provider::Meta {
        if let Some(id) = text(&p["status"], "id") {
            (
                id,
                match text(&p["status"], "status") {
                    Some("delivered" | "read") => MsgStatus::Delivered,
                    Some("failed") => MsgStatus::Failed,
                    _ => return Ok("deferred"),
                },
            )
        } else if let Some(id) = text(p, "mid") {
            (id, MsgStatus::Delivered)
        } else {
            return Err(malformed());
        }
    } else {
        return Ok("deferred");
    };
    let Some(m) = outbound(r, cap, id).await? else {
        return Ok("deferred");
    };
    r.messages()
        .set_status(m.id, status, m.external_id, m.cost_minor)
        .await?;
    Ok("consumed")
}
pub(super) async fn call(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let Some(id) = text(&event.payload, "unique_id") else {
        return Ok("deferred");
    };
    let scenario = text(&event.payload, "scenario").ok_or_else(malformed)?;
    // A call placed from Jeeta follows the PBX: its session is answered, hung up and, from the
    // call record, given its duration, recording and cost (V0-T3).
    let session = follow_session(deps, ctx, r, event, id, scenario).await?;
    let key = format!("call:{id}");
    if r.journeys().event_by_key(&key).await?.is_some() {
        return Ok("duplicate");
    }
    if scenario == "cdr" {
        // A call record only fills in a session; the journey hears of a call at its hangup.
        return Ok("consumed");
    }
    if !matches!(scenario, "inbound_call" | "answer" | "hangup") {
        return Ok("deferred");
    }
    // The rep already reported how the call went (`calls.end`): the journey has it.
    if scenario == "hangup" && session.as_ref().is_some_and(|s| s.outcome.is_some()) {
        return Ok("consumed");
    }
    // The call Jeeta placed names its customer; the PBX may name the rep's phone it rang first.
    let mut sender = session
        .as_ref()
        .map(|s| s.counterpart_e164.clone())
        .or_else(|| text(&event.payload, "customer_num").map(str::to_owned));
    // Verimor's hangup itself says whether the call was answered.
    let mut answered = event.payload["answered"] == true;
    let mut answered_at: Option<OffsetDateTime> = answered.then(|| {
        let talked = event.payload["duration_sec"].as_i64().unwrap_or(0);
        activity_at(event) - Duration::seconds(talked.clamp(0, 86_400))
    });
    // A call that came in says so itself, or began with the PBX's inbound event.
    let mut came_in = text(&event.payload, "direction") == Some("inbound");
    for sibling in r
        .inbound_events()
        .call_events(id, event.received_at)
        .await?
    {
        if text(&sibling.payload, "scenario") == Some("answer") {
            answered = true;
            let at = activity_at(&sibling);
            answered_at = Some(answered_at.map_or(at, |first| first.min(at)));
        }
        came_in |= text(&sibling.payload, "scenario") == Some("inbound_call")
            || text(&sibling.payload, "direction") == Some("inbound");
        if sender.is_none() {
            sender = text(&sibling.payload, "customer_num").map(str::to_owned);
        }
    }
    let sender = sender.ok_or_else(malformed)?;
    // A test of the line (`calls.line_test`) calls the line's own number: nobody called.
    if crate::usecases::calls::line::line_number(cap)
        .is_some_and(|own| crate::usecases::calls::line::same_number(&own, &sender))
    {
        return Ok("consumed");
    }
    // The PBX rang a rep's own phone: no customer.
    if !came_in
        && session.is_none()
        && r.calls().workers().await?.iter().any(|w| {
            w.extension
                .as_deref()
                .is_some_and(|phone| crate::usecases::calls::line::same_number(phone, &sender))
        })
    {
        return Ok("consumed");
    }
    let content = Content {
        sender,
        identity: IdentityChannel::Phone,
        user_id: None,
        body: String::new(),
        external_id: String::new(),
        name: String::new(),
    };
    let person = contact(deps, ctx, r, cap, Channel::Phone, &content).await?;
    // The reducer refuses CallMade on a lost journey, and reopening it is a person's decision:
    // the call surfaces the conversation (ours, on a lost journey: a reopen question in
    // `work.pending`) and the journey is left as it is (C5).
    if r.journeys()
        .latest_for(person.id)
        .await?
        .is_some_and(|j| j.status == JourneyStatus::Lost)
    {
        if scenario != "hangup" && !r.consumption().try_claim(PBX_ACTIVITY, event.id).await? {
            return Ok("duplicate");
        }
        conversation(deps, ctx, r, event, cap, person.id).await?;
        if scenario != "hangup" {
            r.consumption()
                .record(
                    PBX_ACTIVITY,
                    event.id,
                    ConsumptionOutcome {
                        consumed_at: ctx.now,
                        outcome: "consumed".into(),
                    },
                )
                .await?;
        }
        return Ok("consumed");
    }
    if scenario != "hangup" && !r.consumption().try_claim(PBX_ACTIVITY, event.id).await? {
        return Ok("duplicate");
    }
    conversation(deps, ctx, r, event, cap, person.id).await?;
    if scenario == "hangup" {
        r.conversations().lock_for_person(person.id).await?;
        let j = journey(deps, ctx, r, &person).await?;
        apply(
            deps,
            ctx,
            r,
            j,
            key,
            JourneyEventKind::CallMade {
                connected: answered,
            },
        )
        .await?;
        if came_in && session.is_none() {
            // The inbound rules' record hears how the call ended; nobody answering leaves the
            // caller on the missed-call queue.
            crate::usecases::calls::inbound::ended(
                deps,
                ctx,
                r,
                person.id,
                id,
                answered,
                answered_at,
            )
            .await?;
        }
    } else {
        r.consumption()
            .record(
                PBX_ACTIVITY,
                event.id,
                ConsumptionOutcome {
                    consumed_at: ctx.now,
                    outcome: "consumed".into(),
                },
            )
            .await?;
    }
    Ok("consumed")
}

/// The call session a PBX's call event belongs to (by the `crm_id` the PBX was given when the
/// call was placed, else by the PBX's call id it learned from an earlier event), brought up to
/// date: answered, hung up (the PBX's status word as the cause), or, from a call record, ended
/// with its duration and recording and charged ([`crate::usecases::calls::charge`]). `None` for a
/// call Jeeta did not place.
pub(super) async fn follow_session(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    unique_id: &str,
    scenario: &str,
) -> Result<Option<jt_calls::CallSession>, AppError> {
    let by_crm = match text(&event.payload, "crm_id") {
        Some(crm) => r.calls().lock_by_crm_id(crm).await?,
        None => None,
    };
    let known = match by_crm {
        Some(s) => Some(s),
        None => r.calls().lock_by_pbx_id(unique_id).await?,
    };
    let Some(mut session) = (match known {
        Some(s) => Some(s),
        None => session_by_number(r, event, scenario).await?,
    }) else {
        return Ok(None);
    };
    session
        .pbx_unique_id
        .get_or_insert_with(|| unique_id.to_owned());
    let policy = r.calls().policy().await?;
    let at = activity_at(event);
    let duration = event.payload["duration_sec"]
        .as_f64()
        .or_else(|| text(&event.payload, "duration_sec").and_then(|d| d.parse().ok()))
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(|d| d.round().min(f64::from(u32::MAX)) as u32);
    let recording = text(&event.payload, "recording")
        .filter(|r| !r.is_empty())
        .map(str::to_owned);
    // A record that carries the call's own time carries when it began; one without came at its end.
    let began = (scenario == "cdr" && text(&event.payload, "occurred_at").is_some()).then_some(at);
    let talked = time::Duration::seconds(i64::from(duration.unwrap_or(0)));
    let at = began.map_or(at, |began| began + talked);
    let step = match scenario {
        "answer" => jt_calls::reduce(&mut session, &jt_calls::BridgeEvent::Answered, at, &policy),
        "hangup" | "cdr" => {
            let cause = text(&event.payload, "status")
                .unwrap_or("normal")
                .to_owned();
            let said = scenario == "cdr" || event.payload["answered"] == true;
            if said && session.answered_at.is_none() && duration.is_some_and(|d| d > 0) {
                // The PBX says it was talked through: answered that long before its end.
                jt_calls::reduce(
                    &mut session,
                    &jt_calls::BridgeEvent::Answered,
                    at - talked,
                    &policy,
                );
            }
            jt_calls::reduce(
                &mut session,
                &jt_calls::BridgeEvent::Hangup { cause },
                at,
                &policy,
            )
        }
        _ => jt_calls::Step::default(),
    };
    if let Some(d) = duration.filter(|_| matches!(scenario, "hangup" | "cdr")) {
        session.duration_s = Some(d);
    }
    if let Some(link) = recording.filter(|_| session.recording != jt_calls::RecordingState::Off) {
        session.recording = jt_calls::RecordingState::Recording {
            file_ref: Some(link),
        };
    }
    if !step.turns.is_empty() {
        r.calls().append_turns(session.id, step.turns).await?;
    }
    if scenario == "cdr" {
        crate::usecases::calls::charge(deps, ctx, r, &mut session).await?;
    }
    r.calls().update(session.clone(), ctx.now).await?;
    Ok(Some(session))
}

/// How far a PBX event's time may lie from the start of the call it is matched to by number.
pub(super) const NUMBER_MATCH_WINDOW: Duration = Duration::minutes(3);

/// How far the record of a call the PBX could not start may lie from the start of that call: it
/// names no number, so the time is all there is to match by.
pub(super) const FAILED_MATCH_WINDOW: Duration = Duration::seconds(30);

/// The rep's call an event with no id Jeeta knows belongs to. NetGSM's own records carry its call
/// id and never the `crm_id`, so the first thing heard of a call may only name its number: the
/// call placed to that number through the same PBX nearest that time, within
/// [`NUMBER_MATCH_WINDOW`], whose PBX id is not known yet. The record of a call the PBX could not
/// start names no number: it belongs to the one such call placed within [`FAILED_MATCH_WINDOW`],
/// and to none when there are two. Locked; `None` when there is none, and for a call that came in.
pub(super) async fn session_by_number(
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    scenario: &str,
) -> Result<Option<jt_calls::CallSession>, AppError> {
    if !matches!(scenario, "outbound_call" | "cdr")
        || text(&event.payload, "direction") == Some("inbound")
    {
        return Ok(None);
    }
    let last_ten = |number: &str| {
        let digits: Vec<char> = number.chars().filter(char::is_ascii_digit).collect();
        (digits.len() >= 10).then(|| digits[digits.len() - 10..].iter().collect::<String>())
    };
    let numbers: Vec<String> = ["customer_num", "destination", "source"]
        .iter()
        .filter_map(|key| text(&event.payload, key).and_then(last_ten))
        .collect();
    let never_started = scenario == "cdr" && text(&event.payload, "status") == Some("not_started");
    let at = activity_at(event);
    let waiting: Vec<jt_calls::CallSession> = r
        .calls()
        .list(crate::ports::calls::CallFilter {
            direction: Some(jt_calls::CallDirection::Outbound),
            since: Some(at - NUMBER_MATCH_WINDOW),
            limit: crate::ports::calls::MAX_CALL_PAGE,
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter(|s| {
            matches!(s.mode, jt_calls::CallMode::Human { .. })
                && s.crm_id.is_some()
                && s.pbx_unique_id.is_none()
                && event.capability_id == Some(s.capability_id)
                && s.started_at <= at + NUMBER_MATCH_WINDOW
        })
        .collect();
    let nearest = waiting
        .iter()
        .filter(|s| last_ten(&s.counterpart_e164).is_some_and(|n| numbers.contains(&n)))
        .min_by_key(|s| (s.started_at - at).abs())
        .or_else(|| {
            let mut near = waiting.iter().filter(|s| {
                never_started
                    && s.ended_at.is_none()
                    && s.answered_at.is_none()
                    && (s.started_at - at).abs() <= FAILED_MATCH_WINDOW
            });
            near.next().filter(|_| near.next().is_none())
        });
    match nearest {
        // Another event may have taught the call its id meanwhile.
        Some(s) => Ok(r
            .calls()
            .lock(s.id)
            .await?
            .filter(|s| s.pbx_unique_id.is_none())),
        None => Ok(None),
    }
}

/// Correlation requires the exact persisted Message-ID and capability. Never match text, an
/// arbitrary UUID, or a different mailbox's evidence. Claim + result commit together.
pub(super) async fn mail_evidence(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let sent = text(&event.payload, "status") == Some("sent");
    let Some(row) = own_send(r, &event.payload).await? else {
        // The sent folder's copy of an email Jeeta did not send: the business wrote it elsewhere.
        return if sent {
            sent_elsewhere(deps, ctx, r, event, cap).await
        } else {
            Ok("deferred")
        };
    };
    if row.capability_id != cap.id {
        return Ok("deferred");
    }
    let id = row.id;
    let mid = text(&event.payload, "message_id").unwrap_or_default();
    // Only somebody copied on the email did not get it: the email itself went where it was sent.
    if !sent
        && let Some(failed) = text(&event.payload, "recipient")
        && let failed = super::super::copies::people(failed)
        && !failed.is_empty()
        && failed
            .iter()
            .all(|(_, a)| row.intent["mail"]["to"].as_str() != Some(a))
        && let copied = super::super::copies::of_intent(&row.intent)
        && failed.iter().all(|(_, a)| copied.contains(a))
    {
        return Ok("copy_bounced");
    }
    let result = match text(&event.payload, "status") {
        Some("sent") => Ok(crate::ports::connectors::SendReceipt {
            provider_id: mid.into(),
            cost_minor: None,
        }),
        Some("failed" | "complaint") => Err(jt_connector::ConnectorError::permanent(
            "mail delivery failed",
        )),
        _ => return Ok("deferred"),
    };
    if row.state == "queued" {
        return Ok("deferred");
    }
    // An outreach email's bounce or complaint is recorded on its send before the evidence
    // settles the entry (an unknown send becomes bounced, not failed), and stops the sequence.
    if let Some(status @ ("failed" | "complaint")) = text(&event.payload, "status") {
        crate::usecases::outreach::hooks::on_bounce(r, ctx, &row, status == "complaint").await?;
    }
    super::super::replies::record_result_in(deps, ctx, r, id, result, true).await?;
    if matches!(text(&event.payload, "status"), Some("failed" | "complaint")) {
        let conversation = r
            .conversations()
            .get(row.conversation_id)
            .await?
            .ok_or_else(malformed)?;
        let reason = if text(&event.payload, "status") == Some("complaint") {
            SuppressionReason::Complaint
        } else {
            SuppressionReason::Bounce
        };
        r.suppressions()
            .insert(Suppression {
                person_id: conversation.person_id,
                channel: Channel::Email,
                reason,
            })
            .await?;
        record(
            r,
            ctx,
            "inbox.suppression.received",
            "person",
            conversation.person_id,
            json!({"person_id":conversation.person_id,"channel":"email","reason":reason}),
        )
        .await?;
        let m = r
            .messages()
            .get(row.message_id)
            .await?
            .ok_or_else(malformed)?;
        r.messages()
            .set_status(m.id, MsgStatus::Failed, m.external_id, m.cost_minor)
            .await?;
    }
    Ok("consumed")
}

/// The outbox entry whose email polled mail `payload` is about, by its exact `Message-ID`; `None`
/// when Jeeta sent no such email.
pub(crate) async fn own_send(
    r: &mut dyn TenantRepos,
    payload: &Value,
) -> Result<Option<crate::ports::inbox::OutboxRow>, AppError> {
    let Some(mid) = text(payload, "message_id") else {
        return Ok(None);
    };
    let Some(id) = mid
        .strip_prefix('<')
        .and_then(|s| s.split_once('@'))
        .and_then(|(id, _)| uuid::Uuid::parse_str(id).ok())
    else {
        return Ok(None);
    };
    Ok(r.outbox()
        .get(id)
        .await?
        .filter(|row| row.intent["mail"]["message_id"].as_str() == Some(mid)))
}

/// How far a send of Jeeta's and the sent folder's copy of it may be apart when the server gave
/// the copy another `Message-ID`.
pub(super) const OWN_COPY_WINDOW: Duration = Duration::minutes(15);

/// An email the business sent from another mail program (its copy in the mailbox's sent folder):
/// an outbound message authored `business_app` in the conversation of the person it answers, when
/// they are among its recipients, else of its first recipient who is not one of the business's
/// own mailboxes (one with nothing owed is started when there is none), with the files it
/// carried. When it is newer than the conversation's last inbound message and a reply was owed,
/// the business answered: the conversation turns `theirs` and what it answered leaves
/// `events.pending`, as an answer from the phone does ([`app_echo`]).
///
/// Never filed: a machine's own message (`auto-generated`: what a system sends through the
/// mailbox, a sign-in link among them), and a copy whose `Message-ID` the server rewrote of an
/// email Jeeta sent (the same words to the same person, [`OWN_COPY_WINDOW`] apart at most). An
/// automatic answer (`auto-replied`, an out-of-office) is filed as the system's and answers
/// nobody.
pub(super) async fn sent_elsewhere(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    if event.payload["erased_identity"] == true {
        return Ok("erased_identity_drop");
    }
    let auto = text(&event.payload, "auto_submitted")
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| v.starts_with("auto-"));
    if auto
        .as_deref()
        .is_some_and(|v| v.starts_with("auto-generated"))
    {
        return Ok("machine_mail");
    }
    let content = decode(event, Channel::Email, true)?;
    if r.messages()
        .find_by_external_id(cap.id, &content.external_id)
        .await?
        .is_some()
    {
        return Ok("duplicate");
    }
    let own: Vec<String> = r
        .capabilities()
        .list(CapabilityFilter {
            kind: Some("mailbox"),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter_map(|c| c.external_id)
        .map(|a| a.trim().to_lowercase())
        .chain([content.sender.trim().to_lowercase()])
        .collect();
    let to: Vec<(String, String)> = [
        text(&event.payload, "to"),
        text(&event.payload["raw"], "cc"),
        text(&event.payload["raw"], "bcc"),
    ]
    .into_iter()
    .flatten()
    .flat_map(super::super::copies::people)
    .filter(|(_, address)| !own.contains(address))
    .collect();
    let Some(first) = to.first() else {
        return Ok("no_recipient");
    };
    // Whom it answers, when it still goes to them: a forward carries the same reference to
    // somebody else.
    let mut chosen = first;
    if let Some(parent) = text(&event.payload, "in_reply_to")
        && let Some(parent) = r
            .messages()
            .find_by_external_id(cap.id, parent.trim())
            .await?
        && let Some(conv) = r.conversations().get(parent.conversation_id).await?
    {
        let theirs = r.identities().list(conv.person_id).await?;
        if let Some(found) = to.iter().find(|(_, address)| {
            theirs.iter().any(|i| {
                i.active && i.channel == IdentityChannel::Email && i.value_normalized == *address
            })
        }) {
            chosen = found;
        }
    }
    let (name, address) = chosen;
    let person = app_person_by(
        deps,
        ctx,
        r,
        cap,
        &[(IdentityChannel::Email, address)],
        name,
        Source::Channel(Channel::Email),
    )
    .await?;
    let conv = quiet_conversation(deps, ctx, r, cap, person.id).await?;
    let at = activity_at(event);
    let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let body = words(&content.body);
    let recent = r.messages().recent(conv.id, ANSWERED_SCAN).await?;
    if !body.is_empty()
        && recent.iter().any(|m| {
            m.direction == Direction::Outbound
                && m.author != Author::BusinessApp
                && (m.at - at).abs() <= OWN_COPY_WINDOW
                && words(&m.body) == body
        })
    {
        return Ok("own_copy");
    }
    let mut message = Message {
        id: MessageId::from(deps.ids.uuid()),
        workspace_id: ctx.workspace_id,
        conversation_id: conv.id,
        direction: Direction::Outbound,
        author: if auto.is_some() {
            Author::System
        } else {
            Author::BusinessApp
        },
        body: content.body,
        external_id: Some(content.external_id),
        status: MsgStatus::Sent,
        cost_minor: None,
        at,
    };
    let Some(message_id) = r.messages().insert_if_new(message.clone()).await? else {
        return Ok("duplicate");
    };
    message.id = message_id;
    super::super::replies::put_reply(ctx, r, &conv, &message, &Value::Null).await?;
    r.mail_files()
        .link_event_to_message(cap.id, &event.external_id, message_id, person.id)
        .await?;
    let answered = auto.is_none()
        && conv.state == ConvState::Ours
        && conv.last_inbound_at.is_some_and(|inbound| at >= inbound);
    if answered {
        r.conversations()
            .update_state(conv.id, ConvState::Theirs, Some(at))
            .await?;
        settle_answered(ctx, r, cap, conv.id, at).await?;
    }
    super::super::asked::close_answered(ctx, r, conv.id).await?;
    Ok("consumed")
}

pub(super) async fn consent_event(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let p = &event.payload;
    let (channel, recipient, kind, source) = match event.provider {
        Provider::Netgsm
            if matches!(
                cap.kind_key.as_str(),
                "sms_line" | "netgsm_pbx" | "netsipp_pbx"
            ) =>
        {
            let channel = match text(p, "channel") {
                Some("MESAJ") => Channel::Sms,
                Some("ARAMA") => Channel::Phone,
                Some("EPOSTA") => Channel::Email,
                _ => return Ok("deferred"),
            };
            let kind = match (text(p, "status"), p["granted"].as_bool()) {
                (Some("ONAY"), Some(true)) => ConsentKind::Explicit,
                (Some("RET"), Some(false)) => ConsentKind::Withdrawn,
                _ => return Err(malformed()),
            };
            (
                channel,
                text(p, "recipient").ok_or_else(malformed)?,
                kind,
                ConsentSource::IysSync,
            )
        }
        Provider::Mail
            if cap.kind_key == "mailbox" && p["withdrawn"] == true && p["channel"] == "email" =>
        {
            (
                Channel::Email,
                text(p, "from").ok_or_else(malformed)?,
                ConsentKind::Withdrawn,
                ConsentSource::Customer,
            )
        }
        _ => return Ok("deferred"),
    };
    let at = if kind == ConsentKind::Explicit {
        // Arrival time is not proof of a grant's effective time: delayed callbacks must
        // never manufacture permission newer than a recorded withdrawal.
        let Some(at) = text(p, "occurred_at")
            .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok())
            .filter(|at| *at <= event.received_at && *at <= ctx.now)
        else {
            return Ok("deferred");
        };
        at
    } else {
        activity_at(event)
    };
    let normalized = normalise(channel.identity_channel(), recipient).map_err(|_| malformed())?;
    let Some(person) = r
        .people()
        .find_by_identity(channel.identity_channel(), &normalized)
        .await?
    else {
        return Ok("deferred");
    };
    let row = Consent {
        id: ConsentId::from(deps.ids.uuid()),
        person_id: person.id,
        channel,
        kind,
        source,
        at,
        sync_state: if source == ConsentSource::IysSync {
            SyncState::Sent
        } else {
            SyncState::Pending
        },
        attempts: 0,
    };
    r.consents().insert(row.clone()).await?;
    if kind == ConsentKind::Withdrawn {
        r.suppressions()
            .insert(Suppression {
                person_id: person.id,
                channel,
                reason: SuppressionReason::Unsubscribe,
            })
            .await?;
        // An email whose subject is `unsubscribe` is the `mailto:` fallback of a commercial
        // email's `List-Unsubscribe` (spec 2026-10-30-leads-pool-outreach-design.md §3.14): from
        // a person an outreach email reached in the last 90 days, an unsubscribe from it.
        let mailto = event.provider == Provider::Mail
            && text(p, "subject").is_some_and(|s| s.trim().eq_ignore_ascii_case("unsubscribe"));
        if !(mailto
            && crate::usecases::outreach::links::unsubscribed_by_mail(r, ctx, person.id, at)
                .await?)
        {
            crate::usecases::outreach::hooks::on_withdrawn(r, ctx, person.id, channel).await?;
        }
    }
    record(
        r,
        ctx,
        "inbox.consent.received",
        "person",
        person.id,
        json!({"person_id":person.id,"consent_id":row.id,"channel":channel,"kind":kind}),
    )
    .await?;
    Ok("consumed")
}

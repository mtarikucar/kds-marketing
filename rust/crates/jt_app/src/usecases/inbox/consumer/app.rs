//! What the business wrote in the WhatsApp app on its own phone, and the history it shared.

use super::*;

/// The person a WhatsApp Business app's item is about (its customer's number `number`), matched
/// or created as a live message's sender is, under `source`; the erased are refused as for any
/// inbound item.
pub(super) async fn app_person(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    cap: &Capability,
    number: &str,
    name: &str,
    source: Source,
) -> Result<Person, AppError> {
    app_person_by(
        deps,
        ctx,
        r,
        cap,
        &[(IdentityChannel::Phone, number)],
        name,
        source,
    )
    .await
}

/// [`app_person`] by the customer's `identities`, the first their own (a number, or a
/// business-scoped user id), any other linked to them as an inbound message's are (a merge
/// suggested when another person holds it); the erased are refused as for any inbound item.
pub(super) async fn app_person_by(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    cap: &Capability,
    identities: &[(IdentityChannel, &str)],
    name: &str,
    source: Source,
) -> Result<Person, AppError> {
    let &(own, value) = identities
        .first()
        .ok_or_else(|| AppError::internal("no identity for the app's customer"))?;
    super::super::erasure::check_identity(r, own, &identity_key(cap, own, value)?).await?;
    Ok(people::match_or_create(
        deps,
        ctx,
        r,
        people::CreateInput {
            display_name: clean_name(name),
            identities: identities
                .iter()
                .map(|&(channel, value)| people::IdentityInput {
                    channel,
                    value: value.to_owned(),
                    capability_id: Some(cap.id),
                })
                .collect(),
            source,
        },
        Some(0),
    )
    .await?
    .person)
}

/// The person's conversation with `cap`, or a new one with nothing owed in it: open, with no
/// inbound activity (so no reply is owed and no customer service window opens), as a send to a
/// new person starts one.
pub(super) async fn quiet_conversation(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    cap: &Capability,
    person: PersonId,
) -> Result<Conversation, AppError> {
    if let Some(c) = r.conversations().find(person, cap.id).await? {
        return Ok(c);
    }
    let c = Conversation {
        id: ConversationId::from(deps.ids.uuid()),
        workspace_id: ctx.workspace_id,
        person_id: person,
        capability_id: cap.id,
        kind_key: cap.kind_key.clone(),
        state: ConvState::Open,
        executor: Executor::Agent,
        executor_generation: 0,
        last_inbound_at: None,
        last_outbound_at: None,
        created_at: ctx.now,
        updated_at: ctx.now,
    };
    r.conversations().insert_for_send(c.clone()).await?;
    Ok(c)
}

/// Whether two WhatsApp numbers are one: their digits match.
pub(super) fn same_number(a: &str, b: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (a, b) = (digits(a), digits(b));
    !a.is_empty() && a == b
}

/// A message of a WhatsApp Business app's shared history (`EventKind::History`,
/// `{history_message, thread, business_number}`): filed in the person's conversation at its own
/// time, from the customer, or from the business (`business_app`) when the business sent it,
/// stored as a live message's text is ([`whatsapp_body`]; a placeholder for a file with no text,
/// until its file comes: [`history_media`]), a file it names by its media id recorded for the
/// media job. The past is owed nothing: a conversation it creates is open with no inbound
/// activity, no journey event is written, no window opens. A message already filed (its `wamid`,
/// by a live webhook or an earlier delivery) is not filed again. A chunk's progress and a refusal
/// to share are recorded (`inbox.whatsapp_history`), the refusal under its code.
pub(super) async fn history(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let p = &event.payload;
    if let Some(chunk) = p.get("history_chunk") {
        record(
            r,
            ctx,
            "inbox.whatsapp_history",
            "capability",
            cap.id,
            json!({
                "phase": chunk["phase"],
                "chunk_order": chunk["chunk_order"],
                "progress": chunk["progress"],
                "messages": p["messages"],
            }),
        )
        .await?;
        return Ok("consumed");
    }
    if let Some(error) = p.get("history_error") {
        record(
            r,
            ctx,
            "inbox.whatsapp_history",
            "capability",
            cap.id,
            json!({ "declined": true, "code": error["code"] }),
        )
        .await?;
        return Ok("consumed");
    }
    if p["history_media"] == true {
        return history_media(deps, ctx, r, event, cap).await;
    }
    let m = &p["history_message"];
    let Some(wamid) = text(m, "id") else {
        return Err(malformed());
    };
    // A shared history thread with a customer known without their number is not filed yet:
    // given up, never retried.
    let Some(customer) = a_number(text(p, "thread")) else {
        return abandon(r, ctx, event, "app_history_without_number").await;
    };
    if r.messages()
        .find_by_external_id(cap.id, wamid)
        .await?
        .is_some()
    {
        return Ok("duplicate");
    }
    let from_business = text(m, "to").is_some()
        || text(m, "from")
            .zip(text(p, "business_number"))
            .is_some_and(|(from, business)| same_number(from, business));
    // The business deleted it from the app before its history came: filed deleted, keeping nothing.
    let deleted = from_business && deletion_seen(r, wamid, REVOKED_SUFFIX).await?;
    let source = Source::Channel(Channel::WhatsApp);
    let person = app_person(deps, ctx, r, cap, customer, "", source).await?;
    let conv = quiet_conversation(deps, ctx, r, cap, person.id).await?;
    let (direction, author, status) = if from_business {
        (Direction::Outbound, Author::BusinessApp, MsgStatus::Sent)
    } else {
        (Direction::Inbound, Author::Customer, MsgStatus::Received)
    };
    let inserted = r
        .messages()
        .insert_if_new(Message {
            id: MessageId::from(deps.ids.uuid()),
            workspace_id: ctx.workspace_id,
            conversation_id: conv.id,
            direction,
            author,
            body: if deleted {
                DELETED_MARKER.to_owned()
            } else {
                whatsapp_body(m).unwrap_or_default()
            },
            external_id: Some(wamid.to_owned()),
            status,
            cost_minor: None,
            at: activity_at(event),
        })
        .await?;
    let Some(message_id) = inserted else {
        return Ok("duplicate");
    };
    if direction == Direction::Inbound {
        // The consumer's contract for every new inbound message; an older one never becomes
        // the conversation's latest sender.
        let normalized = sender_key(cap, Channel::WhatsApp, customer)?;
        let sender = r
            .identities()
            .list(person.id)
            .await?
            .into_iter()
            .find(|i| i.channel == IdentityChannel::Phone && i.value_normalized == normalized)
            .ok_or_else(|| AppError::internal("matched history identity missing"))?;
        r.messages()
            .record_inbound_sender(message_id, sender.id)
            .await?;
    }
    if deleted {
        r.inbound_events().mask_unsent(event.id).await?;
        return Ok("unsent");
    }
    // A file the history message names by its media id (a placeholder names none: its file comes
    // in a webhook of its own, `history_media`), fetched by the media job.
    let files = super::super::media::whatsapp_file(m).into_iter().collect();
    let media_direction = match direction {
        Direction::Inbound => MediaDirection::Inbound,
        Direction::Outbound => MediaDirection::Outbound,
    };
    super::super::media::record(deps, r, cap.id, message_id, media_direction, files, ctx.now)
        .await?;
    Ok("consumed")
}

/// The file of a shared history message sent as a placeholder (`media_placeholder`), named in a
/// webhook of its own after the history (`EventKind::History`, `{history_message, history_media:
/// true}`, the message's `wamid` and its file's media id; Meta sends it for messages of about the
/// last 14 days): recorded on the message already filed for that `wamid`, to be fetched by the
/// media job by its media id, as any WhatsApp file is; and the message, stored with no text,
/// reads as what it carries ([`whatsapp_body`]: the file's marker and caption). Deferred while
/// that message is not filed yet; nothing is done for an erased person's message.
pub(super) async fn history_media(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let m = &event.payload["history_message"];
    let Some(wamid) = text(m, "id") else {
        return Err(malformed());
    };
    let Some(message) = r.messages().find_by_external_id(cap.id, wamid).await? else {
        return Ok("deferred");
    };
    let conv = r
        .conversations()
        .get(message.conversation_id)
        .await?
        .ok_or_else(|| AppError::internal("a stored message has no conversation"))?;
    if r.erasure().get(conv.person_id).await?.is_some() {
        return Ok("erased_identity_drop");
    }
    // A deleted message never takes a file: what came for it is masked too.
    if message.body == DELETED_MARKER {
        r.inbound_events().mask_unsent(event.id).await?;
        return Ok("unsent");
    }
    let Some(file) = super::super::media::whatsapp_file(m) else {
        return Ok("not_media");
    };
    let direction = match message.direction {
        Direction::Inbound => MediaDirection::Inbound,
        Direction::Outbound => MediaDirection::Outbound,
    };
    super::super::media::record(deps, r, cap.id, message.id, direction, vec![file], ctx.now)
        .await?;
    if message.body.trim().is_empty()
        && let Some(body) = whatsapp_body(m)
    {
        r.messages().fill_blank_body(message.id, &body).await?;
    }
    Ok("consumed")
}

/// What the business sent from the WhatsApp Business app (`smb_message_echoes`,
/// `EventKind::MessageEcho` with `{echo}`): an outbound message authored `business_app` in the
/// person's conversation (one with nothing owed is started when there is none), stored as an
/// inbound message's text is (a file's marker and its caption), its file recorded to be fetched
/// by its media id (`media`). The person is
/// the customer's number's (`to`), else, for a customer known without their number, their
/// business-scoped user id's (`to_user_id`), or the number an earlier message carried beside
/// that id when no identity knows it yet (`number_beside`, as for an inbound message); with both,
/// the number's, the id linked to them as for an inbound message carrying both (a merge
/// suggested when they are two people). Neither
/// usable: given up (`app_echo_without_number`), never retried. Deduplicated by
/// its `wamid` only, against every message filed (what Jeeta sent included, once its send
/// recorded the `wamid`): the business typed it on the phone, so a send of Jeeta's in flight with
/// the same text is not it. When it is newer than the conversation's last inbound message and
/// the conversation was owed a reply, the business answered from the phone: the conversation
/// turns `theirs` and the customer's messages it answered leave `events.pending`
/// ([`settle_answered`]), so no agent answers again. Nothing else reacts to it.
///
/// Two echoes are about an earlier message instead ([`app_revoke`], [`app_edit`]): the business
/// deleted (`revoke`) or edited (`edit`) what it sent. A reaction the business took back stores
/// nothing.
pub(super) async fn app_echo(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
    gone: &mut Vec<jt_studio::FileId>,
) -> Result<&'static str, AppError> {
    let e = &event.payload["echo"];
    match text(e, "type") {
        Some("revoke") => return app_revoke(ctx, r, e, cap, gone).await,
        Some("edit") => return app_edit(r, e, cap).await,
        _ if reaction_removed(e) => return Ok("reaction_removed"),
        _ => {}
    }
    let Some(wamid) = text(e, "id") else {
        return Err(malformed());
    };
    let user = text(e, "to_user_id").filter(|u| is_whatsapp_user_id(u));
    let number = a_number(text(e, "to"));
    // Addressed by id alone: the number stored beside the id, when no identity knows it yet,
    // finds the customer as it does for their inbound message.
    let stored = match (number, user) {
        (None, Some(user)) => number_beside(r, cap, user).await?,
        _ => None,
    };
    let customer: Vec<(IdentityChannel, &str)> = match (number.or(stored.as_deref()), user) {
        (Some(number), user) => std::iter::once((IdentityChannel::Phone, number))
            .chain(user.map(|u| (IdentityChannel::WhatsAppUser, u)))
            .collect(),
        (None, Some(user)) => vec![(IdentityChannel::WhatsAppUser, user)],
        (None, None) => return abandon(r, ctx, event, "app_echo_without_number").await,
    };
    if r.messages()
        .find_by_external_id(cap.id, wamid)
        .await?
        .is_some()
    {
        return Ok("duplicate");
    }
    // The business deleted it from the app before its echo came: filed deleted, keeping nothing,
    // and answering nothing.
    let deleted = deletion_seen(r, wamid, REVOKED_SUFFIX).await?;
    let body = if deleted {
        DELETED_MARKER.to_owned()
    } else {
        whatsapp_body(e).unwrap_or_default()
    };
    let source = Source::Channel(Channel::WhatsApp);
    let person = app_person_by(deps, ctx, r, cap, &customer, "", source).await?;
    let conv = quiet_conversation(deps, ctx, r, cap, person.id).await?;
    let at = activity_at(event);
    let mut message = Message {
        id: MessageId::from(deps.ids.uuid()),
        workspace_id: ctx.workspace_id,
        conversation_id: conv.id,
        direction: Direction::Outbound,
        author: Author::BusinessApp,
        body,
        external_id: Some(wamid.to_owned()),
        status: MsgStatus::Sent,
        cost_minor: None,
        at,
    };
    let Some(message_id) = r.messages().insert_if_new(message.clone()).await? else {
        return Ok("duplicate");
    };
    if deleted {
        r.inbound_events().mask_unsent(event.id).await?;
        return Ok("unsent");
    }
    message.id = message_id;
    super::super::replies::put_reply(ctx, r, &conv, &message, &Value::Null).await?;
    // The file the business sent from the app, fetched by the media job by its media id.
    let files = super::super::media::event_files(&event.payload);
    super::super::media::record(
        deps,
        r,
        cap.id,
        message_id,
        MediaDirection::Outbound,
        files,
        ctx.now,
    )
    .await?;
    let answered =
        conv.state == ConvState::Ours && conv.last_inbound_at.is_some_and(|inbound| at >= inbound);
    if answered {
        r.conversations()
            .update_state(conv.id, ConvState::Theirs, Some(at))
            .await?;
        settle_answered(ctx, r, cap, conv.id, at).await?;
    }
    super::super::asked::close_answered(ctx, r, conv.id).await?;
    Ok("consumed")
}

/// The business deleted, from the WhatsApp Business app, a message it sent (`smb_message_echoes`,
/// `type: revoke`, `revoke.original_message_id`): the outbound message of that id is deleted as
/// [`delete_message`] says (its body `[deleted]`, its files gone, its echo's event masked). One
/// never stored stores nothing (only an echo's event of that id is masked). Nothing else changes.
pub(super) async fn app_revoke(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    e: &Value,
    cap: &Capability,
    gone: &mut Vec<jt_studio::FileId>,
) -> Result<&'static str, AppError> {
    let Some(original) = text(&e["revoke"], "original_message_id") else {
        return Ok("unsent_unknown");
    };
    let found = outbound(r, cap, original).await?;
    delete_message(ctx, r, found, original, &[EventKind::MessageEcho], gone).await
}

/// The business edited, from the WhatsApp Business app, a message it sent (`smb_message_echoes`,
/// `type: edit`, `edit.original_message_id`, the new content in `edit.message`): the outbound
/// message of that id takes the new content's text, as a message of its kind is stored
/// ([`whatsapp_body`]), once (`MessageRepo::replace_body`, from the body it has now). A deleted
/// message stays deleted; an edit with no readable content, or of a message never stored,
/// changes nothing. WhatsApp edits a text or a caption only: a file the message carries stays the
/// one it had, never fetched again.
pub(super) async fn app_edit(
    r: &mut dyn TenantRepos,
    e: &Value,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let edit = &e["edit"];
    let Some(original) = text(edit, "original_message_id") else {
        return Ok("edit_unknown");
    };
    let Some(m) = outbound(r, cap, original).await? else {
        return Ok("edit_unknown");
    };
    let conv = r
        .conversations()
        .get(m.conversation_id)
        .await?
        .ok_or_else(|| AppError::internal("a stored message has no conversation"))?;
    if r.erasure().get(conv.person_id).await?.is_some() {
        return Ok("erased_identity_drop");
    }
    let Some(body) = whatsapp_body(&edit["message"]).filter(|b| !b.trim().is_empty()) else {
        return Ok("edit_unknown");
    };
    if m.body != DELETED_MARKER && m.body != body {
        r.messages().replace_body(m.id, &m.body, &body).await?;
    }
    Ok("consumed")
}

/// How many of a conversation's latest messages [`settle_answered`] looks through.
pub(super) const ANSWERED_SCAN: u32 = 50;

/// The customer's messages of conversation `conv` that the business answered from the phone or
/// the platform's app (at or before `answered_at`) and that still wait in `events.pending`,
/// marked processed: the owner replied, so no agent is put to them afterwards (owner decision
/// 2026-11-03: the conversation goes `theirs` and the agent stays out). Each is found by its
/// provider id (a `wamid`, a `mid`, or a TikTok message's id under its event's prefix,
/// `tiktok::event_external_id`), among the latest [`ANSWERED_SCAN`] messages; one already
/// processed keeps its time.
pub(super) async fn settle_answered(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    cap: &Capability,
    conv: ConversationId,
    answered_at: OffsetDateTime,
) -> Result<(), AppError> {
    for m in r.messages().recent(conv, ANSWERED_SCAN).await? {
        let Some(wamid) = m.external_id.as_deref() else {
            continue;
        };
        if m.direction != Direction::Inbound || m.at > answered_at {
            continue;
        }
        // An email's event is keyed by its place in the mailbox, found by its `Message-ID`.
        if cap.kind_key == "mailbox" {
            let events = r
                .inbound_events()
                .mail_events(cap.id, &[wamid.to_owned()])
                .await?;
            for e in events
                .iter()
                .filter(|e| e.kind == EventKind::Message && e.processed_at.is_none())
            {
                r.inbound_events().mark_processed(e.id, ctx.now).await?;
            }
            continue;
        }
        let provider = if cap.kind_key == super::super::tiktok::KIND {
            Provider::Tiktok
        } else {
            Provider::Meta
        };
        let key = super::super::tiktok::event_external_id(&cap.kind_key, wamid);
        if let Some(e) = r.inbound_events().find_external(provider, &key).await?
            && e.processed_at.is_none()
            && e.capability_id == Some(cap.id)
        {
            r.inbound_events().mark_processed(e.id, ctx.now).await?;
        }
    }
    Ok(())
}

/// A contact of the WhatsApp Business app (`smb_app_state_sync`, `EventKind::ContactSync`,
/// `{state_sync}`): an `add` becomes a person with that phone identity, named as the app names
/// them, matched as any first contact is (an existing identity is reused, its person kept as it
/// is); a `remove` changes nobody (an address book is not an erasure request) and is only
/// recorded (`inbox.whatsapp_contact_removed`, without the number).
pub(super) async fn app_contact(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let item = &event.payload["state_sync"];
    match text(item, "action") {
        Some("add") => {
            // An app contact without a number a person can be filed under (a customer known by
            // their user id) is not filed yet: given up, never retried.
            let Some(number) = a_number(text(&item["contact"], "phone_number")) else {
                return abandon(r, ctx, event, "app_contact_without_number").await;
            };
            let name = text(&item["contact"], "full_name")
                .or_else(|| text(&item["contact"], "first_name"))
                .unwrap_or_default();
            app_person(deps, ctx, r, cap, number, name, Source::Import).await?;
            Ok("consumed")
        }
        Some("remove") => {
            record(
                r,
                ctx,
                "inbox.whatsapp_contact_removed",
                "capability",
                cap.id,
                json!({}),
            )
            .await?;
            Ok("consumed")
        }
        _ => Ok("deferred"),
    }
}

/// A WhatsApp Business Account's own event (`account_update`, `{account_update}`): a
/// disconnection (`PARTNER_REMOVED`, with Meta's `disconnection_info.reason`) or an offboarding
/// (`ACCOUNT_OFFBOARDED`) turns every live `whatsapp_cloud` capability of the workspace whose asset
/// names that account `unreachable`, asking for a reconnection with the reason
/// (`super::super::super::connector::authorization_removed`: left alone when verified since the event).
/// Any other account event is not the inbox's (kept for the agent).
pub(super) async fn account_update(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let value = &event.payload["account_update"];
    let Some(what @ ("PARTNER_REMOVED" | "ACCOUNT_OFFBOARDED")) = text(value, "event") else {
        return Ok("not_inbox");
    };
    let account = text(&value["waba_info"], "waba_id")
        .or_else(|| cap.connector_public["asset"]["waba_id"].as_str())
        .ok_or_else(malformed)?
        .to_owned();
    let reason = match text(&value["disconnection_info"], "reason") {
        Some(why) => format!(
            "WhatsApp {what}: {}",
            why.chars().take(60).collect::<String>()
        ),
        None => format!("WhatsApp {what}"),
    };
    let held: Vec<_> = r
        .capabilities()
        .list(CapabilityFilter {
            kind: Some("whatsapp_cloud"),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter(|c| {
            c.status != StoredStatus::Retired
                && c.connector_public["asset"]["waba_id"].as_str() == Some(account.as_str())
        })
        .map(|c| c.id)
        .collect();
    let occurred_at =
        text(&event.payload, "occurred_at").and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok());
    for id in held {
        crate::usecases::connector::authorization_removed(r, ctx, id, &reason, occurred_at).await?;
    }
    Ok("consumed")
}

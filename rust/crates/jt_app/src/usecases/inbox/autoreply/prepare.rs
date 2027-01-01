//! A conversation taken for one answer, and everything the answer rests on.

use super::*;

pub(super) enum Prepared {
    /// The request without the customer's images, and what to fetch them by.
    Ready(Box<Snapshot>, Box<ModelRequest>, Box<Looking>),
    Done(Worked),
}

/// What the model is to see of the customer's files, read under the run's lock in [`prepare`]
/// and fetched without it in [`see`]: the messages the history is made of, the latest images
/// among them (at most [`MAX_IMAGES`], every image of a message counted) by where each is read
/// from, the customer's documents (the latest [`MAX_DOCUMENTS`] readable ones to read from the
/// store), and the capability's credential and public fields to fetch images from the provider
/// with.
pub(super) struct Looking {
    pub(super) messages: Vec<Message>,
    pub(super) images: Vec<ImagePlan>,
    pub(super) documents: Vec<(MessageId, Vec<DocumentPlan>)>,
    pub(super) access: Option<(jt_connector::Credential, serde_json::Value)>,
    /// The messages a customer's WhatsApp reactions answer, by the reaction's id: who wrote the
    /// message reacted to and a short start of it ([`reactions`]).
    pub(super) reactions: HashMap<MessageId, (Speaker, String)>,
    /// Who of the business wrote its messages ([`Senders`]): how they are told
    /// ([`sender_label`]).
    pub(super) senders: Senders,
    /// The latest stories the messages are about, to read in memory ([`StoryPlan`]).
    pub(super) stories: Vec<StoryPlan>,
    /// The capability's public fields, to read a story with (`MessagingSender::fetch_story_image`
    /// takes no credential), when there is a story to read.
    pub(super) public: Option<serde_json::Value>,
}

/// The most stories one request reads and shows: those of the latest messages about one.
pub(super) const MAX_STORIES: usize = 2;

/// A story a message is about, to read for the model in memory ([`see`]), never kept: the
/// business's story a customer replied to (`[story reply]`), or a story shared in the chat, by
/// the customer or by the business (`[shared story]`). By the address its stored event names
/// (`story::story_address`); none once the event was masked or when it names none.
pub(super) struct StoryPlan {
    pub(super) message: MessageId,
    pub(super) address: Option<String>,
}

/// Where a customer's photo is read from for the model, in memory.
pub(super) enum ImageSource {
    /// The inbox's store, where the media job kept it.
    Stored(jt_studio::FileId),
    /// The provider's media API, by the media id its event names (WhatsApp).
    MediaId(String),
    /// The address its event names (Instagram, Messenger: `MessagingSender::fetch_webhook_media`).
    Address(crate::ports::connectors::WebhookMedia),
}

/// The images of one customer message to look at: the latest ones of it, in their order in the
/// message, each by where it is read from (`None` when nowhere is known), and how many of its
/// earlier ones the limit left out.
pub(super) struct ImagePlan {
    pub(super) message: MessageId,
    pub(super) sources: Vec<Option<ImageSource>>,
    pub(super) earlier: usize,
}

/// What is to be done with one document of a customer's message, decided under the run's lock.
pub(super) enum DocumentPlan {
    /// A PDF the store keeps, to read and show.
    Pdf(jt_studio::FileId),
    /// A plain-text or CSV file the store keeps, to read and quote.
    Text(jt_studio::FileId),
    /// Not read: the model is told so with this note.
    Told(&'static str),
}

/// A file of the customer's, or a story a message is about (the customer's, or one the business
/// shared), as the run came to it.
pub(crate) enum Seen {
    /// An image fetched, of a type the model reads, within [`MAX_IMAGE_BYTES`]: shown.
    Image(Image),
    /// An image not fetched, too large or of another type: the model is told it cannot see it.
    Unseen,
    /// An image of the message older than the latest [`MAX_IMAGES`]: the model is told so.
    Earlier,
    /// A PDF read from the store: shown as a document.
    Pdf(Document),
    /// A plain-text or CSV file's text (at most [`MAX_TEXT_FILE_CHARS`]), and whether it was
    /// cut: quoted.
    Text(String, bool),
    /// A document not shown: the model is told so with this note.
    Told(&'static str),
    /// A story read from the provider in memory, an image: shown.
    Story(Image),
    /// A story that is a video: the model is told it cannot watch it.
    StoryVideo,
    /// A story no longer there (its event masked or naming no address, or the provider serving
    /// nothing for it): the model is told so.
    StoryGone,
    /// A story too large to show within the run's bytes (its picture is not deleted, only not
    /// shown): the model is told it could not be shown.
    StoryTooLarge,
    /// A story not read (no time left, too many read at once, a failure, bytes neither an image
    /// nor a video): the model is told it cannot see it.
    StoryUnread,
}

/// Lets queue row `row` rest: nothing due, no run holding it; when a person handed the
/// conversation back is kept.
pub(super) async fn idle(r: &mut dyn TenantRepos, mut row: QueueRow) -> Result<(), AppError> {
    row.due_at = None;
    row.lease_until = None;
    row.attempts = 0;
    r.auto_reply().queue_save(&row).await
}

/// What taking a queue row came to.
pub(super) enum Taken {
    /// Not takeable (any more).
    No,
    /// It took [`AUTOREPLY_MAX_ATTEMPTS`] attempts already: set to rest, the owner is asked.
    GiveUp,
    /// Leased for this attempt, counted.
    Go,
}

/// Takes queue row `id` in a transaction of its own, before any step that could fail: the
/// attempt is counted and the row leased, so a run that fails on its way (a read, a check, the
/// model) is tried again only after the lease, and at most [`AUTOREPLY_MAX_ATTEMPTS`] times.
pub(super) async fn take(deps: &Deps, ctx: &Ctx, id: ConversationId) -> Result<Taken, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let Some(mut row) = r.auto_reply().queue_lock(id).await? else {
        return Ok(Taken::No);
    };
    if !row.takeable(ctx.now) {
        return Ok(Taken::No);
    }
    if row.attempts >= AUTOREPLY_MAX_ATTEMPTS + GIVE_UP_RETRIES {
        // Even the hand-over kept failing: the row rests (nothing due, not takeable), and the
        // owner is asked with the plainest write there is (`kept_plainly`: the owner's item, no
        // line to the customer), so a person's work list has it.
        idle(r.as_mut(), row).await?;
        if let Some(c) = r
            .conversations()
            .get(id)
            .await?
            .filter(|c| c.executor == Executor::Agent && c.state == ConvState::Ours)
        {
            kept_plainly(deps, ctx, r.as_mut(), &c).await?;
        }
        r.commit().await?;
        warn(Some(ctx.workspace_id), "give_up_failed");
        return Ok(Taken::No);
    }
    if row.attempts >= AUTOREPLY_MAX_ATTEMPTS {
        // Kept leased while the hand-over is tried: it rests only once that is recorded.
        row.attempts += 1;
        row.due_at = None;
        row.lease_until = Some(ctx.now + AUTOREPLY_LEASE);
        r.auto_reply().queue_save(&row).await?;
        r.commit().await?;
        return Ok(Taken::GiveUp);
    }
    row.attempts += 1;
    row.due_at = None;
    row.lease_until = Some(ctx.now + AUTOREPLY_LEASE);
    r.auto_reply().queue_save(&row).await?;
    r.commit().await?;
    Ok(Taken::Go)
}

/// The conversation of a row that kept failing asks the owner (`failed`), when it is still the
/// agent's and `ours`.
pub(super) async fn give_up(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
) -> Result<Worked, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let row = r.auto_reply().queue_lock(id).await?;
    let c = r.conversations().lock(id).await?;
    let still = c
        .as_ref()
        .filter(|c| c.executor == Executor::Agent && c.state == ConvState::Ours);
    let Some(c) = still else {
        if let Some(row) = row {
            idle(r.as_mut(), row).await?;
        }
        r.commit().await?;
        return Ok(Worked::Skipped);
    };
    let c = c.clone();
    if let Some(row) = row {
        idle(r.as_mut(), row).await?;
    }
    let line = hand_over(
        deps,
        ctx,
        r.as_mut(),
        &c,
        HandOver {
            run_id: None,
            reason: "failed",
            by: By::Server,
            summary: None,
            line: None,
            fate: LineFate::Empty,
            images: None,
            why: Vec::new(),
        },
    )
    .await?;
    r.commit().await?;
    send_line(deps, ctx, line).await;
    Ok(Worked::HandedOver)
}

/// Sends the line a hand-over or a keep queued (`line`), after its transaction committed: the
/// row's own fences and receipt settle it; a failure here is the outbox's to recover.
pub(super) async fn send_line(deps: &Deps, ctx: &Ctx, line: Option<Uuid>) {
    if let Some(outbox) = line
        && let Err(e) = replies::send_step(deps, ctx, outbox).await
    {
        warn(Some(ctx.workspace_id), e.code.as_str());
    }
}

/// Step 1 (see `autoreply`'s docs), on a row [`take`] leased.
pub(super) async fn prepare(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
) -> Result<Prepared, AppError> {
    let now = ctx.now;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(now).await?;
    let Some(row) = r.auto_reply().queue_lock(id).await? else {
        return Ok(Prepared::Done(Worked::Skipped));
    };
    let c = r.conversations().lock(id).await?;
    let live = Live::read(r.as_mut()).await?;
    let auto = live.as_ref().and_then(|l| l.settings.auto_reply.clone());
    let mut reason = match (&c, &auto) {
        (Some(c), Some(auto)) => eligible(r.as_mut(), c, auto).await?.err(),
        _ => Some("setting_off"),
    };
    // An automatic answer is made of the knowledge base: with its line to the inbox taken off
    // the map, nothing is answered automatically.
    if reason.is_none() && !crate::usecases::flow::knowledge_on(r.as_mut(), "inbox").await? {
        reason = Some("line_off");
    }
    if let Some(reason) = reason {
        idle(r.as_mut(), row).await?;
        record(
            r.as_mut(),
            ctx,
            "inbox.autoreply.skipped",
            "conversation",
            id,
            json!({ "reason": reason }),
        )
        .await?;
        r.commit().await?;
        return Ok(Prepared::Done(Worked::Skipped));
    }
    let (Some(c), Some(auto), Some(live)) = (c, auto, live) else {
        return Err(AppError::internal(
            "an eligible conversation without its setting",
        ));
    };
    // The conversation's messages read once (`presence::Around`), as far back as the silence, the
    // person's current journey and the latest messages the model reads go (at most the latest
    // [`MAX_INBOX_PAGE`](crate::ports::inbox::MAX_INBOX_PAGE)): whether a person is there,
    // whether a person on the team stated money, and how the model reads the business's messages.
    let messages = r.messages().recent(id, MAX_HISTORY).await?;
    let journey = r.journeys().open_for(c.person_id).await?;
    let from = [
        Some(now - Duration::minutes(i64::from(auto.quiet_minutes()))),
        journey.as_ref().map(|j| j.opened_at),
        messages.first().map(|m| m.at),
    ]
    .into_iter()
    .flatten()
    .min()
    .unwrap_or(now);
    let around = super::super::presence::Around::read(r.as_mut(), &c, from).await?;
    // A person of the business wrote in it since the run was planned (an echo that came late, an
    // answer while the row was due): the run waits for the end of their silence, uncounted, and
    // its row is due then (`quiet_until`). By then the conversation is `theirs` if they answered
    // the customer, and nothing is sent.
    if let Some(until) = quiet_until(&around, &auto, row.handed_back_at, now) {
        let mut row = row;
        row.due_at = Some(until);
        row.lease_until = None;
        row.attempts = 0;
        r.auto_reply().queue_save(&row).await?;
        record(
            r.as_mut(),
            ctx,
            "inbox.autoreply.skipped",
            "conversation",
            id,
            json!({ "reason": "person_present" }),
        )
        .await?;
        r.commit().await?;
        return Ok(Prepared::Done(Worked::Skipped));
    }
    let capability = r
        .capabilities()
        .find(c.capability_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such capability"))?;
    let hand = |reason: &'static str| (reason, By::Server);
    let held_back = if !crate::usecases::calls::within_hours(&capability, now)? {
        Some(hand("outside_active_hours"))
    } else {
        // An answer and its check: two calls, each counted.
        let today = today(r.as_mut(), &capability, Some(id), now).await?;
        limit_after(today, 2).map(hand)
    };
    if let Some((reason, by)) = held_back {
        let line = hand_over(
            deps,
            ctx,
            r.as_mut(),
            &c,
            HandOver {
                run_id: None,
                reason,
                by,
                summary: None,
                line: None,
                fate: LineFate::Empty,
                images: None,
                why: Vec::new(),
            },
        )
        .await?;
        // The business's own words for a customer who writes while it is closed.
        let away = r.workspace_policy().read().await?.inbox.community.away;
        let line = if reason == "outside_active_hours" && away.on {
            fixed_line(
                deps,
                ctx,
                r.as_mut(),
                &c,
                None,
                &away.text,
                AWAY_LINE_GAP,
                true,
            )
            .await?
        } else {
            line
        };
        idle(r.as_mut(), row).await?;
        r.commit().await?;
        send_line(deps, ctx, line).await;
        return Ok(Prepared::Done(Worked::HandedOver));
    }
    let channel = conversation_channel(&c.kind_key)
        .ok_or_else(|| AppError::internal("a served conversation's channel"))?;
    // Who wrote the business's messages does not matter here: only who spoke last, and what.
    let history = history(
        &messages,
        &HashMap::new(),
        &HashMap::new(),
        &Senders::default(),
    );
    // The customer deleted everything they wrote since the last answer: nothing is left to answer.
    if history
        .last()
        .is_none_or(|t| t.speaker != Speaker::Customer)
        || only_deleted_since_answer(&messages)
    {
        idle(r.as_mut(), row).await?;
        record(
            r.as_mut(),
            ctx,
            "inbox.autoreply.skipped",
            "conversation",
            id,
            json!({ "reason": "nothing_to_answer" }),
        )
        .await?;
        r.commit().await?;
        return Ok(Prepared::Done(Worked::Skipped));
    }
    let human_priced = human_priced(&around, journey.as_ref(), now.year());
    // A price was already given to this customer in the journey (a person's, or a quote that went
    // out): the cards' prices are no longer for the replies to state, only the prices given.
    let quotes = match &journey {
        Some(j) => journey_quotes(r.as_mut(), j.id).await?,
        None => Vec::new(),
    };
    let cards_priced = !human_priced && quotes.is_empty();
    let senders = Senders::of(&around, &messages);
    let customer_notes = customer_notes(r.as_mut(), &c).await?;
    let quoted: Vec<i64> = quotes.iter().map(|q| q.amount_minor).collect();
    let known = given_prices(&around, &customer_notes, &quoted, now.year());
    let paying = names_payment(&messages, &customer_notes);
    let asks_price = history.last().is_some_and(|t| {
        let text: Vec<&str> = t
            .parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } => Some(text.as_str()),
                Part::Image { .. } | Part::Document { .. } => None,
            })
            .collect();
        asks_price(&text.join("\n"), now.year())
    });
    let looking = looking(deps, r.as_mut(), &capability, channel, messages, senders).await?;
    let frame = r.strategy().current_approved().await?;
    let price = auto
        .price
        .clone()
        .ok_or_else(|| AppError::internal("an eligible setting without its range"))?;
    let range = Range {
        min_minor: price.min_minor,
        max_minor: price.max_minor,
    };
    let bargain = bargain(r.as_mut(), &c, &auto, range, now).await?;
    let mut system_workspace = workspace_part(&live, frame.as_ref(), &price, human_priced);
    if let Some(policy) = bargaining_part(&auto) {
        system_workspace.push_str(&policy);
    }
    // The model is told what a hand-over does (the agent keeps every conversation), and which
    // points of this conversation the team was asked about already (still open).
    system_workspace.push_str(KEEP_PART);
    let asked: Vec<String> = r
        .auto_reply()
        .owner_items_open(id)
        .await?
        .into_iter()
        .map(|i| i.reason)
        .collect();
    let notes: Vec<String> = [
        (!customer_notes.is_empty()).then(|| notes_part(&customer_notes)),
        bargaining_note(&auto, bargain.as_ref(), human_priced),
        (!asked.is_empty()).then(|| keep_note(&asked)),
        (!cards_priced).then(|| GIVEN_ONLY.to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let system_note = (!notes.is_empty()).then(|| notes.join("\n"));
    let snapshot = Snapshot {
        channel,
        generation: c.executor_generation,
        activity_revision: r.conversations().send_state(id).await?.activity_revision,
        capability,
        range: Range {
            min_minor: price.min_minor,
            max_minor: price.max_minor,
        },
        currency: price.currency.clone(),
        valid_days: auto.quote_valid_days.max(1),
        cards: live.card_texts(),
        conversation: c,
        human_priced,
        bargain,
        policy: auto.clone(),
        ordering: false,
        paying,
        known,
        asks_price,
        images: Images::default(),
        card_prices: if cards_priced {
            price_card_amounts(&live, now.year())
        } else {
            Vec::new()
        },
        cards_priced,
        quotes,
        draft: 1,
        why: Vec::new(),
    };
    // The order tool, only with a shop to order from and a quote on the journey: otherwise the
    // request is exactly what it was before orders existed.
    let order = orders::offer(deps, r.as_mut(), &snapshot.conversation, now).await?;
    let snapshot = Snapshot {
        ordering: order.is_some(),
        ..snapshot
    };
    let mut fixed = system_fixed(channel).to_owned();
    if let Some(offer) = &order {
        let own_phone = orders::own_phone(r.as_mut(), &snapshot.conversation)
            .await?
            .is_some();
        fixed.push_str(&orders::order_fixed(channel, own_phone, &offer.needs));
        if let Some(reference) = &offer.done {
            system_workspace.push_str(&orders::done_part(reference));
        }
    }
    let request = ModelRequest {
        system_fixed: fixed,
        system_workspace,
        system_note,
        offer_discount: auto.discount().1 > 0,
        history,
        max_tokens: MAX_OUTPUT_TOKENS,
        order,
    };
    r.commit().await?;
    Ok(Prepared::Ready(
        Box::new(snapshot),
        Box::new(request),
        Box::new(looking),
    ))
}

/// The latest of the customer's images among `messages` (stored with [`IMAGE_MARKER`]), at most
/// [`MAX_IMAGES`], each by where it is read from: the store, once the media job kept it (its first
/// image, within [`MAX_IMAGE_BYTES`]); else the provider, by what its inbound event (found by the
/// message's provider id) names: a WhatsApp media id, or an Instagram or Messenger address (the
/// event's first image attachment, `attachments[].payload.url`, with the message's id for a fresh
/// one). And, when one is to be read from the provider, the capability's credential. Nothing is
/// fetched here.
///
/// On the Meta chat channels (`channel`) a customer's message stored before what it carried was
/// read has no text at all, and a message of either side stored as [`UNSUPPORTED_MARKER`] before
/// its kind was known (a story shared in the chat) says nothing of it: each reads here as its
/// event does now (`consumer::event_body`: a photo's [`IMAGE_MARKER`], a voice message's marker,
/// a WhatsApp place's [`LOCATION_MARKER`], a [`SHARED_STORY_MARKER`], ...), in the model's copy
/// only. A customer's WhatsApp reaction is told with the message it answers ([`reactions`]). And
/// the latest [`MAX_STORIES`] stories the messages are about ([`StoryPlan`]: one a customer
/// replied to, or one shared in the chat by either side) are planned, by the address their
/// events name.
pub(super) async fn looking(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    capability: &Capability,
    channel: Channel,
    mut messages: Vec<Message>,
    senders: Senders,
) -> Result<Looking, AppError> {
    if matches!(
        channel,
        Channel::InstagramDm | Channel::Messenger | Channel::WhatsApp
    ) {
        for m in messages.iter_mut().filter(|m| {
            (m.direction == Direction::Inbound && m.body.trim().is_empty())
                || m.body.trim() == UNSUPPORTED_MARKER
        }) {
            let Some(mid) = &m.external_id else {
                continue;
            };
            if let Some(body) = r
                .inbound_events()
                .find_external(jt_connector::Provider::Meta, mid)
                .await?
                .and_then(|event| super::super::consumer::event_body(&event.payload))
            {
                m.body = body;
            }
        }
    }
    // The images: newest message first, each message's images in their order, the latest
    // [`MAX_IMAGES`] of them all.
    let with_images: Vec<&Message> = messages
        .iter()
        .rev()
        .filter(|m| m.direction == Direction::Inbound && m.body.starts_with(IMAGE_MARKER))
        .collect();
    let ids: Vec<MessageId> = with_images.iter().map(|m| m.id).collect();
    let rows = r.message_media().for_messages(&ids).await?;
    let mut images = Vec::new();
    let mut left = MAX_IMAGES;
    for m in with_images {
        if left == 0 {
            break;
        }
        let mut own: Vec<&MessageMediaRow> = rows
            .iter()
            .filter(|row| row.message_id == m.id && row.kind == MediaKind::Image)
            .collect();
        own.sort_by_key(|row| row.position);
        let event = match &m.external_id {
            Some(external) => r
                .inbound_events()
                .find_external(jt_connector::Provider::Meta, external)
                .await?
                .map(|event| (event.payload, external.clone())),
            None => None,
        };
        let from_event = |position: Option<u8>| {
            event.as_ref().and_then(|(payload, external)| {
                provider_images(payload, external)
                    .into_iter()
                    .find(|(at, _)| position.is_none_or(|p| p == *at))
                    .map(|(_, source)| source)
            })
        };
        // Each image by its row: the store once kept, the provider while pending, nowhere once
        // given up on or gone; a message whose rows are not recorded yet, by its event alone.
        let sources: Vec<Option<ImageSource>> = if own.is_empty() {
            match &event {
                Some((payload, external)) => provider_images(payload, external)
                    .into_iter()
                    .map(|(_, source)| Some(source))
                    .collect(),
                None => Vec::new(),
            }
        } else {
            own.iter()
                .map(|row| match row.state {
                    MediaState::Stored => row
                        .file_id
                        .filter(|_| {
                            row.size_bytes
                                .is_some_and(|size| size <= MAX_IMAGE_BYTES as u64)
                        })
                        .map(ImageSource::Stored),
                    MediaState::Pending => from_event(Some(row.position)),
                    MediaState::Failed | MediaState::Deleted => None,
                })
                .collect()
        };
        // A message whose image is known nowhere still counts as one photo the model cannot see.
        let mut sources = if sources.is_empty() {
            vec![None]
        } else {
            sources
        };
        let take = sources.len().min(left);
        let earlier = sources.len() - take;
        let sources = sources.split_off(earlier);
        left -= take;
        images.push(ImagePlan {
            message: m.id,
            sources,
            earlier,
        });
    }
    let documents = documents(r, &messages).await?;
    let access = if images.iter().flat_map(|plan| &plan.sources).any(|source| {
        matches!(
            source,
            Some(ImageSource::MediaId(_) | ImageSource::Address(_))
        )
    }) {
        r.capabilities()
            .read_sealed(capability.id)
            .await?
            .and_then(|sealed| open_credential(deps, capability.workspace_id, &sealed).ok())
            .map(|credential| (credential, adapter_public(capability)))
    } else {
        None
    };
    let reactions = if channel == Channel::WhatsApp {
        reactions(r, &messages).await?
    } else {
        HashMap::new()
    };
    let stories = stories(r, &messages).await?;
    let public = (!stories.is_empty()).then(|| adapter_public(capability));
    Ok(Looking {
        messages,
        images,
        documents,
        access,
        reactions,
        senders,
        stories,
        public,
    })
}

/// Whether message `m` is about a story the model may be shown ([`StoryPlan`]): a customer's
/// reply to the business's story, or a story shared in the chat by either side.
pub(super) fn shows_story(m: &Message) -> bool {
    let first = m.body.split('\n').next().unwrap_or_default().trim_end();
    first == SHARED_STORY_MARKER
        || (m.direction == Direction::Inbound && first == STORY_REPLY_MARKER)
}

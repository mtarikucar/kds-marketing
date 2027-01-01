//! What must hold before a message may leave: files, policy, the 24-hour window, templates.

use super::*;

/// The files `wanted` (named as `named` says) checked to go on `cap`
/// (`super::super::media::sendable_file`): a chat channel that sends files takes one, an email up to
/// `MAX_FILES_PER_SEND` holding at most `MAX_MAIL_FILES_BYTES` together; a public conversation,
/// SMS and every other channel none (`files_not_supported_on_channel`). A chat file is fetched
/// by the provider from the file store's public address: without a public base URL it is
/// `CONFLICT` `public_base_url_not_configured`, as a TikTok pull is (a file uploaded to the
/// provider, `super::super::media::UPLOAD_CHANNELS`, needs none). Nothing when none is named.
pub(super) async fn sendable_files(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    cap: &Capability,
    public: bool,
    named: super::super::media::Named,
    wanted: &[super::super::media::FileInput],
) -> Result<Vec<super::super::media::SendableFile>, AppError> {
    use super::super::media::{
        FILE_CHANNELS, MAIL_FILES_KIND, MAX_MAIL_FILES_BYTES, UPLOAD_CHANNELS, file_refused,
    };
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let kind = cap.kind_key.as_str();
    let mail = kind == MAIL_FILES_KIND;
    // A file uploaded to the provider (TikTok) is read from the store, never fetched by address.
    let upload = UPLOAD_CHANNELS.contains(&kind);
    if public || !(mail || upload || FILE_CHANNELS.contains(&kind)) {
        return Err(file_refused(named, "files_not_supported_on_channel"));
    }
    if !mail && wanted.len() > 1 {
        return Err(file_refused(named, "too_many_files"));
    }
    if !mail && !upload && deps.apps.public_base_url().is_none() {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "public base url not configured".into(),
            details: json!({"field": named.field(), "reason": "public_base_url_not_configured"}),
        });
    }
    let mut files = Vec::with_capacity(wanted.len());
    for file in wanted {
        files.push(
            super::super::media::sendable_file(
                deps,
                r,
                ctx.workspace_id,
                file,
                named,
                kind,
                ctx.now,
            )
            .await?,
        );
    }
    if mail && files.iter().map(|f| f.size_bytes).sum::<u64>() > MAX_MAIL_FILES_BYTES {
        return Err(file_refused(named, "files_too_large"));
    }
    Ok(files)
}

/// What a send of `text` with `files` on a capability of kind `kind_key` reads ([`Parts`]):
/// without files, or in an email (which lists its files apart), the text; a chat file's message
/// its marker line (`super::super::media::sent_marker`, as a customer's file of that kind reads) and,
/// where the channel gives the file a caption, the text under it (at most `MAX_CAPTION_CHARS`,
/// else `caption_too_long`); where it gives none, the text goes as a message of its own.
pub(super) fn compose(
    kind_key: &str,
    named: super::super::media::Named,
    files: &[super::super::media::SendableFile],
    text: String,
) -> Result<Parts, AppError> {
    use super::super::media::{MAIL_FILES_KIND, MAX_CAPTION_CHARS, file_refused, sent_marker};
    let Some(file) = files.first().filter(|_| kind_key != MAIL_FILES_KIND) else {
        return Ok(Parts {
            body: text,
            caption: String::new(),
            text_part: None,
        });
    };
    let marker = sent_marker(kind_key, file.send_as.kind, &file.filename).unwrap_or_default();
    if !file.send_as.caption {
        return Ok(Parts {
            body: marker,
            caption: String::new(),
            text_part: (!text.is_empty()).then_some(text),
        });
    }
    if text.chars().count() > MAX_CAPTION_CHARS {
        return Err(file_refused(named, "caption_too_long"));
    }
    Ok(Parts {
        body: if text.is_empty() {
            marker
        } else {
            format!("{marker}\n{text}")
        },
        caption: text,
        text_part: None,
    })
}

/// The capability's policy an automatic message is held to beyond every reply's fences (see
/// [`AutoSend`]): its working hours, then its daily cap, counted under the capability's lock with
/// the automatic messages already queued in its local day. Nothing for any other send.
pub(super) async fn auto_policy(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    cap: &Capability,
    auto: Option<bool>,
) -> Result<(), AppError> {
    let Some(after_hours) = auto else {
        return Ok(());
    };
    if !after_hours && !crate::usecases::calls::within_hours(cap, ctx.now)? {
        return Err(refused("outside_active_hours"));
    }
    let locked = crate::usecases::capabilities::locked(r, cap.id).await?;
    if let Some(per_day) = locked.policy.daily_ops_cap {
        let (day_start, _) = crate::usecases::calls::local_day(&locked, ctx.now);
        let today = r
            .auto_reply()
            .runs_sent_since(None, Some(cap.id), day_start)
            .await?;
        if today >= per_day {
            return Err(refused("daily_ops_cap"));
        }
    }
    Ok(())
}

/// What one fencing of a reply reads (see [`fence_all`]).
pub(super) struct Fencing<'a> {
    pub(super) c: &'a Conversation,
    pub(super) j: Option<&'a Journey>,
    pub(super) cap: &'a Capability,
    pub(super) generation: u32,
    pub(super) author: Author,
    pub(super) intent: SendIntent,
    pub(super) text: &'a str,
    /// On a public conversation, the item named and the reply's visibility.
    pub(super) public: Option<(Option<PublicItemId>, Visibility)>,
    /// Whether the capability's daily cap is counted (at enqueue only: the row itself counts
    /// afterwards).
    pub(super) count_cap: bool,
    /// The row being claimed or approved, which is not in its own way (`reply_in_flight`).
    pub(super) except: Option<Uuid>,
    /// How many messages the send adds (TikTok's limits count each): two at enqueue and approval
    /// when a file's text goes as a message of its own after it, else one.
    pub(super) adding: usize,
    /// The strategy gate the send is held to (`send_gate`): at enqueue from its use case, at
    /// claim and approval from what its intent records.
    pub(super) gate: GateMode,
    /// An outreach email (the dispatcher's, `Purpose::Outreach`): see [`Sending::outreach`].
    pub(super) outreach: bool,
    /// A test email to the requesting member (`Purpose::TestSend`): see [`Sending::test`].
    pub(super) test: bool,
    /// The category of the WhatsApp template it goes as: see [`Sending::template`].
    pub(super) template: Option<&'a str>,
}

/// What a reply's fences let through: the basis a commercial send rests on (`None` for a reply)
/// and, on a public conversation, what the public fence fenced.
pub(super) struct Passed {
    pub(super) basis: Option<CommercialBasis>,
    pub(super) public: Option<super::super::public::Fenced>,
}

/// Every fence of a reply: on a public conversation commercial intent first (spec §3.6 rule
/// 1), then the domain fence, then the public fence (rules 2 to 6,
/// [`super::super::public::reply_fence`]); answers the commercial basis and what the public fence
/// fenced ([`Passed`]). Run at enqueue, at claim and at approval.
pub(super) async fn fence_all(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    f: Fencing<'_>,
) -> Result<Passed, AppError> {
    let channel = public_channel_for_kind(&f.c.kind_key);
    if channel.is_some() && f.intent == SendIntent::Commercial {
        return Err(super::super::public::refusal(
            PublicRefusal::CommercialOnPublicSurface,
        ));
    }
    // TikTok's own limits on who may be written to and how often (`super::super::tiktok::window`),
    // first: their reason is the one a person can act on. The message being claimed or approved
    // is not counted against itself, nor what was queued after it.
    if f.cap.kind_key == super::super::tiktok::KIND {
        let claimed = match f.except {
            Some(row) => r.outbox().get(row).await?.map(|row| row.message_id),
            None => None,
        };
        super::super::tiktok::window(r, f.c, ctx.now, claimed, f.adding).await?;
    }
    let basis = fence(
        r,
        ctx,
        f.c,
        f.j,
        f.cap,
        f.generation,
        Sending {
            author: f.author,
            intent: f.intent,
            outreach_enabled: deps.apps.outreach_enabled(),
            gate: f.gate,
            outreach: f.outreach,
            test: f.test,
            template: f.template,
        },
    )
    .await?;
    let Some(channel) = channel else {
        return Ok(Passed {
            basis,
            public: None,
        });
    };
    let (item_id, visibility) = f.public.unwrap_or((None, Visibility::Public));
    super::super::public::reply_fence(
        deps,
        ctx,
        r,
        f.c,
        f.cap,
        channel,
        item_id,
        visibility,
        f.text,
        matches!(f.author, Author::Agent),
        f.count_cap,
        f.except,
    )
    .await
    .map(|fenced| Passed {
        basis,
        public: Some(fenced),
    })
}
pub(super) async fn lock_conversation(
    r: &mut dyn TenantRepos,
    id: ConversationId,
) -> Result<Conversation, AppError> {
    r.conversations()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such conversation"))
}
pub(super) async fn lock_current_journey(
    r: &mut dyn TenantRepos,
    person: PersonId,
) -> Result<Option<Journey>, AppError> {
    match super::super::active_or_latest_journey(r, person).await? {
        Some(j) => r.journeys().lock(j.id).await,
        None => Ok(None),
    }
}
pub(super) async fn capability(
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<Capability, AppError> {
    r.capabilities()
        .find(c.capability_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such capability"))
}
/// Who sends what, whether the platform switch `JEETA_OUTREACH_ENABLED` is on, and the strategy
/// gate the send is held to (`send_gate`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Sending<'a> {
    author: Author,
    intent: SendIntent,
    outreach_enabled: bool,
    gate: GateMode,
    /// An outreach email (the dispatcher's, `Purpose::Outreach`): a person's hold on the
    /// conversation stops it as it stops an agent's send, and a won journey refuses it.
    outreach: bool,
    /// A test email to the requesting member's own login address (`Purpose::TestSend`, the
    /// address checked by the caller): it rests on the member's request (basis `consent`) with
    /// no consent row; a suppression of the address still refuses it.
    test: bool,
    /// The category (Meta's word) of the approved WhatsApp template it goes as, which WhatsApp
    /// delivers outside its window too: [`template_fence`].
    template: Option<&'a str>,
}

/// When a WhatsApp template may go to a customer as a reply. One about their own order or
/// request (`utility`) goes to whoever wrote before, however long ago. Any other is an offer: it
/// answers a customer who wrote within [`ANSWERING_WINDOW`] and did not opt out; later it is a
/// commercial message, which needs a consent, and must be sent as one
/// (`template_needs_consent`). A commercial message keeps the commercial rules.
pub(super) fn template_fence(
    category: &str,
    intent: SendIntent,
    suppressed: bool,
    answering: bool,
    wrote_before: bool,
) -> Result<(), AppError> {
    if intent == SendIntent::Commercial {
        return Ok(());
    }
    if !wrote_before {
        return Err(refused("reply_window_closed"));
    }
    if category == "utility" {
        return Ok(());
    }
    if suppressed {
        return Err(refused(FenceRefusal::Suppressed.to_string()));
    }
    if !answering {
        return Err(refused("template_needs_consent"));
    }
    Ok(())
}

/// The send fence. A commercial send needs an effective consent, or (spec
/// 2026-10-30-leads-pool-outreach-design.md §3.12, D17) the business-recipient basis: a
/// `business` person on a channel the outreach policy's `b2b_basis` covers, which counts only
/// while the platform switch is on and the counsel's confirmation is recorded
/// (`OutreachPolicy::b2b_channels`). Answers the basis a commercial send rests on (`None` for a
/// reply).
pub(super) async fn fence(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
    j: Option<&Journey>,
    cap: &Capability,
    generation: u32,
    sending: Sending<'_>,
) -> Result<Option<CommercialBasis>, AppError> {
    let Sending {
        author,
        intent,
        outreach_enabled,
        gate,
        outreach,
        test,
        template,
    } = sending;
    let person = r
        .people()
        .get(c.person_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such person"))?;
    let channel =
        conversation_channel(&c.kind_key).ok_or_else(|| refused("unsupported_reply_channel"))?;
    let history = super::super::consent::history(r, c.person_id).await?;
    let consents: Vec<_> = history
        .consents
        .into_iter()
        .map(|mut row| {
            row.person_id = c.person_id;
            row
        })
        .collect();
    let suppressions: Vec<_> = history
        .suppressions
        .into_iter()
        .map(|mut row| {
            row.person_id = c.person_id;
            row
        })
        .collect();
    // The policy is read (without a lock) only when the business basis could count.
    let b2b_channels = if intent == SendIntent::Commercial
        && outreach_enabled
        && person.recipient_kind == RecipientKind::Business
    {
        let workspace = r
            .workspace_policy()
            .read()
            .await?
            .leads
            .outreach
            .b2b_channels();
        // Only where the recipient's country is known and its rule allows it.
        crate::usecases::outreach::country::business_channels(r, &person, &workspace).await?
    } else {
        Vec::new()
    };
    let basis = if test {
        if suppressions.iter().any(|s| s.channel == channel) {
            Err(jt_inbox::IzinYok)
        } else {
            Ok(CommercialBasis::Consent)
        }
    } else {
        commercial_basis(
            &consents,
            &suppressions,
            channel,
            person.recipient_kind,
            &b2b_channels,
        )
    };
    may_send(
        &FenceCtx {
            journey_status: j.map(|j| j.status),
            suppressed: suppressions.iter().any(|s| s.channel == channel),
            consent_ok: basis.is_ok(),
            intent,
            person_erased: person.erased_at.is_some(),
            person_merged: person.merged_into.is_some(),
            conversation_state: c.state.clone(),
            expected_generation: generation,
            current_generation: c.executor_generation,
            executor_is_agent: c.executor == Executor::Agent,
            capability_live: effective_status(cap, ctx.now) == EffectiveStatus::Verified
                && cap.has_sealed_config,
        },
        matches!(author, Author::Agent) || outreach,
    )
    .map_err(|e| refused(e.to_string()))?;
    if outreach && j.is_some_and(|j| j.status == JourneyStatus::Won) {
        return Err(refused("journey_won"));
    }
    // The channel's own window (`jt_inbox::reply_window`); the conversation shows it beforehand
    // (`super::super::reply_state`).
    let answering = !matches!(c.state, ConvState::Closed)
        && c.last_inbound_at.is_some_and(|at| {
            at <= ctx.now + Duration::minutes(5) && ctx.now - at <= ANSWERING_WINDOW
        });
    if let Some(category) = template {
        template_fence(
            category,
            intent,
            suppressions.iter().any(|s| s.channel == channel),
            answering,
            c.last_inbound_at.is_some(),
        )?;
    } else if !reply_window_open(channel, c.last_inbound_at, ctx.now) {
        if intent == SendIntent::Commercial
            && matches!(
                channel,
                Channel::WhatsApp | Channel::Messenger | Channel::InstagramDm
            )
        {
            // An ordinary text needs the provider's window even when a consent is held;
            // WhatsApp takes an approved template outside it (above).
            return Err(AppError::validation(
                "provider_window_closed",
                json!({"reason": "provider_window_closed"}),
            ));
        }
        if intent == SendIntent::Reply {
            return Err(refused("reply_window_closed"));
        }
    }
    // Recovery must honor the same workspace gate as the public surfaces: the status check for
    // every send, the strategy for one held to the gate (`send_gate`). Whatever queued it, two
    // more sends need the strategy: a commercial message to a customer who is no longer talking
    // (outreach, see ANSWERING_WINDOW), and a metered send, whose spend is reserved in the
    // approved strategy's budget frame; without one each is refused here, never left queued to be
    // sent late.
    if r.workspace().get().await?.status != WorkspaceStatus::Active {
        return Err(refused("workspace_inactive"));
    }
    let outreach = intent == SendIntent::Commercial && !answering;
    if (gate == GateMode::Gated || outreach || is_metered(cap))
        && r.strategy().current_approved().await?.is_none()
    {
        return Err(refused("strategy_required"));
    }
    Ok(match intent {
        SendIntent::Commercial => basis.ok(),
        SendIntent::Reply => None,
    })
}

/// The very fences a plain answer in direct conversation `c` passes ([`fence_all`],
/// [`recipient`]), run without sending anything: its refusal is the one a reply would get now.
pub(crate) async fn check_reply(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
    cap: &Capability,
) -> Result<(), AppError> {
    check_as(deps, r, ctx, c, cap, SendIntent::Reply, None).await
}

/// [`check_reply`] for an answer of `intent`, sent as a WhatsApp template of category `template`
/// when one is named.
pub(crate) async fn check_as(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
    cap: &Capability,
    intent: SendIntent,
    template: Option<&str>,
) -> Result<(), AppError> {
    let j = super::super::active_or_latest_journey(r, c.person_id).await?;
    fence_all(
        deps,
        r,
        ctx,
        Fencing {
            c,
            j: j.as_ref(),
            cap,
            generation: c.executor_generation,
            author: caller(ctx),
            intent,
            text: "",
            public: None,
            count_cap: false,
            except: None,
            adding: 1,
            gate: gate_of(Some("inbox.reply")),
            outreach: false,
            test: false,
            template,
        },
    )
    .await?;
    recipient(r, c, cap).await.map(|_| ())
}

/// The part of an approval's fences that looks at the conversation and not at the item: the
/// person, the journey, the connection and the workspace, as [`fence_all`] asks them.
pub(crate) async fn check_held(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
    cap: &Capability,
    row: &OutboxRow,
) -> Result<(), AppError> {
    let j = super::super::active_or_latest_journey(r, c.person_id).await?;
    fence(
        r,
        ctx,
        c,
        j.as_ref(),
        cap,
        c.executor_generation,
        Sending {
            author: caller(ctx),
            intent: serde_json::from_value(row.intent["kind"].clone())?,
            outreach_enabled: deps.apps.outreach_enabled(),
            gate: queued_gate(row),
            outreach: false,
            test: false,
            template: None,
        },
    )
    .await
    .map(|_| ())
}

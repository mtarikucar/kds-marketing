//! Durable replies: commit the intent, claim under fresh fences, call without locks, then
//! atomically record the result. An uncertain provider write is never retried.
use super::{
    record,
    templates::{self, Resolved, TemplateInput},
};
use crate::{
    catalog::{self, GateMode},
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{
        TenantRepos,
        connectors::{
            ListUnsubscribe, MailMessage, PUBLIC_ITEM_GONE, SendReceipt, SmsConsentFilter,
        },
        inbox::OutboxRow,
    },
    usecases::{
        Deps,
        connector::{adapter_public, open_credential},
        failure, required,
        studio::budget::is_metered,
    },
};
use jt_capability::{Capability, EffectiveStatus, effective_status};
use jt_connector::{ConnectorError, Credential, Provider, provider_for_kind};
use jt_inbox::*;
use jt_ledger::Actor;
use jt_tenancy::{Permission, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

pub use jt_inbox::SendIntent;
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyInput {
    /// Empty with files alone, and with a template (which has its own text).
    #[serde(default)]
    pub text: String,
    pub intent: SendIntent,
    #[serde(default)]
    pub request_key: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub references: Vec<String>,
    /// Who else gets an email reply: `cc` named to everyone on it, `bcc` to nobody
    /// (`super::copies`); refused on every other channel and on a commercial message.
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    /// The comment replied to: required on a public conversation, refused on a
    /// private one (`item_requires_public_conversation`).
    #[serde(default)]
    pub item_id: Option<PublicItemId>,
    /// In front of everyone (the default) or privately to the item's author; public
    /// conversations only.
    #[serde(default)]
    pub visibility: Option<Visibility>,
    /// An image to send, `text` its caption (which may then be empty): a stored file or a
    /// library material (`super::media::ImageInput`), on any channel that sends files; refused
    /// on field `image` with an image's reasons. Not with `files`.
    #[serde(default)]
    pub image: Option<super::media::ImageInput>,
    /// Files to send (`super::media::FileInput`), each a stored file or a library material, of
    /// any kind the channel takes as it is (`super::media::channel_takes`): one on a chat
    /// channel, up to `super::media::MAX_FILES_PER_SEND` in an email; `text` may then be empty.
    /// The text is the file's caption where the channel gives the file one, else a message of its
    /// own sent after the file (the answer's `text_message_id`). Refused on field `files`. Not
    /// with `image`.
    #[serde(default)]
    pub files: Vec<super::media::FileInput>,
    /// The approved WhatsApp template it goes as, instead of a text: the one message WhatsApp
    /// delivers more than 24 hours after the customer last wrote.
    #[serde(default)]
    pub template: Option<TemplateInput>,
}
/// A send's answer: its message and where its outbox entry stands. A file whose text goes as a
/// message of its own after it also names that message and, when it was tried in the same call,
/// where its entry stands (a replay of the request key names the message only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyOut {
    pub message_id: MessageId,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_state: Option<String>,
}

fn output(row: &OutboxRow) -> ReplyOut {
    ReplyOut {
        message_id: row.message_id,
        state: row.state.clone(),
        text_message_id: row
            .intent
            .get("text_part")
            .and_then(|t| t.get("message_id"))
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<Uuid>().ok())
            .map(MessageId::from),
        text_state: None,
    }
}
/// The subject of a reply to mail whose subject is `original`: "Re: " and the original, its line
/// breaks and other control characters turned into single spaces, without a second reply prefix
/// ("Re:", "RE:", "Ynt:", "Aw:"), at most a header line (998 bytes); "Re:" when nothing is known.
fn reply_subject(original: Option<&str>) -> String {
    let flat: String = original
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return "Re:".into();
    }
    let lower = flat.to_lowercase();
    let mut subject = if ["re:", "ynt:", "aw:"].iter().any(|p| lower.starts_with(p)) {
        flat
    } else {
        format!("Re: {flat}")
    };
    if subject.len() > 998 {
        let mut end = 998;
        while !subject.is_char_boundary(end) {
            end -= 1;
        }
        subject.truncate(end);
    }
    subject
}
pub(super) fn refused(reason: impl Into<String>) -> AppError {
    let reason = reason.into();
    AppError {
        code: ErrorCode::Forbidden,
        message: reason.clone(),
        details: json!({"reason":reason}),
    }
}
/// Who writes what the caller sends.
fn caller(ctx: &Ctx) -> Author {
    match &ctx.actor {
        Actor::Human { user_id } => Author::Human(*user_id),
        Actor::Agent { .. } => Author::Agent,
        Actor::System { .. } => Author::System,
    }
}
fn fresh(deps: &Deps, ctx: &Ctx) -> Ctx {
    Ctx {
        now: deps.clock.now().max(ctx.now),
        ..ctx.clone()
    }
}

/// Public boundary. A live request key wins even if the conversation has changed since the
/// original response. In-flight repeats return its durable queued response without a new send.
pub async fn reply(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
    input: ReplyInput,
) -> Result<ReplyOut, AppError> {
    let queued = enqueue(deps, ctx, id, input).await?;
    match queued {
        Enqueued::Existing(out) => Ok(out),
        Enqueued::New(id) => send_parts(deps, ctx, id).await,
    }
}

/// Sends queued entry `id` ([`send_step`]), then, when it is a file whose text goes as a message
/// of its own (`intent.text_part`), that text's entry, which waits for the file's (it goes only
/// once the file was sent, see `claim`). The answer is the file's, with where the text's entry
/// stands: a text whose step failed stays as its entry says (queued for the recovery job, or
/// refused), never hiding that the file went.
async fn send_parts(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<ReplyOut, AppError> {
    let mut out = send_step(deps, ctx, id).await?;
    let text = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        r.outbox().get(id).await?.and_then(|row| {
            row.intent["text_part"]["outbox_id"]
                .as_str()
                .and_then(|t| t.parse::<Uuid>().ok())
        })
    };
    if let Some(text) = text {
        out.text_state = Some(match send_step(deps, ctx, text).await {
            Ok(part) => part.state,
            Err(_) => {
                let mut r = deps.uow.tenant(ctx.workspace_id).await?;
                r.outbox()
                    .get(text)
                    .await?
                    .map_or_else(|| "unknown".to_owned(), |row| row.state)
            }
        });
    }
    Ok(out)
}

#[derive(Debug)]
pub enum Enqueued {
    Existing(ReplyOut),
    New(Uuid),
}

/// Phase A, also usable by trusted internal producers. Every user permission/fence applies.
pub async fn enqueue(
    deps: &Deps,
    ctx: &Ctx,
    id: ConversationId,
    input: ReplyInput,
) -> Result<Enqueued, AppError> {
    enqueue_target(deps, ctx, Target::Conversation(id), input).await
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendInput {
    pub channel: Channel,
    #[serde(default)]
    pub text: String,
    pub intent: SendIntent,
    #[serde(default)]
    pub request_key: Option<String>,
    /// The subject of an email that starts a thread (without one it reads "Re:", an answer's
    /// subject); refused on every other channel.
    #[serde(default)]
    pub subject: Option<String>,
    /// An image to send with `text` as its caption, as `ReplyInput::image`.
    #[serde(default)]
    pub image: Option<super::media::ImageInput>,
    /// Files to send, as `ReplyInput::files`.
    #[serde(default)]
    pub files: Vec<super::media::FileInput>,
    /// The WhatsApp template it goes as, as `ReplyInput::template`.
    #[serde(default)]
    pub template: Option<TemplateInput>,
}

pub async fn send(
    deps: &Deps,
    ctx: &Ctx,
    person: PersonId,
    input: SendInput,
) -> Result<ReplyOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    if input.intent != SendIntent::Commercial {
        return Err(AppError::validation(
            "send requires commercial intent",
            json!({"field":"intent"}),
        ));
    }
    let input_reply = ReplyInput {
        image: input.image,
        files: input.files,
        template: input.template,
        text: input.text,
        intent: input.intent,
        request_key: input.request_key,
        subject: input.subject,
        in_reply_to: None,
        references: vec![],
        cc: vec![],
        bcc: vec![],
        item_id: None,
        visibility: None,
    };
    match enqueue_target(
        deps,
        ctx,
        Target::Person(person, input.channel),
        input_reply,
    )
    .await?
    {
        Enqueued::Existing(out) => Ok(out),
        Enqueued::New(id) => send_parts(deps, ctx, id).await,
    }
}
/// Whom a send goes to: a conversation, a person on the single verified capability of a
/// channel, or (outreach) a person through one named mailbox.
pub(crate) enum Target {
    Conversation(ConversationId),
    Person(PersonId, Channel),
    /// A campaign names its mailbox: the person through capability `CapabilityId`, which must be
    /// a verified, sealed mailbox (spec 2026-10-30-leads-pool-outreach-design.md D14).
    PersonVia(PersonId, jt_capability::CapabilityId),
}
async fn enqueue_target(
    deps: &Deps,
    ctx: &Ctx,
    target: Target,
    mut input: ReplyInput,
) -> Result<Enqueued, AppError> {
    ctx.require(Permission::InboxWork)?;
    // Meta is asked for the template before the workspace is locked, and not at all for a
    // request that was already answered.
    if let Some(template) = &mut input.template {
        if let Some(key) = input.request_key.as_deref().map(str::trim) {
            let mut r = deps.uow.tenant(ctx.workspace_id).await?;
            if let Some(out) = r.request_keys().get(key, ctx.now).await? {
                return Ok(Enqueued::Existing(serde_json::from_value(out)?));
            }
        }
        template.resolved = Some(Box::pin(templates::resolve(deps, ctx, &target, template)).await?);
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let result = enqueue_in(deps, ctx, r.as_mut(), target, input, Purpose::Reply).await;
    if result.is_ok()
        || result
            .as_ref()
            .is_err_and(|e| e.code == ErrorCode::Forbidden)
    {
        r.commit().await?;
    }
    result
}

/// Why a send is queued.
pub(crate) enum Purpose<'a> {
    Reply,
    Quote(&'a crate::ports::compliance::QuoteRow, Option<&'a str>),
    Appointment(&'a crate::ports::compliance::AppointmentRow),
    /// One step of a campaign to one enrollment (the outreach dispatcher).
    Outreach(&'a OutreachSend),
    /// A campaign step's test email to the requesting member's own login address
    /// (`outreach.test_send`).
    TestSend(&'a TestSend),
    /// An automatic reply (`usecases::inbox::autoreply`): a reply, a quote, or a hand-over's line.
    AutoReply(&'a AutoSend<'a>),
}

/// An automatic message's facts (`usecases::inbox::autoreply`). Its intent records
/// `auto_reply: {run_id}`. Unlike a reply an agent or a person sends, it is held to the
/// capability's whole policy, on a direct message too: it waits for a person when the capability
/// requires approval (`held`, ledger `inbox.reply.held`), and it is refused outside the
/// capability's working hours (`outside_active_hours`) and once the capability's daily cap is
/// reached (`daily_ops_cap`, counting the automatic messages of its local day).
pub(crate) struct AutoSend<'a> {
    pub run_id: Uuid,
    /// The executor generation the message is for: the one the model was asked under, so that a
    /// hand-over since refuses it (at queueing, at claim and at approval alike).
    pub expected_generation: u32,
    /// The conversation's activity revision the run answered: a newer message since refuses it
    /// at claim and at approval (`stale`, `autoreply::still_current`).
    pub activity_revision: i64,
    /// The quote it delivers, when it is one.
    pub quote: Option<&'a crate::ports::compliance::QuoteRow>,
    /// The line that says the business is closed: the one message its working hours do not hold.
    pub after_hours: bool,
}

/// A test email's facts (spec 2026-10-30-leads-pool-outreach-design.md §7.1
/// `outreach.test_send`): the member who asked for it and their login address, the only
/// recipient it may have (checked when it is queued and when it is claimed), the campaign and
/// step it shows, the `From` display name and the footer's language. It rests on the member's
/// own request (basis `consent`) unless the address is suppressed; the intent records
/// `outreach_test: {user_id, campaign_id, step}`, and its receipt records no journey event.
#[derive(Clone, Debug)]
pub(crate) struct TestSend {
    pub to: String,
    pub user_id: jt_tenancy::UserId,
    pub campaign_id: jt_outreach::CampaignId,
    pub step: u8,
    pub from_name: String,
    pub language: jt_outreach::Lang,
}

/// An outreach email's facts as the dispatcher queues it (spec §3.11): its outbox entry's id
/// (chosen first, so click links can name it), its send row, enrollment, campaign and step, the
/// `From` display name, the footer's language and, when its links were rewritten for click
/// tracking, the snapshot's links they lead to. The intent records `outreach: {send_id,
/// enrollment_id, campaign_id, step}` (and `links` when there are any), so a claim fences it
/// again and a click redirect goes where the email's own link went.
#[derive(Clone, Debug)]
pub(crate) struct OutreachSend {
    pub outbox_id: Uuid,
    pub send_id: jt_outreach::SendId,
    pub enrollment_id: jt_outreach::EnrollmentId,
    pub campaign_id: jt_outreach::CampaignId,
    pub step: u8,
    pub from_name: String,
    pub language: jt_outreach::Lang,
    /// The links the email's click redirects lead to, by index; empty when its links were not
    /// rewritten.
    pub links: Vec<String>,
}

/// The use case that queues a send for `target` and `purpose`. It is recorded in the send's
/// intent (`use_case`), so a claim, recovery included, honours that use case's strategy gate again.
fn queued_by(target: &Target, purpose: &Purpose<'_>) -> &'static str {
    match (target, purpose) {
        (_, Purpose::Quote(..)) => "inbox.quotes.send",
        (_, Purpose::Appointment(_)) => "inbox.appointments.book",
        (_, Purpose::Outreach(_)) => "outreach.dispatch",
        (_, Purpose::TestSend(_)) => "outreach.test_send",
        (_, Purpose::AutoReply(a)) if a.quote.is_some() => "inbox.quotes.send",
        (_, Purpose::AutoReply(_)) => "inbox.reply",
        (Target::Conversation(_), Purpose::Reply) => "inbox.reply",
        (Target::Person(..) | Target::PersonVia(..), Purpose::Reply) => "inbox.send",
    }
}

/// The strategy gate of the use case a send's intent records. A send that records none was
/// queued before sends recorded it, when every send was queued behind the gate: it stays gated.
fn gate_of(use_case: Option<&str>) -> GateMode {
    use_case
        .and_then(catalog::find)
        .map_or(GateMode::Gated, |uc| uc.gate)
}

/// The strategy gate a send is held to: its use case's (`gate_of`), but always gated when the
/// send opens a conversation, which is contact nobody asked for (a quote or a booking mailed on a
/// channel the customer never wrote on included). Both facts are recorded in the send's intent.
fn send_gate(use_case: Option<&str>, opens_conversation: bool) -> GateMode {
    if opens_conversation {
        GateMode::Gated
    } else {
        gate_of(use_case)
    }
}

/// The strategy gate queued send `row` is held to again at claim and approval: `send_gate` of the
/// use case and the conversation opening its intent records.
fn queued_gate(row: &OutboxRow) -> GateMode {
    send_gate(
        row.intent.get("use_case").and_then(Value::as_str),
        row.intent
            .get("opens_conversation")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    )
}

/// How long after the customer's last message a commercial message in a conversation that is not
/// closed still answers them rather than reaching out to them: seven days, a working week of
/// back-and-forth (a quote a few days after the question). Later, or once the conversation is
/// closed, a commercial message is outreach and needs an approved strategy, on every channel.
/// Meta's channels refuse one outside their 24-hour window anyway; email and SMS have none.
pub const ANSWERING_WINDOW: Duration = Duration::days(7);

/// Shared phase A: caller owns the workspace lock and commits related business rows atomically.
pub(crate) async fn enqueue_in(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    target: Target,
    input: ReplyInput,
    purpose: Purpose<'_>,
) -> Result<Enqueued, AppError> {
    ctx.require(Permission::InboxWork)?;
    let key = input
        .request_key
        .as_deref()
        .map(|s| required("request_key", s))
        .transpose()?;
    if let Some(key) = &key
        && let Some(out) = r.request_keys().get(key, ctx.now).await?
    {
        return Ok(Enqueued::Existing(serde_json::from_value(out)?));
    }
    // The files named: `image` (one image) or `files`, never both. With files the text may be
    // empty (a file alone); it is checked once the channel is known.
    let (named, wanted) = match (input.image.clone(), input.files.is_empty()) {
        (Some(_), false) => {
            return Err(AppError::validation(
                "name files with image or files, not both",
                json!({"field": "files", "reason": "image_or_files"}),
            ));
        }
        (Some(image), true) => (super::media::Named::Image, vec![image]),
        (None, _) => (super::media::Named::Files, input.files.clone()),
    };
    if wanted.len() > super::media::MAX_FILES_PER_SEND {
        return Err(super::media::file_refused(named, "too_many_files"));
    }
    let template = match input.template {
        Some(_) if !wanted.is_empty() || !input.text.trim().is_empty() => {
            return Err(AppError::validation(
                "a template goes alone, without text or files",
                json!({"field": "template", "reason": "template_goes_alone"}),
            ));
        }
        Some(template) => Some(
            template
                .resolved
                .ok_or_else(|| AppError::internal("the template was not read"))?,
        ),
        None => None,
    };
    let mut text = if let Some(template) = &template {
        template.text.clone()
    } else if wanted.is_empty() {
        required("text", &input.text)?
    } else {
        input.text.trim().to_owned()
    };
    if text.len() > 1_000_000 {
        return Err(AppError::validation(
            "message too large",
            json!({"field":"text"}),
        ));
    }
    let use_case = queued_by(&target, &purpose);
    let c = match target {
        Target::Conversation(id) => lock_conversation(r, id).await?,
        Target::Person(person, channel) => {
            let kind = match channel {
                Channel::Sms => "sms_line",
                Channel::Email => "mailbox",
                Channel::WhatsApp => "whatsapp_cloud",
                Channel::Messenger => "messenger",
                Channel::InstagramDm => "instagram_dm",
                Channel::TiktokDm => super::tiktok::KIND,
                Channel::Telegram => super::telegram::KIND,
                _ => {
                    return Err(AppError::validation(
                        "unsupported send channel",
                        json!({"field":"channel"}),
                    ));
                }
            };
            let mut caps = r
                .capabilities()
                .list(crate::ports::CapabilityFilter {
                    kind: Some(kind),
                    ..Default::default()
                })
                .await?
                .into_iter()
                .filter(|c| {
                    effective_status(c, ctx.now) == EffectiveStatus::Verified && c.has_sealed_config
                });
            let cap = caps.next().ok_or_else(|| refused("capability_down"))?;
            if caps.next().is_some() {
                return Err(AppError::conflict("ambiguous send capability"));
            }
            match r.conversations().find(person, cap.id).await? {
                Some(c) => c,
                None => Conversation {
                    id: ConversationId::from(deps.ids.uuid()),
                    workspace_id: ctx.workspace_id,
                    person_id: person,
                    capability_id: cap.id,
                    kind_key: kind.into(),
                    state: ConvState::Open,
                    executor: Executor::Agent,
                    executor_generation: 0,
                    last_inbound_at: None,
                    last_outbound_at: None,
                    created_at: ctx.now,
                    updated_at: ctx.now,
                },
            }
        }
        Target::PersonVia(person, capability) => {
            let cap = r
                .capabilities()
                .find(capability)
                .await?
                .filter(|c| {
                    c.kind_key == "mailbox"
                        && effective_status(c, ctx.now) == EffectiveStatus::Verified
                        && c.has_sealed_config
                })
                .ok_or_else(|| refused("capability_down"))?;
            match r.conversations().find(person, cap.id).await? {
                Some(c) => c,
                None => Conversation {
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
                },
            }
        }
    };
    let outreach = match &purpose {
        Purpose::Outreach(send) => Some(*send),
        _ => None,
    };
    let test = match &purpose {
        Purpose::TestSend(t) => Some(*t),
        _ => None,
    };
    let auto = match &purpose {
        Purpose::AutoReply(a) => Some(*a),
        _ => None,
    };
    let id = c.id;
    let opens_conversation = r.conversations().get(id).await?.is_none();
    // A comment is answered by naming it; a direct message never names one.
    let public = public_channel_for_kind(&c.kind_key).is_some();
    if !public && (input.item_id.is_some() || input.visibility.is_some()) {
        return Err(AppError::validation(
            "item_id and visibility need a public conversation",
            json!({"field":"item_id","reason":"item_requires_public_conversation"}),
        ));
    }
    if public && !matches!(purpose, Purpose::Reply) {
        return Err(AppError::validation(
            "a public conversation takes replies only",
            json!({"field":"conversation_id","reason":"public_conversation_takes_replies_only"}),
        ));
    }
    let visibility = input.visibility.unwrap_or_default();
    let j = lock_current_journey(r, c.person_id).await?;
    // An automatic reply is the agent's: a person's hold stops it as it stops an agent's.
    let author = if auto.is_some() {
        Author::Agent
    } else {
        caller(ctx)
    };
    // An agent's own message to a customer keeps the automatic replies' rules on money and links
    // (a person's does not: they answer for what they write).
    if matches!(author, Author::Agent) && matches!(purpose, Purpose::Reply) {
        super::autoreply::agent_text_rules(r, &c, &text, ctx.now).await?;
    }
    let generation = auto.map_or(c.executor_generation, |a| a.expected_generation);
    let cap = capability(r, &c).await?;
    // TikTok takes at most 6,000 characters in one message: a longer text is refused here, never
    // cut.
    if cap.kind_key == super::tiktok::KIND && text.chars().count() > super::tiktok::MAX_TEXT_CHARS {
        return Err(AppError::validation(
            "the text is too long for the channel",
            json!({"field": "text", "reason": "text_too_long_for_channel"}),
        ));
    }
    // Telegram takes at most 4,096 characters in one message: a longer text is refused here,
    // never cut.
    if cap.kind_key == super::telegram::KIND
        && text.chars().count() > super::telegram::MAX_TEXT_CHARS
    {
        return Err(AppError::validation(
            "the text is too long for the channel",
            json!({"field": "text", "reason": "text_too_long_for_channel"}),
        ));
    }
    // Files go on a channel that sends them, each one that may be sent and that the channel takes
    // as it is; the text becomes the file's caption, or a message of its own after it.
    let files = sendable_files(deps, ctx, r, &cap, public, named, &wanted).await?;
    // TikTok takes images only where it said it does (the conversation's latest read): elsewhere
    // the file is refused before anything is queued.
    if cap.kind_key == super::tiktok::KIND
        && !files.is_empty()
        && super::tiktok::media_refused(r, &c).await?
    {
        return Err(super::media::file_refused(
            named,
            "tiktok_media_unavailable",
        ));
    }
    let parts = compose(&cap.kind_key, named, &files, text)?;
    text = parts.body;
    let caption = parts.caption;
    let text_part = parts.text_part;
    let fenced = match fence_all(
        deps,
        r,
        ctx,
        Fencing {
            c: &c,
            j: j.as_ref(),
            cap: &cap,
            generation,
            author,
            intent: input.intent,
            text: &text,
            public: Some((input.item_id, visibility)),
            count_cap: true,
            except: None,
            adding: 1 + usize::from(text_part.is_some()),
            gate: send_gate(Some(use_case), opens_conversation),
            outreach: outreach.is_some(),
            test: test.is_some(),
            template: template.as_ref().map(|t| t.category.as_str()),
        },
    )
    .await
    {
        Ok(passed) => match auto_policy(r, ctx, &cap, auto.map(|a| a.after_hours)).await {
            Ok(()) => commercial_identity(r, &cap, input.intent)
                .await
                .map(|identity| (passed, identity)),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    let (passed, identity) = match fenced {
        Ok(fenced) => fenced,
        Err(error) => {
            if error.code == ErrorCode::Forbidden {
                record(
                    r,
                    ctx,
                    "inbox.send.refused",
                    "person",
                    c.person_id,
                    json!({"person_id":c.person_id,"reason":error.message}),
                )
                .await?;
            }
            return Err(error);
        }
    };
    let (basis, fenced) = (passed.basis, passed.public);
    // Only an accepted send may create a conversation. No inbound time is manufactured.
    if opens_conversation {
        r.conversations().insert_for_send(c.clone()).await?;
    }
    // Validate recipient ambiguity before creating any durable outbound intent. A public reply
    // goes to its item, never to an identity.
    let recipient = if public {
        String::new()
    } else {
        recipient(r, &c, &cap).await?
    };
    // A test email reaches the requesting member's login address, never anyone else.
    if test.is_some_and(|t| !recipient.eq_ignore_ascii_case(&t.to)) {
        return Err(refused("not_a_members_login_address"));
    }
    let message_id = MessageId::from(deps.ids.uuid());
    // An outreach email's outbox id was chosen before its text: its click links name it.
    let outbox_id = outreach.map_or_else(|| deps.ids.uuid(), |s| s.outbox_id);
    let mut intent = json!({
        "kind": input.intent,
        "request_key": key,
        "use_case": use_case,
        "opens_conversation": opens_conversation,
    });
    if let Some(template) = &template {
        intent["template"] = serde_json::to_value(template)?;
    }
    // What a file entry carries: its files (ids, what they are, how they go; never bytes nor
    // an address), its caption, how they were named (the claim's refusals name that field), and
    // the entry of its text when that goes as a message of its own.
    let text_entry = text_part
        .as_ref()
        .map(|_| (deps.ids.uuid(), MessageId::from(deps.ids.uuid())));
    if !files.is_empty() {
        intent["files"] = json!(
            files
                .iter()
                .map(super::media::SendableFile::intent)
                .collect::<Vec<_>>()
        );
        intent["caption"] = json!(caption);
        intent["named"] = json!(named.field());
        if let Some((outbox, message)) = &text_entry {
            intent["text_part"] = json!({"outbox_id": outbox, "message_id": message});
        }
    }
    // An agent's (or the system's) reply on a capability that requires approval waits for a
    // human (spec §3.7); a human's never does.
    let mut held = false;
    if let Some(fenced) = &fenced {
        intent["public"] = json!({
            "item_id": fenced.item.id,
            "visibility": visibility,
            "target": fenced.target,
            "drafted_by": ctx.actor,
        });
        held = cap.policy.requires_human_approval && !matches!(ctx.actor, Actor::Human { .. });
    }
    if auto.is_some() {
        held = cap.policy.requires_human_approval;
    }
    match &purpose {
        Purpose::Reply => {}
        Purpose::AutoReply(a) => {
            intent["auto_reply"] = json!({
                "run_id": a.run_id,
                "activity_revision": a.activity_revision,
            });
            if a.after_hours {
                intent["auto_reply"]["after_hours"] = json!(true);
            }
            if let Some(quote) = a.quote {
                intent["quote_id"] = json!(quote.id);
                intent["quote_response"] = serde_json::to_value(quote)?;
            }
        }
        Purpose::Quote(quote, key) => {
            intent["quote_id"] = json!(quote.id);
            intent["quote_response"] = serde_json::to_value(quote)?;
            intent["request_key"] = json!(key);
        }
        Purpose::Appointment(appointment) => intent["appointment_id"] = json!(appointment.id),
        Purpose::Outreach(send) => {
            intent["outreach"] = json!({
                "send_id": send.send_id,
                "enrollment_id": send.enrollment_id,
                "campaign_id": send.campaign_id,
                "step": send.step,
            });
            if !send.links.is_empty() {
                intent["outreach"]["links"] = json!(send.links);
            }
        }
        Purpose::TestSend(t) => {
            intent["outreach_test"] = json!({
                "user_id": t.user_id,
                "campaign_id": t.campaign_id,
                "step": t.step,
            });
        }
    }

    if cap.kind_key == "mailbox" {
        let copies = super::copies::Copies::of(&input.cc, &input.bcc, &recipient, &cap)?;
        if !copies.is_empty() && (input.intent != SendIntent::Reply || public) {
            return Err(super::copies::refused_on("copies_only_on_replies"));
        }
        super::copies::allowed(r, copies.all()).await?;
        let base = deps
            .apps
            .public_base_url()
            .ok_or_else(|| AppError::conflict("public base URL required for mail"))?;
        let host = base
            .host_str()
            .ok_or_else(|| AppError::conflict("public base host required for mail"))?;
        let header = |value: &str| -> Result<(), AppError> {
            if value.len() > 998 || value.chars().any(char::is_control) {
                return Err(AppError::validation(
                    "invalid mail header",
                    json!({"field":"mail"}),
                ));
            }
            Ok(())
        };
        let in_reply_to = match input.in_reply_to {
            Some(id) => Some(id),
            None => r
                .messages()
                .recent(c.id, 500)
                .await?
                .into_iter()
                .rev()
                .find(|m| m.direction == Direction::Inbound)
                .and_then(|m| m.external_id)
                .filter(|id| id.starts_with('<') && id.ends_with('>')),
        };
        let subject = match input.subject {
            Some(subject) => subject,
            None => {
                let original = match &in_reply_to {
                    Some(id) => r.inbound_events().mail_subject(cap.id, id).await?,
                    None => None,
                };
                reply_subject(original.as_deref())
            }
        };
        header(&subject)?;
        let mut references = input.references;
        if let Some(id) = &in_reply_to {
            header(id)?;
            if !references.contains(id) {
                references.push(id.clone());
            }
        }
        if references.len() > 50 {
            return Err(AppError::validation(
                "too many mail references",
                json!({"field":"references"}),
            ));
        }
        for reference in &references {
            header(reference)?;
        }
        intent["mail_account"] = json!(cap.external_id);
        intent["mail_hosts"] = cap.connector_public["hosts"].clone();
        // The sending address: the booking's calendar file names it, and so does a commercial
        // email's mailto unsubscribe.
        let from_address = if matches!(purpose, Purpose::Appointment(_)) || identity.is_some() {
            let sealed = r
                .capabilities()
                .read_sealed(cap.id)
                .await?
                .ok_or_else(|| AppError::conflict("mailbox credentials unavailable"))?;
            let Credential::Mailbox { from_address, .. } =
                open_credential(deps, ctx.workspace_id, &sealed)?
            else {
                return Err(AppError::conflict("mailbox credentials required"));
            };
            Some(from_address)
        } else {
            None
        };
        let attachments = if let Purpose::Appointment(appointment) = &purpose {
            vec![crate::ports::connectors::Attachment {
                filename: "appointment.ics".into(),
                mime: "text/calendar".into(),
                bytes: ics(
                    &appointment.appointment,
                    from_address.as_deref().unwrap_or_default(),
                    &recipient,
                    &appointment.id.to_string(),
                )
                .into_bytes(),
            }]
        } else {
            vec![]
        };
        // Every commercial email ends with the footer and carries the one-click unsubscribe
        // (spec D62), whatever path queued it: this is the one place it is added.
        let list_unsubscribe = match &identity {
            Some(policy) => {
                let footed = with_footer(
                    deps,
                    ctx,
                    policy,
                    &FooterOf {
                        basis,
                        outbox_id,
                        from_address: from_address.as_deref(),
                        // An outreach email's footer (a test's too) follows its template's
                        // language; every other commercial email's is Turkish.
                        lang: outreach
                            .map(|s| s.language)
                            .or(test.map(|t| t.language))
                            .unwrap_or(jt_outreach::Lang::Tr),
                    },
                    &text,
                )?;
                text = footed.text;
                if text.len() > 1_000_000 {
                    return Err(AppError::validation(
                        "message too large",
                        json!({"field":"text"}),
                    ));
                }
                Some(footed.list_unsubscribe)
            }
            None => None,
        };
        // An email the sender would refuse as too large (its whole written form over its bound)
        // is refused here, before anything is queued.
        if !files.is_empty()
            && super::media::mail_wire_bound(
                text.len(),
                attachments.iter().map(|a| a.bytes.len()).chain(
                    files
                        .iter()
                        .map(|f| usize::try_from(f.size_bytes).unwrap_or(usize::MAX)),
                ),
            ) > super::media::MAX_MAIL_MESSAGE_BYTES
        {
            return Err(super::media::file_refused(named, "files_too_large"));
        }
        intent["mail"] = serde_json::to_value(MailMessage {
            to: recipient,
            cc: copies.cc,
            bcc: copies.bcc,
            subject,
            text: text.clone(),
            message_id: format!("<{outbox_id}@{host}>"),
            in_reply_to,
            references,
            attachments,
            from_name: outreach
                .map(|s| s.from_name.clone())
                .or(test.map(|t| t.from_name.clone())),
            list_unsubscribe,
            attachment_files: Vec::new(),
            auto_submitted: false,
            notice_marker: None,
        })?;
    } else if !input.cc.is_empty() || !input.bcc.is_empty() {
        return Err(super::copies::refused_on("copies_only_on_email"));
    } else if input.subject.is_some() || input.in_reply_to.is_some() || !input.references.is_empty()
    {
        return Err(AppError::validation(
            "mail headers require an email conversation",
            json!({"field":"subject"}),
        ));
    }
    let row = OutboxRow {
        id: outbox_id,
        workspace_id: ctx.workspace_id,
        conversation_id: id,
        message_id,
        capability_id: c.capability_id,
        intent,
        expected_generation: generation,
        fence_snapshot: None,
        conversation_merged: false,
        state: if held { "held" } else { "queued" }.into(),
        attempts: 0,
        last_error: None,
        created_at: ctx.now,
        updated_at: ctx.now,
    };
    let out = output(&row);
    if let Some(key) = &key
        && !r
            .request_keys()
            .store(key, serde_json::to_value(&out)?, ctx.now)
            .await?
    {
        return Err(AppError::conflict("request key changed while enqueueing"));
    }
    r.messages()
        .insert_if_new(Message {
            id: message_id,
            workspace_id: ctx.workspace_id,
            conversation_id: id,
            direction: Direction::Outbound,
            author,
            body: text,
            external_id: None,
            status: MsgStatus::Queued,
            cost_minor: None,
            at: ctx.now,
        })
        .await?;
    r.outbox().insert(row.clone()).await?;
    for (position, file) in (0u8..).zip(&files) {
        r.message_media()
            .insert_if_new(&super::media::outbound_row(
                deps.ids.uuid(),
                c.capability_id,
                message_id,
                position,
                file,
                ctx.now,
            ))
            .await?;
    }
    // The file's text as a message of its own, sent after the file: the same intent and gates,
    // without the request key (the file's entry answers it), waiting for the file's entry.
    if let (Some(body), Some((text_outbox, text_message))) = (&text_part, text_entry) {
        let mut text_intent = json!({
            "kind": input.intent,
            "request_key": null,
            "use_case": use_case,
            "opens_conversation": opens_conversation,
            "after": row.id,
        });
        if let Some(object) = text_intent.as_object_mut()
            && let Some(purpose) = row.intent.get("auto_reply")
        {
            object.insert("auto_reply".into(), purpose.clone());
        }
        let text_row = OutboxRow {
            id: text_outbox,
            message_id: text_message,
            intent: text_intent,
            ..row.clone()
        };
        r.messages()
            .insert_if_new(Message {
                id: text_message,
                workspace_id: ctx.workspace_id,
                conversation_id: id,
                direction: Direction::Outbound,
                author,
                body: body.clone(),
                external_id: None,
                status: MsgStatus::Queued,
                cost_minor: None,
                // Just after the file, so the thread shows them in the order they go.
                at: ctx.now + Duration::milliseconds(1),
            })
            .await?;
        r.outbox().insert(text_row.clone()).await?;
        record(
            r,
            ctx,
            "inbox.reply.queued",
            "outbox",
            text_row.id,
            json!({"conversation_id":id,"message_id":text_message}),
        )
        .await?;
    }
    if let Some(j) = &j {
        crate::usecases::distribution::touch(r, ctx, j.id).await?;
    }
    record(
        r,
        ctx,
        "inbox.reply.queued",
        "outbox",
        row.id,
        json!({"conversation_id":id,"message_id":message_id}),
    )
    .await?;
    if held && fenced.is_none() {
        record(
            r,
            ctx,
            "inbox.reply.held",
            "outbox",
            row.id,
            json!({"conversation_id":id,"message_id":message_id}),
        )
        .await?;
    } else if held {
        record(
            r,
            ctx,
            "inbox.public.held",
            "outbox",
            row.id,
            json!({"conversation_id":id,"message_id":message_id,"item_id":row.intent["public"]["item_id"]}),
        )
        .await?;
    }
    Ok(Enqueued::New(row.id))
}

/// What a send's message reads ([`compose`]): its body, the caption its file goes with, and the
/// text that goes as a message of its own after the file, when the file takes none.
struct Parts {
    body: String,
    caption: String,
    text_part: Option<String>,
}

/// The files `wanted` (named as `named` says) checked to go on `cap`
/// (`super::media::sendable_file`): a chat channel that sends files takes one, an email up to
/// `MAX_FILES_PER_SEND` holding at most `MAX_MAIL_FILES_BYTES` together; a public conversation,
/// SMS and every other channel none (`files_not_supported_on_channel`). A chat file is fetched
/// by the provider from the file store's public address: without a public base URL it is
/// `CONFLICT` `public_base_url_not_configured`, as a TikTok pull is (a file uploaded to the
/// provider, `super::media::UPLOAD_CHANNELS`, needs none). Nothing when none is named.
async fn sendable_files(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    cap: &Capability,
    public: bool,
    named: super::media::Named,
    wanted: &[super::media::FileInput],
) -> Result<Vec<super::media::SendableFile>, AppError> {
    use super::media::{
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
            super::media::sendable_file(deps, r, ctx.workspace_id, file, named, kind, ctx.now)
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
/// its marker line (`super::media::sent_marker`, as a customer's file of that kind reads) and,
/// where the channel gives the file a caption, the text under it (at most `MAX_CAPTION_CHARS`,
/// else `caption_too_long`); where it gives none, the text goes as a message of its own.
fn compose(
    kind_key: &str,
    named: super::media::Named,
    files: &[super::media::SendableFile],
    text: String,
) -> Result<Parts, AppError> {
    use super::media::{MAIL_FILES_KIND, MAX_CAPTION_CHARS, file_refused, sent_marker};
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
async fn auto_policy(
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
struct Fencing<'a> {
    c: &'a Conversation,
    j: Option<&'a Journey>,
    cap: &'a Capability,
    generation: u32,
    author: Author,
    intent: SendIntent,
    text: &'a str,
    /// On a public conversation, the item named and the reply's visibility.
    public: Option<(Option<PublicItemId>, Visibility)>,
    /// Whether the capability's daily cap is counted (at enqueue only: the row itself counts
    /// afterwards).
    count_cap: bool,
    /// The row being claimed or approved, which is not in its own way (`reply_in_flight`).
    except: Option<Uuid>,
    /// How many messages the send adds (TikTok's limits count each): two at enqueue and approval
    /// when a file's text goes as a message of its own after it, else one.
    adding: usize,
    /// The strategy gate the send is held to (`send_gate`): at enqueue from its use case, at
    /// claim and approval from what its intent records.
    gate: GateMode,
    /// An outreach email (the dispatcher's, `Purpose::Outreach`): see [`Sending::outreach`].
    outreach: bool,
    /// A test email to the requesting member (`Purpose::TestSend`): see [`Sending::test`].
    test: bool,
    /// The category of the WhatsApp template it goes as: see [`Sending::template`].
    template: Option<&'a str>,
}

/// What a reply's fences let through: the basis a commercial send rests on (`None` for a reply)
/// and, on a public conversation, what the public fence fenced.
struct Passed {
    basis: Option<CommercialBasis>,
    public: Option<super::public::Fenced>,
}

/// Every fence of a reply: on a public conversation commercial intent first (spec §3.6 rule
/// 1), then the domain fence, then the public fence (rules 2 to 6,
/// [`super::public::reply_fence`]); answers the commercial basis and what the public fence
/// fenced ([`Passed`]). Run at enqueue, at claim and at approval.
async fn fence_all(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    f: Fencing<'_>,
) -> Result<Passed, AppError> {
    let channel = public_channel_for_kind(&f.c.kind_key);
    if channel.is_some() && f.intent == SendIntent::Commercial {
        return Err(super::public::refusal(
            PublicRefusal::CommercialOnPublicSurface,
        ));
    }
    // TikTok's own limits on who may be written to and how often (`super::tiktok::window`),
    // first: their reason is the one a person can act on. The message being claimed or approved
    // is not counted against itself, nor what was queued after it.
    if f.cap.kind_key == super::tiktok::KIND {
        let claimed = match f.except {
            Some(row) => r.outbox().get(row).await?.map(|row| row.message_id),
            None => None,
        };
        super::tiktok::window(r, f.c, ctx.now, claimed, f.adding).await?;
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
    super::public::reply_fence(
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
async fn lock_conversation(
    r: &mut dyn TenantRepos,
    id: ConversationId,
) -> Result<Conversation, AppError> {
    r.conversations()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such conversation"))
}
async fn lock_current_journey(
    r: &mut dyn TenantRepos,
    person: PersonId,
) -> Result<Option<Journey>, AppError> {
    match super::active_or_latest_journey(r, person).await? {
        Some(j) => r.journeys().lock(j.id).await,
        None => Ok(None),
    }
}
async fn capability(r: &mut dyn TenantRepos, c: &Conversation) -> Result<Capability, AppError> {
    r.capabilities()
        .find(c.capability_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such capability"))
}
/// Who sends what, whether the platform switch `JEETA_OUTREACH_ENABLED` is on, and the strategy
/// gate the send is held to (`send_gate`).
#[derive(Clone, Copy, Debug)]
struct Sending<'a> {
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
fn template_fence(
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
async fn fence(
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
    let history = super::consent::history(r, c.person_id).await?;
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
    // (`super::reply_state`).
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
    let j = super::active_or_latest_journey(r, c.person_id).await?;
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
    let j = super::active_or_latest_journey(r, c.person_id).await?;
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

/// The footer's sender identity a commercial email needs (spec 2026-10-30-leads-pool-outreach-
/// design.md §3.10, D62): the workspace's outreach policy for a commercial email, `None` for any
/// other send. A commercial email whose sender company, address or privacy notice is not
/// configured is refused (`sender_identity_missing`), never sent without its footer.
async fn commercial_identity(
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
struct Footed {
    text: String,
    list_unsubscribe: ListUnsubscribe,
}

/// What a commercial email's footer is made of beyond the sender identity.
#[derive(Clone, Copy)]
struct FooterOf<'a> {
    /// What the send rests on (its source line, D58).
    basis: Option<CommercialBasis>,
    /// The email's outbox entry: the unsubscribe link's token (D63).
    outbox_id: Uuid,
    /// The sending address, for the `mailto:` fallback.
    from_address: Option<&'a str>,
    lang: jt_outreach::Lang,
}

/// `text` with the footer appended (`jt_outreach::append_footer`): the sender identity, the
/// line saying what the email rests on, the privacy notice and the one-click unsubscribe address
/// of this email, in `of.lang`; and the `List-Unsubscribe` addresses (the https one, and
/// `mailto:` the sending address when it can be written so). Without an `https` public address
/// no unsubscribe link can be given: `CONFLICT`, nothing queued.
fn with_footer(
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
fn sms_filter(row: &OutboxRow) -> SmsConsentFilter {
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
fn footer_ready(row: &OutboxRow, cap: &Capability) -> Result<(), AppError> {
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

struct Prepared {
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
enum Loaded {
    /// None.
    None,
    /// A chat file and its caption.
    Chat(crate::ports::connectors::OutboundFile, String),
    /// A chat file whose bytes are handed to the provider (`super::media::UPLOAD_CHANNELS`).
    Upload(crate::ports::connectors::OutboundUpload),
    /// An email's attachments.
    Mail(Vec<crate::ports::connectors::Attachment>),
}
enum Claim {
    Ready(Box<Prepared>),
    Done(ReplyOut),
}

/// Phase B. The workspace serialization lock is shared with merge/journey mutations; inside
/// it, acquire conversation → journey → outbox. All are released before returning Ready.
async fn claim(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<Claim, AppError> {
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
    let public = super::public::intent_of(&row.intent)?;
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
        Ok(basis) => super::autoreply::still_current(r.as_mut(), &c, &row)
            .await?
            .map(|()| basis)
            .map_err(refused),
        Err(e) => Err(e),
    };
    // A copy's recipient erased or suppressed while the send waited refuses it too.
    let fenced = match fenced {
        Ok(basis) => {
            super::copies::allowed(r.as_mut(), super::copies::of_intent(&row.intent).iter())
                .await
                .map(|()| basis)
        }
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
    let spend = crate::usecases::studio::budget::reserve_metered_for(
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
async fn prepare(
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
        super::telegram::KIND => IdentityChannel::Telegram,
        // A TikTok message goes to its conversation, which TikTok names, not to the person.
        super::tiktok::KIND => return super::tiktok::recipient(r, c).await,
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
async fn whatsapp_user(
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
    let result = if let Some(public) = super::public::intent_of(&p.row.intent)? {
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
struct QueuedFile {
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
fn queued_files(intent: &Value) -> Result<Option<(Vec<QueuedFile>, String)>, AppError> {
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

/// [`super::media::sendable_file`] again for each file queued send `intent` carries, on a
/// capability of kind `kind_key`: by its material when it names one, else by its file; refused
/// on the field it was named with (`intent.named`; `image` for a send queued before files). A
/// refusal is `VALIDATION` with the file's reason, which the claim records as the send's refusal.
async fn recheck_files(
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
        Some("files") => super::media::Named::Files,
        _ => super::media::Named::Image,
    };
    for file in files {
        let input = match file.material_id {
            Some(material) => super::media::FileInput {
                file_id: None,
                material_id: Some(material),
            },
            None => super::media::FileInput {
                file_id: Some(file.file_id),
                material_id: None,
            },
        };
        super::media::sendable_file(deps, r, ctx.workspace_id, &input, named, kind_key, ctx.now)
            .await?;
    }
    Ok(())
}

/// What claimed send `send` (its `intent`) carries from the file store ([`Loaded`]), read now:
/// a chat file's address, signed for this send and this file and served as the type its bytes
/// were found to be, for [`super::media::SEND_URL_MINUTES`] minutes (`FileStore::send_url`,
/// minted here and never stored); a file handed to its provider as bytes on a capability of kind
/// `kind_key` that takes uploads (`super::media::UPLOAD_CHANNELS`: its bytes, read for this send
/// only); or an email's attachments, each with its stored name and its checked type. A file the
/// store no longer keeps is `VALIDATION` `file_not_found` (the claim refuses the send); any other
/// error of the store is returned as it is, and the claim lets the send wait for another turn.
async fn load_files(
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
        Some("files") => super::media::Named::Files,
        _ => super::media::Named::Image,
    };
    let gone = |e: AppError| {
        if matches!(e.code, ErrorCode::NotFound | ErrorCode::Validation) {
            super::media::file_refused(named, "file_not_found")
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
        return Err(super::media::file_refused(named, "too_many_files"));
    };
    if super::media::UPLOAD_CHANNELS.contains(&kind_key) {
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
    let expires = ctx.now + Duration::minutes(super::media::SEND_URL_MINUTES);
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
async fn record_result_for(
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
pub(super) async fn record_result_in(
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
pub(super) async fn put_reply(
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
pub(super) async fn put_reply_by(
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
/// receipt answers its item, in this transaction (`super::public::on_receipt`); a public reply
/// refused because its item is gone ([`PUBLIC_ITEM_GONE`]) fails with `item_removed` and
/// removes the item.
async fn record_result_with(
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
        crate::usecases::studio::budget::settle_metered(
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
                super::quotes::sent_in(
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
                super::asked::close(ctx, r, c.id, sent_at).await?;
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
            "sent" => super::public::on_receipt(deps, ctx, r, &row, recipient.as_deref()).await?,
            "failed" if row.last_error.as_deref() == Some("item_removed") => {
                super::public::on_gone(r, ctx, &row).await?;
            }
            _ => {}
        }
    }
    Ok(output(&row))
}

/// The fence refusals of an approval that refuse the held reply itself: its item can no longer
/// take it (spec D20). Any other refusal (`workspace_inactive`, `capability_down`, the text)
/// leaves the reply held.
const ITEM_STATE_REFUSALS: &[&str] = &[
    "item_removed",
    "deadline_passed",
    "already_answered",
    "item_not_in_conversation",
    "reply_in_flight",
    "private_window_closed",
    "private_reply_used",
];

/// [`super::public::approve`] inside its transaction (the workspace lock held): the approver's
/// edited `text` is checked first (`VALIDATION`, the reply still held); then the held row is
/// fenced again with `approver` as its author on the text (the draft's when `None`) and queued
/// with its message revised. A fence refusal is the error; an item-state one
/// ([`ITEM_STATE_REFUSALS`]) also refuses the row and its message with that reason, any other
/// leaves the reply held (spec D20).
pub(super) async fn approve_in(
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
    if let Err(reason) = super::autoreply::still_current(r, &c, &row).await? {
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
    let public = super::public::intent_of(&row.intent)?;
    // The approver's edit first: refused, the draft stays held for another try.
    if edited
        && let Some(public) = &public
        && let Some(channel) = public_channel_for_kind(&c.kind_key)
        && let Some(refused) =
            super::public::text_refusal(r, &c, channel, public.visibility, &text, false).await?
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

/// [`super::public::discard`] inside its transaction (the workspace lock held).
pub(super) async fn discard_in(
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
    for hint in super::context::held_replies(r, ctx.now).await? {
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
fn not_held() -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "reply not held".into(),
        details: json!({"reason":"reply_not_held"}),
    }
}
/// Writes outbox entry `row`'s result: the entry, its request key's answer, the ledger entry, and
/// (an outreach email) its send row's outcome, in the caller's transaction. Every result an
/// entry takes goes through here.
pub(super) async fn save_result(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_subject_answers_the_original_once() {
        assert_eq!(reply_subject(Some("Help\r\n  needed")), "Re: Help needed");
        assert_eq!(reply_subject(Some("RE: Fiyat")), "RE: Fiyat");
        assert_eq!(reply_subject(Some("Ynt: Teklif")), "Ynt: Teklif");
        assert_eq!(reply_subject(Some("  \t ")), "Re:");
        assert_eq!(reply_subject(None), "Re:");
        let long = reply_subject(Some(&"ş".repeat(600)));
        assert!(
            long.len() <= 998 && long.starts_with("Re: ş"),
            "{}",
            long.len()
        );
    }
}

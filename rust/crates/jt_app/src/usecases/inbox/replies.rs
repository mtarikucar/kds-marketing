//! Durable replies: commit the intent, claim under fresh fences, call without locks, then
//! atomically record the result. An uncertain provider write is never retried.
use super::{
    record,
    templates::{self, Resolved, TemplateInput},
};
use crate::usecases::ads;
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
        ads::budget::is_metered,
        connector::{adapter_public, open_credential},
        failure, required,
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

mod dispatch;
mod fence;
mod outcome;

pub use dispatch::*;
pub(crate) use fence::*;
pub use outcome::*;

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

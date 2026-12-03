//! Trusted system consumer. Claims, facts and completion share one tenant transaction.
use super::{journeys, people, record};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        CapabilityFilter, TenantRepos, inbox::ConsumptionOutcome, message_media::MediaDirection,
    },
    usecases::{
        Deps,
        connector::{adapter_public, open_credential},
        jobs::JobReport,
    },
};
use jt_capability::{Capability, StoredStatus};
use jt_connector::{EventKind, InboundEvent, InboundEventId, Provider};
use jt_inbox::*;
use jt_ledger::Actor;
use jt_tenancy::{WorkspaceId, WorkspaceStatus};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

pub const CONSUMER: &str = "inbox@2";
// Stable across inbox consumer versions: activity must not reopen a conversation twice.
const PBX_ACTIVITY: &str = "inbox.pbx_activity";
/// The longest sender name kept from a provider, in characters.
const MAX_SENDER_NAME: usize = 200;

/// Sweep with a cursor even after failures. An event whose consumption fails (its transaction
/// rolled back) or panics (its transaction dropped) is recorded as failing and tried again when
/// due ([`failure_due`](crate::ports::inbox::failure_due), by its age), and given up on with the
/// deferrals (`DEFERRAL_GIVE_UP` after its receipt, once it has failed
/// `FAILURE_GIVE_UP_ATTEMPTS` times); the sweep goes on with the next event either way.
pub async fn consume_workspace(deps: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> JobReport {
    let mut report = JobReport::default();
    if let Err(e) = release_deferrals(deps, ws, now).await {
        warn(ws, None, &e);
        report.failed += 1;
    }
    let mut cursor = None;
    loop {
        let page = async {
            let mut r = deps.uow.tenant(ws).await?;
            if !matches!(
                r.workspace().get().await?.status,
                WorkspaceStatus::Active | WorkspaceStatus::PendingPayment
            ) {
                return Ok(vec![]);
            }
            r.inbound_events()
                .list_for_consumer(CONSUMER, cursor, 100)
                .await
        }
        .await;
        let events = match page {
            Ok(events) => events,
            Err(e) => {
                warn(ws, None, &e);
                report.failed += 1;
                break;
            }
        };
        if events.is_empty() {
            break;
        }
        for event in events {
            cursor = Some((event.received_at, event.id));
            report.touched += 1;
            // A panic is caught around this one event (unwinding drops its transaction, which
            // rolls back) and handled as an error: one bad event never ends the sweep for the
            // events after it, nor the run for the workspaces after this one. The WARN never
            // carries the panic's text (it may hold what the event says); the default panic
            // hook still prints it to stderr, as it does for any panic.
            let consumed = CatchUnwind(Box::pin(consume_event(deps, &event, now))).await;
            match consumed {
                Ok(Ok("consumed")) => report.changed += 1,
                Ok(Ok(_)) => report.skipped += 1,
                Ok(Err(e)) => {
                    report.failed += 1;
                    warn(ws, Some(event.id), &e);
                    if let Err(e) = failed(deps, ws, event.id, now).await {
                        warn(ws, Some(event.id), &e);
                    }
                }
                Err(_panic) => {
                    report.failed += 1;
                    tracing::warn!(job="inbox_consume",workspace_id=%ws,event_id=%event.id,panicked=true,"inbound consumption failed");
                    if let Err(e) = failed(deps, ws, event.id, now).await {
                        warn(ws, Some(event.id), &e);
                    }
                }
            }
        }
    }
    report
}
/// A future whose panic, raised while it is polled, is caught: it answers `Err` with the panic's
/// payload instead of unwinding into its caller. Unwinding out of the future drops what it held
/// (a transaction rolls back). No `unsafe`: the future is boxed, so pinning it is free.
struct CatchUnwind<F>(std::pin::Pin<Box<F>>);
impl<F: std::future::Future> std::future::Future for CatchUnwind<F> {
    type Output = std::thread::Result<F::Output>;
    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let inner = self.0.as_mut();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner.poll(cx))) {
            Ok(std::task::Poll::Pending) => std::task::Poll::Pending,
            Ok(std::task::Poll::Ready(out)) => std::task::Poll::Ready(Ok(out)),
            Err(panic) => std::task::Poll::Ready(Err(panic)),
        }
    }
}
/// Records, in a transaction of its own, that consuming `event` failed at `now`.
async fn failed(
    deps: &Deps,
    ws: WorkspaceId,
    event: InboundEventId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    r.consumption().record_failure(CONSUMER, event, now).await?;
    r.commit().await
}
/// Makes every failing event of `ws` due at `now`: run once when a process starts, which may
/// carry the fix for what made them fail.
pub async fn release_failures(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<u32, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let n = r.consumption().release_failures(CONSUMER, now).await?;
    r.commit().await?;
    Ok(n)
}
/// Makes the deferred and failing events whose retry is due claimable again, and gives up on
/// those older than `DEFERRAL_GIVE_UP` (C5): each abandoned event writes `inbox.event.abandoned`
/// once, saying when it was failing (`reason: "failing"`) and when it is a customer's message
/// (`state: "message"`).
async fn release_deferrals(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let abandoned = r.consumption().release_due_deferrals(CONSUMER, now).await?;
    let ctx = Ctx {
        workspace_id: ws,
        actor: Actor::System {
            component: "scheduler:inbox_consume".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now,
        agent_connection_id: None,
    };
    for gone in abandoned {
        let mut payload = json!({ "event_id": gone.event_id });
        if gone.failing {
            payload["reason"] = json!("failing");
        }
        if gone.message {
            payload["state"] = json!("message");
        }
        record(
            r.as_mut(),
            &ctx,
            "inbox.event.abandoned",
            "inbound_event",
            gone.event_id,
            payload,
        )
        .await?;
    }
    r.commit().await
}
fn warn(ws: WorkspaceId, event: Option<InboundEventId>, e: &AppError) {
    // Adapter errors can contain SQL or personal data: only a structured code and the event's
    // id reach logs.
    match event {
        Some(event) => {
            tracing::warn!(job="inbox_consume",workspace_id=%ws,event_id=%event,code=e.code.as_str(),"inbound consumption failed")
        }
        None => {
            tracing::warn!(job="inbox_consume",workspace_id=%ws,code=e.code.as_str(),"inbound consumption failed")
        }
    }
}
/// Trusted system entry point; transport callers must use the authenticated event intake.
pub async fn consume_event(
    deps: &Deps,
    event: &InboundEvent,
    now: OffsetDateTime,
) -> Result<&'static str, AppError> {
    let lead = super::leadgen::fetch(deps, event).await?;
    let name = sender_name(deps, event).await;
    let subject = super::public::subject_fetch(deps, event, now).await;
    let mut r = deps.uow.tenant(event.workspace_id).await?;
    r.people().lock_workspace().await?;
    if !matches!(
        r.workspace().get().await?.status,
        WorkspaceStatus::Active | WorkspaceStatus::PendingPayment
    ) {
        return Ok("deferred");
    }
    r.people().set_write_time(now).await?;
    // Form splits must leave an actionable review suggestion but remain retryable. The
    // workspace lock serializes matching; successful form effects and their claim still
    // commit in this one transaction. Duplicate claims roll back all tentative effects.
    let claim_after_intake = lead.is_some();
    if !claim_after_intake && !r.consumption().try_claim(CONSUMER, event.id).await? {
        return Ok("duplicate");
    }
    let ctx = Ctx {
        workspace_id: event.workspace_id,
        actor: Actor::System {
            component: "scheduler:inbox_consume".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now,
        agent_connection_id: None,
    };
    let mut scheduled = None;
    let outcome = match route(
        deps,
        &ctx,
        r.as_mut(),
        event,
        lead.as_ref(),
        name.as_deref(),
        subject.as_ref(),
        &mut scheduled,
    )
    .await
    {
        Err(e) if claim_after_intake && e.details["reason"] == "identity_split" => {
            // match_or_create detects a split before mutating any person or identity.
            // Only its idempotent review suggestion and ledger entry have been written.
            r.commit().await?;
            return Err(e);
        }
        Err(e) if e.details["reason"] == "erased_identity" => "erased_identity_drop",
        result => result?,
    };
    // An email dropped because its sender was erased keeps no file (spec
    // 2026-10-30-leads-pool-outreach-design.md §3.15): the rows lose their names in this
    // transaction; the bytes go with the store's daily sweep of files no record keeps.
    if outcome == "erased_identity_drop"
        && event.provider == Provider::Mail
        && event.kind == EventKind::Message
        && let Some(capability) = event.capability_id
    {
        r.mail_files()
            .erase_event(capability, &event.external_id, now)
            .await?;
    }
    if claim_after_intake && !r.consumption().try_claim(CONSUMER, event.id).await? {
        return Ok("duplicate");
    }
    r.consumption()
        .record(
            CONSUMER,
            event.id,
            ConsumptionOutcome {
                consumed_at: now,
                outcome: outcome.into(),
            },
        )
        .await?;
    r.commit().await?;
    // Never part of consuming the message: a failure to schedule is logged, the message stays.
    // Whatever its age: a message filed late (`consumed_late`) never asks for a reply.
    if let Some(id) = scheduled.filter(|_| outcome == "consumed") {
        super::autoreply::mark_due_after(deps, event.workspace_id, id, now).await;
    }
    Ok(outcome)
}
#[allow(clippy::too_many_arguments)]
async fn route(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    lead: Option<&super::leadgen::Fetched>,
    sender_name: Option<&str>,
    subject: Option<&crate::ports::connectors::SubjectFacts>,
    scheduled: &mut Option<ConversationId>,
) -> Result<&'static str, AppError> {
    // TikTok's webhooks are about the account and its posts, never a conversation: the intake
    // takes their effect (`webhook::receive_tiktok`); here they are done with, never deferred.
    if event.provider == Provider::Tiktok {
        return Ok("not_inbox");
    }
    let mut erased = event.payload["erased_identity"] == true;
    if let Some(person) = event.payload["person_id"]
        .as_str()
        .and_then(|s| s.parse::<PersonId>().ok())
    {
        erased |= r.erasure().get(person).await?.is_some();
    }
    // Scrubbed mail delivery facts remain useful; they must reconcile uncertain sends.
    if erased && !(event.provider == Provider::Mail && event.kind == EventKind::Status) {
        return Ok("erased_identity_drop");
    }
    // The owner's own notices (their inbox and Sent copies, an answer to one) are never a
    // conversation.
    if event.provider == Provider::Mail
        && super::notices::own_notice(r, &event.payload, event.received_at).await?
    {
        return Ok("own_notice");
    }
    let id = match event.capability_id {
        Some(id) => id,
        // Stored while none or several capabilities of its kind were live: attached now that
        // exactly one is (the event itself keeps no capability).
        None => match netgsm_capability_now(r, event).await? {
            Some(id) => id,
            None => return Ok("deferred"),
        },
    };
    let Some(mut cap) = r.capabilities().find(id).await? else {
        return Ok("deferred");
    };
    // Webhook routing may select the newer Page/profile capability for this same account.
    if event.provider == Provider::Meta
        && matches!(
            event.kind,
            EventKind::Message | EventKind::MessageEcho | EventKind::Status
        )
        && let Some(kind) = match cap.kind_key.as_str() {
            "facebook_page" => Some("messenger"),
            "instagram" => Some("instagram_dm"),
            _ => None,
        }
    {
        let Some(account) = cap.external_id.as_deref().filter(|id| !id.is_empty()) else {
            return Ok("deferred");
        };
        let sibling = r
            .capabilities()
            .list(CapabilityFilter {
                kind: Some(kind),
                ..Default::default()
            })
            .await?
            .into_iter()
            .find(|c| {
                c.status != StoredStatus::Retired && c.external_id.as_deref() == Some(account)
            });
        let Some(sibling) = sibling else {
            return Ok("deferred");
        };
        cap = sibling;
    }
    // A Page's or an account's comment may be routed to its direct-message sibling: comments
    // live on the surface capability holding the same account.
    if event.provider == Provider::Meta && event.kind == EventKind::Comment {
        cap = match super::public::surface_capability(r, &cap).await? {
            Some(surface) => surface,
            None => return Ok("no_surface"),
        };
    }
    if event.kind == EventKind::Comment {
        return super::public::intake(deps, ctx, r, event, &cap, subject).await;
    }
    if event.kind == EventKind::LeadGen {
        return match lead {
            Some(lead) => super::leadgen::intake(deps, ctx, r, &cap, lead).await,
            None => Ok("deferred"),
        };
    }
    if event.kind == EventKind::Consent {
        return consent_event(deps, ctx, r, event, &cap).await;
    }
    // A number onboarded beside the WhatsApp Business app: its shared history and contacts, what
    // the business sends from the app, and its account's own events.
    if event.provider == Provider::Meta && cap.kind_key == "whatsapp_cloud" {
        match event.kind {
            EventKind::History => return history(deps, ctx, r, event, &cap).await,
            EventKind::ContactSync => return app_contact(deps, ctx, r, event, &cap).await,
            EventKind::AccountUpdate => return account_update(ctx, r, event, &cap).await,
            EventKind::MessageEcho if event.payload.get("echo").is_some() => {
                return app_echo(deps, ctx, r, event, &cap).await;
            }
            _ => {}
        }
    }
    let Some(channel) = channel_for_kind(&cap.kind_key) else {
        return Ok("deferred");
    };
    if event.provider == Provider::Mail
        && channel == Channel::Email
        && event.kind == EventKind::Status
    {
        return mail_evidence(deps, ctx, r, event, &cap).await;
    }
    match event.kind {
        EventKind::Message
            if matches!(
                (event.provider, channel),
                (
                    Provider::Meta,
                    Channel::WhatsApp | Channel::Messenger | Channel::InstagramDm
                ) | (Provider::Netgsm, Channel::Sms)
                    | (Provider::Mail, Channel::Email)
            ) =>
        {
            message(deps, ctx, r, event, &cap, channel, sender_name, scheduled).await
        }
        EventKind::MessageEcho
            if event.provider == Provider::Meta
                && matches!(channel, Channel::Messenger | Channel::InstagramDm) =>
        {
            echo(deps, ctx, r, event, &cap, channel).await
        }
        EventKind::Status
            if event.provider == Provider::Meta
                && matches!(
                    channel,
                    Channel::WhatsApp | Channel::Messenger | Channel::InstagramDm
                ) =>
        {
            status(r, event, &cap).await
        }
        EventKind::CallEvent if event.provider == Provider::Netgsm && channel == Channel::Phone => {
            call(deps, ctx, r, event, &cap).await
        }
        // Voice-message and auto-call reports: read, ledgered, no journey effect (V0-T3).
        EventKind::Status if event.provider == Provider::Netgsm && channel == Channel::Phone => {
            netgsm_report(ctx, r, event).await
        }
        _ => Ok("deferred"),
    }
}
/// The single live capability of the kind a NetGSM event belongs to (`sms_line` for an SMS,
/// `netgsm_pbx` for a call event or a voice report), if exactly one is live.
async fn netgsm_capability_now(
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
) -> Result<Option<jt_capability::CapabilityId>, AppError> {
    if event.provider != Provider::Netgsm {
        return Ok(None);
    }
    let kind = match event.kind {
        EventKind::Message | EventKind::Consent => "sms_line",
        EventKind::CallEvent | EventKind::Status => "netgsm_pbx",
        _ => return Ok(None),
    };
    let live: Vec<_> = r
        .capabilities()
        .list(CapabilityFilter {
            kind: Some(kind),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired)
        .collect();
    Ok(match live[..] {
        [ref only] => Some(only.id),
        _ => None,
    })
}
/// A NetGSM voice-message or auto-call report: consumed with a ledger line naming its kind and
/// state, never a number.
async fn netgsm_report(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
) -> Result<&'static str, AppError> {
    let report = if event.payload.get("relation_id").is_some() {
        "voice-report"
    } else if event.payload.get("job_id").is_some() {
        "autocall-report"
    } else {
        return Ok("deferred");
    };
    let state = text(&event.payload, "state")
        .or_else(|| text(&event.payload, "status"))
        .map(|s| s.chars().take(40).collect::<String>());
    record(
        r,
        ctx,
        "inbox.netgsm_report",
        "inbound_event",
        event.id,
        json!({ "report": report, "state": state }),
    )
    .await?;
    Ok("consumed")
}
/// Lock-free and best-effort, like the lead-gen read: the name Meta shows for the sender of a
/// direct message whose identity no person holds yet (a known sender keeps the name it has).
/// Never asked for an erased sender or in a workspace that does not receive; every failure
/// reads as no name, so ingest never waits on the provider.
async fn sender_name(deps: &Deps, event: &InboundEvent) -> Option<String> {
    if event.provider != Provider::Meta
        || event.kind != EventKind::Message
        || event.payload["erased_identity"] == true
    {
        return None;
    }
    let sender = text(&event.payload["messaging"]["sender"], "id")?;
    let (cap, credential) = {
        let mut r = deps.uow.tenant(event.workspace_id).await.ok()?;
        if !matches!(
            r.workspace().get().await.ok()?.status,
            WorkspaceStatus::Active | WorkspaceStatus::PendingPayment
        ) {
            return None;
        }
        let cap = r.capabilities().find(event.capability_id?).await.ok()??;
        let channel = match cap.kind_key.as_str() {
            "messenger" | "facebook_page" => Channel::Messenger,
            "instagram_dm" | "instagram" => Channel::InstagramDm,
            _ => return None,
        };
        if cap.status == StoredStatus::Retired {
            return None;
        }
        let key = sender_key(&cap, channel, sender).ok()?;
        super::erasure::check_identity(r.as_mut(), channel.identity_channel(), &key)
            .await
            .ok()?;
        if r.people()
            .find_by_identity(channel.identity_channel(), &key)
            .await
            .ok()?
            .is_some()
        {
            return None;
        }
        let sealed = r.capabilities().read_sealed(cap.id).await.ok()??;
        let credential = open_credential(deps, event.workspace_id, &sealed).ok()?;
        (cap, credential)
    };
    let name = deps
        .connectors
        .messaging(Provider::Meta)?
        .sender_name(&credential, &adapter_public(&cap), sender)
        .await
        .ok()??;
    Some(clean_name(&name)).filter(|name| !name.is_empty())
}
/// A sender's name as a person's display name: trimmed, without control characters, at most
/// [`MAX_SENDER_NAME`] characters.
pub(super) fn clean_name(name: &str) -> String {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_SENDER_NAME)
        .collect();
    name.trim().to_owned()
}
fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}
// Validate against arrival, not processing time: retries must not make a future timestamp valid.
fn activity_at(event: &InboundEvent) -> OffsetDateTime {
    text(&event.payload, "occurred_at")
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
        .filter(|at| *at <= event.received_at + Duration::minutes(5))
        .unwrap_or(event.received_at)
}
fn malformed() -> AppError {
    AppError::validation("invalid inbound payload", json!({}))
}
struct Content {
    sender: String,
    /// The kind of identity `sender` is: the channel's, or [`IdentityChannel::WhatsAppUser`]
    /// for a WhatsApp customer who wrote without their number.
    identity: IdentityChannel,
    /// A WhatsApp sender's business-scoped user id beside their number (`message.from_user_id`,
    /// else `contact.user_id`).
    user_id: Option<String>,
    body: String,
    external_id: String,
    name: String,
}
/// The first line of a stored message that carries a photo (an image file): this marker, then its
/// caption or text on the next line when it has one. The file itself is recorded apart
/// (`super::media`), fetched by the media job; the automatic replies read a customer's photo
/// from the store or the provider, in memory.
pub(crate) const IMAGE_MARKER: &str = "[image]";
/// The first line of a stored message that carries a document: this marker (with the file's name,
/// `[document: name]`, when it has one, else `[document]`), then its caption on the next line when
/// it has one.
pub(crate) const DOCUMENT_MARKER: &str = "[document";
/// The first line of a stored message that carries an audio (a voice message among them).
pub(crate) const AUDIO_MARKER: &str = "[audio]";
/// The first line of a stored message that carries a video, its caption or text after it.
pub(crate) const VIDEO_MARKER: &str = "[video]";
/// The first line of a stored message that carries a sticker (kept as an image).
pub(crate) const STICKER_MARKER: &str = "[sticker]";
/// The first line of a message in which an Instagram customer mentioned the business in their
/// story: its media is never kept (Meta lets no one store it).
pub(crate) const STORY_MENTION_MARKER: &str = "[story mention]";
/// The first line of a customer's reply to the business's story, their text after it.
pub(crate) const STORY_REPLY_MARKER: &str = "[story reply]";
/// The first line of a message sharing a post (`[shared post: title]` with its title).
pub(crate) const SHARED_POST_MARKER: &str = "[shared post";
/// The first line of a message sharing a reel (`[reel: title]` with its title).
pub(crate) const REEL_MARKER: &str = "[reel";
/// The first line of a Messenger message sharing a link, `[link: title]`.
pub(crate) const LINK_MARKER: &str = "[link";
/// The first line of a message whose content cannot be read here: a view-once photo or video, a
/// message the provider says it does not support, a type no one knows.
pub(crate) const UNSUPPORTED_MARKER: &str = "[unsupported]";

/// `marker`, then `text` (trimmed) on the next line when there is any.
fn with_text(marker: &str, text: Option<&str>) -> String {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => format!("{marker}\n{text}"),
        None => marker.to_owned(),
    }
}

/// `[prefix: title]` with `title` cleaned to one line ([`clean_name`]), or `[prefix]` without
/// one.
fn titled(prefix: &str, title: Option<&str>) -> String {
    match title.map(clean_name).filter(|t| !t.is_empty()) {
        Some(title) => format!("{prefix}: {title}]"),
        None => format!("{prefix}]"),
    }
}

/// The text a WhatsApp message object `m` of a person (a customer's `message`, or the business
/// app's `echo`) is stored with: a text's body, a button's or a list item's title; for a file
/// its marker ([`IMAGE_MARKER`], [`DOCUMENT_MARKER`], [`AUDIO_MARKER`], [`VIDEO_MARKER`],
/// [`STICKER_MARKER`]) and its caption. `None` for anything else.
fn whatsapp_body(m: &Value) -> Option<String> {
    let plain = m["text"]["body"]
        .as_str()
        .or(m["button"]["text"].as_str())
        .or(m["interactive"]["button_reply"]["title"].as_str())
        .or(m["interactive"]["list_reply"]["title"].as_str());
    if let Some(plain) = plain {
        return Some(plain.to_owned());
    }
    let kind = m["type"].as_str()?;
    let marker = match kind {
        "image" => IMAGE_MARKER.to_owned(),
        "video" => VIDEO_MARKER.to_owned(),
        "audio" => AUDIO_MARKER.to_owned(),
        "sticker" => STICKER_MARKER.to_owned(),
        "document" => titled(DOCUMENT_MARKER, text(&m["document"], "filename")),
        _ => return None,
    };
    Some(with_text(&marker, text(&m[kind], "caption")))
}

/// The marker of an Instagram or Messenger attachment `a` (see the markers above): a photo, a
/// sticker (typed `sticker`, or an image with a `sticker_id`), a video, an audio, a file, a shared
/// post or reel with its title, a story mention, a link with its title; anything else (a
/// template, a view-once message, a link without a title, a type not known) is unsupported.
fn attachment_marker(a: &Value) -> String {
    let title = text(a, "title").or(text(&a["payload"], "title"));
    match a["type"].as_str().unwrap_or_default() {
        "image" if !a["payload"]["sticker_id"].is_null() => STICKER_MARKER.to_owned(),
        "image" => IMAGE_MARKER.to_owned(),
        "sticker" => STICKER_MARKER.to_owned(),
        "video" => VIDEO_MARKER.to_owned(),
        "audio" => AUDIO_MARKER.to_owned(),
        "file" => format!("{DOCUMENT_MARKER}]"),
        "share" | "ig_post" => titled(SHARED_POST_MARKER, title),
        "reel" | "ig_reel" => titled(REEL_MARKER, title),
        "story_mention" => STORY_MENTION_MARKER.to_owned(),
        "fallback" if title.is_some() => titled(LINK_MARKER, title),
        _ => UNSUPPORTED_MARKER.to_owned(),
    }
}

/// The text an Instagram or Messenger item `m` (an event's `messaging`: a customer's message, a
/// postback, or the echo of what the business sent) is stored with: its text (or a postback's
/// title), after a marker when it carries more: its first attachment's ([`attachment_marker`]),
/// else [`STORY_REPLY_MARKER`] for a reply to the business's story, else [`UNSUPPORTED_MARKER`]
/// for a message the provider says it does not support. `None` for an item with neither.
fn direct_body(m: &Value) -> Option<String> {
    let message = &m["message"];
    let plain = text(message, "text").or(text(&m["postback"], "title"));
    let marker = match message["attachments"]
        .as_array()
        .and_then(|all| all.first())
    {
        Some(first) => Some(attachment_marker(first)),
        None if message["reply_to"]["story"].is_object() => Some(STORY_REPLY_MARKER.to_owned()),
        None if message["is_unsupported"] == true => Some(UNSUPPORTED_MARKER.to_owned()),
        None => None,
    };
    match marker {
        Some(marker) => Some(with_text(&marker, plain)),
        None => plain.map(str::to_owned),
    }
}

/// Whether a Meta message's stored event `payload` was masked because its sender was erased:
/// marked so when it arrived after the erasure (`erased_identity`, `erasure::scrub_inbound`), or
/// masked by the person's erasure itself (`ErasureRepo::scrub` writes the person's id into it,
/// which no Meta webhook payload carries). Nothing is read from such an event any more.
pub(crate) fn masked_by_erasure(payload: &Value) -> bool {
    payload["erased_identity"] == true || payload.get("person_id").is_some()
}

/// The text a Meta message's stored event `payload` reads as, whatever its channel: an
/// Instagram or Messenger item's ([`direct_body`]), a WhatsApp message's or the business app's
/// echo's ([`whatsapp_body`]). `None` once its sender was erased ([`masked_by_erasure`]), or for an
/// event with no text: never an empty text.
pub(crate) fn event_body(payload: &Value) -> Option<String> {
    if masked_by_erasure(payload) {
        return None;
    }
    let body = if payload.get("messaging").is_some() {
        direct_body(&payload["messaging"])
    } else if payload.get("echo").is_some() {
        whatsapp_body(&payload["echo"])
    } else {
        whatsapp_body(&payload["message"])
    };
    body.filter(|b| !b.trim().is_empty())
}

/// Every marker a stored body's first line may be (see the markers above): exactly one of the
/// plain ones, or a prefix and its `: title]`.
const MARKERS: [&str; 11] = [
    IMAGE_MARKER,
    AUDIO_MARKER,
    VIDEO_MARKER,
    STICKER_MARKER,
    STORY_MENTION_MARKER,
    STORY_REPLY_MARKER,
    UNSUPPORTED_MARKER,
    DOCUMENT_MARKER,
    SHARED_POST_MARKER,
    REEL_MARKER,
    LINK_MARKER,
];

/// What a person wrote in a stored message `body`: the body without its marker line, when its
/// first line is one of the [`MARKERS`] (a file's, a story's, a shared post's or link's, whose
/// titles and names are no one's words here). What the server reads a person's words for (a
/// price stated, a discount asked, an order's details) reads this, never the marker.
pub(crate) fn written_text(body: &str) -> &str {
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    let marked = MARKERS.iter().any(|marker| {
        first.strip_prefix(marker).is_some_and(|tail| {
            if marker.ends_with(']') {
                tail.is_empty()
            } else {
                tail == "]" || (tail.starts_with(": ") && tail.ends_with(']'))
            }
        })
    });
    if marked { rest } else { body }
}

fn decode(event: &InboundEvent, channel: Channel, echo: bool) -> Result<Content, AppError> {
    let p = &event.payload;
    let whatsapp;
    let direct;
    let mut identity = channel.identity_channel();
    let mut user_id = None;
    let (sender, body, id, name) = match (event.provider, channel) {
        // A customer with a WhatsApp username may write without their number: their
        // business-scoped user id (`from_user_id`, the contact's `user_id`) is then the sender.
        (Provider::Meta, Channel::WhatsApp) => {
            whatsapp = whatsapp_body(&p["message"]);
            let user = text(&p["message"], "from_user_id").or(text(&p["contact"], "user_id"));
            let sender = match text(&p["message"], "from") {
                // The id beside a number is kept only when it reads as one: an id of a shape not
                // known never keeps a message with a number from its customer.
                Some(number) => {
                    user_id = user.filter(|u| is_whatsapp_user_id(u)).map(str::to_owned);
                    Some(number)
                }
                None => {
                    identity = IdentityChannel::WhatsAppUser;
                    user
                }
            };
            (
                sender,
                whatsapp.as_deref(),
                text(&p["message"], "id"),
                p["contact"]["profile"]["name"].as_str(),
            )
        }
        (Provider::Meta, Channel::Messenger | Channel::InstagramDm) => {
            let m = &p["messaging"];
            direct = direct_body(m);
            (
                text(&m[if echo { "recipient" } else { "sender" }], "id"),
                direct.as_deref(),
                text(&m["message"], "mid")
                    .or(text(&m["postback"], "mid"))
                    .or(Some(event.external_id.as_str())),
                None,
            )
        }
        (Provider::Mail, Channel::Email) => (
            text(p, "from"),
            text(p, "text"),
            text(p, "message_id").or(Some(event.external_id.as_str())),
            text(p, "name"),
        ),
        (Provider::Netgsm, Channel::Sms) => (
            text(p, "from"),
            text(p, "text"),
            Some(event.external_id.as_str()),
            None,
        ),
        _ => return Err(malformed()),
    };
    Ok(Content {
        sender: sender.ok_or_else(malformed)?.into(),
        identity,
        user_id,
        body: body.unwrap_or_default().into(),
        external_id: id.ok_or_else(malformed)?.into(),
        name: name.map(clean_name).unwrap_or_default(),
    })
}
/// Gives `event` up at once, as the deferral path gives up: its outcome is `abandoned` and
/// `inbox.event.abandoned` names `reason`. For an event that can never be filed, so it is never
/// retried on every sweep.
async fn abandon(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    event: &InboundEvent,
    reason: &str,
) -> Result<&'static str, AppError> {
    let mut payload = json!({ "event_id": event.id, "reason": reason });
    if event.kind == EventKind::Message {
        payload["state"] = json!("message");
    }
    record(
        r,
        ctx,
        "inbox.event.abandoned",
        "inbound_event",
        event.id,
        payload,
    )
    .await?;
    Ok("abandoned")
}
/// `value` when a person can be filed under it as a phone number.
fn a_number(value: Option<&str>) -> Option<&str> {
    value.filter(|v| normalise(IdentityChannel::Phone, v).is_ok())
}
/// The number an earlier stored message of `cap` carried beside the business-scoped user id
/// `user`, when no identity knows the id yet: a customer first met by number, before their id
/// was recorded, is found by it. `None` once the id is known, or when it was never stored beside a
/// number. For an inbound message and the business app's echo alike.
async fn number_beside(
    r: &mut dyn TenantRepos,
    cap: &Capability,
    user: &str,
) -> Result<Option<String>, AppError> {
    let id = normalise(IdentityChannel::WhatsAppUser, user).map_err(|_| malformed())?;
    if r.people()
        .find_by_identity(IdentityChannel::WhatsAppUser, &id)
        .await?
        .is_some()
    {
        return Ok(None);
    }
    r.inbound_events().whatsapp_number(cap.id, &id).await
}
/// The person `content`'s sender is, matched or created: by the sender's identity (the first,
/// which picks the person when the others are someone else's: a merge is suggested, nothing is
/// taken), and for a WhatsApp sender by their business-scoped user id too, so a customer known
/// by both is one person. A sender known only by that id whom no identity names yet is matched
/// by the number an earlier stored message of this number carried with the same id (a customer
/// first met by number, before their id was recorded), and the id is attached to that person.
async fn contact(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    cap: &Capability,
    channel: Channel,
    content: &Content,
) -> Result<Person, AppError> {
    let one = |channel: IdentityChannel, value: &str| people::IdentityInput {
        channel,
        value: value.to_owned(),
        capability_id: Some(cap.id),
    };
    let mut identities = vec![one(content.identity, &content.sender)];
    if let Some(user) = &content.user_id {
        identities.push(one(IdentityChannel::WhatsAppUser, user));
    }
    if content.identity == IdentityChannel::WhatsAppUser
        && let Some(number) = number_beside(r, cap, &content.sender).await?
    {
        identities.insert(0, one(IdentityChannel::Phone, &number));
    }
    Ok(people::match_or_create(
        deps,
        ctx,
        r,
        people::CreateInput {
            display_name: content.name.clone(),
            identities,
            source: Source::Channel(channel),
        },
        Some(0),
    )
    .await?
    .person)
}
async fn conversation(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
    person: PersonId,
) -> Result<Conversation, AppError> {
    r.conversations()
        .upsert_on_inbound(Conversation {
            id: ConversationId::from(deps.ids.uuid()),
            workspace_id: ctx.workspace_id,
            person_id: person,
            capability_id: cap.id,
            kind_key: cap.kind_key.clone(),
            state: ConvState::Ours,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(activity_at(event)),
            last_outbound_at: None,
            created_at: ctx.now,
            updated_at: ctx.now,
        })
        .await
}
pub(crate) async fn journey(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    person: &Person,
) -> Result<Journey, AppError> {
    if let Some(j) = r.journeys().open_for(person.id).await? {
        return Ok(j);
    }
    let latest = r.journeys().latest_for(person.id).await?;
    if let Some(j) = latest.as_ref().filter(|j| j.status == JourneyStatus::Lost) {
        return Ok(j.clone());
    }
    let source = if latest.is_some_and(|j| j.status == JourneyStatus::Won) {
        Source::Repeat
    } else {
        person.first_touch.source.clone()
    };
    let initial = journeys::initial(deps, ctx, person.id, source);
    let j = initial.journey().clone();
    r.journeys().insert_initial(initial).await?;
    Ok(j)
}
async fn apply(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    journey: Journey,
    key: String,
    kind: JourneyEventKind,
) -> Result<(), AppError> {
    apply_from(deps, ctx, r, journey, key, kind, EventSource::System).await
}

/// Applies journey event `kind` keyed `key` to `journey` as `source` reported it, with its
/// effects and the `inbox.event.reported` ledger entry (a call's outcome comes through here).
pub(crate) async fn apply_from(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    journey: Journey,
    key: String,
    kind: JourneyEventKind,
    source: EventSource,
) -> Result<(), AppError> {
    let origin = if matches!(source, EventSource::System) {
        "inbound"
    } else {
        "call"
    };
    let j = r
        .journeys()
        .lock(journey.id)
        .await?
        .ok_or_else(|| AppError::not_found("no such journey"))?;
    let event = JourneyEvent {
        id: JourneyEventId::from(deps.ids.uuid()),
        workspace_id: ctx.workspace_id,
        journey_id: j.id,
        source,
        idempotency_key: key,
        kind,
        reason_label: None,
        at: ctx.now,
    };
    let policy = ReducePolicy {
        unreachable_threshold: r
            .workspace_policy()
            .get()
            .await?
            .inbox
            .unreachable_threshold,
    };
    let transition = reduce(&j, &event, &policy)
        .map_err(|_| AppError::conflict("inbound journey transition refused"))?;
    let effects = transition.effects().to_vec();
    let kind = event.kind.clone();
    r.journeys()
        .apply_transition(j.id, transition, event)
        .await?;
    journeys::apply_effects(r, &j, &effects).await?;
    crate::usecases::outreach::hooks::on_journey_event(r, ctx, j.id, &kind).await?;
    record(
        r,
        ctx,
        "inbox.event.reported",
        "journey",
        j.id,
        json!({ "source": origin }),
    )
    .await
}
#[allow(clippy::too_many_arguments)]
async fn message(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
    channel: Channel,
    sender_name: Option<&str>,
    scheduled: &mut Option<ConversationId>,
) -> Result<&'static str, AppError> {
    let key = format!("inbound:{}", event.id);
    if r.journeys().event_by_key(&key).await?.is_some() {
        return Ok("duplicate");
    }
    // A WhatsApp `system` message (a customer's number or user id changed) is no customer's
    // text: it is settled here, and the change it names is not followed yet.
    if event.provider == Provider::Meta
        && channel == Channel::WhatsApp
        && text(&event.payload["message"], "type") == Some("system")
    {
        return Ok("system_message");
    }
    // A WhatsApp message without a number whose sender cannot be read (no user id, or one of a
    // shape not known) can never be filed: it is given up at once, as the deferral path gives
    // up, never retried on every sweep.
    if event.provider == Provider::Meta
        && channel == Channel::WhatsApp
        && text(&event.payload["message"], "from").is_none()
        && !text(&event.payload["message"], "from_user_id")
            .or(text(&event.payload["contact"], "user_id"))
            .is_some_and(is_whatsapp_user_id)
    {
        return abandon(r, ctx, event, "unreadable_whatsapp_sender").await;
    }
    let mut content = decode(event, channel, false)?;
    if content.name.is_empty()
        && let Some(name) = sender_name
    {
        content.name = name.to_owned();
    }
    super::erasure::check_identity(
        r,
        content.identity,
        &identity_key(cap, content.identity, &content.sender)?,
    )
    .await?;
    // Check message identity before reopening or fencing: replay has no domain effects.
    if r.messages()
        .find_by_external_id(cap.id, &content.external_id)
        .await?
        .is_some()
    {
        return Ok("duplicate");
    }
    let person = contact(deps, ctx, r, cap, channel, &content).await?;
    // A customer message we sat on (consumed long after we received it: a retry that waited, a
    // fix deployed for its shape) and older than the newest this conversation already has is
    // filed in its place and changes nothing else: not the state, a snooze, the revision, the
    // executor, a journey or an outreach sequence. An ordinary delivery out of order, received
    // just now, is a message like any other.
    let at = activity_at(event);
    let sat_on = ctx.now - event.received_at > crate::ports::reply_model::RECONCILE_MAX_AGE;
    let earlier = r
        .conversations()
        .find(person.id, cap.id)
        .await?
        .filter(|c| sat_on && c.last_inbound_at.is_some_and(|last| at < last));
    let late = earlier.is_some();
    let conv = match earlier {
        Some(conv) => conv,
        None => conversation(deps, ctx, r, event, cap, person.id).await?,
    };
    let inserted = r
        .messages()
        .insert_if_new(Message {
            id: MessageId::from(deps.ids.uuid()),
            workspace_id: ctx.workspace_id,
            conversation_id: conv.id,
            direction: Direction::Inbound,
            author: Author::Customer,
            body: content.body,
            external_id: Some(content.external_id),
            status: MsgStatus::Received,
            cost_minor: None,
            at,
        })
        .await?;
    let Some(message_id) = inserted else {
        return Ok("duplicate");
    };
    let normalized = identity_key(cap, content.identity, &content.sender)?;
    let sender = r
        .identities()
        .list(person.id)
        .await?
        .into_iter()
        .find(|identity| {
            identity.channel == content.identity && identity.value_normalized == normalized
        })
        .ok_or_else(|| AppError::internal("matched inbound identity missing"))?;
    r.messages()
        .record_inbound_sender(message_id, sender.id)
        .await?;
    // The email's files, stored when it was polled, are the message's and the person's.
    if channel == Channel::Email {
        r.mail_files()
            .link_event_to_message(cap.id, &event.external_id, message_id, person.id)
            .await?;
    }
    // The files a chat message carries (a WhatsApp file by its media id, an Instagram or
    // Messenger attachment by its event's address) are recorded to be fetched by the media job
    // (`media`): never fetched here, so the message is never held up by its file.
    if event.provider == Provider::Meta
        && matches!(
            channel,
            Channel::WhatsApp | Channel::Messenger | Channel::InstagramDm
        )
    {
        let files = super::media::event_files(&event.payload);
        super::media::record(
            deps,
            r,
            cap.id,
            message_id,
            MediaDirection::Inbound,
            files,
            ctx.now,
        )
        .await?;
    }
    if late {
        return Ok("consumed_late");
    }
    r.conversations().lock_for_person(person.id).await?;
    let j = journey(deps, ctx, r, &person).await?;
    if j.status == JourneyStatus::Lost {
        r.conversations()
            .update_executor(conv.id, Executor::Human { user_id: None })
            .await?;
    }
    apply(deps, ctx, r, j, key, JourneyEventKind::MessageReceived).await?;
    // A reply to an outreach email stops the person's sequence (spec
    // 2026-10-30-leads-pool-outreach-design.md §3.14); the conversation is ours as for any
    // inbound, so the agent answers.
    let in_reply_to = (channel == Channel::Email)
        .then(|| text(&event.payload, "in_reply_to"))
        .flatten();
    crate::usecases::outreach::hooks::on_inbound(
        r,
        ctx,
        person.id,
        in_reply_to,
        activity_at(event),
    )
    .await?;
    // A customer's message may be answered automatically (`autoreply`), scheduled once this
    // transaction commits; shared history, the business app's own messages and other echoes
    // never get here.
    *scheduled = Some(conv.id);
    Ok("consumed")
}
async fn outbound(
    r: &mut dyn TenantRepos,
    cap: &Capability,
    external: &str,
) -> Result<Option<Message>, AppError> {
    Ok(r.messages()
        .find_by_external_id(cap.id, external)
        .await?
        .filter(|m| m.direction == Direction::Outbound))
}
fn sender_key(cap: &Capability, channel: Channel, sender: &str) -> Result<String, AppError> {
    identity_key(cap, channel.identity_channel(), sender)
}
/// The stored key of `sender` as an identity of kind `identity` on `cap`: normalised, and an
/// account-scoped id scoped to the capability's account.
fn identity_key(
    cap: &Capability,
    identity: IdentityChannel,
    sender: &str,
) -> Result<String, AppError> {
    let normalized = normalise(identity, sender).map_err(|_| malformed())?;
    if identity.is_shared() {
        return Ok(normalized);
    }
    Ok(scope_opaque(
        cap.external_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or_else(malformed)?,
        &normalized,
    ))
}
async fn echo(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
    channel: Channel,
) -> Result<&'static str, AppError> {
    let content = decode(event, channel, true)?;
    if outbound(r, cap, &content.external_id).await?.is_some() {
        return Ok("duplicate");
    }
    // A private reply to a comment is sent from the comment's conversation, on the surface
    // capability of the same account: its echo is ours, never an orphan to defer.
    if let Some(surface) = super::public::surface_capability(r, cap).await?
        && surface.id != cap.id
        && outbound(r, &surface, &content.external_id).await?.is_some()
    {
        return Ok("duplicate");
    }
    let identity = sender_key(cap, channel, &content.sender)?;
    // An echo cannot establish an inbound reply window. Keep orphan echoes for a later consumer.
    let Some(person) = r
        .people()
        .find_by_identity(channel.identity_channel(), &identity)
        .await?
    else {
        return Ok("deferred");
    };
    let Some(conv) = r.conversations().find(person.id, cap.id).await? else {
        return Ok("deferred");
    };
    // Bound to a send of Jeeta's by what was sent: its text, never the marker a link preview or
    // another attachment the provider adds to the echo gives the stored body. Such an echo is
    // the send itself: its message keeps its own text and no file is recorded for it.
    let sent_text = text(&event.payload["messaging"]["message"], "text")
        .map(str::to_owned)
        .unwrap_or_else(|| content.body.clone());
    let candidates = r
        .messages()
        .echo_candidates(conv.id, &sent_text, event.received_at, false)
        .await?;
    match candidates.as_slice() {
        [sent] => {
            // Only bind the provider id. Receipt finalization owns status/cost/outbox transitions.
            r.messages()
                .set_status(
                    sent.id,
                    sent.status.clone(),
                    Some(content.external_id),
                    sent.cost_minor,
                )
                .await?;
            return Ok("consumed");
        }
        [] => {}
        _ => return Ok("deferred"),
    }
    let inserted = r
        .messages()
        .insert_if_new(Message {
            id: MessageId::from(deps.ids.uuid()),
            workspace_id: ctx.workspace_id,
            conversation_id: conv.id,
            direction: Direction::Outbound,
            author: Author::System,
            body: content.body,
            external_id: Some(content.external_id),
            status: MsgStatus::Sent,
            cost_minor: None,
            at: activity_at(event),
        })
        .await?;
    // What the business sent from the Instagram or Messenger app: its files, fetched by the media
    // job from the addresses the echo names.
    if let Some(message_id) = inserted {
        let files = super::media::event_files(&event.payload);
        super::media::record(
            deps,
            r,
            cap.id,
            message_id,
            MediaDirection::Outbound,
            files,
            ctx.now,
        )
        .await?;
    }
    Ok("consumed")
}
async fn status(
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
async fn call(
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
    let mut sender = text(&event.payload, "customer_num").map(str::to_owned);
    let mut answered = false;
    for sibling in r
        .inbound_events()
        .call_events(id, event.received_at)
        .await?
    {
        answered |= text(&sibling.payload, "scenario") == Some("answer");
        if sender.is_none() {
            sender = text(&sibling.payload, "customer_num").map(str::to_owned);
        }
    }
    let content = Content {
        sender: sender.ok_or_else(malformed)?,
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

/// The call session a NetGSM call event belongs to (by the `crm_id` the PBX was given when the
/// call was placed, else by the PBX's call id it learned from an earlier event), brought up to
/// date: answered, hung up (the PBX's status word as the cause), or, from a call record, ended
/// with its duration and recording and charged ([`crate::usecases::calls::charge`]). `None` for a
/// call Jeeta did not place.
async fn follow_session(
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
    let Some(mut session) = (match by_crm {
        Some(s) => Some(s),
        None => r.calls().lock_by_pbx_id(unique_id).await?,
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
    let step = match scenario {
        "answer" => jt_calls::reduce(&mut session, &jt_calls::BridgeEvent::Answered, at, &policy),
        "hangup" | "cdr" => {
            let cause = text(&event.payload, "status")
                .unwrap_or("normal")
                .to_owned();
            if scenario == "cdr" && session.answered_at.is_none() && duration.is_some_and(|d| d > 0)
            {
                // The call record says it was talked through: answered that long before its end.
                let talked = time::Duration::seconds(i64::from(duration.unwrap_or(0)));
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

/// Correlation requires the exact persisted Message-ID and capability. Never match text, an
/// arbitrary UUID, or a different mailbox's evidence. Claim + result commit together.
async fn mail_evidence(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let Some(mid) = text(&event.payload, "message_id") else {
        return Ok("deferred");
    };
    let Some(id) = mid
        .strip_prefix('<')
        .and_then(|s| s.split_once('@'))
        .and_then(|(id, _)| uuid::Uuid::parse_str(id).ok())
    else {
        return Ok("deferred");
    };
    let Some(row) = r.outbox().get(id).await? else {
        return Ok("deferred");
    };
    if row.capability_id != cap.id || row.intent["mail"]["message_id"].as_str() != Some(mid) {
        return Ok("deferred");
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
    super::replies::record_result_in(deps, ctx, r, id, result, true).await?;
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

async fn consent_event(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let p = &event.payload;
    let (channel, recipient, kind, source) = match event.provider {
        Provider::Netgsm if matches!(cap.kind_key.as_str(), "sms_line" | "netgsm_pbx") => {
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

// ---------------------------------------------------------------------------------------------
// A WhatsApp number onboarded beside the WhatsApp Business app
// ---------------------------------------------------------------------------------------------

/// The person a WhatsApp Business app's item is about (its customer's number `number`), matched
/// or created as a live message's sender is, under `source`; the erased are refused as for any
/// inbound item.
async fn app_person(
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
async fn app_person_by(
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
    super::erasure::check_identity(r, own, &identity_key(cap, own, value)?).await?;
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
async fn quiet_conversation(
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
fn same_number(a: &str, b: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (a, b) = (digits(a), digits(b));
    !a.is_empty() && a == b
}

/// The text of a WhatsApp item (`text.body`, else a media item's caption); empty for anything
/// else (a media placeholder of the history among them: the inbox keeps no media).
fn whatsapp_text(item: &Value) -> String {
    item["text"]["body"]
        .as_str()
        .or_else(|| {
            item["type"]
                .as_str()
                .and_then(|kind| item[kind]["caption"].as_str())
        })
        .unwrap_or_default()
        .to_owned()
}

/// A message of a WhatsApp Business app's shared history (`EventKind::History`,
/// `{history_message, thread, business_number}`): filed in the person's conversation at its own
/// time, from the customer, or from the business (`business_app`) when the business sent it.
/// The past is owed nothing: a conversation it creates is open with no inbound activity, no
/// journey event is written, no window opens. A message already filed (its `wamid`, by a live
/// webhook or an earlier delivery) is not filed again. A chunk's progress and a refusal to share
/// are recorded (`inbox.whatsapp_history`), the refusal under its code.
async fn history(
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
            body: whatsapp_text(m),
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
async fn app_echo(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
) -> Result<&'static str, AppError> {
    let e = &event.payload["echo"];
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
    let body = whatsapp_body(e).unwrap_or_default();
    let source = Source::Channel(Channel::WhatsApp);
    let person = app_person_by(deps, ctx, r, cap, &customer, "", source).await?;
    let conv = quiet_conversation(deps, ctx, r, cap, person.id).await?;
    let at = activity_at(event);
    let inserted = r
        .messages()
        .insert_if_new(Message {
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
        })
        .await?;
    let Some(message_id) = inserted else {
        return Ok("duplicate");
    };
    // The file the business sent from the app, fetched by the media job by its media id.
    let files = super::media::event_files(&event.payload);
    super::media::record(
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
    Ok("consumed")
}

/// How many of a conversation's latest messages [`settle_answered`] looks through.
const ANSWERED_SCAN: u32 = 50;

/// The customer's messages of conversation `conv` that the business answered from the phone (at
/// or before `answered_at`) and that still wait in `events.pending`, marked processed: the owner
/// replied, so no agent is put to them afterwards (owner decision 2026-11-03: the conversation
/// goes `theirs` and the agent stays out). Each is found by its `wamid`, among the latest
/// [`ANSWERED_SCAN`] messages; one already processed keeps its time.
async fn settle_answered(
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
        if let Some(e) = r
            .inbound_events()
            .find_external(Provider::Meta, wamid)
            .await?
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
async fn app_contact(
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
/// (`super::super::connector::authorization_removed`: left alone when verified since the event).
/// Any other account event is not the inbox's (kept for the agent).
async fn account_update(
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

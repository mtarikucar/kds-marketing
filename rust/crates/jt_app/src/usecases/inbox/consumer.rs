//! Trusted system consumer. Claims, facts and completion share one tenant transaction.
use super::presence::{Around, Writer};
use super::{journeys, people, record};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        CapabilityFilter, TenantRepos,
        inbox::ConsumptionOutcome,
        message_media::{MediaDirection, MediaReason},
    },
    usecases::{
        Deps,
        connector::{adapter_public, open_credential},
        jobs::JobReport,
        modules,
    },
};
use jt_capability::{Capability, StoredStatus};
use jt_connector::{EventKind, InboundEvent, InboundEventId, NETGSM_PBX_KINDS, Provider};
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
    // What the inbox took and owes nobody a reply (a delivery status, an echo, a comment, a lead,
    // a call) is handled: it leaves `events.pending` and `work.pending`'s `inbound_events`
    // (before this, every status the inbox had filed stayed there as if no one had). A person's
    // message stays until it is answered; a deferred event comes back, so it stays too.
    let settled = async {
        let mut r = deps.uow.tenant(ws).await?;
        r.inbound_events().settle_consumed(CONSUMER).await?;
        r.commit().await
    }
    .await;
    if let Err(e) = settled {
        warn(ws, None, &e);
        report.failed += 1;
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
    let mut gone = Vec::new();
    let outcome = match route(
        deps,
        &ctx,
        r.as_mut(),
        event,
        lead.as_ref(),
        name.as_deref(),
        subject.as_ref(),
        &mut scheduled,
        &mut gone,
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
    // An email dropped because its sender (or whom the business wrote to) was erased keeps no
    // file (spec 2026-10-30-leads-pool-outreach-design.md §3.15): the rows lose their names in
    // this transaction; the bytes go with the store's daily sweep of files no record keeps.
    if outcome == "erased_identity_drop"
        && event.provider == Provider::Mail
        && matches!(event.kind, EventKind::Message | EventKind::Status)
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
    // The files of a message deleted after it was stored go once that is committed (best effort:
    // the store's daily sweep deletes a file no row keeps).
    for file in gone {
        if deps.files.delete(event.workspace_id, file).await.is_err() {
            tracing::warn!(job="inbox_consume",workspace_id=%event.workspace_id,event_id=%event.id,code="unsent_file_delete_failed","inbound consumption failed");
        }
    }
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
    gone: &mut Vec<jt_studio::FileId>,
) -> Result<&'static str, AppError> {
    // The TikTok posting app's webhooks are about the account and its posts, never a
    // conversation: the intake takes their effect (`webhook::receive_tiktok`); here they are done
    // with, never deferred. A TikTok direct message read back from TikTok (`super::tiktok`) is
    // filed as any channel's.
    if event.provider == Provider::Tiktok && !super::tiktok::is_dm(&event.payload) {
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
    // A message deleted before it was filed (its event masked, `InboundEventRepo::mask_unsent`)
    // is never filed.
    if event.payload["unsent"] == true {
        return Ok("unsent");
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
                return app_echo(deps, ctx, r, event, &cap, gone).await;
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
                    | (Provider::Tiktok, Channel::TiktokDm)
                    | (Provider::Telegram, Channel::Telegram)
            ) =>
        {
            message(deps, ctx, r, event, &cap, channel, sender_name, scheduled).await
        }
        EventKind::MessageEcho
            if matches!(
                (event.provider, channel),
                (Provider::Meta, Channel::Messenger | Channel::InstagramDm)
                    | (Provider::Tiktok, Channel::TiktokDm)
            ) =>
        {
            echo(deps, ctx, r, event, &cap, channel, gone).await
        }
        EventKind::Status
            if event.provider == Provider::Meta
                && matches!(
                    channel,
                    Channel::WhatsApp | Channel::Messenger | Channel::InstagramDm
                ) =>
        {
            if event.payload["messaging"]["message"]["is_deleted"] == true {
                return unsent(ctx, r, event, &cap, gone).await;
            }
            status(r, event, &cap).await
        }
        EventKind::CallEvent
            if matches!(event.provider, Provider::Netgsm | Provider::Verimor)
                && channel == Channel::Phone =>
        {
            call(deps, ctx, r, event, &cap).await
        }
        // Voice-message and auto-call reports: read, ledgered, no journey effect (V0-T3).
        EventKind::Status if event.provider == Provider::Netgsm && channel == Channel::Phone => {
            netgsm_report(ctx, r, event).await
        }
        _ => Ok("deferred"),
    }
}
/// The single live capability of the kinds a NetGSM event belongs to (`sms_line` for an SMS, a PBX
/// for a call event or a voice report), or, of several, the one line the event names.
async fn netgsm_capability_now(
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
) -> Result<Option<jt_capability::CapabilityId>, AppError> {
    if event.provider != Provider::Netgsm {
        return Ok(None);
    }
    let kinds: &[&'static str] = match event.kind {
        EventKind::Message | EventKind::Consent => &["sms_line"],
        EventKind::CallEvent | EventKind::Status => NETGSM_PBX_KINDS,
        _ => return Ok(None),
    };
    let live = crate::usecases::webhook::live_of(r, kinds).await?;
    Ok(crate::usecases::calls::line::line_told(
        &live,
        &event.payload,
    ))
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
/// The first line of a message that shares an Instagram story in the chat (`ig_story`: the
/// business sharing one of its own stories from the Instagram app, or a customer sharing one),
/// its text after it. Like a story mention, its media is never kept (Meta lets no one store a
/// story's): the panel reads it when a person asks (`story`), the automatic replies' model in
/// memory for one answer.
pub(crate) const SHARED_STORY_MARKER: &str = "[shared story]";
/// The first line of a message sharing a post (`[shared post: title]` with its title); the page
/// it links to on the next line when its address is one ([`page_link`]), then the person's text.
pub(crate) const SHARED_POST_MARKER: &str = "[shared post";
/// The first line of a message sharing a reel (`[reel: title]` with its title); the page it
/// links to on the next line when its address is one ([`page_link`]), then the person's text.
pub(crate) const REEL_MARKER: &str = "[reel";
/// The first line of a Messenger message sharing a link, `[link: title]`.
pub(crate) const LINK_MARKER: &str = "[link";
/// The first line of a message whose content cannot be read here: a view-once photo or video, a
/// message the provider says it does not support, a type no one knows.
pub(crate) const UNSUPPORTED_MARKER: &str = "[unsupported]";
/// The first line of a WhatsApp message sharing a place (`[location: name]` with the place's
/// name, else `[location]`): its address on the next line when it has one, then its coordinates
/// on a line of their own as `<latitude>, <longitude>`.
pub(crate) const LOCATION_MARKER: &str = "[location";
/// The first line of a WhatsApp message sharing contact cards (`[contact: name]`, the first
/// card's name): one line per card after it, its name, numbers and email ([`MAX_CONTACTS`]).
pub(crate) const CONTACT_MARKER: &str = "[contact";
/// The first line of a WhatsApp reaction, `[reaction: <emoji>]`: alone, the message it answers
/// named only in its event (`reaction.message_id`).
pub(crate) const REACTION_MARKER: &str = "[reaction";
/// The first line of an order sent from a WhatsApp catalog: the customer's own text on the second
/// line (empty when they wrote none and items follow), then one line per item
/// (`<quantity> x <product id> <price> <currency>`, [`MAX_ORDER_ITEMS`]).
pub(crate) const ORDER_MARKER: &str = "[order]";
/// The first line of the answers to a WhatsApp form (a Flow's `nfm_reply`): the form's own label
/// on the second line (empty when it has none and answers follow), then one `field: answer` line
/// per answer ([`MAX_FORM_ANSWERS`]).
pub(crate) const FORM_REPLY_MARKER: &str = "[form reply]";
/// The whole body of a message its sender deleted after it was stored (a customer who unsent it
/// on Instagram or Messenger, the business deleting it from the WhatsApp Business app): nothing of
/// what it said is kept.
pub(crate) const DELETED_MARKER: &str = "[deleted]";
/// The first line of an email too large to be read whole (over the mail adapter's bound on a
/// message): the text that could be read from its first bytes follows on the next lines, when
/// there is any; none of its files was kept.
pub(crate) const EMAIL_TOO_LARGE_MARKER: &str = "[email too large]";

/// The most contact cards one message lists; the rest are counted.
pub(crate) const MAX_CONTACTS: usize = 5;
/// The most numbers, and emails, listed for one contact card.
const MAX_CONTACT_FIELDS: usize = 3;
/// The most items one order lists; the rest are counted.
pub(crate) const MAX_ORDER_ITEMS: usize = 20;
/// The most answers one form reply lists.
pub(crate) const MAX_FORM_ANSWERS: usize = 20;
/// The longest field name of a form answer kept, in characters.
const MAX_FORM_KEY: usize = 60;
/// The longest emoji of a reaction kept, in characters.
const MAX_EMOJI: usize = 16;

/// `text` as one line: every space, tab or line end a single space, any other control character
/// gone, trimmed, at most `max` characters.
fn one_line(text: &str, max: usize) -> String {
    let line: String = text
        .chars()
        .filter_map(|c| {
            if c.is_whitespace() {
                Some(' ')
            } else if c.is_control() {
                None
            } else {
                Some(c)
            }
        })
        .collect();
    let line: String = line.trim().chars().take(max).collect();
    line.trim_end().to_owned()
}

/// The most digits on either side of a number's decimal point a payload's number may have.
const MAX_NUMBER_DIGITS: usize = 15;

/// A number a payload gives as a JSON number or a string of one, as given (a string trimmed),
/// when it is a plain decimal: an optional sign, 1 to [`MAX_NUMBER_DIGITS`] digits, and
/// optionally a point and 1 to [`MAX_NUMBER_DIGITS`] more (so at most a few dozen characters).
/// Anything else (an exponent, a long run of digits, any other character) is dropped.
fn number_as_given(v: &Value) -> Option<String> {
    let given = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_owned(),
        _ => return None,
    };
    let unsigned = given.strip_prefix(['-', '+']).unwrap_or(&given);
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    let digits = |part: &str| {
        (1..=MAX_NUMBER_DIGITS).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
    };
    (digits(whole) && fraction.is_none_or(digits)).then_some(given)
}

/// A WhatsApp `location` object as stored (see [`LOCATION_MARKER`]): the coordinates only when
/// both read as numbers within their ranges; no address is built from them here.
pub(crate) fn location_body(l: &Value) -> String {
    let mut lines = vec![titled(LOCATION_MARKER, text(l, "name"))];
    if let Some(address) = text(l, "address").map(|a| one_line(a, MAX_SENDER_NAME)) {
        lines.push(address);
    }
    let within = |v: &Option<String>, max: f64| {
        v.as_deref()
            .and_then(|v| v.parse::<f64>().ok())
            .is_some_and(|v| v.abs() <= max)
    };
    let (lat, lng) = (
        number_as_given(&l["latitude"]),
        number_as_given(&l["longitude"]),
    );
    if within(&lat, 90.0)
        && within(&lng, 180.0)
        && let (Some(lat), Some(lng)) = (lat, lng)
    {
        lines.push(format!("{lat}, {lng}"));
    }
    lines.retain(|l| !l.is_empty());
    lines.join("\n")
}

/// A contact card's name: its `formatted_name`, else its first and last names.
fn contact_name(c: &Value) -> Option<String> {
    let name = &c["name"];
    let full = text(name, "formatted_name")
        .map(str::to_owned)
        .or_else(|| {
            let parts: Vec<&str> = ["first_name", "last_name"]
                .iter()
                .filter_map(|k| text(name, k))
                .collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        })?;
    Some(one_line(&full, MAX_SENDER_NAME)).filter(|n| !n.is_empty())
}

/// WhatsApp `contacts` cards as stored (see [`CONTACT_MARKER`]): each card's line names it, then
/// its numbers (`phone`, else `wa_id`) and its emails, at most [`MAX_CONTACT_FIELDS`] of each; past
/// [`MAX_CONTACTS`] cards, how many more there are.
pub(crate) fn contacts_body(cards: &[Value]) -> String {
    let mut lines = vec![titled(
        CONTACT_MARKER,
        cards.first().and_then(contact_name).as_deref(),
    )];
    for card in cards.iter().take(MAX_CONTACTS) {
        let mut fields: Vec<String> = card["phones"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| text(p, "phone").or(text(p, "wa_id")))
            .map(|p| one_line(p, 40))
            .take(MAX_CONTACT_FIELDS)
            .collect();
        fields.extend(
            card["emails"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| text(e, "email"))
                .map(|e| one_line(e, MAX_SENDER_NAME))
                .take(MAX_CONTACT_FIELDS),
        );
        fields.retain(|f| !f.is_empty());
        let line = match (contact_name(card), fields.is_empty()) {
            (Some(name), true) => name,
            (Some(name), false) => format!("{name}: {}", fields.join(", ")),
            (None, false) => fields.join(", "),
            (None, true) => continue,
        };
        lines.push(line);
    }
    if cards.len() > MAX_CONTACTS {
        lines.push(format!("+{} more", cards.len() - MAX_CONTACTS));
    }
    lines.join("\n")
}

/// A WhatsApp `order` as stored (see [`ORDER_MARKER`]): the customer's text, then each item as
/// `<quantity> x <product id> <price> <currency>`, past [`MAX_ORDER_ITEMS`] how many more.
fn order_body(o: &Value) -> String {
    let note = text(o, "text")
        .map(|t| one_line(t, MAX_ORDER_TEXT))
        .unwrap_or_default();
    let all = o["product_items"].as_array().map_or(&[][..], Vec::as_slice);
    let mut items: Vec<String> = all
        .iter()
        .take(MAX_ORDER_ITEMS)
        .filter_map(|item| {
            let id = one_line(text(item, "product_retailer_id")?, 100);
            let quantity = number_as_given(&item["quantity"]).unwrap_or_else(|| "1".into());
            let mut line = format!("{quantity} x {id}");
            if let Some(price) = number_as_given(&item["item_price"]) {
                line.push(' ');
                line.push_str(&price);
                if let Some(currency) = text(item, "currency").map(|c| one_line(c, 8)) {
                    line.push(' ');
                    line.push_str(&currency);
                }
            }
            Some(line)
        })
        .collect();
    if all.len() > MAX_ORDER_ITEMS {
        items.push(format!("+{} more", all.len() - MAX_ORDER_ITEMS));
    }
    match (note.is_empty(), items.is_empty()) {
        (true, true) => ORDER_MARKER.to_owned(),
        (false, true) => format!("{ORDER_MARKER}\n{note}"),
        _ => format!("{ORDER_MARKER}\n{note}\n{}", items.join("\n")),
    }
}

/// The longest text of an order kept, in characters.
const MAX_ORDER_TEXT: usize = 1_000;

/// Whether a form field named `key` may hold a secret a form passes around (a Flow's
/// `flow_token`, any other token, a password): never stored.
fn secret_field(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["token", "secret", "password", "passwd"]
        .iter()
        .any(|word| key.contains(word))
}

/// A WhatsApp form's answers (`interactive.nfm_reply`) as stored (see [`FORM_REPLY_MARKER`]): its
/// `body`, then each answer of `response_json` when it parses as a flat object, `field: answer`,
/// by field name: a text, a number or a yes/no; a nested value, an empty one and a secret's field
/// ([`secret_field`]) are left out; at most [`MAX_FORM_ANSWERS`].
fn form_reply_body(reply: &Value) -> String {
    let label = text(reply, "body")
        .map(|b| one_line(b, MAX_SENDER_NAME))
        .unwrap_or_default();
    let parsed: Option<serde_json::Map<String, Value>> = reply["response_json"]
        .as_str()
        .and_then(|raw| serde_json::from_str(raw).ok());
    let answers: Vec<String> = parsed
        .into_iter()
        .flatten()
        .filter(|(key, _)| !secret_field(key))
        .filter_map(|(key, value)| {
            let value = match value {
                Value::String(s) => one_line(&s, MAX_SENDER_NAME),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return None,
            };
            let key = one_line(&key, MAX_FORM_KEY);
            (!key.is_empty() && !value.is_empty()).then(|| format!("{key}: {value}"))
        })
        .take(MAX_FORM_ANSWERS)
        .collect();
    match (label.is_empty(), answers.is_empty()) {
        (true, true) => FORM_REPLY_MARKER.to_owned(),
        (false, true) => format!("{FORM_REPLY_MARKER}\n{label}"),
        _ => format!("{FORM_REPLY_MARKER}\n{label}\n{}", answers.join("\n")),
    }
}

/// The emoji of a WhatsApp `reaction`, cleaned; `None` when it has none (the reaction was taken
/// back).
fn reaction_emoji(m: &Value) -> Option<String> {
    text(&m["reaction"], "emoji")
        .map(|e| one_line(e, MAX_EMOJI))
        .filter(|e| !e.is_empty())
}

/// Whether WhatsApp message object `m` is a reaction taken back: a `reaction` with no emoji. It
/// stores nothing.
pub(crate) fn reaction_removed(m: &Value) -> bool {
    m["type"] == "reaction" && reaction_emoji(m).is_none()
}

/// `marker`, then `text` (trimmed) on the next line when there is any.
pub(crate) fn with_text(marker: &str, text: Option<&str>) -> String {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => format!("{marker}\n{text}"),
        None => marker.to_owned(),
    }
}

/// `[prefix: title]` with `title` cleaned to one line ([`clean_name`]), or `[prefix]` without
/// one.
pub(crate) fn titled(prefix: &str, title: Option<&str>) -> String {
    match title.map(clean_name).filter(|t| !t.is_empty()) {
        Some(title) => format!("{prefix}: {title}]"),
        None => format!("{prefix}]"),
    }
}

/// The WhatsApp message types that are no content of their own and store no message: a
/// notice that the customer's number or id changed (`system`), what the WhatsApp Business app
/// says of an earlier message (`revoke`, `edit`: `app_echo` applies them to it), and a shared
/// history's place for a file sent after it (`media_placeholder`: the file's own webhook fills
/// it in, `history_media`).
const NOT_CONTENT: [&str; 4] = ["system", "revoke", "edit", "media_placeholder"];

/// The text a WhatsApp message object `m` of a person (a customer's `message`, the business
/// app's `echo`, a shared history's message, an edit's new content) is stored with: a text's
/// body, a button's or a list item's title; for a file its marker ([`IMAGE_MARKER`],
/// [`DOCUMENT_MARKER`], [`AUDIO_MARKER`], [`VIDEO_MARKER`], [`STICKER_MARKER`]) and its caption; a
/// place ([`LOCATION_MARKER`]), contact cards ([`CONTACT_MARKER`]), a reaction
/// ([`REACTION_MARKER`]), an order ([`ORDER_MARKER`]) or a form's answers
/// ([`FORM_REPLY_MARKER`]) as their markers describe; [`UNSUPPORTED_MARKER`] for a message the
/// provider does not support and any other type. `None` for a message with no type, a reaction
/// taken back, and the types that are no content ([`NOT_CONTENT`]). Every text taken from the
/// payload is one line, without control characters, of a bounded length.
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
    if NOT_CONTENT.contains(&kind) {
        return None;
    }
    let marker = match kind {
        "image" => IMAGE_MARKER.to_owned(),
        "video" => VIDEO_MARKER.to_owned(),
        "audio" => AUDIO_MARKER.to_owned(),
        "sticker" => STICKER_MARKER.to_owned(),
        "document" => titled(DOCUMENT_MARKER, text(&m["document"], "filename")),
        "location" => return Some(location_body(&m["location"])),
        "contacts" => {
            let cards = m["contacts"].as_array().map_or(&[][..], Vec::as_slice);
            return Some(contacts_body(cards));
        }
        "reaction" => return reaction_emoji(m).map(|e| format!("{REACTION_MARKER}: {e}]")),
        "order" => return Some(order_body(&m["order"])),
        "interactive" if m["interactive"]["nfm_reply"].is_object() => {
            return Some(form_reply_body(&m["interactive"]["nfm_reply"]));
        }
        _ => return Some(UNSUPPORTED_MARKER.to_owned()),
    };
    Some(with_text(&marker, text(&m[kind], "caption")))
}

/// The marker of an Instagram or Messenger attachment `a` (see the markers above): a photo, a
/// sticker (typed `sticker`, or an image with a `sticker_id`), a video, an audio, a file, a shared
/// post or reel with its title, a story mention, a shared story (`ig_story`), a link with its
/// title; anything else (a template, a view-once message, a link without a title, a type not
/// known) is unsupported.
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
        "ig_story" => SHARED_STORY_MARKER.to_owned(),
        "fallback" if title.is_some() => titled(LINK_MARKER, title),
        _ => UNSUPPORTED_MARKER.to_owned(),
    }
}

/// The hosts a shared post's or reel's page address may be on to be kept ([`page_link`]).
pub(crate) const PAGE_LINK_HOSTS: [&str; 5] = [
    "instagram.com",
    "www.instagram.com",
    "facebook.com",
    "www.facebook.com",
    "fb.watch",
];
/// The longest page address kept, in bytes.
pub(crate) const MAX_PAGE_LINK: usize = 200;

/// The page `address` names, as a message keeps it on the line after a shared post's or reel's
/// marker: `https://` on one of [`PAGE_LINK_HOSTS`] (no user, password or port), its path of
/// letters, digits and `-._~/%` only, without its query or fragment, at most [`MAX_PAGE_LINK`]
/// bytes; `None` for any other address, which is never kept.
pub(crate) fn page_link(address: &str) -> Option<String> {
    let rest = address.trim().strip_prefix("https://")?;
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let rest = &rest[..end];
    let (host, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, ""),
    };
    let host = host.to_ascii_lowercase();
    if !PAGE_LINK_HOSTS.contains(&host.as_str())
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~/%".contains(&b))
    {
        return None;
    }
    let link = format!("https://{host}{path}");
    (link.len() <= MAX_PAGE_LINK).then_some(link)
}

/// The page a shared post or reel attachment `a` (`share`, `ig_post`, `reel`, `ig_reel`) links
/// to ([`page_link`] of its `payload.url`); `None` for another attachment, and for one whose
/// address is not a page (a media host's: then it is a file).
fn shared_link(a: &Value) -> Option<String> {
    matches!(
        a["type"].as_str(),
        Some("share" | "ig_post" | "reel" | "ig_reel")
    )
    .then(|| page_link(a["payload"]["url"].as_str()?))
    .flatten()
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
        // A shared post or reel keeps the page it links to on the line after its marker, when
        // its address is one ([`page_link`]).
        Some(first) => Some(match shared_link(first) {
            Some(link) => format!("{}\n{link}", attachment_marker(first)),
            None => attachment_marker(first),
        }),
        None if message["reply_to"]["story"].is_object() => Some(STORY_REPLY_MARKER.to_owned()),
        None if message["is_unsupported"] == true => Some(UNSUPPORTED_MARKER.to_owned()),
        None => None,
    };
    match marker {
        Some(marker) => Some(with_text(&marker, plain)),
        None => plain.map(str::to_owned),
    }
}

/// Whether a Meta message's stored event `payload` was masked: because its sender was erased
/// (marked so when it arrived after the erasure, `erased_identity`, `erasure::scrub_inbound`; or
/// masked by the person's erasure itself, `ErasureRepo::scrub` writing the person's id into it,
/// which no Meta webhook payload carries), or because its message was deleted after it was
/// stored (`unsent`, `InboundEventRepo::mask_unsent`). Nothing is read from such an event any
/// more.
pub(crate) fn masked_by_erasure(payload: &Value) -> bool {
    payload["erased_identity"] == true
        || payload.get("person_id").is_some()
        || payload["unsent"] == true
}

/// The text a chat message's stored event `payload` reads as, whatever its channel: an
/// Instagram or Messenger item's ([`direct_body`]), a WhatsApp message's or the business app's
/// echo's ([`whatsapp_body`]), a TikTok direct message's (`super::tiktok::body`), a Telegram
/// message's (`super::telegram::body`). `None` once its sender was erased ([`masked_by_erasure`]),
/// or for an event with no text: never an empty text.
pub(crate) fn event_body(payload: &Value) -> Option<String> {
    if masked_by_erasure(payload) {
        return None;
    }
    let body = if super::tiktok::is_dm(payload) {
        super::tiktok::body(payload)
    } else if super::telegram::is_message(payload) {
        super::telegram::body(payload)
    } else if payload.get("messaging").is_some() {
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
const MARKERS: [&str; 19] = [
    IMAGE_MARKER,
    EMAIL_TOO_LARGE_MARKER,
    AUDIO_MARKER,
    VIDEO_MARKER,
    STICKER_MARKER,
    STORY_MENTION_MARKER,
    STORY_REPLY_MARKER,
    SHARED_STORY_MARKER,
    UNSUPPORTED_MARKER,
    ORDER_MARKER,
    FORM_REPLY_MARKER,
    DELETED_MARKER,
    DOCUMENT_MARKER,
    SHARED_POST_MARKER,
    REEL_MARKER,
    LINK_MARKER,
    LOCATION_MARKER,
    CONTACT_MARKER,
    REACTION_MARKER,
];

/// The titled marker of [`MARKERS`] (`[document`, `[location`, …) the line `first` starts as,
/// whether or not the line ends as one: for a line cut short inside the marker's title.
pub(crate) fn titled_marker_start(first: &str) -> Option<&'static str> {
    MARKERS.into_iter().find(|marker| {
        !marker.ends_with(']')
            && first
                .strip_prefix(marker)
                .is_some_and(|tail| tail.starts_with(": "))
    })
}

/// The marker of [`MARKERS`] the line `first` is, if it is one.
pub(crate) fn marker_of(first: &str) -> Option<&'static str> {
    MARKERS.into_iter().find(|marker| {
        first.strip_prefix(marker).is_some_and(|tail| {
            if marker.ends_with(']') {
                tail.is_empty()
            } else {
                tail == "]" || (tail.starts_with(": ") && tail.ends_with(']'))
            }
        })
    })
}

/// What a person wrote in a stored message `body`, when its first line is one of the [`MARKERS`]:
/// a file's caption, the text with a story reply or a shared post or link (whose titles and names,
/// and a shared post's or reel's page address, are no one's words here); an order's own text (its second line), never its items; a form's
/// answers (from its third line), never the form's label; nothing at all of a place, contact
/// cards, a reaction or a deleted message, which carry no words of the person's own. Any other
/// body is all theirs. What the server reads a person's words for (a price stated, a discount
/// asked, an order's details) reads this, never the marker.
pub(crate) fn written_text(body: &str) -> &str {
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    match marker_of(first) {
        // A shared post's or reel's page address is no one's words (a TikTok post's too).
        Some(SHARED_POST_MARKER | REEL_MARKER) => {
            let (second, after) = rest.split_once('\n').unwrap_or((rest, ""));
            if page_link(second).as_deref() == Some(second)
                || super::tiktok::post_link(second).as_deref() == Some(second)
            {
                after
            } else {
                rest
            }
        }
        None => body,
        Some(ORDER_MARKER) => rest.split_once('\n').map_or(rest, |(note, _)| note),
        Some(FORM_REPLY_MARKER) => rest.split_once('\n').map_or("", |(_, answers)| answers),
        Some(LOCATION_MARKER | CONTACT_MARKER | REACTION_MARKER | DELETED_MARKER) => "",
        Some(_) => rest,
    }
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
        // A TikTok direct message read back from TikTok (`super::tiktok`): its writer, or for
        // the business's own message its reader, by TikTok's id; the customer's display name.
        (Provider::Tiktok, Channel::TiktokDm) => {
            direct = super::tiktok::body(p);
            (
                text(&p[if echo { "recipient" } else { "sender" }], "id"),
                direct.as_deref(),
                text(p, "message_id"),
                text(p, "name"),
            )
        }
        // A Telegram message to the workspace's bot (`super::telegram`): its writer by Telegram's
        // id, their name.
        (Provider::Telegram, Channel::Telegram) => {
            direct = super::telegram::body(p);
            (
                text(&p["sender"], "id"),
                direct.as_deref(),
                Some(event.external_id.as_str()),
                text(p, "name"),
            )
        }
        (Provider::Mail, Channel::Email) => {
            // An email too large to be read whole is filed under its marker, with the text that
            // could be read after it.
            if p["too_large"] == true {
                let read = text(p, "text").unwrap_or_default();
                direct = Some(if read.trim().is_empty() {
                    EMAIL_TOO_LARGE_MARKER.to_owned()
                } else {
                    format!("{EMAIL_TOO_LARGE_MARKER}\n{read}")
                });
            } else {
                direct = text(p, "text").map(str::to_owned);
            }
            (
                text(p, "from"),
                direct.as_deref(),
                text(p, "message_id").or(Some(event.external_id.as_str())),
                text(p, "name"),
            )
        }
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
    // A reaction taken back (no emoji) stores nothing: the reaction it removes stays what it was.
    if event.provider == Provider::Meta
        && channel == Channel::WhatsApp
        && reaction_removed(&event.payload["message"])
    {
        return Ok("reaction_removed");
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
    // A message whose deletion came first is filed deleted: nothing of it is kept, no window
    // opens and nothing is answered.
    let deleted = event.provider == Provider::Meta
        && matches!(channel, Channel::Messenger | Channel::InstagramDm)
        && deletion_seen(r, &content.external_id, DELETED_SUFFIX).await?;
    if deleted {
        content.body = DELETED_MARKER.to_owned();
    }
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
        None if deleted => quiet_conversation(deps, ctx, r, cap, person.id).await?,
        None => conversation(deps, ctx, r, event, cap, person.id).await?,
    };
    let flow_body = (!deleted).then(|| content.body.clone());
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
    // The module graph: a customer's message is an engagement, whichever account it came through.
    if let Some(body) = flow_body {
        crate::usecases::flow::put_builtin(
            r,
            ctx,
            modules::INBOX,
            crate::usecases::flow::kind::ENGAGEMENT,
            &format!("message:{}", message_id),
            &format!("Message: {}", person.display_name),
            &body,
            Some(format!("/inbox/{}", conv.id)),
            json!({
                "type": "message",
                "channel": cap.kind_key,
                "conversation_id": conv.id,
                "message_id": message_id,
                "person_id": person.id,
            }),
            &crate::usecases::flow::Origin::of_person(person.id.0),
        )
        .await?;
    }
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
    if deleted {
        r.inbound_events().mask_unsent(event.id).await?;
        return Ok("unsent");
    }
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
    // A TikTok image or video: found by its event, fetched by the media job through TikTok's
    // download call.
    if event.provider == Provider::Tiktok && channel == Channel::TiktokDm {
        let files = super::tiktok::files(&event.payload);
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
    // A Telegram file: found by its event, fetched by the media job by Telegram's file id.
    if event.provider == Provider::Telegram && channel == Channel::Telegram {
        let files = super::telegram::files(&event.payload);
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
    // Where the customer came from, when the message names it (an ad, a post, a link): kept
    // with the journey, for tracing a sale back to it.
    if let Some(seen) = super::touches::seen_in(event, channel) {
        super::touches::keep(
            deps,
            ctx,
            r,
            j.id,
            Some(conv.id),
            Some(cap),
            &cap.kind_key,
            format!("inbound:{}", event.id),
            at,
            seen,
        )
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
/// The echo of what the business sent on Instagram, Messenger or TikTok (`event`, on `cap`):
/// bound to a send of Jeeta's when it is one (the provider's id, or the receipt of a TikTok send
/// whose answer was lost), else filed as the business's own message (`System`), its files
/// recorded. On Instagram and TikTok, one a person of the business sent from the platform's own
/// app (by the one rule of `presence`: an echo is no proof that a person wrote) that is newer than
/// the customer's last message answers them, as the WhatsApp Business app's echo does
/// ([`app_echo`]): the conversation turns `theirs` (its activity moves, so a planned or running
/// automatic reply is dropped) and the customer's messages it answered leave `events.pending`
/// ([`settle_answered`]). An automation's echo (a marker, an instant answer), a late echo of a
/// send of Jeeta's, and any Messenger echo answer nothing.
async fn echo(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
    channel: Channel,
    gone: &mut Vec<jt_studio::FileId>,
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
    // A TikTok message TikTok says was sent through its API (`origin: API`) may be a send of ours
    // whose answer was lost (`unknown`): its echo is the evidence that settles it, as a receipt
    // would. Any other echo binds only a send whose outcome is known.
    let uncertain = channel == Channel::TiktokDm
        && super::tiktok::is_dm(&event.payload)
        && event.payload["origin"] == "API";
    let candidates = r
        .messages()
        .echo_candidates(conv.id, &sent_text, event.received_at, uncertain)
        .await?;
    // The business unsent it before its echo came: it is deleted as soon as it is filed.
    let deleted = deletion_seen(r, &content.external_id, DELETED_SUFFIX).await?;
    match candidates.as_slice() {
        [sent] => {
            if sent.status == MsgStatus::Unknown {
                let Some(row) = r.outbox().for_message(sent.id).await? else {
                    return Ok("deferred");
                };
                super::replies::record_result_in(
                    deps,
                    ctx,
                    r,
                    row.id,
                    Ok(crate::ports::connectors::SendReceipt {
                        provider_id: content.external_id.clone(),
                        cost_minor: None,
                    }),
                    true,
                )
                .await?;
            } else {
                // Only bind the provider id. Receipt finalization owns status/cost/outbox
                // transitions.
                r.messages()
                    .set_status(
                        sent.id,
                        sent.status.clone(),
                        Some(content.external_id.clone()),
                        sent.cost_minor,
                    )
                    .await?;
            }
            if deleted {
                let bound = r.messages().get(sent.id).await?;
                let kinds = [EventKind::MessageEcho];
                delete_message(ctx, r, bound, &content.external_id, &kinds, gone).await?;
            }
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
            body: if deleted {
                DELETED_MARKER.to_owned()
            } else {
                content.body
            },
            external_id: Some(content.external_id),
            status: MsgStatus::Sent,
            cost_minor: None,
            at: activity_at(event),
        })
        .await?;
    if deleted {
        r.inbound_events().mask_unsent(event.id).await?;
        return Ok("unsent");
    }
    if let Some(message_id) = inserted {
        let at = activity_at(event);
        let around = Around::read(r, &conv, at).await?;
        let filed = around.messages().iter().find(|m| m.id == message_id);
        let writer = filed.and_then(|m| around.writer(m));
        // It went out to the customer like any other answer; a late echo of a send of Jeeta's
        // did so already.
        if let Some(m) = filed.filter(|m| !around.echoes_own_send(m)) {
            let by = match writer {
                Some(Writer::Person) => "person",
                Some(Writer::Automation) => "automatic",
                _ => "business",
            };
            super::replies::put_reply_by(ctx, r, &conv, m, by, None).await?;
        }
        // A person answered from the Instagram or TikTok app (by `presence`'s rule: never an
        // automation's answer, nor a late echo of a send of Jeeta's): the conversation is theirs,
        // as from the phone. A Messenger echo changes nothing, as before.
        if matches!(channel, Channel::InstagramDm | Channel::TiktokDm) {
            super::asked::close_answered(ctx, r, conv.id).await?;
            let answered = conv.state == ConvState::Ours
                && conv.last_inbound_at.is_some_and(|inbound| at >= inbound);
            if answered && writer == Some(Writer::Person) {
                r.conversations()
                    .update_state(conv.id, ConvState::Theirs, Some(at))
                    .await?;
                settle_answered(ctx, r, cap, conv.id, at).await?;
            }
        }
    }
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
/// The key suffix of the event that says an Instagram or Messenger message was deleted by its
/// sender (`<mid>:deleted`, `jt_meta::webhook`).
const DELETED_SUFFIX: &str = ":deleted";
/// The key suffix of the event that says the business deleted a message from the WhatsApp
/// Business app (`<original wamid>:revoked`, `jt_meta::webhook`).
const REVOKED_SUFFIX: &str = ":revoked";

/// Whether the deletion of the message of provider id `external` was already received: its
/// event (`<external><suffix>`, [`DELETED_SUFFIX`] or [`REVOKED_SUFFIX`]) is stored, whether or
/// not it was consumed. A message that arrives after its deletion (Meta retried a delivery that
/// failed on our side, or delivered them out of order) is then filed as deleted.
async fn deletion_seen(
    r: &mut dyn TenantRepos,
    external: &str,
    suffix: &str,
) -> Result<bool, AppError> {
    Ok(r.inbound_events()
        .find_external(Provider::Meta, &format!("{external}{suffix}"))
        .await?
        .is_some())
}

/// An Instagram or Messenger message deleted by its sender after it was sent (Meta's `messages`
/// webhook again for its `mid`, with `message.is_deleted`; `Status`, `<mid>:deleted`): the message
/// stored for that `mid` (on the capability, else on its comments' surface, where a private
/// reply is filed) is deleted here as [`delete_message`] says. Nothing else changes: no window
/// opens, no reply is asked for, the conversation's state and times stay.
async fn unsent(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    event: &InboundEvent,
    cap: &Capability,
    gone: &mut Vec<jt_studio::FileId>,
) -> Result<&'static str, AppError> {
    let Some(mid) = text(&event.payload["messaging"]["message"], "mid") else {
        return Err(malformed());
    };
    let mut found = r.messages().find_by_external_id(cap.id, mid).await?;
    if found.is_none()
        && let Some(surface) = super::public::surface_capability(r, cap).await?
        && surface.id != cap.id
    {
        found = r.messages().find_by_external_id(surface.id, mid).await?;
    }
    delete_message(
        ctx,
        r,
        found,
        mid,
        &[EventKind::Message, EventKind::MessageEcho],
        gone,
    )
    .await
}

/// Deletes message `found` (provider id `external`), when there is one and its person is not
/// erased: its body becomes [`DELETED_MARKER`] whatever it is by now (`MessageRepo::delete_body`:
/// nothing else of it or its conversation changes), its files' rows end `deleted` (`unsent`), their bytes going once
/// the consumer commits (`gone`), and its stored event (found by `external`, when it is of one of
/// the `kinds`; for a message filed from a WhatsApp shared history, its `history:` and
/// `history-media:` events) is masked as an erasure masks one (`InboundEventRepo::mask_unsent`),
/// so nothing it said or carried can be read again; an event not yet filed is then never filed.
/// With no message stored, only the event of `external` is masked, when it is of the `kinds`:
/// nothing is stored.
async fn delete_message(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    found: Option<Message>,
    external: &str,
    kinds: &[EventKind],
    gone: &mut Vec<jt_studio::FileId>,
) -> Result<&'static str, AppError> {
    if let Some(m) = &found {
        let conv = r
            .conversations()
            .get(m.conversation_id)
            .await?
            .ok_or_else(|| AppError::internal("a stored message has no conversation"))?;
        if r.erasure().get(conv.person_id).await?.is_some() {
            return Ok("erased_identity_drop");
        }
        // Whatever its body is by now (a page read may have filled a blank one meanwhile).
        r.messages().delete_body(m.id, DELETED_MARKER).await?;
        gone.extend(
            r.message_media()
                .delete_for_message(m.id, MediaReason::Unsent, ctx.now)
                .await?,
        );
    }
    // The message's own event; and, for a message filed from a WhatsApp Business app's shared
    // history, its history event and its file's (keyed apart from a live message's).
    let mut keys = vec![(external.to_owned(), kinds)];
    if found.is_some() {
        keys.push((format!("history:{external}"), &[EventKind::History][..]));
        keys.push((
            format!("history-media:{external}"),
            &[EventKind::History][..],
        ));
    }
    for (key, kinds) in keys {
        if let Some(original) = r
            .inbound_events()
            .find_external(Provider::Meta, &key)
            .await?
            && kinds.contains(&original.kind)
            && !masked_by_erasure(&original.payload)
        {
            r.inbound_events().mask_unsent(original.id).await?;
        }
    }
    Ok(if found.is_some() {
        "consumed"
    } else {
        "unsent_unknown"
    })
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
const NUMBER_MATCH_WINDOW: Duration = Duration::minutes(3);

/// How far the record of a call the PBX could not start may lie from the start of that call: it
/// names no number, so the time is all there is to match by.
const FAILED_MATCH_WINDOW: Duration = Duration::seconds(30);

/// The rep's call an event with no id Jeeta knows belongs to. NetGSM's own records carry its call
/// id and never the `crm_id`, so the first thing heard of a call may only name its number: the
/// call placed to that number through the same PBX nearest that time, within
/// [`NUMBER_MATCH_WINDOW`], whose PBX id is not known yet. The record of a call the PBX could not
/// start names no number: it belongs to the one such call placed within [`FAILED_MATCH_WINDOW`],
/// and to none when there are two. Locked; `None` when there is none, and for a call that came in.
async fn session_by_number(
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
async fn mail_evidence(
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
        && let failed = super::copies::people(failed)
        && !failed.is_empty()
        && failed
            .iter()
            .all(|(_, a)| row.intent["mail"]["to"].as_str() != Some(a))
        && let copied = super::copies::of_intent(&row.intent)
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
const OWN_COPY_WINDOW: Duration = Duration::minutes(15);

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
async fn sent_elsewhere(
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
    .flat_map(super::copies::people)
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
    super::replies::put_reply(ctx, r, &conv, &message, &Value::Null).await?;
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
    super::asked::close_answered(ctx, r, conv.id).await?;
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

/// A message of a WhatsApp Business app's shared history (`EventKind::History`,
/// `{history_message, thread, business_number}`): filed in the person's conversation at its own
/// time, from the customer, or from the business (`business_app`) when the business sent it,
/// stored as a live message's text is ([`whatsapp_body`]; a placeholder for a file with no text,
/// until its file comes: [`history_media`]), a file it names by its media id recorded for the
/// media job. The past is owed nothing: a conversation it creates is open with no inbound
/// activity, no journey event is written, no window opens. A message already filed (its `wamid`,
/// by a live webhook or an earlier delivery) is not filed again. A chunk's progress and a refusal
/// to share are recorded (`inbox.whatsapp_history`), the refusal under its code.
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
    let files = super::media::whatsapp_file(m).into_iter().collect();
    let media_direction = match direction {
        Direction::Inbound => MediaDirection::Inbound,
        Direction::Outbound => MediaDirection::Outbound,
    };
    super::media::record(deps, r, cap.id, message_id, media_direction, files, ctx.now).await?;
    Ok("consumed")
}

/// The file of a shared history message sent as a placeholder (`media_placeholder`), named in a
/// webhook of its own after the history (`EventKind::History`, `{history_message, history_media:
/// true}`, the message's `wamid` and its file's media id; Meta sends it for messages of about the
/// last 14 days): recorded on the message already filed for that `wamid`, to be fetched by the
/// media job by its media id, as any WhatsApp file is; and the message, stored with no text,
/// reads as what it carries ([`whatsapp_body`]: the file's marker and caption). Deferred while
/// that message is not filed yet; nothing is done for an erased person's message.
async fn history_media(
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
    let Some(file) = super::media::whatsapp_file(m) else {
        return Ok("not_media");
    };
    let direction = match message.direction {
        Direction::Inbound => MediaDirection::Inbound,
        Direction::Outbound => MediaDirection::Outbound,
    };
    super::media::record(deps, r, cap.id, message.id, direction, vec![file], ctx.now).await?;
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
async fn app_echo(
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
    super::replies::put_reply(ctx, r, &conv, &message, &Value::Null).await?;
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
    super::asked::close_answered(ctx, r, conv.id).await?;
    Ok("consumed")
}

/// The business deleted, from the WhatsApp Business app, a message it sent (`smb_message_echoes`,
/// `type: revoke`, `revoke.original_message_id`): the outbound message of that id is deleted as
/// [`delete_message`] says (its body `[deleted]`, its files gone, its echo's event masked). One
/// never stored stores nothing (only an echo's event of that id is masked). Nothing else changes.
async fn app_revoke(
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
async fn app_edit(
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
const ANSWERED_SCAN: u32 = 50;

/// The customer's messages of conversation `conv` that the business answered from the phone or
/// the platform's app (at or before `answered_at`) and that still wait in `events.pending`,
/// marked processed: the owner replied, so no agent is put to them afterwards (owner decision
/// 2026-11-03: the conversation goes `theirs` and the agent stays out). Each is found by its
/// provider id (a `wamid`, a `mid`, or a TikTok message's id under its event's prefix,
/// `tiktok::event_external_id`), among the latest [`ANSWERED_SCAN`] messages; one already
/// processed keeps its time.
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
        let provider = if cap.kind_key == super::tiktok::KIND {
            Provider::Tiktok
        } else {
            Provider::Meta
        };
        let key = super::tiktok::event_external_id(&cap.kind_key, wamid);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A shared post's or reel's page is kept only on Instagram's and Facebook's own hosts, over
    /// HTTPS, without its query, one line of plain path characters, bounded; and it is no one's
    /// words.
    #[test]
    fn a_page_link_is_kept_only_in_its_allowed_shape_and_is_no_ones_words() {
        assert_eq!(
            page_link(" https://WWW.instagram.com/reel/DInvented01/?igsh=x#y ").as_deref(),
            Some("https://www.instagram.com/reel/DInvented01/")
        );
        assert_eq!(
            page_link("https://fb.watch/abc-1/").as_deref(),
            Some("https://fb.watch/abc-1/")
        );
        for no in [
            "http://www.instagram.com/reel/x/",
            "https://instagram.com.evil.example/reel/x/",
            "https://user@instagram.com/reel/x/",
            "https://instagram.com:8443/reel/x/",
            "https://www.instagram.com/reel/x\"onmouseover=\"a/",
            "https://www.instagram.com/reel/x y/",
            "javascript:alert(1)",
            "https://lookaside.fbsbx.com/ig_messaging_cdn/",
        ] {
            assert_eq!(page_link(no), None, "{no}");
        }
        let long = format!("https://www.instagram.com/{}", "a".repeat(MAX_PAGE_LINK));
        assert_eq!(page_link(&long), None);
        assert_eq!(
            written_text("[reel: X]\nhttps://www.instagram.com/reel/D1/\n450 TL olur mu"),
            "450 TL olur mu"
        );
        assert_eq!(
            written_text("[shared post]\nhttps://www.instagram.com/p/D1/"),
            ""
        );
        assert_eq!(written_text("[reel: X]\nBunun gibi"), "Bunun gibi");
    }

    fn wa(kind: &str, value: Value) -> Value {
        let mut m = json!({"from": "905551111111", "id": "wamid.X", "type": kind});
        m[kind] = value;
        m
    }

    #[test]
    fn a_place_reads_as_its_name_address_and_coordinates_as_given() {
        let full = wa(
            "location",
            json!({"latitude": 41.0082, "longitude": 28.9784, "name": "Atölye\nÖrnek",
                   "address": "Örnek Sk. 1,\r\nKadıköy", "url": "https://example.invalid/x"}),
        );
        assert_eq!(
            whatsapp_body(&full).unwrap(),
            "[location: AtölyeÖrnek]\nÖrnek Sk. 1,  Kadıköy\n41.0082, 28.9784"
        );
        // No name, coordinates as strings; no address is built and no link is kept.
        let bare = wa("location", json!({"latitude": "-33.5", "longitude": "151"}));
        assert_eq!(whatsapp_body(&bare).unwrap(), "[location]\n-33.5, 151");
        // Coordinates out of range or not numbers are left out.
        for (lat, lng) in [
            (json!(91), json!(10)),
            (json!(10), json!(-181)),
            (json!("1e3"), json!(1)),
            (json!("NaN"), json!(1)),
            (json!(null), json!(1)),
        ] {
            let m = wa("location", json!({"latitude": lat, "longitude": lng}));
            assert_eq!(whatsapp_body(&m).unwrap(), "[location]");
        }
        assert_eq!(written_text(&whatsapp_body(&full).unwrap()), "");
    }

    #[test]
    fn a_number_from_a_payload_is_a_short_plain_decimal_or_nothing() {
        for (given, kept) in [
            (json!(41.0082), Some("41.0082")),
            (json!(-33), Some("-33")),
            (json!("  28.9784 "), Some("28.9784")),
            (json!("+1.5"), Some("+1.5")),
            (
                json!("999999999999999.999999999999999"),
                Some("999999999999999.999999999999999"),
            ),
        ] {
            assert_eq!(number_as_given(&given).as_deref(), kept, "{given}");
        }
        for dropped in [
            json!("1".repeat(16)),
            json!(format!("1.{}", "5".repeat(16))),
            json!("9".repeat(10_000)),
            json!("1e3"),
            json!(1e300),
            json!("1.2.3"),
            json!("--1"),
            json!("."),
            json!("1."),
            json!(".5"),
            json!("NaN"),
            json!("0x10"),
            json!(""),
            json!(true),
            json!(null),
        ] {
            assert_eq!(number_as_given(&dropped), None, "{dropped}");
        }
        // An order's item with a number out of shape keeps its line without it.
        let order = json!({"type": "order", "order": {"product_items": [
            {"product_retailer_id": "A", "quantity": "9".repeat(500), "item_price": "1".repeat(500), "currency": "TRY"}
        ]}});
        assert_eq!(whatsapp_body(&order).unwrap(), "[order]\n\n1 x A");
    }

    #[test]
    fn contact_cards_read_as_one_line_each_and_are_cut_with_a_count() {
        let card = |name: &str, phone: &str| json!({"name": {"formatted_name": name}, "phones": [{"phone": phone, "wa_id": "905552223344", "type": "CELL"}]});
        let one = wa(
            "contacts",
            json!([{
                "name": {"first_name": "Mehmet", "last_name": "Örnek"},
                "phones": [{"phone": "+90 555 222 33 44"}, {"wa_id": "905553334455"}],
                "emails": [{"email": "mehmet@example.invalid"}],
                "org": {"company": "Örnek Ltd"}
            }]),
        );
        assert_eq!(
            whatsapp_body(&one).unwrap(),
            "[contact: Mehmet Örnek]\nMehmet Örnek: +90 555 222 33 44, 905553334455, mehmet@example.invalid"
        );
        let many: Vec<Value> = (0..8)
            .map(|i| card(&format!("Kişi {i}"), &format!("+90 555 000 00 0{i}")))
            .collect();
        let body = whatsapp_body(&wa("contacts", Value::Array(many))).unwrap();
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines[0], "[contact: Kişi 0]");
        assert_eq!(lines.len(), 1 + MAX_CONTACTS + 1);
        assert_eq!(*lines.last().unwrap(), "+3 more");
        assert_eq!(written_text(&body), "");
        assert_eq!(
            whatsapp_body(&wa("contacts", json!([]))).unwrap(),
            "[contact]"
        );
    }

    #[test]
    fn a_reaction_names_its_emoji_and_one_taken_back_stores_nothing() {
        let like = wa("reaction", json!({"message_id": "wamid.Y", "emoji": "👍"}));
        assert_eq!(whatsapp_body(&like).unwrap(), "[reaction: 👍]");
        assert!(!reaction_removed(&like));
        assert_eq!(written_text("[reaction: 👍]"), "");
        for gone in [
            wa("reaction", json!({"message_id": "wamid.Y", "emoji": ""})),
            wa("reaction", json!({"message_id": "wamid.Y"})),
        ] {
            assert_eq!(whatsapp_body(&gone), None);
            assert!(reaction_removed(&gone));
        }
    }

    #[test]
    fn an_orders_own_text_is_the_customers_words_and_its_items_are_not() {
        let order = wa(
            "order",
            json!({"catalog_id": "1", "text": "Hediye paketi\nolsun",
            "product_items": [
                {"product_retailer_id": "VAZO-01", "quantity": 2, "item_price": 450, "currency": "TRY"},
                {"product_retailer_id": "TABAK-7", "quantity": "1", "item_price": "99.90", "currency": "TRY"}
            ]}),
        );
        let body = whatsapp_body(&order).unwrap();
        assert_eq!(
            body,
            "[order]\nHediye paketi olsun\n2 x VAZO-01 450 TRY\n1 x TABAK-7 99.90 TRY"
        );
        assert_eq!(written_text(&body), "Hediye paketi olsun");
        // Without a text of their own, the second line stays empty: no item is ever their words.
        let silent = wa(
            "order",
            json!({"product_items": [{"product_retailer_id": "VAZO-01", "quantity": 3, "item_price": 1500, "currency": "TRY"}]}),
        );
        let body = whatsapp_body(&silent).unwrap();
        assert_eq!(body, "[order]\n\n3 x VAZO-01 1500 TRY");
        assert_eq!(written_text(&body), "");
        assert_eq!(whatsapp_body(&wa("order", json!({}))).unwrap(), "[order]");
        let note_only = whatsapp_body(&wa("order", json!({"text": "Fiyat?"}))).unwrap();
        assert_eq!(note_only, "[order]\nFiyat?");
        assert_eq!(written_text(&note_only), "Fiyat?");
        let items: Vec<Value> = (0..25)
            .map(|i| json!({"product_retailer_id": format!("P{i}"), "quantity": 1}))
            .collect();
        let long = whatsapp_body(&wa("order", json!({"product_items": items}))).unwrap();
        assert_eq!(long.lines().count(), 2 + MAX_ORDER_ITEMS + 1);
        assert!(long.ends_with("+5 more"));
    }

    #[test]
    fn a_forms_answers_are_flat_bounded_and_never_a_token() {
        let reply = json!({"from": "905551111111", "id": "wamid.X", "type": "interactive",
            "interactive": {"type": "nfm_reply", "nfm_reply": {"name": "flow", "body": "Sent",
                "response_json": "{\"flow_token\":\"SECRET-FLOW\",\"olcu\":\"30 cm\\nyuvarlak\",\"adet\":2,\"hediye\":true,\"secim\":[\"a\"],\"adres\":{\"il\":\"İstanbul\"},\"bos\":\"\",\"access_token\":\"SECRET\"}"}}});
        let body = whatsapp_body(&reply).unwrap();
        assert_eq!(
            body,
            "[form reply]\nSent\nadet: 2\nhediye: true\nolcu: 30 cm yuvarlak"
        );
        assert!(!body.contains("SECRET"));
        assert_eq!(
            written_text(&body),
            "adet: 2\nhediye: true\nolcu: 30 cm yuvarlak"
        );
        // A body that is not JSON, or not an object, gives no answers; a reply without a label
        // keeps its second line empty.
        for raw in ["not json", "[1,2]", "\"x\""] {
            let mut r = reply.clone();
            r["interactive"]["nfm_reply"]["response_json"] = json!(raw);
            assert_eq!(whatsapp_body(&r).unwrap(), "[form reply]\nSent");
            assert_eq!(written_text("[form reply]\nSent"), "");
        }
        let mut r = reply.clone();
        r["interactive"]["nfm_reply"]["body"] = Value::Null;
        r["interactive"]["nfm_reply"]["response_json"] = json!("{\"a\":\"b\"}");
        assert_eq!(whatsapp_body(&r).unwrap(), "[form reply]\n\na: b");
        let answers: serde_json::Map<String, Value> =
            (0..30).map(|i| (format!("k{i:02}"), json!(i))).collect();
        r["interactive"]["nfm_reply"]["response_json"] = json!(Value::Object(answers).to_string());
        let body = whatsapp_body(&r).unwrap();
        assert_eq!(body.lines().count(), 2 + MAX_FORM_ANSWERS);
    }

    #[test]
    fn anything_else_is_unsupported_and_what_is_no_content_stores_no_text() {
        for kind in [
            "unsupported",
            "ephemeral",
            "some_new_type",
            "request_welcome",
        ] {
            assert_eq!(
                whatsapp_body(&json!({"type": kind})).as_deref(),
                Some("[unsupported]"),
                "{kind}"
            );
        }
        let other_interactive =
            json!({"type": "interactive", "interactive": {"type": "call_permission_reply"}});
        assert_eq!(
            whatsapp_body(&other_interactive).as_deref(),
            Some("[unsupported]")
        );
        for kind in NOT_CONTENT {
            assert_eq!(whatsapp_body(&json!({"type": kind})), None, "{kind}");
        }
        assert_eq!(whatsapp_body(&json!({})), None);
        // What was read before reads as it did.
        assert_eq!(
            whatsapp_body(&json!({"type": "text", "text": {"body": "Merhaba"}})).as_deref(),
            Some("Merhaba")
        );
        assert_eq!(
            whatsapp_body(&json!({"type": "button", "button": {"text": "Evet"}})).as_deref(),
            Some("Evet")
        );
    }

    #[test]
    fn written_text_keeps_only_the_persons_words_for_every_marker() {
        for (body, words) in [
            ("Merhaba, 2.500 TL olur mu?", "Merhaba, 2.500 TL olur mu?"),
            ("[image]\n2.500 TL", "2.500 TL"),
            ("[document: fiyat 900 TL.pdf]", ""),
            ("[story reply]\nBu ne kadar?", "Bu ne kadar?"),
            ("[shared story]\nBuna bak", "Buna bak"),
            ("[location: Mağaza 2500]\nCadde 1500\n41.0, 29.0", ""),
            ("[location]", ""),
            ("[contact: Ali]\nAli: +90 555 2500", ""),
            ("[reaction: 👍]", ""),
            ("[deleted]", ""),
            (
                "[order]\n1000 TL'ye olur mu\n2 x A 450 TRY",
                "1000 TL'ye olur mu",
            ),
            ("[order]\n\n2 x A 450 TRY", ""),
            ("[form reply]\nSent\nbutce: 3000", "butce: 3000"),
            ("[form reply]\nSent", ""),
            // A first line that only looks like a marker is the person's own.
            ("[deleted] ama değil", "[deleted] ama değil"),
            ("[order]x\n1", "[order]x\n1"),
            ("[location 1500]\nx", "[location 1500]\nx"),
        ] {
            assert_eq!(written_text(body), words, "{body}");
        }
    }

    /// A story shared in the chat (`ig_story`), the business's from its Instagram app or a
    /// customer's, reads as a shared story with any text after it: never as content that cannot
    /// be shown.
    #[test]
    fn a_story_shared_in_the_chat_is_a_shared_story() {
        let shared = |echo: bool, text: Option<&str>| {
            let mut message = json!({
                "mid": "m",
                "attachments": [
                    { "type": "ig_story", "payload": { "url": "https://lookaside.fbsbx.com/s" } }
                ]
            });
            if echo {
                message["is_echo"] = json!(true);
            }
            if let Some(text) = text {
                message["text"] = json!(text);
            }
            json!({ "messaging": { "message": message } })
        };
        assert_eq!(
            event_body(&shared(true, None)).as_deref(),
            Some(SHARED_STORY_MARKER)
        );
        assert_eq!(
            event_body(&shared(false, Some("Buna bak"))).as_deref(),
            Some("[shared story]\nBuna bak")
        );
        assert_eq!(marker_of("[shared story]"), Some(SHARED_STORY_MARKER));
        assert_eq!(marker_of("[shared story]: x"), None);
    }

    #[test]
    fn a_deleted_or_erased_event_reads_as_nothing() {
        let event = json!({"message": {"type": "text", "text": {"body": "Merhaba"}}});
        assert_eq!(event_body(&event).as_deref(), Some("Merhaba"));
        for mark in ["unsent", "erased_identity"] {
            let mut masked = event.clone();
            masked[mark] = json!(true);
            assert_eq!(event_body(&masked), None, "{mark}");
        }
    }
}

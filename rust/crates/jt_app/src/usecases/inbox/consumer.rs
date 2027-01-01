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

mod app;
mod body;
mod evidence;

use app::*;
pub(crate) use body::*;
pub(crate) use evidence::*;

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

#[cfg(test)]
mod tests;

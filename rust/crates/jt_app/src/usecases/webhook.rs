//! Webhook intake (spec §4.4, §11): storing what providers send, once, in the workspace it
//! belongs to; NetGSM's per-workspace hook tokens; and the raw-body purge.
//!
//! The webhook gate (`jt_webhook`) authenticates a delivery and parses it with the provider's
//! adapter before anything here runs: Meta's body signature, NetGSM's path token
//! ([`netgsm_hook_open`]). These use cases are not in the catalog: no person or agent calls them,
//! a provider does, through the gate.
//!
//! **Routing (Review Focus 1).** Meta's events name the provider account they arrived for (a
//! page, an Instagram account, a WhatsApp number), and TikTok's the account's open id.
//! [`receive_for_accounts`] (and [`receive_tiktok`], for TikTok's) finds, across every
//! workspace, the one capability that holds that account *connected*
//! ([`crate::ports::PlatformRepos::capability_by_external`]: sealed credentials, verified at
//! least once by a probe, not retired; a verified one before an unreachable one, then the newest)
//! and stores the event in that capability's workspace. An event no workspace holds connected is
//! **dropped**: no tenant row is written anywhere ([`Delivery::Unrouted`]; the gate logs and
//! counts it). So is an event whose workspace is **suspended** ([`Delivery::Inactive`]): a
//! workspace that is active or awaits payment keeps receiving (its accounts stay connected while
//! the payment is settled), a suspended one receives nothing. A Meta comment is dropped as well
//! while its capability's comments are not enabled ([`Delivery::Disabled`],
//! `inbox::public::comments_enabled`). NetGSM signs nothing: each
//! workspace's callback URL carries a token of its own (HMAC under the workspace's MAC key for
//! [`NETGSM_HOOK_PURPOSE`]), so a NetGSM event is stored in the workspace its URL names, and only
//! once the token matched and while that workspace is active or awaits payment
//! ([`netgsm_hook_open`]).
//!
//! **Deduplication (Review Focus 2).** An event is stored once per `(workspace, provider,
//! external_id)`: a replayed delivery, or the same item twice in one body, is
//! [`Delivery::Duplicate`] and changes nothing. Two deliveries racing on one event store it once
//! (the repository's unique key; the second waits for the first). Within a delivery, the
//! workspaces are written in id order and each one's events in the order of their provider ids,
//! so two deliveries of overlapping events, batched differently, take their locks in one order
//! and cannot deadlock.
//!
//! **What is stored.** Each event with its parsed payload, the time it was received (the clock)
//! and the capability it arrived through when known; and a raw body, **once per delivery and
//! workspace**: beside the first event the delivery newly stores there (a body of a thousand
//! events is not kept a thousand times; its siblings share its `received_at`). The raw body is
//! **the workspace's own**: a NetGSM body names one workspace and is kept as received; a Meta
//! body may batch several workspaces' accounts, so each workspace keeps only the part of it its
//! own events came from ([`ScopedRaw`]: the body as received when that is all of it), and an
//! item no workspace took (unrouted, or of a suspended workspace) is kept nowhere. The body is
//! kept for [`RAW_RETENTION`] and then removed by the daily purge ([`purge_raw`]). When the
//! provider said when the event happened, the payload (an object) also carries `occurred_at`
//! (RFC 3339), unless the provider's item already names that key. Inbound events are records of
//! the outside world: no ledger entry. A WhatsApp Business app's shared history and contacts, and
//! what the business sent from the app, are stored already processed ([`stored_processed`]):
//! the past is filed by the inbox, never put to the agent as something to answer.
//!
//! **A WhatsApp Business Account's own events** (Meta's `account_update`) name the business
//! account, not a number: they are routed to every workspace holding a connected
//! `whatsapp_cloud` capability whose asset names it ([`AccountRoute::WhatsappBusinessAccount`]),
//! stored once in each with the number found there, and the inbox takes their effect in each.
//!
//! **TikTok** ([`receive_tiktok`]). One event per delivery, routed by its open id to every
//! workspace holding that `tiktok` account connected (an event naming a post: to the workspace
//! that sent it) and stored there once (by the event's identity: `jt_tiktok::webhook`), its body
//! kept beside it. In the same transaction, an event newly stored takes its effect:
//! `authorization.removed` turns the capability unreachable and asks for a reconnection
//! (`super::connector::authorization_removed`, unless the event predates the capability's last
//! verification), and the event is marked processed; a `post.publish.*` event that moved a post
//! names the post to read back ([`TiktokIntake::resolve`]), which the gate does after answering
//! ([`resolve_hooked`]: the recovery job's own read-back, so the two settle a post alike, and the
//! upgrade of a post settled before TikTok named its public id), and that read marks the event
//! processed (a redelivery names the post again, the read being idempotent). Any other event is
//! left unprocessed, for the agent (`events.pending`). The status poll (`studio_publish_recover`)
//! and the hourly probe stay: a delivery that never arrives changes only how soon a post settles
//! or a lost access shows.

use crate::usecases::social;
use std::collections::BTreeMap;

use jt_capability::{Capability, CapabilityId, StoredStatus};
use jt_connector::{
    Credential, EventKind, InboundEvent, InboundEventId, NETGSM_PBX_KINDS, NetgsmPurpose, Provider,
    netgsm_token_ok, verimor_hook_token, verimor_token_ok,
};
use jt_tenancy::{WorkspaceId, WorkspaceStatus};
use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use super::Deps;
use crate::error::AppError;
use crate::ports::connectors::InboundEventDraft;
use crate::ports::{CapabilityFilter, TenantRepos};

/// Where Meta delivers its webhooks, under the public base URL.
pub const META_HOOK_PATH: &str = "/hooks/meta";
/// Where NetGSM delivers its callbacks, under the public base URL; followed by
/// `/{workspace_id}/{token}/{purpose}`.
pub const NETGSM_HOOK_PATH: &str = "/hooks/netgsm";
/// Where TikTok delivers its webhooks (the callback URL of the platform's TikTok app, one for
/// every workspace: TikTok signs each delivery and the system routes it by account), under the
/// public base URL.
pub const TIKTOK_HOOK_PATH: &str = "/hooks/tiktok";
/// Where TikTok's Business Messaging app delivers its webhooks (the callback URL registered for
/// that app by TikTok's webhook API, one for every workspace: the system routes each delivery by
/// its account), under the public base URL. Apart from [`TIKTOK_HOOK_PATH`], the posting app's.
pub const TIKTOK_DM_HOOK_PATH: &str = "/hooks/tiktok_dm";
/// Where a workspace's Telegram bot delivers its updates, under the public base URL; followed by
/// `/{workspace_id}/{bot_id}` (the webhook the bot's connection registers, `jt_telegram`). Every
/// delivery carries the bot's secret (`jt_connector::telegram_hook_secret`, from its sealed token)
/// in `X-Telegram-Bot-Api-Secret-Token` ([`telegram_hook_open`]).
pub const TELEGRAM_HOOK_PATH: &str = "/hooks/telegram";
/// Where a workspace's Verimor PBX tells of its calls, under the public base URL; followed by
/// `/{workspace_id}/{token}` (the address the connection writes at the PBX, `jt_verimor`; the token
/// is `jt_connector::verimor_hook_token`, from the PBX's sealed key).
pub const VERIMOR_HOOK_PATH: &str = "/hooks/verimor";
/// The purpose of the workspace MAC key NetGSM hook tokens are computed under
/// (`SecretBox::hmac_key`).
pub const NETGSM_HOOK_PURPOSE: &str = "netgsm-hook";
/// How long the raw body of an event is kept (spec §10).
pub const RAW_RETENTION: Duration = Duration::days(30);

/// What became of one event of a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// Stored, as this event.
    Stored(InboundEventId),
    /// The workspace already held it: a replay, changing nothing.
    Duplicate,
    /// No workspace holds its account connected: dropped, nothing written.
    Unrouted,
    /// The workspace that holds its account connected is suspended: dropped, nothing written.
    Inactive,
    /// A Meta comment for a capability whose comments are not enabled
    /// (`inbox::public::comments_enabled`: the platform's flag is off, or the grant lacks the
    /// comment scopes): dropped, nothing written.
    Disabled,
    /// It came through the subscription of the login its account left behind, whose events the
    /// account's present login brings under ids of its own
    /// (`connector_public.superseded_login`): dropped, nothing written, so that one message is
    /// not stored and answered twice.
    Superseded,
}

/// Whether a workspace in `status` takes provider events routed to it by account: while it is
/// active or awaits payment, not while it is suspended.
pub fn takes_routed_events(status: WorkspaceStatus) -> bool {
    match status {
        WorkspaceStatus::Active | WorkspaceStatus::PendingPayment => true,
        WorkspaceStatus::Suspended => false,
    }
}

/// What a delivery keeps as the raw body beside the events one workspace stores from it, given
/// their indexes among the delivery's events (ascending): the part of the body those events came
/// from, never another workspace's items nor those of an event no workspace took (the gate cuts
/// the body, which only the provider's adapter can read: `jt_meta::scoped_body`); `None` keeps
/// none. Asked at most once per workspace and delivery, and only while an event may be newly
/// stored there.
pub type ScopedRaw<'a> = dyn Fn(&[usize]) -> Option<Vec<u8>> + Sync + 'a;

/// One event of a provider that names its account: which capability kinds may hold the account
/// (`kind_keys`), the provider's id of the account, how that id names a capability (`route`),
/// and the event.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountEvent {
    pub kind_keys: &'static [&'static str],
    pub external_account_id: String,
    pub route: AccountRoute,
    pub draft: InboundEventDraft,
}

/// How an event's account names the capability it is routed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountRoute {
    /// The account is the capability's external id (a page, an Instagram account, a WhatsApp
    /// number): [`crate::ports::PlatformRepos::capability_by_external`].
    #[default]
    ExternalId,
    /// As [`AccountRoute::ExternalId`], for an Instagram account's event that only this app's
    /// secret signed (Instagram Login's webhooks are the Instagram app's, Unified Login's and a
    /// Page's the Meta app's): [`Delivery::Superseded`] when the capability it is for left that
    /// login behind.
    SignedBy(crate::ports::connectors::OAuthCallback),
    /// The account is a WhatsApp Business Account, which a `whatsapp_cloud` capability names in
    /// its asset (Meta's `account_update`, which names no number):
    /// [`crate::ports::PlatformRepos::capabilities_by_business_account`]. The event is stored once
    /// in every workspace holding such a number, with the capability found there; the inbox takes
    /// its effect on every capability of that workspace naming the account.
    WhatsappBusinessAccount,
}

/// Whether an event of `kind` is a record of the past or of the account's own state that nobody
/// answers, stored already processed so it never waits in `events.pending`: a WhatsApp Business
/// app's shared history and contacts, and what the business sent from the app itself (WhatsApp's
/// echoes; Messenger's echoes are kept for the agent as before). The inbox files them all the
/// same.
pub fn stored_processed(
    provider: Provider,
    kind: &jt_connector::EventKind,
    payload: &Value,
) -> bool {
    use jt_connector::EventKind;
    provider == Provider::Meta
        && match kind {
            EventKind::History | EventKind::ContactSync => true,
            EventKind::MessageEcho => payload.get("echo").is_some(),
            _ => false,
        }
}

/// What a TikTok webhook event asks of the system once stored (see the module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TiktokHookEffect {
    /// `authorization.removed`: the account removed the app's access; TikTok's reason, by its key
    /// (`jt_tiktok::webhook::AUTHORIZATION_REASONS`).
    AuthorizationRemoved { reason: String },
    /// A `post.publish.*` event that moved a post (failed, posted, delivered to the creator's
    /// inbox, made public): its publish id, the receipt id of the attempt that sent it.
    PublishMoved { publish_id: String },
    /// Nothing: kept for the agent to read.
    Kept,
}

/// One TikTok webhook event, read and authenticated by the gate.
#[derive(Clone, Debug, PartialEq)]
pub struct TiktokHookEvent {
    /// The account it is about (`user_openid`): a `tiktok` capability's external id; empty when
    /// the event names none (it is then routed nowhere).
    pub open_id: String,
    /// The post it is about (`content.publish_id`), when it names one: it routes the event to the
    /// workspace that sent that post.
    pub publish_id: Option<String>,
    pub effect: TiktokHookEffect,
    pub draft: InboundEventDraft,
}

/// A post a TikTok webhook said moved: what [`resolve_hooked`] reads back, and the event to mark
/// processed once it did (`None` for a redelivery).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookedPublication {
    pub workspace_id: WorkspaceId,
    pub capability_id: CapabilityId,
    pub publish_id: String,
    pub event_id: Option<InboundEventId>,
}

/// What became of a TikTok webhook event ([`receive_tiktok`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TiktokIntake {
    /// Each workspace it was routed to, in workspace order, and what became of it there; empty
    /// when it was routed nowhere.
    pub stored: Vec<(WorkspaceId, Delivery)>,
    /// Why it was routed nowhere ([`Delivery::Unrouted`] or [`Delivery::Inactive`]); `None` once
    /// it was routed.
    pub dropped: Option<Delivery>,
    /// The posts to read back now, once the delivery is answered: for a `post.publish.*` event
    /// stored, or delivered again, in a workspace.
    pub resolve: Vec<HookedPublication>,
}

impl TiktokIntake {
    fn dropped(delivery: Delivery) -> TiktokIntake {
        TiktokIntake {
            stored: Vec::new(),
            dropped: Some(delivery),
            resolve: Vec::new(),
        }
    }
}

/// Stores TikTok's `event` (see the module docs) in each workspace it is routed to, with the raw
/// body `raw`, takes its effect there when it is newly stored, and answers what became of it.
///
/// Routing: the capabilities holding the event's account connected (sealed credentials, verified
/// once by a probe, not retired: `PlatformRepos::capabilities_holding`), in every workspace that
/// takes routed events; an event naming no account, or one nobody holds connected, is
/// [`Delivery::Unrouted`], and one whose holders' workspaces are all suspended
/// [`Delivery::Inactive`], written nowhere. An event naming a post goes to the workspaces whose
/// capability sent it (an attempt whose receipt is that publish id), else to every holder; any
/// other (`authorization.removed` among them: a lost access reaches every holder) to every
/// holder.
///
/// In each workspace, in one transaction: the capability is locked first when the effect is on it
/// (a probe holding it across its call is waited for before anything else is taken, the erasure
/// lock included), the event stored once (with `InboundEventRepo::insert_if_new`, which takes
/// the erasure lock and scrubs as every inbound insert does; the delivery-level
/// erasure step of [`receive_for_accounts`] is not needed, TikTok's events being about the
/// account and its posts, never a person: `jt_tiktok::webhook` keeps no identity in them, and an
/// event that names a person, such as a comment, must go through [`receive_for_accounts`]), and,
/// when newly stored, its effect taken:
/// `authorization.removed` is `super::connector::authorization_removed` (left alone when the
/// event is older than the capability's last verification: a reconnection since, or the
/// revocation of a retired sibling, which TikTok reports too) and marks the event processed; a
/// post event names the post to read back, the event being marked processed by that read
/// ([`resolve_hooked`]). A failure writes nothing in its workspace, and TikTok's redelivery then
/// stores it there.
pub async fn receive_tiktok(
    deps: &Deps,
    event: TiktokHookEvent,
    raw: &[u8],
) -> Result<TiktokIntake, AppError> {
    use crate::ports::ops::WebhookOutcome;
    let TiktokHookEvent {
        open_id,
        publish_id,
        effect,
        draft,
    } = event;
    let open_id = open_id.trim();
    let now = deps.clock.now();
    let unrouted = |delivery| {
        deps.ops_signals.webhook(WebhookOutcome::Unrouted);
        Ok(TiktokIntake::dropped(delivery))
    };
    if open_id.is_empty() {
        return unrouted(Delivery::Unrouted);
    }
    let holders = {
        let mut platform = deps.uow.platform().await?;
        // The posting app's events are about the accounts it issued: never a direct-message
        // account, which another app holds (`tiktok_dm_hint`).
        let connected: Vec<_> = platform
            .capabilities_holding(Provider::Tiktok.kinds(), open_id)
            .await?
            .into_iter()
            .filter(|c| {
                c.kind_key != super::inbox::tiktok::KIND
                    && matches!(c.status, StoredStatus::Verified | StoredStatus::Unreachable)
                    && c.last_verified_at.is_some()
            })
            .collect();
        if connected.is_empty() {
            return unrouted(Delivery::Unrouted);
        }
        let mut open: BTreeMap<WorkspaceId, bool> = BTreeMap::new();
        let mut taking = Vec::new();
        for c in connected {
            let takes = match open.get(&c.workspace_id) {
                Some(takes) => *takes,
                None => {
                    let takes = platform
                        .workspace_get(c.workspace_id)
                        .await?
                        .is_some_and(|w| takes_routed_events(w.status));
                    open.insert(c.workspace_id, takes);
                    takes
                }
            };
            if takes {
                taking.push(c);
            }
        }
        if taking.is_empty() {
            return unrouted(Delivery::Inactive);
        }
        taking
    };
    // An event about a post goes where the post was sent from, when any holder sent it.
    let targets = match publish_id.as_deref() {
        Some(publish_id) => {
            let mut sent = Vec::new();
            for c in &holders {
                let mut r = deps.uow.tenant(c.workspace_id).await?;
                if social::publish::attempt_by_receipt(r.as_mut(), c.id, publish_id)
                    .await?
                    .is_some()
                {
                    sent.push(c.clone());
                }
            }
            if sent.is_empty() { holders } else { sent }
        }
        None => holders,
    };
    let mut out = TiktokIntake {
        stored: Vec::new(),
        dropped: None,
        resolve: Vec::new(),
    };
    for c in targets {
        let (ws, id) = (c.workspace_id, c.id);
        let mut repos = deps.uow.tenant(ws).await?;
        let on_capability = matches!(effect, TiktokHookEffect::AuthorizationRemoved { .. });
        if on_capability {
            super::capabilities::locked(repos.as_mut(), id).await?;
        }
        let at = Stamp {
            ws,
            provider: Provider::Tiktok,
            received_at: now,
        };
        let delivery = store(
            deps,
            repos.as_mut(),
            at,
            Some(id),
            draft.clone(),
            Some(raw.to_vec()),
        )
        .await?;
        match (&effect, delivery) {
            (TiktokHookEffect::AuthorizationRemoved { reason }, Delivery::Stored(event_id)) => {
                let ctx = crate::ctx::Ctx {
                    workspace_id: ws,
                    actor: jt_ledger::Actor::System {
                        component: "webhook:tiktok".into(),
                    },
                    permissions: Default::default(),
                    role_key: None,
                    now,
                    agent_connection_id: None,
                };
                super::connector::authorization_removed(
                    repos.as_mut(),
                    &ctx,
                    id,
                    reason,
                    draft.occurred_at,
                )
                .await?;
                repos.inbound_events().mark_processed(event_id, now).await?;
            }
            (
                TiktokHookEffect::PublishMoved { publish_id },
                Delivery::Stored(_) | Delivery::Duplicate,
            ) => {
                // A redelivery's event is the one stored first: still unprocessed when that
                // delivery's read-back never ran or failed, this read-back marks it.
                let event_id = match delivery {
                    Delivery::Stored(event_id) => Some(event_id),
                    _ => repos
                        .inbound_events()
                        .find_external(Provider::Tiktok, &draft.external_id)
                        .await?
                        .filter(|e| e.processed_at.is_none())
                        .map(|e| e.id),
                };
                out.resolve.push(HookedPublication {
                    workspace_id: ws,
                    capability_id: id,
                    publish_id: publish_id.clone(),
                    event_id,
                });
            }
            _ => {}
        }
        repos.commit().await?;
        deps.ops_signals.webhook(WebhookOutcome::Accepted);
        out.stored.push((ws, delivery));
    }
    Ok(out)
}

/// Reads back the post a TikTok webhook said moved ([`TiktokIntake::resolve`]), as the recovery
/// job would, a late public id included (`social::publish::resolve_observed`), and then
/// marks its event processed: `true` when the post settled or was upgraded now. A read that
/// fails is the error and leaves the event unprocessed, for the agent.
pub async fn resolve_hooked(deps: &Deps, hooked: &HookedPublication) -> Result<bool, AppError> {
    let changed = social::publish::resolve_observed(
        deps,
        hooked.workspace_id,
        hooked.capability_id,
        &hooked.publish_id,
    )
    .await?;
    if let Some(event_id) = hooked.event_id {
        let mut repos = deps.uow.tenant(hooked.workspace_id).await?;
        if repos
            .inbound_events()
            .mark_processed(event_id, deps.clock.now())
            .await?
        {
            repos.commit().await?;
        }
    }
    Ok(changed)
}

/// Reads `hooked` back ([`resolve_hooked`]) in a task of its own, so that TikTok's delivery is
/// answered first. A read that fails is logged (the workspace and the error code, never the post's
/// id) and left to the recovery job, which reads the post again.
pub fn spawn_resolve(deps: std::sync::Arc<Deps>, hooked: HookedPublication) {
    tokio::spawn(crate::work::of_module(
        crate::usecases::modules::SOCIAL,
        async move {
            match resolve_hooked(&deps, &hooked).await {
                Ok(settled) => tracing::debug!(
                    provider = "tiktok",
                    workspace_id = %hooked.workspace_id,
                    settled,
                    "a post a webhook named was read back"
                ),
                Err(e) => tracing::warn!(
                    provider = "tiktok",
                    workspace_id = %hooked.workspace_id,
                    code = e.code.as_str(),
                    "a post a webhook named could not be read back now; the recovery job reads an unsettled one again"
                ),
            }
        },
    ));
}

/// A conversation of a TikTok business account to read back now
/// (`inbox::tiktok::spawn_read_back`): the workspace and the capability holding the account, and
/// TikTok's id of the conversation as a webhook named it (untrusted: only TikTok's answer to the
/// account's own token says what it holds). `Debug` leaves the conversation's id out.
#[derive(Clone, PartialEq, Eq)]
pub struct TiktokDmRead {
    pub workspace_id: WorkspaceId,
    pub capability_id: CapabilityId,
    pub conversation_id: String,
}

impl std::fmt::Debug for TiktokDmRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TiktokDmRead")
            .field("workspace_id", &self.workspace_id)
            .field("capability_id", &self.capability_id)
            .finish_non_exhaustive()
    }
}

/// What became of a TikTok Business Messaging delivery ([`tiktok_dm_hint`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TiktokDmRouted {
    /// The conversations to read back, one per workspace holding the account connected.
    Read(Vec<TiktokDmRead>),
    /// Routed nowhere: [`Delivery::Unrouted`] or [`Delivery::Inactive`].
    Dropped(Delivery),
}

/// Routes a TikTok Business Messaging delivery that names account `open_id` and conversation
/// `conversation_id` (`inbox::tiktok`): to every capability of kind `tiktok_dm` holding that
/// account connected and `verified` now (sealed credentials, not retired:
/// `PlatformRepos::capabilities_holding`; the poll reads the same ones, an `unreachable`
/// capability's token being one TikTok refuses), in every workspace that takes routed events. Nothing
/// is written: the delivery is a hint, and the gate has each conversation read back from TikTok
/// once it answered. An account no workspace holds connected, or a conversation id that cannot be
/// one, is [`Delivery::Unrouted`]; one whose holders' workspaces are all suspended
/// [`Delivery::Inactive`].
pub async fn tiktok_dm_hint(
    deps: &Deps,
    open_id: &str,
    conversation_id: &str,
) -> Result<TiktokDmRouted, AppError> {
    use crate::ports::ops::WebhookOutcome;
    let open_id = open_id.trim();
    let dropped = |delivery| {
        deps.ops_signals.webhook(WebhookOutcome::Unrouted);
        Ok(TiktokDmRouted::Dropped(delivery))
    };
    if open_id.is_empty() || !super::inbox::tiktok::id_ok(conversation_id) {
        return dropped(Delivery::Unrouted);
    }
    let mut platform = deps.uow.platform().await?;
    let connected: Vec<_> = platform
        .capabilities_holding(&[super::inbox::tiktok::KIND], open_id)
        .await?
        .into_iter()
        .filter(|c| c.status == StoredStatus::Verified)
        .collect();
    if connected.is_empty() {
        return dropped(Delivery::Unrouted);
    }
    let mut open: BTreeMap<WorkspaceId, bool> = BTreeMap::new();
    let mut reads = Vec::new();
    for c in connected {
        let takes = match open.get(&c.workspace_id) {
            Some(takes) => *takes,
            None => {
                let takes = platform
                    .workspace_get(c.workspace_id)
                    .await?
                    .is_some_and(|w| takes_routed_events(w.status));
                open.insert(c.workspace_id, takes);
                takes
            }
        };
        if takes {
            reads.push(TiktokDmRead {
                workspace_id: c.workspace_id,
                capability_id: c.id,
                conversation_id: conversation_id.to_owned(),
            });
        }
    }
    if reads.is_empty() {
        return dropped(Delivery::Inactive);
    }
    for _ in &reads {
        deps.ops_signals.webhook(WebhookOutcome::Accepted);
    }
    Ok(TiktokDmRouted::Read(reads))
}

/// Stores each of `events` of `provider` in the workspace that holds its account connected (a
/// WhatsApp Business Account's event: in each workspace that does; see the module docs), each
/// workspace's with the raw body `raw` gives for its own events (asked
/// with exactly their indexes, never another workspace's nor a dropped event's), and answers what
/// became of each, in order: an event whose workspace is suspended is [`Delivery::Inactive`] and
/// written nowhere. Each workspace's events are written in one transaction of their own, so a
/// failure leaves the workspaces written before it stored: the provider's redelivery then finds
/// those as duplicates.
pub async fn receive_for_accounts(
    deps: &Deps,
    provider: Provider,
    events: Vec<AccountEvent>,
    raw: &ScopedRaw<'_>,
) -> Result<Vec<Delivery>, AppError> {
    let mut out = vec![Delivery::Unrouted; events.len()];
    let mut by_workspace: BTreeMap<WorkspaceId, Vec<(usize, CapabilityId, InboundEventDraft)>> =
        BTreeMap::new();
    {
        let mut platform = deps.uow.platform().await?;
        // Each workspace's status, read once per delivery.
        let mut open: BTreeMap<WorkspaceId, bool> = BTreeMap::new();
        for (i, event) in events.into_iter().enumerate() {
            let routed: Vec<jt_capability::Capability> = match event.route {
                AccountRoute::ExternalId | AccountRoute::SignedBy(_) => platform
                    .capability_by_external(event.kind_keys, &event.external_account_id)
                    .await?
                    .into_iter()
                    .collect(),
                AccountRoute::WhatsappBusinessAccount => {
                    platform
                        .capabilities_by_business_account(&event.external_account_id)
                        .await?
                }
            };
            if let AccountRoute::SignedBy(signer) = event.route
                && !routed.is_empty()
            {
                // The account's two kinds may hold different logins: the event's own decides.
                let own: &[&str] = match event.draft.kind {
                    EventKind::Comment => &["instagram"],
                    _ => &["instagram_dm"],
                };
                let holder = platform
                    .capability_by_external(own, &event.external_account_id)
                    .await?;
                if holder
                    .as_ref()
                    .or(routed.first())
                    .is_some_and(|c| super::connector::superseded_login(c, signer))
                {
                    out[i] = Delivery::Superseded;
                    continue;
                }
            }
            for capability in routed {
                // Comments stay out until the capability's comments are enabled (spec D11).
                if provider == Provider::Meta
                    && event.draft.kind == EventKind::Comment
                    && !super::inbox::public::comments_enabled(deps.apps.as_ref(), &capability)
                {
                    if out[i] == Delivery::Unrouted {
                        out[i] = Delivery::Disabled;
                    }
                    continue;
                }
                let ws = capability.workspace_id;
                let takes = match open.get(&ws) {
                    Some(takes) => *takes,
                    None => {
                        let takes = platform
                            .workspace_get(ws)
                            .await?
                            .is_some_and(|w| takes_routed_events(w.status));
                        open.insert(ws, takes);
                        takes
                    }
                };
                if takes {
                    by_workspace.entry(ws).or_default().push((
                        i,
                        capability.id,
                        event.draft.clone(),
                    ));
                } else if out[i] == Delivery::Unrouted {
                    // Inactive only where no workspace takes it: one that does says what became
                    // of it.
                    out[i] = Delivery::Inactive;
                }
            }
        }
    }
    let received_at = deps.clock.now();
    // Workspaces in id order, then each one's events in the order of their ids (`store_all`):
    // two deliveries of the same events take their locks in the same order.
    for (ws, drafts) in by_workspace {
        let mut repos = deps.uow.tenant(ws).await?;
        // This workspace's events only (ascending: pushed in the delivery's order).
        let own: Vec<usize> = drafts.iter().map(|(i, _, _)| *i).collect();
        let scoped = || raw(&own);
        let items = drafts
            .into_iter()
            .map(|(i, capability, draft)| (i, Some(capability), draft))
            .collect();
        let at = Stamp {
            ws,
            provider,
            received_at,
        };
        store_all(deps, repos.as_mut(), at, items, Some(&scoped), &mut out).await?;
        repos.commit().await?;
    }
    for delivery in &out {
        use crate::ports::ops::WebhookOutcome;
        deps.ops_signals.webhook(match delivery {
            Delivery::Unrouted | Delivery::Inactive | Delivery::Disabled => {
                WebhookOutcome::Unrouted
            }
            _ => WebhookOutcome::Accepted,
        });
    }
    Ok(out)
}

/// The token of workspace `ws`'s NetGSM callback URL for `purpose`
/// (`jt_connector::netgsm_hook_token` under the workspace's MAC key for
/// [`NETGSM_HOOK_PURPOSE`]). Not a secret to hide from the owner: it is what makes the URL theirs,
/// shown only to who may manage capabilities (`connector.hooks`).
pub fn netgsm_hook_token(
    deps: &Deps,
    ws: WorkspaceId,
    purpose: NetgsmPurpose,
) -> Result<String, AppError> {
    let key = deps.seal.hmac_key(ws, NETGSM_HOOK_PURPOSE)?;
    Ok(jt_connector::netgsm_hook_token(&key, ws, purpose.key()))
}

/// Whether a NetGSM callback naming workspace `ws`, `token` and `purpose` is taken: the token is
/// the workspace's for that purpose (compared in constant time, before anything is read from the
/// database), and the workspace exists and is `active` or `pending_payment`. `false` tells the
/// caller nothing more:
/// the gate answers every refusal alike.
pub async fn netgsm_hook_open(
    deps: &Deps,
    ws: WorkspaceId,
    purpose: NetgsmPurpose,
    token: &str,
) -> Result<bool, AppError> {
    let expected = netgsm_hook_token(deps, ws, purpose)?;
    if !netgsm_token_ok(&expected, token) {
        return Ok(false);
    }
    let mut platform = deps.uow.platform().await?;
    let workspace = platform.workspace_get(ws).await?;
    Ok(workspace.is_some_and(|w| takes_routed_events(w.status)))
}

/// Stores NetGSM's `drafts` for `purpose` in workspace `ws` (whose hook must have opened, see
/// [`netgsm_hook_open`]), with the raw body `raw`, in one transaction, and answers what became of
/// each, in order. Each event is attached to the workspace's single live (not retired) capability
/// of the purpose's kinds ([`netgsm_purpose_kinds`]), or, of several, to the one line it names;
/// with none it is attached to none.
pub async fn receive_netgsm(
    deps: &Deps,
    ws: WorkspaceId,
    purpose: NetgsmPurpose,
    drafts: Vec<InboundEventDraft>,
    raw: &[u8],
) -> Result<Vec<Delivery>, AppError> {
    let received_at = deps.clock.now();
    let mut repos = deps.uow.tenant(ws).await?;
    let live = live_of(repos.as_mut(), netgsm_purpose_kinds(purpose)).await?;
    let lines: Vec<Option<CapabilityId>> = drafts
        .iter()
        .map(|draft| super::calls::line::line_told(&live, &draft.payload))
        .collect();
    let mut out = vec![Delivery::Duplicate; drafts.len()];
    let items = drafts
        .into_iter()
        .enumerate()
        .map(|(i, draft)| (i, lines[i], draft))
        .collect();
    let at = Stamp {
        ws,
        provider: Provider::Netgsm,
        received_at,
    };
    // The body names this workspace alone: kept as received.
    let whole = || Some(raw.to_vec());
    store_all(deps, repos.as_mut(), at, items, Some(&whole), &mut out).await?;
    repos.commit().await?;
    for line in &lines {
        deps.ops_signals
            .webhook(crate::ports::ops::WebhookOutcome::Accepted);
        if line.is_none() {
            deps.ops_signals
                .webhook(crate::ports::ops::WebhookOutcome::Unresolved);
        }
    }
    Ok(out)
}

/// The `telegram` capability of workspace `ws` whose bot is `bot_id`, when the delivery's
/// `secret` is that bot's ([`jt_connector::telegram_hook_secret`] from its sealed token, compared
/// in constant time) and the workspace takes routed events ([`takes_routed_events`]); `None`
/// otherwise (no such workspace or bot, a retired one, no credential, a wrong or missing secret),
/// which the gate answers as a bare `404`, revealing nothing.
pub async fn telegram_hook_open(
    deps: &Deps,
    ws: WorkspaceId,
    bot_id: &str,
    secret: &str,
) -> Result<Option<CapabilityId>, AppError> {
    {
        let mut platform = deps.uow.platform().await?;
        let workspace = platform.workspace_get(ws).await?;
        if !workspace.is_some_and(|w| takes_routed_events(w.status)) {
            return Ok(None);
        }
    }
    let mut repos = deps.uow.tenant(ws).await?;
    let capability = repos
        .capabilities()
        .list(CapabilityFilter {
            kind: Some("telegram"),
            ..CapabilityFilter::default()
        })
        .await?
        .into_iter()
        .find(|c| c.status != StoredStatus::Retired && c.external_id.as_deref() == Some(bot_id));
    let Some(capability) = capability else {
        return Ok(None);
    };
    let Some(sealed) = repos.capabilities().read_sealed(capability.id).await? else {
        return Ok(None);
    };
    let jt_connector::Credential::Bearer { token } =
        super::connector::open_credential(deps, ws, &sealed)?
    else {
        return Ok(None);
    };
    let expected = jt_connector::telegram_hook_secret(&token, ws, bot_id);
    Ok(jt_connector::telegram_secret_ok(&expected, secret).then_some(capability.id))
}

/// Stores a Telegram bot's `draft` (its webhook opened, see [`telegram_hook_open`]) in workspace
/// `ws`, attached to `capability`, with the update `raw` (it names this workspace alone), and
/// answers what became of it: stored once per `<bot>:<chat>:<message>`, a redelivery a
/// [`Delivery::Duplicate`].
pub async fn receive_telegram(
    deps: &Deps,
    ws: WorkspaceId,
    capability: CapabilityId,
    draft: InboundEventDraft,
    raw: &[u8],
) -> Result<Delivery, AppError> {
    let received_at = deps.clock.now();
    let mut repos = deps.uow.tenant(ws).await?;
    let mut out = vec![Delivery::Duplicate];
    let at = Stamp {
        ws,
        provider: Provider::Telegram,
        received_at,
    };
    let whole = || Some(raw.to_vec());
    store_all(
        deps,
        repos.as_mut(),
        at,
        vec![(0, Some(capability), draft)],
        Some(&whole),
        &mut out,
    )
    .await?;
    repos.commit().await?;
    deps.ops_signals
        .webhook(crate::ports::ops::WebhookOutcome::Accepted);
    Ok(out[0])
}

/// The lines (`verimor_pbx` capabilities, the earliest first) of workspace `ws` on the Verimor PBX
/// whose address `token` is ([`jt_connector::verimor_hook_token`] from each line's sealed key,
/// compared in constant time), when the workspace takes routed events ([`takes_routed_events`]);
/// empty otherwise, which the gate answers as a bare `404`, revealing nothing.
pub async fn verimor_hook_open(
    deps: &Deps,
    ws: WorkspaceId,
    token: &str,
) -> Result<Vec<VerimorLine>, AppError> {
    {
        let mut platform = deps.uow.platform().await?;
        let workspace = platform.workspace_get(ws).await?;
        if !workspace.is_some_and(|w| takes_routed_events(w.status)) {
            return Ok(Vec::new());
        }
    }
    let mut repos = deps.uow.tenant(ws).await?;
    let held = repos
        .capabilities()
        .list(CapabilityFilter {
            kind: Some("verimor_pbx"),
            ..CapabilityFilter::default()
        })
        .await?;
    let mut lines = Vec::new();
    for line in held.iter().filter(|c| c.status != StoredStatus::Retired) {
        let Some(sealed) = repos.capabilities().read_sealed(line.id).await? else {
            continue;
        };
        if let Credential::VerimorPbx { key, number } =
            super::connector::open_credential(deps, ws, &sealed)?
            && verimor_token_ok(&verimor_hook_token(&key, ws), token)
        {
            lines.push(VerimorLine {
                capability: line.id,
                number,
            });
        }
    }
    Ok(lines)
}

/// One line on a Verimor PBX.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerimorLine {
    pub capability: CapabilityId,
    /// The number it calls from.
    pub number: String,
}

/// Stores what a Verimor PBX told of a call (its address opened, see [`verimor_hook_open`]) in
/// workspace `ws` with the form `raw`, attached to the one of `lines` whose number is `number`,
/// else to the first, and answers what became of it: stored once per call and scenario, a
/// redelivery a [`Delivery::Duplicate`].
pub async fn receive_verimor(
    deps: &Deps,
    ws: WorkspaceId,
    lines: &[VerimorLine],
    number: Option<&str>,
    draft: InboundEventDraft,
    raw: &[u8],
) -> Result<Delivery, AppError> {
    let line = lines
        .iter()
        .find(|l| number.is_some_and(|n| super::calls::line::same_number(n, &l.number)))
        .or(lines.first())
        .map(|l| l.capability);
    let received_at = deps.clock.now();
    let mut repos = deps.uow.tenant(ws).await?;
    let mut out = vec![Delivery::Duplicate];
    let at = Stamp {
        ws,
        provider: Provider::Verimor,
        received_at,
    };
    let whole = || Some(raw.to_vec());
    store_all(
        deps,
        repos.as_mut(),
        at,
        vec![(0, line, draft)],
        Some(&whole),
        &mut out,
    )
    .await?;
    repos.commit().await?;
    deps.ops_signals
        .webhook(crate::ports::ops::WebhookOutcome::Accepted);
    Ok(out[0])
}

/// Stores the `drafts` a poll of `provider` found (NetGSM's inbox backup), attached to
/// `capability`, in the open bundle `repos` of workspace `ws`, received at `received_at`, and
/// answers what became of each, in order. As a delivery's events are: once per provider id, so a
/// message the webhook already stored (or an earlier poll did) is a [`Delivery::Duplicate`], and
/// written in the order of their provider ids; a poll has no raw body, so none is kept.
pub(crate) async fn store_polled(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    ws: WorkspaceId,
    provider: Provider,
    capability: Option<CapabilityId>,
    drafts: Vec<InboundEventDraft>,
    received_at: OffsetDateTime,
) -> Result<Vec<Delivery>, AppError> {
    let mut out = vec![Delivery::Duplicate; drafts.len()];
    let items = drafts
        .into_iter()
        .enumerate()
        .map(|(i, draft)| (i, capability, draft))
        .collect();
    let at = Stamp {
        ws,
        provider,
        received_at,
    };
    store_all(deps, repos, at, items, None, &mut out).await?;
    Ok(out)
}

/// A Netsantral menu function asks where the call it holds goes (the `ivr` hook, which must have
/// opened, see [`netgsm_hook_open`]): the workspace's inbound rules answer
/// ([`crate::usecases::calls::inbound::inbound_route`]), the answer is recorded, and a caller who reaches
/// nobody is put on the missed-call queue.
pub async fn netgsm_ivr(
    deps: &Deps,
    ws: WorkspaceId,
    ask: crate::usecases::calls::inbound::RouteInput,
) -> Result<crate::usecases::calls::inbound::RouteOut, AppError> {
    let ctx = crate::ctx::Ctx {
        workspace_id: ws,
        actor: jt_ledger::Actor::System {
            component: "hook:netgsm_ivr".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now: deps.clock.now(),
        agent_connection_id: None,
    };
    let mut repos = deps.uow.tenant(ws).await?;
    let out = crate::usecases::calls::inbound::route(deps, &ctx, repos.as_mut(), ask).await?;
    repos.commit().await?;
    Ok(out)
}

/// The live (not retired) capabilities of `kinds`.
pub(crate) async fn live_of(
    repos: &mut dyn TenantRepos,
    kinds: &[&'static str],
) -> Result<Vec<Capability>, AppError> {
    let mut live = Vec::new();
    for kind in kinds {
        let held = repos
            .capabilities()
            .list(CapabilityFilter {
                kind: Some(kind),
                ..CapabilityFilter::default()
            })
            .await?;
        live.extend(
            held.into_iter()
                .filter(|c| c.status != StoredStatus::Retired),
        );
    }
    Ok(live)
}

/// The capability kinds a NetGSM callback purpose belongs to: incoming SMS and İYS consent to the
/// SMS line (`sms_line`), call events, voice and auto-call reports and the menu's question to the
/// PBX, Netsantral or Netsipp ([`NETGSM_PBX_KINDS`]).
pub fn netgsm_purpose_kinds(purpose: NetgsmPurpose) -> &'static [&'static str] {
    match purpose {
        NetgsmPurpose::Mo | NetgsmPurpose::Iys => &["sms_line"],
        NetgsmPurpose::Events
        | NetgsmPurpose::VoiceReport
        | NetgsmPurpose::AutocallReport
        | NetgsmPurpose::Ivr => NETGSM_PBX_KINDS,
    }
}

/// The cutoff of [`purge_raw`] at `now`: bodies received more than [`RAW_RETENTION`] before it go.
pub fn raw_cutoff(now: OffsetDateTime) -> OffsetDateTime {
    now - RAW_RETENTION
}

/// What [`purge_raw`] did: how many bodies it removed, and in how many workspaces it could not
/// (each logged; the others are purged all the same).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawPurge {
    pub removed: u64,
    pub failed: u32,
}

/// Removes the raw body of every event received before `cutoff`, in every workspace (one
/// transaction per workspace, [`purge_raw_in`]); the events themselves stay. As the scheduler's
/// daily purge (`super::jobs::run_purge_raw_bodies`) does: a workspace that cannot be purged is
/// logged and counted, and the others are purged all the same. Only a failure to list the
/// workspaces is an error (nothing could be purged then).
pub async fn purge_raw(deps: &Deps, cutoff: OffsetDateTime) -> Result<RawPurge, AppError> {
    let workspaces = {
        let mut platform = deps.uow.platform().await?;
        platform.workspaces_list().await?
    };
    let mut out = RawPurge::default();
    for workspace in workspaces {
        match purge_raw_in(deps, workspace.id, cutoff).await {
            Ok(removed) => out.removed += removed,
            Err(e) => {
                out.failed += 1;
                tracing::warn!(
                    workspace_id = %workspace.id,
                    code = e.code.as_str(),
                    "the raw bodies of a workspace could not be purged; the others are"
                );
            }
        }
    }
    Ok(out)
}

/// Removes the raw body of every event of workspace `ws` received before `cutoff`, in one
/// transaction, and answers how many bodies it removed.
pub async fn purge_raw_in(
    deps: &Deps,
    ws: WorkspaceId,
    cutoff: OffsetDateTime,
) -> Result<u64, AppError> {
    let mut repos = deps.uow.tenant(ws).await?;
    let removed = repos.inbound_events().purge_raw_before(cutoff).await?;
    if removed > 0 {
        repos.commit().await?;
    }
    Ok(removed)
}

/// Where and when one delivery's events are stored: the workspace, the provider and the time they
/// were received.
#[derive(Clone, Copy)]
struct Stamp {
    ws: WorkspaceId,
    provider: Provider,
    received_at: OffsetDateTime,
}

/// Stores one delivery's `items` (each the index of its answer in `out`, its capability and the
/// event) in the open bundle `repos` of the stamp's workspace, writing each answer into `out`.
///
/// The events are written in the order of their provider ids (stable, so a repeated id keeps
/// its place), whatever their order in the body: two transactions storing overlapping events
/// then take the unique-key locks in the same order and never wait on each other in a circle.
/// The raw body, when there is one (a poll has none), is made by `raw` when first needed (once)
/// and kept once: beside the first event this call newly stores; every later event of the
/// delivery in this workspace keeps none (they share its `received_at`).
async fn store_all(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    at: Stamp,
    mut items: Vec<(usize, Option<CapabilityId>, InboundEventDraft)>,
    raw: Option<&(dyn Fn() -> Option<Vec<u8>> + Sync)>,
    out: &mut [Delivery],
) -> Result<(), AppError> {
    // Serialize with erasure before inspecting tombstones or retaining any raw batch.
    repos.people().lock_workspace().await?;
    let mut scrubbed = false;
    for (_, capability, draft) in &mut items {
        scrubbed |=
            super::inbox::erasure::scrub_inbound(repos, *capability, &mut draft.payload).await?;
    }
    let raw = if scrubbed { None } else { raw };
    items.sort_by(|a, b| a.2.external_id.cmp(&b.2.external_id));
    let mut made: Option<Option<Vec<u8>>> = None;
    let mut raw_kept = false;
    for (i, capability, draft) in items {
        let body = match raw {
            Some(raw) if !raw_kept => made.get_or_insert_with(raw).clone(),
            _ => None,
        };
        let delivery = store(deps, repos, at, capability, draft, body).await?;
        raw_kept |= matches!(delivery, Delivery::Stored(_));
        out[i] = delivery;
    }
    Ok(())
}

/// Stores one event, with the raw body `raw` when given, in the open bundle `repos`.
async fn store(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    at: Stamp,
    capability_id: Option<CapabilityId>,
    draft: InboundEventDraft,
    raw: Option<Vec<u8>>,
) -> Result<Delivery, AppError> {
    let InboundEventDraft {
        external_id,
        kind,
        mut payload,
        occurred_at,
    } = draft;
    if let (Some(at), Value::Object(fields)) = (occurred_at, &mut payload)
        && !fields.contains_key("occurred_at")
        && let Ok(text) = at.format(&Rfc3339)
    {
        fields.insert("occurred_at".to_owned(), Value::String(text));
    }
    let processed_at = stored_processed(at.provider, &kind, &payload).then_some(at.received_at);
    let event = InboundEvent {
        id: InboundEventId(deps.ids.uuid()),
        workspace_id: at.ws,
        provider: at.provider,
        capability_id,
        external_id,
        kind,
        payload,
        received_at: at.received_at,
        processed_at,
    };
    Ok(
        match repos.inbound_events().insert_if_new(event, raw).await? {
            Some(id) => Delivery::Stored(id),
            None => Delivery::Duplicate,
        },
    )
}

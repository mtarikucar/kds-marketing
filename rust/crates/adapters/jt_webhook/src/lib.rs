//! The webhook gate (spec §4.4, §11): where providers call the system, and where a commercial
//! email's recipient follows its public links ([`links`]). An inbound HTTP adapter beside the
//! panel's: `jeeta serve` merges [`router`] into its server at `/hooks/*`, `/u/*`, `/c/*` and `/s/*`,
//! outside the panel's session and request-header checks (a provider or a recipient holds no
//! session) but inside the server's security headers and access log, which names a route by its
//! template, so no hook token or link MAC reaches the log.
//!
//! | Route | Answers |
//! |---|---|
//! | `GET /hooks/meta` | Meta's verification: the `hub.challenge` as `text/plain` when `hub.mode` is `subscribe` and `hub.verify_token` is the platform's (constant time); else `403`; `404` while no Meta app is configured |
//! | `POST /hooks/meta` | `200 EVENT_RECEIVED` once every event is stored or dropped; see **Meta** below |
//! | `POST /hooks/netgsm/{workspace_id}/{token}/{purpose}` | `202` once every event is stored; see **NetGSM** below |
//! | `POST /hooks/tiktok` | `200` once the event is stored or dropped; see **TikTok** below |
//! | `POST /hooks/tiktok_dm` | `200` once the delivery is routed or dropped; see **TikTok direct messages** below |
//! | `POST /hooks/telegram/{workspace_id}/{bot_id}` | `200` once the update is stored or dropped; see **Telegram** below |
//! | `POST /hooks/verimor/{workspace_id}/{token}` | `200` once the event is stored or dropped; see **Verimor** below |
//! | `GET`, `POST /u/{workspace_id}/{token}/{mac}` | a commercial email's one-click unsubscribe; see [`links`] |
//! | `GET`, `HEAD /c/{workspace_id}/{token}/{link}/{mac}` | an outreach email's click redirect; see [`links`] |
//! | `GET`, `POST /hooks/paytr/pay/{order_id}`, `POST /hooks/paytr`, `POST /hooks/paytr/transfer` | the payment of a showcase module; see [`pay`] |
//! | `GET`, `POST /s/{token}` | the line on a business's own site and what it counts; see [`site`] |
//!
//! **Meta** (synchronous: a delivery is answered only after its events are stored, so a lost
//! answer is a redelivery, never a lost event): no Meta app configured, or no
//! `X-Hub-Signature-256` header, is `401` before the body is read; a body over
//! [`META_BODY_LIMIT`] (3 MB) is `413`; the signature is checked over the raw body before
//! anything is parsed, with the Meta app's secret and, when the platform's Instagram app is
//! configured, with its secret too (Instagram Login webhooks are signed with it), each in
//! constant time: either one signing it passes, neither is `401` with nothing stored. Each event is then
//! routed by its account across workspaces and stored in the one workspace that holds the
//! account connected (`jt_app::usecases::webhook::receive_for_accounts`), while that workspace is
//! active or awaits payment; an event no workspace holds connected (Review Focus 1), or whose
//! workspace is suspended, is dropped with nothing written, with a warning naming only the
//! provider, the reason (`unrouted` or `inactive`), the kind of account and how many (one warning
//! per reason, kind and delivery), and counted ([`counters`]`().unrouted_meta`, both reasons). A
//! comment for a capability whose comments are not enabled
//! (`jt_app::usecases::inbox::public::comments_enabled`) is dropped the same way, warned once per
//! delivery with the provider, the reason (`comments_not_enabled`) and how many, and counted
//! apart ([`counters`]`().disabled_meta`).
//! Each workspace keeps, beside the first event it newly stores, only its own part of the body
//! (`jt_meta::scoped_body`: the entries, and of a WhatsApp entry the changes, its events came
//! from; the body as received when that is all of it): one body batching several workspaces'
//! accounts leaves none of them another's items, and an item no workspace took is kept nowhere. A
//! signed body that is not a webhook the parser knows is
//! acknowledged, counted and stored as nothing (Meta would only redeliver it). A database
//! failure is `500`: Meta redelivers. A successful parse with entries but no routable event
//! increments the operational `unresolved` counter once per request and keeps nothing.
//!
//! **NetGSM** (unsigned: the URL carries the workspace's token per purpose): a path segment that
//! does not decode, an unknown purpose, a malformed workspace id, a token that is not the
//! workspace's for the purpose (constant time), and a workspace that does not exist or is
//! suspended are all a bare `404`, before the body is read and with nothing stored, so a refusal
//! reveals nothing (an active workspace and one awaiting payment take their events, as Meta's
//! routing does). A body over
//! [`NETGSM_BODY_LIMIT`] is `413`. A body the parser cannot read is `202` with nothing stored,
//! a warning (the purpose only) and a count ([`counters`]`().unparseable_netgsm`): NetGSM retries
//! anything else, and retrying cannot improve it. The events are stored synchronously in the
//! URL's workspace (`receive_netgsm`), the body kept as received (it names that workspace alone);
//! a database failure is `503`, which NetGSM redelivers. An authenticated callback whose parse
//! yields no events is also counted once as operational `unresolved`, with `202` unchanged.
//!
//! **TikTok** (synchronous, as Meta's: the event is answered only once it is stored; TikTok
//! retries anything but a `200` for up to 72 hours, <https://developers.tiktok.com/doc/webhooks-overview>):
//! no TikTok app configured, or no `TikTok-Signature` header, is `401` before the body is read; a
//! body over [`TIKTOK_BODY_LIMIT`] is `413`; the signature is checked over the raw body before
//! anything is parsed (`jt_connector::tiktok_signature_ok`: HMAC-SHA256 under the app's client
//! secret over `"{t}.{body}"`, constant time, `t` within
//! `jt_connector::TIKTOK_SIGNATURE_TOLERANCE` of now, either way): a bad or stale one is `401`
//! with nothing stored. Every `401` is counted ([`counters`]`().rejected_tiktok`) and warned of
//! at most once a minute, naming only why (`no_app`, `missing_header`, `malformed`, `mismatch`,
//! `stale`). A signed body the parser does not know is `200`, counted
//! ([`counters`]`().unparseable_tiktok`) and stored as nothing, as is one naming another client
//! key, and one about an account no workspace holds connected or whose workspace is suspended
//! (counted as `unrouted_tiktok`, a warning naming only the reason and TikTok's event name). An
//! event routed by its open id is stored once in that workspace with its body, and takes its
//! effect there (`jt_app::usecases::webhook::receive_tiktok`); once answered, a post it says
//! moved is read back in a task of its own (`webhook::spawn_resolve`). A database failure is
//! `500`: TikTok redelivers.
//!
//! **TikTok direct messages** (the Business Messaging app's webhooks, `/hooks/tiktok_dm`; TikTok
//! documents no signature for them, `jt_app::usecases::inbox::tiktok`): no TikTok Business
//! Messaging app configured is `401` before the body is read; a body over [`TIKTOK_BODY_LIMIT`]
//! is `413`; a `TikTok-Signature` header, when one comes, is checked over the raw body before
//! anything is parsed, as the posting app's (HMAC-SHA256 under the messaging app's secret,
//! `jt_connector::TIKTOK_SIGNATURE_TOLERANCE`). Since a delivery is only ever a hint (nothing of it
//! is taken but the account and the conversation to read back with the account's own token), a
//! signature that is malformed, not the body's or stale does not refuse it: it is taken as an
//! unsigned one, counted ([`counters`]`().badly_signed_tiktok_dm`) and warned of at most once a
//! minute, so a secret rotated at TikTok, or a signing scheme TikTok changed, never drops real
//! messages. A delivery without the header is counted ([`counters`]`().unsigned_tiktok_dm`, a line
//! a minute). With [`TIKTOK_DM_REQUIRE_SIGNATURE`] on (off in this build), a delivery without a
//! valid signature is `401` instead, counted ([`counters`]`().rejected_tiktok_dm`, as a missing
//! app is) and warned of at most once a minute. Nothing of a delivery is stored, neither an event
//! nor its body: it only names the account (`user_openid`) and, for a message event
//! (`jt_tiktok::webhook_dm`), the conversation to read back. A body the parser does not know, one
//! naming another app, an event that names no conversation (a read receipt, a message from the
//! EEA, a setting's change) and an account no active workspace holds connected and verified are
//! `200`, counted ([`counters`]`().dropped_tiktok_dm`) and dropped. Otherwise the conversation is
//! read back from TikTok with the account's own token in a task of its own, once answered
//! (`jt_app::usecases::inbox::tiktok::spawn_read_back`: at most a few at once, one per
//! conversation, at most `MAX_HINT_READS_PER_MINUTE` a minute per account), its messages stored
//! once each; a hint past those bounds is `200`, counted ([`counters`]`().throttled_tiktok_dm`) and
//! dropped (the poll reads its conversation). A database failure while routing is `500`: TikTok
//! redelivers.
//!
//! **Telegram** (a workspace's own bot; synchronous: an update is answered only once it is
//! stored, and Telegram redelivers anything but a `2xx`): the URL names the workspace and the
//! bot, and the delivery must carry the bot's secret in `X-Telegram-Bot-Api-Secret-Token`
//! (`jt_connector::telegram_hook_secret`, computed from the bot's sealed token, constant time;
//! `jt_app::usecases::webhook::telegram_hook_open`). A path segment that does not decode, a
//! malformed workspace or bot id, a missing or wrong secret, a workspace that does not exist or is
//! suspended and a bot it does not hold connected are all a bare `404`, before the body is read
//! and with nothing stored. A body over [`TELEGRAM_BODY_LIMIT`] is `413`. An update the inbox does
//! not take (an edit, a group's or channel's message, a bot's, another kind of update) or cannot
//! read is `200`, counted ([`counters`]`().dropped_telegram`) and stored as nothing. A private
//! message is stored once in that workspace, attached to the bot's capability, its body beside it
//! (`jt_telegram::update`, `webhook::receive_telegram`). A database failure is `503`: Telegram
//! redelivers.
//!
//! **Verimor** (a workspace's cloud PBX; the connection writes the address there): the URL names
//! the workspace and holds the token of the PBX's key (`jt_connector::verimor_hook_token`,
//! computed from the sealed key, constant time; `webhook::verimor_hook_open`). An empty delivery,
//! which Verimor tries every address with before it takes it, is `200` with nothing looked up or
//! stored. A body over [`VERIMOR_BODY_LIMIT`] is `413`. A malformed address, a wrong token, a
//! workspace that does not exist or is suspended and a line it does not hold connected are all a
//! bare `404`. An event the inbox does not take (`jt_verimor::event`) is `200`, counted
//! ([`counters`]`().dropped_verimor`). Any other is stored once, attached to the line it names. A
//! database failure is `503`; the call's record, read every hour and while a rep's call is on,
//! tells of what was not delivered.
//!
//! Replays store nothing new (Review Focus 2): events are unique per workspace, provider and
//! provider id (TikTok's: the event's identity, `jt_tiktok::webhook`). No answer, log line or
//! counter carries a body, an account id, a signature or a secret.

pub mod links;
mod meta;
mod netgsm;
pub mod pay;
mod raw;
pub mod site;
mod telegram;
mod tiktok;
mod tiktok_dm;
mod verimor;

pub use tiktok_dm::TIKTOK_DM_REQUIRE_SIGNATURE;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::routing::{get, post};
use jt_app::usecases::Deps;
use jt_app::usecases::showcase_sales::{PAY_PATH, PAYMENT_HOOK_PATH, TRANSFER_HOOK_PATH};
use jt_app::usecases::webhook::{
    META_HOOK_PATH, NETGSM_HOOK_PATH, TELEGRAM_HOOK_PATH, TIKTOK_DM_HOOK_PATH, TIKTOK_HOOK_PATH,
    VERIMOR_HOOK_PATH,
};

/// The largest Meta delivery read (WhatsApp Cloud API payloads reach 3 MB); a larger one is
/// `413`.
pub const META_BODY_LIMIT: usize = 3 * 1024 * 1024;
/// The largest NetGSM callback body read; a larger one is `413`.
pub const NETGSM_BODY_LIMIT: usize = 256 * 1024;
/// The largest TikTok delivery read (one event, a few hundred bytes); a larger one is `413`.
pub const TIKTOK_BODY_LIMIT: usize = 64 * 1024;
/// The largest Telegram update read (one message, a few kilobytes); a larger one is `413`.
pub const TELEGRAM_BODY_LIMIT: usize = 256 * 1024;
/// The largest Verimor event read (a form of some twenty fields); a larger one is `413`.
pub const VERIMOR_BODY_LIMIT: usize = 64 * 1024;

/// Meta events dropped because no workspace holds their account connected, or because the one
/// that does is suspended.
static UNROUTED_META: AtomicU64 = AtomicU64::new(0);
/// Meta comment events dropped because their capability's comments are not enabled.
static DISABLED_META: AtomicU64 = AtomicU64::new(0);
/// Signed Meta bodies the parser does not know.
static UNPARSEABLE_META: AtomicU64 = AtomicU64::new(0);
/// NetGSM callback bodies the parser cannot read.
static UNPARSEABLE_NETGSM: AtomicU64 = AtomicU64::new(0);
/// TikTok events dropped: naming another client key, an account no workspace holds connected, or
/// one of a suspended workspace.
static UNROUTED_TIKTOK: AtomicU64 = AtomicU64::new(0);
/// Signed TikTok bodies the parser does not know.
static UNPARSEABLE_TIKTOK: AtomicU64 = AtomicU64::new(0);
/// TikTok deliveries refused before anything was stored (`401`): no app, no signature header, or
/// a signature malformed, not the body's, or stale.
static REJECTED_TIKTOK: AtomicU64 = AtomicU64::new(0);
/// TikTok direct message deliveries refused (`401`): no messaging app, or (with
/// [`TIKTOK_DM_REQUIRE_SIGNATURE`] on) no valid signature.
static REJECTED_TIKTOK_DM: AtomicU64 = AtomicU64::new(0);
/// TikTok direct message deliveries that came without a signature header (each only a hint).
static UNSIGNED_TIKTOK_DM: AtomicU64 = AtomicU64::new(0);
/// TikTok direct message deliveries whose signature header was malformed, not the body's, or
/// stale, taken as unsigned hints all the same.
static BADLY_SIGNED_TIKTOK_DM: AtomicU64 = AtomicU64::new(0);
/// TikTok direct message deliveries acknowledged and dropped: unparseable, for another app,
/// naming no conversation, or for an account no active workspace holds connected.
static DROPPED_TIKTOK_DM: AtomicU64 = AtomicU64::new(0);
/// TikTok direct message hints dropped before a read-back: the account's read-backs of the minute
/// spent, or the read-backs full.
static THROTTLED_TIKTOK_DM: AtomicU64 = AtomicU64::new(0);

/// Telegram updates acknowledged and dropped: not a private message the inbox takes, or one the
/// parser cannot read.
static DROPPED_TELEGRAM: AtomicU64 = AtomicU64::new(0);
/// Verimor events acknowledged and dropped: not a call the inbox takes, or one the parser cannot
/// read.
static DROPPED_VERIMOR: AtomicU64 = AtomicU64::new(0);

/// What the gate has dropped since the process started (process metrics: they reset at every
/// start and are never stored).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Meta events dropped: for an account no workspace holds connected, or of a suspended
    /// workspace.
    pub unrouted_meta: u64,
    /// Meta comment events dropped: their capability's comments are not enabled (the platform's
    /// comment flag is off, or the grant lacks the comment scopes).
    pub disabled_meta: u64,
    /// Signed Meta bodies that are not a webhook the parser knows.
    pub unparseable_meta: u64,
    /// NetGSM callback bodies the parser cannot read.
    pub unparseable_netgsm: u64,
    /// TikTok events dropped: naming another client key, for an account no workspace holds
    /// connected, or of a suspended workspace.
    pub unrouted_tiktok: u64,
    /// Signed TikTok bodies that are not a webhook the parser knows.
    pub unparseable_tiktok: u64,
    /// TikTok deliveries refused (`401`): no TikTok app, no signature header, a signature
    /// malformed, not the body's, or stale.
    pub rejected_tiktok: u64,
    /// TikTok direct message deliveries refused (`401`): no messaging app, or (with
    /// [`TIKTOK_DM_REQUIRE_SIGNATURE`] on) no valid signature.
    pub rejected_tiktok_dm: u64,
    /// TikTok direct message deliveries that came without a signature header.
    pub unsigned_tiktok_dm: u64,
    /// TikTok direct message deliveries whose signature was malformed, not the body's, or stale
    /// (taken as unsigned hints).
    pub badly_signed_tiktok_dm: u64,
    /// TikTok direct message deliveries acknowledged and dropped.
    pub dropped_tiktok_dm: u64,
    /// TikTok direct message hints dropped before a read-back (an account's minute spent, or the
    /// read-backs full).
    pub throttled_tiktok_dm: u64,
    /// Telegram updates acknowledged and dropped (not a private message the inbox takes, or one
    /// the parser cannot read).
    pub dropped_telegram: u64,
    /// Verimor events acknowledged and dropped (not a call the inbox takes, or one the parser
    /// cannot read).
    pub dropped_verimor: u64,
}

/// The counters now.
pub fn counters() -> Counters {
    Counters {
        unrouted_meta: UNROUTED_META.load(Ordering::Relaxed),
        disabled_meta: DISABLED_META.load(Ordering::Relaxed),
        unparseable_meta: UNPARSEABLE_META.load(Ordering::Relaxed),
        unparseable_netgsm: UNPARSEABLE_NETGSM.load(Ordering::Relaxed),
        unrouted_tiktok: UNROUTED_TIKTOK.load(Ordering::Relaxed),
        unparseable_tiktok: UNPARSEABLE_TIKTOK.load(Ordering::Relaxed),
        rejected_tiktok: REJECTED_TIKTOK.load(Ordering::Relaxed),
        rejected_tiktok_dm: REJECTED_TIKTOK_DM.load(Ordering::Relaxed),
        unsigned_tiktok_dm: UNSIGNED_TIKTOK_DM.load(Ordering::Relaxed),
        badly_signed_tiktok_dm: BADLY_SIGNED_TIKTOK_DM.load(Ordering::Relaxed),
        dropped_tiktok_dm: DROPPED_TIKTOK_DM.load(Ordering::Relaxed),
        throttled_tiktok_dm: THROTTLED_TIKTOK_DM.load(Ordering::Relaxed),
        dropped_telegram: DROPPED_TELEGRAM.load(Ordering::Relaxed),
        dropped_verimor: DROPPED_VERIMOR.load(Ordering::Relaxed),
    }
}

/// What the gate's routes share: the ports, as the panel and the MCP endpoint get them.
#[derive(Clone)]
pub struct WebhookState {
    pub deps: Arc<Deps>,
}

/// The gate's routes (see the crate docs), with no fallback of their own, so the server's router
/// they are merged into keeps its own.
pub fn router(state: WebhookState) -> Router {
    Router::new()
        .route(META_HOOK_PATH, get(meta::verify).post(meta::receive))
        .route(
            &format!("{NETGSM_HOOK_PATH}/{{workspace_id}}/{{token}}/{{purpose}}"),
            post(netgsm::receive),
        )
        .route(TIKTOK_HOOK_PATH, post(tiktok::receive))
        .route(TIKTOK_DM_HOOK_PATH, post(tiktok_dm::receive))
        .route(
            &format!("{TELEGRAM_HOOK_PATH}/{{workspace_id}}/{{bot_id}}"),
            post(telegram::receive),
        )
        .route(
            &format!("{VERIMOR_HOOK_PATH}/{{workspace_id}}/{{token}}"),
            post(verimor::receive),
        )
        .route(
            links::UNSUBSCRIBE_ROUTE,
            get(links::unsubscribe_page).post(links::unsubscribe),
        )
        .route(links::CLICK_ROUTE, get(links::click))
        .route(
            &format!("{PAY_PATH}/{{order_id}}"),
            get(pay::show).post(pay::open),
        )
        .route(PAYMENT_HOOK_PATH, post(pay::payment))
        .route(TRANSFER_HOOK_PATH, post(pay::transfer))
        .route(site::SITE_ROUTE, get(site::script).post(site::hit))
        .with_state(state)
}

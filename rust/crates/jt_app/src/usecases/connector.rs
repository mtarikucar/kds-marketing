//! Connecting the workspace's accounts through their providers (spec §4.2 rule 1, §6.1, §6.4):
//! `connector.start_oauth`, `connector.complete_oauth`, `connector.confirm_assets`,
//! `connector.set_credentials`, `connector.probe`, `connector.health`, `connector.reconnect`,
//! and `connector.hooks`, the webhook addresses the owner registers at the providers
//! ([`hooks`]).
//!
//! **Two ways in.** Meta and X accounts connect through the platform's provider apps by OAuth: a
//! flow starts ([`start_oauth`], or [`reconnect`] for a capability whose login expired), the
//! provider sends the owner's browser back with a code ([`complete_oauth`], the panel's callback
//! route), and the owner chooses which of the assets the account reaches become capabilities
//! ([`confirm_assets`]); a capability declared before it was connected is connected through a
//! flow bound to it ([`reconnect`]), so the first chosen asset becomes it. NetGSM lines, and a pasted Meta token, are entered by hand
//! ([`set_credentials`]); X has no manual way in.
//!
//! **The OAuth state** is signed with the workspace's MAC key for [`OAUTH_STATE_PURPOSE`] and
//! carries nothing secret; it is accepted for [`STATE_TTL`] after it was issued, only from a
//! session whose current workspace is the one that started it, and only once: the flow is found
//! by the state's hash, and a flow that already holds its assets (or was confirmed and deleted)
//! refuses it. Every refusal of a state is `FORBIDDEN` (Review Focus 4). The PKCE verifier of an
//! X flow is sealed with the flow and never travels in the state or the URL.
//!
//! **Credentials are sealed** (`SecretBox`) into the capability's sealed configuration, and the
//! assets of a flow, credentials included, into the flow until it is confirmed. No answer, ledger
//! entry, log line or `Debug` output holds a token, a password, a code or sealed bytes;
//! `connector_public` holds only the non-secret facts, under these keys:
//!
//! - `provider`: the provider's key; `name`: the provider's name of the account, when it has one;
//! - `hosts`: the hosts its adapter reaches ([`crate::ports::connectors::Connector::hosts`]),
//!   which the workspace's tenant tier is given once the change is committed;
//! - `access`: `Credential::redact_for_public` of the sealed credential (its kind, and for an
//!   OAuth token its `expires_at` and `scopes`), written when it is sealed, so the token's expiry
//!   is read without opening anything ([`health`]); and `app`, the app that issued the
//!   credential (`meta`, `instagram` or `x`), which a reconnection signs in with again and a
//!   token renewal keeps: for an OAuth flow's, the app that flow signed in with; a pasted Meta
//!   token names `meta`; hand-entered NetGSM credentials name no app;
//! - `asset`: the provider's public facts of an asset connected through OAuth;
//! - `health`: the last probe, `{ok, at, latency_ms, error_kind, reason}` (`reason` the failure
//!   line of [`crate::usecases::failure::failure_reason`]), and `on_connected_error` while
//!   the adapter's connection step last failed (see below); `facts`: what the last successful
//!   probe reported;
//! - `reconnect_required`: `true` once a probe found the login no longer accepted (`Auth`),
//!   `false` again whenever a fresh credential is sealed, after a successful probe, and on
//!   retirement.
//!
//! (Every key is chosen so `connector_public` accepts it: it refuses every key that looks like a
//! secret's name, any containing `auth` or `credential` among them.) What a provider reports (an
//! asset's public facts, a probe's facts) is screened the same way before it is shown or stored:
//! a key that looks like a secret's name is dropped, at any depth.
//!
//! **The connection step.** Once a credential is sealed for a capability (assets confirmed,
//! credentials entered by hand), the adapter's [`Connector::on_connected`] runs with it, before
//! the probe: the provider-side steps of a new connection, such as subscribing a Facebook Page to
//! the platform app's webhooks. What it reports is merged into `connector_public` (screened, and
//! never over a connector-owned key nor over `hosts`, `name` or `external_id`); a failure is never
//! fatal: the connection stands, and the redacted failure is kept in
//! `connector_public.health.on_connected_error` until the step next runs and succeeds. A plain
//! probe never runs it.
//!
//! **Probes** are the system's own trial call, the only way a connector capability is verified
//! (spec §6.4). A probe binds the account: a successful probe counts only when it names, as a
//! string in `facts.account_id`, the identity the credential itself authenticates as (see
//! [`crate::ports::connectors::Connector::probe`]), and that is the capability's external id, or,
//! for a capability without one, an account no other live capability of its kind holds (which the
//! capability then takes). Anything else, no account named included, counts as `Permission`
//! "account mismatch", so a credential can never verify an account it has not shown to be its
//! own. Binding a capability to another account (`rebind_account`) first drops its
//! verification. The run is logged ([`crate::ports::ProbeRunRepo`]), the status follows
//! [`jt_connector::status_after_probe`], and `connector.probe` is written only when the status
//! changed.
//!
//! **Gates.** Every use case here is exempt from the strategy gate (connecting accounts is part
//! of the consultation's prerequisites) and subject to the workspace-status check. Changes need
//! `capabilities.manage`; probing and reading health need `workspace.read` (an agent checks its
//! hands with them).
//!
//! **Locks and the network.** A change of an existing capability locks it first
//! (`CapabilityRepo::lock`), and a change of a flow locks the flow (`OAuthPendingRepo::lock`).
//! A probe, and entering credentials for an existing capability, call the provider while holding
//! the capability's lock, so a concurrent change of the capability waits for the probe's verdict
//! instead of having it written over a newer credential. Completing a flow calls the provider
//! with no transaction open and locks the flow only to store what it found.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use jt_capability::{
    Capability, CapabilityId, CapabilityKind, EffectiveStatus, Evidence, MAX_EXTERNAL_ID_CHARS,
    MAX_NAME_CHARS, NewCapability, RESERVED_PUBLIC_KEYS, Reach, StoredStatus, effective_status,
    is_secret_looking_key,
};
use jt_connector::{
    ConnectorError, Credential, NetgsmPurpose, OAuthState, PBX_KINDS, ProbeResult, Provider,
    STATE_TTL, netsipp_account, pkce_challenge_s256, provider_for_kind, redact_reason,
    status_after_probe,
};
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

use super::auth::{self, Principal};
use super::capabilities::{
    CapabilityOut, account_taken, append, capability_error, checked_external_id,
    checked_external_id_of, find, locked, not_retired, version_in_force,
};
use super::webhook::{
    META_HOOK_PATH, NETGSM_HOOK_PATH, TIKTOK_DM_HOOK_PATH, TIKTOK_HOOK_PATH, netgsm_hook_token,
};
use super::{Deps, acting_user, copies, hash_token, invalid, nothing_to_change};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
pub use crate::ports::connectors::OAuthCallback;
use crate::ports::connectors::{
    Asset, AssetPublic, Connector, OAuthApp, OAuthFlow, PlatformAppConfig, Url,
};
use crate::ports::{
    CapabilityFilter, Masked, OAuthPendingId, OAuthPendingRow, ProbeRun, ProbeRunId, TenantRepos,
};

/// The purpose of the workspace MAC key that signs OAuth states
/// ([`crate::ports::SecretBox::hmac_key`]).
pub const OAUTH_STATE_PURPOSE: &str = "oauth-state";

/// Where a provider sends the owner's browser back to, under the public base URL, followed by
/// `/{callback}` ([`OAuthCallback::key`]: the app the flow signs in with): the redirect URI of
/// every flow. It is the panel's page, not the API: the page reads `state` and `code` from its
/// address and calls the callback route (`GET /api/connectors/oauth/callback/{callback}`) itself,
/// a same-site request that carries the session cookie (`SameSite=Strict`), which the provider's
/// cross-site redirect would not.
pub const OAUTH_CALLBACK_PATH: &str = "/oauth/callback";

/// How long a started flow can be confirmed. Its state is accepted for [`STATE_TTL`] only (the
/// time to sign in at the provider); the owner then has the rest of this time to choose assets.
pub const PENDING_TTL: Duration = Duration::minutes(30);

/// The longest secret (a password, a pasted token) entered by hand, in characters.
pub const MAX_SECRET_CHARS: usize = 4_096;

/// The longest other credential field (a user code, a sender name, a trunk), in characters.
pub const MAX_CREDENTIAL_FIELD_CHARS: usize = 256;

/// The random bytes of a PKCE code verifier (64 characters in base64url).
const PKCE_VERIFIER_BYTES: usize = 48;

/// The random bytes behind an OAuth state's nonce.
const NONCE_BYTES: usize = 16;

/// The most accounts a refused sign-in names.
const MAX_NAMED_ACCOUNTS: usize = 5;
/// The `connector_public` key of the reconnection flag.
pub(crate) const RECONNECT_REQUIRED: &str = "reconnect_required";

/// The key, inside `connector_public.health`, of the connection step's last failure.
const ON_CONNECTED_ERROR: &str = "on_connected_error";
/// The `connector_public` key naming the app ([`OAuthCallback::key`]) of the login an Instagram
/// account left behind, while that login's webhook subscription is not known to have ended: the
/// webhooks only that app signs are then dropped ([`superseded_login`]).
const SUPERSEDED_LOGIN: &str = "superseded_login";
/// The kind an Instagram Unified Login credential's public facts name (`Credential::kind`).
const UNIFIED_CREDENTIAL: &str = "instagram_account";

/// The `connector_public` keys of the connection itself, which the facts of the connection step
/// never write (beside [`RESERVED_PUBLIC_KEYS`]; a key such as `kind_key` is screened out as
/// secret-looking anyway).
const CONNECTION_KEYS: &[&str] = &["hosts", "name", "external_id"];

/// The `connector_public` keys that describe the account a capability is bound to, dropped when
/// it is bound to another ([`rebind_account`]): the last probe, the probe's facts, the OAuth
/// asset's facts, the account, and the sharing of a WhatsApp Business app's data
/// (`super::whatsapp_app::BUSINESS_APP`), and the login the account left behind.
const OLD_ACCOUNT_FACTS: &[&str] = &[
    "health",
    "facts",
    "asset",
    "account",
    "business_app",
    SUPERSEDED_LOGIN,
];

const NO_SUCH_FLOW: &str = "no such pending connection";
const APP_NOT_CONFIGURED: &str = "provider app not configured";
const PRODUCT_NOT_ENABLED: &str = "provider product not enabled";

/// The LinkedIn kind whose flows need the organization scopes ([`LinkedinApp::organization_scopes`]).
///
/// [`LinkedinApp::organization_scopes`]: crate::ports::connectors::LinkedinApp::organization_scopes
const LINKEDIN_PAGE: &str = "linkedin_page";
/// The LinkedIn kind whose flows need the ad scopes ([`LinkedinApp::ad_scopes`]).
///
/// [`LinkedinApp::ad_scopes`]: crate::ports::connectors::LinkedinApp::ad_scopes
const LINKEDIN_ADS: &str = "linkedin_ads";
/// The X kind whose flows need the ad scopes ([`XApp::ad_scopes`]).
///
/// [`XApp::ad_scopes`]: crate::ports::connectors::XApp::ad_scopes
const X_ADS: &str = "x_ads";
/// The Meta kind of an Instagram account's direct messages, which Instagram Login reaches only
/// with the Instagram app's message scope ([`InstagramApp::message_scopes`]).
///
/// [`InstagramApp::message_scopes`]: crate::ports::connectors::InstagramApp::message_scopes
const INSTAGRAM_DM: &str = "instagram_dm";
/// The Meta kind of an Instagram account itself (publishing, comments).
const INSTAGRAM: &str = "instagram";
/// A Facebook Page, and its Messenger conversations: one Page token serves both.
const FACEBOOK_PAGE: &str = "facebook_page";
const MESSENGER: &str = "messenger";
const PUBLIC_URL_NOT_CONFIGURED: &str = "public base url not configured";
const NO_ADAPTER: &str = "provider adapter not available";

// ---------------------------------------------------------------------------------------------
// Inputs and outputs
// ---------------------------------------------------------------------------------------------

/// What starting an OAuth flow takes: the kind of capability to connect (a Meta kind, `x`,
/// `tiktok`, `linkedin_member` or `linkedin_page`) and, optionally, a variant of its app's
/// sign-in (`flow`, [`OAuthFlow`]: `whatsapp_business_app` connects a `whatsapp_cloud` number
/// the business already uses in the WhatsApp Business app, which keeps working beside the Cloud
/// API). Without `flow`, the app's own sign-in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartOAuth {
    pub kind_key: String,
    #[serde(default)]
    pub flow: Option<OAuthFlow>,
}

/// A started OAuth flow: where to send the owner's browser (an agent hands it to the owner), the
/// flow's id, and until when the provider may call back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StartOut {
    pub authorize_url: String,
    pub pending_id: OAuthPendingId,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// The provider's callback: the callback it was addressed to (the redirect URI's last segment,
/// [`OAuthCallback`]), the `state` and `code` it sent back, and the signed-in user whose browser
/// brought them. `Debug` masks the state and the code.
pub struct CompleteOAuth<'a> {
    pub callback: OAuthCallback,
    pub state: String,
    pub code: String,
    pub principal: &'a Principal,
}

impl fmt::Debug for CompleteOAuth<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompleteOAuth")
            .field("callback", &self.callback)
            .field("state", &Masked)
            .field("code", &Masked)
            .field("user_id", &self.principal.user_id)
            .finish()
    }
}

/// The assets a completed flow found, as the owner chooses from them: never a credential.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PendingAssetsOut {
    /// Where the accounts are connected: the business, or the copy the sign-in was started for.
    pub workspace_id: WorkspaceId,
    pub pending_id: OAuthPendingId,
    pub assets: Vec<AssetPublic>,
}

/// The owner's choice of assets: their external ids, as [`PendingAssetsOut`] lists them. Each id
/// chooses every asset the flow found with it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmAssets {
    pub pending_id: OAuthPendingId,
    pub selected: Vec<String>,
}

/// Credentials entered by hand, one shape per credential (`kind`): the NetGSM SMS API sub-user
/// of an `sms_line`, the Netsantral user of a `netgsm_pbx`, the API key of a `verimor_pbx`, or a
/// Meta access token pasted for a
/// Meta kind (a Page token for `facebook_page`, a WhatsApp Cloud token for `whatsapp_cloud`, a
/// user token otherwise). Mirrors [`Credential`]'s shapes; X has none (it connects through OAuth
/// only). İYS attaches to an existing SMS line in its separate sealed slot.
///
/// Read strictly: an unknown shape or field is refused, and so is a field that is not a string,
/// without the refusal repeating any value. `Debug` masks the secrets.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CredentialInput {
    Mailbox {
        smtp_host: String,
        smtp_port: u16,
        imap_host: String,
        imap_port: u16,
        username: String,
        password: String,
        from_address: String,
        tls: jt_connector::MailTls,
    },
    NetgsmSms {
        usercode: String,
        password: String,
        msgheader: String,
    },
    NetgsmIys {
        usercode: String,
        password: String,
        brand_code: String,
    },
    NetgsmPbx {
        username: String,
        password: String,
        #[serde(default)]
        trunk: Option<String>,
        #[serde(default)]
        pbxnum: Option<String>,
    },
    MetaToken {
        access_token: String,
    },
    /// A shop's MCP endpoint (`https`, no user, query or fragment) and its bearer token, for a
    /// `shop_mcp` capability.
    McpBearer {
        endpoint: String,
        token: String,
    },
    /// A Telegram bot's token, as BotFather gives it (`<bot id>:<secret>`), for a `telegram`
    /// capability.
    TelegramBot {
        bot_token: String,
    },
    /// The key of an API user at Netsipp (NetGSM's cloud PBX) with the account's service number, and
    /// which of its outside lines the capability calls through, by name, for a `netsipp_pbx`
    /// capability. Without `trunk` the account's lines are read with the key: its only one is
    /// taken, several are refused with the list to choose from (`number_needed`).
    NetsippPbx {
        service: String,
        key: String,
        #[serde(default)]
        trunk: Option<String>,
    },
    /// A Verimor cloud PBX's API key and which of its numbers the capability calls with, for a
    /// `verimor_pbx` capability. Without `number` the account's numbers are read with the key:
    /// its only one is taken, several are refused with the list to choose from (`number_needed`).
    VerimorPbx {
        key: String,
        #[serde(default)]
        number: Option<String>,
    },
}

impl CredentialInput {
    /// The shape's key, e.g. `"netgsm_sms"`.
    pub fn kind(&self) -> &'static str {
        match self {
            CredentialInput::Mailbox { .. } => "mailbox",
            CredentialInput::NetgsmSms { .. } => "netgsm_sms",
            CredentialInput::NetgsmIys { .. } => "netgsm_iys",
            CredentialInput::NetgsmPbx { .. } => "netgsm_pbx",
            CredentialInput::MetaToken { .. } => "meta_token",
            CredentialInput::McpBearer { .. } => "mcp_bearer",
            CredentialInput::TelegramBot { .. } => "telegram_bot",
            CredentialInput::NetsippPbx { .. } => "netsipp_pbx",
            CredentialInput::VerimorPbx { .. } => "verimor_pbx",
        }
    }

    /// The shop's endpoint, for an `McpBearer` credential.
    fn endpoint(&self) -> Option<&str> {
        match self {
            CredentialInput::McpBearer { endpoint, .. } => Some(endpoint),
            _ => None,
        }
    }

    /// The account the credential itself names, which its capability is then held by: a shop's
    /// endpoint, a Verimor line's number, a Netsipp line's service number and name. A new one binds the capability to another account.
    fn account(&self) -> Option<String> {
        match self {
            CredentialInput::McpBearer { endpoint, .. } => Some(endpoint.clone()),
            CredentialInput::VerimorPbx { number, .. } => number.clone(),
            CredentialInput::NetsippPbx { service, trunk, .. } => {
                trunk.as_deref().map(|t| netsipp_account(service, t))
            }
            _ => None,
        }
    }
}

impl fmt::Debug for CredentialInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CredentialInput::Mailbox { .. } => f
                .debug_struct("Mailbox")
                .field("credential", &Masked)
                .finish(),
            CredentialInput::NetgsmSms {
                usercode,
                msgheader,
                ..
            } => f
                .debug_struct("NetgsmSms")
                .field("usercode", usercode)
                .field("password", &Masked)
                .field("msgheader", msgheader)
                .finish(),
            CredentialInput::NetgsmIys { .. } => f
                .debug_struct("NetgsmIys")
                .field("credential", &Masked)
                .finish(),
            CredentialInput::NetgsmPbx {
                username,
                trunk,
                pbxnum,
                ..
            } => f
                .debug_struct("NetgsmPbx")
                .field("username", username)
                .field("password", &Masked)
                .field("trunk", trunk)
                .field("pbxnum", pbxnum)
                .finish(),
            CredentialInput::MetaToken { .. } => f
                .debug_struct("MetaToken")
                .field("access_token", &Masked)
                .finish(),
            CredentialInput::TelegramBot { .. } => f
                .debug_struct("TelegramBot")
                .field("bot_token", &Masked)
                .finish(),
            CredentialInput::NetsippPbx { service, trunk, .. } => f
                .debug_struct("NetsippPbx")
                .field("service", service)
                .field("key", &Masked)
                .field("trunk", trunk)
                .finish(),
            CredentialInput::VerimorPbx { number, .. } => f
                .debug_struct("VerimorPbx")
                .field("key", &Masked)
                .field("number", number)
                .finish(),
            CredentialInput::McpBearer { endpoint, .. } => f
                .debug_struct("McpBearer")
                .field("endpoint", endpoint)
                .field("token", &Masked)
                .finish(),
        }
    }
}

/// What entering credentials by hand takes: the capability, either an existing one
/// (`capability_id`) or a new one (`kind_key` and `name`), the account it is expected to reach
/// (`external_id`, optional) and the credentials. From JSON, an unknown field is refused.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetCredentials {
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    #[serde(default)]
    pub kind_key: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    /// The provider's id of the account. Absent, the probe's account becomes it; given, the
    /// probe must reach exactly it.
    #[serde(default)]
    pub external_id: Option<String>,
    #[serde(deserialize_with = "credential_strict")]
    pub credential: CredentialInput,
}

/// A probe's outcome as it may be shown: never the credential, the reason redacted.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProbeResultPublic {
    pub ok: bool,
    pub latency_ms: u32,
    /// The `ConnectorError` kind of a failure, e.g. `"auth"`.
    pub error_kind: Option<String>,
    /// Why it failed, redacted when the error was built.
    pub error_reason: Option<String>,
    /// What a successful probe reported; `{}` for a failure.
    pub facts: Value,
}

/// A probe's outcome and the capability's stored status after it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProbeOut {
    pub result: ProbeResultPublic,
    pub status: StoredStatus,
}

/// One connector capability's health: its status now, its last probe, and when its token
/// expires, when the provider said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConnectorHealth {
    pub capability_id: CapabilityId,
    pub kind_key: String,
    pub name: String,
    /// The provider that serves its kind; `None` for a connector kind no provider serves yet.
    pub provider: Option<Provider>,
    pub status: EffectiveStatus,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_probe_at: Option<OffsetDateTime>,
    pub ok: Option<bool>,
    pub error_kind: Option<String>,
    /// Why the last probe failed: its failure line (`kind: provider: reason`, at most 300
    /// characters, redacted), `None` after a success or for a probe recorded before reasons
    /// were kept.
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub token_expires_at: Option<OffsetDateTime>,
    pub reconnect_required: bool,
    /// Whether it takes its comments, for a kind that has them (spec §9).
    pub comments: Option<super::inbox::public::CommentStatus>,
    /// Whether Studio can read its counters with the grant it holds, for a kind Studio publishes
    /// to (spec D29): `reconnect` when the grant lacks the read scope.
    pub measure: Option<MeasureStatus>,
    /// Whether the inbox can take its messages with the grant it holds, for a kind that carries
    /// a Meta account's direct messages; `None` for any other.
    pub messages: Option<MessageStatus>,
}

/// Whether a connector's grant lets the inbox read and answer its messages
/// ([`ConnectorHealth::messages`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    /// The grant holds the message permission, or records none to hold it against.
    On,
    /// It lacks it, whatever a probe of the account says: signing in again asks for it.
    Reconnect,
}

/// The message permissions of which a grant of `kind_key` needs one, for the kinds that carry a
/// Meta account's direct messages; none for another kind.
fn message_scopes(kind_key: &str) -> &'static [&'static str] {
    match kind_key {
        INSTAGRAM_DM => &[
            "instagram_manage_messages",
            "instagram_business_manage_messages",
        ],
        MESSENGER => &["pages_messaging"],
        _ => &[],
    }
}

/// `capability`'s [`MessageStatus`]; `None` for a kind that carries no direct messages, and for
/// one never connected. A grant that records no scopes (a pasted token's) is not known to lack
/// any.
fn message_status(capability: &Capability) -> Option<MessageStatus> {
    let needed = message_scopes(&capability.kind_key);
    if needed.is_empty() || !capability.connector_public["access"].is_object() {
        return None;
    }
    let scopes = recorded_scopes(capability);
    let reads = scopes.is_empty() || scopes.iter().any(|s| needed.contains(s));
    Some(if reads {
        MessageStatus::On
    } else {
        MessageStatus::Reconnect
    })
}

/// The scopes `capability`'s grant records (`connector_public.access.scopes`); none when it
/// records none.
fn recorded_scopes(capability: &Capability) -> Vec<&str> {
    capability.connector_public["access"]["scopes"]
        .as_array()
        .map(|scopes| scopes.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Whether Studio can read a connector's counters ([`ConnectorHealth::measure`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasureStatus {
    /// The grant holds a scope Studio reads with.
    On,
    /// It lacks one, or a Facebook Page's lacks `read_insights`, without which its followers are
    /// read but not its posts' views: reconnecting the account asks for it.
    Reconnect,
}

/// `capability`'s [`MeasureStatus`]; `None` for a kind Studio does not publish to.
fn measure_status(capability: &Capability) -> Option<MeasureStatus> {
    let reads = super::studio::chain::reads_counters(capability)?;
    let scopes = recorded_scopes(capability);
    let views = capability.kind_key != FACEBOOK_PAGE
        || scopes.is_empty()
        || scopes.contains(&"read_insights");
    Some(if reads && views {
        MeasureStatus::On
    } else {
        MeasureStatus::Reconnect
    })
}

/// Where the provider's webhooks for the workspace are to be delivered, to register at each
/// provider ([`hooks`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HooksOut {
    /// The platform's Meta webhook (one for every workspace: Meta signs each delivery and the
    /// system routes it by account), when the platform's Meta app is configured.
    pub meta: Option<MetaHook>,
    /// The workspace's NetGSM callback URL for each purpose, in [`NetgsmPurpose::all`]'s order.
    pub netgsm: Vec<NetgsmHook>,
    /// The platform's TikTok webhook (one for every workspace, as Meta's), when the platform's
    /// TikTok app is configured.
    pub tiktok: Option<TiktokHook>,
    /// The platform's TikTok Business Messaging webhook (one for every workspace: the system
    /// routes each delivery by its account), when the platform's TikTok Business Messaging app is
    /// configured. TikTok takes it by API, once per app (`docs/operations/tiktok-messaging.md`).
    pub tiktok_dm: Option<TiktokHook>,
}

/// The TikTok webhook's address, to be entered as the TikTok app's callback URL in TikTok's
/// developer portal (Webhooks), and the events it acts on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TiktokHook {
    pub url: String,
    pub events: Vec<String>,
}

/// The TikTok events the webhook acts on (`jt_tiktok::webhook`); any other is kept for the agent.
pub const TIKTOK_HOOK_EVENTS: &[&str] = &[
    "authorization.removed",
    "post.publish.failed",
    "post.publish.complete",
    "post.publish.inbox_delivered",
    "post.publish.publicly_available",
];

/// The TikTok Business Messaging events whose delivery has the conversation read back
/// (`webhook::tiktok_dm_hint`); any other is acknowledged and dropped.
pub const TIKTOK_DM_HOOK_EVENTS: &[&str] = &["im_receive_msg", "im_send_msg", "im_referral_msg"];

/// The Meta webhook's address and where its verify token is set. The token itself is never
/// shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MetaHook {
    pub url: String,
    /// [`VERIFY_TOKEN_HINT`].
    pub verify_token_hint: String,
}

/// One of the workspace's NetGSM callback URLs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NetgsmHook {
    /// The purpose's key: `mo`, `events`, `iys`, `voice-report`, `autocall-report` or `ivr`.
    pub purpose: String,
    pub url: String,
}

/// Where the Meta webhook's verify token is set, shown instead of the token.
pub const VERIFY_TOKEN_HINT: &str = "set in the Meta app dashboard";

// ---------------------------------------------------------------------------------------------
// Use cases
// ---------------------------------------------------------------------------------------------

/// Starts an OAuth flow to connect capabilities of kind `input.kind_key` and returns where to
/// send the owner's browser. Needs `capabilities.manage`.
///
/// The kind must be one OAuth connects (a Meta kind or `x`), else `VALIDATION` naming `kind_key`
/// (a NetGSM kind with `details.reason = "use_set_credentials"`). Then, in this order: the public
/// base URL must be configured, else `CONFLICT` "public base url not configured"
/// (`details.reason = "public_base_url_not_configured"`), whichever apps are configured; the
/// provider's app must be configured (`instagram` signs in with the Instagram app, the other Meta
/// kinds with the Meta app, `x` with the X app, `tiktok` with the TikTok app, the LinkedIn kinds
/// with the LinkedIn app; `instagram_dm` signs in with the Instagram app instead when its message
/// flag is on, `JEETA_INSTAGRAM_MESSAGE_SCOPES`, and the Meta app is not configured or the
/// workspace's Instagram account was connected through Instagram Login: such an account has no
/// Facebook Page to reach its messages through), else `CONFLICT` "provider app not configured"
/// (`details.reason = "provider_app_not_configured"`, `details.provider`); a `linkedin_page`
/// flow needs the LinkedIn app's organization scopes (`JEETA_LINKEDIN_ORG_SCOPES`, set once
/// LinkedIn approved the Community Management API), and an `instagram_dm` flow through Instagram
/// Login the Instagram app's message flag, else `CONFLICT` "provider product not enabled"
/// (`details.reason = "provider_product_not_enabled"`, `details.provider`); and its
/// adapter present, else `CONFLICT`. A `flow` must be one for the kind ([`OAuthFlow::kind_keys`]:
/// `whatsapp_business_app` for `whatsapp_cloud`), else `VALIDATION` naming `flow`, and
/// `whatsapp_business_app` needs the Meta app's WhatsApp Embedded Signup configuration
/// (`JEETA_META_WHATSAPP_CONFIG_ID`), else `CONFLICT` "provider product not enabled"
/// (`details.reason = "provider_product_not_enabled"`); the flow keeps it to its completion
/// ([`complete_oauth`] exchanges the code and lists the assets as it says). The state is signed
/// for the workspace and holds the provider, the
/// kind, the time and a nonce; for X a PKCE pair is made and its verifier sealed with the flow.
/// The redirect URI is the public base URL followed by [`OAUTH_CALLBACK_PATH`] and the key of the
/// flow's app ([`OAuthCallback`]: `meta`, `instagram`, `x`, `tiktok` or `linkedin`), and the
/// code exchange sends the
/// same one. `expires_at` is when the state stops being accepted ([`STATE_TTL`]).
///
/// Writes `connector.oauth_started` about the flow (`subject.kind = "oauth_pending"`, payload
/// `provider`, `kind_key`, and `flow` when one is run).
pub async fn start_oauth(deps: &Deps, ctx: &Ctx, input: StartOAuth) -> Result<StartOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    if input.flow.is_some_and(|flow| !flow.offered()) {
        return Err(invalid(
            "flow",
            "this sign-in is chosen by the platform: start the kind without a flow",
        ));
    }
    begin_oauth(deps, ctx, input.kind_key.trim(), None, input.flow).await
}

/// Completes the flow the provider called back for, and returns the assets it found for the
/// owner to choose from. The panel's callback route only: the signed-in user's current workspace
/// must be the one that started the flow, and they need `capabilities.manage` there.
///
/// Refused with `FORBIDDEN` (Review Focus 4), and the provider is not asked: no current
/// workspace; a state not signed for it, signed for another provider than `input.callback`'s,
/// malformed, or issued more than [`STATE_TTL`] ago; a flow that is unknown, expired, or already
/// completed (a state is used once), or whose app is not the one `input.callback` names (an
/// Instagram Login flow comes back to `instagram`, every other Meta flow to `meta`); a
/// reconnection whose capability was retired meanwhile. Then, as in [`start_oauth`], a missing
/// public base URL is `CONFLICT` before a missing app or adapter. Then the code is exchanged for
/// a credential, with the flow's own redirect URI, and the
/// account's assets are listed; a provider refusal (`Auth`, `Permission`, `Permanent`) is
/// `VALIDATION` with `details = {provider, provider_error, reason}`, and a busy or unreachable
/// provider (`Throttle`, `Transient`) `UPSTREAM_UNAVAILABLE` with
/// `details = {provider, retryable: true, retry_after_s?, reason}`, the reason redacted. Assets of
/// kinds the provider does not serve are dropped, each account is kept once per kind, and keys
/// that look like a secret's name are dropped from their public facts. A flow bound to a
/// capability ([`reconnect`]) keeps only that capability's account when it names one (its kind's
/// asset, and through Instagram Login the account's other kind too: `instagram` and
/// `instagram_dm` share the account's one token; through Facebook Login the account's other
/// kinds the workspace already connected); a declared capability that names none is
/// offered every asset. Either way an account that reaches no
/// asset of the capability's kind (or not its account) is `VALIDATION` with
/// `details.reason = "account_mismatch"`, naming the capability (`account`) and the accounts of
/// its kind the sign-in gave instead (`found`). A flow running a sign-in variant ([`OAuthFlow`])
/// exchanges the code and lists the assets as the variant says (`OAuthProvider::exchange_for`,
/// `OAuthProvider::list_assets_for`). Of two completions racing on one state, the one that
/// stores its assets second is `FORBIDDEN`, even after asking the provider (the flow is locked
/// and checked again before anything is stored).
///
/// The assets, credentials included, are sealed with the flow and their public facts stored
/// beside them. Writes `connector.oauth_completed` (payload `provider`, `assets`: how many).
pub async fn complete_oauth(
    deps: &Deps,
    input: CompleteOAuth<'_>,
) -> Result<PendingAssetsOut, AppError> {
    let CompleteOAuth {
        callback,
        state,
        code,
        principal,
    } = input;
    let standing = principal
        .current_workspace
        .ok_or_else(|| AppError::forbidden("no current workspace"))?;
    let now = deps.clock.now();
    // A copy's sign-in may come back in a tab of the business: it is completed in the copy, whose
    // own key signed the state (checked below).
    let named = OAuthState::workspace_named(&state).unwrap_or(standing);
    let (ws, principal) = copies::where_named(deps, principal, standing, named).await?;
    let ctx = auth::ctx_for(&principal, ws, now)?;
    ctx.require(Permission::CapabilitiesManage)?;
    let key = deps.seal.hmac_key(ws, OAUTH_STATE_PURPOSE)?;
    let signed = OAuthState::verify(&state, &key, now).map_err(|_| refused_state())?;
    if signed.workspace_id != ws || signed.provider != callback.provider() {
        return Err(refused_state());
    }

    // Read the flow in a bundle of its own: the provider is asked with no transaction open.
    let (flow, verifier, bound) = {
        let mut repos = deps.uow.tenant(ws).await?;
        let flow = repos
            .oauth_pending()
            .find_by_state_hash(&hash_token(&state))
            .await?
            .ok_or_else(refused_state)?;
        let usable = flow.expires_at >= now
            && flow.assets_sealed.is_none()
            && flow.provider == signed.provider
            && flow.kind_key == signed.kind_key
            && flow.app.provider() == flow.provider
            && flow.app == callback;
        if !usable {
            return Err(refused_state());
        }
        let verifier = match &flow.pkce_verifier_sealed {
            Some(sealed) => {
                let plain = deps.seal.open(ws, sealed)?;
                let text = std::str::from_utf8(&plain)
                    .map_err(|_| AppError::internal("the sealed PKCE verifier is not text"))?;
                Some(Zeroizing::new(text.to_owned()))
            }
            None => None,
        };
        let bound = match flow.capability_id {
            Some(id) => {
                let capability = find(repos.as_mut(), id).await?;
                if capability.status == StoredStatus::Retired {
                    return Err(refused_state());
                }
                let siblings = held_page_siblings(repos.as_mut(), &flow, &capability).await?;
                Some((capability, siblings))
            }
            None => None,
        };
        (flow, verifier, bound)
    };

    // The public base URL first, as when the flow started; then the app and its adapter.
    let redirect = callback_url(deps.apps.as_ref(), callback)?;
    let app = oauth_app(deps.apps.as_ref(), flow.app)
        .ok_or_else(|| app_not_configured(flow.provider, Some(flow.app)))?;
    let oauth = deps
        .connectors
        .oauth(flow.provider)
        .ok_or_else(|| AppError::conflict(NO_ADAPTER))?;
    let credential = oauth
        .exchange_for(
            &app,
            &redirect,
            &code,
            verifier.as_ref().map(|v| v.as_str()),
            flow.flow,
        )
        .await
        .map_err(|e| provider_error(flow.provider, e))?;
    let mut assets = oauth
        .list_assets_for(&credential, flow.flow)
        .await
        .map_err(|e| provider_error(flow.provider, e))?;
    // Page tokens are derived from this authenticated OAuth grant but have no scopes field
    // of their own. Preserve its trusted permission evidence through the sealed asset choice.
    let granted_scopes = match &credential {
        Credential::OAuth { scopes, .. } => scopes.clone(),
        _ => Vec::new(),
    };
    drop(credential);
    // Only kinds the provider serves, each account once per kind, no secret-looking facts.
    let mut seen = BTreeSet::new();
    assets.retain(|a| {
        provider_for_kind(&a.kind_key) == Some(flow.provider)
            && seen.insert((a.kind_key.clone(), a.external_id.clone()))
    });
    for asset in &mut assets {
        asset.public = screened(&asset.public);
        if matches!(asset.credential, Credential::PageToken { .. }) {
            let mut public = object(&asset.public);
            public.insert("granted_scopes".into(), json!(granted_scopes));
            asset.public = Value::Object(public);
        }
    }
    if let Some((capability, page_siblings)) = &bound {
        // What the sign-in gave of the capability's kind, for the refusal below.
        let found: Vec<String> = assets
            .iter()
            .filter(|a| a.kind_key == capability.kind_key)
            .map(|a| a.name.clone())
            .take(MAX_NAMED_ACCOUNTS)
            .collect();
        // A reconnection keeps its capability's account only; a declared capability's first
        // connection is offered every asset (the first chosen of its kind becomes it), but needs
        // one of its kind. Through Instagram Login the account's other kind stays beside it
        // (`instagram` and `instagram_dm` hold one token): reconnecting with the message scope
        // brings the account's direct messages. Through Facebook Login the Page's other
        // connection stays when the workspace has it (`facebook_page` and `messenger` hold one
        // Page token), so that one sign-in renews both.
        if let Some(held) = &capability.external_id {
            let siblings = account_sign_in(&flow);
            assets.retain(|a| {
                a.external_id == *held
                    && (a.kind_key == capability.kind_key
                        || siblings
                        || page_siblings.contains(&a.kind_key))
            });
        }
        if !assets.iter().any(|a| a.kind_key == capability.kind_key) {
            return Err(AppError::validation(
                "the account signed in with does not reach this capability's account",
                json!({
                    "reason": "account_mismatch",
                    "kind_key": capability.kind_key,
                    "account": capability.name,
                    "found": found,
                }),
            ));
        }
    }
    let public: Vec<AssetPublic> = assets.iter().map(Asset::public_facts).collect();
    let sealed = seal_assets(deps, &ctx, assets)?;
    let public_json = serde_json::to_value(&public)
        .map_err(|_| AppError::internal("the assets' public facts cannot be written"))?;

    let mut repos = deps.uow.tenant(ws).await?;
    let current = repos
        .oauth_pending()
        .lock(flow.id)
        .await?
        .ok_or_else(refused_state)?;
    if current.assets_sealed.is_some() {
        return Err(refused_state());
    }
    repos
        .oauth_pending()
        .set_assets(flow.id, sealed, public_json)
        .await?;
    let in_force = version_in_force(repos.as_mut()).await?;
    append(
        repos.as_mut(),
        &ctx,
        "connector.oauth_completed",
        "oauth_pending",
        flow.id,
        in_force,
        json!({ "provider": flow.provider.key(), "assets": public.len() }),
    )
    .await?;
    repos.commit().await?;
    Ok(PendingAssetsOut {
        workspace_id: ws,
        pending_id: flow.id,
        assets: public,
    })
}

/// Turns the chosen assets of a completed flow into capabilities, probes each, and returns them
/// as they stand after their probes. Needs `capabilities.manage`.
///
/// `selected` (trimmed, each once) must name at least one asset, else `VALIDATION` naming
/// `selected`; ids the flow did not find are `VALIDATION` naming `selected`, listed in
/// `details.unknown`. An unknown flow is `NOT_FOUND`; one past [`PENDING_TTL`], or one the
/// provider has not called back for yet, `CONFLICT`; a provider without an adapter `CONFLICT`.
///
/// A new connection creates one capability per chosen asset: declared, reached through its
/// connector, holding the asset's account (`external_id`), named after it (cut to the longest
/// name allowed), its credential sealed and its public facts in `connector_public`, under the
/// strategy version in force. An account another live capability of the kind holds is
/// `CONFLICT` (`details` naming `kind_key` and `external_id`), and nothing is created.
///
/// A flow bound to a capability ([`reconnect`]) gives that capability (not retired, else
/// `CONFLICT`) the asset of its kind chosen first (`selected[0]`, in the order chosen; else
/// `VALIDATION` naming `selected`): when the capability already holds that account, the new
/// credential is sealed into it (a reconnection); when it holds none (a declared capability's
/// first connection) or another one, it is bound to the asset's account the way every change of
/// a connector's account is (back to `declared`, the old account's facts dropped; an account held
/// elsewhere is `CONFLICT`), the credential sealed and the
/// asset's facts written. Every other chosen asset becomes a new capability, as above (the bound
/// capability's own account is no duplicate). Through Instagram Login, bound or not, a chosen
/// asset of another kind than the flow's whose account a live capability of its kind already
/// holds is not refused: one token serves `instagram` and `instagram_dm` alike, so that
/// capability is renewed as a reconnection is when the Instagram app issued it, or when its
/// Facebook Login grant lacks its permission (its id, posts and history kept), and left as it is
/// otherwise. Nothing is written when any of it is refused. The
/// flow is deleted in the same transaction.
///
/// Writes `connector.connected` per capability (payload `kind_key`, `external_id`, and
/// `reconnected: true` for a reconnection, `bound: true` for a bound capability given its account).
/// Once committed, the adapter's hosts are allowed for
/// the workspace (a host that cannot be is logged), and each capability runs the adapter's
/// connection step (see the module docs) and is probed as [`probe`] does, under its lock; a probe
/// that cannot run is logged and does not undo the connection.
pub async fn confirm_assets(
    deps: &Deps,
    ctx: &Ctx,
    input: ConfirmAssets,
) -> Result<Vec<CapabilityOut>, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let guard = super::connector::host_mutation_lock(deps, ctx.workspace_id).await?;
    let result = confirm_assets_with_hosts(deps, ctx, input).await;
    guard.release().await?;
    result
}

async fn confirm_assets_with_hosts(
    deps: &Deps,
    ctx: &Ctx,
    input: ConfirmAssets,
) -> Result<Vec<CapabilityOut>, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut selected: Vec<String> = Vec::new();
    for id in &input.selected {
        let id = id.trim();
        if !id.is_empty() && !selected.iter().any(|s| s == id) {
            selected.push(id.to_owned());
        }
    }
    if selected.is_empty() {
        return Err(invalid("selected", "choose at least one asset"));
    }
    let ws = ctx.workspace_id;
    let mut repos = deps.uow.tenant(ws).await?;
    let flow = repos
        .oauth_pending()
        .lock(input.pending_id)
        .await?
        .ok_or_else(|| AppError::not_found(NO_SUCH_FLOW))?;
    if flow.expires_at < ctx.now {
        return Err(AppError::conflict(
            "the connection flow has expired; start it again",
        ));
    }
    let Some(sealed) = &flow.assets_sealed else {
        return Err(AppError::conflict("the provider has not called back yet"));
    };
    let connector = adapter(deps, flow.provider)?;
    let hosts = adapter_hosts(deps, connector.as_ref())?;
    let assets = open_assets(deps, ws, sealed)?;
    let unknown: Vec<&String> = selected
        .iter()
        .filter(|id| !assets.iter().any(|a| &a.external_id == *id))
        .collect();
    if !unknown.is_empty() {
        return Err(AppError::validation(
            "the flow found no asset with these ids",
            json!({ "field": "selected", "unknown": unknown }),
        ));
    }
    let chosen: Vec<Asset> = assets
        .into_iter()
        .filter(|a| selected.contains(&a.external_id))
        .collect();
    let earlier = earlier_logins(deps, repos.as_mut(), ctx, &chosen).await?;
    let touched = if let Some(id) = flow.capability_id {
        let rest = renew(
            deps,
            repos.as_mut(),
            ctx,
            (&flow, id),
            &selected[0],
            chosen,
            &hosts,
        )
        .await?;
        let mut ids = vec![id];
        let (renewed, rest) =
            renew_held_siblings(deps, repos.as_mut(), ctx, &flow, rest, &hosts).await?;
        ids.extend(renewed);
        if !rest.is_empty() {
            ids.extend(create(deps, repos.as_mut(), ctx, &flow, rest, &hosts).await?);
        }
        ids
    } else {
        let (mut ids, rest) =
            renew_held_siblings(deps, repos.as_mut(), ctx, &flow, chosen, &hosts).await?;
        if !rest.is_empty() {
            ids.extend(create(deps, repos.as_mut(), ctx, &flow, rest, &hosts).await?);
        }
        ids
    };
    repos.oauth_pending().delete(flow.id).await?;
    repos.commit().await?;

    allow_hosts(deps, ctx, &hosts);
    let mut out = Vec::with_capacity(touched.len());
    for id in touched.iter().copied() {
        if let Err(_e) = probe_locked(deps, ctx, id, true).await {
            tracing::warn!(
                workspace_id = %ws,
                capability_id = %id,
                "a connected capability could not be probed"
            );
        }
    }
    if let Err(_e) = end_earlier_logins(deps, ctx, connector.as_ref(), earlier).await {
        tracing::warn!(workspace_id = %ws, "an account's earlier login could not be ended");
    }
    for id in touched.iter().copied() {
        out.push(current(deps, ctx, id).await?);
    }
    // An account a waiting post can now go out on wakes the social agent (design 2026-11-19
    // D40); the connection stands whatever this does.
    if let Err(_e) = super::social::schedule::account_connected(deps, ctx, &touched).await {
        tracing::warn!(workspace_id = %ws, "the social agent could not be woken for a connection");
    }
    Ok(out)
}

/// Enters credentials by hand for an existing capability or a new one, probes them, and returns
/// the capability. Needs `capabilities.manage`.
/// IYS is an attachment: netgsm_iys requires capability_id of a live SMS line and matching
/// usercode. Its password is sealed separately, its brand_code is public/reserved, and neither
/// SMS credentials nor probe status change. No provider probe is made for this attachment.
///
/// The target is `capability_id`, or `kind_key` and `name` for a new capability; both or
/// neither is `VALIDATION` (naming `capability_id`, or `kind_key`, or `name` when only the name
/// is missing). The kind must be one reached through a connector whose provider takes
/// credentials by hand (`sms_line`, `netgsm_pbx`, `netsipp_pbx`, `verimor_pbx` and the Meta kinds), else `VALIDATION` naming
/// `kind_key` (`x`: "this kind connects through OAuth"). The credential's shape must fit the kind
/// (else `VALIDATION` naming `credential.kind`), every field must be 1 to
/// [`MAX_CREDENTIAL_FIELD_CHARS`] characters (a secret up to [`MAX_SECRET_CHARS`]) without
/// control characters (else `VALIDATION` naming `credential.<field>`, never echoing a value), and
/// a pasted Page or WhatsApp token needs its account's id (`external_id`). A new capability is
/// validated as a declaration is (its `name`); an existing one must be the workspace's
/// (`NOT_FOUND`) and not retired; a secret it leaves blank (`""`) keeps the sealed one
/// (`kept_secrets`), and a verified one's new credentials are probed before anything is written:
/// when that probe fails the working ones stay and the answer is `VALIDATION` naming
/// `credential` (`probe_failed`, `error_kind`, `reason`). A given `external_id` must be the one it holds, if it
/// holds one. An existing capability without an external id given one is rebound
/// (`rebind_account`: back to `declared`, its verification and evidence dropped) before the
/// new binding is probed; an account another live capability of the kind holds is `CONFLICT`
/// naming `kind_key` and `external_id`, before the provider is asked anything. A `meta_ads`
/// external id loses a leading `act_` (`jt_capability::canonical_external_id`).
///
/// The credential is sealed, the adapter's connection step runs with it (see the module docs),
/// then it is probed with the adapter ([`probe`]'s rules, account binding included: the probe
/// must reach the given or held external id; without one, the probe's account becomes it), and
/// written (which clears `reconnect_required`) in one transaction with the capability and its
/// probe. Writes
/// `connector.credentials_set` (payload `kind_key` and `by_agent`; never a value), and
/// `connector.probe` when the status changed. Once committed, the adapter's hosts are allowed for
/// the workspace.
pub async fn set_credentials(
    deps: &Deps,
    ctx: &Ctx,
    input: SetCredentials,
) -> Result<CapabilityOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let guard = super::connector::host_mutation_lock(deps, ctx.workspace_id).await?;
    let result = set_credentials_with_hosts(deps, ctx, input).await;
    guard.release().await?;
    result
}

async fn set_credentials_with_hosts(
    deps: &Deps,
    ctx: &Ctx,
    input: SetCredentials,
) -> Result<CapabilityOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let SetCredentials {
        capability_id,
        kind_key,
        name,
        external_id,
        credential,
    } = input;
    let external_id = match external_id {
        Some(raw) => Some(checked_external_id(&raw)?),
        None => None,
    };
    // An existing capability's credentials are checked once its sealed ones filled what the
    // edit left blank (`kept_secrets`); a new capability's and an IYS attachment's here.
    if let Some(id) = capability_id
        && kind_key.is_none()
        && name.is_none()
        && credential.kind() != "netgsm_iys"
    {
        return credentials_for(deps, ctx, id, external_id, credential).await;
    }
    let credential = normalised(credential)?;
    if let CredentialInput::NetgsmIys {
        usercode,
        password,
        brand_code,
    } = credential
    {
        let id = capability_id
            .ok_or_else(|| invalid("capability_id", "IYS attaches to an existing SMS line"))?;
        if kind_key.is_some() || name.is_some() || external_id.is_some() {
            return Err(invalid(
                "capability_id",
                "IYS takes only an existing capability_id and credential",
            ));
        }
        return attach_iys(deps, ctx, id, usercode, password, brand_code).await;
    }
    match (capability_id, kind_key, name) {
        (Some(id), None, None) => credentials_for(deps, ctx, id, external_id, credential).await,
        (Some(_), _, _) => Err(invalid(
            "capability_id",
            "name either the capability (capability_id) or a new one (kind_key and name), not \
             both",
        )),
        (None, Some(kind_key), Some(name)) => {
            credentials_for_new(deps, ctx, kind_key.trim(), name, external_id, credential).await
        }
        (None, Some(_), None) => Err(invalid("name", "a new capability needs a name")),
        (None, None, _) => Err(invalid(
            "kind_key",
            "name the capability (capability_id) or the kind and name of a new one (kind_key, \
             name)",
        )),
    }
}

/// Attach IYS to the locked live SMS line. No SMS probe, credential replacement or status change.
async fn attach_iys(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    usercode: String,
    password: String,
    brand_code: String,
) -> Result<CapabilityOut, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut cap = locked(r.as_mut(), id).await?;
    not_retired(&cap)?;
    if cap.kind_key != "sms_line" || cap.reach != Reach::Connector {
        return Err(invalid("capability_id", "IYS requires a live SMS line"));
    }
    let sealed = r
        .capabilities()
        .read_sealed(id)
        .await?
        .ok_or_else(|| invalid("capability_id", "provision SMS credentials first"))?;
    let Credential::NetgsmSms {
        usercode: line_user,
        ..
    } = open_credential(deps, ctx.workspace_id, &sealed)?
    else {
        return Err(invalid("capability_id", "provision SMS credentials first"));
    };
    if usercode != line_user {
        return Err(AppError::validation(
            "IYS usercode must equal the SMS line usercode",
            json!({"field":"credential.usercode","reason":"iys_usercode_mismatch"}),
        ));
    }
    let credential = Credential::NetgsmIys {
        usercode,
        password,
        brand_code: brand_code.clone(),
    };
    let sealed = seal_credential(deps, ctx, &credential)?;
    cap.connector_public["iys"] = json!({"brand_code":brand_code});
    cap.updated_at = ctx.now;
    r.capabilities().update(cap.clone()).await?;
    r.capabilities()
        .set_iys_sealed(id, Some(sealed), ctx.now)
        .await?;
    let version = version_in_force(r.as_mut()).await?;
    record_credentials(r.as_mut(), ctx, &cap, version).await?;
    let out = current_in(r.as_mut(), ctx, id).await?;
    r.commit().await?;
    Ok(out)
}

/// Probes connector capability `id` with its sealed credentials and returns the outcome and its
/// stored status after it. Needs `workspace.read` (an agent's check of its hands, and a
/// person's).
///
/// An unknown id is `NOT_FOUND`; a capability not reached through a connector, a retired one, one
/// whose kind no provider serves or whose provider has no adapter here, and one without
/// credentials (`CONFLICT` "no credentials") are `CONFLICT`. The capability is locked while the
/// provider is asked. The run is logged; the status follows `status_after_probe`;
/// `connector_public.health` becomes the run; `Auth` sets `connector_public.reconnect_required`
/// and a success clears it, verifies the capability (`last_verified_at`, evidence
/// `{text: "probe", refs: [run id]}`) and keeps its facts in `connector_public.facts`. The
/// account is bound as the module docs say. Writes `connector.probe` (payload `ok`, and
/// `error_kind` for a failure) only when the status changed.
pub async fn probe(deps: &Deps, ctx: &Ctx, id: CapabilityId) -> Result<ProbeOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    probe_locked(deps, ctx, id, false).await
}

/// The health of every connector capability that is not retired, oldest first: its status at
/// `ctx.now`, its last probe (when, whether it succeeded, the error's kind), read from
/// `connector_public.health` (each probe writes it with its run, and binding another account
/// clears it, so it is always the current binding's), and when its token expires, read from
/// `connector_public.access.expires_at` (no sealed credential is opened), whether it must be
/// reconnected, whether it takes comments ([`super::inbox::public::comment_status`]) and whether
/// Studio can read its counters ([`MeasureStatus`]), and whether the inbox can take its messages
/// ([`MessageStatus`]). Needs `workspace.read`.
pub async fn health(deps: &Deps, ctx: &Ctx) -> Result<Vec<ConnectorHealth>, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let capabilities = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?;
    let mut out = Vec::new();
    for c in capabilities
        .into_iter()
        .filter(|c| c.reach == Reach::Connector && c.status != StoredStatus::Retired)
    {
        let at = |value: &Value| {
            value
                .as_str()
                .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok())
        };
        let last = &c.connector_public["health"];
        let token_expires_at = at(&c.connector_public["access"]["expires_at"]);
        out.push(ConnectorHealth {
            capability_id: c.id,
            provider: provider_for_kind(&c.kind_key),
            status: effective_status(&c, ctx.now),
            last_probe_at: at(&last["at"]),
            ok: last["ok"].as_bool(),
            error_kind: last["error_kind"].as_str().map(str::to_owned),
            reason: last["reason"].as_str().map(str::to_owned),
            token_expires_at,
            reconnect_required: reconnect_required(&c),
            comments: super::inbox::public::comment_status(deps.apps.as_ref(), &c),
            measure: measure_status(&c),
            messages: message_status(&c),
            kind_key: c.kind_key,
            name: c.name,
        });
    }
    Ok(out)
}

/// Starts an OAuth flow bound to capability `id`, so that confirming it gives the capability the
/// asset chosen first ([`confirm_assets`]: renewing its sealed credentials, or binding a declared
/// capability to its first account) instead of only creating capabilities, and returns it as
/// [`start_oauth`] does. Needs `capabilities.manage`.
///
/// An unknown id is `NOT_FOUND`; a capability not reached through a connector, a retired one,
/// one of a kind no provider serves, and one that names no external account unless it is
/// declared (never connected) are `CONFLICT`; a NetGSM capability is `VALIDATION` with
/// `details.reason = "use_set_credentials"` (it takes new credentials by hand). Otherwise as
/// [`start_oauth`]; the ledger payload also names the `capability_id`. A capability connected
/// through a sign-in variant (its asset says so: [`flow_of`]) signs in through it again.
pub async fn reconnect(deps: &Deps, ctx: &Ctx, id: CapabilityId) -> Result<StartOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let capability = {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        find(repos.as_mut(), id).await?
    };
    reconnectable(&capability)?;
    let flow = flow_of(&capability);
    begin_oauth(deps, ctx, &capability.kind_key, Some(&capability), flow).await
}

/// The `connector_public.asset` key naming the sign-in variant an asset was found through
/// ([`OAuthFlow::key`]); the Meta adapter writes it on the assets of the coexistence flow.
pub const ASSET_ONBOARDING: &str = "onboarding";

/// The sign-in variant `capability` was connected through, as its asset names it
/// (`connector_public.asset.onboarding`, [`ASSET_ONBOARDING`]): a variant of the kind's, or none.
pub fn flow_of(capability: &Capability) -> Option<OAuthFlow> {
    capability.connector_public["asset"][ASSET_ONBOARDING]
        .as_str()
        .and_then(OAuthFlow::parse)
        .filter(|flow| flow.kind_keys().contains(&capability.kind_key.as_str()))
}

/// The webhook addresses to register at the providers, under the public base URL (its path kept,
/// without a trailing slash): the platform's Meta webhook ([`META_HOOK_PATH`]) when the Meta app
/// is configured, with [`VERIFY_TOKEN_HINT`] instead of its verify token; and the workspace's
/// NetGSM callback URL for each purpose, `{NETGSM_HOOK_PATH}/{workspace_id}/{token}/{purpose}`,
/// whose token ([`super::webhook::netgsm_hook_token`]) is what lets NetGSM's calls in. The token
/// is a capability of the URL, not a sealed secret, but it lets anyone who holds it store events
/// in the workspace: only who may manage capabilities sees it; and the platform's TikTok webhook
/// ([`TIKTOK_HOOK_PATH`]) when the TikTok app is configured, with the events it acts on
/// ([`TIKTOK_HOOK_EVENTS`]); and the TikTok Business Messaging webhook ([`TIKTOK_DM_HOOK_PATH`])
/// when that app is configured, with the events whose delivery has a conversation read back
/// ([`TIKTOK_DM_HOOK_EVENTS`]). Needs `capabilities.manage`.
///
/// Without a configured public base URL there is no address to show: `CONFLICT` "public base url
/// not configured" (`details.reason = "public_base_url_not_configured"`), whichever apps are
/// configured.
pub async fn hooks(deps: &Deps, ctx: &Ctx) -> Result<HooksOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let apps = deps.apps.as_ref();
    // The public base URL first: without it there is no address at all, whichever apps exist.
    public_url(apps, "/")?;
    let meta = match apps.meta_app() {
        Some(_) => Some(MetaHook {
            url: public_url(apps, META_HOOK_PATH)?.to_string(),
            verify_token_hint: VERIFY_TOKEN_HINT.to_owned(),
        }),
        None => None,
    };
    let mut netgsm = Vec::new();
    for &purpose in NetgsmPurpose::all() {
        let token = netgsm_hook_token(deps, ctx.workspace_id, purpose)?;
        let path = format!(
            "{NETGSM_HOOK_PATH}/{}/{token}/{}",
            ctx.workspace_id,
            purpose.key()
        );
        netgsm.push(NetgsmHook {
            purpose: purpose.key().to_owned(),
            url: public_url(apps, &path)?.to_string(),
        });
    }
    let tiktok = match apps.tiktok_app() {
        Some(_) => Some(TiktokHook {
            url: public_url(apps, TIKTOK_HOOK_PATH)?.to_string(),
            events: TIKTOK_HOOK_EVENTS.iter().map(|e| (*e).to_owned()).collect(),
        }),
        None => None,
    };
    let tiktok_dm = match apps.tiktok_dm_app() {
        Some(_) => Some(TiktokHook {
            url: public_url(apps, TIKTOK_DM_HOOK_PATH)?.to_string(),
            events: TIKTOK_DM_HOOK_EVENTS
                .iter()
                .map(|e| (*e).to_owned())
                .collect(),
        }),
        None => None,
    };
    Ok(HooksOut {
        meta,
        netgsm,
        tiktok,
        tiktok_dm,
    })
}

/// Records that the account of capability `id` removed the app's access at its provider
/// (TikTok's `authorization.removed` webhook, for `reason`, the event having happened at
/// `occurred_at` when the provider said; the access token is revoked by then), in the open bundle
/// `repos`: as a probe refused with `Auth` would, the capability turns `unreachable` and
/// `reconnect_required` is set (`work.pending` then asks for a reconnection), `health` saying why
/// as a probe's failure line; and `connector.authorization_removed` (`{kind_key, reason}`) is
/// written when that flips `reconnect_required`, once however many such events arrive. The
/// sealed credential is kept, dead: a reconnection replaces it, a retirement erases it. A later
/// probe that succeeds (the owner granted access again) clears it all, as for any lost login.
///
/// Left alone (`false`): a retired capability, and one verified after the event happened (its
/// access was proven since: a reconnection, or an event about a grant the capability no longer
/// holds, such as the revocation of a retired sibling's token, which TikTok reports too, or a
/// redelivery after the owner reconnected). `true` when anything was written.
pub(crate) async fn authorization_removed(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: CapabilityId,
    reason: &str,
    occurred_at: Option<OffsetDateTime>,
) -> Result<bool, AppError> {
    let mut current = locked(repos, id).await?;
    if current.status == StoredStatus::Retired {
        return Ok(false);
    }
    if let (Some(at), Some(verified)) = (occurred_at, current.last_verified_at)
        && at < verified
    {
        return Ok(false);
    }
    let flipped = !reconnect_required(&current);
    let error = ConnectorError::auth(format!("the account removed the app's access ({reason})"));
    let line = super::failure::failure_reason(provider_for_kind(&current.kind_key), &error);
    current.status = status_after_probe(current.status, &ProbeResult::failure(0, error));
    let mut public = object(&current.connector_public);
    let mut health = json!({
        "ok": false,
        "at": rfc3339(ctx.now)?,
        "latency_ms": 0,
        "error_kind": "auth",
        "reason": line,
    });
    if let Some(failure) = public.get("health").and_then(|h| h.get(ON_CONNECTED_ERROR)) {
        health[ON_CONNECTED_ERROR] = failure.clone();
    }
    public.insert("health".to_owned(), health);
    public.insert(RECONNECT_REQUIRED.to_owned(), json!(true));
    current.connector_public = Value::Object(public);
    current.updated_at = ctx.now;
    let kind_key = current.kind_key.clone();
    repos.capabilities().update(current).await?;
    if flipped {
        let in_force = version_in_force(repos).await?;
        append(
            repos,
            ctx,
            "connector.authorization_removed",
            "capability",
            id,
            in_force,
            json!({ "kind_key": kind_key, "reason": reason }),
        )
        .await?;
    }
    Ok(true)
}

/// The `connector_public` key of the PBX's call mode (the NetGSM adapter reads it).
pub const PBX_CALL_MODE: &str = "call_mode";
/// The `connector_public` key of whether PBX calls may be recorded (the NetGSM adapter reads it,
/// and passes the recording flags only when it is the boolean `true`).
pub const PBX_RECORDING_ALLOWED: &str = "recording_allowed";
/// The `connector_public` key of whether the PBX itself plays a recording announcement before a
/// recorded call: a rep's call is recorded only while it is the boolean `true`.
pub const PBX_RECORDING_ANNOUNCED: &str = "recording_announced";

/// How the PBX places a click-to-call: `originate` rings the rep's extension, then the customer;
/// `linkup` rings the rep's own phone number, then the customer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PbxCallMode {
    #[default]
    Originate,
    Linkup,
}

/// `connector.set_pbx_policy`: what to change; a field left out keeps its stored value. At least
/// one is given.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PbxPolicyInput {
    #[serde(default)]
    pub call_mode: Option<PbxCallMode>,
    #[serde(default)]
    pub recording_allowed: Option<bool>,
    #[serde(default)]
    pub recording_announced: Option<bool>,
}

/// A PBX capability's ([`PBX_KINDS`]) call policy as its adapter reads it: an absent or unreadable
/// `call_mode` is `originate`, and recording is allowed only when stored as the boolean `true`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PbxPolicyOut {
    pub capability_id: CapabilityId,
    pub call_mode: PbxCallMode,
    pub recording_allowed: bool,
    pub recording_announced: bool,
}

/// The call policy `capability` carries (see [`PbxPolicyOut`]).
pub fn pbx_policy_of(capability: &Capability) -> PbxPolicyOut {
    let public = &capability.connector_public;
    PbxPolicyOut {
        capability_id: capability.id,
        call_mode: serde_json::from_value(public[PBX_CALL_MODE].clone()).unwrap_or_default(),
        recording_allowed: public[PBX_RECORDING_ALLOWED] == Value::Bool(true),
        recording_announced: public[PBX_RECORDING_ANNOUNCED] == Value::Bool(true),
    }
}

/// Sets the call policy of the PBX capability ([`PBX_KINDS`]) `id`: merged into its `connector_public`
/// (`call_mode`, `recording_allowed`, `recording_announced`, the last a person's only) under the capability's lock, the other public fields kept.
/// These two keys are reserved: no declaration and no connection step writes them, so whether
/// calls are recorded is decided here alone, and logged (`connector.pbx_policy_set`, payload the
/// policy after the change). Another kind is `CONFLICT`; a retired capability is `CONFLICT`; an
/// edit naming nothing is `VALIDATION`. Needs `capabilities.manage`.
pub async fn set_pbx_policy(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    input: PbxPolicyInput,
) -> Result<PbxPolicyOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    if input.call_mode.is_none()
        && input.recording_allowed.is_none()
        && input.recording_announced.is_none()
    {
        return Err(nothing_to_change(&[
            PBX_CALL_MODE,
            PBX_RECORDING_ALLOWED,
            PBX_RECORDING_ANNOUNCED,
        ]));
    }
    // That the PBX announces a recording is a person's word: an agent cannot vouch for it.
    if input.recording_announced == Some(true)
        && !matches!(ctx.actor, jt_ledger::Actor::Human { .. })
    {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "only a person confirms that the PBX announces recordings".into(),
            details: json!({ "reason": "person_only", "field": PBX_RECORDING_ANNOUNCED }),
        });
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut capability = locked(repos.as_mut(), id).await?;
    not_retired(&capability)?;
    if !PBX_KINDS.contains(&capability.kind_key.as_str()) {
        return Err(AppError::conflict(
            "only a PBX capability (netgsm_pbx, netsipp_pbx, verimor_pbx) has a PBX call policy",
        ));
    }
    let mut public = object(&capability.connector_public);
    if let Some(mode) = input.call_mode {
        public.insert(PBX_CALL_MODE.to_owned(), json!(mode));
    }
    if let Some(allowed) = input.recording_allowed {
        public.insert(PBX_RECORDING_ALLOWED.to_owned(), json!(allowed));
    }
    if let Some(announced) = input.recording_announced {
        public.insert(PBX_RECORDING_ANNOUNCED.to_owned(), json!(announced));
    }
    capability.connector_public = Value::Object(public);
    capability.updated_at = ctx.now;
    let out = pbx_policy_of(&capability);
    repos.capabilities().update(capability).await?;
    let in_force = version_in_force(repos.as_mut()).await?;
    append(
        repos.as_mut(),
        ctx,
        "connector.pbx_policy_set",
        "capability",
        id,
        in_force,
        json!({
            "call_mode": out.call_mode,
            "recording_allowed": out.recording_allowed,
            "recording_announced": out.recording_announced,
        }),
    )
    .await?;
    repos.commit().await?;
    Ok(out)
}

/// `connector.set_shop_order`: a shop's order template (`jt_inbox::order::OrderTemplate`): the
/// tool the automatic replies call to create an order, its arguments with placeholders, and
/// where the tool's result holds the payment link. From JSON, an unknown field is refused.
pub type ShopOrderInput = serde_json::Value;

/// A shop's order template as stored: whether it is on and the tool it calls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShopOrderOut {
    pub capability_id: CapabilityId,
    pub enabled: bool,
    pub tool: String,
    pub currency: String,
    /// The customer's details the automatic replies now ask for (`name`, `email`, …), those the
    /// template's arguments name.
    pub asks: Vec<&'static str>,
}

/// Sets the order template of the `shop_mcp` capability `id` (see [`ShopOrderInput`]): checked
/// whole (`VALIDATION` naming `order` and the rule it breaks), then written as
/// `connector_public.order` under the capability's lock, the other public fields kept. The key is
/// reserved: no declaration and no connection step writes it, so what the automatic replies send
/// to the shop is decided here alone, and logged (`connector.shop_order_set`, payload the tool,
/// whether it is on and the customer's details it asks for: never the template's text). Another kind or a retired capability is
/// `CONFLICT`. `{"enabled": false, ...}` turns the orders off. Needs `capabilities.manage`, of a
/// person or an agent alike: what is sent goes to the connected shop alone, and the ledger names
/// who set it.
pub async fn set_shop_order(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    input: ShopOrderInput,
) -> Result<ShopOrderOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let template = jt_inbox::order::OrderTemplate::parse(&input).map_err(|e| {
        AppError::validation(
            format!("invalid order template: {e}"),
            json!({ "field": "order", "reason": e.key() }),
        )
    })?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut capability = locked(repos.as_mut(), id).await?;
    not_retired(&capability)?;
    if capability.kind_key != "shop_mcp" {
        return Err(AppError::conflict(
            "only a shop_mcp capability has an order template",
        ));
    }
    let mut public = object(&capability.connector_public);
    public.insert(
        "order".to_owned(),
        serde_json::to_value(&template)
            .map_err(|_| AppError::internal("an order template cannot be stored"))?,
    );
    capability.connector_public = Value::Object(public);
    capability.updated_at = ctx.now;
    let out = ShopOrderOut {
        capability_id: capability.id,
        enabled: template.enabled,
        tool: template.tool.clone(),
        currency: template.currency.clone(),
        asks: template.needs().asked().iter().map(|f| f.key()).collect(),
    };
    repos.capabilities().update(capability).await?;
    let in_force = version_in_force(repos.as_mut()).await?;
    append(
        repos.as_mut(),
        ctx,
        "connector.shop_order_set",
        "capability",
        id,
        in_force,
        json!({ "tool": out.tool, "enabled": out.enabled, "asks": out.asks }),
    )
    .await?;
    repos.commit().await?;
    Ok(out)
}

/// Whether `capability` must be reconnected: `connector_public.reconnect_required` is `true`.
pub(crate) fn reconnect_required(capability: &Capability) -> bool {
    capability.connector_public[RECONNECT_REQUIRED].as_bool() == Some(true)
}

/// `capability`'s public connector fields as they stand once it is retired: no reconnection is
/// asked for any more; the rest (its last probe included) stays for the record.
pub(crate) fn retired_public(capability: &Capability) -> Value {
    let mut public = object(&capability.connector_public);
    public.insert(RECONNECT_REQUIRED.to_owned(), json!(false));
    Value::Object(public)
}

// ---------------------------------------------------------------------------------------------
// OAuth steps
// ---------------------------------------------------------------------------------------------

/// Where a flow signs in ([`sign_in`]).
struct SignIn {
    provider: Provider,
    callback: OAuthCallback,
    /// The sign-in variant to run: the one asked for, or Instagram Unified Login where Instagram
    /// Login would have been used.
    flow: Option<OAuthFlow>,
    redirect: Url,
    app: OAuthApp,
}

/// Where a flow for `kind_key` signs in (its provider, its app and that app's redirect URI), or
/// why none can start, before anything is written: the kind takes no sign-in, the public base URL
/// or the app is not configured, or the platform's app may not use the product the kind needs.
///
/// While the Meta app names an Instagram Unified Login configuration ([`MetaApp::unified_login`]),
/// whatever would sign in with Instagram Login signs in with it instead
/// ([`OAuthFlow::InstagramUnified`], under the Meta app); without one, nothing differs.
///
/// [`MetaApp::unified_login`]: crate::ports::connectors::MetaApp::unified_login
fn sign_in(
    deps: &Deps,
    kind_key: &str,
    bound: Option<&Capability>,
    flow: Option<OAuthFlow>,
) -> Result<SignIn, AppError> {
    if let Some(flow) = flow
        && !flow.kind_keys().contains(&kind_key)
    {
        return Err(invalid("flow", "this sign-in connects another kind"));
    }
    // A mailbox is entered by hand, or signed in with Google or Microsoft through its flow.
    let mail_sign_in = flow.and_then(OAuthFlow::callback);
    let provider = match mail_sign_in {
        Some(callback) => callback.provider(),
        None => oauth_kind(kind_key)?,
    };
    let callback = match bound {
        Some(capability) => reconnect_app(deps.apps.as_ref(), provider, capability),
        None if kind_key == INSTAGRAM_DM && messages_through_instagram(deps.apps.as_ref()) => {
            Some(OAuthCallback::Instagram)
        }
        None if mail_sign_in.is_some() => mail_sign_in,
        None => OAuthCallback::of_flow(provider, kind_key),
    }
    .ok_or_else(|| app_not_configured(provider, None))?;
    let (callback, flow) = match callback {
        OAuthCallback::Instagram if flow.is_none() && unified_login(deps.apps.as_ref()) => {
            (OAuthCallback::Meta, Some(OAuthFlow::InstagramUnified))
        }
        callback => (callback, flow),
    };
    // The public base URL first: without it no flow can start, whichever apps are configured.
    let redirect = callback_url(deps.apps.as_ref(), callback)?;
    let app = oauth_app(deps.apps.as_ref(), callback)
        .ok_or_else(|| app_not_configured(provider, Some(callback)))?;
    if kind_key == LINKEDIN_PAGE
        && matches!(&app, OAuthApp::Linkedin(linkedin) if !linkedin.organization_scopes)
    {
        return Err(product_not_enabled(provider));
    }
    if kind_key == LINKEDIN_ADS
        && matches!(&app, OAuthApp::Linkedin(linkedin) if !linkedin.ad_scopes)
    {
        return Err(product_not_enabled(provider));
    }
    if kind_key == X_ADS && matches!(&app, OAuthApp::X(x) if !x.ad_scopes) {
        return Err(product_not_enabled(provider));
    }
    // Instagram Login reaches direct messages only with the message scope, which it asks for
    // only while the Instagram app's message flag is on.
    if kind_key == INSTAGRAM_DM
        && matches!(&app, OAuthApp::Instagram(instagram) if !instagram.message_scopes)
    {
        return Err(product_not_enabled(provider));
    }
    if flow == Some(OAuthFlow::WhatsappBusinessApp)
        && !matches!(&app, OAuthApp::Meta(meta)
            if meta.whatsapp_config_id.as_deref().is_some_and(|c| !c.trim().is_empty()))
    {
        return Err(product_not_enabled(provider));
    }
    Ok(SignIn {
        provider,
        callback,
        flow,
        redirect,
        app,
    })
}

/// A sign-in the connect page offers, and whether one can start now ([`sign_ins`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SignInOut {
    pub kind_key: String,
    /// The variant of the provider's sign-in, as [`StartOAuth::flow`] takes it.
    pub flow: Option<OAuthFlow>,
    pub available: bool,
}

/// Every sign-in a new connection can go through, and whether the platform has it open: `false`
/// where [`start_oauth`] would answer that the app is not configured or its product not enabled,
/// so that a person is not sent to choose what cannot be connected. Kinds entered by hand are not
/// listed. Needs `capabilities.manage`.
pub async fn sign_ins(deps: &Deps, ctx: &Ctx) -> Result<Vec<SignInOut>, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let kinds = jt_capability::KINDS
        .iter()
        .filter(|kind| {
            oauth_kind(kind.key).is_ok_and(|p| OAuthCallback::of_flow(p, kind.key).is_some())
        })
        .map(|kind| (kind.key, None));
    let variants = OAuthFlow::all()
        .iter()
        .filter(|f| f.offered())
        .flat_map(|f| f.kind_keys().iter().map(|kind| (*kind, Some(*f))));
    Ok(kinds
        .chain(variants)
        .map(|(kind_key, flow)| SignInOut {
            kind_key: kind_key.to_owned(),
            flow,
            available: sign_in(deps, kind_key, None, flow)
                .is_ok_and(|s| deps.connectors.oauth(s.provider).is_some()),
        })
        .collect())
}

/// Starts a flow for `kind_key`, bound to capability `bound` for a reconnection (which is locked
/// and checked again in the bundle that writes the flow). A new connection signs in with the
/// kind's app ([`OAuthCallback::of_flow`]), a reconnection with the one that issued the
/// capability's credential ([`reconnect_app`]); the flow keeps it to its completion, and the
/// sign-in variant too (`flow`, or the one [`sign_in`] chose).
async fn begin_oauth(
    deps: &Deps,
    ctx: &Ctx,
    kind_key: &str,
    bound: Option<&Capability>,
    flow: Option<OAuthFlow>,
) -> Result<StartOut, AppError> {
    let SignIn {
        provider,
        callback,
        flow,
        redirect,
        app,
    } = sign_in(deps, kind_key, bound, flow)?;
    let bound = bound.map(|capability| capability.id);
    let oauth = deps
        .connectors
        .oauth(provider)
        .ok_or_else(|| AppError::conflict(NO_ADAPTER))?;
    let started_by = acting_user(&ctx.actor)
        .ok_or_else(|| AppError::forbidden("only a person or an agent starts an OAuth flow"))?;
    let ws = ctx.workspace_id;

    let state = OAuthState {
        workspace_id: ws,
        provider,
        kind_key: kind_key.to_owned(),
        issued_at: ctx.now,
        nonce: nonce(deps),
    };
    let key = deps.seal.hmac_key(ws, OAUTH_STATE_PURPOSE)?;
    let token = state.sign(&key);
    let (pkce_verifier_sealed, challenge) = if provider == Provider::X {
        // The token generator's random bytes in base64url: exactly what `pkce_pair` makes.
        let verifier = Zeroizing::new(deps.tokens.token(PKCE_VERIFIER_BYTES));
        let challenge = pkce_challenge_s256(&verifier);
        (
            Some(deps.seal.seal(ws, verifier.as_bytes())?),
            Some(challenge),
        )
    } else {
        (None, None)
    };
    // Before anything is written: a refused URL leaves no pending flow and no ledger entry.
    let authorize_url = oauth
        .authorize_url_for(&app, &redirect, &token, challenge.as_deref(), flow)
        .map_err(|e| provider_error(provider, e))?;

    let id = OAuthPendingId(deps.ids.uuid());
    let mut repos = deps.uow.tenant(ws).await?;
    if let Some(capability) = bound {
        let capability = locked(repos.as_mut(), capability).await?;
        reconnectable(&capability)?;
    }
    repos
        .oauth_pending()
        .insert(OAuthPendingRow {
            id,
            workspace_id: ws,
            provider,
            kind_key: kind_key.to_owned(),
            app: callback,
            flow,
            state_hash: hash_token(&token),
            started_by,
            capability_id: bound,
            pkce_verifier_sealed,
            assets_sealed: None,
            assets_public: json!([]),
            expires_at: ctx.now + PENDING_TTL,
            created_at: ctx.now,
        })
        .await?;
    let mut payload = json!({ "provider": provider.key(), "kind_key": kind_key });
    if let Some(capability) = bound {
        payload["capability_id"] = json!(capability);
    }
    if let Some(flow) = flow {
        payload["flow"] = json!(flow.key());
    }
    let in_force = version_in_force(repos.as_mut()).await?;
    append(
        repos.as_mut(),
        ctx,
        "connector.oauth_started",
        "oauth_pending",
        id,
        in_force,
        payload,
    )
    .await?;
    repos.commit().await?;
    Ok(StartOut {
        authorize_url: authorize_url.to_string(),
        pending_id: id,
        expires_at: ctx.now + STATE_TTL,
    })
}

/// The provider whose OAuth flow connects `kind_key`, else `VALIDATION` naming `kind_key`.
fn oauth_kind(kind_key: &str) -> Result<Provider, AppError> {
    let kind = connector_kind(kind_key)?;
    match provider_for_kind(kind.key) {
        Some(Provider::Netgsm | Provider::Mail | Provider::Telegram | Provider::Verimor) => {
            Err(AppError::validation(
                "this kind connects with credentials entered by hand (connector.set_credentials)",
                json!({ "field": "kind_key", "reason": "use_set_credentials" }),
            ))
        }
        Some(provider) => Ok(provider),
        None => Err(invalid("kind_key", "no provider connects this kind yet")),
    }
}

/// The kind `kind_key` when it is reached through a connector, else `VALIDATION` naming
/// `kind_key`.
fn connector_kind(kind_key: &str) -> Result<&'static CapabilityKind, AppError> {
    let kind = CapabilityKind::parse(kind_key)
        .ok_or_else(|| invalid("kind_key", &format!("unknown capability kind {kind_key:?}")))?;
    if kind.default_reach() != Reach::Connector {
        return Err(invalid(
            "kind_key",
            "only a capability reached through a connector connects through a provider",
        ));
    }
    Ok(kind)
}

/// The configured app a flow signed in with `app` runs under, if it is configured. Every LinkedIn
/// flow asks for the same scopes, the organization scopes and the ad scopes included once the
/// platform's app may ([`LinkedinApp::organization_scopes`], `ad_scopes`): LinkedIn invalidates a member's earlier tokens when a
/// flow asks for another set of scopes, so a page connected after the member's own feed would
/// otherwise cut the feed's capability off.
///
/// [`LinkedinApp::organization_scopes`]: crate::ports::connectors::LinkedinApp::organization_scopes
fn oauth_app(apps: &dyn PlatformAppConfig, app: OAuthCallback) -> Option<OAuthApp> {
    match app {
        OAuthCallback::Meta => apps.meta_app().map(OAuthApp::Meta),
        OAuthCallback::Instagram => apps.instagram_app().map(OAuthApp::Instagram),
        OAuthCallback::X => apps.x_app().map(OAuthApp::X),
        OAuthCallback::Tiktok => apps.tiktok_app().map(OAuthApp::Tiktok),
        OAuthCallback::TiktokAds => apps.tiktok_ads_app().map(OAuthApp::TiktokAds),
        OAuthCallback::TiktokDm => apps.tiktok_dm_app().map(OAuthApp::TiktokDm),
        OAuthCallback::Linkedin => apps.linkedin_app().map(OAuthApp::Linkedin),
        OAuthCallback::Google | OAuthCallback::GoogleMail => {
            apps.google_app().map(OAuthApp::Google)
        }
        OAuthCallback::MicrosoftMail => apps.microsoft_app().map(OAuthApp::Microsoft),
    }
}

/// The app a reconnection of `capability`, of `provider`, signs in with: the one that issued its
/// credential (`connector_public.access.app`, written when an OAuth flow's credential is sealed
/// and when a Meta token is pasted), so an `instagram` or `instagram_dm` capability connected
/// through Facebook Login (its Page) or with a pasted Meta token comes back through the Meta app
/// and one connected through Instagram Login through the Instagram app. One whose Facebook Login
/// grant lacks its permission ([`page_grant_falls_short`]) signs in with the Instagram app
/// instead, when that one can grant it: the same Facebook Login would leave it out again (a
/// login configuration asks only for what Meta's dashboard lists). A capability that names
/// none (declared and never connected, or sealed before the app was recorded) signs in, when it is
/// `instagram`, with the Meta app when that is configured and the Instagram app otherwise; when
/// it is `instagram_dm`, with the Instagram app when that one can grant its messages
/// ([`messages_through_instagram`]), else the Meta app; with its kind's app for every other kind
/// ([`OAuthCallback::of_flow`]). `None` for a provider without OAuth.
///
/// An account connected through Instagram Unified Login ([`unified_account`]) has no Page: it
/// comes back as one of Instagram Login does. `Instagram` here means "without a Page": where the
/// platform runs Unified Login, [`sign_in`] turns it into that.
fn reconnect_app(
    apps: &dyn PlatformAppConfig,
    provider: Provider,
    capability: &Capability,
) -> Option<OAuthCallback> {
    let meta = provider == Provider::Meta;
    let instagram = meta && capability.kind_key == INSTAGRAM;
    let instagram_kind = instagram || (meta && capability.kind_key == INSTAGRAM_DM);
    let issued = capability.connector_public["access"]["app"]
        .as_str()
        .and_then(OAuthCallback::parse)
        .filter(|app| app.provider() == provider)
        .filter(|app| *app != OAuthCallback::Instagram || instagram_kind);
    let instagram_login = unified_login(apps)
        || apps
            .instagram_app()
            .is_some_and(|app| instagram || app.message_scopes);
    match issued {
        Some(OAuthCallback::Meta) if instagram_login && unified_account(capability) => {
            Some(OAuthCallback::Instagram)
        }
        Some(OAuthCallback::Meta)
            if instagram_kind && instagram_login && page_grant_falls_short(capability) =>
        {
            Some(OAuthCallback::Instagram)
        }
        Some(app) => Some(app),
        None if instagram && apps.meta_app().is_some() => Some(OAuthCallback::Meta),
        None if instagram_kind && !instagram && instagram_login => Some(OAuthCallback::Instagram),
        None => OAuthCallback::of_flow(provider, &capability.kind_key),
    }
}

/// Whether `capability`, an Instagram account (`instagram`) or its direct messages
/// (`instagram_dm`) the Meta app issued through the account's Page, holds a grant without the
/// permission its kind reads with: the account's insights, or its messages. A grant that records
/// no scopes (a pasted token's) is not known to lack any.
fn page_grant_falls_short(capability: &Capability) -> bool {
    if unified_account(capability) {
        return false;
    }
    let needed = match capability.kind_key.as_str() {
        INSTAGRAM => "instagram_manage_insights",
        INSTAGRAM_DM => "instagram_manage_messages",
        _ => return false,
    };
    let access = &capability.connector_public["access"];
    access["app"] == OAuthCallback::Meta.key()
        && access["scopes"]
            .as_array()
            .is_some_and(|scopes| !scopes.is_empty() && !scopes.iter().any(|s| s == needed))
}

/// Whether a new `instagram_dm` connection (or a declared one's first) signs in with Instagram
/// Login rather than Facebook Login: whenever the Instagram app is configured with its message
/// flag ([`InstagramApp::message_scopes`]). Instagram Login asks for the message permission and
/// needs no Facebook Page; Facebook Login asks only for what its login configuration in Meta's
/// dashboard lists, and connected accounts whose messages never came.
///
/// On a platform without an Instagram app, whenever Instagram Unified Login is configured.
///
/// [`InstagramApp::message_scopes`]: crate::ports::connectors::InstagramApp::message_scopes
fn messages_through_instagram(apps: &dyn PlatformAppConfig) -> bool {
    match apps.instagram_app() {
        Some(app) => app.message_scopes,
        None => unified_login(apps),
    }
}

/// Whether the platform signs Instagram accounts in with Instagram Unified Login.
fn unified_login(apps: &dyn PlatformAppConfig) -> bool {
    apps.meta_app()
        .is_some_and(|app| app.unified_login().is_some())
}

/// Whether `flow` signs an Instagram account in without a Page (Instagram Login, or Instagram
/// Unified Login): one token is then the account's, for `instagram` and `instagram_dm` alike.
fn account_sign_in(flow: &OAuthPendingRow) -> bool {
    flow.app == OAuthCallback::Instagram || flow.flow == Some(OAuthFlow::InstagramUnified)
}

/// Whether `capability` holds an Instagram Unified Login credential, told by the kind its public
/// facts name (`connector_public.access.kind`), never by its permissions: Facebook Login's have
/// the same names.
pub(crate) fn unified_account(capability: &Capability) -> bool {
    capability.connector_public["access"]["kind"] == UNIFIED_CREDENTIAL
}

/// The app that signs the webhooks of `capability`'s own subscription, when it is an Instagram
/// account connected without a Page: the Instagram app's for Instagram Login, the Meta app's for
/// Instagram Unified Login. `None` for every other capability.
fn account_login(capability: &Capability) -> Option<OAuthCallback> {
    if !matches!(capability.kind_key.as_str(), INSTAGRAM | INSTAGRAM_DM) {
        None
    } else if unified_account(capability) {
        Some(OAuthCallback::Meta)
    } else if capability.connector_public["access"]["app"] == OAuthCallback::Instagram.key() {
        Some(OAuthCallback::Instagram)
    } else {
        None
    }
}

/// Whether a webhook only `signer`'s secret signed is of the login `capability` left behind
/// ([`SUPERSEDED_LOGIN`]): its new login's subscription brings the same event, under an id of its
/// own.
pub(crate) fn superseded_login(capability: &Capability, signer: OAuthCallback) -> bool {
    capability.connector_public[SUPERSEDED_LOGIN] == signer.key()
        && account_login(capability).is_some_and(|login| login != signer)
}

/// What an Instagram account was connected with, without a Page, before a sign-in replaced it.
struct EarlierLogin {
    account: String,
    login: OAuthCallback,
    credential: Credential,
    public: Value,
}

/// The logins ([`account_login`]) the live `instagram` and `instagram_dm` capabilities on the
/// chosen accounts hold now, each once, with their credentials: read before a sign-in seals new
/// ones over them ([`end_earlier_logins`]).
async fn earlier_logins(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    chosen: &[Asset],
) -> Result<Vec<EarlierLogin>, AppError> {
    let mut out: Vec<EarlierLogin> = Vec::new();
    if !chosen
        .iter()
        .any(|a| matches!(a.kind_key.as_str(), INSTAGRAM | INSTAGRAM_DM))
    {
        return Ok(out);
    }
    for c in repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
    {
        let (Some(login), Some(account)) = (account_login(&c), c.external_id.clone()) else {
            continue;
        };
        if c.status == StoredStatus::Retired
            || !chosen.iter().any(|a| a.external_id == account)
            || out.iter().any(|e| e.account == account && e.login == login)
        {
            continue;
        }
        let Some(sealed) = repos.capabilities().read_sealed(c.id).await? else {
            continue;
        };
        // One that cannot be opened has no subscription this system could end.
        if let Ok(credential) = open_credential(deps, ctx.workspace_id, &sealed) {
            out.push(EarlierLogin {
                account,
                login,
                credential,
                public: adapter_public(&c),
            });
        }
    }
    Ok(out)
}

/// Once the accounts of `earlier` are connected through the other login and that login's webhook
/// subscription is confirmed (`connector_public.subscribed`), ends the subscription of the login
/// left behind: both would deliver one message, under different ids, so it would be stored and
/// answered twice. First the capabilities name that login under [`SUPERSEDED_LOGIN`], and its
/// webhooks are dropped from then on (`super::webhook`); the mark goes once the provider confirmed
/// the end, and stays when it did not. An account any capability, of any workspace, still holds
/// through the login left behind keeps that subscription. A subscription not confirmed ends
/// nothing: the old one goes on delivering. Best effort: nothing here fails the connection.
///
/// Both logins are apps of one Meta app, and whether ending one's subscription touches the
/// other's is not documented, so the new one is made again afterwards.
async fn end_earlier_logins(
    deps: &Deps,
    ctx: &Ctx,
    connector: &dyn Connector,
    earlier: Vec<EarlierLogin>,
) -> Result<(), AppError> {
    for left in earlier {
        let holders = {
            let mut platform = deps.uow.platform().await?;
            platform
                .capabilities_holding(&[INSTAGRAM, INSTAGRAM_DM], &left.account)
                .await?
        };
        let moved: Vec<CapabilityId> = holders
            .iter()
            .filter(|c| {
                c.workspace_id == ctx.workspace_id
                    && account_login(c).is_some_and(|login| login != left.login)
                    && c.connector_public["subscribed"] == true
                    && c.connector_public["health"][ON_CONNECTED_ERROR].is_null()
            })
            .map(|c| c.id)
            .collect();
        let Some(&first) = moved.first() else {
            continue;
        };
        mark_superseded(deps, ctx, &moved, Some(left.login)).await?;
        if holders.iter().any(|c| account_login(c) == Some(left.login)) {
            continue;
        }
        match connector.unsubscribe(&left.credential, &left.public).await {
            Ok(()) => {
                if let Err(_e) = probe_locked(deps, ctx, first, true).await {
                    tracing::warn!(
                        workspace_id = %ctx.workspace_id,
                        capability_id = %first,
                        "a connected capability could not be probed"
                    );
                }
                mark_superseded(deps, ctx, &moved, None).await?;
            }
            Err(e) => tracing::warn!(
                workspace_id = %ctx.workspace_id,
                capability_id = %first,
                error_kind = e.kind(),
                login = left.login.key(),
                "the webhook subscription of an account's earlier login could not be ended: its webhooks are dropped"
            ),
        }
    }
    Ok(())
}

/// Sets (or, with `None`, clears) [`SUPERSEDED_LOGIN`] of the capabilities `ids`.
async fn mark_superseded(
    deps: &Deps,
    ctx: &Ctx,
    ids: &[CapabilityId],
    login: Option<OAuthCallback>,
) -> Result<(), AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    for id in ids {
        let mut capability = locked(repos.as_mut(), *id).await?;
        let mut public = object(&capability.connector_public);
        match login {
            Some(login) => public.insert(SUPERSEDED_LOGIN.to_owned(), json!(login.key())),
            None => public.remove(SUPERSEDED_LOGIN),
        };
        capability.connector_public = Value::Object(public);
        capability.updated_at = ctx.now;
        repos.capabilities().update(capability).await?;
    }
    repos.commit().await
}

/// The public facts of `credential`, issued by an OAuth flow signed in with `app`: its own
/// (`Credential::redact_for_public`) and the app's key under `app`, so a reconnection signs in
/// with the same app ([`reconnect_app`]).
fn issued_access(credential: &Credential, app: OAuthCallback) -> Value {
    let mut access = credential.redact_for_public();
    if let Value::Object(fields) = &mut access {
        fields.insert("app".to_owned(), json!(app.key()));
    }
    access
}

/// Only called with assets recovered from the authenticated, sealed OAuth selection.
fn issued_asset_access(asset: &Asset, app: OAuthCallback) -> Value {
    let mut access = issued_access(&asset.credential, app);
    if matches!(asset.credential, Credential::PageToken { .. }) {
        access["scopes"] = asset
            .public
            .get("granted_scopes")
            .cloned()
            .unwrap_or_else(|| json!([]));
    }
    access
}

/// The public facts of `credential` of `provider`, entered by hand, in place of `previous` (the
/// capability's earlier `connector_public.access`, or none): a pasted Meta token names the Meta
/// app, as a Facebook Login token does (its calls go out under the Meta app), so a reconnection
/// signs in with that app; a credential of any other shape (NetGSM's) names none of its own, and
/// keeps an app the earlier facts named.
fn entered_access(previous: &Value, provider: Provider, credential: &Credential) -> Value {
    if provider == Provider::Meta {
        return issued_access(credential, OAuthCallback::Meta);
    }
    let mut access = credential.redact_for_public();
    if let (Some(app), Value::Object(fields)) = (previous.get("app"), &mut access) {
        fields.insert("app".to_owned(), app.clone());
    }
    access
}

/// The redirect URI of the flows that come back to `callback`: the public base URL (its path
/// kept, without a trailing slash), [`OAUTH_CALLBACK_PATH`] and the callback's key; `CONFLICT`
/// while no public base URL is configured ([`public_url`]).
fn callback_url(apps: &dyn PlatformAppConfig, callback: OAuthCallback) -> Result<Url, AppError> {
    public_url(apps, &format!("{OAUTH_CALLBACK_PATH}/{}", callback.key()))
}

/// The public base URL (its path kept, without a trailing slash) followed by `path`, which
/// starts with `/`; no query, no fragment. `CONFLICT` "public base url not configured"
/// (`details.reason = "public_base_url_not_configured"`) while there is none: no redirect URI or
/// webhook URL can be given then.
pub(super) fn public_url(apps: &dyn PlatformAppConfig, path: &str) -> Result<Url, AppError> {
    let mut url = apps.public_base_url().ok_or_else(|| AppError {
        code: ErrorCode::Conflict,
        message: PUBLIC_URL_NOT_CONFIGURED.into(),
        details: json!({ "reason": "public_base_url_not_configured" }),
    })?;
    let base = url.path().trim_end_matches('/').to_owned();
    url.set_path(&format!("{base}{path}"));
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// A state's nonce: [`NONCE_BYTES`] random bytes from the token generator, through SHA-256 so
/// any encoding of the token fits.
fn nonce(deps: &Deps) -> [u8; NONCE_BYTES] {
    let token = Zeroizing::new(deps.tokens.token(NONCE_BYTES));
    let digest = Sha256::digest(token.as_bytes());
    let mut nonce = [0u8; NONCE_BYTES];
    nonce.copy_from_slice(&digest[..NONCE_BYTES]);
    nonce
}

/// `CONFLICT` "provider app not configured" for a flow of `provider`, naming the reason
/// (`provider_app_not_configured`) and the provider in `details`, and the app the flow signs in
/// with when it is known (`app`, [`OAuthCallback::key`]): TikTok has three apps (posting, ads,
/// direct messages) and the panel tells the owner which one is missing.
fn app_not_configured(provider: Provider, app: Option<OAuthCallback>) -> AppError {
    let mut details =
        json!({ "reason": "provider_app_not_configured", "provider": provider.key() });
    if let Some(app) = app {
        details["app"] = json!(app.key());
    }
    AppError {
        code: ErrorCode::Conflict,
        message: APP_NOT_CONFIGURED.into(),
        details,
    }
}

/// `CONFLICT` "provider product not enabled" for a flow of `provider` that needs a product the
/// platform's app has not been granted (LinkedIn's Community Management API for a
/// `linkedin_page`), naming the reason (`provider_product_not_enabled`) and the provider.
fn product_not_enabled(provider: Provider) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: PRODUCT_NOT_ENABLED.into(),
        details: json!({ "reason": "provider_product_not_enabled", "provider": provider.key() }),
    }
}

/// `FORBIDDEN` for every refused OAuth state, with the same message whatever the reason.
fn refused_state() -> AppError {
    AppError::forbidden("the OAuth state is not valid for this workspace, or was already used")
}

/// A provider's refusal, from a call made on the caller's behalf, as the caller sees it:
/// - `Auth`, `Permission`, `Permanent` (trying again will not help): `VALIDATION` with
///   `details = {provider, provider_error, reason}` (the error's kind and its redacted reason);
/// - `Throttle`, `Transient` (the provider is busy or unreachable): `UPSTREAM_UNAVAILABLE` with
///   `details = {provider, retryable: true, retry_after_s?, reason}` ([`AppError::upstream_unavailable`]).
///
/// - `Unknown`: `UPSTREAM_UNAVAILABLE`, `retryable: false`, reason `outcome unknown`.
///
/// A probe's failure is never such an error: it is the probe's result.
pub(crate) fn provider_error(provider: Provider, e: ConnectorError) -> AppError {
    match &e {
        ConnectorError::Throttle { retry_after } => AppError::upstream_unavailable(
            provider.key(),
            "rate limited",
            retry_after.map(|wait| wait.whole_seconds()),
        ),
        ConnectorError::Transient { reason, .. } => {
            AppError::upstream_unavailable(provider.key(), reason, None)
        }
        ConnectorError::Unknown { .. } => AppError {
            code: ErrorCode::UpstreamUnavailable,
            message: "the provider outcome is unknown; do not retry blindly".into(),
            details: json!({ "provider": provider.key(), "retryable": false, "reason": "outcome unknown" }),
        },
        ConnectorError::Auth { .. }
        | ConnectorError::Permission { .. }
        | ConnectorError::Permanent { .. } => AppError::validation(
            format!("the provider refused ({})", e.kind()),
            json!({ "provider": provider.key(), "provider_error": e.kind(), "reason": e.reason() }),
        ),
    }
}

/// `CONFLICT` (or `VALIDATION` for NetGSM, MCP and a mailbox entered by hand) unless
/// `capability` can be reconnected by OAuth.
fn reconnectable(capability: &Capability) -> Result<(), AppError> {
    if capability.reach != Reach::Connector {
        return Err(AppError::conflict(
            "only a capability reached through a connector is reconnected",
        ));
    }
    not_retired(capability)?;
    // A mailbox signed in with Google or Microsoft signs in again through its flow.
    let signed_in_mailbox = flow_of(capability).and_then(OAuthFlow::callback).is_some();
    match provider_for_kind(&capability.kind_key) {
        Some(Provider::Mail) if signed_in_mailbox => {}
        Some(
            Provider::Netgsm
            | Provider::Mail
            | Provider::Mcp
            | Provider::Telegram
            | Provider::Verimor,
        ) => {
            return Err(AppError::validation(
                "this capability takes new credentials by hand (connector.set_credentials)",
                json!({ "reason": "use_set_credentials" }),
            ));
        }
        None => return Err(AppError::conflict("no provider connects this kind yet")),
        Some(
            Provider::Meta | Provider::X | Provider::Tiktok | Provider::Linkedin | Provider::Google,
        ) => {}
    }
    // A declared capability is connected for the first time through a flow bound to it; any
    // other must name the account it reconnects.
    if capability.external_id.is_none() && capability.status != StoredStatus::Declared {
        return Err(AppError::conflict(
            "the capability names no external account to reconnect",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Confirming assets
// ---------------------------------------------------------------------------------------------

/// An asset as sealed with its flow: every field, its credential included. Private, so the
/// serialisable form of an asset exists only between sealing and opening.
#[derive(Serialize, Deserialize)]
struct SealedAsset {
    kind_key: String,
    external_id: String,
    name: String,
    credential: Credential,
    public: Value,
}

/// `assets` sealed for the context's workspace.
fn seal_assets(deps: &Deps, ctx: &Ctx, assets: Vec<Asset>) -> Result<Vec<u8>, AppError> {
    let sealed: Vec<SealedAsset> = assets
        .into_iter()
        .map(|a| SealedAsset {
            kind_key: a.kind_key,
            external_id: a.external_id,
            name: a.name,
            credential: a.credential,
            public: a.public,
        })
        .collect();
    let plain = Zeroizing::new(
        serde_json::to_vec(&sealed).map_err(|_| AppError::internal("assets cannot be sealed"))?,
    );
    deps.seal.seal(ctx.workspace_id, &plain)
}

/// The assets sealed with a flow, opened.
fn open_assets(
    deps: &Deps,
    ws: jt_tenancy::WorkspaceId,
    sealed: &[u8],
) -> Result<Vec<Asset>, AppError> {
    let plain = deps.seal.open(ws, sealed)?;
    let assets: Vec<SealedAsset> = serde_json::from_slice(&plain)
        .map_err(|_| AppError::internal("the sealed assets cannot be read"))?;
    Ok(assets
        .into_iter()
        .map(|a| Asset {
            kind_key: a.kind_key,
            external_id: a.external_id,
            name: a.name,
            credential: a.credential,
            public: a.public,
        })
        .collect())
}

/// Creates a capability per asset of a new connection, in `repos`, and returns their ids.
async fn create(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    flow: &OAuthPendingRow,
    chosen: Vec<Asset>,
    hosts: &[String],
) -> Result<Vec<CapabilityId>, AppError> {
    let in_force = version_in_force(repos).await?;
    let live: Vec<Capability> = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired)
        .collect();
    for asset in &chosen {
        let held = live.iter().any(|c| {
            c.kind_key == asset.kind_key && c.external_id.as_deref() == Some(&asset.external_id)
        });
        if held {
            return Err(account_taken(&asset.kind_key, &asset.external_id));
        }
    }
    let mut ids = Vec::with_capacity(chosen.len());
    for asset in chosen {
        let public = connected_public(
            &Value::Object(Map::new()),
            flow.provider,
            Some(&asset.name),
            hosts,
            issued_asset_access(&asset, flow.app),
            Some(&asset.public),
        );
        let public = super::whatsapp_app::onboarded(public, flow.flow, &asset.kind_key, ctx.now)?;
        let mut capability = Capability::new(
            CapabilityId(deps.ids.uuid()),
            ctx.workspace_id,
            NewCapability {
                kind_key: asset.kind_key.clone(),
                key_detail: None,
                name: fitted_name(&asset.name, &asset.external_id),
                description: String::new(),
                external_id: Some(asset.external_id.clone()),
                connector_public: public,
                policy: CapabilityKind::parse(&asset.kind_key)
                    .map(CapabilityKind::default_policy)
                    .unwrap_or_default(),
            },
            ctx.now,
        )
        .map_err(capability_error)?;
        if capability.reach != Reach::Connector {
            return Err(AppError::internal(
                "a provider listed an asset of a kind not reached through a connector",
            ));
        }
        capability.declared_by_connection = ctx.agent_connection_id;
        capability.strategy_version_id = in_force.map(|v| v.as_uuid());
        let sealed = seal_credential(deps, ctx, &asset.credential)?;
        repos
            .capabilities()
            .insert(capability.clone(), Some(sealed))
            .await
            .map_err(|e| match e.code {
                // Another connection took the account since the check above.
                ErrorCode::Conflict => account_taken(&asset.kind_key, &asset.external_id),
                _ => e,
            })?;
        append(
            repos,
            ctx,
            "connector.connected",
            "capability",
            capability.id,
            in_force,
            json!({ "kind_key": asset.kind_key, "external_id": asset.external_id }),
        )
        .await?;
        ids.push(capability.id);
    }
    Ok(ids)
}

/// Gives capability `id`, the one the flow is bound to, the chosen asset of its kind whose id is
/// `first` (the one chosen first), in `repos`: the new credential sealed into it, renewing its
/// connection when it already holds that account, else binding it to the asset's account through
/// [`rebind_account`]. Returns the other chosen assets.
async fn renew(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    (flow, id): (&OAuthPendingRow, CapabilityId),
    first: &str,
    mut chosen: Vec<Asset>,
    hosts: &[String],
) -> Result<Vec<Asset>, AppError> {
    let mut capability = locked(repos, id).await?;
    not_retired(&capability)?;
    let Some(at) = chosen
        .iter()
        .position(|a| a.external_id == first && a.kind_key == capability.kind_key)
    else {
        return Err(invalid(
            "selected",
            "the asset chosen first becomes the capability, so it must be of the capability's kind",
        ));
    };
    let asset = chosen.remove(at);
    let sealed = seal_credential(deps, ctx, &asset.credential)?;
    let renewing = capability.external_id.as_deref() == Some(asset.external_id.as_str());
    if !renewing {
        rebind_account(
            repos,
            &mut capability,
            Some(asset.external_id.clone()),
            Some(sealed.clone()),
            ctx.now,
        )
        .await?;
    }
    let earlier_login = account_login(&capability);
    capability.connector_public = super::whatsapp_app::onboarded(
        connected_public(
            &capability.connector_public,
            flow.provider,
            Some(&asset.name),
            hosts,
            issued_asset_access(&asset, flow.app),
            Some(&asset.public),
        ),
        flow.flow,
        &capability.kind_key,
        ctx.now,
    )?;
    if account_login(&capability) != earlier_login {
        // What the earlier login subscribed says nothing of this one's.
        let mut public = object(&capability.connector_public);
        public.remove("subscribed");
        public.remove(SUPERSEDED_LOGIN);
        capability.connector_public = Value::Object(public);
    }
    capability.updated_at = ctx.now;
    repos.capabilities().update(capability.clone()).await?;
    if renewing {
        repos
            .capabilities()
            .set_sealed(id, Some(sealed), ctx.now)
            .await?;
    }
    let in_force = version_in_force(repos).await?;
    let mut payload = json!({ "kind_key": capability.kind_key, "external_id": asset.external_id });
    payload[if renewing { "reconnected" } else { "bound" }] = json!(true);
    append(
        repos,
        ctx,
        "connector.connected",
        "capability",
        id,
        in_force,
        payload,
    )
    .await?;
    Ok(chosen)
}

/// Of the chosen `assets` of `flow`, those of an account a live capability of their kind already
/// holds, when the flow signed in through Instagram Login and they are of another kind than the
/// flow's own: one Instagram Login (or Instagram Unified Login) token is the account's, for
/// `instagram` and `instagram_dm` alike, so such an asset is that capability's, not a new one. A capability the Instagram app
/// issued (`connector_public.access.app = "instagram"`), or Unified Login did, is renewed as a reconnection is
/// ([`renew`]: the fresh credential sealed into it, its id, and with it its posts and history,
/// kept), and so is one whose Facebook Login grant lacks its permission
/// ([`page_grant_falls_short`]); any other the Meta app issued (through a Page) is left as it is. Returns the
/// renewed capabilities and the assets left to create, in their order; every asset of any other
/// flow is left to create (and refused there when its account is held, as always).
///
/// Through Facebook Login, a Page's token serves its `facebook_page` and its `messenger` alike
/// (and its Instagram account's two kinds), so a chosen asset of another kind than the flow's
/// whose account a connected capability holds is that capability's too: renewed when the new
/// grant is no narrower ([`renews_page_grant`]), left as it is otherwise, and refused
/// (`CONFLICT`) only when nothing else was chosen.
///
/// Of any new flow (one bound to no capability), an asset of the flow's own kind whose account a connected (not `declared`)
/// capability of that kind already holds is renewed into it the same way: a new sign-in with an
/// account whose login ended is its reconnection, never `CONFLICT`.
async fn renew_held_siblings(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    flow: &OAuthPendingRow,
    assets: Vec<Asset>,
    hosts: &[String],
) -> Result<(Vec<CapabilityId>, Vec<Asset>), AppError> {
    let instagram = account_sign_in(flow);
    let unbound = flow.capability_id.is_none();
    let live: Vec<Capability> = repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired)
        .collect();
    let meta = flow.app == OAuthCallback::Meta && !instagram;
    let mut renewed = Vec::new();
    let mut rest = Vec::new();
    let mut kept: Option<(String, String)> = None;
    for asset in assets {
        let holder = live.iter().find(|c| {
            c.kind_key == asset.kind_key
                && c.external_id.as_deref() == Some(asset.external_id.as_str())
        });
        let own_kind = asset.kind_key == flow.kind_key;
        match holder {
            // Signing in again with the account a connected capability of the flow's own kind
            // holds is that capability's reconnection (its login ended or was refused), not a
            // second connection of the account.
            Some(c) if own_kind && unbound && c.status != StoredStatus::Declared => {
                let first = asset.external_id.clone();
                renew(deps, repos, ctx, (flow, c.id), &first, vec![asset], hosts).await?;
                renewed.push(c.id);
            }
            Some(c)
                if instagram
                    && !own_kind
                    && (account_login(c).is_some() || page_grant_falls_short(c)) =>
            {
                let first = asset.external_id.clone();
                renew(deps, repos, ctx, (flow, c.id), &first, vec![asset], hosts).await?;
                renewed.push(c.id);
            }
            Some(_) if instagram && !own_kind => {}
            Some(c) if meta && !own_kind && page_sibling(c) => {
                if renews_page_grant(c, &asset) {
                    let first = asset.external_id.clone();
                    renew(deps, repos, ctx, (flow, c.id), &first, vec![asset], hosts).await?;
                    renewed.push(c.id);
                } else {
                    kept.get_or_insert((asset.kind_key, asset.external_id));
                }
            }
            _ => rest.push(asset),
        }
    }
    // Nothing chosen but accounts already held and left as they are: said, not silently nothing.
    if let Some((kind_key, external_id)) = kept
        && unbound
        && renewed.is_empty()
        && rest.is_empty()
    {
        return Err(account_taken(&kind_key, &external_id));
    }
    Ok((renewed, rest))
}

/// The Meta kinds one Facebook Login serves together: a Page's token is that of its
/// `facebook_page`, its `messenger`, and its Instagram account's `instagram` and `instagram_dm`.
const PAGE_TOKEN_KINDS: [&str; 4] = [FACEBOOK_PAGE, MESSENGER, INSTAGRAM, INSTAGRAM_DM];

/// Whether `capability` is a connected one of [`PAGE_TOKEN_KINDS`].
fn page_sibling(capability: &Capability) -> bool {
    PAGE_TOKEN_KINDS.contains(&capability.kind_key.as_str())
        && !matches!(
            capability.status,
            StoredStatus::Declared | StoredStatus::Retired
        )
}

/// Whether `asset`, of a Facebook Login grant, renews `capability`, which holds its account: the
/// Meta app issued the capability's grant too, and the capability must be reconnected or the new
/// grant holds every permission the old one recorded. One another app issued (Instagram Login),
/// or Instagram Unified Login did, or that records no permissions (a pasted token's), keeps its
/// own.
fn renews_page_grant(capability: &Capability, asset: &Asset) -> bool {
    if capability.connector_public["access"]["app"] != OAuthCallback::Meta.key()
        || unified_account(capability)
    {
        return false;
    }
    let held = recorded_scopes(capability);
    let granted = asset.public["granted_scopes"].as_array();
    reconnect_required(capability)
        || (!held.is_empty()
            && granted.is_some_and(|granted| held.iter().all(|s| granted.iter().any(|g| g == s))))
}

/// The kinds of the workspace's other connected capabilities on the account of `capability`, the
/// one `flow` is bound to, that the same Facebook Login serves ([`PAGE_TOKEN_KINDS`]); none for
/// a flow of another app, or of Instagram Unified Login.
async fn held_page_siblings(
    repos: &mut dyn TenantRepos,
    flow: &OAuthPendingRow,
    capability: &Capability,
) -> Result<Vec<String>, AppError> {
    if flow.app != OAuthCallback::Meta || account_sign_in(flow) || !page_sibling(capability) {
        return Ok(Vec::new());
    }
    Ok(repos
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.id != capability.id && page_sibling(c))
        .filter(|c| c.external_id == capability.external_id)
        .map(|c| c.kind_key)
        .collect())
}

/// A capability name from a provider's name of an account: control characters as spaces,
/// trimmed, cut to [`MAX_NAME_CHARS`] characters; the external id when nothing is left.
fn fitted_name(name: &str, external_id: &str) -> String {
    let fit = |raw: &str| -> String {
        let cleaned: String = raw
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        cleaned
            .trim()
            .chars()
            .take(MAX_NAME_CHARS)
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let name = fit(name);
    if name.is_empty() {
        fit(external_id)
    } else {
        name
    }
}

// ---------------------------------------------------------------------------------------------
// Credentials by hand
// ---------------------------------------------------------------------------------------------

/// The provider whose credentials `kind` takes by hand, else `VALIDATION` naming `kind_key`.
fn manual_provider(kind: &CapabilityKind) -> Result<Provider, AppError> {
    match provider_for_kind(kind.key) {
        Some(Provider::X | Provider::Tiktok | Provider::Linkedin | Provider::Google) => {
            Err(invalid("kind_key", "this kind connects through OAuth"))
        }
        Some(provider) => Ok(provider),
        None => Err(invalid("kind_key", "no provider connects this kind yet")),
    }
}

/// [`set_credentials`] for a new capability of `kind_key` called `name`.
async fn credentials_for_new(
    deps: &Deps,
    ctx: &Ctx,
    kind_key: &str,
    name: String,
    external_id: Option<String>,
    input: CredentialInput,
) -> Result<CapabilityOut, AppError> {
    let kind = connector_kind(kind_key)?;
    let provider = manual_provider(kind)?;
    let input = with_number(deps, kind.key, input).await?;
    let endpoint = input.endpoint().map(str::to_owned);
    let account = input.account();
    let mut external_id = external_id
        .map(|e| checked_external_id_of(kind.key, &e))
        .transpose()?;
    // A shop is held by its endpoint, a phone line by its number (or its name).
    if let Some(account) = &account {
        if external_id.as_ref().is_some_and(|e| e != account) {
            return Err(invalid(
                "external_id",
                "a shop's external id is its endpoint, a phone line's its number or its name at the PBX",
            ));
        }
        external_id = Some(account.clone());
    }
    let credential = built_credential(kind.key, provider, input, external_id.as_deref())?;
    let connector = adapter(deps, provider)?;
    let hosts = match &endpoint {
        Some(endpoint) => endpoint_hosts(deps, endpoint)?,
        None => credential_hosts(deps, connector.as_ref(), &credential)?,
    };
    let mut public = connected_public(
        &Value::Object(Map::new()),
        provider,
        None,
        &hosts,
        entered_access(&Value::Null, provider, &credential),
        None,
    );
    if let Some(endpoint) = &endpoint {
        public["endpoint"] = json!(endpoint);
    }
    let mut capability = Capability::new(
        CapabilityId(deps.ids.uuid()),
        ctx.workspace_id,
        NewCapability {
            kind_key: kind.key.to_owned(),
            key_detail: None,
            name,
            description: String::new(),
            external_id,
            connector_public: public,
            policy: kind.default_policy(),
        },
        ctx.now,
    )
    .map_err(capability_error)?;
    capability.declared_by_connection = ctx.agent_connection_id;

    // An account another live capability of the kind holds is refused before the provider is
    // asked anything (the insert catches a race with another connection).
    if let Some(account) = &capability.external_id {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        if account_held_elsewhere(repos.as_mut(), &capability, account).await? {
            return Err(account_taken(&capability.kind_key, account));
        }
    }
    let sealed = seal_credential(deps, ctx, &credential)?;
    // Mail and a shop reach hosts their credentials name: the tenant tier is rebuilt from the
    // committed row before they are probed.
    if matches!(provider, Provider::Mail | Provider::Mcp) {
        let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
        let in_force = version_in_force(repos.as_mut()).await?;
        capability.strategy_version_id = in_force.map(|v| v.as_uuid());
        let id = capability.id;
        repos
            .capabilities()
            .insert(capability.clone(), Some(sealed))
            .await?;
        record_credentials(repos.as_mut(), ctx, &capability, in_force).await?;
        repos.commit().await?;
        sync_hosts(deps, ctx.workspace_id).await?;
        probe_locked(deps, ctx, id, true).await?;
        return current(deps, ctx, id).await;
    }
    // A new row has no one to wait for: the provider is asked before the transaction opens.
    let public = adapter_public(&capability);
    let step = connector.on_connected(&credential, &public).await;
    let result = connector.probe(&credential, &public).await;
    drop(credential);
    merge_connection_step(&mut capability, step);

    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let in_force = version_in_force(repos.as_mut()).await?;
    capability.strategy_version_id = in_force.map(|v| v.as_uuid());
    repos
        .capabilities()
        .insert(capability.clone(), Some(sealed))
        .await
        .map_err(|e| match (&capability.external_id, e.code) {
            (Some(external_id), ErrorCode::Conflict) => {
                account_taken(&capability.kind_key, external_id)
            }
            _ => e,
        })?;
    record_credentials(repos.as_mut(), ctx, &capability, in_force).await?;
    let id = capability.id;
    apply_probe(deps, repos.as_mut(), ctx, capability, result).await?;
    let out = current_in(repos.as_mut(), ctx, id).await?;
    repos.commit().await?;
    allow_hosts(deps, ctx, &hosts);
    Ok(out)
}

/// [`set_credentials`] for existing capability `id`.
async fn credentials_for(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    external_id: Option<String>,
    input: CredentialInput,
) -> Result<CapabilityOut, AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut capability = locked(repos.as_mut(), id).await?;
    if capability.reach != Reach::Connector {
        return Err(invalid(
            "kind_key",
            "only a capability reached through a connector takes credentials",
        ));
    }
    not_retired(&capability)?;
    let kind = connector_kind(&capability.kind_key)?;
    // A secret left blank keeps the one sealed now: an edit changes only what it names.
    let input = match repos.capabilities().read_sealed(id).await? {
        Some(sealed) => match open_credential(deps, ctx.workspace_id, &sealed) {
            Ok(held) => kept_secrets(input, &held),
            Err(_) => input,
        },
        None => input,
    };
    let input = with_number(deps, kind.key, normalised(input)?).await?;
    let endpoint = input.endpoint().map(str::to_owned);
    let account = input.account();
    let mut external_id = external_id
        .map(|e| checked_external_id_of(kind.key, &e))
        .transpose()?;
    // A shop is held by its endpoint, a phone line by its number (or its name).
    if let Some(account) = &account {
        if external_id.as_ref().is_some_and(|e| e != account) {
            return Err(invalid(
                "external_id",
                "a shop's external id is its endpoint, a phone line's its number or its name at the PBX",
            ));
        }
        external_id = Some(account.clone());
    }
    let provider = manual_provider(kind)?;
    let replacing = capability.status == StoredStatus::Verified;
    let bound = match (&capability.external_id, external_id) {
        // The credential names its account (a shop's address, a line's number): a new one
        // rebinds it.
        (Some(held), Some(given)) if *held != given && account.is_some() => Some(given),
        (Some(held), Some(given)) if *held != given => {
            return Err(invalid(
                "external_id",
                "the capability holds another external account",
            ));
        }
        (Some(held), _) => Some(held.clone()),
        (None, given) => given,
    };
    // A new account for the capability: its earlier verification proved nothing about it.
    let rebinding = bound != capability.external_id;
    if rebinding
        && let Some(account) = &bound
        && account_held_elsewhere(repos.as_mut(), &capability, account).await?
    {
        return Err(account_taken(&capability.kind_key, account));
    }
    let credential = built_credential(kind.key, provider, input, bound.as_deref())?;
    let connector = adapter(deps, provider)?;
    let hosts = match &endpoint {
        Some(endpoint) => endpoint_hosts(deps, endpoint)?,
        None => credential_hosts(deps, connector.as_ref(), &credential)?,
    };
    let access = entered_access(
        &capability.connector_public["access"],
        provider,
        &credential,
    );
    capability.connector_public = connected_public(
        &capability.connector_public,
        provider,
        None,
        &hosts,
        access,
        None,
    );
    if let Some(endpoint) = &endpoint {
        capability.connector_public["endpoint"] = json!(endpoint);
    }
    capability.updated_at = ctx.now;

    // A working connection is replaced only by credentials that work: they are probed first,
    // and when they fail nothing is written and the ones in use stay.
    if replacing {
        allow_hosts(deps, ctx, &hosts);
        let trying = Capability {
            external_id: bound.clone(),
            ..capability.clone()
        };
        let trial = connector.probe(&credential, &adapter_public(&trying)).await;
        if !trial.ok {
            drop(repos);
            sync_hosts(deps, ctx.workspace_id).await?;
            return Err(replacement_refused(&trial));
        }
    }

    if matches!(provider, Provider::Mail | Provider::Mcp) {
        if provider == Provider::Mail {
            reset_mail_cursor(repos.as_mut(), id).await?;
        }
        let sealed = seal_credential(deps, ctx, &credential)?;
        if rebinding {
            rebind_account(
                repos.as_mut(),
                &mut capability,
                bound,
                Some(sealed),
                ctx.now,
            )
            .await?;
        } else {
            repos.capabilities().update(capability.clone()).await?;
            repos
                .capabilities()
                .set_sealed(id, Some(sealed), ctx.now)
                .await?;
        }
        let in_force = version_in_force(repos.as_mut()).await?;
        record_credentials(repos.as_mut(), ctx, &capability, in_force).await?;
        repos.commit().await?;
        sync_hosts(deps, ctx.workspace_id).await?;
        probe_locked(deps, ctx, id, true).await?;
        return current(deps, ctx, id).await;
    }
    // The provider is asked while the capability is locked (see the module docs), about the
    // binding being written.
    let probing = Capability {
        external_id: bound.clone(),
        ..capability.clone()
    };
    let sealed = seal_credential(deps, ctx, &credential)?;
    let public = adapter_public(&probing);
    let step = connector.on_connected(&credential, &public).await;
    let result = connector.probe(&credential, &public).await;
    drop(credential);

    if rebinding {
        rebind_account(
            repos.as_mut(),
            &mut capability,
            bound,
            Some(sealed),
            ctx.now,
        )
        .await?;
    } else {
        repos.capabilities().update(capability.clone()).await?;
        repos
            .capabilities()
            .set_sealed(id, Some(sealed), ctx.now)
            .await?;
    }
    // After a rebinding dropped the old account's facts, so the step's outcome is the new one's.
    merge_connection_step(&mut capability, step);
    let in_force = version_in_force(repos.as_mut()).await?;
    record_credentials(repos.as_mut(), ctx, &capability, in_force).await?;
    apply_probe(deps, repos.as_mut(), ctx, capability, result).await?;
    let out = current_in(repos.as_mut(), ctx, id).await?;
    repos.commit().await?;
    allow_hosts(deps, ctx, &hosts);
    Ok(out)
}

/// `input` with each secret it left blank taken from `held`, the credential sealed now, when
/// both have the same shape: a mailbox's login and password, a NetGSM password, a bearer token, a
/// Verimor key (and its number, when none is given).
/// Everything else is as given.
fn kept_secrets(input: CredentialInput, held: &Credential) -> CredentialInput {
    let keep = |given: String, old: &str| {
        if given.is_empty() {
            old.to_owned()
        } else {
            given
        }
    };
    match (input, held) {
        (
            CredentialInput::Mailbox {
                smtp_host,
                smtp_port,
                imap_host,
                imap_port,
                username,
                password,
                from_address,
                tls,
            },
            Credential::Mailbox {
                username: old_user,
                password: old_pass,
                ..
            },
        ) => CredentialInput::Mailbox {
            smtp_host,
            smtp_port,
            imap_host,
            imap_port,
            username: keep(username, old_user),
            password: keep(password, old_pass),
            from_address,
            tls,
        },
        (
            CredentialInput::NetgsmSms {
                usercode,
                password,
                msgheader,
            },
            Credential::NetgsmSms {
                password: old_pass, ..
            },
        ) => CredentialInput::NetgsmSms {
            usercode,
            password: keep(password, old_pass),
            msgheader,
        },
        (
            CredentialInput::NetgsmPbx {
                username,
                password,
                trunk,
                pbxnum,
            },
            Credential::NetgsmPbx {
                password: old_pass, ..
            },
        ) => CredentialInput::NetgsmPbx {
            username,
            password: keep(password, old_pass),
            trunk,
            pbxnum,
        },
        (CredentialInput::McpBearer { endpoint, token }, Credential::Bearer { token: old }) => {
            CredentialInput::McpBearer {
                endpoint,
                token: keep(token, old),
            }
        }
        (CredentialInput::TelegramBot { bot_token }, Credential::Bearer { token: old }) => {
            CredentialInput::TelegramBot {
                bot_token: keep(bot_token, old),
            }
        }
        (
            CredentialInput::NetsippPbx {
                service,
                key,
                trunk,
            },
            Credential::NetsippPbx {
                key: old,
                trunk: old_trunk,
                ..
            },
        ) => CredentialInput::NetsippPbx {
            service,
            key: keep(key, old),
            trunk: trunk.or_else(|| Some(old_trunk.clone())),
        },
        (
            CredentialInput::VerimorPbx { key, number },
            Credential::VerimorPbx {
                key: old,
                number: old_number,
            },
        ) => CredentialInput::VerimorPbx {
            key: keep(key, old),
            number: number.or_else(|| Some(old_number.clone())),
        },
        (input, _) => input,
    }
}

/// `VALIDATION` naming `credential`: the new credentials of a working connection failed their
/// probe, so the ones in use were kept. Carries the probe's `error_kind` and redacted `reason`.
fn replacement_refused(trial: &ProbeResult) -> AppError {
    let error = trial.error.as_ref();
    AppError::validation(
        "the new credentials did not pass the probe; the working ones were kept",
        json!({
            "field": "credential",
            "probe_failed": true,
            "error_kind": error.map(|e| e.kind()),
            "reason": error.and_then(|e| e.reason()),
        }),
    )
}

/// Writes `connector.credentials_set` about `capability`.
async fn record_credentials(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    capability: &Capability,
    in_force: Option<jt_strategy::StrategyVersionId>,
) -> Result<(), AppError> {
    let by_agent = matches!(ctx.actor, jt_ledger::Actor::Agent { .. });
    append(
        repos,
        ctx,
        "connector.credentials_set",
        "capability",
        capability.id,
        in_force,
        json!({ "kind_key": capability.kind_key, "by_agent": by_agent }),
    )
    .await
}

/// `input` with every field checked: identifiers trimmed, secrets as given; each 1 to its limit
/// in characters, without control characters, else `VALIDATION` naming `credential.<field>`.
fn normalised(input: CredentialInput) -> Result<CredentialInput, AppError> {
    let field = |name: &str, raw: &str| checked_field(name, raw, MAX_CREDENTIAL_FIELD_CHARS, true);
    let secret = |name: &str, raw: &str| checked_field(name, raw, MAX_SECRET_CHARS, false);
    let optional = |name: &str, raw: Option<String>| raw.map(|v| field(name, &v)).transpose();
    Ok(match input {
        CredentialInput::Mailbox {
            smtp_host,
            smtp_port,
            imap_host,
            imap_port,
            username,
            password,
            from_address,
            tls,
        } => {
            let expected = match tls {
                jt_connector::MailTls::Implicit => (465, 993),
                jt_connector::MailTls::StartTls => (587, 143),
            };
            if (smtp_port, imap_port) != expected {
                return Err(invalid("credential.tls", "mail ports must match TLS mode"));
            }
            let from_address = jt_inbox::normalise(jt_inbox::IdentityChannel::Email, &from_address)
                .map_err(|_| invalid("credential.from_address", "invalid sender email"))?;
            CredentialInput::Mailbox {
                smtp_host: field("smtp_host", &smtp_host)?.to_ascii_lowercase(),
                smtp_port,
                imap_host: field("imap_host", &imap_host)?.to_ascii_lowercase(),
                imap_port,
                username: field("username", &username)?,
                password: secret("password", &password)?,
                from_address,
                tls,
            }
        }
        CredentialInput::NetgsmSms {
            usercode,
            password,
            msgheader,
        } => CredentialInput::NetgsmSms {
            usercode: field("usercode", &usercode)?,
            password: secret("password", &password)?,
            msgheader: field("msgheader", &msgheader)?,
        },
        CredentialInput::NetgsmIys {
            usercode,
            password,
            brand_code,
        } => CredentialInput::NetgsmIys {
            usercode: field("usercode", &usercode)?,
            password: secret("password", &password)?,
            brand_code: field("brand_code", &brand_code)?,
        },
        CredentialInput::NetgsmPbx {
            username,
            password,
            trunk,
            pbxnum,
        } => CredentialInput::NetgsmPbx {
            username: field("username", &username)?,
            password: secret("password", &password)?,
            trunk: optional("trunk", trunk)?,
            pbxnum: optional("pbxnum", pbxnum)?,
        },
        // A pasted token is trimmed: the whitespace around it comes from copying it.
        CredentialInput::MetaToken { access_token } => CredentialInput::MetaToken {
            access_token: checked_field("access_token", &access_token, MAX_SECRET_CHARS, true)?,
        },
        CredentialInput::McpBearer { endpoint, token } => CredentialInput::McpBearer {
            endpoint: shop_endpoint(&endpoint)?,
            token: checked_field("token", &token, MAX_SECRET_CHARS, true)?,
        },
        // A pasted token is trimmed, and must read as BotFather's (`<bot id>:<secret>`).
        CredentialInput::TelegramBot { bot_token } => {
            let bot_token = checked_field("bot_token", &bot_token, MAX_SECRET_CHARS, true)?;
            if !telegram_token_shape(&bot_token) {
                return Err(invalid(
                    "credential.bot_token",
                    "a Telegram bot token reads <bot id>:<secret>, as BotFather gives it",
                ));
            }
            CredentialInput::TelegramBot { bot_token }
        }
        CredentialInput::NetsippPbx {
            service,
            key,
            trunk,
        } => CredentialInput::NetsippPbx {
            service: Some(service.chars().filter(|c| !c.is_whitespace()).collect())
                .filter(|s: &String| {
                    (6..=25).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
                })
                .ok_or_else(|| {
                    invalid(
                        "credential.service",
                        "the service number must be 6 to 25 digits",
                    )
                })?,
            key: checked_field("key", &key, MAX_SECRET_CHARS, true)?,
            trunk: trunk
                .map(|t| checked_field("trunk", &t, MAX_CREDENTIAL_FIELD_CHARS, true))
                .transpose()?,
        },
        // A pasted key is trimmed; a number is kept in the one form its account is held by.
        CredentialInput::VerimorPbx { key, number } => CredentialInput::VerimorPbx {
            key: checked_field("key", &key, MAX_SECRET_CHARS, true)?,
            number: number
                .map(|number| {
                    turkish_number(&number).ok_or_else(|| {
                        invalid(
                            "credential.number",
                            "the number must be one of the line's own, like 0850 123 45 67",
                        )
                    })
                })
                .transpose()?,
        },
    })
}

/// A Turkish number as typed, in the one form a Verimor line is held by (`90` and ten digits);
/// `None` when it does not read as one.
fn turkish_number(raw: &str) -> Option<String> {
    let punctuation = |c: char| c.is_whitespace() || matches!(c, '+' | '-' | '(' | ')' | '.');
    if !raw.chars().all(|c| c.is_ascii_digit() || punctuation(c)) {
        return None;
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.strip_prefix("00").unwrap_or(&digits);
    let national = match digits.len() {
        12 => digits.strip_prefix("90")?,
        11 => digits.strip_prefix('0')?,
        10 => digits,
        _ => return None,
    };
    (!national.starts_with('0')).then(|| format!("90{national}"))
}

/// `input` with the number (at Netsipp the outside line's name) it left out read from the provider
/// with its key: the account's only one. Several are `VALIDATION` naming `credential.number`
/// (`credential.trunk`), `number_needed`, with the list (`numbers`) to choose from; a key the
/// provider refuses, and an account with no number, are `VALIDATION` naming `credential.key`. Any
/// other credential is as given.
async fn with_number(
    deps: &Deps,
    kind_key: &str,
    mut input: CredentialInput,
) -> Result<CredentialInput, AppError> {
    let (asked, slot, field) = match &mut input {
        CredentialInput::VerimorPbx { key, number } => (
            Credential::VerimorPbx {
                key: key.clone(),
                number: String::new(),
            },
            number,
            "credential.number",
        ),
        CredentialInput::NetsippPbx {
            service,
            key,
            trunk,
        } => (
            Credential::NetsippPbx {
                service: service.clone(),
                key: key.clone(),
                trunk: String::new(),
            },
            trunk,
            "credential.trunk",
        ),
        _ => return Ok(input),
    };
    // Another kind's credential is refused by its shape, without a call.
    let (None, Some(provider)) = (
        &slot,
        provider_for_kind(kind_key).filter(|_| kind_key == asked.kind()),
    ) else {
        return Ok(input);
    };
    let telephony = deps
        .connectors
        .telephony(provider)
        .ok_or_else(|| AppError::conflict("no adapter serves this provider here"))?;
    let numbers = telephony.numbers(&asked).await.map_err(|e| {
        AppError::validation(
            "the provider did not take this key",
            json!({
                "field": "credential.key",
                "probe_failed": true,
                "error_kind": e.kind(),
                "reason": e.reason(),
            }),
        )
    })?;
    match numbers.as_slice() {
        [] => Err(AppError::validation(
            "this account has no phone number yet",
            json!({ "field": "credential.key", "reason": "no_number" }),
        )),
        [only] => {
            *slot = Some(only.clone());
            Ok(input)
        }
        _ => Err(AppError::validation(
            format!("this account has several numbers: name the one to call with ({field})"),
            json!({ "field": field, "reason": "number_needed", "numbers": numbers }),
        )),
    }
}

/// Whether `token` reads as a Telegram bot token: the bot's id (digits), `:`, then letters,
/// digits, `_` and `-` (`jt_telegram::token_ok` holds the same rule where the token is used).
fn telegram_token_shape(token: &str) -> bool {
    token.split_once(':').is_some_and(|(id, secret)| {
        !id.is_empty()
            && id.len() <= 20
            && id.bytes().all(|b| b.is_ascii_digit())
            && !secret.is_empty()
            && secret.len() <= 200
            && secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

/// The longest shop endpoint, in characters.
pub const MAX_ENDPOINT_CHARS: usize = 300;

/// A shop's MCP endpoint as typed, checked and in the one form it is stored and compared in:
/// `https`, a host, no user or password, no query or fragment, at most [`MAX_ENDPOINT_CHARS`];
/// its host in lower case (`url` does that), a bare host without its trailing `/`. Else
/// `VALIDATION` naming `credential.endpoint`, never repeating the value.
fn shop_endpoint(raw: &str) -> Result<String, AppError> {
    let bad = |why: &str| invalid("credential.endpoint", why);
    let raw = raw.trim();
    if raw.chars().count() > MAX_ENDPOINT_CHARS || raw.chars().any(char::is_control) {
        return Err(bad("the endpoint must be at most 300 characters"));
    }
    let url = Url::parse(raw).map_err(|_| bad("the endpoint must be an https URL"))?;
    if url.scheme() != "https" || url.host_str().is_none_or(str::is_empty) {
        return Err(bad("the endpoint must be an https URL"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad("the endpoint must not hold a user or password"));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(bad("the endpoint must not hold a query or fragment"));
    }
    let text = url.as_str();
    let text = if url.path() == "/" {
        text.trim_end_matches('/')
    } else {
        text
    };
    if text.chars().count() > MAX_ENDPOINT_CHARS {
        return Err(bad("the endpoint must be at most 300 characters"));
    }
    Ok(text.to_owned())
}

/// The host (with its port when not 443) a shop's `endpoint` reaches, checked with the tenant
/// host registry before anything is written.
fn endpoint_hosts(deps: &Deps, endpoint: &str) -> Result<Vec<String>, AppError> {
    let url =
        Url::parse(endpoint).map_err(|_| invalid("credential.endpoint", "invalid endpoint"))?;
    let host = match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_owned(),
        (None, _) => return Err(invalid("credential.endpoint", "invalid endpoint")),
    };
    deps.hosts.check(&host)?;
    Ok(vec![host])
}

/// One credential field checked (see [`normalised`]); the refusal never repeats the value.
fn checked_field(name: &str, raw: &str, max: usize, trim: bool) -> Result<String, AppError> {
    let value = if trim { raw.trim() } else { raw };
    let field = format!("credential.{name}");
    if value.trim().is_empty() {
        return Err(invalid(&field, &format!("{field} must not be blank")));
    }
    if value.chars().count() > max {
        return Err(invalid(
            &field,
            &format!("{field} must be at most {max} characters"),
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(invalid(
            &field,
            &format!("{field} must not hold control characters"),
        ));
    }
    Ok(value.to_owned())
}

/// The credential `input` makes for a capability of `kind_key`, served by `provider`, holding
/// the account `external_id`; `VALIDATION` naming `credential.kind` when the shape does not fit
/// the kind, or `external_id` when a pasted Page or WhatsApp token comes without its account.
fn built_credential(
    kind_key: &str,
    provider: Provider,
    input: CredentialInput,
    external_id: Option<&str>,
) -> Result<Credential, AppError> {
    let account = |what: &str| {
        external_id.map(str::to_owned).ok_or_else(|| {
            invalid(
                "external_id",
                &format!("a pasted {what} token needs its id in external_id"),
            )
        })
    };
    let shape = input.kind();
    match (provider, kind_key, input) {
        (
            Provider::Netgsm,
            "sms_line",
            CredentialInput::NetgsmSms {
                usercode,
                password,
                msgheader,
            },
        ) => Ok(Credential::NetgsmSms {
            usercode,
            password,
            msgheader,
        }),
        (
            Provider::Netgsm,
            "netgsm_pbx",
            CredentialInput::NetgsmPbx {
                username,
                password,
                trunk,
                pbxnum,
            },
        ) => Ok(Credential::NetgsmPbx {
            username,
            password,
            trunk,
            pbxnum,
        }),
        (
            Provider::Mail,
            "mailbox",
            CredentialInput::Mailbox {
                smtp_host,
                smtp_port,
                imap_host,
                imap_port,
                username,
                password,
                from_address,
                tls,
            },
        ) => Ok(Credential::Mailbox {
            smtp_host,
            smtp_port,
            imap_host,
            imap_port,
            username,
            password,
            from_address,
            tls,
            oauth: None,
        }),
        (Provider::Meta, "facebook_page", CredentialInput::MetaToken { access_token }) => {
            Ok(Credential::PageToken {
                page_id: account("page")?,
                token: access_token,
            })
        }
        (Provider::Meta, "whatsapp_cloud", CredentialInput::MetaToken { access_token }) => {
            // A pasted token's expiry is not known (a system user's token has none).
            Ok(Credential::WhatsAppCloud {
                phone_number_id: account("WhatsApp phone number")?,
                token: access_token,
                waba_id: None,
                expires_at: None,
            })
        }
        (Provider::Meta, _, CredentialInput::MetaToken { access_token }) => Ok(Credential::OAuth {
            access_token,
            refresh_token: None,
            expires_at: None,
            scopes: Vec::new(),
        }),
        (Provider::Mcp, "shop_mcp" | "tool_mcp", CredentialInput::McpBearer { token, .. }) => {
            Ok(Credential::Bearer { token })
        }
        (Provider::Telegram, "telegram", CredentialInput::TelegramBot { bot_token }) => {
            Ok(Credential::Bearer { token: bot_token })
        }
        (
            Provider::Netgsm,
            "netsipp_pbx",
            CredentialInput::NetsippPbx {
                service,
                key,
                trunk: Some(trunk),
            },
        ) => Ok(Credential::NetsippPbx {
            service,
            key,
            trunk,
        }),
        (
            Provider::Verimor,
            "verimor_pbx",
            CredentialInput::VerimorPbx {
                key,
                number: Some(number),
            },
        ) => Ok(Credential::VerimorPbx { key, number }),
        _ => {
            let expected = match (provider, kind_key) {
                (Provider::Netgsm, "sms_line") => "netgsm_sms",
                (Provider::Netgsm, "netsipp_pbx") => "netsipp_pbx",
                (Provider::Netgsm, _) => "netgsm_pbx",
                (Provider::Mail, _) => "mailbox",
                (Provider::Mcp, _) => "mcp_bearer",
                (Provider::Telegram, _) => "telegram_bot",
                (Provider::Verimor, _) => "verimor_pbx",
                _ => "meta_token",
            };
            Err(AppError::validation(
                format!("a {kind_key} capability takes {expected} credentials, not {shape}"),
                json!({ "field": "credential.kind", "expected": expected }),
            ))
        }
    }
}

/// [`SetCredentials::credential`] read strictly, its refusal repeating no value: an unknown or a
/// missing field keeps serde's message (which names the field only); an unknown `kind` and every
/// other refusal (a field that is not a string, a credential that is not an object) get a fixed
/// one.
fn credential_strict<'de, D: Deserializer<'de>>(d: D) -> Result<CredentialInput, D::Error> {
    let value = Value::deserialize(d)?;
    serde_json::from_value(value).map_err(|e| {
        let message = e.to_string();
        let message = if message.starts_with("unknown field")
            || message.starts_with("missing field")
        {
            format!("invalid credential: {message}")
        } else if message.starts_with("unknown variant") {
            "invalid credential: `kind` must be mailbox, netgsm_sms, netgsm_iys, netgsm_pbx, \
             meta_token, mcp_bearer, telegram_bot, netsipp_pbx or verimor_pbx"
                .to_owned()
        } else {
            "invalid credential: it must be an object with a `kind` and string fields".to_owned()
        };
        serde::de::Error::custom(message)
    })
}

// ---------------------------------------------------------------------------------------------
// Probing
// ---------------------------------------------------------------------------------------------

/// [`probe`] without its permission check: also run for capabilities just connected, which
/// first run the adapter's connection step (`connected`; see the module docs), and by the
/// scheduler's `probe_all` job (`super::jobs`), under a system context.
pub(crate) async fn probe_locked(
    deps: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
    connected: bool,
) -> Result<ProbeOut, AppError> {
    let ws = ctx.workspace_id;
    // Match mutation lock order (host guard before capability row) so a refresh cannot
    // overwrite a newer declaration or deadlock a concurrent credential attachment.
    let host_guard = if connected {
        None
    } else {
        Some(host_mutation_lock(deps, ws).await?)
    };
    let mut repos = deps.uow.tenant(ws).await?;
    let mut capability = locked(repos.as_mut(), id).await?;
    if capability.reach != Reach::Connector {
        return Err(AppError::conflict(
            "only a capability reached through a connector is probed",
        ));
    }
    not_retired(&capability)?;
    let provider = provider_for_kind(&capability.kind_key)
        .ok_or_else(|| AppError::conflict("no provider connects this kind yet"))?;
    let connector = adapter(deps, provider)?;
    let sealed = repos
        .capabilities()
        .read_sealed(id)
        .await?
        .ok_or_else(|| AppError::conflict("no credentials"))?;
    let credential = open_credential(deps, ws, &sealed)?;
    if matches!(
        capability.kind_key.as_str(),
        "mailbox" | "shop_mcp" | "tool_mcp"
    ) {
        sync_hosts_in(deps, ws, repos.as_mut()).await?;
    }
    if let Some(guard) = host_guard {
        guard.release().await?;
    }
    let public = adapter_public(&capability);
    let step = if connected {
        Some(connector.on_connected(&credential, &public).await)
    } else {
        None
    };
    let result = connector.probe(&credential, &public).await;
    drop(credential);
    if let Some(step) = step {
        merge_connection_step(&mut capability, step);
    }
    let out = apply_probe(deps, repos.as_mut(), ctx, capability, result).await?;
    repos.commit().await?;
    Ok(out)
}

/// Records probe `result` of `capability` (read through `lock` in `repos`): binds the account,
/// logs the run, moves the status, updates the public connector fields and writes
/// `connector.probe` when the status changed (see [`probe`]).
async fn apply_probe(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    mut capability: Capability,
    mut result: ProbeResult,
) -> Result<ProbeOut, AppError> {
    // Whatever the adapter reported, no secret-looking key goes further: not into the probe log,
    // the public fields or the answer.
    result.facts = screened(&result.facts);
    let result = bound_to_account(repos, &mut capability, result).await?;
    let run_id = ProbeRunId(deps.ids.uuid());
    let run = ProbeRun::from_result(
        run_id,
        ctx.workspace_id,
        capability.id,
        ctx.now,
        provider_for_kind(&capability.kind_key),
        &result,
    );
    let reason = run.reason.clone();
    repos.probe_runs().append(run).await?;
    let previous = capability.status;
    let status = status_after_probe(previous, &result);
    let error = if result.ok {
        None
    } else {
        result.error.as_ref()
    };
    let error_kind = error.map(|e| e.kind().to_owned());

    let mut public = object(&capability.connector_public);
    let mut health = json!({
        "ok": result.ok,
        "at": rfc3339(ctx.now)?,
        "latency_ms": result.latency_ms,
        "error_kind": error_kind,
        "reason": reason,
    });
    // The connection step's failure outlives the probes until the step runs again.
    if let Some(failure) = public.get("health").and_then(|h| h.get(ON_CONNECTED_ERROR)) {
        health[ON_CONNECTED_ERROR] = failure.clone();
    }
    public.insert("health".to_owned(), health);
    if result.ok {
        public.insert(RECONNECT_REQUIRED.to_owned(), json!(false));
        // The last success's facts replace the previous ones (screened above).
        if result.facts.is_object() {
            public.insert("facts".to_owned(), result.facts.clone());
        } else {
            public.remove("facts");
        }
        capability.last_verified_at = Some(ctx.now);
        capability.evidence = Some(Evidence {
            text: "probe".into(),
            refs: vec![run_id.to_string()],
        });
    } else if matches!(error, Some(ConnectorError::Auth { .. })) {
        public.insert(RECONNECT_REQUIRED.to_owned(), json!(true));
    }
    capability.connector_public = Value::Object(public);
    capability.status = status;
    capability.updated_at = ctx.now;
    repos.capabilities().update(capability.clone()).await?;

    if status != previous {
        let mut payload = json!({ "ok": result.ok });
        if let Some(kind) = &error_kind {
            payload["error_kind"] = json!(kind);
        }
        let in_force = version_in_force(repos).await?;
        append(
            repos,
            ctx,
            "connector.probe",
            "capability",
            capability.id,
            in_force,
            payload,
        )
        .await?;
    }
    Ok(ProbeOut {
        result: ProbeResultPublic {
            ok: result.ok,
            latency_ms: result.latency_ms,
            error_kind,
            error_reason: error.and_then(|e| e.reason()).map(str::to_owned),
            facts: result.facts.clone(),
        },
        status,
    })
}

/// `result` once the account it reached is checked against `capability`'s (see the module docs):
/// a success counts only when it names, as a string in `facts.account_id`, the capability's
/// external id, or, for a capability without one, an account no other live capability of its kind
/// holds (which the capability then takes). Anything else (no account named, or not as a string,
/// another account, an account held elsewhere) becomes `Permission` "account mismatch": a
/// credential never verifies an account it has not shown to be its own.
async fn bound_to_account(
    repos: &mut dyn TenantRepos,
    capability: &mut Capability,
    result: ProbeResult,
) -> Result<ProbeResult, AppError> {
    if !result.ok {
        return Ok(result);
    }
    let mismatch = || {
        ProbeResult::failure(
            result.latency_ms,
            ConnectorError::permission("account mismatch"),
        )
    };
    let Some(account) = result.facts["account_id"].as_str().map(str::to_owned) else {
        return Ok(mismatch());
    };
    if account.trim().is_empty() || account.chars().count() > MAX_EXTERNAL_ID_CHARS {
        return Ok(mismatch());
    }
    match &capability.external_id {
        Some(held) if *held == account => Ok(result),
        Some(_) => Ok(mismatch()),
        None => {
            if account_held_elsewhere(repos, capability, &account).await? {
                return Ok(mismatch());
            }
            capability.external_id = Some(account);
            Ok(result)
        }
    }
}

/// Whether a live capability of `capability`'s kind, other than it, holds `account`.
pub(crate) async fn account_held_elsewhere(
    repos: &mut dyn TenantRepos,
    capability: &Capability,
    account: &str,
) -> Result<bool, AppError> {
    let kind = CapabilityKind::parse(&capability.kind_key).map(|k| k.key);
    Ok(repos
        .capabilities()
        .list(CapabilityFilter {
            kind,
            ..CapabilityFilter::default()
        })
        .await?
        .iter()
        .any(|c| {
            c.id != capability.id
                && c.kind_key == capability.kind_key
                && c.status != StoredStatus::Retired
                && c.external_id.as_deref() == Some(account)
        }))
}

/// Binds `capability` (read through `lock` in `repos`) to the external account `external_id` as
/// an unproven binding, and writes it: whatever verified the previous binding proved nothing about
/// this one, so it reads `declared` again (a retired capability stays retired) with no
/// verification time and no evidence, its sealed credentials become `sealed` (`None` removes
/// them), and no reconnection is asked for (a declared capability reads as not connected on its
/// own). The public facts of the old account go with it: its last probe (`health`, which
/// [`health`] reads), the probe's facts, the OAuth asset's facts and the account (`facts`,
/// `asset`, `account`), and, when no credential replaces the dropped one, its public facts
/// (`access`, whose expiry would otherwise name a token that no longer exists). The provider and
/// the hosts stay, being the kind's. Every change of a connector capability's external
/// account goes through here (entering credentials for a new account here; editing a
/// capability's external id in `capability.update`), before anything probes the new binding.
/// An account another live capability of the kind holds is `CONFLICT` naming `kind_key` and
/// `external_id`, and nothing is written.
pub(crate) async fn rebind_account(
    repos: &mut dyn TenantRepos,
    capability: &mut Capability,
    external_id: Option<String>,
    sealed: Option<Vec<u8>>,
    at: OffsetDateTime,
) -> Result<(), AppError> {
    if let Some(account) = &external_id
        && account_held_elsewhere(repos, capability, account).await?
    {
        return Err(account_taken(&capability.kind_key, account));
    }
    if capability.kind_key == "mailbox" {
        reset_mail_cursor(repos, capability.id).await?;
    }
    capability.external_id = external_id;
    if capability.status != StoredStatus::Retired {
        capability.status = StoredStatus::Declared;
    }
    capability.last_verified_at = None;
    capability.evidence = None;
    let mut public = object(&capability.connector_public);
    for key in OLD_ACCOUNT_FACTS {
        public.remove(*key);
    }
    if capability.kind_key == "sms_line" {
        public.remove("iys");
        repos
            .capabilities()
            .set_iys_sealed(capability.id, None, at)
            .await?;
    }
    if sealed.is_none() {
        if capability.kind_key == "mailbox" {
            public.remove("hosts");
        }
        public.remove("access");
    }
    public.insert(RECONNECT_REQUIRED.to_owned(), json!(false));
    capability.connector_public = Value::Object(public);
    capability.updated_at = at;
    repos.capabilities().update(capability.clone()).await?;
    repos
        .capabilities()
        .set_sealed(capability.id, sealed, at)
        .await
}

/// `value` without any object key, at any depth (inside arrays too), that looks like a secret's
/// name ([`jt_capability::is_secret_looking_key`]): what a provider reports is shown and stored
/// only so screened.
fn screened(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| !is_secret_looking_key(key))
                .map(|(key, v)| (key.clone(), screened(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(screened).collect()),
        other => other.clone(),
    }
}

// ---------------------------------------------------------------------------------------------
// Shared steps
// ---------------------------------------------------------------------------------------------

/// The adapter of `provider`, else `CONFLICT`.
fn adapter(deps: &Deps, provider: Provider) -> Result<Arc<dyn Connector>, AppError> {
    deps.connectors
        .connector(provider)
        .ok_or_else(|| AppError::conflict(NO_ADAPTER))
}

/// The hosts `connector` reaches, each checked with the tenant host registry before anything is
/// written. A wildcard entry (`*.<name>`, a provider's media CDN) belongs to the fixed tier
/// alone: it is neither checked nor allowed in the tenant tier, nor stored with the capability.
fn adapter_hosts(deps: &Deps, connector: &dyn Connector) -> Result<Vec<String>, AppError> {
    let hosts: Vec<String> = connector
        .hosts()
        .iter()
        .filter(|h| !h.starts_with("*."))
        .map(|h| (*h).to_owned())
        .collect();
    for host in &hosts {
        deps.hosts.check(host)?;
    }
    Ok(hosts)
}

/// Allows `hosts` for the context's workspace, after a commit; a host that cannot be allowed is
/// logged, since the committed change holds.
fn allow_hosts(deps: &Deps, ctx: &Ctx, hosts: &[String]) {
    let distinct: BTreeSet<&String> = hosts.iter().collect();
    for host in distinct {
        if let Err(_e) = deps.hosts.allow(ctx.workspace_id, host) {
            tracing::warn!(
                workspace_id = %ctx.workspace_id,
                host,
                "a connector's host could not be allowed"
            );
        }
    }
}

/// `public` (an object, or none) with the facts of a connection whose credential is being
/// sealed: the provider, the account's name when given, the adapter's hosts added to those
/// already named, the credential's public facts (`access`), the asset's when given, and
/// `reconnect_required` cleared.
fn connected_public(
    public: &Value,
    provider: Provider,
    name: Option<&str>,
    hosts: &[String],
    access: Value,
    asset: Option<&Value>,
) -> Value {
    let mut out = object(public);
    out.insert("provider".to_owned(), json!(provider.key()));
    if let Some(name) = name {
        out.insert("name".to_owned(), json!(name));
    }
    if matches!(provider, Provider::Mail | Provider::Mcp) {
        out.remove("hosts");
    }
    let mut all: Vec<String> = out
        .get("hosts")
        .and_then(Value::as_array)
        .map(|named| {
            named
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    for host in hosts {
        if !all.iter().any(|h| h.trim().eq_ignore_ascii_case(host)) {
            all.push(host.clone());
        }
    }
    out.insert("hosts".to_owned(), json!(all));
    out.insert("access".to_owned(), access);
    if let Some(asset) = asset {
        out.insert("asset".to_owned(), asset.clone());
    }
    // A fresh credential is being sealed: nothing asks to be reconnected until a probe of it
    // fails with `Auth`.
    out.insert(RECONNECT_REQUIRED.to_owned(), json!(false));
    Value::Object(out)
}

/// `value`'s fields, or none when it is not an object.
pub(crate) fn object(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

/// The capability's public metadata with authoritative routing fields supplied at call time:
/// `kind_key`, `workspace_id`, and its optional `external_id` come from capability columns.
/// Stored tenant metadata cannot override the workspace or account an adapter acts on.
pub(crate) fn adapter_public(capability: &Capability) -> Value {
    let mut public = object(&capability.connector_public);
    public.insert("kind_key".to_owned(), json!(capability.kind_key));
    public.insert("workspace_id".to_owned(), json!(capability.workspace_id));
    match &capability.external_id {
        Some(account) => public.insert("external_id".to_owned(), json!(account)),
        None => public.remove("external_id"),
    };
    Value::Object(public)
}

/// The outcome `step` of the adapter's connection step, written into `capability`'s public
/// fields (see the module docs): an object's keys merged in, screened and never over a
/// connector-owned or connection key, and any earlier failure cleared; a failure kept, redacted,
/// in `health.on_connected_error`.
fn merge_connection_step(capability: &mut Capability, step: Result<Value, ConnectorError>) {
    let mut public = object(&capability.connector_public);
    let mut health = public.get("health").map(object).unwrap_or_default();
    match step {
        Ok(facts) => {
            if let Value::Object(facts) = screened(&facts) {
                for (key, value) in facts {
                    let owned = RESERVED_PUBLIC_KEYS.contains(&key.as_str())
                        || CONNECTION_KEYS.contains(&key.as_str());
                    if !owned {
                        public.insert(key, value);
                    }
                }
            }
            health.remove(ON_CONNECTED_ERROR);
        }
        Err(e) => {
            health.insert(
                ON_CONNECTED_ERROR.to_owned(),
                json!(redact_reason(&e.to_string())),
            );
        }
    }
    if health.is_empty() {
        public.remove("health");
    } else {
        public.insert("health".to_owned(), Value::Object(health));
    }
    capability.connector_public = Value::Object(public);
}

/// `credential` sealed for the context's workspace.
pub(crate) fn seal_credential(
    deps: &Deps,
    ctx: &Ctx,
    credential: &Credential,
) -> Result<Vec<u8>, AppError> {
    let plain = Zeroizing::new(
        serde_json::to_vec(credential)
            .map_err(|_| AppError::internal("the credentials cannot be sealed"))?,
    );
    deps.seal.seal(ctx.workspace_id, &plain)
}

/// The credential sealed in `sealed`, opened for `ws`.
pub(crate) fn open_credential(
    deps: &Deps,
    ws: jt_tenancy::WorkspaceId,
    sealed: &[u8],
) -> Result<Credential, AppError> {
    let plain = deps.seal.open(ws, sealed)?;
    serde_json::from_slice(&plain)
        .map_err(|_| AppError::internal("the sealed credentials cannot be read"))
}

/// Capability `id` as it stands, at `ctx.now`, read in a bundle of its own.
async fn current(deps: &Deps, ctx: &Ctx, id: CapabilityId) -> Result<CapabilityOut, AppError> {
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    current_in(repos.as_mut(), ctx, id).await
}

/// Capability `id` as it stands in `repos`, at `ctx.now`.
async fn current_in(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    id: CapabilityId,
) -> Result<CapabilityOut, AppError> {
    Ok(CapabilityOut::at(find(repos, id).await?, ctx.now))
}

/// `at` in RFC 3339.
fn rfc3339(at: OffsetDateTime) -> Result<String, AppError> {
    at.format(&Rfc3339)
        .map_err(|_| AppError::internal("a time cannot be written in RFC 3339"))
}

/// Mail hosts belong to the credential, not the provider's static endpoint list.
fn credential_hosts(
    deps: &Deps,
    connector: &dyn Connector,
    credential: &Credential,
) -> Result<Vec<String>, AppError> {
    let Credential::Mailbox {
        smtp_host,
        imap_host,
        ..
    } = credential
    else {
        return adapter_hosts(deps, connector);
    };
    let hosts: Vec<_> = [smtp_host.clone(), imap_host.clone()]
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for host in &hosts {
        if host.is_empty()
            || host.contains(['/', ':', '@', '*'])
            || host.chars().any(char::is_whitespace)
        {
            return Err(invalid("credential.host", "invalid mail hostname"));
        }
        deps.hosts.check(host)?;
    }
    Ok(hosts)
}
/// Refresh one instance's tenant tier under the same workspace guard as host mutations.
/// Mail calls use this even on instances where the scheduler is disabled.
pub(crate) async fn refresh_tenant_hosts(
    deps: &Deps,
    ws: jt_tenancy::WorkspaceId,
) -> Result<(), AppError> {
    let guard = host_mutation_lock(deps, ws).await?;
    let result = sync_hosts(deps, ws).await;
    guard.release().await?;
    result
}

/// Rebuild from committed live declarations, removing obsolete mailbox hosts while preserving
/// hosts shared by another capability. Called before probing the newly committed credentials.
pub(crate) async fn sync_hosts(deps: &Deps, ws: jt_tenancy::WorkspaceId) -> Result<(), AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    sync_hosts_in(deps, ws, r.as_mut()).await
}

/// Reuse a held tenant connection during a probe; the caller owns the host-mutation guard.
async fn sync_hosts_in(
    deps: &Deps,
    ws: jt_tenancy::WorkspaceId,
    r: &mut dyn TenantRepos,
) -> Result<(), AppError> {
    let hosts = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| {
            c.status != StoredStatus::Retired
                && c.reach == Reach::Connector
                && CapabilityKind::parse(&c.kind_key)
                    .is_some_and(|k| k.default_reach() == Reach::Connector)
        })
        .flat_map(|c| super::capabilities::declared_hosts(&c))
        .collect();
    deps.hosts.rebuild_from(ws, hosts)?;
    Ok(())
}

async fn reset_mail_cursor(r: &mut dyn TenantRepos, id: CapabilityId) -> Result<(), AppError> {
    let mut cursor = r.mail_cursors().get(id).await?;
    for position in cursor.mailboxes.values_mut() {
        *position = Default::default();
    }
    r.mail_cursors().store(id, cursor).await
}

/// All live host mutations share this guard through commit and registry update. A startup-only
/// snapshot replacement is unsafe while retirement, declaration or connection can interleave.
pub(crate) async fn host_mutation_lock(
    deps: &Deps,
    ws: jt_tenancy::WorkspaceId,
) -> Result<Box<dyn crate::ports::JobGuard>, AppError> {
    let name = format!("jeeta.hosts.{ws}");
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Some(guard) = deps.job_lock.try_acquire(&name).await? {
                return Ok(guard);
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .map_err(|_| AppError::conflict("another connection is updating tenant hosts"))?
}

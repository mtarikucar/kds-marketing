//! The connector ports: the platform's own provider apps ([`PlatformAppConfig`]), the provider
//! adapters ([`Connector`] and the operation traits beside it), their OAuth flows
//! ([`OAuthProvider`]) and the registry that hands them out ([`ConnectorRegistry`]).
//!
//! An adapter never holds an HTTP client of its own: every call goes through the egress client
//! (`jt_outbound`), so these traits say nothing about transport. Every failure is a
//! [`ConnectorError`], whose reasons are redacted when built; a credential travels only as a
//! [`Credential`] argument, never inside a result.
//!
//! The operation traits are consumed by later milestones (messages, posts, measurements, ads);
//! their request and result types here are minimal and may grow fields there.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use jt_connector::{ConnectorError, Credential, EventKind, ProbeResult, Provider};
/// Whether a WhatsApp recipient is a business-scoped user id rather than a number, for the Meta
/// adapter's send (`recipient` or `to`).
pub use jt_inbox::is_whatsapp_user_id;
/// The kinds a [`PublicEnvelope`] names, for the adapters that build one.
pub use jt_inbox::{PublicKind, SubjectKind};
/// How a template's changing parts are read, the same for Meta and for the inbox.
pub use jt_inbox::{named_variables, template_variables};
use jt_tenancy::WorkspaceId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::{Date, OffsetDateTime};
pub use url::Url;

use super::Masked;

// ---------------------------------------------------------------------------------------------
// The platform's provider apps
// ---------------------------------------------------------------------------------------------

/// The platform's Meta app (Facebook Login, the Graph API and the Meta webhooks). Platform
/// configuration from the environment, never per tenant: tenants connect their own accounts to
/// this app. `Debug` masks the app secret and the webhook verify token.
#[derive(Clone, PartialEq, Eq)]
pub struct MetaApp {
    pub app_id: String,
    pub app_secret: String,
    /// The token Meta echoes when it verifies the webhook URL (`hub.verify_token`).
    pub verify_token: String,
    /// The Facebook Login for Business configuration, when the app uses one instead of scopes.
    pub login_config_id: Option<String>,
    /// The configuration of WhatsApp embedded signup, when set.
    pub whatsapp_config_id: Option<String>,
    /// The login configuration of Instagram Unified Login, when set
    /// (`JEETA_META_INSTAGRAM_CONFIG_ID`, [`MetaApp::unified_login`]): Instagram accounts that
    /// would sign in with Instagram Login then sign in with it instead
    /// ([`OAuthFlow::InstagramUnified`]). Unset, nothing changes.
    pub instagram_config_id: Option<String>,
    /// The Graph API version, e.g. `"v19.0"`; `None` lets the adapter use its default.
    pub graph_version: Option<String>,
    /// Whether Facebook Login flows ask for the comment scopes (`JEETA_META_COMMENT_SCOPES`,
    /// default off): set by the operator once Meta's App Review granted them, since the live
    /// app's scopes, login configuration and webhook fields stay exactly as submitted until then
    /// (spec 2026-10-30-inbox-comments-marketplace-design.md D11). Off, every Meta request is
    /// what it was before comments.
    pub comment_scopes: bool,
}

impl MetaApp {
    /// The login configuration of Instagram Unified Login, trimmed; `None` when unset or blank.
    pub fn unified_login(&self) -> Option<&str> {
        self.instagram_config_id
            .as_deref()
            .map(str::trim)
            .filter(|config| !config.is_empty())
    }
}

impl fmt::Debug for MetaApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MetaApp")
            .field("app_id", &self.app_id)
            .field("app_secret", &Masked)
            .field("verify_token", &Masked)
            .field("login_config_id", &self.login_config_id)
            .field("whatsapp_config_id", &self.whatsapp_config_id)
            .field("instagram_config_id", &self.instagram_config_id)
            .field("graph_version", &self.graph_version)
            .field("comment_scopes", &self.comment_scopes)
            .finish()
    }
}

/// The platform's Instagram app (Instagram Login, for a tenant that connects Instagram alone).
/// `Debug` masks the app secret.
#[derive(Clone, PartialEq, Eq)]
pub struct InstagramApp {
    pub app_id: String,
    pub app_secret: String,
    /// Whether Instagram Login flows ask for the comment scopes
    /// (`JEETA_INSTAGRAM_COMMENT_SCOPES`, default off), as [`MetaApp::comment_scopes`] for
    /// Facebook Login.
    pub comment_scopes: bool,
    /// Whether Instagram Login flows ask for the direct-message scope,
    /// `instagram_business_manage_messages` (`JEETA_INSTAGRAM_MESSAGE_SCOPES`, default off): set
    /// by the operator once the Instagram product offers that permission (Instagram refuses a
    /// whole sign-in that asks for one the app is not set up for). Then `instagram_dm`, an
    /// Instagram Login account's direct messages, connects through Instagram Login, without a
    /// Facebook Page (`usecases::connector::start_oauth`); off, every Instagram Login request is
    /// what it was before.
    pub message_scopes: bool,
}

impl fmt::Debug for InstagramApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InstagramApp")
            .field("app_id", &self.app_id)
            .field("app_secret", &Masked)
            .field("comment_scopes", &self.comment_scopes)
            .field("message_scopes", &self.message_scopes)
            .finish()
    }
}

/// The platform's X app (OAuth 2.0 confidential client). `Debug` masks the client secret.
#[derive(Clone, PartialEq, Eq)]
pub struct XApp {
    pub client_id: String,
    pub client_secret: String,
    /// Whether flows may ask for the ad scopes (`ads.read`, `ads.write`): set by the operator
    /// once X gave the app access to its Ads API (`JEETA_X_AD_SCOPES`). Every X flow then asks
    /// for them (X keeps one grant per user and app: a new sign-in replaces the earlier
    /// tokens), and without them `x_ads` flows are refused.
    pub ad_scopes: bool,
}

impl fmt::Debug for XApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("XApp")
            .field("client_id", &self.client_id)
            .field("client_secret", &Masked)
            .field("ad_scopes", &self.ad_scopes)
            .finish()
    }
}

/// The platform's TikTok app (Login Kit and the Content Posting API). TikTok names its client id
/// the client key. `Debug` masks the client secret.
#[derive(Clone, PartialEq, Eq)]
pub struct TiktokApp {
    pub client_key: String,
    pub client_secret: String,
}

impl fmt::Debug for TiktokApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TiktokApp")
            .field("client_key", &self.client_key)
            .field("client_secret", &Masked)
            .finish()
    }
}

/// The platform's TikTok for Business app (the Marketing API): another app than the TikTok app
/// accounts post through, registered at TikTok's API for Business portal, which an advertiser
/// authorizes for their ad accounts (design 2026-11-11 §3.3). `Debug` masks the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct TiktokAdsApp {
    pub app_id: String,
    pub secret: String,
}

impl fmt::Debug for TiktokAdsApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TiktokAdsApp")
            .field("app_id", &self.app_id)
            .field("secret", &Masked)
            .finish()
    }
}

/// The platform's TikTok Business Messaging app: a TikTok for Business developer app (registered
/// at TikTok's API for Business portal, `business-api.tiktok.com`) that TikTok granted Business
/// Messaging access, which a TikTok business account authorizes to read and send its direct
/// messages. Another app than the TikTok app accounts post through (Login Kit); it may be the
/// same developer app as the ads one ([`TiktokAdsApp`]) when TikTok granted that app Business
/// Messaging too, configured apart all the same. Its secret also signs the webhooks TikTok sends
/// for it. `Debug` masks the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct TiktokDmApp {
    pub app_id: String,
    pub secret: String,
}

impl fmt::Debug for TiktokDmApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TiktokDmApp")
            .field("app_id", &self.app_id)
            .field("secret", &Masked)
            .finish()
    }
}

/// The platform's LinkedIn app (Sign In with LinkedIn using OpenID Connect, Share on LinkedIn
/// and, once LinkedIn approves each, the Community Management API and the Advertising API).
/// `Debug` masks the client secret.
#[derive(Clone, PartialEq, Eq)]
pub struct LinkedinApp {
    pub client_id: String,
    pub client_secret: String,
    /// Whether flows may ask for the organization scopes (`r_organization_social`,
    /// `w_organization_social`, `rw_organization_admin`): set by the operator once LinkedIn has
    /// approved the Community Management API for the app (`JEETA_LINKEDIN_ORG_SCOPES`), since
    /// LinkedIn refuses a whole authorize request that names a scope the app was not granted.
    /// Every LinkedIn flow then asks for them (LinkedIn invalidates a member's earlier tokens
    /// when a flow asks for another set of scopes); without them, `linkedin_page` flows are
    /// refused.
    pub organization_scopes: bool,
    /// Whether flows may ask for the ad scopes (`rw_ads`, `r_ads`, `r_ads_reporting`, and the
    /// two an ad's own post needs, `w_organization_social` and `r_organization_social`): set by
    /// the operator once LinkedIn has approved the Advertising API for the app
    /// (`JEETA_LINKEDIN_AD_SCOPES`). As with the organization scopes, every LinkedIn flow then
    /// asks for them, and without them `linkedin_ads` flows are refused.
    pub ad_scopes: bool,
    /// The `LinkedIn-Version` of the REST API calls, `YYYYMM` (`JEETA_LINKEDIN_API_VERSION`);
    /// `None` lets the adapter use its pinned default.
    pub api_version: Option<String>,
}

impl fmt::Debug for LinkedinApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkedinApp")
            .field("client_id", &self.client_id)
            .field("client_secret", &Masked)
            .field("organization_scopes", &self.organization_scopes)
            .field("ad_scopes", &self.ad_scopes)
            .field("api_version", &self.api_version)
            .finish()
    }
}

/// The platform's Google app: the OAuth client of the Google Cloud project whose access level
/// the Google Ads API calls run under (design 2026-11-11 §3.1). `Debug` masks the client secret.
#[derive(Clone, PartialEq, Eq)]
pub struct GoogleApp {
    pub client_id: String,
    pub client_secret: String,
}

impl fmt::Debug for GoogleApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleApp")
            .field("client_id", &self.client_id)
            .field("client_secret", &Masked)
            .finish()
    }
}

/// The platform's Microsoft app: an Entra ID (Azure) app registration for any organization's and
/// personal Microsoft accounts, which mailboxes on Outlook, Hotmail and Microsoft 365 sign in with
/// (IMAP and SMTP through `XOAUTH2`). `Debug` masks the client secret.
#[derive(Clone, PartialEq, Eq)]
pub struct MicrosoftApp {
    pub client_id: String,
    pub client_secret: String,
}

impl fmt::Debug for MicrosoftApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MicrosoftApp")
            .field("client_id", &self.client_id)
            .field("client_secret", &Masked)
            .finish()
    }
}

/// The platform's provider apps and its public address, read-only. The binary implements it from
/// the environment; an app that is not configured is `None`, and the kinds it serves cannot be
/// connected by OAuth.
pub trait PlatformAppConfig: Send + Sync {
    fn meta_app(&self) -> Option<MetaApp>;
    fn instagram_app(&self) -> Option<InstagramApp>;
    fn x_app(&self) -> Option<XApp>;
    /// The TikTok app; `None` (the default) while it is not configured.
    fn tiktok_app(&self) -> Option<TiktokApp> {
        None
    }
    /// The TikTok for Business app; `None` (the default) while it is not configured.
    fn tiktok_ads_app(&self) -> Option<TiktokAdsApp> {
        None
    }
    /// The TikTok Business Messaging app; `None` (the default) while it is not configured, and
    /// then `tiktok_dm` cannot be connected and its webhook takes nothing.
    fn tiktok_dm_app(&self) -> Option<TiktokDmApp> {
        None
    }
    /// The LinkedIn app; `None` (the default) while it is not configured.
    fn linkedin_app(&self) -> Option<LinkedinApp> {
        None
    }
    /// The Google app; `None` (the default) while it is not configured. Gmail mailboxes sign in
    /// with it too (`OAuthCallback::GoogleMail`).
    fn google_app(&self) -> Option<GoogleApp> {
        None
    }
    /// The Microsoft app; `None` (the default) while it is not configured, and then an Outlook
    /// mailbox connects with a password only.
    fn microsoft_app(&self) -> Option<MicrosoftApp> {
        None
    }
    /// Where the panel is reached from outside, for OAuth redirect URIs and webhook URLs; `None`
    /// while it is not configured, and then no flow starts and no webhook URL is shown (the
    /// binary requires it whenever a provider app is configured).
    fn public_base_url(&self) -> Option<Url>;
    /// Whether outreach is on (spec 2026-10-30-leads-pool-outreach-design.md D24). The
    /// production binary answers always yes since the owner retired the platform switch
    /// `JEETA_OUTREACH_ENABLED` (2026-12-15); a configuration without one (and test doubles)
    /// answers no, so the fence that reads it (F2 at launch, dispatch and claim, and the
    /// business-recipient basis) stays covered.
    fn outreach_enabled(&self) -> bool {
        false
    }
    /// The platform switch `JEETA_TIKTOK_VIDEO_PULL`: off (the default) until the operator turns
    /// it on. While it is off a TikTok video is uploaded (`FILE_UPLOAD`); once it is on, TikTok
    /// pulls it from a signed file-store URL (`PULL_FROM_URL`), which needs the file store's
    /// public host verified for the TikTok app in TikTok's developer portal
    /// (`docs/operations/tiktok.md` §7).
    fn tiktok_video_pull(&self) -> bool {
        false
    }
    /// The platform's own mailbox, which sends the mail about a person's account (a password
    /// reset link: `usecases::auth::request_password_reset`); `None` (the default) while it is
    /// not configured (`JEETA_ACCOUNT_MAIL_*`), and then no such mail is sent.
    fn account_mailbox(&self) -> Option<AccountMailbox> {
        None
    }
    /// Who lets offered modules onto the showcase (`usecases::showcase`): the emails, lowercase,
    /// of the accounts that answer. Empty (the default) while `JEETA_SHOWCASE_REVIEWERS` is not
    /// set, and then every offer waits.
    fn showcase_reviewers(&self) -> Vec<String> {
        Vec::new()
    }
}

/// The platform's own mailbox for account mail, sent over SMTP with mandatory TLS. It belongs to
/// no workspace: its host enters the egress tenant tier under [`ACCOUNT_MAIL_SCOPE`] alone.
/// `Debug` masks the password.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountMailbox {
    pub smtp_host: String,
    /// 465 with [`jt_connector::MailTls::Implicit`], 587 with [`jt_connector::MailTls::StartTls`].
    pub smtp_port: u16,
    pub tls: jt_connector::MailTls,
    pub username: String,
    pub password: String,
    /// The `From` address.
    pub from_address: String,
    /// The `From` display name.
    pub from_name: String,
}

impl AccountMailbox {
    /// The mailbox as the mail adapter's credential. The adapter checks the IMAP half too, but
    /// never opens it for sending, so it repeats the SMTP host with the IMAP port of the same
    /// TLS mode.
    pub fn credential(&self) -> Credential {
        let imap_port = match self.tls {
            jt_connector::MailTls::Implicit => 993,
            jt_connector::MailTls::StartTls => 143,
        };
        Credential::Mailbox {
            smtp_host: self.smtp_host.clone(),
            smtp_port: self.smtp_port,
            imap_host: self.smtp_host.clone(),
            imap_port,
            username: self.username.clone(),
            password: self.password.clone(),
            from_address: self.from_address.clone(),
            tls: self.tls,
            oauth: None,
        }
    }

    /// The host as the egress tier names it: `host:port`.
    pub fn egress_host(&self) -> String {
        format!("{}:{}", self.smtp_host, self.smtp_port)
    }
}

impl fmt::Debug for AccountMailbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountMailbox")
            .field("smtp_host", &self.smtp_host)
            .field("smtp_port", &self.smtp_port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .field("password", &"***")
            .field("from_address", &self.from_address)
            .field("from_name", &self.from_name)
            .finish()
    }
}

/// The egress scope the platform's account mail is sent under: a reserved id no workspace has
/// (ids are UUIDv7, this one is version 0), whose tenant tier holds the account mailbox's SMTP
/// host and nothing else.
pub const ACCOUNT_MAIL_SCOPE: WorkspaceId = WorkspaceId(uuid::Uuid::from_u128(
    0x6a65_6574_6100_0000_0000_6163_636f_756e,
));

/// The app an OAuth flow signs in with, as the last segment of its redirect URI names it
/// (`{public base URL}/oauth/callback/{key}`): each provider app registers its own redirect URI.
/// A flow keeps its app from start to completion (`OAuthPendingRow::app`), and a credential an
/// OAuth flow issued records it (`connector_public.access.app`; a pasted Meta token records
/// `meta`), so a reconnection signs in with the app that issued the credential.
///
/// | callback | app | a new connection of | a reconnection of |
/// |---|---|---|---|
/// | `meta` | the Meta app (Facebook Login) | every Meta kind but `instagram` | every Meta capability the Meta app issued, `instagram` ones included (through their Page) |
/// | `instagram` | the Instagram app (Instagram Login) | `instagram`; `instagram_dm` too while the app's message flag is on, for a workspace whose Instagram account the Instagram app issued or that has no Meta app (`usecases::connector::start_oauth`) | an `instagram` or `instagram_dm` capability the Instagram app issued |
/// | `x` | the X app | `x`, `x_ads` (the latter only with the ad scopes) | the same |
/// | `tiktok` | the TikTok app | `tiktok` | `tiktok` |
/// | `tiktok_ads` | the TikTok for Business app | `tiktok_ads` | `tiktok_ads` |
/// | `tiktok_dm` | the TikTok Business Messaging app | `tiktok_dm` | `tiktok_dm` |
/// | `linkedin` | the LinkedIn app | `linkedin_member`, `linkedin_page` (the latter only with the organization scopes) | the same |
/// | `google` | the Google app | `google_ads` | `google_ads` |
/// | `google_mail` | the Google app, asking for Gmail | `mailbox` (flow `google_mail`) | a `mailbox` it issued |
/// | `microsoft_mail` | the Microsoft app | `mailbox` (flow `microsoft_mail`) | a `mailbox` it issued |
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuthCallback {
    Meta,
    Instagram,
    X,
    Tiktok,
    TiktokAds,
    TiktokDm,
    Linkedin,
    Google,
    GoogleMail,
    MicrosoftMail,
}

impl OAuthCallback {
    /// Every callback, in a fixed order.
    pub fn all() -> &'static [OAuthCallback] {
        &[
            OAuthCallback::Meta,
            OAuthCallback::Instagram,
            OAuthCallback::X,
            OAuthCallback::Tiktok,
            OAuthCallback::TiktokAds,
            OAuthCallback::TiktokDm,
            OAuthCallback::Linkedin,
            OAuthCallback::Google,
            OAuthCallback::GoogleMail,
            OAuthCallback::MicrosoftMail,
        ]
    }

    /// The redirect URI's last segment, also what is stored: `meta`, `instagram`, `x`, `tiktok`,
    /// `tiktok_ads`, `tiktok_dm`, `linkedin`, `google`, `google_mail` or `microsoft_mail`.
    pub fn key(self) -> &'static str {
        match self {
            OAuthCallback::Meta => "meta",
            OAuthCallback::Instagram => "instagram",
            OAuthCallback::X => "x",
            OAuthCallback::Tiktok => "tiktok",
            OAuthCallback::TiktokAds => "tiktok_ads",
            OAuthCallback::TiktokDm => "tiktok_dm",
            OAuthCallback::Linkedin => "linkedin",
            OAuthCallback::Google => "google",
            OAuthCallback::GoogleMail => "google_mail",
            OAuthCallback::MicrosoftMail => "microsoft_mail",
        }
    }

    /// The callback whose key is `key`, if one is.
    pub fn parse(key: &str) -> Option<OAuthCallback> {
        OAuthCallback::all()
            .iter()
            .copied()
            .find(|c| c.key() == key)
    }

    /// The provider whose flows come back here: Instagram Login is a Meta flow.
    pub fn provider(self) -> Provider {
        match self {
            OAuthCallback::Meta | OAuthCallback::Instagram => Provider::Meta,
            OAuthCallback::X => Provider::X,
            OAuthCallback::Tiktok | OAuthCallback::TiktokAds | OAuthCallback::TiktokDm => {
                Provider::Tiktok
            }
            OAuthCallback::Linkedin => Provider::Linkedin,
            OAuthCallback::Google => Provider::Google,
            OAuthCallback::GoogleMail | OAuthCallback::MicrosoftMail => Provider::Mail,
        }
    }

    /// The app a new connection of `kind_key` with `provider` signs in with (see the table
    /// above); `None` for a provider without OAuth (NetGSM).
    pub fn of_flow(provider: Provider, kind_key: &str) -> Option<OAuthCallback> {
        match provider {
            Provider::Meta if kind_key == "instagram" => Some(OAuthCallback::Instagram),
            Provider::Meta => Some(OAuthCallback::Meta),
            Provider::X => Some(OAuthCallback::X),
            Provider::Tiktok if kind_key == "tiktok_ads" => Some(OAuthCallback::TiktokAds),
            Provider::Tiktok if kind_key == "tiktok_dm" => Some(OAuthCallback::TiktokDm),
            Provider::Tiktok => Some(OAuthCallback::Tiktok),
            Provider::Linkedin => Some(OAuthCallback::Linkedin),
            Provider::Google => Some(OAuthCallback::Google),
            Provider::Netgsm
            | Provider::Mail
            | Provider::Mcp
            | Provider::Telegram
            | Provider::Verimor => None,
        }
    }
}

/// The app an OAuth flow runs under. Meta serves two login flows: Facebook Login with the Meta
/// app, and Instagram Login with the Instagram app; the variant tells the adapter which. A
/// LinkedIn flow's app says whether the flow asks for the organization scopes
/// ([`LinkedinApp::organization_scopes`]) and the ad scopes ([`LinkedinApp::ad_scopes`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OAuthApp {
    Meta(MetaApp),
    Instagram(InstagramApp),
    X(XApp),
    Tiktok(TiktokApp),
    TiktokAds(TiktokAdsApp),
    TiktokDm(TiktokDmApp),
    Linkedin(LinkedinApp),
    Google(GoogleApp),
    Microsoft(MicrosoftApp),
}

impl OAuthApp {
    /// The public client id: the Meta or Instagram app id, the X, LinkedIn or Google client id,
    /// the TikTok client key, or the TikTok for Business (ads or messaging) app id.
    pub fn client_id(&self) -> &str {
        match self {
            OAuthApp::Meta(app) => &app.app_id,
            OAuthApp::Instagram(app) => &app.app_id,
            OAuthApp::X(app) => &app.client_id,
            OAuthApp::Tiktok(app) => &app.client_key,
            OAuthApp::TiktokAds(app) => &app.app_id,
            OAuthApp::TiktokDm(app) => &app.app_id,
            OAuthApp::Linkedin(app) => &app.client_id,
            OAuthApp::Google(app) => &app.client_id,
            OAuthApp::Microsoft(app) => &app.client_id,
        }
    }

    /// The client secret, for the token exchange only.
    pub fn client_secret(&self) -> &str {
        match self {
            OAuthApp::Meta(app) => &app.app_secret,
            OAuthApp::Instagram(app) => &app.app_secret,
            OAuthApp::X(app) => &app.client_secret,
            OAuthApp::Tiktok(app) => &app.client_secret,
            OAuthApp::TiktokAds(app) => &app.secret,
            OAuthApp::TiktokDm(app) => &app.secret,
            OAuthApp::Linkedin(app) => &app.client_secret,
            OAuthApp::Google(app) => &app.client_secret,
            OAuthApp::Microsoft(app) => &app.client_secret,
        }
    }
}

/// A variant of a provider's sign-in, chosen when a flow starts and kept with it to its
/// completion (`OAuthPendingRow::flow`): the authorize URL, the code exchange and the asset
/// listing each follow it ([`OAuthProvider::authorize_url_for`],
/// [`OAuthProvider::exchange_for`], [`OAuthProvider::list_assets_for`]). A flow without one is the
/// provider's own sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuthFlow {
    /// Meta's WhatsApp Embedded Signup for a number the business already uses in the WhatsApp
    /// Business app, which keeps working beside the Cloud API ("coexistence",
    /// <https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-business-app-users>):
    /// signed in with the Meta app's WhatsApp configuration (`MetaApp::whatsapp_config_id`), it
    /// connects `whatsapp_cloud` only.
    WhatsappBusinessApp,
    /// Meta's "Instagram API with Unified Login"
    /// (<https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-unified-login/get-started>),
    /// the successor of Instagram Login: signed in with the Meta app's Instagram configuration
    /// (`MetaApp::instagram_config_id`), without a Facebook Page, it connects `instagram` and its
    /// messages, `instagram_dm`. Never asked for: the use cases take it wherever Instagram Login
    /// would have been taken, while the configuration is set.
    InstagramUnified,
    /// A Gmail or Google Workspace mailbox signed in with the Google app (`https://mail.google.com/`),
    /// reached over IMAP and SMTP with `XOAUTH2`; it connects `mailbox` only.
    GoogleMail,
    /// An Outlook, Hotmail or Microsoft 365 mailbox signed in with the Microsoft app; it connects
    /// `mailbox` only.
    MicrosoftMail,
}

impl OAuthFlow {
    /// Every flow, in a fixed order.
    pub fn all() -> &'static [OAuthFlow] {
        &[
            OAuthFlow::WhatsappBusinessApp,
            OAuthFlow::InstagramUnified,
            OAuthFlow::GoogleMail,
            OAuthFlow::MicrosoftMail,
        ]
    }

    /// Its key, also what is stored: `whatsapp_business_app`, `instagram_unified`, `google_mail`
    /// or `microsoft_mail`.
    pub fn key(self) -> &'static str {
        match self {
            OAuthFlow::WhatsappBusinessApp => "whatsapp_business_app",
            OAuthFlow::InstagramUnified => "instagram_unified",
            OAuthFlow::GoogleMail => "google_mail",
            OAuthFlow::MicrosoftMail => "microsoft_mail",
        }
    }

    /// The app a new connection through the flow signs in with, when the flow fixes one (the mail
    /// sign-ins: each its own callback).
    pub fn callback(self) -> Option<OAuthCallback> {
        match self {
            OAuthFlow::WhatsappBusinessApp | OAuthFlow::InstagramUnified => None,
            OAuthFlow::GoogleMail => Some(OAuthCallback::GoogleMail),
            OAuthFlow::MicrosoftMail => Some(OAuthCallback::MicrosoftMail),
        }
    }

    /// The flow whose key is `key`, if one is.
    pub fn parse(key: &str) -> Option<OAuthFlow> {
        OAuthFlow::all().iter().copied().find(|f| f.key() == key)
    }

    /// The capability kinds the flow connects, the one it is offered for first.
    pub fn kind_keys(self) -> &'static [&'static str] {
        match self {
            OAuthFlow::WhatsappBusinessApp => &["whatsapp_cloud"],
            OAuthFlow::InstagramUnified => &["instagram", "instagram_dm"],
            OAuthFlow::GoogleMail | OAuthFlow::MicrosoftMail => &["mailbox"],
        }
    }

    /// Whether a person may ask for the flow by name ([`crate::usecases::connector::start_oauth`],
    /// the connect page): Unified Login is the use cases' own choice in place of Instagram Login.
    pub fn offered(self) -> bool {
        self != OAuthFlow::InstagramUnified
    }
}

/// What a WhatsApp Business app shares once, when its number has been onboarded beside it
/// ([`MessagingSender::request_app_sync`]): its contacts, or its chat history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppSync {
    /// The app's contacts (Meta's `sync_type: smb_app_state_sync`).
    Contacts,
    /// The app's one-to-one chat history (Meta's `sync_type: history`).
    History,
}

impl AppSync {
    /// Its key, as stored: `contacts` or `history`.
    pub fn key(self) -> &'static str {
        match self {
            AppSync::Contacts => "contacts",
            AppSync::History => "history",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Requests and results
// ---------------------------------------------------------------------------------------------

/// The provider's id for something sent or started: an SMS job id, a message id, a call's
/// correlation id, a consent request's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendReceipt {
    pub provider_id: String,
    /// Cost in minor currency units when reported by the provider; unknown stays `None`.
    #[serde(default)]
    pub cost_minor: Option<i64>,
}

/// A WhatsApp message template as the provider holds it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MessageTemplate {
    pub id: String,
    pub name: String,
    pub language: String,
    /// `utility`, `marketing` or `authentication`: the provider's own word, which it may change.
    pub category: String,
    /// `approved`, `pending`, `rejected`, `paused`, `disabled`, ...: the provider's own word.
    pub status: String,
    /// Why it was rejected, in the provider's word.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejected_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer: Option<String>,
    /// The body's variables, in the order they are filled.
    pub variables: Vec<String>,
    /// Whether filling the body's variables is all a send takes: no picture, no variable in a
    /// header or a link, no code.
    pub plain: bool,
}

/// A template to be sent for approval, already checked (`jt_inbox::check_template`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateDraft {
    pub name: String,
    pub language: String,
    /// `utility` or `marketing`.
    pub category: String,
    pub body: String,
    pub footer: Option<String>,
    /// Each variable of the body with its example, in order.
    pub examples: Vec<(String, String)>,
}

/// An approved template as it goes to one person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboundTemplate {
    pub name: String,
    pub language: String,
    /// Each variable of the body with its value, in order.
    pub values: Vec<(String, String)>,
}

/// What a PBX said of a call it placed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallReceipt {
    /// The call's correlation id, chosen when it was placed; its events carry it.
    pub provider_id: String,
    /// The PBX's own id of the live call ([`Telephony::hangup`] takes it), when it gave one: the
    /// placing side's phone picked up.
    #[serde(default)]
    pub call_id: Option<String>,
}

impl From<SendReceipt> for CallReceipt {
    fn from(receipt: SendReceipt) -> CallReceipt {
        CallReceipt {
            provider_id: receipt.provider_id,
            call_id: None,
        }
    }
}

/// A mail attachment. Bytes are transport-only: never log or write them to the ledger.
/// `Debug` exposes only the filename, MIME type and byte count.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub filename: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Attachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Attachment")
            .field("filename", &self.filename)
            .field("mime", &self.mime)
            .field("bytes", &format_args!("<{} bytes>", self.bytes.len()))
            .finish()
    }
}

/// A typed outgoing mail, with credentials supplied separately. The caller persists metadata
/// and the stable Message-ID before sending; attachment bytes never enter logs or the ledger.
///
/// The fields after `attachments` are read with their defaults when missing, so an intent queued
/// before they existed still sends (as it would have).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMessage {
    pub to: String,
    /// Who else gets it, each a bare address: `cc` named to every recipient, `bcc` to nobody
    /// (never in a header).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cc: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    pub message_id: String,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub attachments: Vec<Attachment>,
    /// The display name of `From` (one line, at most 80 characters); `None` sends the address
    /// alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_name: Option<String>,
    /// The commercial email's unsubscribe addresses (RFC 2369, RFC 8058); every commercial email
    /// carries them (spec 2026-10-30-leads-pool-outreach-design.md §3.14), a reply none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_unsubscribe: Option<ListUnsubscribe>,
    /// Stored mail files whose bytes the sender reads into `attachments` just before the
    /// provider call (spec §3.15): ids only, never bytes, in a stored intent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachment_files: Vec<uuid::Uuid>,
    /// A machine's message (the owner's notices): written with `Auto-Submitted: auto-generated`
    /// and `X-Auto-Response-Suppress: All`, so mail servers send no automatic answer to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_submitted: bool,
    /// The owner's notice the message is (its id), written as `X-Jeeta-Notice`: how the mailbox
    /// recognises the notice when it is polled back, whatever its `Message-ID` became.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_marker: Option<String>,
}

/// Where a recipient unsubscribes from commercial email: written as `List-Unsubscribe: <https>,
/// <mailto>` with `List-Unsubscribe-Post: List-Unsubscribe=One-Click`, so a mail client's
/// unsubscribe button posts to `https` without opening a page (RFC 8058).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListUnsubscribe {
    /// The one-click address: `https`, one line, no `<`, `>`, `,` or spaces.
    pub https: String,
    /// `mailto:{from}?subject=unsubscribe`, when the sending address can be written as one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mailto: Option<String>,
}

/// The last seen UID within one mailbox's UIDVALIDITY generation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailboxPosition {
    pub uidvalidity: u32,
    pub last_uid: u32,
}

/// Independent positions for mailbox names (INBOX and Sent). The caller persists the returned
/// cursor atomically with the inbound drafts, so a failed transaction can safely poll again.
///
/// A mailbox the cursor holds no position for (a newly connected mailbox, a Sent folder found
/// later) or whose UIDVALIDITY changed (renumbering every message) starts at its current end: the
/// poll records its position and ingests only mail that arrives afterwards, never the history
/// already in it, which would otherwise land in the reply-owed queue as if it were new.
/// `read_history` reads such a mailbox from its first message instead; it is a call-time option
/// (an explicit import, the adapter tests) that is never persisted, so no connected mailbox sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailboxCursor {
    pub mailboxes: BTreeMap<String, MailboxPosition>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_history: bool,
}

impl MailboxCursor {
    /// An empty cursor that reads every mailbox from its first message.
    pub fn reading_history() -> MailboxCursor {
        MailboxCursor {
            read_history: true,
            ..MailboxCursor::default()
        }
    }
}

/// A post to publish: its text, the media to attach and an optional link.
///
/// Media come in one of two forms, as the provider takes them: `media_urls`, public URLs an
/// adapter hands to a provider that fetches them itself (Meta), or `media`, the files' bytes for a
/// provider that takes uploads only (X). The caller (M3) supplies the bytes, read from the asset
/// store through the egress client; an adapter never fetches a URL itself. An adapter that hands
/// URLs over ignores `media`; one that uploads refuses `media_urls` without `media`.
///
/// `media` is never serialised: a request written out carries no bytes, and one read back has
/// none (`media` empty), so the bytes are supplied again where they are needed.
///
/// `privacy` is who may see the post, by the provider's own name (TikTok's `privacy_level`:
/// `PUBLIC_TO_EVERYONE`, `MUTUAL_FOLLOW_FRIENDS`, `FOLLOWER_OF_CREATOR` or `SELF_ONLY`); `None`
/// lets the adapter post publicly. An adapter that cannot honour it refuses the post rather than
/// posting to another audience; one without such a setting ignores it.
///
/// `tiktok` is what a human chose on the TikTok posting screen (`jt_studio::TiktokPost`): the
/// caption (then `text`, with no `link`), the privacy (then also `privacy`), the interactions and
/// the commercial content disclosure. The TikTok adapter posts nothing without it and never
/// picks a privacy itself; every other adapter ignores it.
///
/// `format` is the planned post's (`jt_studio::PostFormat`, spec 2026-11-03 D20), `None` for a
/// slot of the weekly quotas. Instagram publishes a `story` as a `STORIES` container (one medium,
/// no caption) and refuses a story it cannot post as one; every other format, and every other
/// adapter, goes by the media as before.
///
/// `media_mimes` is the type of each of `media_urls`, in order (`image/jpeg`, `video/mp4`), as
/// the file store or the hosted asset names it: an adapter that hands URLs to a provider tells an
/// image from a video by it, never by the URL (a Studio file's signed URL names no file type).
/// Empty when unknown (a request built by hand): the adapter then reads the URL's ending.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishRequest {
    pub text: String,
    pub media_urls: Vec<Url>,
    pub link: Option<Url>,
    /// The files to upload, in the order they are attached. Never serialised.
    #[serde(skip)]
    pub media: Vec<MediaUpload>,
    /// Who may see the post (see above); `None`: public.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<String>,
    /// The TikTok posting screen's choice (see above).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiktok: Option<TiktokPost>,
    /// The planned post's format, when the slot carries one (see above).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<PostFormat>,
    /// The type of each of `media_urls`, in order (see above).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_mimes: Vec<String>,
    /// Whether a material of the post was made by AI (`Origin::AiGenerated`): an adapter whose
    /// provider takes an AI-generated label sets it (TikTok's `is_aigc`); the others ignore it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ai_generated: bool,
    /// What each of the media shows, in words, in their order (`""` where nobody wrote it): an
    /// adapter whose provider takes an alternative text sends it, for people who cannot see the
    /// picture; the others ignore it. Empty when none has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alt_texts: Vec<String>,
    /// What an adapter adds where its provider takes it, and never fails the post for.
    #[serde(default, skip_serializing_if = "PublishExtras::is_empty")]
    pub extras: PublishExtras,
    /// What a reel shows before it plays and in the profile's grid; the platform picks a frame
    /// itself when absent. An adapter whose provider takes none ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<ReelCover>,
    /// The reel is tried on people who do not follow the account first, and shown to its
    /// followers once it does well (Instagram's trial reel); only an Instagram reel carries it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trial: bool,
}

/// Who and where a post names, beside its text. A provider that refuses one of them (an account
/// that cannot be tagged, a Page without an address) gets the post without any.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishExtras {
    /// The usernames tagged on it.
    pub tagged: Vec<String>,
    /// The usernames invited to share it as theirs too.
    pub collaborators: Vec<String>,
    /// The Facebook Page of the place it is from: the business's own.
    pub place: Option<String>,
}

impl PublishExtras {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A reel's cover: a picture of its own, or a moment of the video.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReelCover {
    Picture(Url),
    /// Milliseconds from the video's start.
    At(u32),
}

impl PublishRequest {
    /// The alternative text of medium `index`, when it has one.
    pub fn alt_text(&self, index: usize) -> Option<&str> {
        self.alt_texts
            .get(index)
            .map(String::as_str)
            .filter(|text| !text.is_empty())
    }
}

// Shared pure transport records; existing Publisher and FileStore signatures are unchanged.
pub use jt_studio::{
    MediaUpload, PostFormat, PublishReceipt, TiktokCreator, TiktokMedia, TiktokPost,
    TiktokPostFlags, TiktokPostMode, TiktokPostRefusal,
};

/// One post's counters, by the provider's metric name (e.g. `"impressions"`, `"likes"`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostMetrics {
    pub metrics: BTreeMap<String, i64>,
}

/// What a story's counters read as, while its platform still gives them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoryMetrics {
    /// Its counters, by the provider's metric name; how it was left and moved through under
    /// `taps_forward`, `taps_back`, `exits` and `swipes_forward`.
    Counted(PostMetrics),
    /// Too few people saw it for the platform to give counters (Instagram asks for five).
    TooFewViewers,
}

/// An account's counters, by the provider's metric name (e.g. `"followers"`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountMetrics {
    pub metrics: BTreeMap<String, i64>,
}

/// One of an account's recent public posts, as its provider lists them
/// ([`InsightsReader::recent_posts`]): its id, title, cover image and page (browser URLs, never
/// fetched), when it was posted, and its counters by the provider's metric name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentPost {
    pub id: String,
    pub title: Option<String>,
    pub cover_image_url: Option<Url>,
    pub share_url: Option<Url>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub created_at: Option<OffsetDateTime>,
    pub metrics: BTreeMap<String, i64>,
}

/// What one of an account's own posts is, as its platform published it ([`OwnPost::kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnPostKind {
    Image,
    Carousel,
    Video,
    Reel,
}

/// One of an account's own posts as its platform shows it, whoever posted it and whenever,
/// before the account was connected included ([`InsightsReader::own_posts`]). Read on demand,
/// never stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnPost {
    /// The platform's id of the post.
    pub id: String,
    /// Its public page (a browser URL, never fetched).
    pub permalink: Option<Url>,
    pub kind: OwnPostKind,
    /// Its caption as published; `None` when it has none.
    pub caption: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub published_at: Option<OffsetDateTime>,
    /// How many images or videos a carousel holds; `None` for another kind.
    pub items: Option<u32>,
    /// Its counters under the port's names ([`OWN_POST_METRICS`]); a counter the platform did
    /// not give is absent, never zero.
    pub metrics: BTreeMap<String, i64>,
}

/// The counters an [`OwnPost`] may carry, by the port's own names: `likes`, `comments`, `reach`,
/// `saves`, `shares` and `views` (plays of a video).
pub const OWN_POST_METRICS: &[&str] = &["likes", "comments", "reach", "saves", "shares", "views"];

/// Why a counter of [`OWN_POST_METRICS`] is missing from a whole page of own posts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unavailable {
    /// The grant lacks the permission that reads it (a reconnection asks for it).
    PermissionNotGranted,
    /// The platform gives no such counter for these posts (or refused the read of it).
    NotGiven,
}

/// What [`InsightsReader::own_posts`] asks for: at most `limit` posts (the provider may give
/// fewer), after `cursor` (a page's [`OwnPostsPage::next_cursor`], opaque), and whether the
/// counters that need the insights permission are asked for at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnPostsQuery {
    pub limit: u32,
    pub cursor: Option<String>,
    pub insights: bool,
}

/// One page of an account's own posts, newest first: the posts, the cursor of the next page
/// (`None` on the last), and each counter of [`OWN_POST_METRICS`] the page carries for no post,
/// with why.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnPostsPage {
    pub posts: Vec<OwnPost>,
    pub next_cursor: Option<String>,
    pub unavailable: BTreeMap<String, Unavailable>,
}

/// The counters an [`OwnPostDeep`]'s post may carry, by the port's own names: those of
/// [`OWN_POST_METRICS`], and `reposts`, `interactions` (likes, saves, comments and shares
/// together), `follows` and `profile_visits` (what the post brought the account),
/// `avg_watch_ms` and `total_watch_ms` (a video's average and whole play time, in
/// milliseconds) and `skip_rate_bp` (the share of a video's views skipped in its first three
/// seconds, in hundredths of a percent).
pub const OWN_POST_DEEP_METRICS: &[&str] = &[
    "likes",
    "comments",
    "reach",
    "saves",
    "shares",
    "views",
    "reposts",
    "interactions",
    "follows",
    "profile_visits",
    "avg_watch_ms",
    "total_watch_ms",
    "skip_rate_bp",
];

/// One of an account's own posts in depth ([`InsightsReader::own_post`]): the post with every
/// counter its platform gives for its kind, each counter of [`OWN_POST_DEEP_METRICS`] it lacks
/// with why, and for a video where its file is now and what its first bytes are. Read on
/// demand, never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnPostDeep {
    /// The post; its `metrics` under the names of [`OWN_POST_DEEP_METRICS`].
    pub post: OwnPost,
    pub unavailable: BTreeMap<String, Unavailable>,
    /// A video's length as its platform states it, in milliseconds.
    pub duration_ms: Option<u64>,
    /// A video's file at the platform now: an address that expires, never kept.
    pub video_url: Option<Url>,
    /// The first bytes of the video's file (enough for a length to be read from them), when
    /// the platform states no length; empty otherwise.
    pub video_head: Vec<u8>,
}

/// What [`InsightsReader::own_post`] found: the post, or that it is not the connected
/// account's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnPostRead {
    Post(Box<OwnPostDeep>),
    NotTheAccounts(OwnershipCheck),
}

/// One share of an audience ([`AudienceCut::rows`]): its key as the platform names it (an age
/// band, a gender letter, a city, a country code, an hour of the day) and how many people.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudienceRow {
    pub key: String,
    pub people: i64,
}

/// One way an audience is cut: by `age`, `gender`, `city`, `country` or, for the hours the
/// followers are online, `hour`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudienceCut {
    pub by: String,
    pub rows: Vec<AudienceRow>,
}

/// Who an account's audience is ([`InsightsReader::audience`]): its followers and the people
/// who engaged with it lately, each cut by age, gender, city and country, the hours its
/// followers are online, and how many followed and unfollowed. A cut the platform did not
/// give is absent and named in `unavailable`. Read on demand, never stored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountAudience {
    pub followers: Vec<AudienceCut>,
    pub engaged: Vec<AudienceCut>,
    pub online_hours: Vec<AudienceRow>,
    /// Over the last 30 days: people who followed, and who unfollowed.
    pub follows: Option<i64>,
    pub unfollows: Option<i64>,
    /// `followers`, `engaged`, `online_hours`, `follows`: each one missing, and why.
    pub unavailable: BTreeMap<String, Unavailable>,
}

/// An ad set and its budget, in the ad account's currency's minor units.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdSet {
    pub id: String,
    pub name: String,
    /// The provider's status, e.g. `"ACTIVE"` or `"PAUSED"`.
    pub status: String,
    pub campaign_id: Option<String>,
    pub daily_budget_minor: Option<i64>,
    pub lifetime_budget_minor: Option<i64>,
}

/// One campaign's results on one day, spend in the ad account's currency's minor units.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdInsights {
    pub campaign_id: String,
    pub campaign_name: Option<String>,
    pub date: Date,
    pub spend_minor: i64,
    pub impressions: i64,
    pub clicks: i64,
}

/// Account metadata used to interpret provider money and daily reporting buckets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdAccountContext {
    pub account_id: String,
    pub currency: String,
    pub minor_unit_exponent: u8,
    pub timezone: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdStatus {
    Paused,
    Active,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdSetInsights {
    pub account_id: String,
    pub adset_id: String,
    pub campaign_id: Option<String>,
    pub date: Date,
    pub spend_minor: Option<i64>,
    pub impressions: Option<i64>,
    pub clicks: Option<i64>,
}

/// A lead-gen form submission: where it came from and the answers, by field name (a field may
/// carry several values).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadGenRecord {
    pub leadgen_id: String,
    pub form_id: Option<String>,
    pub ad_id: Option<String>,
    pub campaign_id: Option<String>,
    pub campaign_name: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub created_time: Option<OffsetDateTime>,
    pub fields: BTreeMap<String, Vec<String>>,
}

/// One consent change for the consent registry (İYS): who, through which channel (the
/// registry's type: `"MESAJ"`, `"ARAMA"` or `"EPOSTA"`), granted or withdrawn, from which source
/// (the registry's source code, e.g. `"HS_WEB"`), and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentRow {
    /// A phone number in international form or an email address.
    pub recipient: String,
    pub channel: String,
    pub granted: bool,
    pub source: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// Where a message sent earlier stands, as a provider's delivery report says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    /// It reached the recipient's handset (final).
    Delivered,
    /// It will not be delivered (final): refused, expired, a wrong number, no consent.
    Failed,
    /// Not final yet: ask again later.
    Pending,
    /// A status the adapter does not know, by the provider's code; not final.
    Unknown(String),
}

/// One job's delivery report: the job (the provider id of a [`SendReceipt`]), its recipient,
/// where it stands, when that happened when the provider says, and the provider's own status
/// code (each adapter documents its form).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryStatus {
    pub job_id: String,
    pub recipient: String,
    pub status: DeliveryState,
    #[serde(with = "time::serde::rfc3339::option")]
    pub at: Option<OffsetDateTime>,
    pub raw_code: String,
}

/// An inbound event as a provider gives it (an item of a webhook body, a polled message), before
/// it is routed to a workspace and stored as a [`jt_connector::InboundEvent`].
#[derive(Clone, Debug, PartialEq)]
pub struct InboundEventDraft {
    /// The provider's id of the event, unique per provider within a workspace: the dedupe key.
    /// A webhook delivery and a poll that find the same event give it the same id.
    pub external_id: String,
    pub kind: EventKind,
    /// The provider's item, under a key naming its family (each adapter documents its own).
    pub payload: Value,
    /// When it happened, by the provider's clock, when the item says.
    pub occurred_at: Option<OffsetDateTime>,
}

/// One attachment of a polled email (spec 2026-10-30-leads-pool-outreach-design.md §3.15): its
/// name and declared type, as the draft's payload lists them, and its bytes. Transport only: never
/// logged, stored in an event or written to the ledger. `Debug` shows the type and the byte count
/// only (a customer's file name is theirs).
#[derive(Clone, PartialEq, Eq)]
pub struct InboundAttachment {
    pub filename: String,
    pub declared_mime: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for InboundAttachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InboundAttachment")
            .field("declared_mime", &self.declared_mime)
            .field("bytes", &format_args!("<{} bytes>", self.bytes.len()))
            .finish_non_exhaustive()
    }
}

/// An email a mailbox poll found: its event draft and, for an email of the inbox (not the sent
/// folder, not a delivery or complaint report), its attachments' bytes, in the order the draft's
/// payload lists them under `attachments`. The bytes never go into the draft.
#[derive(Clone, Debug, PartialEq)]
pub struct PolledMail {
    pub draft: InboundEventDraft,
    pub attachments: Vec<InboundAttachment>,
}

impl From<InboundEventDraft> for PolledMail {
    /// A polled email without attachments' bytes.
    fn from(draft: InboundEventDraft) -> Self {
        PolledMail {
            draft,
            attachments: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Public items: comments
// ---------------------------------------------------------------------------------------------

/// One comment as every adapter writes it into an inbound event of kind `Comment` (spec
/// 2026-10-30-inbox-comments-marketplace-design.md §6.3): the payload is
/// `{"public": <envelope>, "provider_item": <the provider's item as sent>}`
/// ([`PublicEnvelope::into_payload`]), and the inbox's one provider-agnostic intake reads it back
/// ([`PublicEnvelope::from_payload`]). Provider knowledge stays in the adapters.
///
/// Read tolerantly: an unknown field is ignored and an optional part left out reads as absent;
/// the identity fields (`kind`, `account_id`, `external_id`, `root_external_id`, `status`,
/// `author`, `text`, `created_at`) are required, and an external id must be 1 to
/// [`jt_inbox::public::MAX_EXTERNAL_ID_CHARS`] characters, not blank.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicEnvelope {
    /// What it is.
    pub kind: PublicKind,
    /// The capability's external id: the Instagram account, the Page.
    pub account_id: String,
    /// The provider's comment id: the reply target.
    pub external_id: String,
    /// The comment it answers; `None` at the top level.
    #[serde(default)]
    pub parent_external_id: Option<String>,
    /// The thread's top-level comment: itself at the top level.
    pub root_external_id: String,
    /// What the provider says of it now.
    pub status: EnvelopeStatus,
    /// Who wrote it.
    pub author: EnvelopeAuthor,
    /// What it says (personal data: never logged).
    pub text: String,
    /// When the provider says it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// The provider's answer deadline, when it gives one.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub deadline: Option<OffsetDateTime>,
    /// Whether it is a live video's comment.
    #[serde(default)]
    pub live: bool,
    /// The post it is about, as much as the provider's item tells.
    #[serde(default)]
    pub subject: Option<EnvelopeSubject>,
    /// The answer the provider shows, when it shows one (ours or another's).
    #[serde(default)]
    pub answer: Option<EnvelopeAnswer>,
    /// The provider's refusal of an answer, when it refused one.
    #[serde(default)]
    pub rejection: Option<EnvelopeRejection>,
}

impl PublicEnvelope {
    /// The inbound event payload: `{"public": <self>, "provider_item": provider_item}`.
    pub fn into_payload(self, provider_item: Value) -> Value {
        let mut payload = serde_json::Map::new();
        payload.insert(
            "public".to_owned(),
            serde_json::to_value(self).unwrap_or(Value::Null),
        );
        payload.insert("provider_item".to_owned(), provider_item);
        Value::Object(payload)
    }

    /// The envelope of an inbound event payload, `None` when it holds none or one without its
    /// identity fields (see the type's docs).
    pub fn from_payload(payload: &Value) -> Option<PublicEnvelope> {
        let envelope: PublicEnvelope =
            serde_json::from_value(payload.get("public")?.clone()).ok()?;
        let id_ok = |id: &str| {
            !id.trim().is_empty() && id.chars().count() <= jt_inbox::public::MAX_EXTERNAL_ID_CHARS
        };
        let ok = id_ok(&envelope.account_id)
            && id_ok(&envelope.external_id)
            && id_ok(&envelope.root_external_id)
            && envelope.parent_external_id.as_deref().is_none_or(id_ok);
        ok.then_some(envelope)
    }
}

/// What a provider says of a public item now. Each new provider state is a new inbound event
/// (its own external id), a replayed one a duplicate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvelopeStatus {
    /// Written, waiting for an answer.
    Open,
    /// Edited by its author (a new revision of its text).
    Edited,
    /// Removed by its author or the platform.
    Removed,
    /// Answered: the envelope's `answer` is the text the provider shows.
    Answered,
    /// An answer is in the platform's review.
    Pending,
    /// The platform refused the answer: the envelope's `rejection` says why.
    Rejected,
    /// Its answer deadline passed, as the provider says.
    Expired,
}

/// Who wrote a public item: the provider's id and display name of the author, when it gives
/// them, and whether it is the account itself (our own comment).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvelopeAuthor {
    /// The provider's id of the author; `None` when it gives none (a one-off person then).
    #[serde(default)]
    pub id: Option<String>,
    /// The name the provider shows, when it may be shown (personal data: never logged).
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the author is the account itself.
    #[serde(default)]
    pub is_self: bool,
}

/// The post a public item is about, as the provider's item tells it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvelopeSubject {
    /// What it is.
    pub kind: SubjectKind,
    /// The provider's post (media) id.
    pub external_id: String,
    /// A caption excerpt; empty when the item does not tell.
    #[serde(default)]
    pub title: String,
    /// Its permalink.
    #[serde(default)]
    pub url: Option<String>,
    /// A thumbnail on the provider's CDN.
    #[serde(default)]
    pub image_url: Option<String>,
    /// Further provider facts (media product type, ...).
    #[serde(default)]
    pub facts: Value,
}

/// The answer a provider shows for a public item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvelopeAnswer {
    /// Its text.
    pub text: String,
    /// When it was given, when the provider says.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub at: Option<OffsetDateTime>,
}

/// A provider's refusal of an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvelopeRejection {
    /// The provider's reason, as it gives it.
    pub reason: String,
    /// When it refused, when the provider says.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub at: Option<OffsetDateTime>,
}

/// What a reply or a moderation call on a public item addresses: the item's kind and external
/// id, its parent's, and its subject's when known. Stored in an outbox intent
/// (`intent.public.target`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicTarget {
    pub kind: PublicKind,
    pub external_id: String,
    #[serde(default)]
    pub parent_external_id: Option<String>,
    #[serde(default)]
    pub subject_external_id: Option<String>,
}

/// A private reply's receipt: the provider's id of the message sent, and the recipient's
/// messaging id when the provider tells it (VERIFY V-M5), which links the commenter to their
/// direct-message identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateReceipt {
    pub provider_id: String,
    #[serde(default)]
    pub recipient_id: Option<String>,
}

/// A moderation call on a public item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ModerationAction {
    /// Hides a comment (reversible).
    Hide,
    /// Shows a hidden comment again.
    Unhide,
    /// Deletes a comment.
    Delete,
}

/// What a provider tells of a post when asked ([`PublicSurface::subject`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubjectFacts {
    pub kind: SubjectKind,
    /// A caption excerpt.
    pub title: String,
    pub url: Option<String>,
    pub image_url: Option<String>,
    /// Further provider facts, an object.
    pub facts: Value,
}

/// Something an OAuth-connected account can reach and the owner may connect as a capability: a
/// Facebook Page, an Instagram account, an ad account, a WhatsApp number, an X account.
///
/// `credential` is what the capability will be reached with, so an asset is never returned,
/// logged or written to the ledger: it is neither `Serialize` nor `Deserialize`, and its `Debug`
/// prints the credential as `***`. What may be shown or stored in the clear is
/// [`Asset::public_facts`]; a use case that seals assets with their pending flow does so through
/// a sealing form of its own. `public` holds the non-secret facts to show and to store in
/// `connector_public`.
///
/// ```compile_fail
/// fn shown<T: serde::Serialize>(_: &T) {}
/// fn refused(asset: &jt_app::ports::connectors::Asset) {
///     shown(asset); // an asset carries a live credential: it cannot be serialised
/// }
/// ```
///
/// ```compile_fail
/// fn read<T: serde::de::DeserializeOwned>() {}
/// read::<jt_app::ports::connectors::Asset>(); // nor read back from text
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Asset {
    /// The capability kind it becomes, e.g. `"facebook_page"`.
    pub kind_key: String,
    /// The provider's id of it (a page id, an ad account id, a phone number id).
    pub external_id: String,
    pub name: String,
    pub credential: Credential,
    pub public: Value,
}

impl Asset {
    /// What may be shown of the asset: everything but its credential.
    pub fn public_facts(&self) -> AssetPublic {
        AssetPublic {
            kind_key: self.kind_key.clone(),
            external_id: self.external_id.clone(),
            name: self.name.clone(),
            public: self.public.clone(),
        }
    }
}

impl fmt::Debug for Asset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asset")
            .field("kind_key", &self.kind_key)
            .field("external_id", &self.external_id)
            .field("name", &self.name)
            .field("credential", &Masked)
            .field("public", &self.public)
            .finish()
    }
}

/// The public facts of an [`Asset`]: what the owner chooses from and what may be stored in the
/// clear (`oauth_pending.assets_public`, `connector_public`). Never a credential.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetPublic {
    pub kind_key: String,
    pub external_id: String,
    pub name: String,
    pub public: Value,
}

// ---------------------------------------------------------------------------------------------
// Adapters
// ---------------------------------------------------------------------------------------------

/// A provider adapter: what every provider supports, whatever it is used for. The credential is
/// the opened sealed one of a capability; `public` is the capability's `connector_public` as the
/// use cases hand it to adapters: with `workspace_id` (the capability's workspace),
/// `kind_key` (the capability's kind) and, when the capability
/// holds one, `external_id` (its account) set from the capability itself, whatever the stored
/// fields say (these authoritative values are supplied at call time). The kind tells an adapter serving
/// several kinds which call to make (a Meta Page token reaches a page, its Messenger inbox and its
/// Instagram account).
#[async_trait]
pub trait Connector: Send + Sync {
    fn provider(&self) -> Provider;
    /// The hosts the adapter reaches (`host` or `host:port`), as the egress allowlist's fixed
    /// tier names them for its provider. A capability connected through it names them in
    /// `connector_public.hosts`, and the workspace's tenant tier is given them.
    fn hosts(&self) -> &'static [&'static str];
    /// A cheap authenticated call that says whether the capability can be reached. Never fails:
    /// a failure is a [`ProbeResult`] with `ok == false` and its error.
    ///
    /// **The account contract.** A success MUST name, as a string in `facts.account_id`, the
    /// identity the credential itself authenticates as, as the provider reports it for the
    /// credential (Meta: the page id of a Page token, the Instagram user id of an Instagram token,
    /// the WhatsApp phone number id of a WhatsApp Cloud token, the user id of a user token, each
    /// from the credential's own identity such as Graph `/me`; X: the user id; NetGSM: the SMS
    /// sender name (`msgheader`) or the PBX user name). Never an id taken from the request or from
    /// `public`: a provider that echoes the id it was asked about would let any credential pass
    /// for any account. (An account that is not the credential's own identity, such as a Meta ad
    /// account or a WhatsApp number reached with a user or system token, is named as the provider
    /// reports it for a node it serves only to a credential with access to it; the adapter says
    /// which.) The use cases compare it verbatim with the capability's external id; a
    /// success that names no account, or names it otherwise than as a string, never verifies the
    /// capability. Other facts are optional, non-secret, and screened before they are shown.
    async fn probe(&self, cred: &Credential, public: &Value) -> ProbeResult;
    /// A fresh credential when this one can and should be renewed (an expiring or rotating
    /// token), `None` when it needs no renewal.
    async fn refresh(&self, cred: &Credential) -> Result<Option<Credential>, ConnectorError>;
    /// The provider-side steps of a new connection, run once a credential has been sealed for a
    /// capability (an OAuth asset confirmed, credentials entered by hand) and before it is
    /// probed: subscribing a Facebook Page to the platform app's webhooks, registering a
    /// WhatsApp number. `public` is as [`Connector::probe`] gets it.
    ///
    /// Returns non-secret facts to keep in the capability's `connector_public` (an object, whose
    /// keys are merged in, but never over a connector-owned key such as `health` or `access`, nor
    /// over `hosts`, `name` or `external_id`, and screened like a probe's facts), or `Value::Null`
    /// for none. Best effort: a failure never undoes the connection, it is recorded in
    /// `connector_public.health.on_connected_error`. The default does nothing.
    async fn on_connected(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Value, ConnectorError> {
        let _ = (cred, public);
        Ok(Value::Null)
    }
    /// Gives back, at the provider, the access `cred` grants the platform's app, once its
    /// capability is retired (TikTok's token revocation: the app then leaves the account's
    /// authorized apps). Best effort: the retirement, and the credential's erasure, never wait on
    /// it. The default does nothing (a provider that offers no revocation, or one this system does
    /// not call).
    async fn revoke(&self, cred: &Credential) -> Result<(), ConnectorError> {
        let _ = cred;
        Ok(())
    }
    /// Ends the webhook subscription the account of `public` holds through `cred`, the credential
    /// a sign-in of another class replaced: called once the new credential's subscription is
    /// confirmed and nothing connected holds the old one any more, so that a message is not
    /// delivered through both. Best effort. The default does nothing.
    async fn unsubscribe(&self, cred: &Credential, public: &Value) -> Result<(), ConnectorError> {
        let _ = (cred, public);
        Ok(())
    }
}

/// The provider's commercial-consent filter an SMS goes out under (NetGSM's `iysfilter`, the
/// İYS check of the recipient).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmsConsentFilter {
    /// An informational reply: no filter.
    None,
    /// A commercial message to an individual: only with their İYS consent.
    Individual,
    /// A commercial message to a business (a merchant, `tacir`), sent on the business-recipient
    /// basis: İYS's merchant filter.
    Business,
}

/// Sends SMS.
#[async_trait]
pub trait SmsSender: Send + Sync {
    /// Sends `text` to `to` (a phone number), with the caller's `reference` for correlating
    /// delivery reports when given, under the provider's consent `filter` (NetGSM İYS):
    /// informational replies pass [`SmsConsentFilter::None`].
    async fn send(
        &self,
        cred: &Credential,
        to: &str,
        text: &str,
        reference: Option<&str>,
        filter: SmsConsentFilter,
    ) -> Result<SendReceipt, ConnectorError>;
}

/// Where a post stands at the provider once [`Publisher::publish`] returned its receipt, for a
/// provider that publishes in the background (TikTok processes a video after accepting it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublishResolution {
    /// The post is live: its own receipt, whose id may differ from the one `publish` returned
    /// (TikTok's publish id becomes the post's id).
    Published(PublishReceipt),
    /// The post is live but the provider names no public id for it yet: TikTok names one only
    /// once the post is public and passed its moderation, so a post everyone may see can read
    /// complete before it has one, and one fewer may see never does. The receipt is the post as
    /// known now (TikTok's publish id, no URL): the publication settles as it unless a public id
    /// may still come (see `usecases::social::publish::PUBLIC_ID_WAIT`).
    AwaitingPublicId(PublishReceipt),
    /// Not settled yet: ask again later.
    Pending,
    /// The provider gave up on it, for this reason.
    Failed(ConnectorError),
}

/// Publishes posts.
#[async_trait]
pub trait Publisher: Send + Sync {
    async fn publish(
        &self,
        cred: &Credential,
        public: &Value,
        request: &PublishRequest,
    ) -> Result<PublishReceipt, ConnectorError>;
    /// Whether a `Transient` answer of [`Self::publish`] promises that nothing was posted, so that
    /// the post may be sent again. `false`, the default: a server error the provider answered may
    /// have come after it took the post, and its outcome is then unknown.
    fn passing_failure_posted_nothing(&self) -> bool {
        false
    }
    /// Writes `text` as the account's own first comment under its post `external_id`. `Err` when
    /// the provider has no such call (the default) or refuses it: the post stands without it.
    async fn first_comment(
        &self,
        cred: &Credential,
        public: &Value,
        external_id: &str,
        text: &str,
    ) -> Result<(), ConnectorError> {
        let _ = (cred, public, external_id, text);
        Err(ConnectorError::permanent(
            "commenting under an own post is unsupported",
        ))
    }
    /// Whether the post `external_id` (a receipt's id) is on the provider, read back by its id
    /// alone (Meta: `GET /{id}?fields=id`): how an observed attempt whose post has no counters to
    /// read (an Instagram story) is confirmed. `Err` when it cannot be read, is another post, or
    /// the provider has no such read (the default). A read: it never publishes anything.
    async fn read_back(
        &self,
        cred: &Credential,
        public: &Value,
        external_id: &str,
    ) -> Result<(), ConnectorError> {
        let _ = (cred, public, external_id);
        Err(ConnectorError::permanent(
            "reading a post back is unsupported",
        ))
    }
    /// Where the post `receipt` names stands at the provider (`public` as [`Connector::probe`]
    /// gets it). `None`, the default, for a provider whose `publish` answers only once the post is
    /// live: its receipt is the post. A read: it never publishes anything.
    async fn resolve(
        &self,
        cred: &Credential,
        public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<Option<PublishResolution>, ConnectorError> {
        let _ = (cred, public, receipt);
        Ok(None)
    }
    /// Whether this provider's own scheduler can hold `request` for the capability `public`
    /// describes (design 2026-11-10 §7.3): the shortest and the longest time ahead it takes it,
    /// or `None`, the default, when it cannot (Jeeta then sends the post itself at its time). It
    /// reads nothing and sends nothing. Asked twice: first with a request that carries the
    /// post's format alone (can this account's platform hold such a post at all?), before
    /// anything is prepared, then with the request as it would be sent.
    fn schedule_window(
        &self,
        public: &Value,
        request: &PublishRequest,
    ) -> Option<(time::Duration, time::Duration)> {
        let _ = (public, request);
        None
    }
    /// Leaves `request` with the provider to go out at `at`, by the provider's own scheduler. Its
    /// receipt names the scheduled post: [`Self::scheduled`] and [`Self::withdraw`] take it.
    /// Only for a post [`Self::schedule_window`] accepts.
    async fn schedule(
        &self,
        cred: &Credential,
        public: &Value,
        request: &PublishRequest,
        at: time::OffsetDateTime,
    ) -> Result<PublishReceipt, ConnectorError> {
        let _ = (cred, public, request, at);
        Err(ConnectorError::permanent(
            "scheduling a post at the provider is unsupported",
        ))
    }
    /// Where the post `receipt` names, left by [`Self::schedule`], stands. A read: it never
    /// publishes anything.
    async fn scheduled(
        &self,
        cred: &Credential,
        public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<Scheduled, ConnectorError> {
        let _ = (cred, public, receipt);
        Err(ConnectorError::permanent(
            "scheduling a post at the provider is unsupported",
        ))
    }
    /// Takes back the post `receipt` names, left by [`Self::schedule`], before it goes out:
    /// `true` once it is not at the provider any more and will not go out, `false` when it had
    /// already gone out (a post that is out is never deleted here). `Err` when neither is known.
    async fn withdraw(
        &self,
        cred: &Credential,
        public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<bool, ConnectorError> {
        let _ = (cred, public, receipt);
        Err(ConnectorError::permanent(
            "scheduling a post at the provider is unsupported",
        ))
    }
    /// The posts the provider's own scheduler holds for the account now, whoever left them there:
    /// how a person sees a post Jeeta does not know of (one left there by hand, or one whose
    /// hand-over answered without saying whether it was taken). `None`, the default, for a
    /// provider or an account without a scheduler to read. A read: it never publishes anything.
    async fn scheduled_list(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Option<Vec<PlatformScheduled>>, ConnectorError> {
        let _ = (cred, public);
        Ok(None)
    }
    /// What the provider says, right now, about the account a post goes to, for a provider whose
    /// posts a human makes on its posting screen (TikTok's `creator_info`, read fresh each time
    /// the screen is shown and before a choice is accepted; an account that may not post at this
    /// moment says why in [`TiktokCreator::cannot_post`] rather than failing). `None`, the
    /// default, for a provider without such a screen. A read: it never publishes anything.
    async fn creator_info(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Option<TiktokCreator>, ConnectorError> {
        let _ = (cred, public);
        Ok(None)
    }
}

/// A post a provider's own scheduler holds ([`Publisher::scheduled_list`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformScheduled {
    pub external_id: String,
    pub publish_at: time::OffsetDateTime,
    /// Its text, as the provider gives it; empty when it has none.
    pub text: String,
}

/// Where a post left with a provider's own scheduler stands ([`Publisher::scheduled`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scheduled {
    /// At the provider, waiting for its time.
    Waiting,
    /// It went out: the post's receipt.
    Published(PublishReceipt),
    /// It is not at the provider any more and will not go out.
    Gone,
}

/// Reads the counters of posts and accounts.
#[async_trait]
pub trait InsightsReader: Send + Sync {
    /// The counters of the post with the provider's id `post_id`.
    async fn post_metrics(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
    ) -> Result<PostMetrics, ConnectorError>;
    /// The counters of the account itself.
    async fn account_metrics(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<AccountMetrics, ConnectorError>;
    /// The counters of the story `post_id`, for a provider that gives them apart from a post's
    /// (Instagram, and only while the story is up). `None`, the default, for one that does not.
    async fn story_metrics(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
    ) -> Result<Option<StoryMetrics>, ConnectorError> {
        let _ = (cred, public, post_id);
        Ok(None)
    }
    /// The account's most recent public posts, newest first, at most `limit` (the provider may
    /// cap it), each with its counters, for a provider that lists them (TikTok's
    /// `/v2/video/list/`). `None`, the default, for one that does not.
    async fn recent_posts(
        &self,
        cred: &Credential,
        public: &Value,
        limit: u32,
    ) -> Result<Option<Vec<RecentPost>>, ConnectorError> {
        let _ = (cred, public, limit);
        Ok(None)
    }
    /// One page of the account's own posts as the platform published them (see [`OwnPostsPage`]),
    /// for a provider and a kind that list them. `None`, the default, for one that does not.
    async fn own_posts(
        &self,
        cred: &Credential,
        public: &Value,
        query: &OwnPostsQuery,
    ) -> Result<Option<OwnPostsPage>, ConnectorError> {
        let _ = (cred, public, query);
        Ok(None)
    }
    /// The image of the account's own post `post_id` (of a carousel, its item `index`, from 0;
    /// of a video, its cover), read now from the platform, in memory: at most `max_bytes`, else
    /// an error before more is read. A post the adapter finds is not the connected account's is
    /// [`PostImage::NotTheAccounts`], before any image is read. `Ok(None)`, the default, for a
    /// provider or a kind that gives none; `Permanent` for a post or an item that has no image.
    /// Never stored or logged.
    async fn own_post_image(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
        index: u32,
        max_bytes: usize,
    ) -> Result<Option<PostImage>, ConnectorError> {
        let _ = (cred, public, post_id, index, max_bytes);
        Ok(None)
    }
    /// The account's own post `post_id` in depth (see [`OwnPostDeep`]); `insights` says whether
    /// the counters that need the insights permission are asked for at all. A post the adapter
    /// finds is not the connected account's is [`OwnPostRead::NotTheAccounts`]. `Ok(None)`, the
    /// default, for a provider or a kind that reads none.
    async fn own_post(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
        insights: bool,
    ) -> Result<Option<OwnPostRead>, ConnectorError> {
        let _ = (cred, public, post_id, insights);
        Ok(None)
    }
    /// Who the account's audience is at `now` (see [`AccountAudience`]). `Ok(None)`, the
    /// default, for a provider or a kind that tells none.
    async fn audience(
        &self,
        cred: &Credential,
        public: &Value,
        now: OffsetDateTime,
    ) -> Result<Option<AccountAudience>, ConnectorError> {
        let _ = (cred, public, now);
        Ok(None)
    }
    /// The video of the account's own post `post_id`: where its file is and its caption.
    /// `Ok(None)` for a post that is not a video, one that is not the account's own, or a
    /// provider or kind that gives none (the default).
    async fn own_post_video(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
    ) -> Result<Option<SourceVideo>, ConnectorError> {
        let _ = (cred, public, post_id);
        Ok(None)
    }
}

/// Sends direct messages (Messenger, Instagram, WhatsApp).
#[async_trait]
pub trait MessagingSender: Send + Sync {
    /// Sends `text` to `recipient_id`, the provider's id of the person.
    async fn send_text(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        text: &str,
    ) -> Result<SendReceipt, ConnectorError>;
    /// Sends the image at `image.url` (an address of the platform's file store the provider
    /// fetches, signed for a short while) to `recipient_id`, with `caption` under it (empty for
    /// none). A channel that sends no images refuses before any call (`Permanent`), the default.
    async fn send_image(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        image: &OutboundImage,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        let _ = (cred, public, recipient_id, image, caption);
        Err(ConnectorError::permanent("this channel sends no images"))
    }
    /// Sends the file at `file.url` (an address of the platform's file store signed for this one
    /// send and this one file, which the provider fetches, `usecases::inbox::media`) to
    /// `recipient_id` as `file.kind`, with `caption` under it where the kind takes one (empty for
    /// none; the caller never gives one where it does not). A channel, a kind or a type the
    /// provider does not take is refused before any call (`Permanent`); the default refuses
    /// every file.
    async fn send_file(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        file: &OutboundFile,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        let _ = (cred, public, recipient_id, file, caption);
        Err(ConnectorError::permanent("this channel sends no files"))
    }
    /// The message templates of the capability's account, those called `name` when given. `None`,
    /// the default, for a kind that has none.
    async fn templates(
        &self,
        cred: &Credential,
        public: &Value,
        name: Option<&str>,
    ) -> Result<Option<Vec<MessageTemplate>>, ConnectorError> {
        let _ = (cred, public, name);
        Ok(None)
    }
    /// Sends `draft` for the provider's approval and answers the new template's id and status.
    /// An answer that was lost is `Unknown`: the list says whether it was taken.
    async fn create_template(
        &self,
        cred: &Credential,
        public: &Value,
        draft: &TemplateDraft,
    ) -> Result<(String, String), ConnectorError> {
        let _ = (cred, public, draft);
        Err(ConnectorError::permanent("this channel has no templates"))
    }
    /// Deletes the template `id` called `name`, in its own language only.
    async fn delete_template(
        &self,
        cred: &Credential,
        public: &Value,
        id: &str,
        name: &str,
    ) -> Result<(), ConnectorError> {
        let _ = (cred, public, id, name);
        Err(ConnectorError::permanent("this channel has no templates"))
    }
    /// Sends the approved `template` to `recipient_id`; the default refuses before any call.
    async fn send_template(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        template: &OutboundTemplate,
    ) -> Result<SendReceipt, ConnectorError> {
        let _ = (cred, public, recipient_id, template);
        Err(ConnectorError::permanent("this channel has no templates"))
    }
    /// The name the provider shows for `sender_id`, the provider's id of a person who wrote to
    /// the capability (`public` as [`Connector::probe`] gets it); `None` when it tells none.
    /// Best-effort: the inbox only asks for a person it has no name for, and goes on without one.
    async fn sender_name(
        &self,
        cred: &Credential,
        public: &Value,
        sender_id: &str,
    ) -> Result<Option<String>, ConnectorError> {
        let _ = (cred, public, sender_id);
        Ok(None)
    }
    /// Asks the provider to share, once, what the WhatsApp Business app behind the capability
    /// holds (`sync`): its contacts or its chat history, which then arrive by webhook. The
    /// receipt's `provider_id` is the provider's request id. A provider takes each request once
    /// per onboarding: a request whose answer was lost is `Unknown` and must not be asked again
    /// blindly. `None`, the default, for a provider or a capability without such an app.
    async fn request_app_sync(
        &self,
        cred: &Credential,
        public: &Value,
        sync: AppSync,
    ) -> Result<Option<SendReceipt>, ConnectorError> {
        let _ = (cred, public, sync);
        Ok(None)
    }
    /// The media file the provider's id `media_id` names, one a person sent to the capability
    /// (`public` as [`Connector::probe`] gets it), read in memory: at most `max_bytes`, else an
    /// error before more is read. `None`, the default, for a provider or a kind that gives none.
    /// What comes back is never stored, logged or quoted in an error.
    async fn fetch_media(
        &self,
        cred: &Credential,
        public: &Value,
        media_id: &str,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        let _ = (cred, public, media_id, max_bytes);
        Ok(None)
    }
    /// The file a provider's webhook named only by an address (`file`: an Instagram or Messenger
    /// attachment), one a person sent to the capability or the business sent from its phone
    /// (`public` as [`Connector::probe`] gets it), read in memory: at most `max_bytes`, else an
    /// error before more is read. The adapter follows the address only when it is on one of the
    /// provider's media hosts, and sends it no credential; once the address no longer serves the
    /// file, it may ask the provider for the message again (with the capability's credential, on
    /// the provider's own API) for a fresh one. A file no address serves is `Permanent`. `None`,
    /// the default, for a provider or a kind that gives none. What comes back, and the address,
    /// are never stored, logged or quoted in an error.
    async fn fetch_webhook_media(
        &self,
        cred: &Credential,
        public: &Value,
        file: &WebhookMedia,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        let _ = (cred, public, file, max_bytes);
        Ok(None)
    }
    /// The story a provider's webhook named by `url` (an Instagram story mention's
    /// `attachments[].payload.url`, a story reply's `reply_to.story.url`) on the capability
    /// (`public` as [`Connector::probe`] gets it), read in memory for one person to look at: at
    /// most `max_bytes`, else an error before more is read. The adapter follows the address only
    /// when it is on one of the provider's media hosts, sends it no credential, follows no
    /// redirect and never asks the provider for a fresh one: a story the address no longer
    /// serves (deleted, or past its day) is `Permanent`. `None`, the default, for a provider or a
    /// kind without stories. What comes back, and the address, are never stored, cached, logged
    /// or quoted in an error.
    async fn fetch_story(
        &self,
        public: &Value,
        url: &str,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        let _ = (public, url, max_bytes);
        Ok(None)
    }
    /// The story `url` names, read as [`MessagingSender::fetch_story`] reads it (on the provider's
    /// media hosts only, with no credential, no redirect and no fresh address), in memory for the
    /// automatic replies' model, and only when it is an image of at most `max_bytes`: a video is
    /// told as one by its response's type before any of its bytes is read, and a larger file as
    /// too large as soon as that is known, no more of it read. `Permanent` once the address no
    /// longer serves it. `None` for a provider or a kind without stories. The default reads it
    /// whole ([`MessagingSender::fetch_story`]) and tells it after.
    async fn fetch_story_image(
        &self,
        public: &Value,
        url: &str,
        max_bytes: usize,
    ) -> Result<Option<StoryImage>, ConnectorError> {
        Ok(self
            .fetch_story(public, url, max_bytes)
            .await?
            .map(|media| {
                if media.mime.starts_with("video/") {
                    StoryImage::Video
                } else if media.data.len() > max_bytes {
                    StoryImage::TooLarge
                } else {
                    StoryImage::Image(media)
                }
            }))
    }
    /// Sends `file` to `recipient_id` by handing the provider its bytes (read from the file store
    /// for this send, never stored apart): the channels whose provider takes an upload rather
    /// than an address it fetches (TikTok's Business Messaging API: the image is uploaded first,
    /// then sent by the media id the upload answers). A file the provider would refuse (its kind,
    /// its type, its size, a conversation that takes none) is refused before anything is sent
    /// (`Permanent`); the default refuses every upload.
    async fn send_upload(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        file: &OutboundUpload,
    ) -> Result<SendReceipt, ConnectorError> {
        let _ = (cred, public, recipient_id, file);
        Err(ConnectorError::permanent(
            "this channel takes no uploaded files",
        ))
    }
    /// The file a message of a conversation names by the provider's media id (`file`: TikTok's
    /// conversation, message and media ids, which its download call takes together), one a
    /// person sent to the capability or the business sent (`public` as [`Connector::probe`] gets
    /// it), read in memory: at most `max_bytes`, else an error before more is read. `None`, the
    /// default, for a provider or a kind that gives none. What comes back is never stored,
    /// logged or quoted in an error.
    async fn fetch_conversation_media(
        &self,
        cred: &Credential,
        public: &Value,
        file: &ConversationMedia,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        let _ = (cred, public, file, max_bytes);
        Ok(None)
    }
}

/// Reads a chat channel's conversations back from its provider, for a channel whose webhooks are
/// only a hint that something changed (TikTok's Business Messaging API: a delivery names the
/// conversation, and its messages are read with the account's own token, never taken from the
/// delivery).
#[async_trait]
pub trait ChatReader: Send + Sync {
    /// The most recent messages of conversation `conversation_id` of the capability (`public` as
    /// [`Connector::probe`] gets it), each an inbound event draft (a customer's
    /// [`jt_connector::EventKind::Message`], the account's own
    /// [`jt_connector::EventKind::MessageEcho`]) keyed by the provider's message id, told apart
    /// by the account's own id; a message of neither side, or of another conversation, is left
    /// out and counted ([`ChatRead::foreign`]).
    async fn read_conversation(
        &self,
        cred: &Credential,
        public: &Value,
        conversation_id: &str,
    ) -> Result<ChatRead, ConnectorError>;
    /// The capability's conversations the provider lists as active at or after `since`, newest
    /// first, at most `limit`. A list the provider keeps apart that fails (TikTok's two
    /// conversation types) leaves the other's conversations listed; all of them failing is the
    /// error.
    async fn recent_conversations(
        &self,
        cred: &Credential,
        public: &Value,
        since: OffsetDateTime,
        limit: usize,
    ) -> Result<Vec<ChatConversation>, ConnectorError>;
    /// Whether the business may send images in conversation `conversation_id`, as the provider
    /// answers now.
    async fn images_allowed(
        &self,
        cred: &Credential,
        public: &Value,
        conversation_id: &str,
    ) -> Result<bool, ConnectorError>;
}

/// What reading one conversation back found ([`ChatReader::read_conversation`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatRead {
    /// Its most recent messages, as inbound event drafts, oldest first.
    pub drafts: Vec<InboundEventDraft>,
    /// How many messages of the provider's answer were left out: written neither by nor to the
    /// account, or naming another conversation than the one asked for (whose id came from an
    /// untrusted hint).
    pub foreign: usize,
}

/// A conversation a provider lists as active ([`ChatReader::recent_conversations`]): its id and
/// when its last message was written. `Debug` leaves the id out.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatConversation {
    pub id: String,
    pub updated_at: OffsetDateTime,
}

impl fmt::Debug for ChatConversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatConversation")
            .field("updated_at", &self.updated_at)
            .finish_non_exhaustive()
    }
}

/// A file a message names by the provider's media id within a conversation
/// ([`MessagingSender::fetch_conversation_media`]): read from the stored inbound event when it is
/// fetched, never kept apart from it. Its `Debug` shows none of the ids.
#[derive(Clone, PartialEq, Eq)]
pub struct ConversationMedia {
    pub conversation_id: String,
    pub message_id: String,
    pub media_id: String,
    /// What the file is kept as: an image or a video.
    pub kind: crate::ports::message_media::MediaKind,
}

impl fmt::Debug for ConversationMedia {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConversationMedia")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// A file [`MessagingSender::send_upload`] sends: what it goes out as, the type its bytes were
/// found to be, its name, and its bytes. `Debug` shows neither the name nor the bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct OutboundUpload {
    pub kind: OutboundFileKind,
    pub mime: String,
    pub filename: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for OutboundUpload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundUpload")
            .field("kind", &self.kind)
            .field("mime", &self.mime)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

/// The hosts an address a Meta webhook names may be on for its file to be fetched, an exact name
/// or (with a leading dot) any name under it: where Meta serves Instagram's and Messenger's
/// attachments. The Meta adapter follows an address only on one of them (each is on the egress
/// client's fixed tier for the `meta` connector); the inbox records a file only for an
/// attachment whose address is on one ([`is_webhook_media_address`]): a shared reel or post that
/// names a page (`https://www.instagram.com/reel/…`) is a link, not a file.
pub const WEBHOOK_MEDIA_HOSTS: [&str; 4] = [
    "lookaside.fbsbx.com",
    "cdn.fbsbx.com",
    ".cdninstagram.com",
    ".fbcdn.net",
];

/// Whether `address` is one a file can be fetched from: `https://`, on one of
/// [`WEBHOOK_MEDIA_HOSTS`] (a wildcard entry's own name never counts), on port 443 or none, with
/// no user or password. Read as text: the rule the Meta adapter's own check of a parsed address
/// keeps.
pub fn is_webhook_media_address(address: &str) -> bool {
    let Some(rest) = address.trim().strip_prefix("https://") else {
        return false;
    };
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if authority.contains('@') {
        return false;
    }
    let host = match authority.split_once(':') {
        Some((host, "443")) => host,
        Some(_) => return false,
        None => authority.as_str(),
    };
    WEBHOOK_MEDIA_HOSTS
        .iter()
        .any(|allowed| match allowed.strip_prefix('.') {
            Some(domain) => {
                host.ends_with(allowed)
                    && host.len() > domain.len() + 1
                    && host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            }
            None => host == *allowed,
        })
}

/// A file a provider's signature-verified webhook named only by an address
/// ([`MessagingSender::fetch_webhook_media`]): Instagram's and Messenger's
/// `messaging.message.attachments[]`. Read from the stored inbound event when it is fetched,
/// never kept apart from it; its `Debug` shows neither the address nor the message's id.
#[derive(Clone, PartialEq, Eq)]
pub struct WebhookMedia {
    /// The address the webhook named (`attachments[].payload.url`); empty when the event no
    /// longer holds one.
    pub url: String,
    /// The provider's id of the message that carried it (`mid`): what a fresh address is asked
    /// for by.
    pub message_id: String,
    /// Its place among the message's attachments, from 0.
    pub index: u8,
    /// What the file is kept as: a fresh address is taken only for an attachment of that kind.
    pub kind: crate::ports::message_media::MediaKind,
    /// How many attachments the webhook named for the message: a fresh address is taken only
    /// when the provider's answer names as many, so an attachment is never mistaken for another.
    pub attachments: u8,
}

impl std::fmt::Debug for WebhookMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookMedia")
            .field("index", &self.index)
            .field("kind", &self.kind)
            .field("attachments", &self.attachments)
            .finish_non_exhaustive()
    }
}

/// An image [`MessagingSender::send_image`] sends: where the provider fetches it and its type
/// (checked by its bytes when it was stored). The address is never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct OutboundImage {
    pub url: String,
    pub mime: String,
}

impl std::fmt::Debug for OutboundImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutboundImage")
            .field("mime", &self.mime)
            .finish_non_exhaustive()
    }
}

/// What a file [`MessagingSender::send_file`] sends goes out as: the provider's own kind of
/// message (or attachment) for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboundFileKind {
    /// A photo (WhatsApp `image`, Instagram and Messenger `image`).
    Image,
    /// A video (`video`).
    Video,
    /// A sound file (`audio`); WhatsApp shows an Ogg/Opus one as a voice message
    /// ([`OutboundFile::voice`]).
    Audio,
    /// A document (WhatsApp `document`, with its name; Instagram and Messenger `file`).
    Document,
    /// A WebP sticker (WhatsApp `sticker`).
    Sticker,
}

impl OutboundFileKind {
    /// The stored key.
    pub fn key(self) -> &'static str {
        match self {
            OutboundFileKind::Image => "image",
            OutboundFileKind::Video => "video",
            OutboundFileKind::Audio => "audio",
            OutboundFileKind::Document => "document",
            OutboundFileKind::Sticker => "sticker",
        }
    }
}

/// A file [`MessagingSender::send_file`] sends: where the provider fetches it (an address of the
/// platform's file store signed for this one send of this one file, served as `mime`), what it
/// goes out as, the type its bytes were found to be, the name a document is shown with, and, for
/// a WhatsApp audio, whether it goes as a voice message (an Ogg/Opus mono file). The address is
/// never logged: `Debug` leaves it and the name out.
#[derive(Clone, PartialEq, Eq)]
pub struct OutboundFile {
    pub url: String,
    pub kind: OutboundFileKind,
    pub mime: String,
    pub filename: String,
    pub voice: bool,
}

impl std::fmt::Debug for OutboundFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutboundFile")
            .field("kind", &self.kind)
            .field("mime", &self.mime)
            .field("voice", &self.voice)
            .finish_non_exhaustive()
    }
}

/// What [`InsightsReader::own_post_image`] found: the image, or that the post is not the
/// connected account's (the adapter's own check, not the provider's refusal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostImage {
    Image(Media),
    NotTheAccounts(OwnershipCheck),
}

/// Why a post was not taken as the connected account's, without any id or name: what the
/// provider said about the post's owner and what was compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnershipCheck {
    /// The provider named the post's owner id.
    pub owner_id_present: bool,
    /// The provider named the post's owner username.
    pub username_present: bool,
    /// How many ids of the connected account the owner id was compared with.
    pub account_ids: u32,
    /// The connected account's username was known to compare with.
    pub account_username_present: bool,
    /// Whether the account's live identity was read (else only what the connection stored).
    pub identity_read: bool,
}

/// What a story read for the automatic replies' model came to
/// ([`MessagingSender::fetch_story_image`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoryImage {
    /// An image, read in memory: its bytes and the type the provider names.
    Image(Media),
    /// A video: none of its bytes was read (its response's type said what it is).
    Video,
    /// Larger than the bytes allowed: no more of it was read.
    TooLarge,
}

/// A media file a person sent, as its provider gave it ([`MessagingSender::fetch_media`]): held
/// in memory only, never stored or logged. Its `Debug` shows the type and the size alone.
#[derive(Clone, PartialEq, Eq)]
pub struct Media {
    /// The type the provider names (`image/jpeg`, …); empty when it names none.
    pub mime: String,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Media")
            .field("mime", &self.mime)
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Sends typed mail within `ws`, preserving the caller's Message-ID, thread headers and attachments.
#[async_trait]
pub trait MailSender: Send + Sync {
    async fn send(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        message: MailMessage,
    ) -> Result<SendReceipt, ConnectorError>;
}

/// Polls mailboxes within `ws`, independently of SMS delivery reports. No cursor storage happens here.
/// The explicit workspace controls authorization; `public` cannot override it. Each email comes
/// with its attachments' bytes when it is inbox mail ([`PolledMail`]).
#[async_trait]
pub trait MailboxPoller: Send + Sync {
    async fn poll(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        public: &Value,
        cursor: &MailboxCursor,
    ) -> Result<(Vec<PolledMail>, MailboxCursor), ConnectorError>;

    /// The email a poll filed as the event `external_id`, read again from the mailbox without
    /// marking it read; `None` when the mailbox no longer has it (deleted, moved, or another
    /// account since).
    async fn original(
        &self,
        _ws: WorkspaceId,
        _cred: &Credential,
        _public: &Value,
        _external_id: &str,
    ) -> Result<Option<MailOriginal>, ConnectorError> {
        Err(ConnectorError::permanent(
            "reading an original email is unsupported",
        ))
    }
}

/// An email as its mailbox holds it.
#[derive(Clone, PartialEq, Eq)]
pub struct MailOriginal {
    /// The message as sent (RFC 5322); only its start when `truncated`.
    pub raw: Vec<u8>,
    /// Its size in the mailbox.
    pub size: u64,
    /// It is too large to be read whole.
    pub truncated: bool,
    /// Every header of the message itself, decoded, in order.
    pub headers: Vec<(String, String)>,
    /// Its plain-text and its HTML body, decoded; empty when it has none.
    pub text: String,
    pub html: String,
    /// Its files, by name, declared type and size.
    pub files: Vec<(String, String, u64)>,
}

impl std::fmt::Debug for MailOriginal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailOriginal")
            .field("size", &self.size)
            .field("truncated", &self.truncated)
            .field("files", &self.files.len())
            .finish_non_exhaustive()
    }
}

/// Reads and changes ad budgets.
#[async_trait]
pub trait AdBudgetWriter: Send + Sync {
    async fn set_status(
        &self,
        _cred: &Credential,
        _entity_id: &str,
        _status: AdStatus,
    ) -> Result<(), ConnectorError> {
        Err(ConnectorError::permanent("ad status is unsupported"))
    }
    async fn account_context(
        &self,
        _cred: &Credential,
        _public: &Value,
    ) -> Result<AdAccountContext, ConnectorError> {
        Err(ConnectorError::permanent(
            "ad account context is unsupported",
        ))
    }
    async fn adset_insights(
        &self,
        _cred: &Credential,
        _public: &Value,
        _since: Date,
        _until: Date,
    ) -> Result<Vec<AdSetInsights>, ConnectorError> {
        Err(ConnectorError::permanent("ad set insights are unsupported"))
    }
    async fn resolve_adset(
        &self,
        _cred: &Credential,
        _public: &Value,
        _ad_id: &str,
    ) -> Result<Option<String>, ConnectorError> {
        Err(ConnectorError::permanent(
            "ad set resolution is unsupported",
        ))
    }

    /// Sets the daily budget of the ad set or campaign `entity_id`, in the ad account's
    /// currency's minor units.
    async fn set_daily_budget(
        &self,
        cred: &Credential,
        entity_id: &str,
        minor: i64,
    ) -> Result<(), ConnectorError>;
    /// The ad account's ad sets.
    async fn list_adsets(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Vec<AdSet>, ConnectorError>;
    /// The ad account's results per campaign and day, from `since` to `until` inclusive.
    async fn insights(
        &self,
        cred: &Credential,
        public: &Value,
        since: Date,
        until: Date,
    ) -> Result<Vec<AdInsights>, ConnectorError>;
}

/// Fetches lead-gen form submissions announced by a webhook.
#[async_trait]
pub trait LeadGenFetcher: Send + Sync {
    async fn fetch(
        &self,
        cred: &Credential,
        leadgen_id: &str,
    ) -> Result<LeadGenRecord, ConnectorError>;
}

/// A won sale as it is reported back to the ad platform that brought its customer (Meta's
/// Conversions API for business messaging): once, never resent, so the platform learns which
/// ads bring buyers. Only the platform's own ids travel, never the customer's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaleReport {
    /// Jeeta's id of the sale (its shared record), so the platform may tell repeats apart.
    pub event_id: String,
    pub event_time: OffsetDateTime,
    /// The capability kind the customer wrote on: `whatsapp_cloud`, `messenger` or
    /// `instagram_dm`.
    pub channel: String,
    /// The customer as the channel's account knows them (a page- or Instagram-scoped id); none
    /// for WhatsApp, where the ad's click id names the conversation.
    pub recipient: Option<String>,
    /// The click id the ad's first message carried (WhatsApp's `ctwa_clid`).
    pub click_id: Option<String>,
    /// The sale's value, in the smallest unit of `currency`.
    pub value_minor: i64,
    pub currency: String,
}

/// Reports a won sale back to the ad platform ([`SaleReport`]). `Permission` while the
/// connection's grant lacks the reporting permission (the sale waits and is tried again once the
/// owner reconnects); `Unknown` when the platform may have taken it (never sent again).
#[async_trait]
pub trait ConversionReporter: Send + Sync {
    async fn report_sale(
        &self,
        cred: &Credential,
        public: &Value,
        sale: &SaleReport,
    ) -> Result<(), ConnectorError>;
    /// Whether the page credential `cred` stands for the messaging account in `public`: the
    /// platform itself says that the Instagram account is linked to that page. Only then may a
    /// sale of the account be reported with it.
    async fn page_speaks_for(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<bool, ConnectorError>;
}

/// Reads what a provider tells only when asked (polled, never pushed): the delivery reports of
/// messages sent earlier, and the inbox backup that finds messages a webhook missed.
#[async_trait]
pub trait DeliveryReports: Send + Sync {
    /// The delivery reports of the jobs `job_ids` (the provider ids of [`SmsSender::send`]
    /// receipts). A job the provider does not report on is absent from the answer.
    async fn report(
        &self,
        cred: &Credential,
        job_ids: &[String],
    ) -> Result<Vec<DeliveryStatus>, ConnectorError>;
    /// The messages that arrived between `from` and `to`, as events whose `external_id` is the
    /// one the provider's webhook gives the same message, so a poll never duplicates a push.
    async fn inbox(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError>;
}

/// The reason of the `ConnectorError::Permanent` a [`PublicSurface`] answers when the item a
/// reply or moderation names is gone on the provider (a deleted comment):
/// the inbox then marks the item removed and fails the reply with `item_removed`. Which provider
/// answer means it is each adapter's to map (Meta's is VERIFY V-M10, spec §12).
pub const PUBLIC_ITEM_GONE: &str = "public_item_gone";

/// Replies and moderation on public items: comments on posts (spec
/// 2026-10-30-inbox-comments-marketplace-design.md §6.1). `public` is as [`Connector::probe`]
/// gets it; `target` names the item. An adapter refuses, before any call, what the credential's
/// grant does not hold (a Meta token without the comment scopes).
#[async_trait]
pub trait PublicSurface: Send + Sync {
    /// Answers the item in front of everyone: a comment reply. The receipt carries the
    /// provider's id of the reply.
    async fn reply_public(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        text: &str,
    ) -> Result<SendReceipt, ConnectorError>;
    /// Answers the item's author privately (Instagram's and Facebook's private reply). The
    /// default refuses: a surface without private replies.
    async fn reply_private(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        text: &str,
    ) -> Result<PrivateReceipt, ConnectorError> {
        let _ = (cred, public, target, text);
        Err(ConnectorError::permanent("no private replies"))
    }
    /// Hides, shows again or deletes the item.
    async fn moderate(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        action: ModerationAction,
    ) -> Result<(), ConnectorError>;
    /// What the provider tells of the post `subject_external_id`; `None`, the
    /// default, when it tells nothing more than its items do. A read.
    async fn subject(
        &self,
        cred: &Credential,
        public: &Value,
        subject_external_id: &str,
    ) -> Result<Option<SubjectFacts>, ConnectorError> {
        let _ = (cred, public, subject_external_id);
        Ok(None)
    }
}

/// Polls public items: the new ones from a cursor, and the current state of known ones. Each
/// item comes back as an inbound event draft whose payload is a [`PublicEnvelope`], under the
/// same external ids a webhook gives the same state, so a poll never duplicates a push. No
/// cursor is stored here: the caller stores the returned cursor with the drafts.
#[async_trait]
pub trait PublicPoller: Send + Sync {
    /// The items new since `cursor` (an object, `{}` before the first poll), within `ws`, and
    /// the cursor to start from next time.
    async fn poll(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        public: &Value,
        cursor: &Value,
    ) -> Result<(Vec<InboundEventDraft>, Value), ConnectorError>;
    /// The current state of the items `targets` names, those whose state changed.
    async fn reconcile(
        &self,
        cred: &Credential,
        public: &Value,
        targets: &[PublicTarget],
    ) -> Result<Vec<InboundEventDraft>, ConnectorError>;
}

/// Places and ends calls through a PBX.
#[async_trait]
pub trait Telephony: Send + Sync {
    /// Rings `from_ext` and connects it to `to`, and answers once the PBX said whether `from_ext`
    /// picked up (that takes as long as it rings); the receipt carries the call's correlation id.
    /// An error means that no call is up.
    /// `public` is as [`Connector::probe`] gets it, and carries the workspace's call policy
    /// (whether calls may be recorded, which way the PBX places them; each adapter documents
    /// its keys).
    async fn click_to_call(
        &self,
        cred: &Credential,
        public: &Value,
        from_ext: &str,
        to: &str,
    ) -> Result<CallReceipt, ConnectorError>;
    /// Ends the live call whose id at the PBX is `call_id`, as the provider's call events name it
    /// (NetGSM: the `unique_id`). That is not always the receipt's correlation id: a NetGSM
    /// receipt carries the `crm_id`, which the call events carry beside the `unique_id`.
    async fn hangup(&self, cred: &Credential, call_id: &str) -> Result<(), ConnectorError>;
    /// Hands the live call `call_id` (as [`Telephony::hangup`]) over to `to_ext`, whose phone
    /// rings; the extension that held it is let go. The default refuses (`Permanent`): only a PBX
    /// that can do it implements it.
    async fn transfer(
        &self,
        _cred: &Credential,
        _call_id: &str,
        _to_ext: &str,
    ) -> Result<(), ConnectorError> {
        Err(ConnectorError::permanent("this PBX hands no call over"))
    }
    /// The PBX's call records between `from` and `to`, as call events whose `external_id` is
    /// the one its webhook gives the same record, so a poll never duplicates a push.
    async fn call_records(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError>;
    /// The phone numbers the account of `cred` calls from, for a person to pick the line's own
    /// (`cred` names none yet). The default refuses (`Permanent`): only a PBX that lists them
    /// implements it.
    async fn numbers(&self, cred: &Credential) -> Result<Vec<String>, ConnectorError> {
        let _ = cred;
        Err(ConnectorError::permanent("this PBX lists no numbers"))
    }
}

/// Records consent changes in the consent registry (İYS).
#[async_trait]
pub trait ConsentSync: Send + Sync {
    /// Adds `rows`; the receipt carries the registry's request id.
    async fn add(
        &self,
        cred: &Credential,
        rows: &[ConsentRow],
    ) -> Result<SendReceipt, ConnectorError>;
    /// What the registry holds for `recipient` on `channel` (the registry's own channel name, as
    /// [`ConsentRow::channel`]: `EPOSTA` for email). The default refuses (`Permanent`): only a
    /// registry that answers lookups implements it.
    async fn search(
        &self,
        _cred: &Credential,
        _recipient: &str,
        _channel: &str,
    ) -> Result<IysAnswer, ConnectorError> {
        Err(ConnectorError::permanent("no consent lookup"))
    }
}

/// What a consent registry (İYS) holds for one recipient on one channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IysAnswer {
    /// `ONAY`: consent given.
    Granted,
    /// `RET`: consent refused or withdrawn.
    Refused,
    /// `YOK`: no record.
    Absent,
}

/// A provider's OAuth flow (authorization code, with PKCE where the provider takes it).
#[async_trait]
pub trait OAuthProvider: Send + Sync {
    /// Where to send the owner's browser: the provider's authorize URL for `app`, returning to
    /// `redirect` with `state`, and with the S256 `pkce_challenge` when given. Holds no secret.
    /// Refused (no URL) when the flow cannot start: an app that is not this provider's, or no
    /// challenge for a provider that requires PKCE (X). Nothing is called: it only builds a URL.
    fn authorize_url(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        state: &str,
        pkce_challenge: Option<&str>,
    ) -> Result<Url, ConnectorError>;
    /// The credential the authorization `code` is exchanged for (long-lived where the provider
    /// offers one), sending the PKCE `pkce_verifier` when the flow used one.
    async fn exchange(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        code: &str,
        pkce_verifier: Option<&str>,
    ) -> Result<Credential, ConnectorError>;
    /// What the account behind `cred` can reach, each with the credential to reach it with.
    async fn list_assets(&self, cred: &Credential) -> Result<Vec<Asset>, ConnectorError>;
    /// [`OAuthProvider::authorize_url`] for the sign-in variant `flow` ([`OAuthFlow`]); without
    /// one, exactly `authorize_url`. The default refuses every variant (`Permanent`): a provider
    /// that has one overrides it.
    fn authorize_url_for(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        state: &str,
        pkce_challenge: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<Url, ConnectorError> {
        match flow {
            None => self.authorize_url(app, redirect, state, pkce_challenge),
            Some(_) => Err(ConnectorError::permanent(
                "this provider has no such sign-in flow",
            )),
        }
    }
    /// [`OAuthProvider::exchange`] for the sign-in variant `flow`; without one, exactly
    /// `exchange`. The default refuses every variant.
    async fn exchange_for(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        code: &str,
        pkce_verifier: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<Credential, ConnectorError> {
        match flow {
            None => self.exchange(app, redirect, code, pkce_verifier).await,
            Some(_) => Err(ConnectorError::permanent(
                "this provider has no such sign-in flow",
            )),
        }
    }
    /// [`OAuthProvider::list_assets`] for a credential the sign-in variant `flow` issued; without
    /// one, exactly `list_assets`. The default refuses every variant.
    async fn list_assets_for(
        &self,
        cred: &Credential,
        flow: Option<OAuthFlow>,
    ) -> Result<Vec<Asset>, ConnectorError> {
        match flow {
            None => self.list_assets(cred).await,
            Some(_) => Err(ConnectorError::permanent(
                "this provider has no such sign-in flow",
            )),
        }
    }
}

/// The provider object edge searched during campaign reconciliation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdLevel {
    Campaign,
    AdSet,
    Ad,
    Creative,
}
/// What the provider says of an ad account, for a plan to be held against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdAccountLimits {
    pub currency: String,
    pub minor_unit_exponent: u8,
    pub timezone: String,
    /// The least one day of a campaign may cost on this account; 0 when the platform names none.
    pub min_daily_budget_minor: i64,
    /// The least a campaign's whole budget may be on this account, however short it runs; 0 when
    /// the platform names none.
    #[serde(default)]
    pub min_total_budget_minor: i64,
}
/// What a campaign is for: what the provider optimizes, and what `ad_days` counts as a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdObjective {
    Traffic,
    Leads,
    Reach,
    VideoViews,
    PostEngagement,
    Messages,
    Sales(PixelEvent),
}
pub use crate::ports::ads::PixelEvent;
/// How the provider bids.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BidStrategy {
    #[default]
    LowestCost,
    CostCap,
    BidCap,
}
/// The campaign: its total budget and the time it runs. A platform that keeps the budget or the
/// run on another level (Meta's ad set carries the run) reads what it needs and leaves the rest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignSpec {
    pub name: String,
    pub objective: AdObjective,
    pub lifetime_budget_minor: i64,
    pub start_at: OffsetDateTime,
    pub end_at: OffsetDateTime,
    #[serde(default)]
    pub bid_strategy: BidStrategy,
    #[serde(default)]
    pub kind: CampaignKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdGender {
    Female,
    Male,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdInterest {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdAudience {
    pub countries: Vec<String>,
    pub regions: Vec<String>,
    pub cities: Vec<String>,
    pub age_min: u8,
    pub age_max: u8,
    pub genders: Vec<AdGender>,
    pub interests: Vec<AdInterest>,
    pub broad: bool,
    /// What a platform with richer targeting (Meta) also takes; empty elsewhere.
    #[serde(default)]
    pub more: AdAudienceMore,
}
/// A place with a radius; degrees in millionths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdPlace {
    pub latitude_e6: i32,
    pub longitude_e6: i32,
    pub radius_km: u16,
}
/// Targeting beyond countries, ages, genders and interests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdAudienceMore {
    pub locales: Vec<u32>,
    pub places: Vec<AdPlace>,
    pub zips: Vec<String>,
    pub excluded_regions: Vec<String>,
    pub excluded_cities: Vec<String>,
    pub behaviors: Vec<AdInterest>,
    pub excluded_interests: Vec<AdInterest>,
    pub custom_audiences: Vec<String>,
    pub excluded_custom_audiences: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdPlatform {
    Facebook,
    Instagram,
    Messenger,
    AudienceNetwork,
    Threads,
    /// TikTok itself, Pangle and the Global App Bundle.
    Tiktok,
    Pangle,
    GlobalAppBundle,
    /// LinkedIn's feed and the LinkedIn Audience Network (other apps and sites).
    Linkedin,
    LinkedinAudienceNetwork,
    /// Google's Demand Gen channels: YouTube in-stream, in-feed and Shorts, Discover, Gmail,
    /// the Display Network and Maps.
    YoutubeInStream,
    YoutubeInFeed,
    YoutubeShorts,
    Discover,
    Gmail,
    Display,
    Maps,
}
/// Which kind of campaign a platform with more than one builds: Google's search, Demand Gen or
/// Performance Max. Every other platform has one kind, `Standard`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampaignKind {
    #[default]
    Standard,
    DemandGen,
    PerformanceMax,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdPlacements {
    Automatic,
    Platforms(Vec<AdPlatform>),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdSetGoal {
    LinkClicks,
    Leads {
        page_id: String,
    },
    Reach,
    ThruPlay,
    PostEngagement,
    /// Conversations in `apps` (`messenger`, `instagram`, `whatsapp`) with the page.
    Conversations {
        page_id: String,
        apps: Vec<String>,
    },
    Conversions {
        pixel_id: String,
        event: PixelEvent,
    },
}
/// One narrower place of a platform, as the platform names it (`instagram`, `reels`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdPosition {
    pub platform: AdPlatform,
    pub position: String,
}
/// Hours of the week, in the account's time zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdHours {
    pub days: Vec<u8>,
    pub start_minute: u16,
    pub end_minute: u16,
}
/// What an ad set takes beyond its audience, placements and run: empty is the default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdSetOptions {
    /// The campaign's kind (Google's search, Demand Gen or Performance Max).
    #[serde(default)]
    pub kind: CampaignKind,
    /// The format of the campaign's ads, on a platform whose campaign is of one format.
    #[serde(default)]
    pub ad_format: Option<crate::ports::ads::AdFormat>,
    /// The narrower places on the placements' platforms; empty: all of them.
    pub positions: Vec<AdPosition>,
    /// `mobile`, `desktop`; empty: both.
    pub devices: Vec<String>,
    /// A cost or bid cap, in minor units (with `BidStrategy::CostCap` / `BidCap`).
    pub bid_amount_minor: Option<i64>,
    pub schedule: Vec<AdHours>,
    /// At most `.0` impressions per person every `.1` days (a reach goal).
    pub frequency: Option<(u16, u16)>,
}
/// The level under the campaign that says who sees the ads, where and when: Meta's ad set,
/// Google's ad group, LinkedIn's campaign, TikTok's ad group, X's line item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdSetSpec {
    pub name: String,
    pub campaign_id: String,
    pub goal: AdSetGoal,
    pub audience: AdAudience,
    pub placements: AdPlacements,
    pub start_at: OffsetDateTime,
    pub end_at: OffsetDateTime,
    /// The campaign's whole budget once more, for a platform that wants it on this level too.
    pub budget_minor: i64,
    /// The search terms the ads answer, on a platform that shows ads on searches; else empty.
    pub keywords: Vec<String>,
    #[serde(default)]
    pub options: AdSetOptions,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeadQuestion {
    FullName,
    Email,
    Phone,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadFormSpec {
    pub name: String,
    pub questions: Vec<LeadQuestion>,
    pub privacy_policy_url: Url,
    pub thank_you_url: Url,
    pub locale: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallToAction {
    LearnMore,
    SignUp,
    ShopNow,
    ContactUs,
    GetQuote,
    Subscribe,
    ApplyNow,
    BookNow,
    Download,
    // Meta's further buttons.
    OrderNow,
    BuyNow,
    GetOffer,
    WatchMore,
    SeeMenu,
    CallNow,
    GetDirections,
    DonateNow,
    ListenNow,
    RequestTime,
    InquireNow,
    BookTravel,
    SendWhatsappMessage,
    NoButton,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreativeAction {
    Link {
        url: Url,
    },
    LeadForm {
        form_id: String,
        url: Url,
    },
    /// A conversation in `apps` (`messenger`, `instagram`, `whatsapp`).
    Message {
        apps: Vec<String>,
    },
    /// No link: seen, watched or engaged with where it is shown.
    None,
}
/// One carousel card as uploaded: an image's hash or a video's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreativeCard {
    pub image: Option<String>,
    pub video: Option<String>,
    pub headline: String,
    pub description: Option<String>,
    pub url: Option<Url>,
}
/// What the ad shows, as uploaded to the provider.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreativeFormat {
    /// `CreativeSpec::image`, or no medium on a platform whose ad has none.
    #[default]
    Image,
    /// A video's id and, optionally, its cover image's hash.
    Video {
        video: String,
        thumbnail: Option<String>,
    },
    Carousel {
        cards: Vec<CreativeCard>,
    },
    /// An Instagram media (`instagram_media_id`, with the creative's `instagram_user_id`) or a
    /// Page post (`page_post_id`, `<page>_<post>`) run as it is.
    ExistingPost {
        instagram_media_id: Option<String>,
        page_post_id: Option<String>,
        /// Another platform's post, as that platform names it (a TikTok video's item id, a
        /// LinkedIn post's URN, an X post's id).
        #[serde(default)]
        post_id: Option<String>,
        /// An Instagram video post's own video, read from the Instagram account: Meta runs an
        /// Instagram-only video post only once it is on Facebook too, so its video is copied to
        /// the ad account and run as a video ad with the post's caption.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_video: Option<SourceVideo>,
    },
}
/// A published video post's video ([`InsightsReader::own_post_video`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceVideo {
    /// Where its file is (the platform's CDN, for a short while).
    pub url: Url,
    /// Its caption as published; empty when it has none.
    pub caption: String,
}
/// What one ad shows. Each platform's ad carries its own part of this: the use case fills only
/// what the platform takes (an image ad its image, texts and the account it speaks as; a search
/// ad its `headlines` and `descriptions`), and an adapter refuses a spec that lacks what its
/// platform needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreativeSpec {
    pub name: String,
    /// The provider's id of the account the ad speaks as (a Facebook Page, a LinkedIn
    /// organization, an X user); `None` where an ad has none (a search ad).
    pub identity_id: Option<String>,
    pub instagram_user_id: Option<String>,
    /// What [`AdCampaignWriter::upload_image`] answered for the ad's image; `None` for an ad
    /// without one.
    pub image: Option<String>,
    pub primary_text: String,
    pub headline: String,
    pub description: Option<String>,
    /// A search ad's headlines and descriptions, of which the platform shows a few at a time.
    pub headlines: Vec<String>,
    pub descriptions: Vec<String>,
    pub call_to_action: Option<CallToAction>,
    pub action: CreativeAction,
    #[serde(default)]
    pub format: CreativeFormat,
    /// What a brand ad carries beyond the rest (Google's Demand Gen and Performance Max).
    #[serde(default)]
    pub brand: CreativeBrand,
}
/// A brand ad's own parts: the business name, its logo and more images and long headlines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreativeBrand {
    pub business_name: Option<String>,
    /// What [`AdCampaignWriter::upload_image`] answered for the logo.
    pub logo: Option<String>,
    /// What [`AdCampaignWriter::upload_image`] answered for the ad's images after its first.
    pub images: Vec<String>,
    pub long_headlines: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdSpec {
    pub name: String,
    pub adset_id: String,
    /// What [`AdCampaignWriter::create_creative`] answered.
    pub creative_id: String,
    /// The creative itself, for a platform whose ad carries its content (no creative object of
    /// its own to refer to).
    pub creative: CreativeSpec,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderAdStatus {
    Active,
    Paused,
    InReview,
    Disapproved,
    WithIssues,
    Archived,
    Other(String),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderAd {
    pub ad_id: String,
    pub name: String,
    pub status: ProviderAdStatus,
    pub feedback: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignProviderState {
    pub campaign: ProviderAdStatus,
    pub ads: Vec<ProviderAd>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdDay {
    pub ad_id: String,
    pub day: Date,
    pub spend_minor: Option<i64>,
    pub impressions: Option<i64>,
    pub clicks: Option<i64>,
    pub results: Option<i64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdPlacement {
    FacebookFeed,
    InstagramFeed,
    InstagramStory,
    InstagramReels,
    FacebookStory,
    FacebookReels,
    InstagramExplore,
    FacebookMarketplace,
    MessengerInbox,
    AudienceNetwork,
}

/// One way a campaign's numbers are cut ([`AdCampaignWriter::breakdown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdBreakdown {
    /// The hour of the day, on the ad account's clock (`key` 0 to 23).
    Hour,
    /// Where the ad was shown (`key` `<platform>:<position>`).
    Placement,
    Age,
    Gender,
    /// `key` `<age>:<gender>`.
    AgeGender,
    Country,
    /// The device the ad was seen on.
    Device,
}

/// One share of a campaign's numbers ([`AdCampaignWriter::breakdown`]); a number the provider
/// did not give is `None`, never zero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdBreakdownRow {
    pub key: String,
    pub spend_minor: Option<i64>,
    pub impressions: Option<i64>,
    pub clicks: Option<i64>,
    pub results: Option<i64>,
}

/// A saved audience of an ad account ([`AdCampaignWriter::audiences`]): people the account may
/// aim an ad set at (or keep out of one) by its `id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAudience {
    pub id: String,
    pub name: String,
    /// `custom`, `lookalike`, `engagement`, `website`, `app` or the provider's own word.
    pub kind: String,
    /// About how many people it holds, as the provider states it (a range).
    pub people_min: Option<i64>,
    pub people_max: Option<i64>,
    /// Whether an ad set can use it now (a new or small audience cannot yet).
    pub usable: Option<bool>,
    /// What the provider says of it, in its own words.
    pub state: Option<String>,
}

/// How much of a video a viewer watched ([`AudienceSpec::VideoViewers`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoWatched {
    Seconds3,
    Seconds10,
    Seconds15,
    Percent25,
    Percent50,
    Percent75,
    Percent95,
}

/// An audience to make at the provider ([`AdCampaignWriter::create_audience`]). The first two
/// are made of what the platform itself knows of its own users; a customer list is made empty
/// and filled ([`AdCampaignWriter::fill_audience`]) with hashes of the people who said so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudienceSpec {
    /// The people who watched at least `watched` of any of `videos` (the platform's video ids).
    VideoViewers {
        videos: Vec<String>,
        watched: VideoWatched,
    },
    /// The `percent` (1 to 10) of `country`'s people most like those of audience `source_id`.
    Lookalike {
        source_id: String,
        country: String,
        percent: u8,
    },
    /// The people who came to the site that carries pixel `pixel_id` in the last `days` days.
    SiteVisitors { pixel_id: String, days: u16 },
    /// The people who wrote to the business's page or profile `account_id` in the last `days`
    /// days.
    MessageWriters {
        account_id: String,
        instagram: bool,
        days: u16,
    },
    /// A list of the workspace's own people, made empty: its members are sent apart.
    CustomerList,
}

/// One member of a customer-list audience: SHA-256 (lowercase hex) of the lowercased email and
/// of the phone's digits with its country code. Never the values themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HashedContact {
    pub email_sha256: Option<String>,
    pub phone_sha256: Option<String>,
}

/// What the provider said of a list it was sent ([`AdCampaignWriter::fill_audience`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudienceFill {
    /// The members the provider took.
    pub received: u64,
    /// The members it could not read.
    pub invalid: u64,
}

/// A website signal of an ad account (a pixel) over the last seven days
/// ([`AdCampaignWriter::site_signals`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteSignal {
    pub id: String,
    pub name: String,
    pub events: Vec<SiteEvent>,
}

/// One kind of event a pixel received, by the provider's own name (`PageView`, `Purchase`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteEvent {
    pub event: String,
    /// How many came from the visitor's browser, and from the business's server.
    pub browser: i64,
    pub server: i64,
    /// How well the server's events match people, in tenths (`0` to `100`); `None` when the
    /// provider did not say.
    pub match_score: Option<u8>,
}

/// How many people a campaign reached and how often it was shown
/// ([`AdCampaignWriter::reach`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdReach {
    pub reach: i64,
    pub impressions: i64,
}

/// Where an ad account never shows its ads, whatever a campaign asks
/// ([`AdCampaignWriter::placement_controls`]): `excluded` of the `options` the platform lets an
/// account rule out, by the platform's own names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementControls {
    pub excluded: Vec<String>,
    pub options: Vec<String>,
}

/// Where the provider says an ad set is shown ([`AdCampaignWriter::applied_placements`]):
/// left to the platform (`automatic`), or on `platforms` and, narrower, `positions`
/// (`<platform>:<position>`, the provider's names).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedPlacements {
    pub automatic: bool,
    pub platforms: Vec<String>,
    pub positions: Vec<String>,
}

/// Campaign creation and reads. Creation stays paused; activation uses `AdBudgetWriter`.
#[async_trait]
pub trait AdCampaignWriter: Send + Sync {
    async fn account_limits(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<AdAccountLimits, ConnectorError>;
    async fn find_by_name(
        &self,
        cred: &Credential,
        public: &Value,
        level: AdLevel,
        name: &str,
    ) -> Result<Option<String>, ConnectorError>;
    async fn create_campaign(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &CampaignSpec,
    ) -> Result<String, ConnectorError>;
    async fn create_adset(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &AdSetSpec,
    ) -> Result<String, ConnectorError>;
    async fn upload_image(
        &self,
        cred: &Credential,
        public: &Value,
        bytes: &[u8],
        name: &str,
    ) -> Result<String, ConnectorError>;
    /// Uploads a video the provider fetches from `url` (a signed address of Jeeta's file
    /// store): its id there. A platform without video ads refuses it.
    async fn upload_video(
        &self,
        cred: &Credential,
        public: &Value,
        url: &Url,
        name: &str,
    ) -> Result<String, ConnectorError> {
        let _ = (cred, public, url, name);
        Err(ConnectorError::permanent(
            "this ad platform takes no video in this version",
        ))
    }
    /// Uploads a video given as its bytes, for a platform that cannot fetch it from an address
    /// (`PlatformRules::video_by_bytes`): its id there.
    async fn upload_video_file(
        &self,
        cred: &Credential,
        public: &Value,
        bytes: &[u8],
        name: &str,
    ) -> Result<String, ConnectorError> {
        let _ = (cred, public, bytes, name);
        Err(ConnectorError::permanent(
            "this ad platform takes no video in this version",
        ))
    }
    async fn create_lead_form(
        &self,
        page_cred: &Credential,
        page_public: &Value,
        spec: &LeadFormSpec,
    ) -> Result<String, ConnectorError>;
    async fn create_creative(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &CreativeSpec,
    ) -> Result<String, ConnectorError>;
    async fn create_ad(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &AdSpec,
    ) -> Result<String, ConnectorError>;
    async fn campaign_state(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
    ) -> Result<CampaignProviderState, ConnectorError>;
    /// Each ad's numbers per day. `results` counts what the campaign is for (`objective`): form
    /// submissions for a leads campaign, link clicks for a traffic one; never another action.
    async fn ad_days(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
        objective: AdObjective,
        since: Date,
        until: Date,
    ) -> Result<Vec<AdDay>, ConnectorError>;
    async fn preview(
        &self,
        cred: &Credential,
        public: &Value,
        creative: &CreativeSpec,
        placement: AdPlacement,
    ) -> Result<String, ConnectorError>;
    /// A campaign's numbers over `since..=until` cut one way, `results` counted as
    /// [`AdCampaignWriter::ad_days`] counts them. `Ok(None)`, the default, for a platform that
    /// gives no such cut.
    #[allow(clippy::too_many_arguments)]
    async fn breakdown(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
        objective: AdObjective,
        by: AdBreakdown,
        since: Date,
        until: Date,
    ) -> Result<Option<Vec<AdBreakdownRow>>, ConnectorError> {
        let _ = (cred, public, campaign_id, objective, by, since, until);
        Ok(None)
    }
    /// How many people campaign `campaign_id` reached over `since..=until`, each counted once.
    /// `Ok(None)`, the default, for a platform that does not tell.
    async fn reach(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
        since: Date,
        until: Date,
    ) -> Result<Option<AdReach>, ConnectorError> {
        let _ = (cred, public, campaign_id, since, until);
        Ok(None)
    }
    /// What the ad account's website signals received from `since` on. `Ok(None)`, the default,
    /// for a platform whose signals are not read here.
    async fn site_signals(
        &self,
        cred: &Credential,
        public: &Value,
        since: OffsetDateTime,
    ) -> Result<Option<Vec<SiteSignal>>, ConnectorError> {
        let _ = (cred, public, since);
        Ok(None)
    }
    /// The ad account's saved audiences. `Ok(None)`, the default, for a platform that lists none.
    async fn audiences(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Option<Vec<SavedAudience>>, ConnectorError> {
        let _ = (cred, public);
        Ok(None)
    }
    /// Makes audience `name` on the ad account: its id there. `Ok(None)`, the default, for a
    /// platform that makes none of this kind.
    async fn create_audience(
        &self,
        cred: &Credential,
        public: &Value,
        name: &str,
        spec: &AudienceSpec,
    ) -> Result<Option<String>, ConnectorError> {
        let _ = (cred, public, name, spec);
        Ok(None)
    }
    /// Sends customer-list audience `audience_id` its members: added to those it holds, or, with
    /// `replace`, in their place (who is no longer among `members` leaves it). `session` names
    /// one sending, the same over its batches. `Ok(None)`, the default, for a platform that
    /// takes no such list.
    async fn fill_audience(
        &self,
        cred: &Credential,
        public: &Value,
        audience_id: &str,
        session: u64,
        members: &[HashedContact],
        replace: bool,
    ) -> Result<Option<AudienceFill>, ConnectorError> {
        let _ = (cred, public, audience_id, session, members, replace);
        Ok(None)
    }
    /// Where the ad account never shows its ads. `Ok(None)`, the default, for a platform
    /// without such a control.
    async fn placement_controls(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Option<PlacementControls>, ConnectorError> {
        let _ = (cred, public);
        Ok(None)
    }
    /// Makes `excluded` the places the ad account never shows its ads; what stands after.
    async fn set_placement_controls(
        &self,
        cred: &Credential,
        public: &Value,
        excluded: &[String],
    ) -> Result<Option<PlacementControls>, ConnectorError> {
        let _ = (cred, public, excluded);
        Ok(None)
    }
    /// Where the provider says ad set `adset_id` is shown now. `Ok(None)`, the default, for a
    /// platform that does not tell.
    async fn applied_placements(
        &self,
        cred: &Credential,
        public: &Value,
        adset_id: &str,
    ) -> Result<Option<AppliedPlacements>, ConnectorError> {
        let _ = (cred, public, adset_id);
        Ok(None)
    }
}

/// The provider adapters this process has. Every getter answers `None` for a provider without
/// that adapter or operation (or while no adapters are wired at all).
pub trait ConnectorRegistry: Send + Sync {
    fn connector(&self, provider: Provider) -> Option<Arc<dyn Connector>>;
    fn oauth(&self, provider: Provider) -> Option<Arc<dyn OAuthProvider>>;
    fn sms(&self, provider: Provider) -> Option<Arc<dyn SmsSender>>;
    fn mail_sender(&self, provider: Provider) -> Option<Arc<dyn MailSender>>;
    fn mailbox_poller(&self, provider: Provider) -> Option<Arc<dyn MailboxPoller>>;
    fn publisher(&self, provider: Provider) -> Option<Arc<dyn Publisher>>;
    fn insights(&self, provider: Provider) -> Option<Arc<dyn InsightsReader>>;
    fn messaging(&self, provider: Provider) -> Option<Arc<dyn MessagingSender>>;
    fn ads(&self, provider: Provider) -> Option<Arc<dyn AdBudgetWriter>>;
    /// Campaign building is offered only by providers that implement it.
    fn ad_campaigns(&self, _provider: Provider) -> Option<Arc<dyn AdCampaignWriter>> {
        None
    }
    fn leadgen(&self, provider: Provider) -> Option<Arc<dyn LeadGenFetcher>>;
    /// Reporting won sales back to the ad platform; `None`, the default, for a provider
    /// without it.
    fn conversions(&self, provider: Provider) -> Option<Arc<dyn ConversionReporter>> {
        let _ = provider;
        None
    }
    fn telephony(&self, provider: Provider) -> Option<Arc<dyn Telephony>>;
    fn consent(&self, provider: Provider) -> Option<Arc<dyn ConsentSync>>;
    fn delivery_reports(&self, provider: Provider) -> Option<Arc<dyn DeliveryReports>>;
    /// Replies and moderation on public items; `None`, the default, for a provider without them.
    fn public(&self, provider: Provider) -> Option<Arc<dyn PublicSurface>> {
        let _ = provider;
        None
    }
    /// The public items' poll; `None`, the default, for a provider without one.
    fn public_poller(&self, provider: Provider) -> Option<Arc<dyn PublicPoller>> {
        let _ = provider;
        None
    }
    /// The read-back of a chat channel's conversations; `None`, the default, for a provider
    /// whose webhooks carry its messages (Meta) or that has no chat channel.
    fn chat_reader(&self, provider: Provider) -> Option<Arc<dyn ChatReader>> {
        let _ = provider;
        None
    }
    /// What wakes an agent at its wake address (`usecases::wake`); `None`, the default, where
    /// nothing may call out to one: the `agent_wake` job then sends nothing.
    fn agent_waker(&self) -> Option<Arc<dyn super::wake::AgentWaker>> {
        None
    }
    /// The model the inbox's automatic replies ask (`usecases::inbox::autoreply`); `None`, the
    /// default, when the platform has none configured: the automatic replies are then off in
    /// every workspace, nothing is scheduled and the panel says so.
    fn reply_model(&self) -> Option<Arc<dyn super::reply_model::ReplyModel>> {
        None
    }
    /// The desk that takes the money of sold modules (`usecases::showcase_sales`); `None`, the
    /// default, while the platform has no store at a payment company: no price can be charged.
    fn payments(&self) -> Option<Arc<dyn super::payments::PaymentDesk>> {
        None
    }
    /// The client of the workspaces' own shops over MCP (`Provider::Mcp`), through which the
    /// automatic replies create an order draft; `None`, the default, where there is none: the
    /// order tool is then never offered.
    fn shop(&self) -> Option<Arc<dyn super::shop::ShopClient>> {
        None
    }
    /// The client a module's attached MCP sources are called through on an agent's behalf
    /// (`usecases::flow_context`): the shop's client by default, given more time where the
    /// platform builds one for longer tool calls.
    fn tools(&self) -> Option<Arc<dyn super::shop::ShopClient>> {
        self.shop()
    }
    /// The model the first-message drafts ask (`usecases::prospects::draft`); `None`, the
    /// default, when the platform has none configured: no draft is made and the message field
    /// stays empty.
    fn draft_model(&self) -> Option<Arc<dyn super::draft_model::DraftModel>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file is fetched only from an address on one of Meta's media hosts, over HTTPS, without
    /// a user, a password or another port; a page or a look-alike is not one.
    #[test]
    fn only_a_media_hosts_address_is_a_files() {
        for yes in [
            "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1",
            "https://cdn.fbsbx.com/v/t59/1.mp4",
            "https://scontent-ams2-1.cdninstagram.com/v/1.jpg",
            "https://video.xx.fbcdn.net:443/v/1.mp4",
            "https://LOOKASIDE.FBSBX.COM/x",
        ] {
            assert!(is_webhook_media_address(yes), "{yes}");
        }
        for no in [
            "https://www.instagram.com/reel/DInvented01/",
            "https://facebook.com/x",
            "http://lookaside.fbsbx.com/x",
            "https://lookaside.fbsbx.com:8443/x",
            "https://user@lookaside.fbsbx.com/x",
            "https://cdninstagram.com/x",
            "https://evilcdninstagram.com/x",
            "https://fbcdn.net.evil.example/x",
            "https://evil.cdn.fbsbx.com/x",
            "",
        ] {
            assert!(!is_webhook_media_address(no), "{no}");
        }
    }

    #[test]
    fn app_secrets_are_masked_in_debug() {
        let meta = MetaApp {
            app_id: "meta-id".into(),
            app_secret: "meta-secret-value".into(),
            verify_token: "verify-token-value".into(),
            login_config_id: Some("cfg-1".into()),
            whatsapp_config_id: None,
            instagram_config_id: None,
            graph_version: Some("v19.0".into()),
            comment_scopes: false,
        };
        let instagram = InstagramApp {
            app_id: "ig-id".into(),
            app_secret: "ig-secret-value".into(),
            comment_scopes: false,
            message_scopes: false,
        };
        let x = XApp {
            client_id: "x-id".into(),
            client_secret: "x-secret-value".into(),
            ad_scopes: false,
        };
        let tiktok = TiktokApp {
            client_key: "tt-key".into(),
            client_secret: "tt-secret-value".into(),
        };
        let linkedin = LinkedinApp {
            client_id: "li-id".into(),
            client_secret: "li-secret-value".into(),
            organization_scopes: true,
            ad_scopes: true,
            api_version: Some("202610".into()),
        };
        let printed = format!(
            "{meta:?} {instagram:?} {x:?} {tiktok:?} {linkedin:?} {:?} {:?} {:?}",
            OAuthApp::Meta(meta.clone()),
            OAuthApp::Tiktok(tiktok.clone()),
            OAuthApp::Linkedin(linkedin.clone())
        );
        for secret in [
            "meta-secret-value",
            "verify-token-value",
            "ig-secret-value",
            "x-secret-value",
            "tt-secret-value",
            "li-secret-value",
        ] {
            assert!(!printed.contains(secret), "{printed}");
        }
        for public in [
            "meta-id", "cfg-1", "v19.0", "ig-id", "x-id", "tt-key", "li-id", "202610",
        ] {
            assert!(printed.contains(public), "{printed}");
        }
        assert_eq!(OAuthApp::Tiktok(tiktok).client_id(), "tt-key");
        assert_eq!(
            OAuthApp::Linkedin(linkedin).client_secret(),
            "li-secret-value"
        );
        assert_eq!(OAuthApp::X(x).client_id(), "x-id");
        assert_eq!(
            OAuthApp::Instagram(instagram).client_secret(),
            "ig-secret-value"
        );
        assert_eq!(OAuthApp::Meta(meta).client_id(), "meta-id");
    }

    #[test]
    fn app_debug_shows_the_scope_flags() {
        let meta = MetaApp {
            app_id: "meta-id".into(),
            app_secret: "meta-secret-value".into(),
            verify_token: "verify-token-value".into(),
            login_config_id: None,
            whatsapp_config_id: None,
            instagram_config_id: None,
            graph_version: None,
            comment_scopes: true,
        };
        let instagram = InstagramApp {
            app_id: "ig-id".into(),
            app_secret: "ig-secret-value".into(),
            comment_scopes: false,
            message_scopes: true,
        };
        let printed = format!("{meta:?} {instagram:?}");
        assert!(printed.contains("comment_scopes: true"), "{printed}");
        assert!(printed.contains("comment_scopes: false"), "{printed}");
        assert!(printed.contains("message_scopes: true"), "{printed}");
        for secret in ["meta-secret-value", "verify-token-value", "ig-secret-value"] {
            assert!(!printed.contains(secret), "{printed}");
        }
    }

    fn envelope() -> PublicEnvelope {
        PublicEnvelope {
            kind: PublicKind::Comment,
            account_id: "17841400000000001".into(),
            external_id: "18000000000000002".into(),
            parent_external_id: Some("18000000000000001".into()),
            root_external_id: "18000000000000001".into(),
            status: EnvelopeStatus::Open,
            author: EnvelopeAuthor {
                id: Some("17841400000000009".into()),
                name: Some("a.customer".into()),
                is_self: false,
            },
            text: "Fiyatı nedir?".into(),
            created_at: time::macros::datetime!(2026-10-30 09:15 UTC),
            deadline: Some(time::macros::datetime!(2026-10-31 09:15 UTC)),
            live: true,
            subject: Some(EnvelopeSubject {
                kind: jt_inbox::SubjectKind::Post,
                external_id: "17900000000000001".into(),
                title: "Yeni sezon".into(),
                url: Some("https://www.instagram.example/p/abc/".into()),
                image_url: None,
                facts: serde_json::json!({ "media_product_type": "FEED" }),
            }),
            answer: Some(EnvelopeAnswer {
                text: "Merhaba".into(),
                at: Some(time::macros::datetime!(2026-10-30 10:00 UTC)),
            }),
            rejection: Some(EnvelopeRejection {
                reason: "contains a link".into(),
                at: None,
            }),
        }
    }

    #[test]
    fn envelope_round_trips_through_a_payload() {
        let provider_item = serde_json::json!({ "id": "18000000000000002", "from": {} });
        let payload = envelope().into_payload(provider_item.clone());
        assert_eq!(payload["provider_item"], provider_item);
        assert_eq!(payload["public"]["kind"], "comment");
        assert_eq!(payload["public"]["status"], "open");
        assert_eq!(payload["public"]["created_at"], "2026-10-30T09:15:00Z");
        assert_eq!(payload["public"]["subject"]["kind"], "post");
        assert_eq!(
            payload.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["provider_item", "public"]
        );
        assert_eq!(PublicEnvelope::from_payload(&payload), Some(envelope()));

        // The optional parts read as absent when left out.
        let bare = serde_json::json!({ "public": {
            "kind": "comment", "account_id": "123456", "external_id": "c-1",
            "root_external_id": "c-1", "status": "answered", "author": {},
            "text": "Bedeni var mı?", "created_at": "2026-10-30T09:15:00Z",
        }});
        let read = PublicEnvelope::from_payload(&bare).unwrap();
        assert_eq!(read.kind, PublicKind::Comment);
        assert_eq!(read.status, EnvelopeStatus::Answered);
        assert_eq!(read.author, EnvelopeAuthor::default());
        assert_eq!(
            (
                read.parent_external_id,
                read.deadline,
                read.live,
                read.subject,
                read.answer,
                read.rejection
            ),
            (None, None, false, None, None, None)
        );
        for (status, key) in [
            (EnvelopeStatus::Open, "open"),
            (EnvelopeStatus::Edited, "edited"),
            (EnvelopeStatus::Removed, "removed"),
            (EnvelopeStatus::Answered, "answered"),
            (EnvelopeStatus::Pending, "pending"),
            (EnvelopeStatus::Rejected, "rejected"),
            (EnvelopeStatus::Expired, "expired"),
        ] {
            assert_eq!(serde_json::to_value(status).unwrap(), key);
        }
    }

    #[test]
    fn envelope_from_payload_ignores_unknown_fields() {
        let mut payload = envelope().into_payload(Value::Null);
        payload["public"]["future_field"] = serde_json::json!(1);
        payload["public"]["author"]["avatar"] = serde_json::json!("x");
        payload["public"]["subject"]["price"] = serde_json::json!(450);
        payload["occurred_at"] = serde_json::json!("2026-10-30T09:15:00Z");
        assert_eq!(PublicEnvelope::from_payload(&payload), Some(envelope()));
    }

    #[test]
    fn envelope_requires_its_identity_fields() {
        let payload = envelope().into_payload(Value::Null);
        for field in [
            "kind",
            "account_id",
            "external_id",
            "root_external_id",
            "status",
            "author",
            "text",
            "created_at",
        ] {
            let mut missing = payload.clone();
            missing["public"].as_object_mut().unwrap().remove(field);
            assert_eq!(PublicEnvelope::from_payload(&missing), None, "{field}");
        }
        for (field, value) in [
            ("account_id", serde_json::json!("  ")),
            ("external_id", serde_json::json!("")),
            ("root_external_id", serde_json::json!(" ")),
            ("parent_external_id", serde_json::json!("")),
            ("external_id", serde_json::json!("9".repeat(513))),
            ("kind", serde_json::json!("review")),
            ("status", serde_json::json!("deleted")),
            ("created_at", serde_json::json!("yesterday")),
        ] {
            let mut wrong = payload.clone();
            wrong["public"][field] = value;
            assert_eq!(PublicEnvelope::from_payload(&wrong), None, "{field}");
        }
        let mut longest = payload.clone();
        longest["public"]["external_id"] = serde_json::json!("9".repeat(512));
        assert!(PublicEnvelope::from_payload(&longest).is_some());
        assert_eq!(
            PublicEnvelope::from_payload(&serde_json::json!({ "messaging": {} })),
            None
        );
        assert_eq!(PublicEnvelope::from_payload(&Value::Null), None);
    }

    #[test]
    fn delivery_statuses_read_back_from_json() {
        let statuses = vec![
            DeliveryStatus {
                job_id: "17000000000000000000000001".into(),
                recipient: "905000000001".into(),
                status: DeliveryState::Delivered,
                at: Some(time::macros::datetime!(2026-10-23 09:15 UTC)),
                raw_code: "1".into(),
            },
            DeliveryStatus {
                job_id: "17000000000000000000000002".into(),
                recipient: "905000000002".into(),
                status: DeliveryState::Unknown("99".into()),
                at: None,
                raw_code: "99".into(),
            },
        ];
        let json = serde_json::to_value(&statuses).unwrap();
        assert_eq!(json[0]["status"], "delivered");
        assert_eq!(json[0]["at"], "2026-10-23T09:15:00Z");
        assert_eq!(json[1]["status"], serde_json::json!({ "unknown": "99" }));
        let back: Vec<DeliveryStatus> = serde_json::from_value(json).unwrap();
        assert_eq!(back, statuses);
    }

    #[test]
    fn publish_request_media_bytes_are_never_serialised() {
        let request = PublishRequest {
            alt_texts: Vec::new(),
            ai_generated: false,
            text: "Merhaba".into(),
            media_urls: vec![Url::parse("https://cdn.test/a.png").unwrap()],
            link: None,
            media: vec![MediaUpload {
                bytes: vec![0x89, b'P', b'N', b'G', 1, 2, 3],
                mime: "image/png".into(),
                filename: "a.png".into(),
            }],
            privacy: None,
            tiktok: None,
            format: None,
            media_mimes: vec![],
            extras: Default::default(),
            cover: None,
            trial: false,
        };
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "text": "Merhaba",
                "media_urls": ["https://cdn.test/a.png"],
                "link": null,
            })
        );
        // Read back, it carries no bytes: they are supplied again where they are needed.
        let back: PublishRequest = serde_json::from_value(json).unwrap();
        assert!(back.media.is_empty());
        assert_eq!(back.text, request.text);
        assert_eq!(PublishRequest::default().media, vec![]);
    }

    #[test]
    fn media_upload_debug_shows_its_size_not_its_bytes() {
        let media = MediaUpload {
            bytes: vec![7; 4096],
            mime: "image/jpeg".into(),
            filename: "photo.jpg".into(),
        };
        let printed = format!("{media:?}");
        assert!(printed.contains("4096"), "{printed}");
        assert!(printed.contains("image/jpeg"), "{printed}");
        assert!(printed.contains("photo.jpg"), "{printed}");
        assert!(!printed.contains("7, 7"), "{printed}");
    }

    #[test]
    fn an_asset_debug_masks_its_credential() {
        let asset = Asset {
            kind_key: "facebook_page".into(),
            external_id: "page-1".into(),
            name: "Kahve".into(),
            credential: Credential::PageToken {
                page_id: "page-1".into(),
                token: "EAAB-page-token".into(),
            },
            public: serde_json::json!({ "name": "Kahve" }),
        };
        let printed = format!("{asset:?}");
        assert!(!printed.contains("EAAB-page-token"), "{printed}");
        assert!(printed.contains("page-1"), "{printed}");
        assert!(printed.contains("credential: ***"), "{printed}");
    }

    #[test]
    fn an_asset_is_shown_only_through_its_public_facts() {
        let asset = Asset {
            kind_key: "facebook_page".into(),
            external_id: "page-1".into(),
            name: "Kahve".into(),
            credential: Credential::PageToken {
                page_id: "page-1".into(),
                token: "EAAB-page-token".into(),
            },
            public: serde_json::json!({ "category": "Cafe" }),
        };
        let public = asset.public_facts();
        assert_eq!(
            public,
            AssetPublic {
                kind_key: "facebook_page".into(),
                external_id: "page-1".into(),
                name: "Kahve".into(),
                public: serde_json::json!({ "category": "Cafe" }),
            }
        );
        let json = serde_json::to_value(&public).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "kind_key": "facebook_page",
                "external_id": "page-1",
                "name": "Kahve",
                "public": { "category": "Cafe" },
            })
        );
        assert!(!json.to_string().contains("EAAB"), "{json}");
        let back: AssetPublic = serde_json::from_value(json).unwrap();
        assert_eq!(back, public);
    }
}

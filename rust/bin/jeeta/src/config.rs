//! The binary's configuration: `JEETA_*` environment variables, read once at start after
//! `rust/.env` (or `./.env`) is loaded when present.
//!
//! Every error names the variable it is about and never repeats a secret's value. Optional
//! variables that are set but empty count as unset, so `.env.example` can list them blank.
//!
//! **Provider apps.** The platform's own OAuth apps (Meta, Instagram, X) and its public address
//! are platform configuration ([`EnvPlatformApps`]), never per tenant. Each app is optional, but
//! an app is configured only as a whole: its id and its secret together (the Meta app also needs
//! its webhook verify token), and a half-configured app stops the start, naming the variable that
//! is missing. Whenever any app is configured, the public address ([`PUBLIC_BASE_URL`]) is
//! required: OAuth redirect URIs and webhook URLs are built from it.

use std::collections::HashMap;
use std::env::VarError;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use axum::http::uri::Authority;
use jt_app::ports::connectors::{
    AccountMailbox, GoogleApp, InstagramApp, LinkedinApp, MetaApp, MicrosoftApp, PlatformAppConfig,
    TiktokAdsApp, TiktokApp, TiktokDmApp, Url, XApp,
};
use tracing_subscriber::EnvFilter;

/// The application's PostgreSQL URL (required).
pub const PRICE_MINOR: &str = "JEETA_PRICE_MINOR";
pub const PRICE_CURRENCY: &str = "JEETA_PRICE_CURRENCY";
pub const BANK_INSTRUCTIONS: &str = "JEETA_BANK_INSTRUCTIONS";
pub const METRICS_TOKEN: &str = "JEETA_METRICS_TOKEN";
pub const WAL_ARCHIVE_DIR: &str = "JEETA_WAL_ARCHIVE_DIR";
pub const RECOVERY_STATUS_DIR: &str = "JEETA_RECOVERY_STATUS_DIR";
pub const DATABASE_URL: &str = "JEETA_DATABASE_URL";
/// The HTTP listen address, `ip:port` (default [`DEFAULT_BIND`]).
pub const BIND: &str = "JEETA_BIND";
/// The built panel's directory (optional).
pub const FILES_DIR: &str = "JEETA_FILES_DIR";
pub const PANEL_DIR: &str = "JEETA_PANEL_DIR";
/// Whether the session cookies carry `Secure` (default `true`).
pub const COOKIE_SECURE: &str = "JEETA_COOKIE_SECURE";
/// 64 hex characters (32 bytes), required; the sealing key from M1 on.
pub const SECRET_KEY: &str = "JEETA_SECRET_KEY";
/// Public `host[:port]` values the MCP endpoint accepts in `Host`, comma-separated.
pub const ALLOWED_HOSTS: &str = "JEETA_ALLOWED_HOSTS";
/// An optional restriction of the MCP endpoint's OAuth clients (`jt_app::usecases::mcp_oauth`)
/// to the hosts serving their Client ID Metadata Documents: comma-separated public host names.
/// Unset (the default), any client whose document is at an `https` URL on a public host name may
/// ask, as Claude does; set, only a document on one of these hosts is accepted as a client's
/// identity, and the egress client that fetches them reaches nothing else.
pub const OAUTH_CLIENT_HOSTS: &str = "JEETA_OAUTH_CLIENT_HOSTS";
/// An optional, tighter restriction: the exact `client_id` URLs of the MCP endpoint's OAuth
/// clients, comma-separated. When set, only those are clients, nothing else is ever fetched, and
/// [`OAUTH_CLIENT_HOSTS`] is not used (e.g.
/// `https://claude.ai/oauth/mcp-oauth-client-metadata`).
pub const OAUTH_CLIENT_IDS: &str = "JEETA_OAUTH_CLIENT_IDS";
/// Explicit sole-operator recovery; requires both bootstrap credentials.
pub const BOOTSTRAP_RESET: &str = "JEETA_PLATFORM_BOOTSTRAP_RESET";
/// The first platform operator's email; set together with [`BOOTSTRAP_PASSWORD`].
pub const BOOTSTRAP_EMAIL: &str = "JEETA_PLATFORM_BOOTSTRAP_EMAIL";
/// The first platform operator's password; set together with [`BOOTSTRAP_EMAIL`].
pub const BOOTSTRAP_PASSWORD: &str = "JEETA_PLATFORM_BOOTSTRAP_PASSWORD";
/// The API key `jeeta mcp-stdio` acts as.
pub const STDIO_API_KEY: &str = "JEETA_STDIO_API_KEY";
/// The tracing filter (default [`DEFAULT_LOG`]).
pub const LOG: &str = "JEETA_LOG";
/// `compact` (default) or `json`.
pub const LOG_FORMAT: &str = "JEETA_LOG_FORMAT";
/// The Sentry project errors and panics are reported to (blank: nothing is sent); read at start
/// by `main` through `ops::sentry_dsn`.
pub const SENTRY_DSN: &str = "JEETA_SENTRY_DSN";
/// Whether the database role may be a superuser or have `BYPASSRLS` (default `false`; local
/// development only).
pub const ALLOW_SUPERUSER: &str = "JEETA_ALLOW_SUPERUSER";
/// Whether a binary built with `jt_outbound`'s `test-loopback` feature may start (`1` or `true`;
/// default off; local testing only).
pub const ALLOW_TEST_LOOPBACK: &str = "JEETA_ALLOW_TEST_LOOPBACK";
/// Whether `jeeta serve` runs the scheduled jobs (default `true`).
pub const JOBS_ENABLED: &str = "JEETA_JOBS_ENABLED";
/// The platform's Meta app id (Facebook Login, the Graph API, the Meta webhooks).
pub const META_APP_ID: &str = "JEETA_META_APP_ID";
/// The Meta app's secret; set together with [`META_APP_ID`].
pub const META_APP_SECRET: &str = "JEETA_META_APP_SECRET";
/// The token Meta echoes when it verifies the webhook URL; required with the Meta app.
pub const META_VERIFY_TOKEN: &str = "JEETA_META_VERIFY_TOKEN";
/// The Facebook Login for Business configuration id (optional; scopes are asked otherwise).
pub const META_LOGIN_CONFIG_ID: &str = "JEETA_META_LOGIN_CONFIG_ID";
/// The WhatsApp embedded signup configuration id (optional).
pub const META_WHATSAPP_CONFIG_ID: &str = "JEETA_META_WHATSAPP_CONFIG_ID";
/// The Instagram Unified Login configuration id (optional): when set, Instagram accounts sign in
/// through it wherever Instagram Login would have been used. Requires the Meta app.
pub const META_INSTAGRAM_CONFIG_ID: &str = "JEETA_META_INSTAGRAM_CONFIG_ID";
/// The Graph API version, `v` and two numbers (default [`jt_meta::DEFAULT_GRAPH_VERSION`]).
pub const META_GRAPH_VERSION: &str = "JEETA_META_GRAPH_VERSION";
/// Whether Facebook Login flows ask for the comment scopes (`1`/`true`; default off): set once
/// Meta's App Review granted them. Requires the Meta app.
pub const META_COMMENT_SCOPES: &str = "JEETA_META_COMMENT_SCOPES";
/// The platform's Instagram app id (Instagram Login).
pub const INSTAGRAM_APP_ID: &str = "JEETA_INSTAGRAM_APP_ID";
/// The Instagram app's secret; set together with [`INSTAGRAM_APP_ID`].
pub const INSTAGRAM_APP_SECRET: &str = "JEETA_INSTAGRAM_APP_SECRET";
/// Whether Instagram Login flows ask for the comment scopes (`1`/`true`; default off): set once
/// Meta's App Review granted them. Requires the Instagram app.
pub const INSTAGRAM_COMMENT_SCOPES: &str = "JEETA_INSTAGRAM_COMMENT_SCOPES";
/// Whether Instagram Login flows ask for the direct-message permission,
/// `instagram_business_manage_messages` (`1`/`true`; default off): set once the Instagram product
/// offers it in Meta's app dashboard (Instagram refuses a whole sign-in that asks for a permission
/// the app is not set up for). It lets an Instagram Login account's direct messages
/// (`instagram_dm`) connect without a Facebook Page. Requires the Instagram app.
pub const INSTAGRAM_MESSAGE_SCOPES: &str = "JEETA_INSTAGRAM_MESSAGE_SCOPES";
/// The platform's X app (OAuth 2.0 confidential client) id.
pub const X_CLIENT_ID: &str = "JEETA_X_CLIENT_ID";
/// The X app's client secret; set together with [`X_CLIENT_ID`].
pub const X_CLIENT_SECRET: &str = "JEETA_X_CLIENT_SECRET";
/// Whether X flows ask for the ad scopes (`1`/`true`; default off): set once X gave the app
/// access to its Ads API, which enables `x_ads` connections. Requires the X app.
pub const X_AD_SCOPES: &str = "JEETA_X_AD_SCOPES";
/// The platform's TikTok app (Login Kit, Content Posting API) client key.
pub const TIKTOK_CLIENT_KEY: &str = "JEETA_TIKTOK_CLIENT_KEY";
/// The TikTok app's client secret; set together with [`TIKTOK_CLIENT_KEY`].
pub const TIKTOK_CLIENT_SECRET: &str = "JEETA_TIKTOK_CLIENT_SECRET";
/// The platform's TikTok for Business app (the Marketing API, for ad accounts): its app id. It is
/// another app than the TikTok app above, registered at TikTok's API for Business portal.
pub const TIKTOK_ADS_APP_ID: &str = "JEETA_TIKTOK_ADS_APP_ID";
/// The TikTok for Business app's secret; set together with [`TIKTOK_ADS_APP_ID`].
pub const TIKTOK_ADS_SECRET: &str = "JEETA_TIKTOK_ADS_SECRET";
/// The platform's TikTok Business Messaging app (a TikTok for Business developer app TikTok
/// granted Business Messaging access): its app id. Configured apart from the two apps above (it
/// may hold the same values as the ads app when TikTok granted that app Business Messaging).
/// Without it, `tiktok_dm` cannot be connected and `/hooks/tiktok_dm` takes nothing.
pub const TIKTOK_DM_APP_ID: &str = "JEETA_TIKTOK_DM_APP_ID";
/// The TikTok Business Messaging app's secret; set together with [`TIKTOK_DM_APP_ID`]. It also
/// checks the signature of that app's webhooks, when TikTok signs them.
pub const TIKTOK_DM_SECRET: &str = "JEETA_TIKTOK_DM_SECRET";
/// The platform's LinkedIn app (Sign In with LinkedIn using OpenID Connect, Share on LinkedIn)
/// client id.
pub const LINKEDIN_CLIENT_ID: &str = "JEETA_LINKEDIN_CLIENT_ID";
/// The LinkedIn app's client secret; set together with [`LINKEDIN_CLIENT_ID`].
pub const LINKEDIN_CLIENT_SECRET: &str = "JEETA_LINKEDIN_CLIENT_SECRET";
/// Whether LinkedIn flows ask for the organization scopes (`1`/`true`; default off): set once
/// LinkedIn approved the Community Management API for the app, which enables `linkedin_page`
/// connections. Requires the LinkedIn app.
pub const LINKEDIN_ORG_SCOPES: &str = "JEETA_LINKEDIN_ORG_SCOPES";
/// Whether LinkedIn flows ask for the ad scopes (`1`/`true`; default off): set once LinkedIn
/// approved the Advertising API for the app, which enables `linkedin_ads` connections. Requires
/// the LinkedIn app.
pub const LINKEDIN_AD_SCOPES: &str = "JEETA_LINKEDIN_AD_SCOPES";
/// The `LinkedIn-Version` of the REST API calls, `YYYYMM` (default
/// [`jt_linkedin::DEFAULT_API_VERSION`]). Requires the LinkedIn app.
pub const LINKEDIN_API_VERSION: &str = "JEETA_LINKEDIN_API_VERSION";
/// The platform's Google app: the OAuth client id of the Google Cloud project whose Google Ads
/// API access level the calls run under (no developer token is sent any more; design
/// 2026-11-11 §3.1).
pub const GOOGLE_CLIENT_ID: &str = "JEETA_GOOGLE_CLIENT_ID";
/// The Google app's client secret; set together with [`GOOGLE_CLIENT_ID`].
pub const GOOGLE_CLIENT_SECRET: &str = "JEETA_GOOGLE_CLIENT_SECRET";
/// The platform's Microsoft app (an Entra ID app registration for any organization's and personal
/// accounts): Outlook, Hotmail and Microsoft 365 mailboxes sign in with it. Its redirect URI is
/// `{public base URL}/oauth/callback/microsoft_mail`.
pub const MICROSOFT_CLIENT_ID: &str = "JEETA_MICROSOFT_CLIENT_ID";
/// The Microsoft app's client secret; set together with [`MICROSOFT_CLIENT_ID`].
pub const MICROSOFT_CLIENT_SECRET: &str = "JEETA_MICROSOFT_CLIENT_SECRET";
/// Where the panel is reached from outside (`https://host[:port]`), for OAuth redirect URIs and
/// webhook URLs; required whenever a provider app is configured.
pub const PUBLIC_BASE_URL: &str = "JEETA_PUBLIC_BASE_URL";
/// The former platform switch for outreach (spec 2026-10-30-leads-pool-outreach-design.md D24).
/// Retired on the owner's word (2026-12-15: "avukat cevap verene kadar şeyi kaldır tamamen"):
/// outreach is always on and the variable is no longer read; a value left in an env file is
/// ignored (the start log says so).
pub const OUTREACH_ENABLED: &str = "JEETA_OUTREACH_ENABLED";
/// The accounts that answer for what goes on the showcase (`usecases::showcase`): the email
/// addresses they sign in with, separated by commas. Optional: unset, nobody reviews and no
/// offered module is listed.
pub const SHOWCASE_REVIEWERS: &str = "JEETA_SHOWCASE_REVIEWERS";
/// The platform switch for TikTok videos sent as `PULL_FROM_URL`: `1` or `true` turns it on;
/// unset, blank, `0` or `false` keeps it off (the default, videos uploaded as `FILE_UPLOAD`); any
/// other value is a configuration error and the server does not start. Turned on only once the file store's public host (`JEETA_PUBLIC_BASE_URL`'s)
/// is verified for the TikTok app in TikTok's developer portal (`docs/operations/tiktok.md` §7).
pub const TIKTOK_VIDEO_PULL: &str = "JEETA_TIKTOK_VIDEO_PULL";
/// The platform's Claude API key, for the inbox's automatic replies (`usecases::inbox::autoreply`,
/// `jt_claude`). Optional: unset, the automatic replies are off in every workspace and the panel
/// says so. A secret: never logged, wiped from memory when dropped.
pub const ANTHROPIC_API_KEY: &str = "JEETA_ANTHROPIC_API_KEY";
/// The platform's PayTR store, by which the showcase's modules are paid for: its number. Set with
/// [`PAYTR_MERCHANT_KEY`] and [`PAYTR_MERCHANT_SALT`], or no module can be offered for a price.
pub const PAYTR_MERCHANT_ID: &str = "JEETA_PAYTR_MERCHANT_ID";
/// The PayTR store's key.
pub const PAYTR_MERCHANT_KEY: &str = "JEETA_PAYTR_MERCHANT_KEY";
/// The PayTR store's salt.
pub const PAYTR_MERCHANT_SALT: &str = "JEETA_PAYTR_MERCHANT_SALT";
/// Whether payments are PayTR's test payments (`1` or `true`), in which no money moves.
pub const PAYTR_TEST: &str = "JEETA_PAYTR_TEST";
/// The secret this server shares with the Worker Store modules run in (`cloud/modules`); without
/// it they run in the closed box on this server.
pub const MODULES_KEY: &str = "JEETA_MODULES_KEY";
/// The model the automatic replies ask; [`jt_claude::DEFAULT_MODEL`] when unset. Only a model
/// `jt_claude` has prices for is taken (the cost is recorded and capped per workspace).
pub const AUTOREPLY_MODEL: &str = "JEETA_AUTOREPLY_MODEL";

/// The platform's own mailbox, which sends account mail (password reset links): its SMTP host.
/// Optional; set together with [`ACCOUNT_MAIL_USERNAME`] and [`ACCOUNT_MAIL_PASSWORD`], and then
/// [`PUBLIC_BASE_URL`] is required (the links are built from it). Unset, nobody can ask for a
/// reset link and the panel says so.
pub const ACCOUNT_MAIL_HOST: &str = "JEETA_ACCOUNT_MAIL_HOST";
/// The mailbox's SMTP port: `465` (implicit TLS, the default) or `587` (STARTTLS).
pub const ACCOUNT_MAIL_PORT: &str = "JEETA_ACCOUNT_MAIL_PORT";
/// The mailbox's SMTP user name.
pub const ACCOUNT_MAIL_USERNAME: &str = "JEETA_ACCOUNT_MAIL_USERNAME";
/// The mailbox's SMTP password (an app password). A secret: never logged.
pub const ACCOUNT_MAIL_PASSWORD: &str = "JEETA_ACCOUNT_MAIL_PASSWORD";
/// The `From` address; the user name when unset (it must then be an address).
pub const ACCOUNT_MAIL_FROM: &str = "JEETA_ACCOUNT_MAIL_FROM";
/// The `From` display name; `Jeeta` when unset.
pub const ACCOUNT_MAIL_FROM_NAME: &str = "JEETA_ACCOUNT_MAIL_FROM_NAME";

/// Every variable the binary reads.
const VARS: &[&str] = &[
    PRICE_MINOR,
    PRICE_CURRENCY,
    BANK_INSTRUCTIONS,
    METRICS_TOKEN,
    RECOVERY_STATUS_DIR,
    WAL_ARCHIVE_DIR,
    DATABASE_URL,
    BIND,
    PANEL_DIR,
    FILES_DIR,
    COOKIE_SECURE,
    SECRET_KEY,
    ALLOWED_HOSTS,
    OAUTH_CLIENT_HOSTS,
    OAUTH_CLIENT_IDS,
    BOOTSTRAP_RESET,
    BOOTSTRAP_EMAIL,
    BOOTSTRAP_PASSWORD,
    STDIO_API_KEY,
    LOG,
    LOG_FORMAT,
    SENTRY_DSN,
    ALLOW_SUPERUSER,
    ALLOW_TEST_LOOPBACK,
    JOBS_ENABLED,
    META_APP_ID,
    META_APP_SECRET,
    META_VERIFY_TOKEN,
    META_LOGIN_CONFIG_ID,
    META_WHATSAPP_CONFIG_ID,
    META_INSTAGRAM_CONFIG_ID,
    META_GRAPH_VERSION,
    META_COMMENT_SCOPES,
    INSTAGRAM_APP_ID,
    INSTAGRAM_APP_SECRET,
    INSTAGRAM_COMMENT_SCOPES,
    INSTAGRAM_MESSAGE_SCOPES,
    X_CLIENT_ID,
    X_CLIENT_SECRET,
    X_AD_SCOPES,
    TIKTOK_CLIENT_KEY,
    TIKTOK_CLIENT_SECRET,
    TIKTOK_ADS_APP_ID,
    TIKTOK_ADS_SECRET,
    TIKTOK_DM_APP_ID,
    TIKTOK_DM_SECRET,
    LINKEDIN_CLIENT_ID,
    LINKEDIN_CLIENT_SECRET,
    LINKEDIN_ORG_SCOPES,
    LINKEDIN_AD_SCOPES,
    LINKEDIN_API_VERSION,
    GOOGLE_CLIENT_ID,
    GOOGLE_CLIENT_SECRET,
    MICROSOFT_CLIENT_ID,
    MICROSOFT_CLIENT_SECRET,
    PUBLIC_BASE_URL,
    TIKTOK_VIDEO_PULL,
    SHOWCASE_REVIEWERS,
    ANTHROPIC_API_KEY,
    PAYTR_MERCHANT_ID,
    PAYTR_MERCHANT_KEY,
    PAYTR_MERCHANT_SALT,
    PAYTR_TEST,
    MODULES_KEY,
    AUTOREPLY_MODEL,
    ACCOUNT_MAIL_HOST,
    ACCOUNT_MAIL_PORT,
    ACCOUNT_MAIL_USERNAME,
    ACCOUNT_MAIL_PASSWORD,
    ACCOUNT_MAIL_FROM,
    ACCOUNT_MAIL_FROM_NAME,
];

pub const DEFAULT_BIND: &str = "127.0.0.1:8080";
/// `info`, with rmcp held to warnings: rmcp logs every new MCP session id at `info`, and a
/// session id must not reach the logs.
pub const DEFAULT_LOG: &str = "info,rmcp=warn";
/// What every log filter ends with, the operator's own (`JEETA_LOG`) included: rmcp held to
/// warnings. Besides session ids at `info`, rmcp logs whole requests at `debug`, a tool call's
/// arguments among them (a phone's typed text and shell arguments). Given last, it replaces any
/// directive the operator gave for `rmcp` itself; `ops::install_tracing` also caps every `rmcp::*`
/// target at warnings, whatever the filter says.
pub const RMCP_CAP: &str = "rmcp=warn";

/// The env files tried in order; the first that exists is loaded (from the repository root, or
/// from `rust/` itself).
const DOTENV_FILES: &[&str] = &["rust/.env", ".env"];

/// A variable that is missing or unusable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    /// The variable's name.
    pub var: &'static str,
    /// What is wrong with it, without its value when it is a secret.
    pub problem: String,
}

impl ConfigError {
    fn new(var: &'static str, problem: impl Into<String>) -> ConfigError {
        ConfigError {
            var,
            problem: problem.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.var, self.problem)
    }
}

impl std::error::Error for ConfigError {}

/// The 32-byte key of [`SECRET_KEY`]: the master key from which the secret box derives each
/// workspace's sealing key. `Debug` masks it.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretKey([u8; 32]);

impl SecretKey {
    /// The key's bytes.
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(***)")
    }
}

/// The first platform operator, created at start when none exists yet. `Debug` masks the
/// password.
#[derive(Clone, PartialEq, Eq)]
pub struct Bootstrap {
    pub email: String,
    pub password: String,
}

impl fmt::Debug for Bootstrap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bootstrap")
            .field("email", &self.email)
            .field("password", &"***")
            .finish()
    }
}

/// The platform's provider apps and its public address, read from the environment once at start
/// ([`Config::from_map`]); what the use cases see through [`PlatformAppConfig`]. An app that is
/// not configured is `None`, and the kinds it serves cannot be connected by OAuth. `Debug` masks
/// every secret (the apps' own `Debug` does).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EnvPlatformApps {
    meta: Option<MetaApp>,
    instagram: Option<InstagramApp>,
    x: Option<XApp>,
    tiktok: Option<TiktokApp>,
    tiktok_ads: Option<TiktokAdsApp>,
    tiktok_dm: Option<TiktokDmApp>,
    linkedin: Option<LinkedinApp>,
    google: Option<GoogleApp>,
    microsoft: Option<MicrosoftApp>,
    public_base_url: Option<Url>,
    /// [`TIKTOK_VIDEO_PULL`].
    tiktok_video_pull: bool,
    /// [`SHOWCASE_REVIEWERS`].
    showcase_reviewers: Vec<String>,
    /// [`ACCOUNT_MAIL_HOST`] and the variables beside it.
    account_mailbox: Option<AccountMailbox>,
}

impl EnvPlatformApps {
    /// The keys of the configured apps, for the start log: `meta`, `instagram`, `x`, `tiktok`,
    /// `tiktok_ads`, `tiktok_dm`, `linkedin`, `google`, `microsoft`.
    pub fn configured(&self) -> Vec<&'static str> {
        [
            ("meta", self.meta.is_some()),
            ("instagram", self.instagram.is_some()),
            ("x", self.x.is_some()),
            ("tiktok", self.tiktok.is_some()),
            ("tiktok_ads", self.tiktok_ads.is_some()),
            ("tiktok_dm", self.tiktok_dm.is_some()),
            ("linkedin", self.linkedin.is_some()),
            ("google", self.google.is_some()),
            ("microsoft", self.microsoft.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, on)| on.then_some(name))
        .collect()
    }
}

impl fmt::Debug for EnvPlatformApps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvPlatformApps")
            .field("meta", &self.meta)
            .field("instagram", &self.instagram)
            .field("x", &self.x)
            .field("tiktok", &self.tiktok)
            .field("tiktok_ads", &self.tiktok_ads)
            .field("tiktok_dm", &self.tiktok_dm)
            .field("linkedin", &self.linkedin)
            .field("google", &self.google)
            .field("microsoft", &self.microsoft)
            .field(
                "public_base_url",
                &self.public_base_url.as_ref().map(Url::as_str),
            )
            .field("tiktok_video_pull", &self.tiktok_video_pull)
            .field("showcase_reviewers", &self.showcase_reviewers.len())
            .field("account_mailbox", &self.account_mailbox)
            .finish()
    }
}

impl PlatformAppConfig for EnvPlatformApps {
    fn meta_app(&self) -> Option<MetaApp> {
        self.meta.clone()
    }

    fn instagram_app(&self) -> Option<InstagramApp> {
        self.instagram.clone()
    }

    fn x_app(&self) -> Option<XApp> {
        self.x.clone()
    }

    fn tiktok_app(&self) -> Option<TiktokApp> {
        self.tiktok.clone()
    }

    fn tiktok_ads_app(&self) -> Option<TiktokAdsApp> {
        self.tiktok_ads.clone()
    }

    fn tiktok_dm_app(&self) -> Option<TiktokDmApp> {
        self.tiktok_dm.clone()
    }

    fn linkedin_app(&self) -> Option<LinkedinApp> {
        self.linkedin.clone()
    }

    fn google_app(&self) -> Option<GoogleApp> {
        self.google.clone()
    }

    fn microsoft_app(&self) -> Option<MicrosoftApp> {
        self.microsoft.clone()
    }

    fn public_base_url(&self) -> Option<Url> {
        self.public_base_url.clone()
    }

    /// Always on: the switch is retired ([`OUTREACH_ENABLED`]).
    fn outreach_enabled(&self) -> bool {
        true
    }

    fn showcase_reviewers(&self) -> Vec<String> {
        self.showcase_reviewers.clone()
    }

    fn tiktok_video_pull(&self) -> bool {
        self.tiktok_video_pull
    }

    fn account_mailbox(&self) -> Option<AccountMailbox> {
        self.account_mailbox.clone()
    }
}

/// How log lines are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogFormat {
    /// One compact human-readable line per event.
    #[default]
    Compact,
    /// One JSON object per event.
    Json,
}

/// The validated configuration. `Debug` masks the database URL and every secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub metrics_token: Option<String>,
    pub wal_archive_dir: Option<PathBuf>,
    pub recovery_status_dir: Option<PathBuf>,
    pub billing: jt_app::usecases::billing::BillingConfig,
    pub database_url: String,
    pub bind: SocketAddr,
    pub panel_dir: Option<PathBuf>,
    pub files_dir: Option<PathBuf>,
    pub cookie_secure: bool,
    /// The master key of the secret box (`jt_seal`), which seals connector secrets.
    pub secret_key: SecretKey,
    /// Public `host[:port]` values for the MCP endpoint, on top of the loopback names.
    pub allowed_hosts: Vec<String>,
    /// The hosts OAuth client metadata documents are restricted to ([`OAUTH_CLIENT_HOSTS`]);
    /// `None` (the default) for any public host.
    pub oauth_client_hosts: Option<Vec<String>>,
    /// The pinned OAuth client ids ([`OAUTH_CLIENT_IDS`]); when set, the only clients.
    pub oauth_client_ids: Option<Vec<String>>,
    pub bootstrap: Option<Bootstrap>,
    pub bootstrap_reset: bool,
    pub stdio_api_key: Option<String>,
    pub log_filter: String,
    pub log_format: LogFormat,
    /// Start even when the database role bypasses row-level security (a superuser or
    /// `BYPASSRLS`), with a warning; for local development only.
    pub allow_superuser: bool,
    /// Start even when `jt_outbound` was built with its `test-loopback` feature, with a warning;
    /// for local testing only.
    pub allow_test_loopback: bool,
    /// Run the scheduled jobs (token renewal, probes, NetGSM polls, purges) in `jeeta serve`.
    pub jobs_enabled: bool,
    /// The platform's provider apps and public address.
    pub apps: EnvPlatformApps,
    /// The inbox's automatic replies' model; none without [`ANTHROPIC_API_KEY`].
    pub auto_reply: Option<AutoReplyModel>,
    /// The platform's PayTR store; none without [`PAYTR_MERCHANT_ID`].
    pub paytr: Option<jt_paytr::Store>,
    /// [`MODULES_KEY`].
    pub modules_key: Option<String>,
}

/// The model of the inbox's automatic replies: the platform's key and the model's id. `Debug`
/// masks the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoReplyModel {
    pub key: jt_claude::ApiKey,
    pub model: String,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"***")
            .field("bind", &self.bind)
            .field("panel_dir", &self.panel_dir)
            .field("cookie_secure", &self.cookie_secure)
            .field("secret_key", &self.secret_key)
            .field("allowed_hosts", &self.allowed_hosts)
            .field("oauth_client_hosts", &self.oauth_client_hosts)
            .field("oauth_client_ids", &self.oauth_client_ids)
            .field("bootstrap", &self.bootstrap)
            .field("stdio_api_key", &self.stdio_api_key.as_ref().map(|_| "***"))
            .field("log_filter", &"configured")
            .field("log_format", &self.log_format)
            .field("allow_superuser", &self.allow_superuser)
            .field("allow_test_loopback", &self.allow_test_loopback)
            .field("jobs_enabled", &self.jobs_enabled)
            .field("apps", &self.apps)
            .field(
                "auto_reply",
                &self.auto_reply.as_ref().map(|a| a.model.as_str()),
            )
            .field("paytr", &self.paytr)
            .field("modules_key", &self.modules_key.is_some())
            .finish()
    }
}

impl Config {
    pub fn require_metrics_token(&self) -> Result<(), ConfigError> {
        if self
            .metrics_token
            .as_ref()
            .is_none_or(|s| s.trim().is_empty())
        {
            Err(ConfigError::new(
                METRICS_TOKEN,
                "must be nonempty for serve",
            ))
        } else {
            Ok(())
        }
    }

    /// The configuration from the process environment (see [`load_dotenv`] for the env file).
    pub fn from_env() -> Result<Config, ConfigError> {
        let mut vars = HashMap::new();
        for &name in VARS {
            match std::env::var(name) {
                Ok(value) => {
                    vars.insert(name.to_owned(), value);
                }
                Err(VarError::NotPresent) => {}
                Err(VarError::NotUnicode(_)) => {
                    return Err(ConfigError::new(name, "is not valid UTF-8"));
                }
            }
        }
        Config::from_map(&vars)
    }

    /// The configuration from `vars` (variable name to value), with defaults applied.
    pub fn from_map(vars: &HashMap<String, String>) -> Result<Config, ConfigError> {
        // A set but blank variable counts as unset.
        let get = |name: &str| {
            vars.get(name)
                .map(String::as_str)
                .filter(|v| !v.trim().is_empty())
        };

        let database_url = get(DATABASE_URL)
            .map(str::trim)
            .ok_or_else(|| {
                ConfigError::new(
                    DATABASE_URL,
                    "must be set to the application's PostgreSQL URL \
                     (postgres://user:password@host:port/database)",
                )
            })?
            .to_owned();
        if !(database_url.starts_with("postgres://") || database_url.starts_with("postgresql://")) {
            return Err(ConfigError::new(
                DATABASE_URL,
                "must be a postgres:// or postgresql:// URL",
            ));
        }

        let secret_key = parse_secret_key(get(SECRET_KEY))?;

        let bind_text = get(BIND).map_or(DEFAULT_BIND, str::trim);
        let bind = SocketAddr::from_str(bind_text).map_err(|_| {
            ConfigError::new(
                BIND,
                format!("must be an IP address with a port, such as {DEFAULT_BIND}"),
            )
        })?;

        let panel_dir = get(PANEL_DIR).map(|dir| PathBuf::from(dir.trim()));

        let cookie_secure = parse_bool(COOKIE_SECURE, get(COOKIE_SECURE), true)?;
        let allow_superuser = parse_bool(ALLOW_SUPERUSER, get(ALLOW_SUPERUSER), false)?;
        let allow_test_loopback = parse_flag(ALLOW_TEST_LOOPBACK, get(ALLOW_TEST_LOOPBACK))?;
        let jobs_enabled = parse_bool(JOBS_ENABLED, get(JOBS_ENABLED), true)?;
        let model = get(AUTOREPLY_MODEL).map_or(jt_claude::DEFAULT_MODEL, str::trim);
        if jt_claude::Prices::of(model).is_none() {
            return Err(ConfigError::new(
                AUTOREPLY_MODEL,
                format!(
                    "names a model without known prices (use {})",
                    jt_claude::DEFAULT_MODEL
                ),
            ));
        }
        let auto_reply = get(ANTHROPIC_API_KEY).map(|key| AutoReplyModel {
            key: jt_claude::ApiKey::new(key.trim().to_owned()),
            model: model.to_owned(),
        });

        let paytr = parse_paytr(&get)?;
        if paytr.is_some() && get(PUBLIC_BASE_URL).is_none() {
            return Err(ConfigError::new(
                PUBLIC_BASE_URL,
                format!(
                    "must be set to the server's public address (https://host[:port]) because \
                     {PAYTR_MERCHANT_ID} is: the page a module is paid on is built from it"
                ),
            ));
        }

        let allowed_hosts = parse_allowed_hosts(get(ALLOWED_HOSTS))?;
        if !bind.ip().is_loopback() && allowed_hosts.is_empty() {
            return Err(ConfigError::new(
                ALLOWED_HOSTS,
                format!(
                    "must name the public host or hosts (host or host:port, comma-separated) \
                     because {BIND} ({bind}) is not a loopback address; the MCP endpoint refuses \
                     every other Host header"
                ),
            ));
        }

        let oauth_client_hosts = get(OAUTH_CLIENT_HOSTS)
            .map(parse_oauth_client_hosts)
            .transpose()?;
        let oauth_client_ids = get(OAUTH_CLIENT_IDS)
            .map(parse_oauth_client_ids)
            .transpose()?;

        let bootstrap_reset = match get(BOOTSTRAP_RESET).map(str::trim) {
            None | Some("0") => false,
            Some("1") => true,
            _ => return Err(ConfigError::new(BOOTSTRAP_RESET, "must be 0 or 1")),
        };
        let bootstrap = match (get(BOOTSTRAP_EMAIL), get(BOOTSTRAP_PASSWORD)) {
            (None, None) => None,
            (Some(email), Some(password)) => Some(Bootstrap {
                email: email.trim().to_owned(),
                password: password.to_owned(),
            }),
            (Some(_), None) => {
                return Err(ConfigError::new(
                    BOOTSTRAP_PASSWORD,
                    format!("must be set together with {BOOTSTRAP_EMAIL}"),
                ));
            }
            (None, Some(_)) => {
                return Err(ConfigError::new(
                    BOOTSTRAP_EMAIL,
                    format!("must be set together with {BOOTSTRAP_PASSWORD}"),
                ));
            }
        };

        if bootstrap_reset && bootstrap.is_none() {
            return Err(ConfigError::new(
                BOOTSTRAP_RESET,
                "requires both bootstrap email and password",
            ));
        }
        if let Some(b) = &bootstrap
            && b.password.chars().count() < 12
        {
            return Err(ConfigError::new(
                BOOTSTRAP_PASSWORD,
                "must contain at least 12 characters",
            ));
        }
        let stdio_api_key = get(STDIO_API_KEY).map(|key| key.trim().to_owned());

        let log_filter = match get(LOG) {
            Some(filter) => format!("{},{RMCP_CAP}", filter.trim().trim_end_matches(',')),
            None => DEFAULT_LOG.to_owned(),
        };
        EnvFilter::try_new(&log_filter)
            .map_err(|_| ConfigError::new(LOG, "is not a valid tracing filter"))?;

        let log_format = match get(LOG_FORMAT).map(str::trim) {
            None => LogFormat::Compact,
            Some(v) if v.eq_ignore_ascii_case("compact") => LogFormat::Compact,
            Some(v) if v.eq_ignore_ascii_case("json") => LogFormat::Json,
            Some(_) => return Err(ConfigError::new(LOG_FORMAT, "must be compact or json")),
        };

        let apps = parse_apps(&get)?;

        let price_minor = get(PRICE_MINOR)
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|v| *v > 0)
            .ok_or_else(|| ConfigError::new(PRICE_MINOR, "must be a positive integer"))?;
        let price_currency = get(PRICE_CURRENCY)
            .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
            .ok_or_else(|| {
                ConfigError::new(PRICE_CURRENCY, "must be three uppercase ASCII letters")
            })?
            .to_owned();
        let bank_instructions = get(BANK_INSTRUCTIONS)
            .filter(|s| s.len() <= 4096)
            .ok_or_else(|| ConfigError::new(BANK_INSTRUCTIONS, "must contain 1 to 4096 bytes"))?
            .to_owned();
        let recovery_status_dir = get(RECOVERY_STATUS_DIR).map(PathBuf::from);
        if recovery_status_dir
            .as_ref()
            .is_some_and(|p| !p.is_absolute())
        {
            return Err(ConfigError::new(
                RECOVERY_STATUS_DIR,
                "must be an absolute directory",
            ));
        }
        let wal_archive_dir = get(WAL_ARCHIVE_DIR).map(PathBuf::from);
        if wal_archive_dir.as_ref().is_some_and(|p| !p.is_absolute())
            || (wal_archive_dir.is_some() && recovery_status_dir.is_none())
        {
            return Err(ConfigError::new(
                WAL_ARCHIVE_DIR,
                "requires an absolute archive directory and JEETA_RECOVERY_STATUS_DIR",
            ));
        }
        Ok(Config {
            wal_archive_dir,
            metrics_token: get(METRICS_TOKEN).map(str::to_owned),
            recovery_status_dir,
            billing: jt_app::usecases::billing::BillingConfig {
                price_minor,
                price_currency,
                bank_instructions,
            },
            database_url,
            bind,
            panel_dir,
            files_dir: get(FILES_DIR).map(PathBuf::from),
            cookie_secure,
            secret_key,
            allowed_hosts,
            oauth_client_hosts,
            oauth_client_ids,
            bootstrap,
            bootstrap_reset,
            stdio_api_key,
            log_filter,
            log_format,
            allow_superuser,
            allow_test_loopback,
            jobs_enabled,
            apps,
            auto_reply,
            paytr,
            modules_key: get(MODULES_KEY).map(|v| v.trim().to_owned()),
        })
    }
}

/// The provider apps and the public address (see the module docs). `get` reads a variable,
/// blank as unset.
fn parse_apps<'a>(get: &impl Fn(&str) -> Option<&'a str>) -> Result<EnvPlatformApps, ConfigError> {
    let value = |name: &str| get(name).map(|v| v.trim().to_owned());

    let meta = match pair(&get, META_APP_ID, META_APP_SECRET)? {
        Some((app_id, app_secret)) => {
            let verify_token = value(META_VERIFY_TOKEN).ok_or_else(|| {
                ConfigError::new(
                    META_VERIFY_TOKEN,
                    format!(
                        "must be set when {META_APP_ID} is: Meta sends it back when it verifies \
                         the webhook URL"
                    ),
                )
            })?;
            let graph_version = value(META_GRAPH_VERSION)
                .unwrap_or_else(|| jt_meta::DEFAULT_GRAPH_VERSION.to_owned());
            if !is_graph_version(&graph_version) {
                return Err(ConfigError::new(
                    META_GRAPH_VERSION,
                    "must be a Graph API version such as v19.0",
                ));
            }
            Some(MetaApp {
                app_id,
                app_secret,
                verify_token,
                login_config_id: value(META_LOGIN_CONFIG_ID),
                whatsapp_config_id: value(META_WHATSAPP_CONFIG_ID),
                instagram_config_id: value(META_INSTAGRAM_CONFIG_ID),
                graph_version: Some(graph_version),
                comment_scopes: parse_flag(META_COMMENT_SCOPES, get(META_COMMENT_SCOPES))?,
            })
        }
        None => {
            // The Meta app's other settings mean nothing without it: half a configuration.
            for setting in [
                META_VERIFY_TOKEN,
                META_LOGIN_CONFIG_ID,
                META_WHATSAPP_CONFIG_ID,
                META_INSTAGRAM_CONFIG_ID,
                META_GRAPH_VERSION,
                META_COMMENT_SCOPES,
            ] {
                if get(setting).is_some() {
                    return Err(ConfigError::new(
                        META_APP_ID,
                        format!(
                            "must be set (with {META_APP_SECRET}) because {setting} is: the Meta \
                             app is configured as a whole or not at all"
                        ),
                    ));
                }
            }
            None
        }
    };
    let instagram = match pair(&get, INSTAGRAM_APP_ID, INSTAGRAM_APP_SECRET)? {
        Some((app_id, app_secret)) => Some(InstagramApp {
            app_id,
            app_secret,
            comment_scopes: parse_flag(INSTAGRAM_COMMENT_SCOPES, get(INSTAGRAM_COMMENT_SCOPES))?,
            message_scopes: parse_flag(INSTAGRAM_MESSAGE_SCOPES, get(INSTAGRAM_MESSAGE_SCOPES))?,
        }),
        None => {
            // The flags mean nothing without the Instagram app: half a configuration.
            for flag in [INSTAGRAM_COMMENT_SCOPES, INSTAGRAM_MESSAGE_SCOPES] {
                if get(flag).is_some() {
                    return Err(ConfigError::new(
                        INSTAGRAM_APP_ID,
                        format!(
                            "must be set (with {INSTAGRAM_APP_SECRET}) because {flag} is: the \
                             Instagram app is configured as a whole or not at all"
                        ),
                    ));
                }
            }
            None
        }
    };
    let x = match pair(&get, X_CLIENT_ID, X_CLIENT_SECRET)? {
        Some((client_id, client_secret)) => Some(XApp {
            client_id,
            client_secret,
            ad_scopes: parse_flag(X_AD_SCOPES, get(X_AD_SCOPES))?,
        }),
        None => {
            // The X app's setting means nothing without it: half a configuration.
            if get(X_AD_SCOPES).is_some() {
                return Err(ConfigError::new(
                    X_CLIENT_ID,
                    format!(
                        "must be set (with {X_CLIENT_SECRET}) because {X_AD_SCOPES} is: the X \
                         app is configured as a whole or not at all"
                    ),
                ));
            }
            None
        }
    };
    let tiktok =
        pair(&get, TIKTOK_CLIENT_KEY, TIKTOK_CLIENT_SECRET)?.map(|(client_key, client_secret)| {
            TiktokApp {
                client_key,
                client_secret,
            }
        });
    let tiktok_ads = pair(&get, TIKTOK_ADS_APP_ID, TIKTOK_ADS_SECRET)?
        .map(|(app_id, secret)| TiktokAdsApp { app_id, secret });
    let tiktok_dm = pair(&get, TIKTOK_DM_APP_ID, TIKTOK_DM_SECRET)?
        .map(|(app_id, secret)| TiktokDmApp { app_id, secret });
    let linkedin = match pair(&get, LINKEDIN_CLIENT_ID, LINKEDIN_CLIENT_SECRET)? {
        Some((client_id, client_secret)) => {
            let api_version = value(LINKEDIN_API_VERSION)
                .unwrap_or_else(|| jt_linkedin::DEFAULT_API_VERSION.to_owned());
            if !is_linkedin_version(&api_version) {
                return Err(ConfigError::new(
                    LINKEDIN_API_VERSION,
                    "must be a LinkedIn API version, YYYYMM such as 202610",
                ));
            }
            Some(LinkedinApp {
                client_id,
                client_secret,
                organization_scopes: parse_flag(LINKEDIN_ORG_SCOPES, get(LINKEDIN_ORG_SCOPES))?,
                ad_scopes: parse_flag(LINKEDIN_AD_SCOPES, get(LINKEDIN_AD_SCOPES))?,
                api_version: Some(api_version),
            })
        }
        None => {
            // The LinkedIn app's settings mean nothing without it: half a configuration.
            for setting in [
                LINKEDIN_ORG_SCOPES,
                LINKEDIN_AD_SCOPES,
                LINKEDIN_API_VERSION,
            ] {
                if get(setting).is_some() {
                    return Err(ConfigError::new(
                        LINKEDIN_CLIENT_ID,
                        format!(
                            "must be set (with {LINKEDIN_CLIENT_SECRET}) because {setting} is: \
                             the LinkedIn app is configured as a whole or not at all"
                        ),
                    ));
                }
            }
            None
        }
    };
    let google =
        pair(&get, GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET)?.map(|(client_id, client_secret)| {
            GoogleApp {
                client_id,
                client_secret,
            }
        });
    let microsoft = pair(&get, MICROSOFT_CLIENT_ID, MICROSOFT_CLIENT_SECRET)?.map(
        |(client_id, client_secret)| MicrosoftApp {
            client_id,
            client_secret,
        },
    );

    let public_base_url = get(PUBLIC_BASE_URL)
        .map(|raw| parse_public_base_url(raw.trim()))
        .transpose()?;
    let any_app = meta.is_some()
        || instagram.is_some()
        || x.is_some()
        || tiktok.is_some()
        || tiktok_ads.is_some()
        || tiktok_dm.is_some()
        || linkedin.is_some()
        || google.is_some()
        || microsoft.is_some();
    if any_app && public_base_url.is_none() {
        return Err(ConfigError::new(
            PUBLIC_BASE_URL,
            "must be set to the server's public address (https://host[:port]) because a provider \
             app is configured: OAuth redirect URIs and webhook URLs are built from it",
        ));
    }
    let account_mailbox = parse_account_mailbox(&get)?;
    if account_mailbox.is_some() && public_base_url.is_none() {
        return Err(ConfigError::new(
            PUBLIC_BASE_URL,
            format!(
                "must be set to the server's public address (https://host[:port]) because \
                 {ACCOUNT_MAIL_HOST} is: password reset links are built from it"
            ),
        ));
    }
    Ok(EnvPlatformApps {
        meta,
        instagram,
        x,
        tiktok,
        tiktok_ads,
        tiktok_dm,
        linkedin,
        google,
        microsoft,
        public_base_url,
        tiktok_video_pull: parse_flag(TIKTOK_VIDEO_PULL, get(TIKTOK_VIDEO_PULL))?,
        showcase_reviewers: get(SHOWCASE_REVIEWERS)
            .unwrap_or_default()
            .split(',')
            .map(|e| e.trim().to_lowercase())
            .filter(|e| !e.is_empty())
            .collect(),
        account_mailbox,
    })
}

/// The account mailbox ([`ACCOUNT_MAIL_HOST`] and the variables beside it): host, user name and
/// password all or none; the others only with them.
fn parse_account_mailbox<'a>(
    get: &impl Fn(&str) -> Option<&'a str>,
) -> Result<Option<AccountMailbox>, ConfigError> {
    let value = |name: &str| get(name).map(|v| v.trim().to_owned());
    let (Some(smtp_host), Some(username), Some(password)) = (
        value(ACCOUNT_MAIL_HOST),
        value(ACCOUNT_MAIL_USERNAME),
        get(ACCOUNT_MAIL_PASSWORD).map(str::to_owned),
    ) else {
        for var in [
            ACCOUNT_MAIL_HOST,
            ACCOUNT_MAIL_USERNAME,
            ACCOUNT_MAIL_PASSWORD,
            ACCOUNT_MAIL_PORT,
            ACCOUNT_MAIL_FROM,
            ACCOUNT_MAIL_FROM_NAME,
        ] {
            if get(var).is_some() {
                return Err(ConfigError::new(
                    var,
                    format!(
                        "is set, but {ACCOUNT_MAIL_HOST}, {ACCOUNT_MAIL_USERNAME} and \
                         {ACCOUNT_MAIL_PASSWORD} are not all set: the account mailbox is \
                         configured as a whole or not at all"
                    ),
                ));
            }
        }
        return Ok(None);
    };
    if smtp_host.contains([':', '/', ' ']) {
        return Err(ConfigError::new(
            ACCOUNT_MAIL_HOST,
            "must be a host name alone, such as smtp.example.com (the port is set apart)",
        ));
    }
    let (smtp_port, tls) = match value(ACCOUNT_MAIL_PORT).as_deref() {
        None | Some("465") => (465, jt_connector::MailTls::Implicit),
        Some("587") => (587, jt_connector::MailTls::StartTls),
        Some(_) => {
            return Err(ConfigError::new(
                ACCOUNT_MAIL_PORT,
                "must be 465 (implicit TLS) or 587 (STARTTLS)",
            ));
        }
    };
    let from_address = value(ACCOUNT_MAIL_FROM).unwrap_or_else(|| username.clone());
    let at = from_address.find('@');
    if !at.is_some_and(|i| i > 0 && i + 1 < from_address.len()) || from_address.contains(' ') {
        return Err(ConfigError::new(
            ACCOUNT_MAIL_FROM,
            format!("must be an email address (when unset, {ACCOUNT_MAIL_USERNAME} must be one)"),
        ));
    }
    let from_name = value(ACCOUNT_MAIL_FROM_NAME).unwrap_or_else(|| "Jeeta".to_owned());
    Ok(Some(AccountMailbox {
        smtp_host,
        smtp_port,
        tls,
        username,
        password,
        from_address,
        from_name,
    }))
}

/// Whether `version` is a LinkedIn API version: six digits, `YYYYMM`, with a month from 01 to 12
/// (`202610`), as the LinkedIn adapter sends it in `LinkedIn-Version`.
fn is_linkedin_version(version: &str) -> bool {
    version.len() == 6
        && version.bytes().all(|b| b.is_ascii_digit())
        && matches!(version[4..].parse::<u8>(), Ok(1..=12))
}

/// The PayTR store: its number, key and salt together, or none of them and no [`PAYTR_TEST`].
fn parse_paytr<'a>(
    get: &impl Fn(&str) -> Option<&'a str>,
) -> Result<Option<jt_paytr::Store>, ConfigError> {
    let names = [PAYTR_MERCHANT_ID, PAYTR_MERCHANT_KEY, PAYTR_MERCHANT_SALT];
    if names.iter().chain(&[PAYTR_TEST]).all(|n| get(n).is_none()) {
        return Ok(None);
    }
    let part = |name: &'static str| {
        get(name).map(|v| v.trim().to_owned()).ok_or_else(|| {
            ConfigError::new(
                name,
                format!(
                    "must be set: the PayTR store is configured as a whole ({}) or not at all",
                    names.join(", ")
                ),
            )
        })
    };
    Ok(Some(jt_paytr::Store {
        merchant_id: part(PAYTR_MERCHANT_ID)?,
        merchant_key: part(PAYTR_MERCHANT_KEY)?,
        merchant_salt: part(PAYTR_MERCHANT_SALT)?,
        test: parse_flag(PAYTR_TEST, get(PAYTR_TEST))?,
    }))
}

/// An app's id and secret: both or neither. One without the other is an error naming the one
/// that is missing (never a value).
fn pair<'a>(
    get: &impl Fn(&str) -> Option<&'a str>,
    id: &'static str,
    secret: &'static str,
) -> Result<Option<(String, String)>, ConfigError> {
    match (get(id), get(secret)) {
        (None, None) => Ok(None),
        (Some(i), Some(s)) => Ok(Some((i.trim().to_owned(), s.trim().to_owned()))),
        (Some(_), None) => Err(ConfigError::new(
            secret,
            format!(
                "must be set together with {id}: an app is configured as a whole or not at all"
            ),
        )),
        (None, Some(_)) => Err(ConfigError::new(
            id,
            format!(
                "must be set together with {secret}: an app is configured as a whole or not at all"
            ),
        )),
    }
}

/// Whether `version` is a Graph API version: `v`, then one to three digits, a dot and one to three
/// digits (`v19.0`), as the Meta adapter takes it.
fn is_graph_version(version: &str) -> bool {
    version.strip_prefix('v').is_some_and(|rest| {
        let mut parts = rest.split('.');
        let numeric = |p: Option<&str>| {
            p.is_some_and(|p| {
                !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit())
            })
        };
        numeric(parts.next()) && numeric(parts.next()) && parts.next().is_none()
    })
}

/// The public address of [`PUBLIC_BASE_URL`]: an `https://` URL of a host (and port) alone, with
/// no path, query, fragment or user; plain `http://` only for a loopback host (`localhost`,
/// `127.0.0.1`, `[::1]`), for local development. The error never repeats the value.
fn parse_public_base_url(raw: &str) -> Result<Url, ConfigError> {
    const PROBLEM: &str = "must be the server's public address, https://host or https://host:port, \
                           with no path, query or fragment (http:// only for localhost)";
    let url = Url::parse(raw).map_err(|_| ConfigError::new(PUBLIC_BASE_URL, PROBLEM))?;
    let host = url.host_str().unwrap_or_default();
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && loopback);
    let bare = !host.is_empty()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && !raw.ends_with('?')
        && !raw.ends_with('#');
    if scheme_ok && bare {
        Ok(url)
    } else {
        Err(ConfigError::new(PUBLIC_BASE_URL, PROBLEM))
    }
}

/// `true` or `false` in any case, `default` when unset.
fn parse_bool(var: &'static str, raw: Option<&str>, default: bool) -> Result<bool, ConfigError> {
    match raw.map(str::trim) {
        None => Ok(default),
        Some(v) if v.eq_ignore_ascii_case("true") => Ok(true),
        Some(v) if v.eq_ignore_ascii_case("false") => Ok(false),
        Some(_) => Err(ConfigError::new(var, "must be true or false")),
    }
}

/// `1` or `true` (any case) is on, `0` or `false` off, unset off.
fn parse_flag(var: &'static str, raw: Option<&str>) -> Result<bool, ConfigError> {
    match raw.map(str::trim) {
        None => Ok(false),
        Some(v) if v == "1" || v.eq_ignore_ascii_case("true") => Ok(true),
        Some(v) if v == "0" || v.eq_ignore_ascii_case("false") => Ok(false),
        Some(_) => Err(ConfigError::new(var, "must be 1 (or true) or 0 (or false)")),
    }
}

/// The key of [`SECRET_KEY`]: exactly 64 hex characters.
fn parse_secret_key(raw: Option<&str>) -> Result<SecretKey, ConfigError> {
    const PROBLEM: &str =
        "must be 64 hexadecimal characters (32 bytes); generate one with `openssl rand -hex 32`";
    let raw = raw
        .map(str::trim)
        .ok_or_else(|| ConfigError::new(SECRET_KEY, PROBLEM))?;
    let mut key = [0u8; 32];
    if raw.len() != 64 || hex::decode_to_slice(raw, &mut key).is_err() {
        return Err(ConfigError::new(SECRET_KEY, PROBLEM));
    }
    Ok(SecretKey(key))
}

/// The entries of [`ALLOWED_HOSTS`]: comma-separated `host` or `host:port` values, blanks
/// skipped.
fn parse_allowed_hosts(raw: Option<&str>) -> Result<Vec<String>, ConfigError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    raw.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let valid = !entry.contains('@')
                && Authority::from_str(entry).is_ok_and(|a| {
                    // A port, when given, must be a number.
                    !a.host().is_empty()
                        && (a.as_str().len() == a.host().len() || a.port_u16().is_some())
                });
            if valid {
                Ok(entry.to_owned())
            } else {
                Err(ConfigError::new(
                    ALLOWED_HOSTS,
                    "must contain hosts or host:port values (no scheme, path or user)",
                ))
            }
        })
        .collect()
}

/// The pinned client ids of [`OAUTH_CLIENT_IDS`]: comma-separated `https` URLs on a public host
/// name, on the default port, with a path and no user information, query or fragment; at least
/// one. Anything else fails the start.
fn parse_oauth_client_ids(raw: &str) -> Result<Vec<String>, ConfigError> {
    let ids: Vec<String> = raw
        .split(',')
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
        .collect();
    let valid = |id: &String| {
        Url::parse(id).is_ok_and(|u| {
            u.scheme() == "https"
                && u.username().is_empty()
                && u.password().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
                && u.port().is_none()
                && !matches!(u.path(), "" | "/")
                && u.host_str().is_some_and(|h| {
                    !h.starts_with('[')
                        && h.parse::<IpAddr>().is_err()
                        && jt_outbound::validate_public_host(h).is_ok()
                })
                && u.as_str() == id
        })
    };
    if ids.is_empty() || !ids.iter().all(valid) {
        return Err(ConfigError::new(
            OAUTH_CLIENT_IDS,
            "must name one or more https client_id URLs, comma-separated, without user \
             information, port, query or fragment (e.g. \
             https://claude.ai/oauth/mcp-oauth-client-metadata)",
        ));
    }
    Ok(ids)
}

/// The client-document hosts of [`OAUTH_CLIENT_HOSTS`], when set: comma-separated public host
/// names, lower-cased, at least one (no scheme, port, path, user or IP address; a name only a
/// private network resolves is refused too).
fn parse_oauth_client_hosts(raw: &str) -> Result<Vec<String>, ConfigError> {
    let hosts: Vec<String> = raw
        .split(',')
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect();
    let valid = |h: &String| {
        h.parse::<IpAddr>().is_err()
            && !h.contains([':', '/', '@'])
            && jt_outbound::validate_public_host(h).is_ok()
    };
    if hosts.is_empty() || !hosts.iter().all(valid) {
        return Err(ConfigError::new(
            OAUTH_CLIENT_HOSTS,
            "must name one or more public host names, comma-separated (e.g. claude.ai)",
        ));
    }
    Ok(hosts)
}

/// Loads the first of `rust/.env` and `./.env` that exists into the process environment,
/// leaving variables that are already set alone, and returns its path. Must run before any other
/// thread starts. A line that cannot be parsed is reported by position only, since it may hold a
/// secret.
pub fn load_dotenv() -> Result<Option<&'static str>, String> {
    for &path in DOTENV_FILES {
        if !Path::new(path).is_file() {
            continue;
        }
        return match dotenvy::from_path(path) {
            Ok(()) => Ok(Some(path)),
            Err(dotenvy::Error::LineParse(_, at)) => Err(format!(
                "{path}: a line cannot be parsed (at character {at}); its text is not shown"
            )),
            Err(_) => Err(format!("{path}: cannot read environment file")),
        };
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    /// The smallest valid set of variables, plus `extra` (which may override them).
    fn with(extra: &[(&str, &str)]) -> HashMap<String, String> {
        let mut all = vars(&[
            (DATABASE_URL, "postgres://jeeta:pw@localhost:5432/jeeta"),
            (SECRET_KEY, KEY),
            (PRICE_MINOR, "123"),
            (PRICE_CURRENCY, "TRY"),
            (BANK_INSTRUCTIONS, "Synthetic bank instructions"),
        ]);
        all.extend(vars(extra));
        all
    }

    fn error(vars: &HashMap<String, String>) -> ConfigError {
        Config::from_map(vars).expect_err("the configuration must be refused")
    }

    #[test]
    fn the_account_mailbox_is_configured_as_a_whole_or_not_at_all() {
        use jt_connector::MailTls;
        let base = [
            (ACCOUNT_MAIL_HOST, "smtp.example.com"),
            (ACCOUNT_MAIL_USERNAME, "noreply@jeeta.example"),
            (ACCOUNT_MAIL_PASSWORD, "app password"),
            (PUBLIC_BASE_URL, "https://jeeta.example"),
        ];
        assert_eq!(
            Config::from_map(&with(&[])).unwrap().apps.account_mailbox(),
            None
        );
        let mailbox = Config::from_map(&with(&base))
            .unwrap()
            .apps
            .account_mailbox()
            .unwrap();
        assert_eq!(
            (
                mailbox.smtp_port,
                mailbox.tls,
                mailbox.from_address.as_str(),
                mailbox.from_name.as_str(),
                mailbox.password.as_str()
            ),
            (
                465,
                MailTls::Implicit,
                "noreply@jeeta.example",
                "Jeeta",
                "app password"
            )
        );
        assert!(!format!("{mailbox:?}").contains("app password"));

        let mut starttls = base.to_vec();
        starttls.extend([
            (ACCOUNT_MAIL_PORT, "587"),
            (ACCOUNT_MAIL_FROM, "hello@jeeta.example"),
            (ACCOUNT_MAIL_FROM_NAME, "Jeeta Destek"),
        ]);
        let mailbox = Config::from_map(&with(&starttls))
            .unwrap()
            .apps
            .account_mailbox()
            .unwrap();
        assert_eq!(
            (
                mailbox.smtp_port,
                mailbox.tls,
                mailbox.from_address.as_str(),
                mailbox.from_name.as_str()
            ),
            (
                587,
                MailTls::StartTls,
                "hello@jeeta.example",
                "Jeeta Destek"
            )
        );

        // Half a mailbox, a bad port, a host with a port, a user name that is no address, and a
        // mailbox without the public address are refused.
        assert_eq!(
            error(&with(&[(ACCOUNT_MAIL_HOST, "smtp.example.com")])).var,
            ACCOUNT_MAIL_HOST
        );
        let mut bad_port = base.to_vec();
        bad_port.push((ACCOUNT_MAIL_PORT, "25"));
        assert_eq!(error(&with(&bad_port)).var, ACCOUNT_MAIL_PORT);
        let mut host_port = base.to_vec();
        host_port[0] = (ACCOUNT_MAIL_HOST, "smtp.example.com:465");
        assert_eq!(error(&with(&host_port)).var, ACCOUNT_MAIL_HOST);
        let mut user = base.to_vec();
        user[1] = (ACCOUNT_MAIL_USERNAME, "noreply");
        assert_eq!(error(&with(&user)).var, ACCOUNT_MAIL_FROM);
        assert_eq!(error(&with(&base[..3])).var, PUBLIC_BASE_URL);
    }

    #[test]
    fn billing_config_rejects_missing_or_invalid_values() {
        for var in [PRICE_MINOR, PRICE_CURRENCY, BANK_INSTRUCTIONS] {
            let mut values = with(&[]);
            values.remove(var);
            assert_eq!(error(&values).var, var);
        }
        for (var, value) in [
            (PRICE_MINOR, "0"),
            (PRICE_MINOR, "-1"),
            (PRICE_MINOR, "1.2"),
            (PRICE_MINOR, "9223372036854775808"),
            (PRICE_CURRENCY, "try"),
            (PRICE_CURRENCY, "TR"),
            (PRICE_CURRENCY, "TÜR"),
            (BANK_INSTRUCTIONS, " "),
        ] {
            assert_eq!(error(&with(&[(var, value)])).var, var);
        }
        assert_eq!(
            error(&with(&[(BANK_INSTRUCTIONS, &"x".repeat(4097))])).var,
            BANK_INSTRUCTIONS
        );
        assert_eq!(
            Config::from_map(&with(&[(BANK_INSTRUCTIONS, &"x".repeat(4096))]))
                .unwrap()
                .billing
                .bank_instructions
                .len(),
            4096
        );
    }

    #[test]
    fn config_requires_database_url_and_valid_secret_key() {
        let missing_url = error(&vars(&[(SECRET_KEY, KEY)]));
        assert_eq!(missing_url.var, DATABASE_URL);
        assert!(missing_url.to_string().contains(DATABASE_URL));
        let blank_url = error(&with(&[(DATABASE_URL, "  ")]));
        assert_eq!(blank_url.var, DATABASE_URL);
        let not_postgres = error(&with(&[(DATABASE_URL, "mysql://x@localhost/db")]));
        assert_eq!(not_postgres.var, DATABASE_URL);

        let missing_key = error(&vars(&[(DATABASE_URL, "postgres://localhost/jeeta")]));
        assert_eq!(missing_key.var, SECRET_KEY);
        for bad in [
            &KEY[..62],
            &format!("{KEY}00")[..],
            "replace-with-64-hex-characters",
            &KEY.replace('a', "g")[..],
        ] {
            let err = error(&with(&[(SECRET_KEY, bad)]));
            assert_eq!(err.var, SECRET_KEY, "{bad:?}");
            assert!(err.to_string().contains(SECRET_KEY));
            assert!(!err.to_string().contains(bad), "the error repeats the key");
        }

        let config = Config::from_map(&with(&[])).unwrap();
        assert_eq!(
            config.database_url,
            "postgres://jeeta:pw@localhost:5432/jeeta"
        );
        assert_eq!(config.secret_key.bytes()[..4], [0x00, 0x11, 0x22, 0x33]);
        assert_eq!(config.secret_key.bytes()[31], 0xff);
        assert_eq!(config.bind, DEFAULT_BIND.parse::<SocketAddr>().unwrap());
        assert_eq!(config.panel_dir, None);
        assert!(config.cookie_secure);
        assert!(config.allowed_hosts.is_empty());
        assert_eq!(config.bootstrap, None);
        assert_eq!(config.stdio_api_key, None);
        assert_eq!(config.log_filter, DEFAULT_LOG);
        assert_eq!(config.log_filter, "info,rmcp=warn");
        assert_eq!(config.log_format, LogFormat::Compact);
        assert!(!config.allow_superuser, "off unless asked for");
        assert!(!config.allow_test_loopback, "off unless asked for");
        assert!(config.jobs_enabled, "on unless turned off");
    }

    #[test]
    fn the_test_loopback_override_takes_one_or_true() {
        for (raw, allowed) in [
            ("1", true),
            ("true", true),
            (" TRUE ", true),
            ("0", false),
            ("false", false),
            ("", false),
        ] {
            let config = Config::from_map(&with(&[(ALLOW_TEST_LOOPBACK, raw)])).unwrap();
            assert_eq!(config.allow_test_loopback, allowed, "{raw:?}");
        }
        for bad in ["yes", "2", "on"] {
            let err = error(&with(&[(ALLOW_TEST_LOOPBACK, bad)]));
            assert_eq!(err.var, ALLOW_TEST_LOOPBACK, "{bad}");
        }
    }

    #[test]
    fn the_automatic_replies_need_the_key_and_a_priced_model() {
        let off = Config::from_map(&with(&[])).unwrap();
        assert!(off.auto_reply.is_none(), "off without a key");
        let on = Config::from_map(&with(&[(ANTHROPIC_API_KEY, "sk-ant-api03-SYNTHETIC")])).unwrap();
        let model = on.auto_reply.as_ref().unwrap();
        assert_eq!(model.model, "claude-haiku-5-5");
        let shown = format!("{on:?}");
        assert!(!shown.contains("SYNTHETIC"), "the key is never shown");
        let err = error(&with(&[
            (ANTHROPIC_API_KEY, "sk-ant-api03-SYNTHETIC"),
            (AUTOREPLY_MODEL, "claude-unknown-1"),
        ]));
        assert_eq!(err.var, AUTOREPLY_MODEL);
    }

    #[test]
    fn outreach_is_always_on_whatever_the_retired_switch_says() {
        for raw in [None, Some("0"), Some("false"), Some("1"), Some("yes")] {
            let vars = match raw {
                Some(raw) => with(&[(OUTREACH_ENABLED, raw)]),
                None => with(&[]),
            };
            let config = Config::from_map(&vars).unwrap();
            assert!(config.apps.outreach_enabled(), "{raw:?}");
        }
    }

    #[test]
    fn the_showcase_reviewers_are_a_list_and_nobody_unless_named() {
        let none = Config::from_map(&with(&[])).unwrap();
        assert!(none.apps.showcase_reviewers().is_empty());
        let raw = " A@Example.com, ,b@example.com";
        let config = Config::from_map(&with(&[(SHOWCASE_REVIEWERS, raw)])).unwrap();
        assert_eq!(
            config.apps.showcase_reviewers(),
            ["a@example.com", "b@example.com"]
        );
    }

    #[test]
    fn the_tiktok_video_pull_switch_is_off_unless_one_or_true() {
        let off = Config::from_map(&with(&[])).unwrap();
        assert!(!off.apps.tiktok_video_pull(), "off by default");
        for (raw, on) in [("1", true), (" true ", true), ("0", false), ("", false)] {
            let config = Config::from_map(&with(&[(TIKTOK_VIDEO_PULL, raw)])).unwrap();
            assert_eq!(config.apps.tiktok_video_pull(), on, "{raw:?}");
        }
        for bad in ["yes", "on"] {
            let err = error(&with(&[(TIKTOK_VIDEO_PULL, bad)]));
            assert_eq!(err.var, TIKTOK_VIDEO_PULL, "{bad}");
        }
    }

    #[test]
    fn optional_variables_are_parsed_and_blank_ones_are_unset() {
        let config = Config::from_map(&with(&[
            (BIND, "127.0.0.1:9090"),
            (PANEL_DIR, "panel/dist"),
            (COOKIE_SECURE, "false"),
            (STDIO_API_KEY, " jt_live_abc "),
            (LOG, "jeeta=debug,info"),
            (LOG_FORMAT, "json"),
            (ALLOW_SUPERUSER, "TRUE"),
            (JOBS_ENABLED, " false "),
        ]))
        .unwrap();
        assert!(config.allow_superuser);
        assert!(!config.jobs_enabled);
        assert_eq!(config.bind, "127.0.0.1:9090".parse::<SocketAddr>().unwrap());
        assert_eq!(config.panel_dir, Some(PathBuf::from("panel/dist")));
        assert!(!config.cookie_secure);
        assert_eq!(config.stdio_api_key.as_deref(), Some("jt_live_abc"));
        assert_eq!(config.log_filter, "jeeta=debug,info,rmcp=warn");
        assert_eq!(config.log_format, LogFormat::Json);

        let blank = Config::from_map(&with(&[
            (BIND, ""),
            (PANEL_DIR, ""),
            (COOKIE_SECURE, ""),
            (ALLOWED_HOSTS, ""),
            (BOOTSTRAP_EMAIL, ""),
            (BOOTSTRAP_PASSWORD, ""),
            (STDIO_API_KEY, ""),
            (LOG, ""),
            (LOG_FORMAT, ""),
            (ALLOW_SUPERUSER, ""),
            (ALLOW_TEST_LOOPBACK, ""),
            (JOBS_ENABLED, ""),
        ]))
        .unwrap();
        assert_eq!(blank, Config::from_map(&with(&[])).unwrap());

        for (var, bad) in [
            (BIND, "localhost"),
            (BIND, "127.0.0.1"),
            (COOKIE_SECURE, "yes"),
            (ALLOW_SUPERUSER, "1"),
            (JOBS_ENABLED, "no"),
            (LOG_FORMAT, "pretty"),
            (LOG, "jeeta=loud"),
        ] {
            assert_eq!(error(&with(&[(var, bad)])).var, var, "{var}={bad}");
        }
    }

    #[test]
    fn an_operator_filter_never_raises_rmcp() {
        use tracing::Level;
        use tracing_subscriber::prelude::*;
        assert!(DEFAULT_LOG.ends_with(RMCP_CAP));
        for operator in [
            "debug",
            "trace",
            "rmcp=debug",
            "info,rmcp=trace,",
            " jeeta=debug ",
        ] {
            let config = Config::from_map(&with(&[(LOG, operator)])).unwrap();
            assert!(config.log_filter.ends_with(",rmcp=warn"), "{operator}");
            let filter = EnvFilter::try_new(&config.log_filter).unwrap();
            let subscriber = tracing_subscriber::registry().with(filter);
            tracing::subscriber::with_default(subscriber, || {
                assert!(
                    !tracing::enabled!(target: "rmcp", Level::DEBUG),
                    "{operator}: rmcp debug, which carries tool arguments"
                );
                assert!(
                    !tracing::enabled!(target: "rmcp", Level::INFO),
                    "{operator}"
                );
                assert!(tracing::enabled!(target: "rmcp", Level::WARN), "{operator}");
            });
        }
        // What the operator asked for stays, for every other target.
        let config = Config::from_map(&with(&[(LOG, "debug")])).unwrap();
        assert_eq!(config.log_filter, "debug,rmcp=warn");
        let subscriber =
            tracing_subscriber::registry().with(EnvFilter::try_new(&config.log_filter).unwrap());
        tracing::subscriber::with_default(subscriber, || {
            assert!(tracing::enabled!(target: "jeeta", Level::DEBUG));
        });
    }

    #[test]
    fn allowed_hosts_required_for_non_loopback_bind() {
        for bind in ["0.0.0.0:8080", "192.168.1.10:8080", "[::]:8080"] {
            let err = error(&with(&[(BIND, bind)]));
            assert_eq!(err.var, ALLOWED_HOSTS, "{bind}");
            assert!(err.to_string().contains(BIND), "{err}");
        }

        let config = Config::from_map(&with(&[
            (BIND, "0.0.0.0:8080"),
            (
                ALLOWED_HOSTS,
                " jeeta.example.com, jeeta.example.com:8443 ,",
            ),
        ]))
        .unwrap();
        assert_eq!(
            config.allowed_hosts,
            ["jeeta.example.com", "jeeta.example.com:8443"]
        );

        // Loopback binds need none, and accept public names (a reverse proxy on loopback).
        for bind in ["127.0.0.1:8080", "[::1]:8080"] {
            assert!(Config::from_map(&with(&[(BIND, bind)])).is_ok(), "{bind}");
        }
        let proxied = Config::from_map(&with(&[(ALLOWED_HOSTS, "jeeta.example.com")])).unwrap();
        assert_eq!(proxied.allowed_hosts, ["jeeta.example.com"]);

        for bad in [
            "https://jeeta.example.com",
            "jeeta.example.com/mcp",
            "user@jeeta.example.com",
            "jeeta.example.com:port",
        ] {
            let err = error(&with(&[(BIND, "0.0.0.0:8080"), (ALLOWED_HOSTS, bad)]));
            assert_eq!(err.var, ALLOWED_HOSTS, "{bad}");
        }
    }

    #[test]
    fn bootstrap_requires_both_variables() {
        let email = (BOOTSTRAP_EMAIL, "op@example.test");
        let password = (BOOTSTRAP_PASSWORD, "a long operator password");

        let config = Config::from_map(&with(&[email, password])).unwrap();
        assert_eq!(
            config.bootstrap,
            Some(Bootstrap {
                email: "op@example.test".into(),
                password: "a long operator password".into(),
            })
        );

        let only_email = error(&with(&[email]));
        assert_eq!(only_email.var, BOOTSTRAP_PASSWORD);
        assert!(only_email.to_string().contains(BOOTSTRAP_EMAIL));
        let only_password = error(&with(&[password]));
        assert_eq!(only_password.var, BOOTSTRAP_EMAIL);
        assert!(!only_password.to_string().contains(password.1));
    }

    /// Every provider app, configured, and the public address.
    const ALL_APPS: &[(&str, &str)] = &[
        (META_APP_ID, "meta-id-1"),
        (META_APP_SECRET, "META-SECRET-SENTINEL"),
        (META_VERIFY_TOKEN, "VERIFY-TOKEN-SENTINEL"),
        (INSTAGRAM_APP_ID, "ig-id-1"),
        (INSTAGRAM_APP_SECRET, "IG-SECRET-SENTINEL"),
        (X_CLIENT_ID, "x-id-1"),
        (X_CLIENT_SECRET, "X-SECRET-SENTINEL"),
        (TIKTOK_CLIENT_KEY, "tt-key-1"),
        (TIKTOK_CLIENT_SECRET, "TT-SECRET-SENTINEL"),
        (TIKTOK_ADS_APP_ID, "tta-id-1"),
        (TIKTOK_ADS_SECRET, "TTA-SECRET-SENTINEL"),
        (TIKTOK_DM_APP_ID, "ttd-id-1"),
        (TIKTOK_DM_SECRET, "TTD-SECRET-SENTINEL"),
        (LINKEDIN_CLIENT_ID, "li-id-1"),
        (LINKEDIN_CLIENT_SECRET, "LI-SECRET-SENTINEL"),
        (GOOGLE_CLIENT_ID, "g-id-1"),
        (GOOGLE_CLIENT_SECRET, "G-SECRET-SENTINEL"),
        (PUBLIC_BASE_URL, "https://jeeta.example"),
    ];

    /// The secrets of [`ALL_APPS`].
    const APP_SECRETS: &[&str] = &[
        "META-SECRET-SENTINEL",
        "VERIFY-TOKEN-SENTINEL",
        "IG-SECRET-SENTINEL",
        "X-SECRET-SENTINEL",
        "TT-SECRET-SENTINEL",
        "TTD-SECRET-SENTINEL",
        "LI-SECRET-SENTINEL",
        "G-SECRET-SENTINEL",
    ];

    #[test]
    fn env_apps_requires_both_id_and_secret() {
        // Nothing configured: no app, no public address, and the server starts.
        let none = Config::from_map(&with(&[])).unwrap();
        assert_eq!(none.apps, EnvPlatformApps::default());
        assert!(none.apps.configured().is_empty());

        // Every app, configured as a whole.
        let all = Config::from_map(&with(ALL_APPS)).unwrap();
        assert_eq!(
            all.apps.configured(),
            [
                "meta",
                "instagram",
                "x",
                "tiktok",
                "tiktok_ads",
                "tiktok_dm",
                "linkedin",
                "google"
            ]
        );
        let google = all.apps.google_app().unwrap();
        assert_eq!(
            (google.client_id.as_str(), google.client_secret.as_str()),
            ("g-id-1", "G-SECRET-SENTINEL")
        );
        let tiktok = all.apps.tiktok_app().unwrap();
        assert_eq!(
            (tiktok.client_key.as_str(), tiktok.client_secret.as_str()),
            ("tt-key-1", "TT-SECRET-SENTINEL")
        );
        let tiktok_ads = all.apps.tiktok_ads_app().unwrap();
        assert_eq!(
            (tiktok_ads.app_id.as_str(), tiktok_ads.secret.as_str()),
            ("tta-id-1", "TTA-SECRET-SENTINEL")
        );
        let tiktok_dm = all.apps.tiktok_dm_app().unwrap();
        assert_eq!(
            (tiktok_dm.app_id.as_str(), tiktok_dm.secret.as_str()),
            ("ttd-id-1", "TTD-SECRET-SENTINEL")
        );
        let linkedin = all.apps.linkedin_app().unwrap();
        assert_eq!(
            (linkedin.client_id.as_str(), linkedin.client_secret.as_str()),
            ("li-id-1", "LI-SECRET-SENTINEL")
        );
        assert!(
            !linkedin.organization_scopes && !linkedin.ad_scopes,
            "off until the operator enables them"
        );
        assert_eq!(
            linkedin.api_version.as_deref(),
            Some(jt_linkedin::DEFAULT_API_VERSION),
            "the adapter's default when unset"
        );
        let meta = all.apps.meta_app().unwrap();
        assert_eq!(meta.app_id, "meta-id-1");
        assert_eq!(meta.app_secret, "META-SECRET-SENTINEL");
        assert_eq!(meta.verify_token, "VERIFY-TOKEN-SENTINEL");
        assert_eq!(meta.login_config_id, None);
        assert_eq!(meta.whatsapp_config_id, None);
        assert_eq!(meta.instagram_config_id, None);
        assert_eq!(meta.unified_login(), None);
        assert_eq!(
            meta.graph_version.as_deref(),
            Some(jt_meta::DEFAULT_GRAPH_VERSION),
            "the adapter's default when unset"
        );
        let instagram = all.apps.instagram_app().unwrap();
        assert_eq!(
            (instagram.app_id.as_str(), instagram.app_secret.as_str()),
            ("ig-id-1", "IG-SECRET-SENTINEL")
        );
        let x = all.apps.x_app().unwrap();
        assert_eq!(
            (x.client_id.as_str(), x.client_secret.as_str()),
            ("x-id-1", "X-SECRET-SENTINEL")
        );
        assert_eq!(
            all.apps.public_base_url().unwrap().as_str(),
            "https://jeeta.example/"
        );

        // The Meta app's optional settings.
        let tuned = Config::from_map(&with(&[
            (META_APP_ID, "meta-id-1"),
            (META_APP_SECRET, "s"),
            (META_VERIFY_TOKEN, "v"),
            (META_LOGIN_CONFIG_ID, " 123 "),
            (META_WHATSAPP_CONFIG_ID, "456"),
            (META_INSTAGRAM_CONFIG_ID, " 789 "),
            (META_GRAPH_VERSION, "v21.0"),
            (PUBLIC_BASE_URL, "https://jeeta.example"),
        ]))
        .unwrap();
        let meta = tuned.apps.meta_app().unwrap();
        assert_eq!(meta.login_config_id.as_deref(), Some("123"));
        assert_eq!(meta.whatsapp_config_id.as_deref(), Some("456"));
        assert_eq!(meta.unified_login(), Some("789"));
        assert_eq!(meta.graph_version.as_deref(), Some("v21.0"));
        assert_eq!(tuned.apps.configured(), ["meta"]);

        // One half of an app names the other half, never a value.
        let base = (PUBLIC_BASE_URL, "https://jeeta.example");
        for (given, missing) in [
            ((META_APP_ID, "meta-id-1"), META_APP_SECRET),
            ((META_APP_SECRET, "HALF-SENTINEL"), META_APP_ID),
            ((INSTAGRAM_APP_ID, "ig-id-1"), INSTAGRAM_APP_SECRET),
            ((INSTAGRAM_APP_SECRET, "HALF-SENTINEL"), INSTAGRAM_APP_ID),
            ((X_CLIENT_ID, "x-id-1"), X_CLIENT_SECRET),
            ((X_CLIENT_SECRET, "HALF-SENTINEL"), X_CLIENT_ID),
            ((TIKTOK_CLIENT_KEY, "tt-key-1"), TIKTOK_CLIENT_SECRET),
            ((TIKTOK_CLIENT_SECRET, "HALF-SENTINEL"), TIKTOK_CLIENT_KEY),
            ((TIKTOK_ADS_APP_ID, "tta-id-1"), TIKTOK_ADS_SECRET),
            ((TIKTOK_ADS_SECRET, "HALF-SENTINEL"), TIKTOK_ADS_APP_ID),
            ((TIKTOK_DM_APP_ID, "ttd-id-1"), TIKTOK_DM_SECRET),
            ((TIKTOK_DM_SECRET, "HALF-SENTINEL"), TIKTOK_DM_APP_ID),
            ((GOOGLE_CLIENT_ID, "g-id-1"), GOOGLE_CLIENT_SECRET),
            ((GOOGLE_CLIENT_SECRET, "HALF-SENTINEL"), GOOGLE_CLIENT_ID),
            ((LINKEDIN_CLIENT_ID, "li-id-1"), LINKEDIN_CLIENT_SECRET),
            (
                (LINKEDIN_CLIENT_SECRET, "HALF-SENTINEL"),
                LINKEDIN_CLIENT_ID,
            ),
        ] {
            let err = error(&with(&[given, base, (META_VERIFY_TOKEN, "")]));
            assert_eq!(err.var, missing, "{given:?}");
            assert!(err.to_string().contains(given.0), "{err}");
            assert!(!err.to_string().contains(given.1), "{err}");
        }
        // The Meta app needs its verify token.
        let err = error(&with(&[
            (META_APP_ID, "meta-id-1"),
            (META_APP_SECRET, "HALF-SENTINEL"),
            base,
        ]));
        assert_eq!(err.var, META_VERIFY_TOKEN);
        assert!(!err.to_string().contains("HALF-SENTINEL"), "{err}");
        // A Meta setting without the Meta app is half a configuration too.
        for setting in [
            META_VERIFY_TOKEN,
            META_LOGIN_CONFIG_ID,
            META_WHATSAPP_CONFIG_ID,
            META_INSTAGRAM_CONFIG_ID,
            META_GRAPH_VERSION,
        ] {
            let err = error(&with(&[(setting, "HALF-SENTINEL"), base]));
            assert_eq!(err.var, META_APP_ID, "{setting}");
            assert!(err.to_string().contains(setting), "{err}");
            assert!(!err.to_string().contains("HALF-SENTINEL"), "{err}");
        }
        // The X app's setting: the ad scopes (a flag), off until the operator enables them.
        let plain = Config::from_map(&with(ALL_APPS)).unwrap();
        assert!(!plain.apps.x_app().unwrap().ad_scopes);
        let mut ads = with(ALL_APPS);
        ads.insert(X_AD_SCOPES.to_owned(), "1".to_owned());
        assert!(
            Config::from_map(&ads)
                .unwrap()
                .apps
                .x_app()
                .unwrap()
                .ad_scopes
        );
        ads.insert(X_AD_SCOPES.to_owned(), "yes".to_owned());
        assert_eq!(error(&ads).var, X_AD_SCOPES);
        let err = error(&with(&[(X_AD_SCOPES, "1"), base]));
        assert_eq!(err.var, X_CLIENT_ID);
        // The LinkedIn app's settings: the organization scopes and the ad scopes (flags) and
        // the API version.
        let mut tuned = with(ALL_APPS);
        tuned.insert(LINKEDIN_ORG_SCOPES.to_owned(), "1".to_owned());
        tuned.insert(LINKEDIN_AD_SCOPES.to_owned(), "true".to_owned());
        tuned.insert(LINKEDIN_API_VERSION.to_owned(), " 202609 ".to_owned());
        let linkedin = Config::from_map(&tuned)
            .unwrap()
            .apps
            .linkedin_app()
            .unwrap();
        assert!(linkedin.organization_scopes && linkedin.ad_scopes);
        assert_eq!(linkedin.api_version.as_deref(), Some("202609"));
        for bad in ["2026-10", "20261", "202613", "202600", "latest"] {
            let mut vars = with(ALL_APPS);
            vars.insert(LINKEDIN_API_VERSION.to_owned(), bad.to_owned());
            assert_eq!(error(&vars).var, LINKEDIN_API_VERSION, "{bad}");
        }
        for flag in [LINKEDIN_ORG_SCOPES, LINKEDIN_AD_SCOPES] {
            let mut vars = with(ALL_APPS);
            vars.insert(flag.to_owned(), "yes".to_owned());
            assert_eq!(error(&vars).var, flag);
        }
        // A LinkedIn setting without the LinkedIn app is half a configuration too.
        for setting in [
            LINKEDIN_ORG_SCOPES,
            LINKEDIN_AD_SCOPES,
            LINKEDIN_API_VERSION,
        ] {
            let err = error(&with(&[(setting, "1"), base]));
            assert_eq!(err.var, LINKEDIN_CLIENT_ID, "{setting}");
            assert!(err.to_string().contains(setting), "{err}");
        }
        // A Graph version is v and two numbers.
        for bad in ["19.0", "v19", "v19.0.1", "latest", "v1x.0"] {
            let mut vars = with(ALL_APPS);
            vars.insert(META_GRAPH_VERSION.to_owned(), bad.to_owned());
            assert_eq!(error(&vars).var, META_GRAPH_VERSION, "{bad}");
        }
        // Blank values are unset: an app listed blank in the env file is not configured.
        let blank = Config::from_map(&with(&[
            (META_APP_ID, ""),
            (META_APP_SECRET, " "),
            (META_VERIFY_TOKEN, ""),
            (INSTAGRAM_APP_ID, ""),
            (INSTAGRAM_APP_SECRET, ""),
            (X_CLIENT_ID, ""),
            (X_CLIENT_SECRET, ""),
            (X_AD_SCOPES, ""),
            (TIKTOK_CLIENT_KEY, ""),
            (TIKTOK_CLIENT_SECRET, ""),
            (TIKTOK_ADS_APP_ID, ""),
            (TIKTOK_ADS_SECRET, ""),
            (TIKTOK_DM_APP_ID, ""),
            (TIKTOK_DM_SECRET, ""),
            (LINKEDIN_CLIENT_ID, ""),
            (LINKEDIN_CLIENT_SECRET, ""),
            (LINKEDIN_ORG_SCOPES, ""),
            (LINKEDIN_AD_SCOPES, ""),
            (LINKEDIN_API_VERSION, ""),
            (GOOGLE_CLIENT_ID, ""),
            (GOOGLE_CLIENT_SECRET, ""),
            (PAYTR_MERCHANT_ID, ""),
            (PAYTR_TEST, ""),
            (PUBLIC_BASE_URL, ""),
        ]))
        .unwrap();
        assert_eq!(blank.apps, EnvPlatformApps::default());
    }

    #[test]
    fn the_paytr_store_is_configured_as_a_whole_and_needs_the_public_address() {
        assert!(Config::from_map(&with(&[])).unwrap().paytr.is_none());
        let whole = [
            (PAYTR_MERCHANT_ID, " 123456 "),
            (PAYTR_MERCHANT_KEY, "KEY-SENTINEL"),
            (PAYTR_MERCHANT_SALT, "SALT-SENTINEL"),
            (PUBLIC_BASE_URL, "https://jeeta.example"),
        ];
        let config = Config::from_map(&with(&whole)).unwrap();
        let store = config.paytr.as_ref().unwrap();
        assert_eq!((store.merchant_id.as_str(), store.test), ("123456", false));
        let shown = format!("{config:?}");
        assert!(!shown.contains("SENTINEL"), "{shown}");

        let mut test = with(&whole);
        test.insert(PAYTR_TEST.to_owned(), "1".to_owned());
        assert!(Config::from_map(&test).unwrap().paytr.unwrap().test);

        for (left_out, named) in [
            (0, PAYTR_MERCHANT_ID),
            (1, PAYTR_MERCHANT_KEY),
            (2, PAYTR_MERCHANT_SALT),
            (3, PUBLIC_BASE_URL),
        ] {
            let mut some = whole.to_vec();
            some.remove(left_out);
            let err = error(&with(&some));
            assert_eq!(err.var, named);
            assert!(!err.to_string().contains("SENTINEL"), "{err}");
        }
        assert_eq!(error(&with(&[(PAYTR_TEST, "1")])).var, PAYTR_MERCHANT_ID);
    }

    #[test]
    fn comment_scope_flags_default_off() {
        // The live Meta app is in review: unset, no flow asks for a comment or message scope.
        let all = Config::from_map(&with(ALL_APPS)).unwrap();
        assert!(!all.apps.meta_app().unwrap().comment_scopes);
        assert!(!all.apps.instagram_app().unwrap().comment_scopes);
        assert!(!all.apps.instagram_app().unwrap().message_scopes);
        for off in ["", " ", "0", "false", "FALSE"] {
            let mut vars = with(ALL_APPS);
            vars.insert(META_COMMENT_SCOPES.to_owned(), off.to_owned());
            vars.insert(INSTAGRAM_COMMENT_SCOPES.to_owned(), off.to_owned());
            vars.insert(INSTAGRAM_MESSAGE_SCOPES.to_owned(), off.to_owned());
            let apps = Config::from_map(&vars).unwrap().apps;
            assert!(!apps.meta_app().unwrap().comment_scopes, "{off:?}");
            assert!(!apps.instagram_app().unwrap().comment_scopes, "{off:?}");
            assert!(!apps.instagram_app().unwrap().message_scopes, "{off:?}");
        }
        // Anything else is refused, naming the flag.
        for (flag, bad) in [
            (META_COMMENT_SCOPES, "yes"),
            (INSTAGRAM_COMMENT_SCOPES, "on"),
            (INSTAGRAM_MESSAGE_SCOPES, "enabled"),
        ] {
            let mut vars = with(ALL_APPS);
            vars.insert(flag.to_owned(), bad.to_owned());
            assert_eq!(error(&vars).var, flag, "{bad}");
        }
        // A flag without its app is half a configuration.
        for (flag, app) in [
            (META_COMMENT_SCOPES, META_APP_ID),
            (INSTAGRAM_COMMENT_SCOPES, INSTAGRAM_APP_ID),
            (INSTAGRAM_MESSAGE_SCOPES, INSTAGRAM_APP_ID),
        ] {
            let err = error(&with(&[
                (flag, "1"),
                (PUBLIC_BASE_URL, "https://jeeta.example"),
            ]));
            assert_eq!(err.var, app, "{flag}");
            assert!(err.to_string().contains(flag), "{err}");
        }
    }

    #[test]
    fn comment_scope_flags_read_1_and_true() {
        for on in ["1", "true", " TRUE "] {
            let mut vars = with(ALL_APPS);
            vars.insert(META_COMMENT_SCOPES.to_owned(), on.to_owned());
            let apps = Config::from_map(&vars).unwrap().apps;
            assert!(apps.meta_app().unwrap().comment_scopes, "{on:?}");
            assert!(!apps.instagram_app().unwrap().comment_scopes, "{on:?}");
            let mut vars = with(ALL_APPS);
            vars.insert(INSTAGRAM_COMMENT_SCOPES.to_owned(), on.to_owned());
            let apps = Config::from_map(&vars).unwrap().apps;
            assert!(!apps.meta_app().unwrap().comment_scopes, "{on:?}");
            assert!(apps.instagram_app().unwrap().comment_scopes, "{on:?}");
            assert!(!apps.instagram_app().unwrap().message_scopes, "{on:?}");
            // The message flag is its own: it turns neither comment flag on.
            let mut vars = with(ALL_APPS);
            vars.insert(INSTAGRAM_MESSAGE_SCOPES.to_owned(), on.to_owned());
            let apps = Config::from_map(&vars).unwrap().apps;
            assert!(!apps.meta_app().unwrap().comment_scopes, "{on:?}");
            assert!(!apps.instagram_app().unwrap().comment_scopes, "{on:?}");
            assert!(apps.instagram_app().unwrap().message_scopes, "{on:?}");
        }
    }

    #[test]
    fn public_base_url_required_when_any_app_is_configured() {
        // Any one app needs the public address.
        for app in [
            &[
                (META_APP_ID, "m"),
                (META_APP_SECRET, "s"),
                (META_VERIFY_TOKEN, "v"),
            ][..],
            &[(INSTAGRAM_APP_ID, "i"), (INSTAGRAM_APP_SECRET, "s")][..],
            &[(X_CLIENT_ID, "x"), (X_CLIENT_SECRET, "s")][..],
            &[(TIKTOK_CLIENT_KEY, "t"), (TIKTOK_CLIENT_SECRET, "s")][..],
            &[(TIKTOK_ADS_APP_ID, "a"), (TIKTOK_ADS_SECRET, "s")][..],
            &[(TIKTOK_DM_APP_ID, "a"), (TIKTOK_DM_SECRET, "s")][..],
            &[(LINKEDIN_CLIENT_ID, "l"), (LINKEDIN_CLIENT_SECRET, "s")][..],
            &[(GOOGLE_CLIENT_ID, "g"), (GOOGLE_CLIENT_SECRET, "s")][..],
        ] {
            let err = error(&with(app));
            assert_eq!(err.var, PUBLIC_BASE_URL, "{app:?}");
            let mut configured = app.to_vec();
            configured.push((PUBLIC_BASE_URL, "https://jeeta.example:8443"));
            let config = Config::from_map(&with(&configured)).unwrap();
            assert_eq!(
                config.apps.public_base_url().unwrap().as_str(),
                "https://jeeta.example:8443/"
            );
        }
        // Without an app it is optional, and checked when given.
        let alone =
            Config::from_map(&with(&[(PUBLIC_BASE_URL, "https://jeeta.example/")])).unwrap();
        assert_eq!(
            alone.apps.public_base_url().unwrap().as_str(),
            "https://jeeta.example/"
        );
        // https with a host alone; plain http only for a loopback host (local development).
        for good in [
            "https://jeeta.example",
            "https://jeeta.example/",
            "https://203.0.113.7:8443",
            "http://localhost:8080",
            "http://127.0.0.1:8080/",
            "http://[::1]:8080",
        ] {
            let config = Config::from_map(&with(&[(PUBLIC_BASE_URL, good)]));
            assert!(config.is_ok(), "{good}: {config:?}");
        }
        for bad in [
            "jeeta.example",
            "http://jeeta.example",
            "http://192.168.1.10",
            "https://jeeta.example/panel",
            "https://jeeta.example/?a=b",
            "https://jeeta.example/?",
            "https://jeeta.example/#top",
            "https://user:pw@jeeta.example",
            "ftp://jeeta.example",
            "https://:8443",
        ] {
            let err = error(&with(&[(PUBLIC_BASE_URL, bad)]));
            assert_eq!(err.var, PUBLIC_BASE_URL, "{bad}");
            assert!(
                !err.to_string().contains(bad),
                "the error repeats the value: {err}"
            );
        }
    }

    #[test]
    fn config_debug_never_prints_secrets() {
        let config = Config::from_map(&with(ALL_APPS)).unwrap();
        for shown in [format!("{config:?}"), format!("{:?}", config.apps)] {
            for secret in APP_SECRETS {
                assert!(!shown.contains(secret), "{secret} in {shown}");
            }
            // The ids and the public address are not secrets.
            for public in ["meta-id-1", "ig-id-1", "x-id-1", "https://jeeta.example/"] {
                assert!(shown.contains(public), "{public} missing from {shown}");
            }
        }
        // Nor does any refusal of a provider variable.
        for (var, _) in ALL_APPS {
            let mut vars = with(ALL_APPS);
            vars.remove(*var);
            if let Err(err) = Config::from_map(&vars) {
                for secret in APP_SECRETS {
                    assert!(!err.to_string().contains(secret), "{var}: {err}");
                    assert!(!format!("{err:?}").contains(secret), "{var}: {err:?}");
                }
            }
        }
    }

    /// `rust/.env.example` lists every variable the binary reads (and the tests' database URL),
    /// the provider apps and the public address blank: placeholders only.
    #[test]
    fn the_env_example_lists_every_variable() {
        let text = include_str!("../../../.env.example");
        let listed: HashMap<&str, &str> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| line.split_once('=').expect("NAME=value"))
            .collect();
        let mut expected: Vec<&str> = VARS.to_vec();
        expected.push("JEETA_TEST_DATABASE_URL");
        expected.sort_unstable();
        let mut names: Vec<&str> = listed.keys().copied().collect();
        names.sort_unstable();
        assert_eq!(names, expected);
        for var in [
            META_APP_ID,
            META_APP_SECRET,
            META_VERIFY_TOKEN,
            META_LOGIN_CONFIG_ID,
            META_WHATSAPP_CONFIG_ID,
            META_INSTAGRAM_CONFIG_ID,
            META_GRAPH_VERSION,
            // The comment flags stay off in the example: Meta's App Review decides.
            META_COMMENT_SCOPES,
            INSTAGRAM_APP_ID,
            INSTAGRAM_APP_SECRET,
            INSTAGRAM_COMMENT_SCOPES,
            INSTAGRAM_MESSAGE_SCOPES,
            X_CLIENT_ID,
            X_CLIENT_SECRET,
            X_AD_SCOPES,
            TIKTOK_CLIENT_KEY,
            TIKTOK_CLIENT_SECRET,
            // Off in the example: only once the media host is verified at TikTok.
            TIKTOK_VIDEO_PULL,
            TIKTOK_ADS_APP_ID,
            TIKTOK_ADS_SECRET,
            TIKTOK_DM_APP_ID,
            TIKTOK_DM_SECRET,
            LINKEDIN_CLIENT_ID,
            LINKEDIN_CLIENT_SECRET,
            LINKEDIN_ORG_SCOPES,
            LINKEDIN_AD_SCOPES,
            LINKEDIN_API_VERSION,
            GOOGLE_CLIENT_ID,
            GOOGLE_CLIENT_SECRET,
            PUBLIC_BASE_URL,
        ] {
            assert_eq!(listed[var], "", "{var} is a placeholder in .env.example");
        }
    }

    #[test]
    fn pinned_oauth_client_ids_are_exact_https_urls_or_the_start_fails() {
        assert_eq!(Config::from_map(&with(&[])).unwrap().oauth_client_ids, None);
        let config = Config::from_map(&with(&[(
            OAUTH_CLIENT_IDS,
            " https://claude.ai/oauth/mcp-oauth-client-metadata , https://claude.ai/oauth/claude-code-client-metadata ",
        )]))
        .unwrap();
        assert_eq!(
            config.oauth_client_ids.unwrap(),
            [
                "https://claude.ai/oauth/mcp-oauth-client-metadata",
                "https://claude.ai/oauth/claude-code-client-metadata"
            ]
        );
        // Any client's id can be pinned, not only Claude's.
        let config = Config::from_map(&with(&[(
            OAUTH_CLIENT_IDS,
            "https://chatgpt.com/oauth/codex/client.json",
        )]))
        .unwrap();
        assert_eq!(
            config.oauth_client_ids.unwrap(),
            ["https://chatgpt.com/oauth/codex/client.json"]
        );
        for bad in [
            "http://claude.ai/oauth/x",
            "https://u@claude.ai/oauth/x",
            "https://claude.ai/oauth/x?y=1",
            "https://claude.ai/oauth/x#f",
            "https://claude.ai:8443/oauth/x",
            "https://claude.ai",
            "https://localhost/oauth/x",
            "https://10.0.0.1/oauth/x",
            "https://CLAUDE.ai/oauth/x",
            "claude.ai/oauth/x",
            ",",
        ] {
            let err = Config::from_map(&with(&[(OAUTH_CLIENT_IDS, bad)])).unwrap_err();
            assert_eq!(err.var, OAUTH_CLIENT_IDS, "{bad}");
        }
    }

    #[test]
    fn oauth_clients_are_open_by_default() {
        let config = Config::from_map(&with(&[])).unwrap();
        assert_eq!(config.oauth_client_hosts, None);
        assert_eq!(config.oauth_client_ids, None);
        // Blank counts as unset, as in the shipped example file.
        let config =
            Config::from_map(&with(&[(OAUTH_CLIENT_HOSTS, " "), (OAUTH_CLIENT_IDS, "")])).unwrap();
        assert_eq!(config.oauth_client_hosts, None);
        assert_eq!(config.oauth_client_ids, None);
    }

    #[test]
    fn oauth_client_hosts_restrict_to_public_names_only() {
        let config =
            Config::from_map(&with(&[(OAUTH_CLIENT_HOSTS, " Claude.ai , example.com ")])).unwrap();
        assert_eq!(
            config.oauth_client_hosts.unwrap(),
            ["claude.ai", "example.com"]
        );
        for bad in [
            "localhost",
            "127.0.0.1",
            "claude.ai:443",
            "https://claude.ai",
            "x.internal",
            ",",
            "a@claude.ai",
        ] {
            let err = Config::from_map(&with(&[(OAUTH_CLIENT_HOSTS, bad)])).unwrap_err();
            assert_eq!(err.var, OAUTH_CLIENT_HOSTS, "{bad}");
        }
    }

    #[test]
    fn debug_output_masks_every_secret() {
        let config = Config::from_map(&with(&[
            (BOOTSTRAP_EMAIL, "op@example.test"),
            (BOOTSTRAP_PASSWORD, "a long operator password"),
            (STDIO_API_KEY, "jt_live_secretkey"),
        ]))
        .unwrap();
        let shown = format!("{config:?}");
        for secret in [
            "pw@localhost",
            "00112233",
            "a long operator password",
            "jt_live_secretkey",
        ] {
            assert!(!shown.contains(secret), "{secret} in {shown}");
        }
        assert!(shown.contains("op@example.test"), "{shown}");
    }
}

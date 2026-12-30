//! Fakes for the connector ports: a configurable [`FakeAppConfig`], and scripted provider
//! adapters ([`ScriptedConnector`], [`ScriptedOAuth`]) handed out by a [`ScriptedRegistry`].
//!
//! A scripted adapter answers each method with the results a test queued for that method, in
//! order, and records every call (with its arguments) for assertions; a [`ScriptedConnector`]
//! names the hosts it was given ([`ScriptedConnector::with_hosts`], none by default). A call with nothing queued
//! panics, naming the provider and the method: the test scripted too few answers. The one
//! exception is [`Connector::on_connected`], which every connection runs: with nothing queued it
//! answers `Ok(Value::Null)`, as the trait's default does. Nothing reaches a network.
//!
//! A [`ScriptedConnector`] also counts the probes it is answering at once
//! ([`ScriptedConnector::max_probes_in_flight`]); [`ScriptedConnector::with_probe_yields`] makes
//! each probe yield to the scheduler a few times before it answers, so that probes run
//! concurrently overlap and a bound on their concurrency can be observed.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use jt_app::ports::connectors::{
    AdAccountLimits, AdCampaignWriter, AdDay, AdLevel, AdPlacement, AdSetSpec, AdSpec,
    CampaignProviderState, CampaignSpec, CreativeSpec, LeadFormSpec,
};

use jt_app::ports::connectors::{
    AccountAudience, ConversionReporter, OwnPostRead, PostImage, SaleReport, StoryMetrics,
};
use jt_app::ports::connectors::{
    AccountMetrics, AdAccountContext, AdBudgetWriter, AdInsights, AdSet, AdSetInsights, AdStatus,
    AppSync, Asset, CallReceipt, Connector, ConnectorRegistry, ConsentRow, ConsentSync,
    DeliveryReports, DeliveryStatus, GoogleApp, InboundEventDraft, InsightsReader, InstagramApp,
    IysAnswer, LeadGenFetcher, LeadGenRecord, LinkedinApp, MailMessage, MailOriginal, MailSender,
    MailboxCursor, MailboxPoller, Media, MessagingSender, MetaApp, ModerationAction, OAuthApp,
    OAuthFlow, OAuthProvider, OwnPostsPage, OwnPostsQuery, PlatformAppConfig, PlatformScheduled,
    PolledMail, PostMetrics, PrivateReceipt, PublicPoller, PublicSurface, PublicTarget,
    PublishReceipt, PublishRequest, PublishResolution, Publisher, RecentPost, Scheduled,
    SendReceipt, SmsConsentFilter, SmsSender, SubjectFacts, Telephony, TiktokAdsApp, TiktokApp,
    TiktokCreator, TiktokDmApp, Url, XApp,
};
use jt_app::ports::connectors::{
    AdBreakdown, AdBreakdownRow, AppliedPlacements, AudienceSpec, PlacementControls, SavedAudience,
};
use jt_app::ports::connectors::{
    ChatConversation, ChatRead, ChatReader, ConversationMedia, OutboundUpload,
};
use jt_app::ports::connectors::{MessageTemplate, OutboundTemplate, TemplateDraft};
use jt_connector::{ConnectorError, Credential, ProbeResult, Provider};
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use time::{Date, OffsetDateTime};

use super::state::lock;

// ---------------------------------------------------------------------------------------------
// Platform apps
// ---------------------------------------------------------------------------------------------

/// The address [`FakeAppConfig::default`] answers.
pub const TEST_PUBLIC_BASE_URL: &str = "https://panel.test";

/// A platform app configuration a test sets field by field. The default has no app at all and
/// the public address [`TEST_PUBLIC_BASE_URL`]; [`FakeAppConfig::with_all_apps`] has them all.
/// `public_base_url: None` stands for a server whose public address is not configured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeAppConfig {
    pub meta: Option<MetaApp>,
    pub instagram: Option<InstagramApp>,
    pub x: Option<XApp>,
    pub tiktok: Option<TiktokApp>,
    pub tiktok_ads: Option<TiktokAdsApp>,
    pub tiktok_dm: Option<TiktokDmApp>,
    pub linkedin: Option<LinkedinApp>,
    pub google: Option<GoogleApp>,
    pub microsoft: Option<jt_app::ports::connectors::MicrosoftApp>,
    pub public_base_url: Option<Url>,
    /// The platform switch `JEETA_OUTREACH_ENABLED`; off by default, as on a real platform.
    pub outreach_enabled: bool,
    /// `JEETA_SHOWCASE_REVIEWERS`; empty by default.
    pub showcase_reviewers: Vec<String>,
    /// The platform switch `JEETA_TIKTOK_VIDEO_PULL`; off by default, as on a real platform.
    pub tiktok_video_pull: bool,
    /// The platform's account mailbox; none by default.
    pub account_mailbox: Option<jt_app::ports::connectors::AccountMailbox>,
}

impl Default for FakeAppConfig {
    fn default() -> Self {
        FakeAppConfig {
            meta: None,
            instagram: None,
            x: None,
            tiktok: None,
            tiktok_ads: None,
            tiktok_dm: None,
            linkedin: None,
            google: None,
            microsoft: None,
            public_base_url: Some(Url::parse(TEST_PUBLIC_BASE_URL).expect("a valid test URL")),
            outreach_enabled: false,
            showcase_reviewers: Vec::new(),
            tiktok_video_pull: false,
            account_mailbox: None,
        }
    }
}

impl FakeAppConfig {
    /// Every app configured, with test values (`meta-app-id`/`meta-app-secret`, verify token
    /// `meta-verify-token`; `instagram-app-id`/`instagram-app-secret`;
    /// `x-client-id`/`x-client-secret`; `tiktok-client-key`/`tiktok-client-secret`;
    /// `tiktok-ads-app-id`/`tiktok-ads-secret`; `tiktok-dm-app-id`/`tiktok-dm-secret`;
    /// `linkedin-client-id`/`linkedin-client-secret`, without the organization scopes;
    /// `google-client-id`/`google-client-secret`) and no optional Meta or LinkedIn settings.
    pub fn with_all_apps() -> Self {
        FakeAppConfig {
            meta: Some(MetaApp {
                app_id: "meta-app-id".into(),
                app_secret: "meta-app-secret".into(),
                verify_token: "meta-verify-token".into(),
                login_config_id: None,
                whatsapp_config_id: None,
                instagram_config_id: None,
                graph_version: None,
                comment_scopes: false,
            }),
            instagram: Some(InstagramApp {
                app_id: "instagram-app-id".into(),
                app_secret: "instagram-app-secret".into(),
                comment_scopes: false,
                message_scopes: false,
            }),
            x: Some(XApp {
                client_id: "x-client-id".into(),
                client_secret: "x-client-secret".into(),
                ad_scopes: false,
            }),
            tiktok: Some(TiktokApp {
                client_key: "tiktok-client-key".into(),
                client_secret: "tiktok-client-secret".into(),
            }),
            tiktok_ads: Some(TiktokAdsApp {
                app_id: "tiktok-ads-app-id".into(),
                secret: "tiktok-ads-secret".into(),
            }),
            tiktok_dm: Some(TiktokDmApp {
                app_id: "tiktok-dm-app-id".into(),
                secret: "tiktok-dm-secret".into(),
            }),
            linkedin: Some(LinkedinApp {
                client_id: "linkedin-client-id".into(),
                client_secret: "linkedin-client-secret".into(),
                organization_scopes: false,
                ad_scopes: false,
                api_version: None,
            }),
            google: Some(GoogleApp {
                client_id: "google-client-id".into(),
                client_secret: "google-client-secret".into(),
            }),
            microsoft: Some(jt_app::ports::connectors::MicrosoftApp {
                client_id: "microsoft-client-id".into(),
                client_secret: "MICROSOFT-SECRET-SENTINEL".into(),
            }),
            ..FakeAppConfig::default()
        }
    }
}

impl PlatformAppConfig for FakeAppConfig {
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

    fn microsoft_app(&self) -> Option<jt_app::ports::connectors::MicrosoftApp> {
        self.microsoft.clone()
    }

    fn public_base_url(&self) -> Option<Url> {
        self.public_base_url.clone()
    }

    fn showcase_reviewers(&self) -> Vec<String> {
        self.showcase_reviewers.clone()
    }
    fn outreach_enabled(&self) -> bool {
        self.outreach_enabled
    }
    fn tiktok_video_pull(&self) -> bool {
        self.tiktok_video_pull
    }

    fn account_mailbox(&self) -> Option<jt_app::ports::connectors::AccountMailbox> {
        self.account_mailbox.clone()
    }
}

// ---------------------------------------------------------------------------------------------
// Scripts
// ---------------------------------------------------------------------------------------------

/// The answers queued for one method.
struct Script<T> {
    queue: Mutex<VecDeque<T>>,
}

impl<T> Default for Script<T> {
    fn default() -> Self {
        Script {
            queue: Mutex::new(VecDeque::new()),
        }
    }
}

impl<T> Script<T> {
    fn push(&self, answer: T) {
        lock(&self.queue).push_back(answer);
    }

    /// The next answer, if one is queued.
    fn try_next(&self) -> Option<T> {
        lock(&self.queue).pop_front()
    }

    /// The next answer; panics when none is queued.
    fn next(&self, adapter: &str, provider: Provider, what: &str) -> T {
        lock(&self.queue).pop_front().unwrap_or_else(|| {
            panic!(
                "{adapter}({}): no {what} scripted: the test queued fewer answers than were asked \
                 for",
                provider.key()
            )
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The scripted connector
// ---------------------------------------------------------------------------------------------

/// A file named by a webhook's address a [`ScriptedConnector`] was asked for
/// (`MessagingSender::fetch_webhook_media`): the capability's kind, the address, the message's
/// id, the file's index and the largest size allowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebhookMediaCall {
    pub kind: String,
    pub url: String,
    pub message_id: String,
    pub index: u8,
    pub max_bytes: usize,
}

/// One call a [`ScriptedConnector`] received, with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectorCall {
    FirstComment {
        credential: Credential,
        public: Value,
        external_id: String,
        text: String,
    },
    AccountLimits {
        credential: Credential,
        public: Value,
    },
    FindByName {
        credential: Credential,
        public: Value,
        level: AdLevel,
        name: String,
    },
    CreateCampaign {
        credential: Credential,
        public: Value,
        spec: CampaignSpec,
    },
    CreateAdset {
        credential: Credential,
        public: Value,
        spec: AdSetSpec,
    },
    UploadImage {
        credential: Credential,
        public: Value,
        bytes: Vec<u8>,
        name: String,
    },
    UploadVideo {
        credential: Credential,
        public: Value,
        url: url::Url,
        name: String,
    },
    /// A video sent as its bytes (`video_by_bytes`); scripted by `push_upload_video`.
    UploadVideoFile {
        credential: Credential,
        public: Value,
        bytes: usize,
        name: String,
    },
    CreateLeadForm {
        credential: Credential,
        public: Value,
        spec: LeadFormSpec,
    },
    CreateCreative {
        credential: Credential,
        public: Value,
        spec: CreativeSpec,
    },
    CreateAd {
        credential: Credential,
        public: Value,
        spec: AdSpec,
    },
    CampaignState {
        credential: Credential,
        public: Value,
        campaign_id: String,
    },
    AdDays {
        credential: Credential,
        public: Value,
        campaign_id: String,
        objective: jt_app::ports::connectors::AdObjective,
        since: Date,
        until: Date,
    },
    Preview {
        credential: Credential,
        public: Value,
        creative: CreativeSpec,
        placement: AdPlacement,
    },

    SetAdStatus {
        credential: Credential,
        entity_id: String,
        status: AdStatus,
    },
    AdAccountContext {
        credential: Credential,
        public: Value,
    },
    AdSetInsights {
        credential: Credential,
        public: Value,
        since: Date,
        until: Date,
    },
    ResolveAdset {
        credential: Credential,
        public: Value,
        ad_id: String,
    },
    Probe {
        credential: Credential,
        public: Value,
    },
    Refresh {
        credential: Credential,
    },
    OnConnected {
        credential: Credential,
        public: Value,
    },
    SendSms {
        credential: Credential,
        to: String,
        text: String,
        reference: Option<String>,
        filter: SmsConsentFilter,
    },
    SendMail {
        workspace_id: WorkspaceId,
        credential: Credential,
        message: MailMessage,
    },
    MailboxPoll {
        workspace_id: WorkspaceId,
        credential: Credential,
        public: Value,
        cursor: MailboxCursor,
    },
    Publish {
        credential: Credential,
        public: Value,
        request: PublishRequest,
    },
    /// A post left with the provider's own scheduler to go out at `at`.
    Schedule {
        credential: Credential,
        public: Value,
        request: PublishRequest,
        at: OffsetDateTime,
    },
    /// A scheduled post asked back from the provider.
    Withdraw {
        credential: Credential,
        public: Value,
        receipt: PublishReceipt,
    },
    PostMetrics {
        credential: Credential,
        public: Value,
        post_id: String,
    },
    AccountMetrics {
        credential: Credential,
        public: Value,
    },
    SendText {
        credential: Credential,
        public: Value,
        recipient_id: String,
        text: String,
    },
    /// `MessagingSender::send_image`: the image's address and type, and its caption.
    SendImage {
        public: Value,
        recipient_id: String,
        url: String,
        mime: String,
        caption: String,
    },
    /// `MessagingSender::send_file`: the file's address, how it goes, its type and name, whether
    /// it is a voice message, and its caption.
    SendFile {
        public: Value,
        recipient_id: String,
        url: String,
        kind: jt_app::ports::connectors::OutboundFileKind,
        mime: String,
        filename: String,
        voice: bool,
        caption: String,
    },
    /// `MessagingSender::send_template`: the template and its values.
    SendTemplate {
        public: Value,
        recipient_id: String,
        template: OutboundTemplate,
    },
    SetDailyBudget {
        credential: Credential,
        entity_id: String,
        minor: i64,
    },
    ListAdsets {
        credential: Credential,
        public: Value,
    },
    Insights {
        credential: Credential,
        public: Value,
        since: Date,
        until: Date,
    },
    FetchLeadGen {
        credential: Credential,
        leadgen_id: String,
    },
    ReportSale {
        credential: Credential,
        public: Value,
        sale: SaleReport,
    },
    ClickToCall {
        credential: Credential,
        public: Value,
        from_ext: String,
        to: String,
    },
    Hangup {
        credential: Credential,
        call_id: String,
    },
    TransferCall {
        credential: Credential,
        call_id: String,
        to_ext: String,
    },
    CallRecords {
        credential: Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    },
    ConsentAdd {
        credential: Credential,
        rows: Vec<ConsentRow>,
    },
    ConsentSearch {
        credential: Credential,
        recipient: String,
        channel: String,
    },
    Report {
        credential: Credential,
        job_ids: Vec<String>,
    },
    Inbox {
        credential: Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    },
}

/// A provider adapter implementing [`Connector`] and every operation trait, answering from the
/// queues its `push_*` methods fill (one queue per method) and recording every call.
type SendHook =
    Box<dyn FnOnce() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send>;

pub struct ScriptedConnector {
    account_limits: Script<Result<AdAccountLimits, ConnectorError>>,
    find_by_name: Script<Result<Option<String>, ConnectorError>>,
    create_campaign: Script<Result<String, ConnectorError>>,
    create_adset: Script<Result<String, ConnectorError>>,
    upload_image: Script<Result<String, ConnectorError>>,
    upload_video: Script<Result<String, ConnectorError>>,
    create_lead_form: Script<Result<String, ConnectorError>>,
    create_creative: Script<Result<String, ConnectorError>>,
    create_ad: Script<Result<String, ConnectorError>>,
    campaign_state: Script<Result<CampaignProviderState, ConnectorError>>,
    ad_days: Script<Result<Vec<AdDay>, ConnectorError>>,
    /// What an ad agent reads and sets beyond a campaign answers from here; each is `Ok(None)`
    /// when nothing is queued.
    breakdown: Script<Result<Option<Vec<AdBreakdownRow>>, ConnectorError>>,
    breakdown_calls: Mutex<Vec<(String, AdBreakdown, Date, Date)>>,
    saved_audiences: Script<Result<Option<Vec<SavedAudience>>, ConnectorError>>,
    created_audiences: Mutex<Vec<(String, AudienceSpec)>>,
    #[allow(clippy::type_complexity)]
    filled_audiences: Mutex<Vec<(String, Vec<jt_app::ports::connectors::HashedContact>, bool)>>,
    placement_controls: Mutex<Option<PlacementControls>>,
    applied_placements: Script<Result<Option<AppliedPlacements>, ConnectorError>>,
    preview: Script<Result<String, ConnectorError>>,

    provider: Provider,
    hosts: &'static [&'static str],
    calls: Mutex<Vec<ConnectorCall>>,
    /// How many times a probe yields to the scheduler before it answers.
    probe_yields: usize,
    /// The probes being answered now, and the most there ever were at once.
    probes_in_flight: AtomicUsize,
    max_probes_in_flight: AtomicUsize,
    probe: Script<ProbeResult>,
    refresh: Script<Result<Option<Credential>, ConnectorError>>,
    on_connected: Script<Result<Value, ConnectorError>>,
    sms: Script<Result<SendReceipt, ConnectorError>>,
    mail: Script<Result<SendReceipt, ConnectorError>>,
    mailbox_poll: Script<Result<(Vec<PolledMail>, MailboxCursor), ConnectorError>>,
    mail_original: Script<Result<Option<MailOriginal>, ConnectorError>>,
    mail_original_calls: Mutex<Vec<String>>,
    send_hooks: Script<SendHook>,
    ad_read_hooks: Script<SendHook>,
    publish: Script<Result<PublishReceipt, ConnectorError>>,
    /// Publication statuses answer from here, `Ok(None)` (the trait's default: the receipt is the
    /// post) when nothing is queued; the receipts asked about are kept apart from
    /// [`ScriptedConnector::calls`] (see [`ScriptedConnector::resolve_calls`]).
    resolve: Script<Result<Option<PublishResolution>, ConnectorError>>,
    resolve_calls: Mutex<Vec<PublishReceipt>>,
    /// The window this provider's own scheduler takes a post in
    /// ([`ScriptedConnector::with_scheduler`]); `None`, as the trait's default: it has none. It
    /// takes a post that is not a story and carries at most one medium, as the one real
    /// scheduler does.
    schedule_window: Option<(time::Duration, time::Duration)>,
    /// Posts left with the scheduler answer from here; each is a recorded
    /// [`ConnectorCall::Schedule`].
    schedule: Script<Result<PublishReceipt, ConnectorError>>,
    /// Where a scheduled post stands answers from here, `Ok(Scheduled::Waiting)` when nothing is
    /// queued; the receipts asked about are kept apart from [`ScriptedConnector::calls`] (see
    /// [`ScriptedConnector::scheduled_calls`]).
    scheduled: Script<Result<Scheduled, ConnectorError>>,
    scheduled_calls: Mutex<Vec<PublishReceipt>>,
    /// Withdrawals answer from here; each is a recorded [`ConnectorCall::Withdraw`].
    withdraw: Script<Result<bool, ConnectorError>>,
    /// What [`Publisher::scheduled_list`] answers next; `Ok(None)` when nothing is queued.
    scheduled_list: Mutex<VecDeque<Result<Option<Vec<PlatformScheduled>>, ConnectorError>>>,
    /// Revocations answer from here, `Ok(())` (the trait's default) when nothing is queued; the
    /// credentials revoked are kept apart from [`ScriptedConnector::calls`] (see
    /// [`ScriptedConnector::revoke_calls`]).
    revoke: Script<Result<(), ConnectorError>>,
    revoke_calls: Mutex<Vec<Credential>>,
    unsubscribe: Script<Result<(), ConnectorError>>,
    unsubscribe_calls: Mutex<Vec<Credential>>,
    /// The account's posting settings answer from here, `Ok(None)` (the trait's default: no
    /// posting screen) when nothing is queued; the accounts asked about (their `public`) are kept
    /// apart from [`ScriptedConnector::calls`] (see [`ScriptedConnector::creator_info_calls`]).
    creator_info: Script<Result<Option<TiktokCreator>, ConnectorError>>,
    creator_info_calls: Mutex<Vec<Value>>,
    post_metrics: Script<Result<PostMetrics, ConnectorError>>,
    account_metrics: Script<Result<AccountMetrics, ConnectorError>>,
    /// An account's recent posts answer from here, `Ok(None)` (the trait's default: not listed)
    /// when nothing is queued; the limits asked for are kept apart from
    /// [`ScriptedConnector::calls`] (see [`ScriptedConnector::recent_posts_calls`]).
    recent_posts: Script<Result<Option<Vec<RecentPost>>, ConnectorError>>,
    recent_posts_calls: Mutex<Vec<u32>>,
    /// An account's own posts answer from here, `Ok(None)` (the trait's default: not listed)
    /// when nothing is queued; the queries are kept apart from [`ScriptedConnector::calls`]
    /// (see [`ScriptedConnector::own_posts_calls`]).
    own_posts: Script<Result<Option<OwnPostsPage>, ConnectorError>>,
    own_posts_calls: Mutex<Vec<OwnPostsQuery>>,
    /// What [`Publisher::passing_failure_posted_nothing`] answers; `true` until set.
    passing_posted_nothing: Mutex<bool>,
    /// An own post's image answers from here, `Ok(None)` when nothing is queued; the posts and
    /// items asked for (with the largest size allowed) are kept apart from
    /// [`ScriptedConnector::calls`] (see [`ScriptedConnector::story_metrics_calls`]).
    story_metrics: Script<Result<Option<StoryMetrics>, ConnectorError>>,
    story_metrics_calls: Mutex<Vec<String>>,
    /// [`ScriptedConnector::calls`] (see [`ScriptedConnector::own_post_image_calls`]).
    own_post_image: Script<Result<Option<PostImage>, ConnectorError>>,
    own_post_image_calls: Mutex<Vec<(String, u32, usize)>>,
    /// One own post in depth and an account's audience answer from here, `Ok(None)` when
    /// nothing is queued.
    own_post: Script<Result<Option<OwnPostRead>, ConnectorError>>,
    own_post_calls: Mutex<Vec<(String, bool)>>,
    audience: Script<Result<Option<AccountAudience>, ConnectorError>>,
    send_text: Script<Result<SendReceipt, ConnectorError>>,
    /// Whether a text send with no result queued is accepted (with a receipt of its own) instead
    /// of panicking ([`ScriptedConnector::accept_unscripted_texts`]).
    accept_unscripted_texts: std::sync::atomic::AtomicBool,
    /// Sender-name lookups answer from here, `Ok(None)` when nothing is queued; they are kept
    /// apart from [`ScriptedConnector::calls`] (see [`ScriptedConnector::sender_name_calls`]).
    sender_name: Script<Result<Option<String>, ConnectorError>>,
    sender_name_calls: Mutex<Vec<String>>,
    /// The WhatsApp message templates the account holds, and the refusal every read or creation
    /// of one answers with when set.
    templates: Mutex<Vec<MessageTemplate>>,
    templates_refusal: Mutex<Option<ConnectorError>>,
    /// Media files answer from here, `Ok(None)` when the script runs dry; the media ids asked
    /// for (with the largest size allowed) are kept apart from [`ScriptedConnector::calls`].
    media: Script<Result<Option<Media>, ConnectorError>>,
    media_calls: Mutex<Vec<(String, usize)>>,
    /// Files named by a webhook's address answer from here, `Ok(None)` when the script runs dry;
    /// what was asked for (the address, the message's id, the index and the largest size allowed)
    /// is kept apart from [`ScriptedConnector::calls`].
    webhook_media: Script<Result<Option<Media>, ConnectorError>>,
    webhook_media_calls: Mutex<Vec<WebhookMediaCall>>,
    /// Stories answer from here, `Ok(None)` when the script runs dry; what was asked for (the
    /// capability's kind, the address and the largest size allowed) is kept apart from
    /// [`ScriptedConnector::calls`].
    story: Script<Result<Option<Media>, ConnectorError>>,
    story_calls: Mutex<Vec<(String, String, usize)>>,
    /// Files a conversation names by media id answer from here, `Ok(None)` when the script runs
    /// dry; what was asked for (the ids, with the largest size allowed) is kept apart from
    /// [`ScriptedConnector::calls`].
    conversation_media: Script<Result<Option<Media>, ConnectorError>>,
    conversation_media_calls: Mutex<Vec<(ConversationMedia, usize)>>,
    /// Uploads (`MessagingSender::send_upload`) answer from the send script; what was sent (the
    /// recipient and the file) is kept apart from [`ScriptedConnector::calls`].
    upload_calls: Mutex<Vec<(String, OutboundUpload)>>,
    /// Conversations read back answer from here, an empty read when the script runs dry; the
    /// conversations asked for are kept apart from [`ScriptedConnector::calls`].
    chat_read: Script<Result<ChatRead, ConnectorError>>,
    chat_read_calls: Mutex<Vec<String>>,
    /// The conversations listed as active answer from here, none when the script runs dry; what
    /// was asked (since when, how many) is kept apart from [`ScriptedConnector::calls`].
    chat_recent: Script<Result<Vec<ChatConversation>, ConnectorError>>,
    chat_recent_calls: Mutex<Vec<(OffsetDateTime, usize)>>,
    /// [`ChatReader::images_allowed`]'s answers; unscripted, an error (unknown).
    chat_images: Script<Result<bool, ConnectorError>>,
    chat_images_calls: Mutex<Vec<String>>,
    /// The WhatsApp Business app's one-time sharing answers from here, `Ok(None)` (the trait's
    /// default) when nothing is queued; the requests (their `public`'s external id, and what was
    /// asked) are kept apart from [`ScriptedConnector::calls`] (see
    /// [`ScriptedConnector::app_sync_calls`]).
    app_sync: Script<Result<Option<SendReceipt>, ConnectorError>>,
    app_sync_calls: Mutex<Vec<(Value, AppSync)>>,
    set_status: Script<Result<(), ConnectorError>>,
    account_context: Script<Result<AdAccountContext, ConnectorError>>,
    adset_insights: Script<Result<Vec<AdSetInsights>, ConnectorError>>,
    resolve_adset: Script<Result<Option<String>, ConnectorError>>,
    set_daily_budget: Script<Result<(), ConnectorError>>,
    list_adsets: Script<Result<Vec<AdSet>, ConnectorError>>,
    insights: Script<Result<Vec<AdInsights>, ConnectorError>>,
    leadgen: Script<Result<LeadGenRecord, ConnectorError>>,
    report_sale: Script<Result<(), ConnectorError>>,
    page_speaks_for: Script<Result<bool, ConnectorError>>,
    click_to_call: Script<Result<CallReceipt, ConnectorError>>,
    hangup: Script<Result<(), ConnectorError>>,
    transfer: Script<Result<(), ConnectorError>>,
    call_records: Script<Result<Vec<InboundEventDraft>, ConnectorError>>,
    numbers: Script<Result<Vec<String>, ConnectorError>>,
    consent_add: Script<Result<SendReceipt, ConnectorError>>,
    consent_search: Script<Result<IysAnswer, ConnectorError>>,
    report: Script<Result<Vec<DeliveryStatus>, ConnectorError>>,
    inbox: Script<Result<Vec<InboundEventDraft>, ConnectorError>>,
}

impl ScriptedConnector {
    pub fn push_account_limits(&self, result: Result<AdAccountLimits, ConnectorError>) {
        self.account_limits.push(result);
    }
    pub fn push_find_by_name(&self, result: Result<Option<String>, ConnectorError>) {
        self.find_by_name.push(result);
    }
    pub fn push_create_campaign(&self, result: Result<String, ConnectorError>) {
        self.create_campaign.push(result);
    }
    pub fn push_create_adset(&self, result: Result<String, ConnectorError>) {
        self.create_adset.push(result);
    }
    pub fn push_upload_image(&self, result: Result<String, ConnectorError>) {
        self.upload_image.push(result);
    }
    pub fn push_upload_video(&self, result: Result<String, ConnectorError>) {
        self.upload_video.push(result);
    }
    pub fn push_create_lead_form(&self, result: Result<String, ConnectorError>) {
        self.create_lead_form.push(result);
    }
    pub fn push_create_creative(&self, result: Result<String, ConnectorError>) {
        self.create_creative.push(result);
    }
    pub fn push_create_ad(&self, result: Result<String, ConnectorError>) {
        self.create_ad.push(result);
    }
    pub fn push_campaign_state(&self, result: Result<CampaignProviderState, ConnectorError>) {
        self.campaign_state.push(result);
    }
    pub fn push_ad_days(&self, result: Result<Vec<AdDay>, ConnectorError>) {
        self.ad_days.push(result);
    }
    pub fn push_preview(&self, result: Result<String, ConnectorError>) {
        self.preview.push(result);
    }

    pub fn push_resolve_adset(&self, result: Result<Option<String>, ConnectorError>) {
        self.resolve_adset.push(result);
    }
    pub fn push_adset_insights(&self, result: Result<Vec<AdSetInsights>, ConnectorError>) {
        self.adset_insights.push(result);
    }
    pub fn push_account_context(&self, result: Result<AdAccountContext, ConnectorError>) {
        self.account_context.push(result);
    }
    pub fn push_set_status(&self, result: Result<(), ConnectorError>) {
        self.set_status.push(result);
    }
    /// An adapter for `provider` with nothing queued, reaching no host
    /// ([`with_hosts`](Self::with_hosts) names some).
    pub fn new(provider: Provider) -> Self {
        ScriptedConnector {
            account_limits: Script::default(),
            find_by_name: Script::default(),
            create_campaign: Script::default(),
            create_adset: Script::default(),
            upload_image: Script::default(),
            upload_video: Script::default(),
            create_lead_form: Script::default(),
            create_creative: Script::default(),
            create_ad: Script::default(),
            campaign_state: Script::default(),
            ad_days: Script::default(),
            breakdown: Script::default(),
            breakdown_calls: Mutex::default(),
            saved_audiences: Script::default(),
            created_audiences: Mutex::default(),
            filled_audiences: Mutex::default(),
            placement_controls: Mutex::default(),
            applied_placements: Script::default(),
            preview: Script::default(),
            provider,
            hosts: &[],
            calls: Mutex::new(Vec::new()),
            probe_yields: 0,
            probes_in_flight: AtomicUsize::new(0),
            max_probes_in_flight: AtomicUsize::new(0),
            probe: Script::default(),
            refresh: Script::default(),
            on_connected: Script::default(),
            sms: Script::default(),
            mail: Script::default(),
            mailbox_poll: Script::default(),
            mail_original: Script::default(),
            mail_original_calls: Mutex::default(),
            send_hooks: Script::default(),
            ad_read_hooks: Script::default(),
            publish: Script::default(),
            resolve: Script::default(),
            resolve_calls: Mutex::default(),
            schedule_window: None,
            schedule: Script::default(),
            scheduled: Script::default(),
            scheduled_calls: Mutex::default(),
            withdraw: Script::default(),
            scheduled_list: Mutex::default(),
            revoke: Script::default(),
            revoke_calls: Mutex::default(),
            unsubscribe: Script::default(),
            unsubscribe_calls: Mutex::default(),
            creator_info: Script::default(),
            creator_info_calls: Mutex::default(),
            post_metrics: Script::default(),
            account_metrics: Script::default(),
            recent_posts: Script::default(),
            recent_posts_calls: Mutex::default(),
            own_posts: Script::default(),
            own_posts_calls: Mutex::default(),
            passing_posted_nothing: Mutex::new(true),
            story_metrics: Script::default(),
            story_metrics_calls: Mutex::default(),
            own_post_image: Script::default(),
            own_post_image_calls: Mutex::default(),
            own_post: Script::default(),
            own_post_calls: Mutex::default(),
            audience: Script::default(),
            send_text: Script::default(),
            accept_unscripted_texts: std::sync::atomic::AtomicBool::new(false),
            sender_name: Script::default(),
            sender_name_calls: Mutex::default(),
            templates: Mutex::default(),
            templates_refusal: Mutex::default(),
            media: Script::default(),
            media_calls: Mutex::default(),
            webhook_media: Script::default(),
            webhook_media_calls: Mutex::default(),
            story: Script::default(),
            story_calls: Mutex::default(),
            conversation_media: Script::default(),
            conversation_media_calls: Mutex::default(),
            upload_calls: Mutex::default(),
            chat_read: Script::default(),
            chat_read_calls: Mutex::default(),
            chat_recent: Script::default(),
            chat_recent_calls: Mutex::default(),
            chat_images: Script::default(),
            chat_images_calls: Mutex::default(),
            app_sync: Script::default(),
            app_sync_calls: Mutex::default(),
            set_status: Script::default(),
            account_context: Script::default(),
            adset_insights: Script::default(),
            resolve_adset: Script::default(),
            set_daily_budget: Script::default(),
            list_adsets: Script::default(),
            insights: Script::default(),
            leadgen: Script::default(),
            report_sale: Script::default(),
            page_speaks_for: Script::default(),
            click_to_call: Script::default(),
            hangup: Script::default(),
            transfer: Script::default(),
            call_records: Script::default(),
            numbers: Script::default(),
            consent_add: Script::default(),
            consent_search: Script::default(),
            report: Script::default(),
            inbox: Script::default(),
        }
    }

    /// The adapter answering `hosts` from [`Connector::hosts`].
    pub fn with_hosts(mut self, hosts: &'static [&'static str]) -> Self {
        self.hosts = hosts;
        self
    }

    /// The adapter with a scheduler of its own that takes a post between `earliest` and
    /// `latest` ahead of its time ([`Publisher::schedule_window`]).
    pub fn with_scheduler(mut self, earliest: time::Duration, latest: time::Duration) -> Self {
        self.schedule_window = Some((earliest, latest));
        self
    }

    /// The adapter yielding `yields` times to the scheduler inside every probe, before it
    /// answers, so that concurrent probes overlap.
    pub fn with_probe_yields(mut self, yields: usize) -> Self {
        self.probe_yields = yields;
        self
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<ConnectorCall> {
        lock(&self.calls).clone()
    }

    /// The most probes this adapter was answering at the same time.
    pub fn max_probes_in_flight(&self) -> usize {
        self.max_probes_in_flight.load(Ordering::SeqCst)
    }

    pub fn push_probe(&self, result: ProbeResult) {
        self.probe.push(result);
    }

    pub fn push_refresh(&self, result: Result<Option<Credential>, ConnectorError>) {
        self.refresh.push(result);
    }

    /// Queues an answer of [`Connector::on_connected`]; with none queued it answers
    /// `Ok(Value::Null)`.
    pub fn push_on_connected(&self, result: Result<Value, ConnectorError>) {
        self.on_connected.push(result);
    }

    /// Queue the exact outcome, including uncertain writes and an optional reported cost.
    pub fn push_sms(&self, result: Result<SendReceipt, ConnectorError>) {
        self.sms.push(result);
    }

    pub fn push_mail(&self, result: Result<SendReceipt, ConnectorError>) {
        self.mail.push(result);
    }

    /// A poll's answer of drafts alone: emails without attachments' bytes.
    pub fn push_mailbox_poll(
        &self,
        result: Result<(Vec<InboundEventDraft>, MailboxCursor), ConnectorError>,
    ) {
        self.mailbox_poll.push(
            result.map(|(drafts, cursor)| {
                (drafts.into_iter().map(PolledMail::from).collect(), cursor)
            }),
        );
    }

    /// A poll's answer of emails with their attachments' bytes.
    pub fn push_mailbox_poll_mail(
        &self,
        result: Result<(Vec<PolledMail>, MailboxCursor), ConnectorError>,
    ) {
        self.mailbox_poll.push(result);
    }

    /// Queues the answer to the next original email read ([`MailboxPoller::original`]).
    pub fn push_mail_original(&self, result: Result<Option<MailOriginal>, ConnectorError>) {
        self.mail_original.push(result);
    }

    /// The event ids whose original emails were asked for, in order.
    pub fn mail_original_calls(&self) -> Vec<String> {
        lock(&self.mail_original_calls).clone()
    }

    pub fn push_publish(&self, result: Result<PublishReceipt, ConnectorError>) {
        self.publish.push(result);
    }

    /// Queues what the next [`Publisher::schedule`] answers.
    pub fn push_schedule(&self, result: Result<PublishReceipt, ConnectorError>) {
        self.schedule.push(result);
    }

    /// Queues what the next [`Publisher::scheduled`] answers.
    pub fn push_scheduled(&self, result: Result<Scheduled, ConnectorError>) {
        self.scheduled.push(result);
    }

    /// The receipts [`Publisher::scheduled`] was asked about, in order.
    pub fn scheduled_calls(&self) -> Vec<PublishReceipt> {
        lock(&self.scheduled_calls).clone()
    }

    /// Queues what the next [`Publisher::withdraw`] answers.
    pub fn push_withdraw(&self, result: Result<bool, ConnectorError>) {
        self.withdraw.push(result);
    }

    /// Queues what the next [`Publisher::scheduled_list`] answers (it answers `Ok(None)`, a
    /// provider without a scheduler to read, while nothing is queued).
    pub fn push_scheduled_list(
        &self,
        result: Result<Option<Vec<PlatformScheduled>>, ConnectorError>,
    ) {
        lock(&self.scheduled_list).push_back(result);
    }

    /// Queues what the next [`Publisher::resolve`] answers.
    pub fn push_resolve(&self, result: Result<Option<PublishResolution>, ConnectorError>) {
        self.resolve.push(result);
    }

    /// The receipts [`Publisher::resolve`] was asked about, in order.
    pub fn resolve_calls(&self) -> Vec<PublishReceipt> {
        lock(&self.resolve_calls).clone()
    }

    /// Queues what the next [`Connector::revoke`] answers.
    pub fn push_revoke(&self, result: Result<(), ConnectorError>) {
        self.revoke.push(result);
    }

    /// The credentials [`Connector::revoke`] was asked to give back, in order.
    pub fn revoke_calls(&self) -> Vec<Credential> {
        lock(&self.revoke_calls).clone()
    }

    /// Queues what the next [`Connector::unsubscribe`] answers.
    pub fn push_unsubscribe(&self, result: Result<(), ConnectorError>) {
        self.unsubscribe.push(result);
    }

    /// The credentials [`Connector::unsubscribe`] was asked to end the subscription of, in order.
    pub fn unsubscribe_calls(&self) -> Vec<Credential> {
        lock(&self.unsubscribe_calls).clone()
    }

    /// Queues what the next [`Publisher::creator_info`] answers.
    pub fn push_creator_info(&self, result: Result<Option<TiktokCreator>, ConnectorError>) {
        self.creator_info.push(result);
    }

    /// The accounts (their `public`) [`Publisher::creator_info`] was asked about, in order.
    pub fn creator_info_calls(&self) -> Vec<Value> {
        lock(&self.creator_info_calls).clone()
    }

    pub fn push_post_metrics(&self, result: Result<PostMetrics, ConnectorError>) {
        self.post_metrics.push(result);
    }

    pub fn push_account_metrics(&self, result: Result<AccountMetrics, ConnectorError>) {
        self.account_metrics.push(result);
    }

    /// Queues what the next [`InsightsReader::recent_posts`] answers.
    pub fn push_recent_posts(&self, result: Result<Option<Vec<RecentPost>>, ConnectorError>) {
        self.recent_posts.push(result);
    }

    /// The limits [`InsightsReader::recent_posts`] was asked for, in order.
    pub fn recent_posts_calls(&self) -> Vec<u32> {
        lock(&self.recent_posts_calls).clone()
    }

    /// Sets what [`Publisher::passing_failure_posted_nothing`] answers.
    pub fn set_passing_failure_posted_nothing(&self, promises: bool) {
        *self.passing_posted_nothing.lock().unwrap() = promises;
    }
    /// Queues what the next [`InsightsReader::own_posts`] answers.
    pub fn push_own_posts(&self, result: Result<Option<OwnPostsPage>, ConnectorError>) {
        self.own_posts.push(result);
    }

    /// The queries [`InsightsReader::own_posts`] was asked, in order.
    pub fn own_posts_calls(&self) -> Vec<OwnPostsQuery> {
        lock(&self.own_posts_calls).clone()
    }

    /// Queues what the next [`InsightsReader::story_metrics`] answers.
    pub fn push_story_metrics(&self, result: Result<Option<StoryMetrics>, ConnectorError>) {
        self.story_metrics.push(result);
    }

    /// The stories [`InsightsReader::story_metrics`] was asked about, in order.
    pub fn story_metrics_calls(&self) -> Vec<String> {
        lock(&self.story_metrics_calls).clone()
    }

    /// Queues what the next [`InsightsReader::own_post_image`] answers.
    pub fn push_own_post_image(&self, result: Result<Option<PostImage>, ConnectorError>) {
        self.own_post_image.push(result);
    }

    /// The `(post_id, index, max_bytes)` [`InsightsReader::own_post_image`] was asked, in order.
    pub fn own_post_image_calls(&self) -> Vec<(String, u32, usize)> {
        lock(&self.own_post_image_calls).clone()
    }

    /// Queues what the next [`AdCampaignWriter::breakdown`] answers.
    pub fn push_breakdown(&self, result: Result<Option<Vec<AdBreakdownRow>>, ConnectorError>) {
        self.breakdown.push(result);
    }

    /// The `(campaign_id, by, since, until)` [`AdCampaignWriter::breakdown`] was asked.
    pub fn breakdown_calls(&self) -> Vec<(String, AdBreakdown, Date, Date)> {
        lock(&self.breakdown_calls).clone()
    }

    /// Queues what the next [`AdCampaignWriter::audiences`] answers.
    pub fn push_saved_audiences(&self, result: Result<Option<Vec<SavedAudience>>, ConnectorError>) {
        self.saved_audiences.push(result);
    }

    /// The `(name, spec)` of every audience [`AdCampaignWriter::create_audience`] made.
    pub fn created_audiences(&self) -> Vec<(String, AudienceSpec)> {
        lock(&self.created_audiences).clone()
    }

    /// The `(audience id, members, replace)` of every [`AdCampaignWriter::fill_audience`].
    pub fn filled_audiences(
        &self,
    ) -> Vec<(String, Vec<jt_app::ports::connectors::HashedContact>, bool)> {
        lock(&self.filled_audiences).clone()
    }

    /// Gives the ad account placement controls (it has none until then).
    pub fn set_placement_controls(&self, controls: PlacementControls) {
        *lock(&self.placement_controls) = Some(controls);
    }

    /// Queues what the next [`AdCampaignWriter::applied_placements`] answers.
    pub fn push_applied_placements(
        &self,
        result: Result<Option<AppliedPlacements>, ConnectorError>,
    ) {
        self.applied_placements.push(result);
    }

    /// Queues what the next [`InsightsReader::own_post`] answers.
    pub fn push_own_post(&self, result: Result<Option<OwnPostRead>, ConnectorError>) {
        self.own_post.push(result);
    }

    /// The `(post_id, insights)` [`InsightsReader::own_post`] was asked, in order.
    pub fn own_post_calls(&self) -> Vec<(String, bool)> {
        lock(&self.own_post_calls).clone()
    }

    /// Queues what the next [`InsightsReader::audience`] answers.
    pub fn push_audience(&self, result: Result<Option<AccountAudience>, ConnectorError>) {
        self.audience.push(result);
    }

    /// Run after recording a provider write, before its result. Supports races and crashes.
    pub fn push_ad_read_hook<F, Fut>(&self, hook: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        self.ad_read_hooks.push(Box::new(move || Box::pin(hook())));
    }
    pub fn push_send_hook<F, Fut>(&self, hook: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        self.send_hooks.push(Box::new(move || Box::pin(hook())));
    }
    async fn after_send(&self) {
        if let Some(hook) = self.send_hooks.try_next() {
            hook().await;
        }
    }
    /// The account's message templates from now on.
    pub fn set_templates(&self, templates: Vec<MessageTemplate>) {
        *lock(&self.templates) = templates;
    }

    /// Every read or creation of a template answers `refusal` from now on.
    pub fn refuse_templates(&self, refusal: ConnectorError) {
        *lock(&self.templates_refusal) = Some(refusal);
    }

    pub fn push_send_text(&self, result: Result<SendReceipt, ConnectorError>) {
        self.send_text.push(result);
    }

    /// From now on a text send with no result queued is accepted, its receipt numbered by the
    /// sends so far, instead of panicking: for a test whose subject is not what the sends answer.
    /// Every send is still recorded ([`ScriptedConnector::calls`]).
    pub fn accept_unscripted_texts(&self) {
        self.accept_unscripted_texts
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn push_set_daily_budget(&self, result: Result<(), ConnectorError>) {
        self.set_daily_budget.push(result);
    }

    pub fn push_list_adsets(&self, result: Result<Vec<AdSet>, ConnectorError>) {
        self.list_adsets.push(result);
    }

    pub fn push_insights(&self, result: Result<Vec<AdInsights>, ConnectorError>) {
        self.insights.push(result);
    }

    pub fn push_leadgen(&self, result: Result<LeadGenRecord, ConnectorError>) {
        self.leadgen.push(result);
    }

    /// Queues the answer to the next sale reported back ([`ConversionReporter::report_sale`]).
    pub fn push_report_sale(&self, result: Result<(), ConnectorError>) {
        self.report_sale.push(result);
    }

    /// Queues the answer to the next [`ConversionReporter::page_speaks_for`].
    pub fn push_page_speaks_for(&self, result: Result<bool, ConnectorError>) {
        self.page_speaks_for.push(result);
    }

    pub fn push_sender_name(&self, result: Result<Option<String>, ConnectorError>) {
        self.sender_name.push(result);
    }

    /// The sender ids whose names were asked for, in order.
    pub fn sender_name_calls(&self) -> Vec<String> {
        lock(&self.sender_name_calls).clone()
    }

    pub fn push_media(&self, result: Result<Option<Media>, ConnectorError>) {
        self.media.push(result);
    }

    /// The media ids asked for so far, each with the largest size allowed.
    pub fn media_calls(&self) -> Vec<(String, usize)> {
        lock(&self.media_calls).clone()
    }

    pub fn push_webhook_media(&self, result: Result<Option<Media>, ConnectorError>) {
        self.webhook_media.push(result);
    }

    /// The files named by a webhook's address asked for so far, in order.
    pub fn webhook_media_calls(&self) -> Vec<WebhookMediaCall> {
        lock(&self.webhook_media_calls).clone()
    }

    pub fn push_conversation_media(&self, result: Result<Option<Media>, ConnectorError>) {
        self.conversation_media.push(result);
    }

    /// The files named within a conversation asked for so far, each with the largest size
    /// allowed.
    pub fn conversation_media_calls(&self) -> Vec<(ConversationMedia, usize)> {
        lock(&self.conversation_media_calls).clone()
    }

    /// The uploads sent so far (`MessagingSender::send_upload`): the recipient and the file.
    pub fn upload_calls(&self) -> Vec<(String, OutboundUpload)> {
        lock(&self.upload_calls).clone()
    }

    pub fn push_chat_read(&self, result: Result<ChatRead, ConnectorError>) {
        self.chat_read.push(result);
    }

    /// The conversations read back so far, in order.
    pub fn chat_read_calls(&self) -> Vec<String> {
        lock(&self.chat_read_calls).clone()
    }

    pub fn push_chat_recent(&self, result: Result<Vec<ChatConversation>, ConnectorError>) {
        self.chat_recent.push(result);
    }

    /// The listings of active conversations asked for so far: since when, and how many at most.
    pub fn chat_recent_calls(&self) -> Vec<(OffsetDateTime, usize)> {
        lock(&self.chat_recent_calls).clone()
    }

    /// Scripts the next [`ChatReader::images_allowed`] answer.
    pub fn push_chat_images(&self, result: Result<bool, ConnectorError>) {
        self.chat_images.push(result);
    }

    /// The conversations [`ChatReader::images_allowed`] was asked about, in order.
    pub fn chat_images_calls(&self) -> Vec<String> {
        lock(&self.chat_images_calls).clone()
    }

    pub fn push_story(&self, result: Result<Option<Media>, ConnectorError>) {
        self.story.push(result);
    }

    /// The stories asked for so far, in order: the capability's kind, the address and the
    /// largest size allowed.
    pub fn story_calls(&self) -> Vec<(String, String, usize)> {
        lock(&self.story_calls).clone()
    }

    pub fn push_app_sync(&self, result: Result<Option<SendReceipt>, ConnectorError>) {
        self.app_sync.push(result);
    }

    /// The WhatsApp Business app's sharing requests so far: the account asked about
    /// (`public["external_id"]`) and what was asked, in order.
    pub fn app_sync_calls(&self) -> Vec<(Value, AppSync)> {
        lock(&self.app_sync_calls).clone()
    }

    pub fn push_click_to_call(&self, result: Result<SendReceipt, ConnectorError>) {
        self.click_to_call.push(result.map(Into::into));
    }

    /// A placed call as the PBX answers it, its own id included.
    pub fn push_call_placed(&self, receipt: CallReceipt) {
        self.click_to_call.push(Ok(receipt));
    }

    pub fn push_call_records(&self, result: Result<Vec<InboundEventDraft>, ConnectorError>) {
        self.call_records.push(result);
    }

    pub fn push_numbers(&self, result: Result<Vec<String>, ConnectorError>) {
        self.numbers.push(result);
    }

    pub fn push_transfer(&self, result: Result<(), ConnectorError>) {
        self.transfer.push(result);
    }

    pub fn push_hangup(&self, result: Result<(), ConnectorError>) {
        self.hangup.push(result);
    }

    /// Queues the answer of the next consent lookup (`ConsentSync::search`).
    pub fn push_consent_search(&self, result: Result<IysAnswer, ConnectorError>) {
        self.consent_search.push(result);
    }
    pub fn push_consent_add(&self, result: Result<SendReceipt, ConnectorError>) {
        self.consent_add.push(result);
    }

    pub fn push_report(&self, result: Result<Vec<DeliveryStatus>, ConnectorError>) {
        self.report.push(result);
    }

    pub fn push_inbox(&self, result: Result<Vec<InboundEventDraft>, ConnectorError>) {
        self.inbox.push(result);
    }

    fn record(&self, call: ConnectorCall) {
        lock(&self.calls).push(call);
    }

    fn next<T>(&self, script: &Script<T>, what: &str) -> T {
        script.next("ScriptedConnector", self.provider, what)
    }
}

#[async_trait]
impl Connector for ScriptedConnector {
    fn provider(&self) -> Provider {
        self.provider
    }

    fn hosts(&self) -> &'static [&'static str] {
        self.hosts
    }

    async fn probe(&self, cred: &Credential, public: &Value) -> ProbeResult {
        self.record(ConnectorCall::Probe {
            credential: cred.clone(),
            public: public.clone(),
        });
        let now = self.probes_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_probes_in_flight.fetch_max(now, Ordering::SeqCst);
        for _ in 0..self.probe_yields {
            tokio::task::yield_now().await;
        }
        self.probes_in_flight.fetch_sub(1, Ordering::SeqCst);
        self.next(&self.probe, "probe result")
    }

    async fn refresh(&self, cred: &Credential) -> Result<Option<Credential>, ConnectorError> {
        self.record(ConnectorCall::Refresh {
            credential: cred.clone(),
        });
        self.next(&self.refresh, "refresh result")
    }

    async fn on_connected(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Value, ConnectorError> {
        self.record(ConnectorCall::OnConnected {
            credential: cred.clone(),
            public: public.clone(),
        });
        self.on_connected.try_next().unwrap_or(Ok(Value::Null))
    }

    async fn revoke(&self, cred: &Credential) -> Result<(), ConnectorError> {
        lock(&self.revoke_calls).push(cred.clone());
        self.revoke.try_next().unwrap_or(Ok(()))
    }

    async fn unsubscribe(&self, cred: &Credential, _public: &Value) -> Result<(), ConnectorError> {
        lock(&self.unsubscribe_calls).push(cred.clone());
        self.unsubscribe.try_next().unwrap_or(Ok(()))
    }
}

#[async_trait]
impl SmsSender for ScriptedConnector {
    async fn send(
        &self,
        cred: &Credential,
        to: &str,
        text: &str,
        reference: Option<&str>,
        filter: SmsConsentFilter,
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(ConnectorCall::SendSms {
            credential: cred.clone(),
            to: to.to_owned(),
            text: text.to_owned(),
            reference: reference.map(str::to_owned),
            filter,
        });
        self.after_send().await;
        self.next(&self.sms, "sms result")
    }
}

#[async_trait]
impl MailSender for ScriptedConnector {
    async fn send(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        message: MailMessage,
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(ConnectorCall::SendMail {
            workspace_id: ws,
            credential: cred.clone(),
            message,
        });
        self.after_send().await;
        self.next(&self.mail, "mail result")
    }
}

#[async_trait]
impl MailboxPoller for ScriptedConnector {
    async fn poll(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        public: &Value,
        cursor: &MailboxCursor,
    ) -> Result<(Vec<PolledMail>, MailboxCursor), ConnectorError> {
        self.record(ConnectorCall::MailboxPoll {
            workspace_id: ws,
            credential: cred.clone(),
            public: public.clone(),
            cursor: cursor.clone(),
        });
        self.next(&self.mailbox_poll, "mailbox poll result")
    }

    async fn original(
        &self,
        _ws: WorkspaceId,
        _cred: &Credential,
        _public: &Value,
        external_id: &str,
    ) -> Result<Option<MailOriginal>, ConnectorError> {
        lock(&self.mail_original_calls).push(external_id.to_owned());
        self.next(&self.mail_original, "original email")
    }
}

#[async_trait]
impl Publisher for ScriptedConnector {
    fn passing_failure_posted_nothing(&self) -> bool {
        *self.passing_posted_nothing.lock().unwrap()
    }

    async fn publish(
        &self,
        cred: &Credential,
        public: &Value,
        request: &PublishRequest,
    ) -> Result<PublishReceipt, ConnectorError> {
        self.record(ConnectorCall::Publish {
            credential: cred.clone(),
            public: public.clone(),
            request: request.clone(),
        });
        self.after_send().await;
        self.next(&self.publish, "publish result")
    }
    async fn first_comment(
        &self,
        cred: &Credential,
        public: &Value,
        external_id: &str,
        text: &str,
    ) -> Result<(), ConnectorError> {
        self.record(ConnectorCall::FirstComment {
            credential: cred.clone(),
            public: public.clone(),
            external_id: external_id.to_owned(),
            text: text.to_owned(),
        });
        Ok(())
    }
    fn schedule_window(
        &self,
        _public: &Value,
        request: &PublishRequest,
    ) -> Option<(time::Duration, time::Duration)> {
        if request.format == Some(jt_app::ports::connectors::PostFormat::Story)
            || request.media_urls.len() + request.media.len() > 1
        {
            return None;
        }
        self.schedule_window
    }

    async fn schedule(
        &self,
        cred: &Credential,
        public: &Value,
        request: &PublishRequest,
        at: OffsetDateTime,
    ) -> Result<PublishReceipt, ConnectorError> {
        self.record(ConnectorCall::Schedule {
            credential: cred.clone(),
            public: public.clone(),
            request: request.clone(),
            at,
        });
        self.after_send().await;
        self.next(&self.schedule, "schedule result")
    }

    async fn scheduled(
        &self,
        _cred: &Credential,
        _public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<Scheduled, ConnectorError> {
        lock(&self.scheduled_calls).push(receipt.clone());
        self.scheduled.try_next().unwrap_or(Ok(Scheduled::Waiting))
    }

    async fn withdraw(
        &self,
        cred: &Credential,
        public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<bool, ConnectorError> {
        self.record(ConnectorCall::Withdraw {
            credential: cred.clone(),
            public: public.clone(),
            receipt: receipt.clone(),
        });
        self.next(&self.withdraw, "withdraw result")
    }

    async fn scheduled_list(
        &self,
        _cred: &Credential,
        _public: &Value,
    ) -> Result<Option<Vec<PlatformScheduled>>, ConnectorError> {
        lock(&self.scheduled_list).pop_front().unwrap_or(Ok(None))
    }

    /// The post is there: a scripted provider reads back what it published.
    async fn read_back(
        &self,
        _cred: &Credential,
        _public: &Value,
        _external_id: &str,
    ) -> Result<(), ConnectorError> {
        Ok(())
    }

    async fn resolve(
        &self,
        _cred: &Credential,
        _public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<Option<PublishResolution>, ConnectorError> {
        lock(&self.resolve_calls).push(receipt.clone());
        self.resolve.try_next().unwrap_or(Ok(None))
    }

    async fn creator_info(
        &self,
        _cred: &Credential,
        public: &Value,
    ) -> Result<Option<TiktokCreator>, ConnectorError> {
        lock(&self.creator_info_calls).push(public.clone());
        self.creator_info.try_next().unwrap_or(Ok(None))
    }
}

#[async_trait]
impl InsightsReader for ScriptedConnector {
    async fn post_metrics(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
    ) -> Result<PostMetrics, ConnectorError> {
        self.record(ConnectorCall::PostMetrics {
            credential: cred.clone(),
            public: public.clone(),
            post_id: post_id.to_owned(),
        });
        self.next(&self.post_metrics, "post metrics result")
    }

    async fn account_metrics(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<AccountMetrics, ConnectorError> {
        self.record(ConnectorCall::AccountMetrics {
            credential: cred.clone(),
            public: public.clone(),
        });
        self.next(&self.account_metrics, "account metrics result")
    }

    async fn story_metrics(
        &self,
        _cred: &Credential,
        _public: &Value,
        post_id: &str,
    ) -> Result<Option<StoryMetrics>, ConnectorError> {
        lock(&self.story_metrics_calls).push(post_id.to_owned());
        self.story_metrics.try_next().unwrap_or(Ok(None))
    }

    async fn recent_posts(
        &self,
        _cred: &Credential,
        _public: &Value,
        limit: u32,
    ) -> Result<Option<Vec<RecentPost>>, ConnectorError> {
        lock(&self.recent_posts_calls).push(limit);
        self.recent_posts.try_next().unwrap_or(Ok(None))
    }

    async fn own_posts(
        &self,
        _cred: &Credential,
        _public: &Value,
        query: &OwnPostsQuery,
    ) -> Result<Option<OwnPostsPage>, ConnectorError> {
        lock(&self.own_posts_calls).push(query.clone());
        self.own_posts.try_next().unwrap_or(Ok(None))
    }

    async fn own_post_image(
        &self,
        _cred: &Credential,
        _public: &Value,
        post_id: &str,
        index: u32,
        max_bytes: usize,
    ) -> Result<Option<PostImage>, ConnectorError> {
        lock(&self.own_post_image_calls).push((post_id.to_owned(), index, max_bytes));
        self.own_post_image.try_next().unwrap_or(Ok(None))
    }

    async fn own_post(
        &self,
        _cred: &Credential,
        _public: &Value,
        post_id: &str,
        insights: bool,
    ) -> Result<Option<OwnPostRead>, ConnectorError> {
        lock(&self.own_post_calls).push((post_id.to_owned(), insights));
        self.own_post.try_next().unwrap_or(Ok(None))
    }

    async fn audience(
        &self,
        _cred: &Credential,
        _public: &Value,
        _now: OffsetDateTime,
    ) -> Result<Option<AccountAudience>, ConnectorError> {
        self.audience.try_next().unwrap_or(Ok(None))
    }
}

#[async_trait]
impl MessagingSender for ScriptedConnector {
    async fn send_text(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        text: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(ConnectorCall::SendText {
            credential: cred.clone(),
            public: public.clone(),
            recipient_id: recipient_id.to_owned(),
            text: text.to_owned(),
        });
        self.after_send().await;
        if self
            .accept_unscripted_texts
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return self.send_text.try_next().unwrap_or_else(|| {
                Ok(SendReceipt {
                    provider_id: format!("unscripted-{}", lock(&self.calls).len()),
                    cost_minor: None,
                })
            });
        }
        self.next(&self.send_text, "send_text result")
    }

    async fn send_image(
        &self,
        _cred: &Credential,
        public: &Value,
        recipient_id: &str,
        image: &jt_app::ports::connectors::OutboundImage,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(ConnectorCall::SendImage {
            public: public.clone(),
            recipient_id: recipient_id.to_owned(),
            url: image.url.clone(),
            mime: image.mime.clone(),
            caption: caption.to_owned(),
        });
        self.after_send().await;
        // A sent image answers from the same script as a text.
        self.next(&self.send_text, "send_image result")
    }

    async fn send_file(
        &self,
        _cred: &Credential,
        public: &Value,
        recipient_id: &str,
        file: &jt_app::ports::connectors::OutboundFile,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(ConnectorCall::SendFile {
            public: public.clone(),
            recipient_id: recipient_id.to_owned(),
            url: file.url.clone(),
            kind: file.kind,
            mime: file.mime.clone(),
            filename: file.filename.clone(),
            voice: file.voice,
            caption: caption.to_owned(),
        });
        self.after_send().await;
        // A sent file answers from the same script as a text.
        self.next(&self.send_text, "send_file result")
    }

    async fn templates(
        &self,
        _cred: &Credential,
        public: &Value,
        name: Option<&str>,
    ) -> Result<Option<Vec<MessageTemplate>>, ConnectorError> {
        if public["kind_key"] != "whatsapp_cloud" {
            return Ok(None);
        }
        if let Some(refusal) = lock(&self.templates_refusal).clone() {
            return Err(refusal);
        }
        Ok(Some(
            lock(&self.templates)
                .iter()
                .filter(|t| name.is_none_or(|n| t.name == n))
                .cloned()
                .collect(),
        ))
    }

    async fn create_template(
        &self,
        _cred: &Credential,
        _public: &Value,
        draft: &TemplateDraft,
    ) -> Result<(String, String), ConnectorError> {
        if let Some(refusal) = lock(&self.templates_refusal).clone() {
            return Err(refusal);
        }
        let mut held = lock(&self.templates);
        let id = format!("template-{}", held.len() + 1);
        held.push(MessageTemplate {
            id: id.clone(),
            name: draft.name.clone(),
            language: draft.language.clone(),
            category: draft.category.clone(),
            status: "pending".into(),
            rejected_reason: None,
            header: None,
            body: draft.body.clone(),
            footer: draft.footer.clone(),
            variables: draft.examples.iter().map(|(k, _)| k.clone()).collect(),
            plain: true,
        });
        Ok((id, "pending".into()))
    }

    async fn delete_template(
        &self,
        _cred: &Credential,
        _public: &Value,
        id: &str,
        _name: &str,
    ) -> Result<(), ConnectorError> {
        lock(&self.templates).retain(|t| t.id != id);
        Ok(())
    }

    async fn send_template(
        &self,
        _cred: &Credential,
        public: &Value,
        recipient_id: &str,
        template: &OutboundTemplate,
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(ConnectorCall::SendTemplate {
            public: public.clone(),
            recipient_id: recipient_id.to_owned(),
            template: template.clone(),
        });
        self.after_send().await;
        // A sent template answers from the same script as a text.
        self.next(&self.send_text, "send_template result")
    }

    async fn sender_name(
        &self,
        _cred: &Credential,
        _public: &Value,
        sender_id: &str,
    ) -> Result<Option<String>, ConnectorError> {
        lock(&self.sender_name_calls).push(sender_id.to_owned());
        self.sender_name.try_next().unwrap_or(Ok(None))
    }

    async fn request_app_sync(
        &self,
        _cred: &Credential,
        public: &Value,
        sync: AppSync,
    ) -> Result<Option<SendReceipt>, ConnectorError> {
        lock(&self.app_sync_calls).push((public["external_id"].clone(), sync));
        self.app_sync.try_next().unwrap_or(Ok(None))
    }

    async fn fetch_media(
        &self,
        _cred: &Credential,
        _public: &Value,
        media_id: &str,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        lock(&self.media_calls).push((media_id.to_owned(), max_bytes));
        self.media.try_next().unwrap_or(Ok(None))
    }

    async fn fetch_webhook_media(
        &self,
        _cred: &Credential,
        public: &Value,
        file: &jt_app::ports::connectors::WebhookMedia,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        lock(&self.webhook_media_calls).push(WebhookMediaCall {
            kind: public["kind_key"].as_str().unwrap_or_default().to_owned(),
            url: file.url.clone(),
            message_id: file.message_id.clone(),
            index: file.index,
            max_bytes,
        });
        self.webhook_media.try_next().unwrap_or(Ok(None))
    }

    async fn fetch_story(
        &self,
        public: &Value,
        url: &str,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        lock(&self.story_calls).push((
            public["kind_key"].as_str().unwrap_or_default().to_owned(),
            url.to_owned(),
            max_bytes,
        ));
        self.story.try_next().unwrap_or(Ok(None))
    }

    async fn send_upload(
        &self,
        _cred: &Credential,
        _public: &Value,
        recipient_id: &str,
        file: &OutboundUpload,
    ) -> Result<SendReceipt, ConnectorError> {
        lock(&self.upload_calls).push((recipient_id.to_owned(), file.clone()));
        self.after_send().await;
        // An upload answers from the same script as a text.
        self.next(&self.send_text, "send_upload result")
    }

    async fn fetch_conversation_media(
        &self,
        _cred: &Credential,
        _public: &Value,
        file: &ConversationMedia,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        lock(&self.conversation_media_calls).push((file.clone(), max_bytes));
        self.conversation_media.try_next().unwrap_or(Ok(None))
    }
}

#[async_trait]
impl ChatReader for ScriptedConnector {
    async fn read_conversation(
        &self,
        _cred: &Credential,
        _public: &Value,
        conversation_id: &str,
    ) -> Result<ChatRead, ConnectorError> {
        lock(&self.chat_read_calls).push(conversation_id.to_owned());
        self.chat_read.try_next().unwrap_or(Ok(ChatRead::default()))
    }

    async fn recent_conversations(
        &self,
        _cred: &Credential,
        _public: &Value,
        since: OffsetDateTime,
        limit: usize,
    ) -> Result<Vec<ChatConversation>, ConnectorError> {
        lock(&self.chat_recent_calls).push((since, limit));
        self.chat_recent.try_next().unwrap_or(Ok(Vec::new()))
    }

    async fn images_allowed(
        &self,
        _cred: &Credential,
        _public: &Value,
        conversation_id: &str,
    ) -> Result<bool, ConnectorError> {
        lock(&self.chat_images_calls).push(conversation_id.to_owned());
        self.chat_images
            .try_next()
            .unwrap_or_else(|| Err(ConnectorError::permanent("images_allowed is unscripted")))
    }
}

#[async_trait]
impl AdBudgetWriter for ScriptedConnector {
    async fn set_status(
        &self,
        cred: &Credential,
        entity_id: &str,
        status: AdStatus,
    ) -> Result<(), ConnectorError> {
        self.record(ConnectorCall::SetAdStatus {
            credential: cred.clone(),
            entity_id: entity_id.into(),
            status,
        });
        self.set_status
            .try_next()
            .unwrap_or_else(|| Err(ConnectorError::permanent("ad status is unsupported")))
    }
    async fn account_context(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<AdAccountContext, ConnectorError> {
        self.record(ConnectorCall::AdAccountContext {
            credential: cred.clone(),
            public: public.clone(),
        });
        self.account_context.try_next().unwrap_or_else(|| {
            Err(ConnectorError::permanent(
                "ad account context is unsupported",
            ))
        })
    }
    async fn adset_insights(
        &self,
        cred: &Credential,
        public: &Value,
        since: Date,
        until: Date,
    ) -> Result<Vec<AdSetInsights>, ConnectorError> {
        self.record(ConnectorCall::AdSetInsights {
            credential: cred.clone(),
            public: public.clone(),
            since,
            until,
        });
        self.adset_insights
            .try_next()
            .unwrap_or_else(|| Err(ConnectorError::permanent("ad set insights are unsupported")))
    }
    async fn resolve_adset(
        &self,
        cred: &Credential,
        public: &Value,
        ad_id: &str,
    ) -> Result<Option<String>, ConnectorError> {
        self.record(ConnectorCall::ResolveAdset {
            credential: cred.clone(),
            public: public.clone(),
            ad_id: ad_id.into(),
        });
        self.resolve_adset.try_next().unwrap_or_else(|| {
            Err(ConnectorError::permanent(
                "ad set resolution is unsupported",
            ))
        })
    }

    async fn set_daily_budget(
        &self,
        cred: &Credential,
        entity_id: &str,
        minor: i64,
    ) -> Result<(), ConnectorError> {
        self.record(ConnectorCall::SetDailyBudget {
            credential: cred.clone(),
            entity_id: entity_id.to_owned(),
            minor,
        });
        self.next(&self.set_daily_budget, "set_daily_budget result")
    }

    async fn list_adsets(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Vec<AdSet>, ConnectorError> {
        self.record(ConnectorCall::ListAdsets {
            credential: cred.clone(),
            public: public.clone(),
        });
        if let Some(hook) = self.ad_read_hooks.try_next() {
            hook().await;
        }
        self.next(&self.list_adsets, "list_adsets result")
    }

    async fn insights(
        &self,
        cred: &Credential,
        public: &Value,
        since: Date,
        until: Date,
    ) -> Result<Vec<AdInsights>, ConnectorError> {
        self.record(ConnectorCall::Insights {
            credential: cred.clone(),
            public: public.clone(),
            since,
            until,
        });
        self.next(&self.insights, "insights result")
    }
}

#[async_trait]
impl LeadGenFetcher for ScriptedConnector {
    async fn fetch(
        &self,
        cred: &Credential,
        leadgen_id: &str,
    ) -> Result<LeadGenRecord, ConnectorError> {
        self.record(ConnectorCall::FetchLeadGen {
            credential: cred.clone(),
            leadgen_id: leadgen_id.to_owned(),
        });
        self.next(&self.leadgen, "lead-gen result")
    }
}

#[async_trait]
impl ConversionReporter for ScriptedConnector {
    async fn report_sale(
        &self,
        cred: &Credential,
        public: &Value,
        sale: &SaleReport,
    ) -> Result<(), ConnectorError> {
        self.record(ConnectorCall::ReportSale {
            credential: cred.clone(),
            public: public.clone(),
            sale: sale.clone(),
        });
        self.next(&self.report_sale, "report_sale result")
    }

    async fn page_speaks_for(
        &self,
        _cred: &Credential,
        _public: &Value,
    ) -> Result<bool, ConnectorError> {
        self.next(&self.page_speaks_for, "page_speaks_for result")
    }
}

#[async_trait]
impl Telephony for ScriptedConnector {
    async fn click_to_call(
        &self,
        cred: &Credential,
        public: &Value,
        from_ext: &str,
        to: &str,
    ) -> Result<CallReceipt, ConnectorError> {
        self.record(ConnectorCall::ClickToCall {
            credential: cred.clone(),
            public: public.clone(),
            from_ext: from_ext.to_owned(),
            to: to.to_owned(),
        });
        self.next(&self.click_to_call, "click_to_call result")
    }

    async fn hangup(&self, cred: &Credential, call_id: &str) -> Result<(), ConnectorError> {
        self.record(ConnectorCall::Hangup {
            credential: cred.clone(),
            call_id: call_id.to_owned(),
        });
        self.next(&self.hangup, "hangup result")
    }

    async fn transfer(
        &self,
        cred: &Credential,
        call_id: &str,
        to_ext: &str,
    ) -> Result<(), ConnectorError> {
        self.record(ConnectorCall::TransferCall {
            credential: cred.clone(),
            call_id: call_id.to_owned(),
            to_ext: to_ext.to_owned(),
        });
        self.next(&self.transfer, "transfer result")
    }

    async fn call_records(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        self.record(ConnectorCall::CallRecords {
            credential: cred.clone(),
            from,
            to,
        });
        self.next(&self.call_records, "call_records result")
    }

    async fn numbers(&self, _cred: &Credential) -> Result<Vec<String>, ConnectorError> {
        self.next(&self.numbers, "numbers result")
    }
}

#[async_trait]
impl ConsentSync for ScriptedConnector {
    async fn add(
        &self,
        cred: &Credential,
        rows: &[ConsentRow],
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(ConnectorCall::ConsentAdd {
            credential: cred.clone(),
            rows: rows.to_vec(),
        });
        self.next(&self.consent_add, "consent result")
    }

    async fn search(
        &self,
        cred: &Credential,
        recipient: &str,
        channel: &str,
    ) -> Result<IysAnswer, ConnectorError> {
        self.record(ConnectorCall::ConsentSearch {
            credential: cred.clone(),
            recipient: recipient.to_owned(),
            channel: channel.to_owned(),
        });
        self.next(&self.consent_search, "consent search result")
    }
}

#[async_trait]
impl DeliveryReports for ScriptedConnector {
    async fn report(
        &self,
        cred: &Credential,
        job_ids: &[String],
    ) -> Result<Vec<DeliveryStatus>, ConnectorError> {
        self.record(ConnectorCall::Report {
            credential: cred.clone(),
            job_ids: job_ids.to_vec(),
        });
        self.next(&self.report, "report result")
    }

    async fn inbox(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        self.record(ConnectorCall::Inbox {
            credential: cred.clone(),
            from,
            to,
        });
        self.next(&self.inbox, "inbox result")
    }
}

// ---------------------------------------------------------------------------------------------
// The scripted public surface
// ---------------------------------------------------------------------------------------------

/// One call a [`ScriptedPublic`] received, with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub enum PublicCall {
    ReplyPublic {
        credential: Credential,
        public: Value,
        target: PublicTarget,
        text: String,
    },
    ReplyPrivate {
        credential: Credential,
        public: Value,
        target: PublicTarget,
        text: String,
    },
    Moderate {
        credential: Credential,
        public: Value,
        target: PublicTarget,
        action: ModerationAction,
    },
    Subject {
        public: Value,
        subject_external_id: String,
    },
}

/// A provider's replies and moderation on public items ([`PublicSurface`]), answering from the
/// queues its `push_*` methods fill and recording every call. A reply or a moderation with
/// nothing queued panics; [`PublicSurface::subject`] answers `Ok(None)` (the trait's default)
/// when nothing is queued. A hook queued with [`ScriptedPublic::push_hook`] runs inside the next
/// reply or moderation call, before its answer: a provider call during which the world changes.
/// Registered in a [`ScriptedRegistry`] with [`ScriptedRegistry::with_public`] only, as the
/// binary offers one only for a provider whose adapter has one.
pub struct ScriptedPublic {
    provider: Provider,
    calls: Mutex<Vec<PublicCall>>,
    hooks: Script<SendHook>,
    reply_public: Script<Result<SendReceipt, ConnectorError>>,
    reply_private: Script<Result<PrivateReceipt, ConnectorError>>,
    moderate: Script<Result<(), ConnectorError>>,
    subject: Script<Result<Option<SubjectFacts>, ConnectorError>>,
}

impl ScriptedPublic {
    /// A public surface of `provider` with nothing queued.
    pub fn new(provider: Provider) -> Self {
        ScriptedPublic {
            provider,
            calls: Mutex::new(Vec::new()),
            hooks: Script::default(),
            reply_public: Script::default(),
            reply_private: Script::default(),
            moderate: Script::default(),
            subject: Script::default(),
        }
    }

    /// The provider whose surface this is.
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<PublicCall> {
        lock(&self.calls).clone()
    }

    pub fn push_reply_public(&self, result: Result<SendReceipt, ConnectorError>) {
        self.reply_public.push(result);
    }

    pub fn push_reply_private(&self, result: Result<PrivateReceipt, ConnectorError>) {
        self.reply_private.push(result);
    }

    pub fn push_moderate(&self, result: Result<(), ConnectorError>) {
        self.moderate.push(result);
    }

    /// Queues what the next [`PublicSurface::subject`] answers.
    pub fn push_subject(&self, result: Result<Option<SubjectFacts>, ConnectorError>) {
        self.subject.push(result);
    }

    /// Runs `hook` inside the next reply or moderation call, before it answers.
    pub fn push_hook<F, Fut>(&self, hook: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        self.hooks.push(Box::new(move || Box::pin(hook())));
    }

    async fn during_call(&self) {
        if let Some(hook) = self.hooks.try_next() {
            hook().await;
        }
    }

    fn record(&self, call: PublicCall) {
        lock(&self.calls).push(call);
    }
}

#[async_trait]
impl PublicSurface for ScriptedPublic {
    async fn reply_public(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        text: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        self.record(PublicCall::ReplyPublic {
            credential: cred.clone(),
            public: public.clone(),
            target: target.clone(),
            text: text.to_owned(),
        });
        self.during_call().await;
        self.reply_public
            .next("ScriptedPublic", self.provider, "reply_public result")
    }

    async fn reply_private(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        text: &str,
    ) -> Result<PrivateReceipt, ConnectorError> {
        self.record(PublicCall::ReplyPrivate {
            credential: cred.clone(),
            public: public.clone(),
            target: target.clone(),
            text: text.to_owned(),
        });
        self.during_call().await;
        self.reply_private
            .next("ScriptedPublic", self.provider, "reply_private result")
    }

    async fn moderate(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        action: ModerationAction,
    ) -> Result<(), ConnectorError> {
        self.record(PublicCall::Moderate {
            credential: cred.clone(),
            public: public.clone(),
            target: target.clone(),
            action,
        });
        self.during_call().await;
        self.moderate
            .next("ScriptedPublic", self.provider, "moderate result")
    }

    async fn subject(
        &self,
        _cred: &Credential,
        public: &Value,
        subject_external_id: &str,
    ) -> Result<Option<SubjectFacts>, ConnectorError> {
        self.record(PublicCall::Subject {
            public: public.clone(),
            subject_external_id: subject_external_id.to_owned(),
        });
        self.subject.try_next().unwrap_or(Ok(None))
    }
}

/// One call a [`ScriptedPoller`] answered.
#[derive(Clone, Debug, PartialEq)]
pub enum PollCall {
    Poll {
        ws: WorkspaceId,
        public: Value,
        cursor: Value,
    },
    Reconcile {
        public: Value,
        targets: Vec<PublicTarget>,
    },
}

/// A provider's poll of public items ([`PublicPoller`]), answering from the queues its `push_*`
/// methods fill and recording every call: a poll with nothing queued finds nothing and keeps its
/// cursor; a reconciliation with nothing queued finds nothing. A hook queued with
/// [`ScriptedPoller::push_hook`] runs inside the next call, before its answer. Registered in a
/// [`ScriptedRegistry`] with [`ScriptedRegistry::with_poller`].
pub struct ScriptedPoller {
    provider: Provider,
    calls: Mutex<Vec<PollCall>>,
    hooks: Script<SendHook>,
    poll: Script<Result<(Vec<InboundEventDraft>, Value), ConnectorError>>,
    reconcile: Script<Result<Vec<InboundEventDraft>, ConnectorError>>,
}

impl ScriptedPoller {
    /// A poller of `provider` with nothing queued.
    pub fn new(provider: Provider) -> Self {
        ScriptedPoller {
            provider,
            calls: Mutex::new(Vec::new()),
            hooks: Script::default(),
            poll: Script::default(),
            reconcile: Script::default(),
        }
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<PollCall> {
        lock(&self.calls).clone()
    }

    /// Queues what the next poll answers: its drafts and the next cursor.
    pub fn push_poll(&self, result: Result<(Vec<InboundEventDraft>, Value), ConnectorError>) {
        self.poll.push(result);
    }

    /// Queues what the next reconciliation answers.
    pub fn push_reconcile(&self, result: Result<Vec<InboundEventDraft>, ConnectorError>) {
        self.reconcile.push(result);
    }

    /// Runs `hook` inside the next call, before it answers.
    pub fn push_hook<F, Fut>(&self, hook: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        self.hooks.push(Box::new(move || Box::pin(hook())));
    }

    async fn during_call(&self) {
        if let Some(hook) = self.hooks.try_next() {
            hook().await;
        }
    }
}

#[async_trait]
impl PublicPoller for ScriptedPoller {
    async fn poll(
        &self,
        ws: WorkspaceId,
        _cred: &Credential,
        public: &Value,
        cursor: &Value,
    ) -> Result<(Vec<InboundEventDraft>, Value), ConnectorError> {
        lock(&self.calls).push(PollCall::Poll {
            ws,
            public: public.clone(),
            cursor: cursor.clone(),
        });
        self.during_call().await;
        self.poll
            .try_next()
            .unwrap_or_else(|| Ok((Vec::new(), cursor.clone())))
    }

    async fn reconcile(
        &self,
        _cred: &Credential,
        public: &Value,
        targets: &[PublicTarget],
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        lock(&self.calls).push(PollCall::Reconcile {
            public: public.clone(),
            targets: targets.to_vec(),
        });
        self.during_call().await;
        self.reconcile.try_next().unwrap_or_else(|| Ok(Vec::new()))
    }
}

// ---------------------------------------------------------------------------------------------
// The scripted OAuth provider
// ---------------------------------------------------------------------------------------------

/// The host of every URL [`ScriptedOAuth::authorize_url`] builds.
pub const TEST_OAUTH_HOST: &str = "oauth.test";

/// One call a [`ScriptedOAuth`] received. Only the app's client id is recorded, never its secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OAuthCall {
    AuthorizeUrl {
        client_id: String,
        redirect: Url,
        state: String,
        pkce_challenge: Option<String>,
    },
    Exchange {
        client_id: String,
        redirect: Url,
        code: String,
        pkce_verifier: Option<String>,
    },
    ListAssets {
        credential: Credential,
    },
}

/// An OAuth provider whose authorize URL is built deterministically
/// (`https://oauth.test/<provider>/authorize?response_type=code&client_id=..&redirect_uri=..&state=..`,
/// plus `code_challenge` and `code_challenge_method=S256` when a challenge is given, unless
/// `refuse_authorize` queued a refusal) and whose exchanges and asset lists answer from the
/// queues `push_exchange` and `push_assets` fill.
pub struct ScriptedOAuth {
    provider: Provider,
    calls: Mutex<Vec<OAuthCall>>,
    /// Refusals of the next authorize URLs, in order; none queued builds the URL.
    authorize: Script<ConnectorError>,
    exchange: Script<Result<Credential, ConnectorError>>,
    assets: Script<Result<Vec<Asset>, ConnectorError>>,
    /// The sign-in variant each call ran (see [`ScriptedOAuth::flows`]).
    flows: Mutex<Vec<(&'static str, Option<OAuthFlow>)>>,
}

impl ScriptedOAuth {
    /// A provider's OAuth flow with nothing queued.
    pub fn new(provider: Provider) -> Self {
        ScriptedOAuth {
            provider,
            calls: Mutex::new(Vec::new()),
            authorize: Script::default(),
            exchange: Script::default(),
            assets: Script::default(),
            flows: Mutex::default(),
        }
    }

    /// The sign-in variant each call ran, in order, by the call's name (`authorize_url`,
    /// `exchange`, `list_assets`): what the use cases asked the `*_for` forms with.
    pub fn flows(&self) -> Vec<(&'static str, Option<OAuthFlow>)> {
        lock(&self.flows).clone()
    }

    /// The provider whose flow this is.
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<OAuthCall> {
        lock(&self.calls).clone()
    }

    /// Makes the next authorize URL a refusal with `error` (each queued refusal answers once).
    pub fn refuse_authorize(&self, error: ConnectorError) {
        self.authorize.push(error);
    }

    pub fn push_exchange(&self, result: Result<Credential, ConnectorError>) {
        self.exchange.push(result);
    }

    pub fn push_assets(&self, result: Result<Vec<Asset>, ConnectorError>) {
        self.assets.push(result);
    }

    fn record(&self, call: OAuthCall) {
        lock(&self.calls).push(call);
    }
}

#[async_trait]
impl OAuthProvider for ScriptedOAuth {
    fn authorize_url(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        state: &str,
        pkce_challenge: Option<&str>,
    ) -> Result<Url, ConnectorError> {
        self.record(OAuthCall::AuthorizeUrl {
            client_id: app.client_id().to_owned(),
            redirect: redirect.clone(),
            state: state.to_owned(),
            pkce_challenge: pkce_challenge.map(str::to_owned),
        });
        if let Some(refusal) = self.authorize.try_next() {
            return Err(refusal);
        }
        let mut url = Url::parse(&format!(
            "https://{TEST_OAUTH_HOST}/{}/authorize",
            self.provider.key()
        ))
        .expect("a valid test URL");
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("response_type", "code")
                .append_pair("client_id", app.client_id())
                .append_pair("redirect_uri", redirect.as_str())
                .append_pair("state", state);
            if let Some(challenge) = pkce_challenge {
                query
                    .append_pair("code_challenge", challenge)
                    .append_pair("code_challenge_method", "S256");
            }
            // A LinkedIn flow that asks for the organization scopes says so, so the use cases'
            // tests can tell the two flavours apart.
            if matches!(app, OAuthApp::Linkedin(linkedin) if linkedin.organization_scopes) {
                query.append_pair("organization_scopes", "true");
            }
            if matches!(app, OAuthApp::Linkedin(linkedin) if linkedin.ad_scopes)
                || matches!(app, OAuthApp::X(x) if x.ad_scopes)
            {
                query.append_pair("ad_scopes", "true");
            }
        }
        Ok(url)
    }

    async fn exchange(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        code: &str,
        pkce_verifier: Option<&str>,
    ) -> Result<Credential, ConnectorError> {
        self.record(OAuthCall::Exchange {
            client_id: app.client_id().to_owned(),
            redirect: redirect.clone(),
            code: code.to_owned(),
            pkce_verifier: pkce_verifier.map(str::to_owned),
        });
        self.exchange
            .next("ScriptedOAuth", self.provider, "exchange result")
    }

    async fn list_assets(&self, cred: &Credential) -> Result<Vec<Asset>, ConnectorError> {
        self.record(OAuthCall::ListAssets {
            credential: cred.clone(),
        });
        self.assets
            .next("ScriptedOAuth", self.provider, "assets result")
    }

    /// As [`ScriptedOAuth::authorize_url`], the flow recorded ([`ScriptedOAuth::flows`]) and, when
    /// there is one, named in the URL (`flow=<key>`).
    fn authorize_url_for(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        state: &str,
        pkce_challenge: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<Url, ConnectorError> {
        lock(&self.flows).push(("authorize_url", flow));
        let mut url = self.authorize_url(app, redirect, state, pkce_challenge)?;
        if let Some(flow) = flow {
            url.query_pairs_mut().append_pair("flow", flow.key());
        }
        Ok(url)
    }

    async fn exchange_for(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        code: &str,
        pkce_verifier: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<Credential, ConnectorError> {
        lock(&self.flows).push(("exchange", flow));
        self.exchange(app, redirect, code, pkce_verifier).await
    }

    async fn list_assets_for(
        &self,
        cred: &Credential,
        flow: Option<OAuthFlow>,
    ) -> Result<Vec<Asset>, ConnectorError> {
        lock(&self.flows).push(("list_assets", flow));
        self.list_assets(cred).await
    }
}

// ---------------------------------------------------------------------------------------------
// The scripted registry
// ---------------------------------------------------------------------------------------------

// The operation matrix below restates which operations the real adapters offer (M1b Tasks 5 to
// 7); the binary's real registry (`bin/jeeta/src/connectors.rs`) is tested against this fake, so
// this fake never offers more than production does.

/// The providers whose adapters publish posts and read their counters (Meta, X, TikTok,
/// LinkedIn).
const PUBLISHING: &[Provider] = &[
    Provider::Meta,
    Provider::X,
    Provider::Tiktok,
    Provider::Linkedin,
];
/// The providers whose adapters send direct messages and fetch lead-gen submissions (Meta).
const META_ONLY: &[Provider] = &[Provider::Meta];

/// The providers whose chat channels send messages ([`MessagingSender`]): Meta, TikTok for a
/// business account's direct messages, and Telegram for a workspace's own bot.
const MESSAGING: &[Provider] = &[Provider::Meta, Provider::Tiktok, Provider::Telegram];

/// The providers whose conversations are read back ([`ChatReader`]): TikTok.
const CHAT_READERS: &[Provider] = &[Provider::Tiktok];
/// The providers whose adapters build ad campaigns and switch their ads on and off (Meta,
/// Google, LinkedIn, TikTok).
const AD_PLATFORMS: &[Provider] = &[
    Provider::Meta,
    Provider::Google,
    Provider::Linkedin,
    Provider::Tiktok,
    Provider::X,
];
/// The providers whose adapters send SMS, record consent and answer delivery-report
/// and inbox polls (NetGSM).
const NETGSM_ONLY: &[Provider] = &[Provider::Netgsm];

/// The providers whose adapters place calls through a PBX.
const PBXES: &[Provider] = &[Provider::Netgsm, Provider::Verimor];

/// A registry over scripted adapters. It starts empty (every getter `None`, like
/// `jt_app::std_impls::EmptyConnectorRegistry`); [`with_connector`](Self::with_connector) and
/// [`with_oauth`](Self::with_oauth) register adapters by their provider. A registered
/// [`ScriptedConnector`] is handed out for its provider's operations where the real adapter offers
/// them: SMS, calls, consent and delivery reports for NetGSM; publishing and counters for Meta,
/// X, TikTok and LinkedIn; messaging and lead-gen for Meta; ad campaigns and ad statuses for Meta
/// and Google. Clones share the adapters.
#[derive(Clone, Default)]
pub struct ScriptedRegistry {
    connectors: BTreeMap<Provider, Arc<ScriptedConnector>>,
    oauth: BTreeMap<Provider, Arc<ScriptedOAuth>>,
    public: BTreeMap<Provider, Arc<ScriptedPublic>>,
    pollers: BTreeMap<Provider, Arc<ScriptedPoller>>,
    waker: Option<Arc<ScriptedWaker>>,
    model: Option<Arc<ScriptedModel>>,
    shop: Option<Arc<super::ScriptedShop>>,
    drafter: Option<Arc<super::ScriptedDrafter>>,
    desk: Option<Arc<super::ScriptedDesk>>,
}

impl ScriptedRegistry {
    /// Registers `desk` as the platform's payment desk ([`ConnectorRegistry::payments`]).
    pub fn with_desk(mut self, desk: Arc<super::ScriptedDesk>) -> Self {
        self.desk = Some(desk);
        self
    }

    /// Registers `waker` as the agents' waker ([`ConnectorRegistry::agent_waker`]).
    pub fn with_waker(mut self, waker: Arc<ScriptedWaker>) -> Self {
        self.waker = Some(waker);
        self
    }

    /// Registers `model` as the automatic replies' model ([`ConnectorRegistry::reply_model`]).
    pub fn with_model(mut self, model: Arc<ScriptedModel>) -> Self {
        self.model = Some(model);
        self
    }

    /// Registers `shop` as the workspaces' shop client ([`ConnectorRegistry::shop`]).
    pub fn with_shop(mut self, shop: Arc<super::ScriptedShop>) -> Self {
        self.shop = Some(shop);
        self
    }

    /// Registers `drafter` as the first-message drafts' model ([`ConnectorRegistry::draft_model`]).
    pub fn with_drafter(mut self, drafter: Arc<super::ScriptedDrafter>) -> Self {
        self.drafter = Some(drafter);
        self
    }

    /// A registry with no adapter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `connector` for its provider, replacing any registered before.
    pub fn with_connector(mut self, connector: Arc<ScriptedConnector>) -> Self {
        self.connectors.insert(connector.provider, connector);
        self
    }

    /// Registers `oauth` for its provider, replacing any registered before.
    pub fn with_oauth(mut self, oauth: Arc<ScriptedOAuth>) -> Self {
        self.oauth.insert(oauth.provider, oauth);
        self
    }

    /// Registers `public` as its provider's public surface ([`ConnectorRegistry::public`]),
    /// replacing any registered before. Only explicitly: no production adapter offers one yet.
    pub fn with_public(mut self, public: Arc<ScriptedPublic>) -> Self {
        self.public.insert(public.provider, public);
        self
    }

    /// Registers `poller` as its provider's public poll ([`ConnectorRegistry::public_poller`]),
    /// replacing any registered before.
    pub fn with_poller(mut self, poller: Arc<ScriptedPoller>) -> Self {
        self.pollers.insert(poller.provider, poller);
        self
    }

    /// The registered connector of `provider` when `offered` lists it.
    fn offered(&self, provider: Provider, offered: &[Provider]) -> Option<Arc<ScriptedConnector>> {
        offered
            .contains(&provider)
            .then(|| self.connectors.get(&provider).cloned())
            .flatten()
    }
}

impl ConnectorRegistry for ScriptedRegistry {
    fn connector(&self, provider: Provider) -> Option<Arc<dyn Connector>> {
        self.connectors
            .get(&provider)
            .cloned()
            .map(|c| c as Arc<dyn Connector>)
    }

    fn oauth(&self, provider: Provider) -> Option<Arc<dyn OAuthProvider>> {
        self.oauth
            .get(&provider)
            .cloned()
            .map(|o| o as Arc<dyn OAuthProvider>)
    }

    fn mail_sender(&self, provider: Provider) -> Option<Arc<dyn MailSender>> {
        self.offered(provider, &[Provider::Mail])
            .map(|c| c as Arc<dyn MailSender>)
    }

    fn mailbox_poller(&self, provider: Provider) -> Option<Arc<dyn MailboxPoller>> {
        self.offered(provider, &[Provider::Mail])
            .map(|c| c as Arc<dyn MailboxPoller>)
    }

    fn sms(&self, provider: Provider) -> Option<Arc<dyn SmsSender>> {
        self.offered(provider, NETGSM_ONLY)
            .map(|c| c as Arc<dyn SmsSender>)
    }

    fn publisher(&self, provider: Provider) -> Option<Arc<dyn Publisher>> {
        self.offered(provider, PUBLISHING)
            .map(|c| c as Arc<dyn Publisher>)
    }

    fn insights(&self, provider: Provider) -> Option<Arc<dyn InsightsReader>> {
        self.offered(provider, PUBLISHING)
            .map(|c| c as Arc<dyn InsightsReader>)
    }

    fn messaging(&self, provider: Provider) -> Option<Arc<dyn MessagingSender>> {
        self.offered(provider, MESSAGING)
            .map(|c| c as Arc<dyn MessagingSender>)
    }

    fn chat_reader(&self, provider: Provider) -> Option<Arc<dyn ChatReader>> {
        self.offered(provider, CHAT_READERS)
            .map(|c| c as Arc<dyn ChatReader>)
    }

    fn ad_campaigns(&self, provider: Provider) -> Option<Arc<dyn AdCampaignWriter>> {
        self.offered(provider, AD_PLATFORMS)
            .map(|c| c as Arc<dyn AdCampaignWriter>)
    }

    fn ads(&self, provider: Provider) -> Option<Arc<dyn AdBudgetWriter>> {
        self.offered(provider, AD_PLATFORMS)
            .map(|c| c as Arc<dyn AdBudgetWriter>)
    }

    fn leadgen(&self, provider: Provider) -> Option<Arc<dyn LeadGenFetcher>> {
        self.offered(provider, META_ONLY)
            .map(|c| c as Arc<dyn LeadGenFetcher>)
    }

    fn conversions(&self, provider: Provider) -> Option<Arc<dyn ConversionReporter>> {
        self.offered(provider, META_ONLY)
            .map(|c| c as Arc<dyn ConversionReporter>)
    }

    fn telephony(&self, provider: Provider) -> Option<Arc<dyn Telephony>> {
        self.offered(provider, PBXES)
            .map(|c| c as Arc<dyn Telephony>)
    }

    fn consent(&self, provider: Provider) -> Option<Arc<dyn ConsentSync>> {
        self.offered(provider, NETGSM_ONLY)
            .map(|c| c as Arc<dyn ConsentSync>)
    }

    fn delivery_reports(&self, provider: Provider) -> Option<Arc<dyn DeliveryReports>> {
        self.offered(provider, NETGSM_ONLY)
            .map(|c| c as Arc<dyn DeliveryReports>)
    }

    fn public(&self, provider: Provider) -> Option<Arc<dyn PublicSurface>> {
        self.public
            .get(&provider)
            .cloned()
            .map(|p| p as Arc<dyn PublicSurface>)
    }

    fn public_poller(&self, provider: Provider) -> Option<Arc<dyn PublicPoller>> {
        self.pollers
            .get(&provider)
            .cloned()
            .map(|p| p as Arc<dyn PublicPoller>)
    }

    fn agent_waker(&self) -> Option<Arc<dyn jt_app::ports::wake::AgentWaker>> {
        self.waker
            .clone()
            .map(|w| w as Arc<dyn jt_app::ports::wake::AgentWaker>)
    }

    fn reply_model(&self) -> Option<Arc<dyn jt_app::ports::reply_model::ReplyModel>> {
        self.model
            .clone()
            .map(|m| m as Arc<dyn jt_app::ports::reply_model::ReplyModel>)
    }

    fn payments(&self) -> Option<Arc<dyn jt_app::ports::payments::PaymentDesk>> {
        self.desk
            .clone()
            .map(|d| d as Arc<dyn jt_app::ports::payments::PaymentDesk>)
    }

    fn shop(&self) -> Option<Arc<dyn jt_app::ports::shop::ShopClient>> {
        self.shop
            .clone()
            .map(|s| s as Arc<dyn jt_app::ports::shop::ShopClient>)
    }

    fn draft_model(&self) -> Option<Arc<dyn jt_app::ports::draft_model::DraftModel>> {
        self.drafter
            .clone()
            .map(|m| m as Arc<dyn jt_app::ports::draft_model::DraftModel>)
    }
}

/// What a [`ScriptedModel`] answers one call with.
pub type ModelResult =
    Result<jt_app::ports::reply_model::ModelAnswer, jt_app::ports::reply_model::ModelError>;

type ModelHook =
    Box<dyn FnOnce() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send>;

/// A reply model answering from a script (one answer per call, in order; a call past the end
/// answers `no_tool`), recording every request, and running a hook queued for a call before it
/// answers (what happens while the model thinks). Never reaches the network.
#[derive(Default)]
pub struct ScriptedModel {
    answers: Mutex<VecDeque<ModelResult>>,
    requests: Mutex<Vec<jt_app::ports::reply_model::ModelRequest>>,
    hooks: Mutex<VecDeque<ModelHook>>,
    verdicts: Mutex<VecDeque<JudgeResult>>,
    judged: Mutex<Vec<jt_app::ports::reply_model::JudgeRequest>>,
    counts: Mutex<VecDeque<Result<u32, jt_app::ports::reply_model::ModelError>>>,
    counted: Mutex<Vec<jt_app::ports::reply_model::ModelRequest>>,
}

/// What a [`ScriptedModel`] answers one check with.
pub type JudgeResult =
    Result<jt_app::ports::reply_model::JudgeAnswer, jt_app::ports::reply_model::ModelError>;

impl ScriptedModel {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Queues `answer` for the next call.
    pub fn answer(&self, answer: ModelResult) {
        lock(&self.answers).push_back(answer);
    }

    /// Queues `hook` to run during the next call, before it answers.
    pub fn during_next<F, Fut>(&self, hook: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        lock(&self.hooks).push_back(Box::new(move || Box::pin(hook())));
    }

    /// The requests so far, oldest first.
    pub fn requests(&self) -> Vec<jt_app::ports::reply_model::ModelRequest> {
        lock(&self.requests).clone()
    }

    /// Queues `verdict` for the next check (a check past the script answers `allowed: true`).
    pub fn verdict(&self, verdict: JudgeResult) {
        lock(&self.verdicts).push_back(verdict);
    }

    /// Queues `count` for the next token count (a count past the script answers 1,000 tokens).
    pub fn count(&self, count: Result<u32, jt_app::ports::reply_model::ModelError>) {
        lock(&self.counts).push_back(count);
    }

    /// The requests whose tokens were counted so far, oldest first.
    pub fn counted(&self) -> Vec<jt_app::ports::reply_model::ModelRequest> {
        lock(&self.counted).clone()
    }

    /// The checks asked so far, oldest first.
    pub fn judged(&self) -> Vec<jt_app::ports::reply_model::JudgeRequest> {
        lock(&self.judged).clone()
    }
}

#[async_trait]
impl jt_app::ports::reply_model::ReplyModel for ScriptedModel {
    fn model(&self) -> &str {
        "scripted-model"
    }

    async fn answer(&self, request: &jt_app::ports::reply_model::ModelRequest) -> ModelResult {
        lock(&self.requests).push(request.clone());
        let hook = lock(&self.hooks).pop_front();
        if let Some(hook) = hook {
            hook().await;
        }
        let next = lock(&self.answers).pop_front();
        next.unwrap_or(Ok(jt_app::ports::reply_model::ModelAnswer {
            tool: None,
            stop: jt_app::ports::reply_model::ModelStop::NoTool,
            usage: Default::default(),
        }))
    }

    async fn count_tokens(
        &self,
        request: &jt_app::ports::reply_model::ModelRequest,
    ) -> Result<u32, jt_app::ports::reply_model::ModelError> {
        lock(&self.counted).push(request.clone());
        lock(&self.counts).pop_front().unwrap_or(Ok(1_000))
    }

    async fn judge(&self, request: &jt_app::ports::reply_model::JudgeRequest) -> JudgeResult {
        lock(&self.judged).push(request.clone());
        let next = lock(&self.verdicts).pop_front();
        next.unwrap_or(Ok(jt_app::ports::reply_model::JudgeAnswer {
            allowed: Some(true),
            reason: None,
            category: None,
            usage: Default::default(),
        }))
    }
}

/// One call a [`ScriptedWaker`] received, with what it was given (the token included, so a test
/// can check it reached the target and nowhere else).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WakeCall {
    Routine {
        routine_id: String,
        token: String,
        text: String,
    },
    Webhook {
        url: String,
        secret: Option<String>,
        body: serde_json::Value,
    },
}

/// A waker answering from a script (one answer per call, in order; `Fired` once it runs out)
/// and recording every call. Never reaches the network.
#[derive(Default)]
pub struct ScriptedWaker {
    answers: std::sync::Mutex<std::collections::VecDeque<jt_app::ports::wake::WakeAnswer>>,
    calls: std::sync::Mutex<Vec<WakeCall>>,
}

impl ScriptedWaker {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Queues `answer` for the next call.
    pub fn answer(&self, answer: jt_app::ports::wake::WakeAnswer) {
        self.answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push_back(answer);
    }

    /// The calls so far, oldest first.
    pub fn calls(&self) -> Vec<WakeCall> {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn next(&self, call: WakeCall) -> jt_app::ports::wake::WakeAnswer {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(call);
        self.answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front()
            .unwrap_or(jt_app::ports::wake::WakeAnswer::Fired {
                status: 200,
                session_id: Some("session_scripted".into()),
                session_url: Some("https://claude.ai/code/session_scripted".into()),
            })
    }
}

#[async_trait]
impl jt_app::ports::wake::AgentWaker for ScriptedWaker {
    async fn fire_routine(
        &self,
        routine_id: &str,
        token: &str,
        text: &str,
    ) -> jt_app::ports::wake::WakeAnswer {
        self.next(WakeCall::Routine {
            routine_id: routine_id.to_owned(),
            token: token.to_owned(),
            text: text.to_owned(),
        })
    }

    async fn post_webhook(
        &self,
        url: &str,
        secret: Option<&str>,
        body: &jt_app::ports::wake::WebhookWake,
    ) -> jt_app::ports::wake::WakeAnswer {
        self.next(WakeCall::Webhook {
            url: url.to_owned(),
            secret: secret.map(str::to_owned),
            body: serde_json::to_value(body).unwrap_or_default(),
        })
    }
}

#[async_trait]
impl AdCampaignWriter for ScriptedConnector {
    async fn account_limits(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<AdAccountLimits, ConnectorError> {
        self.record(ConnectorCall::AccountLimits {
            credential: cred.clone(),
            public: public.clone(),
        });
        self.account_limits
            .next("connector", self.provider, "account_limits")
    }
    async fn find_by_name(
        &self,
        cred: &Credential,
        public: &Value,
        level: AdLevel,
        name: &str,
    ) -> Result<Option<String>, ConnectorError> {
        self.record(ConnectorCall::FindByName {
            credential: cred.clone(),
            public: public.clone(),
            level,
            name: name.to_owned(),
        });
        self.find_by_name
            .next("connector", self.provider, "find_by_name")
    }
    async fn create_campaign(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &CampaignSpec,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::CreateCampaign {
            credential: cred.clone(),
            public: public.clone(),
            spec: spec.clone(),
        });
        self.create_campaign
            .next("connector", self.provider, "create_campaign")
    }
    async fn create_adset(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &AdSetSpec,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::CreateAdset {
            credential: cred.clone(),
            public: public.clone(),
            spec: spec.clone(),
        });
        self.create_adset
            .next("connector", self.provider, "create_adset")
    }
    async fn upload_image(
        &self,
        cred: &Credential,
        public: &Value,
        bytes: &[u8],
        name: &str,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::UploadImage {
            credential: cred.clone(),
            public: public.clone(),
            bytes: bytes.to_owned(),
            name: name.to_owned(),
        });
        self.upload_image
            .next("connector", self.provider, "upload_image")
    }
    async fn upload_video(
        &self,
        cred: &Credential,
        public: &Value,
        url: &url::Url,
        name: &str,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::UploadVideo {
            credential: cred.clone(),
            public: public.clone(),
            url: url.clone(),
            name: name.to_owned(),
        });
        self.upload_video
            .next("connector", self.provider, "upload_video")
    }
    async fn upload_video_file(
        &self,
        cred: &Credential,
        public: &Value,
        bytes: &[u8],
        name: &str,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::UploadVideoFile {
            credential: cred.clone(),
            public: public.clone(),
            bytes: bytes.len(),
            name: name.to_owned(),
        });
        self.upload_video
            .next("connector", self.provider, "upload_video")
    }
    async fn create_lead_form(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &LeadFormSpec,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::CreateLeadForm {
            credential: cred.clone(),
            public: public.clone(),
            spec: spec.clone(),
        });
        self.create_lead_form
            .next("connector", self.provider, "create_lead_form")
    }
    async fn create_creative(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &CreativeSpec,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::CreateCreative {
            credential: cred.clone(),
            public: public.clone(),
            spec: spec.clone(),
        });
        self.create_creative
            .next("connector", self.provider, "create_creative")
    }
    async fn create_ad(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &AdSpec,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::CreateAd {
            credential: cred.clone(),
            public: public.clone(),
            spec: spec.clone(),
        });
        self.create_ad.next("connector", self.provider, "create_ad")
    }
    async fn campaign_state(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
    ) -> Result<CampaignProviderState, ConnectorError> {
        self.record(ConnectorCall::CampaignState {
            credential: cred.clone(),
            public: public.clone(),
            campaign_id: campaign_id.to_owned(),
        });
        self.campaign_state
            .next("connector", self.provider, "campaign_state")
    }
    async fn breakdown(
        &self,
        _cred: &Credential,
        _public: &Value,
        campaign_id: &str,
        _objective: jt_app::ports::connectors::AdObjective,
        by: AdBreakdown,
        since: Date,
        until: Date,
    ) -> Result<Option<Vec<AdBreakdownRow>>, ConnectorError> {
        lock(&self.breakdown_calls).push((campaign_id.to_owned(), by, since, until));
        self.breakdown.try_next().unwrap_or(Ok(None))
    }
    async fn audiences(
        &self,
        _cred: &Credential,
        _public: &Value,
    ) -> Result<Option<Vec<SavedAudience>>, ConnectorError> {
        self.saved_audiences.try_next().unwrap_or(Ok(None))
    }
    async fn create_audience(
        &self,
        _cred: &Credential,
        _public: &Value,
        name: &str,
        spec: &AudienceSpec,
    ) -> Result<Option<String>, ConnectorError> {
        let mut made = lock(&self.created_audiences);
        made.push((name.to_owned(), spec.clone()));
        Ok(Some(format!("audience-{}", made.len())))
    }
    async fn fill_audience(
        &self,
        _cred: &Credential,
        _public: &Value,
        audience_id: &str,
        _session: u64,
        members: &[jt_app::ports::connectors::HashedContact],
        replace: bool,
    ) -> Result<Option<jt_app::ports::connectors::AudienceFill>, ConnectorError> {
        lock(&self.filled_audiences).push((audience_id.to_owned(), members.to_vec(), replace));
        Ok(Some(jt_app::ports::connectors::AudienceFill {
            received: members.len() as u64,
            invalid: 0,
        }))
    }
    async fn placement_controls(
        &self,
        _cred: &Credential,
        _public: &Value,
    ) -> Result<Option<PlacementControls>, ConnectorError> {
        Ok(lock(&self.placement_controls).clone())
    }
    async fn set_placement_controls(
        &self,
        _cred: &Credential,
        _public: &Value,
        excluded: &[String],
    ) -> Result<Option<PlacementControls>, ConnectorError> {
        let mut controls = lock(&self.placement_controls);
        if let Some(c) = controls.as_mut() {
            c.excluded = excluded.to_vec();
        }
        Ok(controls.clone())
    }
    async fn applied_placements(
        &self,
        _cred: &Credential,
        _public: &Value,
        _adset_id: &str,
    ) -> Result<Option<AppliedPlacements>, ConnectorError> {
        self.applied_placements.try_next().unwrap_or(Ok(None))
    }
    async fn ad_days(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
        objective: jt_app::ports::connectors::AdObjective,
        since: Date,
        until: Date,
    ) -> Result<Vec<AdDay>, ConnectorError> {
        self.record(ConnectorCall::AdDays {
            credential: cred.clone(),
            public: public.clone(),
            campaign_id: campaign_id.to_owned(),
            objective,
            since,
            until,
        });
        self.ad_days.next("connector", self.provider, "ad_days")
    }
    async fn preview(
        &self,
        cred: &Credential,
        public: &Value,
        creative: &CreativeSpec,
        placement: AdPlacement,
    ) -> Result<String, ConnectorError> {
        self.record(ConnectorCall::Preview {
            credential: cred.clone(),
            public: public.clone(),
            creative: creative.clone(),
            placement,
        });
        self.preview.next("connector", self.provider, "preview")
    }
}

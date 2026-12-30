//! The connector ports of `jt_app`, implemented by [`MetaConnector`] over the modules beside this
//! one.

use async_trait::async_trait;
use jt_app::ports::connectors::{
    AdAccountLimits, AdCampaignWriter, AdDay, AdLevel, AdObjective, AdPlacement, AdSetSpec, AdSpec,
    CampaignProviderState, CampaignSpec, CreativeSpec, LeadFormSpec,
};
use jt_app::ports::connectors::{MessageTemplate, OutboundTemplate, TemplateDraft};

use jt_app::ports::connectors::{AccountAudience, ConversionReporter, OwnPostRead, SaleReport};
use jt_app::ports::connectors::{
    AccountMetrics, AdBudgetWriter, AdInsights, AdSet, AppSync, Asset, Connector,
    InboundEventDraft, InsightsReader, LeadGenFetcher, LeadGenRecord, Media, MessagingSender,
    ModerationAction, OAuthApp, OAuthFlow, OAuthProvider, PlatformScheduled, PostMetrics,
    PrivateReceipt, PublicPoller, PublicSurface, PublicTarget, PublishReceipt, PublishRequest,
    Publisher, Scheduled, SendReceipt, StoryMetrics, SubjectFacts,
};
use jt_app::ports::connectors::{
    AdBreakdown, AdBreakdownRow, AdReach, AppliedPlacements, AudienceFill, AudienceSpec,
    HashedContact, PlacementControls, SavedAudience, SiteSignal,
};
use jt_app::ports::connectors::{OwnPostsPage, OwnPostsQuery, PostImage, SourceVideo};
use jt_connector::{ConnectorError, Credential, ProbeResult, Provider};
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use time::{Date, OffsetDateTime};
use url::Url;

use crate::{
    META_HOSTS, MetaConnector, ads, assets, comments, conversions, insights, leadgen, messaging,
    oauth, own_posts, post_depth, probe, publish, schedule, templates,
};

#[async_trait]
impl Connector for MetaConnector {
    fn provider(&self) -> Provider {
        Provider::Meta
    }

    fn hosts(&self) -> &'static [&'static str] {
        META_HOSTS
    }

    async fn probe(&self, cred: &Credential, public: &Value) -> ProbeResult {
        probe::probe(self, cred, public).await
    }

    async fn refresh(&self, cred: &Credential) -> Result<Option<Credential>, ConnectorError> {
        oauth::refresh(self, cred).await
    }

    async fn on_connected(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Value, ConnectorError> {
        probe::on_connected(self, cred, public).await
    }

    async fn unsubscribe(&self, cred: &Credential, public: &Value) -> Result<(), ConnectorError> {
        probe::unsubscribe(self, cred, public).await
    }
}

#[async_trait]
impl OAuthProvider for MetaConnector {
    fn authorize_url(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        state: &str,
        pkce_challenge: Option<&str>,
    ) -> Result<Url, ConnectorError> {
        oauth::authorize_url(self, app, redirect, state, pkce_challenge)
    }

    async fn exchange(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        code: &str,
        pkce_verifier: Option<&str>,
    ) -> Result<Credential, ConnectorError> {
        oauth::exchange(self, app, redirect, code, pkce_verifier).await
    }

    async fn list_assets(&self, cred: &Credential) -> Result<Vec<Asset>, ConnectorError> {
        assets::list_assets(self, cred).await
    }

    fn authorize_url_for(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        state: &str,
        pkce_challenge: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<Url, ConnectorError> {
        oauth::authorize_url_for(self, app, redirect, state, pkce_challenge, flow)
    }

    async fn exchange_for(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        code: &str,
        pkce_verifier: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<Credential, ConnectorError> {
        oauth::exchange_for(self, app, redirect, code, pkce_verifier, flow).await
    }

    async fn list_assets_for(
        &self,
        cred: &Credential,
        flow: Option<OAuthFlow>,
    ) -> Result<Vec<Asset>, ConnectorError> {
        assets::list_assets_for(self, cred, flow).await
    }
}

#[async_trait]
impl Publisher for MetaConnector {
    fn passing_failure_posted_nothing(&self) -> bool {
        true
    }

    async fn publish(
        &self,
        cred: &Credential,
        public: &Value,
        request: &PublishRequest,
    ) -> Result<PublishReceipt, ConnectorError> {
        publish::publish(self, cred, public, request).await
    }

    async fn first_comment(
        &self,
        cred: &Credential,
        public: &Value,
        external_id: &str,
        text: &str,
    ) -> Result<(), ConnectorError> {
        publish::first_comment(self, cred, public, external_id, text).await
    }

    async fn read_back(
        &self,
        cred: &Credential,
        public: &Value,
        external_id: &str,
    ) -> Result<(), ConnectorError> {
        publish::read_back(self, cred, public, external_id).await
    }

    fn schedule_window(
        &self,
        public: &Value,
        request: &PublishRequest,
    ) -> Option<(time::Duration, time::Duration)> {
        schedule::window(public, request)
    }

    async fn schedule(
        &self,
        cred: &Credential,
        public: &Value,
        request: &PublishRequest,
        at: time::OffsetDateTime,
    ) -> Result<PublishReceipt, ConnectorError> {
        schedule::schedule(self, cred, public, request, at).await
    }

    async fn scheduled(
        &self,
        cred: &Credential,
        public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<Scheduled, ConnectorError> {
        schedule::scheduled(self, cred, public, receipt).await
    }

    async fn withdraw(
        &self,
        cred: &Credential,
        public: &Value,
        receipt: &PublishReceipt,
    ) -> Result<bool, ConnectorError> {
        schedule::withdraw(self, cred, public, receipt).await
    }

    async fn scheduled_list(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Option<Vec<PlatformScheduled>>, ConnectorError> {
        schedule::list(self, cred, public).await
    }
}

#[async_trait]
impl InsightsReader for MetaConnector {
    async fn post_metrics(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
    ) -> Result<PostMetrics, ConnectorError> {
        insights::post_metrics(self, cred, public, post_id).await
    }

    /// An Instagram story's counters; `None` for another kind.
    async fn story_metrics(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
    ) -> Result<Option<StoryMetrics>, ConnectorError> {
        insights::story_metrics(self, cred, public, post_id).await
    }

    async fn account_metrics(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<AccountMetrics, ConnectorError> {
        insights::account_metrics(self, cred, public).await
    }

    /// An Instagram account's own posts; `None` for another kind.
    async fn own_posts(
        &self,
        cred: &Credential,
        public: &Value,
        query: &OwnPostsQuery,
    ) -> Result<Option<OwnPostsPage>, ConnectorError> {
        own_posts::own_posts(self, cred, public, query).await
    }

    /// An Instagram post's image; `None` for another kind.
    async fn own_post_image(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
        index: u32,
        max_bytes: usize,
    ) -> Result<Option<PostImage>, ConnectorError> {
        own_posts::own_post_image(self, cred, public, post_id, index, max_bytes).await
    }

    /// An Instagram video post's video; `None` for another kind or post.
    async fn own_post_video(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
    ) -> Result<Option<SourceVideo>, ConnectorError> {
        own_posts::own_post_video(self, cred, public, post_id).await
    }

    /// An Instagram post in depth; `None` for another kind.
    async fn own_post(
        &self,
        cred: &Credential,
        public: &Value,
        post_id: &str,
        insights: bool,
    ) -> Result<Option<OwnPostRead>, ConnectorError> {
        post_depth::own_post(self, cred, public, post_id, insights).await
    }

    /// An Instagram account's audience; `None` for another kind.
    async fn audience(
        &self,
        cred: &Credential,
        public: &Value,
        now: OffsetDateTime,
    ) -> Result<Option<AccountAudience>, ConnectorError> {
        post_depth::audience(self, cred, public, now).await
    }
}

#[async_trait]
impl MessagingSender for MetaConnector {
    async fn send_text(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        text: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        messaging::send_text(self, cred, public, recipient_id, text).await
    }

    async fn send_image(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        image: &jt_app::ports::connectors::OutboundImage,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        messaging::send_image(self, cred, public, recipient_id, image, caption).await
    }

    async fn send_file(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        file: &jt_app::ports::connectors::OutboundFile,
        caption: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        messaging::send_file(self, cred, public, recipient_id, file, caption).await
    }

    async fn templates(
        &self,
        cred: &Credential,
        public: &Value,
        name: Option<&str>,
    ) -> Result<Option<Vec<MessageTemplate>>, ConnectorError> {
        templates::list(self, cred, public, name).await
    }

    async fn create_template(
        &self,
        cred: &Credential,
        public: &Value,
        draft: &TemplateDraft,
    ) -> Result<(String, String), ConnectorError> {
        templates::create(self, cred, public, draft).await
    }

    async fn delete_template(
        &self,
        cred: &Credential,
        public: &Value,
        id: &str,
        name: &str,
    ) -> Result<(), ConnectorError> {
        templates::delete(self, cred, public, id, name).await
    }

    async fn send_template(
        &self,
        cred: &Credential,
        public: &Value,
        recipient_id: &str,
        template: &OutboundTemplate,
    ) -> Result<SendReceipt, ConnectorError> {
        templates::send(self, cred, public, recipient_id, template).await
    }

    async fn sender_name(
        &self,
        cred: &Credential,
        public: &Value,
        sender_id: &str,
    ) -> Result<Option<String>, ConnectorError> {
        messaging::sender_name(self, cred, public, sender_id).await
    }

    async fn request_app_sync(
        &self,
        cred: &Credential,
        public: &Value,
        sync: AppSync,
    ) -> Result<Option<SendReceipt>, ConnectorError> {
        messaging::request_app_sync(self, cred, public, sync).await
    }

    async fn fetch_media(
        &self,
        cred: &Credential,
        public: &Value,
        media_id: &str,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        messaging::fetch_media(self, cred, public, media_id, max_bytes).await
    }

    async fn fetch_webhook_media(
        &self,
        cred: &Credential,
        public: &Value,
        file: &jt_app::ports::connectors::WebhookMedia,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        messaging::fetch_webhook_media(self, cred, public, file, max_bytes).await
    }

    async fn fetch_story(
        &self,
        public: &Value,
        url: &str,
        max_bytes: usize,
    ) -> Result<Option<Media>, ConnectorError> {
        messaging::fetch_story(self, public, url, max_bytes).await
    }

    async fn fetch_story_image(
        &self,
        public: &Value,
        url: &str,
        max_bytes: usize,
    ) -> Result<Option<jt_app::ports::connectors::StoryImage>, ConnectorError> {
        messaging::fetch_story_image(self, public, url, max_bytes).await
    }
}

#[async_trait]
impl PublicSurface for MetaConnector {
    async fn reply_public(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        text: &str,
    ) -> Result<SendReceipt, ConnectorError> {
        comments::reply_public(self, cred, public, target, text).await
    }

    async fn reply_private(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        text: &str,
    ) -> Result<PrivateReceipt, ConnectorError> {
        comments::reply_private(self, cred, public, target, text).await
    }

    async fn moderate(
        &self,
        cred: &Credential,
        public: &Value,
        target: &PublicTarget,
        action: ModerationAction,
    ) -> Result<(), ConnectorError> {
        comments::moderate(self, cred, public, target, action).await
    }

    async fn subject(
        &self,
        cred: &Credential,
        public: &Value,
        subject_external_id: &str,
    ) -> Result<Option<SubjectFacts>, ConnectorError> {
        comments::subject(self, cred, public, subject_external_id).await
    }
}

#[async_trait]
impl PublicPoller for MetaConnector {
    async fn poll(
        &self,
        _ws: WorkspaceId,
        cred: &Credential,
        public: &Value,
        cursor: &Value,
    ) -> Result<(Vec<InboundEventDraft>, Value), ConnectorError> {
        comments::poll(self, cred, public, cursor).await
    }

    async fn reconcile(
        &self,
        cred: &Credential,
        public: &Value,
        targets: &[PublicTarget],
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        comments::reconcile(self, cred, public, targets).await
    }
}

#[async_trait]
impl ConversionReporter for MetaConnector {
    async fn report_sale(
        &self,
        cred: &Credential,
        public: &Value,
        sale: &SaleReport,
    ) -> Result<(), ConnectorError> {
        conversions::report_sale(self, cred, public, sale).await
    }

    async fn page_speaks_for(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<bool, ConnectorError> {
        conversions::page_speaks_for(self, cred, public).await
    }
}

#[async_trait]
impl LeadGenFetcher for MetaConnector {
    async fn fetch(
        &self,
        cred: &Credential,
        leadgen_id: &str,
    ) -> Result<LeadGenRecord, ConnectorError> {
        leadgen::fetch(self, cred, leadgen_id).await
    }
}

#[async_trait]
impl AdBudgetWriter for MetaConnector {
    async fn set_status(
        &self,
        cred: &Credential,
        entity_id: &str,
        status: jt_app::ports::connectors::AdStatus,
    ) -> Result<(), ConnectorError> {
        ads::set_status(self, cred, entity_id, status).await
    }
    async fn account_context(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<jt_app::ports::connectors::AdAccountContext, ConnectorError> {
        ads::account_context(self, cred, public).await
    }
    async fn adset_insights(
        &self,
        cred: &Credential,
        public: &Value,
        since: Date,
        until: Date,
    ) -> Result<Vec<jt_app::ports::connectors::AdSetInsights>, ConnectorError> {
        ads::adset_insights(self, cred, public, since, until).await
    }
    async fn resolve_adset(
        &self,
        cred: &Credential,
        public: &Value,
        ad_id: &str,
    ) -> Result<Option<String>, ConnectorError> {
        ads::resolve_adset(self, cred, public, ad_id).await
    }

    async fn set_daily_budget(
        &self,
        cred: &Credential,
        entity_id: &str,
        minor: i64,
    ) -> Result<(), ConnectorError> {
        ads::set_daily_budget(self, cred, entity_id, minor).await
    }

    async fn list_adsets(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Vec<AdSet>, ConnectorError> {
        ads::list_adsets(self, cred, public).await
    }

    async fn insights(
        &self,
        cred: &Credential,
        public: &Value,
        since: Date,
        until: Date,
    ) -> Result<Vec<AdInsights>, ConnectorError> {
        ads::insights(self, cred, public, since, until).await
    }
}

#[async_trait]
impl AdCampaignWriter for MetaConnector {
    async fn account_limits(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<AdAccountLimits, ConnectorError> {
        crate::campaigns::account_limits(self, cred, public).await
    }
    async fn find_by_name(
        &self,
        cred: &Credential,
        public: &Value,
        level: AdLevel,
        name: &str,
    ) -> Result<Option<String>, ConnectorError> {
        crate::campaigns::find_by_name(self, cred, public, level, name).await
    }
    async fn create_campaign(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &CampaignSpec,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::create_campaign(self, cred, public, spec).await
    }
    async fn create_adset(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &AdSetSpec,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::create_adset(self, cred, public, spec).await
    }
    async fn upload_image(
        &self,
        cred: &Credential,
        public: &Value,
        bytes: &[u8],
        name: &str,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::upload_image(self, cred, public, bytes, name).await
    }
    async fn upload_video(
        &self,
        cred: &Credential,
        public: &Value,
        url: &url::Url,
        name: &str,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::upload_video(self, cred, public, url, name).await
    }
    async fn create_lead_form(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &LeadFormSpec,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::create_lead_form(self, cred, public, spec).await
    }
    async fn create_creative(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &CreativeSpec,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::create_creative(self, cred, public, spec).await
    }
    async fn create_ad(
        &self,
        cred: &Credential,
        public: &Value,
        spec: &AdSpec,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::create_ad(self, cred, public, spec).await
    }
    async fn campaign_state(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
    ) -> Result<CampaignProviderState, ConnectorError> {
        crate::campaigns::campaign_state(self, cred, public, campaign_id).await
    }
    async fn ad_days(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
        objective: AdObjective,
        since: Date,
        until: Date,
    ) -> Result<Vec<AdDay>, ConnectorError> {
        crate::campaigns::ad_days(self, cred, public, campaign_id, objective, since, until).await
    }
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
        crate::ad_reach::breakdown(self, cred, public, campaign_id, objective, by, since, until)
            .await
            .map(Some)
    }
    async fn reach(
        &self,
        cred: &Credential,
        public: &Value,
        campaign_id: &str,
        since: Date,
        until: Date,
    ) -> Result<Option<AdReach>, ConnectorError> {
        crate::ad_reach::reach(self, cred, public, campaign_id, since, until).await
    }
    async fn site_signals(
        &self,
        cred: &Credential,
        public: &Value,
        since: OffsetDateTime,
    ) -> Result<Option<Vec<SiteSignal>>, ConnectorError> {
        crate::ad_reach::site_signals(self, cred, public, since)
            .await
            .map(Some)
    }
    async fn audiences(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Option<Vec<SavedAudience>>, ConnectorError> {
        crate::ad_reach::audiences(self, cred, public)
            .await
            .map(Some)
    }
    async fn create_audience(
        &self,
        cred: &Credential,
        public: &Value,
        name: &str,
        spec: &AudienceSpec,
    ) -> Result<Option<String>, ConnectorError> {
        crate::ad_reach::create_audience(self, cred, public, name, spec)
            .await
            .map(Some)
    }
    async fn fill_audience(
        &self,
        cred: &Credential,
        public: &Value,
        audience_id: &str,
        session: u64,
        members: &[HashedContact],
        replace: bool,
    ) -> Result<Option<AudienceFill>, ConnectorError> {
        crate::ad_reach::fill_audience(self, cred, public, audience_id, session, members, replace)
            .await
            .map(Some)
    }
    async fn placement_controls(
        &self,
        cred: &Credential,
        public: &Value,
    ) -> Result<Option<PlacementControls>, ConnectorError> {
        crate::ad_reach::placement_controls(self, cred, public)
            .await
            .map(Some)
    }
    async fn set_placement_controls(
        &self,
        cred: &Credential,
        public: &Value,
        excluded: &[String],
    ) -> Result<Option<PlacementControls>, ConnectorError> {
        crate::ad_reach::set_placement_controls(self, cred, public, excluded)
            .await
            .map(Some)
    }
    async fn applied_placements(
        &self,
        cred: &Credential,
        public: &Value,
        adset_id: &str,
    ) -> Result<Option<AppliedPlacements>, ConnectorError> {
        crate::ad_reach::applied_placements(self, cred, public, adset_id)
            .await
            .map(Some)
    }
    async fn preview(
        &self,
        cred: &Credential,
        public: &Value,
        creative: &CreativeSpec,
        placement: AdPlacement,
    ) -> Result<String, ConnectorError> {
        crate::campaigns::preview(self, cred, public, creative, placement).await
    }
}

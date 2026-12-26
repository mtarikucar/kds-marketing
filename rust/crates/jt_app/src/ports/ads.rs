//! Ad campaigns (design 2026-11-10 §8): one record per campaign, from a goal and a budget to
//! what was built at the ad platform, what the agent changed and what it brought.
//!
//! A campaign is opened by a person, or proposed by an agent and approved by a person. An agent
//! only decides: it delivers one plan. Jeeta checks the plan, holds the campaign's whole budget
//! against every limit, and builds the campaign at the provider itself, paused first, with the
//! provider's own total budget as the hard limit.
use crate::error::AppError;
use async_trait::async_trait;
use jt_capability::CapabilityId;
use jt_strategy::HypothesisId;
use jt_studio::MaterialId;
use jt_tenancy::{AgentConnectionId, UserId, WorkspaceId};
use serde::{Deserialize, Serialize};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

/// How long an agent's claim of a campaign lasts without a sign of life.
pub const CAMPAIGN_LEASE: Duration = Duration::minutes(30);
/// How many plans in a row may be refused before the campaign waits for a person.
pub const MAX_PLAN_REFUSALS: u8 = 3;
/// How long a proposal waits for a person's decision before it closes by itself (B16).
pub const PROPOSAL_DAYS: i64 = 7;
/// The most ads one campaign carries.
pub const MAX_ADS: usize = 6;
/// The shortest and the longest a campaign runs.
pub const MIN_RUN: Duration = Duration::hours(24);
pub const MAX_RUN: Duration = Duration::days(90);
/// The most moves a campaign's record keeps (the ledger keeps every one).
pub const MAX_MOVES: usize = 200;
/// The longest goal, reason and note.
pub const MAX_TEXT_CHARS: usize = 2000;
/// How long after its end a campaign that ran at the provider is still read: what the provider
/// reports as spent arrives late, and the last hours before the end would otherwise be lost.
pub const SETTLE_WINDOW: Duration = Duration::hours(48);

/// The ad platform a campaign runs on: the one its ad account is of (design 2026-11-11 B61).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdsPlatform {
    /// A record written before a campaign could run anywhere else reads as Meta.
    #[default]
    Meta,
    Google,
    Linkedin,
    Tiktok,
    X,
}

impl AdsPlatform {
    /// Every platform a campaign can be built on, in a fixed order.
    pub fn all() -> &'static [AdsPlatform] {
        &[
            AdsPlatform::Meta,
            AdsPlatform::Google,
            AdsPlatform::Linkedin,
            AdsPlatform::Tiktok,
            AdsPlatform::X,
        ]
    }

    /// The capability kind of its ad accounts.
    pub fn kind_key(self) -> &'static str {
        match self {
            AdsPlatform::Meta => "meta_ads",
            AdsPlatform::Google => "google_ads",
            AdsPlatform::Linkedin => "linkedin_ads",
            AdsPlatform::Tiktok => "tiktok_ads",
            AdsPlatform::X => "x_ads",
        }
    }

    /// The platform whose ad accounts are of capability kind `kind_key`, if one is.
    pub fn of_kind(kind_key: &str) -> Option<AdsPlatform> {
        AdsPlatform::all()
            .iter()
            .copied()
            .find(|p| p.kind_key() == kind_key)
    }
}

fn youngest() -> u8 {
    18
}
fn oldest() -> u8 {
    65
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CampaignOpenedBy {
    /// A person opened it: it starts without anybody's approval (S20).
    Human { user: UserId },
    /// An agent proposed it: it spends nothing until a person approves it (S24).
    System { agent: AgentConnectionId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignApproval {
    pub by: UserId,
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignDecline {
    pub by: UserId,
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    pub reason: String,
}

/// An agent's hold on a campaign while it plans. The token itself is never stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignClaim {
    pub agent: AgentConnectionId,
    pub token_hash: String,
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    #[serde(with = "jt_studio::time_compat")]
    pub lease_until: OffsetDateTime,
}

/// What the campaign is for: what Jeeta asks the platform to bring, and counts as its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdResult {
    /// Visits to a website (Meta's traffic objective).
    LinkClick,
    /// The platform's own lead form, filled in without leaving the app.
    LeadForm,
    /// As many people as possible see the ad (awareness).
    Reach,
    /// Video watched to the end or for 15 seconds (ThruPlay); a video ad only.
    VideoViews,
    /// Likes, comments, shares and saves of the ad.
    PostEngagement,
    /// Conversations started in Messenger, Instagram Direct or WhatsApp.
    Messages,
    /// A conversion on the website, counted by the account's pixel.
    Conversions,
}

impl AdResult {
    /// Every result, in a fixed order.
    pub fn all() -> &'static [AdResult] {
        &[
            AdResult::LinkClick,
            AdResult::LeadForm,
            AdResult::Reach,
            AdResult::VideoViews,
            AdResult::PostEngagement,
            AdResult::Messages,
            AdResult::Conversions,
        ]
    }
}

/// The website event a conversion campaign is optimized for (Meta pixel standard events).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PixelEvent {
    Purchase,
    Lead,
    CompleteRegistration,
    AddToCart,
    InitiatedCheckout,
    AddPaymentInfo,
    AddToWishlist,
    ContentView,
    Search,
}

/// The pixel and the event a conversion campaign counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanConversion {
    /// The Meta pixel's id (Events Manager).
    pub pixel_id: String,
    pub event: PixelEvent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Destination {
    Website {
        url: String,
        /// For a `conversions` campaign: the pixel and the event that count.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        conversion: Option<PlanConversion>,
    },
    LeadForm {
        /// The Facebook Page the form belongs to.
        page: CapabilityId,
        name: String,
        /// `FULL_NAME`, `EMAIL`, `PHONE`.
        questions: Vec<String>,
        privacy_policy_url: String,
        thank_you_url: String,
    },
    /// A conversation in the apps named: `messenger`, `instagram`, `whatsapp`.
    Messages {
        /// The Facebook Page the conversations belong to.
        page: CapabilityId,
        apps: Vec<String>,
    },
    /// No link at all: the ad is seen, watched or engaged with where it is shown (`reach`,
    /// `video_views`, `post_engagement`).
    #[serde(rename = "none")]
    NoLink,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanInterest {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanAudience {
    pub countries: Vec<String>,
    #[serde(default)]
    pub regions: Vec<String>,
    #[serde(default)]
    pub cities: Vec<String>,
    /// 18 when left out.
    #[serde(default = "youngest")]
    pub age_min: u8,
    /// 65 (and older) when left out.
    #[serde(default = "oldest")]
    pub age_max: u8,
    /// `1` men, `2` women; empty: everybody.
    #[serde(default)]
    pub genders: Vec<u8>,
    #[serde(default)]
    pub interests: Vec<PlanInterest>,
    #[serde(default)]
    pub broad: bool,
    /// Meta's language ids (`adlocale` search): only people using one of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locales: Vec<u32>,
    /// Places with a radius around them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<PlanPlace>,
    /// Postal codes, as Meta's keys (`US:94304`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zips: Vec<String>,
    /// Regions and cities left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_regions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_cities: Vec<String>,
    /// Behaviors (`adTargetingCategory` behaviors), as interests are given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub behaviors: Vec<PlanInterest>,
    /// Interests whose people are left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_interests: Vec<PlanInterest>,
    /// The ad account's custom and lookalike audiences, by id: included, and left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_audiences: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_custom_audiences: Vec<String>,
}

/// A place and the distance around it the ad reaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanPlace {
    /// Decimal degrees, as text (`"41.0082"`).
    pub latitude: String,
    pub longitude: String,
    /// 1 to 80 kilometres.
    pub radius_km: u16,
}

/// Where the ads are shown: left to the platform (the default, and the only choice on a platform
/// that has no placements to name), or on the named ones.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanPlacements {
    #[default]
    Automatic,
    #[serde(untagged)]
    Platforms {
        /// `facebook`, `instagram`, `messenger`, `audience_network`, `threads`.
        platforms: Vec<String>,
        /// Narrower places on those platforms (`instagram_reels`, `facebook_feed`, ...: see
        /// `usecases::ads::platform::META_POSITIONS`); empty: every place of the platforms.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        positions: Vec<String>,
        /// `mobile`, `desktop`; empty: both.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        devices: Vec<String>,
    },
}

/// What an ad shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdFormat {
    /// One image (`material_ids`), or, on a platform whose ad shows none, its texts alone.
    #[default]
    Image,
    /// One video (`material_ids`), with an optional cover image (`thumbnail`).
    Video,
    /// 2 to 10 cards, each an image or a video with its own headline and link (`cards`).
    Carousel,
    /// A post or Reel the account already published, run as it is (`source_post`).
    ExistingPost,
}

/// One card of a carousel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanCard {
    /// An image or a video material.
    pub material_id: MaterialId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub headline: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Where this card leads; the campaign's website when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A post the account already published, run as the ad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSourcePost {
    /// The `instagram` or `facebook_page` capability that published it.
    pub account: CapabilityId,
    /// The platform's id of the post (`jeeta_social_own_posts`): an Instagram media id (a
    /// photo, a video, a carousel or a Reel), or a Page post id.
    pub post_id: String,
}

/// How the platform bids for the campaign's results.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanBid {
    /// `lowest_cost` (the default), `cost_cap` (an average cost per result to stay near) or
    /// `bid_cap` (the most bid in any auction).
    pub strategy: String,
    /// The cap, in minor units of the campaign's currency; none for `lowest_cost`.
    #[serde(default)]
    pub amount_minor: Option<i64>,
}

/// Hours of the week the ads run (in the ad account's time zone).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanHours {
    /// 0 Sunday to 6 Saturday.
    pub days: Vec<u8>,
    /// Minutes after midnight, on the hour: 0 to 1380, and 60 to 1440.
    pub start_minute: u16,
    pub end_minute: u16,
}

/// How often one person may see the ads, for a `reach` campaign.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanFrequency {
    pub max_impressions: u16,
    pub every_days: u16,
}

/// One ad of a plan. Which of its fields an ad carries is its platform's
/// (`usecases::ads::platform`): an image ad its image, its texts, its call to action and the
/// account it speaks as; a search ad its headlines and descriptions. A field the platform does
/// not take is left out; one given anyway is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanAd {
    pub name: String,
    /// What the ad shows; `image` when left out.
    #[serde(default)]
    pub format: AdFormat,
    /// One image (an `image` ad) or one video (a `video` ad) material.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material_ids: Vec<MaterialId>,
    /// A video ad's cover image; the platform picks a frame when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<MaterialId>,
    /// A carousel's cards.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<PlanCard>,
    /// The post an `existing_post` ad runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_post: Option<PlanSourcePost>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub primary_text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub headline: String,
    #[serde(default)]
    pub description: Option<String>,
    /// `LEARN_MORE`, `SIGN_UP`, `SHOP_NOW`, `CONTACT_US`, `GET_QUOTE`, `SUBSCRIBE`, `APPLY_NOW`,
    /// `BOOK_NOW`, `DOWNLOAD`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub call_to_action: String,
    /// The account the ad speaks as: a Facebook Page on Meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<CapabilityId>,
    #[serde(default)]
    pub instagram: Option<CapabilityId>,
    /// A search ad's headlines, of which the platform shows a few at a time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headlines: Vec<String>,
    /// A search ad's descriptions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub descriptions: Vec<String>,
    /// A brand ad's business name (Google's Demand Gen and Performance Max).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub business_name: String,
    /// A brand ad's logo: a square image material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<MaterialId>,
    /// A brand ad's long headlines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub long_headlines: Vec<String>,
    pub hypothesis_id: HypothesisId,
}

impl PlanAd {
    /// The materials the ad uploads to the provider into [`BuiltAd::uploaded`], in order: a
    /// video and its cover, a carousel's cards. An image ad's image goes to
    /// [`BuiltAd::image_hash`] instead, as it always did.
    /// An image ad's images after its first, and a brand ad's logo (last), are uploads too.
    pub fn uploads(&self) -> Vec<MaterialId> {
        let media: Vec<MaterialId> = match self.format {
            AdFormat::Image => self.material_ids.iter().skip(1).copied().collect(),
            AdFormat::Video => self
                .material_ids
                .iter()
                .copied()
                .chain(self.thumbnail)
                .collect(),
            AdFormat::Carousel => self.cards.iter().map(|c| c.material_id).collect(),
            AdFormat::ExistingPost => Vec::new(),
        };
        media.into_iter().chain(self.logo).collect()
    }
}

/// A Google campaign's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanCampaignType {
    Search,
    DemandGen,
    PerformanceMax,
}

impl CampaignPlan {
    /// The campaign's kind: the one named, else search when the plan names keywords, else
    /// Demand Gen. Only Google's plans have one other than search.
    pub fn campaign_type(&self) -> PlanCampaignType {
        self.campaign_type.unwrap_or(if self.keywords.is_empty() {
            PlanCampaignType::DemandGen
        } else {
            PlanCampaignType::Search
        })
    }
}

/// What the agent delivers: everything Jeeta needs to build the campaign, and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignPlan {
    pub ad_account: CapabilityId,
    pub result: AdResult,
    pub destination: Destination,
    /// Must be empty in this version (B33).
    #[serde(default)]
    pub special_ad_categories: Vec<String>,
    pub audience: PlanAudience,
    #[serde(default)]
    pub placements: PlanPlacements,
    /// The searches the ads answer, on a platform that shows ads on searches.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Which kind of campaign, on a platform with more than one (Google): `search` when the plan
    /// names keywords, else `demand_gen`, when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign_type: Option<PlanCampaignType>,
    #[serde(with = "jt_studio::time_compat")]
    pub end_at: OffsetDateTime,
    /// How the platform bids; the lowest cost when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bid: Option<PlanBid>,
    /// The hours the ads run; all the time when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedule: Vec<PlanHours>,
    /// How often one person sees the ads, for a `reach` campaign.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<PlanFrequency>,
    pub ads: Vec<PlanAd>,
    /// When the money stops by itself because the ads do badly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_rule: Option<StopRule>,
    /// Whether it tries something new or spends on what is known to work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<PlanStage>,
    /// What the agent decided, for the person who reads the campaign.
    pub summary: String,
    /// Who sees it, in one sentence.
    pub audience_summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltAdStatus {
    Active,
    Paused,
    InReview,
    Disapproved,
}

/// One ad as it stands at the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltAd {
    /// Its place in the plan's ads.
    pub index: usize,
    pub status: BuiltAdStatus,
    #[serde(default)]
    pub feedback: Option<String>,
    #[serde(default)]
    pub image_hash: Option<String>,
    /// What the provider answered for each of the ad's uploads ([`PlanAd::uploads`]) but an
    /// image ad's image (`image_hash`), in order: an image's hash or a video's id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uploaded: Vec<String>,
    #[serde(default)]
    pub creative_id: Option<String>,
    #[serde(default)]
    pub ad_id: Option<String>,
    /// A person or the agent paused this ad (a move): it stays paused when the campaign runs.
    #[serde(default)]
    pub held: bool,
    /// How many times the ad was replaced after the provider turned it down: part of its name
    /// at the provider, so that a replacement is never taken for the ad it replaces.
    #[serde(default)]
    pub generation: u32,
    /// The provider ads this one replaced; they stay paused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaced_ad_ids: Vec<String>,
    /// Why the provider refused for good to build this ad, added to a campaign that already
    /// runs: only this ad is left out (the campaign runs on), until a fix replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// What Jeeta built at the provider, step by step: each id is recorded before the next step, so
/// that a build that was cut off goes on from where it was and nothing is created twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Built {
    pub account: CapabilityId,
    /// The platform of `account`.
    #[serde(default)]
    pub platform: AdsPlatform,
    #[serde(default)]
    pub campaign_id: Option<String>,
    #[serde(default)]
    pub adset_id: Option<String>,
    #[serde(default)]
    pub form_id: Option<String>,
    pub ads: Vec<BuiltAd>,
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub activated_at: Option<OffsetDateTime>,
    /// The provider refused a step for good: what it said. What was created stays paused.
    #[serde(default)]
    pub failed: Option<String>,
    /// When the provider was last asked how the campaign stands.
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub watched_at: Option<OffsetDateTime>,
    /// Whether the provider confirmed the campaign paused, after a stop asked for it.
    #[serde(default)]
    pub provider_paused: bool,
    /// The last seven days' reach, where the provider tells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<SeenReach>,
    /// The page the ads lead to, as last looked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<SeenPage>,
}

impl Built {
    /// Whether every provider object exists.
    pub fn complete(&self) -> bool {
        self.campaign_id.is_some()
            && self.adset_id.is_some()
            && !self.ads.is_empty()
            && self.ads.iter().all(|a| a.ad_id.is_some())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveKind {
    PauseAd,
    ResumeAd,
    AddAd,
    FixAd,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveOutcome {
    Done,
    Refused,
}

/// What the agent changed while the campaign ran, with why and what came of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignMove {
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    pub kind: MoveKind,
    #[serde(default)]
    pub ad: Option<usize>,
    pub reason: String,
    pub outcome: MoveOutcome,
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopBy {
    Person,
    Budget,
    Agent,
    /// The plan's own stop rule ([`StopRule`]).
    Rule,
}

/// The rule a plan stops itself by: once `after_spend_minor` is spent, a result may cost no more
/// than `max_cost_per_result_minor`, and no result at all counts as too dear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopRule {
    pub max_cost_per_result_minor: i64,
    pub after_spend_minor: i64,
}

impl StopRule {
    /// Whether `spent` for `results` breaks the rule; results nobody counted break nothing.
    pub fn broken(&self, spent: i64, results: Option<i64>) -> bool {
        let Some(results) = results else {
            return false;
        };
        spent >= self.after_spend_minor
            && i128::from(spent)
                > i128::from(self.max_cost_per_result_minor) * i128::from(results.max(0))
    }
}

/// What a campaign's money is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStage {
    /// Trying something new: 10 to 20 percent of the money.
    Test,
    /// What a test showed to work.
    Scale,
}

/// How often the people an ad reached saw it over the last days, as the provider counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenReach {
    #[serde(with = "jt_studio::time_compat::date")]
    pub since: Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub until: Date,
    pub reach: i64,
    pub impressions: i64,
}

/// How the page the ads lead to answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenPage {
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    /// The HTTP status of the page, after its redirects.
    pub status: u16,
    /// How long it took until the whole page was here.
    pub millis: u32,
    pub title: Option<String>,
}

/// Something about a campaign that asks for a look ([`crate::usecases::ads::signs`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Sign {
    pub kind: &'static str,
    /// The ad it is about, by its place in the plan.
    pub ad: Option<usize>,
    pub data: serde_json::Value,
}

/// What a workspace keeps about its advertising beside the campaigns, one document.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdsBook {
    /// The tax the ad platforms' bills carry on top, in percent; what the business really pays.
    pub tax_percent: Option<u8>,
    pub invoices: Vec<AdInvoice>,
    /// When each customer list was last sent, by the audience's id at the provider.
    pub lists: std::collections::BTreeMap<String, ListSent>,
    /// The last look at each ad account's website signals.
    pub signals: std::collections::BTreeMap<CapabilityId, SignalsSeen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListSent {
    pub name: String,
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    pub people: usize,
}

/// An ad platform's bill for one month.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdInvoice {
    pub id: Uuid,
    /// The first day of its month.
    #[serde(with = "jt_studio::time_compat::date")]
    pub month: Date,
    pub platform: AdsPlatform,
    /// Without tax.
    pub amount_minor: i64,
    pub tax_minor: i64,
    pub currency: String,
    /// The bill's own number.
    pub number: String,
    /// Where the bill itself is kept.
    #[serde(default)]
    pub link: Option<String>,
    #[serde(with = "jt_studio::time_compat")]
    pub saved_at: OffsetDateTime,
}

/// What an ad account's website signals (its pixels) said in the last seven days.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalsSeen {
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    pub pixels: Vec<super::connectors::SiteSignal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignStop {
    pub by: StopBy,
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    BudgetSpent,
    EndDate,
    Person,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignEnd {
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    pub reason: EndReason,
}

/// One ad's numbers on one day, as the provider reports them. A number it does not give is
/// absent, never zero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdDayRow {
    #[serde(with = "jt_studio::time_compat::date")]
    pub day: Date,
    pub ad: usize,
    #[serde(default)]
    pub spent_minor: Option<i64>,
    #[serde(default)]
    pub impressions: Option<i64>,
    #[serde(default)]
    pub clicks: Option<i64>,
    #[serde(default)]
    pub results: Option<i64>,
}

/// What a test's ads are measured by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestMetric {
    /// The most results (the campaign's own result).
    Results,
    /// The lowest spend per result.
    CostPerResult,
    /// The most clicks per impression.
    ClickRate,
}

/// One ad of a test with its numbers: summed over the campaign's days.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestArm {
    /// Its place in the plan's ads.
    pub ad: usize,
    pub name: String,
    pub spent_minor: i64,
    pub impressions: i64,
    pub clicks: i64,
    pub results: i64,
    /// Its share of the test's spend, in basis points: the platform does not split spend
    /// evenly between the ads of one ad set.
    pub spend_share_bp: i64,
    /// The metric's value: results, spend per result in minor units, or clicks per 10,000
    /// impressions. Absent when it cannot be worked out yet.
    pub value: Option<i64>,
    /// How much of what the metric counts it has (results, or clicks for the click rate).
    pub sample: i64,
    /// Whether that reached the test's sample.
    pub enough: bool,
}

/// How a test ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestOutcome {
    /// The ad that won; none when the test ended without a winner.
    pub winner: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(with = "jt_studio::time_compat")]
    pub at: OffsetDateTime,
    /// The numbers it was decided on.
    pub arms: Vec<TestArm>,
}

/// A test between a campaign's own ads: what is asked, the one thing that differs between the
/// ads, and what decides. A winner is named only on enough results.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdTest {
    pub question: String,
    /// The one thing that differs between the ads (the image, the hook, the text, …).
    pub variable: String,
    pub metric: TestMetric,
    /// How much of what the metric counts each ad needs before a winner is named.
    pub min_sample: u32,
    /// The ads compared, by their place in the plan.
    pub arms: Vec<usize>,
    #[serde(with = "jt_studio::time_compat")]
    pub set_at: OffsetDateTime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TestOutcome>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignState {
    Proposed,
    Queued,
    Planning,
    Building,
    InReview,
    Live,
    Paused,
    Rejected,
    Ended,
    Held,
    Expired,
    Declined,
}

/// The state as an answer carries it; never stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignStateOut {
    pub state: CampaignState,
    pub note: Option<String>,
}

/// What the campaign spent and brought so far; never stored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignTotals {
    pub spent_minor: i64,
    pub results: Option<i64>,
    pub result_kind: Option<AdResult>,
    pub impressions: Option<i64>,
    pub clicks: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdCampaign {
    pub id: Uuid,
    pub workspace_id: WorkspaceId,
    pub revision: u64,
    pub title: String,
    pub goal: String,
    /// The campaign's budget: a total, in minor units of `currency`. The provider gets it as the
    /// campaign's lifetime budget (B32).
    pub budget_minor: i64,
    pub currency: String,
    #[serde(with = "jt_studio::time_compat")]
    pub start_at: OffsetDateTime,
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub end_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub account_hint: Option<CapabilityId>,
    pub opened_by: CampaignOpenedBy,
    #[serde(default)]
    pub approval: Option<CampaignApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declined: Option<CampaignDecline>,
    /// Why the agent proposed it, for a proposal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<CampaignClaim>,
    #[serde(default)]
    pub refused: u8,
    /// Why the last plan was refused, field by field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<serde_json::Value>,
    #[serde(default)]
    pub plan: Option<CampaignPlan>,
    #[serde(default)]
    pub built: Option<Built>,
    #[serde(default)]
    pub moves: Vec<CampaignMove>,
    #[serde(default)]
    pub stop: Option<CampaignStop>,
    #[serde(default)]
    pub ended: Option<CampaignEnd>,
    /// Daily numbers per ad; one row per ad and day, the latest reading.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<AdDayRow>,
    /// The test between its ads, when one is set (`usecases::ads::test`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<AdTest>,
    /// The post of the business this campaign was proposed to promote, by its platform's id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boosts: Option<String>,
    /// A person let it go on after its stop rule stopped it: the rule counts from this day.
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub rule_from: Option<Date>,
    /// What of the provider's reported spend is already in the budget's spend entries.
    #[serde(default)]
    pub recorded_spend_minor: i64,
    #[serde(with = "jt_studio::time_compat")]
    pub created_at: OffsetDateTime,
    #[serde(with = "jt_studio::time_compat")]
    pub updated_at: OffsetDateTime,
    /// Projections of an answer; never stored.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub state: Option<CampaignStateOut>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub totals: Option<CampaignTotals>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    pub signs: Vec<Sign>,
}

impl AdCampaign {
    /// The state at `now`, first match wins (design §8.3).
    pub fn state_at(&self, now: OffsetDateTime) -> CampaignState {
        if self.ended.is_some() {
            return CampaignState::Ended;
        }
        if self.declined.is_some() {
            return CampaignState::Declined;
        }
        if matches!(self.opened_by, CampaignOpenedBy::System { .. }) && self.approval.is_none() {
            return if now - self.created_at >= Duration::days(PROPOSAL_DAYS) {
                CampaignState::Expired
            } else {
                CampaignState::Proposed
            };
        }
        if self.refused >= MAX_PLAN_REFUSALS {
            return CampaignState::Held;
        }
        if self.stop.is_some() {
            return CampaignState::Paused;
        }
        if let Some(built) = &self.built {
            if built.failed.is_some() {
                return CampaignState::Held;
            }
            if built.activated_at.is_none() {
                return CampaignState::Building;
            }
            let running: Vec<_> = built.ads.iter().filter(|a| !a.held).collect();
            if built
                .ads
                .iter()
                .any(|a| a.status == BuiltAdStatus::Disapproved)
            {
                return CampaignState::Rejected;
            }
            if !running.is_empty() && running.iter().all(|a| a.status == BuiltAdStatus::Active) {
                return CampaignState::Live;
            }
            return CampaignState::InReview;
        }
        if self.claim.as_ref().is_some_and(|c| c.lease_until > now) {
            return CampaignState::Planning;
        }
        CampaignState::Queued
    }

    /// Whether an agent is needed now: a plan, or a fix after the provider turned an ad down.
    pub fn needs_agent(&self, now: OffsetDateTime) -> bool {
        self.start_at <= now
            && match self.state_at(now) {
                CampaignState::Queued => true,
                CampaignState::Rejected => self.claim.as_ref().is_none_or(|c| c.lease_until <= now),
                _ => false,
            }
    }

    /// Whether the campaign is over for good: nothing more is spent on it.
    pub fn closed_at(&self, now: OffsetDateTime) -> bool {
        matches!(
            self.state_at(now),
            CampaignState::Ended | CampaignState::Declined | CampaignState::Expired
        )
    }

    /// What the provider reported as spent, from the daily rows.
    pub fn spent_minor(&self) -> i64 {
        self.results
            .iter()
            .filter_map(|r| r.spent_minor)
            .fold(0i64, i64::saturating_add)
    }

    /// Whether the campaign may still be running at the provider: it was activated there and
    /// the provider has not confirmed a pause since.
    pub fn at_provider(&self) -> bool {
        self.built
            .as_ref()
            .is_some_and(|b| b.activated_at.is_some() && !b.provider_paused)
    }

    /// What of the budget is still committed: nothing once the campaign is over, else what is
    /// left to spend. A campaign that has not started building commits its whole budget from
    /// the moment it is opened (or approved), so that two campaigns cannot share one remainder.
    /// A campaign that ended keeps its commitment until the provider confirms its pause: until
    /// then the provider may still spend what is left of it.
    pub fn committed_minor(&self, now: OffsetDateTime) -> i64 {
        match self.state_at(now) {
            CampaignState::Declined | CampaignState::Expired | CampaignState::Proposed => 0,
            CampaignState::Ended if !self.at_provider() => 0,
            _ => (self.budget_minor - self.spent_minor()).max(0),
        }
    }

    /// The campaign with its projections for an answer at `now`.
    pub fn present(mut self, now: OffsetDateTime) -> Self {
        let state = self.state_at(now);
        let note = match state {
            CampaignState::Held => self
                .built
                .as_ref()
                .and_then(|b| b.failed.clone())
                .or_else(|| Some("plan_refused".into())),
            CampaignState::Paused => self.stop.as_ref().map(|s| s.reason.clone()),
            // Over here, not yet confirmed paused there: the watch keeps trying.
            CampaignState::Ended if self.at_provider() => Some("provider_still_running".into()),
            CampaignState::Rejected => self.built.as_ref().and_then(|b| {
                b.ads
                    .iter()
                    .find(|a| a.status == BuiltAdStatus::Disapproved)
                    .and_then(|a| a.feedback.clone())
            }),
            _ => None,
        };
        let sum = |pick: fn(&AdDayRow) -> Option<i64>| {
            let values: Vec<i64> = self.results.iter().filter_map(pick).collect();
            (!values.is_empty()).then(|| values.into_iter().fold(0i64, i64::saturating_add))
        };
        self.totals = Some(CampaignTotals {
            spent_minor: self.spent_minor(),
            results: sum(|r| r.results),
            result_kind: self.plan.as_ref().map(|p| p.result),
            impressions: sum(|r| r.impressions),
            clicks: sum(|r| r.clicks),
        });
        self.state = Some(CampaignStateOut { state, note });
        // The claim is the agent's: the token's hash is nobody's to read.
        if let Some(claim) = &mut self.claim {
            claim.token_hash = String::new();
        }
        self
    }
}

/// Which campaigns a list holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignScope {
    /// Not over: by start time, then id.
    Open,
    /// Over (ended, declined, expired): newest first.
    Closed,
}

#[async_trait]
pub trait AdsRepo: Send + Sync {
    async fn get_campaign(&mut self, id: Uuid) -> Result<Option<AdCampaign>, AppError>;
    /// The campaign, locked until the bundle ends.
    async fn lock_campaign(&mut self, id: Uuid) -> Result<Option<AdCampaign>, AppError>;
    /// The campaigns that are not marked closed (at most 200, by start time then id), or the
    /// closed ones newest first, 50 a page, those closed before `before`.
    async fn list_campaigns(
        &mut self,
        scope: CampaignScope,
        before: Option<OffsetDateTime>,
    ) -> Result<Vec<AdCampaign>, AppError>;
    /// The closed campaigns the watch still follows: the ones that were activated at the
    /// provider and either closed after `since` (their last spend may still arrive) or are not
    /// confirmed paused there. At most 200, the ones closed first first.
    async fn list_winding_down(
        &mut self,
        since: OffsetDateTime,
    ) -> Result<Vec<AdCampaign>, AppError>;
    /// Stores the campaign at `campaign.revision`, which must follow `expected` (`None`: a new
    /// campaign; a taken id is `CONFLICT`). `closed_at` marks it as over for the lists.
    async fn save_campaign(
        &mut self,
        campaign: AdCampaign,
        expected: Option<u64>,
        closed_at: Option<OffsetDateTime>,
    ) -> Result<(), AppError>;
    /// What the workspace keeps beside its campaigns, empty when it kept nothing yet; with
    /// `lock` it stays the caller's until the bundle ends.
    async fn book(&mut self, lock: bool) -> Result<AdsBook, AppError>;
    async fn save_book(&mut self, book: &AdsBook) -> Result<(), AppError>;
}

//! What a plan must look like on each ad platform (design 2026-11-11 B63 to B66).
//!
//! A campaign runs on one platform, the one its ad account is of. The campaign itself (a goal, a
//! total budget, a start and an end, one plan, Jeeta building it paused first) is the same on
//! every platform; what an ad carries is not: a Meta ad shows an image under a Page's name, a
//! Google search ad is a handful of headlines and descriptions answering searches, a LinkedIn ad
//! is an image and a text under the company page of its ad account. This table says
//! which fields of the one plan each platform takes, how long its texts may be and how long a
//! campaign may run there. A plan is held against its platform's row before anything is read or
//! sent: a field the platform does not take is refused naming the field, never dropped.
//!
//! What the platform's API then needs to build that plan is its adapter's business, behind
//! `AdCampaignWriter`.
use crate::ports::ads::{AdFormat, AdResult, AdsPlatform};
use serde::Serialize;

/// A list of texts a plan carries: how many, and how long each may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TextList {
    pub min: usize,
    pub max: usize,
    pub chars: usize,
}

/// One platform's row. `None` and `false` mean "not taken on this platform".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PlatformRules {
    pub platform: AdsPlatform,
    /// The capability kind of the platform's ad accounts.
    pub account_kind: &'static str,
    /// The capability kind of the account an ad speaks as (`page`).
    pub page_kind: Option<&'static str>,
    pub instagram: bool,
    /// Whether an ad shows one image (`material_ids`).
    pub image: bool,
    /// The media types the platform takes an ad's image in; empty: any image.
    pub image_types: &'static [&'static str],
    /// Whether the platform refuses emoji in an ad's texts.
    pub no_emoji: bool,
    /// Whether the platform refuses a link written out in an ad's `primary_text` (the ad's own
    /// link element carries the address).
    pub no_link: bool,
    /// The longest `primary_text`, `headline` and `description` (the last is optional where
    /// taken).
    pub primary_text: Option<usize>,
    pub headline: Option<usize>,
    pub description: Option<usize>,
    /// The values `call_to_action` may take; empty: no call to action.
    pub calls_to_action: &'static [&'static str],
    /// A search ad's `headlines` and `descriptions`.
    pub headlines: Option<TextList>,
    pub descriptions: Option<TextList>,
    /// The plan's `keywords`.
    pub keywords: Option<TextList>,
    /// Whether the campaign may collect leads with the platform's own form (`lead_form`); every
    /// platform takes `link_click`.
    pub lead_form: bool,
    /// Whether the audience may be narrowed by age and gender.
    pub audience_age_and_gender: bool,
    /// Whether the audience may name regions, cities and interests (each platform has its own
    /// keys for them: only Meta's are known here).
    pub audience_places_and_interests: bool,
    /// Whether the audience may be left to the platform (`broad`).
    pub broad_audience: bool,
    /// Whether `placements` may name platforms; else it is `automatic`.
    pub placements: bool,
    /// The shortest and the longest a campaign may run on this platform.
    pub min_run_hours: i64,
    pub max_run_days: i64,
    /// Whether the platform says it never spends more than the campaign's total budget. Where it
    /// does not, Jeeta's own watch is what stops the campaign at its budget.
    pub hard_budget_cap: bool,
    /// How often the platform is asked how a running campaign stands.
    pub watch_minutes: i64,
    /// What an ad may show (`format`): only `image` on a platform with one format.
    pub formats: &'static [AdFormat],
    /// What a campaign may be for (`result`).
    pub results: &'static [AdResult],
    /// The media types a video ad's video may be.
    pub video_types: &'static [&'static str],
    /// The fewest and the most cards of a carousel.
    pub cards: (usize, usize),
    /// Whether `placements` may name narrower places (`positions`) and devices.
    pub positions: bool,
    /// Whether the audience takes languages, radius places, postal codes, exclusions,
    /// behaviors and custom audiences.
    pub audience_more: bool,
    /// Whether the plan may set a bid strategy, a schedule of hours and a frequency cap.
    pub bidding_and_schedule: bool,
    /// The platforms `placements` may name (`facebook`, `tiktok`, ...); empty: none.
    pub platform_names: &'static [&'static str],
    /// The capability kinds of the accounts whose published posts may run as an ad
    /// (`existing_post`).
    pub post_kinds: &'static [&'static str],
    /// Whether a carousel's card may be a video, and may lead to its own address.
    pub card_videos: bool,
    pub card_links: bool,
    /// The longest headline of a carousel's card; `None`: a card has none.
    pub card_headline: Option<usize>,
    /// Whether a video ad may name its cover image (`thumbnail`).
    pub video_thumbnail: bool,
    /// Whether every ad of a campaign is of one format (the platform's campaign has one).
    pub one_format: bool,
    /// Whether an ad's video goes to the platform as its bytes (the platform cannot fetch it
    /// from an address).
    pub video_by_bytes: bool,
    /// Whether the platform shows how an ad will look (`ads.ad_preview`).
    pub preview: bool,
    /// Whether no two ads of a campaign may say the same. On a platform where an ad has no
    /// name, what it says is the only thing it is known by: the build finds an ad it already
    /// made by its texts, and two ads saying the same could not be told apart.
    pub distinct_ads: bool,
    /// The most images an image ad shows (Google's Demand Gen and Performance Max take several;
    /// everywhere else one).
    pub max_images: usize,
    /// Whether an ad may carry a business name, a logo and long headlines (Google's Demand Gen
    /// and Performance Max).
    pub brand: bool,
}

/// The calls to action every image platform's list is drawn from.
pub(crate) const BASIC_CALLS_TO_ACTION: &[&str] = &[
    "LEARN_MORE",
    "SIGN_UP",
    "SHOP_NOW",
    "CONTACT_US",
    "GET_QUOTE",
    "SUBSCRIBE",
    "APPLY_NOW",
    "BOOK_NOW",
    "DOWNLOAD",
];

/// The calls to action a Meta ad with a link takes (Meta's `call_to_action` types for a link
/// ad). A messages campaign's button is the app's own and is not chosen; an ad with no link has
/// none.
pub(crate) const META_CALLS_TO_ACTION: &[&str] = &[
    "LEARN_MORE",
    "SIGN_UP",
    "SHOP_NOW",
    "CONTACT_US",
    "GET_QUOTE",
    "SUBSCRIBE",
    "APPLY_NOW",
    "BOOK_NOW",
    "DOWNLOAD",
    "ORDER_NOW",
    "BUY_NOW",
    "GET_OFFER",
    "WATCH_MORE",
    "SEE_MENU",
    "CALL_NOW",
    "GET_DIRECTIONS",
    "DONATE_NOW",
    "LISTEN_NOW",
    "REQUEST_TIME",
    "INQUIRE_NOW",
    "BOOK_TRAVEL",
    "NO_BUTTON",
];

/// Meta's narrower placements, by Jeeta's name: the platform and Meta's own name of the place
/// (<https://developers.facebook.com/docs/marketing-api/audiences/reference/placement-targeting>,
/// read 2026-12-11).
pub const META_POSITIONS: &[(&str, &str, &str)] = &[
    ("facebook_feed", "facebook", "feed"),
    ("facebook_profile_feed", "facebook", "profile_feed"),
    ("facebook_marketplace", "facebook", "marketplace"),
    ("facebook_video_feeds", "facebook", "video_feeds"),
    ("facebook_right_column", "facebook", "right_hand_column"),
    ("facebook_story", "facebook", "story"),
    ("facebook_reels", "facebook", "facebook_reels"),
    (
        "facebook_reels_overlay",
        "facebook",
        "facebook_reels_overlay",
    ),
    ("facebook_instream_video", "facebook", "instream_video"),
    ("facebook_search", "facebook", "search"),
    ("facebook_notification", "facebook", "notification"),
    ("instagram_feed", "instagram", "stream"),
    ("instagram_profile_feed", "instagram", "profile_feed"),
    ("instagram_story", "instagram", "story"),
    ("instagram_reels", "instagram", "reels"),
    ("instagram_profile_reels", "instagram", "profile_reels"),
    ("instagram_explore", "instagram", "explore"),
    ("instagram_explore_home", "instagram", "explore_home"),
    ("instagram_search", "instagram", "ig_search"),
    ("messenger_story", "messenger", "story"),
    (
        "messenger_sponsored_messages",
        "messenger",
        "sponsored_messages",
    ),
    ("audience_network_classic", "audience_network", "classic"),
    (
        "audience_network_rewarded_video",
        "audience_network",
        "rewarded_video",
    ),
    ("threads_feed", "threads", "threads_stream"),
];

/// The platforms a Meta campaign may name.
pub const META_PLATFORMS: &[&str] = &[
    "facebook",
    "instagram",
    "messenger",
    "audience_network",
    "threads",
];

/// The platforms Google's Demand Gen ads may be placed on (its channel controls).
pub const GOOGLE_PLATFORMS: &[&str] = &[
    "youtube_in_stream",
    "youtube_in_feed",
    "youtube_shorts",
    "discover",
    "gmail",
    "display",
    "maps",
];

/// The apps a TikTok ad group may run in: TikTok itself, Pangle (TikTok's network of other apps)
/// and the Global App Bundle.
/// Where a LinkedIn campaign may run: the feed, and the LinkedIn Audience Network beside it.
pub const LINKEDIN_PLATFORMS: &[&str] = &["linkedin", "linkedin_audience_network"];

pub const TIKTOK_PLATFORMS: &[&str] = &["tiktok", "pangle", "global_app_bundle"];

/// Meta: an image, a video, a carousel of 2 to 10 cards, or a post or Reel the account already
/// published, under a Page's name (and its Instagram account's); for a website visit, a lead
/// form, a conversation, a website conversion, reach, video views or engagement; on any of
/// Meta's placements.
const META: PlatformRules = PlatformRules {
    platform: AdsPlatform::Meta,
    account_kind: "meta_ads",
    page_kind: Some("facebook_page"),
    instagram: true,
    image: true,
    image_types: &[],
    no_emoji: false,
    no_link: false,
    primary_text: Some(1000),
    headline: Some(100),
    description: Some(100),
    calls_to_action: META_CALLS_TO_ACTION,
    headlines: None,
    descriptions: None,
    keywords: None,
    lead_form: true,
    audience_age_and_gender: true,
    audience_places_and_interests: true,
    broad_audience: true,
    placements: true,
    min_run_hours: 24,
    max_run_days: 90,
    hard_budget_cap: true,
    watch_minutes: 60,
    formats: &[
        AdFormat::Image,
        AdFormat::Video,
        AdFormat::Carousel,
        AdFormat::ExistingPost,
    ],
    results: &[
        AdResult::LinkClick,
        AdResult::LeadForm,
        AdResult::Reach,
        AdResult::VideoViews,
        AdResult::PostEngagement,
        AdResult::Messages,
        AdResult::Conversions,
    ],
    video_types: &["video/mp4"],
    cards: (2, 10),
    positions: true,
    audience_more: true,
    bidding_and_schedule: true,
    platform_names: META_PLATFORMS,
    post_kinds: &["instagram", "facebook_page"],
    card_videos: true,
    card_links: true,
    video_by_bytes: false,
    card_headline: Some(100),
    video_thumbnail: true,
    one_format: false,
    preview: true,
    distinct_ads: false,
    max_images: 1,
    brand: false,
};

/// Google: three kinds of campaign (`campaign_type`), each with a total budget Google never
/// exceeds (<https://support.google.com/google-ads/answer/15137812>: search, Demand Gen and
/// Performance Max take one; a Display campaign does not, and Video campaigns cannot be made
/// through the API at all, <https://developers.google.com/google-ads/api/docs/video/overview>,
/// so YouTube is reached through Demand Gen's channels). Read 2026-12-11.
///
/// A **search** ad (B68): no image and no Page; three to 15 headlines of at most 30 characters
/// and two to four descriptions of at most 90
/// (<https://developers.google.com/google-ads/api/docs/responsive-search-ads/overview>,
/// <https://support.google.com/google-ads/answer/7684791>); the audience is the searches the
/// keywords match, in the plan's countries; a keyword is "at most 80 characters and 10 words"
/// (<https://developers.google.com/google-ads/api/reference/rpc/v26/KeywordInfo>). An ad has no
/// name at Google, so no two ads of a campaign may say the same (`distinct_ads`).
///
/// A **Demand Gen** ad (YouTube in-stream, in-feed and Shorts, Discover, Gmail, the Display
/// Network, Maps: <https://developers.google.com/google-ads/api/docs/demand-gen/create-campaign>)
/// is a brand ad: a business name of at most 25 characters and a 1:1 logo, then 1 to 20 images
/// of 1.91:1, 1:1 or 4:5 with 1 to 5 headlines and descriptions (a multi-asset ad), 2 to 10
/// carousel cards with a headline and a description, or a video (uploaded to YouTube through
/// Google Ads, `video_by_bytes`) with long headlines too. A **Performance Max** campaign
/// (conversions only) is one asset group per ad: 3 to 15 headlines, 1 to 5 long headlines, 2 to
/// 5 descriptions, the business name, the logo, at least one 1.91:1 and one 1:1 image, and an
/// optional video.
///
/// A campaign with a total budget runs 3 to 90 days
/// (<https://developers.google.com/google-ads/api/docs/campaigns/budgets/create-budgets>). The
/// adapter gives Google whole days in the account's time zone, which can span a day more than
/// the campaign runs: so the longest run here is 89 days, and the shortest, 72 hours, always
/// spans at least Google's three days.
const GOOGLE: PlatformRules = PlatformRules {
    platform: AdsPlatform::Google,
    account_kind: "google_ads",
    page_kind: None,
    instagram: false,
    image: true,
    image_types: &["image/jpeg", "image/png", "image/gif"],
    no_emoji: false,
    no_link: false,
    primary_text: None,
    // A carousel's own headline.
    headline: Some(40),
    // A carousel's own description.
    description: Some(90),
    calls_to_action: BASIC_CALLS_TO_ACTION,
    headlines: Some(TextList {
        min: 1,
        max: 15,
        chars: 30,
    }),
    descriptions: Some(TextList {
        min: 1,
        max: 5,
        chars: 90,
    }),
    keywords: Some(TextList {
        min: 1,
        max: 20,
        chars: 80,
    }),
    lead_form: false,
    audience_age_and_gender: false,
    audience_places_and_interests: false,
    broad_audience: false,
    placements: true,
    min_run_hours: 72,
    max_run_days: 89,
    hard_budget_cap: true,
    watch_minutes: 60,
    formats: &[AdFormat::Image, AdFormat::Video, AdFormat::Carousel],
    results: &[AdResult::LinkClick, AdResult::Conversions],
    video_types: &[
        "video/mp4",
        "video/quicktime",
        "video/mpeg",
        "video/x-msvideo",
        "video/webm",
    ],
    cards: (2, 10),
    positions: false,
    audience_more: false,
    bidding_and_schedule: false,
    platform_names: GOOGLE_PLATFORMS,
    post_kinds: &[],
    card_videos: false,
    card_links: false,
    video_by_bytes: true,
    card_headline: Some(40),
    video_thumbnail: false,
    one_format: false,
    preview: false,
    distinct_ads: true,
    max_images: 20,
    brand: true,
};

/// The calls to action a LinkedIn ad takes: those of Jeeta's list LinkedIn has a button for
/// (`GET_QUOTE` is its `VIEW_QUOTE`, `APPLY_NOW` its `APPLY`; it has none for "contact us" or
/// "book now").
pub(crate) const LINKEDIN_CALLS_TO_ACTION: &[&str] = &[
    "LEARN_MORE",
    "SIGN_UP",
    "SHOP_NOW",
    "GET_QUOTE",
    "SUBSCRIBE",
    "APPLY_NOW",
    "DOWNLOAD",
];

/// LinkedIn: sponsored content of the company page its ad account advertises for (so a plan
/// names no page): a single image, a single video (an MP4, its cover the video's own), a
/// carousel of 2 to 10 images each with a headline of at most 45 characters and its own link,
/// or a post the page already published, sponsored as it is. Every ad of a campaign is of one
/// format (LinkedIn's campaign has one). Introductory text at most 3,000 characters, headline at
/// most 200, an image a JPG, a PNG or a GIF (<https://www.linkedin.com/help/lms/answer/a426534>,
/// read 2026-11-11); the description shows only outside LinkedIn's own feed, so it is not taken.
/// The campaign brings website visits, reach (brand awareness: not a carousel), video views or
/// engagement (LinkedIn's campaign objectives table, read 2026-12-11), in the feed and, when the
/// plan names it, the LinkedIn Audience Network. The audience is the plan's countries: LinkedIn
/// forbids using its targeting to discriminate by age or gender, and this version does not
/// narrow by either. LinkedIn never spends more than a campaign's lifetime budget
/// (<https://www.linkedin.com/help/lms/answer/a422101>). It names its least lifetime budget,
/// which follows the length of the run, only when it refuses one: a budget that is too small is
/// learnt at the build, which then stops with LinkedIn's own words and nothing spent.
const LINKEDIN: PlatformRules = PlatformRules {
    platform: AdsPlatform::Linkedin,
    account_kind: "linkedin_ads",
    page_kind: None,
    instagram: false,
    image: true,
    image_types: &["image/jpeg", "image/png", "image/gif"],
    no_emoji: false,
    no_link: false,
    primary_text: Some(3000),
    headline: Some(200),
    description: None,
    calls_to_action: LINKEDIN_CALLS_TO_ACTION,
    headlines: None,
    descriptions: None,
    keywords: None,
    lead_form: false,
    audience_age_and_gender: false,
    audience_places_and_interests: false,
    broad_audience: false,
    placements: true,
    min_run_hours: 24,
    max_run_days: 90,
    hard_budget_cap: true,
    watch_minutes: 60,
    formats: &[
        AdFormat::Image,
        AdFormat::Video,
        AdFormat::Carousel,
        AdFormat::ExistingPost,
    ],
    results: &[
        AdResult::LinkClick,
        AdResult::Reach,
        AdResult::VideoViews,
        AdResult::PostEngagement,
    ],
    video_types: &["video/mp4"],
    cards: (2, 10),
    positions: false,
    audience_more: false,
    bidding_and_schedule: false,
    platform_names: LINKEDIN_PLATFORMS,
    post_kinds: &["linkedin_page"],
    card_videos: false,
    card_links: true,
    video_by_bytes: true,
    card_headline: Some(45),
    video_thumbnail: false,
    one_format: true,
    preview: false,
    distinct_ads: false,
    max_images: 1,
    brand: false,
};

/// TikTok: an image (a one-image carousel: a single image alone is not a format of TikTok's own
/// placement), a carousel of 2 to 35 images, a single video, or a post the linked TikTok account
/// already published run as a Spark Ad. The ad speaks as the TikTok account linked to its ad
/// account, so a plan names no account; the music a carousel needs is the first piece TikTok
/// recommends. One text of at most 100 characters without emoji, images that are JPGs or PNGs, a
/// video that is an MP4, a MOV, an MPEG or an AVI, and a call to action
/// (<https://business-api.tiktok.com/portal/docs?id=1739953377508354>,
/// <https://business-api.tiktok.com/portal/docs?id=1766217791987713>, read 2026-11-11); no
/// headline and no description. The campaign brings visits, reach, video views (6-second views)
/// or website conversions (a TikTok pixel's event); the audience is the plan's countries, ages
/// (TikTok's age groups that overlap the plan's range, 18 and over) and gender; the ad group runs
/// on TikTok itself unless the plan names Pangle or the Global App Bundle too (a video only:
/// images and Spark Ads show on TikTok alone). A bid or cost cap, hours of the week and a reach
/// campaign's frequency cap are TikTok's own. A lifetime budget is not exceeded (TikTok's help
/// page "About Budget", <https://ads.tiktok.com/help/article/budget>, read 2026-11-12: "it won't
/// exceed the total lifetime budget by the end of the campaign"), and TikTok's least budgets are
/// the ad account's own limits (`AdAccountLimits`).
const TIKTOK: PlatformRules = PlatformRules {
    platform: AdsPlatform::Tiktok,
    account_kind: "tiktok_ads",
    page_kind: None,
    instagram: false,
    image: true,
    image_types: &["image/jpeg", "image/png"],
    no_emoji: true,
    no_link: false,
    primary_text: Some(100),
    headline: None,
    description: None,
    calls_to_action: BASIC_CALLS_TO_ACTION,
    headlines: None,
    descriptions: None,
    keywords: None,
    lead_form: false,
    audience_age_and_gender: true,
    audience_places_and_interests: false,
    broad_audience: false,
    placements: true,
    min_run_hours: 24,
    max_run_days: 90,
    hard_budget_cap: true,
    watch_minutes: 60,
    formats: &[
        AdFormat::Image,
        AdFormat::Video,
        AdFormat::Carousel,
        AdFormat::ExistingPost,
    ],
    results: &[
        AdResult::LinkClick,
        AdResult::Reach,
        AdResult::VideoViews,
        AdResult::Conversions,
    ],
    video_types: &[
        "video/mp4",
        "video/quicktime",
        "video/mpeg",
        "video/x-msvideo",
    ],
    cards: (2, 35),
    positions: false,
    audience_more: false,
    bidding_and_schedule: true,
    platform_names: TIKTOK_PLATFORMS,
    post_kinds: &["tiktok"],
    card_videos: false,
    card_links: false,
    video_by_bytes: false,
    card_headline: None,
    video_thumbnail: true,
    one_format: false,
    preview: false,
    distinct_ads: false,
    max_images: 1,
    brand: false,
};

/// X: a promoted-only post of the ads account's own X user that carries a website card (design
/// §3.4) of one image, one video (an MP4, its cover the video's own) or a carousel of 2 to 6
/// images and videos; or a post the account already published, promoted as it is. The ad is a
/// text of at most 280 characters and a card title of at most 70 characters (required with
/// media) that leads to the website; a website card has no button, so there is no call to
/// action, and a plan names no account. The post's text carries no link of its own: X takes a
/// website card or a link in the post, not both. The image is a JPG or a PNG. The campaign brings
/// website clicks, reach, video views or engagement (a reach campaign counts its impressions: X
/// gives no reach of a day by promoted post); an ad with media leads to a website. The audience
/// is the plan's countries, on X itself. X's pages do not say that a campaign's total budget is
/// never exceeded: `hard_budget_cap` is false, and Jeeta reads a running X campaign every
/// fifteen minutes and pauses it itself when its budget is reached (B67). All read 2026-11-11
/// from X's Ads API documentation.
const X: PlatformRules = PlatformRules {
    platform: AdsPlatform::X,
    account_kind: "x_ads",
    page_kind: None,
    instagram: false,
    image: true,
    image_types: &["image/jpeg", "image/png"],
    no_emoji: false,
    no_link: true,
    primary_text: Some(280),
    headline: Some(70),
    description: None,
    calls_to_action: &[],
    headlines: None,
    descriptions: None,
    keywords: None,
    lead_form: false,
    audience_age_and_gender: false,
    audience_places_and_interests: false,
    broad_audience: false,
    placements: false,
    min_run_hours: 24,
    max_run_days: 90,
    hard_budget_cap: false,
    watch_minutes: 15,
    formats: &[
        AdFormat::Image,
        AdFormat::Video,
        AdFormat::Carousel,
        AdFormat::ExistingPost,
    ],
    results: &[
        AdResult::LinkClick,
        AdResult::Reach,
        AdResult::VideoViews,
        AdResult::PostEngagement,
    ],
    video_types: &["video/mp4"],
    cards: (2, 6),
    positions: false,
    audience_more: false,
    bidding_and_schedule: false,
    platform_names: &[],
    post_kinds: &["x"],
    card_videos: true,
    card_links: false,
    video_by_bytes: true,
    card_headline: None,
    video_thumbnail: false,
    one_format: false,
    preview: false,
    distinct_ads: false,
    max_images: 1,
    brand: false,
};

/// Whether `text` carries a link written out: an `http://` or `https://` address, or a word
/// that begins with `www.`.
pub(crate) fn has_link(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("http://")
        || lower.contains("https://")
        || lower.split_whitespace().any(|word| {
            word.trim_start_matches(|c: char| !c.is_alphanumeric())
                .starts_with("www.")
        })
}

/// Whether `text` carries an emoji: a character of the pictograph blocks, a variation selector
/// that turns a symbol into one, or the joiner emoji sequences are built with.
pub(crate) fn has_emoji(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(u32::from(c),
            0x1F000..=0x1FAFF      // pictographs, emoticons, transport, flags, supplemental
            | 0x2600..=0x27BF      // miscellaneous symbols and dingbats
            | 0x2B00..=0x2BFF      // stars and arrows used as emoji
            | 0x2300..=0x23FF      // technical symbols used as emoji (watch, hourglass)
            | 0xFE0F               // the emoji variation selector
            | 0x200D               // the zero width joiner
            | 0xE0020..=0xE007F) // tag characters (flag sequences)
    })
}

/// The most words a keyword carries.
pub(crate) const MAX_KEYWORD_WORDS: usize = 10;

/// The row of `platform`.
pub fn rules(platform: AdsPlatform) -> &'static PlatformRules {
    match platform {
        AdsPlatform::Meta => &META,
        AdsPlatform::Google => &GOOGLE,
        AdsPlatform::Linkedin => &LINKEDIN,
        AdsPlatform::Tiktok => &TIKTOK,
        AdsPlatform::X => &X,
    }
}

/// The row of the platform whose ad accounts are of capability kind `kind_key`, if one is.
pub fn rules_of_kind(kind_key: &str) -> Option<&'static PlatformRules> {
    AdsPlatform::of_kind(kind_key).map(rules)
}

/// Every platform's row, in the order of [`AdsPlatform::all`].
pub fn all_rules() -> Vec<&'static PlatformRules> {
    AdsPlatform::all().iter().map(|p| rules(*p)).collect()
}

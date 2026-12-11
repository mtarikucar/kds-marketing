//! LinkedIn's other ad formats and campaign goals, against the in-process mock: a single video
//! (sent as its bytes), a carousel of images with their own links, a company page's published
//! post sponsored as it is, an ad without a link, and the campaign of a reach, video views or
//! engagement goal with its format and the Audience Network. Every value is synthetic; nothing
//! here has been run against LinkedIn.

mod support;

use jt_app::ports::ads::AdFormat;
use jt_app::ports::connectors::{
    AdAudience, AdCampaignWriter, AdObjective, AdPlacements, AdPlatform, AdSetGoal, AdSetOptions,
    AdSetSpec, AdSpec, CallToAction, CreativeAction, CreativeCard, CreativeFormat, CreativeSpec,
};
use jt_connector::{ConnectorError, Credential};
use jt_linkedin::{AD_SCOPES, MEMBER_SCOPES};
use serde_json::{Value, json};
use support::*;
use time::{Date, Duration, Month, OffsetDateTime};

const ACCOUNT: &str = "512000001";
const GROUP: &str = "li:512000001:group:900001";
const CAMPAIGN: &str = "li:512000001:campaign:700001";
const AD_ACCOUNT: &str = "/api/rest/adAccounts/512000001";
const CAMPAIGNS: &str = "/api/rest/adAccounts/512000001/adCampaigns";
const CREATIVES: &str = "/api/rest/adAccounts/512000001/creatives";
const TARGETING: &str = "/api/rest/adTargetingEntities";
const ANALYTICS: &str = "/api/rest/adAnalytics";
const NAME: &str = "jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da";

fn cred() -> Credential {
    Credential::OAuth {
        access_token: ACCESS_TOKEN.into(),
        refresh_token: None,
        expires_at: Some(OffsetDateTime::now_utc() + Duration::days(60)),
        scopes: MEMBER_SCOPES
            .iter()
            .chain(AD_SCOPES)
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

fn public() -> Value {
    json!({"provider": "linkedin", "kind_key": "linkedin_ads", "external_id": ACCOUNT})
}

fn usable_account() -> Value {
    json!({"id": 512000001, "name": "Jeeta Test Reklam", "currency": "USD", "status": "ACTIVE",
           "type": "BUSINESS", "reference": "urn:li:organization:90000001", "test": false,
           "servingStatuses": ["RUNNABLE"]})
}

fn reason(e: &ConnectorError) -> String {
    e.reason().unwrap_or_default().to_owned()
}

fn creative(format: CreativeFormat) -> CreativeSpec {
    CreativeSpec {
        brand: Default::default(),
        format,
        name: format!("{NAME}:creative:0:0"),
        identity_id: None,
        instagram_user_id: None,
        image: None,
        primary_text: "Yeni sezon".into(),
        headline: String::new(),
        description: None,
        headlines: vec![],
        descriptions: vec![],
        call_to_action: Some(CallToAction::LearnMore),
        action: CreativeAction::Link {
            url: "https://jeeta.test/kayit".parse().unwrap(),
        },
    }
}

fn ad(creative: CreativeSpec) -> AdSpec {
    AdSpec {
        name: format!("{NAME}:ad:0:0"),
        adset_id: CAMPAIGN.into(),
        creative_id: "inline".into(),
        creative,
    }
}

/// What the ad step sent to the creatives: its query and its body.
struct Sent {
    query: String,
    body: Value,
}

async fn made(r: &Rig, spec: &AdSpec) -> Sent {
    r.li.create_creative(&cred(), &public(), &spec.creative)
        .await
        .unwrap();
    r.li.create_ad(&cred(), &public(), spec).await.unwrap();
    let sent = r.mock.request("POST", CREATIVES);
    Sent {
        query: sent.raw_query.clone(),
        body: sent.json(),
    }
}

fn script_ad(r: &Rig) {
    r.mock.on("GET", AD_ACCOUNT, ok(usable_account()));
    r.mock.on("GET", CREATIVES, ok(json!({"elements": []})));
    r.mock.on(
        "POST",
        CREATIVES,
        created("urn:li:sponsoredCreative:120001"),
    );
}

#[tokio::test]
async fn a_video_goes_up_as_the_page_and_its_ad_carries_it() {
    let r = rig().await;
    r.mock.on("GET", AD_ACCOUNT, ok(usable_account()));
    r.mock.on("POST", VIDEOS, r.mock.answer("video_init"));
    r.mock.on("POST", VIDEOS, raw(200, ""));
    r.mock.on(
        "PUT",
        VIDEO_PART_0,
        raw(200, "").with_header("etag", "\"etag-part-0\""),
    );
    r.mock.on(
        "PUT",
        VIDEO_PART_1,
        raw(200, "").with_header("etag", "\"etag-part-1\""),
    );
    let bytes = vec![7u8; VIDEO_BYTES];
    let urn =
        r.li.upload_video_file(&cred(), &public(), &bytes, "jeeta-1-0-0")
            .await
            .unwrap();
    assert_eq!(urn, VIDEO);
    let init = &r.mock.requests("POST", VIDEOS)[0];
    assert_eq!(
        init.json()["initializeUploadRequest"]["owner"],
        "urn:li:organization:90000001"
    );
    // Too small a video is refused before anything is sent.
    let r = rig().await;
    let e =
        r.li.upload_video_file(&cred(), &public(), &[0u8; 10], "x")
            .await
            .unwrap_err();
    assert_eq!(reason(&e), "a LinkedIn ad video is 75 KB to 500 MB");
    assert!(r.mock.recorded().is_empty());

    let r = rig().await;
    script_ad(&r);
    let mut spec = creative(CreativeFormat::Video {
        video: VIDEO.into(),
        thumbnail: None,
    });
    spec.headline = "İzle".into();
    let sent = made(&r, &ad(spec)).await;
    assert_eq!(sent.query, "action=createInline");
    let post = &sent.body["creative"]["inlineContent"]["post"];
    assert_eq!(
        post["content"],
        json!({"media": {"id": VIDEO, "title": "İzle"}})
    );
    assert_eq!(post["contentCallToActionLabel"], "LEARN_MORE");
}

#[tokio::test]
async fn a_carousel_has_its_cards_links_and_a_published_post_is_sponsored_as_it_is() {
    let r = rig().await;
    script_ad(&r);
    let card = |image: &str, title: &str, url: Option<&str>| CreativeCard {
        image: Some(image.into()),
        video: None,
        headline: title.into(),
        description: None,
        url: url.map(|u| u.parse().unwrap()),
    };
    let spec = creative(CreativeFormat::Carousel {
        cards: vec![
            card(IMAGE_1, "Bir", None),
            card(IMAGE_2, "İki", Some("https://jeeta.test/iki")),
        ],
    });
    let sent = made(&r, &ad(spec)).await;
    let post = &sent.body["creative"]["inlineContent"]["post"];
    assert_eq!(
        post["content"],
        json!({"carousel": {"cards": [
            {"media": {"id": IMAGE_1, "title": "Bir"}, "landingPage": "https://jeeta.test/kayit"},
            {"media": {"id": IMAGE_2, "title": "İki"}, "landingPage": "https://jeeta.test/iki"},
        ]}})
    );
    assert_eq!(post["contentLandingPage"], "https://jeeta.test/kayit");

    let r = rig().await;
    script_ad(&r);
    let spec = creative(CreativeFormat::ExistingPost {
        instagram_media_id: None,
        page_post_id: None,
        post_id: Some("urn:li:ugcPost:7100000000000000001".into()),
        source_video: None,
    });
    let sent = made(&r, &ad(spec)).await;
    assert_eq!(sent.query, "");
    assert_eq!(
        sent.body,
        json!({"content": {"reference": "urn:li:ugcPost:7100000000000000001"},
            "campaign": "urn:li:sponsoredCampaign:700001", "intendedStatus": "DRAFT",
            "name": format!("{NAME}:ad:0:0")})
    );
}

#[tokio::test]
async fn an_ad_without_a_link_has_no_button_and_what_linkedin_cannot_show_is_refused() {
    let r = rig().await;
    script_ad(&r);
    let mut spec = creative(CreativeFormat::Video {
        video: VIDEO.into(),
        thumbnail: None,
    });
    spec.action = CreativeAction::None;
    spec.call_to_action = None;
    let sent = made(&r, &ad(spec)).await;
    let post = &sent.body["creative"]["inlineContent"]["post"];
    assert!(post.get("contentLandingPage").is_none());
    assert!(post.get("contentCallToActionLabel").is_none());

    let r = rig().await;
    let card = |title: &str| CreativeCard {
        image: Some(IMAGE_1.into()),
        video: None,
        headline: title.into(),
        description: None,
        url: None,
    };
    let mut buttonless = creative(CreativeFormat::Video {
        video: VIDEO.into(),
        thumbnail: None,
    });
    buttonless.action = CreativeAction::None;
    let mut no_link_carousel = creative(CreativeFormat::Carousel {
        cards: vec![card("a"), card("b")],
    });
    no_link_carousel.action = CreativeAction::None;
    no_link_carousel.call_to_action = None;
    for (spec, expected) in [
        (
            creative(CreativeFormat::Carousel {
                cards: vec![card("a"), card(&"x".repeat(46))],
            }),
            "a LinkedIn carousel card's headline is 1 to 45 characters",
        ),
        (
            creative(CreativeFormat::Carousel {
                cards: vec![card("a")],
            }),
            "a LinkedIn carousel has 2 to 10 cards",
        ),
        (no_link_carousel, "a LinkedIn carousel leads to a website"),
        (
            buttonless,
            "a LinkedIn ad without a link has no call to action",
        ),
        (
            creative(CreativeFormat::Video {
                video: VIDEO.into(),
                thumbnail: Some(IMAGE_1.into()),
            }),
            "a LinkedIn video ad's cover is the video's own",
        ),
        (
            creative(CreativeFormat::ExistingPost {
                instagram_media_id: None,
                page_post_id: None,
                post_id: Some("1789_2".into()),
                source_video: None,
            }),
            "not a LinkedIn post's URN",
        ),
    ] {
        let e =
            r.li.create_creative(&cred(), &public(), &spec)
                .await
                .unwrap_err();
        assert_eq!(reason(&e), expected);
    }
    assert!(r.mock.recorded().is_empty());
}

fn adset(goal: AdSetGoal, format: AdFormat) -> AdSetSpec {
    AdSetSpec {
        options: AdSetOptions {
            kind: Default::default(),
            ad_format: Some(format),
            ..Default::default()
        },
        name: format!("{NAME}:adset"),
        campaign_id: GROUP.into(),
        goal,
        audience: AdAudience {
            more: Default::default(),
            countries: vec!["TR".into()],
            regions: vec![],
            cities: vec![],
            age_min: 18,
            age_max: 65,
            genders: vec![],
            interests: vec![],
            broad: false,
        },
        placements: AdPlacements::Automatic,
        start_at: OffsetDateTime::now_utc() + Duration::days(2),
        end_at: OffsetDateTime::now_utc() + Duration::days(9),
        budget_minor: 50_000,
        keywords: vec![],
    }
}

fn script_campaign(r: &Rig) {
    r.mock.on("GET", AD_ACCOUNT, ok(usable_account()));
    r.mock.on(
        "GET",
        TARGETING,
        ok(json!({"elements": [{"urn": "urn:li:geo:102105699", "name": "Türkiye"}]})),
    );
    r.mock.on(
        "POST",
        CAMPAIGNS,
        created("urn:li:sponsoredCampaign:700001"),
    );
}

#[tokio::test]
async fn each_goal_has_its_objective_optimization_cost_and_format() {
    for (goal, format, expected) in [
        (
            AdSetGoal::Reach,
            AdFormat::Image,
            json!(["BRAND_AWARENESS", "MAX_REACH", "CPM", "STANDARD_UPDATE"]),
        ),
        (
            AdSetGoal::ThruPlay,
            AdFormat::Video,
            json!(["VIDEO_VIEW", "MAX_VIDEO_VIEW", "CPV", "SINGLE_VIDEO"]),
        ),
        (
            AdSetGoal::PostEngagement,
            AdFormat::Carousel,
            json!(["ENGAGEMENT", "MAX_CLICK", "CPM", "CAROUSEL"]),
        ),
        (
            AdSetGoal::LinkClicks,
            AdFormat::ExistingPost,
            json!(["WEBSITE_VISIT", "MAX_CLICK", "CPM", null]),
        ),
    ] {
        let r = rig().await;
        script_campaign(&r);
        r.li.create_adset(&cred(), &public(), &adset(goal, format))
            .await
            .unwrap();
        let body = r.mock.request("POST", CAMPAIGNS).json();
        assert_eq!(
            json!([
                body["objectiveType"],
                body["optimizationTargetType"],
                body["costType"],
                body["format"]
            ]),
            expected
        );
        assert_eq!(body["offsiteDeliveryEnabled"], false);
    }

    // The Audience Network beside the feed.
    let r = rig().await;
    script_campaign(&r);
    let mut spec = adset(AdSetGoal::LinkClicks, AdFormat::Image);
    spec.placements = AdPlacements::Platforms(vec![
        AdPlatform::Linkedin,
        AdPlatform::LinkedinAudienceNetwork,
    ]);
    r.li.create_adset(&cred(), &public(), &spec).await.unwrap();
    assert_eq!(
        r.mock.request("POST", CAMPAIGNS).json()["offsiteDeliveryEnabled"],
        true
    );

    // What LinkedIn does not run is refused before anything is sent.
    let r = rig().await;
    for (spec, expected) in [
        (
            adset(AdSetGoal::Reach, AdFormat::Carousel),
            "LinkedIn optimizes a carousel for impressions, not reach",
        ),
        (
            adset(AdSetGoal::ThruPlay, AdFormat::Image),
            "a LinkedIn video views campaign shows videos",
        ),
    ] {
        let e =
            r.li.create_adset(&cred(), &public(), &spec)
                .await
                .unwrap_err();
        assert_eq!(reason(&e), expected);
    }
    assert!(r.mock.recorded().is_empty());
}

#[tokio::test]
async fn the_days_count_the_campaigns_own_result() {
    for (objective, expected) in [
        (AdObjective::Reach, 700),
        (AdObjective::VideoViews, 300),
        (AdObjective::PostEngagement, 40),
    ] {
        let r = rig().await;
        r.mock.on("GET", AD_ACCOUNT, ok(usable_account()));
        r.mock.on(
            "GET",
            CAMPAIGNS,
            ok(json!({"elements": [{"id": 700001, "campaignGroup":
                "urn:li:sponsoredCampaignGroup:900001"}]})),
        );
        r.mock.on(
            "GET",
            ANALYTICS,
            ok(json!({"elements": [{
                "pivotValues": ["urn:li:sponsoredCreative:120001"],
                "dateRange": {"start": {"year": 2026, "month": 11, "day": 12},
                    "end": {"year": 2026, "month": 11, "day": 12}},
                "impressions": 900, "clicks": 9, "landingPageClicks": 8,
                "costInLocalCurrency": "1.5", "approximateMemberReach": 700,
                "videoViews": 300, "totalEngagements": 40}]})),
        );
        let day = Date::from_calendar_date(2026, Month::November, 12).unwrap();
        let days =
            r.li.ad_days(&cred(), &public(), GROUP, objective, day, day)
                .await
                .unwrap();
        assert_eq!(days[0].results, Some(expected), "{objective:?}");
    }
}

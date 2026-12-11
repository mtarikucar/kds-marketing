//! Google's brand campaigns against the in-process mock: Demand Gen (image, carousel and
//! YouTube video ads on YouTube, Discover, Gmail, Display and Maps) and Performance Max (an
//! asset group of texts, images and a logo), with their uploads and their reads.

mod support;

use jt_app::ports::connectors::{
    AdAudience, AdCampaignWriter, AdObjective, AdPlacements, AdPlatform, AdSetGoal, AdSetOptions,
    AdSetSpec, AdSpec, CallToAction, CampaignKind, CampaignSpec, CreativeAction, CreativeBrand,
    CreativeCard, CreativeFormat, CreativeSpec, PixelEvent, ProviderAdStatus,
};
use jt_connector::ConnectorError;
use jt_google::INLINE;
use serde_json::{Value, json};
use support::*;
use time::macros::{date, datetime};
use url::Url;

const LOGO: &str = "customers/1234567890/assets/900";
const WIDE: &str = "customers/1234567890/assets/901";
const SQUARE: &str = "customers/1234567890/assets/902";
const TALL: &str = "customers/1234567890/assets/903";
const UPLOAD: &str = "customers/1234567890/youTubeVideoUploads/55";
const GROUP: &str = "customers/1234567890/assetGroups/444";
const DG_AD: &str = "customers/1234567890/adGroupAds/222~334";
const UPLOAD_START: &str =
    "/api/resumable/upload/v26/customers/1234567890/youTubeVideoUploads:create";

fn kind_of<T: std::fmt::Debug>(r: Result<T, ConnectorError>) -> &'static str {
    r.expect_err("an error").kind()
}

fn mutated(results: &[(&str, &str)]) -> Value {
    json!({"mutateOperationResponses": results.iter()
        .map(|(key, name)| json!({*key: {"resourceName": name}}))
        .collect::<Vec<_>>()})
}

fn rows(results: Vec<Value>) -> Value {
    json!({ "results": results })
}

fn campaign(kind: CampaignKind, objective: AdObjective) -> CampaignSpec {
    CampaignSpec {
        kind,
        bid_strategy: Default::default(),
        name: "jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:campaign".into(),
        objective,
        lifetime_budget_minor: 50_000,
        start_at: datetime!(2026-11-11 22:30 UTC),
        end_at: datetime!(2026-11-18 22:30 UTC),
    }
}

fn adset(kind: CampaignKind, placements: AdPlacements) -> AdSetSpec {
    AdSetSpec {
        options: AdSetOptions {
            kind,
            ..Default::default()
        },
        name: "jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:adset".into(),
        campaign_id: CAMPAIGN.into(),
        goal: AdSetGoal::LinkClicks,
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
        placements,
        start_at: datetime!(2026-11-11 22:30 UTC),
        end_at: datetime!(2026-11-18 22:30 UTC),
        budget_minor: 50_000,
        keywords: vec![],
    }
}

fn creative(format: CreativeFormat) -> CreativeSpec {
    CreativeSpec {
        brand: CreativeBrand {
            business_name: Some(" Figurunica ".into()),
            logo: Some(LOGO.into()),
            images: vec![SQUARE.into()],
            long_headlines: vec!["Kendi figürün, elde boyanmış".into()],
        },
        format,
        name: "jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:creative:0:0".into(),
        identity_id: None,
        instagram_user_id: None,
        image: Some(WIDE.into()),
        primary_text: String::new(),
        headline: "Kendi figürün".into(),
        description: Some("Fotoğraftan elde boyanmış figür.".into()),
        headlines: vec![
            "Kendi figürün".into(),
            "Elde boyanmış".into(),
            "Hediye".into(),
        ],
        descriptions: vec!["Fotoğraftan figür.".into(), "Türkiye'ye kargo.".into()],
        call_to_action: Some(CallToAction::ShopNow),
        action: CreativeAction::Link {
            url: Url::parse("https://figurunica.example/").unwrap(),
        },
    }
}

fn ad(adset_id: &str, format: CreativeFormat) -> AdSpec {
    AdSpec {
        name: "jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:ad:0:0".into(),
        adset_id: adset_id.into(),
        creative_id: INLINE.into(),
        creative: creative(format),
    }
}

fn sized(asset: &str, w: i64, h: i64) -> Value {
    json!({"asset":{"resourceName":asset,
        "imageAsset":{"fullSize":{"widthPixels":w.to_string(),"heightPixels":h.to_string()}}}})
}

fn geo(r: &Rig) {
    r.mock.on_search(
        "FROM geo_target_constant",
        ok(rows(vec![json!({"geoTargetConstant":
            {"resourceName":"geoTargetConstants/2792","countryCode":"TR"}})])),
    );
}

#[tokio::test]
async fn demand_gen_and_performance_max_campaigns_bid_by_their_result() {
    for (kind, objective, channel, bidding) in [
        (
            CampaignKind::DemandGen,
            AdObjective::Traffic,
            "DEMAND_GEN",
            "targetSpend",
        ),
        (
            CampaignKind::DemandGen,
            AdObjective::Sales(PixelEvent::Purchase),
            "DEMAND_GEN",
            "maximizeConversions",
        ),
        (
            CampaignKind::PerformanceMax,
            AdObjective::Sales(PixelEvent::Purchase),
            "PERFORMANCE_MAX",
            "maximizeConversions",
        ),
    ] {
        let r = rig().await;
        r.mock
            .on_search("FROM customer", ok(customer(CUSTOMER, "ENABLED", false)));
        r.mock.on(
            "POST",
            MUTATE,
            ok(mutated(&[
                (
                    "campaignBudgetResult",
                    "customers/1234567890/campaignBudgets/77",
                ),
                ("campaignResult", CAMPAIGN),
            ])),
        );
        let made = r
            .google
            .create_campaign(&cred(), &public(), &campaign(kind, objective))
            .await
            .unwrap();
        assert_eq!(made, CAMPAIGN);
        let sent = r.mock.request("POST", MUTATE).json();
        let ops = &sent["mutateOperations"];
        assert_eq!(
            ops[0]["campaignBudgetOperation"]["create"]["period"],
            "CUSTOM_PERIOD"
        );
        let made = &ops[1]["campaignOperation"]["create"];
        assert_eq!(made["advertisingChannelType"], channel);
        assert_eq!(made["status"], "PAUSED");
        assert_eq!(made[bidding], json!({}), "{channel} bids by {bidding}");
        assert!(made.get("networkSettings").is_none(), "no search networks");
        assert_eq!(
            made.get("brandGuidelinesEnabled").is_some(),
            kind == CampaignKind::PerformanceMax
        );
    }
    // Performance Max brings conversions, nothing else; nothing is sent for it.
    let r = rig().await;
    let visits = campaign(CampaignKind::PerformanceMax, AdObjective::Traffic);
    assert_eq!(
        kind_of(r.google.create_campaign(&cred(), &public(), &visits).await),
        "permanent"
    );
    assert!(r.mock.lines().is_empty());
}

#[tokio::test]
async fn a_demand_gen_ad_group_picks_its_channels_and_holds_its_countries() {
    let r = rig().await;
    geo(&r);
    r.mock
        .on("POST", MUTATE, ok(mutated(&[("adGroupResult", AD_GROUP)])));
    let spec = adset(
        CampaignKind::DemandGen,
        AdPlacements::Platforms(vec![AdPlatform::YoutubeShorts, AdPlatform::Gmail]),
    );
    let made = r
        .google
        .create_adset(&cred(), &public(), &spec)
        .await
        .unwrap();
    assert_eq!(made, AD_GROUP);
    assert_eq!(
        r.mock.request("POST", MUTATE).json(),
        json!({"mutateOperations":[
            {"adGroupOperation":{"create":{
                "resourceName":"customers/1234567890/adGroups/-1",
                "name":"jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:adset",
                "campaign":CAMPAIGN,"status":"PAUSED",
                "demandGenAdGroupSettings":{"channelControls":{"selectedChannels":{
                    "youtubeInStream":false,"youtubeInFeed":false,"youtubeShorts":true,
                    "discover":false,"gmail":true,"display":false,"maps":false}}}}}},
            {"adGroupCriterionOperation":{"create":{
                "adGroup":"customers/1234567890/adGroups/-1",
                "location":{"geoTargetConstant":"geoTargetConstants/2792"}}}}
        ]})
    );
    // Automatic placements: every channel, so no channel controls are sent.
    let r = rig().await;
    geo(&r);
    r.mock
        .on("POST", MUTATE, ok(mutated(&[("adGroupResult", AD_GROUP)])));
    let spec = adset(CampaignKind::DemandGen, AdPlacements::Automatic);
    r.google
        .create_adset(&cred(), &public(), &spec)
        .await
        .unwrap();
    let sent = r.mock.request("POST", MUTATE).json();
    assert!(
        sent["mutateOperations"][0]["adGroupOperation"]["create"]
            .get("demandGenAdGroupSettings")
            .is_none()
    );
}

#[tokio::test]
async fn performance_max_targets_on_the_campaign_and_adds_only_missing_countries() {
    let r = rig().await;
    geo(&r);
    r.mock
        .on_search("FROM campaign_criterion", ok(rows(vec![])));
    r.mock.on("POST", MUTATE, ok(mutated(&[])));
    let spec = adset(CampaignKind::PerformanceMax, AdPlacements::Automatic);
    let made = r
        .google
        .create_adset(&cred(), &public(), &spec)
        .await
        .unwrap();
    assert_eq!(made, CAMPAIGN, "the campaign stands for its ad set");
    assert_eq!(
        r.mock.request("POST", MUTATE).json(),
        json!({"mutateOperations":[{"campaignCriterionOperation":{"create":{
            "campaign":CAMPAIGN,"location":{"geoTargetConstant":"geoTargetConstants/2792"}}}}]})
    );
    // Run again after a lost answer: the country is there, nothing is sent.
    let r = rig().await;
    geo(&r);
    r.mock.on_search(
        "FROM campaign_criterion",
        ok(rows(vec![json!({"campaignCriterion":{"location":
            {"geoTargetConstant":"geoTargetConstants/2792"}}})])),
    );
    r.google
        .create_adset(&cred(), &public(), &spec)
        .await
        .unwrap();
    assert!(r.mock.requests("POST", MUTATE).is_empty());
    // Performance Max places its own ads.
    let r = rig().await;
    let chosen = adset(
        CampaignKind::PerformanceMax,
        AdPlacements::Platforms(vec![AdPlatform::Gmail]),
    );
    geo(&r);
    assert_eq!(
        kind_of(r.google.create_adset(&cred(), &public(), &chosen).await),
        "permanent"
    );
    assert!(r.mock.requests("POST", MUTATE).is_empty());
}

#[tokio::test]
async fn an_image_is_an_asset_and_a_video_goes_to_youtube_unlisted() {
    let r = rig().await;
    r.mock
        .on("POST", MUTATE, ok(mutated(&[("assetResult", WIDE)])));
    let png = [
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..],
        b"rest",
    ]
    .concat();
    let made = r
        .google
        .upload_image(&cred(), &public(), &png, "jeeta:x:image:0")
        .await
        .unwrap();
    assert_eq!(made, WIDE);
    let sent = r.mock.request("POST", MUTATE).json();
    let asset = &sent["mutateOperations"][0]["assetOperation"]["create"];
    assert_eq!(asset["type"], "IMAGE");
    assert_eq!(asset["name"], "jeeta:x:image:0");
    assert!(
        asset["imageAsset"]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBORw0K")
    );
    // Not a picture: refused before anything is sent.
    let r = rig().await;
    assert_eq!(
        kind_of(
            r.google
                .upload_image(&cred(), &public(), b"text", "x")
                .await
        ),
        "permanent"
    );
    assert!(r.mock.lines().is_empty());

    // A video: a resumable upload session, then its bytes at the address Google gives.
    let r = rig().await;
    let session = format!("http://{}/api/resumable/session-1", r.mock.addr);
    r.mock.on(
        "POST",
        UPLOAD_START,
        ok(json!({})).with_header("x-goog-upload-url", &session),
    );
    r.mock.on(
        "PUT",
        "/api/resumable/session-1",
        ok(json!({ "resourceName": UPLOAD })),
    );
    let made = r
        .google
        .upload_video_file(&cred(), &public(), b"video-bytes", "Figür <tanıtım>")
        .await
        .unwrap();
    assert_eq!(made, UPLOAD);
    let start = r.mock.request("POST", UPLOAD_START);
    assert_eq!(start.header("x-goog-upload-protocol"), Some("resumable"));
    assert_eq!(start.header("x-goog-upload-command"), Some("start"));
    assert_eq!(
        start.header("x-goog-upload-header-content-length"),
        Some("11")
    );
    assert_eq!(
        start.json(),
        json!({"customerId":CUSTOMER,"youTubeVideoUpload":
            {"videoTitle":"Figür tanıtım","videoPrivacy":"UNLISTED"}})
    );
    let put = r.mock.request("PUT", "/api/resumable/session-1");
    assert_eq!(
        put.header("x-goog-upload-command"),
        Some("upload, finalize")
    );
    assert_eq!(put.header("x-goog-upload-offset"), Some("0"));
    assert_eq!(put.body(), "video-bytes");
    assert_eq!(put.bearer(), Some(ACCESS_TOKEN));

    // An upload address on another host is never sent the bytes.
    let r = rig().await;
    r.mock.on(
        "POST",
        UPLOAD_START,
        ok(json!({})).with_header("x-goog-upload-url", "https://elsewhere.example/up"),
    );
    let e = r
        .google
        .upload_video_file(&cred(), &public(), b"video-bytes", "v")
        .await;
    assert_eq!(kind_of(e), "unknown");
    assert_eq!(r.mock.lines().len(), 1);
}

#[tokio::test]
async fn a_demand_gen_image_ad_sorts_its_images_by_shape() {
    let r = rig().await;
    // The creative step checks the brand parts and sends nothing.
    assert_eq!(
        r.google
            .create_creative(&cred(), &public(), &creative(CreativeFormat::Image))
            .await
            .unwrap(),
        INLINE
    );
    let mut nameless = creative(CreativeFormat::Image);
    nameless.brand.business_name = Some("x".repeat(26));
    assert_eq!(
        kind_of(
            r.google
                .create_creative(&cred(), &public(), &nameless)
                .await
        ),
        "permanent"
    );
    assert!(r.mock.lines().is_empty());

    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM asset WHERE",
        ok(rows(vec![
            sized(WIDE, 1200, 628),
            sized(SQUARE, 1200, 1200),
        ])),
    );
    r.mock
        .on("POST", MUTATE, ok(mutated(&[("adGroupAdResult", DG_AD)])));
    let made = r
        .google
        .create_ad(&cred(), &public(), &ad(AD_GROUP, CreativeFormat::Image))
        .await
        .unwrap();
    assert_eq!(made, DG_AD);
    assert_eq!(
        r.mock.request("POST", MUTATE).json(),
        json!({"mutateOperations":[{"adGroupAdOperation":{"create":{
            "adGroup":AD_GROUP,"status":"PAUSED",
            "ad":{"name":"jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:ad:0:0",
                "finalUrls":["https://figurunica.example/"],
                "demandGenMultiAssetAd":{
                    "businessName":"Figurunica",
                    "marketingImages":[{"asset":WIDE}],
                    "squareMarketingImages":[{"asset":SQUARE}],
                    "portraitMarketingImages":[],
                    "tallPortraitMarketingImages":[],
                    "logoImages":[{"asset":LOGO}],
                    "headlines":[{"text":"Kendi figürün"},{"text":"Elde boyanmış"},
                        {"text":"Hediye"}],
                    "descriptions":[{"text":"Fotoğraftan figür."},
                        {"text":"Türkiye'ye kargo."}],
                    "callToActionText":"Shop now"}}}}}]})
    );
    // An image of no shape Google shows is refused by name, before the ad is sent.
    let r = rig().await;
    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM asset WHERE",
        ok(rows(vec![
            sized(WIDE, 1200, 900),
            sized(SQUARE, 1200, 1200),
        ])),
    );
    let e = r
        .google
        .create_ad(&cred(), &public(), &ad(AD_GROUP, CreativeFormat::Image))
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(e.reason().unwrap().contains("1200x900"));
    assert!(r.mock.requests("POST", MUTATE).is_empty());
    // An ad made before a lost answer is found by its name: no second one.
    let r = rig().await;
    r.mock.on_search(
        "FROM ad_group_ad",
        ok(rows(vec![json!({"adGroupAd":{"resourceName":DG_AD}})])),
    );
    let adopted = r
        .google
        .create_ad(&cred(), &public(), &ad(AD_GROUP, CreativeFormat::Image))
        .await
        .unwrap();
    assert_eq!(adopted, DG_AD);
    assert!(r.mock.requests("POST", MUTATE).is_empty());
}

#[tokio::test]
async fn a_carousel_makes_its_cards_and_a_video_ad_waits_for_youtube() {
    let r = rig().await;
    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM asset WHERE",
        ok(rows(vec![
            sized(SQUARE, 1080, 1080),
            sized(WIDE, 1910, 1000),
        ])),
    );
    r.mock
        .on("POST", MUTATE, ok(mutated(&[("adGroupAdResult", DG_AD)])));
    let card = |image: &str, headline: &str| CreativeCard {
        image: Some(image.into()),
        video: None,
        headline: headline.into(),
        description: None,
        url: None,
    };
    let cards = CreativeFormat::Carousel {
        cards: vec![card(SQUARE, "Tek kişi"), card(WIDE, " Çift ")],
    };
    r.google
        .create_ad(&cred(), &public(), &ad(AD_GROUP, cards))
        .await
        .unwrap();
    let sent = r.mock.request("POST", MUTATE).json();
    let ops = sent["mutateOperations"].as_array().unwrap();
    assert_eq!(ops.len(), 3);
    assert_eq!(
        ops[0]["assetOperation"]["create"],
        json!({"resourceName":"customers/1234567890/assets/-1",
            "name":"jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:ad:0:0:card:0",
            "finalUrls":["https://figurunica.example/"],
            "demandGenCarouselCardAsset":{"headline":"Tek kişi",
                "squareMarketingImageAsset":SQUARE,"callToActionText":"Shop now"}})
    );
    assert_eq!(
        ops[1]["assetOperation"]["create"]["demandGenCarouselCardAsset"]["marketingImageAsset"],
        WIDE
    );
    assert_eq!(
        ops[2]["adGroupAdOperation"]["create"]["ad"]["demandGenCarouselAd"],
        json!({"businessName":"Figurunica","logoImage":{"asset":LOGO},
            "headline":{"text":"Kendi figürün"},
            "description":{"text":"Fotoğraftan elde boyanmış figür."},
            "carouselCards":[{"asset":"customers/1234567890/assets/-1"},
                {"asset":"customers/1234567890/assets/-2"}],
            "callToActionText":"Shop now"})
    );

    // A video still processing at YouTube: the step is tried again later, nothing is made.
    let video = || CreativeFormat::Video {
        video: UPLOAD.into(),
        thumbnail: None,
    };
    let r = rig().await;
    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM you_tube_video_upload",
        ok(rows(vec![
            json!({"youTubeVideoUpload":{"state":"PENDING"}}),
        ])),
    );
    let e = r
        .google
        .create_ad(&cred(), &public(), &ad(AD_GROUP, video()))
        .await;
    assert_eq!(kind_of(e), "transient");
    assert!(r.mock.requests("POST", MUTATE).is_empty());
    // Processed: a YouTube video asset and the video ad, in one transaction.
    let r = rig().await;
    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM you_tube_video_upload",
        ok(rows(vec![json!({"youTubeVideoUpload":
            {"state":"PROCESSED","videoId":"dQw4w9WgXcQ"}})])),
    );
    r.mock
        .on("POST", MUTATE, ok(mutated(&[("adGroupAdResult", DG_AD)])));
    r.google
        .create_ad(&cred(), &public(), &ad(AD_GROUP, video()))
        .await
        .unwrap();
    let sent = r.mock.request("POST", MUTATE).json();
    assert_eq!(
        sent["mutateOperations"][0]["assetOperation"]["create"]["youtubeVideoAsset"],
        json!({"youtubeVideoId":"dQw4w9WgXcQ"})
    );
    assert_eq!(
        sent["mutateOperations"][1]["adGroupAdOperation"]["create"]["ad"]["demandGenVideoResponsiveAd"],
        json!({"videos":[{"asset":"customers/1234567890/assets/-1"}],
            "logoImages":[{"asset":LOGO}],
            "businessName":{"text":"Figurunica"},
            "headlines":[{"text":"Kendi figürün"},{"text":"Elde boyanmış"},{"text":"Hediye"}],
            "longHeadlines":[{"text":"Kendi figürün, elde boyanmış"}],
            "descriptions":[{"text":"Fotoğraftan figür."},{"text":"Türkiye'ye kargo."}]})
    );
    // YouTube turned the video down: refused for good.
    let r = rig().await;
    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM you_tube_video_upload",
        ok(rows(vec![
            json!({"youTubeVideoUpload":{"state":"REJECTED"}}),
        ])),
    );
    let e = r
        .google
        .create_ad(&cred(), &public(), &ad(AD_GROUP, video()))
        .await;
    assert_eq!(kind_of(e), "permanent");
}

#[tokio::test]
async fn a_performance_max_ad_is_one_asset_group_with_every_part_linked() {
    let r = rig().await;
    r.mock.on_search("FROM asset_group", ok(rows(vec![])));
    r.mock.on_search(
        "FROM asset WHERE",
        ok(rows(vec![
            sized(WIDE, 1200, 628),
            sized(SQUARE, 1200, 1200),
        ])),
    );
    r.mock
        .on("POST", MUTATE, ok(mutated(&[("assetGroupResult", GROUP)])));
    let made = r
        .google
        .create_ad(&cred(), &public(), &ad(CAMPAIGN, CreativeFormat::Image))
        .await
        .unwrap();
    assert_eq!(made, GROUP);
    let sent = r.mock.request("POST", MUTATE).json();
    let ops = sent["mutateOperations"].as_array().unwrap();
    assert_eq!(
        ops[0]["assetGroupOperation"]["create"],
        json!({"resourceName":"customers/1234567890/assetGroups/-1",
            "name":"jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da:ad:0:0",
            "campaign":CAMPAIGN,"finalUrls":["https://figurunica.example/"],"status":"PAUSED"})
    );
    let texts: Vec<&str> = ops
        .iter()
        .filter_map(|op| op["assetOperation"]["create"]["textAsset"]["text"].as_str())
        .collect();
    assert_eq!(
        texts,
        [
            "Kendi figürün",
            "Elde boyanmış",
            "Hediye",
            "Kendi figürün, elde boyanmış",
            "Fotoğraftan figür.",
            "Türkiye'ye kargo.",
            "Figurunica"
        ]
    );
    let fields: Vec<(&str, &str)> = ops
        .iter()
        .filter_map(|op| {
            let link = &op["assetGroupAssetOperation"]["create"];
            Some((link["fieldType"].as_str()?, link["asset"].as_str()?))
        })
        .collect();
    assert_eq!(
        fields,
        [
            ("HEADLINE", "customers/1234567890/assets/-2"),
            ("HEADLINE", "customers/1234567890/assets/-3"),
            ("HEADLINE", "customers/1234567890/assets/-4"),
            ("LONG_HEADLINE", "customers/1234567890/assets/-5"),
            ("DESCRIPTION", "customers/1234567890/assets/-6"),
            ("DESCRIPTION", "customers/1234567890/assets/-7"),
            ("BUSINESS_NAME", "customers/1234567890/assets/-8"),
            ("LOGO", LOGO),
            ("MARKETING_IMAGE", WIDE),
            ("SQUARE_MARKETING_IMAGE", SQUARE),
        ]
    );
    // Without a square image Google would refuse the group: refused here, nothing sent.
    let r = rig().await;
    r.mock.on_search("FROM asset_group", ok(rows(vec![])));
    r.mock.on_search(
        "FROM asset WHERE",
        ok(rows(vec![
            sized(WIDE, 1200, 628),
            sized(SQUARE, 1080, 1920),
        ])),
    );
    let e = r
        .google
        .create_ad(&cred(), &public(), &ad(CAMPAIGN, CreativeFormat::Image))
        .await;
    assert_eq!(kind_of(e), "permanent");
    assert!(r.mock.requests("POST", MUTATE).is_empty());
    let _ = TALL;
}

#[tokio::test]
async fn performance_max_is_read_by_its_asset_group_and_counts_conversions() {
    let r = rig().await;
    r.mock.on_search(
        "FROM campaign WHERE",
        ok(rows(vec![
            json!({"campaign":{"resourceName":CAMPAIGN,"status":"ENABLED"}}),
        ])),
    );
    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM asset_group WHERE",
        ok(rows(vec![
            json!({"assetGroup":{"resourceName":GROUP,"status":"ENABLED",
            "primaryStatus":"NOT_ELIGIBLE",
            "primaryStatusReasons":["ASSET_GROUP_DISAPPROVED"]}}),
        ])),
    );
    let state = r
        .google
        .campaign_state(&cred(), &public(), CAMPAIGN)
        .await
        .unwrap();
    assert_eq!(state.campaign, ProviderAdStatus::Active);
    assert_eq!(state.ads.len(), 1);
    assert_eq!(state.ads[0].ad_id, GROUP);
    assert_eq!(state.ads[0].status, ProviderAdStatus::Disapproved);
    assert_eq!(
        state.ads[0].feedback.as_deref(),
        Some("ASSET_GROUP_DISAPPROVED")
    );

    let r = rig().await;
    r.mock.on_search("FROM ad_group_ad", ok(rows(vec![])));
    r.mock.on_search(
        "FROM asset_group WHERE",
        ok(rows(vec![json!({"customer":{"currencyCode":"TRY"},
            "assetGroup":{"resourceName":GROUP},"segments":{"date":"2026-11-12"},
            "metrics":{"impressions":"900","clicks":"20","costMicros":"5000000",
                "conversions":2.6}})])),
    );
    let days = r
        .google
        .ad_days(
            &cred(),
            &public(),
            CAMPAIGN,
            AdObjective::Sales(PixelEvent::Purchase),
            date!(2026 - 11 - 12),
            date!(2026 - 11 - 12),
        )
        .await
        .unwrap();
    assert_eq!(days.len(), 1);
    assert_eq!(days[0].ad_id, GROUP);
    assert_eq!(days[0].clicks, Some(20));
    assert_eq!(days[0].results, Some(2), "whole conversions only");
    assert_eq!(days[0].spend_minor, Some(500));
    // A reach goal is none of Google's here.
    let r = rig().await;
    let e = r
        .google
        .ad_days(
            &cred(),
            &public(),
            CAMPAIGN,
            AdObjective::Reach,
            date!(2026 - 11 - 12),
            date!(2026 - 11 - 12),
        )
        .await;
    assert_eq!(kind_of(e), "permanent");
}

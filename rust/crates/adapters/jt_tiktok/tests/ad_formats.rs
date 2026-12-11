//! TikTok's other ad formats and campaign goals, against the in-process mock of TikTok's API for
//! Business: a single video (fetched by TikTok from Jeeta's address, with its own or TikTok's
//! cover), a carousel of several images, a Spark Ad of the linked account's post, an ad without
//! a link, and the ad group of a reach, video views or conversions campaign with ages, gender,
//! apps, a cap, hours and a frequency cap. Every value is synthetic; nothing here has been run
//! against TikTok.

mod support;

use jt_app::ports::connectors::{
    AdAudience, AdCampaignWriter, AdGender, AdHours, AdObjective, AdPlacements, AdPlatform,
    AdSetGoal, AdSetOptions, AdSetSpec, AdSpec, CallToAction, CampaignSpec, CreativeAction,
    CreativeCard, CreativeFormat, CreativeSpec, PixelEvent,
};
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use support::*;
use time::macros::datetime;

const ADVERTISER: &str = "7200000000000000001";
const CAMPAIGN: &str = "tt:7200000000000000001:campaign:1810000000000001";
const ADGROUP: &str = "tt:7200000000000000001:adgroup:1820000000000001";
const B: &str = "/business/open_api/v1.3";
const NAME: &str = "jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da";

fn path(rest: &str) -> String {
    format!("{B}/{rest}/")
}

fn cred() -> Credential {
    Credential::OAuth {
        access_token: "tt-ads-access-SECRET-0".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec!["tiktok_business:1".into()],
    }
}

fn public() -> Value {
    json!({"provider": "tiktok", "kind_key": "tiktok_ads", "external_id": ADVERTISER})
}

fn data(data: Value) -> Reply {
    ok(json!({"code": 0, "message": "OK", "request_id": "synthetic", "data": data}))
}

fn refused(code: i64, message: &str) -> Reply {
    ok(json!({"code": code, "message": message, "request_id": "synthetic", "data": {}}))
}

fn listed(rows: Vec<Value>) -> Reply {
    data(json!({"list": rows, "page_info": {"page": 1, "total_page": 1}}))
}

fn reason(e: &ConnectorError) -> String {
    e.reason().unwrap_or_default().to_owned()
}

fn enabled(r: &Rig) {
    r.mock.on(
        "GET",
        &path("advertiser/info"),
        data(
            json!({"list": [{"advertiser_id": ADVERTISER, "status": "STATUS_ENABLE",
            "currency": "TRY", "timezone": "Etc/GMT-3"}]}),
        ),
    );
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
        call_to_action: Some(CallToAction::ShopNow),
        action: CreativeAction::Link {
            url: "https://jeeta.test/kayit".parse().unwrap(),
        },
    }
}

fn ad(creative: CreativeSpec) -> AdSpec {
    AdSpec {
        name: format!("{NAME}:ad:0:0"),
        adset_id: ADGROUP.into(),
        creative_id: "inline".into(),
        creative,
    }
}

/// No ad of the name yet and one linked TikTok account.
fn script_identity(r: &Rig) {
    r.mock.on("GET", &path("ad/get"), listed(vec![]));
    r.mock.on(
        "GET",
        &path("identity/get"),
        data(
            json!({"identity_list": [{"identity_id": "tt-user-1", "identity_type": "TT_USER",
            "can_push_video": true, "available_status": "AVAILABLE"}]}),
        ),
    );
    r.mock.on(
        "POST",
        &path("ad/create"),
        data(json!({"ad_ids": ["1830000000000001"]})),
    );
}

async fn created(r: &Rig, spec: &AdSpec) -> Value {
    r.tt.create_creative(&cred(), &public(), &spec.creative)
        .await
        .unwrap();
    r.tt.create_ad(&cred(), &public(), spec).await.unwrap();
    r.mock.request("POST", &path("ad/create")).json()["creatives"][0].clone()
}

#[tokio::test]
async fn a_video_goes_up_by_its_address_and_is_found_again_by_its_name() {
    let r = rig().await;
    r.mock.on(
        "POST",
        &path("file/video/ad/upload"),
        data(json!([{"video_id": "v10000001", "video_cover_url": "https://p16.tiktokcdn.test/c.jpg"}])),
    );
    let url: url::Url = "https://files.jeeta.test/f/abc?sig=SECRET".parse().unwrap();
    let id =
        r.tt.upload_video(&cred(), &public(), &url, "jeeta-1-0-0")
            .await
            .unwrap();
    assert_eq!(id, "v10000001");
    assert_eq!(
        r.mock.request("POST", &path("file/video/ad/upload")).json(),
        json!({"advertiser_id": ADVERTISER, "upload_type": "UPLOAD_BY_URL",
            "video_url": url.as_str(), "file_name": "jeeta-1-0-0.mp4"})
    );

    // The same video again after a lost answer: TikTok refuses the name, the video is found.
    let r = rig().await;
    r.mock.on(
        "POST",
        &path("file/video/ad/upload"),
        refused(40911, "file name duplicated"),
    );
    r.mock.on(
        "GET",
        &path("file/video/ad/search"),
        listed(vec![
            json!({"video_id": "v-other", "file_name": "jeeta-1-0-1.mp4"}),
            json!({"video_id": "v10000001", "file_name": "jeeta-1-0-0.mp4"}),
        ]),
    );
    let id =
        r.tt.upload_video(&cred(), &public(), &url, "jeeta-1-0-0")
            .await
            .unwrap();
    assert_eq!(id, "v10000001");
}

#[tokio::test]
async fn a_single_video_ad_carries_its_cover_or_tiktoks_frame() {
    // The plan's own cover.
    let r = rig().await;
    script_identity(&r);
    let spec = ad(creative(CreativeFormat::Video {
        video: "v10000001".into(),
        thumbnail: Some("img-cover-1".into()),
    }));
    let body = created(&r, &spec).await;
    assert_eq!(body["ad_format"], "SINGLE_VIDEO");
    assert_eq!(body["video_id"], "v10000001");
    assert_eq!(body["image_ids"], json!(["img-cover-1"]));
    assert_eq!(body["ad_text"], "Yeni sezon");
    assert_eq!(body["call_to_action"], "SHOP_NOW");
    assert_eq!(body["landing_page_url"], "https://jeeta.test/kayit");
    assert!(body.get("music_id").is_none());

    // None: TikTok's own frame of the video goes up as the cover.
    let r = rig().await;
    script_identity(&r);
    r.mock.on(
        "GET",
        &path("file/video/ad/info"),
        data(json!({"list": [{"video_id": "v10000001",
            "video_cover_url": "https://p16.tiktokcdn.test/cover.jpg"}]})),
    );
    r.mock.on(
        "POST",
        &path("file/image/ad/upload"),
        data(json!({"image_id": "img-frame-1"})),
    );
    let spec = ad(creative(CreativeFormat::Video {
        video: "v10000001".into(),
        thumbnail: None,
    }));
    let body = created(&r, &spec).await;
    assert_eq!(body["image_ids"], json!(["img-frame-1"]));
    assert_eq!(
        r.mock.request("POST", &path("file/image/ad/upload")).json(),
        json!({"advertiser_id": ADVERTISER, "upload_type": "UPLOAD_BY_URL",
            "image_url": "https://p16.tiktokcdn.test/cover.jpg",
            "file_name": "cover-v10000001.jpg"})
    );
}

#[tokio::test]
async fn a_carousel_shows_every_image_with_music_and_a_spark_ad_runs_the_post() {
    let r = rig().await;
    script_identity(&r);
    r.mock.on(
        "GET",
        &path("file/image/ad/info"),
        data(
            json!({"list": [{"image_id": "img-a", "is_carousel_usable": true},
            {"image_id": "img-b", "is_carousel_usable": true}]}),
        ),
    );
    r.mock.on(
        "GET",
        &path("file/music/get"),
        data(json!({"musics": [{"music_id": "m-1"}]})),
    );
    let card = |image: &str| CreativeCard {
        image: Some(image.into()),
        video: None,
        headline: String::new(),
        description: None,
        url: None,
    };
    let spec = ad(creative(CreativeFormat::Carousel {
        cards: vec![card("img-a"), card("img-b")],
    }));
    let body = created(&r, &spec).await;
    assert_eq!(body["ad_format"], "CAROUSEL_ADS");
    assert_eq!(body["image_ids"], json!(["img-a", "img-b"]));
    assert_eq!(body["music_id"], "m-1");
    let info = r.mock.request("GET", &path("file/image/ad/info"));
    assert_eq!(info.param("image_ids"), Some("[\"img-a\",\"img-b\"]"));

    // A Spark Ad: the post's own video and words under the linked account.
    let r = rig().await;
    script_identity(&r);
    let mut spark = creative(CreativeFormat::ExistingPost {
        instagram_media_id: None,
        page_post_id: None,
        post_id: Some("7350000000000000001".into()),
        source_video: None,
    });
    spark.primary_text = String::new();
    let body = created(&r, &ad(spark)).await;
    assert_eq!(
        body,
        json!({"ad_name": format!("{NAME}:ad:0:0"), "identity_type": "TT_USER",
            "identity_id": "tt-user-1", "operation_status": "DISABLE",
            "ad_format": "SINGLE_VIDEO", "tiktok_item_id": "7350000000000000001",
            "call_to_action": "SHOP_NOW", "landing_page_url": "https://jeeta.test/kayit"})
    );
}

#[tokio::test]
async fn an_ad_without_a_link_has_no_button_and_what_tiktok_cannot_show_is_refused() {
    let r = rig().await;
    script_identity(&r);
    let mut spec = creative(CreativeFormat::Video {
        video: "v1".into(),
        thumbnail: Some("img-1".into()),
    });
    spec.action = CreativeAction::None;
    spec.call_to_action = None;
    let body = created(&r, &ad(spec)).await;
    assert!(body.get("landing_page_url").is_none());
    assert!(body.get("call_to_action").is_none());

    let r = rig().await;
    let video_card = CreativeCard {
        image: None,
        video: Some("v1".into()),
        headline: String::new(),
        description: None,
        url: None,
    };
    let mut spark_with_text = creative(CreativeFormat::ExistingPost {
        instagram_media_id: None,
        page_post_id: None,
        post_id: Some("735".into()),
        source_video: None,
    });
    spark_with_text.primary_text = "kendi sözü".into();
    let mut buttonless = creative(CreativeFormat::Image);
    buttonless.image = Some("img".into());
    buttonless.action = CreativeAction::None;
    for (spec, expected) in [
        (
            creative(CreativeFormat::Carousel {
                cards: vec![video_card],
            }),
            "a TikTok carousel shows images only",
        ),
        (spark_with_text, "a Spark Ad says what its post says"),
        (
            buttonless,
            "a TikTok ad without a link has no call to action",
        ),
        (
            creative(CreativeFormat::ExistingPost {
                instagram_media_id: None,
                page_post_id: None,
                post_id: Some("urn:li:share:1".into()),
                source_video: None,
            }),
            "a TikTok post's id is its number",
        ),
    ] {
        let e =
            r.tt.create_creative(&cred(), &public(), &spec)
                .await
                .unwrap_err();
        assert_eq!(reason(&e), expected);
    }
    assert!(r.mock.recorded().is_empty());
}

fn adset(goal: AdSetGoal) -> AdSetSpec {
    AdSetSpec {
        options: AdSetOptions::default(),
        name: format!("{NAME}:adset"),
        campaign_id: CAMPAIGN.into(),
        goal,
        audience: AdAudience {
            more: Default::default(),
            countries: vec!["TR".into()],
            regions: vec![],
            cities: vec![],
            age_min: 25,
            age_max: 40,
            genders: vec![AdGender::Female],
            interests: vec![],
            broad: false,
        },
        placements: AdPlacements::Automatic,
        start_at: datetime!(2026-11-12 01:30:05 +03:00),
        end_at: datetime!(2026-11-19 01:30:05 +03:00),
        budget_minor: 150_000,
        keywords: vec![],
    }
}

fn script_adgroup(r: &Rig) {
    enabled(r);
    r.mock.on(
        "GET",
        &path("tool/region"),
        data(
            json!({"region_info": [{"location_id": "298795", "region_code": "TR",
            "level": "COUNTRY"}]}),
        ),
    );
    r.mock.on(
        "POST",
        &path("adgroup/create"),
        data(json!({"adgroup_id": "1820000000000001"})),
    );
}

#[tokio::test]
async fn each_goal_has_its_optimization_and_billing_and_the_audience_its_ages_and_gender() {
    for (goal, objective, fields) in [
        (
            AdSetGoal::Reach,
            "REACH",
            json!({"optimization_goal": "REACH", "billing_event": "CPM"}),
        ),
        (
            AdSetGoal::ThruPlay,
            "VIDEO_VIEWS",
            json!({"optimization_goal": "VIDEO_VIEW", "billing_event": "CPV"}),
        ),
        (
            AdSetGoal::Conversions {
                pixel_id: "7100000000000000001".into(),
                event: PixelEvent::Purchase,
            },
            "WEB_CONVERSIONS",
            json!({"optimization_goal": "CONVERT", "billing_event": "OCPM",
                "pixel_id": "7100000000000000001", "optimization_event": "ON_WEB_ORDER"}),
        ),
    ] {
        let r = rig().await;
        script_adgroup(&r);
        r.tt.create_adset(&cred(), &public(), &adset(goal))
            .await
            .unwrap();
        let body = r.mock.request("POST", &path("adgroup/create")).json();
        for (k, v) in fields.as_object().unwrap() {
            assert_eq!(&body[k], v, "{objective} {k}");
        }
        assert_eq!(body["age_groups"], json!(["AGE_25_34", "AGE_35_44"]));
        assert_eq!(body["gender"], "GENDER_FEMALE");
        assert_eq!(body["bid_type"], "BID_TYPE_NO_BID");
        let lookup = r.mock.request("GET", &path("tool/region"));
        assert_eq!(lookup.param("objective_type"), Some(objective));
    }

    // A pixel's code is not its id.
    let r = rig().await;
    let e =
        r.tt.create_adset(
            &cred(),
            &public(),
            &adset(AdSetGoal::Conversions {
                pixel_id: "D00IKHRC77UE0J0RTNHG".into(),
                event: PixelEvent::Lead,
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(
        reason(&e),
        "a TikTok pixel id is its number (pixel/list), not its code"
    );
}

#[tokio::test]
async fn apps_a_cap_hours_and_a_frequency_cap_go_on_the_ad_group() {
    let r = rig().await;
    script_adgroup(&r);
    let mut spec = adset(AdSetGoal::Reach);
    spec.placements = AdPlacements::Platforms(vec![AdPlatform::Tiktok, AdPlatform::Pangle]);
    spec.options = AdSetOptions {
        kind: Default::default(),
        positions: vec![],
        devices: vec![],
        bid_amount_minor: Some(2_550),
        // Mondays 09:00 to 10:00.
        schedule: vec![AdHours {
            days: vec![1],
            start_minute: 540,
            end_minute: 600,
        }],
        frequency: Some((3, 7)),
        ad_format: None,
    };
    r.tt.create_adset(&cred(), &public(), &spec).await.unwrap();
    let body = r.mock.request("POST", &path("adgroup/create")).json();
    assert_eq!(
        body["placements"],
        json!(["PLACEMENT_TIKTOK", "PLACEMENT_PANGLE"])
    );
    assert_eq!(body["bid_type"], "BID_TYPE_CUSTOM");
    assert_eq!(body["bid_price"], json!(25.5));
    assert_eq!(body["frequency"], 3);
    assert_eq!(body["frequency_schedule"], 7);
    let hours = body["dayparting"].as_str().unwrap();
    assert_eq!(hours.len(), 336);
    assert_eq!(
        hours.match_indices('1').map(|(i, _)| i).collect::<Vec<_>>(),
        [18, 19]
    );
    let lookup = r.mock.request("GET", &path("tool/region"));
    assert_eq!(
        lookup.param("placements"),
        Some("[\"PLACEMENT_TIKTOK\",\"PLACEMENT_PANGLE\"]")
    );

    // A conversions cap is the cost per conversion TikTok aims at.
    let r = rig().await;
    script_adgroup(&r);
    let mut spec = adset(AdSetGoal::Conversions {
        pixel_id: "71".into(),
        event: PixelEvent::AddToCart,
    });
    spec.options.bid_amount_minor = Some(10_000);
    r.tt.create_adset(&cred(), &public(), &spec).await.unwrap();
    let body = r.mock.request("POST", &path("adgroup/create")).json();
    assert_eq!(body["conversion_bid_price"], 100);
    assert!(body.get("bid_price").is_none());
}

#[tokio::test]
async fn a_campaign_is_of_its_objective_and_its_days_count_its_own_result() {
    for (objective, tiktok, metric) in [
        (AdObjective::Reach, "REACH", "reach"),
        (AdObjective::VideoViews, "VIDEO_VIEWS", "video_watched_6s"),
        (
            AdObjective::Sales(PixelEvent::Purchase),
            "WEB_CONVERSIONS",
            "conversion",
        ),
    ] {
        let r = rig().await;
        enabled(&r);
        r.mock.on(
            "POST",
            &path("campaign/create"),
            data(json!({"campaign_id": "1810000000000001"})),
        );
        let spec = CampaignSpec {
            kind: Default::default(),
            bid_strategy: Default::default(),
            name: format!("{NAME}:campaign"),
            objective,
            lifetime_budget_minor: 150_000,
            start_at: datetime!(2026-11-12 01:30:05 +03:00),
            end_at: datetime!(2026-11-19 01:30:05 +03:00),
        };
        r.tt.create_campaign(&cred(), &public(), &spec)
            .await
            .unwrap();
        assert_eq!(
            r.mock.request("POST", &path("campaign/create")).json()["objective_type"],
            tiktok
        );

        r.mock.on(
            "GET",
            &path("report/integrated/get"),
            listed(vec![json!({
                "dimensions": {"ad_id": "1830000000000001", "stat_time_day": "2026-11-12 00:00:00"},
                "metrics": {"spend": "10.00", "impressions": "900", "clicks": "9", "reach": "700",
                    "video_watched_6s": "300", "conversion": "4"}})]),
        );
        let day = time::Date::from_calendar_date(2026, time::Month::November, 12).unwrap();
        let days =
            r.tt.ad_days(&cred(), &public(), CAMPAIGN, objective, day, day)
                .await
                .unwrap();
        let expected = match metric {
            "reach" => 700,
            "video_watched_6s" => 300,
            _ => 4,
        };
        assert_eq!(days[0].results, Some(expected), "{tiktok}");
    }
}

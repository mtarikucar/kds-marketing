//! X ad formats beyond one image, against the in-process mock: a video uploaded in segments, a
//! carousel card of images and videos, a published post promoted as it is, the line item's
//! objective for each result, and the daily result each objective counts. Every value is
//! synthetic; nothing here has been run against X.

mod support;

use jt_app::ports::connectors::{
    AdAudience, AdCampaignWriter, AdObjective, AdPlacements, AdSetGoal, AdSetSpec, AdSpec,
    CreativeAction, CreativeCard, CreativeFormat, CreativeSpec,
};
use jt_connector::Credential;
use serde_json::{Value, json};
use support::*;
use time::macros::datetime;
use time::{Date, Duration, Month, OffsetDateTime};

const ACCOUNT: &str = "18ce54d4x5t";
const CAMPAIGN: &str = "xa:18ce54d4x5t:campaign:hwtbm";
const LINE: &str = "xa:18ce54d4x5t:line:8v7jo";
const POST: &str = "1822333526255120384";
const AD: &str = "xa:18ce54d4x5t:ad:8v7jo:1822333526255120384";
const IMAGE_KEY: &str = "3_1880028106020515840";
const VIDEO_KEY: &str = "13_1880028106020515841";
const CARD: &str = "card://1321554298900107264";
const NAME: &str = "jeeta:01a1c9ad-2710-76fc-bfee-95daa5f786da";

fn path(rest: &str) -> String {
    format!("/ads/12/{rest}")
}

fn account_path(rest: &str) -> String {
    format!("/ads/12/accounts/{ACCOUNT}/{rest}")
}

fn upload(rest: &str) -> String {
    format!("{UPLOAD}/{rest}")
}

fn ads_cred() -> Credential {
    Credential::OAuth {
        access_token: ACCESS_TOKEN.into(),
        refresh_token: Some(REFRESH_TOKEN.into()),
        expires_at: Some(OffsetDateTime::now_utc() + Duration::hours(2)),
        scopes: [
            "tweet.read",
            "tweet.write",
            "users.read",
            "offline.access",
            "media.write",
            "ads.read",
            "ads.write",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect(),
    }
}

fn ads_public() -> Value {
    json!({"provider": "x", "kind_key": "x_ads", "external_id": ACCOUNT, "name": "Jeeta Test"})
}

fn data(data: Value) -> Reply {
    ok(json!({"request": {"params": {}}, "next_cursor": null, "data": data}))
}

fn usable(r: &Rig) {
    r.mock.set(
        "GET",
        &path(&format!("accounts/{ACCOUNT}")),
        data(
            json!({"id": ACCOUNT, "name": "Jeeta Test Reklam", "timezone": "Europe/Istanbul",
                    "approval_status": "ACCEPTED", "deleted": false}),
        ),
    );
    r.mock.set(
        "GET",
        &account_path("authenticated_user_access"),
        data(json!({"user_id": USER_ID, "permissions": ["AD_MANAGER"]})),
    );
    r.mock.set(
        "GET",
        &account_path("promotable_users"),
        data(
            json!([{"id": "l310s", "user_id": USER_ID, "promotable_user_type": "FULL",
                     "deleted": false}]),
        ),
    );
    r.mock.set(
        "GET",
        &account_path("funding_instruments"),
        data(
            json!([{"id": "lygyi", "currency": "TRY", "entity_status": "ACTIVE",
                     "able_to_fund": true, "type": "CREDIT_CARD", "deleted": false}]),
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
        primary_text: "Yeni sezon kayıtları açıldı".into(),
        headline: "Kayıt ol".into(),
        description: None,
        headlines: vec![],
        descriptions: vec![],
        call_to_action: None,
        action: CreativeAction::Link {
            url: "https://jeeta.test/kayit".parse().unwrap(),
        },
    }
}

fn card(image: Option<&str>, video: Option<&str>) -> CreativeCard {
    CreativeCard {
        image: image.map(str::to_owned),
        video: video.map(str::to_owned),
        headline: String::new(),
        description: None,
        url: None,
    }
}

fn existing(post: Option<&str>) -> CreativeFormat {
    CreativeFormat::ExistingPost {
        instagram_media_id: None,
        page_post_id: None,
        post_id: post.map(str::to_owned),
        source_video: None,
    }
}

#[tokio::test]
async fn a_video_is_uploaded_in_segments_as_an_amplify_video_and_put_in_the_library() {
    let r = rig().await;
    usable(&r);
    r.mock.on(
        "POST",
        &upload("initialize"),
        ok(json!({"data": {"id": "1880028106020515841", "expires_after_secs": 86400}})),
    );
    r.mock
        .on("POST", &upload("1880028106020515841/append"), ok(json!({})));
    r.mock.on(
        "POST",
        &upload("1880028106020515841/finalize"),
        ok(
            json!({"data": {"id": "1880028106020515841", "media_key": VIDEO_KEY,
                           "processing_info": {"state": "pending"}}}),
        ),
    );
    r.mock.on(
        "POST",
        &account_path("media_library"),
        data(json!({"media_key": VIDEO_KEY, "media_type": "VIDEO"})),
    );
    // A little over 4 MB: two segments.
    let video = vec![7u8; 4 * 1024 * 1024 + 10];
    let key =
        r.x.upload_video_file(&ads_cred(), &ads_public(), &video, "jeeta-ad-0")
            .await
            .unwrap();
    assert_eq!(key, VIDEO_KEY);
    let init = r.mock.request("POST", &upload("initialize")).json();
    assert_eq!(
        init,
        json!({"media_type": "video/mp4", "total_bytes": video.len(),
               "media_category": "amplify_video"})
    );
    let segments = r
        .mock
        .requests("POST", &upload("1880028106020515841/append"));
    assert_eq!(segments.len(), 2);
    let sent: Vec<(String, usize)> = segments
        .iter()
        .map(|s| {
            let parts = s.parts();
            let index = parts.iter().find(|p| p.name == "segment_index").unwrap();
            let media = parts.iter().find(|p| p.name == "media").unwrap();
            (
                String::from_utf8(index.data.clone()).unwrap(),
                media.data.len(),
            )
        })
        .collect();
    assert_eq!(
        sent,
        [("0".to_owned(), 4 * 1024 * 1024), ("1".to_owned(), 10)]
    );
    assert_eq!(
        r.mock
            .request("POST", &account_path("media_library"))
            .param("media_key"),
        Some(VIDEO_KEY)
    );

    // A video X could not process stops the step; nothing is put in the library.
    r.mock.clear();
    r.mock.set(
        "POST",
        &upload("1880028106020515841/finalize"),
        ok(json!({"data": {"id": "1880028106020515841",
                           "processing_info": {"state": "failed"}}})),
    );
    let e =
        r.x.upload_video_file(&ads_cred(), &ads_public(), b"video", "jeeta-ad-0")
            .await
            .unwrap_err();
    assert_eq!(e.reason(), Some("X could not process the video"));
    assert!(
        r.mock
            .requests("POST", &account_path("media_library"))
            .is_empty()
    );
}

#[tokio::test]
async fn a_video_card_and_a_carousel_card_carry_their_media() {
    let r = rig().await;
    r.mock.on(
        "POST",
        &account_path("cards"),
        data(json!({"id": "1321554298900107264", "card_uri": CARD})),
    );
    let video = creative(CreativeFormat::Video {
        video: VIDEO_KEY.into(),
        thumbnail: None,
    });
    let id =
        r.x.create_creative(&ads_cred(), &ads_public(), &video)
            .await
            .unwrap();
    assert_eq!(id, CARD);
    assert_eq!(
        r.mock.request("POST", &account_path("cards")).json()["components"][0],
        json!({"type": "MEDIA", "media_key": VIDEO_KEY})
    );
    r.mock.clear();
    r.mock.on(
        "POST",
        &account_path("cards"),
        data(json!({"id": "1321554298900107264", "card_uri": CARD})),
    );
    let swipe = creative(CreativeFormat::Carousel {
        cards: vec![card(Some(IMAGE_KEY), None), card(None, Some(VIDEO_KEY))],
    });
    r.x.create_creative(&ads_cred(), &ads_public(), &swipe)
        .await
        .unwrap();
    assert_eq!(
        r.mock.request("POST", &account_path("cards")).json()["components"],
        json!([
            {"type": "SWIPEABLE_MEDIA", "media_keys": [IMAGE_KEY, VIDEO_KEY]},
            {"type": "DETAILS", "title": "Kayıt ol",
             "destination": {"type": "WEBSITE", "url": "https://jeeta.test/kayit"}},
        ])
    );

    // What X does not take is refused before anything is sent.
    r.mock.clear();
    let cases = [
        (
            CreativeFormat::Carousel {
                cards: vec![card(Some(IMAGE_KEY), None)],
            },
            "an X carousel shows 2 to 6 images or videos",
        ),
        (
            CreativeFormat::Carousel {
                cards: vec![card(Some(IMAGE_KEY), None); 7],
            },
            "an X carousel shows 2 to 6 images or videos",
        ),
        (
            CreativeFormat::Video {
                video: VIDEO_KEY.into(),
                thumbnail: Some(IMAGE_KEY.into()),
            },
            "an X video ad's cover is the video's own",
        ),
        (
            CreativeFormat::Video {
                video: "not-a-key".into(),
                thumbnail: None,
            },
            "an X ad needs its video",
        ),
    ];
    for (format, expected) in cases {
        let e =
            r.x.create_creative(&ads_cred(), &ads_public(), &creative(format))
                .await
                .unwrap_err();
        assert_eq!(e.reason(), Some(expected));
    }
    assert!(r.mock.recorded().is_empty());
}

#[tokio::test]
async fn a_published_post_is_promoted_as_it_is_and_nothing_is_written() {
    let r = rig().await;
    let mut spec = creative(existing(Some(POST)));
    spec.primary_text = String::new();
    spec.headline = String::new();
    spec.action = CreativeAction::None;
    let made =
        r.x.create_creative(&ads_cred(), &ads_public(), &spec)
            .await
            .unwrap();
    let ad = AdSpec {
        name: format!("{NAME}:ad:0:0"),
        adset_id: LINE.into(),
        creative_id: made,
        creative: spec.clone(),
    };
    let id =
        r.x.create_ad(&ads_cred(), &ads_public(), &ad)
            .await
            .unwrap();
    // The ad is the post on the line item: switching it on promotes it.
    assert_eq!(id, AD);
    assert!(r.mock.recorded().is_empty());

    for (post, text, expected) in [
        (None, "", "an X post's id is its number"),
        (Some("urn:li:share:1"), "", "an X post's id is its number"),
        (
            Some(POST),
            "Yeni metin",
            "a promoted X post says what it says",
        ),
    ] {
        let mut spec = creative(existing(post));
        spec.primary_text = text.into();
        spec.headline = String::new();
        let e =
            r.x.create_creative(&ads_cred(), &ads_public(), &spec)
                .await
                .unwrap_err();
        assert_eq!(e.reason(), Some(expected));
    }
}

fn adset(goal: AdSetGoal) -> AdSetSpec {
    AdSetSpec {
        options: Default::default(),
        name: format!("{NAME}:adset"),
        campaign_id: CAMPAIGN.into(),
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
        start_at: datetime!(2026-11-12 01:30:05 +03:00),
        end_at: datetime!(2026-11-19 01:30:05 +03:00),
        budget_minor: 150_000,
        keywords: vec![],
    }
}

#[tokio::test]
async fn each_result_has_its_line_item_objective_and_goal() {
    for (goal, objective, x_goal) in [
        (AdSetGoal::LinkClicks, "WEBSITE_CLICKS", "LINK_CLICKS"),
        (AdSetGoal::Reach, "REACH", "MAX_REACH"),
        (AdSetGoal::ThruPlay, "VIDEO_VIEWS", "VIDEO_VIEW"),
        (AdSetGoal::PostEngagement, "ENGAGEMENTS", "ENGAGEMENT"),
    ] {
        let r = rig().await;
        usable(&r);
        r.mock.on(
            "GET",
            &path("targeting_criteria/locations"),
            data(
                json!([{"name": "Turkey", "country_code": "TR", "location_type": "COUNTRIES",
                         "targeting_value": "682c5a667856ef42", "targeting_type": "LOCATION"}]),
            ),
        );
        r.mock
            .on("GET", &account_path("line_items"), data(json!([])));
        r.mock.on(
            "POST",
            &account_path("line_items"),
            data(json!({"id": "8v7jo", "entity_status": "PAUSED"})),
        );
        r.mock
            .on("GET", &account_path("targeting_criteria"), data(json!([])));
        r.mock.on(
            "POST",
            &account_path("targeting_criteria"),
            data(json!({"id": "fbyjlr", "line_item_id": "8v7jo"})),
        );
        let id =
            r.x.create_adset(&ads_cred(), &ads_public(), &adset(goal))
                .await
                .unwrap();
        assert_eq!(id, LINE);
        let sent = r.mock.request("POST", &account_path("line_items"));
        assert_eq!(sent.param("objective"), Some(objective));
        assert_eq!(sent.param("goal"), Some(x_goal));
    }
    // A result X has no objective for here is refused before anything is sent.
    let r = rig().await;
    let e =
        r.x.create_adset(
            &ads_cred(),
            &ads_public(),
            &adset(AdSetGoal::Leads {
                page_id: "1".into(),
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(
        e.reason(),
        Some("an X campaign here brings visits, reach, video views or engagement")
    );
    assert!(r.mock.recorded().is_empty());
}

#[tokio::test]
async fn the_days_result_is_what_the_objective_counts() {
    for (objective, counted) in [
        (AdObjective::VideoViews, 33),
        (AdObjective::PostEngagement, 44),
        (AdObjective::Reach, 1000),
        (AdObjective::Traffic, 25),
    ] {
        let r = rig().await;
        usable(&r);
        r.mock.on(
            "GET",
            &account_path("line_items"),
            data(json!([{"id": "8v7jo", "deleted": false}])),
        );
        r.mock.on(
            "GET",
            &account_path("promoted_tweets"),
            data(
                json!([{"id": "2f9j3l", "line_item_id": "8v7jo", "tweet_id": POST,
                         "deleted": false}]),
            ),
        );
        r.mock.on(
            "GET",
            &path(&format!("stats/accounts/{ACCOUNT}")),
            ok(
                json!({"data_type": "stats", "time_series_length": 3, "data": [
                    {"id": "2f9j3l", "id_data": [{"segment": null, "metrics": {
                        "impressions": [0, 1000, 0], "clicks": [0, 40, 0],
                        "url_clicks": [0, 25, 0], "video_total_views": [0, 33, 0],
                        "engagements": [0, 44, 0],
                        "billed_charge_local_micro": [0, 1_000_000, 0]}}]},
                ]}),
            ),
        );
        let day = Date::from_calendar_date(2026, Month::November, 12).unwrap();
        let days =
            r.x.ad_days(&ads_cred(), &ads_public(), CAMPAIGN, objective, day, day)
                .await
                .unwrap();
        let seen = days.iter().find(|d| d.day == day).unwrap();
        assert_eq!(seen.results, Some(counted), "{objective:?}");
    }
}

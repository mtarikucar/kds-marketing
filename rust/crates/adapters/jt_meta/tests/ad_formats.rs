//! Meta ads beyond one image: a video, a carousel, a post or Reel already published, a
//! conversation, and the objectives, placements, hours and caps an ad set takes.
mod support;

use jt_app::ports::connectors::*;
use jt_connector::Credential;
use serde_json::{Value, json};
use support::{ok, rig};
use time::macros::datetime;
use url::Url;

const TOKEN: &str = "synthetic-ad-token";

fn cred() -> Credential {
    Credential::OAuth {
        access_token: TOKEN.into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec![],
    }
}
fn public() -> Value {
    json!({"external_id":"act_123"})
}
fn landing() -> Url {
    Url::parse("https://example.test/landing").unwrap()
}
fn creative(format: CreativeFormat) -> CreativeSpec {
    CreativeSpec {
        brand: Default::default(),
        name: "test creative".into(),
        identity_id: Some("111".into()),
        instagram_user_id: Some("222".into()),
        image: None,
        primary_text: "Synthetic primary text".into(),
        headline: "Synthetic headline".into(),
        description: None,
        headlines: Vec::new(),
        descriptions: Vec::new(),
        call_to_action: Some(CallToAction::ShopNow),
        action: CreativeAction::Link { url: landing() },
        format,
    }
}
fn adset(goal: AdSetGoal, options: AdSetOptions) -> AdSetSpec {
    AdSetSpec {
        name: "test set".into(),
        campaign_id: "1001".into(),
        goal,
        audience: AdAudience {
            countries: vec!["TR".into()],
            regions: vec![],
            cities: vec![],
            age_min: 18,
            age_max: 65,
            genders: vec![],
            interests: vec![],
            broad: false,
            more: Default::default(),
        },
        placements: AdPlacements::Automatic,
        start_at: datetime!(2026-12-12 0:00 UTC),
        end_at: datetime!(2026-12-15 0:00 UTC),
        budget_minor: 10_000,
        keywords: Vec::new(),
        options,
    }
}
async fn created_creative(r: &support::Rig, spec: &CreativeSpec) -> Value {
    r.mock.on(
        "POST",
        "/fb/v27.0/act_123/adcreatives",
        ok(json!({"id":"3001"})),
    );
    assert_eq!(
        r.meta
            .create_creative(&cred(), &public(), spec)
            .await
            .unwrap(),
        "3001"
    );
    r.mock
        .request("POST", "/fb/v27.0/act_123/adcreatives")
        .json()
}

#[tokio::test]
async fn a_video_is_fetched_by_meta_from_its_signed_address() {
    let r = rig().await;
    r.mock.on(
        "POST",
        "/fb/v27.0/act_123/advideos",
        ok(json!({"id":"5001"})),
    );
    let url = Url::parse("https://files.example.test/signed/abc").unwrap();
    assert_eq!(
        r.meta
            .upload_video(&cred(), &public(), &url, "jeeta-x-0-0")
            .await
            .unwrap(),
        "5001"
    );
    let req = r.mock.request("POST", "/fb/v27.0/act_123/advideos");
    assert_eq!(
        req.json(),
        json!({"name":"jeeta-x-0-0","file_url":"https://files.example.test/signed/abc"})
    );
}

#[tokio::test]
async fn a_video_ad_waits_for_meta_and_takes_its_preferred_cover() {
    let r = rig().await;
    let spec = creative(CreativeFormat::Video {
        video: "5001".into(),
        thumbnail: None,
    });
    // Still processing: the build is asked to come back, nothing is created.
    r.mock.on(
        "GET",
        "/fb/v27.0/5001",
        ok(json!({"status":{"video_status":"processing"}})),
    );
    let e = r
        .meta
        .create_creative(&cred(), &public(), &spec)
        .await
        .unwrap_err();
    assert!(
        matches!(e, jt_connector::ConnectorError::Transient { .. }),
        "{e:?}"
    );
    assert!(
        r.mock
            .requests("POST", "/fb/v27.0/act_123/adcreatives")
            .is_empty()
    );

    r.mock.clear();
    r.mock.set(
        "GET",
        "/fb/v27.0/5001",
        ok(json!({"status":{"video_status":"ready"},"picture":"https://cdn.example.test/p.jpg"})),
    );
    r.mock.on(
        "GET",
        "/fb/v27.0/5001/thumbnails",
        ok(
            json!({"data":[{"uri":"https://cdn.example.test/t1.jpg","is_preferred":false},
            {"uri":"https://cdn.example.test/t2.jpg","is_preferred":true}]}),
        ),
    );
    let body = created_creative(&r, &spec).await;
    assert_eq!(
        body["object_story_spec"],
        json!({"page_id":"111","instagram_user_id":"222","video_data":{
            "video_id":"5001","message":"Synthetic primary text",
            "image_url":"https://cdn.example.test/t2.jpg","title":"Synthetic headline",
            "call_to_action":{"type":"SHOP_NOW","value":{"link":"https://example.test/landing"}}}})
    );
}

#[tokio::test]
async fn a_carousel_has_a_card_for_each_image_with_its_own_link() {
    let r = rig().await;
    let spec = creative(CreativeFormat::Carousel {
        cards: vec![
            CreativeCard {
                image: Some("h1".into()),
                video: None,
                headline: "One".into(),
                description: Some("First".into()),
                url: None,
            },
            CreativeCard {
                image: Some("h2".into()),
                video: None,
                headline: "Two".into(),
                description: None,
                url: Some(Url::parse("https://example.test/two").unwrap()),
            },
        ],
    });
    let body = created_creative(&r, &spec).await;
    let link = &body["object_story_spec"]["link_data"];
    assert_eq!(link["link"], "https://example.test/landing");
    assert_eq!(link["multi_share_optimized"], true);
    assert_eq!(
        link["child_attachments"],
        json!([
            {"link":"https://example.test/landing","name":"One","description":"First",
             "image_hash":"h1","call_to_action":{"type":"SHOP_NOW","value":{"link":"https://example.test/landing"}}},
            {"link":"https://example.test/two","name":"Two","image_hash":"h2",
             "call_to_action":{"type":"SHOP_NOW","value":{"link":"https://example.test/two"}}}
        ])
    );
}

#[tokio::test]
async fn an_instagram_post_or_reel_runs_as_it_is() {
    let r = rig().await;
    let spec = creative(CreativeFormat::ExistingPost {
        instagram_media_id: Some("17890001".into()),
        page_post_id: None,
        post_id: None,
    });
    // A photo post runs as it is.
    r.mock.on(
        "GET",
        "/fb/v27.0/17890001",
        ok(json!({"media_type":"IMAGE","caption":"Bir fotoğraf"})),
    );
    let body = created_creative(&r, &spec).await;
    assert_eq!(body["object_id"], "111");
    assert_eq!(body["instagram_user_id"], "222");
    assert_eq!(body["source_instagram_media_id"], "17890001");
    assert_eq!(
        body["call_to_action"],
        json!({"type":"SHOP_NOW","value":{"link":"https://example.test/landing"}})
    );
    assert!(body.get("object_story_spec").is_none());

    // A Page post, without a button.
    let r = rig().await;
    let mut spec = creative(CreativeFormat::ExistingPost {
        instagram_media_id: None,
        page_post_id: Some("111_999".into()),
        post_id: None,
    });
    spec.call_to_action = None;
    let body = created_creative(&r, &spec).await;
    assert_eq!(body["object_story_id"], "111_999");
    assert!(body.get("call_to_action").is_none());
}

/// Meta refuses an Instagram-only video post as an ad until it is on Facebook too
/// (#100/1815279): the Reel's video is copied to the ad account once and runs as a video ad of
/// the same accounts, with the post's caption.
#[tokio::test]
async fn an_instagram_reel_runs_as_a_copy_of_its_video() {
    let r = rig().await;
    let spec = creative(CreativeFormat::ExistingPost {
        instagram_media_id: Some("17890002".into()),
        page_post_id: None,
        post_id: None,
    });
    r.mock.on(
        "GET",
        "/fb/v27.0/17890002",
        ok(json!({"media_type":"VIDEO","caption":"Gelin damat figürü",
            "media_url":"https://cdn.example.test/reel.mp4"})),
    );
    r.mock
        .on("GET", "/fb/v27.0/act_123/advideos", ok(json!({"data":[]})));
    r.mock.on(
        "POST",
        "/fb/v27.0/act_123/advideos",
        ok(json!({"id":"5002"})),
    );
    r.mock.on(
        "GET",
        "/fb/v27.0/5002",
        ok(json!({"status":{"video_status":"processing"}})),
    );
    // Meta is still processing the copy: asked again later, nothing else is made.
    let e = r
        .meta
        .create_creative(&cred(), &public(), &spec)
        .await
        .unwrap_err();
    assert!(
        matches!(e, jt_connector::ConnectorError::Transient { .. }),
        "{e:?}"
    );
    assert_eq!(
        r.mock.request("POST", "/fb/v27.0/act_123/advideos").json(),
        json!({"name":"jeeta-ig-17890002","title":"jeeta-ig-17890002",
            "file_url":"https://cdn.example.test/reel.mp4"})
    );
    assert!(
        r.mock
            .requests("POST", "/fb/v27.0/act_123/adcreatives")
            .is_empty()
    );

    // The next run finds the copy by its title: it is not copied twice.
    r.mock.clear();
    r.mock.set(
        "GET",
        "/fb/v27.0/act_123/advideos",
        ok(json!({"data":[{"id":"4000","title":"other"},
            {"id":"5002","title":"jeeta-ig-17890002"}]})),
    );
    r.mock.set(
        "GET",
        "/fb/v27.0/5002",
        ok(json!({"status":{"video_status":"ready"},"picture":"https://cdn.example.test/p.jpg"})),
    );
    let body = created_creative(&r, &spec).await;
    assert!(
        r.mock
            .requests("POST", "/fb/v27.0/act_123/advideos")
            .is_empty()
    );
    assert!(body.get("source_instagram_media_id").is_none());
    assert_eq!(
        body["object_story_spec"],
        json!({"page_id":"111","instagram_user_id":"222","video_data":{
            "video_id":"5002","message":"Gelin damat figürü",
            "image_url":"https://cdn.example.test/p.jpg",
            "call_to_action":{"type":"SHOP_NOW","value":{"link":"https://example.test/landing"}}}})
    );
}

#[tokio::test]
async fn a_messages_ad_opens_a_conversation_in_its_apps() {
    let r = rig().await;
    let mut spec = creative(CreativeFormat::Image);
    spec.image = Some("h1".into());
    spec.call_to_action = None;
    spec.action = CreativeAction::Message {
        apps: vec!["instagram".into()],
    };
    let body = created_creative(&r, &spec).await;
    let link = &body["object_story_spec"]["link_data"];
    assert_eq!(
        link["call_to_action"],
        json!({"type":"INSTAGRAM_MESSAGE","value":{"app_destination":"INSTAGRAM_DIRECT"}})
    );
    assert!(link.get("link").is_none());
    assert!(body.get("asset_feed_spec").is_none());

    let r = rig().await;
    spec.action = CreativeAction::Message {
        apps: vec!["instagram".into(), "messenger".into(), "whatsapp".into()],
    };
    let body = created_creative(&r, &spec).await;
    assert_eq!(
        body["asset_feed_spec"]["optimization_type"],
        "DOF_MESSAGING_DESTINATION"
    );
    assert_eq!(
        body["asset_feed_spec"]["call_to_actions"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    // The ad set: conversations, in all three apps, for the Page.
    let r = rig().await;
    r.mock
        .on("POST", "/fb/v27.0/act_123/adsets", ok(json!({"id":"2001"})));
    r.meta
        .create_adset(
            &cred(),
            &public(),
            &adset(
                AdSetGoal::Conversations {
                    page_id: "111".into(),
                    apps: vec!["instagram".into(), "messenger".into(), "whatsapp".into()],
                },
                AdSetOptions::default(),
            ),
        )
        .await
        .unwrap();
    let body = r.mock.request("POST", "/fb/v27.0/act_123/adsets").json();
    assert_eq!(body["optimization_goal"], "CONVERSATIONS");
    assert_eq!(
        body["destination_type"],
        "MESSAGING_INSTAGRAM_DIRECT_MESSENGER_WHATSAPP"
    );
    assert_eq!(body["promoted_object"], json!({"page_id":"111"}));
}

#[tokio::test]
async fn an_image_without_a_link_is_a_photo_of_the_page() {
    let r = rig().await;
    let mut spec = creative(CreativeFormat::Image);
    spec.image = Some("h1".into());
    spec.call_to_action = None;
    spec.action = CreativeAction::None;
    let body = created_creative(&r, &spec).await;
    assert_eq!(
        body["object_story_spec"]["photo_data"],
        json!({"image_hash":"h1","caption":"Synthetic primary text"})
    );
}

#[tokio::test]
async fn an_adset_takes_each_goal_its_places_hours_and_caps() {
    let r = rig().await;
    r.mock
        .set("POST", "/fb/v27.0/act_123/adsets", ok(json!({"id":"2001"})));
    let options = AdSetOptions {
        kind: Default::default(),
        positions: vec![
            AdPosition {
                platform: AdPlatform::Instagram,
                position: "reels".into(),
            },
            AdPosition {
                platform: AdPlatform::Instagram,
                position: "story".into(),
            },
            AdPosition {
                platform: AdPlatform::Facebook,
                position: "feed".into(),
            },
        ],
        devices: vec!["mobile".into()],
        bid_amount_minor: None,
        ad_format: None,
        schedule: vec![AdHours {
            days: vec![1, 2, 3, 4, 5],
            start_minute: 540,
            end_minute: 1260,
        }],
        frequency: Some((2, 7)),
    };
    let mut spec = adset(AdSetGoal::Reach, options);
    spec.placements = AdPlacements::Platforms(vec![AdPlatform::Facebook, AdPlatform::Instagram]);
    spec.audience.more = AdAudienceMore {
        locales: vec![37],
        places: vec![AdPlace {
            latitude_e6: 41_008_200,
            longitude_e6: 28_978_400,
            radius_km: 10,
        }],
        custom_audiences: vec!["6001".into()],
        excluded_custom_audiences: vec!["6002".into()],
        behaviors: vec![AdInterest {
            id: "b1".into(),
            name: "Travellers".into(),
        }],
        ..Default::default()
    };
    r.meta
        .create_adset(&cred(), &public(), &spec)
        .await
        .unwrap();
    let body = r.mock.request("POST", "/fb/v27.0/act_123/adsets").json();
    assert_eq!(body["optimization_goal"], "REACH");
    let t = &body["targeting"];
    assert_eq!(t["instagram_positions"], json!(["reels", "story"]));
    assert_eq!(t["facebook_positions"], json!(["feed"]));
    assert_eq!(t["device_platforms"], json!(["mobile"]));
    assert_eq!(t["locales"], json!([37]));
    assert_eq!(t["custom_audiences"], json!([{"id":"6001"}]));
    assert_eq!(t["excluded_custom_audiences"], json!([{"id":"6002"}]));
    assert_eq!(
        t["flexible_spec"],
        json!([{"behaviors":[{"id":"b1","name":"Travellers"}]}])
    );
    assert_eq!(
        t["geo_locations"]["custom_locations"],
        json!([{"latitude":41.0082,"longitude":28.9784,"radius":10,"distance_unit":"kilometer"}])
    );
    assert_eq!(body["pacing_type"], json!(["day_parting"]));
    assert_eq!(
        body["adset_schedule"],
        json!([{"days":[1,2,3,4,5],"start_minute":540,"end_minute":1260}])
    );
    assert_eq!(
        body["frequency_control_specs"],
        json!([{"event":"IMPRESSIONS","interval_days":7,"max_frequency":2}])
    );

    for (goal, optimization, destination) in [
        (AdSetGoal::ThruPlay, "THRUPLAY", Some("ON_VIDEO")),
        (
            AdSetGoal::PostEngagement,
            "POST_ENGAGEMENT",
            Some("ON_POST"),
        ),
        (
            AdSetGoal::Conversions {
                pixel_id: "777".into(),
                event: PixelEvent::Purchase,
            },
            "OFFSITE_CONVERSIONS",
            Some("WEBSITE"),
        ),
    ] {
        r.mock.clear();
        r.mock
            .set("POST", "/fb/v27.0/act_123/adsets", ok(json!({"id":"2001"})));
        let pixel = matches!(goal, AdSetGoal::Conversions { .. });
        let options = AdSetOptions {
            kind: Default::default(),
            bid_amount_minor: Some(1500),
            ..Default::default()
        };
        r.meta
            .create_adset(&cred(), &public(), &adset(goal, options))
            .await
            .unwrap();
        let body = r.mock.request("POST", "/fb/v27.0/act_123/adsets").json();
        assert_eq!(body["optimization_goal"], optimization);
        assert_eq!(body["destination_type"].as_str(), destination);
        assert_eq!(body["bid_amount"], 1500);
        if pixel {
            assert_eq!(
                body["promoted_object"],
                json!({"pixel_id":"777","custom_event_type":"PURCHASE"})
            );
        }
        assert!(body.get("frequency_control_specs").is_none());
    }
}

#[tokio::test]
async fn a_campaign_takes_its_objective_and_bid_strategy() {
    let r = rig().await;
    for (objective, meta, bid, meta_bid) in [
        (
            AdObjective::Reach,
            "OUTCOME_AWARENESS",
            BidStrategy::LowestCost,
            "LOWEST_COST_WITHOUT_CAP",
        ),
        (
            AdObjective::VideoViews,
            "OUTCOME_ENGAGEMENT",
            BidStrategy::CostCap,
            "COST_CAP",
        ),
        (
            AdObjective::Messages,
            "OUTCOME_ENGAGEMENT",
            BidStrategy::BidCap,
            "LOWEST_COST_WITH_BID_CAP",
        ),
        (
            AdObjective::Sales(PixelEvent::Lead),
            "OUTCOME_SALES",
            BidStrategy::LowestCost,
            "LOWEST_COST_WITHOUT_CAP",
        ),
    ] {
        r.mock.clear();
        r.mock.set(
            "POST",
            "/fb/v27.0/act_123/campaigns",
            ok(json!({"id":"1001"})),
        );
        r.meta
            .create_campaign(
                &cred(),
                &public(),
                &CampaignSpec {
                    kind: Default::default(),
                    name: "c".into(),
                    objective,
                    lifetime_budget_minor: 10_000,
                    start_at: datetime!(2026-12-12 0:00 UTC),
                    end_at: datetime!(2026-12-15 0:00 UTC),
                    bid_strategy: bid,
                },
            )
            .await
            .unwrap();
        let body = r.mock.request("POST", "/fb/v27.0/act_123/campaigns").json();
        assert_eq!(body["objective"], meta);
        assert_eq!(body["bid_strategy"], meta_bid);
    }
}

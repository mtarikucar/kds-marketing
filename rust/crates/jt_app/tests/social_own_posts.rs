//! A connected account's own posts (`social.own_posts`, `social.own_post_image`): the
//! permission and the connector check of every read, the counters a grant without insights
//! cannot read, the connector's error mapping, a kind that lists nothing, and the image handed
//! over in memory. The provider is a scripted connector (the Meta adapter's own calls are tested
//! against the Graph mock in `jt_meta/tests/own_posts.rs`).
#[path = "support/studio.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{
    AccountAudience, AudienceCut, AudienceRow, Media, OwnPost, OwnPostDeep, OwnPostKind,
    OwnPostRead, OwnPostsPage, OwnPostsQuery, OwnershipCheck, PostImage, Unavailable, Url,
};
use jt_app::usecases::social::own_posts::{
    AudienceInput, MAX_OWN_POST_IMAGE_BYTES, OwnPostImageInput, OwnPostInput, OwnPostsInput,
    audience, own_post, own_post_image, own_posts,
};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{ConnectorError, Credential};
use jt_ledger::Actor;
use jt_tenancy::{AgentConnectionId, Permission, UserId};
use jt_testkit::fakes::FIXED_NOW;
use serde_json::{Value, json};

/// The Instagram account's id.
const IG: &str = "17841400000000001";

/// Adds a verified Instagram account whose grant holds `scopes` and whose public fields carry
/// `extra`; its id.
async fn instagram(w: &support::World, scopes: &[&str], extra: Value) -> CapabilityId {
    let mut public = json!({"access": {"scopes": scopes, "expires_at": null}});
    if let (Some(p), Some(e)) = (public.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            p.insert(k.clone(), v.clone());
        }
    }
    let mut c = Capability::new(
        CapabilityId::new_v7(),
        w.f.ws,
        NewCapability {
            kind_key: "instagram".into(),
            name: "Instagram".into(),
            external_id: Some(format!("{IG}{}", CapabilityId::new_v7().as_uuid().simple())),
            connector_public: public,
            ..Default::default()
        },
        FIXED_NOW,
    )
    .unwrap();
    c.status = StoredStatus::Verified;
    c.last_verified_at = Some(FIXED_NOW);
    let cred = Credential::PageToken {
        page_id: "1234567890".into(),
        token: "page-token".into(),
    };
    let sealed =
        w.d.seal
            .seal(w.f.ws, &serde_json::to_vec(&cred).unwrap())
            .unwrap();
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.capabilities()
        .insert(c.clone(), Some(sealed))
        .await
        .unwrap();
    r.commit().await.unwrap();
    c.id
}

/// An agent of the workspace holding `permissions`.
fn agent(w: &support::World, permissions: &[Permission]) -> Ctx {
    Ctx {
        workspace_id: w.f.ws,
        actor: Actor::Agent {
            connection_id: AgentConnectionId::new_v7(),
            user_id: UserId::new_v7(),
        },
        permissions: permissions.iter().copied().collect::<BTreeSet<_>>(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: Some(AgentConnectionId::new_v7()),
    }
}

fn input(capability_id: CapabilityId, limit: Option<u32>, cursor: Option<&str>) -> OwnPostsInput {
    serde_json::from_value(json!({
        "capability_id": capability_id, "limit": limit, "cursor": cursor,
    }))
    .unwrap()
}

fn page() -> OwnPostsPage {
    OwnPostsPage {
        posts: vec![OwnPost {
            id: "18000000000000002".into(),
            permalink: Some(Url::parse("https://www.instagram.com/p/AAA2/").unwrap()),
            kind: OwnPostKind::Image,
            caption: Some("Yeni ürünümüz hazır.".into()),
            published_at: Some(FIXED_NOW),
            items: None,
            metrics: BTreeMap::from([("likes".into(), 42), ("comments".into(), 0)]),
        }],
        next_cursor: Some("QVFIUmFh".into()),
        unavailable: BTreeMap::from([("reach".into(), Unavailable::PermissionNotGranted)]),
    }
}

#[tokio::test]
async fn a_social_agent_reads_a_page_of_the_accounts_own_posts() {
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    w.ads.push_own_posts(Ok(Some(page())));
    let out = own_posts(
        &w.d,
        &agent(&w, &[Permission::SocialWork]),
        input(id, None, None),
    )
    .await
    .unwrap();
    // The default page, the insights asked for (the grant holds the read scope).
    assert_eq!(
        w.ads.own_posts_calls(),
        [OwnPostsQuery {
            limit: 30,
            cursor: None,
            insights: true
        }]
    );
    assert_eq!(out.kind, "instagram");
    assert_eq!(out.next_cursor.as_deref(), Some("QVFIUmFh"));
    let wire = serde_json::to_value(&out).unwrap();
    let post = &wire["posts"][0];
    assert_eq!(post["post_id"], "18000000000000002");
    assert_eq!(post["kind"], "image");
    assert_eq!(post["permalink"], "https://www.instagram.com/p/AAA2/");
    // A zero the platform gave stays zero; a number it did not give is null, and named.
    assert_eq!(post["numbers"]["likes"], 42);
    assert_eq!(post["numbers"]["comments"], 0);
    assert_eq!(post["numbers"]["reach"], Value::Null);
    assert_eq!(
        wire["unavailable"],
        json!({"reach": "permission_not_granted"})
    );

    // The next page, from its cursor, with its own limit.
    w.ads.push_own_posts(Ok(Some(OwnPostsPage::default())));
    own_posts(
        &w.d,
        &agent(&w, &[Permission::SocialWork]),
        input(id, Some(50), Some("QVFIUmFh")),
    )
    .await
    .unwrap();
    assert_eq!(
        w.ads.own_posts_calls()[1],
        OwnPostsQuery {
            limit: 50,
            cursor: Some("QVFIUmFh".into()),
            insights: true
        }
    );
}

#[tokio::test]
async fn every_read_passes_the_permission_and_the_connector_check() {
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    let content = agent(&w, &[Permission::SocialWork]);

    // Neither a content nor a social permission: refused before anything is read.
    let e = own_posts(
        &w.d,
        &agent(&w, &[Permission::ContentWork]),
        input(id, None, None),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    let e = own_post_image(
        &w.d,
        &agent(&w, &[Permission::AdsWork]),
        OwnPostImageInput {
            capability_id: id,
            post_id: "18000000000000002".into(),
            index: 0,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);

    // Limits and an unknown account.
    for limit in [0, 51] {
        let e = own_posts(&w.d, &content, input(id, Some(limit), None))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{limit}");
    }
    let e = own_posts(&w.d, &content, input(CapabilityId::new_v7(), None, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);

    // A connection that needs reconnecting, and one whose access expired.
    for (extra, reason) in [
        (
            json!({"reconnect_required": true}),
            "capability_unavailable",
        ),
        (
            json!({"access": {"scopes": ["instagram_manage_insights"], "expires_at": "2020-01-01T00:00:00Z"}}),
            "access_expired",
        ),
    ] {
        let dead = instagram(&w, &["instagram_basic"], extra).await;
        let e = own_posts(&w.d, &content, input(dead, None, None))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Conflict, "{reason}");
        assert_eq!(e.details["reason"], reason);
    }
    assert!(
        w.ads.own_posts_calls().is_empty(),
        "nothing reached the provider"
    );

    // A grant without the insights scope still lists, without asking for the counters.
    let basic = instagram(&w, &["instagram_basic"], json!({})).await;
    w.ads.push_own_posts(Ok(Some(OwnPostsPage::default())));
    own_posts(&w.d, &content, input(basic, None, None))
        .await
        .unwrap();
    assert!(!w.ads.own_posts_calls()[0].insights);
}

#[tokio::test]
async fn a_providers_refusal_is_the_connectors_error_mapping() {
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    let content = agent(&w, &[Permission::SocialWork]);
    // An expired token: the platform no longer accepts the login.
    w.ads.push_own_posts(Err(ConnectorError::auth(
        "(#190) Error validating access token",
    )));
    let e = own_posts(&w.d, &content, input(id, None, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["provider"], "meta");
    assert_eq!(e.details["provider_error"], "auth");
    // A throttle: the platform is busy, try later.
    w.ads.push_own_posts(Err(ConnectorError::throttle(Some(
        time::Duration::seconds(60),
    ))));
    let e = own_posts(&w.d, &content, input(id, None, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::UpstreamUnavailable);
    assert_eq!(e.details["retry_after_s"], 60);
}

#[tokio::test]
async fn a_kind_that_lists_nothing_is_refused() {
    let w = support::world().await;
    // The fixture's X account: its connector lists no own posts (the port's default).
    let x = w.f.slot.capability_id;
    let e = own_posts(
        &w.d,
        &agent(&w, &[Permission::SocialWork]),
        input(x, None, None),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.details["reason"], "own_posts_not_supported");
    // An Instagram connector that gives no image for the post.
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    let e = own_post_image(
        &w.d,
        &agent(&w, &[Permission::SocialWork]),
        OwnPostImageInput {
            capability_id: id,
            post_id: "18000000000000002".into(),
            index: 0,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "own_post_image_not_supported");
}

#[tokio::test]
async fn a_posts_image_is_handed_over_in_memory() {
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    let content = agent(&w, &[Permission::SocialWork]);
    let bytes = b"\x89PNG\r\n\x1a\nimage".to_vec();
    w.ads.push_own_post_image(Ok(Some(PostImage::Image(Media {
        mime: "image/png".into(),
        data: bytes.clone(),
    }))));
    let image = own_post_image(
        &w.d,
        &content,
        OwnPostImageInput {
            capability_id: id,
            post_id: "17900000000000009".into(),
            index: 2,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        w.ads.own_post_image_calls(),
        [("17900000000000009".to_owned(), 2, MAX_OWN_POST_IMAGE_BYTES)]
    );
    assert_eq!(image.mime_type, "image/png");
    assert_eq!(image.bytes, bytes.len());
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(&image.data)
            .unwrap(),
        bytes
    );
    // Its Debug never prints the image.
    assert!(!format!("{image:?}").contains(&image.data));

    // A post id that is not one, an index past a carousel's last item.
    for (post_id, index) in [("../me", 0), ("", 0), ("17900000000000009", 20)] {
        let e = own_post_image(
            &w.d,
            &content,
            OwnPostImageInput {
                capability_id: id,
                post_id: post_id.into(),
                index,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{post_id} {index}");
    }
}

#[tokio::test]
async fn another_workspaces_account_is_not_found() {
    let w = support::world().await;
    // A second workspace of the same store, with a connected account of its own.
    let other = jt_testkit::studio_contract::ready(&w.uow).await;
    assert_ne!(other.ws, w.f.ws);
    let foreign = other.slot.capability_id;
    let social = agent(&w, &[Permission::SocialWork]);
    let e = own_posts(&w.d, &social, input(foreign, None, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    let e = own_post_image(
        &w.d,
        &social,
        OwnPostImageInput {
            capability_id: foreign,
            post_id: "18000000000000002".into(),
            index: 0,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    assert!(w.ads.own_posts_calls().is_empty());
    assert!(w.ads.own_post_image_calls().is_empty());
}

#[tokio::test]
async fn a_long_caption_is_cut_on_a_character_and_says_so() {
    use jt_app::usecases::social::own_posts::MAX_CAPTION_CHARS;
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    let mut long = page();
    // Multi-byte characters: a cut on a byte would split one.
    long.posts[0].caption = Some("ğ".repeat(MAX_CAPTION_CHARS + 5));
    let mut short = page().posts.remove(0);
    short.id = "18000000000000003".into();
    long.posts.push(short);
    w.ads.push_own_posts(Ok(Some(long)));
    let out = own_posts(
        &w.d,
        &agent(&w, &[Permission::SocialWork]),
        input(id, None, None),
    )
    .await
    .unwrap();
    let cut = out.posts[0].caption.as_deref().unwrap();
    assert_eq!(cut.chars().count(), MAX_CAPTION_CHARS);
    assert!(out.posts[0].caption_truncated);
    assert_eq!(
        out.posts[1].caption.as_deref(),
        Some("Yeni ürünümüz hazır.")
    );
    assert!(!out.posts[1].caption_truncated);
}

/// A post the adapter finds is not the account's is Jeeta's own refusal, not the provider's: its
/// own code, and what was compared, with no id or name in it.
#[tokio::test]
async fn a_post_of_another_account_is_refused_by_its_own_code() {
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    w.ads
        .push_own_post_image(Ok(Some(PostImage::NotTheAccounts(OwnershipCheck {
            owner_id_present: true,
            username_present: false,
            account_ids: 2,
            account_username_present: true,
            identity_read: true,
        }))));
    let e = own_post_image(
        &w.d,
        &agent(&w, &[Permission::SocialWork]),
        OwnPostImageInput {
            capability_id: id,
            post_id: "18000000000000002".into(),
            index: 0,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(
        e.details,
        json!({
            "reason": "post_not_the_accounts",
            "matched": "none",
            "owner_id_present": true,
            "username_present": false,
            "account_ids_compared": 2,
            "account_username_present": true,
            "identity_read": true,
        })
    );
    assert!(e.details.get("provider").is_none());
    assert!(!e.message.contains("provider"));
}

/// The first bytes of an MP4 whose `moov` says it lasts `ms` milliseconds.
fn mp4_head(ms: u32) -> Vec<u8> {
    let mut mvhd = vec![0u8; 100];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&ms.to_be_bytes());
    let boxed = |name: &[u8; 4], payload: &[u8]| {
        let mut b = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(name);
        b.extend_from_slice(payload);
        b
    };
    let mut file = boxed(b"ftyp", b"isom\0\0\0\0isom");
    file.extend(boxed(b"moov", &boxed(b"mvhd", &mvhd)));
    file
}

fn reel(metrics: &[(&str, i64)], head: Vec<u8>) -> OwnPostDeep {
    OwnPostDeep {
        post: OwnPost {
            id: "18000000000000007".into(),
            permalink: Some(Url::parse("https://www.instagram.com/reel/RRR7/").unwrap()),
            kind: OwnPostKind::Reel,
            caption: Some("Nasıl yapıyoruz?".into()),
            published_at: Some(FIXED_NOW),
            items: None,
            metrics: metrics.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect(),
        },
        unavailable: BTreeMap::from([("follows".into(), Unavailable::NotGiven)]),
        duration_ms: None,
        video_url: Some(Url::parse("https://scontent.cdninstagram.com/v/reel.mp4?sig=1").unwrap()),
        video_head: head,
    }
}

#[tokio::test]
async fn one_post_is_read_in_depth_with_its_length_and_what_follows_from_its_numbers() {
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    let social = agent(&w, &[Permission::SocialWork]);
    let deep = reel(
        &[
            ("likes", 40),
            ("reach", 2_000),
            ("saves", 50),
            ("shares", 10),
            ("views", 3_100),
            ("interactions", 104),
            ("avg_watch_ms", 6_000),
            ("total_watch_ms", 18_600_000),
            ("skip_rate_bp", 3_725),
            ("something_else", 1),
        ],
        mp4_head(15_000),
    );
    w.ads
        .push_own_post(Ok(Some(OwnPostRead::Post(Box::new(deep)))));
    let input = |post_id: &str| OwnPostInput {
        capability_id: id,
        post_id: post_id.into(),
    };
    let out = own_post(&w.d, &social, input("18000000000000007"))
        .await
        .unwrap();
    assert_eq!(
        w.ads.own_post_calls(),
        [("18000000000000007".to_owned(), true)]
    );
    let wire = serde_json::to_value(&out).unwrap();
    assert_eq!(wire["post"]["kind"], "reel");
    assert_eq!(wire["numbers"]["avg_watch_ms"], 6_000);
    assert_eq!(wire["numbers"]["skip_rate_bp"], 3_725);
    // A name the port does not list never goes out.
    assert!(wire["numbers"].get("something_else").is_none());
    // 50 of 2,000 reached saved it; the average watch is 6 s of 15 s.
    assert_eq!(wire["rates"]["saves_per_reach_bp"], 250);
    assert_eq!(wire["rates"]["shares_per_reach_bp"], 50);
    assert_eq!(wire["rates"]["interactions_per_reach_bp"], 520);
    assert!(wire["rates"].get("follows_per_reach_bp").is_none());
    assert_eq!(wire["video"]["duration_ms"], 15_000);
    assert_eq!(wire["video"]["retention_bp"], 4_000);
    assert_eq!(
        wire["video"]["url"],
        "https://scontent.cdninstagram.com/v/reel.mp4?sig=1"
    );
    assert_eq!(wire["unavailable"]["follows"], "not_given");
    // The file's bytes never go out.
    assert!(wire.get("video_head").is_none() && wire["video"].get("head").is_none());

    // A head no length can be read from: the video still answers, without one.
    w.ads.push_own_post(Ok(Some(OwnPostRead::Post(Box::new(reel(
        &[("avg_watch_ms", 6_000)],
        b"not an mp4".to_vec(),
    ))))));
    let out = own_post(&w.d, &social, input("18000000000000007"))
        .await
        .unwrap();
    let video = out.video.unwrap();
    assert_eq!((video.duration_ms, video.retention_bp), (None, None));
    assert!(out.rates.is_empty());

    // A post of another account, a post id that is not one, a platform that reads none, and an
    // agent without the permission.
    w.ads
        .push_own_post(Ok(Some(OwnPostRead::NotTheAccounts(OwnershipCheck {
            owner_id_present: true,
            username_present: false,
            account_ids: 1,
            account_username_present: false,
            identity_read: true,
        }))));
    let e = own_post(&w.d, &social, input("18000000000000007"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "post_not_the_accounts");
    let e = own_post(&w.d, &social, input("../me")).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    let e = own_post(&w.d, &social, input("18000000000000007"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "own_post_not_supported");
    let e = own_post(
        &w.d,
        &agent(&w, &[Permission::InboxWork]),
        input("18000000000000007"),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);

    // A grant without the insights scope still reads the post, and says so to the adapter.
    let basic = instagram(&w, &["instagram_basic"], json!({})).await;
    w.ads.push_own_post(Ok(Some(OwnPostRead::Post(Box::new(reel(
        &[("likes", 4)],
        Vec::new(),
    ))))));
    own_post(
        &w.d,
        &social,
        OwnPostInput {
            capability_id: basic,
            post_id: "18000000000000007".into(),
        },
    )
    .await
    .unwrap();
    assert!(!w.ads.own_post_calls().last().unwrap().1);
}

#[tokio::test]
async fn the_audience_is_read_with_what_the_platform_did_not_give_named() {
    let w = support::world().await;
    let id = instagram(
        &w,
        &["instagram_basic", "instagram_manage_insights"],
        json!({}),
    )
    .await;
    let social = agent(&w, &[Permission::SocialWork]);
    let row = |key: &str, people| AudienceRow {
        key: key.into(),
        people,
    };
    w.ads.push_audience(Ok(Some(AccountAudience {
        followers: vec![AudienceCut {
            by: "age".into(),
            rows: vec![row("25-34", 410), row("18-24", 220)],
        }],
        engaged: Vec::new(),
        online_hours: vec![row("20", 300), row("21", 340)],
        follows: Some(31),
        unfollows: Some(9),
        unavailable: BTreeMap::from([("engaged".into(), Unavailable::NotGiven)]),
    })));
    let out = audience(&w.d, &social, AudienceInput { capability_id: id })
        .await
        .unwrap();
    let wire = serde_json::to_value(&out).unwrap();
    assert_eq!(wire["kind"], "instagram");
    assert_eq!(wire["followers"][0]["by"], "age");
    assert_eq!(
        wire["followers"][0]["rows"][0],
        json!({"key": "25-34", "people": 410})
    );
    assert_eq!(wire["online_hours"][1]["key"], "21");
    assert_eq!((out.follows_30d, out.unfollows_30d), (Some(31), Some(9)));
    assert_eq!(wire["unavailable"]["engaged"], "not_given");

    // A platform that tells none.
    let e = audience(&w.d, &social, AudienceInput { capability_id: id })
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "audience_not_supported");

    // A grant without the insights scope: nothing is asked of the platform, every part named.
    let basic = instagram(&w, &["instagram_basic"], json!({})).await;
    w.ads
        .push_audience(Err(ConnectorError::permanent("never asked")));
    let out = audience(
        &w.d,
        &social,
        AudienceInput {
            capability_id: basic,
        },
    )
    .await
    .unwrap();
    assert_eq!(out.unavailable.len(), 4);
    assert!(
        out.unavailable
            .values()
            .all(|why| *why == Unavailable::PermissionNotGranted)
    );
}

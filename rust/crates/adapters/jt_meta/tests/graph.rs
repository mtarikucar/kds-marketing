//! The Meta adapter against the in-process Graph mock: OAuth, assets, proofs, error mapping,
//! probes, the connection step, publishing, counters, messaging, lead-gen, ads and refresh.

mod support;

use std::sync::Arc;
use std::time::Duration as StdDuration;

use jt_app::ports::connectors::{
    AdBudgetWriter, AppSync, Connector, InsightsReader, InstagramApp, LeadGenFetcher,
    MessagingSender, OAuthApp, OAuthFlow, OAuthProvider, PublishExtras, PublishRequest, Publisher,
    ReelCover, StoryMetrics,
};
use jt_app::ports::message_media::MediaKind;
use jt_connector::{
    ConnectorError, Credential, FACEBOOK_COMMENT_SCOPES, INSTAGRAM_COMMENT_SCOPES, Provider,
};
use jt_meta::{
    ContainerPoll, FACEBOOK_SCOPES, INSTAGRAM_ECHO_FIELD, INSTAGRAM_INSIGHTS_SCOPE,
    INSTAGRAM_MESSAGE_SCOPES, INSTAGRAM_MESSAGES_SCOPE, INSTAGRAM_MESSAGING_FIELDS,
    INSTAGRAM_SCOPES, META_HOSTS, MetaBases, MetaConnector, PAGE_FEED_FIELD, PAGE_LEADGEN_FIELD,
    PAGE_MESSAGING_FIELDS,
};
use jt_outbound::FIXED_HOSTS;
use serde_json::{Value, json};
use support::*;
use time::macros::date;
use time::{Duration, OffsetDateTime};
use url::Url;

const PAGE: &str = "1234567890";
const PAGE_TOKEN: &str = "EAAB-page-1234567890";
const USER_TOKEN: &str = "EAAB-long-test";
const IG: &str = "17841400000000001";
const IG_LOGIN_TOKEN: &str = "IGAA-long-test";
const PHONE: &str = "5555555555";
const WA_TOKEN: &str = "EAAB-wa-test";

fn page_cred() -> Credential {
    Credential::PageToken {
        page_id: PAGE.into(),
        token: PAGE_TOKEN.into(),
    }
}

fn user_cred() -> Credential {
    Credential::OAuth {
        access_token: USER_TOKEN.into(),
        refresh_token: None,
        expires_at: Some(OffsetDateTime::now_utc() + Duration::days(50)),
        scopes: vec!["ads_read".into()],
    }
}

fn ig_login_cred() -> Credential {
    Credential::OAuth {
        access_token: IG_LOGIN_TOKEN.into(),
        refresh_token: None,
        expires_at: Some(OffsetDateTime::now_utc() + Duration::days(50)),
        scopes: INSTAGRAM_SCOPES.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// A WhatsApp credential with a system user's token (no expiry).
fn wa_cred(waba: Option<&str>) -> Credential {
    Credential::WhatsAppCloud {
        phone_number_id: PHONE.into(),
        token: WA_TOKEN.into(),
        waba_id: waba.map(str::to_owned),
        expires_at: None,
    }
}

/// The public fields the use cases hand an adapter for a capability of `kind` holding `account`.
fn public(kind: &str, account: Option<&str>) -> Value {
    let mut p = json!({ "provider": "meta", "kind_key": kind });
    if let Some(account) = account {
        p["external_id"] = json!(account);
    }
    p
}

/// [`public`] of a capability of `kind` holding [`PAGE`], connected through Facebook Login whose
/// grant held `scopes`: the use cases record them with the Page token (`access.scopes`).
fn granted(kind: &str, scopes: &[&str]) -> Value {
    let mut p = public(kind, Some(PAGE));
    p["access"] = json!({ "kind": "page_token", "page_id": PAGE, "app": "meta", "scopes": scopes });
    p
}

/// A Facebook Login user token granted `scopes`.
fn user_cred_granted(scopes: &[&str]) -> Credential {
    Credential::OAuth {
        access_token: USER_TOKEN.into(),
        refresh_token: None,
        expires_at: Some(OffsetDateTime::now_utc() + Duration::days(50)),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// The fields a page is subscribed to with its lead-gen submissions.
fn fields_with_leadgen() -> String {
    format!("{PAGE_MESSAGING_FIELDS},{PAGE_LEADGEN_FIELD}")
}

fn redirect() -> Url {
    Url::parse("https://panel.test/api/connectors/oauth/callback/meta").unwrap()
}

fn kind_of<T: std::fmt::Debug>(r: Result<T, ConnectorError>) -> &'static str {
    r.expect_err("an error").kind()
}

// ---------------------------------------------------------------------------------------------
// Hosts and OAuth
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn hosts_are_the_fixed_meta_hosts() {
    let r = rig().await;
    let fixed: Vec<&str> = FIXED_HOSTS
        .iter()
        .filter(|h| h.connector == "meta")
        .map(|h| h.host)
        .collect();
    assert_eq!(r.meta.hosts(), fixed.as_slice());
    assert_eq!(META_HOSTS, fixed.as_slice());
    assert_eq!(r.meta.provider(), Provider::Meta);
    // The production bases reach exactly those hosts (the dialogs are only for browsers).
    let production = MetaBases::production();
    for base in [
        &production.graph,
        &production.instagram_graph,
        &production.instagram_api,
    ] {
        assert!(fixed.contains(&base.host_str().unwrap()), "{base}");
        assert_eq!(base.scheme(), "https");
    }
}

#[tokio::test]
async fn authorize_urls_carry_scopes_or_config_id() {
    let r = rig().await;
    let pairs = |url: &Url| -> Vec<(String, String)> {
        url.query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    };
    let get = |url: &Url, name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    let fb = r
        .meta
        .authorize_url(&OAuthApp::Meta(meta_app()), &redirect(), "state-1", None)
        .unwrap();
    assert_eq!(fb.host_str(), Some("www.facebook.com"));
    assert_eq!(fb.path(), "/v19.0/dialog/oauth");
    assert_eq!(get(&fb, "client_id").as_deref(), Some(META_APP_ID));
    assert_eq!(
        get(&fb, "redirect_uri").as_deref(),
        Some(redirect().as_str())
    );
    assert_eq!(get(&fb, "state").as_deref(), Some("state-1"));
    assert_eq!(get(&fb, "response_type").as_deref(), Some("code"));
    assert_eq!(get(&fb, "scope"), Some(FACEBOOK_SCOPES.join(",")));
    assert_eq!(
        get(&fb, "scope").unwrap().split(',').collect::<Vec<_>>(),
        vec![
            "pages_show_list",
            "pages_manage_posts",
            "pages_read_engagement",
            "business_management",
            "pages_messaging",
            "pages_manage_metadata",
            "instagram_basic",
            "instagram_manage_messages",
            "instagram_content_publish",
            "whatsapp_business_management",
            "whatsapp_business_messaging",
            "ads_read",
            "read_insights",
            "instagram_manage_insights",
            "leads_retrieval",
            "ads_management",
        ]
    );
    assert_eq!(get(&fb, "config_id"), None);
    assert!(!fb.as_str().contains(META_APP_SECRET));

    // A login configuration replaces the scopes; the app's Graph version is used.
    let mut configured = meta_app();
    configured.login_config_id = Some("cfg-test".into());
    configured.graph_version = Some("v21.0".into());
    let fb = r
        .meta
        .authorize_url(&OAuthApp::Meta(configured), &redirect(), "s", Some("chal"))
        .unwrap();
    assert_eq!(fb.path(), "/v21.0/dialog/oauth");
    assert_eq!(get(&fb, "config_id").as_deref(), Some("cfg-test"));
    assert_eq!(get(&fb, "scope"), None);
    assert_eq!(get(&fb, "code_challenge").as_deref(), Some("chal"));
    assert_eq!(get(&fb, "code_challenge_method").as_deref(), Some("S256"));

    let ig = r
        .meta
        .authorize_url(
            &OAuthApp::Instagram(instagram_app()),
            &redirect(),
            "state-2",
            None,
        )
        .unwrap();
    assert_eq!(ig.host_str(), Some("www.instagram.com"));
    // Kept in the phone's browser, out of the Instagram app, redirects included.
    assert_eq!(ig.path(), "/oauth/authorize/");
    assert_eq!(ig.fragment(), Some("weblink"));
    assert_eq!(
        pairs(&ig),
        vec![
            ("client_id".into(), INSTAGRAM_APP_ID.into()),
            ("redirect_uri".into(), redirect().to_string()),
            ("response_type".into(), "code".into()),
            (
                "scope".into(),
                "instagram_business_basic,instagram_business_content_publish,instagram_business_manage_insights"
                    .into()
            ),
            ("state".into(), "state-2".into()),
        ]
    );
    // The X app is not Meta's: refused, no URL.
    let x = OAuthApp::X(jt_app::ports::connectors::XApp {
        client_id: "x-client".into(),
        client_secret: "x-SECRET".into(),
        ad_scopes: false,
    });
    let e = r
        .meta
        .authorize_url(&x, &redirect(), "state-3", None)
        .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(!e.to_string().contains("x-SECRET"), "{e}");
    assert!(r.mock.recorded().is_empty(), "authorize URLs fetch nothing");
}

#[tokio::test]
async fn facebook_exchange_goes_long_lived_and_reads_granted_scopes() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v19.0/oauth/access_token",
        ok(graph_fixture(m, "oauth_short_token")),
    );
    m.on(
        "GET",
        "/fb/v19.0/oauth/access_token",
        ok(graph_fixture(m, "oauth_long_token")),
    );
    m.on(
        "GET",
        "/fb/v19.0/me/permissions",
        ok(graph_fixture(m, "me_permissions")),
    );
    let before = OffsetDateTime::now_utc();
    let cred = r
        .meta
        .exchange(&OAuthApp::Meta(meta_app()), &redirect(), "code-test", None)
        .await
        .unwrap();
    let Credential::OAuth {
        access_token,
        refresh_token,
        expires_at,
        scopes,
    } = &cred
    else {
        panic!("{cred:?}");
    };
    assert_eq!(access_token, "EAAB-long-test");
    assert_eq!(refresh_token, &None);
    let expires = expires_at.unwrap();
    assert!(expires >= before + Duration::seconds(5_183_944));
    assert!(expires <= OffsetDateTime::now_utc() + Duration::seconds(5_183_944));
    assert_eq!(
        scopes,
        &vec!["pages_show_list".to_owned(), "pages_messaging".to_owned()]
    );

    let calls = m.requests("GET", "/fb/v19.0/oauth/access_token");
    assert_eq!(calls.len(), 2);
    let code = &calls[0];
    assert_eq!(code.param("client_id"), Some(META_APP_ID));
    assert_eq!(code.param("client_secret"), Some(META_APP_SECRET));
    assert_eq!(code.param("redirect_uri"), Some(redirect().as_str()));
    assert_eq!(code.param("code"), Some("code-test"));
    assert_eq!(code.param("grant_type"), None);
    assert_eq!(code.header("authorization"), None);
    let long = &calls[1];
    assert_eq!(long.param("grant_type"), Some("fb_exchange_token"));
    assert_eq!(long.param("fb_exchange_token"), Some("EAAB-short-test"));
    assert_eq!(long.param("client_secret"), Some(META_APP_SECRET));
    assert_graph_auth(
        &m.request("GET", "/fb/v19.0/me/permissions"),
        "EAAB-long-test",
    );

    // A refused code is an `Auth` refusal, its reason without the code or the secret.
    let r = rig().await;
    r.mock.on(
        "GET",
        "/fb/v19.0/oauth/access_token",
        status(
            400,
            json!({ "error": {
                "message": "Invalid verification code format. code=code-bad",
                "type": "OAuthException",
            }}),
        ),
    );
    let e = r
        .meta
        .exchange(&OAuthApp::Meta(meta_app()), &redirect(), "code-bad", None)
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "auth");
    assert!(!e.to_string().contains("code-bad"), "{e}");
    assert!(!e.to_string().contains(META_APP_SECRET), "{e}");
}

#[tokio::test]
async fn instagram_login_exchange_strips_the_fragment_and_goes_long_lived() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/igapi/oauth/access_token",
        ok(graph_fixture(m, "ig_short_token")),
    );
    m.on(
        "GET",
        "/ig/access_token",
        ok(graph_fixture(m, "ig_long_token")),
    );
    let cred = r
        .meta
        .exchange(
            &OAuthApp::Instagram(instagram_app()),
            &redirect(),
            "AQ-code-test#_",
            None,
        )
        .await
        .unwrap();
    let Credential::OAuth {
        access_token,
        scopes,
        expires_at,
        ..
    } = &cred
    else {
        panic!("{cred:?}");
    };
    assert_eq!(access_token, "IGAA-long-test");
    assert_eq!(
        scopes,
        &vec![
            "instagram_business_basic".to_owned(),
            "instagram_business_content_publish".to_owned()
        ]
    );
    assert!(expires_at.unwrap() > OffsetDateTime::now_utc() + Duration::days(59));

    let form = m.request("POST", "/igapi/oauth/access_token").form();
    let field = |name: &str| {
        form.iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(
        field("code"),
        Some("AQ-code-test"),
        "the trailing #_ is stripped"
    );
    assert_eq!(field("client_id"), Some(INSTAGRAM_APP_ID));
    assert_eq!(field("client_secret"), Some(INSTAGRAM_APP_SECRET));
    assert_eq!(field("grant_type"), Some("authorization_code"));
    assert_eq!(field("redirect_uri"), Some(redirect().as_str()));
    let long = m.request("GET", "/ig/access_token");
    assert_eq!(long.param("grant_type"), Some("ig_exchange_token"));
    assert_eq!(long.param("access_token"), Some("IGAA-short-test"));
    assert_eq!(long.param("client_secret"), Some(INSTAGRAM_APP_SECRET));
    assert_eq!(long.param("appsecret_proof"), None);
}

// ---------------------------------------------------------------------------------------------
// Assets
// ---------------------------------------------------------------------------------------------

/// Scripts the mock for a full Facebook Login listing.
fn script_listing(m: &Mock) {
    m.on(
        "GET",
        "/fb/v19.0/me/accounts",
        ok(graph_fixture(m, "me_accounts_1")),
    );
    m.on(
        "GET",
        "/fb/v19.0/me/accounts",
        ok(graph_fixture(m, "me_accounts_2")),
    );
    m.on(
        "GET",
        "/fb/v19.0/1234567890",
        ok(graph_fixture(m, "page_instagram")),
    );
    m.on(
        "GET",
        "/fb/v19.0/1234567891",
        ok(graph_fixture(m, "page_no_instagram")),
    );
    m.on(
        "GET",
        "/fb/v27.0/me/adaccounts",
        ok(graph_fixture(m, "me_adaccounts")),
    );
    m.on(
        "GET",
        "/fb/v19.0/me/businesses",
        ok(graph_fixture(m, "me_businesses")),
    );
    m.on(
        "GET",
        "/fb/v19.0/3333333333/owned_whatsapp_business_accounts",
        ok(graph_fixture(m, "owned_wabas")),
    );
    m.on(
        "GET",
        "/fb/v19.0/4444444444/phone_numbers",
        ok(graph_fixture(m, "phone_numbers")),
    );
}

#[tokio::test]
async fn list_assets_composes_pages_instagram_ads_and_whatsapp() {
    let r = rig().await;
    script_listing(&r.mock);
    let user = user_cred();
    let assets = r.meta.list_assets(&user).await.unwrap();
    let listed: Vec<(&str, &str, &str)> = assets
        .iter()
        .map(|a| (a.kind_key.as_str(), a.external_id.as_str(), a.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("facebook_page", "1234567890", "Test Kahve"),
            ("messenger", "1234567890", "Test Kahve"),
            ("instagram", IG, "test.kahve"),
            ("instagram_dm", IG, "test.kahve"),
            ("facebook_page", "1234567891", "Test Çay"),
            ("messenger", "1234567891", "Test Çay"),
            // Only the active ad account, by its number without act_.
            ("meta_ads", "1111111111", "Test Reklam"),
            ("whatsapp_cloud", PHONE, "Test Kahve"),
        ]
    );
    // Pages and their Instagram accounts carry the Page token; ads the user credential;
    // WhatsApp the user token with its account.
    for asset in &assets[..4] {
        assert_eq!(asset.credential, page_cred(), "{asset:?}");
    }
    assert_eq!(assets[6].credential, user);
    // The WhatsApp number carries the user's token and so its expiry (renewed like it).
    assert_eq!(assets[7].credential, {
        let Credential::OAuth {
            access_token,
            expires_at,
            ..
        } = &user
        else {
            unreachable!()
        };
        Credential::WhatsAppCloud {
            phone_number_id: PHONE.into(),
            token: access_token.clone(),
            waba_id: Some("4444444444".into()),
            expires_at: *expires_at,
        }
    });
    assert_eq!(
        assets[2].public,
        json!({ "username": "test.kahve", "page_id": PAGE, "login": "facebook" })
    );
    assert_eq!(assets[6].public["currency"], "TRY");
    assert_eq!(assets[7].public["quality_rating"], "GREEN");
    // No public fact carries a token.
    let shown = serde_json::to_string(&assets.iter().map(|a| a.public_facts()).collect::<Vec<_>>())
        .unwrap();
    assert!(!shown.contains("EAAB"), "{shown}");

    // The Instagram lookup used each page's own token.
    assert_graph_auth(&r.mock.request("GET", "/fb/v19.0/1234567890"), PAGE_TOKEN);
    assert_graph_auth(
        &r.mock.request("GET", "/fb/v19.0/1234567891"),
        "EAAB-page-1234567891",
    );
}

#[tokio::test]
async fn list_assets_skips_what_the_user_did_not_grant() {
    let r = rig().await;
    let m = &r.mock;
    m.on("GET", "/fb/v19.0/me/accounts", ok(json!({ "data": [] })));
    m.on(
        "GET",
        "/fb/v27.0/me/adaccounts",
        status(403, graph_fixture(m, "error_permission")),
    );
    m.on(
        "GET",
        "/fb/v19.0/me/businesses",
        status(403, graph_fixture(m, "error_permission")),
    );
    assert!(r.meta.list_assets(&user_cred()).await.unwrap().is_empty());

    // An expired token fails the listing instead.
    let r = rig().await;
    r.mock.on(
        "GET",
        "/fb/v19.0/me/accounts",
        status(400, graph_fixture(&r.mock, "error_token_expired")),
    );
    assert_eq!(kind_of(r.meta.list_assets(&user_cred()).await), "auth");
    // A Page token lists nothing.
    assert_eq!(kind_of(r.meta.list_assets(&page_cred()).await), "permanent");
}

#[tokio::test]
async fn list_assets_for_an_instagram_login_token() {
    let r = rig().await;
    r.mock
        .on("GET", "/ig/me", ok(graph_fixture(&r.mock, "ig_me")));
    let cred = ig_login_cred();
    let assets = r.meta.list_assets(&cred).await.unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].kind_key, "instagram");
    assert_eq!(assets[0].external_id, "17841400000000009");
    assert_eq!(assets[0].name, "test.studio");
    assert_eq!(assets[0].credential, cred);
    assert_eq!(
        assets[0].public,
        json!({ "username": "test.studio", "login": "instagram" })
    );
    let me = r.mock.request("GET", "/ig/me");
    assert_eq!(me.bearer(), Some(IG_LOGIN_TOKEN));
    assert_eq!(me.param("fields"), Some("user_id,username"));
}

// ---------------------------------------------------------------------------------------------
// appsecret_proof
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn appsecret_proof_present_on_every_call_including_paging() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v27.0/act_1111111111",
        ok(json!({"account_id":"1111111111","currency":"TRY","timezone_name":"Europe/Istanbul"})),
    );
    script_listing(m);
    m.on(
        "GET",
        "/fb/v27.0/act_1111111111/insights",
        ok(graph_fixture(m, "ads_insights_1")),
    );
    m.on(
        "GET",
        "/fb/v27.0/act_1111111111/insights",
        ok(graph_fixture(m, "ads_insights_2")),
    );
    r.meta.list_assets(&user_cred()).await.unwrap();
    let rows = r
        .meta
        .insights(
            &user_cred(),
            &public("meta_ads", Some("1111111111")),
            date!(2026 - 10 - 01),
            date!(2026 - 10 - 02),
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);

    let recorded = m.recorded();
    // Both paged reads followed their next link.
    assert_eq!(m.requests("GET", "/fb/v19.0/me/accounts").len(), 2);
    assert_eq!(
        m.requests("GET", "/fb/v27.0/act_1111111111/insights").len(),
        2
    );
    let graph: Vec<_> = recorded
        .iter()
        .filter(|r| r.path.starts_with("/fb/"))
        .collect();
    assert_eq!(graph.len(), recorded.len());
    for call in graph {
        let token = call
            .bearer()
            .expect("every Graph call here carries a token");
        // The token travels in the header only, with its proof (the paging link's stale proof
        // and access_token replaced).
        assert_graph_auth(call, token);
    }
    // The followed links kept their cursors.
    let second = &m.requests("GET", "/fb/v19.0/me/accounts")[1];
    assert_eq!(second.param("after"), Some("QVFTEST2"));
    let second = &m.requests("GET", "/fb/v27.0/act_1111111111/insights")[1];
    assert_eq!(second.param("after"), Some("MQZDZD"));
}

#[tokio::test]
async fn a_paging_link_to_another_origin_is_not_followed() {
    let r = rig().await;
    r.mock.on(
        "GET",
        "/fb/v19.0/me/accounts",
        ok(json!({ "data": [], "paging": { "next": "https://elsewhere.test/v19.0/me/accounts" } })),
    );
    assert_eq!(kind_of(r.meta.list_assets(&user_cred()).await), "permanent");
    assert_eq!(r.mock.recorded().len(), 1);
}

#[tokio::test]
async fn no_appsecret_proof_on_instagram_graph() {
    let r = rig().await;
    let m = &r.mock;
    m.on("GET", "/ig/me", ok(graph_fixture(m, "ig_me")));
    m.on(
        "POST",
        "/ig/17841400000000009/media",
        ok(json!({ "id": "9100000000" })),
    );
    m.on(
        "GET",
        "/ig/9100000000",
        ok(json!({ "status_code": "FINISHED", "id": "9100000000" })),
    );
    m.on(
        "POST",
        "/ig/17841400000000009/media_publish",
        ok(json!({ "id": "9200000000" })),
    );
    m.on(
        "GET",
        "/ig/9200000000",
        ok(json!({ "permalink": "https://www.instagram.com/p/TEST/" })),
    );
    m.on(
        "GET",
        "/ig/9200000000/insights",
        ok(json!({ "data": [ { "name": "reach", "values": [ { "value": 12 } ] } ] })),
    );
    let cred = ig_login_cred();
    let p = public("instagram", Some("17841400000000009"));
    assert!(r.meta.probe(&cred, &p).await.ok);
    r.meta
        .publish(
            &cred,
            &p,
            &PublishRequest {
                alt_texts: Vec::new(),
                ai_generated: false,
                text: "Merhaba".into(),
                media_urls: vec![Url::parse("https://cdn.test/a.jpg").unwrap()],
                link: None,
                media: vec![],
                privacy: None,
                tiktok: None,
                format: None,
                media_mimes: vec![],
                extras: Default::default(),
                cover: None,
                trial: false,
            },
        )
        .await
        .unwrap();
    r.meta.post_metrics(&cred, &p, "9200000000").await.unwrap();
    let recorded = m.recorded();
    assert!(recorded.len() >= 6);
    for call in recorded {
        assert!(call.path.starts_with("/ig/"), "{}", call.line());
        assert_eq!(call.param("appsecret_proof"), None, "{}", call.line());
        assert_eq!(call.param("access_token"), None, "{}", call.line());
        assert_eq!(call.bearer(), Some(IG_LOGIN_TOKEN), "{}", call.line());
    }
}

// ---------------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn error_mapping_table() {
    let r = rig().await;
    let m = &r.mock;
    let cred = page_cred();
    let fetch = || r.meta.fetch(&cred, "6666666666");
    let path = "/fb/v19.0/6666666666";
    for (reply, expected) in [
        (status(400, graph_fixture(m, "error_token_expired")), "auth"),
        (status(401, json!({})), "auth"),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "message": "m" } }),
            ),
            "auth",
        ),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "code": 100, "error_subcode": 458 } }),
            ),
            "auth",
        ),
        (
            status(403, graph_fixture(m, "error_permission")),
            "permission",
        ),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "code": 10 } }),
            ),
            "permission",
        ),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "code": 3 } }),
            ),
            "permission",
        ),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "code": 803 } }),
            ),
            "permission",
        ),
        (status(400, graph_fixture(m, "error_throttle")), "throttle"),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "code": 17 } }),
            ),
            "throttle",
        ),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "code": 32 } }),
            ),
            "throttle",
        ),
        (
            status(
                400,
                json!({ "error": { "type": "OAuthException", "code": 613 } }),
            ),
            "throttle",
        ),
        (status(500, graph_fixture(m, "error_unknown")), "transient"),
        (raw(502, "<html>Bad gateway</html>"), "transient"),
        (raw(503, ""), "transient"),
        (raw(400, "<html>nope</html>"), "permanent"),
        (raw(200, "not json"), "permanent"),
        (
            status(400, graph_fixture(m, "error_invalid_parameter")),
            "permanent",
        ),
        (status(404, json!({})), "permanent"),
        (
            ok(json!({ "error": { "type": "OAuthException", "code": 190 } })),
            "auth",
        ),
    ] {
        m.set("GET", path, reply.clone());
        let got = kind_of(fetch().await);
        assert_eq!(got, expected, "{} {}", reply.status, reply.body);
    }

    // A reason names the Graph error and never holds a token or the app secret.
    m.set(
        "GET",
        path,
        status(
            400,
            json!({ "error": {
                "message": format!("Bad token access_token={PAGE_TOKEN} proof"),
                "type": "OAuthException", "code": 190, "error_subcode": 460,
            }}),
        ),
    );
    let e = fetch().await.unwrap_err();
    let reason = e.reason().unwrap();
    assert!(
        reason.starts_with("HTTP 400 OAuthException (#190/460): "),
        "{reason}"
    );
    assert!(!reason.contains(PAGE_TOKEN), "{reason}");

    // A transport failure (nothing listening) is transient.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    let egress = Arc::new(
        jt_outbound::Egress::new(FIXED_HOSTS).with_test_hosts([("meta", addr.to_string())]),
    );
    let dead = MetaConnector::new(
        egress,
        MetaBases {
            graph: Url::parse(&format!("http://{addr}/fb")).unwrap(),
            ..MetaBases::production()
        },
        Arc::new(TestApps::default()),
    );
    assert_eq!(
        kind_of(dead.fetch(&page_cred(), "6666666666").await),
        "transient"
    );
    // A host outside the meta tier is refused without a call, as a permanent error.
    let elsewhere = MetaConnector::new(
        egress_only_fixed(),
        bases(&r.mock),
        Arc::new(TestApps::default()),
    );
    assert_eq!(
        kind_of(elsewhere.fetch(&page_cred(), "6666666666").await),
        "permanent"
    );
}

/// The production fixed tier alone: the mock is not allowed.
fn egress_only_fixed() -> Arc<jt_outbound::Egress> {
    Arc::new(jt_outbound::Egress::new(FIXED_HOSTS))
}

#[tokio::test]
async fn throttle_carries_retry_after() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/6666666666";
    let wait = |e: ConnectorError| match e {
        ConnectorError::Throttle { retry_after } => retry_after,
        other => panic!("expected a throttle, got {other:?}"),
    };
    m.set(
        "GET",
        path,
        status(400, graph_fixture(m, "error_throttle")).with_header("retry-after", "120"),
    );
    let e = r.meta.fetch(&page_cred(), "6666666666").await.unwrap_err();
    assert_eq!(wait(e), Some(Duration::seconds(120)));

    m.set(
        "GET",
        path,
        status(400, json!({ "error": { "code": 32, "type": "OAuthException" } })).with_header(
            "x-business-use-case-usage",
            r#"{"1234567890":[{"type":"pages","call_count":100,"total_cputime":10,"total_time":10,"estimated_time_to_regain_access":5}]}"#,
        ),
    );
    let e = r.meta.fetch(&page_cred(), "6666666666").await.unwrap_err();
    assert_eq!(wait(e), Some(Duration::minutes(5)));

    m.set("GET", path, status(429, json!({})));
    let e = r.meta.fetch(&page_cred(), "6666666666").await.unwrap_err();
    assert_eq!(wait(e), None);
}

#[tokio::test]
async fn graph_version_and_secret_come_from_the_meta_app_at_call_time() {
    let mut apps = TestApps::default();
    apps.meta.as_mut().unwrap().graph_version = Some("v21.0".into());
    let r = rig_with(apps).await;
    r.mock.on(
        "GET",
        "/fb/v21.0/6666666666",
        ok(graph_fixture(&r.mock, "leadgen")),
    );
    r.meta.fetch(&page_cred(), "6666666666").await.unwrap();
    assert_graph_auth(&r.mock.request("GET", "/fb/v21.0/6666666666"), PAGE_TOKEN);

    // Without a Meta app, no Graph call is made; an Instagram Login token still works.
    let r = rig_with(TestApps {
        meta: None,
        ..TestApps::default()
    })
    .await;
    assert_eq!(
        kind_of(r.meta.fetch(&page_cred(), "6666666666").await),
        "permanent"
    );
    let probe = r
        .meta
        .probe(&page_cred(), &public("facebook_page", None))
        .await;
    assert_eq!(probe.error.unwrap().kind(), "permanent");
    assert!(r.mock.recorded().is_empty());
    r.mock
        .on("GET", "/ig/me", ok(graph_fixture(&r.mock, "ig_me")));
    assert!(
        r.meta
            .probe(&ig_login_cred(), &public("instagram", None))
            .await
            .ok
    );
    // A NetGSM credential is never sent anywhere.
    let netgsm = Credential::NetgsmSms {
        usercode: "8500000000".into(),
        password: "pw-test".into(),
        msgheader: "TEST".into(),
    };
    let probe = r.meta.probe(&netgsm, &public("facebook_page", None)).await;
    assert_eq!(probe.error.unwrap().kind(), "permanent");
    assert_eq!(r.mock.recorded().len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Probes and the connection step
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn probe_returns_account_id_per_kind() {
    let r = rig().await;
    let m = &r.mock;
    // A Page token reads itself as /me, whatever the credential says its page is.
    m.on(
        "GET",
        "/fb/v19.0/me",
        ok(json!({ "id": PAGE, "name": "Test Kahve" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/me/subscribed_apps",
        ok(json!({ "data": [ { "id": META_APP_ID, "name": "Jeeta", "subscribed_fields": ["messages"] } ] })),
    );
    let lying = Credential::PageToken {
        page_id: "9999999999".into(),
        token: PAGE_TOKEN.into(),
    };
    for kind in ["facebook_page", "messenger"] {
        let p = r
            .meta
            .probe(&lying, &public(kind, Some("9999999999")))
            .await;
        assert!(p.ok, "{p:?}");
        assert_eq!(
            p.facts,
            json!({ "account_id": PAGE, "name": "Test Kahve", "subscribed": true }),
            "{kind}"
        );
    }
    for read in m.requests("GET", "/fb/v19.0/me") {
        assert_eq!(read.param("fields"), Some("id,name"));
        assert_graph_auth(&read, PAGE_TOKEN);
    }

    // Instagram through the page: the account linked to the token's own page.
    let r2 = rig().await;
    r2.mock.on(
        "GET",
        "/fb/v19.0/me",
        ok(json!({ "id": PAGE, "instagram_business_account": { "id": IG, "username": "test.kahve" } })),
    );
    for kind in ["instagram", "instagram_dm"] {
        let p = r2.meta.probe(&page_cred(), &public(kind, Some(IG))).await;
        assert_eq!(
            p.facts,
            json!({ "account_id": IG, "username": "test.kahve", "page_id": PAGE }),
            "{kind}"
        );
    }
    assert_eq!(
        r2.mock.requests("GET", "/fb/v19.0/me")[0].param("fields"),
        Some("id,instagram_business_account{id,username}")
    );

    // An Instagram Login token: its own account on graph.instagram.com.
    r2.mock
        .on("GET", "/ig/me", ok(graph_fixture(&r2.mock, "ig_me")));
    let p = r2
        .meta
        .probe(&ig_login_cred(), &public("instagram", None))
        .await;
    assert_eq!(
        p.facts,
        json!({ "account_id": "17841400000000009", "username": "test.studio", "insights": true })
    );

    // WhatsApp: the number as Graph names it, read with its token.
    r2.mock.on(
        "GET",
        "/fb/v19.0/5555555555",
        ok(json!({ "id": PHONE, "verified_name": "Test Kahve", "quality_rating": "GREEN", "display_phone_number": "+90 555 000 00 00" })),
    );
    let p = r2
        .meta
        .probe(&wa_cred(None), &public("whatsapp_cloud", Some(PHONE)))
        .await;
    assert_eq!(p.facts["account_id"], PHONE);
    assert_eq!(p.facts["quality_rating"], "GREEN");
    let read = r2.mock.request("GET", "/fb/v19.0/5555555555");
    assert_graph_auth(&read, WA_TOKEN);
    assert_eq!(
        read.param("fields"),
        Some("id,verified_name,quality_rating,display_phone_number")
    );

    // Meta Ads: the ad account's number without act_, by the act_ node.
    r2.mock.on(
        "GET",
        "/fb/v27.0/act_1111111111",
        ok(json!({ "id": "act_1111111111", "account_id": "1111111111", "name": "Test Reklam", "account_status": 1, "currency": "TRY" })),
    );
    let p = r2
        .meta
        .probe(&user_cred(), &public("meta_ads", Some("act_1111111111")))
        .await;
    assert_eq!(
        p.facts,
        json!({ "account_id": "1111111111", "name": "Test Reklam", "account_status": 1, "currency": "TRY" })
    );
    // Without an account named, the token's only active ad account.
    r2.mock.on(
        "GET",
        "/fb/v27.0/me/adaccounts",
        ok(graph_fixture(&r2.mock, "me_adaccounts")),
    );
    let p = r2.meta.probe(&user_cred(), &public("meta_ads", None)).await;
    assert_eq!(p.facts["account_id"], "1111111111");

    // A plain user token: the user, as /me says.
    let r3 = rig().await;
    r3.mock.on(
        "GET",
        "/fb/v19.0/me",
        ok(json!({ "id": "1010101010", "name": "Test Kullanıcı" })),
    );
    r3.mock.on(
        "GET",
        "/fb/v19.0/me/subscribed_apps",
        status(400, graph_fixture(&r3.mock, "error_invalid_parameter")),
    );
    let p = r3
        .meta
        .probe(&user_cred(), &public("review_facebook", None))
        .await;
    assert_eq!(
        p.facts,
        json!({ "account_id": "1010101010", "name": "Test Kullanıcı" })
    );
    // A page probe whose subscription list cannot be read still succeeds, without the fact.
    let p = r3
        .meta
        .probe(&user_cred(), &public("messenger", None))
        .await;
    assert!(p.ok);
    assert!(p.facts.get("subscribed").is_none(), "{}", p.facts);
}

#[tokio::test]
async fn probe_failures_are_results() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v19.0/me",
        status(400, graph_fixture(m, "error_token_expired")),
    );
    let p = r
        .meta
        .probe(&page_cred(), &public("facebook_page", Some(PAGE)))
        .await;
    assert!(!p.ok);
    assert_eq!(p.error.as_ref().unwrap().kind(), "auth");
    assert_eq!(p.facts, json!({}));

    // A page with no linked Instagram account cannot be an Instagram capability.
    let r = rig().await;
    r.mock.on("GET", "/fb/v19.0/me", ok(json!({ "id": PAGE })));
    let p = r
        .meta
        .probe(&page_cred(), &public("instagram", Some(IG)))
        .await;
    assert_eq!(p.error.unwrap().kind(), "permanent");
    // Two ad accounts and none named: the probe cannot choose.
    r.mock.on(
        "GET",
        "/fb/v27.0/me/adaccounts",
        ok(json!({ "data": [
            { "account_id": "1", "account_status": 1 }, { "account_id": "2", "account_status": 1 }
        ]})),
    );
    let p = r.meta.probe(&user_cred(), &public("meta_ads", None)).await;
    assert_eq!(p.error.unwrap().kind(), "permanent");
}

#[tokio::test]
async fn on_connected_subscribes_page_fields() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/1234567890/subscribed_apps",
        ok(json!({ "success": true })),
    );
    for kind in ["facebook_page", "messenger", "instagram_dm"] {
        let facts = r
            .meta
            .on_connected(&page_cred(), &public(kind, Some(PAGE)))
            .await
            .unwrap();
        assert_eq!(
            facts,
            json!({ "subscribed": true, "leadgen": false }),
            "{kind}"
        );
    }
    let calls = m.requests("POST", "/fb/v19.0/1234567890/subscribed_apps");
    assert_eq!(calls.len(), 3);
    for call in &calls {
        assert_eq!(call.param("subscribed_fields"), Some(PAGE_MESSAGING_FIELDS));
        assert_graph_auth(call, PAGE_TOKEN);
    }
    assert_eq!(
        PAGE_MESSAGING_FIELDS,
        "messages,message_echoes,messaging_postbacks,message_reactions"
    );
    assert_eq!(PAGE_LEADGEN_FIELD, "leadgen");
    // Kinds without a connection step do nothing.
    m.clear();
    for (cred, kind) in [
        (page_cred(), "instagram"),
        (user_cred(), "meta_ads"),
        (ig_login_cred(), "instagram"),
    ] {
        assert_eq!(
            r.meta
                .on_connected(&cred, &public(kind, None))
                .await
                .unwrap(),
            Value::Null
        );
    }
    assert!(m.recorded().is_empty());
    // A refused subscription is the error (the use case records it, never fatal).
    m.set(
        "POST",
        "/fb/v19.0/1234567890/subscribed_apps",
        status(403, graph_fixture(m, "error_permission")),
    );
    let e = r
        .meta
        .on_connected(&page_cred(), &public("messenger", Some(PAGE)))
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permission");
}

#[tokio::test]
async fn on_connected_subscribes_leadgen_only_when_the_grant_holds_leads_retrieval() {
    let r = rig().await;
    let m = &r.mock;
    let page = "/fb/v19.0/1234567890/subscribed_apps";
    let me = "/fb/v19.0/me/subscribed_apps";
    for path in [page, me] {
        m.on("POST", path, ok(json!({ "success": true })));
    }
    let leads = ["pages_messaging", "leads_retrieval"];
    let mut stale_asset = public("messenger", Some(PAGE));
    stale_asset["asset"] = json!({ "page_id": PAGE, "granted_scopes": leads });
    for (cred, p, path, leadgen) in [
        // A Page token: the scopes of the grant it came from, recorded with it.
        (page_cred(), granted("messenger", &leads), page, true),
        (page_cred(), granted("facebook_page", &leads), page, true),
        (page_cred(), granted("instagram_dm", &leads), page, true),
        (
            page_cred(),
            granted("messenger", &["pages_messaging"]),
            page,
            false,
        ),
        // A pasted Page token: its grant is not known. An earlier connection's asset facts
        // outlive the token they came with, so they are not its grant.
        (page_cred(), public("messenger", Some(PAGE)), page, false),
        (page_cred(), stale_asset, page, false),
        // A Facebook Login token: its own scopes decide, whatever is recorded beside it.
        (
            user_cred_granted(&leads),
            public("messenger", None),
            me,
            true,
        ),
        (user_cred(), public("messenger", None), me, false),
        (user_cred(), granted("messenger", &leads), me, false),
    ] {
        m.clear();
        let facts = r.meta.on_connected(&cred, &p).await.unwrap();
        assert_eq!(
            facts,
            json!({ "subscribed": true, "leadgen": leadgen }),
            "{p}"
        );
        let call = m.request("POST", path);
        let fields = if leadgen {
            fields_with_leadgen()
        } else {
            PAGE_MESSAGING_FIELDS.to_owned()
        };
        assert_eq!(
            call.param("subscribed_fields"),
            Some(fields.as_str()),
            "{p}"
        );
        assert_graph_auth(&call, if path == page { PAGE_TOKEN } else { USER_TOKEN });
    }
}

#[tokio::test]
async fn on_connected_subscribes_the_messaging_fields_alone_when_leadgen_is_refused() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/1234567890/subscribed_apps";
    let p = granted("messenger", &["pages_messaging", "leads_retrieval"]);
    // Meta refuses the whole subscription for the lead-gen field (seen live: HTTP 403, #200), and
    // accepts the messaging fields asked again without it.
    m.on(
        "POST",
        path,
        status(403, graph_fixture(m, "error_leadgen_permission")),
    );
    m.on("POST", path, ok(json!({ "success": true })));
    let facts = r.meta.on_connected(&page_cred(), &p).await.unwrap();
    assert_eq!(facts, json!({ "subscribed": true, "leadgen": false }));
    let calls = m.requests("POST", path);
    let fields: Vec<Option<&str>> = calls.iter().map(|c| c.param("subscribed_fields")).collect();
    let with_leadgen = fields_with_leadgen();
    assert_eq!(
        fields,
        [Some(with_leadgen.as_str()), Some(PAGE_MESSAGING_FIELDS)]
    );
    for call in &calls {
        assert_graph_auth(call, PAGE_TOKEN);
    }

    // Asked again once only: when the messaging fields are refused in turn, that is the error.
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        path,
        status(403, graph_fixture(m, "error_leadgen_permission")),
    );
    m.on(
        "POST",
        path,
        status(403, graph_fixture(m, "error_permission")),
    );
    let e = r.meta.on_connected(&page_cred(), &p).await.unwrap_err();
    assert_eq!(e.kind(), "permission");
    assert!(e.reason().unwrap().contains("pages_messaging"), "{e}");
    assert_eq!(m.requests("POST", path).len(), 2);
    // A refusal naming the lead-gen field again is not followed by a third request.
    m.set(
        "POST",
        path,
        status(403, graph_fixture(m, "error_leadgen_permission")),
    );
    m.clear();
    let e = r.meta.on_connected(&page_cred(), &p).await.unwrap_err();
    assert_eq!(e.kind(), "permission");
    assert_eq!(m.requests("POST", path).len(), 2);
}

#[tokio::test]
async fn on_connected_keeps_every_other_failure_of_the_subscription() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/1234567890/subscribed_apps";
    let leads = granted("facebook_page", &["pages_messaging", "leads_retrieval"]);
    let without = granted("facebook_page", &["pages_messaging"]);
    for (p, reply, kind, reason) in [
        // Another permission is missing: dropping the lead-gen field would not help.
        (
            &leads,
            status(403, graph_fixture(m, "error_permission")),
            "permission",
            Some(
                "HTTP 403 OAuthException (#200): (#200) Requires pages_messaging permission to manage the object",
            ),
        ),
        (
            &leads,
            status(400, graph_fixture(m, "error_token_expired")),
            "auth",
            None,
        ),
        (
            &leads,
            status(400, graph_fixture(m, "error_invalid_parameter")),
            "permanent",
            None,
        ),
        (
            &leads,
            ok(json!({ "success": false })),
            "permanent",
            Some("the page subscription was not accepted"),
        ),
        // The lead-gen field was not asked for: a refusal naming it is the error, not asked again.
        (
            &without,
            status(403, graph_fixture(m, "error_leadgen_permission")),
            "permission",
            None,
        ),
    ] {
        m.set("POST", path, reply);
        m.clear();
        let e = r.meta.on_connected(&page_cred(), p).await.unwrap_err();
        assert_eq!(e.kind(), kind, "{e}");
        if let Some(reason) = reason {
            assert_eq!(e.reason(), Some(reason));
        }
        assert_eq!(m.requests("POST", path).len(), 1, "asked once: {e}");
    }
}

#[tokio::test]
async fn on_connected_subscribes_and_registers_whatsapp_best_effort() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/4444444444/subscribed_apps",
        ok(json!({ "success": true })),
    );
    m.on(
        "POST",
        "/fb/v19.0/5555555555/register",
        ok(json!({ "success": true })),
    );
    m.on(
        "GET",
        "/fb/v19.0/5555555555",
        ok(json!({ "id": PHONE, "is_on_biz_app": false, "platform_type": "CLOUD_API" })),
    );
    let facts = r
        .meta
        .on_connected(
            &wa_cred(Some("4444444444")),
            &public("whatsapp_cloud", Some(PHONE)),
        )
        .await
        .unwrap();
    assert_eq!(
        facts,
        json!({
            "subscribed": true,
            "callback_override": true,
            "on_business_app": false,
            "registered": true,
        })
    );
    let register = m.request("POST", "/fb/v19.0/5555555555/register");
    assert_eq!(
        register.json(),
        json!({ "messaging_product": "whatsapp", "pin": "000000" })
    );
    assert_graph_auth(&register, WA_TOKEN);
    // The plain subscription first, then the override to this instance's own hook, with its
    // verify token, as form fields.
    let subscriptions = m.requests("POST", "/fb/v19.0/4444444444/subscribed_apps");
    assert_eq!(subscriptions.len(), 2, "{subscriptions:#?}");
    assert_eq!(subscriptions[0].json(), json!({}));
    assert_eq!(
        subscriptions[1].form(),
        vec![
            (
                "override_callback_uri".to_owned(),
                "https://panel.test/hooks/meta".to_owned()
            ),
            ("verify_token".to_owned(), "verify-test".to_owned()),
        ]
    );
    for subscription in &subscriptions {
        assert_graph_auth(subscription, WA_TOKEN);
    }
    let asked = m.request("GET", "/fb/v19.0/5555555555");
    assert_eq!(asked.param("fields"), Some("is_on_biz_app,platform_type"));
    assert_graph_auth(&asked, WA_TOKEN);

    // Without the account's id there is nothing to subscribe nor to override; a number Graph
    // says nothing about is registered, and a refused registration is a fact.
    let r = rig().await;
    r.mock.on(
        "POST",
        "/fb/v19.0/5555555555/register",
        status(400, json!({ "error": { "code": 133_005, "type": "OAuthException", "message": "pin mismatch" } })),
    );
    let facts = r
        .meta
        .on_connected(&wa_cred(None), &public("whatsapp_cloud", Some(PHONE)))
        .await
        .unwrap();
    assert_eq!(
        facts,
        json!({
            "subscribed": false,
            "callback_override": false,
            "on_business_app": null,
            "registered": false,
        })
    );
    assert_eq!(r.mock.recorded().len(), 2);
}

/// A number on the WhatsApp Business app is never registered (Meta's onboarding page: skip the
/// registration), whether Graph says it is on the app or it was connected through the app's
/// sign-in; a refused override leaves the subscription standing.
#[tokio::test]
async fn on_connected_never_registers_a_number_on_the_business_app() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/4444444444/subscribed_apps",
        ok(json!({ "success": true })),
    );
    m.on(
        "POST",
        "/fb/v19.0/4444444444/subscribed_apps",
        status(400, json!({ "error": { "code": 100, "type": "OAuthException", "message": "(#100) Invalid parameter" } })),
    );
    m.on(
        "GET",
        "/fb/v19.0/5555555555",
        ok(json!({ "id": PHONE, "is_on_biz_app": true, "platform_type": "CLOUD_API" })),
    );
    let facts = r
        .meta
        .on_connected(
            &wa_cred(Some("4444444444")),
            &public("whatsapp_cloud", Some(PHONE)),
        )
        .await
        .unwrap();
    assert_eq!(
        facts,
        json!({
            "subscribed": true,
            "callback_override": false,
            "on_business_app": true,
            "registered": false,
        })
    );
    assert!(
        m.requests("POST", "/fb/v19.0/5555555555/register")
            .is_empty()
    );

    // Connected through the business app's sign-in: not registered, though Graph tells nothing.
    let r = rig().await;
    r.mock.on(
        "POST",
        "/fb/v19.0/4444444444/subscribed_apps",
        ok(json!({ "success": true })),
    );
    let mut through_app = public("whatsapp_cloud", Some(PHONE));
    through_app["asset"] =
        json!({ "waba_id": "4444444444", "onboarding": "whatsapp_business_app" });
    let facts = r
        .meta
        .on_connected(&wa_cred(Some("4444444444")), &through_app)
        .await
        .unwrap();
    assert_eq!(facts["registered"], false);
    assert_eq!(facts["on_business_app"], Value::Null);
    assert!(
        r.mock
            .requests("POST", "/fb/v19.0/5555555555/register")
            .is_empty()
    );
}

/// Meta's explicit answer wins over how the number was connected: a number Graph says is not on
/// the business app is registered, though it came through the app's sign-in.
#[tokio::test]
async fn on_connected_registers_a_number_graph_says_is_not_on_the_app() {
    let r = rig().await;
    r.mock.on(
        "POST",
        "/fb/v19.0/4444444444/subscribed_apps",
        ok(json!({ "success": true })),
    );
    r.mock.on(
        "GET",
        "/fb/v19.0/5555555555",
        ok(json!({ "id": PHONE, "is_on_biz_app": false, "platform_type": "CLOUD_API" })),
    );
    r.mock.on(
        "POST",
        "/fb/v19.0/5555555555/register",
        ok(json!({ "success": true })),
    );
    let mut through_app = public("whatsapp_cloud", Some(PHONE));
    through_app["asset"] =
        json!({ "waba_id": "4444444444", "onboarding": "whatsapp_business_app" });
    let facts = r
        .meta
        .on_connected(&wa_cred(Some("4444444444")), &through_app)
        .await
        .unwrap();
    assert_eq!(facts["on_business_app"], false);
    assert_eq!(facts["registered"], true);
    assert_eq!(
        r.mock
            .requests("POST", "/fb/v19.0/5555555555/register")
            .len(),
        1
    );
}

/// The override needs a public base URL and a verify token: without either, the WABA keeps the
/// app's callback.
#[tokio::test]
async fn on_connected_overrides_nothing_without_a_verify_token() {
    let mut apps = TestApps::default();
    if let Some(meta) = apps.meta.as_mut() {
        meta.verify_token = "  ".into();
    }
    let r = rig_with(apps).await;
    r.mock.on(
        "POST",
        "/fb/v19.0/4444444444/subscribed_apps",
        ok(json!({ "success": true })),
    );
    let facts = r
        .meta
        .on_connected(
            &wa_cred(Some("4444444444")),
            &public("whatsapp_cloud", Some(PHONE)),
        )
        .await
        .unwrap();
    assert_eq!(facts["subscribed"], true);
    assert_eq!(facts["callback_override"], false);
    assert_eq!(
        r.mock
            .requests("POST", "/fb/v19.0/4444444444/subscribed_apps")
            .len(),
        1
    );
}

// ---------------------------------------------------------------------------------------------
// Publishing
// ---------------------------------------------------------------------------------------------

fn post(text: &str, media: &[&str], link: Option<&str>) -> PublishRequest {
    PublishRequest {
        alt_texts: Vec::new(),
        ai_generated: false,
        text: text.into(),
        media_urls: media.iter().map(|m| Url::parse(m).unwrap()).collect(),
        link: link.map(|l| Url::parse(l).unwrap()),
        media: vec![],
        privacy: None,
        tiktok: None,
        format: None,
        media_mimes: vec![],
        extras: Default::default(),
        cover: None,
        trial: false,
    }
}

#[tokio::test]
async fn facebook_publish_feed_photos_and_video() {
    let r = rig().await;
    let m = &r.mock;
    let p = public("facebook_page", Some(PAGE));
    // Text and link: the feed.
    m.on(
        "POST",
        "/fb/v19.0/1234567890/feed",
        ok(json!({ "id": "1234567890_111" })),
    );
    let receipt = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &post("Merhaba", &[], Some("https://kahve.test/menu")),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "1234567890_111");
    assert_eq!(
        receipt.url.unwrap().as_str(),
        "https://www.facebook.com/1234567890_111"
    );
    let feed = m.request("POST", "/fb/v19.0/1234567890/feed");
    assert_eq!(
        feed.json(),
        json!({ "message": "Merhaba", "link": "https://kahve.test/menu" })
    );
    assert_graph_auth(&feed, PAGE_TOKEN);
    m.clear();

    // One image: a photo post.
    m.on(
        "POST",
        "/fb/v19.0/1234567890/photos",
        ok(json!({ "id": "222", "post_id": "1234567890_222" })),
    );
    let receipt = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &post("Foto", &["https://cdn.test/a.jpg"], None),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "1234567890_222");
    assert_eq!(
        m.request("POST", "/fb/v19.0/1234567890/photos").json(),
        json!({ "url": "https://cdn.test/a.jpg", "caption": "Foto" })
    );
    m.clear();

    // Several images: unpublished photos, then one feed post attaching them.
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/1234567890/photos",
        ok(json!({ "id": "301" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/1234567890/photos",
        ok(json!({ "id": "302" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/1234567890/feed",
        ok(json!({ "id": "1234567890_303" })),
    );
    let receipt = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &post(
                "Albüm",
                &["https://cdn.test/a.jpg", "https://cdn.test/b.png"],
                Some("https://kahve.test"),
            ),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "1234567890_303");
    let photos = m.requests("POST", "/fb/v19.0/1234567890/photos");
    assert_eq!(
        photos.iter().map(Recorded::json).collect::<Vec<_>>(),
        vec![
            json!({ "url": "https://cdn.test/a.jpg", "published": false }),
            json!({ "url": "https://cdn.test/b.png", "published": false }),
        ]
    );
    assert_eq!(
        m.request("POST", "/fb/v19.0/1234567890/feed").json(),
        json!({
            "message": "Albüm\n\nhttps://kahve.test/",
            "attached_media": [ { "media_fbid": "301" }, { "media_fbid": "302" } ],
        })
    );

    // A video: Meta fetches the file.
    m.on(
        "POST",
        "/fb/v19.0/1234567890/videos",
        ok(json!({ "id": "404" })),
    );
    let receipt = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &post("Video", &["https://cdn.test/v.MP4"], None),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "404");
    assert_eq!(
        m.request("POST", "/fb/v19.0/1234567890/videos").json(),
        json!({ "file_url": "https://cdn.test/v.MP4", "description": "Video" })
    );

    // A video with anything else, more than ten media, another kind: refused without a call.
    m.clear();
    for (request, kind) in [
        (
            post(
                "x",
                &["https://cdn.test/v.mp4", "https://cdn.test/a.jpg"],
                None,
            ),
            "facebook_page",
        ),
        (
            post("x", &["https://cdn.test/a.jpg"; 11], None),
            "facebook_page",
        ),
        (post("x", &[], None), "meta_ads"),
    ] {
        assert_eq!(
            kind_of(
                r.meta
                    .publish(&page_cred(), &public(kind, Some(PAGE)), &request)
                    .await
            ),
            "permanent"
        );
    }
    assert!(m.recorded().is_empty());
}

/// A Studio medium's URL: the file store's signed URL, which names no file type.
const SIGNED_A: &str =
    "https://files.test/files/0190a0b0-0000-7000-8000-00000000000a?workspace=w&signature=s";
const SIGNED_B: &str =
    "https://files.test/files/0190a0b0-0000-7000-8000-00000000000b?workspace=w&signature=s";

/// `request` with the type of each medium, in order, as the file store names it.
fn typed(mut request: PublishRequest, mimes: &[&str]) -> PublishRequest {
    request.media_mimes = mimes.iter().map(|m| (*m).to_owned()).collect();
    request
}

/// What a picture shows goes with it, on each item of a carousel; the AI label goes on the post.
#[tokio::test]
async fn alt_texts_and_the_ai_label_go_where_the_platform_takes_them() {
    let r = rig().await;
    let m = &r.mock;
    let mut request = post(
        "x",
        &["https://cdn.test/a.jpg", "https://cdn.test/b.jpg"],
        None,
    );
    request.alt_texts = vec!["Bir figür".into(), String::new()];
    request.ai_generated = true;
    for id in ["1", "2", "3"] {
        m.on(
            "POST",
            "/fb/v19.0/17841400000000001/media",
            ok(json!({ "id": id })),
        );
        m.on(
            "GET",
            &format!("/fb/v19.0/{id}"),
            ok(json!({ "status_code": "FINISHED" })),
        );
    }
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        ok(json!({ "id": "900" })),
    );
    m.on("GET", "/fb/v19.0/900", ok(json!({ "id": "900" })));
    r.meta
        .publish(&page_cred(), &public("instagram", Some(IG)), &request)
        .await
        .unwrap();
    let bodies: Vec<Value> = m
        .recorded()
        .iter()
        .filter(|q| q.method == "POST" && q.path.ends_with("/media"))
        .map(|q| q.json())
        .collect();
    assert_eq!(bodies[0]["alt_text"], "Bir figür");
    assert!(bodies[1].get("alt_text").is_none());
    assert!(bodies[0].get("is_ai_generated").is_none());
    assert_eq!(bodies[2]["is_ai_generated"], true);
    assert!(bodies[2].get("alt_text").is_none());

    m.clear();
    let mut one = post("x", &["https://cdn.test/a.jpg"], None);
    one.alt_texts = vec!["Bir figür".into()];
    m.on(
        "POST",
        "/fb/v19.0/1234567890/photos",
        ok(json!({ "id": "5" })),
    );
    r.meta
        .publish(&page_cred(), &public("facebook_page", Some(PAGE)), &one)
        .await
        .unwrap();
    assert_eq!(
        m.request("POST", "/fb/v19.0/1234567890/photos").json()["alt_text_custom"],
        "Bir figür"
    );
}

/// The tagged accounts, the partners and the place go on the container; refused, the post is made
/// without them. The first comment is a comment under the post.
#[tokio::test]
async fn what_a_post_names_goes_on_its_container_or_is_left_out() {
    let r = rig().await;
    let m = &r.mock;
    let mut request = post("x", &["https://cdn.test/a.jpg"], None);
    request.extras = PublishExtras {
        tagged: vec!["bir".into()],
        collaborators: vec!["ortak".into()],
        place: Some("555".into()),
    };
    let media = "/fb/v19.0/17841400000000001/media";
    m.on(
        "POST",
        media,
        status(400,
            json!({ "error": { "code": 100, "type": "OAuthException", "message": "Invalid location" } }),
        ),
    );
    m.on("POST", media, ok(json!({ "id": "7" })));
    m.on(
        "GET",
        "/fb/v19.0/7",
        ok(json!({ "status_code": "FINISHED" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        ok(json!({ "id": "900" })),
    );
    m.on("GET", "/fb/v19.0/900", ok(json!({ "id": "900" })));
    r.meta
        .publish(&page_cred(), &public("instagram", Some(IG)), &request)
        .await
        .unwrap();
    let bodies: Vec<Value> = m.requests("POST", media).iter().map(|q| q.json()).collect();
    assert_eq!(
        bodies[0]["user_tags"],
        json!([{ "username": "bir", "x": 0.5, "y": 0.9 }])
    );
    assert_eq!(bodies[0]["collaborators"], json!(["ortak"]));
    assert_eq!(bodies[0]["location_id"], "555");
    assert_eq!(bodies.len(), 2);
    for key in ["user_tags", "collaborators", "location_id"] {
        assert!(bodies[1].get(key).is_none(), "{key}");
    }

    m.on("POST", "/fb/v19.0/900/comments", ok(json!({ "id": "1" })));
    r.meta
        .first_comment(
            &page_cred(),
            &public("instagram", Some(IG)),
            "900",
            "Merhaba",
        )
        .await
        .unwrap();
    assert_eq!(
        m.request("POST", "/fb/v19.0/900/comments").json(),
        json!({ "message": "Merhaba" })
    );
}

/// A video is told from its type, not its URL: Studio's signed URLs have no file ending.
#[tokio::test]
async fn a_signed_video_url_is_a_video_by_its_type() {
    let p = public("instagram", Some(IG));
    let container = |m: &Mock, id: &str| {
        m.on(
            "POST",
            "/fb/v19.0/17841400000000001/media",
            ok(json!({ "id": id })),
        );
        m.on(
            "GET",
            &format!("/fb/v19.0/{id}"),
            ok(json!({ "status_code": "FINISHED" })),
        );
        m.on(
            "POST",
            "/fb/v19.0/17841400000000001/media_publish",
            ok(json!({ "id": "900" })),
        );
        m.on("GET", "/fb/v19.0/900", ok(json!({ "id": "900" })));
    };
    // A reel.
    let r = rig().await;
    container(&r.mock, "800");
    r.meta
        .publish(
            &page_cred(),
            &p,
            &typed(post("Reel", &[SIGNED_A], None), &["video/mp4"]),
        )
        .await
        .unwrap();
    assert_eq!(
        r.mock
            .request("POST", "/fb/v19.0/17841400000000001/media")
            .json(),
        json!({ "media_type": "REELS", "video_url": SIGNED_A, "caption": "Reel" })
    );
    // With the frame its cover is, tried on strangers first.
    let r = rig().await;
    container(&r.mock, "800");
    let mut covered = typed(post("Reel", &[SIGNED_A], None), &["video/mp4"]);
    covered.cover = Some(ReelCover::At(1_500));
    covered.trial = true;
    r.meta.publish(&page_cred(), &p, &covered).await.unwrap();
    assert_eq!(
        r.mock
            .request("POST", "/fb/v19.0/17841400000000001/media")
            .json(),
        json!({ "media_type": "REELS", "video_url": SIGNED_A, "caption": "Reel",
            "thumb_offset": 1_500, "trial_params": { "graduation_strategy": "SS_PERFORMANCE" } })
    );
    // With a picture of its own.
    let r = rig().await;
    container(&r.mock, "800");
    covered.cover = Some(ReelCover::Picture(SIGNED_B.parse().unwrap()));
    covered.trial = false;
    r.meta.publish(&page_cred(), &p, &covered).await.unwrap();
    assert_eq!(
        r.mock
            .request("POST", "/fb/v19.0/17841400000000001/media")
            .json(),
        json!({ "media_type": "REELS", "video_url": SIGNED_A, "caption": "Reel",
            "cover_url": SIGNED_B })
    );
    // A story's video.
    let r = rig().await;
    container(&r.mock, "801");
    r.meta
        .publish(
            &page_cred(),
            &p,
            &story(typed(post("", &[SIGNED_A], None), &["video/mp4"])),
        )
        .await
        .unwrap();
    assert_eq!(
        r.mock
            .request("POST", "/fb/v19.0/17841400000000001/media")
            .json(),
        json!({ "media_type": "STORIES", "video_url": SIGNED_A })
    );
    // An image stays an image.
    let r = rig().await;
    container(&r.mock, "802");
    r.meta
        .publish(
            &page_cred(),
            &p,
            &typed(post("Foto", &[SIGNED_A], None), &["image/jpeg"]),
        )
        .await
        .unwrap();
    assert_eq!(
        r.mock
            .request("POST", "/fb/v19.0/17841400000000001/media")
            .json(),
        json!({ "image_url": SIGNED_A, "caption": "Foto" })
    );
    // A carousel's video item is a video.
    let r = rig().await;
    let m = &r.mock;
    for id in ["810", "811", "812"] {
        m.on(
            "POST",
            "/fb/v19.0/17841400000000001/media",
            ok(json!({ "id": id })),
        );
        m.on(
            "GET",
            &format!("/fb/v19.0/{id}"),
            ok(json!({ "status_code": "FINISHED" })),
        );
    }
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        ok(json!({ "id": "900" })),
    );
    m.on("GET", "/fb/v19.0/900", ok(json!({ "id": "900" })));
    r.meta
        .publish(
            &page_cred(),
            &p,
            &typed(
                post("Kaydır", &[SIGNED_A, SIGNED_B], None),
                &["image/jpeg", "video/mp4"],
            ),
        )
        .await
        .unwrap();
    let items: Vec<Value> = m
        .requests("POST", "/fb/v19.0/17841400000000001/media")
        .iter()
        .map(Recorded::json)
        .collect();
    assert_eq!(
        items[..2],
        [
            json!({ "image_url": SIGNED_A, "is_carousel_item": true }),
            json!({ "media_type": "VIDEO", "video_url": SIGNED_B, "is_carousel_item": true }),
        ]
    );
}

/// On a Facebook Page a signed video URL goes to the Page's videos, by its type.
#[tokio::test]
async fn a_signed_video_url_on_a_page_is_a_video_by_its_type() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/1234567890/videos",
        ok(json!({ "id": "77" })),
    );
    r.meta
        .publish(
            &page_cred(),
            &public("facebook_page", Some(PAGE)),
            &typed(post("Video", &[SIGNED_A], None), &["video/mp4"]),
        )
        .await
        .unwrap();
    assert_eq!(
        m.request("POST", "/fb/v19.0/1234567890/videos").json()["file_url"],
        json!(SIGNED_A)
    );
    assert!(m.requests("POST", "/fb/v19.0/1234567890/photos").is_empty());
}

/// `request` as an Instagram story (its planned post's format).
fn story(mut request: PublishRequest) -> PublishRequest {
    request.format = Some(jt_app::ports::connectors::PostFormat::Story);
    request
}

/// A story is one `STORIES` container of one image or one video, without a caption (the Content
/// Publishing API documents none for stories), read until FINISHED, then published; with a Page
/// token on the Graph API.
#[tokio::test]
async fn ig_story_is_one_stories_container_without_a_caption_on_the_graph_api() {
    let r = rig().await;
    let m = &r.mock;
    let p = public("instagram", Some(IG));
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "700" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/700",
        ok(json!({ "status_code": "IN_PROGRESS" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/700",
        ok(json!({ "status_code": "FINISHED" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        ok(json!({ "id": "701" })),
    );
    m.on("GET", "/fb/v19.0/701", ok(json!({ "id": "701" })));
    let receipt = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &story(post(
                "Hikâyede metin gitmez",
                &["https://cdn.test/yeni.jpg"],
                Some("https://kahve.test"),
            )),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "701");
    assert_eq!(
        m.request("POST", "/fb/v19.0/17841400000000001/media")
            .json(),
        json!({ "media_type": "STORIES", "image_url": "https://cdn.test/yeni.jpg" })
    );
    assert_eq!(m.requests("GET", "/fb/v19.0/700").len(), 2);
    assert_eq!(
        m.request("POST", "/fb/v19.0/17841400000000001/media_publish")
            .json(),
        json!({ "creation_id": "700" })
    );
}

/// With an Instagram Login token a story goes to graph.instagram.com the same way; a video is
/// its `video_url`.
#[tokio::test]
async fn ig_story_video_goes_through_instagram_login() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/ig/17841400000000009/media",
        ok(json!({ "id": "9300000000" })),
    );
    m.on(
        "GET",
        "/ig/9300000000",
        ok(json!({ "status_code": "FINISHED", "id": "9300000000" })),
    );
    m.on(
        "POST",
        "/ig/17841400000000009/media_publish",
        ok(json!({ "id": "9400000000" })),
    );
    m.on("GET", "/ig/9400000000", ok(json!({ "id": "9400000000" })));
    let p = public("instagram", Some("17841400000000009"));
    let receipt = r
        .meta
        .publish(
            &ig_login_cred(),
            &p,
            &story(post("", &["https://cdn.test/yeni.mp4"], None)),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "9400000000");
    assert_eq!(
        m.request("POST", "/ig/17841400000000009/media").json(),
        json!({ "media_type": "STORIES", "video_url": "https://cdn.test/yeni.mp4" })
    );
    for call in m.recorded() {
        assert!(call.path.starts_with("/ig/"), "{}", call.line());
        assert_eq!(call.bearer(), Some(IG_LOGIN_TOKEN), "{}", call.line());
    }
}

/// A video container is read longer than an image one (Meta suggests reading once a minute for up
/// to five minutes): past the image's 30 reads, 7 more, `video_interval` apart, before giving up.
#[tokio::test]
async fn a_video_container_is_waited_for_longer_than_an_image_one() {
    let p = public("instagram", Some(IG));
    // A reel finishing on its 35th read is published.
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "880" })),
    );
    for _ in 0..34 {
        m.on(
            "GET",
            "/fb/v19.0/880",
            ok(json!({ "status_code": "IN_PROGRESS" })),
        );
    }
    m.on(
        "GET",
        "/fb/v19.0/880",
        ok(json!({ "status_code": "FINISHED" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        ok(json!({ "id": "881" })),
    );
    m.on("GET", "/fb/v19.0/881", ok(json!({ "id": "881" })));
    r.meta
        .publish(
            &page_cred(),
            &p,
            &typed(post("Reel", &[SIGNED_A], None), &["video/mp4"]),
        )
        .await
        .unwrap();
    assert_eq!(m.requests("GET", "/fb/v19.0/880").len(), 35);
    // A video story never finishing: 37 reads, then a transient failure and no publish.
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "882" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/882",
        ok(json!({ "status_code": "IN_PROGRESS" })),
    );
    let e = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &story(typed(post("", &[SIGNED_A], None), &["video/mp4"])),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "transient");
    assert_eq!(m.requests("GET", "/fb/v19.0/882").len(), 37);
    assert!(
        m.requests("POST", "/fb/v19.0/17841400000000001/media_publish")
            .is_empty()
    );
}

/// A post is read back by its id alone (`GET /{id}?fields=id`): how an observed story, which has
/// no counters, is confirmed; on either login path.
#[tokio::test]
async fn a_post_is_read_back_by_its_id_alone() {
    use jt_app::ports::connectors::Publisher;
    let r = rig().await;
    let m = &r.mock;
    m.on("GET", "/fb/v19.0/701", ok(json!({ "id": "701" })));
    r.meta
        .read_back(&page_cred(), &public("instagram", Some(IG)), "701")
        .await
        .unwrap();
    assert_eq!(
        m.request("GET", "/fb/v19.0/701").param("fields"),
        Some("id")
    );
    m.on("GET", "/ig/9400000000", ok(json!({ "id": "9400000000" })));
    r.meta
        .read_back(
            &ig_login_cred(),
            &public("instagram", Some("17841400000000009")),
            "9400000000",
        )
        .await
        .unwrap();
    // Another id, or nothing: not confirmed.
    m.on("GET", "/fb/v19.0/702", ok(json!({ "id": "703" })));
    assert!(
        r.meta
            .read_back(&page_cred(), &public("instagram", Some(IG)), "702")
            .await
            .is_err()
    );
}

/// A story is one medium; a Facebook Page's stories are not built: both refused, nothing sent.
#[tokio::test]
async fn a_story_of_two_media_or_on_a_page_is_refused_before_anything_is_sent() {
    let r = rig().await;
    let m = &r.mock;
    let two = story(post(
        "",
        &["https://cdn.test/a.jpg", "https://cdn.test/b.jpg"],
        None,
    ));
    assert_eq!(
        kind_of(
            r.meta
                .publish(&page_cred(), &public("instagram", Some(IG)), &two)
                .await
        ),
        "permanent"
    );
    let page = story(post("", &["https://cdn.test/a.jpg"], None));
    assert_eq!(
        kind_of(
            r.meta
                .publish(&page_cred(), &public("facebook_page", Some(PAGE)), &page)
                .await
        ),
        "permanent"
    );
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn ig_publish_polls_until_finished_and_gives_up_after_limit() {
    let r = rig().await;
    let m = &r.mock;
    let p = public("instagram", Some(IG));
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "500" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/500",
        ok(json!({ "status_code": "IN_PROGRESS" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/500",
        ok(json!({ "status_code": "IN_PROGRESS" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/500",
        ok(json!({ "status_code": "FINISHED" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        ok(json!({ "id": "600" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/600",
        ok(json!({ "permalink": "https://www.instagram.com/p/TEST600/", "id": "600" })),
    );
    let receipt = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &post(
                "Yeni reel",
                &["https://cdn.test/reel.mov"],
                Some("https://kahve.test"),
            ),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "600");
    assert_eq!(
        receipt.url.unwrap().as_str(),
        "https://www.instagram.com/p/TEST600/"
    );
    assert_eq!(
        m.request("POST", "/fb/v19.0/17841400000000001/media")
            .json(),
        json!({
            "media_type": "REELS",
            "video_url": "https://cdn.test/reel.mov",
            "caption": "Yeni reel\n\nhttps://kahve.test/",
        })
    );
    let reads = m.requests("GET", "/fb/v19.0/500");
    assert_eq!(reads.len(), 3, "read until FINISHED, then no more");
    assert_eq!(reads[0].param("fields"), Some("status_code,status"));
    for read in &reads {
        assert_graph_auth(read, PAGE_TOKEN);
    }
    assert_eq!(
        m.request("POST", "/fb/v19.0/17841400000000001/media_publish")
            .json(),
        json!({ "creation_id": "500" })
    );

    // Never finishing: exactly the configured number of reads, then a transient failure and no
    // publish.
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "501" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/501",
        ok(json!({ "status_code": "IN_PROGRESS" })),
    );
    let e = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &post("x", &["https://cdn.test/a.jpg"], None),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "transient");
    assert_eq!(m.requests("GET", "/fb/v19.0/501").len(), 30);
    assert!(
        m.requests("POST", "/fb/v19.0/17841400000000001/media_publish")
            .is_empty()
    );

    // A container in error: permanent, at once.
    m.set(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "502" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/502",
        ok(json!({ "status_code": "ERROR", "status": "Error: unsupported image" })),
    );
    let e = r
        .meta
        .publish(
            &page_cred(),
            &p,
            &post("x", &["https://cdn.test/a.jpg"], None),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(e.reason().unwrap().contains("unsupported image"));
    assert_eq!(m.requests("GET", "/fb/v19.0/502").len(), 1);

    // The pause between reads is the configured interval.
    let r = rig().await;
    let paced = MetaConnector::new(
        egress(&r.mock),
        bases(&r.mock),
        Arc::new(TestApps::default()),
    )
    .with_container_poll(ContainerPoll {
        interval: StdDuration::from_millis(40),
        attempts: 3,
        video_interval: StdDuration::from_millis(40),
        video_attempts: 0,
    });
    r.mock.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "503" })),
    );
    r.mock.on(
        "GET",
        "/fb/v19.0/503",
        ok(json!({ "status_code": "IN_PROGRESS" })),
    );
    let started = std::time::Instant::now();
    let e = paced
        .publish(
            &page_cred(),
            &p,
            &post("x", &["https://cdn.test/a.jpg"], None),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "transient");
    assert_eq!(r.mock.requests("GET", "/fb/v19.0/503").len(), 3);
    assert!(
        started.elapsed() >= StdDuration::from_millis(80),
        "two pauses"
    );
}

#[tokio::test]
async fn ig_carousels_and_the_linked_account() {
    let r = rig().await;
    let m = &r.mock;
    // No account named: the page's linked one.
    m.on(
        "GET",
        "/fb/v19.0/me",
        ok(json!({ "instagram_business_account": { "id": IG }, "id": PAGE })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "701" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "702" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "703" })),
    );
    for id in ["701", "702", "703"] {
        m.on(
            "GET",
            &format!("/fb/v19.0/{id}"),
            ok(json!({ "status_code": "FINISHED" })),
        );
    }
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        ok(json!({ "id": "704" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/704",
        status(400, graph_fixture(m, "error_invalid_parameter")),
    );
    let receipt = r
        .meta
        .publish(
            &page_cred(),
            &public("instagram", None),
            &post(
                "Karusel",
                &["https://cdn.test/a.jpg", "https://cdn.test/b.mp4"],
                None,
            ),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "704");
    assert_eq!(receipt.url, None, "the permalink is best effort");
    let created: Vec<Value> = m
        .requests("POST", "/fb/v19.0/17841400000000001/media")
        .iter()
        .map(Recorded::json)
        .collect();
    assert_eq!(
        created,
        vec![
            json!({ "image_url": "https://cdn.test/a.jpg", "is_carousel_item": true }),
            json!({ "media_type": "VIDEO", "video_url": "https://cdn.test/b.mp4", "is_carousel_item": true }),
            json!({ "media_type": "CAROUSEL", "children": "701,702", "caption": "Karusel" }),
        ]
    );
    // An Instagram post needs media.
    assert_eq!(
        kind_of(
            r.meta
                .publish(
                    &page_cred(),
                    &public("instagram", Some(IG)),
                    &post("x", &[], None)
                )
                .await
        ),
        "permanent"
    );
}

#[tokio::test]
async fn ig_login_publish_goes_to_instagram_graph() {
    let r = rig().await;
    let m = &r.mock;
    m.on("POST", "/ig/me/media", ok(json!({ "id": "801" })));
    m.on("GET", "/ig/801", ok(json!({ "status_code": "FINISHED" })));
    m.on("POST", "/ig/me/media_publish", ok(json!({ "id": "802" })));
    m.on(
        "GET",
        "/ig/802",
        ok(json!({ "permalink": "https://www.instagram.com/p/TEST802/" })),
    );
    let receipt = r
        .meta
        .publish(
            &ig_login_cred(),
            &public("instagram", None),
            &post("Merhaba", &["https://cdn.test/a.jpg"], None),
        )
        .await
        .unwrap();
    assert_eq!(receipt.external_id, "802");
    assert_eq!(
        m.request("POST", "/ig/me/media").json(),
        json!({ "image_url": "https://cdn.test/a.jpg", "caption": "Merhaba" })
    );
    assert!(m.recorded().iter().all(|c| c.path.starts_with("/ig/")));
}

// ---------------------------------------------------------------------------------------------
// Counters
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_retired_facebook_metric_does_not_blank_the_others() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/1234567890_222/insights";
    // The list is refused as a whole, then each metric is read alone: the first is retired.
    m.on(
        "GET",
        path,
        status(400, graph_fixture(m, "error_invalid_parameter")),
    );
    m.on(
        "GET",
        path,
        status(400, graph_fixture(m, "error_invalid_parameter")),
    );
    m.on(
        "GET",
        path,
        ok(json!({ "data": [ { "name": "post_total_media_view_unique", "values": [ { "value": 700 } ] } ] })),
    );
    m.on(
        "GET",
        path,
        ok(json!({ "data": [ { "name": "post_reactions_like_total", "values": [ { "value": 9 } ] } ] })),
    );
    let metrics = r
        .meta
        .post_metrics(
            &page_cred(),
            &public("facebook_page", Some(PAGE)),
            "1234567890_222",
        )
        .await
        .unwrap();
    assert_eq!(
        metrics.metrics.into_iter().collect::<Vec<_>>(),
        vec![
            ("post_reactions_like_total".to_owned(), 9),
            ("post_total_media_view_unique".to_owned(), 700),
        ]
    );
    assert_eq!(m.requests("GET", path).len(), 4);
}

#[tokio::test]
async fn insights_read_post_and_account_counters() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v19.0/1234567890_111/insights",
        ok(json!({ "data": [
            { "name": "post_media_view", "period": "lifetime", "values": [ { "value": 2100 } ] },
            { "name": "post_total_media_view_unique", "period": "lifetime", "values": [ { "value": 1500 } ] },
            { "name": "post_reactions_like_total", "values": [ { "value": 42 } ] },
        ]})),
    );
    let metrics = r
        .meta
        .post_metrics(
            &page_cred(),
            &public("facebook_page", Some(PAGE)),
            "1234567890_111",
        )
        .await
        .unwrap();
    assert_eq!(
        metrics.metrics.into_iter().collect::<Vec<_>>(),
        vec![
            ("post_media_view".to_owned(), 2100),
            ("post_reactions_like_total".to_owned(), 42),
            ("post_total_media_view_unique".to_owned(), 1500),
        ]
    );
    let read = m.request("GET", "/fb/v19.0/1234567890_111/insights");
    assert_eq!(
        read.param("metric"),
        Some("post_media_view,post_total_media_view_unique,post_reactions_like_total")
    );

    m.on(
        "GET",
        "/fb/v19.0/1234567890",
        ok(json!({ "followers_count": 900, "fan_count": "850", "id": PAGE })),
    );
    let account = r
        .meta
        .account_metrics(&page_cred(), &public("facebook_page", Some(PAGE)))
        .await
        .unwrap();
    assert_eq!(account.metrics["followers_count"], 900);
    assert_eq!(account.metrics["fan_count"], 850);

    m.on(
        "GET",
        "/fb/v19.0/17841400000000001",
        ok(json!({ "followers_count": 300, "follows_count": 20, "media_count": 41 })),
    );
    let ig = r
        .meta
        .account_metrics(&page_cred(), &public("instagram", Some(IG)))
        .await
        .unwrap();
    // The day's numbers were refused (no insights permission): the counts above still stand.
    assert_eq!(ig.metrics.len(), 3);
    m.on(
        "GET",
        "/fb/v19.0/17900000000000001/insights",
        ok(json!({ "data": [ { "name": "reach", "values": [ { "value": 77 } ] }, { "name": "likes", "total_value": { "value": 5 } } ] })),
    );
    let media = r
        .meta
        .post_metrics(
            &page_cred(),
            &public("instagram", Some(IG)),
            "17900000000000001",
        )
        .await
        .unwrap();
    assert_eq!(media.metrics["reach"], 77);
    assert_eq!(media.metrics["likes"], 5);
    let asked = m.requests("GET", "/fb/v19.0/17900000000000001/insights");
    assert_eq!(
        asked[0].param("metric"),
        Some("reach,likes,comments,saved,shares,total_interactions")
    );
}

#[tokio::test]
async fn an_instagram_account_answers_its_day_beside_its_followers() {
    let r = rig().await;
    let m = &r.mock;
    let account = "/fb/v19.0/17841400000000001";
    m.on("GET", account, ok(json!({ "followers_count": 68 })));
    m.on(
        "GET",
        &format!("{account}/insights"),
        ok(json!({ "data": [
            { "name": "reach", "total_value": { "value": 51 } },
            { "name": "profile_views", "total_value": { "value": 7 } },
            { "name": "website_clicks", "total_value": { "value": 2 } },
        ]})),
    );
    let day = r
        .meta
        .account_metrics(&page_cred(), &public("instagram", Some(IG)))
        .await
        .unwrap();
    assert_eq!(
        day.metrics.into_iter().collect::<Vec<_>>(),
        vec![
            ("followers_count".to_owned(), 68),
            ("profile_views".to_owned(), 7),
            ("reach".to_owned(), 51),
            ("website_clicks".to_owned(), 2),
        ]
    );
    let read = m.request("GET", &format!("{account}/insights"));
    assert_eq!(read.param("period"), Some("day"));
    assert_eq!(read.param("metric_type"), Some("total_value"));
}

#[tokio::test]
async fn a_story_answers_its_counters_and_how_it_was_left() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/17900000000000009/insights";
    let (cred, account) = (page_cred(), public("instagram", Some(IG)));
    let read = || r.meta.story_metrics(&cred, &account, "17900000000000009");
    m.on(
        "GET",
        path,
        ok(json!({ "data": [
            { "name": "reach", "values": [ { "value": 40 } ] },
            { "name": "replies", "values": [ { "value": 1 } ] },
        ]})),
    );
    m.on(
        "GET",
        path,
        ok(
            json!({ "data": [ { "name": "navigation", "total_value": { "value": 30, "breakdowns": [ {
            "dimension_keys": ["story_navigation_action_type"],
            "results": [
                { "dimension_values": ["tap_forward"], "value": 24 },
                { "dimension_values": ["tap_exit"], "value": 5 },
                { "dimension_values": ["something_new"], "value": 1 },
            ] } ] } } ] }),
        ),
    );
    // Fewer than five viewers answers with the code of a missing permission.
    m.on(
        "GET",
        path,
        status(
            400,
            json!({ "error": { "code": 10, "type": "OAuthException",
                "message": "(#10) Not enough viewers for the media to show insights" } }),
        ),
    );
    let Some(StoryMetrics::Counted(counted)) = read().await.unwrap() else {
        panic!("counted");
    };
    assert_eq!(
        counted.metrics.into_iter().collect::<Vec<_>>(),
        vec![
            ("exits".to_owned(), 5),
            ("reach".to_owned(), 40),
            ("replies".to_owned(), 1),
            ("taps_forward".to_owned(), 24),
        ]
    );
    assert_eq!(read().await.unwrap(), Some(StoryMetrics::TooFewViewers));
    // A Facebook Page's posts have no story counters of their own.
    assert_eq!(
        r.meta
            .story_metrics(&page_cred(), &public("facebook_page", Some(PAGE)), "1_2")
            .await
            .unwrap(),
        None
    );
}

/// How a reel was watched comes with its counters; a post that is no reel, which Meta refuses
/// those of, keeps the counters it has.
#[tokio::test]
async fn a_reels_watch_time_and_skip_rate_come_with_its_counters() {
    let r = rig().await;
    let m = &r.mock;
    let counters = || ok(json!({ "data": [ { "name": "reach", "values": [ { "value": 77 } ] } ] }));
    let path = |id: &str| format!("/fb/v19.0/{id}/insights");
    m.on("GET", &path("17900000000000002"), counters());
    m.on(
        "GET",
        &path("17900000000000002"),
        ok(json!({ "data": [
            { "name": "ig_reels_avg_watch_time", "values": [ { "value": 5321 } ] },
            { "name": "reels_skip_rate", "values": [ { "value": 37.25 } ] },
        ] })),
    );
    m.on("GET", &path("17900000000000003"), counters());
    m.on(
        "GET",
        &path("17900000000000003"),
        status(400, graph_fixture(m, "error_invalid_parameter")),
    );
    let read = async |id: &str| {
        r.meta
            .post_metrics(&page_cred(), &public("instagram", Some(IG)), id)
            .await
            .unwrap()
            .metrics
    };
    let reel = read("17900000000000002").await;
    assert_eq!(
        (reel["reach"], reel["avg_watch_ms"], reel["skip_rate_bp"]),
        (77, 5321, 3725)
    );
    assert_eq!(
        read("17900000000000003")
            .await
            .into_iter()
            .collect::<Vec<_>>(),
        vec![("reach".to_owned(), 77)]
    );
}

// ---------------------------------------------------------------------------------------------
// Messaging
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn messenger_send_body() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/me/messages",
        ok(json!({ "recipient_id": "2000000000000001", "message_id": "m_TEST-SENT-1" })),
    );
    for kind in ["messenger", "instagram_dm"] {
        let receipt = r
            .meta
            .send_text(
                &page_cred(),
                &public(kind, Some(PAGE)),
                "2000000000000001",
                "Merhaba!",
            )
            .await
            .unwrap();
        assert_eq!(receipt.provider_id, "m_TEST-SENT-1");
        assert_eq!(receipt.cost_minor, None);
    }
    let sent = m.requests("POST", "/fb/v19.0/me/messages");
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0].json(),
        json!({
            "recipient": { "id": "2000000000000001" },
            "messaging_type": "RESPONSE",
            "message": { "text": "Merhaba!" },
        })
    );
    assert_graph_auth(&sent[0], PAGE_TOKEN);
    // Nothing to send, an empty recipient, too long a text, another kind: refused, no call.
    m.clear();
    let long = "a".repeat(2001);
    for (to, text, kind) in [
        ("1", " ", "messenger"),
        ("", "x", "messenger"),
        ("1", long.as_str(), "messenger"),
        ("1", "x", "meta_ads"),
    ] {
        assert_eq!(
            kind_of(
                r.meta
                    .send_text(&page_cred(), &public(kind, None), to, text)
                    .await
            ),
            "permanent"
        );
    }
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn whatsapp_send_body() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/5555555555/messages",
        ok(json!({
            "messaging_product": "whatsapp",
            "contacts": [ { "input": "905551111111", "wa_id": "905551111111" } ],
            "messages": [ { "id": "wamid.TEST-SENT-9" } ],
        })),
    );
    let receipt = r
        .meta
        .send_text(
            &wa_cred(Some("4444444444")),
            &public("whatsapp_cloud", Some(PHONE)),
            "905551111111",
            "Siparişiniz hazır",
        )
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "wamid.TEST-SENT-9");
    assert_eq!(receipt.cost_minor, None);
    let sent = m.request("POST", "/fb/v19.0/5555555555/messages");
    assert_eq!(
        sent.json(),
        json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": "905551111111",
            "type": "text",
            "text": { "preview_url": false, "body": "Siparişiniz hazır" },
        })
    );
    assert_graph_auth(&sent, WA_TOKEN);
    // A refusal maps like any other Graph error.
    m.set(
        "POST",
        "/fb/v19.0/5555555555/messages",
        status(400, json!({ "error": { "code": 131_056, "type": "OAuthException", "message": "pair rate limit" } })),
    );
    assert_eq!(
        kind_of(
            r.meta
                .send_text(
                    &wa_cred(None),
                    &public("whatsapp_cloud", Some(PHONE)),
                    "1",
                    "x"
                )
                .await
        ),
        "throttle"
    );
}

/// A customer known only by their WhatsApp business-scoped user id is sent to by `recipient`
/// with no `to` (Meta's Messages API since July 2026); a number keeps `to`. Images alike.
#[tokio::test]
async fn whatsapp_sends_to_a_user_id_by_recipient() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/5555555555/messages",
        ok(json!({
            "messaging_product": "whatsapp",
            "messages": [ { "id": "wamid.TEST-SENT-USER" } ],
        })),
    );
    let receipt = r
        .meta
        .send_text(
            &wa_cred(Some("4444444444")),
            &public("whatsapp_cloud", Some(PHONE)),
            "TR.1000000000000000001",
            "Merhaba",
        )
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "wamid.TEST-SENT-USER");
    let sent = m.request("POST", "/fb/v19.0/5555555555/messages");
    assert_eq!(
        sent.json(),
        json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "recipient": "TR.1000000000000000001",
            "type": "text",
            "text": { "preview_url": false, "body": "Merhaba" },
        })
    );
    assert_eq!(
        jt_meta::whatsapp_address("US.ENT.1000000000000000010"),
        "recipient"
    );
    assert_eq!(jt_meta::whatsapp_address("905551111111"), "to");
    assert_eq!(jt_meta::whatsapp_address("+905551111111"), "to");
}

#[tokio::test]
async fn sender_name_reads_the_profile_by_kind() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v19.0/2000000000000001",
        ok(json!({ "name": " Ada Messenger ", "id": "2000000000000001" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/3000000000000001",
        ok(json!({ "username": "ada.ig", "id": "3000000000000001" })),
    );
    m.on(
        "GET",
        "/ig/3000000000000002",
        ok(json!({ "name": "Ada IG", "username": "ada.ig" })),
    );
    let name = |cred: Credential, kind: &'static str, sender: &'static str| {
        let meta = &r.meta;
        async move {
            meta.sender_name(&cred, &public(kind, Some(PAGE)), sender)
                .await
        }
    };
    assert_eq!(
        name(page_cred(), "messenger", "2000000000000001")
            .await
            .unwrap(),
        Some("Ada Messenger".into())
    );
    let asked = m.request("GET", "/fb/v19.0/2000000000000001");
    assert_eq!(asked.param("fields"), Some("name"));
    assert_graph_auth(&asked, PAGE_TOKEN);
    // Instagram through the Page: the username stands in for a missing name.
    assert_eq!(
        name(page_cred(), "instagram_dm", "3000000000000001")
            .await
            .unwrap(),
        Some("ada.ig".into())
    );
    assert_eq!(
        m.request("GET", "/fb/v19.0/3000000000000001")
            .param("fields"),
        Some("name,username")
    );
    // An Instagram Login token reads graph.instagram.com.
    assert_eq!(
        name(ig_login_cred(), "instagram_dm", "3000000000000002")
            .await
            .unwrap(),
        Some("Ada IG".into())
    );
    // WhatsApp and other kinds: no name, no call; a bad sender id is refused before a call.
    m.clear();
    assert_eq!(
        name(wa_cred(None), "whatsapp_cloud", "905551111111")
            .await
            .unwrap(),
        None
    );
    assert_eq!(name(page_cred(), "meta_ads", "1").await.unwrap(), None);
    assert_eq!(
        kind_of(name(page_cred(), "messenger", "../me").await),
        "permanent"
    );
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn fetch_media_reads_the_address_graph_names_with_the_numbers_token() {
    let r = rig().await;
    let m = &r.mock;
    let file = m.base("/media/file?mid=1&ext=2");
    m.on(
        "GET",
        "/fb/v19.0/1500000000000001",
        ok(json!({
            "url": file.as_str(),
            "mime_type": "image/webp",
            "file_size": 12,
            "id": "1500000000000001",
            "messaging_product": "whatsapp",
        })),
    );
    m.on(
        "GET",
        "/media/file",
        raw(200, "RIFF\u{0}\u{0}\u{0}\u{0}WEBP").with_header("content-type", "image/webp"),
    );
    let wa = public("whatsapp_cloud", Some(PHONE));
    let media = r
        .meta
        .fetch_media(&wa_cred(None), &wa, "1500000000000001", 1024)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(media.mime, "image/webp");
    assert_eq!(media.data, b"RIFF\0\0\0\0WEBP");
    // Its Debug never shows the bytes.
    assert_eq!(
        format!("{media:?}"),
        r#"Media { mime: "image/webp", bytes: 12 }"#
    );
    assert_graph_auth(&m.request("GET", "/fb/v19.0/1500000000000001"), WA_TOKEN);
    let download = m.request("GET", "/media/file");
    assert_eq!(download.bearer(), Some(WA_TOKEN));
    assert_eq!(download.param("mid"), Some("1"));
    assert_eq!(download.param("access_token"), None);

    // Larger than allowed: by Graph's size, without a download; or as it is read.
    m.clear();
    assert_eq!(
        kind_of(
            r.meta
                .fetch_media(&wa_cred(None), &wa, "1500000000000001", 8)
                .await
        ),
        "permanent"
    );
    assert!(m.requests("GET", "/media/file").is_empty());
    m.set(
        "GET",
        "/fb/v19.0/1500000000000001",
        ok(json!({ "url": file.as_str(), "mime_type": "image/webp" })),
    );
    assert_eq!(
        kind_of(
            r.meta
                .fetch_media(&wa_cred(None), &wa, "1500000000000001", 8)
                .await
        ),
        "permanent"
    );

    // The file gone: an error, no bytes.
    m.set("GET", "/media/file", raw(404, "gone"));
    assert!(
        r.meta
            .fetch_media(&wa_cred(None), &wa, "1500000000000001", 1024)
            .await
            .is_err()
    );

    // Another kind asks nothing; a bad media id is refused before a call.
    m.clear();
    assert_eq!(
        r.meta
            .fetch_media(&page_cred(), &public("messenger", Some(PAGE)), "1", 1024)
            .await
            .unwrap(),
        None
    );
    assert!(
        r.meta
            .fetch_media(&wa_cred(None), &wa, "../me", 1024)
            .await
            .is_err()
    );
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn fetch_media_sends_the_token_to_no_host_but_metas() {
    let r = rig().await;
    let m = &r.mock;
    let wa = public("whatsapp_cloud", Some(PHONE));
    for address in [
        "https://media.example.invalid/file",
        "https://fbsbx.com.example.invalid/file",
        "http://lookaside.fbsbx.com/file",
        "https://lookaside.fbsbx.com:8443/file",
        "https://user:pass@lookaside.fbsbx.com/file",
    ] {
        m.set(
            "GET",
            "/fb/v19.0/1500000000000001",
            ok(json!({ "url": address, "mime_type": "image/jpeg", "file_size": 12 })),
        );
        let refused = r
            .meta
            .fetch_media(&wa_cred(None), &wa, "1500000000000001", 1024)
            .await;
        assert_eq!(kind_of(refused), "permanent", "{address}");
    }
    // Only Graph was asked: no download was attempted anywhere.
    assert!(
        m.recorded()
            .iter()
            .all(|request| request.path.starts_with("/fb/")),
        "{:?}",
        m.recorded()
    );
}

/// A file an Instagram or Messenger webhook named by `url`, of message `mid`, at `index`.
fn named(url: &str, mid: &str, index: u8) -> jt_app::ports::connectors::WebhookMedia {
    named_as(url, mid, index, MediaKind::Image, 1)
}

/// As [`named`], of `kind`, among `attachments` the webhook named for the message.
fn named_as(
    url: &str,
    mid: &str,
    index: u8,
    kind: MediaKind,
    attachments: u8,
) -> jt_app::ports::connectors::WebhookMedia {
    jt_app::ports::connectors::WebhookMedia {
        url: url.to_owned(),
        message_id: mid.to_owned(),
        index,
        kind,
        attachments,
    }
}

/// An Instagram message id as Meta gives one: base64, `=` included.
const IG_MID: &str = "aWdfZAG1faXRlbTpURVNULUlHLVBIT1RP=";

#[tokio::test]
async fn webhook_media_is_read_from_its_address_without_a_token() {
    let r = rig().await;
    let m = &r.mock;
    let file = m.base("/cdn/ig_messaging_cdn/?asset_id=1&signature=s");
    m.on(
        "GET",
        "/cdn/ig_messaging_cdn/",
        raw(200, "\u{ff}\u{d8}").with_header("content-type", "image/jpeg"),
    );
    let ig = public("instagram_dm", Some(IG));
    let media = r
        .meta
        .fetch_webhook_media(
            &ig_login_cred(),
            &ig,
            &named(file.as_str(), IG_MID, 0),
            1024,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(media.mime, "image/jpeg");
    let download = m.request("GET", "/cdn/ig_messaging_cdn/");
    assert_eq!(
        download.bearer(),
        None,
        "no token goes to an address a webhook named"
    );
    assert_eq!(download.param("access_token"), None);
    assert_eq!(download.param("signature"), Some("s"));
    // Graph was not asked: the address served the file.
    assert_eq!(m.recorded().len(), 1);

    // Larger than allowed as it is read: too large, no fresh address asked for.
    m.clear();
    let e = r
        .meta
        .fetch_webhook_media(&ig_login_cred(), &ig, &named(file.as_str(), IG_MID, 0), 1)
        .await
        .unwrap_err();
    assert!(format!("{e:?}").contains("too large"), "{e:?}");
    assert!(m.requests("GET", &format!("/ig/{IG_MID}")).is_empty());

    // WhatsApp and other kinds ask nothing.
    m.clear();
    assert_eq!(
        r.meta
            .fetch_webhook_media(
                &wa_cred(None),
                &public("whatsapp_cloud", Some(PHONE)),
                &named(file.as_str(), "wamid.1", 0),
                1024
            )
            .await
            .unwrap(),
        None
    );
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn webhook_media_never_follows_an_address_off_metas_media_hosts() {
    let r = rig().await;
    let m = &r.mock;
    // The message read again names no usable address either.
    m.on(
        "GET",
        &format!("/ig/{IG_MID}"),
        ok(json!({ "id": IG_MID, "attachments": { "data": [
            { "id": "1", "mime_type": "image/jpeg", "image_data": { "url": "https://media.example.invalid/fresh.jpg" } }
        ] } })),
    );
    let ig = public("instagram_dm", Some(IG));
    for address in [
        "https://media.example.invalid/file.jpg",
        "https://lookaside.fbsbx.com.example.invalid/file.jpg",
        "https://fbcdn.net/file.jpg",
        "https://other.fbsbx.com/v/t59/file.mp4",
        "https://evil.cdn.fbsbx.com/v/t59/file.mp4",
        "https://graph.facebook.com/v19.0/me",
        "http://lookaside.fbsbx.com/file.jpg",
        "https://lookaside.fbsbx.com:8443/file.jpg",
        "https://user:pass@scontent.xx.fbcdn.net/file.jpg",
        "https://127.0.0.1/file.jpg",
        "javascript:alert(1)",
        "",
    ] {
        let e = r
            .meta
            .fetch_webhook_media(&ig_login_cred(), &ig, &named(address, IG_MID, 0), 1024)
            .await;
        assert_eq!(kind_of(e), "permanent", "{address}");
    }
    // Only the API was asked, with the account's token; no download was attempted anywhere.
    for request in m.recorded() {
        assert_eq!(request.path, format!("/ig/{IG_MID}"), "{}", request.line());
        assert_eq!(request.param("fields"), Some("attachments"));
        assert_eq!(request.bearer(), Some(IG_LOGIN_TOKEN));
    }
}

#[tokio::test]
async fn an_expired_webhook_address_is_replaced_by_the_messages_fresh_one_and_no_redirect_is_followed()
 {
    let r = rig().await;
    let m = &r.mock;
    let stale = m.base("/cdn/stale?oe=1");
    // The stale address redirects elsewhere: never followed.
    m.on(
        "GET",
        "/cdn/stale",
        raw(302, "").with_header("location", m.base("/cdn/elsewhere").as_str()),
    );
    let fresh = m.base("/cdn/fresh?oh=2");
    m.on(
        "GET",
        &format!("/ig/{IG_MID}"),
        ok(json!({ "id": IG_MID, "attachments": { "data": [
            { "id": "0", "mime_type": "image/jpeg", "image_data": { "url": "https://media.example.invalid/no.jpg" } },
            { "id": "1", "mime_type": "video/mp4", "size": 6, "video_data": { "url": fresh.as_str() } }
        ] } })),
    );
    m.on(
        "GET",
        "/cdn/fresh",
        raw(200, "VIDEO!").with_header("content-type", "video/mp4"),
    );
    let ig = public("instagram_dm", Some(IG));
    let media = r
        .meta
        .fetch_webhook_media(
            &ig_login_cred(),
            &ig,
            &named_as(stale.as_str(), IG_MID, 1, MediaKind::Video, 2),
            1024,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (media.mime.as_str(), media.data.as_slice()),
        ("video/mp4", &b"VIDEO!"[..])
    );
    assert!(
        m.requests("GET", "/cdn/elsewhere").is_empty(),
        "a redirect is never followed"
    );
    let asked = m.request("GET", &format!("/ig/{IG_MID}"));
    assert_eq!(asked.bearer(), Some(IG_LOGIN_TOKEN));
    let download = m.request("GET", "/cdn/fresh");
    assert_eq!(download.bearer(), None);
    assert_eq!(download.param("access_token"), None);

    // Larger than allowed by the answer's size: no download.
    m.clear();
    assert_eq!(
        kind_of(
            r.meta
                .fetch_webhook_media(
                    &ig_login_cred(),
                    &ig,
                    &named_as(stale.as_str(), IG_MID, 1, MediaKind::Video, 2),
                    4
                )
                .await
        ),
        "permanent"
    );
    assert!(m.requests("GET", "/cdn/fresh").is_empty());

    // An index the answer does not hold, or a message Graph no longer reads: expired.
    m.clear();
    assert_eq!(
        kind_of(
            r.meta
                .fetch_webhook_media(
                    &ig_login_cred(),
                    &ig,
                    &named_as(stale.as_str(), IG_MID, 5, MediaKind::Video, 2),
                    1024
                )
                .await
        ),
        "permanent"
    );
    m.set("GET", &format!("/ig/{IG_MID}"), ok(json!({ "id": IG_MID })));
    assert_eq!(
        kind_of(
            r.meta
                .fetch_webhook_media(&ig_login_cred(), &ig, &named("", IG_MID, 0), 1024)
                .await
        ),
        "permanent"
    );
    // A message id that is not one is refused before a call.
    m.clear();
    assert_eq!(
        kind_of(
            r.meta
                .fetch_webhook_media(&ig_login_cred(), &ig, &named("", "../me", 0), 1024)
                .await
        ),
        "permanent"
    );
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn a_messenger_files_fresh_address_is_read_through_graph_with_the_pages_token() {
    let r = rig().await;
    let m = &r.mock;
    let fresh = m.base("/cdn/file.pdf?oh=3");
    m.on(
        "GET",
        "/fb/v19.0/m_TEST-FILE-1",
        ok(json!({ "id": "m_TEST-FILE-1", "attachments": { "data": [
            { "id": "1", "mime_type": "application/pdf", "name": "teklif.pdf", "size": 8, "file_url": fresh.as_str() }
        ] } })),
    );
    m.on(
        "GET",
        "/cdn/file.pdf",
        raw(200, "%PDF-1.7").with_header("content-type", "application/pdf"),
    );
    let page = public("messenger", Some(PAGE));
    let media = r
        .meta
        .fetch_webhook_media(
            &page_cred(),
            &page,
            &named_as("", "m_TEST-FILE-1", 0, MediaKind::Document, 1),
            1024,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(media.data, b"%PDF-1.7");
    let asked = m.request("GET", "/fb/v19.0/m_TEST-FILE-1");
    assert_graph_auth(&asked, PAGE_TOKEN);
    assert_eq!(asked.param("fields"), Some("attachments"));
    assert_eq!(m.request("GET", "/cdn/file.pdf").bearer(), None);
}

/// Graph's answer about a message is taken only when it names the webhook's attachments one for
/// one and the file at the row's place is of the row's kind: an answer that leaves out a shared
/// post (`[share, image]` answered with the image alone) or names a video where a photo was
/// expected gives no address, and nothing is downloaded.
#[tokio::test]
async fn a_fresh_address_is_never_taken_for_another_attachment() {
    let r = rig().await;
    let m = &r.mock;
    let fresh = m.base("/cdn/photo?oh=4");
    m.on(
        "GET",
        &format!("/ig/{IG_MID}"),
        ok(json!({ "id": IG_MID, "attachments": { "data": [
            { "id": "1", "mime_type": "image/jpeg", "image_data": { "url": fresh.as_str() } }
        ] } })),
    );
    m.on(
        "GET",
        "/cdn/photo",
        raw(200, "JPEG").with_header("content-type", "image/jpeg"),
    );
    let ig = public("instagram_dm", Some(IG));
    // The webhook named a shared post, then the photo (index 1): Graph lists the photo alone.
    let shifted = named_as("", IG_MID, 1, MediaKind::Image, 2);
    assert_eq!(
        kind_of(
            r.meta
                .fetch_webhook_media(&ig_login_cred(), &ig, &shifted, 1024)
                .await
        ),
        "permanent"
    );
    // One for one, but the row expects a video where Graph names an image.
    let other_kind = named_as("", IG_MID, 0, MediaKind::Video, 1);
    assert_eq!(
        kind_of(
            r.meta
                .fetch_webhook_media(&ig_login_cred(), &ig, &other_kind, 1024)
                .await
        ),
        "permanent"
    );
    assert!(m.requests("GET", "/cdn/photo").is_empty());
    // One for one and of its kind: taken.
    let right = named_as("", IG_MID, 0, MediaKind::Image, 1);
    let media = r
        .meta
        .fetch_webhook_media(&ig_login_cred(), &ig, &right, 1024)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(media.data, b"JPEG");
}

// ---------------------------------------------------------------------------------------------
// Lead-gen and ads
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn leadgen_fetch_reads_every_field() {
    let r = rig().await;
    r.mock.on(
        "GET",
        "/fb/v19.0/6666666666",
        ok(graph_fixture(&r.mock, "leadgen")),
    );
    let lead = r.meta.fetch(&page_cred(), "6666666666").await.unwrap();
    assert_eq!(lead.leadgen_id, "6666666666");
    assert_eq!(lead.form_id.as_deref(), Some("7777777777"));
    assert_eq!(lead.ad_id.as_deref(), Some("8888888888"));
    assert_eq!(lead.campaign_id.as_deref(), Some("1212121212"));
    assert_eq!(lead.campaign_name.as_deref(), Some("Test Kampanya"));
    assert_eq!(
        lead.created_time,
        Some(time::macros::datetime!(2026-10-01 12:00:00 UTC))
    );
    assert_eq!(lead.fields["email"], vec!["test@example.com".to_owned()]);
    assert_eq!(
        lead.fields["interests"],
        vec!["kahve".to_owned(), "çay".to_owned()]
    );
    let read = r.mock.request("GET", "/fb/v19.0/6666666666");
    assert_eq!(
        read.param("fields"),
        Some("field_data,form_id,ad_id,campaign_id,campaign_name,created_time")
    );
    assert_graph_auth(&read, PAGE_TOKEN);
    // An id that would change the path is refused before any call.
    assert_eq!(
        kind_of(r.meta.fetch(&page_cred(), "../me").await),
        "permanent"
    );
    assert_eq!(r.mock.recorded().len(), 1);
}

#[tokio::test]
async fn ads_adsets_budgets_and_insights_follow_paging() {
    let r = rig().await;
    r.mock.on(
        "GET",
        "/fb/v27.0/act_1111111111",
        ok(json!({"account_id":"1111111111","currency":"TRY","timezone_name":"Europe/Istanbul"})),
    );
    let m = &r.mock;
    let p = public("meta_ads", Some("1111111111"));
    m.on(
        "GET",
        "/fb/v27.0/act_1111111111/adsets",
        ok(graph_fixture(m, "adsets")),
    );
    let sets = r.meta.list_adsets(&user_cred(), &p).await.unwrap();
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[0].id, "1313131313");
    assert_eq!(sets[0].status, "ACTIVE");
    assert_eq!(sets[0].campaign_id.as_deref(), Some("1212121212"));
    assert_eq!(sets[0].daily_budget_minor, Some(15_000));
    assert_eq!(sets[0].lifetime_budget_minor, None, "0 reads as none");
    assert_eq!(sets[1].lifetime_budget_minor, Some(500_000));
    assert_eq!(
        m.request("GET", "/fb/v27.0/act_1111111111/adsets")
            .param("fields"),
        Some("id,name,status,campaign_id,daily_budget,lifetime_budget")
    );

    m.on(
        "POST",
        "/fb/v27.0/1313131313",
        ok(json!({ "success": true })),
    );
    r.meta
        .set_daily_budget(&user_cred(), "1313131313", 25_000)
        .await
        .unwrap();
    let write = m.request("POST", "/fb/v27.0/1313131313");
    assert_eq!(write.json(), json!({ "daily_budget": 25_000 }));
    assert_graph_auth(&write, USER_TOKEN);
    assert_eq!(
        kind_of(r.meta.set_daily_budget(&user_cred(), "1313131313", 0).await),
        "permanent"
    );
    assert_eq!(
        kind_of(r.meta.set_daily_budget(&page_cred(), "1313131313", 1).await),
        "permanent"
    );

    m.on(
        "GET",
        "/fb/v27.0/act_1111111111/insights",
        ok(graph_fixture(m, "ads_insights_1")),
    );
    m.on(
        "GET",
        "/fb/v27.0/act_1111111111/insights",
        ok(graph_fixture(m, "ads_insights_2")),
    );
    let rows = r
        .meta
        .insights(
            &user_cred(),
            &p,
            date!(2026 - 10 - 01),
            date!(2026 - 10 - 02),
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].date, date!(2026 - 10 - 01));
    assert_eq!(rows[0].spend_minor, 12_345);
    assert_eq!(rows[0].impressions, 10_000);
    assert_eq!(rows[0].clicks, 250);
    assert_eq!(rows[1].spend_minor, 700);
    let first = &m.requests("GET", "/fb/v27.0/act_1111111111/insights")[0];
    assert_eq!(first.param("level"), Some("campaign"));
    assert_eq!(first.param("time_increment"), Some("1"));
    assert_eq!(first.param("limit"), Some("500"));
    assert_eq!(
        first.param("time_range"),
        Some(r#"{"since":"2026-10-01","until":"2026-10-02"}"#)
    );
    // No ad account named, or a range backwards: refused without a call.
    m.clear();
    assert_eq!(
        kind_of(
            r.meta
                .list_adsets(&user_cred(), &public("meta_ads", None))
                .await
        ),
        "permanent"
    );
    assert_eq!(
        kind_of(
            r.meta
                .insights(
                    &user_cred(),
                    &p,
                    date!(2026 - 10 - 02),
                    date!(2026 - 10 - 01)
                )
                .await
        ),
        "permanent"
    );
    assert!(m.recorded().is_empty());
}

// ---------------------------------------------------------------------------------------------
// Refresh
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn refresh_renews_only_expiring_tokens() {
    let r = rig().await;
    let m = &r.mock;
    let soon = Some(OffsetDateTime::now_utc() + Duration::days(3));

    // An expiring Instagram Login token: refresh_access_token, its token in the query.
    m.on(
        "GET",
        "/ig/refresh_access_token",
        ok(json!({ "access_token": "IGAA-refreshed-test", "token_type": "bearer", "expires_in": 5183944 })),
    );
    let ig = Credential::OAuth {
        access_token: IG_LOGIN_TOKEN.into(),
        refresh_token: None,
        expires_at: soon,
        scopes: vec!["instagram_business_basic".into()],
    };
    let renewed = r.meta.refresh(&ig).await.unwrap().unwrap();
    let Credential::OAuth {
        access_token,
        expires_at,
        scopes,
        ..
    } = &renewed
    else {
        panic!("{renewed:?}");
    };
    assert_eq!(access_token, "IGAA-refreshed-test");
    assert!(expires_at.unwrap() > OffsetDateTime::now_utc() + Duration::days(59));
    assert_eq!(scopes, &vec!["instagram_business_basic".to_owned()]);
    let call = m.request("GET", "/ig/refresh_access_token");
    assert_eq!(call.param("grant_type"), Some("ig_refresh_token"));
    assert_eq!(call.param("access_token"), Some(IG_LOGIN_TOKEN));

    // An expiring Facebook user token: fb_exchange_token with the platform app.
    m.on(
        "GET",
        "/fb/v19.0/oauth/access_token",
        ok(json!({ "access_token": "EAAB-renewed-test", "expires_in": 5183944 })),
    );
    let fb = Credential::OAuth {
        access_token: USER_TOKEN.into(),
        refresh_token: None,
        expires_at: soon,
        scopes: vec!["ads_read".into()],
    };
    let renewed = r.meta.refresh(&fb).await.unwrap().unwrap();
    assert!(
        matches!(&renewed, Credential::OAuth { access_token, .. } if access_token == "EAAB-renewed-test")
    );
    let call = m.request("GET", "/fb/v19.0/oauth/access_token");
    assert_eq!(call.param("grant_type"), Some("fb_exchange_token"));
    assert_eq!(call.param("fb_exchange_token"), Some(USER_TOKEN));
    assert_eq!(call.param("client_id"), Some(META_APP_ID));

    // A WhatsApp token from a Facebook Login user, expiring: renewed like the user's token,
    // the number and its account kept.
    m.set(
        "GET",
        "/fb/v19.0/oauth/access_token",
        ok(json!({ "access_token": "EAAB-wa-renewed-test", "expires_in": 5183944 })),
    );
    let wa_user = Credential::WhatsAppCloud {
        phone_number_id: PHONE.into(),
        token: WA_TOKEN.into(),
        waba_id: Some("4444444444".into()),
        expires_at: soon,
    };
    let renewed = r.meta.refresh(&wa_user).await.unwrap().unwrap();
    let Credential::WhatsAppCloud {
        phone_number_id,
        token,
        waba_id,
        expires_at,
    } = &renewed
    else {
        panic!("{renewed:?}");
    };
    assert_eq!(
        (phone_number_id.as_str(), token.as_str(), waba_id.as_deref()),
        (PHONE, "EAAB-wa-renewed-test", Some("4444444444"))
    );
    assert!(expires_at.unwrap() > OffsetDateTime::now_utc() + Duration::days(59));
    let call = &m.requests("GET", "/fb/v19.0/oauth/access_token")[1];
    assert_eq!(call.param("grant_type"), Some("fb_exchange_token"));
    assert_eq!(call.param("fb_exchange_token"), Some(WA_TOKEN));

    // Not expiring soon, no known expiry, a Page token, a system user's WhatsApp token: nothing
    // to do.
    m.clear();
    let wa_later = Credential::WhatsAppCloud {
        phone_number_id: PHONE.into(),
        token: WA_TOKEN.into(),
        waba_id: Some("4444444444".into()),
        expires_at: Some(OffsetDateTime::now_utc() + Duration::days(40)),
    };
    let pasted = Credential::OAuth {
        access_token: USER_TOKEN.into(),
        refresh_token: None,
        expires_at: None,
        scopes: Vec::new(),
    };
    for cred in [
        user_cred(),
        ig_login_cred(),
        wa_later,
        pasted,
        page_cred(),
        wa_cred(None),
    ] {
        assert_eq!(r.meta.refresh(&cred).await.unwrap(), None, "{cred:?}");
    }
    assert!(m.recorded().is_empty());
    // A refused renewal is the provider's error.
    m.set(
        "GET",
        "/ig/refresh_access_token",
        status(400, graph_fixture(m, "error_token_expired")),
    );
    assert_eq!(kind_of(r.meta.refresh(&ig).await), "auth");
}

// ---------------------------------------------------------------------------------------------
// The kind is never guessed
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_missing_or_foreign_kind_is_refused_without_a_call() {
    let r = rig().await;
    let request = post("x", &["https://cdn.test/a.jpg"], None);
    let missing = json!({ "provider": "meta", "external_id": PAGE });
    let foreign = public("sms_line", Some(PAGE));
    for p in [&missing, &foreign] {
        for cred in [page_cred(), user_cred(), ig_login_cred(), wa_cred(None)] {
            let reason = |e: ConnectorError| e.reason().map(str::to_owned);
            let e = r.meta.publish(&cred, p, &request).await.unwrap_err();
            assert_eq!(reason(e).as_deref(), Some("kind_key missing"), "{p}");
            let e = r
                .meta
                .post_metrics(&cred, p, "1234567890_1")
                .await
                .unwrap_err();
            assert_eq!(reason(e).as_deref(), Some("kind_key missing"), "{p}");
            let e = r.meta.account_metrics(&cred, p).await.unwrap_err();
            assert_eq!(reason(e).as_deref(), Some("kind_key missing"), "{p}");
            let e = r.meta.send_text(&cred, p, "1", "x").await.unwrap_err();
            assert_eq!(reason(e).as_deref(), Some("kind_key missing"), "{p}");
            let e = r.meta.on_connected(&cred, p).await.unwrap_err();
            assert_eq!(reason(e).as_deref(), Some("kind_key missing"), "{p}");
            let probe = r.meta.probe(&cred, p).await;
            assert!(!probe.ok);
            assert_eq!(
                probe
                    .error
                    .and_then(|e| e.reason().map(str::to_owned))
                    .as_deref(),
                Some("kind_key missing"),
                "{p}"
            );
        }
    }
    assert!(r.mock.recorded().is_empty(), "nothing was sent");
}

#[tokio::test]
async fn a_refused_media_publish_surfaces_the_mapped_error() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media",
        ok(json!({ "id": "900" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/900",
        ok(json!({ "status_code": "FINISHED" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        status(400, graph_fixture(m, "error_throttle")),
    );
    let e = r
        .meta
        .publish(
            &page_cred(),
            &public("instagram", Some(IG)),
            &post("x", &["https://cdn.test/a.jpg"], None),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "throttle");
    m.set(
        "POST",
        "/fb/v19.0/17841400000000001/media_publish",
        status(400, graph_fixture(m, "error_token_expired")),
    );
    let e = r
        .meta
        .publish(
            &page_cred(),
            &public("instagram", Some(IG)),
            &post("x", &["https://cdn.test/a.jpg"], None),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "auth");
}

// ---------------------------------------------------------------------------------------------
// Secrets echoed by the provider
// ---------------------------------------------------------------------------------------------

/// A Page token with characters that URL and form encoding change.
const ECHO_TOKEN: &str = "EAAB.echo~tok/en+key==";
/// An app secret with characters that URL and form encoding change (the mock checks Graph
/// proofs under the test Meta app's own secret, so this one signs only the token exchanges).
const ECHO_SECRET: &str = "app/secret+echo=value";
/// An authorization code with characters that URL and form encoding change.
const ECHO_CODE: &str = "AQD.code/echo+value==";

/// Graph's answer quoting `message`.
fn quoting(message: String) -> Reply {
    status(
        400,
        json!({ "error": {
            "message": message, "type": "OAuthException", "code": 190, "error_subcode": 460,
        }}),
    )
}

/// Meta repeating a secret of the call in its free text (not as `key=value`), URL- or
/// form-encoded, or where the reason is cut: the reason quotes the provider's words, but never a
/// secret of the call (the token in use, the app secret, the code, the client secret), in the
/// error's `Display` or `Debug`, a probe's result, or a log line.
#[tokio::test]
async fn provider_text_never_echoes_a_secret_of_the_call() {
    let r = rig().await;
    let m = &r.mock;
    let cred = Credential::PageToken {
        page_id: PAGE.into(),
        token: ECHO_TOKEN.into(),
    };
    let path = "/fb/v19.0/6666666666";
    let secrets = [ECHO_TOKEN, META_APP_SECRET];
    // How much provider text precedes the token so that the reason's 300-character cut falls in
    // its middle: the reason starts with "HTTP 400 OAuthException (#190/460): ".
    let lead = 300 - "HTTP 400 OAuthException (#190/460): ".len() - 6;
    for message in [
        format!("The token {ECHO_TOKEN} is invalid for app secret {META_APP_SECRET}"),
        format!(
            "Bad request for {} signed with {}",
            form_encoded(ECHO_TOKEN),
            form_encoded(META_APP_SECRET)
        ),
        format!(
            "Bad request for {} signed with {}",
            lower_encoded(ECHO_TOKEN),
            lower_encoded(META_APP_SECRET)
        ),
        format!("{}{ECHO_TOKEN} trailing words", "x".repeat(lead)),
    ] {
        m.set("GET", path, quoting(message.clone()));
        let e = r.meta.fetch(&cred, "6666666666").await.unwrap_err();
        assert_eq!(e.kind(), "auth", "{message}");
        let reason = e.reason().unwrap().to_owned();
        assert!(reason.contains("***"), "{reason}");
        assert!(
            reason.starts_with("HTTP 400 OAuthException (#190/460): "),
            "{reason}"
        );
        assert_no_echo("the reason", &reason, &secrets);
        assert_no_echo("Display", &e.to_string(), &secrets);
        assert_no_echo("Debug", &format!("{e:?}"), &secrets);
    }
    // The words around the secret are kept: only the secret goes.
    m.set(
        "GET",
        path,
        quoting(format!("The token {ECHO_TOKEN} is invalid")),
    );
    let e = r.meta.fetch(&cred, "6666666666").await.unwrap_err();
    assert_eq!(
        e.reason(),
        Some("HTTP 400 OAuthException (#190/460): The token *** is invalid")
    );

    // A probe's result holds the same redacted reason.
    m.on(
        "GET",
        "/fb/v19.0/me",
        quoting(format!(
            "token {ECHO_TOKEN} expired, proof by {META_APP_SECRET}"
        )),
    );
    let p = r
        .meta
        .probe(&cred, &public("facebook_page", Some(PAGE)))
        .await;
    assert!(!p.ok);
    assert_no_echo("the probe", &format!("{p:?}"), &secrets);
    assert_no_echo(
        "the probe's reason",
        p.error.as_ref().unwrap().reason().unwrap(),
        &secrets,
    );
}

/// The code exchanges carry the code and the client secret in their query or form: echoed back,
/// neither reaches the reason.
#[tokio::test]
async fn a_refused_code_exchange_never_echoes_the_code_or_the_client_secret() {
    // Facebook Login: the code and the Meta app's secret in the query.
    let r = rig().await;
    r.mock.on(
        "GET",
        "/fb/v19.0/oauth/access_token",
        quoting(format!(
            "Code {ECHO_CODE} was refused for {} ({})",
            form_encoded(ECHO_SECRET),
            lower_encoded(ECHO_CODE)
        )),
    );
    let mut app = meta_app();
    app.app_secret = ECHO_SECRET.into();
    let e = r
        .meta
        .exchange(&OAuthApp::Meta(app), &redirect(), ECHO_CODE, None)
        .await
        .unwrap_err();
    let shown = format!("{e} {e:?}");
    assert_no_echo("the Facebook exchange", &shown, &[ECHO_CODE, ECHO_SECRET]);
    assert_eq!(
        r.mock
            .request("GET", "/fb/v19.0/oauth/access_token")
            .param("code"),
        Some(ECHO_CODE)
    );

    // Instagram Login: the code and the Instagram app's secret in the form.
    let r = rig().await;
    let instagram = InstagramApp {
        app_secret: ECHO_SECRET.into(),
        ..instagram_app()
    };
    r.mock.on(
        "POST",
        "/igapi/oauth/access_token",
        status(
            400,
            json!({
                "error_type": "OAuthException",
                "code": 400,
                "error_message": format!(
                    "Invalid code {ECHO_CODE} for client {} {}",
                    form_encoded(ECHO_SECRET),
                    lower_encoded(ECHO_SECRET)
                ),
            }),
        ),
    );
    let e = r
        .meta
        .exchange(
            &OAuthApp::Instagram(instagram),
            &redirect(),
            ECHO_CODE,
            None,
        )
        .await
        .unwrap_err();
    let shown = format!("{e} {e:?}");
    assert_no_echo("the Instagram exchange", &shown, &[ECHO_CODE, ECHO_SECRET]);
}

#[tokio::test]
async fn post_write_transport_failure_is_unknown() {
    for after_headers in [false, true] {
        let addr = broken_response(after_headers).await;
        let base = Url::parse(&format!("http://{addr}/")).unwrap();
        let meta = MetaConnector::new(
            Arc::new(
                jt_outbound::Egress::new(FIXED_HOSTS).with_test_hosts([("meta", addr.to_string())]),
            ),
            MetaBases {
                graph: base.clone(),
                instagram_graph: base.clone(),
                instagram_api: base,
                ..MetaBases::production()
            },
            Arc::new(TestApps::default()),
        );
        for media in [vec![], vec!["https://images.test/photo.jpg"]] {
            let e = meta
                .publish(
                    &page_cred(),
                    &public("facebook_page", Some(PAGE)),
                    &post("hello", &media, None),
                )
                .await
                .unwrap_err();
            assert_eq!(e.kind(), "unknown", "{e}");
            assert!(!e.is_retriable());
        }
        for kind in ["messenger", "instagram_dm"] {
            let e = meta
                .send_text(
                    &page_cred(),
                    &public(kind, Some(PAGE)),
                    "2000000000000001",
                    "hello",
                )
                .await
                .unwrap_err();
            assert_eq!(e.kind(), "unknown", "{e}");
            assert!(!e.is_retriable());
        }
        let e = meta
            .send_text(
                &wa_cred(None),
                &public("whatsapp_cloud", Some(PHONE)),
                "905000000001",
                "hello",
            )
            .await
            .unwrap_err();
        assert_eq!(e.kind(), "unknown", "{e}");
        let e = meta
            .probe(&page_cred(), &public("facebook_page", Some(PAGE)))
            .await
            .error
            .unwrap();
        assert_eq!(e.kind(), "transient", "{e}");
    }
}

#[tokio::test]
async fn adset_metrics_preserve_missing_and_currency_exponent() {
    let r = rig().await;
    let p = public("meta_ads", Some("1111111111"));
    for (currency, spend, expected, exponent) in [("JPY", "123", 123, 0), ("TRY", "12.34", 1234, 2)]
    {
        r.mock.set("GET", "/fb/v27.0/act_1111111111", ok(json!({"account_id":"1111111111","currency":currency,"timezone_name":"Europe/Istanbul"})));
        r.mock.set("GET", "/fb/v27.0/act_1111111111/insights", ok(json!({"data":[{"account_id":"1111111111","adset_id":"222","date_start":"2026-10-01","spend":spend,"clicks":"0"}]})));
        let context = r.meta.account_context(&user_cred(), &p).await.unwrap();
        assert_eq!(context.minor_unit_exponent, exponent);
        let rows = r
            .meta
            .adset_insights(
                &user_cred(),
                &p,
                date!(2026 - 10 - 01),
                date!(2026 - 10 - 02),
            )
            .await
            .unwrap();
        assert_eq!(rows[0].spend_minor, Some(expected));
        assert_eq!(rows[0].impressions, None);
        assert_eq!(rows[0].clicks, Some(0));
        assert_eq!(rows[0].campaign_id, None);
    }
    for spend in [
        json!("bad"),
        json!("-1"),
        json!("1.001"),
        json!("9223372036854775808"),
    ] {
        r.mock.set("GET", "/fb/v27.0/act_1111111111/insights", ok(json!({"data":[{"account_id":"1111111111","adset_id":"222","date_start":"2026-10-01","spend":spend}]})));
        assert!(
            r.meta
                .adset_insights(
                    &user_cred(),
                    &p,
                    date!(2026 - 10 - 01),
                    date!(2026 - 10 - 02)
                )
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn ad_status_meta_and_fake_contract() {
    use jt_app::ports::connectors::AdStatus;
    let r = rig().await;
    r.mock
        .set("POST", "/fb/v27.0/222", ok(json!({"success":true})));
    for (status, wire) in [(AdStatus::Paused, "PAUSED"), (AdStatus::Active, "ACTIVE")] {
        r.meta
            .set_status(&user_cred(), "222", status)
            .await
            .unwrap();
        let requests = r.mock.requests("POST", "/fb/v27.0/222");
        let body: Value = serde_json::from_str(&requests.last().unwrap().body).unwrap();
        assert_eq!(body["status"], wire);
        assert!(body.get("daily_budget").is_none());
    }
    r.mock.set("POST", "/fb/v27.0/222", ok(json!({})));
    assert!(
        r.meta
            .set_status(&user_cred(), "222", AdStatus::Paused)
            .await
            .is_err()
    );
    let p = public("meta_ads", Some("1111111111"));
    r.mock.set(
        "GET",
        "/fb/v27.0/333",
        ok(json!({"account_id":"other","adset_id":"222"})),
    );
    assert!(r.meta.resolve_adset(&user_cred(), &p, "333").await.is_err());
    r.mock.set(
        "GET",
        "/fb/v27.0/333",
        ok(json!({"account_id":"1111111111","adset_id":"222"})),
    );
    assert_eq!(
        r.meta.resolve_adset(&user_cred(), &p, "333").await.unwrap(),
        Some("222".into())
    );
}

#[tokio::test]
async fn account_timezone_uses_meta_facts_with_istanbul_fallback() {
    let r = rig().await;
    let p = public("meta_ads", Some("1111111111"));
    for (timezone, expected) in [
        (json!("America/New_York"), "America/New_York"),
        (json!(null), "Europe/Istanbul"),
        (json!(""), "Europe/Istanbul"),
    ] {
        r.mock.set(
            "GET",
            "/fb/v27.0/act_1111111111",
            ok(json!({
                "account_id":"1111111111", "currency":"TRY", "timezone_name":timezone
            })),
        );
        let context = r.meta.account_context(&user_cred(), &p).await.unwrap();
        assert_eq!(context.timezone, expected);
    }
}

// ---------------------------------------------------------------------------------------------
// The WhatsApp Business app's sign-in (coexistence)
// ---------------------------------------------------------------------------------------------

/// The Meta app with its WhatsApp Embedded Signup configuration.
fn coexistence_apps() -> TestApps {
    let mut apps = TestApps::default();
    if let Some(meta) = apps.meta.as_mut() {
        meta.whatsapp_config_id = Some("wa-config-test".into());
        meta.login_config_id = Some("login-config-test".into());
    }
    apps
}

#[tokio::test]
async fn the_business_app_sign_in_opens_embedded_signup_with_its_extras() {
    let r = rig_with(coexistence_apps()).await;
    let app = OAuthApp::Meta(coexistence_apps().meta.unwrap());
    let url = r
        .meta
        .authorize_url_for(
            &app,
            &redirect(),
            "state-1",
            None,
            Some(OAuthFlow::WhatsappBusinessApp),
        )
        .unwrap();
    assert_eq!(url.host_str(), Some("www.facebook.com"));
    assert_eq!(url.path(), "/v19.0/dialog/oauth");
    let q: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let get = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(get("client_id"), Some(META_APP_ID));
    assert_eq!(get("config_id"), Some("wa-config-test"));
    assert_eq!(get("response_type"), Some("code"));
    assert_eq!(get("override_default_response_type"), Some("true"));
    assert_eq!(get("state"), Some("state-1"));
    assert_eq!(get("redirect_uri"), Some(redirect().as_str()));
    assert_eq!(get("scope"), None);
    let extras: Value = serde_json::from_str(get("extras").unwrap()).unwrap();
    assert_eq!(
        extras,
        json!({
            "setup": {},
            "featureType": "whatsapp_business_app_onboarding",
            "sessionInfoVersion": "3",
        })
    );
    // Without a flow it is Facebook Login as before (its own configuration, no extras).
    let plain = r
        .meta
        .authorize_url_for(&app, &redirect(), "state-1", None, None)
        .unwrap();
    assert!(
        plain.as_str().contains("config_id=login-config-test"),
        "{plain}"
    );
    assert!(!plain.as_str().contains("extras"), "{plain}");

    // No WhatsApp configuration, or another app: refused, nothing built.
    let bare = OAuthApp::Meta(meta_app());
    let refused = r.meta.authorize_url_for(
        &bare,
        &redirect(),
        "s",
        None,
        Some(OAuthFlow::WhatsappBusinessApp),
    );
    assert_eq!(kind_of(refused), "permanent");
    let instagram = OAuthApp::Instagram(InstagramApp {
        app_id: "ig".into(),
        app_secret: "ig-secret".into(),
        comment_scopes: false,
        message_scopes: false,
    });
    let refused = r.meta.authorize_url_for(
        &instagram,
        &redirect(),
        "s",
        None,
        Some(OAuthFlow::WhatsappBusinessApp),
    );
    assert_eq!(kind_of(refused), "permanent");
    assert!(r.mock.recorded().is_empty());
}

/// The business app's code is exchanged once, for the business's token as it is: no
/// `fb_exchange_token`, no `/me/permissions`.
#[tokio::test]
async fn the_business_app_code_is_exchanged_for_the_token_as_it_is() {
    let r = rig_with(coexistence_apps()).await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v19.0/oauth/access_token",
        ok(json!({ "access_token": "EAAB-business-test", "token_type": "bearer", "expires_in": 5_184_000 })),
    );
    let app = OAuthApp::Meta(coexistence_apps().meta.unwrap());
    let before = OffsetDateTime::now_utc();
    let cred = r
        .meta
        .exchange_for(
            &app,
            &redirect(),
            "code-1",
            None,
            Some(OAuthFlow::WhatsappBusinessApp),
        )
        .await
        .unwrap();
    let Credential::OAuth {
        access_token,
        expires_at,
        refresh_token,
        scopes,
    } = cred
    else {
        panic!("an OAuth credential");
    };
    assert_eq!(access_token, "EAAB-business-test");
    assert_eq!(refresh_token, None);
    assert!(scopes.is_empty());
    let expires_at = expires_at.unwrap();
    assert!(expires_at >= before + Duration::days(59), "{expires_at}");
    let exchange = m.request("GET", "/fb/v19.0/oauth/access_token");
    assert_eq!(exchange.param("code"), Some("code-1"));
    assert_eq!(exchange.param("client_id"), Some(META_APP_ID));
    assert_eq!(exchange.param("redirect_uri"), Some(redirect().as_str()));
    assert_eq!(exchange.param("fb_exchange_token"), None);
    assert_eq!(m.recorded().len(), 1, "{:#?}", m.recorded());
}

/// The numbers the sign-in shared: the accounts `debug_token` grants (asked with the app's own
/// token), each account's numbers, and whether each is on the business app.
#[tokio::test]
async fn the_business_app_numbers_come_from_the_shared_accounts() {
    let r = rig_with(coexistence_apps()).await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v19.0/debug_token",
        ok(json!({ "data": {
            "app_id": META_APP_ID,
            "is_valid": true,
            "expires_at": 1_900_000_000,
            "scopes": ["whatsapp_business_management", "whatsapp_business_messaging"],
            "granular_scopes": [
                { "scope": "whatsapp_business_management", "target_ids": ["4444444444"] },
                { "scope": "whatsapp_business_messaging", "target_ids": ["4444444444", "4444444445"] },
            ],
        }})),
    );
    m.on(
        "GET",
        "/fb/v19.0/4444444444/phone_numbers",
        ok(json!({ "data": [{
            "id": PHONE,
            "display_phone_number": "+90 850 000 00 00",
            "verified_name": "Test Atölye",
            "quality_rating": "GREEN",
        }]})),
    );
    m.on(
        "GET",
        "/fb/v19.0/4444444445/phone_numbers",
        status(400, json!({ "error": { "code": 200, "type": "OAuthException", "message": "(#200) no access" } })),
    );
    m.on(
        "GET",
        &format!("/fb/v19.0/{PHONE}"),
        ok(json!({ "id": PHONE, "is_on_biz_app": true, "platform_type": "CLOUD_API" })),
    );
    let business = Credential::OAuth {
        access_token: "EAAB-business-test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec![],
    };
    let assets = r
        .meta
        .list_assets_for(&business, Some(OAuthFlow::WhatsappBusinessApp))
        .await
        .unwrap();
    assert_eq!(assets.len(), 1, "{assets:?}");
    let number = &assets[0];
    assert_eq!(number.kind_key, "whatsapp_cloud");
    assert_eq!(number.external_id, PHONE);
    assert_eq!(number.name, "Test Atölye");
    assert_eq!(
        number.public,
        json!({
            "waba_id": "4444444444",
            "display_phone_number": "+90 850 000 00 00",
            "verified_name": "Test Atölye",
            "quality_rating": "GREEN",
            "onboarding": "whatsapp_business_app",
            "is_on_biz_app": true,
            "platform_type": "CLOUD_API",
        })
    );
    assert_eq!(
        number.credential,
        Credential::WhatsAppCloud {
            phone_number_id: PHONE.into(),
            token: "EAAB-business-test".into(),
            waba_id: Some("4444444444".into()),
            expires_at: Some(OffsetDateTime::from_unix_timestamp(1_900_000_000).unwrap()),
        }
    );
    // `debug_token` is asked with the app's own token (and its proof), the business token
    // inspected in the query only.
    let debugged = m.request("GET", "/fb/v19.0/debug_token");
    assert_eq!(debugged.param("input_token"), Some("EAAB-business-test"));
    assert_graph_auth(&debugged, &format!("{META_APP_ID}|{META_APP_SECRET}"));
    assert_graph_auth(
        &m.request("GET", "/fb/v19.0/4444444444/phone_numbers"),
        "EAAB-business-test",
    );
    // The plain listing is not run.
    assert!(m.requests("GET", "/fb/v19.0/me/accounts").is_empty());
}

/// A shared number Graph says is not on the business app is offered as a plain Cloud API number:
/// it is not tagged as onboarded beside the app, so it is registered and shares nothing.
#[tokio::test]
async fn a_shared_number_graph_says_is_not_on_the_app_is_not_tagged() {
    let r = rig_with(coexistence_apps()).await;
    let m = &r.mock;
    m.on(
        "GET",
        "/fb/v19.0/debug_token",
        ok(json!({ "data": {
            "is_valid": true,
            "granular_scopes": [
                { "scope": "whatsapp_business_management", "target_ids": ["4444444444"] },
            ],
        }})),
    );
    m.on(
        "GET",
        "/fb/v19.0/4444444444/phone_numbers",
        ok(json!({ "data": [{ "id": PHONE, "display_phone_number": "+90 850 000 00 00" }] })),
    );
    m.on(
        "GET",
        &format!("/fb/v19.0/{PHONE}"),
        ok(json!({ "id": PHONE, "is_on_biz_app": false, "platform_type": "CLOUD_API" })),
    );
    let business = Credential::OAuth {
        access_token: "EAAB-business-test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec![],
    };
    let assets = r
        .meta
        .list_assets_for(&business, Some(OAuthFlow::WhatsappBusinessApp))
        .await
        .unwrap();
    assert_eq!(assets.len(), 1, "{assets:?}");
    assert_eq!(assets[0].public["onboarding"], Value::Null);
    assert_eq!(assets[0].public["is_on_biz_app"], false);
}

/// A sign-in that shared no account, or an account without a number, is refused: the owner is
/// told it shared nothing.
#[tokio::test]
async fn a_business_app_sign_in_that_shared_nothing_is_refused() {
    let business = Credential::OAuth {
        access_token: "EAAB-business-test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec![],
    };
    let r = rig_with(coexistence_apps()).await;
    r.mock.on(
        "GET",
        "/fb/v19.0/debug_token",
        ok(json!({ "data": { "is_valid": true, "granular_scopes": [] } })),
    );
    let refused = r
        .meta
        .list_assets_for(&business, Some(OAuthFlow::WhatsappBusinessApp))
        .await;
    assert_eq!(kind_of(refused), "permanent");

    let r = rig_with(coexistence_apps()).await;
    r.mock.on(
        "GET",
        "/fb/v19.0/debug_token",
        ok(json!({ "data": { "granular_scopes": [
            { "scope": "whatsapp_business_management", "target_ids": ["4444444444"] },
        ]}})),
    );
    r.mock.on(
        "GET",
        "/fb/v19.0/4444444444/phone_numbers",
        ok(json!({ "data": [] })),
    );
    let refused = r
        .meta
        .list_assets_for(&business, Some(OAuthFlow::WhatsappBusinessApp))
        .await;
    assert_eq!(kind_of(refused), "permanent");
}

/// A refusal of `debug_token` never repeats the business token it inspected, nor the app's.
#[tokio::test]
async fn a_refused_debug_token_never_echoes_a_token() {
    let r = rig_with(coexistence_apps()).await;
    r.mock.on(
        "GET",
        "/fb/v19.0/debug_token",
        status(
            400,
            json!({ "error": {
                "code": 100,
                "type": "OAuthException",
                "message": format!(
                    "bad input_token EAAB-business-test for {META_APP_ID}|{META_APP_SECRET}"
                ),
            }}),
        ),
    );
    let business = Credential::OAuth {
        access_token: "EAAB-business-test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec![],
    };
    let e = r
        .meta
        .list_assets_for(&business, Some(OAuthFlow::WhatsappBusinessApp))
        .await
        .unwrap_err();
    let reason = e.reason().unwrap_or_default().to_owned();
    assert!(!reason.contains("EAAB-business-test"), "{reason}");
    assert!(!reason.contains(META_APP_SECRET), "{reason}");
}

/// The one-time sharing of the app's contacts and history: `POST /{number}/smb_app_data`, the
/// receipt the answer's `request_id`; another kind asks nothing.
#[tokio::test]
async fn app_sync_asks_smb_app_data_once_per_request() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/5555555555/smb_app_data",
        ok(json!({ "messaging_product": "whatsapp", "request_id": "req-1" })),
    );
    let p = public("whatsapp_cloud", Some(PHONE));
    let receipt = r
        .meta
        .request_app_sync(&wa_cred(Some("4444444444")), &p, AppSync::Contacts)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(receipt.provider_id, "req-1");
    let receipt = r
        .meta
        .request_app_sync(&wa_cred(Some("4444444444")), &p, AppSync::History)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(receipt.provider_id, "req-1");
    let asked = m.requests("POST", "/fb/v19.0/5555555555/smb_app_data");
    assert_eq!(
        asked.iter().map(Recorded::json).collect::<Vec<_>>(),
        [
            json!({ "messaging_product": "whatsapp", "sync_type": "smb_app_state_sync" }),
            json!({ "messaging_product": "whatsapp", "sync_type": "history" }),
        ]
    );
    for request in &asked {
        assert_graph_auth(request, WA_TOKEN);
    }
    // Another kind asks nothing.
    assert_eq!(
        r.meta
            .request_app_sync(
                &page_cred(),
                &public("messenger", Some(PAGE)),
                AppSync::History
            )
            .await
            .unwrap(),
        None
    );
    // Meta took it without naming its id: taken all the same, its id unknown.
    m.set(
        "POST",
        "/fb/v19.0/5555555555/smb_app_data",
        ok(json!({ "messaging_product": "whatsapp" })),
    );
    let receipt = r
        .meta
        .request_app_sync(&wa_cred(None), &p, AppSync::History)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(receipt.provider_id, "");
    // Meta answered, but neither took nor refused it (a server error, a transient Graph error):
    // the request may have been taken, and Meta takes it once, so its outcome is unknown. A
    // throttle took nothing, and an explicit refusal stays one.
    for (answer, kind) in [
        (status(500, json!({})), "unknown"),
        (
            status(
                503,
                json!({ "error": { "code": 2, "is_transient": true, "message": "m" } }),
            ),
            "unknown",
        ),
        (
            status(
                400,
                json!({ "error": { "code": 100, "type": "OAuthException", "message": "(#100) bad" } }),
            ),
            "permanent",
        ),
        (status(429, json!({})), "throttle"),
    ] {
        m.set("POST", "/fb/v19.0/5555555555/smb_app_data", answer);
        let out = r
            .meta
            .request_app_sync(&wa_cred(None), &p, AppSync::History)
            .await;
        assert_eq!(kind_of(out), kind);
    }
}

// ---------------------------------------------------------------------------------------------
// Comment scopes behind the platform flags (plan 2026-10-30-inbox-comments-marketplace-plan.md,
// task M3; spec §8.1)
// ---------------------------------------------------------------------------------------------

fn scope_of(url: &Url) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == "scope")
        .map(|(_, v)| v.into_owned())
}

#[tokio::test]
async fn authorize_url_omits_comment_scopes_when_flag_off() {
    let r = rig().await;
    let url = r
        .meta
        .authorize_url(&OAuthApp::Meta(meta_app()), &redirect(), "state-1", None)
        .unwrap();
    // Byte for byte the URL of before the flag.
    assert_eq!(
        url.as_str(),
        format!(
            "https://www.facebook.com/v19.0/dialog/oauth?client_id={META_APP_ID}&redirect_uri={}&state=state-1&response_type=code&scope={}",
            url::form_urlencoded::byte_serialize(redirect().as_str().as_bytes())
                .collect::<String>(),
            url::form_urlencoded::byte_serialize(FACEBOOK_SCOPES.join(",").as_bytes())
                .collect::<String>(),
        )
    );
    let ig = r
        .meta
        .authorize_url(
            &OAuthApp::Instagram(instagram_app()),
            &redirect(),
            "s",
            None,
        )
        .unwrap();
    assert_eq!(scope_of(&ig), Some(INSTAGRAM_SCOPES.join(",")));
}

#[tokio::test]
async fn authorize_url_appends_comment_scopes_when_flag_on() {
    let r = rig().await;
    let mut meta = meta_app();
    meta.comment_scopes = true;
    let url = r
        .meta
        .authorize_url(&OAuthApp::Meta(meta), &redirect(), "state-1", None)
        .unwrap();
    let expected: Vec<&str> = FACEBOOK_SCOPES
        .iter()
        .chain(FACEBOOK_COMMENT_SCOPES)
        .copied()
        .collect();
    assert_eq!(scope_of(&url), Some(expected.join(",")));
}

#[tokio::test]
async fn login_config_url_unchanged_by_the_flag() {
    let r = rig().await;
    let mut off = meta_app();
    off.login_config_id = Some("cfg-test".into());
    let mut on = off.clone();
    on.comment_scopes = true;
    let url = |app: jt_app::ports::connectors::MetaApp| {
        r.meta
            .authorize_url(&OAuthApp::Meta(app), &redirect(), "s", None)
            .unwrap()
    };
    // The login configuration in Meta's dashboard is what grants them.
    assert_eq!(url(off).as_str(), url(on).as_str());
}

#[tokio::test]
async fn instagram_authorize_appends_its_comment_scopes_when_flag_on() {
    let r = rig().await;
    let mut instagram = instagram_app();
    instagram.comment_scopes = true;
    let url = r
        .meta
        .authorize_url(&OAuthApp::Instagram(instagram), &redirect(), "s", None)
        .unwrap();
    let expected: Vec<&str> = INSTAGRAM_SCOPES
        .iter()
        .chain(INSTAGRAM_COMMENT_SCOPES)
        .copied()
        .collect();
    assert_eq!(scope_of(&url), Some(expected.join(",")));
}

/// The Instagram app's message flag adds `instagram_business_manage_messages` to Instagram
/// Login's request, and only that; with the comment flag too, which already asks for it, each
/// scope is asked for once. Off, the URL is byte for byte what it was before the flag.
#[tokio::test]
async fn instagram_authorize_appends_the_message_scope_when_its_flag_is_on() {
    let r = rig().await;
    let url = |app: InstagramApp| {
        r.meta
            .authorize_url(&OAuthApp::Instagram(app), &redirect(), "state-1", None)
            .unwrap()
    };
    assert_eq!(
        INSTAGRAM_MESSAGE_SCOPES,
        ["instagram_business_manage_messages"]
    );
    assert_eq!(
        INSTAGRAM_MESSAGES_SCOPE,
        "instagram_business_manage_messages"
    );
    // Off: exactly the URL of before.
    assert_eq!(
        url(instagram_app()).as_str(),
        format!(
            "https://www.instagram.com/oauth/authorize/?client_id={INSTAGRAM_APP_ID}&redirect_uri={}&response_type=code&scope={}&state=state-1#weblink",
            url::form_urlencoded::byte_serialize(redirect().as_str().as_bytes())
                .collect::<String>(),
            url::form_urlencoded::byte_serialize(INSTAGRAM_SCOPES.join(",").as_bytes())
                .collect::<String>(),
        )
    );
    // On.
    let messages = InstagramApp {
        message_scopes: true,
        ..instagram_app()
    };
    let expected: Vec<&str> = INSTAGRAM_SCOPES
        .iter()
        .chain(INSTAGRAM_MESSAGE_SCOPES)
        .copied()
        .collect();
    assert_eq!(scope_of(&url(messages)), Some(expected.join(",")));
    // With the comment flag: the comment scopes, the message scope among them once.
    let both = InstagramApp {
        comment_scopes: true,
        message_scopes: true,
        ..instagram_app()
    };
    let expected: Vec<&str> = INSTAGRAM_SCOPES
        .iter()
        .chain(INSTAGRAM_COMMENT_SCOPES)
        .copied()
        .collect();
    assert_eq!(scope_of(&url(both)), Some(expected.join(",")));
    // The Meta app's request never carries it.
    let mut meta = meta_app();
    meta.comment_scopes = true;
    let fb = r
        .meta
        .authorize_url(&OAuthApp::Meta(meta), &redirect(), "s", None)
        .unwrap();
    assert!(!scope_of(&fb).unwrap().contains("instagram_business_"));
}

/// Facebook Login's scopes with the comment ones, as a grant holding them records them.
fn comment_grant_scopes() -> Vec<&'static str> {
    FACEBOOK_SCOPES
        .iter()
        .chain(FACEBOOK_COMMENT_SCOPES)
        .copied()
        .collect()
}

#[tokio::test]
async fn page_subscription_without_grant_is_exactly_todays_fields() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/1234567890/subscribed_apps";
    m.on("POST", path, ok(json!({ "success": true })));
    // Today's scopes: messages and leads, no comments.
    let p = granted("facebook_page", FACEBOOK_SCOPES);
    let facts = r.meta.on_connected(&page_cred(), &p).await.unwrap();
    assert_eq!(facts, json!({ "subscribed": true, "leadgen": true }));
    let with_leadgen = fields_with_leadgen();
    assert_eq!(
        m.request("POST", path).param("subscribed_fields"),
        Some(with_leadgen.as_str())
    );
}

#[tokio::test]
async fn page_subscription_with_grant_adds_feed() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/1234567890/subscribed_apps";
    m.on("POST", path, ok(json!({ "success": true })));
    // Every kind on the page asks for the same union: Meta replaces the fields on each call.
    for kind in ["facebook_page", "messenger", "instagram_dm"] {
        m.clear();
        let facts = r
            .meta
            .on_connected(&page_cred(), &granted(kind, &comment_grant_scopes()))
            .await
            .unwrap();
        assert_eq!(
            facts,
            json!({ "subscribed": true, "leadgen": true, "feed": true }),
            "{kind}"
        );
        let fields = format!("{},{PAGE_FEED_FIELD}", fields_with_leadgen());
        assert_eq!(
            m.request("POST", path).param("subscribed_fields"),
            Some(fields.as_str()),
            "{kind}"
        );
    }
    assert_eq!(PAGE_FEED_FIELD, "feed");
}

/// Graph refusing the subscription for want of the permission of `field`.
fn refuses_field(field: &str) -> Reply {
    status(
        403,
        json!({ "error": {
            "message": format!("(#200) To subscribe to the {field} field, one of these permissions is needed: pages_read_user_content"),
            "type": "OAuthException",
            "code": 200,
        }}),
    )
}

#[tokio::test]
async fn refused_feed_is_dropped_and_retried() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/1234567890/subscribed_apps";
    m.on("POST", path, refuses_field("feed"));
    m.on("POST", path, ok(json!({ "success": true })));
    let facts = r
        .meta
        .on_connected(
            &page_cred(),
            &granted("facebook_page", &comment_grant_scopes()),
        )
        .await
        .unwrap();
    assert_eq!(
        facts,
        json!({ "subscribed": true, "leadgen": true, "feed": false })
    );
    let asked: Vec<Option<String>> = m
        .requests("POST", path)
        .iter()
        .map(|c| c.param("subscribed_fields").map(str::to_owned))
        .collect();
    assert_eq!(
        asked,
        [
            Some(format!("{},{PAGE_FEED_FIELD}", fields_with_leadgen())),
            Some(fields_with_leadgen()),
        ]
    );
}

#[tokio::test]
async fn refused_leadgen_and_feed_both_dropped() {
    let r = rig().await;
    let m = &r.mock;
    let path = "/fb/v19.0/1234567890/subscribed_apps";
    m.on("POST", path, refuses_field("leadgen"));
    m.on("POST", path, refuses_field("feed"));
    m.on("POST", path, ok(json!({ "success": true })));
    let facts = r
        .meta
        .on_connected(
            &page_cred(),
            &granted("facebook_page", &comment_grant_scopes()),
        )
        .await
        .unwrap();
    assert_eq!(
        facts,
        json!({ "subscribed": true, "leadgen": false, "feed": false })
    );
    let asked: Vec<Option<String>> = m
        .requests("POST", path)
        .iter()
        .map(|c| c.param("subscribed_fields").map(str::to_owned))
        .collect();
    assert_eq!(
        asked,
        [
            Some(format!("{},{PAGE_FEED_FIELD}", fields_with_leadgen())),
            Some(format!("{PAGE_MESSAGING_FIELDS},{PAGE_FEED_FIELD}")),
            Some(PAGE_MESSAGING_FIELDS.to_owned()),
        ]
    );
}

/// An Instagram Login token granted its scopes and `extra`.
fn ig_login_granted(extra: &[&str]) -> Credential {
    Credential::OAuth {
        access_token: IG_LOGIN_TOKEN.into(),
        refresh_token: None,
        expires_at: Some(OffsetDateTime::now_utc() + Duration::days(50)),
        scopes: INSTAGRAM_SCOPES
            .iter()
            .chain(extra)
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

#[tokio::test]
async fn instagram_login_subscribes_comment_fields_with_grant() {
    let r = rig().await;
    let m = &r.mock;
    let path = format!("/ig/{IG}/subscribed_apps");
    m.on("POST", &path, ok(json!({ "success": true })));
    // Comments only.
    let facts = r
        .meta
        .on_connected(
            &ig_login_granted(&["instagram_business_manage_comments"]),
            &public("instagram", Some(IG)),
        )
        .await
        .unwrap();
    assert_eq!(facts, json!({ "subscribed": true }));
    let call = m.request("POST", &path);
    assert_eq!(
        call.param("subscribed_fields"),
        Some("comments,live_comments")
    );
    assert_eq!(call.bearer(), Some(IG_LOGIN_TOKEN));
    // With the messages scope, its messages, their postbacks and (with the comment permission
    // the echoes need) the echoes of its own replies too.
    m.clear();
    r.meta
        .on_connected(
            &ig_login_granted(INSTAGRAM_COMMENT_SCOPES),
            &public("instagram", Some(IG)),
        )
        .await
        .unwrap();
    assert_eq!(
        m.request("POST", &path).param("subscribed_fields"),
        Some("comments,live_comments,messages,messaging_postbacks,message_echoes")
    );
    // Best effort: a refusal is a fact, not the error; asked once more with the fields of
    // before the extras.
    m.clear();
    m.set(
        "POST",
        &path,
        status(403, graph_fixture(m, "error_permission")),
    );
    let facts = r
        .meta
        .on_connected(
            &ig_login_granted(INSTAGRAM_COMMENT_SCOPES),
            &public("instagram", Some(IG)),
        )
        .await
        .unwrap();
    assert_eq!(facts, json!({ "subscribed": false }));
    let asked: Vec<Option<String>> = m
        .requests("POST", &path)
        .iter()
        .map(|c| c.param("subscribed_fields").map(str::to_owned))
        .collect();
    assert_eq!(
        asked,
        [
            Some("comments,live_comments,messages,messaging_postbacks,message_echoes".to_owned()),
            Some("comments,live_comments,messages".to_owned()),
        ]
    );
}

/// An Instagram Login grant with the messages permission and no comment permission subscribes
/// the account to its direct messages, from either kind the token serves (`instagram`,
/// `instagram_dm`: the same token, the same account, the same union); without the echoes, whose
/// permission (by Meta's fields reference) is the comment one. A grant with neither asks
/// nothing, as before.
#[tokio::test]
async fn instagram_login_subscribes_its_messages_with_the_messages_permission() {
    let r = rig().await;
    let m = &r.mock;
    let path = format!("/ig/{IG}/subscribed_apps");
    m.on("POST", &path, ok(json!({ "success": true })));
    assert_eq!(INSTAGRAM_MESSAGING_FIELDS, "messages,messaging_postbacks");
    assert_eq!(INSTAGRAM_ECHO_FIELD, "message_echoes");
    for kind in ["instagram", "instagram_dm"] {
        m.clear();
        let facts = r
            .meta
            .on_connected(
                &ig_login_granted(INSTAGRAM_MESSAGE_SCOPES),
                &public(kind, Some(IG)),
            )
            .await
            .unwrap();
        assert_eq!(facts, json!({ "subscribed": true }), "{kind}");
        let call = m.request("POST", &path);
        assert_eq!(
            call.param("subscribed_fields"),
            Some(INSTAGRAM_MESSAGING_FIELDS),
            "{kind}"
        );
        assert_eq!(call.bearer(), Some(IG_LOGIN_TOKEN), "{kind}");
    }
    // A refusal of the extras keeps the messages.
    m.clear();
    m.set(
        "POST",
        &path,
        status(403, graph_fixture(m, "error_permission")),
    );
    r.meta
        .on_connected(
            &ig_login_granted(INSTAGRAM_MESSAGE_SCOPES),
            &public("instagram_dm", Some(IG)),
        )
        .await
        .unwrap();
    let asked: Vec<Option<String>> = m
        .requests("POST", &path)
        .iter()
        .map(|c| c.param("subscribed_fields").map(str::to_owned))
        .collect();
    assert_eq!(
        asked,
        [
            Some(INSTAGRAM_MESSAGING_FIELDS.to_owned()),
            Some("messages".to_owned())
        ]
    );
    // Neither comments nor messages: nothing asked, for either kind.
    m.clear();
    for kind in ["instagram", "instagram_dm"] {
        let facts = r
            .meta
            .on_connected(&ig_login_cred(), &public(kind, Some(IG)))
            .await
            .unwrap();
        assert_eq!(facts, Value::Null, "{kind}");
    }
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn probe_reports_comment_grant_facts() {
    let r = rig().await;
    r.mock.on(
        "GET",
        "/fb/v19.0/me",
        ok(json!({ "id": PAGE, "name": "Kahve" })),
    );
    r.mock.on(
        "GET",
        "/fb/v19.0/me/subscribed_apps",
        ok(json!({ "data": [] })),
    );
    let p = r
        .meta
        .probe(
            &page_cred(),
            &granted("facebook_page", &comment_grant_scopes()),
        )
        .await;
    assert!(p.ok, "{p:?}");
    assert_eq!(
        p.facts["comments"],
        json!({ "read": true, "reply": true, "hide": true, "delete_others": true, "private_reply": true })
    );
    // Without the grant the facts are today's: no comments.
    let p = r
        .meta
        .probe(&page_cred(), &granted("facebook_page", FACEBOOK_SCOPES))
        .await;
    assert!(p.ok, "{p:?}");
    assert_eq!(p.facts.get("comments"), None);
}

#[tokio::test]
async fn instagram_login_assets_add_instagram_dm_with_messages_scope() {
    let r = rig().await;
    r.mock.on(
        "GET",
        "/ig/me",
        ok(json!({ "user_id": IG, "username": "kahve" })),
    );
    let kinds = |assets: Vec<jt_app::ports::connectors::Asset>| -> Vec<String> {
        assets.into_iter().map(|a| a.kind_key).collect()
    };
    assert_eq!(
        kinds(r.meta.list_assets(&ig_login_cred()).await.unwrap()),
        ["instagram"]
    );
    assert_eq!(
        kinds(
            r.meta
                .list_assets(&ig_login_granted(INSTAGRAM_COMMENT_SCOPES))
                .await
                .unwrap()
        ),
        ["instagram", "instagram_dm"]
    );
}

#[tokio::test]
async fn instagram_login_dm_send_goes_to_graph_instagram() {
    let r = rig().await;
    let path = format!("/ig/{IG}/messages");
    r.mock.on(
        "POST",
        &path,
        ok(json!({ "recipient_id": "9990001", "message_id": "m_ig" })),
    );
    let receipt = r
        .meta
        .send_text(
            &ig_login_granted(INSTAGRAM_COMMENT_SCOPES),
            &public("instagram_dm", Some(IG)),
            "9990001",
            "Merhaba",
        )
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "m_ig");
    let call = r.mock.request("POST", &path);
    assert_eq!(
        call.json(),
        json!({ "recipient": { "id": "9990001" }, "message": { "text": "Merhaba" } })
    );
    assert_eq!(call.bearer(), Some(IG_LOGIN_TOKEN));
    // Without the messages scope: refused, nothing sent.
    r.mock.clear();
    let e = r
        .meta
        .send_text(
            &ig_login_granted(&["instagram_business_manage_comments"]),
            &public("instagram_dm", Some(IG)),
            "9990001",
            "Merhaba",
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permission");
    assert!(r.mock.recorded().is_empty());
}

// ---------------------------------------------------------------------------------------------
// Insights through Instagram Login (spec D29)
// ---------------------------------------------------------------------------------------------

#[test]
fn instagram_login_asks_for_insights_whatever_the_flags() {
    assert!(INSTAGRAM_SCOPES.contains(&INSTAGRAM_INSIGHTS_SCOPE));
    assert_eq!(
        INSTAGRAM_INSIGHTS_SCOPE,
        "instagram_business_manage_insights"
    );
    // Still no comment permission among the scopes asked for without the flags.
    for kind in ["facebook_page", "instagram"] {
        assert!(
            !jt_connector::comment_grant(kind, FACEBOOK_SCOPES).enabled(),
            "{kind}"
        );
        assert!(
            !jt_connector::comment_grant(kind, INSTAGRAM_SCOPES).enabled(),
            "{kind}"
        );
    }
}

#[tokio::test]
async fn instagram_login_probe_says_whether_insights_are_granted() {
    let r = rig().await;
    r.mock
        .on("GET", "/ig/me", ok(graph_fixture(&r.mock, "ig_me")));
    // A grant of before the insights scope: the probe says so, the account is still reached.
    let earlier = Credential::OAuth {
        access_token: IG_LOGIN_TOKEN.into(),
        refresh_token: None,
        expires_at: Some(OffsetDateTime::now_utc() + Duration::days(50)),
        scopes: vec![
            "instagram_business_basic".into(),
            "instagram_business_content_publish".into(),
        ],
    };
    let p = r.meta.probe(&earlier, &public("instagram", None)).await;
    assert!(p.ok, "{p:?}");
    assert_eq!(p.facts["insights"], json!(false));
    let p = r
        .meta
        .probe(&ig_login_cred(), &public("instagram", None))
        .await;
    assert_eq!(p.facts["insights"], json!(true));
}

/// A story is read from its address alone: no token, no redirect, no fresh address asked for, on
/// Meta's media hosts only; once the address no longer serves it, it is gone.
#[tokio::test]
async fn a_story_is_read_from_its_address_alone_and_is_gone_once_it_no_longer_serves() {
    let r = rig().await;
    let m = &r.mock;
    let story = m.base("/cdn/ig_messaging_cdn/?asset_id=5&signature=s");
    m.on(
        "GET",
        "/cdn/ig_messaging_cdn/",
        raw(200, "\u{ff}\u{d8}").with_header("content-type", "image/jpeg"),
    );
    let ig = public("instagram_dm", Some(IG));
    let media = r
        .meta
        .fetch_story(&ig, story.as_str(), 1024)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(media.mime, "image/jpeg");
    let download = m.request("GET", "/cdn/ig_messaging_cdn/");
    assert_eq!(
        download.bearer(),
        None,
        "no token goes to a story's address"
    );
    assert_eq!(download.param("access_token"), None);
    assert_eq!(m.recorded().len(), 1);

    // An expired story (a refusal, a redirect): gone, and Graph is never asked for it again.
    m.clear();
    let expired = m.base("/cdn/expired?oe=1");
    m.on("GET", "/cdn/expired", raw(403, "URL signature expired"));
    let moved = m.base("/cdn/moved");
    m.on(
        "GET",
        "/cdn/moved",
        raw(302, "").with_header("location", m.base("/cdn/elsewhere").as_str()),
    );
    for address in [expired.as_str(), moved.as_str()] {
        let e = r.meta.fetch_story(&ig, address, 1024).await;
        assert_eq!(kind_of(e), "permanent", "{address}");
    }
    assert!(m.requests("GET", "/cdn/elsewhere").is_empty());
    assert!(
        m.recorded().iter().all(|q| q.path.starts_with("/cdn/")),
        "only the addresses were asked: {:?}",
        m.recorded()
    );

    // Off Meta's media hosts, nothing is asked at all; larger than allowed is refused.
    m.clear();
    for address in [
        "https://media.example.invalid/story.jpg",
        "http://lookaside.fbsbx.com/story.jpg",
        "https://user:pass@scontent.xx.fbcdn.net/story.jpg",
        "",
    ] {
        let e = r.meta.fetch_story(&ig, address, 1024).await;
        assert_eq!(kind_of(e), "permanent", "{address}");
    }
    assert!(m.recorded().is_empty());
    let e = r
        .meta
        .fetch_story(&ig, story.as_str(), 1)
        .await
        .unwrap_err();
    assert!(format!("{e:?}").contains("too large"), "{e:?}");
    // Another kind asks nothing.
    m.clear();
    assert_eq!(
        r.meta
            .fetch_story(&public("whatsapp_cloud", Some(PHONE)), story.as_str(), 1024)
            .await
            .unwrap(),
        None
    );
    assert!(m.recorded().is_empty());
}

/// For the automatic replies' model a story is read only when it is an image within the bytes
/// allowed: a video is told by its response's type, a larger file as too large, and an address
/// that no longer serves it is gone, as for a person's look.
#[tokio::test]
async fn a_story_for_the_model_is_an_image_within_its_bytes_or_only_what_it_is() {
    use jt_app::ports::connectors::StoryImage;
    let r = rig().await;
    let m = &r.mock;
    let ig = public("instagram_dm", Some(IG));
    m.on(
        "GET",
        "/cdn/image",
        raw(200, "\u{ff}\u{d8}").with_header("content-type", "image/jpeg"),
    );
    m.on(
        "GET",
        "/cdn/video",
        raw(200, "not read").with_header("content-type", "video/mp4"),
    );
    m.on("GET", "/cdn/gone", raw(404, "gone"));
    let (image, video, gone) = (
        m.base("/cdn/image"),
        m.base("/cdn/video"),
        m.base("/cdn/gone"),
    );
    let Some(StoryImage::Image(media)) = r
        .meta
        .fetch_story_image(&ig, image.as_str(), 1024)
        .await
        .unwrap()
    else {
        panic!("an image");
    };
    assert_eq!(media.mime, "image/jpeg");
    assert_eq!(
        r.meta
            .fetch_story_image(&ig, video.as_str(), 1024)
            .await
            .unwrap(),
        Some(StoryImage::Video)
    );
    assert_eq!(
        kind_of(r.meta.fetch_story_image(&ig, gone.as_str(), 1024).await),
        "permanent"
    );
    let large = m.base("/cdn/image");
    assert_eq!(
        r.meta
            .fetch_story_image(&ig, large.as_str(), 1)
            .await
            .unwrap(),
        Some(StoryImage::TooLarge)
    );
    assert!(
        m.recorded().iter().all(|q| q.bearer().is_none()),
        "no token goes to a story's address"
    );
    m.clear();
    assert_eq!(
        r.meta
            .fetch_story_image(&public("whatsapp_cloud", Some(PHONE)), large.as_str(), 1024)
            .await
            .unwrap(),
        None
    );
    assert!(m.recorded().is_empty());
}

// ---------------------------------------------------------------------------------------------
// Sending files
// ---------------------------------------------------------------------------------------------

/// A file sent from the store's send address, served as `mime`.
fn outbound(
    kind: jt_app::ports::connectors::OutboundFileKind,
    mime: &str,
    name: &str,
    voice: bool,
) -> jt_app::ports::connectors::OutboundFile {
    jt_app::ports::connectors::OutboundFile {
        url: "https://files.example.com/files/f1?purpose=send&send=s1&type=x".into(),
        kind,
        mime: mime.into(),
        filename: name.into(),
        voice,
    }
}

#[tokio::test]
async fn whatsapp_sends_each_kind_of_file_by_its_link() {
    use jt_app::ports::connectors::OutboundFileKind as K;
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        "/fb/v19.0/5555555555/messages",
        ok(json!({ "messaging_product": "whatsapp", "messages": [ { "id": "wamid.TEST-FILE" } ] })),
    );
    let url = "https://files.example.com/files/f1?purpose=send&send=s1&type=x";
    for (file, caption, body) in [
        (
            outbound(K::Document, "application/pdf", "teklif.pdf", false),
            "Teklif ekte",
            json!({ "document": { "link": url, "caption": "Teklif ekte", "filename": "teklif.pdf" } }),
        ),
        (
            outbound(K::Video, "video/mp4", "", false),
            "",
            json!({ "video": { "link": url } }),
        ),
        (
            outbound(K::Audio, "audio/ogg", "", true),
            "",
            json!({ "audio": { "link": url, "voice": true } }),
        ),
        (
            outbound(K::Audio, "audio/mpeg", "", false),
            "",
            json!({ "audio": { "link": url } }),
        ),
        (
            outbound(K::Sticker, "image/webp", "", false),
            "",
            json!({ "sticker": { "link": url } }),
        ),
    ] {
        m.clear();
        let receipt = r
            .meta
            .send_file(
                &wa_cred(None),
                &public("whatsapp_cloud", Some(PHONE)),
                "905551111111",
                &file,
                caption,
            )
            .await
            .unwrap();
        assert_eq!(receipt.provider_id, "wamid.TEST-FILE");
        let mut want = json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": "905551111111",
            "type": file.kind.key(),
        });
        let kind = file.kind.key();
        want[kind] = body[kind].clone();
        let sent = m.request("POST", "/fb/v19.0/5555555555/messages");
        assert_eq!(sent.json(), want, "{kind}");
        assert_graph_auth(&sent, WA_TOKEN);
    }
    // A caption on a voice note or a sticker, a type WhatsApp does not take for the kind, a
    // caption past 1024 characters: refused, no call.
    m.clear();
    let long = "a".repeat(1025);
    for (file, caption) in [
        (outbound(K::Audio, "audio/ogg", "", true), "x"),
        (outbound(K::Sticker, "image/webp", "", false), "x"),
        (outbound(K::Image, "image/gif", "", false), ""),
        (outbound(K::Document, "text/html", "a.html", false), ""),
        (
            outbound(K::Document, "application/pdf", "a.pdf", false),
            long.as_str(),
        ),
    ] {
        assert_eq!(
            kind_of(
                r.meta
                    .send_file(
                        &wa_cred(None),
                        &public("whatsapp_cloud", Some(PHONE)),
                        "905551111111",
                        &file,
                        caption,
                    )
                    .await
            ),
            "permanent",
            "{file:?}"
        );
    }
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn instagram_and_messenger_send_a_file_as_an_attachment_by_its_url() {
    use jt_app::ports::connectors::OutboundFileKind as K;
    let r = rig().await;
    let m = &r.mock;
    let url = "https://files.example.com/files/f1?purpose=send&send=s1&type=x";
    // Through a Page: Messenger, and an Instagram account linked to one.
    m.on(
        "POST",
        "/fb/v19.0/me/messages",
        ok(json!({ "recipient_id": "2000000000000001", "message_id": "m_FILE" })),
    );
    for (kind, file, attachment) in [
        (
            "messenger",
            outbound(K::Document, "application/pdf", "a.pdf", false),
            "file",
        ),
        (
            "messenger",
            outbound(K::Audio, "audio/mpeg", "", false),
            "audio",
        ),
        (
            "instagram_dm",
            outbound(K::Image, "image/jpeg", "", false),
            "image",
        ),
        (
            "instagram_dm",
            outbound(K::Video, "video/mp4", "", false),
            "video",
        ),
    ] {
        m.clear();
        let receipt = r
            .meta
            .send_file(
                &page_cred(),
                &public(kind, Some(PAGE)),
                "2000000000000001",
                &file,
                "",
            )
            .await
            .unwrap();
        assert_eq!(receipt.provider_id, "m_FILE");
        let sent = m.request("POST", "/fb/v19.0/me/messages");
        assert_eq!(
            sent.json(),
            json!({
                "recipient": { "id": "2000000000000001" },
                "messaging_type": "RESPONSE",
                "message": { "attachment": { "type": attachment, "payload": { "url": url, "is_reusable": false } } },
            })
        );
        assert_graph_auth(&sent, PAGE_TOKEN);
    }
    // An Instagram Login account: on graph.instagram.com, with its messages scope.
    let path = format!("/ig/{IG}/messages");
    m.on(
        "POST",
        &path,
        ok(json!({ "recipient_id": "9990001", "message_id": "m_ig_file" })),
    );
    let receipt = r
        .meta
        .send_file(
            &ig_login_granted(INSTAGRAM_COMMENT_SCOPES),
            &public("instagram_dm", Some(IG)),
            "9990001",
            &outbound(K::Image, "image/png", "", false),
            "",
        )
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "m_ig_file");
    let call = m.request("POST", &path);
    assert_eq!(
        call.json(),
        json!({ "recipient": { "id": "9990001" }, "message": { "attachment": { "type": "image", "payload": { "url": url } } } })
    );
    assert_eq!(call.bearer(), Some(IG_LOGIN_TOKEN));
    // No text rides with an attachment, no sticker goes, and without the messages scope nothing
    // goes: refused, no call.
    m.clear();
    let image = outbound(K::Image, "image/jpeg", "", false);
    assert_eq!(
        kind_of(
            r.meta
                .send_file(
                    &page_cred(),
                    &public("messenger", Some(PAGE)),
                    "1",
                    &image,
                    "x"
                )
                .await
        ),
        "permanent"
    );
    assert_eq!(
        kind_of(
            r.meta
                .send_file(
                    &page_cred(),
                    &public("messenger", Some(PAGE)),
                    "1",
                    &outbound(K::Sticker, "image/webp", "", false),
                    ""
                )
                .await
        ),
        "permanent"
    );
    assert_eq!(
        kind_of(
            r.meta
                .send_file(
                    &ig_login_granted(&["instagram_business_manage_comments"]),
                    &public("instagram_dm", Some(IG)),
                    "9990001",
                    &image,
                    ""
                )
                .await
        ),
        "permission"
    );
    assert!(m.recorded().is_empty());
}

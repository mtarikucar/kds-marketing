//! Instagram Unified Login (Meta's "Instagram API with Unified Login") against the in-process
//! Graph mock: its sign-in, its accounts, and every call an account connected through it makes,
//! on `graph.facebook.com`, under the account's own id. Every rig checks, when dropped, that each
//! Graph call carried its proof and no token in its URL.

mod support;

use jt_app::ports::connectors::{
    Connector, InsightsReader, LeadGenFetcher, MessagingSender, ModerationAction, OAuthApp,
    OAuthFlow, OAuthProvider, PublicKind, PublicSurface, PublicTarget, PublishRequest, Publisher,
    WebhookMedia,
};
use jt_app::ports::message_media::MediaKind;
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use support::*;
use time::{Duration, OffsetDateTime};
use url::Url;

const CONFIG: &str = "ig-unified-config-test";
const TOKEN: &str = "EAAB-unified-test";
const IG: &str = "17841400000000001";
const OTHER_IG: &str = "17841400000000002";
const COMMENT: &str = "18000000000000001";
const SCOPES: &[&str] = &[
    "instagram_basic",
    "instagram_content_publish",
    "instagram_manage_comments",
    "instagram_manage_messages",
    "instagram_manage_insights",
];

fn unified_apps() -> TestApps {
    let mut apps = TestApps::default();
    if let Some(meta) = apps.meta.as_mut() {
        meta.instagram_config_id = Some(format!(" {CONFIG} "));
        meta.login_config_id = Some("login-config-test".into());
    }
    apps
}

fn cred(scopes: &[&str]) -> Credential {
    Credential::InstagramAccount {
        account_id: IG.into(),
        token: TOKEN.into(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
        expires_at: None,
        business_id: Some("555000111".into()),
    }
}

fn public(kind: &str) -> Value {
    json!({
        "provider": "meta",
        "kind_key": kind,
        "external_id": IG,
        "access": { "kind": "instagram_account", "app": "meta" },
    })
}

fn redirect() -> Url {
    Url::parse("https://panel.test/oauth/callback/meta").unwrap()
}

fn interim(token: &str) -> Credential {
    Credential::OAuth {
        access_token: token.into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec![],
    }
}

fn target() -> PublicTarget {
    PublicTarget {
        kind: PublicKind::Comment,
        external_id: COMMENT.into(),
        parent_external_id: None,
        subject_external_id: Some("17900000000000001".into()),
    }
}

/// Every call so far went to Graph with the account's own token, none to a `/me` or another host.
fn assert_only_the_account(m: &Mock) {
    for call in m.recorded() {
        assert!(call.path.starts_with("/fb/"), "{}", call.line());
        assert!(!call.path.split('/').any(|s| s == "me"), "{}", call.line());
        assert_eq!(call.bearer(), Some(TOKEN), "{}", call.line());
    }
}

#[tokio::test]
async fn the_sign_in_opens_the_configuration_with_both_ways_in() {
    let r = rig_with(unified_apps()).await;
    let app = OAuthApp::Meta(unified_apps().meta.unwrap());
    let flow = Some(OAuthFlow::InstagramUnified);
    let url = r
        .meta
        .authorize_url_for(&app, &redirect(), "state-1", None, flow)
        .unwrap();
    assert_eq!(url.host_str(), Some("www.facebook.com"));
    assert_eq!(url.path(), "/v19.0/dialog/oauth");
    let mut asked: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    asked.sort();
    let mut expected: Vec<(String, String)> = [
        ("client_id", META_APP_ID),
        ("config_id", CONFIG),
        ("prompt", "login"),
        ("redirect_uri", redirect().as_str()),
        ("response_type", "code"),
        ("state", "state-1"),
    ]
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .to_vec();
    expected.sort();
    assert_eq!(asked, expected, "no scope: the configuration holds them");

    // With or without the configuration, every other sign-in is byte for byte the same.
    let bare = OAuthApp::Meta({
        let mut meta = unified_apps().meta.unwrap();
        meta.instagram_config_id = None;
        meta
    });
    let instagram = OAuthApp::Instagram(instagram_app());
    let plain = |app: &OAuthApp| {
        r.meta
            .authorize_url_for(app, &redirect(), "s", None, None)
            .unwrap()
    };
    assert_eq!(plain(&app), plain(&bare));
    assert!(!plain(&app).as_str().contains(CONFIG));
    assert_eq!(plain(&instagram).host_str(), Some("www.instagram.com"));

    // No (or a blank) configuration, or another app: refused, nothing built.
    let blank = OAuthApp::Meta({
        let mut meta = unified_apps().meta.unwrap();
        meta.instagram_config_id = Some("  ".into());
        meta
    });
    for app in [&bare, &blank, &instagram] {
        let e = r
            .meta
            .authorize_url_for(app, &redirect(), "s", None, flow)
            .unwrap_err();
        assert_eq!(e.kind(), "permanent");
    }
    assert!(r.mock.recorded().is_empty());
}

/// The code is exchanged once, with the Meta app, for the business's token as it is.
#[tokio::test]
async fn the_code_is_exchanged_for_the_business_token_as_it_is() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    let path = "/fb/v19.0/oauth/access_token";
    m.on(
        "GET",
        path,
        ok(json!({ "access_token": TOKEN, "token_type": "bearer" })),
    );
    m.on(
        "GET",
        path,
        ok(json!({ "access_token": TOKEN, "token_type": "bearer", "expires_in": 5_184_000 })),
    );
    let app = OAuthApp::Meta(unified_apps().meta.unwrap());
    let flow = Some(OAuthFlow::InstagramUnified);
    let before = OffsetDateTime::now_utc();
    for expires in [false, true] {
        let got = r
            .meta
            .exchange_for(&app, &redirect(), "code-1", None, flow)
            .await
            .unwrap();
        assert!(!format!("{got:?}").contains(TOKEN));
        let Credential::OAuth {
            access_token,
            expires_at,
            refresh_token,
            ..
        } = got
        else {
            panic!("the token as it is, until its accounts are listed");
        };
        assert_eq!(access_token, TOKEN);
        assert_eq!(refresh_token, None);
        assert_eq!(expires_at.is_some(), expires);
        assert!(expires_at.is_none_or(|at| at >= before + Duration::days(59)));
    }
    let calls = m.recorded();
    assert_eq!(calls.len(), 2, "{calls:#?}");
    let call = &calls[0];
    assert_eq!(call.param("client_id"), Some(META_APP_ID));
    assert_eq!(call.param("client_secret"), Some(META_APP_SECRET));
    assert_eq!(call.param("redirect_uri"), Some(redirect().as_str()));
    assert_eq!(call.param("code"), Some("code-1"));
    assert_eq!(call.param("grant_type"), None);
    assert_eq!(call.param("fb_exchange_token"), None);
}

/// Each assigned account, for each kind its grant serves, with the token sealed for that account.
#[tokio::test]
async fn the_accounts_are_the_ones_assigned() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    let flow = Some(OAuthFlow::InstagramUnified);
    let assigned = "/fb/v19.0/me/assigned_instagram_accounts";
    m.on(
        "GET",
        "/fb/v19.0/debug_token",
        ok(graph_fixture(m, "unified_debug_token")),
    );
    m.on(
        "GET",
        "/fb/v19.0/me",
        ok(json!({ "id": "122000000000000001", "client_business_id": "555000111" })),
    );
    m.on(
        "GET",
        assigned,
        ok(graph_fixture(m, "unified_accounts_two")),
    );
    let assets = r.meta.list_assets_for(&interim(TOKEN), flow).await.unwrap();
    let named: Vec<(&str, &str, &str)> = assets
        .iter()
        .map(|a| (a.kind_key.as_str(), a.external_id.as_str(), a.name.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("instagram", IG, "kahve"),
            ("instagram_dm", IG, "kahve"),
            ("instagram", OTHER_IG, "atolye"),
            ("instagram_dm", OTHER_IG, "atolye"),
        ]
    );
    for asset in &assets {
        assert_eq!(asset.public["login"], "instagram_unified");
        let Credential::InstagramAccount {
            account_id,
            token,
            scopes,
            expires_at,
            business_id,
        } = &asset.credential
        else {
            panic!("a credential of its own class");
        };
        assert_eq!(account_id, &asset.external_id);
        assert_eq!(token, TOKEN);
        assert_eq!(scopes, SCOPES);
        assert_eq!(*expires_at, None);
        assert_eq!(business_id.as_deref(), Some("555000111"));
        assert!(!format!("{asset:?}").contains(TOKEN));
        assert!(!asset.public.to_string().contains(TOKEN));
        // The class survives storage, though its scopes and token look like Facebook Login's.
        let stored = serde_json::to_vec(&asset.credential).unwrap();
        let read: Credential = serde_json::from_slice(&stored).unwrap();
        assert!(matches!(read, Credential::InstagramAccount { .. }));
        assert_eq!(read.redact_for_public()["kind"], "instagram_account");
    }
    assert_eq!(
        m.request("GET", assigned).param("fields"),
        Some("id,username")
    );
    let debug = m.request("GET", "/fb/v19.0/debug_token");
    let app_token = format!("{META_APP_ID}|{META_APP_SECRET}");
    assert_eq!(debug.bearer(), Some(app_token.as_str()));

    // One account, no message permission, and an end the inspection names: only `instagram`.
    let mut debug = graph_fixture(m, "unified_debug_token");
    debug["data"]["scopes"] = json!(["instagram_basic", "instagram_content_publish"]);
    debug["data"]["expires_at"] = json!(1_900_000_000);
    m.set("GET", "/fb/v19.0/debug_token", ok(debug));
    m.set(
        "GET",
        "/fb/v19.0/me",
        status(403, graph_fixture(m, "error_permission")),
    );
    m.set(
        "GET",
        assigned,
        ok(json!({ "data": [{ "id": IG, "username": "kahve" }] })),
    );
    let assets = r.meta.list_assets_for(&interim(TOKEN), flow).await.unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].kind_key, "instagram");
    assert!(matches!(
        &assets[0].credential,
        Credential::InstagramAccount { expires_at: Some(at), business_id: None, .. }
            if at.unix_timestamp() == 1_900_000_000
    ));

    // No account at all: said, and never the system user as if it were one.
    m.set("GET", assigned, ok(json!({ "data": [] })));
    let e = r
        .meta
        .list_assets_for(&interim(TOKEN), flow)
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(
        e.reason()
            .unwrap()
            .contains("no Instagram professional account")
    );
}

/// The permissions come from `/me/permissions` when the inspection lists none; a grant without
/// an Instagram one is refused before any account is read.
#[tokio::test]
async fn a_grant_without_instagram_permissions_is_refused() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    let flow = Some(OAuthFlow::InstagramUnified);
    let assigned = "/fb/v19.0/me/assigned_instagram_accounts";
    m.on(
        "GET",
        "/fb/v19.0/debug_token",
        status(403, graph_fixture(m, "error_permission")),
    );
    m.on("GET", "/fb/v19.0/me", ok(json!({ "id": "1" })));
    m.on(
        "GET",
        "/fb/v19.0/me/permissions",
        ok(json!({ "data": [
            { "permission": "instagram_basic", "status": "granted" },
            { "permission": "instagram_manage_messages", "status": "declined" },
        ]})),
    );
    m.on(
        "GET",
        assigned,
        ok(json!({ "data": [{ "id": IG, "username": "kahve" }] })),
    );
    let assets = r.meta.list_assets_for(&interim(TOKEN), flow).await.unwrap();
    assert_eq!(assets.len(), 1, "a declined permission is none");

    for (permissions, says) in [
        (
            json!([{ "permission": "public_profile", "status": "granted" }]),
            "no Instagram permission",
        ),
        (json!([]), "could not be read"),
    ] {
        m.clear();
        m.set(
            "GET",
            "/fb/v19.0/me/permissions",
            ok(json!({ "data": permissions })),
        );
        let e = r
            .meta
            .list_assets_for(&interim(TOKEN), flow)
            .await
            .unwrap_err();
        assert_eq!(e.kind(), "permanent");
        assert!(e.reason().unwrap().contains(says), "{e:?}");
        assert!(m.requests("GET", assigned).is_empty());
    }
    // Listing by the stored credential is no sign-in.
    let e = r.meta.list_assets(&cred(SCOPES)).await.unwrap_err();
    assert_eq!(e.kind(), "permanent");
}

#[tokio::test]
async fn a_token_is_never_renewed_and_its_account_is_probed_by_its_id() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    assert!(r.meta.refresh(&cred(SCOPES)).await.unwrap().is_none());
    assert!(m.recorded().is_empty());
    let path = format!("/fb/v19.0/{IG}");
    m.on("GET", &path, ok(json!({ "id": IG, "username": "kahve" })));
    for kind in ["instagram", "instagram_dm"] {
        let probe = r.meta.probe(&cred(SCOPES), &public(kind)).await;
        assert!(probe.ok, "{probe:?}");
        assert_eq!(probe.facts["account_id"], IG);
        assert_eq!(probe.facts["username"], "kahve");
        assert_eq!(probe.facts["insights"], true);
    }
    let probe = r
        .meta
        .probe(&cred(&["instagram_basic"]), &public("instagram"))
        .await;
    assert_eq!(probe.facts["insights"], false);
    assert_only_the_account(m);
    // Refused, it says why, without the token.
    m.set(
        "GET",
        &path,
        status(401, graph_fixture(m, "error_token_expired")),
    );
    let probe = r.meta.probe(&cred(SCOPES), &public("instagram")).await;
    assert!(!probe.ok);
    assert_eq!(probe.error.as_ref().unwrap().kind(), "auth");
    assert_no_echo(
        "the probe",
        &format!("{probe:?}"),
        &[TOKEN, META_APP_SECRET],
    );
}

/// The fields of each permission held, asked under the account; refused, once more with less, and
/// then said rather than failing the connection.
#[tokio::test]
async fn the_account_subscribes_and_unsubscribes_on_graph() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    let path = format!("/fb/v19.0/{IG}/subscribed_apps");
    m.on("POST", &path, ok(json!({ "success": true })));
    for (scopes, fields) in [
        (
            SCOPES,
            Some("comments,live_comments,messages,messaging_postbacks"),
        ),
        (
            &["instagram_basic", "instagram_manage_messages"][..],
            Some("messages,messaging_postbacks"),
        ),
        (
            &["instagram_basic", "instagram_manage_comments"][..],
            Some("comments,live_comments"),
        ),
        (&["instagram_basic"][..], None),
    ] {
        m.clear();
        let facts = r
            .meta
            .on_connected(&cred(scopes), &public("instagram"))
            .await
            .unwrap();
        match fields {
            Some(fields) => {
                assert_eq!(facts, json!({ "subscribed": true }));
                let call = m.request("POST", &path);
                assert_eq!(call.param("subscribed_fields"), Some(fields));
            }
            None => {
                assert_eq!(facts, Value::Null);
                assert!(m.recorded().is_empty());
            }
        }
        assert_only_the_account(m);
    }
    m.clear();
    m.set(
        "POST",
        &path,
        status(403, graph_fixture(m, "error_permission")),
    );
    let facts = r
        .meta
        .on_connected(&cred(SCOPES), &public("instagram_dm"))
        .await
        .unwrap();
    assert_eq!(facts, json!({ "subscribed": false }));
    assert_eq!(m.requests("POST", &path).len(), 2);

    // Ending it; and ending an Instagram Login one, on that login's own host.
    m.clear();
    m.on("DELETE", &path, ok(json!({ "success": true })));
    r.meta
        .unsubscribe(&cred(SCOPES), &public("instagram"))
        .await
        .unwrap();
    assert_eq!(m.requests("DELETE", &path).len(), 1);
    assert_only_the_account(m);
    m.clear();
    let old_path = format!("/ig/{IG}/subscribed_apps");
    m.on("DELETE", &old_path, ok(json!({ "success": true })));
    let old = Credential::OAuth {
        access_token: "IGAA-old-test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec!["instagram_business_basic".into()],
    };
    r.meta
        .unsubscribe(&old, &public("instagram"))
        .await
        .unwrap();
    assert_eq!(
        m.request("DELETE", &old_path).bearer(),
        Some("IGAA-old-test")
    );
    // Not ended is an error; a Page's subscription is never touched.
    m.set("DELETE", &old_path, ok(json!({ "success": false })));
    assert!(
        r.meta
            .unsubscribe(&old, &public("instagram"))
            .await
            .is_err()
    );
    m.clear();
    let page = Credential::PageToken {
        page_id: "1".into(),
        token: "EAAB-page".into(),
    };
    r.meta
        .unsubscribe(&page, &public("instagram"))
        .await
        .unwrap();
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn messages_are_sent_and_read_under_the_account() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    let path = format!("/fb/v19.0/{IG}/messages");
    m.on(
        "POST",
        &path,
        ok(json!({ "recipient_id": "9990001", "message_id": "m_1" })),
    );
    let dm = public("instagram_dm");
    let receipt = r
        .meta
        .send_text(&cred(SCOPES), &dm, "9990001", "Merhaba")
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "m_1");
    assert_eq!(
        m.request("POST", &path).json(),
        json!({ "recipient": { "id": "9990001" }, "message": { "text": "Merhaba" } })
    );
    // Its sender's name, and a file whose address no longer serves it.
    m.on(
        "GET",
        "/fb/v19.0/9990001",
        ok(json!({ "name": "Ayşe", "username": "ayse" })),
    );
    r.meta
        .sender_name(&cred(SCOPES), &dm, "9990001")
        .await
        .unwrap()
        .expect("a name");
    m.on("GET", "/fb/v19.0/m_9", ok(json!({ "id": "m_9" })));
    let gone = WebhookMedia {
        url: "https://media.example.invalid/a.jpg".into(),
        message_id: "m_9".into(),
        index: 0,
        kind: MediaKind::Image,
        attachments: 1,
    };
    assert!(
        r.meta
            .fetch_webhook_media(&cred(SCOPES), &dm, &gone, 1024)
            .await
            .is_err()
    );
    assert_eq!(m.requests("GET", "/fb/v19.0/m_9").len(), 1);
    assert_only_the_account(m);

    // Without the permission, or too long: refused before anything is sent.
    m.clear();
    let e = r
        .meta
        .send_text(&cred(&["instagram_basic"]), &dm, "9990001", "Merhaba")
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permission");
    let e = r
        .meta
        .send_text(&cred(SCOPES), &dm, "9990001", &"ş".repeat(501))
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn comments_are_answered_and_moderated_under_the_account() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    let ig = public("instagram");
    let node = format!("/fb/v19.0/{COMMENT}");
    m.on(
        "POST",
        &format!("{node}/replies"),
        ok(json!({ "id": "18000000000000009" })),
    );
    let receipt = r
        .meta
        .reply_public(&cred(SCOPES), &ig, &target(), "24 parça.")
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "18000000000000009");
    m.on("POST", &node, ok(json!({ "success": true })));
    m.on("DELETE", &node, ok(json!({ "success": true })));
    for action in [ModerationAction::Hide, ModerationAction::Delete] {
        r.meta
            .moderate(&cred(SCOPES), &ig, &target(), action)
            .await
            .unwrap();
    }
    assert_eq!(m.request("POST", &node).param("hide"), Some("true"));
    let messages = format!("/fb/v19.0/{IG}/messages");
    m.on(
        "POST",
        &messages,
        ok(json!({ "recipient_id": "9990001", "message_id": "m_3" })),
    );
    r.meta
        .reply_private(&cred(SCOPES), &ig, &target(), "Fiyatı DM ile ilettik.")
        .await
        .unwrap();
    assert_eq!(
        m.request("POST", &messages).json()["recipient"],
        json!({ "comment_id": COMMENT })
    );
    assert_only_the_account(m);
    m.clear();
    let e = r
        .meta
        .reply_public(&cred(&["instagram_basic"]), &ig, &target(), "a")
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permission");
    assert!(m.recorded().is_empty());
}

#[tokio::test]
async fn posts_are_published_and_counted_under_the_account() {
    let r = rig_with(unified_apps()).await;
    let m = &r.mock;
    // An account id the public facts do not name is still the credential's own.
    let mut ig = public("instagram");
    ig["external_id"] = Value::Null;
    m.on(
        "POST",
        &format!("/fb/v19.0/{IG}/media"),
        ok(json!({ "id": "801" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/801",
        ok(json!({ "status_code": "FINISHED" })),
    );
    m.on(
        "POST",
        &format!("/fb/v19.0/{IG}/media_publish"),
        ok(json!({ "id": "802" })),
    );
    m.on(
        "GET",
        "/fb/v19.0/802",
        ok(json!({ "permalink": "https://www.instagram.com/p/TEST802/" })),
    );
    let request = PublishRequest {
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
    };
    let receipt = r.meta.publish(&cred(SCOPES), &ig, &request).await.unwrap();
    assert_eq!(receipt.external_id, "802");

    let account = format!("/fb/v19.0/{IG}");
    m.on("GET", &account, ok(json!({ "followers_count": 68 })));
    m.on(
        "GET",
        &format!("{account}/insights"),
        ok(json!({ "data": [{ "name": "reach", "total_value": { "value": 51 } }] })),
    );
    let day = r.meta.account_metrics(&cred(SCOPES), &ig).await.unwrap();
    assert_eq!(day.metrics.get("followers_count"), Some(&68));
    assert_eq!(day.metrics.get("reach"), Some(&51));
    m.on(
        "GET",
        "/fb/v19.0/802/insights",
        ok(json!({ "data": [{ "name": "reach", "values": [{ "value": 12 }] }] })),
    );
    let post = r
        .meta
        .post_metrics(&cred(SCOPES), &ig, "802")
        .await
        .unwrap();
    assert_eq!(post.metrics.get("reach"), Some(&12));
    assert_only_the_account(m);
}

/// The token reaches its Instagram account, never a Page, a person's things or an ad account.
#[tokio::test]
async fn the_token_serves_no_other_kind() {
    let r = rig_with(unified_apps()).await;
    let c = cred(SCOPES);
    let refused = |e: ConnectorError| assert_eq!(e.kind(), "permanent", "{e:?}");
    for kind in ["facebook_page", "messenger", "meta_ads", "whatsapp_cloud"] {
        let p = public(kind);
        assert!(!r.meta.probe(&c, &p).await.ok, "{kind}");
        refused(r.meta.on_connected(&c, &p).await.unwrap_err());
    }
    for kind in ["messenger", "whatsapp_cloud"] {
        let sent = r.meta.send_text(&c, &public(kind), "1", "a").await;
        refused(sent.unwrap_err());
    }
    refused(
        r.meta
            .account_metrics(&c, &public("facebook_page"))
            .await
            .unwrap_err(),
    );
    assert!(r.meta.fetch(&c, "77").await.is_err());
    assert!(r.mock.recorded().is_empty(), "{:#?}", r.mock.recorded());
}

/// Nothing an adapter call logs names the token, nor does the credential's `Debug`.
#[test]
fn the_credential_shows_no_token() {
    let c = cred(SCOPES);
    let shown = format!("{c:?} {}", c.redact_for_public());
    assert!(!shown.contains(TOKEN), "{shown}");
    assert!(shown.contains(IG));
}

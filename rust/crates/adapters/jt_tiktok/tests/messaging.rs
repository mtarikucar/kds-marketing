//! A TikTok business account's direct messages (`tiktok_dm`), against the in-process mock of
//! TikTok's Business Messaging API: the sign-in of the platform's messaging app, the token's
//! renewal, the probe, reading conversations back, sending a text and an image, and downloading a
//! received image. Each answer's shape is quoted from TikTok's own page it names (read
//! 2026-12-04); every value is synthetic. Nothing here has been run against TikTok.

mod support;

use jt_app::ports::connectors::{
    ChatReader, Connector, ConversationMedia, MessagingSender, OAuthApp, OAuthProvider,
    OutboundFileKind, OutboundUpload, TiktokDmApp,
};
use jt_app::ports::message_media::MediaKind;
use jt_connector::{ConnectorError, Credential, EventKind};
use serde_json::{Value, json};
use support::*;
use time::{Duration, OffsetDateTime};
use url::Url;

const B: &str = "/business/open_api/v1.3";
/// The business account's open id (its `business_id`), as the token answer names it.
const BUSINESS: &str = "b1d2f34d-5b6c-78fb-91c2-cd345678912b";
const DM_TOKEN: &str = "act.tt-dm-access-SECRET-0";
const DM_REFRESH: &str = "rft.tt-dm-refresh-SECRET-0";
const DM_CODE: &str = "tt-dm-code-SECRET-0";
const CONVERSATION: &str = "a1AbcBdeCfghDijkEF2b3+lmGn==";
const CUSTOMER: &str = "6000000000000000001";

fn path(rest: &str) -> String {
    format!("{B}/{rest}/")
}

fn dm_app() -> OAuthApp {
    OAuthApp::TiktokDm(TiktokDmApp {
        app_id: DM_APP_ID.into(),
        secret: DM_SECRET.into(),
    })
}

/// A messaging credential of the account, valid for `expires_in`.
fn dm_cred(expires_in: Duration) -> Credential {
    Credential::OAuth {
        access_token: DM_TOKEN.into(),
        refresh_token: Some(DM_REFRESH.into()),
        expires_at: Some(OffsetDateTime::now_utc() + expires_in),
        scopes: vec![
            "tiktok_dm:message.list.read".into(),
            "tiktok_dm:message.list.send".into(),
            format!("tiktok_dm:open_id:{BUSINESS}"),
        ],
    }
}

fn dm_public() -> Value {
    json!({"provider": "tiktok", "kind_key": "tiktok_dm", "external_id": BUSINESS})
}

/// The envelope of every API for Business answer: `{code, message, request_id, data}`.
fn data(body: Value) -> Reply {
    ok(json!({"code": 0, "message": "OK", "request_id": "20261204TEST", "data": body}))
}

/// An answer refused with TikTok's `code` (official page "Business Messaging API return codes").
fn refused(code: i64, message: &str) -> Reply {
    ok(json!({"code": code, "message": message, "request_id": "20261204TEST", "data": {}}))
}

/// The token answer of the official page "Authentication" ("Obtain a short-term access token",
/// its example, the scope list cut to the messaging scopes).
fn token_answer(access: &str, refresh: &str) -> Reply {
    data(json!({
        "access_token": access,
        "expires_in": 86400,
        "open_id": BUSINESS,
        "refresh_token": refresh,
        "refresh_token_expires_in": 31536000,
        "scope": "message.list.manage,user.info.basic,message.list.send,message.list.read",
        "token_type": "Bearer"
    }))
}

/// The capability answer of the official page "Check the capability of a TikTok account".
fn capability(allowed: bool) -> Reply {
    data(json!({"capability_infos": [
        {"capability_result": allowed, "capability_type": "IMAGE_SEND"}
    ]}))
}

#[tokio::test]
async fn the_business_signs_in_with_the_messaging_app_and_its_token_names_its_account() {
    let r = rig().await;
    let redirect = Url::parse("https://panel.test/oauth/callback/tiktok_dm").unwrap();
    let url =
        r.tt.authorize_url(&dm_app(), &redirect, "state-1", None)
            .unwrap();
    assert_eq!(url.host_str(), Some("www.tiktok.com"));
    assert_eq!(url.path(), "/v2/auth/authorize/");
    let q: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let get = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(get("client_key"), Some(DM_APP_ID));
    assert_eq!(get("response_type"), Some("code"));
    assert_eq!(get("redirect_uri"), Some(redirect.as_str()));
    assert_eq!(get("state"), Some("state-1"));
    assert_eq!(
        get("scope"),
        Some(
            "user.info.basic,user.info.username,user.info.profile,message.list.read,\
             message.list.send,message.list.manage"
        )
    );
    assert!(!url.as_str().contains(DM_SECRET));

    // The code is exchanged at the API for Business (official page "Authentication").
    r.mock.on(
        "POST",
        &path("tt_user/oauth2/token"),
        token_answer(DM_TOKEN, DM_REFRESH),
    );
    let cred =
        r.tt.exchange(&dm_app(), &redirect, DM_CODE, None)
            .await
            .unwrap();
    let sent = r.mock.request("POST", &path("tt_user/oauth2/token"));
    assert_eq!(
        sent.json(),
        json!({"client_id": DM_APP_ID, "client_secret": DM_SECRET,
               "grant_type": "authorization_code", "auth_code": DM_CODE,
               "redirect_uri": redirect.as_str()})
    );
    let Credential::OAuth {
        access_token,
        refresh_token,
        expires_at,
        scopes,
    } = &cred
    else {
        panic!("{cred:?}")
    };
    assert_eq!(access_token, DM_TOKEN);
    assert_eq!(refresh_token.as_deref(), Some(DM_REFRESH));
    assert!(expires_at.is_some_and(|at| at > OffsetDateTime::now_utc() + Duration::hours(23)));
    assert!(scopes.contains(&format!("tiktok_dm:open_id:{BUSINESS}")));
    assert!(scopes.contains(&"tiktok_dm:message.list.send".to_owned()));

    // The account it reaches: its name best effort (here TikTok gives none).
    r.mock
        .on("GET", &path("business/get"), refused(40002, "fields"));
    let assets = r.tt.list_assets(&cred).await.unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].kind_key, "tiktok_dm");
    assert_eq!(assets[0].external_id, BUSINESS);
    assert_eq!(assets[0].name, BUSINESS);
    let profile = r.mock.request("GET", &path("business/get"));
    assert_eq!(profile.header("access-token"), Some(DM_TOKEN));
    assert_eq!(profile.param("business_id"), Some(BUSINESS));

    // A refused code is the owner's to retry, and names no secret.
    r.mock.set(
        "POST",
        &path("tt_user/oauth2/token"),
        refused(40002, "auth_code is invalid"),
    );
    let e =
        r.tt.exchange(&dm_app(), &redirect, DM_CODE, None)
            .await
            .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert_no_secret(&format!("{e} {e:?}"));
    assert!(!format!("{e}").contains(DM_SECRET) && !format!("{e}").contains(DM_CODE));
}

#[tokio::test]
async fn a_messaging_token_is_renewed_near_its_expiry_and_a_refused_renewal_asks_for_a_reconnection()
 {
    let r = rig().await;
    // Not near its end: nothing is asked.
    assert_eq!(
        r.tt.refresh(&dm_cred(Duration::hours(20))).await.unwrap(),
        None
    );
    assert!(r.mock.recorded().is_empty());
    // Within six hours of its end: renewed at the API for Business (official page
    // "Authentication", "Renew a short-term access token").
    r.mock.on(
        "POST",
        &path("tt_user/oauth2/refresh_token"),
        token_answer("act.tt-dm-access-SECRET-1", "rft.tt-dm-refresh-SECRET-1"),
    );
    let renewed =
        r.tt.refresh(&dm_cred(Duration::hours(2)))
            .await
            .unwrap()
            .unwrap();
    let sent = r
        .mock
        .request("POST", &path("tt_user/oauth2/refresh_token"));
    assert_eq!(
        sent.json(),
        json!({"client_id": DM_APP_ID, "client_secret": DM_SECRET,
               "grant_type": "refresh_token", "refresh_token": DM_REFRESH})
    );
    let Credential::OAuth {
        access_token,
        refresh_token,
        scopes,
        ..
    } = &renewed
    else {
        panic!()
    };
    assert_eq!(access_token, "act.tt-dm-access-SECRET-1");
    assert_eq!(refresh_token.as_deref(), Some("rft.tt-dm-refresh-SECRET-1"));
    assert!(scopes.contains(&format!("tiktok_dm:open_id:{BUSINESS}")));
    // An invalid refresh token (40105) asks for a new sign-in; never the Login Kit endpoint.
    r.mock.set(
        "POST",
        &path("tt_user/oauth2/refresh_token"),
        refused(40105, "Access token is invalid or not found"),
    );
    let e =
        r.tt.refresh(&dm_cred(Duration::hours(1)))
            .await
            .unwrap_err();
    assert_eq!(e.kind(), "auth");
    assert!(r.mock.requests("POST", TOKEN).is_empty());
    assert_no_secret(&format!("{e:?}"));
    // Disconnecting forgets the token: TikTok documents no revocation, nothing is called.
    r.mock.clear();
    r.tt.revoke(&dm_cred(Duration::hours(20))).await.unwrap();
    assert!(r.mock.recorded().is_empty());
}

#[tokio::test]
async fn the_probe_reads_one_conversation_and_a_missing_access_is_a_permission_failure() {
    let r = rig().await;
    // Official page "Get a list of conversations": its answer, one conversation.
    r.mock.on(
        "GET",
        &path("business/message/conversation/list"),
        data(
            json!({"conversations": [{"referral": {}, "update_time": 1719447205701_i64,
            "conversation_id": CONVERSATION}], "has_more": false, "cursor": 1}),
        ),
    );
    let probe =
        r.tt.probe(&dm_cred(Duration::hours(20)), &dm_public())
            .await;
    assert!(probe.ok, "{probe:?}");
    assert_eq!(probe.facts["account_id"], BUSINESS);
    let sent = r
        .mock
        .request("GET", &path("business/message/conversation/list"));
    assert_eq!(sent.header("access-token"), Some(DM_TOKEN));
    assert_eq!(sent.param("business_id"), Some(BUSINESS));
    assert_eq!(sent.param("conversation_type"), Some("SINGLE"));
    assert_eq!(sent.param("limit"), Some("1"));
    // 40001: the account (or the app) has no Business Messaging access.
    r.mock.set(
        "GET",
        &path("business/message/conversation/list"),
        refused(40001, "No permission to operate"),
    );
    let probe =
        r.tt.probe(&dm_cred(Duration::hours(20)), &dm_public())
            .await;
    assert!(!probe.ok);
    assert_eq!(
        probe.error.as_ref().map(ConnectorError::kind),
        Some("permission")
    );
    // Another account's capability is never probed with this token.
    let other = json!({"kind_key": "tiktok_dm", "external_id": "another-business"});
    let probe = r.tt.probe(&dm_cred(Duration::hours(20)), &other).await;
    assert_eq!(
        probe.error.as_ref().map(ConnectorError::kind),
        Some("permission")
    );
}

/// The answer of the official page "Get a list of messages": its two example messages (a text
/// each way) and one message of every other type the page names, with the participants; and two
/// that are not the account's to read (between two others, and of another conversation).
fn messages_answer() -> Reply {
    let customer = json!({"id": CUSTOMER, "role": "PERSONAL_ACCOUNT"});
    let business = json!({"id": BUSINESS, "role": "BUSINESS_ACCOUNT"});
    let m = |id: &str, at: i64, from: &Value, to: &Value, kind: &str, part: Value| {
        let mut m = json!({"sender": "abc_x_def", "recipient": "abc.abc.test",
            "message_id": id, "conversation_id": CONVERSATION, "timestamp": at,
            "message_type": kind, "from_user": from, "to_user": to});
        if let (Value::Object(m), Value::Object(part)) = (&mut m, part) {
            m.extend(part);
        }
        m
    };
    data(json!({
        "participants": [
            {"id": BUSINESS, "role": "BUSINESS_ACCOUNT", "profile_image": "https://p16-sign-sg.tiktokcdn.com/a.jpeg", "display_name": "Figurunica"},
            {"id": CUSTOMER, "role": "PERSONAL_ACCOUNT", "profile_image": "https://p16-sign-sg.tiktokcdn.com/b.jpeg", "display_name": "Ayşe", "is_follower": true}
        ],
        "messages": [
            m("m-text", 1705089513995, &customer, &business, "TEXT", json!({"text": {"body": "Hello!"}})),
            m("m-reply", 1705089491478, &business, &customer, "TEXT", json!({"text": {"body": "👍👍"}, "message_tag": {"source": "API"}})),
            m("m-image", 1705089514000, &customer, &business, "IMAGE", json!({"image": {"media_id": "v09044g40000image="}})),
            m("m-video", 1705089515000, &customer, &business, "VIDEO", json!({"video": {"media_id": "v09044g40000video="}})),
            m("m-sticker", 1705089516000, &customer, &business, "STICKER", json!({"sticker": {"url": "https://p16-sign-sg.tiktokcdn.com/s.webp?x-expires=1"}})),
            m("m-emoji", 1705089517000, &customer, &business, "EMOJI", json!({"emoji": {"url": "https://p16-sign-sg.tiktokcdn.com/e.webp"}})),
            m("m-share", 1705089518000, &customer, &business, "SHARE_POST", json!({"share_post": {"embed_url": "https://www.tiktok.com/player/v1/1234567891234567891?music_info=1&utm_source=dm"}})),
            m("m-card", 1705089519000, &business, &customer, "TEMPLATE", json!({"template": {"type": "QA_BUTTON_CARD", "title": "Size?", "buttons": []}, "auto_message_type": "AUTO_REPLY"})),
            m("m-other", 1705089520000, &customer, &business, "OTHER", json!({})),
            m("m-others", 1705089521000, &customer, &json!({"id": "6000000000000000002", "role": "PERSONAL_ACCOUNT"}), "TEXT", json!({"text": {"body": "not ours"}})),
            m("m-elsewhere", 1705089522000, &customer, &business, "TEXT", json!({"conversation_id": "another-conversation==", "text": {"body": "elsewhere"}}))
        ]
    }))
}

#[tokio::test]
async fn a_conversation_is_read_back_with_every_message_type_and_whether_images_go() {
    let r = rig().await;
    r.mock.on(
        "GET",
        &path("business/message/content/list"),
        messages_answer(),
    );
    r.mock.on(
        "GET",
        &path("business/message/capabilities/get"),
        capability(false),
    );
    let read =
        r.tt.read_conversation(&dm_cred(Duration::hours(20)), &dm_public(), CONVERSATION)
            .await
            .unwrap();
    let list = r
        .mock
        .request("GET", &path("business/message/content/list"));
    assert_eq!(list.header("access-token"), Some(DM_TOKEN));
    assert_eq!(list.param("business_id"), Some(BUSINESS));
    assert_eq!(list.param("conversation_id"), Some(CONVERSATION));
    // Reading asks nothing about images: that is asked apart, when needed.
    assert!(
        r.mock
            .requests("GET", &path("business/message/capabilities/get"))
            .is_empty()
    );
    // The two messages that are not the account's to read are left out and counted.
    assert_eq!(read.foreign, 2);
    let allowed =
        r.tt.images_allowed(&dm_cred(Duration::hours(20)), &dm_public(), CONVERSATION)
            .await
            .unwrap();
    assert!(!allowed);
    let cap = r
        .mock
        .request("GET", &path("business/message/capabilities/get"));
    assert_eq!(cap.header("access-token"), Some(DM_TOKEN));
    assert_eq!(cap.param("business_id"), Some(BUSINESS));
    assert_eq!(cap.param("conversation_id"), Some(CONVERSATION));
    assert_eq!(cap.param("conversation_type"), Some("SINGLE"));
    assert_eq!(cap.param("capability_types"), Some(r#"["IMAGE_SEND"]"#));
    // Oldest first, each keyed by TikTok's message id, a customer's a message and the
    // business's an echo.
    let ids: Vec<&str> = read.drafts.iter().map(|d| d.external_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "tiktok-dm:m-reply",
            "tiktok-dm:m-text",
            "tiktok-dm:m-image",
            "tiktok-dm:m-video",
            "tiktok-dm:m-sticker",
            "tiktok-dm:m-emoji",
            "tiktok-dm:m-share",
            "tiktok-dm:m-card",
            "tiktok-dm:m-other",
        ]
    );
    let by = |id: &str| {
        read.drafts
            .iter()
            .find(|d| d.external_id == format!("tiktok-dm:{id}"))
            .unwrap()
    };
    assert_eq!(by("m-text").kind, EventKind::Message);
    assert_eq!(by("m-reply").kind, EventKind::MessageEcho);
    assert_eq!(by("m-card").kind, EventKind::MessageEcho);
    let text = &by("m-text").payload;
    assert_eq!(text["surface"], "tiktok_dm");
    assert_eq!(text["text"], "Hello!");
    assert_eq!(text["sender"]["id"], CUSTOMER);
    assert_eq!(text["name"], "Ayşe");
    assert_eq!(text["tiktok_conversation"], CONVERSATION);
    assert!(text.get("image_send").is_none());
    assert_eq!(
        by("m-image").payload["image"]["media_id"],
        "v09044g40000image="
    );
    assert_eq!(
        by("m-video").payload["video"]["media_id"],
        "v09044g40000video="
    );
    assert_eq!(
        by("m-share").payload["link"],
        "https://www.tiktok.com/player/v1/1234567891234567891"
    );
    assert_eq!(by("m-reply").payload["origin"], "API");
    assert_eq!(by("m-card").payload["auto_message_type"], "AUTO_REPLY");
    // What TikTok serves by address (a sticker, an emoji, a profile image) is never kept, nor
    // the usernames it sends beside the ids.
    let all = json!(read.drafts.iter().map(|d| &d.payload).collect::<Vec<_>>()).to_string();
    for absent in [
        "tiktokcdn",
        "abc_x_def",
        "abc.abc.test",
        "Figurunica",
        "not ours",
        "elsewhere",
    ] {
        assert!(!all.contains(absent), "{absent}: {all}");
    }
}

/// Another business writing to the account is a customer: told apart by the account's own open
/// id, never by the role TikTok gives (official page "Get a list of messages": both participants
/// may be business accounts).
#[tokio::test]
async fn a_customer_who_is_a_business_too_is_told_apart_by_the_accounts_own_id() {
    let r = rig().await;
    let shop = json!({"id": CUSTOMER, "role": "BUSINESS_ACCOUNT"});
    let business = json!({"id": BUSINESS, "role": "BUSINESS_ACCOUNT"});
    r.mock.on(
        "GET",
        &path("business/message/content/list"),
        data(json!({
            "participants": [
                {"id": BUSINESS, "role": "BUSINESS_ACCOUNT", "display_name": "Figurunica"},
                {"id": CUSTOMER, "role": "BUSINESS_ACCOUNT", "display_name": "Toptancı"}
            ],
            "messages": [
                {"message_id": "m-b1", "conversation_id": CONVERSATION, "timestamp": 1705089513995_i64,
                 "message_type": "TEXT", "text": {"body": "Toptan fiyat?"},
                 "from_user": shop, "to_user": business},
                {"message_id": "m-b2", "conversation_id": CONVERSATION, "timestamp": 1705089514995_i64,
                 "message_type": "TEXT", "text": {"body": "Yazıyorum"},
                 "from_user": business, "to_user": shop}
            ]
        })),
    );
    let read =
        r.tt.read_conversation(&dm_cred(Duration::hours(20)), &dm_public(), CONVERSATION)
            .await
            .unwrap();
    assert_eq!(read.foreign, 0);
    let kinds: Vec<(&str, EventKind, &Value)> = read
        .drafts
        .iter()
        .map(|d| (d.external_id.as_str(), d.kind.clone(), &d.payload["name"]))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                "tiktok-dm:m-b1",
                EventKind::Message,
                &Value::from("Toptancı")
            ),
            (
                "tiktok-dm:m-b2",
                EventKind::MessageEcho,
                &Value::from("Toptancı")
            ),
        ]
    );
    // The account's own display name is never taken for the customer's.
    assert!(
        !json!(read.drafts.iter().map(|d| &d.payload).collect::<Vec<_>>())
            .to_string()
            .contains("Figurunica")
    );
}

#[tokio::test]
async fn the_conversations_active_lately_are_read_from_both_lists_newest_first() {
    let r = rig().await;
    let now = OffsetDateTime::now_utc();
    let ms = |ago: Duration| ((now - ago).unix_timestamp_nanos() / 1_000_000) as i64;
    r.mock.on(
        "GET",
        &path("business/message/conversation/list"),
        data(json!({"conversations": [
            {"conversation_id": "c-old", "update_time": ms(Duration::hours(3)), "referral": {}},
            {"conversation_id": "c-new", "update_time": ms(Duration::minutes(5)), "referral": {}},
        ], "has_more": false, "cursor": 2})),
    );
    r.mock.on(
        "GET",
        &path("business/message/conversation/list"),
        data(json!({"conversations": [
            {"conversation_id": "c-stranger", "update_time": ms(Duration::minutes(1)), "referral": {}},
            {"conversation_id": "c-new", "update_time": ms(Duration::minutes(5)), "referral": {}},
        ], "has_more": false, "cursor": 2})),
    );
    let listed =
        r.tt.recent_conversations(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            now - Duration::hours(1),
            10,
        )
        .await
        .unwrap();
    let ids: Vec<&str> = listed.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["c-stranger", "c-new"]);
    let types: Vec<String> = r
        .mock
        .requests("GET", &path("business/message/conversation/list"))
        .iter()
        .map(|q| q.param("conversation_type").unwrap().to_owned())
        .collect();
    assert_eq!(types, ["SINGLE", "STRANGER"]);
    // One list failing leaves the other's conversations listed.
    r.mock.set(
        "GET",
        &path("business/message/conversation/list"),
        refused(51065, "system error"),
    );
    r.mock.on(
        "GET",
        &path("business/message/conversation/list"),
        data(json!({"conversations": [
            {"conversation_id": "c-stranger", "update_time": ms(Duration::minutes(1)), "referral": {}},
        ], "has_more": false, "cursor": 1})),
    );
    let listed =
        r.tt.recent_conversations(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            now - Duration::hours(1),
            10,
        )
        .await
        .unwrap();
    let ids: Vec<&str> = listed.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["c-stranger"]);
    // Both failing is the failure.
    r.mock.set(
        "GET",
        &path("business/message/conversation/list"),
        refused(40100, "too many requests"),
    );
    let e =
        r.tt.recent_conversations(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            now - Duration::hours(1),
            10,
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "throttle");
}

#[tokio::test]
async fn a_text_goes_to_its_conversation_once_and_tiktoks_refusals_map_onto_the_errors() {
    let r = rig().await;
    // Official page "Send a message to a conversation": the answer names the message.
    r.mock.on(
        "POST",
        &path("business/message/send"),
        data(json!({"message": {"message_id": "m-sent-1"}})),
    );
    let receipt =
        r.tt.send_text(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            CONVERSATION,
            "Merhaba!",
        )
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "m-sent-1");
    let sent = r.mock.request("POST", &path("business/message/send"));
    assert_eq!(sent.header("access-token"), Some(DM_TOKEN));
    assert_eq!(
        sent.json(),
        json!({"business_id": BUSINESS, "recipient_type": "CONVERSATION",
               "recipient": CONVERSATION, "message_type": "TEXT", "text": {"body": "Merhaba!"}})
    );
    // Over 6,000 characters: refused before anything is sent.
    r.mock.clear();
    let long = "a".repeat(6001);
    let e =
        r.tt.send_text(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            CONVERSATION,
            &long,
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(r.mock.recorded().is_empty());
    // TikTok's return codes (official page "Business Messaging API return codes").
    for (code, kind) in [
        (40064, "permanent"),
        (40100, "throttle"),
        (40105, "auth"),
        (40001, "permission"),
        (51065, "transient"),
        (40002, "permanent"),
    ] {
        r.mock.set(
            "POST",
            &path("business/message/send"),
            refused(code, "refused"),
        );
        let e =
            r.tt.send_text(
                &dm_cred(Duration::hours(20)),
                &dm_public(),
                CONVERSATION,
                "x",
            )
            .await
            .unwrap_err();
        assert_eq!(e.kind(), kind, "{code}");
        if code == 40064 {
            assert!(format!("{e}").contains("40064"), "{e}");
        }
    }
    // A success that names no message may have gone: unknown, never sent again.
    r.mock.clear();
    r.mock
        .set("POST", &path("business/message/send"), data(json!({})));
    let e =
        r.tt.send_text(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            CONVERSATION,
            "x",
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "unknown");
    assert_eq!(
        r.mock
            .requests("POST", &path("business/message/send"))
            .len(),
        1
    );
}

/// A PNG's first bytes and a body of `len` bytes in all.
fn png(len: usize) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x10\0\0\0\x10\x08\x06\0\0\0".to_vec();
    out.resize(len, 7);
    out
}

fn image(bytes: Vec<u8>, mime: &str) -> OutboundUpload {
    OutboundUpload {
        kind: OutboundFileKind::Image,
        mime: mime.into(),
        filename: "katalog.png".into(),
        bytes,
    }
}

#[tokio::test]
async fn an_image_is_uploaded_and_sent_only_where_tiktok_takes_images() {
    let r = rig().await;
    r.mock.on(
        "GET",
        &path("business/message/capabilities/get"),
        capability(true),
    );
    // Official page "Upload an image": the answer names the media.
    r.mock.on(
        "POST",
        &path("business/message/media/upload"),
        data(json!({"media_id": "v09044g40000upload="})),
    );
    r.mock.on(
        "POST",
        &path("business/message/send"),
        data(json!({"message": {"message_id": "m-image-1"}})),
    );
    let receipt =
        r.tt.send_upload(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            CONVERSATION,
            &image(png(2048), "image/png"),
        )
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "m-image-1");
    let upload = r
        .mock
        .request("POST", &path("business/message/media/upload"));
    let body = upload.body();
    assert!(
        upload
            .header("content-type")
            .is_some_and(|c| c.starts_with("multipart/form-data")),
        "{upload:?}"
    );
    for part in [
        "name=\"business_id\"",
        BUSINESS,
        "name=\"media_type\"",
        "IMAGE",
        "name=\"file\"",
    ] {
        assert!(body.contains(part), "{part}");
    }
    let sent = r.mock.request("POST", &path("business/message/send"));
    assert_eq!(
        sent.json(),
        json!({"business_id": BUSINESS, "recipient_type": "CONVERSATION",
               "recipient": CONVERSATION, "message_type": "IMAGE",
               "image": {"media_id": "v09044g40000upload="}})
    );
    assert_eq!(
        r.mock.lines(),
        [
            format!("GET {}", path("business/message/capabilities/get")),
            format!("POST {}", path("business/message/media/upload")),
            format!("POST {}", path("business/message/send")),
        ]
    );

    // Where TikTok takes no image (a region without image messages): refused before anything
    // is uploaded or sent, with the reason the panel words.
    r.mock.clear();
    r.mock.set(
        "GET",
        &path("business/message/capabilities/get"),
        capability(false),
    );
    let e =
        r.tt.send_upload(
            &dm_cred(Duration::hours(20)),
            &dm_public(),
            CONVERSATION,
            &image(png(2048), "image/png"),
        )
        .await
        .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert!(format!("{e}").contains("tiktok_media_unavailable"), "{e}");
    assert!(
        r.mock
            .requests("POST", &path("business/message/media/upload"))
            .is_empty()
    );
    assert!(
        r.mock
            .requests("POST", &path("business/message/send"))
            .is_empty()
    );

    // What TikTok does not take at all is refused before TikTok is even asked.
    r.mock.clear();
    for (file, why) in [
        (
            image(png(3 * 1024 * 1024 + 1), "image/png"),
            "file_too_large",
        ),
        (
            image(png(10), "image/webp"),
            "file_type_not_supported_on_channel",
        ),
        (
            OutboundUpload {
                kind: OutboundFileKind::Video,
                mime: "video/mp4".into(),
                filename: "a.mp4".into(),
                bytes: vec![1; 10],
            },
            "file_type_not_supported_on_channel",
        ),
    ] {
        let e =
            r.tt.send_upload(
                &dm_cred(Duration::hours(20)),
                &dm_public(),
                CONVERSATION,
                &file,
            )
            .await
            .unwrap_err();
        assert!(format!("{e}").contains(why), "{e}");
    }
    assert!(r.mock.recorded().is_empty());
}

#[tokio::test]
async fn a_received_image_is_downloaded_through_tiktoks_download_address_without_a_token() {
    let r = rig().await;
    let cdn = format!("http://{}/cdn/image.jpg?x-expires=1", r.mock.addr);
    r.mock.on(
        "POST",
        &path("business/message/media/download"),
        data(json!({"download_url": cdn})),
    );
    let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 1, 2, 3];
    r.mock.on(
        "GET",
        "/cdn/image.jpg",
        Reply {
            status: 200,
            headers: vec![("content-type".into(), "image/jpeg".into())],
            body: String::from_utf8_lossy(&jpeg).into_owned(),
            delay: None,
        },
    );
    let file = ConversationMedia {
        conversation_id: CONVERSATION.into(),
        message_id: "m-image".into(),
        media_id: "v09044g40000image=".into(),
        kind: MediaKind::Image,
    };
    let media =
        r.tt.fetch_conversation_media(&dm_cred(Duration::hours(20)), &dm_public(), &file, 1 << 20)
            .await
            .unwrap()
            .unwrap();
    assert_eq!(media.mime, "image/jpeg");
    assert!(!media.data.is_empty());
    let asked = r
        .mock
        .request("POST", &path("business/message/media/download"));
    assert_eq!(
        asked.json(),
        json!({"business_id": BUSINESS, "conversation_id": CONVERSATION,
               "message_id": "m-image", "media_id": "v09044g40000image=", "media_type": "IMAGE"})
    );
    // The download address is read without the account's token.
    let fetched = r.mock.request("GET", "/cdn/image.jpg");
    assert_eq!(fetched.header("access-token"), None);
    assert_eq!(fetched.header("authorization"), None);
    // Larger than allowed: refused before more is read.
    let e =
        r.tt.fetch_conversation_media(&dm_cred(Duration::hours(20)), &dm_public(), &file, 4)
            .await
            .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    // An address on a host the `tiktok` tier does not hold is never followed: the file is
    // unavailable for want of the host (`Cause::MediaUnfetched`), not expired.
    r.mock.set(
        "POST",
        &path("business/message/media/download"),
        data(json!({"download_url": "https://p16-sign-sg.tiktokcdn.com/obj/image.jpg"})),
    );
    let e =
        r.tt.fetch_conversation_media(&dm_cred(Duration::hours(20)), &dm_public(), &file, 1 << 20)
            .await
            .unwrap_err();
    assert_eq!(e.kind(), "permanent");
    assert_eq!(e.cause(), Some(jt_connector::Cause::MediaUnfetched));
    assert!(!format!("{e}").contains("tiktokcdn"), "{e}");
    // Another capability's kind gives no media.
    let posting = json!({"kind_key": "tiktok", "external_id": BUSINESS});
    assert_eq!(
        r.tt.fetch_conversation_media(&dm_cred(Duration::hours(20)), &posting, &file, 1 << 20)
            .await
            .unwrap(),
        None
    );
}

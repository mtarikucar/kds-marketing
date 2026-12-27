//! Facebook Login and Instagram Login: authorize URLs, code exchanges (long-lived tokens) and
//! token refresh; and the WhatsApp Embedded Signup of a number already in the WhatsApp Business
//! app ([`OAuthFlow::WhatsappBusinessApp`]).
//!
//! **The WhatsApp Business app's sign-in** (coexistence, Meta's page
//! <https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-business-app-users>):
//! Facebook Login's dialog with the Meta app's WhatsApp configuration
//! (`MetaApp::whatsapp_config_id`) as `config_id`, `response_type=code`,
//! `override_default_response_type=true` and the `extras` that page gives ([`BUSINESS_APP_EXTRAS`]).
//! Meta documents Embedded Signup launched by its JavaScript SDK (`FB.login`); that the dialog
//! honours `extras` when the browser is sent to it is unverified. Its code is exchanged for the
//! business's token at `oauth/access_token` (with the flow's redirect URI, as every redirect
//! flow's), and that token is kept as it is: Meta's Tech Provider onboarding page
//! (<https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-customers-as-a-tech-provider/>)
//! calls it a business integration system user access token, not a user token, so it is not put
//! through `fb_exchange_token` (whether Meta would take it there is unverified).
//!
//! **Instagram Unified Login** ([`OAuthFlow::InstagramUnified`], Meta's pages
//! <https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-unified-login/get-started>
//! and
//! <https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-unified-login/authentication>):
//! Facebook Login's dialog with the Meta app's Instagram configuration
//! (`MetaApp::instagram_config_id`) as `config_id`, `response_type=code` and `prompt=login`, which
//! always offers both a Facebook and an Instagram sign-in (without it, a browser signed in to
//! someone else's Facebook goes on as them). No `scope`: the configuration holds the permissions.
//! The code is exchanged as the WhatsApp sign-in's is, for a business integration system user
//! token kept as it is.
//!
//! **Its token is never renewed here.** How long it lives is set in the login configuration, never
//! by default. Meta documents `POST /{client-business-id}/system_user_access_tokens` for
//! Facebook Login for Business
//! (<https://developers.facebook.com/docs/facebook-login/facebook-login-for-business>), but it needs
//! `business_management`, which the Unified configuration does not list, and the page does not say
//! whether it renews a token that ends or what becomes of the one before. So a token without an
//! expiry is taken as lasting, and one with an expiry asks for a reconnection once it ends.

use jt_app::ports::connectors::{InstagramApp, MetaApp, OAuthApp, OAuthFlow};
use jt_connector::{ConnectorError, Credential, FACEBOOK_COMMENT_SCOPES, INSTAGRAM_COMMENT_SCOPES};
use jt_outbound::Method;
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use url::Url;

use crate::MetaConnector;
use crate::graph::{Auth, Body, GraphApp, graph_version, integer, join, missing};
use crate::messaging::INSTAGRAM_MESSAGES_SCOPE;

/// The scopes Facebook Login asks for when the Meta app has no login configuration: Pages
/// (listing, posting, engagement, messaging, webhooks), Instagram through the Page (basic,
/// messages, publishing, insights), WhatsApp Business, ads (reading, and managing: budgets),
/// insights, lead-gen submissions (`leads_retrieval`) and business management. While the Meta
/// app's comment flag is on (`MetaApp::comment_scopes`, after Meta's App Review granted them),
/// [`FACEBOOK_COMMENT_SCOPES`] are asked for after them; a login configuration asks for whatever
/// it is configured with in Meta's dashboard, flag or not.
pub const FACEBOOK_SCOPES: &[&str] = &[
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
];

/// The scopes Instagram Login asks for: the account, publishing, and its insights (Studio reads a
/// post's and the account's counters with them; spec D29), whatever the flags;
/// [`INSTAGRAM_COMMENT_SCOPES`] are added while the Instagram app's comment flag is on, and
/// [`INSTAGRAM_MESSAGE_SCOPES`] (those not added already) while its message flag is on.
pub const INSTAGRAM_SCOPES: &[&str] = &[
    "instagram_business_basic",
    "instagram_business_content_publish",
    INSTAGRAM_INSIGHTS_SCOPE,
];

/// The permission a Unified Login account's insights need (Facebook Login's name for it too).
pub const UNIFIED_INSIGHTS_SCOPE: &str = "instagram_manage_insights";

/// The permission an Instagram Login account's insights need.
pub const INSTAGRAM_INSIGHTS_SCOPE: &str = "instagram_business_manage_insights";

/// The scopes Instagram Login adds to its request while the Instagram app's message flag is on
/// (`InstagramApp::message_scopes`): its direct messages, which Meta's Instagram Login messaging
/// reference asks of every send and of the `messages` webhook
/// (<https://developers.facebook.com/docs/instagram-platform/instagram-api-with-instagram-login/messaging-api/>).
/// A grant holding it lists the account's `instagram_dm` beside its `instagram`.
pub const INSTAGRAM_MESSAGE_SCOPES: &[&str] = &[INSTAGRAM_MESSAGES_SCOPE];

/// The webhook fields a Facebook Page is always subscribed to when it is connected: its messages,
/// the echoes of its own replies, postbacks and reactions (Instagram messages arrive through the
/// linked page's subscription).
pub const PAGE_MESSAGING_FIELDS: &str =
    "messages,message_echoes,messaging_postbacks,message_reactions";

/// The webhook field of a Page's comments (and its other feed changes, which the webhook parser
/// leaves out), subscribed besides [`PAGE_MESSAGING_FIELDS`] only when the grant enables comments
/// (`jt_connector::comment_grant`).
pub const PAGE_FEED_FIELD: &str = "feed";

/// The webhook fields an Instagram Login account is subscribed to when its grant enables
/// comments (`jt_connector::comment_grant`); [`INSTAGRAM_MESSAGING_FIELDS`] are added when it
/// holds `instagram_business_manage_messages`, with or without comments.
pub const INSTAGRAM_COMMENT_FIELDS: &str = "comments,live_comments";

/// The webhook fields an Instagram Login account is subscribed to when its grant holds
/// `instagram_business_manage_messages`: its direct messages and the postbacks of their buttons,
/// the two the webhook parser makes events of (Meta's Instagram webhook fields reference lists
/// both under that permission for Instagram Login,
/// <https://developers.facebook.com/documentation/instagram-platform/webhooks/fields>).
/// Reactions and read receipts are left out: the parser keeps neither.
pub const INSTAGRAM_MESSAGING_FIELDS: &str = "messages,messaging_postbacks";

/// The webhook field of the echoes of what the account itself sends, which Instagram Login
/// delivers apart from `messages` and which that reference lists under
/// `instagram_business_manage_comments`: subscribed beside [`INSTAGRAM_MESSAGING_FIELDS`] only
/// when the grant holds that permission too.
pub const INSTAGRAM_ECHO_FIELD: &str = "message_echoes";

/// The webhook field of a Page's lead-gen submissions, subscribed besides
/// [`PAGE_MESSAGING_FIELDS`] only when the grant holds `leads_retrieval`: Meta refuses the whole
/// subscription when one of its fields lacks its permission.
pub const PAGE_LEADGEN_FIELD: &str = "leadgen";

/// The permission Meta requires of a [`PAGE_LEADGEN_FIELD`] subscription.
pub(crate) const LEADS_RETRIEVAL: &str = "leads_retrieval";

/// How close to its expiry a long-lived token is renewed.
const REFRESH_WINDOW: Duration = Duration::days(7);

/// `base`, then `extra` when there is one, as a `scope` parameter.
fn scopes<'a>(base: &[&'a str], extra: Option<Vec<&'a str>>) -> String {
    base.iter()
        .copied()
        .chain(extra.unwrap_or_default())
        .collect::<Vec<_>>()
        .join(",")
}

/// What Instagram Login asks for beside [`INSTAGRAM_SCOPES`] under `instagram`'s flags:
/// [`INSTAGRAM_COMMENT_SCOPES`] while its comment flag is on, then those of
/// [`INSTAGRAM_MESSAGE_SCOPES`] not among them while its message flag is on (each scope once);
/// `None` with both flags off, so the request is exactly what it was before them.
fn instagram_extra(instagram: &InstagramApp) -> Option<Vec<&'static str>> {
    let mut extra: Vec<&'static str> = Vec::new();
    if instagram.comment_scopes {
        extra.extend(INSTAGRAM_COMMENT_SCOPES);
    }
    if instagram.message_scopes {
        for scope in INSTAGRAM_MESSAGE_SCOPES {
            if !extra.contains(scope) {
                extra.push(scope);
            }
        }
    }
    (!extra.is_empty()).then_some(extra)
}

/// Whether `access_token` with `scopes` is an Instagram Login token (see the crate docs).
pub(crate) fn is_instagram_login(access_token: &str, scopes: &[String]) -> bool {
    scopes.iter().any(|s| s.starts_with("instagram_business_")) || access_token.starts_with("IG")
}

/// Where to send the owner's browser for `app`: Facebook Login's dialog (with the scopes, or the
/// app's login configuration) or Instagram Login's. Holds no secret. Another provider's app is
/// refused (`Permanent`): the use cases never hand one to this adapter.
pub(crate) fn authorize_url(
    connector: &MetaConnector,
    app: &OAuthApp,
    redirect: &Url,
    state: &str,
    pkce_challenge: Option<&str>,
) -> Result<Url, ConnectorError> {
    match app {
        OAuthApp::Meta(meta) => {
            // An invalid configured version falls back to the default here; every Graph call
            // refuses it.
            let version =
                graph_version(meta).unwrap_or_else(|_| crate::DEFAULT_GRAPH_VERSION.to_owned());
            let mut url = join(
                &connector.bases().facebook_dialog,
                &[&version, "dialog", "oauth"],
                &[],
            );
            {
                let mut q = url.query_pairs_mut();
                q.append_pair("client_id", &meta.app_id)
                    .append_pair("redirect_uri", redirect.as_str())
                    .append_pair("state", state)
                    .append_pair("response_type", "code");
                match meta
                    .login_config_id
                    .as_deref()
                    .filter(|c| !c.trim().is_empty())
                {
                    Some(config) => q.append_pair("config_id", config.trim()),
                    None => q.append_pair(
                        "scope",
                        &scopes(
                            FACEBOOK_SCOPES,
                            meta.comment_scopes
                                .then(|| FACEBOOK_COMMENT_SCOPES.to_vec()),
                        ),
                    ),
                };
                if let Some(challenge) = pkce_challenge {
                    q.append_pair("code_challenge", challenge)
                        .append_pair("code_challenge_method", "S256");
                }
            }
            Ok(url)
        }
        OAuthApp::Instagram(instagram) => {
            // The iPhone app claims every instagram.com address but those its association file
            // (`/apple-app-site-association`) excludes: `/oauth/authorize/*`, with the slash, and
            // any address with the fragment `weblink`. Browsers carry the fragment along the
            // sign-in's redirects, whose `/consent/` the app would claim too ("the profile you're
            // looking for doesn't exist").
            let mut url = join(
                &connector.bases().instagram_dialog,
                &["oauth", "authorize", ""],
                &[],
            );
            url.set_fragment(Some("weblink"));
            url.query_pairs_mut()
                .append_pair("client_id", &instagram.app_id)
                .append_pair("redirect_uri", redirect.as_str())
                .append_pair("response_type", "code")
                .append_pair(
                    "scope",
                    &scopes(INSTAGRAM_SCOPES, instagram_extra(instagram)),
                )
                .append_pair("state", state);
            Ok(url)
        }
        OAuthApp::X(_) => Err(ConnectorError::permanent("an X app cannot sign in to Meta")),
        OAuthApp::Tiktok(_)
        | OAuthApp::TiktokAds(_)
        | OAuthApp::TiktokDm(_)
        | OAuthApp::Linkedin(_)
        | OAuthApp::Google(_)
        | OAuthApp::Microsoft(_) => Err(ConnectorError::permanent(
            "only a Meta or Instagram app signs in to Meta",
        )),
    }
}

/// The `extras` of the WhatsApp Business app's sign-in, as Meta's onboarding page gives them:
/// Embedded Signup's onboarding of a number already in the WhatsApp Business app, reporting
/// session info version 3.
pub const BUSINESS_APP_EXTRAS: &str =
    r#"{"setup":{},"featureType":"whatsapp_business_app_onboarding","sessionInfoVersion":"3"}"#;

/// [`authorize_url`] for the sign-in variant `flow`: without one, exactly `authorize_url`; the
/// WhatsApp Business app's sign-in (see the module docs) needs the Meta app and its WhatsApp
/// configuration, Instagram Unified Login the Meta app and its Instagram one, else `Permanent`.
pub(crate) fn authorize_url_for(
    connector: &MetaConnector,
    app: &OAuthApp,
    redirect: &Url,
    state: &str,
    pkce_challenge: Option<&str>,
    flow: Option<OAuthFlow>,
) -> Result<Url, ConnectorError> {
    let Some(flow) = flow else {
        return authorize_url(connector, app, redirect, state, pkce_challenge);
    };
    let meta = meta_of(app, flow)?;
    let (config, extras): (&str, &[(&str, &str)]) = match flow {
        OAuthFlow::InstagramUnified => (instagram_config(meta)?, &[("prompt", "login")]),
        _ => (
            whatsapp_config(meta)?,
            &[
                ("override_default_response_type", "true"),
                ("extras", BUSINESS_APP_EXTRAS),
            ],
        ),
    };
    let version = graph_version(meta).unwrap_or_else(|_| crate::DEFAULT_GRAPH_VERSION.to_owned());
    let mut url = join(
        &connector.bases().facebook_dialog,
        &[&version, "dialog", "oauth"],
        &[],
    );
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", &meta.app_id)
            .append_pair("redirect_uri", redirect.as_str())
            .append_pair("state", state)
            .append_pair("response_type", "code")
            .append_pair("config_id", config)
            .extend_pairs(extras);
        if let Some(challenge) = pkce_challenge {
            q.append_pair("code_challenge", challenge)
                .append_pair("code_challenge_method", "S256");
        }
    }
    Ok(url)
}

/// The Meta app the sign-in variant `flow` runs under, else `Permanent` (a mailbox's sign-in is no
/// Meta flow).
fn meta_of(app: &OAuthApp, flow: OAuthFlow) -> Result<&MetaApp, ConnectorError> {
    let refused = match flow {
        OAuthFlow::WhatsappBusinessApp => {
            "the WhatsApp Business app sign-in runs under the Meta app"
        }
        OAuthFlow::InstagramUnified => "Instagram Unified Login runs under the Meta app",
        OAuthFlow::GoogleMail | OAuthFlow::MicrosoftMail => {
            return Err(ConnectorError::permanent(
                "a mailbox sign-in is not a Meta flow",
            ));
        }
    };
    match app {
        OAuthApp::Meta(meta) => Ok(meta),
        _ => Err(ConnectorError::permanent(refused)),
    }
}

/// The Meta app's Instagram Unified Login configuration, else `Permanent`.
fn instagram_config(meta: &MetaApp) -> Result<&str, ConnectorError> {
    meta.unified_login().ok_or_else(|| {
        ConnectorError::permanent("the Meta app has no Instagram Unified Login configuration")
    })
}

/// The Meta app's WhatsApp Embedded Signup configuration, else `Permanent`.
fn whatsapp_config(meta: &MetaApp) -> Result<&str, ConnectorError> {
    meta.whatsapp_config_id
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| {
            ConnectorError::permanent("the Meta app has no WhatsApp Embedded Signup configuration")
        })
}

/// [`exchange`] for the sign-in variant `flow`: without one, exactly `exchange`; the WhatsApp
/// Business app's sign-in exchanges the code for the business's token, kept as it is (see the
/// module docs), its expiry the answer's `expires_in` when it names one, and so does Instagram
/// Unified Login (its scopes are read with its accounts: `assets::unified_accounts`).
pub(crate) async fn exchange_for(
    connector: &MetaConnector,
    app: &OAuthApp,
    redirect: &Url,
    code: &str,
    pkce_verifier: Option<&str>,
    flow: Option<OAuthFlow>,
) -> Result<Credential, ConnectorError> {
    let Some(flow) = flow else {
        return exchange(connector, app, redirect, code, pkce_verifier).await;
    };
    let meta = meta_of(app, flow)?;
    let graph = GraphApp::of(meta)?;
    let mut query = vec![
        ("client_id", meta.app_id.as_str()),
        ("client_secret", meta.app_secret.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("code", code),
    ];
    if let Some(verifier) = pkce_verifier {
        query.push(("code_verifier", verifier));
    }
    let url = connector.graph_url(&graph.version, &["oauth", "access_token"], &query);
    let answer = connector
        .call(Method::GET, url, Auth::None, Body::Empty)
        .await?;
    Ok(Credential::OAuth {
        expires_at: expiry(&answer, OffsetDateTime::now_utc()),
        access_token: token_of(&answer)?,
        refresh_token: None,
        scopes: Vec::new(),
    })
}

/// The long-lived credential the code is exchanged for under `app`.
pub(crate) async fn exchange(
    connector: &MetaConnector,
    app: &OAuthApp,
    redirect: &Url,
    code: &str,
    pkce_verifier: Option<&str>,
) -> Result<Credential, ConnectorError> {
    match app {
        OAuthApp::Meta(meta) => {
            facebook_exchange(connector, meta, redirect, code, pkce_verifier).await
        }
        OAuthApp::Instagram(instagram) => {
            instagram_exchange(connector, instagram, redirect, code).await
        }
        OAuthApp::X(_) => Err(ConnectorError::permanent("an X app cannot sign in to Meta")),
        OAuthApp::Tiktok(_)
        | OAuthApp::TiktokAds(_)
        | OAuthApp::TiktokDm(_)
        | OAuthApp::Linkedin(_)
        | OAuthApp::Google(_)
        | OAuthApp::Microsoft(_) => Err(ConnectorError::permanent(
            "only a Meta or Instagram app signs in to Meta",
        )),
    }
}

/// `now + expires_in` seconds, when the answer names a positive one that `now` can be moved by;
/// `None` otherwise (never a panic, whatever the provider says).
fn expiry(answer: &Value, now: OffsetDateTime) -> Option<OffsetDateTime> {
    integer(&answer["expires_in"])
        .filter(|s| *s > 0)
        .and_then(|s| now.checked_add(Duration::seconds(s)))
}

/// The access token of an answer.
fn token_of(answer: &Value) -> Result<String, ConnectorError> {
    answer["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| missing("access token"))
}

/// Facebook Login: the code for a short-lived user token, that for a long-lived one (about 60
/// days), and the scopes it was granted (best effort: none when they cannot be read).
async fn facebook_exchange(
    connector: &MetaConnector,
    meta: &MetaApp,
    redirect: &Url,
    code: &str,
    pkce_verifier: Option<&str>,
) -> Result<Credential, ConnectorError> {
    let app = GraphApp::of(meta)?;
    let mut query = vec![
        ("client_id", meta.app_id.as_str()),
        ("client_secret", meta.app_secret.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("code", code),
    ];
    if let Some(verifier) = pkce_verifier {
        query.push(("code_verifier", verifier));
    }
    let url = connector.graph_url(&app.version, &["oauth", "access_token"], &query);
    let short = connector
        .call(Method::GET, url, Auth::None, Body::Empty)
        .await?;
    let short = token_of(&short)?;
    let long = long_lived(connector, meta, &app, &short).await?;
    let token = token_of(&long)?;
    let scopes = granted_scopes(connector, &app, &token).await;
    Ok(Credential::OAuth {
        expires_at: expiry(&long, OffsetDateTime::now_utc()),
        access_token: token,
        refresh_token: None,
        scopes,
    })
}

/// The answer of exchanging `token` for a long-lived user token (`fb_exchange_token`).
async fn long_lived(
    connector: &MetaConnector,
    meta: &MetaApp,
    app: &GraphApp,
    token: &str,
) -> Result<Value, ConnectorError> {
    let url = connector.graph_url(
        &app.version,
        &["oauth", "access_token"],
        &[
            ("grant_type", "fb_exchange_token"),
            ("client_id", &meta.app_id),
            ("client_secret", &meta.app_secret),
            ("fb_exchange_token", token),
        ],
    );
    connector
        .call(Method::GET, url, Auth::None, Body::Empty)
        .await
}

/// The scopes `token` was granted (`/me/permissions`, status `granted`); none when they cannot be
/// read.
pub(crate) async fn granted_scopes(
    connector: &MetaConnector,
    app: &GraphApp,
    token: &str,
) -> Vec<String> {
    match connector
        .graph_pages(app, token, &["me", "permissions"], &[])
        .await
    {
        Ok(rows) => rows
            .iter()
            .filter(|row| row["status"] == "granted")
            .filter_map(|row| row["permission"].as_str().map(str::to_owned))
            .collect(),
        Err(e) => {
            tracing::warn!(
                error_kind = e.kind(),
                "the granted Meta scopes could not be read"
            );
            Vec::new()
        }
    }
}

/// Instagram Login: the code (without the `#_` Instagram appends) for a short-lived token at
/// `api.instagram.com`, then that for a long-lived one (about 60 days) at `graph.instagram.com`.
async fn instagram_exchange(
    connector: &MetaConnector,
    instagram: &InstagramApp,
    redirect: &Url,
    code: &str,
) -> Result<Credential, ConnectorError> {
    let code = code.strip_suffix("#_").unwrap_or(code);
    let url = join(
        &connector.bases().instagram_api,
        &["oauth", "access_token"],
        &[],
    );
    let form = vec![
        ("client_id".to_owned(), instagram.app_id.clone()),
        ("client_secret".to_owned(), instagram.app_secret.clone()),
        ("grant_type".to_owned(), "authorization_code".to_owned()),
        ("redirect_uri".to_owned(), redirect.to_string()),
        ("code".to_owned(), code.to_owned()),
    ];
    let answer = connector
        .call(Method::POST, url, Auth::None, Body::Form(form))
        .await?;
    // The answer is the token itself, or (newer) a `data` array holding it.
    let short = match answer["data"].as_array().and_then(|d| d.first()) {
        Some(first) => first.clone(),
        None => answer,
    };
    let short_token = token_of(&short)?;
    let mut scopes = permissions(&short["permissions"]);
    if scopes.is_empty() {
        scopes = INSTAGRAM_SCOPES.iter().map(|s| (*s).to_owned()).collect();
    }
    let url = connector.instagram_url(
        &["access_token"],
        &[
            ("grant_type", "ig_exchange_token"),
            ("client_secret", &instagram.app_secret),
            ("access_token", &short_token),
        ],
    );
    // The short-lived token goes in the query, where this endpoint takes it.
    let long = connector
        .call(Method::GET, url, Auth::None, Body::Empty)
        .await?;
    Ok(Credential::OAuth {
        expires_at: expiry(&long, OffsetDateTime::now_utc()),
        access_token: token_of(&long)?,
        refresh_token: None,
        scopes,
    })
}

/// Instagram's granted permissions: an array of names or one comma-separated string.
fn permissions(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Value::String(text) => text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// A renewed credential, when `cred` should be renewed now:
/// - an Instagram Login token expiring within seven days: `refresh_access_token`;
/// - a Facebook user token expiring within seven days: `fb_exchange_token`;
/// - a WhatsApp Cloud token from a Facebook Login user (it has an `expires_at`) expiring within
///   seven days: `fb_exchange_token` too, the number and its account kept;
/// - anything else (a token not expiring soon, one without a known expiry, a Page token, which
///   does not expire when it comes from a long-lived user token, a Unified Login token (see the
///   module docs), a system user's WhatsApp token,
///   which has no expiry): `None`.
pub(crate) async fn refresh(
    connector: &MetaConnector,
    cred: &Credential,
) -> Result<Option<Credential>, ConnectorError> {
    let now = OffsetDateTime::now_utc();
    match cred {
        Credential::InstagramAccount { .. } => Ok(None),
        Credential::OAuth {
            access_token,
            scopes,
            ..
        } if cred.expires_soon(now, REFRESH_WINDOW) => {
            let answer = if is_instagram_login(access_token, scopes) {
                let url = connector.instagram_url(
                    &["refresh_access_token"],
                    &[
                        ("grant_type", "ig_refresh_token"),
                        ("access_token", access_token),
                    ],
                );
                // The token goes in the query, where this endpoint takes it.
                connector
                    .call(Method::GET, url, Auth::None, Body::Empty)
                    .await?
            } else {
                let meta = connector.meta_app()?;
                let app = GraphApp::of(&meta)?;
                long_lived(connector, &meta, &app, access_token).await?
            };
            Ok(Some(Credential::OAuth {
                expires_at: expiry(&answer, OffsetDateTime::now_utc()),
                access_token: token_of(&answer)?,
                refresh_token: None,
                scopes: scopes.clone(),
            }))
        }
        Credential::WhatsAppCloud {
            phone_number_id,
            token,
            waba_id,
            ..
        } if cred.expires_soon(now, REFRESH_WINDOW) => {
            let meta = connector.meta_app()?;
            let app = GraphApp::of(&meta)?;
            let answer = long_lived(connector, &meta, &app, token).await?;
            Ok(Some(Credential::WhatsAppCloud {
                phone_number_id: phone_number_id.clone(),
                token: token_of(&answer)?,
                waba_id: waba_id.clone(),
                expires_at: expiry(&answer, OffsetDateTime::now_utc()),
            }))
        }
        Credential::OAuth { .. }
        | Credential::PageToken { .. }
        | Credential::WhatsAppCloud { .. } => Ok(None),
        other => Err(crate::graph::wrong_credential(other, "be refreshed")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use super::*;

    #[test]
    fn expiry_never_panics() {
        let now = datetime!(2026-10-23 12:00:00 UTC);
        assert_eq!(
            expiry(&json!({ "expires_in": 60 }), now),
            Some(datetime!(2026-10-23 12:01:00 UTC))
        );
        assert_eq!(
            expiry(&json!({ "expires_in": "3600" }), now),
            Some(datetime!(2026-10-23 13:00:00 UTC))
        );
        for absurd in [
            json!({ "expires_in": i64::MAX }),
            json!({ "expires_in": 0 }),
            json!({ "expires_in": -5 }),
            json!({ "expires_in": "soon" }),
            json!({}),
        ] {
            assert_eq!(expiry(&absurd, now), None, "{absurd}");
        }
    }
}

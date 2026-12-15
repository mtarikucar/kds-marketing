//! Signing a mailbox in with Google or Microsoft instead of a password (owner 2026-12-15: "Gmail
//! ve Outlook kısımlarının hepsi olsun"). The sign-in is an OAuth 2.0 authorization code flow of
//! a confidential web client with offline access; the mailbox is then reached over IMAP and SMTP
//! with `XOAUTH2`, an access token its refresh token is exchanged for at the provider's token
//! endpoint, kept in memory until shortly before it ends. Every call goes through the egress
//! client under the `mail` connector scope; nothing here logs a token or a code.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration as StdDuration, Instant};

use base64::Engine;
use jt_app::ports::connectors::{Asset, OAuthApp, OAuthFlow};
use jt_connector::{ConnectorError, Credential, MailOAuth, MailOAuthProvider, MailTls};
use jt_outbound::{EgressError, EgressScope, Method};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use url::Url;

use crate::MailConnector;

/// The egress scope of every token call.
const SCOPE: EgressScope = EgressScope::Connector("mail");
/// How long a token call may take.
const TOKEN_TIMEOUT: StdDuration = StdDuration::from_secs(10);
/// An access token is minted again this long before it ends.
const TOKEN_MARGIN: StdDuration = StdDuration::from_secs(120);
/// How long after a sign-in or a renewal the refresh token is exchanged again and the answer
/// sealed (`MailOAuth::renew_by`): well inside Microsoft's 90 days.
pub const RENEW_AFTER: Duration = Duration::days(30);

/// Google's Gmail scope (IMAP and SMTP), with the address of the account.
pub const GOOGLE_SCOPES: &str = "https://mail.google.com/ openid email";
/// Microsoft's IMAP and SMTP scopes, with the address of the account and a refresh token.
pub const MICROSOFT_SCOPES: &str = "offline_access openid email profile https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send";

/// Where the sign-in and the token calls go; production unless a test points them elsewhere.
#[derive(Clone, Debug)]
pub struct MailOAuthBases {
    pub google_authorize: Url,
    pub google_token: Url,
    pub microsoft_authorize: Url,
    pub microsoft_token: Url,
}

impl MailOAuthBases {
    pub fn production() -> Self {
        let parse = |s: &str| Url::parse(s).expect("a fixed URL parses");
        Self {
            google_authorize: parse("https://accounts.google.com/o/oauth2/v2/auth"),
            google_token: parse("https://oauth2.googleapis.com/token"),
            microsoft_authorize: parse(
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            ),
            microsoft_token: parse("https://login.microsoftonline.com/common/oauth2/v2.0/token"),
        }
    }
}

/// The servers a provider's mailboxes are reached at, with one TLS mode for both (the adapter
/// requires it): Gmail over implicit TLS, Outlook over STARTTLS (its SMTP has no implicit port).
fn servers(provider: MailOAuthProvider) -> (&'static str, u16, &'static str, u16, MailTls) {
    match provider {
        MailOAuthProvider::Google => (
            "smtp.gmail.com",
            465,
            "imap.gmail.com",
            993,
            MailTls::Implicit,
        ),
        MailOAuthProvider::Microsoft => (
            "smtp.office365.com",
            587,
            "outlook.office365.com",
            143,
            MailTls::StartTls,
        ),
    }
}

/// Access tokens minted, by the hash of their refresh token, with when to mint again.
#[derive(Default)]
pub(crate) struct TokenCache(Mutex<HashMap<[u8; 32], (String, Instant)>>);

fn key_of(refresh_token: &str) -> [u8; 32] {
    Sha256::digest(refresh_token.as_bytes()).into()
}

/// The mail provider a sign-in flow is for; `Permanent` for any other flow.
fn provider_of(flow: Option<OAuthFlow>) -> Result<MailOAuthProvider, ConnectorError> {
    match flow {
        Some(OAuthFlow::GoogleMail) => Ok(MailOAuthProvider::Google),
        Some(OAuthFlow::MicrosoftMail) => Ok(MailOAuthProvider::Microsoft),
        _ => Err(ConnectorError::permanent(
            "a mailbox signs in with Google or Microsoft only",
        )),
    }
}

/// The client of `app` when it is the one `provider` signs in with.
fn client_of(app: &OAuthApp, provider: MailOAuthProvider) -> Result<(&str, &str), ConnectorError> {
    match (app, provider) {
        (OAuthApp::Google(g), MailOAuthProvider::Google) => {
            Ok((g.client_id.as_str(), g.client_secret.as_str()))
        }
        (OAuthApp::Microsoft(m), MailOAuthProvider::Microsoft) => {
            Ok((m.client_id.as_str(), m.client_secret.as_str()))
        }
        _ => Err(ConnectorError::permanent(
            "the sign-in's app is not the mailbox provider's",
        )),
    }
}

impl MailConnector {
    /// The authorize URL of a mail sign-in. Holds no secret; a PKCE challenge is not sent (a
    /// confidential client, authenticated by its secret at the token endpoint).
    pub(crate) fn mail_authorize_url(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        state: &str,
        flow: Option<OAuthFlow>,
    ) -> Result<Url, ConnectorError> {
        let provider = provider_of(flow)?;
        let (client_id, _) = client_of(app, provider)?;
        let mut url = match provider {
            MailOAuthProvider::Google => self.bases.google_authorize.clone(),
            MailOAuthProvider::Microsoft => self.bases.microsoft_authorize.clone(),
        };
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("client_id", client_id)
                .append_pair("redirect_uri", redirect.as_str())
                .append_pair("response_type", "code")
                .append_pair("state", state);
            match provider {
                MailOAuthProvider::Google => {
                    q.append_pair("scope", GOOGLE_SCOPES)
                        // A refresh token, on a reconnection too.
                        .append_pair("access_type", "offline")
                        .append_pair("prompt", "consent");
                }
                MailOAuthProvider::Microsoft => {
                    q.append_pair("scope", MICROSOFT_SCOPES)
                        .append_pair("response_mode", "query")
                        .append_pair("prompt", "select_account");
                }
            }
        }
        Ok(url)
    }

    /// The mailbox the authorization `code` signs in: its address (from the ID token the
    /// provider answers with, over this TLS call), its provider's servers, and the refresh token.
    /// An answer without a refresh token or an address is refused.
    pub(crate) async fn mail_exchange(
        &self,
        app: &OAuthApp,
        redirect: &Url,
        code: &str,
        flow: Option<OAuthFlow>,
    ) -> Result<Credential, ConnectorError> {
        let provider = provider_of(flow)?;
        let (client_id, client_secret) = client_of(app, provider)?;
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect.as_str()),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ];
        if provider == MailOAuthProvider::Microsoft {
            form.push(("scope", MICROSOFT_SCOPES));
        }
        let answer = self.token_call(provider, &form).await?;
        let refresh_token = answer["refresh_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or_else(|| ConnectorError::permanent("the sign-in gave no refresh token"))?;
        let address = address_of(&answer).ok_or_else(|| {
            ConnectorError::permission("the sign-in did not share the mailbox address")
        })?;
        if let Some(access) = answer["access_token"].as_str().filter(|t| !t.is_empty()) {
            self.remember(refresh_token, access, &answer);
        }
        let (smtp_host, smtp_port, imap_host, imap_port, tls) = servers(provider);
        Ok(Credential::Mailbox {
            smtp_host: smtp_host.to_owned(),
            smtp_port,
            imap_host: imap_host.to_owned(),
            imap_port,
            username: address.clone(),
            password: String::new(),
            from_address: address,
            tls,
            oauth: Some(MailOAuth {
                provider,
                refresh_token: refresh_token.to_owned(),
                renew_by: Some(OffsetDateTime::now_utc() + RENEW_AFTER),
            }),
        })
    }

    /// The one mailbox a sign-in reaches.
    pub(crate) fn mail_assets(
        &self,
        cred: &Credential,
        flow: Option<OAuthFlow>,
    ) -> Result<Vec<Asset>, ConnectorError> {
        let provider = provider_of(flow)?;
        let Credential::Mailbox {
            from_address,
            oauth: Some(_),
            ..
        } = cred
        else {
            return Err(ConnectorError::permanent("not a signed-in mailbox"));
        };
        Ok(vec![Asset {
            kind_key: "mailbox".to_owned(),
            external_id: from_address.to_lowercase(),
            name: from_address.clone(),
            credential: cred.clone(),
            public: json!({
                "address": from_address,
                "sign_in": provider.key(),
                "onboarding": flow.map(OAuthFlow::key),
            }),
        }])
    }

    /// An access token for `oauth`: the one minted before while it lasts, else a new one.
    pub(crate) async fn access_token(&self, oauth: &MailOAuth) -> Result<String, ConnectorError> {
        let key = key_of(&oauth.refresh_token);
        if let Some((token, until)) = self.tokens.0.lock().expect("token cache").get(&key)
            && *until > Instant::now()
        {
            return Ok(token.clone());
        }
        let answer = self.refresh_call(oauth).await?;
        let token = answer["access_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or_else(|| ConnectorError::transient("the token answer has no access token"))?;
        self.remember(&oauth.refresh_token, token, &answer);
        Ok(token.to_owned())
    }

    /// The credential renewed (`Connector::refresh`): the refresh token exchanged again, the one
    /// the provider rotates to kept, and the next renewal set. `None` for a password mailbox.
    pub(crate) async fn renew(
        &self,
        cred: &Credential,
    ) -> Result<Option<Credential>, ConnectorError> {
        let Credential::Mailbox {
            oauth: Some(oauth), ..
        } = cred
        else {
            return Ok(None);
        };
        let answer = self.refresh_call(oauth).await?;
        let rotated = answer["refresh_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .unwrap_or(&oauth.refresh_token)
            .to_owned();
        if let Some(access) = answer["access_token"].as_str().filter(|t| !t.is_empty()) {
            self.remember(&rotated, access, &answer);
        }
        let mut fresh = cred.clone();
        if let Credential::Mailbox { oauth: Some(o), .. } = &mut fresh {
            o.refresh_token = rotated;
            o.renew_by = Some(OffsetDateTime::now_utc() + RENEW_AFTER);
        }
        Ok(Some(fresh))
    }

    fn remember(&self, refresh_token: &str, access: &str, answer: &Value) {
        let lasts = answer["expires_in"]
            .as_u64()
            .or_else(|| answer["expires_in"].as_str().and_then(|s| s.parse().ok()))
            .unwrap_or(3600);
        let until = Instant::now() + StdDuration::from_secs(lasts).saturating_sub(TOKEN_MARGIN);
        self.tokens
            .0
            .lock()
            .expect("token cache")
            .insert(key_of(refresh_token), (access.to_owned(), until));
    }

    async fn refresh_call(&self, oauth: &MailOAuth) -> Result<Value, ConnectorError> {
        let app = self.app_for(oauth.provider)?;
        let (client_id, client_secret) = client_of(&app, oauth.provider)?;
        let mut form = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", oauth.refresh_token.as_str()),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ];
        if oauth.provider == MailOAuthProvider::Microsoft {
            form.push(("scope", MICROSOFT_SCOPES));
        }
        self.token_call(oauth.provider, &form).await
    }

    fn app_for(&self, provider: MailOAuthProvider) -> Result<OAuthApp, ConnectorError> {
        let apps = self
            .apps
            .as_ref()
            .ok_or_else(|| ConnectorError::permanent("no mail sign-in app is configured"))?;
        match provider {
            MailOAuthProvider::Google => apps.google_app().map(OAuthApp::Google),
            MailOAuthProvider::Microsoft => apps.microsoft_app().map(OAuthApp::Microsoft),
        }
        .ok_or_else(|| ConnectorError::permanent("the mailbox's sign-in app is not configured"))
    }

    /// `POST` the token endpoint of `provider` with `form`. A refused grant is `Auth` (the
    /// mailbox must be signed in again), a busy or unreachable endpoint `Transient`.
    async fn token_call(
        &self,
        provider: MailOAuthProvider,
        form: &[(&str, &str)],
    ) -> Result<Value, ConnectorError> {
        let url = match provider {
            MailOAuthProvider::Google => self.bases.google_token.clone(),
            MailOAuthProvider::Microsoft => self.bases.microsoft_token.clone(),
        };
        let response = self
            .egress
            .prepare(Method::POST, url)
            .timeout(TOKEN_TIMEOUT)
            .form(form)
            .send(SCOPE)
            .await
            .map_err(|e| match e {
                EgressError::HostNotAllowed { .. } | EgressError::NotPublic { .. } => {
                    ConnectorError::permanent("the token endpoint is not allowed")
                }
                _ => ConnectorError::transient("the token endpoint did not answer"),
            })?;
        let status = response.status();
        let body: Value = response
            .json()
            .await
            .map_err(|_| ConnectorError::transient("the token answer is not JSON"))?;
        if status.is_success() {
            return Ok(body);
        }
        let error = body["error"].as_str().unwrap_or("");
        Err(match error {
            "invalid_grant"
            | "unauthorized_client"
            | "invalid_client"
            | "interaction_required"
            | "consent_required" => ConnectorError::auth(format!(
                "{} refused the mailbox sign-in ({error}): sign in again",
                provider_name(provider)
            )),
            _ if status.is_server_error() || status.as_u16() == 429 => {
                ConnectorError::transient("the token endpoint is busy")
            }
            _ => ConnectorError::permanent(format!(
                "{} refused the token call ({})",
                provider_name(provider),
                if error.is_empty() { "no reason" } else { error }
            )),
        })
    }
}

fn provider_name(provider: MailOAuthProvider) -> &'static str {
    match provider {
        MailOAuthProvider::Google => "Google",
        MailOAuthProvider::Microsoft => "Microsoft",
    }
}

/// The mailbox address the token answer's ID token names (`email`, else Microsoft's
/// `preferred_username` when it is an address), lowercased domain kept as given.
fn address_of(answer: &Value) -> Option<String> {
    let id_token = answer["id_token"].as_str()?;
    let payload = id_token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    [
        &claims["email"],
        &claims["preferred_username"],
        &claims["upn"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .map(str::trim)
    .find(|a| a.parse::<lettre::Address>().is_ok())
    .map(str::to_owned)
}

/// The `XOAUTH2` initial response for IMAP: `user=…^Aauth=Bearer …^A^A`, sent once; a second
/// challenge (the server's error details) is answered empty, as the mechanism says.
pub(crate) struct XOAuth2 {
    pub user: String,
    pub token: String,
    pub sent: bool,
}

impl async_imap::Authenticator for XOAuth2 {
    type Response = Vec<u8>;
    fn process(&mut self, _challenge: &[u8]) -> Vec<u8> {
        if self.sent {
            return Vec::new();
        }
        self.sent = true;
        format!("user={}\x01auth=Bearer {}\x01\x01", self.user, self.token).into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_token(claims: Value) -> String {
        let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!(
            "{}.{}.sig",
            enc.encode(b"{\"alg\":\"none\"}"),
            enc.encode(claims.to_string())
        )
    }

    #[test]
    fn reads_the_address_from_the_id_token() {
        let google = json!({ "id_token": id_token(json!({ "email": "tarik@gmail.com" })) });
        assert_eq!(address_of(&google).as_deref(), Some("tarik@gmail.com"));
        let microsoft =
            json!({ "id_token": id_token(json!({ "preferred_username": "a@outlook.com" })) });
        assert_eq!(address_of(&microsoft).as_deref(), Some("a@outlook.com"));
        let none = json!({ "id_token": id_token(json!({ "preferred_username": "not mail" })) });
        assert_eq!(address_of(&none), None);
        assert_eq!(address_of(&json!({})), None);
    }

    #[test]
    fn xoauth2_answers_once_then_empty() {
        use async_imap::Authenticator;
        let mut a = XOAuth2 {
            user: "u@x.com".into(),
            token: "T".into(),
            sent: false,
        };
        assert_eq!(
            a.process(b""),
            b"user=u@x.com\x01auth=Bearer T\x01\x01".to_vec()
        );
        assert!(a.process(b"{\"status\":\"400\"}").is_empty());
    }

    #[test]
    fn each_provider_uses_one_tls_mode_on_its_standard_ports() {
        for p in [MailOAuthProvider::Google, MailOAuthProvider::Microsoft] {
            let (_, smtp, _, imap, tls) = servers(p);
            let expected = match tls {
                MailTls::Implicit => (465, 993),
                MailTls::StartTls => (587, 143),
            };
            assert_eq!((smtp, imap), expected);
        }
    }
}

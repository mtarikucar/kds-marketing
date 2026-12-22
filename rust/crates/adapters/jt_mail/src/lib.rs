//! SMTP and IMAP over the tenant's live egress registry. TLS and hostname verification are
//! mandatory. Credentials and protocol replies never enter diagnostics; attachment bytes are
//! transport-only. No retries: the caller owns recovery and persists Message-ID before sending.
mod imap;
mod oauth;
pub use oauth::{GOOGLE_SCOPES, MICROSOFT_SCOPES, MailOAuthBases, RENEW_AFTER};
mod parse;
pub use parse::event as parse_message;
mod probe;
mod search_read;
mod smtp;
mod socket;

use async_trait::async_trait;
use jt_app::ports::connectors::{
    Asset, Connector, MailMessage, MailOriginal, MailSender, MailboxCursor, MailboxPoller,
    OAuthApp, OAuthFlow, OAuthProvider, PlatformAppConfig, PolledMail, SendReceipt,
};
use jt_connector::{ConnectorError, Credential, MailOAuth, MailTls, ProbeResult, Provider};
use jt_outbound::Egress;
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use std::{sync::Arc, time::Duration};

const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// The most bytes of a whole email as it is written to the server
/// (`jt_app::usecases::inbox::media::MAX_MAIL_MESSAGE_BYTES`, pinned equal by a test).
pub const MAX_MESSAGE_BYTES: usize = 10 * 1024 * 1024;
/// The most bytes of a whole email as it is read from the server: what the large mail services
/// take in at most (Gmail 50 MB, Microsoft 365 less by default), with their files inside.
pub const MAX_INBOUND_BYTES: usize = 50 * 1024 * 1024;

/// A shared mail adapter using the same `Egress` as the tenant host registry. Each call carries
/// its workspace; clones share live host registrations and revocations.
#[derive(Clone)]
pub struct MailConnector {
    egress: Arc<Egress>,
    roots: Vec<Vec<u8>>,
    /// The platform's apps a mailbox signs in with (Google, Microsoft); none in tests that use
    /// passwords only.
    apps: Option<Arc<dyn PlatformAppConfig>>,
    bases: MailOAuthBases,
    tokens: Arc<oauth::TokenCache>,
}
impl std::fmt::Debug for MailConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailConnector").finish_non_exhaustive()
    }
}
impl MailConnector {
    pub fn new(egress: Arc<Egress>) -> Self {
        Self {
            egress,
            roots: Vec::new(),
            apps: None,
            bases: MailOAuthBases::production(),
            tokens: Arc::default(),
        }
    }
    /// Mailboxes may sign in with the platform's Google and Microsoft apps.
    pub fn with_apps(mut self, apps: Arc<dyn PlatformAppConfig>) -> Self {
        self.apps = Some(apps);
        self
    }
    /// Sign-ins and token calls go to `bases` (tests).
    pub fn with_oauth_bases(mut self, bases: MailOAuthBases) -> Self {
        self.bases = bases;
        self
    }
    /// What a mailbox logs in with: its password, or an access token its sign-in is exchanged for.
    async fn secret<'a>(&self, cred: &MailCred<'a>) -> Result<Secret<'a>, ConnectorError> {
        match cred.oauth {
            Some(oauth) => Ok(Secret::Bearer(self.access_token(oauth).await?)),
            None => Ok(Secret::Password(cred.password)),
        }
    }
    /// Trust an additional DER CA certificate (for private PKI or local TLS fixtures).
    /// The certificate chain and declared server hostname are still verified.
    pub fn with_root_certificate(mut self, der: Vec<u8>) -> Result<Self, ConnectorError> {
        let mut roots = tokio_rustls::rustls::RootCertStore::empty();
        roots
            .add(tokio_rustls::rustls::pki_types::CertificateDer::from(
                der.clone(),
            ))
            .map_err(|_| ConnectorError::permanent("invalid mail CA certificate"))?;
        self.roots.push(der);
        Ok(self)
    }
}

struct MailCred<'a> {
    smtp_host: &'a str,
    smtp_port: u16,
    imap_host: &'a str,
    imap_port: u16,
    username: &'a str,
    password: &'a str,
    from_address: &'a str,
    tls: MailTls,
    oauth: Option<&'a MailOAuth>,
}

/// What a session authenticates with: `PLAIN`/`LOGIN` with a password, or `XOAUTH2`.
enum Secret<'a> {
    Password(&'a str),
    Bearer(String),
}
impl<'a> MailCred<'a> {
    fn of(credential: &'a Credential) -> Result<Self, ConnectorError> {
        let Credential::Mailbox {
            smtp_host,
            smtp_port,
            imap_host,
            imap_port,
            username,
            password,
            from_address,
            tls,
            oauth,
        } = credential
        else {
            return Err(ConnectorError::permanent("mailbox credential required"));
        };
        let expected = match tls {
            MailTls::Implicit => (465, 993),
            MailTls::StartTls => (587, 143),
        };
        for (host, port, expected) in [
            (smtp_host, *smtp_port, expected.0),
            (imap_host, *imap_port, expected.1),
        ] {
            let test_host = jt_outbound::TEST_LOOPBACK_ENABLED && host == "localhost";
            if port == 0 || (port != expected && !test_host) {
                return Err(ConnectorError::permanent(
                    "mail port does not match mandatory TLS mode",
                ));
            }
        }
        if username.is_empty()
            || (password.is_empty() && oauth.is_none())
            || from_address.parse::<lettre::Address>().is_err()
        {
            return Err(ConnectorError::permanent("invalid mailbox credential"));
        }
        Ok(Self {
            smtp_host,
            smtp_port: *smtp_port,
            imap_host,
            imap_port: *imap_port,
            username,
            password,
            from_address,
            tls: *tls,
            oauth: oauth.as_ref(),
        })
    }
}

#[async_trait]
impl Connector for MailConnector {
    fn provider(&self) -> Provider {
        Provider::Mail
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[]
    }
    async fn probe(&self, cred: &Credential, public: &Value) -> ProbeResult {
        probe::probe(self, cred, public).await
    }
    async fn on_connected(
        &self,
        _cred: &Credential,
        public: &Value,
    ) -> Result<Value, ConnectorError> {
        workspace_from_public(public)?;
        Ok(Value::Null)
    }
    /// A mailbox signed in with Google or Microsoft renews its refresh token; a password
    /// mailbox has nothing to renew.
    async fn refresh(&self, cred: &Credential) -> Result<Option<Credential>, ConnectorError> {
        self.renew(cred).await
    }
}
/// A mailbox's sign-in with Google or Microsoft: only through its flow (`OAuthFlow::GoogleMail`,
/// `OAuthFlow::MicrosoftMail`), never the provider's own.
#[async_trait]
impl OAuthProvider for MailConnector {
    fn authorize_url(
        &self,
        app: &OAuthApp,
        redirect: &url::Url,
        state: &str,
        _pkce_challenge: Option<&str>,
    ) -> Result<url::Url, ConnectorError> {
        self.mail_authorize_url(app, redirect, state, None)
    }
    async fn exchange(
        &self,
        app: &OAuthApp,
        redirect: &url::Url,
        code: &str,
        _pkce_verifier: Option<&str>,
    ) -> Result<Credential, ConnectorError> {
        self.mail_exchange(app, redirect, code, None).await
    }
    async fn list_assets(&self, cred: &Credential) -> Result<Vec<Asset>, ConnectorError> {
        self.mail_assets(cred, None)
    }
    fn authorize_url_for(
        &self,
        app: &OAuthApp,
        redirect: &url::Url,
        state: &str,
        _pkce_challenge: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<url::Url, ConnectorError> {
        self.mail_authorize_url(app, redirect, state, flow)
    }
    async fn exchange_for(
        &self,
        app: &OAuthApp,
        redirect: &url::Url,
        code: &str,
        _pkce_verifier: Option<&str>,
        flow: Option<OAuthFlow>,
    ) -> Result<Credential, ConnectorError> {
        self.mail_exchange(app, redirect, code, flow).await
    }
    async fn list_assets_for(
        &self,
        cred: &Credential,
        flow: Option<OAuthFlow>,
    ) -> Result<Vec<Asset>, ConnectorError> {
        self.mail_assets(cred, flow)
    }
}
#[async_trait]
impl MailSender for MailConnector {
    async fn send(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        message: MailMessage,
    ) -> Result<SendReceipt, ConnectorError> {
        smtp::send(self, ws, &MailCred::of(cred)?, message).await
    }
}
#[async_trait]
impl MailboxPoller for MailConnector {
    async fn poll(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        public: &Value,
        cursor: &MailboxCursor,
    ) -> Result<(Vec<PolledMail>, MailboxCursor), ConnectorError> {
        let cred = MailCred::of(cred)?;
        imap::poll(self, ws, &cred, public, cursor).await
    }

    async fn original(
        &self,
        ws: WorkspaceId,
        cred: &Credential,
        public: &Value,
        external_id: &str,
    ) -> Result<Option<MailOriginal>, ConnectorError> {
        let cred = MailCred::of(cred)?;
        imap::original(self, ws, &cred, public, external_id).await
    }
}

fn workspace_from_public(public: &Value) -> Result<WorkspaceId, ConnectorError> {
    serde_json::from_value(public["workspace_id"].clone())
        .map_err(|_| ConnectorError::permanent("valid mailbox workspace_id required"))
}

//! Client ID Metadata Documents for the MCP endpoint's OAuth server (`jt_app::usecases::mcp_oauth`):
//! [`EgressClientDocuments`], the `ClientDocuments` port over an egress client of its own.
//!
//! By default ([`EgressClientDocuments::open`]) a document may live on any public host name: the
//! fetch goes out under [`EgressScope::PublicDocument`] (`https`, a public host name, the default
//! port; no IP literal), so any MCP client that publishes its document the standard way can sign
//! in, and no client needs an entry of its own. The operator may restrict that
//! ([`EgressClientDocuments::new`]): to the hosts of `JEETA_OAUTH_CLIENT_HOSTS`, or to the pinned
//! client ids of `JEETA_OAUTH_CLIENT_IDS` (their hosts, and then nothing but those exact URLs),
//! held in this client's fixed tier under the scope [`CLIENT_DOCUMENT_SCOPE`]. Either way no
//! connector's allowlist changes, and no other scope reaches a client document's host.
//! Every fetch goes through the egress client's rules (https only, the DNS guard dropping every
//! address that is not public, redirects never followed) and then this module's:
//!
//! - a redirect is refused ([`ClientDocumentError::Redirected`]), as is any status but `200`;
//! - at most [`MAX_DOCUMENT_BYTES`] are read ([`ClientDocumentError::TooLarge`] beyond);
//! - the whole fetch is bounded by [`FETCH_TIMEOUT`];
//! - at most [`FETCHES_PER_MINUTE`] fetches of documents not already held reach out in any
//!   minute ([`ClientDocumentError::RateLimited`] beyond); refreshing a held one is not counted.
//!
//! What was fetched is cached by the use case (`jt_app::usecases::mcp_oauth::OAuthServer`), which
//! alone knows whether a document is valid.
//!
//! Nothing of a document, a response or a URL's query ever reaches a log line.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jt_app::ports::mcp_oauth::{ClientDocumentError, ClientDocuments};
use reqwest::{Method, StatusCode, header};
use url::Url;

use crate::allowlist::AllowedHost;
use crate::client::{Egress, EgressError, EgressScope};
use crate::public_host::validate_public_host;

/// The egress scope client documents are fetched under when the operator restricts their hosts.
pub const CLIENT_DOCUMENT_SCOPE: &str = "oauth_client_document";
/// The most bytes of a client document read.
pub const MAX_DOCUMENT_BYTES: usize = 16 * 1024;
/// How long one fetch may take, connection and body included.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
/// The most fetches that reach out in a minute.
pub const FETCHES_PER_MINUTE: u32 = 30;

/// The `ClientDocuments` port over an egress client that reaches only public hosts (or, when the
/// operator restricts them, only the trusted ones).
pub struct EgressClientDocuments {
    egress: Egress,
    /// [`EgressScope::PublicDocument`], or the restricted [`CLIENT_DOCUMENT_SCOPE`].
    scope: EgressScope,
    /// When set, the only URLs ever fetched.
    exact: Option<Vec<String>>,
    window: Mutex<(Instant, u32)>,
}

impl std::fmt::Debug for EgressClientDocuments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EgressClientDocuments")
            .finish_non_exhaustive()
    }
}

/// Why the trusted hosts were refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrustedHostsError {
    /// A host is not on the public internet, or is not a host name.
    #[error("{host:?} is not a public host name")]
    NotPublic { host: String },
    /// A pinned client id is not an `https` URL without user information, query or fragment.
    #[error("a pinned client id is not an https URL without user information, query or fragment")]
    BadClientId,
}

impl EgressClientDocuments {
    /// The fetcher of the open default: a document on any public host name, `https` on the
    /// default port, under [`EgressScope::PublicDocument`]; the egress client it uses has an
    /// empty fixed tier, so it reaches nothing a connector does.
    pub fn open() -> EgressClientDocuments {
        EgressClientDocuments::with_egress(Egress::new(&[])).any_public_host()
    }

    /// The restricted fetcher over a new egress client whose only reachable hosts are `hosts`, each a
    /// public host name (no port, no IP literal), under [`CLIENT_DOCUMENT_SCOPE`]; or, with
    /// `exact` client ids, the hosts of those and nothing but those URLs. The allowlist lives for
    /// the whole process (it is built once, at start-up).
    pub fn new(
        hosts: &[String],
        exact: Option<&[String]>,
    ) -> Result<EgressClientDocuments, TrustedHostsError> {
        let hosts: Vec<String> = match exact {
            None => hosts.to_vec(),
            Some(ids) => ids
                .iter()
                .map(|id| {
                    Url::parse(id)
                        .ok()
                        .filter(|u| {
                            u.scheme() == "https"
                                && u.username().is_empty()
                                && u.password().is_none()
                                && u.query().is_none()
                                && u.fragment().is_none()
                                && u.port().is_none()
                        })
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .ok_or(TrustedHostsError::BadClientId)
                })
                .collect::<Result<_, _>>()?,
        };
        let mut entries = Vec::with_capacity(hosts.len());
        for host in &hosts {
            let host = host.trim().to_ascii_lowercase();
            if host.is_empty()
                || host.contains(':')
                || host.parse::<std::net::IpAddr>().is_ok()
                || validate_public_host(&host).is_err()
            {
                return Err(TrustedHostsError::NotPublic { host });
            }
            entries.push(AllowedHost {
                connector: CLIENT_DOCUMENT_SCOPE,
                host: Box::leak(host.into_boxed_str()),
            });
        }
        let fixed: &'static [AllowedHost] = Box::leak(entries.into_boxed_slice());
        Ok(EgressClientDocuments {
            exact: exact.map(<[String]>::to_vec),
            ..EgressClientDocuments::with_egress(Egress::new(fixed))
        })
    }

    /// The fetcher over `egress`, which must allow the trusted hosts under
    /// [`CLIENT_DOCUMENT_SCOPE`]: for tests against an in-process server.
    pub fn with_egress(egress: Egress) -> EgressClientDocuments {
        EgressClientDocuments {
            egress,
            scope: EgressScope::Connector(CLIENT_DOCUMENT_SCOPE),
            exact: None,
            window: Mutex::new((Instant::now(), 0)),
        }
    }

    /// The same fetcher reaching any public host name under [`EgressScope::PublicDocument`]
    /// instead of its fixed tier (a test build also lets it reach this machine).
    pub fn any_public_host(mut self) -> EgressClientDocuments {
        self.scope = EgressScope::PublicDocument;
        self
    }

    /// The same fetcher fetching nothing but these exact URLs: for tests.
    pub fn only(mut self, exact: &[String]) -> EgressClientDocuments {
        self.exact = Some(exact.to_vec());
        self
    }

    /// Counts one fetch in the current minute, or refuses it when the minute is full.
    fn admit(&self) -> bool {
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        if window.0.elapsed() >= Duration::from_secs(60) {
            *window = (Instant::now(), 0);
        }
        if window.1 >= FETCHES_PER_MINUTE {
            return false;
        }
        window.1 += 1;
        true
    }
}

#[async_trait]
impl ClientDocuments for EgressClientDocuments {
    async fn fetch(&self, url: &Url, known: bool) -> Result<Vec<u8>, ClientDocumentError> {
        if self
            .exact
            .as_ref()
            .is_some_and(|ids| !ids.iter().any(|id| id == url.as_str()))
        {
            return Err(ClientDocumentError::NotTrusted);
        }
        if !self.egress.permits(self.scope, url) {
            return Err(ClientDocumentError::NotTrusted);
        }
        // A refresh of a document already held as valid does not spend the shared budget: it is
        // bounded by the use case's cache (a few dozen documents, each every few minutes).
        if !known && !self.admit() {
            return Err(ClientDocumentError::RateLimited);
        }
        // The request's own time-out covers the connection and the whole body.
        async {
            let mut resp = self
                .egress
                .prepare(Method::GET, url.clone())
                .header(header::ACCEPT, "application/json")
                .timeout(FETCH_TIMEOUT)
                .send(self.scope)
                .await
                .map_err(|err| match err {
                    EgressError::HostNotAllowed { .. } | EgressError::NotPublic { .. } => {
                        ClientDocumentError::NotTrusted
                    }
                    _ => ClientDocumentError::Unavailable,
                })?;
            let status = resp.status();
            if status.is_redirection() {
                return Err(ClientDocumentError::Redirected);
            }
            if status != StatusCode::OK {
                return Err(ClientDocumentError::Status(status.as_u16()));
            }
            if resp
                .content_length()
                .is_some_and(|n| n > MAX_DOCUMENT_BYTES as u64)
            {
                return Err(ClientDocumentError::TooLarge);
            }
            let mut body = Vec::new();
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|_| ClientDocumentError::Unavailable)?
            {
                if body.len() + chunk.len() > MAX_DOCUMENT_BYTES {
                    return Err(ClientDocumentError::TooLarge);
                }
                body.extend_from_slice(&chunk);
            }
            Ok(body)
        }
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use axum::Router;
    use axum::http::StatusCode as AxumStatus;
    use axum::response::{IntoResponse, Redirect};
    use axum::routing::get;
    use tokio::net::TcpListener;

    use super::*;

    async fn serve(app: Router) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        addr
    }

    fn documents(addr: SocketAddr) -> EgressClientDocuments {
        EgressClientDocuments::with_egress(
            Egress::new(&[]).with_test_hosts([(CLIENT_DOCUMENT_SCOPE, addr.to_string())]),
        )
    }

    fn app() -> Router {
        Router::new()
            .route("/doc", get(|| async { r#"{"client_id":"x"}"# }))
            .route("/big", get(|| async { "x".repeat(MAX_DOCUMENT_BYTES + 1) }))
            .route("/moved", get(|| async { Redirect::temporary("/doc") }))
            .route(
                "/gone",
                get(|| async { AxumStatus::NOT_FOUND.into_response() }),
            )
    }

    #[tokio::test]
    async fn a_document_is_fetched_and_counted_against_the_minute_s_budget() {
        let addr = serve(app()).await;
        let docs = documents(addr);
        let url = Url::parse(&format!("http://{addr}/doc")).unwrap();
        assert_eq!(
            docs.fetch(&url, false).await.unwrap(),
            br#"{"client_id":"x"}"#
        );
        assert_eq!(
            docs.fetch(&url, false).await.unwrap(),
            br#"{"client_id":"x"}"#
        );
        assert_eq!(docs.window.lock().unwrap().1, 2);
    }

    #[tokio::test]
    async fn with_pinned_ids_nothing_else_is_fetched() {
        let addr = serve(app()).await;
        let pinned = format!("http://{addr}/doc");
        let docs = documents(addr).only(std::slice::from_ref(&pinned));
        assert!(
            docs.fetch(&Url::parse(&pinned).unwrap(), false)
                .await
                .is_ok()
        );
        let other = Url::parse(&format!("http://{addr}/big")).unwrap();
        assert_eq!(
            docs.fetch(&other, false).await,
            Err(ClientDocumentError::NotTrusted)
        );
        assert_eq!(docs.window.lock().unwrap().1, 1);
    }

    #[tokio::test]
    async fn a_document_that_is_too_large_redirects_or_is_missing_is_refused() {
        let addr = serve(app()).await;
        let docs = documents(addr);
        let at = |path: &str| Url::parse(&format!("http://{addr}{path}")).unwrap();
        assert_eq!(
            docs.fetch(&at("/big"), false).await,
            Err(ClientDocumentError::TooLarge)
        );
        assert_eq!(
            docs.fetch(&at("/moved"), false).await,
            Err(ClientDocumentError::Redirected)
        );
        assert_eq!(
            docs.fetch(&at("/gone"), false).await,
            Err(ClientDocumentError::Status(404))
        );
    }

    #[tokio::test]
    async fn a_host_that_is_not_trusted_is_never_reached() {
        let addr = serve(app()).await;
        let docs = documents(addr);
        for other in [
            "https://evil.example/doc",
            "https://claude.ai/doc",
            "http://127.0.0.2/doc",
        ] {
            assert_eq!(
                docs.fetch(&Url::parse(other).unwrap(), false).await,
                Err(ClientDocumentError::NotTrusted),
                "{other}"
            );
        }
        assert_eq!(docs.window.lock().unwrap().1, 0);
    }

    #[tokio::test]
    async fn the_open_fetcher_reaches_a_document_on_any_public_host_and_keeps_every_limit() {
        let addr = serve(app()).await;
        // This test build lets the open scope reach this machine, standing in for a public host.
        let docs = EgressClientDocuments::with_egress(Egress::new(&[])).any_public_host();
        let at = |path: &str| Url::parse(&format!("http://{addr}{path}")).unwrap();
        assert_eq!(
            docs.fetch(&at("/doc"), false).await.unwrap(),
            br#"{"client_id":"x"}"#
        );
        assert_eq!(
            docs.fetch(&at("/big"), false).await,
            Err(ClientDocumentError::TooLarge)
        );
        assert_eq!(
            docs.fetch(&at("/moved"), false).await,
            Err(ClientDocumentError::Redirected)
        );
        *docs.window.lock().unwrap() = (Instant::now(), FETCHES_PER_MINUTE);
        assert_eq!(
            docs.fetch(&at("/doc"), false).await,
            Err(ClientDocumentError::RateLimited)
        );
    }

    #[tokio::test]
    async fn the_open_fetcher_never_reaches_an_address_a_port_or_a_private_name() {
        let docs = EgressClientDocuments::open();
        for refused in [
            "http://chatgpt.com/oauth/codex/client.json",
            "https://chatgpt.com:8443/oauth/codex/client.json",
            "https://93.184.216.34/client.json",
            "https://10.0.0.1/client.json",
            "https://127.0.0.2/client.json",
            "https://169.254.169.254/latest/meta-data",
            "https://[::2]/client.json",
            "https://intranet/client.json",
            "https://x.internal/client.json",
            "https://printer.local/client.json",
        ] {
            assert_eq!(
                docs.fetch(&Url::parse(refused).unwrap(), false).await,
                Err(ClientDocumentError::NotTrusted),
                "{refused}"
            );
        }
        // Nothing refused spent the budget.
        assert_eq!(docs.window.lock().unwrap().1, 0);
        assert!(docs.egress.permits(
            docs.scope,
            &Url::parse("https://chatgpt.com/oauth/codex/client.json").unwrap()
        ));
    }

    #[tokio::test]
    async fn a_refresh_of_a_held_document_does_not_spend_the_budget() {
        let addr = serve(app()).await;
        let docs = documents(addr);
        *docs.window.lock().unwrap() = (Instant::now(), FETCHES_PER_MINUTE);
        let url = Url::parse(&format!("http://{addr}/doc")).unwrap();
        assert!(docs.fetch(&url, true).await.is_ok());
        assert_eq!(
            docs.fetch(&url, false).await,
            Err(ClientDocumentError::RateLimited)
        );
    }

    #[tokio::test]
    async fn fetches_beyond_the_minute_s_budget_are_refused() {
        let addr = serve(app()).await;
        let docs = documents(addr);
        *docs.window.lock().unwrap() = (Instant::now(), FETCHES_PER_MINUTE);
        let url = Url::parse(&format!("http://{addr}/doc")).unwrap();
        assert_eq!(
            docs.fetch(&url, false).await,
            Err(ClientDocumentError::RateLimited)
        );
    }

    #[test]
    fn only_public_host_names_and_exact_https_ids_can_be_trusted() {
        assert!(EgressClientDocuments::new(&["claude.ai".into()], None).is_ok());
        for bad in [
            "localhost",
            "127.0.0.1",
            "10.0.0.1",
            "claude.ai:443",
            "",
            "x.internal",
        ] {
            assert!(
                EgressClientDocuments::new(&[bad.into()], None).is_err(),
                "{bad}"
            );
        }
        let ids = ["https://claude.ai/oauth/mcp-oauth-client-metadata".to_owned()];
        assert!(EgressClientDocuments::new(&[], Some(&ids)).is_ok());
        for bad in [
            "http://claude.ai/x",
            "https://u@claude.ai/x",
            "https://claude.ai/x?q",
            "https://claude.ai/x#f",
            "https://localhost/x",
            "not a url",
        ] {
            assert!(
                EgressClientDocuments::new(&[], Some(&[bad.to_owned()])).is_err(),
                "{bad}"
            );
        }
    }
}

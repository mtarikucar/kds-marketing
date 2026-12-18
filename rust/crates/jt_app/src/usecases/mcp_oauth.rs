//! The MCP endpoint's OAuth 2.1 authorization server: how a client that cannot hold a static
//! key (a Claude connector) signs in, on a person's approval, and acts in one workspace exactly
//! as an API key's agent does.
//!
//! **The flow.** A client sends the person's browser to the authorization endpoint ([`begin`]).
//! The request is checked (the client's metadata document, the exact redirect URI, `code`, PKCE
//! S256, the `resource`) and kept as a pending request; the browser goes on to the panel's
//! consent page, which needs the panel's own session. The page reads the request ([`view`]): who
//! asks, which workspaces the person may connect, what each would allow. The person approves or
//! refuses ([`decide`]); approval creates a grant and a single-use authorization code, and either
//! way the browser goes back to the validated redirect URI with `state` and `iss` (RFC 9207). The
//! client exchanges the code, with its PKCE verifier, for an access token and a refresh token at
//! the token endpoint ([`token`]), and presents the access token to the MCP endpoint
//! ([`authenticate_access`]).
//!
//! **One principal.** A grant is backed by an API key row of its own (its scopes are the granted
//! permissions, its issuer the approver; no bearer can present it). An access token resolves to
//! that key and then through the very rule an API key resolves through
//! (`api_keys::principal_of_key`): the approver must still be an active member, and the
//! connection acts with the granted permissions their current role still holds. So every tool,
//! gate, connection record, ledger entry and wake behaves as for an API key, and revoking the key
//! (the Agents page's "revoke"), removing the approver or demoting them takes effect at the next
//! request. Revoking the grant deletes its codes and tokens.
//!
//! **Client identity.** `client_id` is the HTTPS URL of a Client ID Metadata Document. By default
//! ([`ClientTrust::Any`]) any MCP client may ask, whoever made it (Claude, Codex, Cursor…): its
//! document may live on any public host name, and no client needs code or configuration of its
//! own. What the client is, is then its host: only whoever controls a host can serve a document
//! there, and the consent page shows that host next to the name the document claims, so a
//! document calling itself "Claude" on `evil.example` shows `evil.example`. The operator may
//! restrict who asks, by pinning the exact client ids ([`ClientTrust::Ids`],
//! `JEETA_OAUTH_CLIENT_IDS`) or by trusting hosts ([`ClientTrust::Hosts`],
//! `JEETA_OAUTH_CLIENT_HOSTS`). The document must claim that very URL as its `client_id`, use no
//! client authentication, and declare only redirect URIs that are `https` on its own host or
//! loopback (`http://localhost/…`, `http://127.0.0.1/…`, `http://[::1]/…`, any port at request
//! time); one declaring anything else is refused whole. Fetched documents are cached
//! ([`OAuthServer`]): a valid one for [`DOCUMENT_FRESH`], and kept as a fallback for
//! [`DOCUMENT_STALE_MAX`] when a refresh cannot reach its host; a refusal for [`REFUSAL_FOR`], in
//! a space of its own that never evicts a valid document.
//!
//! **Resources.** A token is bound to the resource it was granted for: the plain `/mcp`, where
//! the person chooses the workspace, or a workspace's own `/mcp/w/<slug>`. An authorization
//! request without `resource` means the plain one. A grant for the plain resource is also good at
//! its own workspace's address (the rule an API key has there); a grant for a workspace's address
//! only there.
//!
//! **Lifetimes.** A pending request lives [`REQUEST_TTL`], a code [`CODE_TTL`], an access token
//! [`ACCESS_TTL`]. A refresh token lives [`REFRESH_TTL`] and is replaced at every use (each new one
//! living [`REFRESH_TTL`] again), but never past [`GRANT_MAX_AGE`] after the approval. Reusing a
//! code revokes the whole grant. A refresh token retired by rotation is honoured again for
//! [`REFRESH_GRACE`] after its rotation, at most [`MAX_GRACE_USES`] times (a retried refresh after
//! a lost response, or two processes refreshing at once), each time with every other check, and
//! issuing a new pair without retiring the first rotation's pair; reused later, it revokes the
//! whole grant. Each refresh token knows its parent (the token it was issued from), and rotating
//! one retires its live siblings as superseded: the retry after a lost response, or a race of
//! which only one branch is used on, keeps working, while a second holder who keeps using another
//! branch presents a superseded token, which revokes the grant like any reuse.
//!
//! **Locks.** Every path that issues or revokes a grant's tokens locks the grant first, then the
//! code or token, then the key, then the tokens it writes, so a refresh racing a revocation waits
//! and finds nothing to issue on, and no two paths can deadlock.
//!
//! **Nothing accumulates.** Every row this module makes is bounded where it is made: a decided
//! request is deleted when it is decided and an undecided one when [`begin`] next runs after it
//! expired; issuing tokens trims the grant's tokens (`McpOAuthRepo::trim`); approving a consent
//! deletes the workspace's old codes and grants that never redeemed their code; revoking a grant
//! deletes its codes and tokens.
//!
//! **Secrets.** Handles, consent tokens, codes and tokens are random ([`TOKEN_BYTES`] bytes) and
//! stored only as hashes; none of them, nor a PKCE verifier or a client document, ever enters a
//! ledger entry, a log line or an error.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jt_ledger::Actor;
use jt_tenancy::{ApiKeyId, Permission, WorkspaceId, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use url::Url;

use super::api_keys::{self, AgentPrincipal, principal_of_key};
use super::auth::{Principal, ctx_for};
use super::{Deps, hash_token, ledger_entry, parse_permissions, permission_keys};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::mcp_oauth::{
    ClientDocumentError, ClientDocuments, OAuthCodeId, OAuthCodeRow, OAuthGrantId, OAuthGrantRow,
    OAuthRequestId, OAuthRequestRow, OAuthTokenId, OAuthTokenKind, OAuthTokenRow, scope_string,
};
use crate::ports::{ApiKeyRow, ApiKeyStatus, TenantRepos};

/// Where the authorization endpoint is served.
pub const AUTHORIZE_PATH: &str = "/oauth/authorize";
/// Where the token endpoint is served.
pub const TOKEN_PATH: &str = "/oauth/token";
/// The panel page that asks the person (`?request=<handle>`).
pub const CONSENT_PAGE: &str = "/oauth/consent";
/// The MCP endpoint's path, the plain resource.
pub const MCP_RESOURCE_PATH: &str = "/mcp";
/// The prefix of a workspace's own MCP endpoint, `/mcp/w/<slug>`.
pub const WORKSPACE_RESOURCE_PREFIX: &str = "/mcp/w/";
/// The well-known path of the protected resource metadata (RFC 9728), to which a resource's path
/// is appended.
pub const PROTECTED_RESOURCE_METADATA: &str = "/.well-known/oauth-protected-resource";
/// What a module's own MCP address adds to an endpoint's path: `/mcp/m/<module>` or
/// `/mcp/w/<slug>/m/<module>`. The address is a view of that endpoint, the same OAuth resource.
pub const MODULE_SEGMENT: &str = "/m/";

/// `path` split into the endpoint it is under and the module it names, when it is a module's
/// own address (`…/m/<module id>` under `/mcp` or a workspace's endpoint); else `(path, None)`.
pub fn split_module(path: &str) -> (&str, Option<&str>) {
    if let Some(i) = path.rfind(MODULE_SEGMENT) {
        let (base, module) = (&path[..i], &path[i + MODULE_SEGMENT.len()..]);
        let under = base == MCP_RESOURCE_PATH
            || base
                .strip_prefix(WORKSPACE_RESOURCE_PREFIX)
                .is_some_and(|slug| !slug.is_empty() && !slug.contains('/'));
        if under && crate::ports::flow::module_id_valid(module) {
            return (base, Some(module));
        }
    }
    (path, None)
}

/// The well-known path of the authorization server metadata (RFC 8414).
pub const AUTHORIZATION_SERVER_METADATA: &str = "/.well-known/oauth-authorization-server";
/// The OpenID discovery path, which some clients read instead; it serves the same document.
pub const OPENID_CONFIGURATION: &str = "/.well-known/openid-configuration";

/// Random bytes in every handle, consent token, code and token.
pub const TOKEN_BYTES: usize = 32;
/// What every access token starts with; only a bearer starting with it is taken for one.
pub const ACCESS_PREFIX: &str = "jt_oat_";
/// What every refresh token starts with.
pub const REFRESH_PREFIX: &str = "jt_ort_";
/// What every authorization code starts with.
pub const CODE_PREFIX: &str = "jt_oac_";
/// What the never-presented secret behind a grant's API key row starts with: never
/// `api_keys::KEY_PREFIX`, so no bearer can authenticate as the key itself.
const BACKING_SECRET_PREFIX: &str = "oauth_grant_";
/// The display prefix of a grant's API key row.
pub const BACKING_KEY_PREFIX: &str = "oauth";

/// How long a pending authorization request waits for the person. With the authorization
/// endpoint's total rate limit (`jt_mcp::oauth::AUTHORIZE_TOTAL` a minute), at most that many
/// times ten requests can be pending at once: each [`begin`] deletes the expired ones first, and a
/// decision deletes its own.
pub const REQUEST_TTL: Duration = Duration::minutes(10);
/// How long an authorization code may be exchanged.
pub const CODE_TTL: Duration = Duration::seconds(60);
/// How long an access token is accepted.
pub const ACCESS_TTL: Duration = Duration::hours(1);
/// How long a refresh token is accepted; each use replaces it with one living this long again.
pub const REFRESH_TTL: Duration = Duration::days(30);
/// How long after the approval a grant's tokens may be refreshed at all: the person approves
/// again after this.
pub const GRANT_MAX_AGE: Duration = Duration::days(365);
/// How long expired codes and retired refresh tokens are kept, so a late reuse is still seen as
/// one.
pub const KEEP_EXPIRED: Duration = Duration::days(1);
/// How long after its rotation a refresh token is honoured again (see the module docs).
pub const REFRESH_GRACE: Duration = Duration::seconds(60);
/// How many times one rotation-retired refresh token is honoured within [`REFRESH_GRACE`].
pub const MAX_GRACE_USES: u32 = 3;

/// How long a fetched, valid client document is used without fetching it again.
pub const DOCUMENT_FRESH: Duration = Duration::minutes(5);
/// How long the last valid copy of a document stands in when it cannot be fetched again.
pub const DOCUMENT_STALE_MAX: Duration = Duration::hours(24);
/// How long a refused client id is answered from memory without fetching again.
pub const REFUSAL_FOR: Duration = Duration::seconds(60);
/// The most valid documents kept; only another valid document, or age, evicts one.
pub const DOCUMENTS_MAX: usize = 64;
/// The most refusals kept, in a space of their own.
pub const REFUSALS_MAX: usize = 256;

/// The longest client name shown, in characters.
pub const CLIENT_NAME_MAX: usize = 64;
/// The longest `state` accepted, in bytes.
pub const STATE_MAX: usize = 1024;
/// The longest redirect URI accepted, in bytes.
pub const REDIRECT_URI_MAX: usize = 2048;
/// The longest `client_id`, code, token or verifier looked at, in bytes.
pub const FIELD_MAX: usize = 2048;
/// The longest workspace slug a resource may name.
pub const SLUG_MAX: usize = 64;
/// The most characters of a refused client's host and path in a log line.
pub const LOGGED_CLIENT_MAX: usize = 200;

/// The answer to every access token that cannot be used, so it never tells why.
pub const INVALID_TOKEN: &str = "invalid token";
const NO_SUCH_REQUEST: &str = "no such authorization request";

/// Permissions a connection is never granted, whatever the person's role: managing the team
/// (the old system's `users.manage`) and minting API keys (a credential that would outlive the
/// grant's revocation), and the bridges' own permissions, which only a bridge's key carries.
pub const NOT_GRANTABLE: &[Permission] = &[
    Permission::TeamManage,
    Permission::ApiKeysManage,
    Permission::CallsBridge,
    Permission::DevicesBridge,
];

/// Every permission a connection may be granted, in their order: the OAuth `scopes_supported`.
pub fn grantable() -> BTreeSet<Permission> {
    Permission::all()
        .iter()
        .copied()
        .filter(|p| !NOT_GRANTABLE.contains(p))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The server's configuration, documents and client cache
// ---------------------------------------------------------------------------------------------

/// Which clients may ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientTrust {
    /// Any client whose document is at an `https` URL on a public host name, the default port and
    /// a path of its own (the default, when the operator sets neither variable below). That the
    /// host is public (no IP literal, no private name, no address that is not public) is the
    /// fetcher's to enforce (`jt_outbound::EgressClientDocuments::open`).
    Any,
    /// Exactly these `client_id` URLs (`JEETA_OAUTH_CLIENT_IDS`); nothing else is ever fetched.
    Ids(Vec<String>),
    /// Any document URL on these hosts, compared in lower case (`JEETA_OAUTH_CLIENT_HOSTS`).
    Hosts(Vec<String>),
}

/// What the cache holds: valid documents and refusals, in separate spaces.
#[derive(Default)]
struct DocumentCache {
    /// Client id → when it was fetched, and the document.
    valid: HashMap<String, (OffsetDateTime, ClientDocument)>,
    /// Client id → when it was refused, and why.
    refused: HashMap<String, (OffsetDateTime, &'static str)>,
}

/// The authorization server of one deployment: its public base URL, which clients it trusts,
/// the port that fetches client documents and the cache of what it fetched. A deployment without
/// a public base URL has none, and the MCP endpoint takes API keys only. Clones share the cache.
#[derive(Clone)]
pub struct OAuthServer {
    issuer: String,
    trust: ClientTrust,
    /// Fetches client metadata documents.
    pub documents: Arc<dyn ClientDocuments>,
    cache: Arc<Mutex<DocumentCache>>,
}

impl fmt::Debug for OAuthServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthServer")
            .field("issuer", &self.issuer)
            .field("trust", &self.trust)
            .finish_non_exhaustive()
    }
}

/// What a token is for: the plain MCP endpoint, or one workspace's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `<base>/mcp`: the person chooses the workspace at consent.
    Plain,
    /// `<base>/mcp/w/<slug>`: consent is locked to that workspace.
    Workspace(String),
}

impl OAuthServer {
    /// The server for the public base URL `base` (its origin; a path is ignored), trusting the
    /// clients `trust` names, whose documents `documents` fetches.
    pub fn new(base: &Url, trust: ClientTrust, documents: Arc<dyn ClientDocuments>) -> OAuthServer {
        let trust = match trust {
            ClientTrust::Hosts(hosts) => {
                ClientTrust::Hosts(hosts.into_iter().map(|h| h.to_ascii_lowercase()).collect())
            }
            ids => ids,
        };
        OAuthServer {
            issuer: base.origin().ascii_serialization(),
            trust,
            documents,
            cache: Arc::default(),
        }
    }

    /// The issuer: the public origin, without a trailing slash (`https://host`).
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The plain MCP endpoint's URL, the resource of `/mcp`.
    pub fn mcp_resource(&self) -> String {
        format!("{}{MCP_RESOURCE_PATH}", self.issuer)
    }

    /// The URL of workspace `slug`'s own MCP endpoint.
    pub fn workspace_resource(&self, slug: &str) -> String {
        format!("{}{WORKSPACE_RESOURCE_PREFIX}{slug}", self.issuer)
    }

    /// The resource whose path is `path` (`/mcp` or `/mcp/w/<slug>`), if it is one.
    pub fn resource_at(&self, path: &str) -> Option<String> {
        let (path, _) = split_module(path);
        if path == MCP_RESOURCE_PATH {
            return Some(self.mcp_resource());
        }
        let slug = path.strip_prefix(WORKSPACE_RESOURCE_PREFIX)?;
        valid_slug(slug).then(|| self.workspace_resource(slug))
    }

    /// What `resource` names, compared exactly (RFC 8707): this deployment's MCP endpoint or a
    /// workspace's, else `None`.
    pub fn target(&self, resource: &str) -> Option<Target> {
        let path = resource.strip_prefix(&self.issuer)?;
        if path == MCP_RESOURCE_PATH {
            return Some(Target::Plain);
        }
        let slug = path.strip_prefix(WORKSPACE_RESOURCE_PREFIX)?;
        valid_slug(slug).then(|| Target::Workspace(slug.to_owned()))
    }

    /// The absolute URL of the protected resource metadata of `resource_path` (RFC 9728: the
    /// resource's path appended to the well-known path).
    pub fn resource_metadata_url(&self, resource_path: &str) -> String {
        format!(
            "{}{PROTECTED_RESOURCE_METADATA}{resource_path}",
            self.issuer
        )
    }

    /// The protected resource metadata (RFC 9728) of the resource at `resource_path`, if it is
    /// one: the resource, this server as its authorization server, the scopes and the header as
    /// the only way to send a token.
    pub fn resource_metadata(&self, resource_path: &str) -> Option<Value> {
        let resource = self.resource_at(resource_path)?;
        Some(json!({
            "resource": resource,
            "authorization_servers": [self.issuer],
            "scopes_supported": permission_keys(&grantable()),
            "bearer_methods_supported": ["header"],
            "resource_name": "Jeeta",
        }))
    }

    /// The authorization server metadata (RFC 8414). It does not list `offline_access`: a refresh
    /// token is issued with every code exchange whatever the scope, and an `offline_access` scope
    /// a client sends anyway is ignored like any scope this server does not know.
    pub fn server_metadata(&self) -> Value {
        json!({
            "issuer": self.issuer,
            "authorization_endpoint": format!("{}{AUTHORIZE_PATH}", self.issuer),
            "token_endpoint": format!("{}{TOKEN_PATH}", self.issuer),
            "response_types_supported": ["code"],
            "response_modes_supported": ["query"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
            "client_id_metadata_document_supported": true,
            "authorization_response_iss_parameter_supported": true,
            "scopes_supported": permission_keys(&grantable()),
        })
    }

    /// The consent page's address for the request with handle `handle`.
    fn consent_url(&self, handle: &str) -> String {
        format!("{}{CONSENT_PAGE}?request={handle}", self.issuer)
    }

    /// `client_id` as a URL this server may fetch a document from: with pinned ids, one of them
    /// exactly; else `https`, a host name (a trusted one when the hosts are restricted), the
    /// default port, a path, and no user information, query or fragment.
    pub fn client_url(&self, client_id: &str) -> Result<Url, &'static str> {
        if client_id.len() > FIELD_MAX {
            return Err("client_id is too long");
        }
        let url = Url::parse(client_id).map_err(|_| "client_id is not a URL")?;
        if let ClientTrust::Ids(ids) = &self.trust {
            return if ids.iter().any(|id| id == client_id) {
                Ok(url)
            } else {
                Err("client_id is not a trusted client")
            };
        }
        if url.scheme() != "https" {
            return Err("client_id must be an https URL");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("client_id must not carry user information");
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err("client_id must not carry a query or fragment");
        }
        if url.port().is_some() || url.path() == "/" || url.path().is_empty() {
            return Err("client_id must be a document URL on the default port");
        }
        let Some(url::Host::Domain(host)) = url.host() else {
            return Err("client_id must name a host");
        };
        match &self.trust {
            ClientTrust::Any => Ok(url),
            ClientTrust::Hosts(hosts) if hosts.iter().any(|trusted| trusted == host) => Ok(url),
            ClientTrust::Hosts(_) => Err("client_id is not served by a trusted host"),
            ClientTrust::Ids(_) => Err("client_id is not a trusted client"),
        }
    }

    /// The client document of `client_id` (already an accepted [`OAuthServer::client_url`]) at
    /// `now`: from the cache when it is fresh (or refused lately), else fetched. Refreshing a
    /// document held as valid does not spend the fetcher's shared budget. A fetch that cannot
    /// reach the host (unavailable, the budget spent, a server error) falls back to the last valid
    /// copy for [`DOCUMENT_STALE_MAX`] and is never remembered as a refusal; a definite refusal (a
    /// 4xx, a redirect, a document too large, not JSON or not valid) forgets the valid copy and is
    /// remembered for [`REFUSAL_FOR`], logged once when it enters the cache.
    async fn document(
        &self,
        client_id: &str,
        url: &Url,
        now: OffsetDateTime,
    ) -> Result<ClientDocument, &'static str> {
        let (stale, known) = {
            let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((at, doc)) = cache.valid.get(client_id)
                && now - *at < DOCUMENT_FRESH
            {
                return Ok(doc.clone());
            }
            if let Some((at, why)) = cache.refused.get(client_id)
                && now - *at < REFUSAL_FOR
            {
                return Err(why);
            }
            let held = cache.valid.get(client_id);
            (
                held.filter(|(at, _)| now - *at < DOCUMENT_STALE_MAX)
                    .map(|(_, doc)| doc.clone()),
                held.is_some(),
            )
        };
        let fetched = self.documents.fetch(url, known).await;
        let outcome = match fetched {
            Ok(bytes) => ClientDocument::parse(&bytes, client_id),
            Err(err) if transient(err) => {
                if let Some(doc) = stale {
                    tracing::warn!(
                        reason = err.key(),
                        "a client metadata document could not be fetched again; its last copy stands"
                    );
                    return Ok(doc);
                }
                return Err("the client metadata document could not be fetched");
            }
            Err(ClientDocumentError::NotTrusted) => Err("client_id is not a trusted client"),
            Err(ClientDocumentError::Redirected) => {
                Err("the client metadata document is served through a redirect")
            }
            Err(ClientDocumentError::TooLarge) => Err("the client metadata document is too large"),
            Err(_) => Err("the client metadata document could not be fetched"),
        };
        match &outcome {
            Ok(doc) => {
                let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
                cache.refused.remove(client_id);
                if !cache.valid.contains_key(client_id) && cache.valid.len() >= DOCUMENTS_MAX {
                    evict_oldest(&mut cache.valid, |(at, _)| *at);
                }
                cache.valid.insert(client_id.to_owned(), (now, doc.clone()));
            }
            Err(why) => {
                self.cache
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .valid
                    .remove(client_id);
                self.refuse(client_id, why, now);
            }
        }
        outcome
    }

    /// Remembers that `client_id` was refused for `why` at `now` (in the refusals' own space,
    /// which never evicts a valid document), and logs it by its host and path when the refusal is
    /// new to the cache, so a client turned away again and again is logged once a minute at most.
    fn refuse(&self, client_id: &str, why: &'static str, now: OffsetDateTime) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let known = cache
            .refused
            .get(client_id)
            .is_some_and(|(at, _)| now - *at < REFUSAL_FOR);
        if known {
            return;
        }
        if !cache.refused.contains_key(client_id) && cache.refused.len() >= REFUSALS_MAX {
            evict_oldest(&mut cache.refused, |(at, _)| *at);
        }
        cache.refused.insert(client_id.to_owned(), (now, why));
        drop(cache);
        log_refused_client(client_id, why);
    }
}

/// Whether a fetch failed for want of reaching the host (so the last valid copy may stand in).
fn transient(err: ClientDocumentError) -> bool {
    matches!(
        err,
        ClientDocumentError::Unavailable | ClientDocumentError::RateLimited
    ) || matches!(err, ClientDocumentError::Status(s) if s >= 500)
}

/// Removes the entry of `map` with the oldest time.
fn evict_oldest<V>(map: &mut HashMap<String, V>, at: impl Fn(&V) -> OffsetDateTime) {
    if let Some(oldest) = map
        .iter()
        .min_by_key(|(_, v)| at(v))
        .map(|(k, _)| k.clone())
    {
        map.remove(&oldest);
    }
}

/// Whether `slug` can be a workspace slug in a resource URL: 1 to [`SLUG_MAX`] ASCII letters,
/// digits, `-` or `_`.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= SLUG_MAX
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The host of a client id (a URL), or the id itself when it has none.
pub fn host_of(client_id: &str) -> String {
    Url::parse(client_id)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| client_id.to_owned())
}

/// A client id as a log line may show it: its host and path only (no scheme, user, query or
/// fragment), without control or format characters, at most [`LOGGED_CLIENT_MAX`] characters.
pub fn loggable_client(client_id: &str) -> String {
    let shown = match Url::parse(client_id) {
        Ok(url) => format!("{}{}", url.host_str().unwrap_or(""), url.path()),
        Err(_) => client_id.split(['?', '#']).next().unwrap_or("").to_owned(),
    };
    shown
        .chars()
        .filter(|c| !c.is_control() && !is_format(*c))
        .take(LOGGED_CLIENT_MAX)
        .collect()
}

/// Whether `c` is a format character (Unicode general category Cf): bidirectional marks and
/// overrides, zero-width characters, the soft hyphen, tags and the like, which can make a name
/// read as something else.
pub fn is_format(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2
        | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

// ---------------------------------------------------------------------------------------------
// The client's metadata document
// ---------------------------------------------------------------------------------------------

/// The fields of a client metadata document this server reads.
#[derive(Deserialize)]
struct RawDocument {
    client_id: String,
    #[serde(default)]
    client_name: Option<String>,
    redirect_uris: Vec<String>,
    #[serde(default)]
    token_endpoint_auth_method: Option<String>,
}

/// A client document that passed every check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientDocument {
    pub client_id: String,
    /// Its name, bounded; its host when it gives none.
    pub client_name: String,
    /// The redirect URIs it declares.
    pub redirect_uris: Vec<Url>,
}

impl ClientDocument {
    /// Parses `bytes` as the document fetched from `client_id`: a JSON object claiming exactly
    /// `client_id` as its own (the check that stops one client passing for another), asking for
    /// no client authentication (`none`, or nothing), and declaring at least one redirect URI,
    /// every one of them `https` on `client_id`'s own host and port, or loopback `http`, and none
    /// with user information or a fragment. Any other declared redirect URI refuses the whole
    /// document. Each refusal says why, in words that hold nothing of the document.
    pub fn parse(bytes: &[u8], client_id: &str) -> Result<ClientDocument, &'static str> {
        let raw: RawDocument = serde_json::from_slice(bytes)
            .map_err(|_| "the client metadata document is not a valid document")?;
        if raw.client_id != client_id {
            return Err("the client metadata document does not claim the URL it was fetched from");
        }
        let own = Url::parse(client_id).map_err(|_| "client_id is not a URL")?;
        if raw
            .token_endpoint_auth_method
            .as_deref()
            .is_some_and(|m| m != "none")
        {
            return Err("the client must use no client authentication (none)");
        }
        if raw.redirect_uris.is_empty() {
            return Err("the client metadata document declares no redirect URI");
        }
        let mut redirect_uris = Vec::with_capacity(raw.redirect_uris.len());
        for declared in &raw.redirect_uris {
            let url = (declared.len() <= REDIRECT_URI_MAX)
                .then(|| Url::parse(declared).ok())
                .flatten()
                .filter(|u| declarable(u, &own))
                .ok_or("the client metadata document declares a redirect URI off its own host")?;
            redirect_uris.push(url);
        }
        let name = raw
            .client_name
            .as_deref()
            .map(bounded_name)
            .unwrap_or_default();
        let client_name = if name.is_empty() {
            host_of(client_id)
        } else {
            name
        };
        Ok(ClientDocument {
            client_id: raw.client_id,
            client_name,
            redirect_uris,
        })
    }

    /// Whether `requested` is one of the document's redirect URIs. A requested URI with user
    /// information or a fragment never is. Otherwise: the same string exactly as a declared
    /// `https` one; or, for a loopback one, a declared loopback URI with the same scheme
    /// (`http`), the same host as written (`localhost`, `127.0.0.1` and `[::1]` are not
    /// interchanged), the same path and the same query, on any port (the port is the only part
    /// left free, as RFC 8252 §7.3 asks).
    pub fn allows(&self, requested: &str) -> bool {
        if requested.len() > REDIRECT_URI_MAX {
            return false;
        }
        let Ok(url) = Url::parse(requested) else {
            return false;
        };
        if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
            return false;
        }
        if is_loopback(&url) {
            return self.redirect_uris.iter().any(|d| {
                is_loopback(d)
                    && d.host_str() == url.host_str()
                    && d.path() == url.path()
                    && d.query() == url.query()
            });
        }
        self.redirect_uris
            .iter()
            .any(|d| !is_loopback(d) && d.as_str() == requested && url.as_str() == requested)
    }
}

/// Whether `url` may be declared as a redirect URI by the document at `own`: no user information
/// or fragment, and either `https` on `own`'s host and port, or a loopback `http` one.
fn declarable(url: &Url, own: &Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => {
            url.host_str().is_some()
                && url.host_str() == own.host_str()
                && url.port_or_known_default() == own.port_or_known_default()
        }
        "http" => is_loopback(url),
        _ => false,
    }
}

/// Whether `url` is an `http` URL on this machine's loopback name or addresses.
fn is_loopback(url: &Url) -> bool {
    url.scheme() == "http"
        && match url.host() {
            Some(url::Host::Domain(d)) => d == "localhost",
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        }
}

/// `raw` without control or format characters, trimmed, cut to [`CLIENT_NAME_MAX`] characters.
fn bounded_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && !is_format(*c))
        .collect();
    let kept: String = cleaned.trim().chars().take(CLIENT_NAME_MAX).collect();
    kept.trim_end().to_owned()
}

// ---------------------------------------------------------------------------------------------
// The authorization endpoint
// ---------------------------------------------------------------------------------------------

/// The query of an authorization request, as the client sent it.
#[derive(Clone, Default, Deserialize)]
pub struct AuthorizeQuery {
    pub response_type: Option<String>,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub scope: Option<String>,
    pub state: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub resource: Option<String>,
}

impl fmt::Debug for AuthorizeQuery {
    /// Shows nothing of the query.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizeQuery").finish_non_exhaustive()
    }
}

/// Why an authorization request was refused.
#[derive(Clone, Debug)]
pub enum AuthorizeError {
    /// Refused before the redirect URI was validated: the person is shown the error, nothing is
    /// redirected. `error` is an RFC 6749 code.
    Page {
        error: &'static str,
        description: &'static str,
    },
    /// Refused after it: the browser goes back to the client with the error, `state` and `iss`.
    Redirect(Url),
    /// The server's budget of authorization requests is spent for now: try again later.
    Busy,
    /// The server could not check the request at all.
    Internal(AppError),
}

impl From<AppError> for AuthorizeError {
    fn from(err: AppError) -> Self {
        AuthorizeError::Internal(err)
    }
}

/// `redirect_uri` with `params` appended to its query, `iss` last.
///
/// # Panics
///
/// When `redirect_uri` is not a URL: it is only ever one a client document declared and
/// [`ClientDocument::allows`] parsed.
fn redirect_with(redirect_uri: &str, params: &[(&str, &str)], issuer: &str) -> Url {
    let mut url = Url::parse(redirect_uri).expect("a validated redirect URI parses");
    {
        let mut query = url.query_pairs_mut();
        for (name, value) in params {
            query.append_pair(name, value);
        }
        query.append_pair("iss", issuer);
    }
    url
}

/// An error redirect to `redirect_uri`: `error`, `error_description`, `state` when the client
/// sent one, and `iss`.
fn error_redirect(
    redirect_uri: &str,
    error: &str,
    description: &str,
    state: Option<&str>,
    issuer: &str,
) -> Url {
    let mut params = vec![("error", error), ("error_description", description)];
    if let Some(state) = state {
        params.push(("state", state));
    }
    redirect_with(redirect_uri, &params, issuer)
}

/// Whether `challenge` is a PKCE S256 challenge: 43 to 128 unreserved characters (43 base64url
/// characters encode a SHA-256 digest).
fn valid_challenge(challenge: &str) -> bool {
    (43..=128).contains(&challenge.len())
        && challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// The permissions a `scope` value names that a connection may be granted; `None` when it names
/// none (absent, empty, or only values this server does not know, `offline_access` among them),
/// which offers every permission the person's role holds. Unknown values are ignored rather than
/// refused, so a client asking for scopes of its own still reaches the consent page.
fn requested_scopes(scope: Option<&str>) -> Option<BTreeSet<Permission>> {
    let grantable = grantable();
    let named: BTreeSet<Permission> = scope?
        .split(' ')
        .filter_map(Permission::parse)
        .filter(|p| grantable.contains(p))
        .collect();
    (!named.is_empty()).then_some(named)
}

/// Logs that the client `client_id` was turned away for `reason`: its host and path only
/// ([`loggable_client`]), so an operator can see which client it was.
fn log_refused_client(client_id: &str, reason: &str) {
    tracing::warn!(
        client = %loggable_client(client_id),
        reason,
        "an authorization request's client was turned away"
    );
}

/// Checks an authorization request and keeps it for the person's decision; returns the consent
/// page's address to send the browser to.
///
/// `client_id` must be a trusted client URL ([`OAuthServer::client_url`]), `redirect_uri` present
/// and not too long, the client's document (cached, see [`OAuthServer`]) must pass
/// [`ClientDocument::parse`] and declare `redirect_uri` ([`ClientDocument::allows`]); a refusal so
/// far is [`AuthorizeError::Page`], and a client turned away is logged once ([`OAuthServer`]).
/// Then `response_type` must be `code`, `code_challenge_method` `S256` with a valid
/// `code_challenge`, `resource` absent (the plain endpoint) or this deployment's MCP endpoint or a
/// workspace's, and `state` at most [`STATE_MAX`] bytes; a refusal from here on is
/// [`AuthorizeError::Redirect`] (`unsupported_response_type`, `invalid_request` or
/// `invalid_target`). Only then, where the pending request is created, is `admit` asked whether
/// the server's total budget allows one more ([`AuthorizeError::Busy`] if not). Requests that
/// expired are deleted on the way.
pub async fn begin(
    server: &OAuthServer,
    deps: &Deps,
    query: AuthorizeQuery,
    admit: impl FnOnce() -> bool,
) -> Result<String, AuthorizeError> {
    let page = |description: &'static str| AuthorizeError::Page {
        error: "invalid_request",
        description,
    };
    let client_id = query
        .client_id
        .as_deref()
        .ok_or(page("client_id is required"))?;
    let now = deps.clock.now();
    let url = server.client_url(client_id).map_err(|description| {
        server.refuse(client_id, description, now);
        AuthorizeError::Page {
            error: "invalid_client",
            description,
        }
    })?;
    let redirect_uri = query
        .redirect_uri
        .as_deref()
        .ok_or(page("redirect_uri is required"))?;
    if redirect_uri.len() > REDIRECT_URI_MAX {
        return Err(page("redirect_uri is too long"));
    }
    let document = server
        .document(client_id, &url, now)
        .await
        .map_err(|description| AuthorizeError::Page {
            error: "invalid_client",
            description,
        })?;
    if !document.allows(redirect_uri) {
        return Err(page("redirect_uri is not one the client declares"));
    }

    let issuer = server.issuer();
    let state = query.state.as_deref();
    if state.is_some_and(|s| s.len() > STATE_MAX) {
        return Err(AuthorizeError::Redirect(error_redirect(
            redirect_uri,
            "invalid_request",
            "state is too long",
            None,
            issuer,
        )));
    }
    let refuse = |error: &str, description: &str| {
        AuthorizeError::Redirect(error_redirect(
            redirect_uri,
            error,
            description,
            state,
            issuer,
        ))
    };
    if query.response_type.as_deref() != Some("code") {
        return Err(refuse(
            "unsupported_response_type",
            "response_type must be code",
        ));
    }
    let challenge = query
        .code_challenge
        .as_deref()
        .ok_or_else(|| refuse("invalid_request", "code_challenge is required (PKCE)"))?;
    if query.code_challenge_method.as_deref() != Some("S256") {
        return Err(refuse(
            "invalid_request",
            "code_challenge_method must be S256",
        ));
    }
    if !valid_challenge(challenge) {
        return Err(refuse("invalid_request", "code_challenge is not valid"));
    }
    let resource = query
        .resource
        .clone()
        .unwrap_or_else(|| server.mcp_resource());
    let target = server.target(&resource).ok_or_else(|| {
        refuse(
            "invalid_target",
            "resource is not this server's MCP endpoint",
        )
    })?;

    // Counted only now, where a pending request is created: requests that never got this far
    // (an untrusted client, a refused document, a malformed query) cannot spend the total.
    if !admit() {
        return Err(AuthorizeError::Busy);
    }
    let handle = deps.tokens.token(TOKEN_BYTES);
    let row = OAuthRequestRow {
        id: OAuthRequestId(deps.ids.uuid()),
        handle_hash: hash_token(&handle),
        client_id: document.client_id,
        client_name: document.client_name,
        redirect_uri: redirect_uri.to_owned(),
        state: state.map(str::to_owned),
        code_challenge: challenge.to_owned(),
        resource,
        locked_slug: match target {
            Target::Plain => None,
            Target::Workspace(slug) => Some(slug),
        },
        requested: requested_scopes(query.scope.as_deref()),
        user_id: None,
        consent_hash: None,
        created_at: now,
        expires_at: now + REQUEST_TTL,
    };
    let mut platform = deps.uow.platform().await?;
    platform.oauth_requests_purge(now).await?;
    platform.oauth_request_insert(row).await?;
    platform.commit().await?;
    Ok(server.consent_url(&handle))
}

// ---------------------------------------------------------------------------------------------
// The consent page
// ---------------------------------------------------------------------------------------------

/// The client as the consent page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConsentClient {
    /// The URL of its metadata document: its real identity.
    pub id: String,
    /// The name its document gives (anyone can claim any name).
    pub name: String,
    /// The host serving the document (the `client_id`'s host): who is really asking, which only
    /// whoever controls that host can be, whatever the name says.
    pub host: String,
}

/// A workspace the person may connect, with what the connection could be granted there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConsentWorkspace {
    pub id: WorkspaceId,
    pub name: String,
    pub slug: String,
    pub role_key: String,
    /// The permissions that may be granted here: requested (or, without a request, any
    /// grantable), held by the person's role, never one of [`NOT_GRANTABLE`].
    pub permissions: Vec<&'static str>,
}

/// What the consent page shows. `Debug` masks the consent token.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct ConsentView {
    pub client: ConsentClient,
    /// The host the browser will go back to.
    pub redirect_host: String,
    /// The MCP address the connection will use.
    pub resource: String,
    /// The workspace slug the request is locked to (a workspace's own MCP address), if any.
    pub locked_slug: Option<String>,
    /// The permissions the client asked for, `None` when it named none.
    pub requested: Option<Vec<&'static str>>,
    /// The workspaces the person may connect: active ones where their role may create agent
    /// connections (`api_keys.manage`), only the locked one when the request is locked.
    pub workspaces: Vec<ConsentWorkspace>,
    /// To send back with the decision: the request's protection against forged decisions.
    pub consent_token: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

impl fmt::Debug for ConsentView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConsentView")
            .field("client", &self.client)
            .field("redirect_host", &self.redirect_host)
            .field("resource", &self.resource)
            .field("locked_slug", &self.locked_slug)
            .field("requested", &self.requested)
            .field("workspaces", &self.workspaces)
            .field("consent_token", &"***")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// The open request with handle `handle` in `platform`, locked until the bundle ends:
/// `NOT_FOUND` when there is none or it expired at `now` (a decided one is gone).
async fn open_request(
    platform: &mut dyn crate::ports::PlatformRepos,
    handle: &str,
    now: OffsetDateTime,
) -> Result<OAuthRequestRow, AppError> {
    platform
        .oauth_request_lock(&hash_token(handle))
        .await?
        .filter(|r| r.expires_at > now)
        .ok_or_else(|| AppError::not_found(NO_SUCH_REQUEST))
}

/// The issuer of this deployment: the origin of the configured public base URL, as
/// [`OAuthServer::new`] makes it; `CONFLICT` when there is none (no OAuth).
fn issuer_of(deps: &Deps) -> Result<String, AppError> {
    deps.apps
        .public_base_url()
        .map(|base| base.origin().ascii_serialization())
        .ok_or_else(|| AppError::conflict("OAuth is not configured: no public base URL"))
}

/// The workspaces of `principal` a request locked to `locked` (or not) may connect, with what
/// may be granted in each: active workspaces where the person's role holds `api_keys.manage`.
fn consent_workspaces(
    principal: &Principal,
    locked: Option<&str>,
    requested: Option<&BTreeSet<Permission>>,
) -> Vec<ConsentWorkspace> {
    let grantable = grantable();
    principal
        .memberships
        .iter()
        .filter(|m| m.workspace_status == WorkspaceStatus::Active)
        .filter(|m| m.permissions.contains(&Permission::ApiKeysManage))
        .filter(|m| locked.is_none_or(|slug| m.workspace_slug == slug))
        .map(|m| {
            let offered: BTreeSet<Permission> = m
                .permissions
                .iter()
                .copied()
                .filter(|p| grantable.contains(p))
                .filter(|p| requested.is_none_or(|r| r.contains(p)))
                .collect();
            ConsentWorkspace {
                id: m.workspace_id,
                name: m.workspace_name.clone(),
                slug: m.workspace_slug.clone(),
                role_key: m.role_key.clone(),
                permissions: permission_keys(&offered),
            }
        })
        .collect()
}

/// The request with handle `handle` for the consent page of the signed-in `principal`.
///
/// The first person to open it claims it; anyone else is `FORBIDDEN`. A request that does not
/// exist, expired or was decided is `NOT_FOUND`. Every read hands out a fresh consent token (the
/// previous one stops counting), which the decision must carry.
pub async fn view(
    deps: &Deps,
    principal: &Principal,
    handle: &str,
) -> Result<ConsentView, AppError> {
    let now = deps.clock.now();
    let mut platform = deps.uow.platform().await?;
    let mut request = open_request(platform.as_mut(), handle, now).await?;
    if request.user_id.is_some_and(|u| u != principal.user_id) {
        return Err(another_persons());
    }
    let consent_token = deps.tokens.token(TOKEN_BYTES);
    request.user_id = Some(principal.user_id);
    request.consent_hash = Some(hash_token(&consent_token));
    platform.oauth_request_update(&request).await?;
    platform.commit().await?;

    let workspaces = consent_workspaces(
        principal,
        request.locked_slug.as_deref(),
        request.requested.as_ref(),
    );
    Ok(ConsentView {
        client: ConsentClient {
            host: host_of(&request.client_id),
            id: request.client_id,
            name: request.client_name,
        },
        redirect_host: host_of(&request.redirect_uri),
        resource: request.resource,
        locked_slug: request.locked_slug,
        requested: request.requested.as_ref().map(permission_keys),
        workspaces,
        consent_token,
        expires_at: request.expires_at,
    })
}

/// A person's answer on the consent page. `Debug` masks the consent token.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// `true` approves, `false` refuses.
    pub approve: bool,
    /// The workspace to connect; required to approve.
    #[serde(default)]
    pub workspace_id: Option<WorkspaceId>,
    /// The permission keys to grant; required (and not empty) to approve.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// The consent token the page last read.
    pub consent_token: String,
}

impl fmt::Debug for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decision")
            .field("approve", &self.approve)
            .field("workspace_id", &self.workspace_id)
            .field("permissions", &self.permissions)
            .field("consent_token", &"***")
            .finish()
    }
}

fn another_persons() -> AppError {
    AppError::forbidden("this authorization request is another person's")
}

/// Decides the request with handle `handle` for the signed-in `principal` and returns where the
/// browser goes next: the client's redirect URI with `code`, `state` and `iss` on approval, with
/// `error=access_denied`, `state` and `iss` on refusal.
///
/// The request must be open (else `NOT_FOUND`), claimed by this person and carry the consent
/// token they last read (else `FORBIDDEN`). Approval needs a workspace among [`view`]'s (else
/// `FORBIDDEN`) and permissions (`VALIDATION` when none or unknown ones) that may all be granted
/// there (else `FORBIDDEN` naming the others in `details.missing`).
///
/// Never two connections at once, in three transactions one after the other:
/// 1. platform-wide: the request is locked, checked, and its consent token consumed (the stored
///    hash cleared), so every concurrent decision on it is refused (`FORBIDDEN`); a refusal
///    deletes the request here;
/// 2. on approval, in the workspace: its codes that expired more than [`KEEP_EXPIRED`] ago and its
///    grants that never redeemed their code (with their key rows) are deleted, then the grant's
///    API key row (named after the client, its scopes the permissions, issued by the person), the
///    grant, a code living [`CODE_TTL`] and the ledger entry `oauth.grant` (payload `client_id`,
///    `client_name`, `resource`, `scopes`, `api_key_id`; never the code) are stored;
/// 3. platform-wide: the request is deleted.
///
/// If 2 fails, the request stays open without a consent token: the page's next read hands out a
/// fresh one and the person can decide again.
pub async fn decide(
    deps: &Deps,
    principal: &Principal,
    handle: &str,
    decision: Decision,
) -> Result<Url, AppError> {
    let issuer = issuer_of(deps)?;
    let issuer = issuer.as_str();
    let now = deps.clock.now();
    let mut platform = deps.uow.platform().await?;
    let mut request = open_request(platform.as_mut(), handle, now).await?;
    if request.user_id != Some(principal.user_id) {
        return Err(another_persons());
    }
    let presented = hash_token(&decision.consent_token);
    if !request
        .consent_hash
        .as_deref()
        .is_some_and(|stored| ct_eq(stored.as_bytes(), presented.as_bytes()))
    {
        return Err(AppError::forbidden("the consent token is not valid"));
    }
    if !decision.approve {
        platform.oauth_request_delete(request.id).await?;
        platform.commit().await?;
        return Ok(error_redirect(
            &request.redirect_uri,
            "access_denied",
            "the person refused the connection",
            request.state.as_deref(),
            issuer,
        ));
    }

    let workspaces = consent_workspaces(
        principal,
        request.locked_slug.as_deref(),
        request.requested.as_ref(),
    );
    let ws = decision
        .workspace_id
        .ok_or_else(|| super::invalid("workspace_id", "choose a workspace"))?;
    let chosen = workspaces
        .iter()
        .find(|w| w.id == ws)
        .ok_or_else(|| AppError::forbidden("this workspace cannot be connected"))?;
    let permissions = parse_permissions(&decision.permissions)?;
    if permissions.is_empty() {
        return Err(super::invalid(
            "permissions",
            "choose at least one permission",
        ));
    }
    let missing: Vec<&str> = permissions
        .iter()
        .map(Permission::key)
        .filter(|k| !chosen.permissions.contains(k))
        .collect();
    if !missing.is_empty() {
        return Err(AppError {
            details: json!({ "reason": "not_grantable", "missing": missing }),
            ..AppError::forbidden("these permissions cannot be granted here")
        });
    }
    // 1. Consume the consent token, and let the connection go before taking another.
    request.consent_hash = None;
    platform.oauth_request_update(&request).await?;
    platform.commit().await?;

    // 2. The grant.
    let ctx = ctx_for(principal, ws, now)?;
    let code = format!("{CODE_PREFIX}{}", deps.tokens.token(TOKEN_BYTES));
    let backing = format!("{BACKING_SECRET_PREFIX}{}", deps.tokens.token(TOKEN_BYTES));
    let key_id = ApiKeyId(deps.ids.uuid());
    let grant_id = OAuthGrantId(deps.ids.uuid());
    let name: String = request
        .client_name
        .chars()
        .take(api_keys::NAME_MAX)
        .collect();
    let mut repos = deps.uow.tenant(ws).await?;
    repos.mcp_oauth().codes_purge(now - KEEP_EXPIRED).await?;
    repos
        .mcp_oauth()
        .abandoned_delete(now - CODE_TTL - KEEP_EXPIRED)
        .await?;
    repos
        .api_keys()
        .insert(ApiKeyRow {
            id: key_id,
            workspace_id: ws,
            name,
            prefix: BACKING_KEY_PREFIX.to_owned(),
            key_hash: hash_token(&backing),
            scopes: permissions.clone(),
            issued_by: principal.user_id,
            status: ApiKeyStatus::Active,
            created_at: now,
            last_used_at: None,
            revoked_at: None,
        })
        .await?;
    repos
        .mcp_oauth()
        .grant_insert(OAuthGrantRow {
            id: grant_id,
            workspace_id: ws,
            api_key_id: key_id,
            client_id: request.client_id.clone(),
            client_name: request.client_name.clone(),
            resource: request.resource.clone(),
            approved_by: principal.user_id,
            approved_at: now,
            redeemed_at: None,
            revoked_at: None,
            revoke_reason: None,
        })
        .await?;
    repos
        .mcp_oauth()
        .code_insert(OAuthCodeRow {
            id: OAuthCodeId(deps.ids.uuid()),
            workspace_id: ws,
            grant_id,
            code_hash: hash_token(&code),
            redirect_uri: request.redirect_uri.clone(),
            code_challenge: request.code_challenge.clone(),
            resource: request.resource.clone(),
            created_at: now,
            expires_at: now + CODE_TTL,
            used_at: None,
        })
        .await?;
    repos
        .ledger()
        .append(ledger_entry(
            &ctx,
            "oauth.grant",
            "oauth_grant",
            grant_id,
            json!({
                "client_id": request.client_id,
                "client_name": request.client_name,
                "resource": request.resource,
                "scopes": permission_keys(&permissions),
                "api_key_id": key_id,
            }),
        )?)
        .await?;
    repos.commit().await?;
    // 3. The request is spent. Gone already (it expired and a new request swept it) is fine.
    let mut platform = deps.uow.platform().await?;
    match platform.oauth_request_delete(request.id).await {
        Ok(()) => platform.commit().await?,
        Err(err) if err.code == ErrorCode::NotFound => {}
        Err(err) => return Err(err),
    }

    let mut params = vec![("code", code.as_str())];
    if let Some(state) = request.state.as_deref() {
        params.push(("state", state));
    }
    Ok(redirect_with(&request.redirect_uri, &params, issuer))
}

// ---------------------------------------------------------------------------------------------
// The token endpoint
// ---------------------------------------------------------------------------------------------

/// The form of a token request (`application/x-www-form-urlencoded`). `Debug` shows nothing.
#[derive(Clone, Default, Deserialize)]
pub struct TokenForm {
    pub grant_type: Option<String>,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub code_verifier: Option<String>,
    pub client_id: Option<String>,
    pub refresh_token: Option<String>,
    pub resource: Option<String>,
    pub scope: Option<String>,
}

impl fmt::Debug for TokenForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenForm").finish_non_exhaustive()
    }
}

/// A successful token response (RFC 6749 §5.1). `Debug` masks both tokens.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct TokenOut {
    pub access_token: String,
    pub token_type: &'static str,
    /// Seconds the access token is accepted for.
    pub expires_in: i64,
    pub refresh_token: String,
    /// The permissions the connection acts with now, space-separated.
    pub scope: String,
}

impl fmt::Debug for TokenOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenOut")
            .field("access_token", &"***")
            .field("token_type", &self.token_type)
            .field("expires_in", &self.expires_in)
            .field("refresh_token", &"***")
            .field("scope", &self.scope)
            .finish()
    }
}

/// A refused token request (RFC 6749 §5.2): the error code and a description that holds no
/// secret.
#[derive(Clone, Debug)]
pub enum TokenError {
    /// An RFC 6749 error with its description.
    Refused {
        error: &'static str,
        description: &'static str,
    },
    /// The server could not answer.
    Internal(AppError),
}

impl From<AppError> for TokenError {
    fn from(err: AppError) -> Self {
        TokenError::Internal(err)
    }
}

fn refused(error: &'static str, description: &'static str) -> TokenError {
    TokenError::Refused { error, description }
}

fn invalid_grant() -> TokenError {
    refused(
        "invalid_grant",
        "the code or refresh token is not valid, expired, or was used",
    )
}

fn invalid_target() -> TokenError {
    refused("invalid_target", "resource is not the one the grant is for")
}

/// Whether `value` is present, starts with `prefix` and is not too long: the cheap check a
/// presented code or token passes before anything is looked up.
fn shaped(value: Option<&str>, prefix: &str) -> bool {
    value.is_some_and(|v| v.starts_with(prefix) && v.len() <= FIELD_MAX)
}

/// Answers a token request: `authorization_code` or `refresh_token`
/// (`unsupported_grant_type` otherwise; `invalid_request` when a field it needs is missing).
/// A code or token of the wrong shape is `invalid_grant` before anything is looked up. Every
/// path locks the grant first, then the code or token, then the key, then the tokens it writes.
///
/// **A code** must be known and unexpired, issued to `client_id` for `redirect_uri` (both exact),
/// with `code_verifier` matching its S256 challenge, and its grant, key and approver still
/// standing; `resource`, when sent, must fit the grant ([`resource_fits`], else
/// `invalid_target`). It is then used, the grant marked redeemed, and an access token and a
/// refresh token issued. A code presented a second time is refused and revokes its grant and
/// every token issued from it (`oauth.code_reuse`).
///
/// **A refresh token** must be known, unexpired, of a grant of `client_id` that still stands and
/// is younger than [`GRANT_MAX_AGE`]; `resource`, when sent, must fit the grant. A live one is
/// retired by rotation, its live siblings (issued from the same parent) are retired as superseded,
/// and a new pair issued. A rotation-retired one is honoured again within [`REFRESH_GRACE`] of its
/// rotation, at most [`MAX_GRACE_USES`] times (a further one is `invalid_grant` without
/// revoking), with every other check, issuing a new pair from it and leaving the first rotation's
/// pair as it is (`oauth.refresh_grace`). Presented later, or retired otherwise (superseded, or
/// dropped by the bound), it revokes the grant (`oauth.refresh_reuse`).
///
/// Issuing tokens trims the grant's tokens (`McpOAuthRepo::trim`). Every other refusal is
/// `invalid_grant`, alike for every reason.
pub async fn token(
    server: &OAuthServer,
    deps: &Deps,
    form: TokenForm,
) -> Result<TokenOut, TokenError> {
    let client_ok = form
        .client_id
        .as_deref()
        .is_some_and(|c| c.len() <= FIELD_MAX);
    match form.grant_type.as_deref() {
        Some("authorization_code") => {
            if !client_ok
                || form.redirect_uri.is_none()
                || form
                    .code_verifier
                    .as_deref()
                    .is_none_or(|v| v.len() > FIELD_MAX)
                || form.code.is_none()
            {
                return Err(refused(
                    "invalid_request",
                    "code, redirect_uri, code_verifier and client_id are required",
                ));
            }
            if !shaped(form.code.as_deref(), CODE_PREFIX) {
                return Err(invalid_grant());
            }
            exchange_code(server, deps, form).await
        }
        Some("refresh_token") => {
            if !client_ok || form.refresh_token.is_none() {
                return Err(refused(
                    "invalid_request",
                    "refresh_token and client_id are required",
                ));
            }
            if !shaped(form.refresh_token.as_deref(), REFRESH_PREFIX) {
                return Err(invalid_grant());
            }
            refresh(server, deps, form).await
        }
        Some(_) => Err(refused(
            "unsupported_grant_type",
            "grant_type must be authorization_code or refresh_token",
        )),
        None => Err(refused("invalid_request", "grant_type is required")),
    }
}

/// Whether `requested` may be used with a grant bound to `bound`, in the bundle of the grant's
/// workspace: the same resource, or, for a grant of the plain resource, the workspace's own
/// address (found through the bundle's workspace, never through the presented slug alone).
pub async fn resource_fits(
    server: &OAuthServer,
    repos: &mut dyn TenantRepos,
    bound: &str,
    requested: &str,
) -> Result<bool, AppError> {
    if requested == bound {
        return Ok(true);
    }
    if bound != server.mcp_resource() {
        return Ok(false);
    }
    let slug = repos.workspace().get().await?.slug;
    Ok(requested == server.workspace_resource(&slug))
}

/// The principal behind grant `grant`'s key, or `invalid_grant` when the grant, its key or its
/// approver no longer stands.
async fn standing(
    repos: &mut dyn TenantRepos,
    grant: &OAuthGrantRow,
    now: OffsetDateTime,
) -> Result<AgentPrincipal, TokenError> {
    if grant.revoked_at.is_some() {
        return Err(invalid_grant());
    }
    let key = repos
        .api_keys()
        .find(grant.api_key_id)
        .await?
        .ok_or_else(invalid_grant)?;
    match principal_of_key(repos, &key, now).await {
        Ok(principal) => Ok(principal),
        Err(err) if err.code == ErrorCode::Unauthenticated => Err(invalid_grant()),
        Err(err) => Err(err.into()),
    }
}

/// The context the system acts in for `grant` at `now`, for its own ledger entries.
fn system_ctx(grant: &OAuthGrantRow, now: OffsetDateTime) -> Ctx {
    Ctx {
        workspace_id: grant.workspace_id,
        actor: Actor::System {
            component: "mcp_oauth".into(),
        },
        permissions: BTreeSet::new(),
        role_key: None,
        now,
        agent_connection_id: None,
    }
}

/// Revokes `grant` for the reuse `reason` (`code_reuse`, `refresh_reuse`) and ledgers it as
/// `oauth.<reason>` by the system, in `repos`: the grant is marked revoked, its codes and tokens
/// deleted and its key revoked. A grant already revoked is left as it is.
async fn revoke_on_reuse(
    repos: &mut dyn TenantRepos,
    grant: &OAuthGrantRow,
    reason: &str,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if grant.revoked_at.is_some() {
        return Ok(());
    }
    repos
        .mcp_oauth()
        .grant_revoke(grant.id, now, reason)
        .await?;
    repos.api_keys().revoke(grant.api_key_id, now).await?;
    repos
        .ledger()
        .append(ledger_entry(
            &system_ctx(grant, now),
            &format!("oauth.{reason}"),
            "oauth_grant",
            grant.id,
            json!({ "client_id": grant.client_id, "reason": reason }),
        )?)
        .await?;
    Ok(())
}

/// Stores a new access token and refresh token of `grant` at `now` in `repos` (the refresh token
/// issued from `parent`, `None` for the first pair), trims the grant's tokens, and answers them
/// with `principal`'s permissions as the scope. The refresh token never outlives the grant's
/// [`GRANT_MAX_AGE`].
async fn issue(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    grant: &OAuthGrantRow,
    principal: &AgentPrincipal,
    parent: Option<OAuthTokenId>,
    now: OffsetDateTime,
) -> Result<TokenOut, AppError> {
    let access = format!("{ACCESS_PREFIX}{}", deps.tokens.token(TOKEN_BYTES));
    let refresh = format!("{REFRESH_PREFIX}{}", deps.tokens.token(TOKEN_BYTES));
    let refresh_until = (now + REFRESH_TTL).min(grant.approved_at + GRANT_MAX_AGE);
    for (kind, plain, expires_at) in [
        (OAuthTokenKind::Access, &access, now + ACCESS_TTL),
        (OAuthTokenKind::Refresh, &refresh, refresh_until),
    ] {
        repos
            .mcp_oauth()
            .token_insert(OAuthTokenRow {
                id: OAuthTokenId(deps.ids.uuid()),
                workspace_id: grant.workspace_id,
                grant_id: grant.id,
                kind,
                token_hash: hash_token(plain),
                created_at: now,
                expires_at,
                retired_at: None,
                rotated_at: None,
                grace_uses: 0,
                parent_id: match kind {
                    OAuthTokenKind::Refresh => parent,
                    OAuthTokenKind::Access => None,
                },
            })
            .await?;
    }
    repos.mcp_oauth().trim(grant.id, now, KEEP_EXPIRED).await?;
    Ok(TokenOut {
        access_token: access,
        token_type: "Bearer",
        expires_in: ACCESS_TTL.whole_seconds(),
        refresh_token: refresh,
        scope: scope_string(&principal.permissions),
    })
}

/// The `authorization_code` grant (see [`token`]); the form's fields are present.
async fn exchange_code(
    server: &OAuthServer,
    deps: &Deps,
    form: TokenForm,
) -> Result<TokenOut, TokenError> {
    let code = form.code.as_deref().unwrap_or_default();
    let redirect_uri = form.redirect_uri.as_deref().unwrap_or_default();
    let verifier = form.code_verifier.as_deref().unwrap_or_default();
    let client_id = form.client_id.as_deref().unwrap_or_default();
    if let Some(resource) = form.resource.as_deref()
        && server.target(resource).is_none()
    {
        return Err(invalid_target());
    }
    let found = {
        let mut platform = deps.uow.platform().await?;
        platform.oauth_code_find_by_hash(&hash_token(code)).await?
    };
    let Some(found) = found else {
        return Err(invalid_grant());
    };
    let now = deps.clock.now();
    let mut repos = deps.uow.tenant(found.workspace_id).await?;
    // Grant first, then code, key and tokens: the order every path keeps.
    let grant = repos
        .mcp_oauth()
        .grant_lock(found.grant_id)
        .await?
        .ok_or_else(invalid_grant)?;
    let row = repos
        .mcp_oauth()
        .code_lock(found.id)
        .await?
        .filter(|c| c.grant_id == grant.id)
        .ok_or_else(invalid_grant)?;
    if row.used_at.is_some() {
        revoke_on_reuse(repos.as_mut(), &grant, "code_reuse", now).await?;
        repos.commit().await?;
        return Err(invalid_grant());
    }
    if row.expires_at <= now
        || grant.client_id != client_id
        || row.redirect_uri != redirect_uri
        || !pkce_matches(verifier, &row.code_challenge)
    {
        return Err(invalid_grant());
    }
    if let Some(resource) = form.resource.as_deref()
        && !resource_fits(server, repos.as_mut(), &row.resource, resource).await?
    {
        return Err(invalid_target());
    }
    let principal = standing(repos.as_mut(), &grant, now).await?;
    repos.mcp_oauth().code_mark_used(row.id, now).await?;
    repos.mcp_oauth().grant_redeemed(grant.id, now).await?;
    let out = issue(deps, repos.as_mut(), &grant, &principal, None, now).await?;
    repos.commit().await?;
    Ok(out)
}

/// The `refresh_token` grant (see [`token`]); the form's fields are present.
async fn refresh(
    server: &OAuthServer,
    deps: &Deps,
    form: TokenForm,
) -> Result<TokenOut, TokenError> {
    let presented = form.refresh_token.as_deref().unwrap_or_default();
    let client_id = form.client_id.as_deref().unwrap_or_default();
    let found = {
        let mut platform = deps.uow.platform().await?;
        platform
            .oauth_token_find_by_hash(&hash_token(presented))
            .await?
    };
    let Some(found) = found.filter(|t| t.kind == OAuthTokenKind::Refresh) else {
        return Err(invalid_grant());
    };
    let now = deps.clock.now();
    let mut repos = deps.uow.tenant(found.workspace_id).await?;
    // Grant first, then token, key and tokens: the order every path keeps. A concurrent refresh
    // of the same grant waits here and then sees the token as the other left it; a concurrent
    // revocation leaves nothing to issue on.
    let grant = repos
        .mcp_oauth()
        .grant_lock(found.grant_id)
        .await?
        .ok_or_else(invalid_grant)?;
    let row = repos
        .mcp_oauth()
        .token_lock(found.id)
        .await?
        .filter(|t| t.grant_id == grant.id)
        .ok_or_else(invalid_grant)?;
    // Live: rotated now. Retired by rotation within the grace: honoured again. Retired otherwise
    // (superseded by a sibling's rotation, dropped by the bound) or rotated longer ago: a reuse.
    let graced = match (row.retired_at, row.rotated_at) {
        (None, _) => false,
        (Some(_), Some(rotated)) if now - rotated <= REFRESH_GRACE => {
            if row.grace_uses >= MAX_GRACE_USES {
                return Err(invalid_grant());
            }
            true
        }
        _ => {
            revoke_on_reuse(repos.as_mut(), &grant, "refresh_reuse", now).await?;
            repos.commit().await?;
            return Err(invalid_grant());
        }
    };
    if row.expires_at <= now
        || grant.client_id != client_id
        || now >= grant.approved_at + GRANT_MAX_AGE
    {
        return Err(invalid_grant());
    }
    if let Some(resource) = form.resource.as_deref()
        && !resource_fits(server, repos.as_mut(), &grant.resource, resource).await?
    {
        return Err(invalid_target());
    }
    let principal = standing(repos.as_mut(), &grant, now).await?;
    if graced {
        if !repos
            .mcp_oauth()
            .token_grace(row.id, MAX_GRACE_USES)
            .await?
        {
            return Err(invalid_grant());
        }
        repos
            .ledger()
            .append(ledger_entry(
                &system_ctx(&grant, now),
                "oauth.refresh_grace",
                "oauth_grant",
                grant.id,
                json!({ "client_id": grant.client_id, "grace_use": row.grace_uses + 1 }),
            )?)
            .await?;
    } else {
        repos.mcp_oauth().token_rotate(row.id, now).await?;
    }
    let out = issue(deps, repos.as_mut(), &grant, &principal, Some(row.id), now).await?;
    repos.commit().await?;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// The MCP endpoint and revocation
// ---------------------------------------------------------------------------------------------

/// The principal behind an OAuth access token presented to the MCP endpoint at `resource`, at
/// the clock's time.
///
/// The token must start with [`ACCESS_PREFIX`], be a known access token, unretired and unexpired,
/// of a grant that is not revoked and fits `resource` ([`resource_fits`]: its own resource, or
/// for a grant of the plain resource its own workspace's address); its grant's key (read by id)
/// and approver then resolve as an API key's do (`api_keys::principal_of_key`). Anything else is
/// `UNAUTHENTICATED` with [`INVALID_TOKEN`], alike for every reason: never a fallback.
pub async fn authenticate_access(
    server: &OAuthServer,
    deps: &Deps,
    bearer: &str,
    resource: &str,
) -> Result<AgentPrincipal, AppError> {
    let invalid = || AppError::unauthenticated(INVALID_TOKEN);
    if !bearer.starts_with(ACCESS_PREFIX) || bearer.len() > FIELD_MAX {
        return Err(invalid());
    }
    let now = deps.clock.now();
    let found = {
        let mut platform = deps.uow.platform().await?;
        platform
            .oauth_token_find_by_hash(&hash_token(bearer))
            .await?
    };
    let token = found
        .filter(|t| t.kind == OAuthTokenKind::Access)
        .filter(|t| t.retired_at.is_none() && t.expires_at > now)
        .ok_or_else(invalid)?;
    let mut repos = deps.uow.tenant(token.workspace_id).await?;
    let grant = repos
        .mcp_oauth()
        .grant_find(token.grant_id)
        .await?
        .filter(|g| g.revoked_at.is_none())
        .ok_or_else(invalid)?;
    if !resource_fits(server, repos.as_mut(), &grant.resource, resource).await? {
        return Err(invalid());
    }
    let key = repos
        .api_keys()
        .find(grant.api_key_id)
        .await?
        .ok_or_else(invalid)?;
    let principal = principal_of_key(repos.as_mut(), &key, now)
        .await
        .map_err(|err| {
            if err.code == ErrorCode::Unauthenticated {
                invalid()
            } else {
                err
            }
        })?;
    repos.commit().await?;
    Ok(principal)
}

/// Revokes `grant` on `ctx`'s behalf in `repos` (its key is revoked by the caller): the grant is
/// marked revoked, its codes and tokens deleted, and `oauth.revoke` written (payload
/// `client_id`, `reason`). The Agents page's revoke and a member's removal both come here.
pub(crate) async fn revoke_grant(
    repos: &mut dyn TenantRepos,
    ctx: &Ctx,
    grant: &OAuthGrantRow,
) -> Result<(), AppError> {
    repos
        .mcp_oauth()
        .grant_revoke(grant.id, ctx.now, "revoked")
        .await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "oauth.revoke",
            "oauth_grant",
            grant.id,
            json!({ "client_id": grant.client_id, "reason": "revoked" }),
        )?)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Rules
// ---------------------------------------------------------------------------------------------

/// Whether the PKCE `verifier` (43 to 128 unreserved characters) hashes to `challenge` under S256:
/// `BASE64URL(SHA-256(verifier)) == challenge`, compared in constant time.
pub fn pkce_matches(verifier: &str, challenge: &str) -> bool {
    if !(43..=128).contains(&verifier.len())
        || !verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
    {
        return false;
    }
    let computed = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    ct_eq(computed.as_bytes(), challenge.as_bytes())
}

/// Whether `a` and `b` are equal, in time that depends only on their lengths.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A fetcher answering each URL from a script, counting its fetches.
    #[derive(Default)]
    struct Script {
        answers: Mutex<HashMap<String, Result<Vec<u8>, ClientDocumentError>>>,
        fetches: AtomicUsize,
        known: AtomicUsize,
    }

    impl Script {
        fn set(&self, url: &str, answer: Result<Vec<u8>, ClientDocumentError>) {
            self.answers.lock().unwrap().insert(url.to_owned(), answer);
        }
    }

    #[async_trait::async_trait]
    impl ClientDocuments for Script {
        async fn fetch(&self, url: &Url, known: bool) -> Result<Vec<u8>, ClientDocumentError> {
            self.fetches.fetch_add(1, Ordering::SeqCst);
            if known {
                self.known.fetch_add(1, Ordering::SeqCst);
            }
            self.answers
                .lock()
                .unwrap()
                .get(url.as_str())
                .cloned()
                .unwrap_or(Err(ClientDocumentError::NotTrusted))
        }
    }

    fn server_with(trust: ClientTrust, script: Arc<Script>) -> OAuthServer {
        OAuthServer::new(&Url::parse("https://jeeta.example").unwrap(), trust, script)
    }

    fn server() -> OAuthServer {
        server_with(
            ClientTrust::Hosts(vec!["Claude.ai".into()]),
            Arc::new(Script::default()),
        )
    }

    /// Claude's own documents, verbatim.
    const CLAUDE: &str = "https://claude.ai/oauth/mcp-oauth-client-metadata";
    const CLAUDE_DOC: &str = r#"{"client_id":"https://claude.ai/oauth/mcp-oauth-client-metadata","client_name":"Claude","client_uri":"https://claude.ai","redirect_uris":["https://claude.ai/api/mcp/auth_callback"],"grant_types":["authorization_code","refresh_token","urn:ietf:params:oauth:grant-type:jwt-bearer"],"response_types":["code"],"token_endpoint_auth_method":"none"}"#;
    const ID: &str = "https://claude.ai/oauth/claude-code-client-metadata";
    const CODE_DOC: &str = r#"{"client_id":"https://claude.ai/oauth/claude-code-client-metadata","client_name":"Claude Code","client_uri":"https://claude.ai","redirect_uris":["http://localhost/callback","http://127.0.0.1/callback"],"grant_types":["authorization_code","refresh_token"],"response_types":["code"],"token_endpoint_auth_method":"none"}"#;

    #[test]
    fn the_issuer_and_resources_come_from_the_public_origin() {
        let s = server();
        assert_eq!(s.issuer(), "https://jeeta.example");
        assert_eq!(s.mcp_resource(), "https://jeeta.example/mcp");
        assert_eq!(
            s.workspace_resource("acme"),
            "https://jeeta.example/mcp/w/acme"
        );
        assert_eq!(s.target("https://jeeta.example/mcp"), Some(Target::Plain));
        assert_eq!(
            s.target("https://jeeta.example/mcp/w/acme-x1"),
            Some(Target::Workspace("acme-x1".into()))
        );
        for other in [
            "https://jeeta.example/mcp/",
            "https://jeeta.example/api/mcp",
            "https://other.example/mcp",
            "https://jeeta.example.evil/mcp",
            "https://jeeta.example/mcp/w/",
            "https://jeeta.example/mcp/w/a/b",
            "http://jeeta.example/mcp",
        ] {
            assert_eq!(s.target(other), None, "{other}");
        }
        assert_eq!(
            s.resource_metadata_url("/mcp"),
            "https://jeeta.example/.well-known/oauth-protected-resource/mcp"
        );
    }

    /// A module's own address is a view of the endpoint it is under, the same resource.
    #[test]
    fn a_module_address_is_its_endpoint_s_resource() {
        assert_eq!(
            split_module("/mcp/m/materials"),
            ("/mcp", Some("materials"))
        );
        assert_eq!(
            split_module("/mcp/w/acme/m/my-module"),
            ("/mcp/w/acme", Some("my-module"))
        );
        for plain in [
            "/mcp",
            "/mcp/w/acme",
            "/mcp/m/",
            "/mcp/m/X",
            "/mcp/w//m/a1",
            "/x/m/ab",
        ] {
            assert_eq!(split_module(plain), (plain, None), "{plain}");
        }
        let s = server();
        assert_eq!(
            s.resource_at("/mcp/w/acme/m/materials"),
            s.resource_at("/mcp/w/acme")
        );
    }

    /// Claude uses the metadata-document method only when both of these are advertised.
    #[test]
    fn the_server_metadata_advertises_cimd_and_the_none_auth_method_together() {
        let doc = server().server_metadata();
        assert_eq!(doc["client_id_metadata_document_supported"], json!(true));
        assert!(
            doc["token_endpoint_auth_methods_supported"]
                .as_array()
                .unwrap()
                .contains(&json!("none"))
        );
        assert_eq!(doc["code_challenge_methods_supported"], json!(["S256"]));
        assert_eq!(
            doc["authorization_response_iss_parameter_supported"],
            json!(true)
        );
        let scopes = doc["scopes_supported"].as_array().unwrap();
        for never in NOT_GRANTABLE {
            assert!(!scopes.contains(&json!(never.key())), "{never:?}");
        }
        // Refresh tokens come with every code; `offline_access` is not advertised.
        assert!(!scopes.contains(&json!("offline_access")));
    }

    #[test]
    fn only_document_urls_on_trusted_hosts_are_client_ids() {
        let s = server();
        assert!(s.client_url(ID).is_ok());
        for bad in [
            "http://claude.ai/oauth/x",
            "https://claude.ai/",
            "https://claude.ai",
            "https://user@claude.ai/x",
            "https://claude.ai/x?y=1",
            "https://claude.ai/x#f",
            "https://claude.ai:8443/x",
            "https://claude.ai.evil.example/x",
            "https://evil.example/claude.ai",
            "https://1.2.3.4/x",
            "not a url",
        ] {
            assert!(s.client_url(bad).is_err(), "{bad}");
        }
    }

    /// OpenAI Codex's document, verbatim: a client no line of this server names.
    const CODEX: &str = "https://chatgpt.com/oauth/codex/client.json";
    const CODEX_DOC: &str = r#"{"client_id":"https://chatgpt.com/oauth/codex/client.json","client_uri":"https://chatgpt.com/codex","application_type":"native","redirect_uris":["http://127.0.0.1/callback","http://localhost/callback"],"token_endpoint_auth_method":"none","token_endpoint_auth_methods_supported":["none"],"grant_types":["authorization_code","refresh_token"],"response_types":["code"],"client_name":"Codex","logo_uri":"https://persistent.oaistatic.com/sonic/misc/openai-logo.png"}"#;

    #[test]
    fn by_default_a_document_url_on_any_host_name_is_a_client_id() {
        let s = server_with(ClientTrust::Any, Arc::new(Script::default()));
        for good in [
            CODEX,
            CLAUDE,
            ID,
            "https://cursor.example/oauth/client.json",
        ] {
            assert_eq!(s.client_url(good).unwrap().as_str(), good);
        }
        // Every other rule of a client id still holds.
        for bad in [
            "http://chatgpt.com/oauth/codex/client.json",
            "https://chatgpt.com/",
            "https://chatgpt.com",
            "https://user@chatgpt.com/x",
            "https://chatgpt.com/x?y=1",
            "https://chatgpt.com/x#f",
            "https://chatgpt.com:8443/x",
            "https://1.2.3.4/x",
            "https://[2606:4700:4700::1111]/x",
            "not a url",
        ] {
            assert!(s.client_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn codex_s_real_document_is_a_client_on_any_loopback_port() {
        let codex = ClientDocument::parse(CODEX_DOC.as_bytes(), CODEX).unwrap();
        assert_eq!(codex.client_name, "Codex");
        assert!(codex.allows("http://127.0.0.1:53682/callback"));
        assert!(codex.allows("http://127.0.0.1:1455/callback"));
        assert!(codex.allows("http://localhost:39011/callback"));
        for bad in [
            "http://127.0.0.1:53682/other",
            "http://[::1]:53682/callback",
            "https://chatgpt.com/callback",
            "http://evil.example:53682/callback",
        ] {
            assert!(!codex.allows(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn by_default_a_client_on_its_own_host_is_shown_by_that_host_whatever_it_is_called() {
        let script = Arc::new(Script::default());
        let s = server_with(ClientTrust::Any, script.clone());
        let fake = "https://evil.example/claude.json";
        script.set(
            fake,
            Ok(br#"{"client_id":"https://evil.example/claude.json","client_name":"Claude","redirect_uris":["https://evil.example/cb","http://127.0.0.1/cb"]}"#.to_vec()),
        );
        let url = s.client_url(fake).unwrap();
        let doc = s.document(fake, &url, at(0)).await.unwrap();
        assert_eq!(doc.client_name, "Claude");
        assert_eq!(host_of(&doc.client_id), "evil.example");
        // It can still send codes nowhere but its own host and loopback.
        assert!(!doc.allows("https://claude.ai/api/mcp/auth_callback"));
        // A document claiming another client's URL is refused.
        script.set(fake, Ok(CLAUDE_DOC.as_bytes().to_vec()));
        assert!(s.document(fake, &url, at(10)).await.is_err());
    }

    #[test]
    fn pinned_ids_admit_exactly_themselves() {
        let s = server_with(
            ClientTrust::Ids(vec![CLAUDE.into()]),
            Arc::new(Script::default()),
        );
        assert!(s.client_url(CLAUDE).is_ok());
        for other in [
            ID,
            "https://claude.ai/oauth/mcp-oauth-client-metadata/",
            "https://claude.ai/x",
        ] {
            assert!(s.client_url(other).is_err(), "{other}");
        }
    }

    fn doc(body: Value) -> Result<ClientDocument, &'static str> {
        ClientDocument::parse(body.to_string().as_bytes(), ID)
    }

    #[test]
    fn claude_s_real_documents_are_clients() {
        let web = ClientDocument::parse(CLAUDE_DOC.as_bytes(), CLAUDE).unwrap();
        assert_eq!(web.client_name, "Claude");
        assert!(web.allows("https://claude.ai/api/mcp/auth_callback"));
        let code = ClientDocument::parse(CODE_DOC.as_bytes(), ID).unwrap();
        assert_eq!(code.client_name, "Claude Code");
        assert!(code.allows("http://localhost:53682/callback"));
        assert!(code.allows("http://127.0.0.1:9/callback"));
    }

    #[test]
    fn a_document_must_claim_its_own_url_and_redirect_only_to_its_own_host_or_loopback() {
        let ok = doc(json!({
            "client_id": ID,
            "client_name": " Cla\u{202E}ude\u{200B}\u{7} ",
            "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"],
        }))
        .unwrap();
        assert_eq!(ok.client_name, "Claude");
        for refused in [
            json!({ "client_id": "https://claude.ai/other", "redirect_uris": ["https://claude.ai/cb"] }),
            json!({ "client_id": ID, "redirect_uris": [] }),
            json!({ "client_id": ID, "redirect_uris": ["ftp://claude.ai/y"] }),
            // One redirect off its own host refuses the whole document.
            json!({ "client_id": ID, "redirect_uris": ["https://claude.ai/cb", "https://evil.example/cb"] }),
            json!({ "client_id": ID, "redirect_uris": ["https://claude.ai:8443/cb"] }),
            json!({ "client_id": ID, "redirect_uris": ["https://claude.ai/cb#f"] }),
            json!({ "client_id": ID, "redirect_uris": ["https://u@claude.ai/cb"] }),
            json!({ "client_id": ID, "redirect_uris": ["http://claude.ai/cb"] }),
            json!({ "client_id": ID, "redirect_uris": ["javascript:alert(1)"] }),
            json!({ "client_id": ID, "redirect_uris": ["https://claude.ai/cb"], "token_endpoint_auth_method": "client_secret_basic" }),
        ] {
            assert!(doc(refused.clone()).is_err(), "{refused}");
        }
        assert!(ClientDocument::parse(b"<html>", ID).is_err());
        let unnamed =
            doc(json!({ "client_id": ID, "redirect_uris": ["https://claude.ai/cb"] })).unwrap();
        assert_eq!(unnamed.client_name, "claude.ai");
    }

    #[test]
    fn redirects_match_exactly_and_loopback_on_any_port_only() {
        let d = doc(json!({
            "client_id": ID,
            "redirect_uris": ["https://claude.ai/api/mcp/auth_callback", "http://localhost/callback?x=1", "http://127.0.0.1/callback"],
        }))
        .unwrap();
        assert!(d.allows("https://claude.ai/api/mcp/auth_callback"));
        assert!(d.allows("http://localhost:53682/callback?x=1"));
        assert!(d.allows("http://127.0.0.1:9/callback"));
        for bad in [
            "https://claude.ai/api/mcp/auth_callback/",
            "https://claude.ai/api/mcp/auth_callback?x=1",
            "https://claude.ai/api/mcp/auth_callback#f",
            "http://localhost:1/callback",
            "http://localhost:1/callback?x=2",
            "http://localhost:1/callback?x=1#f",
            "http://u@localhost:1/callback?x=1",
            "http://127.0.0.1:9/callback#frag",
            "http://u:p@127.0.0.1:9/callback",
            "http://localhost:1/other",
            "http://[::1]:1/callback",
            "https://localhost/callback",
            "http://evil.example/callback",
        ] {
            assert!(!d.allows(bad), "{bad}");
        }
    }

    #[test]
    fn a_refused_client_is_logged_by_its_host_and_path_only() {
        assert_eq!(
            loggable_client("https://u:p@evil.example/x/y?secret=1#f"),
            "evil.example/x/y"
        );
        assert_eq!(loggable_client("not a url?q=1"), "not a url");
        assert_eq!(loggable_client("bad\u{7}\u{202E}id"), "badid");
        assert_eq!(
            loggable_client(&format!("https://h.example/{}", "a".repeat(500)))
                .chars()
                .count(),
            LOGGED_CLIENT_MAX
        );
    }

    #[test]
    fn pkce_needs_the_s256_of_the_verifier() {
        // RFC 7636 appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert!(pkce_matches(verifier, challenge));
        assert!(!pkce_matches(challenge, challenge));
        assert!(!pkce_matches("short", challenge));
        assert!(valid_challenge(challenge));
        assert!(!valid_challenge("plain"));
    }

    #[test]
    fn unknown_or_ungrantable_scopes_do_not_narrow_the_request() {
        assert_eq!(requested_scopes(None), None);
        assert_eq!(requested_scopes(Some("openid offline_access")), None);
        assert_eq!(requested_scopes(Some("team.manage api_keys.manage")), None);
        assert_eq!(
            requested_scopes(Some("inbox.work team.manage offline_access")),
            Some(BTreeSet::from([Permission::InboxWork]))
        );
    }

    #[test]
    fn constant_time_equality_is_equality() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
    }

    fn at(minutes: i64) -> OffsetDateTime {
        time::macros::datetime!(2026-12-04 12:00 UTC) + Duration::minutes(minutes)
    }

    #[tokio::test]
    async fn the_document_cache_keeps_valid_documents_apart_from_refusals() {
        let script = Arc::new(Script::default());
        let s = server_with(ClientTrust::Hosts(vec!["claude.ai".into()]), script.clone());
        let url = Url::parse(ID).unwrap();
        script.set(ID, Ok(CODE_DOC.as_bytes().to_vec()));
        assert!(s.document(ID, &url, at(0)).await.is_ok());
        // Fresh: answered from memory.
        assert!(s.document(ID, &url, at(4)).await.is_ok());
        assert_eq!(script.fetches.load(Ordering::SeqCst), 1);

        // Its host cannot be reached, or the budget is spent: the last copy stands for a day, and
        // the refresh of a held document says so to the fetcher (it does not spend the budget).
        script.set(ID, Err(ClientDocumentError::Unavailable));
        assert!(s.document(ID, &url, at(10)).await.is_ok());
        assert_eq!(script.known.load(Ordering::SeqCst), 1);
        script.set(ID, Err(ClientDocumentError::RateLimited));
        assert!(s.document(ID, &url, at(60 * 23)).await.is_ok());
        assert!(s.document(ID, &url, at(60 * 25)).await.is_err());

        // Refusals live in their own space: a flood of them never evicts a valid document.
        script.set(ID, Ok(CODE_DOC.as_bytes().to_vec()));
        let now = at(60 * 26);
        assert!(s.document(ID, &url, now).await.is_ok());
        for i in 0..(REFUSALS_MAX + 10) {
            let other = format!("https://claude.ai/junk/{i}");
            let u = Url::parse(&other).unwrap();
            assert!(s.document(&other, &u, now).await.is_err());
        }
        let before = script.fetches.load(Ordering::SeqCst);
        assert!(s.document(ID, &url, now).await.is_ok());
        assert_eq!(script.fetches.load(Ordering::SeqCst), before);
        // A refusal is remembered for a minute, then fetched again.
        let junk = "https://claude.ai/junk/0";
        let ju = Url::parse(junk).unwrap();
        let now = at(60 * 27);
        assert!(s.document(junk, &ju, now).await.is_err());
        let fetched = script.fetches.load(Ordering::SeqCst);
        assert!(
            s.document(junk, &ju, now + Duration::seconds(30))
                .await
                .is_err()
        );
        assert_eq!(script.fetches.load(Ordering::SeqCst), fetched);
        script.set(junk, Ok(br#"{"client_id":"https://claude.ai/junk/0","redirect_uris":["https://claude.ai/cb"]}"#.to_vec()));
        assert!(
            s.document(junk, &ju, now + Duration::seconds(61))
                .await
                .is_ok()
        );

        // A transient failure is never remembered as a refusal: the next request fetches again.
        let flaky = "https://claude.ai/flaky";
        let fu = Url::parse(flaky).unwrap();
        script.set(flaky, Err(ClientDocumentError::Status(503)));
        assert!(s.document(flaky, &fu, at(60 * 30)).await.is_err());
        script.set(flaky, Ok(br#"{"client_id":"https://claude.ai/flaky","redirect_uris":["https://claude.ai/cb"]}"#.to_vec()));
        assert!(s.document(flaky, &fu, at(60 * 30)).await.is_ok());

        // A document that turns invalid is forgotten at once, not served stale.
        script.set(ID, Ok(br#"{"client_id":"https://claude.ai/oauth/claude-code-client-metadata","redirect_uris":["https://evil.example/cb"]}"#.to_vec()));
        assert!(s.document(ID, &url, at(60 * 40)).await.is_err());
    }

    #[test]
    fn the_never_grantable_permissions_are_the_old_ones_and_the_credential_makers() {
        let g = grantable();
        for p in NOT_GRANTABLE {
            assert!(!g.contains(p));
        }
        assert!(g.contains(&Permission::WorkspaceRead));
    }

    #[test]
    fn format_characters_are_recognised() {
        for c in [
            '\u{202E}',
            '\u{200B}',
            '\u{FEFF}',
            '\u{2066}',
            '\u{00AD}',
            '\u{E0041}',
        ] {
            assert!(is_format(c), "{c:?}");
        }
        for c in ['a', 'ş', ' ', '-'] {
            assert!(!is_format(c), "{c:?}");
        }
    }
}

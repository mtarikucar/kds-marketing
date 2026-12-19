//! The MCP endpoint's OAuth 2.1 authorization server (`usecases::mcp_oauth`): the rows it keeps
//! and the port that fetches a client's metadata document.
//!
//! - A pending authorization request ([`OAuthRequestRow`]) is platform-wide: it is made before
//!   anyone has chosen a workspace. It is found by the hash of its handle, the random value in
//!   the consent page's address.
//! - A grant ([`OAuthGrantRow`]) is a workspace's: one person's approval for one client, backed by
//!   an API key row of its own (`api_key_id`) through which the connection acts exactly as an API
//!   key's agent does. Its codes ([`OAuthCodeRow`]) and tokens ([`OAuthTokenRow`]) are the
//!   workspace's too, found platform-wide by their hashes.
//! - A registered client ([`OAuthClientRow`]) is platform-wide: a public client that registered
//!   itself (RFC 7591 dynamic registration) instead of naming a metadata document. Its id is
//!   public, as a client id is; it holds no secret.
//!
//! No row holds a secret in the clear: handles, consent tokens, codes and tokens are kept as
//! their SHA-256 hashes (`usecases::hash_token`), and `Debug` masks the hashes.

use std::collections::BTreeSet;

use async_trait::async_trait;
use jt_tenancy::{ApiKeyId, Permission, UserId, WorkspaceId, define_id};
use time::OffsetDateTime;
use url::Url;

use super::Masked;
use crate::error::AppError;

define_id!(
    /// A pending authorization request.
    OAuthRequestId
);
define_id!(
    /// A grant: one person's approval of one client in one workspace.
    OAuthGrantId
);
define_id!(
    /// An authorization code.
    OAuthCodeId
);
define_id!(
    /// An access or refresh token.
    OAuthTokenId
);

/// An authorization request waiting for a person's decision. Every field but the hashes and the
/// claiming user is what the client asked for, already checked. A decided request is deleted in
/// the transaction that decides it; an undecided one once it has expired.
#[derive(Clone, PartialEq, Eq)]
pub struct OAuthRequestRow {
    pub id: OAuthRequestId,
    /// The hash of the handle in the consent page's address.
    pub handle_hash: String,
    /// The client's identity: the URL of its metadata document.
    pub client_id: String,
    /// The name the client's document gives, bounded.
    pub client_name: String,
    /// The redirect URI, one the client's document declares.
    pub redirect_uri: String,
    /// The client's `state`, echoed back on the redirect.
    pub state: Option<String>,
    /// The PKCE challenge (S256).
    pub code_challenge: String,
    /// The resource the token is for: the MCP endpoint or one workspace's.
    pub resource: String,
    /// The slug the resource is locked to (`/mcp/w/<slug>`), if any.
    pub locked_slug: Option<String>,
    /// The permissions the client asked for; `None` when it named none this server knows.
    pub requested: Option<BTreeSet<Permission>>,
    /// The signed-in user who opened the consent page first; nobody else may decide it.
    pub user_id: Option<UserId>,
    /// The hash of the consent token the page must send back with the decision.
    pub consent_hash: Option<String>,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

impl std::fmt::Debug for OAuthRequestRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthRequestRow")
            .field("id", &self.id)
            .field("handle_hash", &Masked)
            .field("client_id", &self.client_id)
            .field("client_name", &self.client_name)
            .field("redirect_uri", &self.redirect_uri)
            .field("state", &self.state.as_ref().map(|_| Masked))
            .field("code_challenge", &Masked)
            .field("resource", &self.resource)
            .field("locked_slug", &self.locked_slug)
            .field("requested", &self.requested)
            .field("user_id", &self.user_id)
            .field("consent_hash", &self.consent_hash.as_ref().map(|_| Masked))
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// A person's approval of a client in a workspace, backed by the API key `api_key_id` (its scopes
/// are the granted permissions, its issuer the approver).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthGrantRow {
    pub id: OAuthGrantId,
    pub workspace_id: WorkspaceId,
    pub api_key_id: ApiKeyId,
    pub client_id: String,
    pub client_name: String,
    /// The resource every token of the grant is bound to.
    pub resource: String,
    pub approved_by: UserId,
    pub approved_at: OffsetDateTime,
    /// When its code was first exchanged for tokens; `None` while it never was.
    pub redeemed_at: Option<OffsetDateTime>,
    pub revoked_at: Option<OffsetDateTime>,
    /// Why it was revoked: `revoked` (a person), `code_reuse` or `refresh_reuse`.
    pub revoke_reason: Option<String>,
}

/// An authorization code, single use, bound to its grant, redirect URI, PKCE challenge and
/// resource.
#[derive(Clone, PartialEq, Eq)]
pub struct OAuthCodeRow {
    pub id: OAuthCodeId,
    pub workspace_id: WorkspaceId,
    pub grant_id: OAuthGrantId,
    pub code_hash: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub resource: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub used_at: Option<OffsetDateTime>,
}

impl std::fmt::Debug for OAuthCodeRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthCodeRow")
            .field("id", &self.id)
            .field("workspace_id", &self.workspace_id)
            .field("grant_id", &self.grant_id)
            .field("code_hash", &Masked)
            .field("redirect_uri", &self.redirect_uri)
            .field("code_challenge", &Masked)
            .field("resource", &self.resource)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .field("used_at", &self.used_at)
            .finish()
    }
}

/// Whether a token is an access token or a refresh token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OAuthTokenKind {
    Access,
    Refresh,
}

impl OAuthTokenKind {
    /// The stored form.
    pub fn key(self) -> &'static str {
        match self {
            OAuthTokenKind::Access => "access",
            OAuthTokenKind::Refresh => "refresh",
        }
    }

    /// The kind stored as `raw`.
    pub fn parse(raw: &str) -> Option<OAuthTokenKind> {
        match raw {
            "access" => Some(OAuthTokenKind::Access),
            "refresh" => Some(OAuthTokenKind::Refresh),
            _ => None,
        }
    }
}

/// An access or refresh token of a grant. A retired refresh token is kept a day (and at most
/// [`MAX_RETIRED_REFRESH`] of a grant), so presenting it again is seen as reuse; every token of a
/// revoked grant is deleted.
#[derive(Clone, PartialEq, Eq)]
pub struct OAuthTokenRow {
    pub id: OAuthTokenId,
    pub workspace_id: WorkspaceId,
    pub grant_id: OAuthGrantId,
    pub kind: OAuthTokenKind,
    pub token_hash: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub retired_at: Option<OffsetDateTime>,
    /// When a refresh token was retired by rotation (its successor issued); `None` for a live
    /// token and for one retired for any other reason. Only a rotation-retired refresh token may
    /// be honoured again within the grace window.
    pub rotated_at: Option<OffsetDateTime>,
    /// How many times a rotation-retired refresh token was honoured within the grace window.
    pub grace_uses: u32,
    /// The refresh token this refresh token was issued from; `None` for the first pair of a
    /// grant (and always for an access token). Tokens with the same parent are siblings: rotating
    /// one retires the others as superseded.
    pub parent_id: Option<OAuthTokenId>,
}

impl std::fmt::Debug for OAuthTokenRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthTokenRow")
            .field("id", &self.id)
            .field("workspace_id", &self.workspace_id)
            .field("grant_id", &self.grant_id)
            .field("kind", &self.kind)
            .field("token_hash", &Masked)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .field("retired_at", &self.retired_at)
            .field("rotated_at", &self.rotated_at)
            .field("grace_uses", &self.grace_uses)
            .field("parent_id", &self.parent_id)
            .finish()
    }
}

/// A public client that registered itself (RFC 7591), kept so an authorization request naming
/// its `client_id` can be checked against the redirect URIs it registered. Everything but the id
/// and the times is what the client said of itself: its name is not verified. Bounded where it is
/// made: a registration deletes the clients never named by an authorization request a day after
/// they registered, and those no authorization request named for longer than a grant can live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthClientRow {
    /// `jt_dcr_` and random characters: the client's identity, public.
    pub client_id: String,
    /// The name the client gave itself, bounded; possibly empty.
    pub client_name: String,
    /// The redirect URIs it registered: `https`, or loopback `http`.
    pub redirect_uris: Vec<String>,
    pub created_at: OffsetDateTime,
    /// When an authorization request last named it; `None` until one does.
    pub last_used_at: Option<OffsetDateTime>,
}

/// The most live access tokens a grant keeps; issuing more deletes the oldest.
pub const MAX_LIVE_ACCESS: usize = 10;
/// The most live refresh tokens a grant keeps; issuing more retires the oldest.
pub const MAX_LIVE_REFRESH: usize = 5;
/// The most retired refresh tokens a grant keeps (for reuse detection); the oldest go first.
pub const MAX_RETIRED_REFRESH: usize = 10;

/// The workspace's grants, codes and tokens. Lookups by hash live on `PlatformRepos`.
///
/// Rows never accumulate: revoking a grant deletes its codes and tokens, [`McpOAuthRepo::trim`]
/// bounds a grant's tokens whenever tokens are issued, and approving a consent sweeps the
/// workspace's old codes and abandoned grants ([`McpOAuthRepo::codes_purge`],
/// [`McpOAuthRepo::abandoned_delete`]). There is no periodic sweeper.
#[async_trait]
pub trait McpOAuthRepo: Send + Sync {
    /// A `row.workspace_id` other than the bundle's is `INTERNAL`; an API key or approver that is
    /// not there is `NOT_FOUND`; a key that already backs a grant is `CONFLICT`.
    async fn grant_insert(&mut self, row: OAuthGrantRow) -> Result<(), AppError>;
    /// The grant `id`, if it is this workspace's.
    async fn grant_find(&mut self, id: OAuthGrantId) -> Result<Option<OAuthGrantRow>, AppError>;
    /// The grant `id`, locked until the bundle ends (`select … for update`): every path that
    /// issues or revokes a grant's tokens locks the grant first, then its key, then its tokens.
    async fn grant_lock(&mut self, id: OAuthGrantId) -> Result<Option<OAuthGrantRow>, AppError>;
    /// The grant backed by API key `key`, if any.
    async fn grant_by_key(&mut self, key: ApiKeyId) -> Result<Option<OAuthGrantRow>, AppError>;
    /// Every grant of the workspace, approved first first.
    async fn grants(&mut self) -> Result<Vec<OAuthGrantRow>, AppError>;
    /// Marks grant `id` revoked at `at` for `reason` (a grant already revoked keeps its time and
    /// reason) and deletes every code and token of it. An unknown id is `NOT_FOUND`.
    async fn grant_revoke(
        &mut self,
        id: OAuthGrantId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), AppError>;
    /// Sets grant `id`'s `redeemed_at` to `at` unless it is set. An unknown id is `NOT_FOUND`.
    async fn grant_redeemed(
        &mut self,
        id: OAuthGrantId,
        at: OffsetDateTime,
    ) -> Result<(), AppError>;
    /// Deletes the grants approved before `before` whose code was never redeemed, together with
    /// their API key rows (and so their codes); returns how many grants went.
    async fn abandoned_delete(&mut self, before: OffsetDateTime) -> Result<u64, AppError>;
    /// Deletes the workspace's codes that expired before `before`; returns how many went.
    async fn codes_purge(&mut self, before: OffsetDateTime) -> Result<u64, AppError>;
    /// A `row.workspace_id` other than the bundle's is `INTERNAL`; a grant that is not this
    /// workspace's is `NOT_FOUND`; a taken hash is `CONFLICT`.
    async fn code_insert(&mut self, row: OAuthCodeRow) -> Result<(), AppError>;
    /// The code `id`, locked until the bundle ends (`select … for update`).
    async fn code_lock(&mut self, id: OAuthCodeId) -> Result<Option<OAuthCodeRow>, AppError>;
    /// Sets the code's `used_at` to `at`. An unknown id is `NOT_FOUND`.
    async fn code_mark_used(&mut self, id: OAuthCodeId, at: OffsetDateTime)
    -> Result<(), AppError>;
    /// A `row.workspace_id` other than the bundle's is `INTERNAL`; a grant that is not this
    /// workspace's is `NOT_FOUND`; a taken hash is `CONFLICT`.
    async fn token_insert(&mut self, row: OAuthTokenRow) -> Result<(), AppError>;
    /// The token `id`, locked until the bundle ends (`select … for update`).
    async fn token_lock(&mut self, id: OAuthTokenId) -> Result<Option<OAuthTokenRow>, AppError>;
    /// Retires refresh token `id` by rotation at `at` (`retired_at` and `rotated_at`), unless it
    /// is already retired, and retires its live siblings (the grant's other live refresh tokens
    /// with the same parent) as superseded (`retired_at` only, so they are not graceable). An
    /// unknown id is `NOT_FOUND`.
    async fn token_rotate(&mut self, id: OAuthTokenId, at: OffsetDateTime) -> Result<(), AppError>;
    /// Counts one use of token `id` within the grace window (`grace_uses + 1`) if it has had
    /// fewer than `max`, and says whether it did (a compare-and-set, the second guard behind the
    /// row lock). An unknown id is `NOT_FOUND`.
    async fn token_grace(&mut self, id: OAuthTokenId, max: u32) -> Result<bool, AppError>;
    /// Bounds grant `grant`'s rows at `now`, in this order: deletes its expired access tokens and
    /// its codes that expired more than `keep` ago; deletes its refresh tokens that expired, or
    /// were retired more than `keep` ago; retires (not by rotation) its live refresh tokens beyond
    /// the [`MAX_LIVE_REFRESH`] newest; deletes its retired refresh tokens beyond the
    /// [`MAX_RETIRED_REFRESH`] most recently retired; deletes its live access tokens beyond the
    /// [`MAX_LIVE_ACCESS`] newest. "Newest" orders by `created_at`, then id. Returns how many rows
    /// went or were retired.
    async fn trim(
        &mut self,
        grant: OAuthGrantId,
        now: OffsetDateTime,
        keep: time::Duration,
    ) -> Result<u64, AppError>;
}

/// Why a client's metadata document could not be had. None of them carries the document or the
/// response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientDocumentError {
    /// The URL's host is not one the operator trusts to serve client documents.
    NotTrusted,
    /// The server answered with a redirect, which is never followed.
    Redirected,
    /// The document is larger than the fetcher reads.
    TooLarge,
    /// The server answered with a status other than `200`.
    Status(u16),
    /// Too many documents were fetched lately; try again later.
    RateLimited,
    /// The host could not be reached (DNS, connection, TLS, time-out).
    Unavailable,
}

impl ClientDocumentError {
    /// A short code for logs and error descriptions.
    pub fn key(self) -> &'static str {
        match self {
            ClientDocumentError::NotTrusted => "not_trusted",
            ClientDocumentError::Redirected => "redirected",
            ClientDocumentError::TooLarge => "too_large",
            ClientDocumentError::Status(_) => "status",
            ClientDocumentError::RateLimited => "rate_limited",
            ClientDocumentError::Unavailable => "unavailable",
        }
    }
}

/// Fetches a client's metadata document, the JSON at its `client_id` URL, through the egress
/// client: only what the operator trusts, never following a redirect, reading at most a small
/// number of bytes, and within a fetch budget. The use case caches what it fetched
/// (`usecases::mcp_oauth`).
#[async_trait]
pub trait ClientDocuments: Send + Sync {
    /// The bytes served at `url` with status `200`. `known` says the caller already holds a
    /// valid copy and is refreshing it: such a fetch does not spend the shared fetch budget (it
    /// is bounded by the cache: a few dozen documents, each refreshed every few minutes).
    async fn fetch(&self, url: &Url, known: bool) -> Result<Vec<u8>, ClientDocumentError>;
}

/// The permission keys of `set`, in their order, joined by spaces: an OAuth `scope` value.
pub fn scope_string(set: &BTreeSet<Permission>) -> String {
    set.iter()
        .map(Permission::key)
        .collect::<Vec<_>>()
        .join(" ")
}

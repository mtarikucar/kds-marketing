//! The MCP endpoint's OAuth grants (`jt_app::usecases::mcp_oauth`, `0064_mcp_oauth`), shared by
//! the fake and PostgreSQL: the same use cases over either unit of work must give the same
//! answers, so the in-memory twin cannot drift from the repositories it stands in for. Each bound
//! on the rows (nothing accumulates) has its own contract.
//!
//! [`concurrent_refreshes_both_succeed`] and [`concurrent_redemptions_one_succeeds`] need real
//! row locks and run on PostgreSQL only.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::Url;
use jt_app::ports::mcp_oauth::{
    ClientDocumentError, ClientDocuments, MAX_LIVE_ACCESS, MAX_LIVE_REFRESH, MAX_RETIRED_REFRESH,
    OAuthCodeId, OAuthCodeRow, OAuthGrantId, OAuthGrantRow, OAuthTokenKind, OAuthTokenRow,
};
use jt_app::usecases::auth::{self, Principal, RegisterInput};
use jt_app::usecases::mcp_oauth::{
    self, AuthorizeQuery, ClientTrust, Decision, MAX_GRACE_USES, OAuthServer, TokenError,
    TokenForm, TokenOut,
};
use jt_app::usecases::{Deps, api_keys, hash_token, team};
use jt_ledger::Actor;
use jt_tenancy::{Permission, WorkspaceId, WorkspaceStatus};
use time::{Duration, OffsetDateTime};

use crate::fakes::{FIXED_NOW, FixedClock, TEST_PUBLIC_BASE_URL, deps};

/// Claude's web client, its document verbatim.
const CLIENT: &str = "https://claude.ai/oauth/mcp-oauth-client-metadata";
const DOCUMENT: &str = r#"{"client_id":"https://claude.ai/oauth/mcp-oauth-client-metadata","client_name":"Claude","client_uri":"https://claude.ai","redirect_uris":["https://claude.ai/api/mcp/auth_callback"],"grant_types":["authorization_code","refresh_token","urn:ietf:params:oauth:grant-type:jwt-bearer"],"response_types":["code"],"token_endpoint_auth_method":"none"}"#;
const REDIRECT: &str = "https://claude.ai/api/mcp/auth_callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

/// Claude's document at [`CLIENT`], nothing anywhere else.
struct ClaudeDocument;

#[async_trait]
impl ClientDocuments for ClaudeDocument {
    async fn fetch(&self, url: &Url, _known: bool) -> Result<Vec<u8>, ClientDocumentError> {
        if url.as_str() != CLIENT {
            return Err(ClientDocumentError::NotTrusted);
        }
        Ok(DOCUMENT.as_bytes().to_vec())
    }
}

/// The server of [`TEST_PUBLIC_BASE_URL`], trusting Claude's web client by its exact id.
pub fn server() -> OAuthServer {
    OAuthServer::new(
        &Url::parse(TEST_PUBLIC_BASE_URL).unwrap(),
        ClientTrust::Ids(vec![CLIENT.into()]),
        Arc::new(ClaudeDocument),
    )
}

/// `d` with its clock at `at`.
fn at(d: &Deps, at: OffsetDateTime) -> Deps {
    Deps {
        clock: Arc::new(FixedClock(at)),
        ..d.clone()
    }
}

fn query_value(url: &Url, name: &str) -> String {
    url.query_pairs()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| panic!("{name} in {url}"))
}

fn refused(err: TokenError) -> &'static str {
    match err {
        TokenError::Refused { error, .. } => error,
        other => panic!("not a refusal: {other:?}"),
    }
}

/// An owner, signed in, of an active workspace over `uow`, with the fake ports.
pub struct World {
    pub d: Deps,
    pub uow: Arc<dyn UnitOfWork>,
    pub ws: WorkspaceId,
    pub owner: Principal,
}

impl World {
    pub async fn new(uow: Arc<dyn UnitOfWork>, email: &str) -> World {
        let d = deps(uow.clone());
        let registered = auth::register(
            &d,
            RegisterInput {
                email: email.into(),
                password: "correct horse battery".into(),
                display_name: "Owner".into(),
                workspace_name: "Acme".into(),
            },
        )
        .await
        .unwrap();
        let ws = registered.me.current_workspace.unwrap();
        let mut platform = uow.platform().await.unwrap();
        platform
            .workspace_set_status(
                ws,
                WorkspaceStatus::Active,
                "test",
                &Actor::System {
                    component: "test".into(),
                },
            )
            .await
            .unwrap();
        platform.commit().await.unwrap();
        let owner = auth::resolve_session(&d, &registered.token).await.unwrap();
        World { d, uow, ws, owner }
    }

    /// The code of a consent `principal` gives at the clock of `d` for `resource` (plain if
    /// `None`), granting `permissions` in this world's workspace.
    pub async fn code(
        &self,
        d: &Deps,
        principal: &Principal,
        resource: Option<String>,
        permissions: &[&str],
    ) -> String {
        let server = server();
        let consent = mcp_oauth::begin(
            &server,
            d,
            AuthorizeQuery {
                response_type: Some("code".into()),
                client_id: Some(CLIENT.into()),
                redirect_uri: Some(REDIRECT.into()),
                scope: None,
                state: Some("s".into()),
                code_challenge: Some(CHALLENGE.into()),
                code_challenge_method: Some("S256".into()),
                resource,
            },
            || true,
        )
        .await
        .unwrap();
        let handle = query_value(&Url::parse(&consent).unwrap(), "request");
        let view = mcp_oauth::view(d, principal, &handle).await.unwrap();
        let redirect = mcp_oauth::decide(
            d,
            principal,
            &handle,
            Decision {
                approve: true,
                workspace_id: Some(self.ws),
                permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
                consent_token: view.consent_token,
            },
        )
        .await
        .unwrap();
        // Decided: the request is gone.
        let mut platform = self.uow.platform().await.unwrap();
        assert!(
            platform
                .oauth_request_lock(&hash_token(&handle))
                .await
                .unwrap()
                .is_none()
        );
        drop(platform);
        query_value(&redirect, "code")
    }

    /// Tokens for a fresh consent of the owner, at the clock of `d`.
    pub async fn connect(&self, d: &Deps) -> TokenOut {
        let code = self
            .code(d, &self.owner, None, &["workspace.read", "inbox.work"])
            .await;
        exchange(d, &code).await.unwrap()
    }

    /// The token row behind `plain`, if it is stored.
    pub async fn token_row(&self, plain: &str) -> Option<OAuthTokenRow> {
        let mut platform = self.uow.platform().await.unwrap();
        platform
            .oauth_token_find_by_hash(&hash_token(plain))
            .await
            .unwrap()
    }

    /// The workspace's grants.
    pub async fn grants(&self) -> Vec<OAuthGrantRow> {
        let mut repos = self.uow.tenant(self.ws).await.unwrap();
        repos.mcp_oauth().grants().await.unwrap()
    }
}

/// Exchanges `code` at the clock of `d`.
pub async fn exchange(d: &Deps, code: &str) -> Result<TokenOut, TokenError> {
    mcp_oauth::token(
        &server(),
        d,
        TokenForm {
            grant_type: Some("authorization_code".into()),
            client_id: Some(CLIENT.into()),
            code: Some(code.into()),
            redirect_uri: Some(REDIRECT.into()),
            code_verifier: Some(VERIFIER.into()),
            ..TokenForm::default()
        },
    )
    .await
}

/// Refreshes with `token` at the clock of `d`.
pub async fn refresh(d: &Deps, token: &str) -> Result<TokenOut, TokenError> {
    mcp_oauth::token(
        &server(),
        d,
        TokenForm {
            grant_type: Some("refresh_token".into()),
            client_id: Some(CLIENT.into()),
            refresh_token: Some(token.into()),
            ..TokenForm::default()
        },
    )
    .await
}

async fn works(d: &Deps, access: &str) -> bool {
    mcp_oauth::authenticate_access(&server(), d, access, &server().mcp_resource())
        .await
        .is_ok()
}

/// A grant's whole life: a consent, the code for tokens, the token on the endpoint (at the plain
/// address and its own workspace's, never another's), a refresh, the reuse of a retired refresh
/// token outside the grace revoking everything and deleting its tokens, the key list showing the
/// grant; then the repositories' own refusals.
pub async fn grant_lifecycle(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow.clone(), "owner@example.test").await;
    let d = &w.d;
    let server = server();
    let tokens = w.connect(d).await;
    assert_eq!(tokens.scope, "workspace.read inbox.work");
    let agent =
        mcp_oauth::authenticate_access(&server, d, &tokens.access_token, &server.mcp_resource())
            .await
            .unwrap();
    assert_eq!(agent.workspace_id, w.ws);
    assert_eq!(agent.issued_by, w.owner.user_id);
    assert_eq!(
        agent.permissions,
        BTreeSet::from([Permission::WorkspaceRead, Permission::InboxWork])
    );
    // A grant of the plain address is good at its own workspace's, not at another's.
    let slug = w.owner.memberships[0].workspace_slug.clone();
    assert!(
        mcp_oauth::authenticate_access(
            &server,
            d,
            &tokens.access_token,
            &server.workspace_resource(&slug)
        )
        .await
        .is_ok()
    );
    let other = mcp_oauth::authenticate_access(
        &server,
        d,
        &tokens.access_token,
        &server.workspace_resource("other"),
    )
    .await
    .unwrap_err();
    assert_eq!(other.code, ErrorCode::Unauthenticated);

    let owner = auth::ctx_for(&w.owner, w.ws, FIXED_NOW).unwrap();
    let keys = api_keys::list(d, &owner).await.unwrap();
    let key = keys.iter().find(|k| k.oauth.is_some()).unwrap();
    assert_eq!(key.id, agent.api_key_id);
    let info = key.oauth.as_ref().unwrap();
    assert_eq!(
        (info.client_name.as_str(), info.client_host.as_str()),
        ("Claude", "claude.ai")
    );

    // A refresh, then the retired token again after the grace: everything of the grant goes.
    let renewed = refresh(d, &tokens.refresh_token).await.unwrap();
    assert!(works(d, &renewed.access_token).await);
    let later = at(d, FIXED_NOW + Duration::minutes(5));
    assert_eq!(
        refused(refresh(&later, &tokens.refresh_token).await.unwrap_err()),
        "invalid_grant"
    );
    for plain in [
        &tokens.access_token,
        &renewed.access_token,
        &tokens.refresh_token,
        &renewed.refresh_token,
    ] {
        assert!(w.token_row(plain).await.is_none(), "deleted with its grant");
        assert!(!works(&later, plain).await);
    }
    let grants = w.grants().await;
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].revoke_reason.as_deref(), Some("refresh_reuse"));
    assert!(grants[0].redeemed_at.is_some());

    // The repositories' own refusals.
    let mut repos = uow.tenant(w.ws).await.unwrap();
    let unknown = repos
        .mcp_oauth()
        .code_insert(OAuthCodeRow {
            id: OAuthCodeId::new_v7(),
            workspace_id: w.ws,
            grant_id: OAuthGrantId::new_v7(),
            code_hash: "h-unknown".into(),
            redirect_uri: REDIRECT.into(),
            code_challenge: CHALLENGE.into(),
            resource: server.mcp_resource(),
            created_at: FIXED_NOW,
            expires_at: FIXED_NOW,
            used_at: None,
        })
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
}

/// How many `oauth.refresh_grace` entries the world's workspace has.
async fn grace_entries(w: &World) -> usize {
    let mut repos = w.uow.tenant(w.ws).await.unwrap();
    repos
        .ledger()
        .list(jt_app::ports::LedgerFilter {
            action_prefix: Some("oauth.refresh_grace".into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: 100,
            before_id: None,
        })
        .await
        .unwrap()
        .len()
}

/// A refresh token retired by rotation is honoured again within the grace window, at most
/// [`MAX_GRACE_USES`] times, without retiring the first rotation's pair or revoking anything; a
/// further use inside the window is refused without revoking; after the window, reuse revokes.
pub async fn refresh_grace(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "grace@example.test").await;
    let d = &w.d;
    let first = w.connect(d).await;
    let rotated = refresh(d, &first.refresh_token).await.unwrap();
    let soon = at(d, FIXED_NOW + Duration::seconds(30));
    let mut graced = Vec::new();
    for _ in 0..MAX_GRACE_USES {
        graced.push(refresh(&soon, &first.refresh_token).await.unwrap());
    }
    assert_eq!(grace_entries(&w).await, MAX_GRACE_USES as usize);
    // Every access token works, the first rotation's included.
    assert!(works(&soon, &rotated.access_token).await);
    for pair in &graced {
        assert!(works(&soon, &pair.access_token).await);
    }
    // One more inside the window: refused, nothing revoked.
    assert_eq!(
        refused(refresh(&soon, &first.refresh_token).await.unwrap_err()),
        "invalid_grant"
    );
    assert!(w.grants().await[0].revoked_at.is_none());
    let row = w.token_row(&first.refresh_token).await.unwrap();
    assert_eq!(row.grace_uses, MAX_GRACE_USES);
    assert!(row.rotated_at.is_some());
    // The client goes on with one branch: its rotation supersedes the siblings.
    let on = refresh(&soon, &graced[2].refresh_token).await.unwrap();
    for sibling in [&rotated, &graced[0], &graced[1]] {
        let row = w.token_row(&sibling.refresh_token).await.unwrap();
        assert!(
            row.retired_at.is_some() && row.rotated_at.is_none(),
            "superseded"
        );
    }
    assert!(refresh(&soon, &on.refresh_token).await.is_ok());
    // After the window, a rotated token presented again revokes the grant.
    let late = at(d, FIXED_NOW + Duration::seconds(91));
    assert_eq!(
        refused(refresh(&late, &first.refresh_token).await.unwrap_err()),
        "invalid_grant"
    );
    let grant = &w.grants().await[0];
    assert_eq!(grant.revoke_reason.as_deref(), Some("refresh_reuse"));
}

/// A client that loses refresh responses and retries keeps its connection over many rotations.
pub async fn lost_responses_are_survived_over_many_rotations(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "lost@example.test").await;
    let d = &w.d;
    let mut current = w.connect(d).await.refresh_token;
    for _ in 0..5 {
        // The answer is lost; the client retries with the same token, and goes on with that.
        let _lost = refresh(d, &current).await.unwrap();
        let retried = refresh(d, &current).await.unwrap();
        current = retried.refresh_token;
    }
    assert!(w.grants().await[0].revoked_at.is_none());
    assert!(refresh(d, &current).await.is_ok());
}

/// Two holders of one connection each go on with their own branch: the second branch's token is
/// superseded by the first's rotation, and presenting it revokes the grant.
pub async fn two_branches_in_use_revoke_the_grant(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "branches@example.test").await;
    let d = &w.d;
    let first = w.connect(d).await;
    let one = refresh(d, &first.refresh_token).await.unwrap();
    let two = refresh(d, &first.refresh_token).await.unwrap();
    assert!(refresh(d, &one.refresh_token).await.is_ok());
    assert_eq!(
        refused(refresh(d, &two.refresh_token).await.unwrap_err()),
        "invalid_grant"
    );
    assert_eq!(
        w.grants().await[0].revoke_reason.as_deref(),
        Some("refresh_reuse")
    );
}

/// Issuing tokens keeps a grant's rows bounded: at most [`MAX_LIVE_ACCESS`] live access tokens,
/// [`MAX_LIVE_REFRESH`] live and [`MAX_RETIRED_REFRESH`] retired refresh tokens, expired access
/// tokens gone, and retired refresh tokens gone a day after.
pub async fn tokens_stay_bounded(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "bounded@example.test").await;
    let d = &w.d;
    let first = w.connect(d).await;
    let mut issued = vec![first.clone()];
    // Many refreshes in a row, each with the newest token.
    for _ in 0..25 {
        let next = refresh(d, &issued.last().unwrap().refresh_token)
            .await
            .unwrap();
        issued.push(next);
    }
    let (mut access, mut live, mut retired) = (0, 0, 0);
    for pair in &issued {
        if w.token_row(&pair.access_token).await.is_some() {
            access += 1;
        }
        match w.token_row(&pair.refresh_token).await {
            Some(row) if row.retired_at.is_none() => live += 1,
            Some(_) => retired += 1,
            None => {}
        }
    }
    assert_eq!(access, MAX_LIVE_ACCESS);
    assert_eq!(live, 1);
    assert_eq!(retired, MAX_RETIRED_REFRESH);
    // Graced refreshes make more live refresh tokens: never more than the bound.
    let a = refresh(d, &issued[24].refresh_token).await.unwrap();
    let mut extra = vec![a];
    let mut source = issued[25].refresh_token.clone();
    for _ in 0..6 {
        let next = refresh(d, &source).await.unwrap();
        // Honour the just-rotated token again: a second live branch each time.
        let branch = refresh(d, &source).await.unwrap();
        source = next.refresh_token.clone();
        extra.push(next);
        extra.push(branch);
    }
    let mut live = 0;
    for pair in &extra {
        if w.token_row(&pair.refresh_token)
            .await
            .is_some_and(|r| r.retired_at.is_none())
        {
            live += 1;
        }
    }
    assert!(live <= MAX_LIVE_REFRESH, "{live}");
    // A day and an hour on, an issue deletes the expired access tokens and the old retired
    // refresh tokens.
    let later = at(d, FIXED_NOW + Duration::hours(25));
    let next = refresh(&later, &source).await.unwrap();
    for pair in issued.iter().chain(&extra) {
        assert!(w.token_row(&pair.access_token).await.is_none());
        assert!(
            w.token_row(&pair.refresh_token)
                .await
                .is_none_or(|r| r.retired_at.is_none_or(|t| t > FIXED_NOW)),
            "a refresh token retired a day ago stays"
        );
    }
    assert!(w.token_row(&next.access_token).await.is_some());
    assert_eq!(
        w.token_row(&next.access_token).await.unwrap().kind,
        OAuthTokenKind::Access
    );
}

/// Approving a consent deletes the workspace's codes that expired more than a day ago, and the
/// grants that never redeemed their code (with their hidden keys); a redeemed grant stays.
pub async fn approval_sweeps_old_codes_and_abandoned_grants(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "sweep@example.test").await;
    let d = &w.d;
    let redeemed = w.connect(d).await;
    let abandoned = w.code(d, &w.owner, None, &["workspace.read"]).await;
    assert_eq!(w.grants().await.len(), 2);
    let owner = auth::ctx_for(&w.owner, w.ws, FIXED_NOW).unwrap();
    assert_eq!(api_keys::list(d, &owner).await.unwrap().len(), 2);
    let later = at(d, FIXED_NOW + Duration::days(2));
    let principal = auth::resolve_session(
        &later,
        &auth::login(
            &later,
            auth::LoginInput {
                email: "sweep@example.test".into(),
                password: "correct horse battery".into(),
                code: None,
            },
        )
        .await
        .unwrap()
        .token,
    )
    .await
    .unwrap();
    let _ = w.code(&later, &principal, None, &["workspace.read"]).await;
    // The redeemed grant's tokens survived the sweep: its refresh token still renews it.
    assert!(w.token_row(&redeemed.refresh_token).await.is_some());
    let grants = w.grants().await;
    assert_eq!(grants.len(), 2, "the abandoned grant went, a new one came");
    assert!(
        grants
            .iter()
            .all(|g| g.redeemed_at.is_some() || g.approved_at > FIXED_NOW)
    );
    let keys = api_keys::list(&later, &owner).await.unwrap();
    assert_eq!(keys.len(), 2, "its hidden key went too");
    // The abandoned code is gone; the redeemed grant's tokens stand.
    assert_eq!(
        refused(exchange(&later, &abandoned).await.unwrap_err()),
        "invalid_grant"
    );
    assert!(refresh(&later, &redeemed.refresh_token).await.is_ok());
}

/// Revoking a grant from the key list, or removing the person who approved it, deletes its codes
/// and tokens and writes `oauth.revoke`.
pub async fn revocation_deletes_codes_and_tokens(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow.clone(), "revoke@example.test").await;
    let d = &w.d;
    let tokens = w.connect(d).await;
    let owner = auth::ctx_for(&w.owner, w.ws, FIXED_NOW).unwrap();
    let key = mcp_oauth::authenticate_access(
        &server(),
        d,
        &tokens.access_token,
        &server().mcp_resource(),
    )
    .await
    .unwrap()
    .api_key_id;
    api_keys::revoke(d, &owner, key).await.unwrap();
    assert!(w.token_row(&tokens.access_token).await.is_none());
    assert!(w.token_row(&tokens.refresh_token).await.is_none());
    assert_eq!(
        w.grants().await[0].revoke_reason.as_deref(),
        Some("revoked")
    );

    // A member who approved a connection leaves: the connection goes in the same transaction.
    let invite = team::invite(
        d,
        &owner,
        team::InviteInput {
            email: "member@example.test".into(),
            role_key: "manager".into(),
        },
    )
    .await
    .unwrap();
    let joined = team::accept_invite(
        d,
        team::AcceptInput {
            token: invite.invite_token,
            password: Some("correct horse battery".into()),
            display_name: Some("Member".into()),
            principal: None,
        },
    )
    .await
    .unwrap();
    let member = auth::resolve_session(d, &joined.session.unwrap().token)
        .await
        .unwrap();
    let code = w.code(d, &member, None, &["workspace.read"]).await;
    let theirs = exchange(d, &code).await.unwrap();
    team::remove(d, &owner, joined.membership_id).await.unwrap();
    assert!(w.token_row(&theirs.access_token).await.is_none());
    assert!(w.token_row(&theirs.refresh_token).await.is_none());
    let grants = w.grants().await;
    assert!(grants.iter().all(|g| g.revoked_at.is_some()));
    let mut repos = uow.tenant(w.ws).await.unwrap();
    let revokes = repos
        .ledger()
        .list(jt_app::ports::LedgerFilter {
            action_prefix: Some("oauth.revoke".into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: 10,
            before_id: None,
        })
        .await
        .unwrap();
    assert_eq!(revokes.len(), 2);
}

/// Two refreshes of one token at once (PostgreSQL's row locks): both succeed, one of them by the
/// grace (exactly one `oauth.refresh_grace`), the grant stays; going on with one branch works and
/// supersedes the other.
pub async fn concurrent_refreshes_both_succeed(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "race@example.test").await;
    let d = w.d.clone();
    let first = w.connect(&d).await;
    let (a, b) = tokio::join!(
        refresh(&d, &first.refresh_token),
        refresh(&d, &first.refresh_token)
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert!(w.grants().await[0].revoked_at.is_none());
    assert_eq!(grace_entries(&w).await, 1);
    assert_eq!(
        w.token_row(&first.refresh_token).await.unwrap().grace_uses,
        1
    );
    for pair in [&a, &b] {
        assert!(works(&d, &pair.access_token).await);
    }
    assert!(refresh(&d, &a.refresh_token).await.is_ok());
    assert!(w.grants().await[0].revoked_at.is_none());
}

/// With two grace uses spent, two more at once (PostgreSQL's row locks): exactly one is honoured,
/// the other refused without revoking.
pub async fn concurrent_last_grace_uses_one_succeeds(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "grace-race@example.test").await;
    let d = w.d.clone();
    let first = w.connect(&d).await;
    refresh(&d, &first.refresh_token).await.unwrap();
    for _ in 0..(MAX_GRACE_USES - 1) {
        refresh(&d, &first.refresh_token).await.unwrap();
    }
    let (a, b) = tokio::join!(
        refresh(&d, &first.refresh_token),
        refresh(&d, &first.refresh_token)
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert!(w.grants().await[0].revoked_at.is_none());
    assert_eq!(
        w.token_row(&first.refresh_token).await.unwrap().grace_uses,
        MAX_GRACE_USES
    );
}

/// Ten decisions on one request at once (PostgreSQL, a pool of ten connections): exactly one
/// grant, the others refused (the consent token consumed, or the request already gone), and
/// nothing waits for a connection it cannot get.
pub async fn concurrent_decisions_make_one_grant(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "decide@example.test").await;
    let d = w.d.clone();
    let consent = mcp_oauth::begin(
        &server(),
        &d,
        AuthorizeQuery {
            response_type: Some("code".into()),
            client_id: Some(CLIENT.into()),
            redirect_uri: Some(REDIRECT.into()),
            scope: None,
            state: None,
            code_challenge: Some(CHALLENGE.into()),
            code_challenge_method: Some("S256".into()),
            resource: None,
        },
        || true,
    )
    .await
    .unwrap();
    let handle = query_value(&Url::parse(&consent).unwrap(), "request");
    let view = mcp_oauth::view(&d, &w.owner, &handle).await.unwrap();
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (d, owner, handle, token, ws) = (
            d.clone(),
            w.owner.clone(),
            handle.clone(),
            view.consent_token.clone(),
            w.ws,
        );
        set.spawn(async move {
            mcp_oauth::decide(
                &d,
                &owner,
                &handle,
                Decision {
                    approve: true,
                    workspace_id: Some(ws),
                    permissions: vec!["workspace.read".into()],
                    consent_token: token,
                },
            )
            .await
        });
    }
    let outcomes = tokio::time::timeout(std::time::Duration::from_secs(20), set.join_all())
        .await
        .expect("no decision may wait for a connection");
    assert_eq!(outcomes.iter().filter(|o| o.is_ok()).count(), 1);
    assert!(
        outcomes
            .iter()
            .filter_map(|o| o.as_ref().err())
            // The token was consumed (`FORBIDDEN`), or the request already gone (`NOT_FOUND`).
            .all(|e| matches!(e.code, ErrorCode::Forbidden | ErrorCode::NotFound))
    );
    assert_eq!(w.grants().await.len(), 1);
}

/// Two redemptions of one code at once (PostgreSQL's row locks): exactly one succeeds; the other
/// is a reuse.
pub async fn concurrent_redemptions_one_succeeds(uow: Arc<dyn UnitOfWork>) {
    let w = World::new(uow, "code-race@example.test").await;
    let d = w.d.clone();
    let code = w.code(&d, &w.owner, None, &["workspace.read"]).await;
    let (a, b) = tokio::join!(exchange(&d, &code), exchange(&d, &code));
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
}

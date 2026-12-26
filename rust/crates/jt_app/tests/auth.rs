//! Authentication use cases over the in-memory fakes: registration, login, sessions, switching
//! workspace and the request context of a signed-in user.

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::{LedgerFilter, UnitOfWork, UserRow};
use jt_app::usecases::auth::{self, LoginInput, RegisterInput};
use jt_app::usecases::{Deps, hash_token};
use jt_ledger::Actor;
use jt_tenancy::{
    Email, MembershipId, MembershipStatus, Permission, SystemRole, UserId, WorkspaceId,
    WorkspaceStatus,
};
use jt_testkit::fakes::{FIXED_NOW, FixedClock, FixedTokenGen, InMemoryUow, deps};
use serde_json::json;
use time::{Duration, OffsetDateTime};

/// The instant the clock of `fakes::deps` reads.
const T0: OffsetDateTime = FIXED_NOW;
const PASSWORD: &str = "correct horse battery";

/// The fakes behind one `Deps`, with the clock at `T0`.
struct World {
    uow: InMemoryUow,
    deps: Deps,
}

impl World {
    /// A world whose token generator hands out `tokens` in order.
    fn new(tokens: &[&str]) -> World {
        let uow = InMemoryUow::new();
        let deps = Deps {
            tokens: Arc::new(FixedTokenGen::new(tokens.iter().copied())),
            ..deps(Arc::new(uow.clone()))
        };
        World { uow, deps }
    }

    /// The same world with its clock at `now`.
    fn at(&self, now: OffsetDateTime) -> Deps {
        Deps {
            clock: Arc::new(FixedClock(now)),
            ..self.deps.clone()
        }
    }
}

fn input(email: &str, workspace_name: &str) -> RegisterInput {
    RegisterInput {
        email: email.into(),
        password: PASSWORD.into(),
        display_name: "Owner".into(),
        workspace_name: workspace_name.into(),
    }
}

fn login(email: &str, password: &str) -> LoginInput {
    LoginInput {
        email: email.into(),
        password: password.into(),
        code: None,
    }
}

fn err<T: Debug>(r: Result<T, AppError>) -> AppError {
    r.expect_err("expected an error")
}

#[tokio::test]
async fn register_creates_workspace_owner_roles_and_session() {
    let w = World::new(&["Ab1-", "session-1"]);
    let out = auth::register(
        &w.deps,
        RegisterInput {
            display_name: "  Ayşe Owner ".into(),
            ..input("owner@example.com", "  Çiçek Bahçesi  ")
        },
    )
    .await
    .unwrap();

    let s = w.uow.snapshot();
    assert_eq!(s.users.len(), 1);
    let user = &s.users[0];
    assert_eq!(user.email.as_str(), "owner@example.com");
    assert_eq!(user.display_name, "Ayşe Owner");
    assert_eq!(user.password_hash, format!("plain:{PASSWORD}"));
    assert_eq!(user.created_at, T0);

    assert_eq!(s.workspaces.len(), 1);
    let ws = &s.workspaces[0];
    assert_eq!(ws.name, "Çiçek Bahçesi");
    assert_eq!(ws.slug, "cicek-bahcesi-ab10");
    assert_eq!(ws.status, WorkspaceStatus::PendingPayment);
    assert_eq!(ws.created_at, T0);

    let roles: Vec<(&str, &str, BTreeSet<Permission>, bool)> = s
        .roles
        .iter()
        .filter(|r| r.workspace_id == ws.id)
        .map(|r| {
            (
                r.role.key.as_str(),
                r.role.name.as_str(),
                r.role.permissions.clone(),
                r.role.is_system,
            )
        })
        .collect();
    assert_eq!(
        roles,
        vec![
            ("owner", "Sahip", SystemRole::Owner.permissions(), true),
            (
                "manager",
                "Yönetici",
                SystemRole::Manager.permissions(),
                true
            ),
            ("rep", "Temsilci", SystemRole::Rep.permissions(), true),
        ]
    );
    let owner_role = s.roles.iter().find(|r| r.role.key == "owner").unwrap();

    assert_eq!(s.memberships.len(), 1);
    let m = &s.memberships[0];
    assert_eq!(m.workspace_id, ws.id);
    assert_eq!(m.user_id, Some(user.id));
    assert_eq!(m.role_id, owner_role.role.id);
    assert_eq!(m.status, MembershipStatus::Active);
    assert_eq!(m.created_at, T0);

    assert_eq!(s.sessions.len(), 1);
    let session = &s.sessions[0];
    assert_eq!(session.user_id, user.id);
    assert_eq!(session.token_hash, hash_token("session-1"));
    assert_ne!(
        session.token_hash, "session-1",
        "only the token's hash is stored"
    );
    assert_eq!(session.current_workspace_id, Some(ws.id));
    assert_eq!(session.created_at, T0);
    assert_eq!(session.expires_at, T0 + Duration::days(30));
    assert_eq!(session.revoked_at, None);

    assert_eq!(out.token, "session-1");
    assert_eq!(out.expires_at, T0 + Duration::days(30));
    assert_eq!(out.me.user_id, user.id);
    assert_eq!(out.me.email, user.email);
    assert_eq!(out.me.display_name, "Ayşe Owner");
    assert_eq!(out.me.current_workspace, Some(ws.id));
    assert_eq!(out.me.memberships.len(), 1);
    let view = &out.me.memberships[0];
    assert_eq!(view.workspace_id, ws.id);
    assert_eq!(view.workspace_slug, ws.slug);
    assert_eq!(view.workspace_status, WorkspaceStatus::PendingPayment);
    assert_eq!(view.role_key, "owner");
    assert_eq!(view.permissions, SystemRole::Owner.permissions());

    let principal = auth::resolve_session(&w.deps, &out.token).await.unwrap();
    assert_eq!(principal.session_id, session.id);
    assert_eq!(auth::me(&w.deps, &principal), out.me);
}

#[tokio::test]
async fn register_normalises_email_and_rejects_duplicate_with_conflict() {
    let w = World::new(&["aaaa", "s1", "bbbb", "s2"]);
    let out = auth::register(&w.deps, input("  Owner@Example.COM ", "Acme"))
        .await
        .unwrap();
    assert_eq!(out.me.email.as_str(), "owner@example.com");
    assert_eq!(
        w.uow.snapshot().users[0].email.as_str(),
        "owner@example.com"
    );

    let dup = err(auth::register(&w.deps, input("OWNER@example.com", "Other")).await);
    assert_eq!(dup.code, ErrorCode::Conflict);

    let s = w.uow.snapshot();
    assert_eq!(
        (
            s.users.len(),
            s.workspaces.len(),
            s.roles.len(),
            s.memberships.len(),
            s.sessions.len(),
            s.ledger.len()
        ),
        (1, 1, 3, 1, 1, 1),
        "the refused registration wrote nothing"
    );
}

#[tokio::test]
async fn register_rejects_short_password_with_validation() {
    let w = World::new(&["aaaa", "s1"]);
    for short in ["", "123456789", "şşşşşşşşş"] {
        let e = err(auth::register(
            &w.deps,
            RegisterInput {
                password: short.into(),
                ..input("owner@example.com", "Acme")
            },
        )
        .await);
        assert_eq!(e.code, ErrorCode::Validation, "{short:?}");
        assert_eq!(e.details, json!({ "field": "password" }));
    }
    assert!(w.uow.snapshot().users.is_empty());

    // Ten characters are enough, counted as characters rather than bytes.
    auth::register(
        &w.deps,
        RegisterInput {
            password: "şifreşifre".into(),
            ..input("owner@example.com", "Acme")
        },
    )
    .await
    .unwrap();
    assert_eq!(w.uow.snapshot().users.len(), 1);
}

#[tokio::test]
async fn register_validates_email_and_names() {
    let w = World::new(&[]);
    let cases = [
        (input("not-an-email", "Acme"), "email"),
        (input("   ", "Acme"), "email"),
        (
            RegisterInput {
                display_name: " \t ".into(),
                ..input("owner@example.com", "Acme")
            },
            "display_name",
        ),
        (input("owner@example.com", "   "), "workspace_name"),
    ];
    for (bad, field) in cases {
        let e = err(auth::register(&w.deps, bad).await);
        assert_eq!(e.code, ErrorCode::Validation, "{field}");
        assert_eq!(e.details, json!({ "field": field }));
    }
    assert!(w.uow.snapshot().users.is_empty());
}

#[tokio::test]
async fn register_retries_a_taken_workspace_slug() {
    let w = World::new(&["abcd", "s1", "abcd", "wxyz", "s2"]);
    auth::register(&w.deps, input("a@example.com", "Acme"))
        .await
        .unwrap();
    let second = auth::register(&w.deps, input("b@example.com", "Acme"))
        .await
        .unwrap();
    assert_eq!(second.me.memberships[0].workspace_slug, "acme-wxyz");

    let s = w.uow.snapshot();
    let slugs: Vec<&str> = s.workspaces.iter().map(|w| w.slug.as_str()).collect();
    assert_eq!(slugs, ["acme-abcd", "acme-wxyz"]);
    assert_eq!(
        (s.users.len(), s.sessions.len(), s.ledger.len()),
        (2, 2, 2),
        "the clashing attempt left nothing behind"
    );
}

#[tokio::test]
async fn login_accepts_any_case_email_and_rejects_wrong_password_with_identical_message() {
    let w = World::new(&["aaaa", "s1", "s2", "s3"]);
    let registered = auth::register(&w.deps, input("owner@example.com", "Acme"))
        .await
        .unwrap();
    let ws = registered.me.current_workspace.unwrap();

    let out = auth::login(
        &w.at(T0 + Duration::hours(1)),
        login("  OWNER@Example.com ", PASSWORD),
    )
    .await
    .unwrap();
    assert_eq!(out.token, "s2");
    assert_eq!(out.expires_at, T0 + Duration::hours(1) + Duration::days(30));
    assert_eq!(out.me, registered.me, "same user, same current workspace");
    let principal = auth::resolve_session(&w.deps, "s2").await.unwrap();
    assert_eq!(principal.current_workspace, Some(ws));

    let wrong = err(auth::login(&w.deps, login("owner@example.com", "wrong password!")).await);
    let unknown = err(auth::login(&w.deps, login("nobody@example.com", PASSWORD)).await);
    let malformed = err(auth::login(&w.deps, login("not-an-email", PASSWORD)).await);
    for e in [&wrong, &unknown, &malformed] {
        assert_eq!(e.code, ErrorCode::Unauthenticated);
        assert_eq!(e.message, wrong.message);
        assert_eq!(e.details, wrong.details);
    }
    assert_eq!(wrong.message, "invalid credentials");
    assert_eq!(
        w.uow.snapshot().sessions.len(),
        2,
        "failed logins open no session"
    );

    // A user without any membership logs in with no current workspace.
    let mut u = w.uow.user().await.unwrap();
    u.users()
        .insert(UserRow {
            id: UserId::new_v7(),
            email: Email::parse("loner@example.com").unwrap(),
            password_hash: format!("plain:{PASSWORD}"),
            display_name: "Loner".into(),
            created_at: T0,
        })
        .await
        .unwrap();
    u.commit().await.unwrap();
    let loner = auth::login(&w.deps, login("loner@example.com", PASSWORD))
        .await
        .unwrap();
    assert_eq!(loner.me.current_workspace, None);
    assert!(loner.me.memberships.is_empty());
}

#[tokio::test]
async fn resolve_session_rejects_expired_and_revoked() {
    let w = World::new(&["aaaa", "s1", "s2"]);
    auth::register(&w.deps, input("owner@example.com", "Acme"))
        .await
        .unwrap();
    let expires = T0 + Duration::days(30);

    assert!(
        auth::resolve_session(&w.at(expires - Duration::seconds(1)), "s1")
            .await
            .is_ok()
    );
    let expired = err(auth::resolve_session(&w.at(expires), "s1").await);
    assert_eq!(expired.code, ErrorCode::Unauthenticated);
    let unknown = err(auth::resolve_session(&w.deps, "no-such-token").await);
    assert_eq!(unknown.code, ErrorCode::Unauthenticated);

    auth::login(&w.deps, login("owner@example.com", PASSWORD))
        .await
        .unwrap();
    let logout_at = T0 + Duration::hours(1);
    auth::logout(&w.at(logout_at), "s1").await.unwrap();
    let revoked = err(auth::resolve_session(&w.deps, "s1").await);
    assert_eq!(revoked.code, ErrorCode::Unauthenticated);
    assert_eq!(revoked.message, expired.message);
    assert!(
        auth::resolve_session(&w.deps, "s2").await.is_ok(),
        "only the logged-out session is revoked"
    );

    // Logging out again, or with an unknown token, succeeds and changes nothing.
    auth::logout(&w.at(logout_at + Duration::hours(1)), "s1")
        .await
        .unwrap();
    auth::logout(&w.deps, "no-such-token").await.unwrap();
    let s = w.uow.snapshot();
    let first = s
        .sessions
        .iter()
        .find(|x| x.token_hash == hash_token("s1"))
        .unwrap();
    assert_eq!(first.revoked_at, Some(logout_at));
    assert_eq!(
        s.sessions.iter().filter(|x| x.revoked_at.is_some()).count(),
        1
    );
}

#[tokio::test]
async fn switch_workspace_requires_active_membership() {
    let w = World::new(&["aaaa", "a1", "bbbb", "b1", "cccc", "c1", "a2"]);
    let a = auth::register(&w.deps, input("owner@a.example", "Alpha"))
        .await
        .unwrap();
    let b = auth::register(&w.deps, input("owner@b.example", "Beta"))
        .await
        .unwrap();
    let c = auth::register(&w.deps, input("owner@c.example", "Gamma"))
        .await
        .unwrap();
    let (ws_a, ws_b, ws_c) = (
        a.me.current_workspace.unwrap(),
        b.me.current_workspace.unwrap(),
        c.me.current_workspace.unwrap(),
    );

    // Alpha's owner joins Beta as a rep, after creating Alpha.
    let rep = {
        let mut t = w.uow.tenant(ws_b).await.unwrap();
        t.roles().find_by_key("rep").await.unwrap().unwrap()
    };
    let joined = MembershipId::new_v7();
    let mut u = w.uow.user().await.unwrap();
    u.memberships_insert_active(
        joined,
        ws_b,
        a.me.user_id,
        rep.id,
        T0 + Duration::minutes(5),
    )
    .await
    .unwrap();
    u.commit().await.unwrap();

    let principal = auth::resolve_session(&w.deps, "a1").await.unwrap();
    assert_eq!(principal.current_workspace, Some(ws_a));
    let member_of: Vec<WorkspaceId> = principal
        .memberships
        .iter()
        .map(|m| m.workspace_id)
        .collect();
    assert_eq!(member_of, [ws_a, ws_b]);

    auth::switch_workspace(&w.deps, &principal, ws_b)
        .await
        .unwrap();
    let principal = auth::resolve_session(&w.deps, "a1").await.unwrap();
    assert_eq!(principal.current_workspace, Some(ws_b));
    assert_eq!(auth::me(&w.deps, &principal).current_workspace, Some(ws_b));

    for stranger in [ws_c, WorkspaceId::new_v7()] {
        let e = err(auth::switch_workspace(&w.deps, &principal, stranger).await);
        assert_eq!(e.code, ErrorCode::Forbidden);
    }
    let unchanged = auth::resolve_session(&w.deps, "a1").await.unwrap();
    assert_eq!(unchanged.current_workspace, Some(ws_b));

    // A new login starts in the oldest active membership.
    let fresh = auth::login(&w.deps, login("owner@a.example", PASSWORD))
        .await
        .unwrap();
    assert_eq!(fresh.me.current_workspace, Some(ws_a));

    // Once removed from Beta, switching there is refused even with a principal that still
    // lists it, and the session that points there resolves without a current workspace.
    let mut t = w.uow.tenant(ws_b).await.unwrap();
    t.memberships().remove(joined).await.unwrap();
    t.commit().await.unwrap();
    let e = err(auth::switch_workspace(&w.deps, &principal, ws_b).await);
    assert_eq!(e.code, ErrorCode::Forbidden);
    let after = auth::resolve_session(&w.deps, "a1").await.unwrap();
    assert_eq!(after.current_workspace, None);
    assert_eq!(after.memberships.len(), 1);
}

#[tokio::test]
async fn register_writes_ledger_entry_auth_register() {
    let w = World::new(&["aaaa", "s1"]);
    let out = auth::register(&w.deps, input("Owner@Example.com", "Acme"))
        .await
        .unwrap();
    let ws = out.me.current_workspace.unwrap();

    let s = w.uow.snapshot();
    assert_eq!(s.ledger.len(), 1);
    let entry = &s.ledger[0].entry;
    assert_eq!(entry.workspace_id, ws);
    assert_eq!(entry.action.as_str(), "auth.register");
    assert_eq!(
        entry.actor,
        Actor::Human {
            user_id: out.me.user_id
        }
    );
    assert_eq!(entry.at, T0);
    assert_eq!(
        entry.payload,
        json!({ "email": "owner@example.com", "workspace_id": ws.to_string() })
    );
    assert!(!entry.payload.to_string().contains(PASSWORD));

    let mut t = w.uow.tenant(ws).await.unwrap();
    let listed = t
        .ledger()
        .list(LedgerFilter {
            action_prefix: Some("auth.".into()),
            actor_kind: Some("human".into()),
            agent_connection_id: None,
            limit: 10,
            before_id: None,
        })
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
}

#[tokio::test]
async fn ctx_for_builds_the_member_context_and_refuses_strangers() {
    let w = World::new(&["aaaa", "a1", "bbbb", "b1"]);
    let a = auth::register(&w.deps, input("owner@a.example", "Alpha"))
        .await
        .unwrap();
    let b = auth::register(&w.deps, input("owner@b.example", "Beta"))
        .await
        .unwrap();
    let (ws_a, ws_b) = (
        a.me.current_workspace.unwrap(),
        b.me.current_workspace.unwrap(),
    );
    let principal = auth::resolve_session(&w.deps, "a1").await.unwrap();
    let now = T0 + Duration::hours(2);

    assert_eq!(
        auth::ctx_for(&principal, ws_a, now).unwrap(),
        Ctx {
            workspace_id: ws_a,
            actor: Actor::Human {
                user_id: a.me.user_id
            },
            permissions: SystemRole::Owner.permissions(),
            role_key: Some("owner".into()),
            now,
            agent_connection_id: None,
        }
    );
    let e = auth::ctx_for(&principal, ws_b, now).unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
}

// ---------------------------------------------------------------------------------------------
// Password recovery
// ---------------------------------------------------------------------------------------------

mod password_reset {
    use super::*;
    use jt_app::ports::connectors::{ACCOUNT_MAIL_SCOPE, AccountMailbox, SendReceipt};
    use jt_app::usecases::auth::{
        ForgotPasswordInput, RESET_LIFETIME, RESET_PER_USER, ResetPasswordInput,
    };
    use jt_connector::{MailTls, Provider};
    use jt_testkit::fakes::{
        ConnectorCall, FakeAppConfig, HostCall, RecordingTenantHosts, ScriptedConnector,
        ScriptedRegistry,
    };

    const NEW_PASSWORD: &str = "a brand new password";

    fn mailbox() -> AccountMailbox {
        AccountMailbox {
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            tls: MailTls::Implicit,
            username: "noreply@jeeta.example".into(),
            password: "app-password".into(),
            from_address: "noreply@jeeta.example".into(),
            from_name: "Jeeta".into(),
        }
    }

    struct Mailed {
        w: World,
        mail: Arc<ScriptedConnector>,
        hosts: RecordingTenantHosts,
    }

    /// A world with the account mailbox configured, and an owner registered before it was (so
    /// their email needs no verification, as for every account older than verification).
    async fn mailed(tokens: &[&str]) -> Mailed {
        let mut w = World::new(tokens);
        auth::register(&w.deps, input("owner@example.com", "Acme"))
            .await
            .unwrap();
        let mail = Arc::new(ScriptedConnector::new(Provider::Mail));
        let hosts = RecordingTenantHosts::new();
        w.deps.apps = Arc::new(FakeAppConfig {
            account_mailbox: Some(mailbox()),
            ..FakeAppConfig::default()
        });
        w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(Arc::clone(&mail)));
        w.deps.hosts = Arc::new(hosts.clone());
        Mailed { w, mail, hosts }
    }

    fn forgot(email: &str) -> ForgotPasswordInput {
        ForgotPasswordInput {
            email: email.into(),
            lang: None,
        }
    }

    fn sent(
        mail: &ScriptedConnector,
    ) -> Vec<(WorkspaceId, jt_app::ports::connectors::MailMessage)> {
        mail.calls()
            .into_iter()
            .filter_map(|c| match c {
                ConnectorCall::SendMail {
                    workspace_id,
                    message,
                    ..
                } => Some((workspace_id, message)),
                _ => None,
            })
            .collect()
    }

    /// Waits (briefly) for the mail task to send `n` mails.
    async fn wait_for(mail: &ScriptedConnector, n: usize) {
        for _ in 0..200 {
            if sent(mail).len() >= n {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("expected {n} mails, got {}", sent(mail).len());
    }

    fn receipt() -> Result<SendReceipt, jt_connector::ConnectorError> {
        Ok(SendReceipt {
            provider_id: "smtp-1".into(),
            cost_minor: None,
        })
    }

    #[tokio::test]
    async fn a_reset_link_is_mailed_and_sets_a_new_password_once() {
        let m = mailed(&["Ab1-", "session-1", "reset-token-1"]).await;
        m.mail.push_mail(receipt());
        auth::request_password_reset(&m.w.deps, forgot("  Owner@Example.com "))
            .await
            .unwrap();
        wait_for(&m.mail, 1).await;

        let mails = sent(&m.mail);
        let (scope, message) = &mails[0];
        assert_eq!(*scope, ACCOUNT_MAIL_SCOPE);
        assert_eq!(message.to, "owner@example.com");
        assert_eq!(message.subject, "Jeeta parola sıfırlama");
        assert!(
            message.text.contains("/reset-password?token=reset-token-1"),
            "{}",
            message.text
        );
        assert!(message.auto_submitted);
        assert_eq!(message.from_name.as_deref(), Some("Jeeta"));
        assert_eq!(
            m.hosts.calls(),
            [HostCall::Allow(
                ACCOUNT_MAIL_SCOPE,
                "smtp.example.com:465".into()
            )]
        );

        let s = m.w.uow.snapshot();
        assert_eq!(s.password_resets.len(), 1);
        let row = &s.password_resets[0];
        assert_eq!(row.token_hash, hash_token("reset-token-1"));
        assert_eq!(row.expires_at, T0 + RESET_LIFETIME);
        assert_eq!(row.used_at, None);

        let later = m.w.at(T0 + Duration::minutes(5));
        auth::reset_password(
            &later,
            ResetPasswordInput {
                token: "reset-token-1".into(),
                password: NEW_PASSWORD.into(),
            },
        )
        .await
        .unwrap();

        // The new password works, the old one does not, and the old session is ended.
        assert_eq!(
            err(auth::login(&later, login("owner@example.com", PASSWORD)).await).code,
            ErrorCode::Unauthenticated
        );
        assert_eq!(
            err(auth::resolve_session(&later, "session-1").await).code,
            ErrorCode::Unauthenticated
        );
        let s = m.w.uow.snapshot();
        assert_eq!(s.users[0].password_hash, format!("plain:{NEW_PASSWORD}"));
        assert_eq!(
            s.password_resets[0].used_at,
            Some(T0 + Duration::minutes(5))
        );

        // The link works once.
        let again = err(auth::reset_password(
            &later,
            ResetPasswordInput {
                token: "reset-token-1".into(),
                password: "yet another password".into(),
            },
        )
        .await);
        assert_eq!(again.code, ErrorCode::Validation);
        assert_eq!(again.details, json!({ "field": "token" }));
    }

    #[tokio::test]
    async fn the_mail_is_in_english_when_the_panel_is() {
        let m = mailed(&["Ab1-", "session-1", "reset-token-1"]).await;
        m.mail.push_mail(receipt());
        auth::request_password_reset(
            &m.w.deps,
            ForgotPasswordInput {
                email: "owner@example.com".into(),
                lang: Some("en".into()),
            },
        )
        .await
        .unwrap();
        wait_for(&m.mail, 1).await;
        assert_eq!(sent(&m.mail)[0].1.subject, "Reset your Jeeta password");
    }

    #[tokio::test]
    async fn an_unknown_email_is_answered_alike_and_mails_nothing() {
        let m = mailed(&["Ab1-", "session-1", "reset-token-1"]).await;
        auth::request_password_reset(&m.w.deps, forgot("nobody@example.com"))
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(sent(&m.mail).is_empty());
        assert!(m.w.uow.snapshot().password_resets.is_empty());
    }

    #[tokio::test]
    async fn a_malformed_email_is_a_validation_error() {
        let m = mailed(&["Ab1-", "session-1"]).await;
        let e = err(auth::request_password_reset(&m.w.deps, forgot("not an email")).await);
        assert_eq!(e.code, ErrorCode::Validation);
        assert_eq!(e.details, json!({ "field": "email" }));
    }

    #[tokio::test]
    async fn without_an_account_mailbox_every_request_is_unavailable() {
        let w = World::new(&["Ab1-", "session-1"]);
        auth::register(&w.deps, input("owner@example.com", "Acme"))
            .await
            .unwrap();
        for email in ["owner@example.com", "nobody@example.com"] {
            let e = err(auth::request_password_reset(&w.deps, forgot(email)).await);
            assert_eq!(e.code, ErrorCode::UpstreamUnavailable, "{email}");
        }
        assert!(w.uow.snapshot().password_resets.is_empty());
    }

    #[tokio::test]
    async fn a_user_gets_at_most_three_links_an_hour() {
        let m = mailed(&["Ab1-", "session-1", "r1", "r2", "r3", "r4", "r5"]).await;
        for _ in 0..RESET_PER_USER + 1 {
            m.mail.push_mail(receipt());
            auth::request_password_reset(&m.w.deps, forgot("owner@example.com"))
                .await
                .unwrap();
        }
        assert_eq!(
            m.w.uow.snapshot().password_resets.len() as u64,
            RESET_PER_USER
        );
        // An hour later the window is free again.
        let later = m.w.at(T0 + Duration::hours(1) + Duration::seconds(1));
        auth::request_password_reset(&later, forgot("owner@example.com"))
            .await
            .unwrap();
        assert_eq!(
            m.w.uow.snapshot().password_resets.len() as u64,
            RESET_PER_USER + 1
        );
    }

    #[tokio::test]
    async fn an_expired_link_and_a_short_password_are_refused() {
        let m = mailed(&["Ab1-", "session-1", "reset-token-1", "session-2"]).await;
        m.mail.push_mail(receipt());
        auth::request_password_reset(&m.w.deps, forgot("owner@example.com"))
            .await
            .unwrap();

        let short = err(auth::reset_password(
            &m.w.deps,
            ResetPasswordInput {
                token: "reset-token-1".into(),
                password: "short".into(),
            },
        )
        .await);
        assert_eq!(short.details, json!({ "field": "password" }));

        let expired = m.w.at(T0 + RESET_LIFETIME);
        let e = err(auth::reset_password(
            &expired,
            ResetPasswordInput {
                token: "reset-token-1".into(),
                password: NEW_PASSWORD.into(),
            },
        )
        .await);
        assert_eq!(e.details, json!({ "field": "token" }));
        for token in ["", "unknown-token"] {
            let e = err(auth::reset_password(
                &m.w.deps,
                ResetPasswordInput {
                    token: token.into(),
                    password: NEW_PASSWORD.into(),
                },
            )
            .await);
            assert_eq!(e.details, json!({ "field": "token" }), "{token:?}");
        }
        // The password is unchanged.
        auth::login(&m.w.deps, login("owner@example.com", PASSWORD))
            .await
            .unwrap();
    }
}

// ---------------------------------------------------------------------------------------------
// Email verification
// ---------------------------------------------------------------------------------------------

mod email_verification {
    use super::*;
    use jt_app::ports::connectors::{ACCOUNT_MAIL_SCOPE, AccountMailbox, MailMessage, SendReceipt};
    use jt_app::usecases::auth::{
        RegisterOut, ResendVerificationInput, VERIFY_LIFETIME, VERIFY_RESEND_COOLDOWN, VerifyOut,
    };
    use jt_connector::{MailTls, Provider};
    use jt_testkit::fakes::{ConnectorCall, FakeAppConfig, ScriptedConnector, ScriptedRegistry};

    const EMAIL: &str = "new@example.com";

    fn mailbox() -> AccountMailbox {
        AccountMailbox {
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            tls: MailTls::Implicit,
            username: "noreply@jeeta.example".into(),
            password: "app-password".into(),
            from_address: "noreply@jeeta.example".into(),
            from_name: "Jeeta".into(),
        }
    }

    /// A world whose account mailbox is configured, and its mail connector.
    fn mailing(tokens: &[&str]) -> (World, Arc<ScriptedConnector>) {
        let mut w = World::new(tokens);
        let mail = Arc::new(ScriptedConnector::new(Provider::Mail));
        w.deps.apps = Arc::new(FakeAppConfig {
            account_mailbox: Some(mailbox()),
            ..FakeAppConfig::default()
        });
        w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(Arc::clone(&mail)));
        (w, mail)
    }

    fn sent(mail: &ScriptedConnector) -> Vec<MailMessage> {
        mail.calls()
            .into_iter()
            .filter_map(|c| match c {
                ConnectorCall::SendMail {
                    workspace_id,
                    message,
                    ..
                } => {
                    assert_eq!(workspace_id, ACCOUNT_MAIL_SCOPE);
                    Some(message)
                }
                _ => None,
            })
            .collect()
    }

    async fn wait_for(mail: &ScriptedConnector, n: usize) {
        for _ in 0..200 {
            if sent(mail).len() >= n {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("expected {n} mails, got {}", sent(mail).len());
    }

    fn receipt() -> Result<SendReceipt, jt_connector::ConnectorError> {
        Ok(SendReceipt {
            provider_id: "smtp-1".into(),
            cost_minor: None,
        })
    }

    fn resend(email: &str) -> ResendVerificationInput {
        ResendVerificationInput {
            email: email.into(),
            lang: None,
        }
    }

    fn assert_unverified(e: AppError) {
        assert_eq!(e.code, ErrorCode::Forbidden);
        assert_eq!(e.details, json!({ "reason": "email_unverified" }));
    }

    #[tokio::test]
    async fn a_new_account_verifies_its_email_before_it_signs_in() {
        let (w, mail) = mailing(&["Ab1-", "verify-1", "session-1", "session-2"]);
        mail.push_mail(receipt());
        let out = auth::sign_up(&w.deps, input(EMAIL, "Acme"), None)
            .await
            .unwrap();
        assert_eq!(
            out,
            RegisterOut::VerificationSent {
                email: Email::parse(EMAIL).unwrap()
            }
        );
        wait_for(&mail, 1).await;
        let message = &sent(&mail)[0];
        assert_eq!(message.to, EMAIL);
        assert_eq!(message.subject, "Jeeta e-posta adresinizi doğrulayın");
        assert!(
            message.text.contains("/verify-email?token=verify-1"),
            "{}",
            message.text
        );
        // No session was opened, and the right password is refused until the link is opened.
        let s = w.uow.snapshot();
        assert!(s.sessions.is_empty());
        assert_eq!(s.email_verifications.len(), 1);
        assert_eq!(s.email_verifications[0].expires_at, T0 + VERIFY_LIFETIME);
        assert_unverified(err(auth::login(&w.deps, login(EMAIL, PASSWORD)).await));
        // A wrong password still answers as before, so the refusal tells nothing to a stranger.
        assert_eq!(
            err(auth::login(&w.deps, login(EMAIL, "wrong password!")).await).code,
            ErrorCode::Unauthenticated
        );

        let later = w.at(T0 + Duration::hours(1));
        let VerifyOut::SignedIn(session) = auth::verify_email(&later, " verify-1 ").await.unwrap()
        else {
            panic!("expected a session");
        };
        assert_eq!(session.token, "session-1");
        assert_eq!(session.me.email.as_str(), EMAIL);
        assert!(session.me.current_workspace.is_some());
        auth::resolve_session(&later, "session-1").await.unwrap();
        assert_eq!(
            w.uow.snapshot().email_verifications[0].verified_at,
            Some(T0 + Duration::hours(1))
        );

        // The link is spent: opening it again signs nobody in, and the password now works.
        assert_eq!(
            auth::verify_email(&later, "verify-1").await.unwrap(),
            VerifyOut::AlreadyVerified
        );
        assert!(auth::login(&later, login(EMAIL, PASSWORD)).await.is_ok());
    }

    #[tokio::test]
    async fn accounts_older_than_verification_sign_in_as_before() {
        // Registered while account mail was not configured: no verification row.
        let mut w = World::new(&["Ab1-", "session-1", "session-2"]);
        auth::register(&w.deps, input(EMAIL, "Acme")).await.unwrap();
        w.deps.apps = Arc::new(FakeAppConfig {
            account_mailbox: Some(mailbox()),
            ..FakeAppConfig::default()
        });
        let mail = Arc::new(ScriptedConnector::new(Provider::Mail));
        w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(mail));
        assert!(auth::login(&w.deps, login(EMAIL, PASSWORD)).await.is_ok());
        assert!(w.uow.snapshot().email_verifications.is_empty());
    }

    #[tokio::test]
    async fn an_expired_or_unknown_link_is_refused_and_a_resend_replaces_it() {
        let (w, mail) = mailing(&["Ab1-", "verify-1", "verify-2", "session-1"]);
        mail.push_mail(receipt());
        mail.push_mail(receipt());
        auth::sign_up(&w.deps, input(EMAIL, "Acme"), None)
            .await
            .unwrap();
        for token in ["", "unknown"] {
            let e = err(auth::verify_email(&w.deps, token).await);
            assert_eq!(e.details, json!({ "field": "token" }), "{token:?}");
        }
        let expired = w.at(T0 + VERIFY_LIFETIME);
        let e = err(auth::verify_email(&expired, "verify-1").await);
        assert_eq!(e.details, json!({ "field": "token" }));

        // Asked for too soon, a resend mails nothing; after the cooldown it replaces the link.
        auth::resend_verification(&w.at(T0 + Duration::seconds(30)), resend(EMAIL))
            .await
            .unwrap();
        assert_eq!(
            w.uow.snapshot().email_verifications[0].token_hash,
            hash_token("verify-1")
        );
        auth::resend_verification(&expired, resend(" New@Example.com "))
            .await
            .unwrap();
        wait_for(&mail, 2).await;
        assert!(sent(&mail)[1].text.contains("token=verify-2"));
        let row = &w.uow.snapshot().email_verifications[0];
        assert_eq!(row.token_hash, hash_token("verify-2"));
        assert_eq!(row.sent_at, T0 + VERIFY_LIFETIME);
        assert!(err(auth::verify_email(&expired, "verify-1").await).code == ErrorCode::Validation);
        assert!(matches!(
            auth::verify_email(&expired, "verify-2").await.unwrap(),
            VerifyOut::SignedIn(_)
        ));
    }

    #[tokio::test]
    async fn a_resend_is_answered_alike_for_unknown_and_verified_emails() {
        let (w, mail) = mailing(&["Ab1-", "verify-1", "session-1"]);
        mail.push_mail(receipt());
        auth::sign_up(&w.deps, input(EMAIL, "Acme"), None)
            .await
            .unwrap();
        auth::verify_email(&w.deps, "verify-1").await.unwrap();
        let later = w.at(T0 + VERIFY_RESEND_COOLDOWN + Duration::minutes(1));
        for email in [EMAIL, "nobody@example.com"] {
            auth::resend_verification(&later, resend(email))
                .await
                .unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert_eq!(sent(&mail).len(), 1);
        let e = err(auth::resend_verification(&later, resend("not an email")).await);
        assert_eq!(e.details, json!({ "field": "email" }));
    }

    #[tokio::test]
    async fn without_account_mail_registration_signs_in_and_resend_is_unavailable() {
        let w = World::new(&["Ab1-", "session-1"]);
        let out = auth::sign_up(&w.deps, input(EMAIL, "Acme"), Some("en"))
            .await
            .unwrap();
        assert!(matches!(out, RegisterOut::SignedIn(_)));
        let e = err(auth::resend_verification(&w.deps, resend(EMAIL)).await);
        assert_eq!(e.code, ErrorCode::UpstreamUnavailable);
    }

    #[tokio::test]
    async fn register_for_a_caller_that_needs_a_session_answers_unverified() {
        let (w, mail) = mailing(&["Ab1-", "verify-1"]);
        mail.push_mail(receipt());
        assert_unverified(err(auth::register(&w.deps, input(EMAIL, "Acme")).await));
        assert_eq!(w.uow.snapshot().users.len(), 1);
    }

    #[tokio::test]
    async fn the_mail_is_in_english_when_the_panel_is() {
        let (w, mail) = mailing(&["Ab1-", "verify-1"]);
        mail.push_mail(receipt());
        auth::sign_up(&w.deps, input(EMAIL, "Acme"), Some("en"))
            .await
            .unwrap();
        wait_for(&mail, 1).await;
        assert_eq!(sent(&mail)[0].subject, "Verify your Jeeta email address");
    }
}

mod two_step {
    //! A person's own second step at sign-in (`usecases::two_step`).
    use super::*;
    use hmac::{Hmac, KeyInit, Mac};
    use jt_app::usecases::auth::Principal;
    use jt_app::usecases::two_step::{self, CodeInput};

    const EMAIL: &str = "owner@example.com";

    fn base32(s: &str) -> Vec<u8> {
        let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
        for c in s.bytes() {
            let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
                .iter()
                .position(|b| *b == c)
                .unwrap();
            acc = (acc << 5) | u32::try_from(v).unwrap();
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                out.push(u8::try_from(acc >> bits & 255).unwrap());
                acc &= (1 << bits) - 1;
            }
        }
        out
    }

    /// What an authenticator app shows at `at` (RFC 6238, worked out apart from the code).
    fn app(secret: &str, at: OffsetDateTime) -> String {
        let mut m = Hmac::<sha1::Sha1>::new_from_slice(&base32(secret)).unwrap();
        m.update(&(at.unix_timestamp() / 30).to_be_bytes());
        let h = m.finalize().into_bytes();
        let n = usize::from(h[19] & 15);
        let word = u32::from_be_bytes([h[n] & 127, h[n + 1], h[n + 2], h[n + 3]]);
        format!("{:06}", word % 1_000_000)
    }

    fn reason(e: &AppError) -> &str {
        e.details["reason"].as_str().unwrap_or_default()
    }

    fn code(code: &str) -> CodeInput {
        CodeInput { code: code.into() }
    }

    /// Signs in at `now` with the right password and `code`.
    async fn enter(w: &World, now: OffsetDateTime, code: Option<&str>) -> Result<(), AppError> {
        auth::login(
            &w.at(now),
            LoginInput {
                code: code.map(Into::into),
                ..login(EMAIL, PASSWORD)
            },
        )
        .await
        .map(|_| ())
    }

    /// A registered owner with it turned on: their app's secret and the recovery codes.
    async fn on() -> (World, Principal, String, Vec<String>) {
        let tokens: Vec<String> = ["Ab1-", "s1", "secret"]
            .map(String::from)
            .into_iter()
            .chain((0..60).map(|n| format!("t{n}")))
            .collect();
        let w = World::new(&tokens.iter().map(String::as_str).collect::<Vec<_>>());
        let out = auth::register(&w.deps, input(EMAIL, "Acme")).await.unwrap();
        let me = auth::resolve_session(&w.deps, &out.token).await.unwrap();
        let made = two_step::start(&w.deps, &me).await.unwrap();
        assert!(made.uri.starts_with("otpauth://totp/"), "{}", made.uri);
        assert!(!two_step::state(&w.deps, &me).await.unwrap().on);
        // A secret nobody confirmed asks for nothing.
        enter(&w, T0, None).await.unwrap();
        let e = err(two_step::confirm(&w.deps, &me, code("12 34"), T0)
            .await
            .map(|_| ()));
        assert_eq!(e.details["field"], "code");
        let codes = two_step::confirm(&w.deps, &me, code(&app(&made.secret, T0)), T0)
            .await
            .unwrap()
            .recovery_codes;
        (w, me, made.secret, codes)
    }

    #[tokio::test]
    async fn signing_in_asks_for_the_apps_code_and_takes_each_once() {
        let (w, me, secret, _) = on().await;
        assert!(two_step::state(&w.deps, &me).await.unwrap().on);
        assert_eq!(reason(&err(enter(&w, T0, None).await)), "two_step_required");
        // The password is asked first: a wrong one does not tell that there is a second step.
        let e = err(auth::login(&w.deps, login(EMAIL, "something else")).await);
        assert_eq!(reason(&e), "");

        let later = T0 + Duration::minutes(5);
        let now = app(&secret, later);
        // The one that turned it on is spent, and so is one that signed somebody in.
        assert_eq!(
            reason(&err(enter(&w, T0, Some(&app(&secret, T0))).await)),
            "two_step_wrong"
        );
        let shown = format!("{} {}", &now[..3], &now[3..]);
        enter(&w, later, Some(&shown)).await.unwrap();
        assert_eq!(
            reason(&err(enter(&w, later, Some(&now)).await)),
            "two_step_wrong"
        );
        // A clock half a minute behind is let in, one five minutes behind is not.
        let next = later + Duration::minutes(5);
        assert!(enter(&w, next, Some(&now)).await.is_err());
        let behind = app(&secret, next - Duration::seconds(30));
        enter(&w, next, Some(&behind)).await.unwrap();
    }

    #[tokio::test]
    async fn guessing_locks_it_for_a_while_and_a_lost_phone_has_recovery_codes() {
        let (w, me, secret, codes) = on().await;
        let at = T0 + Duration::minutes(5);
        let mut last = String::new();
        for _ in 0..10 {
            last = reason(&err(enter(&w, at, Some("0000")).await)).to_owned();
            if last == "two_step_locked" {
                break;
            }
        }
        assert_eq!(last, "two_step_locked");
        // Even the right code, until the wait is over.
        let e = err(enter(&w, at, Some(&app(&secret, at))).await);
        assert_eq!(reason(&e), "two_step_locked");
        let open = at + Duration::hours(1);
        enter(&w, open, Some(&codes[0].to_uppercase()))
            .await
            .unwrap();
        assert!(enter(&w, open, Some(&codes[0])).await.is_err(), "spent");
        let left = two_step::state(&w.deps, &me).await.unwrap().recovery_left;
        assert_eq!(left, codes.len() - 1);

        let e = err(two_step::off(&w.deps, &me, code("999"), open).await);
        assert_eq!(e.details["field"], "code");
        two_step::off(&w.deps, &me, code(&codes[1]), open)
            .await
            .unwrap();
        enter(&w, open, None).await.unwrap();
    }
}

//! Pairing a device bridge with a code over the in-memory fakes: the bridge makes its own key and
//! sends only its hash, a person (or their agent) approves the code the bridge shows, and the key
//! becomes the workspace's `devices.bridge` key. The key's plaintext never reaches Jeeta.

use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::{ApiKeyStatus, UnitOfWork};
use jt_app::usecases::api_keys;
use jt_app::usecases::auth::{self, RegisterInput};
use jt_app::usecases::devices::pairing::{self, ApproveIn, PairingOut, StartIn};
use jt_app::usecases::team::{self, AcceptInput, InviteInput};
use jt_app::usecases::{Deps, hash_token};
use jt_tenancy::{Permission, WorkspaceId, WorkspaceStatus};
use jt_testkit::fakes::{FIXED_NOW, FixedClock, FixedTokenGen, InMemoryUow, deps};
use time::{Duration, OffsetDateTime};

const T0: OffsetDateTime = FIXED_NOW;
const PASSWORD: &str = "correct horse battery";
const KEY: &str = "jt_live_bridge-made-key-0123456789abcdefghijklmnop";

struct Team {
    uow: InMemoryUow,
    deps: Deps,
    ws: WorkspaceId,
    owner_ctx: Ctx,
}

impl Team {
    fn at(&self, now: OffsetDateTime) -> Deps {
        Deps {
            clock: Arc::new(FixedClock(now)),
            ..self.deps.clone()
        }
    }

    async fn ctx_of(&self, email: &str, role_key: &str) -> Ctx {
        let invite = team::invite(
            &self.deps,
            &self.owner_ctx,
            InviteInput {
                email: email.into(),
                role_key: role_key.into(),
            },
        )
        .await
        .unwrap();
        let out = team::accept_invite(
            &self.deps,
            AcceptInput {
                token: invite.invite_token,
                password: Some(PASSWORD.into()),
                display_name: Some("Member".into()),
                principal: None,
            },
        )
        .await
        .unwrap();
        let session = out.session.unwrap();
        let principal = auth::resolve_session(&self.deps, &session.token)
            .await
            .unwrap();
        auth::ctx_for(&principal, self.ws, T0).unwrap()
    }
}

async fn team() -> Team {
    let tokens = ["aaaa".to_owned(), "owner-session".to_owned()]
        .into_iter()
        .chain((3..=80).map(|i| format!("t{i:02}{}", "x".repeat(40))));
    let uow = InMemoryUow::new();
    let deps = Deps {
        tokens: Arc::new(FixedTokenGen::new(tokens)),
        ..deps(Arc::new(uow.clone()))
    };
    let out = auth::register(
        &deps,
        RegisterInput {
            email: "owner@acme.example".into(),
            password: PASSWORD.into(),
            display_name: "Owner".into(),
            workspace_name: "Acme".into(),
        },
    )
    .await
    .unwrap();
    let ws = out.me.current_workspace.unwrap();
    let mut platform = uow.platform().await.unwrap();
    platform
        .workspace_set_status(
            ws,
            WorkspaceStatus::Active,
            "test status transition",
            &jt_ledger::Actor::System {
                component: "test".into(),
            },
        )
        .await
        .unwrap();
    platform.commit().await.unwrap();
    let principal = auth::resolve_session(&deps, &out.token).await.unwrap();
    let owner_ctx = auth::ctx_for(&principal, ws, T0).unwrap();
    Team {
        uow,
        deps,
        ws,
        owner_ctx,
    }
}

fn start_in(key: &str) -> StartIn {
    StartIn {
        bridge_id: "tarik-pc".into(),
        key_hash: hash_token(key),
        key_prefix: key.chars().take(12).collect(),
    }
}

async fn start(t: &Team, key: &str) -> String {
    match pairing::start(&t.deps, start_in(key)).await.unwrap() {
        PairingOut::Pending {
            code: Some(code),
            expires_at,
            poll_s,
        } => {
            assert_eq!(expires_at, T0 + pairing::PAIRING_TTL);
            assert_eq!(poll_s, pairing::POLL_S);
            code
        }
        other => panic!("expected a code, got {other:?}"),
    }
}

fn approve_in(code: &str) -> ApproveIn {
    ApproveIn {
        code: code.into(),
        name: None,
    }
}

#[tokio::test]
async fn an_approved_code_makes_the_bridge_key_a_workspace_bridge_key() {
    let t = team().await;
    let code = start(&t, KEY).await;
    assert_eq!(code.len(), 9, "shown as XXXX-XXXX: {code}");
    assert_eq!(
        pairing::status(&t.deps, &hash_token(KEY)).await.unwrap(),
        PairingOut::Pending {
            code: None,
            expires_at: T0 + pairing::PAIRING_TTL,
            poll_s: pairing::POLL_S
        }
    );

    // Typed in lower case without the dash, as a person might.
    let typed = code.replace('-', "").to_lowercase();
    let out = pairing::approve(&t.deps, &t.owner_ctx, approve_in(&typed))
        .await
        .unwrap();
    assert_eq!(out.name, "Telefon köprüsü · tarik-pc");
    assert_eq!(out.bridge_id, "tarik-pc");
    assert_eq!(out.prefix, &KEY[..12]);

    let snap = t.uow.snapshot();
    let key = snap.api_keys.iter().find(|k| k.id == out.key_id).unwrap();
    assert_eq!(key.workspace_id, t.ws);
    assert_eq!(key.key_hash, hash_token(KEY));
    assert_eq!(key.status, ApiKeyStatus::Active);
    assert_eq!(key.scopes, [Permission::DevicesBridge].into());
    assert!(snap.device_pairings.is_empty(), "the code is used up");
    let entry = snap
        .ledger
        .iter()
        .map(|r| &r.entry)
        .find(|e| e.action.as_str() == "api_keys.create")
        .unwrap();
    assert_eq!(entry.payload["paired"], true);
    assert_eq!(entry.payload["bridge_id"], "tarik-pc");

    assert_eq!(
        pairing::status(&t.deps, &hash_token(KEY)).await.unwrap(),
        PairingOut::Paired
    );
    // The bridge's own key now authenticates as a bridge.
    let principal = api_keys::authenticate(&t.deps, KEY).await.unwrap();
    assert_eq!(principal.workspace_id, t.ws);

    // Starting again with the stored key answers paired, without a new code.
    assert_eq!(
        pairing::start(&t.deps, start_in(KEY)).await.unwrap(),
        PairingOut::Paired
    );
    let again = pairing::approve(&t.deps, &t.owner_ctx, approve_in(&code))
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_code_that_expired_or_was_never_shown_is_not_found() {
    let t = team().await;
    let code = start(&t, KEY).await;
    let later = t.at(T0 + pairing::PAIRING_TTL + Duration::seconds(1));
    let mut ctx = t.owner_ctx.clone();
    ctx.now = T0 + pairing::PAIRING_TTL + Duration::seconds(1);
    let err = pairing::approve(&later, &ctx, approve_in(&code))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert_eq!(
        pairing::status(&later, &hash_token(KEY)).await.unwrap(),
        PairingOut::Unknown
    );
    let err = pairing::approve(&t.deps, &t.owner_ctx, approve_in("ABCD-EFGH"))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_malformed_code_or_start_is_refused() {
    let t = team().await;
    for bad in ["ABC", "ABCD-EFG0", "ABCD-EFGHJ"] {
        let err = pairing::approve(&t.deps, &t.owner_ctx, approve_in(bad))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation, "{bad}");
    }
    let mut bad = start_in(KEY);
    bad.key_hash = "nothex".into();
    assert_eq!(
        pairing::start(&t.deps, bad).await.unwrap_err().code,
        ErrorCode::Validation
    );
    let mut bad = start_in(KEY);
    bad.key_prefix = "sk_live_abcd".into();
    assert_eq!(
        pairing::start(&t.deps, bad).await.unwrap_err().code,
        ErrorCode::Validation
    );
    let mut bad = start_in(KEY);
    bad.bridge_id = "  ".into();
    assert_eq!(
        pairing::start(&t.deps, bad).await.unwrap_err().code,
        ErrorCode::Validation
    );
}

#[tokio::test]
async fn starting_again_replaces_the_waiting_code() {
    let t = team().await;
    let first = start(&t, KEY).await;
    let second = start(&t, KEY).await;
    assert_ne!(first, second);
    assert_eq!(t.uow.snapshot().device_pairings.len(), 1);
    let err = pairing::approve(&t.deps, &t.owner_ctx, approve_in(&first))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    pairing::approve(&t.deps, &t.owner_ctx, approve_in(&second))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_revoked_bridge_key_is_told_to_pair_again() {
    let t = team().await;
    let code = start(&t, KEY).await;
    let out = pairing::approve(&t.deps, &t.owner_ctx, approve_in(&code))
        .await
        .unwrap();
    api_keys::revoke(&t.deps, &t.owner_ctx, out.key_id)
        .await
        .unwrap();
    assert_eq!(
        pairing::status(&t.deps, &hash_token(KEY)).await.unwrap(),
        PairingOut::Revoked
    );
}

#[tokio::test]
async fn a_rep_cannot_approve() {
    let t = team().await;
    let code = start(&t, KEY).await;
    let member = t.ctx_of("rep@acme.example", "rep").await;
    let err = pairing::approve(&t.deps, &member, approve_in(&code))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    assert_eq!(t.uow.snapshot().device_pairings.len(), 1);
}

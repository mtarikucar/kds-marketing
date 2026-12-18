//! The strategy on the panel, end to end through Postgres: what is left of the old strategy page
//! is reading (the knowledge base's compatibility projection, the versions and their
//! consultation logs, in keyset pages). The consultation's writes are retired: their routes are
//! gone (the owner keeps the knowledge base on Bilgi bankası, design 2026-11-19 §4.3.4).

use axum::http::{Method, StatusCode};
use jt_app::ctx::Ctx;
use jt_app::usecases::strategy::{self, RecordInput, RecordKind};
use jt_ledger::Actor;
use jt_tenancy::{SystemRole, UserId};
use jt_testkit::panel::{Panel, expect_error, ok_json, workspace_of};
use serde_json::{Value, json};
use time::OffsetDateTime;

const OWNER: &str = "owner@alpha.example";

/// The owner of the workspace `me` names, acting in the panel.
fn owner_ctx(me: &Value) -> Ctx {
    let user_id: UserId = me["user_id"].as_str().unwrap().parse().unwrap();
    Ctx {
        workspace_id: workspace_of(me),
        actor: Actor::Human { user_id },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: OffsetDateTime::now_utc(),
        agent_connection_id: None,
    }
}

/// The consultation entries of `version_id` on one page, with `query` (e.g. `?limit=2`).
async fn consultation(p: &Panel, cookie: &str, version_id: &str, query: &str) -> Vec<Value> {
    let path = format!("/api/strategy/versions/{version_id}/consultation{query}");
    let body = ok_json(p.get(&path, cookie).await).await;
    body.as_array().expect("the log is a JSON array").clone()
}

/// `at` as a query value.
fn query_value(at: &Value) -> String {
    at.as_str().unwrap().replace('+', "%2B").replace(':', "%3A")
}

#[tokio::test]
async fn consultation_pages_by_keyset() {
    let p = Panel::new().await;
    let (owner, me) = p.register(OWNER, "Alpha").await;
    let ctx = owner_ctx(&me);
    let draft = strategy::start_consultation(&p.deps, &ctx).await.unwrap();
    let id = draft.id.to_string();
    for i in 1..=6 {
        let input = RecordInput {
            kind: RecordKind::Question,
            section_key: None,
            text: format!("q{i}"),
        };
        strategy::record(&p.deps, &ctx, input).await.unwrap();
    }

    // Pages of three, each continuing before the previous page's last entry.
    let mut texts = Vec::new();
    let mut query = "?limit=3".to_owned();
    loop {
        let page = consultation(&p, &owner, &id, &query).await;
        assert!(page.len() <= 3);
        let Some(last) = page.last() else { break };
        query = format!(
            "?limit=3&before_at={}&before_id={}",
            query_value(&last["at"]),
            last["id"].as_str().unwrap()
        );
        texts.extend(page.iter().map(|e| e["text"].as_str().unwrap().to_owned()));
    }
    assert_eq!(
        texts,
        ["q6", "q5", "q4", "q3", "q2", "q1", "consultation started"]
    );
    // Without a limit, a page holds them all.
    assert_eq!(consultation(&p, &owner, &id, "").await.len(), 7);

    // The cursor is both halves or neither, and each must parse; an unknown parameter is refused,
    // as on every panel list.
    let entry = "0192f0c0-0000-7000-8000-000000000001";
    for query in [
        format!("?before_id={entry}"),
        "?before_at=2026-10-22T09%3A00%3A00Z".to_owned(),
        format!("?before_at=yesterday&before_id={entry}"),
        "?limit=many".to_owned(),
        "?limit=3&page=2".to_owned(),
    ] {
        let path = format!("/api/strategy/versions/{id}/consultation{query}");
        let resp = p.get(&path, &owner).await;
        expect_error(resp, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION").await;
    }

    // A version that is not this workspace's, or not an id at all.
    let resp = p
        .get(
            &format!("/api/strategy/versions/{entry}/consultation"),
            &owner,
        )
        .await;
    expect_error(resp, StatusCode::NOT_FOUND, "NOT_FOUND").await;
    let resp = p
        .get("/api/strategy/versions/v1/consultation", &owner)
        .await;
    expect_error(resp, StatusCode::UNPROCESSABLE_ENTITY, "VALIDATION").await;
}

#[tokio::test]
async fn pending_payment_workspace_can_read_the_strategy() {
    let p = Panel::new().await;
    let (owner, _) = p.register_pending(OWNER, "Alpha").await;

    // `strategy.*` is exempt from the workspace-status check while the workspace awaits payment.
    let empty = ok_json(p.get("/api/strategy", &owner).await).await;
    assert!(empty["approved"].is_null(), "{empty}");
    assert!(empty["draft"].is_null(), "{empty}");
    let versions = ok_json(p.get("/api/strategy/versions", &owner).await).await;
    assert_eq!(versions, json!([]));

    // Everything else stays locked until the operator activates the workspace.
    expect_error(
        p.get("/api/capabilities", &owner).await,
        StatusCode::LOCKED,
        "WORKSPACE_INACTIVE",
    )
    .await;
}

#[tokio::test]
async fn the_old_consultation_writes_are_gone() {
    let p = Panel::new().await;
    let (owner, _) = p.register(OWNER, "Alpha").await;
    for (method, path) in [
        (Method::POST, "/api/strategy/consultation"),
        (Method::POST, "/api/strategy/consultation/entries"),
        (Method::PUT, "/api/strategy/draft/sections/identity"),
        (Method::PUT, "/api/strategy/draft/hypotheses"),
        (Method::POST, "/api/strategy/draft/submit"),
        (Method::POST, "/api/strategy/draft/approve"),
        (Method::POST, "/api/strategy/archive"),
    ] {
        let resp = p
            .send(method.clone(), path, Some(&owner), Some(json!({})))
            .await;
        assert!(
            matches!(
                resp.status(),
                StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
            ),
            "{method} {path}: {}",
            resp.status()
        );
    }
}

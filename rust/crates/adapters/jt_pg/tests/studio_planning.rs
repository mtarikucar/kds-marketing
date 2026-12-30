use jt_app::{ctx::Ctx, ports::UnitOfWork, usecases::studio::trends};
use jt_pg::PgUnitOfWork;
use jt_tenancy::SystemRole;
use jt_testkit::{
    TestDb,
    fakes::{FIXED_NOW, deps},
    studio_contract::ready,
};
use std::sync::Arc;

#[tokio::test]
async fn concurrent_proposals_append_both_under_draft_lock() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = ready(uow.as_ref()).await;
    let d = deps(uow.clone());
    let mut r = uow.tenant(f.ws).await.unwrap();
    let approved = r.strategy().current_approved().await.unwrap().unwrap();
    drop(r);
    let ctx = Ctx {
        workspace_id: f.ws,
        actor: approved.created_by.clone(),
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let a = serde_json::from_value(serde_json::json!({"title":"a","channel":"x"})).unwrap();
    let b = serde_json::from_value(serde_json::json!({"title":"b","channel":"x"})).unwrap();
    let (a, b) = tokio::join!(
        trends::hypothesis_propose(&d, &ctx, a),
        trends::hypothesis_propose(&d, &ctx, b)
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_ne!(a.hypothesis_id, b.hypothesis_id);
    assert_eq!(a.draft_version_id, b.draft_version_id);
    let mut r = uow.tenant(f.ws).await.unwrap();
    let h = r.hypotheses().list(a.draft_version_id).await.unwrap();
    assert_eq!(h.len(), 3);
    assert!(h.iter().any(|h| h.id == a.hypothesis_id));
    assert!(h.iter().any(|h| h.id == b.hypothesis_id));
    assert_eq!(r.hypotheses().list(approved.id).await.unwrap().len(), 1);
    assert_eq!(
        r.strategy().current_approved().await.unwrap().unwrap().id,
        approved.id
    );
}
#[tokio::test]
async fn planning_read_projections_are_tenant_scoped_and_keep_evidence() {
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let f = ready(&uow).await;
    let other = ready(&uow).await;
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(r.studio().list_arms().await.unwrap().len(), 1);
    let a = r
        .studio()
        .claim_publication(FIXED_NOW)
        .await
        .unwrap()
        .unwrap();
    r.studio()
        .finish_publication(
            a.id(),
            jt_app::ports::studio::PublishOutcome::Succeeded(
                jt_app::ports::connectors::PublishReceipt {
                    external_id: "published".into(),
                    url: None,
                },
            ),
            jt_testkit::fakes::FIXED_NOW,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    let mut r = uow.tenant(other.ws).await.unwrap();
    assert!(
        r.studio()
            .slot_evidence(f.slot.id)
            .await
            .unwrap()
            .0
            .is_empty()
    );
    drop(r);
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        r.studio().slot_evidence(f.slot.id).await.unwrap().0.len(),
        1
    );
}

#[tokio::test]
async fn pending_and_planning_read_all_stored_positions() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = ready(uow.as_ref()).await;
    let d = deps(uow.clone());
    let mut r = uow.tenant(f.ws).await.unwrap();
    let v = r.strategy().current_approved().await.unwrap().unwrap();
    drop(r);
    let ctx = Ctx {
        workspace_id: f.ws,
        actor: v.created_by,
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let out = jt_app::usecases::studio::work::pending(&d, &ctx)
        .await
        .unwrap();
    assert_eq!(out.slots.len(), 1);
    assert_eq!(out.slots[0].slot.id, f.slot.id);
    // Without the content module (with it, the calendar trigger works without a channel too).
    jt_app::usecases::modules::remove(&d, &ctx, jt_app::usecases::modules::CONTENT)
        .await
        .unwrap();
    // The first run retires the weekly quotas' ready slot, once (spec 2026-11-03 D34); the
    // fixture's hypothesis has no organic cadence, so no trigger asks for anything.
    assert_eq!(
        jt_app::usecases::studio::planner::plan(&d, f.ws, FIXED_NOW)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        jt_app::usecases::studio::planner::plan(&d, f.ws, FIXED_NOW)
            .await
            .unwrap(),
        0
    );
    let out = jt_app::usecases::studio::work::pending(&d, &ctx)
        .await
        .unwrap();
    assert!(out.slots.is_empty());
}

/// The business's own logo is stored as the database takes it: set by an agent from a stored file,
/// kept as the brand's, and erased like any material.
#[tokio::test]
async fn the_businesss_own_logo_is_set_and_erased() {
    use jt_app::usecases::studio::{files, library, render};
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = ready(uow.as_ref()).await;
    let mut d = deps(uow.clone());
    d.files = Arc::new(jt_testkit::fakes::files::MemoryFiles::default());
    let mut r = uow.tenant(f.ws).await.unwrap();
    let approved = r.strategy().current_approved().await.unwrap().unwrap();
    drop(r);
    let human = Ctx {
        workspace_id: f.ws,
        actor: approved.created_by,
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let jt_ledger::Actor::Human { user_id } = human.actor.clone() else {
        panic!("the fixture's strategy is a human's")
    };
    let connection_id = jt_tenancy::AgentConnectionId::new_v7();
    let agent = Ctx {
        actor: jt_ledger::Actor::Agent {
            user_id,
            connection_id,
        },
        ..human.clone()
    };
    let file = files::file_upload(
        &d,
        &agent,
        serde_json::from_value(
            serde_json::json!({"request_key":"logo","filename":"logo.png",
            "mime":"image/png","content":{"kind":"bytes_base64","data":"iVBORw0KGgo="}}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    let set = render::brand_set(
        &d,
        &agent,
        serde_json::from_value(serde_json::json!({"tokens":{"background":"#f5f5f3",
            "ink":"#171a1f","accent":"#f2b83c","muted":"#555b66",
            "heading_font":"bricolage_grotesque","body_font":"figtree"},
            "expected_revision":0,"logo":{"file_id":file.id,"origin":{"kind":"real"}}}))
        .unwrap(),
    )
    .await
    .unwrap();
    let logo = set.tokens.logo_material_id.unwrap();
    let mut r = uow.tenant(f.ws).await.unwrap();
    let kept = r
        .studio_materials()
        .get_material(logo)
        .await
        .unwrap()
        .unwrap();
    assert!(kept.brand_logo);
    assert_eq!(kept.file_id, file.id);
    drop(r);
    library::material_delete(
        &d,
        &human,
        serde_json::from_value(
            serde_json::json!({"material_id":logo,"expected_revision":1,"confirm":true}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
}

/// What waits is read by every open panel and every agent's check-in: it stands behind nobody's
/// change of the policy or of the Studio's controls.
#[tokio::test]
async fn pending_work_is_read_while_the_policy_and_the_controls_are_being_changed() {
    let db = TestDb::new().await;
    let uow = Arc::new(PgUnitOfWork::new(db.pool.clone()));
    let f = ready(uow.as_ref()).await;
    let d = deps(uow.clone());
    let mut change = uow.tenant(f.ws).await.unwrap();
    let approved = change.strategy().current_approved().await.unwrap().unwrap();
    change.workspace_policy().get().await.unwrap();
    change.studio_control().lock_control().await.unwrap();
    let ctx = Ctx {
        workspace_id: f.ws,
        actor: approved.created_by.clone(),
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let read = jt_app::usecases::work::pending(&d, &ctx);
    tokio::time::timeout(std::time::Duration::from_secs(10), read)
        .await
        .expect("waits for no one")
        .unwrap();
}

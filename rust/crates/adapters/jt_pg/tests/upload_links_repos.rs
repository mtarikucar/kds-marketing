//! `0075_studio_upload_links` through the platform bundle: insert, count a key's live links,
//! take one once (deleted as it is read), purge what expired; a taken token hash is refused; and
//! a workspace's bundle sees only its own links (row-level security).

use std::collections::BTreeSet;

use jt_app::ports::files::UploadLinkRow;
use jt_app::ports::{ApiKeyRow, ApiKeyStatus, UnitOfWork};
use jt_pg::{PgUnitOfWork, TenantTx};
use jt_tenancy::{AgentConnectionId, ApiKeyId, UserId, WorkspaceId};
use jt_testkit::TestDb;
use jt_testkit::fakes::FIXED_NOW;
use time::{Duration, OffsetDateTime};

async fn key(uow: &PgUnitOfWork, ws: WorkspaceId, by: UserId, n: u128) -> ApiKeyId {
    let id = ApiKeyId(uuid::Uuid::from_u128(n));
    let mut t = uow.tenant(ws).await.unwrap();
    t.api_keys()
        .insert(ApiKeyRow {
            id,
            workspace_id: ws,
            name: "Agent".into(),
            prefix: "jt_live_abcd".into(),
            key_hash: format!("hash-{n}"),
            scopes: BTreeSet::new(),
            issued_by: by,
            status: ApiKeyStatus::Active,
            created_at: FIXED_NOW,
            scopes_at: None,
            last_used_at: None,
            revoked_at: None,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    id
}

fn link(
    n: u128,
    ws: WorkspaceId,
    key: ApiKeyId,
    hash: &str,
    expires_at: OffsetDateTime,
) -> UploadLinkRow {
    UploadLinkRow {
        id: uuid::Uuid::from_u128(n),
        workspace_id: ws,
        token_hash: hash.into(),
        api_key_id: key,
        connection_id: AgentConnectionId(uuid::Uuid::from_u128(1000 + n)),
        request_key: format!("k{n}"),
        filename: "a.png".into(),
        mime: "image/png".into(),
        created_at: FIXED_NOW,
        expires_at,
    }
}

#[tokio::test]
async fn upload_links_round_trip() {
    let db = TestDb::new().await;
    let (ws, owner) = db.seed_workspace("links").await;
    let (other, other_owner) = db.seed_workspace("links-other").await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let mine = key(&uow, ws, owner, 1).await;
    let theirs = key(&uow, other, other_owner, 2).await;
    let later = FIXED_NOW + Duration::minutes(15);
    let soon = FIXED_NOW + Duration::seconds(1);

    let mut p = uow.platform().await.unwrap();
    p.upload_link_insert(link(1, ws, mine, "h1", later))
        .await
        .unwrap();
    p.upload_link_insert(link(2, ws, mine, "h2", soon))
        .await
        .unwrap();
    p.upload_link_insert(link(3, other, theirs, "h3", later))
        .await
        .unwrap();
    p.commit().await.unwrap();

    let mut p = uow.platform().await.unwrap();
    assert!(
        p.upload_link_insert(link(4, ws, mine, "h1", later))
            .await
            .is_err(),
        "a taken token hash"
    );
    drop(p);

    // Row-level security: a workspace's bundle sees its own links only.
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    let seen: i64 = sqlx::query_scalar("select count(*) from studio_upload_links")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(seen, 2);
    drop(tx);

    let mut p = uow.platform().await.unwrap();
    assert_eq!(p.upload_links_live(mine, FIXED_NOW).await.unwrap(), 2);
    assert_eq!(
        p.upload_links_live(mine, FIXED_NOW + Duration::seconds(2))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        p.upload_link_take("h1").await.unwrap(),
        Some(link(1, ws, mine, "h1", later))
    );
    assert_eq!(p.upload_link_take("h1").await.unwrap(), None, "taken once");
    assert_eq!(p.upload_link_take("nope").await.unwrap(), None);
    assert_eq!(
        p.upload_links_purge(FIXED_NOW + Duration::seconds(2))
            .await
            .unwrap(),
        1
    );
    assert_eq!(p.upload_link_take("h2").await.unwrap(), None);
    assert_eq!(p.upload_links_live(theirs, FIXED_NOW).await.unwrap(), 1);
    p.commit().await.unwrap();
}

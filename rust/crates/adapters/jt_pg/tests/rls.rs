//! Row-level security: a tenant transaction sees and writes only its own workspace's rows.

use jt_pg::{PlatformTx, TenantTx};
use jt_tenancy::WorkspaceId;
use jt_testkit::TestDb;
use uuid::Uuid;

#[tokio::test]
async fn the_app_role_is_not_a_superuser_and_cannot_bypass_rls() {
    let db = TestDb::new().await;
    let bypass: bool = sqlx::query_scalar(
        "select rolsuper or rolbypassrls from pg_roles where rolname = current_user",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(!bypass, "RLS tests must run as a role that RLS binds");
}

#[tokio::test]
async fn tenant_tx_sees_only_its_workspace() {
    let db = TestDb::new().await;
    let (a, _) = db.seed_workspace("a").await;
    let (b, _) = db.seed_workspace("b").await;

    let mut tx = TenantTx::begin(&db.pool, a).await.unwrap();
    let n: i64 = sqlx::query_scalar("select count(*) from roles")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(n, 3); // only a's three system roles
    let n: i64 = sqlx::query_scalar("select count(*) from workspaces")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(n, 1);
    let seen: Uuid = sqlx::query_scalar("select id from workspaces")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(seen, a.as_uuid());
    let n: i64 = sqlx::query_scalar("select count(*) from memberships")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(n, 1);
    tx.rollback().await.unwrap();

    let mut p = PlatformTx::begin(&db.pool).await.unwrap();
    let n: i64 = sqlx::query_scalar("select count(*) from roles")
        .fetch_one(p.conn())
        .await
        .unwrap();
    assert_eq!(n, 6);
    let n: i64 = sqlx::query_scalar("select count(*) from workspaces where id = $1")
        .bind(b.as_uuid())
        .fetch_one(p.conn())
        .await
        .unwrap();
    assert_eq!(n, 1);
    p.rollback().await.unwrap();
}

#[tokio::test]
async fn tenant_tx_cannot_insert_for_another_workspace() {
    let db = TestDb::new().await;
    let (a, _) = db.seed_workspace("a").await;
    let (b, _) = db.seed_workspace("b").await;
    let insert_role = "insert into roles (id, workspace_id, key, name, permissions) \
                       values ($1, $2, $3, 'Custom', array['workspace.read'])";

    // Control: its own workspace is accepted.
    let mut tx = TenantTx::begin(&db.pool, a).await.unwrap();
    sqlx::query(insert_role)
        .bind(Uuid::now_v7())
        .bind(a.as_uuid())
        .bind("custom_a")
        .execute(tx.conn())
        .await
        .unwrap();

    let err = sqlx::query(insert_role)
        .bind(Uuid::now_v7())
        .bind(b.as_uuid())
        .bind("custom_b")
        .execute(tx.conn())
        .await
        .unwrap_err();
    let db_err = err.as_database_error().expect("a database error");
    assert_eq!(db_err.code().as_deref(), Some("42501"), "{db_err}");
    assert!(db_err.message().contains("row-level security"), "{db_err}");
    tx.rollback().await.unwrap();

    // Nor can it move one of its rows into another workspace.
    let mut tx = TenantTx::begin(&db.pool, a).await.unwrap();
    let err = sqlx::query("update roles set workspace_id = $1 where key = 'rep'")
        .bind(b.as_uuid())
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("row-level security"), "{err}");
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn without_setting_no_rows_are_visible() {
    let db = TestDb::new().await;
    let (a, _) = db.seed_workspace("a").await;

    // A tenant transaction on the pool leaves `app.workspace_id` reset to '' on its connection.
    let mut tx = TenantTx::begin(&db.pool, a).await.unwrap();
    let n: i64 = sqlx::query_scalar("select count(*) from roles")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(n, 3);
    tx.commit().await.unwrap();

    for table in [
        "roles",
        "memberships",
        "api_keys",
        "agent_connections",
        "ledger_entries",
        "workspaces",
    ] {
        let n: i64 = sqlx::query_scalar(&format!("select count(*) from {table}"))
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{table} is visible without a workspace in scope");
    }
}

#[tokio::test]
async fn ledger_is_append_only() {
    let db = TestDb::new().await;
    let (a, _) = db.seed_workspace("a").await;

    let mut p = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into ledger_entries (workspace_id, at, actor_kind, actor_component, action) \
         values ($1, now(), 'system', 'test', 'test.append')",
    )
    .bind(a.as_uuid())
    .execute(p.conn())
    .await
    .unwrap();
    p.commit().await.unwrap();

    let mut p = PlatformTx::begin(&db.pool).await.unwrap();
    let err = sqlx::query("update ledger_entries set action = 'test.changed'")
        .execute(p.conn())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"), "{err}");
    p.rollback().await.unwrap();

    let mut p = PlatformTx::begin(&db.pool).await.unwrap();
    let err = sqlx::query("delete from ledger_entries")
        .execute(p.conn())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"), "{err}");
    p.rollback().await.unwrap();

    let mut tx = TenantTx::begin(&db.pool, a).await.unwrap();
    let action: String = sqlx::query_scalar("select action from ledger_entries")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(action, "test.append");
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn tenant_tx_inside_platform_tx_is_still_scoped() {
    let db = TestDb::new().await;
    let (a, _) = db.seed_workspace("a").await;
    db.seed_workspace("b").await;

    let mut p = PlatformTx::begin(&db.pool).await.unwrap();
    let count_roles = "select count(*) from roles";
    let n: i64 = sqlx::query_scalar(count_roles)
        .fetch_one(p.conn())
        .await
        .unwrap();
    assert_eq!(n, 6);

    // Nested (a savepoint on the platform transaction's connection): only a's rows.
    let mut t = TenantTx::begin(p.conn(), a).await.unwrap();
    let n: i64 = sqlx::query_scalar(count_roles)
        .fetch_one(t.conn())
        .await
        .unwrap();
    assert_eq!(n, 3, "a tenant transaction must not inherit app.platform");
    t.rollback().await.unwrap();

    // Rolling back to the savepoint restores the platform scope.
    let n: i64 = sqlx::query_scalar(count_roles)
        .fetch_one(p.conn())
        .await
        .unwrap();
    assert_eq!(n, 6);
    p.rollback().await.unwrap();
}

/// A room (migration 0110) reads the people of its business and can change, take over or remove
/// none of them; of the business's records it sees nothing, nor the business the room's, and two
/// rooms see nothing of each other.
#[tokio::test]
async fn a_room_reads_its_business_people_and_changes_nothing_there() {
    let db = TestDb::new().await;
    let (home, _) = db.seed_workspace("home").await;
    let (elsewhere, _) = db.seed_workspace("elsewhere").await;
    let rooms = [WorkspaceId::new_v7(), WorkspaceId::new_v7()];
    for (n, room) in rooms.iter().enumerate() {
        let mut tx = TenantTx::begin(&db.pool, *room).await.unwrap();
        sqlx::query(
            "insert into workspaces (id, name, slug, status, parent_id, module_id, business_name) \
             values ($1, $2, $2, 'active', $3, 'inbox', 'Home')",
        )
        .bind(room.as_uuid())
        .bind(format!("room-{n}"))
        .bind(home.as_uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query("insert into people (id, workspace_id, display_name, first_touch, created_at, updated_at) values ($1, $2, 'Ada', '{\"source\":\"import\"}', now(), now())")
            .bind(Uuid::now_v7())
            .bind(room.as_uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let count = async |ws: WorkspaceId, sql: &'static str| -> i64 {
        let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
        let n = sqlx::query_scalar(sql).fetch_one(tx.conn()).await.unwrap();
        tx.rollback().await.unwrap();
        n
    };
    for room in rooms {
        assert_eq!(count(room, "select count(*) from people").await, 1);
        assert_eq!(count(room, "select count(*) from workspaces").await, 1);
        assert_eq!(count(room, "select count(*) from memberships").await, 1);
        assert_eq!(count(room, "select count(*) from roles").await, 3);
    }
    assert_eq!(count(home, "select count(*) from people").await, 0);
    assert_eq!(count(home, "select count(*) from workspaces").await, 3);
    assert_eq!(count(elsewhere, "select count(*) from workspaces").await, 1);

    for sql in [
        "update roles set name = 'Other'",
        "update roles set workspace_id = current_setting('app.workspace_id')::uuid",
        "update memberships set workspace_id = current_setting('app.workspace_id')::uuid",
        "insert into roles (id, workspace_id, key, name, permissions, is_system) values \
         (gen_random_uuid(), current_setting('app.workspace_id')::uuid, 'own', 'Own', '{}', false)",
    ] {
        assert_eq!(refusal(&db, rooms[0], sql).await, "42501", "{sql}");
    }
    // It stays where it was opened, and a business never becomes a room.
    for (ws, sql) in [
        (rooms[0], "update workspaces set module_id = 'ads'"),
        (
            home,
            "update workspaces set parent_id = (select id from workspaces where parent_id is not null limit 1), \
             module_id = 'ads', business_name = 'X' where parent_id is null",
        ),
    ] {
        assert_eq!(refusal(&db, ws, sql).await, "23514", "{sql}");
    }
    let mut tx = TenantTx::begin(&db.pool, rooms[0]).await.unwrap();
    let gone = sqlx::query("delete from memberships")
        .execute(tx.conn())
        .await;
    assert_eq!(gone.unwrap().rows_affected(), 0);
}

/// The SQLSTATE `sql` is refused with in `ws`.
async fn refusal(db: &TestDb, ws: WorkspaceId, sql: &'static str) -> String {
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    let err = sqlx::query(sql).execute(tx.conn()).await.unwrap_err();
    tx.rollback().await.unwrap();
    let code = err.as_database_error().and_then(|e| e.code());
    code.unwrap_or_else(|| panic!("{sql}: {err}")).into_owned()
}

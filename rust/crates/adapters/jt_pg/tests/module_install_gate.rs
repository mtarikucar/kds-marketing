//! Whether a module is installed, answered from `workspace_modules` (design
//! 2026-11-10-uc-modul-ve-panel-iskeleti-design.md S25).
use jt_app::gate::StrategyGate;
use jt_pg::{PgStrategyGate, TenantTx};
use jt_testkit::TestDb;
use serde_json::json;

const STUDIO_MODULES: [&str; 4] = ["content", "social", "ads", "materials"];

async fn set_registry(db: &TestDb, ws: jt_tenancy::WorkspaceId, data: serde_json::Value) {
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query(
        "insert into workspace_modules (workspace_id, data) values ($1, $2) \
         on conflict (workspace_id) do update set data = excluded.data",
    )
    .bind(ws.as_uuid())
    .bind(data)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn entry(id: &str, installed: bool) -> serde_json::Value {
    json!({
        "blueprint": {"id": id, "name": id, "description": "", "version": "1.0",
                      "requirements": [], "workflow": [], "builtin": true},
        "installed": installed, "required": false,
        "config": {"brief": "", "agent_ids": [], "capability_ids": []}, "revision": 2
    })
}

#[tokio::test]
async fn a_module_is_installed_by_the_registry_of_its_own_workspace() {
    let db = TestDb::new().await;
    let gate = PgStrategyGate::new(db.pool.clone());
    let (a, _) = db.seed_new_workspace("install-a").await;
    let (b, _) = db.seed_new_workspace("install-b").await;

    // No registry row: the strategy and nothing else.
    assert!(gate.module_installed(a, "strategy").await.unwrap());
    for module in STUDIO_MODULES {
        assert!(!gate.module_installed(a, module).await.unwrap(), "{module}");
    }

    // A registry from before the split: every builtin module, in that workspace only.
    set_registry(&db, a, json!({"legacy": true, "modules": []})).await;
    for module in STUDIO_MODULES {
        assert!(gate.module_installed(a, module).await.unwrap(), "{module}");
        assert!(!gate.module_installed(b, module).await.unwrap(), "{module}");
    }

    // A removed module is not installed, the library like any other, whatever else reads it.
    set_registry(
        &db,
        a,
        json!({"legacy": true, "modules": [entry("ads", false), entry("materials", false)]}),
    )
    .await;
    assert!(!gate.module_installed(a, "ads").await.unwrap());
    assert!(gate.module_installed(a, "social").await.unwrap());
    assert!(!gate.module_installed(a, "materials").await.unwrap());

    // Installed one by one in a workspace that started with the strategy only.
    set_registry(
        &db,
        b,
        json!({"legacy": false, "modules": [entry("content", true), entry("materials", false)]}),
    )
    .await;
    assert!(gate.module_installed(b, "content").await.unwrap());
    assert!(!gate.module_installed(b, "materials").await.unwrap());
    assert!(!gate.module_installed(b, "social").await.unwrap());
    assert!(!gate.module_installed(b, "ads").await.unwrap());
}

/// The design module is newer than the registry: a workspace from before it does not have it
/// until it installs it, and one workspace's installation is not another's.
#[tokio::test]
async fn the_design_module_is_installed_only_where_a_workspace_installed_it() {
    let db = TestDb::new().await;
    let gate = PgStrategyGate::new(db.pool.clone());
    let (a, _) = db.seed_new_workspace("design-a").await;
    let (b, _) = db.seed_new_workspace("design-b").await;

    // No registry row, and a registry from before the split: not installed.
    assert!(!gate.module_installed(a, "design").await.unwrap());
    set_registry(&db, a, json!({"legacy": true, "modules": []})).await;
    assert!(!gate.module_installed(a, "design").await.unwrap());
    // The legacy flag still installs the modules that were there before it.
    assert!(gate.module_installed(a, "content").await.unwrap());

    // Installed in one workspace: there and nowhere else; it brings no other module with it.
    set_registry(
        &db,
        b,
        json!({"legacy": false, "modules": [entry("design", true)]}),
    )
    .await;
    assert!(gate.module_installed(b, "design").await.unwrap());
    assert!(!gate.module_installed(a, "design").await.unwrap());
    for module in STUDIO_MODULES {
        assert!(!gate.module_installed(b, module).await.unwrap(), "{module}");
    }
    assert!(
        gate.missing_capabilities(b, "design")
            .await
            .unwrap()
            .is_empty()
    );

    // Several modules at once answer as each does alone; the knowledge base is never removed.
    let asked = ["design", "ads", "outreach", "strategy", "no-such-module"];
    let states = gate.module_states(b, &asked).await.unwrap();
    assert_eq!(states.len(), asked.len());
    for (module, state) in asked.iter().zip(states) {
        let installed = gate.module_installed(b, module).await.unwrap();
        assert_eq!(state.installed, installed, "{module}");
        let missing = gate.missing_capabilities(b, module).await.unwrap();
        assert_eq!(state.missing, missing, "{module}");
    }

    // Removed again: not installed.
    set_registry(
        &db,
        b,
        json!({"legacy": false, "modules": [entry("design", false)]}),
    )
    .await;
    assert!(!gate.module_installed(b, "design").await.unwrap());
}

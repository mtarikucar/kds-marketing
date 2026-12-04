//! The content studio's store on PostgreSQL (`0058_content_studio`, design 2026-11-29 "İçerik
//! üretim stüdyosu" §13.1, §14.1): the repository contracts (`jt_testkit::studio_edit_contract`),
//! the append-only log and the fixed finished run (triggers), the tables' own checks, forced RLS
//! for an ordinary role, and the migration's guarded down, twice.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::studio_runs::{RunActor, RunStatus};
use jt_pg::{PgUnitOfWork, TenantTx};
use jt_studio::edit::{AreaMaterials, Command, EditActor, ItemId};
use jt_testkit::TestDb;
use jt_testkit::fakes::FIXED_NOW;
use jt_testkit::studio_edit_contract as contract;
use sqlx::PgPool;
use uuid::Uuid;

const UP: &str = include_str!("../../../../migrations/0058_content_studio.up.sql");
const DOWN: &str = include_str!("../../../../migrations/0058_content_studio.down.sql");

const TABLES: [&str; 5] = [
    "studio_edits",
    "studio_edit_log",
    "studio_runs",
    "studio_models",
    "studio_model_settings",
];

fn uow(db: &TestDb) -> Arc<PgUnitOfWork> {
    Arc::new(PgUnitOfWork::new(db.pool.clone()))
}

#[tokio::test]
async fn edit_documents_follow_their_revision() {
    let db = TestDb::new().await;
    contract::edit_documents_follow_their_revision(uow(&db)).await;
}

#[tokio::test]
async fn the_edit_log_is_written_once_per_revision() {
    let db = TestDb::new().await;
    contract::the_edit_log_is_written_once_per_revision(uow(&db)).await;
}

#[tokio::test]
async fn runs_are_finished_once() {
    let db = TestDb::new().await;
    contract::runs_are_finished_once(uow(&db)).await;
}

#[tokio::test]
async fn models_and_their_settings() {
    let db = TestDb::new().await;
    contract::models_and_their_settings(uow(&db)).await;
}

#[tokio::test]
async fn rows_are_workspace_scoped() {
    let db = TestDb::new().await;
    contract::rows_are_workspace_scoped(uow(&db)).await;
}

/// Runs `sql` as one simple query (a transaction of its own), answering the server's error.
async fn try_sql(pool: &PgPool, sql: &str) -> Result<(), String> {
    sqlx::raw_sql(sql)
        .execute(pool)
        .await
        .map(drop)
        .map_err(|e| e.to_string())
}

async fn table_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "select count(*) from pg_tables where schemaname = 'public' and tablename <> '_sqlx_migrations'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A workspace with an area, a document of it and its first log row, and an agent's run that
/// is finished and one still running.
async fn seeded(db: &TestDb, name: &str) -> (jt_tenancy::WorkspaceId, Uuid) {
    let (ws, _) = db.seed_workspace(name).await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let area = contract::area(&uow, ws).await;
    let doc = contract::record(area);
    let mut t = uow.tenant(ws).await.unwrap();
    t.studio_edits().save_edit(&doc, None).await.unwrap();
    t.studio_edits()
        .append_edit_log(&contract::log_row(doc.id, 1))
        .await
        .unwrap();
    let done = contract::run(area, 0);
    let done = contract::finished(&done, RunStatus::Done, None, 1);
    t.studio_runs().insert_run(&done).await.unwrap();
    t.studio_runs()
        .insert_run(&contract::run(area, 2))
        .await
        .unwrap();
    t.commit().await.unwrap();
    (ws, area)
}

/// Runs `sql` in `tx` under a savepoint, expecting a trigger to refuse it.
async fn refuses(tx: &mut TenantTx<'_>, sql: &str) {
    sqlx::query("savepoint s").execute(tx.conn()).await.unwrap();
    let e = sqlx::query(sql).execute(tx.conn()).await.unwrap_err();
    assert!(
        e.to_string().contains("append-only") || e.to_string().contains("never changes"),
        "{sql}: {e}"
    );
    sqlx::query("rollback to savepoint s")
        .execute(tx.conn())
        .await
        .unwrap();
}

/// The log's one redaction is exactly `jt_studio::edit::redact_commands` of its commands (0059):
/// the texts go, and a redaction that also moves a time, whatever writes it, is refused.
#[tokio::test]
async fn a_redaction_takes_out_texts_and_nothing_else() {
    let db = TestDb::new().await;
    let (ws, area) = seeded(&db, "studio-redact-texts").await;
    let pg = PgUnitOfWork::new(db.pool.clone());
    let mut t = pg.tenant(ws).await.unwrap();
    let doc = t.studio_edits().edit_of_area(area).await.unwrap().unwrap();
    let commands = vec![
        serde_json::json!({"op": "caption_edit", "target": {"kind": "cue", "id": "k1"},
                           "text": "Merhaba", "expect": "Selam"}),
        serde_json::json!({"op": "plan", "base": {
            "items": [{"id": "c1", "label": "Açılış", "in_ms": 0, "out_ms": 4000}],
            "captions": [{"id": "k1", "start_ms": 0, "end_ms": 900, "text": "Selam"}]}}),
    ];
    t.studio_edits()
        .append_edit_log(&jt_app::ports::studio_edits::EditLogRow {
            commands: commands.clone(),
            ..contract::log_row(doc.id, 2)
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    let redacted = jt_studio::edit::redact_commands(&commands);
    assert_eq!(redacted[1]["base"]["captions"][0]["text"], "");
    let mut moved = redacted.clone();
    moved[1]["base"]["captions"][0]["start_ms"] = serde_json::json!(100);
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    let update = "update studio_edit_log set commands = $1, redacted_at = now() where revision = 2";
    sqlx::query("savepoint s").execute(tx.conn()).await.unwrap();
    let e = sqlx::query(update)
        .bind(serde_json::json!(moved))
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert!(e.to_string().contains("append-only"), "{e}");
    sqlx::query("rollback to savepoint s")
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(update)
        .bind(serde_json::json!(redacted))
        .execute(tx.conn())
        .await
        .unwrap();
}

/// The log is append-only and a finished run never changes, whatever writes them, but for one
/// redaction each (a person's erasure); a running run may still be finished.
#[tokio::test]
async fn the_log_and_a_finished_run_are_fixed() {
    let db = TestDb::new().await;
    let (ws, _) = seeded(&db, "studio-fixed").await;
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    let refused = [
        "update studio_edit_log set duration_ms = 1",
        "delete from studio_edit_log",
        // A redaction changes the commands alone.
        "update studio_edit_log set redacted_at = now(), duration_ms = 1",
        "update studio_runs set summary = 'changed' where status <> 'running'",
        "delete from studio_runs where status <> 'running'",
        // A redaction clears the prompt, settings and summary, and nothing else.
        "update studio_runs set redacted_at = now() where status <> 'running'",
        "update studio_runs set prompt = null, params = null, summary = null, \
         redacted_at = now(), tool = 'other' where status <> 'running'",
        // A redaction changes the commands' texts and nothing else (0059): not an op, an item,
        // a number or a field's presence.
        "update studio_edit_log set commands = '[{\"op\": \"move\", \"item\": \"c1\", \
         \"in_ms\": 100}]', redacted_at = now()",
        "update studio_edit_log set commands = '[{\"op\": \"trim\", \"item\": \"c1\"}]', \
         redacted_at = now()",
        "update studio_edit_log set commands = '[{\"op\": \"trim\", \"item\": \"c1\", \
         \"in_ms\": 200}]', redacted_at = now()",
        "update studio_edit_log set commands = '[{\"op\": \"trim\", \"item\": \"c2\", \
         \"in_ms\": 100}]', redacted_at = now()",
    ];
    for sql in refused {
        refuses(&mut tx, sql).await;
    }
    // The redactions go through, once (the row holds no text: its commands stay as they are).
    sqlx::query(
        "update studio_edit_log set commands = '[{\"op\": \"trim\", \"item\": \"c1\", \
         \"in_ms\": 100}]', redacted_at = now()",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "update studio_runs set prompt = null, params = null, summary = null, \
         redacted_at = now() where status <> 'running'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    for sql in [
        "update studio_edit_log set redacted_at = now()",
        "update studio_runs set redacted_at = now() where status <> 'running'",
        "delete from studio_edit_log",
    ] {
        refuses(&mut tx, sql).await;
    }
    // A running run redacted keeps no prompt, settings or summary (0059's check), and its
    // redaction is never undone (the trigger), finished or not.
    sqlx::query(
        "update studio_runs set prompt = null, params = null, summary = null, \
         redacted_at = now() where workspace_id = $1 and status = 'running'",
    )
    .bind(ws.as_uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("savepoint s").execute(tx.conn()).await.unwrap();
    let e = sqlx::query("update studio_runs set prompt = 'back' where status = 'running'")
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert!(e.to_string().contains("studio_runs_redacted_rule"), "{e}");
    sqlx::query("rollback to savepoint s")
        .execute(tx.conn())
        .await
        .unwrap();
    refuses(
        &mut tx,
        "update studio_runs set redacted_at = null where status = 'running'",
    )
    .await;
    let changed = sqlx::query(
        "update studio_runs set status = 'failed', finished_at = now(), revision = 2 \
         where workspace_id = $1 and status = 'running'",
    )
    .bind(ws.as_uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
}

/// What the application checks, the tables check too.
#[tokio::test]
async fn the_tables_hold_their_rules() {
    let db = TestDb::new().await;
    let (ws, area) = seeded(&db, "studio-rules").await;
    // An area without a document, for the checks of a document's own row.
    let bare = contract::area(&PgUnitOfWork::new(db.pool.clone()), ws).await;
    let ws = ws.as_uuid();
    let edit_of = |project: Uuid| {
        format!(
            "insert into studio_edits (workspace_id, id, project_id, kind, revision, \
             base_number, data, created_at, updated_at) \
             values ('{ws}', '{}', '{project}', 'video', 1, 0, ",
            Uuid::now_v7()
        )
    };
    let (edit, edit_bare) = (edit_of(area), edit_of(bare));
    let run = format!(
        "insert into studio_runs (workspace_id, id, project_id, node, actor, \
         agent_connection_id, tool, status, inputs, outputs, request_key, started_at, \
         finished_at, revision) values ('{ws}', '{}', '{area}', ",
        Uuid::now_v7()
    );
    for (what, sql) in [
        (
            "a second document for the area",
            format!("{edit}'{{\"revision\": 1, \"kind\": \"video\"}}', now(), now())"),
        ),
        (
            "a revision the document does not say",
            format!("{edit_bare}'{{\"revision\": 2, \"kind\": \"video\"}}', now(), now())"),
        ),
        (
            "a kind the document does not say",
            format!("{edit_bare}'{{\"revision\": 1, \"kind\": \"photo\"}}', now(), now())"),
        ),
        (
            "a base number the document does not say",
            format!(
                "{edit_bare}'{{\"revision\": 1, \"kind\": \"video\", \"base\": {{\"number\": 3}}}}', now(), now())"
            ),
        ),
        (
            "a document past its size",
            format!(
                "{edit_bare}jsonb_build_object('revision', 1, 'kind', 'video', 'pad', repeat('x', 800000)), now(), now())"
            ),
        ),
        (
            "a node a run is never at",
            format!(
                "{run}'publish', 'agent', '{}', 'tool', 'done', '{{}}', '{{}}', 'k1', now(), now(), 1)",
                Uuid::now_v7()
            ),
        ),
        (
            "a running run with an end",
            format!(
                "{run}'edit', 'agent', '{}', 'tool', 'running', '{{}}', '{{}}', 'k2', now(), now(), 1)",
                Uuid::now_v7()
            ),
        ),
        (
            "an agent's run with no connection",
            format!(
                "{run}'edit', 'agent', null, 'tool', 'done', '{{}}', '{{}}', 'k3', now(), now(), 1)"
            ),
        ),
        (
            "a cost past the cap",
            format!(
                "insert into studio_runs (workspace_id, id, project_id, node, actor, \
                 agent_connection_id, tool, status, inputs, outputs, request_key, started_at, \
                 finished_at, revision, cost_minor, currency, cost_basis) values ('{ws}', '{}', \
                 '{area}', 'edit', 'agent', '{}', 'tool', 'done', '{{}}', '{{}}', 'k4', now(), \
                 now(), 1, 1000000000001, 'USD', 'declared')",
                Uuid::now_v7(),
                Uuid::now_v7()
            ),
        ),
    ] {
        let mut tx = TenantTx::begin(&db.pool, jt_tenancy::WorkspaceId::from(ws))
            .await
            .unwrap();
        assert!(
            sqlx::query(&sql).execute(tx.conn()).await.is_err(),
            "{what} was taken"
        );
    }
    // The same statements, well formed, are taken: the refusals above are the rules'.
    let mut tx = TenantTx::begin(&db.pool, jt_tenancy::WorkspaceId::from(ws))
        .await
        .unwrap();
    for sql in [
        format!(
            "{edit_bare}'{{\"revision\": 1, \"kind\": \"video\", \"base\": {{\"number\": 0}}}}', now(), now())"
        ),
        format!(
            "{run}'edit', 'agent', '{}', 'tool', 'done', '{{}}', '{{}}', 'k9', now(), now(), 1)",
            Uuid::now_v7()
        ),
    ] {
        sqlx::query(&sql)
            .execute(tx.conn())
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    drop(tx);
    // A model's kinds come from the closed list; its price is all set or none.
    let (_, user) = db.seed_workspace("studio-rules-key").await;
    let key = Uuid::now_v7();
    let mut tx = TenantTx::begin(&db.pool, jt_tenancy::WorkspaceId::from(ws))
        .await
        .unwrap();
    sqlx::query(
        "insert into api_keys (id, workspace_id, name, prefix, key_hash, scopes, issued_by, \
         status) values ($1, $2, 'agent', 'jt', $3, '{}', $4, 'active')",
    )
    .bind(key)
    .bind(ws)
    .bind(format!("hash-{key}"))
    .bind(user.as_uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (what, kinds, price, taken) in [
        ("an unknown kind", "{text,dance}", "null, null, null", false),
        ("no kind", "{}", "null, null, null", false),
        (
            "a price without its unit",
            "{text}",
            "5, 'USD', null",
            false,
        ),
        (
            "a price past the cap",
            "{text}",
            "1000000000001, 'USD', 'second'",
            false,
        ),
        (
            "a well-formed model",
            "{text,voice}",
            "5, 'USD', '1k_chars'",
            true,
        ),
    ] {
        let mut tx = TenantTx::begin(&db.pool, jt_tenancy::WorkspaceId::from(ws))
            .await
            .unwrap();
        let sql = format!(
            "insert into studio_models (workspace_id, id, api_key_id, key, label, provider, \
             kinds, price_minor, price_currency, price_unit, status, declared_at, updated_at) \
             values ('{ws}', '{}', '{key}', 'm', 'M', 'P', '{kinds}', {price}, 'live', now(), now())",
            Uuid::now_v7()
        );
        assert_eq!(
            sqlx::query(&sql).execute(tx.conn()).await.is_ok(),
            taken,
            "{what}"
        );
    }
}

/// An ordinary role sees its workspace's rows only, and every table forces RLS.
#[tokio::test]
async fn rls_binds_an_ordinary_role() {
    let db = TestDb::new().await;
    let (ws, _) = seeded(&db, "studio-rls").await;
    let (other, _) = db.seed_workspace("studio-rls-other").await;
    for (who, expected) in [(ws, true), (other, false)] {
        let mut tx = TenantTx::begin(&db.pool, who).await.unwrap();
        for table in ["studio_edits", "studio_edit_log", "studio_runs"] {
            let n: i64 = sqlx::query_scalar(&format!("select count(*) from {table}"))
                .fetch_one(tx.conn())
                .await
                .unwrap();
            assert_eq!(n > 0, expected, "{table} as {who}");
        }
    }
    for table in TABLES {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
    }
    jt_pg::recovery::check_rls(&db.pool).await.unwrap();
}

/// The down refuses while a document holds a person's override or own render, while a run
/// records a person's own work, and while the workspace chose default models, changing nothing;
/// otherwise it drops the five tables, twice, and the up brings them back, twice.
#[tokio::test]
async fn the_down_keeps_a_persons_work_and_round_trips() {
    // A person's override.
    let db = TestDb::new().await;
    let (ws, area) = seeded(&db, "studio-down-override").await;
    let all = table_count(&db.pool).await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let mut doc = contract::record(area);
    doc.project_id = contract::area(&uow, ws).await;
    doc.document
        .apply(
            &EditActor::Person {
                user_id: jt_tenancy::UserId::new_v7(),
            },
            FIXED_NOW,
            1,
            vec![Command::Remove {
                item: ItemId::new("c2"),
                expect: Some(serde_json::json!(false)),
            }],
            &AreaMaterials::new(
                doc.document
                    .base
                    .iter()
                    .flat_map(|b| &b.items)
                    .filter_map(|i| i.material_id)
                    .map(|m| (m, jt_studio::edit::Medium::Video)),
            ),
        )
        .unwrap();
    assert!(!doc.document.overrides.is_empty());
    doc.document.revision = 1;
    let mut t = uow.tenant(ws).await.unwrap();
    t.studio_edits().save_edit(&doc, None).await.unwrap();
    t.commit().await.unwrap();
    let e = try_sql(&db.pool, DOWN).await.unwrap_err();
    assert!(e.contains("down refused") && e.contains("person"), "{e}");
    assert_eq!(table_count(&db.pool).await, all, "nothing dropped");

    // A person's run.
    let db = TestDb::new().await;
    let (ws, area) = seeded(&db, "studio-down-person").await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let (_, user) = db.seed_workspace("studio-down-person-user").await;
    let person = jt_app::ports::studio_runs::RunRow {
        actor: RunActor::Person,
        agent_connection_id: None,
        api_key_id: None,
        user_id: Some(user),
        tool: "upload".into(),
        ..contract::finished(&contract::run(area, 3), RunStatus::Done, None, 3)
    };
    let mut t = uow.tenant(ws).await.unwrap();
    t.studio_runs().insert_run(&person).await.unwrap();
    t.commit().await.unwrap();
    let e = try_sql(&db.pool, DOWN).await.unwrap_err();
    assert!(e.contains("down refused") && e.contains("person"), "{e}");

    // A person's own render.
    let db = TestDb::new().await;
    let (ws, _) = seeded(&db, "studio-down-render").await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let mut doc = contract::record(contract::area(&uow, ws).await);
    doc.document.renders.insert(
        "9x16".into(),
        jt_studio::edit::RenderRef {
            material_id: jt_studio::MaterialId::new_v7(),
            edit_revision: 1,
            fingerprint: "0123456789abcdef".into(),
            by: jt_studio::edit::Maker::Person,
        },
    );
    let mut t = uow.tenant(ws).await.unwrap();
    t.studio_edits().save_edit(&doc, None).await.unwrap();
    t.commit().await.unwrap();
    let e = try_sql(&db.pool, DOWN).await.unwrap_err();
    assert!(e.contains("down refused") && e.contains("render"), "{e}");

    // The workspace's default models.
    let db = TestDb::new().await;
    let (ws, _) = seeded(&db, "studio-down-defaults").await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let mut t = uow.tenant(ws).await.unwrap();
    let settings = jt_app::ports::studio_models::ModelSettings {
        defaults: [(
            jt_studio::edit::JobKind::Voice,
            jt_studio::StudioModelId::new_v7(),
        )]
        .into(),
        ..Default::default()
    };
    t.studio_models()
        .save_model_settings(&jt_app::ports::studio_models::ModelSettingsRecord {
            settings,
            revision: 1,
            updated_at: FIXED_NOW,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    let e = try_sql(&db.pool, DOWN).await.unwrap_err();
    assert!(
        e.contains("down refused") && e.contains("default models"),
        "{e}"
    );

    // Only the agents' work: down twice, up twice.
    let db = TestDb::new().await;
    seeded(&db, "studio-down-agents").await;
    let all = table_count(&db.pool).await;
    for _ in 0..2 {
        try_sql(&db.pool, DOWN).await.unwrap();
        assert_eq!(table_count(&db.pool).await, all - 5);
    }
    for _ in 0..2 {
        try_sql(&db.pool, UP).await.unwrap();
        assert_eq!(table_count(&db.pool).await, all);
    }
    jt_pg::recovery::check_rls(&db.pool).await.unwrap();
}

#[tokio::test]
async fn runs_name_the_files_they_worked_from() {
    let db = TestDb::new().await;
    contract::runs_name_the_files_they_worked_from(uow(&db)).await;
}

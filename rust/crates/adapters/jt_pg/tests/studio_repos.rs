//! Real, non-bypass-RLS Studio persistence contracts.
use jt_app::ports::UnitOfWork;
use jt_pg::PgUnitOfWork;
use jt_testkit::TestDb;

#[tokio::test]
async fn studio_schema_exact_table_delta() {
    let db = TestDb::new().await;
    let tables: Vec<String> = sqlx::query_scalar("select tablename from pg_tables where schemaname='public' and tablename like 'studio_%' order by tablename").fetch_all(&db.pool).await.unwrap();
    assert_eq!(
        tables,
        [
            "studio_adset_bindings",
            "studio_arms",
            "studio_brand",
            "studio_budget_moves",
            "studio_calendar_entries",
            "studio_control",
            "studio_edit_log",
            "studio_edits",
            "studio_files",
            "studio_learning_applications",
            "studio_material_intelligence",
            "studio_material_policy",
            "studio_material_productions",
            "studio_material_releases",
            "studio_materials",
            "studio_measurements",
            "studio_model_settings",
            "studio_models",
            "studio_olays",
            "studio_package_requests",
            "studio_piece_materials",
            "studio_pieces",
            "studio_posting_policy",
            "studio_posts",
            "studio_production_projects",
            "studio_publications",
            "studio_publish_attempts",
            "studio_request_keys",
            "studio_runs",
            "studio_shoot_requests",
            "studio_slots",
            "studio_spend_reservations",
            "studio_trends",
            "studio_upload_links"
        ]
    );
    let count: i64 = sqlx::query_scalar("select count(*) from pg_tables where schemaname='public' and tablename <> '_sqlx_migrations'").fetch_one(&db.pool).await.unwrap();
    // 48 inbox-era tables, 14 Studio, 5 billing, 4 calls (0015_voice_calls), the bridge's event
    // notes (0016_voice_bridge), the device commands and device files (0017_device_bridge), the
    // public items, subjects and cursors (0019_inbox_public), the pool (0020_prospects), the
    // materials library's seven (0021_studio_materials), the planned posts, package requests and
    // posting policy (0022_studio_posts), outreach (0026_outreach), distribution
    // (0027_distribution), mail files (0028), intelligence (0029), productions (0030),
    // production projects (0031), the workspace module registry (0032), the account
    // snapshots (0037_social_accounts), the ad campaigns (0040_ads_campaigns), the agents'
    // wake rows (0045_agent_wake), the knowledge base (0046_knowledge_base) and the automatic
    // replies' queue and runs (0047_inbox_auto_reply), the owner's notices (0049_owner_notices)
    // and the automatic replies' orders (0050_auto_reply_orders) and the brand tokens
    // (0053_studio_brand) and the chat files (0055_message_media) and the owner items
    // (0056_auto_reply_owner_items) and the content studio's five (0058_content_studio) and the
    // MCP endpoint's OAuth requests, grants, codes and tokens (0064_mcp_oauth) and the design
    // module's parts, versions, files and work orders (0067_designs) and the password reset
    // links (0068_password_resets) and the module graph's records and receipts
    // (0069_flow_records) and the email verifications (0070_email_verifications) and the device
    // bridge pairings (0073_device_pairings) and the agents' upload links
    // (0075_studio_upload_links) and the registered MCP clients (0076_mcp_oauth_clients) and the
    // journeys' touches (0077_journey_touches) and the sales module's three (0078_sales) and the
    // ideas (0079_ideas) and the past-results module's goal (0080_results) and the
    // ad-sharing decisions (0082_ad_sharing) and the call queues' two (0083_call_queues) and the calls
    // that came in (0084_call_inbound) and the stored call recordings (0085_call_recordings) and the
    // community records (0088_community) and the past-results module's three
    // (0090_results_reviews) and the site counts and the cards' checks (0091_agency_numbers) and the ideas' board (0092_board) and the two-step
    // sign-ins and the businesses' setups (0093_business_setup) and what is kept about the advertising (0094_ads_book) and the showcase's four (0099_showcase) and its two of the sales (0100_module_sales) and the services' calls (0101_service_calls) and the stopped versions (0103_module_stops) and the checked sellers (0106_seller_checks) and the kept modules (0108_module_snapshots) and the held ones (0109_module_holds) and the business's own fields' two (0111_own_fields), less the
    // three commission tables of 0008 that
    // 0033_drop_commissions drops.
    assert_eq!(
        count,
        48 + 14
            + 1
            + 1
            + 1
            + 5
            + 4
            + 1
            + 2
            + 3
            + 5
            + 7
            + 3
            + 4
            + 3
            + 1
            + 3
            + 1
            + 1
            + 1
            + 1
            + 5
            + 2
            + 1
            + 1
            + 1
            + 1
            + 1
            + 5
            + 4
            + 4
            + 1
            + 2
            + 1
            + 1
            + 1
            + 1
            + 1
            + 3
            + 1
            + 1
            + 1
            + 2
            + 1
            + 1
            + 1
            + 3
            + 2
            + 1
            + 2
            + 1
            + 4
            + 2
            + 1
            + 1
            + 2
            - 3
    );
}

#[tokio::test]
async fn control_is_durable_and_tenant_scoped() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("studio-control").await;
    let (other, _) = db.seed_workspace("studio-other").await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let mut tx = uow.tenant(ws).await.unwrap();
    let control = tx.studio_control().lock_control().await.unwrap();
    assert!(!control.brake_engaged);
    tx.studio_control()
        .set_brake(control.revision, None, true)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(ws).await.unwrap();
    assert!(
        tx.studio_control()
            .lock_control()
            .await
            .unwrap()
            .brake_engaged
    );
    drop(tx);
    let mut tx = uow.tenant(other).await.unwrap();
    assert!(
        !tx.studio_control()
            .lock_control()
            .await
            .unwrap()
            .brake_engaged
    );
}

#[tokio::test]
async fn an_erased_material_forgets_its_own_fields() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::an_erased_material_forgets_its_own_fields(&uow).await;
}
#[tokio::test]
async fn request_key_payload_mismatch_conflicts() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::request_key_payload_mismatch_conflicts(&uow).await;
}

#[tokio::test]
async fn studio_transaction_rollback_preserves_unstarted_claim() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::studio_transaction_rollback_preserves_unstarted_claim(&uow).await;
}

#[tokio::test]
async fn arm_identity_survives_version_change() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::arm_identity_survives_version_change(&uow).await;
}

#[tokio::test]
async fn concurrent_claim_has_one_owner() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::concurrent_claim_has_one_owner(&uow).await;
}

#[tokio::test]
async fn measurement_and_learning_dedupe() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::measurement_and_learning_dedupe(&uow).await;
}

#[tokio::test]
async fn files_trends_moves_and_retirement_round_trip() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::files_trends_moves_and_retirement_round_trip(&uow).await;
}

#[tokio::test]
async fn accepted_publish_response_lost_never_blindly_retries() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::accepted_publish_response_lost_never_blindly_retries(&uow).await;
}

const UP: &str = include_str!("../../../../migrations/0009_studio.up.sql");
const DOWN: &str = include_str!("../../../../migrations/0009_studio.down.sql");
/// The materials library references the Studio tables: reverted before 0009, applied after it.
const MATERIALS_UP: &str = include_str!("../../../../migrations/0021_studio_materials.up.sql");
const MATERIALS_DOWN: &str = include_str!("../../../../migrations/0021_studio_materials.down.sql");
/// The planned posts reference the materials library and the Studio tables: reverted before 0021,
/// applied after it.
const POSTS_UP: &str = include_str!("../../../../migrations/0022_studio_posts.up.sql");
const POSTS_DOWN: &str = include_str!("../../../../migrations/0022_studio_posts.down.sql");
/// Public subjects reference Studio publications: their migration goes first.
const PUBLIC_DOWN: &str = include_str!("../../../../migrations/0019_inbox_public.down.sql");

async fn material_side_tables_down(pool: &sqlx::PgPool) {
    for sql in [
        include_str!("../../../../migrations/0035_module_permissions.down.sql"),
        include_str!("../../../../migrations/0030_material_productions.down.sql"),
        include_str!("../../../../migrations/0029_material_intelligence.down.sql"),
    ] {
        sqlx::raw_sql(sql).execute(pool).await.unwrap();
    }
}
#[tokio::test]
async fn studio_rls_and_composite_fks_reject_cross_tenant() {
    use jt_pg::TenantTx;
    let db = TestDb::new().await;
    let uow = PgUnitOfWork::new(db.pool.clone());
    let a = jt_testkit::studio_contract::ready(&uow).await;
    let b = jt_testkit::studio_contract::ready(&uow).await;
    // The brand tokens table starts empty: a row of workspace `a` makes its check below real.
    {
        use jt_app::ports::compose::BrandRecord;
        let mut r = uow.tenant(a.ws).await.unwrap();
        r.studio_materials()
            .save_brand(BrandRecord {
                tokens: jt_studio::compose::BrandTokens::default(),
                revision: 1,
                updated_at: time::OffsetDateTime::now_utc(),
            })
            .await
            .unwrap();
        r.commit().await.unwrap();
        let mut tx = TenantTx::begin(&db.pool, a.ws).await.unwrap();
        let own: i64 =
            sqlx::query_scalar("select count(*) from studio_brand where workspace_id=$1")
                .bind(a.ws.0)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(own, 1, "the workspace reads its own brand tokens");
    }
    let tables: Vec<String> = sqlx::query_scalar(
        "select tablename from pg_tables where schemaname='public' and tablename like 'studio_%'",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    // 14 Studio tables, the materials library's seven (0021_studio_materials) and the three of
    // olay-driven publishing (0022_studio_posts), intelligence (0029), productions (0030),
    // production projects (0031), the brand tokens (0053) and the content studio's five
    // (0058_content_studio) and the agents' upload links (0075). The module registry is outside
    // the studio_ namespace.
    assert_eq!(tables.len(), 14 + 7 + 3 + 3 + 1 + 5 + 1);
    for table in tables {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname=$1",
        )
        .bind(&table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        let count: i64 = sqlx::query_scalar(&format!("select count(*) from {table}"))
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(count, 0, "unscoped {table}");
        let mut tx = TenantTx::begin(&db.pool, b.ws).await.unwrap();
        let count: i64 = sqlx::query_scalar(&format!(
            "select count(*) from {table} where workspace_id=$1"
        ))
        .bind(a.ws.0)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(count, 0, "cross tenant {table}");
    }
    let mut tx = TenantTx::begin(&db.pool, a.ws).await.unwrap();
    let err = sqlx::query("insert into studio_control(workspace_id,data) values($1,'{}')")
        .bind(jt_tenancy::WorkspaceId::new_v7().0)
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert_eq!(
        err.as_database_error().unwrap().code().as_deref(),
        Some("42501")
    );
    drop(tx);
    for (born, hyp, arm, cap) in [
        (
            a.slot.chain.born_version_id,
            a.slot.chain.hypothesis_id,
            a.arm.id,
            b.slot.capability_id,
        ),
        (
            b.slot.chain.born_version_id,
            b.slot.chain.hypothesis_id,
            a.arm.id,
            a.slot.capability_id,
        ),
        (
            a.slot.chain.born_version_id,
            a.slot.chain.hypothesis_id,
            b.arm.id,
            a.slot.capability_id,
        ),
    ] {
        let mut tx = TenantTx::begin(&db.pool, a.ws).await.unwrap();
        let err=sqlx::query("insert into studio_slots(workspace_id,id,data,born_version_id,hypothesis_id,arm_id,capability_id,scheduled_at,state,revision,run_key,ordinal) values($1,$2,'{}',$3,$4,$5,$6,now(),'planned',0,'cross',0)")
            .bind(a.ws.0).bind(uuid::Uuid::now_v7()).bind(born.0).bind(hyp.0).bind(arm.0).bind(cap.0).execute(tx.conn()).await.unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().code().as_deref(),
            Some("23503")
        );
    }
}
async fn roles(pool: &sqlx::PgPool, ws: jt_tenancy::WorkspaceId) -> Vec<(String, Vec<String>)> {
    let mut tx = jt_pg::PlatformTx::begin(pool).await.unwrap();
    let mut rows: Vec<(String, Vec<String>)> = sqlx::query_as(
        "select key,permissions from roles where workspace_id=$1 and is_system order by key",
    )
    .bind(ws.0)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    for (_, p) in &mut rows {
        p.sort();
    }
    rows
}
#[tokio::test]
async fn studio_role_backfill_new_workspace_parity() {
    let db = TestDb::new().await;
    material_side_tables_down(&db.pool).await;
    sqlx::raw_sql(POSTS_DOWN).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(MATERIALS_DOWN)
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::raw_sql(PUBLIC_DOWN).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(DOWN).execute(&db.pool).await.unwrap();
    let (old, _) = db.seed_workspace("old-studio").await;
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0035_module_permissions.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    let mut tx = jt_pg::PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("update roles set permissions=array_remove(array_remove(permissions,'studio.work'),'studio.manage') where workspace_id=$1").bind(old.0).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::raw_sql(UP).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(UP).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(MATERIALS_UP).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(POSTS_UP).execute(&db.pool).await.unwrap();
    for sql in [
        include_str!("../../../../migrations/0029_material_intelligence.up.sql"),
        include_str!("../../../../migrations/0030_material_productions.up.sql"),
    ] {
        sqlx::raw_sql(sql).execute(&db.pool).await.unwrap();
    }
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0035_module_permissions.up.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    let (new, _) = db.seed_workspace("new-studio").await;
    assert_eq!(roles(&db.pool, old).await, roles(&db.pool, new).await);
    for (key, perms) in roles(&db.pool, old).await {
        for permission in [
            "content.work",
            "social.work",
            "ads.work",
            "materials.work",
            "content.manage",
            "social.manage",
            "ads.manage",
        ] {
            assert_eq!(perms.iter().any(|p| p == permission), key != "rep");
        }
    }
}
#[tokio::test]
async fn studio_backfill_down_preserves_existing_grants() {
    let db = TestDb::new().await;
    material_side_tables_down(&db.pool).await;
    sqlx::raw_sql(POSTS_DOWN).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(MATERIALS_DOWN)
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::raw_sql(PUBLIC_DOWN).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(DOWN).execute(&db.pool).await.unwrap();
    let (ws, _) = db.seed_workspace("grants").await;
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0035_module_permissions.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    let mut tx = jt_pg::PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("update roles set permissions=array_remove(permissions,'studio.manage') where workspace_id=$1 and key='manager'").bind(ws.0).execute(tx.conn()).await.unwrap();
    sqlx::query("update roles set permissions=array_remove(array_remove(permissions,'studio.work'),'studio.manage') where workspace_id=$1 and key='owner'").bind(ws.0).execute(tx.conn()).await.unwrap();
    let sentinel = uuid::Uuid::now_v7();
    sqlx::query("insert into people(id,workspace_id,display_name,first_touch,created_at,updated_at) values($1,$2,'sentinel','{}',now(),now())").bind(sentinel).bind(ws.0).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let before = roles(&db.pool, ws).await;
    for sql in [UP, UP, DOWN, DOWN] {
        sqlx::raw_sql(sql).execute(&db.pool).await.unwrap();
    }
    assert_eq!(roles(&db.pool, ws).await, before);
    let mut tx = jt_pg::TenantTx::begin(&db.pool, ws).await.unwrap();
    let name: String =
        sqlx::query_scalar("select display_name from people where workspace_id=$1 and id=$2")
            .bind(ws.0)
            .bind(sentinel)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(name, "sentinel");
    drop(tx);
    sqlx::raw_sql(UP).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(MATERIALS_UP).execute(&db.pool).await.unwrap();
    sqlx::raw_sql(POSTS_UP).execute(&db.pool).await.unwrap();
    for (key, p) in roles(&db.pool, ws).await {
        if key != "rep" {
            assert!(p.contains(&"studio.work".into()) && p.contains(&"studio.manage".into()));
        }
    }
}

#[tokio::test]
async fn budget_price_and_hypothesis_fields_round_trip() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::budget_price_and_hypothesis_fields_round_trip(&uow).await;
}

#[tokio::test]
async fn preopened_claim_uses_current_strategy() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::preopened_claim_uses_current_strategy(&uow).await;
}

#[tokio::test]
async fn reservations_are_atomic_and_settlement_is_idempotent() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::reservations_are_atomic_and_settlement_is_idempotent(&uow).await;
}

#[tokio::test]
async fn preopened_reservation_reads_current_cap() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::preopened_reservation_reads_current_cap(&uow).await;
}

#[tokio::test]
async fn agent_inherits_issuer_scope_rep_has_no_studio_grants() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::agent_inherits_issuer_scope_rep_has_no_studio_grants(
        std::sync::Arc::new(uow),
    )
    .await;
}

#[tokio::test]
async fn reservation_replay_after_archive() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::reservation_replay_after_archive(&uow).await;
}

#[tokio::test]
async fn outcome_categories_survive_redaction() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::outcome_categories_survive_redaction(&uow).await;
}

#[tokio::test]
async fn failure_reason_is_kept_beside_the_category() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::failure_reason_is_kept_beside_the_category(&uow).await;
}

#[tokio::test]
async fn completion_time_differs_from_claim_time() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    let ws = jt_testkit::studio_contract::completion_time_differs_from_claim_time(&uow).await;
    let mut tx = db.pool.begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id',$1,true)")
        .bind(ws.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let data: serde_json::Value =
        sqlx::query_scalar("select data from studio_publications where external_id='delayed'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let p: jt_app::ports::studio::Publication = serde_json::from_value(data).unwrap();
    assert_eq!(
        p.published_at,
        jt_testkit::fakes::FIXED_NOW + time::Duration::hours(2)
    );
}

#[tokio::test]
async fn liability_uses_each_item_period() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::liability_uses_each_item_period(&uow).await;
}

#[tokio::test]
async fn binding_refresh_invalidates_old_intents() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::binding_refresh_invalidates_old_intents(&uow).await;
}

/// `studio_upgrade_receipt`'s and `attempt_by_receipt`'s SQL, against PostgreSQL.
#[tokio::test]
async fn receipt_upgrade_and_lookup() {
    let db = jt_testkit::TestDb::new().await;
    let uow = jt_pg::PgUnitOfWork::new(db.pool.clone());
    jt_testkit::studio_contract::receipt_upgrade_and_lookup(&uow).await;
}

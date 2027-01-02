//! Migrations are reversible pairs, and the whole set round-trips up → down → up.

use std::path::{Path, PathBuf};

use jt_pg::{PlatformTx, TenantTx};
use jt_testkit::TestDb;
use sqlx::PgPool;
use uuid::Uuid;

/// Tables in `public`, sqlx's own bookkeeping table excluded.
async fn table_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "select count(*) from pg_tables where schemaname = 'public' and tablename <> '_sqlx_migrations'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Tables after `0001_foundation`.
const TABLES_AFTER_FOUNDATION: i64 = 10;
/// Tables after `0002_strategy`, which adds `strategy_versions`, `strategy_hypotheses` and
/// `consultation_entries`.
const TABLES_AFTER_STRATEGY: i64 = 13;
/// Tables after `0003_capabilities`, which adds `capabilities`, `capability_groups`,
/// `capability_group_members`, `budget_items`, `capability_budget_links`,
/// `budget_spend_entries` and `workspace_policies`; `0004_role_permissions_backfill` adds none.
const TABLES_AFTER_CAPABILITIES: i64 = 20;
/// Tables after `0005_connectors`, which adds `inbound_events`, `oauth_pending` and
/// `probe_runs`.
const TABLES_AFTER_CONNECTORS: i64 = 23;
/// Tables after M4 Task 1: 62 M3 tables plus four billing tables and one manifest; then the four
/// call tables of `0015_voice_calls`, the bridge's event notes of `0016_voice_bridge`, the
/// device commands and device files of `0017_device_bridge`, the public items, their subjects and
/// the poll cursors of `0019_inbox_public`, the five pool tables of `0020_prospects`, the
/// materials library's seven of `0021_studio_materials`, the planned posts, package requests and
/// posting policy of `0022_studio_posts`, the templates, campaigns, enrollments and sends of
/// `0026_outreach`, the rep profiles, rules and assignment log of `0027_distribution`, and the
/// mail files of `0028_mail_files` and the material intelligence and production tables of
/// `0029` and `0030`, production projects of `0031`, workspace modules of `0032`, the account
/// snapshots of `0037_social_accounts` and the ad campaigns of `0040_ads_campaigns`; less the
/// three commission tables of `0008` that `0033_drop_commissions` drops; the agents' wake
/// rows of `0045_agent_wake`; the five knowledge base tables of `0046_knowledge_base`; and the
/// automatic replies' queue and runs of `0047_inbox_auto_reply`; and the owner's notices of
/// `0049_owner_notices`; and the automatic replies' orders of `0050_auto_reply_orders`; and the
/// brand tokens of `0053_studio_brand`; and the chat files of `0055_message_media`; and the
/// owner items of `0056_auto_reply_owner_items`; and the content studio's edit documents, their
/// log, runs, models and model settings of `0058_content_studio`; and the MCP endpoint's OAuth
/// requests, grants, codes and tokens of `0064_mcp_oauth`; and the design module's parts,
/// versions, files and work orders of `0067_designs`; and the password reset links of
/// `0068_password_resets`; and the module graph's records and receipts of `0069_flow_records`;
/// and the email verifications of `0070_email_verifications`; and the device bridge pairings of
/// `0073_device_pairings`; and the agents' upload links of `0075_studio_upload_links`; and the
/// registered MCP clients of `0076_mcp_oauth_clients`; and the journeys' touches of
/// `0077_journey_touches`; and the sales module's stage list, orders and approvals of `0078_sales`;
/// and the ideas module's ideas of `0079_ideas`; and the
/// past-results module's goal of `0080_results`; and the ad-sharing decisions of
/// `0082_ad_sharing`; and the call queues' items and workers of `0083_call_queues`;
/// and the record of the calls that came in of `0084_call_inbound`; and the stored call
/// recordings of `0085_call_recordings`; and the public side's records of `0088_community`; and
/// the past-results module's reviews, notices and work ages of `0090_results_reviews`; and
/// the site counts and the knowledge cards' checks of `0091_agency_numbers`; and what the ideas are planned from
/// of `0092_board`; and the two-step
/// sign-ins and the businesses' setups of `0093_business_setup`; and what is kept about
/// the advertising of `0094_ads_book`; and the offers, their versions, the quotes and the takings
/// of `0099_showcase` and the two of `0100_module_sales`; and the services' calls of
/// `0101_service_calls`, the stopped versions of `0103_module_stops`, and the
/// checked sellers of `0106_seller_checks`, the kept modules of `0108_module_snapshots`, and the
/// held ones of `0109_module_holds`, and the two of `0111_own_fields`.
const TABLES_AFTER_ALL: i64 = 170;

/// The tables before `0028_mail_files` adds `mail_files`.
const TABLES_BEFORE_MAIL_FILES: i64 = TABLES_AFTER_ALL - 3;

/// The tables before `0026_outreach` adds its four (and `0028_mail_files` its one).
const TABLES_BEFORE_OUTREACH: i64 = TABLES_BEFORE_MAIL_FILES - 4;

/// Migrations `0001_foundation` through `0113_conversations_by_creation`.
const MIGRATIONS: i64 = 113;

/// The migration versions.
fn versions() -> Vec<i64> {
    (1..=MIGRATIONS).collect()
}

/// The tables of `0019_inbox_public`, each with its one row-level policy.
const INBOX_PUBLIC_TABLES: [(&str, &str); 3] = [
    ("public_subjects", "public_subjects_ws"),
    ("public_items", "public_items_ws"),
    ("public_cursors", "public_cursors_ws"),
];

/// The indexes of `public_items` (`0019_inbox_public`).
const INBOX_PUBLIC_INDEXES: [&str; 6] = [
    "public_items_owed",
    "public_items_deadline",
    "public_items_thread",
    "public_items_reconcile",
    "public_items_conversation",
    "public_items_message",
];

/// The key `0019_inbox_public` adds to `conversations` for its items' composite foreign key.
const CONVERSATION_CAPABILITY_KEY: &str = "conversations_id_capability_key";

/// Whether a constraint named `name` exists.
async fn constraint_exists(pool: &PgPool, name: &str) -> bool {
    sqlx::query_scalar("select exists(select 1 from pg_constraint where conname = $1)")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The index `0004_role_permissions_backfill` adds for the check-in lookup.
const CHECKIN_INDEX: &str = "ledger_entries_agent_connection_idx";

/// The index `0048_inbox_person_latest` adds for a conversation's latest message of a person.
const PERSON_LATEST_INDEX: &str = "messages_person_latest";

/// The trigger functions `0005_connectors` adds.
const CONNECTOR_FUNCTIONS: [&str; 2] = ["inbound_events_guard", "probe_runs_immutable"];

/// The indexes `0005_connectors` adds on tables of earlier migrations or beside its tables' own:
/// the connected-account lookup on `capabilities`, and the raw-body purge and the newest-first
/// history on `inbound_events`.
const CONNECTOR_INDEXES: [&str; 3] = [
    "capabilities_connected_account_idx",
    "inbound_events_raw_received_idx",
    "inbound_events_history_idx",
];

/// The indexes of `device_commands` and `device_files` (`0017_device_bridge`): the queue a bridge
/// reads, the expiry sweep, a phone's command log, and the files' retention sweep.
const DEVICE_BRIDGE_INDEXES: [&str; 4] = [
    "device_commands_queue",
    "device_commands_due",
    "device_commands_log",
    "device_files_expiry",
];

/// The tables of `0020_prospects`, each with its one row-level policy.
const PROSPECTS_TABLES: [(&str, &str); 5] = [
    ("research_tasks", "research_tasks_ws"),
    ("prospects", "prospects_ws"),
    ("prospect_keys", "prospect_keys_ws"),
    ("prospect_scores", "prospect_scores_ws"),
    ("prospect_blocklist", "prospect_blocklist_ws"),
];

/// The indexes of `0020_prospects` beyond its primary keys and unique constraints.
const PROSPECTS_INDEXES: [&str; 11] = [
    "research_tasks_one_standing",
    "research_tasks_list",
    "prospects_list",
    "prospects_task",
    "prospects_purge_rejected",
    "prospects_purge_unpromoted",
    "prospects_person",
    "prospect_keys_hard",
    "prospect_keys_soft",
    "prospect_scores_by_prospect",
    "prospect_blocklist_expiry",
];

/// The tables of `0017_device_bridge`, each with its one row-level policy.
const DEVICE_BRIDGE_TABLES: [(&str, &str); 2] = [
    ("device_commands", "device_commands_ws"),
    ("device_files", "device_files_ws"),
];

/// The column `0005_connectors` adds to a table of an earlier migration: a budget item's
/// retirement time.
const RETIRED_AT: (&str, &str) = ("budget_items", "retired_at");

/// Whether `table` has a column named `column`.
async fn column_exists(pool: &PgPool, (table, column): (&str, &str)) -> bool {
    sqlx::query_scalar(
        "select exists(select 1 from information_schema.columns \
         where table_schema = 'public' and table_name = $1 and column_name = $2)",
    )
    .bind(table)
    .bind(column)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Migrations recorded as applied.
async fn applied_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("select count(*) from _sqlx_migrations")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Whether an index named `name` exists.
async fn index_exists(pool: &PgPool, name: &str) -> bool {
    sqlx::query_scalar("select exists(select 1 from pg_indexes where indexname = $1)")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn migrations_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations")
}

#[tokio::test]
async fn up_down_up_round_trip() {
    let db = TestDb::new().await; // already migrated up
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    assert!(index_exists(&db.pool, CHECKIN_INDEX).await);
    assert!(index_exists(&db.pool, PERSON_LATEST_INDEX).await);
    for index in CONNECTOR_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    assert!(column_exists(&db.pool, RETIRED_AT).await);

    jt_pg::migrate_down_all(&db.pool).await.unwrap();
    assert_eq!(table_count(&db.pool).await, 0);
    assert_eq!(applied_count(&db.pool).await, 0);

    jt_pg::migrate_down_all(&db.pool).await.unwrap(); // down twice is a no-op
    assert_eq!(table_count(&db.pool).await, 0);

    jt_pg::migrate_up(&db.pool).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    assert!(index_exists(&db.pool, CHECKIN_INDEX).await);
    assert!(index_exists(&db.pool, PERSON_LATEST_INDEX).await);
    for index in CONNECTOR_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    assert!(column_exists(&db.pool, RETIRED_AT).await);
}

/// Whether a function named `name` exists.
async fn function_exists(pool: &PgPool, name: &str) -> bool {
    sqlx::query_scalar("select exists(select 1 from pg_proc where proname = $1)")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn up_and_down_scripts_are_idempotent_on_their_own() {
    let db = TestDb::new().await; // already migrated up
    let dir = migrations_dir();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let run = |sql: String| {
        let pool = db.pool.clone();
        async move { sqlx::raw_sql(&sql).execute(&pool).await.unwrap() }
    };
    let (foundation_up, foundation_down) = (
        read("0001_foundation.up.sql"),
        read("0001_foundation.down.sql"),
    );
    let (strategy_up, strategy_down) =
        (read("0002_strategy.up.sql"), read("0002_strategy.down.sql"));
    let (capabilities_up, capabilities_down) = (
        read("0003_capabilities.up.sql"),
        read("0003_capabilities.down.sql"),
    );
    let (backfill_up, backfill_down) = (
        read("0004_role_permissions_backfill.up.sql"),
        read("0004_role_permissions_backfill.down.sql"),
    );
    let (connectors_up, connectors_down) = (
        read("0005_connectors.up.sql"),
        read("0005_connectors.down.sql"),
    );

    // Re-running each `up` over an applied schema changes nothing.
    run(foundation_up.clone()).await;
    run(strategy_up.clone()).await;
    run(capabilities_up.clone()).await;
    run(backfill_up.clone()).await;
    run(connectors_up.clone()).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    assert!(index_exists(&db.pool, CHECKIN_INDEX).await);
    assert!(index_exists(&db.pool, PERSON_LATEST_INDEX).await);
    for function in CONNECTOR_FUNCTIONS {
        assert!(function_exists(&db.pool, function).await, "{function}");
    }
    for index in CONNECTOR_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    assert!(column_exists(&db.pool, RETIRED_AT).await);

    // Newest first, each `down` twice: the second run is a no-op. 0005 drops its tables, trigger
    // functions and the column it added; 0004 its index; 0003 its tables and trigger function.
    for name in [
        "0109_module_holds",
        "0110_module_copies",
        "0111_own_fields",
        "0112_module_inspections",
        "0113_conversations_by_creation",
        "0108_module_snapshots",
        "0106_seller_checks",
        "0105_records_end",
        "0104_kept_versions",
        "0103_module_stops",
        "0102_english_labels",
        "0101_service_calls",
        "0100_module_sales",
        "0099_showcase",
        "0098_person_relay",
        "0097_brand_logo",
        "0096_api_key_scopes_at",
        "0095_instagram_unified_flow",
        "0094_ads_book",
        "0093_business_setup",
        "0092_board",
        "0091_agency_numbers",
        "0090_results_reviews",
        "0089_customer_thanks",
        "0088_community",
        "0087_verimor_events",
        "0086_telegram_events",
        "0085_call_recordings",
        "0084_call_inbound",
        "0083_call_queues",
        "0082_ad_sharing",
        "0081_telegram",
        "0080_results",
        "0079_ideas",
        "0078_sales",
        "0077_journey_touches",
        "0076_mcp_oauth_clients",
        "0075_studio_upload_links",
        "0074_device_command_private",
        "0073_device_pairings",
        "0072_mail_oauth",
        "0071_fix_e12_owner_email",
        "0070_email_verifications",
        "0069_flow_records",
        "0068_password_resets",
        "0067_designs",
        "0066_tiktok_direct_messages",
        "0065_inbox_latest_first",
        "0064_mcp_oauth",
        "0063_email_files_by_their_bytes",
        "0062_chat_content_every_kind",
        "0061_chat_files_every_channel",
        "0060_whatsapp_user_erasure",
        "0059_content_studio_redaction",
        "0058_content_studio",
        "0057_prospect_purpose",
        "0056_auto_reply_owner_items",
        "0055_message_media",
        "0054_composed_material_analysis",
        "0053_studio_brand",
        "0052_knowledge_proposal_card_key",
        "0051_auto_reply_reenter",
        "0050_auto_reply_orders",
        "0049_owner_notices",
        "0048_inbox_person_latest",
        "0047_inbox_auto_reply",
        "0046_knowledge_base",
        "0045_agent_wake",
        "0044_content_olay_root",
        "0043_remove_marketplace",
        "0042_tiktok_ads_app",
        "0041_google_provider",
        "0040_ads_campaigns",
        "0039_general_ad_budget",
        "0038_lane_approval_to_connections",
        "0037_social_accounts",
        "0036_production_areas",
        "0035_module_permissions",
        "0034_split_growth_studio",
        "0033_drop_commissions",
        "0032_workspace_modules",
        "0031_production_projects",
        "0030_material_productions",
        "0029_material_intelligence",
        "0028_mail_files",
        "0027_distribution",
        "0026_outreach",
        "0025_inbox_public_erasure",
        "0024_whatsapp_erasure",
        "0023_oauth_flow",
        "0022_studio_posts",
        "0021_studio_materials",
        "0020_prospects",
        "0019_inbox_public",
        "0018_tiktok_webhooks",
        "0017_device_bridge",
        "0016_voice_bridge",
        "0015_voice_calls",
        "0014_social_providers",
        "0013_probe_reason",
        "0012_m4_grandfathered_backfill",
        "0011_m4_activation_codes",
        "0010_m4_billing",
    ] {
        run(read(&format!("{name}.down.sql"))).await;
        run(read(&format!("{name}.down.sql"))).await;
    }
    run(read("0009_studio.down.sql")).await;
    run(read("0008_inbox_compliance.down.sql")).await;
    run(read("0008_inbox_compliance.down.sql")).await;
    run(read("0007_inbox_policy.down.sql")).await;
    run(read("0006_inbox.down.sql")).await;
    run(read("0006_inbox.down.sql")).await;
    run(connectors_down.clone()).await;
    run(connectors_down.clone()).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_CAPABILITIES);
    for function in CONNECTOR_FUNCTIONS {
        assert!(!function_exists(&db.pool, function).await, "{function}");
    }
    // Including the index it put on `capabilities` and the column it put on `budget_items`,
    // which stay.
    for index in CONNECTOR_INDEXES {
        assert!(!index_exists(&db.pool, index).await, "{index}");
    }
    assert!(!column_exists(&db.pool, RETIRED_AT).await);
    // 0005 applies again on its own, and reverts again.
    run(connectors_up.clone()).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_CONNECTORS);
    assert!(column_exists(&db.pool, RETIRED_AT).await);
    run(connectors_down).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_CAPABILITIES);
    assert!(!column_exists(&db.pool, RETIRED_AT).await);

    run(backfill_down.clone()).await;
    run(backfill_down.clone()).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_CAPABILITIES);
    assert!(!index_exists(&db.pool, CHECKIN_INDEX).await);
    run(backfill_up).await;
    assert!(index_exists(&db.pool, CHECKIN_INDEX).await);
    run(backfill_down).await;
    assert!(!index_exists(&db.pool, CHECKIN_INDEX).await);

    run(capabilities_down.clone()).await;
    run(capabilities_down.clone()).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_STRATEGY);
    assert!(!function_exists(&db.pool, "budget_spend_entries_immutable").await);

    // 0003 applies again on its own, and reverts again.
    run(capabilities_up).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_CAPABILITIES);
    assert!(function_exists(&db.pool, "budget_spend_entries_immutable").await);
    run(capabilities_down).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_STRATEGY);

    run(strategy_down.clone()).await;
    run(strategy_down.clone()).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_FOUNDATION);
    assert!(!function_exists(&db.pool, "consultation_entries_immutable").await);

    // 0002 applies again on its own, and reverts again.
    run(strategy_up).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_STRATEGY);
    assert!(function_exists(&db.pool, "consultation_entries_immutable").await);
    run(strategy_down).await;

    run(foundation_down.clone()).await;
    run(foundation_down).await;
    assert_eq!(table_count(&db.pool).await, 0);
    assert!(!function_exists(&db.pool, "ledger_entries_immutable").await);
}

#[tokio::test]
async fn every_migration_has_a_down_file() {
    let dir = migrations_dir();
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".sql"))
        .collect();

    let mut versions: Vec<i64> = names
        .iter()
        .filter(|n| n.ends_with(".up.sql"))
        .map(|n| n.split('_').next().unwrap().parse().unwrap())
        .collect();
    versions.sort();
    assert_eq!(versions, self::versions());
    assert_eq!(versions.len() as i64, MIGRATIONS);
    let ups: Vec<&String> = names.iter().filter(|n| n.ends_with(".up.sql")).collect();
    assert_eq!(
        ups.len() as i64,
        MIGRATIONS,
        "*.up.sql files in {}: {ups:?}",
        dir.display()
    );

    for name in &names {
        assert!(
            name.ends_with(".up.sql") || name.ends_with(".down.sql"),
            "{name} is not a reversible migration (*.up.sql / *.down.sql)"
        );
    }
    for up in ups {
        let down = up.replace(".up.sql", ".down.sql");
        assert!(names.contains(&down), "{up} has no {down}");
    }
    for down in names.iter().filter(|n| n.ends_with(".down.sql")) {
        let up = down.replace(".down.sql", ".up.sql");
        assert!(names.contains(&up), "{down} has no {up}");
    }
}

/// The permission keys of role `id`, in their stored order.
async fn role_permissions(pool: &PgPool, id: Uuid) -> Vec<String> {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    let permissions: Vec<String> =
        sqlx::query_scalar("select permissions from roles where id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    permissions
}

#[tokio::test]
async fn backfill_adds_the_new_permissions_to_old_system_roles_only() {
    let db = TestDb::new().await; // already migrated up, 0004 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0004_role_permissions_backfill.up.sql")).unwrap();
    let down =
        std::fs::read_to_string(dir.join("0004_role_permissions_backfill.down.sql")).unwrap();
    let run = |sql: &str| {
        let pool = db.pool.clone();
        let sql = sql.to_owned();
        async move { sqlx::raw_sql(&sql).execute(&pool).await.unwrap() }
    };

    // A workspace registered before M1a: its roles carry the permission lists of then.
    let old = [
        "workspace.read",
        "team.manage",
        "api_keys.manage",
        "ledger.read",
    ];
    // A second workspace holds a custom role keyed like a system one: only `is_system` tells
    // them apart.
    let (ws, other_ws) = (Uuid::now_v7(), Uuid::now_v7());
    let (owner, manager, rep, custom, custom_with_keys, custom_manager) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    for (id, name) in [(ws, "old"), (other_ws, "other")] {
        sqlx::query(
            "insert into workspaces (id, name, slug, status) values ($1, $2, $3, 'active')",
        )
        .bind(id)
        .bind(name)
        .bind(format!("{name}-{}", id.simple()))
        .execute(tx.conn())
        .await
        .unwrap();
    }
    let roles: [(Uuid, Uuid, &str, bool, Vec<&str>); 6] = [
        (owner, ws, "owner", true, old.to_vec()),
        // Already granted one of the two (say, by hand): it is not granted twice.
        (
            manager,
            ws,
            "manager",
            true,
            [&old[..], &["budget.manage"]].concat(),
        ),
        (rep, ws, "rep", true, vec!["workspace.read"]),
        (custom, ws, "analyst", false, old.to_vec()),
        (
            custom_with_keys,
            ws,
            "buyer",
            false,
            vec!["workspace.read", "capabilities.manage", "budget.manage"],
        ),
        (
            custom_manager,
            other_ws,
            "manager",
            false,
            vec!["workspace.read", "capabilities.manage"],
        ),
    ];
    for (id, workspace, key, is_system, permissions) in &roles {
        sqlx::query(
            "insert into roles (id, workspace_id, key, name, permissions, is_system) \
             values ($1, $2, $3, $3, $4, $5)",
        )
        .bind(id)
        .bind(workspace)
        .bind(key)
        .bind(permissions)
        .bind(is_system)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let with_new = |base: &[&str]| -> Vec<String> {
        base.iter()
            .copied()
            .chain(["capabilities.manage", "budget.manage"])
            .map(str::to_owned)
            .collect()
    };
    let as_strings =
        |keys: &[&str]| -> Vec<String> { keys.iter().map(|k| (*k).to_owned()).collect() };

    // Up, twice: the system owner and manager gain exactly the missing keys, once.
    for _ in 0..2 {
        run(&up).await;
        assert_eq!(role_permissions(&db.pool, owner).await, with_new(&old));
        assert_eq!(
            role_permissions(&db.pool, manager).await,
            as_strings(&[&old[..], &["budget.manage", "capabilities.manage"]].concat())
        );
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(role_permissions(&db.pool, custom).await, as_strings(&old));
        assert_eq!(
            role_permissions(&db.pool, custom_with_keys).await,
            ["workspace.read", "capabilities.manage", "budget.manage"]
        );
        assert_eq!(
            role_permissions(&db.pool, custom_manager).await,
            ["workspace.read", "capabilities.manage"]
        );
    }

    // Down, twice: the two keys leave the system owner and manager, and no custom role.
    for _ in 0..2 {
        run(&down).await;
        assert_eq!(role_permissions(&db.pool, owner).await, as_strings(&old));
        assert_eq!(role_permissions(&db.pool, manager).await, as_strings(&old));
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(role_permissions(&db.pool, custom).await, as_strings(&old));
        assert_eq!(
            role_permissions(&db.pool, custom_with_keys).await,
            ["workspace.read", "capabilities.manage", "budget.manage"]
        );
        assert_eq!(
            role_permissions(&db.pool, custom_manager).await,
            ["workspace.read", "capabilities.manage"]
        );
    }
}

/// `0023_oauth_flow` keeps a flow's sign-in variant: its up and its down are repeatable, the check
/// takes only a known variant (or none), and its down forgets the flows that ran a variant (each
/// would otherwise be completed as the app's own sign-in) and keeps the others.
#[tokio::test]
async fn oauth_flow_migration_is_repeatable_and_its_down_drops_the_variant_flows() {
    let db = TestDb::new().await; // already migrated up, 0023 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0023_oauth_flow.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0023_oauth_flow.down.sql")).unwrap();
    let run = |sql: &str| {
        let pool = db.pool.clone();
        let sql = sql.to_owned();
        async move { sqlx::raw_sql(&sql).execute(&pool).await.unwrap() }
    };
    let (ws, owner) = db.seed_workspace("oauth-flow").await;
    let insert = |flow: Option<&'static str>| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let result = sqlx::query(
                "insert into oauth_pending(id,workspace_id,provider,kind_key,app,flow,state_hash,\
                 started_by,assets_public,expires_at,created_at) \
                 values($1,$2,'meta','whatsapp_cloud','meta',$3,$4,$5,'[]',now(),now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(flow)
            .bind(Uuid::now_v7().to_string())
            .bind(owner.as_uuid())
            .execute(tx.conn())
            .await;
            match result {
                Ok(_) => {
                    tx.commit().await.unwrap();
                    None
                }
                Err(e) => {
                    tx.rollback().await.unwrap();
                    e.as_database_error()
                        .and_then(|d| d.code())
                        .map(|c| c.into_owned())
                }
            }
        }
    };
    let flows = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let n: i64 = sqlx::query_scalar("select count(*) from oauth_pending")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.rollback().await.unwrap();
            n
        }
    };

    for _ in 0..2 {
        run(&up).await;
    }
    assert!(column_exists(&db.pool, ("oauth_pending", "flow")).await);
    assert_eq!(insert(None).await, None);
    assert_eq!(insert(Some("whatsapp_business_app")).await, None);
    assert_eq!(insert(Some("another")).await.as_deref(), Some("23514"));
    assert_eq!(flows().await, 2);

    for _ in 0..2 {
        run(&down).await;
        assert!(!column_exists(&db.pool, ("oauth_pending", "flow")).await);
    }
    // The variant's flow went with the column; the app's own sign-in stays.
    assert_eq!(flows().await, 1);
    run(&up).await;
    assert!(column_exists(&db.pool, ("oauth_pending", "flow")).await);
}

/// `0102_english_labels` renames the labels Jeeta wrote itself and nothing a business wrote. Its up
/// and its down repeat, and the down gives the old labels back.
#[tokio::test]
async fn jeetas_own_labels_become_english_and_a_businesss_words_stay() {
    let db = TestDb::new().await; // already migrated up, 0102 included
    let (ws, _user) = db.seed_workspace("labels").await;
    let sql = |file: &str| {
        let path = migrations_dir().join(format!("0102_english_labels.{file}.sql"));
        std::fs::read_to_string(path).unwrap()
    };
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    for insert in [
        "insert into lost_reasons (workspace_id, key, label, seeded) values \
         ($1, 'fiyat', 'Fiyat', true), ($1, 'zaman', 'Zamanı değil', true), \
         ($1, 'rakip', 'Rakip', false)",
        "insert into knowledge_cards (workspace_id, id, key, title, body, position, revision, \
         created_at, updated_at) values \
         ($1, gen_random_uuid(), 'voice', 'Ses tonu', 'Kendi yazımız', 0, 1, now(), now()), \
         ($1, gen_random_uuid(), 'customers', 'Kimler alıyor', '', 1, 1, now(), now()), \
         ($1, gen_random_uuid(), null, 'Referanslar', '', 2, 1, now(), now()), \
         ($1, gen_random_uuid(), 'reply_standard', 'Standart iş ve fiyat', '', 3, 1, now(), now())",
        "insert into board_records (workspace_id, id, kind, state, title, data, written_by, \
         created_at, updated_at) values \
         ($1, gen_random_uuid(), 'writing', 'active', 'Yazım kuralları', '{}', '{}', now(), now())",
        "insert into budget_items (id, workspace_id, name, kind, unit, cap, period, general, \
         created_at) values (gen_random_uuid(), $1, 'Reklam bütçesi', 'ad_budget', \
         '{\"money\": \"TRY\"}', 0, 'monthly', true, now())",
        "insert into sales_settings (workspace_id, stages, updated_at) values ($1, \
         '[{\"key\": \"deposit\", \"label\": \"Kapora\", \"needs_payment\": true}, \
           {\"key\": \"production\", \"label\": \"Boyama\"}, \
           {\"key\": \"paid\", \"label\": \"Tahsil edildi\"}]', now())",
        "update roles set name = 'Sahip' where workspace_id = $1 and key = 'owner'",
    ] {
        sqlx::query(insert)
            .bind(ws.as_uuid())
            .execute(tx.conn())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let labels = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = PlatformTx::begin(&pool).await.unwrap();
            let mut all: Vec<String> = Vec::new();
            for query in [
                "select name from roles where workspace_id = $1 and key = 'owner'",
                "select label from lost_reasons where workspace_id = $1 order by key",
                "select title || '/' || body from knowledge_cards where workspace_id = $1 \
                 order by position",
                "select name from budget_items where workspace_id = $1",
                "select title from board_records where workspace_id = $1",
                "select stages::text from sales_settings where workspace_id = $1",
            ] {
                let rows: Vec<String> = sqlx::query_scalar(query)
                    .bind(ws.as_uuid())
                    .fetch_all(tx.conn())
                    .await
                    .unwrap();
                all.extend(rows);
            }
            tx.commit().await.unwrap();
            all
        }
    };
    let old = labels().await;
    let stages = |deposit: &str, paid: &str| {
        format!(
            "[{{\"key\": \"deposit\", \"label\": \"{deposit}\", \"needs_payment\": true}}, \
             {{\"key\": \"production\", \"label\": \"Boyama\"}}, \
             {{\"key\": \"paid\", \"label\": \"{paid}\"}}]"
        )
    };
    assert_eq!(old[10], stages("Kapora", "Tahsil edildi"));
    let new: Vec<String> = [
        "Owner",
        "Price",
        "Rakip",
        "Zamanı değil",
        "Voice/Kendi yazımız",
        "Kimler alıyor/",
        "Referanslar/",
        "Standard work and price/",
        "Ad budget",
        "Writing rules",
        &stages("Deposit", "Collected"),
    ]
    .map(str::to_owned)
    .to_vec();
    for (file, expected) in [("up", &new), ("down", &old), ("up", &new)] {
        for _ in 0..2 {
            sqlx::raw_sql(&sql(file)).execute(&db.pool).await.unwrap();
            assert_eq!(&labels().await, expected, "{file}");
        }
    }
}

/// `0098_person_relay` gives `person.relay` to every role once, the rep's and a workspace's own
/// ones too. Its up and its down repeat.
#[tokio::test]
async fn passing_on_a_persons_decision_is_given_to_every_role_once() {
    let db = TestDb::new().await; // already migrated up, 0098 included
    let (ws, _user) = db.seed_workspace("relay").await;
    let held = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = PlatformTx::begin(&pool).await.unwrap();
            let rows: Vec<(String, Vec<String>)> = sqlx::query_as(
                "select key, permissions from roles where workspace_id = $1 order by key",
            )
            .bind(ws.as_uuid())
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            rows.into_iter()
                .map(|(key, p)| (key, p.iter().filter(|k| *k == "person.relay").count()))
                .collect::<Vec<_>>()
        }
    };
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into roles (id, workspace_id, key, name, is_system, permissions) \
         values (gen_random_uuid(), $1, 'lead', 'Lead', false, '{team.manage}')",
    )
    .bind(ws.as_uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (file, times) in [("up", 1), ("down", 0), ("up", 1)] {
        let path = migrations_dir().join(format!("0098_person_relay.{file}.sql"));
        let sql = std::fs::read_to_string(path).unwrap();
        for _ in 0..2 {
            sqlx::raw_sql(&sql).execute(&db.pool).await.unwrap();
            let expected = ["lead", "manager", "owner", "rep"].map(|key| (key.to_owned(), times));
            assert_eq!(held().await, expected);
        }
    }
}

/// `0096_api_key_scopes_at` adds one nullable column to the API keys. Its up and its down repeat
/// and leave every key with its permissions.
#[tokio::test]
async fn the_time_a_keys_permissions_changed_goes_both_ways() {
    let db = TestDb::new().await; // already migrated up, 0096 included
    let column = ("api_keys", "scopes_at");
    for (file, there) in [("down", false), ("up", true)] {
        let path = migrations_dir().join(format!("0096_api_key_scopes_at.{file}.sql"));
        let sql = std::fs::read_to_string(path).unwrap();
        for _ in 0..2 {
            sqlx::raw_sql(&sql).execute(&db.pool).await.unwrap();
            assert_eq!(column_exists(&db.pool, column).await, there);
        }
    }
}

/// `0095_instagram_unified_flow` lets a pending sign-in name Instagram Unified Login: a constraint
/// only. Its up and its down repeat, neither deletes a row (one pending meanwhile stays), and after
/// the down a new such flow is refused again.
#[tokio::test]
async fn the_instagram_unified_flow_goes_both_ways_without_touching_a_row() {
    let db = TestDb::new().await; // already migrated up, 0095 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0095_instagram_unified_flow.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0095_instagram_unified_flow.down.sql")).unwrap();
    for sql in [&up, &down] {
        let statements = sql
            .lines()
            .filter(|line| !line.trim_start().starts_with("--"))
            .collect::<String>()
            .to_lowercase();
        for word in ["insert", "delete", "update", "drop table", "truncate"] {
            assert!(!statements.contains(word), "{word}: {sql}");
        }
    }
    let (ws, owner) = db.seed_workspace("unified-flow").await;
    let insert = |flow: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let result = sqlx::query(
                "insert into oauth_pending(id,workspace_id,provider,kind_key,app,flow,state_hash,\
                 started_by,assets_public,expires_at,created_at) \
                 values($1,$2,'meta','instagram','meta',$3,$4,$5,'[]',now(),now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(flow)
            .bind(Uuid::now_v7().to_string())
            .bind(owner.as_uuid())
            .execute(tx.conn())
            .await;
            let taken = result.is_ok();
            if taken {
                tx.commit().await.unwrap();
            } else {
                tx.rollback().await.unwrap();
            }
            taken
        }
    };
    let rows = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let n: i64 = sqlx::query_scalar("select count(*) from oauth_pending")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.rollback().await.unwrap();
            n
        }
    };
    assert!(insert("instagram_unified").await);
    assert!(!insert("another").await);
    for _ in 0..2 {
        sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
        assert_eq!(rows().await, 1, "the pending sign-in stays");
        assert!(!insert("instagram_unified").await);
        assert!(insert("whatsapp_business_app").await);
        let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
        sqlx::query("delete from oauth_pending where flow = 'whatsapp_business_app'")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    for _ in 0..2 {
        sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    }
    assert!(insert("instagram_unified").await);
    assert_eq!(rows().await, 2);
}

/// `0023_oauth_flow` is the WhatsApp Business app coexistence's migration, and the code before it
/// cannot read what the feature leaves: once a message the business wrote from the app, or a
/// capability's sharing of the app's data, is stored, its down is refused and changes nothing.
#[tokio::test]
async fn oauth_flow_down_is_refused_once_the_business_app_left_data() {
    use jt_app::ports::UnitOfWork;
    let down = std::fs::read_to_string(migrations_dir().join("0023_oauth_flow.down.sql")).unwrap();
    for case in ["message", "capability"] {
        let db = TestDb::new().await;
        let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
        let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
        let cap = f.capability().await;
        let person = f.insert_person("App").await;
        let mut t = uow.tenant(f.ws).await.unwrap();
        if case == "message" {
            let c = t
                .conversations()
                .upsert_on_inbound(f.conversation(person.id, cap))
                .await
                .unwrap();
            let mut m = f.message(c.id);
            m.direction = jt_inbox::Direction::Outbound;
            m.author = jt_inbox::Author::BusinessApp;
            t.messages().insert_if_new(m).await.unwrap();
        } else {
            let mut c = t.capabilities().find(cap).await.unwrap().unwrap();
            c.connector_public =
                serde_json::json!({ "business_app": { "contacts": { "state": "due" } } });
            t.capabilities().update(c).await.unwrap();
        }
        t.commit().await.unwrap();
        let refused = sqlx::raw_sql(&down)
            .execute(&db.pool)
            .await
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("oauth flow rollback refused"),
            "{case}: {refused}"
        );
        assert!(
            column_exists(&db.pool, ("oauth_pending", "flow")).await,
            "{case}"
        );
    }
}

/// `0024_whatsapp_erasure` lets erasure find a person in the WhatsApp Business app's events:
/// its up and its down are repeatable, and its down is refused, changing nothing, once such an
/// event is stored (events are never deleted, and the older functions could not find the person
/// in it).
#[tokio::test]
async fn whatsapp_erasure_migration_is_repeatable_and_its_down_refuses_stored_app_events() {
    let db = TestDb::new().await; // already migrated up, 0024 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0024_whatsapp_erasure.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0024_whatsapp_erasure.down.sql")).unwrap();
    let run = |sql: &str| {
        let pool = db.pool.clone();
        let sql = sql.to_owned();
        async move { sqlx::raw_sql(&sql).execute(&pool).await }
    };
    // Whether the erasure functions are this migration's: the mask takes a thread.
    let current = || {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, serde_json::Value>(
                "select inbox_mask_personal('{\"thread\":\"905321234567\"}')",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
                == serde_json::json!({ "thread": "" })
        }
    };
    let (ws, _) = db.seed_workspace("whatsapp-erasure").await;
    let insert = |kind: &'static str, payload: serde_json::Value| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            sqlx::query(
                "insert into inbound_events(id,workspace_id,provider,external_id,kind,payload,received_at)                  values($1,$2,'meta',$3,$4,$5,now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(Uuid::now_v7().to_string())
            .bind(kind)
            .bind(payload)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    };

    assert!(current().await);
    // A Messenger echo is not the app's: the down still runs, twice over, and the up again.
    insert(
        "message_echo",
        serde_json::json!({ "messaging": { "mid": "m" } }),
    )
    .await;
    for _ in 0..2 {
        run(&down).await.unwrap();
        assert!(!current().await);
    }
    for _ in 0..2 {
        run(&up).await.unwrap();
        assert!(current().await);
    }
    // Each of the app's events refuses the down, which then changes nothing.
    for (kind, payload) in [
        ("history", serde_json::json!({ "thread": "905321234567" })),
        ("contact_sync", serde_json::json!({ "state_sync": {} })),
        (
            "message_echo",
            serde_json::json!({ "echo": { "to": "905321234567" } }),
        ),
    ] {
        let fresh = TestDb::new().await;
        let (ws, _) = fresh.seed_workspace("app-event").await;
        let mut tx = TenantTx::begin(&fresh.pool, ws).await.unwrap();
        sqlx::query(
            "insert into inbound_events(id,workspace_id,provider,external_id,kind,payload,received_at)              values($1,$2,'meta','app-event',$3,$4,now())",
        )
        .bind(Uuid::now_v7())
        .bind(ws.as_uuid())
        .bind(kind)
        .bind(payload)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let refused = sqlx::raw_sql(&down)
            .execute(&fresh.pool)
            .await
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("whatsapp erasure rollback refused"),
            "{kind}: {refused}"
        );
        let still: serde_json::Value =
            sqlx::query_scalar("select inbox_mask_personal('{\"thread\":\"x\"}')")
                .fetch_one(&fresh.pool)
                .await
                .unwrap();
        assert_eq!(still, serde_json::json!({ "thread": "" }), "{kind}");
    }
}

/// `0018_tiktok_webhooks` lets inbound events be TikTok's; its up and its down are repeatable,
/// and its down is refused, changing nothing, once a TikTok event is stored (events are never
/// deleted, so the narrower check could not hold it).
#[tokio::test]
async fn tiktok_webhooks_migration_is_repeatable_and_its_down_refuses_stored_events() {
    let db = TestDb::new().await; // already migrated up, 0018 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0018_tiktok_webhooks.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0018_tiktok_webhooks.down.sql")).unwrap();
    let run = |sql: &str| {
        let pool = db.pool.clone();
        let sql = sql.to_owned();
        async move { sqlx::raw_sql(&sql).execute(&pool).await }
    };
    let check = || {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "select pg_get_constraintdef(oid) from pg_constraint \
                 where conname = 'inbound_events_provider_check'",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let (ws, _) = db.seed_workspace("tiktok-hooks").await;
    let insert = |provider: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let result = sqlx::query(
                "insert into inbound_events(id,workspace_id,provider,external_id,kind,payload,received_at) \
                 values($1,$2,$3,$4,'authorization.removed','{}',now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(provider)
            .bind(Uuid::now_v7().to_string())
            .execute(tx.conn())
            .await;
            match result {
                Ok(_) => {
                    tx.commit().await.unwrap();
                    None
                }
                Err(e) => {
                    tx.rollback().await.unwrap();
                    e.as_database_error()
                        .and_then(|d| d.code())
                        .map(|c| c.into_owned())
                }
            }
        }
    };

    // Without TikTok events the down narrows the check, twice over; the up widens it again.
    assert!(check().await.contains("'tiktok'"));
    for _ in 0..2 {
        run(&down).await.unwrap();
        let narrowed = check().await;
        assert!(!narrowed.contains("tiktok"), "{narrowed}");
        assert!(narrowed.contains("'mail'"), "{narrowed}");
        assert_eq!(insert("tiktok").await.as_deref(), Some("23514"));
    }
    for _ in 0..2 {
        run(&up).await.unwrap();
        assert!(check().await.contains("'tiktok'"));
    }
    assert_eq!(insert("tiktok").await, None);
    assert_eq!(insert("unknown").await.as_deref(), Some("23514"));

    // With one stored, the down is refused and leaves the check and the event as they were.
    let refused = run(&down).await.unwrap_err().to_string();
    assert!(
        refused.contains("tiktok webhooks rollback refused"),
        "{refused}"
    );
    assert!(check().await.contains("'tiktok'"));
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    let kept: i64 =
        sqlx::query_scalar("select count(*) from inbound_events where provider = 'tiktok'")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(kept, 1);
}

#[tokio::test]
async fn device_bridge_migration_is_repeatable_and_grants_only_the_system_owner_and_manager() {
    let db = TestDb::new().await; // already migrated up, 0017 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0017_device_bridge.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0017_device_bridge.down.sql")).unwrap();
    let run = |sql: &str| {
        let pool = db.pool.clone();
        let sql = sql.to_owned();
        async move { sqlx::raw_sql(&sql).execute(&pool).await.unwrap() }
    };
    let as_strings =
        |keys: &[&str]| -> Vec<String> { keys.iter().map(|k| (*k).to_owned()).collect() };
    let keys = ["devices.work", "devices.bridge"];
    let base = ["workspace.read", "team.manage"];

    // A second workspace holds a custom role keyed like a system one: only `is_system` tells
    // them apart.
    let (ws, other_ws) = (Uuid::now_v7(), Uuid::now_v7());
    let (owner, manager, rep, custom, custom_manager) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    for (id, name) in [(ws, "devices"), (other_ws, "other")] {
        sqlx::query(
            "insert into workspaces (id, name, slug, status) values ($1, $2, $3, 'active')",
        )
        .bind(id)
        .bind(name)
        .bind(format!("{name}-{}", id.simple()))
        .execute(tx.conn())
        .await
        .unwrap();
    }
    let roles: [(Uuid, Uuid, &str, bool, Vec<&str>); 5] = [
        (owner, ws, "owner", true, base.to_vec()),
        // Already granted one of the two (say, by hand): it is not granted twice.
        (
            manager,
            ws,
            "manager",
            true,
            [&base[..], &["devices.work"]].concat(),
        ),
        (rep, ws, "rep", true, vec!["workspace.read"]),
        (
            custom,
            ws,
            "analyst",
            false,
            [&base[..], &["devices.work"]].concat(),
        ),
        (
            custom_manager,
            other_ws,
            "manager",
            false,
            vec!["workspace.read"],
        ),
    ];
    for (id, workspace, key, is_system, permissions) in &roles {
        sqlx::query(
            "insert into roles (id, workspace_id, key, name, permissions, is_system) \
             values ($1, $2, $3, $3, $4, $5)",
        )
        .bind(id)
        .bind(workspace)
        .bind(key)
        .bind(permissions)
        .bind(is_system)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    // Up, twice: the system owner and manager gain exactly the missing keys, once, in order.
    for _ in 0..2 {
        run(&up).await;
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        for role in [owner, manager] {
            assert_eq!(
                role_permissions(&db.pool, role).await,
                as_strings(&[&base[..], &keys[..]].concat())
            );
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(
            role_permissions(&db.pool, custom).await,
            as_strings(&[&base[..], &["devices.work"]].concat())
        );
        assert_eq!(
            role_permissions(&db.pool, custom_manager).await,
            ["workspace.read"]
        );
    }

    // Down, twice: the two tables go, and the two keys leave the system owner and manager only.
    for _ in 0..2 {
        run(&down).await;
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 2);
        for index in DEVICE_BRIDGE_INDEXES {
            assert!(!index_exists(&db.pool, index).await, "{index}");
        }
        for role in [owner, manager] {
            assert_eq!(role_permissions(&db.pool, role).await, as_strings(&base));
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(
            role_permissions(&db.pool, custom).await,
            as_strings(&[&base[..], &["devices.work"]].concat())
        );
        assert_eq!(
            role_permissions(&db.pool, custom_manager).await,
            ["workspace.read"]
        );
    }

    // Up again: the tables are back, with their indexes, forced row-level security and one policy
    // each.
    run(&up).await;
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    for index in DEVICE_BRIDGE_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    for (table, policy) in DEVICE_BRIDGE_TABLES {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        let policies: i64 = sqlx::query_scalar(
            "select count(*) from pg_policies where schemaname = current_schema() \
             and tablename = $1 and policyname = $2",
        )
        .bind(table)
        .bind(policy)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(policies, 1, "{table}");
    }
}

#[tokio::test]
async fn migration_round_trip_23_36_23_36() {
    let db = TestDb::new().await;
    // Newest first: the mail files and the leads tables reference the inbox tables, the planned
    // posts the materials library and the Studio tables, the materials library the Studio tables,
    // the public items and the call tables the inbox tables.
    project_tables_down(&db.pool).await;
    material_tables_down(&db.pool).await;
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0028_mail_files.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0027_distribution.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0026_outreach.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0022_studio_posts.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0021_studio_materials.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0020_prospects.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0019_inbox_public.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0018_tiktok_webhooks.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0017_device_bridge.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0016_voice_bridge.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0015_voice_calls.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!("../../../../migrations/0009_studio.down.sql"))
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0008_inbox_compliance.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(table_count(&db.pool).await, 41);
    assert!(index_exists(&db.pool, "messages_external_lookup").await);
    assert!(index_exists(&db.pool, "messages_echo_candidates").await);
    assert!(index_exists(&db.pool, "outbox_message_lookup").await);
    assert!(column_exists(&db.pool, ("conversations", "created_at")).await);
    assert!(column_exists(&db.pool, ("conversations", "updated_at")).await);
    assert!(column_exists(&db.pool, ("conversations", "activity_revision")).await);
    assert!(column_exists(&db.pool, ("conversations", "last_inbound_identity_id")).await);
    assert!(column_exists(&db.pool, ("messages", "sender_identity_id")).await);
    assert!(column_exists(&db.pool, ("journeys", "reducer_revision")).await);
    assert!(column_exists(&db.pool, ("workspace_policies", "inbox_status_labels")).await);
    let (ws, _) = db.seed_workspace("inbox-policy-roundtrip").await;
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("insert into workspace_policies (workspace_id,agent_checkin_interval_minutes,updated_at,inbox_status_labels) values ($1,60,now(),$2)")
        .bind(ws.as_uuid()).bind(serde_json::json!({"new":"Yeni"})).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let dir = migrations_dir();
    let down = std::fs::read_to_string(dir.join("0006_inbox.down.sql")).unwrap();
    let up = std::fs::read_to_string(dir.join("0006_inbox.up.sql")).unwrap();
    for _ in 0..2 {
        sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
        assert_eq!(table_count(&db.pool).await, 28);
        assert!(!index_exists(&db.pool, "messages_external_lookup").await);
        assert!(!index_exists(&db.pool, "messages_echo_candidates").await);
        assert!(!index_exists(&db.pool, "outbox_message_lookup").await);
        assert!(!column_exists(&db.pool, ("conversations", "created_at")).await);
        assert!(!column_exists(&db.pool, ("conversations", "updated_at")).await);
        assert!(!column_exists(&db.pool, ("conversations", "activity_revision")).await);
        assert!(!column_exists(&db.pool, ("conversations", "last_inbound_identity_id")).await);
        assert!(!column_exists(&db.pool, ("messages", "sender_identity_id")).await);
        assert!(!column_exists(&db.pool, ("journeys", "reducer_revision")).await);
        assert!(!column_exists(&db.pool, ("workspace_policies", "inbox_status_labels")).await);
        assert!(!column_exists(&db.pool, ("lost_reasons", "key")).await);
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        let interval: i32 = sqlx::query_scalar(
            "select agent_checkin_interval_minutes from workspace_policies where workspace_id=$1",
        )
        .bind(ws.as_uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(interval, 60);
    }
    for _ in 0..2 {
        sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
        assert_eq!(table_count(&db.pool).await, 41);
        assert!(index_exists(&db.pool, "messages_external_lookup").await);
        assert!(index_exists(&db.pool, "messages_echo_candidates").await);
        assert!(index_exists(&db.pool, "outbox_message_lookup").await);
        assert!(column_exists(&db.pool, ("conversations", "created_at")).await);
        assert!(column_exists(&db.pool, ("conversations", "updated_at")).await);
        assert!(column_exists(&db.pool, ("conversations", "activity_revision")).await);
        assert!(column_exists(&db.pool, ("conversations", "last_inbound_identity_id")).await);
        assert!(column_exists(&db.pool, ("messages", "sender_identity_id")).await);
        assert!(column_exists(&db.pool, ("journeys", "reducer_revision")).await);
        assert!(column_exists(&db.pool, ("workspace_policies", "inbox_status_labels")).await);
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        let labels: serde_json::Value = sqlx::query_scalar(
            "select inbox_status_labels from workspace_policies where workspace_id=$1",
        )
        .bind(ws.as_uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(labels, serde_json::json!({}));
    }
}

#[tokio::test]
async fn inbox_policy_round_trip_preserves_existing_labels() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("policy-round-trip").await;
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("insert into workspace_policies(workspace_id,agent_checkin_interval_minutes,updated_at,inbox_status_labels,inbox_policy) values ($1,60,now(),$2,$3)")
        .bind(ws.as_uuid()).bind(serde_json::json!({"new":"Yeni"})).bind(serde_json::json!({"unreachable_threshold":5})).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let up = include_str!("../../../../migrations/0007_inbox_policy.up.sql");
    let down = include_str!("../../../../migrations/0007_inbox_policy.down.sql");
    for sql in [down, down, up, up] {
        sqlx::raw_sql(sql).execute(&db.pool).await.unwrap();
    }
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let labels: serde_json::Value = sqlx::query_scalar(
        "select inbox_status_labels from workspace_policies where workspace_id=$1",
    )
    .bind(ws.as_uuid())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(labels, serde_json::json!({"new":"Yeni"}));
    assert!(column_exists(&db.pool, ("workspace_policies", "inbox_policy")).await);
}

#[tokio::test]
async fn migration_round_trip_36_48_36_48() {
    compliance_round_trip_preserving_people().await;
}

// Historical plan name; the unreleased compliance migration is actually 0008.
#[tokio::test]
async fn attribution_0007_up_down_up_preserves_unrelated_rows() {
    compliance_round_trip_preserving_people().await;
}

async fn compliance_round_trip_preserving_people() {
    let db = TestDb::new().await;
    // Newest first: the mail files and the leads tables reference the inbox tables, the planned
    // posts the materials library and the Studio tables, the materials library the Studio tables.
    project_tables_down(&db.pool).await;
    material_tables_down(&db.pool).await;
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0028_mail_files.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0027_distribution.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0026_outreach.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0022_studio_posts.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0021_studio_materials.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0020_prospects.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0019_inbox_public.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0018_tiktok_webhooks.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0017_device_bridge.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0016_voice_bridge.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0015_voice_calls.down.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!("../../../../migrations/0009_studio.down.sql"))
        .execute(&db.pool)
        .await
        .unwrap();
    let (ws, _) = db.seed_workspace("compliance-roundtrip").await;
    let person = Uuid::now_v7();
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("insert into people(id,workspace_id,display_name,first_touch,created_at,updated_at) values($1,$2,'Keep me','{}',now(),now())")
        .bind(person).bind(ws.as_uuid()).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let up = include_str!("../../../../migrations/0008_inbox_compliance.up.sql");
    let down = include_str!("../../../../migrations/0008_inbox_compliance.down.sql");
    assert_eq!(table_count(&db.pool).await, 53);
    for sql in [down, down] {
        sqlx::raw_sql(sql).execute(&db.pool).await.unwrap();
        assert_eq!(table_count(&db.pool).await, 41);
        assert!(!sqlx::query_scalar::<_,bool>("select exists(select 1 from information_schema.columns where table_name='capabilities' and column_name='iys_sealed')").fetch_one(&db.pool).await.unwrap());
        assert!(!function_exists(&db.pool, "inbox_erasure_matches").await);
        assert!(!function_exists(&db.pool, "journey_attribution_immutable").await);
        assert!(!index_exists(&db.pool, "journey_attribution_ad_idx").await);
    }
    for sql in [up, up] {
        sqlx::raw_sql(sql).execute(&db.pool).await.unwrap();
        assert_eq!(table_count(&db.pool).await, 53);
        let slot:(String,String)=sqlx::query_as("select data_type,is_nullable from information_schema.columns where table_name='capabilities' and column_name='iys_sealed'").fetch_one(&db.pool).await.unwrap();
        assert_eq!(slot, ("bytea".into(), "YES".into()));
        assert!(index_exists(&db.pool, "journey_attribution_ad_idx").await);
    }
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let name: String = sqlx::query_scalar("select display_name from people where id=$1")
        .bind(person)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(name, "Keep me");
}

#[tokio::test]
async fn studio_migration_up_down_up() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("studio-roundtrip").await;
    let up = include_str!("../../../../migrations/0009_studio.up.sql");
    let down = include_str!("../../../../migrations/0009_studio.down.sql");
    // The materials library references the Studio tables, the planned posts both, public
    // subjects Studio publications: reverted first, newest first, and applied again last.
    let materials_up = include_str!("../../../../migrations/0021_studio_materials.up.sql");
    let materials_down = include_str!("../../../../migrations/0021_studio_materials.down.sql");
    let posts_up = include_str!("../../../../migrations/0022_studio_posts.up.sql");
    let posts_down = include_str!("../../../../migrations/0022_studio_posts.down.sql");
    let public_up = include_str!("../../../../migrations/0019_inbox_public.up.sql");
    let public_down = include_str!("../../../../migrations/0019_inbox_public.down.sql");
    let id = Uuid::now_v7();
    let h = Uuid::now_v7();
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("insert into strategy_versions(id,workspace_id,number,status,sections,created_by_component,created_at) values($1,$2,1,'draft','{}','test','2026-10-24T00:00:00Z')").bind(id).bind(ws.as_uuid()).execute(tx.conn()).await.unwrap();
    sqlx::query("insert into strategy_hypotheses(version_id,workspace_id,hypothesis_id,title,segment_key,angle,channel,metric,prior_confidence,state,position) values($1,$2,$3,'keep','all','help','any','reply',0.7,'added',0)").bind(id).bind(ws.as_uuid()).bind(h).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    project_tables_down(&db.pool).await;
    material_tables_down(&db.pool).await;
    for sql in [
        posts_down,
        materials_down,
        up,
        public_down,
        down,
        down,
        up,
        up,
        public_up,
        materials_up,
        posts_up,
        include_str!("../../../../migrations/0029_material_intelligence.up.sql"),
        include_str!("../../../../migrations/0030_material_productions.up.sql"),
        include_str!("../../../../migrations/0031_production_projects.up.sql"),
        include_str!("../../../../migrations/0032_workspace_modules.up.sql"),
        include_str!("../../../../migrations/0033_drop_commissions.up.sql"),
        include_str!("../../../../migrations/0037_social_accounts.up.sql"),
        include_str!("../../../../migrations/0040_ads_campaigns.up.sql"),
        include_str!("../../../../migrations/0045_agent_wake.up.sql"),
        include_str!("../../../../migrations/0046_knowledge_base.up.sql"),
        include_str!("../../../../migrations/0047_inbox_auto_reply.up.sql"),
        include_str!("../../../../migrations/0048_inbox_person_latest.up.sql"),
        include_str!("../../../../migrations/0049_owner_notices.up.sql"),
        include_str!("../../../../migrations/0050_auto_reply_orders.up.sql"),
        include_str!("../../../../migrations/0051_auto_reply_reenter.up.sql"),
        include_str!("../../../../migrations/0052_knowledge_proposal_card_key.up.sql"),
        include_str!("../../../../migrations/0053_studio_brand.up.sql"),
        include_str!("../../../../migrations/0054_composed_material_analysis.up.sql"),
        include_str!("../../../../migrations/0055_message_media.up.sql"),
        include_str!("../../../../migrations/0056_auto_reply_owner_items.up.sql"),
        include_str!("../../../../migrations/0057_prospect_purpose.up.sql"),
        include_str!("../../../../migrations/0058_content_studio.up.sql"),
        include_str!("../../../../migrations/0059_content_studio_redaction.up.sql"),
        include_str!("../../../../migrations/0060_whatsapp_user_erasure.up.sql"),
        include_str!("../../../../migrations/0061_chat_files_every_channel.up.sql"),
        include_str!("../../../../migrations/0062_chat_content_every_kind.up.sql"),
        include_str!("../../../../migrations/0063_email_files_by_their_bytes.up.sql"),
        include_str!("../../../../migrations/0064_mcp_oauth.up.sql"),
        include_str!("../../../../migrations/0065_inbox_latest_first.up.sql"),
        include_str!("../../../../migrations/0066_tiktok_direct_messages.up.sql"),
        include_str!("../../../../migrations/0067_designs.up.sql"),
        include_str!("../../../../migrations/0068_password_resets.up.sql"),
        include_str!("../../../../migrations/0069_flow_records.up.sql"),
        include_str!("../../../../migrations/0070_email_verifications.up.sql"),
        include_str!("../../../../migrations/0071_fix_e12_owner_email.up.sql"),
        include_str!("../../../../migrations/0072_mail_oauth.up.sql"),
        include_str!("../../../../migrations/0073_device_pairings.up.sql"),
        include_str!("../../../../migrations/0074_device_command_private.up.sql"),
        include_str!("../../../../migrations/0075_studio_upload_links.up.sql"),
        include_str!("../../../../migrations/0076_mcp_oauth_clients.up.sql"),
        include_str!("../../../../migrations/0077_journey_touches.up.sql"),
        include_str!("../../../../migrations/0078_sales.up.sql"),
        include_str!("../../../../migrations/0079_ideas.up.sql"),
        include_str!("../../../../migrations/0080_results.up.sql"),
        include_str!("../../../../migrations/0081_telegram.up.sql"),
        include_str!("../../../../migrations/0082_ad_sharing.up.sql"),
        include_str!("../../../../migrations/0083_call_queues.up.sql"),
        include_str!("../../../../migrations/0084_call_inbound.up.sql"),
        include_str!("../../../../migrations/0085_call_recordings.up.sql"),
        include_str!("../../../../migrations/0086_telegram_events.up.sql"),
        include_str!("../../../../migrations/0087_verimor_events.up.sql"),
        include_str!("../../../../migrations/0088_community.up.sql"),
        include_str!("../../../../migrations/0089_customer_thanks.up.sql"),
        include_str!("../../../../migrations/0090_results_reviews.up.sql"),
        include_str!("../../../../migrations/0091_agency_numbers.up.sql"),
        include_str!("../../../../migrations/0092_board.up.sql"),
        include_str!("../../../../migrations/0093_business_setup.up.sql"),
        include_str!("../../../../migrations/0094_ads_book.up.sql"),
        include_str!("../../../../migrations/0095_instagram_unified_flow.up.sql"),
        include_str!("../../../../migrations/0096_api_key_scopes_at.up.sql"),
        include_str!("../../../../migrations/0097_brand_logo.up.sql"),
        include_str!("../../../../migrations/0098_person_relay.up.sql"),
        include_str!("../../../../migrations/0099_showcase.up.sql"),
        include_str!("../../../../migrations/0100_module_sales.up.sql"),
        include_str!("../../../../migrations/0101_service_calls.up.sql"),
        include_str!("../../../../migrations/0103_module_stops.up.sql"),
        include_str!("../../../../migrations/0104_kept_versions.up.sql"),
        include_str!("../../../../migrations/0105_records_end.up.sql"),
        include_str!("../../../../migrations/0106_seller_checks.up.sql"),
        include_str!("../../../../migrations/0107_read_indexes.up.sql"),
        include_str!("../../../../migrations/0108_module_snapshots.up.sql"),
        include_str!("../../../../migrations/0109_module_holds.up.sql"),
        include_str!("../../../../migrations/0110_module_copies.up.sql"),
        include_str!("../../../../migrations/0111_own_fields.up.sql"),
        include_str!("../../../../migrations/0112_module_inspections.up.sql"),
        include_str!("../../../../migrations/0113_conversations_by_creation.up.sql"),
        // Not `0102_english_labels`: it renames labels in tables this going back took away.
    ] {
        sqlx::raw_sql(sql).execute(&db.pool).await.unwrap();
    }
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    let saved: (String,f32,serde_json::Value) = sqlx::query_as("select title,prior_confidence,cadence from strategy_hypotheses where workspace_id = $1 and hypothesis_id = $2").bind(ws.as_uuid()).bind(h).fetch_one(tx.conn()).await.unwrap();
    assert_eq!(saved, ("keep".into(), 0.7, serde_json::json!({})));
    let bypass: bool = sqlx::query_scalar(
        "select rolsuper or rolbypassrls from pg_roles where rolname=current_user",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert!(!bypass);
    let forced: bool = sqlx::query_scalar("select relrowsecurity and relforcerowsecurity from pg_class where relname='studio_learning_applications'").fetch_one(tx.conn()).await.unwrap();
    assert!(forced);
}

/// Reverts `0028_mail_files` (its rows reference `messages`, `people` and `capabilities`) and
/// `0026_outreach`, whose enrollments reference the pool's prospects: every test that runs an
/// older down runs this one first.
async fn outreach_down(pool: &PgPool) {
    mail_files_down(pool).await;
    let down = std::fs::read_to_string(migrations_dir().join("0026_outreach.down.sql")).unwrap();
    try_run(pool, &down).await.unwrap();
    assert_eq!(table_count(pool).await, TABLES_BEFORE_OUTREACH);
}

/// Restore the commission tables, then revert the independent module registry and the project
/// trigger extension before restoring historical schemas. Narrower library-side-table checks
/// intentionally retain these tables in TABLES_AFTER_ALL-based counts.
async fn project_tables_down(pool: &PgPool) {
    // Newest first: the content studio's tables (two of them reference the areas), the automatic
    // replies, the knowledge base (the tests that run this count tables after them), the lane
    // approval record on `studio_control`, then the account snapshots (they reference
    // `capabilities`) and the pause columns on the posting policy.
    for down in [
        include_str!("../../../../migrations/0113_conversations_by_creation.down.sql"),
        include_str!("../../../../migrations/0112_module_inspections.down.sql"),
        include_str!("../../../../migrations/0111_own_fields.down.sql"),
        include_str!("../../../../migrations/0110_module_copies.down.sql"),
        include_str!("../../../../migrations/0109_module_holds.down.sql"),
        include_str!("../../../../migrations/0108_module_snapshots.down.sql"),
        include_str!("../../../../migrations/0107_read_indexes.down.sql"),
        include_str!("../../../../migrations/0106_seller_checks.down.sql"),
        include_str!("../../../../migrations/0105_records_end.down.sql"),
        include_str!("../../../../migrations/0104_kept_versions.down.sql"),
        include_str!("../../../../migrations/0103_module_stops.down.sql"),
        include_str!("../../../../migrations/0102_english_labels.down.sql"),
        include_str!("../../../../migrations/0101_service_calls.down.sql"),
        include_str!("../../../../migrations/0100_module_sales.down.sql"),
        include_str!("../../../../migrations/0099_showcase.down.sql"),
        include_str!("../../../../migrations/0098_person_relay.down.sql"),
        include_str!("../../../../migrations/0097_brand_logo.down.sql"),
        include_str!("../../../../migrations/0095_instagram_unified_flow.down.sql"),
        include_str!("../../../../migrations/0094_ads_book.down.sql"),
        include_str!("../../../../migrations/0093_business_setup.down.sql"),
        include_str!("../../../../migrations/0092_board.down.sql"),
        include_str!("../../../../migrations/0091_agency_numbers.down.sql"),
        include_str!("../../../../migrations/0090_results_reviews.down.sql"),
        include_str!("../../../../migrations/0089_customer_thanks.down.sql"),
        include_str!("../../../../migrations/0088_community.down.sql"),
        include_str!("../../../../migrations/0087_verimor_events.down.sql"),
        include_str!("../../../../migrations/0086_telegram_events.down.sql"),
        include_str!("../../../../migrations/0085_call_recordings.down.sql"),
        include_str!("../../../../migrations/0084_call_inbound.down.sql"),
        include_str!("../../../../migrations/0083_call_queues.down.sql"),
        include_str!("../../../../migrations/0082_ad_sharing.down.sql"),
        include_str!("../../../../migrations/0081_telegram.down.sql"),
        include_str!("../../../../migrations/0080_results.down.sql"),
        include_str!("../../../../migrations/0079_ideas.down.sql"),
        include_str!("../../../../migrations/0078_sales.down.sql"),
        include_str!("../../../../migrations/0077_journey_touches.down.sql"),
        include_str!("../../../../migrations/0076_mcp_oauth_clients.down.sql"),
        include_str!("../../../../migrations/0075_studio_upload_links.down.sql"),
        include_str!("../../../../migrations/0074_device_command_private.down.sql"),
        include_str!("../../../../migrations/0073_device_pairings.down.sql"),
        include_str!("../../../../migrations/0072_mail_oauth.down.sql"),
        include_str!("../../../../migrations/0071_fix_e12_owner_email.down.sql"),
        include_str!("../../../../migrations/0070_email_verifications.down.sql"),
        include_str!("../../../../migrations/0069_flow_records.down.sql"),
        include_str!("../../../../migrations/0068_password_resets.down.sql"),
        include_str!("../../../../migrations/0067_designs.down.sql"),
        include_str!("../../../../migrations/0066_tiktok_direct_messages.down.sql"),
        include_str!("../../../../migrations/0065_inbox_latest_first.down.sql"),
        include_str!("../../../../migrations/0064_mcp_oauth.down.sql"),
        include_str!("../../../../migrations/0063_email_files_by_their_bytes.down.sql"),
        include_str!("../../../../migrations/0062_chat_content_every_kind.down.sql"),
        include_str!("../../../../migrations/0061_chat_files_every_channel.down.sql"),
        include_str!("../../../../migrations/0060_whatsapp_user_erasure.down.sql"),
        include_str!("../../../../migrations/0059_content_studio_redaction.down.sql"),
        include_str!("../../../../migrations/0058_content_studio.down.sql"),
        include_str!("../../../../migrations/0057_prospect_purpose.down.sql"),
        include_str!("../../../../migrations/0056_auto_reply_owner_items.down.sql"),
        include_str!("../../../../migrations/0055_message_media.down.sql"),
        include_str!("../../../../migrations/0054_composed_material_analysis.down.sql"),
        include_str!("../../../../migrations/0053_studio_brand.down.sql"),
        include_str!("../../../../migrations/0052_knowledge_proposal_card_key.down.sql"),
        include_str!("../../../../migrations/0051_auto_reply_reenter.down.sql"),
        include_str!("../../../../migrations/0050_auto_reply_orders.down.sql"),
        include_str!("../../../../migrations/0049_owner_notices.down.sql"),
        include_str!("../../../../migrations/0048_inbox_person_latest.down.sql"),
        include_str!("../../../../migrations/0047_inbox_auto_reply.down.sql"),
        include_str!("../../../../migrations/0046_knowledge_base.down.sql"),
        include_str!("../../../../migrations/0045_agent_wake.down.sql"),
        include_str!("../../../../migrations/0044_content_olay_root.down.sql"),
        include_str!("../../../../migrations/0040_ads_campaigns.down.sql"),
        include_str!("../../../../migrations/0039_general_ad_budget.down.sql"),
        include_str!("../../../../migrations/0038_lane_approval_to_connections.down.sql"),
        include_str!("../../../../migrations/0037_social_accounts.down.sql"),
    ] {
        try_run(pool, down).await.unwrap();
    }
    try_run(
        pool,
        include_str!("../../../../migrations/0036_production_areas.down.sql"),
    )
    .await
    .unwrap();
    try_run(
        pool,
        include_str!("../../../../migrations/0035_module_permissions.down.sql"),
    )
    .await
    .unwrap();
    // The registries first go back to the single Growth Studio entry, so that the registry's own
    // down judges what it seeded.
    let split_down = include_str!("../../../../migrations/0034_split_growth_studio.down.sql");
    try_run(pool, split_down).await.unwrap();
    let commissions_down = include_str!("../../../../migrations/0033_drop_commissions.down.sql");
    try_run(pool, commissions_down).await.unwrap();
    let modules_down = include_str!("../../../../migrations/0032_workspace_modules.down.sql");
    try_run(pool, modules_down).await.unwrap();
    let down = include_str!("../../../../migrations/0031_production_projects.down.sql");
    try_run(pool, down).await.unwrap();
}

/// Reverts the material side tables before their older library dependencies.
async fn material_tables_down(pool: &PgPool) {
    for name in ["0030_material_productions", "0029_material_intelligence"] {
        let down =
            std::fs::read_to_string(migrations_dir().join(format!("{name}.down.sql"))).unwrap();
        try_run(pool, &down).await.unwrap();
    }
}

/// Reverts `0028_mail_files` after removing newer material side tables.
async fn mail_files_down(pool: &PgPool) {
    material_tables_down(pool).await;
    let down = std::fs::read_to_string(migrations_dir().join("0028_mail_files.down.sql")).unwrap();
    try_run(pool, &down).await.unwrap();
    assert_eq!(table_count(pool).await, TABLES_BEFORE_MAIL_FILES);
}

/// Runs `sql` as one simple query (a transaction of its own), answering the server's error.
async fn try_run(pool: &PgPool, sql: &str) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(sql).execute(pool).await.map(drop)
}

/// A pool row `0020_prospects` keeps: a prospect of `ws` with one key.
async fn insert_prospect(
    pool: &PgPool,
    ws: Uuid,
    kind: &str,
    value: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query(
        "insert into prospects (workspace_id, id, status, business_name, entity_kind, data, \
         created_at, updated_at) values ($1, $2, 'new', 'Örnek Kafe', 'legal_entity', '{}', now(), now())",
    )
    .bind(ws)
    .bind(id)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "insert into prospect_keys (workspace_id, prospect_id, kind, value) values ($1, $2, $3, $4)",
    )
    .bind(ws)
    .bind(id)
    .bind(kind)
    .bind(value)
    .execute(tx.conn())
    .await?;
    tx.commit().await.unwrap();
    Ok(id)
}

/// A blocklist entry of `ws` with `reason`, expiring in a day when `expires`.
async fn insert_blocklisted(
    pool: &PgPool,
    ws: Uuid,
    reason: &str,
    expires: bool,
) -> Result<(), sqlx::Error> {
    insert_blocklisted_kind(pool, ws, "phone", reason, expires).await
}

/// [`insert_blocklisted`] of a key of `kind`.
async fn insert_blocklisted_kind(
    pool: &PgPool,
    ws: Uuid,
    kind: &str,
    reason: &str,
    expires: bool,
) -> Result<(), sqlx::Error> {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query(
        "insert into prospect_blocklist (workspace_id, kind, key_hash, reason, created_at, expires_at, \
         key_fingerprint) values ($1, $2, $3, $4, now(), case when $5 then now() + interval '1 day' end, \
         '0123456789abcdef')",
    )
    .bind(ws)
    .bind(kind)
    .bind(format!("{:064x}", Uuid::now_v7().as_u128()))
    .bind(reason)
    .bind(expires)
    .execute(tx.conn())
    .await?;
    tx.commit().await.unwrap();
    Ok(())
}

#[tokio::test]
async fn prospects_migration_is_repeatable_and_grants_only_the_system_owner_and_manager() {
    let db = TestDb::new().await; // already migrated up, 0020 included
    outreach_down(&db.pool).await;
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0020_prospects.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0020_prospects.down.sql")).unwrap();
    let as_strings =
        |keys: &[&str]| -> Vec<String> { keys.iter().map(|k| (*k).to_owned()).collect() };
    let keys = ["prospects.work", "prospects.manage"];
    let base = ["workspace.read", "team.manage"];

    // A second workspace holds a custom role keyed like a system one: only `is_system` tells
    // them apart.
    let (ws, other_ws) = (Uuid::now_v7(), Uuid::now_v7());
    let (owner, manager, rep, custom, custom_manager) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    for (id, name) in [(ws, "prospects"), (other_ws, "other")] {
        sqlx::query(
            "insert into workspaces (id, name, slug, status) values ($1, $2, $3, 'active')",
        )
        .bind(id)
        .bind(name)
        .bind(format!("{name}-{}", id.simple()))
        .execute(tx.conn())
        .await
        .unwrap();
    }
    let roles: [(Uuid, Uuid, &str, bool, Vec<&str>); 5] = [
        (owner, ws, "owner", true, base.to_vec()),
        // Already granted one of the two: it is not granted twice.
        (
            manager,
            ws,
            "manager",
            true,
            [&base[..], &["prospects.work"]].concat(),
        ),
        (rep, ws, "rep", true, vec!["workspace.read"]),
        (custom, ws, "analyst", false, vec!["workspace.read"]),
        (
            custom_manager,
            other_ws,
            "manager",
            false,
            vec!["workspace.read"],
        ),
    ];
    for (id, workspace, key, is_system, permissions) in &roles {
        sqlx::query(
            "insert into roles (id, workspace_id, key, name, permissions, is_system) \
             values ($1, $2, $3, $3, $4, $5)",
        )
        .bind(id)
        .bind(workspace)
        .bind(key)
        .bind(permissions)
        .bind(is_system)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    // Up, twice: the system owner and manager gain exactly the missing keys, once, in order.
    for _ in 0..2 {
        try_run(&db.pool, &up).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH);
        for role in [owner, manager] {
            assert_eq!(
                role_permissions(&db.pool, role).await,
                as_strings(&[&base[..], &keys[..]].concat())
            );
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(role_permissions(&db.pool, custom).await, ["workspace.read"]);
        assert_eq!(
            role_permissions(&db.pool, custom_manager).await,
            ["workspace.read"]
        );
        assert!(column_exists(&db.pool, ("workspace_policies", "leads_policy")).await);
    }

    // Down, twice: the five tables and the policy column go, and the two keys leave the system
    // owner and manager only.
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH - 5);
        for index in PROSPECTS_INDEXES {
            assert!(!index_exists(&db.pool, index).await, "{index}");
        }
        assert!(!column_exists(&db.pool, ("workspace_policies", "leads_policy")).await);
        for role in [owner, manager] {
            assert_eq!(role_permissions(&db.pool, role).await, as_strings(&base));
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
    }

    // Up again: the tables are back, with their indexes, forced row-level security and exactly
    // one policy each.
    try_run(&db.pool, &up).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH);
    for index in PROSPECTS_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    for (table, policy) in PROSPECTS_TABLES {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        let policies: Vec<String> = sqlx::query_scalar(
            "select policyname::text from pg_policies where schemaname = current_schema() \
             and tablename = $1",
        )
        .bind(table)
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert_eq!(policies, [policy], "{table}");
    }
}

#[tokio::test]
async fn prospects_down_refuses_while_the_blocklist_holds_an_objection() {
    let db = TestDb::new().await;
    outreach_down(&db.pool).await;
    let down = std::fs::read_to_string(migrations_dir().join("0020_prospects.down.sql")).unwrap();
    let (ws, _) = db.seed_workspace("prospects-down-refusal").await;
    let ws = ws.as_uuid();
    // Rejection memory expires anyway: it does not hold a rollback up.
    insert_blocklisted(&db.pool, ws, "rejected", true)
        .await
        .unwrap();
    for reason in ["do_not_contact", "erased"] {
        insert_blocklisted(&db.pool, ws, reason, false)
            .await
            .unwrap();
        let refused = try_run(&db.pool, &down).await.unwrap_err();
        assert!(
            refused.to_string().contains("0020_prospects down refused"),
            "{refused}"
        );
        assert_eq!(
            table_count(&db.pool).await,
            TABLES_BEFORE_OUTREACH,
            "nothing dropped"
        );
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        sqlx::query("delete from prospect_blocklist where reason = $1")
            .bind(reason)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    try_run(&db.pool, &down).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH - 5);
}

#[tokio::test]
async fn prospects_down_keeps_a_leads_policy_a_workspace_set() {
    let db = TestDb::new().await;
    outreach_down(&db.pool).await;
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0020_prospects.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0020_prospects.down.sql")).unwrap();
    let (ws, _) = db.seed_workspace("prospects-policy-kept").await;
    let stored = serde_json::json!({"prospects": {"rejected_retention_days": 7}});
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into workspace_policies (workspace_id, agent_checkin_interval_minutes, updated_at, \
         leads_policy) values ($1, 60, now(), $2)",
    )
    .bind(ws.as_uuid())
    .bind(&stored)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert!(column_exists(&db.pool, ("workspace_policies", "leads_policy")).await);
    }
    try_run(&db.pool, &up).await.unwrap();
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let kept: serde_json::Value =
        sqlx::query_scalar("select leads_policy from workspace_policies where workspace_id = $1")
            .bind(ws.as_uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(kept, stored);
    // A policy back to `{}` lets the column go.
    sqlx::query("update workspace_policies set leads_policy = '{}' where workspace_id = $1")
        .bind(ws.as_uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    try_run(&db.pool, &down).await.unwrap();
    assert!(!column_exists(&db.pool, ("workspace_policies", "leads_policy")).await);
}

#[tokio::test]
async fn prospect_keys_hard_index_refuses_a_second_phone() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("prospect-keys").await;
    let (other, _) = db.seed_workspace("prospect-keys-other").await;
    let ws = ws.as_uuid();
    insert_prospect(&db.pool, ws, "phone", "+905000000000")
        .await
        .unwrap();
    let err = insert_prospect(&db.pool, ws, "phone", "+905000000000")
        .await
        .unwrap_err();
    assert!(
        err.as_database_error()
            .is_some_and(|e| e.constraint() == Some("prospect_keys_hard")),
        "{err}"
    );
    // Another workspace may hold the same number; soft keys never conflict.
    insert_prospect(&db.pool, other.as_uuid(), "phone", "+905000000000")
        .await
        .unwrap();
    for _ in 0..2 {
        insert_prospect(&db.pool, ws, "domain", "ornek.example.invalid")
            .await
            .unwrap();
        insert_prospect(&db.pool, ws, "name_city", "ornek kafe|istanbul")
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn blocklist_holds_hard_keys_only() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("prospect-blocklist-hard").await;
    let ws = ws.as_uuid();
    for kind in ["phone", "email", "instagram", "tiktok"] {
        insert_blocklisted_kind(&db.pool, ws, kind, "do_not_contact", false)
            .await
            .unwrap();
    }
    for soft in ["domain", "name_city"] {
        let err = insert_blocklisted_kind(&db.pool, ws, soft, "do_not_contact", false)
            .await
            .unwrap_err();
        assert!(
            err.as_database_error()
                .is_some_and(|e| e.constraint() == Some("prospect_blocklist_kind_check")),
            "{soft}: {err}"
        );
    }
}

#[tokio::test]
async fn a_prospect_is_decided_exactly_when_rejected_or_do_not_contact() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("prospect-decided").await;
    let insert = |status: &'static str, decided: bool| {
        let pool = db.pool.clone();
        let ws = ws.as_uuid();
        async move {
            let mut tx = PlatformTx::begin(&pool).await.unwrap();
            let done = sqlx::query(
                "insert into prospects (workspace_id, id, status, business_name, entity_kind, \
                 data, decided_at, created_at, updated_at) values ($1, $2, $3, 'Örnek Kafe', \
                 'legal_entity', '{}', case when $4 then now() end, now(), now())",
            )
            .bind(ws)
            .bind(Uuid::now_v7())
            .bind(status)
            .bind(decided)
            .execute(tx.conn())
            .await;
            tx.commit().await.unwrap();
            done.map(drop)
        }
    };
    for (status, decided) in [("new", false), ("qualified", false), ("rejected", true)] {
        insert(status, decided).await.unwrap();
    }
    for (status, decided) in [
        ("new", true),
        ("rejected", false),
        ("do_not_contact", false),
    ] {
        let err = insert(status, decided).await.unwrap_err();
        assert!(
            err.as_database_error()
                .is_some_and(|e| e.constraint() == Some("prospects_decided_check")),
            "{status}: {err}"
        );
    }
}

#[tokio::test]
async fn blocklist_reason_and_expiry_agree() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("prospect-blocklist").await;
    let ws = ws.as_uuid();
    insert_blocklisted(&db.pool, ws, "rejected", true)
        .await
        .unwrap();
    insert_blocklisted(&db.pool, ws, "do_not_contact", false)
        .await
        .unwrap();
    insert_blocklisted(&db.pool, ws, "erased", false)
        .await
        .unwrap();
    for (reason, expires) in [
        ("rejected", false),
        ("do_not_contact", true),
        ("erased", true),
    ] {
        let err = insert_blocklisted(&db.pool, ws, reason, expires)
            .await
            .unwrap_err();
        assert!(
            err.as_database_error()
                .is_some_and(|e| e.constraint() == Some("prospect_blocklist_expiry_check")),
            "{reason}: {err}"
        );
    }
}

/// The tables of `0027_distribution`, each with its one row-level policy.
const DISTRIBUTION_TABLES: [(&str, &str); 3] = [
    ("rep_profiles", "rep_profiles_ws"),
    ("distribution_rules", "distribution_rules_ws"),
    ("journey_assignments", "journey_assignments_ws"),
];

/// The indexes of `0027_distribution` beyond its primary keys and unique constraints.
const DISTRIBUTION_INDEXES: [&str; 4] = [
    "journey_assignments_live",
    "journey_assignments_sla",
    "journey_assignments_journey",
    "journey_assignments_log",
];

#[tokio::test]
async fn distribution_up_and_down_are_repeatable() {
    let db = TestDb::new().await; // already migrated up, 0021 included
    outreach_down(&db.pool).await;
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0027_distribution.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0027_distribution.down.sql")).unwrap();
    for _ in 0..2 {
        try_run(&db.pool, &up).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH);
    }
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH - 3);
        for index in DISTRIBUTION_INDEXES {
            assert!(!index_exists(&db.pool, index).await, "{index}");
        }
        assert!(!function_exists(&db.pool, "journey_assignments_guard").await);
        assert!(!column_exists(&db.pool, ("people", "recipient_kind")).await);
    }
    try_run(&db.pool, &up).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH);
    assert!(column_exists(&db.pool, ("people", "recipient_kind")).await);
    assert!(function_exists(&db.pool, "journey_assignments_guard").await);
    for index in DISTRIBUTION_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    for (table, policy) in DISTRIBUTION_TABLES {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        let policies: Vec<String> = sqlx::query_scalar(
            "select policyname::text from pg_policies where schemaname = current_schema() \
             and tablename = $1",
        )
        .bind(table)
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert_eq!(policies, [policy], "{table}");
    }
}

#[tokio::test]
async fn distribution_down_keeps_a_recipient_kind_a_person_holds() {
    let db = TestDb::new().await;
    outreach_down(&db.pool).await;
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0027_distribution.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0027_distribution.down.sql")).unwrap();
    let (ws, _) = db.seed_workspace("distribution-kind-kept").await;
    let person = Uuid::now_v7();
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into people (workspace_id, id, display_name, company, first_touch, created_at, \
         updated_at, recipient_kind) values ($1, $2, 'Ornek', 'Ornek Kafe', \
         '{\"source\": \"form\", \"at\": \"2026-11-03T00:00:00Z\"}', now(), now(), 'business')",
    )
    .bind(ws.as_uuid())
    .bind(person)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_OUTREACH - 3);
        assert!(column_exists(&db.pool, ("people", "recipient_kind")).await);
    }
    try_run(&db.pool, &up).await.unwrap();
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let kept: String =
        sqlx::query_scalar("select recipient_kind from people where workspace_id = $1 and id = $2")
            .bind(ws.as_uuid())
            .bind(person)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(kept, "business");
}

/// The tables of `0026_outreach`, each with its one row-level policy.
const OUTREACH_TABLES: [(&str, &str); 4] = [
    ("outreach_templates", "outreach_templates_ws"),
    ("outreach_campaigns", "outreach_campaigns_ws"),
    ("outreach_enrollments", "outreach_enrollments_ws"),
    ("outreach_sends", "outreach_sends_ws"),
];

/// The indexes of `0026_outreach` beyond its primary keys and unique constraints.
const OUTREACH_INDEXES: [&str; 9] = [
    "outreach_templates_list",
    "outreach_campaigns_running",
    "outreach_campaigns_list",
    "outreach_enrollments_one_active",
    "outreach_enrollments_due",
    "outreach_sends_mailbox_day",
    "outreach_sends_campaign",
    "outreach_sends_domain",
    "outreach_sends_enrollment",
];

#[tokio::test]
async fn outreach_migration_is_repeatable_and_grants_only_the_system_owner_and_manager() {
    let db = TestDb::new().await; // already migrated up, 0022 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0026_outreach.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0026_outreach.down.sql")).unwrap();
    let as_strings =
        |keys: &[&str]| -> Vec<String> { keys.iter().map(|k| (*k).to_owned()).collect() };
    let keys = ["outreach.work", "outreach.manage"];
    let base = ["workspace.read", "prospects.work"];

    let (ws, other_ws) = (Uuid::now_v7(), Uuid::now_v7());
    let (owner, manager, rep, custom, custom_manager) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    for (id, name) in [(ws, "outreach"), (other_ws, "other")] {
        sqlx::query(
            "insert into workspaces (id, name, slug, status) values ($1, $2, $3, 'active')",
        )
        .bind(id)
        .bind(name)
        .bind(format!("{name}-{}", id.simple()))
        .execute(tx.conn())
        .await
        .unwrap();
    }
    let roles: [(Uuid, Uuid, &str, bool, Vec<&str>); 5] = [
        (owner, ws, "owner", true, base.to_vec()),
        // Already granted one of the two: it is not granted twice.
        (
            manager,
            ws,
            "manager",
            true,
            [&base[..], &["outreach.work"]].concat(),
        ),
        (rep, ws, "rep", true, vec!["workspace.read"]),
        (custom, ws, "outreach_lead", false, vec!["workspace.read"]),
        (
            custom_manager,
            other_ws,
            "manager",
            false,
            vec!["workspace.read"],
        ),
    ];
    for (id, workspace, key, is_system, permissions) in &roles {
        sqlx::query(
            "insert into roles (id, workspace_id, key, name, permissions, is_system) \
             values ($1, $2, $3, $3, $4, $5)",
        )
        .bind(id)
        .bind(workspace)
        .bind(key)
        .bind(permissions)
        .bind(is_system)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    // Up, twice: the system owner and manager gain exactly the missing keys, once, in order.
    for _ in 0..2 {
        try_run(&db.pool, &up).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        for role in [owner, manager] {
            assert_eq!(
                role_permissions(&db.pool, role).await,
                as_strings(&[&base[..], &keys[..]].concat())
            );
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(role_permissions(&db.pool, custom).await, ["workspace.read"]);
        assert_eq!(
            role_permissions(&db.pool, custom_manager).await,
            ["workspace.read"]
        );
    }

    // Down, twice: the four tables go, and the two keys leave the system owner and manager only
    // (the mail files, which name none of them, stay).
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 4);
        for index in OUTREACH_INDEXES {
            assert!(!index_exists(&db.pool, index).await, "{index}");
        }
        for role in [owner, manager] {
            assert_eq!(role_permissions(&db.pool, role).await, as_strings(&base));
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
    }

    // Up again: the tables are back, with their indexes, forced row-level security and exactly
    // one policy each.
    try_run(&db.pool, &up).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    for index in OUTREACH_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    for (table, policy) in OUTREACH_TABLES {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        let policies: Vec<String> = sqlx::query_scalar(
            "select policyname::text from pg_policies where schemaname = current_schema() \
             and tablename = $1",
        )
        .bind(table)
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert_eq!(policies, [policy], "{table}");
    }
}

/// An enrollment's checks: a stopped or skipped one names its reason, an active one its next
/// send, and a person is active in one campaign at most.
#[tokio::test]
async fn outreach_enrollment_checks_hold() {
    let db = TestDb::new().await;
    let (ws, _) = db.seed_workspace("outreach-checks").await;
    let ws = ws.as_uuid();
    let (mailbox, version, campaign, other_campaign, person) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let system = serde_json::json!({"system": {"component": "test"}});
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into capabilities (id, workspace_id, kind_key, name, reach, status, created_at, \
         updated_at) values ($1, $2, 'mailbox', 'Satis', 'connector', 'declared', now(), now())",
    )
    .bind(mailbox)
    .bind(ws)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "insert into strategy_versions (id, workspace_id, number, status, created_at, \
         created_by_component) values ($1, $2, 1, 'approved', now(), 'test')",
    )
    .bind(version)
    .bind(ws)
    .execute(tx.conn())
    .await
    .unwrap();
    for id in [campaign, other_campaign] {
        sqlx::query(
            "insert into outreach_campaigns (workspace_id, id, name, mailbox_id, status, \
             definition, revision, strategy_version_id, created_by, created_at, updated_at, \
             launched_at) values ($1, $2, 'Ekim', $3, 'running', '{}', 1, $4, $5, now(), now(), \
             now())",
        )
        .bind(ws)
        .bind(id)
        .bind(mailbox)
        .bind(version)
        .bind(&system)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    sqlx::query(
        "insert into people (workspace_id, id, display_name, company, first_touch, created_at, \
         updated_at) values ($1, $2, 'Ornek', 'Ornek Kafe', \
         '{\"source\": \"form\", \"at\": \"2026-11-03T00:00:00Z\"}', now(), now())",
    )
    .bind(ws)
    .bind(person)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let insert =
        |campaign: Uuid, status: &'static str, reason: Option<&'static str>, next: bool| {
            let pool = db.pool.clone();
            async move {
                let mut tx = PlatformTx::begin(&pool).await.unwrap();
                let result = sqlx::query(
                    "insert into outreach_enrollments (workspace_id, id, campaign_id, person_id, \
                 status, reason, next_send_at, enrolled_at) values ($1, $2, $3, $4, $5, $6, \
                 case when $7 then now() end, now())",
                )
                .bind(ws)
                .bind(Uuid::now_v7())
                .bind(campaign)
                .bind(person)
                .bind(status)
                .bind(reason)
                .bind(next)
                .execute(tx.conn())
                .await;
                if result.is_ok() {
                    tx.commit().await.unwrap();
                }
                result.map(|_| ()).map_err(|e| e.to_string())
            }
        };
    // Breaking a check: a stop without its reason, a reason on an active row, an active row
    // without its next send.
    for (status, reason, next) in [
        ("stopped", None, false),
        ("active", Some("replied"), true),
        ("active", None, false),
    ] {
        let err = insert(campaign, status, reason, next).await.unwrap_err();
        assert!(err.contains("outreach_enrollments"), "{err}");
    }
    insert(campaign, "active", None, true).await.unwrap();
    // A second active enrollment of the person, in another campaign, is refused; a skipped one
    // is kept.
    let err = insert(other_campaign, "active", None, true)
        .await
        .unwrap_err();
    assert!(err.contains("outreach_enrollments_one_active"), "{err}");
    insert(other_campaign, "skipped", Some("active_elsewhere"), false)
        .await
        .unwrap();
}

/// Runs `sql` on `pool`, answering the error's text when it fails.
async fn try_sql(pool: &PgPool, sql: &str) -> Result<(), String> {
    sqlx::raw_sql(sql)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The definition of the check constraint `name`.
async fn check_definition(pool: &PgPool, name: &str) -> String {
    sqlx::query_scalar("select pg_get_constraintdef(oid) from pg_constraint where conname = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A person, an `instagram` capability, a conversation and an inbound message in a new workspace
/// (`ids` = workspace, capability, conversation, message), through the repos.
async fn inbox_rows(db: &TestDb) -> (jt_tenancy::WorkspaceId, Uuid, Uuid, Uuid) {
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let m = f.comment_message(c.id, "c1", 0).await;
    (f.ws, cap.as_uuid(), c.id.as_uuid(), m.as_uuid())
}

/// The three tables of `0019_inbox_public` force row-level security, each under its one policy;
/// the indexes of `public_items` exist.
#[tokio::test]
async fn public_tables_force_rls_with_one_policy() {
    let db = TestDb::new().await;
    for (table, policy) in INBOX_PUBLIC_TABLES {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        let policies: Vec<String> = sqlx::query_scalar(
            "select policyname::text from pg_policies where schemaname = current_schema() \
             and tablename = $1",
        )
        .bind(table)
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert_eq!(policies, [policy], "{table}");
    }
    for index in INBOX_PUBLIC_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    // A tenant sees only its own items.
    let (ws, cap, conversation, message) = inbox_rows(&db).await;
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query(
        "insert into public_items (workspace_id,id,capability_id,conversation_id,message_id,kind,\
         external_id,root_external_id,created_at,answer,updated_at) \
         values ($1,$2,$3,$4,$5,'comment','c1','c1',now(),'{\"state\":\"awaiting\"}',now())",
    )
    .bind(ws.as_uuid())
    .bind(Uuid::now_v7())
    .bind(cap)
    .bind(conversation)
    .bind(message)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (other, _) = db.seed_workspace("other-public").await;
    let mut tx = TenantTx::begin(&db.pool, other).await.unwrap();
    let seen: i64 = sqlx::query_scalar("select count(*) from public_items")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(seen, 0);
    tx.rollback().await.unwrap();
}

/// `answer_state` is derived from the stored answer's `state` tag and cannot be written.
#[tokio::test]
async fn answer_state_is_generated() {
    let db = TestDb::new().await;
    let (ws, cap, conversation, message) = inbox_rows(&db).await;
    let id = Uuid::now_v7();
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query(
        "insert into public_items (workspace_id,id,capability_id,conversation_id,message_id,kind,\
         external_id,root_external_id,created_at,answer,updated_at) \
         values ($1,$2,$3,$4,$5,'comment','c1','c1',now(),$6,now())",
    )
    .bind(ws.as_uuid())
    .bind(id)
    .bind(cap)
    .bind(conversation)
    .bind(message)
    .bind(serde_json::json!({"state": "pending", "message_id": message}))
    .execute(tx.conn())
    .await
    .unwrap();
    let state: String = sqlx::query_scalar("select answer_state from public_items where id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(state, "pending");
    tx.commit().await.unwrap();
    for refused in [
        "update public_items set answer_state = 'answered' where id = $1",
        "update public_items set answer = '{\"state\":\"lost\"}' where id = $1",
        "update public_items set answer = '{\"by\":\"us\"}' where id = $1",
    ] {
        let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
        let e = sqlx::query(refused).bind(id).execute(tx.conn()).await;
        assert!(e.is_err(), "{refused}");
        tx.rollback().await.unwrap();
    }
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query("update public_items set answer = '{\"state\":\"expired\",\"at\":\"2026-10-30T10:00:00Z\"}' where id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    let state: String = sqlx::query_scalar("select answer_state from public_items where id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(state, "expired");
    tx.rollback().await.unwrap();
}

/// A reply held for approval is an outbox row of its own state.
#[tokio::test]
async fn outbox_accepts_held() {
    let db = TestDb::new().await;
    let (ws, cap, conversation, message) = inbox_rows(&db).await;
    let insert = |state: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let done = sqlx::query(
                "insert into outbox (workspace_id,id,conversation_id,message_id,capability_id,intent,\
                 expected_generation,state,created_at,updated_at) \
                 values ($1,$2,$3,$4,$5,'{}',0,$6,now(),now())",
            )
            .bind(ws.as_uuid())
            .bind(Uuid::now_v7())
            .bind(conversation)
            .bind(message)
            .bind(cap)
            .bind(state)
            .execute(tx.conn())
            .await;
            match done {
                Ok(_) => tx.commit().await.map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            }
        }
    };
    insert("held").await.unwrap();
    assert!(insert("waiting").await.is_err());
}

/// `0019_inbox_public` repeats, and its down refuses, changing nothing, while a row needs the wider
/// checks: a marketplace inbound event (events are never deleted) or a reply held for approval.
/// Without such rows it narrows both checks back and drops the three tables. Run here over a
/// database `0043_remove_marketplace` has narrowed already: 0019's up widens its checks again.
#[tokio::test]
async fn inbox_public_down_refuses_while_rows_need_the_wider_checks() {
    let db = TestDb::new().await; // already migrated up, 0019 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0019_inbox_public.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0019_inbox_public.down.sql")).unwrap();
    // The marketplaces' providers are allowed or not; TikTok's stays either way (0018 owns it).
    let wide = |definition: String| {
        ["'mail'", "'tiktok'", "'trendyol'", "'hepsiburada'"]
            .iter()
            .all(|p| definition.contains(p))
    };
    let narrow = |definition: String| {
        definition.contains("'mail'")
            && definition.contains("'tiktok'")
            && !definition.contains("'trendyol'")
            && !definition.contains("'hepsiburada'")
    };
    let has_held = |definition: &str| definition.contains("'held'");

    // Up again, twice: nothing changes.
    for _ in 0..2 {
        try_sql(&db.pool, &up).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        assert!(wide(
            check_definition(&db.pool, "inbound_events_provider_check").await
        ));
        assert!(has_held(
            &check_definition(&db.pool, "outbox_state_check").await
        ));
        assert!(constraint_exists(&db.pool, CONVERSATION_CAPABILITY_KEY).await);
    }
    // Down twice, without rows that need the wider checks: they narrow and the tables go.
    for _ in 0..2 {
        try_sql(&db.pool, &down).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 3);
        assert!(narrow(
            check_definition(&db.pool, "inbound_events_provider_check").await
        ));
        assert!(!has_held(
            &check_definition(&db.pool, "outbox_state_check").await
        ));
        for index in INBOX_PUBLIC_INDEXES {
            assert!(!index_exists(&db.pool, index).await, "{index}");
        }
        assert!(!constraint_exists(&db.pool, CONVERSATION_CAPABILITY_KEY).await);
    }
    for _ in 0..2 {
        try_sql(&db.pool, &up).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    }

    // A held reply refuses the down.
    let (ws, cap, conversation, message) = inbox_rows(&db).await;
    let held = Uuid::now_v7();
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query(
        "insert into outbox (workspace_id,id,conversation_id,message_id,capability_id,intent,\
         expected_generation,state,created_at,updated_at) \
         values ($1,$2,$3,$4,$5,'{}',0,'held',now(),now())",
    )
    .bind(ws.as_uuid())
    .bind(held)
    .bind(conversation)
    .bind(message)
    .bind(cap)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let e = try_sql(&db.pool, &down).await.unwrap_err();
    assert!(e.contains("held for approval"), "{e}");
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    assert!(has_held(
        &check_definition(&db.pool, "outbox_state_check").await
    ));
    // Once it is approved or discarded, the down goes through; up brings everything back.
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query("update outbox set state = 'refused' where workspace_id = $1 and id = $2")
        .bind(ws.as_uuid())
        .bind(held)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    try_sql(&db.pool, &down).await.unwrap();
    try_sql(&db.pool, &up).await.unwrap();

    // A marketplace event refuses it for good: events are never deleted.
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query(
        "insert into inbound_events (id,workspace_id,provider,external_id,kind,payload,received_at) \
         values ($1,$2,'trendyol','q:1:open:','question','{}',now())",
    )
    .bind(Uuid::now_v7())
    .bind(ws.as_uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        let e = try_sql(&db.pool, &down).await.unwrap_err();
        assert!(e.contains("marketplace events"), "{e}");
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        assert!(wide(
            check_definition(&db.pool, "inbound_events_provider_check").await
        ));
    }
}

/// `0060_whatsapp_user_erasure` lets erasure find and mask a WhatsApp customer known by their
/// business-scoped user id: once migrated up, the matcher finds the person by a message's, a
/// contact's, a status's and an app echo's user id, and the mask blanks the ids by their
/// names (a bare `user_id`, a member's in our payloads, stays) and the bare ones inside a
/// `system` message. Its down is refused while a `whatsapp_user` identity is stored, changing
/// nothing; without one it puts back schema 59's functions, and both repeat. Functions only:
/// the rows of the people, identities and events stay exactly as they were.
#[tokio::test]
async fn whatsapp_user_erasure_matches_and_masks_the_user_id_and_changes_no_row() {
    use jt_app::ports::UnitOfWork;
    use jt_inbox::{Identity, IdentityChannel, IdentityId};
    const USER: &str = "TR.1000000000000000001";
    let db = TestDb::new().await; // already migrated up, 0060 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0060_whatsapp_user_erasure.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0060_whatsapp_user_erasure.down.sql")).unwrap();
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.account("whatsapp_cloud", "5555555555").await;
    let person = f.insert_person("By user id").await;
    let identity = IdentityId::new_v7();
    let mut r = uow.tenant(f.ws).await.unwrap();
    r.identities()
        .insert(Identity {
            id: identity,
            workspace_id: f.ws,
            person_id: person.id,
            channel: IdentityChannel::WhatsAppUser,
            value_normalized: USER.into(),
            value_display: USER.into(),
            active: true,
            first_seen_at: jt_testkit::fakes::FIXED_NOW,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let payloads = [
        serde_json::json!({"message": {"from_user_id": USER, "id": "wamid.M1"}}),
        serde_json::json!({"message": {"id": "wamid.M2"}, "contact": {"user_id": USER}}),
        serde_json::json!({"status": {"id": "wamid.S1", "recipient_user_id": USER}}),
        serde_json::json!({"echo": {"id": "wamid.E1", "to_user_id": USER}}),
    ];
    let mut tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
    for (n, payload) in payloads.iter().enumerate() {
        sqlx::query(
            "insert into inbound_events(id,workspace_id,capability_id,provider,external_id,kind,payload,received_at) \
             values($1,$2,$3,'meta',$4,'message',$5,now())",
        )
        .bind(Uuid::now_v7())
        .bind(f.ws.as_uuid())
        .bind(cap.as_uuid())
        .bind(format!("wamid.TEST-USER-{n}"))
        .bind(payload)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let rows = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, f.ws).await.unwrap();
            let mut all = vec![];
            for table in ["people", "identities", "inbound_events"] {
                let v: serde_json::Value = sqlx::query_scalar(&format!(
                    "select coalesce(jsonb_agg(to_jsonb(t) order by t.id), '[]') from {table} t \
                     where workspace_id = $1"
                ))
                .bind(f.ws.as_uuid())
                .fetch_one(tx.conn())
                .await
                .unwrap();
                all.push(v);
            }
            all
        }
    };
    // Whether each payload names the person (the matcher answers null, not false, for none).
    let found = || {
        let pool = db.pool.clone();
        let payloads = payloads.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, f.ws).await.unwrap();
            let mut found = vec![];
            for payload in &payloads {
                let hit: Option<bool> =
                    sqlx::query_scalar("select inbox_event_person($1,$2,$3,$4)")
                        .bind(f.ws.as_uuid())
                        .bind(cap.as_uuid())
                        .bind(payload)
                        .bind(person.id.as_uuid())
                        .fetch_one(tx.conn())
                        .await
                        .unwrap();
                found.push(hit == Some(true));
            }
            found
        }
    };
    // Whether the mask is this migration's (`true`) or schema 59's (`false`); a mix fails.
    let current = || {
        let pool = db.pool.clone();
        async move {
            let masked: serde_json::Value = sqlx::query_scalar("select inbox_mask_personal($1)")
                .bind(serde_json::json!({"from_user_id": USER, "to_user_id": USER,
                    "user_id": "member-1",
                    "system": {"type": "user_changed_user_id", "user_id": USER}}))
                .fetch_one(&pool)
                .await
                .unwrap();
            let theirs = serde_json::json!({"from_user_id": "", "to_user_id": "",
                "user_id": "member-1",
                "system": {"type": "user_changed_user_id", "user_id": ""}});
            match masked["from_user_id"].as_str() {
                Some("") if masked == theirs => true,
                Some(USER) if masked["system"]["user_id"] == USER => false,
                _ => panic!("a mix of the two: {masked}"),
            }
        }
    };
    assert!(current().await);
    assert_eq!(found().await, [true; 4]);
    // While the identity is stored, the down is refused and changes nothing.
    let refused = sqlx::raw_sql(&down)
        .execute(&db.pool)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("whatsapp user erasure rollback refused"),
        "{refused}"
    );
    assert!(current().await);
    assert_eq!(found().await, [true; 4]);
    // Without it, the down and the up each run twice, and no row changes.
    let mut tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
    sqlx::query("delete from identities where workspace_id = $1 and id = $2")
        .bind(f.ws.as_uuid())
        .bind(identity.as_uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let before = rows().await;
    for _ in 0..2 {
        sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
        assert!(!current().await);
        assert_eq!(rows().await, before);
    }
    for _ in 0..2 {
        sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
        assert!(current().await);
        assert_eq!(rows().await, before);
    }
    // The up replaces two functions; the down checks, then replaces the same two.
    let statements = |sql: &str| {
        sql.lines()
            .filter(|l| {
                [
                    "create", "alter", "insert", "update", "delete", "drop", "do ",
                ]
                .iter()
                .any(|s| l.starts_with(s))
            })
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let functions = [
        "create or replace function inbox_mask_personal(v jsonb) returns jsonb language plpgsql immutable as $$",
        "create or replace function inbox_event_person(ws uuid, cap uuid, p jsonb, person uuid)",
    ];
    assert_eq!(statements(&up), functions);
    assert_eq!(
        statements(&down),
        [
            "do $$ declare previous text; has_rows boolean; begin",
            functions[0],
            functions[1],
        ]
    );
}

/// Going back to the release before 0060 as `docs/operations/deployment.md` says, on a database
/// holding a person known by number and id, a person known only by id, and a merge that moved an
/// id: the documented transaction runs; afterwards no identity names a kind the release before
/// does not know (each row reads with its strict channel set), nothing references a removed
/// row, the merge's record no longer names it, and the functions and version are schema 59's.
/// The release then migrates up again.
#[tokio::test]
async fn going_back_past_0060_as_documented_leaves_what_the_release_before_reads() {
    use jt_app::ports::UnitOfWork;
    use jt_app::usecases::inbox::{consumer, merge};
    use jt_connector::{EventKind, InboundEvent, InboundEventId, Provider};
    /// The identity kinds of the release before 0060, as its `IdentityChannel` reads them.
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    #[allow(dead_code)]
    enum Before {
        Phone,
        Email,
        InstagramDm,
        Messenger,
        Webchat,
        InstagramCommenter,
        FacebookCommenter,
    }
    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct BeforeIdentity {
        id: Uuid,
        person_id: Uuid,
        channel: Before,
        value_normalized: String,
    }
    let db = TestDb::new().await;
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.account("whatsapp_cloud", "5555555555").await;
    let deps = jt_testkit::fakes::deps(uow.clone());
    let at = jt_testkit::fakes::FIXED_NOW;
    // A message from `number` and/or `user`, consumed at once.
    let message = |id: &str, number: Option<&str>, user: Option<&str>| {
        let mut m = serde_json::json!({"id": id, "timestamp": "1790000000", "type": "text",
            "text": {"body": "Merhaba"}});
        let mut c = serde_json::json!({"profile": {"name": "Test"}});
        if let Some(n) = number {
            m["from"] = serde_json::json!(n);
            c["wa_id"] = serde_json::json!(n);
        }
        if let Some(u) = user {
            m["from_user_id"] = serde_json::json!(u);
            c["user_id"] = serde_json::json!(u);
        }
        InboundEvent {
            id: InboundEventId::new_v7(),
            workspace_id: f.ws,
            capability_id: Some(cap),
            provider: Provider::Meta,
            external_id: id.into(),
            kind: EventKind::Message,
            payload: serde_json::json!({"message": m, "contact": c}),
            received_at: at,
            processed_at: None,
        }
    };
    for event in [
        // Known by both.
        message(
            "wamid.TEST-BACK-1",
            Some("905551110001"),
            Some("TR.1000000000000000001"),
        ),
        // Known only by id.
        message("wamid.TEST-BACK-2", None, Some("TR.1000000000000000002")),
        // Met by number, then by id alone, then by both: two people and a merge suggestion.
        message("wamid.TEST-BACK-3", Some("905551110003"), None),
        message("wamid.TEST-BACK-4", None, Some("TR.1000000000000000003")),
        message(
            "wamid.TEST-BACK-5",
            Some("905551110003"),
            Some("TR.1000000000000000003"),
        ),
    ] {
        let mut r = uow.tenant(f.ws).await.unwrap();
        r.inbound_events().insert_if_new(event, None).await.unwrap();
        r.commit().await.unwrap();
        let report = consumer::consume_workspace(&deps, f.ws, at).await;
        assert_eq!(report.failed, 0, "{report:?}");
    }
    let owner = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: jt_ledger::Actor::Human { user_id: f.user },
        permissions: jt_tenancy::SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: at,
        agent_connection_id: None,
    };
    let suggestion = merge::list(&deps, &owner)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.row)
        .find(|m| m.status == "suggested")
        .expect("a merge suggestion");
    let by_number: Uuid = {
        let mut tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
        sqlx::query_scalar(
            "select person_id from identities where workspace_id = $1 and value_normalized = $2",
        )
        .bind(f.ws.as_uuid())
        .bind("+905551110003")
        .fetch_one(tx.conn())
        .await
        .unwrap()
    };
    // One open journey each: the one met by id alone is won first, so the merge may go.
    let by_id = if suggestion.source_id.as_uuid() == by_number {
        suggestion.target_id
    } else {
        suggestion.source_id
    };
    let journey = uow
        .tenant(f.ws)
        .await
        .unwrap()
        .journeys()
        .open_for(by_id)
        .await
        .unwrap()
        .expect("an open journey");
    jt_app::usecases::inbox::journeys::report(
        &deps,
        &owner,
        journey.id,
        serde_json::from_value(serde_json::json!({"kind": "won", "idempotency_key": "won",
            "payload": {"product": "Test", "amount_minor": 100, "currency": "TRY"}}))
        .unwrap(),
    )
    .await
    .unwrap();
    merge::apply(
        &deps,
        &owner,
        suggestion.id,
        serde_json::from_value(serde_json::json!({ "keep": by_number })).unwrap(),
    )
    .await
    .unwrap();
    let user_ids: Vec<Uuid> = {
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        sqlx::query_scalar("select id from identities where channel = 'whatsapp_user'")
            .fetch_all(tx.conn())
            .await
            .unwrap()
    };
    assert_eq!(user_ids.len(), 3);
    // The merge's record names the id it moved, and messages and conversations name the ids.
    let named: (bool, i64) = {
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        sqlx::query_as(
            "select exists(select 1 from merges m, jsonb_array_elements(m.moved_snapshot->'identities') e              where (e->>'id')::uuid = any($1)),              (select count(*) from messages where sender_identity_id = any($1))              + (select count(*) from conversations where last_inbound_identity_id = any($1))",
        )
        .bind(&user_ids)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    };
    assert!(named.0, "the merge moved an id");
    assert!(named.1 >= 2, "{named:?}");

    // The documented transactions, newest first, each `\i` line read from the file it names.
    let docs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/operations/deployment.md"),
    )
    .unwrap();
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox by creation 0113",
        "0113_conversations_by_creation",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "module inspections 0112",
        "0112_module_inspections",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "own fields 0111", "0111_own_fields").await;
    going_back_as_documented(&db.pool, &docs, "module copies 0110", "0110_module_copies").await;
    going_back_as_documented(&db.pool, &docs, "held modules 0109", "0109_module_holds").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "kept modules 0108",
        "0108_module_snapshots",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "read indexes 0107", "0107_read_indexes").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "sellers the reviewer knows 0106",
        "0106_seller_checks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "end of records 0105", "0105_records_end").await;
    going_back_as_documented(&db.pool, &docs, "kept versions 0104", "0104_kept_versions").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "stopped versions 0103",
        "0103_module_stops",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "English labels 0102",
        "0102_english_labels",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "services 0101", "0101_service_calls").await;
    going_back_as_documented(&db.pool, &docs, "module sales 0100", "0100_module_sales").await;
    going_back_as_documented(&db.pool, &docs, "showcase 0099", "0099_showcase").await;
    going_back_as_documented(&db.pool, &docs, "a person's yes 0098", "0098_person_relay").await;
    going_back_as_documented(&db.pool, &docs, "brand logo 0097", "0097_brand_logo").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "key permissions 0096",
        "0096_api_key_scopes_at",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Instagram Unified Login 0095",
        "0095_instagram_unified_flow",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ads book 0094", "0094_ads_book").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "business setup 0093",
        "0093_business_setup",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ideas board 0092", "0092_board").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agency numbers 0091",
        "0091_agency_numbers",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "reviews 0090", "0090_results_reviews").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "customer thanks 0089",
        "0089_customer_thanks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "Comments 0088", "0088_community").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Verimor events 0087",
        "0087_verimor_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Telegram events 0086",
        "0086_telegram_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "call recordings 0085",
        "0085_call_recordings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "call inbound 0084", "0084_call_inbound").await;
    going_back_as_documented(&db.pool, &docs, "call queues 0083", "0083_call_queues").await;
    going_back_as_documented(&db.pool, &docs, "ad sharing 0082", "0082_ad_sharing").await;
    going_back_as_documented(&db.pool, &docs, "Telegram 0081", "0081_telegram").await;
    going_back_as_documented(&db.pool, &docs, "past results 0080", "0080_results").await;
    going_back_as_documented(&db.pool, &docs, "ideas 0079", "0079_ideas").await;
    going_back_as_documented(&db.pool, &docs, "sales and orders 0078", "0078_sales").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "journey touches 0077",
        "0077_journey_touches",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "registered MCP clients 0076",
        "0076_mcp_oauth_clients",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agents' upload links 0075",
        "0075_studio_upload_links",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "private device commands 0074",
        "0074_device_command_private",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "device pairing 0073",
        "0073_device_pairings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "mail sign-in 0072", "0072_mail_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "e12 owner address 0071",
        "0071_fix_e12_owner_email",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email verification 0070",
        "0070_email_verifications",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "module graph 0069", "0069_flow_records").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "password reset 0068",
        "0068_password_resets",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "design module 0067", "0067_designs").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "TikTok direct messages 0066",
        "0066_tiktok_direct_messages",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox latest first 0065",
        "0065_inbox_latest_first",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "MCP OAuth 0064", "0064_mcp_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email files 0063",
        "0063_email_files_by_their_bytes",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "chat content 0062",
        "0062_chat_content_every_kind",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "chat files 0061",
        "0061_chat_files_every_channel",
    )
    .await;
    let note = &docs[docs
        .find("### Release note: WhatsApp user ids 0060")
        .expect("the 0060 release note")..];
    let start = note.find("```sql\n").unwrap() + "```sql\n".len();
    let block = &note[start..start + note[start..].find("```").unwrap()];
    let include = "\\i rust/migrations/0060_whatsapp_user_erasure.down.sql";
    assert!(block.contains(include), "{block}");
    let down =
        std::fs::read_to_string(migrations_dir().join("0060_whatsapp_user_erasure.down.sql"))
            .unwrap();
    sqlx::raw_sql(&block.replace(include, &down))
        .execute(&db.pool)
        .await
        .unwrap();

    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let identities: Vec<serde_json::Value> = sqlx::query_scalar(
        "select to_jsonb(i) from identities i where workspace_id = $1 order by id",
    )
    .bind(f.ws.as_uuid())
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let read: Vec<BeforeIdentity> = identities
        .into_iter()
        .map(|v| serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{e}: {v}")))
        .collect();
    let mut numbers: Vec<_> = read.iter().map(|i| i.value_normalized.as_str()).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, ["+905551110001", "+905551110003"]);
    let references: i64 = sqlx::query_scalar(
        "select (select count(*) from messages where sender_identity_id = any($1)) \
         + (select count(*) from conversations where last_inbound_identity_id = any($1))",
    )
    .bind(&user_ids)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(references, 0);
    let snapshots: Vec<serde_json::Value> =
        sqlx::query_scalar("select moved_snapshot from merges where workspace_id = $1")
            .bind(f.ws.as_uuid())
            .fetch_all(tx.conn())
            .await
            .unwrap();
    for snapshot in &snapshots {
        for id in &user_ids {
            assert!(
                !snapshot.to_string().contains(&id.to_string()),
                "{snapshot}"
            );
        }
    }
    // The person known only by id is still there, with no identity.
    let people: i64 = sqlx::query_scalar(
        "select count(*) from people p where p.workspace_id = $1 and p.merged_into is null \
         and not exists (select 1 from identities i where i.person_id = p.id)",
    )
    .bind(f.ws.as_uuid())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(people, 1);
    let version: i64 = sqlx::query_scalar("select max(version) from _sqlx_migrations")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(version, 59);
    let masked: serde_json::Value =
        sqlx::query_scalar("select inbox_mask_personal('{\"from_user_id\":\"x\"}')")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(masked, serde_json::json!({ "from_user_id": "x" }));
    drop(tx);
    // The release can be deployed again: its migrator applies 0060 once more.
    jt_pg::migrate_up(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
}

/// `0025_inbox_public_erasure` puts the erasure additions of `0019_inbox_public` and
/// `0024_whatsapp_erasure` in one definition: once migrated up, the mask blanks a public item's
/// author and the provider's copy of it as well as a WhatsApp Business app thread; its down puts
/// back 0024's mask (the app's keys only), and both repeat.
#[tokio::test]
async fn inbox_public_erasure_joins_both_additions_and_repeats() {
    let db = TestDb::new().await; // already migrated up, 0025 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0025_inbox_public_erasure.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0025_inbox_public_erasure.down.sql")).unwrap();
    let mask = || {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, serde_json::Value>("select inbox_mask_personal($1)")
                .bind(serde_json::json!({
                    "thread": "905321234567",
                    "public": {"author": {"id": "5150"}, "text": "Fiyat?"},
                    "provider_item": {"id": "c-1"}
                }))
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    let joined = serde_json::json!({
        "thread": "", "public": {"author": "", "text": ""}, "provider_item": ""
    });
    let whatsapp_only = serde_json::json!({
        "thread": "", "public": {"author": {"id": "5150"}, "text": ""},
        "provider_item": {"id": "c-1"}
    });
    assert_eq!(mask().await, joined);
    for _ in 0..2 {
        sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
        assert_eq!(mask().await, whatsapp_only);
    }
    for _ in 0..2 {
        sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
        assert_eq!(mask().await, joined);
    }
}

/// `0025_inbox_public_erasure`'s down is refused, changing nothing, once a comment or a question
/// is stored: the older functions it would put back could not find its author.
#[tokio::test]
async fn inbox_public_erasure_down_refuses_stored_public_items() {
    for kind in ["comment", "question"] {
        let db = TestDb::new().await;
        let down =
            std::fs::read_to_string(migrations_dir().join("0025_inbox_public_erasure.down.sql"))
                .unwrap();
        let (ws, _) = db.seed_workspace("public-event").await;
        let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
        sqlx::query(
            "insert into inbound_events(id,workspace_id,provider,external_id,kind,payload,received_at)              values($1,$2,'meta','public-event',$3,$4,now())",
        )
        .bind(Uuid::now_v7())
        .bind(ws.as_uuid())
        .bind(kind)
        .bind(serde_json::json!({"public": {"kind": kind, "author": {"id": "5150"}}}))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let refused = sqlx::raw_sql(&down)
            .execute(&db.pool)
            .await
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("inbox public erasure rollback refused"),
            "{refused}"
        );
        // Nothing changed: the joined mask still blanks a public item's author.
        let masked: serde_json::Value =
            sqlx::query_scalar("select inbox_mask_personal('{\"author\":{\"id\":\"5150\"}}')")
                .fetch_one(&db.pool)
                .await
                .unwrap();
        assert_eq!(masked, serde_json::json!({"author": ""}), "{kind}");
    }
}

/// The indexes of `0028_mail_files` beyond its primary key.
const MAIL_FILES_INDEXES: [&str; 3] = [
    "mail_files_message",
    "mail_files_expiry",
    "mail_files_event",
];

/// `0028_mail_files` applies again and reverts again, each twice; the table forces row-level
/// security under its one policy. Its down is refused, before anything changes, while an outbox
/// entry waiting to be sent (queued or held) names mail files in its email; one that was sent, or
/// that names none, does not hold it back.
#[tokio::test]
async fn mail_files_migration_is_repeatable_and_its_down_refuses_waiting_attachments() {
    let db = TestDb::new().await; // already migrated up
    material_tables_down(&db.pool).await;
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0028_mail_files.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0028_mail_files.down.sql")).unwrap();
    for _ in 0..2 {
        try_run(&db.pool, &up).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 2);
    }
    let forced: bool = sqlx::query_scalar(
        "select relrowsecurity and relforcerowsecurity from pg_class where relname = 'mail_files'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(forced);
    let policies: Vec<String> = sqlx::query_scalar(
        "select policyname::text from pg_policies where schemaname = current_schema() \
         and tablename = 'mail_files'",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(policies, ["mail_files_ws"]);
    for index in MAIL_FILES_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }

    let (ws, cap, conversation, message) = inbox_rows(&db).await;
    let outbox = |state: &'static str, files: serde_json::Value| {
        let pool = db.pool.clone();
        async move {
            let id = Uuid::now_v7();
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            sqlx::query(
                "insert into outbox (workspace_id,id,conversation_id,message_id,capability_id,intent,\
                 expected_generation,state,created_at,updated_at) \
                 values ($1,$2,$3,$4,$5,$6,0,$7,now(),now())",
            )
            .bind(ws.as_uuid())
            .bind(id)
            .bind(conversation)
            .bind(message)
            .bind(cap)
            .bind(serde_json::json!({"mail": {"attachment_files": files}}))
            .bind(state)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }
    };
    let set_state = |id: Uuid, state: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            sqlx::query("update outbox set state = $3 where workspace_id = $1 and id = $2")
                .bind(ws.as_uuid())
                .bind(id)
                .bind(state)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };
    // Sent, or naming no file: nothing waits.
    outbox("sent", serde_json::json!([Uuid::now_v7()])).await;
    outbox("queued", serde_json::json!([])).await;
    for state in ["queued", "held"] {
        let waiting = outbox(state, serde_json::json!([Uuid::now_v7()])).await;
        let refused = try_run(&db.pool, &down).await.unwrap_err().to_string();
        assert!(refused.contains("mail files rollback refused"), "{refused}");
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 2);
        set_state(waiting, "refused").await;
    }
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_BEFORE_MAIL_FILES);
        for index in MAIL_FILES_INDEXES {
            assert!(!index_exists(&db.pool, index).await, "{index}");
        }
    }
    try_run(&db.pool, &up).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 2);
}

#[tokio::test]
async fn drop_commissions_up_and_down_are_repeatable() {
    const TABLES: [(&str, &str); 3] = [
        ("commissions", "commissions_ws"),
        ("commission_default", "commission_default_ws"),
        ("commission_user_rates", "commission_user_rates_ws"),
    ];
    let db = TestDb::new().await; // already migrated up, 0033 included
    let up = include_str!("../../../../migrations/0033_drop_commissions.up.sql");
    let down = include_str!("../../../../migrations/0033_drop_commissions.down.sql");
    let present = |table: &'static str| {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("select to_regclass($1) is not null")
                .bind(format!("public.{table}"))
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    for (table, _) in TABLES {
        assert!(!present(table).await, "{table} is gone after 0033");
    }
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    for _ in 0..2 {
        sqlx::raw_sql(down).execute(&db.pool).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL + 3);
        assert!(index_exists(&db.pool, "commissions_queue_idx").await);
        for (table, policy) in TABLES {
            let forced: bool = sqlx::query_scalar(
                "select relrowsecurity and relforcerowsecurity from pg_class where relname=$1 and relnamespace='public'::regnamespace",
            )
            .bind(table)
            .fetch_one(&db.pool)
            .await
            .unwrap();
            assert!(forced, "{table} forces row-level security again");
            let policies: i64 = sqlx::query_scalar(
                "select count(*) from pg_policies where tablename=$1 and policyname=$2",
            )
            .bind(table)
            .bind(policy)
            .fetch_one(&db.pool)
            .await
            .unwrap();
            assert_eq!(policies, 1, "{table} has its one tenant policy");
        }
    }
    for _ in 0..2 {
        sqlx::raw_sql(up).execute(&db.pool).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        for (table, _) in TABLES {
            assert!(!present(table).await, "{table} is dropped again");
        }
    }
}

/// Inserts a bare active workspace named `name`.
async fn bare_workspace(pool: &PgPool, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query("insert into workspaces (id, name, slug, status) values ($1, $2, $3, 'active')")
        .bind(id)
        .bind(name)
        .bind(format!("{name}-{}", id.simple()))
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// The stored module registry of workspace `ws`, if it has a row.
async fn registry(pool: &PgPool, ws: Uuid) -> Option<serde_json::Value> {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    let data = sqlx::query_scalar("select data from workspace_modules where workspace_id = $1")
        .bind(ws)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    data
}

/// Stores `data` as the module registry of workspace `ws`.
async fn set_registry(pool: &PgPool, ws: Uuid, data: serde_json::Value) {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query(
        "insert into workspace_modules (workspace_id, data) values ($1, $2) \
         on conflict (workspace_id) do update set data = excluded.data",
    )
    .bind(ws)
    .bind(data)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A stored registry entry of builtin module `id`, as the application saves one.
fn module_entry(id: &str, installed: bool, brief: &str) -> serde_json::Value {
    serde_json::json!({
        "blueprint": {"id": id, "name": id, "description": "saved", "version": "1.0",
                      "requirements": ["social_account"], "workflow": ["one"], "builtin": true},
        "installed": installed, "required": false,
        "config": {"brief": brief, "agent_ids": [], "capability_ids": []}, "revision": 3
    })
}

/// The ids of a registry's entries with their `installed` flags, in stored order.
fn installed_of(data: &serde_json::Value) -> Vec<(String, bool)> {
    data["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["blueprint"]["id"].as_str().unwrap().to_owned(),
                m["installed"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// 0034: a stored `growth-studio` entry becomes the four modules with its flag and
/// configuration, a non-legacy or rowless workspace keeps its inbox, a pristine legacy registry
/// is untouched; the down gives the older code back what it knows; up → down → up is stable.
#[tokio::test]
async fn split_growth_studio_round_trip() {
    use serde_json::json;
    let db = TestDb::new().await; // already migrated up, 0034 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0034_split_growth_studio.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0034_split_growth_studio.down.sql")).unwrap();
    let run = |sql: &str| {
        let pool = db.pool.clone();
        let sql = sql.to_owned();
        async move { sqlx::raw_sql(&sql).execute(&pool).await.unwrap() }
    };
    let pool = &db.pool;

    // As the code before 0034 left them.
    let legacy = bare_workspace(pool, "legacy").await;
    set_registry(pool, legacy, json!({"legacy": true, "modules": []})).await;
    let saved = bare_workspace(pool, "saved").await; // a legacy workspace that saved its registry
    set_registry(
        pool,
        saved,
        json!({"legacy": true, "modules": [
            module_entry("inbox", true, ""),
            module_entry("growth-studio", true, "our brief"),
            module_entry("people", false, ""),
        ]}),
    )
    .await;
    let removed = bare_workspace(pool, "removed").await; // it removed the Growth Studio
    set_registry(
        pool,
        removed,
        json!({"legacy": false, "modules": [
            module_entry("inbox", true, ""),
            module_entry("growth-studio", false, "kept brief"),
        ]}),
    )
    .await;
    let rowless = bare_workspace(pool, "rowless").await; // registered after 0032, never saved
    let custom = bare_workspace(pool, "custom").await; // only a custom blueprint was installed
    let custom_entry = json!({
        "blueprint": {"id": "workshop", "name": "Atölye", "description": "", "version": "1",
                      "requirements": [], "workflow": [], "builtin": false},
        "installed": true, "required": false,
        "config": {"brief": "", "agent_ids": [], "capability_ids": []}, "revision": 1
    });
    set_registry(
        pool,
        custom,
        json!({"legacy": false, "modules": [custom_entry]}),
    )
    .await;

    run(&up).await;

    // A pristine legacy registry needs nothing: every builtin reads as installed for it.
    assert_eq!(
        registry(pool, legacy).await.unwrap(),
        json!({"legacy": true, "modules": []})
    );
    // The entry becomes four, in its place, with its flag and configuration.
    let after = registry(pool, saved).await.unwrap();
    assert_eq!(
        installed_of(&after),
        [
            ("inbox".to_owned(), true),
            ("content".to_owned(), true),
            ("social".to_owned(), true),
            ("ads".to_owned(), true),
            ("materials".to_owned(), true),
            ("people".to_owned(), false),
        ]
    );
    for index in 1..=4 {
        let entry = &after["modules"][index];
        assert_eq!(entry["config"]["brief"], "our brief");
        assert_eq!(entry["revision"], 1);
        assert_eq!(entry["blueprint"]["builtin"], true);
        assert_eq!(entry["required"], false);
    }
    assert_eq!(after["modules"][0], module_entry("inbox", true, ""));
    // A removed Growth Studio stays removed, four times.
    let after_removed = registry(pool, removed).await.unwrap();
    assert_eq!(
        installed_of(&after_removed),
        [
            ("inbox".to_owned(), true),
            ("content".to_owned(), false),
            ("social".to_owned(), false),
            ("ads".to_owned(), false),
            ("materials".to_owned(), false),
        ]
    );
    assert_eq!(after_removed["modules"][2]["config"]["brief"], "kept brief");
    // The inbox was installed for everyone because it was required: it stays installed.
    let after_rowless = registry(pool, rowless).await.unwrap();
    assert_eq!(after_rowless["legacy"], false);
    assert_eq!(installed_of(&after_rowless), [("inbox".to_owned(), true)]);
    let after_custom = registry(pool, custom).await.unwrap();
    assert_eq!(
        installed_of(&after_custom),
        [("workshop".to_owned(), true), ("inbox".to_owned(), true)]
    );
    // The application reads these rows as the modules they describe.
    for (data, id, expected) in [
        (&after, "social", true),
        (&after, "materials", true),
        (&after, "people", false),
        (&after_removed, "ads", false),
        (&after_removed, "inbox", true),
        (&after_rowless, "inbox", true),
        (&after_rowless, "content", false),
    ] {
        assert_eq!(
            jt_app::usecases::modules::installed_in(Some(data), id).unwrap(),
            expected,
            "{id}"
        );
    }

    // Again: nothing changes.
    let snapshot = |pool: PgPool| async move {
        let mut rows = Vec::new();
        for ws in [legacy, saved, removed, rowless, custom] {
            rows.push(registry(&pool, ws).await);
        }
        rows
    };
    let first = snapshot(pool.clone()).await;
    run(&up).await;
    assert_eq!(snapshot(pool.clone()).await, first);

    run(&down).await;

    assert_eq!(
        registry(pool, legacy).await.unwrap(),
        json!({"legacy": true, "modules": []})
    );
    let back = registry(pool, saved).await.unwrap();
    assert_eq!(
        installed_of(&back),
        [
            ("inbox".to_owned(), true),
            ("people".to_owned(), false),
            ("growth-studio".to_owned(), true),
        ]
    );
    assert_eq!(back["modules"][2]["config"]["brief"], "our brief");
    let back_removed = registry(pool, removed).await.unwrap();
    assert_eq!(
        installed_of(&back_removed),
        [
            ("inbox".to_owned(), true),
            ("growth-studio".to_owned(), false),
        ]
    );
    assert_eq!(back_removed["modules"][1]["config"]["brief"], "kept brief");
    // What the up seeded is gone: no row again, and the custom blueprint alone again.
    assert_eq!(registry(pool, rowless).await, None);
    assert_eq!(
        registry(pool, custom).await.unwrap(),
        json!({"legacy": false, "modules": [custom_entry]})
    );
    // Down twice is a no-op.
    let reverted = snapshot(pool.clone()).await;
    run(&down).await;
    assert_eq!(snapshot(pool.clone()).await, reverted);

    // Up again gives what the first up gave.
    run(&up).await;
    let second = snapshot(pool.clone()).await;
    assert_eq!(second[0], first[0]);
    for (again, before) in second.iter().zip(&first).skip(1) {
        let (again, before) = (again.as_ref().unwrap(), before.as_ref().unwrap());
        let mut left = installed_of(again);
        let mut right = installed_of(before);
        left.sort();
        right.sort();
        assert_eq!(left, right);
    }
}

/// 0034's down leaves alone what a workspace did after the up: an inbox entry it saved, and a
/// module it installed on its own.
#[tokio::test]
async fn split_growth_studio_down_keeps_what_a_workspace_saved() {
    use serde_json::json;
    let db = TestDb::new().await;
    let down = std::fs::read_to_string(migrations_dir().join("0034_split_growth_studio.down.sql"))
        .unwrap();
    let pool = &db.pool;
    // Registered after 0034, it installed social media (the library came with it) and the inbox,
    // and the application saved the registry with its full blueprints.
    let ws = bare_workspace(pool, "after").await;
    set_registry(
        pool,
        ws,
        json!({"legacy": false, "modules": [
            module_entry("inbox", true, "inbox brief"),
            module_entry("social", true, "social brief"),
            module_entry("materials", true, ""),
            module_entry("ads", false, ""),
        ]}),
    )
    .await;
    sqlx::raw_sql(&down).execute(pool).await.unwrap();
    let back = registry(pool, ws).await.unwrap();
    assert_eq!(
        installed_of(&back),
        [
            ("inbox".to_owned(), true),
            ("growth-studio".to_owned(), true),
        ]
    );
    assert_eq!(
        back["modules"][0],
        module_entry("inbox", true, "inbox brief")
    );
    // Its configuration is that of the first of the four present: social media here.
    assert_eq!(back["modules"][1]["config"]["brief"], "social brief");
}

const MODULE_PERMISSIONS_UP: &str =
    include_str!("../../../../migrations/0035_module_permissions.up.sql");
const MODULE_PERMISSIONS_DOWN: &str =
    include_str!("../../../../migrations/0035_module_permissions.down.sql");

async fn permission_fixture(db: &TestDb, keys: &[&str]) -> (jt_tenancy::WorkspaceId, Uuid, Uuid) {
    let (ws, owner) = db.seed_workspace("module-permissions").await;
    let role = Uuid::now_v7();
    let key = Uuid::now_v7();
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    sqlx::query("insert into roles (id, workspace_id, key, name, permissions, is_system) values ($1,$2,'custom','Custom',$3,false)")
        .bind(role).bind(ws.0).bind(keys).execute(tx.conn()).await.unwrap();
    sqlx::query("insert into api_keys (id, workspace_id, name, prefix, key_hash, scopes, issued_by, status) values ($1,$2,'test','test',$3,$4,$5,'active')")
        .bind(key).bind(ws.0).bind(key.to_string()).bind(keys).bind(owner.0).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    (ws, role, key)
}

async fn assert_stored_permissions(
    db: &TestDb,
    fixture: (jt_tenancy::WorkspaceId, Uuid, Uuid),
    expected: &[&str],
) {
    let (ws, role, key) = fixture;
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    let roles: Vec<String> = sqlx::query_scalar("select permissions from roles where id=$1")
        .bind(role)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    let scopes: Vec<String> = sqlx::query_scalar("select scopes from api_keys where id=$1")
        .bind(key)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(roles, expected);
    assert_eq!(scopes, expected);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn module_permissions_round_trip_roles_and_api_keys() {
    let db = TestDb::new().await;
    let worker = permission_fixture(&db, &["studio.work"]).await;
    let none = permission_fixture(&db, &["workspace.read", "unknown.future"]).await;
    let both = permission_fixture(
        &db,
        &[
            "workspace.read",
            "studio.work",
            "ledger.read",
            "studio.manage",
            "content.work",
            "studio.work",
        ],
    )
    .await;
    let works = ["content.work", "social.work", "ads.work", "materials.work"];
    let expanded = [
        "workspace.read",
        "content.work",
        "social.work",
        "ads.work",
        "materials.work",
        "ledger.read",
        "content.manage",
        "social.manage",
        "ads.manage",
    ];
    for _ in 0..2 {
        try_run(&db.pool, MODULE_PERMISSIONS_UP).await.unwrap();
    }
    assert_stored_permissions(&db, worker, &works).await;
    assert_stored_permissions(&db, none, &["workspace.read", "unknown.future"]).await;
    assert_stored_permissions(&db, both, &expanded).await;
    for _ in 0..2 {
        try_run(&db.pool, MODULE_PERMISSIONS_DOWN).await.unwrap();
    }
    assert_stored_permissions(&db, worker, &["studio.work"]).await;
    assert_stored_permissions(&db, none, &["workspace.read", "unknown.future"]).await;
    assert_stored_permissions(
        &db,
        both,
        &[
            "workspace.read",
            "ledger.read",
            "studio.work",
            "studio.manage",
        ],
    )
    .await;
    for _ in 0..2 {
        try_run(&db.pool, MODULE_PERMISSIONS_UP).await.unwrap();
    }
    assert_stored_permissions(&db, worker, &works).await;
    assert_stored_permissions(&db, none, &["workspace.read", "unknown.future"]).await;
    assert_stored_permissions(
        &db,
        both,
        &[
            "workspace.read",
            "ledger.read",
            "content.work",
            "social.work",
            "ads.work",
            "materials.work",
            "content.manage",
            "social.manage",
            "ads.manage",
        ],
    )
    .await;
}

#[tokio::test]
async fn partial_new_permissions_are_dropped_on_down() {
    let db = TestDb::new().await;
    // Every incomplete nonempty subset must fail closed for both kinds of grant.
    for keys in [
        vec!["content.work", "social.work", "ads.work", "materials.work"],
        vec!["content.manage", "social.manage", "ads.manage"],
    ] {
        for mask in 1..(1 << keys.len()) - 1 {
            let mut partial = vec!["workspace.read"];
            partial.extend(
                keys.iter()
                    .enumerate()
                    .filter(|(i, _)| mask & (1 << i) != 0)
                    .map(|(_, key)| *key),
            );
            let fixture = permission_fixture(&db, &partial).await;
            for _ in 0..2 {
                try_run(&db.pool, MODULE_PERMISSIONS_DOWN).await.unwrap();
            }
            assert_stored_permissions(&db, fixture, &["workspace.read"]).await;
            try_run(&db.pool, MODULE_PERMISSIONS_UP).await.unwrap();
            assert_stored_permissions(&db, fixture, &["workspace.read"]).await;
        }
    }
}

const SOCIAL_ACCOUNTS_UP: &str = include_str!("../../../../migrations/0037_social_accounts.up.sql");
const SOCIAL_ACCOUNTS_DOWN: &str =
    include_str!("../../../../migrations/0037_social_accounts.down.sql");
const LANE_APPROVAL_UP: &str =
    include_str!("../../../../migrations/0038_lane_approval_to_connections.up.sql");
const LANE_APPROVAL_DOWN: &str =
    include_str!("../../../../migrations/0038_lane_approval_to_connections.down.sql");

/// Inserts a connection of `kind` for `ws` whose policy is `policy`.
async fn insert_connection(pool: &PgPool, ws: Uuid, kind: &str, policy: serde_json::Value) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query(
        "insert into capabilities (id, workspace_id, kind_key, name, reach, status, policy, \
         created_at, updated_at) values ($1, $2, $3, $3, 'connector', 'verified', $4, now(), now())",
    )
    .bind(id)
    .bind(ws)
    .bind(kind)
    .bind(policy)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// The stored policy of connection `id`.
async fn connection_policy(pool: &PgPool, id: Uuid) -> serde_json::Value {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    let policy = sqlx::query_scalar("select policy from capabilities where id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    policy
}

/// Stores `lanes` as the lanes of the Studio control of `ws`.
async fn set_lanes(pool: &PgPool, ws: Uuid, lanes: serde_json::Value) {
    let data = serde_json::json!({
        "workspace_id": ws, "brake_engaged": false, "revision": 3, "lanes": lanes,
    });
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query(
        "insert into studio_control (workspace_id, data) values ($1, $2) \
         on conflict (workspace_id) do update set data = excluded.data",
    )
    .bind(ws)
    .bind(data)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The stored Studio control document of `ws`.
async fn control_data(pool: &PgPool, ws: Uuid) -> serde_json::Value {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    let data = sqlx::query_scalar("select data from studio_control where workspace_id = $1")
        .bind(ws)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    data
}

#[tokio::test]
async fn social_accounts_migration_is_repeatable_and_its_down_refuses_a_paused_account() {
    let db = TestDb::new().await; // already migrated up, 0037 included
    let ws = bare_workspace(&db.pool, "social-accounts").await;
    let account = insert_connection(&db.pool, ws, "instagram", serde_json::json!({})).await;
    let columns = [
        ("studio_posting_policy", "paused_capability_ids"),
        ("studio_posting_policy", "revision"),
        ("studio_posting_policy", "provider_scheduling"),
    ];
    let snapshots = || {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "select to_regclass('public.social_account_days') is not null",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    for _ in 0..2 {
        try_run(&db.pool, SOCIAL_ACCOUNTS_UP).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        assert!(snapshots().await);
        for column in columns {
            assert!(column_exists(&db.pool, column).await, "{column:?}");
        }
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class \
             where relname='social_account_days' and relnamespace='public'::regnamespace",
        )
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced);
        let policies: i64 = sqlx::query_scalar(
            "select count(*) from pg_policies where tablename='social_account_days'",
        )
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(policies, 1);
    }

    // A snapshot is an observation: it goes with the table. A pause is a person's choice: the
    // rollback refuses while one stands, and leaves everything as it was.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into social_account_days (workspace_id, capability_id, day, data, read_at) \
         values ($1, $2, '2026-11-09', $3, now())",
    )
    .bind(ws)
    .bind(account)
    .bind(serde_json::json!({"workspace_id": ws, "capability_id": account, "followers": 12}))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "insert into studio_posting_policy (workspace_id, data, tz, floor_days, debounce_minutes, \
         horizon_days, quiet_start_hour, quiet_end_hour, paused_capability_ids) \
         values ($1, '{}', 'UTC', 4, 30, 30, 0, 8, $2)",
    )
    .bind(ws)
    .bind(vec![account])
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        let refused = try_run(&db.pool, SOCIAL_ACCOUNTS_DOWN).await.unwrap_err();
        assert!(refused.to_string().contains("down refused"), "{refused}");
        assert!(snapshots().await);
        for column in columns {
            assert!(column_exists(&db.pool, column).await, "{column:?}");
        }
    }

    // The pause released by a person, the platform's scheduler switched on: refused for that.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "update studio_posting_policy set paused_capability_ids = '{}', \
         provider_scheduling = true where workspace_id = $1",
    )
    .bind(ws)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let refused = try_run(&db.pool, SOCIAL_ACCOUNTS_DOWN).await.unwrap_err();
    assert!(
        refused.to_string().contains("platform''s scheduler")
            || refused.to_string().contains("platform's scheduler"),
        "{refused}"
    );
    assert!(snapshots().await);
    // Switched off again: the down runs, twice, and the up brings the shape back.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "update studio_posting_policy set provider_scheduling = false where workspace_id = $1",
    )
    .bind(ws)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        try_run(&db.pool, SOCIAL_ACCOUNTS_DOWN).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 1);
        assert!(!snapshots().await);
        for column in columns {
            assert!(!column_exists(&db.pool, column).await, "{column:?}");
        }
    }
    try_run(&db.pool, SOCIAL_ACCOUNTS_UP).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    let (paused, revision): (Vec<Uuid>, i64) = {
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        let row = sqlx::query_as(
            "select paused_capability_ids, revision from studio_posting_policy where workspace_id = $1",
        )
        .bind(ws)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    };
    assert!(paused.is_empty());
    assert_eq!(revision, 0);
}

/// Design 2026-11-10 B35, step 2 Review Focus 5: a workspace that had a lane's approval switched
/// on keeps it, connection by connection, and the rollback puts back exactly what was moved.
#[tokio::test]
async fn lane_approval_moves_to_the_connections_and_back() {
    use serde_json::json;
    let db = TestDb::new().await; // already migrated up, 0038 included
    let flag = |policy: &serde_json::Value| policy.get("requires_human_approval").cloned();

    // Organic approval on, paid off: two social accounts (one already asking for approval by a
    // person's own choice, with a cap of its own), an ad account and a mailbox.
    let organic = bare_workspace(&db.pool, "lane-organic").await;
    let instagram = insert_connection(
        &db.pool,
        organic,
        "instagram",
        json!({"requires_human_approval": false, "daily_ops_cap": 5}),
    )
    .await;
    let x = insert_connection(
        &db.pool,
        organic,
        "x",
        json!({"requires_human_approval": true, "daily_ops_cap": 2}),
    )
    .await;
    let organic_ads = insert_connection(&db.pool, organic, "meta_ads", json!({})).await;
    let mailbox = insert_connection(&db.pool, organic, "mailbox", json!({})).await;
    // Paid approval on, with a brake on the organic lane; an ad account whose policy is empty.
    let paid = bare_workspace(&db.pool, "lane-paid").await;
    let ads = insert_connection(&db.pool, paid, "meta_ads", json!({})).await;
    let paid_page = insert_connection(&db.pool, paid, "facebook_page", json!({})).await;
    // Organic approval on and no connection yet.
    let empty = bare_workspace(&db.pool, "lane-empty").await;
    // No approval anywhere; and a workspace whose control holds no lane at all.
    let off = bare_workspace(&db.pool, "lane-off").await;
    let off_page = insert_connection(&db.pool, off, "linkedin_page", json!({})).await;
    let bare = bare_workspace(&db.pool, "lane-bare").await;
    let bare_tiktok = insert_connection(&db.pool, bare, "tiktok", json!({})).await;

    // The state before 0038.
    try_run(&db.pool, LANE_APPROVAL_DOWN).await.unwrap();
    assert!(!column_exists(&db.pool, ("studio_control", "lane_approval_moved")).await);
    let before = [
        (
            organic,
            json!({"organic": {"brake_engaged": false, "requires_human_approval": true},
                   "paid": {"brake_engaged": false, "requires_human_approval": false}}),
        ),
        (
            paid,
            json!({"organic": {"brake_engaged": true, "requires_human_approval": false},
                   "paid": {"brake_engaged": false, "requires_human_approval": true}}),
        ),
        (
            empty,
            json!({"organic": {"brake_engaged": false, "requires_human_approval": true}}),
        ),
        (
            off,
            json!({"organic": {"brake_engaged": false, "requires_human_approval": false}}),
        ),
        (bare, json!({})),
    ];
    for (ws, lanes) in &before {
        set_lanes(&db.pool, *ws, lanes.clone()).await;
    }

    for _ in 0..2 {
        try_run(&db.pool, LANE_APPROVAL_UP).await.unwrap();
        // The lane's connections ask for approval; nothing else of their policy moved.
        assert_eq!(
            connection_policy(&db.pool, instagram).await,
            json!({"requires_human_approval": true, "daily_ops_cap": 5})
        );
        assert_eq!(
            connection_policy(&db.pool, x).await,
            json!({"requires_human_approval": true, "daily_ops_cap": 2})
        );
        assert_eq!(
            connection_policy(&db.pool, ads).await,
            json!({"requires_human_approval": true})
        );
        // Not the other lane's, not another kind's, not another workspace's.
        for untouched in [organic_ads, mailbox, paid_page, off_page, bare_tiktok] {
            assert_eq!(connection_policy(&db.pool, untouched).await, json!({}));
        }
        // No lane holds the switch any more; its brake and the rest of the control stand.
        assert_eq!(
            control_data(&db.pool, organic).await,
            json!({"workspace_id": organic, "brake_engaged": false, "revision": 3,
                   "lanes": {"organic": {"brake_engaged": false},
                             "paid": {"brake_engaged": false}}})
        );
        assert_eq!(
            control_data(&db.pool, paid).await["lanes"],
            json!({"organic": {"brake_engaged": true}, "paid": {"brake_engaged": false}})
        );
        assert_eq!(
            control_data(&db.pool, empty).await["lanes"],
            json!({"organic": {"brake_engaged": false}})
        );
        assert_eq!(
            control_data(&db.pool, off).await["lanes"],
            json!({"organic": {"brake_engaged": false}})
        );
        assert_eq!(control_data(&db.pool, bare).await["lanes"], json!({}));
    }

    // After the migration a person releases one connection the migration flagged, and asks for
    // approval on one it never touched: both are that person's, and the rollback keeps them.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("update capabilities set policy = policy || $2 where id = $1")
        .bind(ads)
        .bind(json!({"requires_human_approval": false}))
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("update capabilities set policy = policy || $2 where id = $1")
        .bind(off_page)
        .bind(json!({"requires_human_approval": true}))
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for _ in 0..2 {
        try_run(&db.pool, LANE_APPROVAL_DOWN).await.unwrap();
        assert!(!column_exists(&db.pool, ("studio_control", "lane_approval_moved")).await);
        // Each lane's switch is back where it was on, and every entry carries the field again.
        for (ws, lanes) in &before[..4] {
            assert_eq!(control_data(&db.pool, *ws).await["lanes"], *lanes, "{ws}");
        }
        assert_eq!(control_data(&db.pool, bare).await["lanes"], json!({}));
        assert_eq!(control_data(&db.pool, organic).await["revision"], json!(3));
        // The flag the migration set is cleared; the one a person had set stays.
        assert_eq!(
            connection_policy(&db.pool, instagram).await,
            json!({"requires_human_approval": false, "daily_ops_cap": 5})
        );
        assert_eq!(
            flag(&connection_policy(&db.pool, x).await),
            Some(json!(true))
        );
        assert_eq!(
            flag(&connection_policy(&db.pool, ads).await),
            Some(json!(false))
        );
        assert_eq!(
            flag(&connection_policy(&db.pool, off_page).await),
            Some(json!(true))
        );
        for untouched in [organic_ads, mailbox, paid_page, bare_tiktok] {
            assert_eq!(connection_policy(&db.pool, untouched).await, json!({}));
        }
    }

    // Up once more: the same move, from the restored state.
    try_run(&db.pool, LANE_APPROVAL_UP).await.unwrap();
    assert!(column_exists(&db.pool, ("studio_control", "lane_approval_moved")).await);
    for id in [instagram, x, ads, off_page] {
        assert_eq!(
            flag(&connection_policy(&db.pool, id).await),
            Some(json!(true)),
            "{id}"
        );
    }
    for untouched in [organic_ads, mailbox, paid_page, bare_tiktok] {
        assert_eq!(connection_policy(&db.pool, untouched).await, json!({}));
    }
    for ws in [organic, paid, empty, off] {
        let lanes = control_data(&db.pool, ws).await["lanes"].clone();
        for (lane, entry) in lanes.as_object().unwrap() {
            assert!(
                entry.get("requires_human_approval").is_none(),
                "{ws} {lane}"
            );
        }
    }
    let moved: Option<serde_json::Value> = {
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        let moved = sqlx::query_scalar(
            "select lane_approval_moved from studio_control where workspace_id = $1",
        )
        .bind(empty)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        moved
    };
    // A lane that was on with no connection is recorded too: the rollback knows it was on.
    assert_eq!(moved, Some(json!({"organic": []})));
}

const GENERAL_BUDGET_UP: &str =
    include_str!("../../../../migrations/0039_general_ad_budget.up.sql");
const GENERAL_BUDGET_DOWN: &str =
    include_str!("../../../../migrations/0039_general_ad_budget.down.sql");

/// Inserts a budget item of `ws` as the tables stood before 0039.
async fn insert_budget_item(
    pool: &PgPool,
    ws: Uuid,
    kind: &str,
    period: &str,
    retired: bool,
) -> Uuid {
    let id = Uuid::now_v7();
    let unit = if kind == "agent_hours" {
        serde_json::json!({"kind": "minutes"})
    } else {
        serde_json::json!({"kind": "currency", "value": "TRY"})
    };
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query(
        "insert into budget_items (id, workspace_id, name, kind, unit, cap, period, created_at, \
         retired_at) values ($1, $2, $3, $3, $4, 1000, $5, now(), \
         case when $6 then now() end)",
    )
    .bind(id)
    .bind(ws)
    .bind(kind)
    .bind(unit)
    .bind(period)
    .bind(retired)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn is_general(pool: &PgPool, id: Uuid) -> bool {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    let general = sqlx::query_scalar("select general from budget_items where id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    general
}

/// Design 2026-11-10 B37: the one ad budget a workspace already used becomes its general ad
/// budget; with none or several a person chooses; and the table keeps the rules from then on.
#[tokio::test]
async fn general_ad_budget_migration_marks_the_only_ad_budget_and_keeps_the_rules() {
    let db = TestDb::new().await; // already migrated up, 0039 included
    try_run(&db.pool, GENERAL_BUDGET_DOWN).await.unwrap();
    let columns = [
        ("budget_items", "general"),
        ("budget_spend_entries", "module"),
        ("budget_spend_entries", "campaign_id"),
    ];
    for column in columns {
        assert!(!column_exists(&db.pool, column).await, "{column:?}");
    }
    // One periodic ad budget; one beside a retired one; two; a total one; a cash item.
    let one = bare_workspace(&db.pool, "general-one").await;
    let only = insert_budget_item(&db.pool, one, "ad_budget", "monthly", false).await;
    let cash = insert_budget_item(&db.pool, one, "cash", "monthly", false).await;
    let after_retired = bare_workspace(&db.pool, "general-retired").await;
    let retired = insert_budget_item(&db.pool, after_retired, "ad_budget", "weekly", true).await;
    let live = insert_budget_item(&db.pool, after_retired, "ad_budget", "weekly", false).await;
    let two = bare_workspace(&db.pool, "general-two").await;
    let first = insert_budget_item(&db.pool, two, "ad_budget", "monthly", false).await;
    let second = insert_budget_item(&db.pool, two, "ad_budget", "daily", false).await;
    let total = bare_workspace(&db.pool, "general-total").await;
    let lifetime = insert_budget_item(&db.pool, total, "ad_budget", "total", false).await;

    try_run(&db.pool, GENERAL_BUDGET_UP).await.unwrap();
    for column in columns {
        assert!(column_exists(&db.pool, column).await, "{column:?}");
    }
    assert!(index_exists(&db.pool, "budget_items_one_general").await);
    for (id, general) in [
        (only, true),
        (live, true),
        (cash, false),
        (retired, false),
        (first, false),
        (second, false),
        (lifetime, false),
    ] {
        assert_eq!(is_general(&db.pool, id).await, general, "{id}");
    }

    // A person takes the mark off; running the up again does not put it back.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("update budget_items set general = false where id = $1")
        .bind(only)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    try_run(&db.pool, GENERAL_BUDGET_UP).await.unwrap();
    assert!(!is_general(&db.pool, only).await);
    assert!(is_general(&db.pool, live).await);

    // The table's rules: only a periodic ad budget in a currency, and one live one a workspace.
    for (sql, id, code) in [
        (
            "update budget_items set general = true where id = $1",
            cash,
            "23514",
        ),
        (
            "update budget_items set general = true where id = $1",
            lifetime,
            "23514",
        ),
    ] {
        let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
        let e = sqlx::query(sql)
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap_err();
        assert_eq!(e.as_database_error().unwrap().code().as_deref(), Some(code));
    }
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("update budget_items set general = true where id = $1")
        .bind(first)
        .execute(tx.conn())
        .await
        .unwrap();
    let e = sqlx::query("update budget_items set general = true where id = $1")
        .bind(second)
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert_eq!(
        e.as_database_error().unwrap().code().as_deref(),
        Some("23505")
    );
    drop(tx);
    // A retired general item does not block a new one.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("update budget_items set general = true where id = $1")
        .bind(retired)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // A spend's module is one of the five that spend.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let spend = "insert into budget_spend_entries (id, workspace_id, budget_item_id, at, amount, \
                 source, module) values ($1, $2, $3, now(), 5, '{\"kind\":\"agent\"}', $4)";
    sqlx::query(spend)
        .bind(Uuid::now_v7())
        .bind(one)
        .bind(only)
        .bind("ads")
        .execute(tx.conn())
        .await
        .unwrap();
    let e = sqlx::query(spend)
        .bind(Uuid::now_v7())
        .bind(one)
        .bind(only)
        .bind("strategy")
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert_eq!(
        e.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    drop(tx);

    // Down, twice: the mark, the rules and the spend's module go; the items stay.
    for _ in 0..2 {
        try_run(&db.pool, GENERAL_BUDGET_DOWN).await.unwrap();
        for column in columns {
            assert!(!column_exists(&db.pool, column).await, "{column:?}");
        }
        assert!(!index_exists(&db.pool, "budget_items_one_general").await);
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    }
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let items: i64 =
        sqlx::query_scalar("select count(*) from budget_items where workspace_id = $1")
            .bind(two)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(items, 2);
    try_run(&db.pool, GENERAL_BUDGET_UP).await.unwrap();
    assert!(is_general(&db.pool, only).await);
}

/// `0042_tiktok_ads_app` lets an authorization of the TikTok for Business app be a pending flow:
/// its up and its down are repeatable, the round trip up, down, up leaves the schema as it was,
/// and its down keeps the widened check while such a flow is pending (it touches no row).
#[tokio::test]
async fn tiktok_ads_app_migration_is_repeatable_and_its_down_keeps_pending_flows() {
    const UP: &str = include_str!("../../../../migrations/0042_tiktok_ads_app.up.sql");
    const DOWN: &str = include_str!("../../../../migrations/0042_tiktok_ads_app.down.sql");
    let db = TestDb::new().await; // already migrated up, 0042 included
    let (ws, owner) = db.seed_workspace("tiktok-ads-app").await;
    // A pending TikTok flow signed in with `app`: `None` when it is stored, else the database's
    // refusal.
    let insert = |app: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let result = sqlx::query(
                "insert into oauth_pending(id,workspace_id,provider,kind_key,app,state_hash,\
                 started_by,assets_public,expires_at,created_at) \
                 values($1,$2,'tiktok','tiktok_ads',$3,$4,$5,'[]',now(),now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(app)
            .bind(Uuid::now_v7().to_string())
            .bind(owner.as_uuid())
            .execute(tx.conn())
            .await;
            match result {
                Ok(_) => {
                    tx.commit().await.unwrap();
                    None
                }
                Err(e) => {
                    tx.rollback().await.unwrap();
                    e.as_database_error()
                        .and_then(|d| d.code())
                        .map(|c| c.into_owned())
                }
            }
        }
    };
    let clear = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            sqlx::query("delete from oauth_pending")
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };
    const CHECK_VIOLATION: &str = "23514";

    // Up, twice: a TikTok for Business flow is stored; an app nobody knows still is not.
    for _ in 0..2 {
        try_run(&db.pool, UP).await.unwrap();
    }
    assert_eq!(insert("tiktok_ads").await, None);
    assert_eq!(
        insert("tiktok_shop").await.as_deref(),
        Some(CHECK_VIOLATION)
    );
    // Down while that flow is pending: the flow stays, and so does the widened check.
    for _ in 0..2 {
        try_run(&db.pool, DOWN).await.unwrap();
    }
    assert_eq!(insert("tiktok_ads").await, None);
    // Down once no such flow is pending: the check is 0041's again, twice over.
    clear().await;
    for _ in 0..2 {
        try_run(&db.pool, DOWN).await.unwrap();
        assert_eq!(insert("tiktok_ads").await.as_deref(), Some(CHECK_VIOLATION));
        // What 0041 let in is still let in: the TikTok app accounts post through.
        assert_eq!(insert("tiktok").await, None);
    }
    // And up again.
    try_run(&db.pool, UP).await.unwrap();
    assert_eq!(insert("tiktok_ads").await, None);
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
}

/// `0041_google_provider` lets a Google sign-in be a pending flow: its up and its down are
/// repeatable, the round trip up, down, up leaves the schema as it was, and its down keeps the
/// widened checks while a Google flow is pending (it touches no row).
#[tokio::test]
async fn google_provider_migration_is_repeatable_and_its_down_keeps_pending_google_flows() {
    const UP: &str = include_str!("../../../../migrations/0041_google_provider.up.sql");
    const DOWN: &str = include_str!("../../../../migrations/0041_google_provider.down.sql");
    let db = TestDb::new().await; // already migrated up, 0041 included
    let (ws, owner) = db.seed_workspace("google-provider").await;
    // A pending flow of `provider` signed in with `app`: `None` when it is stored, else the
    // database's refusal.
    let insert = |provider: &'static str, app: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let result = sqlx::query(
                "insert into oauth_pending(id,workspace_id,provider,kind_key,app,state_hash,\
                 started_by,assets_public,expires_at,created_at) \
                 values($1,$2,$3,'google_ads',$4,$5,$6,'[]',now(),now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(provider)
            .bind(app)
            .bind(Uuid::now_v7().to_string())
            .bind(owner.as_uuid())
            .execute(tx.conn())
            .await;
            match result {
                Ok(_) => {
                    tx.commit().await.unwrap();
                    None
                }
                Err(e) => {
                    tx.rollback().await.unwrap();
                    e.as_database_error()
                        .and_then(|d| d.code())
                        .map(|c| c.into_owned())
                }
            }
        }
    };
    let clear = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            sqlx::query("delete from oauth_pending")
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };
    const CHECK_VIOLATION: &str = "23514";

    // Up, twice: a Google flow is stored; a provider nobody knows still is not.
    for _ in 0..2 {
        try_run(&db.pool, UP).await.unwrap();
    }
    assert_eq!(insert("google", "google").await, None);
    assert_eq!(
        insert("bing", "google").await.as_deref(),
        Some(CHECK_VIOLATION)
    );
    assert_eq!(
        insert("google", "bing").await.as_deref(),
        Some(CHECK_VIOLATION)
    );
    // Down while that flow is pending: the flow stays, and so do the widened checks.
    for _ in 0..2 {
        try_run(&db.pool, DOWN).await.unwrap();
    }
    assert_eq!(insert("google", "google").await, None);
    // Down once no Google flow is pending: the checks are 0014's again, twice over.
    clear().await;
    for _ in 0..2 {
        try_run(&db.pool, DOWN).await.unwrap();
        assert_eq!(
            insert("google", "google").await.as_deref(),
            Some(CHECK_VIOLATION)
        );
        // What 0014 let in is still let in.
        assert_eq!(insert("linkedin", "linkedin").await, None);
    }
    // And up again.
    try_run(&db.pool, UP).await.unwrap();
    assert_eq!(insert("google", "google").await, None);
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
}

/// `0040_ads_campaigns`: repeatable, and its down refuses while a campaign is stored (a
/// campaign is a record of money that may be running at an ad platform).
#[tokio::test]
async fn ads_campaigns_migration_is_repeatable_and_its_down_refuses_a_stored_campaign() {
    const UP: &str = include_str!("../../../../migrations/0040_ads_campaigns.up.sql");
    const DOWN: &str = include_str!("../../../../migrations/0040_ads_campaigns.down.sql");
    let db = TestDb::new().await; // already migrated up, 0040 included
    let present = || {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("select to_regclass('public.ads_campaigns') is not null")
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    for _ in 0..2 {
        try_run(&db.pool, UP).await.unwrap();
        assert!(present().await);
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        for index in ["ads_campaigns_open", "ads_campaigns_closed"] {
            assert!(index_exists(&db.pool, index).await, "{index}");
        }
    }
    let ws = bare_workspace(&db.pool, "ads-down").await;
    let id = Uuid::now_v7();
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into ads_campaigns (workspace_id, id, revision, data, start_at) \
         values ($1, $2, 1, $3, now())",
    )
    .bind(ws)
    .bind(id)
    .bind(serde_json::json!({"workspace_id": ws, "id": id, "revision": 1}))
    .execute(tx.conn())
    .await
    .unwrap();
    // The document names its own row: one that says otherwise is refused by the table.
    let wrong = sqlx::query(
        "insert into ads_campaigns (workspace_id, id, revision, data, start_at) \
         values ($1, $2, 1, $3, now())",
    )
    .bind(ws)
    .bind(Uuid::now_v7())
    .bind(serde_json::json!({"workspace_id": ws, "id": id, "revision": 1}))
    .execute(tx.conn())
    .await
    .unwrap_err();
    assert_eq!(
        wrong.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    drop(tx);
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into ads_campaigns (workspace_id, id, revision, data, start_at) \
         values ($1, $2, 1, $3, now())",
    )
    .bind(ws)
    .bind(id)
    .bind(serde_json::json!({"workspace_id": ws, "id": id, "revision": 1}))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        let refused = try_run(&db.pool, DOWN).await.unwrap_err();
        assert!(refused.to_string().contains("down refused"), "{refused}");
        assert!(present().await);
    }
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query("delete from ads_campaigns where id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        try_run(&db.pool, DOWN).await.unwrap();
        assert!(!present().await);
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 1);
    }
    try_run(&db.pool, UP).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
}

/// The four checks `0043_remove_marketplace` narrows, each with a value only the marketplaces
/// needed and one it keeps.
const MARKETPLACE_CHECKS: [(&str, &str, &str); 4] = [
    ("inbound_events_provider_check", "'trendyol'", "'tiktok'"),
    ("public_items_kind_check", "'question'", "'comment'"),
    ("public_items_moderation_check", "'reported'", "'removed'"),
    ("public_subjects_kind_check", "'product'", "'post'"),
];

/// Whether the four checks and `inbox_event_person` are as 0042 had them (`true`: the marketplace
/// values are allowed and the buyers matched) or as 0043 leaves them (`false`); a mix of the two
/// fails.
async fn marketplace_schema(pool: &PgPool) -> bool {
    let function: String = sqlx::query_scalar(
        "select pg_get_functiondef(oid) from pg_proc where proname = 'inbox_event_person'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let wide = function.contains("'trendyol_buyer'");
    assert_eq!(function.contains("'hepsiburada_buyer'"), wide);
    assert_eq!(function.contains("'q:'"), wide);
    // The comment namespaces stay either way.
    assert!(function.contains("'instagram_commenter'") && function.contains("'c:'"));
    for (check, gone, kept) in MARKETPLACE_CHECKS {
        let definition = check_definition(pool, check).await;
        assert_eq!(definition.contains(gone), wide, "{check}: {definition}");
        assert!(definition.contains(kept), "{check}: {definition}");
    }
    let providers = check_definition(pool, "inbound_events_provider_check").await;
    assert_eq!(providers.contains("'hepsiburada'"), wide, "{providers}");
    wide
}

/// `0043_remove_marketplace` takes the marketplace values out of the four checks
/// `0019_inbox_public` gave them to, and the buyer namespaces out of the erasure matching: its up
/// repeats; its down puts 0042's schema back, and repeats; and its up is refused, changing
/// nothing, while a row still holds a marketplace value. No table comes or goes.
#[tokio::test]
async fn remove_marketplace_migration_is_repeatable_and_refuses_while_a_marketplace_row_exists() {
    const UP: &str = include_str!("../../../../migrations/0043_remove_marketplace.up.sql");
    const DOWN: &str = include_str!("../../../../migrations/0043_remove_marketplace.down.sql");
    const CHECK_VIOLATION: &str = "23514";
    let db = TestDb::new().await; // already migrated up, 0043 included
    assert!(!marketplace_schema(&db.pool).await);
    let (ws, _, _, _) = inbox_rows(&db).await;
    // An inbound event of `provider`: `None` when it is stored, else the database's refusal.
    let event = |provider: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let result = sqlx::query(
                "insert into inbound_events (id,workspace_id,provider,external_id,kind,payload,\
                 received_at) values ($1,$2,$3,$4,'comment','{}',now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(provider)
            .bind(Uuid::now_v7().to_string())
            .execute(tx.conn())
            .await;
            match result {
                Ok(_) => {
                    tx.commit().await.unwrap();
                    None
                }
                Err(e) => {
                    tx.rollback().await.unwrap();
                    e.as_database_error()
                        .and_then(|d| d.code())
                        .map(|c| c.into_owned())
                }
            }
        }
    };

    // Up, twice more: nothing changes, and comments are stored as before.
    for _ in 0..2 {
        try_sql(&db.pool, UP).await.unwrap();
        assert!(!marketplace_schema(&db.pool).await);
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    }
    assert_eq!(event("trendyol").await.as_deref(), Some(CHECK_VIOLATION));
    assert_eq!(event("meta").await, None);
    // Down, twice: 0042's schema, with the comment already stored kept.
    for _ in 0..2 {
        try_sql(&db.pool, DOWN).await.unwrap();
        assert!(marketplace_schema(&db.pool).await);
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    }
    // Up again, with no marketplace row: narrowed again.
    try_sql(&db.pool, UP).await.unwrap();
    assert!(!marketplace_schema(&db.pool).await);

    // One marketplace row of each kind the up looks for, each on a database of its own (an
    // inbound event is never deleted): the up is refused and 0042's schema stays whole.
    let cases: [(&str, &str); 7] = [
        (
            "insert into inbound_events (id,workspace_id,provider,external_id,kind,payload,\
             received_at) values (gen_random_uuid(),$1,'trendyol','q:1:open:','question','{}',now())",
            "inbound_events holds marketplace events",
        ),
        (
            "update capabilities set kind_key = 'hepsiburada' where workspace_id = $1",
            "capabilities holds a trendyol or hepsiburada capability",
        ),
        (
            "insert into public_items (workspace_id,id,capability_id,conversation_id,message_id,\
             kind,external_id,root_external_id,created_at,answer,updated_at) \
             select c.workspace_id,gen_random_uuid(),c.capability_id,c.id,m.id,'question','q1','q1',\
             now(),'{\"state\":\"awaiting\"}',now() from conversations c \
             join messages m on m.workspace_id = c.workspace_id and m.conversation_id = c.id \
             where c.workspace_id = $1",
            "public_items holds a question or a reported item",
        ),
        (
            "insert into public_items (workspace_id,id,capability_id,conversation_id,message_id,\
             kind,external_id,root_external_id,created_at,answer,moderation,updated_at) \
             select c.workspace_id,gen_random_uuid(),c.capability_id,c.id,m.id,'comment','c9','c9',\
             now(),'{\"state\":\"awaiting\"}','reported',now() from conversations c \
             join messages m on m.workspace_id = c.workspace_id and m.conversation_id = c.id \
             where c.workspace_id = $1",
            "public_items holds a question or a reported item",
        ),
        (
            "insert into public_subjects (workspace_id,id,capability_id,kind,external_id,\
             first_seen_at,updated_at) select workspace_id,gen_random_uuid(),id,'product','PRD-1',\
             now(),now() from capabilities where workspace_id = $1",
            "public_subjects holds a product",
        ),
        (
            "insert into identities (workspace_id,id,person_id,channel,value_normalized,\
             first_seen_at) select workspace_id,gen_random_uuid(),id,'trendyol_buyer',\
             'seller-1:777',now() from people where workspace_id = $1",
            "identities holds a marketplace buyer",
        ),
        (
            "insert into suppressions (workspace_id,person_id,channel,reason) \
             select workspace_id,id,'hepsiburada_question','manual' from people \
             where workspace_id = $1",
            "on a marketplace question channel",
        ),
    ];
    for (row, refusal) in cases {
        let db = TestDb::new().await;
        try_sql(&db.pool, DOWN).await.unwrap();
        let (ws, _, _, _) = inbox_rows(&db).await;
        let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
        let written = sqlx::query(row)
            .bind(ws.as_uuid())
            .execute(tx.conn())
            .await
            .unwrap_or_else(|e| panic!("{refusal}: {e}"));
        assert_eq!(written.rows_affected(), 1, "{refusal}");
        tx.commit().await.unwrap();
        for _ in 0..2 {
            let e = try_sql(&db.pool, UP).await.unwrap_err();
            assert!(e.contains("marketplace removal refused"), "{refusal}: {e}");
            assert!(e.contains(refusal), "{refusal}: {e}");
            assert!(marketplace_schema(&db.pool).await, "{refusal}");
        }
    }
}

/// Each prospect of `ws` with its purpose, revision and update time, by id.
async fn purposes(
    pool: &PgPool,
    ws: Uuid,
) -> Vec<(Uuid, Option<String>, i64, time::OffsetDateTime)> {
    let mut tx = PlatformTx::begin(pool).await.unwrap();
    sqlx::query_as(
        "select id, icp_key, revision, updated_at from prospects where workspace_id = $1 \
         order by id",
    )
    .bind(ws)
    .fetch_all(tx.conn())
    .await
    .unwrap()
}

#[tokio::test]
async fn prospect_purpose_backfills_only_what_a_standing_task_says_and_repeats() {
    let db = TestDb::new().await; // already migrated up, 0057 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0057_prospect_purpose.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0057_prospect_purpose.down.sql")).unwrap();
    // The release before: no purpose column.
    try_run(&db.pool, &down).await.unwrap();
    assert!(!column_exists(&db.pool, ("prospects", "icp_key")).await);
    let (ws, _) = db.seed_workspace("prospect-purpose").await;
    let ws = ws.as_uuid();
    let (version, standing, ad_hoc) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    // A prospect of the standing task, one of the ad-hoc task, one of none.
    let (of_standing, of_ad_hoc, of_none) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    sqlx::query(
        "insert into strategy_versions (id, workspace_id, number, status, sections, \
         created_by_component, created_at) values ($1, $2, 1, 'draft', '{}', 'test', now())",
    )
    .bind(version)
    .bind(ws)
    .execute(tx.conn())
    .await
    .unwrap();
    for (task, kind, status) in [
        (
            standing,
            serde_json::json!({"type": "standing", "icp_key": "kafeler_merkez"}),
            "open",
        ),
        (
            ad_hoc,
            serde_json::json!({"type": "ad_hoc", "target_count": 5}),
            "done",
        ),
    ] {
        sqlx::query(
            "insert into research_tasks (workspace_id, id, kind, strategy_version_id, brief, \
             rubric_digest, daily_cap, status, created_by, created_at, closed_at) \
             values ($1, $2, $3, $4, '{}', 'd', 5, $5, '{\"kind\": \"system\", \"job\": \"test\"}', \
             now(), case when $5 = 'open' then null else now() end)",
        )
        .bind(ws)
        .bind(task)
        .bind(kind)
        .bind(version)
        .bind(status)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    for (id, task) in [
        (of_standing, Some(standing)),
        (of_ad_hoc, Some(ad_hoc)),
        (of_none, None),
    ] {
        sqlx::query(
            "insert into prospects (workspace_id, id, status, business_name, entity_kind, data, \
             research_task_id, created_at, updated_at) values ($1, $2, 'new', 'Örnek Kafe', \
             'legal_entity', '{}', $3, '2026-11-01T09:00:00Z', '2026-11-01T09:00:00Z')",
        )
        .bind(ws)
        .bind(id)
        .bind(task)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let stamp = time::macros::datetime!(2026-11-01 09:00 UTC);
    let mut expected = vec![
        (of_standing, Some("kafeler_merkez".to_owned()), 1, stamp),
        (of_ad_hoc, None, 1, stamp),
        (of_none, None, 1, stamp),
    ];
    expected.sort_by_key(|row| row.0);

    // Up, twice: only the standing task's prospect learns its purpose; no revision or update
    // time moves.
    for _ in 0..2 {
        try_run(&db.pool, &up).await.unwrap();
        assert_eq!(purposes(&db.pool, ws).await, expected);
    }
    // A purpose is a key or nothing.
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let refused = sqlx::query("update prospects set icp_key = 'Kafe Merkez' where id = $1")
        .bind(of_none)
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("prospects_icp_key_check"),
        "{refused}"
    );
    drop(tx);

    // Down, twice: the column goes, the rows stay.
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert!(!column_exists(&db.pool, ("prospects", "icp_key")).await);
        assert!(!constraint_exists(&db.pool, "prospects_icp_key_check").await);
    }
    try_run(&db.pool, &up).await.unwrap();
    assert!(constraint_exists(&db.pool, "prospects_icp_key_check").await);
    assert_eq!(purposes(&db.pool, ws).await, expected);
}

/// `0061_chat_files_every_channel` keeps every row 0055 allowed and takes the new ones (an
/// audio, a file found by its event's address, the provider's echo of a file, a GIF). Its down
/// deletes exactly the rows the release before cannot read and keeps the others, drops the column and
/// puts back 0055's checks (an audio is refused again); it repeats, and the up runs again over it.
#[tokio::test]
async fn chat_files_every_channel_goes_back_to_what_0055_reads() {
    use jt_app::ports::UnitOfWork;
    use jt_app::ports::message_media::{MediaDirection, MediaKind, MessageMediaRow};
    use jt_testkit::message_media_contract::{by_event, pending, stored};
    let db = TestDb::new().await; // already migrated up, 0061 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0061_chat_files_every_channel.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0061_chat_files_every_channel.down.sql")).unwrap();
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let person = f.insert_person("Ornek").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(person.id, cap))
        .await
        .unwrap();
    let m = f.message(c.id);
    t.messages().insert_if_new(m.clone()).await.unwrap();
    let image = pending(cap, m.id, 0, 0);
    let audio = MessageMediaRow {
        kind: MediaKind::Audio,
        ..pending(cap, m.id, 1, 0)
    };
    let address = by_event(cap, m.id, 2);
    let echo = MessageMediaRow {
        direction: MediaDirection::Outbound,
        ..stored(pending(cap, m.id, 3, 0), 1, 10)
    };
    let gif = MessageMediaRow {
        mime: Some("image/gif".into()),
        ..stored(pending(cap, m.id, 4, 0), 1, 10)
    };
    let jpeg = stored(pending(cap, m.id, 5, 0), 1, 10);
    for row in [&image, &audio, &address, &echo, &gif, &jpeg] {
        assert!(
            t.message_media().insert_if_new(row).await.unwrap(),
            "{row:?}"
        );
    }
    t.commit().await.unwrap();

    // As `docs/operations/deployment.md` says (0062 first: it is the newer), then once more: the
    // down repeats.
    let docs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/operations/deployment.md"),
    )
    .unwrap();
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox by creation 0113",
        "0113_conversations_by_creation",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "module inspections 0112",
        "0112_module_inspections",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "own fields 0111", "0111_own_fields").await;
    going_back_as_documented(&db.pool, &docs, "module copies 0110", "0110_module_copies").await;
    going_back_as_documented(&db.pool, &docs, "held modules 0109", "0109_module_holds").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "kept modules 0108",
        "0108_module_snapshots",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "read indexes 0107", "0107_read_indexes").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "sellers the reviewer knows 0106",
        "0106_seller_checks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "end of records 0105", "0105_records_end").await;
    going_back_as_documented(&db.pool, &docs, "kept versions 0104", "0104_kept_versions").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "stopped versions 0103",
        "0103_module_stops",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "English labels 0102",
        "0102_english_labels",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "services 0101", "0101_service_calls").await;
    going_back_as_documented(&db.pool, &docs, "module sales 0100", "0100_module_sales").await;
    going_back_as_documented(&db.pool, &docs, "showcase 0099", "0099_showcase").await;
    going_back_as_documented(&db.pool, &docs, "a person's yes 0098", "0098_person_relay").await;
    going_back_as_documented(&db.pool, &docs, "brand logo 0097", "0097_brand_logo").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "key permissions 0096",
        "0096_api_key_scopes_at",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Instagram Unified Login 0095",
        "0095_instagram_unified_flow",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ads book 0094", "0094_ads_book").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "business setup 0093",
        "0093_business_setup",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ideas board 0092", "0092_board").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agency numbers 0091",
        "0091_agency_numbers",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "reviews 0090", "0090_results_reviews").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "customer thanks 0089",
        "0089_customer_thanks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "Comments 0088", "0088_community").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Verimor events 0087",
        "0087_verimor_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Telegram events 0086",
        "0086_telegram_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "call recordings 0085",
        "0085_call_recordings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "call inbound 0084", "0084_call_inbound").await;
    going_back_as_documented(&db.pool, &docs, "call queues 0083", "0083_call_queues").await;
    going_back_as_documented(&db.pool, &docs, "ad sharing 0082", "0082_ad_sharing").await;
    going_back_as_documented(&db.pool, &docs, "Telegram 0081", "0081_telegram").await;
    going_back_as_documented(&db.pool, &docs, "past results 0080", "0080_results").await;
    going_back_as_documented(&db.pool, &docs, "ideas 0079", "0079_ideas").await;
    going_back_as_documented(&db.pool, &docs, "sales and orders 0078", "0078_sales").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "journey touches 0077",
        "0077_journey_touches",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "registered MCP clients 0076",
        "0076_mcp_oauth_clients",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agents' upload links 0075",
        "0075_studio_upload_links",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "private device commands 0074",
        "0074_device_command_private",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "device pairing 0073",
        "0073_device_pairings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "mail sign-in 0072", "0072_mail_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "e12 owner address 0071",
        "0071_fix_e12_owner_email",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email verification 0070",
        "0070_email_verifications",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "module graph 0069", "0069_flow_records").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "password reset 0068",
        "0068_password_resets",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "design module 0067", "0067_designs").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "TikTok direct messages 0066",
        "0066_tiktok_direct_messages",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox latest first 0065",
        "0065_inbox_latest_first",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email files 0063",
        "0063_email_files_by_their_bytes",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "chat content 0062",
        "0062_chat_content_every_kind",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "chat files 0061",
        "0061_chat_files_every_channel",
    )
    .await;
    sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS - 52);
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let left: Vec<(Uuid, String)> = sqlx::query_as(
        "select id, kind from message_media where workspace_id = $1 order by position",
    )
    .bind(f.ws.as_uuid())
    .fetch_all(tx.conn())
    .await
    .unwrap();
    assert_eq!(
        left,
        [
            (image.id, "image".to_owned()),
            (jpeg.id, "image".to_owned())
        ]
    );
    drop(tx);
    assert!(!column_exists(&db.pool, ("message_media", "locator")).await);
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let refused = sqlx::query("update message_media set kind = 'audio' where id = $1")
        .bind(image.id)
        .execute(tx.conn())
        .await;
    assert!(refused.is_err(), "0055's kinds are back");
    drop(tx);

    // The release deployed again: its migrator applies 0061 (and 0062 to 0065) once more, which
    // repeats.
    jt_pg::migrate_up(&db.pool).await.unwrap();
    sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    assert!(column_exists(&db.pool, ("message_media", "locator")).await);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.message_media().get(image.id).await.unwrap(),
        Some(image.clone())
    );
    assert!(t.message_media().insert_if_new(&audio).await.unwrap());
    t.commit().await.unwrap();
}

/// Runs the SQL block of `docs`' release note `### Release note: {title}`, its `\i` line of
/// migration `name`'s down replaced by that file.
async fn going_back_as_documented(pool: &PgPool, docs: &str, title: &str, name: &str) {
    let heading = format!("### Release note: {title}");
    let note = &docs[docs.find(&heading).unwrap_or_else(|| panic!("{heading}"))..];
    let start = note.find("```sql\n").unwrap() + "```sql\n".len();
    let block = &note[start..start + note[start..].find("```").unwrap()];
    let include = format!("\\i rust/migrations/{name}.down.sql");
    assert!(block.contains(&include), "{block}");
    let down = std::fs::read_to_string(migrations_dir().join(format!("{name}.down.sql"))).unwrap();
    sqlx::raw_sql(&block.replace(&include, &down))
        .execute(pool)
        .await
        .unwrap();
}

/// `0062_chat_content_every_kind` takes a file whose message its sender deleted (`deleted`,
/// `unsent`) and lets exactly an unsent event's mask through the guard. Its down deletes those
/// rows (the release before cannot read the reason), puts back 0055's reasons (`unsent` is
/// refused again) and 0008's guard (the mask is refused again) and 0060's mask; it repeats, and
/// the up runs again over it.
#[tokio::test]
async fn chat_content_every_kind_goes_back_to_what_0061_reads() {
    use jt_app::ports::UnitOfWork;
    use jt_app::ports::message_media::{MediaReason, MediaState, MessageMediaRow};
    use jt_testkit::message_media_contract::{pending, stored};
    let db = TestDb::new().await; // already migrated up, 0062 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0062_chat_content_every_kind.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0062_chat_content_every_kind.down.sql")).unwrap();
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let person = f.insert_person("Ornek").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(person.id, cap))
        .await
        .unwrap();
    let m = f.message(c.id);
    t.messages().insert_if_new(m.clone()).await.unwrap();
    let kept = stored(pending(cap, m.id, 0, 0), 1, 10);
    let unsent = MessageMediaRow {
        state: MediaState::Deleted,
        reason: Some(MediaReason::Unsent),
        deleted_at: Some(jt_testkit::fakes::FIXED_NOW),
        provider_media_id: None,
        ..pending(cap, m.id, 1, 0)
    };
    for row in [&kept, &unsent] {
        assert!(
            t.message_media().insert_if_new(row).await.unwrap(),
            "{row:?}"
        );
    }
    t.commit().await.unwrap();

    let docs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/operations/deployment.md"),
    )
    .unwrap();
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox by creation 0113",
        "0113_conversations_by_creation",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "module inspections 0112",
        "0112_module_inspections",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "own fields 0111", "0111_own_fields").await;
    going_back_as_documented(&db.pool, &docs, "module copies 0110", "0110_module_copies").await;
    going_back_as_documented(&db.pool, &docs, "held modules 0109", "0109_module_holds").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "kept modules 0108",
        "0108_module_snapshots",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "read indexes 0107", "0107_read_indexes").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "sellers the reviewer knows 0106",
        "0106_seller_checks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "end of records 0105", "0105_records_end").await;
    going_back_as_documented(&db.pool, &docs, "kept versions 0104", "0104_kept_versions").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "stopped versions 0103",
        "0103_module_stops",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "English labels 0102",
        "0102_english_labels",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "services 0101", "0101_service_calls").await;
    going_back_as_documented(&db.pool, &docs, "module sales 0100", "0100_module_sales").await;
    going_back_as_documented(&db.pool, &docs, "showcase 0099", "0099_showcase").await;
    going_back_as_documented(&db.pool, &docs, "a person's yes 0098", "0098_person_relay").await;
    going_back_as_documented(&db.pool, &docs, "brand logo 0097", "0097_brand_logo").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "key permissions 0096",
        "0096_api_key_scopes_at",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Instagram Unified Login 0095",
        "0095_instagram_unified_flow",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ads book 0094", "0094_ads_book").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "business setup 0093",
        "0093_business_setup",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ideas board 0092", "0092_board").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agency numbers 0091",
        "0091_agency_numbers",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "reviews 0090", "0090_results_reviews").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "customer thanks 0089",
        "0089_customer_thanks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "Comments 0088", "0088_community").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Verimor events 0087",
        "0087_verimor_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Telegram events 0086",
        "0086_telegram_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "call recordings 0085",
        "0085_call_recordings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "call inbound 0084", "0084_call_inbound").await;
    going_back_as_documented(&db.pool, &docs, "call queues 0083", "0083_call_queues").await;
    going_back_as_documented(&db.pool, &docs, "ad sharing 0082", "0082_ad_sharing").await;
    going_back_as_documented(&db.pool, &docs, "Telegram 0081", "0081_telegram").await;
    going_back_as_documented(&db.pool, &docs, "past results 0080", "0080_results").await;
    going_back_as_documented(&db.pool, &docs, "ideas 0079", "0079_ideas").await;
    going_back_as_documented(&db.pool, &docs, "sales and orders 0078", "0078_sales").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "journey touches 0077",
        "0077_journey_touches",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "registered MCP clients 0076",
        "0076_mcp_oauth_clients",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agents' upload links 0075",
        "0075_studio_upload_links",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "private device commands 0074",
        "0074_device_command_private",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "device pairing 0073",
        "0073_device_pairings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "mail sign-in 0072", "0072_mail_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "e12 owner address 0071",
        "0071_fix_e12_owner_email",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email verification 0070",
        "0070_email_verifications",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "module graph 0069", "0069_flow_records").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "password reset 0068",
        "0068_password_resets",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "design module 0067", "0067_designs").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "TikTok direct messages 0066",
        "0066_tiktok_direct_messages",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox latest first 0065",
        "0065_inbox_latest_first",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email files 0063",
        "0063_email_files_by_their_bytes",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "chat content 0062",
        "0062_chat_content_every_kind",
    )
    .await;
    sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS - 51);
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let left: Vec<Uuid> = sqlx::query_scalar(
        "select id from message_media where workspace_id = $1 order by position",
    )
    .bind(f.ws.as_uuid())
    .fetch_all(tx.conn())
    .await
    .unwrap();
    assert_eq!(left, [kept.id]);
    let refused = sqlx::query(
        "update message_media set state = 'deleted', reason = 'unsent', deleted_at = now(), \
         file_id = null, mime = null, sha256 = null, stored_at = null where id = $1",
    )
    .bind(kept.id)
    .execute(tx.conn())
    .await;
    assert!(refused.is_err(), "0055's reasons are back");
    drop(tx);
    let masked: serde_json::Value =
        sqlx::query_scalar("select inbox_mask_personal('{\"response_json\": \"x\"}'::jsonb)")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(masked["response_json"], "x", "0060's mask is back");

    // The release deployed again: its migrator applies 0062 (and 0063 to 0065) once more, which
    // repeats.
    jt_pg::migrate_up(&db.pool).await.unwrap();
    sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert!(t.message_media().insert_if_new(&unsent).await.unwrap());
    assert_eq!(
        t.message_media().get(kept.id).await.unwrap(),
        Some(kept.clone())
    );
    t.commit().await.unwrap();
}

/// `0063_email_files_by_their_bytes` lets an inbound email file name the type its bytes are
/// (`mail_files.mime`, an image, audio or video type only, never on a skipped or outbound row),
/// and changes no row.
/// Its down drops the column (the release before lists every email file as a download, and its
/// download address serves any stored file as bytes); it repeats, and the up runs again over it.
#[tokio::test]
async fn email_files_by_their_bytes_goes_back_to_what_0062_reads() {
    use jt_app::ports::UnitOfWork;
    use jt_testkit::mail_files_contract::inbound;
    let db = TestDb::new().await; // already migrated up, 0063 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0063_email_files_by_their_bytes.up.sql")).unwrap();
    let down =
        std::fs::read_to_string(dir.join("0063_email_files_by_their_bytes.down.sql")).unwrap();
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let photo = jt_app::ports::mail_files::MailFileRow {
        mime: Some("image/jpeg".into()),
        ..inbound(cap, "imap:1", 0, 10)
    };
    let pdf = inbound(cap, "imap:1", 1, 10);
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.mail_files().insert(photo.clone()).await.unwrap();
    t.mail_files().insert(pdf.clone()).await.unwrap();
    t.commit().await.unwrap();
    // Only a shown type, on an inbound row that holds bytes.
    let mut tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
    for mime in ["text/html", "image/svg+xml", "application/pdf"] {
        let refused = sqlx::query("update mail_files set mime = $2 where id = $1")
            .bind(pdf.id.0)
            .bind(mime)
            .execute(tx.conn())
            .await;
        assert!(refused.is_err(), "{mime}");
        tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
    }
    drop(tx);

    let docs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/operations/deployment.md"),
    )
    .unwrap();
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox by creation 0113",
        "0113_conversations_by_creation",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "module inspections 0112",
        "0112_module_inspections",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "own fields 0111", "0111_own_fields").await;
    going_back_as_documented(&db.pool, &docs, "module copies 0110", "0110_module_copies").await;
    going_back_as_documented(&db.pool, &docs, "held modules 0109", "0109_module_holds").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "kept modules 0108",
        "0108_module_snapshots",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "read indexes 0107", "0107_read_indexes").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "sellers the reviewer knows 0106",
        "0106_seller_checks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "end of records 0105", "0105_records_end").await;
    going_back_as_documented(&db.pool, &docs, "kept versions 0104", "0104_kept_versions").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "stopped versions 0103",
        "0103_module_stops",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "English labels 0102",
        "0102_english_labels",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "services 0101", "0101_service_calls").await;
    going_back_as_documented(&db.pool, &docs, "module sales 0100", "0100_module_sales").await;
    going_back_as_documented(&db.pool, &docs, "showcase 0099", "0099_showcase").await;
    going_back_as_documented(&db.pool, &docs, "a person's yes 0098", "0098_person_relay").await;
    going_back_as_documented(&db.pool, &docs, "brand logo 0097", "0097_brand_logo").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "key permissions 0096",
        "0096_api_key_scopes_at",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Instagram Unified Login 0095",
        "0095_instagram_unified_flow",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ads book 0094", "0094_ads_book").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "business setup 0093",
        "0093_business_setup",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ideas board 0092", "0092_board").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agency numbers 0091",
        "0091_agency_numbers",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "reviews 0090", "0090_results_reviews").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "customer thanks 0089",
        "0089_customer_thanks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "Comments 0088", "0088_community").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Verimor events 0087",
        "0087_verimor_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Telegram events 0086",
        "0086_telegram_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "call recordings 0085",
        "0085_call_recordings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "call inbound 0084", "0084_call_inbound").await;
    going_back_as_documented(&db.pool, &docs, "call queues 0083", "0083_call_queues").await;
    going_back_as_documented(&db.pool, &docs, "ad sharing 0082", "0082_ad_sharing").await;
    going_back_as_documented(&db.pool, &docs, "Telegram 0081", "0081_telegram").await;
    going_back_as_documented(&db.pool, &docs, "past results 0080", "0080_results").await;
    going_back_as_documented(&db.pool, &docs, "ideas 0079", "0079_ideas").await;
    going_back_as_documented(&db.pool, &docs, "sales and orders 0078", "0078_sales").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "journey touches 0077",
        "0077_journey_touches",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "registered MCP clients 0076",
        "0076_mcp_oauth_clients",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agents' upload links 0075",
        "0075_studio_upload_links",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "private device commands 0074",
        "0074_device_command_private",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "device pairing 0073",
        "0073_device_pairings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "mail sign-in 0072", "0072_mail_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "e12 owner address 0071",
        "0071_fix_e12_owner_email",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email verification 0070",
        "0070_email_verifications",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "module graph 0069", "0069_flow_records").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "password reset 0068",
        "0068_password_resets",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "design module 0067", "0067_designs").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "TikTok direct messages 0066",
        "0066_tiktok_direct_messages",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox latest first 0065",
        "0065_inbox_latest_first",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email files 0063",
        "0063_email_files_by_their_bytes",
    )
    .await;
    sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS - 50);
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    let left: i64 = sqlx::query_scalar("select count(*) from mail_files where workspace_id = $1")
        .bind(f.ws.as_uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(left, 2, "the rows stay");
    let column: bool = sqlx::query_scalar(
        "select exists(select 1 from information_schema.columns \
         where table_name = 'mail_files' and column_name = 'mime')",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert!(!column);
    drop(tx);

    // The release deployed again: its migrator applies 0063 (and 0065) once more, which repeats.
    jt_pg::migrate_up(&db.pool).await.unwrap();
    sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.mail_files().get(photo.id).await.unwrap().unwrap().mime,
        None
    );
    assert_eq!(t.mail_files().get(pdf.id).await.unwrap(), Some(pdf.clone()));
}

/// `0064_mcp_oauth` adds the MCP endpoint's OAuth tables (requests, grants, codes, tokens) and
/// changes no existing row; it repeats. Its down revokes the API key rows behind the grants (the
/// release before has no OAuth and lists them as revoked keys), leaves every other key as it
/// was, and drops the four tables; it repeats, and the up runs again over it.
#[tokio::test]
async fn mcp_oauth_goes_back_to_what_0063_reads() {
    use jt_app::ports::mcp_oauth::{OAuthGrantId, OAuthGrantRow};
    use jt_app::ports::{ApiKeyRow, ApiKeyStatus, UnitOfWork};
    let db = TestDb::new().await; // already migrated up, 0064 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0064_mcp_oauth.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0064_mcp_oauth.down.sql")).unwrap();
    let (ws, user) = db.seed_workspace("oauth").await;
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let now = time::OffsetDateTime::now_utc();
    let key = |name: &str, hash: &str| ApiKeyRow {
        id: jt_tenancy::ApiKeyId::new_v7(),
        workspace_id: ws,
        name: name.into(),
        prefix: "oauth".into(),
        key_hash: hash.into(),
        scopes: std::collections::BTreeSet::from([jt_tenancy::Permission::WorkspaceRead]),
        issued_by: user,
        status: ApiKeyStatus::Active,
        created_at: now,
        scopes_at: None,
        last_used_at: None,
        revoked_at: None,
    };
    let (backing, plain) = (key("Claude", "h-backing"), key("CI", "h-plain"));
    let mut t = uow.tenant(ws).await.unwrap();
    t.api_keys().insert(backing.clone()).await.unwrap();
    t.api_keys().insert(plain.clone()).await.unwrap();
    t.mcp_oauth()
        .grant_insert(OAuthGrantRow {
            id: OAuthGrantId::new_v7(),
            workspace_id: ws,
            api_key_id: backing.id,
            client_id: "https://claude.ai/oauth/claude-code-client-metadata".into(),
            client_name: "Claude".into(),
            resource: "https://panel.test/mcp".into(),
            approved_by: user,
            approved_at: now,
            redeemed_at: None,
            revoked_at: None,
            revoke_reason: None,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();

    // Repeating the up changes nothing.
    sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    let mut t = uow.tenant(ws).await.unwrap();
    assert_eq!(t.mcp_oauth().grants().await.unwrap().len(), 1);
    drop(t);

    let docs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/operations/deployment.md"),
    )
    .unwrap();
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox by creation 0113",
        "0113_conversations_by_creation",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "module inspections 0112",
        "0112_module_inspections",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "own fields 0111", "0111_own_fields").await;
    going_back_as_documented(&db.pool, &docs, "module copies 0110", "0110_module_copies").await;
    going_back_as_documented(&db.pool, &docs, "held modules 0109", "0109_module_holds").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "kept modules 0108",
        "0108_module_snapshots",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "read indexes 0107", "0107_read_indexes").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "sellers the reviewer knows 0106",
        "0106_seller_checks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "end of records 0105", "0105_records_end").await;
    going_back_as_documented(&db.pool, &docs, "kept versions 0104", "0104_kept_versions").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "stopped versions 0103",
        "0103_module_stops",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "English labels 0102",
        "0102_english_labels",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "services 0101", "0101_service_calls").await;
    going_back_as_documented(&db.pool, &docs, "module sales 0100", "0100_module_sales").await;
    going_back_as_documented(&db.pool, &docs, "showcase 0099", "0099_showcase").await;
    going_back_as_documented(&db.pool, &docs, "a person's yes 0098", "0098_person_relay").await;
    going_back_as_documented(&db.pool, &docs, "brand logo 0097", "0097_brand_logo").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "key permissions 0096",
        "0096_api_key_scopes_at",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Instagram Unified Login 0095",
        "0095_instagram_unified_flow",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ads book 0094", "0094_ads_book").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "business setup 0093",
        "0093_business_setup",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ideas board 0092", "0092_board").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agency numbers 0091",
        "0091_agency_numbers",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "reviews 0090", "0090_results_reviews").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "customer thanks 0089",
        "0089_customer_thanks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "Comments 0088", "0088_community").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Verimor events 0087",
        "0087_verimor_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Telegram events 0086",
        "0086_telegram_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "call recordings 0085",
        "0085_call_recordings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "call inbound 0084", "0084_call_inbound").await;
    going_back_as_documented(&db.pool, &docs, "call queues 0083", "0083_call_queues").await;
    going_back_as_documented(&db.pool, &docs, "ad sharing 0082", "0082_ad_sharing").await;
    going_back_as_documented(&db.pool, &docs, "Telegram 0081", "0081_telegram").await;
    going_back_as_documented(&db.pool, &docs, "past results 0080", "0080_results").await;
    going_back_as_documented(&db.pool, &docs, "ideas 0079", "0079_ideas").await;
    going_back_as_documented(&db.pool, &docs, "sales and orders 0078", "0078_sales").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "journey touches 0077",
        "0077_journey_touches",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "registered MCP clients 0076",
        "0076_mcp_oauth_clients",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agents' upload links 0075",
        "0075_studio_upload_links",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "private device commands 0074",
        "0074_device_command_private",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "device pairing 0073",
        "0073_device_pairings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "mail sign-in 0072", "0072_mail_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "e12 owner address 0071",
        "0071_fix_e12_owner_email",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email verification 0070",
        "0070_email_verifications",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "module graph 0069", "0069_flow_records").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "password reset 0068",
        "0068_password_resets",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "design module 0067", "0067_designs").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "TikTok direct messages 0066",
        "0066_tiktok_direct_messages",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox latest first 0065",
        "0065_inbox_latest_first",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "MCP OAuth 0064", "0064_mcp_oauth").await;
    sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS - 50);
    // The own fields' two, the held modules, the kept modules, the registered clients' table, the services' calls, the two of module sales, the upload links' table, the MCP endpoint's four tables
    // and, before them, the design module's four.
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 49);
    // Read as that release does: the column 0096 adds is gone too.
    let mut tx = TenantTx::begin(&db.pool, ws).await.unwrap();
    for (id, status) in [
        (backing.id, ApiKeyStatus::Revoked),
        (plain.id, ApiKeyStatus::Active),
    ] {
        let now: String = sqlx::query_scalar("select status from api_keys where id = $1")
            .bind(id.as_uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(now, status.key());
    }
    tx.rollback().await.unwrap();

    // The release deployed again: its migrator applies 0064 (and 0065) once more, which repeats.
    jt_pg::migrate_up(&db.pool).await.unwrap();
    sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
}

/// `0065_inbox_latest_first` adds the three indexes of the inbox's newest-first order and its
/// previews, and changes no row. Its down drops them (the release before reads the same rows
/// without them); it repeats, and the up runs again over it.
#[tokio::test]
async fn inbox_latest_first_goes_back_to_what_0064_reads() {
    use jt_app::ports::UnitOfWork;
    const INDEXES: [&str; 3] = [
        "conversations_latest_first",
        "conversations_kind_latest_first",
        "messages_conversation_latest",
    ];
    let db = TestDb::new().await; // already migrated up, 0065 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0065_inbox_latest_first.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0065_inbox_latest_first.down.sql")).unwrap();
    for index in INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let person = f.insert_person("Ornek").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(person.id, cap))
        .await
        .unwrap();
    t.messages().insert_if_new(f.message(c.id)).await.unwrap();
    t.commit().await.unwrap();
    let rows = |pool: PgPool| async move {
        let mut tx = PlatformTx::begin(&pool).await.unwrap();
        let n: (i64, i64) = sqlx::query_as(
            "select (select count(*) from conversations), (select count(*) from messages)",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        n
    };
    let before = rows(db.pool.clone()).await;

    let docs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/operations/deployment.md"),
    )
    .unwrap();
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox by creation 0113",
        "0113_conversations_by_creation",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "module inspections 0112",
        "0112_module_inspections",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "own fields 0111", "0111_own_fields").await;
    going_back_as_documented(&db.pool, &docs, "module copies 0110", "0110_module_copies").await;
    going_back_as_documented(&db.pool, &docs, "held modules 0109", "0109_module_holds").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "kept modules 0108",
        "0108_module_snapshots",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "read indexes 0107", "0107_read_indexes").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "sellers the reviewer knows 0106",
        "0106_seller_checks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "end of records 0105", "0105_records_end").await;
    going_back_as_documented(&db.pool, &docs, "kept versions 0104", "0104_kept_versions").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "stopped versions 0103",
        "0103_module_stops",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "English labels 0102",
        "0102_english_labels",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "services 0101", "0101_service_calls").await;
    going_back_as_documented(&db.pool, &docs, "module sales 0100", "0100_module_sales").await;
    going_back_as_documented(&db.pool, &docs, "showcase 0099", "0099_showcase").await;
    going_back_as_documented(&db.pool, &docs, "a person's yes 0098", "0098_person_relay").await;
    going_back_as_documented(&db.pool, &docs, "brand logo 0097", "0097_brand_logo").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "key permissions 0096",
        "0096_api_key_scopes_at",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Instagram Unified Login 0095",
        "0095_instagram_unified_flow",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ads book 0094", "0094_ads_book").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "business setup 0093",
        "0093_business_setup",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ideas board 0092", "0092_board").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agency numbers 0091",
        "0091_agency_numbers",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "reviews 0090", "0090_results_reviews").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "customer thanks 0089",
        "0089_customer_thanks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "Comments 0088", "0088_community").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Verimor events 0087",
        "0087_verimor_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Telegram events 0086",
        "0086_telegram_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "call recordings 0085",
        "0085_call_recordings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "call inbound 0084", "0084_call_inbound").await;
    going_back_as_documented(&db.pool, &docs, "call queues 0083", "0083_call_queues").await;
    going_back_as_documented(&db.pool, &docs, "ad sharing 0082", "0082_ad_sharing").await;
    going_back_as_documented(&db.pool, &docs, "Telegram 0081", "0081_telegram").await;
    going_back_as_documented(&db.pool, &docs, "past results 0080", "0080_results").await;
    going_back_as_documented(&db.pool, &docs, "ideas 0079", "0079_ideas").await;
    going_back_as_documented(&db.pool, &docs, "sales and orders 0078", "0078_sales").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "journey touches 0077",
        "0077_journey_touches",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "registered MCP clients 0076",
        "0076_mcp_oauth_clients",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agents' upload links 0075",
        "0075_studio_upload_links",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "private device commands 0074",
        "0074_device_command_private",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "device pairing 0073",
        "0073_device_pairings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "mail sign-in 0072", "0072_mail_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "e12 owner address 0071",
        "0071_fix_e12_owner_email",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email verification 0070",
        "0070_email_verifications",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "module graph 0069", "0069_flow_records").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "password reset 0068",
        "0068_password_resets",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "design module 0067", "0067_designs").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "TikTok direct messages 0066",
        "0066_tiktok_direct_messages",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox latest first 0065",
        "0065_inbox_latest_first",
    )
    .await;
    sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS - 49);
    for index in INDEXES {
        assert!(!index_exists(&db.pool, index).await, "{index}");
    }
    assert_eq!(rows(db.pool.clone()).await, before, "the rows stay");

    // The release deployed again: its migrator applies 0065 once more, which repeats.
    jt_pg::migrate_up(&db.pool).await.unwrap();
    sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    for index in INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    assert_eq!(rows(db.pool.clone()).await, before);
}

/// `0066_tiktok_direct_messages` lets a TikTok Business Messaging sign-in be a pending flow, and
/// lets a person's erasure find a `tiktok_dm` capability's events (by `sender.id` and
/// `recipient.id`, scoped to the account) and mask their conversation id. It writes no row. Its
/// down is refused while a `tiktok_dm` identity is stored, keeps the widened check while such a
/// flow is pending, and otherwise puts 0065's schema back; both repeat.
#[tokio::test]
async fn tiktok_direct_messages_goes_back_to_what_0065_reads() {
    use jt_app::ports::UnitOfWork;
    use jt_inbox::{Identity, IdentityChannel, IdentityId};
    const CHECK_VIOLATION: &str = "23514";
    let db = TestDb::new().await; // already migrated up, 0066 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0066_tiktok_direct_messages.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0066_tiktok_direct_messages.down.sql")).unwrap();
    let uow = std::sync::Arc::new(jt_pg::PgUnitOfWork::new(db.pool.clone()));
    let f = jt_testkit::inbox_contract::Fixture::new(uow.clone()).await;
    let cap = f.account("tiktok_dm", "biz-open-id-1").await;
    let person = f.insert_person("TikTok customer").await;
    let identity = IdentityId::new_v7();
    let mut r = uow.tenant(f.ws).await.unwrap();
    r.identities()
        .insert(Identity {
            id: identity,
            workspace_id: f.ws,
            person_id: person.id,
            channel: IdentityChannel::TiktokDm,
            value_normalized: "biz-open-id-1:user-1".into(),
            value_display: "user-1".into(),
            active: true,
            first_seen_at: jt_testkit::fakes::FIXED_NOW,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    // A customer's message and the business's own, as the adapter stores them.
    let payloads = [
        serde_json::json!({"surface": "tiktok_dm", "message_id": "m-1",
            "tiktok_conversation": "conv-1", "type": "TEXT", "text": "Merhaba",
            "sender": {"id": "user-1", "role": "PERSONAL_ACCOUNT"},
            "recipient": {"id": "biz-open-id-1", "role": "BUSINESS_ACCOUNT"}}),
        serde_json::json!({"surface": "tiktok_dm", "message_id": "m-2",
            "tiktok_conversation": "conv-1", "type": "IMAGE", "image": {"media_id": "v1"},
            "sender": {"id": "biz-open-id-1", "role": "BUSINESS_ACCOUNT"},
            "recipient": {"id": "user-1", "role": "PERSONAL_ACCOUNT"}}),
    ];
    let mut tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
    for (n, payload) in payloads.iter().enumerate() {
        sqlx::query(
            "insert into inbound_events(id,workspace_id,capability_id,provider,external_id,kind,payload,received_at) \
             values($1,$2,$3,'tiktok',$4,'message',$5,now())",
        )
        .bind(Uuid::now_v7())
        .bind(f.ws.as_uuid())
        .bind(cap.as_uuid())
        .bind(format!("tiktok-dm:m-{n}"))
        .bind(payload)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let found = || {
        let pool = db.pool.clone();
        let payloads = payloads.clone();
        async move {
            let mut tx = TenantTx::begin(&pool, f.ws).await.unwrap();
            let mut found = vec![];
            for payload in &payloads {
                let hit: Option<bool> =
                    sqlx::query_scalar("select inbox_event_person($1,$2,$3,$4)")
                        .bind(f.ws.as_uuid())
                        .bind(cap.as_uuid())
                        .bind(payload)
                        .bind(person.id.as_uuid())
                        .fetch_one(tx.conn())
                        .await
                        .unwrap();
                found.push(hit == Some(true));
            }
            found
        }
    };
    // Whether the mask takes the conversation id (`true`, this migration's) or keeps it (0065's).
    let current = || {
        let pool = db.pool.clone();
        let first = payloads[0].clone();
        async move {
            let masked: serde_json::Value = sqlx::query_scalar("select inbox_mask_personal($1)")
                .bind(&first)
                .fetch_one(&pool)
                .await
                .unwrap();
            // Whatever the version, what names the person goes, and the ids of the message stay.
            assert_eq!(masked["sender"], "");
            assert_eq!(masked["text"], "");
            assert_eq!(masked["message_id"], "m-1");
            assert_eq!(masked["surface"], "tiktok_dm");
            masked["tiktok_conversation"] == ""
        }
    };
    let pending = |app: &'static str| {
        let pool = db.pool.clone();
        let (ws, owner) = (f.ws, f.user);
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let result = sqlx::query(
                "insert into oauth_pending(id,workspace_id,provider,kind_key,app,state_hash,\
                 started_by,assets_public,expires_at,created_at) \
                 values($1,$2,'tiktok','tiktok_dm',$3,$4,$5,'[]',now(),now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws.as_uuid())
            .bind(app)
            .bind(Uuid::now_v7().to_string())
            .bind(owner.as_uuid())
            .execute(tx.conn())
            .await;
            match result {
                Ok(_) => {
                    tx.commit().await.unwrap();
                    None
                }
                Err(e) => {
                    tx.rollback().await.unwrap();
                    e.as_database_error()
                        .and_then(|d| d.code())
                        .map(|c| c.into_owned())
                }
            }
        }
    };
    let clear = || {
        let pool = db.pool.clone();
        let ws = f.ws;
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            sqlx::query("delete from oauth_pending")
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };
    assert!(current().await);
    assert_eq!(found().await, [true; 2]);
    assert_eq!(pending("tiktok_dm").await, None);
    assert_eq!(
        pending("tiktok_chat").await.as_deref(),
        Some(CHECK_VIOLATION)
    );
    // While the identity is stored, the down is refused and changes nothing.
    let refused = sqlx::raw_sql(&down)
        .execute(&db.pool)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("tiktok direct messages rollback refused"),
        "{refused}"
    );
    assert!(current().await);
    assert_eq!(found().await, [true; 2]);
    let mut tx = TenantTx::begin(&db.pool, f.ws).await.unwrap();
    sqlx::query("delete from identities where workspace_id = $1 and id = $2")
        .bind(f.ws.as_uuid())
        .bind(identity.as_uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let rows = || {
        let pool = db.pool.clone();
        let ws = f.ws;
        async move {
            let mut tx = TenantTx::begin(&pool, ws).await.unwrap();
            let v: serde_json::Value = sqlx::query_scalar(
                "select coalesce(jsonb_agg(to_jsonb(t) order by t.id), '[]') from inbound_events t \
                 where workspace_id = $1",
            )
            .bind(ws.as_uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
            v
        }
    };
    let before = rows().await;
    // Down while a flow is pending: the functions go back, the widened check stays.
    for _ in 0..2 {
        sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
        assert!(!current().await);
        assert_eq!(pending("tiktok_dm").await, None);
        assert_eq!(rows().await, before);
    }
    // Down once none is pending: the check is 0042's again, twice over.
    clear().await;
    for _ in 0..2 {
        sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
        assert_eq!(pending("tiktok_dm").await.as_deref(), Some(CHECK_VIOLATION));
        assert_eq!(pending("tiktok_ads").await, None);
        clear().await;
    }
    // Up, twice: everything is back, and no row changed.
    for _ in 0..2 {
        sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
        assert!(current().await);
        assert_eq!(pending("tiktok_dm").await, None);
        assert_eq!(rows().await, before);
    }
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
}

/// The design module's tables, each with its one tenant policy.
const DESIGN_TABLES: [(&str, &str); 4] = [
    ("designs", "designs_ws"),
    ("design_versions", "design_versions_ws"),
    ("design_files", "design_files_ws"),
    ("design_work_orders", "design_work_orders_ws"),
];

const DESIGN_INDEXES: [&str; 2] = ["designs_recent", "design_files_version"];

/// `0067_designs` adds the design module's four tables and gives `design.work` to the system
/// owner and manager, once. Its down drops the tables, with what they hold, and takes the key
/// off the system roles only: a custom role and an API key keep what their workspace gave them
/// (the release before skips a key it does not know). Both repeat, the up runs again over the
/// down, and going back as `docs/operations/deployment.md` says leaves what 0066 reads.
#[tokio::test]
async fn designs_migration_is_repeatable_and_grants_only_the_system_owner_and_manager() {
    let db = TestDb::new().await; // already migrated up, 0067 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0067_designs.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0067_designs.down.sql")).unwrap();
    let as_strings =
        |keys: &[&str]| -> Vec<String> { keys.iter().map(|k| (*k).to_owned()).collect() };
    let base = ["workspace.read", "content.work"];
    let granted = [&base[..], &["design.work"]].concat();

    let (ws, other_ws) = (Uuid::now_v7(), Uuid::now_v7());
    let (owner, manager, rep, custom, custom_manager) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let (key_ws, key_user) = db.seed_workspace("design-key").await;
    let api_key = Uuid::now_v7();
    let mut tx = PlatformTx::begin(&db.pool).await.unwrap();
    for (id, name) in [(ws, "design"), (other_ws, "other")] {
        sqlx::query(
            "insert into workspaces (id, name, slug, status) values ($1, $2, $3, 'active')",
        )
        .bind(id)
        .bind(name)
        .bind(format!("{name}-{}", id.simple()))
        .execute(tx.conn())
        .await
        .unwrap();
    }
    let roles: [(Uuid, Uuid, &str, bool, Vec<&str>); 5] = [
        (owner, ws, "owner", true, base.to_vec()),
        // Already granted: it is not granted twice.
        (manager, ws, "manager", true, granted.clone()),
        (rep, ws, "rep", true, vec!["workspace.read"]),
        // A workspace's own grant: the up leaves it as it is, and so does the down.
        (
            custom,
            ws,
            "engineer",
            false,
            vec!["workspace.read", "design.work"],
        ),
        // Named like a system role, but a workspace's own: it gains nothing.
        (
            custom_manager,
            other_ws,
            "manager",
            false,
            vec!["workspace.read"],
        ),
    ];
    for (id, workspace, key, is_system, permissions) in &roles {
        sqlx::query(
            "insert into roles (id, workspace_id, key, name, permissions, is_system) \
             values ($1, $2, $3, $3, $4, $5)",
        )
        .bind(id)
        .bind(workspace)
        .bind(key)
        .bind(permissions)
        .bind(is_system)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    sqlx::query(
        "insert into api_keys (id, workspace_id, name, prefix, key_hash, scopes, issued_by, status) \
         values ($1, $2, 'cad', 'cad', $3, $4, $5, 'active')",
    )
    .bind(api_key)
    .bind(key_ws.as_uuid())
    .bind(format!("hash-{}", api_key.simple()))
    .bind(vec!["workspace.read", "design.work"])
    .bind(key_user.as_uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let scopes = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = PlatformTx::begin(&pool).await.unwrap();
            let scopes: Vec<String> =
                sqlx::query_scalar("select scopes from api_keys where id = $1")
                    .bind(api_key)
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            scopes
        }
    };
    // A part with a version, a file and a work order: what the tables hold when they go.
    let part = || {
        let pool = db.pool.clone();
        async move {
            let design = Uuid::now_v7();
            let actor = serde_json::json!({"system": {"component": "test"}});
            let mut tx = PlatformTx::begin(&pool).await.unwrap();
            sqlx::query(
                "insert into designs (id, workspace_id, key, name, request, process, material, \
                 status, latest_version, open_items, created_at, updated_at) \
                 values ($1, $2, 'motor-braketi', 'Motor braketi', '', 'sheet', 'DC01', 'sent', \
                 1, 0, now(), now())",
            )
            .bind(design)
            .bind(ws)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "insert into design_versions (workspace_id, design_id, version, note, record, \
                 open_items, created_by, created_at, checked_at) \
                 values ($1, $2, 1, '', '{}', '[]', $3, now(), now())",
            )
            .bind(ws)
            .bind(design)
            .bind(&actor)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "insert into design_files (id, workspace_id, design_id, version, role, filename, \
                 mime, size_bytes, sha256, created_at) \
                 values ($1, $2, $3, 1, 'step', 'motor-braketi.step', 'model/step', 10, $4, now())",
            )
            .bind(Uuid::now_v7())
            .bind(ws)
            .bind(design)
            .bind("0".repeat(64))
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "insert into design_work_orders (workspace_id, design_id, version, number, \
                 quantity, note, sent_by, sent_at) \
                 values ($1, $2, 1, 'motor-braketi-1', 40, '', $3, now())",
            )
            .bind(ws)
            .bind(design)
            .bind(&actor)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    };
    let rows = || {
        let pool = db.pool.clone();
        async move {
            let mut tx = PlatformTx::begin(&pool).await.unwrap();
            let n: i64 = sqlx::query_scalar(
                "select (select count(*) from designs) + (select count(*) from design_versions) \
                 + (select count(*) from design_files) + (select count(*) from design_work_orders)",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            n
        }
    };
    part().await;

    // Up, twice: the system owner and manager hold the key exactly once; the rows stay.
    for _ in 0..2 {
        try_run(&db.pool, &up).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
        for role in [owner, manager] {
            assert_eq!(role_permissions(&db.pool, role).await, as_strings(&granted));
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(
            role_permissions(&db.pool, custom).await,
            ["workspace.read", "design.work"]
        );
        assert_eq!(
            role_permissions(&db.pool, custom_manager).await,
            ["workspace.read"]
        );
        assert_eq!(rows().await, 4);
    }

    // Down, twice: the four tables go with their rows, and the key leaves the system roles only.
    for _ in 0..2 {
        try_run(&db.pool, &down).await.unwrap();
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 4);
        for index in DESIGN_INDEXES {
            assert!(!index_exists(&db.pool, index).await, "{index}");
        }
        for role in [owner, manager] {
            assert_eq!(role_permissions(&db.pool, role).await, as_strings(&base));
        }
        assert_eq!(role_permissions(&db.pool, rep).await, ["workspace.read"]);
        assert_eq!(
            role_permissions(&db.pool, custom).await,
            ["workspace.read", "design.work"]
        );
        assert_eq!(scopes().await, ["workspace.read", "design.work"]);
    }

    // Up again: the tables are back and empty, with their indexes, forced row-level security and
    // exactly one policy each, and the system roles hold the key again.
    try_run(&db.pool, &up).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    assert_eq!(rows().await, 0);
    for index in DESIGN_INDEXES {
        assert!(index_exists(&db.pool, index).await, "{index}");
    }
    for (table, policy) in DESIGN_TABLES {
        let forced: bool = sqlx::query_scalar(
            "select relrowsecurity and relforcerowsecurity from pg_class where relname = $1",
        )
        .bind(table)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        let policies: Vec<String> = sqlx::query_scalar(
            "select policyname::text from pg_policies where schemaname = current_schema() \
             and tablename = $1",
        )
        .bind(table)
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert_eq!(policies, [policy], "{table}");
    }
    for role in [owner, manager] {
        assert_eq!(role_permissions(&db.pool, role).await, as_strings(&granted));
    }

    // As `docs/operations/deployment.md` says: the tables and the version go, and the release
    // before finds the 66 it knows. Deployed again, the migrator applies 0067 once more.
    part().await;
    let docs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/operations/deployment.md"),
    )
    .unwrap();
    going_back_as_documented(
        &db.pool,
        &docs,
        "inbox by creation 0113",
        "0113_conversations_by_creation",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "module inspections 0112",
        "0112_module_inspections",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "own fields 0111", "0111_own_fields").await;
    going_back_as_documented(&db.pool, &docs, "module copies 0110", "0110_module_copies").await;
    going_back_as_documented(&db.pool, &docs, "held modules 0109", "0109_module_holds").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "kept modules 0108",
        "0108_module_snapshots",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "read indexes 0107", "0107_read_indexes").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "sellers the reviewer knows 0106",
        "0106_seller_checks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "end of records 0105", "0105_records_end").await;
    going_back_as_documented(&db.pool, &docs, "kept versions 0104", "0104_kept_versions").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "stopped versions 0103",
        "0103_module_stops",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "English labels 0102",
        "0102_english_labels",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "services 0101", "0101_service_calls").await;
    going_back_as_documented(&db.pool, &docs, "module sales 0100", "0100_module_sales").await;
    going_back_as_documented(&db.pool, &docs, "showcase 0099", "0099_showcase").await;
    going_back_as_documented(&db.pool, &docs, "a person's yes 0098", "0098_person_relay").await;
    going_back_as_documented(&db.pool, &docs, "brand logo 0097", "0097_brand_logo").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "key permissions 0096",
        "0096_api_key_scopes_at",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Instagram Unified Login 0095",
        "0095_instagram_unified_flow",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ads book 0094", "0094_ads_book").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "business setup 0093",
        "0093_business_setup",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "ideas board 0092", "0092_board").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agency numbers 0091",
        "0091_agency_numbers",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "reviews 0090", "0090_results_reviews").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "customer thanks 0089",
        "0089_customer_thanks",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "Comments 0088", "0088_community").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Verimor events 0087",
        "0087_verimor_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "Telegram events 0086",
        "0086_telegram_events",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "call recordings 0085",
        "0085_call_recordings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "call inbound 0084", "0084_call_inbound").await;
    going_back_as_documented(&db.pool, &docs, "call queues 0083", "0083_call_queues").await;
    going_back_as_documented(&db.pool, &docs, "ad sharing 0082", "0082_ad_sharing").await;
    going_back_as_documented(&db.pool, &docs, "Telegram 0081", "0081_telegram").await;
    going_back_as_documented(&db.pool, &docs, "past results 0080", "0080_results").await;
    going_back_as_documented(&db.pool, &docs, "ideas 0079", "0079_ideas").await;
    going_back_as_documented(&db.pool, &docs, "sales and orders 0078", "0078_sales").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "journey touches 0077",
        "0077_journey_touches",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "registered MCP clients 0076",
        "0076_mcp_oauth_clients",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "agents' upload links 0075",
        "0075_studio_upload_links",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "private device commands 0074",
        "0074_device_command_private",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "device pairing 0073",
        "0073_device_pairings",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "mail sign-in 0072", "0072_mail_oauth").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "e12 owner address 0071",
        "0071_fix_e12_owner_email",
    )
    .await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "email verification 0070",
        "0070_email_verifications",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "module graph 0069", "0069_flow_records").await;
    going_back_as_documented(
        &db.pool,
        &docs,
        "password reset 0068",
        "0068_password_resets",
    )
    .await;
    going_back_as_documented(&db.pool, &docs, "design module 0067", "0067_designs").await;
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS - 47);
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 45);
    let newest: i64 = sqlx::query_scalar("select max(version) from _sqlx_migrations")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(newest, 66);
    assert_eq!(role_permissions(&db.pool, owner).await, as_strings(&base));
    assert_eq!(scopes().await, ["workspace.read", "design.work"]);
    jt_pg::migrate_up(&db.pool).await.unwrap();
    assert_eq!(applied_count(&db.pool).await, MIGRATIONS);
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    assert_eq!(rows().await, 0);
    // 0069 and 0098 run again after it and give `flow.work` and `person.relay` too.
    assert_eq!(
        role_permissions(&db.pool, owner).await,
        as_strings(&[&granted[..], &["flow.work", "person.relay"]].concat())
    );
}

/// `0069_flow_records` adds the module graph's records and receipts, each table with its one
/// tenant policy and forced row-level security, and gives `flow.work` to the system owner and
/// manager once. Its up repeats; its down drops both tables and takes the key off the system
/// roles only, and repeats too.
#[tokio::test]
async fn flow_records_migration_is_repeatable_and_grants_only_the_system_owner_and_manager() {
    let db = TestDb::new().await; // already migrated up, 0069 included
    let dir = migrations_dir();
    let up = std::fs::read_to_string(dir.join("0069_flow_records.up.sql")).unwrap();
    let down = std::fs::read_to_string(dir.join("0069_flow_records.down.sql")).unwrap();
    let (ws, _user) = db.seed_workspace("flow").await;
    let system = |key: &'static str| {
        let pool = db.pool.clone();
        async move {
            let mut tx = PlatformTx::begin(&pool).await.unwrap();
            let p: Vec<String> = sqlx::query_scalar(
                "select permissions from roles where workspace_id = $1 and is_system and key = $2",
            )
            .bind(ws.as_uuid())
            .bind(key)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            p
        }
    };
    let count = |p: &[String]| p.iter().filter(|k| *k == "flow.work").count();
    for _ in 0..2 {
        sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
        assert_eq!(count(&system("owner").await), 1);
        assert_eq!(count(&system("manager").await), 1);
        assert_eq!(count(&system("rep").await), 0);
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
    }
    for (table, policy) in [
        ("workspace_setups", "workspace_setups_ws"),
        ("site_days", "site_days_ws"),
        ("knowledge_card_checks", "knowledge_card_checks_ws"),
        ("results_reviews", "results_reviews_ws"),
        ("results_notices", "results_notices_ws"),
        ("results_work_seen", "results_work_seen_ws"),
        ("flow_records", "flow_records_ws"),
        ("flow_receipts", "flow_receipts_ws"),
    ] {
        let (forced, policies): (bool, i64) = sqlx::query_as(
            "select c.relrowsecurity and c.relforcerowsecurity, \
             (select count(*) from pg_policies p where p.tablename = c.relname and p.policyname = $2) \
             from pg_class c where c.relname = $1",
        )
        .bind(table)
        .bind(policy)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert!(forced, "{table}");
        assert_eq!(policies, 1, "{table}");
    }
    for _ in 0..2 {
        sqlx::raw_sql(&down).execute(&db.pool).await.unwrap();
        assert_eq!(count(&system("owner").await), 0);
        assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL - 2);
    }
    sqlx::raw_sql(&up).execute(&db.pool).await.unwrap();
    assert_eq!(table_count(&db.pool).await, TABLES_AFTER_ALL);
}

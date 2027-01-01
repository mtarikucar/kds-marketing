//! One module's records alone on PostgreSQL (`usecases::records`, `0108_module_snapshots`): kept,
//! broken, put back, and taken back again, row by row, with nothing else moved.

use std::collections::BTreeMap;
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::snapshots::{TakenFor, Written};
use jt_app::usecases::knowledge::cards::{self, CardCreateInput, CardUpdateInput};
use jt_app::usecases::prospects::{self, EraseInput};
use jt_app::usecases::records::{self, How, Left, PARTS, PutBackOut, ReadInput, TABLES};
use jt_app::usecases::{Deps, jobs, modules};
use jt_ledger::Actor;
use jt_pg::{PgUnitOfWork, TenantTx};
use jt_prospects::ProspectId;
use jt_tenancy::{SystemRole, UserId, WorkspaceId};
use jt_testkit::{TestDb, fakes, prospects_contract};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const AT: &str = "2026-12-01T09:00:00+00:00";

struct World {
    db: TestDb,
    deps: Deps,
    ctx: Ctx,
}

fn owner(ws: WorkspaceId, user: UserId) -> Ctx {
    Ctx {
        workspace_id: ws,
        actor: Actor::Human { user_id: user },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: fakes::FIXED_NOW,
        agent_connection_id: None,
    }
}

impl World {
    async fn new(name: &str) -> World {
        let db = TestDb::new().await;
        let (ws, user) = db.seed_workspace(name).await;
        let uow = PgUnitOfWork::new(db.pool.clone());
        World {
            deps: fakes::deps(Arc::new(uow)),
            ctx: owner(ws, user),
            db,
        }
    }

    /// Writes rows as they are given.
    async fn rows(&self, table: &'static str, rows: &[Value]) {
        let mut r = self.deps.uow.tenant(self.ctx.workspace_id).await.unwrap();
        let written = r.snapshots().write(table, rows, true).await.unwrap();
        for (row, written) in rows.iter().zip(written) {
            assert_eq!(written, Written::Yes, "{table}: {row}");
        }
        r.commit().await.unwrap();
    }

    async fn sql(&self, statement: &str) {
        let mut tx = TenantTx::begin(&self.db.pool, self.ctx.workspace_id)
            .await
            .unwrap();
        sqlx::query(statement).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Every row of every table, by table.
    async fn all(&self) -> BTreeMap<&'static str, Vec<Value>> {
        let mut r = self.deps.uow.tenant(self.ctx.workspace_id).await.unwrap();
        let mut all = BTreeMap::new();
        for t in TABLES.iter().filter(|t| t.name != "workspaces") {
            all.insert(t.name, r.snapshots().rows(t.name, 0, 10_000).await.unwrap());
        }
        all
    }

    async fn take(&self, module: &str) -> Uuid {
        let taken = records::snapshot_take(&self.deps, &self.ctx, module).await;
        taken.unwrap().id
    }

    async fn check(&self, id: Uuid) -> PutBackOut {
        let out = records::snapshot_check(&self.deps, &self.ctx, id).await;
        out.unwrap()
    }

    async fn put_back(&self, id: Uuid) -> PutBackOut {
        records::put_back(&self.deps, &self.ctx, id).await.unwrap()
    }
}

fn did(out: &PutBackOut, table: &str) -> [u64; 4] {
    let d = out.tables.iter().find(|d| d.table == table).unwrap();
    [d.added, d.changed, d.same, d.left]
}

fn idea(id: u128, status: &str, title: &str) -> Value {
    json!({"id": Uuid::from_u128(id), "status": status, "repeat_key": title, "area_id": null,
        "revision": 1, "created_at": AT, "updated_at": AT,
        "data": {"id": Uuid::from_u128(id), "title": title, "status": status, "revision": 1}})
}

fn design(id: u128, key: &str) -> Value {
    json!({"id": Uuid::from_u128(id), "key": key, "name": key, "request": "", "process": "cnc",
        "material": "", "status": "ready", "latest_version": 1, "open_items": 0,
        "image_file_id": null, "created_at": AT, "updated_at": AT})
}

fn work(ws: WorkspaceId, id: Uuid, title: &str) -> Value {
    json!({"id": id, "workspace_id": ws, "revision": 1, "archived": false, "title": title,
        "created_at": AT, "packages": [], "requests": []})
}

/// A row for every table a snapshot holds, but for the knowledge cards.
fn one_of_each(ws: WorkspaceId) -> Vec<(&'static str, Value)> {
    let part = Uuid::from_u128(70);
    let project = Uuid::from_u128(40);
    vec![
        ("ideas", idea(1, "new", "An idea")),
        (
            "board_records",
            json!({"id": Uuid::from_u128(2), "kind": "rival", "key": "a", "state": "active",
            "title": "A rival", "data": {"note": "x"}, "reason": null,
            "written_by": {"kind": "system", "component": "test"}, "created_at": AT, "updated_at": AT}),
        ),
        (
            "studio_material_policy",
            json!({"lead_days": 21, "reuse_days": 60, "recap_days": 30, "ai_standalone": false}),
        ),
        (
            "studio_olays",
            json!({"id": Uuid::from_u128(3), "kind": "workshop", "status": "confirmed",
            "starts_on": "2026-12-01", "ends_on": "2026-12-02", "occasion": null, "revision": 1,
            "data": {"title": "A day", "client": {"person_id": null, "organization": "A school"}, "revision": 1}}),
        ),
        (
            "studio_brand",
            json!({"data": {"colors": ["#fff"]}, "revision": 1, "updated_at": AT}),
        ),
        (
            "studio_model_settings",
            json!({"data": {"a": 1}, "revision": 1, "updated_at": AT}),
        ),
        (
            "studio_production_projects",
            json!({"id": project, "revision": 1, "archived": false,
            "start_at": AT, "done_at": null, "olay_id": null,
            "data": work(ws, project, "A work")}),
        ),
        (
            "studio_calendar_entries",
            json!({"key": "opening", "year": 2027, "kind": "special_day",
            "data": {"name": "Opening"}, "window_start": "2027-03-01", "window_end": "2027-03-01",
            "lead_days": 14, "enabled": true}),
        ),
        (
            "studio_posting_policy",
            json!({"data": {"post_days_per_week": 5}, "tz": "Europe/Istanbul",
            "floor_days": 3, "debounce_minutes": 10, "horizon_days": 14, "quiet_start_hour": 22,
            "quiet_end_hour": 8, "paused_capability_ids": [], "revision": 1, "provider_scheduling": false}),
        ),
        (
            "results_settings",
            json!({"goal": "sales", "min_sample": 10, "window_days": 28, "updated_at": AT}),
        ),
        (
            "results_reviews",
            json!({"id": Uuid::from_u128(5), "kind": "week", "until_day": "2026-11-30",
            "written_at": AT, "data": {"text": "Good"}}),
        ),
        (
            "lost_reasons",
            json!({"key": "price", "label": "Too dear", "active": true, "seeded": false}),
        ),
        (
            "outreach_templates",
            json!({"id": Uuid::from_u128(6), "name": "Hello", "language": "en",
            "subject": "Hello", "body": "Hello", "revision": 1, "archived": false,
            "created_by": {"kind": "system", "component": "test"}, "updated_at": AT}),
        ),
        (
            "ads_books",
            json!({"data": {"tax_percent": 20, "invoices": [], "lists": {}, "signals": {}},
            "updated_at": AT}),
        ),
        ("designs", design(70, "a-part")),
        (
            "design_versions",
            json!({"design_id": part, "version": 1, "note": "", "record": {},
            "open_items": [], "created_by": {"kind": "system", "component": "test"},
            "created_at": AT, "checked_at": AT}),
        ),
        (
            "sales_settings",
            json!({"stages": [{"key": "packed", "label": "Packed"}], "updated_at": AT, "ask_customers": false}),
        ),
    ]
}

#[tokio::test]
async fn every_kept_table_comes_back_row_by_row_and_nothing_else_moves() {
    let w = World::new("records-all").await;
    let each = one_of_each(w.ctx.workspace_id);
    for (table, row) in &each {
        w.sql(&format!("delete from {table}")).await;
        w.rows(table, std::slice::from_ref(row)).await;
    }
    let kept: Vec<&str> = TABLES
        .iter()
        .filter(|t| matches!(t.how, How::Back { adds: true, .. } | How::Add))
        .map(|t| t.name)
        .collect();
    for table in &kept {
        let tried = each.iter().any(|(t, _)| t == table) || *table == "knowledge_cards";
        assert!(tried, "{table}: give it a row above");
    }
    let before = w.all().await;
    let modules = [
        "ads",
        "ideas",
        "materials",
        "content",
        "social",
        "results",
        "inbox",
        "outreach",
        "design",
        "sales",
    ];
    let mut snapshots = vec![];
    for module in modules {
        snapshots.push(w.take(module).await);
    }
    // All of it is lost, and comes back.
    for (table, _) in each.iter().rev() {
        w.sql(&format!("delete from {table}")).await;
    }
    for snapshot in snapshots {
        let would = w.check(snapshot).await;
        let out = w.put_back(snapshot).await;
        assert_eq!(would.tables, out.tables);
        assert!(!would.done && out.done && out.left.is_empty());
    }
    let after = w.all().await;
    for (table, rows) in &before {
        if ["module_snapshots", "ledger_entries"].contains(table) {
            continue;
        }
        let mut rows = rows.clone();
        if *table == "studio_olays" {
            // Who a day was for is not kept.
            rows[0]["data"].as_object_mut().unwrap().remove("client");
        }
        assert_eq!(after[table], rows, "{table}");
    }
}

#[tokio::test]
async fn a_change_goes_back_what_went_on_stays_and_the_whole_can_be_undone() {
    let w = World::new("records-change").await;
    let first = [
        idea(1, "new", "One"),
        idea(2, "new", "Two"),
        idea(3, "new", "Three"),
    ];
    w.rows("ideas", &first).await;
    let snapshot = w.take("ideas").await;
    assert_eq!(w.take("ideas").await, snapshot, "nothing changed since");

    let mut spoiled = idea(1, "rejected", "Spoiled");
    (spoiled["revision"], spoiled["data"]["revision"]) = (json!(5), json!(5));
    w.rows(
        "ideas",
        &[
            spoiled,
            idea(2, "in_production", "Two"),
            idea(4, "new", "Four"),
        ],
    )
    .await;
    w.sql("delete from ideas where repeat_key = 'Three'").await;

    let before = w.all().await;
    let would = w.check(snapshot).await;
    assert_eq!(did(&would, "ideas"), [1, 1, 0, 1]);
    assert_eq!(
        (would.left[0].name.as_str(), would.left[0].why),
        ("Two", Left::WentOn)
    );
    assert_eq!(w.all().await, before, "a check changes nothing");

    let done = w.put_back(snapshot).await;
    assert_eq!(done.tables, would.tables);
    let after = w.all().await;
    let titles: Vec<&Value> = after["ideas"].iter().map(|i| &i["data"]["title"]).collect();
    assert_eq!(titles, ["One", "Two", "Three", "Four"]);
    let one = &after["ideas"][0];
    // Whoever has it open learns that it changed.
    assert_eq!(
        (&one["revision"], &one["data"]["revision"]),
        (&json!(6), &json!(6))
    );
    assert_eq!(
        (&one["status"], &one["data"]["status"]),
        (&json!("new"), &json!("new"))
    );
    assert_eq!(after["ideas"][1]["status"], "in_production");
    assert_eq!(did(&w.check(snapshot).await, "ideas"), [0, 0, 2, 1]);
    // No message, post, job or event was queued, and no other module's row moved.
    for (table, rows) in &before {
        if !["ideas", "module_snapshots", "ledger_entries"].contains(table) {
            assert_eq!(&after[table], rows, "{table}");
        }
    }

    let back = w.put_back(done.undo.unwrap()).await;
    assert_eq!(did(&back, "ideas")[1], 1);
    assert_eq!(w.all().await["ideas"][0]["data"]["title"], "Spoiled");
}

#[tokio::test]
async fn a_row_whose_place_is_taken_or_whose_record_is_gone_is_left_and_said() {
    let w = World::new("records-left").await;
    w.rows("designs", &[design(70, "a-part")]).await;
    w.rows("sales_settings", &[json!({"stages": [{"key": "packed", "label": "Packed"}], "updated_at": AT, "ask_customers": false})])
        .await;
    let (parts, sales) = (w.take("design").await, w.take("sales").await);
    w.sql("delete from designs").await;
    w.rows("designs", &[design(80, "a-part")]).await;
    let out = w.put_back(parts).await;
    assert_eq!(did(&out, "designs"), [0, 0, 0, 1]);
    assert_eq!(out.left[0].why, Left::PlaceTaken);
    // Orders stand in the stages that are there now.
    w.sql("update sales_settings set stages = '[{\"key\":\"sent\",\"label\":\"Sent\"}]'")
        .await;
    assert_eq!(w.put_back(sales).await.left[0].why, Left::InUse);
}

#[tokio::test]
async fn a_card_goes_back_as_an_owners_edit_does() {
    let w = World::new("records-card").await;
    let card = CardCreateInput {
        title: "Prices".into(),
        body: "A mug is 100".into(),
        attachments: vec![],
        position: None,
    };
    let card = cards::card_create(&w.deps, &w.ctx, card).await.unwrap();
    let snapshot = w.take("strategy").await;
    let edit = CardUpdateInput {
        expected_revision: 1,
        body: Some("A mug is 1".into()),
        ..Default::default()
    };
    cards::card_update(&w.deps, &w.ctx, card.id, edit)
        .await
        .unwrap();
    let posting = |all: &BTreeMap<&str, Vec<Value>>| {
        all["knowledge_settings"][0]["posting_revision"].as_u64()
    };
    let before = posting(&w.all().await);
    let out = w.put_back(snapshot).await;
    assert_eq!(did(&out, "knowledge_cards")[1], 1);
    let history = cards::card_history(&w.deps, &w.ctx, card.id, None)
        .await
        .unwrap();
    assert_eq!(history.revisions.len(), 3, "the edit is in its history");
    let after = w.all().await;
    let stands = after["knowledge_cards"]
        .iter()
        .find(|c| c["id"] == json!(card.id))
        .unwrap();
    assert_eq!(
        (&stands["body"], &stands["revision"]),
        (&json!("A mug is 100"), &json!(3))
    );
    assert!(
        posting(&after) > before,
        "the frame made from it is made again"
    );
}

#[tokio::test]
async fn only_a_person_puts_back_and_only_in_the_same_workspace() {
    let w = World::new("records-who").await;
    w.rows("ideas", &[idea(1, "new", "One")]).await;
    let snapshot = w.take("ideas").await;
    let (other, user) = w.db.seed_workspace("records-other").await;
    let elsewhere = records::put_back(&w.deps, &owner(other, user), snapshot).await;
    assert_eq!(elsewhere.unwrap_err().code, ErrorCode::NotFound);
    let mut agent = w.ctx.clone();
    let Actor::Human { user_id } = agent.actor else {
        unreachable!()
    };
    agent.actor = Actor::Agent {
        connection_id: Uuid::from_u128(9).into(),
        user_id,
    };
    for refused in [
        records::put_back(&w.deps, &agent, snapshot).await.err(),
        records::read(&w.deps, &agent, "ideas", ReadInput::default())
            .await
            .err(),
    ] {
        assert_eq!(refused.unwrap().details["reason"], "human_required");
    }
    records::snapshot_check(&w.deps, &agent, snapshot)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_module_is_read_out_page_by_page_without_its_keys() {
    let w = World::new("records-read").await;
    let ideas: Vec<Value> = (1..=5)
        .map(|n| idea(n, "new", &format!("Idea {n}")))
        .collect();
    w.rows("ideas", &ideas).await;
    let read = |table: Option<&str>, after: u64| {
        let input = ReadInput {
            table: table.map(str::to_owned),
            after,
            limit: Some(2),
        };
        records::read(&w.deps, &w.ctx, "ideas", input)
    };
    let names = read(None, 0).await.unwrap();
    assert!(
        names
            .tables
            .iter()
            .any(|t| t.name == "ideas" && t.rows == 5)
    );
    let (mut after, mut all) = (Some(0), vec![]);
    while let Some(from) = after {
        let page = read(Some("ideas"), from).await.unwrap();
        all.extend(page.rows);
        after = page.next;
    }
    assert_eq!(all, w.all().await["ideas"]);
    assert!(
        read(Some("messages"), 0).await.is_err(),
        "another module's table"
    );
    // Every table that can be read, reads.
    for t in TABLES
        .iter()
        .chain(PARTS)
        .filter(|t| !matches!(t.how, How::Stays))
    {
        let input = ReadInput {
            table: Some(t.name.into()),
            ..Default::default()
        };
        records::read(&w.deps, &w.ctx, t.module.unwrap(), input)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn every_day_a_changed_module_is_kept_and_a_month_later_let_go() {
    let w = World::new("records-night").await;
    w.rows("ideas", &[idea(1, "new", "One")]).await;
    let at = |hours: i64| fakes::FIXED_NOW + Duration::hours(hours);
    let run = |now: OffsetDateTime| jobs::run_module_snapshots(&w.deps, now);
    let kept = async || {
        let all = records::snapshots(&w.deps, &w.ctx, "ideas").await.unwrap();
        all.snapshots
    };
    assert_eq!(run(at(0)).await.failed, 0);
    assert_eq!(kept().await.len(), 1);
    assert_eq!(kept().await[0].cause, TakenFor::Nightly);
    w.rows("ideas", &[idea(2, "new", "Two")]).await;
    run(at(1)).await;
    assert_eq!(kept().await.len(), 1, "once a day");
    run(at(25)).await;
    assert_eq!(kept().await.len(), 2);
    run(at(50)).await;
    assert_eq!(kept().await.len(), 2, "nothing changed");
    // The last one is over: the module is kept again, so there always is one.
    run(at(24 * 32)).await;
    let last = kept().await;
    assert_eq!((last.len(), last[0].rows), (1, 2));
}

fn project(ws: WorkspaceId, id: u128, title: &str) -> Value {
    let id = Uuid::from_u128(id);
    let mut data = work(ws, id, title);
    data["claim"] = Value::Null;
    json!({"id": id, "revision": 1, "archived": false, "start_at": AT, "done_at": null, "data": data})
}

#[tokio::test]
async fn work_an_agent_holds_or_took_further_is_left_and_a_free_one_goes_back() {
    let w = World::new("records-work").await;
    let ws = w.ctx.workspace_id;
    let table = "studio_production_projects";
    let named = |n: u128, title: &str| project(ws, n, title);
    w.rows(
        table,
        &[named(1, "Free"), named(2, "Held"), named(3, "Further")],
    )
    .await;
    let snapshot = w.take("content").await;
    assert_eq!(
        did(&w.check(snapshot).await, table),
        [0, 0, 3, 0],
        "nobody holding it is no change"
    );
    let free = named(1, "Spoiled");
    let (mut held, mut further) = (named(2, "Spoiled"), named(3, "Spoiled"));
    held["data"]["claim"] = json!({"agent": Uuid::from_u128(9), "token_hash": "secret"});
    further["data"]["refused"] = json!(3);
    w.rows(table, &[free, held.clone(), further.clone()]).await;
    let out = w.put_back(snapshot).await;
    assert_eq!(did(&out, table), [0, 1, 0, 2]);
    assert!(out.left.iter().all(|l| l.why == Left::WentOn));
    let after = &w.all().await[table];
    let title = |n: usize| after[n]["data"]["title"].as_str().unwrap();
    assert_eq!(
        [title(0), title(1), title(2)],
        ["Free", "Spoiled", "Spoiled"]
    );
    assert_eq!(after[1]["data"]["claim"], held["data"]["claim"]);
}

#[tokio::test]
async fn what_somebody_decided_since_stays_decided() {
    let w = World::new("records-decided").await;
    w.rows("ideas", &[idea(1, "accepted", "One")]).await;
    let day = |status: &str| {
        json!({"id": Uuid::from_u128(3), "kind": "workshop", "status": status,
            "starts_on": "2026-12-01", "ends_on": "2026-12-02", "occasion": null, "revision": 1,
            "data": {"title": "A day", "revision": 1}})
    };
    let occasion = |enabled: bool| {
        json!({"key": "opening", "year": 2027, "kind": "special_day", "data": {"name": "Opening"},
            "window_start": "2027-03-01", "window_end": "2027-03-01", "lead_days": 14, "enabled": enabled})
    };
    w.rows("studio_olays", &[day("confirmed")]).await;
    w.rows("studio_calendar_entries", &[occasion(true)]).await;
    let mut taken = vec![];
    for module in ["ideas", "materials", "social"] {
        taken.push(w.take(module).await);
    }
    w.rows("ideas", &[idea(1, "rejected", "One")]).await;
    w.rows("studio_olays", &[day("proposed")]).await;
    w.rows("studio_calendar_entries", &[occasion(false)]).await;
    for snapshot in taken {
        let out = w.put_back(snapshot).await;
        assert_eq!(out.left[0].why, Left::Decided, "{out:?}");
        assert_eq!(out.undo, None, "nothing changed, so nothing to take back");
    }
}

#[tokio::test]
async fn a_row_that_names_an_erased_or_missing_record_is_left() {
    let w = World::new("records-links").await;
    let material = Uuid::from_u128(50);
    let mut with = idea(1, "new", "With a picture");
    with["data"]["material_ids"] = json!([material]);
    let mut series = idea(2, "new", "Of a series");
    series["data"]["series_id"] = json!(Uuid::from_u128(60));
    w.rows("ideas", &[with, series]).await;
    let file = json!({"id": Uuid::from_u128(51), "data": {}, "size_bytes": 1});
    w.rows("studio_files", &[file]).await;
    w.rows(
        "studio_materials",
        &[
            json!({"id": material, "data": {}, "file_id": Uuid::from_u128(51),
        "binding": "genel", "origin": "ai_generated", "generator": "x", "revision": 1,
        "created_at": AT, "erased_at": AT}),
        ],
    )
    .await;
    let snapshot = w.take("ideas").await;
    w.sql("delete from ideas").await;
    let out = w.put_back(snapshot).await;
    assert_eq!(did(&out, "ideas"), [0, 0, 0, 2]);
    assert!(out.left.iter().all(|l| l.why == Left::NeedsAnother));
}

#[tokio::test]
async fn a_field_jeeta_no_longer_has_is_said_and_is_no_change() {
    let w = World::new("records-gone").await;
    w.rows("ideas", &[idea(1, "new", "One")]).await;
    let snapshot = w.take("ideas").await;
    w.sql("update module_snapshots set data = jsonb_set(data, '{ideas,0,mood}', '\"good\"')")
        .await;
    let out = w.check(snapshot).await;
    assert_eq!(did(&out, "ideas"), [0, 0, 1, 0]);
    let gone: Vec<_> = out
        .gone
        .iter()
        .map(|g| (g.table, g.field.as_str()))
        .collect();
    assert_eq!(gone, [("ideas", "mood")]);
}

#[tokio::test]
async fn every_module_has_something_that_goes_back_alone() {
    let w = World::new("records-every").await;
    for module in modules::catalog() {
        let out = records::snapshots(&w.deps, &w.ctx, &module.id).await;
        let goes_back = out.unwrap().tables.iter().any(|t| t.how != "out");
        assert!(goes_back, "{}", module.id);
        w.take(&module.id).await;
    }
}

#[tokio::test]
async fn the_bills_and_the_tax_go_back_and_what_the_platform_said_stays() {
    let w = World::new("records-ads").await;
    let bill = |n: u128, month: &str, amount: i64| {
        json!({"id": Uuid::from_u128(n), "month": month, "platform": "meta", "amount_minor": amount,
            "tax_minor": 0, "currency": "EUR", "number": format!("N{n}"), "link": null, "saved_at": AT})
    };
    let book = |tax: Value, bills: Value, lists: Value| {
        json!({"data": {"tax_percent": tax, "invoices": bills, "lists": lists, "signals": {}},
            "updated_at": AT})
    };
    let first = json!([bill(1, "2026-10-01", 500)]);
    w.rows("ads_books", &[book(json!(20), first, json!({}))])
        .await;
    let snapshot = w.take("ads").await;
    let lists = json!({"a1": {"name": "Customers", "at": AT, "people": 7}});
    let spoiled = json!([bill(2, "2026-10-01", 5), bill(3, "2026-11-01", 900)]);
    w.rows("ads_books", &[book(json!(2), spoiled, lists.clone())])
        .await;
    let out = w.put_back(snapshot).await;
    assert_eq!(did(&out, "ads_books"), [0, 1, 0, 0]);
    let data = w.all().await["ads_books"][0]["data"].clone();
    assert_eq!(data["tax_percent"], 20);
    let amounts: Vec<&Value> = data["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["amount_minor"])
        .collect();
    assert_eq!(amounts, [500, 900], "a bill saved since stays");
    assert_eq!(data["lists"]["a1"]["people"], 7);
    assert_eq!(did(&w.check(snapshot).await, "ads_books"), [0, 0, 1, 0]);
    w.put_back(out.undo.unwrap()).await;
    assert_eq!(w.all().await["ads_books"][0]["data"]["tax_percent"], 2);
}

#[tokio::test]
async fn call_settings_go_back_alone_and_what_is_allowed_stays() {
    let w = World::new("records-calls").await;
    let set = async |calls: Value| {
        let row = json!({"agent_checkin_interval_minutes": 60, "updated_at": AT,
            "leads_policy": {"timezone": "Europe/Berlin"}, "calls": calls});
        w.rows("workspace_policies", &[row]).await;
    };
    let worker = |skills: Value, state: &str| {
        json!({"key": "user:1", "updated_at": AT, "data": {"key": "user:1", "kind": "human",
            "state": state, "since": AT, "skills": skills}})
    };
    let inbound = json!({"inbound": {"blocked": ["+10005550001"]}});
    set(json!({"greeting_inbound": "Hello", "business_lines": true, "desk": inbound})).await;
    w.rows("call_workers", &[worker(json!(["sales"]), "available")])
        .await;
    let snapshot = w.take("calls").await;
    let kept = format!("{:?}", w.all().await["module_snapshots"]);
    assert!(
        kept.contains("Hello") && !kept.contains("5550001"),
        "{kept}"
    );
    set(json!({"greeting_inbound": "Spoiled", "business_lines": false})).await;
    w.rows("call_workers", &[worker(json!([]), "offline")])
        .await;
    let before = w.all().await;
    let out = w.put_back(snapshot).await;
    assert_eq!(did(&out, "workspace_policies"), [0, 1, 0, 0]);
    let after = w.all().await;
    let (was, is) = (
        &before["workspace_policies"][0],
        &after["workspace_policies"][0],
    );
    assert_eq!(is["calls"]["greeting_inbound"], "Hello");
    assert_eq!(is["calls"]["business_lines"], false);
    for other in ["leads_policy", "agent_checkin_interval_minutes"] {
        assert_eq!(is[other], was[other], "another module's setting moved");
    }
    let worker = &after["call_workers"][0]["data"];
    assert_eq!(worker["skills"], json!(["sales"]));
    assert_eq!(worker["state"], "offline", "nobody is put back on duty");
    assert_eq!(
        did(&w.check(snapshot).await, "workspace_policies"),
        [0, 0, 1, 0]
    );
    // Only the calls of the shared row are read out with the module.
    let input = ReadInput {
        table: Some("workspace_policies".into()),
        ..Default::default()
    };
    let read = records::read(&w.deps, &w.ctx, "calls", input)
        .await
        .unwrap();
    let names: Vec<&String> = read.rows[0].as_object().unwrap().keys().collect();
    assert_eq!(names, ["calls"]);
    w.put_back(out.undo.unwrap()).await;
    let after = w.all().await;
    assert_eq!(
        after["workspace_policies"][0]["calls"]["greeting_inbound"],
        "Spoiled"
    );
}

#[tokio::test]
async fn notes_on_a_business_go_back_and_an_erased_one_is_forgotten() {
    let w = World::new("records-prospects").await;
    let Actor::Human { user_id } = w.ctx.actor else {
        unreachable!()
    };
    let mut ids: Vec<ProspectId> = vec![];
    for (name, phone) in [("Spoiled one", "1"), ("Erased one", "2"), ("Decided", "3")] {
        let input = prospects_contract::input(name, &format!("+90532000000{phone}"));
        let p = prospects_contract::prospect(w.ctx.workspace_id, user_id, input, w.ctx.now);
        prospects_contract::store(&w.deps.uow, &p).await;
        ids.push(p.id);
    }
    let snapshot = w.take("prospects").await;
    let held = async || {
        let all = w.all().await;
        let held = all["module_snapshots"]
            .iter()
            .find(|s| s["id"] == json!(snapshot));
        held.unwrap()["data"]["prospects"].clone()
    };
    let kept = held().await;
    assert_eq!(kept.as_array().unwrap().len(), 3);
    for private in ["Spoiled one", "+90532"] {
        assert!(!kept.to_string().contains(private), "{private} is copied");
    }
    w.sql("update prospects set sector = 'x', data = jsonb_set(data, '{notes}', '\"x\"')")
        .await;
    w.sql("update prospects set status = 'qualified' where business_name = 'Decided'")
        .await;
    let yes = EraseInput { confirm: true };
    prospects::erase(&w.deps, &w.ctx, ids[1], yes)
        .await
        .unwrap();
    assert!(!held().await.to_string().contains(&ids[1].to_string()));

    let before = w.all().await;
    let out = w.put_back(snapshot).await;
    assert_eq!(did(&out, "prospects"), [0, 1, 0, 1], "{out:?}");
    assert_eq!(out.left[0].why, Left::Decided);
    let mut r = w.deps.uow.tenant(w.ctx.workspace_id).await.unwrap();
    let p = r.prospects().get(ids[0]).await.unwrap().unwrap();
    assert_eq!(
        (p.sector.as_deref(), p.notes.as_str()),
        (Some("kafe"), "a corner cafe")
    );
    assert!(p.contact.phone.is_some(), "how it is reached stays");
    assert_eq!(w.all().await["prospect_keys"], before["prospect_keys"]);
}

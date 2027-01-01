//! The fields a business adds to the modules' records (`usecases::own_fields`, issue #784).

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::usecases::auth::{self, RegisterInput};
use jt_app::usecases::modules::{DESIGN, INBOX, InstallInput, SALES};
use jt_app::usecases::own_fields::{
    self, ANY_WORK, FieldsInput, FieldsOut, FieldsSaveInput, MOST_TEXT, RECORDS, ValuesSaveInput,
};
use jt_app::usecases::records::TABLES;
use jt_app::usecases::{Deps, modules};
use jt_ledger::LedgerEntry;
use jt_tenancy::Permission;
use jt_testkit::fakes::{self, FixedTokenGen, InMemoryUow, deps};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;
use uuid::Uuid;

struct World {
    uow: InMemoryUow,
    deps: Deps,
    ctx: Ctx,
}

async fn world() -> World {
    let uow = InMemoryUow::new();
    let deps = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "owner-session"])),
        ..deps(Arc::new(uow.clone()))
    };
    let out = auth::register(
        &deps,
        RegisterInput {
            email: "owner@acme.example".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "Acme".into(),
        },
    )
    .await
    .unwrap();
    let principal = auth::resolve_session(&deps, "owner-session").await.unwrap();
    let now = fakes::FIXED_NOW;
    let ctx = auth::ctx_for(&principal, out.me.current_workspace.unwrap(), now).unwrap();
    for r in RECORDS {
        let input = InstallInput { blueprint: None };
        modules::install(&deps, &ctx, r.module, input)
            .await
            .unwrap();
    }
    World { uow, deps, ctx }
}

impl World {
    async fn save(&self, module: &str, fields: Value) -> Result<FieldsOut, AppError> {
        let input: FieldsSaveInput = serde_json::from_value(json!({ "fields": fields })).unwrap();
        own_fields::save(&self.deps, &self.ctx, module, input).await
    }
    async fn fill(&self, module: &str, id: Uuid, values: Value) -> Result<FieldsOut, AppError> {
        let input: ValuesSaveInput = serde_json::from_value(json!({ "values": values })).unwrap();
        own_fields::save_values(&self.deps, &self.ctx, module, id, input).await
    }
    async fn read(&self, module: &str, ids: &[Uuid]) -> Result<FieldsOut, AppError> {
        let input = FieldsInput {
            record_ids: ids.to_vec(),
        };
        own_fields::read(&self.deps, &self.ctx, module, input).await
    }
    fn ledger(&self) -> Vec<LedgerEntry> {
        let rows = self.uow.snapshot().ledger.into_iter();
        rows.map(|r| r.entry).collect()
    }
    fn with(mut self, permissions: &[Permission]) -> Self {
        self.ctx.permissions = permissions.iter().copied().collect();
        self
    }
}

fn reasons(e: &AppError) -> Vec<String> {
    let all = match e.details["problems"].as_array() {
        Some(all) => all.iter().map(|p| &p["details"]).collect(),
        None => vec![&e.details],
    };
    let said = |d: &Value| format!("{} {}", d["field"], d["reason"]).replace('"', "");
    all.into_iter().map(said).collect()
}
const ORDER: Uuid = Uuid::from_u128(7);

fn every_type() -> Value {
    json!([
        {"name": "Delivery floor", "type": "text"},
        {"name": "Weight (kg)", "type": "number"},
        {"name": "Çıkış günü", "type": "date"},
        {"name": "Gift", "type": "yes_no"},
        {"name": "Box", "type": "choice", "choices": ["Small", " Big "]},
        {"name": "Drawing", "type": "link"},
    ])
}

#[test]
fn the_record_of_every_module_takes_fields() {
    let all: BTreeSet<_> = TABLES.iter().filter_map(|t| t.module).collect();
    let taking: Vec<_> = RECORDS.iter().map(|r| r.module).collect();
    assert_eq!(taking.len(), all.len());
    assert_eq!(all, taking.into_iter().collect());
    for r in RECORDS {
        let of_it = |t: &&jt_app::usecases::records::Table| t.name == r.table;
        let table = TABLES.iter().find(of_it).unwrap();
        assert_eq!(table.module, Some(r.module), "{}", r.table);
        assert!(r.work.iter().all(|p| ANY_WORK.contains(p)), "{}", r.module);
    }
}

#[tokio::test]
async fn a_business_adds_a_field_to_any_modules_record_and_fills_it() {
    let w = world().await;
    for r in RECORDS {
        let fields = w.save(r.module, every_type()).await.unwrap().fields;
        let keys: Vec<&str> = fields.iter().map(|f| f.key.as_str()).collect();
        let named = [
            "delivery_floor",
            "weight_kg",
            "cikis_gunu",
            "gift",
            "box",
            "drawing",
        ];
        assert_eq!(keys, named, "{}", r.module);
        let values = json!({"delivery_floor": " 3rd ", "weight_kg": 12.5, "cikis_gunu": "2027-02-28",
            "gift": false, "box": "Big", "drawing": "https://example.com/a.pdf"});
        w.fill(r.module, ORDER, values).await.unwrap();
        let other = Uuid::from_u128(8);
        let out = w.read(r.module, &[ORDER, other]).await.unwrap();
        assert_eq!(out.record, r.name);
        assert_eq!(out.records[0].values["delivery_floor"], "3rd");
        assert_eq!(out.records[0].values["weight_kg"], 12.5);
        assert_eq!(out.records[0].values["gift"], false);
        assert!(out.records[1].values.is_empty());
    }
}

#[tokio::test]
async fn what_is_left_out_stands_and_null_empties() {
    let w = world().await;
    w.save(SALES, every_type()).await.unwrap();
    w.fill(SALES, ORDER, json!({"box": "Big", "weight_kg": 2}))
        .await
        .unwrap();
    w.fill(SALES, ORDER, json!({"box": null, "gift": true}))
        .await
        .unwrap();
    let out = w.read(SALES, &[ORDER]).await.unwrap();
    let want = json!({"weight_kg": 2, "gift": true});
    assert_eq!(Value::Object(out.records[0].values.clone()), want);
}

#[tokio::test]
async fn a_field_is_renamed_moved_taken_off_and_put_back_with_what_was_in_it() {
    let w = world().await;
    w.save(SALES, every_type()).await.unwrap();
    w.fill(SALES, ORDER, json!({"box": "Big", "weight_kg": 2}))
        .await
        .unwrap();
    let two = json!([{"key": "gift", "name": "A present"}, {"key": "weight_kg", "name": "Weight"}]);
    let out = w.save(SALES, two).await.unwrap();
    assert_eq!(out.fields[0].name, "A present");
    assert_eq!(out.fields[1].key, "weight_kg");
    assert_eq!(out.taken_off.len(), 4);
    let out = w.read(SALES, &[ORDER]).await.unwrap();
    assert!(out.records[0].values.get("box").is_none(), "it is hidden");
    let refused = w.fill(SALES, ORDER, json!({"box": "Big"})).await;
    assert_eq!(reasons(&refused.unwrap_err()), ["box taken_off"]);
    // Another value is written while it is off, and nothing of it is lost.
    w.fill(SALES, ORDER, json!({"gift": true})).await.unwrap();
    w.save(SALES, json!([{"key": "box", "name": "Box"}]))
        .await
        .unwrap();
    let out = w.read(SALES, &[ORDER]).await.unwrap();
    assert_eq!(out.fields[0].choices, ["Small", "Big"]);
    assert_eq!(out.records[0].values["box"], "Big");
    // A new field never takes the key, and so the values, of one that is off.
    let named = json!([{"key": "box", "name": "Box"}, {"name": "Gift", "type": "text"}]);
    assert_eq!(w.save(SALES, named).await.unwrap().fields[1].key, "gift_2");
}

#[tokio::test]
async fn everything_to_put_right_is_told_at_once() {
    let w = world().await;
    w.save(SALES, every_type()).await.unwrap();
    let bad = json!([
        {"key": "gift", "name": "", "type": "text"},
        {"name": "Box"},
        {"key": "nowhere", "name": "N"},
        {"name": "Size", "type": "choice"},
        {"name": "SIZE", "type": "number", "choices": ["a"]},
    ]);
    let e = w.save(SALES, bad).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    let want = [
        "fields[0].name length",
        "fields[0].type type_stays",
        "fields[1].type needed",
        "fields[2].key no_such_field",
        "fields[3].choices length",
        "fields[4].name twice",
        "fields[4].choices not_a_choice",
    ];
    assert_eq!(reasons(&e), want);
    let many: Vec<Value> = (0..21)
        .map(|n| json!({"name": format!("F{n}"), "type": "text"}))
        .collect();
    let e = w.save(SALES, json!(many)).await.unwrap_err();
    assert_eq!(reasons(&e), ["fields too_many_fields"]);

    let bad = json!({"delivery_floor": "x".repeat(MOST_TEXT + 1), "weight_kg": "2", "cikis_gunu": "2027-02-30",
        "gift": "yes", "box": "Huge", "drawing": "javascript:alert(1)", "other": 1});
    let e = w.fill(SALES, ORDER, bad).await.unwrap_err();
    let mut all = reasons(&e);
    all.sort();
    let want = [
        "box not_of_the_type",
        "cikis_gunu not_of_the_type",
        "delivery_floor not_of_the_type",
        "drawing not_of_the_type",
        "gift not_of_the_type",
        "other no_such_field",
        "weight_kg not_of_the_type",
    ];
    assert_eq!(all, want);
    let out = w.read(SALES, &[ORDER]).await.unwrap();
    assert!(out.records[0].values.is_empty(), "nothing of it was kept");
}

#[tokio::test]
async fn a_record_that_is_not_there_says_nothing() {
    let w = world().await;
    w.save(SALES, every_type()).await.unwrap();
    w.uow.edit(|s| s.own_fields.missing.push(ORDER));
    let e = w.fill(SALES, ORDER, json!({"gift": true})).await;
    let e = e.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(e.details["reason"], "no_record");
    let e = w.save("own_thing", json!([])).await.unwrap_err();
    assert_eq!(e.details["reason"], "not_built_in");
}

#[tokio::test]
async fn who_works_in_the_module_fills_and_who_runs_it_defines() {
    let w = world().await;
    w.save(SALES, every_type()).await.unwrap();
    w.save(DESIGN, every_type()).await.unwrap();
    let w = w.with(&[Permission::WorkspaceRead, Permission::InboxWork]);
    w.fill(SALES, ORDER, json!({"gift": true})).await.unwrap();
    let code = |r: Result<FieldsOut, AppError>| r.unwrap_err().code;
    let drawn = w.fill(DESIGN, ORDER, json!({"gift": true})).await;
    assert_eq!(code(drawn), ErrorCode::Forbidden);
    assert_eq!(code(w.read(DESIGN, &[ORDER]).await), ErrorCode::Forbidden);
    assert_eq!(w.read(DESIGN, &[]).await.unwrap().fields.len(), 6);
    assert_eq!(code(w.save(SALES, json!([])).await), ErrorCode::Forbidden);
}

#[tokio::test]
async fn the_ledger_says_which_fields_were_written_and_never_what() {
    let w = world().await;
    w.save(INBOX, every_type()).await.unwrap();
    w.fill(INBOX, ORDER, json!({"delivery_floor": "a private thing"}))
        .await
        .unwrap();
    let lines = w.ledger();
    let last = lines.last().unwrap();
    assert_eq!(last.action.as_str(), "modules.field_values_saved");
    assert_eq!(last.payload["module_id"], INBOX);
    assert_eq!(last.payload["fields"], json!(["delivery_floor"]));
    assert!(!last.payload.to_string().contains("private"));
    let count = lines.len();
    w.fill(INBOX, ORDER, json!({"delivery_floor": "a private thing"}))
        .await
        .unwrap();
    assert_eq!(w.ledger().len(), count, "nothing changed, nothing said");
}

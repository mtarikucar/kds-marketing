//! The fields a business adds to the modules' records on PostgreSQL (`usecases::own_fields`,
//! `0111_own_fields`): every module's record, what goes with a record that goes, and whose they are.

use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::inbox::ErasureLog;
use jt_app::usecases::modules::{self, INBOX, InstallInput, PROSPECTS, SALES};
use jt_app::usecases::own_fields::{
    self, FieldsInput, FieldsOut, FieldsSaveInput, RECORDS, Record, ValuesSaveInput,
};
use jt_app::usecases::records::{self, ReadInput};
use jt_app::usecases::{Deps, copies};
use jt_ledger::Actor;
use jt_pg::{PgUnitOfWork, TenantTx};
use jt_tenancy::{SystemRole, UserId, WorkspaceId};
use jt_testkit::{TestDb, fakes};
use serde_json::{Value, json};
use uuid::Uuid;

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

const ONE: Uuid = Uuid::from_u128(1);
const TWO: Uuid = Uuid::from_u128(2);

impl World {
    async fn new(name: &str) -> World {
        let db = TestDb::new().await;
        let (ws, user) = db.seed_workspace(name).await;
        let uow = PgUnitOfWork::new(db.pool.clone());
        let w = World {
            deps: fakes::deps(Arc::new(uow)),
            ctx: owner(ws, user),
            db,
        };
        w.open().await;
        w
    }

    /// Installs every module, with a field on each one's record.
    async fn open(&self) {
        for r in RECORDS {
            let input = InstallInput { blueprint: None };
            let (deps, ctx) = (&self.deps, &self.ctx);
            modules::install(deps, ctx, r.module, input).await.unwrap();
            let fields = json!({"fields": [{"name": "Shelf", "type": "text"}]});
            let fields: FieldsSaveInput = serde_json::from_value(fields).unwrap();
            own_fields::save(deps, ctx, r.module, fields).await.unwrap();
        }
    }

    async fn sql(&self, statement: &str) {
        let mut tx = TenantTx::begin(&self.db.pool, self.ctx.workspace_id)
            .await
            .unwrap();
        sqlx::raw_sql(statement).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Lets a row of `table` be its key alone, with the trigger of `0111` as the only one: what a
    /// module asks of its records is tried where the module is.
    async fn bare(&self, table: &str) {
        self.sql(&format!(
            "do $$ declare c record; begin \
             for c in select conname from pg_constraint where conrelid = '{table}'::regclass \
                 and contype in ('c', 'f') loop \
                 execute format('alter table {table} drop constraint %I', c.conname); end loop; \
             for c in select attname from pg_attribute where attrelid = '{table}'::regclass \
                 and attnum > 0 and attnotnull and not attisdropped \
                 and attname not in ('workspace_id', 'id') loop \
                 begin execute format('alter table {table} alter column %I drop not null', c.attname); \
                 exception when others then null; end; end loop; end $$; \
             alter table {table} disable trigger user; \
             alter table {table} enable trigger jt_own_fields_gone;"
        ))
        .await;
    }

    async fn insert(&self, table: &str, id: Uuid) {
        let ws = self.ctx.workspace_id.as_uuid();
        self.sql(&format!(
            "insert into {table} (workspace_id, id) values ('{ws}', '{id}')"
        ))
        .await;
    }

    async fn fill(&self, module: &str, id: Uuid, text: Value) -> Result<FieldsOut, AppError> {
        let input = json!({"values": {"shelf": text}});
        let input: ValuesSaveInput = serde_json::from_value(input).unwrap();
        own_fields::save_values(&self.deps, &self.ctx, module, id, input).await
    }

    async fn says(&self, module: &str, id: Uuid) -> Value {
        let input = FieldsInput {
            record_ids: vec![id],
        };
        let out = own_fields::read(&self.deps, &self.ctx, module, input).await;
        out.unwrap().records[0].values["shelf"].clone()
    }
}

#[tokio::test]
async fn every_modules_record_takes_a_field_keeps_it_and_takes_it_along_when_it_goes() {
    let w = World::new("own-fields-all").await;
    for Record { module, table, .. } in RECORDS {
        w.bare(table).await;
        let none = w.fill(module, ONE, json!("B4")).await.unwrap_err();
        assert_eq!(none.code, ErrorCode::NotFound, "{module}");
        w.insert(table, ONE).await;
        w.insert(table, TWO).await;
        w.fill(module, ONE, json!("B4")).await.unwrap();
        w.fill(module, TWO, json!("C1")).await.unwrap();
        assert_eq!(w.says(module, ONE).await, "B4", "{module}");

        let page = ReadInput {
            table: Some("module_field_values".into()),
            after: 0,
            limit: None,
        };
        let out = records::read(&w.deps, &w.ctx, module, page).await.unwrap();
        let rows = json!([{"record_id": ONE, "values": {"shelf": "B4"}},
            {"record_id": TWO, "values": {"shelf": "C1"}}]);
        assert_eq!(json!(out.rows), rows, "{module}");

        w.sql(&format!("delete from {table} where id = '{ONE}'"))
            .await;
        let input = FieldsInput {
            record_ids: vec![ONE, TWO],
        };
        let left = own_fields::read(&w.deps, &w.ctx, module, input).await;
        let left = left.unwrap().records;
        assert!(left[0].values.is_empty(), "{module}: it went");
        assert_eq!(left[1].values["shelf"], "C1", "{module}: it stayed");
    }
}

#[tokio::test]
async fn an_erased_person_and_who_was_merged_into_them_say_nothing() {
    let w = World::new("own-fields-erased").await;
    let ws = w.ctx.workspace_id;
    for (id, into) in [(ONE, "null".to_owned()), (TWO, format!("'{ONE}'"))] {
        w.sql(&format!(
            "insert into people (workspace_id, id, first_touch, merged_into, created_at, updated_at) \
             values ('{}', '{id}', '{{\"source\":\"import\"}}', {into}, now(), now())",
            ws.as_uuid()
        ))
        .await;
        w.fill(INBOX, id, json!("a private thing")).await.unwrap();
    }
    let mut r = w.deps.uow.tenant(ws).await.unwrap();
    let log = ErasureLog {
        workspace_id: ws,
        person_id: ONE.into(),
        requested_via: "panel".into(),
        at: w.ctx.now,
    };
    r.erasure().record(log).await.unwrap();
    r.erasure().scrub(ONE.into()).await.unwrap();
    assert_eq!(r.own_fields().count_values(INBOX).await.unwrap(), 0);
    r.commit().await.unwrap();
    let again = w.fill(INBOX, ONE, json!("again")).await.unwrap_err();
    assert_eq!(
        again.code,
        ErrorCode::NotFound,
        "nothing is written on them again"
    );
}

#[tokio::test]
async fn a_business_not_to_be_contacted_takes_no_values() {
    let w = World::new("own-fields-dnc").await;
    w.bare("prospects").await;
    w.insert("prospects", ONE).await;
    w.sql("update prospects set status = 'do_not_contact'")
        .await;
    let e = w.fill(PROSPECTS, ONE, json!("x")).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn another_business_and_a_copy_have_fields_and_values_of_their_own() {
    let mut w = World::new("own-fields-mine").await;
    w.bare("sales_orders").await;
    w.insert("sales_orders", ONE).await;
    w.fill(SALES, ONE, json!("B4")).await.unwrap();
    let mine = w.ctx.clone();

    let name = copies::SaveInput {
        copy_id: None,
        name: "Second".into(),
        business_name: None,
    };
    let copy = copies::save(&w.deps, &mine, SALES, name).await.unwrap();
    let Actor::Human { user_id } = mine.actor else {
        unreachable!()
    };
    let (other, user) = w.db.seed_workspace("own-fields-other").await;
    for ctx in [owner(copy.workspace_id, user_id), owner(other, user)] {
        w.ctx = ctx;
        let none = own_fields::read(&w.deps, &w.ctx, SALES, FieldsInput::default()).await;
        assert!(none.unwrap().fields.is_empty());
        let mut r = w.deps.uow.tenant(w.ctx.workspace_id).await.unwrap();
        let seen = r.own_fields().values(SALES, &[ONE]).await.unwrap();
        assert!(seen.is_empty());
        assert!(!r.own_fields().stands("sales_orders", ONE).await.unwrap());
    }
    w.ctx = mine;
    assert_eq!(w.says(SALES, ONE).await, "B4");
}

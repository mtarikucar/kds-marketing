//! `workspaces`: the tenant bundle's own row, the platform-wide reads and status changes, and
//! creation at registration (user bundle).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::setup::SetupState;
use jt_app::ports::{GuideFacts, ModuleHold, Room, WorkspaceRepo, WorkspaceRow};
use jt_inbox::PersonId;
use jt_tenancy::{Email, SystemRole, WorkspaceId, WorkspaceStatus};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_sqlx, stored, stored_email};
use crate::tx::{PlatformTx, UserTx};
use crate::uow::PgTenantRepos;

#[derive(sqlx::FromRow)]
struct WorkspaceRecord {
    id: Uuid,
    name: String,
    slug: String,
    status: String,
    created_at: OffsetDateTime,
    parent_id: Option<Uuid>,
    module_id: Option<String>,
    business_name: Option<String>,
    closed_at: Option<OffsetDateTime>,
}

/// The columns of [`WorkspaceRecord`].
macro_rules! columns {
    () => {
        "id, name, slug, status, created_at, parent_id, module_id, business_name, closed_at"
    };
}

impl WorkspaceRecord {
    fn into_row(self) -> Result<WorkspaceRow, AppError> {
        Ok(WorkspaceRow {
            id: WorkspaceId(self.id),
            name: self.name,
            slug: self.slug,
            status: stored(WorkspaceStatus::parse(&self.status), "workspaces.status")?,
            created_at: self.created_at,
            room: self
                .parent_id
                .zip(self.module_id)
                .zip(self.business_name)
                .map(|((parent, module_id), business_name)| Room {
                    parent_id: WorkspaceId(parent),
                    module_id,
                    business_name,
                    closed_at: self.closed_at,
                }),
        })
    }
}

/// Creates a workspace. A taken slug (or id) is `CONFLICT`.
pub(crate) async fn create(
    tx: &mut UserTx<'_>,
    id: WorkspaceId,
    name: &str,
    slug: &str,
    status: WorkspaceStatus,
    created_at: OffsetDateTime,
) -> Result<(), AppError> {
    let done = sqlx::query(
        // archtest: platform-wide
        "insert into workspaces (id, name, slug, status, created_at) \
         values ($1, $2, $3, $4, $5) on conflict do nothing",
    )
    .bind(id.as_uuid())
    .bind(name)
    .bind(slug)
    .bind(status.key())
    .bind(created_at)
    .execute(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "insert workspace"))?;
    if done.rows_affected() == 0 {
        return Err(AppError::conflict("workspace slug is already taken"));
    }
    Ok(())
}

/// Every workspace, oldest first.
pub(crate) async fn list(tx: &mut PlatformTx<'_>) -> Result<Vec<WorkspaceRow>, AppError> {
    let records: Vec<WorkspaceRecord> = sqlx::query_as(
        // archtest: platform-wide
        concat!(
            "select ",
            columns!(),
            " from workspaces order by created_at, id"
        ),
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "list workspaces"))?;
    records.into_iter().map(WorkspaceRecord::into_row).collect()
}

pub(crate) async fn get(
    tx: &mut PlatformTx<'_>,
    ws: WorkspaceId,
) -> Result<Option<WorkspaceRow>, AppError> {
    let record: Option<WorkspaceRecord> = sqlx::query_as(
        // archtest: platform-wide
        concat!("select ", columns!(), " from workspaces where id = $1"),
    )
    .bind(ws.as_uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "find workspace"))?;
    record.map(WorkspaceRecord::into_row).transpose()
}

/// Workspace lock shared by tenant activation and platform grant/status writers. NO KEY
/// UPDATE avoids conflicting with unrelated ledger foreign-key KEY SHARE locks.
pub(crate) async fn lock(
    conn: &mut sqlx::PgConnection,
    ws: WorkspaceId,
) -> Result<WorkspaceRow, AppError> {
    let row: Option<WorkspaceRecord> = sqlx::query_as(concat!(
        "select ",
        columns!(),
        " from workspaces where id = $1 for no key update"
    ))
    .bind(ws.as_uuid())
    .fetch_optional(conn)
    .await
    .map_err(|e| map_sqlx(e, "lock workspace"))?;
    row.ok_or_else(|| AppError::not_found("no such workspace"))?
        .into_row()
}
/// The specified port has no time argument: status audit uses the transaction timestamp.
pub(crate) async fn set_status(
    conn: &mut sqlx::PgConnection,
    ws: WorkspaceId,
    status: WorkspaceStatus,
    reason: &str,
    by: &jt_ledger::Actor,
) -> Result<(), AppError> {
    let row = lock(conn, ws).await?;
    if reason.trim().is_empty() {
        return Err(AppError::validation(
            "reason is required",
            serde_json::json!({"field":"reason"}),
        ));
    }
    if row.status == status {
        return Ok(());
    }
    let at: OffsetDateTime = sqlx::query_scalar("select transaction_timestamp()")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| map_sqlx(e, "status audit time"))?;
    let entry =
        jt_app::usecases::billing::schema::status_entry(ws, row.status, status, reason, by, at)?;
    // The rooms standing under it are paid for, stopped and started with it.
    sqlx::query(
        "update workspaces set status=$2 where id=$1 or (parent_id=$1 and closed_at is null)",
    )
    .bind(ws.as_uuid())
    .bind(status.key())
    .execute(&mut *conn)
    .await
    .map_err(|e| map_sqlx(e, "set workspace status"))?;
    super::ledger::insert(conn, &entry).await?;
    Ok(())
}

/// The email of the workspace's oldest active owner.
pub(crate) async fn owner_email(
    tx: &mut PlatformTx<'_>,
    ws: WorkspaceId,
) -> Result<Option<Email>, AppError> {
    let email: Option<String> = sqlx::query_scalar(
        // archtest: platform-wide
        "select u.email from memberships m \
         join roles r on r.id = m.role_id and r.workspace_id = m.workspace_id \
         join users u on u.id = m.user_id \
         where m.workspace_id = home_of($1) and m.status = 'active' and r.is_system and r.key = $2 \
         order by m.created_at, m.id limit 1",
    )
    .bind(ws.as_uuid())
    .bind(SystemRole::Owner.key())
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "find workspace owner"))?;
    email
        .as_deref()
        .map(|e| stored_email(e, "users.email"))
        .transpose()
}

/// Active memberships in the workspace.
pub(crate) async fn member_count(
    tx: &mut PlatformTx<'_>,
    ws: WorkspaceId,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        // archtest: platform-wide
        "select count(*) from memberships where workspace_id = $1 and status = 'active'",
    )
    .bind(ws.as_uuid())
    .fetch_one(tx.conn())
    .await
    .map_err(|e| map_sqlx(e, "count workspace members"))
}

/// The holds `ws` is under, or every one.
pub(crate) async fn module_holds(
    conn: &mut PgConnection,
    ws: Option<WorkspaceId>,
) -> Result<Vec<ModuleHold>, AppError> {
    let rows: Vec<(String, Option<Uuid>, i32, String, OffsetDateTime)> = sqlx::query_as(
        "select module_id,for_workspace_id,version,why,at from module_holds \
         where $1::uuid is null or for_workspace_id is null or for_workspace_id=$1",
    )
    .bind(ws.map(|ws| ws.as_uuid()))
    .fetch_all(conn)
    .await
    .map_err(|e| map_sqlx(e, "read the held modules"))?;
    rows.into_iter()
        .map(|(module_id, for_ws, version, why, at)| {
            Ok(ModuleHold {
                module_id,
                for_workspace_id: for_ws.map(WorkspaceId),
                version: u32::try_from(version)
                    .map_err(|_| AppError::internal("a held module's version"))?,
                why,
                at,
            })
        })
        .collect()
}

pub(crate) async fn hold_module(conn: &mut PgConnection, h: &ModuleHold) -> Result<(), AppError> {
    sqlx::query(
        "insert into module_holds (module_id,for_workspace_id,version,why,at) \
         values ($1,$2,$3,$4,$5) \
         on conflict (module_id,coalesce(for_workspace_id,'00000000-0000-0000-0000-000000000000')) \
         do update set version=$3,why=$4,at=$5",
    )
    .bind(&h.module_id)
    .bind(h.for_workspace_id.map(|ws| ws.as_uuid()))
    .bind(i32::try_from(h.version).map_err(|_| AppError::internal("a held module's version"))?)
    .bind(&h.why)
    .bind(h.at)
    .execute(conn)
    .await
    .map_err(|e| map_sqlx(e, "hold a module"))?;
    Ok(())
}

pub(crate) async fn unhold_module(
    conn: &mut PgConnection,
    module: &str,
    ws: Option<WorkspaceId>,
) -> Result<(), AppError> {
    // archtest: platform-wide
    sqlx::query(
        "delete from module_holds where module_id=$1 and for_workspace_id is not distinct from $2",
    )
    .bind(module)
    .bind(ws.map(|ws| ws.as_uuid()))
    .execute(conn)
    .await
    .map_err(|e| map_sqlx(e, "let a module go on"))?;
    Ok(())
}

#[async_trait]
impl WorkspaceRepo for PgTenantRepos {
    async fn module_registry(&mut self) -> Result<Option<serde_json::Value>, AppError> {
        let ws = self.workspace_id();
        sqlx::query_scalar("select data from workspace_modules where workspace_id=$1")
            .bind(ws.as_uuid())
            .fetch_optional(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "read module registry"))
    }
    async fn module_holds(&mut self) -> Result<Vec<ModuleHold>, AppError> {
        let ws = self.workspace_id();
        module_holds(self.tx.conn(), Some(ws)).await
    }
    async fn save_module_registry(&mut self, data: serde_json::Value) -> Result<(), AppError> {
        let ws = self.workspace_id();
        sqlx::query("insert into workspace_modules (workspace_id,data) values ($1,$2) on conflict (workspace_id) do update set data=excluded.data")
            .bind(ws.as_uuid()).bind(data).execute(self.tx.conn()).await.map_err(|e| map_sqlx(e, "write module registry"))?;
        Ok(())
    }

    async fn setup(&mut self) -> Result<SetupState, AppError> {
        let ws = self.workspace_id();
        let data: Option<serde_json::Value> =
            sqlx::query_scalar("select data from workspace_setups where workspace_id=$1")
                .bind(ws.as_uuid())
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read workspace setup"))?;
        Ok(match data {
            Some(data) => serde_json::from_value(data)?,
            None => SetupState::default(),
        })
    }

    async fn save_setup(&mut self, state: &SetupState) -> Result<(), AppError> {
        let ws = self.workspace_id();
        sqlx::query(
            "insert into workspace_setups (workspace_id,data) values ($1,$2) \
             on conflict (workspace_id) do update set data=excluded.data, updated_at=now()",
        )
        .bind(ws.as_uuid())
        .bind(serde_json::to_value(state)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "write workspace setup"))?;
        Ok(())
    }

    async fn idle_people(
        &mut self,
        before: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<PersonId>, AppError> {
        let ws = self.workspace_id();
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "select id from (select p.id, coalesce((select \
             max(greatest(c.last_inbound_at,c.last_outbound_at,c.created_at)) \
             from conversations c where c.workspace_id=p.workspace_id and c.person_id=p.id), \
             p.created_at) as last_at from people p where p.workspace_id=$1 \
             and p.merged_into is null and p.erased_at is null and p.created_at<$2 \
             and not exists (select 1 from journeys j where j.workspace_id=p.workspace_id \
             and j.person_id=p.id and (j.updated_at>=$2 or exists (select 1 from sales_orders o \
             where o.workspace_id=j.workspace_id and o.journey_id=j.id \
             and (o.closed_at is null or o.updated_at>=$2)))) \
             and not exists (select 1 from call_sessions s where s.workspace_id=p.workspace_id \
             and s.person_id=p.id and s.started_at>=$2)) x \
             where last_at<$2 order by last_at, id limit $3",
        )
        .bind(ws.as_uuid())
        .bind(before)
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list idle people"))?;
        Ok(ids.into_iter().map(PersonId).collect())
    }

    async fn guide_facts(&mut self) -> Result<GuideFacts, AppError> {
        // Each count reads at most as many rows as it can tell apart.
        const COUNTS: &[(&str, &str)] = &[
            (
                "cards",
                "knowledge_cards t where t.body <> '' and t.archived_at is null",
            ),
            (
                "card_about",
                "knowledge_cards t where t.key = 'who_we_are' and (t.body <> '' or t.archived_at is not null)",
            ),
            (
                "card_products",
                "knowledge_cards t where t.key = 'products_prices' and (t.body <> '' or t.archived_at is not null)",
            ),
            ("ideas", "ideas t where true"),
            ("ideas_started", "ideas t where t.status = 'in_production'"),
            ("materials", "studio_materials t where t.erased_at is null"),
            (
                "materials_shareable",
                "studio_materials t where t.erased_at is null and t.share in ('shareable', 'product_only')",
            ),
            (
                "contents",
                "studio_production_projects t where not t.archived",
            ),
            (
                "contents_made",
                "studio_production_projects t where jsonb_array_length(coalesce(nullif(t.data->'packages', 'null'), '[]')) > 0",
            ),
            ("prospects", "prospects t where true"),
            ("prospects_decided", "prospects t where t.status <> 'new'"),
            ("research_tasks", "research_tasks t where true"),
            ("sales_stages", "sales_settings t where true"),
            ("orders", "sales_orders t where true"),
            ("orders_paid", "sales_orders t where t.paid_minor > 0"),
            ("results_goal", "results_settings t where true"),
            ("posts_planned", "studio_posts t where t.retired_at is null"),
            ("posts_published", "studio_publications t where true"),
        ];
        let columns: Vec<String> = COUNTS
            .iter()
            .map(|(name, from)| {
                format!(
                    "'{name}', (select count(*) from (select 1 from {from} and t.workspace_id = $1 limit {}) x)",
                    GuideFacts::ENOUGH
                )
            })
            .collect();
        let facts: sqlx::types::Json<GuideFacts> = sqlx::query_scalar(&format!(
            "select jsonb_build_object({})",
            columns.join(", ")
        ))
        .bind(self.workspace_id().as_uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read the modules' first steps"))?;
        Ok(facts.0)
    }

    async fn lock(&mut self) -> Result<WorkspaceRow, AppError> {
        let ws = self.workspace_id();
        lock(self.tx.conn(), ws).await
    }
    async fn set_status(
        &mut self,
        ws: WorkspaceId,
        status: WorkspaceStatus,
        reason: &str,
        by: &jt_ledger::Actor,
    ) -> Result<(), AppError> {
        super::same_workspace(self.workspace_id(), ws)?;
        set_status(self.tx.conn(), ws, status, reason, by).await
    }

    async fn get(&mut self) -> Result<WorkspaceRow, AppError> {
        let ws = self.workspace_id();
        let record: Option<WorkspaceRecord> = sqlx::query_as(concat!(
            "select ",
            columns!(),
            " from workspaces where id = $1"
        ))
        .bind(ws.as_uuid())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find workspace"))?;
        record
            .ok_or_else(|| AppError::not_found("no such workspace"))?
            .into_row()
    }

    async fn rooms(
        &mut self,
        module: Option<&str>,
        after: Option<WorkspaceId>,
        limit: u32,
    ) -> Result<Vec<WorkspaceRow>, AppError> {
        let records: Vec<WorkspaceRecord> = sqlx::query_as(concat!(
            "select ",
            columns!(),
            " from workspaces w where parent_id = $1 and ($2::text is null or module_id = $2) \
             and ($3::uuid is null or (created_at, id) > \
                 (select a.created_at, a.id from workspaces a where a.id = $3)) \
             order by created_at, id limit $4"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(module)
        .bind(after.map(|ws| ws.as_uuid()))
        .bind(i64::from(limit))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list the rooms of a workspace"))?;
        records.into_iter().map(WorkspaceRecord::into_row).collect()
    }

    async fn room(&mut self, slug: &str) -> Result<Option<WorkspaceRow>, AppError> {
        let record: Option<WorkspaceRecord> = sqlx::query_as(concat!(
            "select ",
            columns!(),
            " from workspaces where parent_id = $1 and slug = $2"
        ))
        .bind(self.workspace_id().as_uuid())
        .bind(slug)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "find a room"))?;
        record.map(WorkspaceRecord::into_row).transpose()
    }

    async fn rooms_opened_since(&mut self, since: OffsetDateTime) -> Result<i64, AppError> {
        sqlx::query_scalar(
            "select count(*) from workspaces where parent_id = $1 and created_at >= $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(since)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "count the rooms opened"))
    }

    async fn save_room(&mut self, row: &WorkspaceRow) -> Result<(), AppError> {
        super::same_workspace(self.workspace_id(), row.id)?;
        let room = row
            .room
            .as_ref()
            .ok_or_else(|| AppError::internal("a room stands under a workspace"))?;
        sqlx::query(
            "insert into workspaces (id, name, slug, status, created_at, parent_id, module_id, \
             closed_at, business_name) values ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             on conflict (id) do update set name = $2, status = $4, closed_at = $8, \
             business_name = $9 where workspaces.id = $1",
        )
        .bind(row.id.as_uuid())
        .bind(&row.name)
        .bind(&row.slug)
        .bind(row.status.key())
        .bind(row.created_at)
        .bind(room.parent_id.as_uuid())
        .bind(&room.module_id)
        .bind(room.closed_at)
        .bind(&room.business_name)
        .execute(self.tx.conn())
        .await
        .map_err(|e| {
            let constraint = e.as_database_error().and_then(|d| d.constraint());
            if constraint == Some(super::capabilities::BUSINESS_ACCOUNT) {
                // Put back, its accounts stand in the business again.
                return AppError {
                    details: serde_json::json!({
                        "reason": "account_held",
                        "next": "one of this copy's accounts was connected elsewhere in the \
                                 business meanwhile: retire that capability, then put the copy back",
                    }),
                    ..AppError::conflict("an account of this copy is connected elsewhere")
                };
            }
            map_sqlx(e, "save a room")
        })?;
        Ok(())
    }
}

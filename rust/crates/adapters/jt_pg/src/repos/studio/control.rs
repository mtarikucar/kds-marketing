use super::*;
use jt_strategy::LaneKind;
#[async_trait]
impl StudioControlRepo for PgTenantRepos {
    async fn binding_control(
        &mut self,
        id: AdSetBindingId,
    ) -> Result<Option<BindingControl>, AppError> {
        let row: Option<Option<Value>> = sqlx::query_scalar(
            "select control from studio_adset_bindings where workspace_id=$1 and id=$2",
        )
        .bind(self.workspace_id().0)
        .bind(id.0)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "binding control"))?;
        row.flatten().map(decode).transpose()
    }
    async fn save_binding_control(&mut self, c: BindingControl) -> Result<(), AppError> {
        self.lock_control().await?;
        let b = StudioRepo::get_binding(self, c.binding_id)
            .await?
            .ok_or_else(|| AppError::not_found("binding"))?;
        b.chain.require_same(&c.chain).map_err(invalid)?;
        sqlx::query("update studio_adset_bindings set control=$3 where workspace_id=$1 and id=$2")
            .bind(self.workspace_id().0)
            .bind(c.binding_id.0)
            .bind(encode(&c)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "save binding control"))?;
        Ok(())
    }
    async fn lock_control(&mut self) -> Result<StudioControl, AppError> {
        let ws = self.workspace_id();
        let initial = StudioControl {
            spend_stopped: Default::default(),
            shoot_link: None,
            plan_link: None,
            weekly_report: None,
            shooter: None,
            workspace_id: ws,
            brake_engaged: false,
            revision: 0,
            lanes: Default::default(),
            removed: Default::default(),
        };
        sqlx::query(
            "insert into studio_control(workspace_id,data) values($1,$2) on conflict do nothing",
        )
        .bind(ws.0)
        .bind(encode(&initial)?)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "ensure Studio control"))?;
        let row =
            sqlx::query_scalar("select data from studio_control where workspace_id=$1 for update")
                .bind(ws.0)
                .fetch_one(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "lock Studio control"))?;
        let mut control: StudioControl = decode(row)?;
        // A removed module stops its lane (design 2026-11-10 S25); derived here, never stored.
        let registry: Option<Value> =
            sqlx::query_scalar("select data from workspace_modules where workspace_id=$1")
                .bind(ws.0)
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read the module registry"))?;
        control.removed = jt_app::usecases::modules::removed_lanes(registry.as_ref())?;
        Ok(control)
    }
    async fn read_control(&mut self) -> Result<StudioControl, AppError> {
        let ws = self.workspace_id();
        let row: Option<Value> =
            sqlx::query_scalar("select data from studio_control where workspace_id=$1")
                .bind(ws.0)
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read Studio control"))?;
        let mut control: StudioControl = match row {
            Some(row) => decode(row)?,
            None => StudioControl {
                spend_stopped: Default::default(),
                shoot_link: None,
                plan_link: None,
                weekly_report: None,
                shooter: None,
                workspace_id: ws,
                brake_engaged: false,
                revision: 0,
                lanes: Default::default(),
                removed: Default::default(),
            },
        };
        let registry: Option<Value> =
            sqlx::query_scalar("select data from workspace_modules where workspace_id=$1")
                .bind(ws.0)
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read the module registry"))?;
        control.removed = jt_app::usecases::modules::removed_lanes(registry.as_ref())?;
        Ok(control)
    }
    async fn set_brake(
        &mut self,
        expected: u64,
        lane: Option<LaneKind>,
        engaged: bool,
    ) -> Result<StudioControl, AppError> {
        let mut c = self.lock_control().await?;
        if c.revision != expected {
            return Err(AppError::conflict("control revision changed"));
        }
        if let Some(lane) = lane {
            c.lanes.entry(lane).or_default().brake_engaged = engaged;
        } else {
            c.brake_engaged = engaged;
        }
        c.revision = c
            .revision
            .checked_add(1)
            .ok_or_else(|| AppError::conflict("revision overflow"))?;
        sqlx::query("update studio_control set data=$2 where workspace_id=$1")
            .bind(self.workspace_id().0)
            .bind(encode(&c)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "set Studio brake"))?;
        Ok(c)
    }
    async fn spend_stop(&mut self) -> Result<jt_studio::SpendStop, AppError> {
        let row: Option<Value> =
            sqlx::query_scalar("select data from studio_control where workspace_id=$1")
                .bind(self.workspace_id().0)
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read spend stop"))?;
        Ok(match row {
            Some(data) => decode::<StudioControl>(data)?.spend_stopped,
            None => Default::default(),
        })
    }
    async fn set_spend_stop(
        &mut self,
        expected: u64,
        stop: jt_studio::SpendStop,
        paid_brake: Option<bool>,
        release_workspace_brake: bool,
    ) -> Result<StudioControl, AppError> {
        let mut c = self.lock_control().await?;
        if c.revision != expected {
            return Err(AppError::conflict("control revision changed"));
        }
        c.spend_stopped = stop;
        if release_workspace_brake {
            c.brake_engaged = false;
        }
        if let Some(engaged) = paid_brake {
            c.lanes.entry(LaneKind::Paid).or_default().brake_engaged = engaged;
        }
        c.revision = c
            .revision
            .checked_add(1)
            .ok_or_else(|| AppError::conflict("revision overflow"))?;
        sqlx::query("update studio_control set data=$2 where workspace_id=$1")
            .bind(self.workspace_id().0)
            .bind(encode(&c)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "set spend stop"))?;
        Ok(c)
    }
    async fn set_shoot_link(&mut self, link: Option<jt_studio::ShootLink>) -> Result<(), AppError> {
        let mut c = self.lock_control().await?;
        c.shoot_link = link;
        sqlx::query("update studio_control set data=$2 where workspace_id=$1")
            .bind(self.workspace_id().0)
            .bind(encode(&c)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "set shoot link"))?;
        Ok(())
    }
    async fn set_plan_link(&mut self, link: Option<jt_studio::PlanLink>) -> Result<(), AppError> {
        let mut c = self.lock_control().await?;
        c.plan_link = link;
        sqlx::query("update studio_control set data=$2 where workspace_id=$1")
            .bind(self.workspace_id().0)
            .bind(encode(&c)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "set plan link"))?;
        Ok(())
    }
    async fn set_shooter(
        &mut self,
        person: Option<jt_studio::ShootPerson>,
    ) -> Result<(), AppError> {
        let mut c = self.lock_control().await?;
        c.shooter = person;
        sqlx::query("update studio_control set data=$2 where workspace_id=$1")
            .bind(self.workspace_id().0)
            .bind(encode(&c)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "set who films"))?;
        Ok(())
    }
    async fn set_weekly_report(
        &mut self,
        mark: jt_studio::WeeklyReportMark,
    ) -> Result<(), AppError> {
        let mut c = self.lock_control().await?;
        c.weekly_report = Some(mark);
        sqlx::query("update studio_control set data=$2 where workspace_id=$1")
            .bind(self.workspace_id().0)
            .bind(encode(&c)?)
            .execute(self.tx.conn())
            .await
            .map_err(|e| map_sqlx(e, "set weekly report"))?;
        Ok(())
    }
}

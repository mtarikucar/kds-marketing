use super::{inserted, map_sqlx, reference};
use crate::uow::PgTenantRepos;
use async_trait::async_trait;
use jt_app::{error::AppError, ports::compliance::AdShareRepo};
use jt_inbox::{AdShare, PersonId};

#[async_trait]
impl AdShareRepo for PgTenantRepos {
    async fn insert(&mut self, row: AdShare) -> Result<(), AppError> {
        let ws = self.workspace_id();
        reference(self.tx.conn(), ws, "people", row.person_id.as_uuid()).await?;
        let mut data = value!(&row);
        data["workspace_id"] = value!(ws);
        inserted(sqlx::query("insert into ad_shares select * from jsonb_populate_record(null::ad_shares,$1) where workspace_id=$2 on conflict do nothing")
            .bind(data).bind(ws.as_uuid()).execute(self.tx.conn()).await.map_err(|e|map_sqlx(e,"insert ad share"))?)?;
        super::touch_person(self, row.person_id).await
    }
    async fn list(&mut self, person: PersonId) -> Result<Vec<AdShare>, AppError> {
        many!(sqlx::query_scalar("select to_jsonb(c) from ad_shares c where workspace_id=$1 and person_id=$2 order by at,id")
            .bind(self.workspace_id().as_uuid()).bind(person.as_uuid()),self,AdShare)
    }
    async fn people(&mut self, limit: u32) -> Result<Vec<PersonId>, AppError> {
        let ids: Vec<uuid::Uuid> = sqlx::query_scalar(
            "select distinct person_id from ad_shares where workspace_id=$1 order by person_id limit $2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(i64::from(limit.clamp(1, 50_000)))
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list ad share people"))?;
        Ok(ids.into_iter().map(PersonId::from).collect())
    }
}

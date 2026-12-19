//! `ideas` (migration `0079_ideas`): the ideas module's own records ([`jt_studio::Idea`]), the
//! idea as JSON with its status, repeat key, production and revision beside it for reading. An
//! idea that breaks its rules is `INTERNAL`; a taken id, or a revision that does not follow the
//! stored one, is `CONFLICT`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::ideas::IdeaRepo;
use jt_studio::{Idea, IdeaId};
use serde_json::Value;
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgTenantRepos;

fn decode(v: Value) -> Result<Idea, AppError> {
    let idea: Idea =
        serde_json::from_value(v).map_err(|_| AppError::internal("invalid stored idea"))?;
    idea.validate()
        .map_err(|_| AppError::internal("invalid stored idea"))?;
    Ok(idea)
}

fn encode(idea: &Idea) -> Result<Value, AppError> {
    idea.validate()
        .map_err(|_| AppError::internal("invalid idea"))?;
    serde_json::to_value(idea).map_err(|_| AppError::internal("cannot encode idea"))
}

fn revision(idea: &Idea) -> Result<i64, AppError> {
    i64::try_from(idea.revision).map_err(|_| AppError::internal("invalid idea revision"))
}

#[async_trait]
impl IdeaRepo for PgTenantRepos {
    async fn insert_idea(&mut self, idea: &Idea) -> Result<(), AppError> {
        if idea.workspace_id != self.workspace_id() {
            return Err(AppError::internal("idea of another workspace"));
        }
        let data = encode(idea)?;
        let done = sqlx::query(
            "insert into ideas(workspace_id, id, status, repeat_key, area_id, revision, \
             created_at, updated_at, data) values($1,$2,$3,$4,$5,$6,$7,$8,$9) \
             on conflict do nothing",
        )
        .bind(self.workspace_id().0)
        .bind(idea.id.0)
        .bind(idea.status.key())
        .bind(idea.repeat_key())
        .bind(idea.area_id)
        .bind(revision(idea)?)
        .bind(idea.created_at)
        .bind(idea.updated_at)
        .bind(data)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert idea"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("idea id taken"));
        }
        Ok(())
    }

    async fn get_idea(&mut self, id: IdeaId) -> Result<Option<Idea>, AppError> {
        let row: Option<Value> =
            sqlx::query_scalar("select data from ideas where workspace_id=$1 and id=$2")
                .bind(self.workspace_id().0)
                .bind(id.0)
                .fetch_optional(self.tx.conn())
                .await
                .map_err(|e| map_sqlx(e, "read idea"))?;
        row.map(decode).transpose()
    }

    async fn list_ideas(&mut self) -> Result<Vec<Idea>, AppError> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "select data from ideas where workspace_id=$1 order by created_at desc, id desc",
        )
        .bind(self.workspace_id().0)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list ideas"))?;
        rows.into_iter().map(decode).collect()
    }

    async fn idea_of_area(&mut self, area_id: Uuid) -> Result<Option<Idea>, AppError> {
        let row: Option<Value> = sqlx::query_scalar(
            "select data from ideas where workspace_id=$1 and area_id=$2 \
             order by created_at limit 1",
        )
        .bind(self.workspace_id().0)
        .bind(area_id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "read idea of area"))?;
        row.map(decode).transpose()
    }

    async fn update_idea(&mut self, idea: &Idea) -> Result<(), AppError> {
        let data = encode(idea)?;
        let done = sqlx::query(
            "update ideas set status=$3, repeat_key=$4, area_id=$5, revision=$6, updated_at=$7, \
             data=$8 where workspace_id=$1 and id=$2 and revision=$6-1",
        )
        .bind(self.workspace_id().0)
        .bind(idea.id.0)
        .bind(idea.status.key())
        .bind(idea.repeat_key())
        .bind(idea.area_id)
        .bind(revision(idea)?)
        .bind(idea.updated_at)
        .bind(data)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "update idea"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::conflict("idea revision changed"));
        }
        Ok(())
    }
}

//! What the ideas are planned from (`ports::board`, migration `0092_board`).
use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::board::{BoardKind, BoardRecord, BoardRepo};
use uuid::Uuid;

use super::map_sqlx;
use crate::uow::PgTenantRepos;

fn row(value: serde_json::Value) -> Result<BoardRecord, AppError> {
    serde_json::from_value(value).map_err(|_| AppError::internal("invalid stored board record"))
}

fn json(value: &impl serde::Serialize) -> Result<serde_json::Value, AppError> {
    serde_json::to_value(value).map_err(|_| AppError::internal("cannot encode a board record"))
}

#[async_trait]
impl BoardRepo for PgTenantRepos {
    async fn insert(&mut self, rec: &BoardRecord) -> Result<bool, AppError> {
        let done = sqlx::query(
            "insert into board_records (workspace_id,id,kind,key,state,title,data,reason,\
             written_by,created_at,updated_at) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
             on conflict (workspace_id,kind,key) where key is not null do nothing",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(rec.id)
        .bind(rec.kind.key())
        .bind(&rec.key)
        .bind(rec.state.key())
        .bind(&rec.title)
        .bind(json(&rec.data)?)
        .bind(&rec.reason)
        .bind(json(&rec.written_by)?)
        .bind(rec.created_at)
        .bind(rec.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "insert board record"))?;
        Ok(done.rows_affected() == 1)
    }
    async fn lock(&mut self, id: Uuid) -> Result<Option<BoardRecord>, AppError> {
        let found: Option<serde_json::Value> = sqlx::query_scalar(
            "select to_jsonb(b) from board_records b where workspace_id=$1 and id=$2 for update",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(id)
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "lock board record"))?;
        found.map(row).transpose()
    }
    async fn update(&mut self, rec: &BoardRecord) -> Result<(), AppError> {
        let done = sqlx::query(
            "update board_records set key=$3,state=$4,title=$5,data=$6,reason=$7,written_by=$8,\
             updated_at=$9 where workspace_id=$1 and id=$2",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(rec.id)
        .bind(&rec.key)
        .bind(rec.state.key())
        .bind(&rec.title)
        .bind(json(&rec.data)?)
        .bind(&rec.reason)
        .bind(json(&rec.written_by)?)
        .bind(rec.updated_at)
        .execute(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "update board record"))?;
        if done.rows_affected() == 0 {
            return Err(AppError::not_found("no such record"));
        }
        Ok(())
    }
    async fn list(
        &mut self,
        kind: Option<BoardKind>,
        closed: bool,
    ) -> Result<Vec<BoardRecord>, AppError> {
        let rows: Vec<serde_json::Value> = sqlx::query_scalar(
            "select to_jsonb(b) from board_records b where workspace_id=$1 \
             and ($2::text is null or kind=$2) and ($3 or state<>'closed') \
             order by created_at desc,id desc limit 1000",
        )
        .bind(self.workspace_id().as_uuid())
        .bind(kind.map(BoardKind::key))
        .bind(closed)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|e| map_sqlx(e, "list board records"))?;
        rows.into_iter().map(row).collect()
    }
}

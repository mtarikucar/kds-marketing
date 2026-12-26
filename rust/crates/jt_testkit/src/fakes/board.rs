//! The in-memory board records (`ports::board`, migration `0092_board`).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::board::{BoardKind, BoardRecord, BoardRepo};
use uuid::Uuid;

#[allow(unused_imports)]
use super::state::{MemBundle, MemState};
use super::tenant::MemTenant;

impl MemTenant {
    fn board_of(&self, keep: impl Fn(&BoardRecord) -> bool) -> Vec<BoardRecord> {
        let ws = self.ws;
        self.state()
            .board
            .iter()
            .filter(|(w, b)| *w == ws && keep(b))
            .map(|(_, b)| b.clone())
            .collect()
    }
}

#[async_trait]
impl BoardRepo for MemTenant {
    async fn insert(&mut self, row: &BoardRecord) -> Result<bool, AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            if row.key.is_some()
                && !t
                    .board_of(|b| b.kind == row.kind && b.key == row.key)
                    .is_empty()
            {
                return Ok(false);
            }
            t.tx.write(move |s: &mut MemState| s.board.push((ws, row.clone())));
            Ok(true)
        })
    }
    async fn lock(&mut self, id: Uuid) -> Result<Option<BoardRecord>, AppError> {
        Ok(self.board_of(|b| b.id == id).pop())
    }
    async fn update(&mut self, row: &BoardRecord) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            if t.board_of(|b| b.id == row.id).is_empty() {
                return Err(AppError::not_found("no such record"));
            }
            t.tx.write(move |s: &mut MemState| {
                for (w, b) in &mut s.board {
                    if *w == ws && b.id == row.id {
                        *b = row.clone();
                    }
                }
            });
            Ok(())
        })
    }
    async fn list(
        &mut self,
        kind: Option<BoardKind>,
        closed: bool,
    ) -> Result<Vec<BoardRecord>, AppError> {
        let mut rows =
            self.board_of(|b| kind.is_none_or(|k| k == b.kind) && (closed || b.is_open()));
        rows.sort_by_key(|b| std::cmp::Reverse((b.created_at, b.id)));
        rows.truncate(1000);
        Ok(rows)
    }
}

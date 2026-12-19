//! The in-memory past-results module (`ports::results`, migration `0079_results`).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::results::{GoalRow, ResultsRepo};

#[allow(unused_imports)]
use super::state::{MemBundle, MemState};
use super::tenant::MemTenant;

#[async_trait]
impl ResultsRepo for MemTenant {
    async fn goal(&mut self) -> Result<Option<GoalRow>, AppError> {
        let ws = self.ws;
        Ok(self
            .state()
            .results_goals
            .iter()
            .find(|(w, _)| *w == ws)
            .map(|(_, g)| g.clone()))
    }
    async fn save_goal(&mut self, row: &GoalRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                s.results_goals.retain(|(w, _)| *w != ws);
                s.results_goals.push((ws, row.clone()));
            });
            Ok(())
        })
    }
}

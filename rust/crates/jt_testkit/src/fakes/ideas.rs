//! The in-memory ideas (`0079_ideas`): a taken id is `CONFLICT`, a write follows the stored
//! revision by one, one idea per production, and an idea that breaks its rules is `INTERNAL`.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::ideas::IdeaRepo;
use jt_studio::{Idea, IdeaId};
use uuid::Uuid;

use super::state::{MemBundle, MemState};
use super::studio_edits::micros;
use super::tenant::MemTenant;

impl MemTenant {
    fn idea_rows(&self) -> impl Iterator<Item = &Idea> {
        let ws = self.ws;
        self.state()
            .ideas
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, i)| i)
    }
}

fn stored(idea: &Idea) -> Idea {
    Idea {
        created_at: micros(idea.created_at),
        updated_at: micros(idea.updated_at),
        ..idea.clone()
    }
}

#[async_trait]
impl IdeaRepo for MemTenant {
    async fn insert_idea(&mut self, idea: &Idea) -> Result<(), AppError> {
        let idea = stored(idea);
        self.call(|t| {
            if idea.workspace_id != t.ws || idea.validate().is_err() {
                return Err(AppError::internal("invalid idea"));
            }
            if t.idea_rows().any(|i| i.id == idea.id) {
                return Err(AppError::conflict("idea id taken"));
            }
            if idea.area_id.is_some() && t.idea_rows().any(|i| i.area_id == idea.area_id) {
                return Err(AppError::conflict("the production has its idea"));
            }
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| s.ideas.push((ws, idea.clone())));
            Ok(())
        })
    }

    async fn get_idea(&mut self, id: IdeaId) -> Result<Option<Idea>, AppError> {
        Ok(self.idea_rows().find(|i| i.id == id).cloned())
    }

    async fn list_ideas(&mut self) -> Result<Vec<Idea>, AppError> {
        let mut rows: Vec<Idea> = self.idea_rows().cloned().collect();
        rows.sort_by_key(|r| std::cmp::Reverse((r.created_at, r.id.0)));
        Ok(rows)
    }

    async fn idea_of_area(&mut self, area_id: Uuid) -> Result<Option<Idea>, AppError> {
        Ok(self
            .idea_rows()
            .find(|i| i.area_id == Some(area_id))
            .cloned())
    }

    async fn update_idea(&mut self, idea: &Idea) -> Result<(), AppError> {
        let idea = stored(idea);
        self.call(|t| {
            if idea.workspace_id != t.ws || idea.validate().is_err() {
                return Err(AppError::internal("invalid idea"));
            }
            let follows = t
                .idea_rows()
                .find(|i| i.id == idea.id)
                .is_some_and(|i| i.revision + 1 == idea.revision);
            if !follows {
                return Err(AppError::conflict("idea revision changed"));
            }
            if idea.area_id.is_some()
                && t.idea_rows()
                    .any(|i| i.id != idea.id && i.area_id == idea.area_id)
            {
                return Err(AppError::conflict("the production has its idea"));
            }
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                if let Some((_, i)) = s
                    .ideas
                    .iter_mut()
                    .find(|(w, i)| *w == ws && i.id == idea.id)
                {
                    *i = idea.clone();
                }
            });
            Ok(())
        })
    }
}

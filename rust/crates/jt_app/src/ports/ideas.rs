//! The ideas module's own records (`0079_ideas`, [`jt_studio::Idea`]): one row per idea, its
//! status and repeat key kept beside it for reading.
//!
//! Contracts every adapter keeps:
//! - [`IdeaRepo::insert_idea`] stores a new id; a taken id is `CONFLICT`.
//! - [`IdeaRepo::update_idea`] writes revision `n` over revision `n − 1` of the same idea; anything
//!   else is `CONFLICT` and writes nothing.
//! - Every idea read or written is the bundle's workspace's; an idea that breaks
//!   [`jt_studio::Idea::validate`] is `INTERNAL`.

use async_trait::async_trait;
use jt_studio::{Idea, IdeaId};
use uuid::Uuid;

use crate::error::AppError;

#[async_trait]
pub trait IdeaRepo: Send + Sync {
    async fn insert_idea(&mut self, idea: &Idea) -> Result<(), AppError>;
    async fn get_idea(&mut self, id: IdeaId) -> Result<Option<Idea>, AppError>;
    /// Every idea, newest first.
    async fn list_ideas(&mut self) -> Result<Vec<Idea>, AppError>;
    /// The idea a production was opened from.
    async fn idea_of_area(&mut self, area_id: Uuid) -> Result<Option<Idea>, AppError>;
    async fn update_idea(&mut self, idea: &Idea) -> Result<(), AppError>;
}

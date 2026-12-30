//! What the automatic replies asked the owner (`autoreply`'s owner items) and somebody answered:
//! once a person, or an agent of the business, wrote to the customer after the question, its task
//! is nobody's work any more.

use std::collections::HashSet;

use jt_inbox::{ConversationId, TaskId, TaskStatus};
use time::OffsetDateTime;

use super::presence::Around;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;

/// The open tasks of the automatic replies' questions, as they stand.
#[derive(Default)]
pub(super) struct Asked {
    /// Still a person's to answer.
    pub open: HashSet<TaskId>,
    /// A person wrote to the customer since, and the task was left open.
    pub answered: HashSet<TaskId>,
}

pub(super) async fn asked(r: &mut dyn TenantRepos) -> Result<Asked, AppError> {
    let mut out = Asked::default();
    for item in r.auto_reply().owner_tasks_open().await? {
        let Some(task) = item.task_id else { continue };
        let answered = match r.conversations().get(item.conversation_id).await? {
            Some(c) => Around::read(r, &c, item.created_at)
                .await?
                .person_wrote_after(item.created_at),
            None => false,
        };
        if answered {
            out.answered.insert(task);
        } else {
            out.open.insert(task);
        }
    }
    Ok(out)
}

/// The business wrote to the customer of `conversation` at `at`: every question asked before is
/// closed, in the caller's transaction.
pub(super) async fn close(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    conversation: ConversationId,
    at: OffsetDateTime,
) -> Result<(), AppError> {
    for item in r.auto_reply().owner_items_open(conversation).await? {
        if item.created_at > at {
            continue;
        }
        let Some(id) = item.task_id else { continue };
        if let Some(task) = r.tasks().get(id).await?
            && task.status == TaskStatus::Open
        {
            super::tasks::finish(ctx, r, &task).await?;
        }
    }
    Ok(())
}

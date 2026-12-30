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
use crate::ports::reply_model::OwnerItem;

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
    for item in r.auto_reply().owner_items_with_open_task().await? {
        let Some(task) = item.task_id else { continue };
        if person_answered(r, &item).await? {
            out.answered.insert(task);
        } else {
            out.open.insert(task);
        }
    }
    Ok(out)
}

/// Whether a person of the business wrote to the customer after `item` was asked, by `presence`'s
/// rule: an away message or an instant answer of the platform's is no person's.
async fn person_answered(r: &mut dyn TenantRepos, item: &OwnerItem) -> Result<bool, AppError> {
    let Some(c) = r.conversations().get(item.conversation_id).await? else {
        return Ok(false);
    };
    let around = Around::read(r, &c, item.created_at).await?;
    Ok(around.person_wrote_after(item.created_at))
}

/// Closes the questions of `conversation` a person has answered since, in the caller's
/// transaction. Called when a message the business wrote elsewhere is filed, and before the
/// automatic replies ask again: a question raised anew then gets a task and a notice of its own.
pub(super) async fn close_answered(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    conversation: ConversationId,
) -> Result<(), AppError> {
    for item in r.auto_reply().owner_items_open(conversation).await? {
        if item.task_id.is_some() && person_answered(r, &item).await? {
            finish(ctx, r, &item).await?;
        }
    }
    Ok(())
}

/// A person or an agent of the business wrote to the customer of `conversation` at `at`: every
/// question asked before is closed, in the caller's transaction.
pub(super) async fn close(
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    conversation: ConversationId,
    at: OffsetDateTime,
) -> Result<(), AppError> {
    for item in r.auto_reply().owner_items_open(conversation).await? {
        if item.created_at <= at {
            finish(ctx, r, &item).await?;
        }
    }
    Ok(())
}

async fn finish(ctx: &Ctx, r: &mut dyn TenantRepos, item: &OwnerItem) -> Result<(), AppError> {
    if let Some(id) = item.task_id
        && let Some(task) = r.tasks().get(id).await?
        && task.status == TaskStatus::Open
    {
        super::tasks::finish(ctx, r, &task).await?;
    }
    Ok(())
}

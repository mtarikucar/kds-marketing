//! The orders an agent is offered (`work.pending`, `sales_order`): an order is work when
//! something about it changed that lets it go on, or when it was left lying.
//!
//! An open order is not work by itself: one in production is only being made. It is offered
//! - at once when what its stage waited for was settled while it stood there (paid, approved);
//! - otherwise [`QUIET_FOR`] after the last thing that happened to it, whether its stage's rule
//!   still holds it or not.
//!
//! An agent that cannot tell where an order stands, or finds it only needs more time, leaves the
//! owner a task on its journey. A task written after the order was last touched rests it while the
//! task is open, and [`QUIET_FOR`] after it was written once it is closed. So an order that is
//! offered always rests after a new task, and a payment or an answer that comes later offers it
//! again whatever was asked before.

use jt_inbox::{ConversationId, JourneyId, Task, TaskStatus};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::sales::{after_sale, blocker};
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::sales::{ApprovalRow, MAX_ORDER_PAGE, OrderRow, StageRow};

/// How long an order nobody touched is left alone.
pub const QUIET_FOR: Duration = Duration::days(3);
/// The most orders offered at a time, the settled ones and then the longest untouched first.
pub const OFFERED: usize = 5;

/// An open order to look at now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DueOrder {
    pub order_id: Uuid,
    pub journey_id: JourneyId,
    /// The conversation its customer last wrote in, when they wrote.
    pub conversation_id: Option<ConversationId>,
    pub stage: String,
    /// The stage after it, the only one it can be moved to.
    pub next: String,
    /// What keeps it at its stage: `needs_approval`, `needs_payment` or `needs_full_payment`.
    pub blocked_by: Option<&'static str>,
    /// What its stage waited for was settled since it came there.
    pub settled: bool,
}

/// The orders to look at now, at most [`OFFERED`].
pub(crate) async fn due(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<DueOrder>, AppError> {
    let registry = r.workspace().module_registry().await?;
    if !super::modules::installed_in(registry.as_ref(), super::modules::SALES)? {
        return Ok(Vec::new());
    }
    let Some(stages) = after_sale(r).await? else {
        return Ok(Vec::new());
    };
    let mut open = r.sales().orders(true, MAX_ORDER_PAGE).await?;
    if open.len() >= MAX_ORDER_PAGE as usize {
        // The page holds the last touched; the ones left lying are at the other end.
        let quiet = r.sales().quietest_orders(MAX_ORDER_PAGE).await?;
        let seen: std::collections::HashSet<Uuid> = open.iter().map(|o| o.id).collect();
        open.extend(quiet.into_iter().filter(|o| !seen.contains(&o.id)));
    }
    let mut found = Vec::new();
    for order in open {
        let Some(at) = stages.iter().position(|s| s.key == order.stage) else {
            continue;
        };
        let (here, Some(next)) = (&stages[at], stages.get(at + 1)) else {
            continue;
        };
        // Its approvals can only make it younger: read where they may settle its stage, or where
        // it looks quiet without them.
        if !here.needs_approval
            && !settled_here(&order, here, &[])
            && order.updated_at + QUIET_FOR > now
        {
            continue;
        }
        let approvals = r
            .sales()
            .approvals_for("order", &order.id.to_string())
            .await?;
        let touched = last_touch(&order, &approvals);
        let blocked_by = blocker(&order, here, &approvals);
        let settled = blocked_by.is_none() && settled_here(&order, here, &approvals);
        if !settled && touched + QUIET_FOR > now {
            continue;
        }
        if asked_about(r, &order, touched, now).await? {
            continue;
        }
        found.push((
            touched,
            DueOrder {
                order_id: order.id,
                journey_id: order.journey_id,
                conversation_id: None,
                stage: order.stage,
                next: next.key.clone(),
                blocked_by,
                settled,
            },
        ));
    }
    found.sort_by_key(|(touched, o)| (!o.settled, *touched, o.order_id));
    let mut out: Vec<DueOrder> = found.into_iter().take(OFFERED).map(|(_, o)| o).collect();
    for due in &mut out {
        due.conversation_id = super::aftercare::last_written(r, due.journey_id)
            .await?
            .map(|(_, conversation)| conversation);
    }
    Ok(out)
}

/// When something last happened to the order or to an approval of it.
fn last_touch(order: &OrderRow, approvals: &[ApprovalRow]) -> OffsetDateTime {
    approvals
        .iter()
        .flat_map(|a| [Some(a.asked_at), a.answered_at])
        .flatten()
        .fold(order.updated_at, OffsetDateTime::max)
}

/// Whether the payment or the approval the stage asks for came while the order stood there.
fn settled_here(order: &OrderRow, here: &StageRow, approvals: &[ApprovalRow]) -> bool {
    let came = order
        .history
        .iter()
        .rev()
        .find(|s| s.to.is_some())
        .map_or(order.created_at, |s| s.at);
    let paid = (here.needs_payment || here.needs_full_payment)
        && order
            .history
            .iter()
            .any(|s| s.amount_minor.is_some() && s.at >= came);
    let approved = here.needs_approval
        && approvals
            .last()
            .and_then(|a| a.answered_at)
            .is_some_and(|at| at >= came);
    paid || approved
}

/// Whether the owner was asked about it since it was `touched` (the module's words above).
async fn asked_about(
    r: &mut dyn TenantRepos,
    order: &OrderRow,
    touched: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    Ok(r.tasks().list(order.journey_id).await?.iter().any(|t| {
        let written = written_at(t);
        written >= touched && (t.status == TaskStatus::Open || written + QUIET_FOR > now)
    }))
}

/// When a task was written: its id is a UUIDv7, which carries the time. A task under another kind
/// of id is taken to be written when it is due.
fn written_at(task: &Task) -> OffsetDateTime {
    task.id
        .as_uuid()
        .get_timestamp()
        .and_then(|t| i64::try_from(t.to_unix().0).ok())
        .and_then(|s| OffsetDateTime::from_unix_timestamp(s).ok())
        .unwrap_or(task.due_at)
}

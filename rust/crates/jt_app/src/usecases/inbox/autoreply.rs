//! The inbox's automatic replies: the server answers a customer's WhatsApp or Instagram direct
//! message itself, through the platform's model (`ports::reply_model`), within what the owner set
//! in Kurallar (the capabilities it answers on, each turned on by the owner; the price range) and
//! what the knowledge cards say.
//!
//! **Channels** ([`AUTO_REPLY_KINDS`]). A WhatsApp number (`whatsapp_cloud`), an Instagram
//! account's direct messages (`instagram_dm`) and a TikTok business account's (`tiktok_dm`, which
//! reads as Instagram does: no number of the conversation, the business's own messages from the
//! TikTok app a person's) and a Telegram bot's private chats (`telegram`: no number either, and
//! Telegram sends a bot no echo of its own messages) are served alike, with two differences: the model is
//! told which channel it writes on ([`system_fixed`], and the order's phone: on Instagram there is
//! no number of the conversation to fall back on), and an Instagram text must fit Instagram's one
//! message (`rules::fits_channel`, in bytes), which the server checks on every automatic text
//! before it is queued (`enqueue`). A customer's Instagram photo is read from the store once the
//! media job kept it, else by the address its signature-verified event names, on Meta's media
//! hosts only (`looking`, `see`).
//!
//! This reverses, for inbox replies only, the rule that Jeeta runs no model of its own (spec
//! 2026-10-22 addendum "Inbox auto-reply"). Everything else stays as it was: an agent's and a
//! person's replies go through `replies` unchanged, and with no model configured or the setting
//! off nothing here runs.
//!
//! **When.** `mark_due` runs right after the inbound consumer committed a customer's message, in a
//! transaction of its own: when the conversation may be served (`eligible`) it upserts the
//! conversation's queue row, due [`AUTOREPLY_SETTLE`] after the last message and never later than
//! [`AUTOREPLY_SETTLE_MAX`] after the first. Shared history, the business app's own messages and
//! other echoes schedule nothing.
//!
//! **A person of the business is there.** After a person of the business wrote in the
//! conversation (a reply in the panel that went out, or an echo from the WhatsApp Business app,
//! the Instagram or TikTok app that `presence`'s rule takes for a person's: never an automation's
//! answer, a late echo of the assistant's own message, a Messenger echo, the assistant's own
//! messages or one a person approved), the automatic replies stay silent in it for the owner's
//! silence (`jt_knowledge::AutoReply::quiet_minutes`, 30 minutes unless set, 0 never): a
//! customer's message in it is due when the silence ends (`quiet_until`), and a run that comes
//! earlier, or whose answer is about to be queued (`settle`), waits for it, uncounted. A
//! hand-back of the conversation to the assistant ends it. Their message that answers the
//! customer turns the conversation `theirs` (the panel; the WhatsApp Business app's echo; a
//! person's Instagram or TikTok echo: `consumer::echo`), so when the silence ends nothing is
//! sent; one the person left unanswered is answered then.
//!
//! The `inbox_auto_reply` job ([`run`]) works each due row in three steps:
//!
//! 1. **Locked.** Every condition again (and a person's silence), then the capability's working
//!    hours (outside them the
//!    owner is asked, `outside_active_hours`) and the day's limits
//!    ([`PER_CONVERSATION_DAILY`], [`PER_WORKSPACE_DAILY`], [`WORKSPACE_DAILY_SPEND_MICRO_USD`],
//!    counted from the runs over the capability's local day: `limit_*`). Then the request is
//!    built (the fixed instructions, the workspace's part, the last [`MAX_HISTORY`] messages) and
//!    the row leased.
//! 2. **No locks.** The model is asked. A rate limit or an outage asks again once after a while;
//!    then, or for a refused request, the owner is asked (the hand-over below).
//! 3. **Locked.** The conversation must be as it was: the same executor generation (a person's
//!    take-over drops the answer), still the agent's, still `ours` (an answer from the phone's
//!    Business App turns it `theirs`), and the same activity revision (a newer message drops the
//!    answer; its own schedule asks again). Then the server's rules ([`jt_inbox::autoreply`]):
//!    a reply names no money amount but those the price cards state and those the business
//!    already gave the customer ([`CARD_PRICES`]), and no link the cards lack; a quote is within
//!    the range, states its amount and no other, and is the journey's first. What passes is
//!    queued through `replies::enqueue_in` as an automatic message (`Purpose::AutoReply`: the
//!    agent's author, the generation the model was asked under, the capability's approval, hours
//!    and daily cap), then sent after the commit.
//!
//! **Hand-over: the agent keeps every conversation.** Whatever the server will not send, and
//! whatever the model hands over, never writes the executor: the conversation stays the agent's
//! and the owner is asked instead (`keep`): an open task on the person's journey with the reason
//! and the model's summary (once per conversation and reason until the task is done, migration
//! `0056_auto_reply_owner_items`) and the owner's notice worded as "needs you". The customer is
//! never told of it: they get the model's own answer, when it wrote one that passes the rules and
//! the check (what it can answer, and that it will confirm the rest and get back to them), and
//! nothing else. A line the rules or the check refused, or none for a reason the customer must
//! hear from (`LINE_EXPECTED`), is asked for once more in the same run (`line_repair`); refused
//! again, the hand-over goes on with nothing to the customer. The model's line goes once per open
//! owner item: once the item's line went out (by its outbox row: queued, sending, sent, unknown),
//! a repeat of the point sends only a text the check lets through without the hand-over fact (a
//! real answer, not the promise again), never asked for again; a held line is superseded by the
//! repeat's, and a refused or failed one counts for nothing. No text ever says the matter was
//! passed on or that a person or the team will
//! write (`rules::passes_on`). The customer's next message is answered as any other. The
//! response-time job hands no served conversation over either (`kept_overdue`). What the agent may
//! say does not change: the rules, the check, the range, the quotes and the discount steps hold
//! as they do; only a person's own take-over (or a lost journey, or a departing member) changes who
//! holds a conversation. A conversation an automatic
//! hand-over gave to a person before (migration `0051_auto_reply_reenter`) comes back to the
//! assistant with the customer's next message (`reenters`).
//!
//! **The order.** With a shop to order from and a quote on the journey, the model may also create
//! the order for the quoted price; the server checks it, asks the workspace's shop and sends the
//! payment link (`orders`, migration `0050_auto_reply_orders`). Without a shop nothing of it is
//! offered and the request is as it was.
//!
//! **What the model knows.** The fixed instructions, the workspace's part, the last
//! [`MAX_HISTORY`] messages and the business's own notes on the customer's journey
//! (`customer_notes`). Each of the business's messages opens with a line saying who of the
//! business sent it, its assistant or a person (`sender_label`), and an item the business sent
//! that the model cannot be shown is told as the business's own, never one to apologise for or to
//! ask the customer for (`business_message`). A story a customer replied to, or one shared in the
//! chat by either side (`[shared story]`), is read in memory for the answer by the address its
//! event names and shown to the model (a story the business shared at the start of the
//! customer's next turn, marked as the business's), or told plainly as a video or no longer
//! there; it is never kept (`StoryPlan`, `story_parts`).
//!
//! **What may be said of money.** A text that is not a quote may state the business's prices
//! exactly as the price cards state them (a list price, a "from" price, a range: [`CARD_PRICES`])
//! and a price the business already gave this customer (`given_prices`: one a person of the
//! business wrote, by `presence`'s rule, a quote that went out, or the owner's notes on the
//! customer; never the assistant's own words, an automation's or the business's other messages,
//! whose amounts are no more than the cards' prices; `rules::check_reply_known`); the price of
//! this customer's own request is a quote ([`OWN_PRICE`]). The fixed instructions and the second check's facts say the same
//! (`reply_facts`); the server's rules let through only those amounts, the check reads the rest.
//! The payment method may be named once the business named it.
//!
//! **Repairs, and a last attempt before the owner.** A reply the rules refuse, whose repair could
//! not be had, goes out as its own sentences the rules let through when the customer asked
//! nothing about price (`safe_reply`). A text the second check refuses is asked for once more,
//! told the check's objection and what to do about its kind (its `verdict` names one of
//! [`CheckCategory`]: `check_repair`). A reply or a quote still refused (by the check, or by the
//! rules after their repairs) is asked for a last time (`last_attempt_note`): told every refusal
//! of the run, and allowed only a `reply` with no amount at all that acknowledges the customer
//! and asks only the standard's next question or answers what the cards state, checked with no
//! price allowed, or a `hand_over` for a request outside the standard. Each repair and the last
//! attempt are asked only while it and its check fit within the day's limits (two calls, the
//! check counted as any) and the run's own time (the row's lease less one answer and its check,
//! `run_time`), whatever is left of the job's tick. Refused again, the customer gets the safe
//! line ([`SAFE_LINE`]) and the owner is asked. A hand-back never runs again a
//! customer message that already asked the owner, or that the business answered.
//!
//! **What is kept.** One run row per model call (codes and numbers, the model's cost in
//! millionths of a dollar): a refused answer the model was asked to repair is `skipped`
//! (`repaired`), a repair with no tool call `skipped` (`repair_unusable`), and the answer that
//! went on carries what became of the conversation. Ledger entries `inbox.autoreply.{replied,
//! quoted, ordered, refused, handed_over, needs_owner, skipped, failed}` hold codes and numbers
//! only; a refused reply's entry names the kinds of what was refused (`refused`: `number`,
//! `amount`, `currency`, `number_word`, `term`, `link`), never the words. A `needs_owner` entry
//! says what the customer got (`customer_line`) and, for a run's hand-over, how many of their
//! images the model was shown and could not see (`images`). No log line or ledger
//! payload holds a customer's text, the model's answer, a quote's basis, a hand-over's summary,
//! the check's objection or an order's details. The owner learns why the owner was asked from the
//! consult note on the customer's journey (`consult_note`): the model's summary, and for each
//! draft of the run the rules or the check refused, what it tried and the check's objection on
//! one line. A note is erased with the person.

use std::sync::Arc;

use jt_capability::Capability;
use jt_inbox::autoreply::{self as rules, Limits, Range, Today};
use jt_inbox::*;
use jt_knowledge::{AUTO_REPLY_KINDS, AutoReply, KnowledgeSettings, REPLY_STANDARD};
use jt_ledger::Actor;
use jt_tenancy::{Permission, WorkspaceId, WorkspaceStatus};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use std::collections::HashMap;

use super::consumer::{
    AUDIO_MARKER, CONTACT_MARKER, DELETED_MARKER, DOCUMENT_MARKER, FORM_REPLY_MARKER, IMAGE_MARKER,
    LINK_MARKER, LOCATION_MARKER, ORDER_MARKER, REACTION_MARKER, REEL_MARKER, SHARED_POST_MARKER,
    SHARED_STORY_MARKER, STICKER_MARKER, STORY_MENTION_MARKER, STORY_REPLY_MARKER,
    UNSUPPORTED_MARKER, VIDEO_MARKER, written_text,
};
use super::{record, replies};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::compliance::QuoteRow;
use crate::ports::message_media::{MediaDirection, MediaKind, MediaState, MessageMediaRow};
use crate::ports::notices::NoticeKind;
use crate::ports::reply_model::*;
use crate::usecases::Deps;
use crate::usecases::connector::{adapter_public, open_credential};
use crate::usecases::jobs::JobReport;
use crate::usecases::knowledge::read::Live;

mod orders;

mod bargaining;
mod due;
mod facts;
mod history;
mod judge;
mod keep;
mod prepare;
mod prompt;
mod repair;
mod seen;
mod settle;
mod turn;

use bargaining::*;
pub(crate) use due::*;
use facts::*;
pub(crate) use history::*;
pub use judge::*;
pub(crate) use keep::*;
pub(crate) use orders::shop_in;
pub(crate) use prepare::*;
pub use prompt::*;
pub use repair::*;
pub(crate) use seen::*;
pub(crate) use settle::*;
pub use turn::*;

/// The component the automatic replies act as.
pub const COMPONENT: &str = "inbox_autoreply";

/// The longest summary kept in a hand-over's note, in characters.
const MAX_SUMMARY_CHARS: usize = 2_000;

/// The day's limits ([`rules::limit_reached`]).
const LIMITS: Limits = Limits {
    per_conversation: PER_CONVERSATION_DAILY,
    per_workspace: PER_WORKSPACE_DAILY,
    spend_micro_usd: WORKSPACE_DAILY_SPEND_MICRO_USD,
};

/// The context the automatic replies act in: the system, with `inbox.work`.
pub fn system_ctx(ws: WorkspaceId, now: OffsetDateTime) -> Ctx {
    Ctx {
        workspace_id: ws,
        actor: Actor::System {
            component: COMPONENT.into(),
        },
        permissions: [Permission::InboxWork].into_iter().collect(),
        role_key: None,
        now,
        agent_connection_id: None,
    }
}

/// What one due conversation came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worked {
    /// A reply or a quote was queued.
    Answered,
    /// A hand-over: the agent keeps the conversation and the owner was asked (an open task,
    /// `keep`).
    HandedOver,
    /// Nothing to do (no longer due, changed meanwhile, not served any more).
    Skipped,
    /// The model failed and is asked again later.
    Retrying,
}

/// The workspace the last run of the job served last: the next one starts after it, so a busy
/// workspace never keeps the others waiting.
static LAST_SERVED: std::sync::Mutex<Option<WorkspaceId>> = std::sync::Mutex::new(None);
/// When the sweep for unscheduled customer messages ([`reconcile`]) last ran in this process.
static LAST_SWEEP: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// `workspaces` (in id order) starting after `last`, wrapping round.
fn rotated(mut workspaces: Vec<WorkspaceId>, last: Option<WorkspaceId>) -> Vec<WorkspaceId> {
    if let Some(last) = last {
        let at = workspaces.partition_point(|w| *w <= last);
        workspaces.rotate_left(at);
    }
    workspaces
}

/// The `inbox_auto_reply` job's body: first, at most every [`RECONCILE_EVERY`], the sweep for
/// customer messages left without a schedule and for interrupted orders ([`reconcile`]); then the takeable queue rows of
/// every workspace holding one, starting after the workspace served last, at most
/// [`AUTOREPLY_BATCH`] rows and [`AUTOREPLY_WORKSPACE_SHARE`] per workspace and
/// [`AUTOREPLY_TICK_BUDGET`] in all. `touched` counts the rows worked, `changed` those answered or
/// handed over, `skipped` those left alone, `failed` those that failed (logged with a code) or
/// wait for another try.
pub async fn run(deps: &Deps, now: OffsetDateTime) -> JobReport {
    let mut report = JobReport::default();
    let Some(model) = deps.connectors.reply_model() else {
        return report;
    };
    let sweep = {
        let mut last = LAST_SWEEP
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = last.is_none_or(|at| at.elapsed() >= RECONCILE_EVERY);
        if due {
            *last = Some(std::time::Instant::now());
        }
        due
    };
    let started = tokio::time::Instant::now();
    if sweep {
        // Inside the tick's budget.
        reconcile(deps, now, std::time::Instant::now() + AUTOREPLY_TICK_BUDGET).await;
    }
    let workspaces = async {
        let mut platform = deps.uow.platform().await?;
        platform.workspaces_with_due_auto_replies(now).await
    };
    let workspaces = match workspaces.await {
        Ok(found) => found,
        Err(e) => {
            report.failed += 1;
            warn(None, e.code.as_str());
            return report;
        }
    };
    let last = *LAST_SERVED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for ws in rotated(workspaces, last) {
        if started.elapsed() >= AUTOREPLY_TICK_BUDGET {
            break;
        }
        *LAST_SERVED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ws);
        let due = async {
            let mut r = deps.uow.tenant(ws).await?;
            r.auto_reply().queue_takeable(now, AUTOREPLY_BATCH).await
        };
        let due = match due.await {
            Ok(due) => due,
            Err(e) => {
                report.failed += 1;
                warn(Some(ws), e.code.as_str());
                continue;
            }
        };
        let share = tokio::time::Instant::now();
        for id in due {
            if started.elapsed() >= AUTOREPLY_TICK_BUDGET
                || share.elapsed() >= AUTOREPLY_WORKSPACE_SHARE
            {
                break;
            }
            report.touched += 1;
            // Each conversation at its own time: the lease runs from when it is taken.
            let at = deps.clock.now().max(now);
            // The images stop a little before the tick's budget, so the call still fits.
            let deadline = started + AUTOREPLY_TICK_BUDGET - IMAGE_MIN_LEFT;
            match work(deps, &model, ws, id, at, deadline).await {
                Ok(Worked::Answered | Worked::HandedOver) => report.changed += 1,
                Ok(Worked::Skipped) => report.skipped += 1,
                Ok(Worked::Retrying) => report.failed += 1,
                Err(e) => {
                    report.failed += 1;
                    warn(Some(ws), e.code.as_str());
                }
            }
        }
    }
    report
}

/// The sweep for customer messages left without a schedule (a crash or an error between the
/// consumer's commit and `mark_due_after`): in every workspace whose automatic replies are on, one
/// bounded query finds the served conversations `ours` and the agent's whose latest customer
/// message came after its number was turned on, at most [`RECONCILE_MAX_AGE`] ago (older than
/// [`RECONCILE_GRACE`], the consumer's own schedule first) and after their row's `handled_at`,
/// with nothing due; each is scheduled now (`mark_due` checks it again). It stops at `deadline`.
/// Errors are logged with a code.
pub async fn reconcile(deps: &Deps, now: OffsetDateTime, deadline: std::time::Instant) {
    if deps.connectors.reply_model().is_none() {
        return;
    }
    let workspaces = async {
        let mut platform = deps.uow.platform().await?;
        platform.workspaces_with_auto_reply().await
    };
    let workspaces = match workspaces.await {
        Ok(found) => found,
        Err(e) => return warn(None, e.code.as_str()),
    };
    for ws in workspaces {
        if std::time::Instant::now() >= deadline {
            return;
        }
        let found = async {
            let mut r = deps.uow.tenant(ws).await?;
            let Some(auto) = r.knowledge().settings().await?.and_then(|s| s.auto_reply) else {
                return Ok(Vec::new());
            };
            let capabilities: Vec<(jt_capability::CapabilityId, OffsetDateTime)> = auto
                .capability_ids
                .iter()
                .filter_map(|id| {
                    auto.enabled_at
                        .get(id)
                        .map(|at| (jt_capability::CapabilityId(*id), *at))
                })
                .collect();
            if capabilities.is_empty() {
                return Ok(Vec::new());
            }
            r.auto_reply()
                .queue_unscheduled(
                    &capabilities,
                    now - RECONCILE_MAX_AGE,
                    now - RECONCILE_GRACE,
                    RECONCILE_BATCH,
                )
                .await
        }
        .await;
        match found {
            Ok(ids) => {
                for id in ids {
                    if std::time::Instant::now() >= deadline {
                        return;
                    }
                    mark_due_after(deps, ws, id, now).await;
                }
            }
            Err(e) => warn(Some(ws), e.code.as_str()),
        }
        // An order left asking the shop (a crash in between) asks the owner.
        if deps.connectors.shop().is_some() {
            orders::interrupted(deps, ws, now).await;
        }
    }
}

fn warn(ws: Option<WorkspaceId>, code: &str) {
    match ws {
        Some(ws) => {
            tracing::warn!(job = "inbox_auto_reply", workspace_id = %ws, code, "an automatic reply failed")
        }
        None => tracing::warn!(job = "inbox_auto_reply", code, "an automatic reply failed"),
    }
}

#[cfg(test)]
mod tests;

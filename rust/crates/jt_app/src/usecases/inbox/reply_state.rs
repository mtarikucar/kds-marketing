//! Whether a conversation takes an answer now, said before anybody writes one.
//!
//! A messaging platform closes a conversation some time after the customer's last message
//! ([`jt_inbox::reply_window`]), and a connection can go down. A send meets those rules at the
//! fence (`replies`); this module reads the same rules beforehand, so a person sees a closed
//! conversation before typing and an agent before composing, with what still works ([`ReplyWay`]).
//!
//! `of` runs the reply's own fences and names the ways: one conversation at a time.
//! `at_a_glance` is for lists: the caller's hold, the platform's limits, the connection and the
//! window, without reading the person or their history, and without ways.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use jt_capability::{Capability, CapabilityId, EffectiveStatus, effective_status};
use jt_inbox::{
    Channel, Conversation, ConversationId, Executor, IdentityChannel, JourneyStatus, SendIntent,
    conversation_channel, reply_window, reply_window_open,
};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;

use super::context::all_conversations;
use super::{autoreply, public, replies, templates, tiktok};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::{TenantRepos, inbox::OutboxRow};
use crate::usecases::Deps;
use crate::usecases::bridges::kernel;
use crate::usecases::devices::{PHONE_KIND, agent::online};

/// The refusals that close the channel, not the person: another way to them may still work.
const CHANNEL_CLOSED: [&str; 5] = [
    "reply_window_closed",
    "tiktok_message_limit",
    "tiktok_no_customer_message",
    "capability_down",
    "reply_recipient_unavailable",
];

/// Whether an answer can go now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReplyState {
    pub open: bool,
    /// The reason a reply would be refused with now; absent when it would go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// When the channel's window closes, or closed; absent where time closes nothing.
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<OffsetDateTime>,
    /// What still reaches the customer while the channel is closed, the best first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ways: Vec<ReplyWay>,
}

/// Another way to a customer whose conversation takes no answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "way", rename_all = "snake_case")]
pub enum ReplyWay {
    /// The workspace's own phone sends it through its WhatsApp app (`devices.chat_send`).
    Phone {
        tool: &'static str,
        app: &'static str,
        to: String,
        phone: CapabilityId,
    },
    /// An approved WhatsApp template in this very conversation, for each category one may go as.
    Template {
        tool: &'static str,
        list_tool: &'static str,
        categories: Vec<TemplateWay>,
    },
    /// Another conversation of the same person that takes an answer now.
    Conversation {
        conversation_id: ConversationId,
        channel: Channel,
    },
}

/// Whether a template of `category` goes to the customer now, and the `intent` to send it with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TemplateWay {
    pub category: &'static str,
    pub intent: SendIntent,
    pub open: bool,
    /// The reason it would be refused with now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The capabilities already read for a list, each once.
#[derive(Default)]
pub(crate) struct Capabilities(HashMap<CapabilityId, Option<Capability>>);

impl Capabilities {
    async fn get(
        &mut self,
        r: &mut dyn TenantRepos,
        id: CapabilityId,
    ) -> Result<Option<&Capability>, AppError> {
        Ok(match self.0.entry(id) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(r.capabilities().find(id).await?),
        }
        .as_ref())
    }
}

/// `c`'s state as a list shows it; `None` for a public conversation.
pub(crate) async fn at_a_glance(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    capabilities: &mut Capabilities,
    c: &Conversation,
) -> Result<Option<ReplyState>, AppError> {
    let Some(channel) = private_channel(c) else {
        return Ok(None);
    };
    let live = capabilities
        .get(r, c.capability_id)
        .await?
        .is_some_and(|cap| {
            effective_status(cap, ctx.now) == EffectiveStatus::Verified && cap.has_sealed_config
        });
    let limited = if c.kind_key == tiktok::KIND {
        refusal(tiktok::window(r, c, ctx.now, None, 1).await)?
    } else {
        None
    };
    let held = matches!(ctx.actor, Actor::Agent { .. }) && c.executor != Executor::Agent;
    // The order the fence refuses in.
    let reason = if limited.is_some() {
        limited
    } else if held {
        Some("human_holds_conversation".to_owned())
    } else if !live {
        Some("capability_down".to_owned())
    } else if !reply_window_open(channel, c.last_inbound_at, ctx.now) {
        Some("reply_window_closed".to_owned())
    } else {
        None
    };
    Ok(Some(state(c, channel, reason)))
}

/// `c`'s state by the fences a reply passes, with the ways that remain when the channel is
/// closed; `None` for a public conversation.
pub(crate) async fn of(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
) -> Result<Option<ReplyState>, AppError> {
    let Some(channel) = private_channel(c) else {
        return Ok(None);
    };
    let mut state = state(c, channel, reason(deps, r, ctx, c).await?);
    if state
        .reason
        .as_deref()
        .is_some_and(|reason| CHANNEL_CLOSED.contains(&reason))
        && may_be_written_to(r, ctx, c).await?
    {
        let templates = if state.reason.as_deref() == Some("reply_window_closed") {
            template_way(deps, r, ctx, c).await?
        } else {
            None
        };
        state.ways = ways(r, ctx, c, templates).await?;
    }
    Ok(Some(state))
}

/// How a WhatsApp template may go in `c` now, by the fences it passes: as a reply, or, where only
/// a consent carries it, as a commercial message. `None` where none may, and off WhatsApp.
async fn template_way(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
) -> Result<Option<ReplyWay>, AppError> {
    if c.kind_key != templates::KIND {
        return Ok(None);
    }
    let Some(cap) = r.capabilities().find(c.capability_id).await? else {
        return Ok(None);
    };
    let mut categories = Vec::new();
    for category in ["utility", "marketing"] {
        let mut intent = SendIntent::Reply;
        let mut reason =
            refusal(replies::check_as(deps, r, ctx, c, &cap, intent, Some(category)).await)?;
        if reason.as_deref() == Some("template_needs_consent") {
            intent = SendIntent::Commercial;
            reason =
                refusal(replies::check_as(deps, r, ctx, c, &cap, intent, Some(category)).await)?;
        }
        categories.push(TemplateWay {
            category,
            intent,
            open: reason.is_none(),
            reason,
        });
    }
    Ok(categories
        .iter()
        .any(|way| way.open)
        .then_some(ReplyWay::Template {
            tool: "jeeta_inbox_reply",
            list_tool: "jeeta_inbox_whatsapp_templates_list",
            categories,
        }))
}

/// The reason a reply in `c` would be refused with now, by the fences it passes; `None` when it
/// would go, and for a public conversation.
pub(crate) async fn reason(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
) -> Result<Option<String>, AppError> {
    if private_channel(c).is_none() {
        return Ok(None);
    }
    match r.capabilities().find(c.capability_id).await? {
        Some(cap) => refusal(replies::check_reply(deps, r, ctx, c, &cap).await),
        None => Ok(Some("capability_down".to_owned())),
    }
}

/// The reason the approval of held reply `row` would be refused with now, before anybody presses
/// it: the conversation moved on, its item takes no answer any more, or its channel is closed.
pub(crate) async fn held_reason(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    row: &OutboxRow,
) -> Result<Option<String>, AppError> {
    let Some(c) = r.conversations().get(row.conversation_id).await? else {
        return Ok(None);
    };
    if let Err(stale) = autoreply::still_current(r, &c, row).await? {
        return Ok(Some(stale.to_owned()));
    }
    if private_channel(&c).is_some() {
        return reason(deps, r, ctx, &c).await;
    }
    match r.capabilities().find(c.capability_id).await? {
        Some(cap) => match refusal(replies::check_held(deps, r, ctx, &c, &cap, row).await)? {
            Some(reason) => Ok(Some(reason)),
            None => refusal(public::held_fence(deps, ctx, r, &c, &cap, row).await),
        },
        None => Ok(Some("capability_down".to_owned())),
    }
}

/// Whether the caller may write to `c`'s customer on any channel. TikTok's limits are refused
/// before the person is looked at, so a closed channel alone does not say so.
async fn may_be_written_to(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
) -> Result<bool, AppError> {
    if matches!(ctx.actor, Actor::Agent { .. }) && c.executor != Executor::Agent {
        return Ok(false);
    }
    let gone = r
        .people()
        .get(c.person_id)
        .await?
        .is_none_or(|p| p.erased_at.is_some() || p.merged_into.is_some());
    let lost = super::active_or_latest_journey(r, c.person_id)
        .await?
        .is_some_and(|j| j.status == JourneyStatus::Lost);
    Ok(!gone && !lost)
}

fn private_channel(c: &Conversation) -> Option<Channel> {
    conversation_channel(&c.kind_key).filter(|channel| !channel.is_public())
}

fn state(c: &Conversation, channel: Channel, reason: Option<String>) -> ReplyState {
    ReplyState {
        open: reason.is_none(),
        reason,
        until: c
            .last_inbound_at
            .zip(reply_window(channel))
            .map(|(at, window)| at + window),
        ways: Vec::new(),
    }
}

/// The reason a fence refused with, `None` when it let the reply through; an error that is no
/// refusal is passed on.
fn refusal(outcome: Result<(), AppError>) -> Result<Option<String>, AppError> {
    match outcome {
        Ok(()) => Ok(None),
        Err(e) => match e.details.get("reason").and_then(Value::as_str) {
            Some(reason) => Ok(Some(reason.to_owned())),
            None => Err(e),
        },
    }
}

/// The other conversations of `c`'s person that take an answer now, latest first and one a
/// channel; before them the workspace's phone when the caller may use it, one is online and the
/// person's number is known, and then `templates`, which cost a fee each.
async fn ways(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    c: &Conversation,
    templates: Option<ReplyWay>,
) -> Result<Vec<ReplyWay>, AppError> {
    let mut out = Vec::new();
    if ctx.permissions.contains(&Permission::DevicesWork) {
        let number = r
            .identities()
            .list(c.person_id)
            .await?
            .into_iter()
            .find(|i| i.active && i.channel == IdentityChannel::Phone);
        if let Some(number) = number
            && let Some(phone) = kernel::of_kind(r, PHONE_KIND)
                .await?
                .into_iter()
                .find(|p| online(p, ctx.now))
        {
            out.push(ReplyWay::Phone {
                tool: "jeeta_devices_chat_send",
                app: "whatsapp",
                to: number.value_normalized,
                phone: phone.id,
            });
        }
    }
    out.extend(templates);
    let mut others = all_conversations(r).await?;
    others.retain(|o| o.person_id == c.person_id && o.id != c.id);
    others.sort_by_key(|o| std::cmp::Reverse((o.last_inbound_at, o.id)));
    let mut capabilities = Capabilities::default();
    let mut seen = Vec::new();
    for other in others {
        let Some(channel) = private_channel(&other).filter(|ch| !seen.contains(ch)) else {
            continue;
        };
        if at_a_glance(r, ctx, &mut capabilities, &other)
            .await?
            .is_some_and(|state| state.open)
        {
            seen.push(channel);
            out.push(ReplyWay::Conversation {
                conversation_id: other.id,
                channel,
            });
        }
    }
    Ok(out)
}

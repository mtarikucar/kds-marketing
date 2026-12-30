//! Pure send-fence decisions, evaluated again immediately before provider I/O.

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::{Channel, ConvState, JourneyStatus};

/// How far a provider's clock may run ahead of ours for its message to count as already here.
const CLOCK_SKEW: Duration = Duration::minutes(5);

/// How long after the customer's last message `channel` takes a plain answer: a day on Meta's
/// messaging channels (their customer-service window), and as our own rule on SMS and web chat.
/// `None` where time alone closes nothing: email, Telegram (a bot writes to whoever wrote to it),
/// TikTok (its own limits count messages, `inbox::tiktok::window`) and public comments (each
/// item's own rules, [`crate::public`]).
pub const fn reply_window(channel: Channel) -> Option<Duration> {
    match channel {
        Channel::WhatsApp
        | Channel::InstagramDm
        | Channel::Messenger
        | Channel::Sms
        | Channel::Webchat
        | Channel::Phone => Some(Duration::hours(24)),
        Channel::Email
        | Channel::Telegram
        | Channel::TiktokDm
        | Channel::InstagramComment
        | Channel::FacebookComment => None,
    }
}

/// Whether `channel` takes a plain answer at `now` to a customer who last wrote at `last_inbound`:
/// within its [`reply_window`], both ends included. Someone who never wrote is not answered on
/// any private channel; a public one is judged item by item, so it is always open here.
pub fn reply_window_open(
    channel: Channel,
    last_inbound: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> bool {
    channel.is_public()
        || last_inbound.is_some_and(|at| {
            at <= now + CLOCK_SKEW && reply_window(channel).is_none_or(|window| now - at <= window)
        })
}

/// Sending purpose shared by the domain fence and application inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendIntent {
    /// Response in an inbound conversation; the application enforces its reply window.
    Reply,
    /// Commercial contact requiring permission and no suppression.
    Commercial,
}

/// Fresh application snapshot for one queued send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FenceCtx {
    /// Open journey status, or the latest terminal status when none is open.
    /// None means the person has no journey; callers must not hide a latest Lost here.
    pub journey_status: Option<JourneyStatus>,
    /// Whether the person's data was erased.
    pub person_erased: bool,
    /// Whether the person is a merged alias.
    pub person_merged: bool,
    /// Current conversation state. State alone does not prevent an explicit reply.
    pub conversation_state: ConvState,
    /// Generation captured when the send was queued.
    pub expected_generation: u32,
    /// Generation from the current conversation.
    pub current_generation: u32,
    /// Whether the agent currently holds execution.
    pub executor_is_agent: bool,
    /// Whether the capability is currently live.
    pub capability_live: bool,
    /// Whether commercial contact is suppressed on the contact channel.
    pub suppressed: bool,
    /// Whether the latest effective decision permits commercial contact.
    pub consent_ok: bool,
    /// Purpose persisted with the outbound message.
    pub intent: SendIntent,
}

/// Stable refusal reasons for a send that must not reach the provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum FenceRefusal {
    /// The person's latest journey is lost.
    #[error("journey_lost")]
    JourneyLost,
    /// Personal data has been erased.
    #[error("person_erased")]
    PersonErased,
    /// The person was merged into a different record.
    #[error("person_merged")]
    PersonMerged,
    /// A handover invalidated the queued generation.
    #[error("executor_changed")]
    ExecutorChanged,
    /// An agent attempted to send while a human holds the conversation.
    #[error("human_holds_conversation")]
    HumanHoldsConversation,
    /// The capability is no longer live.
    #[error("capability_down")]
    CapabilityDown,
    /// Commercial contact has no effective permission.
    #[error("IZIN_YOK")]
    IzinYok,
    /// Commercial contact is suppressed (same public refusal code as missing permission).
    #[error("IZIN_YOK")]
    Suppressed,
}

/// Check the domain send fence. Human sends ignore holder identity, but obey all other fences.
/// The application supplies fresh consent/suppression and enforces the Reply time window.
pub fn may_send(ctx: &FenceCtx, by_agent: bool) -> Result<(), FenceRefusal> {
    if ctx.journey_status == Some(JourneyStatus::Lost) {
        return Err(FenceRefusal::JourneyLost);
    }
    if ctx.person_erased {
        return Err(FenceRefusal::PersonErased);
    }
    if ctx.person_merged {
        return Err(FenceRefusal::PersonMerged);
    }
    if ctx.expected_generation != ctx.current_generation {
        return Err(FenceRefusal::ExecutorChanged);
    }
    if by_agent && !ctx.executor_is_agent {
        return Err(FenceRefusal::HumanHoldsConversation);
    }
    if !ctx.capability_live {
        return Err(FenceRefusal::CapabilityDown);
    }
    if ctx.intent == SendIntent::Commercial {
        if ctx.suppressed {
            return Err(FenceRefusal::Suppressed);
        }
        if !ctx.consent_ok {
            return Err(FenceRefusal::IzinYok);
        }
    }
    Ok(())
}

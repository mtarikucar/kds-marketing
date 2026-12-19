//! The workspace's outreach policy (spec §6.1, the `outreach` part of the leads policy): stored
//! as JSON and read key by key, so a missing key reads as its default. The defaults: the
//! business-recipient basis on every messaging channel (owner, 2026-12-15: the "until the lawyer
//! answers" lock removed entirely), approval off (owner rule 3), İYS lookup on, click tracking
//! off (D20). The basis reaches a business only when its country is known and has a rule
//! ([`crate::country`], owner 2026-12-19: unknown country, closed).

use jt_inbox::Channel;
use jt_tenancy::UserId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{Frequency, WarmupPolicy, line};

/// The channels the business-recipient basis may ever cover: every messaging channel (owner
/// decision 2026-11-10, spec 2026-11-10-prospects-pool-redesign-design.md; email only before).
/// All of them are open by default; a workspace's owner may narrow them. A voice call and web
/// chat are not contacts a workspace starts on this basis.
pub const B2B_BASIS_CHANNELS: &[Channel] = &[
    Channel::Email,
    Channel::Sms,
    Channel::WhatsApp,
    Channel::InstagramDm,
    Channel::Messenger,
];

/// The longest sender company name, in characters.
pub const MAX_SENDER_COMPANY_CHARS: usize = 200;
/// The longest sender address, in characters.
pub const MAX_SENDER_ADDRESS_CHARS: usize = 300;

/// A human owner's note that the workspace's counsel confirmed the business-recipient basis (or
/// turning the İYS lookup off). Kept as a record only: since 2026-12-15 nothing waits for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegalAck {
    pub counsel_confirmed: bool,
    pub note: String,
    /// The owner who recorded it.
    pub by: UserId,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The outreach part of the leads policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutreachPolicy {
    /// Every campaign launch waits for a human's approval of its revision.
    pub requires_approval: bool,
    /// The channels on which a `business` recipient without consent may get outreach. Every
    /// channel of [`B2B_BASIS_CHANNELS`] by default; read through [`OutreachPolicy::b2b_channels`].
    pub b2b_basis: Vec<Channel>,
    /// Look a business address up in İYS before its first business-basis send.
    pub require_iys_lookup: bool,
    pub legal_ack: Option<LegalAck>,
    pub sender_company: String,
    pub sender_address: String,
    pub privacy_notice_url: String,
    pub warmup: WarmupPolicy,
    pub frequency: Frequency,
    /// Whether a new campaign tracks clicks unless it says otherwise.
    pub click_tracking_default: bool,
}

impl Default for OutreachPolicy {
    fn default() -> Self {
        OutreachPolicy {
            requires_approval: false,
            b2b_basis: B2B_BASIS_CHANNELS.to_vec(),
            require_iys_lookup: true,
            legal_ack: None,
            sender_company: String::new(),
            sender_address: String::new(),
            privacy_notice_url: String::new(),
            warmup: WarmupPolicy::default(),
            frequency: Frequency::default(),
            click_tracking_default: false,
        }
    }
}

impl OutreachPolicy {
    /// The channels the business-recipient basis covers now: those of `b2b_basis` that are in
    /// [`B2B_BASIS_CHANNELS`]. A stored policy naming another channel never widens it.
    pub fn b2b_channels(&self) -> Vec<Channel> {
        let mut out: Vec<Channel> = Vec::new();
        for c in &self.b2b_basis {
            if B2B_BASIS_CHANNELS.contains(c) && !out.contains(c) {
                out.push(*c);
            }
        }
        out
    }

    /// Whether the footer's sender identity is configured (F10): a company and an address on
    /// one line each, and the privacy notice as an `http(s)` link.
    pub fn sender_identity_complete(&self) -> bool {
        let privacy = self.privacy_notice_url.trim();
        line(&self.sender_company, 1, MAX_SENDER_COMPANY_CHARS).is_ok()
            && line(&self.sender_address, 1, MAX_SENDER_ADDRESS_CHARS).is_ok()
            && !privacy.chars().any(char::is_control)
            && url::Url::parse(privacy).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https")
                    && u.host_str().is_some_and(|h| !h.is_empty())
            })
    }
}

//! The providers the system connects to, and the capability kinds each one serves.

use serde::{Deserialize, Serialize};

/// A provider with an adapter inside the system (spec §13 M1: Meta, NetGSM, X; then mail,
/// TikTok and LinkedIn; then Google, for its ad accounts, design
/// 2026-11-11-reklam-platformlari-design).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    /// Facebook Pages, Instagram, Messenger, WhatsApp Cloud, Meta Ads and lead-gen forms.
    Meta,
    /// SMS, the Netsantral PBX and İYS consent records.
    Netgsm,
    /// Posts on X.
    X,
    /// SMTP and IMAP mailbox.
    Mail,
    /// Posts on a TikTok account (Login Kit and the Content Posting API), a TikTok ad account
    /// (the API for Business) and a business account's direct messages (the Business Messaging
    /// API).
    Tiktok,
    /// Posts on a LinkedIn member's own feed and on the organization pages they administer.
    Linkedin,
    /// Ad campaigns in a Google Ads account.
    Google,
    /// A workspace's own shop over MCP (streamable HTTP with a bearer token, a host the workspace
    /// names): the order drafts of the inbox's automatic replies.
    Mcp,
    /// A workspace's own Telegram bot (the Bot API, `api.telegram.org`), connected by its token.
    Telegram,
    /// A workspace's Verimor cloud PBX (Bulut Santral, `api.bulutsantralim.com`), connected by its
    /// API key and one of its numbers.
    Verimor,
}

const ALL: &[Provider] = &[
    Provider::Meta,
    Provider::Netgsm,
    Provider::X,
    Provider::Mail,
    Provider::Tiktok,
    Provider::Linkedin,
    Provider::Google,
    Provider::Mcp,
    Provider::Telegram,
    Provider::Verimor,
];

/// The capability kinds Meta serves.
const META_KINDS: &[&str] = &[
    "instagram",
    "facebook_page",
    "whatsapp_cloud",
    "instagram_dm",
    "messenger",
    "meta_ads",
    "review_facebook",
];

/// The capability kinds NetGSM serves.
const NETGSM_KINDS: &[&str] = &["sms_line", "netgsm_pbx", "netsipp_pbx"];

/// NetGSM's cloud PBXs: Netsantral, and Netsipp, which it sells to new customers. Both tell of
/// their calls at the same address, in the same words.
pub const NETGSM_PBX_KINDS: &[&str] = &["netgsm_pbx", "netsipp_pbx"];

/// The kinds of a phone exchange a person's calls go through: what is true of one PBX (its call
/// policy, its call records, its events) is true of each.
pub const PBX_KINDS: &[&str] = &["netgsm_pbx", "netsipp_pbx", "verimor_pbx"];

/// What a PBX tells of a call, as its call events name it (`scenario`): it rings in or out, it is
/// answered, it ends, and its record.
pub const CALL_SCENARIOS: &[&str] = &["inbound_call", "outbound_call", "answer", "hangup", "cdr"];

/// The capability kinds X serves.
const X_KINDS: &[&str] = &["x", "x_ads"];

/// The capability kinds TikTok serves: an account that posts, an ad account, and a business
/// account's direct messages (TikTok's Business Messaging API).
const TIKTOK_KINDS: &[&str] = &["tiktok", "tiktok_ads", "tiktok_dm"];

/// The capability kinds LinkedIn serves: a member's own feed, an organization page, and an ad
/// account.
const LINKEDIN_KINDS: &[&str] = &["linkedin_member", "linkedin_page", "linkedin_ads"];

/// The connector kinds of the closed list ([`jt_capability::KINDS`] whose reach is
/// [`jt_capability::Reach::Connector`]) that no provider serves yet. Every connector kind is
/// either served by exactly one [`Provider`] or listed here, so a new connector kind cannot be
/// forgotten: the crate's tests fail until it is placed.
pub const UNSUPPORTED_CONNECTOR_KINDS: &[&str] = &[
    "pinterest",
    "youtube",
    "google_business",
    "webchat",
    "discord",
    "reddit",
    "review_google",
    "google_calendar",
    "outlook_calendar",
];

impl Provider {
    /// The stable key, e.g. `"netgsm"`; also the egress scope name of its adapter.
    pub fn key(&self) -> &'static str {
        match self {
            Provider::Meta => "meta",
            Provider::Netgsm => "netgsm",
            Provider::X => "x",
            Provider::Mail => "mail",
            Provider::Tiktok => "tiktok",
            Provider::Linkedin => "linkedin",
            Provider::Google => "google",
            Provider::Mcp => "mcp",
            Provider::Telegram => "telegram",
            Provider::Verimor => "verimor",
        }
    }

    /// The provider with this key (exact, case-sensitive), if any.
    pub fn parse(key: &str) -> Option<Provider> {
        ALL.iter().copied().find(|p| p.key() == key)
    }

    /// Every provider, in a stable order.
    pub fn all() -> &'static [Provider] {
        ALL
    }

    /// The capability kinds this provider serves, by [`jt_capability::CapabilityKind::key`].
    pub fn kinds(&self) -> &'static [&'static str] {
        match self {
            Provider::Meta => META_KINDS,
            Provider::Netgsm => NETGSM_KINDS,
            Provider::X => X_KINDS,
            Provider::Mail => &["mailbox"],
            Provider::Tiktok => TIKTOK_KINDS,
            Provider::Linkedin => LINKEDIN_KINDS,
            Provider::Google => &["google_ads"],
            Provider::Mcp => &["shop_mcp", "tool_mcp"],
            Provider::Telegram => &["telegram"],
            Provider::Verimor => &["verimor_pbx"],
        }
    }
}

/// The provider that serves the capability kind `kind_key` (exact, case-sensitive); `None` for a
/// kind no provider serves (one of [`UNSUPPORTED_CONNECTOR_KINDS`], a device, agent or
/// third-party kind) and for a key off the closed list.
pub fn provider_for_kind(kind_key: &str) -> Option<Provider> {
    ALL.iter().copied().find(|p| p.kinds().contains(&kind_key))
}

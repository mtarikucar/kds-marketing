//! Contact channels and normalisation of identity keys.

use jt_tenancy::WorkspaceId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{IdentityId, PersonId, epoch};

/// The channel through which a person contacts the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    /// WhatsApp messages, matched by phone number.
    WhatsApp,
    /// Instagram direct messages, matched within the provider account.
    InstagramDm,
    /// Messenger messages, matched within the provider account.
    Messenger,
    /// TikTok direct messages to a business account (TikTok's Business Messaging API), matched
    /// within the provider account.
    TiktokDm,
    /// Telegram messages to the workspace's own bot (Telegram's Bot API), matched within the
    /// bot.
    Telegram,
    /// SMS messages, matched by phone number.
    Sms,
    /// Email messages, matched by email address.
    Email,
    /// Web chat, matched within the provider account.
    Webchat,
    /// Telephone calls, matched by phone number.
    Phone,
    /// Public comments on the account's Instagram posts, matched within the provider account.
    InstagramComment,
    /// Public comments on the Facebook Page's posts, matched within the provider account.
    FacebookComment,
}

impl Channel {
    /// The identity key shared by contacts on this channel.
    pub const fn identity_channel(self) -> IdentityChannel {
        match self {
            Self::WhatsApp | Self::Sms | Self::Phone => IdentityChannel::Phone,
            Self::Email => IdentityChannel::Email,
            Self::InstagramDm => IdentityChannel::InstagramDm,
            Self::Messenger => IdentityChannel::Messenger,
            Self::TiktokDm => IdentityChannel::TiktokDm,
            Self::Telegram => IdentityChannel::Telegram,
            Self::Webchat => IdentityChannel::Webchat,
            Self::InstagramComment => IdentityChannel::InstagramCommenter,
            Self::FacebookComment => IdentityChannel::FacebookCommenter,
        }
    }

    /// Whether the channel is a public surface: comments, answered in front of everyone, item
    /// by item (`crate::public`). The other channels are private.
    pub const fn is_public(self) -> bool {
        matches!(self, Self::InstagramComment | Self::FacebookComment)
    }

    /// Every channel, in declaration order. A new variant is added here too (a test holds the
    /// two together), so lists built from it, such as the inbox's platforms, take it at once.
    pub const ALL: [Self; 11] = [
        Self::WhatsApp,
        Self::InstagramDm,
        Self::Messenger,
        Self::TiktokDm,
        Self::Telegram,
        Self::Sms,
        Self::Email,
        Self::Webchat,
        Self::Phone,
        Self::InstagramComment,
        Self::FacebookComment,
    ];
}

/// The capability kinds whose conversations are on `channel`: the inverse of
/// [`conversation_channel`] (a test holds the two together).
pub const fn kinds_for_channel(channel: Channel) -> &'static [&'static str] {
    match channel {
        Channel::WhatsApp => &["whatsapp_cloud"],
        Channel::InstagramDm => &["instagram_dm"],
        Channel::Messenger => &["messenger"],
        Channel::TiktokDm => &["tiktok_dm"],
        Channel::Telegram => &["telegram"],
        Channel::Sms => &["sms_line"],
        Channel::Email => &["mailbox"],
        Channel::Webchat => &["webchat"],
        Channel::Phone => &["netgsm_pbx", "netsipp_pbx", "verimor_pbx"],
        Channel::InstagramComment => &["instagram"],
        Channel::FacebookComment => &["facebook_page"],
    }
}

/// The namespace of an identity key; phone contacts share one namespace across channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityChannel {
    /// A normalised E.164 phone number.
    Phone,
    /// A trimmed, lower-case email address.
    Email,
    /// An account-scoped Instagram id.
    InstagramDm,
    /// An account-scoped Messenger id.
    Messenger,
    /// A TikTok user's id as TikTok's Business Messaging API names the sender of a direct message
    /// (`from_user.id` of a `PERSONAL_ACCOUNT`), scoped to the business account it wrote to.
    TiktokDm,
    /// A Telegram user's id as the Bot API names the sender of a private message (`from.id`),
    /// scoped to the bot it wrote to.
    Telegram,
    /// An account-scoped web chat id.
    Webchat,
    /// An account-scoped Instagram commenter id; not assumed to equal their direct-message id.
    InstagramCommenter,
    /// An account-scoped Facebook commenter id; not a Messenger id.
    FacebookCommenter,
    /// A WhatsApp user's business-scoped user id (`contacts[].user_id`,
    /// `messages[].from_user_id`, e.g. `US.1000000000000000009`): Meta's id of one user for one
    /// business portfolio, the same on every number of the portfolio. A customer with a WhatsApp
    /// username may write with it alone, without their number. Not scoped further: like a phone
    /// number it means one person wherever the workspace meets it.
    #[serde(rename = "whatsapp_user")]
    WhatsAppUser,
}

impl IdentityChannel {
    /// Whether a value of this kind names one person on its own, so it is stored and matched as
    /// it is (a phone number, an e-mail address, a WhatsApp business-scoped user id); the other
    /// kinds are account-scoped ids ([`scope_opaque`]).
    pub const fn is_shared(self) -> bool {
        matches!(self, Self::Phone | Self::Email | Self::WhatsAppUser)
    }
}

/// The contact channel of a messaging or telephone capability; `None` for other kinds.
pub fn channel_for_kind(kind_key: &str) -> Option<Channel> {
    match kind_key {
        "whatsapp_cloud" => Some(Channel::WhatsApp),
        "instagram_dm" => Some(Channel::InstagramDm),
        "messenger" => Some(Channel::Messenger),
        "tiktok_dm" => Some(Channel::TiktokDm),
        "telegram" => Some(Channel::Telegram),
        "sms_line" => Some(Channel::Sms),
        "mailbox" => Some(Channel::Email),
        "webchat" => Some(Channel::Webchat),
        "netgsm_pbx" | "netsipp_pbx" | "verimor_pbx" => Some(Channel::Phone),
        _ => None,
    }
}

/// The public channel of a kind whose account owns posts that people comment on: `instagram`,
/// `facebook_page`; `None` for other kinds. [`channel_for_kind`] keeps the private contact
/// channel; neither kind has one.
pub fn public_channel_for_kind(kind_key: &str) -> Option<Channel> {
    match kind_key {
        "instagram" => Some(Channel::InstagramComment),
        "facebook_page" => Some(Channel::FacebookComment),
        _ => None,
    }
}

/// The channel of a conversation on a capability of `kind_key`: its private contact channel, or
/// else its public one; `None` for a kind with neither.
pub fn conversation_channel(kind_key: &str) -> Option<Channel> {
    channel_for_kind(kind_key).or_else(|| public_channel_for_kind(kind_key))
}

/// A rejected identity value. Errors never include the personal value itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IdentityError {
    /// The value is empty or malformed for its identity channel.
    #[error("invalid identity")]
    Invalid,
}

/// Normalise a contact identity without I/O.
///
/// Phones discard non-ASCII-digits, preserving a leading `+`. Without a leading `+`,
/// Turkish national `XXXXXXXXXX` and local `0XXXXXXXXXX` become `+90XXXXXXXXXX`.
/// Other numbers gain a `+`; the resulting number must contain 8–15 digits.
/// Emails are trimmed, lower-cased, and require exactly one `@` with nonempty sides and no
/// whitespace or control characters. Opaque ids are only trimmed and checked for emptiness.
/// The application layer must apply [`scope_opaque`] to opaque ids before storage, matching,
/// uniqueness checks or tombstoning; this function does not know the provider account.
pub fn normalise(channel: IdentityChannel, raw: &str) -> Result<String, IdentityError> {
    let raw = raw.trim();
    match channel {
        IdentityChannel::Phone => {
            let mut digits: String = raw.chars().filter(char::is_ascii_digit).collect();
            if !raw.starts_with('+') {
                if digits.len() == 10 {
                    digits = format!("90{digits}");
                } else if digits.len() == 11 && digits.starts_with('0') {
                    digits = format!("90{}", &digits[1..]);
                }
            }
            if !(8..=15).contains(&digits.len()) {
                return Err(IdentityError::Invalid);
            }
            Ok(format!("+{digits}"))
        }
        IdentityChannel::Email => {
            let Some((local, domain)) = raw.split_once('@') else {
                return Err(IdentityError::Invalid);
            };
            if local.is_empty()
                || domain.is_empty()
                || domain.contains('@')
                || raw.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                return Err(IdentityError::Invalid);
            }
            Ok(raw.to_lowercase())
        }
        IdentityChannel::InstagramDm
        | IdentityChannel::Messenger
        | IdentityChannel::TiktokDm
        | IdentityChannel::Telegram
        | IdentityChannel::Webchat
        | IdentityChannel::InstagramCommenter
        | IdentityChannel::FacebookCommenter => {
            if raw.is_empty() {
                Err(IdentityError::Invalid)
            } else {
                Ok(raw.to_owned())
            }
        }
        // A business-scoped user id: a country code, a dot and up to 128 letters and digits (a
        // parent id has `ENT.` after the dot); kept exactly, as Meta requires it back whole.
        IdentityChannel::WhatsAppUser => {
            if raw.is_empty()
                || raw.chars().count() > MAX_WHATSAPP_USER_ID
                || !raw.contains('.')
                || raw.chars().any(|c| !c.is_ascii_alphanumeric() && c != '.')
            {
                Err(IdentityError::Invalid)
            } else {
                Ok(raw.to_owned())
            }
        }
    }
}

/// The longest WhatsApp business-scoped user id taken: a country code, `ENT.` for a parent id,
/// and up to 128 letters and digits, with room to spare.
pub const MAX_WHATSAPP_USER_ID: usize = 160;

/// Whether `recipient` is a WhatsApp business-scoped user id rather than a phone number: the id
/// always holds a dot after its country code, a normalised number ([`normalise`]) never does.
pub fn is_whatsapp_user_id(recipient: &str) -> bool {
    normalise(IdentityChannel::WhatsAppUser, recipient).is_ok()
}

/// Scope a normalised opaque id to a capability's canonical provider account external id.
///
/// Call after [`normalise`] for every opaque namespace (Instagram, Messenger, TikTok, web chat
/// and the commenters), before storing or matching.
/// Both arguments must already be validated; this preserves their case and content exactly.
/// Phone numbers and email addresses are shared identities and must not be scoped this way.
pub fn scope_opaque(external_id: &str, raw: &str) -> String {
    format!("{external_id}:{raw}")
}

/// A person's contact identity. Only active identities participate in matching and uniqueness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// The identity record's id.
    pub id: IdentityId,
    /// The tenant that owns the identity.
    pub workspace_id: WorkspaceId,
    /// The person this identity belongs to.
    pub person_id: PersonId,
    /// The namespace used when matching the value.
    pub channel: IdentityChannel,
    /// The normalised key, including account scope for opaque channels.
    pub value_normalized: String,
    /// The original human-facing value; missing reads as empty.
    #[serde(default)]
    pub value_display: String,
    /// Whether matching may use this identity; missing reads as true.
    #[serde(default = "active_default")]
    pub active: bool,
    /// When first observed; missing reads as the Unix epoch.
    #[serde(default = "epoch", with = "time::serde::rfc3339")]
    pub first_seen_at: OffsetDateTime,
}

fn active_default() -> bool {
    true
}

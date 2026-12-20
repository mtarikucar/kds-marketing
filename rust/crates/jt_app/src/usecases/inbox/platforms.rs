//! The inbox's platforms (owner request 2026-12-04): the inbox is browsed by where a message
//! came from, not by a queue. A platform is one contact channel (`jt_inbox::Channel`), or the
//! comments, which gather the two public channels. The list follows a fixed order and then takes
//! every other channel the server knows, so a new channel shows without a change here or in the
//! panel. `inbox.platforms` names those the workspace has: connected or with a conversation.
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::CapabilityFilter,
    usecases::{Deps, invalid},
};
use jt_capability::StoredStatus;
use jt_inbox::{Channel, kinds_for_channel, public_channel_for_kind};
use jt_tenancy::Permission;
use serde::Serialize;

/// The key of the platform that gathers both public channels' comments.
pub const COMMENTS: &str = "comments";

/// The key that gathers every private channel: the inbox's own list where Yorum yanıtlayıcı
/// (`replies`) takes the comments (owner request 2026-12-11: each module only its own job). It is
/// never listed as a platform of its own.
pub const MESSAGES: &str = "messages";

/// The private channels that lead the list, in the inbox's order; the comments follow them, then
/// every other private channel in [`Channel::ALL`] order.
const LEADING: [Channel; 8] = [
    Channel::WhatsApp,
    Channel::InstagramDm,
    Channel::Messenger,
    Channel::TiktokDm,
    Channel::Telegram,
    Channel::Email,
    Channel::Sms,
    Channel::Phone,
];

/// A place the inbox can be browsed by: one channel, or every public channel's comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// The conversations on one channel.
    Channel(Channel),
    /// The comment conversations of every public channel.
    Comments,
    /// The conversations of every private channel ([`MESSAGES`]); not in [`Platform::all`].
    Messages,
}

impl Platform {
    /// Every platform in the inbox's order: `LEADING`, the comments, then the other private
    /// channels.
    pub fn all() -> Vec<Self> {
        let mut out: Vec<Self> = LEADING.into_iter().map(Self::Channel).collect();
        out.push(Self::Comments);
        out.extend(
            Channel::ALL
                .into_iter()
                .filter(|c| !c.is_public() && !LEADING.contains(c))
                .map(Self::Channel),
        );
        out
    }

    /// The platform `key` names: a channel's own key (`whats_app`, `instagram_dm`, …, one public
    /// channel such as `instagram_comment` too) or [`COMMENTS`]; `None` for any other.
    pub fn parse(key: &str) -> Option<Self> {
        if key == COMMENTS {
            return Some(Self::Comments);
        }
        if key == MESSAGES {
            return Some(Self::Messages);
        }
        Channel::ALL
            .into_iter()
            .find(|c| channel_key(*c) == key)
            .map(Self::Channel)
    }

    /// The platform's key, as [`Platform::parse`] reads it.
    pub fn key(self) -> String {
        match self {
            Self::Channel(c) => channel_key(c),
            Self::Comments => COMMENTS.to_owned(),
            Self::Messages => MESSAGES.to_owned(),
        }
    }

    /// The channels the platform covers.
    pub fn channels(self) -> Vec<Channel> {
        match self {
            Self::Channel(c) => vec![c],
            Self::Comments => Channel::ALL.into_iter().filter(|c| c.is_public()).collect(),
            Self::Messages => Channel::ALL
                .into_iter()
                .filter(|c| !c.is_public())
                .collect(),
        }
    }

    /// The capability kinds whose conversations are on the platform.
    pub fn kinds(self) -> Vec<String> {
        self.channels()
            .into_iter()
            .flat_map(|c| kinds_for_channel(c).iter().map(|k| (*k).to_owned()))
            .collect()
    }
}

/// Every key [`Platform::parse`] takes: the platforms' own, then each public channel's, then
/// [`MESSAGES`].
pub fn keys() -> Vec<String> {
    let mut out: Vec<String> = Platform::all().into_iter().map(Platform::key).collect();
    out.extend(
        Channel::ALL
            .into_iter()
            .filter(|c| c.is_public())
            .map(channel_key),
    );
    out.push(MESSAGES.to_owned());
    out
}

/// A channel's key: its serde name (`whats_app`, `instagram_dm`, …).
fn channel_key(channel: Channel) -> String {
    serde_json::to_value(channel)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The platform `key` names, or `VALIDATION` on field `platform`.
pub(crate) fn parse(key: &str) -> Result<Platform, AppError> {
    Platform::parse(key).ok_or_else(|| invalid("platform", "unknown platform"))
}

/// A platform the workspace has, as the inbox lists it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PlatformView {
    /// Its key, what `inbox.conversations.list` takes as `platform`.
    pub platform: String,
    /// The channels it covers.
    pub channels: Vec<Channel>,
    /// Whether a capability of one of its kinds is live: verified (not only declared, nor
    /// unreachable or retired), and for the comments with the comments taken
    /// (`public::comments_enabled`).
    pub connected: bool,
    /// How many conversations the workspace has on it, whatever their state.
    pub conversations: u64,
}

/// `inbox.platforms`' answer.
#[derive(Debug, Serialize)]
pub struct PlatformsOut {
    /// The platforms the workspace has, connected or with a conversation, in the inbox's order.
    pub items: Vec<PlatformView>,
    /// Every key `inbox.conversations.list` takes as `platform` ([`keys`]): a link naming any
    /// other is the panel's "all".
    pub keys: Vec<String>,
}

/// The platforms of the workspace (`inbox.platforms`): in [`Platform::all`]'s order, those with
/// a live capability (`PlatformView::connected`) or at least one conversation. Two reads: the
/// capabilities and the conversations counted by kind.
pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<PlatformsOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    // Live: verified, so that messages can arrive there now (declared only, unreachable and
    // retired are not); a public kind also needs its comments taken.
    let connected: Vec<String> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status == StoredStatus::Verified)
        .filter(|c| {
            public_channel_for_kind(&c.kind_key).is_none()
                || super::public::comments_enabled(deps.apps.as_ref(), c)
        })
        .map(|c| c.kind_key)
        .collect();
    let counts = r.conversations().kind_counts().await?;
    let items = Platform::all()
        .into_iter()
        .map(|platform| {
            let kinds = platform.kinds();
            PlatformView {
                platform: platform.key(),
                channels: platform.channels(),
                connected: connected.iter().any(|k| kinds.contains(k)),
                conversations: counts
                    .iter()
                    .filter(|(k, _)| kinds.contains(k))
                    .map(|(_, n)| *n)
                    .sum(),
            }
        })
        .filter(|p| p.connected || p.conversations > 0)
        .collect();
    Ok(PlatformsOut {
        items,
        keys: keys(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_platforms_follow_the_inbox_order_and_end_with_every_other_chat_channel() {
        let keys: Vec<String> = Platform::all().into_iter().map(Platform::key).collect();
        assert_eq!(
            keys,
            [
                "whats_app",
                "instagram_dm",
                "messenger",
                "tiktok_dm",
                "telegram",
                "email",
                "sms",
                "phone",
                "comments",
                "webchat"
            ]
        );
    }

    #[test]
    fn every_key_parses_back_and_comments_cover_both_public_channels() {
        for key in keys() {
            assert_eq!(Platform::parse(&key).map(Platform::key), Some(key.clone()));
        }
        assert_eq!(
            Platform::Comments.kinds(),
            ["instagram".to_owned(), "facebook_page".to_owned()]
        );
        assert_eq!(
            Platform::parse("instagram_comment").map(Platform::kinds),
            Some(vec!["instagram".to_owned()])
        );
        // TikTok's direct messages are a platform of their own, apart from the posting account.
        assert_eq!(
            Platform::parse("tiktok_dm").map(Platform::kinds),
            Some(vec!["tiktok_dm".to_owned()])
        );
        // The private channels together, never a comment's kind.
        let messages = Platform::Messages.kinds();
        assert!(messages.contains(&"whatsapp_cloud".to_owned()));
        assert!(messages.contains(&"instagram_dm".to_owned()));
        assert!(!messages.contains(&"instagram".to_owned()));
        assert!(!messages.contains(&"facebook_page".to_owned()));
        assert!(!Platform::all().contains(&Platform::Messages));
        for unknown in ["", "WhatsApp", "x", "tiktok", "instagram", "TikTok"] {
            assert_eq!(Platform::parse(unknown), None, "{unknown:?}");
        }
    }
}

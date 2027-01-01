//! Whether a time would be taken before a post is given it: the engine's rules about the account
//! and the time, read before anyone writes, uploads or presses.
use crate::{
    ctx::Ctx,
    error::AppError,
    usecases::{
        Deps, copies,
        social::posts::{existing_posts, offset_at, open_channel, ready_policy, zone_or_default},
    },
};
use jt_capability::CapabilityId;
use jt_studio::{ExistingPost, MaterialId, PostFormat, PostRefusal, SlotId, supported_formats};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeCheckInput {
    pub capability_id: CapabilityId,
    pub format: PostFormat,
    #[serde(with = "time::serde::rfc3339")]
    pub publish_at: OffsetDateTime,
    /// The planned post that would move there: its own time does not count against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_from: Option<SlotId>,
    /// The files the post would show.
    #[serde(
        default,
        deserialize_with = "ids",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub material_ids: Vec<MaterialId>,
}

/// A list of ids, or one text with commas between them, as an address carries a list.
fn ids<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<MaterialId>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Ids {
        List(Vec<MaterialId>),
        Text(String),
    }
    match Ids::deserialize(d)? {
        Ids::List(ids) => Ok(ids),
        Ids::Text(text) => text
            .split(',')
            .filter(|id| !id.is_empty())
            .map(|id| id.parse().map(MaterialId).map_err(serde::de::Error::custom))
            .collect(),
    }
}

/// Whether the account takes a post of the format at the time, or why not and when it would.
#[derive(Clone, Debug, Serialize)]
pub struct TimeCheckOut {
    pub open: bool,
    /// The reason `social.post_plan` and `social.version_schedule` would refuse with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    /// The next time it would be taken, when another time helps.
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub next_at: Option<OffsetDateTime>,
    /// The most hashtags a post may carry there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_hashtags: Option<usize>,
}

/// `social.time_check`: the account's and the time's own refusals of a post that is ready, as the
/// posting engine gives them, with the next time it would take. Nothing is written or held: the
/// engine checks again when the post is planned. A workspace that may not plan is refused here as
/// it is there; the day an agent's idea is planned for is its `publish_day`
/// (`social.versions_waiting`), not the account's to refuse.
pub async fn time_check(d: &Deps, ctx: &Ctx, i: TimeCheckInput) -> Result<TimeCheckOut, AppError> {
    ctx.require(Permission::SocialWork)?;
    let shut = |reason| TimeCheckOut {
        open: false,
        reason: Some(reason),
        next_at: None,
        max_hashtags: None,
    };
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::studio::chain::active(r.as_mut()).await?;
    let account = match open_channel(d, r.as_mut(), i.capability_id, ctx.now).await? {
        Ok(account) => account,
        Err(reason) => return Ok(shut(reason)),
    };
    if !supported_formats(&account.kind_key).contains(&i.format) {
        return Ok(shut(PostRefusal::FormatUnsupported.code()));
    }
    if !i.material_ids.is_empty()
        && copies::Keeping::load(r.as_mut())
            .await?
            .elsewhere(i.material_ids.iter().copied(), account.id)
            .is_some()
    {
        return Ok(shut(copies::KEPT_ELSEWHERE));
    }
    let settings = r.studio_posts().posting_settings().await?;
    let tz = zone_or_default(&settings.tz);
    let policy = ready_policy(ctx, settings.policy);
    let existing = existing_posts(r.as_mut(), i.move_from).await?;
    let local = |at: OffsetDateTime| offset_at(tz, at);
    let post = ExistingPost {
        format: i.format,
        capability_id: account.id,
        publish_at: i.publish_at,
    };
    let refusal = jt_studio::time_refusal(post, &existing, ctx.now, &local, &policy);
    Ok(TimeCheckOut {
        open: refusal.is_none(),
        reason: refusal.map(PostRefusal::code),
        next_at: refusal
            .and_then(|_| jt_studio::next_time(post, &existing, ctx.now, &local, &policy)),
        max_hashtags: jt_studio::max_hashtags(&account.kind_key),
    })
}

//! What an ad agent reads and sets beyond one campaign's plan and daily numbers, so its next
//! plan rests on what the platform measured and not on a guess:
//!
//! - `ads.breakdown` (`jeeta_ads_breakdown`): a built campaign's numbers cut one way (the hour
//!   of the day, the placement, age, gender, both, country, device), with what a result cost in
//!   each share. Which hours, places and people a plan should name comes from here.
//! - `ads.placement_check` (`jeeta_ads_placement_check`): where the plan asked the ads to be
//!   shown against where the platform says the ad set is shown now. A platform may widen or
//!   drop a named placement by itself; this says so instead of leaving it to be found in the
//!   spend.
//! - `ads.placement_controls_get` / `_set` (`jeeta_ads_placement_controls_get`, `_set`): the
//!   places an ad account never shows its ads, whatever a campaign asks. Setting it only ever
//!   narrows where money can go.
//! - `ads.audiences_list` (`jeeta_ads_audiences_list`) and `ads.audience_create`
//!   (`jeeta_ads_audience_create`): the account's saved audiences, and making one of the
//!   viewers of the account's own videos or of the people most like another audience. Both are
//!   made by the platform of what it knows of its own users: no person's data leaves Jeeta. A
//!   plan aims at one (or keeps one out) by its id (`audience.custom_audiences`).
//!
//! All ask the provider each time and store nothing; none spends. A platform whose adapter
//! answers none of them is refused by name (`CONFLICT`), never with an empty answer.

use std::collections::BTreeSet;

use jt_capability::{CapabilityId, StoredStatus};
use jt_connector::{Provider, provider_for_kind};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::Date;
use uuid::Uuid;

use super::{build, open_tx, platform, refuse};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::ads::{AdCampaign, PlanPlacements};
use crate::ports::connectors::{
    AdBreakdown, AdBreakdownRow, AdCampaignWriter, AdObjective, AppliedPlacements, AudienceFill,
    AudienceSpec, PlacementControls, SavedAudience, VideoWatched,
};
use crate::usecases::Deps;
use crate::usecases::connector::{adapter_public, open_credential, provider_error};
use crate::usecases::studio::chain;

/// The most videos one audience is made of.
pub const MAX_AUDIENCE_VIDEOS: usize = 50;
/// The longest audience name, in characters.
pub const MAX_AUDIENCE_NAME_CHARS: usize = 120;
/// The longest period one breakdown covers, in days.
pub const MAX_BREAKDOWN_DAYS: i64 = 90;

fn invalid(field: &str, reason: &str) -> AppError {
    AppError::validation(reason, json!({"field": field, "reason": reason}))
}

// ---------------------------------------------------------------------------------------------
// A campaign's numbers, cut one way
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BreakdownInput {
    pub campaign_id: Uuid,
    pub by: AdBreakdown,
    /// The first and last day, on the ad account's clock; the campaign's start and today when
    /// left out. At most [`MAX_BREAKDOWN_DAYS`] days.
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub since: Option<Date>,
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub until: Option<Date>,
}

/// One share of the campaign's numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BreakdownRow {
    pub key: String,
    pub spend_minor: Option<i64>,
    pub impressions: Option<i64>,
    pub clicks: Option<i64>,
    pub results: Option<i64>,
    /// `spend_minor` over `results`; `null` without both, or with no result.
    pub cost_per_result_minor: Option<i64>,
    /// This share of the whole spend, in hundredths of a percent.
    pub spend_share_bp: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BreakdownOut {
    pub campaign_id: Uuid,
    pub by: AdBreakdown,
    #[serde(with = "jt_studio::time_compat::date")]
    pub since: Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub until: Date,
    /// By the hour in the hour's order; otherwise the share that spent most first.
    pub rows: Vec<BreakdownRow>,
}

fn rows(by: AdBreakdown, found: Vec<AdBreakdownRow>) -> Vec<BreakdownRow> {
    let whole: i64 = found.iter().filter_map(|r| r.spend_minor).sum();
    let mut rows: Vec<BreakdownRow> = found
        .into_iter()
        .map(|r| BreakdownRow {
            cost_per_result_minor: match (r.spend_minor, r.results) {
                (Some(spend), Some(results)) if results > 0 => Some(spend / results),
                _ => None,
            },
            spend_share_bp: r
                .spend_minor
                .filter(|_| whole > 0)
                .map(|s| ((s as i128 * 10_000) / whole as i128) as i64),
            key: r.key,
            spend_minor: r.spend_minor,
            impressions: r.impressions,
            clicks: r.clicks,
            results: r.results,
        })
        .collect();
    if by == AdBreakdown::Hour {
        rows.sort_by_key(|r| r.key.parse::<u8>().unwrap_or(u8::MAX));
    } else {
        rows.sort_by(|a, b| {
            b.spend_minor
                .cmp(&a.spend_minor)
                .then_with(|| a.key.cmp(&b.key))
        });
    }
    rows
}

/// The campaign `id` of the workspace, its account at the provider and its id there; a
/// campaign that is not at the provider yet is `not_built`.
async fn built(
    d: &Deps,
    ctx: &Ctx,
    id: Uuid,
) -> Result<(AdCampaign, build::Account, String), AppError> {
    let c = {
        let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
        r.ads()
            .get_campaign(id)
            .await?
            .ok_or_else(|| AppError::not_found("ad campaign"))?
    };
    let not_built = || refuse("not_built", "the campaign is not at the provider yet");
    let campaign_id = c
        .built
        .as_ref()
        .and_then(|b| b.campaign_id.clone())
        .ok_or_else(not_built)?;
    let a = build::account(d, &c).await?.ok_or_else(not_built)?;
    Ok((c, a, campaign_id))
}

/// `ads.breakdown` (see the module docs).
pub async fn breakdown(d: &Deps, ctx: &Ctx, i: BreakdownInput) -> Result<BreakdownOut, AppError> {
    let (c, a, campaign_id) = built(d, ctx, i.campaign_id).await?;
    let until = i.until.unwrap_or_else(|| ctx.now.date());
    let since = i.since.unwrap_or_else(|| c.start_at.date().min(until));
    if since > until {
        return Err(invalid("since", "since_after_until"));
    }
    if (until - since).whole_days() >= MAX_BREAKDOWN_DAYS {
        return Err(invalid("since", "at_most_90_days"));
    }
    let objective = c
        .plan
        .as_ref()
        .map_or(AdObjective::Traffic, build::objective_of);
    let found = a
        .writer
        .breakdown(
            &a.credential,
            &a.public,
            &campaign_id,
            objective,
            i.by,
            since,
            until,
        )
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(|| {
            refuse(
                "no_breakdown_on_this_platform",
                "this ad platform's numbers are not cut this way here",
            )
        })?;
    Ok(BreakdownOut {
        campaign_id: c.id,
        by: i.by,
        since,
        until,
        rows: rows(i.by, found),
    })
}

// ---------------------------------------------------------------------------------------------
// Where the ads are shown: asked against applied
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignInput {
    pub campaign_id: Uuid,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlacementCheck {
    pub campaign_id: Uuid,
    /// What the plan asked for, in the provider's names.
    pub asked: AppliedPlacements,
    /// What the provider says the ad set is shown on now.
    pub applied: AppliedPlacements,
    /// Whether the provider kept what the plan named (a plan that left the placements to the
    /// platform named nothing to keep).
    pub kept: bool,
    /// Named by the plan and not applied; applied and not named by the plan.
    pub dropped: Vec<String>,
    pub added: Vec<String>,
}

/// The plan's placements in the provider's names (`<platform>:<position>` for a position).
fn asked(p: &PlanPlacements) -> AppliedPlacements {
    match p {
        PlanPlacements::Automatic => AppliedPlacements {
            automatic: true,
            ..Default::default()
        },
        PlanPlacements::Platforms {
            platforms,
            positions,
            ..
        } => {
            let mut platforms = platforms.clone();
            platforms.sort();
            let mut positions: Vec<String> = positions
                .iter()
                .map(|name| {
                    platform::META_POSITIONS
                        .iter()
                        .find(|(n, ..)| n == name)
                        .map_or_else(
                            || name.clone(),
                            |(_, of, position)| format!("{of}:{position}"),
                        )
                })
                .collect();
            positions.sort();
            AppliedPlacements {
                automatic: false,
                platforms,
                positions,
            }
        }
    }
}

/// What of `asked` the provider did not apply, and what it applied beyond it: platforms, and
/// positions on the platforms the plan narrowed.
fn compare(asked: &AppliedPlacements, applied: &AppliedPlacements) -> (Vec<String>, Vec<String>) {
    if asked.automatic {
        return (Vec::new(), Vec::new());
    }
    let set = |v: &[String]| v.iter().cloned().collect::<BTreeSet<String>>();
    let (want, have) = (set(&asked.platforms), set(&applied.platforms));
    let mut dropped: Vec<String> = want.difference(&have).cloned().collect();
    let mut added: Vec<String> = have.difference(&want).cloned().collect();
    let narrowed: BTreeSet<&str> = asked
        .positions
        .iter()
        .filter_map(|p| p.split_once(':').map(|(platform, _)| platform))
        .collect();
    let (want, have) = (set(&asked.positions), set(&applied.positions));
    dropped.extend(want.difference(&have).cloned());
    added.extend(
        have.difference(&want)
            .filter(|p| {
                p.split_once(':')
                    .is_some_and(|(platform, _)| narrowed.contains(platform))
            })
            .cloned(),
    );
    (dropped, added)
}

/// `ads.placement_check` (see the module docs).
pub async fn placement_check(
    d: &Deps,
    ctx: &Ctx,
    i: CampaignInput,
) -> Result<PlacementCheck, AppError> {
    let (c, a, _) = built(d, ctx, i.campaign_id).await?;
    let adset = c
        .built
        .as_ref()
        .and_then(|b| b.adset_id.clone())
        .ok_or_else(|| refuse("not_built", "the campaign is not at the provider yet"))?;
    let applied = a
        .writer
        .applied_placements(&a.credential, &a.public, &adset)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(|| {
            refuse(
                "no_placements_on_this_platform",
                "this ad platform does not tell where an ad set is shown",
            )
        })?;
    let asked = c
        .plan
        .as_ref()
        .map(|p| asked(&p.placements))
        .unwrap_or_default();
    let (dropped, added) = compare(&asked, &applied);
    Ok(PlacementCheck {
        campaign_id: c.id,
        kept: dropped.is_empty() && added.is_empty(),
        asked,
        applied,
        dropped,
        added,
    })
}

// ---------------------------------------------------------------------------------------------
// The ad account itself: its placement controls and its audiences
// ---------------------------------------------------------------------------------------------

/// An ad account of the workspace, usable now.
pub(super) struct AdAccount {
    pub(super) id: CapabilityId,
    pub(super) provider: Provider,
    pub(super) writer: std::sync::Arc<dyn AdCampaignWriter>,
    pub(super) credential: jt_connector::Credential,
    pub(super) public: serde_json::Value,
}

pub(super) async fn ad_account(
    d: &Deps,
    ctx: &Ctx,
    id: CapabilityId,
) -> Result<AdAccount, AppError> {
    let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
    let capability = r
        .capabilities()
        .find(id)
        .await?
        .filter(|c| platform::rules_of_kind(&c.kind_key).is_some())
        .ok_or_else(|| AppError::not_found("ad account"))?;
    chain::capability_access(&capability, ctx.now, true)?;
    let unavailable = || {
        refuse(
            "capability_unavailable",
            "the ad account cannot be used now",
        )
    };
    let provider = provider_for_kind(&capability.kind_key).ok_or_else(unavailable)?;
    let writer = d
        .connectors
        .ad_campaigns(provider)
        .ok_or_else(unavailable)?;
    let sealed = r
        .capabilities()
        .read_sealed(capability.id)
        .await?
        .ok_or_else(unavailable)?;
    drop(r);
    Ok(AdAccount {
        id: capability.id,
        provider,
        writer,
        credential: open_credential(d, ctx.workspace_id, &sealed)?,
        public: adapter_public(&capability),
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountInput {
    pub capability_id: CapabilityId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlacementControlsOut {
    pub capability_id: CapabilityId,
    /// The places the account never shows its ads, of `options`.
    pub excluded: Vec<String>,
    /// Every place the platform lets an account rule out.
    pub options: Vec<String>,
}

fn no_controls() -> AppError {
    refuse(
        "no_placement_controls_on_this_platform",
        "this ad platform has no account-wide placement control",
    )
}

fn controls_out(id: CapabilityId, c: PlacementControls) -> PlacementControlsOut {
    PlacementControlsOut {
        capability_id: id,
        excluded: c.excluded,
        options: c.options,
    }
}

/// `ads.placement_controls_get` (see the module docs).
pub async fn placement_controls_get(
    d: &Deps,
    ctx: &Ctx,
    i: AccountInput,
) -> Result<PlacementControlsOut, AppError> {
    let a = ad_account(d, ctx, i.capability_id).await?;
    let found = a
        .writer
        .placement_controls(&a.credential, &a.public)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_controls)?;
    Ok(controls_out(a.id, found))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementControlsInput {
    pub capability_id: CapabilityId,
    /// The whole list of places to rule out (it replaces the one that stands); empty rules
    /// nothing out.
    pub excluded: Vec<String>,
}

/// `ads.placement_controls_set` (see the module docs).
pub async fn placement_controls_set(
    d: &Deps,
    ctx: &Ctx,
    i: PlacementControlsInput,
) -> Result<PlacementControlsOut, AppError> {
    let a = ad_account(d, ctx, i.capability_id).await?;
    let now = a
        .writer
        .placement_controls(&a.credential, &a.public)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_controls)?;
    let mut excluded = i.excluded;
    excluded.sort();
    excluded.dedup();
    if excluded.iter().any(|p| !now.options.contains(p)) {
        return Err(invalid("excluded", "a_listed_option"));
    }
    let set = a
        .writer
        .set_placement_controls(&a.credential, &a.public, &excluded)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_controls)?;
    Ok(controls_out(a.id, set))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AudiencesOut {
    pub capability_id: CapabilityId,
    pub audiences: Vec<SavedAudience>,
}

pub(super) fn no_audiences() -> AppError {
    refuse(
        "no_audiences_on_this_platform",
        "this ad platform's saved audiences are not reached here",
    )
}

/// `ads.audiences_list` (see the module docs).
pub async fn audiences_list(
    d: &Deps,
    ctx: &Ctx,
    i: AccountInput,
) -> Result<AudiencesOut, AppError> {
    let a = ad_account(d, ctx, i.capability_id).await?;
    let audiences = a
        .writer
        .audiences(&a.credential, &a.public)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_audiences)?;
    Ok(AudiencesOut {
        capability_id: a.id,
        audiences,
    })
}

/// What an audience is made of.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudienceOf {
    /// The people who watched at least `watched` of any of `videos`.
    VideoViewers {
        /// The platform's ids of the account's own videos (a `post_id` of
        /// `jeeta_social_own_posts` for a video or a reel).
        videos: Vec<String>,
        watched: VideoWatched,
    },
    /// The `percent` of `country`'s people most like those of an audience of the account.
    Lookalike {
        /// An `id` of `jeeta_ads_audiences_list`.
        source_audience_id: String,
        /// Two capital letters (`TR`).
        country: String,
        /// 1 (the most alike) to 10.
        percent: u8,
    },
    /// The people who came to the site that carries the account's pixel `pixel_id`.
    SiteVisitors {
        pixel_id: String,
        /// 1 to 180.
        days: u16,
    },
    /// The people who wrote to the business's Facebook Page or Instagram profile.
    MessageWriters {
        /// The page's or the profile's connection (`facebook_page` or `instagram`).
        account: CapabilityId,
        /// 1 to 365.
        days: u16,
    },
    /// The workspace's own people who said they may be shared with ad platforms
    /// (`jeeta_inbox_ad_share_record`), and no one else: each goes as a hash of an email or a
    /// phone. Asked again under the same name, the list is sent anew and whoever withdrew
    /// leaves it.
    CustomerList {},
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudienceCreateInput {
    pub capability_id: CapabilityId,
    pub name: String,
    pub of: AudienceOf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AudienceCreated {
    pub capability_id: CapabilityId,
    /// The audience's id at the provider: what a plan's `audience.custom_audiences` takes.
    pub audience_id: String,
    pub name: String,
    /// A customer list only: the people sent (each said they may be shared), and what the
    /// platform said of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people_sent: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<AudienceFill>,
}

fn provider_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `ads.audience_create` (see the module docs). An audience of the same name that already
/// stands is answered with, not made twice.
pub async fn audience_create(
    d: &Deps,
    ctx: &Ctx,
    i: AudienceCreateInput,
) -> Result<AudienceCreated, AppError> {
    let name = i.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > MAX_AUDIENCE_NAME_CHARS {
        return Err(invalid("name", "1_to_120_characters"));
    }
    let spec = match i.of {
        AudienceOf::VideoViewers { videos, watched } => {
            if videos.is_empty() || videos.len() > MAX_AUDIENCE_VIDEOS {
                return Err(invalid("of.videos", "1_to_50_videos"));
            }
            if videos.iter().any(|v| !provider_id(v)) {
                return Err(invalid("of.videos", "not_a_video_id"));
            }
            AudienceSpec::VideoViewers { videos, watched }
        }
        AudienceOf::Lookalike {
            source_audience_id,
            country,
            percent,
        } => {
            if !provider_id(&source_audience_id) {
                return Err(invalid("of.source_audience_id", "not_an_audience_id"));
            }
            if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err(invalid("of.country", "two_capital_letters"));
            }
            if !(1..=10).contains(&percent) {
                return Err(invalid("of.percent", "1_to_10"));
            }
            AudienceSpec::Lookalike {
                source_id: source_audience_id,
                country,
                percent,
            }
        }
        AudienceOf::SiteVisitors { pixel_id, days } => {
            if !provider_id(&pixel_id) {
                return Err(invalid("of.pixel_id", "not_a_pixel_id"));
            }
            if !(1..=180).contains(&days) {
                return Err(invalid("of.days", "1_to_180"));
            }
            AudienceSpec::SiteVisitors { pixel_id, days }
        }
        AudienceOf::MessageWriters { account, days } => {
            if !(1..=365).contains(&days) {
                return Err(invalid("of.days", "1_to_365"));
            }
            let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
            let (instagram, account_id) = r
                .capabilities()
                .find(account)
                .await?
                .filter(|c| c.status != StoredStatus::Retired)
                .and_then(|c| match c.kind_key.as_str() {
                    "instagram" => Some((true, c.external_id?)),
                    "facebook_page" => Some((false, c.external_id?)),
                    _ => None,
                })
                .ok_or_else(|| invalid("of.account", "a_connected_page_or_profile"))?;
            AudienceSpec::MessageWriters {
                account_id,
                instagram,
                days,
            }
        }
        AudienceOf::CustomerList {} => {
            return super::customer_list::make(d, ctx, i.capability_id, name).await;
        }
    };
    let a = ad_account(d, ctx, i.capability_id).await?;
    let standing = a
        .writer
        .audiences(&a.credential, &a.public)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_audiences)?;
    if let Some(same) = standing.into_iter().find(|s| s.name == name) {
        return Ok(AudienceCreated {
            capability_id: a.id,
            audience_id: same.id,
            name,
            people_sent: None,
            platform: None,
        });
    }
    let audience_id = a
        .writer
        .create_audience(&a.credential, &a.public, &name, &spec)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_audiences)?;
    Ok(AudienceCreated {
        capability_id: a.id,
        audience_id,
        name,
        people_sent: None,
        platform: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placements(platforms: &[&str], positions: &[&str]) -> AppliedPlacements {
        AppliedPlacements {
            automatic: platforms.is_empty(),
            platforms: platforms.iter().map(|p| (*p).to_owned()).collect(),
            positions: positions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[test]
    fn a_plan_that_named_nothing_has_nothing_to_keep() {
        let asked = asked(&PlanPlacements::Automatic);
        let applied = placements(&["facebook", "instagram"], &[]);
        assert_eq!(compare(&asked, &applied), (vec![], vec![]));
    }

    #[test]
    fn what_the_provider_dropped_or_added_is_named() {
        let plan = PlanPlacements::Platforms {
            platforms: vec!["instagram".into()],
            positions: vec!["instagram_reels".into(), "instagram_story".into()],
            devices: vec![],
        };
        let asked = asked(&plan);
        assert_eq!(asked.positions, ["instagram:reels", "instagram:story"]);
        // Kept as asked.
        let same = placements(&["instagram"], &["instagram:reels", "instagram:story"]);
        assert_eq!(compare(&asked, &same), (vec![], vec![]));
        // The provider widened it: another platform, another place on the narrowed one; a
        // place on a platform the plan did not narrow is not counted twice.
        let wide = placements(
            &["facebook", "instagram"],
            &["facebook:feed", "instagram:reels", "instagram:stream"],
        );
        let (dropped, added) = compare(&asked, &wide);
        assert_eq!(dropped, ["instagram:story"]);
        assert_eq!(added, ["facebook", "instagram:stream"]);
        // Left to the platform after all.
        let (dropped, _) = compare(&asked, &placements(&[], &[]));
        assert_eq!(dropped, ["instagram", "instagram:reels", "instagram:story"]);
    }

    #[test]
    fn rows_carry_cost_and_share_and_hours_keep_their_order() {
        let row = |key: &str, spend, results| AdBreakdownRow {
            key: key.into(),
            spend_minor: spend,
            impressions: None,
            clicks: None,
            results,
        };
        let by_hour = rows(
            AdBreakdown::Hour,
            vec![
                row("13", Some(3_000), Some(3)),
                row("2", Some(1_000), Some(0)),
            ],
        );
        assert_eq!(by_hour[0].key, "2");
        assert_eq!(by_hour[0].cost_per_result_minor, None);
        assert_eq!(by_hour[0].spend_share_bp, Some(2_500));
        assert_eq!(by_hour[1].cost_per_result_minor, Some(1_000));
        let by_age = rows(
            AdBreakdown::Age,
            vec![
                row("18-24", Some(100), None),
                row("25-34", Some(900), Some(9)),
            ],
        );
        assert_eq!(by_age[0].key, "25-34");
        assert_eq!(by_age[1].spend_share_bp, Some(1_000));
    }
}

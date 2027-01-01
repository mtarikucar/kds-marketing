//! Jeeta builds the campaign at the provider itself (design 2026-11-10 §8.5, B11): the
//! campaign with its total budget, the ad set, each ad's image, creative and ad, all paused, and
//! only then the activation.
//!
//! The steps are the same on every platform (design 2026-11-11 B70) and each adapter fits its
//! own chain to them: the level under the campaign is Meta's ad set, Google's ad group,
//! LinkedIn's campaign; an ad without an image (a search ad) has no image step; a platform
//! without a creative object of its own answers the creative step without a call and builds the
//! ad from the creative the ad step carries.
//!
//! The build is deterministic and can be cut off anywhere. Every provider object carries a name
//! made of the campaign's id and its part (`jeeta:<campaign>:campaign`, `:adset`,
//! `:creative:<n>:<generation>`, `:ad:<n>:<generation>`); its provider id is recorded before the
//! next step; and before anything is created it is looked for by that name and adopted. An
//! answer that was lost therefore never makes a second object. A step the provider refuses for
//! good ends the build with what the provider said: what exists stays paused, for a person to
//! see. Any other failure leaves the build where it is: the next run goes on from there.
//!
//! Nothing is activated unless the campaign's budget still holds against every limit and
//! nobody stopped the spending; a build stopped half way activates nothing, and goes on when
//! the stop is lifted.
use super::{check_money, load, platform, save};
use crate::usecases::materials;
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        ads::*,
        connectors::{
            AdAudience, AdAudienceMore, AdBudgetWriter, AdCampaignWriter, AdGender, AdHours,
            AdInterest, AdLevel, AdObjective, AdPlace, AdPlacements, AdPlatform, AdPosition,
            AdSetGoal, AdSetOptions, AdSetSpec, AdSpec, AdStatus, BidStrategy, CallToAction,
            CampaignKind, CampaignSpec, CreativeAction, CreativeBrand, CreativeCard,
            CreativeFormat, CreativeSpec, LeadFormSpec, LeadQuestion,
        },
    },
    usecases::{
        Deps,
        connector::{adapter_public, open_credential},
        failure,
    },
};
use jt_capability::Capability;
use jt_connector::{ConnectorError, Credential, Provider, provider_for_kind};
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

/// The system acting on a campaign: the builder and the watch.
pub(crate) fn system(ws: WorkspaceId, now: OffsetDateTime) -> Ctx {
    Ctx {
        workspace_id: ws,
        actor: jt_ledger::Actor::System {
            component: "ads.campaigns".into(),
        },
        permissions: Default::default(),
        role_key: None,
        now,
        agent_connection_id: None,
    }
}

/// Changes campaign `id` under its lock and stores it, as the system.
pub(crate) async fn record(
    d: &Deps,
    ws: WorkspaceId,
    id: Uuid,
    now: OffsetDateTime,
    action: &str,
    change: impl FnOnce(&mut AdCampaign) + Send,
) -> Result<(), AppError> {
    let mut r = d.uow.tenant(ws).await?;
    let mut c = load(r.as_mut(), id, None).await?;
    change(&mut c);
    save(r.as_mut(), &system(ws, now), c, action).await?;
    r.commit().await
}

/// The ad account of a built campaign with what a provider call needs.
pub(crate) struct Account {
    pub capability: Capability,
    pub credential: Credential,
    pub public: Value,
    pub provider: Provider,
    pub writer: Arc<dyn AdCampaignWriter>,
    pub status: Arc<dyn AdBudgetWriter>,
}

/// The account `c` is built on, usable now; `None` when it, its credential or its adapter is
/// not there (the next run asks again).
pub(crate) async fn account(d: &Deps, c: &AdCampaign) -> Result<Option<Account>, AppError> {
    let Some(built) = &c.built else {
        return Ok(None);
    };
    let mut r = d.uow.tenant(c.workspace_id).await?;
    let Some(capability) = r.capabilities().find(built.account).await? else {
        return Ok(None);
    };
    let Some(sealed) = r.capabilities().read_sealed(capability.id).await? else {
        return Ok(None);
    };
    let Some(provider) = provider_for_kind(&capability.kind_key) else {
        return Ok(None);
    };
    let (Some(writer), Some(status)) = (
        d.connectors.ad_campaigns(provider),
        d.connectors.ads(provider),
    ) else {
        return Ok(None);
    };
    let Ok(credential) = open_credential(d, c.workspace_id, &sealed) else {
        return Ok(None);
    };
    Ok(Some(Account {
        public: adapter_public(&capability),
        capability,
        credential,
        provider,
        writer,
        status,
    }))
}

/// What campaign plan `p` asks the provider for, and counts as its result.
pub(crate) fn objective_of(p: &CampaignPlan) -> AdObjective {
    match (p.result, &p.destination) {
        (AdResult::LinkClick, _) => AdObjective::Traffic,
        (AdResult::LeadForm, _) => AdObjective::Leads,
        (AdResult::Reach, _) => AdObjective::Reach,
        (AdResult::VideoViews, _) => AdObjective::VideoViews,
        (AdResult::PostEngagement, _) => AdObjective::PostEngagement,
        (AdResult::Messages, _) => AdObjective::Messages,
        (
            AdResult::Conversions,
            Destination::Website {
                conversion: Some(c),
                ..
            },
        ) => AdObjective::Sales(c.event),
        (AdResult::Conversions, _) => AdObjective::Sales(PixelEvent::Purchase),
    }
}

/// The prefix of an uploaded video's id in [`BuiltAd::uploaded`].
const VIDEO: &str = "video:";

fn call_to_action(value: &str) -> CallToAction {
    match value {
        "ORDER_NOW" => CallToAction::OrderNow,
        "BUY_NOW" => CallToAction::BuyNow,
        "GET_OFFER" => CallToAction::GetOffer,
        "WATCH_MORE" => CallToAction::WatchMore,
        "SEE_MENU" => CallToAction::SeeMenu,
        "CALL_NOW" => CallToAction::CallNow,
        "GET_DIRECTIONS" => CallToAction::GetDirections,
        "DONATE_NOW" => CallToAction::DonateNow,
        "LISTEN_NOW" => CallToAction::ListenNow,
        "REQUEST_TIME" => CallToAction::RequestTime,
        "INQUIRE_NOW" => CallToAction::InquireNow,
        "BOOK_TRAVEL" => CallToAction::BookTravel,
        "NO_BUTTON" => CallToAction::NoButton,
        "SIGN_UP" => CallToAction::SignUp,
        "SHOP_NOW" => CallToAction::ShopNow,
        "CONTACT_US" => CallToAction::ContactUs,
        "GET_QUOTE" => CallToAction::GetQuote,
        "SUBSCRIBE" => CallToAction::Subscribe,
        "APPLY_NOW" => CallToAction::ApplyNow,
        "BOOK_NOW" => CallToAction::BookNow,
        "DOWNLOAD" => CallToAction::Download,
        _ => CallToAction::LearnMore,
    }
}

/// The external id (the provider's own) of capability `id`, of the campaign's workspace.
async fn external_id(
    d: &Deps,
    ws: WorkspaceId,
    id: jt_capability::CapabilityId,
) -> Result<Option<String>, AppError> {
    let mut r = d.uow.tenant(ws).await?;
    Ok(r.capabilities().find(id).await?.and_then(|c| c.external_id))
}

/// The video of the Instagram account `poster`'s post `post_id`, read with that account's own
/// connection; `None` for a post that is not a video or when it cannot be read (the post is
/// then run as it is).
async fn source_video(
    d: &Deps,
    ws: WorkspaceId,
    poster: &Capability,
    post_id: &str,
) -> Option<crate::ports::connectors::SourceVideo> {
    let reader = provider_for_kind(&poster.kind_key).and_then(|p| d.connectors.insights(p))?;
    let sealed = {
        let mut r = d.uow.tenant(ws).await.ok()?;
        r.capabilities().read_sealed(poster.id).await.ok()??
    };
    let credential = open_credential(d, ws, &sealed).ok()?;
    reader
        .own_post_video(&credential, &adapter_public(poster), post_id)
        .await
        .ok()?
}

/// The creative of the plan's `n`-th ad, once what it refers to is at the provider: `None`
/// while the image (of an ad that shows one), the id of the account it speaks as (of an ad that
/// has one) or the form (of a lead form campaign) is not there yet.
pub(crate) async fn creative(
    d: &Deps,
    c: &AdCampaign,
    n: usize,
) -> Result<Option<CreativeSpec>, AppError> {
    let (Some(plan), Some(built)) = (&c.plan, &c.built) else {
        return Ok(None);
    };
    let (Some(ad), Some(made)) = (plan.ads.get(n), built.ads.get(n)) else {
        return Ok(None);
    };
    let rules = platform::rules(built.platform);
    let image = made.image_hash.clone();
    if ad.format == AdFormat::Image && rules.image && !ad.material_ids.is_empty() && image.is_none()
    {
        return Ok(None);
    }
    if made.uploaded.len() < ad.uploads().len() {
        return Ok(None);
    }
    let identity_id = match ad.page {
        Some(page) => match external_id(d, c.workspace_id, page).await? {
            Some(id) => Some(id),
            None => return Ok(None),
        },
        None => None,
    };
    let mut instagram_user_id = match ad.instagram {
        Some(id) => external_id(d, c.workspace_id, id).await?,
        None => None,
    };
    let split = |made: &str| match made.strip_prefix(VIDEO) {
        Some(video) => (None, Some(video.to_owned())),
        None => (Some(made.to_owned()), None),
    };
    let format = match ad.format {
        AdFormat::Image => CreativeFormat::Image,
        AdFormat::Video => {
            let Some((_, Some(video))) = made.uploaded.first().map(|m| split(m)) else {
                return Ok(None);
            };
            CreativeFormat::Video {
                video,
                thumbnail: ad
                    .thumbnail
                    .and_then(|_| made.uploaded.get(1))
                    .and_then(|m| split(m).0),
            }
        }
        AdFormat::Carousel => CreativeFormat::Carousel {
            cards: ad
                .cards
                .iter()
                .zip(&made.uploaded)
                .map(|(card, made)| {
                    let (image, video) = split(made);
                    CreativeCard {
                        image,
                        video,
                        headline: card.headline.clone(),
                        description: card.description.clone(),
                        url: card.url.as_deref().and_then(|u| u.parse().ok()),
                    }
                })
                .collect(),
        },
        AdFormat::ExistingPost => {
            let Some(post) = &ad.source_post else {
                return Ok(None);
            };
            let (kind, account, poster) = {
                let mut r = d.uow.tenant(c.workspace_id).await?;
                match r.capabilities().find(post.account).await? {
                    Some(cap) => (cap.kind_key.clone(), cap.external_id.clone(), cap),
                    None => return Ok(None),
                }
            };
            let Some(account) = account else {
                return Ok(None);
            };
            if kind == "instagram" {
                // The post is the Instagram account's: the ad speaks as that account.
                instagram_user_id = Some(account);
                let source_video = if built.platform == AdsPlatform::Meta {
                    source_video(d, c.workspace_id, &poster, post.post_id.trim()).await
                } else {
                    None
                };
                CreativeFormat::ExistingPost {
                    instagram_media_id: Some(post.post_id.trim().to_owned()),
                    page_post_id: None,
                    post_id: None,
                    source_video,
                }
            } else if kind != "facebook_page" {
                CreativeFormat::ExistingPost {
                    instagram_media_id: None,
                    page_post_id: None,
                    post_id: Some(post.post_id.trim().to_owned()),
                    source_video: None,
                }
            } else {
                let id = post.post_id.trim();
                CreativeFormat::ExistingPost {
                    instagram_media_id: None,
                    post_id: None,
                    page_post_id: Some(if id.contains('_') {
                        id.to_owned()
                    } else {
                        format!("{account}_{id}")
                    }),
                    source_video: None,
                }
            }
        }
    };
    let parse = |url: &str| url.parse::<url::Url>().ok();
    let action = match &plan.destination {
        Destination::Messages { apps, .. } => CreativeAction::Message { apps: apps.clone() },
        Destination::NoLink => CreativeAction::None,
        Destination::Website { url, .. } => match parse(url) {
            Some(url) => CreativeAction::Link { url },
            None => return Ok(None),
        },
        Destination::LeadForm {
            privacy_policy_url, ..
        } => match (built.form_id.clone(), parse(privacy_policy_url)) {
            (Some(form_id), Some(url)) => CreativeAction::LeadForm { form_id, url },
            _ => return Ok(None),
        },
    };
    // An image ad's images after its first come first in its uploads; the logo is the last.
    let brand = CreativeBrand {
        business_name: (!ad.business_name.trim().is_empty())
            .then(|| ad.business_name.trim().to_owned()),
        logo: ad.logo.and_then(|_| made.uploaded.last().cloned()),
        images: if ad.format == AdFormat::Image {
            made.uploaded
                .iter()
                .take(ad.material_ids.len().saturating_sub(1))
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        long_headlines: ad.long_headlines.clone(),
    };
    Ok(Some(CreativeSpec {
        brand,
        name: format!("jeeta:{}:creative:{n}:{}", c.id, made.generation),
        identity_id,
        instagram_user_id,
        image,
        primary_text: ad.primary_text.clone(),
        headline: ad.headline.clone(),
        description: ad.description.clone(),
        headlines: ad.headlines.clone(),
        descriptions: ad.descriptions.clone(),
        call_to_action: (!ad.call_to_action.is_empty()).then(|| call_to_action(&ad.call_to_action)),
        action,
        format,
    }))
}

/// The ad whose step is being taken, if any.
fn ad_at(current: &std::sync::atomic::AtomicUsize) -> Option<usize> {
    Some(current.load(std::sync::atomic::Ordering::Relaxed)).filter(|n| *n != usize::MAX)
}

/// The steps of one ad's build: a refusal for good in one of them is that ad's alone once the
/// campaign runs.
const AD_STEPS: [&str; 4] = ["image", "media", "creative", "ad"];

/// What a provider failure means for the build: a refusal for good is recorded on the campaign
/// (it then waits for a person), or, for the ad `ad` of a campaign that already runs, on that ad
/// alone (the campaign runs on, and a fix replaces the ad); anything else leaves the build for
/// the next run. Answers whether the build may go on with the other ads.
async fn failed(
    d: &Deps,
    c: &AdCampaign,
    now: OffsetDateTime,
    provider: Provider,
    step: &str,
    ad: Option<usize>,
    e: ConnectorError,
) -> Result<bool, AppError> {
    if matches!(
        e,
        ConnectorError::Permanent { .. }
            | ConnectorError::Permission { .. }
            | ConnectorError::Auth { .. }
    ) {
        let reason = format!("{step}: {}", failure::failure_reason(Some(provider), &e));
        let live = c.built.as_ref().is_some_and(|b| b.activated_at.is_some());
        if let Some(n) = ad.filter(|_| live && AD_STEPS.contains(&step)) {
            record(
                d,
                c.workspace_id,
                c.id,
                now,
                "ads.campaign.ad_build_failed",
                move |c| {
                    if let Some(made) = c.built.as_mut().and_then(|b| b.ads.get_mut(n)) {
                        made.status = BuiltAdStatus::Disapproved;
                        made.feedback = Some(reason.clone());
                        made.failed = Some(reason);
                    }
                },
            )
            .await?;
            return Ok(true);
        }
        record(
            d,
            c.workspace_id,
            c.id,
            now,
            "ads.campaign.build_failed",
            move |c| {
                if let Some(built) = &mut c.built {
                    built.failed = Some(reason);
                }
            },
        )
        .await?;
    }
    Ok(false)
}

/// A campaign that runs and was held because one added ad could not be built (before an added
/// ad's failure was that ad's alone): the failure is moved to that ad and the campaign runs on.
/// Answers whether it changed anything.
pub(crate) async fn heal(d: &Deps, c: &AdCampaign, now: OffsetDateTime) -> Result<bool, AppError> {
    let Some(built) = &c.built else {
        return Ok(false);
    };
    let Some(reason) = built.failed.clone() else {
        return Ok(false);
    };
    let ad_step = AD_STEPS
        .iter()
        .any(|step| reason.starts_with(&format!("{step}: ")));
    let Some(n) = built
        .ads
        .iter()
        .position(|ad| ad.ad_id.is_none() && ad.failed.is_none())
    else {
        return Ok(false);
    };
    if built.activated_at.is_none() || !ad_step {
        return Ok(false);
    }
    record(
        d,
        c.workspace_id,
        c.id,
        now,
        "ads.campaign.ad_build_failed",
        move |c| {
            if let Some(b) = c.built.as_mut() {
                b.failed = None;
                if let Some(made) = b.ads.get_mut(n) {
                    made.status = BuiltAdStatus::Disapproved;
                    made.feedback = Some(reason.clone());
                    made.failed = Some(reason);
                }
            }
        },
    )
    .await?;
    Ok(true)
}

/// An object of `level` named `name`: the one already there, else a new one from `create`.
async fn found_or<F, Fut>(
    a: &Account,
    level: AdLevel,
    name: &str,
    create: F,
) -> Result<String, ConnectorError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<String, ConnectorError>>,
{
    match a
        .writer
        .find_by_name(&a.credential, &a.public, level, name)
        .await?
    {
        Some(id) => Ok(id),
        None => create().await,
    }
}

/// Whether the campaign should be running at the provider now: built, not stopped, not over.
pub(crate) fn runs(c: &AdCampaign, now: OffsetDateTime) -> bool {
    c.stop.is_none() && !c.closed_at(now) && c.built.as_ref().is_some_and(|b| b.failed.is_none())
}

/// Takes the build of campaign `id` as far as the provider lets it now (see the module docs).
pub async fn run(d: &Deps, ws: WorkspaceId, id: Uuid, now: OffsetDateTime) -> Result<(), AppError> {
    // Each pass does one step and reads the campaign afresh: what is recorded is what counts.
    for _ in 0..64 {
        let c = {
            let mut r = d.uow.tenant(ws).await?;
            match r.ads().get_campaign(id).await? {
                Some(c) => c,
                None => return Ok(()),
            }
        };
        let (Some(plan), Some(built)) = (c.plan.clone(), c.built.clone()) else {
            return Ok(());
        };
        if built.failed.is_some() || c.closed_at(now) {
            return Ok(());
        }
        let Some(a) = account(d, &c).await? else {
            return Ok(());
        };
        // The ad whose step is being taken, if any: its refusal may be its own.
        let current = std::sync::atomic::AtomicUsize::new(usize::MAX);
        let step: Result<bool, (&str, ConnectorError)> = async {
            // 1. The campaign, with its total budget: the provider's own hard limit (B32).
            let Some(campaign_id) = built.campaign_id.clone() else {
                let spec = CampaignSpec {
                    kind: campaign_kind(&plan, built.platform),
                    name: format!("jeeta:{id}:campaign"),
                    objective: objective_of(&plan),
                    lifetime_budget_minor: c.budget_minor,
                    start_at: c.start_at.max(now),
                    end_at: plan.end_at,
                    bid_strategy: match plan.bid.as_ref().map(|b| b.strategy.as_str()) {
                        Some("cost_cap") => BidStrategy::CostCap,
                        Some("bid_cap") => BidStrategy::BidCap,
                        _ => BidStrategy::LowestCost,
                    },
                };
                let made = found_or(&a, AdLevel::Campaign, &spec.name, || {
                    a.writer.create_campaign(&a.credential, &a.public, &spec)
                })
                .await
                .map_err(|e| ("campaign", e))?;
                record(d, ws, id, now, "ads.campaign.built_campaign", move |c| {
                    if let Some(b) = &mut c.built {
                        b.campaign_id = Some(made);
                    }
                })
                .await
                .map_err(|e| ("campaign", ConnectorError::transient(e.message)))?;
                return Ok(true);
            };
            // 2. A lead form, on its page, before anything refers to it.
            if let (
                Destination::LeadForm {
                    page,
                    name,
                    questions,
                    privacy_policy_url,
                    thank_you_url,
                },
                None,
            ) = (&plan.destination, &built.form_id)
            {
                let form = lead_form(
                    d,
                    &c,
                    *page,
                    name,
                    questions,
                    privacy_policy_url,
                    thank_you_url,
                    &plan,
                )
                .await
                .map_err(|e| ("lead form", e))?;
                record(d, ws, id, now, "ads.campaign.built_form", move |c| {
                    if let Some(b) = &mut c.built {
                        b.form_id = Some(form);
                    }
                })
                .await
                .map_err(|e| ("lead form", ConnectorError::transient(e.message)))?;
                return Ok(true);
            }
            // 3. The ad set: who sees it, where, from when to when.
            let Some(adset_id) = built.adset_id.clone() else {
                let page_id = |page| async move {
                    external_id(d, ws, page)
                        .await
                        .ok()
                        .flatten()
                        .ok_or_else(|| {
                            (
                                "ad set",
                                ConnectorError::permanent("the campaign's page has no id"),
                            )
                        })
                };
                let goal = match (&plan.result, &plan.destination) {
                    (_, Destination::LeadForm { page, .. }) => AdSetGoal::Leads {
                        page_id: page_id(*page).await?,
                    },
                    (_, Destination::Messages { page, apps }) => AdSetGoal::Conversations {
                        page_id: page_id(*page).await?,
                        apps: apps.clone(),
                    },
                    (
                        AdResult::Conversions,
                        Destination::Website {
                            conversion: Some(conversion),
                            ..
                        },
                    ) => AdSetGoal::Conversions {
                        pixel_id: conversion.pixel_id.trim().to_owned(),
                        event: conversion.event,
                    },
                    (AdResult::Reach, _) => AdSetGoal::Reach,
                    (AdResult::VideoViews, _) => AdSetGoal::ThruPlay,
                    (AdResult::PostEngagement, _) => AdSetGoal::PostEngagement,
                    _ => AdSetGoal::LinkClicks,
                };
                let spec = AdSetSpec {
                    name: format!("jeeta:{id}:adset"),
                    campaign_id,
                    goal,
                    audience: audience(&plan.audience),
                    placements: placements(&plan.placements),
                    start_at: c.start_at.max(now),
                    end_at: plan.end_at,
                    budget_minor: c.budget_minor,
                    keywords: plan.keywords.clone(),
                    options: adset_options(&plan, built.platform),
                };
                let made = found_or(&a, AdLevel::AdSet, &spec.name, || {
                    a.writer.create_adset(&a.credential, &a.public, &spec)
                })
                .await
                .map_err(|e| ("ad set", e))?;
                record(d, ws, id, now, "ads.campaign.built_adset", move |c| {
                    if let Some(b) = &mut c.built {
                        b.adset_id = Some(made);
                    }
                })
                .await
                .map_err(|e| ("ad set", ConnectorError::transient(e.message)))?;
                return Ok(true);
            };
            // 4. Each ad: its image where it shows one, its creative, the ad itself, paused.
            let shows_image = platform::rules(built.platform).image;
            for (n, made) in built.ads.iter().enumerate() {
                let Some(ad) = plan.ads.get(n) else { continue };
                if made.failed.is_some() {
                    continue;
                }
                current.store(n, std::sync::atomic::Ordering::Relaxed);
                if ad.format == AdFormat::Image
                    && shows_image
                    && !ad.material_ids.is_empty()
                    && made.image_hash.is_none()
                {
                    let hash = image(d, &c, &a, ad, n).await.map_err(|e| ("image", e))?;
                    set_ad(d, ws, id, now, n, move |x| x.image_hash = Some(hash)).await?;
                    return Ok(true);
                }
                let uploads = ad.uploads();
                if made.uploaded.len() < uploads.len() {
                    let k = made.uploaded.len();
                    let one = upload(d, &c, &a, uploads[k], n, k)
                        .await
                        .map_err(|e| ("media", e))?;
                    set_ad(d, ws, id, now, n, move |x| {
                        if x.uploaded.len() == k {
                            x.uploaded.push(one)
                        }
                    })
                    .await?;
                    return Ok(true);
                }
                if made.creative_id.is_some() && made.ad_id.is_some() {
                    continue;
                }
                // The creative as it stands now: the creative step makes it, and the ad step
                // carries it for a platform whose ad holds its own content.
                let spec = creative(d, &c, n).await.ok().flatten().ok_or_else(|| {
                    (
                        "creative",
                        ConnectorError::permanent(
                            "the ad's page, Instagram account or post has no id",
                        ),
                    )
                })?;
                if made.creative_id.is_none() {
                    let creative_id = found_or(&a, AdLevel::Creative, &spec.name, || {
                        a.writer.create_creative(&a.credential, &a.public, &spec)
                    })
                    .await
                    .map_err(|e| ("creative", e))?;
                    set_ad(d, ws, id, now, n, move |x| {
                        x.creative_id = Some(creative_id)
                    })
                    .await?;
                    return Ok(true);
                }
                if made.ad_id.is_none() {
                    let spec = AdSpec {
                        name: format!("jeeta:{id}:ad:{n}:{}", made.generation),
                        adset_id: adset_id.clone(),
                        creative_id: made.creative_id.clone().expect("checked above"),
                        creative: spec,
                    };
                    let ad_id = found_or(&a, AdLevel::Ad, &spec.name, || {
                        a.writer.create_ad(&a.credential, &a.public, &spec)
                    })
                    .await
                    .map_err(|e| ("ad", e))?;
                    // An ad added to a campaign that already runs starts with it.
                    let live = built.activated_at.is_some() && runs(&c, now) && !made.held;
                    if live {
                        a.status
                            .set_status(&a.credential, &ad_id, AdStatus::Active)
                            .await
                            .map_err(|e| ("ad", e))?;
                    }
                    set_ad(d, ws, id, now, n, move |x| {
                        x.ad_id = Some(ad_id);
                        x.status = BuiltAdStatus::InReview;
                    })
                    .await?;
                    return Ok(true);
                }
            }
            Ok(false)
        }
        .await;
        match step {
            Ok(true) => continue,
            Ok(false) => break,
            Err((step, e)) => {
                if failed(d, &c, now, a.provider, step, ad_at(&current), e).await? {
                    continue;
                }
                return Ok(());
            }
        }
    }
    activate(d, ws, id, now).await
}

/// Changes the `n`-th built ad of campaign `id`.
async fn set_ad(
    d: &Deps,
    ws: WorkspaceId,
    id: Uuid,
    now: OffsetDateTime,
    n: usize,
    change: impl FnOnce(&mut BuiltAd) + Send,
) -> Result<(), (&'static str, ConnectorError)> {
    record(d, ws, id, now, "ads.campaign.built_ad", move |c| {
        if let Some(ad) = c.built.as_mut().and_then(|b| b.ads.get_mut(n)) {
            change(ad);
        }
    })
    .await
    .map_err(|e| ("ad", ConnectorError::transient(e.message)))
}

/// What the ad set takes beyond its audience: narrower places, devices, a bid cap, hours and a
/// frequency cap.
/// The kind of campaign plan `p` builds on `platform`: only Google has more than one.
fn campaign_kind(p: &CampaignPlan, platform: AdsPlatform) -> CampaignKind {
    match (platform, p.campaign_type()) {
        (AdsPlatform::Google, PlanCampaignType::DemandGen) => CampaignKind::DemandGen,
        (AdsPlatform::Google, PlanCampaignType::PerformanceMax) => CampaignKind::PerformanceMax,
        _ => CampaignKind::Standard,
    }
}

fn adset_options(p: &CampaignPlan, platform: AdsPlatform) -> AdSetOptions {
    let (positions, devices) = match &p.placements {
        PlanPlacements::Platforms {
            positions, devices, ..
        } => (
            positions
                .iter()
                .filter_map(|name| {
                    platform::META_POSITIONS
                        .iter()
                        .find(|(n, ..)| n == name)
                        .map(|(_, of, position)| AdPosition {
                            platform: ad_platform(of),
                            position: (*position).to_owned(),
                        })
                })
                .collect(),
            devices.clone(),
        ),
        PlanPlacements::Automatic => (Vec::new(), Vec::new()),
    };
    AdSetOptions {
        kind: campaign_kind(p, platform),
        ad_format: p.ads.first().map(|ad| ad.format),
        positions,
        devices,
        bid_amount_minor: p.bid.as_ref().and_then(|b| b.amount_minor),
        schedule: p
            .schedule
            .iter()
            .map(|h| AdHours {
                days: h.days.clone(),
                start_minute: h.start_minute,
                end_minute: h.end_minute,
            })
            .collect(),
        frequency: p
            .frequency
            .as_ref()
            .map(|f| (f.max_impressions, f.every_days)),
    }
}

fn ad_platform(name: &str) -> AdPlatform {
    match name {
        "instagram" => AdPlatform::Instagram,
        "messenger" => AdPlatform::Messenger,
        "audience_network" => AdPlatform::AudienceNetwork,
        "threads" => AdPlatform::Threads,
        "tiktok" => AdPlatform::Tiktok,
        "pangle" => AdPlatform::Pangle,
        "global_app_bundle" => AdPlatform::GlobalAppBundle,
        "linkedin" => AdPlatform::Linkedin,
        "linkedin_audience_network" => AdPlatform::LinkedinAudienceNetwork,
        "youtube_in_stream" => AdPlatform::YoutubeInStream,
        "youtube_in_feed" => AdPlatform::YoutubeInFeed,
        "youtube_shorts" => AdPlatform::YoutubeShorts,
        "discover" => AdPlatform::Discover,
        "gmail" => AdPlatform::Gmail,
        "display" => AdPlatform::Display,
        "maps" => AdPlatform::Maps,
        _ => AdPlatform::Facebook,
    }
}

fn audience(a: &PlanAudience) -> AdAudience {
    AdAudience {
        countries: a.countries.clone(),
        regions: a.regions.clone(),
        cities: a.cities.clone(),
        age_min: a.age_min,
        age_max: a.age_max,
        genders: a
            .genders
            .iter()
            .map(|g| {
                if *g == 2 {
                    AdGender::Female
                } else {
                    AdGender::Male
                }
            })
            .collect(),
        interests: a
            .interests
            .iter()
            .map(|i| AdInterest {
                id: i.id.clone(),
                name: i.name.clone(),
            })
            .collect(),
        broad: a.broad,
        more: AdAudienceMore {
            locales: a.locales.clone(),
            places: a
                .places
                .iter()
                .filter_map(|p| {
                    let e6 = |v: &str| {
                        v.trim()
                            .parse::<f64>()
                            .ok()
                            .map(|v| (v * 1_000_000.0).round() as i32)
                    };
                    Some(AdPlace {
                        latitude_e6: e6(&p.latitude)?,
                        longitude_e6: e6(&p.longitude)?,
                        radius_km: p.radius_km,
                    })
                })
                .collect(),
            zips: a.zips.clone(),
            excluded_regions: a.excluded_regions.clone(),
            excluded_cities: a.excluded_cities.clone(),
            behaviors: interests(&a.behaviors),
            excluded_interests: interests(&a.excluded_interests),
            custom_audiences: a.custom_audiences.clone(),
            excluded_custom_audiences: a.excluded_custom_audiences.clone(),
        },
    }
}

fn interests(list: &[PlanInterest]) -> Vec<AdInterest> {
    list.iter()
        .map(|i| AdInterest {
            id: i.id.clone(),
            name: i.name.clone(),
        })
        .collect()
}

fn placements(p: &PlanPlacements) -> AdPlacements {
    match p {
        PlanPlacements::Automatic => AdPlacements::Automatic,
        PlanPlacements::Platforms { platforms, .. } => {
            AdPlacements::Platforms(platforms.iter().map(|x| ad_platform(x)).collect())
        }
    }
}

/// The image of the plan's `n`-th ad, uploaded to the ad account: its hash there.
async fn image(
    d: &Deps,
    c: &AdCampaign,
    a: &Account,
    ad: &PlanAd,
    n: usize,
) -> Result<String, ConnectorError> {
    let gone = || ConnectorError::permanent("the ad's image is not in the library any more");
    let material = {
        let mut r = d
            .uow
            .tenant(c.workspace_id)
            .await
            .map_err(|e| ConnectorError::transient(e.message))?;
        let id = ad.material_ids.first().copied().ok_or_else(gone)?;
        r.studio_materials()
            .get_material(id)
            .await
            .map_err(|e| ConnectorError::transient(e.message))?
            .filter(|m| m.erased_at.is_none())
            .ok_or_else(gone)?
    };
    let file = d
        .files
        .read(c.workspace_id, material.file_id)
        .await
        .map_err(|_| gone())?;
    a.writer
        .upload_image(
            &a.credential,
            &a.public,
            &file.bytes,
            &format!("jeeta-{}-{n}", c.id),
        )
        .await
}

/// Material `material` of the plan's `n`-th ad, the `k`-th of its uploads, sent to the ad
/// account: an image's hash, or [`VIDEO`] and a video's id (the provider fetches a video from a
/// signed address of the file store).
async fn upload(
    d: &Deps,
    c: &AdCampaign,
    a: &Account,
    material: jt_studio::MaterialId,
    n: usize,
    k: usize,
) -> Result<String, ConnectorError> {
    let gone = || ConnectorError::permanent("the ad's material is not in the library any more");
    let material = {
        let mut r = d
            .uow
            .tenant(c.workspace_id)
            .await
            .map_err(|e| ConnectorError::transient(e.message))?;
        r.studio_materials()
            .get_material(material)
            .await
            .map_err(|e| ConnectorError::transient(e.message))?
            .filter(|m| m.erased_at.is_none())
            .ok_or_else(gone)?
    };
    let name = format!("jeeta-{}-{n}-{k}", c.id);
    if material
        .mime
        .trim()
        .to_ascii_lowercase()
        .starts_with("video/")
    {
        let by_bytes = c
            .built
            .as_ref()
            .is_some_and(|b| platform::rules(b.platform).video_by_bytes);
        if by_bytes {
            let file = d
                .files
                .read(c.workspace_id, material.file_id)
                .await
                .map_err(|_| gone())?;
            let id = a
                .writer
                .upload_video_file(&a.credential, &a.public, &file.bytes, &name)
                .await?;
            return Ok(format!("{VIDEO}{id}"));
        }
        let url = d
            .files
            .provider_url(
                c.workspace_id,
                material.file_id,
                d.clock.now() + materials::files::PROVIDER_URL_LIFETIME,
            )
            .await
            .map_err(|_| gone())?;
        let id = a
            .writer
            .upload_video(&a.credential, &a.public, &url, &name)
            .await?;
        return Ok(format!("{VIDEO}{id}"));
    }
    let file = d
        .files
        .read(c.workspace_id, material.file_id)
        .await
        .map_err(|_| gone())?;
    a.writer
        .upload_image(&a.credential, &a.public, &file.bytes, &name)
        .await
}

/// The campaign's lead form, made on its page with the page's own credential.
#[allow(clippy::too_many_arguments)]
async fn lead_form(
    d: &Deps,
    c: &AdCampaign,
    page: jt_capability::CapabilityId,
    name: &str,
    questions: &[String],
    privacy_policy_url: &str,
    thank_you_url: &str,
    plan: &CampaignPlan,
) -> Result<String, ConnectorError> {
    let unusable = || ConnectorError::permanent("the form's page cannot be used");
    let transient = |e: AppError| ConnectorError::transient(e.message);
    let (capability, sealed) = {
        let mut r = d.uow.tenant(c.workspace_id).await.map_err(transient)?;
        let capability = r
            .capabilities()
            .find(page)
            .await
            .map_err(transient)?
            .ok_or_else(unusable)?;
        let sealed = r
            .capabilities()
            .read_sealed(page)
            .await
            .map_err(transient)?
            .ok_or_else(unusable)?;
        (capability, sealed)
    };
    let writer = provider_for_kind(&capability.kind_key)
        .and_then(|p| d.connectors.ad_campaigns(p))
        .ok_or_else(unusable)?;
    let credential = open_credential(d, c.workspace_id, &sealed).map_err(|_| unusable())?;
    let parse = |url: &str| url.parse::<url::Url>().map_err(|_| unusable());
    let spec = LeadFormSpec {
        // A form's name is unique on its page: the campaign's id keeps it so.
        name: format!("{name} · {}", &c.id.simple().to_string()[..8]),
        questions: questions
            .iter()
            .map(|q| match q.as_str() {
                "EMAIL" => LeadQuestion::Email,
                "PHONE" => LeadQuestion::Phone,
                _ => LeadQuestion::FullName,
            })
            .collect(),
        privacy_policy_url: parse(privacy_policy_url)?,
        thank_you_url: parse(thank_you_url)?,
        locale: if plan.audience.countries.iter().any(|c| c == "TR") {
            "tr_TR".into()
        } else {
            "en_US".into()
        },
    };
    writer
        .create_lead_form(&credential, &adapter_public(&capability), &spec)
        .await
}

/// Activates what was built, once and only when the money still holds: the campaign's unspent
/// budget against every limit, with nobody having stopped the spending (P4). Stopped, or over a
/// limit, it stays paused; the next run asks again.
pub(crate) async fn activate(
    d: &Deps,
    ws: WorkspaceId,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let c = {
        let mut r = d.uow.tenant(ws).await?;
        match r.ads().get_campaign(id).await? {
            Some(c) => c,
            None => return Ok(()),
        }
    };
    let Some(built) = c.built.clone() else {
        return Ok(());
    };
    if built.activated_at.is_some() || !built.complete() || !runs(&c, now) {
        return Ok(());
    }
    let Some(a) = account(d, &c).await? else {
        return Ok(());
    };
    {
        let mut r = d.uow.tenant(ws).await?;
        let held = load(r.as_mut(), id, None).await?;
        if check_money(
            r.as_mut(),
            id,
            held.committed_minor(now),
            Some(&a.capability),
            now,
        )
        .await
        .is_err()
        {
            return Ok(());
        }
    }
    let mut ids: Vec<String> = built
        .ads
        .iter()
        .filter(|ad| !ad.held)
        .filter_map(|ad| ad.ad_id.clone())
        .collect();
    ids.extend(built.adset_id.clone());
    ids.extend(built.campaign_id.clone());
    // The ads first, the campaign last: nothing runs until the last switch.
    for entity in &ids {
        if let Err(e) = a
            .status
            .set_status(&a.credential, entity, AdStatus::Active)
            .await
        {
            failed(d, &c, now, a.provider, "activation", None, e).await?;
            return Ok(());
        }
    }
    record(d, ws, id, now, "ads.campaign.activated", move |c| {
        if let Some(b) = &mut c.built {
            b.activated_at = Some(now);
            b.provider_paused = false;
        }
    })
    .await
}

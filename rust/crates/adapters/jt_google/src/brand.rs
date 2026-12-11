//! Google's brand campaigns: Demand Gen (YouTube in-stream, in-feed and Shorts, Discover,
//! Gmail, the Display Network and Maps) and Performance Max. Both run on a total budget Google
//! never exceeds, like a search campaign; both carry a business name, a logo and images uploaded
//! as image assets, and a video is sent to YouTube through Google Ads itself.
//!
//! | Step | Call |
//! |---|---|
//! | an image | `googleAds:mutate`: an image asset (`imageAsset.data`, base64) |
//! | a video | `POST /resumable/upload/v26/customers/{id}/youTubeVideoUploads:create` (`x-goog-upload-command: start`), then the bytes to the session's address (`upload, finalize`): a `youTubeVideoUploads` resource; its YouTube id is read once YouTube has processed it |
//! | the campaign | one `googleAds:mutate`: the total budget and the campaign (`DEMAND_GEN` or `PERFORMANCE_MAX`, `PAUSED`; Maximize clicks, `targetSpend`, or Maximize conversions) |
//! | Demand Gen's ad group | one `googleAds:mutate`: the ad group (no type; its channel controls from the placements) and one location criterion per country on it |
//! | Performance Max's "ad set" | one location criterion per country on the campaign: the campaign stands for its ad set |
//! | a Demand Gen ad | the ad group ad (`PAUSED`, named): a multi-asset ad, a carousel (its cards made as card assets in the same transaction) or a video responsive ad (its YouTube video asset made in the same transaction) |
//! | a Performance Max ad | one `googleAds:mutate`: the text assets, the asset group (`PAUSED`, named) and every asset's link to it |
//!
//! Nothing here has been run against Google.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jt_app::ports::connectors::{
    AdObjective, AdPlacements, AdPlatform, AdSetGoal, AdSetSpec, AdSpec, CallToAction,
    CampaignKind, CampaignSpec, CreativeAction, CreativeFormat, CreativeSpec,
};
use jt_connector::{ConnectorError, Credential};
use jt_outbound::Method;
use serde_json::{Value, json};

use crate::GoogleConnector;
use crate::campaigns::{Entity, countries, exponent, local_day, made, micros, owned, plain_name};
use crate::client::{Auth, Body, Endpoint, join, missing, text};

/// The largest image asset Google takes (5,120 KB).
const MAX_IMAGE_BYTES: usize = 5_120 * 1024;

/// The largest video sent through Google Ads to YouTube (256 GB is YouTube's; the file store's
/// own limit comes first): 4 GB here.
const MAX_VIDEO_BYTES: usize = 4 << 30;

/// How an image is shown, by its shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// 1.91:1.
    Landscape,
    /// 1:1.
    Square,
    /// 4:5.
    Portrait,
    /// 9:16.
    TallPortrait,
}

/// The shape of a `width` × `height` image within Google's 1%; `None` for any other.
pub(crate) fn shape(width: i64, height: i64) -> Option<Shape> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let ratio = width as f64 / height as f64;
    [
        (1.91, Shape::Landscape),
        (1.0, Shape::Square),
        (0.8, Shape::Portrait),
        (9.0 / 16.0, Shape::TallPortrait),
    ]
    .into_iter()
    .find(|(want, _)| ((ratio - want) / want).abs() <= 0.01)
    .map(|(_, shape)| shape)
}

/// The type of an image Google takes, by its first bytes.
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

/// The ad's image as an image asset of the account: its resource name.
pub(crate) async fn upload_image(
    c: &GoogleConnector,
    cred: &Credential,
    customer: &str,
    bytes: &[u8],
    name: &str,
) -> Result<String, ConnectorError> {
    if image_type(bytes).is_none() {
        return Err(ConnectorError::permanent(
            "a Google ad image is a JPG, a PNG or a GIF",
        ));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(ConnectorError::permanent(
            "a Google ad image is at most 5,120 KB",
        ));
    }
    let token = c.access_token(cred).await?;
    let answer = c
        .mutate(
            &token,
            customer,
            vec![json!({"assetOperation": {"create": {
                "name": name,
                "type": "IMAGE",
                "imageAsset": {"data": STANDARD.encode(bytes)},
            }}})],
        )
        .await?;
    let asset = made(&answer, "assetResult")?;
    owned(&asset, Entity::Asset, customer)
        .map_err(|_| ConnectorError::unknown("Google's answer names an unexpected asset"))?;
    Ok(asset)
}

/// The ad's video, sent to YouTube through Google Ads (unlisted, on the channel Google manages
/// for the account): the upload's resource name. YouTube processes it afterwards; the ad step
/// reads its YouTube id once it is processed.
pub(crate) async fn upload_video(
    c: &GoogleConnector,
    cred: &Credential,
    customer: &str,
    bytes: &[u8],
    name: &str,
) -> Result<String, ConnectorError> {
    if bytes.is_empty() || bytes.len() > MAX_VIDEO_BYTES {
        return Err(ConnectorError::permanent(
            "a video sent to YouTube through Google is at most 4 GB",
        ));
    }
    let token = c.access_token(cred).await?;
    let mut start = join(
        &c.api_base(),
        &[
            "resumable",
            "upload",
            crate::API_VERSION,
            "customers",
            customer,
            "youTubeVideoUploads:create",
        ],
    );
    let path = start.path().replace("%3A", ":");
    start.set_path(&path);
    let title: String = name
        .chars()
        .filter(|c| !matches!(c, '<' | '>'))
        .take(100)
        .collect();
    let (_, session) = c
        .call_with(
            Method::POST,
            start,
            Auth::Bearer(&token),
            &Body::Json(json!({
                "customerId": customer,
                "youTubeVideoUpload": {"videoTitle": title, "videoPrivacy": "UNLISTED"},
            })),
            Endpoint::Write,
            &[
                ("x-goog-upload-protocol", "resumable".to_owned()),
                ("x-goog-upload-command", "start".to_owned()),
                (
                    "x-goog-upload-header-content-length",
                    bytes.len().to_string(),
                ),
            ],
            Some("x-goog-upload-url"),
        )
        .await?;
    let session = session
        .and_then(|url| url::Url::parse(&url).ok())
        // The bytes go to Google's own API host and nowhere else.
        .filter(|url| url.host_str() == c.api_base().host_str())
        .ok_or_else(|| ConnectorError::unknown("Google's answer names no upload address"))?;
    let (answer, _) = c
        .call_with(
            Method::PUT,
            session,
            Auth::Bearer(&token),
            &Body::Bytes(bytes),
            Endpoint::Write,
            &[
                ("x-goog-upload-command", "upload, finalize".to_owned()),
                ("x-goog-upload-offset", "0".to_owned()),
            ],
            None,
        )
        .await?;
    let upload = text(&answer["resourceName"])
        .ok_or_else(|| ConnectorError::unknown("Google's answer names no video upload"))?;
    owned(&upload, Entity::VideoUpload, customer)
        .map_err(|_| ConnectorError::unknown("Google's answer names an unexpected upload"))?;
    Ok(upload)
}

/// The campaign: the total budget and a Demand Gen or Performance Max campaign on it.
pub(crate) async fn create_campaign(
    c: &GoogleConnector,
    cred: &Credential,
    customer: &str,
    spec: &CampaignSpec,
) -> Result<String, ConnectorError> {
    let (channel, bidding) = match (spec.kind, spec.objective) {
        (CampaignKind::DemandGen, AdObjective::Traffic) => ("DEMAND_GEN", "targetSpend"),
        (CampaignKind::DemandGen, AdObjective::Sales(_)) => ("DEMAND_GEN", "maximizeConversions"),
        (CampaignKind::PerformanceMax, AdObjective::Sales(_)) => {
            ("PERFORMANCE_MAX", "maximizeConversions")
        }
        (CampaignKind::PerformanceMax, _) => {
            return Err(ConnectorError::permanent(
                "a Performance Max campaign brings conversions only",
            ));
        }
        _ => {
            return Err(ConnectorError::permanent(
                "a Demand Gen campaign brings visits or conversions",
            ));
        }
    };
    if spec.end_at <= spec.start_at {
        return Err(ConnectorError::permanent(
            "the campaign ends before it starts",
        ));
    }
    plain_name(&spec.name)?;
    let token = c.access_token(cred).await?;
    let facts = c.customer(&token, customer).await?;
    let total = micros(spec.lifetime_budget_minor, exponent(&facts.currency)?)?;
    let start = local_day(&facts.time_zone, spec.start_at)?;
    let end = local_day(&facts.time_zone, spec.end_at)?;
    let budget = format!("customers/{customer}/campaignBudgets/-1");
    let mut campaign = json!({
        "name": spec.name,
        "status": "PAUSED",
        "advertisingChannelType": channel,
        "campaignBudget": budget,
        bidding: {},
        "startDateTime": format!("{start} 00:00:00"),
        "endDateTime": format!("{end} 23:59:59"),
        "containsEuPoliticalAdvertising": "DOES_NOT_CONTAIN_EU_POLITICAL_ADVERTISING",
    });
    if spec.kind == CampaignKind::PerformanceMax {
        // The business name and the logo go on the asset group, as the plan's ad carries them.
        campaign["brandGuidelinesEnabled"] = json!(false);
        campaign["geoTargetTypeSetting"] = json!({"positiveGeoTargetType": "PRESENCE"});
    }
    let answer = c
        .mutate(
            &token,
            customer,
            vec![
                json!({"campaignBudgetOperation": {"create": {
                    "resourceName": budget,
                    "period": "CUSTOM_PERIOD",
                    "totalAmountMicros": total.to_string(),
                    "explicitlyShared": false,
                    "deliveryMethod": "STANDARD",
                }}}),
                json!({"campaignOperation": {"create": campaign}}),
            ],
        )
        .await?;
    let made = made(&answer, "campaignResult")?;
    owned(&made, Entity::Campaign, customer)
        .map_err(|_| ConnectorError::unknown("Google's answer names an unexpected campaign"))?;
    Ok(made)
}

/// Demand Gen's channels the placements name; `None` for all of them.
fn channels(placements: &AdPlacements) -> Option<Value> {
    let AdPlacements::Platforms(list) = placements else {
        return None;
    };
    let on = |p: AdPlatform| list.contains(&p);
    Some(json!({
        "youtubeInStream": on(AdPlatform::YoutubeInStream),
        "youtubeInFeed": on(AdPlatform::YoutubeInFeed),
        "youtubeShorts": on(AdPlatform::YoutubeShorts),
        "discover": on(AdPlatform::Discover),
        "gmail": on(AdPlatform::Gmail),
        "display": on(AdPlatform::Display),
        "maps": on(AdPlatform::Maps),
    }))
}

/// Demand Gen's ad group with its countries, or Performance Max's countries on the campaign
/// (which then stands for its ad set).
pub(crate) async fn create_adset(
    c: &GoogleConnector,
    cred: &Credential,
    customer: &str,
    campaign: &str,
    spec: &AdSetSpec,
) -> Result<String, ConnectorError> {
    if !matches!(
        spec.goal,
        AdSetGoal::LinkClicks | AdSetGoal::Conversions { .. }
    ) {
        return Err(ConnectorError::permanent(
            "a Google brand campaign brings visits or conversions",
        ));
    }
    if !spec.keywords.is_empty() {
        return Err(ConnectorError::permanent(
            "only a search campaign answers searches",
        ));
    }
    plain_name(&spec.name)?;
    let token = c.access_token(cred).await?;
    let targets = countries(c, &token, customer, &spec.audience.countries).await?;
    if spec.options.kind == CampaignKind::PerformanceMax {
        if spec.placements != AdPlacements::Automatic {
            return Err(ConnectorError::permanent(
                "Performance Max places its ads itself",
            ));
        }
        // Only what is not there yet: the step may be run again after a lost answer.
        let rows = c
            .search(
                &token,
                customer,
                &format!(
                    "SELECT campaign_criterion.location.geo_target_constant FROM \
                     campaign_criterion WHERE campaign.resource_name = '{campaign}' AND \
                     campaign_criterion.type = 'LOCATION'"
                ),
            )
            .await?;
        let held: Vec<String> = rows
            .iter()
            .filter_map(|row| text(&row["campaignCriterion"]["location"]["geoTargetConstant"]))
            .collect();
        let operations: Vec<Value> = targets
            .iter()
            .filter(|target| !held.contains(target))
            .map(|target| {
                json!({"campaignCriterionOperation": {"create": {
                    "campaign": campaign,
                    "location": {"geoTargetConstant": target},
                }}})
            })
            .collect();
        if !operations.is_empty() {
            c.mutate(&token, customer, operations).await?;
        }
        return Ok(campaign.to_owned());
    }
    let group = format!("customers/{customer}/adGroups/-1");
    let mut ad_group = json!({
        "resourceName": group,
        "name": spec.name,
        "campaign": campaign,
        "status": "PAUSED",
    });
    if let Some(selected) = channels(&spec.placements) {
        ad_group["demandGenAdGroupSettings"] =
            json!({"channelControls": {"selectedChannels": selected}});
    }
    let mut operations = vec![json!({"adGroupOperation": {"create": ad_group}})];
    // A Demand Gen campaign's countries are its ad group's, in the same transaction.
    operations.extend(targets.iter().map(|target| {
        json!({"adGroupCriterionOperation": {"create": {
            "adGroup": group,
            "location": {"geoTargetConstant": target},
        }}})
    }));
    let answer = c.mutate(&token, customer, operations).await?;
    let made = made(&answer, "adGroupResult")?;
    owned(&made, Entity::AdGroup, customer)
        .map_err(|_| ConnectorError::unknown("Google's answer names an unexpected ad group"))?;
    Ok(made)
}

/// What a Demand Gen ad's button says.
fn button(cta: Option<CallToAction>) -> Option<&'static str> {
    Some(match cta? {
        CallToAction::LearnMore => "Learn more",
        CallToAction::SignUp => "Sign up",
        CallToAction::ShopNow => "Shop now",
        CallToAction::ContactUs => "Contact us",
        CallToAction::GetQuote => "Get quote",
        CallToAction::Subscribe => "Subscribe",
        CallToAction::ApplyNow => "Apply now",
        CallToAction::BookNow => "Book now",
        CallToAction::Download => "Download",
        _ => return None,
    })
}

/// A brand ad's address, business name and logo; `Permanent` for one Google cannot show.
fn basics(spec: &CreativeSpec) -> Result<(String, String, String), ConnectorError> {
    let CreativeAction::Link { url } = &spec.action else {
        return Err(ConnectorError::permanent("a Google ad leads to a website"));
    };
    let name = spec
        .brand
        .business_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 25)
        .ok_or_else(|| {
            ConnectorError::permanent("a Google brand ad's business name is 1 to 25 characters")
        })?;
    let logo = spec
        .brand
        .logo
        .clone()
        .ok_or_else(|| ConnectorError::permanent("a Google brand ad needs its logo"))?;
    Ok((url.to_string(), name.to_owned(), logo))
}

/// Checks a brand creative before anything is sent (the creative step: there is no creative
/// object of its own).
pub(crate) fn check(spec: &CreativeSpec) -> Result<(), ConnectorError> {
    basics(spec)?;
    match &spec.format {
        CreativeFormat::Image if spec.image.is_none() => Err(ConnectorError::permanent(
            "a Google brand ad needs its images",
        )),
        CreativeFormat::ExistingPost { .. } => Err(ConnectorError::permanent(
            "a Google ad does not run a published post",
        )),
        _ => Ok(()),
    }
}

/// The shape of each image asset of `assets`, read from Google.
async fn shapes(
    c: &GoogleConnector,
    token: &str,
    customer: &str,
    assets: &[String],
) -> Result<Vec<Shape>, ConnectorError> {
    for asset in assets {
        owned(asset, Entity::Asset, customer)?;
    }
    let list = assets
        .iter()
        .map(|a| format!("'{a}'"))
        .collect::<Vec<_>>()
        .join(", ");
    let rows = c
        .search(
            token,
            customer,
            &format!(
                "SELECT asset.resource_name, asset.image_asset.full_size.width_pixels, \
                 asset.image_asset.full_size.height_pixels FROM asset WHERE \
                 asset.resource_name IN ({list})"
            ),
        )
        .await?;
    assets
        .iter()
        .map(|asset| {
            let row = rows
                .iter()
                .find(|row| text(&row["asset"]["resourceName"]).as_deref() == Some(asset))
                .ok_or_else(|| missing("image asset"))?;
            let size = &row["asset"]["imageAsset"]["fullSize"];
            let (w, h) = (
                crate::client::int(&size["widthPixels"]).unwrap_or(0),
                crate::client::int(&size["heightPixels"]).unwrap_or(0),
            );
            shape(w, h).ok_or_else(|| {
                ConnectorError::permanent(format!(
                    "a Google ad image is 1.91:1, 1:1, 4:5 or 9:16; this one is {w}x{h}"
                ))
            })
        })
        .collect()
}

/// The YouTube id of the video upload `upload` once YouTube has processed it.
async fn youtube_id(
    c: &GoogleConnector,
    token: &str,
    customer: &str,
    upload: &str,
) -> Result<String, ConnectorError> {
    owned(upload, Entity::VideoUpload, customer)?;
    let rows = c
        .search(
            token,
            customer,
            &format!(
                "SELECT you_tube_video_upload.video_id, you_tube_video_upload.state FROM \
                 you_tube_video_upload WHERE you_tube_video_upload.resource_name = '{upload}'"
            ),
        )
        .await?;
    let row = rows.first().ok_or_else(|| missing("video upload"))?;
    let video = &row["youTubeVideoUpload"];
    match video["state"].as_str().unwrap_or_default() {
        "PROCESSED" => text(&video["videoId"])
            .filter(|id| {
                id.len() == 11
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            })
            .ok_or_else(|| missing("YouTube video id")),
        "PENDING" | "UPLOADED" => Err(ConnectorError::transient(
            "YouTube is still processing the video; the ad is made once it is done",
        )),
        other => Err(ConnectorError::permanent(format!(
            "YouTube did not take the video ({other})"
        ))),
    }
}

/// `{asset}` links for asset resource names.
fn links(assets: &[String]) -> Vec<Value> {
    assets.iter().map(|a| json!({ "asset": a })).collect()
}

/// `{text}` assets for texts, trimmed, empty ones left out.
fn texts(list: &[String]) -> Vec<Value> {
    list.iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .map(|t| json!({ "text": t }))
        .collect()
}

/// An ad: a Demand Gen ad in the ad group, or a Performance Max asset group in the campaign the
/// ad set id names.
pub(crate) async fn create_ad(
    c: &GoogleConnector,
    cred: &Credential,
    customer: &str,
    spec: &AdSpec,
) -> Result<String, ConnectorError> {
    let (url, business, logo) = basics(&spec.creative)?;
    plain_name(&spec.name)?;
    owned(&logo, Entity::Asset, customer)?;
    let token = c.access_token(cred).await?;
    let creative = &spec.creative;
    let images: Vec<String> = creative
        .image
        .iter()
        .chain(&creative.brand.images)
        .cloned()
        .collect();
    if let Ok(campaign) = owned(&spec.adset_id, Entity::Campaign, customer) {
        return asset_group(
            c, &token, customer, campaign, spec, &url, &business, &logo, &images,
        )
        .await;
    }
    let group = owned(&spec.adset_id, Entity::AdGroup, customer)?;
    // An ad is named: one made before a lost answer is found by its name and adopted.
    let rows = c
        .search(
            &token,
            customer,
            &format!(
                "SELECT ad_group_ad.resource_name FROM ad_group_ad WHERE ad_group.resource_name \
                 = '{group}' AND ad_group_ad.ad.name = '{}' AND ad_group_ad.status != 'REMOVED'",
                spec.name
            ),
        )
        .await?;
    if let Some(found) = rows
        .first()
        .and_then(|row| text(&row["adGroupAd"]["resourceName"]))
    {
        owned(&found, Entity::Ad, customer)?;
        return Ok(found);
    }
    let cta = button(creative.call_to_action);
    let mut operations = Vec::new();
    let ad = match &creative.format {
        CreativeFormat::Image => {
            let shaped = shapes(c, &token, customer, &images).await?;
            let pick = |want: Shape| -> Vec<String> {
                images
                    .iter()
                    .zip(&shaped)
                    .filter(|(_, s)| **s == want)
                    .map(|(a, _)| a.clone())
                    .collect()
            };
            let (landscape, square) = (pick(Shape::Landscape), pick(Shape::Square));
            if landscape.is_empty() && square.is_empty() {
                return Err(ConnectorError::permanent(
                    "a Demand Gen ad needs a 1.91:1 or a 1:1 image",
                ));
            }
            let mut info = json!({
                "businessName": business,
                "marketingImages": links(&landscape),
                "squareMarketingImages": links(&square),
                "portraitMarketingImages": links(&pick(Shape::Portrait)),
                "tallPortraitMarketingImages": links(&pick(Shape::TallPortrait)),
                "logoImages": links(std::slice::from_ref(&logo)),
                "headlines": texts(&creative.headlines),
                "descriptions": texts(&creative.descriptions),
            });
            if let Some(cta) = cta {
                info["callToActionText"] = json!(cta);
            }
            json!({"demandGenMultiAssetAd": info})
        }
        CreativeFormat::Carousel { cards } => {
            let card_images: Vec<String> = cards
                .iter()
                .map(|card| {
                    card.image.clone().ok_or_else(|| {
                        ConnectorError::permanent("a Google carousel card is an image")
                    })
                })
                .collect::<Result<_, _>>()?;
            let shaped = shapes(c, &token, customer, &card_images).await?;
            let mut made_cards = Vec::new();
            for (n, ((card, image), shape)) in
                cards.iter().zip(&card_images).zip(&shaped).enumerate()
            {
                let field = match shape {
                    Shape::Landscape => "marketingImageAsset",
                    Shape::Square => "squareMarketingImageAsset",
                    Shape::Portrait => "portraitMarketingImageAsset",
                    Shape::TallPortrait => {
                        return Err(ConnectorError::permanent(
                            "a Google carousel card's image is 1.91:1, 1:1 or 4:5",
                        ));
                    }
                };
                let temp = format!("customers/{customer}/assets/-{}", n + 1);
                let mut card_asset = json!({"headline": card.headline.trim(), field: image});
                if let Some(cta) = cta {
                    card_asset["callToActionText"] = json!(cta);
                }
                operations.push(json!({"assetOperation": {"create": {
                    "resourceName": temp,
                    "name": format!("{}:card:{n}", spec.name),
                    "finalUrls": [url],
                    "demandGenCarouselCardAsset": card_asset,
                }}}));
                made_cards.push(json!({ "asset": temp }));
            }
            let mut info = json!({
                "businessName": business,
                "logoImage": {"asset": logo},
                "headline": {"text": creative.headline.trim()},
                "description": {"text": creative.description.as_deref().unwrap_or_default().trim()},
                "carouselCards": made_cards,
            });
            if let Some(cta) = cta {
                info["callToActionText"] = json!(cta);
            }
            json!({"demandGenCarouselAd": info})
        }
        CreativeFormat::Video { video, .. } => {
            let id = youtube_id(c, &token, customer, video).await?;
            let temp = format!("customers/{customer}/assets/-1");
            operations.push(json!({"assetOperation": {"create": {
                "resourceName": temp,
                "name": format!("{}:video", spec.name),
                "youtubeVideoAsset": {"youtubeVideoId": id},
            }}}));
            json!({"demandGenVideoResponsiveAd": {
                "videos": [{"asset": temp}],
                "logoImages": [{"asset": logo}],
                "businessName": {"text": business},
                "headlines": texts(&creative.headlines),
                "longHeadlines": texts(&creative.brand.long_headlines),
                "descriptions": texts(&creative.descriptions),
            }})
        }
        CreativeFormat::ExistingPost { .. } => {
            return Err(ConnectorError::permanent(
                "a Google ad does not run a published post",
            ));
        }
    };
    let mut body = json!({"name": spec.name, "finalUrls": [url]});
    if let (Some(fields), Some(ad)) = (body.as_object_mut(), ad.as_object()) {
        fields.extend(ad.clone());
    }
    operations.push(json!({"adGroupAdOperation": {"create": {
        "adGroup": group,
        "status": "PAUSED",
        "ad": body,
    }}}));
    let answer = c.mutate(&token, customer, operations).await?;
    let made = made(&answer, "adGroupAdResult")?;
    owned(&made, Entity::Ad, customer)
        .map_err(|_| ConnectorError::unknown("Google's answer names an unexpected ad"))?;
    Ok(made)
}

/// A Performance Max asset group: its texts as text assets, its images, its logo and its
/// business name linked to it, all in one transaction.
#[allow(clippy::too_many_arguments)]
async fn asset_group(
    c: &GoogleConnector,
    token: &str,
    customer: &str,
    campaign: &str,
    spec: &AdSpec,
    url: &str,
    business: &str,
    logo: &str,
    images: &[String],
) -> Result<String, ConnectorError> {
    let rows = c
        .search(
            token,
            customer,
            &format!(
                "SELECT asset_group.resource_name FROM asset_group WHERE campaign.resource_name \
                 = '{campaign}' AND asset_group.name = '{}' AND asset_group.status != 'REMOVED'",
                spec.name
            ),
        )
        .await?;
    if let Some(found) = rows
        .first()
        .and_then(|row| text(&row["assetGroup"]["resourceName"]))
    {
        owned(&found, Entity::AssetGroup, customer)?;
        return Ok(found);
    }
    let shaped = shapes(c, token, customer, images).await?;
    if !shaped.contains(&Shape::Landscape) || !shaped.contains(&Shape::Square) {
        return Err(ConnectorError::permanent(
            "a Performance Max asset group needs a 1.91:1 and a 1:1 image",
        ));
    }
    let creative = &spec.creative;
    let group = format!("customers/{customer}/assetGroups/-1");
    let mut operations = vec![json!({"assetGroupOperation": {"create": {
        "resourceName": group,
        "name": spec.name,
        "campaign": campaign,
        "finalUrls": [url],
        "status": "PAUSED",
    }}})];
    let mut next = 2;
    let link = |operations: &mut Vec<Value>, asset: String, field: &str| {
        operations.push(json!({"assetGroupAssetOperation": {"create": {
            "assetGroup": group,
            "asset": asset,
            "fieldType": field,
        }}}));
    };
    let mut text_asset = |operations: &mut Vec<Value>, value: &str| -> String {
        let temp = format!("customers/{customer}/assets/-{next}");
        next += 1;
        operations.push(json!({"assetOperation": {"create": {
            "resourceName": temp,
            "textAsset": {"text": value.trim()},
        }}}));
        temp
    };
    let mut texts_of = Vec::new();
    for (list, field) in [
        (&creative.headlines, "HEADLINE"),
        (&creative.brand.long_headlines, "LONG_HEADLINE"),
        (&creative.descriptions, "DESCRIPTION"),
    ] {
        for value in list.iter().filter(|v| !v.trim().is_empty()) {
            texts_of.push((text_asset(&mut operations, value), field));
        }
    }
    texts_of.push((text_asset(&mut operations, business), "BUSINESS_NAME"));
    for (asset, field) in texts_of {
        link(&mut operations, asset, field);
    }
    link(&mut operations, logo.to_owned(), "LOGO");
    for (image, shape) in images.iter().zip(&shaped) {
        let field = match shape {
            Shape::Landscape => "MARKETING_IMAGE",
            Shape::Square => "SQUARE_MARKETING_IMAGE",
            Shape::Portrait => "PORTRAIT_MARKETING_IMAGE",
            Shape::TallPortrait => "TALL_PORTRAIT_MARKETING_IMAGE",
        };
        link(&mut operations, image.clone(), field);
    }
    let answer = c.mutate(token, customer, operations).await?;
    let made = made(&answer, "assetGroupResult")?;
    owned(&made, Entity::AssetGroup, customer)
        .map_err(|_| ConnectorError::unknown("Google's answer names an unexpected asset group"))?;
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_shown_by_its_shape_within_one_percent() {
        assert_eq!(shape(1200, 628), Some(Shape::Landscape));
        assert_eq!(shape(1200, 1200), Some(Shape::Square));
        assert_eq!(shape(960, 1200), Some(Shape::Portrait));
        assert_eq!(shape(1080, 1920), Some(Shape::TallPortrait));
        assert_eq!(shape(1200, 900), None);
        assert_eq!(shape(0, 10), None);
    }
}
